//! Built-in offline sample. The fixture files are embedded at compile time so
//! the bundled app opens the same bytes that tests read from the repo.

use std::io::Cursor;

use serde::Deserialize;

use crate::domain::run::{RunStats, run_stats};
use crate::sources::jsonl::{ParseError, ParseLimits, ParseOutput, parse_jsonl};

pub const SAMPLE_ID: &str = "foreground-duplicate-tx";

macro_rules! fixture {
    ($path:literal) => {
        (
            $path,
            include_str!(concat!(
                "../../../fixtures/foreground-duplicate-tx/v1/",
                $path
            )),
        )
    };
}

const FILES: &[(&str, &str)] = &[
    fixture!("manifest.json"),
    fixture!("runs/good.jsonl"),
    fixture!("runs/bad.jsonl"),
    fixture!("runs/bad-missing-snapshot.jsonl"),
    fixture!("runs/good-retry.jsonl"),
    fixture!("runs/bad-parallel.jsonl"),
    fixture!("runs/bad-malformed-line.jsonl"),
    fixture!("runs/unsupported-version.jsonl"),
];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub manifest_version: u32,
    pub sample_id: String,
    pub fixture_version: String,
    pub event_schema_version: u64,
    pub title: String,
    pub summary: String,
    pub synthetic: bool,
    pub runs: Vec<ManifestRun>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestRun {
    pub run_id: String,
    pub label: String,
    pub role: RunRole,
    pub file: String,
    pub device: String,
    pub app_build: String,
    pub commit: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunRole {
    Baseline,
    Candidate,
    Variant,
}

#[derive(Debug)]
pub struct LoadedRun {
    pub manifest: ManifestRun,
    pub parsed: ParseOutput,
    pub stats: RunStats,
}

#[derive(Debug)]
pub struct LoadedSample {
    pub manifest: Manifest,
    pub runs: Vec<LoadedRun>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SampleError {
    UnknownSample(String),
    BadManifest(String),
    MissingFile(String),
}

impl std::fmt::Display for SampleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownSample(id) => write!(f, "unknown sample {id:?}"),
            Self::BadManifest(m) => write!(f, "sample manifest is invalid: {m}"),
            Self::MissingFile(p) => write!(f, "sample file {p:?} is not bundled"),
        }
    }
}

fn file(path: &str) -> Result<&'static str, SampleError> {
    FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, c)| *c)
        .ok_or_else(|| SampleError::MissingFile(path.to_owned()))
}

pub fn load_sample(sample_id: &str) -> Result<LoadedSample, SampleError> {
    if sample_id != SAMPLE_ID {
        return Err(SampleError::UnknownSample(sample_id.to_owned()));
    }
    let manifest: Manifest = serde_json::from_str(file("manifest.json")?)
        .map_err(|e| SampleError::BadManifest(e.to_string()))?;
    if manifest.sample_id != SAMPLE_ID || manifest.manifest_version != 1 {
        return Err(SampleError::BadManifest(
            "sample_id or manifest_version mismatch".into(),
        ));
    }
    let runs = manifest
        .runs
        .iter()
        .map(|m| {
            let content = file(&m.file)?;
            let parsed = parse_jsonl(
                Cursor::new(content.as_bytes()),
                ParseLimits::default(),
                Some(&m.run_id),
            )
            .expect("reading from memory cannot fail");
            let stats = run_stats(&parsed.events);
            Ok(LoadedRun {
                manifest: m.clone(),
                parsed,
                stats,
            })
        })
        .collect::<Result<Vec<_>, SampleError>>()?;
    Ok(LoadedSample { manifest, runs })
}

