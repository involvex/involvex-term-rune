//! OSC 133 / 633 A/B/C/D prompt-mark scanning.
//!
//! Positions are recorded by the pane after the bytes before each OSC have
//! been parsed, so the cursor sits on the prompt or command boundary.

/// Cap on stored marks per pane. Oldest entries are dropped first.
pub const MAX_PROMPT_MARKS: usize = 512;

/// Semantic kind of a shell-integration or manual mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// OSC 133/633 `A` — prompt start.
    Prompt,
    /// OSC 133/633 `B` — command input start.
    CommandStart,
    /// OSC 133/633 `C` — command output start.
    OutputStart,
    /// OSC 133/633 `D` — command finished.
    Finished,
    /// User-placed mark (`mark-prompt`).
    Manual,
}

impl MarkKind {
    /// Prompt and manual marks are jump targets.
    pub fn is_anchor(self) -> bool {
        matches!(self, Self::Prompt | Self::Manual)
    }
}

/// A mark bound to a scrollback-absolute line (`history_size + cursor.line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptMark {
    pub line: i64,
    pub col: usize,
    pub kind: MarkKind,
    pub exit_code: Option<i32>,
}

/// One complete OSC 133/633 A–D sequence located in a byte buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawMark {
    pub start: usize,
    pub end: usize,
    pub kind: MarkKind,
    pub exit_code: Option<i32>,
}

const OSC_START: &[u8] = b"\x1b]";
const PREFIX_133: &[u8] = b"133;";
const PREFIX_633: &[u8] = b"633;";

/// Scan `buf` for complete OSC 133/633 A/B/C/D sequences.
///
/// The second value is `Some(offset)` when an unterminated 133/633 OSC (or a
/// trailing prefix that could still become one) should be held for the next
/// chunk. Other OSCs are ignored here and must be fed through normally.
pub fn scan_marks(buf: &[u8]) -> (Vec<RawMark>, Option<usize>) {
    let mut marks = Vec::new();
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] != 0x1b || buf[i + 1] != b']' {
            i += 1;
            continue;
        }
        let body = i + OSC_START.len();
        let rest = &buf[body..];
        if rest.is_empty() || is_prefix_of(rest, PREFIX_133) || is_prefix_of(rest, PREFIX_633) {
            return (marks, Some(i));
        }
        if !(rest.starts_with(PREFIX_133) || rest.starts_with(PREFIX_633)) {
            i = body;
            continue;
        }
        match osc_end(buf, body) {
            Some(end) => {
                if let Some((kind, exit_code)) =
                    parse_mark_body(&buf[body..terminator_start(buf, body, end)])
                {
                    marks.push(RawMark {
                        start: i,
                        end,
                        kind,
                        exit_code,
                    });
                }
                i = end;
            }
            None => return (marks, Some(i)),
        }
    }
    if buf.last() == Some(&0x1b) {
        return (marks, Some(buf.len() - 1));
    }
    (marks, None)
}

fn is_prefix_of(rest: &[u8], full: &[u8]) -> bool {
    rest.len() < full.len() && full.starts_with(rest)
}

/// `end` is the index after BEL or ST. Returns the body end (start of terminator).
fn terminator_start(buf: &[u8], body: usize, end: usize) -> usize {
    if end >= body + 2 && buf.get(end - 2) == Some(&0x1b) && buf.get(end - 1) == Some(&b'\\') {
        end - 2
    } else {
        end.saturating_sub(1)
    }
}

fn osc_end(buf: &[u8], body: usize) -> Option<usize> {
    let mut i = body;
    while i < buf.len() {
        if buf[i] == 0x07 {
            return Some(i + 1);
        }
        if buf[i] == 0x1b && i + 1 < buf.len() && buf[i + 1] == b'\\' {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

fn parse_mark_body(body: &[u8]) -> Option<(MarkKind, Option<i32>)> {
    let mut parts = body.split(|b| *b == b';');
    let _family = parts.next()?;
    let letter = parts.next()?;
    if letter.len() != 1 {
        return None;
    }
    let kind = match letter[0] {
        b'A' => MarkKind::Prompt,
        b'B' => MarkKind::CommandStart,
        b'C' => MarkKind::OutputStart,
        b'D' => MarkKind::Finished,
        _ => return None,
    };
    let exit_code = if kind == MarkKind::Finished {
        parts.next().and_then(parse_exit_code)
    } else {
        None
    };
    Some((kind, exit_code))
}

fn parse_exit_code(raw: &[u8]) -> Option<i32> {
    if raw.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(raw).ok()?;
    text.parse::<i32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc133_abcd() {
        let data = b"\x1b]133;A\x07PS> \x1b]133;B\x07echo\x1b]133;C\x07out\x1b]133;D;0\x07";
        let (marks, pending) = scan_marks(data);
        assert_eq!(pending, None);
        assert_eq!(
            marks.iter().map(|m| m.kind).collect::<Vec<_>>(),
            vec![
                MarkKind::Prompt,
                MarkKind::CommandStart,
                MarkKind::OutputStart,
                MarkKind::Finished,
            ]
        );
        assert_eq!(marks[3].exit_code, Some(0));
    }

    #[test]
    fn osc633_d_exit_code() {
        let (marks, pending) = scan_marks(b"\x1b]633;D;2\x07");
        assert_eq!(pending, None);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].kind, MarkKind::Finished);
        assert_eq!(marks[0].exit_code, Some(2));
    }

    #[test]
    fn params_and_nonce_are_ignored() {
        let (marks, pending) = scan_marks(b"\x1b]633;A;aid=shell\x07");
        assert_eq!(pending, None);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].kind, MarkKind::Prompt);
        assert_eq!(marks[0].exit_code, None);
    }

    #[test]
    fn st_terminator() {
        let (marks, pending) = scan_marks(b"\x1b]133;A\x1b\\");
        assert_eq!(pending, None);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].kind, MarkKind::Prompt);
        assert_eq!(marks[0].end, b"\x1b]133;A\x1b\\".len());
    }

    #[test]
    fn unknown_letter_is_ignored() {
        let (marks, pending) = scan_marks(b"\x1b]133;E;hello\x07\x1b]633;P;Cwd=/tmp\x07");
        assert!(marks.is_empty(), "{marks:?}");
        assert_eq!(pending, None);
    }

    #[test]
    fn incomplete_tail_reports_start() {
        let data = b"keep\x1b]633;A";
        let (marks, pending) = scan_marks(data);
        assert!(marks.is_empty());
        assert_eq!(pending, Some(4));
    }

    #[test]
    fn empty_finished_param_has_no_exit_code() {
        let (marks, _) = scan_marks(b"\x1b]133;D\x07");
        assert_eq!(marks[0].exit_code, None);
        let (marks, _) = scan_marks(b"\x1b]133;D;\x07");
        assert_eq!(marks[0].exit_code, None);
    }
}
