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
use crate::sources::simctl::{self, Simctl, StreamEvent};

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
    Process {
        label: String,
        argv: Vec<String>,
    },
    Adb(AdbSpec),
    /// A JSONL (or text) log file, followed as it grows.
    Tail(TailSpec),
    /// A program the user chose; runs only while the capture runs, never restarted.
    Service(ServiceSpec),
    /// Unified logs of one booted iOS Simulator.
    Simctl(SimSpec),
}

#[derive(Debug, Clone)]
pub struct SimSpec {
    pub runner: Simctl,
    pub udid: String,
    /// e.g. "iPhone 17 Pro · iOS 26.4 (EB89737D)"
    pub device_name: String,
    /// Process (executable) name to follow; None: every process.
    pub process: Option<String>,
    pub subsystem: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TailSpec {
    pub name: String,
    pub path: PathBuf,
    /// Read what the file already holds (default: only what is written from now on).
    pub from_start: bool,
    pub poll: Duration,
}

#[derive(Debug, Clone)]
pub struct ServiceSpec {
    pub name: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

/// How the capture reads lines of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFormat {
    Plain,
    /// `logcat -v epoch` lines and `@@branchdesk` markers from the filter.
    Logcat,
    /// Plain lines and `@@branchdesk` markers (file tail, service).
    Marked,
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
            Self::Tail(t) => t.name.clone(),
            Self::Service(v) => v.name.clone(),
            Self::Simctl(v) => {
                let what = match (&v.process, &v.subsystem) {
                    (Some(p), Some(sub)) => format!("{p}, {sub}"),
                    (Some(p), None) => p.clone(),
                    (None, Some(sub)) => sub.clone(),
                    (None, None) => "all processes".into(),
                };
                format!("{} · {what}", v.device_name)
            }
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
            Self::Tail(_) | Self::Service(_) | Self::Simctl(_) => LineFormat::Marked,
            _ => LineFormat::Plain,
        }
    }

    /// What kind of source this is, for the UI and for correlation
    /// (`android` = mobile, `file` / `service` = backend).
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Synthetic(_) => "synthetic",
            Self::Process { .. } => "process",
            Self::Adb(_) => "android",
            Self::Tail(_) => "file",
            Self::Service(_) => "service",
            Self::Simctl(_) => "ios",
        }
    }

    /// A service the user started is never run again on its own.
    pub fn restartable(&self) -> bool {
        !matches!(self, Self::Service(_))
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
            Self::Simctl(v) => match v.runner.state(&v.udid).await {
                Ok(Some(d)) if d.state == "Booted" => Ok(()),
                Ok(Some(d)) => Err(format!(
                    "{} is {}. Boot it in Simulator.app or run `xcrun simctl boot {}`",
                    v.device_name,
                    d.state.to_lowercase(),
                    v.udid
                )),
                Ok(None) => Err(format!("{} no longer exists in this Xcode", v.device_name)),
                Err(e) => Err(e.to_string()),
            },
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
            super::reaper::remove(self.pgid);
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
        super::reaper::remove(self.pgid);
        status
    }
}

impl Drop for OwnedChild {
    /// A capture dropped without `terminate` (task aborted): the leader is
    /// killed by `kill_on_drop`; end the rest of its group too.
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            signal_group(self.pgid, libc::SIGKILL);
        }
        super::reaper::remove(self.pgid);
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
    spawn_child_in(argv, None)
}

fn spawn_child_in(
    argv: &[String],
    cwd: Option<&std::path::Path>,
) -> Result<(OwnedChild, ChildStdout, Stream), String> {
    let (prog, args) = argv.split_first().ok_or("empty command")?;
    let mut cmd = Command::new(prog);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let mut child = cmd
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    let pgid = child.id().map(|p| p as i32).unwrap_or(0);
    super::reaper::add(pgid);
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    Ok((OwnedChild { child, pgid }, stdout, Box::new(stderr)))
}

