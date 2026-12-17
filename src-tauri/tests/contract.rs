//! IPC contract test: the serialized `open_sample` DTO must match the golden
//! file that the UI tests also use as their mocked response.
//! Regenerate deliberately with: UPDATE_GOLDEN=1 cargo test --test contract

use std::path::PathBuf;

use branchdesk_lib::commands::{app_version_dto, open_sample_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

fn check_golden(name: &str, value: serde_json::Value) {
    let path = golden(name);
    let actual = serde_json::to_string_pretty(&value).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing {path:?}; run with UPDATE_GOLDEN=1"));
    assert!(
        expected == actual,
        "{name} drifted from the golden contract. If intended, bump DTO_VERSION when the shape changed and regenerate with UPDATE_GOLDEN=1."
    );
}

#[test]
fn open_sample_v1_matches_golden() {
    let dto = open_sample_dto(SAMPLE_ID).unwrap();
    assert_eq!(dto.dto_version, 1);
    check_golden("open_sample.v1.json", serde_json::to_value(&dto).unwrap());
}

#[test]
fn app_version_v1_shape() {
    let v = serde_json::to_value(app_version_dto("Branch Desk", "0.1.0")).unwrap();
    let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "dto_version",
            "event_schema_version",
            "name",
            "tauri_version",
            "version"
        ]
    );
}

#[test]
fn compare_good_bad_v1_matches_golden() {
    let dto = branchdesk_lib::commands::compare_sample_dto(SAMPLE_ID, "good", "bad", None).unwrap();
    assert_eq!(dto.dto_version, 1);
    check_golden(
        "compare_good_bad.v1.json",
        serde_json::to_value(&dto).unwrap(),
    );
}

