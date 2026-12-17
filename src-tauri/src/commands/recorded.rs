//! Comparing recorded live runs (iOS Simulator, Android, backend…) with the
//! same engine and the same Compare screen as the sample.
//!
//! A recording holds the sanitized live items. Lines that carry an
//! `operation` and a `step` (JSON events, any platform) become v1 events;
//! everything else is counted and left out. A gap in the capture (device
//! gone, lines dropped) marks the next event, so the engine treats that
//! interval as incomplete instead of a difference.

use std::path::Path;

use serde_json::{Map, Value};

use super::capture::CaptureHost;
use super::dto::{self, CommandError};
use super::workspace::StoreState;
use crate::compare::{CompareOptions, compare};
use crate::domain::event::{Correlation, Event, Gap, Quality, SourceKind, SourceRef};
use crate::storage::{Run, Store};

/// Events read from a recording (and what was left out).
pub struct RecordedRun {
    pub run: Run,
    pub events: Vec<Event>,
    pub skipped_lines: usize,
}

fn source_kind(k: &str) -> SourceKind {
    match k {
        "mobile" => SourceKind::Mobile,
        "backend" => SourceKind::Backend,
        _ => SourceKind::Tool,
    }
}

pub fn rfc3339(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

const ENVELOPE: &[&str] = &[
    "schema_version",
    "run_id",
    "source",
    "seq",
    "source_time",
    "ingest_time",
    "operation",
    "step",
    "correlation",
    "quality",
];

/// One recorded item (a JSON line of the recording) → event, if it is one.
fn to_event(
    run_id: &str,
    source: &SourceRef,
    seq: u64,
    item: &Value,
    gap: &mut Option<Gap>,
) -> Option<Event> {
    let s = |k: &str| item.get(k).and_then(Value::as_str);
    if s("kind") == Some("gap") {
        let text = s("text").unwrap_or("gap in the capture").to_owned();
        *gap = Some(match gap.take() {
            Some(g) => Gap {
                reason: format!("{}; {text}", g.reason),
                dropped_events: g.dropped_events,
            },
            None => Gap {
                reason: text,
                dropped_events: None,
            },
        });
        return None;
    }
    if s("kind") != Some("line") {
        return None;
    }
    let (operation, step) = (s("operation")?, s("step")?);
    let body: Value = serde_json::from_str(s("text")?).ok()?;
    let obj = body.as_object()?;
    let payload: Map<String, Value> = match obj.get("payload") {
        Some(Value::Object(p)) => p.clone(),
        _ => obj
            .iter()
            .filter(|(k, _)| !ENVELOPE.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    };
    let c = obj.get("correlation");
    let cs = |k: &str| {
        c.and_then(|c| c.get(k))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let correlation = Correlation {
        operation_id: cs("operation_id"),
        request_id: cs("request_id").or_else(|| s("request_id").map(str::to_owned)),
        trace_id: cs("trace_id"),
        span_id: cs("span_id"),
        parent_span_id: cs("parent_span_id"),
    };
    let at = item.get("at_ms").and_then(Value::as_i64).unwrap_or(0);
    let device = item
        .get("log")
        .and_then(|l| l.get("device_ms"))
        .and_then(Value::as_i64);
    Some(Event {
        schema_version: 1,
        run_id: run_id.to_owned(),
        source: source.clone(),
        seq,
        source_time: device.map(rfc3339),
        ingest_time: rfc3339(at),
        operation: operation.to_owned(),
        step: step.to_owned(),
        correlation,
        payload,
        quality: Quality {
            gap: gap.take(),
            truncated_fields: if item.get("truncated").and_then(Value::as_bool) == Some(true) {
                vec!["$".into()]
            } else {
                vec![]
            },
        },
    })
}

pub fn read_recorded(
    store: &mut Store,
    data_dir: &Path,
    run_id: &str,
) -> Result<RecordedRun, CommandError> {
    let run = store.run(run_id)?;
    let not_comparable = |why: &str| CommandError {
        code: "run_not_comparable",
        message: format!("{} cannot be compared: {why}", run.label),
    };
    if run.origin.get("kind").and_then(Value::as_str) == Some("import") {
        let events = super::imports::imported_events(data_dir, run_id)?;
        return Ok(RecordedRun {
            run,
            events,
            skipped_lines: 0,
        });
    }
    if run.origin.get("kind").and_then(Value::as_str) != Some("capture") {
        return Err(not_comparable(
            "it is not a recorded live run or an imported file",
        ));
    }
    if run.persistence != "recorded" {
        return Err(not_comparable("it was not recorded to disk"));
    }
    let path = data_dir.join("captures").join(format!("{run_id}.jsonl"));
    let text = std::fs::read_to_string(&path)
        .map_err(|e| not_comparable(&format!("its recording cannot be read ({e})")))?;
    let src = run
        .sources
        .first()
        .ok_or_else(|| not_comparable("it has no source"))?;
    let source = SourceRef {
        id: src.source_id.clone(),
        kind: source_kind(&src.kind),
    };
    let mut events = Vec::new();
    let mut skipped = 0usize;
    let mut gap = None;
    for line in text.lines() {
        let Ok(item) = serde_json::from_str::<Value>(line) else {
            skipped += 1;
            continue;
        };
        match to_event(run_id, &source, events.len() as u64, &item, &mut gap) {
            Some(e) => events.push(e),
            None => {
                if item.get("kind").and_then(Value::as_str) == Some("line") {
                    skipped += 1;
                }
            }
        }
    }
    Ok(RecordedRun {
        run,
        events,
        skipped_lines: skipped,
    })
}

pub fn compare_recorded(
    store: &mut Store,
    data_dir: &Path,
    baseline: &str,
    candidate: &str,
) -> Result<dto::CompareDto, CommandError> {
    compare_recorded_with(store, data_dir, baseline, candidate, None)
}

/// As `compare_recorded`; with a cache, large runs are sent without payloads
/// and their events are kept in the cache for `compare_row_events`.
pub fn compare_recorded_with(
    store: &mut Store,
    data_dir: &Path,
    baseline: &str,
    candidate: &str,
    cache: Option<&super::compare_cache::CompareCache>,
) -> Result<dto::CompareDto, CommandError> {
    if baseline == candidate {
        return Err(CommandError {
            code: "invalid",
            message: "choose two different runs".into(),
        });
    }
    let b = read_recorded(store, data_dir, baseline)?;
    let c = read_recorded(store, data_dir, candidate)?;
    let mut warnings = Vec::new();
    for (role, r) in [("baseline", &b), ("candidate", &c)] {
        if r.events.is_empty() {
            warnings.push(format!(
                "{role} {:?} has no events (lines with an operation and a step); nothing to compare on that side",
                r.run.label
            ));
        }
        if r.skipped_lines > 0 {
            warnings.push(format!(
                "{role} {:?}: {} line(s) are not events (no operation/step) and were left out",
                r.run.label, r.skipped_lines
            ));
        }
    }
    let opts = CompareOptions::default();
    let result = compare(&b.events, &c.events, &opts);
    let run_dto = |r: &RecordedRun| dto::CompareRunDto {
        run_id: r.run.id.clone(),
        label: r.run.label.clone(),
        event_count: r.events.len(),
        parse_error_count: 0,
    };
    let payloads_key = cache
        .filter(|_| super::compare_cache::CompareCache::should_page(&b.events, &c.events))
        .map(|k| k.next_key());
    let dto = dto::compare_dto(
        dto::CompareInputs {
            sample_id: "recorded",
            baseline: run_dto(&b),
            candidate: run_dto(&c),
            baseline_events: &b.events,
            candidate_events: &c.events,
            volatile_fields: vec![],
            warnings,
            payloads_key,
        },
        &result,
    );
    if let Some(cache) = cache {
        let rows = result
            .rows
            .iter()
            .map(|r| (r.baseline, r.candidate))
            .collect();
        cache.put(&dto, rows, b.events, c.events);
    }
    Ok(dto)
}

#[tauri::command]
pub async fn compare_recorded_runs(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, CaptureHost>,
    cache: tauri::State<'_, super::compare_cache::CompareCache>,
    baseline_run_id: String,
    candidate_run_id: String,
) -> Result<dto::CompareDto, CommandError> {
    store.with(|s| {
        compare_recorded_with(
            s,
            &host.data_dir,
            &baseline_run_id,
            &candidate_run_id,
            Some(&cache),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_rfc3339_utc() {
        assert_eq!(rfc3339(1_796_810_130_613), "2026-12-09T09:55:30.613Z");
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(rfc3339(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn recorded_items_become_events_and_gaps_mark_the_next_one() {
        let src = SourceRef {
            id: "ios:EB89737D".into(),
            kind: SourceKind::Mobile,
        };
        let mut gap = None;
        let line = |text: &str, op: Option<&str>| {
            serde_json::json!({"seq": 1, "generation": 1, "at_ms": 1_796_810_130_613i64, "kind": "line", "text": text,
                "operation": op, "step": op.map(|_| "http.request"), "log": {"device_ms": 1_796_810_130_600i64, "pid": 1, "tid": 1, "level": "N", "tag": "x"}})
        };
        let e = to_event("run_1", &src, 0, &line(r#"{"operation":"sync","step":"http.request","correlation":{"request_id":"req_1"},"payload":{"n":1}}"#, Some("sync")), &mut gap).unwrap();
        assert_eq!(
            (
                e.operation.as_str(),
                e.correlation.request_id.as_deref(),
                e.payload.get("n")
            ),
            ("sync", Some("req_1"), Some(&serde_json::json!(1)))
        );
        assert_eq!(e.source_time.as_deref(), Some("2026-12-09T09:55:30.600Z"));
        assert_eq!(e.ingest_time, "2026-12-09T09:55:30.613Z");
        // no payload object: the non-envelope fields are the payload
        let e = to_event(
            "run_1",
            &src,
            1,
            &line(
                r#"{"operation":"sync","step":"x","total":2,"request_id":"r2"}"#,
                Some("sync"),
            ),
            &mut gap,
        )
        .unwrap();
        assert_eq!(
            e.payload.keys().collect::<Vec<_>>(),
            ["request_id", "total"]
        );
        assert!(to_event("run_1", &src, 2, &line("plain text", None), &mut gap).is_none());
        let g = serde_json::json!({"kind": "gap", "text": "The source ended (exit code 137). Reconnecting (attempt 1)."});
        assert!(to_event("run_1", &src, 2, &g, &mut gap).is_none());
        let e = to_event(
            "run_1",
            &src,
            2,
            &line(r#"{"operation":"sync","step":"x"}"#, Some("sync")),
            &mut gap,
        )
        .unwrap();
        assert!(
            e.quality
                .gap
                .as_ref()
                .unwrap()
                .reason
                .starts_with("The source ended")
        );
        let e = to_event(
            "run_1",
            &src,
            3,
            &line(r#"{"operation":"sync","step":"x"}"#, Some("sync")),
            &mut gap,
        )
        .unwrap();
        assert!(e.quality.gap.is_none(), "only the next event");
    }
}
