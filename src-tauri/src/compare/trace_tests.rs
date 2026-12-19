//! Release gate B: fixtures/trace-correlation/v1 against its hand-written
//! expectations (expected/compare.json). Parallel requests answered out of
//! order, a retry, missing request ids, a reconnect that restarts `seq`, and
//! clocks in mixed offsets.

use serde_json::Value;

use super::*;
use crate::domain::run::{run_stats, seq_segments};
use crate::sources::jsonl::{ParseLimits, parse_jsonl};

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fixtures/trace-correlation/v1"
);

fn load(name: &str) -> Vec<Event> {
    let f = std::fs::File::open(format!("{DIR}/runs/{name}.jsonl")).unwrap();
    let p = parse_jsonl(
        std::io::BufReader::new(f),
        ParseLimits::default(),
        Some(name),
    )
    .unwrap();
    assert!(p.errors.is_empty(), "{name}: {:?}", p.errors);
    p.events
}

fn expected() -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{DIR}/expected/compare.json")).unwrap())
        .unwrap()
}

fn cmp(b: &str, c: &str) -> (Comparison, Vec<Event>, Vec<Event>) {
    let (eb, ec) = (load(b), load(c));
    let r = compare(&eb, &ec, &CompareOptions::default());
    (r, eb, ec)
}

/// [source, operation, step, path, baseline, candidate] of every changed row.
fn changed(c: &Comparison) -> Vec<Value> {
    let mut out = Vec::new();
    for r in c.rows.iter().filter(|r| r.status == RowStatus::Changed) {
        for d in &r.field_diffs {
            out.push(serde_json::json!([
                c.sources[r.source].label,
                r.operation,
                r.step,
                d.path,
                d.baseline,
                d.candidate
            ]));
        }
    }
    out
}

fn verdict(c: &Comparison) -> &'static str {
    match c.verdict {
        Verdict::NoDifference => "no_difference",
        Verdict::NoBusinessDifference => "no_business_difference",
        Verdict::Difference => "difference",
    }
}

