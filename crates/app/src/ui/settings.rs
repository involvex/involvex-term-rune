//! Settings dialog wired to `~/.involvex-term/settings.json`.

use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ColorPicker, Dialog, Field, Hsv, Kit, NumberField, Select,
    SelectAppearance, SelectOption, ShortcutRecorder, Slider, Switch, TextInput,
};

use super::{
    BODY_MEDIUM, CAPTION, DIALOG_H_SETTINGS, DIALOG_XL, NAV_W, RADIUS_ROW, ROW_PX, ROW_PY, SECTION,
    SETTINGS_GAP, selected_fill,
};
use crate::hotkeys::{HOTKEY_ACTIONS, shortcut_to_electron};
use crate::{
    ProfileEdit, QuickEdit, SettingsSection, State, list_plugin_candidates, theme_presets,
};

const PROFILE_KINDS: &[&str] = &["pwsh", "powershell", "cmd", "wsl", "custom"];
const STARTUP_MODES: &[(&str, &str)] = &[
    ("session", "Restore previous session"),
    ("new", "New tab (profile + start dir)"),
];
const CURSOR_STYLES: &[(&str, &str)] = &[
    ("block", "Block"),
    ("underline", "Underline"),
    ("bar", "Bar"),
];

pub fn mount(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let section = match s.settings_section {
        SettingsSection::Appearance => appearance_body(s, k, layer),
        SettingsSection::Terminal => terminal_body(s, k, layer),
        SettingsSection::Hotkeys => hotkeys_body(s, k),
        SettingsSection::Status => status_body(s, k),
        SettingsSection::Window => window_body(s, k),
        SettingsSection::Agent => agent_body(s, k, layer),
        SettingsSection::Plugins => plugins_body(s, k),
        SettingsSection::Sync => sync_body(s, k),
        SettingsSection::Ssh => ssh_body(s, k),
    };

    let mut nav = col()
        .key("settings-nav")
        .w(NAV_W)
        .h_full()
        .min_h(0.0)
        .gap(4.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for section_id in SettingsSection::ALL {
        let selected = s.settings_section == section_id;
        nav = nav.child(
            text(section_id.label())
                .font(BODY_MEDIUM)
                .color(if selected {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .key(format!(
                    "settings-nav-{}",
                    match section_id {
                        SettingsSection::Appearance => "appearance",
                        SettingsSection::Terminal => "terminal",
                        SettingsSection::Hotkeys => "hotkeys",
                        SettingsSection::Status => "status",
                        SettingsSection::Window => "window",
                        SettingsSection::Agent => "agent",
                        SettingsSection::Plugins => "plugins",
                        SettingsSection::Sync => "sync",
                        SettingsSection::Ssh => "ssh",
                    }
                ))
                .w_full()
                .px(ROW_PX)
                .py(ROW_PY)
                .radius(RADIUS_ROW)
                .fill(selected_fill(k, selected, false))
                .hit()
                .on_press(move |st: &mut State| {
                    st.settings_section = section_id;
                    if section_id == SettingsSection::Sync {
                        st.on_sync_tab_opened();
                    } else {
                        st.sync.tab_refreshed = false;
                    }
                }),
        );
    }

    let mut body = col().key("settings-body").w_full().gap(SETTINGS_GAP);
    if !s.settings_rejected.is_empty() {
        body = body.child(
            text(format!(
                "Some settings.json values were reset: {}",
                s.settings_rejected.join(", ")
            ))
            .font(CAPTION)
            .color(k.c.text_muted)
            .key("settings-rejected"),
        );
    }
    if !s.settings_note.is_empty() {
        body = body.child(
            text(s.settings_note.clone())
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("settings-note"),
        );
    }
    body = body.child(section);

    let layout = row()
        .key("settings-layout")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(16.0)
        .child(nav)
        .child(
            col()
                .key("settings-scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        );

    let footer = row().w_full().gap(8.0).justify_end().child(
        Button::new("Close")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut State| st.close_settings())
            .build(k)
            .key("settings-close"),
    );

    Dialog::new("settings", "Settings")
        .description("Shared with the Electron app at ~/.involvex-term/settings.json")
        .open(s.settings_open)
        .width(DIALOG_XL)
        .height(DIALOG_H_SETTINGS)
        .body_padded(true)
        .body_scrollable(false)
        .on_close(|st: &mut State| st.close_settings())
        .child(layout)
        .footer(footer)
        .build(k, layer);
}

fn ssh_body(s: &State, k: &Kit) -> El {
    let registered = session::is_registered();
    let status = if registered {
        "sftp:// and ssh:// links currently open this app."
    } else if s.settings.ssh.register_schemes {
        "Registration looks stale (the app may have moved). Toggle off and on again."
    } else {
        "sftp:// and ssh:// links are not handled by this app."
    };
    col()
        .key("settings-ssh")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "URL schemes"))
        .child(toggle(
            k,
            "Open sftp:// and ssh:// links in this app",
            s.settings.ssh.register_schemes,
            |st: &mut State| {
                let want = !st.settings.ssh.register_schemes;
                match session::set_registered(want) {
                    Ok(()) => {
                        st.settings.ssh.register_schemes = want;
                        st.settings_note = if want {
                            "Registered sftp:// and ssh:// handlers for this user.".to_string()
                        } else {
                            "Removed sftp:// and ssh:// handlers.".to_string()
                        };
                    }
                    Err(e) => {
                        st.settings_note = format!("Registration failed: {e}");
                    }
                }
            },
            "ssh-register-schemes",
        ))
        .child(
            text(status.to_string())
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("ssh-register-status"),
        )
        .child(section_title(k, "Defaults"))
        .child(labeled_input(
            k,
            "Default SSH user",
            &s.edit_ssh_default_user,
            "Leave blank to use your OS user name",
            "ssh-default-user",
            |st: &mut State| &mut st.edit_ssh_default_user,
        ))
        .child(
            text("Used when a quick-connect or ssh:// URL has no user@ part.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("ssh-default-user-hint"),
        )
        .child(section_title(k, "Sessions & trust"))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("SSH sessions…")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| {
                            st.settings_open = false;
                            st.open_connect_dialog();
                        })
                        .build(k)
                        .key("ssh-open-connect"),
                )
                .child(
                    Button::new("Forget all host keys")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| {
                            st.forget_all_host_keys();
                            st.settings_note = "Forgot all trusted SSH host keys.".to_string();
                        })
                        .build(k)
                        .key("ssh-forget-host-keys"),
                ),
        )
}

