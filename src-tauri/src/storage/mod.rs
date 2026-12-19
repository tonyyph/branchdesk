//! Local SQLite store: workspace → investigation → run (+ sources),
//! evidence (pinned, sanitized snapshots) and notes, plus the session.
//!
//! Durability: WAL + `synchronous=FULL`; every write is one transaction and a
//! call only returns `Ok` after `COMMIT`, which is what lets the UI say
//! "Saved". Concurrent edits of a note are detected with a revision number
//! (optimistic locking) instead of last-writer-wins.

pub mod backend;
pub mod databases;
pub mod migrations;
pub mod playbooks;
pub mod review;
pub mod secrets;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::fmt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::Value;

use crate::domain::sanitize::redact;

pub const DB_FILE: &str = "branchdesk.sqlite3";
pub const NOTE_MAX_CHARS: usize = 100_000;
pub const SESSION_MAX_BYTES: usize = 64 * 1024;
pub const SNAPSHOT_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const GIT_SNAPSHOT_MAX_BYTES: usize = 8 * 1024 * 1024;
const TITLE_MAX_CHARS: usize = 200;
const SEARCH_LIMIT: usize = 50;

// ---- errors ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum StoreError {
    /// Another connection holds the write lock longer than the busy timeout.
    Busy,
    /// The file was written by a newer Branch Desk; refuse to touch it.
    SchemaTooNew {
        found: i64,
        supported: i64,
    },
    /// The note changed since the caller read it.
    Conflict {
        current: Box<Note>,
    },
    NotFound {
        what: &'static str,
    },
    Invalid(String),
    Io(String),
    Sqlite(String),
    /// The disk (or the database's size limit) is full; nothing was written.
    DiskFull,
    /// The file or its folder can no longer be written (permissions changed).
    ReadOnly,
    /// The database file was deleted, moved or replaced while Branch Desk ran.
    /// Writing on would go to a file nobody can open again, so every store
    /// command stops until restart.
    Lost(String),
    /// The file is damaged (`quick_check` failed or SQLite reports corruption).
    Corrupt(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => write!(f, "the database is busy (locked by another process)"),
            Self::SchemaTooNew { found, supported } => write!(
                f,
                "the database was created by a newer Branch Desk (schema v{found}, this build supports v{supported}); it was not opened"
            ),
            Self::Conflict { current } => write!(
                f,
                "this note was changed elsewhere (now revision {})",
                current.revision
            ),
            Self::NotFound { what } => write!(f, "{what} not found"),
            Self::Invalid(m) => write!(f, "{m}"),
            Self::Io(m) => write!(f, "file error: {m}"),
            Self::Sqlite(m) => write!(f, "database error: {m}"),
            Self::DiskFull => write!(
                f,
                "the disk is full; nothing was saved. Free some space, then try again"
            ),
            Self::ReadOnly => write!(
                f,
                "Branch Desk can no longer write its database (permissions changed); nothing was saved"
            ),
            Self::Lost(m) => write!(
                f,
                "the database file {m} while Branch Desk was running; to keep your work safe nothing more is written. Quit and reopen Branch Desk"
            ),
            Self::Corrupt(m) => write!(f, "the database file is damaged: {m}"),
        }
    }
}

impl StoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Busy => "db_busy",
            Self::SchemaTooNew { .. } => "schema_too_new",
            Self::Conflict { .. } => "conflict",
            Self::NotFound { .. } => "not_found",
            Self::Invalid(_) => "invalid",
            Self::Io(_) => "io",
            Self::Sqlite(_) => "db_failed",
            Self::DiskFull => "disk_full",
            Self::ReadOnly => "db_read_only",
            Self::Lost(_) => "db_lost",
            Self::Corrupt(_) => "db_corrupt",
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        match &e {
            rusqlite::Error::SqliteFailure(f, _)
                if matches!(f.code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) =>
            {
                Self::Busy
            }
            rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::DiskFull => Self::DiskFull,
            rusqlite::Error::SqliteFailure(f, _)
                if matches!(
                    f.code,
                    ErrorCode::ReadOnly | ErrorCode::CannotOpen | ErrorCode::PermissionDenied
                ) =>
            {
                Self::ReadOnly
            }
            rusqlite::Error::SqliteFailure(f, msg)
                if matches!(f.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) =>
            {
                Self::Corrupt(
                    msg.clone()
                        .unwrap_or_else(|| "not a Branch Desk database".into()),
                )
            }
            rusqlite::Error::SqliteFailure(f, msg) if f.code == ErrorCode::ConstraintViolation => {
                Self::Invalid(format!(
                    "rejected by the database: {}",
                    msg.as_deref().unwrap_or("constraint failed")
                ))
            }
            _ => Self::Sqlite(e.to_string()),
        }
    }
}

