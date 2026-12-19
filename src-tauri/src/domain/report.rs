//! Markdown handoff report. Pure: the caller gathers what the person chose;
//! everything passes through `Scrubber` here, the last step before text
//! leaves Branch Desk (file, preview, export record).
//!
//! Escaping: inline text escapes Markdown syntax and never breaks a line;
//! code blocks use a fence longer than any backtick run inside them;
//! table cells escape `|`.

use serde::Serialize;
use serde_json::Value;

use super::event::REDACTED;
use super::sanitize::{redact, redact_line};

// ---- redaction --------------------------------------------------------------

/// Hides secrets in text and JSON: secret-looking keys and `key=value`
/// pairs, `Bearer …` credentials, configured field names, and known secret
/// values (e.g. Keychain values used in this session).
#[derive(Debug, Clone, Default)]
pub struct Scrubber {
    pub fields: Vec<String>,
    /// Longest first; values shorter than 4 characters are ignored.
    pub values: Vec<String>,
}

impl Scrubber {
    pub fn new(fields: Vec<String>, mut values: Vec<String>) -> Self {
        values.retain(|v| v.len() >= 4);
        values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        values.dedup();
        Self {
            fields: fields
                .into_iter()
                .map(|f| f.trim().to_ascii_lowercase())
                .filter(|f| !f.is_empty())
                .collect(),
            values,
        }
    }

    pub fn text(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&redact_line(line).0);
        }
        let mut out = hide_bearer(&out);
        for f in &self.fields {
            out = hide_field_text(&out, f);
        }
        for v in &self.values {
            if out.contains(v.as_str()) {
                out = out.replace(v.as_str(), REDACTED);
            }
        }
        out
    }

    pub fn json(&self, v: &Value) -> Value {
        let mut v = v.clone();
        redact(&mut v);
        self.walk(&mut v);
        v
    }

    fn walk(&self, v: &mut Value) {
        match v {
            Value::Object(m) => {
                for (k, val) in m.iter_mut() {
                    if self.fields.iter().any(|f| f.eq_ignore_ascii_case(k)) && !val.is_null() {
                        *val = Value::String(REDACTED.into());
                    } else {
                        self.walk(val);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.walk(x)),
            Value::String(s) => *s = self.text(s),
            _ => {}
        }
    }
}

/// `Bearer abc…` / `Basic abc…` anywhere in text.
pub(crate) fn hide_bearer(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let lower = rest.to_ascii_lowercase();
        let hit = ["bearer ", "basic "]
            .iter()
            .filter_map(|p| lower.find(p).map(|i| (i, p.len())))
            .min();
        let Some((at, plen)) = hit else {
            out.push_str(rest);
            return out;
        };
        let start = at + plen;
        let tail = &rest[start..];
        if let Some(after) = tail.strip_prefix(REDACTED) {
            out.push_str(&rest[..start + REDACTED.len()]);
            rest = after;
            continue;
        }
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']'))
            .unwrap_or(tail.len());
        let token = &tail[..end];
        out.push_str(&rest[..start]);
        if token.len() >= 8 && token != REDACTED {
            out.push_str(REDACTED);
        } else {
            out.push_str(token);
        }
        rest = &tail[end..];
    }
}

/// `field=value` / `field: value` for a configured field name.
fn hide_field_text(s: &str, field: &str) -> String {
    let mut text = s.to_owned();
    for sep in ["=", ": ", ":"] {
        let pat = format!("{field}{sep}");
        let mut from = 0;
        while let Some(pos) = text[from..].to_ascii_lowercase().find(&pat) {
            let start = from + pos + pat.len();
            let rest = &text[start..];
            let end = rest
                .find([' ', ',', '&', ';', '"', '\n'])
                .unwrap_or(rest.len());
            if &rest[..end] == REDACTED || end == 0 {
                from = start;
                continue;
            }
            text = format!("{}{REDACTED}{}", &text[..start], &rest[end..]);
            from = start + REDACTED.len();
        }
    }
    text
}

// ---- escaping ---------------------------------------------------------------

