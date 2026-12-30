//! What the app writes down about its own failures, kept on the student's computer.

use chrono::{DateTime, Utc};

use crate::storage::DataCounts;

/// Longest line the interface may add to the log. A stack trace fits; a runaway message does not.
pub const CLIENT_LINE_MAX_CHARS: usize = 2_000;

/// Log lines copied into a report: a session with a long download fits.
const REPORT_LOG_LINES: usize = 400;

/// What replaces the student's home folder in a report: its path carries their user name.
const HOME_MARK: &str = "~";

/// Marks a line that was cut at [`CLIENT_LINE_MAX_CHARS`].
const CUT_MARK: char = '…';
/// Stands for a line break of the original message.
const LINE_BREAK_MARK: &str = " | ";

/// Turn a message reported by the interface into one bounded log line.
///
/// The text comes from outside the core, so line breaks and control characters are removed: a
/// message can never pass for a second log entry.
pub fn client_line(message: &str) -> String {
    let joined = message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(LINE_BREAK_MARK);
    let printable = joined.chars().filter(|c| !c.is_control());
    if joined.chars().count() <= CLIENT_LINE_MAX_CHARS {
        return printable.collect();
    }
    let mut cut: String = printable.take(CLIENT_LINE_MAX_CHARS).collect();
    cut.push(CUT_MARK);
    cut
}

/// What the app knows about itself. Nothing here is typed or loaded by the student.
pub struct Snapshot {
    pub version: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
    /// `None` when the database could not be read.
    pub schema_version: Option<i64>,
    /// `None` when the database could not be read.
    pub counts: Option<DataCounts>,
}

/// The text a student attaches to a bug report: the state of the app and the end of its log.
///
/// It is built to be read before it is shared, and holds no academic history, grades or
/// account. `home` is the student's home folder, removed from the log because of the user name.
pub fn report(
    snapshot: &Snapshot,
    log: &str,
    home: Option<&str>,
    created_at: DateTime<Utc>,
) -> String {
    let mut out = format!(
        "Diagnóstico de BetterCampus\nGenerado: {}\n\n",
        created_at.format("%Y-%m-%d %H:%M UTC")
    );
    out.push_str(&state_lines(snapshot));
    out.push_str(
        "\nEste archivo no incluye tu historia académica, tus notas ni tu cuenta de Google.\n\
         Revísalo antes de compartirlo: el registro puede nombrar asignaturas.\n\n",
    );
    let lines = last_lines(log, REPORT_LOG_LINES);
    out.push_str(&format!("Registro (últimas {} líneas)\n", lines.len()));
    for line in lines {
        out.push_str(&without_home(line, home));
        out.push('\n');
    }
    out
}

fn state_lines(snapshot: &Snapshot) -> String {
    let schema = snapshot
        .schema_version
        .map_or_else(|| "desconocido".to_owned(), |v| v.to_string());
    let mut out = format!(
        "Versión: {}\nSistema: {} {}\nEsquema de la base de datos: {schema}\n",
        snapshot.version, snapshot.os, snapshot.arch
    );
    match snapshot.counts {
        Some(c) => out.push_str(&format!(
            "Asignaturas en la biblioteca: {}\nHorarios: {}\nPlanes descargados: {}\nHistoria académica cargada: {}\n",
            c.courses,
            c.schedules,
            c.plans,
            if c.histories > 0 { "sí" } else { "no" }
        )),
        None => out.push_str("Datos guardados: no se pudieron leer\n"),
    }
    out
}

fn last_lines(text: &str, max: usize) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(max)..].to_vec()
}

