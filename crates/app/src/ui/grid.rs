use std::sync::{Mutex, OnceLock};

use rune::{
    Color, Cursor, Drag, El, Family, Key, KeyEvent, Phase, Span, TextStyle, Tx, WheelEvent, col,
    el, rich, row, text,
};
use rune_kit::Kit;
use session::{PaneNode, SplitDir, layout_panes, update_split_ratio};
use term::{CellPos, Rgb8, ViewSelection};

use crate::State;

fn intern_family(list: &str) -> Family {
    static CACHE: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.iter().copied().find(|s| *s == list) {
        return Family::Named(existing);
    }
    let leaked: &'static str = Box::leak(list.to_string().into_boxed_str());
    guard.push(leaked);
    Family::Named(leaked)
}

pub fn term_font(s: &State) -> TextStyle {
    let size = s.settings.theme.font_size.clamp(8.0, 32.0);
    let family = s.settings.theme.font_family.trim();
    let fallback = s.settings.theme.font_fallback.trim();
    let list = if family.is_empty() && fallback.is_empty() {
        "Consolas, Cascadia Mono, Lucida Console".to_string()
    } else if fallback.is_empty() {
        family.to_string()
    } else if family.is_empty() {
        fallback.to_string()
    } else {
        format!("{family}, {fallback}")
    };
    let mut style = TextStyle::new(size, 450.0)
        .lh((size * 1.3).round())
        .family(intern_family(&list));
    if !s.settings.theme.ligatures {
        style = style.features("'liga' 0, 'calt' 0");
    }
    style
}

pub fn cell_size(font_size: f32) -> (f32, f32) {
    let size = font_size.clamp(8.0, 32.0);
    // Consolas / Cascadia advance is close to 0.6em; layout and hit-testing share this.
    (size * 0.6, (size * 1.3).round())
}

