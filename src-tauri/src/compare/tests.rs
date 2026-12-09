use serde_json::{Value, json};

use super::synthetic::{self, SyntheticSpec};
use super::*;
use crate::sources::sample::{SAMPLE_ID, load_sample};

fn run(id: &str) -> Vec<Event> {
    let s = load_sample(SAMPLE_ID).unwrap();
    s.runs
        .into_iter()
        .find(|r| r.manifest.run_id == id)
        .unwrap()
        .parsed
        .events
}

fn expected(name: &str) -> Value {
    let path = format!(
        "{}/../fixtures/foreground-duplicate-tx/v1/expected/compare/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn cmp(b: &[Event], c: &[Event]) -> Comparison {
    compare(b, c, &CompareOptions::default())
}

fn row_of<'c>(c: &'c Comparison, source: &str, op: &str, step: &str) -> Vec<&'c Row> {
    c.rows
        .iter()
        .filter(|r| c.sources[r.source].label == source && r.operation == op && r.step == step)
        .collect()
}

fn first_row(c: &Comparison) -> &Row {
    &c.rows[c.first_difference.as_ref().unwrap().row.unwrap()]
}

fn label(c: &Comparison, r: &Row) -> (String, String, String) {
    (
        c.sources[r.source].label.clone(),
        r.operation.clone(),
        r.step.clone(),
    )
}

// ---- sample fixtures vs hand-written expectations ---------------------------

#[test]
fn good_vs_good_and_bad_vs_bad_have_no_difference() {
    for id in ["good", "bad", "bad-parallel", "good-retry"] {
        let r = run(id);
        let c = cmp(&r, &r);
        assert_eq!(c.verdict, Verdict::NoDifference, "{id}");
        assert!(c.first_difference.is_none(), "{id}");
        assert_eq!(c.stats.same, r.len(), "{id}");
        assert!(
            c.rows.iter().all(|x| x.baseline == x.candidate),
            "{id}: identity pairing"
        );
    }
    let e = expected("good-vs-good");
    assert_eq!(e["verdict"], "no_difference");
}

#[test]
fn good_vs_bad_matches_expected() {
    let e = expected("good-vs-bad");
    let c = cmp(&run("good"), &run("bad"));
    assert_eq!(c.verdict, Verdict::Difference);
    let f = c.first_difference.as_ref().unwrap();
    assert_eq!(f.kind, DifferenceKind::Observed);
    assert_eq!(f.confidence, Confidence::Unique);
    let fd = &e["first_difference"];
    let r = first_row(&c);
    assert_eq!(
        label(&c, r),
        (
            fd["source"].as_str().unwrap().into(),
            fd["operation"].as_str().unwrap().into(),
            fd["step"].as_str().unwrap().into()
        )
    );
    assert_eq!(r.status, RowStatus::Changed);
    let after_count = r
        .field_diffs
        .iter()
        .find(|d| d.path == "payload.after_count")
        .unwrap();
    assert_eq!(
        after_count.baseline,
        Some(fd["evidence"]["baseline"]["after_count"].clone())
    );
    assert_eq!(
        after_count.candidate,
        Some(fd["evidence"]["candidate"]["after_count"].clone())
    );
    assert!(f.reason.contains("cache.merge"), "{}", f.reason);

    // everything the expectation lists as equal is Same
    for item in e["must_be_equal_after_volatile_fields"].as_array().unwrap() {
        let op = item["operation"].as_str().unwrap();
        let step = item["step"].as_str().unwrap();
        let rows: Vec<_> = c
            .rows
            .iter()
            .filter(|r| r.operation == op && (step == "*" || r.step == step))
            .collect();
        assert!(!rows.is_empty(), "{op}/{step}");
        for r in rows {
            assert_eq!(
                r.status,
                RowStatus::Same,
                "{op}/{}: {:?}",
                r.step,
                r.field_diffs
            );
            assert_eq!(r.confidence, Confidence::Unique);
        }
    }
    for item in e["also_different"].as_array().unwrap() {
        let rows = row_of(
            &c,
            "mobile.android",
            item["operation"].as_str().unwrap(),
            item["step"].as_str().unwrap(),
        );
        assert_eq!(rows[0].status, RowStatus::Changed);
    }
    // only mobile differs; backend has no first difference
    assert_eq!(c.per_source_first.len(), 1);
    assert_eq!(c.sources[c.per_source_first[0].0].label, "mobile.android");
    assert_eq!(c.stats.changed, 2);
    assert_eq!(c.stats.same, 14);
}

