//! Event contract v1. See fixtures/foreground-duplicate-tx/v1/README.md.
//!
//! Pure data + validation. No I/O.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const EVENT_SCHEMA_VERSION: u64 = 1;

/// Payload keys that must never carry a real value (compared case-insensitively).
pub const SENSITIVE_KEYS: &[&str] = &[
    "authorization",
    "cookie",
    "set-cookie",
    "password",
    "access_token",
    "refresh_token",
    "api_key",
    "secret",
];
pub const REDACTED: &str = "[REDACTED]";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub schema_version: u64,
    pub run_id: String,
    pub source: SourceRef,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_time: Option<String>,
    pub ingest_time: String,
    pub operation: String,
    pub step: String,
    #[serde(default, skip_serializing_if = "Correlation::is_empty")]
    pub correlation: Correlation,
    pub payload: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Quality::is_clean")]
    pub quality: Quality,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRef {
    pub id: String,
    pub kind: SourceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Mobile,
    Backend,
    Database,
    Git,
    Tool,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Mobile => "mobile",
            SourceKind::Backend => "backend",
            SourceKind::Database => "database",
            SourceKind::Git => "git",
            SourceKind::Tool => "tool",
        }
    }
}

/// Correlation IDs link events *within* a run. They are random per run and
/// must never be used to align two runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correlation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
}

