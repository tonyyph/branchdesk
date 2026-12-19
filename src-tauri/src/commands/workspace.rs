//! Workspace, investigations, pins, notes and session over IPC.
//!
//! The `*_dto` functions take a `&mut Store` so the contract test can call
//! them without Tauri; the `#[tauri::command]`s only lock the shared store.

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::dto::{CommandError, DTO_VERSION, RowDto};
use super::{compare_sample_dto, open_sample_dto};
use crate::storage::{
    DB_FILE, Evidence, Investigation, InvestigationView, NewEvidence, NewRun, Note, Persistence,
    RunSource, SearchHit, Store, StoreError, Workspace,
};

impl From<StoreError> for CommandError {
    fn from(e: StoreError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

// ---- shared state ----------------------------------------------------------

/// The app's store, or why it could not be opened. The app still starts
/// without a store (the sample stays usable); every store command then
/// returns `store_unavailable` with the reason.
pub struct StoreState(Mutex<Result<Store, StoreError>>);

impl StoreState {
    pub fn open(data_dir: &Path) -> Self {
        let res = Store::open(&data_dir.join(DB_FILE)).and_then(|mut s| {
            s.discard_temporary_runs()?;
            // notes saved before secrets were hidden on save; retried next launch on error
            let _ = s.scrub_stored_notes();
            Ok(s)
        });
        Self(Mutex::new(res))
    }

    pub(crate) fn with<T>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let mut guard = self.0.lock().map_err(|_| CommandError {
            code: "store_unavailable",
            message: "the store is unavailable after an internal error; restart Branch Desk".into(),
        })?;
        match guard.as_mut() {
            Ok(store) => {
                store.check_file()?;
                f(store)
            }
            Err(e) => Err(CommandError {
                code: "store_unavailable",
                message: format!("notes and investigations are unavailable: {e}"),
            }),
        }
    }
}

// ---- DTOs ------------------------------------------------------------------
// Storage records serialize as-is inside these envelopes; the golden file
// tests/golden/investigation_sample.v1.json pins their shape.

#[derive(Debug, Serialize)]
pub struct WorkspaceDto {
    pub dto_version: u32,
    pub workspace: Workspace,
    pub investigations: Vec<Investigation>,
    /// Opaque UI state saved by `session_save` (what was open, which row).
    pub session: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct InvestigationDto {
    pub dto_version: u32,
    pub investigation: Investigation,
    pub runs: Vec<crate::storage::Run>,
    pub evidence: Vec<Evidence>,
    pub notes: Vec<Note>,
}

impl From<InvestigationView> for InvestigationDto {
    fn from(v: InvestigationView) -> Self {
        Self {
            dto_version: DTO_VERSION,
            investigation: v.investigation,
            runs: v.runs,
            evidence: v.evidence,
            notes: v.notes,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PinDto {
    pub dto_version: u32,
    pub evidence: Evidence,
    pub note: Option<Note>,
}

/// Identifies a compare row independently of its row index: same inputs and
/// options, and the event index on each side (None for added/missing).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct RowAnchor {
    pub sample_id: String,
    pub baseline_run_id: String,
    pub candidate_run_id: String,
    #[serde(default)]
    pub volatile_fields: Option<Vec<String>>,
    pub baseline_index: Option<usize>,
    pub candidate_index: Option<usize>,
}

// ---- pure functions ---------------------------------------------------------

pub fn workspace_dto(store: &mut Store) -> Result<WorkspaceDto, CommandError> {
    let workspace = store.open_default_workspace()?;
    Ok(WorkspaceDto {
        dto_version: DTO_VERSION,
        investigations: store.investigations(&workspace.id)?,
        session: store.session(&workspace.id)?,
        workspace,
    })
}

/// Opens (creating on first use) the investigation for a built-in sample,
/// with its runs recorded.
pub fn sample_investigation_dto(
    store: &mut Store,
    workspace_id: &str,
    sample_id: &str,
) -> Result<InvestigationDto, CommandError> {
    let sample = open_sample_dto(sample_id)?;
    let runs: Vec<NewRun> = sample
        .runs
        .iter()
        .map(|r| NewRun {
            label: r.label.clone(),
            role: Some(r.role.to_owned()),
            persistence: Persistence::Recorded,
            origin: json!({"sample_id": sample.sample_id, "run_id": r.run_id}),
            event_count: r.event_count as i64,
            sources: r
                .sources
                .iter()
                .map(|s| RunSource {
                    source_id: s.id.clone(),
                    kind: s.kind.to_owned(),
                    event_count: s.event_count as i64,
                })
                .collect(),
        })
        .collect();
    let inv = store.ensure_investigation_with_runs(
        workspace_id,
        &format!("sample:{}", sample.sample_id),
        &sample.title,
        &runs,
    )?;
    Ok(store.open_investigation(&inv.id)?.into())
}

/// Finds the row for `anchor` in a fresh comparison.
pub fn find_row(anchor: &RowAnchor) -> Result<RowDto, CommandError> {
    let cmp = compare_sample_dto(
        &anchor.sample_id,
        &anchor.baseline_run_id,
        &anchor.candidate_run_id,
        anchor.volatile_fields.clone(),
    )?;
    cmp.rows
        .into_iter()
        .find(|r| {
            r.baseline.as_ref().map(|e| e.index) == anchor.baseline_index
                && r.candidate.as_ref().map(|e| e.index) == anchor.candidate_index
        })
        .ok_or_else(|| CommandError {
            code: "row_not_found",
            message: "that row is not in the comparison of these runs".into(),
        })
}

/// Pins a compare row: the snapshot is rebuilt here from the engine (not
/// taken from the WebView), then sanitized and written with the note.
pub fn pin_compare_row_dto(
    store: &mut Store,
    investigation_id: &str,
    anchor: &RowAnchor,
    note_body: Option<&str>,
) -> Result<PinDto, CommandError> {
    let row = find_row(anchor)?;
    let title = format!("{} {}", row.operation, row.step);
    let row_index = row.index;
    let snapshot = serde_json::to_value(&row).map_err(|e| CommandError {
        code: "internal",
        message: format!("could not snapshot the row: {e}"),
    })?;
    let provenance = json!({
        "anchor": anchor,
        "engine": "compare",
        "compare_dto_version": DTO_VERSION,
        "row_index_at_pin": row_index,
    });
    let (evidence, note) = store.pin(
        investigation_id,
        NewEvidence {
            kind: "compare_row".into(),
            title,
            snapshot,
            provenance,
            // built-in samples are permanent; live captures (stage 07) set this
            live_ref: None,
        },
        note_body,
    )?;
    Ok(PinDto {
        dto_version: DTO_VERSION,
        evidence,
        note,
    })
}

// ---- commands ----------------------------------------------------------------

#[tauri::command]
pub async fn workspace_open(
    state: tauri::State<'_, StoreState>,
) -> Result<WorkspaceDto, CommandError> {
    state.with(workspace_dto)
}

#[tauri::command]
pub async fn investigation_create(
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
    title: String,
) -> Result<InvestigationDto, CommandError> {
    state.with(|s| {
        let inv = s.create_investigation(&workspace_id, &title)?;
        Ok(s.open_investigation(&inv.id)?.into())
    })
}

#[tauri::command]
pub async fn investigation_rename(
    state: tauri::State<'_, StoreState>,
    investigation_id: String,
    title: String,
) -> Result<Investigation, CommandError> {
    state.with(|s| Ok(s.rename_investigation(&investigation_id, &title)?))
}

#[tauri::command]
pub async fn investigation_open(
    state: tauri::State<'_, StoreState>,
    investigation_id: String,
) -> Result<InvestigationDto, CommandError> {
    state.with(|s| Ok(s.open_investigation(&investigation_id)?.into()))
}

#[tauri::command]
pub async fn sample_investigation_open(
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
    sample_id: String,
) -> Result<InvestigationDto, CommandError> {
    state.with(|s| sample_investigation_dto(s, &workspace_id, &sample_id))
}

#[tauri::command]
pub async fn pin_compare_row(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
    anchor: RowAnchor,
    note_body: Option<String>,
) -> Result<PinDto, CommandError> {
    state.with(|s| {
        s.set_known_secrets(host.supervisor.known_secrets());
        pin_compare_row_dto(s, &investigation_id, &anchor, note_body.as_deref())
    })
}

#[tauri::command]
pub async fn note_create(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
    evidence_id: Option<String>,
    body: String,
) -> Result<Note, CommandError> {
    state.with(|s| {
        s.set_known_secrets(host.supervisor.known_secrets());
        Ok(s.create_note(&investigation_id, evidence_id.as_deref(), &body)?)
    })
}

/// Returns only after COMMIT. `conflict` when `base_revision` is stale.
#[tauri::command]
pub async fn note_save(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, super::capture::CaptureHost>,
    note_id: String,
    body: String,
    base_revision: i64,
) -> Result<Note, CommandError> {
    state.with(|s| {
        s.set_known_secrets(host.supervisor.known_secrets());
        Ok(s.save_note(&note_id, &body, base_revision)?)
    })
}

#[tauri::command]
pub async fn note_get(
    state: tauri::State<'_, StoreState>,
    note_id: String,
) -> Result<Note, CommandError> {
    state.with(|s| Ok(s.note(&note_id)?))
}

#[tauri::command]
pub async fn workspace_search(
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
    query: String,
) -> Result<Vec<SearchHit>, CommandError> {
    state.with(|s| Ok(s.search(&workspace_id, &query)?))
}

#[tauri::command]
pub async fn session_save(
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
    session: Value,
) -> Result<(), CommandError> {
    state.with(|s| Ok(s.save_session(&workspace_id, &session)?))
}
