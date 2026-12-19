use std::path::PathBuf;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::json;

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("branchdesk-store-{tag}-{}", random_hex()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn db(&self) -> PathBuf {
        self.0.join(DB_FILE)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn det() -> OpenOptions {
    OpenOptions {
        busy_timeout: Duration::from_millis(100),
        deterministic: true,
    }
}

fn sample_run(label: &str, persistence: Persistence) -> NewRun {
    NewRun {
        label: label.into(),
        role: Some("baseline".into()),
        persistence,
        origin: json!({"sample_id": "s", "run_id": label}),
        event_count: 16,
        sources: vec![RunSource {
            source_id: "mobile.android".into(),
            kind: "mobile".into(),
            event_count: 10,
        }],
    }
}

fn pin_ev(title: &str) -> NewEvidence {
    NewEvidence {
        kind: "compare_row".into(),
        title: title.into(),
        snapshot: json!({"baseline": {"payload": {"after_count": 2, "headers": {"Authorization": "Bearer live-token"}}}}),
        provenance: json!({"sample_id": "s", "baseline_run_id": "good", "candidate_run_id": "bad"}),
        live_ref: Some(json!({"run": "x", "index": 9})),
    }
}

fn setup(dir: &TempDir) -> (Store, Workspace, Investigation) {
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    let ws = s.open_default_workspace().unwrap();
    let inv = s.create_investigation(&ws.id, "Duplicate tx").unwrap();
    (s, ws, inv)
}

#[test]
fn fresh_database_is_at_latest_schema_in_wal_mode() {
    let dir = TempDir::new("fresh");
    let s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    let mode: String = s
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let fk: i64 = s
        .conn()
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk, 1);
    assert!(s.integrity_ok().unwrap());
}

#[test]
fn upgrades_a_v1_database_and_keeps_its_data() {
    let dir = TempDir::new("upgrade");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 1).unwrap(), 1);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_old', 'Old workspace', NULL, 1, 1);
             INSERT INTO investigation VALUES ('inv_old', 'ws_old', 'Before v2', NULL, 1, 1, 1);
             INSERT INTO evidence VALUES ('ev_old', 'inv_old', 'compare_row', 'cache.merge', '{\"a\":1}', '{}', NULL, 1);
             INSERT INTO note VALUES ('note_old', 'inv_old', 'ev_old', 'written by v1', 3, 1, 1);",
        )
        .unwrap();
        // v2 objects do not exist yet
        assert!(c.prepare("SELECT * FROM session").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    let ws = s.open_default_workspace().unwrap();
    assert_eq!(ws.id, "ws_old", "the existing workspace is reused");
    let view = s.open_investigation("inv_old").unwrap();
    assert_eq!(view.notes[0].body, "written by v1");
    assert_eq!(view.notes[0].revision, 3);
    assert_eq!(view.evidence[0].snapshot, json!({"a": 1}));
    s.save_session(&ws.id, &json!({"investigation_id": "inv_old"}))
        .unwrap();
    assert_eq!(
        s.session(&ws.id).unwrap(),
        Some(json!({"investigation_id": "inv_old"}))
    );
    assert!(s.integrity_ok().unwrap());
}

#[test]
fn refuses_a_newer_schema_without_touching_the_file() {
    let dir = TempDir::new("newer");
    {
        let c = Connection::open(dir.db()).unwrap();
        c.execute_batch("CREATE TABLE future (x); PRAGMA user_version = 99;")
            .unwrap();
    }
    let before = std::fs::read(dir.db()).unwrap();
    let err = Store::open_with(&dir.db(), det()).err().unwrap();
    assert_eq!(
        err,
        StoreError::SchemaTooNew {
            found: 99,
            supported: migrations::LATEST
        }
    );
    assert_eq!(err.code(), "schema_too_new");
    assert_eq!(
        std::fs::read(dir.db()).unwrap(),
        before,
        "file bytes unchanged"
    );
    assert!(
        !dir.0.join(format!("{DB_FILE}-wal")).exists(),
        "journal mode not switched"
    );
}

#[test]
fn data_survives_close_and_reopen() {
    let dir = TempDir::new("reopen");
    let (ws_id, note_id) = {
        let (mut s, ws, inv) = setup(&dir);
        let (_, note) = s
            .pin(&inv.id, pin_ev("cache.merge"), Some("first"))
            .unwrap();
        let note = note.unwrap();
        s.save_note(&note.id, "second", note.revision).unwrap();
        s.save_session(&ws.id, &json!({"view": "compare"})).unwrap();
        (ws.id, note.id)
    };
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(s.open_default_workspace().unwrap().id, ws_id);
    let n = s.note(&note_id).unwrap();
    assert_eq!((n.body.as_str(), n.revision), ("second", 2));
    assert_eq!(s.session(&ws_id).unwrap(), Some(json!({"view": "compare"})));
}

