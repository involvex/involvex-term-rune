//! Per-connection service: connect, authenticate, then serve shell I/O
//! and SFTP commands until disconnect.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use russh::client::{self, Handle};
use russh::keys::PrivateKeyWithHashAlg;
use russh::{ChannelMsg, Disconnect};
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

use crate::client::PromptHandler;
use crate::{AuthParams, ConnectParams, SecretKind, SshCmd, SshEvent};

type EventTx = mpsc::UnboundedSender<SshEvent>;

fn emit(ev: &EventTx, wake: &Option<crate::WakeFn>, event: SshEvent) {
    let _ = ev.send(event);
    if let Some(w) = wake {
        w();
    }
}

async fn prompt_secret(
    ev: &EventTx,
    wake: &Option<crate::WakeFn>,
    kind: SecretKind,
    label: &str,
) -> Option<Zeroizing<String>> {
    let (tx, rx) = oneshot::channel();
    emit(
        ev,
        wake,
        SshEvent::SecretPrompt {
            kind,
            label: label.to_string(),
            responder: tx,
        },
    );
    match rx.await {
        Ok(Some(s)) => Some(Zeroizing::new(s)),
        _ => None,
    }
}

async fn keyboard_interactive(
    session: &mut Handle<PromptHandler>,
    user: &str,
    ev: &EventTx,
    wake: &Option<crate::WakeFn>,
) -> bool {
    use russh::client::KeyboardInteractiveAuthResponse;
    let mut response = match session
        .authenticate_keyboard_interactive_start(user, None::<String>)
        .await
    {
        Ok(r) => r,
        Err(_) => return false,
    };
    for _ in 0..6 {
        match response {
            KeyboardInteractiveAuthResponse::Success => return true,
            KeyboardInteractiveAuthResponse::Failure { .. } => return false,
            KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                let pairs: Vec<(String, bool)> =
                    prompts.iter().map(|p| (p.prompt.clone(), p.echo)).collect();
                let (tx, rx) = oneshot::channel();
                emit(
                    ev,
                    wake,
                    SshEvent::KeyboardPrompt {
                        name,
                        instructions,
                        prompts: pairs,
                        responder: tx,
                    },
                );
                let mut answers = match rx.await {
                    Ok(v) => v,
                    Err(_) => return false,
                };
                while answers.len() < prompts.len() {
                    answers.push(String::new());
                }
                response = match session
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                {
                    Ok(r) => r,
                    Err(_) => return false,
                };
            }
        }
    }
    false
}

#[cfg(windows)]
async fn try_agent_auth(session: &mut Handle<PromptHandler>, user: &str) -> bool {
    let mut agent = match russh::keys::agent::client::AgentClient::connect_named_pipe(
        r"\.\pipe\openssh-ssh-agent",
    )
    .await
    {
        Ok(a) => a,
        Err(_) => return false,
    };
    agent_auth_with(session, user, &mut agent).await
}

#[cfg(unix)]
async fn try_agent_auth(session: &mut Handle<PromptHandler>, user: &str) -> bool {
    let mut agent = match russh::keys::agent::client::AgentClient::connect_env().await {
        Ok(a) => a,
        Err(_) => return false,
    };
    agent_auth_with(session, user, &mut agent).await
}

#[cfg(not(any(windows, unix)))]
async fn try_agent_auth(_session: &mut Handle<PromptHandler>, _user: &str) -> bool {
    false
}

#[cfg(any(windows, unix))]
async fn agent_auth_with<S>(
    session: &mut Handle<PromptHandler>,
    user: &str,
    agent: &mut russh::keys::agent::client::AgentClient<S>,
) -> bool
where
    S: russh::keys::agent::client::AgentStream + Unpin + Send,
{
    let identities = match agent.request_identities().await {
        Ok(v) => v,
        Err(_) => return false,
    };
    let hash_alg = session
        .best_supported_rsa_hash()
        .await
        .ok()
        .flatten()
        .flatten();
    for identity in identities {
        let key = identity.public_key().into_owned();
        if let Ok(result) = session
            .authenticate_publickey_with(user.to_string(), key, hash_alg, agent)
            .await
            && result.success()
        {
            return true;
        }
    }
    false
}

