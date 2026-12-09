//! iOS Simulator over IPC. Independent of Android: if Xcode is missing the
//! status says how to fix it and every other module keeps working.

use serde::Serialize;

use super::dto::{CommandError, DTO_VERSION};
use crate::capture::source::{SimSpec, SourceSpec};
use crate::sources::simctl::{self, SimApp, SimDevice, SimError, XcodeInfo};

impl From<SimError> for CommandError {
    fn from(e: SimError) -> Self {
        CommandError {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct IosStatusDto {
    pub dto_version: u32,
    pub xcode: Option<XcodeInfo>,
    /// Xcode missing / not selected, with how to fix it.
    pub problem: Option<super::android::Problem>,
    /// Every simulator; only booted ones can be captured.
    pub devices: Vec<SimDevice>,
    /// Shown when nothing is booted.
    pub hint: Option<String>,
}

pub async fn status() -> IosStatusDto {
    match simctl::discover().await {
        Ok((s, info)) => match s.devices().await {
            Ok(devices) => {
                let hint = (!devices.iter().any(|d| d.state == "Booted")).then(|| {
                    "No simulator is booted. Open Simulator.app (Xcode → Open Developer Tool → Simulator) or run `xcrun simctl boot <UDID>`, then refresh.".to_owned()
                });
                IosStatusDto {
                    dto_version: DTO_VERSION,
                    xcode: Some(info),
                    problem: None,
                    devices,
                    hint,
                }
            }
            Err(e) => IosStatusDto {
                dto_version: DTO_VERSION,
                xcode: Some(info),
                problem: Some(super::android::Problem {
                    code: e.code(),
                    message: e.to_string(),
                }),
                devices: vec![],
                hint: None,
            },
        },
        Err(e) => IosStatusDto {
            dto_version: DTO_VERSION,
            xcode: None,
            problem: Some(super::android::Problem {
                code: e.code(),
                message: e.to_string(),
            }),
            devices: vec![],
            hint: None,
        },
    }
}

/// Checks the choice against the simulators now and builds the source.
pub async fn resolve(
    udid: &str,
    process: Option<&str>,
    subsystem: Option<&str>,
) -> Result<SourceSpec, CommandError> {
    simctl::check_udid(udid)?;
    simctl::predicate(process, subsystem)?;
    let (runner, _) = simctl::discover().await?;
    let d = runner.state(udid).await?.ok_or_else(|| CommandError {
        code: "device_not_found",
        message: format!("{udid} is not a simulator of this Xcode. Refresh the list."),
    })?;
    if d.state != "Booted" {
        return Err(CommandError {
            code: "device_not_ready",
            message: format!(
                "{} is {}",
                d.display(),
                d.problem.clone().unwrap_or_default()
            ),
        });
    }
    Ok(SourceSpec::Simctl(SimSpec {
        runner,
        udid: udid.to_owned(),
        device_name: d.display(),
        process: process.map(str::to_owned),
        subsystem: subsystem.map(str::to_owned),
    }))
}

#[tauri::command]
pub async fn ios_status() -> Result<IosStatusDto, CommandError> {
    Ok(status().await)
}

#[derive(Debug, Serialize)]
pub struct IosAppsDto {
    pub dto_version: u32,
    pub udid: String,
    pub apps: Vec<SimApp>,
}

#[tauri::command]
pub async fn ios_apps(udid: String) -> Result<IosAppsDto, CommandError> {
    simctl::check_udid(&udid)?;
    let (runner, _) = simctl::discover().await?;
    let apps = runner.running_apps(&udid).await?;
    Ok(IosAppsDto {
        dto_version: DTO_VERSION,
        udid,
        apps,
    })
}
