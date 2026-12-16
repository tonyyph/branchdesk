//! Recorder tests on throw-away repositories with an isolated git config.
//! The helpers below are the only writers; the recorder only reads.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::*;
use crate::storage::{OpenOptions, Store};

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "branchdesk-review-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(std::fs::canonicalize(&p).unwrap())
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sh(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(dir: &Path, rel: &str, content: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, content).unwrap();
    // mtime resolution: make every write visible to the fingerprint
    let t = std::time::SystemTime::now() + Duration::from_millis(rand_ms());
    let f = std::fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(t).unwrap();
}

fn rand_ms() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed) * 7
}

struct Env {
    _repo: Tmp,
    _db: Tmp,
    root: PathBuf,
    store: RefCell<Store>,
    repo: ReviewRepo,
    rec: Recorder,
    git: GitRunner,
}

impl Env {
    fn new(tag: &str) -> Self {
        let repo_dir = Tmp::new(tag);
        let root = repo_dir.0.clone();
        sh(&root, &["init", "-q"]);
        write(
            &root,
            "src/price.ts",
            "export const a = 1;\nexport const b = 2;\n",
        );
        write(&root, "README.md", "# demo\n");
        sh(&root, &["add", "-A"]);
        sh(&root, &["commit", "-q", "-m", "Initial"]);
        let db = Tmp::new(&format!("{tag}-db"));
        let mut store = Store::open_with(
            &db.0.join("store.sqlite3"),
            OpenOptions {
                busy_timeout: Duration::from_millis(100),
                deterministic: false,
            },
        )
        .unwrap();
        let ws = store.open_default_workspace().unwrap();
        let repo = store
            .add_review_repo(&ws.id, root.to_str().unwrap(), "demo")
            .unwrap();
        Self {
            _repo: repo_dir,
            _db: db,
            root,
            store: RefCell::new(store),
            repo,
            rec: Recorder::new(),
            git: GitRunner::discover().expect("git installed"),
        }
    }
    fn tick(&mut self) -> RepoTick {
        self.rec
            .tick_repo(&self.git, &self.store, &self.repo)
            .unwrap()
    }
    fn active(&self) -> Option<crate::storage::review::SessionView> {
        let s = self.store.borrow();
        s.open_review_session(&self.repo.id)
            .unwrap()
            .map(|x| s.review_session_view(&x.id).unwrap())
    }
    fn sessions(&self) -> Vec<crate::storage::review::SessionSummary> {
        self.store
            .borrow()
            .review_sessions(&self.repo.id, 50)
            .unwrap()
    }
    fn git(&self, args: &[&str]) {
        sh(&self.root, args);
    }
}

#[test]
fn a_clean_repository_starts_no_review() {
    let mut e = Env::new("clean");
    assert_eq!(e.tick(), RepoTick::default());
    assert!(e.sessions().is_empty());
}

#[test]
fn each_save_becomes_a_timeline_entry_with_its_own_diff() {
    let mut e = Env::new("entries");
    write(
        &e.root,
        "src/price.ts",
        "export const a = 1;\nexport const b = 3;\n",
    );
    assert_eq!(e.tick().entries, 1);
    let v = e.active().unwrap();
    assert_eq!(v.summary.session.number, 1);
    assert_eq!(v.summary.session.branch.as_deref(), Some("main"));
    assert_eq!(
        (v.summary.files, v.summary.added, v.summary.deleted),
        (1, 1, 1)
    );

    // nothing new: no entry
    assert_eq!(e.tick().entries, 0);

    write(
        &e.root,
        "src/price.ts",
        "export const a = 1;\nexport const b = 3;\nexport const c = 4;\n",
    );
    write(&e.root, "src/new.ts", "hello\n");
    assert_eq!(e.tick().entries, 2);
    let v = e.active().unwrap();
    assert_eq!(v.entries.len(), 3);
    // the newest entry for price.ts holds only the line added since the last save
    let latest = v
        .entries
        .iter()
        .find(|x| x.path.as_deref() == Some("src/price.ts"))
        .unwrap();
    assert_eq!((latest.added, latest.deleted), (1, 0));
    let (_, diff) = e.store.borrow().review_entry_diff(&latest.id).unwrap();
    assert_eq!(diff.unwrap().hunks[0].text.matches('+').count(), 1);
    // the file's counts are against the commit
    let f = v.files.iter().find(|f| f.path == "src/price.ts").unwrap();
    assert_eq!((f.added, f.deleted, f.modifications), (2, 1, 2));
    let n = v
        .entries
        .iter()
        .find(|x| x.path.as_deref() == Some("src/new.ts"))
        .unwrap();
    assert_eq!(n.kind, "added");
}