#[test]
fn pin_is_sanitized_and_written_with_its_note() {
    let dir = TempDir::new("pin");
    let (mut s, _, inv) = setup(&dir);
    let (ev, note) = s
        .pin(&inv.id, pin_ev("cache.merge"), Some("why 3?"))
        .unwrap();
    assert_eq!(
        ev.snapshot["baseline"]["payload"]["headers"]["Authorization"],
        json!("[REDACTED]")
    );
    let raw: String = s
        .conn()
        .query_row(
            "SELECT snapshot FROM evidence WHERE id = ?1",
            [&ev.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains("live-token"), "secret never reaches the file");
    let note = note.unwrap();
    assert_eq!(note.evidence_id.as_deref(), Some(ev.id.as_str()));
    assert_eq!(note.revision, 1);
}

#[test]
fn pin_survives_deleting_the_run_it_came_from() {
    let dir = TempDir::new("buffer");
    let (mut s, _, inv) = setup(&dir);
    let run = s
        .add_run(&inv.id, &sample_run("live", Persistence::Temporary))
        .unwrap();
    assert_eq!(run.persistence, "temporary");
    assert_eq!(run.sources.len(), 1);
    let mut ev = pin_ev("cache.merge");
    ev.live_ref = Some(json!({"run_id": run.id, "index": 9}));
    let (ev, _) = s.pin(&inv.id, ev, Some("pinned from live")).unwrap();

    assert_eq!(s.discard_temporary_runs().unwrap(), 1);
    assert!(matches!(s.run(&run.id), Err(StoreError::NotFound { .. })));
    let view = s.open_investigation(&inv.id).unwrap();
    assert!(view.runs.is_empty());
    assert_eq!(view.evidence.len(), 1);
    assert_eq!(
        view.evidence[0].snapshot, ev.snapshot,
        "snapshot still readable"
    );
    assert_eq!(
        view.evidence[0].live_ref,
        Some(json!({"run_id": run.id, "index": 9})),
        "dangling ref kept as a hint"
    );
    assert_eq!(view.notes[0].body, "pinned from live");
}

#[test]
fn recorded_runs_survive_discarding_temporary_ones() {
    let dir = TempDir::new("record");
    let (mut s, _, inv) = setup(&dir);
    let t = s
        .add_run(&inv.id, &sample_run("a", Persistence::Temporary))
        .unwrap();
    s.add_run(&inv.id, &sample_run("b", Persistence::Temporary))
        .unwrap();
    assert_eq!(s.record_run(&t.id).unwrap().persistence, "recorded");
    assert_eq!(s.discard_temporary_runs().unwrap(), 1);
    let runs = s.runs(&inv.id).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].label, "a");
}

#[test]
fn concurrent_note_edits_conflict_instead_of_overwriting() {
    let dir = TempDir::new("conflict");
    let (mut s, _, inv) = setup(&dir);
    let note = s.create_note(&inv.id, None, "v1").unwrap();
    let a = s.save_note(&note.id, "edit from A", note.revision).unwrap();
    assert_eq!(a.revision, 2);
    // B started from revision 1 too
    let err = s
        .save_note(&note.id, "edit from B", note.revision)
        .unwrap_err();
    match err {
        StoreError::Conflict { current } => {
            assert_eq!(current.body, "edit from A");
            assert_eq!(current.revision, 2);
        }
        other => panic!("expected conflict, got {other:?}"),
    }
    assert_eq!(s.note(&note.id).unwrap().body, "edit from A");
    // B rebases on the current revision and wins explicitly
    assert_eq!(s.save_note(&note.id, "edit from B", 2).unwrap().revision, 3);
}

#[test]
fn concurrent_edits_from_two_connections_conflict() {
    let dir = TempDir::new("two-conn");
    let (mut s1, _, inv) = setup(&dir);
    let note = s1.create_note(&inv.id, None, "v1").unwrap();
    let mut s2 = Store::open_with(&dir.db(), det()).unwrap();
    s2.save_note(&note.id, "from window 2", 1).unwrap();
    assert!(matches!(
        s1.save_note(&note.id, "from window 1", 1),
        Err(StoreError::Conflict { .. })
    ));
}

#[test]
fn locked_database_reports_busy_and_recovers() {
    let dir = TempDir::new("busy");
    let (mut s, _, inv) = setup(&dir);
    let note = s.create_note(&inv.id, None, "v1").unwrap();
    let other = Connection::open(dir.db()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let err = s.save_note(&note.id, "while locked", 1).unwrap_err();
    assert_eq!(err, StoreError::Busy);
    assert_eq!(err.code(), "db_busy");
    assert!(matches!(
        s.pin(&inv.id, pin_ev("x"), Some("y")),
        Err(StoreError::Busy)
    ));

    other.execute_batch("ROLLBACK;").unwrap();
    let saved = s.save_note(&note.id, "while locked", 1).unwrap();
    assert_eq!(
        saved.revision, 2,
        "retry after the lock is released succeeds"
    );
    assert_eq!(
        s.evidence_list(&inv.id).unwrap().len(),
        0,
        "failed pin left nothing"
    );
}

#[test]
fn injected_write_failure_rolls_back_the_whole_pin() {
    let dir = TempDir::new("inject-pin");
    let (mut s, _, inv) = setup(&dir);
    s.conn()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_note BEFORE INSERT ON main.note
             BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;",
        )
        .unwrap();
    let err = s
        .pin(&inv.id, pin_ev("cache.merge"), Some("lost?"))
        .unwrap_err();
    assert_eq!(err.code(), "invalid");
    assert!(err.to_string().contains("injected write failure"));
    assert!(
        s.evidence_list(&inv.id).unwrap().is_empty(),
        "evidence rolled back with the note"
    );
    let before = s.investigation(&inv.id).unwrap().updated_at;

    s.conn().execute_batch("DROP TRIGGER fail_note;").unwrap();
    let (ev, note) = s.pin(&inv.id, pin_ev("cache.merge"), Some("kept")).unwrap();
    assert!(note.is_some());
    assert!(s.investigation(&inv.id).unwrap().updated_at > before);
    assert_eq!(s.evidence_list(&inv.id).unwrap(), vec![ev]);
}

#[test]
fn injected_failure_on_save_keeps_the_last_saved_note() {
    let dir = TempDir::new("inject-save");
    let (mut s, _, inv) = setup(&dir);
    let note = s.create_note(&inv.id, None, "saved text").unwrap();
    s.conn()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_update BEFORE UPDATE ON main.note
             BEGIN SELECT RAISE(FAIL, 'disk full (injected)'); END;",
        )
        .unwrap();
    assert!(s.save_note(&note.id, "unsaved edit", 1).is_err());
    let n = s.note(&note.id).unwrap();
    assert_eq!((n.body.as_str(), n.revision), ("saved text", 1));
}

