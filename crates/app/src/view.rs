//! Hot-patchable shell. Prefer editing function bodies under `rune dev`.

use rune::{Cx, El, Key, KeyEvent, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, Dialog};
use session::SplitDir;

use crate::State;
use crate::ui::{find, footer, grid, palette, settings, tabs};

fn titlebar_h() -> f32 {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        28.0
    } else {
        0.0
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let k = rune_theme_opencode::kit(dark);
    let [top, right, bottom, left] = cx.safe_area();
    let bottom_pad = bottom.max(cx.keyboard_inset());

    let mut layer = Vec::new();
    settings::mount(s, k, &mut layer);
    palette::mount(s, k, &mut layer);
    if s.pending_close_tab.is_some() {
        Dialog::new("confirm-close-tab", "Close tab?")
            .description("This tab still has a running shell.")
            .open(true)
            .on_close(|st: &mut State| st.cancel_close_tab())
            .footer(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut State| st.cancel_close_tab())
                            .build(k)
                            .key("confirm-close-cancel"),
                    )
                    .child(
                        Button::new("Close tab")
                            .on_press(|st: &mut State| st.confirm_close_tab())
                            .build(k)
                            .key("confirm-close-ok"),
                    ),
            )
            .build(k, &mut layer);
    }

    let title_strip = el()
        .key("titlebar")
        .w_full()
        .h(titlebar_h())
        .fill(k.c.bg_deep);

    let tabbar = tabs::tab_bar(k, s);
    let hairline = tabs::hairline(k.c.border_muted);
    let find_bar = find::mount(s, k);

    let workspace = if let Some(tab) = s.tabs.get(s.active_tab) {
        col()
            .key("workspace")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(grid::pane_layout(k, s, &tab.root).w_full().h_full())
    } else {
        el().key("workspace").w_full().grow(1.0).fill(k.c.layer_01)
    };

    let foot = footer::footer(k, s);

    let body = col()
        .w_full()
        .h_full()
        .pt(top)
        .pr(right)
        .pb(bottom_pad)
        .pl(left)
        .fill(k.c.bg_base)
        .focusable(true)
        .on_key(global_keys)
        .on_press(|st: &mut State| {
            st.term_menu = None;
        })
        .child(title_strip)
        .child(tabbar)
        .child(hairline);

    let body = if let Some(bar) = find_bar {
        body.child(bar)
            .child(tabs::hairline(k.c.border_muted))
            .child(workspace)
    } else {
        body.child(workspace)
    };

    let body = body.child(tabs::hairline(k.c.border_muted)).child(foot);

    rune_kit::root(body, layer).on_paste(|st: &mut State, text: &str, _tx: &mut Tx| {
        // Rune delivers clipboard paste to the root handler, not to a child pane.
        if st.settings_open || st.palette_open || st.find_open {
            return;
        }
        if let Some(id) = st.focused_pane_id() {
            grid::paste_into(st, &id, text);
        }
    })
}

fn global_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Escape) && s.term_menu.is_some() {
        s.term_menu = None;
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.pending_close_tab.is_some() {
        s.cancel_close_tab();
        return true;
    }
    if palette::palette_keys(s, ev, tx) {
        return true;
    }
    if find::find_keys(s, ev, tx) {
        return true;
    }
    // Ctrl+Shift+P command palette
    if matches!(ev.key, Key::Command('p')) && ev.mods.cmd && ev.mods.shift && !ev.mods.alt {
        s.open_palette();
        return true;
    }
    // Ctrl+Shift+F find in terminal
    if matches!(ev.key, Key::Command('f')) && ev.mods.cmd && ev.mods.shift && !ev.mods.alt {
        s.open_find();
        return true;
    }
    // Ctrl+, open settings
    if ev.mods.cmd
        && !ev.mods.shift
        && !ev.mods.alt
        && (matches!(&ev.key, Key::Text(t) if t == ",") || matches!(ev.key, Key::Command(',')))
    {
        s.open_settings();
        return true;
    }
    // Ctrl+Shift+T new tab
    if matches!(ev.key, Key::Command('t')) && ev.mods.cmd && ev.mods.shift {
        s.ensure_shells();
        s.new_tab();
        return true;
    }
    // Ctrl+Shift+W close tab
    if matches!(ev.key, Key::Command('w')) && ev.mods.cmd && ev.mods.shift {
        s.ensure_shells();
        s.close_tab(s.active_tab);
        return true;
    }
    // Ctrl+Shift+O OpenCode
    if matches!(ev.key, Key::Command('o')) && ev.mods.cmd && ev.mods.shift {
        s.ensure_shells();
        s.launch_opencode(None);
        return true;
    }
    // Shift+Alt+D horizontal split / Shift+Alt+V vertical
    if ev.mods.shift && ev.mods.alt {
        s.ensure_shells();
        match &ev.key {
            Key::Text(t) if t.eq_ignore_ascii_case("d") => {
                s.split_focused(SplitDir::Horizontal);
                return true;
            }
            Key::Text(t) if t.eq_ignore_ascii_case("v") => {
                s.split_focused(SplitDir::Vertical);
                return true;
            }
            Key::Text(t) if t.eq_ignore_ascii_case("c") => {
                s.close_focused_pane();
                return true;
            }
            _ => {}
        }
    }
    false
}
