//! Thin Tauri commands: validate input, call domain/adapters, map to DTOs.

pub mod android;
pub mod backend;
pub mod capture;
pub mod compare_cache;
pub mod databases;
pub mod diagnostics;
pub mod dto;
pub mod export;
pub mod git;
pub mod http;
pub mod imports;
pub mod ios;
pub mod playbooks;
pub mod recorded;
pub mod review;
pub mod workspace;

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

pub fn compare_sample_dto(
    sample_id: &str,
    baseline_run_id: &str,
    candidate_run_id: &str,
    volatile_fields: Option<Vec<String>>,
) -> Result<dto::CompareDto, CommandError> {
    use crate::compare::{CompareOptions, VolatilePath, compare};

    let sample = load_sample(sample_id).map_err(|e| CommandError {
        code: match e {
            SampleError::UnknownSample(_) => "unknown_sample",
            _ => "sample_broken",
        },
        message: e.to_string(),
    })?;
    let find = |id: &str| {
        sample
            .runs
            .iter()
            .find(|r| r.manifest.run_id == id)
            .ok_or_else(|| CommandError {
                code: "unknown_run",
                message: format!("run {id:?} is not part of sample {sample_id:?}"),
            })
    };
    let (b, c) = (find(baseline_run_id)?, find(candidate_run_id)?);

    let mut opts = CompareOptions::default();
    if let Some(paths) = volatile_fields {
        opts.volatile = paths
            .iter()
            .map(|p| VolatilePath::parse(p))
            .collect::<Result<_, _>>()
            .map_err(|message| CommandError {
                code: "invalid_volatile_path",
                message,
            })?;
    }

    let mut warnings = Vec::new();
    for (role, r) in [("baseline", b), ("candidate", c)] {
        let n = r.parsed.errors.len() + r.parsed.errors_omitted;
        if n > 0 {
            let first = &r.parsed.errors[0];
            warnings.push(format!(
                "{role} {:?}: {n} line(s) did not parse (first: line {}, {}); their events cannot be compared",
                r.manifest.run_id,
                first.line,
                first.kind.as_str()
            ));
        }
        if r.parsed.truncated {
            warnings.push(format!(
                "{role} {:?} was truncated at the event limit",
                r.manifest.run_id
            ));
        }
    }

    let result = compare(&b.parsed.events, &c.parsed.events, &opts);
    let run_dto = |r: &crate::sources::sample::LoadedRun| dto::CompareRunDto {
        run_id: r.manifest.run_id.clone(),
        label: r.manifest.label.clone(),
        event_count: r.parsed.events.len(),
        parse_error_count: r.parsed.errors.len() + r.parsed.errors_omitted,
    };
    Ok(dto::compare_dto(
        dto::CompareInputs {
            sample_id,
            baseline: run_dto(b),
            candidate: run_dto(c),
            baseline_events: &b.parsed.events,
            candidate_events: &c.parsed.events,
            volatile_fields: opts
                .volatile
                .iter()
                .map(|v| v.as_str().to_owned())
                .collect(),
            warnings,
            payloads_key: None,
        },
        &result,
    ))
}

/// Compares two runs of a built-in sample with the Rust engine.
#[tauri::command]
pub async fn compare_sample_runs(
    sample_id: String,
    baseline_run_id: String,
    candidate_run_id: String,
    volatile_fields: Option<Vec<String>>,
) -> Result<dto::CompareDto, CommandError> {
    compare_sample_dto(
        &sample_id,
        &baseline_run_id,
        &candidate_run_id,
        volatile_fields,
    )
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

/// Smoke only: resize the window (logical px) and set WebView zoom.
#[tauri::command]
pub fn smoke_layout<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    width: f64,
    height: f64,
    zoom: f64,
) -> Result<(), String> {
    if !SMOKE.load(Ordering::Relaxed) {
        return Err("smoke mode is off".into());
    }
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    // keep the whole window on screen, or its screenshot is cut at the display edge
    window.center().map_err(|e| e.to_string())?;
    window.set_zoom(zoom).map_err(|e| e.to_string())
}

