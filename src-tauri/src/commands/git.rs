//! Git context over IPC: choose the workspace repository, capture a run's
//! Git state, compare two runs, pin a file or hunk. Everything that touches
//! the repository is read-only (`sources::git`); git runs outside the store
//! lock so a slow repository never blocks notes.

use std::path::Path;

use serde::Serialize;
use serde_json::json;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::{PinDto, StoreState};
use crate::sources::git::{
    self, CommittedContext, FileDiff, GitError, GitRunner, GitSnapshot, StatusCounts,
    UncommittedPath,
};
use crate::storage::{GitSnapshotRow, NewEvidence, Store, Workspace};

impl From<GitError> for CommandError {
    fn from(e: GitError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

fn internal(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "internal",
        message: e.to_string(),
    }
}

fn decode(row: &GitSnapshotRow) -> Result<GitSnapshot, CommandError> {
    serde_json::from_value(row.data.clone()).map_err(|e| CommandError {
        code: "git_snapshot_unreadable",
        message: format!("stored Git snapshot {} cannot be read: {e}", row.id),
    })
}

// ---- DTOs ---------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct GitSnapshotDto {
    pub dto_version: u32,
    pub id: String,
    pub run_id: Option<String>,
    pub captured_at: i64,
    pub snapshot: GitSnapshot,
}

