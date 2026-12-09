//! Sources a capture reads lines from.
//!
//! - `Process`: a child the app owns. It runs in its own process group so
//!   stop can end it *and* anything it started; stdin is closed, stdout is
//!   the line stream, stderr is drained separately so it can never block.
//!   Only Rust constructs argv (stage 08: adb); the WebView cannot.
//! - `Synthetic`: an in-process generator writing into a pipe, for tests,
//!   demos and the 500 lines/s smoke. The `faults` profile sends a burst,
//!   invalid UTF-8, an over-long line, a secret, a partial line, then exits
//!   so the capture has to reconnect.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt};
use tokio::process::{Child, ChildStdout, Command};

use crate::sources::adb::{self, Adb, DeviceState, ProcEvent};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// v1 events at a fixed rate, forever.
    Steady,
    /// Generation 1: burst + malformed input, then exit. Later generations: steady.
    Faults,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyntheticSpec {
    pub profile: Profile,
    pub rate_per_sec: u32,
    /// Faults profile: steady lines sent after the faults before exiting.
    #[serde(default)]
    pub lines_before_exit: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum SourceSpec {
    Synthetic(SyntheticSpec),
    Process { label: String, argv: Vec<String> },
    Adb(AdbSpec),
}

/// How the capture reads lines of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFormat {
    Plain,
    /// `logcat -v epoch` lines and `@@branchdesk` markers from the filter.
    Logcat,
}

/// Marker lines the adb filter writes into its stream.
pub const MARKER: &[u8] = b"@@branchdesk ";

/// Logs of one Android device, optionally one app (followed across
/// restarts by pid) and/or one tag.
#[derive(Debug, Clone)]
pub struct AdbSpec {
    pub adb: PathBuf,
    pub serial: String,
    /// What the user saw in the device list, e.g. "Pixel_8 (emulator-5554)".
    pub device_name: String,
    pub package: Option<String>,
    pub tag: Option<String>,
    pub pid_poll: Duration,
    /// Shared by the capture's generations: where the device log was when
    /// the last one ended, so a reconnect reads on from there.
    pub cursor: Arc<Mutex<AdbCursor>>,
}

#[derive(Debug, Default)]
pub struct AdbCursor {
    /// Newest line seen: device time as printed, and in ms.
    pub last: Option<(String, i64)>,
    /// Lines already seen at that ms (logcat -T repeats them).
    pub at_last: HashSet<u64>,
    /// Pids of the app when the last generation ended.
    pub pids: Vec<i32>,
}

impl SourceSpec {
    pub fn label(&self) -> String {
        match self {
            Self::Synthetic(s) => match s.profile {
                Profile::Steady => format!("Synthetic, {} lines/s", s.rate_per_sec),
                Profile::Faults => "Synthetic with faults".into(),
            },
            Self::Process { label, .. } => label.clone(),
            Self::Adb(a) => {
                let what = match (&a.package, &a.tag) {
                    (Some(p), Some(t)) => format!("{p}, tag {t}"),
                    (Some(p), None) => p.clone(),
                    (None, Some(t)) => format!("tag {t}"),
                    (None, None) => "all processes".into(),
                };
                format!("{} · {what}", a.device_name)
            }
        }
    }

    pub fn format(&self) -> LineFormat {
        match self {
            Self::Adb(_) => LineFormat::Logcat,
            _ => LineFormat::Plain,
        }
    }

    /// Before (re)starting: is the source there at all? `Err` says why not
    /// (a device that is unplugged, offline or unauthorized).
    pub async fn ready(&self) -> Result<(), String> {
        match self {
            Self::Adb(a) => {
                let runner = Adb {
                    path: a.adb.clone(),
                    timeout: adb::TIMEOUT,
                };
                match runner.state(&a.serial).await {
                    Ok(DeviceState::Device) => Ok(()),
                    Ok(s) => Err(format!(
                        "{} is {}",
                        a.serial,
                        s.problem().unwrap_or_default()
                    )),
                    Err(e) => Err(e.to_string()),
                }
            }
            _ => Ok(()),
        }
    }
}

pub type Stream = Box<dyn AsyncRead + Send + Unpin>;

pub struct Spawned {
    pub stdout: Stream,
    pub stderr: Option<Stream>,
    pub child: Option<OwnedChild>,
    pub generator: Option<tokio::task::JoinHandle<()>>,
}

/// A child process owned by a capture, in its own process group.
pub struct OwnedChild {
    child: Child,
    pgid: i32,
}

impl OwnedChild {
    pub fn pid(&self) -> i32 {
        self.pgid
    }