/// Workspace + sample investigation + a pinned `cache.merge` row with a note,
/// from a deterministic store (fixed clock, sequential ids). The UI tests use
/// this file as the mocked store responses.
#[test]
fn investigation_sample_v1_matches_golden() {
    use branchdesk_lib::commands::workspace::{
        RowAnchor, pin_compare_row_dto, sample_investigation_dto, workspace_dto,
    };
    use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

    let dir = std::env::temp_dir().join(format!("branchdesk-contract-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open_with(
        &dir.join(DB_FILE),
        OpenOptions {
            deterministic: true,
            ..OpenOptions::default()
        },
    )
    .unwrap();

    let ws = workspace_dto(&mut store).unwrap();
    assert!(ws.investigations.is_empty());
    let inv = sample_investigation_dto(&mut store, &ws.workspace.id, SAMPLE_ID).unwrap();
    assert_eq!(inv.runs.len(), 7);
    assert!(inv.runs.iter().all(|r| r.persistence == "recorded"));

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
        &inv.investigation.id,
        &anchor,
        Some("Candidate keeps the optimistic row local_7f3a after merge."),
    )
    .unwrap();
    assert_eq!(pin.evidence.title, "refresh_transactions cache.merge");
    assert_eq!(pin.evidence.snapshot["status"], "changed");

    // reopening by anchor finds the same row again
    assert_eq!(
        branchdesk_lib::commands::workspace::find_row(&anchor)
            .unwrap()
            .index,
        row.index
    );

    let reopened = branchdesk_lib::commands::workspace::workspace_dto(&mut store).unwrap();
    let inv_again = store.open_investigation(&inv.investigation.id).unwrap();
    check_golden(
        "investigation_sample.v1.json",
        serde_json::json!({
            "workspace_open": serde_json::to_value(&reopened).unwrap(),
            "sample_investigation_open": serde_json::to_value(&inv).unwrap(),
            "pin_compare_row": serde_json::to_value(&pin).unwrap(),
            "investigation_open_after_pin": serde_json::to_value(
                branchdesk_lib::commands::workspace::InvestigationDto::from(inv_again)
            ).unwrap(),
        }),
    );

    // stage 13: playbook draft, a retest of the bad run, export catalog
    let data = dir.clone();
    let draft =
        branchdesk_lib::commands::playbooks::draft(&mut store, &data, &inv.investigation.id)
            .unwrap();
    let pb = store
        .save_playbook(
            &ws.workspace.id,
            None,
            Some(&inv.investigation.id),
            &draft.name,
            &draft.body,
        )
        .unwrap();
    let bad_run = inv
        .runs
        .iter()
        .find(|r| r.origin["run_id"] == "bad")
        .unwrap()
        .id
        .clone();
    let (pb, run, ev, results, _) = branchdesk_lib::commands::playbooks::prepare_retest(
        &mut store,
        &data,
        &pb.id,
        &inv.investigation.id,
        &bad_run,
        false,
    )
    .unwrap();
    let ev = branchdesk_lib::domain::playbook::with_queries(ev, results);
    let retest = store
        .add_retest(&pb, &inv.investigation.id, &run.id, &run.label, &ev)
        .unwrap();
    let catalog =
        branchdesk_lib::commands::export::catalog(&mut store, &inv.investigation.id).unwrap();
    check_golden(
        "handoff.v1.json",
        serde_json::json!({
            "playbook_draft": serde_json::to_value(&draft).unwrap(),
            "playbook_save": serde_json::to_value(&pb).unwrap(),
            "retest_run": serde_json::to_value(&retest).unwrap(),
            "export_catalog": serde_json::to_value(&catalog).unwrap(),
        }),
    );
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Change review: overview, one session and one entry diff from a
/// deterministic store (no git). The UI preview and tests use this file.
#[test]
fn review_v1_matches_golden() {
    use branchdesk_lib::commands::review::{entry_diff_dto, overview_dto, session_dto};
    use branchdesk_lib::commands::workspace::workspace_dto;
    use branchdesk_lib::domain::review::{Content, Verdict, diff};
    use branchdesk_lib::storage::review::{FileChange, NewEntry, Tick};
    use branchdesk_lib::storage::{DB_FILE, OpenOptions, Store};

    let dir =
        std::env::temp_dir().join(format!("branchdesk-contract-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open_with(
        &dir.join(DB_FILE),
        OpenOptions {
            deterministic: true,
            ..OpenOptions::default()
        },
    )
    .unwrap();
    let ws = workspace_dto(&mut store).unwrap().workspace;
    store
        .set_workspace_root(&ws.id, Some("/work/ledger-demo"))
        .unwrap();
    let repo = store.review_repos(&ws.id).unwrap().remove(0);

    let old = Content::Text("export function total(items) {\n  return sum(items);\n}\n".into());
    let new = Content::Text(
        "export function total(items, loyalty) {\n  const t = sum(items);\n  return loyalty ? t * 0.95 : t;\n}\n".into(),
    );
    let d = diff("src/price.ts", &old, &new);
    let tick = Tick {
        start: Some((
            Some("feature/loyalty".into()),
            Some("4b825dc642cb6eb9a060e54bf8d69288fbee4904".into()),
        )),
        files: vec![
            FileChange {
                path: "src/price.ts".into(),
                state: "changed",
                added: d.added as i64,
                deleted: d.deleted as i64,
                modified: true,
            },
            FileChange {
                path: "src/cart/summary.tsx".into(),
                state: "changed",
                added: 4,
                deleted: 0,
                modified: true,
            },
        ],
        entries: vec![
            NewEntry {
                path: Some("src/price.ts".into()),
                kind: "modified",
                added: d.added as i64,
                deleted: d.deleted as i64,
                diff: Some(d),
            },
            NewEntry {
                path: Some("src/cart/summary.tsx".into()),
                kind: "added",
                added: 4,
                deleted: 0,
                diff: None,
            },
        ],
        session: None,
    };
    let sid = store.apply_review_tick(&repo.id, &tick).unwrap().unwrap();
    store
        .set_review_verdict(&sid, "src/price.ts", Verdict::Good)
        .unwrap();
    store
        .add_review_note(&sid, Some("src/price.ts"), "Rounding matches the spec.")
        .unwrap();
    store
        .add_review_note(&sid, None, "Ask whether loyalty stacks with coupons.")
        .unwrap();

    let overview = overview_dto(&mut store, &ws.id, |_| None).unwrap();
    let session = session_dto(&store, &sid).unwrap();
    assert_eq!(session.view.summary.progress.percent_good, 50);
    let entry = session
        .view
        .entries
        .iter()
        .find(|e| e.has_diff)
        .unwrap()
        .id
        .clone();
    let entry_diff = entry_diff_dto(&store, &entry).unwrap();
    check_golden(
        "review.v1.json",
        serde_json::json!({
            "overview": overview,
            "session": session,
            "entry_diff": entry_diff,
        }),
    );
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Release gate B3: the same compare (fixtures/trace-correlation base vs
/// reversed-bug) inline and packed. `src/ipc/compareCompact.test.ts` expands the
/// packed one and checks every row against the inline one.
#[test]
fn compare_compact_v1_matches_golden() {
    use branchdesk_lib::commands::dto::{CompareInputs, CompareRunDto, compare_dto};
    use branchdesk_lib::compare::{CompareOptions, compare};
    use branchdesk_lib::sources::jsonl::{ParseLimits, parse_jsonl};
    let load = |n: &str| {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/trace-correlation/v1/runs")
            .join(format!("{n}.jsonl"));
        parse_jsonl(
            std::io::BufReader::new(std::fs::File::open(p).unwrap()),
            ParseLimits::default(),
            Some(n),
        )
        .unwrap()
        .events
    };
    let (b, c) = (load("base"), load("reversed-bug"));
    let r = compare(&b, &c, &CompareOptions::default());
    let dto = |key: Option<String>| {
        let run = |id: &str, n: usize| CompareRunDto {
            run_id: id.into(),
            label: id.into(),
            event_count: n,
            parse_error_count: 0,
        };
        compare_dto(
            CompareInputs {
                sample_id: "recorded",
                baseline: run("base", b.len()),
                candidate: run("reversed-bug", c.len()),
                baseline_events: &b,
                candidate_events: &c,
                volatile_fields: vec![],
                warnings: vec![],
                payloads_key: key,
            },
            &r,
        )
    };
    let both = serde_json::json!({
        "inline": dto(None),
        "compact": dto(Some("cmp_golden".into())),
    });
    check_golden("compare_compact.v1.json", both);
}