#[test]
fn search_is_scoped_to_the_workspace_and_escapes_wildcards() {
    let dir = TempDir::new("search");
    let (mut s, ws, inv) = setup(&dir);
    let other_inv = s.create_investigation(&ws.id, "Second").unwrap();
    s.pin(
        &inv.id,
        pin_ev("refresh_transactions cache.merge"),
        Some("Optimistic row LOCAL_7f3a is kept 100% of the time"),
    )
    .unwrap();
    s.create_note(&other_inv.id, None, "nothing about merges_here")
        .unwrap();
    // a second workspace that must not leak into results
    s.conn()
        .execute_batch(
            "INSERT INTO workspace VALUES ('ws_x', 'Other', NULL, 1, 0);
             INSERT INTO investigation VALUES ('inv_x', 'ws_x', 'Hidden', NULL, 1, 1, 1);
             INSERT INTO note VALUES ('note_x', 'inv_x', NULL, 'local_7f3a elsewhere', 1, 1, 1);",
        )
        .unwrap();

    let hits = s.search(&ws.id, "local_7F3A").unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].kind, "note");
    assert_eq!(hits[0].title, "refresh_transactions cache.merge");
    assert_eq!(hits[0].investigation_title, "Duplicate tx");
    assert!(hits[0].snippet.contains("LOCAL_7f3a"));

    assert_eq!(s.search(&ws.id, "100%").unwrap().len(), 1);
    assert_eq!(s.search(&ws.id, "1_0").unwrap().len(), 0, "_ is literal");
    assert_eq!(s.search(&ws.id, "merges_here").unwrap().len(), 1);

    let ev_hits = s.search(&ws.id, "cache.merge").unwrap();
    assert_eq!(ev_hits.iter().filter(|h| h.kind == "evidence").count(), 1);
    assert!(s.search(&ws.id, "   ").unwrap().is_empty());
}

#[test]
fn investigations_create_rename_and_order_by_last_opened() {
    let dir = TempDir::new("inv");
    let (mut s, ws, first) = setup(&dir);
    let second = s.create_investigation(&ws.id, "  Second  ").unwrap();
    assert_eq!(second.title, "Second");
    assert_eq!(s.investigations(&ws.id).unwrap()[0].id, second.id);
    s.open_investigation(&first.id).unwrap();
    assert_eq!(s.investigations(&ws.id).unwrap()[0].id, first.id);

    let renamed = s
        .rename_investigation(&first.id, "Duplicate tx after foreground")
        .unwrap();
    assert_eq!(renamed.title, "Duplicate tx after foreground");
    assert!(renamed.updated_at > first.updated_at);
    assert_eq!(
        s.rename_investigation(&first.id, "  ").unwrap_err().code(),
        "invalid"
    );
    assert_eq!(
        s.rename_investigation(&first.id, &"x".repeat(201))
            .unwrap_err()
            .code(),
        "invalid"
    );
    assert_eq!(
        s.rename_investigation("nope", "x").unwrap_err().code(),
        "not_found"
    );
}

#[test]
fn ensure_investigation_with_runs_is_idempotent() {
    let dir = TempDir::new("ensure");
    let (mut s, ws, _) = setup(&dir);
    let runs = [
        sample_run("good", Persistence::Recorded),
        sample_run("bad", Persistence::Recorded),
    ];
    let a = s
        .ensure_investigation_with_runs(&ws.id, "sample:s", "Sample", &runs)
        .unwrap();
    let b = s
        .ensure_investigation_with_runs(&ws.id, "sample:s", "Sample", &runs)
        .unwrap();
    assert_eq!(a.id, b.id);
    assert_eq!(s.runs(&a.id).unwrap().len(), 2);
    assert_eq!(s.investigations(&ws.id).unwrap().len(), 2);
}

#[test]
fn limits_are_enforced() {
    let dir = TempDir::new("limits");
    let (mut s, ws, inv) = setup(&dir);
    let big = "x".repeat(NOTE_MAX_CHARS + 1);
    assert_eq!(
        s.create_note(&inv.id, None, &big).unwrap_err().code(),
        "invalid"
    );
    let huge = json!({"blob": "y".repeat(SESSION_MAX_BYTES)});
    assert_eq!(s.save_session(&ws.id, &huge).unwrap_err().code(), "invalid");
    assert_eq!(
        s.search(&ws.id, &"q".repeat(201)).unwrap_err().code(),
        "invalid"
    );
}

#[test]
fn snippet_handles_unicode_and_context() {
    let body = format!(
        "{}Đơn hàng bị nhân đôi sau foreground{}",
        "a ".repeat(60),
        " b".repeat(80)
    );
    let s = snippet(&body, "NHÂN đôi");
    assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
    assert!(s.contains("nhân đôi"));
}

#[test]
fn upgrades_v2_to_v3_and_stores_git_snapshots_that_outlive_their_run() {
    let dir = TempDir::new("v3");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 2).unwrap(), 2);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v2', 'Local workspace', NULL, 1, 1);
             INSERT INTO session VALUES ('ws_v2', '{\"v\":1}', 1);",
        )
        .unwrap();
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    assert_eq!(s.session("ws_v2").unwrap(), Some(json!({"v": 1})));

    let ws = s.set_workspace_root("ws_v2", Some("/tmp/repo")).unwrap();
    assert_eq!(ws.root_path.as_deref(), Some("/tmp/repo"));
    let inv = s.create_investigation("ws_v2", "git").unwrap();
    let run = s
        .add_run(&inv.id, &sample_run("good", Persistence::Recorded))
        .unwrap();
    assert_eq!(s.workspace_of_run(&run.id).unwrap().id, "ws_v2");

    let first = s
        .add_git_snapshot(
            "ws_v2",
            Some(&run.id),
            "/tmp/repo",
            Some("aaa"),
            json!({"head": {"branch": "main"}, "access_token": "x"}),
        )
        .unwrap();
    assert_eq!(
        first.data["access_token"],
        json!("[REDACTED]"),
        "JSON keys are redacted on the way in"
    );
    let second = s
        .add_git_snapshot(
            "ws_v2",
            Some(&run.id),
            "/tmp/repo",
            Some("bbb"),
            json!({"head": {"branch": "feature"}}),
        )
        .unwrap();
    let latest = s.latest_git_snapshots(&inv.id).unwrap();
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].id, second.id);

    s.delete_run(&run.id).unwrap();
    let kept = s.git_snapshot(&first.id).unwrap();
    assert_eq!(
        kept.run_id, None,
        "snapshot kept, detached from the deleted run"
    );
    assert_eq!(kept.data["head"]["branch"], "main");
    assert!(s.latest_git_snapshots(&inv.id).unwrap().is_empty());
    assert_eq!(s.set_workspace_root("ws_v2", None).unwrap().root_path, None);
}

