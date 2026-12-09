//! Android devices over IPC: where adb is, which devices are attached and in
//! what state, which apps run on one of them. The WebView picks a serial and a
//! package from these lists; Rust checks both and builds every command.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use super::dto::{CommandError, DTO_VERSION};
use super::workspace::StoreState;
use crate::capture::source::{AdbCursor, AdbSpec, SourceSpec};
use crate::sources::adb::{self, Adb, AdbError, AdbInfo, App, Device, DeviceState};
use crate::storage::Store;

pub const ADB_SETTING: &str = "adb_path";

impl From<AdbError> for CommandError {
    fn from(e: AdbError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub code: &'static str,
    pub message: String,
}

impl From<AdbError> for Problem {
    fn from(e: AdbError) -> Self {
        Problem {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AndroidStatusDto {
    pub dto_version: u32,
    pub adb: Option<AdbInfo>,
    /// Why adb cannot be used (not found, the chosen file is not adb…).
    pub adb_problem: Option<Problem>,
    /// The path the user chose, even if it no longer works.
    pub chosen_path: Option<String>,
    pub devices: Vec<Device>,
    pub devices_problem: Option<Problem>,
}

pub fn chosen(store: &mut Store) -> Result<Option<PathBuf>, CommandError> {
    Ok(store.setting(ADB_SETTING)?.map(PathBuf::from))
}

pub async fn locate(configured: Option<&Path>) -> Result<(Adb, AdbInfo), AdbError> {
    adb::discover(configured).await
}

pub async fn status(configured: Option<PathBuf>) -> AndroidStatusDto {
    let chosen_path = configured.as_ref().map(|p| p.display().to_string());
    match locate(configured.as_deref()).await {
        Ok((adb, info)) => {
            let (devices, devices_problem) = match adb.devices().await {
                Ok(d) => (d, None),
                Err(e) => (vec![], Some(e.into())),
            };
            AndroidStatusDto {
                dto_version: DTO_VERSION,
                adb: Some(info),
                adb_problem: None,
                chosen_path,
                devices,
                devices_problem,
            }
        }
        Err(e) => AndroidStatusDto {
            dto_version: DTO_VERSION,
            adb: None,
            adb_problem: Some(e.into()),
            chosen_path,
            devices: vec![],
            devices_problem: None,
        },
    }
}

/// What the user sees for a device: AVD name or model, plus the serial,
/// because two emulators often share a model name.
pub fn device_name(d: &Device) -> String {
    let name = d
        .avd
        .clone()
        .or_else(|| d.model.clone())
        .unwrap_or_else(|| "Android device".into());
    format!("{name} ({})", d.serial)
}

/// Checks the user's choice against what adb reports now and builds the
/// capture source. A device that is not usable is refused with the reason.
pub async fn resolve(
    configured: Option<PathBuf>,
    serial: &str,
    package: Option<&str>,
    tag: Option<&str>,
) -> Result<SourceSpec, CommandError> {
    adb::check_serial(serial)?;
    if let Some(p) = package {
        adb::check_package(p)?;
    }
    if let Some(t) = tag {
        adb::check_tag(t)?;
    }
    let (runner, _) = locate(configured.as_deref()).await?;
    let devices = runner.devices().await?;
    let d = devices
        .iter()
        .find(|d| d.serial == serial)
        .ok_or_else(|| CommandError {
            code: "device_not_found",
            message: format!("{serial} is not connected. Refresh the device list."),
        })?;
    if d.state != DeviceState::Device {
        return Err(CommandError {
            code: "device_not_ready",
            message: format!(
                "{} is {}",
                device_name(d),
                d.problem.clone().unwrap_or_default()
            ),
        });
    }
    Ok(SourceSpec::Adb(AdbSpec {
        adb: runner.path.clone(),
        serial: serial.to_owned(),
        device_name: device_name(d),
        package: package.map(str::to_owned),
        tag: tag.map(str::to_owned),
        pid_poll: Duration::from_secs(2),
        cursor: Arc::new(Mutex::new(AdbCursor::default())),
    }))
}

// ---- commands ---------------------------------------------------------------------

#[tauri::command]
pub async fn android_status(
    store: tauri::State<'_, StoreState>,
) -> Result<AndroidStatusDto, CommandError> {
    let configured = store.with(chosen)?;
    Ok(status(configured).await)
}

/// File picker run from Rust (the WebView never names a binary to run).
/// The file must answer `adb version`; then it is remembered.
#[tauri::command]
pub async fn android_choose_adb<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    store: tauri::State<'_, StoreState>,
) -> Result<Option<AndroidStatusDto>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_title("Choose the adb binary (Android SDK platform-tools)")
        .blocking_pick_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| CommandError {
        code: "invalid",
        message: e.to_string(),
    })?;
    adb::check(&path).await?;
    let text = path.display().to_string();
    store.with(|s| Ok(s.set_setting(ADB_SETTING, Some(&text))?))?;
    Ok(Some(status(Some(path)).await))
}

/// Back to finding adb automatically.
#[tauri::command]
pub async fn android_forget_adb(
    store: tauri::State<'_, StoreState>,
) -> Result<AndroidStatusDto, CommandError> {
    store.with(|s| Ok(s.set_setting(ADB_SETTING, None)?))?;
    Ok(status(None).await)
}

#[derive(Debug, Serialize)]
pub struct AppsDto {
    pub dto_version: u32,
    pub serial: String,
    pub apps: Vec<App>,
}

#[tauri::command]
pub async fn android_apps(
    store: tauri::State<'_, StoreState>,
    serial: String,
) -> Result<AppsDto, CommandError> {
    adb::check_serial(&serial)?;
    let configured = store.with(chosen)?;
    let (runner, _) = locate(configured.as_deref()).await?;
    let apps = runner.apps(&serial).await?;
    Ok(AppsDto {
        dto_version: DTO_VERSION,
        serial,
        apps,
    })
}
