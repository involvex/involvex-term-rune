//! Saved hotkey map: match chrome chords and keep Ctrl+L/G/P and Tab with the shell.

use rune::{Key, KeyEvent};

use crate::State;

pub const HOTKEY_ACTIONS: &[(&str, &str)] = &[
    ("new-tab", "New tab"),
    ("close-tab", "Close tab"),
    ("next-tab", "Next tab"),
    ("prev-tab", "Previous tab"),
    ("duplicate-tab", "Duplicate tab"),
    ("settings", "Open settings"),
    ("find", "Find in terminal"),
    ("palette", "Command palette"),
    ("opencode", "Open agent"),
    ("split-pane", "Split pane (horizontal)"),
    ("split-pane-vertical", "Split pane (vertical)"),
    ("close-pane", "Close pane"),
    ("zoom-in", "Zoom in"),
    ("zoom-out", "Zoom out"),
    ("zoom-reset", "Zoom reset"),
    ("clear-buffer", "Clear buffer"),
    ("paste-history", "Paste from clipboard history"),
    ("mark-prompt", "Mark prompt"),
    ("prev-mark", "Previous mark"),
    ("next-mark", "Next mark"),
    ("check-updates", "Check for updates"),
    ("toggle-app", "Toggle app visibility"),
    ("ssh-connect", "SSH connect"),
    ("sftp-explorer", "SFTP explorer"),
    ("focus-next-pane", "Focus next pane"),
    ("focus-prev-pane", "Focus previous pane"),
    ("resize-split-grow", "Grow focused pane"),
    ("resize-split-shrink", "Shrink focused pane"),
    ("move-tab-left", "Move tab left"),
    ("move-tab-right", "Move tab right"),
];

pub fn electron_to_accel(spec: &str) -> String {
    spec.split('+')
        .map(|part| {
            let p = part.trim();
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => "ctrl".into(),
                "alt" | "option" => "alt".into(),
                "shift" => "shift".into(),
                "meta" | "cmd" | "win" | "super" => "super".into(),
                "," => "comma".into(),
                "=" | "plus" => "equal".into(),
                "-" => "minus".into(),
                "`" => "backquote".into(),
                other => other.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub fn shortcut_to_electron(shortcut: &rune::Shortcut) -> String {
    shortcut
        .to_string()
        .split('+')
        .map(|part| match part {
            "ctrl" => "Ctrl".into(),
            "alt" => "Alt".into(),
            "shift" => "Shift".into(),
            "super" => "Meta".into(),
            other => electron_key_label(other),
        })
        .collect::<Vec<String>>()
        .join("+")
}

fn electron_key_label(name: &str) -> String {
    match name {
        "comma" => ",".into(),
        "equal" => "=".into(),
        "minus" => "-".into(),
        "backquote" => "`".into(),
        "tab" => "Tab".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        other if other.len() == 1 => other.to_ascii_uppercase(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => other.to_string(),
            }
        }
    }
}

pub fn shell_reserved(ev: &KeyEvent) -> bool {
    let ctrl = ev.mods.cmd || ev.mods.ctrl;
    if ctrl && !ev.mods.shift && !ev.mods.alt {
        if matches!(
            ev.key,
            Key::Command('l') | Key::Command('g') | Key::Command('p')
        ) {
            return true;
        }
        if matches!(&ev.key, Key::Text(t) if matches!(t.to_ascii_lowercase().as_str(), "l" | "g" | "p"))
        {
            return true;
        }
    }
    matches!(ev.key, Key::Tab) && !ctrl && !ev.mods.alt
}

fn named_key(raw: &str) -> String {
    match raw {
        "," => "comma".into(),
        "=" | "+" => "equal".into(),
        "-" => "minus".into(),
        "`" => "backquote".into(),
        other => other.to_ascii_lowercase(),
    }
}

fn event_key_name(ev: &KeyEvent) -> Option<String> {
    match &ev.key {
        Key::Command(c) => Some(named_key(&c.to_string())),
        Key::Text(t) => {
            let t = t.trim();
            if t.is_empty() {
                None
            } else {
                Some(named_key(t))
            }
        }
        Key::Tab => Some("tab".into()),
        Key::Up => Some("up".into()),
        Key::Down => Some("down".into()),
        Key::Left => Some("left".into()),
        Key::Right => Some("right".into()),
        Key::Enter => Some("enter".into()),
        Key::Escape => Some("escape".into()),
        Key::Function(n) => Some(format!("f{n}")),
        _ => None,
    }
}

pub fn hotkey_matches(ev: &KeyEvent, spec: &str) -> bool {
    if spec.trim().is_empty() {
        return false;
    }
    let mut want_ctrl = false;
    let mut want_alt = false;
    let mut want_shift = false;
    let mut want_meta = false;
    let mut want_key = None;
    for part in spec.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" => want_ctrl = true,
            "alt" | "option" => want_alt = true,
            "shift" => want_shift = true,
            "meta" | "win" | "super" => want_meta = true,
            "," => want_key = Some("comma".into()),
            "=" | "plus" => want_key = Some("equal".into()),
            "-" => want_key = Some("minus".into()),
            "`" => want_key = Some("backquote".into()),
            other => want_key = Some(other.to_string()),
        }
    }
    let Some(want_key) = want_key else {
        return false;
    };
    let ctrl = ev.mods.cmd || ev.mods.ctrl;
    if want_ctrl != ctrl || want_alt != ev.mods.alt || want_shift != ev.mods.shift {
        return false;
    }
    if want_meta && !ev.mods.cmd {
        return false;
    }
    event_key_name(ev).as_deref() == Some(want_key.as_str())
}

