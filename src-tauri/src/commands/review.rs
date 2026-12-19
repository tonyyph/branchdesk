//! Change review over IPC: the repositories a workspace watches, their
//! review sessions, verdicts, notes and diffs. The recorder runs on its own
//! thread (`start_recorder`); `review_tick` runs it once now.
//!
//! The WebView never names a folder: repositories are added through the
//! native picker. Paths it sends back are checked against the files the
//! recorder stored for that session.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::domain::review::{ReviewDiff, Verdict};
use crate::review::{Recorder, StoreAccess};
use crate::sources::git::{self, GitRunner};
use crate::storage::review::{ReviewEntry, ReviewNote, ReviewRepo, SessionSummary, SessionView};
use crate::storage::{Store, StoreError};

/// How often the recorder looks at the watched repositories.
pub const TICK_EVERY: Duration = Duration::from_secs(3);
/// Sessions listed per repository.
const SESSIONS_LISTED: i64 = 50;

impl StoreAccess for StoreState {
    fn run<T>(&self, f: impl FnOnce(&mut Store) -> Result<T, StoreError>) -> Result<T, String> {
        self.with(|s| f(s).map_err(Into::into))
            .map_err(|e| e.message)
    }
}

#[derive(Default)]
pub struct ReviewHost {
    recorder: Mutex<Recorder>,
    /// Why the last look at a repository failed (shown next to it).
    errors: Mutex<HashMap<String, String>>,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

impl ReviewHost {
    /// One look at every watched repository. Returns the entries recorded.
    pub fn tick(&self, store: &StoreState) -> Result<usize, CommandError> {
        let git = GitRunner::discover()?;
        let repos = store.with(|s| {
            s.sync_review_repos()?;
            Ok(s.all_review_repos()?)
        })?;
        let mut rec = self
            .recorder
            .lock()
            .map_err(|_| invalid("the recorder stopped after an internal error"))?;
        rec.retain(&repos.iter().map(|r| r.id.clone()).collect::<BTreeSet<_>>());
        let mut total = 0;
        let mut errors = HashMap::new();
        for repo in &repos {
            match rec.tick_repo(&git, store, repo) {
                Ok(t) => total += t.entries,
                Err(e) => {
                    errors.insert(repo.id.clone(), e);
                }
            }
        }
        if let Ok(mut e) = self.errors.lock() {
            *e = errors;
        }
        Ok(total)
    }

    fn error(&self, repo_id: &str) -> Option<String> {
        self.errors.lock().ok()?.get(repo_id).cloned()
    }
}

/// Runs the recorder every `TICK_EVERY` for the life of the app.
pub fn start_recorder<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    use tauri::Manager;
    std::thread::Builder::new()
        .name("review-recorder".into())
        .spawn(move || {
            loop {
                std::thread::sleep(TICK_EVERY);
                let (host, store) = (app.state::<ReviewHost>(), app.state::<StoreState>());
                // errors are kept per repository; a missing git or store waits for the next tick
                let _ = host.tick(&store);
            }
        })
        .ok();
}

// ---- DTOs ---------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct ReviewRepoDto {
    pub repo: ReviewRepo,
    pub error: Option<String>,
    pub sessions: Vec<SessionSummary>,
}

#[derive(Debug, Serialize)]
pub struct ReviewOverviewDto {
    pub dto_version: u32,
    pub repos: Vec<ReviewRepoDto>,
}

#[derive(Debug, Serialize)]
pub struct ReviewSessionDto {
    pub dto_version: u32,
    #[serde(flatten)]
    pub view: SessionView,
}

#[derive(Debug, Serialize)]
pub struct ReviewDiffDto {
    pub dto_version: u32,
    pub path: Option<String>,
    /// The entry this diff belongs to (entry diffs only).
    pub entry: Option<ReviewEntry>,
    /// Read now from disk (file diffs of a running review).
    pub live: bool,
    /// `None`: no lines kept for this entry (only its counts).
    pub diff: Option<ReviewDiff>,
}

// ---- testable bodies ------------------------------------------------------------

pub fn overview_dto(
    s: &mut Store,
    workspace_id: &str,
    error: impl Fn(&str) -> Option<String>,
) -> Result<ReviewOverviewDto, CommandError> {
    let repos = s.review_repos(workspace_id)?;
    let mut out = Vec::with_capacity(repos.len());
    for repo in repos {
        let sessions = s.review_sessions(&repo.id, SESSIONS_LISTED)?;
        out.push(ReviewRepoDto {
            error: error(&repo.id),
            repo,
            sessions,
        });
    }
    Ok(ReviewOverviewDto {
        dto_version: DTO_VERSION,
        repos: out,
    })
}

pub fn session_dto(s: &Store, session_id: &str) -> Result<ReviewSessionDto, CommandError> {
    Ok(ReviewSessionDto {
        dto_version: DTO_VERSION,
        view: s.review_session_view(session_id)?,
    })
}

