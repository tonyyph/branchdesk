//! Backend sources (a log file to tail, a service to run), the fields the
//! workspace wants hidden, and correlation of mobile and backend lines.
//!
//! Paths of files and programs come only from native pickers run in Rust.
//! The WebView may rename a source, edit a service's arguments and pick its
//! working folder (picker again); it never names a file or program to open.
//! A service runs only when the user presses Start and is never restarted
//! on its own.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::capture::CaptureHost;
use super::dto::{CommandError, DTO_VERSION};
use super::workspace::{PinDto, StoreState};
use crate::capture::source::{ServiceSpec, SourceSpec, TailSpec};
use crate::capture::{CaptureInfo, ItemKind, LiveItem};
use crate::storage::backend::BackendSource;
use crate::storage::{NewEvidence, Store};

pub const REDACT_SETTING: &str = "redact_fields";

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

// ---- configured fields ----------------------------------------------------------------

pub fn redact_fields(store: &mut Store) -> Result<Vec<String>, CommandError> {
    Ok(store
        .setting(REDACT_SETTING)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

pub fn set_redact_fields(
    store: &mut Store,
    host: &CaptureHost,
    fields: &[String],
) -> Result<Vec<String>, CommandError> {
    let mut clean: Vec<String> = Vec::new();
    for f in fields {
        let f = f.trim();
        if f.is_empty() {
            continue;
        }
        if f.len() > 64
            || !f
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        {
            return Err(invalid(format!(
                "{f:?} is not a field name (letters, digits, _ - .)"
            )));
        }
        if !clean.iter().any(|c| c.eq_ignore_ascii_case(f)) {
            clean.push(f.to_owned());
        }
    }
    if clean.len() > 100 {
        return Err(invalid("at most 100 fields"));
    }
    store.set_setting(
        REDACT_SETTING,
        Some(&serde_json::to_string(&clean).unwrap_or_default()),
    )?;
    host.supervisor.set_redact_fields(clean.clone());
    Ok(clean)
}

#[tauri::command]
pub async fn redact_fields_get(
    store: tauri::State<'_, StoreState>,
) -> Result<Vec<String>, CommandError> {
    store.with(redact_fields)
}

/// Applies to captures started from now on and to every HTTP send.
#[tauri::command]
pub async fn redact_fields_set(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    fields: Vec<String>,
) -> Result<Vec<String>, CommandError> {
    store.with(|s| set_redact_fields(s, &host, &fields))
}

// ---- sources --------------------------------------------------------------------------

/// Builds the capture source for a saved backend source.
pub fn resolve_source(
    store: &mut Store,
    source_id: &str,
    from_start: bool,
) -> Result<SourceSpec, CommandError> {
    let src = store.backend_source(source_id)?;
    Ok(match src.kind.as_str() {
        "file" => SourceSpec::Tail(TailSpec {
            name: src.name,
            path: PathBuf::from(src.path),
            from_start,
            poll: Duration::from_millis(100),
        }),
        _ => SourceSpec::Service(ServiceSpec {
            name: src.name,
            executable: PathBuf::from(src.path),
            args: src.args,
            cwd: src.cwd.map(PathBuf::from),
        }),
    })
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

#[tauri::command]
pub async fn backend_sources(
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Vec<BackendSource>, CommandError> {
    store.with(|s| Ok(s.backend_sources(&workspace_id)?))
}

/// Native picker for a log file; it becomes a saved `file` source.
#[tauri::command]
pub async fn backend_choose_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Option<BackendSource>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Choose a backend log file (JSON lines)")
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| invalid(e.to_string()))?;
    if !path.is_file() {
        return Err(invalid(format!("{} is not a file", path.display())));
    }
    let name = file_name(&path);
    store.with(|s| {
        Ok(Some(s.add_backend_source(
            &workspace_id,
            "file",
            &name,
            &path.display().to_string(),
            &[],
            None,
        )?))
    })
}

/// Native picker for a program to run as a service (arguments are added after).
#[tauri::command]
pub async fn backend_choose_service<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Option<BackendSource>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Choose the program that runs your backend")
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| invalid(e.to_string()))?;
    check_executable(&path)?;
    let name = file_name(&path);
    let cwd = path.parent().map(|p| p.display().to_string());
    store.with(|s| {
        Ok(Some(s.add_backend_source(
            &workspace_id,
            "service",
            &name,
            &path.display().to_string(),
            &[],
            cwd.as_deref(),
        )?))
    })
}

