//! The app's own log: what the interface adds to it.

use serde::Deserialize;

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
    let line = bc_core::diagnostics::client_line(&message);
    log::log!(target: UI_LOG_TARGET, level.into(), "{line}");
}
