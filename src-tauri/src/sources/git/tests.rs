//! Tests against throw-away repositories created here with an isolated git
//! config (no global/system config, no signing). The adapter under test only
//! reads; the helpers below are the only writers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "branchdesk-git-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        // canonical (/private/var/...) so paths compare with git's output
        Self(std::fs::canonicalize(&p).unwrap())
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writer side for test setup (the adapter never runs these).
fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.quotepath=off",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-12-01T10:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-01T10:00:00Z")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(dir: &Path, rel: &str, content: impl AsRef<[u8]>) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn git() -> GitRunner {
    GitRunner::discover().expect("git installed")
}

/// A repo with one commit on main and a mix of uncommitted changes.
fn repo(tag: &str) -> Tmp {
    let t = Tmp::new(tag);
    let d = t.path();
    sh(d, &["init", "-q"]);
    write(
        d,
        "src/cache.ts",
        "export function merge(a, b) {\n  return [...a, ...b];\n}\n",
    );
    write(d, "thư mục/tệp có dấu cách.txt", "một\nhai\n");
    write(d, "logo.bin", [0u8, 1, 2, 3, 0, 255]);
    write(d, ".env", "API_URL=https://example.invalid\n");
    write(d, "config/app.json", "{\n  \"retries\": 1\n}\n");
    sh(d, &["add", "-A"]);
    sh(d, &["commit", "-q", "-m", "Initial merge"]);
    // staged: cache change; unstaged: unicode path, binary, .env, a secret
    write(
        d,
        "src/cache.ts",
        "export function merge(a, b) {\n  return dedupe([...a, ...b]);\n}\n",
    );
    sh(d, &["add", "src/cache.ts"]);
    write(d, "thư mục/tệp có dấu cách.txt", "một\nhai\nba\n");
    write(d, "logo.bin", [0u8, 9, 9, 9, 0, 255, 7]);
    write(
        d,
        ".env",
        "API_URL=https://example.invalid\nAPI_TOKEN=live-123\n",
    );
    write(
        d,
        "config/app.json",
        "{\n  \"retries\": 2,\n  \"password\": \"hunter2\"\n}\n",
    );
    write(d, "notes/new file.md", "untracked\n");
    t
}

/// Every file under `dir` (including .git) → content hash, to prove nothing changed.
fn digest(dir: &Path) -> BTreeMap<String, u64> {
    use std::hash::{Hash, Hasher};
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                std::fs::read(&p).unwrap().hash(&mut h);
                std::fs::metadata(&p)
                    .unwrap()
                    .modified()
                    .unwrap()
                    .hash(&mut h);
                out.insert(
                    p.strip_prefix(dir).unwrap().display().to_string(),
                    h.finish(),
                );
            }
        }
    }
    out
}

fn file<'a>(d: &'a DiffSnapshot, path: &str) -> &'a FileDiff {
    d.files.iter().find(|f| f.path == path).unwrap_or_else(|| {
        panic!(
            "{path} not in {:?}",
            d.files.iter().map(|f| &f.path).collect::<Vec<_>>()
        )
    })
}