#[test]
fn upgrades_v3_to_v4_and_keeps_settings() {
    let dir = TempDir::new("v4");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 3).unwrap(), 3);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v3', 'Local workspace', '/tmp/repo', 1, 1);
             INSERT INTO git_snapshot VALUES ('gs_1', 'ws_v3', NULL, 1, '/tmp/repo', 'abc', '{}');",
        )
        .unwrap();
        assert!(c.prepare("SELECT * FROM app_setting").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    assert_eq!(
        s.git_snapshot("gs_1").unwrap().head_oid.as_deref(),
        Some("abc")
    );
    assert_eq!(s.setting("adb_path").unwrap(), None);
    s.set_setting("adb_path", Some("/opt/sdk/platform-tools/adb"))
        .unwrap();
    s.set_setting("adb_path", Some("/x/adb")).unwrap();
    drop(s);
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(s.setting("adb_path").unwrap().as_deref(), Some("/x/adb"));
    s.set_setting("adb_path", None).unwrap();
    assert_eq!(s.setting("adb_path").unwrap(), None);
    assert!(s.set_setting("k", Some(&"x".repeat(5000))).is_err());
}

#[test]
fn upgrades_v4_to_v5_and_stores_requests_sources_and_sends() {
    use crate::storage::backend::{Header, HttpRequestDraft, NewExchange};
    let dir = TempDir::new("v5");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 4).unwrap(), 4);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v4', 'Local workspace', NULL, 1, 1);
             INSERT INTO investigation VALUES ('inv_v4', 'ws_v4', 'Before v5', NULL, 1, 1, 1);
             INSERT INTO app_setting VALUES ('adb_path', '/x/adb', 1);",
        )
        .unwrap();
        assert!(c.prepare("SELECT * FROM http_request").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    assert_eq!(s.setting("adb_path").unwrap().as_deref(), Some("/x/adb"));

    // backend sources
    let f = s
        .add_backend_source("ws_v4", "file", "api log", "/tmp/api.jsonl", &[], None)
        .unwrap();
    let svc = s
        .add_backend_source(
            "ws_v4",
            "service",
            "api",
            "/usr/bin/env",
            &["node".into(), "server.js".into()],
            Some("/tmp"),
        )
        .unwrap();
    assert_eq!(svc.args, ["node", "server.js"]);
    let svc = s
        .update_backend_source(&svc.id, "api (dev)", &["node".into()], None)
        .unwrap();
    assert_eq!(
        (svc.name.as_str(), svc.path.as_str(), svc.cwd),
        ("api (dev)", "/usr/bin/env", None)
    );
    assert_eq!(s.backend_sources("ws_v4").unwrap().len(), 2);
    assert!(
        s.add_backend_source("ws_v4", "shell", "x", "/bin/sh", &[], None)
            .is_err()
    );
    assert!(
        s.add_backend_source("ws_v4", "service", "x", "/bin/sh", &["a\0b".into()], None)
            .is_err()
    );
    s.delete_backend_source(&f.id).unwrap();

    // saved request + validation
    let draft = HttpRequestDraft {
        name: "Refresh".into(),
        method: "POST".into(),
        url: "{{base_url}}/transactions/refresh".into(),
        headers: vec![Header {
            name: "Authorization".into(),
            value: "Bearer {{token}}".into(),
        }],
        body: "{}".into(),
        timeout_ms: 5000,
        request_id_header: "X-Request-Id".into(),
    };
    let r = s.save_http_request("ws_v4", None, &draft).unwrap();
    let mut d2 = draft.clone();
    d2.method = "PATCH".into();
    assert_eq!(
        s.save_http_request("ws_v4", Some(&r.id), &d2)
            .unwrap()
            .draft
            .method,
        "PATCH"
    );
    for bad in [
        HttpRequestDraft {
            method: "TRACE".into(),
            ..draft.clone()
        },
        HttpRequestDraft {
            timeout_ms: 0,
            ..draft.clone()
        },
        HttpRequestDraft {
            headers: vec![Header {
                name: "X Bad".into(),
                value: "v".into(),
            }],
            ..draft.clone()
        },
        HttpRequestDraft {
            headers: vec![Header {
                name: "X".into(),
                value: "a\r\nb".into(),
            }],
            ..draft.clone()
        },
        HttpRequestDraft {
            name: " ".into(),
            ..draft.clone()
        },
    ] {
        assert!(s.save_http_request("ws_v4", None, &bad).is_err(), "{bad:?}");
    }

    // variables: plain values stored, secrets by name only
    let mut vars = std::collections::BTreeMap::new();
    vars.insert("base_url".to_owned(), "http://127.0.0.1:8080".to_owned());
    let env = s
        .save_http_env("ws_v4", "local", &vars, &["token".into()])
        .unwrap();
    assert_eq!(env.secret_names, ["token"]);
    assert_eq!(s.http_env("ws_v4", "staging").unwrap().vars.len(), 0);
    assert!(s.save_http_env("ws_v4", "prod", &vars, &[]).is_err());
    assert!(
        s.save_http_env("ws_v4", "local", &vars, &["base_url".into()])
            .is_err()
    );
    assert!(
        s.save_http_env("ws_v4", "local", &vars, &["bad name".into()])
            .is_err()
    );

    // history: redacted again on write; survives the request's deletion
    let x = s
        .add_exchange(
            "ws_v4",
            NewExchange {
                investigation_id: Some("inv_v4".into()),
                request_id: Some(r.id.clone()),
                env: "local".into(),
                correlation_id: "bd-1".into(),
                method: "POST".into(),
                url: "http://127.0.0.1:8080/transactions/refresh".into(),
                status: Some(200),
                outcome: "response",
                sent_at: 5,
                duration_ms: 12,
                data: json!({"request": {"headers": [{"name": "x", "value": "y"}], "body": {"password": "hunter2"}}}),
            },
        )
        .unwrap();
    assert!(!x.data.to_string().contains("hunter2"));
    assert_eq!(s.exchanges_for_request(&r.id, 10).unwrap().len(), 1);
    s.delete_http_request(&r.id).unwrap();
    let kept = s.exchanges_by_correlation("inv_v4", "bd-1").unwrap();
    assert_eq!((kept.len(), kept[0].request_id.clone()), (1, None));
}

