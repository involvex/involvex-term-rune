//! Hot-patchable shell. Prefer editing function bodies under `rune dev`.

use rune::{Color, Cx, El, Key, KeyEvent, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, TextInput};

use crate::State;
use crate::ui::{
    BODY, BODY_MEDIUM, CAPTION, DIALOG_SM, RADIUS_DENSE, find, footer, grid, palette, settings,
    sftp, ssh_connect, tabs, titlebar_h,
};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let k = rune_theme_opencode::kit(dark);
    let [top, right, bottom, left] = cx.safe_area();
    let bottom_pad = bottom.max(cx.keyboard_inset());

    let mut layer = Vec::new();
    settings::mount(s, k, &mut layer);
    palette::mount(s, k, &mut layer);
    ssh_connect::mount(s, k, &mut layer);
    sftp::mount(s, k, &mut layer);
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
    if s.rename_tab.is_some() {
        mount_rename_dialog(s, k, &mut layer);
    }
    if s.pending_paste.is_some() {
        mount_paste_dialog(s, k, &mut layer);
    }
    if s.pending_osc52_read.is_some() {
        mount_osc52_dialog(s, k, &mut layer);
    }

    let title_strip = el()
        .key("titlebar")
        .w_full()
        .h(titlebar_h())
        .fill(k.c.bg_deep);

    let tabbar = tabs::tab_bar(k, s);
    let hairline = tabs::hairline(k.c.border_muted);
    let update_banner = update_banner(s, k);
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

    let body = if let Some(banner) = update_banner {
        body.child(banner).child(tabs::hairline(k.c.border_muted))
    } else {
        body
    };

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
        if st.settings_open
            || st.palette_open
            || st.find_open
            || st.rename_tab.is_some()
            || st.pending_paste.is_some()
            || st.pending_osc52_read.is_some()
            || st.pending_close_tab.is_some()
            || st.ssh.connect_open
            || st.ssh.explorer.open
            || !st.ssh.prompts.is_empty()
        {
            return;
        }
        if let Some(id) = st.focused_pane_id() {
            grid::paste_into(st, &id, text);
        }
    })
}

fn paste_preview(text: &str) -> String {
    const MAX_CHARS: usize = 240;
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= MAX_CHARS {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn mount_paste_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(pending) = s.pending_paste.as_ref() else {
        return;
    };
    let lines = pending.text.lines().count().max(1);
    let body = col().key("confirm-paste-body").w_full().gap(8.0).child(
        text(paste_preview(&pending.text))
            .font(BODY_MEDIUM)
            .key("confirm-paste-preview"),
    );
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.cancel_pending_paste())
                .build(k)
                .key("confirm-paste-cancel"),
        )
        .child(
            Button::new("Paste")
                .on_press(|st: &mut State| st.confirm_pending_paste())
                .build(k)
                .key("confirm-paste-ok"),
        );
    Dialog::new("confirm-paste", "Paste multiple lines?")
        .description(format!(
            "{lines} lines. Pasting may run more than one command."
        ))
        .open(true)
        .width(DIALOG_SM)
        .body_padded(true)
        .on_close(|st: &mut State| st.cancel_pending_paste())
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn mount_osc52_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if s.pending_osc52_read.is_none() {
        return;
    }
    let label = s.osc52_read_label();
    let body = col().key("confirm-osc52-body").w_full().gap(8.0).child(
        text("Nothing is sent until you allow this read.")
            .font(BODY_MEDIUM)
            .color(k.c.text_base)
            .key("confirm-osc52-note"),
    );
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Deny")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.cancel_pending_osc52_read())
                .build(k)
                .key("confirm-osc52-deny"),
        )
        .child(
            Button::new("Allow once")
                .on_press(|st: &mut State, tx: &mut Tx| st.confirm_pending_osc52_read(tx))
                .build(k)
                .key("confirm-osc52-allow"),
        );
    Dialog::new("confirm-osc52", "Allow clipboard read?")
        .description(format!(
            "A program in {label} wants to read the clipboard and will receive its contents."
        ))
        .open(true)
        .width(DIALOG_SM)
        .body_padded(true)
        .on_close(|st: &mut State| st.cancel_pending_osc52_read())
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn mount_rename_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let body = col()
        .key("rename-tab-body")
        .w_full()
        .gap(8.0)
        .child(
            Field::new()
                .label("Tab title")
                .control(
                    TextInput::new(&s.edit_tab_title)
                        .label("Tab title")
                        .width(None)
                        .autofocus()
                        .select_all_on_focus(true)
                        .on_edit(|st: &mut State| &mut st.edit_tab_title)
                        .build(k)
                        .key("rename-tab-input"),
                )
                .build(k),
        )
        .child(text("Tab color").font(CAPTION).color(k.c.text_muted))
        .child(tab_color_swatches(s, k));
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.cancel_rename_tab())
                .build(k)
                .key("rename-tab-cancel"),
        )
        .child(
            Button::new("Rename")
                .on_press(|st: &mut State| st.confirm_rename_tab())
                .build(k)
                .key("rename-tab-ok"),
        );
    Dialog::new("rename-tab", "Rename tab")
        .description("Leave the title empty to restore the shell title. Pick a color or None.")
        .open(true)
        .width(DIALOG_SM)
        .body_padded(true)
        .on_close(|st: &mut State| st.cancel_rename_tab())
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn tab_color_swatches(s: &State, k: &Kit) -> El {
    let selected = s.edit_tab_color.as_deref();
    let none_selected = selected.is_none();
    let mut swatches = row()
        .key("tab-color-swatches")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            el().key("tab-color-none")
                .w(22.0)
                .h(22.0)
                .radius(RADIUS_DENSE)
                .fill(k.c.layer_02)
                .border(
                    if none_selected { 2.0 } else { 1.0 },
                    if none_selected {
                        k.c.text_accent
                    } else {
                        k.c.border_muted
                    },
                )
                .center()
                .child(text("–").font(BODY).color(k.c.text_base))
                .hit()
                .label("No tab color")
                .on_press(|st: &mut State| st.set_rename_tab_color(None)),
        );
    for (name, hex) in session::TAB_COLOR_PRESETS {
        let value = (*hex).to_string();
        let painted = session::parse_tab_color_hex(hex).unwrap_or(0);
        let is_selected = selected
            .is_some_and(|current| session::sanitize_tab_color(current).as_deref() == Some(*hex));
        let key = format!("tab-color-preset-{}", name.to_ascii_lowercase());
        let label = format!("Tab color {name}");
        swatches = swatches.child(
            el().key(key)
                .w(22.0)
                .h(22.0)
                .radius(RADIUS_DENSE)
                .fill(Color::srgb(painted))
                .border(
                    if is_selected { 2.0 } else { 1.0 },
                    if is_selected {
                        k.c.text_accent
                    } else {
                        k.c.border_muted
                    },
                )
                .hit()
                .label(label)
                .on_press(move |st: &mut State| st.set_rename_tab_color(Some(&value))),
        );
    }
    swatches
}

