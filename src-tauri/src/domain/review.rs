//! Change review: the pure parts. A line diff between two versions of one
//! file, sanitized the same way as the Git page's diffs, and the review
//! progress of a session. No I/O.
//!
//! Sanitizing: a file with a sensitive name, or whose either version holds a
//! private key, keeps only its counts (`withheld`). Every other line goes
//! through `redact_line`. Binary or oversized content gives counts only.

use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

use crate::domain::sanitize::{is_sensitive_file, redact_line};

/// File content compared line by line up to this size; larger files get
/// counts from git only.
pub const TEXT_LIMIT: usize = 1024 * 1024;
/// Hunk text kept per diff.
pub const HUNK_TEXT_LIMIT: usize = 64 * 1024;
const CONTEXT: usize = 3;

/// One version of a file, as read from disk or from a commit.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Absent (added or deleted side).
    Missing,
    Text(String),
    Binary,
    TooLarge,
}

impl Content {
    /// Classifies raw bytes: NUL in the first 8 KB or invalid UTF-8 → binary.
    pub fn from_bytes(bytes: &[u8], truncated: bool) -> Self {
        if truncated || bytes.len() > TEXT_LIMIT {
            return Self::TooLarge;
        }
        let head = &bytes[..bytes.len().min(8192)];
        if head.contains(&0) {
            return Self::Binary;
        }
        match std::str::from_utf8(bytes) {
            Ok(s) => Self::Text(s.to_owned()),
            Err(_) => Self::Binary,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Missing => Some(""),
            Self::Text(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewHunk {
    /// `@@ -a,b +c,d @@`
    pub header: String,
    /// Lines with their ` `/`+`/`-` prefix, sanitized, newline-separated.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ReviewDiff {
    pub added: u64,
    pub deleted: u64,
    pub hunks: Vec<ReviewHunk>,
    /// Why there are counts but no lines (sensitive, binary, too large).
    pub withheld: Option<String>,
    /// Hunks were cut at `HUNK_TEXT_LIMIT`.
    pub truncated: bool,
    pub redacted_lines: usize,
}

impl ReviewDiff {
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.deleted == 0 && self.withheld.is_none()
    }
}

fn has_private_key(c: &Content) -> bool {
    matches!(c, Content::Text(s) if s.contains("PRIVATE KEY-----"))
}

/// The change from `old` to `new` for `path`.
pub fn diff(path: &str, old: &Content, new: &Content) -> ReviewDiff {
    let (Some(a), Some(b)) = (old.text(), new.text()) else {
        let why = if matches!(old, Content::TooLarge) || matches!(new, Content::TooLarge) {
            "larger than 1 MB; only the line counts are kept"
        } else {
            "binary file; no lines to show"
        };
        return ReviewDiff {
            withheld: Some(why.into()),
            ..ReviewDiff::default()
        };
    };
    let td = TextDiff::from_lines(a, b);
    let mut out = ReviewDiff::default();
    for change in td.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => out.added += 1,
            ChangeTag::Delete => out.deleted += 1,
            ChangeTag::Equal => {}
        }
    }
    if is_sensitive_file(path) {
        out.withheld = Some("sensitive file name; only the line counts are kept".into());
        return out;
    }
    if has_private_key(old) || has_private_key(new) {
        out.withheld = Some("contains a private key; only the line counts are kept".into());
        return out;
    }
    let mut size = 0usize;
    'groups: for group in td.grouped_ops(CONTEXT) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let (o0, o1) = (first.old_range().start, last.old_range().end);
        let (n0, n1) = (first.new_range().start, last.new_range().end);
        // unified format: a zero-length side starts at the line before
        let start = |s: usize, len: usize| if len == 0 { s } else { s + 1 };
        let header = format!(
            "@@ -{},{} +{},{} @@",
            start(o0, o1 - o0),
            o1 - o0,
            start(n0, n1 - n0),
            n1 - n0
        );
        let mut text = String::new();
        for op in &group {
            for change in td.iter_changes(op) {
                let sign = match change.tag() {
                    ChangeTag::Insert => '+',
                    ChangeTag::Delete => '-',
                    ChangeTag::Equal => ' ',
                };
                let raw = change.value().trim_end_matches(['\n', '\r']);
                let (line, redacted) = redact_line(raw);
                if redacted {
                    out.redacted_lines += 1;
                }
                if size + line.len() + 2 > HUNK_TEXT_LIMIT {
                    out.truncated = true;
                    if !text.is_empty() {
                        out.hunks.push(ReviewHunk { header, text });
                    }
                    break 'groups;
                }
                size += line.len() + 2;
                text.push(sign);
                text.push_str(&line);
                text.push('\n');
            }
        }
        out.hunks.push(ReviewHunk { header, text });
    }
    out
}