fn appearance_body(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let preset = s.current_theme_preset();
    let preset_opts: Vec<SelectOption> = std::iter::once(SelectOption::new("", "Custom"))
        .chain(theme_presets().iter().map(|p| SelectOption::new(p.0, p.1)))
        .collect();
    let preset_state = select_of(s, "theme-preset");
    col()
        .key("settings-appearance")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Theme"))
        .child(labeled_select(
            k,
            layer,
            "Preset",
            "theme-preset",
            &preset_opts,
            if preset.is_empty() {
                Some("")
            } else {
                Some(preset.as_str())
            },
            &preset_state,
            |st: &mut State, id, _| {
                if !id.is_empty() {
                    st.apply_theme_preset(id);
                }
            },
        ))
        .child(
            ColorPicker::new(s.bg_hsv)
                .label("Background")
                .size(280.0, 120.0)
                .hex_field(&s.edit_bg, |st: &mut State| &mut st.edit_bg)
                .on_change(|st: &mut State, hsv: Hsv, _| st.set_theme_bg(hsv.hex()))
                .build(k)
                .key("theme-bg-picker"),
        )
        .child(
            ColorPicker::new(s.fg_hsv)
                .label("Foreground")
                .size(280.0, 120.0)
                .hex_field(&s.edit_fg, |st: &mut State| &mut st.edit_fg)
                .on_change(|st: &mut State, hsv: Hsv, _| st.set_theme_fg(hsv.hex()))
                .build(k)
                .key("theme-fg-picker"),
        )
        .child(labeled_input(
            k,
            "Font family",
            &s.edit_font_family,
            "Primary monospace family",
            "theme-font-family",
            |st| &mut st.edit_font_family,
        ))
        .child(labeled_input(
            k,
            "Font fallback",
            &s.edit_font_fallback,
            "Nerd Font and emoji fallbacks",
            "theme-font-fallback",
            |st| &mut st.edit_font_fallback,
        ))
        .child(
            Field::new()
                .label("Font size")
                .control(
                    NumberField::new(&s.font_size_field)
                        .label("Font size")
                        .range(8.0..=32.0)
                        .integer()
                        .stepper(true)
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.font_size_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                st.settings.theme.font_size = (v as f32).clamp(8.0, 32.0);
                                st.edit_font_size = TextEdit::new(format!(
                                    "{}",
                                    st.settings.theme.font_size as i32
                                ));
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("theme-font-size"),
                )
                .build(k),
        )
        .child(
            Slider::new("theme-font-slider", s.settings.theme.font_size)
                .range(8.0..=32.0)
                .step(1.0)
                .label("Font size")
                .fill()
                .on_change(|st: &mut State, value, _| {
                    st.settings.theme.font_size = value.clamp(8.0, 32.0);
                    st.edit_font_size =
                        TextEdit::new(format!("{}", st.settings.theme.font_size as i32));
                    st.font_size_field = rune_kit::NumberFieldState::new(Some(f64::from(
                        st.settings.theme.font_size,
                    )));
                    st.persist_settings();
                })
                .build(k)
                .key("theme-font-slider"),
        )
        .child(toggle(
            k,
            "Ligatures",
            s.settings.theme.ligatures,
            |st| {
                st.settings.theme.ligatures = !st.settings.theme.ligatures;
            },
            "theme-ligatures",
        ))
        .child(
            ColorPicker::new(s.cursor_hsv)
                .label("Cursor color")
                .size(280.0, 120.0)
                .hex_field(&s.edit_cursor_color, |st: &mut State| {
                    &mut st.edit_cursor_color
                })
                .on_change(|st: &mut State, hsv: Hsv, _| st.set_cursor_color(hsv.hex()))
                .build(k)
                .key("cursor-color-picker"),
        )
}