#[test]
fn captures_branch_head_status_and_both_diffs() {
    let t = repo("capture");
    let s = capture(&git(), t.path()).unwrap();
    assert_eq!(s.repo.root, t.path().display().to_string());
    assert!(!s.repo.worktree);
    assert_eq!(s.head.branch.as_deref(), Some("main"));
    assert!(!s.head.detached && !s.head.unborn);
    assert_eq!(s.head.subject.as_deref(), Some("Initial merge"));
    assert_eq!(s.head.oid.as_ref().map(String::len), Some(40));
    assert_eq!(s.head.short.as_ref().map(|x| x.len() >= 7), Some(true));
    assert_eq!(
        s.counts,
        StatusCounts {
            staged: 1,
            unstaged: 4,
            untracked: 1,
            conflicted: 0
        }
    );
    assert!(
        s.warnings.iter().any(|w| w.contains("untracked")),
        "{:?}",
        s.warnings
    );

    let staged = file(&s.staged, "src/cache.ts");
    assert_eq!((staged.added, staged.deleted), (Some(1), Some(1)));
    assert_eq!(staged.hunks.len(), 1);
    assert!(
        staged.hunks[0]
            .text
            .contains("+  return dedupe([...a, ...b]);")
    );
    assert_eq!(s.staged.files.len(), 1);

    let uni = file(&s.unstaged, "thư mục/tệp có dấu cách.txt");
    assert!(uni.hunks[0].text.contains("+ba"));
    assert!(file(&s.unstaged, "logo.bin").binary);
    assert!(file(&s.unstaged, "logo.bin").hunks.is_empty());

    let env = file(&s.unstaged, ".env");
    assert!(env.withheld.is_some() && env.hunks.is_empty());
    let cfg = file(&s.unstaged, "config/app.json");
    assert_eq!(cfg.redacted_lines, 1);
    let all = serde_json::to_string(&s).unwrap();
    assert!(
        !all.contains("hunter2") && !all.contains("live-123"),
        "secrets must not be in the snapshot"
    );
    // untracked folders are listed collapsed, as `git status` does
    assert!(
        s.status
            .iter()
            .any(|e| e.path == "notes/" && e.kind == "untracked"),
        "{:?}",
        s.status
    );
}

#[test]
fn capture_is_read_only_even_when_the_index_is_stale() {
    let t = repo("readonly");
    // make the index stat info stale, which normally makes `git status` rewrite it
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(
        t.path(),
        "src/cache.ts",
        "export function merge(a, b) {\n  return dedupe([...a, ...b]);\n}\n",
    );
    let before = digest(t.path());
    let g = git();
    let s = capture(&g, t.path()).unwrap();
    let oid = s.head.oid.clone().unwrap();
    committed_context(&g, t.path(), &oid, &oid).unwrap();
    assert_eq!(
        digest(t.path()),
        before,
        "capture changed files in the repository"
    );
}

#[test]
fn unborn_branch_detached_head_and_worktree() {
    let g = git();
    let t = Tmp::new("unborn");
    sh(t.path(), &["init", "-q"]);
    write(t.path(), "a.txt", "first\n");
    sh(t.path(), &["add", "a.txt"]);
    let s = capture(&g, t.path()).unwrap();
    assert!(s.head.unborn && s.head.oid.is_none() && s.head.short.is_none());
    assert_eq!(s.head.branch.as_deref(), Some("main"));
    let a = file(&s.staged, "a.txt");
    assert_eq!(a.change, "added");
    assert!(a.hunks[0].text.contains("+first"));

    let t = repo("detached");
    sh(t.path(), &["stash", "-u", "-q"]);
    sh(t.path(), &["checkout", "-q", "--detach"]);
    let s = capture(&g, t.path()).unwrap();
    assert!(s.head.detached && s.head.branch.is_none() && s.head.oid.is_some());

    let t = repo("worktree");
    let wt = t.path().with_file_name(format!(
        "{}-wt",
        t.path().file_name().unwrap().to_string_lossy()
    ));
    sh(
        t.path(),
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );
    let s = capture(&g, &wt).unwrap();
    assert!(s.repo.worktree);
    assert_eq!(s.head.branch.as_deref(), Some("side"));
    assert!(!capture(&g, t.path()).unwrap().repo.worktree);
    // a subfolder resolves to the top level
    assert_eq!(
        repo_info(&g, &t.path().join("src")).unwrap().root,
        t.path().display().to_string()
    );
    let _ = std::fs::remove_dir_all(&wt);
}

#[test]
fn busy_repository_is_reported_and_left_alone() {
    let t = repo("busy");
    let lock = t.path().join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let s = capture(&git(), t.path()).unwrap();
    assert!(s.busy.index_lock);
    assert!(s.warnings.iter().any(|w| w.contains("index.lock")));
    assert!(lock.exists(), "the other process's lock is not touched");

    std::fs::remove_file(&lock).unwrap();
    std::fs::write(
        t.path().join(".git/MERGE_HEAD"),
        "0000000000000000000000000000000000000000\n",
    )
    .unwrap();
    let s = capture(&git(), t.path()).unwrap();
    assert_eq!(s.busy.operation.as_deref(), Some("merge"));
}

