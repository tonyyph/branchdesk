//! Markdown export of an investigation. The WebView sends choices (which
//! pins, which of their fields, which playbook / retest, title, summary,
//! questions); Rust builds and scrubs the text, the WebView previews exactly
//! that text, and saving re-renders it from the same choices. The file
//! location comes from the native save panel. Each export keeps the text it
//! wrote, so later note edits do not change it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::dto::{CommandError, DTO_VERSION};
use super::recorded::rfc3339;
use super::workspace::StoreState;
use crate::domain::report::{
    Block, CheckLine, EvidenceBlock, ReportInput, RetestBlock, Scrubber, render, value_text,
};
use crate::storage::playbooks::ExportRecord;
use crate::storage::{Evidence, Store};

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EvidenceChoice {
    pub id: String,
    /// Fields to include (see `EvidenceFields::fields`); all when absent.
    #[serde(default)]
    pub fields: Option<Vec<String>>,
    #[serde(default = "yes")]
    pub notes: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExportOptions {
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default = "yes")]
    pub build: bool,
    /// Steps from this playbook.
    #[serde(default)]
    pub playbook_id: Option<String>,
    /// Expected / actual from this retest; from the chosen compare pins otherwise.
    #[serde(default)]
    pub retest_id: Option<String>,
    #[serde(default)]
    pub evidence: Vec<EvidenceChoice>,
    /// Notes not attached to a pin.
    #[serde(default)]
    pub loose_notes: bool,
    #[serde(default)]
    pub questions: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct EvidenceFields {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub created_at: i64,
    /// Selectable fields: compare paths, result columns; empty = all or nothing.
    pub fields: Vec<String>,
    pub notes: usize,
}

#[derive(Debug, Serialize)]
pub struct CatalogDto {
    pub dto_version: u32,
    pub title: String,
    pub evidence: Vec<EvidenceFields>,
    pub loose_notes: usize,
    /// Lines of the notes that end with "?", offered as open questions.
    pub questions: Vec<String>,
    pub exports: Vec<ExportSummary>,
}

#[derive(Debug, Serialize)]
pub struct ExportSummary {
    pub id: String,
    pub file_name: String,
    pub sha256: String,
    pub bytes: usize,
    pub created_at: i64,
}

