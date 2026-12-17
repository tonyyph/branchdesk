//! Importing a run file: for teams that do not use the helper yet. A file of
//! event-contract v1 lines (any sources, e.g. a phone's and a backend's
//! events of one run) becomes a recorded run of the investigation, compared
//! like any other. The file comes from the native picker; Branch Desk keeps a
//! copy, so the original can move or change.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

use serde::Serialize;
use serde_json::json;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::domain::event::Event;
use crate::sources::jsonl::{ParseLimits, parse_jsonl};
use crate::storage::{NewRun, Persistence, Run, RunSource, Store};

pub const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct ImportedDto {
    pub dto_version: u32,
    pub run: Run,
    pub events: usize,
    pub sources: Vec<RunSource>,
    /// Lines that did not parse: line number and reason (never their content).
    pub errors: Vec<String>,
    pub errors_total: usize,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

/// Parses a run file (with Branch Desk's own parser and limits).
pub fn parse_file(path: &Path) -> Result<(Vec<Event>, Vec<String>, usize), CommandError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| invalid(format!("{} cannot be read: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(invalid(format!("{} is not a file", path.display())));
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(invalid(format!(
            "the file is larger than {} MB",
            MAX_IMPORT_BYTES / (1024 * 1024)
        )));
    }
    let f = std::fs::File::open(path).map_err(|e| invalid(e.to_string()))?;
    let out = parse_jsonl(BufReader::new(f), ParseLimits::default(), None)
        .map_err(|e| invalid(e.to_string()))?;
    let total = out.errors.len() + out.errors_omitted;
    let errors = out
        .errors
        .iter()
        .take(10)
        .map(|e| format!("line {}: {} ({})", e.line, e.message, e.kind.as_str()))
        .collect();
    Ok((out.events, errors, total))
}

pub fn import_file(
    store: &mut Store,
    data_dir: &Path,
    investigation_id: &str,
    path: &Path,
) -> Result<ImportedDto, CommandError> {
    store.investigation(investigation_id)?;
    let (events, errors, errors_total) = parse_file(path)?;
    if events.is_empty() {
        return Err(CommandError {
            code: "no_events",
            message: format!(
                "no event in {} could be read{}. Each line must be one JSON event (contract v1, see the ledger demo README).",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                errors
                    .first()
                    .map(|e| format!("; first problem: {e}"))
                    .unwrap_or_default()
            ),
        });
    }
    let mut per_source: BTreeMap<(String, String), i64> = BTreeMap::new();
    let mut run_ids: Vec<String> = Vec::new();
    for e in &events {
        *per_source
            .entry((e.source.id.clone(), e.source.kind.as_str().to_owned()))
            .or_insert(0) += 1;
        if !run_ids.contains(&e.run_id) {
            run_ids.push(e.run_id.clone());
        }
    }
    let sources: Vec<RunSource> = per_source
        .into_iter()
        .map(|((source_id, kind), event_count)| RunSource {
            source_id,
            kind,
            event_count,
        })
        .collect();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "run.jsonl".into());
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "run".into());
    let label = if run_ids.len() == 1 && run_ids[0] != stem {
        format!("Imported: {stem} ({})", run_ids[0])
    } else {
        format!("Imported: {stem}")
    };
    let run = store.add_run(
        investigation_id,
        &NewRun {
            label,
            role: None,
            persistence: Persistence::Recorded,
            // the file name and counts only, never content
            origin: json!({"kind": "import", "file": file_name, "run_ids": run_ids, "events": events.len(), "parse_errors": errors_total, "imported_at": crate::capture::now_ms()}),
            event_count: events.len() as i64,
            sources: sources.clone(),
        },
    )?;
    let dir = data_dir.join("imports");
    // Branch Desk's copy holds the events it accepted, as parsed and scrubbed:
    // never the original bytes, which may carry lines refused for unredacted
    // secrets (release gate A3, tests/secret_canary.rs).
    let copy = (|| -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(format!("{}.jsonl", run.id));
        let tmp = dir.join(format!("{}.jsonl.part", run.id));
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        for e in &events {
            serde_json::to_writer(&mut f, e)?;
            f.write_all(b"\n")?;
        }
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&tmp, &target)
    })();
    if let Err(e) = copy {
        let _ = store.delete_run(&run.id);
        return Err(invalid(format!(
            "the file could not be copied into Branch Desk's data folder: {e}"
        )));
    }
    Ok(ImportedDto {
        dto_version: DTO_VERSION,
        run,
        events: events.len(),
        sources,
        errors,
        errors_total,
    })
}

/// Events of an imported run (from Branch Desk's copy).
pub fn imported_events(data_dir: &Path, run_id: &str) -> Result<Vec<Event>, CommandError> {
    Ok(parse_file(&data_dir.join("imports").join(format!("{run_id}.jsonl")))?.0)
}

#[tauri::command]
pub async fn import_run_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
) -> Result<Option<ImportedDto>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    if let Some(path) = smoke_pick() {
        return store
            .with(|s| import_file(s, &host.data_dir, &investigation_id, &path))
            .map(Some);
    }
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Import a run file (JSON lines, event contract v1)")
        .add_filter("JSON lines", &["jsonl", "json", "ndjson", "log", "txt"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| invalid(e.to_string()))?;
    store
        .with(|s| import_file(s, &host.data_dir, &investigation_id, &path))
        .map(Some)
}

/// Smoke only: the native picker cannot be driven from the WebView, so the
/// smoke script leaves the files to "pick" in `BRANCHDESK_SMOKE_IMPORT_DIR`,
/// one name per line in `queue.txt`.
fn smoke_pick() -> Option<std::path::PathBuf> {
    if !super::SMOKE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let dir = std::path::PathBuf::from(crate::harness::var_os("BRANCHDESK_SMOKE_IMPORT_DIR")?);
    let queue = dir.join("queue.txt");
    let text = std::fs::read_to_string(&queue).ok()?;
    let mut names = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = names.next()?.to_owned();
    let rest: Vec<&str> = names.collect();
    std::fs::write(&queue, rest.join("\n")).ok()?;
    first
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        .then(|| dir.join(first))
}
