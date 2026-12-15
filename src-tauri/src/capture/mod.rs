//! Live capture: a supervisor that runs sources, frames their output into
//! lines, keeps a bounded live buffer and optionally records to disk.
//!
//! Data flow per capture:
//!   source (child / synthetic) → reader task (framer, `try_send`)
//!     → bounded channel → capture task (seq, sanitize, ring, recorder)
//!     ← `poll(after_seq)` from the UI, batched (the UI never gets one
//!        message per line)
//!
//! - Backpressure: when the channel is full the reader drops the line and
//!   counts it; the capture task turns the count into a gap item.
//! - Generations: every (re)start of the source is a new generation; lines
//!   that arrive from an older generation are dropped and counted.
//! - Stop: SIGTERM to the child's process group, SIGKILL after a grace
//!   period, bounded drain, recorder flushed + fsynced. Stop never waits on
//!   the UI.
//! - The supervisor owns its Tokio runtime, so captures do not compete with
//!   IPC handling and tests can drive it without Tauri.

pub mod framer;
pub mod reaper;
pub mod recorder;
pub mod ring;
pub mod source;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, watch};

use crate::domain::sanitize::{redact, redact_line};
use framer::{Framer, RawLine};
use recorder::{Opener, Recorder, Recording};
use ring::Ring;
use source::{LineFormat, SourceSpec, Spawned, Stream};

// ---- limits ---------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Limits {
    pub ring_items: usize,
    pub ring_bytes: usize,
    pub max_line_bytes: usize,
    /// Lines between reader and capture task.
    pub channel: usize,
    pub stop_grace: Duration,
    pub drain_timeout: Duration,
    pub max_restarts: u32,
    pub restart_backoff: Duration,
    /// A generation that lived this long resets the restart count.
    pub healthy_after: Duration,
    /// How long a reconnect waits for a source that is not there (an
    /// unplugged device) before the capture stops.
    pub source_wait: Duration,
    /// How often to check whether it is back.
    pub ready_poll: Duration,
    pub record_max_bytes: u64,
    pub max_captures: usize,
    pub stderr_lines: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            ring_items: 50_000,
            ring_bytes: 32 * 1024 * 1024,
            max_line_bytes: 64 * 1024,
            channel: 8192,
            stop_grace: Duration::from_secs(1),
            drain_timeout: Duration::from_millis(500),
            max_restarts: 5,
            restart_backoff: Duration::from_millis(250),
            healthy_after: Duration::from_secs(10),
            source_wait: Duration::from_secs(600),
            ready_poll: Duration::from_secs(1),
            record_max_bytes: 512 * 1024 * 1024,
            max_captures: 8,
            stderr_lines: 20,
        }
    }
}

// ---- items ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Line,
    /// Something is missing here (dropped lines, source restart, sleep).
    Gap,
    /// Start / stop / reconnect notices.
    Lifecycle,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One line (or marker) as the UI and the recording see it. Sanitized.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveItem {
    pub seq: u64,
    pub generation: u32,
    /// Wall clock (ms since epoch) when the bytes were read.
    pub at_ms: i64,
    pub kind: ItemKind,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub invalid_utf8: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub truncated: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub partial: bool,
    /// Device log lines: what logcat said about the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<LogMeta>,
    /// `stderr` for a service's error stream (stdout lines have none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogMeta {
    /// Device clock, ms since epoch (not the Mac's).
    pub device_ms: i64,
    pub pid: i32,
    pub tid: i32,
    /// V, D, I, W, E, F or A.
    pub level: String,
    pub tag: String,
}

impl LiveItem {
    /// Approximate memory cost, for the byte bound of the ring.
    pub fn cost(&self) -> usize {
        96 + self.text.len()
            + self.operation.as_ref().map_or(0, String::len)
            + self.step.as_ref().map_or(0, String::len)
            + self.request_id.as_ref().map_or(0, String::len)
            + self.log.as_ref().map_or(0, |l| 32 + l.tag.len())
    }

    fn marker(kind: ItemKind, generation: u32, text: String) -> Self {
        Self {
            seq: 0,
            generation,
            at_ms: now_ms(),
            kind,
            text,
            operation: None,
            step: None,
            request_id: None,
            invalid_utf8: false,
            truncated: false,
            partial: false,
            log: None,
            stream: None,
        }
    }
}

/// Hides configured fields in an item: JSON keys (any depth) and
/// `field=value` / `field: value` in plain text.
pub fn redact_fields(item: &mut LiveItem, fields: &[String]) {
    if item.text.trim_start().starts_with('{') {
        if let Ok(mut v) = serde_json::from_str::<Value>(&item.text) {
            if hide_keys(&mut v, fields) {
                item.text = v.to_string();
            }
            return;
        }
    }
    let mut text = item.text.clone();
    for f in fields {
        for sep in ['=', ':'] {
            let pat = format!("{f}{sep}");
            let mut from = 0;
            while let Some(pos) = text[from..].to_ascii_lowercase().find(&pat) {
                let start = from + pos + pat.len();
                let rest = &text[start..];
                let end = rest.find([' ', ',', '&', ';', '"']).unwrap_or(rest.len());
                text = format!("{}[REDACTED]{}", &text[..start], &rest[end..]);
                from = start + "[REDACTED]".len();
            }
        }
    }
    item.text = text;
}