pub fn matched_action(s: &State, ev: &KeyEvent) -> Option<String> {
    if shell_reserved(ev) {
        return None;
    }
    for (id, _) in HOTKEY_ACTIONS {
        if let Some(spec) = s.settings.hotkeys.get(*id)
            && hotkey_matches(ev, spec)
        {
            return Some((*id).to_string());
        }
    }
    None
}

pub fn chrome_owns(s: &State, ev: &KeyEvent) -> bool {
    matched_action(s, ev).is_some()
}

pub fn dispatch(s: &mut State, ev: &KeyEvent) -> bool {
    let Some(action) = matched_action(s, ev) else {
        return false;
    };
    s.ensure_shells();
    match action.as_str() {
        "new-tab" => s.new_tab(),
        "close-tab" => s.close_tab(s.active_tab),
        "next-tab" => s.cycle_tab(1),
        "prev-tab" => s.cycle_tab(-1),
        "duplicate-tab" => s.duplicate_tab(),
        "settings" => s.open_settings(),
        "find" => s.open_find(),
        "palette" => s.open_palette(),
        "opencode" => s.launch_agent(None),
        "split-pane" => s.split_focused(session::SplitDir::Horizontal),
        "split-pane-vertical" => s.split_focused(session::SplitDir::Vertical),
        "close-pane" => s.close_focused_pane(),
        "zoom-in" => s.zoom_font(1.0),
        "zoom-out" => s.zoom_font(-1.0),
        "zoom-reset" => s.zoom_reset(),
        "clear-buffer" => s.clear_focused_buffer(),
        "paste-history" => s.open_clipboard_history(),
        "toggle-app" => crate::shell::request(crate::shell::ShellRequest::ToggleApp),
        "ssh-connect" => s.open_connect_dialog(),
        "sftp-explorer" => s.open_explorer(),
        "focus-next-pane" => s.focus_next_pane(),
        "focus-prev-pane" => s.focus_prev_pane(),
        "resize-split-grow" => s.resize_focused_split(1),
        "resize-split-shrink" => s.resize_focused_split(-1),
        "move-tab-left" => s.move_tab(-1),
        "move-tab-right" => s.move_tab(1),
        "check-updates" => s.check_for_updates(),
        // Persist-only actions: consume the chord so it does not reach the shell.
        "mark-prompt" | "prev-mark" | "next-mark" => {}
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn ev(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn default_palette_chord_matches() {
        let mods = Mods {
            cmd: true,
            ctrl: true,
            shift: true,
            ..Mods::NONE
        };
        assert!(hotkey_matches(&ev(Key::Command('p'), mods), "Ctrl+Shift+P"));
        assert!(!hotkey_matches(
            &ev(
                Key::Command('p'),
                Mods {
                    cmd: true,
                    ctrl: true,
                    ..Mods::NONE
                }
            ),
            "Ctrl+Shift+P"
        ));
    }

    #[test]
    fn default_settings_and_zoom_chords_match() {
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(hotkey_matches(&ev(Key::Command(','), ctrl), "Ctrl+,"));
        assert!(hotkey_matches(&ev(Key::Text(",".into()), ctrl), "Ctrl+,"));
        assert!(hotkey_matches(&ev(Key::Command('='), ctrl), "Ctrl+="));
        assert!(hotkey_matches(&ev(Key::Command('-'), ctrl), "Ctrl+-"));
        assert!(hotkey_matches(&ev(Key::Command('0'), ctrl), "Ctrl+0"));
        assert!(hotkey_matches(
            &ev(
                Key::Command('`'),
                Mods {
                    alt: true,
                    ..Mods::NONE
                }
            ),
            "Alt+`"
        ));
    }

    #[test]
    fn shell_keeps_ctrl_l_g_p_and_tab() {
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(shell_reserved(&ev(Key::Command('l'), ctrl)));
        assert!(shell_reserved(&ev(Key::Command('g'), ctrl)));
        assert!(shell_reserved(&ev(Key::Command('p'), ctrl)));
        assert!(shell_reserved(&ev(Key::Tab, Mods::NONE)));
        assert!(!shell_reserved(&ev(
            Key::Tab,
            Mods {
                cmd: true,
                ctrl: true,
                ..Mods::NONE
            }
        )));
    }

    #[test]
    fn toggle_app_chord_is_owned_by_chrome() {
        let mut state = crate::State {
            bootstrapped: true,
            ..crate::State::default()
        };
        state
            .settings
            .hotkeys
            .insert("toggle-app".into(), "Ctrl+`".into());
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(dispatch(&mut state, &ev(Key::Command('`'), ctrl)));
    }

    #[test]
    fn pane_focus_chords_match_and_ctrl_arrows_stay_with_the_shell() {
        let mut state = crate::State {
            bootstrapped: true,
            ..crate::State::default()
        };
        state.settings.hotkeys = session::default_hotkeys();
        let ctrl_alt = Mods {
            cmd: true,
            ctrl: true,
            alt: true,
            ..Mods::NONE
        };
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(hotkey_matches(&ev(Key::Right, ctrl_alt), "Ctrl+Alt+Right"));
        assert!(hotkey_matches(&ev(Key::Left, ctrl_alt), "Ctrl+Alt+Left"));
        assert!(chrome_owns(&state, &ev(Key::Right, ctrl_alt)));
        assert!(chrome_owns(&state, &ev(Key::Left, ctrl_alt)));
        assert!(!chrome_owns(&state, &ev(Key::Right, ctrl)));
        assert!(!chrome_owns(&state, &ev(Key::Left, ctrl)));
        assert!(!shell_reserved(&ev(Key::Right, ctrl)));
        assert!(hotkey_matches(
            &ev(Key::Command('='), ctrl_alt),
            "Ctrl+Alt+="
        ));
        assert!(hotkey_matches(
            &ev(Key::Command('-'), ctrl_alt),
            "Ctrl+Alt+-"
        ));
        assert!(chrome_owns(&state, &ev(Key::Command('='), ctrl_alt)));
        assert!(chrome_owns(&state, &ev(Key::Command('-'), ctrl_alt)));
        assert_eq!(
            matched_action(&state, &ev(Key::Command('='), ctrl)).as_deref(),
            Some("zoom-in")
        );
        assert_eq!(
            matched_action(&state, &ev(Key::Command('-'), ctrl)).as_deref(),
            Some("zoom-out")
        );
    }

    #[test]
    fn move_tab_chords_match_and_do_not_steal_shell_or_pane_focus() {
        let mut state = crate::State {
            bootstrapped: true,
            ..crate::State::default()
        };
        state.settings.hotkeys = session::default_hotkeys();
        let ctrl_alt_shift = Mods {
            cmd: true,
            ctrl: true,
            alt: true,
            shift: true,
            ..Mods::NONE
        };
        let ctrl_alt = Mods {
            cmd: true,
            ctrl: true,
            alt: true,
            ..Mods::NONE
        };
        let ctrl_shift = Mods {
            cmd: true,
            ctrl: true,
            shift: true,
            ..Mods::NONE
        };
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(hotkey_matches(
            &ev(Key::Left, ctrl_alt_shift),
            "Ctrl+Alt+Shift+Left"
        ));
        assert!(hotkey_matches(
            &ev(Key::Right, ctrl_alt_shift),
            "Ctrl+Alt+Shift+Right"
        ));
        assert_eq!(
            matched_action(&state, &ev(Key::Left, ctrl_alt_shift)).as_deref(),
            Some("move-tab-left")
        );
        assert_eq!(
            matched_action(&state, &ev(Key::Right, ctrl_alt_shift)).as_deref(),
            Some("move-tab-right")
        );
        assert_eq!(
            matched_action(&state, &ev(Key::Left, ctrl_alt)).as_deref(),
            Some("focus-prev-pane")
        );
        assert!(!chrome_owns(&state, &ev(Key::Left, ctrl)));
        assert!(!chrome_owns(&state, &ev(Key::Right, ctrl)));
        assert!(!chrome_owns(&state, &ev(Key::Left, ctrl_shift)));
        assert!(!chrome_owns(&state, &ev(Key::Right, ctrl_shift)));
        assert!(!shell_reserved(&ev(Key::Left, ctrl_alt_shift)));
        assert!(!shell_reserved(&ev(Key::Right, ctrl_alt_shift)));
    }
}
