//! The app's own log: what the interface adds to it, and the report a student can save from it.

use bc_core::diagnostics::{self, Snapshot};
use bc_core::Error;
use chrono::Utc;
use serde::Deserialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use super::CmdResult;
use crate::state::AppState;
use crate::LOG_FILE_NAME;

/// Name proposed in the save dialog.
const REPORT_FILE_NAME: &str = "bettercampus-diagnostico.txt";

/// Log target of the lines that come from the interface, to tell them from the core's.
const UI_LOG_TARGET: &str = "ui";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientLogLevel {
    Info,
    Warn,
    Error,
}

impl From<ClientLogLevel> for log::Level {
    fn from(level: ClientLogLevel) -> Self {
        match level {
            ClientLogLevel::Info => log::Level::Info,
            ClientLogLevel::Warn => log::Level::Warn,
            ClientLogLevel::Error => log::Level::Error,
        }
    }
}

/// Write to the log what only the interface sees: a command that failed or took long, and
/// errors nothing caught.
#[tauri::command(async)]
pub fn diagnostics_log(level: ClientLogLevel, message: String) {
    let line = diagnostics::client_line(&message);
    log::log!(target: UI_LOG_TARGET, level.into(), "{line}");
}

fn snapshot(state: &AppState) -> Snapshot {
    let db = state.db();
    Snapshot {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        schema_version: db.schema_version().ok(),
        counts: db.data_counts().ok(),
    }
}

/// The current log file as text. A report is still worth saving without it, so a failure to
/// read it takes its place.
fn current_log(app: &AppHandle) -> String {
    let read = || -> Result<String, Box<dyn std::error::Error>> {
        let file = app
            .path()
            .app_log_dir()?
            .join(format!("{LOG_FILE_NAME}.log"));
        Ok(String::from_utf8_lossy(&std::fs::read(file)?).into_owned())
    };
    read().unwrap_or_else(|e| format!("No se pudo leer el registro: {e}"))
}

/// Save a report of the app's state and recent log, for the student to attach to a bug report.
/// Returns where it was saved, or `None` when the student closed the dialog.
///
/// The save dialog opens here and not in the interface, so the only path this command can write
/// to is one the student has just picked.
#[tauri::command(async)]
pub fn diagnostics_export(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<String>> {
    let picked = app
        .dialog()
        .file()
        .set_file_name(REPORT_FILE_NAME)
        .add_filter("Texto", &["txt"])
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| Error::Invalid(format!("No se puede guardar en esa ubicación: {e}")))?;
    let home = app.path().home_dir().ok();
    let home = home.as_deref().and_then(|h| h.to_str());
    let report = diagnostics::report(&snapshot(&state), &current_log(&app), home, Utc::now());
    std::fs::write(&path, report)?;
    Ok(Some(path.display().to_string()))
}
