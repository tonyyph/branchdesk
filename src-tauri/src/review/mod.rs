//! Change review recorder. Every few seconds, for each watched repository:
//! read `git status` (read-only), find the files whose content changed since
//! the last look, and record what happened in the repository's review
//! session: a timeline entry per change (sanitized line diff against the
//! previous version, or against the last commit on first sight), the file's
//! counts against the session's base, and the session's own transitions:
//!
//! - HEAD moved forward and none of the session's files are still changed →
//!   the session is archived as committed (titled with the commit subject);
//!   some still changed → partial commit, the session goes on from the new
//!   commit with the rest.
//! - HEAD moved elsewhere (branch switch, reset) → the session follows if its
//!   work came along (some of its files are still changed), else it is
//!   archived as switched.
//! - All of the session's files went clean while a new stash appeared →
//!   parked until that stash is gone: popped with the files back → resumed;
//!   gone otherwise → archived (stash dropped).
//! - A file went back to its committed content → discarded (kept in the
//!   timeline); no changed file left → archived as discarded.
//!
//! The previous version of a file is kept in memory only (never written to
//! disk). After a restart, a known file whose counts changed meanwhile gets
//! one "offline" entry with counts and no lines.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path};
use std::time::SystemTime;

use crate::domain::review::{self as rv, Content, TEXT_LIMIT};
use crate::sources::git::{self, GitError, GitRunner};
use crate::storage::review::{FileChange, NewEntry, ReviewFile, ReviewRepo, SessionChange, Tick};
use crate::storage::{Store, StoreError};

#[cfg(test)]
mod tests;

/// Files read per repository per tick (the rest wait for the next one).
pub const READS_PER_TICK: usize = 200;
/// Previous versions kept in memory per repository.
pub const MEMORY_LIMIT: usize = 64 * 1024 * 1024;

/// Store access for the recorder: the app's locked store, or a plain one in tests.
pub trait StoreAccess {
    fn run<T>(&self, f: impl FnOnce(&mut Store) -> Result<T, StoreError>) -> Result<T, String>;
}

