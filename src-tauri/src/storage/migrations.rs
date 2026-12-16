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

/// v5 — backend sources (a log file to tail, a service to run; paths come
/// from native pickers), saved HTTP requests, variable sets per environment
/// (secret values live in the Keychain, only their names here) and the
/// history of sends (sanitized before it is written).
const V5_BACKEND: &str = r#"
CREATE TABLE backend_source (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL CHECK (kind IN ('file', 'service')),
    name          TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    path          TEXT NOT NULL,
    args          TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(args)),
    cwd           TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX backend_source_by_workspace ON backend_source (workspace_id, created_at);

CREATE TABLE http_request (
    id                 TEXT PRIMARY KEY,
    workspace_id       TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    name               TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    method             TEXT NOT NULL,
    url                TEXT NOT NULL,
    headers            TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(headers)),
    body               TEXT NOT NULL DEFAULT '',
    timeout_ms         INTEGER NOT NULL,
    request_id_header  TEXT NOT NULL DEFAULT 'X-Request-Id',
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
);
CREATE INDEX http_request_by_workspace ON http_request (workspace_id, created_at);

CREATE TABLE http_env (
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    name          TEXT NOT NULL CHECK (name IN ('local', 'staging')),
    vars          TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(vars)),
    secret_names  TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(secret_names)),
    updated_at    INTEGER NOT NULL,
    PRIMARY KEY (workspace_id, name)
);

CREATE TABLE http_exchange (
    id                TEXT PRIMARY KEY,
    workspace_id      TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    investigation_id  TEXT REFERENCES investigation(id) ON DELETE SET NULL,
    request_id        TEXT REFERENCES http_request(id) ON DELETE SET NULL,
    env               TEXT NOT NULL,
    correlation_id    TEXT NOT NULL,
    method            TEXT NOT NULL,
    url               TEXT NOT NULL,
    status            INTEGER,
    outcome           TEXT NOT NULL CHECK (outcome IN ('response', 'timeout', 'cancelled', 'failed')),
    sent_at           INTEGER NOT NULL,
    duration_ms       INTEGER NOT NULL,
    data              TEXT NOT NULL CHECK (json_valid(data))
);
CREATE INDEX http_exchange_by_request ON http_exchange (request_id, sent_at DESC);
CREATE INDEX http_exchange_by_investigation ON http_exchange (investigation_id, sent_at DESC);
CREATE INDEX http_exchange_by_correlation ON http_exchange (correlation_id);
"#;

