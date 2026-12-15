use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;

fn p(name: &str, ty: ParamType) -> Param {
    Param {
        name: name.into(),
        ty,
    }
}

#[test]
fn placeholders_become_bound_parameters_outside_strings_comments_and_casts() {
    let params = [
        p("request_id", ParamType::Text),
        p("min", ParamType::Numeric),
    ];
    let sql = "SELECT ':not_me', \"col:x\", amount::numeric -- :nor_me\n/* :no */ FROM t WHERE r = :request_id AND a >= :min OR r2 = :request_id AND $$ :x $$ = $tag$ :y $tag$";
    let b = bind_placeholders(sql, &params, "postgres").unwrap();
    assert_eq!(
        b.sql,
        "SELECT ':not_me', \"col:x\", amount::numeric -- :nor_me\n/* :no */ FROM t WHERE r = $1::text::text AND a >= $2::text::numeric OR r2 = $1::text::text AND $$ :x $$ = $tag$ :y $tag$"
    );
    assert_eq!(b.order, [0, 1]);
    let b = bind_placeholders(
        "SELECT * FROM t WHERE id = :min AND r = :request_id AND 'it''s :x'",
        &params,
        "sqlite",
    )
    .unwrap();
    assert_eq!(
        b.sql,
        "SELECT * FROM t WHERE id = ?1 AND r = ?2 AND 'it''s :x'"
    );
    assert_eq!(b.order, [1, 0]);
    assert_eq!(
        bind_placeholders("SELECT :other", &params, "sqlite")
            .unwrap_err()
            .code,
        "invalid"
    );
    let e = bind_placeholders("SELECT :request_id", &params, "sqlite").unwrap_err();
    assert!(
        e.message.contains(":min is declared but not used"),
        "{}",
        e.message
    );
    // `:1` and time literals are not parameters
    assert_eq!(
        bind_placeholders("SELECT '12:30', x:1", &[], "sqlite")
            .unwrap()
            .sql,
        "SELECT '12:30', x:1"
    );
}

#[test]
fn values_are_checked_against_their_types() {
    assert!(check_value(&p("n", ParamType::Int), "42").is_ok());
    assert!(check_value(&p("n", ParamType::Int), "4.2").is_err());
    assert!(check_value(&p("n", ParamType::Numeric), "-1250.50").is_ok());
    assert!(check_value(&p("n", ParamType::Numeric), "1e3").is_err());
    assert!(check_value(&p("b", ParamType::Bool), "maybe").is_err());
    assert!(
        check_value(&p("t", ParamType::Text), "'; DROP TABLE x; --").is_ok(),
        "bound, never pasted"
    );
    assert!(
        check_param_name("request_id").is_ok()
            && check_param_name("1x").is_err()
            && check_param_name("a-b").is_err()
    );
}

#[test]
fn profiles_require_tls_away_from_this_mac() {
    let pg = |host: &str, ssl: &str| DbConfig::Postgres {
        host: host.into(),
        port: 5432,
        database: "ledger".into(),
        user: "reader".into(),
        sslmode: ssl.into(),
    };
    assert!(pg("127.0.0.1", "disable").check().is_ok());
    assert!(pg("db.staging.example", "verify-full").check().is_ok());
    assert!(
        pg("db.staging.example", "disable")
            .check()
            .unwrap_err()
            .message
            .contains("use TLS")
    );
    assert!(pg("db", "prefer").check().is_err());
    assert!(pg("bad host", "verify-full").check().is_err());
}

#[test]
fn numeric_binary_is_decoded_exactly() {
    // ndigits, weight, sign, dscale, digits (base 10000)
    let raw = |nd: u16, w: i16, sign: u16, ds: u16, d: &[u16]| {
        let mut v = Vec::new();
        for x in [nd, w as u16, sign, ds] {
            v.extend_from_slice(&x.to_be_bytes());
        }
        for x in d {
            v.extend_from_slice(&x.to_be_bytes());
        }
        v
    };
    assert_eq!(
        postgres::numeric_text(&raw(1, 0, 0, 2, &[1250])).unwrap(),
        "1250.00"
    );
    assert_eq!(
        postgres::numeric_text(&raw(2, 1, 0x4000, 2, &[12, 3456])).unwrap(),
        "-123456.00"
    );
    assert_eq!(
        postgres::numeric_text(&raw(1, -1, 0, 4, &[12])).unwrap(),
        "0.0012"
    );
    assert_eq!(
        postgres::numeric_text(&raw(1, -2, 0, 8, &[12])).unwrap(),
        "0.00000012"
    );
    assert_eq!(
        postgres::numeric_text(&raw(3, 0, 0, 5, &[7, 1234, 5000])).unwrap(),
        "7.12345"
    );
    assert_eq!(postgres::numeric_text(&raw(0, 0, 0, 0, &[])).unwrap(), "0");
    assert_eq!(
        postgres::numeric_text(&raw(0, 0, 0xC000, 0, &[])).unwrap(),
        "NaN"
    );
    assert_eq!(
        postgres::timestamp_for_test(0, true),
        "2000-01-01 00:00:00.000000Z"
    );
    assert_eq!(
        postgres::timestamp_for_test(850_000_000_000_000, false),
        "2026-12-07 23:06:40.000000"
    );
}