impl From<&ExportRecord> for ExportSummary {
    fn from(r: &ExportRecord) -> Self {
        Self {
            id: r.id.clone(),
            file_name: r.file_name.clone(),
            sha256: r.sha256.clone(),
            bytes: r.markdown.len(),
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PreviewDto {
    pub dto_version: u32,
    /// The time written in the text; pass it back to save the same text.
    pub exported_at: i64,
    pub markdown: String,
    pub file_name: String,
    pub sha256: String,
}

#[derive(Debug, Serialize)]
pub struct SavedDto {
    pub dto_version: u32,
    pub export: ExportSummary,
    /// Where it was written (shown to the person, who chose it).
    pub path: String,
}

fn when(ms: i64) -> String {
    let s = rfc3339(ms);
    format!("{} {} UTC", &s[..10], &s[11..16])
}

fn fields_of(e: &Evidence) -> Vec<String> {
    match e.kind.as_str() {
        "compare_row" => e
            .snapshot
            .get("field_diffs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|d| d.get("path")?.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        "db_rows" => e
            .snapshot
            .get("columns")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.get("name")?.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn catalog(store: &mut Store, investigation_id: &str) -> Result<CatalogDto, CommandError> {
    let view = store.investigation_view(investigation_id)?;
    let note_count = |id: &str| {
        view.notes
            .iter()
            .filter(|n| n.evidence_id.as_deref() == Some(id))
            .count()
    };
    let mut questions: Vec<String> = Vec::new();
    for n in &view.notes {
        for l in n.body.lines() {
            let l = l.trim().trim_start_matches(['-', '*', ' ']).trim();
            if l.ends_with('?')
                && l.len() > 3
                && !questions.iter().any(|q| q == l)
                && questions.len() < 20
            {
                questions.push(l.to_owned());
            }
        }
    }
    Ok(CatalogDto {
        dto_version: DTO_VERSION,
        title: view.investigation.title.clone(),
        evidence: view
            .evidence
            .iter()
            .map(|e| EvidenceFields {
                id: e.id.clone(),
                title: e.title.clone(),
                kind: e.kind.clone(),
                created_at: e.created_at,
                fields: fields_of(e),
                notes: note_count(&e.id),
            })
            .collect(),
        loose_notes: view
            .notes
            .iter()
            .filter(|n| n.evidence_id.is_none())
            .count(),
        questions,
        exports: store
            .exports(investigation_id)?
            .iter()
            .map(ExportSummary::from)
            .collect(),
    })
}

fn keep(choice: &EvidenceChoice, field: &str) -> bool {
    choice
        .fields
        .as_ref()
        .is_none_or(|f| f.iter().any(|x| x == field))
}

fn evidence_block(
    e: &Evidence,
    choice: &EvidenceChoice,
    notes: Vec<String>,
    sc: &Scrubber,
) -> EvidenceBlock {
    let s = &e.snapshot;
    let mut blocks = Vec::new();
    match e.kind.as_str() {
        "compare_row" => {
            let status = s.get("status").and_then(Value::as_str).unwrap_or("?");
            let confidence = s.get("confidence").and_then(Value::as_str).unwrap_or("?");
            blocks.push(Block::Text(format!(
                "Row status: {status}, pairing {confidence}."
            )));
            let rows: Vec<(String, String, String)> = s
                .get("field_diffs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|d| {
                    let p = d.get("path")?.as_str()?;
                    keep(choice, p).then(|| {
                        (
                            p.to_owned(),
                            value_text(d.get("baseline").map(|v| sc.json(v)).as_ref()),
                            value_text(d.get("candidate").map(|v| sc.json(v)).as_ref()),
                        )
                    })
                })
                .collect();
            blocks.push(Block::Fields(rows));
        }
        "db_rows" => {
            let cols: Vec<(usize, String)> = s
                .get("columns")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(i, c)| {
                    let name = c.get("name")?.as_str()?.to_owned();
                    keep(choice, &name).then_some((i, name))
                })
                .collect();
            let rows: Vec<Vec<String>> = s
                .get("rows")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|r| {
                    cols.iter()
                        .map(|(i, _)| {
                            let c = r.get(*i);
                            match (
                                c.and_then(|c| c.get("kind")).and_then(Value::as_str),
                                c.and_then(|c| c.get("value")).and_then(Value::as_str),
                            ) {
                                (Some("null"), _) => "NULL".to_owned(),
                                (_, Some(v)) => v.to_owned(),
                                (Some(k), None) => format!("({k})"),
                                _ => String::new(),
                            }
                        })
                        .collect()
                })
                .collect();
            if let Some(q) = s.get("query") {
                let params: Vec<String> = q
                    .get("params")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        Some(format!(
                            ":{} = {}",
                            p.get("name")?.as_str()?,
                            p.get("value")?.as_str().unwrap_or("NULL")
                        ))
                    })
                    .collect();
                let db = s
                    .get("database")
                    .and_then(|d| d.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("database");
                let at = s
                    .get("executed_at")
                    .and_then(Value::as_i64)
                    .map(when)
                    .unwrap_or_default();
                blocks.push(Block::Text(format!(
                    "Ran on {db} at {at}{}{}.",
                    if params.is_empty() { "" } else { " with " },
                    params.join(", ")
                )));
                if let Some(sql) = q.get("template").and_then(Value::as_str) {
                    blocks.push(Block::Code {
                        lang: "sql".into(),
                        text: sql.to_owned(),
                    });
                }
            }
            blocks.push(Block::Table {
                columns: cols.into_iter().map(|(_, n)| n).collect(),
                rows,
            });
        }
        "log_lines" => {
            let text: Vec<String> = s
                .get("lines")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|l| l.get("text")?.as_str().map(str::to_owned))
                .collect();
            if let Some(src) = s.get("source").and_then(Value::as_str) {
                blocks.push(Block::Text(format!("From {src}.")));
            }
            blocks.push(Block::Code {
                lang: "text".into(),
                text: text.join("\n"),
            });
        }
        "manual_link" => {
            let side = |k: &str| {
                let x = s.get(k)?;
                Some(format!(
                    "{}: {}",
                    x.get("source")?.as_str()?,
                    x.get("line")?.get("text")?.as_str()?
                ))
            };
            blocks.push(Block::Text(format!(
                "Linked by hand, {} ms apart; no shared id.",
                s.get("delta_ms").and_then(Value::as_i64).unwrap_or(0)
            )));
            blocks.push(Block::Code {
                lang: "text".into(),
                text: [side("a"), side("b")]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n"),
            });
        }
        _ => {
            blocks.push(Block::Code {
                lang: "json".into(),
                text: serde_json::to_string_pretty(&sc.json(s)).unwrap_or_default(),
            });
        }
    }
    EvidenceBlock {
        title: e.title.clone(),
        kind: e.kind.clone(),
        pinned_at: when(e.created_at),
        notes,
        blocks,
    }
}

/// Gathers the report for `opts`. `values` are known secret values to hide.
pub fn build(
    store: &mut Store,
    investigation_id: &str,
    opts: &ExportOptions,
    scrubber: &Scrubber,
    exported_at: i64,
) -> Result<ReportInput, CommandError> {
    if opts.title.chars().count() > 200
        || opts.summary.as_deref().is_some_and(|s| s.len() > 20_000)
        || opts.questions.len() > 50
        || opts.questions.iter().any(|q| q.len() > 2000)
    {
        return Err(invalid(
            "title ≤ 200 characters, summary ≤ 20 000, at most 50 questions of ≤ 2 000",
        ));
    }
    let view = store.investigation_view(investigation_id)?;
    let mut build = Vec::new();
    if opts.build {
        build.push((
            "Branch Desk".into(),
            format!(
                "{} ({})",
                env!("CARGO_PKG_VERSION"),
                if cfg!(debug_assertions) {
                    "debug build"
                } else {
                    "release build"
                }
            ),
        ));
        // the runs this report talks about: the retest's and the compared ones
        let mut wanted: Vec<String> = Vec::new();
        if let Some(id) = opts.retest_id.as_deref() {
            wanted.push(store.retest(id)?.run_id);
        }
        for c in &opts.evidence {
            if let Some(e) = view
                .evidence
                .iter()
                .find(|e| e.id == c.id && e.kind == "compare_row")
            {
                let a = e.provenance.get("anchor");
                for k in ["baseline_run_id", "candidate_run_id"] {
                    if let Some(rid) = a.and_then(|a| a.get(k)).and_then(Value::as_str) {
                        if let Some(r) = view.runs.iter().find(|r| {
                            r.id == rid
                                || r.origin.get("run_id").and_then(Value::as_str) == Some(rid)
                        }) {
                            wanted.push(r.id.clone());
                        }
                    }
                }
            }
        }
        let all = wanted.is_empty();
        for g in store
            .latest_git_snapshots(investigation_id)?
            .into_iter()
            .filter(|g| all || g.run_id.as_ref().is_some_and(|id| wanted.contains(id)))
        {
            let run = view
                .runs
                .iter()
                .find(|r| Some(&r.id) == g.run_id.as_ref())
                .map(|r| r.label.clone())
                .unwrap_or_default();
            let head = g.data.get("head");
            let short = head
                .and_then(|h| h.get("short"))
                .and_then(Value::as_str)
                .unwrap_or("no commit");
            let branch = head
                .and_then(|h| h.get("branch"))
                .and_then(Value::as_str)
                .unwrap_or("detached");
            let counts = g.data.get("counts");
            let changed: u64 = ["staged", "unstaged", "untracked"]
                .iter()
                .filter_map(|k| counts.and_then(|c| c.get(*k)).and_then(Value::as_u64))
                .sum();
            build.push((
                format!("Commit for {run}"),
                format!(
                    "{short} on {branch}{}",
                    if changed > 0 {
                        format!(", {changed} uncommitted change(s)")
                    } else {
                        String::new()
                    }
                ),
            ));
        }
        for r in view
            .runs
            .iter()
            .filter(|r| r.persistence == "recorded" && (all || wanted.contains(&r.id)))
            .take(12)
        {
            let kind = r
                .origin
                .get("kind")
                .and_then(Value::as_str)
                .or(r.origin.get("sample_id").map(|_| "sample"))
                .unwrap_or("run");
            let sources: Vec<&str> = r.sources.iter().map(|s| s.source_id.as_str()).collect();
            let sources = if sources.is_empty() {
                "no sources".to_owned()
            } else {
                format!("sources {}", sources.join(", "))
            };
            build.push((
                format!("Run {}", r.label),
                format!("{kind}, {} events, {sources}", r.event_count),
            ));
        }
    }
    let playbook = opts
        .playbook_id
        .as_deref()
        .map(|id| store.playbook(id))
        .transpose()?;
    let retest = opts
        .retest_id
        .as_deref()
        .map(|id| store.retest(id))
        .transpose()?;
    if retest
        .as_ref()
        .is_some_and(|r| r.investigation_id != investigation_id)
    {
        return Err(invalid("that retest belongs to another investigation"));
    }
    let mut checks = Vec::new();
    if let Some(rt) = &retest {
        for a in &rt.result.assertions {
            checks.push(CheckLine {
                label: format!("{} ({})", a.label, a.milestone),
                expected: value_text(Some(&scrubber.json(&a.expected))),
                actual: value_text(a.actual.as_ref().map(|v| scrubber.json(v)).as_ref()),
                result: format!("{} — {}", a.verdict.as_str(), a.reason),
            });
        }
        for q in &rt.result.queries {
            checks.push(CheckLine {
                label: format!(
                    "Query {}{}",
                    q.name,
                    q.value
                        .as_ref()
                        .map(|v| format!(" for {v}"))
                        .unwrap_or_default()
                ),
                expected: q
                    .expect_rows
                    .map(|n| format!("{n} row(s)"))
                    .unwrap_or_else(|| "—".into()),
                actual: q
                    .rows
                    .map(|n| format!("{n} row(s)"))
                    .unwrap_or_else(|| "—".into()),
                result: format!("{} — {}", q.verdict.as_str(), q.reason),
            });
        }
    }
    let mut evidence = Vec::new();
    for c in &opts.evidence {
        let e = view
            .evidence
            .iter()
            .find(|e| e.id == c.id)
            .ok_or_else(|| invalid("a chosen pin is not in this investigation"))?;
        if retest.is_none() && e.kind == "compare_row" {
            for d in e
                .snapshot
                .get("field_diffs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(p) = d.get("path").and_then(Value::as_str) else {
                    continue;
                };
                if keep(c, p) {
                    checks.push(CheckLine {
                        label: format!("{}: {p}", e.title),
                        expected: value_text(d.get("baseline").map(|v| scrubber.json(v)).as_ref()),
                        actual: value_text(d.get("candidate").map(|v| scrubber.json(v)).as_ref()),
                        result: "differs (baseline = expected)".into(),
                    });
                }
            }
        }
        let notes = if c.notes {
            view.notes
                .iter()
                .filter(|n| n.evidence_id.as_deref() == Some(e.id.as_str()))
                .map(|n| n.body.clone())
                .collect()
        } else {
            Vec::new()
        };
        evidence.push(evidence_block(e, c, notes, scrubber));
    }
    if opts.loose_notes {
        let notes: Vec<String> = view
            .notes
            .iter()
            .filter(|n| n.evidence_id.is_none())
            .map(|n| n.body.clone())
            .collect();
        if !notes.is_empty() {
            evidence.push(EvidenceBlock {
                title: "Notes".into(),
                kind: "note".into(),
                pinned_at: when(view.investigation.updated_at),
                notes,
                blocks: Vec::new(),
            });
        }
    }
    Ok(ReportInput {
        title: if opts.title.trim().is_empty() {
            view.investigation.title.clone()
        } else {
            opts.title.clone()
        },
        app_version: env!("CARGO_PKG_VERSION").into(),
        exported_at: when(exported_at),
        summary: opts.summary.clone(),
        build,
        steps: playbook
            .as_ref()
            .map(|p| p.body.steps.clone())
            .unwrap_or_default(),
        checks,
        retest: retest.as_ref().map(|r| RetestBlock {
            playbook: playbook
                .as_ref()
                .filter(|p| p.id == r.playbook_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| r.playbook_id.clone()),
            run_label: r.run_label.clone(),
            verdict: r.verdict.as_str().into(),
            summary: r.result.summary.clone(),
            at: when(r.created_at),
        }),
        evidence,
        questions: opts
            .questions
            .iter()
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty())
            .collect(),
    })
}