fn terminal_body(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let startup_opts: Vec<SelectOption> = STARTUP_MODES
        .iter()
        .map(|(id, label)| SelectOption::new(*id, *label))
        .collect();
    let mut profile_opts = vec![SelectOption::new("", "Default profile")];
    profile_opts.extend(
        s.settings
            .terminal
            .profiles
            .iter()
            .map(|p| SelectOption::new(p.id.clone(), p.name.clone())),
    );
    let default_opts: Vec<SelectOption> = s
        .settings
        .terminal
        .profiles
        .iter()
        .map(|p| SelectOption::new(p.id.clone(), p.name.clone()))
        .collect();
    let cursor_opts: Vec<SelectOption> = CURSOR_STYLES
        .iter()
        .map(|(id, label)| SelectOption::new(*id, *label))
        .collect();

    let mut body = col()
        .key("settings-terminal")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Startup"))
        .child(labeled_select(
            k,
            layer,
            "On launch",
            "startup-mode",
            &startup_opts,
            Some(s.settings.startup.mode.as_str()),
            &select_of(s, "startup-mode"),
            |st, id, _| {
                st.settings.startup.mode = id.to_string();
                st.persist_settings();
            },
        ))
        .child(labeled_select(
            k,
            layer,
            "Startup profile",
            "startup-profile",
            &profile_opts,
            Some(s.settings.startup.profile_id.as_str()),
            &select_of(s, "startup-profile"),
            |st, id, _| {
                st.settings.startup.profile_id = id.to_string();
                st.persist_settings();
            },
        ))
        .child(
            text("Restore previous session still needs Tabs → Restore enabled.")
                .font(CAPTION)
                .color(k.c.text_muted),
        )
        .child(section_title(k, "Tabs"))
        .child(toggle(
            k,
            "Confirm before closing a tab",
            s.settings.tabs.confirm_close,
            |st| {
                st.settings.tabs.confirm_close = !st.settings.tabs.confirm_close;
            },
            "confirm-close",
        ))
        .child(toggle(
            k,
            "Restore tabs and splits on launch",
            s.settings.tabs.restore_session,
            |st| {
                st.settings.tabs.restore_session = !st.settings.tabs.restore_session;
            },
            "restore-session",
        ))
        .child(section_title(k, "Terminal"))
        .child(labeled_select(
            k,
            layer,
            "Default profile",
            "default-profile",
            &default_opts,
            Some(s.settings.terminal.default_profile_id.as_str()),
            &select_of(s, "default-profile"),
            |st, id, _| {
                st.settings.terminal.default_profile_id = id.to_string();
                st.apply_hub_profiles();
                st.persist_settings();
            },
        ))
        .child(labeled_input(
            k,
            "Start directory",
            &s.edit_start_dir,
            "e.g. D:/repos (empty = home folder)",
            "start-dir",
            |st| &mut st.edit_start_dir,
        ))
        .child(toggle(
            k,
            "Background pane completion toast",
            s.settings.terminal.completion_bell,
            |st| {
                st.settings.terminal.completion_bell = !st.settings.terminal.completion_bell;
            },
            "completion-bell",
        ))
        .child(toggle(
            k,
            "Speak when a background pane finishes",
            s.settings.terminal.completion_speech,
            |st| {
                st.settings.terminal.completion_speech = !st.settings.terminal.completion_speech;
            },
            "completion-speech",
        ))
        .child(labeled_input(
            k,
            "Custom completion sound",
            &s.edit_completion_sound,
            "Optional path to wav, mp3, ogg, m4a, aac, webm, or flac",
            "completion-sound",
            |st| &mut st.edit_completion_sound,
        ))
        .child(toggle(
            k,
            "Remember clipboard history across restarts",
            s.settings.terminal.clipboard_persist,
            |st| {
                st.settings.terminal.clipboard_persist = !st.settings.terminal.clipboard_persist;
                st.sync_clipboard_persist();
            },
            "clipboard-persist",
        ))
        .child(toggle(
            k,
            "Warn before pasting multiple lines",
            s.settings.terminal.paste_warn,
            |st| {
                st.settings.terminal.paste_warn = !st.settings.terminal.paste_warn;
            },
            "paste-warn",
        ))
        .child(toggle(
            k,
            "Allow programs to use the clipboard (OSC 52)",
            s.settings.terminal.osc52,
            |st| {
                st.settings.terminal.osc52 = !st.settings.terminal.osc52;
                st.hub.set_osc52(st.settings.terminal.osc52);
                if !st.settings.terminal.osc52 {
                    st.cancel_pending_osc52_read();
                }
            },
            "osc52",
        ))
        .child(
            text("Off by default. When on, a program may write the clipboard; every clipboard read still asks first.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("osc52-hint"),
        )
        .child(
            Field::new()
                .label("Scrollback lines")
                .control(
                    NumberField::new(&s.scrollback_field)
                        .label("Scrollback")
                        .range(100.0..=100_000.0)
                        .integer()
                        .step(100.0)
                        .stepper(true)
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.scrollback_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                let lines = (v as u32).clamp(100, 100_000);
                                st.settings.terminal.scrollback = lines;
                                st.hub.set_scrollback(lines);
                                st.edit_scrollback = TextEdit::new(format!("{lines}"));
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("scrollback-field"),
                )
                .build(k),
        )
        .child(toggle(
            k,
            "Show scrollbar",
            s.settings.terminal.scrollbar,
            |st| {
                st.settings.terminal.scrollbar = !st.settings.terminal.scrollbar;
            },
            "show-scrollbar",
        ))
        .child(unavailable_toggle(
            k,
            "WebGL terminal renderer",
            s.settings.terminal.webgl,
            "webgl",
        ))
        .child(labeled_select(
            k,
            layer,
            "Cursor style",
            "cursor-style",
            &cursor_opts,
            Some(s.settings.terminal.cursor_style.as_str()),
            &select_of(s, "cursor-style"),
            |st, id, _| {
                st.settings.terminal.cursor_style = id.to_string();
                st.persist_settings();
            },
        ))
        .child(toggle(
            k,
            "Copy on select",
            s.settings.terminal.copy_on_select,
            |st| {
                st.settings.terminal.copy_on_select = !st.settings.terminal.copy_on_select;
            },
            "copy-on-select",
        ))
        .child(toggle(
            k,
            "Cursor blink",
            s.settings.terminal.cursor_blink,
            |st| {
                st.settings.terminal.cursor_blink = !st.settings.terminal.cursor_blink;
            },
            "cursor-blink",
        ))
        .child(section_title(k, "Shell profiles"))
        .child(
            text("Add custom shells or override built-in paths. Env lines are KEY=value.")
                .font(CAPTION)
                .color(k.c.text_muted),
        );

    for i in 0..s.profile_edits.len() {
        body = body.child(profile_row(s, k, layer, i));
    }
    body = body
        .child(
            Button::new("Add profile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| {
                    st.profile_edits.push(ProfileEdit::blank());
                    st.apply_settings_live();
                })
                .build(k)
                .key("add-profile"),
        )
        .child(section_title(k, "Per-project profiles"))
        .child(
            text("Longest matching path picks the profile for a new tab.")
                .font(CAPTION)
                .color(k.c.text_muted),
        );
    for i in 0..s.project_edits.len() {
        body = body.child(project_row(s, k, layer, i));
    }
    body = body
        .child(
            Button::new("Add project rule")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| {
                    let def = st.settings.terminal.default_profile_id.clone();
                    st.project_edits.push(crate::ProjectEdit::blank(def));
                    st.apply_settings_live();
                })
                .build(k)
                .key("add-project-rule"),
        )
        .child(section_title(k, "Command snippets"))
        .child(
            text("Appear in the command palette as “Run: …”.")
                .font(CAPTION)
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
        .child(section_title(k, "Quick command buttons"))
        .child(
            text("Compact buttons on the tab bar. Click writes the command into the focused pane.")
                .font(CAPTION)
                .color(k.c.text_muted),
        );
    for i in 0..s.quick_edits.len() {
        body = body.child(quick_row(s, k, i));
    }
    body.child(
        Button::new("Add button")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut State| {
                st.quick_edits.push(QuickEdit::blank());
                st.apply_settings_live();
            })
            .build(k)
            .key("add-quick-command"),
    )
}