pub fn pane_layout(k: &Kit, s: &State, root: &PaneNode) -> El {
    let areas = layout_panes(root);
    let find_hits = if s.find_open {
        match crate::ui::find::collect_hits(s) {
            crate::ui::find::HitSet::Hits(h) => h,
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let _ = areas;
    render_node(k, s, root, &find_hits)
}

fn render_node(
    k: &Kit,
    s: &State,
    node: &PaneNode,
    find_hits: &[crate::ui::find::PaneHit],
) -> El {
    match node {
        PaneNode::Leaf { pane_id, .. } => terminal_pane(k, s, pane_id, find_hits),
        PaneNode::Split {
            dir,
            ratio,
            first,
            second,
            id,
            ..
        } => {
            let grow_first = (*ratio as f32).clamp(0.1, 0.9);
            let grow_second = 1.0 - grow_first;
            let split_id = id.clone();
            let split_id_layout = id.clone();
            let vertical = matches!(dir, SplitDir::Vertical);
            let divider = {
                let split_id = split_id.clone();
                let handle = if vertical {
                    el().w(5.0)
                        .h_full()
                        .fill(k.c.border_muted)
                        .cursor(Cursor::ResizeEw)
                } else {
                    el().w_full()
                        .h(5.0)
                        .fill(k.c.border_muted)
                        .cursor(Cursor::ResizeNs)
                };
                handle.key(format!("split-{id}-div")).hit().on_drag(
                    move |st: &mut State, drag: &mut Drag, _tx: &mut Tx| {
                        split_drag(st, &split_id, vertical, drag);
                    },
                )
            };
            let body = match dir {
                SplitDir::Vertical => row()
                    .key(format!("split-{id}"))
                    .w_full()
                    .h_full()
                    .child(
                        el().key(format!("split-{id}-a"))
                            .h_full()
                            .grow(grow_first)
                            .min_w(40.0)
                            .child(render_node(k, s, first, find_hits)),
                    )
                    .child(divider)
                    .child(
                        el().key(format!("split-{id}-b"))
                            .h_full()
                            .grow(grow_second)
                            .min_w(40.0)
                            .child(render_node(k, s, second, find_hits)),
                    ),
                SplitDir::Horizontal => col()
                    .key(format!("split-{id}"))
                    .w_full()
                    .h_full()
                    .child(
                        el().key(format!("split-{id}-a"))
                            .w_full()
                            .grow(grow_first)
                            .min_h(40.0)
                            .child(render_node(k, s, first, find_hits)),
                    )
                    .child(divider)
                    .child(
                        el().key(format!("split-{id}-b"))
                            .w_full()
                            .grow(grow_second)
                            .min_h(40.0)
                            .child(render_node(k, s, second, find_hits)),
                    ),
            };
            body.on_layout(move |st: &mut State, rect: [f32; 4]| {
                st.split_sizes
                    .insert(split_id_layout.clone(), (rect[2], rect[3]));
            })
        }
    }
}

fn split_drag(st: &mut State, split_id: &str, vertical: bool, drag: &Drag) {
    match drag.phase {
        Phase::Down => {
            let ratio = current_ratio(st, split_id).unwrap_or(0.5);
            st.split_drag = Some(crate::SplitDrag {
                split_id: split_id.to_string(),
                start_ratio: ratio,
                vertical,
            });
        }
        Phase::Move | Phase::Up => {
            let Some(active) = st.split_drag.clone() else {
                return;
            };
            if active.split_id != split_id {
                return;
            }
            let (w, h) = st
                .split_sizes
                .get(split_id)
                .copied()
                .unwrap_or((drag.w.max(1.0), drag.h.max(1.0)));
            let span = if active.vertical { w } else { h }.max(1.0);
            let delta = if active.vertical { drag.dx } else { drag.dy };
            let next = (active.start_ratio + f64::from(delta / span)).clamp(0.1, 0.9);
            if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                tab.root = update_split_ratio(tab.root.clone(), split_id, next);
            }
            if matches!(drag.phase, Phase::Up) {
                st.split_drag = None;
                st.persist_session();
            }
        }
    }
}

fn current_ratio(st: &State, split_id: &str) -> Option<f64> {
    fn walk(node: &PaneNode, split_id: &str) -> Option<f64> {
        match node {
            PaneNode::Leaf { .. } => None,
            PaneNode::Split {
                id,
                ratio,
                first,
                second,
                ..
            } => {
                if id == split_id {
                    Some(*ratio)
                } else {
                    walk(first, split_id).or_else(|| walk(second, split_id))
                }
            }
        }
    }
    st.tabs
        .get(st.active_tab)
        .and_then(|t| walk(&t.root, split_id))
}

fn terminal_pane(k: &Kit, s: &State, pane_id: &str, find_hits: &[crate::ui::find::PaneHit]) -> El {
    let focused = s.focused_pane_id().as_deref() == Some(pane_id);
    let bg = Color::srgb(parse_hex(&s.settings.theme.bg).unwrap_or(0x1e1e1e));
    let fg = Color::srgb(parse_hex(&s.settings.theme.fg).unwrap_or(0xcccccc));
    let font = term_font(s);
    let (cell_w, cell_h) = cell_size(s.settings.theme.font_size);
    let border = if focused {
        k.c.bg_accent
    } else {
        k.c.border_muted.alpha(0.0)
    };

    let pid = pane_id.to_string();
    let pid_focus = pane_id.to_string();
    let pid_layout = pane_id.to_string();
    let pid_wheel = pane_id.to_string();
    let pid_drag = pane_id.to_string();
    let pid_paste = pane_id.to_string();
    let pid_menu = pane_id.to_string();
    let label = if focused {
        format!("Terminal pane {pane_id} (focused)")
    } else {
        format!("Terminal pane {pane_id}")
    };

    let mut grid = col()
        .key(format!("pane-{pane_id}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(bg)
        .border(1.0, border)
        .focusable(true)
        .label(label)
        .hit()
        .cursor(Cursor::Text)
        .clip_y()
        .on_mount({
            let pid_mount = pane_id.to_string();
            move |st: &mut State, tx: &mut Tx| {
                if st.focused_pane_id().as_deref() == Some(pid_mount.as_str()) {
                    tx.focus(format!("pane-{pid_mount}"), false);
                    st.pane_focus_pending = false;
                }
            }
        })
        .on_layout(move |st: &mut State, rect: [f32; 4]| {
            let w = rect[2].max(0.0);
            let h = rect[3].max(0.0);
            st.pane_pixels.insert(pid_layout.clone(), (w, h));
            st.apply_pane_sizes();
        })
        .on_press(move |st: &mut State| {
            st.focus_pane(pid_focus.clone());
            st.term_menu = None;
        })
        .on_key(move |st: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            st.focus_pane(pid.clone());
            handle_term_key(st, &pid, ev, tx)
        })
        .on_paste(move |st: &mut State, text: &str, _tx: &mut Tx| {
            paste_into(st, &pid_paste, text);
        })
        .on_wheel(move |st: &mut State, ev: WheelEvent, _tx: &mut Tx| {
            let Some(handle) = st.hub.get(&pid_wheel) else {
                return false;
            };
            let lines = if ev.notch {
                if ev.dy > 0.0 { 3 } else { -3 }
            } else {
                let (_, ch) = cell_size(st.settings.theme.font_size);
                (ev.dy / ch.max(1.0)).round() as i32
            };
            // Positive dy moves content down and should reveal older scrollback.
            if lines != 0 {
                handle.scroll_lines(lines);
            }
            true
        })
        .on_drag(move |st: &mut State, drag: &mut Drag, tx: &mut Tx| {
            handle_drag(st, &pid_drag, drag, tx);
        })
        .on_secondary_press_local(move |st: &mut State, p, _tx: &mut Tx| {
            st.focus_pane(pid_menu.clone());
            st.term_menu = Some(crate::TermMenu {
                pane_id: pid_menu.clone(),
                x: p.x,
                y: p.y,
            });
        });

    if let Some(handle) = s.hub.get(pane_id) {
        let snap = handle.snapshot();
        let sel_bg = Color::srgb(0x264f78);
        for (i, line) in snap.lines.iter().enumerate() {
            let mut spans = runs_to_spans(&line.runs, &line.text, fg);
            if let Some(sel) = snap.selection {
                spans = overlay_selection(spans, &line.text, sel, i, sel_bg);
            }
            if s.find_open {
                let marks = crate::ui::find::hits_on_row(s, find_hits, pane_id, i);
                spans = overlay_find_spans(spans, &line.text, &marks);
            }
            let row_el = if spans.is_empty() {
                text(if line.text.is_empty() {
                    " ".to_string()
                } else {
                    line.text.clone()
                })
                .font(font)
                .color(fg)
                .h(cell_h)
                .key(format!("pane-{pane_id}-row-{i}"))
            } else {
                rich(
                    if line.text.is_empty() {
                        " ".to_string()
                    } else {
                        line.text.clone()
                    },
                    spans,
                )
                .font(font)
                .color(fg)
                .h(cell_h)
                .key(format!("pane-{pane_id}-row-{i}"))
            };
            grid = grid.child(row_el);
        }

        if focused
            && s.cursor_blink_on
            && let Some((cy, cx)) = snap.cursor
        {
            let cursor_color =
                Color::srgb(parse_hex(&s.settings.terminal.cursor_color).unwrap_or(0x06d700));
            let bar = s.settings.terminal.cursor_style.eq_ignore_ascii_case("bar");
            let cursor = el()
                .key(format!("pane-{pane_id}-cursor"))
                .absolute(cx as f32 * cell_w, cy as f32 * cell_h)
                .w(if bar { 2.0 } else { cell_w })
                .h(cell_h)
                .fill(if bar {
                    cursor_color
                } else {
                    cursor_color.alpha(0.55)
                });
            grid = grid.child(cursor);
        }

        if s.settings.terminal.scrollbar && snap.history_size > 0 {
            let track_h = (snap.rows as f32 * cell_h).max(1.0);
            let total = (snap.history_size + snap.rows) as f32;
            let thumb_h = (track_h * snap.rows as f32 / total).max(12.0);
            let max_off = snap.history_size.max(1) as f32;
            let travel = (track_h - thumb_h).max(0.0);
            let top = travel * (1.0 - snap.display_offset as f32 / max_off);
            grid = grid.child(
                el().key(format!("pane-{pane_id}-scroll"))
                    .absolute((snap.cols as f32 * cell_w - 6.0).max(0.0), top)
                    .w(4.0)
                    .h(thumb_h)
                    .fill(fg.alpha(0.35)),
            );
        }
    } else {
        grid = grid.child(
            text("(no shell)")
                .font(font)
                .color(k.c.text_muted)
                .key(format!("pane-{pane_id}-empty")),
        );
    }

    if let Some(menu) = &s.term_menu
        && menu.pane_id == pane_id
    {
        grid = grid.child(context_menu(k, pane_id, menu.x, menu.y));
    }

    grid
}

fn context_menu(k: &Kit, pane_id: &str, x: f32, y: f32) -> El {
    let pid_copy = pane_id.to_string();
    let pid_paste = pane_id.to_string();
    let pid_all = pane_id.to_string();
    col()
        .key(format!("pane-{pane_id}-menu"))
        .absolute(x, y)
        .w(140.0)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_muted)
        .child(menu_item(k, "Copy", move |st, tx| {
            if let Some(text) = st.hub.get(&pid_copy).and_then(|h| h.selected_text()) {
                tx.copy(text);
            }
            st.term_menu = None;
        }))
        .child(menu_item(k, "Paste", move |st, tx| {
            st.focus_pane(pid_paste.clone());
            tx.request_paste();
            st.term_menu = None;
        }))
        .child(menu_item(k, "Select all", move |st, _tx| {
            if let Some(handle) = st.hub.get(&pid_all) {
                handle.select_all_visible();
            }
            st.term_menu = None;
        }))
}

fn menu_item(k: &Kit, label: &str, action: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    text(label.to_string())
        .font(TextStyle::new(12.0, 440.0).lh(18.0))
        .color(k.c.text_base)
        .key(format!("term-menu-{label}"))
        .hit()
        .on_press(action)
}

fn handle_drag(st: &mut State, pane_id: &str, drag: &Drag, tx: &mut Tx) {
    st.focus_pane(pane_id.to_string());
    let Some(handle) = st.hub.get(pane_id) else {
        return;
    };
    let (cw, ch) = cell_size(st.settings.theme.font_size);
    let snap = handle.snapshot();
    let cell = |x: f32, y: f32| -> CellPos {
        let col = ((x / cw.max(1.0)).floor() as usize).min(snap.cols.saturating_sub(1));
        let row = ((y / ch.max(1.0)).floor() as usize).min(snap.rows.saturating_sub(1));
        CellPos { row, col }
    };
    match drag.phase {
        Phase::Down => {
            let pos = cell(drag.x, drag.y);
            if drag.clicks >= 3 {
                handle.select_line(pos.row);
            } else if drag.clicks == 2 {
                handle.select_word(pos.row, pos.col);
            } else {
                handle.clear_selection();
                handle.set_selection(pos, pos);
            }
        }
        Phase::Move => {
            let start = cell(drag.start_x, drag.start_y);
            let now = cell(drag.x, drag.y);
            handle.set_selection(start, now);
        }
        Phase::Up => {
            if drag.cancelled() {
                handle.clear_selection();
                return;
            }
            if st.settings.terminal.copy_on_select
                && let Some(text) = handle.selected_text()
            {
                tx.copy(text);
            }
        }
    }
}

pub(crate) fn paste_into(st: &mut State, pane_id: &str, text: &str) {
    let Some(handle) = st.hub.get(pane_id) else {
        return;
    };
    handle.scroll_to_bottom();
    let plain = text.replace("\r\n", "\n").replace('\r', "\n");
    if handle.bracketed_paste() {
        let mut bytes = b"\x1b[200~".to_vec();
        bytes.extend(plain.replace('\n', "\r").as_bytes());
        bytes.extend(b"\x1b[201~");
        let _ = handle.write(&bytes);
    } else {
        let _ = handle.write(plain.replace('\n', "\r").as_bytes());
    }
}

fn find_bg() -> Color {
    Color::srgb(0x5a4a12)
}
fn find_current_bg() -> Color {
    Color::srgb(0xc9a227)
}

fn char_range_to_bytes(text: &str, start: usize, end: usize) -> (usize, usize) {
    let mut bytes = [0usize; 2];
    let mut i = 0usize;
    for (b, _) in text.char_indices() {
        if i == start {
            bytes[0] = b;
        }
        if i == end {
            bytes[1] = b;
            return (bytes[0], bytes[1]);
        }
        i += 1;
    }
    if i == start {
        bytes[0] = text.len();
    }
    if bytes[1] == 0 && end >= i {
        bytes[1] = text.len();
    }
    (bytes[0], bytes[1].max(bytes[0]))
}

fn overlay_find_spans(
    mut spans: Vec<Span>,
    text: &str,
    marks: &[(usize, usize, bool)],
) -> Vec<Span> {
    for &(start, end, current) in marks {
        let (b0, b1) = char_range_to_bytes(text, start, end);
        if b0 >= b1 {
            continue;
        }
        let bg = if current {
            find_current_bg()
        } else {
            find_bg()
        };
        spans.push(Span::new(b0, b1).bg(bg, 0.0));
    }
    spans
}

fn overlay_selection(
    mut spans: Vec<Span>,
    text: &str,
    sel: ViewSelection,
    row: usize,
    bg: Color,
) -> Vec<Span> {
    if row < sel.start_row || row > sel.end_row {
        return spans;
    }
    let len = text.chars().count();
    let start = if row == sel.start_row {
        sel.start_col
    } else {
        0
    };
    let end = if row == sel.end_row {
        sel.end_col.saturating_add(1)
    } else {
        len
    };
    let (b0, b1) = char_range_to_bytes(text, start.min(len), end.min(len));
    if b0 < b1 {
        spans.push(Span::new(b0, b1).bg(bg, 0.0));
    }
    spans
}

fn runs_to_spans(runs: &[term::ColorRun], text: &str, default_fg: Color) -> Vec<Span> {
    runs.iter()
        .filter_map(|r| {
            let (start, end) = char_range_to_bytes(text, r.start, r.end);
            if start >= end {
                return None;
            }
            let mut span = Span::new(start, end).color(rgb_to_color(r.fg));
            if let Some(bg) = r.bg {
                span = span.bg(rgb_to_color(bg), 0.0);
            } else if rgb_to_color(r.fg) == default_fg {
                return None;
            }
            Some(span)
        })
        .collect()
}

fn rgb_to_color(c: Rgb8) -> Color {
    Color::srgb(c.to_srgb_u32())
}

fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

fn chrome_owns_key(ev: &KeyEvent) -> bool {
    if ev.mods.cmd
        && ev.mods.shift
        && !ev.mods.alt
        && matches!(
            ev.key,
            Key::Command('p')
                | Key::Command('f')
                | Key::Command('t')
                | Key::Command('w')
                | Key::Command('o')
        )
    {
        return true;
    }
    if ev.mods.cmd
        && !ev.mods.shift
        && !ev.mods.alt
        && (matches!(&ev.key, Key::Text(t) if t == ",") || matches!(ev.key, Key::Command(',')))
    {
        return true;
    }
    if ev.mods.shift
        && ev.mods.alt
        && !ev.mods.cmd
        && let Key::Text(t) = &ev.key
    {
        let c = t.to_ascii_lowercase();
        if c == "d" || c == "v" || c == "c" {
            return true;
        }
    }
    false
}

fn handle_term_key(st: &mut State, pane_id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if chrome_owns_key(ev) {
        return false;
    }
    if matches!(ev.key, Key::Command('f')) && ev.mods.cmd && ev.mods.shift && !ev.mods.alt {
        st.open_find();
        return true;
    }
    if crate::ui::find::find_keys(st, ev, tx) {
        return true;
    }
    let Some(handle) = st.hub.get(pane_id) else {
        return false;
    };

    if ev.mods.shift && matches!(ev.key, Key::PageUp) {
        handle.scroll_page(true);
        return true;
    }
    if ev.mods.shift && matches!(ev.key, Key::PageDown) {
        handle.scroll_page(false);
        return true;
    }

    // Windows Terminal copy: Ctrl+C copies with selection, else sends ^C.
    if matches!(ev.key, Key::Command('c')) && ev.mods.cmd && !ev.mods.shift {
        if let Some(sel) = handle.selected_text() {
            tx.copy(sel);
            handle.clear_selection();
            return true;
        }
        handle.scroll_to_bottom();
        let _ = handle.write(b"\x03");
        return true;
    }

    if matches!(ev.key, Key::Command('v')) && ev.mods.cmd && !ev.mods.alt {
        // Root `on_paste` writes the clipboard into the focused pane. Consuming the
        // chord here would stop that delivery.
        let _ = tx;
        return false;
    }

    let bytes = key_to_bytes(ev);
    if bytes.is_empty() {
        return false;
    }
    handle.scroll_to_bottom();
    let _ = handle.write(&bytes);
    true
}

pub fn key_to_bytes(ev: &KeyEvent) -> Vec<u8> {
    if let Key::Command(c) = ev.key
        && ev.mods.cmd
        && !ev.mods.alt
    {
        let ch = c.to_ascii_lowercase();
        if ch.is_ascii_alphabetic() {
            return vec![(ch as u8) & 0x1f];
        }
    }
    let mut bytes = match &ev.key {
        Key::Text(s) => s.as_bytes().to_vec(),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => b"\x7f".to_vec(),
        Key::Tab if ev.mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::Escape => b"\x1b".to_vec(),
        Key::Up => b"\x1b[A".to_vec(),
        Key::Down => b"\x1b[B".to_vec(),
        Key::Right => b"\x1b[C".to_vec(),
        Key::Left => b"\x1b[D".to_vec(),
        Key::Home => b"\x1b[H".to_vec(),
        Key::End => b"\x1b[F".to_vec(),
        Key::Delete => b"\x1b[3~".to_vec(),
        Key::PageUp => b"\x1b[5~".to_vec(),
        Key::PageDown => b"\x1b[6~".to_vec(),
        _ => Vec::new(),
    };
    if ev.mods.alt && !bytes.is_empty() && !matches!(ev.key, Key::Command(_)) {
        let mut prefixed = vec![0x1b];
        prefixed.append(&mut bytes);
        return prefixed;
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn ev(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn control_letters_reach_the_shell() {
        let mods = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert_eq!(key_to_bytes(&ev(Key::Command('l'), mods)), vec![0x0c]);
        assert_eq!(key_to_bytes(&ev(Key::Command('g'), mods)), vec![0x07]);
        assert_eq!(key_to_bytes(&ev(Key::Command('p'), mods)), vec![0x10]);
        assert_eq!(key_to_bytes(&ev(Key::Tab, Mods::NONE)), vec![b'\t']);
    }

    #[test]
    fn chrome_chords_are_not_shell_bytes() {
        let split = Mods {
            alt: true,
            shift: true,
            ..Mods::NONE
        };
        assert!(chrome_owns_key(&ev(Key::Text("d".into()), split)));
        assert!(chrome_owns_key(&ev(
            Key::Command('t'),
            Mods {
                cmd: true,
                ctrl: true,
                shift: true,
                ..Mods::NONE
            }
        )));
        assert!(!chrome_owns_key(&ev(Key::Command('l'), {
            Mods {
                cmd: true,
                ctrl: true,
                ..Mods::NONE
            }
        })));
        assert!(!chrome_owns_key(&ev(Key::Tab, Mods::NONE)));
    }
}
