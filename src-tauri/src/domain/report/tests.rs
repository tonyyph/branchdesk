use serde_json::json;

use super::*;

/// Marked secrets: none of these may reach the rendered text.
const SECRETS: &[&str] = &[
    "sk_live_MARKED_SECRET_1",
    "hunter2-MARKED",
    "eyJMARKEDjwt.payload.sig",
    "KEYCHAIN_VALUE_MARKED",
    "card-4111-MARKED",
];

fn scrubber() -> Scrubber {
    Scrubber::new(
        vec!["card_number".into()],
        vec!["KEYCHAIN_VALUE_MARKED".into(), "abc".into()],
    )
}

fn input() -> ReportInput {
    ReportInput {
        title: "Duplicate after foreground # not a heading".into(),
        app_version: "0.1.0".into(),
        exported_at: "2026-12-10 09:00 UTC".into(),
        summary: Some("The bad merge keeps local_7f3a.\n\n1. not a list\n- not a list either; token=sk_live_MARKED_SECRET_1".into()),
        build: vec![
            ("App".into(), "Branch Desk 0.1.0 (debug)".into()),
            ("Commit".into(), "4c3df27 on fix/dedupe-merge, 1 changed file".into()),
            ("Run".into(), "Imported: bad (bad.jsonl), 16 events".into()),
        ],
        steps: vec![
            "Pay 125.000 ₫ to *Demo Coffee*".into(),
            "Send the app to the background, then bring it back".into(),
            "Open Transactions | look for [duplicates] <b>".into(),
        ],
        checks: vec![
            CheckLine { label: "after_count is 2".into(), expected: "2".into(), actual: "3".into(), result: "fail".into() },
            CheckLine { label: "Transaction of a request".into(), expected: "1 row".into(), actual: "—".into(), result: "inconclusive".into() },
        ],
        retest: Some(RetestBlock { playbook: "Retest: duplicate".into(), run_label: "Imported: bad".into(), verdict: "fail".into(), summary: "1 pass, 1 fail, 1 inconclusive".into(), at: "2026-12-10 08:55 UTC".into() }),
        evidence: vec![
            EvidenceBlock {
                title: "refresh_transactions cache.merge".into(),
                kind: "compare_row".into(),
                pinned_at: "2026-12-09 10:00 UTC".into(),
                notes: vec!["The local row survives. Authorization: Bearer eyJMARKEDjwt.payload.sig\nSecond line `code`".into()],
                blocks: vec![Block::Fields(vec![
                    ("payload.after_count".into(), "2".into(), "3".into()),
                    ("payload.after.transactions[0].id".into(), "\"tx_1001\"".into(), "\"local_7f3a\"".into()),
                ])],
            },
            EvidenceBlock {
                title: "1 row × 3 columns from Transaction of a request (local)".into(),
                kind: "db_rows".into(),
                pinned_at: "2026-12-09 10:05 UTC".into(),
                notes: vec![],
                blocks: vec![
                    Block::Table { columns: vec!["id".into(), "card_number".into(), "note".into()], rows: vec![vec!["tx_1001".into(), "card-4111-MARKED".into(), "a|b".into()]] },
                    Block::Code { lang: "sql".into(), text: "SELECT id FROM t WHERE r = :request_id -- password=hunter2-MARKED".into() },
                ],
            },
            EvidenceBlock {
                title: "3 log lines".into(),
                kind: "log_lines".into(),
                pinned_at: "2026-12-09 10:06 UTC".into(),
                notes: vec![],
                blocks: vec![Block::Code {
                    lang: "text".into(),
                    text: "```\nheader: KEYCHAIN_VALUE_MARKED\ncard_number=card-4111-MARKED end\n````".into(),
                }],
            },
        ],
        questions: vec!["Does iOS keep the optimistic row too?".into(), "Why is `merge` matching by id?".into()],
    }
}

fn golden_path() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/export_report.v1.md")
}

