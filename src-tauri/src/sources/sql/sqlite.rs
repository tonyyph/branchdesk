//! External SQLite files, read only. Never Branch Desk's own store.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use super::{
    Bound, Cell, Column, Param, ParamType, QueryResult, SchemaTable, ServerInfo, SqlError,
};

/// Refuses Branch Desk's own data directory (its store, WAL, recordings).
pub fn check_not_internal(path: &Path, data_dir: &Path) -> Result<(), SqlError> {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    let (p, d) = (canon(path), canon(data_dir));
    if p.starts_with(&d) {
        return Err(SqlError::new(
            "internal_db",
            "this file belongs to Branch Desk itself; choose one of your own databases",
        ));
    }
    Ok(())
}

pub fn open(path: &Path, data_dir: &Path) -> Result<Connection, SqlError> {
    check_not_internal(path, data_dir)?;
    if !path.is_file() {
        return Err(SqlError::new(
            "connect_failed",
            format!("{} does not exist", path.display()),
        ));
    }
    let uri = format!("file:{}?mode=ro", url_path(path));
    let c = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| {
        SqlError::new(
            "connect_failed",
            format!("could not open {}: {e}", path.display()),
        )
    })?;
    c.pragma_update(None, "query_only", "ON").map_err(map_err)?;
    // reading the header proves it is a database
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(map_err)?;
    Ok(c)
}

fn url_path(p: &Path) -> String {
    p.display()
        .to_string()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23")
}

pub fn map_err(e: rusqlite::Error) -> SqlError {
    use rusqlite::ErrorCode;
    if let rusqlite::Error::SqliteFailure(f, m) = &e {
        let msg = m.clone().unwrap_or_else(|| e.to_string());
        return match f.code {
            ErrorCode::ReadOnly => SqlError::new(
                "write_refused",
                format!("refused: the file is opened read only ({msg})"),
            ),
            ErrorCode::OperationInterrupted => {
                SqlError::new("interrupted", "the query was interrupted")
            }
            ErrorCode::NotADatabase => {
                SqlError::new("connect_failed", "the file is not an SQLite database")
            }
            ErrorCode::CannotOpen => SqlError::new("connect_failed", msg),
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => {
                SqlError::new("busy", format!("the database is busy ({msg})"))
            }
            _ => SqlError::new("query_failed", msg),
        };
    }
    match e {
        rusqlite::Error::MultipleStatement => SqlError::invalid("run one statement at a time"),
        other => SqlError::new("query_failed", other.to_string()),
    }
}

pub fn info(c: &Connection) -> Result<ServerInfo, SqlError> {
    let v: String = c
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .map_err(map_err)?;
    Ok(ServerInfo {
        version: format!("SQLite {v}"),
        user: None,
        database: None,
        writable_tables: Some(0),
        warnings: vec![],
    })
}

