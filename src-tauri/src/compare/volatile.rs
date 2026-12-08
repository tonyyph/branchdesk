//! Volatile field paths: payload fields that change between runs for reasons
//! unrelated to the bug (durations, retry counters) and must not count as a
//! difference. Business values are kept unless a path is declared here.
//!
//! Syntax (relative to `payload`, the `payload.` prefix is optional):
//! `a.b.c` literal keys (a number also matches an array index), `*` any one
//! key/index, `**` any depth including zero. Example: `**.duration_ms`.

use std::fmt;

/// One step of a JSON path inside a payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seg<'a> {
    Key(&'a str),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pat {
    AnyDepth,
    Any,
    Lit(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolatilePath {
    raw: String,
    pat: Vec<Pat>,
}

impl VolatilePath {
    pub fn parse(s: &str) -> Result<Self, String> {
        let body = s.trim();
        let body = body.strip_prefix("payload.").unwrap_or(body);
        if body.is_empty() {
            return Err(format!("empty volatile path {s:?}"));
        }
        let pat = body
            .split('.')
            .map(|p| match p {
                "" => Err(format!("empty segment in volatile path {s:?}")),
                "**" => Ok(Pat::AnyDepth),
                "*" => Ok(Pat::Any),
                lit => Ok(Pat::Lit(lit.to_owned())),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            raw: format!("payload.{body}"),
            pat,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    pub fn matches(&self, path: &[Seg<'_>]) -> bool {
        match_from(&self.pat, path)
    }
}

impl fmt::Display for VolatilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

fn match_from(p: &[Pat], s: &[Seg<'_>]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((Pat::AnyDepth, rest)) => (0..=s.len()).any(|i| match_from(rest, &s[i..])),
        Some((Pat::Any, rest)) => !s.is_empty() && match_from(rest, &s[1..]),
        Some((Pat::Lit(l), rest)) => {
            let ok = match s.first() {
                Some(Seg::Key(k)) => k == l,
                Some(Seg::Index(i)) => l.parse::<usize>().ok() == Some(*i),
                None => false,
            };
            ok && match_from(rest, &s[1..])
        }
    }
}

pub fn any_matches(vol: &[VolatilePath], path: &[Seg<'_>]) -> bool {
    !path.is_empty() && vol.iter().any(|v| v.matches(path))
}

/// Render a path the way the UI shows it: `payload.after.transactions[1].id`.
pub fn render_path(path: &[Seg<'_>]) -> String {
    let mut s = String::from("payload");
    for seg in path {
        match seg {
            Seg::Key(k) => {
                s.push('.');
                s.push_str(k);
            }
            Seg::Index(i) => {
                s.push('[');
                s.push_str(&i.to_string());
                s.push(']');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use Seg::{Index, Key};

    fn m(p: &str, path: &[Seg<'_>]) -> bool {
        VolatilePath::parse(p).unwrap().matches(path)
    }

    #[test]
    fn literal_wildcard_and_any_depth() {
        assert!(m("duration_ms", &[Key("duration_ms")]));
        assert!(m("payload.duration_ms", &[Key("duration_ms")]));
        assert!(!m("duration_ms", &[Key("body"), Key("duration_ms")]));
        assert!(m("**.duration_ms", &[Key("duration_ms")]));
        assert!(m(
            "**.duration_ms",
            &[Key("a"), Index(3), Key("duration_ms")]
        ));
        assert!(!m("**.duration_ms", &[Key("duration_ms"), Key("x")]));
        assert!(m(
            "after.*.id",
            &[Key("after"), Key("transactions"), Key("id")]
        ));
        assert!(m("rows.*.key", &[Key("rows"), Index(0), Key("key")]));
        assert!(m("rows.1", &[Key("rows"), Index(1)]));
        assert!(!m("rows.1", &[Key("rows"), Index(2)]));
    }

    #[test]
    fn rejects_empty_paths_and_segments() {
        assert!(VolatilePath::parse("").is_err());
        assert!(VolatilePath::parse("payload.").is_err());
        assert!(VolatilePath::parse("a..b").is_err());
        assert_eq!(
            VolatilePath::parse("**.attempt").unwrap().as_str(),
            "payload.**.attempt"
        );
    }

    #[test]
    fn renders_paths() {
        assert_eq!(
            render_path(&[Key("after"), Key("transactions"), Index(1), Key("id")]),
            "payload.after.transactions[1].id"
        );
    }
}
