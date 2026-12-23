//! Grid selection helpers (viewport cells).

use crate::rows::{ViewSelection, VisibleSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPos {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSelection {
    pub anchor: CellPos,
    pub focus: CellPos,
}

impl TermSelection {
    pub fn normalized(self) -> (CellPos, CellPos) {
        let a = self.anchor;
        let b = self.focus;
        if (a.row, a.col) <= (b.row, b.col) {
            (a, b)
        } else {
            (b, a)
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.focus
    }
}

pub fn view_selection(sel: TermSelection) -> Option<ViewSelection> {
    if sel.is_empty() {
        return None;
    }
    let (a, b) = sel.normalized();
    Some(ViewSelection {
        start_row: a.row,
        start_col: a.col,
        end_row: b.row,
        end_col: b.col,
    })
}

pub fn cell_in_selection(sel: ViewSelection, row: usize, col: usize) -> bool {
    let start = (sel.start_row, sel.start_col);
    let end = (sel.end_row, sel.end_col);
    let here = (row, col);
    here >= start && here <= end
}

pub fn selected_text(snap: &VisibleSnapshot, sel: TermSelection) -> String {
    if sel.is_empty() {
        return String::new();
    }
    let (a, b) = sel.normalized();
    let mut out = String::new();
    for row in a.row..=b.row {
        let Some(line) = snap.lines.get(row) else {
            continue;
        };
        let chars: Vec<char> = line.text.chars().collect();
        let start = if row == a.row { a.col } else { 0 };
        let end = if row == b.row {
            b.col.saturating_add(1)
        } else {
            chars.len()
        };
        let start = start.min(chars.len());
        let end = end.min(chars.len()).max(start);
        let piece: String = chars[start..end]
            .iter()
            .enumerate()
            .filter(|(i, _)| !line.spacers.get(start + *i).copied().unwrap_or(false))
            .map(|(_, ch)| *ch)
            .collect();
        if row > a.row {
            out.push('\n');
        }
        out.push_str(piece.trim_end());
    }
    out
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.' || ch == '/' || ch == '\\'
}

pub fn word_at(line: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let col = col.min(chars.len().saturating_sub(1));
    if !is_word(chars[col]) {
        return (col, col);
    }
    let mut start = col;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < chars.len() && is_word(chars[end + 1]) {
        end += 1;
    }
    (start, end)
}

pub fn line_bounds(line: &str) -> (usize, usize) {
    let len = line.chars().count();
    if len == 0 { (0, 0) } else { (0, len - 1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::VisibleRow;

    fn snap(lines: &[&str]) -> VisibleSnapshot {
        VisibleSnapshot {
            cols: 20,
            rows: lines.len(),
            lines: lines
                .iter()
                .map(|t| VisibleRow {
                    text: (*t).to_string(),
                    runs: Vec::new(),
                    spacers: vec![false; t.chars().count()],
                })
                .collect(),
            cursor: None,
            revision: 1,
            display_offset: 0,
            history_size: 0,
            selection: None,
        }
    }

    #[test]
    fn copies_multiline_selection() {
        let s = snap(&["hello world", "second"]);
        let sel = TermSelection {
            anchor: CellPos { row: 0, col: 6 },
            focus: CellPos { row: 1, col: 2 },
        };
        assert_eq!(selected_text(&s, sel), "world\nsec");
    }

    #[test]
    fn word_expands_to_token() {
        assert_eq!(word_at("git status -b", 5), (4, 9));
    }

    #[test]
    fn copy_skips_wide_char_spacer() {
        let mut s = snap(&["A😀 B"]);
        s.lines[0].spacers = vec![false, false, true, false, false];
        let sel = TermSelection {
            anchor: CellPos { row: 0, col: 0 },
            focus: CellPos { row: 0, col: 4 },
        };
        assert_eq!(selected_text(&s, sel), "A😀B");
    }
}
