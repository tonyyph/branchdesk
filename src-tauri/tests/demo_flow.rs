//! Stage 12: the ledger demo (examples/ledger-demo) end to end without a
//! device. `make-runs.ts` drives the shared app flow with the rn-trace
//! helper against the real demo backend and writes good.jsonl / bad.jsonl
//! (mobile + backend events) and the backend's SQLite database. Branch Desk
//! then imports both files the way a team without the helper would, compares
//! them, offers the imported request ids for a database query, and reads the
//! database row behind the duplicate.
//!
//! Needs Node ≥ 22.6 (`--experimental-strip-types`, `node:sqlite`); skipped
//! with a message when `node` is missing.

use std::path::{Path, PathBuf};
use std::process::Command;

use branchdesk_lib::commands::capture::CaptureHost;
use branchdesk_lib::commands::databases::{DbHost, add_sqlite_profile, recent_request_ids, run};
use branchdesk_lib::commands::imports::import_file;
use branchdesk_lib::commands::recorded::compare_recorded;
use branchdesk_lib::commands::workspace::workspace_dto;
use branchdesk_lib::sources::jsonl::{ParseLimits, parse_jsonl};
use branchdesk_lib::sources::sql::{Param, ParamType};
use branchdesk_lib::storage::databases::QueryDraft;
use branchdesk_lib::storage::secrets::MemorySecrets;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};
use serde_json::Value;

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/ledger-demo")
}

/// Runs the README's headless command; None when node is not installed.
fn make_runs(out: &Path) -> Option<String> {
    let o = Command::new("node")
        .args([
            "--experimental-strip-types",
            "--experimental-sqlite",
            "--no-warnings",
            "scripts/make-runs.ts",
        ])
        .arg(out)
        .current_dir(demo())
        .output();
    let o = match o {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: node is not installed");
            return None;
        }
        Err(e) => panic!("node: {e}"),
    };
    assert!(
        o.status.success(),
        "make-runs failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn ids_of(path: &Path, step: &str, op: &str) -> Vec<String> {
    let out = parse_jsonl(
        std::fs::File::open(path)
            .map(std::io::BufReader::new)
            .unwrap(),
        ParseLimits::default(),
        None,
    )
    .unwrap();
    out.events
        .iter()
        .filter(|e| e.step == step && e.operation == op && e.source.id == "mobile.app")
        .filter_map(|e| e.correlation.request_id.clone())
        .collect()
}

