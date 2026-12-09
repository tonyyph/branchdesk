//! Playbooks: what QA does again to check a fix, and what must hold.
//!
//! A playbook is saved from an investigation that already has evidence:
//! QA steps (text), milestones (operation + step that must show up in a
//! run), saved-query references (optionally bound to a milestone's request
//! id) and assertions (a payload field of a milestone equals the value seen
//! in the good run). A retest evaluates a run against it. Missing data is
//! never a pass or a fail: it is `inconclusive`.
//!
//! Pure: no I/O. Commands feed events and query results in.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::event::Event;

pub const PLAYBOOK_SCHEMA: u32 = 1;
const MAX_STEPS: usize = 100;
const MAX_MILESTONES: usize = 50;
const MAX_ASSERTIONS: usize = 100;
const MAX_QUERIES: usize = 20;
const MAX_TEXT: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybookBody {
    pub schema: u32,
    /// What QA does, in order. Plain text.
    pub steps: Vec<String>,
    pub milestones: Vec<Milestone>,
    #[serde(default)]
    pub queries: Vec<QueryRef>,
    pub assertions: Vec<Assertion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Milestone {
    /// Shown to people, e.g. "Merge after refresh". Unique in the playbook.
    pub name: String,
    pub operation: String,
    pub step: String,
    /// `mobile` | `backend` | … ; any source when absent.
    #[serde(default)]
    pub source_kind: Option<String>,
}

/// A saved query to run during a retest (only when the person asks for it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryRef {
    pub query_id: String,
    /// The database connection it was run on when pinned.
    #[serde(default)]
    pub profile_id: Option<String>,
    /// Name when the playbook was saved (the query may be renamed or deleted).
    pub name: String,
    /// The query's parameter filled from `bind_milestone`'s request id.
    #[serde(default)]
    pub param: Option<String>,
    #[serde(default)]
    pub bind_milestone: Option<String>,
    /// Rows expected; no check when absent.
    #[serde(default)]
    pub expect_rows: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assertion {
    pub label: String,
    pub milestone: String,
    /// `payload.after_count`, `payload.rows[0].key`, `payload.rows[len]`.
    pub path: String,
    pub expected: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    Inconclusive,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Inconclusive => "inconclusive",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MilestoneResult {
    pub name: String,
    pub found: usize,
    pub source_id: Option<String>,
    pub seq: Option<u64>,
    pub request_id: Option<String>,
    /// The run lost data right before it (capture gap) or trimmed its fields.
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssertionResult {
    pub label: String,
    pub milestone: String,
    pub path: String,
    pub expected: Value,
    pub actual: Option<Value>,
    pub verdict: Verdict,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryResult {
    pub name: String,
    pub param: Option<String>,
    pub value: Option<String>,
    pub expect_rows: Option<u64>,
    pub rows: Option<u64>,
    pub verdict: Verdict,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evaluation {
    pub verdict: Verdict,
    pub milestones: Vec<MilestoneResult>,
    pub assertions: Vec<AssertionResult>,
    pub queries: Vec<QueryResult>,
    /// One line, e.g. "2 pass, 1 inconclusive (milestone … not in this run)".
    pub summary: String,
}

// ---- validation -------------------------------------------------------------

fn text_ok(what: &str, s: &str, max: usize) -> Result<(), String> {
    if s.trim().is_empty() {
        return Err(format!("{what} cannot be empty"));
    }
    if s.chars().count() > max {
        return Err(format!("{what} is longer than {max} characters"));
    }
    Ok(())
}

pub fn validate(b: &PlaybookBody) -> Result<(), String> {
    if b.schema != PLAYBOOK_SCHEMA {
        return Err(format!("playbook schema {} is not supported", b.schema));
    }
    if b.steps.len() > MAX_STEPS
        || b.milestones.len() > MAX_MILESTONES
        || b.assertions.len() > MAX_ASSERTIONS
        || b.queries.len() > MAX_QUERIES
    {
        return Err(format!(
            "a playbook holds at most {MAX_STEPS} steps, {MAX_MILESTONES} milestones, {MAX_ASSERTIONS} assertions and {MAX_QUERIES} queries"
        ));
    }
    for (i, s) in b.steps.iter().enumerate() {
        text_ok(&format!("step {}", i + 1), s, MAX_TEXT)?;
    }
    let mut names: Vec<&str> = Vec::new();
    for m in &b.milestones {
        text_ok("a milestone name", &m.name, 200)?;
        text_ok(&format!("the operation of {}", m.name), &m.operation, 200)?;
        text_ok(&format!("the step of {}", m.name), &m.step, 200)?;
        if names.contains(&m.name.as_str()) {
            return Err(format!("two milestones are named {:?}", m.name));
        }
        names.push(&m.name);
    }
    for a in &b.assertions {
        text_ok("an assertion label", &a.label, 300)?;
        if !names.contains(&a.milestone.as_str()) {
            return Err(format!(
                "assertion {:?} refers to an unknown milestone {:?}",
                a.label, a.milestone
            ));
        }
        parse_path(&a.path).ok_or_else(|| {
            format!(
                "{:?} is not a field path (payload.name, payload.list[0].id, payload.list[len])",
                a.path
            )
        })?;
    }
    for q in &b.queries {
        text_ok("a query name", &q.name, 200)?;
        if let Some(m) = &q.bind_milestone {
            if !names.contains(&m.as_str()) {
                return Err(format!(
                    "query {:?} is bound to an unknown milestone {m:?}",
                    q.name
                ));
            }
            if q.param.as_deref().is_none_or(|p| p.trim().is_empty()) {
                return Err(format!(
                    "query {:?} is bound to a milestone but names no parameter",
                    q.name
                ));
            }
        }
    }
    Ok(())
}

// ---- paths ------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Seg {
    Key(String),
    Index(usize),
    Len,
}

/// `payload.a.b[0].c` / `payload.list[len]` → segments under `payload`.
fn parse_path(path: &str) -> Option<Vec<Seg>> {
    let rest = path.strip_prefix("payload")?;
    let mut segs = Vec::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                let mut key = String::new();
                while let Some(&n) = chars.peek() {
                    if n == '.' || n == '[' {
                        break;
                    }
                    key.push(n);
                    chars.next();
                }
                if key.is_empty() {
                    return None;
                }
                segs.push(Seg::Key(key));
            }
            '[' => {
                let mut inner = String::new();
                for n in chars.by_ref() {
                    if n == ']' {
                        break;
                    }
                    inner.push(n);
                }
                if inner == "len" {
                    segs.push(Seg::Len);
                } else {
                    segs.push(Seg::Index(inner.parse().ok()?));
                }
            }
            _ => return None,
        }
    }
    if segs.is_empty() || segs[..segs.len() - 1].contains(&Seg::Len) {
        return None;
    }
    Some(segs)
}

/// The value at `path` in an event's payload (`[len]` gives an array's length).
pub fn value_at(payload: &serde_json::Map<String, Value>, path: &str) -> Option<Value> {
    let segs = parse_path(path)?;
    let mut cur: Value = Value::Object(payload.clone());
    for s in segs {
        cur = match (s, cur) {
            (Seg::Key(k), Value::Object(mut m)) => m.remove(&k)?,
            (Seg::Index(i), Value::Array(mut a)) if i < a.len() => a.swap_remove(i),
            (Seg::Len, Value::Array(a)) => Value::from(a.len()),
            _ => return None,
        };
    }
    Some(cur)
}

/// JSON equality where `2` and `2.0` are the same number.
pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-9,
            _ => x == y,
        },
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_value(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

fn truncated(e: &Event, path: &str) -> bool {
    e.quality.truncated_fields.iter().any(|t| {
        let t = t.trim();
        t == "$"
            || t == "payload"
            || path == t
            || path.starts_with(&format!("{t}."))
            || path.starts_with(&format!("{t}["))
    })
}

// ---- evaluation -------------------------------------------------------------

fn matches<'e>(m: &Milestone, events: &'e [Event]) -> Vec<&'e Event> {
    events
        .iter()
        .filter(|e| {
            e.operation == m.operation
                && e.step == m.step
                && m.source_kind
                    .as_deref()
                    .is_none_or(|k| e.source.kind.as_str() == k)
        })
        .collect()
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 80 {
        format!("{}…", s.chars().take(80).collect::<String>())
    } else {
        s
    }
}

