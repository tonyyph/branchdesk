//! Redaction applied before anything is persisted as evidence.
//!
//! Ingest already rejects unsanitized events (`event::check_sanitized`); this
//! is the second line: whatever reaches the store is redacted again, so a
//! future source that skips validation cannot write a secret into a pin.

use serde_json::Value;

use super::event::{REDACTED, SENSITIVE_KEYS};

/// Replaces the value of every sensitive key (any depth) with `[REDACTED]`.
/// `null` stays `null`. Returns how many values were replaced.
pub fn redact(value: &mut Value) -> usize {
    match value {
        Value::Object(map) => {
            let mut n = 0;
            for (k, v) in map.iter_mut() {
                if SENSITIVE_KEYS.iter().any(|s| s.eq_ignore_ascii_case(k)) {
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
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