impl GitSnapshotDto {
    fn from_row(row: &GitSnapshotRow) -> Result<Self, CommandError> {
        Ok(Self {
            dto_version: DTO_VERSION,
            id: row.id.clone(),
            run_id: row.run_id.clone(),
            captured_at: row.captured_at,
            snapshot: decode(row)?,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct RepoStatusDto {
    pub root: String,
    pub name: String,
    /// The folder is still a readable repository right now.
    pub available: bool,
    pub problem: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GitContextDto {
    pub dto_version: u32,
    pub repo: Option<RepoStatusDto>,
    /// Latest snapshot of each run of the investigation that has one.
    pub snapshots: Vec<GitSnapshotDto>,
}

#[derive(Debug, Serialize)]
pub struct SideSummary {
    pub snapshot_id: String,
    pub captured_at: i64,
    pub branch: Option<String>,
    pub short: Option<String>,
    pub detached: bool,
    pub unborn: bool,
    pub worktree: bool,
    pub busy: bool,
    pub counts: StatusCounts,
}

#[derive(Debug, Serialize)]
pub struct GitCompareDto {
    pub dto_version: u32,
    pub baseline: Option<SideSummary>,
    pub candidate: Option<SideSummary>,
    /// Commits and files between the two HEADs, read now from the repository.
    pub committed: Option<CommittedContext>,
    /// Why `committed` is missing when both sides have a snapshot.
    pub committed_unavailable: Option<String>,
    /// Paths with uncommitted changes on either side (from the stored snapshots).
    pub uncommitted: Vec<UncommittedPath>,
}

fn summary(row: &GitSnapshotRow, s: &GitSnapshot) -> SideSummary {
    SideSummary {
        snapshot_id: row.id.clone(),
        captured_at: row.captured_at,
        branch: s.head.branch.clone(),
        short: s.head.short.clone(),
        detached: s.head.detached,
        unborn: s.head.unborn,
        worktree: s.repo.worktree,
        busy: s.busy.index_lock || s.busy.operation.is_some(),
        counts: s.counts.clone(),
    }
}

// ---- pure functions (testable without Tauri) -------------------------------------

pub fn set_repo(
    store: &mut Store,
    git: &GitRunner,
    workspace_id: &str,
    path: Option<&str>,
) -> Result<Workspace, CommandError> {
    let root = match path {
        Some(p) => Some(git::repo_info(git, Path::new(p))?.root),
        None => None,
    };
    Ok(store.set_workspace_root(workspace_id, root.as_deref())?)
}

/// Repository root for a run, or `no_repo`.
pub fn root_for_run(store: &Store, run_id: &str) -> Result<(Workspace, String), CommandError> {
    let ws = store.workspace_of_run(run_id)?;
    let root = ws.root_path.clone().ok_or_else(|| CommandError {
        code: "no_repo",
        message: "choose the repository of this workspace first".into(),
    })?;
    Ok((ws, root))
}

pub fn store_capture(
    store: &mut Store,
    ws: &Workspace,
    run_id: &str,
    snap: &GitSnapshot,
) -> Result<GitSnapshotDto, CommandError> {
    let data = serde_json::to_value(snap).map_err(internal)?;
    let row = store.add_git_snapshot(
        &ws.id,
        Some(run_id),
        &snap.repo.root,
        snap.head.oid.as_deref(),
        data,
    )?;
    GitSnapshotDto::from_row(&row)
}

pub fn capture_for_run(
    store: &mut Store,
    git: &GitRunner,
    run_id: &str,
) -> Result<GitSnapshotDto, CommandError> {
    let (ws, root) = root_for_run(store, run_id)?;
    let snap = git::capture(git, Path::new(&root))?;
    store_capture(store, &ws, run_id, &snap)
}

pub fn compare_runs(
    store: &Store,
    git: Option<&GitRunner>,
    baseline_run_id: &str,
    candidate_run_id: &str,
) -> Result<GitCompareDto, CommandError> {
    let latest = |run_id: &str| -> Result<Option<(GitSnapshotRow, GitSnapshot)>, CommandError> {
        let inv = store.run(run_id)?.investigation_id;
        let row = store
            .latest_git_snapshots(&inv)?
            .into_iter()
            .find(|r| r.run_id.as_deref() == Some(run_id));
        row.map(|r| decode(&r).map(|s| (r, s))).transpose()
    };
    let (b, c) = (latest(baseline_run_id)?, latest(candidate_run_id)?);
    let mut dto = GitCompareDto {
        dto_version: DTO_VERSION,
        baseline: b.as_ref().map(|(r, s)| summary(r, s)),
        candidate: c.as_ref().map(|(r, s)| summary(r, s)),
        committed: None,
        committed_unavailable: None,
        uncommitted: Vec::new(),
    };
    if let (Some((_, bs)), Some((_, cs))) = (&b, &c) {
        dto.uncommitted = git::uncommitted_diff(bs, cs);
        dto.committed_unavailable = match (&bs.head.oid, &cs.head.oid, git) {
            (None, _, _) | (_, None, _) => Some("a side has no commit yet".into()),
            (_, _, None) => Some("git is not available on this Mac".into()),
            (Some(bo), Some(co), Some(g)) => {
                let root = store.workspace_of_run(baseline_run_id)?.root_path;
                match root {
                    None => Some("this workspace has no repository".into()),
                    Some(root) => match git::committed_context(g, Path::new(&root), bo, co) {
                        Ok(ctx) => {
                            dto.committed = Some(ctx);
                            None
                        }
                        Err(e) => Some(format!(
                            "the repository cannot compare these commits now: {e}"
                        )),
                    },
                }
            }
        };
    }
    Ok(dto)
}

/// Pins a file (all hunks) or one hunk from a stored snapshot. The evidence is
/// a copy, so it stays readable after a branch switch.
pub fn pin_git(
    store: &mut Store,
    investigation_id: &str,
    snapshot_id: &str,
    side: &str,
    path: &str,
    hunk_index: Option<usize>,
    note_body: Option<&str>,
) -> Result<PinDto, CommandError> {
    let row = store.git_snapshot(snapshot_id)?;
    let snap = decode(&row)?;
    let diff = match side {
        "staged" => &snap.staged,
        "unstaged" => &snap.unstaged,
        _ => {
            return Err(CommandError {
                code: "invalid",
                message: format!("side must be staged or unstaged, not {side:?}"),
            });
        }
    };
    let file: &FileDiff =
        diff.files
            .iter()
            .find(|f| f.path == path)
            .ok_or_else(|| CommandError {
                code: "not_found",
                message: format!("{path} has no {side} change in this snapshot"),
            })?;
    let mut picked = file.clone();
    let title = match hunk_index {
        Some(i) => {
            let h = file.hunks.get(i).ok_or_else(|| CommandError {
                code: "not_found",
                message: format!("{path} has no hunk {i}"),
            })?;
            picked.hunks = vec![h.clone()];
            format!(
                "{path} {}",
                h.header
                    .split(" @@")
                    .next()
                    .map(|x| format!("{x} @@"))
                    .unwrap_or_default()
            )
        }
        None => path.to_owned(),
    };
    let snapshot = json!({
        "repo": snap.repo.name,
        "worktree": snap.repo.worktree,
        "branch": snap.head.branch,
        "short": snap.head.short,
        "detached": snap.head.detached,
        "unborn": snap.head.unborn,
        "captured_at": row.captured_at,
        "side": side,
        "file": picked,
    });
    let provenance = json!({
        "git_snapshot_id": row.id,
        "run_id": row.run_id,
        "head_oid": row.head_oid,
        "side": side,
        "path": path,
        "hunk_index": hunk_index,
    });
    let (evidence, note) = store.pin(
        investigation_id,
        NewEvidence {
            kind: if hunk_index.is_some() {
                "git_hunk".into()
            } else {
                "git_file".into()
            },
            title,
            snapshot,
            provenance,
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

pub fn context(
    store: &Store,
    git: Option<&GitRunner>,
    investigation_id: &str,
) -> Result<GitContextDto, CommandError> {
    let ws = store.workspace(&store.investigation(investigation_id)?.workspace_id)?;
    let repo = ws.root_path.as_ref().map(|root| {
        let probe = match git {
            Some(g) => git::repo_info(g, Path::new(root))
                .map(|_| ())
                .map_err(|e| e.to_string()),
            None => Err("git was not found on this Mac".into()),
        };
        RepoStatusDto {
            name: Path::new(root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.clone()),
            root: root.clone(),
            available: probe.is_ok(),
            problem: probe.err(),
        }
    });
    let snapshots = store
        .latest_git_snapshots(investigation_id)?
        .iter()
        .map(GitSnapshotDto::from_row)
        .collect::<Result<_, _>>()?;
    Ok(GitContextDto {
        dto_version: DTO_VERSION,
        repo,
        snapshots,
    })
}

// ---- commands -----------------------------------------------------------------------

fn runner() -> Result<GitRunner, CommandError> {
    Ok(GitRunner::discover()?)
}

/// Native folder picker (Rust side; the WebView has no dialog permission).
/// `Ok(None)` when the user cancels.
#[tauri::command]
pub async fn workspace_choose_repo<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
) -> Result<Option<Workspace>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("Choose the Git repository for this workspace")
        .blocking_pick_folder();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(internal)?;
    let git = runner()?;
    let root = git::repo_info(&git, &path)?.root;
    state.with(|s| Ok(Some(s.set_workspace_root(&workspace_id, Some(&root))?)))
}

/// Sets the repository by path (tests, smoke, typed paths). `None` clears it.
#[tauri::command]
pub async fn workspace_set_repo(
    state: tauri::State<'_, StoreState>,
    workspace_id: String,
    path: Option<String>,
) -> Result<Workspace, CommandError> {
    let root = match path {
        Some(p) => Some(git::repo_info(&runner()?, Path::new(&p))?.root),
        None => None,
    };
    state.with(|s| Ok(s.set_workspace_root(&workspace_id, root.as_deref())?))
}

/// Captures the workspace repository's current state for a run.
#[tauri::command]
pub async fn run_capture_git(
    state: tauri::State<'_, StoreState>,
    run_id: String,
) -> Result<GitSnapshotDto, CommandError> {
    let (ws, root) = state.with(|s| root_for_run(s, &run_id))?;
    let snap = git::capture(&runner()?, Path::new(&root))?; // outside the store lock
    state.with(|s| store_capture(s, &ws, &run_id, &snap))
}

#[tauri::command]
pub async fn git_context(
    state: tauri::State<'_, StoreState>,
    investigation_id: String,
) -> Result<GitContextDto, CommandError> {
    let git = runner().ok();
    state.with(|s| context(s, git.as_ref(), &investigation_id))
}

#[tauri::command]
pub async fn git_compare(
    state: tauri::State<'_, StoreState>,
    baseline_run_id: String,
    candidate_run_id: String,
) -> Result<GitCompareDto, CommandError> {
    let git = runner().ok();
    state.with(|s| compare_runs(s, git.as_ref(), &baseline_run_id, &candidate_run_id))
}

#[tauri::command]
pub async fn pin_git_change(
    state: tauri::State<'_, StoreState>,
    investigation_id: String,
    snapshot_id: String,
    side: String,
    path: String,
    hunk_index: Option<usize>,
    note_body: Option<String>,
) -> Result<PinDto, CommandError> {
    state.with(|s| {
        pin_git(
            s,
            &investigation_id,
            &snapshot_id,
            &side,
            &path,
            hunk_index,
            note_body.as_deref(),
        )
    })
}
