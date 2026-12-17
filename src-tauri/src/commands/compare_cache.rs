//! Compares of large runs are sent to the WebView without payloads (release
//! gate B3): the row list, statuses, field diffs, correlation and times stay
//! inline, so the timeline, Jump to first difference, keyboard, search,
//! filters and pins work as before; the two payloads of a row are fetched
//! when the row is selected (`compare_row_events`). Rust keeps the aligned
//! events of the last few compares here. Pins and exports never use this
//! cache: they recompute from the store.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::CommandError;
use super::dto::{CompareDto, DTO_VERSION, EventDto, event_dto};
use crate::domain::event::Event;

/// Below this many events (both sides together) payloads stay inline: the
/// samples and everyday runs keep one round trip, as before.
pub const INLINE_PAYLOAD_EVENTS: usize = 4_000;
/// Compares kept for payload lookups (the current one and a couple of recent ones).
pub const KEEP: usize = 3;

struct Entry {
    key: String,
    baseline: Vec<Event>,
    candidate: Vec<Event>,
    /// row → (baseline event index, candidate event index)
    rows: Vec<(Option<usize>, Option<usize>)>,
}

#[derive(Default)]
pub struct CompareCache {
    inner: Mutex<(u64, VecDeque<Arc<Entry>>)>,
}

#[derive(Debug, Serialize)]
pub struct RowEventsDto {
    pub dto_version: u32,
    pub row: usize,
    /// The full events of the row (times, ids, quality, payload).
    pub baseline: Option<EventDto>,
    pub candidate: Option<EventDto>,
}

impl CompareCache {
    /// Whether a compare of these runs should leave payloads out.
    pub fn should_page(baseline: &[Event], candidate: &[Event]) -> bool {
        baseline.len() + candidate.len() > INLINE_PAYLOAD_EVENTS
    }

    /// A fresh key for a compare about to be built.
    pub fn next_key(&self) -> String {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.0 += 1;
        format!("cmp_{}", g.0)
    }