// ---- verdicts and progress ------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Undecided,
    Good,
    NeedsChange,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Undecided => "undecided",
            Self::Good => "good",
            Self::NeedsChange => "needs_change",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "undecided" => Some(Self::Undecided),
            "good" => Some(Self::Good),
            "needs_change" => Some(Self::NeedsChange),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Progress {
    pub good: u32,
    pub needs_change: u32,
    pub undecided: u32,
    /// Whole percent of reviewed files marked good (0 with no files).
    pub percent_good: u32,
}

/// Progress over the files still in the review (not discarded or committed).
pub fn progress(verdicts: impl IntoIterator<Item = Verdict>) -> Progress {
    let mut p = Progress::default();
    for v in verdicts {
        match v {
            Verdict::Good => p.good += 1,
            Verdict::NeedsChange => p.needs_change += 1,
            Verdict::Undecided => p.undecided += 1,
        }
    }
    let total = p.good + p.needs_change + p.undecided;
    // floor, so 100 % only when every file is good
    p.percent_good = if total == 0 { 0 } else { p.good * 100 / total };
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Content {
        Content::Text(s.into())
    }

    #[test]
    fn counts_and_hunks_for_a_small_edit() {
        let d = diff("src/a.ts", &t("a\nb\nc\n"), &t("a\nB\nc\nd\n"));
        assert_eq!((d.added, d.deleted), (2, 1));
        assert_eq!(d.hunks.len(), 1);
        assert_eq!(d.hunks[0].header, "@@ -1,3 +1,4 @@");
        assert_eq!(d.hunks[0].text, " a\n-b\n+B\n c\n+d\n");
        assert!(d.withheld.is_none());
    }

    #[test]
    fn a_new_file_is_all_added_and_a_deleted_one_all_removed() {
        let d = diff("n.txt", &Content::Missing, &t("x\ny\n"));
        assert_eq!((d.added, d.deleted), (2, 0));
        assert_eq!(d.hunks[0].header, "@@ -0,0 +1,2 @@");
        let d = diff("n.txt", &t("x\n"), &Content::Missing);
        assert_eq!((d.added, d.deleted), (0, 1));
        assert_eq!(d.hunks[0].header, "@@ -1,1 +0,0 @@");
    }

    #[test]
    fn far_apart_edits_make_two_hunks() {
        let old: String = (1..=30).map(|i| format!("{i}\n")).collect();
        let new: String = (1..=30)
            .map(|i| match i {
                2 => "two\n".to_owned(),
                28 => "twenty-eight\n".to_owned(),
                _ => format!("{i}\n"),
            })
            .collect();
        let d = diff("f", &t(&old), &t(&new));
        assert_eq!(d.hunks.len(), 2);
    }

    #[test]
    fn secrets_are_redacted_and_sensitive_files_withheld() {
        let d = diff("cfg.ts", &t("a\n"), &t("a\napi_key = \"sk-live-123\"\n"));
        assert!(
            !d.hunks[0].text.contains("sk-live-123"),
            "{}",
            d.hunks[0].text
        );
        assert_eq!(d.redacted_lines, 1);

        let d = diff(".env.local", &t("A=1\n"), &t("A=2\n"));
        assert_eq!((d.added, d.deleted), (1, 1));
        assert!(d.hunks.is_empty());
        assert!(d.withheld.unwrap().contains("sensitive"));

        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n";
        let d = diff("notes.md", &t(""), &t(key));
        assert!(d.hunks.is_empty() && d.withheld.unwrap().contains("private key"));
    }

    #[test]
    fn binary_and_large_content_keep_no_lines() {
        assert_eq!(Content::from_bytes(b"a\0b", false), Content::Binary);
        assert_eq!(
            Content::from_bytes(&[0xff, 0xfe, 0x41], false),
            Content::Binary
        );
        assert_eq!(Content::from_bytes(b"abc", true), Content::TooLarge);
        let d = diff("img.png", &Content::Binary, &Content::Binary);
        assert!(d.withheld.unwrap().contains("binary"));
        let d = diff("big.log", &t("a"), &Content::TooLarge);
        assert!(d.withheld.unwrap().contains("1 MB"));
    }

    #[test]
    fn hunk_text_is_capped() {
        let new: String = (0..20_000)
            .map(|i| format!("line {i} with some text\n"))
            .collect();
        let d = diff("gen.txt", &Content::Missing, &t(&new));
        assert_eq!(d.added, 20_000);
        assert!(d.truncated);
        let kept: usize = d.hunks.iter().map(|h| h.text.len()).sum();
        assert!(kept <= HUNK_TEXT_LIMIT);
    }

    #[test]
    fn progress_is_floored_so_100_means_every_file_is_good() {
        use Verdict::*;
        assert_eq!(progress([]).percent_good, 0);
        let p = progress([Good, Good, Undecided, NeedsChange]);
        assert_eq!(
            (p.good, p.needs_change, p.undecided, p.percent_good),
            (2, 1, 1, 50)
        );
        assert_eq!(progress([Good, Good, Undecided]).percent_good, 66);
        assert_eq!(progress([Good, Good]).percent_good, 100);
    }
}
