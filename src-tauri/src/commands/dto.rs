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
