//! Payload diff with volatile paths removed. Used both to classify aligned
//! rows (collect mode) and to score candidate pairings (count-only mode).

use serde_json::{Map, Value};

use super::volatile::{Seg, VolatilePath, any_matches, render_path};

const MAX_STRING_PREVIEW: usize = 200;
const MAX_VALUE_PREVIEW: usize = 512;

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDiff {
    /// `payload.a.b[2]`; `…[len]` reports an array length change.
    pub path: String,
    /// `None` means the field is absent on that side.
    pub baseline: Option<Value>,
    pub candidate: Option<Value>,
}

#[derive(Debug, Default)]
pub struct DiffOut {
    pub diffs: Vec<FieldDiff>,
    pub truncated: bool,
    pub equal_leaves: usize,
    pub total_leaves: usize,
}

impl DiffOut {
    pub fn is_equal(&self) -> bool {
        self.equal_leaves == self.total_leaves
    }

    /// 1.0 when every compared leaf is equal (or nothing was compared).
    pub fn similarity(&self) -> f64 {
        if self.total_leaves == 0 {
            1.0
        } else {
            self.equal_leaves as f64 / self.total_leaves as f64
        }
    }
}

/// `limit == 0` counts leaves only and never allocates field diffs.
pub fn diff_payloads(
    b: &Map<String, Value>,
    c: &Map<String, Value>,
    vol: &[VolatilePath],
    limit: usize,
) -> DiffOut {
    let mut d = Differ {
        vol,
        limit,
        out: DiffOut::default(),
        path: Vec::with_capacity(8),
    };
    d.object(b, c);
    d.out
}

struct Differ<'v, 'a> {
    vol: &'v [VolatilePath],
    limit: usize,
    out: DiffOut,
    path: Vec<Seg<'a>>,
}

impl<'a> Differ<'_, 'a> {
    fn push(&mut self, baseline: Option<&Value>, candidate: Option<&Value>) {
        if self.limit == 0 {
            return;
        }
        if self.out.diffs.len() >= self.limit {
            self.out.truncated = true;
            return;
        }
        self.out.diffs.push(FieldDiff {
            path: render_path(&self.path),
            baseline: baseline.map(preview),
            candidate: candidate.map(preview),
        });
    }

    fn volatile(&self) -> bool {
        any_matches(self.vol, &self.path)
    }

    fn object(&mut self, b: &'a Map<String, Value>, c: &'a Map<String, Value>) {
        for (k, bv) in b {
            self.path.push(Seg::Key(k));
            if !self.volatile() {
                match c.get(k) {
                    Some(cv) => self.value(bv, cv),
                    None => self.one_sided(Some(bv), None),
                }
            }
            self.path.pop();
        }
        for (k, cv) in c {
            if b.contains_key(k) {
                continue;
            }
            self.path.push(Seg::Key(k));
            if !self.volatile() {
                self.one_sided(None, Some(cv));
            }
            self.path.pop();
        }
    }

    fn value(&mut self, b: &'a Value, c: &'a Value) {
        match (b, c) {
            (Value::Object(bm), Value::Object(cm)) => self.object(bm, cm),
            (Value::Array(ba), Value::Array(ca)) => {
                if ba.len() != ca.len() {
                    self.out.total_leaves += 1;
                    if self.limit > 0 {
                        let mut p = render_path(&self.path);
                        p.push_str("[len]");
                        if self.out.diffs.len() < self.limit {
                            self.out.diffs.push(FieldDiff {
                                path: p,
                                baseline: Some(Value::from(ba.len())),
                                candidate: Some(Value::from(ca.len())),
                            });
                        } else {
                            self.out.truncated = true;
                        }
                    }
                }
                for i in 0..ba.len().max(ca.len()) {
                    self.path.push(Seg::Index(i));
                    if !self.volatile() {
                        match (ba.get(i), ca.get(i)) {
                            (Some(x), Some(y)) => self.value(x, y),
                            (x, y) => self.one_sided(x, y),
                        }
                    }
                    self.path.pop();
                }
            }
            _ => {
                self.out.total_leaves += 1;
                if b == c {
                    self.out.equal_leaves += 1;
                } else {
                    self.push(Some(b), Some(c));
                }
            }
        }
    }

    /// A field present on one side only counts as one differing leaf.
    fn one_sided(&mut self, b: Option<&Value>, c: Option<&Value>) {
        self.out.total_leaves += 1;
        self.push(b, c);
    }
}

