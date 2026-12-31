//! Find-in-terminal bar (Ctrl+Shift+F), matching the Electron SearchBar.

use rune::{El, Key, KeyEvent, Tx, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use session::collect_leaves;
use term::{FindError, FindOpts, find_in_lines};

use super::{CAPTION, FIND_BAR_H, ROW_PX};
use crate::State;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneHit {
    pub pane_id: String,
    pub row: usize,
    pub start: usize,
    pub end: usize,
}

pub enum HitSet {
    Empty,
    InvalidRegex,
    Hits(Vec<PaneHit>),
}

pub fn collect_hits(s: &State) -> HitSet {
    if !s.find_open {
        return HitSet::Empty;
    }
    let needle = s.find_query.text.as_str();
    if needle.is_empty() {
        return HitSet::Empty;
    }
    let Some(tab) = s.tabs.get(s.active_tab) else {
        return HitSet::Empty;
    };
    let opts = FindOpts {
        case_sensitive: s.find_case,
        regex: s.find_regex,
    };
    let mut out = Vec::new();
    for leaf in collect_leaves(&tab.root) {
        let session::PaneNode::Leaf { pane_id, .. } = leaf else {
            continue;
        };
        let Some(handle) = s.hub.get(pane_id) else {
            continue;
        };
        let snap = handle.snapshot();
        let lines: Vec<&str> = snap.lines.iter().map(|l| l.text.as_str()).collect();
        match find_in_lines(&lines, needle, opts) {
            Ok(hits) => {
                for h in hits {
                    out.push(PaneHit {
                        pane_id: pane_id.clone(),
                        row: h.row,
                        start: h.start,
                        end: h.end,
                    });
                }
            }
            Err(FindError::InvalidRegex) => return HitSet::InvalidRegex,
        }
    }
    if out.is_empty() {
        HitSet::Empty
    } else {
        HitSet::Hits(out)
    }
}

pub fn current_match<'a>(s: &State, hits: &'a [PaneHit]) -> Option<&'a PaneHit> {
    let pane = current_pane_id(s);
    let pane_hits: Vec<&PaneHit> = hits.iter().filter(|h| h.pane_id == pane).collect();
    if pane_hits.is_empty() {
        return None;
    }
    pane_hits.get(s.find_match_i % pane_hits.len()).copied()
}

pub fn hits_on_row(
    s: &State,
    hits: &[PaneHit],
    pane_id: &str,
    row: usize,
) -> Vec<(usize, usize, bool)> {
    let cur = current_match(s, hits);
    hits.iter()
        .filter(|h| h.pane_id == pane_id && h.row == row)
        .map(|h| {
            let is_cur = cur.is_some_and(|c| {
                c.pane_id == h.pane_id && c.row == h.row && c.start == h.start && c.end == h.end
            });
            (h.start, h.end, is_cur)
        })
        .collect()
}

/// Amber ranges for the landed prompt-mark block on one visible row.
/// Find highlights take priority; this is only used when Find is closed.
pub fn mark_highlights_on_row(
    s: &State,
    pane_id: &str,
    row: usize,
    snap: &term::VisibleSnapshot,
) -> Vec<(usize, usize, bool)> {
    let Some(&anchor_line) = s.current_mark.get(pane_id) else {
        return Vec::new();
    };
    let Some(handle) = s.hub.get(pane_id) else {
        return Vec::new();
    };
    let marks = handle.prompt_marks();
    let Some(anchor) = marks
        .iter()
        .find(|m| m.kind.is_anchor() && m.line == anchor_line)
    else {
        return Vec::new();
    };
    let next_anchor = marks
        .iter()
        .filter(|m| m.kind.is_anchor() && m.line > anchor.line)
        .map(|m| m.line)
        .min();
    let finished = marks.iter().find(|m| {
        m.kind == term::MarkKind::Finished
            && m.line >= anchor.line
            && next_anchor.is_none_or(|n| m.line < n)
    });
    let end_exclusive = if let Some(done) = finished {
        done.line + 1
    } else if let Some(next) = next_anchor {
        next
    } else {
        anchor.line + 1
    };
    let abs = snap.history_size as i64 - snap.display_offset as i64 + row as i64;
    if abs < anchor.line || abs >= end_exclusive {
        return Vec::new();
    }
    let Some(line) = snap.lines.get(row) else {
        return Vec::new();
    };
    let start = if abs == anchor.line { anchor.col } else { 0 };
    let end = line.text.chars().count().max(start);
    if start >= end && line.text.is_empty() {
        // Paint at least the prompt cell so an empty prompt line still shows.
        return vec![(start, start + 1, true)];
    }
    if start >= end {
        return Vec::new();
    }
    vec![(start, end, true)]
}

fn current_pane_id(s: &State) -> String {
    s.find_pane_id
        .clone()
        .or_else(|| s.focused_pane_id())
        .unwrap_or_default()
}

