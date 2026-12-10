//! Sequential, size-capped recording of a capture to JSONL.
//!
//! Runs on its own thread behind a bounded channel: a slow or full disk never
//! blocks the live view. Items the recorder could not take are counted
//! (`record_dropped`) and the file gets a gap line where that happened.
//! Flush policy: every `FLUSH_LINES` lines or `FLUSH_EVERY`, and on finish
//! (flush + fsync). A full disk stops the recording, not the capture.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::LiveItem;

pub const FLUSH_LINES: usize = 1000;
pub const FLUSH_EVERY: Duration = Duration::from_secs(1);
const CHANNEL: usize = 8192;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Recording,
    /// Size limit reached; the rest of the capture is live-only.
    LimitReached,
    DiskFull,
    Failed,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recording {
    pub status: RecordStatus,
    /// File name only (no directories) for display.
    pub file: String,
    pub bytes: u64,
    pub limit_bytes: u64,
    pub lines: u64,
    /// Items not written because the recorder was behind (or stopped).
    pub dropped: u64,
    pub message: Option<String>,
}

enum Msg {
    Item(Box<LiveItem>),
    Gap(u64),
    Finish,
}

pub struct Recorder {
    tx: Option<SyncSender<Msg>>,
    pub status: Arc<Mutex<Recording>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Consecutive items refused since the last accepted one.
    pending_gap: u64,
    pub path: PathBuf,
}

/// Opens the destination; tests inject failing or slow writers.
pub type Opener = Box<dyn FnOnce(&Path) -> std::io::Result<Box<dyn Write + Send>> + Send>;

pub fn file_opener() -> Opener {
    Box::new(|p: &Path| {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(p)?;
        Ok(Box::new(SyncOnFinish(f)) as Box<dyn Write + Send>)
    })
}

/// `flush()` on a file also fsyncs (only called on the flush policy and finish).
struct SyncOnFinish(std::fs::File);

impl Write for SyncOnFinish {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()?;
        self.0.sync_data()
    }
}

impl Recorder {
    pub fn start(path: PathBuf, limit_bytes: u64, opener: Opener) -> Self {
        let status = Arc::new(Mutex::new(Recording {
            status: RecordStatus::Recording,
            file: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            bytes: 0,
            limit_bytes,
            lines: 0,
            dropped: 0,
            message: None,
        }));
        let (tx, rx) = sync_channel(CHANNEL);
        let st = status.clone();
        let p = path.clone();
        let thread = std::thread::Builder::new()
            .name("branchdesk-recorder".into())
            .spawn(move || write_loop(rx, &p, limit_bytes, opener, st))
            .ok();
        Self {
            tx: Some(tx),
            status,
            thread,
            pending_gap: 0,
            path,
        }
    }

    /// Never blocks. Returns false when the item was not taken.
    pub fn offer(&mut self, item: &LiveItem) -> bool {
        let Some(tx) = &self.tx else { return false };
        if self.pending_gap > 0 && tx.try_send(Msg::Gap(self.pending_gap)).is_ok() {
            self.pending_gap = 0;
        }
        match tx.try_send(Msg::Item(Box::new(item.clone()))) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.pending_gap += 1;
                if let Ok(mut s) = self.status.lock() {
                    s.dropped += 1;
                }
                false
            }
        }
    }

    /// Flushes, fsyncs and closes the file, waiting at most `wait`.
    /// Returns false if the writer was still busy (it finishes in the background).
    pub fn finish(&mut self, wait: Duration) -> bool {
        if let Some(tx) = self.tx.take() {
            if self.pending_gap > 0 {
                let _ = tx.send(Msg::Gap(self.pending_gap));
            }
            // blocking send: the queue drains even if it was full
            let _ = tx.send(Msg::Finish);
        }
        let Some(t) = self.thread.take() else {
            return true;
        };
        let deadline = Instant::now() + wait;
        while !t.is_finished() {
            if Instant::now() >= deadline {
                if let Ok(mut s) = self.status.lock() {
                    s.message = Some("still writing to disk when the capture stopped".into());
                }
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = t.join();
        true
    }

    pub fn snapshot(&self) -> Recording {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|p| p.into_inner().clone())
    }
}

