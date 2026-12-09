//! Playbooks and retests over IPC. A draft is built from an investigation's
//! pins; a retest evaluates one run of the investigation (sample, recorded
//! live run or imported file) and, only when asked, runs the playbook's
//! saved queries with the request id of the bound milestone.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use super::databases::DbHost;
use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::domain::event::Event;
use crate::domain::playbook::{
    self, DbPin, Evaluation, PlaybookBody, QueryResult, RowPin, Verdict,
};
use crate::storage::playbooks::{Playbook, Retest};
use crate::storage::{Run, Store};

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

/// Events of any run of an investigation.
pub fn run_events(
    store: &mut Store,
    data_dir: &Path,
    run_id: &str,
) -> Result<(Run, Vec<Event>), CommandError> {
    let run = store.run(run_id)?;
    if let (Some(sample), Some(rid)) = (
        run.origin.get("sample_id").and_then(Value::as_str),
        run.origin.get("run_id").and_then(Value::as_str),
    ) {
        let s = crate::sources::sample::load_sample(sample)
            .map_err(|e| invalid(format!("the sample cannot be read: {e}")))?;
        let events = s
            .runs
            .into_iter()
            .find(|r| r.manifest.run_id == rid)
            .map(|r| r.parsed.events)
            .ok_or_else(|| invalid(format!("run {rid} is not in the sample")))?;
        return Ok((run, events));
    }
    let r = super::recorded::read_recorded(store, data_dir, run_id)?;
    Ok((r.run, r.events))
}

#[derive(Debug, Serialize)]
pub struct DraftDto {
    pub dto_version: u32,
    pub name: String,
    pub body: PlaybookBody,
    /// What the draft was made from, e.g. "2 compare pins, 1 database pin".
    pub from: String,
}

