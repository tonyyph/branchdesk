pub mod commands;
pub mod compare;
pub mod domain;
pub mod sources;

use std::sync::atomic::Ordering;
use std::time::Duration;

/// Native smoke runs must finish well within this, or the process exits non-zero.
const SMOKE_TIMEOUT: Duration = Duration::from_secs(120);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::var_os("BRANCHDESK_SMOKE").is_some_and(|v| v == "1") {
        commands::SMOKE.store(true, Ordering::Relaxed);
        std::thread::spawn(|| {
            std::thread::sleep(SMOKE_TIMEOUT);
            eprintln!("BRANCHDESK_SMOKE RESULT TIMEOUT");
            std::process::exit(3);
        });
    }

    tauri::Builder::default()
        .setup(|app| {
            // keep the window above others so smoke screenshots show the app
            if commands::SMOKE.load(Ordering::Relaxed) {
                use tauri::Manager;
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                    let _ = w.set_focus();
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::open_sample,
            commands::compare_sample_runs,
            commands::smoke_mode,
            commands::smoke_layout,
            commands::smoke_capture,
            commands::smoke_finish,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Branchdesk");
}