pub fn entry_diff_dto(s: &Store, entry_id: &str) -> Result<ReviewDiffDto, CommandError> {
    let (entry, diff) = s.review_entry_diff(entry_id)?;
    Ok(ReviewDiffDto {
        dto_version: DTO_VERSION,
        path: entry.path.clone(),
        entry: Some(entry),
        live: false,
        diff,
    })
}

fn parse_verdict(v: &str) -> Result<Verdict, CommandError> {
    Verdict::parse(v).ok_or_else(|| invalid("verdict must be good, needs_change or undecided"))
}

// ---- commands -------------------------------------------------------------------

#[tauri::command]
pub async fn review_overview(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, ReviewHost>,
    workspace_id: String,
) -> Result<ReviewOverviewDto, CommandError> {
    state.with(|s| overview_dto(s, &workspace_id, |id| host.error(id)))
}

/// Looks at every watched repository now (Refresh, and the smoke).
#[tauri::command]
pub async fn review_tick(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, ReviewHost>,
) -> Result<usize, CommandError> {
    host.tick(&state)
}

#[tauri::command]
pub async fn review_session(
    state: tauri::State<'_, StoreState>,
    session_id: String,
) -> Result<ReviewSessionDto, CommandError> {
    state.with(|s| session_dto(s, &session_id))
}

#[tauri::command]
pub async fn review_set_verdict(
    state: tauri::State<'_, StoreState>,
    session_id: String,
    path: String,
    verdict: String,
) -> Result<ReviewSessionDto, CommandError> {
    let v = parse_verdict(&verdict)?;
    state.with(|s| {
        s.set_review_verdict(&session_id, &path, v)?;
        session_dto(s, &session_id)
    })
}

#[tauri::command]
pub async fn review_note_add(
    state: tauri::State<'_, StoreState>,
    host: tauri::State<'_, super::capture::CaptureHost>,
    session_id: String,
    path: Option<String>,
    body: String,
) -> Result<ReviewNote, CommandError> {
    state.with(|s| {
        if let Some(p) = path.as_deref() {
            if !s.review_files(&session_id)?.iter().any(|f| f.path == p) {
                return Err(invalid("that file is not part of this review"));
            }
        }
        s.set_known_secrets(host.supervisor.known_secrets());
        Ok(s.add_review_note(&session_id, path.as_deref(), &body)?)
    })
}

#[tauri::command]
pub async fn review_note_delete(
    state: tauri::State<'_, StoreState>,
    note_id: String,
) -> Result<(), CommandError> {
    state.with(|s| Ok(s.delete_review_note(&note_id)?))
}

#[tauri::command]
pub async fn review_entry_diff(
    state: tauri::State<'_, StoreState>,
    entry_id: String,
) -> Result<ReviewDiffDto, CommandError> {
    state.with(|s| entry_diff_dto(s, &entry_id))
}

/// The file's change since the session's base commit, read from disk now.
#[tauri::command]
pub async fn review_file_diff(
    state: tauri::State<'_, StoreState>,
    session_id: String,
    path: String,
) -> Result<ReviewDiffDto, CommandError> {
    let (session, file, repo) = state.with(|s| {
        let session = s.review_session(&session_id)?;
        let file = s
            .review_files(&session_id)?
            .into_iter()
            .find(|f| f.path == path)
            .ok_or_else(|| invalid("that file is not part of this review"))?;
        let repo = s.review_repo(&session.repo_id)?;
        Ok((session, file, repo))
    })?;
    if session.state != "active" || file.state != "changed" {
        return Ok(ReviewDiffDto {
            dto_version: DTO_VERSION,
            path: Some(path),
            entry: None,
            live: false,
            diff: Some(ReviewDiff {
                added: file.added as u64,
                deleted: file.deleted as u64,
                withheld: Some("no longer changed on disk; open its timeline entries".into()),
                ..ReviewDiff::default()
            }),
        });
    }
    let git = GitRunner::discover()?;
    let diff = crate::review::file_diff(
        &git,
        Path::new(&repo.root),
        session.base_oid.as_deref(),
        &path,
    )
    .map_err(invalid)?;
    Ok(ReviewDiffDto {
        dto_version: DTO_VERSION,
        path: Some(path),
        entry: None,
        live: true,
        diff: Some(diff),
    })
}

/// Native folder picker; `Ok(None)` when cancelled.
#[tauri::command]
pub async fn review_repo_add<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Option<ReviewRepo>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("Choose a Git repository to review")
        .blocking_pick_folder();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| invalid(e.to_string()))?;
    let git = GitRunner::discover()?;
    let root = git::repo_info(&git, &path)?.root;
    let name = Path::new(&root)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.clone());
    state.with(|s| Ok(Some(s.add_review_repo(&workspace_id, &root, &name)?)))
}

#[tauri::command]
pub async fn review_repo_remove(
    state: tauri::State<'_, StoreState>,
    repo_id: String,
) -> Result<(), CommandError> {
    state.with(|s| Ok(s.remove_review_repo(&repo_id)?))
}