pub fn file_name_for(title: &str) -> String {
    let mut s: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-');
    let s: String = s.chars().take(60).collect();
    format!(
        "{}.md",
        if s.is_empty() {
            "investigation"
        } else {
            s.trim_end_matches('-')
        }
    )
}

pub fn preview(
    store: &mut Store,
    investigation_id: &str,
    opts: &ExportOptions,
    sc: &Scrubber,
    now: i64,
) -> Result<PreviewDto, CommandError> {
    let input = build(store, investigation_id, opts, sc, now)?;
    let markdown = render(&input, sc);
    let sha256 = format!("{:x}", Sha256::digest(markdown.as_bytes()));
    Ok(PreviewDto {
        dto_version: DTO_VERSION,
        exported_at: now,
        file_name: file_name_for(&input.title),
        markdown,
        sha256,
    })
}

/// The preview being saved: its time and the hash of its text.
#[derive(Debug, Clone, Deserialize)]
pub struct Previewed {
    pub exported_at: i64,
    pub sha256: String,
}

fn check_previewed(p: &Previewed) -> Result<(), CommandError> {
    let now = crate::capture::now_ms();
    if p.exported_at > now + 60_000 || p.exported_at < now - 24 * 3_600_000 {
        return Err(CommandError {
            code: "preview_outdated",
            message: "the preview is too old; preview again".into(),
        });
    }
    Ok(())
}