#[test]
fn old_snapshot_survives_a_branch_switch_and_commits_are_compared() {
    let g = git();
    let t = repo("switch");
    let before = capture(&g, t.path()).unwrap();
    let base_oid = before.head.oid.clone().unwrap();
    let frozen = serde_json::to_value(&before).unwrap();

    sh(t.path(), &["stash", "-u", "-q"]);
    sh(t.path(), &["checkout", "-q", "-b", "feature/dedupe"]);
    write(
        t.path(),
        "src/cache.ts",
        "export const merge = (a, b) => [...new Set([...a, ...b])];\n",
    );
    sh(t.path(), &["commit", "-q", "-am", "Dedupe merged rows"]);
    write(t.path(), "src/list.ts", "export const rows = 3;\n");
    sh(t.path(), &["add", "src/list.ts"]);
    sh(t.path(), &["commit", "-q", "-m", "Count rows"]);
    write(t.path(), "src/list.ts", "export const rows = 4;\n");
    let after = capture(&g, t.path()).unwrap();

    assert_eq!(after.head.branch.as_deref(), Some("feature/dedupe"));
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        frozen,
        "a captured snapshot is a value, not a view"
    );
    assert!(
        file(&before.staged, "src/cache.ts").hunks[0]
            .text
            .contains("dedupe([...a, ...b])")
    );

    let ctx =
        committed_context(&g, t.path(), &base_oid, after.head.oid.as_deref().unwrap()).unwrap();
    assert!(!ctx.same_head);
    assert_eq!((ctx.ahead, ctx.behind), (2, 0));
    assert_eq!(
        ctx.commits
            .iter()
            .map(|c| c.subject.as_str())
            .collect::<Vec<_>>(),
        ["Count rows", "Dedupe merged rows"]
    );
    let mut paths: Vec<_> = ctx.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["src/cache.ts", "src/list.ts"]);

    let u = uncommitted_diff(&before, &after);
    let list = u.iter().find(|p| p.path == "src/list.ts").unwrap();
    assert_eq!(
        (list.baseline.as_deref(), list.candidate.as_deref()),
        (None, Some("unstaged"))
    );
    let cache = u.iter().find(|p| p.path == "src/cache.ts").unwrap();
    assert_eq!(
        (cache.baseline.as_deref(), cache.candidate.as_deref()),
        (Some("staged"), None)
    );
    assert!(u.iter().all(|p| !p.same_change));
    assert!(
        uncommitted_diff(&before, &before)
            .iter()
            .all(|p| p.same_change)
    );

    // commits that are not in this repository give an error, not a panic
    let missing = "1".repeat(40);
    assert!(committed_context(&g, t.path(), &missing, &base_oid).is_err());
    assert!(
        committed_context(&g, t.path(), "--output=x", &base_oid).is_err(),
        "only object ids reach argv"
    );
}

#[test]
fn limits_truncate_visibly() {
    let g = git();
    let t = Tmp::new("limits");
    let d = t.path();
    sh(d, &["init", "-q"]);
    for i in 0..(MAX_FILES + 5) {
        write(d, &format!("many/f{i:03}.txt"), "a\n");
    }
    let big: String = (0..30_000).map(|i| format!("line {i}\n")).collect(); // ~300 KB
    write(d, "big.txt", &big);
    sh(d, &["add", "-A"]);
    sh(d, &["commit", "-q", "-m", "base"]);
    for i in 0..(MAX_FILES + 5) {
        write(d, &format!("many/f{i:03}.txt"), "b\n");
    }
    write(d, "big.txt", big.replace("line", "LINE"));
    let s = capture(&g, d).unwrap();
    assert_eq!(s.unstaged.files.len(), MAX_FILES);
    assert_eq!(s.unstaged.files_omitted, 6);
    let b = file(&s.unstaged, "big.txt");
    assert!(b.truncated, "big file is cut at {FILE_PATCH_LIMIT} bytes");
    assert!(b.hunks.iter().map(|h| h.text.len()).sum::<usize>() <= FILE_PATCH_LIMIT);
    assert!(
        s.warnings.iter().any(|w| w.contains("not listed")),
        "{:?}",
        s.warnings
    );

    // a patch over PATCH_LIMIT is cut and says so
    let huge: String = (0..120_000).map(|i| format!("row {i}\n")).collect(); // ~1.2 MB
    write(d, "huge.txt", &huge);
    sh(d, &["add", "huge.txt"]);
    let s = capture(&g, d).unwrap();
    assert!(s.staged.patch_truncated);
    assert!(file(&s.staged, "huge.txt").truncated);
}