pub fn check_executable(path: &std::path::Path) -> Result<(), CommandError> {
    use std::os::unix::fs::PermissionsExt;
    let m = std::fs::metadata(path).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    if !m.is_file() || m.permissions().mode() & 0o111 == 0 {
        return Err(invalid(format!(
            "{} is not an executable file",
            path.display()
        )));
    }
    Ok(())
}

/// Native folder picker for a service's working folder.
#[tauri::command]
pub async fn backend_choose_cwd<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    source_id: String,
) -> Result<Option<BackendSource>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Choose the folder the service runs in")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| invalid(e.to_string()))?;
    store.with(|s| {
        let src = s.backend_source(&source_id)?;
        Ok(Some(s.update_backend_source(
            &source_id,
            &src.name,
            &src.args,
            Some(&path.display().to_string()),
        )?))
    })
}

/// Name and arguments (the path stays what the picker chose).
#[tauri::command]
pub async fn backend_update_source(
    store: tauri::State<'_, StoreState>,
    source_id: String,
    name: String,
    args: Vec<String>,
) -> Result<BackendSource, CommandError> {
    store.with(|s| {
        let src = s.backend_source(&source_id)?;
        if src.kind == "file" && !args.is_empty() {
            return Err(invalid("a log file takes no arguments"));
        }
        Ok(s.update_backend_source(&source_id, &name, &args, src.cwd.as_deref())?)
    })
}

#[tauri::command]
pub async fn backend_delete_source(
    store: tauri::State<'_, StoreState>,
    source_id: String,
) -> Result<(), CommandError> {
    store.with(|s| Ok(s.delete_backend_source(&source_id)?))
}

/// Smoke only: the log file the smoke script writes (`BRANCHDESK_SMOKE_BACKEND_LOG`).
#[tauri::command]
pub async fn smoke_backend_source(
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Option<BackendSource>, CommandError> {
    if !super::SMOKE.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(None);
    }
    let Ok(path) = crate::harness::var("BRANCHDESK_SMOKE_BACKEND_LOG") else {
        return Ok(None);
    };
    store.with(|s| {
        if let Some(existing) = s
            .backend_sources(&workspace_id)?
            .into_iter()
            .find(|b| b.path == path)
        {
            return Ok(Some(existing));
        }
        Ok(Some(s.add_backend_source(
            &workspace_id,
            "file",
            "api.jsonl (smoke)",
            &path,
            &[],
            None,
        )?))
    })
}

/// Smoke only: where the smoke's fake backend listens.
#[tauri::command]
pub fn smoke_backend_url() -> Option<String> {
    if !super::SMOKE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    crate::harness::var("BRANCHDESK_SMOKE_BACKEND_URL").ok()
}

// ---- correlation ------------------------------------------------------------------------

/// Which side of the request a source is on.
pub fn side(source_kind: &str) -> &'static str {
    match source_kind {
        "android" | "ios" => "mobile",
        "file" | "service" => "backend",
        _ => "other",
    }
}

#[derive(Debug, Serialize)]
pub struct SourceLines {
    pub capture_id: String,
    pub label: String,
    pub source_kind: String,
    /// `mobile`, `backend` or `other`
    pub side: &'static str,
    pub items: Vec<LiveItem>,
}

