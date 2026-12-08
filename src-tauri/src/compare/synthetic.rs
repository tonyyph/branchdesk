//! Deterministic large runs for compare tests and the 20k-event benchmark.
//! Same shape as the sample fixture: every operation emits 8 events across
//! `mobile.android` and `backend.api`. All data is synthetic.

use serde_json::{Map, Value, json};

use crate::domain::event::{Correlation, Event, Quality, SourceKind, SourceRef};

pub const EVENTS_PER_OP: usize = 8;
const NAMES: &[&str] = &[
    "refresh_transactions",
    "load_profile",
    "load_feed",
    "sync_settings",
    "fetch_balance",
];

#[derive(Debug, Clone, Copy)]
pub struct SyntheticSpec {
    pub ops: usize,
    /// Every `overlap_every`-th op runs in parallel with the next one, which
    /// gets the same operation name (0 = never).
    pub overlap_every: usize,
    /// The bug: `cache.merge` of this op keeps one extra row (pass `None` for a good run).
    pub bug_at: Option<usize>,
    /// Changes every random ID and the clock offset.
    pub seed: u64,
}

impl SyntheticSpec {
    /// The fixed benchmark workload: 2 500 ops × 8 = 20 000 events per run.
    pub fn benchmark(seed: u64, bug_at: Option<usize>) -> Self {
        Self {
            ops: 2_500,
            overlap_every: 100,
            bug_at,
            seed,
        }
    }
}

fn hex(seed: u64, n: u64) -> String {
    // splitmix64: deterministic, no dependency
    let mut z = seed
        .wrapping_add(n.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    format!("{:08x}", (z ^ (z >> 31)) as u32)
}

fn ts(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = ((s / 3600) % 24, (s / 60) % 60, s % 60);
    let day = 8 + s / 86_400;
    format!("2026-12-{day:02}T{h:02}:{m:02}:{sec:02}.{:03}Z", ms % 1000)
}

pub fn run(run_id: &str, spec: SyntheticSpec) -> Vec<Event> {
    let mobile = SourceRef {
        id: "mobile.android".into(),
        kind: SourceKind::Mobile,
    };
    let backend = SourceRef {
        id: "backend.api".into(),
        kind: SourceKind::Backend,
    };
    // (sort key, source, operation, step, correlation, payload)
    let mut raw: Vec<(u64, bool, String, &str, Correlation, Value)> = Vec::new();
    let clock = (spec.seed % 7) * 3_600_000;
    let mut t = 0u64;
    let mut prev_start = 0u64;
    let mut name_of = vec![""; spec.ops];
    for i in 0..spec.ops {
        name_of[i] = if spec.overlap_every > 0 && i > 0 && (i - 1) % spec.overlap_every == 0 {
            name_of[i - 1]
        } else {
            NAMES[i % NAMES.len()]
        };
    }
    for (i, &name) in name_of.iter().enumerate() {
        let parallel_with_prev =
            spec.overlap_every > 0 && i > 0 && (i - 1) % spec.overlap_every == 0;
        // overlap: start while the previous op is still waiting for its response
        let start = if parallel_with_prev {
            prev_start + 30
        } else {
            t
        };
        prev_start = start;
        let op = format!("op_{}", hex(spec.seed, i as u64 * 2));
        let req = format!("req_{}", hex(spec.seed, i as u64 * 2 + 1));
        let c_op = Correlation {
            operation_id: Some(op.clone()),
            ..Default::default()
        };
        let c_req = Correlation {
            operation_id: Some(op.clone()),
            request_id: Some(req.clone()),
            ..Default::default()
        };
        let items: Vec<Value> = (0..3)
            .map(|k| json!({"id": format!("item_{i}_{k}"), "v": (i * 7 + k) % 13}))
            .collect();
        let extra = spec.bug_at == Some(i);
        let mut after = items.clone();
        if extra {
            after.push(items[0].clone());
        }
        let d = 10 + (spec.seed + i as u64) % 40;
        let steps: [(u64, bool, &str, Correlation, Value); EVENTS_PER_OP] = [
            (0, true, "ui.trigger", c_op.clone(), json!({"screen": name})),
            (
                5,
                true,
                "http.request",
                c_req.clone(),
                json!({"method": "GET", "route": format!("/v1/{name}"), "attempt": 1}),
            ),
            (
                20,
                false,
                "http.received",
                c_req.clone(),
                json!({"route": format!("/v1/{name}")}),
            ),
            (
                25,
                false,
                "db.query",
                c_req.clone(),
                json!({"query": format!("{name}.list"), "row_count": 3, "duration_ms": d}),
            ),
            (
                30,
                false,
                "http.response",
                c_req.clone(),
                json!({"status": 200, "body": {"items": items}}),
            ),
            (
                40 + d,
                true,
                "http.response",
                c_req.clone(),
                json!({"status": 200, "duration_ms": d, "item_count": 3}),
            ),
            (
                45 + d,
                true,
                "cache.merge",
                c_op.clone(),
                json!({"after_count": after.len(), "after": {"items": after}}),
            ),
            (
                60 + d,
                true,
                "render.list",
                c_op.clone(),
                json!({"row_count": after.len(), "render_ms": d / 3}),
            ),
        ];
        for (dt, is_mobile, step, corr, payload) in steps {
            raw.push((start + dt, is_mobile, name.to_owned(), step, corr, payload));
        }
        t = t.max(start + 200);
    }
    raw.sort_by_key(|r| r.0);
    let (mut sm, mut sb) = (0u64, 0u64);
    raw.into_iter()
        .map(|(at, is_mobile, operation, step, correlation, payload)| {
            let seq = if is_mobile {
                sm += 1;
                sm
            } else {
                sb += 1;
                sb
            };
            let payload: Map<String, Value> = match payload {
                Value::Object(m) => m,
                _ => unreachable!(),
            };
            Event {
                schema_version: 1,
                run_id: run_id.to_owned(),
                source: if is_mobile {
                    mobile.clone()
                } else {
                    backend.clone()
                },
                seq,
                source_time: Some(ts(clock + at + if is_mobile { 0 } else { 1_250 })),
                ingest_time: ts(clock + at + 3),
                operation,
                step: step.to_owned(),
                correlation,
                payload,
                quality: Quality::default(),
            }
        })
        .collect()
}