fn hide_keys(v: &mut Value, fields: &[String]) -> bool {
    let mut changed = false;
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if fields.iter().any(|f| f.eq_ignore_ascii_case(k)) {
                    if val.as_str() != Some("[REDACTED]") && !val.is_null() {
                        *val = Value::String("[REDACTED]".into());
                        changed = true;
                    }
                } else {
                    changed |= hide_keys(val, fields);
                }
            }
        }
        Value::Array(items) => {
            for i in items {
                changed |= hide_keys(i, fields);
            }
        }
        _ => {}
    }
    changed
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = v;
    for p in path {
        cur = cur.get(p)?;
    }
    cur.as_str()
}

/// Turns a framed line into a sanitized item. JSON lines are parsed so
/// sensitive keys are redacted structurally and correlation ids are found;
/// anything else goes through the text heuristic.
pub fn to_item(raw: RawLine, generation: u32, at_ms: i64) -> LiveItem {
    to_item_as(raw, generation, at_ms, LineFormat::Plain)
}

/// Like `to_item`; logcat lines keep their header as `log` and the message
/// is read as the line (so JSON messages get redacted and correlated).
pub fn to_item_as(mut raw: RawLine, generation: u32, at_ms: i64, format: LineFormat) -> LiveItem {
    let mut log = None;
    if format != LineFormat::Plain {
        if let Some(rest) = raw.bytes.strip_prefix(source::MARKER) {
            if let Some(line) = rest.strip_prefix(b"stderr ") {
                let mut item = to_item_plain(
                    RawLine {
                        bytes: line.to_vec(),
                        ..raw
                    },
                    generation,
                    at_ms,
                );
                item.stream = Some("stderr".into());
                return item;
            }
            if let Some(meta) = rest.strip_prefix(b"logline ") {
                // a log line from an adapter that parsed its platform's format
                if let Ok(m) = serde_json::from_slice::<Value>(meta) {
                    let msg = m
                        .get("msg")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .as_bytes()
                        .to_vec();
                    let mut item = to_item_plain(
                        RawLine {
                            len: msg.len(),
                            bytes: msg,
                            ..raw
                        },
                        generation,
                        at_ms,
                    );
                    item.log = Some(LogMeta {
                        device_ms: m.get("ms").and_then(Value::as_i64).unwrap_or(at_ms),
                        pid: m.get("pid").and_then(Value::as_i64).unwrap_or(0) as i32,
                        tid: m.get("tid").and_then(Value::as_i64).unwrap_or(0) as i32,
                        level: m
                            .get("level")
                            .and_then(Value::as_str)
                            .unwrap_or("I")
                            .to_owned(),
                        tag: redact_line(m.get("tag").and_then(Value::as_str).unwrap_or("")).0,
                    });
                    return item;
                }
            }
            let text = String::from_utf8_lossy(rest).into_owned();
            let (kind, text) = text.split_once(' ').unwrap_or((text.as_str(), ""));
            let kind = if kind == "gap" {
                ItemKind::Gap
            } else {
                ItemKind::Lifecycle
            };
            let mut item = LiveItem::marker(kind, generation, redact_line(text).0);
            item.at_ms = at_ms;
            return item;
        }
        let parsed = if format == LineFormat::Logcat {
            crate::sources::adb::parse_logcat(&raw.bytes)
        } else {
            None
        };
        if let Some(l) = parsed {
            log = Some(LogMeta {
                device_ms: l.ms,
                pid: l.pid,
                tid: l.tid,
                level: l.level.to_string(),
                tag: redact_line(l.tag).0,
            });
            let message = l.message.to_vec();
            raw.bytes = message;
        }
    }
    let mut item = to_item_plain(raw, generation, at_ms);
    item.log = log;
    item
}

