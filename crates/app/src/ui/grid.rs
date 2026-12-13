use rune::{Color, El, Key, KeyEvent, Span, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::Kit;
use session::{PaneNode, SplitDir, layout_panes};
use term::Rgb8;

use crate::State;

fn term_font(size: f32) -> TextStyle {
    let size = size.clamp(8.0, 32.0);
    TextStyle::new(size, 450.0).lh((size * 1.3).round())
}

fn cell_size(font_size: f32) -> (f32, f32) {
    let size = font_size.clamp(8.0, 32.0);
    (size * 0.6, (size * 1.3).round())
}

pub fn pane_layout(k: &Kit, s: &State, root: &PaneNode) -> El {
    let areas = layout_panes(root);
    // Flat absolute-ish layout via nested splits for rune flex.
    render_node(k, s, root, &areas)
}

fn render_node(
    k: &Kit,
    s: &State,
    node: &PaneNode,
    _areas: &std::collections::HashMap<String, session::panes::GridArea>,
) -> El {
    match node {
        PaneNode::Leaf { pane_id, .. } => terminal_pane(k, s, pane_id),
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
            match dir {
                SplitDir::Vertical => row()
                    .key(format!("split-{id}"))
                    .w_full()
                    .h_full()
                    .child(
                        el().key(format!("split-{id}-a"))
                            .h_full()
                            .grow(grow_first)
                            .min_w(40.0)
                            .child(render_node(k, s, first, _areas)),
                    )
                    .child(el().w(1.0).h_full().fill(k.c.border_muted))
                    .child(
                        el().key(format!("split-{id}-b"))
                            .h_full()
                            .grow(grow_second)
                            .min_w(40.0)
                            .child(render_node(k, s, second, _areas)),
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
                            .child(render_node(k, s, first, _areas)),
                    )
                    .child(el().w_full().h(1.0).fill(k.c.border_muted))
                    .child(
                        el().key(format!("split-{id}-b"))
                            .w_full()
                            .grow(grow_second)
                            .min_h(40.0)
                            .child(render_node(k, s, second, _areas)),
                    ),
            }
        }
    }
}

fn terminal_pane(k: &Kit, s: &State, pane_id: &str) -> El {
    let focused = s.focused_pane_id().as_deref() == Some(pane_id);
    let bg = Color::srgb(parse_hex(&s.settings.theme.bg).unwrap_or(0x1e1e1e));
    let fg = Color::srgb(parse_hex(&s.settings.theme.fg).unwrap_or(0xcccccc));
    let font = term_font(s.settings.theme.font_size);
    let (cell_w, cell_h) = cell_size(s.settings.theme.font_size);
    let border = if focused {
        k.c.bg_accent
    } else {
        k.c.border_muted.alpha(0.0)
    };

    let pid = pane_id.to_string();
    let pid_focus = pane_id.to_string();
    let label = if focused {
        format!("Terminal pane {pane_id} (focused)")
    } else {
        format!("Terminal pane {pane_id}")
    };

    let pid_layout = pane_id.to_string();
    let mut body = col()
        .key(format!("pane-{pane_id}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(bg)
        .border(1.0, border)
        .focusable(true)
        .label(label)
        .hit()
        .on_layout(move |st: &mut State, rect: [f32; 4]| {
            let w = rect[2].max(0.0);
            let h = rect[3].max(0.0);
            let (cw, ch) = cell_size(st.settings.theme.font_size);
            let cols = ((w / cw).floor() as u16).max(1);
            let rows = ((h / ch).floor() as u16).max(1);
            if let Some(handle) = st.hub.get(&pid_layout) {
                let _ = handle.resize(cols, rows);
            }
        })
        .on_press(move |st: &mut State| {
            st.focus_pane(pid_focus.clone());
        })
        .on_key(move |st: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            st.focus_pane(pid.clone());
            handle_term_key(st, &pid, ev, tx)
        });

    let _ = (cell_w, cell_h);

    if let Some(handle) = s.hub.get(pane_id) {
        let snap = handle.snapshot();

        for (i, line) in snap.lines.iter().enumerate() {
            let spans = runs_to_spans(&line.runs, &line.text, fg);
            let row_el = if spans.is_empty() {
                text(line.text.clone())
                    .font(font)
                    .color(fg)
                    .key(format!("pane-{pane_id}-row-{i}"))
            } else {
                rich(line.text.clone(), spans)
                    .font(font)
                    .color(fg)
                    .key(format!("pane-{pane_id}-row-{i}"))
            };
            body = body.child(row_el);
        }

        if let Some((cy, cx)) = snap.cursor {
            let _ = (cy, cx); // cursor overlay via canvas_live in a later polish pass
        }
    } else {
        body = body.child(
            text("(no shell)")
                .font(font)
                .color(k.c.text_muted)
                .key(format!("pane-{pane_id}-empty")),
        );
    }

    body
}

fn runs_to_spans(runs: &[term::ColorRun], text: &str, default_fg: Color) -> Vec<Span> {
    let byte_len = text.len();
    runs.iter()
        .filter_map(|r| {
            let start = r.start.min(byte_len);
            let end = r.end.min(byte_len).max(start);
            if start >= end {
                return None;
            }
            // ColorRun indices are columns; for ASCII shells they match bytes.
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

fn handle_term_key(st: &mut State, pane_id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(handle) = st.hub.get(pane_id) else {
        return false;
    };

    // Windows Terminal copy: Ctrl+C copies with selection, else sends ^C.
    if matches!(ev.key, Key::Command('c')) && ev.mods.cmd {
        // Selection not yet wired — always send ^C for now when no selection buffer.
        if let Some(sel) = st.selection_text.take() {
            tx.copy(sel);
            return true;
        }
        let _ = handle.write(b"\x03");
        return true;
    }

    if matches!(ev.key, Key::Command('v')) && ev.mods.cmd {
        // Paste is delivered via on_paste; request clipboard.
        return false;
    }

    let bytes = key_to_bytes(ev);
    if bytes.is_empty() {
        return false;
    }
    let _ = handle.write(&bytes);
    true
}

fn key_to_bytes(ev: &KeyEvent) -> Vec<u8> {
    match &ev.key {
        Key::Text(s) => s.as_bytes().to_vec(),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => b"\x7f".to_vec(),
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
    }
}