    /// Exit status if it already ended.
    pub fn try_exit(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(st)) => Some(describe(st)),
            _ => None,
        }
    }

    /// Waits up to `wait` for the child to exit by itself.
    pub async fn wait_exit(&mut self, wait: Duration) -> Option<String> {
        tokio::time::timeout(wait, self.child.wait())
            .await
            .ok()?
            .ok()
            .map(describe)
    }

    /// SIGTERM to the whole group, SIGKILL after `grace`, then reap.
    pub async fn terminate(&mut self, grace: Duration) -> String {
        if let Some(done) = self.try_exit() {
            signal_group(self.pgid, libc::SIGKILL); // leftovers of the group
            return done;
        }
        signal_group(self.pgid, libc::SIGTERM);
        let status = match tokio::time::timeout(grace, self.child.wait()).await {
            Ok(Ok(st)) => describe(st),
            _ => {
                signal_group(self.pgid, libc::SIGKILL);
                match self.child.wait().await {
                    Ok(st) => format!("{} after SIGKILL", describe(st)),
                    Err(e) => format!("could not reap: {e}"),
                }
            }
        };
        // grandchildren that ignored SIGTERM
        signal_group(self.pgid, libc::SIGKILL);
        status
    }
}

fn signal_group(pgid: i32, sig: i32) {
    if pgid > 1 {
        // SAFETY: plain syscall on a process group we created; errors (ESRCH) are fine.
        unsafe {
            libc::killpg(pgid, sig);
        }
    }
}

fn describe(st: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match (st.code(), st.signal()) {
        (Some(c), _) => format!("exit code {c}"),
        (None, Some(s)) => format!("signal {s}"),
        _ => "unknown exit".into(),
    }
}

/// Starts a child in its own process group; stdout and stderr piped.
fn spawn_child(argv: &[String]) -> Result<(OwnedChild, ChildStdout, Stream), String> {
    let (prog, args) = argv.split_first().ok_or("empty command")?;
    let mut child = Command::new(prog)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    let pgid = child.id().map(|p| p as i32).unwrap_or(0);
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    Ok((OwnedChild { child, pgid }, stdout, Box::new(stderr)))
}

pub async fn spawn(spec: &SourceSpec, generation: u32) -> Result<Spawned, String> {
    match spec {
        SourceSpec::Adb(a) => spawn_adb(a, generation).await,
        SourceSpec::Process { argv, .. } => {
            let (child, stdout, stderr) = spawn_child(argv)?;
            Ok(Spawned {
                stdout: Box::new(stdout),
                stderr: Some(stderr),
                child: Some(child),
                generator: None,
            })
        }
        SourceSpec::Synthetic(s) => {
            let (reader, writer) = tokio::io::duplex(256 * 1024);
            let s = s.clone();
            let generator = tokio::spawn(async move {
                let _ = synthetic(s, writer, generation).await;
            });
            Ok(Spawned {
                stdout: Box::new(reader),
                stderr: None,
                child: None,
                generator: Some(generator),
            })
        }
    }
}

fn event_line(generation: u32, n: u64) -> String {
    format!(
        concat!(
            r#"{{"schema_version":1,"run_id":"synthetic","source":{{"id":"synthetic.gen{g}","kind":"tool"}},"#,
            r#""seq":{n},"ingest_time":"2026-12-08T00:00:00Z","operation":"sync_ledger","step":"{step}","#,
            r#""correlation":{{"request_id":"req_{g}_{n}"}},"payload":{{"n":{n},"password":"not-a-real-secret"}}}}"#,
            "\n"
        ),
        g = generation,
        n = n,
        step = if n % 10 == 0 {
            "cache.merge"
        } else {
            "http.request"
        },
    )
}

async fn steady<W: AsyncWriteExt + Unpin>(
    w: &mut W,
    generation: u32,
    rate: u32,
    limit: Option<u64>,
) -> std::io::Result<()> {
    let rate = rate.clamp(1, 200_000) as u64;
    let tick = Duration::from_millis(10);
    let mut interval = tokio::time::interval(tick);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let started = tokio::time::Instant::now();
    let mut sent = 0u64;
    loop {
        interval.tick().await;
        // catch up to the target count for the elapsed time
        let due = (started.elapsed().as_millis() as u64 * rate) / 1000;
        let mut chunk = String::new();
        while sent < due {
            if limit.is_some_and(|l| sent >= l) {
                w.write_all(chunk.as_bytes()).await?;
                return Ok(());
            }
            chunk.push_str(&event_line(generation, sent));
            sent += 1;
        }
        if !chunk.is_empty() {
            w.write_all(chunk.as_bytes()).await?;
        }
    }
}

