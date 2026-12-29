//! PuTTY-like SSH connect dialog plus host-key / secret / URL prompts.

use rune::{El, FileDialogOptions, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, Field, Kit, Select, SelectAppearance, SelectOption, TextInput,
};

use crate::ssh_ui::PendingPrompt;
use crate::State;

const FONT_BODY: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
const FONT_HINT: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);
const FONT_ROW: TextStyle = TextStyle::new(12.0, 470.0).lh(16.0);

const AUTH_KINDS: &[(&str, &str)] = &[
    ("password", "Password (prompted)"),
    ("key", "Private key file"),
    ("agent", "SSH agent"),
    ("keyboard", "Keyboard interactive"),
    ("none", "None (server decides)"),
];

pub fn mount(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if s.ssh.connect_open {
        connect_dialog(s, k, layer);
    }
    prompt_dialog(s, k, layer);
}

fn labeled_input(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    key: &str,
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

fn connect_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let form = &s.ssh.form;
    let query = form.search.text.trim().to_lowercase();
    let mut list = col().key("ssh-session-list").w(200.0).gap(2.0);
    for sess in &s.ssh.sessions {
        if !query.is_empty()
            && !sess.title().to_lowercase().contains(&query)
            && !sess.host.to_lowercase().contains(&query)
        {
            continue;
        }
        let id = sess.id.clone();
        let selected = form.selected_id.as_deref() == Some(sess.id.as_str());
        let subtitle = if sess.user.is_empty() {
            format!("{}:{}", sess.host, sess.port)
        } else {
            format!("{}@{}:{}", sess.user, sess.host, sess.port)
        };
        list = list.child(
            col()
                .key(format!("ssh-session-{}", sess.id))
                .w_full()
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .fill(if selected {
                    k.c.layer_01
                } else {
                    k.c.bg_base.alpha(0.0)
                })
                .hit()
                .on_press(move |st: &mut State| st.select_ssh_session(&id))
                .child(
                    text(sess.title())
                        .font(FONT_ROW)
                        .color(k.c.text_base),
                )
                .child(
                    text(subtitle)
                        .font(FONT_HINT)
                        .color(k.c.text_muted),
                ),
        );
    }
    if s.ssh.sessions.is_empty() {
        list = list.child(
            text("No saved sessions yet.")
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("ssh-no-sessions"),
        );
    }

    let auth_opts: Vec<SelectOption> = AUTH_KINDS
        .iter()
        .map(|(id, label)| SelectOption::new(*id, *label))
        .collect();
    let auth_state = s.select_states.get("ssh-auth-kind").copied().unwrap_or_default();
    let is_key_auth = form.auth_kind == "key";

    let mut right = col().key("ssh-form").grow(1.0).gap(10.0);
    right = right
        .child(labeled_input(
            k,
            "Session name",
            &form.name,
            "Descriptive name",
            "ssh-name",
            |st: &mut State| &mut st.ssh.form.name,
        ))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center()
                .child(
                    col()
                        .grow(1.0)
                        .child(labeled_input(
                            k,
                            "Host name",
                            &form.host,
                            "example.com",
                            "ssh-host",
                            |st: &mut State| &mut st.ssh.form.host,
                        )),
                )
                .child(
                    col()
                        .w(84.0)
                        .child(labeled_input(
                            k,
                            "Port",
                            &form.port,
                            "22",
                            "ssh-port",
                            |st: &mut State| &mut st.ssh.form.port,
                        )),
                ),
        )
        .child(labeled_input(
            k,
            "User name",
            &form.user,
            "Leave blank for the default user",
            "ssh-user",
            |st: &mut State| &mut st.ssh.form.user,
        ))
        .child(
            Field::new()
                .label("Authentication")
                .control(
                    Select::options("ssh-auth-kind", auth_opts.iter().cloned())
                        .appearance(SelectAppearance::Field)
                        .fill()
                        .current(Some(form.auth_kind.as_str()))
                        .label("Authentication")
                        .open_state(&auth_state, move |st: &mut State| {
                            st.select_state("ssh-auth-kind")
                        })
                        .on_choose(|st: &mut State, id: &str, _tx: &mut Tx| {
                            st.ssh.form.auth_kind = id.to_string();
                        })
                        .build(k, layer),
                )
                .build(k),
        );
    if is_key_auth {
        right = right.child(
            row()
                .w_full()
                .gap(8.0)
                .center()
                .child(
                    col().grow(1.0).child(labeled_input(
                        k,
                        "Private key file",
                        &form.key_path,
                        "Path to identity file",
                        "ssh-key-path",
                        |st: &mut State| &mut st.ssh.form.key_path,
                    )),
                )
                .child(
                    Button::new("Browse…")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|_st: &mut State, tx: &mut Tx| {
                            let options = FileDialogOptions {
                                title: "Private key file".into(),
                                ..Default::default()
                            };
                            tx.open_file(options, |st: &mut State, result, _| {
                                if let Ok(Some(path)) = result {
                                    st.ssh.form.key_path =
                                        TextEdit::new(path.to_string_lossy().to_string());
                                    st.ssh.form.auth_kind = "key".to_string();
                                }
                            });
                        })
                        .build(k)
                        .key("ssh-key-browse"),
                ),
        );
    }
    right = right.child(labeled_input(
        k,
        "Initial remote directory",
        &form.remote_dir,
        ". (server home)",
        "ssh-remote-dir",
        |st: &mut State| &mut st.ssh.form.remote_dir,
    ));
    if !s.ssh.note.is_empty() {
        right = right.child(
            text(s.ssh.note.clone())
                .font(FONT_HINT)
                .color(k.c.text_muted)
                .key("ssh-note"),
        );
    }

    let body = col()
        .key("ssh-connect-body")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center()
                .child(
                    col().grow(1.0).child(labeled_input(
                        k,
                        "Quick connect",
                        &form.quick,
                        "[user@]host[:port]",
                        "ssh-quick",
                        |st: &mut State| &mut st.ssh.form.quick,
                    )),
                )
                .child(
                    Button::new("Quick connect")
                        .on_press(|st: &mut State| st.quick_connect())
                        .build(k)
                        .key("ssh-quick-connect"),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(
                    col()
                        .w(200.0)
                        .gap(6.0)
                        .child(labeled_input(
                            k,
                            "Search sessions",
                            &form.search,
                            "Filter…",
                            "ssh-search",
                            |st: &mut State| &mut st.ssh.form.search,
                        ))
                        .child(list)
                        .child(
                            row()
                                .gap(6.0)
                                .child(
                                    Button::new("New")
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(|st: &mut State| st.new_ssh_form())
                                        .build(k)
                                        .key("ssh-session-new"),
                                )
                                .child(
                                    Button::new("Delete")
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(|st: &mut State| {
                                            st.delete_selected_ssh_session()
                                        })
                                        .build(k)
                                        .key("ssh-session-delete"),
                                ),
                        ),
                )
                .child(right),
        );

    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.ssh.connect_open = false)
                .build(k)
                .key("ssh-connect-close"),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.save_form_session())
                .build(k)
                .key("ssh-session-save"),
        )
        .child(
            Button::new("Connect")
                .on_press(|st: &mut State| st.connect_from_form())
                .build(k)
                .key("ssh-connect-go"),
        );

    Dialog::new("ssh-connect", "SSH connect")
        .description("Saved sessions live in ~/.involvex-term/ssh-sessions.json. Passwords are never stored.")
        .open(true)
        .width(760.0)
        .height(520.0)
        .body_padded(true)
        .body_scrollable(false)
        .on_close(|st: &mut State| st.ssh.connect_open = false)
        .child(body)
        .footer(footer)
        .build(k, layer);
}