#[test]
fn demo_runs_import_compare_and_query() {
    let tmp = std::env::temp_dir().join(format!("branchdesk-demo-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (data, out) = (tmp.join("data"), tmp.join("out"));
    std::fs::create_dir_all(&data).unwrap();
    let Some(summary) = make_runs(&out) else {
        return;
    };
    eprintln!("{summary}");

    // the files parse cleanly with Branch Desk's own parser: contract v1, both sources
    for mode in ["good", "bad"] {
        let f = out.join(format!("{mode}.jsonl"));
        let p = parse_jsonl(
            std::io::BufReader::new(std::fs::File::open(&f).unwrap()),
            ParseLimits::default(),
            Some(mode),
        )
        .unwrap();
        assert!(p.errors.is_empty(), "{mode}: {:?}", p.errors);
        assert_eq!(p.events.len(), 16, "{mode}");
        let mobile = p
            .events
            .iter()
            .filter(|e| e.source.id == "mobile.app")
            .count();
        let backend = p
            .events
            .iter()
            .filter(|e| e.source.id == "backend.api")
            .count();
        assert_eq!((mobile, backend), (10, 6), "{mode}");
        // every request the app sent reached the backend under the same id
        for rid in ids_of(&f, "http.request", "create_payment")
            .into_iter()
            .chain(ids_of(&f, "http.request", "refresh_transactions"))
        {
            assert!(
                p.events.iter().any(|e| e.source.id == "backend.api"
                    && e.correlation.request_id.as_deref() == Some(rid.as_str())
                    && e.step == "http.received"),
                "{mode}: {rid} has no backend line"
            );
        }
    }

    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = store
        .create_investigation(&ws, "Duplicate after foreground (demo)")
        .unwrap()
        .id;
    let good = import_file(&mut store, &data, &inv, &out.join("good.jsonl")).unwrap();
    let bad = import_file(&mut store, &data, &inv, &out.join("bad.jsonl")).unwrap();
    assert_eq!((good.events, good.errors_total), (16, 0));
    assert_eq!(good.run.label, "Imported: good");
    assert_eq!(good.run.origin["kind"], "import");
    assert_eq!(
        good.sources
            .iter()
            .map(|s| (s.source_id.as_str(), s.event_count))
            .collect::<Vec<_>>(),
        [("backend.api", 6), ("mobile.app", 10)]
    );
    // Branch Desk keeps its own copy: the original can go away
    std::fs::rename(out.join("bad.jsonl"), out.join("bad.moved")).unwrap();

    let dto = compare_recorded(&mut store, &data, &good.run.id, &bad.run.id).unwrap();
    let v = serde_json::to_value(&dto).unwrap();
    let first = &v["first_difference"];
    let row = &v["rows"][first["row"].as_u64().unwrap() as usize];
    let src = |r: &Value| {
        v["sources"][r["source"].as_u64().unwrap() as usize]["label"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    eprintln!(
        "first difference: {} / {} on {}: {}",
        row["operation"],
        row["step"],
        src(row),
        first["reason"]
    );
    assert_eq!(v["verdict"], "difference");
    assert_eq!(
        (
            row["operation"].as_str(),
            row["step"].as_str(),
            src(row).as_str()
        ),
        (
            Some("refresh_transactions"),
            Some("cache.merge"),
            "mobile.app"
        )
    );
    let reason = first["reason"].as_str().unwrap();
    assert!(reason.contains("after_count: 2 → 3"), "{reason}");
    assert!(dto.warnings.is_empty(), "{:?}", dto.warnings);
    // request ids and backend response bodies differ every run; they must not show up as differences
    let changed: Vec<String> = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"] == "changed")
        .map(|r| {
            format!(
                "{}/{}/{}",
                src(r),
                r["operation"].as_str().unwrap(),
                r["step"].as_str().unwrap()
            )
        })
        .collect();
    eprintln!("changed rows: {changed:?}");
    assert!(
        changed
            .iter()
            .all(|r| r.starts_with("mobile.app/refresh_transactions/")
                || r.starts_with("backend.api/refresh_transactions/")),
        "{changed:?}"
    );

    // the imported runs' request ids are offered for a database parameter
    let caps = CaptureHost::new(&data).unwrap();
    let offered = recent_request_ids(&mut store, &caps, &inv).unwrap();
    let bad_post = ids_of(
        &data.join("imports").join(format!("{}.jsonl", bad.run.id)),
        "http.request",
        "create_payment",
    );
    assert_eq!(bad_post.len(), 1);
    assert!(offered.contains(&bad_post[0]), "{offered:?}");

    // the backend database (bad run), read only, by that request id
    let db = DbHost::new(Box::new(MemorySecrets::default()), &data);
    let p = add_sqlite_profile(&mut store, &db, &ws, &out.join("ledger.sqlite"), "local").unwrap();
    let q = store
        .save_db_query(
            &ws,
            None,
            &QueryDraft {
                name: "Transaction of a request".into(),
                sql: "SELECT t.id, t.client_ref, t.status, t.amount FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id".into(),
                params: vec![Param { name: "request_id".into(), ty: ParamType::Text }],
                row_cap: 10,
                timeout_ms: 5000,
            },
        )
        .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let rec = rt
        .block_on(run(
            &db,
            "demo",
            p.profile,
            q,
            vec![bad_post[0].clone()],
            &[],
        ))
        .unwrap();
    let rows: Vec<Vec<Option<String>>> = rec
        .result
        .rows
        .iter()
        .map(|r| r.iter().map(|c| c.value.clone()).collect())
        .collect();
    eprintln!("db rows for {}: {rows:?}", bad_post[0]);
    assert_eq!(
        rows.len(),
        1,
        "one transaction on the server: the duplicate is in the app's cache"
    );
    assert_eq!(rows[0][0].as_deref(), Some("tx_1001"));
    assert_eq!(rows[0][1].as_deref(), Some("cr_55"));

    drop(store);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn import_refuses_files_without_events_and_reports_bad_lines() {
    let tmp = std::env::temp_dir().join(format!("branchdesk-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mut store = Store::open_with(&tmp.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = store.create_investigation(&ws, "imports").unwrap().id;

    let junk = tmp.join("junk.jsonl");
    std::fs::write(&junk, "hello\nnot json, password=hunter2\n").unwrap();
    let e = import_file(&mut store, &tmp, &inv, &junk).unwrap_err();
    assert_eq!(e.code, "no_events");
    assert!(
        !e.message.contains("hunter2"),
        "line content must not leak: {}",
        e.message
    );
    assert!(store.open_investigation(&inv).unwrap().runs.is_empty());

    // one good event and one bad line: imported, with the bad line reported by number
    let ev = r#"{"schema_version":1,"run_id":"r1","source":{"id":"mobile.app","kind":"mobile"},"seq":1,"ingest_time":"2026-01-01T00:00:00Z","operation":"op","step":"s","payload":{}}"#;
    let mixed = tmp.join("mixed.jsonl");
    std::fs::write(&mixed, format!("{ev}\n{{\"token\": \"hunter2\"\n")).unwrap();
    let r = import_file(&mut store, &tmp, &inv, &mixed).unwrap();
    assert_eq!((r.events, r.errors_total), (1, 1));
    assert!(r.errors[0].starts_with("line 2:"), "{:?}", r.errors);
    assert!(!r.errors[0].contains("hunter2"));
    assert_eq!(r.run.label, "Imported: mixed (r1)");
    assert!(
        tmp.join("imports")
            .join(format!("{}.jsonl", r.run.id))
            .is_file()
    );
    let v: Value = r.run.origin.clone();
    assert_eq!(
        (v["file"].as_str(), v["parse_errors"].as_u64()),
        (Some("mixed.jsonl"), Some(1))
    );

    let missing = import_file(&mut store, &tmp, &inv, &tmp.join("nope.jsonl")).unwrap_err();
    assert_eq!(missing.code, "invalid");
    drop(store);
    let _ = std::fs::remove_dir_all(&tmp);
}