#[test]
fn a_verdict_goes_back_to_undecided_when_the_file_changes_again() {
    let mut e = Env::new("verdict");
    write(&e.root, "src/price.ts", "x\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.store
        .borrow_mut()
        .set_review_verdict(&sid, "src/price.ts", rv::Verdict::Good)
        .unwrap();
    assert_eq!(e.tick().entries, 0);
    assert_eq!(e.active().unwrap().files[0].verdict, rv::Verdict::Good);
    write(&e.root, "src/price.ts", "y\n");
    e.tick();
    assert_eq!(e.active().unwrap().files[0].verdict, rv::Verdict::Undecided);
}

#[test]
fn discarding_a_file_keeps_it_in_the_timeline_and_ends_an_empty_review() {
    let mut e = Env::new("discard");
    write(&e.root, "src/price.ts", "changed\n");
    write(&e.root, "README.md", "# demo\nmore\n");
    e.tick();
    e.git(&["checkout", "--", "src/price.ts"]);
    e.tick();
    let v = e.active().unwrap();
    assert_eq!(v.summary.files, 1);
    assert!(
        v.entries
            .iter()
            .any(|x| x.kind == "discarded" && x.path.as_deref() == Some("src/price.ts"))
    );
    assert_eq!(
        v.files
            .iter()
            .find(|f| f.path == "src/price.ts")
            .unwrap()
            .state,
        "discarded"
    );

    e.git(&["checkout", "--", "README.md"]);
    e.tick();
    assert!(e.active().is_none());
    let s = &e.sessions()[0].session;
    assert_eq!(
        (s.state.as_str(), s.end_reason.as_deref()),
        ("archived", Some("discarded"))
    );
}

#[test]
fn a_full_commit_archives_the_review_with_the_subject_and_the_next_starts() {
    let mut e = Env::new("commit");
    write(&e.root, "src/price.ts", "v2\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.store
        .borrow_mut()
        .add_review_note(&sid, None, "looks fine")
        .unwrap();
    e.git(&["commit", "-qam", "Loyalty discount"]);
    e.tick();
    assert!(e.active().is_none());
    let done = e.store.borrow().review_session_view(&sid).unwrap();
    assert_eq!(
        done.summary.session.end_reason.as_deref(),
        Some("committed")
    );
    assert_eq!(done.summary.session.title, "Loyalty discount");
    assert_eq!(done.notes.len(), 1, "notes stay after the commit");
    assert_eq!(done.files[0].state, "committed");

    write(&e.root, "README.md", "next\n");
    e.tick();
    assert_eq!(e.active().unwrap().summary.session.number, 2);
}

#[test]
fn a_partial_commit_keeps_the_review_going_with_the_rest() {
    let mut e = Env::new("partial");
    write(&e.root, "src/price.ts", "v2\n");
    write(&e.root, "README.md", "# demo v2\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.git(&["commit", "-q", "-m", "Only price", "--", "src/price.ts"]);
    e.tick();
    let v = e.active().unwrap();
    assert_eq!(v.summary.session.id, sid);
    assert_eq!(v.summary.files, 1);
    assert_eq!(
        v.files
            .iter()
            .find(|f| f.path == "src/price.ts")
            .unwrap()
            .state,
        "committed"
    );
    assert!(v.entries.iter().any(|x| x.kind == "committed"));
}

#[test]
fn stash_parks_the_review_and_pop_resumes_it() {
    let mut e = Env::new("stash");
    e.tick(); // first look records the (empty) stash list
    write(&e.root, "src/price.ts", "wip\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.git(&["stash", "-q"]);
    e.tick();
    assert!(e.active().is_none());
    assert_eq!(
        e.store.borrow().review_session(&sid).unwrap().state,
        "parked"
    );

    e.git(&["stash", "pop", "-q"]);
    e.tick();
    let v = e.active().unwrap();
    assert_eq!(v.summary.session.id, sid);
    assert!(v.entries.iter().any(|x| x.kind == "resumed"));
}

#[test]
fn dropping_the_stash_archives_the_parked_review() {
    let mut e = Env::new("drop");
    e.tick();
    write(&e.root, "src/price.ts", "wip\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.git(&["stash", "-q"]);
    e.tick();
    e.git(&["stash", "drop", "-q"]);
    e.tick();
    let s = e.store.borrow().review_session(&sid).unwrap();
    assert_eq!(
        (s.state.as_str(), s.end_reason.as_deref()),
        ("archived", Some("stash_dropped"))
    );
}

#[test]
fn switching_branch_with_the_work_keeps_the_review() {
    let mut e = Env::new("switch");
    write(&e.root, "src/price.ts", "wip\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    e.git(&["checkout", "-q", "-b", "feature"]);
    e.tick();
    let v = e.active().unwrap();
    assert_eq!(v.summary.session.id, sid);
    // same commit: nothing to say yet; the branch is updated on the next move
    e.git(&["commit", "-q", "--allow-empty", "-m", "elsewhere"]);
    e.tick();
    assert_eq!(e.active().unwrap().summary.session.id, sid);
}

#[test]
fn switching_to_another_commit_without_the_work_archives_the_review() {
    let mut e = Env::new("switch-away");
    e.git(&["checkout", "-q", "-b", "other"]);
    write(&e.root, "other.txt", "o\n");
    e.git(&["add", "-A"]);
    e.git(&["commit", "-q", "-m", "other"]);
    e.git(&["checkout", "-q", "main"]);
    write(&e.root, "README.md", "# main moved\n");
    e.git(&["commit", "-qam", "main moved"]);
    write(&e.root, "src/price.ts", "wip\n");
    e.tick();
    let sid = e.active().unwrap().summary.session.id;
    // the work is thrown away by the switch (main's commit is not in other)
    e.git(&["checkout", "-q", "-f", "other"]);
    e.tick();
    let s = e.store.borrow().review_session(&sid).unwrap();
    assert_eq!(
        (s.state.as_str(), s.end_reason.as_deref()),
        ("archived", Some("switched"))
    );
}

#[test]
fn work_done_while_closed_is_picked_up_as_one_offline_entry() {
    let mut e = Env::new("offline");
    write(&e.root, "src/price.ts", "one\n");
    e.tick();
    // a new recorder = the app restarted; memory is empty
    e.rec = Recorder::new();
    write(&e.root, "src/price.ts", "one\ntwo\n");
    e.tick();
    let v = e.active().unwrap();
    assert!(v.entries.iter().any(|x| x.kind == "offline"));
    let off = v.entries.iter().find(|x| x.kind == "offline").unwrap();
    assert!(!off.has_diff, "no lines for what happened while closed");
    // unchanged after a restart: nothing recorded
    e.rec = Recorder::new();
    assert_eq!(e.tick().entries, 0);
}

#[test]
fn secrets_never_reach_the_store() {
    let mut e = Env::new("secret");
    write(
        &e.root,
        "src/price.ts",
        "const api_key = \"sk-live-abcdef\";\n",
    );
    write(&e.root, ".env", "TOKEN=abc123\n");
    e.tick();
    let s = e.store.borrow();
    let all: Vec<String> = s
        .conn()
        .prepare("SELECT coalesce(diff, '') FROM review_entry")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let joined = all.join("\n");
    assert!(!joined.contains("sk-live-abcdef"));
    assert!(!joined.contains("abc123"));
}