// ---- model -----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub root_path: Option<String>,
    pub created_at: i64,
    pub opened_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Investigation {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    /// e.g. `sample:foreground-duplicate-tx` for the built-in sample.
    pub origin: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub opened_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persistence {
    /// Lives in a capture buffer; may disappear. Pins from it keep a snapshot.
    Temporary,
    /// Saved with the investigation.
    Recorded,
}

impl Persistence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Temporary => "temporary",
            Self::Recorded => "recorded",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunSource {
    pub source_id: String,
    pub kind: String,
    pub event_count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    pub id: String,
    pub investigation_id: String,
    pub label: String,
    pub role: Option<String>,
    /// `temporary` | `recorded`
    pub persistence: String,
    /// Where the events live, e.g. `{"sample_id": "...", "run_id": "good"}`.
    pub origin: Value,
    pub event_count: i64,
    pub created_at: i64,
    pub sources: Vec<RunSource>,
}

#[derive(Debug, Clone)]
pub struct NewRun {
    pub label: String,
    pub role: Option<String>,
    pub persistence: Persistence,
    pub origin: Value,
    pub event_count: i64,
    pub sources: Vec<RunSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evidence {
    pub id: String,
    pub investigation_id: String,
    pub kind: String,
    pub title: String,
    /// Sanitized copy of what was pinned. Readable without the source run.
    pub snapshot: Value,
    /// How to find the same thing again (inputs, options, event indices).
    pub provenance: Value,
    /// Optional pointer into a live buffer; may dangle.
    pub live_ref: Option<Value>,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewEvidence {
    pub kind: String,
    pub title: String,
    pub snapshot: Value,
    pub provenance: Value,
    pub live_ref: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub id: String,
    pub investigation_id: String,
    pub evidence_id: Option<String>,
    pub body: String,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    /// `note` | `evidence`
    pub kind: &'static str,
    pub id: String,
    pub investigation_id: String,
    pub investigation_title: String,
    /// Evidence id the hit belongs to (the note's pin, or the evidence itself).
    pub evidence_id: Option<String>,
    pub title: String,
    pub snippet: String,
    pub updated_at: i64,
}

/// A stored Git context. `data` is the sanitized `sources::git::GitSnapshot`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GitSnapshotRow {
    pub id: String,
    pub workspace_id: String,
    pub run_id: Option<String>,
    pub captured_at: i64,
    pub repo_root: String,
    pub head_oid: Option<String>,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvestigationView {
    pub investigation: Investigation,
    pub runs: Vec<Run>,
    pub evidence: Vec<Evidence>,
    pub notes: Vec<Note>,
}

// ---- store -----------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct OpenOptions {
    pub busy_timeout: Duration,
    /// Fixed clock and sequential ids (tests, golden files).
    pub deterministic: bool,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            busy_timeout: Duration::from_secs(2),
            deterministic: false,
        }
    }
}

pub struct Store {
    conn: Connection,
    deterministic: bool,
    tick: Cell<i64>,
    path: std::path::PathBuf,
    /// (device, inode) of the file when it was opened; see `check_file`.
    file_id: (u64, u64),
    /// Secret values known in this session (Keychain values used by HTTP
    /// sends); hidden in notes on top of the patterns of `redact_note`.
    known_secrets: Vec<String>,
}

/// Backups made before a migration, kept in `<data>/backups/`.
pub const BACKUP_DIR: &str = "backups";
const BACKUPS_KEPT: usize = 5;

fn file_id(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path)?;
    Ok((m.dev(), m.ino()))
}

fn io_error(e: std::io::Error) -> StoreError {
    match e.raw_os_error() {
        Some(libc::ENOSPC) | Some(libc::EDQUOT) => StoreError::DiskFull,
        Some(libc::EACCES) | Some(libc::EPERM) | Some(libc::EROFS) => StoreError::ReadOnly,
        _ => StoreError::Io(e.to_string()),
    }
}

/// Copies an open database into `dest` (a consistent snapshot, WAL included).
fn vacuum_into(conn: &Connection, dest: &Path) -> Result<(), StoreError> {
    let dest_s = dest
        .to_str()
        .ok_or_else(|| StoreError::Io("backup path is not UTF-8".into()))?;
    conn.execute("VACUUM INTO ?1", params![dest_s])?;
    Ok(())
}