/// Keep IPC payloads bounded: long strings and large subtrees become previews.
pub fn preview(v: &Value) -> Value {
    match v {
        Value::String(s) if s.chars().count() > MAX_STRING_PREVIEW => {
            let mut t: String = s.chars().take(MAX_STRING_PREVIEW).collect();
            t.push('…');
            Value::String(t)
        }
        Value::Object(_) | Value::Array(_) => {
            let s = v.to_string();
            if s.len() > MAX_VALUE_PREVIEW {
                let mut t: String = s.chars().take(MAX_VALUE_PREVIEW).collect();
                t.push('…');
                Value::String(t)
            } else {
                v.clone()
            }
        }
        _ => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn vol(ps: &[&str]) -> Vec<VolatilePath> {
        ps.iter().map(|p| VolatilePath::parse(p).unwrap()).collect()
    }

    #[test]
    fn equal_payloads_ignoring_volatile() {
        let b = obj(json!({"status": 200, "duration_ms": 118, "body": {"n": 1}}));
        let c = obj(json!({"status": 200, "duration_ms": 162, "body": {"n": 1}}));
        let d = diff_payloads(&b, &c, &vol(&["**.duration_ms"]), 10);
        assert!(d.is_equal(), "{:?}", d.diffs);
        assert_eq!(d.total_leaves, 2);
        let d = diff_payloads(&b, &c, &[], 10);
        assert_eq!(d.diffs.len(), 1);
        assert_eq!(d.diffs[0].path, "payload.duration_ms");
    }

    #[test]
    fn arrays_report_length_and_elements() {
        let b = obj(json!({"ids": ["a", "b"]}));
        let c = obj(json!({"ids": ["x", "a", "b"]}));
        let d = diff_payloads(&b, &c, &[], 10);
        let paths: Vec<_> = d.diffs.iter().map(|x| x.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "payload.ids[len]",
                "payload.ids[0]",
                "payload.ids[1]",
                "payload.ids[2]"
            ]
        );
        assert_eq!(d.diffs[3].baseline, None);
        assert_eq!(d.diffs[3].candidate, Some(json!("b")));
    }

    #[test]
    fn missing_and_added_keys_and_type_changes() {
        let b = obj(json!({"a": 1, "b": {"x": 1}}));
        let c = obj(json!({"b": 2, "c": true}));
        let d = diff_payloads(&b, &c, &[], 10);
        let paths: Vec<_> = d.diffs.iter().map(|x| x.path.as_str()).collect();
        assert_eq!(paths, ["payload.a", "payload.b", "payload.c"]);
        assert_eq!(d.diffs[1].baseline, Some(json!({"x": 1})));
    }

    #[test]
    fn limit_and_count_only_mode() {
        let b = obj(json!({"a": 1, "b": 2, "c": 3}));
        let c = obj(json!({"a": 9, "b": 9, "c": 3}));
        let d = diff_payloads(&b, &c, &[], 1);
        assert_eq!(d.diffs.len(), 1);
        assert!(d.truncated);
        let d = diff_payloads(&b, &c, &[], 0);
        assert!(d.diffs.is_empty());
        assert_eq!((d.equal_leaves, d.total_leaves), (1, 3));
        assert!((d.similarity() - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn previews_are_bounded() {
        let long = "x".repeat(1000);
        assert_eq!(preview(&json!(long)).as_str().unwrap().chars().count(), 201);
        let big = json!({"k": "y".repeat(600)});
        assert!(preview(&big).is_string());
    }
}
