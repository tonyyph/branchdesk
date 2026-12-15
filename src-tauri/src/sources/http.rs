//! HTTP requests the user saved, sent from Rust.
//!
//! - `{{name}}` variables come from the chosen environment; secret values
//!   are read from the Keychain at send time and never stored or returned.
//! - One attempt per click: no retries (`retry::never`), no redirects
//!   followed (a 3xx is shown as it is), so a POST is never sent twice
//!   behind the user's back.
//! - Every send carries a fresh correlation id in the request id header (or
//!   the value the user set), so backend logs can be matched to it.
//! - Timeout and cancel; the response body is read up to `PREVIEW_MAX`.
//! - What is kept (and shown) is redacted: authorization / cookie / API key
//!   headers, the workspace's configured fields, JSON secret keys, and every
//!   secret value wherever it appears.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::domain::sanitize::{redact, redact_line};
use crate::storage::backend::HttpRequestDraft;

pub const PREVIEW_MAX: usize = 256 * 1024;
const REDACTED: &str = "[REDACTED]";

/// Headers whose value is always hidden.
const SECRET_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
];

#[derive(Debug, Clone, PartialEq)]
pub enum HttpError {
    MissingVars(Vec<String>),
    BadUrl(String),
    Invalid(String),
}

impl HttpError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingVars(_) => "missing_variables",
            Self::BadUrl(_) => "invalid_url",
            Self::Invalid(_) => "invalid",
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingVars(v) => write!(
                f,
                "these variables have no value in this environment: {}",
                v.join(", ")
            ),
            Self::BadUrl(m) => write!(f, "the URL is not valid: {m}"),
            Self::Invalid(m) => write!(f, "{m}"),
        }
    }
}

/// POST and PATCH may change something each time they are sent.
pub fn is_idempotent(method: &str) -> bool {
    matches!(method, "GET" | "HEAD" | "OPTIONS" | "PUT" | "DELETE")
}

/// Replaces `{{name}}` (spaces inside allowed). Unknown names are collected.
pub fn render(
    template: &str,
    vars: &BTreeMap<String, String>,
    missing: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = after[..end].trim();
        match vars.get(name) {
            Some(v) => out.push_str(v),
            None => {
                if !missing.iter().any(|m| m == name) {
                    missing.push(name.to_owned());
                }
                out.push_str(&rest[start..start + 2 + end + 2]);
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// A request ready to send, plus what must be hidden from anything kept.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout: Duration,
    pub correlation_id: String,
    pub redactor: Redactor,
}

pub fn new_correlation_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let mix =
        (t as u64) ^ (u64::from(std::process::id()) << 32) ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("bd-{mix:016x}")
}

/// Fills variables (plain + secret) and adds the correlation id header
/// unless the request already sets that header.
pub fn prepare(
    d: &HttpRequestDraft,
    plain: &BTreeMap<String, String>,
    secrets: &BTreeMap<String, String>,
    extra_fields: &[String],
    correlation_id: &str,
) -> Result<Prepared, HttpError> {
    let mut vars = plain.clone();
    for (k, v) in secrets {
        vars.insert(k.clone(), v.clone());
    }
    let mut missing = Vec::new();
    let url = render(&d.url, &vars, &mut missing);
    let mut headers: Vec<(String, String)> = d
        .headers
        .iter()
        .map(|h| (h.name.clone(), render(&h.value, &vars, &mut missing)))
        .collect();
    let body = render(&d.body, &vars, &mut missing);
    if !missing.is_empty() {
        return Err(HttpError::MissingVars(missing));
    }
    let parsed = reqwest::Url::parse(&url).map_err(|e| HttpError::BadUrl(e.to_string()))?;
    if !["http", "https"].contains(&parsed.scheme()) {
        return Err(HttpError::BadUrl(
            "only http and https are supported".into(),
        ));
    }
    if headers.iter().any(|(_, v)| v.contains(['\r', '\n'])) {
        return Err(HttpError::Invalid(
            "a header value contains a line break after filling variables".into(),
        ));
    }
    let mut correlation_id = correlation_id.to_owned();
    match headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&d.request_id_header))
    {
        Some((_, v)) => correlation_id = v.clone(),
        None => headers.push((d.request_id_header.clone(), correlation_id.clone())),
    }
    Ok(Prepared {
        method: d.method.clone(),
        url,
        headers,
        body,
        timeout: Duration::from_millis(d.timeout_ms.clamp(1, 300_000) as u64),
        correlation_id,
        redactor: Redactor::new(extra_fields, secrets.values().cloned().collect()),
    })
}

