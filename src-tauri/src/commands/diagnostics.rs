//! Help › Export Diagnostics…: a plain-text report the person reads before
//! saving it (native save panel). Only counts, states, versions and error
//! codes: no titles, notes, payloads, source labels, file names or paths
//! under the home folder. What is saved is exactly the previewed text.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::capture::CaptureHost;
use super::dto::CommandError;
use super::workspace::StoreState;
use crate::capture::reaper::ReapReport;
use crate::domain::sanitize::redact_line;
use crate::storage::{BACKUP_DIR, DB_FILE, migrations};

/// What startup found (children of a killed run, store opening).
pub struct StartupNotes(pub Mutex<Vec<String>>);

/// The last preview, saved verbatim.
#[derive(Default)]
pub struct DiagState(Mutex<Option<String>>);

#[derive(Debug, Serialize)]
pub struct DiagnosticsDto {
    pub text: String,
    pub sha256: String,
    pub file_name: String,
}

fn sysctl_string(name: &str) -> Option<String> {
    let c = std::ffi::CString::new(name).ok()?;
    let mut len: libc::size_t = 0;
    // SAFETY: size query, then a buffer of that size.
    unsafe {
        if libc::sysctlbyname(
            c.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        let mut buf = vec![0u8; len];
        if libc::sysctlbyname(
            c.as_ptr(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        buf.truncate(len);
        Some(
            String::from_utf8_lossy(&buf)
                .trim_end_matches('\0')
                .to_owned(),
        )
    }
}

fn sysctl_i32(name: &str) -> Option<i32> {
    let c = std::ffi::CString::new(name).ok()?;
    let mut v: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    // SAFETY: writes one i32.
    let r = unsafe {
        libc::sysctlbyname(
            c.as_ptr(),
            &mut v as *mut _ as *mut _,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0).then_some(v)
}

/// Replaces the home folder with `~` and hides secrets.
pub fn scrub(text: &str) -> String {
    let mut t = text.to_owned();
    if let Some(home) = std::env::var_os("HOME").and_then(|h| h.into_string().ok()) {
        if home.len() > 1 {
            t = t.replace(&home, "~");
        }
    }
    redact_line(&t).0
}

fn open_fds() -> usize {
    std::fs::read_dir("/dev/fd").map(|d| d.count()).unwrap_or(0)
}

fn dir_size(p: &std::path::Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.filter_map(|e| e.ok())
        .map(|e| {
            let m = e.metadata();
            match m {
                Ok(m) if m.is_dir() => dir_size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            }
        })
        .sum()
}

fn mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / 1_048_576.0)
}

pub fn render(store: &StoreState, caps: &CaptureHost, notes: &[String], now_ms: i64) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "Branch Desk diagnostics");
    let _ = writeln!(o, "Generated: {now_ms} ms since 1970 (UTC)");
    let _ = writeln!(
        o,
        "Contains no notes, titles, payloads, source names or files of yours."
    );
    let _ = writeln!(o);
    let _ = writeln!(o, "## App");
    let _ = writeln!(
        o,
        "version: {} ({})",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug build"
        } else {
            "release build"
        }
    );
    let _ = writeln!(o, "binary arch: {}", std::env::consts::ARCH);
    let _ = writeln!(
        o,
        "translated (Rosetta): {}",
        sysctl_i32("sysctl.proc_translated").map_or("unknown".into(), |v| (v == 1).to_string())
    );
    let _ = writeln!(
        o,
        "macOS: {}",
        sysctl_string("kern.osproductversion").unwrap_or_default()
    );
    let _ = writeln!(
        o,
        "Mac model: {}",
        sysctl_string("hw.model").unwrap_or_default()
    );
    let _ = writeln!(o, "schema supported: v{}", migrations::LATEST);
    let _ = writeln!(o);
    let _ = writeln!(o, "## Store");
    let status = store.with(|s| {
        s.check_file()?;
        let counts = s.table_counts()?;
        let ok = s.integrity_ok()?;
        Ok((counts, ok))
    });
    match status {
        Ok((counts, ok)) => {
            let _ = writeln!(
                o,
                "status: open, quick integrity check {}",
                if ok { "ok" } else { "FAILED" }
            );
            for (t, n) in counts {
                let _ = writeln!(o, "{t}: {n}");
            }
        }
        Err(e) => {
            let _ = writeln!(o, "status: unavailable ({}) {}", e.code, scrub(&e.message));
        }
    }
    let data = &caps.data_dir;
    let db_size = std::fs::metadata(data.join(DB_FILE))
        .map(|m| m.len())
        .unwrap_or(0);
    let _ = writeln!(o, "database file: {}", mb(db_size));
    let _ = writeln!(o, "data folder total: {}", mb(dir_size(data)));
    let backups = std::fs::read_dir(data.join(BACKUP_DIR))
        .map(|d| d.count())
        .unwrap_or(0);
    let _ = writeln!(o, "backups before migrations: {backups}");
    let _ = writeln!(o);
    let _ = writeln!(o, "## Process");
    // SAFETY: getrusage fills the struct.
    let maxrss = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        ru.ru_maxrss as u64 // bytes on macOS
    };
    let _ = writeln!(o, "peak resident memory (Rust side): {}", mb(maxrss));
    let _ = writeln!(o, "open file descriptors: {}", open_fds());
    let _ = writeln!(o);
    let _ = writeln!(o, "## Captures");
    let list = caps.supervisor.list(None);
    if list.is_empty() {
        let _ = writeln!(o, "none");
    }
    for (i, c) in list.iter().enumerate() {
        let rec = c
            .recording
            .as_ref()
            .map_or("not recorded".to_string(), |r| {
                format!(
                    "recording {:?}, {} lines, {}, dropped {}",
                    r.status,
                    r.lines,
                    mb(r.bytes),
                    r.dropped
                )
            });
        let _ = writeln!(
            o,
            "{}. kind {}, state {:?}, generation {}, received {}, dropped {}, gaps {}, in buffer {} ({}), evicted {}, {}; {} stderr line(s) kept",
            i + 1,
            c.source_kind,
            c.state,
            c.generation,
            c.counters.received,
            c.counters.dropped,
            c.counters.gaps,
            c.retained,
            mb(c.retained_bytes as u64),
            c.evicted,
            rec,
            c.stderr_tail.len(),
        );
    }
    let _ = writeln!(o);
    let _ = writeln!(o, "## Startup");
    if notes.is_empty() {
        let _ = writeln!(o, "nothing to report");
    }
    for n in notes {
        let _ = writeln!(o, "- {}", scrub(n));
    }
    o
}