fn to_item_plain(raw: RawLine, generation: u32, at_ms: i64) -> LiveItem {
    let (text, invalid_utf8) = match String::from_utf8(raw.bytes) {
        Ok(s) => (s, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    };
    let mut item = LiveItem::marker(ItemKind::Line, generation, String::new());
    item.at_ms = at_ms;
    item.invalid_utf8 = invalid_utf8;
    item.truncated = raw.truncated;
    item.partial = raw.partial;
    let trimmed = text.trim_start();
    if !raw.truncated && trimmed.starts_with('{') {
        if let Ok(mut v) = serde_json::from_str::<Value>(trimmed) {
            redact(&mut v);
            item.operation = str_at(&v, &["operation"]).map(str::to_owned);
            item.step = str_at(&v, &["step"]).map(str::to_owned);
            item.request_id = str_at(&v, &["correlation", "request_id"])
                .or_else(|| str_at(&v, &["request_id"]))
                .map(str::to_owned);
            item.text = v.to_string();
            return item;
        }
    }
    item.text = redact_line(&text).0;
    item
}

// ---- state ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CaptureState {
    Starting,
    Running,
    Reconnecting {
        attempt: u32,
        /// Why the source cannot restart yet (e.g. the device is unplugged).
        #[serde(skip_serializing_if = "Option::is_none")]
        waiting: Option<String>,
    },
    Stopping,
    Stopped {
        reason: String,
    },
    Failed {
        message: String,
    },
}

impl CaptureState {
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Stopped { .. } | Self::Failed { .. })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Counters {
    /// Lines framed from the source (including ones dropped later).
    pub received: u64,
    /// Lines that made it into the live buffer.
    pub accepted: u64,
    /// Dropped because the capture task was behind (backpressure).
    pub dropped: u64,
    /// Late lines from a previous generation.
    pub stale: u64,
    pub gaps: u64,
    pub invalid_utf8: u64,
    pub truncated: u64,
    pub partial: u64,
    pub bytes_in: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaptureInfo {
    pub id: String,
    pub owner: String,
    pub run_id: Option<String>,
    pub label: String,
    /// `android`, `file`, `service`, `synthetic`, `process`.
    pub source_kind: String,
    pub state: CaptureState,
    pub generation: u32,
    pub started_at_ms: i64,
    pub counters: Counters,
    /// Items in the live buffer now / evicted from it so far.
    pub retained: usize,
    pub retained_bytes: usize,
    pub evicted: u64,
    pub last_seq: u64,
    /// Lines per second over the last ~second.
    pub rate: f64,
    pub recording: Option<Recording>,
    /// Last stderr lines of the source (sanitized).
    pub stderr_tail: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Poll {
    pub items: Vec<LiveItem>,
    /// Items after `after_seq` that were evicted before this poll.
    pub missed: u64,
    pub info: CaptureInfo,
}

struct Shared {
    format: LineFormat,
    /// Field names the workspace asked to hide, on top of the built-in ones.
    extra_redact: Arc<Vec<String>>,
    /// Secret values Branch Desk knows (Keychain variables), shared by all
    /// captures and updated while they run.
    secret_values: Arc<Mutex<Vec<String>>>,
    state: CaptureState,
    generation: u32,
    ring: Ring,
    counters: Counters,
    next_seq: u64,
    stderr_tail: std::collections::VecDeque<String>,
    recorder: Option<Recorder>,
    rate: f64,
    rate_mark: (Instant, u64),
}

impl Shared {
    fn new(limits: &Limits, recorder: Option<Recorder>) -> Self {
        Self {
            format: LineFormat::Plain,
            extra_redact: Arc::new(Vec::new()),
            secret_values: Arc::new(Mutex::new(Vec::new())),
            state: CaptureState::Starting,
            generation: 0,
            ring: Ring::new(limits.ring_items, limits.ring_bytes),
            counters: Counters::default(),
            next_seq: 0,
            stderr_tail: Default::default(),
            recorder,
            rate: 0.0,
            rate_mark: (Instant::now(), 0),
        }
    }

    /// Adds framed lines of generation `current`; lines of any other
    /// generation arrived late from a source that was already replaced.
    fn ingest(&mut self, batch: Vec<Framed>, current: u32) {
        for (g, at, line) in batch {
            if g != current {
                self.counters.stale += 1;
                continue;
            }
            let mut item = to_item_as(line, g, at, self.format);
            if !self.extra_redact.is_empty() {
                redact_fields(&mut item, &self.extra_redact);
            }
            {
                let known = self.secret_values.lock().unwrap_or_else(|p| p.into_inner());
                for v in known.iter() {
                    if item.text.contains(v.as_str()) {
                        item.text = item.text.replace(v.as_str(), "[REDACTED]");
                    }
                }
            }
            self.push(item);
        }
    }

    fn push(&mut self, mut item: LiveItem) {
        self.next_seq += 1;
        item.seq = self.next_seq;
        match item.kind {
            ItemKind::Line => {
                self.counters.accepted += 1;
                self.counters.invalid_utf8 += u64::from(item.invalid_utf8);
                self.counters.truncated += u64::from(item.truncated);
                self.counters.partial += u64::from(item.partial);
            }
            ItemKind::Gap => self.counters.gaps += 1,
            ItemKind::Lifecycle => {}
        }
        if let Some(r) = self.recorder.as_mut() {
            r.offer(&item);
        }
        self.ring.push(item);
    }

    fn update_rate(&mut self) {
        let (at, count) = self.rate_mark;
        let dt = at.elapsed().as_secs_f64();
        if dt >= 1.0 {
            self.rate = (self.counters.accepted - count) as f64 / dt;
            self.rate_mark = (Instant::now(), self.counters.accepted);
        }
    }
}

enum Control {
    Stop,
    Wake,
}

struct Entry {
    id: String,
    owner: String,
    run_id: Option<String>,
    label: String,
    source_kind: &'static str,
    started_at_ms: i64,
    shared: Arc<Mutex<Shared>>,
    ctl: mpsc::UnboundedSender<Control>,
    done: watch::Receiver<bool>,
}

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Entry {
    fn info(&self) -> CaptureInfo {
        let s = lock(&self.shared);
        CaptureInfo {
            id: self.id.clone(),
            owner: self.owner.clone(),
            run_id: self.run_id.clone(),
            label: self.label.clone(),
            source_kind: self.source_kind.to_owned(),
            state: s.state.clone(),
            generation: s.generation,
            started_at_ms: self.started_at_ms,
            counters: s.counters.clone(),
            retained: s.ring.len(),
            retained_bytes: s.ring.bytes(),
            evicted: s.ring.evicted,
            last_seq: s.next_seq,
            rate: (s.rate * 10.0).round() / 10.0,
            recording: s.recorder.as_ref().map(Recorder::snapshot),
            stderr_tail: s.stderr_tail.iter().cloned().collect(),
        }
    }
}

// ---- errors ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureError {
    NotFound,
    TooMany(usize),
    Timeout,
}

impl CaptureError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "capture_not_found",
            Self::TooMany(_) => "too_many_captures",
            Self::Timeout => "capture_stop_timeout",
        }
    }
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(
                f,
                "this capture does not exist (it may have ended in an earlier session)"
            ),
            Self::TooMany(n) => write!(f, "{n} captures are already running; stop one first"),
            Self::Timeout => write!(f, "the capture did not stop in time; its source was killed"),
        }
    }
}