#[test]
fn errors_are_typed() {
    let g = git();
    let t = Tmp::new("plain");
    assert_eq!(capture(&g, t.path()).unwrap_err().code(), "not_a_repo");
    assert_eq!(
        capture(&g, &t.path().join("missing")).unwrap_err().code(),
        "not_a_repo"
    );
    assert_eq!(
        g.run(t.path(), &["commit", "-m", "x"], 10)
            .unwrap_err()
            .code(),
        "git_refused"
    );
    assert_eq!(
        g.run(t.path(), &["checkout", "main"], 10)
            .unwrap_err()
            .code(),
        "git_refused"
    );
    assert_eq!(
        GitRunner::with_git(t.path().join("no-git"))
            .version()
            .unwrap_err()
            .code(),
        "git_not_found"
    );

    // a git that hangs (e.g. a repository on a stalled network disk)
    let slow = t.path().join("slow-git");
    std::fs::write(&slow, "#!/bin/sh\nsleep 5\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut r = GitRunner::with_git(&slow);
    r.timeout = std::time::Duration::from_millis(200);
    let started = std::time::Instant::now();
    assert_eq!(
        r.run(t.path(), &["status"], 10).unwrap_err().code(),
        "git_timeout"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "killed at the timeout"
    );
}

#[test]
fn parses_porcelain_v2_records() {
    let raw = b"# branch.oid 1234567890abcdef1234567890abcdef12345678\0# branch.head feature/x\0# branch.upstream origin/feature/x\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/a file.ts\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new name.ts\0old name.ts\0\
u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.txt\0\
? th\xc6\xb0 m\xe1\xbb\xa5c/x.txt\0! ignored.log\0";
    let p = parse_status(raw);
    assert_eq!(p.branch.as_deref(), Some("feature/x"));
    assert_eq!(
        p.upstream,
        Some(Upstream {
            name: "origin/feature/x".into(),
            ahead: 2,
            behind: 1
        })
    );
    let paths: Vec<_> = p
        .entries
        .iter()
        .map(|e| (e.kind.as_str(), e.path.as_str(), e.old_path.as_deref()))
        .collect();
    assert_eq!(
        paths,
        [
            ("changed", "src/a file.ts", None),
            ("renamed", "new name.ts", Some("old name.ts")),
            ("unmerged", "conflict.txt", None),
            ("untracked", "thư mục/x.txt", None),
        ]
    );
    assert_eq!(
        count(&p.entries),
        StatusCounts {
            staged: 1,
            unstaged: 1,
            untracked: 1,
            conflicted: 1
        }
    );

    let p = parse_status(b"# branch.oid (initial)\0# branch.head (detached)\0");
    assert_eq!((p.oid, p.branch), (None, None));

    let n = parse_numstat(b"3\t1\tsrc/a.ts\0-\t-\tlogo.bin\x000\t0\t\0old.ts\0new.ts\0");
    assert_eq!(
        n[0],
        NumstatEntry {
            path: "src/a.ts".into(),
            old_path: None,
            added: Some(3),
            deleted: Some(1)
        }
    );
    assert_eq!((n[1].added, n[1].deleted), (None, None));
    assert_eq!(
        (n[2].path.as_str(), n[2].old_path.as_deref()),
        ("new.ts", Some("old.ts"))
    );
}
