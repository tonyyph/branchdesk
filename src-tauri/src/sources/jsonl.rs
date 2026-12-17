//! Bounded JSONL reader for the v1 event contract.
//!
//! - Never buffers more than `max_line_bytes` of a single line.
//! - One bad line never drops the rest of the file.
//! - Every error carries a 1-based line number and the byte offset of the line start.

use std::io::{self, BufRead};

use serde::Serialize;

use crate::domain::event::{Event, EventError, decode_event};

#[derive(Debug, Clone, Copy)]
pub struct ParseLimits {
    pub max_line_bytes: usize,
    /// Stop recording errors after this many (parsing continues).
    pub max_errors: usize,
    /// Stop reading after this many accepted events.
    pub max_events: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_line_bytes: 256 * 1024,
            max_errors: 200,
            max_events: 1_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseErrorKind {
    LineTooLong,
    InvalidUtf8,
    InvalidJson,
    UnsupportedVersion,
    InvalidEvent,
    UnsanitizedPayload,
    RunMismatch,
}

impl ParseErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LineTooLong => "line_too_long",
            Self::InvalidUtf8 => "invalid_utf8",
            Self::InvalidJson => "invalid_json",
            Self::UnsupportedVersion => "unsupported_version",
            Self::InvalidEvent => "invalid_event",
            Self::UnsanitizedPayload => "unsanitized_payload",
            Self::RunMismatch => "run_mismatch",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub byte_offset: u64,
    pub column: Option<usize>,
    pub kind: ParseErrorKind,
    /// Never contains payload values; safe to log.
    pub message: String,
}

#[derive(Debug, Default)]
pub struct ParseOutput {
    pub events: Vec<Event>,
    pub errors: Vec<ParseError>,
    /// Errors beyond `max_errors` that were counted but not recorded.
    pub errors_omitted: usize,
    /// `max_events` was reached; the rest of the input was not read.
    pub truncated: bool,
    pub lines_read: usize,
}

/// Parse a JSONL stream. `expected_run_id`, when given, rejects events of another run.
pub fn parse_jsonl<R: BufRead>(
    mut reader: R,
    limits: ParseLimits,
    expected_run_id: Option<&str>,
) -> io::Result<ParseOutput> {
    let mut out = ParseOutput::default();
    let mut buf = Vec::with_capacity(4096);
    let mut offset: u64 = 0;
    let mut line_no = 0usize;

    loop {
        if out.events.len() >= limits.max_events {
            out.truncated = !reader.fill_buf()?.is_empty();
            break;
        }
        let read = read_line_bounded(&mut reader, &mut buf, limits.max_line_bytes)?;
        let (consumed, too_long) = match read {
            LineRead::Eof => break,
            LineRead::Line(n) => (n, false),
            LineRead::TooLong(n) => (n, true),
        };
        line_no += 1;
        let line_start = offset;
        offset += consumed as u64;

        let mut push_err = |kind, column, message: String| {
            if out.errors.len() < limits.max_errors {
                out.errors.push(ParseError {
                    line: line_no,
                    byte_offset: line_start,
                    column,
                    kind,
                    message,
                });
            } else {
                out.errors_omitted += 1;
            }
        };

        if too_long {
            push_err(
                ParseErrorKind::LineTooLong,
                None,
                format!(
                    "line is {consumed} bytes, limit is {} bytes",
                    limits.max_line_bytes
                ),
            );
            continue;
        }
        let text = match std::str::from_utf8(&buf) {
            Ok(t) => t,
            Err(e) => {
                push_err(
                    ParseErrorKind::InvalidUtf8,
                    Some(e.valid_up_to() + 1),
                    "line is not valid UTF-8".into(),
                );
                continue;
            }
        };
        if text.trim().is_empty() {
            continue;
        }
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                push_err(
                    ParseErrorKind::InvalidJson,
                    Some(e.column()),
                    json_error_message(&e),
                );
                continue;
            }
        };
        match decode_event(value) {
            Ok(mut ev) => {
                // the contract check above refuses secret *keys*; free text such as
                // `"message": "retry with token=…"` is scrubbed here, before anything is kept
                for v in ev.payload.values_mut() {
                    crate::domain::sanitize::redact(v);
                }
                if let Some(expected) = expected_run_id {
                    if ev.run_id != expected {
                        push_err(
                            ParseErrorKind::RunMismatch,
                            None,
                            format!("run_id {:?} does not match {:?}", ev.run_id, expected),
                        );
                        continue;
                    }
                }
                out.events.push(ev);
            }
            Err(EventError::UnsupportedVersion { found }) => push_err(
                ParseErrorKind::UnsupportedVersion,
                None,
                format!("schema_version {found} is not supported (supported: 1)"),
            ),
            Err(EventError::Invalid(msg)) => push_err(ParseErrorKind::InvalidEvent, None, msg),
            Err(EventError::Unsanitized { path }) => push_err(
                ParseErrorKind::UnsanitizedPayload,
                None,
                format!("sensitive field `{path}` is not redacted"),
            ),
        }
    }
    out.lines_read = line_no;
    Ok(out)
}