/// Writes exactly the previewed text to `path` and records it. If anything
/// changed since the preview (a note edited, a pin deleted), nothing is written.
pub fn save_to(
    store: &mut Store,
    investigation_id: &str,
    opts: &ExportOptions,
    sc: &Scrubber,
    previewed: &Previewed,
    path: &Path,
) -> Result<SavedDto, CommandError> {
    let p = preview(store, investigation_id, opts, sc, previewed.exported_at)?;
    if p.sha256 != previewed.sha256 {
        return Err(CommandError {
            code: "preview_outdated",
            message:
                "the investigation changed since the preview; check the new preview and save again"
                    .into(),
        });
    }
    let path = if path.extension().is_none() {
        path.with_extension("md")
    } else {
        path.to_path_buf()
    };
    std::fs::write(&path, p.markdown.as_bytes())
        .map_err(|e| invalid(format!("the file could not be written: {}", e.kind())))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(p.file_name);
    let rec = store.add_export(
        investigation_id,
        &file_name,
        &p.markdown,
        &json!(opts),
        &p.sha256,
    )?;
    Ok(SavedDto {
        dto_version: DTO_VERSION,
        export: ExportSummary::from(&rec),
        path: path.display().to_string(),
    })
}

fn scrubber(
    store: &mut Store,
    caps: &super::capture::CaptureHost,
) -> Result<Scrubber, CommandError> {
    Ok(Scrubber::new(
        super::backend::redact_fields(store)?,
        caps.supervisor.known_secrets(),
    ))
}

