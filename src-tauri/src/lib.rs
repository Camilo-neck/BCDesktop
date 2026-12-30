mod commands;
mod state;

use tauri::Manager;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};

use commands::*;

/// Name of the log file, without extension, in the system's log folder.
pub(crate) const LOG_FILE_NAME: &str = "BetterCampus";
/// Size at which the log file is archived and a new one starts.
const LOG_MAX_BYTES: u128 = 200_000;
/// Archived log files kept next to the current one.
const LOG_ARCHIVES: usize = 1;

/// Write a panic to the log before the process ends: release builds abort on panic, so nothing
/// else records it.
fn log_panics() {
    let report_to_stderr = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log::error!("{panic}");
        report_to_stderr(panic);
    }));
}

/// Open every session in the log with what wrote it, so a report says which version it is about.
fn log_session_start(state: &state::AppState) {
    let schema = state
        .db()
        .schema_version()
        .map_or_else(|e| format!("unknown ({e})"), |v| v.to_string());
    log::info!(
        "BetterCampus {} on {} {}, database schema {schema}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
}

pub fn run() {
    log_panics();
    let builder = tauri::Builder::default()
        // Must be registered first: a second launch focuses the running window and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Debug
                } else {
                    log::LevelFilter::Info
                })
                .level_for("html5ever", log::LevelFilter::Warn)
                .level_for("selectors", log::LevelFilter::Warn)
                // At debug level it prints every cookie the SIA sets, session ids included.
                .level_for("cookie_store", log::LevelFilter::Warn)
                .max_file_size(LOG_MAX_BYTES)
                // The default deletes the whole log when it fills up, and the failure being
                // looked for with it.
                .rotation_strategy(RotationStrategy::KeepSome(LOG_ARCHIVES))
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir {
                        file_name: Some(LOG_FILE_NAME.into()),
                    }),
                ])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build());

    // Updates come from GitHub Releases (`plugins.updater` in tauri.conf.json); the frontend drives them.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());

    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let state = state::AppState::new(dir).map_err(|e| {
                // The window never opens after this, so the log is the only place that says why.
                log::error!("the app data could not be opened: {e}");
                e.to_string()
            })?;
            log_session_start(&state);
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system::app_info,
            system::settings_get,
            system::settings_set,
            system::cache_clear,
            system::data_reset,
            catalog::catalog_levels,
            catalog::catalog_campuses,
            catalog::catalog_faculties,
            catalog::catalog_plans,
            catalog::catalog_courses,
            catalog::sia_cancel,
            library::library_list,
            library::library_fetch,
            library::library_refresh,
            library::library_save_manual,
            library::library_remove,
            library::library_set_color,
            library::library_set_by_activity,
            library::favorites_toggle,
            schedules::schedules_list,
            schedules::schedule_create,
            schedules::schedule_save,
            schedules::schedule_duplicate,
            schedules::schedule_delete,
            schedules::schedules_reorder,
            schedules::schedules_generate,
            academic::history_parse,
            academic::history_latest,
            academic::history_clear,
            academic::calc_papa_after,
            academic::calc_papi_for,
            academic::calc_max_papa,
            curriculum::plans_list,
            curriculum::plan_fetch,
            curriculum::plan_delete,
            curriculum::plan_graph,
            integrations::professor_lookup,
            integrations::stats_inscriptions,
            integrations::export_ics,
            integrations::google_status,
            integrations::google_connect,
            integrations::google_disconnect,
            integrations::google_export,
            diagnostics::diagnostics_log,
            diagnostics::diagnostics_export,
        ])
        .run(tauri::generate_context!())
        .expect("error while running BetterCampus");
}
