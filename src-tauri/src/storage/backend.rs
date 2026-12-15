//! Backend sources, saved HTTP requests, variable sets and send history.
//! Secret variable *values* are never here (Keychain); only their names.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Store, StoreError};
use crate::domain::sanitize::redact;

pub const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
pub const ENVS: &[&str] = &["local", "staging"];
pub const BODY_MAX: usize = 1024 * 1024;
pub const EXCHANGE_DATA_MAX: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackendSource {
    pub id: String,
    pub workspace_id: String,
    /// `file` (a JSONL log to tail) or `service` (a program to run).
    pub kind: String,
    pub name: String,
    /// File to tail, or the executable. Chosen with a native picker.
    pub path: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpRequestDraft {
    pub name: String,
    pub method: String,
    /// May contain `{{variable}}`.
    pub url: String,
    pub headers: Vec<Header>,
    pub body: String,
    pub timeout_ms: i64,
    /// Header that carries the correlation id Branch Desk adds to each send.
    pub request_id_header: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HttpRequestDef {
    pub id: String,
    pub workspace_id: String,
    #[serde(flatten)]
    pub draft: HttpRequestDraft,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HttpEnv {
    pub name: String,
    pub vars: BTreeMap<String, String>,
    /// Variables whose value is in the Keychain.
    pub secret_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HttpExchange {
    pub id: String,
    pub workspace_id: String,
    pub investigation_id: Option<String>,
    pub request_id: Option<String>,
    pub env: String,
    /// The id Branch Desk sent in the request id header.
    pub correlation_id: String,
    pub method: String,
    /// Sanitized.
    pub url: String,
    pub status: Option<i64>,
    /// `response`, `timeout`, `cancelled`, `failed`.
    pub outcome: String,
    pub sent_at: i64,
    pub duration_ms: i64,
    /// Sanitized request/response headers, body previews, error.
    pub data: Value,
}

#[derive(Debug, Clone)]
pub struct NewExchange {
    pub investigation_id: Option<String>,
    pub request_id: Option<String>,
    pub env: String,
    pub correlation_id: String,
    pub method: String,
    pub url: String,
    pub status: Option<i64>,
    pub outcome: &'static str,
    pub sent_at: i64,
    pub duration_ms: i64,
    pub data: Value,
}

fn invalid(m: impl Into<String>) -> StoreError {
    StoreError::Invalid(m.into())
}

pub fn check_var_name(n: &str) -> Result<(), StoreError> {
    let ok = !n.is_empty()
        && n.len() <= 64
        && n.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(invalid(format!(
            "{n:?} is not a variable name (letters, digits, _)"
        )))
    }
}

pub fn check_header_name(n: &str) -> Result<(), StoreError> {
    let ok = !n.is_empty()
        && n.len() <= 128
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    if ok {
        Ok(())
    } else {
        Err(invalid(format!("{n:?} is not a header name")))
    }
}

pub fn check_draft(d: &HttpRequestDraft) -> Result<(), StoreError> {
    if d.name.trim().is_empty() || d.name.len() > 200 {
        return Err(invalid("give the request a name (at most 200 characters)"));
    }
    if !METHODS.contains(&d.method.as_str()) {
        return Err(invalid(format!(
            "method must be one of {}",
            METHODS.join(", ")
        )));
    }
    if d.url.trim().is_empty() || d.url.len() > 8192 {
        return Err(invalid("the URL is empty or longer than 8192 characters"));
    }
    if d.headers.len() > 100 {
        return Err(invalid("at most 100 headers"));
    }
    for h in &d.headers {
        check_header_name(&h.name)?;
        if h.value.len() > 8192 || h.value.contains(['\r', '\n']) {
            return Err(invalid(format!(
                "header {} has a value that is too long or has a line break",
                h.name
            )));
        }
    }
    check_header_name(&d.request_id_header)?;
    if d.body.len() > BODY_MAX {
        return Err(invalid("the body is larger than 1 MB"));
    }
    if !(1..=300_000).contains(&d.timeout_ms) {
        return Err(invalid("timeout must be between 1 ms and 300 s"));
    }
    Ok(())
}

fn source_row(r: &Row<'_>) -> rusqlite::Result<BackendSource> {
    let args: String = r.get(5)?;
    Ok(BackendSource {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        path: r.get(4)?,
        args: serde_json::from_str(&args).unwrap_or_default(),
        cwd: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn request_row(r: &Row<'_>) -> rusqlite::Result<HttpRequestDef> {
    let headers: String = r.get(5)?;
    Ok(HttpRequestDef {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        draft: HttpRequestDraft {
            name: r.get(2)?,
            method: r.get(3)?,
            url: r.get(4)?,
            headers: serde_json::from_str(&headers).unwrap_or_default(),
            body: r.get(6)?,
            timeout_ms: r.get(7)?,
            request_id_header: r.get(8)?,
        },
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

fn exchange_row(r: &Row<'_>) -> rusqlite::Result<HttpExchange> {
    let data: String = r.get(12)?;
    Ok(HttpExchange {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        investigation_id: r.get(2)?,
        request_id: r.get(3)?,
        env: r.get(4)?,
        correlation_id: r.get(5)?,
        method: r.get(6)?,
        url: r.get(7)?,
        status: r.get(8)?,
        outcome: r.get(9)?,
        sent_at: r.get(10)?,
        duration_ms: r.get(11)?,
        data: serde_json::from_str(&data).unwrap_or(Value::Null),
    })
}

const SOURCE_COLS: &str = "id, workspace_id, kind, name, path, args, cwd, created_at, updated_at";
const REQUEST_COLS: &str = "id, workspace_id, name, method, url, headers, body, timeout_ms, request_id_header, created_at, updated_at";
const EXCHANGE_COLS: &str = "id, workspace_id, investigation_id, request_id, env, correlation_id, method, url, status, outcome, sent_at, duration_ms, data";

impl Store {
    // ---- backend sources ------------------------------------------------------

    pub fn add_backend_source(
        &mut self,
        workspace_id: &str,
        kind: &str,
        name: &str,
        path: &str,
        args: &[String],
        cwd: Option<&str>,
    ) -> Result<BackendSource, StoreError> {
        if !["file", "service"].contains(&kind) {
            return Err(invalid("kind must be file or service"));
        }
        check_source_fields(name, args)?;
        let (id, now) = (self.new_id("src"), self.now());
        self.conn.execute(
            "INSERT INTO backend_source (id, workspace_id, kind, name, path, args, cwd, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![id, workspace_id, kind, name.trim(), path, serde_json::to_string(args).unwrap_or_default(), cwd, now],
        )?;
        self.backend_source(&id)
    }

    /// Name, arguments and working folder; the path stays what the picker chose.
    pub fn update_backend_source(
        &mut self,
        id: &str,
        name: &str,
        args: &[String],
        cwd: Option<&str>,
    ) -> Result<BackendSource, StoreError> {
        check_source_fields(name, args)?;
        let n = self.conn.execute(
            "UPDATE backend_source SET name = ?2, args = ?3, cwd = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, name.trim(), serde_json::to_string(args).unwrap_or_default(), cwd, self.now()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound {
                what: "backend source",
            });
        }
        self.backend_source(id)
    }

    pub fn backend_source(&self, id: &str) -> Result<BackendSource, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {SOURCE_COLS} FROM backend_source WHERE id = ?1"),
                params![id],
                source_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound {
                what: "backend source",
            })
    }

    pub fn backend_sources(&self, workspace_id: &str) -> Result<Vec<BackendSource>, StoreError> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {SOURCE_COLS} FROM backend_source WHERE workspace_id = ?1 ORDER BY created_at, id"))?;
        let rows = st.query_map(params![workspace_id], source_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_backend_source(&mut self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM backend_source WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- saved requests ----------------------------------------------------------

    /// Creates (`id` None) or replaces a saved request.
    pub fn save_http_request(
        &mut self,
        workspace_id: &str,
        id: Option<&str>,
        d: &HttpRequestDraft,
    ) -> Result<HttpRequestDef, StoreError> {
        check_draft(d)?;
        let headers = serde_json::to_string(&d.headers).unwrap_or_default();
        let now = self.now();
        let id = match id {
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE http_request SET name = ?2, method = ?3, url = ?4, headers = ?5, body = ?6, timeout_ms = ?7,
                     request_id_header = ?8, updated_at = ?9 WHERE id = ?1 AND workspace_id = ?10",
                    params![id, d.name.trim(), d.method, d.url, headers, d.body, d.timeout_ms, d.request_id_header, now, workspace_id],
                )?;
                if n == 0 {
                    return Err(StoreError::NotFound { what: "request" });
                }
                id.to_owned()
            }
            None => {
                let id = self.new_id("req");
                self.conn.execute(
                    "INSERT INTO http_request (id, workspace_id, name, method, url, headers, body, timeout_ms, request_id_header, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                    params![id, workspace_id, d.name.trim(), d.method, d.url, headers, d.body, d.timeout_ms, d.request_id_header, now],
                )?;
                id
            }
        };
        self.http_request(&id)
    }

    pub fn http_request(&self, id: &str) -> Result<HttpRequestDef, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {REQUEST_COLS} FROM http_request WHERE id = ?1"),
                params![id],
                request_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "request" })
    }

    pub fn http_requests(&self, workspace_id: &str) -> Result<Vec<HttpRequestDef>, StoreError> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {REQUEST_COLS} FROM http_request WHERE workspace_id = ?1 ORDER BY created_at, id"))?;
        let rows = st.query_map(params![workspace_id], request_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_http_request(&mut self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM http_request WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- variables ----------------------------------------------------------------

    pub fn http_env(&self, workspace_id: &str, name: &str) -> Result<HttpEnv, StoreError> {
        if !ENVS.contains(&name) {
            return Err(invalid("environment must be local or staging"));
        }
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT vars, secret_names FROM http_env WHERE workspace_id = ?1 AND name = ?2",
                params![workspace_id, name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (vars, secret_names) = match row {
            Some((v, s)) => (
                serde_json::from_str(&v).unwrap_or_default(),
                serde_json::from_str(&s).unwrap_or_default(),
            ),
            None => (BTreeMap::new(), vec![]),
        };
        Ok(HttpEnv {
            name: name.to_owned(),
            vars,
            secret_names,
        })
    }

    /// Plain values and the names of secret ones (their values go to the Keychain).
    pub fn save_http_env(
        &mut self,
        workspace_id: &str,
        name: &str,
        vars: &BTreeMap<String, String>,
        secret_names: &[String],
    ) -> Result<HttpEnv, StoreError> {
        if !ENVS.contains(&name) {
            return Err(invalid("environment must be local or staging"));
        }
        if vars.len() + secret_names.len() > 200 {
            return Err(invalid("at most 200 variables per environment"));
        }
        for (k, v) in vars {
            check_var_name(k)?;
            if v.len() > 4096 {
                return Err(invalid(format!("{k} is longer than 4096 characters")));
            }
            if secret_names.contains(k) {
                return Err(invalid(format!(
                    "{k} is both a plain and a secret variable"
                )));
            }
        }
        for k in secret_names {
            check_var_name(k)?;
        }
        self.conn.execute(
            "INSERT INTO http_env (workspace_id, name, vars, secret_names, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (workspace_id, name) DO UPDATE SET vars = excluded.vars, secret_names = excluded.secret_names,
             updated_at = excluded.updated_at",
            params![
                workspace_id,
                name,
                serde_json::to_string(vars).unwrap_or_default(),
                serde_json::to_string(secret_names).unwrap_or_default(),
                self.now()
            ],
        )?;
        self.http_env(workspace_id, name)
    }

    // ---- history -------------------------------------------------------------------

    /// Stores a send. `data` is redacted again here, whatever the caller did.
    pub fn add_exchange(
        &mut self,
        workspace_id: &str,
        e: NewExchange,
    ) -> Result<HttpExchange, StoreError> {
        let mut data = e.data;
        redact(&mut data);
        let text = data.to_string();
        if text.len() > EXCHANGE_DATA_MAX {
            return Err(invalid("exchange data is larger than 1 MB"));
        }
        let id = self.new_id("hx");
        self.conn.execute(
            "INSERT INTO http_exchange (id, workspace_id, investigation_id, request_id, env, correlation_id, method, url, status,
             outcome, sent_at, duration_ms, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id,
                workspace_id,
                e.investigation_id,
                e.request_id,
                e.env,
                e.correlation_id,
                e.method,
                e.url,
                e.status,
                e.outcome,
                e.sent_at,
                e.duration_ms,
                text
            ],
        )?;
        self.exchange(&id)
    }

    pub fn exchange(&self, id: &str) -> Result<HttpExchange, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {EXCHANGE_COLS} FROM http_exchange WHERE id = ?1"),
                params![id],
                exchange_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "exchange" })
    }

    pub fn exchanges_for_request(
        &self,
        request_id: &str,
        limit: i64,
    ) -> Result<Vec<HttpExchange>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {EXCHANGE_COLS} FROM http_exchange WHERE request_id = ?1 ORDER BY sent_at DESC, id DESC LIMIT ?2"
        ))?;
        let rows = st.query_map(params![request_id, limit], exchange_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn exchanges_by_correlation(
        &self,
        investigation_id: &str,
        correlation_id: &str,
    ) -> Result<Vec<HttpExchange>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {EXCHANGE_COLS} FROM http_exchange WHERE investigation_id = ?1 AND correlation_id = ?2 ORDER BY sent_at"
        ))?;
        let rows = st.query_map(params![investigation_id, correlation_id], exchange_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn check_source_fields(name: &str, args: &[String]) -> Result<(), StoreError> {
    if name.trim().is_empty() || name.len() > 200 {
        return Err(invalid("give the source a name (at most 200 characters)"));
    }
    if args.len() > 64 || args.iter().any(|a| a.len() > 4096 || a.contains('\0')) {
        return Err(invalid(
            "at most 64 arguments of up to 4096 characters, without NUL",
        ));
    }
    Ok(())
}