/// Evaluates milestones and assertions on a run's events. Query results are
/// added by the caller (`with_queries`), which also settles the verdict.
pub fn evaluate(body: &PlaybookBody, events: &[Event]) -> Evaluation {
    let milestones: Vec<MilestoneResult> = body
        .milestones
        .iter()
        .map(|m| {
            let found = matches(m, events);
            let first = found.first();
            MilestoneResult {
                name: m.name.clone(),
                found: found.len(),
                source_id: first.map(|e| e.source.id.clone()),
                seq: first.map(|e| e.seq),
                request_id: found.iter().find_map(|e| e.correlation.request_id.clone()),
                incomplete: found
                    .iter()
                    .any(|e| e.quality.gap.is_some() || !e.quality.truncated_fields.is_empty()),
            }
        })
        .collect();
    let assertions = body
        .assertions
        .iter()
        .map(|a| {
            let res = |actual: Option<Value>, verdict: Verdict, reason: String| AssertionResult {
                label: a.label.clone(),
                milestone: a.milestone.clone(),
                path: a.path.clone(),
                expected: a.expected.clone(),
                actual,
                verdict,
                reason,
            };
            let Some(m) = body.milestones.iter().find(|m| m.name == a.milestone) else {
                return res(
                    None,
                    Verdict::Inconclusive,
                    format!("milestone {:?} is not in the playbook", a.milestone),
                );
            };
            let found = matches(m, events);
            if found.is_empty() {
                return res(
                    None,
                    Verdict::Inconclusive,
                    format!("{} / {} is not in this run", m.operation, m.step),
                );
            }
            if found.iter().all(|e| truncated(e, &a.path)) {
                return res(
                    None,
                    Verdict::Inconclusive,
                    format!("{} was trimmed from the recorded event", a.path),
                );
            }
            let values: Vec<Value> = found
                .iter()
                .filter(|e| !truncated(e, &a.path))
                .filter_map(|e| value_at(&e.payload, &a.path))
                .collect();
            let Some(last) = values.last().cloned() else {
                return res(
                    None,
                    Verdict::Inconclusive,
                    format!(
                        "{} was not recorded in {} / {}",
                        a.path, m.operation, m.step
                    ),
                );
            };
            let differing = values
                .iter()
                .filter(|v| !same_value(v, &a.expected))
                .count();
            if differing == 0 {
                let n = values.len();
                res(
                    Some(last),
                    Verdict::Pass,
                    if n > 1 {
                        format!("equal in all {n} events")
                    } else {
                        "equal".into()
                    },
                )
            } else if values.len() == 1 {
                res(
                    Some(last),
                    Verdict::Fail,
                    format!("expected {}, got {}", short(&a.expected), short(&values[0])),
                )
            } else {
                let bad = values.iter().find(|v| !same_value(v, &a.expected)).cloned();
                res(
                    bad,
                    Verdict::Fail,
                    format!(
                        "{differing} of {} events differ from {}",
                        values.len(),
                        short(&a.expected)
                    ),
                )
            }
        })
        .collect();
    with_queries(
        Evaluation {
            verdict: Verdict::Inconclusive,
            milestones,
            assertions,
            queries: Vec::new(),
            summary: String::new(),
        },
        Vec::new(),
    )
}