async fn synthetic<W: AsyncWriteExt + Unpin>(
    s: SyntheticSpec,
    mut w: W,
    generation: u32,
) -> std::io::Result<()> {
    if s.profile == Profile::Faults && generation == 1 {
        // burst: 5000 lines at once
        let mut burst = String::new();
        for n in 0..5000 {
            burst.push_str(&event_line(generation, n));
        }
        w.write_all(burst.as_bytes()).await?;
        w.write_all(b"plain text with invalid UTF-8: \xff\xfe end\n")
            .await?;
        let long = vec![b'x'; 300_000];
        w.write_all(b"long line: ").await?;
        w.write_all(&long).await?;
        w.write_all(b"\n").await?;
        w.write_all(b"auth retry with token=abc123secret failed\r\n")
            .await?;
        steady(
            &mut w,
            generation,
            s.rate_per_sec,
            Some(s.lines_before_exit.unwrap_or(200)),
        )
        .await?;
        w.write_all(b"partial line without newline").await?;
        w.flush().await?;
        return Ok(()); // drop = exit mid-stream
    }
    steady(&mut w, generation, s.rate_per_sec, None).await
}

// ---- adb logcat -----------------------------------------------------------------------

async fn spawn_adb(a: &AdbSpec, generation: u32) -> Result<Spawned, String> {
    let runner = Adb {
        path: a.adb.clone(),
        timeout: adb::TIMEOUT,
    };
    let (since, replay_from) = {
        let c = a.cursor.lock().unwrap_or_else(|p| p.into_inner());
        (c.last.clone(), c.pids.clone())
    };
    // first generation: from now on the device clock; later: from the last line seen
    // lines before the cursor are skipped even if the device sends them
    let since = match since {
        Some((t, _)) => t,
        None => runner.epoch(&a.serial).await.map_err(|e| e.to_string())?,
    };
    let replay_ms = adb::parse_epoch_ms(&since);
    let pids = match &a.package {
        Some(p) => runner.pids(&a.serial, p).await.map_err(|e| e.to_string())?,
        None => vec![],
    };
    let argv = runner
        .logcat_argv(&a.serial, &since)
        .map_err(|e| e.to_string())?;
    let (child, stdout, stderr) = spawn_child(&argv)?;
    let (reader, writer) = tokio::io::duplex(256 * 1024);
    let filter = Filter {
        spec: a.clone(),
        runner,
        pids,
        previous_pids: replay_from,
        ended: vec![],
        replay_ms,
        generation,
    };
    let generator = tokio::spawn(filter.run(stdout, writer));
    Ok(Spawned {
        stdout: Box::new(reader),
        stderr: Some(stderr),
        child: Some(child),
        generator: Some(generator),
    })
}

