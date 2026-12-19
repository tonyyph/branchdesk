//! Compare two runs of the same scenario. Pure: no I/O, no Tauri.
//!
//! Rules (see docs/branchdesk-playbook.md, prompt 03):
//! - Inside one run, events are grouped into operation *instances* by
//!   `(operation, correlation.operation_id)`; attempts are linked by `request_id`.
//! - Across runs, nothing is aligned by random IDs or absolute clocks. Sources
//!   pair by id (or by kind when that is unique). Instances pair per business
//!   name, in order of appearance, cluster by cluster; overlapping instances
//!   (parallel) are paired by similarity and flagged ambiguous. Inside an
//!   instance pair, events pair per `(source, step)` in per-source order, or
//!   by request context + payload similarity when the counts differ.
//! - The first difference is tracked per source; ordering across sources is
//!   capture order for display only, never a causal claim.
//!
//! Cost is linear in the number of events except for small bounded windows:
//! similarity is only computed inside one `(source, step)` bucket of one
//! instance pair, or between overlapping instances, both capped.

pub mod diff;
pub mod synthetic;
pub mod volatile;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod trace_tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::domain::event::{Event, SourceKind};
use diff::{FieldDiff, diff_payloads};
pub use volatile::VolatilePath;

/// Defaults for the event contract v1 fixtures: timing and retry counters.
/// Correlation IDs, `seq`, `source_time` and `ingest_time` are never compared.
/// Timing, retry counters and correlation ids copied into payloads (e.g. a
/// request id a backend echoes in its body): they differ between any two
/// runs and say nothing about the behaviour being compared.
pub const DEFAULT_VOLATILE: &[&str] = &[
    "**.duration_ms",
    "**.render_ms",
    "**.attempt",
    "**.request_id",
    "**.operation_id",
    "**.trace_id",
    "**.span_id",
    "**.parent_span_id",
];

/// Buckets larger than this (m × n) are paired by order and flagged ambiguous.
const MAX_BUCKET_CELLS: usize = 4096;
/// Overlapping instance clusters larger than this are paired by order.
const MAX_CLUSTER: usize = 64;
/// Cluster alignment (when cluster counts differ) is a dense DP up to this many cells.
const MAX_CLUSTER_GRID: usize = 1_000_000;
const EPS: f64 = 1e-9;

