//! Ctrl+Shift+P command palette overlay.

use rune::{El, Key, KeyEvent, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};

use crate::{PaletteAction, PaletteItem, State};

const FONT_TITLE: TextStyle = TextStyle::new(13.0, 560.0).lh(18.0);
const FONT_HINT: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);

fn hotkey_hint(s: &State, id: &str, fallback: &str) -> String {
    s.settings
        .hotkeys
        .get(id)
        .cloned()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

pub fn catalog(s: &State) -> Vec<PaletteItem> {
    if s.palette_clipboard {
        return clipboard_catalog(s);
    }
    let mut items = vec![
        item(
            "cmd:new-tab",
            "New tab",
            hotkey_hint(s, "new-tab", "Ctrl+Shift+T"),
            PaletteAction::NewTab,
        ),
        item(
            "cmd:close-tab",
            "Close active tab",
            hotkey_hint(s, "close-tab", "Ctrl+Shift+W"),
            PaletteAction::CloseTab,
        ),
        item(
            "cmd:rename-tab",
            "Rename tab…",
            "tab",
            PaletteAction::RenameTab,
        ),
        item(
            "cmd:reset-tab-title",
            "Reset title",
            "tab",
            PaletteAction::ResetTabTitle,
        ),
        item(
            "cmd:pin-tab",
            if s.tab_is_pinned(s.active_tab) {
                "Unpin tab"
            } else {
                "Pin tab"
            },
            "tab",
            PaletteAction::TogglePinTab,
        ),
        item(
            "cmd:move-tab-left",
            "Move tab left",
            hotkey_hint(s, "move-tab-left", "Ctrl+Alt+Shift+Left"),
            PaletteAction::MoveTabLeft,
        ),
        item(
            "cmd:move-tab-right",
            "Move tab right",
            hotkey_hint(s, "move-tab-right", "Ctrl+Alt+Shift+Right"),
            PaletteAction::MoveTabRight,
        ),
        item(
            "cmd:split-pane",
            "Split pane horizontally",
            hotkey_hint(s, "split-pane", "Shift+Alt+D"),
            PaletteAction::SplitH,
        ),
        item(
            "cmd:split-pane-vertical",
            "Split pane vertically",
            hotkey_hint(s, "split-pane-vertical", "Shift+Alt+V"),
            PaletteAction::SplitV,
        ),
        item(
            "cmd:close-pane",
            "Close active pane",
            hotkey_hint(s, "close-pane", "Shift+Alt+C"),
            PaletteAction::ClosePane,
        ),
        item(
            "cmd:settings",
            "Open settings",
            hotkey_hint(s, "settings", "Ctrl+,"),
            PaletteAction::OpenSettings,
        ),
        item(
            "cmd:check-updates",
            "Check for updates",
            hotkey_hint(s, "check-updates", "Ctrl+Shift+U"),
            PaletteAction::CheckUpdates,
        ),
        item(
            "cmd:find",
            "Find in terminal…",
            hotkey_hint(s, "find", "Ctrl+Shift+F"),
            PaletteAction::OpenFind,
        ),
        item(
            "cmd:snippets",
            "Command snippets…",
            "Settings",
            PaletteAction::OpenSnippets,
        ),
        item(
            "cmd:ssh-connect",
            "SSH connect…",
            hotkey_hint(s, "ssh-connect", "Ctrl+Shift+S"),
            PaletteAction::OpenSshConnect,
        ),
        item(
            "cmd:sftp-explorer",
            "SFTP explorer",
            hotkey_hint(s, "sftp-explorer", "Ctrl+Shift+E"),
            PaletteAction::OpenSftpExplorer,
        ),
        item(
            "cmd:opencode",
            "Open agent",
            hotkey_hint(s, "opencode", "Ctrl+Shift+O"),
            PaletteAction::OpenCode,
        ),
        item(
            "cmd:opencode-continue",
            "Continue OpenCode",
            s.status
                .oc_tab_title
                .clone()
                .unwrap_or_else(|| "latest session".into()),
            PaletteAction::ContinueOpenCode(s.status.oc_session_id.clone()),
        ),
        item(
            "cmd:toggle-git",
            if s.settings.footer.show_git {
                "Hide Git status"
            } else {
                "Show Git status"
            },
            "footer",
            PaletteAction::ToggleGit,
        ),
        item(
            "cmd:toggle-agent",
            if s.settings.footer.show_opencode {
                "Hide OpenCode status"
            } else {
                "Show OpenCode status"
            },
            "footer",
            PaletteAction::ToggleOc,
        ),
        item(
            "cmd:toggle-cwd",
            if s.settings.footer.show_cwd {
                "Hide path (CWD)"
            } else {
                "Show path (CWD)"
            },
            "footer",
            PaletteAction::ToggleCwd,
        ),
    ];

    for sess in &s.ssh.sessions {
        let hint = if sess.user.is_empty() {
            format!("{}:{}", sess.host, sess.port)
        } else {
            format!("{}@{}:{}", sess.user, sess.host, sess.port)
        };
        items.push(item(
            &format!("cmd:ssh-{}", sess.id),
            &format!("SSH: {}", sess.title()),
            hint,
            PaletteAction::ConnectSsh(sess.id.clone()),
        ));
    }

    for (id, title) in &s.status.oc_sessions {
        items.push(item(
            &format!("cmd:oc-session-{id}"),
            &format!("Continue session: {title}"),
            "OpenCode",
            PaletteAction::ContinueOpenCode(Some(id.clone())),
        ));
    }

    for template in session::snippet_templates_for_palette(&s.settings.terminal.snippets) {
        items.push(item(
            &session::snippet_template_palette_id(&template.id),
            &format!("Add snippet: {}", template.name),
            &template.command,
            PaletteAction::AddSnippetTemplate(template.id.clone()),
        ));
    }

    for snippet in &s.settings.terminal.snippets {
        if snippet.command.trim().is_empty() {
            continue;
        }
        let name = if snippet.name.trim().is_empty() {
            snippet.command.as_str()
        } else {
            snippet.name.as_str()
        };
        items.push(item(
            &format!("cmd:snippet-{}", snippet.id),
            &format!("Run: {name}"),
            &snippet.command,
            PaletteAction::RunSnippet {
                command: snippet.command.clone(),
                send_enter: snippet.send_enter,
            },
        ));
    }

    for (i, tab) in s.tabs.iter().enumerate() {
        let title = tab
            .custom_title
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(tab.title.as_str());
        items.push(item(
            &format!("cmd:goto-{i}"),
            &format!("Go to tab {}: {title}", i + 1),
            "",
            PaletteAction::GotoTab(i),
        ));
    }

    for (i, dir) in s
        .shell_memory
        .recent_dirs
        .iter()
        .take(session::PALETTE_RECENT_DIRS)
        .enumerate()
    {
        items.push(item(
            &format!("cmd:recent-dir-{i}-{dir}"),
            &format!("New tab in {dir}"),
            "recent",
            PaletteAction::NewTabIn(dir.clone()),
        ));
    }

    for (i, cmd) in s
        .shell_memory
        .recent_commands
        .iter()
        .take(session::PALETTE_RECENT_CMDS)
        .enumerate()
    {
        let title = if cmd.chars().count() > 64 {
            let truncated: String = cmd.chars().take(63).collect();
            format!("Recent: {truncated}…")
        } else {
            format!("Recent: {cmd}")
        };
        let id_slug: String = cmd.chars().take(40).collect();
        items.push(item(
            &format!("cmd:recent-cmd-{i}-{id_slug}"),
            &title,
            "no Enter",
            PaletteAction::WriteRecentCommand(cmd.clone()),
        ));
    }

    for branch in &s.palette_branches {
        let hint = if s.status.git_line.split('*').next().unwrap_or("").trim() == branch.as_str() {
            "current"
        } else {
            "local"
        };
        items.push(item(
            &format!("cmd:git-checkout-{branch}"),
            &format!("Checkout: {branch}"),
            hint,
            PaletteAction::GitCheckout(branch.clone()),
        ));
    }

    items
}

fn clipboard_catalog(s: &State) -> Vec<PaletteItem> {
    session::list_clipboard_ring(&s.clipboard_ring)
        .into_iter()
        .enumerate()
        .map(|(i, clip)| {
            let title = if clip.chars().count() > 64 {
                let truncated: String = clip.chars().take(63).collect();
                format!("{truncated}…")
            } else {
                clip.clone()
            };
            let id_slug: String = clip.chars().take(40).collect();
            item(
                &format!("clip:{i}:{id_slug}"),
                &title,
                "paste",
                PaletteAction::PasteClipboard(clip),
            )
        })
        .collect()
}

fn item(id: &str, title: &str, hint: impl Into<String>, action: PaletteAction) -> PaletteItem {
    PaletteItem {
        id: id.to_string(),
        title: title.to_string(),
        hint: hint.into(),
        action,
    }
}

pub fn visible(s: &State) -> Vec<PaletteItem> {
    session::filter_commands(
        catalog(s),
        &s.palette_query.text,
        &s.palette_mru,
        |c| c.id.as_str(),
        |c| c.title.as_str(),
        |c| c.hint.as_str(),
    )
}

pub fn mount(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let rows = visible(s);
    let selected = if rows.is_empty() {
        0
    } else {
        s.palette_index.min(rows.len() - 1)
    };

    let search = TextInput::new(&s.palette_query)
        .label("Command palette")
        .placeholder(if s.palette_clipboard {
            "Filter clipboard history…"
        } else {
            "Type a command, branch, session, or tab…"
        })
        .width(None)
        .on_edit(|st: &mut State| {
            st.palette_index = 0;
            &mut st.palette_query
        })
        .build(k)
        .key("palette-query");

    let mut list = col().key("palette-list").w_full().gap(2.0);
    if rows.is_empty() {
        list = list.child(
            text(if s.palette_clipboard {
                "No clipboard history"
            } else {
                "No matching commands"
            })
            .font(FONT_HINT)
            .color(k.c.text_muted),
        );
    }
    for (i, cmd) in rows.iter().enumerate() {
        let is_sel = i == selected;
        let id = cmd.id.clone();
        let bg = if is_sel {
            k.c.layer_02
        } else {
            k.c.bg_base.alpha(0.0)
        };
        let title_color = if is_sel {
            k.c.text_strong
        } else {
            k.c.text_base
        };
        list = list.child(
            row()
                .key(format!("palette-row-{i}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .fill(bg)
                .radius(6.0)
                .focusable(true)
                .label(cmd.title.clone())
                .on_press(move |st: &mut State| st.run_palette_id(&id))
                .child(
                    text(cmd.title.clone())
                        .font(FONT_TITLE)
                        .color(title_color)
                        .grow(1.0),
                )
                .child(text(cmd.hint.clone()).font(FONT_HINT).color(k.c.text_muted)),
        );
    }

    let body = col()
        .key("palette-body")
        .w_full()
        .gap(10.0)
        .focusable(true)
        .on_key(palette_keys)
        .child(search)
        .child(list);

    let footer = row().w_full().justify_end().child(
        Button::new("Close")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut State| st.close_palette())
            .build(k)
            .key("palette-close"),
    );

    let (title, description) = if s.palette_clipboard {
        (
            "Clipboard history",
            "Ctrl+Shift+V · Enter to paste · Esc to close",
        )
    } else {
        (
            "Command palette",
            "Ctrl+Shift+P · Enter to run · Esc to close",
        )
    };
    Dialog::new("palette", title)
        .description(description)
        .open(s.palette_open)
        .width(540.0)
        .height(480.0)
        .body_padded(true)
        .body_scrollable(true)
        .on_close(|st: &mut State| st.close_palette())
        .child(body)
        .footer(footer)
        .build(k, layer);
}

pub fn palette_keys(s: &mut State, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if !s.palette_open {
        return false;
    }
    if matches!(ev.key, Key::Escape) {
        s.close_palette();
        return true;
    }
    let n = visible(s).len();
    if n == 0 {
        return matches!(ev.key, Key::Down | Key::Up | Key::Enter);
    }
    match ev.key {
        Key::Down => {
            s.palette_index = (s.palette_index + 1).min(n - 1);
            true
        }
        Key::Up => {
            s.palette_index = s.palette_index.saturating_sub(1);
            true
        }
        Key::Enter => {
            s.run_palette_index();
            true
        }
        _ => false,
    }
}
