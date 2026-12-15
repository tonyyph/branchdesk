//! The user's own databases (PostgreSQL, SQLite files), read only.
//! Completely separate from Branch Desk's internal store: other code, other
//! connections, and an SQLite profile may not point at the store's file.
//!
//! - Queries run only when the user presses Run, one statement at a time.
//! - Saved queries use `:name` placeholders with a declared type; values are
//!   always bound (PostgreSQL `$n::text::<type>`, SQLite `?n`), never pasted
//!   into the SQL.
//! - PostgreSQL: the role must not be a superuser; every query runs in a
//!   `READ ONLY` transaction (also the session default) with
//!   `statement_timeout`, a client-side timeout, a row cap, Cancel, then
//!   `ROLLBACK`. TLS (`verify-full`) is required for hosts other than this Mac.
//! - SQLite: opened read only (`mode=ro`, `query_only`), interrupted on
//!   timeout or Cancel, row cap.
//! - Results are typed (NULL, numbers, decimals as exact text, timestamps,
//!   JSON, bytes…), long values cut to a preview, secret columns hidden.

pub mod postgres;
pub mod sqlite;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::sanitize::{is_credential, is_secret_key, redact};

pub const PREVIEW_CHARS: usize = 4096;
pub const MAX_ROW_CAP: i64 = 10_000;
pub const MAX_TIMEOUT_MS: i64 = 300_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DbConfig {
    Postgres {
        host: String,
        port: u16,
        database: String,
        user: String,
        /// `disable` (this Mac only) or `verify-full`.
        sslmode: String,
    },
    Sqlite {
        /// Chosen with the native file picker.
        path: String,
    },
}

impl DbConfig {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Postgres { .. } => "postgres",
            Self::Sqlite { .. } => "sqlite",
        }
    }

    pub fn check(&self) -> Result<(), SqlError> {
        match self {
            Self::Postgres {
                host,
                port,
                database,
                user,
                sslmode,
            } => {
                let word = |w: &str, what: &str| {
                    if w.is_empty()
                        || w.len() > 255
                        || w.chars().any(|c| c.is_control() || c == ' ')
                    {
                        Err(SqlError::invalid(format!("{what} is empty or not valid")))
                    } else {
                        Ok(())
                    }
                };
                word(host, "host")?;
                word(database, "database")?;
                word(user, "user")?;
                if *port == 0 {
                    return Err(SqlError::invalid("port must be 1–65535"));
                }
                match sslmode.as_str() {
                    "verify-full" => Ok(()),
                    "disable" if is_local_host(host) => Ok(()),
                    "disable" => Err(SqlError::invalid(format!(
                        "{host} is not this Mac: use TLS (verify-full) so the password and the data are not sent in clear"
                    ))),
                    other => Err(SqlError::invalid(format!(
                        "sslmode {other:?} is not supported (disable for this Mac, verify-full otherwise)"
                    ))),
                }
            }
            Self::Sqlite { path } => {
                if path.is_empty() {
                    Err(SqlError::invalid("choose an SQLite file"))
                } else {
                    Ok(())
                }
            }
        }
    }
}

pub fn is_local_host(h: &str) -> bool {
    matches!(h, "localhost" | "127.0.0.1" | "::1") || h.starts_with('/')
}

// ---- errors --------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SqlError {
    pub code: &'static str,
    pub message: String,
}

impl SqlError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn invalid(m: impl Into<String>) -> Self {
        Self::new("invalid", m)
    }
}

impl std::fmt::Display for SqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

// ---- parameters ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    Text,
    Int,
    Bigint,
    Numeric,
    Bool,
    Timestamp,
    Date,
    Uuid,
}

impl ParamType {
    fn pg(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Int => "integer",
            Self::Bigint => "bigint",
            Self::Numeric => "numeric",
            Self::Bool => "boolean",
            Self::Timestamp => "timestamptz",
            Self::Date => "date",
            Self::Uuid => "uuid",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ParamType,
}

pub fn check_param_name(n: &str) -> Result<(), SqlError> {
    let ok = !n.is_empty()
        && n.len() <= 64
        && n.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(SqlError::invalid(format!("{n:?} is not a parameter name")))
    }
}

/// A saved query turned into what the database gets: positional
/// placeholders, and the declared parameter of each position.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub sql: String,
    /// Parameter index (into the declared list) of `$1`, `$2`… / `?1`, `?2`…
    pub order: Vec<usize>,
}