pub fn startup_note(r: &ReapReport) -> Option<String> {
    (r.ended_groups > 0 || r.skipped_reused > 0).then(|| {
        format!(
            "a previous run ended without stopping its captures: ended {} process group(s) ({} process(es)), left {} whose id is now used by another program",
            r.ended_groups, r.ended_processes, r.skipped_reused
        )
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn digest(text: &str) -> String {
    let h = Sha256::digest(text.as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect()
}

const FILE_NAME: &str = "branchdesk-diagnostics.txt";

#[tauri::command]
pub async fn diagnostics_preview(
    store: tauri::State<'_, StoreState>,
    caps: tauri::State<'_, CaptureHost>,
    notes: tauri::State<'_, StartupNotes>,
    state: tauri::State<'_, DiagState>,
) -> Result<DiagnosticsDto, CommandError> {
    let n = notes.0.lock().map(|v| v.clone()).unwrap_or_default();
    let text = render(&store, &caps, &n, now_ms());
    let sha256 = digest(&text);
    if let Ok(mut s) = state.0.lock() {
        *s = Some(text.clone());
    }
    Ok(DiagnosticsDto {
        text,
        sha256,
        file_name: FILE_NAME.into(),
    })
}

/// Saves the previewed text (refused if `sha256` is not that preview).
#[tauri::command]
pub async fn diagnostics_save<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, DiagState>,
    sha256: String,
) -> Result<Option<String>, CommandError> {
    use tauri_plugin_dialog::DialogExt;
    let text = state
        .0
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .ok_or(CommandError {
            code: "preview_outdated",
            message: "make a preview first".into(),
        })?;
    if digest(&text) != sha256 {
        return Err(CommandError {
            code: "preview_outdated",
            message: "the preview changed; check it and save again".into(),
        });
    }
    let path: PathBuf = match super::export::smoke_target(FILE_NAME) {
        Some(Some(p)) => p,
        Some(None) => return Ok(None),
        None => {
            let Some(picked) = app
                .dialog()
                .file()
                .set_title("Export diagnostics")
                .set_file_name(FILE_NAME)
                .add_filter("Text", &["txt"])
                .blocking_save_file()
            else {
                return Ok(None);
            };
            picked.into_path().map_err(|e| CommandError {
                code: "invalid",
                message: e.to_string(),
            })?
        }
    };
    std::fs::write(&path, text.as_bytes()).map_err(|e| CommandError {
        code: "io",
        message: e.to_string(),
    })?;
    Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()))
}