fn line_hash(b: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

struct Filter {
    spec: AdbSpec,
    runner: Adb,
    pids: Vec<i32>,
    previous_pids: Vec<i32>,
    /// Pids of the app that ended and were not replaced yet.
    ended: Vec<i32>,
    /// Reconnect: lines up to this device time were (maybe) seen already.
    replay_ms: Option<i64>,
    generation: u32,
}

impl Filter {
    async fn marker<W: AsyncWriteExt + Unpin>(
        w: &mut W,
        kind: &str,
        text: &str,
    ) -> std::io::Result<()> {
        let mut line = MARKER.to_vec();
        line.extend_from_slice(kind.as_bytes());
        line.push(b' ');
        line.extend_from_slice(text.replace('\n', " ").as_bytes());
        line.push(b'\n');
        w.write_all(&line).await
    }

    fn pid_list(p: &[i32]) -> String {
        p.iter().map(i32::to_string).collect::<Vec<_>>().join(", ")
    }

    async fn run<W: AsyncWriteExt + Unpin>(mut self, stdout: ChildStdout, mut w: W) {
        let _ = self.go(stdout, &mut w).await;
        let mut c = self.spec.cursor.lock().unwrap_or_else(|p| p.into_inner());
        c.pids = self.pids.clone();
    }

    async fn go<W: AsyncWriteExt + Unpin>(
        &mut self,
        stdout: ChildStdout,
        w: &mut W,
    ) -> std::io::Result<()> {
        if let Some(pkg) = self.spec.package.clone() {
            let text = if self.pids.is_empty() {
                format!("{pkg} is not running; waiting for it to start")
            } else if self.generation > 1
                && !self.previous_pids.is_empty()
                && self.previous_pids != self.pids
            {
                format!(
                    "{pkg} restarted while the device was away: pid {} → {}",
                    Self::pid_list(&self.previous_pids),
                    Self::pid_list(&self.pids)
                )
            } else {
                format!("Following {pkg} (pid {})", Self::pid_list(&self.pids))
            };
            Self::marker(w, "lifecycle", &text).await?;
        }
        let mut r = tokio::io::BufReader::new(stdout);
        let mut buf = Vec::new();
        let mut poll = tokio::time::interval(self.spec.pid_poll);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        poll.tick().await;
        loop {
            tokio::select! {
                // read_until keeps partial bytes in `buf` if the other branch wins
                n = r.read_until(b'\n', &mut buf) => {
                    match n {
                        Ok(0) | Err(_) => {
                            if !buf.is_empty() {
                                self.line(&buf, w).await?;
                            }
                            return Ok(());
                        }
                        Ok(_) => {
                            self.line(&buf, w).await?;
                            buf.clear();
                        }
                    }
                }
                _ = poll.tick(), if self.spec.package.is_some() => self.poll_pids(w).await?,
            }
        }
    }

    /// Fallback when the system log did not say the app restarted.
    async fn poll_pids<W: AsyncWriteExt + Unpin>(&mut self, w: &mut W) -> std::io::Result<()> {
        let Some(pkg) = self.spec.package.clone() else {
            return Ok(());
        };
        let Ok(mut now) = self.runner.pids(&self.spec.serial, &pkg).await else {
            return Ok(());
        };
        now.sort_unstable();
        let mut cur = self.pids.clone();
        cur.sort_unstable();
        if now == cur {
            return Ok(());
        }
        let text = match (cur.is_empty(), now.is_empty()) {
            (_, true) => format!("{pkg} is no longer running (pid {})", Self::pid_list(&cur)),
            (true, false) if !self.ended.is_empty() => {
                format!(
                    "{pkg} restarted: pid {} → {}",
                    Self::pid_list(&self.ended),
                    Self::pid_list(&now)
                )
            }
            (true, false) => format!("{pkg} started (pid {})", Self::pid_list(&now)),
            (false, false) => format!(
                "{pkg} restarted: pid {} → {}",
                Self::pid_list(&cur),
                Self::pid_list(&now)
            ),
        };
        if now.is_empty() {
            self.ended = cur;
        } else {
            self.ended.clear();
        }
        self.pids = now;
        Self::marker(w, "lifecycle", &text).await
    }

    async fn line<W: AsyncWriteExt + Unpin>(
        &mut self,
        raw: &[u8],
        w: &mut W,
    ) -> std::io::Result<()> {
        let Some(l) = adb::parse_logcat(raw) else {
            return Ok(());
        };
        // replay after a reconnect: skip what the previous generation had
        {
            let mut c = self.spec.cursor.lock().unwrap_or_else(|p| p.into_inner());
            let h = line_hash(raw);
            if let Some(until) = self.replay_ms {
                if l.ms < until || (l.ms == until && c.at_last.contains(&h)) {
                    return Ok(());
                }
                if l.ms > until {
                    self.replay_ms = None;
                }
            }
            match &c.last {
                Some((_, ms)) if l.ms < *ms => {}
                Some((_, ms)) if l.ms == *ms => {
                    if c.at_last.len() < 10_000 {
                        c.at_last.insert(h);
                    }
                }
                _ => {
                    c.last = Some((l.time.to_owned(), l.ms));
                    c.at_last.clear();
                    c.at_last.insert(h);
                }
            }
        }
        if let Some(pkg) = self.spec.package.clone() {
            match adb::proc_event(&l) {
                Some(ProcEvent::Started { pid, process })
                    if adb::belongs(&process, &pkg) && !self.pids.contains(&pid) =>
                {
                    let main = process == pkg;
                    let old: Vec<i32> = self.pids.clone();
                    self.pids.push(pid);
                    let text = if old.is_empty() && main && !self.ended.is_empty() {
                        let t = format!(
                            "{pkg} restarted: pid {} → {pid}",
                            Self::pid_list(&self.ended)
                        );
                        self.ended.clear();
                        t
                    } else if old.is_empty() {
                        format!("{process} started (pid {pid})")
                    } else if main {
                        // the old main process is gone if a new main one starts
                        self.pids.retain(|p| *p == pid || !old.contains(p));
                        format!("{pkg} restarted: pid {} → {pid}", Self::pid_list(&old))
                    } else {
                        format!("{process} started (pid {pid})")
                    };
                    Self::marker(w, "lifecycle", &text).await?;
                }
                Some(ProcEvent::Died { pid }) if self.pids.contains(&pid) => {
                    self.pids.retain(|p| *p != pid);
                    self.ended.push(pid);
                    Self::marker(w, "lifecycle", &format!("{pkg} process {pid} ended")).await?;
                }
                _ => {}
            }
            if !self.pids.contains(&l.pid) {
                return Ok(());
            }
        }
        if self.spec.tag.as_deref().is_some_and(|t| t != l.tag) {
            return Ok(());
        }
        w.write_all(raw).await?;
        if !raw.ends_with(b"\n") {
            w.write_all(b"\n").await?;
        }
        Ok(())
    }
}