async fn authenticate(
    session: &mut Handle<PromptHandler>,
    params: &ConnectParams,
    ev: &EventTx,
    wake: &Option<crate::WakeFn>,
) -> bool {
    let user = params.user.as_str();
    match &params.auth {
        AuthParams::None => {
            // Nothing to offer; let the keyboard-interactive flow try.
            keyboard_interactive(session, user, ev, wake).await
        }
        AuthParams::KeyboardInteractive => keyboard_interactive(session, user, ev, wake).await,
        AuthParams::Agent => {
            if try_agent_auth(session, user).await {
                return true;
            }
            match prompt_secret(ev, wake, SecretKind::Password, "Password").await {
                Some(pw) => match session.authenticate_password(user, pw.as_str()).await {
                    Ok(r) if r.success() => true,
                    _ => keyboard_interactive(session, user, ev, wake).await,
                },
                None => false,
            }
        }
        AuthParams::KeyFile {
            path,
            passphrase,
        } => {
            let pass = passphrase.clone();
            let mut key = russh::keys::load_secret_key(path.as_path(), pass.as_deref()).ok();
            if key.is_none() {
                // Encrypted key without a supplied passphrase prompts once.
                if let Some(p) = prompt_secret(
                    ev,
                    wake,
                    SecretKind::KeyPassphrase,
                    &format!("Passphrase for {}", path.display()),
                )
                .await
                {
                    key = russh::keys::load_secret_key(path.as_path(), Some(p.as_str())).ok();
                }
            }
            let Some(key) = key else {
                emit(
                    ev,
                    wake,
                    SshEvent::Status(format!(
                        "Could not load key {} (wrong passphrase or unsupported format)",
                        path.display()
                    )),
                );
                return false;
            };
            let hash_alg = session
                .best_supported_rsa_hash()
                .await
                .ok()
                .flatten()
                .flatten();
            match session
                .authenticate_publickey(
                    user,
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg),
                )
                .await
            {
                Ok(r) if r.success() => true,
                _ => {
                    emit(
                        ev,
                        wake,
                        SshEvent::Status("Key authentication rejected by server".into()),
                    );
                    false
                }
            }
        }
        AuthParams::Password(pw) => match session.authenticate_password(user, pw.as_str()).await {
            Ok(r) if r.success() => true,
            _ => keyboard_interactive(session, user, ev, wake).await,
        },
        AuthParams::PasswordPrompt => {
            match prompt_secret(ev, wake, SecretKind::Password, "Password").await {
                Some(pw) => match session.authenticate_password(user, pw.as_str()).await {
                    Ok(r) if r.success() => true,
                    _ => keyboard_interactive(session, user, ev, wake).await,
                },
                None => keyboard_interactive(session, user, ev, wake).await,
            }
        }
    }
}

type CancelMap = Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>;