fn profile_row(s: &State, k: &Kit, layer: &mut Vec<El>, i: usize) -> El {
    let edit = &s.profile_edits[i];
    let id = edit.id.clone();
    let kind_opts: Vec<SelectOption> = PROFILE_KINDS
        .iter()
        .map(|knd| SelectOption::new(*knd, *knd))
        .collect();
    let select_key = format!("profile-kind-{id}");
    col()
        .key(format!("profile-row-{id}"))
        .w_full()
        .gap(8.0)
        .child(labeled_input_owned(
            k,
            "Name",
            &edit.name,
            "Shown in menus",
            format!("profile-name-{id}"),
            move |st| profile_name_mut(st, i),
        ))
        .child(labeled_select(
            k,
            layer,
            "Kind",
            &select_key,
            &kind_opts,
            Some(edit.kind.as_str()),
            &select_of(s, &select_key),
            move |st, kind, _| {
                if let Some(p) = st.profile_edits.get_mut(i) {
                    p.kind = kind.to_string();
                }
                st.apply_settings_live();
            },
        ))
        .child(labeled_input_owned(
            k,
            "Command",
            &edit.command,
            "Optional path override",
            format!("profile-command-{id}"),
            move |st| profile_command_mut(st, i),
        ))
        .child(labeled_input_owned(
            k,
            "Args",
            &edit.args,
            "space-separated",
            format!("profile-args-{id}"),
            move |st| profile_args_mut(st, i),
        ))
        .child(labeled_input_owned(
            k,
            "Env",
            &edit.env,
            "KEY=value per line",
            format!("profile-env-{id}"),
            move |st| profile_env_mut(st, i),
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| {
                            if st.profile_edits.len() > 1 && i < st.profile_edits.len() {
                                st.profile_edits.remove(i);
                                st.apply_settings_live();
                            }
                        })
                        .build(k)
                        .key(format!("profile-remove-{id}")),
                )
                .child(
                    Button::new("Up")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| move_profile(st, i, -1))
                        .build(k)
                        .key(format!("profile-up-{id}")),
                )
                .child(
                    Button::new("Down")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| move_profile(st, i, 1))
                        .build(k)
                        .key(format!("profile-down-{id}")),
                ),
        )
}

fn project_row(s: &State, k: &Kit, layer: &mut Vec<El>, i: usize) -> El {
    let edit = &s.project_edits[i];
    let opts: Vec<SelectOption> = s
        .settings
        .terminal
        .profiles
        .iter()
        .map(|p| SelectOption::new(p.id.clone(), p.name.clone()))
        .collect();
    let select_key = format!("project-profile-{i}");
    col()
        .key(format!("project-row-{i}"))
        .w_full()
        .gap(8.0)
        .child(labeled_input_owned(
            k,
            "Path",
            &edit.path,
            "Repo root or folder",
            format!("project-path-{i}"),
            move |st| project_path_mut(st, i),
        ))
        .child(labeled_select(
            k,
            layer,
            "Profile",
            &select_key,
            &opts,
            Some(edit.profile_id.as_str()),
            &select_of(s, &select_key),
            move |st, id, _| {
                if let Some(rule) = st.project_edits.get_mut(i) {
                    rule.profile_id = id.to_string();
                }
                st.apply_settings_live();
            },
        ))
        .child(
            Button::new("Remove")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut State| {
                    if i < st.project_edits.len() {
                        st.project_edits.remove(i);
                        st.apply_settings_live();
                    }
                })
                .build(k)
                .key(format!("project-remove-{i}")),
        )
}

fn quick_row(s: &State, k: &Kit, i: usize) -> El {
    let edit = &s.quick_edits[i];
    let id = edit.id.clone();
    col()
        .key(format!("quick-row-{id}"))
        .w_full()
        .gap(8.0)
        .child(labeled_input_owned(
            k,
            "Label",
            &edit.label,
            "Tab bar button",
            format!("quick-label-{id}"),
            move |st| quick_label_mut(st, i),
        ))
        .child(labeled_input_owned(
            k,
            "Command",
            &edit.command,
            "Written into the focused pane",
            format!("quick-command-{id}"),
            move |st| quick_command_mut(st, i),
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    Switch::new(edit.send_enter)
                        .label("Enter")
                        .on_toggle(move |st: &mut State| {
                            if let Some(e) = st.quick_edits.get_mut(i) {
                                e.send_enter = !e.send_enter;
                            }
                            st.apply_settings_live();
                        })
                        .build(k)
                        .key(format!("quick-enter-{id}")),
                )
                .child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| {
                            if i < st.quick_edits.len() {
                                st.quick_edits.remove(i);
                                st.apply_settings_live();
                            }
                        })
                        .build(k)
                        .key(format!("quick-remove-{id}")),
                ),
        )
}

fn snippet_list(s: &State, k: &Kit) -> El {
    let mut list = col().key("snippet-list").w_full().gap(SETTINGS_GAP);
    if s.snippet_edits.is_empty() {
        list = list.child(
            text("No snippets yet.")
                .font(CAPTION)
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
                            st.apply_settings_live();
                        })
                        .build(k)
                        .key(format!("snippet-enter-{id}")),
                )
                .child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| {
                            st.remove_snippet(i);
                            st.apply_settings_live();
                        })
                        .build(k)
                        .key(format!("snippet-remove-{id}")),
                ),
        )
}