// ---- supervisor -----------------------------------------------------------------

pub struct RecordTarget {
    pub path: PathBuf,
    pub opener: Opener,
}

pub struct StartRequest {
    pub owner: String,
    pub run_id: Option<String>,
    pub spec: SourceSpec,
    pub record: Option<RecordTarget>,
}

pub struct Supervisor {
    rt: Option<tokio::runtime::Runtime>,
    /// Configured fields to hide in new captures (see `set_redact_fields`).
    redact_fields: Mutex<Arc<Vec<String>>>,
    /// Known secret values, hidden in every capture (see `remember_secrets`).
    secret_values: Arc<Mutex<Vec<String>>>,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    order: Mutex<Vec<String>>,
    counter: AtomicU64,
    pub limits: Limits,
}

/// Finished captures kept for a last poll.
const KEEP_FINISHED: usize = 16;

impl Supervisor {
    pub fn new(limits: Limits) -> std::io::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("branchdesk-capture")
            .enable_all()
            .build()?;
        Ok(Self {
            rt: Some(rt),
            redact_fields: Mutex::new(Arc::new(Vec::new())),
            secret_values: Arc::new(Mutex::new(Vec::new())),
            entries: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
            counter: AtomicU64::new(0),
            limits,
        })
    }

    fn handle(&self) -> &tokio::runtime::Handle {
        self.rt
            .as_ref()
            .expect("runtime lives as long as the supervisor")
            .handle()
    }

    /// Runs a future on the supervisor's runtime (from any thread or runtime).
    pub async fn on_runtime<T: Send + 'static>(
        &self,
        f: impl std::future::Future<Output = T> + Send + 'static,
    ) -> T {
        self.handle()
            .spawn(f)
            .await
            .expect("capture runtime task panicked")
    }

    /// Blocking helper for tests and shutdown (not from inside an async context).
    pub fn block_on<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        self.handle().block_on(f)
    }

    fn entry(&self, id: &str) -> Result<Arc<Entry>, CaptureError> {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .cloned()
            .ok_or(CaptureError::NotFound)
    }

    pub fn start(&self, req: StartRequest) -> Result<CaptureInfo, CaptureError> {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let running = entries
            .values()
            .filter(|e| !lock(&e.shared).state.is_final())
            .count();
        if running >= self.limits.max_captures {
            return Err(CaptureError::TooMany(running));
        }
        let id = format!(
            "cap_{}_{}",
            now_ms(),
            self.counter.fetch_add(1, Ordering::Relaxed) + 1
        );
        let recorder = req
            .record
            .map(|t| Recorder::start(t.path, self.limits.record_max_bytes, t.opener));
        let mut sh = Shared::new(&self.limits, recorder);
        sh.format = req.spec.format();
        sh.extra_redact = self
            .redact_fields
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        sh.secret_values = self.secret_values.clone();
        let shared = Arc::new(Mutex::new(sh));
        let (ctl_tx, ctl_rx) = mpsc::unbounded_channel();
        let (done_tx, done_rx) = watch::channel(false);
        let entry = Arc::new(Entry {
            id: id.clone(),
            owner: req.owner,
            run_id: req.run_id,
            label: req.spec.label(),
            source_kind: req.spec.kind(),
            started_at_ms: now_ms(),
            shared: shared.clone(),
            ctl: ctl_tx,
            done: done_rx,
        });
        let limits = self.limits.clone();
        let spec = req.spec;
        self.handle().spawn(async move {
            run_capture(spec, shared, ctl_rx, limits).await;
            let _ = done_tx.send(true);
        });
        entries.insert(id.clone(), entry.clone());
        drop(entries);
        self.remember(&id);
        Ok(entry.info())
    }

    fn remember(&self, id: &str) {
        let mut order = self.order.lock().unwrap_or_else(|p| p.into_inner());
        order.push(id.to_owned());
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let finished: Vec<String> = order
            .iter()
            .filter(|i| {
                entries
                    .get(*i)
                    .is_some_and(|e| lock(&e.shared).state.is_final())
            })
            .cloned()
            .collect();
        for old in finished
            .iter()
            .take(finished.len().saturating_sub(KEEP_FINISHED))
        {
            entries.remove(old);
            order.retain(|i| i != old);
        }
    }

    /// Asks the capture to stop and waits until it has (bounded).
    pub async fn stop(&self, id: &str) -> Result<CaptureInfo, CaptureError> {
        let e = self.entry(id)?;
        let _ = e.ctl.send(Control::Stop);
        let mut done = e.done.clone();
        let wait = self.limits.stop_grace + self.limits.drain_timeout + Duration::from_secs(5);
        let finished = self
            .on_runtime(async move {
                tokio::time::timeout(wait, done.wait_for(|d| *d))
                    .await
                    .is_ok()
            })
            .await;
        if !finished {
            return Err(CaptureError::Timeout);
        }
        Ok(e.info())
    }

    /// Stops every capture of `owner` (e.g. when another investigation opens).
    pub async fn stop_owner(&self, owner: &str) -> Vec<CaptureInfo> {
        let ids: Vec<String> = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|e| e.owner == owner)
            .map(|e| e.id.clone())
            .collect();
        let mut out = Vec::new();
        for id in ids {
            if let Ok(i) = self.stop(&id).await {
                out.push(i);
            }
        }
        out
    }

    pub async fn stop_all(&self) -> Vec<CaptureInfo> {
        let ids: Vec<String> = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .keys()
            .cloned()
            .collect();
        let mut out = Vec::new();
        for id in ids {
            if let Ok(i) = self.stop(&id).await {
                out.push(i);
            }
        }
        out
    }

    /// The Mac woke up: mark a gap and restart every running source.
    pub fn wake(&self) {
        for e in self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
        {
            let _ = e.ctl.send(Control::Wake);
        }
    }

    pub fn poll(&self, id: &str, after_seq: u64, max: usize) -> Result<Poll, CaptureError> {
        let e = self.entry(id)?;
        let (items, missed) = {
            let mut s = lock(&e.shared);
            s.update_rate();
            s.ring.after(after_seq, max.clamp(1, 5000))
        };
        Ok(Poll {
            items,
            missed,
            info: e.info(),
        })
    }

    /// Lines still in the buffer whose request id is `request_id` (or whose
    /// text contains it), oldest first, at most `max`.
    pub fn find(
        &self,
        id: &str,
        request_id: &str,
        max: usize,
    ) -> Result<(Vec<LiveItem>, CaptureInfo), CaptureError> {
        let e = self.entry(id)?;
        let items = {
            let s = lock(&e.shared);
            s.ring
                .iter()
                .filter(|i| i.kind == ItemKind::Line)
                .filter(|i| {
                    i.request_id.as_deref() == Some(request_id) || i.text.contains(request_id)
                })
                .take(max.clamp(1, 5000))
                .cloned()
                .collect()
        };
        Ok((items, e.info()))
    }

    /// Lines read within `window_ms` of `at_ms` (Mac clock, comparable
    /// across sources), nearest first, at most `max`.
    pub fn near(
        &self,
        id: &str,
        at_ms: i64,
        window_ms: i64,
        max: usize,
    ) -> Result<(Vec<LiveItem>, CaptureInfo), CaptureError> {
        let e = self.entry(id)?;
        let mut items: Vec<LiveItem> = {
            let s = lock(&e.shared);
            s.ring
                .iter()
                .filter(|i| i.kind == ItemKind::Line && (i.at_ms - at_ms).abs() <= window_ms)
                .cloned()
                .collect()
        };
        items.sort_by_key(|i| ((i.at_ms - at_ms).abs(), i.seq));
        items.truncate(max);
        items.sort_by_key(|i| i.seq);
        Ok((items, e.info()))
    }

    /// Items `from..=to` still in the buffer.
    pub fn range(
        &self,
        id: &str,
        from: u64,
        to: u64,
    ) -> Result<(Vec<LiveItem>, CaptureInfo), CaptureError> {
        let e = self.entry(id)?;
        let items = {
            let s = lock(&e.shared);
            s.ring
                .iter()
                .filter(|i| i.seq >= from && i.seq <= to)
                .cloned()
                .collect()
        };
        Ok((items, e.info()))
    }

    /// Field names to hide (JSON keys, `key=value` text) in captures started from now on.
    pub fn set_redact_fields(&self, fields: Vec<String>) {
        let clean: Vec<String> = fields
            .into_iter()
            .map(|f| f.trim().to_ascii_lowercase())
            .filter(|f| !f.is_empty())
            .collect();
        *self.redact_fields.lock().unwrap_or_else(|p| p.into_inner()) = Arc::new(clean);
    }

    /// Secret values (from the Keychain) to hide wherever they show up in a
    /// capture, running ones included. Kept in memory only.
    pub fn remember_secrets(&self, values: impl IntoIterator<Item = String>) {
        let mut known = self.secret_values.lock().unwrap_or_else(|p| p.into_inner());
        for v in values {
            if v.len() >= 4 && !known.contains(&v) && known.len() < 500 {
                known.push(v);
            }
        }
        // longest first, so a value containing another is hidden whole
        known.sort_by_key(|v| std::cmp::Reverse(v.len()));
    }

    /// Secret values remembered this session (to hide them in exports too).
    pub fn known_secrets(&self) -> Vec<String> {
        self.secret_values
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn info(&self, id: &str) -> Result<CaptureInfo, CaptureError> {
        Ok(self.entry(id)?.info())
    }

    pub fn list(&self, owner: Option<&str>) -> Vec<CaptureInfo> {
        let order = self.order.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        order
            .iter()
            .filter_map(|id| entries.get(id))
            .filter(|e| owner.is_none_or(|o| e.owner == o))
            .map(|e| e.info())
            .collect()
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        // child processes are `kill_on_drop`; tasks end with the runtime
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

// ---- the capture task -----------------------------------------------------------

type Framed = (u32, i64, RawLine);

/// Reads a stream, frames it and hands lines over without ever blocking on
/// the capture task: a full channel drops the line and counts it.
async fn read_stream(
    generation: u32,
    mut stream: Stream,
    tx: mpsc::Sender<Framed>,
    dropped: Arc<AtomicU64>,
    received: Arc<AtomicU64>,
    bytes_in: Arc<AtomicU64>,
    max_line: usize,
) {
    let mut framer = Framer::new(max_line);
    let mut buf = vec![0u8; 64 * 1024];
    let mut lines = Vec::new();
    let send = |line: RawLine, at: i64| {
        received.fetch_add(1, Ordering::Relaxed);
        if tx.try_send((generation, at, line)).is_err() {
            dropped.fetch_add(1, Ordering::Relaxed);
        }
    };
    loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                let at = now_ms();
                framer.push(&buf[..n], &mut lines);
                for l in lines.drain(..) {
                    send(l, at);
                }
            }
        }
    }
    if let Some(l) = framer.finish() {
        send(l, now_ms());
    }
}