// ---- commands ------------------------------------------------------------------

#[tauri::command]
pub async fn export_catalog(
    store: tauri::State<'_, StoreState>,
    investigation_id: String,
) -> Result<CatalogDto, CommandError> {
    store.with(|s| catalog(s, &investigation_id))
}

#[tauri::command]
pub async fn export_preview(
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
    options: ExportOptions,
) -> Result<PreviewDto, CommandError> {
    store.with(|s| {
        let sc = scrubber(s, &caps)?;
        preview(
            s,
            &investigation_id,
            &options,
            &sc,
            crate::capture::now_ms(),
        )
    })
}

/// Smoke only: the save panel cannot be driven from the WebView; the smoke
/// script names a directory and the default file name is used. A file
/// `cancel-once` in it stands for one closed panel (`Some(None)`).
pub(crate) fn smoke_target(file_name: &str) -> Option<Option<PathBuf>> {
    if !super::SMOKE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let dir = PathBuf::from(crate::harness::var_os("BRANCHDESK_SMOKE_EXPORT_DIR")?);
    if std::fs::remove_file(dir.join("cancel-once")).is_ok() {
        return Some(None);
    }
    Some(Some(dir.join(file_name)))
}

/// Opens the save panel; `None` when the person cancels (nothing written, nothing recorded).
#[tauri::command]
pub async fn export_save<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
    options: ExportOptions,
    previewed: Previewed,
) -> Result<Option<SavedDto>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    check_previewed(&previewed)?;
    let name = store.with(|s| {
        let sc = scrubber(s, &caps)?;
        let p = preview(s, &investigation_id, &options, &sc, previewed.exported_at)?;
        if p.sha256 != previewed.sha256 {
            return Err(CommandError { code: "preview_outdated", message: "the investigation changed since the preview; check the new preview and save again".into() });
        }
        Ok(p.file_name)
    })?;
    let path = match smoke_target(&name) {
        Some(Some(p)) => p,
        Some(None) => return Ok(None),
        None => {
            let Some(picked) = app
                .dialog()
                .file()
                .set_title("Export investigation as Markdown")
                .set_file_name(&name)
                .add_filter("Markdown", &["md"])
                .blocking_save_file()
            else {
                return Ok(None);
            };
            picked.into_path().map_err(|e| invalid(e.to_string()))?
        }
    };
    store.with(|s| {
        let sc = scrubber(s, &caps)?;
        save_to(s, &investigation_id, &options, &sc, &previewed, &path).map(Some)
    })
}

/// The exact text of an earlier export.
#[tauri::command]
pub async fn export_get(
    store: tauri::State<'_, StoreState>,
    export_id: String,
) -> Result<ExportRecord, CommandError> {
    store.with(|s| Ok(s.export_record(&export_id)?))
}
