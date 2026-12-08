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
    /// Places where `seq` did not strictly increase within a source.
    pub seq_regressions: usize,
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
    let mut last_seq: BTreeMap<&str, u64> = BTreeMap::new();
    let mut seq_regressions = 0;
    // keep first-appearance order of operations
    let mut op_order: Vec<&str> = Vec::new();
    let mut ops: BTreeMap<&str, (usize, BTreeSet<&str>)> = BTreeMap::new();
    let mut gap_count = 0;

    for e in events {
        *sources.entry((&e.source.id, e.source.kind)).or_default() += 1;
        if let Some(prev) = last_seq.insert(&e.source.id, e.seq) {
            if e.seq <= prev {
                seq_regressions += 1;
            }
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
        // ingest_time is display metadata; the min/max by string order is
        // only meaningful for a single capture clock, which is what it is.
        first_ingest_time: events.iter().map(|e| &e.ingest_time).min().cloned(),
        last_ingest_time: events.iter().map(|e| &e.ingest_time).max().cloned(),
        seq_regressions,
    }
}
