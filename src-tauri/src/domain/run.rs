//! Metadata derived from the events of one run. Pure.

use std::collections::{BTreeMap, BTreeSet};

use super::event::{Event, SourceKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStats {
    pub event_count: usize,
    pub sources: Vec<SourceStats>,
    pub operations: Vec<OperationStats>,
    /// Events whose `quality.gap` is set: known capture loss.
    pub gap_count: usize,
    pub first_ingest_time: Option<String>,
    pub last_ingest_time: Option<String>,
    /// Places where `seq` did not strictly increase within a source and no
    /// reconnect marker (`quality.gap`) explains it: a replay or a broken
    /// producer. Events are kept; they start a new segment (`seq_segments`).
    pub seq_regressions: usize,
    /// Reconnects: a `quality.gap` event that starts a new `seq` segment.
    pub seq_resets: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStats {
    pub id: String,
    pub kind: SourceKind,
    pub event_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationStats {
    pub name: String,
    pub event_count: usize,
    /// Distinct `correlation.operation_id` values seen under this name.
    pub instance_count: usize,
}

pub fn run_stats(events: &[Event]) -> RunStats {
    let mut sources: BTreeMap<(&str, SourceKind), usize> = BTreeMap::new();
    let mut last_seq: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut seq_regressions = 0;
    let mut seq_resets = 0;
    // keep first-appearance order of operations
    let mut op_order: Vec<&str> = Vec::new();
    let mut ops: BTreeMap<&str, (usize, BTreeSet<&str>)> = BTreeMap::new();
    let mut gap_count = 0;

    for e in events {
        *sources.entry((&e.source.id, e.source.kind)).or_default() += 1;
        let prev = last_seq.insert((&e.run_id, &e.source.id), e.seq);
        if e.quality.gap.is_some() {
            if prev.is_some() {
                seq_resets += 1;
            }
        } else if prev.is_some_and(|p| e.seq <= p) {
            seq_regressions += 1;
        }
        let entry = ops.entry(&e.operation).or_insert_with(|| {
            op_order.push(&e.operation);
            (0, BTreeSet::new())
        });
        entry.0 += 1;
        if let Some(id) = &e.correlation.operation_id {
            entry.1.insert(id);
        }
        if e.quality.gap.is_some() {
            gap_count += 1;
        }
    }

    RunStats {
        event_count: events.len(),
        sources: sources
            .into_iter()
            .map(|((id, kind), event_count)| SourceStats {
                id: id.to_owned(),
                kind,
                event_count,
            })
            .collect(),
        operations: op_order
            .into_iter()
            .map(|name| {
                let (event_count, ids) = &ops[name];
                OperationStats {
                    name: name.to_owned(),
                    event_count: *event_count,
                    instance_count: ids.len(),
                }
            })
            .collect(),
        gap_count,
        // compared as instants (offsets such as +07:00 and Z mix in one run);
        // on equal instants the earlier event in the file wins
        first_ingest_time: by_instant(events, |a, b| a < b),
        last_ingest_time: by_instant(events, |a, b| a > b),
        seq_regressions,
        seq_resets,
    }
}

/// The ingest_time of the event whose instant wins `better` against every
/// earlier one (first in file order on ties). Times that do not parse are skipped.
fn by_instant(events: &[Event], better: impl Fn(i128, i128) -> bool) -> Option<String> {
    let mut best: Option<(i128, &str)> = None;
    for e in events {
        let Some(t) = super::time::parse_rfc3339_nanos(&e.ingest_time) else {
            continue;
        };
        if best.is_none_or(|(b, _)| better(t, b)) {
            best = Some((t, &e.ingest_time));
        }
    }
    best.map(|(_, s)| s.to_owned())
}

/// For each event, its `seq` segment within (run, source), in file order.
/// A segment ends where the producer says the capture broke (`quality.gap`,
/// written on reconnect) or where `seq` does not increase (a replay or a reset
/// without a marker). Ordering by (segment, seq) keeps a later connection
/// after an earlier one even though its `seq` starts again from 1.
pub fn seq_segments(events: &[Event]) -> Vec<u32> {
    let mut state: std::collections::HashMap<(&str, &str), (u32, u64)> =
        std::collections::HashMap::new();
    events
        .iter()
        .map(|e| {
            let key = (e.run_id.as_str(), e.source.id.as_str());
            let seg = match state.get(&key) {
                None => 0,
                Some(&(seg, last)) if e.quality.gap.is_some() || e.seq <= last => seg + 1,
                Some(&(seg, _)) => seg,
            };
            state.insert(key, (seg, e.seq));
            seg
        })
        .collect()
}