#[test]
fn swapping_inputs_finds_the_same_place() {
    let c = cmp(&run("bad"), &run("good"));
    assert_eq!(label(&c, first_row(&c)).2, "cache.merge");
    assert_eq!(
        c.first_difference.as_ref().unwrap().kind,
        DifferenceKind::Observed
    );
    let d = first_row(&c)
        .field_diffs
        .iter()
        .find(|d| d.path == "payload.after_count")
        .unwrap();
    assert_eq!(
        (d.baseline.clone(), d.candidate.clone()),
        (Some(json!(3)), Some(json!(2)))
    );
}

#[test]
fn missing_snapshot_gives_a_bounded_interval() {
    let e = expected("good-vs-bad-missing-snapshot");
    let c = cmp(&run("good"), &run("bad-missing-snapshot"));
    assert_eq!(c.verdict, Verdict::Difference);
    let f = c.first_difference.as_ref().unwrap();
    let fd = &e["first_difference"];
    assert_eq!(f.kind, DifferenceKind::Bounded);
    let last = &c.rows[f.last_equal_row.unwrap()];
    assert_eq!(last.step, fd["last_equal"]["step"]);
    assert_eq!(c.sources[last.source].label, fd["last_equal"]["source"]);
    let first = first_row(&c);
    assert_eq!(first.step, fd["first_observed_difference"]["step"]);
    assert_eq!(first.status, RowStatus::Changed);

    let incomplete: Vec<_> = f
        .incomplete_rows
        .iter()
        .map(|&i| (&c.rows[i].step, c.rows[i].status, c.rows[i].note))
        .collect();
    assert!(
        incomplete.contains(&(&"cache.merge".to_string(), RowStatus::Missing, None)),
        "{incomplete:?}"
    );
    assert!(
        incomplete.contains(&(
            &"capture.gap".to_string(),
            RowStatus::Added,
            Some(RowNote::CaptureGap)
        )),
        "{incomplete:?}"
    );
    assert!(f.reason.contains("interval"), "{}", f.reason);
}

#[test]
fn retry_under_same_operation_is_not_a_business_difference() {
    let e = expected("good-vs-good-retry");
    let c = cmp(&run("good"), &run("good-retry"));
    assert_eq!(
        c.verdict,
        Verdict::NoBusinessDifference,
        "{:#?}",
        c.rows
            .iter()
            .filter(|r| r.status != RowStatus::Same)
            .collect::<Vec<_>>()
    );
    assert_eq!(e["verdict"], "no_business_difference");
    assert!(c.first_difference.is_none());

    let cand = run("good-retry");
    let req = row_of(&c, "mobile.android", "refresh_transactions", "http.request");
    let matched: Vec<_> = req.iter().filter(|r| r.status == RowStatus::Same).collect();
    assert_eq!(matched.len(), 1);
    assert_eq!(
        cand[matched[0].candidate.unwrap()].payload["attempt"],
        2,
        "baseline attempt 1 ↔ candidate attempt 2"
    );
    let extra: Vec<_> = c
        .rows
        .iter()
        .filter(|r| r.status == RowStatus::Added)
        .collect();
    assert_eq!(extra.len(), e["candidate_only"].as_array().unwrap().len());
    for r in extra {
        assert_eq!(r.note, Some(RowNote::ExtraAttempt), "{}", r.step);
        assert!(!r.significant);
    }
}

