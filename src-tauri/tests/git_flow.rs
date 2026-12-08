//! Stage 06 end to end, below IPC: a temp repository, a deterministic store,
//! capture → pin a hunk → switch branch and commit → reopen the store → the
//! pinned diff is still the old one, and the comparison of two runs shows
//! committed and uncommitted context. Also writes the golden the UI mocks use.

use std::path::{Path, PathBuf};
use std::process::Command;

use branchdesk_lib::commands::git::{capture_for_run, compare_runs, context, pin_git, set_repo};
use branchdesk_lib::commands::workspace::{sample_investigation_dto, workspace_dto};
use branchdesk_lib::sources::git::GitRunner;
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

const FAKE_ROOT: &str = "/Users/fixture/acme-ledger";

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
        .env("GIT_AUTHOR_DATE", "2026-12-01T10:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-01T10:00:00Z")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(dir: &Path, rel: &str, s: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, s).unwrap();
}

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("branchdesk-gitflow-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

/// Replaces machine-specific values so the golden is stable.
fn normalize(v: &mut serde_json::Value, root: &str) {
    match v {
        serde_json::Value::String(s) => {
            if s.contains(root) {
                *s = s.replace(root, FAKE_ROOT);
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| normalize(x, root)),
        serde_json::Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k == "git_version" {
                    *x = "2.x".into();
                } else if (k == "name" || k == "repo") && x.as_str() == root.rsplit('/').next() {
                    *x = "acme-ledger".into();
                } else {
                    normalize(x, root);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn pinned_hunk_survives_branch_switch_and_restart() {
    let repo = tmp("repo");
    let data = tmp("data");
    let git = GitRunner::discover().unwrap();
    sh(&repo, &["init", "-q"]);
    write(
        &repo,
        "src/cache.ts",
        "export function merge(a, b) {\n  return [...a, ...b];\n}\n",
    );
    write(&repo, "src/sync.ts", "export const retries = 1;\n");
    sh(&repo, &["add", "-A"]);
    sh(
        &repo,
        &["commit", "-q", "-m", "Merge server rows into cache"],
    );
    write(
        &repo,
        "src/cache.ts",
        "export function merge(a, b) {\n  return dedupe([...a, ...b]);\n}\n",
    );
    write(&repo, "src/sync.ts", "export const retries = 3;\n");
    sh(&repo, &["add", "src/sync.ts"]);

    let opts = OpenOptions {
        deterministic: true,
        ..OpenOptions::default()
    };
    let mut store = Store::open_with(&data.join(DB_FILE), opts).unwrap();
    let ws = workspace_dto(&mut store).unwrap();
    let inv = sample_investigation_dto(&mut store, &ws.workspace.id, SAMPLE_ID).unwrap();
    let good = inv
        .runs
        .iter()
        .find(|r| r.label.to_lowercase().contains("good"))
        .unwrap()
        .id
        .clone();
    let bad = inv
        .runs
        .iter()
        .find(|r| r.label.to_lowercase().contains("bad"))
        .unwrap()
        .id
        .clone();

    // no repository yet → typed error
    assert_eq!(
        capture_for_run(&mut store, &git, &good).unwrap_err().code,
        "no_repo"
    );
    assert_eq!(
        set_repo(
            &mut store,
            &git,
            &ws.workspace.id,
            Some(data.to_str().unwrap())
        )
        .unwrap_err()
        .code,
        "not_a_repo"
    );
    let w = set_repo(
        &mut store,
        &git,
        &ws.workspace.id,
        Some(repo.join("src").to_str().unwrap()),
    )
    .unwrap();
    assert_eq!(
        w.root_path.as_deref(),
        Some(repo.to_str().unwrap()),
        "a subfolder resolves to the top level"
    );

    let base = capture_for_run(&mut store, &git, &good).unwrap();
    assert_eq!(base.snapshot.head.branch.as_deref(), Some("main"));
    assert_eq!(
        (base.snapshot.counts.staged, base.snapshot.counts.unstaged),
        (1, 1)
    );
    let pin = pin_git(
        &mut store,
        &inv.investigation.id,
        &base.id,
        "unstaged",
        "src/cache.ts",
        Some(0),
        Some("dedupe added before the run"),
    )
    .unwrap();
    assert_eq!(pin.evidence.kind, "git_hunk");
    assert!(
        pin.evidence
            .title
            .starts_with("src/cache.ts @@ -1,3 +1,3 @@"),
        "{}",
        pin.evidence.title
    );
    let file_pin = pin_git(
        &mut store,
        &inv.investigation.id,
        &base.id,
        "staged",
        "src/sync.ts",
        None,
        None,
    )
    .unwrap();
    assert_eq!(file_pin.evidence.kind, "git_file");
    assert_eq!(
        pin_git(
            &mut store,
            &inv.investigation.id,
            &base.id,
            "staged",
            "src/cache.ts",
            None,
            None
        )
        .unwrap_err()
        .code,
        "not_found"
    );
    assert_eq!(
        pin_git(
            &mut store,
            &inv.investigation.id,
            &base.id,
            "unstaged",
            "src/cache.ts",
            Some(9),
            None
        )
        .unwrap_err()
        .code,
        "not_found"
    );

    // the user moves on: stash, new branch, commit
    sh(&repo, &["stash", "-q"]);
    sh(&repo, &["checkout", "-q", "-b", "fix/dedupe-merge"]);
    write(
        &repo,
        "src/cache.ts",
        "export const merge = (a, b) => [...new Set([...a, ...b])];\n",
    );
    sh(&repo, &["commit", "-q", "-am", "Dedupe merged rows by id"]);
    write(&repo, "src/sync.ts", "export const retries = 2;\n");
    let cand = capture_for_run(&mut store, &git, &bad).unwrap();
    assert_eq!(
        cand.snapshot.head.branch.as_deref(),
        Some("fix/dedupe-merge")
    );

    let cmp = compare_runs(&store, Some(&git), &good, &bad).unwrap();
    let committed = cmp.committed.as_ref().expect("both heads in the repo");
    assert_eq!((committed.ahead, committed.behind), (1, 0));
    assert_eq!(committed.commits[0].subject, "Dedupe merged rows by id");
    assert_eq!(
        committed
            .files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["src/cache.ts"]
    );
    let paths: Vec<_> = cmp
        .uncommitted
        .iter()
        .map(|u| {
            (
                u.path.as_str(),
                u.baseline.as_deref(),
                u.candidate.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        paths,
        [
            ("src/cache.ts", Some("unstaged"), None),
            ("src/sync.ts", Some("staged"), Some("unstaged"))
        ]
    );

    // close and reopen the store: the evidence is the diff as it was at pin time
    let ctx = context(&store, Some(&git), &inv.investigation.id).unwrap();
    drop(store);
    let store = Store::open_with(&data.join(DB_FILE), opts).unwrap();
    let ev = store.evidence(&pin.evidence.id).unwrap();
    assert_eq!(ev.snapshot["branch"], "main");
    let text = ev.snapshot["file"]["hunks"][0]["text"].as_str().unwrap();
    assert!(text.contains("+  return dedupe([...a, ...b]);"), "{text}");
    assert!(!text.contains("new Set"));
    let again = context(&store, Some(&git), &inv.investigation.id).unwrap();
    assert_eq!(again.snapshots.len(), 2);
    assert!(again.repo.as_ref().unwrap().available);

    // the repository disappears: stored context stays readable, the live part says why
    std::fs::remove_dir_all(&repo).unwrap();
    let gone = context(&store, Some(&git), &inv.investigation.id).unwrap();
    assert!(!gone.repo.as_ref().unwrap().available);
    assert_eq!(gone.snapshots.len(), 2);
    let cmp_gone = compare_runs(&store, Some(&git), &good, &bad).unwrap();
    assert!(cmp_gone.committed.is_none() && cmp_gone.committed_unavailable.is_some());
    assert_eq!(cmp_gone.uncommitted.len(), 2);

    // golden for the UI mocks
    let root = repo.to_str().unwrap().to_owned();
    let mut golden = serde_json::json!({
        "git_context": ctx,
        "git_compare": cmp,
        "pin_git_change": pin,
    });
    normalize(&mut golden, &root);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/git_context.v1.json");
    let actual = serde_json::to_string_pretty(&golden).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    } else {
        let expected =
            std::fs::read_to_string(&path).expect("missing golden; run with UPDATE_GOLDEN=1");
        assert!(
            expected == actual,
            "git_context.v1.json drifted; regenerate deliberately with UPDATE_GOLDEN=1"
        );
    }
    drop(store);
    let _ = std::fs::remove_dir_all(&data);
}