/// Hides secrets in everything Branch Desk keeps or shows.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    /// Field / header names configured for the workspace (lowercase).
    extra: Vec<String>,
    /// Values of secret variables (only non-trivial ones).
    values: Vec<String>,
}

impl Redactor {
    pub fn new(extra: &[String], values: Vec<String>) -> Self {
        let mut values: Vec<String> = values.into_iter().filter(|v| v.len() >= 4).collect();
        // longest first so a value containing another is replaced whole
        values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        Self {
            extra: extra
                .iter()
                .map(|e| e.trim().to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect(),
            values,
        }
    }

    fn is_extra(&self, key: &str) -> bool {
        let k = key.to_ascii_lowercase();
        self.extra.iter().any(|e| *e == k)
    }

    /// Secret values replaced, then the free-text heuristic.
    pub fn text(&self, s: &str) -> String {
        let mut out = s.to_owned();
        for v in &self.values {
            if out.contains(v.as_str()) {
                out = out.replace(v.as_str(), REDACTED);
            }
        }
        redact_line(&out).0
    }

    pub fn header(&self, name: &str, value: &str) -> String {
        let n = name.to_ascii_lowercase();
        if SECRET_HEADERS.contains(&n.as_str())
            || self.is_extra(&n)
            || crate::domain::sanitize::is_secret_key(&n)
        {
            REDACTED.to_owned()
        } else {
            self.text(value)
        }
    }

    pub fn json(&self, v: &mut Value) {
        redact(v);
        self.json_extra(v);
    }

    fn json_extra(&self, v: &mut Value) {
        match v {
            Value::Object(map) => {
                for (k, val) in map.iter_mut() {
                    if self.is_extra(k) && !val.is_null() {
                        *val = Value::String(REDACTED.into());
                    } else {
                        self.json_extra(val);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|i| self.json_extra(i)),
            Value::String(s) => {
                if self.values.iter().any(|x| s.contains(x.as_str())) {
                    *s = self.text(s);
                }
            }
            _ => {}
        }
    }

    pub fn url(&self, url: &str) -> String {
        // query values with secret-looking names, and secret values anywhere
        let Ok(mut u) = reqwest::Url::parse(url) else {
            return self.text(url);
        };
        if u.password().is_some() {
            let _ = u.set_password(Some("REDACTED"));
        }
        let pairs: Vec<(String, String)> = u
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if !pairs.is_empty() {
            let mut q = u.query_pairs_mut();
            q.clear();
            for (k, v) in pairs {
                let hidden = self.is_extra(&k) || crate::domain::sanitize::is_secret_key(&k);
                q.append_pair(&k, if hidden { REDACTED } else { &v });
            }
        }
        // shown to people: keep the marker readable
        let mut out = u.to_string().replace("%5BREDACTED%5D", REDACTED);
        for v in &self.values {
            out = out.replace(v.as_str(), REDACTED);
        }
        out
    }

    /// A body as kept: JSON parsed and redacted, text redacted, else a note.
    pub fn body(&self, bytes: &[u8], content_type: Option<&str>, truncated: bool) -> Value {
        if bytes.is_empty() {
            return json!({"kind": "empty"});
        }
        let is_json_type = content_type.is_some_and(|c| c.contains("json"));
        let text = match std::str::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) if truncated && e.error_len().is_none() => {
                std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or("")
            }
            Err(_) => return json!({"kind": "binary", "bytes": bytes.len()}),
        };
        let looks_json = is_json_type || text.trim_start().starts_with(['{', '[']);
        if looks_json && !truncated {
            match serde_json::from_str::<Value>(text) {
                Ok(mut v) => {
                    self.json(&mut v);
                    return json!({"kind": "json", "json": v});
                }
                Err(e) if is_json_type => {
                    let preview: String = text
                        .lines()
                        .map(|l| self.text(l))
                        .collect::<Vec<_>>()
                        .join("\n");
                    return json!({
                        "kind": "invalid_json",
                        "error": format!("line {}, column {}: {}", e.line(), e.column(), e.classify_label()),
                        "text": preview,
                    });
                }
                Err(_) => {}
            }
        }
        let preview: String = text
            .lines()
            .map(|l| self.text(l))
            .collect::<Vec<_>>()
            .join("\n");
        json!({"kind": if looks_json && truncated { "json_truncated" } else { "text" }, "text": preview})
    }
}

trait Classify {
    fn classify_label(&self) -> &'static str;
}

impl Classify for serde_json::Error {
    fn classify_label(&self) -> &'static str {
        match self.classify() {
            serde_json::error::Category::Io => "read error",
            serde_json::error::Category::Syntax => "syntax error",
            serde_json::error::Category::Data => "unexpected data",
            serde_json::error::Category::Eof => "ends too early",
        }
    }
}