fn hotkeys_body(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("settings-hotkeys")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Hotkeys"))
        .child(
            text("Ctrl+L, Ctrl+G, Ctrl+P, and Tab stay with the shell. Palette remains Ctrl+Shift+P unless you remap it.")
                .font(CAPTION)
                .color(k.c.text_muted),
        );
    for (id, label) in HOTKEY_ACTIONS {
        let recorder = s
            .hotkey_recorders
            .get(*id)
            .cloned()
            .unwrap_or_else(|| rune_kit::ShortcutRecorderState::new(None));
        let action = (*id).to_string();
        body = body.child(
            Field::new()
                .label(*label)
                .control(
                    ShortcutRecorder::new(
                        format!("hotkey-{id}"),
                        &recorder,
                        move |st: &mut State| {
                            st.hotkey_recorders
                                .entry(action.clone())
                                .or_insert_with(|| rune_kit::ShortcutRecorderState::new(None))
                        },
                    )
                    .label(*label)
                    .allow_unmodified()
                    .on_change({
                        let action = (*id).to_string();
                        move |st: &mut State, shortcut, _| {
                            if let Some(sc) = shortcut {
                                let electron = shortcut_to_electron(sc);
                                if reserved_hotkey(&electron) {
                                    return Err(rune::ShortcutError::InvalidAccelerator(
                                        "Ctrl+L, Ctrl+G, Ctrl+P, and Tab stay with the shell"
                                            .into(),
                                    ));
                                }
                                st.settings.hotkeys.insert(action.clone(), electron);
                            } else {
                                st.settings.hotkeys.remove(&action);
                            }
                            st.persist_settings();
                            Ok(())
                        }
                    })
                    .build(k)
                    .key(format!("hotkey-{id}")),
                )
                .build(k),
        );
    }
    body
}

fn status_body(s: &State, k: &Kit) -> El {
    let order = if s.settings.footer.modules_order.is_empty() {
        vec!["git".into(), "opencode".into(), "sys".into(), "cwd".into()]
    } else {
        s.settings.footer.modules_order.clone()
    };
    let mut body = col()
        .key("settings-status")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Footer status bar"))
        .child(toggle(
            k,
            "Show Git",
            s.settings.footer.show_git,
            |st| st.settings.footer.show_git = !st.settings.footer.show_git,
            "show-git",
        ))
        .child(toggle(
            k,
            "Show PC stats",
            s.settings.footer.show_sys,
            |st| st.settings.footer.show_sys = !st.settings.footer.show_sys,
            "show-sys",
        ))
        .child(toggle(
            k,
            "CPU",
            s.settings.footer.show_cpu,
            |st| st.settings.footer.show_cpu = !st.settings.footer.show_cpu,
            "show-cpu",
        ))
        .child(toggle(
            k,
            "Memory",
            s.settings.footer.show_mem,
            |st| st.settings.footer.show_mem = !st.settings.footer.show_mem,
            "show-mem",
        ))
        .child(toggle(
            k,
            "Show agent status (footer)",
            s.settings.footer.show_opencode,
            |st| st.settings.footer.show_opencode = !st.settings.footer.show_opencode,
            "show-opencode",
        ))
        .child(toggle(
            k,
            "Show path (CWD)",
            s.settings.footer.show_cwd,
            |st| st.settings.footer.show_cwd = !st.settings.footer.show_cwd,
            "show-cwd",
        ))
        .child(
            Field::new()
                .label("Refresh (ms)")
                .control(
                    NumberField::new(&s.refresh_field)
                        .label("Refresh")
                        .range(500.0..=10_000.0)
                        .integer()
                        .step(250.0)
                        .stepper(true)
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.refresh_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                st.settings.footer.refresh_ms = (v as u64).clamp(500, 10_000);
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("footer-refresh"),
                )
                .build(k),
        )
        .child(section_title(k, "Module order"));
    for (idx, id) in order.iter().enumerate() {
        let label = match id.as_str() {
            "git" => "Git",
            "opencode" => "Agent",
            "sys" => "PC stats",
            "cwd" => "Path (CWD)",
            other => other,
        };
        let last = order.len().saturating_sub(1);
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(label).font(CAPTION).color(k.c.text_muted).grow(1.0))
                .child(
                    Button::new("Up")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| move_module(st, idx, -1))
                        .build(k)
                        .key(format!("module-up-{id}")),
                )
                .child(
                    Button::new("Down")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |st: &mut State| move_module(st, idx, 1))
                        .build(k)
                        .key(format!("module-down-{id}")),
                ),
        );
        let _ = last;
    }
    body
}

