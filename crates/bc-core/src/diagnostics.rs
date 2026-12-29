//! What the app writes down about its own failures, kept on the student's computer.

/// Longest line the interface may add to the log. A stack trace fits; a runaway message does not.
pub const CLIENT_LINE_MAX_CHARS: usize = 2_000;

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

#[cfg(test)]
mod tests {
    use super::*;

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