pub async fn spawn(spec: &SourceSpec, generation: u32) -> Result<Spawned, String> {
    match spec {
        SourceSpec::Adb(a) => spawn_adb(a, generation).await,
        SourceSpec::Simctl(v) => {
            let pred = simctl::predicate(v.process.as_deref(), v.subsystem.as_deref())
                .map_err(|e| e.to_string())?;
            let argv = v
                .runner
                .stream_argv(&v.udid, pred.as_deref())
                .map_err(|e| e.to_string())?;
            let (child, stdout, stderr) = spawn_child(&argv)?;
            let (reader, writer) = tokio::io::duplex(256 * 1024);
            let generator = tokio::spawn(oslog_filter(v.clone(), stdout, writer, generation));
            Ok(Spawned {
                stdout: Box::new(reader),
                stderr: Some(stderr),
                child: Some(child),
                generator: Some(generator),
            })
        }
        SourceSpec::Tail(t) => {
            let (reader, writer) = tokio::io::duplex(256 * 1024);
            let generator = tokio::spawn(tail(t.clone(), writer));
            Ok(Spawned {
                stdout: Box::new(reader),
                stderr: None,
                child: None,
                generator: Some(generator),
            })
        }
        SourceSpec::Service(v) => {
            let mut argv = vec![v.executable.display().to_string()];
            argv.extend(v.args.iter().cloned());
            if let Some(d) = &v.cwd {
                if !d.is_dir() {
                    return Err(format!("the working folder {} does not exist", d.display()));
                }
            }
            let (child, stdout, stderr) = spawn_child_in(&argv, v.cwd.as_deref())?;
            let (reader, writer) = tokio::io::duplex(256 * 1024);
            let generator = tokio::spawn(merge_streams(stdout, stderr, writer));
            Ok(Spawned {
                stdout: Box::new(reader),
                stderr: None,
                child: Some(child),
                generator: Some(generator),
            })
        }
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

// ---- marked streams (tail, service) --------------------------------------------------

async fn marker_line<W: AsyncWriteExt + Unpin>(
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

/// stdout lines as they are, stderr lines marked, in arrival order.
async fn merge_streams<W: AsyncWriteExt + Unpin>(stdout: ChildStdout, stderr: Stream, mut w: W) {
    let mut out = tokio::io::BufReader::new(stdout);
    let mut err = tokio::io::BufReader::new(stderr);
    let (mut ob, mut eb) = (Vec::new(), Vec::new());
    let (mut out_done, mut err_done) = (false, false);
    while !(out_done && err_done) {
        // read_until keeps partial bytes in the buffer if the other branch wins
        tokio::select! {
            n = out.read_until(b'\n', &mut ob), if !out_done => match n {
                Ok(0) | Err(_) => {
                    out_done = true;
                    if !ob.is_empty() {
                        // last line without a newline: the framer marks it partial
                        if w.write_all(&ob).await.is_err() { return; }
                        ob.clear();
                    }
                }
                Ok(_) => {
                    if w.write_all(&ob).await.is_err() { return; }
                    ob.clear();
                }
            },
            n = err.read_until(b'\n', &mut eb), if !err_done => match n {
                Ok(0) | Err(_) => {
                    err_done = true;
                    if !eb.is_empty() {
                        let t = String::from_utf8_lossy(&eb).into_owned();
                        if marker_line(&mut w, "stderr", &t).await.is_err() { return; }
                        eb.clear();
                    }
                }
                Ok(_) => {
                    let t = String::from_utf8_lossy(eb.strip_suffix(b"\n").unwrap_or(&eb)).into_owned();
                    let t = t.strip_suffix('\r').unwrap_or(&t).to_owned();
                    if marker_line(&mut w, "stderr", &t).await.is_err() { return; }
                    eb.clear();
                }
            },
        }
    }
}

/// Longest unfinished line kept while waiting for its end.
const TAIL_PENDING_MAX: usize = 1024 * 1024;
/// Bytes read per poll at most.
const TAIL_CHUNK: u64 = 1024 * 1024;

#[cfg(unix)]
fn file_id(m: &std::fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino())
}

struct Tailed {
    file: std::fs::File,
    id: (u64, u64),
    offset: u64,
}

fn read_at(f: &std::fs::File, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; len as usize];
    let n = f.read_at(&mut buf, offset)?;
    buf.truncate(n);
    Ok(buf)
}

/// Follows a file like `tail -F`: complete lines only (an unfinished line
/// waits for its end), truncation and rotation said in words.
async fn tail<W: AsyncWriteExt + Unpin>(spec: TailSpec, mut w: W) {
    let _ = tail_loop(&spec, &mut w).await;
}

async fn tail_loop<W: AsyncWriteExt + Unpin>(spec: &TailSpec, w: &mut W) -> std::io::Result<()> {
    let path = &spec.path;
    let mut pending: Vec<u8> = Vec::new();
    let mut cur: Option<Tailed> = None;
    let mut said_missing = false;
    match std::fs::File::open(path).and_then(|f| f.metadata().map(|m| (f, m))) {
        Ok((file, m)) => {
            let offset = if spec.from_start { 0 } else { m.len() };
            let text = if spec.from_start {
                format!("Reading {} from the start", spec.name)
            } else {
                format!(
                    "Following {} from its end ({} bytes already there are skipped)",
                    spec.name,
                    m.len()
                )
            };
            marker_line(w, "lifecycle", &text).await?;
            cur = Some(Tailed {
                file,
                id: file_id(&m),
                offset,
            });
        }
        Err(_) => {
            marker_line(
                w,
                "lifecycle",
                &format!("{} does not exist yet; waiting for it", spec.name),
            )
            .await?;
            said_missing = true;
        }
    }
    loop {
        // drain what the current handle has
        if let Some(t) = cur.as_mut() {
            loop {
                let len = t.file.metadata().map(|m| m.len()).unwrap_or(t.offset);
                if len < t.offset {
                    break; // handled below (truncate)
                }
                if len == t.offset {
                    break;
                }
                let chunk = read_at(&t.file, t.offset, (len - t.offset).min(TAIL_CHUNK))?;
                if chunk.is_empty() {
                    break;
                }
                t.offset += chunk.len() as u64;
                pending.extend_from_slice(&chunk);
                emit_complete(&mut pending, w).await?;
                if pending.len() > TAIL_PENDING_MAX {
                    marker_line(
                        w,
                        "gap",
                        &format!(
                            "A line longer than {} bytes without an end was cut",
                            TAIL_PENDING_MAX
                        ),
                    )
                    .await?;
                    pending.push(b'\n');
                    w.write_all(&pending).await?;
                    pending.clear();
                }
            }
        }
        tokio::time::sleep(spec.poll).await;
        let at_path = std::fs::metadata(path);
        match (&mut cur, at_path) {
            (None, Ok(_)) => {
                if let Ok(file) = std::fs::File::open(path) {
                    let m = file.metadata()?;
                    marker_line(
                        w,
                        "lifecycle",
                        &format!("{} appeared; reading it from the start", spec.name),
                    )
                    .await?;
                    cur = Some(Tailed {
                        file,
                        id: file_id(&m),
                        offset: 0,
                    });
                    said_missing = false;
                }
            }
            (None, Err(_)) => {}
            (Some(_), Err(_)) => {
                if !said_missing {
                    marker_line(
                        w,
                        "lifecycle",
                        &format!("{} was moved or deleted; waiting for a new file", spec.name),
                    )
                    .await?;
                    said_missing = true;
                }
                // keep the old handle: a writer may still append to it until it reopens
            }
            (Some(t), Ok(m)) => {
                if file_id(&m) != t.id {
                    // rotated: the old handle was drained above; switch
                    if !pending.is_empty() {
                        marker_line(
                            w,
                            "gap",
                            &format!("The rotated file ended with an unfinished line ({} bytes); it was dropped", pending.len()),
                        )
                        .await?;
                        pending.clear();
                    }
                    if let Ok(file) = std::fs::File::open(path) {
                        let m = file.metadata()?;
                        marker_line(
                            w,
                            "lifecycle",
                            &format!(
                                "{} was rotated; reading the new file from the start",
                                spec.name
                            ),
                        )
                        .await?;
                        cur = Some(Tailed {
                            file,
                            id: file_id(&m),
                            offset: 0,
                        });
                        said_missing = false;
                    }
                } else if m.len() < t.offset {
                    let dropped = pending.len();
                    pending.clear();
                    marker_line(
                        w,
                        "gap",
                        &format!(
                            "{} was truncated (now {} bytes, was read up to {}); reading again from the start. Lines written just before the cut may be missing{}.",
                            spec.name,
                            m.len(),
                            t.offset,
                            if dropped > 0 { format!("; an unfinished line ({dropped} bytes) was dropped") } else { String::new() }
                        ),
                    )
                    .await?;
                    t.offset = 0;
                }
            }
        }
    }
}

/// Writes every complete line of `pending` and keeps the unfinished rest.
async fn emit_complete<W: AsyncWriteExt + Unpin>(
    pending: &mut Vec<u8>,
    w: &mut W,
) -> std::io::Result<()> {
    if let Some(last_nl) = pending.iter().rposition(|b| *b == b'\n') {
        let rest = pending.split_off(last_nl + 1);
        w.write_all(pending).await?;
        *pending = rest;
    }
    Ok(())
}

// ---- iOS unified log -------------------------------------------------------------------

/// ndjson events → generic `logline` markers; restarts, losses and event
/// types that are not log messages said in words.
async fn oslog_filter<W: AsyncWriteExt + Unpin>(
    spec: SimSpec,
    stdout: ChildStdout,
    mut w: W,
    generation: u32,
) {
    let _ = oslog_loop(&spec, stdout, &mut w, generation).await;
}

async fn oslog_loop<W: AsyncWriteExt + Unpin>(
    spec: &SimSpec,
    stdout: ChildStdout,
    w: &mut W,
    generation: u32,
) -> std::io::Result<()> {
    if generation > 1 {
        marker_line(w, "lifecycle", "Events logged while the simulator was not streaming are not available (unified log streams only new events)").await?;
    }
    let mut r = tokio::io::BufReader::new(stdout);
    let mut buf = Vec::new();
    let mut last_pid: Option<i32> = None;
    let mut seen_other: HashSet<String> = HashSet::new();
    let mut unknown = 0u64;
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf).await? == 0 {
            if unknown > 0 {
                marker_line(
                    w,
                    "lifecycle",
                    &format!("{unknown} line(s) in an unknown format were skipped"),
                )
                .await?;
            }
            return Ok(());
        }
        let line = String::from_utf8_lossy(&buf);
        match simctl::parse_stream_line(&line) {
            StreamEvent::Log(l) => {
                if spec.process.is_some() && last_pid != Some(l.pid) {
                    let text = match last_pid {
                        Some(old) => format!("{} restarted: pid {old} → {}", l.process, l.pid),
                        None => format!("Following {} (pid {})", l.process, l.pid),
                    };
                    marker_line(w, "lifecycle", &text).await?;
                    last_pid = Some(l.pid);
                }
                let meta = serde_json::json!({
                    "ms": l.ms, "pid": l.pid, "tid": l.tid, "level": l.level.to_string(), "tag": l.tag, "msg": l.message,
                });
                marker_line(w, "logline", &meta.to_string()).await?;
            }
            StreamEvent::Loss { count } => {
                let n = count.map(|c| format!("{c} ")).unwrap_or_default();
                marker_line(
                    w,
                    "gap",
                    &format!("The simulator's log dropped {n}messages"),
                )
                .await?;
            }
            StreamEvent::Other { event_type } => {
                if seen_other.insert(event_type.clone()) && seen_other.len() <= 20 {
                    marker_line(
                        w,
                        "lifecycle",
                        &format!("Skipping {event_type} events (not log messages)"),
                    )
                    .await?;
                }
            }
            StreamEvent::Notice(_) => {}
            StreamEvent::Unknown => {
                unknown += 1;
                if unknown == 1 {
                    marker_line(
                        w,
                        "lifecycle",
                        "A line in an unknown format was skipped (counted)",
                    )
                    .await?;
                }
            }
        }
    }
}