fn window_body(s: &State, k: &Kit) -> El {
    let quake = s.quake_recorder.clone();
    col()
        .key("settings-window")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Window & Tray"))
        .child(unavailable_toggle(
            k,
            "Windows 11 mica backdrop (title bar)",
            s.settings.window.acrylic,
            "window-acrylic",
        ))
        .child(toggle(
            k,
            "Check for updates on startup",
            s.settings.window.check_updates_on_startup,
            |st| {
                st.settings.window.check_updates_on_startup =
                    !st.settings.window.check_updates_on_startup;
            },
            "check-updates",
        ))
        .child(
            Button::new("Check for updates")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.check_for_updates())
                .build(k)
                .key("check-updates-now"),
        )
        .child(
            Field::new()
                .label("Width")
                .control(
                    NumberField::new(&s.window_w_field)
                        .label("Width")
                        .range(640.0..=4000.0)
                        .integer()
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.window_w_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                st.settings.window.width = (v as f32).clamp(640.0, 4000.0);
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("window-width"),
                )
                .build(k),
        )
        .child(
            Field::new()
                .label("Height")
                .control(
                    NumberField::new(&s.window_h_field)
                        .label("Height")
                        .range(400.0..=3000.0)
                        .integer()
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.window_h_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                st.settings.window.height = (v as f32).clamp(400.0, 3000.0);
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("window-height"),
                )
                .build(k),
        )
        .child(toggle(
            k,
            "Enable system tray icon",
            s.settings.tray.enabled,
            |st| st.settings.tray.enabled = !st.settings.tray.enabled,
            "tray-enabled",
        ))
        .child(toggle(
            k,
            "Minimize to tray",
            s.settings.tray.minimize_to_tray,
            |st| st.settings.tray.minimize_to_tray = !st.settings.tray.minimize_to_tray,
            "tray-minimize",
        ))
        .child(toggle(
            k,
            "Close button hides to tray (quit via tray menu)",
            s.settings.tray.close_to_tray,
            |st| st.settings.tray.close_to_tray = !st.settings.tray.close_to_tray,
            "tray-close",
        ))
        .child(
            text("Acrylic/Mica is not available in the Rune build. Update checks look up GitHub Releases only.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(section_title(k, "Quake dropdown (global hotkey)"))
        .child(toggle(
            k,
            "Enable (summons the terminal from any app)",
            s.settings.quake.enabled,
            |st| st.settings.quake.enabled = !st.settings.quake.enabled,
            "quake-enabled",
        ))
        .child(
            Field::new()
                .label("Hotkey")
                .control(
                    ShortcutRecorder::new("quake-hotkey", &quake, |st: &mut State| {
                        &mut st.quake_recorder
                    })
                    .label("Quake hotkey")
                    .on_change(|st: &mut State, shortcut, _| {
                        if let Some(sc) = shortcut {
                            st.settings.quake.hotkey = shortcut_to_electron(sc);
                        }
                        st.persist_settings();
                        Ok(())
                    })
                    .build(k)
                    .key("quake-hotkey"),
                )
                .build(k),
        )
        .child(
            Field::new()
                .label("Height (%)")
                .control(
                    NumberField::new(&s.quake_h_field)
                        .label("Height")
                        .range(20.0..=90.0)
                        .integer()
                        .width(None)
                        .on_edit(|st: &mut State| &mut st.quake_h_field)
                        .on_change(|st: &mut State, value| {
                            if let Some(v) = value {
                                st.settings.quake.height_percent = (v as f32).clamp(20.0, 90.0);
                                st.persist_settings();
                            }
                        })
                        .build(k)
                        .key("quake-height"),
                )
                .build(k),
        )
        .child(toggle(
            k,
            "Hide when focus is lost",
            s.settings.quake.hide_on_focus_loss,
            |st| st.settings.quake.hide_on_focus_loss = !st.settings.quake.hide_on_focus_loss,
            "quake-hide",
        ))
        .child(
            text("Quake uses a global hotkey. Ctrl+` toggles the window while it is focused.")
                .font(CAPTION)
                .color(k.c.text_muted),
        )
        .child(section_title(k, "Explorer"))
        .children(explorer_section(s, k))
}

fn explorer_section(s: &State, k: &Kit) -> Vec<El> {
    if !session::explorer_menu_supported() {
        return vec![
            text("Explorer context menu install is available on Windows.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("explorer-unavailable"),
        ];
    }
    let registered = session::is_explorer_registered();
    let status = if registered {
        "Folder, folder background, and drive right-click open a new tab here."
    } else if s.settings.window.explorer_context_menu {
        "Registration looks stale (the app may have moved). Toggle off and on again."
    } else {
        "Explorer does not offer Open in involvex-term."
    };
    vec![
        toggle(
            k,
            "Add Open in involvex-term to the Explorer context menu",
            s.settings.window.explorer_context_menu,
            |st: &mut State| {
                let want = !st.settings.window.explorer_context_menu;
                match session::set_explorer_registered(want) {
                    Ok(()) => {
                        st.settings.window.explorer_context_menu = want;
                        st.settings_note = if want {
                            "Installed the Explorer context menu for this user.".to_string()
                        } else {
                            "Removed the Explorer context menu.".to_string()
                        };
                    }
                    Err(e) => {
                        st.settings_note = format!("Explorer registration failed: {e}");
                    }
                }
            },
            "explorer-register",
        ),
        text(status.to_string())
            .font(CAPTION)
            .color(k.c.text_muted)
            .key("explorer-register-status"),
        text("Classic menu under Show more options. Installed builds also get the Windows 11 top-level entry from the sparse package; the portable exe uses this classic menu.")
            .font(CAPTION)
            .color(k.c.text_muted)
            .key("explorer-register-hint"),
    ]
}

fn agent_body(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let opts: Vec<SelectOption> = s
        .settings
        .agent
        .tools
        .iter()
        .map(|t| SelectOption::new(t.id.clone(), format!("{} ({})", t.name, t.label)))
        .collect();
    let mut body = col()
        .key("settings-agent")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Coding agent"))
        .child(
            text("The tab-bar button and the agent hotkey launch the active tool.")
                .font(CAPTION)
                .color(k.c.text_muted),
        )
        .child(labeled_select(
            k,
            layer,
            "Active agent",
            "agent-active",
            &opts,
            Some(s.settings.agent.active_id.as_str()),
            &select_of(s, "agent-active"),
            |st, id, _| {
                st.settings.agent.active_id = id.to_string();
                st.persist_settings();
            },
        ));
    for (i, edit) in s.agent_edits.iter().enumerate() {
        let id = edit.id.clone();
        body = body.child(
            col()
                .key(format!("agent-tool-{id}"))
                .w_full()
                .gap(8.0)
                .child(section_title(k, &edit.name))
                .child(labeled_input_owned(
                    k,
                    "Label",
                    &edit.label,
                    "Tab bar (max 4)",
                    format!("agent-label-{id}"),
                    move |st| agent_label_mut(st, i),
                ))
                .child(labeled_input_owned(
                    k,
                    "Command",
                    &edit.command,
                    "Launch command",
                    format!("agent-command-{id}"),
                    move |st| agent_command_mut(st, i),
                ))
                .child(labeled_input_owned(
                    k,
                    "Continue",
                    &edit.continue_command,
                    "optional",
                    format!("agent-continue-{id}"),
                    move |st| agent_continue_mut(st, i),
                )),
        );
    }
    body.child(
        Button::new("Reset agents to defaults")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut State| {
                st.settings.agent.tools = session::default_agent_tools();
                st.settings.agent.active_id = "opencode".into();
                st.sync_settings_edits();
                st.persist_settings();
            })
            .build(k)
            .key("reset-agents"),
    )
    .child(section_title(k, "Pane labels"))
    .child(toggle(
        k,
        "Show agent session titles on tabs and panes",
        s.settings.agent.show_pane_labels,
        |st| st.settings.agent.show_pane_labels = !st.settings.agent.show_pane_labels,
        "show-pane-labels",
    ))
    .child(section_title(k, "Agent env hooks"))
    .child(toggle(
        k,
        "Inject session env on PTY spawn",
        s.settings.agent.env_hooks.enabled,
        |st| {
            st.settings.agent.env_hooks.enabled = !st.settings.agent.env_hooks.enabled;
        },
        "env-hooks",
    ))
    .child(toggle(
        k,
        "Include git context (branch, dirty, ahead/behind, remote)",
        s.settings.agent.env_hooks.include_git,
        |st| {
            st.settings.agent.env_hooks.include_git = !st.settings.agent.env_hooks.include_git;
        },
        "env-hooks-git",
    ))
}

fn plugins_body(s: &State, k: &Kit) -> El {
    let mut body = col()
        .key("settings-plugins")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Local plugins"))
        .child(
            text("Plugin loader is not available in the Rune build. Enable and trusted names still persist in settings.json.")
                .font(CAPTION)
                .color(k.c.text_muted),
        )
        .child(unavailable_toggle(
            k,
            "Enable plugins",
            s.settings.plugins.enabled,
            "plugins-enabled",
        ));
    let found = list_plugin_candidates();
    if found.is_empty() {
        body = body.child(
            text("No plugin folders with index.mjs under ~/.involvex-term/plugins.")
                .font(CAPTION)
                .color(k.c.text_muted),
        );
    } else {
        for name in found {
            body = body.child(
                text(format!("Found: {name}"))
                    .font(CAPTION)
                    .color(k.c.text_base),
            );
        }
    }
    body
}

fn sync_body(s: &State, k: &Kit) -> El {
    let status = &s.sync.status;
    let who = status
        .login
        .clone()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "GitHub".into());
    let mut status_line = if status.linked {
        format!(
            "Signed in as {who} · last sync {}",
            session::format_sync_time(status.last_synced_at)
        )
    } else {
        "Not linked".into()
    };
    if status.linked && status.gist_id.is_none() {
        status_line.push_str(" · push to create gist");
    }

    let mut body = col()
        .key("settings-sync")
        .w_full()
        .gap(SETTINGS_GAP)
        .child(section_title(k, "Gist sync"))
        .child(
            text("Syncs theme, hotkeys, snippets, and other portable prefs via a private gist.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-hint"),
        )
        .child(
            text("Window size, start directory, custom shell paths, and clipboard history stay local unless you opt in below.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-hint-local"),
        )
        .child(
            text(status_line)
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-status"),
        );

    if let Some(url) = status.gist_url.clone() {
        body = body.child(
            Button::new("Open gist")
                .variant(ButtonVariant::Ghost)
                .on_press(move |_st: &mut State| {
                    let _ = session::open_target(&url);
                })
                .build(k)
                .key("sync-open-gist"),
        );
    }

    if status.linked
        && s.sync
            .validation
            .as_ref()
            .is_some_and(|v| v.state == session::SyncTokenState::Invalid)
    {
        body = body.child(
            text("Stored GitHub token was rejected — Unlink and Sign in again.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-token-invalid"),
        );
    }
    if status.linked
        && s.sync
            .validation
            .as_ref()
            .is_some_and(|v| v.state == session::SyncTokenState::Unknown)
    {
        body = body.child(
            text("Couldn't reach GitHub to check the token — Push will verify it anyway.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-token-unknown"),
        );
    }

    if !status.client_id_configured && !status.linked {
        body = body.child(labeled_input(
            k,
            "GitHub OAuth client ID (Device Flow)",
            &s.sync.client_id_edit,
            "Iv23…",
            "sync-client-id",
            |st| &mut st.sync.client_id_edit,
        ));
        if !s.sync.busy {
            body = body.child(
                Button::new("Save client ID")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.save_sync_client_id())
                    .build(k)
                    .key("sync-client-id-save"),
            );
        }
    }

    if let (Some(code), Some(uri)) = (s.sync.pending_code.as_ref(), s.sync.pending_uri.as_ref()) {
        let waiting = if s.sync.busy {
            " — waiting for authorization…"
        } else {
            ""
        };
        body = body.child(
            text(format!("Enter code {code} at {uri}{waiting}"))
                .font(CAPTION)
                .color(k.c.text_base)
                .key("sync-device"),
        );
    }

    if !s.sync.message.is_empty() {
        body = body.child(
            text(s.sync.message.clone())
                .font(CAPTION)
                .color(k.c.text_muted)
                .key("sync-message"),
        );
    }

    if let Some(remote_at) = s.sync.confirm_remote_at {
        body = body.child(
            text(format!(
                "Remote updated: {}",
                session::format_sync_time(Some(remote_at))
            ))
            .font(CAPTION)
            .color(k.c.text_muted)
            .key("sync-overwrite-detail"),
        );
        if !s.sync.busy {
            body = body.child(
                row()
                    .gap(8.0)
                    .child(
                        Button::new("Overwrite")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut State| st.start_sync_push(true))
                            .build(k)
                            .key("sync-overwrite"),
                    )
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut State| st.dismiss_sync_overwrite())
                            .build(k)
                            .key("sync-overwrite-cancel"),
                    ),
            );
        }
    }

    body = body.child(toggle(
        k,
        "Include recent directories and commands in gist sync (clipboard history never leaves this machine)",
        s.settings.sync.include_shell_memory,
        |st| {
            st.settings.sync.include_shell_memory = !st.settings.sync.include_shell_memory;
        },
        "sync-shell-memory",
    ));

    let mut actions = row().gap(8.0);
    if !status.linked {
        if !s.sync.busy {
            actions = actions.child(
                Button::new("Sign in with GitHub…")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.start_sync_login())
                    .build(k)
                    .key("sync-signin"),
            );
        }
    } else if !s.sync.busy && s.sync.confirm_remote_at.is_none() {
        actions = actions
            .child(
                Button::new("Push")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.start_sync_push(false))
                    .build(k)
                    .key("sync-push"),
            )
            .child(
                Button::new("Pull")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.start_sync_pull())
                    .build(k)
                    .key("sync-pull"),
            )
            .child(
                Button::new("Unlink")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.start_sync_unlink())
                    .build(k)
                    .key("sync-unlink"),
            );
    }
    if s.sync.pending_code.is_some() {
        actions = actions.child(
            Button::new("Cancel login")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.cancel_sync_login())
                .build(k)
                .key("sync-cancel-login"),
        );
    }
    body = body.child(actions);

    body.child(section_title(k, "Backup & updates"))
        .child(toggle(
            k,
            "Check for updates on startup",
            s.settings.window.check_updates_on_startup,
            |st| {
                st.settings.window.check_updates_on_startup =
                    !st.settings.window.check_updates_on_startup;
            },
            "sync-check-updates",
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Export settings…")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State, tx: &mut Tx| {
                            st.persist_settings();
                            let options = FileDialogOptions {
                                title: "Export settings".into(),
                                ..Default::default()
                            }
                            .filter("JSON", &["json"]);
                            tx.save_file(options, |st: &mut State, result, _| match result {
                                Ok(Some(path)) => {
                                    match std::fs::copy(session::settings_path(), &path) {
                                        Ok(_) => {
                                            st.settings_note =
                                                format!("Exported settings to {}", path.display());
                                        }
                                        Err(e) => {
                                            st.settings_note = format!("Export failed: {e}");
                                        }
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => st.settings_note = format!("Export failed: {e}"),
                            });
                        })
                        .build(k)
                        .key("export-settings"),
                )
                .child(
                    Button::new("Import settings…")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|_st: &mut State, tx: &mut Tx| {
                            let options = FileDialogOptions {
                                title: "Import settings".into(),
                                ..Default::default()
                            }
                            .filter("JSON", &["json"]);
                            tx.open_file(options, |st: &mut State, result, _| match result {
                                Ok(Some(path)) => match std::fs::read_to_string(&path) {
                                    Ok(text) => {
                                        if let Err(e) =
                                            std::fs::write(session::settings_path(), text)
                                        {
                                            st.settings_note = format!("Import failed: {e}");
                                        } else {
                                            st.reload_settings_from_disk();
                                            let _ = session::bump_local_updated_at();
                                            st.settings_note = "Imported settings".into();
                                        }
                                    }
                                    Err(e) => st.settings_note = format!("Import failed: {e}"),
                                },
                                Ok(None) => {}
                                Err(e) => st.settings_note = format!("Import failed: {e}"),
                            });
                        })
                        .build(k)
                        .key("import-settings"),
                ),
        )
        .child(
            Button::new("Check for updates")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.check_for_updates())
                .build(k)
                .key("sync-check-updates-now"),
        )
        .child(
            text("Looks up the latest GitHub Release. Download and install stay Later.")
                .font(CAPTION)
                .color(k.c.text_muted),
        )
}

