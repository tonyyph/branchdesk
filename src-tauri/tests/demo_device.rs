//! The ledger demo end to end on a real iOS Simulator, through Branch Desk's
//! own capture, comparison, correlation and database code. Not part of
//! `pnpm test`: it needs Xcode, a booted simulator with Expo Go, and the
//! demo app served by Metro (see examples/ledger-demo/README.md). Run:
//!
//! BRANCHDESK_DEMO_GATE=1 BRANCHDESK_GATE_UDID=<udid> BRANCHDESK_DEMO_METRO=exp://127.0.0.1:8082 \
//!   cargo test --manifest-path src-tauri/Cargo.toml --test demo_device -- --ignored --nocapture
//!
//! For each run (good, bad) it starts the demo backend, records the app's
//! log (process "Expo Go") and the backend log, opens the deep link that
//! runs the scenario, then: compares the two mobile recordings (first
//! difference must be cache.merge), finds the mobile request id in the
//! backend log, and queries the backend's database with it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use branchdesk_lib::capture::{ItemKind, LiveItem};
use branchdesk_lib::commands::backend::{LineRef, correlate, resolve_source};
use branchdesk_lib::commands::capture::{
    CaptureHost, SourceRequest, finalize, resolve_request, start,
};
use branchdesk_lib::commands::databases::{DbHost, add_sqlite_profile, run};
use branchdesk_lib::commands::recorded::compare_recorded;
use branchdesk_lib::commands::workspace::workspace_dto;
use branchdesk_lib::sources::sql::{Param, ParamType};
use branchdesk_lib::storage::databases::QueryDraft;
use branchdesk_lib::storage::secrets::MemorySecrets;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

fn log(m: &str) {
    eprintln!("[demo gate] {m}");
}

fn wait<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

struct Backend(Child);
impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn backend(demo: &Path, out: &Path, mode: &str) -> Backend {
    let child = Command::new("node")
        .args([
            "--experimental-strip-types",
            "--experimental-sqlite",
            "--no-warnings",
            "backend/server.ts",
            "--port",
            "8787",
            "--run",
            mode,
            "--reset",
        ])
        .arg("--db")
        .arg(out.join(format!("{mode}.sqlite")))
        .arg("--log")
        .arg(out.join(format!("{mode}.backend.jsonl")))
        .current_dir(demo)
        .spawn()
        .unwrap();
    wait("backend up", 20, || {
        std::net::TcpStream::connect("127.0.0.1:8787").ok()
    });
    Backend(child)
}

