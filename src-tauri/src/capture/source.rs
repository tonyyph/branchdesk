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

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWriteExt};
use tokio::process::{Child, Command};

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

#[derive(Debug, Clone, PartialEq)]
pub enum SourceSpec {
    Synthetic(SyntheticSpec),
    Process { label: String, argv: Vec<String> },
}

impl SourceSpec {
    pub fn label(&self) -> String {
        match self {
            Self::Synthetic(s) => match s.profile {
                Profile::Steady => format!("Synthetic, {} lines/s", s.rate_per_sec),
                Profile::Faults => "Synthetic with faults".into(),
            },
            Self::Process { label, .. } => label.clone(),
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

pub fn spawn(spec: &SourceSpec, generation: u32) -> Result<Spawned, String> {
    match spec {
        SourceSpec::Process { argv, .. } => {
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
            Ok(Spawned {
                stdout: Box::new(stdout),
                stderr: Some(Box::new(stderr)),
                child: Some(OwnedChild { child, pgid }),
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
