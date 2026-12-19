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

/// Marker written once every import copy has been rewritten as parsed and
/// scrubbed events (`scrub_legacy_copies`).
pub const SCRUBBED_MARKER: &str = ".scrubbed-v1";

/// Rewrites import copies made before copies held only the parsed, scrubbed
/// events (builds before 0.1.0-beta.1 kept the original bytes, which may hold
/// lines refused for unredacted secrets). The same parser reads them, so the
/// events Compare sees do not change. Each file is replaced atomically; the
/// marker is written only when all succeeded, so a failure is retried at the
/// next launch. Returns how many files were rewritten.
pub fn scrub_legacy_copies(data_dir: &Path) -> std::io::Result<usize> {
    let dir = data_dir.join("imports");
    if !dir.is_dir() || dir.join(SCRUBBED_MARKER).exists() {
        return Ok(0);
    }
    let mut rewritten = 0;
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") || !path.is_file() {
            continue;
        }
        let (events, _, _) = parse_file(&path).map_err(|e| std::io::Error::other(e.message))?;
        let mut text = Vec::new();
        for e in &events {
            serde_json::to_writer(&mut text, e)?;
            text.push(b'\n');
        }
        if std::fs::read(&path)? == text {
            continue;
        }
        write_atomic(&path, &text)?;
        rewritten += 1;
    }
    write_atomic(
        &dir.join(SCRUBBED_MARKER),
        b"import copies hold parsed, scrubbed events\n",
    )?;
    Ok(rewritten)
}

fn write_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = target.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = std::path::PathBuf::from(tmp);
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, target)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_raw_copy_is_rewritten_scrubbed_once() {
        let root = std::env::temp_dir().join(format!("bd-legacy-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("imports");
        std::fs::create_dir_all(&dir).unwrap();
        let line = |seq: u32, payload: serde_json::Value| {
            json!({"schema_version": 1, "run_id": "r", "source": {"id": "backend.api", "kind": "backend"},
                   "seq": seq, "source_time": format!("2026-12-08T09:12:0{seq}.000Z"),
                   "ingest_time": format!("2026-12-08T09:12:0{seq}.010Z"), "operation": "op", "step": "s",
                   "correlation": {"operation_id": "op_1"}, "payload": payload})
            .to_string()
        };
        // what an old build kept: the original bytes, refused line included
        let raw = [
            line(1, json!({"password": "LEGACY_SECRET_PW_1"})),
            line(
                2,
                json!({"message": "retry token=LEGACY_SECRET_TK_2", "n": 1}),
            ),
        ]
        .join("\n")
            + "\n";
        let copy = dir.join("run_old.jsonl");
        std::fs::write(&copy, &raw).unwrap();
        let before = parse_file(&copy).unwrap().0;

        assert_eq!(scrub_legacy_copies(&root).unwrap(), 1);
        let after = std::fs::read_to_string(&copy).unwrap();
        assert!(!after.contains("LEGACY_SECRET"), "{after}");
        assert!(after.contains("\"n\":1"));
        // Compare reads the same events as before
        let again = parse_file(&copy).unwrap().0;
        assert_eq!(
            serde_json::to_string(&before).unwrap(),
            serde_json::to_string(&again).unwrap()
        );
        assert!(dir.join(SCRUBBED_MARKER).exists());
        assert!(!dir.join("run_old.jsonl.part").exists());
        // once only: a later file is left alone (new imports are written scrubbed)
        std::fs::write(dir.join("run_new.jsonl"), &raw).unwrap();
        assert_eq!(scrub_legacy_copies(&root).unwrap(), 0);
        // no imports folder: nothing to do
        assert_eq!(scrub_legacy_copies(&root.join("none")).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