#[test]
#[ignore = "needs Xcode, a booted simulator with Expo Go and Metro serving the demo app"]
fn ledger_demo_on_a_real_simulator() {
    if std::env::var("BRANCHDESK_DEMO_GATE").ok().as_deref() != Some("1") {
        return;
    }
    let udid = std::env::var("BRANCHDESK_GATE_UDID").expect("BRANCHDESK_GATE_UDID");
    let metro =
        std::env::var("BRANCHDESK_DEMO_METRO").unwrap_or_else(|_| "exp://127.0.0.1:8082".into());
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/ledger-demo");
    let tmp = std::env::temp_dir().join(format!("branchdesk-demo-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (data, out) = (tmp.join("data"), tmp.join("out"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = store
        .create_investigation(&ws, "Ledger demo on the simulator")
        .unwrap()
        .id;
    let host = CaptureHost::new(&data).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let mut mobile_runs = Vec::new();
    let mut bad_request = None;
    for mode in ["good", "bad"] {
        let _srv = backend(&demo, &out, mode);
        let src = store
            .add_backend_source(
                &ws,
                "file",
                &format!("{mode} backend log"),
                &out.join(format!("{mode}.backend.jsonl"))
                    .display()
                    .to_string(),
                &[],
                None,
            )
            .unwrap();
        let tail = resolve_source(&mut store, &src.id, true).unwrap();
        let back = start(&mut store, &host, &inv, tail, true).unwrap();
        let req: SourceRequest = serde_json::from_value(serde_json::json!({"kind": "ios", "udid": udid, "process": "Expo Go", "subsystem": null})).unwrap();
        let spec = rt.block_on(resolve_request(&req, None, false)).unwrap();
        let app = start(&mut store, &host, &inv, spec, true).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let url = format!("{metro}/--/run?mode={mode}");
        let st = Command::new("/usr/bin/xcrun")
            .args(["simctl", "openurl", &udid, &url])
            .status()
            .unwrap();
        assert!(st.success(), "openurl {url}");
        let items = wait("render.list from the app", 90, || {
            let v: Vec<LiveItem> = host.supervisor.poll(&app.id, 0, 5000).unwrap().items;
            v.iter()
                .any(|i| {
                    i.step.as_deref() == Some("render.list")
                        && i.text.contains(&format!("\"run_id\":\"{mode}\""))
                })
                .then_some(v)
        });
        let events: Vec<&LiveItem> = items
            .iter()
            .filter(|i| i.kind == ItemKind::Line && i.operation.is_some())
            .collect();
        log(&format!(
            "{mode}: {} app events from Expo Go on the simulator",
            events.len()
        ));
        let post = events
            .iter()
            .find(|i| {
                i.step.as_deref() == Some("http.request")
                    && i.operation.as_deref() == Some("create_payment")
                    && i.text.contains(&format!("\"run_id\":\"{mode}\""))
            })
            .expect("POST request event");
        let rid = post.request_id.clone().unwrap();
        // the backend logged the same request id
        let k = wait("backend line for the request", 20, || {
            let k = correlate(
                &mut store,
                &host,
                &inv,
                &rid,
                Some(&LineRef {
                    capture_id: app.id.clone(),
                    seq: post.seq,
                }),
            )
            .ok()?;
            k.matches.iter().any(|m| m.side == "backend").then_some(k)
        });
        let b = k.matches.iter().find(|m| m.side == "backend").unwrap();
        log(&format!(
            "{mode}: {rid} → {} backend line(s): {}",
            b.items.len(),
            b.items
                .iter()
                .map(|i| i.step.clone().unwrap_or_default())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        if mode == "bad" {
            bad_request = Some(rid.clone());
        }
        for c in [&app, &back] {
            let info = rt.block_on(host.supervisor.stop(&c.id)).unwrap();
            let r = finalize(&mut store, &info).unwrap().unwrap();
            if c.id == app.id {
                mobile_runs.push(r);
            }
        }
    }
    // compare the two app recordings
    let dto = compare_recorded(&mut store, &data, &mobile_runs[0].id, &mobile_runs[1].id).unwrap();
    let v = serde_json::to_value(&dto).unwrap();
    let first = &v["first_difference"];
    let row = &v["rows"][first["row"].as_u64().unwrap() as usize];
    log(&format!(
        "compare good ↔ bad (app recordings): verdict {}, first difference {} / {}: {}",
        v["verdict"], row["operation"], row["step"], first["reason"]
    ));
    assert_eq!(row["step"], "cache.merge");
    assert_eq!(row["operation"], "refresh_transactions");

    // the backend's database, read only, by the bad run's request id
    let db = DbHost::new(Box::new(MemorySecrets::default()), &data);
    let p = add_sqlite_profile(&mut store, &db, &ws, &out.join("bad.sqlite"), "local").unwrap();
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
    let rec = rt
        .block_on(run(
            &db,
            "gate",
            p.profile,
            q,
            vec![bad_request.clone().unwrap()],
            &[],
        ))
        .unwrap();
    let ids: Vec<String> = rec
        .result
        .rows
        .iter()
        .map(|r| r[0].value.clone().unwrap_or_default())
        .collect();
    log(&format!(
        "DB: {} → {ids:?} (the bad run's list showed Demo Coffee twice)",
        bad_request.unwrap()
    ));
    assert_eq!(ids, ["tx_1001"]);
    rt.block_on(host.supervisor.stop_all());
    drop(store);
    let _ = std::fs::remove_dir_all(&tmp);
}