impl Correlation {
    pub fn is_empty(&self) -> bool {
        self == &Correlation::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<Gap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated_fields: Vec<String>,
}

impl Quality {
    pub fn is_clean(&self) -> bool {
        self.gap.is_none() && self.truncated_fields.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_events: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventError {
    /// `schema_version` present but not one we understand.
    UnsupportedVersion { found: String },
    /// Structure or field values do not satisfy the contract.
    Invalid(String),
    /// A sensitive payload key carries a non-redacted value.
    Unsanitized { path: String },
}

/// Decode one already-parsed JSON value into a validated v1 event.
///
/// The version is checked before the shape, so a future producer gets
/// `UnsupportedVersion` instead of a confusing field error.
pub fn decode_event(value: Value) -> Result<Event, EventError> {
    let version = match value.get("schema_version") {
        None => return Err(EventError::Invalid("missing field `schema_version`".into())),
        Some(v) => v,
    };
    if version.as_u64() != Some(EVENT_SCHEMA_VERSION) {
        return Err(EventError::UnsupportedVersion {
            found: version.to_string(),
        });
    }
    let event: Event =
        serde_json::from_value(value).map_err(|e| EventError::Invalid(e.to_string()))?;
    validate(&event)?;
    Ok(event)
}

fn validate(e: &Event) -> Result<(), EventError> {
    let non_empty = [
        ("run_id", &e.run_id),
        ("source.id", &e.source.id),
        ("operation", &e.operation),
        ("step", &e.step),
    ];
    for (name, v) in non_empty {
        if v.trim().is_empty() {
            return Err(EventError::Invalid(format!("`{name}` must not be empty")));
        }
    }
    if e.seq == 0 {
        return Err(EventError::Invalid("`seq` starts at 1".into()));
    }
    if !looks_like_rfc3339(&e.ingest_time) {
        return Err(EventError::Invalid(format!(
            "`ingest_time` is not RFC 3339: {:?}",
            e.ingest_time
        )));
    }
    if let Some(t) = &e.source_time {
        if !looks_like_rfc3339(t) {
            return Err(EventError::Invalid(format!(
                "`source_time` is not RFC 3339: {t:?}"
            )));
        }
    }
    check_sanitized(&e.payload, "payload")
}

fn check_sanitized(map: &Map<String, Value>, prefix: &str) -> Result<(), EventError> {
    for (k, v) in map {
        let path = format!("{prefix}.{k}");
        let sensitive = SENSITIVE_KEYS.iter().any(|s| s.eq_ignore_ascii_case(k));
        if sensitive && !(v.is_null() || v.as_str() == Some(REDACTED)) {
            return Err(EventError::Unsanitized { path });
        }
        check_value(v, &path)?;
    }
    Ok(())
}

fn check_value(v: &Value, path: &str) -> Result<(), EventError> {
    match v {
        Value::Object(m) => check_sanitized(m, path),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                check_value(item, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Shape check only (`YYYY-MM-DDTHH:MM:SS[.frac](Z|±HH:MM)`). Branch Desk never
/// aligns runs by absolute time, so a full calendar check is not needed here.
pub fn looks_like_rfc3339(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20 {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let head_ok = digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && matches!(b[10], b'T' | b't')
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    if !head_ok {
        return false;
    }
    let mut rest = &b[19..];
    if rest.first() == Some(&b'.') {
        let n = rest[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            return false;
        }
        rest = &rest[1 + n..];
    }
    match rest {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({
            "schema_version": 1,
            "run_id": "r",
            "source": {"id": "mobile.android", "kind": "mobile"},
            "seq": 1,
            "ingest_time": "2026-12-08T09:00:00.000Z",
            "operation": "op",
            "step": "s",
            "payload": {}
        })
    }

    #[test]
    fn minimal_event_decodes_and_round_trips() {
        let e = decode_event(base()).unwrap();
        assert_eq!(e.source.kind, SourceKind::Mobile);
        assert!(e.correlation.is_empty());
        assert!(e.quality.is_clean());
        let again = serde_json::to_value(&e).unwrap();
        assert_eq!(again, base());
    }

    #[test]
    fn version_is_checked_before_shape() {
        let mut v = base();
        v["schema_version"] = json!(2);
        v["unknown"] = json!(true);
        assert_eq!(
            decode_event(v),
            Err(EventError::UnsupportedVersion { found: "2".into() })
        );
        let mut v = base();
        v["schema_version"] = json!("1");
        assert!(matches!(
            decode_event(v),
            Err(EventError::UnsupportedVersion { .. })
        ));
        let mut v = base();
        v.as_object_mut().unwrap().remove("schema_version");
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
    }

    #[test]
    fn unknown_fields_and_bad_values_are_rejected() {
        let mut v = base();
        v["extra"] = json!(1);
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
        let mut v = base();
        v["source"]["kind"] = json!("satellite");
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
        let mut v = base();
        v["seq"] = json!(0);
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
        let mut v = base();
        v["step"] = json!("  ");
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
        let mut v = base();
        v["source_time"] = json!("yesterday");
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
        let mut v = base();
        v["payload"] = json!([1, 2]);
        assert!(matches!(decode_event(v), Err(EventError::Invalid(_))));
    }

    #[test]
    fn sensitive_keys_must_be_redacted_at_any_depth() {
        let mut v = base();
        v["payload"] = json!({"headers": {"Authorization": "[REDACTED]", "Cookie": null}});
        assert!(decode_event(v).is_ok());

        let mut v = base();
        v["payload"] = json!({"items": [{"ok": 1}, {"nested": {"Access_Token": "abc"}}]});
        assert_eq!(
            decode_event(v),
            Err(EventError::Unsanitized {
                path: "payload.items[1].nested.Access_Token".into()
            })
        );
    }

    #[test]
    fn rfc3339_shape() {
        for ok in [
            "2026-12-08T09:00:00Z",
            "2026-12-08T09:00:00.1Z",
            "2026-12-08T09:00:00.123456+07:00",
            "2026-12-08t09:00:00-00:30",
        ] {
            assert!(looks_like_rfc3339(ok), "{ok}");
        }
        for bad in [
            "",
            "2026-12-08 09:00:00Z",
            "2026-12-08T09:00:00",
            "2026-12-08T09:00:00.Z",
            "2026-12-08T09:00:00+0700",
            "2026-12-08T09:00:00Zjunk",
        ] {
            assert!(!looks_like_rfc3339(bad), "{bad}");
        }
    }
}