fn prompt_dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(front) = s.ssh.prompts.front() else {
        return;
    };
    match front {
        PendingPrompt::HostKey {
            algorithm,
            fingerprint,
            changed,
            ..
        } => {
            let title = if *changed {
                "Host key changed!"
            } else {
                "Verify host key"
            };
            let desc = if *changed {
                "The key presented by this host differs from the saved one. \
                 This can mean the server was reinstalled — or that someone \
                 is impersonating it. Reject unless you expected the change."
            } else {
                "First connection to this host. Check the fingerprint \
                 out-of-band (for example against the server console) \
                 before trusting it."
            };
            let body = col()
                .key("ssh-hostkey-body")
                .w_full()
                .gap(8.0)
                .child(
                    text(format!("Algorithm: {algorithm}"))
                        .font(FONT_BODY)
                        .color(k.c.text_base)
                        .key("ssh-hostkey-alg"),
                )
                .child(
                    text(format!("SHA256: {fingerprint}"))
                        .font(FONT_BODY)
                        .color(k.c.text_base)
                        .key("ssh-hostkey-fingerprint"),
                )
                .child(
                    text(desc.to_string())
                        .font(FONT_HINT)
                        .color(k.c.text_muted)
                        .key("ssh-hostkey-desc"),
                );
            let footer = row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    Button::new("Reject")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.answer_host_key_prompt(false))
                        .build(k)
                        .key("ssh-hostkey-reject"),
                )
                .child(
                    Button::new("Trust & connect")
                        .on_press(|st: &mut State| st.answer_host_key_prompt(true))
                        .build(k)
                        .key("ssh-hostkey-trust"),
                );
            Dialog::new("ssh-hostkey", title)
                .description(desc)
                .open(true)
                .width(480.0)
                .body_padded(true)
                .on_close(|st: &mut State| st.cancel_front_prompt())
                .child(body)
                .footer(footer)
                .build(k, layer);
        }
        PendingPrompt::Secret { kind, label, .. } => {
            let title = match kind {
                ssh::SecretKind::Password => "SSH password",
                ssh::SecretKind::KeyPassphrase => "Key passphrase",
            };
            let body = col()
                .key("ssh-secret-body")
                .w_full()
                .gap(8.0)
                .child(
                    text(label.clone())
                        .font(FONT_BODY)
                        .color(k.c.text_base)
                        .key("ssh-secret-label"),
                )
                .child(
                    Field::new()
                        .label(title)
                        .control(
                            TextInput::new(&s.ssh.secret_input)
                                .label(title)
                                .secure()
                                .width(None)
                                .on_edit(|st: &mut State| &mut st.ssh.secret_input)
                                .build(k)
                                .key("ssh-secret-input"),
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
                        .on_press(|st: &mut State| st.cancel_front_prompt())
                        .build(k)
                        .key("ssh-secret-cancel"),
                )
                .child(
                    Button::new("Connect")
                        .on_press(|st: &mut State| st.submit_secret_prompt())
                        .build(k)
                        .key("ssh-secret-ok"),
                );
            Dialog::new("ssh-secret", title)
                .open(true)
                .width(420.0)
                .body_padded(true)
                .on_close(|st: &mut State| st.cancel_front_prompt())
                .child(body)
                .footer(footer)
                .build(k, layer);
        }
        PendingPrompt::Keyboard {
            name,
            instructions,
            prompts,
            ..
        } => {
            let mut body = col().key("ssh-keyboard-body").w_full().gap(8.0);
            if !name.is_empty() {
                body = body.child(
                    text(name.clone())
                        .font(FONT_BODY)
                        .color(k.c.text_base)
                        .key("ssh-keyboard-name"),
                );
            }
            if !instructions.is_empty() {
                body = body.child(
                    text(instructions.clone())
                        .font(FONT_HINT)
                        .color(k.c.text_muted)
                        .key("ssh-keyboard-instructions"),
                );
            }
            for (i, (prompt, echo)) in prompts.iter().enumerate() {
                let edit = s
                    .ssh
                    .keyboard_answers
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| TextEdit::new(""));
                let mut input = TextInput::new(&edit)
                    .label(prompt.clone())
                    .width(None)
                    .on_edit(move |st: &mut State| st.keyboard_answer_mut(i));
                if !echo {
                    input = input.secure();
                }
                body = body.child(
                    Field::new()
                        .label(prompt.clone())
                        .control(input.build(k).key(format!("ssh-keyboard-input-{i}")))
                        .build(k),
                );
            }
            let footer = row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.cancel_front_prompt())
                        .build(k)
                        .key("ssh-keyboard-cancel"),
                )
                .child(
                    Button::new("Submit")
                        .on_press(|st: &mut State| st.submit_keyboard_prompt())
                        .build(k)
                        .key("ssh-keyboard-ok"),
                );
            Dialog::new("ssh-keyboard", "Authentication")
                .open(true)
                .width(440.0)
                .body_padded(true)
                .on_close(|st: &mut State| st.cancel_front_prompt())
                .child(body)
                .footer(footer)
                .build(k, layer);
        }
        PendingPrompt::Url { url } => {
            let summary = format!(
                "{}://{}{}:{}{}\n\nThis link came from outside the app. \
                 Nothing runs locally from a URL — accepting only opens an \
                 SSH connection to the host above and may prompt for a \
                 password or host-key confirmation.",
                url.scheme,
                match url.user.as_deref() {
                    Some(u) if !u.is_empty() => format!("{u}@"),
                    _ => String::new(),
                },
                url.host,
                url.port,
                url.path,
            );
            let body = col()
                .key("ssh-url-body")
                .w_full()
                .gap(8.0)
                .child(
                    text(summary)
                        .font(FONT_BODY)
                        .color(k.c.text_base)
                        .key("ssh-url-summary"),
                );
            let footer = row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut State| st.cancel_front_prompt())
                        .build(k)
                        .key("ssh-url-cancel"),
                )
                .child(
                    Button::new(if url.scheme == "sftp" {
                        "Open SFTP explorer"
                    } else {
                        "Open SSH tab"
                    })
                    .on_press(|st: &mut State| st.accept_url_prompt())
                    .build(k)
                    .key("ssh-url-ok"),
                );
            Dialog::new("ssh-url", "Open remote session?")
                .description("Confirm the destination before connecting.")
                .open(true)
                .width(480.0)
                .body_padded(true)
                .on_close(|st: &mut State| st.cancel_front_prompt())
                .child(body)
                .footer(footer)
                .build(k, layer);
        }
    }
}