/// What happened to one send.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// `response`, `timeout`, `cancelled`, `failed`
    pub kind: &'static str,
    pub status: Option<u16>,
    pub duration_ms: i64,
    /// Sanitized request + response, ready to store and show.
    pub data: Value,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("Branchdesk/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

fn kept_request(p: &Prepared) -> Value {
    let r = &p.redactor;
    let ct = p
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str());
    json!({
        "url": r.url(&p.url),
        "headers": p.headers.iter().map(|(n, v)| json!({"name": n, "value": r.header(n, v)})).collect::<Vec<_>>(),
        "body": r.body(p.body.as_bytes(), ct.or(Some("text/plain")), false),
        "body_bytes": p.body.len(),
    })
}

/// Sends once. `cancel` resolving means the user pressed Cancel.
pub async fn send(
    client: &reqwest::Client,
    p: &Prepared,
    cancel: impl std::future::Future<Output = ()>,
) -> Outcome {
    let started = Instant::now();
    let request = kept_request(p);
    let method = reqwest::Method::from_bytes(p.method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let mut rb = client.request(method, &p.url).timeout(p.timeout);
    for (n, v) in &p.headers {
        rb = rb.header(n, v);
    }
    if !p.body.is_empty() && !matches!(p.method.as_str(), "GET" | "HEAD") {
        rb = rb.body(p.body.clone());
    }
    let r = &p.redactor;
    let work = async {
        let resp = rb.send().await?;
        let status = resp.status().as_u16();
        let headers: Vec<Value> = resp
            .headers()
            .iter()
            .map(|(n, v)| json!({"name": n.as_str(), "value": r.header(n.as_str(), &String::from_utf8_lossy(v.as_bytes()))}))
            .collect();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let declared = resp.content_length();
        let mut resp = resp;
        let mut body = Vec::new();
        let mut truncated = false;
        while let Some(chunk) = resp.chunk().await? {
            let room = PREVIEW_MAX.saturating_sub(body.len());
            if chunk.len() > room {
                body.extend_from_slice(&chunk[..room]);
                truncated = true;
                break;
            }
            body.extend_from_slice(&chunk);
        }
        Ok::<_, reqwest::Error>((status, headers, ct, body, truncated, declared))
    };
    let deadline = p.timeout + Duration::from_millis(500);
    let result = tokio::select! {
        r = tokio::time::timeout(deadline, work) => Some(r),
        () = cancel => None,
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let (kind, status, response, error) = match result {
        None => (
            "cancelled",
            None,
            Value::Null,
            Some("cancelled by you; the server may still have received it".to_owned()),
        ),
        Some(Err(_)) => (
            "timeout",
            None,
            Value::Null,
            Some(format!(
                "no complete answer within {} ms",
                p.timeout.as_millis()
            )),
        ),
        Some(Ok(Err(e))) if e.is_timeout() => (
            "timeout",
            None,
            Value::Null,
            Some(format!(
                "no complete answer within {} ms",
                p.timeout.as_millis()
            )),
        ),
        Some(Ok(Err(e))) => (
            "failed",
            e.status().map(|s| s.as_u16()),
            Value::Null,
            Some(describe(&e, r)),
        ),
        Some(Ok(Ok((status, headers, ct, body, truncated, declared)))) => (
            "response",
            Some(status),
            json!({
                "status": status,
                "headers": headers,
                "body": r.body(&body, ct.as_deref(), truncated),
                "bytes_read": body.len(),
                "declared_length": declared,
                "truncated": truncated,
            }),
            None,
        ),
    };
    Outcome {
        kind,
        status,
        duration_ms,
        data: json!({"request": request, "response": response, "error": error}),
    }
}

fn describe(e: &reqwest::Error, r: &Redactor) -> String {
    let what = if e.is_connect() {
        "could not connect"
    } else if e.is_request() {
        "the request could not be sent"
    } else if e.is_body() || e.is_decode() {
        "the response body could not be read"
    } else {
        "the request failed"
    };
    // the error text may contain the URL; hide secrets in it
    let mut detail = e.to_string();
    if let Some(u) = e.url() {
        detail = detail.replace(u.as_str(), &r.url(u.as_str()));
    }
    format!("{what}: {}", r.text(&detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::backend::Header;

    fn draft() -> HttpRequestDraft {
        HttpRequestDraft {
            name: "Refresh".into(),
            method: "POST".into(),
            url: "{{base_url}}/tx?api_key={{ key }}&page=1".into(),
            headers: vec![
                Header {
                    name: "Authorization".into(),
                    value: "Bearer {{token}}".into(),
                },
                Header {
                    name: "X-Trace".into(),
                    value: "t-{{token}}".into(),
                },
            ],
            body: r#"{"user":"{{user}}","session":"{{token}}","card":"4111"}"#.into(),
            timeout_ms: 1000,
            request_id_header: "X-Request-Id".into(),
        }
    }

    fn map(p: &[(&str, &str)]) -> BTreeMap<String, String> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn variables_are_filled_and_missing_ones_named() {
        let mut missing = vec![];
        assert_eq!(
            render(
                "a{{x}}b{{ y }}c{{x}}",
                &map(&[("x", "1"), ("y", "2")]),
                &mut missing
            ),
            "a1b2c1"
        );
        assert!(missing.is_empty());
        assert_eq!(
            render("{{x}}{{z}}{{z}}{{w", &map(&[("x", "1")]), &mut missing),
            "1{{z}}{{z}}{{w"
        );
        assert_eq!(missing, ["z"]);
        let e = prepare(
            &draft(),
            &map(&[("base_url", "http://h")]),
            &BTreeMap::new(),
            &[],
            "bd-1",
        )
        .unwrap_err();
        assert_eq!(
            e,
            HttpError::MissingVars(vec!["key".into(), "token".into(), "user".into()])
        );
    }

    #[test]
    fn prepared_request_hides_secrets_in_what_is_kept() {
        let p = prepare(
            &draft(),
            &map(&[("base_url", "http://127.0.0.1:9"), ("user", "ann")]),
            &map(&[("token", "tok-very-secret"), ("key", "k3y-secret")]),
            &["card".into()],
            "bd-abc",
        )
        .unwrap();
        assert_eq!(p.correlation_id, "bd-abc");
        assert!(
            p.headers
                .contains(&("X-Request-Id".into(), "bd-abc".into()))
        );
        assert!(
            p.url.contains("k3y-secret"),
            "the real request has the value"
        );
        let kept = kept_request(&p).to_string();
        for secret in ["tok-very-secret", "k3y-secret", "4111"] {
            assert!(!kept.contains(secret), "{secret} leaked: {kept}");
        }
        assert!(kept.contains("ann") && kept.contains("bd-abc"));
        // the user's own request id header wins
        let mut d = draft();
        d.headers.push(Header {
            name: "x-request-id".into(),
            value: "mine-1".into(),
        });
        let p = prepare(
            &d,
            &map(&[("base_url", "http://h"), ("user", "u")]),
            &map(&[("token", "t"), ("key", "k")]),
            &[],
            "bd-x",
        )
        .unwrap();
        assert_eq!(p.correlation_id, "mine-1");
        assert_eq!(
            p.headers
                .iter()
                .filter(|(n, _)| n.eq_ignore_ascii_case("x-request-id"))
                .count(),
            1
        );
    }

    #[test]
    fn bad_urls_and_header_injection_are_refused() {
        let mut d = draft();
        d.url = "ftp://x/{{token}}".into();
        let vars = map(&[("token", "t"), ("user", "u"), ("key", "k")]);
        assert_eq!(
            prepare(&d, &vars, &BTreeMap::new(), &[], "x")
                .unwrap_err()
                .code(),
            "invalid_url"
        );
        d.url = "not a url".into();
        assert_eq!(
            prepare(&d, &vars, &BTreeMap::new(), &[], "x")
                .unwrap_err()
                .code(),
            "invalid_url"
        );
        let mut d = draft();
        d.url = "http://h".into();
        let evil = map(&[("token", "a\r\nX-Evil: 1"), ("user", "u"), ("key", "k")]);
        assert_eq!(
            prepare(&d, &evil, &BTreeMap::new(), &[], "x")
                .unwrap_err()
                .code(),
            "invalid"
        );
    }

    #[test]
    fn bodies_are_kept_redacted_and_broken_json_is_described() {
        let r = Redactor::new(&["ssn".into()], vec!["sekret-value".into()]);
        let v = r.body(
            br#"{"ok":true,"access_token":"abc","ssn":"123","note":"has sekret-value inside"}"#,
            Some("application/json"),
            false,
        );
        assert_eq!(v["kind"], "json");
        assert_eq!(v["json"]["access_token"], REDACTED);
        assert_eq!(v["json"]["ssn"], REDACTED);
        assert_eq!(v["json"]["note"], "has [REDACTED] inside");
        let v = r.body(
            b"{\"a\": 1,",
            Some("application/json; charset=utf-8"),
            false,
        );
        assert_eq!(v["kind"], "invalid_json");
        assert!(
            v["error"].as_str().unwrap().contains("ends too early"),
            "{v}"
        );
        assert_eq!(r.body(b"", None, false)["kind"], "empty");
        assert_eq!(r.body(&[0xff, 0xfe, 0x00], None, false)["kind"], "binary");
        assert_eq!(
            r.body(b"password=hunter2", Some("text/plain"), false)["text"],
            "password=[REDACTED]"
        );
        assert_eq!(
            r.body(b"{\"a\":", Some("application/json"), true)["kind"],
            "json_truncated"
        );
        assert_eq!(r.header("Set-Cookie", "sid=1"), REDACTED);
        assert_eq!(r.header("SSN", "1"), REDACTED);
        assert_eq!(r.header("X-Plain", "fine"), "fine");
        assert_eq!(
            r.url("http://u:pw@h/p?token=abc&page=2&q=sekret-value"),
            "http://u:REDACTED@h/p?token=[REDACTED]&page=2&q=[REDACTED]"
        );
        assert!(is_idempotent("PUT") && !is_idempotent("POST") && !is_idempotent("PATCH"));
        let a = new_correlation_id();
        assert!(a.starts_with("bd-") && a.len() == 19 && a != new_correlation_id());
    }
}