#[derive(Debug, Serialize)]
pub struct CorrelationDto {
    pub dto_version: u32,
    pub request_id: String,
    /// Lines that carry the request id, per capture of the investigation.
    pub matches: Vec<SourceLines>,
    /// Sends from the HTTP view with this correlation id.
    pub exchanges: Vec<crate::storage::backend::HttpExchange>,
    /// When no backend line carries the id: backend lines read close in
    /// time to the anchor line. Not proof; they can be linked by hand.
    pub near_in_time: Vec<SourceLines>,
    pub window_ms: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LineRef {
    pub capture_id: String,
    pub seq: u64,
}

pub const NEAR_WINDOW_MS: i64 = 2000;

pub fn correlate(
    store: &mut Store,
    host: &CaptureHost,
    investigation_id: &str,
    request_id: &str,
    anchor: Option<&LineRef>,
) -> Result<CorrelationDto, CommandError> {
    let request_id = request_id.trim();
    if request_id.is_empty() || request_id.len() > 200 {
        return Err(invalid("type a request id (at most 200 characters)"));
    }
    let captures: Vec<CaptureInfo> = host.supervisor.list(Some(investigation_id));
    let mut matches = Vec::new();
    for c in &captures {
        let (items, _) = host.supervisor.find(&c.id, request_id, 500)?;
        // exact field match first; a mention in free text counts too
        if !items.is_empty() {
            matches.push(SourceLines {
                capture_id: c.id.clone(),
                label: c.label.clone(),
                source_kind: c.source_kind.clone(),
                side: side(&c.source_kind),
                items,
            });
        }
    }
    let exchanges = store.exchanges_by_correlation(investigation_id, request_id)?;
    let backend_found = matches.iter().any(|m| m.side == "backend");
    let mut near_in_time = Vec::new();
    if !backend_found {
        if let Some(a) = anchor {
            let at = host
                .supervisor
                .range(&a.capture_id, a.seq, a.seq)?
                .0
                .first()
                .map(|i| i.at_ms)
                .ok_or_else(|| CommandError {
                    code: "not_found",
                    message: "that line has left the live buffer".into(),
                })?;
            for c in captures
                .iter()
                .filter(|c| side(&c.source_kind) == "backend")
            {
                let (items, _) = host.supervisor.near(&c.id, at, NEAR_WINDOW_MS, 20)?;
                if !items.is_empty() {
                    near_in_time.push(SourceLines {
                        capture_id: c.id.clone(),
                        label: c.label.clone(),
                        source_kind: c.source_kind.clone(),
                        side: "backend",
                        items,
                    });
                }
            }
        }
    }
    Ok(CorrelationDto {
        dto_version: DTO_VERSION,
        request_id: request_id.to_owned(),
        matches,
        exchanges,
        near_in_time,
        window_ms: NEAR_WINDOW_MS,
    })
}

#[tauri::command]
pub async fn correlate_request(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
    request_id: String,
    anchor: Option<LineRef>,
) -> Result<CorrelationDto, CommandError> {
    store.with(|s| correlate(s, &host, &investigation_id, &request_id, anchor.as_ref()))
}

/// Pins two lines the user linked by hand because they are close in time
/// (no shared id). The evidence says so.
pub fn pin_link(
    store: &mut Store,
    host: &CaptureHost,
    investigation_id: &str,
    a: &LineRef,
    b: &LineRef,
    note_body: Option<&str>,
) -> Result<PinDto, CommandError> {
    let one = |r: &LineRef| -> Result<(LiveItem, CaptureInfo), CommandError> {
        let (items, info) = host.supervisor.range(&r.capture_id, r.seq, r.seq)?;
        if info.owner != investigation_id {
            return Err(invalid("that capture belongs to another investigation"));
        }
        let item = items
            .into_iter()
            .find(|i| i.kind == ItemKind::Line)
            .ok_or_else(|| CommandError {
                code: "not_found",
                message: "that line has left the live buffer".into(),
            })?;
        Ok((item, info))
    };
    let (ia, ca) = one(a)?;
    let (ib, cb) = one(b)?;
    if a.capture_id == b.capture_id {
        return Err(invalid("link lines of two different sources"));
    }
    let delta = ib.at_ms - ia.at_ms;
    let evidence = NewEvidence {
        kind: "manual_link".into(),
        title: format!(
            "Linked by hand: {} ↔ {} ({} ms apart, no shared id)",
            ca.label,
            cb.label,
            delta.abs()
        ),
        snapshot: json!({
            "schema": 1,
            "basis": "time",
            "delta_ms": delta,
            "a": {"source": ca.label, "source_kind": ca.source_kind, "line": ia},
            "b": {"source": cb.label, "source_kind": cb.source_kind, "line": ib},
        }),
        provenance: json!({"a": a, "b": b, "linked_by": "user"}),
        live_ref: None,
    };
    let (evidence, note) = store.pin(investigation_id, evidence, note_body)?;
    Ok(PinDto {
        dto_version: DTO_VERSION,
        evidence,
        note,
    })
}

#[tauri::command]
pub async fn pin_manual_link(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    investigation_id: String,
    a: LineRef,
    b: LineRef,
    note_body: Option<String>,
) -> Result<PinDto, CommandError> {
    store.with(|s| pin_link(s, &host, &investigation_id, &a, &b, note_body.as_deref()))
}
