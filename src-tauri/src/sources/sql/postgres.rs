//! PostgreSQL, read only: restricted role, read-only session and
//! transaction, statement timeout, row cap, Cancel, ROLLBACK.

use std::error::Error;
use std::time::{Duration, Instant};

use futures_util::{StreamExt, pin_mut};
use tokio_postgres::error::SqlState;
use tokio_postgres::types::{FromSql, Type};
use tokio_postgres::{CancelToken, Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{Bound, Cell, Column, DbConfig, Param, QueryResult, SchemaTable, ServerInfo, SqlError};

enum Tls {
    Off,
    On(MakeRustlsConnect),
}

pub struct Session {
    client: Client,
    cancel: CancelToken,
    tls: Tls,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn rustls_connector() -> MakeRustlsConnect {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map(|b| b.with_root_certificates(roots).with_no_client_auth())
        .unwrap_or_else(|_| {
            rustls::ClientConfig::builder()
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth()
        });
    MakeRustlsConnect::new(config)
}

pub fn map_err(e: &tokio_postgres::Error) -> SqlError {
    if let Some(db) = e.as_db_error() {
        let msg = db.message().to_owned();
        let code = db.code();
        if msg.contains("multiple commands") {
            return SqlError::invalid("run one statement at a time");
        }
        return if *code == SqlState::READ_ONLY_SQL_TRANSACTION {
            SqlError::new(
                "write_refused",
                format!("refused: queries run in a read-only transaction ({msg})"),
            )
        } else if *code == SqlState::INSUFFICIENT_PRIVILEGE {
            SqlError::new("permission_denied", format!("the database refused: {msg}"))
        } else if *code == SqlState::QUERY_CANCELED {
            SqlError::new("interrupted", msg)
        } else if *code == SqlState::ADMIN_SHUTDOWN {
            SqlError::new(
                "session_closed",
                format!("the server ended the session: {msg}"),
            )
        } else if *code == SqlState::INVALID_PASSWORD
            || *code == SqlState::INVALID_AUTHORIZATION_SPECIFICATION
        {
            SqlError::new(
                "auth_failed",
                format!("the server refused the login: {msg}"),
            )
        } else if *code == SqlState::INVALID_CATALOG_NAME {
            SqlError::new("connect_failed", msg)
        } else if *code == SqlState::SYNTAX_ERROR {
            SqlError::new("syntax", msg)
        } else {
            SqlError::new("query_failed", format!("{msg} ({})", code.code()))
        };
    }
    if e.is_closed() {
        return SqlError::new(
            "session_closed",
            "the connection to the server closed during the query",
        );
    }
    let text = e.to_string();
    let source = e.source().map(|s| s.to_string()).unwrap_or_default();
    if text.contains("timeout") || source.contains("timed out") {
        return SqlError::new("connect_failed", "the server did not answer in time");
    }
    SqlError::new(
        "connect_failed",
        if source.is_empty() {
            text
        } else {
            format!("{text}: {source}")
        },
    )
}

pub async fn connect(
    cfg: &DbConfig,
    password: Option<&str>,
    timeout: Duration,
) -> Result<Session, SqlError> {
    let DbConfig::Postgres {
        host,
        port,
        database,
        user,
        sslmode,
    } = cfg
    else {
        return Err(SqlError::invalid("not a PostgreSQL profile"));
    };
    cfg.check()?;
    let mut c = Config::new();
    c.host(host)
        .port(*port)
        .dbname(database)
        .user(user)
        .application_name("branchdesk")
        .connect_timeout(timeout)
        // the session default too, not only each query's transaction
        .options("-c default_transaction_read_only=on");
    if let Some(p) = password {
        c.password(p);
    }
    let fail = |_| {
        SqlError::new(
            "connect_failed",
            format!(
                "{host}:{port} did not answer within {} s",
                timeout.as_secs()
            ),
        )
    };
    let (client, task, tls) = if sslmode == "disable" {
        c.ssl_mode(tokio_postgres::config::SslMode::Disable);
        let (client, conn) = tokio::time::timeout(timeout, c.connect(NoTls))
            .await
            .map_err(fail)?
            .map_err(|e| map_err(&e))?;
        (
            client,
            tokio::spawn(async move {
                let _ = conn.await;
            }),
            Tls::Off,
        )
    } else {
        c.ssl_mode(tokio_postgres::config::SslMode::Require);
        let tls = rustls_connector();
        let (client, conn) = tokio::time::timeout(timeout, c.connect(tls.clone()))
            .await
            .map_err(fail)?
            .map_err(|e| map_err(&e))?;
        (
            client,
            tokio::spawn(async move {
                let _ = conn.await;
            }),
            Tls::On(tls),
        )
    };
    let cancel = client.cancel_token();
    let s = Session {
        client,
        cancel,
        tls,
        task,
    };
    // a superuser ignores read-only defaults and privileges: refuse it
    let row = s
        .client
        .query_one(
            "SELECT rolsuper FROM pg_roles WHERE rolname = current_user",
            &[],
        )
        .await
        .map_err(|e| map_err(&e))?;
    if row.get::<_, bool>(0) {
        return Err(SqlError::new(
            "role_not_restricted",
            format!(
                "{user} is a superuser. Use a role that can only read, e.g. `CREATE ROLE branchdesk_reader LOGIN PASSWORD '…'; GRANT pg_read_all_data TO branchdesk_reader;` (or GRANT SELECT on the tables you need)."
            ),
        ));
    }
    Ok(s)
}

impl Session {
    pub async fn info(&self) -> Result<ServerInfo, SqlError> {
        let r = self
            .client
            .query_one(
                "SELECT version(), current_user::text, current_database()::text, \
                 (SELECT count(*) FROM information_schema.table_privileges \
                  WHERE grantee = current_user AND privilege_type IN ('INSERT','UPDATE','DELETE','TRUNCATE'))",
                &[],
            )
            .await
            .map_err(|e| map_err(&e))?;
        let writable: i64 = r.get(3);
        let mut warnings = Vec::new();
        if writable > 0 {
            warnings.push(format!(
                "This role may change {writable} table(s). Branch Desk only runs read-only transactions, but a role that can only read is safer."
            ));
        }
        let version: String = r.get(0);
        Ok(ServerInfo {
            version: version.split(" on ").next().unwrap_or(&version).to_owned(),
            user: Some(r.get(1)),
            database: Some(r.get(2)),
            writable_tables: Some(writable),
            warnings,
        })
    }

    pub async fn schema(&self) -> Result<Vec<SchemaTable>, SqlError> {
        let rows = self
            .client
            .query(
                "SELECT table_schema::text, table_name::text, column_name::text, data_type::text FROM information_schema.columns \
                 WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 2, ordinal_position LIMIT 5000",
                &[],
            )
            .await
            .map_err(|e| map_err(&e))?;
        let mut out: Vec<SchemaTable> = Vec::new();
        for r in rows {
            let (schema, table, col, ty): (String, String, String, String) =
                (r.get(0), r.get(1), r.get(2), r.get(3));
            match out.last_mut() {
                Some(t) if t.name == table && t.schema.as_deref() == Some(schema.as_str()) => {
                    t.columns.push((col, ty))
                }
                _ => {
                    if out.len() >= 500 {
                        break;
                    }
                    out.push(SchemaTable {
                        schema: Some(schema),
                        name: table,
                        columns: vec![(col, ty)],
                    });
                }
            }
        }
        Ok(out)
    }

    async fn cancel_server_side(&self) {
        let _ = match &self.tls {
            Tls::Off => self.cancel.cancel_query(NoTls).await,
            Tls::On(t) => self.cancel.cancel_query(t.clone()).await,
        };
    }

    /// One statement in a read-only transaction, rolled back afterwards.
    pub async fn run(
        &self,
        bound: &Bound,
        params: &[Param],
        values: &[String],
        row_cap: i64,
        timeout: Duration,
        cancel: impl std::future::Future<Output = ()>,
    ) -> Result<QueryResult, SqlError> {
        let started = Instant::now();
        let ms = timeout.as_millis().clamp(1, super::MAX_TIMEOUT_MS as u128);
        self.client
            .batch_execute(&format!(
                "BEGIN READ ONLY; SET LOCAL statement_timeout = {ms}; SET LOCAL lock_timeout = {ms}; \
                 SET LOCAL idle_in_transaction_session_timeout = {}",
                ms * 2 + 5000
            ))
            .await
            .map_err(|e| map_err(&e))?;
        let binds: Vec<String> = bound
            .order
            .iter()
            .map(|i| values.get(*i).cloned().unwrap_or_default())
            .collect();
        let _ = params;
        let work = async {
            let stmt = self
                .client
                .prepare(&bound.sql)
                .await
                .map_err(|e| map_err(&e))?;
            let columns: Vec<Column> = stmt
                .columns()
                .iter()
                .map(|c| Column {
                    name: c.name().to_owned(),
                    db_type: c.type_().name().to_owned(),
                    hidden: false,
                })
                .collect();
            let stream = self
                .client
                .query_raw(&stmt, binds.iter())
                .await
                .map_err(|e| map_err(&e))?;
            pin_mut!(stream);
            let mut rows = Vec::new();
            let mut truncated = false;
            while let Some(r) = stream.next().await {
                let r = r.map_err(|e| map_err(&e))?;
                if rows.len() as i64 >= row_cap {
                    truncated = true;
                    break;
                }
                let mut cells = Vec::with_capacity(columns.len());
                for k in 0..columns.len() {
                    let v: AnyCell = r
                        .try_get(k)
                        .map_err(|e| SqlError::new("query_failed", e.to_string()))?;
                    cells.push(v.0);
                }
                rows.push(cells);
            }
            Ok::<_, SqlError>((columns, rows, truncated))
        };
        let outcome = tokio::select! {
            r = tokio::time::timeout(timeout + Duration::from_millis(1500), work) => match r {
                Ok(r) => r,
                Err(_) => {
                    self.cancel_server_side().await;
                    Err(SqlError::new("timeout", format!("stopped after {} ms (the query timeout)", timeout.as_millis())))
                }
            },
            () = cancel => {
                self.cancel_server_side().await;
                Err(SqlError::new("cancelled", "cancelled by you"))
            }
        };
        // whatever happened, nothing is kept
        let _ = self.client.batch_execute("ROLLBACK").await;
        let (columns, rows, truncated) = outcome.map_err(|e| {
            if e.code == "interrupted" {
                SqlError::new(
                    "timeout",
                    format!(
                        "stopped after {} ms (the query timeout)",
                        timeout.as_millis()
                    ),
                )
            } else {
                e
            }
        })?;
        Ok(QueryResult {
            columns,
            rows,
            truncated,
            row_cap,
            elapsed_ms: started.elapsed().as_millis() as i64,
        })
    }
}

// ---- values -----------------------------------------------------------------------------

/// Any column, decoded from PostgreSQL's binary format into a typed cell.
struct AnyCell(Cell);

impl<'a> FromSql<'a> for AnyCell {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(AnyCell(decode(ty, raw)))
    }
    fn from_sql_null(_: &Type) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(AnyCell(Cell::null()))
    }
    fn accepts(_: &Type) -> bool {
        true
    }
}

