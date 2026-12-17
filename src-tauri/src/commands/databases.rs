//! The user's databases over IPC. Passwords go to the Keychain and never
//! come back; SQLite files come from the native picker; a query runs only
//! on an explicit `db_run`; results stay in Rust so a pin copies what the
//! database returned, not what the WebView sends back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::capture::CaptureHost;
use super::dto::{CommandError, DTO_VERSION};
use super::workspace::{PinDto, StoreState};
use crate::sources::sql::{
    self, DbConfig, QueryResult, SchemaTable, ServerInfo, SqlError, postgres, sqlite,
};
use crate::storage::databases::{DbProfile, QueryDraft, SavedQuery};
use crate::storage::secrets::{Keychain, SecretStore};
use crate::storage::{NewEvidence, Store};

impl From<SqlError> for CommandError {
    fn from(e: SqlError) -> Self {
        CommandError {
            code: e.code,
            message: e.message,
        }
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const KEEP_RESULTS: usize = 10;

fn password_account(workspace_id: &str, profile_id: &str) -> String {
    format!("{workspace_id}/db/{profile_id}")
}

/// Kept server-side so pins copy what the database returned.
#[derive(Clone)]
pub struct RunRecord {
    pub token: String,
    pub profile: DbProfile,
    pub query: SavedQuery,
    pub values: Vec<String>,
    pub executed_at: i64,
    pub result: QueryResult,
}

pub struct DbHost {
    pub secrets: Box<dyn SecretStore>,
    pub data_dir: PathBuf,
    inflight: Mutex<HashMap<String, Cancel>>,
    results: Mutex<Vec<RunRecord>>,
}

enum Cancel {
    Pg(oneshot::Sender<()>),
    Lite(Arc<AtomicBool>),
}

impl DbHost {
    pub fn new(secrets: Box<dyn SecretStore>, data_dir: &Path) -> Self {
        Self {
            secrets,
            data_dir: data_dir.to_owned(),
            inflight: Mutex::new(HashMap::new()),
            results: Mutex::new(Vec::new()),
        }
    }

    pub fn keychain(data_dir: &Path) -> Self {
        Self::new(Box::new(Keychain::from_env()), data_dir)
    }

    pub fn cancel(&self, token: &str) -> bool {
        match self
            .inflight
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(token)
        {
            Some(Cancel::Pg(tx)) => tx.send(()).is_ok(),
            Some(Cancel::Lite(flag)) => {
                flag.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    fn password(&self, p: &DbProfile) -> Result<Option<String>, CommandError> {
        self.secrets
            .get(&password_account(&p.workspace_id, &p.id))
            .map_err(|e| CommandError {
                code: "keychain",
                message: e.to_string(),
            })
    }

    fn keep(&self, r: RunRecord) {
        let mut v = self.results.lock().unwrap_or_else(|p| p.into_inner());
        v.retain(|x| x.token != r.token);
        v.push(r);
        let n = v.len();
        if n > KEEP_RESULTS {
            v.drain(..n - KEEP_RESULTS);
        }
    }

    pub fn result(&self, token: &str) -> Option<RunRecord> {
        self.results
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|r| r.token == token)
            .cloned()
    }
}

// ---- profiles --------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct ProfileDto {
    #[serde(flatten)]
    pub profile: DbProfile,
    /// Whether the Keychain holds a password (never the password).
    pub has_password: bool,
}

pub fn profile_dto(host: &DbHost, p: DbProfile) -> Result<ProfileDto, CommandError> {
    let has_password = host.password(&p)?.is_some();
    Ok(ProfileDto {
        profile: p,
        has_password,
    })
}

/// Saves a PostgreSQL profile (SQLite profiles are made with the picker; only
/// their name and environment can change). `password`: None keeps the
/// Keychain value, Some("") removes it.
pub fn save_profile(
    store: &mut Store,
    host: &DbHost,
    workspace_id: &str,
    input: &ProfileInput,
) -> Result<ProfileDto, CommandError> {
    let (id, name, env, config, password) = (
        input.id.as_deref(),
        input.name.as_str(),
        input.env.as_str(),
        &input.config,
        input.password.as_deref(),
    );
    let config = match (config, id) {
        (DbConfig::Sqlite { .. }, None) => {
            return Err(CommandError {
                code: "invalid",
                message: "add an SQLite file with the file picker".into(),
            });
        }
        (DbConfig::Sqlite { .. }, Some(id)) => store.db_profile(id)?.config, // the path stays the picked one
        (pg, _) => pg.clone(),
    };
    let p = store.save_db_profile(workspace_id, id, name, env, &config)?;
    if let Some(pw) = password {
        let acct = password_account(workspace_id, &p.id);
        let r = if pw.is_empty() {
            host.secrets.delete(&acct)
        } else {
            host.secrets.set(&acct, pw)
        };
        r.map_err(|e| CommandError {
            code: "keychain",
            message: e.to_string(),
        })?;
    }
    profile_dto(host, p)
}

pub fn add_sqlite_profile(
    store: &mut Store,
    host: &DbHost,
    workspace_id: &str,
    path: &Path,
    env: &str,
) -> Result<ProfileDto, CommandError> {
    sqlite::check_not_internal(path, &host.data_dir)?;
    // must open read only now (proves it is an SQLite database)
    drop(sqlite::open(path, &host.data_dir)?);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "SQLite".into());
    let p = store.save_db_profile(
        workspace_id,
        None,
        &name,
        env,
        &DbConfig::Sqlite {
            path: path.display().to_string(),
        },
    )?;
    profile_dto(host, p)
}

pub fn delete_profile(store: &mut Store, host: &DbHost, id: &str) -> Result<(), CommandError> {
    let p = store.db_profile(id)?;
    host.secrets
        .delete(&password_account(&p.workspace_id, &p.id))
        .map_err(|e| CommandError {
            code: "keychain",
            message: e.to_string(),
        })?;
    Ok(store.delete_db_profile(id)?)
}

// ---- connecting -----------------------------------------------------------------------------

pub async fn test(
    host: &DbHost,
    p: &DbProfile,
) -> Result<(ServerInfo, Vec<SchemaTable>), CommandError> {
    match &p.config {
        cfg @ DbConfig::Postgres { .. } => {
            let pw = host.password(p)?;
            let s = postgres::connect(cfg, pw.as_deref(), CONNECT_TIMEOUT).await?;
            Ok((s.info().await?, s.schema().await?))
        }
        DbConfig::Sqlite { path } => {
            let (path, data) = (PathBuf::from(path), host.data_dir.clone());
            tokio::task::spawn_blocking(move || {
                let c = sqlite::open(&path, &data)?;
                Ok::<_, SqlError>((sqlite::info(&c)?, sqlite::schema(&c)?))
            })
            .await
            .map_err(|e| CommandError {
                code: "internal",
                message: e.to_string(),
            })?
            .map_err(Into::into)
        }
    }
}

/// Runs a saved query on a profile with the given values (one per declared
/// parameter). Only ever called from an explicit user action.
pub async fn run(
    host: &DbHost,
    token: &str,
    profile: DbProfile,
    query: SavedQuery,
    values: Vec<String>,
    extra_redact: &[String],
) -> Result<RunRecord, CommandError> {
    let params = &query.draft.params;
    if values.len() != params.len() {
        return Err(CommandError {
            code: "invalid",
            message: format!(
                "{} value(s) for {} parameter(s)",
                values.len(),
                params.len()
            ),
        });
    }
    for (p, v) in params.iter().zip(&values) {
        sql::check_value(p, v)?;
    }
    let bound = sql::bind_placeholders(&query.draft.sql, params, profile.config.kind())?;
    let timeout = Duration::from_millis(query.draft.timeout_ms as u64);
    let cap = query.draft.row_cap;
    let executed_at = crate::capture::now_ms();
    let result = match &profile.config {
        cfg @ DbConfig::Postgres { .. } => {
            let pw = host.password(&profile)?;
            let (tx, rx) = oneshot::channel::<()>();
            host.inflight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(token.to_owned(), Cancel::Pg(tx));
            let r = async {
                let s = postgres::connect(cfg, pw.as_deref(), CONNECT_TIMEOUT).await?;
                s.run(&bound, params, &values, cap, timeout, async {
                    if rx.await.is_err() {
                        std::future::pending::<()>().await;
                    }
                })
                .await
            }
            .await;
            host.inflight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(token);
            r?
        }
        DbConfig::Sqlite { path } => {
            let flag = Arc::new(AtomicBool::new(false));
            host.inflight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(token.to_owned(), Cancel::Lite(flag.clone()));
            let (path, data, params2, values2) = (
                PathBuf::from(path),
                host.data_dir.clone(),
                params.clone(),
                values.clone(),
            );
            let r = tokio::task::spawn_blocking(move || {
                let c = sqlite::open(&path, &data)?;
                sqlite::run(&c, &bound, &params2, &values2, cap, timeout, flag)
            })
            .await
            .map_err(|e| SqlError::new("internal", e.to_string()));
            host.inflight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(token);
            r??
        }
    };
    let rec = RunRecord {
        token: token.to_owned(),
        profile,
        query,
        values,
        executed_at,
        result: sql::sanitize(result, extra_redact),
    };
    host.keep(rec.clone());
    Ok(rec)
}

// ---- pins ---------------------------------------------------------------------------------

fn profile_summary(p: &DbProfile) -> Value {
    match &p.config {
        DbConfig::Postgres {
            host,
            port,
            database,
            user,
            ..
        } => json!({
            "name": p.name, "kind": "postgres", "env": p.env, "host": host, "port": port, "database": database, "user": user,
        }),
        DbConfig::Sqlite { path } => json!({
            "name": p.name, "kind": "sqlite", "env": p.env,
            "file": Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()),
        }),
    }
}

pub const PIN_MAX_ROWS: usize = 200;

/// Pins chosen rows and columns of a result Branch Desk kept, with the query
/// template, the values used, when it ran and on which environment.
pub fn pin_rows(
    store: &mut Store,
    host: &DbHost,
    investigation_id: &str,
    token: &str,
    rows: &[usize],
    columns: &[usize],
    note_body: Option<&str>,
) -> Result<PinDto, CommandError> {
    let invalid = |m: String| CommandError {
        code: "invalid",
        message: m,
    };
    let rec = host.result(token).ok_or_else(|| CommandError {
        code: "not_found",
        message: "that result is no longer kept; run the query again".into(),
    })?;
    let r = &rec.result;
    if rows.is_empty() || columns.is_empty() {
        return Err(invalid("choose at least one row and one column".into()));
    }
    if rows.len() > PIN_MAX_ROWS {
        return Err(invalid(format!("pin at most {PIN_MAX_ROWS} rows at once")));
    }
    if let Some(bad) = rows.iter().find(|i| **i >= r.rows.len()) {
        return Err(invalid(format!("row {bad} is not in the result")));
    }
    if let Some(bad) = columns.iter().find(|i| **i >= r.columns.len()) {
        return Err(invalid(format!("column {bad} is not in the result")));
    }
    let cols: Vec<&sql::Column> = columns.iter().map(|c| &r.columns[*c]).collect();
    let picked: Vec<Vec<&sql::Cell>> = rows
        .iter()
        .map(|i| columns.iter().map(|c| &r.rows[*i][*c]).collect())
        .collect();
    let params: Vec<Value> = rec
        .query
        .draft
        .params
        .iter()
        .zip(&rec.values)
        .map(|(p, v)| {
            let hide = crate::domain::sanitize::is_secret_key(&p.name);
            json!({"name": p.name, "type": p.ty, "value": if hide { "[REDACTED]" } else { v.as_str() }})
        })
        .collect();
    let title = format!(
        "{} {} × {} {} from {} ({})",
        rows.len(),
        if rows.len() == 1 { "row" } else { "rows" },
        columns.len(),
        if columns.len() == 1 {
            "column"
        } else {
            "columns"
        },
        rec.query.draft.name,
        rec.profile.env
    );
    let evidence = NewEvidence {
        kind: "db_rows".into(),
        title,
        snapshot: json!({
            "schema": 1,
            "database": profile_summary(&rec.profile),
            "query": {"name": rec.query.draft.name, "template": rec.query.draft.sql, "params": params},
            "executed_at": rec.executed_at,
            "columns": cols,
            "rows": picked,
            "result_rows": r.rows.len(),
            "result_truncated": r.truncated,
        }),
        provenance: json!({"profile_id": rec.profile.id, "query_id": rec.query.id, "run": rec.token, "rows": rows, "columns": columns}),
        live_ref: None,
    };
    let (evidence, note) = store.pin(investigation_id, evidence, note_body)?;
    Ok(PinDto {
        dto_version: DTO_VERSION,
        evidence,
        note,
    })
}

/// Request ids seen in this investigation (live captures, the sample's runs),
/// newest first, to fill a query parameter.
pub fn recent_request_ids(
    store: &mut Store,
    caps: &CaptureHost,
    investigation_id: &str,
) -> Result<Vec<String>, CommandError> {
    let mut out: Vec<String> = Vec::new();
    for c in caps.supervisor.list(Some(investigation_id)).iter().rev() {
        if let Ok(p) = caps.supervisor.poll(&c.id, 0, 5000) {
            for i in p.items.iter().rev() {
                if let Some(r) = &i.request_id {
                    if !out.contains(r) && out.len() < 50 {
                        out.push(r.clone());
                    }
                }
            }
        }
    }
    // imported and recorded runs of the investigation
    if let Ok(view) = store.open_investigation(investigation_id) {
        for run in view.runs.iter().rev() {
            if run.origin.get("kind").and_then(Value::as_str) == Some("import") {
                if let Ok(events) = super::imports::imported_events(&caps.data_dir, &run.id) {
                    for e in &events {
                        if let Some(r) = &e.correlation.request_id {
                            if !out.contains(r) && out.len() < 100 {
                                out.push(r.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    let inv = store.investigation(investigation_id)?;
    if let Some(sample) = inv
        .origin
        .as_deref()
        .and_then(|o| o.strip_prefix("sample:"))
    {
        if let Ok(s) = crate::sources::sample::load_sample(sample) {
            for run in &s.runs {
                for e in &run.parsed.events {
                    if let Some(r) = &e.correlation.request_id {
                        if !out.contains(r) && out.len() < 100 {
                            out.push(r.clone());
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

// ---- commands -------------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct DbWorkspaceDto {
    pub dto_version: u32,
    pub profiles: Vec<ProfileDto>,
    pub queries: Vec<SavedQuery>,
}

#[tauri::command]
pub async fn db_workspace(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    workspace_id: String,
) -> Result<DbWorkspaceDto, CommandError> {
    store.with(|s| {
        Ok(DbWorkspaceDto {
            dto_version: DTO_VERSION,
            profiles: s
                .db_profiles(&workspace_id)?
                .into_iter()
                .map(|p| profile_dto(&host, p))
                .collect::<Result<_, _>>()?,
            queries: s.db_queries(&workspace_id)?,
        })
    })
}

#[derive(Debug, Deserialize)]
pub struct ProfileInput {
    pub id: Option<String>,
    pub name: String,
    pub env: String,
    pub config: DbConfig,
    pub password: Option<String>,
}

#[tauri::command]
pub async fn db_save_profile(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    workspace_id: String,
    profile: ProfileInput,
) -> Result<ProfileDto, CommandError> {
    store.with(|s| save_profile(s, &host, &workspace_id, &profile))
}

/// Native picker for an SQLite file; it becomes a read-only profile.
#[tauri::command]
pub async fn db_choose_sqlite<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    workspace_id: String,
    env: String,
) -> Result<Option<ProfileDto>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Choose an SQLite database (opened read only)")
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| CommandError {
        code: "invalid",
        message: e.to_string(),
    })?;
    store
        .with(|s| add_sqlite_profile(s, &host, &workspace_id, &path, &env))
        .map(Some)
}

/// Smoke only: the fixture SQLite file the smoke script built, or (`demo`)
/// the ledger demo backend's database the smoke generated.
#[tauri::command]
pub async fn smoke_db_sqlite(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    workspace_id: String,
    which: Option<String>,
) -> Result<Option<ProfileDto>, CommandError> {
    if !super::SMOKE.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let var = if which.as_deref() == Some("demo") {
        "BRANCHDESK_SMOKE_DEMO_SQLITE"
    } else {
        "BRANCHDESK_SMOKE_SQLITE"
    };
    let Ok(path) = crate::harness::var(var) else {
        return Ok(None);
    };
    store
        .with(|s| add_sqlite_profile(s, &host, &workspace_id, Path::new(&path), "local"))
        .map(Some)
}

/// Smoke only: where the smoke's throw-away PostgreSQL listens, and its read-only role.
#[tauri::command]
pub fn smoke_db_postgres() -> Option<Value> {
    if !super::SMOKE.load(Ordering::Relaxed) {
        return None;
    }
    let port: u16 = crate::harness::var("BRANCHDESK_SMOKE_PG_PORT")
        .ok()?
        .parse()
        .ok()?;
    Some(
        json!({"host": "127.0.0.1", "port": port, "database": "ledger", "user": "branchdesk_reader", "password": crate::harness::var("BRANCHDESK_SMOKE_PG_PASSWORD").ok()?}),
    )
}

#[tauri::command]
pub async fn db_delete_profile(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    id: String,
) -> Result<(), CommandError> {
    store.with(|s| delete_profile(s, &host, &id))
}

#[derive(Debug, Serialize)]
pub struct TestDto {
    pub dto_version: u32,
    pub info: ServerInfo,
    pub tables: Vec<SchemaTable>,
}

#[tauri::command]
pub async fn db_test(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    profile_id: String,
) -> Result<TestDto, CommandError> {
    let p = store.with(|s| Ok(s.db_profile(&profile_id)?))?;
    let (info, tables) = test(&host, &p).await?;
    Ok(TestDto {
        dto_version: DTO_VERSION,
        info,
        tables,
    })
}

#[tauri::command]
pub async fn db_save_query(
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
    id: Option<String>,
    draft: QueryDraft,
) -> Result<SavedQuery, CommandError> {
    store.with(|s| Ok(s.save_db_query(&workspace_id, id.as_deref(), &draft)?))
}

#[tauri::command]
pub async fn db_delete_query(
    store: tauri::State<'_, StoreState>,
    id: String,
) -> Result<(), CommandError> {
    store.with(|s| Ok(s.delete_db_query(&id)?))
}

#[derive(Debug, Serialize)]
pub struct RunDto {
    pub dto_version: u32,
    pub token: String,
    pub executed_at: i64,
    pub env: String,
    pub profile_name: String,
    pub result: QueryResult,
}

/// The only way a query runs: the user pressed Run.
#[tauri::command]
pub async fn db_run(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    token: String,
    profile_id: String,
    query_id: String,
    values: Vec<String>,
) -> Result<RunDto, CommandError> {
    if token.is_empty() || token.len() > 100 {
        return Err(CommandError {
            code: "invalid",
            message: "missing run token".into(),
        });
    }
    let (p, q, extra) = store.with(|s| {
        Ok((
            s.db_profile(&profile_id)?,
            s.db_query(&query_id)?,
            super::backend::redact_fields(s)?,
        ))
    })?;
    let rec = run(&host, &token, p, q, values, &extra).await?;
    Ok(RunDto {
        dto_version: DTO_VERSION,
        token: rec.token,
        executed_at: rec.executed_at,
        env: rec.profile.env,
        profile_name: rec.profile.name,
        result: rec.result,
    })
}

#[tauri::command]
pub async fn db_cancel(
    host: tauri::State<'_, DbHost>,
    token: String,
) -> Result<bool, CommandError> {
    Ok(host.cancel(&token))
}

#[tauri::command]
pub async fn db_request_ids(
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, CaptureHost>,
    investigation_id: String,
) -> Result<Vec<String>, CommandError> {
    store.with(|s| recent_request_ids(s, &caps, &investigation_id))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pin_db_rows(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    investigation_id: String,
    token: String,
    rows: Vec<usize>,
    columns: Vec<usize>,
    note_body: Option<String>,
) -> Result<PinDto, CommandError> {
    store.with(|s| {
        pin_rows(
            s,
            &host,
            &investigation_id,
            &token,
            &rows,
            &columns,
            note_body.as_deref(),
        )
    })
}

/// Smoke only: removes the smoke's database passwords from its Keychain service.
#[tauri::command]
pub async fn smoke_db_cleanup(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, DbHost>,
    workspace_id: String,
) -> Result<usize, CommandError> {
    if !super::SMOKE.load(Ordering::Relaxed)
        || crate::harness::var_os("BRANCHDESK_KEYCHAIN_SERVICE").is_none()
    {
        return Ok(0);
    }
    store.with(|s| {
        let mut n = 0;
        for p in s.db_profiles(&workspace_id)? {
            host.secrets
                .delete(&password_account(&workspace_id, &p.id))
                .map_err(|e| CommandError {
                    code: "keychain",
                    message: e.to_string(),
                })?;
            n += 1;
        }
        Ok(n)
    })
}
