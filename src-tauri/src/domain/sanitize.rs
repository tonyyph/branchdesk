//! Redaction applied before anything is persisted as evidence.
//!
//! Ingest already rejects unsanitized events (`event::check_sanitized`); this
//! is the second line: whatever reaches the store is redacted again, so a
//! future source that skips validation cannot write a secret into a pin.

use serde_json::Value;

use super::event::{REDACTED, SENSITIVE_KEYS};

/// Whether a JSON key names a secret: the contract's keys, or any key that
/// contains one of the free-text secret words (`token`, `csrf_token`,
/// `X-Api-Key`, `db_password`, `cookie`…). Errs toward hiding
/// (`tokenizer` is hidden too), like `redact_line`.
pub fn is_secret_key(k: &str) -> bool {
    if SENSITIVE_KEYS.iter().any(|s| s.eq_ignore_ascii_case(k)) {
        return true;
    }
    let lower = k.to_ascii_lowercase().replace('-', "_");
    TEXT_SECRET_KEYS
        .iter()
        .any(|w| lower.contains(&w.replace('-', "_")))
        || lower.contains("cookie")
}

/// Replaces the value of every secret key (any depth, see `is_secret_key`)
/// with `[REDACTED]`. `null` stays `null`. Returns how many values were replaced.
pub fn redact(value: &mut Value) -> usize {
    match value {
        Value::Object(map) => {
            let mut n = 0;
            for (k, v) in map.iter_mut() {
                if is_secret_key(k) {
                    if !(v.is_null() || v.as_str() == Some(REDACTED)) {
                        *v = Value::String(REDACTED.to_owned());
                        n += 1;
                    }
                } else {
                    n += redact(v);
                }
            }
            n
        }
        Value::Array(items) => items.iter_mut().map(redact).sum(),
        // a credential under any key name: `"auth": "Bearer eyJ…"`
        Value::String(text) if is_credential(text) => {
            *text = REDACTED.to_owned();
            1
        }
        // a secret assigned inside free text: `"message": "retry with token=abc"`
        Value::String(text) => {
            let (clean, changed) = redact_line(text);
            if changed {
                *text = clean;
            }
            usize::from(changed)
        }
        _ => 0,
    }
}

/// `Bearer …`, `Basic …`, `Token …`, `Digest …` with a value after it.
pub fn is_credential(text: &str) -> bool {
    let t = text.trim_start();
    ["bearer ", "basic ", "token ", "digest "].iter().any(|p| {
        // `get` instead of slicing: the text may start with multi-byte characters
        t.len() > p.len() + 3
            && t.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p))
            && t.get(p.len()..).is_some_and(|rest| !rest.trim().is_empty())
    })
}

/// Keys whose assigned value is hidden in free text (diffs, logs).
const TEXT_SECRET_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "authorization",
    "private_key",
    "access_key",
    "client_secret",
];

/// Heuristic redaction of one line of free text: `key = value`, `key: value`,
/// `"key": "value"` for the keys above (case-insensitive, also as a suffix
/// such as `DB_PASSWORD`). The value up to the next quote, comma or end of
/// line becomes `[REDACTED]`. Returns the line and whether it changed.
///
/// This is a safety net for diffs, not a guarantee: it cannot recognise a
/// secret that is not next to a telling key.
pub fn redact_line(line: &str) -> (String, bool) {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    let mut changed = false;
    let mut search = 0;
    while search < lower.len() {
        // earliest key occurrence from `search`
        let Some((at, key)) = TEXT_SECRET_KEYS
            .iter()
            .filter_map(|k| lower[search..].find(k).map(|i| (search + i, *k)))
            .min_by_key(|(i, _)| *i)
        else {
            break;
        };
        let mut i = at + key.len();
        // allow the rest of an identifier (`token_value`, `TOKEN"`), then quotes/spaces
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        while i < bytes.len() && matches!(bytes[i], b'"' | b'\'' | b' ' | b'\t') {
            i += 1;
        }
        if i < bytes.len() && matches!(bytes[i], b'=' | b':') {
            i += 1;
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'"' | b'\'') {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && !matches!(bytes[i], b'"' | b'\'' | b',' | b';' | b'\r' | b'\n')
            {
                i += 1;
            }
            // trailing spaces stay outside the redaction
            let mut end = i;
            while end > start && bytes[end - 1] == b' ' {
                end -= 1;
            }
            let value = &line[start..end];
            if !value.is_empty() && value != crate::domain::event::REDACTED && value != "null" {
                out.push_str(&line[copied..start]);
                out.push_str(crate::domain::event::REDACTED);
                copied = end;
                changed = true;
            }
            search = i.max(at + 1);
        } else {
            search = at + key.len();
        }
    }
    out.push_str(&line[copied..]);
    (out, changed)
}

