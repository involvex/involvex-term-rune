use std::sync::{Mutex, OnceLock};

use rune::{
    Color, Cursor, Drag, El, Family, Key, KeyEvent, Phase, TextDecoration, TextStyle, Tx,
    WheelEvent, col, el, row, text,
};
use rune_kit::Kit;
use session::{PaneNode, SplitDir, collect_leaves, layout_panes, update_split_ratio};
use term::{CellAttrs, CellPos, Rgb8, ThemeColors, ViewSelection};

use super::{
    CURSOR_FILL_ALPHA, CURSOR_HOLLOW_BORDER, DIVIDER_THICKNESS, FIND_BG, FIND_CURRENT_BG,
    MENU_BASE_H, MENU_ITEM, MENU_ITEM_H, MENU_W, PANE_BORDER_FOCUSED, PANE_BORDER_IDLE, RADIUS_ROW,
    SCROLL_THUMB_ALPHA, SCROLL_THUMB_INSET, SCROLL_THUMB_MIN_H, SCROLL_THUMB_W, SCROLL_TRACK_W,
    SEL_BG,
};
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

pub fn font_stack(s: &State) -> String {
    let family = s.settings.theme.font_family.trim();
    let fallback = s.settings.theme.font_fallback.trim();
    if family.is_empty() && fallback.is_empty() {
        "Consolas, Cascadia Mono, Lucida Console".to_string()
    } else if fallback.is_empty() {
        family.to_string()
    } else if family.is_empty() {
        fallback.to_string()
    } else {
        format!("{family}, {fallback}")
    }
}

pub fn term_font(s: &State) -> TextStyle {
    let size = s.settings.theme.font_size.clamp(8.0, 32.0);
    let list = font_stack(s);
    let mut style = TextStyle::new(size, 450.0)
        .lh((size * 1.3).round())
        .family(intern_family(&list));
    if !s.settings.theme.ligatures {
        style = style.features("'liga' 0, 'calt' 0");
    }
    style
}

pub fn theme_colors(s: &State) -> ThemeColors {
    ThemeColors::from_hex(&s.settings.theme.fg, &s.settings.theme.bg)
}

