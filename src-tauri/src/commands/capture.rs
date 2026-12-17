//! Live capture over IPC. The WebView chooses among sources Rust knows
//! (synthetic profiles today, adb in stage 08); it never passes a command
//! line. The UI pulls batches with `capture_poll`, so there is no message
//! per line and a slow UI cannot slow the capture.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::Manager;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::capture::recorder::{RecordStatus, file_opener};
use crate::capture::source::{Profile, SourceSpec, SyntheticSpec};
use crate::capture::{
    CaptureError, CaptureInfo, Limits, LiveItem, RecordTarget, StartRequest, Supervisor,
};
use crate::storage::{NewRun, Persistence, Run, RunSource, Store};

impl From<CaptureError> for CommandError {
    fn from(e: CaptureError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

/// The supervisor plus where recordings go.
pub struct CaptureHost {
    pub supervisor: Supervisor,
    pub data_dir: PathBuf,
}

impl CaptureHost {
    pub fn new(data_dir: &Path) -> std::io::Result<Self> {
        Ok(Self {
            supervisor: Supervisor::new(Limits::default())?,
            data_dir: data_dir.to_owned(),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRequest {
    Synthetic {
        profile: Profile,
        rate_per_sec: u32,
    },
    /// Logs of one Android device; optionally one app and/or one tag.
    Android {
        serial: String,
        package: Option<String>,
        tag: Option<String>,
    },
    /// A saved backend source: a log file to tail or a service to run.
    Backend {
        source_id: String,
        #[serde(default)]
        from_start: bool,
    },
    /// Unified logs of a booted iOS Simulator; optionally one process / subsystem.
    Ios {
        udid: String,
        process: Option<String>,
        subsystem: Option<String>,
    },
    /// Native smoke only: a shell script the smoke harness wrote
    /// (`BRANCHDESK_SMOKE_CHILD`), to check child cleanup for real.
    SmokeProcess,
}

pub fn resolve(req: &SourceRequest, smoke: bool) -> Result<SourceSpec, CommandError> {
    match req {
        SourceRequest::Synthetic {
            profile,
            rate_per_sec,
        } => {
            if !(1..=20_000).contains(rate_per_sec) {
                return Err(CommandError {
                    code: "invalid",
                    message: "rate must be between 1 and 20000 lines/s".into(),
                });
            }
            Ok(SourceSpec::Synthetic(SyntheticSpec {
                profile: profile.clone(),
                rate_per_sec: *rate_per_sec,
                lines_before_exit: Some(500),
            }))
        }
        SourceRequest::Ios { .. } => Err(CommandError {
            code: "invalid",
            message: "iOS sources are resolved with the simulator list".into(),
        }),
        SourceRequest::Backend { .. } => Err(CommandError {
            code: "invalid",
            message: "backend sources are resolved with the store".into(),
        }),
        SourceRequest::Android { .. } => Err(CommandError {
            code: "invalid",
            message: "Android sources are resolved with the device list".into(),
        }),
        SourceRequest::SmokeProcess => {
            let script = crate::harness::var("BRANCHDESK_SMOKE_CHILD")
                .ok()
                .filter(|_| smoke)
                .ok_or(CommandError {
                    code: "invalid",
                    message: "this source is only available in the native smoke test".into(),
                })?;
            Ok(SourceSpec::Process {
                label: "Smoke child process".into(),
                argv: vec!["/bin/sh".into(), script],
            })
        }
    }
}

/// Every source the WebView may ask for, checked and built in Rust.
/// `configured`: the adb the user chose, if any.
pub async fn resolve_request(
    req: &SourceRequest,
    configured: Option<std::path::PathBuf>,
    smoke: bool,
) -> Result<SourceSpec, CommandError> {
    match req {
        SourceRequest::Android {
            serial,
            package,
            tag,
        } => {
            let blank = |v: &Option<String>| {
                v.as_deref()
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
            };
            super::android::resolve(
                configured,
                serial,
                blank(package).as_deref(),
                blank(tag).as_deref(),
            )
            .await
        }
        SourceRequest::Ios {
            udid,
            process,
            subsystem,
        } => {
            let blank = |v: &Option<String>| {
                v.as_deref()
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
            };
            super::ios::resolve(udid, blank(process).as_deref(), blank(subsystem).as_deref()).await
        }
        other => resolve(other, smoke),
    }
}

#[derive(Debug, Serialize)]
pub struct CaptureDto {
    pub dto_version: u32,
    #[serde(flatten)]
    pub info: CaptureInfo,
}

#[derive(Debug, Serialize)]
pub struct CaptureStopDto {
    pub dto_version: u32,
    pub capture: CaptureInfo,
    /// The run after stopping: `recorded` when the recording kept lines.
    pub run: Option<Run>,
}

#[derive(Debug, Serialize)]
pub struct PollDto {
    pub dto_version: u32,
    pub items: Vec<LiveItem>,
    pub missed: u64,
    pub info: CaptureInfo,
}

// ---- pure parts (testable without Tauri) ---------------------------------------------

/// Creates the run (temporary until its recording is kept) and starts the capture.
pub fn start(
    store: &mut Store,
    host: &CaptureHost,
    investigation_id: &str,
    spec: SourceSpec,
    record: bool,
) -> Result<CaptureInfo, CommandError> {
    store.investigation(investigation_id)?;
    let run = store.add_run(
        investigation_id,
        &NewRun {
            label: format!("Live: {}", spec.label()),
            role: None,
            persistence: Persistence::Temporary,
            origin: json!({"kind": "capture", "source": spec.label(), "source_kind": spec.kind(), "recording": record}),
            event_count: 0,
            sources: vec![RunSource {
                source_id: match &spec {
                    SourceSpec::Synthetic(_) => "synthetic".into(),
                    SourceSpec::Process { .. } => "process".into(),
                    SourceSpec::Adb(a) => format!("android:{}", a.serial),
                    SourceSpec::Tail(t) => format!("file:{}", t.name),
                    SourceSpec::Service(v) => format!("service:{}", v.name),
                    SourceSpec::Simctl(v) => format!("ios:{}", v.udid),
                },
                kind: match &spec {
                    SourceSpec::Adb(_) | SourceSpec::Simctl(_) => "mobile".into(),
                    SourceSpec::Tail(_) | SourceSpec::Service(_) => "backend".into(),
                    _ => "tool".into(),
                },
                event_count: 0,
            }],
        },
    )?;
    let target = record.then(|| RecordTarget {
        path: host
            .data_dir
            .join("captures")
            .join(format!("{}.jsonl", run.id)),
        opener: file_opener(),
    });
    match host.supervisor.start(StartRequest {
        owner: investigation_id.to_owned(),
        run_id: Some(run.id.clone()),
        spec,
        record: target,
    }) {
        Ok(info) => Ok(info),
        Err(e) => {
            let _ = store.delete_run(&run.id);
            Err(e.into())
        }
    }
}

/// After a capture ended: event count and counters on the run; a recording
/// that kept lines makes the run `recorded`.
pub fn finalize(store: &mut Store, info: &CaptureInfo) -> Result<Option<Run>, CommandError> {
    let Some(run_id) = &info.run_id else {
        return Ok(None);
    };
    let Ok(run) = store.run(run_id) else {
        return Ok(None);
    };
    let mut origin = run.origin.clone();
    origin["capture_id"] = json!(info.id);
    origin["counters"] = serde_json::to_value(&info.counters).unwrap_or_default();
    origin["generations"] = json!(info.generation);
    origin["state"] = serde_json::to_value(&info.state).unwrap_or_default();
    if let Some(r) = &info.recording {
        origin["recording"] = serde_json::to_value(r).unwrap_or_default();
    }
    let run = store.update_run(run_id, info.counters.accepted as i64, &origin)?;
    let kept = info.recording.as_ref().is_some_and(|r| {
        r.lines > 0
            && matches!(
                r.status,
                RecordStatus::Finished | RecordStatus::LimitReached | RecordStatus::DiskFull
            )
    });
    Ok(Some(if kept {
        store.record_run(&run.id)?
    } else {
        run
    }))
}

// ---- commands ---------------------------------------------------------------------

#[tauri::command]
pub async fn capture_start(
    app: tauri::AppHandle,
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
    source: SourceRequest,
    record: bool,
) -> Result<CaptureDto, CommandError> {
    let configured = store.with(super::android::chosen)?;
    let smoke = super::SMOKE.load(std::sync::atomic::Ordering::Relaxed);
    let spec = match &source {
        SourceRequest::Backend {
            source_id,
            from_start,
        } => store.with(|s| super::backend::resolve_source(s, source_id, *from_start))?,
        other => resolve_request(other, configured, smoke).await?,
    };
    let info = store.with(|s| start(s, &host, &investigation_id, spec, record))?;
    // Git context at run start, off the IPC path (stage 06 adapter, read-only)
    if let Some(run_id) = info.run_id.clone() {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let state = app.state::<StoreState>();
            let Ok((ws, root)) = state.with(|s| super::git::root_for_run(s, &run_id)) else {
                return;
            };
            let Ok(git) = crate::sources::git::GitRunner::discover() else {
                return;
            };
            if let Ok(snap) = crate::sources::git::capture(&git, Path::new(&root)) {
                let _ = state.with(|s| super::git::store_capture(s, &ws, &run_id, &snap));
            }
        });
    }
    Ok(CaptureDto {
        dto_version: DTO_VERSION,
        info,
    })
}

#[tauri::command]
pub async fn capture_stop(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    capture_id: String,
) -> Result<CaptureStopDto, CommandError> {
    let info = host.supervisor.stop(&capture_id).await?;
    let run = store.with(|s| finalize(s, &info))?;
    Ok(CaptureStopDto {
        dto_version: DTO_VERSION,
        capture: info,
        run,
    })
}

/// Stops every capture of an investigation (the UI calls this before it
/// opens another one).
#[tauri::command]
pub async fn capture_stop_investigation(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
) -> Result<Vec<CaptureInfo>, CommandError> {
    let stopped = host.supervisor.stop_owner(&investigation_id).await;
    for i in &stopped {
        store.with(|s| finalize(s, i))?;
    }
    Ok(stopped)
}

#[tauri::command]
pub async fn capture_poll(
    host: tauri::State<'_, CaptureHost>,
    capture_id: String,
    after_seq: u64,
    max: usize,
) -> Result<PollDto, CommandError> {
    let p = host.supervisor.poll(&capture_id, after_seq, max)?;
    Ok(PollDto {
        dto_version: DTO_VERSION,
        items: p.items,
        missed: p.missed,
        info: p.info,
    })
}

#[tauri::command]
pub async fn capture_list(
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
) -> Result<Vec<CaptureInfo>, CommandError> {
    Ok(host.supervisor.list(Some(&investigation_id)))
}

#[derive(Debug, Serialize)]
pub struct FindDto {
    pub dto_version: u32,
    pub request_id: String,
    pub items: Vec<LiveItem>,
    pub info: CaptureInfo,
}

/// Lines of a capture that carry `request_id` (still in its buffer).
#[tauri::command]
pub async fn capture_find(
    host: tauri::State<'_, CaptureHost>,
    capture_id: String,
    request_id: String,
) -> Result<FindDto, CommandError> {
    let request_id = request_id.trim().to_owned();
    if request_id.is_empty() || request_id.len() > 200 {
        return Err(CommandError {
            code: "invalid",
            message: "type a request id (at most 200 characters)".into(),
        });
    }
    let (items, info) = host.supervisor.find(&capture_id, &request_id, 2000)?;
    Ok(FindDto {
        dto_version: DTO_VERSION,
        request_id,
        items,
        info,
    })
}

pub const PIN_MAX_LINES: usize = 200;

/// Pins lines `from..=to` of a capture as evidence (the sanitized text as
/// shown, with device time, level, tag, pid), with an optional first note.
pub fn pin_lines(
    store: &mut Store,
    host: &CaptureHost,
    investigation_id: &str,
    capture_id: &str,
    from_seq: u64,
    to_seq: u64,
    note_body: Option<&str>,
) -> Result<super::workspace::PinDto, CommandError> {
    let invalid = |m: String| CommandError {
        code: "invalid",
        message: m,
    };
    if to_seq < from_seq {
        return Err(invalid("the last line is before the first".into()));
    }
    let (items, info) = host.supervisor.range(capture_id, from_seq, to_seq)?;
    let lines: Vec<&LiveItem> = items
        .iter()
        .filter(|i| i.kind != crate::capture::ItemKind::Lifecycle || to_seq == from_seq)
        .collect();
    if lines.is_empty() {
        return Err(CommandError {
            code: "not_found",
            message: "those lines have left the live buffer".into(),
        });
    }
    if lines.len() > PIN_MAX_LINES {
        return Err(invalid(format!(
            "pin at most {PIN_MAX_LINES} lines at once ({} selected)",
            lines.len()
        )));
    }
    if info.owner != investigation_id {
        return Err(invalid(
            "this capture belongs to another investigation".into(),
        ));
    }
    let mut ids: Vec<&str> = lines
        .iter()
        .filter_map(|i| i.request_id.as_deref())
        .collect();
    ids.dedup();
    let title = match (lines.len(), ids.as_slice()) {
        (1, _) => format!("1 line from {}", info.label),
        (n, [one]) => format!("{n} lines of request {one} from {}", info.label),
        (n, _) => format!("{n} lines from {}", info.label),
    };
    let evidence = crate::storage::NewEvidence {
        kind: "log_lines".into(),
        title,
        snapshot: json!({
            "schema": 1,
            "source": info.label,
            "lines": lines,
        }),
        provenance: json!({
            "capture_id": info.id,
            "run_id": info.run_id,
            "from_seq": from_seq,
            "to_seq": to_seq,
            "generations": lines.iter().map(|i| i.generation).collect::<std::collections::BTreeSet<_>>(),
        }),
        live_ref: Some(json!({"capture_id": info.id, "from_seq": from_seq, "to_seq": to_seq})),
    };
    let (evidence, note) = store.pin(investigation_id, evidence, note_body)?;
    Ok(super::workspace::PinDto {
        dto_version: DTO_VERSION,
        evidence,
        note,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pin_capture_lines(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
    capture_id: String,
    from_seq: u64,
    to_seq: u64,
    note_body: Option<String>,
) -> Result<super::workspace::PinDto, CommandError> {
    store.with(|s| {
        pin_lines(
            s,
            &host,
            &investigation_id,
            &capture_id,
            from_seq,
            to_seq,
            note_body.as_deref(),
        )
    })
}

/// Same path as a real wake notification (not wired to macOS yet).
#[tauri::command]
pub async fn capture_simulate_wake(
    host: tauri::State<'_, CaptureHost>,
) -> Result<(), CommandError> {
    host.supervisor.wake();
    Ok(())
}

/// App exit: stop every capture (children ended, recordings flushed). Bounded.
pub fn shutdown<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let (Some(host), Some(store)) = (
        app.try_state::<CaptureHost>(),
        app.try_state::<StoreState>(),
    ) else {
        return;
    };
    let sup = &host.supervisor;
    let stopped = sup.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(4), sup.stop_all()).await
    });
    for i in stopped.unwrap_or_default() {
        let _ = store.with(|s| finalize(s, &i));
    }
}