/// Replaces `:name` outside strings, quoted identifiers, comments and
/// dollar quotes; `::type` casts are left alone. Every placeholder must be
/// declared; every declared parameter must be used.
pub fn bind_placeholders(sql: &str, params: &[Param], kind: &str) -> Result<Bound, SqlError> {
    let b = sql.as_bytes();
    let mut out = String::with_capacity(sql.len() + 16);
    let mut order: Vec<usize> = Vec::new();
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\'' | b'"' => {
                // string literal or quoted identifier; doubled quote escapes
                let q = c;
                i += 1;
                while i < b.len() {
                    if b[i] == q {
                        if b.get(i + 1) == Some(&q) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            b'$' if kind == "postgres" => {
                // $tag$ … $tag$ (also $$ … $$)
                let start = i;
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                if j < b.len()
                    && b[j] == b'$'
                    && !b[i + 1..j].first().is_some_and(u8::is_ascii_digit)
                {
                    let tag = &sql[start..=j];
                    match sql[j + 1..].find(tag) {
                        Some(end) => i = j + 1 + end + tag.len(),
                        None => i = b.len(),
                    }
                } else {
                    i += 1;
                }
            }
            b':' if b.get(i + 1) == Some(&b':') => i += 2,
            b':' => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                let name = &sql[start..j];
                if name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
                    i += 1;
                    continue;
                }
                let idx = params.iter().position(|p| p.name == name).ok_or_else(|| {
                    SqlError::invalid(format!(
                        ":{name} is used in the query but not declared as a parameter"
                    ))
                })?;
                let pos = match order.iter().position(|o| *o == idx) {
                    Some(p) => p + 1,
                    None => {
                        order.push(idx);
                        order.len()
                    }
                };
                out.push_str(&sql[copied..i]);
                if kind == "postgres" {
                    out.push_str(&format!("${pos}::text::{}", params[idx].ty.pg()));
                } else {
                    out.push_str(&format!("?{pos}"));
                }
                copied = j;
                i = j;
            }
            _ => i += 1,
        }
    }
    out.push_str(&sql[copied.min(sql.len())..]);
    for (k, p) in params.iter().enumerate() {
        if !order.contains(&k) {
            return Err(SqlError::invalid(format!(
                ":{} is declared but not used in the query",
                p.name
            )));
        }
    }
    Ok(Bound { sql: out, order })
}

/// Checks a value against its declared type (the database checks again).
pub fn check_value(p: &Param, v: &str) -> Result<(), SqlError> {
    let bad = |what: &str| {
        Err(SqlError::invalid(format!(
            ":{} must be {what}, not {v:?}",
            p.name
        )))
    };
    match p.ty {
        ParamType::Int | ParamType::Bigint if v.trim().parse::<i64>().is_err() => {
            bad("a whole number")
        }
        ParamType::Numeric if !is_decimal(v.trim()) => bad("a number"),
        ParamType::Bool if !matches!(v.trim(), "true" | "false" | "1" | "0") => {
            bad("true or false")
        }
        ParamType::Uuid if v.trim().len() != 36 => bad("a UUID"),
        _ if v.len() > 10_000 => bad("at most 10000 characters"),
        _ => Ok(()),
    }
}

fn is_decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit())
}

// ---- results ---------------------------------------------------------------------------

/// One typed value. `value` is text so big integers and decimals stay exact.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cell {
    /// null, bool, int, float, decimal, text, timestamp, date, time, uuid,
    /// json, bytes, other, redacted
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Full length (characters, or bytes for `bytes`) when the value was cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_len: Option<usize>,
    /// Database type name for `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db_type: Option<String>,
}

impl Cell {
    pub fn null() -> Self {
        Self::of("null", None)
    }
    pub fn of(kind: &'static str, value: Option<String>) -> Self {
        Self {
            kind,
            value,
            full_len: None,
            db_type: None,
        }
    }
    /// Long text: a preview of the first `PREVIEW_CHARS` characters.
    pub fn text(kind: &'static str, s: String) -> Self {
        let n = s.chars().count();
        if n > PREVIEW_CHARS {
            Self {
                kind,
                value: Some(s.chars().take(PREVIEW_CHARS).collect()),
                full_len: Some(n),
                db_type: None,
            }
        } else {
            Self::of(kind, Some(s))
        }
    }
    pub fn bytes(b: &[u8]) -> Self {
        let hex: String = b.iter().take(32).map(|x| format!("{x:02x}")).collect();
        Self {
            kind: "bytes",
            value: Some(hex),
            full_len: Some(b.len()),
            db_type: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    pub name: String,
    pub db_type: String,
    /// Values hidden because the name looks secret or was configured.
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QueryResult {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    /// More rows exist than the cap allowed to read.
    pub truncated: bool,
    pub row_cap: i64,
    pub elapsed_ms: i64,
}

/// Hides secret columns and credentials / secret JSON keys in values.
pub fn sanitize(mut r: QueryResult, extra: &[String]) -> QueryResult {
    for c in &mut r.columns {
        c.hidden = is_secret_key(&c.name) || extra.iter().any(|e| e.eq_ignore_ascii_case(&c.name));
    }
    for row in &mut r.rows {
        for (k, cell) in row.iter_mut().enumerate() {
            if r.columns.get(k).is_some_and(|c| c.hidden) && cell.kind != "null" {
                *cell = Cell::of("redacted", Some("[REDACTED]".into()));
                continue;
            }
            match cell.kind {
                "json" => {
                    if let Some(v) = cell
                        .value
                        .as_deref()
                        .and_then(|t| serde_json::from_str::<Value>(t).ok())
                    {
                        let mut v = v;
                        if redact(&mut v) > 0 {
                            cell.value = Some(v.to_string());
                        }
                    }
                }
                "text" if cell.value.as_deref().is_some_and(is_credential) => {
                    *cell = Cell::of("redacted", Some("[REDACTED]".into()));
                }
                _ => {}
            }
        }
    }
    r
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SchemaTable {
    pub schema: Option<String>,
    pub name: String,
    pub columns: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ServerInfo {
    pub version: String,
    pub user: Option<String>,
    pub database: Option<String>,
    /// Tables this role may change (PostgreSQL); 0 is what we want.
    pub writable_tables: Option<i64>,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests;