#[test]
fn secret_columns_and_credentials_are_hidden() {
    let r = QueryResult {
        columns: vec![
            Column {
                name: "id".into(),
                db_type: "text".into(),
                hidden: false,
            },
            Column {
                name: "api_token".into(),
                db_type: "text".into(),
                hidden: false,
            },
            Column {
                name: "ssn".into(),
                db_type: "text".into(),
                hidden: false,
            },
            Column {
                name: "meta".into(),
                db_type: "jsonb".into(),
                hidden: false,
            },
            Column {
                name: "note".into(),
                db_type: "text".into(),
                hidden: false,
            },
        ],
        rows: vec![
            vec![
                Cell::of("text", Some("tx_1".into())),
                Cell::of("text", Some("tok-1".into())),
                Cell::of("text", Some("123-45".into())),
                Cell::of("json", Some(r#"{"password":"x","n":1}"#.into())),
                Cell::of("text", Some("Bearer abc.def".into())),
            ],
            vec![
                Cell::null(),
                Cell::null(),
                Cell::null(),
                Cell::null(),
                Cell::of("text", Some(String::new())),
            ],
        ],
        truncated: false,
        row_cap: 10,
        elapsed_ms: 1,
    };
    let s = sanitize(r, &["SSN".into()]);
    let hidden: Vec<bool> = s.columns.iter().map(|c| c.hidden).collect();
    assert_eq!(hidden, [false, true, true, false, false]);
    let row = &s.rows[0];
    assert_eq!((row[1].kind, row[2].kind), ("redacted", "redacted"));
    assert_eq!(
        row[3].value.as_deref(),
        Some(r#"{"n":1,"password":"[REDACTED]"}"#)
    );
    assert_eq!(row[4].kind, "redacted");
    // NULL stays NULL (also in hidden columns), empty text stays empty
    assert_eq!(
        (
            s.rows[1][1].kind,
            s.rows[1][4].kind,
            s.rows[1][4].value.as_deref()
        ),
        ("null", "text", Some(""))
    );
}

// ---- SQLite, a real file ------------------------------------------------------------------

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("branchdesk-sql-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fixture_db(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("ledger.sqlite");
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE transactions (id TEXT PRIMARY KEY, amount NUMERIC(12,2), created_at TIMESTAMP, note TEXT, meta JSON, api_token TEXT, data BLOB, flag BOOLEAN);
         INSERT INTO transactions VALUES ('tx_1', '1250.00', '2026-12-09 09:55:30', NULL, '{\"password\":\"p\"}', 'tok', x'0102', 1);
         INSERT INTO transactions VALUES ('tx_2', 99.5, '2026-12-09 09:56:00', '', '{}', 'tok', NULL, 0);",
    )
    .unwrap();
    let long = "x".repeat(10_000);
    c.execute(
        "INSERT INTO transactions (id, note) VALUES ('tx_3', ?1)",
        [&long],
    )
    .unwrap();
    path
}

fn run_sqlite(
    c: &rusqlite::Connection,
    sql: &str,
    params: &[Param],
    values: &[&str],
    cap: i64,
    timeout_ms: u64,
) -> Result<QueryResult, SqlError> {
    let b = bind_placeholders(sql, params, "sqlite")?;
    let v: Vec<String> = values.iter().map(|s| (*s).to_owned()).collect();
    sqlite::run(
        c,
        &b,
        params,
        &v,
        cap,
        Duration::from_millis(timeout_ms),
        Arc::new(AtomicBool::new(false)),
    )
}

#[test]
fn sqlite_results_are_typed_and_the_file_is_read_only() {
    let dir = tmp("lite");
    let data = dir.join("app-data");
    std::fs::create_dir_all(&data).unwrap();
    let path = fixture_db(&dir);
    let c = sqlite::open(&path, &data).unwrap();
    let r = run_sqlite(
        &c,
        "SELECT * FROM transactions ORDER BY id",
        &[],
        &[],
        100,
        5000,
    )
    .unwrap();
    let r = sanitize(r, &[]);
    assert_eq!(r.rows.len(), 3);
    let kinds: Vec<&str> = r.rows[0].iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            "text",
            "decimal",
            "timestamp",
            "null",
            "json",
            "redacted",
            "bytes",
            "bool"
        ]
    );
    // NUMERIC affinity stores '1250.00' as the integer 1250: shown as the DB holds it
    assert_eq!(r.rows[0][1].value.as_deref(), Some("1250"));
    assert_eq!(r.rows[1][1].kind, "decimal");
    assert_eq!(
        (r.rows[1][3].kind, r.rows[1][3].value.as_deref()),
        ("text", Some("")),
        "empty is not NULL"
    );
    assert_eq!(
        r.rows[0][4].value.as_deref(),
        Some(r#"{"password":"[REDACTED]"}"#)
    );
    assert_eq!(r.rows[0][6].value.as_deref(), Some("0102"));
    let long = &r.rows[2][3];
    assert_eq!(
        (long.value.as_ref().unwrap().len(), long.full_len),
        (PREVIEW_CHARS, Some(10_000))
    );

    // bound parameter, never pasted
    let ps = [p("id", ParamType::Text)];
    let r = run_sqlite(
        &c,
        "SELECT id FROM transactions WHERE id = :id",
        &ps,
        &["tx_2' OR '1'='1"],
        100,
        5000,
    )
    .unwrap();
    assert_eq!(r.rows.len(), 0);
    let r = run_sqlite(
        &c,
        "SELECT id FROM transactions WHERE id = :id",
        &ps,
        &["tx_2"],
        100,
        5000,
    )
    .unwrap();
    assert_eq!(r.rows.len(), 1);

    // writes refused, one statement only, row cap
    for w in [
        "DELETE FROM transactions",
        "INSERT INTO transactions (id) VALUES ('x')",
        "CREATE TABLE y (a)",
        "PRAGMA query_only = OFF",
    ] {
        let e = run_sqlite(&c, w, &[], &[], 100, 5000);
        if w.starts_with("PRAGMA") {
            // the pragma may run; writes must still fail afterwards
            let e2 = run_sqlite(&c, "DELETE FROM transactions", &[], &[], 100, 5000).unwrap_err();
            assert_eq!(e2.code, "write_refused", "{e2:?}");
            let _ = e;
        } else {
            assert_eq!(e.unwrap_err().code, "write_refused", "{w}");
        }
    }
    assert_eq!(
        run_sqlite(
            &c,
            "SELECT 1; DELETE FROM transactions",
            &[],
            &[],
            100,
            5000
        )
        .unwrap_err()
        .message,
        "run one statement at a time"
    );
    let r = run_sqlite(&c, "SELECT id FROM transactions", &[], &[], 2, 5000).unwrap();
    assert!(r.truncated && r.rows.len() == 2);

    // timeout and cancel interrupt a runaway query
    let forever =
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";
    let t = Instant::now();
    let e = run_sqlite(&c, forever, &[], &[], 10, 300).unwrap_err();
    assert_eq!(e.code, "timeout");
    assert!(t.elapsed() < Duration::from_secs(2));
    let flag = Arc::new(AtomicBool::new(false));
    let f2 = flag.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        f2.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let b = bind_placeholders(forever, &[], "sqlite").unwrap();
    let e = sqlite::run(&c, &b, &[], &[], 10, Duration::from_secs(30), flag).unwrap_err();
    assert_eq!(e.code, "cancelled");

    // the file is unchanged, and Branch Desk's own data dir is refused
    let check = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        check
            .query_row("SELECT count(*) FROM transactions", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        3
    );
    std::fs::write(data.join("branchdesk.sqlite"), b"").unwrap();
    assert_eq!(
        sqlite::open(&data.join("branchdesk.sqlite"), &data)
            .err()
            .unwrap()
            .code,
        "internal_db"
    );
    assert_eq!(
        sqlite::open(&dir.join("missing.sqlite"), &data)
            .err()
            .unwrap()
            .code,
        "connect_failed"
    );
    std::fs::write(dir.join("not.sqlite"), b"hello, not a database at all, longer than a header...............................................").unwrap();
    assert_eq!(
        sqlite::open(&dir.join("not.sqlite"), &data)
            .err()
            .unwrap()
            .code,
        "connect_failed"
    );
    let s = sqlite::schema(&c).unwrap();
    assert_eq!(s[0].name, "transactions");
    assert_eq!(
        s[0].columns[1],
        ("amount".to_owned(), "NUMERIC(12,2)".to_owned())
    );
    let _ = std::fs::remove_dir_all(dir);
}