/// One line of inline Markdown: syntax characters escaped, line breaks
/// turned into spaces, so user text cannot start a heading, list, table,
/// link or HTML tag.
pub fn inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\r' => {}
            '\n' | '\t' => out.push(' '),
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '!' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// `inline` for text that starts a line: a leading `-`, `+`, `=` or `1.` /
/// `1)` would otherwise start a list or underline a heading.
pub fn line_start(s: &str) -> String {
    let out = inline(s);
    let t = out.trim_start().to_owned();
    if t.starts_with(['-', '+', '=']) {
        return format!("\\{t}");
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && matches!(t[digits..].chars().next(), Some('.' | ')')) {
        return format!("{}\\{}", &t[..digits], &t[digits..]);
    }
    out
}

/// Inline code: a backtick run longer than any inside.
pub fn code_span(s: &str) -> String {
    let s = s.replace(['\n', '\r'], " ");
    let n = longest_run(&s, '`') + 1;
    let ticks = "`".repeat(n);
    let pad = if s.starts_with('`') || s.ends_with('`') || s.is_empty() {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{s}{pad}{ticks}")
}

/// A fenced block that cannot be closed early by its content.
pub fn code_block(lang: &str, s: &str) -> String {
    let n = (longest_run(s, '`') + 1).max(3);
    let fence = "`".repeat(n);
    let lang: String = lang.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let body = s.trim_end_matches('\n');
    format!("{fence}{lang}\n{body}\n{fence}\n")
}

fn longest_run(s: &str, ch: char) -> usize {
    let (mut best, mut cur) = (0, 0);
    for c in s.chars() {
        if c == ch {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn cell(s: &str) -> String {
    let t = inline(s);
    if t.is_empty() { " ".into() } else { t }
}

/// A JSON value as table text: strings without quotes, the rest as JSON.
pub fn value_text(v: Option<&Value>) -> String {
    match v {
        None => "—".into(),
        Some(Value::String(s)) => format!("\"{s}\""),
        Some(Value::Null) => "null".into(),
        Some(v) => {
            let s = v.to_string();
            if s.chars().count() > 200 {
                format!("{}…", s.chars().take(200).collect::<String>())
            } else {
                s
            }
        }
    }
}

// ---- report -----------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CheckLine {
    pub label: String,
    pub expected: String,
    pub actual: String,
    /// `pass` | `fail` | `inconclusive` | `differs`
    pub result: String,
}

#[derive(Debug, Clone, Serialize)]
pub enum Block {
    /// path, baseline, candidate
    Fields(Vec<(String, String, String)>),
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Code {
        lang: String,
        text: String,
    },
    Text(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct EvidenceBlock {
    pub title: String,
    pub kind: String,
    pub pinned_at: String,
    pub notes: Vec<String>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetestBlock {
    pub playbook: String,
    pub run_label: String,
    pub verdict: String,
    pub summary: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportInput {
    pub title: String,
    pub app_version: String,
    pub exported_at: String,
    pub summary: Option<String>,
    /// (label, value), e.g. ("Commit", "abc1234 on fix/dedupe")
    pub build: Vec<(String, String)>,
    pub steps: Vec<String>,
    pub checks: Vec<CheckLine>,
    pub retest: Option<RetestBlock>,
    pub evidence: Vec<EvidenceBlock>,
    pub questions: Vec<String>,
}

/// Renders the report. Every piece of text is scrubbed and escaped here.
pub fn render(r: &ReportInput, sc: &Scrubber) -> String {
    let t = |s: &str| inline(&sc.text(s));
    let mut out = String::new();
    let title = if r.title.trim().is_empty() {
        "Investigation".to_owned()
    } else {
        r.title.clone()
    };
    out.push_str(&format!("# {}\n\n", t(&title)));
    out.push_str(&format!(
        "Exported from Branch Desk {} on {}.\n\n",
        t(&r.app_version),
        t(&r.exported_at)
    ));
    if let Some(s) = r.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str("## Summary\n\n");
        for para in sc.text(s).split("\n\n").filter(|p| !p.trim().is_empty()) {
            let lines: Vec<String> = para.lines().map(line_start).collect();
            // hard breaks keep the person's lines
            out.push_str(&format!("{}\n\n", lines.join("  \n")));
        }
    }
    if !r.build.is_empty() {
        out.push_str("## Build and commit\n\n");
        for (k, v) in &r.build {
            out.push_str(&format!("- {}: {}\n", t(k), t(v)));
        }
        out.push('\n');
    }
    if !r.steps.is_empty() {
        out.push_str("## Steps to reproduce\n\n");
        for (i, s) in r.steps.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", i + 1, t(s)));
        }
        out.push('\n');
    }
    if !r.checks.is_empty() {
        out.push_str(
            "## Expected and actual\n\n| Check | Expected | Actual | Result |\n|---|---|---|---|\n",
        );
        for c in &r.checks {
            out.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                cell(&sc.text(&c.label)),
                cell(&sc.text(&c.expected)),
                cell(&sc.text(&c.actual)),
                cell(&c.result)
            ));
        }
        out.push('\n');
    }
    if let Some(rt) = &r.retest {
        out.push_str("## Retest\n\n");
        out.push_str(&format!(
            "- Playbook: {}\n- Run: {}\n- Result: **{}** ({})\n- At: {}\n\n",
            t(&rt.playbook),
            t(&rt.run_label),
            t(&rt.verdict),
            t(&rt.summary),
            t(&rt.at)
        ));
    }
    if !r.evidence.is_empty() {
        out.push_str("## Evidence\n\n");
        for e in &r.evidence {
            out.push_str(&format!("### {}\n\n", t(&e.title)));
            out.push_str(&format!(
                "{} · pinned {}\n\n",
                code_span(&sc.text(&e.kind)),
                t(&e.pinned_at)
            ));
            for n in &e.notes {
                for line in sc.text(n).lines() {
                    out.push_str(&format!("> {}  \n", line_start(line)));
                }
                out.push('\n');
            }
            for b in &e.blocks {
                match b {
                    Block::Fields(rows) if !rows.is_empty() => {
                        out.push_str("| Field | Baseline | Candidate |\n|---|---|---|\n");
                        for (p, g, bad) in rows {
                            out.push_str(&format!(
                                "| {} | {} | {} |\n",
                                cell(&sc.text(p)),
                                cell(&sc.text(g)),
                                cell(&sc.text(bad))
                            ));
                        }
                        out.push('\n');
                    }
                    Block::Table { columns, rows } if !columns.is_empty() => {
                        // a column named like a secret or a configured field is hidden whole
                        let hidden: Vec<bool> = columns
                            .iter()
                            .map(|c| {
                                super::sanitize::is_secret_key(c)
                                    || sc.fields.iter().any(|f| f.eq_ignore_ascii_case(c))
                            })
                            .collect();
                        out.push_str(&format!(
                            "| {} |\n",
                            columns
                                .iter()
                                .map(|c| cell(&sc.text(c)))
                                .collect::<Vec<_>>()
                                .join(" | ")
                        ));
                        out.push_str(&format!("|{}\n", "---|".repeat(columns.len())));
                        for row in rows {
                            let cells: Vec<String> = row
                                .iter()
                                .enumerate()
                                .map(|(i, c)| {
                                    if hidden.get(i).copied().unwrap_or(false) && c != "NULL" {
                                        cell(REDACTED)
                                    } else {
                                        cell(&sc.text(c))
                                    }
                                })
                                .collect();
                            out.push_str(&format!("| {} |\n", cells.join(" | ")));
                        }
                        out.push('\n');
                    }
                    Block::Code { lang, text } => {
                        out.push_str(&code_block(lang, &sc.text(text)));
                        out.push('\n');
                    }
                    Block::Text(s) => out.push_str(&format!("{}\n\n", line_start(&sc.text(s)))),
                    _ => {}
                }
            }
        }
    }
    if !r.questions.is_empty() {
        out.push_str("## Open questions\n\n");
        for q in &r.questions {
            out.push_str(&format!("- {}\n", t(q)));
        }
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests;
