use serde_json::json;

use super::*;
use crate::sources::sample::{SAMPLE_ID, load_sample};

fn run(id: &str) -> Vec<Event> {
    load_sample(SAMPLE_ID)
        .unwrap()
        .runs
        .into_iter()
        .find(|r| r.manifest.run_id == id)
        .unwrap()
        .parsed
        .events
}

fn merge_playbook() -> PlaybookBody {
    draft(
        &[RowPin {
            operation: "refresh_transactions",
            step: "cache.merge",
            source_kind: Some("mobile"),
            baseline_fields: vec![
                ("payload.after_count".into(), json!(2)),
                ("payload.after.transactions[len]".into(), json!(2)),
                ("payload.after.transactions[0].id".into(), json!("tx_1001")),
            ],
        }],
        &[],
    )
}

#[test]
fn paths_read_keys_indexes_and_lengths() {
    let p = json!({"a": {"list": [{"id": "x"}, {"id": "y"}]}, "n": 2});
    let m = p.as_object().unwrap();
    assert_eq!(value_at(m, "payload.n"), Some(json!(2)));
    assert_eq!(value_at(m, "payload.a.list[1].id"), Some(json!("y")));
    assert_eq!(value_at(m, "payload.a.list[len]"), Some(json!(2)));
    assert_eq!(value_at(m, "payload.a.list[5]"), None);
    assert_eq!(value_at(m, "payload.missing"), None);
    for bad in [
        "n",
        "payload",
        "payload.",
        "payload.a[len].x",
        "payload[x]",
        "other.n",
    ] {
        assert!(parse_path(bad).is_none(), "{bad}");
    }
    assert!(same_value(&json!(2), &json!(2.0)));
    assert!(!same_value(&json!(2), &json!("2")));
}

#[test]
fn good_passes_bad_fails_missing_data_is_inconclusive() {
    let pb = merge_playbook();
    validate(&pb).unwrap();
    assert_eq!(pb.milestones.len(), 1);
    assert_eq!(pb.assertions.len(), 3);
    assert!(pb.steps[0].contains("runs refresh_transactions until cache.merge"));

    let good = evaluate(&pb, &run("good"));
    assert_eq!(good.verdict, Verdict::Pass, "{}", good.summary);
    assert_eq!(good.summary, "3 pass, 0 fail, 0 inconclusive");

    let bad = evaluate(&pb, &run("bad"));
    assert_eq!(bad.verdict, Verdict::Fail);
    let a = &bad.assertions[0];
    assert_eq!(
        (a.verdict, a.actual.clone()),
        (Verdict::Fail, Some(json!(3)))
    );
    assert_eq!(a.reason, "expected 2, got 3");
    assert_eq!(bad.assertions[2].actual, Some(json!("local_7f3a")));

    // the bad run without its cache snapshot: not a pass, not a fail
    let missing = evaluate(&pb, &run("bad-missing-snapshot"));
    assert_eq!(missing.verdict, Verdict::Inconclusive);
    assert!(
        missing
            .assertions
            .iter()
            .all(|a| a.verdict == Verdict::Inconclusive && a.reason.contains("not in this run"))
    );
    assert!(
        missing
            .summary
            .contains("not in this run: refresh_transactions / cache.merge"),
        "{}",
        missing.summary
    );

    // no events at all
    assert_eq!(evaluate(&pb, &[]).verdict, Verdict::Inconclusive);
}

#[test]
fn trimmed_or_unrecorded_fields_are_inconclusive_and_a_fail_wins() {
    let pb = merge_playbook();
    let mut events = run("good");
    for e in events.iter_mut().filter(|e| e.step == "cache.merge") {
        e.quality.truncated_fields = vec!["payload.after".into()];
    }
    let ev = evaluate(&pb, &events);
    let v: Vec<Verdict> = ev.assertions.iter().map(|a| a.verdict).collect();
    assert_eq!(
        v,
        [Verdict::Pass, Verdict::Inconclusive, Verdict::Inconclusive]
    );
    assert_eq!(ev.verdict, Verdict::Inconclusive);
    assert!(ev.summary.contains("incomplete data"));

    // a query that failed turns the whole retest into a fail
    let q = QueryResult {
        name: "q".into(),
        param: None,
        value: None,
        expect_rows: Some(1),
        rows: Some(2),
        verdict: Verdict::Fail,
        reason: "2 rows".into(),
    };
    assert_eq!(with_queries(ev, vec![q]).verdict, Verdict::Fail);

    // a field the event never had
    let mut pb2 = merge_playbook();
    pb2.assertions[0].path = "payload.not_there".into();
    let e2 = evaluate(&pb2, &run("good"));
    assert_eq!(e2.assertions[0].verdict, Verdict::Inconclusive);
    assert!(e2.assertions[0].reason.contains("was not recorded"));
}

#[test]
fn validation_refuses_broken_playbooks() {
    let mut pb = merge_playbook();
    pb.assertions[0].milestone = "nope".into();
    assert!(validate(&pb).unwrap_err().contains("unknown milestone"));
    let mut pb = merge_playbook();
    pb.milestones.push(pb.milestones[0].clone());
    assert!(validate(&pb).unwrap_err().contains("two milestones"));
    let mut pb = merge_playbook();
    pb.steps.push("   ".into());
    assert!(validate(&pb).unwrap_err().contains("cannot be empty"));
    let mut pb = merge_playbook();
    pb.schema = 2;
    assert!(validate(&pb).is_err());
    let mut pb = merge_playbook();
    pb.queries.push(QueryRef {
        query_id: "q".into(),
        profile_id: None,
        name: "Q".into(),
        param: None,
        bind_milestone: Some(pb.milestones[0].name.clone()),
        expect_rows: None,
    });
    assert!(validate(&pb).unwrap_err().contains("names no parameter"));
}

#[test]
fn draft_binds_a_query_to_the_request_it_was_run_for() {
    let pb = draft(
        &[],
        &[DbPin {
            query_id: "dbq_1",
            profile_id: Some("dbp_1"),
            query_name: "Transaction of a request",
            param: Some("request_id"),
            bound_to: Some(("create_payment", "http.request", Some("mobile"))),
            rows: Some(1),
        }],
    );
    validate(&pb).unwrap();
    assert_eq!(pb.milestones[0].name, "create_payment / http.request");
    assert_eq!(
        pb.queries[0].bind_milestone.as_deref(),
        Some("create_payment / http.request")
    );
    let ev = evaluate(&pb, &run("bad"));
    assert!(ev.milestones[0].request_id.is_some());
    assert_eq!(ev.verdict, Verdict::Inconclusive); // queries not run yet
}