/// View → Zoom In / Out / Actual Size. The WebView keeps the level (like the
/// theme) and sets it again at launch. Bounded to 50 %–200 %.
#[tauri::command]
pub fn window_set_zoom<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    zoom: f64,
) -> Result<(), CommandError> {
    if !(0.5..=2.0).contains(&zoom) || !zoom.is_finite() {
        return Err(CommandError {
            code: "invalid",
            message: "zoom must be between 50 % and 200 %".into(),
        });
    }
    window.set_zoom(zoom).map_err(|e| CommandError {
        code: "window",
        message: e.to_string(),
    })
}

/// Size of the welcome window shown at launch (logical px).
pub const LAUNCHER_SIZE: (f64, f64) = (900.0, 590.0);
/// Smallest workspace window; also the smoke's start size.
pub const WORKSPACE_MIN: (f64, f64) = (1024.0, 700.0);

/// `launcher`: the small fixed welcome window. `workspace`: resizable with its
/// minimum size, filling the screen (the smoke uses a fixed 1280 × 800 so its
/// layouts do not depend on the Mac's display).
#[tauri::command]
pub fn window_set_mode<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    mode: String,
) -> Result<(), CommandError> {
    let err = |e: tauri::Error| CommandError {
        code: "window",
        message: e.to_string(),
    };
    match mode.as_str() {
        "launcher" => {
            if window.is_maximized().map_err(err)? {
                window.unmaximize().map_err(err)?;
            }
            window
                .set_min_size(None::<tauri::LogicalSize<f64>>)
                .map_err(err)?;
            window.set_resizable(false).map_err(err)?;
            window.set_maximizable(false).map_err(err)?;
            window
                .set_size(tauri::LogicalSize::new(LAUNCHER_SIZE.0, LAUNCHER_SIZE.1))
                .map_err(err)?;
            window.center().map_err(err)
        }
        "workspace" => {
            window.set_resizable(true).map_err(err)?;
            window.set_maximizable(true).map_err(err)?;
            window
                .set_min_size(Some(tauri::LogicalSize::new(
                    WORKSPACE_MIN.0,
                    WORKSPACE_MIN.1,
                )))
                .map_err(err)?;
            if SMOKE.load(Ordering::Relaxed) {
                window
                    .set_size(tauri::LogicalSize::new(1280.0, 800.0))
                    .map_err(err)?;
                window.center().map_err(err)
            } else {
                window.maximize().map_err(err)
            }
        }
        _ => Err(CommandError {
            code: "invalid",
            message: "mode must be launcher or workspace".into(),
        }),
    }
}

/// Follows the theme picked in the app, so the window's native material
/// (sidebar vibrancy, traffic lights) matches it. `system` follows macOS.
#[tauri::command]
pub fn window_set_theme<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    theme: String,
) -> Result<(), CommandError> {
    let t = match theme.as_str() {
        "system" => None,
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => {
            return Err(CommandError {
                code: "invalid",
                message: "theme must be system, light or dark".into(),
            });
        }
    };
    window.set_theme(t).map_err(|e| CommandError {
        code: "window",
        message: e.to_string(),
    })
}

/// macOS Accessibility › Display › Reduce Transparency. The WebView has no
/// media query for it on macOS 13, so the glass surfaces ask here and fall
/// back to opaque ones. Read only; `false` off macOS.
#[tauri::command]
pub fn system_reduce_transparency() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Smoke only: capture the window region to `$BRANCHDESK_SHOTS_DIR/<name>.png`
/// with macOS `screencapture`. Returns `None` when no directory is configured.
#[tauri::command]
pub async fn smoke_capture<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    name: String,
) -> Result<Option<String>, String> {
    if !SMOKE.load(Ordering::Relaxed) {
        return Err("smoke mode is off".into());
    }
    let Some(dir) = crate::harness::var_os("BRANCHDESK_SHOTS_DIR") else {
        return Ok(None);
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("invalid shot name {name:?}"));
    }
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let pos = window
        .outer_position()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let size = window
        .outer_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let path = std::path::Path::new(&dir).join(format!("{name}.png"));
    let region = format!(
        "{},{},{},{}",
        pos.x.round(),
        pos.y.round(),
        size.width.round(),
        size.height.round()
    );
    let mut child = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .arg(format!("-R{region}"))
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;
    // A pending Screen Recording prompt would block forever; bound it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("screencapture timed out after 15 s (Screen Recording permission prompt for Branch Desk?)".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    if !status.success() {
        return Err(format!("screencapture exited with {status}"));
    }
    Ok(Some(path.display().to_string()))
}