fn without_home(line: &str, home: Option<&str>) -> String {
    match home {
        // A home of "/" or "" would match in every path, or everywhere.
        Some(home) if home.len() > 1 => line.replace(home, HOME_MARK),
        _ => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn snapshot(counts: Option<DataCounts>) -> Snapshot {
        Snapshot {
            version: "0.2.1",
            os: "linux",
            arch: "x86_64",
            schema_version: counts.map(|_| 1),
            counts,
        }
    }

    fn report_of(counts: Option<DataCounts>, log: &str, home: Option<&str>) -> String {
        let at = Utc.with_ymd_and_hms(2026, 12, 29, 7, 5, 0).unwrap();
        report(&snapshot(counts), log, home, at)
    }

    const SOME_DATA: DataCounts = DataCounts {
        courses: 9,
        schedules: 2,
        plans: 1,
        histories: 1,
    };

    #[test]
    fn the_report_states_the_app_and_how_much_is_stored() {
        let text = report_of(Some(SOME_DATA), "", None);
        for expected in [
            "Generado: 2026-12-29 07:05 UTC",
            "Versión: 0.2.1",
            "Sistema: linux x86_64",
            "Esquema de la base de datos: 1",
            "Asignaturas en la biblioteca: 9",
            "Horarios: 2",
            "Planes descargados: 1",
            "Historia académica cargada: sí",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
    }

    #[test]
    fn the_report_says_only_whether_a_history_is_loaded() {
        let none = DataCounts {
            histories: 0,
            ..SOME_DATA
        };
        assert!(report_of(Some(none), "", None).contains("Historia académica cargada: no"));
    }

    #[test]
    fn the_report_is_still_written_when_the_database_cannot_be_read() {
        let text = report_of(None, "", None);
        assert!(text.contains("Esquema de la base de datos: desconocido"));
        assert!(text.contains("Datos guardados: no se pudieron leer"));
    }

    #[test]
    fn the_report_keeps_only_the_end_of_the_log() {
        let log: String = (1..=REPORT_LOG_LINES + 3)
            .map(|n| format!("line {n}\n"))
            .collect();
        let text = report_of(Some(SOME_DATA), &log, None);
        assert!(text.contains(&format!("Registro (últimas {REPORT_LOG_LINES} líneas)")));
        assert!(!text.contains("line 3\n"));
        assert!(text.contains("line 4\n"));
        assert!(text.ends_with(&format!("line {}\n", REPORT_LOG_LINES + 3)));
    }

    #[test]
    fn the_report_hides_the_home_folder() {
        let log = "[storage] unable to open /home/ana/.local/share/app/bettercampus.db";
        let text = report_of(Some(SOME_DATA), log, Some("/home/ana"));
        assert!(text.contains("unable to open ~/.local/share/app/bettercampus.db"));
        assert!(!text.contains("ana"));
    }

    #[test]
    fn a_root_home_folder_does_not_rewrite_every_path() {
        let log = "open /var/lib/app.db";
        assert!(report_of(Some(SOME_DATA), log, Some("/")).contains(log));
    }

    #[test]
    fn a_short_message_is_kept_as_written() {
        assert_eq!(
            client_line("library_fetch failed after 812 ms (timeout): El SIA tardó demasiado"),
            "library_fetch failed after 812 ms (timeout): El SIA tardó demasiado"
        );
    }

    #[test]
    fn a_stack_trace_becomes_one_line() {
        let trace =
            "TypeError: x is undefined\n    at render (app.js:1:2)\r\n\n    at run (app.js:3:4)\n";
        assert_eq!(
            client_line(trace),
            "TypeError: x is undefined | at render (app.js:1:2) | at run (app.js:3:4)"
        );
    }

    #[test]
    fn a_message_cannot_forge_a_second_log_entry() {
        let line = client_line("harmless\n[2026-01-01][00:00:00][ui][ERROR] forged\u{1b}[2J");
        assert!(!line.contains('\n'));
        assert!(!line.contains('\u{1b}'));
    }

    #[test]
    fn a_long_message_is_cut_and_marked() {
        let line = client_line(&"á".repeat(CLIENT_LINE_MAX_CHARS + 50));
        assert_eq!(line.chars().count(), CLIENT_LINE_MAX_CHARS + 1);
        assert!(line.ends_with(CUT_MARK));
    }

    #[test]
    fn a_message_of_exactly_the_limit_is_not_marked() {
        let line = client_line(&"a".repeat(CLIENT_LINE_MAX_CHARS));
        assert_eq!(line.chars().count(), CLIENT_LINE_MAX_CHARS);
        assert!(!line.ends_with(CUT_MARK));
    }
}