pub fn schema(c: &Connection) -> Result<Vec<SchemaTable>, SqlError> {
    let mut st = c
        .prepare("SELECT name FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name LIMIT 500")
        .map_err(map_err)?;
    let names: Vec<String> = st
        .query_map([], |r| r.get(0))
        .map_err(map_err)?
        .filter_map(Result::ok)
        .collect();
    let mut out = Vec::new();
    for n in names {
        let mut st = c
            .prepare("SELECT name, type FROM pragma_table_info(?1)")
            .map_err(map_err)?;
        let cols = st
            .query_map([&n], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(map_err)?
            .filter_map(Result::ok)
            .collect();
        out.push(SchemaTable {
            schema: None,
            name: n,
            columns: cols,
        });
    }
    Ok(out)
}

/// Runs one statement. `cancel` set → interrupted as cancelled; past the
/// deadline → interrupted as a timeout.
pub fn run(
    c: &Connection,
    bound: &Bound,
    params: &[Param],
    values: &[String],
    row_cap: i64,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> Result<QueryResult, SqlError> {
    let started = Instant::now();
    let deadline = started + timeout;
    let timed_out = Arc::new(AtomicBool::new(false));
    {
        let (cancel, timed_out) = (cancel.clone(), timed_out.clone());
        c.progress_handler(
            1000,
            Some(move || {
                if cancel.load(Ordering::Relaxed) {
                    return true;
                }
                if Instant::now() > deadline {
                    timed_out.store(true, Ordering::Relaxed);
                    return true;
                }
                false
            }),
        )
        .map_err(map_err)?;
    }
    let result: Result<QueryResult, SqlError> = (|| {
        let mut st = c.prepare(&bound.sql).map_err(map_err)?;
        for (pos, idx) in bound.order.iter().enumerate() {
            let p = &params[*idx];
            let v = values.get(*idx).map(String::as_str).unwrap_or("");
            let i = pos + 1;
            match p.ty {
                ParamType::Int | ParamType::Bigint => {
                    st.raw_bind_parameter(i, v.trim().parse::<i64>().unwrap_or(0))
                }
                ParamType::Bool => {
                    st.raw_bind_parameter(i, matches!(v.trim(), "true" | "1") as i64)
                }
                _ => st.raw_bind_parameter(i, v),
            }
            .map_err(map_err)?;
        }
        let ncol = st.column_count();
        let columns: Vec<Column> = (0..ncol)
            .map(|k| Column {
                name: st.column_name(k).map(str::to_owned).unwrap_or_default(),
                db_type: st
                    .columns()
                    .get(k)
                    .and_then(|c| c.decl_type())
                    .unwrap_or("")
                    .to_owned(),
                hidden: false,
            })
            .collect();
        let decl: Vec<String> = columns
            .iter()
            .map(|c| c.db_type.to_ascii_uppercase())
            .collect();
        let mut rows_out = Vec::new();
        let mut truncated = false;
        let mut rows = st.raw_query();
        while let Some(row) = rows.next().map_err(map_err)? {
            if rows_out.len() as i64 >= row_cap {
                truncated = true;
                break;
            }
            let mut cells = Vec::with_capacity(ncol);
            for k in 0..ncol {
                let d = decl.get(k).map(String::as_str).unwrap_or("");
                let decimal = d.contains("DECIMAL") || d.contains("NUMERIC");
                let time = d.contains("TIMESTAMP") || d.contains("DATETIME");
                cells.push(match row.get_ref(k).map_err(map_err)? {
                    ValueRef::Null => Cell::null(),
                    ValueRef::Integer(i) if d.starts_with("BOOL") => {
                        Cell::of("bool", Some((i != 0).to_string()))
                    }
                    ValueRef::Integer(i) if decimal => Cell::of("decimal", Some(i.to_string())),
                    ValueRef::Integer(i) => Cell::of("int", Some(i.to_string())),
                    ValueRef::Real(f) if decimal => Cell::of("decimal", Some(f.to_string())),
                    ValueRef::Real(f) => Cell::of("float", Some(f.to_string())),
                    ValueRef::Text(t) => {
                        let s = String::from_utf8_lossy(t).into_owned();
                        if decimal && super::is_decimal(s.trim()) {
                            Cell::of("decimal", Some(s))
                        } else if time {
                            Cell::of("timestamp", Some(s))
                        } else if d == "DATE" {
                            Cell::of("date", Some(s))
                        } else if d.contains("JSON") {
                            Cell::text("json", s)
                        } else {
                            Cell::text("text", s)
                        }
                    }
                    ValueRef::Blob(b) => Cell::bytes(b),
                });
            }
            rows_out.push(cells);
        }
        Ok(QueryResult {
            columns,
            rows: rows_out,
            truncated,
            row_cap,
            elapsed_ms: started.elapsed().as_millis() as i64,
        })
    })();
    let _ = c.progress_handler(0, None::<fn() -> bool>);
    result.map_err(|e| {
        if e.code == "interrupted" {
            if timed_out.load(Ordering::Relaxed) {
                SqlError::new(
                    "timeout",
                    format!(
                        "stopped after {} ms (the query timeout)",
                        timeout.as_millis()
                    ),
                )
            } else {
                SqlError::new("cancelled", "cancelled by you")
            }
        } else {
            e
        }
    })
}