pub async fn run(
    params: ConnectParams,
    mut cmd_rx: mpsc::UnboundedReceiver<SshCmd>,
    ev: EventTx,
) {
    let wake = params.wake.clone();
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.keepalive_max = 3;
    let handler = PromptHandler {
        events: ev.clone(),
        expected: params.expected_host_key.clone(),
    };
    let mut session = match client::connect(
        Arc::new(config),
        (params.host.as_str(), params.port),
        handler,
    )
    .await
    {
        Ok(s) => s,
        Err(e) => {
            emit(
                &ev,
                &wake,
                SshEvent::Failed(format!(
                    "Connect to {}:{} failed: {e}",
                    params.host, params.port
                )),
            );
            emit(&ev, &wake, SshEvent::Closed);
            return;
        }
    };

    if !authenticate(&mut session, &params, &ev, &wake).await {
        emit(
            &ev,
            &wake,
            SshEvent::Failed("Authentication failed".into()),
        );
        emit(&ev, &wake, SshEvent::Closed);
        let _ = session
            .disconnect(Disconnect::ByApplication, "", "English")
            .await;
        return;
    }
    emit(
        &ev,
        &wake,
        SshEvent::Status(format!("Connected to {}@{}", params.user, params.host)),
    );

    // Shell channel (split into reader task + writer used by this loop).
    let mut shell_done_rx: Option<oneshot::Receiver<()>> = None;
    let mut shell_writer: Option<russh::ChannelWriteHalf<client::Msg>> = None;
    if params.open_shell {
        match session.channel_open_session().await {
            Ok(channel) => {
                let (read_half, write_half) = channel.split();
                let _ = write_half
                    .request_pty(
                        false,
                        params.term.as_str(),
                        u32::from(params.cols.max(1)),
                        u32::from(params.rows.max(1)),
                        0,
                        0,
                        &[],
                    )
                    .await;
                let _ = write_half.request_shell(false).await;
                shell_writer = Some(write_half);
                let (done_tx, done_rx) = oneshot::channel();
                shell_done_rx = Some(done_rx);
                let ev_reader = ev.clone();
                let wake_reader = wake.clone();
                tokio::spawn(async move {
                    let mut read_half = read_half;
                    loop {
                        match read_half.wait().await {
                            Some(ChannelMsg::Data { data }) => {
                                emit(&ev_reader, &wake_reader, SshEvent::Data(data.to_vec()));
                            }
                            Some(ChannelMsg::ExtendedData { data, .. }) => {
                                emit(&ev_reader, &wake_reader, SshEvent::Data(data.to_vec()));
                            }
                            Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                            Some(_) => {}
                        }
                    }
                    let _ = done_tx.send(());
                });
            }
            Err(e) => {
                emit(
                    &ev,
                    &wake,
                    SshEvent::Failed(format!("Could not open shell channel: {e}")),
                );
            }
        }
    }

    let mut sftp: Option<Arc<russh_sftp::client::SftpSession>> = None;
    let cancels: CancelMap = Arc::new(Mutex::new(HashMap::new()));

    loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { break };
                match cmd {
                    SshCmd::Disconnect => break,
                    SshCmd::Input(bytes) => {
                        if let Some(w) = &shell_writer {
                            let _ = w.data_bytes(bytes).await;
                        }
                    }
                    SshCmd::Resize { cols, rows } => {
                        if let Some(w) = &shell_writer {
                            let _ = w.window_change(
                                u32::from(cols.max(1)),
                                u32::from(rows.max(1)),
                                0,
                                0,
                            ).await;
                        }
                    }
                    SshCmd::SftpList { request, path } => {
                        match crate::sftp::ensure(&mut sftp, &session).await {
                            Ok(s) => match crate::sftp::list(s.as_ref(), &path).await {
                                Ok(entries) => emit(&ev, &wake, SshEvent::SftpList { request, path, entries }),
                                Err(m) => emit(&ev, &wake, SshEvent::SftpOpDone { request, op: "list".into(), ok: false, message: m }),
                            },
                            Err(m) => emit(&ev, &wake, SshEvent::SftpOpDone { request, op: "list".into(), ok: false, message: m }),
                        }
                    }
                    SshCmd::SftpCanonicalize { request, path } => {
                        match crate::sftp::ensure(&mut sftp, &session).await {
                            Ok(s) => match s.canonicalize(path.as_str()).await {
                                Ok(p) => emit(&ev, &wake, SshEvent::SftpPath { request, path: p }),
                                Err(e) => emit(&ev, &wake, SshEvent::SftpOpDone { request, op: "canonicalize".into(), ok: false, message: e.to_string() }),
                            },
                            Err(m) => emit(&ev, &wake, SshEvent::SftpOpDone { request, op: "canonicalize".into(), ok: false, message: m }),
                        }
                    }
                    SshCmd::SftpMkdir { request, path } => {
                        sftp_simple(&mut sftp, &session, request, "mkdir", &ev, &wake, |s| async move { s.create_dir(path).await }).await;
                    }
                    SshCmd::SftpRename { request, from, to } => {
                        sftp_simple(&mut sftp, &session, request, "rename", &ev, &wake, |s| async move { s.rename(from, to).await }).await;
                    }
                    SshCmd::SftpRemove { request, path, is_dir } => {
                        sftp_simple(&mut sftp, &session, request, "remove", &ev, &wake, |s| async move {
                            if is_dir { s.remove_dir(path).await } else { s.remove_file(path).await }
                        }).await;
                    }
                    SshCmd::SftpSetPerms { request, path, mode } => {
                        sftp_simple(&mut sftp, &session, request, "chmod", &ev, &wake, |s| async move {
                            let attrs = russh_sftp::protocol::FileAttributes {
                                permissions: Some(mode),
                                ..Default::default()
                            };
                            s.set_metadata(path, attrs).await
                        }).await;
                    }
                    SshCmd::Download { id, remote, local } => {
                        match crate::sftp::ensure(&mut sftp, &session).await {
                            Ok(s) => {
                                let flag = Arc::new(AtomicBool::new(false));
                                cancels.lock().insert(id, flag.clone());
                                let s = s.clone();
                                let ev_t = ev.clone();
                                let wake_t = wake.clone();
                                tokio::spawn(async move {
                                    crate::sftp::download(&s, &remote, &local, id, flag, &ev_t, &wake_t).await;
                                });
                            }
                            Err(m) => emit(&ev, &wake, SshEvent::TransferDone { id, ok: false, message: m }),
                        }
                    }
                    SshCmd::Upload { id, local, remote } => {
                        match crate::sftp::ensure(&mut sftp, &session).await {
                            Ok(s) => {
                                let flag = Arc::new(AtomicBool::new(false));
                                cancels.lock().insert(id, flag.clone());
                                let s = s.clone();
                                let ev_t = ev.clone();
                                let wake_t = wake.clone();
                                tokio::spawn(async move {
                                    crate::sftp::upload(&s, &local, &remote, id, flag, &ev_t, &wake_t).await;
                                });
                            }
                            Err(m) => emit(&ev, &wake, SshEvent::TransferDone { id, ok: false, message: m }),
                        }
                    }
                    SshCmd::CancelTransfer { id } => {
                        if let Some(flag) = cancels.lock().get(&id) {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
            _done = async {
                match &mut shell_done_rx {
                    Some(rx) => { let _ = rx.await; }
                    None => std::future::pending::<()>().await,
                }
            }, if shell_done_rx.is_some() => {
                emit(&ev, &wake, SshEvent::Status("Connection closed by remote host".into()));
                break;
            }
        }
    }

    cancels.lock().values().for_each(|f| f.store(true, Ordering::Relaxed));
    let _ = session
        .disconnect(Disconnect::ByApplication, "", "English")
        .await;
    emit(&ev, &wake, SshEvent::Closed);
}

#[allow(clippy::too_many_arguments)]
async fn sftp_simple<F, Fut, E>(
    sftp: &mut Option<Arc<russh_sftp::client::SftpSession>>,
    session: &Handle<PromptHandler>,
    request: u64,
    op: &str,
    ev: &EventTx,
    wake: &Option<crate::WakeFn>,
    f: F,
) where
    F: FnOnce(Arc<russh_sftp::client::SftpSession>) -> Fut,
    Fut: std::future::Future<Output = Result<(), E>>,
    E: std::fmt::Display,
{
    match crate::sftp::ensure(sftp, session).await {
        Ok(s) => match f(s.clone()).await {
            Ok(()) => emit(
                ev,
                wake,
                SshEvent::SftpOpDone {
                    request,
                    op: op.into(),
                    ok: true,
                    message: String::new(),
                },
            ),
            Err(e) => emit(
                ev,
                wake,
                SshEvent::SftpOpDone {
                    request,
                    op: op.into(),
                    ok: false,
                    message: e.to_string(),
                },
            ),
        },
        Err(m) => emit(
            ev,
            wake,
            SshEvent::SftpOpDone {
                request,
                op: op.into(),
                ok: false,
                message: m,
            },
        ),
    }
}