/// File names whose content is never stored (only the path and that it changed).
pub fn is_sensitive_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.starts_with(".env")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || matches!(
            name.as_str(),
            "credentials"
                | ".netrc"
                | ".npmrc"
                | ".pypirc"
                | "secrets.json"
                | "google-services.json"
        )
        || [
            ".pem",
            ".key",
            ".p12",
            ".pfx",
            ".keystore",
            ".jks",
            ".mobileprovision",
        ]
        .iter()
        .any(|ext| name.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_assigned_secrets_in_text() {
        let cases = [
            ("+DB_PASSWORD=hunter2", "+DB_PASSWORD=[REDACTED]"),
            (
                "+  \"api_key\": \"sk_live_123\",",
                "+  \"api_key\": \"[REDACTED]\",",
            ),
            (
                "-Authorization: Bearer abc.def",
                "-Authorization: [REDACTED]",
            ),
            (
                "const token = 'x1'; const secret='y2'",
                "const token = '[REDACTED]'; const secret='[REDACTED]'",
            ),
            (
                "+ let tokenizer = new Tokenizer()",
                "+ let tokenizer = [REDACTED]",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(redact_line(input).0, want, "{input}");
        }
        // no assignment, or nothing to hide
        for keep in [
            "// rotate the token daily",
            "password: null",
            "secret = [REDACTED]",
            "plain line",
            "Đổi mật khẩu",
        ] {
            assert_eq!(redact_line(keep), (keep.to_owned(), false), "{keep}");
        }
    }

    #[test]
    fn sensitive_file_names() {
        for p in [
            ".env",
            "app/.env.production",
            "certs/server.PEM",
            "keys/id_rsa",
            "android/app/google-services.json",
            "release.keystore",
        ] {
            assert!(is_sensitive_file(p), "{p}");
        }
        for p in [
            "src/env.ts",
            "docs/keys.md",
            "environment.yml",
            "tệp có dấu cách.txt",
        ] {
            assert!(!is_sensitive_file(p), "{p}");
        }
    }

    #[test]
    fn redacts_sensitive_keys_at_any_depth_and_keeps_the_rest() {
        let mut v = json!({
            "headers": {"Authorization": "Bearer abc", "Accept": "json", "cookie": null},
            "items": [{"password": "hunter2", "id": 1}, {"api_key": "[REDACTED]"}],
            "SECRET": {"nested": "x"}
        });
        assert_eq!(redact(&mut v), 3);
        assert_eq!(
            v,
            json!({
                "headers": {"Authorization": "[REDACTED]", "Accept": "json", "cookie": null},
                "items": [{"password": "[REDACTED]", "id": 1}, {"api_key": "[REDACTED]"}],
                "SECRET": "[REDACTED]"
            })
        );
        assert_eq!(redact(&mut v), 0, "idempotent");
    }

    /// Regression (stage 08): a mobile log line `{"token": "..."}` reached the
    /// live view and the recording because only the contract's exact keys
    /// were redacted in JSON.
    #[test]
    fn redacts_keys_that_contain_a_secret_word() {
        let mut v = json!({
            "token": "t1", "csrfToken": "t2", "X-Api-Key": "k", "db_password": "p",
            "Set-Cookie": "c", "session": {"refreshToken": "r"},
            "request_id": "req_1", "tokens_used": 3, "operation": "sync"
        });
        assert_eq!(redact(&mut v), 7);
        assert_eq!(v["request_id"], "req_1");
        assert_eq!(v["operation"], "sync");
        assert_eq!(v["tokens_used"], "[REDACTED]", "errs toward hiding");
        for k in [
            "id",
            "request_id",
            "operation_id",
            "step",
            "kind",
            "message",
        ] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    /// Regression (stage 09): a backend log line `{"auth": "Bearer <token>"}`
    /// kept the token because `auth` is not a secret key name.
    #[test]
    fn credentials_are_hidden_under_any_key() {
        let mut v = json!({"auth": "Bearer tok-1", "hdr": ["basic dXNlcjpwYXNz"], "note": "Bearer", "msg": "the bearer of bad news"});
        assert_eq!(redact(&mut v), 2);
        assert_eq!(
            v,
            json!({"auth": "[REDACTED]", "hdr": ["[REDACTED]"], "note": "Bearer", "msg": "the bearer of bad news"})
        );
        // regression: found by the native smoke on a repo path `kho thử nghiệm`
        // (slicing at byte 7 fell inside `ử`)
        for text in ["kho thử nghiệm", "ửửửửửửửửửửử", "日本語のテキスト"]
        {
            let mut v = json!({ "path": text });
            assert_eq!(redact(&mut v), 0);
        }
        assert!(is_credential("Bearer ✓✓✓"));
    }
}
