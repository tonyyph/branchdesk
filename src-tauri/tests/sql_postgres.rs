//! External PostgreSQL against a throw-away cluster (initdb + pg_ctl in a
//! temp dir, its own port, removed afterwards) seeded with
//! `fixtures/foreground-duplicate-tx/v1/db/seed.postgres.sql`.
//! Needs PostgreSQL's server binaries: `BRANCHDESK_PG_BIN` or Homebrew's
//! `/opt/homebrew/bin` / `/usr/local/bin`. Without them the test fails and
//! says so (set BRANCHDESK_SKIP_PG=1 to skip on purpose).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use branchdesk_lib::sources::sql::{
    self, DbConfig, Param, ParamType, QueryResult, SqlError, bind_placeholders, postgres,
};

struct Cluster {
    dir: PathBuf,
    bin: PathBuf,
    port: u16,
}

impl Cluster {
    fn start() -> Option<Self> {
        if std::env::var("BRANCHDESK_SKIP_PG").ok().as_deref() == Some("1") {
            eprintln!("SKIPPED on purpose (BRANCHDESK_SKIP_PG=1)");
            return None;
        }
        let bin = std::env::var_os("BRANCHDESK_PG_BIN")
            .map(PathBuf::from)
            .into_iter()
            .chain(["/opt/homebrew/bin", "/usr/local/bin", "/opt/homebrew/opt/postgresql@16/bin"].map(PathBuf::from))
            .find(|d| d.join("initdb").is_file() && d.join("pg_ctl").is_file())
            .expect("PostgreSQL server binaries not found (set BRANCHDESK_PG_BIN, or BRANCHDESK_SKIP_PG=1 to skip)");
        let dir = std::env::temp_dir().join(format!("branchdesk-pg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let pw = dir.join("pw");
        std::fs::write(&pw, "admin-not-a-real-password\n").unwrap();
        let run = |prog: &str, args: &[&str]| {
            let out = Command::new(bin.join(prog))
                .args(args)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{prog} {args:?}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let data = dir.join("data");
        run(
            "initdb",
            &[
                "-D",
                data.to_str().unwrap(),
                "-U",
                "bd_admin",
                "--pwfile",
                pw.to_str().unwrap(),
                "--auth=scram-sha-256",
                "-E",
                "UTF8",
                "--no-instructions",
            ],
        );
        run(
            "pg_ctl",
            &[
                "-D",
                data.to_str().unwrap(),
                "-l",
                dir.join("log").to_str().unwrap(),
                "-w",
                "-o",
                &format!(
                    "-p {port} -k {} -c listen_addresses=127.0.0.1",
                    dir.display()
                ),
                "start",
            ],
        );
        let c = Cluster { dir, bin, port };
        c.psql("postgres", "CREATE DATABASE ledger;");
        let seed = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/foreground-duplicate-tx/v1/db/seed.postgres.sql");
        c.psql_file("ledger", &seed);
        c.psql(
            "ledger",
            "CREATE ROLE branchdesk_reader LOGIN PASSWORD 'reader-not-a-real-password'; \
             GRANT USAGE ON SCHEMA public TO branchdesk_reader; GRANT SELECT ON ALL TABLES IN SCHEMA public TO branchdesk_reader; \
             CREATE ROLE app_writer LOGIN PASSWORD 'writer-not-a-real-password'; \
             GRANT USAGE ON SCHEMA public TO app_writer; GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO app_writer;",
        );
        Some(c)
    }

    fn psql(&self, db: &str, sql: &str) -> String {
        let out = Command::new(self.bin.join("psql"))
            .args([
                "-h",
                "127.0.0.1",
                "-p",
                &self.port.to_string(),
                "-U",
                "bd_admin",
                "-d",
                db,
                "-v",
                "ON_ERROR_STOP=1",
                "-At",
                "-c",
                sql,
            ])
            .env("PGPASSWORD", "admin-not-a-real-password")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "psql {sql}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn psql_file(&self, db: &str, f: &Path) {
        let out = Command::new(self.bin.join("psql"))
            .args([
                "-h",
                "127.0.0.1",
                "-p",
                &self.port.to_string(),
                "-U",
                "bd_admin",
                "-d",
                db,
                "-v",
                "ON_ERROR_STOP=1",
                "-q",
                "-f",
                f.to_str().unwrap(),
            ])
            .env("PGPASSWORD", "admin-not-a-real-password")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "seed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn cfg(&self, user: &str, db: &str) -> DbConfig {
        DbConfig::Postgres {
            host: "127.0.0.1".into(),
            port: self.port,
            database: db.into(),
            user: user.into(),
            sslmode: "disable".into(),
        }
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = Command::new(self.bin.join("pg_ctl"))
            .args([
                "-D",
                self.dir.join("data").to_str().unwrap(),
                "-m",
                "immediate",
                "-w",
                "stop",
            ])
            .output();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const READER_PW: &str = "reader-not-a-real-password";
const T: Duration = Duration::from_secs(10);

#[allow(clippy::too_many_arguments)]
async fn run(
    c: &Cluster,
    user: &str,
    pw: &str,
    sql_text: &str,
    params: &[Param],
    values: &[&str],
    cap: i64,
    timeout: Duration,
) -> Result<QueryResult, SqlError> {
    let s = postgres::connect(&c.cfg(user, "ledger"), Some(pw), T).await?;
    let b = bind_placeholders(sql_text, params, "postgres")?;
    let v: Vec<String> = values.iter().map(|x| (*x).to_owned()).collect();
    s.run(&b, params, &v, cap, timeout, std::future::pending())
        .await
        .map(|r| sql::sanitize(r, &[]))
}

fn col<'a>(r: &'a QueryResult, row: usize, name: &str) -> &'a sql::Cell {
    let k = r
        .columns
        .iter()
        .position(|c| c.name == name)
        .unwrap_or_else(|| panic!("no column {name}"));
    &r.rows[row][k]
}

#[test]
fn postgres_read_only_profile_against_a_throwaway_cluster() {
    let Some(c) = Cluster::start() else { return };
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        // connection checks
        let s = postgres::connect(&c.cfg("branchdesk_reader", "ledger"), Some(READER_PW), T).await.unwrap();
        let info = s.info().await.unwrap();
        println!("server: {} as {:?}", info.version, info.user);
        assert!(info.version.starts_with("PostgreSQL 1"), "{}", info.version);
        assert_eq!((info.writable_tables, info.warnings.len()), (Some(0), 0));
        let schema = s.schema().await.unwrap();
        let names: Vec<&str> = schema.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["payment_requests", "transactions"]);
        assert!(schema[1].columns.contains(&("amount".into(), "numeric".into())));
        drop(s);
        let e = postgres::connect(&c.cfg("bd_admin", "ledger"), Some("admin-not-a-real-password"), T).await.err().unwrap();
        assert_eq!(e.code, "role_not_restricted");
        assert!(e.message.contains("pg_read_all_data"));
        assert_eq!(postgres::connect(&c.cfg("branchdesk_reader", "ledger"), Some("wrong"), T).await.err().unwrap().code, "auth_failed");
        assert_eq!(postgres::connect(&c.cfg("branchdesk_reader", "nope"), Some(READER_PW), T).await.err().unwrap().code, "connect_failed");
        let mut closed = c.cfg("branchdesk_reader", "ledger");
        if let DbConfig::Postgres { port, .. } = &mut closed {
            *port = 1;
        }
        let t = Instant::now();
        let e = postgres::connect(&closed, Some(READER_PW), Duration::from_secs(3)).await.err().unwrap();
        assert_eq!(e.code, "connect_failed");
        assert!(t.elapsed() < Duration::from_secs(4));
        let w = postgres::connect(&c.cfg("app_writer", "ledger"), Some("writer-not-a-real-password"), T).await.unwrap();
        let wi = w.info().await.unwrap();
        assert!(wi.writable_tables.unwrap() > 0 && wi.warnings[0].contains("may change"), "{wi:?}");

        // the gate: one DB record, although the UI listed two rows
        let rq = [Param { name: "request_id".into(), ty: ParamType::Text }];
        let gate_sql = "SELECT t.id, t.client_ref, t.status, t.amount, t.currency, t.merchant, t.note, t.created_at \
                        FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id";
        let r = run(&c, "branchdesk_reader", READER_PW, gate_sql, &rq, &["req_6c2d1a88"], 100, T).await.unwrap();
        assert_eq!(r.rows.len(), 1, "one transaction for the payment request");
        assert_eq!(col(&r, 0, "id").value.as_deref(), Some("tx_1001"));
        assert_eq!((col(&r, 0, "amount").kind, col(&r, 0, "amount").value.as_deref()), ("decimal", Some("125000.00")));
        assert_eq!((col(&r, 0, "note").kind, col(&r, 0, "note").value.as_deref()), ("text", Some("")), "empty, not NULL");
        assert_eq!((col(&r, 0, "created_at").kind, col(&r, 0, "created_at").value.as_deref()), ("timestamp", Some("2026-12-08 02:00:00.125000Z")));
        assert_eq!(col(&r, 0, "currency").value.as_deref(), Some("VND"));
        let none = run(&c, "branchdesk_reader", READER_PW, gate_sql, &rq, &["req_3e8c0d71"], 100, T).await.unwrap();
        assert_eq!(none.rows.len(), 0, "a GET created no transaction");
        let inject = run(&c, "branchdesk_reader", READER_PW, gate_sql, &rq, &["x' OR '1'='1"], 100, T).await.unwrap();
        assert_eq!(inject.rows.len(), 0, "values are bound, never pasted");

        let cr = [Param { name: "client_ref".into(), ty: ParamType::Text }];
        let all = run(&c, "branchdesk_reader", READER_PW, "SELECT * FROM transactions WHERE client_ref = :client_ref ORDER BY created_at", &cr, &["cr_55"], 100, T)
            .await
            .unwrap();
        assert_eq!(all.rows.len(), 1);
        assert_eq!(col(&all, 0, "card_token").kind, "redacted");
        assert!(all.columns.iter().find(|x| x.name == "card_token").unwrap().hidden);
        let meta = col(&all, 0, "meta").value.clone().unwrap();
        assert!(meta.contains("\"api_key\":\"[REDACTED]\"") && meta.contains("fakepay"), "{meta}");
        let receipt = col(&all, 0, "receipt");
        assert_eq!((receipt.value.as_ref().unwrap().chars().count(), receipt.full_len), (sql::PREVIEW_CHARS, Some(6614)));
        assert_eq!((col(&all, 0, "public_id").kind, col(&all, 0, "public_id").value.as_deref()), ("uuid", Some("b7d4f0e1-6a2c-4e8b-8f13-55c0a1d01001")));
        assert_eq!(col(&all, 0, "amount_minor").value.as_deref(), Some("125000"));
        let older = run(&c, "branchdesk_reader", READER_PW, "SELECT note FROM transactions WHERE id = 'tx_0999'", &[], &[], 10, T).await.unwrap();
        assert_eq!(older.rows[0][0].kind, "null");

        // exact decimals and other types
        let v = run(
            &c,
            "branchdesk_reader",
            READER_PW,
            "SELECT 12345678901234567890.123456::numeric AS big, -0.0012::numeric AS small, 'NaN'::numeric AS nan, 0.5::float8 AS f, \
             true AS b, '2026-12-08'::date AS d, 'infinity'::timestamptz AS inf, '\\x0102'::bytea AS raw, '10.0.0.1'::inet AS ip, NULL::text AS n, ''::text AS e",
            &[],
            &[],
            10,
            T,
        )
        .await
        .unwrap();
        let cells: Vec<(&str, Option<&str>)> = v.rows[0].iter().map(|x| (x.kind, x.value.as_deref())).collect();
        assert_eq!(
            cells,
            [
                ("decimal", Some("12345678901234567890.123456")),
                ("decimal", Some("-0.0012")),
                ("decimal", Some("NaN")),
                ("float", Some("0.5")),
                ("bool", Some("true")),
                ("date", Some("2026-12-08")),
                ("timestamp", Some("infinity")),
                ("bytes", Some("0102")),
                ("other", None),
                ("null", None),
                ("text", Some("")),
            ]
        );
        assert_eq!(v.rows[0][8].db_type.as_deref(), Some("inet"));
        let typed = [Param { name: "min".into(), ty: ParamType::Numeric }, Param { name: "day".into(), ty: ParamType::Date }];
        let r = run(&c, "branchdesk_reader", READER_PW, "SELECT id FROM transactions WHERE amount >= :min AND created_at::date = :day", &typed, &["100000.5", "2026-12-08"], 10, T)
            .await
            .unwrap();
        assert_eq!(r.rows.len(), 1);

        // writes refused by the database, whatever the role
        for (user, pw) in [("branchdesk_reader", READER_PW), ("app_writer", "writer-not-a-real-password")] {
            for w in ["DELETE FROM transactions", "INSERT INTO payment_requests VALUES ('x','x','x',NULL,NULL,now())", "CREATE TABLE t2 (a int)"] {
                let e = run(&c, user, pw, w, &[], &[], 10, T).await.unwrap_err();
                assert!(matches!(e.code, "write_refused" | "permission_denied"), "{user} {w}: {e:?}");
            }
            let e = run(&c, user, pw, "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE", &[], &[], 10, T).await;
            let _ = e; // even if accepted, the next run opens a new read-only session
            let e = run(&c, user, pw, "UPDATE transactions SET status = 'x'", &[], &[], 10, T).await.unwrap_err();
            assert!(matches!(e.code, "write_refused" | "permission_denied"), "{e:?}");
        }
        let e = run(&c, "branchdesk_reader", READER_PW, "SELECT 1; DELETE FROM transactions", &[], &[], 10, T).await.unwrap_err();
        assert_eq!(e.message, "run one statement at a time");

        // row cap
        let r = run(&c, "branchdesk_reader", READER_PW, "SELECT generate_series(1, 100) AS n", &[], &[], 10, T).await.unwrap();
        assert!(r.truncated && r.rows.len() == 10);

        // timeout: statement_timeout ends it on the server
        let t = Instant::now();
        let e = run(&c, "branchdesk_reader", READER_PW, "SELECT pg_sleep(5)", &[], &[], 10, Duration::from_millis(300)).await.unwrap_err();
        assert_eq!(e.code, "timeout", "{e:?}");
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());

        // cancel: the server stops the query too
        let s = postgres::connect(&c.cfg("branchdesk_reader", "ledger"), Some(READER_PW), T).await.unwrap();
        let b = bind_placeholders("SELECT pg_sleep(10)", &[], "postgres").unwrap();
        let t = Instant::now();
        let e = s.run(&b, &[], &[], 10, Duration::from_secs(30), tokio::time::sleep(Duration::from_millis(300))).await.unwrap_err();
        assert_eq!(e.code, "cancelled");
        assert!(t.elapsed() < Duration::from_secs(2));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(c.psql("ledger", "SELECT count(*) FROM pg_stat_activity WHERE query LIKE 'SELECT pg_sleep(10)%' AND state = 'active'"), "0");
        drop(s);

        // the session is closed in the middle of a query
        let s = postgres::connect(&c.cfg("branchdesk_reader", "ledger"), Some(READER_PW), T).await.unwrap();
        let killer = async {
            tokio::time::sleep(Duration::from_millis(400)).await;
            c.psql("postgres", "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name = 'branchdesk' AND query LIKE '%pg_sleep(8)%'")
        };
        let b = bind_placeholders("SELECT pg_sleep(8)", &[], "postgres").unwrap();
        let (r, killed) = tokio::join!(s.run(&b, &[], &[], 10, Duration::from_secs(30), std::future::pending()), killer);
        assert_eq!(killed, "t");
        let e = r.unwrap_err();
        assert_eq!(e.code, "session_closed", "{e:?}");
        println!("session closed mid-query: {}", e.message);
    });
    // nothing changed
    assert_eq!(c.psql("ledger", "SELECT count(*) FROM transactions"), "2");
    assert_eq!(
        c.psql("ledger", "SELECT count(*) FROM payment_requests"),
        "4"
    );
    assert_eq!(
        c.psql(
            "ledger",
            "SELECT string_agg(status, ',' ORDER BY id) FROM transactions"
        ),
        "posted,posted"
    );
}
