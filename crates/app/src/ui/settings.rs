//! Settings dialog wired to `~/.involvex-term/settings.json`.

use rune::{El, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, SegmentedControl, Switch, TextInput};

use crate::{SettingsSection, State};

const FONT_SECTION: TextStyle = TextStyle::new(13.0, 600.0).lh(18.0);
const FONT_HINT: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);

pub fn mount(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let section = match s.settings_section {
        SettingsSection::Appearance => appearance_body(s, k),
        SettingsSection::Terminal => terminal_body(s, k),
        SettingsSection::Status => status_body(s, k),
        SettingsSection::Agent => agent_body(s, k),
    };

    let nav = SegmentedControl::new(
        &["Appearance", "Terminal", "Status", "Agent"],
        Some(s.settings_section as usize),
    )
    .on_pick(|st: &mut State, i, _: &mut Tx| {
        st.settings_section = match i {
            1 => SettingsSection::Terminal,
            2 => SettingsSection::Status,
            3 => SettingsSection::Agent,
            _ => SettingsSection::Appearance,
        };
    })
    .fit()
    .build(k)
    .key("settings-nav");

    let body = col()
        .key("settings-body")
        .w_full()
        .gap(16.0)
        .child(nav)
        .child(section);

    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.close_settings())
                .build(k)
                .key("settings-close"),
        )
        .child(
            Button::new("Save")
                .on_press(|st: &mut State| {
                    st.apply_settings_edits();
                    st.close_settings();
                })
                .build(k)
                .key("settings-save"),
        );

    Dialog::new("settings", "Settings")
        .description("Shared with the Electron app at ~/.involvex-term/settings.json")
        .open(s.settings_open)
        .width(600.0)
        .height(520.0)
        .body_padded(true)
        .body_scrollable(true)
        .on_close(|st: &mut State| st.close_settings())
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn appearance_body(s: &State, k: &Kit) -> El {
    col()
        .key("settings-appearance")
        .w_full()
        .gap(12.0)
        .child(section_title(k, "Theme"))
        .child(labeled_input(
            k,
            "Background",
            &s.edit_bg,
            "Hex color, e.g. #1e1e1e",
            |st| &mut st.edit_bg,
        ))
        .child(labeled_input(
            k,
            "Foreground",
            &s.edit_fg,
            "Hex color, e.g. #07f217",
            |st| &mut st.edit_fg,
        ))
        .child(labeled_input(
            k,
            "Font family",
            &s.edit_font_family,
            "Primary monospace family",
            |st| &mut st.edit_font_family,
        ))
        .child(labeled_input(
            k,
            "Font fallback",
            &s.edit_font_fallback,
            "Nerd Font and emoji fallbacks",
            |st| &mut st.edit_font_fallback,
        ))
        .child(labeled_input(
            k,
            "Font size",
            &s.edit_font_size,
            "Points (8–32)",
            |st| &mut st.edit_font_size,
        ))
}

fn terminal_body(s: &State, k: &Kit) -> El {
    col()
        .key("settings-terminal")
        .w_full()
        .gap(12.0)
        .child(section_title(k, "Startup & tabs"))
        .child(
            Switch::new(s.settings.tabs.restore_session)
                .label("Restore tabs and splits on launch")
                .on_toggle(|st: &mut State| {
                    st.settings.tabs.restore_session = !st.settings.tabs.restore_session;
                    st.persist_settings();
                })
                .build(k)
                .key("restore-session"),
        )
        .child(
            Switch::new(s.settings.tabs.confirm_close)
                .label("Confirm before closing a tab")
                .on_toggle(|st: &mut State| {
                    st.settings.tabs.confirm_close = !st.settings.tabs.confirm_close;
                    st.persist_settings();
                })
                .build(k)
                .key("confirm-close"),
        )
        .child(labeled_input(
            k,
            "Start directory",
            &s.edit_start_dir,
            "Blank = home / previous cwd",
            |st| &mut st.edit_start_dir,
        ))
        .child(
            text("Used for new tabs when no session cwd is restored.")
                .font(FONT_HINT)
                .color(k.c.text_muted),
        )
        .child(section_title(k, "Terminal"))
        .child(
            Switch::new(s.settings.terminal.copy_on_select)
                .label("Copy on select")
                .on_toggle(|st: &mut State| {
                    st.settings.terminal.copy_on_select = !st.settings.terminal.copy_on_select;
                    st.persist_settings();
                })
                .build(k)
                .key("copy-on-select"),
        )
        .child(
            Switch::new(s.settings.terminal.cursor_blink)
                .label("Cursor blink")
                .on_toggle(|st: &mut State| {
                    st.settings.terminal.cursor_blink = !st.settings.terminal.cursor_blink;
                    st.persist_settings();
                })
                .build(k)
                .key("cursor-blink"),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    Button::new("Block cursor")
                        .variant(
                            if s.settings
                                .terminal
                                .cursor_style
                                .eq_ignore_ascii_case("bar")
                            {
                                ButtonVariant::Ghost
                            } else {
                                ButtonVariant::Contrast
                            },
                        )
                        .on_press(|st: &mut State| {
                            st.settings.terminal.cursor_style = "block".into();
                            st.persist_settings();
                        })
                        .build(k)
                        .key("cursor-block"),
                )
                .child(
                    Button::new("Bar cursor")
                        .variant(
                            if s.settings
                                .terminal
                                .cursor_style
                                .eq_ignore_ascii_case("bar")
                            {
                                ButtonVariant::Contrast
                            } else {
                                ButtonVariant::Ghost
                            },
                        )
                        .on_press(|st: &mut State| {
                            st.settings.terminal.cursor_style = "bar".into();
                            st.persist_settings();
                        })
                        .build(k)
                        .key("cursor-bar"),
                ),
        )
        .child(labeled_input(
            k,
            "Scrollback",
            &s.edit_scrollback,
            "Lines (100–100000)",
            |st| &mut st.edit_scrollback,
        ))
        .child(section_title(k, "Command snippets"))
        .child(
            text(
                "Appear in the command palette as “Run: …”. Written into the focused pane. Use palette “Add snippet: …” for built-in templates (Git, Bun, OpenCode, Docker).",
            )
            .font(FONT_HINT)
            .color(k.c.text_muted),
        )
        .child(snippet_list(s, k))
        .child(
            Button::new("Add snippet")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.add_snippet())
                .build(k)
                .key("add-snippet"),
        )
}

