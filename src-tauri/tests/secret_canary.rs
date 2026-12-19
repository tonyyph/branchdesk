//! Release gate A3: canary secrets with known names go in through a run file
//! import and notes, and must come out of none of the places Branch Desk keeps
//! or hands over data: the store file (and its WAL), the kept import copy,
//! the Compare DTO sent over IPC, the Markdown export and the diagnostics text.
//! Each canary is a fake value in a shape a real secret has.

use branchdesk_lib::commands::capture::CaptureHost;
use branchdesk_lib::commands::diagnostics::render;
use branchdesk_lib::commands::export::{EvidenceChoice, ExportOptions, catalog, preview};
use branchdesk_lib::commands::imports::{import_file, scrub_legacy_copies};
use branchdesk_lib::commands::recorded::compare_recorded;
use branchdesk_lib::commands::workspace::{StoreState, workspace_dto};
use branchdesk_lib::domain::report::Scrubber;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

/// (canary, how it is carried)
const CANARIES: &[(&str, &str)] = &[
    ("CANARY_BEARER_7f1e.jwt.sig", "Authorization header value"),
    ("CANARY_PASSWORD_93ab", "password field"),
    ("CANARY_APIKEY_51cd", "nested api_key field"),
    ("CANARY_TOKEN_QS_88ef", "token= in a free-text message"),
    ("CANARY_COOKIE_02aa", "cookie in a header map"),
    ("CANARY_NOTE_SECRET_44bc", "token in a note"),
];

fn line(run: &str, seq: u32, step: &str, payload: serde_json::Value) -> String {
    serde_json::json!({
        "schema_version": 1,
        "run_id": run,
        "source": {"id": "backend.api", "kind": "backend"},
        "seq": seq,
        "source_time": format!("2026-12-08T09:12:0{seq}.000Z"),
        "ingest_time": format!("2026-12-08T09:12:0{seq}.010Z"),
        "operation": "create_payment",
        "step": step,
        "correlation": {"operation_id": "op_canary", "request_id": format!("req_{run}_1")},
        "payload": payload,
    })
    .to_string()
}

fn run_file(run: &str, amount: u32) -> String {
    [
        line(
            run,
            1,
            "http.received",
            serde_json::json!({
                "headers": {
                    "Authorization": format!("Bearer {}", CANARIES[0].0),
                    "Cookie": format!("session={}", CANARIES[4].0),
                },
                "body": {"password": CANARIES[1].0, "client": {"api_key": CANARIES[2].0}, "amount": amount},
            }),
        ),
        line(
            run,
            2,
            "log.line",
            serde_json::json!({"message": format!("retrying with token={} now", CANARIES[3].0), "amount": amount}),
        ),
    ]
    .join("\n")
        + "\n"
}

fn assert_clean(what: &str, text: &str) {
    for (c, how) in CANARIES {
        assert!(
            !text.contains(c),
            "{what} contains the canary for {how}: {c}"
        );
    }
}

#[test]
fn canary_secrets_reach_no_output() {
    let root = std::env::temp_dir().join(format!("branchdesk-canary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(root.join("good.jsonl"), run_file("good", 100)).unwrap();
    std::fs::write(root.join("bad.jsonl"), run_file("bad", 200)).unwrap();

    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = store.create_investigation(&ws, "Canary run").unwrap().id;
    let good = import_file(&mut store, &data, &inv, &root.join("good.jsonl")).unwrap();
    let bad = import_file(&mut store, &data, &inv, &root.join("bad.jsonl")).unwrap();
    // a line with unredacted sensitive keys is refused (contract: the producer redacts);
    // the reason names the field, never its value. The free-text line is kept, scrubbed.
    assert_eq!((good.events, bad.events), (1, 1));
    assert_eq!((good.errors_total, bad.errors_total), (1, 1));
    assert_clean(
        "the import errors",
        &serde_json::to_string(&(&good, &bad)).unwrap(),
    );
    store
        .create_note(
            &inv,
            None,
            &format!("Seen in prod logs: Authorization: Bearer {}", CANARIES[5].0),
        )
        .unwrap();

    // an import copy left by a build that kept the original bytes
    std::fs::write(
        data.join("imports").join("run_legacy.jsonl"),
        run_file("legacy", 300),
    )
    .unwrap();
    assert_eq!(scrub_legacy_copies(&data).unwrap(), 1);

    // what Compare sends to the WebView
    let cmp = compare_recorded(&mut store, &data, &good.run.id, &bad.run.id).unwrap();
    let ipc = serde_json::to_string(&cmp).unwrap();
    assert!(
        ipc.contains("\"amount\""),
        "the payload itself must still be there"
    );
    assert_clean("the Compare DTO", &ipc);

    // the Markdown export with every evidence item and note
    let cat = catalog(&mut store, &inv).unwrap();
    let opts = ExportOptions {
        title: "Canary export".into(),
        summary: None,
        build: true,
        playbook_id: None,
        retest_id: None,
        evidence: cat
            .evidence
            .iter()
            .map(|e| EvidenceChoice {
                id: e.id.clone(),
                fields: None,
                notes: true,
            })
            .collect(),
        loose_notes: true,
        questions: cat.questions.clone(),
    };
    let caps = CaptureHost::new(&data).unwrap();
    let sc = Scrubber::new(vec![], caps.supervisor.known_secrets());
    let md = preview(&mut store, &inv, &opts, &sc, 1).unwrap().markdown;
    assert!(
        md.contains("Seen in prod logs"),
        "the note must be exported:\n{md}"
    );
    assert_clean("the Markdown export", &md);
    drop(store);

    // diagnostics
    let text = render(&StoreState::open(&data), &caps, &[], 0);
    assert_clean("the diagnostics text", &text);

    // every byte Branch Desk wrote under its data dir (store, WAL, import copies, run files)
    let mut files = 0;
    let mut stack = vec![data.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            files += 1;
            let bytes = std::fs::read(&p).unwrap();
            let lossy = String::from_utf8_lossy(&bytes);
            // captured/imported data and notes (secrets hidden on save) are clean at rest
            for (c, how) in CANARIES {
                assert!(
                    !lossy.contains(c),
                    "data file {} contains the canary for {how}: {c}",
                    p.display()
                );
            }
        }
    }
    assert!(
        files >= 2,
        "expected the store and the import copies, saw {files} file(s)"
    );
    let _ = std::fs::remove_dir_all(&root);
}