impl LoadedRun {
    pub fn errors(&self) -> &[ParseError] {
        &self.parsed.errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Hand-written expectations, independent of the parser.
    fn expected_parse() -> Value {
        serde_json::from_str(include_str!(
            "../../../fixtures/foreground-duplicate-tx/v1/expected/parse.json"
        ))
        .unwrap()
    }

    #[test]
    fn every_manifest_run_matches_hand_written_expectations() {
        let sample = load_sample(SAMPLE_ID).unwrap();
        let expected = expected_parse();
        let expected_runs = expected["runs"].as_object().unwrap();
        assert_eq!(sample.runs.len(), expected_runs.len());

        for run in &sample.runs {
            let id = &run.manifest.run_id;
            let exp = &expected_runs[id];
            assert_eq!(
                run.parsed.events.len() as u64,
                exp["events"].as_u64().unwrap(),
                "{id}: event count"
            );

            let exp_errors = exp["errors"].as_array().unwrap();
            assert_eq!(
                run.errors().len(),
                exp_errors.len(),
                "{id}: {:?}",
                run.errors()
            );
            for (got, want) in run.errors().iter().zip(exp_errors) {
                assert_eq!(got.line as u64, want["line"].as_u64().unwrap(), "{id}");
                assert_eq!(
                    got.byte_offset,
                    want["byte_offset"].as_u64().unwrap(),
                    "{id}"
                );
                assert_eq!(got.kind.as_str(), want["kind"].as_str().unwrap(), "{id}");
                if let Some(found) = want.get("found") {
                    assert!(got.message.contains(&format!("schema_version {found}")));
                }
            }

            if let Some(sources) = exp.get("sources").and_then(Value::as_object) {
                for (sid, count) in sources {
                    let s = run.stats.sources.iter().find(|s| &s.id == sid).unwrap();
                    assert_eq!(s.event_count as u64, count.as_u64().unwrap(), "{id}/{sid}");
                }
                assert_eq!(run.stats.sources.len(), sources.len(), "{id}");
            }
            let gaps = exp.get("gaps").and_then(Value::as_u64).unwrap_or(0);
            assert_eq!(run.stats.gap_count as u64, gaps, "{id}: gaps");
            assert_eq!(run.stats.seq_regressions, 0, "{id}: seq");
        }
    }

    #[test]
    fn good_and_bad_share_story_but_not_ids_or_clock() {
        let s = load_sample(SAMPLE_ID).unwrap();
        let get = |id: &str| s.runs.iter().find(|r| r.manifest.run_id == id).unwrap();
        let (good, bad) = (get("good"), get("bad"));
        assert_eq!(good.manifest.role, RunRole::Baseline);
        assert_eq!(bad.manifest.role, RunRole::Candidate);

        let steps = |r: &LoadedRun| -> Vec<(String, String, String)> {
            r.parsed
                .events
                .iter()
                .map(|e| (e.source.id.clone(), e.operation.clone(), e.step.clone()))
                .collect()
        };
        assert_eq!(steps(good), steps(bad), "same milestones in the same order");

        let op_ids = |r: &LoadedRun| -> Vec<Option<String>> {
            r.parsed
                .events
                .iter()
                .map(|e| e.correlation.operation_id.clone())
                .collect()
        };
        assert!(
            op_ids(good)
                .iter()
                .zip(op_ids(bad))
                .all(|(a, b)| a.is_none() || a.as_ref() != b.as_ref()),
            "operation ids must differ between runs"
        );

        // backend answers one transaction in both runs; cache differs.
        for r in [good, bad] {
            let resp = r
                .parsed
                .events
                .iter()
                .find(|e| {
                    e.source.id == "backend.api"
                        && e.operation == "refresh_transactions"
                        && e.step == "http.response"
                })
                .unwrap();
            assert_eq!(
                resp.payload["body"]["transactions"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
        // Count Demo Coffee entries (client_ref cr_55) in a step's list payload.
        let demo_coffee = |r: &LoadedRun, step: &str, list: &str| -> usize {
            let e = r.parsed.events.iter().find(|e| e.step == step).unwrap();
            e.payload
                .get(list)
                .or_else(|| e.payload["after"].get(list))
                .and_then(Value::as_array)
                .unwrap()
                .iter()
                .filter(|t| t["client_ref"] == "cr_55" || t["label"] == "Demo Coffee")
                .count()
        };
        assert_eq!(demo_coffee(good, "cache.merge", "transactions"), 1);
        assert_eq!(demo_coffee(bad, "cache.merge", "transactions"), 2);
        assert_eq!(demo_coffee(good, "render.list", "rows"), 1);
        assert_eq!(demo_coffee(bad, "render.list", "rows"), 2);
    }

    #[test]
    fn unknown_sample_is_an_error() {
        assert_eq!(
            load_sample("nope").unwrap_err(),
            SampleError::UnknownSample("nope".into())
        );
    }

    #[test]
    fn every_bundled_file_is_referenced_by_the_manifest() {
        let s = load_sample(SAMPLE_ID).unwrap();
        for (path, _) in FILES.iter().skip(1) {
            assert!(
                s.manifest.runs.iter().any(|r| r.file == *path),
                "{path} not in manifest"
            );
        }
    }
}