/// v6 — connection profiles for the user's own databases (never this
/// store) and saved, parameterized queries. Passwords live in the Keychain.
const V6_DATABASES: &str = r#"
CREATE TABLE db_profile (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    name          TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    kind          TEXT NOT NULL CHECK (kind IN ('postgres', 'sqlite')),
    env           TEXT NOT NULL CHECK (env IN ('local', 'staging')),
    config        TEXT NOT NULL CHECK (json_valid(config)),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX db_profile_by_workspace ON db_profile (workspace_id, created_at);

CREATE TABLE db_query (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    name          TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    sql           TEXT NOT NULL CHECK (length(sql) BETWEEN 1 AND 100000),
    params        TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(params)),
    row_cap       INTEGER NOT NULL,
    timeout_ms    INTEGER NOT NULL,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX db_query_by_workspace ON db_query (workspace_id, created_at);
"#;

/// v7 — playbooks (QA steps, milestones, query refs, assertions), retests
/// of a run against one (verdict + sanitized result), and Markdown exports
/// (the exact text written, so later note edits do not change it).
const V7_PLAYBOOKS: &str = r#"
CREATE TABLE playbook (
    id                TEXT PRIMARY KEY,
    workspace_id      TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    investigation_id  TEXT REFERENCES investigation(id) ON DELETE SET NULL,
    name              TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    body              TEXT NOT NULL CHECK (json_valid(body)),
    revision          INTEGER NOT NULL,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
CREATE INDEX playbook_by_workspace ON playbook (workspace_id, updated_at DESC);

CREATE TABLE retest (
    id                 TEXT PRIMARY KEY,
    playbook_id        TEXT NOT NULL REFERENCES playbook(id) ON DELETE CASCADE,
    playbook_revision  INTEGER NOT NULL,
    investigation_id   TEXT NOT NULL REFERENCES investigation(id) ON DELETE CASCADE,
    run_id             TEXT NOT NULL,
    run_label          TEXT NOT NULL,
    verdict            TEXT NOT NULL CHECK (verdict IN ('pass', 'fail', 'inconclusive')),
    result             TEXT NOT NULL CHECK (json_valid(result)),
    created_at         INTEGER NOT NULL
);
CREATE INDEX retest_by_investigation ON retest (investigation_id, created_at DESC);

CREATE TABLE export_record (
    id                TEXT PRIMARY KEY,
    investigation_id  TEXT NOT NULL REFERENCES investigation(id) ON DELETE CASCADE,
    file_name         TEXT NOT NULL,
    markdown          TEXT NOT NULL CHECK (length(markdown) <= 4000000),
    options           TEXT NOT NULL CHECK (json_valid(options)),
    sha256            TEXT NOT NULL,
    created_at        INTEGER NOT NULL
);
CREATE INDEX export_by_investigation ON export_record (investigation_id, created_at DESC);
"#;

/// v8 — change review. Repositories watched per workspace; per repository
/// numbered review sessions between two commits; the files in a session with
/// their verdict; a timeline of recorded changes (sanitized line diff, or
/// counts only) and notes on a file or the whole session.
const V8_REVIEW: &str = r#"
CREATE TABLE review_repo (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    root          TEXT NOT NULL CHECK (length(root) BETWEEN 1 AND 4096),
    name          TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    origin        TEXT NOT NULL CHECK (origin IN ('workspace', 'added')),
    added_at      INTEGER NOT NULL,
    UNIQUE (workspace_id, root)
);

CREATE TABLE review_session (
    id           TEXT PRIMARY KEY,
    repo_id      TEXT NOT NULL REFERENCES review_repo(id) ON DELETE CASCADE,
    number       INTEGER NOT NULL CHECK (number >= 1),
    title        TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    branch       TEXT,
    base_oid     TEXT,
    state        TEXT NOT NULL CHECK (state IN ('active', 'parked', 'archived')),
    end_reason   TEXT CHECK (end_reason IN ('committed', 'switched', 'stash_dropped', 'discarded')),
    stash_oid    TEXT,
    commit_oid   TEXT,
    started_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    ended_at     INTEGER,
    UNIQUE (repo_id, number)
);
CREATE INDEX review_session_by_repo ON review_session (repo_id, number DESC);

CREATE TABLE review_file (
    session_id     TEXT NOT NULL REFERENCES review_session(id) ON DELETE CASCADE,
    path           TEXT NOT NULL CHECK (length(path) BETWEEN 1 AND 4096),
    state          TEXT NOT NULL CHECK (state IN ('changed', 'discarded', 'committed')),
    verdict        TEXT NOT NULL CHECK (verdict IN ('undecided', 'good', 'needs_change')),
    verdict_at     INTEGER,
    added          INTEGER NOT NULL DEFAULT 0,
    deleted        INTEGER NOT NULL DEFAULT 0,
    modifications  INTEGER NOT NULL DEFAULT 0,
    first_at       INTEGER NOT NULL,
    last_at        INTEGER NOT NULL,
    PRIMARY KEY (session_id, path)
);

CREATE TABLE review_entry (
    id          TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL REFERENCES review_session(id) ON DELETE CASCADE,
    path        TEXT,
    kind        TEXT NOT NULL CHECK (kind IN ('modified', 'added', 'deleted', 'discarded',
                    'offline', 'committed', 'parked', 'resumed', 'switched')),
    added       INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0,
    diff        TEXT CHECK (diff IS NULL OR json_valid(diff)),
    at          INTEGER NOT NULL
);
CREATE INDEX review_entry_by_session ON review_entry (session_id, at DESC);

CREATE TABLE review_note (
    id          TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL REFERENCES review_session(id) ON DELETE CASCADE,
    path        TEXT,
    body        TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 20000),
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX review_note_by_session ON review_note (session_id, created_at);
"#;

pub const MIGRATIONS: &[(i64, &str)] = &[
    (1, V1_CORE),
    (2, V2_SESSION),
    (3, V3_GIT),
    (4, V4_SETTINGS),
    (5, V5_BACKEND),
    (6, V6_DATABASES),
    (7, V7_PLAYBOOKS),
    (8, V8_REVIEW),
];

pub const LATEST: i64 = 8;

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