#[derive(Debug, Clone)]
pub struct CompareOptions {
    pub volatile: Vec<VolatilePath>,
    pub max_field_diffs: usize,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            volatile: DEFAULT_VOLATILE
                .iter()
                .map(|p| VolatilePath::parse(p).expect("default volatile path"))
                .collect(),
            max_field_diffs: 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStatus {
    Same,
    Changed,
    /// Only in the candidate.
    Added,
    /// Only in the baseline.
    Missing,
}

/// Ordered from most to least certain, so `max` gives the weaker one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// One event on each side for this operation, source and step.
    Unique,
    /// Paired by order or by a unique best similarity.
    Inferred,
    /// Several pairings were plausible (parallel or tied).
    Ambiguous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowNote {
    /// An unanswered attempt under an operation whose other attempt matched.
    ExtraAttempt,
    /// The event carries `quality.gap`: known capture loss.
    CaptureGap,
    /// The whole operation instance has no counterpart.
    UnmatchedOperation,
    /// The event's source has no counterpart in the other run.
    UnpairedSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMatch {
    Id,
    Kind,
    Unpaired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePair {
    pub label: String,
    pub kind: SourceKind,
    pub baseline_id: Option<String>,
    pub candidate_id: Option<String>,
    pub matched_by: SourceMatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationPair {
    pub name: String,
    pub baseline_op_id: Option<String>,
    pub candidate_op_id: Option<String>,
    pub confidence: Confidence,
    /// Candidate operation ids that could also have been paired (ambiguous only).
    pub alternatives: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub status: RowStatus,
    pub confidence: Confidence,
    /// False for differences explained by retries or capture gaps.
    pub significant: bool,
    pub note: Option<RowNote>,
    pub operation: String,
    pub step: String,
    /// Index into `Comparison::sources`.
    pub source: usize,
    /// Index into `Comparison::operations`.
    pub operation_pair: usize,
    /// Index into the baseline / candidate event slices.
    pub baseline: Option<usize>,
    pub candidate: Option<usize>,
    pub field_diffs: Vec<FieldDiff>,
    pub field_diffs_truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    NoDifference,
    /// Only explained differences (retries, capture gaps).
    NoBusinessDifference,
    Difference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifferenceKind {
    /// A difference was observed and nothing is missing on its source since
    /// the last equal row (earlier losses are listed in `earlier_incomplete_rows`).
    Observed,
    /// Observed, but data is missing between the last equal row and it.
    Bounded,
    /// Data is missing and no difference was observed after it.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FirstDifference {
    pub kind: DifferenceKind,
    /// The first observed difference row (None for `Unknown`).
    pub row: Option<usize>,
    /// Last equal row on the same source before `row`.
    pub last_equal_row: Option<usize>,
    /// Missing or gap rows between `last_equal_row` and `row`.
    pub incomplete_rows: Vec<usize>,
    /// Missing or gap rows on the same source before `last_equal_row`: an
    /// earlier difference may have gone unseen there.
    pub earlier_incomplete_rows: Vec<usize>,
    pub confidence: Confidence,
    pub alternatives: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompareStats {
    pub baseline_events: usize,
    pub candidate_events: usize,
    pub same: usize,
    pub changed: usize,
    pub added: usize,
    pub missing: usize,
    pub ambiguous: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// Display order: baseline capture order, candidate-only rows after their
    /// nearest preceding matched event. Not a causal order across sources.
    pub rows: Vec<Row>,
    pub sources: Vec<SourcePair>,
    pub operations: Vec<OperationPair>,
    pub verdict: Verdict,
    pub first_difference: Option<FirstDifference>,
    /// (source index, row index) of the first significant difference per source.
    pub per_source_first: Vec<(usize, usize)>,
    pub stats: CompareStats,
}

// ---------------------------------------------------------------------------

struct Instance<'a> {
    name: &'a str,
    op_id: Option<&'a str>,
    events: Vec<usize>,
    first: usize,
    last: usize,
}

struct Side<'a> {
    events: &'a [Event],
    source_of: Vec<usize>,
    /// Per-source order key: (segment, seq). `seq` counts within one capture
    /// segment of a source; a reconnect (an event carrying `quality.gap`) or a
    /// `seq` that goes back starts a new segment, so events of a later segment
    /// never sort before an earlier one (see `crate::domain::run::seq_segments`).
    order: Vec<(u32, u64)>,
    instances: Vec<Instance<'a>>,
    /// request_id → sorted, deduped (source, step) of every event with that id.
    request_ctx: HashMap<&'a str, Vec<(usize, &'a str)>>,
    /// request_id → what the request was (see `request_identity`), from the
    /// first event in the run that carries the id. Request ids are random per
    /// run; this is what can be compared across runs.
    request_key: HashMap<&'a str, String>,
}

/// Payload fields that name a request independent of the run: method and
/// route. Nothing else (ids, bodies, times differ per run).
const REQUEST_IDENTITY_FIELDS: &[&str] = &["method", "path", "route", "url", "endpoint"];

/// `step|method=…|path=…` for an event that names its request, else `None`.
fn request_identity(e: &Event) -> Option<String> {
    let mut key = String::new();
    for f in REQUEST_IDENTITY_FIELDS {
        if let Some(v) = e.payload.get(*f) {
            key.push_str(f);
            key.push('=');
            key.push_str(&v.to_string());
            key.push('|');
        }
    }
    (!key.is_empty()).then_some(key)
}

impl<'a> Side<'a> {
    fn new(events: &'a [Event], source_of: Vec<usize>) -> Self {
        let mut index: HashMap<(&str, Option<&str>), usize> = HashMap::new();
        let mut instances: Vec<Instance> = Vec::new();
        let mut request_ctx: HashMap<&str, Vec<(usize, &str)>> = HashMap::new();
        for (i, e) in events.iter().enumerate() {
            let key = (e.operation.as_str(), e.correlation.operation_id.as_deref());
            let idx = *index.entry(key).or_insert_with(|| {
                instances.push(Instance {
                    name: key.0,
                    op_id: key.1,
                    events: Vec::new(),
                    first: i,
                    last: i,
                });
                instances.len() - 1
            });
            instances[idx].events.push(i);
            instances[idx].last = i;
            if let Some(r) = e.correlation.request_id.as_deref() {
                request_ctx
                    .entry(r)
                    .or_default()
                    .push((source_of[i], e.step.as_str()));
            }
        }
        for v in request_ctx.values_mut() {
            v.sort_unstable();
            v.dedup();
        }
        let mut request_key: HashMap<&str, String> = HashMap::new();
        for e in events {
            if let Some(r) = e.correlation.request_id.as_deref() {
                if !request_key.contains_key(r) {
                    if let Some(k) = request_identity(e) {
                        request_key.insert(r, k);
                    }
                }
            }
        }
        let order = crate::domain::run::seq_segments(events)
            .into_iter()
            .zip(events)
            .map(|(seg, e)| (seg, e.seq))
            .collect();
        Self {
            events,
            source_of,
            order,
            instances,
            request_ctx,
            request_key,
        }
    }

    /// What request event `i` belongs to, comparable across runs.
    fn req_key(&self, i: usize) -> Option<&str> {
        let r = self.events[i].correlation.request_id.as_deref()?;
        self.request_key.get(r).map(String::as_str)
    }

    fn ctx(&self, i: usize) -> Option<&[(usize, &'a str)]> {
        let r = self.events[i].correlation.request_id.as_deref()?;
        self.request_ctx.get(r).map(Vec::as_slice)
    }

    fn step_counts(&self, inst: usize) -> BTreeMap<(usize, &'a str), u32> {
        let mut m = BTreeMap::new();
        for &e in &self.instances[inst].events {
            *m.entry((self.source_of[e], self.events[e].step.as_str()))
                .or_insert(0) += 1;
        }
        m
    }
}

fn pair_sources(b: &[Event], c: &[Event]) -> (Vec<SourcePair>, Vec<usize>, Vec<usize>) {
    fn distinct(ev: &[Event]) -> Vec<(&str, SourceKind)> {
        let mut seen = HashSet::new();
        ev.iter()
            .filter(|e| seen.insert(e.source.id.as_str()))
            .map(|e| (e.source.id.as_str(), e.source.kind))
            .collect()
    }
    let bs = distinct(b);
    let cs = distinct(c);
    let mut pairs: Vec<SourcePair> = Vec::new();
    let mut b_map: HashMap<&str, usize> = HashMap::new();
    let mut c_map: HashMap<&str, usize> = HashMap::new();

    for &(id, kind) in &bs {
        if let Some(&(_, ck)) = cs.iter().find(|(cid, _)| *cid == id) {
            if ck == kind {
                b_map.insert(id, pairs.len());
                c_map.insert(id, pairs.len());
                pairs.push(SourcePair {
                    label: id.to_owned(),
                    kind,
                    baseline_id: Some(id.to_owned()),
                    candidate_id: Some(id.to_owned()),
                    matched_by: SourceMatch::Id,
                });
            }
        }
    }
    // Remaining sources: pair by kind only when exactly one is left on each side.
    let left_b: Vec<_> = bs
        .iter()
        .filter(|(id, _)| !b_map.contains_key(id))
        .collect();
    let left_c: Vec<_> = cs
        .iter()
        .filter(|(id, _)| !c_map.contains_key(id))
        .collect();
    for &&(bid, kind) in &left_b {
        let same_b = left_b.iter().filter(|(_, k)| *k == kind).count();
        let cands: Vec<_> = left_c.iter().filter(|(_, k)| *k == kind).collect();
        if same_b == 1 && cands.len() == 1 {
            let cid = cands[0].0;
            b_map.insert(bid, pairs.len());
            c_map.insert(cid, pairs.len());
            pairs.push(SourcePair {
                label: format!("{bid} ↔ {cid}"),
                kind,
                baseline_id: Some(bid.to_owned()),
                candidate_id: Some(cid.to_owned()),
                matched_by: SourceMatch::Kind,
            });
        }
    }
    for (ids, map, is_b) in [(&bs, &mut b_map, true), (&cs, &mut c_map, false)] {
        for &(id, kind) in ids.iter() {
            if !map.contains_key(id) {
                map.insert(id, pairs.len());
                pairs.push(SourcePair {
                    label: id.to_owned(),
                    kind,
                    baseline_id: is_b.then(|| id.to_owned()),
                    candidate_id: (!is_b).then(|| id.to_owned()),
                    matched_by: SourceMatch::Unpaired,
                });
            }
        }
    }
    let b_of = b.iter().map(|e| b_map[e.source.id.as_str()]).collect();
    let c_of = c.iter().map(|e| c_map[e.source.id.as_str()]).collect();
    (pairs, b_of, c_of)
}

fn multiset_jaccard<K: Ord>(a: &BTreeMap<K, u32>, b: &BTreeMap<K, u32>) -> f64 {
    let (mut inter, mut union) = (0u32, 0u32);
    for (k, &x) in a {
        let y = b.get(k).copied().unwrap_or(0);
        inter += x.min(y);
        union += x.max(y);
    }
    for (k, &y) in b {
        if !a.contains_key(k) {
            union += y;
        }
    }
    if union == 0 {
        1.0
    } else {
        f64::from(inter) / f64::from(union)
    }
}

fn set_jaccard<T: Ord>(a: Option<&[T]>, b: Option<&[T]>) -> f64 {
    match (a, b) {
        (None, None) => 1.0,
        (Some(a), Some(b)) => {
            let (mut i, mut j, mut inter) = (0, 0, 0usize);
            while i < a.len() && j < b.len() {
                match a[i].cmp(&b[j]) {
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                    std::cmp::Ordering::Equal => {
                        inter += 1;
                        i += 1;
                        j += 1;
                    }
                }
            }
            let union = a.len() + b.len() - inter;
            if union == 0 {
                1.0
            } else {
                inter as f64 / union as f64
            }
        }
        _ => 0.0,
    }
}

/// Split one name's instances (in order of first event) into clusters of
/// overlapping instances. A cluster of one is a sequential instance.
fn clusters(side: &Side, idxs: &[usize]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut max_last = 0usize;
    for &i in idxs {
        let inst = &side.instances[i];
        match out.last_mut() {
            Some(cur) if inst.first <= max_last => {
                cur.push(i);
                max_last = max_last.max(inst.last);
            }
            _ => {
                out.push(vec![i]);
                max_last = inst.last;
            }
        }
    }
    out
}

/// Order-preserving alignment maximizing total similarity (pairs need score > 0).
/// Returns None when the grid would exceed `MAX_CLUSTER_GRID` cells.
fn align_sequences(
    m: usize,
    n: usize,
    score: impl Fn(usize, usize) -> f64,
) -> Option<Vec<(usize, usize)>> {
    if m.saturating_mul(n) > MAX_CLUSTER_GRID {
        return None;
    }
    let mut dp = vec![0.0f64; (m + 1) * (n + 1)];
    let mut mv = vec![0u8; (m + 1) * (n + 1)];
    let at = |i: usize, j: usize| i * (n + 1) + j;
    for i in 1..=m {
        for j in 1..=n {
            let s = score(i - 1, j - 1);
            let diag = if s > EPS {
                dp[at(i - 1, j - 1)] + s
            } else {
                f64::NEG_INFINITY
            };
            let (up, left) = (dp[at(i - 1, j)], dp[at(i, j - 1)]);
            (dp[at(i, j)], mv[at(i, j)]) = if diag > up + EPS && diag > left + EPS {
                (diag, 0)
            } else if up >= left {
                (up, 1)
            } else {
                (left, 2)
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (m, n);
    while i > 0 && j > 0 {
        match mv[at(i, j)] {
            0 => {
                pairs.push((i - 1, j - 1));
                i -= 1;
                j -= 1;
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    pairs.reverse();
    Some(pairs)
}

/// Full DP for small buckets; reports whether another pairing scores the same.
fn align_bucket(
    m: usize,
    n: usize,
    score: impl Fn(usize, usize) -> f64,
) -> (Vec<(usize, usize)>, bool) {
    let solve = |forbid: Option<(usize, usize)>| -> (f64, Vec<(usize, usize)>) {
        let mut dp = vec![vec![0.0f64; n + 1]; m + 1];
        let mut mv = vec![vec![0u8; n + 1]; m + 1];
        for i in 1..=m {
            for j in 1..=n {
                let s = if forbid == Some((i - 1, j - 1)) {
                    f64::NEG_INFINITY
                } else {
                    score(i - 1, j - 1)
                };
                let diag = dp[i - 1][j - 1] + s;
                let (up, left) = (dp[i - 1][j], dp[i][j - 1]);
                (dp[i][j], mv[i][j]) = if diag > up + EPS && diag > left + EPS {
                    (diag, 0)
                } else if up >= left {
                    (up, 1)
                } else {
                    (left, 2)
                };
            }
        }
        let mut pairs = Vec::new();
        let (mut i, mut j) = (m, n);
        while i > 0 && j > 0 {
            match mv[i][j] {
                0 => {
                    pairs.push((i - 1, j - 1));
                    i -= 1;
                    j -= 1;
                }
                1 => i -= 1,
                _ => j -= 1,
            }
        }
        pairs.reverse();
        (dp[m][n], pairs)
    };
    let (best, pairs) = solve(None);
    let tied = pairs
        .iter()
        .any(|&p| (solve(Some(p)).0 - best).abs() <= EPS);
    (pairs, tied)
}

struct Builder<'a, 'o> {
    b: Side<'a>,
    c: Side<'a>,
    opts: &'o CompareOptions,
    sources: Vec<SourcePair>,
    operations: Vec<OperationPair>,
    rows: Vec<Row>,
    b_match: Vec<Option<usize>>,
    c_match: Vec<Option<usize>>,
    unmatched_ops: HashSet<usize>,
}

impl<'a> Builder<'a, '_> {
    fn op_pair(&mut self, p: OperationPair) -> usize {
        self.operations.push(p);
        self.operations.len() - 1
    }

    fn pair_instances(&mut self) {
        // names in order of first appearance, baseline first
        let mut names: Vec<&'a str> = Vec::new();
        let mut by_name_b: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_name_c: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, inst) in self.b.instances.iter().enumerate() {
            by_name_b
                .entry(inst.name)
                .or_insert_with(|| {
                    names.push(inst.name);
                    Vec::new()
                })
                .push(i);
        }
        for (i, inst) in self.c.instances.iter().enumerate() {
            let e = by_name_c.entry(inst.name).or_default();
            if e.is_empty() && !by_name_b.contains_key(inst.name) {
                names.push(inst.name);
            }
            e.push(i);
        }
        for name in names {
            let bi = by_name_b.remove(name).unwrap_or_default();
            let ci = by_name_c.remove(name).unwrap_or_default();
            self.pair_name(name, &bi, &ci);
        }
    }

    fn pair_name(&mut self, name: &str, bi: &[usize], ci: &[usize]) {
        if bi.is_empty() || ci.is_empty() {
            let (side_b, list) = if ci.is_empty() {
                (true, bi)
            } else {
                (false, ci)
            };
            for &i in list {
                self.unmatched_instance(
                    side_b,
                    i,
                    Confidence::Unique,
                    format!(
                        "operation `{name}` does not occur in the {}",
                        if side_b { "candidate" } else { "baseline" }
                    ),
                );
            }
            return;
        }
        let single = bi.len() == 1 && ci.len() == 1;
        let cb = clusters(&self.b, bi);
        let cc = clusters(&self.c, ci);
        let by_order = |k: usize| (0..k).map(|x| (x, x)).collect::<Vec<_>>();
        let cluster_pairs: Vec<(usize, usize)> = if cb.len() == cc.len() {
            by_order(cb.len())
        } else {
            let sb: Vec<_> = cb.iter().map(|cl| self.cluster_counts(true, cl)).collect();
            let sc: Vec<_> = cc.iter().map(|cl| self.cluster_counts(false, cl)).collect();
            align_sequences(cb.len(), cc.len(), |i, j| multiset_jaccard(&sb[i], &sc[j]))
                .unwrap_or_else(|| by_order(cb.len().min(cc.len())))
        };
        let counts_differ = cb.len() != cc.len();
        let mut used_b = vec![false; cb.len()];
        let mut used_c = vec![false; cc.len()];
        for (kb, kc) in cluster_pairs {
            used_b[kb] = true;
            used_c[kc] = true;
            self.pair_cluster(name, &cb[kb], &cc[kc], single, counts_differ);
        }
        for (_, cl) in cb.iter().enumerate().filter(|(k, _)| !used_b[*k]) {
            for &i in cl {
                self.unmatched_instance(true, i, Confidence::Ambiguous, format!(
                    "baseline has more `{name}` operations ({}) than the candidate ({}); this one has no counterpart",
                    bi.len(), ci.len()
                ));
            }
        }
        for (_, cl) in cc.iter().enumerate().filter(|(k, _)| !used_c[*k]) {
            for &i in cl {
                self.unmatched_instance(false, i, Confidence::Ambiguous, format!(
                    "candidate has more `{name}` operations ({}) than the baseline ({}); this one has no counterpart",
                    ci.len(), bi.len()
                ));
            }
        }
    }

    fn cluster_counts(&self, baseline: bool, cl: &[usize]) -> BTreeMap<(usize, &'a str), u32> {
        let side = if baseline { &self.b } else { &self.c };
        let mut m = BTreeMap::new();
        for &i in cl {
            for (k, v) in side.step_counts(i) {
                *m.entry(k).or_insert(0) += v;
            }
        }
        m
    }

    fn pair_cluster(
        &mut self,
        name: &str,
        cb: &[usize],
        cc: &[usize],
        single: bool,
        counts_differ: bool,
    ) {
        if cb.len() == 1 && cc.len() == 1 {
            let conf = if single {
                Confidence::Unique
            } else {
                Confidence::Inferred
            };
            let reason = if single {
                format!("only `{name}` operation in each run")
            } else if counts_differ {
                format!(
                    "`{name}` paired by step similarity; the runs have a different number of `{name}` operations"
                )
            } else {
                format!("`{name}` paired by order of appearance")
            };
            self.matched_instance(cb[0], cc[0], conf, Vec::new(), reason);
            return;
        }
        // Parallel instances: pair by similarity, always ambiguous.
        let alternatives: Vec<String> = cc
            .iter()
            .filter_map(|&i| self.c.instances[i].op_id.map(str::to_owned))
            .collect();
        let mut taken_b = vec![false; cb.len()];
        let mut taken_c = vec![false; cc.len()];
        if cb.len() <= MAX_CLUSTER && cc.len() <= MAX_CLUSTER {
            let sb: Vec<_> = cb.iter().map(|&i| self.b.step_counts(i)).collect();
            let sc: Vec<_> = cc.iter().map(|&i| self.c.step_counts(i)).collect();
            let mut cand: Vec<(f64, usize, usize)> = Vec::new();
            for (x, a) in sb.iter().enumerate() {
                for (y, b) in sc.iter().enumerate() {
                    cand.push((multiset_jaccard(a, b), x, y));
                }
            }
            // highest similarity first; ties broken by order of appearance
            cand.sort_by(|p, q| q.0.total_cmp(&p.0).then(p.1.cmp(&q.1)).then(p.2.cmp(&q.2)));
            for (s, x, y) in cand {
                if s <= EPS || taken_b[x] || taken_c[y] {
                    continue;
                }
                taken_b[x] = true;
                taken_c[y] = true;
                self.matched_instance(cb[x], cc[y], Confidence::Ambiguous, alternatives.clone(), format!(
                    "`{name}` overlaps with other `{name}` operations ({} in baseline, {} in candidate); paired by step similarity {:.2}",
                    cb.len(), cc.len(), s
                ));
            }
        } else {
            for k in 0..cb.len().min(cc.len()) {
                taken_b[k] = true;
                taken_c[k] = true;
                self.matched_instance(
                    cb[k],
                    cc[k],
                    Confidence::Ambiguous,
                    alternatives.clone(),
                    format!(
                        "`{name}` has {} overlapping operations; paired by order only",
                        cb.len().max(cc.len())
                    ),
                );
            }
        }
        for (_, &i) in cb.iter().enumerate().filter(|(x, _)| !taken_b[*x]) {
            self.unmatched_instance(
                true,
                i,
                Confidence::Ambiguous,
                format!("parallel `{name}` operation without a counterpart"),
            );
        }
        for (_, &i) in cc.iter().enumerate().filter(|(y, _)| !taken_c[*y]) {
            self.unmatched_instance(
                false,
                i,
                Confidence::Ambiguous,
                format!("parallel `{name}` operation without a counterpart"),
            );
        }
    }

    fn unmatched_instance(
        &mut self,
        baseline: bool,
        inst: usize,
        confidence: Confidence,
        reason: String,
    ) {
        let side = if baseline { &self.b } else { &self.c };
        let i = &side.instances[inst];
        let name = i.name.to_owned();
        let op_id = i.op_id.map(str::to_owned);
        let events = i.events.clone();
        let op = self.op_pair(OperationPair {
            name,
            baseline_op_id: if baseline { op_id.clone() } else { None },
            candidate_op_id: if baseline { None } else { op_id },
            confidence,
            alternatives: Vec::new(),
            reason,
        });
        self.unmatched_ops.insert(op);
        for e in events {
            self.push_row(
                op,
                confidence,
                if baseline { Some(e) } else { None },
                if baseline { None } else { Some(e) },
            );
        }
    }

    fn matched_instance(
        &mut self,
        bi: usize,
        ci: usize,
        confidence: Confidence,
        alternatives: Vec<String>,
        reason: String,
    ) {
        let (ib, ic) = (&self.b.instances[bi], &self.c.instances[ci]);
        let op = OperationPair {
            name: ib.name.to_owned(),
            baseline_op_id: ib.op_id.map(str::to_owned),
            candidate_op_id: ic.op_id.map(str::to_owned),
            confidence,
            alternatives,
            reason,
        };
        let mut bb: BTreeMap<(usize, &str), Vec<usize>> = BTreeMap::new();
        for &e in &ib.events {
            bb.entry((self.b.source_of[e], self.b.events[e].step.as_str()))
                .or_default()
                .push(e);
        }
        let mut cb: BTreeMap<(usize, &str), Vec<usize>> = BTreeMap::new();
        for &e in &ic.events {
            cb.entry((self.c.source_of[e], self.c.events[e].step.as_str()))
                .or_default()
                .push(e);
        }
        let op = self.op_pair(op);
        let mut keys: Vec<(usize, &str)> = bb.keys().chain(cb.keys()).copied().collect();
        keys.sort_unstable();
        keys.dedup();
        let empty = Vec::new();
        for key in keys {
            let mut bl = bb.get(&key).unwrap_or(&empty).clone();
            let mut cl = cb.get(&key).unwrap_or(&empty).clone();
            // per-source order is the only order we trust
            bl.sort_by_key(|&e| self.b.order[e]);
            cl.sort_by_key(|&e| self.c.order[e]);
            for (x, y, conf) in self.align_events(&bl, &cl) {
                self.push_row(op, confidence.max(conf), x, y);
            }
        }
    }

    fn align_events(
        &self,
        bl: &[usize],
        cl: &[usize],
    ) -> Vec<(Option<usize>, Option<usize>, Confidence)> {
        let (m, n) = (bl.len(), cl.len());
        let mut out = Vec::new();
        if m == n {
            if m > 1 {
                if let Some(pairs) = self.pair_by_request(bl, cl) {
                    return pairs;
                }
            }
            let conf = if m == 1 {
                Confidence::Unique
            } else if self.another_pairing_fits_better(bl, cl) {
                Confidence::Ambiguous
            } else {
                Confidence::Inferred
            };
            return bl
                .iter()
                .zip(cl)
                .map(|(&x, &y)| (Some(x), Some(y), conf))
                .collect();
        }
        let (pairs, conf): (Vec<(usize, usize)>, Confidence) = if m == 0 || n == 0 {
            (Vec::new(), Confidence::Unique)
        } else if m * n > MAX_BUCKET_CELLS {
            (
                (0..m.min(n)).map(|k| (k, k)).collect(),
                Confidence::Ambiguous,
            )
        } else {
            let score = |i: usize, j: usize| {
                let ctx = set_jaccard(self.b.ctx(bl[i]), self.c.ctx(cl[j]));
                let payload = diff_payloads(
                    &self.b.events[bl[i]].payload,
                    &self.c.events[cl[j]].payload,
                    &self.opts.volatile,
                    0,
                )
                .similarity();
                // the same request (method + route) on both sides outweighs order
                let same_request = match (self.b.req_key(bl[i]), self.c.req_key(cl[j])) {
                    (Some(x), Some(y)) if x == y => 2.0,
                    _ => 0.0,
                };
                2.0 * ctx + payload + same_request
            };
            let (pairs, tied) = align_bucket(m, n, score);
            (
                pairs,
                if tied {
                    Confidence::Ambiguous
                } else {
                    Confidence::Inferred
                },
            )
        };
        // Emit in baseline order; unpaired candidates where they fall (pairs are monotone).
        let (mut j, mut next) = (0usize, 0usize);
        for (i, &x) in bl.iter().enumerate() {
            match pairs.get(next) {
                Some(&(pi, pj)) if pi == i => {
                    while j < pj {
                        out.push((None, Some(cl[j]), conf));
                        j += 1;
                    }
                    out.push((Some(x), Some(cl[pj]), conf));
                    j = pj + 1;
                    next += 1;
                }
                _ => out.push((Some(x), None, conf)),
            }
        }
        out.extend(cl[j..].iter().map(|&y| (None, Some(y), conf)));
        out
    }

    /// Position pairing of an equal-count bucket is only a guess when the
    /// events do not name their requests: if some event matches another
    /// position's event better than its own, the order may have been swapped
    /// (parallel requests answered out of order) and the rows say `Ambiguous`.
    fn another_pairing_fits_better(&self, bl: &[usize], cl: &[usize]) -> bool {
        const MAX: usize = 16;
        if bl.len() > MAX || bl.iter().all(|&e| self.b.req_key(e).is_some()) {
            return false;
        }
        let sim = |i: usize, j: usize| {
            diff_payloads(
                &self.b.events[bl[i]].payload,
                &self.c.events[cl[j]].payload,
                &self.opts.volatile,
                0,
            )
            .similarity()
        };
        (0..bl.len()).any(|i| {
            let own = sim(i, i);
            (0..cl.len()).any(|j| j != i && sim(i, j) > own + 1e-9)
        })
    }

    /// Equal-count bucket whose events name their requests: when the two runs
    /// saw the requests' events in a different order (parallel requests whose
    /// responses came back the other way round), pair each event with the one
    /// of the same request instead of by position. `None` when order already
    /// agrees or the events do not all name a request (then position is used).
    /// Several events of one request on a side (a retry of the same call) leave
    /// more than one valid pairing: those rows are `Ambiguous`.
    #[allow(clippy::type_complexity)]
    fn pair_by_request(
        &self,
        bl: &[usize],
        cl: &[usize],
    ) -> Option<Vec<(Option<usize>, Option<usize>, Confidence)>> {
        let kb: Vec<&str> = bl
            .iter()
            .map(|&e| self.b.req_key(e))
            .collect::<Option<_>>()?;
        let kc: Vec<&str> = cl
            .iter()
            .map(|&e| self.c.req_key(e))
            .collect::<Option<_>>()?;
        if kb == kc {
            return None;
        }
        let (mut sb, mut sc) = (kb.clone(), kc.clone());
        sb.sort_unstable();
        sc.sort_unstable();
        if sb != sc {
            return None; // different requests: a real difference, keep order pairing
        }
        let repeated = sb.windows(2).any(|w| w[0] == w[1]);
        let conf = if repeated {
            Confidence::Ambiguous
        } else {
            Confidence::Inferred
        };
        // k-th event of a request on one side ↔ k-th of the same request on the other
        let mut used = vec![false; cl.len()];
        let mut out = Vec::with_capacity(bl.len());
        for (i, &x) in bl.iter().enumerate() {
            let j = (0..cl.len()).find(|&j| !used[j] && kc[j] == kb[i])?;
            used[j] = true;
            out.push((Some(x), Some(cl[j]), conf));
        }
        Some(out)
    }

    fn push_row(&mut self, op: usize, confidence: Confidence, b: Option<usize>, c: Option<usize>) {
        let any = b
            .map(|i| &self.b.events[i])
            .or_else(|| c.map(|i| &self.c.events[i]))
            .expect("row has an event");
        let source = b
            .map(|i| self.b.source_of[i])
            .or_else(|| c.map(|i| self.c.source_of[i]))
            .expect("row has an event");
        let (status, field_diffs, truncated) = match (b, c) {
            (Some(x), Some(y)) => {
                let d = diff_payloads(
                    &self.b.events[x].payload,
                    &self.c.events[y].payload,
                    &self.opts.volatile,
                    self.opts.max_field_diffs,
                );
                self.b_match[x] = Some(y);
                self.c_match[y] = Some(x);
                let st = if d.is_equal() {
                    RowStatus::Same
                } else {
                    RowStatus::Changed
                };
                (st, d.diffs, d.truncated)
            }
            (Some(_), None) => (RowStatus::Missing, Vec::new(), false),
            (None, Some(_)) => (RowStatus::Added, Vec::new(), false),
            (None, None) => unreachable!(),
        };
        self.rows.push(Row {
            status,
            confidence,
            significant: status != RowStatus::Same,
            note: None,
            operation: any.operation.clone(),
            step: any.step.clone(),
            source,
            operation_pair: op,
            baseline: b,
            candidate: c,
            field_diffs,
            field_diffs_truncated: truncated,
        });
    }

    /// Explain one-sided rows once every pairing is known.
    fn classify(&mut self) {
        type InstKey<'k> = (&'k str, Option<&'k str>);
        // matched request ids per operation instance, per side
        fn matched_requests<'k>(
            side: &Side<'k>,
            matched: &[Option<usize>],
        ) -> HashMap<InstKey<'k>, HashSet<&'k str>> {
            let mut m: HashMap<InstKey, HashSet<&str>> = HashMap::new();
            for (e, hit) in side.events.iter().zip(matched) {
                if let (Some(_), Some(r)) = (hit, e.correlation.request_id.as_deref()) {
                    m.entry((e.operation.as_str(), e.correlation.operation_id.as_deref()))
                        .or_default()
                        .insert(r);
                }
            }
            m
        }
        let mb = matched_requests(&self.b, &self.b_match);
        let mc = matched_requests(&self.c, &self.c_match);
        for r in &mut self.rows {
            let (side, idx, matched) = match (r.baseline, r.candidate) {
                (Some(i), None) => (&self.b, i, &mb),
                (None, Some(i)) => (&self.c, i, &mc),
                (Some(i), Some(j)) => {
                    // a paired event right after known capture loss on either side:
                    // the pairing and its difference stand, but what was lost
                    // just before it is unknown (see `first_difference`)
                    if self.b.events[i].quality.gap.is_some()
                        || self.c.events[j].quality.gap.is_some()
                    {
                        r.note = Some(RowNote::CaptureGap);
                    }
                    continue;
                }
                (None, None) => continue,
            };
            let e = &side.events[idx];
            if self.unmatched_ops.contains(&r.operation_pair) {
                r.note = Some(RowNote::UnmatchedOperation);
            } else if e.quality.gap.is_some() {
                r.note = Some(RowNote::CaptureGap);
                r.significant = false;
            } else if self.sources[r.source].matched_by == SourceMatch::Unpaired {
                r.note = Some(RowNote::UnpairedSource);
            } else if let Some(req) = e.correlation.request_id.as_deref() {
                // An attempt none of whose events matched, while another attempt
                // of the same operation did: a retry, not a business difference.
                let key = (e.operation.as_str(), e.correlation.operation_id.as_deref());
                if matched
                    .get(&key)
                    .is_some_and(|set| !set.contains(req) && !set.is_empty())
                {
                    r.note = Some(RowNote::ExtraAttempt);
                    r.significant = false;
                }
            }
        }
    }

    fn sort_rows(&mut self) {
        // anchor candidate-only rows after the nearest preceding matched candidate event
        let mut anchor = vec![-1i64; self.c.events.len()];
        let mut last = -1i64;
        for (j, a) in anchor.iter_mut().enumerate() {
            *a = last;
            if let Some(i) = self.c_match[j] {
                last = i as i64;
            }
        }
        self.rows.sort_by_key(|r| match (r.baseline, r.candidate) {
            (Some(i), c) => (i as i64, 0u8, c.unwrap_or(0)),
            (None, Some(j)) => (anchor[j], 1u8, j),
            (None, None) => unreachable!(),
        });
    }
}

fn describe_change(r: &Row, sources: &[SourcePair]) -> String {
    let src = &sources[r.source].label;
    match r.status {
        RowStatus::Changed => {
            let n = r.field_diffs.len();
            // the shallowest changed field is usually the clearest example
            let depth = |p: &str| p.matches(['.', '[']).count();
            let example = r
                .field_diffs
                .iter()
                .filter(|d| !d.path.ends_with("[len]"))
                .min_by_key(|d| depth(&d.path))
                .or(r.field_diffs.first());
            let ex = example
                .map(|d| {
                    format!(
                        ", e.g. {}: {} → {}",
                        d.path,
                        show(&d.baseline),
                        show(&d.candidate)
                    )
                })
                .unwrap_or_default();
            format!(
                "`{}` on {src} differs in {n}{} field(s){ex}",
                r.step,
                if r.field_diffs_truncated { "+" } else { "" }
            )
        }
        RowStatus::Added => format!("`{}` on {src} occurs only in the candidate", r.step),
        RowStatus::Missing => format!("`{}` on {src} occurs only in the baseline", r.step),
        RowStatus::Same => format!("`{}` on {src} is equal", r.step),
    }
}

fn show(v: &Option<serde_json::Value>) -> String {
    match v {
        None => "(absent)".into(),
        Some(v) => {
            let s = v.to_string();
            if s.chars().count() > 60 {
                format!("{}…", s.chars().take(60).collect::<String>())
            } else {
                s
            }
        }
    }
}

fn first_difference(cmp: &Comparison) -> (Option<FirstDifference>, Vec<(usize, usize)>) {
    let mut last_equal: HashMap<usize, usize> = HashMap::new();
    let mut pending: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut seen_incomplete: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut per_source: BTreeMap<usize, usize> = BTreeMap::new();
    let mut first: Option<FirstDifference> = None;

    for (i, r) in cmp.rows.iter().enumerate() {
        if r.note == Some(RowNote::UnmatchedOperation) {
            continue;
        }
        let s = r.source;
        let is_gap = r.note == Some(RowNote::CaptureGap);
        let paired = r.baseline.is_some() && r.candidate.is_some();
        match r.status {
            RowStatus::Same => {
                if is_gap {
                    // equal now, but events lost just before it were never compared
                    seen_incomplete.entry(s).or_default().push(i);
                }
                last_equal.insert(s, i);
                pending.remove(&s);
            }
            _ if (is_gap && !paired) || (r.status == RowStatus::Missing && r.significant) => {
                pending.entry(s).or_default().push(i);
                seen_incomplete.entry(s).or_default().push(i);
            }
            RowStatus::Changed | RowStatus::Added if r.significant => {
                per_source.entry(s).or_insert(i);
                if first.is_none() {
                    let mut incomplete = pending.get(&s).cloned().unwrap_or_default();
                    if is_gap {
                        // the change may have happened in the events lost before it
                        incomplete.push(i);
                    }
                    let op = &cmp.operations[r.operation_pair];
                    let mut reason = describe_change(r, &cmp.sources);
                    let kind = if incomplete.is_empty() {
                        DifferenceKind::Observed
                    } else {
                        let what: Vec<String> = incomplete
                            .iter()
                            .map(|&k| {
                                let x = &cmp.rows[k];
                                if k == i {
                                    format!("a capture gap just before `{}`", x.step)
                                } else if x.note == Some(RowNote::CaptureGap) {
                                    format!("a capture gap (`{}`)", x.step)
                                } else {
                                    format!("`{}` missing in the candidate", x.step)
                                }
                            })
                            .collect();
                        let after = last_equal
                            .get(&s)
                            .map(|&k| format!("after `{}`", cmp.rows[k].step))
                            .unwrap_or_else(|| "from the start".into());
                        reason = format!(
                            "{reason}; but {} {} between the last equal step ({after}) and it, so the change happened somewhere in this interval",
                            what.join(" and "),
                            if what.len() > 1 { "lie" } else { "lies" }
                        );
                        DifferenceKind::Bounded
                    };
                    let earlier: Vec<usize> = seen_incomplete
                        .get(&s)
                        .map(|v| {
                            v.iter()
                                .copied()
                                .filter(|k| !incomplete.contains(k))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !earlier.is_empty() {
                        let steps: Vec<String> = earlier
                            .iter()
                            .map(|&k| format!("`{}`", cmp.rows[k].step))
                            .collect();
                        reason = format!(
                            "{reason}. Earlier on {} data is incomplete ({}); an earlier difference may have gone unseen",
                            cmp.sources[s].label,
                            steps.join(", ")
                        );
                    }
                    if op.confidence == Confidence::Ambiguous && !op.alternatives.is_empty() {
                        reason = format!(
                            "{reason}. Pairing of `{}` is ambiguous: candidate operations {}",
                            op.name,
                            op.alternatives.join(", ")
                        );
                    }
                    first = Some(FirstDifference {
                        kind,
                        row: Some(i),
                        last_equal_row: last_equal.get(&s).copied(),
                        incomplete_rows: incomplete,
                        earlier_incomplete_rows: earlier,
                        confidence: r.confidence,
                        alternatives: if op.confidence == Confidence::Ambiguous {
                            op.alternatives.clone()
                        } else {
                            Vec::new()
                        },
                        reason,
                    });
                }
            }
            _ => {}
        }
    }

    if first.is_none() {
        // Missing data but nothing observed after it on that source.
        if let Some((&s, rows)) = pending
            .iter()
            .filter(|(_, v)| v.iter().any(|&k| cmp.rows[k].significant))
            .min_by_key(|(_, v)| v[0])
        {
            let names: Vec<String> = rows
                .iter()
                .map(|&k| format!("`{}`", cmp.rows[k].step))
                .collect();
            first = Some(FirstDifference {
                kind: DifferenceKind::Unknown,
                row: None,
                last_equal_row: last_equal.get(&s).copied(),
                incomplete_rows: rows.clone(),
                earlier_incomplete_rows: Vec::new(),
                confidence: Confidence::Inferred,
                alternatives: Vec::new(),
                reason: format!(
                    "{} on {} has no counterpart and no difference was observed after it; the data cannot tell whether behaviour differs",
                    names.join(", "),
                    cmp.sources[s].label
                ),
            });
        } else if let Some((i, r)) = cmp
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.note == Some(RowNote::UnmatchedOperation) && r.significant)
        {
            first = Some(FirstDifference {
                kind: DifferenceKind::Observed,
                row: Some(i),
                last_equal_row: None,
                incomplete_rows: Vec::new(),
                earlier_incomplete_rows: Vec::new(),
                confidence: r.confidence,
                alternatives: Vec::new(),
                reason: cmp.operations[r.operation_pair].reason.clone(),
            });
        }
    }
    (first, per_source.into_iter().collect())
}

pub fn compare(baseline: &[Event], candidate: &[Event], opts: &CompareOptions) -> Comparison {
    let (sources, b_of, c_of) = pair_sources(baseline, candidate);
    let mut bld = Builder {
        b: Side::new(baseline, b_of),
        c: Side::new(candidate, c_of),
        opts,
        sources,
        operations: Vec::new(),
        rows: Vec::with_capacity(baseline.len().max(candidate.len())),
        b_match: vec![None; baseline.len()],
        c_match: vec![None; candidate.len()],
        unmatched_ops: HashSet::new(),
    };
    bld.pair_instances();
    bld.classify();
    bld.sort_rows();

    let mut stats = CompareStats {
        baseline_events: baseline.len(),
        candidate_events: candidate.len(),
        ..Default::default()
    };
    for r in &bld.rows {
        match r.status {
            RowStatus::Same => stats.same += 1,
            RowStatus::Changed => stats.changed += 1,
            RowStatus::Added => stats.added += 1,
            RowStatus::Missing => stats.missing += 1,
        }
        if r.confidence == Confidence::Ambiguous {
            stats.ambiguous += 1;
        }
    }
    let verdict = if bld
        .rows
        .iter()
        .any(|r| r.status != RowStatus::Same && r.significant)
    {
        Verdict::Difference
    } else if bld.rows.iter().any(|r| r.status != RowStatus::Same) {
        Verdict::NoBusinessDifference
    } else {
        Verdict::NoDifference
    };
    let mut cmp = Comparison {
        rows: bld.rows,
        sources: bld.sources,
        operations: bld.operations,
        verdict,
        first_difference: None,
        per_source_first: Vec::new(),
        stats,
    };
    let (first, per_source) = first_difference(&cmp);
    cmp.first_difference = first;
    cmp.per_source_first = per_source;
    cmp
}