/// serde_json messages for syntax errors do not echo input, but strip the
/// trailing " at line X column Y" since we report positions ourselves.
fn json_error_message(e: &serde_json::Error) -> String {
    let s = e.to_string();
    match s.rfind(" at line ") {
        Some(i) => s[..i].to_owned(),
        None => s,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LineRead {
    Eof,
    /// Line read into the buffer; value is bytes consumed including the newline.
    Line(usize),
    /// Line exceeded the limit and was skipped; buffer is empty.
    TooLong(usize),
}

fn read_line_bounded<R: BufRead>(r: &mut R, buf: &mut Vec<u8>, max: usize) -> io::Result<LineRead> {
    buf.clear();
    let mut consumed = 0usize;
    let mut too_long = false;
    loop {
        let (used, done) = {
            let available = match r.fill_buf() {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if available.is_empty() {
                if consumed == 0 {
                    return Ok(LineRead::Eof);
                }
                break;
            }
            let (chunk, done) = match available.iter().position(|&b| b == b'\n') {
                Some(i) => (&available[..i], true),
                None => (available, false),
            };
            if !too_long {
                if buf.len() + chunk.len() > max {
                    too_long = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(chunk);
                }
            }
            (chunk.len() + usize::from(done), done)
        };
        r.consume(used);
        consumed += used;
        if done {
            break;
        }
    }
    if too_long {
        return Ok(LineRead::TooLong(consumed));
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    Ok(LineRead::Line(consumed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    const OK: &str = r#"{"schema_version":1,"run_id":"r","source":{"id":"m","kind":"mobile"},"seq":1,"ingest_time":"2026-12-08T09:00:00Z","operation":"o","step":"s","payload":{}}"#;

    fn ok_line(seq: u64) -> String {
        OK.replace("\"seq\":1", &format!("\"seq\":{seq}"))
    }

    fn parse(input: &str) -> ParseOutput {
        parse_jsonl(Cursor::new(input.as_bytes()), ParseLimits::default(), None).unwrap()
    }

    #[test]
    fn reads_lines_with_and_without_trailing_newline_and_crlf() {
        let out = parse(&format!("{}\r\n\n{}", ok_line(1), ok_line(2)));
        assert_eq!(out.events.len(), 2);
        assert!(out.errors.is_empty());
        assert_eq!(out.lines_read, 3);
    }

    #[test]
    fn invalid_json_reports_line_offset_and_column_and_continues() {
        let first = ok_line(1);
        let input = format!("{first}\n{{\"schema_version\":1,\n{}\n", ok_line(2));
        let out = parse(&input);
        assert_eq!(out.events.len(), 2);
        assert_eq!(out.errors.len(), 1);
        let e = &out.errors[0];
        assert_eq!(e.line, 2);
        assert_eq!(e.byte_offset, first.len() as u64 + 1);
        assert_eq!(e.kind, ParseErrorKind::InvalidJson);
        assert_eq!(e.column, Some(20));
        assert!(!e.message.contains(" at line "));
    }

    #[test]
    fn long_line_is_skipped_without_buffering_it() {
        let limits = ParseLimits {
            max_line_bytes: 64,
            ..Default::default()
        };
        let long = "x".repeat(10_000);
        let input = format!("{long}\n{}\n", "y".repeat(10));
        // tiny BufReader capacity forces the multi-chunk path
        let reader = BufReader::with_capacity(16, Cursor::new(input.into_bytes()));
        let out = parse_jsonl(reader, limits, None).unwrap();
        assert_eq!(out.errors.len(), 2);
        assert_eq!(out.errors[0].kind, ParseErrorKind::LineTooLong);
        assert_eq!(out.errors[0].line, 1);
        assert!(out.errors[0].message.contains("10001 bytes"));
        assert_eq!(out.errors[1].kind, ParseErrorKind::InvalidJson);
        assert_eq!(out.errors[1].line, 2);
        assert_eq!(out.errors[1].byte_offset, 10_001);
    }

    #[test]
    fn line_exactly_at_limit_is_accepted() {
        let line = ok_line(1);
        let limits = ParseLimits {
            max_line_bytes: line.len(),
            ..Default::default()
        };
        let out = parse_jsonl(Cursor::new(format!("{line}\n")), limits, None).unwrap();
        assert_eq!(out.events.len(), 1, "{:?}", out.errors);
        let limits = ParseLimits {
            max_line_bytes: line.len() - 1,
            ..Default::default()
        };
        let out = parse_jsonl(Cursor::new(line), limits, None).unwrap();
        assert_eq!(out.errors[0].kind, ParseErrorKind::LineTooLong);
    }

    #[test]
    fn invalid_utf8_is_reported() {
        let mut bytes = b"{\"a\":\"".to_vec();
        bytes.extend_from_slice(&[0xff, 0xfe]);
        bytes.extend_from_slice(b"\"}\n");
        bytes.extend_from_slice(ok_line(1).as_bytes());
        let out = parse_jsonl(Cursor::new(bytes), ParseLimits::default(), None).unwrap();
        assert_eq!(out.events.len(), 1);
        assert_eq!(out.errors[0].kind, ParseErrorKind::InvalidUtf8);
        assert_eq!(out.errors[0].column, Some(7));
    }

    #[test]
    fn version_shape_sanitize_and_run_errors_map_to_kinds() {
        let input = [
            OK.replace("\"schema_version\":1", "\"schema_version\":2"),
            OK.replace("\"step\":\"s\"", "\"stepp\":\"s\""),
            OK.replace("\"payload\":{}", "\"payload\":{\"password\":\"hunter2\"}"),
        ]
        .join("\n");
        let out = parse(&input);
        let kinds: Vec<_> = out.errors.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [
                ParseErrorKind::UnsupportedVersion,
                ParseErrorKind::InvalidEvent,
                ParseErrorKind::UnsanitizedPayload
            ]
        );
        // the secret value must not leak into the error message
        assert!(out.errors.iter().all(|e| !e.message.contains("hunter2")));

        let out = parse_jsonl(Cursor::new(OK), ParseLimits::default(), Some("other")).unwrap();
        assert_eq!(out.errors[0].kind, ParseErrorKind::RunMismatch);
    }

    #[test]
    fn error_and_event_caps() {
        let limits = ParseLimits {
            max_errors: 2,
            max_events: 3,
            ..Default::default()
        };
        let bad = "nope\n".repeat(5);
        let out = parse_jsonl(Cursor::new(bad), limits, None).unwrap();
        assert_eq!(out.errors.len(), 2);
        assert_eq!(out.errors_omitted, 3);

        let many: String = (1..=5).map(|i| ok_line(i) + "\n").collect();
        let out = parse_jsonl(Cursor::new(many), limits, None).unwrap();
        assert_eq!(out.events.len(), 3);
        assert!(out.truncated);

        let exact: String = (1..=3).map(|i| ok_line(i) + "\n").collect();
        let out = parse_jsonl(Cursor::new(exact), limits, None).unwrap();
        assert!(!out.truncated);
    }

    #[test]
    fn empty_input() {
        let out = parse("");
        assert!(out.events.is_empty() && out.errors.is_empty());
        assert_eq!(out.lines_read, 0);
    }
}
