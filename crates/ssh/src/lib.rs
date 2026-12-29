//! Native SSH/SFTP engine (russh) for involvex-term.
//!
//! One connection runs on its own thread with a current-thread tokio
//! runtime. The UI side talks through an `SshHandle`: commands go in over
//! an unbounded channel, events come back over another and are drained
//! from the app poll loop. Secrets never touch this crate's logs, and
//! host-key trust decisions are made by the UI via oneshot responders
//! carried inside prompt events.

#![forbid(unsafe_code)]

pub mod client;
pub mod service;
pub mod sftp;

use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::{mpsc, oneshot};

/// Wake the UI loop after an event is queued (rune `Waker` adapted).
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedHostKey {
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub enum AuthParams {
    /// Prompt the user for a password (then keyboard-interactive fallback).
    PasswordPrompt,
    /// A password collected up-front by the caller.
    Password(String),
    /// Private key file; prompt for its passphrase when encrypted and none given.
    KeyFile {
        path: PathBuf,
        passphrase: Option<String>,
    },
    /// Try the OS ssh-agent (Windows OpenSSH named pipe / unix SSH_AUTH_SOCK),
    /// falling back to password prompts.
    Agent,
    /// Keyboard-interactive only.
    KeyboardInteractive,
    None,
}

#[derive(Clone)]
pub struct ConnectParams {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: AuthParams,
    /// Known fingerprint from the app's known-hosts store, when present.
    pub expected_host_key: Option<ExpectedHostKey>,
    /// Open an interactive shell channel (false for connection-only SFTP).
    pub open_shell: bool,
    pub cols: u16,
    pub rows: u16,
    pub term: String,
    pub wake: Option<WakeFn>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    KeyPassphrase,
}

#[derive(Debug, Clone)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mtime: u32,
    pub permissions: u32,
}

#[derive(Debug)]
pub enum SshEvent {
    /// Human-readable status line (show in the pane / explorer).
    Status(String),
    /// Shell channel output bytes.
    Data(Vec<u8>),
    /// Connection is gone (also emitted after `Failed`).
    Closed,
    /// Terminal failure with a displayable message.
    Failed(String),
    /// Server presented a host key the app has not pre-trusted.
    HostKeyPrompt {
        algorithm: String,
        fingerprint: String,
        changed: bool,
        responder: oneshot::Sender<bool>,
    },
    /// A secret is needed to continue authentication.
    SecretPrompt {
        kind: SecretKind,
        label: String,
        responder: oneshot::Sender<Option<String>>,
    },
    /// Keyboard-interactive round: (prompt text, echo?) pairs.
    KeyboardPrompt {
        name: String,
        instructions: String,
        prompts: Vec<(String, bool)>,
        responder: oneshot::Sender<Vec<String>>,
    },
    SftpList {
        request: u64,
        path: String,
        entries: Vec<RemoteEntry>,
    },
    SftpPath {
        request: u64,
        path: String,
    },
    SftpOpDone {
        request: u64,
        op: String,
        ok: bool,
        message: String,
    },
    TransferProgress {
        id: u64,
        done: u64,
        total: u64,
    },
    TransferDone {
        id: u64,
        ok: bool,
        message: String,
    },
}

#[derive(Debug)]
pub enum SshCmd {
    Input(Vec<u8>),
    Resize {
        cols: u16,
        rows: u16,
    },
    SftpList {
        request: u64,
        path: String,
    },
    SftpCanonicalize {
        request: u64,
        path: String,
    },
    SftpMkdir {
        request: u64,
        path: String,
    },
    SftpRename {
        request: u64,
        from: String,
        to: String,
    },
    SftpRemove {
        request: u64,
        path: String,
        is_dir: bool,
    },
    SftpSetPerms {
        request: u64,
        path: String,
        mode: u32,
    },
    Download {
        id: u64,
        remote: String,
        local: PathBuf,
    },
    Upload {
        id: u64,
        local: PathBuf,
        remote: String,
    },
    CancelTransfer {
        id: u64,
    },
    Disconnect,
}

/// Cloneable handle to one connection service. Drop is not disconnect:
/// send `SshCmd::Disconnect` (pane kill does this).
#[derive(Clone)]
pub struct SshHandle {
    cmd_tx: mpsc::UnboundedSender<SshCmd>,
    events: Arc<Mutex<mpsc::UnboundedReceiver<SshEvent>>>,
}

impl SshHandle {
    /// Spawn the service thread and start connecting.
    pub fn connect(params: ConnectParams) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let label = format!("ssh-{}", params.host);
        let _ = std::thread::Builder::new().name(label).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ev_tx.send(SshEvent::Failed(format!("runtime: {e}")));
                    return;
                }
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                runtime.block_on(service::run(params, cmd_rx, ev_tx.clone()));
            }));
            if result.is_err() {
                let _ = ev_tx.send(SshEvent::Failed("ssh service panicked".into()));
            }
        });
        Self {
            cmd_tx,
            events: Arc::new(Mutex::new(ev_rx)),
        }
    }

    pub fn send(&self, cmd: SshCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn write_input(&self, bytes: &[u8]) {
        self.send(SshCmd::Input(bytes.to_vec()));
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.send(SshCmd::Resize { cols, rows });
    }

    pub fn disconnect(&self) {
        self.send(SshCmd::Disconnect);
    }

    /// Drain all queued events without blocking.
    pub fn drain_events(&self) -> Vec<SshEvent> {
        let mut rx = self.events.lock();
        let mut out = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn has_pending_events(&self) -> bool {
        !self.events.lock().is_empty()
    }
}

/// Join a remote (POSIX) parent and name with `/` separators.
pub fn remote_join(parent: &str, name: &str) -> String {
    if parent.is_empty() || parent == "." {
        name.to_string()
    } else if parent.ends_with('/') {
        format!("{parent}{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// Parent of a remote POSIX path. Root stays root.
pub fn remote_parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".into();
    }
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => trimmed[..i].to_string(),
        None => ".".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths_join_and_parent() {
        assert_eq!(remote_join("/home/u", "a.txt"), "/home/u/a.txt");
        assert_eq!(remote_join("/home/u/", "a.txt"), "/home/u/a.txt");
        assert_eq!(remote_join("", "a"), "a");
        assert_eq!(remote_parent("/home/u/a.txt"), "/home/u");
        assert_eq!(remote_parent("/a"), "/");
        assert_eq!(remote_parent("/"), "/");
        assert_eq!(remote_parent("a.txt"), ".");
    }
}