#[test]
fn upgrades_v5_to_v6_and_stores_db_profiles_and_queries() {
    use crate::sources::sql::{DbConfig, Param, ParamType};
    use crate::storage::databases::QueryDraft;
    let dir = TempDir::new("v6");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 5).unwrap(), 5);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v5', 'Local workspace', NULL, 1, 1);
             INSERT INTO http_request VALUES ('req_1', 'ws_v5', 'Refresh', 'GET', 'http://x', '[]', '', 1000, 'X-Request-Id', 1, 1);",
        )
        .unwrap();
        assert!(c.prepare("SELECT * FROM db_profile").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert!(migrations::user_version(s.conn()).unwrap() >= 6);
    assert_eq!(s.http_request("req_1").unwrap().draft.name, "Refresh");

    let pg = DbConfig::Postgres {
        host: "127.0.0.1".into(),
        port: 5432,
        database: "ledger".into(),
        user: "reader".into(),
        sslmode: "disable".into(),
    };
    let p = s
        .save_db_profile("ws_v5", None, "Ledger (local)", "local", &pg)
        .unwrap();
    assert_eq!(p.config, pg);
    let staging = DbConfig::Postgres {
        host: "db.staging.example".into(),
        port: 5432,
        database: "ledger".into(),
        user: "reader".into(),
        sslmode: "disable".into(),
    };
    assert!(
        s.save_db_profile("ws_v5", None, "Staging", "staging", &staging)
            .unwrap_err()
            .to_string()
            .contains("use TLS")
    );
    assert!(s.save_db_profile("ws_v5", None, "x", "prod", &pg).is_err());
    let lite = s
        .save_db_profile(
            "ws_v5",
            None,
            "Ledger file",
            "local",
            &DbConfig::Sqlite {
                path: "/tmp/ledger.sqlite".into(),
            },
        )
        .unwrap();
    assert_eq!(s.db_profiles("ws_v5").unwrap().len(), 2);
    s.delete_db_profile(&lite.id).unwrap();

    let d = QueryDraft {
        name: "Transaction of a request".into(),
        sql: "SELECT * FROM payment_requests WHERE request_id = :request_id".into(),
        params: vec![Param {
            name: "request_id".into(),
            ty: ParamType::Text,
        }],
        row_cap: 500,
        timeout_ms: 5000,
    };
    let q = s.save_db_query("ws_v5", None, &d).unwrap();
    assert_eq!(s.db_query(&q.id).unwrap().draft, d);
    for bad in [
        QueryDraft {
            sql: "SELECT :other".into(),
            ..d.clone()
        },
        QueryDraft {
            params: vec![],
            ..d.clone()
        },
        QueryDraft {
            row_cap: 0,
            ..d.clone()
        },
        QueryDraft {
            timeout_ms: 10,
            ..d.clone()
        },
        QueryDraft {
            params: vec![d.params[0].clone(), d.params[0].clone()],
            ..d.clone()
        },
    ] {
        assert!(s.save_db_query("ws_v5", None, &bad).is_err(), "{bad:?}");
    }
    drop(s);
    let s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(s.db_queries("ws_v5").unwrap().len(), 1);
    assert_eq!(s.db_profiles("ws_v5").unwrap()[0].name, "Ledger (local)");
}

#[test]
fn upgrades_v6_to_v7_and_keeps_playbooks_retests_and_exports() {
    use crate::domain::playbook::{
        Assertion, Milestone, PLAYBOOK_SCHEMA, PlaybookBody, Verdict, evaluate,
    };
    let dir = TempDir::new("v7");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 6).unwrap(), 6);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v6', 'Local workspace', NULL, 1, 1);
             INSERT INTO investigation VALUES ('inv_v6', 'ws_v6', 'Duplicate', NULL, 1, 1, 1);
             INSERT INTO note VALUES ('note_v6', 'inv_v6', NULL, 'first text', 1, 1, 1);",
        )
        .unwrap();
        assert!(c.prepare("SELECT * FROM playbook").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    assert_eq!(s.note("note_v6").unwrap().body, "first text");

    let body = PlaybookBody {
        schema: PLAYBOOK_SCHEMA,
        steps: vec!["Pay, background, foreground".into()],
        milestones: vec![Milestone {
            name: "merge".into(),
            operation: "refresh_transactions".into(),
            step: "cache.merge".into(),
            source_kind: None,
        }],
        queries: vec![],
        // a secret slipped into an expected value is hidden on save
        assertions: vec![
            Assertion {
                label: "count".into(),
                milestone: "merge".into(),
                path: "payload.after_count".into(),
                expected: serde_json::json!(2),
            },
            Assertion {
                label: "token".into(),
                milestone: "merge".into(),
                path: "payload.meta".into(),
                expected: serde_json::json!({"access_token": "tok_SECRET_1234"}),
            },
        ],
    };
    let pb = s
        .save_playbook(
            "ws_v6",
            None,
            Some("inv_v6"),
            "Duplicate after foreground",
            &body,
        )
        .unwrap();
    assert_eq!(pb.revision, 1);
    assert!(
        !serde_json::to_string(&pb.body)
            .unwrap()
            .contains("tok_SECRET_1234")
    );
    let mut broken = body.clone();
    broken.assertions[0].milestone = "nope".into();
    assert!(
        s.save_playbook("ws_v6", Some(&pb.id), None, "x", &broken)
            .is_err()
    );
    let pb2 = s
        .save_playbook(
            "ws_v6",
            Some(&pb.id),
            Some("inv_v6"),
            "Duplicate after foreground (v2)",
            &body,
        )
        .unwrap();
    assert_eq!(pb2.revision, 2);

    let ev = evaluate(&pb2.body, &[]);
    let rt = s
        .add_retest(&pb2, "inv_v6", "run_x", "Imported: bad", &ev)
        .unwrap();
    assert_eq!(
        (rt.verdict, rt.playbook_revision),
        (Verdict::Inconclusive, 2)
    );
    assert_eq!(s.retests("inv_v6").unwrap().len(), 1);

    // an export keeps its text when the note changes afterwards
    let ex = s
        .add_export(
            "inv_v6",
            "duplicate.md",
            "# Duplicate\n\n> first text\n",
            &serde_json::json!({"notes": true}),
            "abc",
        )
        .unwrap();
    s.save_note("note_v6", "edited after export", 1).unwrap();
    assert_eq!(
        s.export_record(&ex.id).unwrap().markdown,
        "# Duplicate\n\n> first text\n"
    );
    assert_eq!(s.exports("inv_v6").unwrap().len(), 1);

    s.delete_playbook(&pb.id).unwrap();
    assert!(
        s.retests("inv_v6").unwrap().is_empty(),
        "retests go with their playbook"
    );
    assert!(s.playbooks("ws_v6").unwrap().is_empty());
}