/// Adds query results and computes the overall verdict and summary:
/// any fail → fail; otherwise anything inconclusive (or nothing checked) →
/// inconclusive; otherwise pass.
pub fn with_queries(mut ev: Evaluation, queries: Vec<QueryResult>) -> Evaluation {
    ev.queries = queries;
    let verdicts: Vec<Verdict> = ev
        .assertions
        .iter()
        .map(|a| a.verdict)
        .chain(ev.queries.iter().map(|q| q.verdict))
        .collect();
    let count = |v: Verdict| verdicts.iter().filter(|x| **x == v).count();
    let (pass, fail, inc) = (
        count(Verdict::Pass),
        count(Verdict::Fail),
        count(Verdict::Inconclusive),
    );
    ev.verdict = if fail > 0 {
        Verdict::Fail
    } else if inc > 0 || verdicts.is_empty() {
        Verdict::Inconclusive
    } else {
        Verdict::Pass
    };
    let missing: Vec<&str> = ev
        .milestones
        .iter()
        .filter(|m| m.found == 0)
        .map(|m| m.name.as_str())
        .collect();
    let mut s = if verdicts.is_empty() {
        "nothing to check".to_owned()
    } else {
        format!("{pass} pass, {fail} fail, {inc} inconclusive")
    };
    if !missing.is_empty() {
        s.push_str(&format!("; not in this run: {}", missing.join(", ")));
    }
    if ev.milestones.iter().any(|m| m.incomplete) {
        s.push_str("; some milestones have incomplete data");
    }
    ev.summary = s;
    ev
}