fn snippet_list(s: &State, k: &Kit) -> El {
    let mut list = col().key("snippet-list").w_full().gap(12.0);
    if s.snippet_edits.is_empty() {
        list = list.child(
            text("No snippets yet.")
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("snippet-empty"),
        );
    }
    for i in 0..s.snippet_edits.len() {
        list = list.child(snippet_row(s, k, i));
    }
    list
}

fn snippet_row(s: &State, k: &Kit, i: usize) -> El {
    let edit = &s.snippet_edits[i];
    let id = edit.id.clone();
    col()
        .key(format!("snippet-row-{id}"))
        .w_full()
        .gap(8.0)
        .child(
            Field::new()
                .label("Name")
                .control(
                    TextInput::new(&edit.name)
                        .label("Name")
                        .placeholder("Shown in the palette")
                        .width(None)
                        .on_edit(move |st: &mut State| snippet_name_mut(st, i))
                        .build(k)
                        .key(format!("snippet-name-{id}")),
                )
                .build(k),
        )
        .child(
            Field::new()
                .label("Command")
                .control(
                    TextInput::new(&edit.command)
                        .label("Command")
                        .placeholder("Written into the focused pane")
                        .width(None)
                        .on_edit(move |st: &mut State| snippet_command_mut(st, i))
                        .build(k)
                        .key(format!("snippet-command-{id}")),
                )
                .build(k),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    Switch::new(edit.send_enter)
                        .label("Enter")
                        .on_toggle(move |st: &mut State| {
                            if let Some(e) = st.snippet_edits.get_mut(i) {
                                e.send_enter = !e.send_enter;
                            }
                        })
                        .build(k)
                        .key(format!("snippet-enter-{id}")),
                )
                .child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| st.remove_snippet(i))
                        .build(k)
                        .key(format!("snippet-remove-{id}")),
                ),
        )
}

fn snippet_name_mut(st: &mut State, i: usize) -> &mut rune::TextEdit {
    let i = clamp_snippet_i(st, i);
    &mut st.snippet_edits[i].name
}

fn snippet_command_mut(st: &mut State, i: usize) -> &mut rune::TextEdit {
    let i = clamp_snippet_i(st, i);
    &mut st.snippet_edits[i].command
}

fn clamp_snippet_i(st: &mut State, i: usize) -> usize {
    if st.snippet_edits.is_empty() {
        st.add_snippet();
    }
    i.min(st.snippet_edits.len() - 1)
}

fn status_body(s: &State, k: &Kit) -> El {
    col()
        .key("settings-status")
        .w_full()
        .gap(10.0)
        .child(section_title(k, "Footer status bar"))
        .child(footer_switch(
            k,
            "Show path (CWD)",
            s.settings.footer.show_cwd,
            |st| {
                st.settings.footer.show_cwd = !st.settings.footer.show_cwd;
            },
            "show-cwd",
        ))
        .child(footer_switch(
            k,
            "Show Git",
            s.settings.footer.show_git,
            |st| {
                st.settings.footer.show_git = !st.settings.footer.show_git;
            },
            "show-git",
        ))
        .child(footer_switch(
            k,
            "Show OpenCode",
            s.settings.footer.show_opencode,
            |st| {
                st.settings.footer.show_opencode = !st.settings.footer.show_opencode;
            },
            "show-opencode",
        ))
}

fn agent_body(s: &State, k: &Kit) -> El {
    col()
        .key("settings-agent")
        .w_full()
        .gap(12.0)
        .child(section_title(k, "OpenCode"))
        .child(
            Switch::new(s.settings.agent.show_pane_labels)
                .label("Show agent session titles on tabs")
                .on_toggle(|st: &mut State| {
                    st.settings.agent.show_pane_labels = !st.settings.agent.show_pane_labels;
                    st.persist_settings();
                })
                .build(k)
                .key("show-pane-labels"),
        )
        .child(
            text("Launch with Ctrl+Shift+O or the OC buttons. Session titles refresh in the background.")
                .font(FONT_HINT)
                .color(k.c.text_muted),
        )
}

fn section_title(k: &Kit, title: &str) -> El {
    text(title).font(FONT_SECTION).color(k.c.text_base)
}

fn labeled_input(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    on_edit: impl Fn(&mut State) -> &mut TextEdit + Clone + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .placeholder(placeholder)
                .width(None)
                .on_edit(on_edit)
                .build(k),
        )
        .build(k)
}

fn footer_switch(
    k: &Kit,
    label: &str,
    checked: bool,
    toggle: impl Fn(&mut State) + 'static,
    key: &'static str,
) -> El {
    Switch::new(checked)
        .label(label)
        .on_toggle(move |st: &mut State| {
            toggle(st);
            st.persist_settings();
        })
        .build(k)
        .key(key)
}
