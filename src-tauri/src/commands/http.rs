//! Saved HTTP requests over IPC. Secret variable values go to the Keychain
//! and never come back to the WebView (only whether one is set). A POST or
//! PATCH that was sent before is only sent again when the user confirms it;
//! nothing is ever re-sent automatically.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::sources::http::{self, HttpError};
use crate::storage::Store;
use crate::storage::backend::{
    HttpEnv, HttpExchange, HttpRequestDef, HttpRequestDraft, NewExchange,
};
use crate::storage::secrets::{Keychain, SecretStore, account};

impl From<HttpError> for CommandError {
    fn from(e: HttpError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError {
        code: "invalid",
        message: m.into(),
    }
}

pub struct HttpHost {
    pub client: reqwest::Client,
    pub secrets: Box<dyn SecretStore>,
    inflight: Mutex<HashMap<String, oneshot::Sender<()>>>,
}

impl HttpHost {
    pub fn new(secrets: Box<dyn SecretStore>) -> Self {
        Self {
            client: http::client(),
            secrets,
            inflight: Mutex::new(HashMap::new()),
        }
    }

    pub fn keychain() -> Self {
        Self::new(Box::new(Keychain::from_env()))
    }

    /// Cancels a send in flight; false when it already finished.
    pub fn cancel(&self, send_id: &str) -> bool {
        let tx = self
            .inflight
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(send_id);
        tx.is_some_and(|t| t.send(()).is_ok())
    }
}

fn secret_err(e: crate::storage::secrets::SecretError) -> CommandError {
    CommandError {
        code: "keychain",
        message: e.to_string(),
    }
}

// ---- variables --------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct EnvDto {
    pub name: String,
    pub vars: BTreeMap<String, String>,
    /// Secret variable → whether the Keychain holds a value. Never the value.
    pub secrets: BTreeMap<String, bool>,
}