    /// Keeps the events behind `dto` under `dto.payloads_key`; drops the oldest beyond `KEEP`.
    /// `rows`: each row's (baseline, candidate) event index, from the comparison.
    pub fn put(
        &self,
        dto: &CompareDto,
        rows: Vec<(Option<usize>, Option<usize>)>,
        baseline: Vec<Event>,
        candidate: Vec<Event>,
    ) {
        let Some(key) = dto.payloads_key.clone() else {
            return;
        };
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.1.push_back(Arc::new(Entry {
            key,
            baseline,
            candidate,
            rows,
        }));
        while g.1.len() > KEEP {
            g.1.pop_front();
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).1.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The payloads of one row of a kept compare. `stale_compare` when the
    /// compare has been replaced by newer ones (the WebView compares again).
    pub fn row_events(&self, key: &str, row: usize) -> Result<RowEventsDto, CommandError> {
        let entry = {
            let g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            g.1.iter().find(|e| e.key == key).cloned()
        };
        let Some(e) = entry else {
            return Err(CommandError {
                code: "stale_compare",
                message: "this compare is no longer kept; compare the runs again".into(),
            });
        };
        let Some(&(b, c)) = e.rows.get(row) else {
            return Err(CommandError {
                code: "invalid",
                message: format!("row {row} is not in this compare"),
            });
        };
        Ok(RowEventsDto {
            dto_version: DTO_VERSION,
            row,
            baseline: b
                .filter(|&i| i < e.baseline.len())
                .map(|i| event_dto(&e.baseline, i, true)),
            candidate: c
                .filter(|&i| i < e.candidate.len())
                .map(|i| event_dto(&e.candidate, i, true)),
        })
    }
}

#[tauri::command]
pub async fn compare_row_events(
    cache: tauri::State<'_, CompareCache>,
    payloads_key: String,
    row: usize,
) -> Result<RowEventsDto, CommandError> {
    cache.row_events(&payloads_key, row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::dto::{CompareInputs, CompareRunDto, compare_dto};
    use crate::compare::synthetic::{self, SyntheticSpec};
    use crate::compare::{CompareOptions, compare};

    fn dto(cache: &CompareCache, b: &[Event], c: &[Event]) -> CompareDto {
        let run = |id: &str, n: usize| CompareRunDto {
            run_id: id.into(),
            label: id.into(),
            event_count: n,
            parse_error_count: 0,
        };
        let r = compare(b, c, &CompareOptions::default());
        let key = CompareCache::should_page(b, c).then(|| cache.next_key());
        let d = compare_dto(
            CompareInputs {
                sample_id: "recorded",
                baseline: run("b", b.len()),
                candidate: run("c", c.len()),
                baseline_events: b,
                candidate_events: c,
                volatile_fields: vec![],
                warnings: vec![],
                payloads_key: key,
            },
            &r,
        );
        let rows = r.rows.iter().map(|x| (x.baseline, x.candidate)).collect();
        cache.put(&d, rows, b.to_vec(), c.to_vec());
        d
    }

    fn r_len(b: &[Event], c: &[Event]) -> usize {
        compare(b, c, &CompareOptions::default()).rows.len()
    }

    #[test]
    fn large_compares_leave_payloads_out_and_serve_them_by_row() {
        let cache = CompareCache::default();
        let b = synthetic::run("b", SyntheticSpec::benchmark(7, None));
        let c = synthetic::run("c", SyntheticSpec::benchmark(7, Some(1200)));
        let d = dto(&cache, &b, &c);
        let key = d.payloads_key.clone().expect("20k events are paged");
        assert!(d.rows.is_empty());
        let compact = d.rows_compact.as_ref().unwrap();
        let n = compact.cols.len() / crate::commands::dto::COMPACT_ROW_COLS;
        assert_eq!(n, r_len(&b, &c));
        // every row's events are the ones the row was built from
        for i in (0..n).step_by(997) {
            let col = &compact.cols[i * crate::commands::dto::COMPACT_ROW_COLS..];
            let got = cache.row_events(&key, i).unwrap();
            let bi = (col[8] >= 0).then(|| col[8] as usize);
            let ci = (col[9] >= 0).then(|| col[9] as usize);
            assert_eq!(got.baseline.as_ref().map(|e| e.index), bi);
            assert_eq!(got.candidate.as_ref().map(|e| e.index), ci);
            assert_eq!(
                got.baseline.and_then(|e| e.payload).as_ref(),
                bi.map(|i| &b[i].payload)
            );
            assert_eq!(
                got.candidate.and_then(|e| e.payload).as_ref(),
                ci.map(|i| &c[i].payload)
            );
        }
        // the first difference keeps its field diffs
        let first = d.first_difference.as_ref().unwrap().row.unwrap();
        assert!(
            compact
                .diffs
                .iter()
                .any(|(row, f)| *row == first && !f.is_empty())
        );
        assert_eq!(cache.row_events(&key, n).unwrap_err().code, "invalid");
    }

    #[test]
    fn small_compares_stay_inline_and_old_keys_go_stale() {
        let cache = CompareCache::default();
        let small = synthetic::run(
            "s",
            SyntheticSpec {
                ops: 20,
                ..SyntheticSpec::benchmark(1, None)
            },
        );
        let d = dto(&cache, &small, &small);
        assert!(d.payloads_key.is_none());
        assert!(
            d.rows
                .iter()
                .all(|r| r.baseline.as_ref().is_some_and(|e| e.payload.is_some()))
        );
        assert!(cache.is_empty(), "inline compares keep nothing");

        let b = synthetic::run("b", SyntheticSpec::benchmark(3, None));
        let first = dto(&cache, &b, &b).payloads_key.unwrap();
        for _ in 0..KEEP {
            dto(&cache, &b, &b);
        }
        assert_eq!(cache.len(), KEEP, "bounded");
        assert_eq!(
            cache.row_events(&first, 0).unwrap_err().code,
            "stale_compare"
        );
    }
}