/// Replaces the database at `db` with `backup` (Branch Desk must not have it
/// open). The current file and its WAL are kept next to it as
/// `*.replaced-<ms>` so a restore can itself be undone.
pub fn restore_backup(backup: &Path, db: &Path) -> Result<(), StoreError> {
    let check = Connection::open_with_flags(backup, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let ok: String = check.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(StoreError::Corrupt(format!("backup: {ok}")));
    }
    drop(check);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    for suffix in ["", "-wal", "-shm"] {
        let f = std::path::PathBuf::from(format!("{}{suffix}", db.display()));
        if f.exists() {
            let aside = std::path::PathBuf::from(format!("{}.replaced-{stamp}", f.display()));
            std::fs::rename(&f, &aside).map_err(io_error)?;
        }
    }
    std::fs::copy(backup, db).map_err(io_error)?;
    Ok(())
}

const DETERMINISTIC_EPOCH_MS: i64 = 1_765_184_400_000; // 2025-12-08T09:00:00Z

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::open_with(path, OpenOptions::default())
    }

    pub fn open_with(path: &Path, opts: OpenOptions) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io_error)?;
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(opts.busy_timeout)?;
        // Refuse a newer schema before changing anything (journal mode included).
        let found = migrations::user_version(&conn)?;
        if found > migrations::LATEST {
            return Err(StoreError::SchemaTooNew {
                found,
                supported: migrations::LATEST,
            });
        }
        if found > 0 {
            let ok: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            if ok != "ok" {
                return Err(StoreError::Corrupt(ok.chars().take(300).collect()));
            }
        }
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StoreError::Sqlite(format!(
                "could not enable WAL (journal_mode={mode})"
            )));
        }
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = FULL;")?;
        if found > 0 && found < migrations::LATEST {
            // A schema change is about to happen: keep the old file first. No
            // backup, no migration (the store then stays unavailable).
            Self::backup_before_migration(&conn, path, found)?;
        }
        migrations::migrate(&mut conn)?;
        let file_id = file_id(path).map_err(io_error)?;
        Ok(Self {
            conn,
            deterministic: opts.deterministic,
            tick: Cell::new(0),
            path: path.to_path_buf(),
            file_id,
            known_secrets: Vec::new(),
        })
    }

    fn backup_before_migration(conn: &Connection, db: &Path, from: i64) -> Result<(), StoreError> {
        let dir = db.parent().unwrap_or(Path::new(".")).join(BACKUP_DIR);
        std::fs::create_dir_all(&dir).map_err(io_error)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dest = dir.join(format!("store-v{from}-{stamp}.sqlite3"));
        vacuum_into(conn, &dest)?;
        // keep the newest few
        let mut old: Vec<_> = std::fs::read_dir(&dir)
            .map_err(io_error)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("store-v") && n.ends_with(".sqlite3"))
            })
            .collect();
        old.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        while old.len() > BACKUPS_KEPT {
            let _ = std::fs::remove_file(old.remove(0));
        }
        Ok(())
    }

    /// Snapshot of the whole store into `dest` (used by backups and tests).
    pub fn backup_to(&self, dest: &Path) -> Result<(), StoreError> {
        vacuum_into(&self.conn, dest)
    }

    /// Fails if the file this store writes to is no longer the file at its
    /// path (deleted, moved, replaced). SQLite would keep writing into the
    /// unlinked file and every later save would be lost on restart.
    pub fn check_file(&self) -> Result<(), StoreError> {
        match file_id(&self.path) {
            Ok(id) if id == self.file_id => Ok(()),
            Ok(_) => Err(StoreError::Lost("was replaced by another file".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(StoreError::Lost("was deleted or moved".into()))
            }
            Err(e) => Err(io_error(e)),
        }
    }

    #[cfg(test)]
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    fn now(&self) -> i64 {
        if self.deterministic {
            let t = self.tick.get() + 1;
            self.tick.set(t);
            DETERMINISTIC_EPOCH_MS + t * 1000
        } else {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        }
    }

    fn new_id(&self, prefix: &str) -> String {
        if self.deterministic {
            let t = self.tick.get() + 1;
            self.tick.set(t);
            return format!("{prefix}_{t:04}");
        }
        format!("{prefix}_{}", random_hex())
    }

    // ---- workspace ---------------------------------------------------------

    /// The most recently opened workspace, creating "Local workspace" on first run.
    pub fn open_default_workspace(&mut self) -> Result<Workspace, StoreError> {
        let now = self.now();
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM workspace ORDER BY opened_at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                self.conn.execute(
                    "UPDATE workspace SET opened_at = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
                id
            }
            None => {
                let id = self.new_id("ws");
                self.conn.execute(
                    "INSERT INTO workspace (id, name, root_path, created_at, opened_at) VALUES (?1, 'Local workspace', NULL, ?2, ?2)",
                    params![id, now],
                )?;
                id
            }
        };
        self.workspace(&id)
    }

    pub fn workspace(&self, id: &str) -> Result<Workspace, StoreError> {
        self.conn
            .query_row(
                "SELECT id, name, root_path, created_at, opened_at FROM workspace WHERE id = ?1",
                [id],
                |r| {
                    Ok(Workspace {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        root_path: r.get(2)?,
                        created_at: r.get(3)?,
                        opened_at: r.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "workspace" })
    }

    /// Sets (or clears) the repository folder of a workspace.
    pub fn set_workspace_root(
        &mut self,
        id: &str,
        root: Option<&str>,
    ) -> Result<Workspace, StoreError> {
        let n = self.conn.execute(
            "UPDATE workspace SET root_path = ?2 WHERE id = ?1",
            params![id, root],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound { what: "workspace" });
        }
        self.workspace(id)
    }

    /// The workspace an investigation's run belongs to.
    pub fn workspace_of_run(&self, run_id: &str) -> Result<Workspace, StoreError> {
        let id: String = self
            .conn
            .query_row(
                "SELECT i.workspace_id FROM run r JOIN investigation i ON i.id = r.investigation_id WHERE r.id = ?1",
                [run_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "run" })?;
        self.workspace(&id)
    }

    // ---- investigations ----------------------------------------------------

    pub fn investigations(&self, workspace_id: &str) -> Result<Vec<Investigation>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id, workspace_id, title, origin, created_at, updated_at, opened_at
             FROM investigation WHERE workspace_id = ?1 ORDER BY opened_at DESC, id",
        )?;
        let rows = st.query_map([workspace_id], investigation_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn investigation(&self, id: &str) -> Result<Investigation, StoreError> {
        self.conn
            .query_row(
                "SELECT id, workspace_id, title, origin, created_at, updated_at, opened_at
                 FROM investigation WHERE id = ?1",
                [id],
                investigation_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound {
                what: "investigation",
            })
    }

    pub fn create_investigation(
        &mut self,
        workspace_id: &str,
        title: &str,
    ) -> Result<Investigation, StoreError> {
        let title = clean_title(title)?;
        let (id, now) = (self.new_id("inv"), self.now());
        self.conn.execute(
            "INSERT INTO investigation (id, workspace_id, title, origin, created_at, updated_at, opened_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?4, ?4)",
            params![id, workspace_id, title, now],
        )?;
        self.investigation(&id)
    }

    pub fn rename_investigation(
        &mut self,
        id: &str,
        title: &str,
    ) -> Result<Investigation, StoreError> {
        let title = clean_title(title)?;
        let n = self.conn.execute(
            "UPDATE investigation SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, title, self.now()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound {
                what: "investigation",
            });
        }
        self.investigation(id)
    }

    /// Finds the investigation with this origin in the workspace, or creates it
    /// together with its runs in one transaction.
    pub fn ensure_investigation_with_runs(
        &mut self,
        workspace_id: &str,
        origin: &str,
        title: &str,
        runs: &[NewRun],
    ) -> Result<Investigation, StoreError> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM investigation WHERE workspace_id = ?1 AND origin = ?2",
                params![workspace_id, origin],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return self.investigation(&id);
        }
        let title = clean_title(title)?;
        let (id, now) = (self.new_id("inv"), self.now());
        let run_ids: Vec<(String, i64)> = runs
            .iter()
            .map(|_| (self.new_id("run"), self.now()))
            .collect();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO investigation (id, workspace_id, title, origin, created_at, updated_at, opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?5)",
            params![id, workspace_id, title, origin, now],
        )?;
        for (run, (run_id, at)) in runs.iter().zip(&run_ids) {
            insert_run(&tx, &id, run_id, run, *at)?;
        }
        tx.commit()?;
        self.investigation(&id)
    }

    /// Marks the investigation as opened and returns everything the UI shows.
    pub fn open_investigation(&mut self, id: &str) -> Result<InvestigationView, StoreError> {
        let n = self.conn.execute(
            "UPDATE investigation SET opened_at = ?2 WHERE id = ?1",
            params![id, self.now()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound {
                what: "investigation",
            });
        }
        self.investigation_view(id)
    }

    pub fn investigation_view(&self, id: &str) -> Result<InvestigationView, StoreError> {
        Ok(InvestigationView {
            investigation: self.investigation(id)?,
            runs: self.runs(id)?,
            evidence: self.evidence_list(id)?,
            notes: self.notes(id)?,
        })
    }

    // ---- runs --------------------------------------------------------------

    pub fn add_run(&mut self, investigation_id: &str, run: &NewRun) -> Result<Run, StoreError> {
        let (run_id, now) = (self.new_id("run"), self.now());
        let tx = self.conn.transaction()?;
        insert_run(&tx, investigation_id, &run_id, run, now)?;
        tx.commit()?;
        self.run(&run_id)
    }

    /// Temporary → recorded ("save this run").
    pub fn record_run(&mut self, run_id: &str) -> Result<Run, StoreError> {
        let n = self.conn.execute(
            "UPDATE run SET persistence = 'recorded' WHERE id = ?1",
            [run_id],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound { what: "run" });
        }
        self.run(run_id)
    }

    /// Updates a run's event count and origin (e.g. when its capture stops).
    pub fn update_run(
        &mut self,
        run_id: &str,
        event_count: i64,
        origin: &Value,
    ) -> Result<Run, StoreError> {
        let n = self.conn.execute(
            "UPDATE run SET event_count = ?2, origin = ?3 WHERE id = ?1",
            params![run_id, event_count, origin.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound { what: "run" });
        }
        self.run(run_id)
    }

    /// Drops a run and its sources. Evidence pinned from it is kept.
    pub fn delete_run(&mut self, run_id: &str) -> Result<(), StoreError> {
        let n = self
            .conn
            .execute("DELETE FROM run WHERE id = ?1", [run_id])?;
        if n == 0 {
            return Err(StoreError::NotFound { what: "run" });
        }
        Ok(())
    }

    /// Temporary runs only live as long as their buffer; after a restart the
    /// buffer is gone, so their rows are dropped (pins keep their snapshots).
    pub fn discard_temporary_runs(&mut self) -> Result<usize, StoreError> {
        Ok(self
            .conn
            .execute("DELETE FROM run WHERE persistence = 'temporary'", [])?)
    }

    pub fn run(&self, run_id: &str) -> Result<Run, StoreError> {
        let run = self
            .conn
            .query_row(
                "SELECT id, investigation_id, label, role, persistence, origin, event_count, created_at
                 FROM run WHERE id = ?1",
                [run_id],
                run_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "run" })?;
        self.with_sources(run)
    }

    pub fn runs(&self, investigation_id: &str) -> Result<Vec<Run>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id, investigation_id, label, role, persistence, origin, event_count, created_at
             FROM run WHERE investigation_id = ?1 ORDER BY created_at, id",
        )?;
        let runs = st
            .query_map([investigation_id], run_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        runs.into_iter().map(|r| self.with_sources(r)).collect()
    }

    fn with_sources(&self, mut run: Run) -> Result<Run, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT source_id, kind, event_count FROM source WHERE run_id = ?1 ORDER BY source_id",
        )?;
        run.sources = st
            .query_map([&run.id], |r| {
                Ok(RunSource {
                    source_id: r.get(0)?,
                    kind: r.get(1)?,
                    event_count: r.get(2)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(run)
    }

    // ---- evidence + notes --------------------------------------------------

    /// Pins evidence (sanitized here, whatever the caller did) and optionally
    /// creates its first note, in one transaction: both exist or neither.
    pub fn pin(
        &mut self,
        investigation_id: &str,
        evidence: NewEvidence,
        note_body: Option<&str>,
    ) -> Result<(Evidence, Option<Note>), StoreError> {
        let NewEvidence {
            kind,
            title,
            mut snapshot,
            mut provenance,
            mut live_ref,
        } = evidence;
        redact(&mut snapshot);
        redact(&mut provenance);
        if let Some(l) = live_ref.as_mut() {
            redact(l);
        }
        let snapshot_text = snapshot.to_string();
        if snapshot_text.len() > SNAPSHOT_MAX_BYTES {
            return Err(StoreError::Invalid(format!(
                "snapshot is {} bytes, the limit is {SNAPSHOT_MAX_BYTES}",
                snapshot_text.len()
            )));
        }
        let note_body = note_body.map(|b| self.clean_note(b)).transpose()?;
        let note_body = note_body.as_deref();
        let (ev_id, note_id, now) = (self.new_id("ev"), self.new_id("note"), self.now());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO evidence (id, investigation_id, kind, title, snapshot, provenance, live_ref, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                ev_id,
                investigation_id,
                kind,
                title,
                snapshot_text,
                provenance.to_string(),
                live_ref.as_ref().map(Value::to_string),
                now
            ],
        )?;
        if let Some(body) = note_body {
            tx.execute(
                "INSERT INTO note (id, investigation_id, evidence_id, body, revision, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
                params![note_id, investigation_id, ev_id, body, now],
            )?;
        }
        touch_investigation(&tx, investigation_id, now)?;
        tx.commit()?;
        let note = match note_body {
            Some(_) => Some(self.note(&note_id)?),
            None => None,
        };
        Ok((self.evidence(&ev_id)?, note))
    }

    pub fn evidence(&self, id: &str) -> Result<Evidence, StoreError> {
        self.conn
            .query_row(
                "SELECT id, investigation_id, kind, title, snapshot, provenance, live_ref, created_at
                 FROM evidence WHERE id = ?1",
                [id],
                evidence_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "evidence" })
    }

    pub fn evidence_list(&self, investigation_id: &str) -> Result<Vec<Evidence>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id, investigation_id, kind, title, snapshot, provenance, live_ref, created_at
             FROM evidence WHERE investigation_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = st.query_map([investigation_id], evidence_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Values hidden in notes from now on (see `known_secrets`).
    pub fn set_known_secrets(&mut self, values: Vec<String>) {
        self.known_secrets = values;
    }

    /// A note body as it is stored: secrets hidden (`redact_note`), then the
    /// length checked.
    fn clean_note(&self, body: &str) -> Result<String, StoreError> {
        let (body, _) = crate::domain::sanitize::redact_note(body, &self.known_secrets);
        check_note(&body)?;
        Ok(body)
    }

    /// Hides secrets in notes stored before notes were cleaned on save (or
    /// with a newer rule). A changed note gets a new revision, so an editor
    /// open on the old text sees a conflict instead of writing it back.
    /// Returns how many notes changed.
    pub fn scrub_stored_notes(&mut self) -> Result<usize, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut changed = 0;
        for (table, bump) in [("note", true), ("review_note", false)] {
            let rows: Vec<(String, String)> = {
                let mut st = tx.prepare(&format!("SELECT id, body FROM {table}"))?;
                let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                r.collect::<Result<_, _>>()?
            };
            for (id, body) in rows {
                let (clean, did) = crate::domain::sanitize::redact_note(&body, &self.known_secrets);
                if !did {
                    continue;
                }
                let sql = if bump {
                    format!("UPDATE {table} SET body = ?2, revision = revision + 1 WHERE id = ?1")
                } else {
                    format!("UPDATE {table} SET body = ?2 WHERE id = ?1")
                };
                tx.execute(&sql, params![id, clean])?;
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn create_note(
        &mut self,
        investigation_id: &str,
        evidence_id: Option<&str>,
        body: &str,
    ) -> Result<Note, StoreError> {
        let body = self.clean_note(body)?;
        let (id, now) = (self.new_id("note"), self.now());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO note (id, investigation_id, evidence_id, body, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params![id, investigation_id, evidence_id, body, now],
        )?;
        touch_investigation(&tx, investigation_id, now)?;
        tx.commit()?;
        self.note(&id)
    }

    /// Saves a note edit made on top of `base_revision`. If someone else saved
    /// in between, nothing is written and `Conflict` carries the current note.
    pub fn save_note(
        &mut self,
        id: &str,
        body: &str,
        base_revision: i64,
    ) -> Result<Note, StoreError> {
        let body = self.clean_note(body)?;
        let now = self.now();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE note SET body = ?2, revision = revision + 1, updated_at = ?3
             WHERE id = ?1 AND revision = ?4",
            params![id, body, now, base_revision],
        )?;
        if n == 0 {
            drop(tx);
            let current = self.note(id)?; // NotFound if it is gone
            return Err(StoreError::Conflict {
                current: Box::new(current),
            });
        }
        let inv: String = tx.query_row(
            "SELECT investigation_id FROM note WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        touch_investigation(&tx, &inv, now)?;
        tx.commit()?;
        self.note(id)
    }

    pub fn note(&self, id: &str) -> Result<Note, StoreError> {
        self.conn
            .query_row(
                "SELECT id, investigation_id, evidence_id, body, revision, created_at, updated_at
                 FROM note WHERE id = ?1",
                [id],
                note_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "note" })
    }

    pub fn notes(&self, investigation_id: &str) -> Result<Vec<Note>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id, investigation_id, evidence_id, body, revision, created_at, updated_at
             FROM note WHERE investigation_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = st.query_map([investigation_id], note_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- git context -------------------------------------------------------

    pub fn add_git_snapshot(
        &mut self,
        workspace_id: &str,
        run_id: Option<&str>,
        repo_root: &str,
        head_oid: Option<&str>,
        mut data: Value,
    ) -> Result<GitSnapshotRow, StoreError> {
        redact(&mut data);
        let text = data.to_string();
        if text.len() > GIT_SNAPSHOT_MAX_BYTES {
            return Err(StoreError::Invalid(format!(
                "Git snapshot is {} bytes, the limit is {GIT_SNAPSHOT_MAX_BYTES}",
                text.len()
            )));
        }
        let (id, now) = (self.new_id("git"), self.now());
        self.conn.execute(
            "INSERT INTO git_snapshot (id, workspace_id, run_id, captured_at, repo_root, head_oid, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, workspace_id, run_id, now, repo_root, head_oid, text],
        )?;
        self.git_snapshot(&id)
    }

    pub fn git_snapshot(&self, id: &str) -> Result<GitSnapshotRow, StoreError> {
        self.conn
            .query_row(
                "SELECT id, workspace_id, run_id, captured_at, repo_root, head_oid, data FROM git_snapshot WHERE id = ?1",
                [id],
                git_snapshot_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "Git snapshot" })
    }

    /// The latest snapshot of each run of the investigation.
    pub fn latest_git_snapshots(
        &self,
        investigation_id: &str,
    ) -> Result<Vec<GitSnapshotRow>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT g.id, g.workspace_id, g.run_id, g.captured_at, g.repo_root, g.head_oid, g.data
             FROM git_snapshot g JOIN run r ON r.id = g.run_id
             WHERE r.investigation_id = ?1
               AND g.id = (SELECT g2.id FROM git_snapshot g2 WHERE g2.run_id = g.run_id
                           ORDER BY g2.captured_at DESC, g2.id DESC LIMIT 1)
             ORDER BY r.created_at, r.id",
        )?;
        let rows = st.query_map([investigation_id], git_snapshot_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- search ------------------------------------------------------------

    /// Case-insensitive substring search over notes and evidence titles in a
    /// workspace (all investigations). Snapshots are not searched.
    pub fn search(&self, workspace_id: &str, query: &str) -> Result<Vec<SearchHit>, StoreError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if q.chars().count() > 200 {
            return Err(StoreError::Invalid(
                "search text is longer than 200 characters".into(),
            ));
        }
        let pattern = format!("%{}%", like_escape(q));
        let mut hits = Vec::new();
        let mut st = self.conn.prepare(
            "SELECT n.id, n.investigation_id, i.title, n.evidence_id, coalesce(e.title, 'Note'), n.body, n.updated_at
             FROM note n JOIN investigation i ON i.id = n.investigation_id
             LEFT JOIN evidence e ON e.id = n.evidence_id
             WHERE i.workspace_id = ?1 AND n.body LIKE ?2 ESCAPE '\\'
             ORDER BY n.updated_at DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![workspace_id, pattern, SEARCH_LIMIT as i64], |r| {
            let body: String = r.get(5)?;
            Ok(SearchHit {
                kind: "note",
                id: r.get(0)?,
                investigation_id: r.get(1)?,
                investigation_title: r.get(2)?,
                evidence_id: r.get(3)?,
                title: r.get(4)?,
                snippet: snippet(&body, q),
                updated_at: r.get(6)?,
            })
        })?;
        for h in rows {
            hits.push(h?);
        }
        let mut st = self.conn.prepare(
            "SELECT e.id, e.investigation_id, i.title, e.title, e.created_at
             FROM evidence e JOIN investigation i ON i.id = e.investigation_id
             WHERE i.workspace_id = ?1 AND e.title LIKE ?2 ESCAPE '\\'
             ORDER BY e.created_at DESC LIMIT ?3",
        )?;
        let rows = st.query_map(params![workspace_id, pattern, SEARCH_LIMIT as i64], |r| {
            let title: String = r.get(3)?;
            Ok(SearchHit {
                kind: "evidence",
                id: r.get(0)?,
                investigation_id: r.get(1)?,
                investigation_title: r.get(2)?,
                evidence_id: Some(r.get(0)?),
                snippet: title.clone(),
                title,
                updated_at: r.get(4)?,
            })
        })?;
        for h in rows {
            hits.push(h?);
        }
        Ok(hits)
    }

    // ---- session -----------------------------------------------------------

    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM app_setting WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Sets (or with `None` removes) a setting.
    pub fn set_setting(&mut self, key: &str, value: Option<&str>) -> Result<(), StoreError> {
        match value {
            Some(v) => {
                if v.len() > 4096 {
                    return Err(StoreError::Invalid("setting value is too long".into()));
                }
                self.conn.execute(
                    "INSERT INTO app_setting (key, value, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                    params![key, v, self.now()],
                )?;
            }
            None => {
                self.conn
                    .execute("DELETE FROM app_setting WHERE key = ?1", params![key])?;
            }
        }
        Ok(())
    }

    pub fn save_session(&mut self, workspace_id: &str, state: &Value) -> Result<(), StoreError> {
        let text = state.to_string();
        if text.len() > SESSION_MAX_BYTES {
            return Err(StoreError::Invalid(format!(
                "session state is {} bytes, the limit is {SESSION_MAX_BYTES}",
                text.len()
            )));
        }
        self.conn.execute(
            "INSERT INTO session (workspace_id, state, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (workspace_id) DO UPDATE SET state = excluded.state, updated_at = excluded.updated_at",
            params![workspace_id, text, self.now()],
        )?;
        Ok(())
    }

    pub fn session(&self, workspace_id: &str) -> Result<Option<Value>, StoreError> {
        let text: Option<String> = self
            .conn
            .query_row(
                "SELECT state FROM session WHERE workspace_id = ?1",
                [workspace_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
    }

    /// `PRAGMA integrity_check` == "ok".
    /// Row counts of the main tables (diagnostics: numbers only).
    pub fn table_counts(&self) -> Result<Vec<(&'static str, i64)>, StoreError> {
        let mut out = Vec::new();
        for t in [
            "workspace",
            "investigation",
            "run",
            "evidence",
            "note",
            "git_snapshot",
            "playbook",
            "retest",
            "export_record",
        ] {
            let n: i64 = self
                .conn
                .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))?;
            out.push((t, n));
        }
        Ok(out)
    }

    pub fn integrity_ok(&self) -> Result<bool, StoreError> {
        let s: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(s == "ok")
    }
}

// ---- helpers ---------------------------------------------------------------

fn insert_run(
    tx: &rusqlite::Transaction<'_>,
    investigation_id: &str,
    run_id: &str,
    run: &NewRun,
    now: i64,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO run (id, investigation_id, label, role, persistence, origin, event_count, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            run_id,
            investigation_id,
            run.label,
            run.role,
            run.persistence.as_str(),
            run.origin.to_string(),
            run.event_count,
            now
        ],
    )?;
    for s in &run.sources {
        tx.execute(
            "INSERT INTO source (run_id, source_id, kind, event_count) VALUES (?1, ?2, ?3, ?4)",
            params![run_id, s.source_id, s.kind, s.event_count],
        )?;
    }
    Ok(())
}