// ---- stage 15: backup, lost file, disk full, permissions, corruption ----------

fn v1_with_data(dir: &TempDir) {
    let mut c = Connection::open(dir.db()).unwrap();
    assert_eq!(migrations::migrate_to(&mut c, 1).unwrap(), 1);
    c.execute_batch(
        "INSERT INTO workspace VALUES ('ws_old', 'Old workspace', NULL, 1, 1);
         INSERT INTO investigation VALUES ('inv_old', 'ws_old', 'Before v2', NULL, 1, 1, 1);
         INSERT INTO evidence VALUES ('ev_old', 'inv_old', 'compare_row', 'cache.merge', '{\"a\":1}', '{}', NULL, 1);
         INSERT INTO note VALUES ('note_old', 'inv_old', 'ev_old', 'written by v1', 3, 1, 1);",
    )
    .unwrap();
}

fn backups(dir: &TempDir) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir.0.join(BACKUP_DIR))
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn every_older_schema_is_backed_up_before_migrating_and_the_backup_restores() {
    for from in 1..migrations::LATEST {
        let dir = TempDir::new("backup");
        {
            let mut c = Connection::open(dir.db()).unwrap();
            migrations::migrate_to(&mut c, from).unwrap();
            c.execute_batch(
                "INSERT INTO workspace VALUES ('ws_old', 'Old workspace', NULL, 1, 1);
                 INSERT INTO investigation VALUES ('inv_old', 'ws_old', 'Before', NULL, 1, 1, 1);
                 INSERT INTO evidence VALUES ('ev_old', 'inv_old', 'compare_row', 'cache.merge', '{\"a\":1}', '{}', NULL, 1);
                 INSERT INTO note VALUES ('note_old', 'inv_old', 'ev_old', 'pinned before', 3, 1, 1);",
            )
            .unwrap();
        }
        let s = Store::open_with(&dir.db(), det()).unwrap();
        let b = backups(&dir);
        assert_eq!(b.len(), 1, "v{from}: one backup");
        let name = b[0].file_name().unwrap().to_str().unwrap().to_owned();
        assert!(name.starts_with(&format!("store-v{from}-")), "{name}");
        // the backup is the old schema with the old data
        let c = Connection::open(&b[0]).unwrap();
        assert_eq!(migrations::user_version(&c).unwrap(), from);
        let body: String = c
            .query_row("SELECT body FROM note WHERE id='note_old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(body, "pinned before");
        drop(c);
        drop(s);
        // restore it over the migrated file, open again: migrated again, data there
        restore_backup(&b[0], &dir.db()).unwrap();
        let mut s = Store::open_with(&dir.db(), det()).unwrap();
        assert_eq!(
            migrations::user_version(s.conn()).unwrap(),
            migrations::LATEST
        );
        let view = s.open_investigation("inv_old").unwrap();
        assert_eq!(
            view.evidence[0].snapshot,
            json!({"a": 1}),
            "v{from}: pin kept"
        );
        assert_eq!(view.notes[0].body, "pinned before");
        assert!(s.integrity_ok().unwrap());
        // the replaced file was kept aside
        assert!(std::fs::read_dir(&dir.0).unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".replaced-")
        }));
    }
}

#[test]
fn a_current_store_is_not_backed_up_on_every_launch() {
    let dir = TempDir::new("nobackup");
    let (_s, _, _) = setup(&dir);
    drop(_s);
    let _ = Store::open_with(&dir.db(), det()).unwrap();
    assert!(backups(&dir).is_empty());
}

#[test]
fn keeps_only_the_newest_backups() {
    let dir = TempDir::new("prune");
    for i in 0..(BACKUPS_KEPT + 3) {
        let _ = std::fs::remove_file(dir.db());
        v1_with_data(&dir);
        let _ = Store::open_with(&dir.db(), det()).unwrap();
        std::thread::sleep(Duration::from_millis(5 + i as u64));
    }
    assert_eq!(backups(&dir).len(), BACKUPS_KEPT);
}

#[test]
fn a_deleted_or_replaced_database_stops_all_writes() {
    let dir = TempDir::new("lost");
    let (mut s, _, inv) = setup(&dir);
    let note = s.create_note(&inv.id, None, "before").unwrap();
    s.check_file().unwrap();
    // moved away (Finder, cleanup tool): the open handle would still accept writes
    let moved = dir.0.join("moved.sqlite3");
    std::fs::rename(dir.db(), &moved).unwrap();
    let err = s.check_file().unwrap_err();
    assert_eq!(err.code(), "db_lost");
    assert!(err.to_string().contains("deleted or moved"), "{err}");
    // put back: same file, fine again
    std::fs::rename(&moved, dir.db()).unwrap();
    s.check_file().unwrap();
    // replaced by another file with the same name
    std::fs::rename(dir.db(), &moved).unwrap();
    std::fs::copy(&moved, dir.db()).unwrap();
    assert_eq!(s.check_file().unwrap_err().code(), "db_lost");
    let _ = note;
}