fn print_report(report: &SmokeReport) {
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
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

/// Which launch of a multi-launch smoke this is (`BRANCHDESK_SMOKE_PHASE`, default 1).
#[tauri::command]
pub fn smoke_phase() -> u8 {
    crate::harness::var("BRANCHDESK_SMOKE_PHASE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

/// The throw-away repository the smoke script created (`BRANCHDESK_SMOKE_REPO`);
/// None outside smoke mode, so the WebView cannot learn arbitrary env values.
#[tauri::command]
pub fn smoke_repo() -> Option<String> {
    if !SMOKE.load(Ordering::Relaxed) {
        return None;
    }
    crate::harness::var("BRANCHDESK_SMOKE_REPO").ok()
}

/// Smoke only: one progress line as soon as a check ends, so a launch that
/// hangs still shows how far it got.
#[tauri::command]
pub fn smoke_log(line: String) {
    if SMOKE.load(Ordering::Relaxed) {
        let line: String = line.chars().filter(|c| !c.is_control()).take(600).collect();
        println!("BRANCHDESK_SMOKE PROGRESS {line}");
    }
}

/// Smoke/load only: a parameter of the load scenario (`BRANCHDESK_LOAD_<NAME>`,
/// names allowlisted).
#[tauri::command]
pub fn smoke_param(name: String) -> Result<Option<String>, String> {
    if !SMOKE.load(Ordering::Relaxed) {
        return Err("smoke mode is off".into());
    }
    if !matches!(name.as_str(), "SECS" | "RATE" | "RECORD" | "ROUND") {
        return Err("unknown parameter".into());
    }
    Ok(crate::harness::var(&format!("BRANCHDESK_LOAD_{name}"))
        .ok()
        .map(|v| v.chars().take(40).collect()))
}

/// Smoke only: the answer of the smoke script to an `AX_REQUEST <name>` line
/// (menu bar and accessibility checks run outside the app through System
/// Events). `None` until the script has written it.
#[tauri::command]
pub fn smoke_ax_result(name: String) -> Result<Option<serde_json::Value>, String> {
    if !SMOKE.load(Ordering::Relaxed) {
        return Err("smoke mode is off".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad name".into());
    }
    let Some(dir) = crate::harness::var_os("BRANCHDESK_SMOKE_AX_DIR") else {
        return Ok(None);
    };
    let path = std::path::PathBuf::from(dir).join(format!("{name}.json"));
    match std::fs::read_to_string(&path) {
        Ok(t) => serde_json::from_str(&t)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(_) => Ok(None),
    }
}

/// Smoke only: shuts down / boots a simulator of the fake simctl
/// (`src-tauri/tests/fake-simctl/simctl`) by editing its device list.
#[tauri::command]
pub fn smoke_fake_simctl(action: String, udid: String) -> Result<(), dto::CommandError> {
    let refuse = |m: &str| dto::CommandError {
        code: "invalid",
        message: m.to_owned(),
    };
    if !SMOKE.load(Ordering::Relaxed) {
        return Err(refuse("smoke only"));
    }
    let dir = crate::harness::var_os("FAKE_SIMCTL_DIR").ok_or_else(|| refuse("no fake simctl"))?;
    crate::sources::simctl::check_udid(&udid).map_err(|e| refuse(&e.to_string()))?;
    let (from, to) = match action.as_str() {
        "shutdown" => ("\"Booted\"", "\"Shutdown\""),
        "boot" => ("\"Shutdown\"", "\"Booted\""),
        "restart" => {
            let p = std::path::Path::new(&dir).join(format!("{udid}.restart"));
            return std::fs::write(p, "").map_err(|e| refuse(&e.to_string()));
        }
        _ => return Err(refuse("unknown action")),
    };
    let path = std::path::Path::new(&dir).join("devices.json");
    let text = std::fs::read_to_string(&path).map_err(|e| refuse(&e.to_string()))?;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.contains(&udid) {
                l.replace(from, to)
            } else {
                l.to_owned()
            }
        })
        .collect();
    std::fs::write(&path, out.join("\n") + "\n").map_err(|e| refuse(&e.to_string()))
}

/// Smoke only: drives the fake adb (`src-tauri/tests/fake-adb/adb`) the
/// smoke script set up in `FAKE_ADB_DIR`: an app restart, unplugging and
/// plugging a device back. Writes the fake's state files, nothing else.
#[tauri::command]
pub fn smoke_fake_adb(action: String, serial: String) -> Result<(), dto::CommandError> {
    let refuse = |m: &str| dto::CommandError {
        code: "invalid",
        message: m.to_owned(),
    };
    if !SMOKE.load(Ordering::Relaxed) {
        return Err(refuse("smoke only"));
    }
    let dir = crate::harness::var_os("FAKE_ADB_DIR").ok_or_else(|| refuse("no fake adb"))?;
    crate::sources::adb::check_serial(&serial).map_err(|e| refuse(&e.to_string()))?;
    let dir = std::path::Path::new(&dir);
    let r = match action.as_str() {
        "restart" => std::fs::write(dir.join(format!("{serial}.restart")), ""),
        "unplug" => std::fs::write(dir.join(format!("{serial}.state")), "missing"),
        "replug" => std::fs::write(dir.join(format!("{serial}.state")), "device"),
        _ => return Err(refuse("unknown action")),
    };
    r.map_err(|e| refuse(&e.to_string()))
}

#[tauri::command]
pub fn smoke_finish<R: Runtime>(app: AppHandle<R>, report: SmokeReport) {
    if !SMOKE.load(Ordering::Relaxed) {
        return;
    }
    print_report(&report);
    // `AppHandle::exit(code)` does not propagate the code on macOS (observed:
    // a failing run exited 0), so exit the process directly. That skips
    // `RunEvent::Exit`, so end captures (and their children) here first.
    capture::shutdown(&app);
    std::process::exit(if report.ok { 0 } else { 1 });
}

/// Smoke only: report, then close the window through the normal user path
/// (CloseRequested → WebView flushes saves → `window_close_ready`), so the
/// next launch can check what survived. A failing report exits 1 instead.
#[tauri::command]
pub fn smoke_close<R: Runtime>(window: tauri::WebviewWindow<R>, report: SmokeReport) {
    if !SMOKE.load(Ordering::Relaxed) {
        return;
    }
    print_report(&report);
    if !report.ok {
        use tauri::Manager;
        capture::shutdown(window.app_handle());
        std::process::exit(1);
    }
    let _ = window.close();
}

/// Set once the WebView has flushed pending saves (or the grace period ran out).
pub static CLOSE_READY: AtomicBool = AtomicBool::new(false);

/// The WebView answers `branchdesk://close-requested` with this after its
/// pending saves have settled (saved or failed with a local draft kept).
#[tauri::command]
pub fn window_close_ready<R: Runtime>(window: tauri::WebviewWindow<R>) {
    CLOSE_READY.store(true, Ordering::SeqCst);
    let _ = window.close();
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
    fn compare_command_validates_inputs() {
        let e = compare_sample_dto("foreground-duplicate-tx", "good", "nope", None).unwrap_err();
        assert_eq!(e.code, "unknown_run");
        let e = compare_sample_dto(
            "foreground-duplicate-tx",
            "good",
            "bad",
            Some(vec!["a..b".into()]),
        )
        .unwrap_err();
        assert_eq!(e.code, "invalid_volatile_path");
        let e = compare_sample_dto("x", "good", "bad", None).unwrap_err();
        assert_eq!(e.code, "unknown_sample");
    }

    #[test]
    fn compare_command_warns_about_unparsed_lines() {
        let d = compare_sample_dto(
            "foreground-duplicate-tx",
            "good",
            "bad-malformed-line",
            None,
        )
        .unwrap();
        assert_eq!(d.warnings.len(), 1);
        assert!(d.warnings[0].contains("line 7"), "{}", d.warnings[0]);
        let d = compare_sample_dto("foreground-duplicate-tx", "good", "bad", None).unwrap();
        assert!(d.warnings.is_empty());
        assert_eq!(d.verdict, "difference");
        assert_eq!(
            d.volatile_fields,
            [
                "payload.**.duration_ms",
                "payload.**.render_ms",
                "payload.**.attempt",
                "payload.**.request_id",
                "payload.**.operation_id",
                "payload.**.trace_id",
                "payload.**.span_id",
                "payload.**.parent_span_id"
            ]
        );
    }

    #[test]
    fn app_version_matches_cargo() {
        let v = app_version_dto("Branch Desk", env!("CARGO_PKG_VERSION"));
        assert_eq!(v.version, "0.1.0-beta.1");
        assert_eq!(v.dto_version, 1);
        assert_eq!(v.event_schema_version, 1);
    }
}
