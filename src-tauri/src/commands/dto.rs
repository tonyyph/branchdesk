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
    pub payload: serde_json::Map<String, serde_json::Value>,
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

fn event_dto(events: &[Event], i: usize) -> EventDto {
    let e = &events[i];
    EventDto {
        index: i,
        source_id: e.source.id.clone(),
        seq: e.seq,
        source_time: e.source_time.clone(),
        ingest_time: e.ingest_time.clone(),
        correlation: e.correlation.clone(),
        payload: e.payload.clone(),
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
}

pub fn compare_dto(inputs: CompareInputs<'_>, c: &Comparison) -> CompareDto {
    let (be, ce) = (inputs.baseline_events, inputs.candidate_events);
    CompareDto {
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
                baseline: r.baseline.map(|i| event_dto(be, i)),
                candidate: r.candidate.map(|i| event_dto(ce, i)),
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
    }
}