/// A first playbook from the investigation's compare-row and database pins.
pub fn draft(
    store: &mut Store,
    data_dir: &Path,
    investigation_id: &str,
) -> Result<DraftDto, CommandError> {
    let view = store.open_investigation(investigation_id)?;
    // events of every run, to find which step sent a pinned request id
    let mut all_events: Vec<Event> = Vec::new();
    for r in &view.runs {
        if let Ok((_, ev)) = run_events(store, data_dir, &r.id) {
            all_events.extend(ev);
        }
    }
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    type BaselineFields = Vec<(String, Value)>;
    let mut rows_owned: Vec<(String, String, BaselineFields)> = Vec::new();
    struct Db {
        query_id: String,
        profile_id: Option<String>,
        name: String,
        param: Option<String>,
        bound: Option<(String, String, Option<String>)>,
        rows: Option<u64>,
    }
    let mut dbs: Vec<Db> = Vec::new();
    for e in &view.evidence {
        match e.kind.as_str() {
            "compare_row" => {
                let (Some(op), Some(step)) = (
                    str_of(&e.snapshot, "operation"),
                    str_of(&e.snapshot, "step"),
                ) else {
                    continue;
                };
                let fields: Vec<(String, Value)> = e
                    .snapshot
                    .get("field_diffs")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|d| {
                                Some((
                                    d.get("path")?.as_str()?.to_owned(),
                                    d.get("baseline").filter(|b| !b.is_null())?.clone(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                rows_owned.push((op, step, fields));
            }
            "db_rows" => {
                let Some(query_id) = str_of(&e.provenance, "query_id") else {
                    continue;
                };
                let q = e.snapshot.get("query");
                let params: Vec<&Value> = q
                    .and_then(|q| q.get("params"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().collect())
                    .unwrap_or_default();
                // the request id the query was run for, if one of the runs sent it
                let mut param = None;
                let mut bound = None;
                if let [p] = params.as_slice() {
                    if let (Some(name), Some(value)) = (str_of(p, "name"), str_of(p, "value")) {
                        let sent = all_events.iter().filter(|ev| {
                            ev.correlation.request_id.as_deref() == Some(value.as_str())
                        });
                        let pick = sent
                            .clone()
                            .find(|ev| ev.step == "http.request")
                            .or_else(|| sent.clone().next());
                        if let Some(ev) = pick {
                            bound = Some((
                                ev.operation.clone(),
                                ev.step.clone(),
                                Some(ev.source.kind.as_str().to_owned()),
                            ));
                            param = Some(name);
                        }
                    }
                }
                dbs.push(Db {
                    query_id,
                    profile_id: str_of(&e.provenance, "profile_id"),
                    name: q
                        .and_then(|q| str_of(q, "name"))
                        .unwrap_or_else(|| "Saved query".into()),
                    param,
                    bound,
                    rows: e.snapshot.get("result_rows").and_then(Value::as_u64),
                });
            }
            _ => {}
        }
    }
    let rows: Vec<RowPin> = rows_owned
        .iter()
        .map(|(op, step, f)| RowPin {
            operation: op,
            step,
            source_kind: None,
            baseline_fields: f.clone(),
        })
        .collect();
    let db_pins: Vec<DbPin> = dbs
        .iter()
        .map(|d| DbPin {
            query_id: &d.query_id,
            profile_id: d.profile_id.as_deref(),
            query_name: &d.name,
            param: d.param.as_deref(),
            bound_to: d
                .bound
                .as_ref()
                .map(|(o, s, k)| (o.as_str(), s.as_str(), k.as_deref())),
            rows: d.rows,
        })
        .collect();
    let body = playbook::draft(&rows, &db_pins);
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    Ok(DraftDto {
        dto_version: DTO_VERSION,
        name: format!("Retest: {}", view.investigation.title),
        body,
        from: format!(
            "{}, {}",
            plural(rows.len(), "compare pin"),
            plural(db_pins.len(), "database pin")
        ),
    })
}

#[derive(Debug, Serialize)]
pub struct PlaybooksDto {
    pub dto_version: u32,
    pub playbooks: Vec<Playbook>,
    pub retests: Vec<Retest>,
}

pub fn playbooks_dto(
    store: &mut Store,
    investigation_id: &str,
) -> Result<PlaybooksDto, CommandError> {
    let inv = store.investigation(investigation_id)?;
    Ok(PlaybooksDto {
        dto_version: DTO_VERSION,
        playbooks: store.playbooks(&inv.workspace_id)?,
        retests: store.retests(investigation_id)?,
    })
}

/// What a retest needs to run a playbook's queries after the store is released.
pub struct QueryJob {
    pub index: usize,
    pub profile: crate::storage::databases::DbProfile,
    pub query: crate::storage::databases::SavedQuery,
    pub value: String,
}

/// What `prepare_retest` returns: the playbook, the run, its evaluation
/// without queries, the query results so far and the queries still to run.
pub type Prepared = (Playbook, Run, Evaluation, Vec<QueryResult>, Vec<QueryJob>);

/// Evaluates the run; with `run_queries`, returns the query jobs to run
/// (anything that cannot run is already an inconclusive result).
pub fn prepare_retest(
    store: &mut Store,
    data_dir: &Path,
    playbook_id: &str,
    investigation_id: &str,
    run_id: &str,
    run_queries: bool,
) -> Result<Prepared, CommandError> {
    let pb = store.playbook(playbook_id)?;
    let (run, events) = run_events(store, data_dir, run_id)?;
    if run.investigation_id != investigation_id {
        return Err(invalid("that run belongs to another investigation"));
    }
    let ev = playbook::evaluate(&pb.body, &events);
    let mut results = Vec::new();
    let mut jobs = Vec::new();
    for (i, q) in pb.body.queries.iter().enumerate() {
        let value = q
            .bind_milestone
            .as_ref()
            .and_then(|m| ev.milestones.iter().find(|r| &r.name == m))
            .and_then(|r| r.request_id.clone());
        let mut res = QueryResult {
            name: q.name.clone(),
            param: q.param.clone(),
            value: value.clone(),
            expect_rows: q.expect_rows,
            rows: None,
            verdict: Verdict::Inconclusive,
            reason: String::new(),
        };
        if !run_queries {
            res.reason = "not run (choose “Also run the saved queries”)".into();
        } else if q.bind_milestone.is_some() && value.is_none() {
            res.reason = format!(
                "no request id for {} in this run",
                q.bind_milestone.as_deref().unwrap_or_default()
            );
        } else {
            let found = (|| -> Result<_, CommandError> {
                let profile = store.db_profile(
                    q.profile_id
                        .as_deref()
                        .ok_or_else(|| invalid("no database connection recorded"))?,
                )?;
                let query = store.db_query(&q.query_id)?;
                Ok((profile, query))
            })();
            match found {
                Err(e) => res.reason = format!("cannot run: {}", e.message),
                Ok((profile, query)) => {
                    let n = query.draft.params.len();
                    let ok = match (&q.param, &value) {
                        (Some(p), Some(_)) => n == 1 && query.draft.params[0].name == *p,
                        (None, _) => n == 0,
                        _ => false,
                    };
                    if ok {
                        jobs.push(QueryJob {
                            index: i,
                            profile,
                            query,
                            value: value.clone().unwrap_or_default(),
                        });
                    } else {
                        res.reason = format!(
                            "the query now has {n} parameter(s); it cannot be filled from the run"
                        );
                    }
                }
            }
        }
        results.push(res);
    }
    Ok((pb, run, ev, results, jobs))
}

/// Applies one query's outcome.
pub fn settle_query(res: &mut QueryResult, outcome: Result<(u64, bool), CommandError>) {
    match outcome {
        Err(e) => {
            res.reason = format!("query failed: {}", e.message);
        }
        Ok((rows, truncated)) => {
            res.rows = Some(rows);
            match res.expect_rows {
                _ if truncated => {
                    res.reason = format!("{rows} rows (row limit reached), cannot tell")
                }
                Some(want) if want == rows => {
                    res.verdict = Verdict::Pass;
                    res.reason = format!("{rows} row(s), as expected");
                }
                Some(want) => {
                    res.verdict = Verdict::Fail;
                    res.reason = format!("expected {want} row(s), got {rows}");
                }
                None => res.reason = format!("{rows} row(s); no expected count"),
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct RetestDto {
    pub dto_version: u32,
    pub retest: Retest,
}

pub async fn retest(
    store: &StoreState,
    data_dir: &Path,
    db: &DbHost,
    playbook_id: &str,
    investigation_id: &str,
    run_id: &str,
    run_queries: bool,
) -> Result<RetestDto, CommandError> {
    let (pb, run, ev, mut results, jobs, extra) = store.with(|s| {
        let (pb, run, ev, results, jobs) = prepare_retest(
            s,
            data_dir,
            playbook_id,
            investigation_id,
            run_id,
            run_queries,
        )?;
        Ok((
            pb,
            run,
            ev,
            results,
            jobs,
            super::backend::redact_fields(s)?,
        ))
    })?;
    for j in jobs {
        let token = format!("retest-{}-{}", crate::capture::now_ms(), j.index);
        let outcome = super::databases::run(db, &token, j.profile, j.query, vec![j.value], &extra)
            .await
            .map(|rec| (rec.result.rows.len() as u64, rec.result.truncated));
        if let Some(r) = results.get_mut(j.index) {
            settle_query(r, outcome);
        }
    }
    let ev = playbook::with_queries(ev, results);
    let retest =
        store.with(|s| Ok(s.add_retest(&pb, investigation_id, &run.id, &run.label, &ev)?))?;
    Ok(RetestDto {
        dto_version: DTO_VERSION,
        retest,
    })
}

// ---- commands -----------------------------------------------------------------

#[tauri::command]
pub async fn playbook_draft(
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    investigation_id: String,
) -> Result<DraftDto, CommandError> {
    store.with(|s| draft(s, &caps.data_dir, &investigation_id))
}

#[tauri::command]
pub async fn playbook_list(
    store: tauri::State<'_, StoreState>,
    investigation_id: String,
) -> Result<PlaybooksDto, CommandError> {
    store.with(|s| playbooks_dto(s, &investigation_id))
}

#[tauri::command]
pub async fn playbook_save(
    store: tauri::State<'_, StoreState>,
    investigation_id: String,
    playbook_id: Option<String>,
    name: String,
    body: PlaybookBody,
) -> Result<Playbook, CommandError> {
    store.with(|s| {
        let inv = s.investigation(&investigation_id)?;
        Ok(s.save_playbook(
            &inv.workspace_id,
            playbook_id.as_deref(),
            Some(&investigation_id),
            &name,
            &body,
        )?)
    })
}

#[tauri::command]
pub async fn playbook_delete(
    store: tauri::State<'_, StoreState>,
    playbook_id: String,
) -> Result<(), CommandError> {
    store.with(|s| Ok(s.delete_playbook(&playbook_id)?))
}

#[tauri::command]
pub async fn retest_run(
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    db: tauri::State<'_, DbHost>,
    playbook_id: String,
    investigation_id: String,
    run_id: String,
    run_queries: bool,
) -> Result<RetestDto, CommandError> {
    retest(
        &store,
        &caps.data_dir,
        &db,
        &playbook_id,
        &investigation_id,
        &run_id,
        run_queries,
    )
    .await
}
