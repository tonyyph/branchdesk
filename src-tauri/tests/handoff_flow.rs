//! Stage 13 below IPC: pins of the sample investigation (compare row + rows
//! of the SQLite fixture) → a drafted playbook → retests of three runs
//! (pass / fail / inconclusive) → a Markdown export with marked secrets that
//! must not reach the file, written exactly as previewed, unchanged by later
//! note edits.

use std::path::PathBuf;

use branchdesk_lib::commands::capture::CaptureHost;
use branchdesk_lib::commands::databases::{DbHost, add_sqlite_profile, pin_rows, run};
use branchdesk_lib::commands::export::{
    EvidenceChoice, ExportOptions, Previewed, catalog, preview, save_to,
};
use branchdesk_lib::commands::playbooks::{draft, prepare_retest, settle_query};
use branchdesk_lib::commands::workspace::{
    RowAnchor, pin_compare_row_dto, sample_investigation_dto, workspace_dto,
};
use branchdesk_lib::domain::playbook::{Verdict, with_queries};
use branchdesk_lib::domain::report::Scrubber;
use branchdesk_lib::sources::sample::SAMPLE_ID;
use branchdesk_lib::sources::sql::{Param, ParamType};
use branchdesk_lib::storage::databases::QueryDraft;
use branchdesk_lib::storage::secrets::MemorySecrets;
use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

const MARKED: &[&str] = &[
    "eyJMARKED.jwt.sig0123",
    "KEYCHAIN_MARKED_value",
    "card_tok_fake",
];

