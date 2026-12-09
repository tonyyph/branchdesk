//! Playbooks, retests and Markdown export records (v7).

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::Value;

use super::{Store, StoreError};
use crate::domain::playbook::{Evaluation, PlaybookBody, Verdict, validate};
use crate::domain::sanitize::redact;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playbook {
    pub id: String,
    pub workspace_id: String,
    pub investigation_id: Option<String>,
    pub name: String,
    pub body: PlaybookBody,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retest {
    pub id: String,
    pub playbook_id: String,
    pub playbook_revision: i64,
    pub investigation_id: String,
    pub run_id: String,
    pub run_label: String,
    pub verdict: Verdict,
    pub result: Evaluation,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportRecord {
    pub id: String,
    pub investigation_id: String,
    pub file_name: String,
    pub markdown: String,
    pub options: Value,
    pub sha256: String,
    pub created_at: i64,
}

fn invalid(m: impl Into<String>) -> StoreError {
    StoreError::Invalid(m.into())
}

fn json_err(e: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
}

fn playbook_row(r: &Row<'_>) -> rusqlite::Result<Playbook> {
    let body: String = r.get(4)?;
    Ok(Playbook {
        id: r.get(0)?,
        workspace_id: r.get(1)?,
        investigation_id: r.get(2)?,
        name: r.get(3)?,
        body: serde_json::from_str(&body).map_err(json_err)?,
        revision: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

fn retest_row(r: &Row<'_>) -> rusqlite::Result<Retest> {
    let verdict: String = r.get(6)?;
    let result: String = r.get(7)?;
    Ok(Retest {
        id: r.get(0)?,
        playbook_id: r.get(1)?,
        playbook_revision: r.get(2)?,
        investigation_id: r.get(3)?,
        run_id: r.get(4)?,
        run_label: r.get(5)?,
        verdict: serde_json::from_value(Value::String(verdict)).map_err(json_err)?,
        result: serde_json::from_str(&result).map_err(json_err)?,
        created_at: r.get(8)?,
    })
}

fn export_row(r: &Row<'_>) -> rusqlite::Result<ExportRecord> {
    let options: String = r.get(4)?;
    Ok(ExportRecord {
        id: r.get(0)?,
        investigation_id: r.get(1)?,
        file_name: r.get(2)?,
        markdown: r.get(3)?,
        options: serde_json::from_str(&options).map_err(json_err)?,
        sha256: r.get(5)?,
        created_at: r.get(6)?,
    })
}

/// Expected values come from pins (already redacted); redact again anyway.
fn clean_body(body: &PlaybookBody) -> Result<String, StoreError> {
    validate(body).map_err(invalid)?;
    let mut v = serde_json::to_value(body).map_err(|e| invalid(e.to_string()))?;
    redact(&mut v);
    let text = v.to_string();
    if text.len() > 1_000_000 {
        return Err(invalid("the playbook is larger than 1 MB"));
    }
    Ok(text)
}

const PB_COLS: &str =
    "id, workspace_id, investigation_id, name, body, revision, created_at, updated_at";
const RT_COLS: &str = "id, playbook_id, playbook_revision, investigation_id, run_id, run_label, verdict, result, created_at";
const EX_COLS: &str = "id, investigation_id, file_name, markdown, options, sha256, created_at";

impl Store {
    /// Creates (`id` None) or updates a playbook. Updating bumps the revision;
    /// retests keep the revision they were evaluated with.
    pub fn save_playbook(
        &mut self,
        workspace_id: &str,
        id: Option<&str>,
        investigation_id: Option<&str>,
        name: &str,
        body: &PlaybookBody,
    ) -> Result<Playbook, StoreError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(invalid("give the playbook a name (at most 200 characters)"));
        }
        let text = clean_body(body)?;
        let now = self.now();
        match id {
            None => {
                let id = self.new_id("pb");
                self.conn.execute(
                    "INSERT INTO playbook (id, workspace_id, investigation_id, name, body, revision, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
                    params![id, workspace_id, investigation_id, name, text, now],
                )?;
                self.playbook(&id)
            }
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE playbook SET name = ?3, body = ?4, revision = revision + 1, updated_at = ?5
                     WHERE id = ?1 AND workspace_id = ?2",
                    params![id, workspace_id, name, text, now],
                )?;
                if n == 0 {
                    return Err(StoreError::NotFound { what: "playbook" });
                }
                self.playbook(id)
            }
        }
    }

    pub fn playbook(&self, id: &str) -> Result<Playbook, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {PB_COLS} FROM playbook WHERE id = ?1"),
                [id],
                playbook_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "playbook" })
    }

    pub fn playbooks(&self, workspace_id: &str) -> Result<Vec<Playbook>, StoreError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {PB_COLS} FROM playbook WHERE workspace_id = ?1 ORDER BY updated_at DESC, id"
        ))?;
        let rows = st.query_map([workspace_id], playbook_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_playbook(&mut self, id: &str) -> Result<(), StoreError> {
        if self
            .conn
            .execute("DELETE FROM playbook WHERE id = ?1", [id])?
            == 0
        {
            return Err(StoreError::NotFound { what: "playbook" });
        }
        Ok(())
    }

    pub fn add_retest(
        &mut self,
        playbook: &Playbook,
        investigation_id: &str,
        run_id: &str,
        run_label: &str,
        result: &Evaluation,
    ) -> Result<Retest, StoreError> {
        let mut v = serde_json::to_value(result).map_err(|e| invalid(e.to_string()))?;
        redact(&mut v);
        let (id, now) = (self.new_id("rt"), self.now());
        self.conn.execute(
            "INSERT INTO retest (id, playbook_id, playbook_revision, investigation_id, run_id, run_label, verdict, result, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, playbook.id, playbook.revision, investigation_id, run_id, run_label, result.verdict.as_str(), v.to_string(), now],
        )?;
        self.retest(&id)
    }

    pub fn retest(&self, id: &str) -> Result<Retest, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {RT_COLS} FROM retest WHERE id = ?1"),
                [id],
                retest_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "retest" })
    }

    pub fn retests(&self, investigation_id: &str) -> Result<Vec<Retest>, StoreError> {
        let mut st = self.conn.prepare(&format!("SELECT {RT_COLS} FROM retest WHERE investigation_id = ?1 ORDER BY created_at DESC, id DESC"))?;
        let rows = st.query_map([investigation_id], retest_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Keeps the exact text written to the file.
    pub fn add_export(
        &mut self,
        investigation_id: &str,
        file_name: &str,
        markdown: &str,
        options: &Value,
        sha256: &str,
    ) -> Result<ExportRecord, StoreError> {
        if markdown.len() > 4_000_000 {
            return Err(invalid("the export is larger than 4 MB"));
        }
        let (id, now) = (self.new_id("exp"), self.now());
        self.conn.execute(
            "INSERT INTO export_record (id, investigation_id, file_name, markdown, options, sha256, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, investigation_id, file_name, markdown, options.to_string(), sha256, now],
        )?;
        self.export_record(&id)
    }

    pub fn export_record(&self, id: &str) -> Result<ExportRecord, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {EX_COLS} FROM export_record WHERE id = ?1"),
                [id],
                export_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound { what: "export" })
    }

    pub fn exports(&self, investigation_id: &str) -> Result<Vec<ExportRecord>, StoreError> {
        let mut st = self.conn.prepare(&format!("SELECT {EX_COLS} FROM export_record WHERE investigation_id = ?1 ORDER BY created_at DESC, id DESC"))?;
        let rows = st.query_map([investigation_id], export_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