impl StoreAccess for std::cell::RefCell<Store> {
    fn run<T>(&self, f: impl FnOnce(&mut Store) -> Result<T, StoreError>) -> Result<T, String> {
        f(&mut self.borrow_mut()).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    exists: bool,
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
struct Seen {
    fp: Fingerprint,
    content: Content,
}

#[derive(Debug, Default)]
struct RepoMemory {
    started: bool,
    stash_top: Option<String>,
    head_cache_for: Option<String>,
    head_cache: HashMap<String, Content>,
    seen: HashMap<String, Seen>,
    bytes: usize,
}

impl RepoMemory {
    fn remember(&mut self, path: &str, fp: Fingerprint, content: Content) {
        let size = |c: &Content| match c {
            Content::Text(t) => t.len(),
            _ => 0,
        };
        if let Some(old) = self.seen.remove(path) {
            self.bytes = self.bytes.saturating_sub(size(&old.content));
        }
        let content = if self.bytes + size(&content) > MEMORY_LIMIT {
            Content::TooLarge // the next entry for this file gets counts only
        } else {
            content
        };
        self.bytes += size(&content);
        self.seen.insert(path.to_owned(), Seen { fp, content });
    }
    fn forget(&mut self, path: &str) {
        if let Some(Seen {
            content: Content::Text(t),
            ..
        }) = self.seen.remove(path)
        {
            self.bytes = self.bytes.saturating_sub(t.len());
        }
    }
}

/// What one tick did in one repository (numbers only).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RepoTick {
    pub entries: usize,
    pub wrote: bool,
}

#[derive(Debug, Default)]
pub struct Recorder {
    repos: HashMap<String, RepoMemory>,
}

/// Paths from `git status` are relative to the work tree; refuse anything else.
fn safe(path: &str) -> bool {
    let p = Path::new(path);
    !path.is_empty() && p.is_relative() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

fn fingerprint(root: &Path, path: &str) -> Fingerprint {
    match std::fs::symlink_metadata(root.join(path)) {
        Ok(m) => Fingerprint {
            exists: true,
            len: m.len(),
            modified: m.modified().ok(),
        },
        Err(_) => Fingerprint {
            exists: false,
            len: 0,
            modified: None,
        },
    }
}

/// The change of one file against `base` (a commit id; `None` = no commit
/// yet): the "since the last commit" view, read live from disk.
pub fn file_diff(
    git: &GitRunner,
    root: &Path,
    base: Option<&str>,
    path: &str,
) -> Result<rv::ReviewDiff, String> {
    if !safe(path) {
        return Err("not a path inside the repository".into());
    }
    let old = match base {
        None => Content::Missing,
        Some(b) => {
            match git::blob_at(git, root, b, path, TEXT_LIMIT + 1).map_err(|e| e.to_string())? {
                None => Content::Missing,
                Some(o) => Content::from_bytes(&o.stdout, o.truncated),
            }
        }
    };
    let new = read(root, path, fingerprint(root, path));
    Ok(rv::diff(path, &old, &new))
}

fn read(root: &Path, path: &str, fp: Fingerprint) -> Content {
    if !fp.exists {
        return Content::Missing;
    }
    let full = root.join(path);
    match std::fs::symlink_metadata(&full) {
        Ok(m) if m.file_type().is_symlink() || m.is_dir() => return Content::Binary,
        Ok(m) if m.len() as usize > TEXT_LIMIT => return Content::TooLarge,
        Err(_) => return Content::Missing,
        _ => {}
    }
    match std::fs::read(&full) {
        Ok(bytes) => Content::from_bytes(&bytes, false),
        Err(_) => Content::Missing,
    }
}

fn kind(old: &Content, new: &Content) -> &'static str {
    match (old, new) {
        (Content::Missing, _) => "added",
        (_, Content::Missing) => "deleted",
        _ => "modified",
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets repositories no longer watched.
    pub fn retain(&mut self, ids: &BTreeSet<String>) {
        self.repos.retain(|id, _| ids.contains(id));
    }

    fn head_content(
        mem: &mut RepoMemory,
        git: &GitRunner,
        root: &Path,
        head: Option<&str>,
        path: &str,
    ) -> Result<Content, GitError> {
        if mem.head_cache_for.as_deref() != head {
            mem.head_cache.clear();
            mem.head_cache_for = head.map(str::to_owned);
        }
        if let Some(c) = mem.head_cache.get(path) {
            return Ok(c.clone());
        }
        let c = match head {
            None => Content::Missing,
            Some(h) => match git::blob_at(git, root, h, path, TEXT_LIMIT + 1)? {
                None => Content::Missing,
                Some(o) => Content::from_bytes(&o.stdout, o.truncated),
            },
        };
        mem.head_cache.insert(path.to_owned(), c.clone());
        Ok(c)
    }

    /// One look at one repository; writes what changed in one transaction.
    pub fn tick_repo(
        &mut self,
        git: &GitRunner,
        store: &impl StoreAccess,
        repo: &ReviewRepo,
    ) -> Result<RepoTick, String> {
        let root = Path::new(&repo.root);
        if !root.is_dir() {
            return Err("the repository folder is gone".into());
        }
        let ge = |e: GitError| e.to_string();
        let status = git::status_entries(git, root).map_err(ge)?;
        let head = status.oid.clone();
        let branch = status.branch.clone();
        let mut dirty: BTreeSet<String> = BTreeSet::new();
        for e in &status.entries {
            for p in std::iter::once(&e.path).chain(e.old_path.iter()) {
                if safe(p) && !p.ends_with('/') {
                    dirty.insert(p.clone());
                }
            }
        }
        let stashes = git::stash_list(git, root).map_err(ge)?;

        let repo_id = repo.id.clone();
        let (active, parked) = store.run(|s| {
            Ok((
                s.open_review_session(&repo_id)?,
                s.parked_review_sessions(&repo_id)?,
            ))
        })?;
        let mut parked_files: HashMap<String, Vec<ReviewFile>> = HashMap::new();
        for p in &parked {
            let id = p.id.clone();
            parked_files.insert(p.id.clone(), store.run(|s| s.review_files(&id))?);
        }
        let mut active = active;
        let mut active_files: Vec<ReviewFile> = match &active {
            Some(a) => {
                let id = a.id.clone();
                store.run(|s| s.review_files(&id))?
            }
            None => Vec::new(),
        };

        let mem = self.repos.entry(repo.id.clone()).or_default();
        let first_look = !mem.started;
        let mut parts: Vec<(Option<String>, Tick)> = Vec::new();

        // ---- parked sessions: is their stash still there? ----
        for p in &parked {
            let gone = p.stash_oid.as_ref().is_none_or(|s| !stashes.contains(s));
            if !gone {
                continue;
            }
            let files = &parked_files[&p.id];
            let back = files
                .iter()
                .any(|f| f.state == "changed" && dirty.contains(&f.path));
            if back && active.is_none() {
                parts.push((
                    Some(p.id.clone()),
                    Tick {
                        entries: vec![NewEntry {
                            path: None,
                            kind: "resumed",
                            added: 0,
                            deleted: 0,
                            diff: None,
                        }],
                        session: Some(SessionChange {
                            state: Some("active"),
                            stash_oid: Some(None),
                            ..SessionChange::default()
                        }),
                        ..Tick::default()
                    },
                ));
                let mut resumed = p.clone();
                resumed.state = "active".into();
                active = Some(resumed);
                active_files = files.clone();
            } else {
                parts.push((
                    Some(p.id.clone()),
                    Tick {
                        session: Some(SessionChange {
                            state: Some("archived"),
                            end_reason: Some("stash_dropped"),
                            ..SessionChange::default()
                        }),
                        ..Tick::default()
                    },
                ));
            }
        }

        let mut target = active.as_ref().map(|s| s.id.clone());
        let mut tick = Tick::default();
        let mut changed: BTreeMap<String, ReviewFile> = active_files
            .into_iter()
            .filter(|f| f.state == "changed")
            .map(|f| (f.path.clone(), f))
            .collect();
        let mut recount: BTreeSet<String> = BTreeSet::new();
        let mut entries = 0usize;

        // ---- HEAD moved under the active session ----
        if let Some(s) = active.as_ref().filter(|s| s.base_oid != head) {
            let descends = match (&s.base_oid, &head) {
                (Some(b), Some(h)) => git::is_ancestor(git, root, b, h).map_err(ge)?,
                (None, Some(_)) => true,
                (_, None) => false,
            };
            let still: Vec<String> = changed
                .keys()
                .filter(|p| dirty.contains(*p))
                .cloned()
                .collect();
            if descends {
                let subject = match &head {
                    Some(h) => git::commit_subject(git, root, h).map_err(ge)?,
                    None => String::new(),
                };
                let (mut add, mut del) = (0, 0);
                for f in changed.values().filter(|f| !dirty.contains(&f.path)) {
                    add += f.added;
                    del += f.deleted;
                    tick.files.push(FileChange {
                        path: f.path.clone(),
                        state: "committed",
                        added: f.added,
                        deleted: f.deleted,
                        modified: false,
                    });
                }
                tick.entries.push(NewEntry {
                    path: None,
                    kind: "committed",
                    added: add,
                    deleted: del,
                    diff: None,
                });
                entries += 1;
                if still.is_empty() {
                    tick.session = Some(SessionChange {
                        state: Some("archived"),
                        end_reason: Some("committed"),
                        commit_oid: head.clone(),
                        title: Some(subject).filter(|t| !t.is_empty()),
                        ..SessionChange::default()
                    });
                    parts.push((target.take(), std::mem::take(&mut tick)));
                    changed.clear();
                } else {
                    tick.session = Some(SessionChange {
                        base_oid: Some(head.clone()),
                        branch: Some(branch.clone()),
                        ..SessionChange::default()
                    });
                    changed.retain(|p, _| dirty.contains(p));
                    recount.extend(still);
                }
            } else if still.is_empty() {
                tick.entries.push(NewEntry {
                    path: None,
                    kind: "switched",
                    added: 0,
                    deleted: 0,
                    diff: None,
                });
                tick.session = Some(SessionChange {
                    state: Some("archived"),
                    end_reason: Some("switched"),
                    ..SessionChange::default()
                });
                parts.push((target.take(), std::mem::take(&mut tick)));
                changed.clear();
                entries += 1;
            } else {
                tick.entries.push(NewEntry {
                    path: None,
                    kind: "switched",
                    added: 0,
                    deleted: 0,
                    diff: None,
                });
                tick.session = Some(SessionChange {
                    base_oid: Some(head.clone()),
                    branch: Some(branch.clone()),
                    ..SessionChange::default()
                });
                recount.extend(still);
                entries += 1;
            }
            mem.seen.retain(|p, _| dirty.contains(p));
        }

        // ---- the session's files all went clean while a new stash appeared ----
        let new_stash =
            !first_look && !stashes.is_empty() && stashes.first() != mem.stash_top.as_ref();
        if target.is_some()
            && new_stash
            && !changed.is_empty()
            && changed.keys().all(|p| !dirty.contains(p))
        {
            tick.entries.push(NewEntry {
                path: None,
                kind: "parked",
                added: 0,
                deleted: 0,
                diff: None,
            });
            tick.session = Some(SessionChange {
                state: Some("parked"),
                stash_oid: Some(stashes.first().cloned()),
                ..SessionChange::default()
            });
            parts.push((target.take(), std::mem::take(&mut tick)));
            for p in changed.keys() {
                mem.forget(p);
            }
            changed.clear();
            entries += 1;
        }

        // ---- files of the session that went back to the committed content ----
        if target.is_some() {
            let gone: Vec<ReviewFile> = changed
                .values()
                .filter(|f| !dirty.contains(&f.path))
                .cloned()
                .collect();
            for f in gone {
                let before = mem.seen.get(&f.path).map(|s| s.content.clone());
                let diff = match before {
                    Some(b) => {
                        let h = Self::head_content(mem, git, root, head.as_deref(), &f.path)
                            .map_err(ge)?;
                        Some(rv::diff(&f.path, &b, &h))
                    }
                    None => None,
                };
                tick.files.push(FileChange {
                    path: f.path.clone(),
                    state: "discarded",
                    added: 0,
                    deleted: 0,
                    modified: false,
                });
                tick.entries.push(NewEntry {
                    path: Some(f.path.clone()),
                    kind: "discarded",
                    added: f.added,
                    deleted: f.deleted,
                    diff,
                });
                changed.remove(&f.path);
                mem.forget(&f.path);
                entries += 1;
            }
        }

        // ---- changed files: what is new since the last look ----
        let mut reads = 0usize;
        for path in &dirty {
            let fp = fingerprint(root, path);
            let force = recount.contains(path);
            if !force && mem.seen.get(path).is_some_and(|seen| seen.fp == fp) {
                continue;
            }
            if reads >= READS_PER_TICK {
                break;
            }
            reads += 1;
            let new = read(root, path, fp);
            let base = Self::head_content(mem, git, root, head.as_deref(), path).map_err(ge)?;
            let vs_base = rv::diff(path, &base, &new);
            let known = changed.get(path).cloned();
            if vs_base.is_empty() {
                // same as the commit (e.g. only staged, or edited back)
                if let Some(f) = known.filter(|_| target.is_some()) {
                    let diff = mem.seen.get(path).map(|s| rv::diff(path, &s.content, &new));
                    tick.files.push(FileChange {
                        path: path.clone(),
                        state: "discarded",
                        added: 0,
                        deleted: 0,
                        modified: false,
                    });
                    tick.entries.push(NewEntry {
                        path: Some(path.clone()),
                        kind: "discarded",
                        added: f.added,
                        deleted: f.deleted,
                        diff,
                    });
                    changed.remove(path);
                    entries += 1;
                }
                mem.remember(path, fp, new);
                continue;
            }
            let entry: Option<NewEntry> = match mem.seen.get(path) {
                Some(seen) => {
                    let d = rv::diff(path, &seen.content, &new);
                    if d.is_empty() {
                        None
                    } else {
                        Some(NewEntry {
                            path: Some(path.clone()),
                            kind: kind(&seen.content, &new),
                            added: d.added as i64,
                            deleted: d.deleted as i64,
                            diff: Some(d),
                        })
                    }
                }
                None => match &known {
                    // known from before a restart: only say it changed meanwhile
                    Some(f)
                        if f.added == vs_base.added as i64
                            && f.deleted == vs_base.deleted as i64 =>
                    {
                        None
                    }
                    Some(_) => Some(NewEntry {
                        path: Some(path.clone()),
                        kind: "offline",
                        added: vs_base.added as i64,
                        deleted: vs_base.deleted as i64,
                        diff: None,
                    }),
                    None => Some(NewEntry {
                        path: Some(path.clone()),
                        kind: kind(&base, &new),
                        added: vs_base.added as i64,
                        deleted: vs_base.deleted as i64,
                        diff: Some(vs_base.clone()),
                    }),
                },
            };
            let counts_moved = known.as_ref().is_none_or(|f| {
                f.added != vs_base.added as i64 || f.deleted != vs_base.deleted as i64
            });
            if entry.is_some() || counts_moved || force {
                tick.files.push(FileChange {
                    path: path.clone(),
                    state: "changed",
                    added: vs_base.added as i64,
                    deleted: vs_base.deleted as i64,
                    modified: entry.is_some(),
                });
            }
            if let Some(e) = entry {
                tick.entries.push(e);
                entries += 1;
            }
            mem.remember(path, fp, new);
        }

        // nothing changed left in the session: it ends as discarded
        let still_changed = changed.keys().any(|p| dirty.contains(p))
            || tick.files.iter().any(|f| f.state == "changed");
        if target.is_some() && !still_changed && tick.session.is_none() {
            let had_files = tick.files.iter().any(|f| f.state == "discarded");
            if had_files {
                tick.session = Some(SessionChange {
                    state: Some("archived"),
                    end_reason: Some("discarded"),
                    ..SessionChange::default()
                });
            }
        }
        if target.is_none() && tick.files.iter().any(|f| f.state == "changed") {
            tick.start = Some((branch.clone(), head.clone()));
        }
        if !tick.is_empty() {
            parts.push((target, tick));
        }

        mem.started = true;
        mem.stash_top = stashes.first().cloned();
        mem.seen.retain(|p, _| dirty.contains(p));

        if parts.is_empty() {
            return Ok(RepoTick::default());
        }
        let id = repo.id.clone();
        store.run(|s| s.apply_review_ticks(&id, &parts))?;
        Ok(RepoTick {
            entries,
            wrote: true,
        })
    }
}
