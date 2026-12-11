//! Log parsing and filtering (the logic of `valetudo/Log.tsx` and
//! `components/LogViewer.tsx`).

/// One log entry. Lines that do not start a new entry (stack traces, dumps)
/// are part of the entry before them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    /// As logged: `2024-01-31T09:05:00.123Z`.
    pub timestamp: String,
    /// Lowercase: `info`, `warn`, ...
    pub level: String,
    pub content: String,
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `s` looks like `2024-01-31T09:05:00.123Z` (the original's
/// `\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}.\d{3}Z`).
fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 24 || !s.is_ascii() {
        return false;
    }
    let separators = [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (23, b'Z'),
    ];
    separators.iter().all(|(i, c)| b[*i] == *c)
        && [
            (0, 4),
            (5, 7),
            (8, 10),
            (11, 13),
            (14, 16),
            (17, 19),
            (20, 23),
        ]
        .iter()
        .all(|(from, to)| all_digits(&s[*from..*to]))
}

/// Parses `[<timestamp>] [<LEVEL>] <content>`; `None` for any other line.
pub fn parse_line(line: &str) -> Option<LogLine> {
    let rest = line.strip_prefix('[')?;
    let (timestamp, rest) = rest.split_once("] [")?;
    if !is_timestamp(timestamp) {
        return None;
    }
    let (level, content) = rest.split_once("] ")?;
    if level.is_empty() || !level.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    Some(LogLine {
        timestamp: timestamp.to_owned(),
        level: level.to_ascii_lowercase(),
        content: content.to_owned(),
    })
}

/// Adds raw log text to the parsed entries. A line that is not the start of
/// an entry continues the previous one; without a previous one it is dropped.
pub fn append(lines: &mut Vec<LogLine>, text: &str) {
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match parse_line(line) {
            Some(parsed) => lines.push(parsed),
            None => {
                if let Some(last) = lines.last_mut() {
                    last.content.push('\n');
                    last.content.push_str(line);
                }
            }
        }
    }
}

/// Parses a whole log as fetched from the backend.
pub fn parse_log(text: &str) -> Vec<LogLine> {
    let mut lines = Vec::new();
    // The original trims the fetched log before appending live lines to it,
    // so a trailing newline does not end up in the last entry.
    append(&mut lines, text.trim());
    lines
}

/// Adds a line received over SSE. The stream delivers one event per log
/// call, which may itself span several lines. At most `max_lines` entries
/// are kept; returns how many were dropped from the front.
pub fn append_live(lines: &mut Vec<LogLine>, data: &str, max_lines: usize) -> usize {
    append(lines, data.trim_end_matches(['\n', '\r']));
    let excess = lines.len().saturating_sub(max_lines);
    lines.drain(..excess);
    excess
}

/// Whether an entry is shown for a filter: the level or the content contains
/// it, ignoring case. An empty filter shows everything.
pub fn matches_filter(line: &LogLine, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    let filter = filter.to_lowercase();
    line.level.contains(&filter) || line.content.to_lowercase().contains(&filter)
}

/// The CSS colour of a level's label; unknown levels keep the text colour.
pub fn level_color(level: &str) -> Option<&'static str> {
    Some(match level {
        "trace" => "var(--c-purple)",
        "debug" => "var(--c-teal)",
        "info" => "var(--c-green)",
        "warn" => "var(--c-yellow)",
        "error" => "var(--c-red)",
        _ => return None,
    })
}

/// Whether a scroll container shows its last line (then new lines keep it
/// scrolled down). A pixel of slack absorbs fractional scroll positions.
pub fn is_scrolled_to_bottom(scroll_height: f64, scroll_top: f64, client_height: f64) -> bool {
    (scroll_height - scroll_top.abs() - client_height).abs() <= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "[2024-01-31T09:05:00.123Z] [INFO] Loading configuration file: /etc/valetudo.json\n\
        [2024-01-31T09:05:00.200Z] [WARN] Something\n    at foo (bar.js:1)\n    at baz\n\
        [2024-01-31T09:05:01.000Z] [ERROR] Boom [not a level] here\n";

    #[test]
    fn parses_lines() {
        let line = parse_line("[2024-01-31T09:05:00.123Z] [INFO] Hello [x] y").unwrap();
        assert_eq!(line.timestamp, "2024-01-31T09:05:00.123Z");
        assert_eq!(line.level, "info");
        assert_eq!(line.content, "Hello [x] y");
        assert_eq!(
            parse_line("[2024-01-31T09:05:00.123Z] [DEBUG] ")
                .unwrap()
                .content,
            ""
        );

        for bad in [
            "",
            "plain text",
            "[2024-01-31 09:05:00.123Z] [INFO] x",
            "[2024-01-31T09:05:00Z] [INFO] x",
            "[2024-01-31T09:05:00.123Z] [info] x",
            "[2024-01-31T09:05:00.123Z] [INFO]x",
            "[2024-01-31T09:05:00.123Z] INFO x",
            " [2024-01-31T09:05:00.123Z] [INFO] x",
            "[２０２４-01-31T09:05:00.123Z] [INFO] x",
        ] {
            assert_eq!(parse_line(bad), None, "{bad}");
        }
    }

    #[test]
    fn continuation_lines_join_the_entry_before() {
        let lines = parse_log(SAMPLE);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1].level, "warn");
        assert_eq!(
            lines[1].content,
            "Something\n    at foo (bar.js:1)\n    at baz"
        );
        assert_eq!(lines[2].content, "Boom [not a level] here");
        // Text before the first entry has nothing to attach to.
        assert_eq!(parse_log("garbage\nmore").len(), 0);
        assert_eq!(parse_log("").len(), 0);
        // Windows line ends do not leak into the content.
        let lines = parse_log(
            "[2024-01-31T09:05:00.123Z] [INFO] a\r\n[2024-01-31T09:05:00.123Z] [INFO] b\r\n",
        );
        assert_eq!(lines[0].content, "a");
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn live_lines_are_appended_and_bounded() {
        let mut lines = parse_log(SAMPLE);
        append_live(&mut lines, "[2024-01-31T09:06:00.000Z] [INFO] live\n", 100);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[3].content, "live");
        append_live(&mut lines, "continued", 100);
        assert_eq!(lines[3].content, "live\ncontinued");
        let dropped = append_live(&mut lines, "[2024-01-31T09:06:01.000Z] [INFO] a\nb", 2);
        assert_eq!(dropped, 3);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].content, "a\nb");
        assert_eq!(lines[0].content, "live\ncontinued");
    }

    #[test]
    fn filter_matches_level_or_content() {
        let lines = parse_log(SAMPLE);
        let shown = |f: &str| lines.iter().filter(|l| matches_filter(l, f)).count();
        assert_eq!(shown(""), 3);
        assert_eq!(shown("WARN"), 1);
        assert_eq!(shown("configuration"), 1);
        assert_eq!(shown("BAR.JS"), 1);
        assert_eq!(shown("o"), 3);
        assert_eq!(shown("nothing like this"), 0);
        // Not the timestamp.
        assert_eq!(shown("2024"), 0);
    }

    #[test]
    fn colours_and_scroll() {
        assert_eq!(level_color("error"), Some("var(--c-red)"));
        assert_eq!(level_color("fatal"), None);
        assert!(is_scrolled_to_bottom(1000.0, 600.0, 400.0));
        assert!(is_scrolled_to_bottom(1000.0, 599.5, 400.0));
        assert!(!is_scrolled_to_bottom(1000.0, 500.0, 400.0));
        assert!(is_scrolled_to_bottom(300.0, 0.0, 300.0));
    }
}