async fn drain_stderr(mut stream: Stream, shared: Arc<Mutex<Shared>>, keep: usize) {
    let mut framer = Framer::new(2048);
    let mut buf = vec![0u8; 8192];
    let mut lines = Vec::new();
    loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => framer.push(&buf[..n], &mut lines),
        }
        if !lines.is_empty() {
            let mut s = lock(&shared);
            for l in lines.drain(..) {
                let text = redact_line(&String::from_utf8_lossy(&l.bytes)).0;
                s.stderr_tail.push_back(text);
                while s.stderr_tail.len() > keep {
                    s.stderr_tail.pop_front();
                }
            }
        }
    }
}

enum Outcome {
    Stop,
    Wake,
    Ended,
}

struct Gen {
    reader: tokio::task::JoinHandle<()>,
    /// The reader already completed (its handle must not be polled again).
    reader_done: bool,
    stderr: Option<tokio::task::JoinHandle<()>>,
    spawned: Spawned,
}

impl Gen {
    /// Ends the source and its reader; bounded.
    async fn end(mut self, limits: &Limits) -> Option<String> {
        let exit = match self.spawned.child.as_mut() {
            Some(c) => Some(c.terminate(limits.stop_grace).await),
            None => None,
        };
        if let Some(g) = self.spawned.generator.take() {
            g.abort();
        }
        if !self.reader_done
            && tokio::time::timeout(limits.drain_timeout, &mut self.reader)
                .await
                .is_err()
        {
            self.reader.abort();
        }
        if let Some(e) = self.stderr.take() {
            if tokio::time::timeout(limits.drain_timeout, e).await.is_err() {
                // the handle is dropped; the pipe closes with the child
            }
        }
        exit
    }
}