#[test]
fn a_full_disk_fails_the_save_cleanly_and_keeps_earlier_work() {
    let dir = TempDir::new("full");
    let (mut s, _, inv) = setup(&dir);
    let note = s.create_note(&inv.id, None, "kept").unwrap();
    let pages: i64 = s
        .conn()
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    // the database may not grow any more: what a full disk looks like to SQLite
    s.conn()
        .query_row(&format!("PRAGMA max_page_count = {pages}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
    let big = "x".repeat(NOTE_MAX_CHARS);
    let err = s.create_note(&inv.id, None, &big).unwrap_err();
    assert_eq!(err, StoreError::DiskFull, "{err}");
    assert!(err.to_string().contains("nothing was saved"));
    assert_eq!(s.note(&note.id).unwrap().body, "kept");
    assert_eq!(s.notes(&inv.id).unwrap().len(), 1, "no half-written note");
    s.conn()
        .query_row("PRAGMA max_page_count = 1073741823", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
    s.create_note(&inv.id, None, &big).unwrap();
    assert!(s.integrity_ok().unwrap());
}

#[test]
fn a_store_that_can_no_longer_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("readonly");
    let (s, _, inv) = setup(&dir);
    drop(s);
    let ro = std::fs::Permissions::from_mode(0o444);
    for f in std::fs::read_dir(&dir.0).unwrap() {
        std::fs::set_permissions(f.unwrap().path(), ro.clone()).unwrap();
    }
    std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o555)).unwrap();
    let res =
        Store::open_with(&dir.db(), det()).and_then(|mut s| s.create_note(&inv.id, None, "x"));
    std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o755)).unwrap();
    for f in std::fs::read_dir(&dir.0).unwrap() {
        std::fs::set_permissions(f.unwrap().path(), std::fs::Permissions::from_mode(0o644))
            .unwrap();
    }
    let err = res.unwrap_err();
    assert_eq!(err.code(), "db_read_only", "{err}");
    // permissions back: everything is still there and writable
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    s.create_note(&inv.id, None, "after").unwrap();
}

#[test]
fn a_damaged_file_is_reported_and_not_changed() {
    let dir = TempDir::new("corrupt");
    std::fs::write(dir.db(), b"this is not a database, just some bytes .........................................................").unwrap();
    let before = std::fs::read(dir.db()).unwrap();
    let err = Store::open_with(&dir.db(), det()).err().unwrap();
    assert_eq!(err.code(), "db_corrupt", "{err}");
    assert_eq!(std::fs::read(dir.db()).unwrap(), before);

    // a real store with a damaged page
    let dir = TempDir::new("corrupt2");
    let (mut s, _, inv) = setup(&dir);
    for i in 0..200 {
        s.create_note(&inv.id, None, &format!("note {i} {}", "y".repeat(500)))
            .unwrap();
    }
    drop(s);
    let mut bytes = std::fs::read(dir.db()).unwrap();
    assert!(bytes.len() > 4096 * 8);
    for b in &mut bytes[4096 * 3..4096 * 3 + 2000] {
        *b = 0xA5;
    }
    std::fs::write(dir.db(), &bytes).unwrap();
    let err = Store::open_with(&dir.db(), det()).err().unwrap();
    assert_eq!(err.code(), "db_corrupt", "{err}");
}

// ---- v8: change review -----------------------------------------------------------

#[test]
fn upgrades_v7_to_v8_and_keeps_existing_data() {
    let dir = TempDir::new("v8");
    {
        let mut c = Connection::open(dir.db()).unwrap();
        assert_eq!(migrations::migrate_to(&mut c, 7).unwrap(), 7);
        c.execute_batch(
            "INSERT INTO workspace VALUES ('ws_v7', 'Local workspace', '/tmp/repo-v7', 1, 1);
             INSERT INTO investigation VALUES ('inv_v7', 'ws_v7', 'Duplicate', NULL, 1, 1, 1);
             INSERT INTO note VALUES ('note_v7', 'inv_v7', NULL, 'kept', 1, 1, 1);",
        )
        .unwrap();
        assert!(c.prepare("SELECT * FROM review_session").is_err());
    }
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    assert_eq!(
        migrations::user_version(s.conn()).unwrap(),
        migrations::LATEST
    );
    assert_eq!(s.note("note_v7").unwrap().body, "kept");
    // the workspace's own repository is watched without any setup
    let repos = s.review_repos("ws_v7").unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(
        (repos[0].root.as_str(), repos[0].origin.as_str()),
        ("/tmp/repo-v7", "workspace")
    );
    assert!(s.remove_review_repo(&repos[0].id).is_err());
}