// ---- drafting from evidence --------------------------------------------------

/// A compare-row pin seen as input for a draft.
pub struct RowPin<'a> {
    pub operation: &'a str,
    pub step: &'a str,
    pub source_kind: Option<&'a str>,
    /// (path, baseline value) of the row's field differences.
    pub baseline_fields: Vec<(String, Value)>,
}

/// A database pin: the saved query, its parameter and the milestone whose
/// request id was used (found by the caller in the investigation's runs).
pub struct DbPin<'a> {
    pub query_id: &'a str,
    pub profile_id: Option<&'a str>,
    pub query_name: &'a str,
    pub param: Option<&'a str>,
    pub bound_to: Option<(&'a str, &'a str, Option<&'a str>)>,
    pub rows: Option<u64>,
}

fn milestone_for(
    ms: &mut Vec<Milestone>,
    operation: &str,
    step: &str,
    kind: Option<&str>,
) -> String {
    if let Some(m) = ms
        .iter()
        .find(|m| m.operation == operation && m.step == step && m.source_kind.as_deref() == kind)
    {
        return m.name.clone();
    }
    let mut name = format!("{operation} / {step}");
    if ms.iter().any(|m| m.name == name) {
        name = format!("{name} ({})", kind.unwrap_or("any source"));
    }
    ms.push(Milestone {
        name: name.clone(),
        operation: operation.into(),
        step: step.into(),
        source_kind: kind.map(str::to_owned),
    });
    name
}

/// A first playbook from an investigation's pins: the good run's values of
/// each pinned difference become assertions; each pinned query result
/// becomes a query check bound to the request it was run for.
pub fn draft(rows: &[RowPin], dbs: &[DbPin]) -> PlaybookBody {
    let mut milestones: Vec<Milestone> = Vec::new();
    let mut assertions = Vec::new();
    for r in rows {
        let name = milestone_for(&mut milestones, r.operation, r.step, r.source_kind);
        for (path, value) in r.baseline_fields.iter().take(8) {
            if parse_path(path).is_none() || assertions.len() >= MAX_ASSERTIONS {
                continue;
            }
            let field = path.strip_prefix("payload.").unwrap_or(path);
            assertions.push(Assertion {
                label: format!("{field} is {} (as in the good run)", short(value)),
                milestone: name.clone(),
                path: path.clone(),
                expected: value.clone(),
            });
        }
    }
    let mut queries = Vec::new();
    for d in dbs.iter().take(MAX_QUERIES) {
        let bind = d
            .bound_to
            .map(|(op, step, kind)| milestone_for(&mut milestones, op, step, kind));
        queries.push(QueryRef {
            query_id: d.query_id.into(),
            profile_id: d.profile_id.map(str::to_owned),
            name: d.query_name.into(),
            param: d.param.filter(|_| bind.is_some()).map(str::to_owned),
            bind_milestone: bind,
            expect_rows: d.rows,
        });
    }
    let mut steps: Vec<String> = Vec::new();
    for m in &milestones {
        let s = format!(
            "Do the action that runs {} until {} is logged.",
            m.operation, m.step
        );
        if !steps.contains(&s) {
            steps.push(s);
        }
    }
    if steps.is_empty() {
        steps.push("Describe how to reproduce the problem.".into());
    }
    steps.push("Record the run (Live, Record to disk) or import its run file, then retest it with this playbook.".into());
    PlaybookBody {
        schema: PLAYBOOK_SCHEMA,
        steps,
        milestones,
        queries,
        assertions,
    }
}

#[cfg(test)]
mod tests;