fn be<const N: usize>(raw: &[u8], at: usize) -> Option<[u8; N]> {
    raw.get(at..at + N)?.try_into().ok()
}

pub fn decode(ty: &Type, raw: &[u8]) -> Cell {
    let other = || Cell {
        kind: "other",
        value: None,
        full_len: Some(raw.len()),
        db_type: Some(ty.name().to_owned()),
    };
    let text =
        |kind: &'static str, b: &[u8]| Cell::text(kind, String::from_utf8_lossy(b).into_owned());
    match *ty {
        Type::BOOL => Cell::of("bool", Some((raw.first() == Some(&1)).to_string())),
        Type::INT2 => be::<2>(raw, 0)
            .map(|b| Cell::of("int", Some(i16::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::INT4 => be::<4>(raw, 0)
            .map(|b| Cell::of("int", Some(i32::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::INT8 => be::<8>(raw, 0)
            .map(|b| Cell::of("int", Some(i64::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::OID => be::<4>(raw, 0)
            .map(|b| Cell::of("int", Some(u32::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::FLOAT4 => be::<4>(raw, 0)
            .map(|b| Cell::of("float", Some(f32::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::FLOAT8 => be::<8>(raw, 0)
            .map(|b| Cell::of("float", Some(f64::from_be_bytes(b).to_string())))
            .unwrap_or_else(other),
        Type::NUMERIC => numeric_text(raw)
            .map(|v| Cell::of("decimal", Some(v)))
            .unwrap_or_else(other),
        Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME | Type::UNKNOWN | Type::CHAR => {
            text("text", raw)
        }
        Type::JSON => text("json", raw),
        Type::JSONB => text("json", raw.get(1..).unwrap_or(&[])),
        Type::UUID if raw.len() == 16 => {
            let h: String = raw.iter().map(|b| format!("{b:02x}")).collect();
            Cell::of(
                "uuid",
                Some(format!(
                    "{}-{}-{}-{}-{}",
                    &h[0..8],
                    &h[8..12],
                    &h[12..16],
                    &h[16..20],
                    &h[20..32]
                )),
            )
        }
        Type::TIMESTAMP => be::<8>(raw, 0)
            .map(|b| Cell::of("timestamp", Some(timestamp(i64::from_be_bytes(b), false))))
            .unwrap_or_else(other),
        Type::TIMESTAMPTZ => be::<8>(raw, 0)
            .map(|b| Cell::of("timestamp", Some(timestamp(i64::from_be_bytes(b), true))))
            .unwrap_or_else(other),
        Type::DATE => be::<4>(raw, 0)
            .map(|b| Cell::of("date", Some(date(i32::from_be_bytes(b)))))
            .unwrap_or_else(other),
        Type::TIME => be::<8>(raw, 0)
            .map(|b| Cell::of("time", Some(time_of_day(i64::from_be_bytes(b)))))
            .unwrap_or_else(other),
        Type::BYTEA => Cell::bytes(raw),
        _ if ty.name() == "citext" => text("text", raw),
        _ => other(),
    }
}

/// PostgreSQL's binary NUMERIC → exact decimal text.
pub fn numeric_text(raw: &[u8]) -> Option<String> {
    let rd = |at: usize| be::<2>(raw, at).map(u16::from_be_bytes);
    let ndigits = rd(0)? as usize;
    let weight = rd(2)? as i16 as i32;
    let sign = rd(4)?;
    let dscale = rd(6)? as usize;
    match sign {
        0xC000 => return Some("NaN".into()),
        0xD000 => return Some("Infinity".into()),
        0xF000 => return Some("-Infinity".into()),
        _ => {}
    }
    let digits: Vec<i32> = (0..ndigits)
        .map(|k| rd(8 + 2 * k).map(|d| d as i32))
        .collect::<Option<_>>()?;
    let digit = |idx: i32| {
        if idx >= 0 && (idx as usize) < digits.len() {
            digits[idx as usize]
        } else {
            0
        }
    };
    let mut s = String::new();
    if sign == 0x4000 {
        s.push('-');
    }
    if weight < 0 {
        s.push('0');
    } else {
        for g in 0..=weight {
            if g == 0 {
                s.push_str(&digit(g).to_string());
            } else {
                s.push_str(&format!("{:04}", digit(g)));
            }
        }
    }
    if dscale > 0 {
        let mut frac = String::new();
        let mut g = weight + 1;
        while frac.len() < dscale {
            frac.push_str(&format!("{:04}", digit(g)));
            g += 1;
        }
        frac.truncate(dscale);
        s.push('.');
        s.push_str(&frac);
    }
    if s == "-0" || (s.starts_with("-0.") && s[3..].bytes().all(|b| b == b'0')) {
        s.remove(0);
    }
    Some(s)
}

const PG_EPOCH_DAYS: i64 = 10_957; // 2000-01-01 in days since 1970-01-01

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn time_of_day(micros: i64) -> String {
    let s = micros.div_euclid(1_000_000);
    let us = micros.rem_euclid(1_000_000);
    format!("{:02}:{:02}:{:02}.{us:06}", s / 3600, s % 3600 / 60, s % 60)
}

fn timestamp(micros: i64, tz: bool) -> String {
    match micros {
        i64::MAX => return "infinity".into(),
        i64::MIN => return "-infinity".into(),
        _ => {}
    }
    let days = micros.div_euclid(86_400_000_000);
    let rest = micros.rem_euclid(86_400_000_000);
    let (y, m, d) = civil(days + PG_EPOCH_DAYS);
    format!(
        "{y:04}-{m:02}-{d:02} {}{}",
        time_of_day(rest),
        if tz { "Z" } else { "" }
    )
}

fn date(days: i32) -> String {
    match days {
        i32::MAX => "infinity".into(),
        i32::MIN => "-infinity".into(),
        _ => {
            let (y, m, d) = civil(i64::from(days) + PG_EPOCH_DAYS);
            format!("{y:04}-{m:02}-{d:02}")
        }
    }
}

#[cfg(test)]
pub(super) fn timestamp_for_test(micros: i64, tz: bool) -> String {
    timestamp(micros, tz)
}