#[test]
fn pins_to_playbook_to_retests_to_markdown() {
    let root = std::env::temp_dir().join(format!("branchdesk-handoff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("app-data");
    std::fs::create_dir_all(&data).unwrap();
    let ledger = root.join("ledger.sqlite");
    let seed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/foreground-duplicate-tx/v1/db/seed.sqlite.sql"),
    )
    .unwrap();
    rusqlite::Connection::open(&ledger)
        .unwrap()
        .execute_batch(&seed)
        .unwrap();

    let mut store = Store::open_with(&data.join(DB_FILE), OpenOptions::default()).unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace.id;
    let inv = sample_investigation_dto(&mut store, &ws, SAMPLE_ID).unwrap();
    let inv_id = inv.investigation.id.clone();
    let run_id = |name: &str| {
        inv.runs
            .iter()
            .find(|r| r.origin["run_id"] == name)
            .unwrap()
            .id
            .clone()
    };
    let db = DbHost::new(Box::new(MemorySecrets::default()), &data);
    let caps = CaptureHost::new(&data).unwrap();
    caps.supervisor
        .remember_secrets(["KEYCHAIN_MARKED_value".to_owned()]);
    let rt = tokio::runtime::Runtime::new().unwrap();

    // pins: the first difference, with a note holding a token and a question
    let cmp = branchdesk_lib::commands::compare_sample_dto(SAMPLE_ID, "good", "bad", None).unwrap();
    let row = &cmp.rows[cmp.first_difference.as_ref().unwrap().row.unwrap()];
    let anchor = RowAnchor {
        sample_id: SAMPLE_ID.into(),
        baseline_run_id: "good".into(),
        candidate_run_id: "bad".into(),
        volatile_fields: None,
        baseline_index: row.baseline.as_ref().map(|e| e.index),
        candidate_index: row.candidate.as_ref().map(|e| e.index),
    };
    let pin = pin_compare_row_dto(
        &mut store,
        &inv_id,
        &anchor,
        Some(
            "Keeps local_7f3a. Authorization: Bearer eyJMARKED.jwt.sig0123\nDoes iOS keep it too?",
        ),
    )
    .unwrap();
    let note_id = pin.note.unwrap().id;

    // pins: the database row of the bad run's request
    let p = add_sqlite_profile(&mut store, &db, &ws, &ledger, "local").unwrap();
    let q = store
        .save_db_query(
            &ws,
            None,
            &QueryDraft {
                name: "Transaction of a request".into(),
                sql: "SELECT t.id, t.client_ref, t.status, t.amount, t.card_token FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id".into(),
                params: vec![Param { name: "request_id".into(), ty: ParamType::Text }],
                row_cap: 10,
                timeout_ms: 5000,
            },
        )
        .unwrap();
    rt.block_on(run(
        &db,
        "run-1",
        p.profile.clone(),
        q.clone(),
        vec!["req_6c2d1a88".into()],
        &[],
    ))
    .unwrap();
    pin_rows(
        &mut store,
        &db,
        &inv_id,
        "run-1",
        &[0],
        &[0, 1, 2, 3, 4],
        Some("One row on the server."),
    )
    .unwrap();
    store.create_note(&inv_id, None, "Loose note: the keychain value KEYCHAIN_MARKED_value must stay hidden. Why only after foreground?").unwrap();

    // draft
    let d = draft(&mut store, &data, &inv_id).unwrap();
    assert_eq!(d.from, "1 compare pin, 1 database pin");
    let names: Vec<&str> = d.body.milestones.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "refresh_transactions / cache.merge",
            "create_payment / http.request"
        ]
    );
    assert!(
        d.body
            .assertions
            .iter()
            .any(|a| a.path == "payload.after_count" && a.expected == 2)
    );
    assert_eq!(
        d.body.queries[0].bind_milestone.as_deref(),
        Some("create_payment / http.request")
    );
    assert_eq!(d.body.queries[0].expect_rows, Some(1));
    let pb = store
        .save_playbook(&ws, None, Some(&inv_id), &d.name, &d.body)
        .unwrap();

    let retest = |store: &mut Store, run: &str, queries: bool| {
        let (pb, r, ev, mut results, jobs) =
            prepare_retest(store, &data, &pb.id, &inv_id, run, queries).unwrap();
        for j in jobs {
            let out = rt.block_on(run_query(&db, j));
            settle_query(&mut results[0], out);
        }
        let ev = with_queries(ev, results);
        store
            .add_retest(&pb, &inv_id, &r.id, &r.label, &ev)
            .unwrap()
    };
    async fn run_query(
        db: &DbHost,
        j: branchdesk_lib::commands::playbooks::QueryJob,
    ) -> Result<(u64, bool), branchdesk_lib::commands::dto::CommandError> {
        run(db, "rt", j.profile, j.query, vec![j.value], &[])
            .await
            .map(|r| (r.result.rows.len() as u64, r.result.truncated))
    }
    let good = retest(&mut store, &run_id("good"), true);
    assert_eq!(good.verdict, Verdict::Pass, "{}", good.result.summary);
    assert_eq!(
        good.result.queries[0].value.as_deref(),
        Some("req_0b7e4f12")
    );
    let good_no_db = retest(&mut store, &run_id("good"), false);
    assert_eq!(
        good_no_db.verdict,
        Verdict::Inconclusive,
        "queries not run → not a pass"
    );
    let bad = retest(&mut store, &run_id("bad"), true);
    assert_eq!(bad.verdict, Verdict::Fail);
    assert_eq!(
        bad.result.queries[0].verdict,
        Verdict::Pass,
        "the server has one row; the cache is wrong"
    );
    // this run's request ids are not in the fixture database (0 rows would be a
    // real fail), so check only what its missing snapshot does
    let missing = retest(&mut store, &run_id("bad-missing-snapshot"), false);
    assert_eq!(
        missing.verdict,
        Verdict::Inconclusive,
        "{}",
        missing.result.summary
    );
    eprintln!(
        "good: {}\nbad: {}\nmissing snapshot: {}",
        good.result.summary, bad.result.summary, missing.result.summary
    );

    // export
    let cat = catalog(&mut store, &inv_id).unwrap();
    assert_eq!(cat.evidence.len(), 2);
    assert!(cat.evidence[1].fields.contains(&"card_token".to_owned()));
    assert!(
        cat.questions.contains(&"Does iOS keep it too?".to_owned()),
        "{:?}",
        cat.questions
    );
    let opts = ExportOptions {
        title: "Duplicate Demo Coffee after foreground".into(),
        summary: Some("Fails on the bad build; fixed build passes.".into()),
        build: true,
        playbook_id: Some(pb.id.clone()),
        retest_id: Some(bad.id.clone()),
        evidence: vec![
            EvidenceChoice {
                id: cat.evidence[0].id.clone(),
                fields: None,
                notes: true,
            },
            // without the status column
            EvidenceChoice {
                id: cat.evidence[1].id.clone(),
                fields: Some(vec![
                    "id".into(),
                    "client_ref".into(),
                    "amount".into(),
                    "card_token".into(),
                ]),
                notes: true,
            },
        ],
        loose_notes: true,
        questions: cat.questions.clone(),
    };
    let sc = Scrubber::new(vec![], caps.supervisor.known_secrets());
    let pv = preview(
        &mut store,
        &inv_id,
        &opts,
        &sc,
        branchdesk_lib::capture::now_ms(),
    )
    .unwrap();
    let md = &pv.markdown;
    for s in MARKED {
        assert!(!md.contains(s), "{s} leaked into the export:\n{md}");
    }
    for want in [
        "# Duplicate Demo Coffee after foreground",
        "## Steps to reproduce",
        "1. Do the action that runs refresh\\_transactions until cache.merge is logged.",
        "- Run Bad: sample, 16 events, sources backend.api, mobile.android",
        "## Expected and actual",
        "| after\\_count is 2 (as in the good run) (refresh\\_transactions / cache.merge) | 2 | 3 | fail — expected 2, got 3 |",
        "- Result: **fail**",
        "| id | client\\_ref | amount | card\\_token |",
        "| tx\\_1001 | cr\\_55 | 125000 | \\[REDACTED\\] |",
        "```sql\nSELECT t.id",
        "## Open questions",
        "- Does iOS keep it too?",
    ] {
        assert!(md.contains(want), "missing {want:?} in:\n{md}");
    }
    assert!(
        !md.contains("| status |") && !md.contains("posted |"),
        "an unchosen column was exported"
    );
    assert!(
        !md.contains("Run Good · retry"),
        "only the runs this report is about"
    );
    assert_eq!(pv.file_name, "duplicate-demo-coffee-after-foreground.md");

    // saved text == previewed text; the record keeps it
    let target = root.join("out").join("handoff");
    std::fs::create_dir_all(root.join("out")).unwrap();
    let previewed = Previewed {
        exported_at: pv.exported_at,
        sha256: pv.sha256.clone(),
    };
    let saved = save_to(&mut store, &inv_id, &opts, &sc, &previewed, &target).unwrap();
    assert!(saved.path.ends_with("handoff.md"));
    let file = std::fs::read_to_string(root.join("out/handoff.md")).unwrap();
    assert_eq!(&file, md);
    // editing a note afterwards: the old export stays as written, the old preview can no longer be saved
    let n = store.note(&note_id).unwrap();
    store
        .save_note(&note_id, "Edited after the export.", n.revision)
        .unwrap();
    assert_eq!(store.export_record(&saved.export.id).unwrap().markdown, *md);
    let err = save_to(
        &mut store,
        &inv_id,
        &opts,
        &sc,
        &previewed,
        &root.join("out/again.md"),
    )
    .unwrap_err();
    assert_eq!(err.code, "preview_outdated");
    assert!(!root.join("out/again.md").exists());
    let pv2 = preview(&mut store, &inv_id, &opts, &sc, pv.exported_at).unwrap();
    assert!(pv2.markdown.contains("Edited after the export."));
    // a pin's snapshot is not touched by note edits
    assert_eq!(
        store.evidence(&pin.evidence.id).unwrap().snapshot,
        pin.evidence.snapshot
    );
    assert!(
        !format!("{err:?}").contains("Edited"),
        "errors carry no content"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&root);
}