async fn run_capture(
    spec: SourceSpec,
    shared: Arc<Mutex<Shared>>,
    mut ctl: mpsc::UnboundedReceiver<Control>,
    limits: Limits,
) {
    let dropped = Arc::new(AtomicU64::new(0));
    let received = Arc::new(AtomicU64::new(0));
    let bytes_in = Arc::new(AtomicU64::new(0));
    let mut dropped_reported = 0u64;
    let (tx, mut rx) = mpsc::channel::<Framed>(limits.channel.max(1));
    let mut restarts = 0u32;
    let mut tick = tokio::time::interval(Duration::from_millis(100));

    // moves lines into the buffer; one lock per batch
    let absorb = |first: Option<Framed>,
                  rx: &mut mpsc::Receiver<Framed>,
                  current: u32,
                  dropped_reported: &mut u64| {
        let mut batch: Vec<Framed> = first.into_iter().collect();
        while batch.len() < 1024 {
            match rx.try_recv() {
                Ok(f) => batch.push(f),
                Err(_) => break,
            }
        }
        let mut s = lock(&shared);
        let d = dropped.load(Ordering::Relaxed);
        if d > *dropped_reported {
            let n = d - *dropped_reported;
            *dropped_reported = d;
            s.counters.dropped = d;
            s.push(LiveItem::marker(
                ItemKind::Gap,
                current,
                format!("{n} line(s) dropped: Branch Desk could not keep up with the source"),
            ));
        }
        s.counters.received = received.load(Ordering::Relaxed);
        s.counters.bytes_in = bytes_in.load(Ordering::Relaxed);
        s.ingest(batch, current);
    };
    let set_state = |st: CaptureState| lock(&shared).state = st;
    let note = |kind: ItemKind, generation: u32, text: String| {
        lock(&shared).push(LiveItem::marker(kind, generation, text))
    };

    let final_state = 'gens: loop {
        let generation = {
            let mut s = lock(&shared);
            s.generation += 1;
            s.generation
        };
        // a source that is away (device unplugged): wait, without using up restarts
        let mut waited = Duration::ZERO;
        let mut said: Option<String> = None;
        loop {
            match spec.ready().await {
                Ok(()) => break,
                Err(why) => {
                    if said.as_deref() != Some(why.as_str()) {
                        note(ItemKind::Lifecycle, generation, format!("Waiting: {why}"));
                        said = Some(why.clone());
                    }
                    if waited >= limits.source_wait {
                        note(
                            ItemKind::Gap,
                            generation,
                            format!("Gave up after {} s: {why}", waited.as_secs()),
                        );
                        break 'gens CaptureState::Stopped {
                            reason: format!(
                                "the source did not come back within {} s",
                                limits.source_wait.as_secs()
                            ),
                        };
                    }
                    set_state(CaptureState::Reconnecting {
                        attempt: restarts,
                        waiting: Some(why),
                    });
                    if wait_or_stop(&mut ctl, limits.ready_poll).await {
                        break 'gens CaptureState::Stopped {
                            reason: "stopped".into(),
                        };
                    }
                    waited += limits.ready_poll;
                }
            }
        }
        if said.is_some() {
            note(ItemKind::Lifecycle, generation, "The source is back".into());
        }
        let spawned = match source::spawn(&spec, generation).await {
            Ok(s) => s,
            Err(e) => {
                note(
                    ItemKind::Lifecycle,
                    generation,
                    format!("Could not start the source: {e}"),
                );
                restarts += 1;
                if restarts > limits.max_restarts || !spec.restartable() {
                    break 'gens CaptureState::Failed { message: e };
                }
                set_state(CaptureState::Reconnecting {
                    attempt: restarts,
                    waiting: None,
                });
                if wait_or_stop(&mut ctl, limits.restart_backoff * restarts).await {
                    break 'gens CaptureState::Stopped {
                        reason: "stopped".into(),
                    };
                }
                continue;
            }
        };
        let mut spawned = spawned;
        let reader = tokio::spawn(read_stream(
            generation,
            std::mem::replace(&mut spawned.stdout, Box::new(tokio::io::empty())),
            tx.clone(),
            dropped.clone(),
            received.clone(),
            bytes_in.clone(),
            limits.max_line_bytes,
        ));
        let stderr = spawned
            .stderr
            .take()
            .map(|e| tokio::spawn(drain_stderr(e, shared.clone(), limits.stderr_lines)));
        let mut current = Gen {
            reader,
            reader_done: false,
            stderr,
            spawned,
        };
        set_state(CaptureState::Running);
        note(
            ItemKind::Lifecycle,
            generation,
            match current.spawned.child.as_ref() {
                Some(c) => format!("Source started (generation {generation}, pid {})", c.pid()),
                None => format!("Source started (generation {generation})"),
            },
        );
        let gen_started = Instant::now();

        let outcome = loop {
            if current.reader_done && rx.is_empty() {
                break Outcome::Ended;
            }
            tokio::select! {
                biased;
                c = ctl.recv() => match c {
                    Some(Control::Wake) => break Outcome::Wake,
                    Some(Control::Stop) | None => break Outcome::Stop,
                },
                Some(f) = rx.recv() => absorb(Some(f), &mut rx, generation, &mut dropped_reported),
                _ = &mut current.reader, if !current.reader_done => current.reader_done = true,
                _ = tick.tick() => {
                    absorb(None, &mut rx, generation, &mut dropped_reported);
                    lock(&shared).update_rate();
                    // the child exited but something it started still holds stdout
                    if current.spawned.child.as_mut().is_some_and(|c| c.try_exit().is_some()) {
                        break Outcome::Ended;
                    }
                }
            }
        };

        match outcome {
            Outcome::Stop => {
                set_state(CaptureState::Stopping);
                let exit = current.end(&limits).await;
                absorb(None, &mut rx, generation, &mut dropped_reported);
                note(
                    ItemKind::Lifecycle,
                    generation,
                    match exit {
                        Some(x) => format!("Capture stopped; source ended with {x}"),
                        None => "Capture stopped".into(),
                    },
                );
                break 'gens CaptureState::Stopped {
                    reason: "stopped".into(),
                };
            }
            Outcome::Wake => {
                let exit = current.end(&limits).await;
                absorb(None, &mut rx, generation, &mut dropped_reported);
                let _ = exit;
                note(
                    ItemKind::Gap,
                    generation,
                    "The Mac was asleep: lines from that time may be missing. Reconnecting the source.".into(),
                );
                continue 'gens;
            }
            Outcome::Ended => {
                if let Some(c) = current.spawned.child.as_mut() {
                    c.wait_exit(limits.stop_grace).await;
                }
                // exit status, and the rest of its process group is ended
                let exit = current.end(&limits).await;
                absorb(None, &mut rx, generation, &mut dropped_reported);
                if gen_started.elapsed() >= limits.healthy_after {
                    restarts = 0;
                }
                restarts += 1;
                let how = exit.map(|x| format!(" ({x})")).unwrap_or_default();
                if !spec.restartable() {
                    note(
                        ItemKind::Gap,
                        generation,
                        format!(
                            "The service exited{how}. Branch Desk does not run it again on its own; press Start to run it again."
                        ),
                    );
                    break 'gens CaptureState::Stopped {
                        reason: format!("the service exited{how}"),
                    };
                }
                if restarts > limits.max_restarts {
                    let (text, reason) = if limits.max_restarts == 0 {
                        (
                            format!("The source ended{how}."),
                            "the source ended".to_owned(),
                        )
                    } else {
                        let r = format!("the source ended {restarts} times in a row");
                        (
                            format!("The source ended{how}: {r}, so the capture stopped."),
                            r,
                        )
                    };
                    note(ItemKind::Gap, generation, text);
                    break 'gens CaptureState::Stopped { reason };
                }
                note(
                    ItemKind::Gap,
                    generation,
                    format!("The source ended{how}. Reconnecting (attempt {restarts})."),
                );
                set_state(CaptureState::Reconnecting {
                    attempt: restarts,
                    waiting: None,
                });
                if wait_or_stop(&mut ctl, limits.restart_backoff * restarts).await {
                    break 'gens CaptureState::Stopped {
                        reason: "stopped".into(),
                    };
                }
            }
        }
    };

    // late lines from the last generation are counted, not shown
    while let Ok((_, _, _)) = rx.try_recv() {
        lock(&shared).counters.stale += 1;
    }
    let recorder = lock(&shared).recorder.take();
    let recorder = match recorder {
        Some(mut r) => tokio::task::spawn_blocking(move || {
            r.finish(Duration::from_secs(3));
            r
        })
        .await
        .ok(),
        None => None,
    };
    let mut s = lock(&shared);
    s.recorder = recorder;
    s.counters.received = received.load(Ordering::Relaxed);
    s.counters.dropped = dropped.load(Ordering::Relaxed);
    s.update_rate();
    s.rate = 0.0;
    s.state = final_state;
}

/// Sleeps `d`; returns true if a stop arrived meanwhile.
async fn wait_or_stop(ctl: &mut mpsc::UnboundedReceiver<Control>, d: Duration) -> bool {
    let sleep = tokio::time::sleep(d);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = &mut sleep => return false,
            c = ctl.recv() => match c {
                Some(Control::Wake) => continue,
                Some(Control::Stop) | None => return true,
            },
        }
    }
}

#[cfg(test)]
mod tests;
