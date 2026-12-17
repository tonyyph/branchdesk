//! Versioned IPC DTOs. Changing a field here is a contract change:
//! bump `DTO_VERSION`, update src/ipc/contract.ts and the golden file
//! src-tauri/tests/golden/open_sample.v1.json (contract test).

use serde::Serialize;

use crate::sources::jsonl::ParseError;
use crate::sources::sample::{LoadedRun, LoadedSample, RunRole};

pub const DTO_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct AppVersionDto {
    pub dto_version: u32,
    pub name: String,
    pub version: String,
    pub tauri_version: String,
    pub event_schema_version: u64,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct SampleDto {
    pub dto_version: u32,
    pub sample_id: String,
    pub title: String,
    pub summary: String,
    pub fixture_version: String,
    pub event_schema_version: u64,
    pub synthetic: bool,
    pub runs: Vec<RunMetaDto>,
}

#[derive(Debug, Serialize)]
pub struct RunMetaDto {
    pub run_id: String,
    pub label: String,
    pub role: &'static str,
    pub file: String,
    pub description: String,
    pub device: String,
    pub app_build: String,
    pub commit: String,
    pub event_count: usize,
    pub lines_read: usize,
    pub sources: Vec<SourceDto>,
    pub operations: Vec<OperationDto>,
    pub gap_count: usize,
    pub first_ingest_time: Option<String>,
    pub last_ingest_time: Option<String>,
    pub errors: Vec<ParseErrorDto>,
    pub errors_omitted: usize,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct SourceDto {
    pub id: String,
    pub kind: &'static str,
    pub event_count: usize,
}

#[derive(Debug, Serialize)]
pub struct OperationDto {
    pub name: String,
    pub event_count: usize,
    pub instance_count: usize,
}

#[derive(Debug, Serialize)]
pub struct ParseErrorDto {
    pub line: usize,
    pub byte_offset: u64,
    pub column: Option<usize>,
    pub kind: &'static str,
    pub message: String,
}

impl From<&ParseError> for ParseErrorDto {
    fn from(e: &ParseError) -> Self {
        Self {
            line: e.line,
            byte_offset: e.byte_offset,
            column: e.column,
            kind: e.kind.as_str(),
            message: e.message.clone(),
        }
    }
}

impl From<&LoadedRun> for RunMetaDto {
    fn from(r: &LoadedRun) -> Self {
        let m = &r.manifest;
        let s = &r.stats;
        Self {
            run_id: m.run_id.clone(),
            label: m.label.clone(),
            role: match m.role {
                RunRole::Baseline => "baseline",
                RunRole::Candidate => "candidate",
                RunRole::Variant => "variant",
            },
            file: m.file.clone(),
            description: m.description.clone(),
            device: m.device.clone(),
            app_build: m.app_build.clone(),
            commit: m.commit.clone(),
            event_count: s.event_count,
            lines_read: r.parsed.lines_read,
            sources: s
                .sources
                .iter()
                .map(|x| SourceDto {
                    id: x.id.clone(),
                    kind: x.kind.as_str(),
                    event_count: x.event_count,
                })
                .collect(),
            operations: s
                .operations
                .iter()
                .map(|o| OperationDto {
                    name: o.name.clone(),
                    event_count: o.event_count,
                    instance_count: o.instance_count,
                })
                .collect(),
            gap_count: s.gap_count,
            first_ingest_time: s.first_ingest_time.clone(),
            last_ingest_time: s.last_ingest_time.clone(),
            errors: r.parsed.errors.iter().map(Into::into).collect(),
            errors_omitted: r.parsed.errors_omitted,
            truncated: r.parsed.truncated,
        }
    }
}

impl From<&LoadedSample> for SampleDto {
    fn from(s: &LoadedSample) -> Self {
        let m = &s.manifest;
        Self {
            dto_version: DTO_VERSION,
            sample_id: m.sample_id.clone(),
            title: m.title.clone(),
            summary: m.summary.clone(),
            fixture_version: m.fixture_version.clone(),
            event_schema_version: m.event_schema_version,
            synthetic: m.synthetic,
            runs: s.runs.iter().map(Into::into).collect(),
        }
    }
}

// ---- compare (DTO v1) ------------------------------------------------------

use crate::compare::{
    Comparison, Confidence, DifferenceKind, RowNote, RowStatus, SourceMatch, Verdict,
};
use crate::domain::event::Event;

#[derive(Debug, Serialize)]
pub struct CompareDto {
    pub dto_version: u32,
    pub sample_id: String,
    pub baseline: CompareRunDto,
    pub candidate: CompareRunDto,
    pub volatile_fields: Vec<String>,
    /// `no_difference` | `no_business_difference` | `difference`
    pub verdict: &'static str,
    pub first_difference: Option<FirstDifferenceDto>,
    pub per_source_first: Vec<SourceFirstDto>,
    pub sources: Vec<SourcePairDto>,
    pub operations: Vec<OperationPairDto>,
    pub rows: Vec<RowDto>,
    pub stats: CompareStatsDto,
    /// Human-readable caveats about the inputs (parse errors, truncation).
    pub warnings: Vec<String>,
    /// Set when the rows were sent without payloads (large runs): each row's
    /// payloads come from `compare_row_events` with this key. Absent when the
    /// payloads are inline (small runs, the samples).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payloads_key: Option<String>,
    /// With `payloads_key`: the rows in a compact form and `rows` empty. The
    /// WebView expands them (`src/ipc/contract.ts`, `expandCompactRows`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_compact: Option<CompactRowsDto>,
}

/// Numbers per row in `CompactRowsDto::cols`, in this order:
/// status (0 same, 1 changed, 2 added, 3 missing), confidence (0 unique,
/// 1 inferred, 2 ambiguous), significant (0/1), note (-1 none, 0 extra_attempt,
/// 1 capture_gap, 2 unmatched_operation, 3 unpaired_source), operation
/// (index into `strings`), step (`strings`), source, operation_pair,
/// baseline event index (-1 none), candidate event index (-1 none),
/// field_diffs_truncated (0/1).
pub const COMPACT_ROW_COLS: usize = 11;

/// Correlation keys in `CompactRowsDto::corr`.
pub const CORRELATION_KEYS: [&str; 5] = [
    "operation_id",
    "request_id",
    "trace_id",
    "span_id",
    "parent_span_id",
];

#[derive(Debug, Serialize)]
pub struct CompactRowsDto {
    /// Operation and step names and correlation ids, each once.
    pub strings: Vec<String>,
    /// `COMPACT_ROW_COLS` numbers per row.
    pub cols: Vec<i64>,
    /// Per row: the baseline's then the candidate's correlation as
    /// `[key (CORRELATION_KEYS), strings index]` pairs (for search; the
    /// Inspector loads the full events).
    pub corr: Vec<[Vec<[u32; 2]>; 2]>,
    /// `[row, field diffs]` for the rows that have field diffs.
    pub diffs: Vec<(usize, Vec<FieldDiffDto>)>,
}

/// Packs `rows` (built without payloads) into `CompactRowsDto`.
pub fn compact_rows(rows: Vec<RowDto>) -> CompactRowsDto {
    let mut strings: Vec<String> = Vec::new();
    let mut at: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut intern = |s: &str| -> u32 {
        if let Some(&i) = at.get(s) {
            return i;
        }
        let i = strings.len() as u32;
        strings.push(s.to_owned());
        at.insert(s.to_owned(), i);
        i
    };
    let mut cols = Vec::with_capacity(rows.len() * COMPACT_ROW_COLS);
    let mut corr = Vec::with_capacity(rows.len());
    let mut diffs = Vec::new();
    for r in rows {
        let code =
            |v: &str, all: &[&str]| all.iter().position(|x| *x == v).map_or(-1, |i| i as i64);
        cols.extend([
            code(r.status, &["same", "changed", "added", "missing"]),
            code(r.confidence, &["unique", "inferred", "ambiguous"]),
            i64::from(r.significant),
            r.note.map_or(-1, |n| {
                code(
                    n,
                    &[
                        "extra_attempt",
                        "capture_gap",
                        "unmatched_operation",
                        "unpaired_source",
                    ],
                )
            }),
            i64::from(intern(&r.operation)),
            i64::from(intern(&r.step)),
            r.source as i64,
            r.operation_pair as i64,
            r.baseline.as_ref().map_or(-1, |e| e.index as i64),
            r.candidate.as_ref().map_or(-1, |e| e.index as i64),
            i64::from(r.field_diffs_truncated),
        ]);
        let mut side = |e: &Option<EventDto>| -> Vec<[u32; 2]> {
            let Some(e) = e else { return Vec::new() };
            let c = &e.correlation;
            [
                &c.operation_id,
                &c.request_id,
                &c.trace_id,
                &c.span_id,
                &c.parent_span_id,
            ]
            .into_iter()
            .enumerate()
            .filter_map(|(k, v)| v.as_deref().map(|v| [k as u32, intern(v)]))
            .collect()
        };
        corr.push([side(&r.baseline), side(&r.candidate)]);
        if !r.field_diffs.is_empty() {
            diffs.push((r.index, r.field_diffs));
        }
    }
    CompactRowsDto {
        strings,
        cols,
        corr,
        diffs,
    }
}

#[derive(Debug, Serialize)]
pub struct CompareRunDto {
    pub run_id: String,
    pub label: String,
    pub event_count: usize,
    pub parse_error_count: usize,
}

#[derive(Debug, Serialize)]
pub struct FirstDifferenceDto {
    /// `observed` | `bounded` | `unknown`
    pub kind: &'static str,
    pub row: Option<usize>,
    pub last_equal_row: Option<usize>,
    pub incomplete_rows: Vec<usize>,
    pub earlier_incomplete_rows: Vec<usize>,
    pub confidence: &'static str,
    pub alternatives: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct SourceFirstDto {
    pub source: usize,
    pub row: usize,
}

#[derive(Debug, Serialize)]
pub struct SourcePairDto {
    pub label: String,
    pub kind: &'static str,
    pub baseline_id: Option<String>,
    pub candidate_id: Option<String>,
    /// `id` | `kind` | `unpaired`
    pub matched_by: &'static str,
}

#[derive(Debug, Serialize)]
pub struct OperationPairDto {
    pub name: String,
    pub baseline_op_id: Option<String>,
    pub candidate_op_id: Option<String>,
    pub confidence: &'static str,
    pub alternatives: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct RowDto {
    pub index: usize,
    /// `same` | `changed` | `added` | `missing`
    pub status: &'static str,
    /// `unique` | `inferred` | `ambiguous`
    pub confidence: &'static str,
    pub significant: bool,
    /// `extra_attempt` | `capture_gap` | `unmatched_operation` | `unpaired_source`
    pub note: Option<&'static str>,
    pub operation: String,
    pub step: String,
    pub source: usize,
    pub operation_pair: usize,
    pub baseline: Option<EventDto>,
    pub candidate: Option<EventDto>,
    pub field_diffs: Vec<FieldDiffDto>,
    pub field_diffs_truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct EventDto {
    /// Index in the run's accepted events (file order).
    pub index: usize,
    pub source_id: String,
    pub seq: u64,
    pub source_time: Option<String>,
    pub ingest_time: String,
    pub correlation: crate::domain::event::Correlation,
    /// Absent when the compare was sent without payloads (`payloads_key`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Map<String, serde_json::Value>>,
    pub quality: crate::domain::event::Quality,
}

#[derive(Debug, Serialize)]
pub struct FieldDiffDto {
    pub path: String,
    pub baseline: Option<serde_json::Value>,
    pub candidate: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct CompareStatsDto {
    pub baseline_events: usize,
    pub candidate_events: usize,
    pub same: usize,
    pub changed: usize,
    pub added: usize,
    pub missing: usize,
    pub ambiguous: usize,
}

fn confidence_str(c: Confidence) -> &'static str {
    match c {
        Confidence::Unique => "unique",
        Confidence::Inferred => "inferred",
        Confidence::Ambiguous => "ambiguous",
    }
}

pub fn event_dto(events: &[Event], i: usize, with_payload: bool) -> EventDto {
    let e = &events[i];
    EventDto {
        index: i,
        source_id: e.source.id.clone(),
        seq: e.seq,
        source_time: e.source_time.clone(),
        ingest_time: e.ingest_time.clone(),
        correlation: e.correlation.clone(),
        payload: with_payload.then(|| e.payload.clone()),
        quality: e.quality.clone(),
    }
}

pub struct CompareInputs<'a> {
    pub sample_id: &'a str,
    pub baseline: CompareRunDto,
    pub candidate: CompareRunDto,
    pub baseline_events: &'a [Event],
    pub candidate_events: &'a [Event],
    pub volatile_fields: Vec<String>,
    pub warnings: Vec<String>,
    /// `Some(key)`: leave payloads out, the WebView asks for them by row.
    pub payloads_key: Option<String>,
}

pub fn compare_dto(inputs: CompareInputs<'_>, c: &Comparison) -> CompareDto {
    let (be, ce) = (inputs.baseline_events, inputs.candidate_events);
    let inline = inputs.payloads_key.is_none();
    let mut dto = CompareDto {
        rows_compact: None,
        payloads_key: inputs.payloads_key.clone(),
        dto_version: DTO_VERSION,
        sample_id: inputs.sample_id.to_owned(),
        baseline: inputs.baseline,
        candidate: inputs.candidate,
        volatile_fields: inputs.volatile_fields,
        verdict: match c.verdict {
            Verdict::NoDifference => "no_difference",
            Verdict::NoBusinessDifference => "no_business_difference",
            Verdict::Difference => "difference",
        },
        first_difference: c.first_difference.as_ref().map(|f| FirstDifferenceDto {
            kind: match f.kind {
                DifferenceKind::Observed => "observed",
                DifferenceKind::Bounded => "bounded",
                DifferenceKind::Unknown => "unknown",
            },
            row: f.row,
            last_equal_row: f.last_equal_row,
            incomplete_rows: f.incomplete_rows.clone(),
            earlier_incomplete_rows: f.earlier_incomplete_rows.clone(),
            confidence: confidence_str(f.confidence),
            alternatives: f.alternatives.clone(),
            reason: f.reason.clone(),
        }),
        per_source_first: c
            .per_source_first
            .iter()
            .map(|&(source, row)| SourceFirstDto { source, row })
            .collect(),
        sources: c
            .sources
            .iter()
            .map(|s| SourcePairDto {
                label: s.label.clone(),
                kind: s.kind.as_str(),
                baseline_id: s.baseline_id.clone(),
                candidate_id: s.candidate_id.clone(),
                matched_by: match s.matched_by {
                    SourceMatch::Id => "id",
                    SourceMatch::Kind => "kind",
                    SourceMatch::Unpaired => "unpaired",
                },
            })
            .collect(),
        operations: c
            .operations
            .iter()
            .map(|o| OperationPairDto {
                name: o.name.clone(),
                baseline_op_id: o.baseline_op_id.clone(),
                candidate_op_id: o.candidate_op_id.clone(),
                confidence: confidence_str(o.confidence),
                alternatives: o.alternatives.clone(),
                reason: o.reason.clone(),
            })
            .collect(),
        rows: c
            .rows
            .iter()
            .enumerate()
            .map(|(index, r)| RowDto {
                index,
                status: match r.status {
                    RowStatus::Same => "same",
                    RowStatus::Changed => "changed",
                    RowStatus::Added => "added",
                    RowStatus::Missing => "missing",
                },
                confidence: confidence_str(r.confidence),
                significant: r.significant,
                note: r.note.map(|n| match n {
                    RowNote::ExtraAttempt => "extra_attempt",
                    RowNote::CaptureGap => "capture_gap",
                    RowNote::UnmatchedOperation => "unmatched_operation",
                    RowNote::UnpairedSource => "unpaired_source",
                }),
                operation: r.operation.clone(),
                step: r.step.clone(),
                source: r.source,
                operation_pair: r.operation_pair,
                baseline: r.baseline.map(|i| event_dto(be, i, inline)),
                candidate: r.candidate.map(|i| event_dto(ce, i, inline)),
                field_diffs: r
                    .field_diffs
                    .iter()
                    .map(|d| FieldDiffDto {
                        path: d.path.clone(),
                        baseline: d.baseline.clone(),
                        candidate: d.candidate.clone(),
                    })
                    .collect(),
                field_diffs_truncated: r.field_diffs_truncated,
            })
            .collect(),
        stats: CompareStatsDto {
            baseline_events: c.stats.baseline_events,
            candidate_events: c.stats.candidate_events,
            same: c.stats.same,
            changed: c.stats.changed,
            added: c.stats.added,
            missing: c.stats.missing,
            ambiguous: c.stats.ambiguous,
        },
        warnings: inputs.warnings,
    };
    if !inline {
        dto.rows_compact = Some(compact_rows(std::mem::take(&mut dto.rows)));
    }
    dto
}
