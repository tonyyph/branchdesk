//! Thin Tauri commands: validate input, call domain/adapters, map to DTOs.

pub mod dto;

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use tauri::{AppHandle, Runtime};

use crate::domain::event::EVENT_SCHEMA_VERSION;
use crate::sources::sample::{SampleError, load_sample};
use dto::{AppVersionDto, CommandError, DTO_VERSION, SampleDto};

pub fn app_version_dto(name: &str, version: &str) -> AppVersionDto {
    AppVersionDto {
        dto_version: DTO_VERSION,
        name: name.to_owned(),
        version: version.to_owned(),
        tauri_version: tauri::VERSION.to_owned(),
        event_schema_version: EVENT_SCHEMA_VERSION,
    }
}

#[tauri::command]
pub fn app_version<R: Runtime>(app: AppHandle<R>) -> AppVersionDto {
    let info = app.package_info();
    app_version_dto(&info.name, &info.version.to_string())
}

pub fn open_sample_dto(sample_id: &str) -> Result<SampleDto, CommandError> {
    let sample = load_sample(sample_id).map_err(|e| CommandError {
        code: match e {
            SampleError::UnknownSample(_) => "unknown_sample",
            SampleError::BadManifest(_) | SampleError::MissingFile(_) => "sample_broken",
        },
        message: e.to_string(),
    })?;
    Ok(SampleDto::from(&sample))
}

/// Parses the built-in sample with the Rust parser and returns run metadata.
#[tauri::command]
pub async fn open_sample(sample_id: String) -> Result<SampleDto, CommandError> {
    open_sample_dto(&sample_id)
}

// ---- native smoke --------------------------------------------------------
//
// `BRANCHDESK_SMOKE=1` makes the real WebView run src/smoke.ts against the real
// IPC, report here, and quit. Used by `pnpm smoke`; inert otherwise.

pub static SMOKE: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn smoke_mode() -> bool {
    SMOKE.load(Ordering::Relaxed)
}

#[derive(Debug, Deserialize)]
pub struct SmokeReport {
    pub ok: bool,
    pub checks: Vec<SmokeCheck>,
}

#[derive(Debug, Deserialize)]
pub struct SmokeCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[tauri::command]
pub fn smoke_finish<R: Runtime>(app: AppHandle<R>, report: SmokeReport) {
    if !SMOKE.load(Ordering::Relaxed) {
        return;
    }
    for c in &report.checks {
        println!(
            "BRANCHDESK_SMOKE {} {} — {}",
            if c.ok { "PASS" } else { "FAIL" },
            c.name,
            c.detail
        );
    }
    println!(
        "BRANCHDESK_SMOKE RESULT {}",
        if report.ok { "PASS" } else { "FAIL" }
    );
    app.exit(if report.ok { 0 } else { 1 });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_sample_maps_to_code() {
        let err = open_sample_dto("missing").unwrap_err();
        assert_eq!(err.code, "unknown_sample");
    }

    #[test]
    fn app_version_matches_cargo() {
        let v = app_version_dto("Branchdesk", env!("CARGO_PKG_VERSION"));
        assert_eq!(v.version, "0.1.0");
        assert_eq!(v.dto_version, 1);
        assert_eq!(v.event_schema_version, 1);
    }
}