fn pane_ids(s: &State) -> Vec<String> {
    let Some(tab) = s.tabs.get(s.active_tab) else {
        return Vec::new();
    };
    collect_leaves(&tab.root)
        .into_iter()
        .filter_map(|n| match n {
            session::PaneNode::Leaf { pane_id, .. } => Some(pane_id.clone()),
            _ => None,
        })
        .collect()
}

pub fn mount(s: &State, k: &Kit) -> Option<El> {
    if !s.find_open {
        return None;
    }
    let set = collect_hits(s);
    let ids = pane_ids(s);
    let pane = current_pane_id(s);
    let pane_i = ids.iter().position(|p| p == &pane).unwrap_or(0);
    let multi = ids.len() > 1;

    let (counter, panes_with_hits) = match &set {
        HitSet::InvalidRegex => ("bad regex".to_string(), 0usize),
        HitSet::Empty if s.find_query.text.is_empty() => ("–".to_string(), 0),
        HitSet::Empty => ("0/0".to_string(), 0),
        HitSet::Hits(hits) => {
            let pane_hits: Vec<_> = hits.iter().filter(|h| h.pane_id == pane).collect();
            let n = pane_hits.len();
            let i = if n == 0 { 0 } else { (s.find_match_i % n) + 1 };
            let panes = {
                let mut seen = Vec::new();
                for h in hits {
                    if !seen.contains(&h.pane_id) {
                        seen.push(h.pane_id.clone());
                    }
                }
                seen.len()
            };
            (
                if n == 0 {
                    "0/0".into()
                } else {
                    format!("{i}/{n}")
                },
                panes,
            )
        }
    };

    let pane_counter = if multi {
        if s.find_query.text.is_empty() {
            format!("{}/{}", pane_i + 1, ids.len())
        } else {
            let hits_word = if panes_with_hits == 1 { "hit" } else { "hits" };
            format!(
                "{}/{} · {panes_with_hits} {hits_word}",
                pane_i + 1,
                ids.len()
            )
        }
    } else {
        String::new()
    };

    let placeholder = if multi {
        "Find in all panes"
    } else {
        "Find in terminal"
    };

    let query = TextInput::new(&s.find_query)
        .label("Find in terminal")
        .placeholder(placeholder)
        .width(None)
        .on_edit(|st: &mut State| {
            st.find_match_i = 0;
            &mut st.find_query
        })
        .build(k)
        .key("find-query")
        .grow(1.0);

    let aa_on = s.find_case;
    let rx_on = s.find_regex;

    let mut bar = row()
        .key("find-bar")
        .w_full()
        .h(FIND_BAR_H)
        .px(ROW_PX)
        .gap(6.0)
        .center_y()
        .fill(k.c.bg_deep)
        .focusable(true)
        .label("Find in terminal")
        .on_key(find_keys)
        .child(query);

    if !pane_counter.is_empty() {
        bar = bar.child(
            text(pane_counter)
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("find-pane-count"),
        );
    }

    bar = bar
        .child(
            text(counter)
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("find-count"),
        )
        .child(
            Button::new("↑")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.find_step(-1))
                .build(k)
                .key("find-prev")
                .label("Previous match"),
        )
        .child(
            Button::new("↓")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.find_step(1))
                .build(k)
                .key("find-next")
                .label("Next match"),
        );

    if multi {
        bar = bar
            .child(
                Button::new("‹")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.find_jump_pane(-1))
                    .build(k)
                    .key("find-pane-prev")
                    .label("Previous pane with matches"),
            )
            .child(
                Button::new("›")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.find_jump_pane(1))
                    .build(k)
                    .key("find-pane-next")
                    .label("Next pane with matches"),
            );
    }

    let aa_variant = if aa_on {
        ButtonVariant::Contrast
    } else {
        ButtonVariant::Ghost
    };
    let rx_variant = if rx_on {
        ButtonVariant::Contrast
    } else {
        ButtonVariant::Ghost
    };

    Some(
        bar.child(
            Button::new("Aa")
                .variant(aa_variant)
                .on_press(|st: &mut State| {
                    st.find_case = !st.find_case;
                    st.find_match_i = 0;
                })
                .build(k)
                .key("find-case")
                .label("Match case"),
        )
        .child(
            Button::new(".*")
                .variant(rx_variant)
                .on_press(|st: &mut State| {
                    st.find_regex = !st.find_regex;
                    st.find_match_i = 0;
                })
                .build(k)
                .key("find-regex")
                .label("Regular expression"),
        )
        .child(
            Button::new("×")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.close_find())
                .build(k)
                .key("find-close")
                .label("Close search"),
        ),
    )
}

pub fn find_keys(s: &mut State, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if !s.find_open {
        return false;
    }
    if matches!(ev.key, Key::Escape) {
        s.close_find();
        return true;
    }
    match ev.key {
        Key::Enter if ev.mods.alt => {
            s.find_jump_pane(if ev.mods.shift { -1 } else { 1 });
            true
        }
        Key::Enter => {
            s.find_step(if ev.mods.shift { -1 } else { 1 });
            true
        }
        _ => false,
    }
}
