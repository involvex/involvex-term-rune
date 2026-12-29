//! Two-pane SFTP explorer: local folder (left) vs remote folder (right)
//! over the SSH pane's existing connection (or a connection-only conn
//! opened from an `sftp://` URL), with a transfer queue strip.

use rune::{El, ScrollSpec, TextEdit, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, TextInput};

use crate::ssh_ui::{ExplorerPromptKind, format_size, format_unix};
use crate::State;

const FONT_BODY: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
const FONT_HINT: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);
const FONT_ROW: TextStyle = TextStyle::new(12.0, 460.0).lh(16.0);

pub fn mount(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if s.ssh.explorer.open {
        explorer_dialog(s, k, layer);
    }
    prompt_dialogs(s, k, layer);
}

fn path_input(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    key: &str,
    on_edit: impl Fn(&mut State) -> &mut TextEdit + Clone + 'static,
    on_go: impl Fn(&mut State) + Clone + 'static,
    go_key: &str,
) -> El {
    row()
        .key(format!("{key}-row"))
        .w_full()
        .gap(6.0)
        .center()
        .child(
            col().grow(1.0).child(
                TextInput::new(edit)
                    .label(label)
                    .width(None)
                    .on_edit(on_edit)
                    .build(k)
                    .key(key),
            ),
        )
        .child(
            Button::new("Go")
                .variant(ButtonVariant::Ghost)
                .on_press(on_go)
                .build(k)
                .key(go_key),
        )
}