fn touch_investigation(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    now: i64,
) -> Result<(), StoreError> {
    let n = tx.execute(
        "UPDATE investigation SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    if n == 0 {
        return Err(StoreError::NotFound {
            what: "investigation",
        });
    }
    Ok(())
}

fn clean_title(title: &str) -> Result<String, StoreError> {
    let t = title.trim();
    if t.is_empty() {
        return Err(StoreError::Invalid("a title cannot be empty".into()));
    }
    if t.chars().count() > TITLE_MAX_CHARS {
        return Err(StoreError::Invalid(format!(
            "a title can have at most {TITLE_MAX_CHARS} characters"
        )));
    }
    Ok(t.to_owned())
}

fn check_note(body: &str) -> Result<(), StoreError> {
    if body.chars().count() > NOTE_MAX_CHARS {
        return Err(StoreError::Invalid(format!(
            "a note can have at most {NOTE_MAX_CHARS} characters"
        )));
    }
    Ok(())
}

fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// ~120 characters of `body` around the first case-insensitive match.
fn snippet(body: &str, q: &str) -> String {
    let lower = body.to_lowercase();
    let chars: Vec<char> = body.chars().collect();
    // char index of the match (lowercasing can change byte lengths, so count chars)
    let at = lower
        .find(&q.to_lowercase())
        .map(|b| lower[..b].chars().count())
        .unwrap_or(0)
        .min(chars.len());
    let start = at.saturating_sub(40);
    let end = (start + 120).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

fn random_hex() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let a = splitmix(nanos ^ (u64::from(std::process::id()) << 32));
    let b = splitmix(a ^ c.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!("{a:016x}{b:016x}")
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn json_col(r: &Row<'_>, i: usize) -> rusqlite::Result<Value> {
    let t: String = r.get(i)?;
    serde_json::from_str(&t).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn investigation_from_row(r: &Row<'_>) -> rusqlite::Result<Investigation> {
    Ok(Investigation {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        title: r.get(2)?,
        origin: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        opened_at: r.get(6)?,
    })
}

fn run_from_row(r: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: r.get(0)?,
        investigation_id: r.get(1)?,
        label: r.get(2)?,
        role: r.get(3)?,
        persistence: r.get(4)?,
        origin: json_col(r, 5)?,
        event_count: r.get(6)?,
        created_at: r.get(7)?,
        sources: Vec::new(),
    })
}

fn evidence_from_row(r: &Row<'_>) -> rusqlite::Result<Evidence> {
    let live: Option<String> = r.get(6)?;
    Ok(Evidence {
        id: r.get(0)?,
        investigation_id: r.get(1)?,
        kind: r.get(2)?,
        title: r.get(3)?,
        snapshot: json_col(r, 4)?,
        provenance: json_col(r, 5)?,
        live_ref: live.and_then(|t| serde_json::from_str(&t).ok()),
        created_at: r.get(7)?,
    })
}

fn git_snapshot_from_row(r: &Row<'_>) -> rusqlite::Result<GitSnapshotRow> {
    Ok(GitSnapshotRow {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        run_id: r.get(2)?,
        captured_at: r.get(3)?,
        repo_root: r.get(4)?,
        head_oid: r.get(5)?,
        data: json_col(r, 6)?,
    })
}

fn note_from_row(r: &Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        investigation_id: r.get(1)?,
        evidence_id: r.get(2)?,
        body: r.get(3)?,
        revision: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}