fn path_of(events: &[Event], i: Option<usize>) -> Option<String> {
    // the path of the request an event belongs to, from the run's request event
    let e = &events[i?];
    let rid = e.correlation.request_id.as_deref()?;
    events
        .iter()
        .find(|x| x.correlation.request_id.as_deref() == Some(rid) && x.step == "http.request")
        .and_then(|x| x.payload.get("path"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[test]
fn responses_out_of_order_pair_by_request() {
    let want = &expected()["base_vs_reversed"];
    let (c, eb, ec) = cmp("base", "reversed");
    assert_eq!(verdict(&c), want["verdict"]);
    assert_eq!(Value::from(changed(&c)), want["changed_rows"]);
    for r in c.rows.iter().filter(|r| r.step == "http.response") {
        assert_eq!(
            path_of(&eb, r.baseline),
            path_of(&ec, r.candidate),
            "paired across requests"
        );
        assert_eq!(r.confidence, Confidence::Inferred);
    }
}

#[test]
fn the_real_change_is_found_on_the_right_request_only() {
    let want = &expected()["base_vs_reversed_bug"];
    let (c, eb, ec) = cmp("base", "reversed-bug");
    assert_eq!(verdict(&c), want["verdict"]);
    assert_eq!(Value::from(changed(&c)), want["changed_rows"]);
    let first = &c.rows[c.first_difference.as_ref().unwrap().row.unwrap()];
    assert_eq!(
        serde_json::json!([c.sources[first.source].label, first.operation, first.step]),
        want["first_difference"]
    );
    assert_eq!(path_of(&eb, first.baseline).as_deref(), Some("/profile"));
    assert_eq!(path_of(&ec, first.candidate).as_deref(), Some("/profile"));
}

#[test]
fn a_retried_call_pairs_with_its_own_request() {
    let want = &expected()["base_vs_retry"];
    let (c, eb, ec) = cmp("base", "retry");
    assert_eq!(Value::from(changed(&c)), want["changed_rows"]);
    for r in c.rows.iter().filter(|r| r.step == "http.response") {
        assert_eq!(path_of(&eb, r.baseline), path_of(&ec, r.candidate), "{r:?}");
    }
    let extra: Vec<_> = c
        .rows
        .iter()
        .filter(|r| r.step == "http.request" && r.baseline.is_none())
        .collect();
    assert_eq!(extra.len(), 1, "one extra request row: {:?}", c.rows);
    assert_eq!(path_of(&ec, extra[0].candidate).as_deref(), Some("/cart"));
}

#[test]
fn without_request_ids_a_swapped_order_is_ambiguous() {
    let want = &expected()["noreq_base_vs_noreq_reversed"];
    let (c, _, _) = cmp("noreq-base", "noreq-reversed");
    let conf: Vec<_> = c
        .rows
        .iter()
        .filter(|r| r.step == "http.response")
        .map(|r| r.confidence)
        .collect();
    assert_eq!(conf.len(), 2);
    assert_eq!(want["response_confidence"], "ambiguous");
    assert!(conf.iter().all(|&x| x == Confidence::Ambiguous), "{conf:?}");
    // the same runs in the same order: nothing ambiguous
    let (same, _, _) = cmp("noreq-base", "noreq-base");
    assert!(
        same.rows
            .iter()
            .all(|r| r.confidence != Confidence::Ambiguous)
    );
}

#[test]
fn a_reconnect_restarting_seq_keeps_later_events_later() {
    let want = &expected()["base_vs_reconnect"];
    let (c, eb, ec) = cmp("base", "reconnect");
    assert_eq!(
        Value::from(changed(&c)),
        want["changed_rows"],
        "{:?}",
        c.rows
    );
    assert_eq!(verdict(&c), want["verdict"]);
    for r in c.rows.iter().filter(|r| r.step == "http.response") {
        assert_eq!(path_of(&eb, r.baseline), path_of(&ec, r.candidate));
    }
    assert_eq!(run_stats(&ec).gap_count, 1);
    let stats = run_stats(&ec);
    assert_eq!(
        stats.seq_regressions as u64,
        expected()["reconnect_stats"]["seq_regressions"]
    );
    assert_eq!(
        stats.seq_resets as u64,
        expected()["reconnect_stats"]["seq_resets"]
    );
    assert_eq!(seq_segments(&ec), vec![0, 0, 0, 0, 0, 1]);
}

#[test]
fn seq_going_back_without_a_marker_is_counted_and_starts_a_segment() {
    let mut ev = load("base");
    ev[3].seq = 1; // a replayed line: seq 1 again, no gap marker
    let s = run_stats(&ev);
    assert_eq!((s.seq_regressions, s.seq_resets), (1, 0));
    assert_eq!(seq_segments(&ev), vec![0, 0, 0, 1, 1, 1]);
    // two sources keep their own counters: interleaving is not a regression
    let o = load("offsets");
    let s = run_stats(&o);
    assert_eq!((s.seq_regressions, s.seq_resets), (0, 0));
}

#[test]
fn ingest_times_are_compared_as_instants() {
    let want = &expected()["offsets_stats"];
    let s = run_stats(&load("offsets"));
    assert_eq!(
        s.first_ingest_time.as_deref(),
        want["first_ingest_time"].as_str()
    );
    assert_eq!(
        s.last_ingest_time.as_deref(),
        want["last_ingest_time"].as_str()
    );
    // equal instants written two ways: the first in the file is kept
    let mut ev = load("base");
    ev[0].ingest_time = "2026-12-10T15:00:01.000+07:00".into();
    ev[1].ingest_time = "2026-12-10T08:00:01.000Z".into();
    assert_eq!(
        run_stats(&ev).first_ingest_time.as_deref(),
        Some("2026-12-10T15:00:01.000+07:00")
    );
    // backend lines first in the file, other offsets: same comparison as the base run
    let (c, _, _) = cmp("base", "offsets");
    assert!(changed(&c).is_empty(), "{:?}", changed(&c));
}

#[test]
fn a_capture_gap_on_a_paired_event_is_noted_and_bounds_the_difference() {
    let eb = load("base");
    let mut ec = eb.clone();
    let gap = || {
        serde_json::from_value::<crate::domain::event::Gap>(
            serde_json::json!({"reason": "reconnect", "dropped_events": 3}),
        )
        .unwrap()
    };
    // a paired event that is equal but follows lost events
    ec[1].quality.gap = Some(gap());
    let same = compare(&eb, &ec, &CompareOptions::default());
    let row = same
        .rows
        .iter()
        .find(|r| r.candidate == Some(1))
        .expect("paired row");
    assert_eq!(
        (row.status, row.note),
        (RowStatus::Same, Some(RowNote::CaptureGap))
    );
    assert!(row.baseline.is_some());
    assert_eq!(
        verdict(&same),
        "no_difference",
        "a gap alone is not a difference"
    );

    // the same gap on an event whose payload differs: still a difference,
    // but bounded, because it may have started in what was lost
    let last = ec.len() - 1;
    ec[1].quality.gap = None;
    ec[last].quality.gap = Some(gap());
    ec[last]
        .payload
        .insert("changed_for_test".into(), serde_json::json!(true));
    let c = compare(&eb, &ec, &CompareOptions::default());
    let f = c.first_difference.as_ref().expect("a difference");
    let at = f.row.expect("an observed row");
    let r = &c.rows[at];
    assert_eq!(r.candidate, Some(last));
    assert_eq!(
        (r.status, r.note),
        (RowStatus::Changed, Some(RowNote::CaptureGap))
    );
    assert!(r.significant);
    assert_eq!(f.kind, DifferenceKind::Bounded, "{}", f.reason);
    assert!(f.incomplete_rows.contains(&at));
    assert!(
        f.reason.contains("a capture gap just before"),
        "{}",
        f.reason
    );
}