#[test]
fn golden_report_has_no_marked_secret() {
    let md = render(&input(), &scrubber());
    for s in SECRETS {
        assert!(!md.contains(s), "{s} leaked:\n{md}");
    }
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(golden_path(), &md).unwrap();
    }
    let golden = std::fs::read_to_string(golden_path())
        .expect("golden export; create with UPDATE_GOLDEN=1 and review it");
    for s in SECRETS {
        assert!(!golden.contains(s), "the golden file itself holds {s}");
    }
    assert_eq!(
        md, golden,
        "export drifted from tests/golden/export_report.v1.md (UPDATE_GOLDEN=1 to regenerate, then review)"
    );
}

#[test]
fn structure_survives_hostile_text() {
    let md = render(&input(), &scrubber());
    // exactly one top heading; user text never opens a heading or a list
    assert_eq!(md.lines().filter(|l| l.starts_with("# ")).count(), 1);
    assert!(md.starts_with("# Duplicate after foreground \\# not a heading\n"));
    assert!(md.contains("\n1\\. not a list"));
    assert!(md.contains("\n\\- not a list either"));
    assert!(md.contains("Open Transactions \\| look for \\[duplicates\\] \\<b\\>"));
    // the fence around content with ``` and ```` is longer than both
    assert!(md.contains("`````text\n"), "{md}");
    let after = md.split("`````text\n").nth(1).unwrap();
    assert!(after.contains("\n`````\n"));
    // table cells keep their columns
    assert!(
        md.contains("| tx\\_1001 | \\[REDACTED\\] | a\\|b |"),
        "{md}"
    );
    assert!(md.contains("Exported from Branch Desk 0.1.0 on"));
    for section in [
        "## Summary",
        "## Build and commit",
        "## Steps to reproduce",
        "## Expected and actual",
        "## Retest",
        "## Evidence",
        "## Open questions",
    ] {
        assert!(md.contains(section), "{section}");
    }
}

#[test]
fn escaping_helpers() {
    assert_eq!(inline("a*b_c`d"), "a\\*b\\_c\\`d");
    assert_eq!(inline("line1\nline2"), "line1 line2");
    assert_eq!(line_start("12) twelve"), "12\\) twelve");
    assert_eq!(inline("12) twelve"), "12) twelve");
    assert_eq!(line_start("- x"), "\\- x");
    assert_eq!(inline("2026-12-10"), "2026-12-10");
    assert_eq!(code_span("a`b"), "``a`b``");
    assert_eq!(code_span("`x`"), "`` `x` ``");
    assert_eq!(code_block("js", "x"), "```js\nx\n```\n");
    assert_eq!(code_block("", "````"), "`````\n````\n`````\n");
    assert_eq!(code_block("bad lang!", "x"), "```badlang\nx\n```\n");
    assert_eq!(value_text(Some(&json!("x"))), "\"x\"");
    assert_eq!(value_text(None), "—");
}

#[test]
fn scrubber_hides_known_values_fields_and_credentials() {
    let sc = scrubber();
    assert_eq!(
        sc.text("value KEYCHAIN_VALUE_MARKED here"),
        "value [REDACTED] here"
    );
    assert_eq!(
        sc.text("abc stays (too short to be a known value)"),
        "abc stays (too short to be a known value)"
    );
    assert_eq!(
        sc.text("card_number: 4111 more"),
        "card_number: [REDACTED] more"
    );
    assert_eq!(sc.text("x Bearer abcdefghijkl y"), "x Bearer [REDACTED] y");
    assert_eq!(sc.text("password=hunter2-MARKED"), "password=[REDACTED]");
    let v = sc.json(&json!({"card_number": "4111", "nested": {"access_token": "t0k", "s": "KEYCHAIN_VALUE_MARKED"}, "n": null}));
    assert_eq!(
        v,
        json!({"card_number": "[REDACTED]", "nested": {"access_token": "[REDACTED]", "s": "[REDACTED]"}, "n": null})
    );
}
