pub mod capture;
pub mod commands;
pub mod compare;
pub mod domain;
pub mod harness;
pub mod menu;
pub mod review;
pub mod sources;
pub mod storage;

use std::sync::atomic::Ordering;
use std::time::Duration;

/// Native smoke runs must finish well within this, or the process exits non-zero.
const SMOKE_TIMEOUT: Duration = Duration::from_secs(120);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if crate::harness::var_os("BRANCHDESK_SMOKE").is_some_and(|v| v == "1") {
        commands::SMOKE.store(true, Ordering::Relaxed);
        // load runs (scripts/load.mjs) last longer; the smoke keeps 120 s
        let limit = crate::harness::var("BRANCHDESK_SMOKE_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map_or(SMOKE_TIMEOUT, Duration::from_secs);
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            eprintln!("BRANCHDESK_SMOKE RESULT TIMEOUT");
            std::process::exit(3);
        });
    }

    tauri::Builder::default()
        // used from Rust only (folder picker); the WebView gets no dialog permission
        .plugin(tauri_plugin_dialog::init())
        .menu(menu::build)
        .on_menu_event(|app, event| menu::on_event(app, event.id().as_ref()))
        .setup(|app| {
            use tauri::Manager;
            let data_dir = match crate::harness::var_os("BRANCHDESK_DATA_DIR") {
                Some(d) => std::path::PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            // end what a killed earlier run left running, before any capture starts
            let reaped = capture::reaper::init(&data_dir);
            let mut startup = Vec::new();
            if let Some(n) = commands::diagnostics::startup_note(&reaped) {
                startup.push(n);
            }
            app.manage(commands::diagnostics::StartupNotes(std::sync::Mutex::new(
                startup,
            )));
            app.manage(commands::diagnostics::DiagState::default());
            // import copies from builds that kept the original bytes; retried next launch on error
            let _ = commands::imports::scrub_legacy_copies(&data_dir);
            app.manage(commands::workspace::StoreState::open(&data_dir));
            let capture_host = commands::capture::CaptureHost::new(&data_dir)?;
            // fields the workspace asked to hide apply from the first capture on
            let store_state = app.state::<commands::workspace::StoreState>();
            if let Ok(fields) = store_state.with(commands::backend::redact_fields) {
                capture_host.supervisor.set_redact_fields(fields);
            }
            app.manage(capture_host);
            // SIGTERM / SIGHUP / SIGINT (logout, `kill`, Ctrl-C in a terminal) would end
            // the process without RunEvent::Exit; route them through the normal exit so
            // captures stop their process groups and recordings are flushed.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::signal::unix::{SignalKind, signal};
                let (Ok(mut term), Ok(mut hup), Ok(mut int)) = (
                    signal(SignalKind::terminate()),
                    signal(SignalKind::hangup()),
                    signal(SignalKind::interrupt()),
                ) else {
                    return;
                };
                tokio::select! {
                    _ = term.recv() => {}
                    _ = hup.recv() => {}
                    _ = int.recv() => {}
                }
                handle.exit(0);
            });
            app.manage(commands::review::ReviewHost::default());
            app.manage(commands::compare_cache::CompareCache::default());
            commands::review::start_recorder(app.handle().clone());
            app.manage(commands::http::HttpHost::keychain());
            app.manage(commands::databases::DbHost::keychain(&data_dir));
            // keep the window above others so smoke screenshots show the app
            if commands::SMOKE.load(Ordering::Relaxed) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                    let _ = w.set_focus();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                request_close(window, || api.prevent_close());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::open_sample,
            commands::compare_sample_runs,
            commands::smoke_mode,
            commands::smoke_layout,
            commands::smoke_capture,
            commands::smoke_finish,
            commands::smoke_phase,
            commands::smoke_repo,
            commands::smoke_fake_adb,
            commands::smoke_fake_simctl,
            commands::smoke_log,
            commands::smoke_ax_result,
            commands::smoke_param,
            commands::diagnostics::diagnostics_preview,
            commands::diagnostics::diagnostics_save,
            commands::smoke_close,
            commands::window_close_ready,
            commands::window_set_zoom,
            commands::window_set_mode,
            commands::window_set_theme,
            commands::system_reduce_transparency,
            commands::workspace::workspace_open,
            commands::workspace::investigation_create,
            commands::workspace::investigation_rename,
            commands::workspace::investigation_open,
            commands::workspace::sample_investigation_open,
            commands::workspace::pin_compare_row,
            commands::workspace::note_create,
            commands::workspace::note_save,
            commands::workspace::note_get,
            commands::workspace::workspace_search,
            commands::workspace::session_save,
            commands::git::workspace_choose_repo,
            commands::git::workspace_set_repo,
            commands::git::run_capture_git,
            commands::git::git_context,
            commands::git::git_compare,
            commands::git::pin_git_change,
            commands::review::review_overview,
            commands::review::review_tick,
            commands::review::review_session,
            commands::review::review_set_verdict,
            commands::review::review_note_add,
            commands::review::review_note_delete,
            commands::review::review_entry_diff,
            commands::review::review_file_diff,
            commands::review::review_repo_add,
            commands::review::review_repo_remove,
            commands::capture::capture_start,
            commands::capture::capture_stop,
            commands::capture::capture_stop_investigation,
            commands::capture::capture_poll,
            commands::capture::capture_list,
            commands::capture::capture_simulate_wake,
            commands::capture::capture_find,
            commands::capture::pin_capture_lines,
            commands::android::android_status,
            commands::android::android_choose_adb,
            commands::android::android_forget_adb,
            commands::android::android_apps,
            commands::ios::ios_status,
            commands::ios::ios_apps,
            commands::recorded::compare_recorded_runs,
            commands::compare_cache::compare_row_events,
            commands::imports::import_run_file,
            commands::playbooks::playbook_draft,
            commands::playbooks::playbook_list,
            commands::playbooks::playbook_save,
            commands::playbooks::playbook_delete,
            commands::playbooks::retest_run,
            commands::export::export_catalog,
            commands::export::export_preview,
            commands::export::export_save,
            commands::export::export_get,
            commands::databases::db_workspace,
            commands::databases::db_save_profile,
            commands::databases::db_choose_sqlite,
            commands::databases::db_delete_profile,
            commands::databases::db_test,
            commands::databases::db_save_query,
            commands::databases::db_delete_query,
            commands::databases::db_run,
            commands::databases::db_cancel,
            commands::databases::db_request_ids,
            commands::databases::pin_db_rows,
            commands::databases::smoke_db_sqlite,
            commands::databases::smoke_db_postgres,
            commands::databases::smoke_db_cleanup,
            commands::backend::redact_fields_get,
            commands::backend::redact_fields_set,
            commands::backend::backend_sources,
            commands::backend::backend_choose_file,
            commands::backend::backend_choose_service,
            commands::backend::backend_choose_cwd,
            commands::backend::backend_update_source,
            commands::backend::backend_delete_source,
            commands::backend::smoke_backend_source,
            commands::backend::smoke_backend_url,
            commands::backend::correlate_request,
            commands::backend::pin_manual_link,
            commands::http::http_workspace,
            commands::http::http_save_request,
            commands::http::http_delete_request,
            commands::http::http_save_env,
            commands::http::http_send,
            commands::http::http_cancel,
            commands::http::http_history,
            commands::http::smoke_keychain_cleanup,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Branch Desk")
        .run(|app, event| {
            // last chance: end every capture's child process, flush recordings
            if let tauri::RunEvent::Exit = event {
                commands::capture::shutdown(app);
            }
            // Cmd+Q / app quit: same handshake as closing the window.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                use tauri::Manager;
                if code.is_none() {
                    if let Some(w) = app.get_webview_window("main") {
                        request_close(&w, || api.prevent_exit());
                    }
                }
            }
        });
}

/// How long the WebView gets to flush pending saves before the window closes
/// anyway. Unsaved text is also kept as a local draft, so this only bounds
/// how long a close can be delayed.
const CLOSE_GRACE: Duration = Duration::from_secs(4);

/// First close request: keep the window, ask the WebView to flush, and close
/// for real when it answers (`window_close_ready`) or after `CLOSE_GRACE`.
fn request_close<R: tauri::Runtime, W: tauri::Emitter<R> + tauri::Manager<R>>(
    window: &W,
    prevent: impl FnOnce(),
) {
    use commands::CLOSE_READY;
    if CLOSE_READY.load(Ordering::SeqCst) {
        return;
    }
    prevent();
    let _ = window.emit("branchdesk://close-requested", ());
    let app = window.app_handle().clone();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_GRACE);
        if !CLOSE_READY.swap(true, Ordering::SeqCst) {
            eprintln!("Branch Desk: close grace period ran out; closing");
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.close();
            } else {
                app.exit(0);
            }
        }
    });
}
