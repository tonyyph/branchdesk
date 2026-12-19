//! Change review (v8): watched repositories, review sessions between two
//! commits, their files with verdicts, the timeline and notes.
//!
//! The recorder (`crate::review`) decides what happened in a tick and hands
//! the whole outcome to `apply_review_tick`, which writes it in one
//! transaction.

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;

use super::{Store, StoreError};
use crate::domain::review::{Progress, ReviewDiff, Verdict, progress};
use crate::domain::sanitize::redact_line;

/// Entries that keep their line diff; older ones keep counts only.
pub const DIFFS_KEPT: i64 = 200;
/// Entries returned with a session (newest first).
pub const ENTRIES_SHOWN: i64 = 500;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewRepo {
    pub id: String,
    pub workspace_id: String,
    pub root: String,
    pub name: String,
    /// workspace (the workspace's own repository) | added
    pub origin: String,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewSession {
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub branch: Option<String>,
    pub base_oid: Option<String>,
    /// active | parked (stashed) | archived
    pub state: String,
    /// committed | switched | stash_dropped | discarded
    pub end_reason: Option<String>,
    pub stash_oid: Option<String>,
    pub commit_oid: Option<String>,
    pub started_at: i64,
    pub updated_at: i64,
    pub ended_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewFile {
    pub path: String,
    /// changed | discarded | committed
    pub state: String,
    pub verdict: Verdict,
    pub verdict_at: Option<i64>,
    pub added: i64,
    pub deleted: i64,
    pub modifications: i64,
    pub first_at: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewEntry {
    pub id: String,
    pub path: Option<String>,
    pub kind: String,
    pub added: i64,
    pub deleted: i64,
    /// The line diff is still stored (see `DIFFS_KEPT`).
    pub has_diff: bool,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewNote {
    pub id: String,
    pub path: Option<String>,
    pub body: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionSummary {
    pub session: ReviewSession,
    /// Files still in the review (changed).
    pub files: i64,
    pub added: i64,
    pub deleted: i64,
    pub progress: Progress,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionView {
    pub summary: SessionSummary,
    pub files: Vec<ReviewFile>,
    pub entries: Vec<ReviewEntry>,
    pub entries_total: i64,
    pub notes: Vec<ReviewNote>,
}

// ---- what a recorder tick writes --------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct NewEntry {
    pub path: Option<String>,
    pub kind: &'static str,
    pub added: i64,
    pub deleted: i64,
    pub diff: Option<ReviewDiff>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub path: String,
    /// changed | discarded | committed
    pub state: &'static str,
    /// Lines added/removed against the session's base.
    pub added: i64,
    pub deleted: i64,
    /// The content changed: counts one more modification and sends the
    /// verdict back to undecided.
    pub modified: bool,
}

/// Session fields to change; `None` leaves a field as it is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionChange {
    pub base_oid: Option<Option<String>>,
    pub branch: Option<Option<String>>,
    pub state: Option<&'static str>,
    pub end_reason: Option<&'static str>,
    pub stash_oid: Option<Option<String>>,
    pub commit_oid: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tick {
    /// Start a session first (no active or parked one exists).
    pub start: Option<(Option<String>, Option<String>)>, // (branch, base_oid)
    pub files: Vec<FileChange>,
    pub entries: Vec<NewEntry>,
    /// Applied last (so an archived session still gets its final entries).
    pub session: Option<SessionChange>,
}

impl Tick {
    pub fn is_empty(&self) -> bool {
        self.start.is_none()
            && self.files.is_empty()
            && self.entries.is_empty()
            && self.session.is_none()
    }
}

// ---- rows ---------------------------------------------------------------------------

const SESSION_COLS: &str = "id, repo_id, number, title, branch, base_oid, state, end_reason, \
     stash_oid, commit_oid, started_at, updated_at, ended_at";

fn repo_row(r: &Row<'_>) -> rusqlite::Result<ReviewRepo> {
    Ok(ReviewRepo {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        root: r.get(2)?,
        name: r.get(3)?,
        origin: r.get(4)?,
        added_at: r.get(5)?,
    })
}

fn session_row(r: &Row<'_>) -> rusqlite::Result<ReviewSession> {
    Ok(ReviewSession {
        id: r.get(0)?,
        repo_id: r.get(1)?,
        number: r.get(2)?,
        title: r.get(3)?,
        branch: r.get(4)?,
        base_oid: r.get(5)?,
        state: r.get(6)?,
        end_reason: r.get(7)?,
        stash_oid: r.get(8)?,
        commit_oid: r.get(9)?,
        started_at: r.get(10)?,
        updated_at: r.get(11)?,
        ended_at: r.get(12)?,
    })
}

fn file_row(r: &Row<'_>) -> rusqlite::Result<ReviewFile> {
    let v: String = r.get(2)?;
    Ok(ReviewFile {
        path: r.get(0)?,
        state: r.get(1)?,
        verdict: Verdict::parse(&v).unwrap_or(Verdict::Undecided),
        verdict_at: r.get(3)?,
        added: r.get(4)?,
        deleted: r.get(5)?,
        modifications: r.get(6)?,
        first_at: r.get(7)?,
        last_at: r.get(8)?,
    })
}

fn invalid(m: impl Into<String>) -> StoreError {
    StoreError::Invalid(m.into())
}

/// A branch name or commit subject as shown in a title (redacted, 200 chars).
fn clip(s: &str) -> String {
    let (s, _) = redact_line(s.trim());
    s.chars().take(200).collect()
}

impl Store {
    // ---- repositories -------------------------------------------------------------

    /// The workspace's watched repositories; its own repository (if set) is
    /// always among them.
    pub fn review_repos(&mut self, workspace_id: &str) -> Result<Vec<ReviewRepo>, StoreError> {
        self.workspace(workspace_id)?;
        self.sync_review_repos()?;
        let mut st = self.conn.prepare(
            "SELECT id, workspace_id, root, name, origin, added_at FROM review_repo
             WHERE workspace_id = ?1 ORDER BY origin DESC, added_at",
        )?;
        let rows = st.query_map([workspace_id], repo_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Makes every workspace's own repository watched. A workspace whose
    /// repository changed keeps the old one's history as an added repository.
    pub fn sync_review_repos(&mut self) -> Result<(), StoreError> {
        let roots: Vec<(String, String)> = {
            let mut st = self
                .conn
                .prepare("SELECT id, root_path FROM workspace WHERE root_path IS NOT NULL")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        let now = self.now();
        let ids: Vec<String> = roots.iter().map(|_| self.new_id("rrepo")).collect();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE review_repo SET origin = 'added'
             WHERE origin = 'workspace' AND root IS NOT
                (SELECT root_path FROM workspace w WHERE w.id = review_repo.workspace_id)",
            [],
        )?;
        for ((ws, root), id) in roots.iter().zip(ids) {
            let name = std::path::Path::new(root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.clone());
            tx.execute(
                "INSERT INTO review_repo (id, workspace_id, root, name, origin, added_at)
                 VALUES (?1, ?2, ?3, ?4, 'workspace', ?5)
                 ON CONFLICT (workspace_id, root) DO UPDATE SET origin = 'workspace'",
                params![id, ws, root, clip(&name), now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every watched repository of every workspace (the recorder's list).
    pub fn all_review_repos(&self) -> Result<Vec<ReviewRepo>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id, workspace_id, root, name, origin, added_at FROM review_repo ORDER BY added_at",
        )?;
        let rows = st.query_map([], repo_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn review_repo(&self, id: &str) -> Result<ReviewRepo, StoreError> {
        self.conn
            .query_row(
                "SELECT id, workspace_id, root, name, origin, added_at FROM review_repo WHERE id = ?1",
                [id],
                repo_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "review repository" })
    }

    pub fn add_review_repo(
        &mut self,
        workspace_id: &str,
        root: &str,
        name: &str,
    ) -> Result<ReviewRepo, StoreError> {
        self.workspace(workspace_id)?;
        let (id, now) = (self.new_id("rrepo"), self.now());
        self.conn.execute(
            "INSERT INTO review_repo (id, workspace_id, root, name, origin, added_at)
             VALUES (?1, ?2, ?3, ?4, 'added', ?5)
             ON CONFLICT (workspace_id, root) DO NOTHING",
            params![id, workspace_id, root, clip(name), now],
        )?;
        let id: String = self.conn.query_row(
            "SELECT id FROM review_repo WHERE workspace_id = ?1 AND root = ?2",
            params![workspace_id, root],
            |r| r.get(0),
        )?;
        self.review_repo(&id)
    }

    /// Stops watching an added repository and deletes its review history.
    /// The workspace's own repository cannot be removed here.
    pub fn remove_review_repo(&mut self, id: &str) -> Result<(), StoreError> {
        let repo = self.review_repo(id)?;
        if repo.origin == "workspace" {
            return Err(invalid("the workspace's own repository is always reviewed"));
        }
        self.conn
            .execute("DELETE FROM review_repo WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- sessions -----------------------------------------------------------------

    /// The repository's running session, if any (at most one is active).
    pub fn open_review_session(&self, repo_id: &str) -> Result<Option<ReviewSession>, StoreError> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {SESSION_COLS} FROM review_session
                     WHERE repo_id = ?1 AND state = 'active'
                     ORDER BY number DESC LIMIT 1"
                ),
                [repo_id],
                session_row,
            )
            .optional()?)
    }

    /// Sessions parked by a stash, waiting for it to come back.
    pub fn parked_review_sessions(&self, repo_id: &str) -> Result<Vec<ReviewSession>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {SESSION_COLS} FROM review_session WHERE repo_id = ?1 AND state = 'parked'
             ORDER BY number"
        ))?;
        let rows = st.query_map([repo_id], session_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn review_session(&self, id: &str) -> Result<ReviewSession, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {SESSION_COLS} FROM review_session WHERE id = ?1"),
                [id],
                session_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound {
                what: "review session",
            })
    }

    /// The files of a session, changed ones first, then by path.
    pub fn review_files(&self, session_id: &str) -> Result<Vec<ReviewFile>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT path, state, verdict, verdict_at, added, deleted, modifications, first_at, last_at
             FROM review_file WHERE session_id = ?1
             ORDER BY state = 'changed' DESC, path",
        )?;
        let rows = st.query_map([session_id], file_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn summary(&self, session: ReviewSession) -> Result<SessionSummary, StoreError> {
        let files = self.review_files(&session.id)?;
        let live: Vec<&ReviewFile> = files.iter().filter(|f| f.state == "changed").collect();
        Ok(SessionSummary {
            files: live.len() as i64,
            added: live.iter().map(|f| f.added).sum(),
            deleted: live.iter().map(|f| f.deleted).sum(),
            progress: progress(live.iter().map(|f| f.verdict)),
            session,
        })
    }

    /// The repository's sessions, newest first.
    pub fn review_sessions(
        &self,
        repo_id: &str,
        limit: i64,
    ) -> Result<Vec<SessionSummary>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {SESSION_COLS} FROM review_session WHERE repo_id = ?1 ORDER BY number DESC LIMIT ?2"
        ))?;
        let sessions: Vec<ReviewSession> = st
            .query_map(params![repo_id, limit], session_row)?
            .collect::<Result<_, _>>()?;
        sessions.into_iter().map(|s| self.summary(s)).collect()
    }

    pub fn review_session_view(&self, id: &str) -> Result<SessionView, StoreError> {
        let session = self.review_session(id)?;
        let files = self.review_files(id)?;
        let mut st = self.conn.prepare(
            "SELECT id, path, kind, added, deleted, diff IS NOT NULL, at FROM review_entry
             WHERE session_id = ?1 ORDER BY at DESC, rowid DESC LIMIT ?2",
        )?;
        let entries = st
            .query_map(params![id, ENTRIES_SHOWN], |r| {
                Ok(ReviewEntry {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    kind: r.get(2)?,
                    added: r.get(3)?,
                    deleted: r.get(4)?,
                    has_diff: r.get(5)?,
                    at: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let entries_total: i64 = self.conn.query_row(
            "SELECT count(*) FROM review_entry WHERE session_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let mut st = self.conn.prepare(
            "SELECT id, path, body, created_at, updated_at FROM review_note
             WHERE session_id = ?1 ORDER BY created_at, rowid",
        )?;
        let notes = st
            .query_map([id], |r| {
                Ok(ReviewNote {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    body: r.get(2)?,
                    created_at: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let summary = self.summary(session)?;
        Ok(SessionView {
            summary,
            files,
            entries,
            entries_total,
            notes,
        })
    }

    /// The stored line diff of one timeline entry (`None` once dropped).
    pub fn review_entry_diff(
        &self,
        entry_id: &str,
    ) -> Result<(ReviewEntry, Option<ReviewDiff>), StoreError> {
        let row: Option<(ReviewEntry, Option<String>)> = self
            .conn
            .query_row(
                "SELECT id, path, kind, added, deleted, diff IS NOT NULL, at, diff
                 FROM review_entry WHERE id = ?1",
                [entry_id],
                |r| {
                    Ok((
                        ReviewEntry {
                            id: r.get(0)?,
                            path: r.get(1)?,
                            kind: r.get(2)?,
                            added: r.get(3)?,
                            deleted: r.get(4)?,
                            has_diff: r.get(5)?,
                            at: r.get(6)?,
                        },
                        r.get(7)?,
                    ))
                },
            )
            .optional()?;
        let (entry, raw) = row.ok_or(StoreError::NotFound {
            what: "review entry",
        })?;
        let diff = match raw {
            Some(t) => Some(
                serde_json::from_str(&t)
                    .map_err(|e| invalid(format!("stored diff unreadable: {e}")))?,
            ),
            None => None,
        };
        Ok((entry, diff))
    }

    // ---- what the person does -------------------------------------------------------

    pub fn set_review_verdict(
        &mut self,
        session_id: &str,
        path: &str,
        verdict: Verdict,
    ) -> Result<ReviewFile, StoreError> {
        let now = self.now();
        let at = (verdict != Verdict::Undecided).then_some(now);
        let n = self.conn.execute(
            "UPDATE review_file SET verdict = ?3, verdict_at = ?4 WHERE session_id = ?1 AND path = ?2",
            params![session_id, path, verdict.as_str(), at],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound {
                what: "review file",
            });
        }
        self.conn
            .query_row(
                "SELECT path, state, verdict, verdict_at, added, deleted, modifications, first_at, last_at
                 FROM review_file WHERE session_id = ?1 AND path = ?2",
                params![session_id, path],
                file_row,
            )
            .map_err(Into::into)
    }

    pub fn add_review_note(
        &mut self,
        session_id: &str,
        path: Option<&str>,
        body: &str,
    ) -> Result<ReviewNote, StoreError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(invalid("a note needs some text"));
        }
        let (body, _) = crate::domain::sanitize::redact_note(body, &self.known_secrets);
        let body = body.as_str();
        self.review_session(session_id)?;
        let (id, now) = (self.new_id("rnote"), self.now());
        self.conn.execute(
            "INSERT INTO review_note (id, session_id, path, body, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, session_id, path, body, now],
        )?;
        Ok(ReviewNote {
            id,
            path: path.map(str::to_owned),
            body: body.to_owned(),
            created_at: now,
            updated_at: now,
        })
    }

    pub fn delete_review_note(&mut self, id: &str) -> Result<(), StoreError> {
        let n = self
            .conn
            .execute("DELETE FROM review_note WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(StoreError::NotFound {
                what: "review note",
            });
        }
        Ok(())
    }

    // ---- what the recorder writes ------------------------------------------------------

    /// Writes one tick to the repository's active session (or starts one).
    pub fn apply_review_tick(
        &mut self,
        repo_id: &str,
        tick: &Tick,
    ) -> Result<Option<String>, StoreError> {
        let active = self.open_review_session(repo_id)?.map(|s| s.id);
        let mut out = self.apply_review_ticks(repo_id, &[(active, tick.clone())])?;
        Ok(out.pop().flatten())
    }

    /// Writes a recorder tick for `repo_id` in a single transaction. Each
    /// part targets a session (`None`: start one if the part says so) and
    /// returns the session it applied to.
    pub fn apply_review_ticks(
        &mut self,
        repo_id: &str,
        parts: &[(Option<String>, Tick)],
    ) -> Result<Vec<Option<String>>, StoreError> {
        let now = self.now();
        let ids: Vec<(String, Vec<String>)> = parts
            .iter()
            .map(|(_, t)| {
                let entries = t.entries.iter().map(|_| self.new_id("rentry")).collect();
                (self.new_id("rsess"), entries)
            })
            .collect();
        let tx = self.conn.transaction()?;
        let mut applied = Vec::with_capacity(parts.len());
        for ((target, tick), (new_id, entry_ids)) in parts.iter().zip(ids) {
            applied.push(apply_one(
                &tx,
                repo_id,
                target.as_deref(),
                tick,
                new_id,
                &entry_ids,
                now,
            )?);
        }
        tx.commit()?;
        Ok(applied)
    }
}

fn apply_one(
    tx: &rusqlite::Transaction<'_>,
    repo_id: &str,
    target: Option<&str>,
    tick: &Tick,
    new_id: String,
    entry_ids: &[String],
    now: i64,
) -> Result<Option<String>, StoreError> {
    if tick.is_empty() {
        return Ok(target.map(str::to_owned));
    }
    let session_id = match (target, &tick.start) {
        (Some(s), _) => s.to_owned(),
        (None, Some((branch, base))) => {
            let number: i64 = tx.query_row(
                "SELECT coalesce(max(number), 0) + 1 FROM review_session WHERE repo_id = ?1",
                [repo_id],
                |r| r.get(0),
            )?;
            let title = match branch {
                Some(b) => format!("Changes on {}", clip(b)),
                None => "Changes on a detached HEAD".to_owned(),
            };
            tx.execute(
                "INSERT INTO review_session (id, repo_id, number, title, branch, base_oid, state,
                        started_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?7)",
                params![new_id, repo_id, number, title, branch, base, now],
            )?;
            new_id
        }
        (None, None) => return Ok(None),
    };
    for f in &tick.files {
        tx.execute(
                "INSERT INTO review_file (session_id, path, state, verdict, added, deleted,
                    modifications, first_at, last_at)
                 VALUES (?1, ?2, ?3, 'undecided', ?4, ?5, ?6, ?7, ?7)
                 ON CONFLICT (session_id, path) DO UPDATE SET
                    state = excluded.state,
                    added = excluded.added,
                    deleted = excluded.deleted,
                    modifications = modifications + excluded.modifications,
                    last_at = CASE WHEN excluded.modifications > 0 THEN excluded.last_at ELSE last_at END,
                    verdict = CASE WHEN excluded.modifications > 0 THEN 'undecided' ELSE verdict END,
                    verdict_at = CASE WHEN excluded.modifications > 0 THEN NULL ELSE verdict_at END",
                params![session_id, f.path, f.state, f.added, f.deleted, i64::from(f.modified), now],
            )?;
    }
    for (e, id) in tick.entries.iter().zip(entry_ids) {
        let diff = match &e.diff {
            Some(d) => Some(serde_json::to_string(d).map_err(|e| invalid(e.to_string()))?),
            None => None,
        };
        tx.execute(
            "INSERT INTO review_entry (id, session_id, path, kind, added, deleted, diff, at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id, session_id, e.path, e.kind, e.added, e.deleted, diff, now
            ],
        )?;
    }
    if !tick.entries.is_empty() {
        tx.execute(
            "UPDATE review_entry SET diff = NULL
                 WHERE session_id = ?1 AND diff IS NOT NULL AND id NOT IN (
                    SELECT id FROM review_entry WHERE session_id = ?1 AND diff IS NOT NULL
                    ORDER BY at DESC, rowid DESC LIMIT ?2)",
            params![session_id, DIFFS_KEPT],
        )?;
    }
    let c = tick.session.clone().unwrap_or_default();
    tx.execute(
        "UPDATE review_session SET
                base_oid   = CASE WHEN ?2 THEN ?3 ELSE base_oid END,
                branch     = CASE WHEN ?4 THEN ?5 ELSE branch END,
                state      = coalesce(?6, state),
                end_reason = coalesce(?7, end_reason),
                stash_oid  = CASE WHEN ?8 THEN ?9 ELSE stash_oid END,
                commit_oid = coalesce(?10, commit_oid),
                title      = coalesce(?11, title),
                ended_at   = CASE WHEN ?6 = 'archived' THEN ?12 ELSE ended_at END,
                updated_at = ?12
             WHERE id = ?1",
        params![
            session_id,
            c.base_oid.is_some(),
            c.base_oid.flatten(),
            c.branch.is_some(),
            c.branch.flatten(),
            c.state,
            c.end_reason,
            c.stash_oid.is_some(),
            c.stash_oid.flatten(),
            c.commit_oid,
            c.title.as_deref().map(clip),
            now,
        ],
    )?;
    Ok(Some(session_id))
}