fn update_banner(s: &State, k: &rune_kit::Kit) -> Option<El> {
    let banner = s.updates.banner.as_ref()?;
    let url = banner.html_url.clone();
    let tag = banner.tag.clone();
    let phase = s.updates.phase;
    let label = match phase {
        crate::updates_ui::UpdatePhase::Checking => {
            format!("Checking for updates ({tag} is available)…")
        }
        crate::updates_ui::UpdatePhase::Downloading => {
            format!("Downloading Involvex Term {tag}… verifying SHA-256")
        }
        crate::updates_ui::UpdatePhase::ReadyToInstall => {
            format!("Involvex Term {tag} downloaded and SHA-256 verified")
        }
        crate::updates_ui::UpdatePhase::Installing => format!("Installing Involvex Term {tag}…"),
        crate::updates_ui::UpdatePhase::Failed => {
            format!("Involvex Term {tag} is available — download failed")
        }
        crate::updates_ui::UpdatePhase::Idle => {
            format!("Involvex Term {} is available", banner.tag)
        }
    };
    let mut bar = row()
        .key("update-banner")
        .w_full()
        .gap(8.0)
        .center_y()
        .px(8.0)
        .py(6.0)
        .fill(k.c.layer_01)
        .child(text(label).font(BODY_MEDIUM).color(k.c.text_base).grow(1.0));
    if phase == crate::updates_ui::UpdatePhase::Failed
        && let Some(status) = s.updates.status.as_deref()
    {
        bar = bar.child(
            text(status)
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("update-status"),
        );
    }
    if phase == crate::updates_ui::UpdatePhase::ReadyToInstall {
        bar = bar.child(
            Button::new("Install & restart")
                .on_press(|st: &mut State, tx: &mut Tx| st.install_downloaded_update(tx))
                .build(k)
                .key("update-install"),
        );
    } else if cfg!(windows)
        && banner.windows_update.is_some()
        && !matches!(
            phase,
            crate::updates_ui::UpdatePhase::Checking
                | crate::updates_ui::UpdatePhase::Downloading
                | crate::updates_ui::UpdatePhase::Installing
        )
    {
        bar = bar.child(
            Button::new("Download update")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.start_update_download())
                .build(k)
                .key("update-download"),
        );
    }
    Some(
        bar.child(
            Button::new("Open release")
                .variant(ButtonVariant::Ghost)
                .on_press(move |_st: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                })
                .build(k)
                .key("update-open"),
        )
        .child(
            Button::new("Dismiss")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.dismiss_update_banner())
                .build(k)
                .key("update-dismiss"),
        ),
    )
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
    if matches!(ev.key, Key::Escape) && s.pending_paste.is_some() {
        s.cancel_pending_paste();
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.pending_osc52_read.is_some() {
        s.cancel_pending_osc52_read();
        return true;
    }
    if s.rename_tab.is_some() {
        if matches!(ev.key, Key::Escape) {
            s.cancel_rename_tab();
            return true;
        }
        if matches!(ev.key, Key::Enter) {
            s.confirm_rename_tab();
            return true;
        }
    }
    if palette::palette_keys(s, ev, tx) {
        return true;
    }
    if find::find_keys(s, ev, tx) {
        return true;
    }
    crate::hotkeys::dispatch(s, ev)
}