pub fn cell_size(s: &State) -> (f32, f32) {
    let size = s.settings.theme.font_size.clamp(8.0, 32.0);
    let font = term_font(s);
    // Measure the face Rune actually shapes, so cursor, hit-testing, and resize
    // share the rendered monospace advance.
    let sample = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
    let (width, _) = rune::text::measure(sample, &[], font, None);
    let cw = if width.is_finite() && width > 8.0 {
        width / 32.0
    } else {
        size * 0.6
    };
    (cw.max(1.0), (size * 1.3).round())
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

fn render_node(k: &Kit, s: &State, node: &PaneNode, find_hits: &[crate::ui::find::PaneHit]) -> El {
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
                let split_id_key = split_id.clone();
                let handle = if vertical {
                    el().w(DIVIDER_THICKNESS)
                        .h_full()
                        .fill(k.c.border_muted)
                        .cursor(Cursor::ResizeEw)
                } else {
                    el().w_full()
                        .h(DIVIDER_THICKNESS)
                        .fill(k.c.border_muted)
                        .cursor(Cursor::ResizeNs)
                };
                let divider_label = if vertical {
                    "Vertical split divider"
                } else {
                    "Horizontal split divider"
                };
                handle
                    .key(format!("split-{id}-div"))
                    .role("separator")
                    .orientation(if vertical {
                        rune::Orientation::Vertical
                    } else {
                        rune::Orientation::Horizontal
                    })
                    .range_value(f64::from(grow_first), 0.1, 0.9)
                    .range_step(0.02)
                    .focusable(true)
                    .label(divider_label)
                    .hit()
                    .on_drag({
                        let split_id = split_id.clone();
                        move |st: &mut State, drag: &mut Drag, _tx: &mut Tx| {
                            split_drag(st, &split_id, vertical, drag);
                        }
                    })
                    .on_key(move |st: &mut State, ev: &KeyEvent, _tx: &mut Tx| {
                        nudge_split_from_key(st, &split_id_key, vertical, ev)
                    })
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
    let bg = Color::srgb(parse_hex(&s.settings.theme.bg).unwrap_or(0x000000));
    let fg = Color::srgb(parse_hex(&s.settings.theme.fg).unwrap_or(0x06d700));
    let font = term_font(s);
    let (cell_w, cell_h) = cell_size(s);
    let border = if focused {
        k.c.bg_accent
    } else {
        k.c.border_muted.alpha(0.0)
    };
    let border_w = if focused {
        PANE_BORDER_FOCUSED
    } else {
        PANE_BORDER_IDLE
    };

    let pid = pane_id.to_string();
    let pid_focus = pane_id.to_string();
    let pid_layout = pane_id.to_string();
    let pid_wheel = pane_id.to_string();
    let pid_drag = pane_id.to_string();
    let pid_paste = pane_id.to_string();
    let pid_menu = pane_id.to_string();
    let pid_menu_key = pane_id.to_string();
    let label = pane_a11y_label(s, pane_id, focused);

    let mut grid = col()
        .key(format!("pane-{pane_id}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(bg)
        .border(border_w, border)
        .role("textbox")
        .focusable(true)
        .label(label)
        .has_popup(rune::HasPopup::Menu)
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
            if is_pane_menu_key(ev) {
                open_pane_menu(st, &pid_menu_key);
                return true;
            }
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
                let (_, ch) = cell_size(st);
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
        .on_secondary_press_local(move |st: &mut State, p, tx: &mut Tx| {
            st.focus_pane(pid_menu.clone());
            if tx.mods().shift {
                st.term_menu = None;
                if let Some(handle) = st.hub.get(&pid_menu)
                    && let Some(text) = handle.selected_text()
                {
                    copy_text(st, tx, text);
                    handle.clear_selection();
                } else {
                    tx.request_paste();
                }
                return;
            }
            let hit = hit_at_point(st, &pid_menu, p.x, p.y);
            let (pane_w, pane_h) = st
                .pane_pixels
                .get(&pid_menu)
                .copied()
                .unwrap_or((320.0, 240.0));
            let menu_w = MENU_W;
            let mut extra = if hit.is_some() { 2 } else { 0 };
            if !st.clipboard_ring.is_empty() {
                extra += 1;
            }
            let menu_h = MENU_BASE_H + extra as f32 * MENU_ITEM_H;
            st.term_menu = Some(crate::TermMenu {
                pane_id: pid_menu.clone(),
                x: p.x.min((pane_w - menu_w).max(0.0)),
                y: p.y.min((pane_h - menu_h).max(0.0)),
                hit,
            });
        });

    if let Some(handle) = s.hub.get(pane_id) {
        let snap = handle.snapshot();
        let sel_bg = Color::srgb(SEL_BG);
        for (i, line) in snap.lines.iter().enumerate() {
            let marks = if s.find_open {
                crate::ui::find::hits_on_row(s, find_hits, pane_id, i)
            } else {
                crate::ui::find::mark_highlights_on_row(s, pane_id, i, &snap)
            };
            grid = grid.child(paint_row(
                pane_id,
                i,
                line,
                snap.cols,
                snap.selection,
                &marks,
                font,
                fg,
                cell_w,
                cell_h,
                sel_bg,
            ));
        }

        if let Some((cy, cx)) = snap.cursor
            && ((!focused) || s.cursor_blink_on)
        {
            let cursor_color =
                Color::srgb(parse_hex(&s.settings.terminal.cursor_color).unwrap_or(0x06d700));
            let style = s.settings.terminal.cursor_style.to_ascii_lowercase();
            let bar = style == "bar";
            let underline = style == "underline";
            let mut cursor = el()
                .key(format!("pane-{pane_id}-cursor"))
                .absolute(
                    cx as f32 * cell_w,
                    if underline {
                        cy as f32 * cell_h + (cell_h - 2.0).max(0.0)
                    } else {
                        cy as f32 * cell_h
                    },
                )
                .w(if bar { 2.0 } else { cell_w })
                .h(if underline { 2.0 } else { cell_h });
            cursor = if !focused {
                cursor
                    .fill(cursor_color.alpha(0.0))
                    .border(CURSOR_HOLLOW_BORDER, cursor_color)
            } else if bar || underline {
                cursor.fill(cursor_color)
            } else {
                cursor.fill(cursor_color.alpha(CURSOR_FILL_ALPHA))
            };
            grid = grid.child(cursor);
        }

        if s.settings.terminal.scrollbar && snap.history_size > 0 {
            let track_h = (snap.rows as f32 * cell_h).max(1.0);
            let total = (snap.history_size + snap.rows) as f32;
            let thumb_h = (track_h * snap.rows as f32 / total)
                .max(SCROLL_THUMB_MIN_H)
                .min(track_h);
            let max_off = snap.history_size.max(1) as f32;
            let travel = (track_h - thumb_h).max(0.0);
            let top = travel * (1.0 - snap.display_offset as f32 / max_off);
            let history = snap.history_size;
            let pid_scroll = pane_id.to_string();
            grid = grid.child(
                el().key(format!("pane-{pane_id}-scroll"))
                    .absolute((snap.cols as f32 * cell_w - SCROLL_TRACK_W).max(0.0), 0.0)
                    .w(SCROLL_TRACK_W)
                    .h(track_h)
                    .role("scrollbar")
                    .orientation(rune::Orientation::Vertical)
                    .range_value(
                        snap.history_size.saturating_sub(snap.display_offset) as f64,
                        0.0,
                        snap.history_size as f64,
                    )
                    .focusable(true)
                    .label("Pane scrollback")
                    .hit()
                    .on_drag(move |st: &mut State, drag: &mut Drag, _tx: &mut Tx| {
                        let Some(handle) = st.hub.get(&pid_scroll) else {
                            return;
                        };
                        let track = drag.h.max(track_h).max(1.0);
                        let frac = (drag.y / track).clamp(0.0, 1.0);
                        let offset = ((1.0 - frac) * history as f32).round() as usize;
                        handle.scroll_to_offset(offset);
                    })
                    .child(
                        el().key(format!("pane-{pane_id}-scroll-thumb"))
                            .absolute(SCROLL_THUMB_INSET, top)
                            .w(SCROLL_THUMB_W)
                            .h(thumb_h)
                            .fill(fg.alpha(SCROLL_THUMB_ALPHA)),
                    ),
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
        grid = grid.child(context_menu(
            k,
            s,
            pane_id,
            menu.x,
            menu.y,
            menu.hit.clone(),
        ));
    }

    grid
}

fn context_menu(
    k: &Kit,
    s: &State,
    pane_id: &str,
    x: f32,
    y: f32,
    hit: Option<session::ContextHit>,
) -> El {
    let pid_copy = pane_id.to_string();
    let pid_paste = pane_id.to_string();
    let pid_history = pane_id.to_string();
    let pid_all = pane_id.to_string();
    let pid_clear = pane_id.to_string();
    let pid_sftp = pane_id.to_string();
    let show_sftp = s.hub.get(pane_id).is_some_and(|h| h.is_ssh());
    let show_history = !s.clipboard_ring.is_empty();
    let mut menu = col()
        .key(format!("pane-{pane_id}-menu"))
        .absolute(x, y)
        .w(MENU_W)
        .radius(RADIUS_ROW)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_muted)
        .role("menu")
        .label("Pane menu");
    if let Some(hit) = hit {
        let open_text = hit.text.clone();
        let copy_text_hit = hit.text.clone();
        menu = menu
            .child(menu_item(
                k,
                session::open_label(hit.kind),
                move |st, _tx| {
                    let _ = session::open_target(&open_text);
                    st.term_menu = None;
                },
            ))
            .child(menu_item(
                k,
                session::copy_label(hit.kind),
                move |st, tx| {
                    copy_text(st, tx, copy_text_hit.clone());
                    st.term_menu = None;
                },
            ));
    }
    menu = menu
        .child(menu_item(k, "Copy", move |st, tx| {
            if let Some(text) = st.hub.get(&pid_copy).and_then(|h| h.selected_text()) {
                copy_text(st, tx, text);
                if let Some(handle) = st.hub.get(&pid_copy) {
                    handle.clear_selection();
                }
            }
            st.term_menu = None;
        }))
        .child(menu_item(k, "Paste", move |st, tx| {
            st.focus_pane(pid_paste.clone());
            tx.request_paste();
            st.term_menu = None;
        }));
    if show_history {
        menu = menu.child(menu_item(k, "Paste from history", move |st, _tx| {
            st.focus_pane(pid_history.clone());
            st.open_clipboard_history();
            st.term_menu = None;
        }));
    }
    if show_sftp {
        menu = menu.child(menu_item(k, "Open SFTP explorer", move |st, _tx| {
            st.open_explorer_for_pane(&pid_sftp);
            st.term_menu = None;
        }));
    }
    menu.child(menu_item(k, "Select all", move |st, _tx| {
        if let Some(handle) = st.hub.get(&pid_all) {
            handle.select_all_visible();
        }
        st.term_menu = None;
    }))
    .child(menu_item(k, "Clear buffer", move |st, _tx| {
        if let Some(handle) = st.hub.get(&pid_clear) {
            handle.clear_buffer();
        }
        st.term_menu = None;
    }))
    .child(menu_item(k, "Split right", |st, _tx| {
        st.split_focused(SplitDir::Vertical);
        st.term_menu = None;
    }))
    .child(menu_item(k, "Split down", |st, _tx| {
        st.split_focused(SplitDir::Horizontal);
        st.term_menu = None;
    }))
    .child(menu_item(k, "Close pane", |st, _tx| {
        st.close_focused_pane();
        st.term_menu = None;
    }))
}

fn menu_item(k: &Kit, label: &str, action: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    text(label.to_string())
        .font(MENU_ITEM)
        .color(k.c.text_base)
        .key(format!("term-menu-{label}"))
        .w_full()
        .px(10.0)
        .py(6.0)
        .role("menuitem")
        .focusable(true)
        .label(label.to_string())
        .hit()
        .on_press(action)
}

pub(crate) fn pane_a11y_label(s: &State, pane_id: &str, focused: bool) -> String {
    let Some(tab) = s.tabs.get(s.active_tab) else {
        return fallback_pane_label(pane_id, focused);
    };
    let leaves = collect_leaves(&tab.root);
    let total = leaves.len();
    let Some(index) = leaves.iter().position(|node| match node {
        PaneNode::Leaf { pane_id: id, .. } => id == pane_id,
        PaneNode::Split { .. } => false,
    }) else {
        return fallback_pane_label(pane_id, focused);
    };
    let leaf = leaves[index];
    let mut parts = vec![format!("Pane {} of {total}", index + 1)];
    if let Some(shell) = pane_shell_identity(s, leaf) {
        parts.push(shell);
    }
    if let Some(cwd) = pane_cwd_name(s, leaf) {
        parts.push(cwd);
    }
    if focused {
        parts.push("focused".into());
    }
    parts.join(", ")
}

fn fallback_pane_label(pane_id: &str, focused: bool) -> String {
    if focused {
        format!("Terminal pane {pane_id} (focused)")
    } else {
        format!("Terminal pane {pane_id}")
    }
}

fn pane_shell_identity(s: &State, leaf: &PaneNode) -> Option<String> {
    let PaneNode::Leaf {
        profile_id,
        ssh_session_id,
        ..
    } = leaf
    else {
        return None;
    };
    if let Some(id) = ssh_session_id.as_deref() {
        if let Some(sess) = s.ssh.sessions.iter().find(|sess| sess.id == id) {
            let title = sess.title();
            if !title.trim().is_empty() {
                return Some(title);
            }
        }
        return Some("SSH".into());
    }
    profile_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let default = s.settings.terminal.default_profile_id.trim();
            if default.is_empty() {
                None
            } else {
                Some(default.to_string())
            }
        })
}

fn pane_cwd_name(s: &State, leaf: &PaneNode) -> Option<String> {
    let PaneNode::Leaf { pane_id, cwd, .. } = leaf else {
        return None;
    };
    let path = s
        .hub
        .get(pane_id)
        .map(|handle| handle.cwd())
        .or_else(|| cwd.as_ref().map(std::path::PathBuf::from))?;
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn is_pane_menu_key(ev: &KeyEvent) -> bool {
    matches!(ev.key, Key::ContextMenu)
        || (matches!(ev.key, Key::Function(10))
            && ev.mods.shift
            && !ev.mods.cmd
            && !ev.mods.ctrl
            && !ev.mods.alt)
}

fn open_pane_menu(st: &mut State, pane_id: &str) {
    st.focus_pane(pane_id.to_string());
    let (cell_w, cell_h) = cell_size(st);
    let (x, y) = st
        .hub
        .get(pane_id)
        .and_then(|handle| handle.snapshot().cursor)
        .map(|(cy, cx)| (cx as f32 * cell_w, cy as f32 * cell_h))
        .unwrap_or((0.0, 0.0));
    let (pane_w, pane_h) = st
        .pane_pixels
        .get(pane_id)
        .copied()
        .unwrap_or((320.0, 240.0));
    let menu_w = MENU_W;
    let mut extra = 0;
    if !st.clipboard_ring.is_empty() {
        extra += 1;
    }
    if st.hub.get(pane_id).is_some_and(|h| h.is_ssh()) {
        extra += 1;
    }
    let menu_h = MENU_BASE_H + extra as f32 * MENU_ITEM_H;
    st.term_menu = Some(crate::TermMenu {
        pane_id: pane_id.to_string(),
        x: x.min((pane_w - menu_w).max(0.0)),
        y: y.min((pane_h - menu_h).max(0.0)),
        hit: None,
    });
}

fn nudge_split_from_key(st: &mut State, split_id: &str, vertical: bool, ev: &KeyEvent) -> bool {
    let delta = match ev.key {
        Key::Left if vertical => -0.02,
        Key::Right if vertical => 0.02,
        Key::Up if !vertical => -0.02,
        Key::Down if !vertical => 0.02,
        _ => return false,
    };
    nudge_split(st, split_id, delta);
    true
}

fn nudge_split(st: &mut State, split_id: &str, delta: f64) {
    let Some(ratio) = current_ratio(st, split_id) else {
        return;
    };
    let next = (ratio + delta).clamp(0.1, 0.9);
    if let Some(tab) = st.tabs.get_mut(st.active_tab) {
        tab.root = update_split_ratio(tab.root.clone(), split_id, next);
    }
    st.persist_session();
}

fn copy_text(st: &mut State, tx: &mut Tx, text: String) {
    st.record_copy(&text);
    tx.copy(text);
}

fn link_open_mod(tx: &Tx) -> bool {
    let mods = tx.mods();
    mods.ctrl || mods.cmd
}

fn cell_at(st: &State, pane_id: &str, x: f32, y: f32) -> Option<(usize, usize)> {
    let handle = st.hub.get(pane_id)?;
    let snap = handle.snapshot();
    let (cw, ch) = cell_size(st);
    let col = ((x / cw.max(1.0)).floor() as usize).min(snap.cols.saturating_sub(1));
    let row = ((y / ch.max(1.0)).floor() as usize).min(snap.rows.saturating_sub(1));
    Some((row, col))
}

fn selection_covers(sel: term::TermSelection, row: usize, col: usize) -> bool {
    if sel.is_empty() {
        return false;
    }
    let (a, b) = sel.normalized();
    if row < a.row || row > b.row {
        return false;
    }
    if a.row == b.row {
        return col >= a.col && col <= b.col;
    }
    if row == a.row {
        return col >= a.col;
    }
    if row == b.row {
        return col <= b.col;
    }
    true
}

fn hit_at_point(st: &State, pane_id: &str, x: f32, y: f32) -> Option<session::ContextHit> {
    let handle = st.hub.get(pane_id)?;
    let (row, col) = cell_at(st, pane_id, x, y)?;
    let snap = handle.snapshot();
    let line = snap.lines.get(row).map(|l| l.text.as_str()).unwrap_or("");
    let selection = handle.selection().and_then(|sel| {
        if selection_covers(sel, row, col) {
            handle.selected_text()
        } else {
            None
        }
    });
    session::resolve_context_hit(line, col, selection.as_deref())
}

fn handle_drag(st: &mut State, pane_id: &str, drag: &Drag, tx: &mut Tx) {
    st.focus_pane(pane_id.to_string());
    let Some(handle) = st.hub.get(pane_id) else {
        return;
    };
    let (cw, ch) = cell_size(st);
    let snap = handle.snapshot();
    let cell = |x: f32, y: f32| -> CellPos {
        let col = ((x / cw.max(1.0)).floor() as usize).min(snap.cols.saturating_sub(1));
        let row = ((y / ch.max(1.0)).floor() as usize).min(snap.rows.saturating_sub(1));
        CellPos { row, col }
    };
    match drag.phase {
        Phase::Down => {
            if link_open_mod(tx)
                && let Some(hit) = hit_at_point(st, pane_id, drag.x, drag.y)
            {
                let _ = session::open_target(&hit.text);
                handle.clear_selection();
                return;
            }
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
                copy_text(st, tx, text);
                handle.clear_selection();
            }
        }
    }
}

/// True when a paste would write more than one command line.
pub(crate) fn paste_has_interior_newlines(text: &str) -> bool {
    let body = text.strip_suffix('\n').unwrap_or(text);
    body.contains('\n')
}

pub(crate) fn paste_needs_confirm(text: &str, bracketed: bool, paste_warn: bool) -> bool {
    paste_has_interior_newlines(text) && (paste_warn || !bracketed)
}

pub(crate) fn paste_into(st: &mut State, pane_id: &str, text: &str) {
    if st.pending_paste.is_some() {
        return;
    }
    let plain = text.replace("\r\n", "\n").replace('\r', "\n");
    let Some(handle) = st.hub.get(pane_id) else {
        return;
    };
    let needs_confirm = paste_needs_confirm(
        &plain,
        handle.bracketed_paste(),
        st.settings.terminal.paste_warn,
    );
    drop(handle);
    if needs_confirm {
        st.pending_paste = Some(crate::PendingPaste {
            pane_id: pane_id.to_string(),
            text: plain,
        });
        return;
    }
    write_paste(st, pane_id, &plain);
}

pub(crate) fn write_paste(st: &mut State, pane_id: &str, text: &str) {
    let plain = text.replace("\r\n", "\n").replace('\r', "\n");
    {
        let Some(handle) = st.hub.get(pane_id) else {
            return;
        };
        handle.scroll_to_bottom();
        if handle.bracketed_paste() {
            let mut bytes = b"\x1b[200~".to_vec();
            bytes.extend(plain.replace('\n', "\r").as_bytes());
            bytes.extend(b"\x1b[201~");
            let _ = handle.write(&bytes);
        } else {
            let _ = handle.write(plain.replace('\n', "\r").as_bytes());
        }
    }
    if !plain.trim().is_empty() {
        st.record_copy(&plain);
    }
}

fn find_bg() -> Color {
    Color::srgb(FIND_BG)
}
fn find_current_bg() -> Color {
    Color::srgb(FIND_CURRENT_BG)
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    pane_id: &str,
    row_i: usize,
    line: &term::VisibleRow,
    cols: usize,
    selection: Option<ViewSelection>,
    marks: &[(usize, usize, bool)],
    font: TextStyle,
    fg: Color,
    cell_w: f32,
    cell_h: f32,
    sel_bg: Color,
) -> El {
    let mut row_el = el()
        .key(format!("pane-{pane_id}-row-{row_i}"))
        .w_full()
        .h(cell_h);
    let chars: Vec<char> = line.text.chars().collect();

    if let Some(sel) = selection
        && let Some((start, end)) = selection_cols(sel, row_i, cols)
    {
        row_el = row_el.child(highlight(
            format!("pane-{pane_id}-sel-{row_i}"),
            start,
            end,
            cell_w,
            cell_h,
            sel_bg,
        ));
    }
    for (mi, &(start, end, current)) in marks.iter().enumerate() {
        if start < end {
            row_el = row_el.child(highlight(
                format!("pane-{pane_id}-find-{row_i}-{mi}"),
                start,
                end,
                cell_w,
                cell_h,
                if current {
                    find_current_bg()
                } else {
                    find_bg()
                },
            ));
        }
    }

    let mut col = 0usize;
    let mut seg = 0usize;
    while col < cols {
        if line.spacers.get(col).copied().unwrap_or(false) {
            col += 1;
            continue;
        }
        let (run_fg, run_bg, run_attrs) = style_at(&line.runs, col, fg);
        let start = col;
        let mut buf = String::new();
        while col < cols && !line.spacers.get(col).copied().unwrap_or(false) {
            let (next_fg, next_bg, next_attrs) = style_at(&line.runs, col, fg);
            if next_fg != run_fg || next_bg != run_bg || next_attrs != run_attrs {
                break;
            }
            buf.push(chars.get(col).copied().unwrap_or(' '));
            col += 1;
            // A wide glyph owns the next spacer column; keep it in its own run so
            // the following cell is placed on the grid instead of after the glyph.
            if col < cols && line.spacers.get(col).copied().unwrap_or(false) {
                break;
            }
        }
        if buf.trim_end().is_empty() && run_bg.is_none() {
            continue;
        }
        let span_cols = col.saturating_sub(start).max(1);
        if let Some(bg) = run_bg {
            row_el = row_el.child(highlight(
                format!("pane-{pane_id}-bg-{row_i}-{seg}"),
                start,
                start + span_cols,
                cell_w,
                cell_h,
                bg,
            ));
        }
        let mut run_font = font;
        if run_attrs.bold {
            run_font.weight = 700.0;
        }
        if run_attrs.italic {
            run_font = run_font.italic();
        }
        let mut run_el = text(buf.clone())
            .font(run_font)
            .color(run_fg)
            .absolute(start as f32 * cell_w, 0.0)
            .h(cell_h)
            .key(format!("pane-{pane_id}-run-{row_i}-{seg}"));
        let bytes = buf.len();
        if run_attrs.underline && bytes > 0 {
            run_el = run_el.text_decoration(TextDecoration::underline(0..bytes));
        }
        if run_attrs.strikethrough && bytes > 0 {
            run_el = run_el.text_decoration(TextDecoration::strikethrough(0..bytes));
        }
        row_el = row_el.child(run_el);
        seg += 1;
    }
    row_el
}

fn highlight(key: String, start: usize, end: usize, cell_w: f32, cell_h: f32, bg: Color) -> El {
    let width = (end.saturating_sub(start) as f32 * cell_w).max(cell_w);
    el().key(key)
        .absolute(start as f32 * cell_w, 0.0)
        .w(width)
        .h(cell_h)
        .fill(bg)
}

fn selection_cols(sel: ViewSelection, row: usize, cols: usize) -> Option<(usize, usize)> {
    if row < sel.start_row || row > sel.end_row || cols == 0 {
        return None;
    }
    let start = if row == sel.start_row {
        sel.start_col
    } else {
        0
    };
    let end = if row == sel.end_row {
        sel.end_col.saturating_add(1)
    } else {
        cols
    };
    let start = start.min(cols);
    let end = end.min(cols).max(start);
    if start >= end {
        None
    } else {
        Some((start, end))
    }
}

fn style_at(
    runs: &[term::ColorRun],
    col: usize,
    default_fg: Color,
) -> (Color, Option<Color>, CellAttrs) {
    for run in runs {
        if col >= run.start && col < run.end {
            return (rgb_to_color(run.fg), run.bg.map(rgb_to_color), run.attrs);
        }
    }
    (default_fg, None, CellAttrs::default())
}

fn rgb_to_color(c: Rgb8) -> Color {
    Color::srgb(c.to_srgb_u32())
}

fn parse_hex(s: &str) -> Option<u32> {
    term::parse_hex_rgb(s).map(Rgb8::to_srgb_u32)
}

fn handle_term_key(st: &mut State, pane_id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::hotkeys::chrome_owns(st, ev) {
        return false;
    }
    if matches!(ev.key, Key::Escape) && st.term_menu.is_some() {
        st.term_menu = None;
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
    // Ctrl+Shift+C always copies.
    if matches!(ev.key, Key::Command('c')) && ev.mods.cmd && !ev.mods.alt {
        if ev.mods.shift || handle.selected_text().is_some() {
            if let Some(sel) = handle.selected_text() {
                copy_text(st, tx, sel);
                handle.clear_selection();
            }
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

    let bytes = if handle.app_cursor() {
        key_to_bytes_mode(ev, true)
    } else {
        key_to_bytes(ev)
    };
    if bytes.is_empty() {
        return false;
    }
    handle.scroll_to_bottom();
    let _ = handle.write(&bytes);
    true
}

pub fn key_to_bytes(ev: &KeyEvent) -> Vec<u8> {
    key_to_bytes_mode(ev, false)
}

pub fn key_to_bytes_mode(ev: &KeyEvent, app_cursor: bool) -> Vec<u8> {
    if let Key::Command(c) = ev.key
        && ev.mods.cmd
        && !ev.mods.alt
    {
        let ch = c.to_ascii_lowercase();
        if ch.is_ascii_alphabetic() {
            return vec![(ch as u8) & 0x1f];
        }
    }

    let mods = ev.mods;
    let modified = mods.shift || mods.alt || mods.cmd || mods.ctrl;
    match &ev.key {
        Key::Up => return cursor_key(b'A', modified, app_cursor, mods),
        Key::Down => return cursor_key(b'B', modified, app_cursor, mods),
        Key::Right => return cursor_key(b'C', modified, app_cursor, mods),
        Key::Left => return cursor_key(b'D', modified, app_cursor, mods),
        Key::Home => return cursor_key(b'H', modified, app_cursor, mods),
        Key::End => return cursor_key(b'F', modified, app_cursor, mods),
        Key::Insert => return tilde_key(2, mods),
        Key::Delete => return tilde_key(3, mods),
        Key::PageUp => return tilde_key(5, mods),
        Key::PageDown => return tilde_key(6, mods),
        Key::Function(n) => return function_key(*n, mods),
        Key::Backspace if mods.cmd || mods.ctrl => return vec![0x08],
        _ => {}
    }

    let mut bytes = match &ev.key {
        Key::Text(s) => s.as_bytes().to_vec(),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => b"\x7f".to_vec(),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::Escape => b"\x1b".to_vec(),
        _ => Vec::new(),
    };
    if mods.alt && !bytes.is_empty() && !matches!(ev.key, Key::Command(_)) {
        let mut prefixed = vec![0x1b];
        prefixed.append(&mut bytes);
        return prefixed;
    }
    bytes
}

fn modifier_code(mods: rune::Mods) -> u8 {
    1 + u8::from(mods.shift) + (u8::from(mods.alt) << 1) + (u8::from(mods.cmd || mods.ctrl) << 2)
}

fn cursor_key(final_byte: u8, modified: bool, app_cursor: bool, mods: rune::Mods) -> Vec<u8> {
    if !modified && app_cursor {
        return vec![0x1b, b'O', final_byte];
    }
    let m = modifier_code(mods);
    if m == 1 {
        vec![0x1b, b'[', final_byte]
    } else {
        format!("\x1b[1;{m}{}", final_byte as char).into_bytes()
    }
}

fn tilde_key(n: u8, mods: rune::Mods) -> Vec<u8> {
    let m = modifier_code(mods);
    if m == 1 {
        format!("\x1b[{n}~").into_bytes()
    } else {
        format!("\x1b[{n};{m}~").into_bytes()
    }
}

fn function_key(n: u8, mods: rune::Mods) -> Vec<u8> {
    let m = modifier_code(mods);
    match n {
        1..=4 => {
            let fin = b'P' + (n - 1);
            if m == 1 {
                vec![0x1b, b'O', fin]
            } else {
                format!("\x1b[1;{m}{}", fin as char).into_bytes()
            }
        }
        5 => tilde_n(15, m),
        6 => tilde_n(17, m),
        7 => tilde_n(18, m),
        8 => tilde_n(19, m),
        9 => tilde_n(20, m),
        10 => tilde_n(21, m),
        11 => tilde_n(23, m),
        12 => tilde_n(24, m),
        _ => Vec::new(),
    }
}

fn tilde_n(n: u8, m: u8) -> Vec<u8> {
    if m == 1 {
        format!("\x1b[{n}~").into_bytes()
    } else {
        format!("\x1b[{n};{m}~").into_bytes()
    }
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
    fn measured_cell_width_matches_shaped_text() {
        let state = State::default();
        let (cw, ch) = cell_size(&state);
        let font = term_font(&state);
        let sample = "MMMMMMMM";
        let (width, _) = rune::text::measure(sample, &[], font, None);
        assert!(
            (cw * 8.0 - width).abs() < 0.05,
            "cell width {cw} drifted from shaped advance {}",
            width / 8.0
        );
        assert!(ch >= 8.0);
        let guessed = state.settings.theme.font_size.clamp(8.0, 32.0) * 0.6;
        assert!(
            (cw - guessed).abs() > 0.01 || (width / 8.0 - guessed).abs() < 0.01,
            "measured width should follow the font, not a fixed 0.6em guess"
        );
    }

    #[test]
    fn chrome_chords_are_not_shell_bytes() {
        let mut state = State::default();
        state.settings.hotkeys = session::default_hotkeys();
        let split = Mods {
            alt: true,
            shift: true,
            ..Mods::NONE
        };
        assert!(crate::hotkeys::chrome_owns(
            &state,
            &ev(Key::Text("d".into()), split)
        ));
        assert!(crate::hotkeys::chrome_owns(
            &state,
            &ev(
                Key::Command('t'),
                Mods {
                    cmd: true,
                    ctrl: true,
                    shift: true,
                    ..Mods::NONE
                }
            )
        ));
        assert!(!crate::hotkeys::chrome_owns(
            &state,
            &ev(Key::Command('l'), {
                Mods {
                    cmd: true,
                    ctrl: true,
                    ..Mods::NONE
                }
            })
        ));
        assert!(!crate::hotkeys::chrome_owns(
            &state,
            &ev(Key::Tab, Mods::NONE)
        ));
    }

    fn ctrl_mods() -> Mods {
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        }
    }

    #[test]
    fn psreadline_motion_keys_are_encoded() {
        assert_eq!(
            key_to_bytes(&ev(Key::Left, ctrl_mods())),
            b"\x1b[1;5D".to_vec()
        );
        assert_eq!(
            key_to_bytes(&ev(Key::Right, ctrl_mods())),
            b"\x1b[1;5C".to_vec()
        );
        assert_eq!(key_to_bytes(&ev(Key::Backspace, ctrl_mods())), vec![0x08]);
        assert_eq!(
            key_to_bytes_mode(&ev(Key::Up, Mods::NONE), true),
            b"\x1bOA".to_vec()
        );
        assert_eq!(
            key_to_bytes(&ev(Key::Function(5), Mods::NONE)),
            b"\x1b[15~".to_vec()
        );
        assert_eq!(
            key_to_bytes(&ev(Key::Command('l'), ctrl_mods())),
            vec![0x0c]
        );
        assert_eq!(key_to_bytes(&ev(Key::Tab, Mods::NONE)), vec![b'\t']);
    }

    #[test]
    fn font_stack_keeps_quoted_css_families() {
        let mut state = State::default();
        state.settings.theme.font_family = "'Cascadia Code', Consolas, monospace".into();
        state.settings.theme.font_fallback =
            "'JetBrainsMono Nerd Font', 'FiraCode Nerd Font', monospace".into();
        let stack = font_stack(&state);
        assert!(stack.contains("Cascadia Code"), "{stack}");
        assert!(stack.contains("JetBrainsMono Nerd Font"), "{stack}");
        state.settings.theme.font_size = 15.0;
        let (cw, ch) = cell_size(&state);
        assert!(cw > 4.0 && ch >= 15.0, "cell {cw}x{ch} at size 15");
        let font = term_font(&state);
        let (umlaut_w, _) = rune::text::measure("äöüÄÖÜß", &[], font, None);
        assert!(umlaut_w > 0.0, "umlauts should shape");
    }

    #[test]
    fn pane_label_uses_index_profile_cwd_and_focus() {
        let mut state = State::default();
        isolate_label_pane(&mut state, "label-a");
        let pane = state.focused_pane_id().expect("pane");
        if let Some(tab) = state.tabs.get_mut(0)
            && let PaneNode::Leaf {
                profile_id, cwd, ..
            } = &mut tab.root
        {
            *profile_id = Some("pwsh".into());
            *cwd = Some(r"C:\repos\involvex-term-rune".into());
        }
        let label = pane_a11y_label(&state, &pane, true);
        assert!(label.starts_with("Pane 1 of 1"), "{label}");
        assert!(label.contains("pwsh"), "{label}");
        assert!(label.contains("involvex-term-rune"), "{label}");
        assert!(label.ends_with("focused"), "{label}");
        let unfocused = pane_a11y_label(&state, &pane, false);
        assert!(!unfocused.contains("focused"), "{unfocused}");
    }

    #[test]
    fn pane_label_names_an_ssh_session() {
        let mut state = State::default();
        isolate_label_pane(&mut state, "label-ssh");
        let pane = state.focused_pane_id().expect("pane");
        state.ssh.sessions.push(session::SshSession {
            id: "box".into(),
            name: "build-box".into(),
            host: "example.test".into(),
            port: 22,
            user: "dev".into(),
            auth_kind: "agent".into(),
            key_path: None,
            remote_dir: None,
            folder: None,
            color: None,
        });
        if let Some(tab) = state.tabs.get_mut(0)
            && let PaneNode::Leaf { ssh_session_id, .. } = &mut tab.root
        {
            *ssh_session_id = Some("box".into());
        }
        let label = pane_a11y_label(&state, &pane, false);
        assert!(label.contains("build-box"), "{label}");
    }

    #[test]
    fn pane_label_falls_back_when_the_leaf_is_missing() {
        let state = State::default();
        assert_eq!(
            pane_a11y_label(&state, "missing-pane", true),
            "Terminal pane missing-pane (focused)"
        );
    }

    #[test]
    fn menu_and_shift_f10_open_the_pane_menu() {
        assert!(is_pane_menu_key(&ev(Key::ContextMenu, Mods::NONE)));
        assert!(is_pane_menu_key(&ev(
            Key::Function(10),
            Mods {
                shift: true,
                ..Mods::NONE
            }
        )));
        assert!(!is_pane_menu_key(&ev(Key::Function(10), Mods::NONE)));
    }

    fn isolate_label_pane(state: &mut State, pane_id: &str) {
        state.tabs = vec![session::TabState {
            title: "pwsh".into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::leaf(pane_id),
        }];
        state.active_tab = 0;
        state.focused_pane = Some(pane_id.to_string());
    }
}