fn reserved_hotkey(spec: &str) -> bool {
    matches!(
        spec,
        "Ctrl+L" | "Ctrl+G" | "Ctrl+P" | "Tab" | "Ctrl+l" | "Ctrl+g" | "Ctrl+p"
    )
}

fn select_of(s: &State, key: &str) -> rune_kit::SelectState {
    s.select_states.get(key).copied().unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn labeled_select(
    k: &Kit,
    layer: &mut Vec<El>,
    label: &str,
    key: &str,
    options: &[SelectOption],
    current: Option<&str>,
    state: &rune_kit::SelectState,
    on_choose: impl Fn(&mut State, &str, &mut Tx) + Clone + 'static,
) -> El {
    let key_owned = key.to_string();
    Field::new()
        .label(label)
        .control(
            Select::options(key, options.iter().cloned())
                .appearance(SelectAppearance::Field)
                .fill()
                .current(current)
                .label(label)
                .open_state(state, move |st: &mut State| st.select_state(&key_owned))
                .on_choose(on_choose)
                .build(k, layer),
        )
        .build(k)
}

fn section_title(k: &Kit, title: &str) -> El {
    text(title.to_string()).font(SECTION).color(k.c.text_base)
}

fn labeled_input(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    key: &str,
    on_edit: impl Fn(&mut State) -> &mut TextEdit + Clone + 'static,
) -> El {
    labeled_input_owned(k, label, edit, placeholder, key.to_string(), on_edit)
}

fn labeled_input_owned(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    key: String,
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
                .build(k)
                .key(key),
        )
        .build(k)
}

