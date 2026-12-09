//! Connection profiles of the user's databases and saved queries (v6).
//! Passwords are in the Keychain, never here.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{Store, StoreError};
use crate::sources::sql::{self, DbConfig, MAX_ROW_CAP, MAX_TIMEOUT_MS, Param};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DbProfile {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    /// `local` | `staging`
    pub env: String,
    pub config: DbConfig,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryDraft {
    pub name: String,
    pub sql: String,
    pub params: Vec<Param>,
    pub row_cap: i64,
    pub timeout_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SavedQuery {
    pub id: String,
    pub workspace_id: String,
    #[serde(flatten)]
    pub draft: QueryDraft,
    pub created_at: i64,
    pub updated_at: i64,
}

fn invalid(m: impl Into<String>) -> StoreError {
    StoreError::Invalid(m.into())
}

pub fn check_query(d: &QueryDraft) -> Result<(), StoreError> {
    if d.name.trim().is_empty() || d.name.len() > 200 {
        return Err(invalid("give the query a name (at most 200 characters)"));
    }
    if d.sql.trim().is_empty() || d.sql.len() > 100_000 {
        return Err(invalid(
            "the query is empty or longer than 100000 characters",
        ));
    }
    if d.params.len() > 20 {
        return Err(invalid("at most 20 parameters"));
    }
    for (k, p) in d.params.iter().enumerate() {
        sql::check_param_name(&p.name).map_err(|e| invalid(e.message))?;
        if d.params[..k].iter().any(|q| q.name == p.name) {
            return Err(invalid(format!(":{} is declared twice", p.name)));
        }
    }
    sql::bind_placeholders(&d.sql, &d.params, "postgres").map_err(|e| invalid(e.message))?;
    if !(1..=MAX_ROW_CAP).contains(&d.row_cap) {
        return Err(invalid(format!(
            "row limit must be between 1 and {MAX_ROW_CAP}"
        )));
    }
    if !(100..=MAX_TIMEOUT_MS).contains(&d.timeout_ms) {
        return Err(invalid("timeout must be between 100 ms and 300 s"));
    }
    Ok(())
}

fn profile_row(r: &Row<'_>) -> rusqlite::Result<DbProfile> {
    let cfg: String = r.get(4)?;
    Ok(DbProfile {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        name: r.get(2)?,
        env: r.get(3)?,
        config: serde_json::from_str(&cfg).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
        })?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

fn query_row(r: &Row<'_>) -> rusqlite::Result<SavedQuery> {
    let params: String = r.get(4)?;
    Ok(SavedQuery {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        draft: QueryDraft {
            name: r.get(2)?,
            sql: r.get(3)?,
            params: serde_json::from_str(&params).unwrap_or_default(),
            row_cap: r.get(5)?,
            timeout_ms: r.get(6)?,
        },
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

const PROFILE_COLS: &str = "id, workspace_id, name, env, config, created_at, updated_at";
const QUERY_COLS: &str =
    "id, workspace_id, name, sql, params, row_cap, timeout_ms, created_at, updated_at";

impl Store {
    pub fn save_db_profile(
        &mut self,
        workspace_id: &str,
        id: Option<&str>,
        name: &str,
        env: &str,
        config: &DbConfig,
    ) -> Result<DbProfile, StoreError> {
        if name.trim().is_empty() || name.len() > 200 {
            return Err(invalid(
                "give the connection a name (at most 200 characters)",
            ));
        }
        if !["local", "staging"].contains(&env) {
            return Err(invalid("environment must be local or staging"));
        }
        config.check().map_err(|e| invalid(e.message))?;
        let cfg = serde_json::to_string(config).unwrap_or_default();
        let kind = config.kind();
        let now = self.now();
        let id = match id {
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE db_profile SET name = ?2, env = ?3, kind = ?4, config = ?5, updated_at = ?6 WHERE id = ?1 AND workspace_id = ?7",
                    params![id, name.trim(), env, kind, cfg, now, workspace_id],
                )?;
                if n == 0 {
                    return Err(StoreError::NotFound { what: "connection" });
                }
                id.to_owned()
            }
            None => {
                let id = self.new_id("db");
                self.conn.execute(
                    "INSERT INTO db_profile (id, workspace_id, name, kind, env, config, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    params![id, workspace_id, name.trim(), kind, env, cfg, now],
                )?;
                id
            }
        };
        self.db_profile(&id)
    }

    pub fn db_profile(&self, id: &str) -> Result<DbProfile, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {PROFILE_COLS} FROM db_profile WHERE id = ?1"),
                params![id],
                profile_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "connection" })
    }

    pub fn db_profiles(&self, workspace_id: &str) -> Result<Vec<DbProfile>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {PROFILE_COLS} FROM db_profile WHERE workspace_id = ?1 ORDER BY created_at, id"
        ))?;
        let rows = st.query_map(params![workspace_id], profile_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_db_profile(&mut self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM db_profile WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn save_db_query(
        &mut self,
        workspace_id: &str,
        id: Option<&str>,
        d: &QueryDraft,
    ) -> Result<SavedQuery, StoreError> {
        check_query(d)?;
        let p = serde_json::to_string(&d.params).unwrap_or_default();
        let now = self.now();
        let id = match id {
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE db_query SET name = ?2, sql = ?3, params = ?4, row_cap = ?5, timeout_ms = ?6, updated_at = ?7 WHERE id = ?1 AND workspace_id = ?8",
                    params![id, d.name.trim(), d.sql, p, d.row_cap, d.timeout_ms, now, workspace_id],
                )?;
                if n == 0 {
                    return Err(StoreError::NotFound { what: "query" });
                }
                id.to_owned()
            }
            None => {
                let id = self.new_id("q");
                self.conn.execute(
                    "INSERT INTO db_query (id, workspace_id, name, sql, params, row_cap, timeout_ms, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                    params![id, workspace_id, d.name.trim(), d.sql, p, d.row_cap, d.timeout_ms, now],
                )?;
                id
            }
        };
        self.db_query(&id)
    }

    pub fn db_query(&self, id: &str) -> Result<SavedQuery, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {QUERY_COLS} FROM db_query WHERE id = ?1"),
                params![id],
                query_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "query" })
    }

    pub fn db_queries(&self, workspace_id: &str) -> Result<Vec<SavedQuery>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {QUERY_COLS} FROM db_query WHERE workspace_id = ?1 ORDER BY created_at, id"
        ))?;
        let rows = st.query_map(params![workspace_id], query_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_db_query(&mut self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM db_query WHERE id = ?1", params![id])?;
        Ok(())
    }
}