pub fn env_dto(
    store: &Store,
    host: &HttpHost,
    workspace_id: &str,
    name: &str,
) -> Result<EnvDto, CommandError> {
    let e: HttpEnv = store.http_env(workspace_id, name)?;
    let mut secrets = BTreeMap::new();
    for n in &e.secret_names {
        let set = host
            .secrets
            .get(&account(workspace_id, name, n))
            .map_err(secret_err)?
            .is_some();
        secrets.insert(n.clone(), set);
    }
    Ok(EnvDto {
        name: e.name,
        vars: e.vars,
        secrets,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SecretInput {
    pub name: String,
    /// None: keep the value the Keychain has.
    pub value: Option<String>,
}

/// Saves plain values in the store and secret values in the Keychain.
/// Secrets no longer listed are removed from the Keychain.
pub fn save_env(
    store: &mut Store,
    host: &HttpHost,
    caps: &super::capture::CaptureHost,
    workspace_id: &str,
    name: &str,
    vars: &BTreeMap<String, String>,
    secrets: &[SecretInput],
) -> Result<EnvDto, CommandError> {
    let before = store.http_env(workspace_id, name)?;
    let names: Vec<String> = secrets.iter().map(|s| s.name.trim().to_owned()).collect();
    for s in secrets {
        if s.value.as_ref().is_some_and(|v| v.len() > 4096) {
            return Err(invalid(format!(
                "{} is longer than 4096 characters",
                s.name
            )));
        }
    }
    // validate everything before touching the Keychain
    store.save_http_env(workspace_id, name, vars, &names)?;
    for s in secrets {
        if let Some(v) = &s.value {
            host.secrets
                .set(&account(workspace_id, name, s.name.trim()), v)
                .map_err(secret_err)?;
            caps.supervisor.remember_secrets([v.clone()]);
        }
    }
    for old in before.secret_names.iter().filter(|o| !names.contains(o)) {
        host.secrets
            .delete(&account(workspace_id, name, old))
            .map_err(secret_err)?;
    }
    env_dto(store, host, workspace_id, name)
}

// ---- sending -------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct SendRequest {
    pub workspace_id: String,
    pub investigation_id: Option<String>,
    pub request_id: String,
    pub env: String,
    /// Chosen by the UI; `http_cancel` uses it.
    pub send_id: String,
    /// Required to send a POST / PATCH again.
    #[serde(default)]
    pub confirm_repeat: bool,
}

/// Everything before the network: checks, variables, secrets.
pub fn prepare_send(
    store: &mut Store,
    host: &HttpHost,
    caps: &super::capture::CaptureHost,
    r: &SendRequest,
) -> Result<(HttpRequestDef, http::Prepared), CommandError> {
    let def = store.http_request(&r.request_id)?;
    if def.workspace_id != r.workspace_id {
        return Err(invalid("that request belongs to another workspace"));
    }
    if !http::is_idempotent(&def.draft.method)
        && !r.confirm_repeat
        && !store.exchanges_for_request(&def.id, 1)?.is_empty()
    {
        return Err(CommandError {
            code: "confirm_repeat",
            message: format!(
                "This {} was sent before. Sending it again may repeat its effect (for example a second transaction). Confirm to send it again.",
                def.draft.method
            ),
        });
    }
    let env = store.http_env(&r.workspace_id, &r.env)?;
    let mut secrets = BTreeMap::new();
    for n in &env.secret_names {
        if let Some(v) = host
            .secrets
            .get(&account(&r.workspace_id, &r.env, n))
            .map_err(secret_err)?
        {
            secrets.insert(n.clone(), v);
        }
    }
    // a backend that logs these values shows [REDACTED] instead
    caps.supervisor.remember_secrets(secrets.values().cloned());
    let extra = super::backend::redact_fields(store)?;
    let p = http::prepare(
        &def.draft,
        &env.vars,
        &secrets,
        &extra,
        &http::new_correlation_id(),
    )?;
    Ok((def, p))
}

pub async fn send(
    host: &HttpHost,
    def: &HttpRequestDef,
    p: &http::Prepared,
    send_id: &str,
) -> http::Outcome {
    let (tx, rx) = oneshot::channel::<()>();
    host.inflight
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(send_id.to_owned(), tx);
    let _ = def;
    let out = http::send(&host.client, p, async {
        // a dropped sender (send finished) must not count as a cancel
        if rx.await.is_err() {
            std::future::pending::<()>().await;
        }
    })
    .await;
    host.inflight
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(send_id);
    out
}

pub fn store_outcome(
    store: &mut Store,
    r: &SendRequest,
    def: &HttpRequestDef,
    p: &http::Prepared,
    out: http::Outcome,
    sent_at: i64,
) -> Result<HttpExchange, CommandError> {
    Ok(store.add_exchange(
        &r.workspace_id,
        NewExchange {
            investigation_id: r.investigation_id.clone(),
            request_id: Some(def.id.clone()),
            env: r.env.clone(),
            correlation_id: p.correlation_id.clone(),
            method: p.method.clone(),
            url: p.redactor.url(&p.url),
            status: out.status.map(i64::from),
            outcome: out.kind,
            sent_at,
            duration_ms: out.duration_ms,
            data: out.data,
        },
    )?)
}

fn now_ms() -> i64 {
    crate::capture::now_ms()
}

// ---- commands ---------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct HttpWorkspaceDto {
    pub dto_version: u32,
    pub requests: Vec<HttpRequestDef>,
    pub envs: Vec<EnvDto>,
    pub redact_fields: Vec<String>,
}

#[tauri::command]
pub async fn http_workspace(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, HttpHost>,
    workspace_id: String,
) -> Result<HttpWorkspaceDto, CommandError> {
    store.with(|s| {
        Ok(HttpWorkspaceDto {
            dto_version: DTO_VERSION,
            requests: s.http_requests(&workspace_id)?,
            envs: crate::storage::backend::ENVS
                .iter()
                .map(|e| env_dto(s, &host, &workspace_id, e))
                .collect::<Result<_, _>>()?,
            redact_fields: super::backend::redact_fields(s)?,
        })
    })
}

#[tauri::command]
pub async fn http_save_request(
    store: tauri::State<'_, StoreState>,
    workspace_id: String,
    id: Option<String>,
    draft: HttpRequestDraft,
) -> Result<HttpRequestDef, CommandError> {
    store.with(|s| Ok(s.save_http_request(&workspace_id, id.as_deref(), &draft)?))
}

#[tauri::command]
pub async fn http_delete_request(
    store: tauri::State<'_, StoreState>,
    id: String,
) -> Result<(), CommandError> {
    store.with(|s| Ok(s.delete_http_request(&id)?))
}

#[tauri::command]
pub async fn http_save_env(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, HttpHost>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    workspace_id: String,
    env: String,
    vars: BTreeMap<String, String>,
    secrets: Vec<SecretInput>,
) -> Result<EnvDto, CommandError> {
    store.with(|s| save_env(s, &host, &caps, &workspace_id, &env, &vars, &secrets))
}

#[derive(Debug, Serialize)]
pub struct ExchangeDto {
    pub dto_version: u32,
    pub exchange: HttpExchange,
}

/// Sends once (the store lock is not held while waiting for the network).
#[tauri::command]
pub async fn http_send(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, HttpHost>,
    caps: tauri::State<'_, super::capture::CaptureHost>,
    request: SendRequest,
) -> Result<ExchangeDto, CommandError> {
    let (def, p) = store.with(|s| prepare_send(s, &host, &caps, &request))?;
    let sent_at = now_ms();
    let out = send(&host, &def, &p, &request.send_id).await;
    let exchange = store.with(|s| store_outcome(s, &request, &def, &p, out, sent_at))?;
    Ok(ExchangeDto {
        dto_version: DTO_VERSION,
        exchange,
    })
}

#[tauri::command]
pub async fn http_cancel(
    host: tauri::State<'_, HttpHost>,
    send_id: String,
) -> Result<bool, CommandError> {
    Ok(host.cancel(&send_id))
}

#[tauri::command]
pub async fn http_history(
    store: tauri::State<'_, StoreState>,
    request_id: String,
) -> Result<Vec<HttpExchange>, CommandError> {
    store.with(|s| Ok(s.exchanges_for_request(&request_id, 50)?))
}

/// Smoke only: removes the smoke's Keychain items (its own service name).
#[tauri::command]
pub async fn smoke_keychain_cleanup(
    store: tauri::State<'_, StoreState>,
    host: tauri::State<'_, HttpHost>,
    workspace_id: String,
) -> Result<usize, CommandError> {
    if !super::SMOKE.load(std::sync::atomic::Ordering::Relaxed)
        || crate::harness::var_os("BRANCHDESK_KEYCHAIN_SERVICE").is_none()
    {
        return Ok(0);
    }
    store.with(|s| {
        let mut n = 0;
        for e in crate::storage::backend::ENVS {
            for name in s.http_env(&workspace_id, e)?.secret_names {
                host.secrets
                    .delete(&account(&workspace_id, e, &name))
                    .map_err(secret_err)?;
                n += 1;
            }
        }
        Ok(n)
    })
}
