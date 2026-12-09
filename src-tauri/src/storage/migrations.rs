//! Versioned schema. The version lives in `PRAGMA user_version`; each step
//! runs in its own transaction together with the version bump, so a crash
//! mid-migration leaves the previous version intact.
//!
//! Rules: never edit a shipped step, only append. A database whose version is
//! newer than this build knows is opened read-never: `migrate` refuses it
//! before touching the file.

use rusqlite::Connection;

use super::StoreError;

/// v1 — core model.
///
/// Evidence has no foreign key to `run`: a pin is a self-contained sanitized
/// snapshot and must survive deletion of the run (buffer) it came from.
/// `live_ref` is only an optional navigation hint back to that run.
const V1_CORE: &str = r#"
CREATE TABLE workspace (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    root_path   TEXT,
    created_at  INTEGER NOT NULL,
    opened_at   INTEGER NOT NULL
);

CREATE TABLE investigation (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    title         TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    origin        TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    opened_at     INTEGER NOT NULL,
    UNIQUE (workspace_id, origin)
);

CREATE TABLE run (
    id                TEXT PRIMARY KEY,
    investigation_id  TEXT NOT NULL REFERENCES investigation(id) ON DELETE CASCADE,
    label             TEXT NOT NULL,
    role              TEXT,
    persistence       TEXT NOT NULL CHECK (persistence IN ('temporary', 'recorded')),
    origin            TEXT NOT NULL CHECK (json_valid(origin)),
    event_count       INTEGER NOT NULL,
    created_at        INTEGER NOT NULL,
    UNIQUE (investigation_id, origin)
);

CREATE TABLE source (
    run_id       TEXT NOT NULL REFERENCES run(id) ON DELETE CASCADE,
    source_id    TEXT NOT NULL,
    kind         TEXT NOT NULL,
    event_count  INTEGER NOT NULL,
    PRIMARY KEY (run_id, source_id)
);

CREATE TABLE evidence (
    id                TEXT PRIMARY KEY,
    investigation_id  TEXT NOT NULL REFERENCES investigation(id) ON DELETE CASCADE,
    kind              TEXT NOT NULL,
    title             TEXT NOT NULL,
    snapshot          TEXT NOT NULL CHECK (json_valid(snapshot)),
    provenance        TEXT NOT NULL CHECK (json_valid(provenance)),
    live_ref          TEXT CHECK (live_ref IS NULL OR json_valid(live_ref)),
    created_at        INTEGER NOT NULL
);

CREATE TABLE note (
    id                TEXT PRIMARY KEY,
    investigation_id  TEXT NOT NULL REFERENCES investigation(id) ON DELETE CASCADE,
    evidence_id       TEXT REFERENCES evidence(id) ON DELETE SET NULL,
    body              TEXT NOT NULL,
    revision          INTEGER NOT NULL DEFAULT 1,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);

CREATE INDEX investigation_by_workspace ON investigation (workspace_id, opened_at DESC);
CREATE INDEX run_by_investigation ON run (investigation_id, created_at);
CREATE INDEX evidence_by_investigation ON evidence (investigation_id, created_at);
CREATE INDEX note_by_investigation ON note (investigation_id, updated_at DESC);
"#;

/// v2 — per-workspace session (what was open, which row), restored on launch.
const V2_SESSION: &str = r#"
CREATE TABLE session (
    workspace_id  TEXT PRIMARY KEY REFERENCES workspace(id) ON DELETE CASCADE,
    state         TEXT NOT NULL CHECK (json_valid(state)),
    updated_at    INTEGER NOT NULL
);
CREATE INDEX note_by_evidence ON note (evidence_id);
"#;

/// v3 — Git context captured for a run. A snapshot is a stored value: it
/// stays readable after the repository changes branch or is gone.
const V3_GIT: &str = r#"
CREATE TABLE git_snapshot (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    run_id        TEXT REFERENCES run(id) ON DELETE SET NULL,
    captured_at   INTEGER NOT NULL,
    repo_root     TEXT NOT NULL,
    head_oid      TEXT,
    data          TEXT NOT NULL CHECK (json_valid(data))
);
CREATE INDEX git_snapshot_by_run ON git_snapshot (run_id, captured_at DESC);
"#;

/// v4 — app settings (e.g. the adb binary the user chose). Values are
/// paths and flags, never secrets (those go to the Keychain).
const V4_SETTINGS: &str = r#"
CREATE TABLE app_setting (
    key         TEXT PRIMARY KEY CHECK (length(key) BETWEEN 1 AND 100),
    value       TEXT NOT NULL CHECK (length(value) <= 4096),
    updated_at  INTEGER NOT NULL
);
"#;

pub const MIGRATIONS: &[(i64, &str)] =
    &[(1, V1_CORE), (2, V2_SESSION), (3, V3_GIT), (4, V4_SETTINGS)];

pub const LATEST: i64 = 4;

pub fn user_version(conn: &Connection) -> Result<i64, StoreError> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Brings the schema to `target` (≤ `LATEST`). Returns the version reached.
pub fn migrate_to(conn: &mut Connection, target: i64) -> Result<i64, StoreError> {
    debug_assert!(target <= LATEST);
    let found = user_version(conn)?;
    if found > LATEST {
        return Err(StoreError::SchemaTooNew {
            found,
            supported: LATEST,
        });
    }
    for &(version, sql) in MIGRATIONS {
        if version <= found || version > target {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    user_version(conn)
}

pub fn migrate(conn: &mut Connection) -> Result<i64, StoreError> {
    migrate_to(conn, LATEST)
}