fn write_loop(
    rx: Receiver<Msg>,
    path: &Path,
    limit: u64,
    opener: Opener,
    st: Arc<Mutex<Recording>>,
) {
    let set = |f: &dyn Fn(&mut Recording)| {
        if let Ok(mut s) = st.lock() {
            f(&mut s);
        }
    };
    let fail = |e: &std::io::Error| {
        let full =
            e.kind() == std::io::ErrorKind::StorageFull || e.raw_os_error() == Some(libc::ENOSPC);
        set(&|s| {
            s.status = if full {
                RecordStatus::DiskFull
            } else {
                RecordStatus::Failed
            };
            s.message = Some(if full {
                "the disk is full; the recording stopped, the live view continues".into()
            } else {
                format!("could not write the recording: {}", e.kind())
            });
        });
    };
    let mut w = match opener(path) {
        Ok(w) => Some(BufWriter::with_capacity(256 * 1024, w)),
        Err(e) => {
            fail(&e);
            for m in rx.iter() {
                if matches!(m, Msg::Finish) {
                    break;
                }
                set(&|s| s.dropped += 1);
            }
            return;
        }
    };
    let mut open = true;
    let mut since_flush = 0usize;
    let mut last_flush = Instant::now();
    let write_line =
        |w: &mut BufWriter<Box<dyn Write + Send>>, line: &[u8]| -> std::io::Result<bool> {
            let cur = st.lock().map(|s| s.bytes).unwrap_or(0);
            if cur + line.len() as u64 > limit {
                return Ok(false);
            }
            w.write_all(line)?;
            set(&|s| {
                s.bytes += line.len() as u64;
                s.lines += 1;
            });
            Ok(true)
        };
    loop {
        let msg = match rx.recv_timeout(FLUSH_EVERY) {
            Ok(m) => Some(m),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Some(Msg::Finish),
        };
        let line = match &msg {
            Some(Msg::Item(item)) => serde_json::to_vec(item.as_ref()).ok(),
            Some(Msg::Gap(n)) => Some(
                format!(r#"{{"kind":"gap","text":"{n} line(s) not recorded: the recorder fell behind"}}"#).into_bytes(),
            ),
            _ => None,
        };
        if let Some(mut line) = line {
            if let (true, Some(bw)) = (open, w.as_mut()) {
                line.push(b'\n');
                match write_line(bw, &line) {
                    Ok(true) => since_flush += 1,
                    Ok(false) => {
                        open = false;
                        let _ = bw.flush();
                        set(&|s| {
                            s.status = RecordStatus::LimitReached;
                            s.message = Some(format!(
                                "the recording reached its {} MB limit; the rest is live-only",
                                limit / (1024 * 1024)
                            ));
                            s.dropped += 1;
                        });
                    }
                    Err(e) => {
                        open = false;
                        fail(&e);
                        discard_and_repair(&mut w, path, &st);
                    }
                }
            } else if matches!(msg, Some(Msg::Item(_))) {
                set(&|s| s.dropped += 1);
            }
        }
        let finishing = matches!(msg, Some(Msg::Finish));
        if open
            && (finishing || since_flush >= FLUSH_LINES || last_flush.elapsed() >= FLUSH_EVERY)
            && since_flush > 0
        {
            if let Some(Err(e)) = w.as_mut().map(|bw| bw.flush()) {
                open = false;
                fail(&e);
                discard_and_repair(&mut w, path, &st);
            }
            since_flush = 0;
            last_flush = Instant::now();
        }
        if finishing {
            if open {
                if let Some(Err(e)) = w.as_mut().map(|bw| bw.flush()) {
                    fail(&e);
                    discard_and_repair(&mut w, path, &st);
                }
            }
            set(&|s| {
                if s.status == RecordStatus::Recording {
                    s.status = RecordStatus::Finished;
                }
            });
            return;
        }
    }
}

/// After a write error: drop what is still buffered (its `Drop` would try to
/// write it again), cut a torn last line off the file and report what the
/// file really holds, not what was handed to the buffer.
fn discard_and_repair(
    w: &mut Option<BufWriter<Box<dyn Write + Send>>>,
    path: &Path,
    st: &Arc<Mutex<Recording>>,
) {
    if let Some(bw) = w.take() {
        let (inner, _unwritten) = bw.into_parts();
        drop(inner);
    }
    let Ok(bytes) = std::fs::read(path) else {
        return; // nothing on disk (or a test writer)
    };
    let keep = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let lines = bytes[..keep].iter().filter(|&&b| b == b'\n').count() as u64;
    if keep < bytes.len() {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
            let _ = f.set_len(keep as u64);
            let _ = f.sync_all();
        }
    }
    if let Ok(mut s) = st.lock() {
        s.bytes = keep as u64;
        s.lines = lines;
    }
}