fn toggle(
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

fn unavailable_toggle(k: &Kit, label: &str, checked: bool, key: &'static str) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            Switch::new(checked)
                .label(format!("{label} (not available in the Rune build)"))
                .disabled(true)
                .build(k)
                .key(key),
        )
        .child(
            text("This control is kept so settings.json stays compatible with Electron.")
                .font(CAPTION)
                .color(k.c.text_muted)
                .key(format!("{key}-unavailable")),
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

fn profile_name_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.profile_edits.len().saturating_sub(1));
    &mut st.profile_edits[i].name
}
fn profile_command_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.profile_edits.len().saturating_sub(1));
    &mut st.profile_edits[i].command
}
fn profile_args_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.profile_edits.len().saturating_sub(1));
    &mut st.profile_edits[i].args
}
fn profile_env_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.profile_edits.len().saturating_sub(1));
    &mut st.profile_edits[i].env
}
fn project_path_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.project_edits.len().saturating_sub(1));
    &mut st.project_edits[i].path
}
fn quick_label_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.quick_edits.len().saturating_sub(1));
    &mut st.quick_edits[i].label
}
fn quick_command_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.quick_edits.len().saturating_sub(1));
    &mut st.quick_edits[i].command
}
fn agent_label_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.agent_edits.len().saturating_sub(1));
    &mut st.agent_edits[i].label
}
fn agent_command_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.agent_edits.len().saturating_sub(1));
    &mut st.agent_edits[i].command
}
fn agent_continue_mut(st: &mut State, i: usize) -> &mut TextEdit {
    let i = i.min(st.agent_edits.len().saturating_sub(1));
    &mut st.agent_edits[i].continue_command
}

fn move_profile(st: &mut State, i: usize, dir: i32) {
    let j = i as i32 + dir;
    if j < 0 || j as usize >= st.profile_edits.len() {
        return;
    }
    st.profile_edits.swap(i, j as usize);
    st.apply_settings_live();
}

fn move_module(st: &mut State, i: usize, dir: i32) {
    if st.settings.footer.modules_order.is_empty() {
        st.settings.footer.modules_order =
            vec!["git".into(), "opencode".into(), "sys".into(), "cwd".into()];
    }
    let j = i as i32 + dir;
    if j < 0 || j as usize >= st.settings.footer.modules_order.len() {
        return;
    }
    st.settings.footer.modules_order.swap(i, j as usize);
    st.persist_settings();
}