fn explorer_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let ex = &s.ssh.explorer;

    // Local column
    let mut local_list = col().key("sftp-local-list").w_full().gap(1.0);
    for entry in &ex.local_entries {
        let name = entry.name.clone();
        let name_for_key = name.clone();
        let is_dir = entry.is_dir;
        let selected = ex.selected_local.as_deref() == Some(name.as_str());
        let meta = if is_dir {
            String::new()
        } else {
            format_size(entry.size)
        };
        local_list = local_list.child(
            row()
                .key(format!("sftp-local-{name}"))
                .w_full()
                .px(6.0)
                .py(3.0)
                .radius(4.0)
                .fill(if selected {
                    k.c.layer_01
                } else {
                    k.c.bg_base.alpha(0.0)
                })
                .hit()
                .on_press(move |st: &mut State| st.explorer_click_local(&name, is_dir))
                .child(
                    text(format!("{}{}", if is_dir { "📁 " } else { "" }, entry.name.clone()))
                        .font(FONT_ROW)
                        .color(k.c.text_base),
                )
                .child(
                    text(meta)
                        .font(FONT_HINT)
                        .color(k.c.text_muted)
                        .key(format!("sftp-local-meta-{name_for_key}")),
                ),
        );
    }
    if ex.local_entries.is_empty() {
        local_list = local_list.child(
            text("(empty or unreadable)")
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("sftp-local-empty"),
        );
    }
    let local_col = col()
        .key("sftp-local-pane")
        .grow(1.0)
        .gap(6.0)
        .child(path_input(
            k,
            "Local folder",
            &ex.local_path_edit,
            "sftp-local-path",
            |st: &mut State| &mut st.ssh.explorer.local_path_edit,
            |st: &mut State| st.explorer_set_local_path(),
            "sftp-local-go",
        ))
        .child(
            row()
                .gap(6.0)
                .child(
                    Button::new("Up")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.explorer_local_up())
                        .build(k)
                        .key("sftp-local-up"),
                )
                .child(
                    Button::new("Refresh")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.refresh_local_listing())
                        .build(k)
                        .key("sftp-local-refresh"),
                ),
        )
        .child(
            col()
                .key("sftp-local-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(local_list),
        );

    // Remote column
    let mut remote_list = col().key("sftp-remote-list").w_full().gap(1.0);
    if ex.loading {
        remote_list = remote_list.child(
            text("Listing…")
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("sftp-remote-loading"),
        );
    }
    for entry in &ex.remote_entries {
        let name = entry.name.clone();
        let name_for_key = name.clone();
        let is_dir = entry.is_dir;
        let selected = ex.selected_remote.as_deref() == Some(name.as_str());
        let meta = if is_dir {
            String::new()
        } else {
            let date = if entry.mtime > 0 {
                format_unix(u64::from(entry.mtime))
            } else {
                "—".to_string()
            };
            format!("{} · {}", format_size(entry.size), date)
        };
        remote_list = remote_list.child(
            row()
                .key(format!("sftp-remote-{name}"))
                .w_full()
                .px(6.0)
                .py(3.0)
                .radius(4.0)
                .fill(if selected {
                    k.c.layer_01
                } else {
                    k.c.bg_base.alpha(0.0)
                })
                .hit()
                .on_press(move |st: &mut State| st.explorer_click_remote(&name, is_dir))
                .child(
                    text(format!("{}{}", if is_dir { "📁 " } else { "" }, entry.name.clone()))
                        .font(FONT_ROW)
                        .color(k.c.text_base),
                )
                .child(
                    text(meta)
                        .font(FONT_HINT)
                        .color(k.c.text_muted)
                        .key(format!("sftp-remote-meta-{name_for_key}")),
                ),
        );
    }
    if ex.remote_entries.is_empty() && !ex.loading {
        remote_list = remote_list.child(
            text("(empty)")
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("sftp-remote-empty"),
        );
    }
    let remote_col = col()
        .key("sftp-remote-pane")
        .grow(1.0)
        .gap(6.0)
        .child(path_input(
            k,
            "Remote folder",
            &ex.remote_path_edit,
            "sftp-remote-path",
            |st: &mut State| &mut st.ssh.explorer.remote_path_edit,
            |st: &mut State| st.explorer_set_remote_path(),
            "sftp-remote-go",
        ))
        .child(
            row()
                .gap(6.0)
                .child(
                    Button::new("Up")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.explorer_remote_up())
                        .build(k)
                        .key("sftp-remote-up"),
                )
                .child(
                    Button::new("Refresh")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.refresh_remote_listing())
                        .build(k)
                        .key("sftp-remote-refresh"),
                ),
        )
        .child(
            col()
                .key("sftp-remote-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(remote_list),
        );

    // Transfer queue strip
    let mut transfers = col().key("sftp-transfers").w_full().gap(2.0);
    for t in &ex.transfers {
        let pct = if t.total > 0 {
            format!("{} / {}", format_size(t.done), format_size(t.total))
        } else if t.active {
            "…".to_string()
        } else {
            String::new()
        };
        let state = if t.active {
            pct
        } else if t.ok {
            format!("done {pct}")
        } else {
            format!("failed: {}", t.message)
        };
        let mut trow = row()
            .key(format!("sftp-transfer-{}", t.id))
            .w_full()
            .gap(8.0)
            .center()
            .child(
                text(t.label.clone())
                    .font(FONT_BODY)
                    .color(k.c.text_base),
            )
            .child(
                text(state)
                    .font(FONT_HINT)
                    .color(k.c.text_muted),
            );
        if t.active {
            let id = t.id;
            trow = trow.child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |st: &mut State| st.explorer_cancel_transfer(id))
                    .build(k)
                    .key(format!("sftp-transfer-cancel-{id}")),
            );
        }
        transfers = transfers.child(trow);
    }

    let mut body = col()
        .key("sftp-body")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(10.0)
        .child(
            row()
                .key("sftp-panes")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(12.0)
                .child(local_col)
                .child(remote_col),
        )
        .child(
            row()
                .key("sftp-actions")
                .w_full()
                .gap(8.0)
                .child(
                    Button::new("Upload (F5)")
                        .on_press(|st: &mut State| st.explorer_upload_selected())
                        .build(k)
                        .key("sftp-upload"),
                )
                .child(
                    Button::new("Download (F6)")
                        .on_press(|st: &mut State| st.explorer_download_selected())
                        .build(k)
                        .key("sftp-download"),
                )
                .child(
                    Button::new("New folder")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.explorer_open_new_folder_prompt())
                        .build(k)
                        .key("sftp-new-folder"),
                )
                .child(
                    Button::new("Rename")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.explorer_open_rename_prompt())
                        .build(k)
                        .key("sftp-rename"),
                )
                .child(
                    Button::new("Delete")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.explorer_ask_delete())
                        .build(k)
                        .key("sftp-delete"),
                ),
        );
    if !ex.message.is_empty() {
        body = body.child(
            text(ex.message.clone())
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("sftp-message"),
        );
    }
    body = body.child(transfers);

    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.ssh.explorer.open = false)
                .build(k)
                .key("sftp-close"),
        );

    Dialog::new("sftp-explorer", "SFTP explorer")
        .description("Local files on the left, remote files on the right. Double-click a folder to open it. Transfers run over the SSH connection.")
        .open(true)
        .width(920.0)
        .height(600.0)
        .body_padded(true)
        .body_scrollable(false)
        .on_close(|st: &mut State| st.ssh.explorer.open = false)
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn prompt_dialogs(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let ex = &s.ssh.explorer;

    if let Some(kind) = &ex.prompt {
        let (title, desc): (&str, String) = match kind {
            ExplorerPromptKind::NewFolder => {
                ("New remote folder", "Name for the new folder.".to_string())
            }
            ExplorerPromptKind::RenameRemote(old) => {
                ("Rename remote entry", format!("Rename “{old}” to:"))
            }
        };
        let body = col()
            .key("sftp-prompt-body")
            .w_full()
            .gap(8.0)
            .child(
                text(desc.to_string())
                    .font(FONT_BODY)
                    .color(k.c.text_base)
                    .key("sftp-prompt-desc"),
            )
            .child(
                Field::new()
                    .label("Name")
                    .control(
                        TextInput::new(&ex.prompt_edit)
                            .label("Name")
                            .width(None)
                            .on_edit(|st: &mut State| &mut st.ssh.explorer.prompt_edit)
                            .build(k)
                            .key("sftp-prompt-input"),
                    )
                    .build(k),
            );
        let footer = row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.ssh.explorer.prompt = None)
                    .build(k)
                    .key("sftp-prompt-cancel"),
            )
            .child(
                Button::new("OK")
                    .on_press(|st: &mut State| st.explorer_submit_prompt())
                    .build(k)
                    .key("sftp-prompt-ok"),
            );
        Dialog::new("sftp-prompt", title)
            .open(true)
            .width(420.0)
            .body_padded(true)
            .on_close(|st: &mut State| st.ssh.explorer.prompt = None)
            .child(body)
            .footer(footer)
            .build(k, layer);
    }

    if let Some(spec) = &ex.confirm_overwrite {
        let desc = match spec {
            crate::ssh_ui::TransferSpec::Upload { local, remote, size } => format!(
                "“{}” already exists on the server ({}). Overwrite it with {}?",
                remote,
                "see remote list",
                format_size(*size)
            )
            .replace("see remote list", &local.to_string_lossy()),
            crate::ssh_ui::TransferSpec::Download { remote, local, size } => format!(
                "“{}” already exists locally ({}). Overwrite it with the remote file ({})?",
                local.display(),
                "see local list",
                format_size(*size)
            )
            .replace("see local list", remote),
        };
        let body = col()
            .key("sftp-overwrite-body")
            .w_full()
            .gap(8.0)
            .child(
                text(desc)
                    .font(FONT_BODY)
                    .color(k.c.text_base)
                    .key("sftp-overwrite-desc"),
            );
        let footer = row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.explorer_confirm_overwrite(false))
                    .build(k)
                    .key("sftp-overwrite-cancel"),
            )
            .child(
                Button::new("Overwrite")
                    .on_press(|st: &mut State| st.explorer_confirm_overwrite(true))
                    .build(k)
                    .key("sftp-overwrite-ok"),
            );
        Dialog::new("sftp-overwrite", "Overwrite existing file?")
            .open(true)
            .width(460.0)
            .body_padded(true)
            .on_close(|st: &mut State| st.explorer_confirm_overwrite(false))
            .child(body)
            .footer(footer)
            .build(k, layer);
    }

    if let Some(name) = &ex.confirm_delete {
        let body = col()
            .key("sftp-delete-body")
            .w_full()
            .gap(8.0)
            .child(
                text(format!(
                    "Delete “{name}” on the server? Folders are removed only when empty."
                ))
                .font(FONT_BODY)
                        .color(k.c.text_base)
                .key("sftp-delete-desc"),
            );
        let footer = row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut State| st.ssh.explorer.confirm_delete = None)
                    .build(k)
                    .key("sftp-delete-cancel"),
            )
            .child(
                Button::new("Delete")
                    .on_press(|st: &mut State| st.explorer_confirm_delete())
                    .build(k)
                    .key("sftp-delete-ok"),
            );
        Dialog::new("sftp-delete", "Delete remote entry?")
            .open(true)
            .width(440.0)
            .body_padded(true)
            .on_close(|st: &mut State| st.ssh.explorer.confirm_delete = None)
            .child(body)
            .footer(footer)
            .build(k, layer);
    }
}