#[test]
fn parallel_refresh_is_flagged_ambiguous_but_still_finds_the_merge() {
    let e = expected("good-vs-bad-parallel");
    let c = cmp(&run("good"), &run("bad-parallel"));
    assert_eq!(c.verdict, Verdict::Difference);
    let f = c.first_difference.as_ref().unwrap();
    let fd = &e["first_difference"];
    assert_eq!(f.kind, DifferenceKind::Observed);
    assert_eq!(first_row(&c).step, fd["step"]);
    assert_eq!(f.confidence, Confidence::Ambiguous);
    let mut alts = f.alternatives.clone();
    alts.sort();
    let mut want: Vec<String> = fd["candidate_operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    want.sort();
    assert_eq!(alts, want);
    assert!(f.reason.contains("ambiguous"), "{}", f.reason);

    // the foreground operation was chosen (same trigger step), the pull-to-refresh one is unmatched
    let fg = row_of(
        &c,
        "mobile.android",
        "refresh_transactions",
        "app.foreground",
    );
    assert_eq!(fg[0].status, RowStatus::Same);
    let pull = row_of(
        &c,
        "mobile.android",
        "refresh_transactions",
        "ui.pull_to_refresh",
    );
    assert_eq!(pull[0].status, RowStatus::Added);
    assert_eq!(pull[0].note, Some(RowNote::UnmatchedOperation));
    assert_eq!(pull[0].confidence, Confidence::Ambiguous);
    // create_payment is still unique and equal
    assert!(
        c.rows
            .iter()
            .filter(|r| r.operation == "create_payment")
            .all(|r| r.status == RowStatus::Same && r.confidence == Confidence::Unique)
    );
}

#[test]
fn timestamps_skew_and_cross_source_interleaving_do_not_matter() {
    let good = run("good");
    let mut bad = run("bad");
    for e in &mut bad {
        // +1 day on every clock, as if recorded tomorrow
        e.ingest_time = e.ingest_time.replacen("2026-12-08", "2026-12-09", 1);
        e.source_time = e
            .source_time
            .take()
            .map(|t| t.replacen("2026-12-08", "2026-12-09", 1));
    }
    // backend events first: per-source order kept, cross-source order changed
    bad.sort_by_key(|e| e.source.kind != SourceKind::Backend);
    let reference = cmp(&good, &run("bad"));
    let c = cmp(&good, &bad);
    assert_eq!(
        label(&c, first_row(&c)),
        label(&reference, first_row(&reference))
    );
    assert_eq!(c.stats, reference.stats);
}

#[test]
fn identical_events_from_different_sources_are_not_cross_matched() {
    let mk = |src: &str, kind: &str, seq: u64| -> Event {
        crate::domain::event::decode_event(json!({
            "schema_version": 1, "run_id": "r", "source": {"id": src, "kind": kind}, "seq": seq,
            "ingest_time": "2026-12-08T09:00:00Z", "operation": "op", "step": "http.response",
            "payload": {"status": 200}
        }))
        .unwrap()
    };
    let b = vec![
        mk("mobile.android", "mobile", 1),
        mk("backend.api", "backend", 1),
    ];
    let c = vec![mk("mobile.android", "mobile", 1)];
    let res = cmp(&b, &c);
    let missing: Vec<_> = res
        .rows
        .iter()
        .filter(|r| r.status == RowStatus::Missing)
        .collect();
    assert_eq!(missing.len(), 1);
    assert_eq!(res.sources[missing[0].source].label, "backend.api");
    assert_eq!(b[missing[0].baseline.unwrap()].source.id, "backend.api");
    // missing data and nothing observed after it → unknown, not a guess
    let f = res.first_difference.unwrap();
    assert_eq!(f.kind, DifferenceKind::Unknown);
    assert_eq!(f.row, None);
}

#[test]
fn renamed_source_of_unique_kind_pairs_by_kind() {
    let good = run("good");
    let mut bad = run("good");
    for e in &mut bad {
        if e.source.id == "mobile.android" {
            e.source.id = "mobile.ios-sim".into();
        }
    }
    let c = cmp(&good, &bad);
    assert_eq!(c.verdict, Verdict::NoDifference);
    let s = c
        .sources
        .iter()
        .find(|s| s.matched_by == SourceMatch::Kind)
        .unwrap();
    assert_eq!(s.label, "mobile.android ↔ mobile.ios-sim");
}

#[test]
fn volatile_paths_are_configurable_and_business_values_are_kept() {
    // declaring the cache/list fields volatile hides the bug: proves the knob works
    let mut opts = CompareOptions::default();
    for p in [
        "**.after",
        "**.after_count",
        "**.before_count",
        "**.rows",
        "**.row_count",
    ] {
        opts.volatile.push(VolatilePath::parse(p).unwrap());
    }
    assert_eq!(
        compare(&run("good"), &run("bad"), &opts).verdict,
        Verdict::NoDifference
    );

    // a business value (transaction id) is never volatile by default
    let good = run("good");
    let mut other = run("good");
    let e = other
        .iter_mut()
        .find(|e| {
            e.source.id == "backend.api"
                && e.operation == "refresh_transactions"
                && e.step == "http.response"
        })
        .unwrap();
    e.payload["body"]["transactions"][0]["id"] = json!("tx_9999");
    let c = cmp(&good, &other);
    let r = first_row(&c);
    assert_eq!(
        label(&c, r),
        (
            "backend.api".into(),
            "refresh_transactions".into(),
            "http.response".into()
        )
    );
    assert_eq!(r.field_diffs[0].path, "payload.body.transactions[0].id");

    // without the default list, durations count
    let none = CompareOptions {
        volatile: Vec::new(),
        ..Default::default()
    };
    assert_eq!(
        compare(&good, &run("bad"), &none).verdict,
        Verdict::Difference
    );
    let c = compare(&good, &run("good-retry"), &none);
    assert!(c.rows.iter().any(|r| {
        r.field_diffs
            .iter()
            .any(|d| d.path == "payload.duration_ms")
    }));
}

#[test]
fn operation_only_in_candidate_is_reported() {
    let good = run("good");
    let bad: Vec<_> = good
        .iter()
        .filter(|e| e.operation != "app_lifecycle")
        .cloned()
        .collect();
    let c = cmp(&bad, &good);
    assert_eq!(c.verdict, Verdict::Difference);
    let r = first_row(&c);
    assert_eq!(
        (r.status, r.note),
        (RowStatus::Added, Some(RowNote::UnmatchedOperation))
    );
    assert_eq!(r.operation, "app_lifecycle");
}

#[test]
fn lost_line_in_malformed_run_is_reported_not_hidden() {
    // line 7 (mobile http.response of create_payment) did not parse
    let c = cmp(&run("good"), &run("bad-malformed-line"));
    let missing: Vec<_> = c
        .rows
        .iter()
        .filter(|r| r.status == RowStatus::Missing)
        .collect();
    assert_eq!(missing.len(), 1);
    assert_eq!(
        (missing[0].operation.as_str(), missing[0].step.as_str()),
        ("create_payment", "http.response")
    );
    let f = c.first_difference.unwrap();
    // mobile rows after the lost line match again, so cache.merge is observed,
    // but the loss earlier on the same source is carried as a caveat.
    assert_eq!(f.kind, DifferenceKind::Observed, "{}", f.reason);
    assert_eq!(c.rows[f.row.unwrap()].step, "cache.merge");
    let earlier: Vec<_> = f
        .earlier_incomplete_rows
        .iter()
        .map(|&i| c.rows[i].step.as_str())
        .collect();
    assert_eq!(earlier, ["http.response"]);
    assert!(f.reason.contains("may have gone unseen"), "{}", f.reason);
}

// ---- scale ------------------------------------------------------------------

#[test]
fn twenty_thousand_events_per_side() {
    let b = synthetic::run("baseline", SyntheticSpec::benchmark(1, None));
    // op 1950 is sequential (ops 1901 and 2001 are the overlapping ones)
    let c = synthetic::run("candidate", SyntheticSpec::benchmark(2, Some(1_950)));
    assert_eq!(b.len(), 20_000);
    let started = std::time::Instant::now();
    let res = cmp(&b, &c);
    let took = started.elapsed();
    eprintln!("compare 20k×20k (debug build): {took:?}");
    assert_eq!(res.verdict, Verdict::Difference);
    let r = first_row(&res);
    assert_eq!(r.step, "cache.merge");
    assert_eq!(
        b[r.baseline.unwrap()].payload["after"]["items"][0]["id"],
        "item_1950_0"
    );
    assert_eq!(
        res.stats.changed, 2,
        "cache.merge + render.list of the bug op only"
    );
    // overlapping ops are ambiguous, everything else is not
    assert!(res.stats.ambiguous > 0);
    assert!(res.stats.ambiguous <= 25 * 2 * synthetic::EVENTS_PER_OP);
    assert_eq!(
        res.first_difference.unwrap().confidence,
        Confidence::Inferred
    );
}

#[test]
fn bug_inside_an_overlapping_pair_is_found_but_ambiguous() {
    let b = synthetic::run("baseline", SyntheticSpec::benchmark(1, None));
    // ops 1900 and 1901 share a name and overlap
    let c = synthetic::run("candidate", SyntheticSpec::benchmark(2, Some(1_900)));
    let res = cmp(&b, &c);
    let f = res.first_difference.as_ref().unwrap();
    assert_eq!(res.rows[f.row.unwrap()].step, "cache.merge");
    assert_eq!(f.confidence, Confidence::Ambiguous);
    assert_eq!(f.alternatives.len(), 2);
}

#[test]
fn twenty_thousand_good_vs_good_is_clean() {
    let b = synthetic::run("baseline", SyntheticSpec::benchmark(1, None));
    let c = synthetic::run("candidate", SyntheticSpec::benchmark(9, None));
    let res = cmp(&b, &c);
    assert_eq!(res.verdict, Verdict::NoDifference);
}

/// Regression (stage 12, seen with the ledger demo on the iOS Simulator):
/// the backend echoed the request id in its JSON body, the app logged the
/// body, and the comparison reported that random id as the first
/// difference instead of the cache merge.
#[test]
fn correlation_ids_echoed_in_payloads_are_volatile() {
    let mut good = run("good");
    let mut bad = run("good");
    for (side, rid) in [(&mut good, "req_aaaa"), (&mut bad, "req_bbbb")] {
        for e in side.iter_mut() {
            if e.step == "http.response" {
                e.payload
                    .insert("body_request_id".into(), Value::String("same".into()));
                e.payload.insert(
                    "echo".into(),
                    serde_json::json!({"request_id": rid, "trace_id": rid, "operation_id": rid}),
                );
            }
        }
    }
    let c = cmp(&good, &bad);
    assert!(
        c.first_difference.is_none(),
        "ids in payloads are not differences: {:?}",
        c.first_difference.as_ref().map(|f| &f.reason)
    );
    // a business field with the same shape still counts
    for e in bad.iter_mut().filter(|e| e.step == "http.response") {
        e.payload
            .insert("body_request_id".into(), Value::String("other".into()));
    }
    assert!(cmp(&good, &bad).first_difference.is_some());
}