#[test]
fn a_review_session_records_files_verdicts_entries_and_notes() {
    use super::review::{FileChange, NewEntry, SessionChange, Tick};
    use crate::domain::review::{ReviewDiff, ReviewHunk, Verdict};
    let dir = TempDir::new("review");
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    let ws = s.open_default_workspace().unwrap();
    let repo = s.add_review_repo(&ws.id, "/tmp/r", "r").unwrap();
    assert!(s.open_review_session(&repo.id).unwrap().is_none());
    // nothing to start: no session appears
    assert_eq!(
        s.apply_review_tick(&repo.id, &Tick::default()).unwrap(),
        None
    );

    let diff = ReviewDiff {
        added: 2,
        deleted: 1,
        hunks: vec![ReviewHunk {
            header: "@@ -1,1 +1,2 @@".into(),
            text: "-a\n+b\n+c\n".into(),
        }],
        ..ReviewDiff::default()
    };
    let first = Tick {
        start: Some((Some("main".into()), Some("abc".into()))),
        files: vec![FileChange {
            path: "src/a.ts".into(),
            state: "changed",
            added: 2,
            deleted: 1,
            modified: true,
        }],
        entries: vec![NewEntry {
            path: Some("src/a.ts".into()),
            kind: "modified",
            added: 2,
            deleted: 1,
            diff: Some(diff.clone()),
        }],
        session: None,
    };
    let sid = s.apply_review_tick(&repo.id, &first).unwrap().unwrap();
    let view = s.review_session_view(&sid).unwrap();
    assert_eq!(view.summary.session.number, 1);
    assert_eq!(view.summary.session.title, "Changes on main");
    assert_eq!(
        (view.summary.files, view.summary.added, view.summary.deleted),
        (1, 2, 1)
    );
    assert_eq!(view.entries.len(), 1);
    assert!(view.entries[0].has_diff);
    assert_eq!(
        s.review_entry_diff(&view.entries[0].id).unwrap().1,
        Some(diff)
    );

    // a verdict, then the file changes again: back to undecided
    let f = s
        .set_review_verdict(&sid, "src/a.ts", Verdict::Good)
        .unwrap();
    assert_eq!(f.verdict, Verdict::Good);
    assert_eq!(
        s.review_session_view(&sid)
            .unwrap()
            .summary
            .progress
            .percent_good,
        100
    );
    let again = Tick {
        files: vec![FileChange {
            path: "src/a.ts".into(),
            state: "changed",
            added: 3,
            deleted: 1,
            modified: true,
        }],
        entries: vec![NewEntry {
            path: Some("src/a.ts".into()),
            kind: "modified",
            added: 1,
            deleted: 0,
            diff: None,
        }],
        ..Tick::default()
    };
    assert_eq!(
        s.apply_review_tick(&repo.id, &again).unwrap().as_deref(),
        Some(sid.as_str())
    );
    let v = s.review_session_view(&sid).unwrap();
    assert_eq!(v.files[0].verdict, Verdict::Undecided);
    assert_eq!(v.files[0].modifications, 2);
    assert_eq!(v.summary.progress.percent_good, 0);
    assert!(
        s.set_review_verdict(&sid, "nope.ts", Verdict::Good)
            .is_err()
    );

    // notes on the file and on the session
    s.add_review_note(&sid, Some("src/a.ts"), "check the rounding")
        .unwrap();
    let n = s
        .add_review_note(&sid, None, "ask about the retry")
        .unwrap();
    assert!(s.add_review_note(&sid, None, "   ").is_err());
    assert_eq!(s.review_session_view(&sid).unwrap().notes.len(), 2);
    s.delete_review_note(&n.id).unwrap();
    assert_eq!(s.review_session_view(&sid).unwrap().notes.len(), 1);

    // committed: archived with the commit's subject, and the next tick starts #2
    let close = Tick {
        files: vec![FileChange {
            path: "src/a.ts".into(),
            state: "committed",
            added: 3,
            deleted: 1,
            modified: false,
        }],
        entries: vec![NewEntry {
            path: None,
            kind: "committed",
            added: 0,
            deleted: 0,
            diff: None,
        }],
        session: Some(SessionChange {
            state: Some("archived"),
            end_reason: Some("committed"),
            commit_oid: Some("def".into()),
            title: Some("Loyalty discount".into()),
            ..SessionChange::default()
        }),
        ..Tick::default()
    };
    s.apply_review_tick(&repo.id, &close).unwrap();
    let done = s.review_session(&sid).unwrap();
    assert_eq!(
        (done.state.as_str(), done.end_reason.as_deref()),
        ("archived", Some("committed"))
    );
    assert_eq!(done.title, "Loyalty discount");
    assert!(done.ended_at.is_some());
    assert!(s.open_review_session(&repo.id).unwrap().is_none());
    let sid2 = s.apply_review_tick(&repo.id, &first).unwrap().unwrap();
    assert_eq!(s.review_session(&sid2).unwrap().number, 2);
    assert_eq!(s.review_sessions(&repo.id, 10).unwrap().len(), 2);
    // notes stay with the archived session
    assert_eq!(s.review_session_view(&sid).unwrap().notes.len(), 1);
}

#[test]
fn only_the_newest_review_entries_keep_their_diff() {
    use super::review::{DIFFS_KEPT, NewEntry, Tick};
    use crate::domain::review::ReviewDiff;
    let dir = TempDir::new("review-cap");
    let mut s = Store::open_with(&dir.db(), det()).unwrap();
    let ws = s.open_default_workspace().unwrap();
    let repo = s.add_review_repo(&ws.id, "/tmp/r", "r").unwrap();
    let mut tick = Tick {
        start: Some((None, None)),
        ..Tick::default()
    };
    for _ in 0..(DIFFS_KEPT + 5) {
        tick.entries = vec![NewEntry {
            path: Some("f".into()),
            kind: "modified",
            added: 1,
            deleted: 0,
            diff: Some(ReviewDiff::default()),
        }];
        s.apply_review_tick(&repo.id, &tick).unwrap();
    }
    let sid = s.open_review_session(&repo.id).unwrap().unwrap().id;
    let with_diff: i64 = s
        .conn()
        .query_row(
            "SELECT count(*) FROM review_entry WHERE session_id = ?1 AND diff IS NOT NULL",
            [&sid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(with_diff, DIFFS_KEPT);
    let v = s.review_session_view(&sid).unwrap();
    assert_eq!(v.entries_total, DIFFS_KEPT + 5);
    assert!(v.entries[0].has_diff, "the newest keeps its diff");
}

#[test]
fn notes_hide_secrets_on_save_and_old_notes_are_scrubbed_once() {
    let dir = TempDir::new("note-secrets");
    let (mut store, _ws, inv) = setup(&dir);
    let n = store
        .create_note(
            &inv.id,
            None,
            "password: changed yesterday; retry password=hunter22.",
        )
        .unwrap();
    assert_eq!(
        n.body,
        "password: changed yesterday; retry password=[REDACTED]."
    );
    store.set_known_secrets(vec!["kc-value-77".into()]);
    let n = store
        .save_note(&n.id, "value kc-value-77 was sent", n.revision)
        .unwrap();
    assert_eq!(n.body, "value [REDACTED] was sent");

    // a note stored as typed by an older build
    store
        .conn
        .execute(
            "UPDATE note SET body = 'Authorization: Bearer OLDNOTE_SECRET_123' WHERE id = ?1",
            [&n.id],
        )
        .unwrap();
    assert_eq!(store.scrub_stored_notes().unwrap(), 1);
    let after = store.note(&n.id).unwrap();
    assert_eq!(after.body, "Authorization: Bearer [REDACTED]");
    // a new revision, so an editor open on the old text gets a conflict
    assert_eq!(after.revision, n.revision + 1);
    assert_eq!(store.scrub_stored_notes().unwrap(), 0);
}
