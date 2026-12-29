//! SSH/SFTP UI state and logic: saved-session connect dialog data, live
//! connections, auth prompts, and the two-pane explorer state. All of it
//! lives behind the single `State.ssh` field so hot-patch restarts stay
//! rare (see AGENTS.md gotcha about `State` fields).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use rune::TextEdit;
use ssh::{AuthParams, ConnectParams, ExpectedHostKey, SshCmd, SshEvent, SshHandle};
use tokio::sync::oneshot;

use crate::State;
use session::{KnownHostsState, SshSession, SshSessionsState};

#[derive(Clone)]
pub struct SshConn {
    pub id: String,
    pub pane_id: Option<String>,
    pub title: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub session_id: Option<String>,
    pub handle: SshHandle,
    pub closed: bool,
}

pub enum PendingPrompt {
    HostKey {
        algorithm: String,
        fingerprint: String,
        changed: bool,
        responder: oneshot::Sender<bool>,
    },
    Secret {
        kind: ssh::SecretKind,
        label: String,
        responder: oneshot::Sender<Option<String>>,
    },
    Keyboard {
        name: String,
        instructions: String,
        prompts: Vec<(String, bool)>,
        responder: oneshot::Sender<Vec<String>>,
    },
    Url {
        url: session::SshUrl,
    },
}

#[derive(Clone)]
pub struct LocalEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: Option<u64>,
}

#[derive(Clone)]
pub struct TransferRow {
    pub id: u64,
    pub label: String,
    pub done: u64,
    pub total: u64,
    pub active: bool,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone)]
pub enum TransferSpec {
    Upload {
        local: PathBuf,
        remote: String,
        size: u64,
    },
    Download {
        remote: String,
        local: PathBuf,
        size: u64,
    },
}

pub enum ExplorerPromptKind {
    NewFolder,
    RenameRemote(String),
}

pub struct ExplorerState {
    pub open: bool,
    pub conn_id: Option<String>,
    pub local_path: PathBuf,
    pub local_path_edit: TextEdit,
    pub remote_path_edit: TextEdit,
    pub local_entries: Vec<LocalEntry>,
    pub selected_local: Option<String>,
    pub remote_path: String,
    pub remote_entries: Vec<ssh::RemoteEntry>,
    pub selected_remote: Option<String>,
    pub loading: bool,
    pub pending_request: Option<u64>,
    pub pending_path_request: Option<u64>,
    pub message: String,
    pub transfers: Vec<TransferRow>,
    pub confirm_overwrite: Option<TransferSpec>,
    pub prompt: Option<ExplorerPromptKind>,
    pub prompt_edit: TextEdit,
    pub confirm_delete: Option<String>,
}

impl Default for ExplorerState {
    fn default() -> Self {
        Self {
            open: false,
            conn_id: None,
            local_path: current_dir(),
            local_path_edit: TextEdit::new(""),
            remote_path_edit: TextEdit::new("."),
            local_entries: Vec::new(),
            selected_local: None,
            remote_path: ".".to_string(),
            remote_entries: Vec::new(),
            selected_remote: None,
            loading: false,
            pending_request: None,
            pending_path_request: None,
            message: String::new(),
            transfers: Vec::new(),
            confirm_overwrite: None,
            prompt: None,
            prompt_edit: TextEdit::new(""),
            confirm_delete: None,
        }
    }
}

pub struct SshForm {
    pub selected_id: Option<String>,
    pub name: TextEdit,
    pub host: TextEdit,
    pub port: TextEdit,
    pub user: TextEdit,
    pub auth_kind: String,
    pub key_path: TextEdit,
    pub remote_dir: TextEdit,
    pub quick: TextEdit,
    pub search: TextEdit,
}

impl SshForm {
    fn empty() -> Self {
        Self {
            selected_id: None,
            name: TextEdit::new(""),
            host: TextEdit::new(""),
            port: TextEdit::new("22"),
            user: TextEdit::new(""),
            auth_kind: "password".to_string(),
            key_path: TextEdit::new(""),
            remote_dir: TextEdit::new(""),
            quick: TextEdit::new(""),
            search: TextEdit::new(""),
        }
    }
}

pub struct SshUiState {
    pub sessions: Vec<SshSession>,
    pub known_hosts: Vec<session::KnownHost>,
    pub connect_open: bool,
    pub form: SshForm,
    pub note: String,
    pub conns: HashMap<String, SshConn>,
    pub prompts: VecDeque<PendingPrompt>,
    pub secret_input: TextEdit,
    pub keyboard_answers: Vec<TextEdit>,
    pub last_prompt_conn: Option<String>,
    pub explorer: ExplorerState,
    next_seq: u64,
}

impl SshUiState {
    pub fn load() -> Self {
        let sessions =
            session::ssh_sessions::load_ssh_sessions(&session::ssh_sessions::ssh_sessions_path())
                .sessions;
        let known_hosts =
            session::known_hosts::load_known_hosts(&session::known_hosts::known_hosts_path()).hosts;
        Self {
            sessions,
            known_hosts,
            connect_open: false,
            form: SshForm::empty(),
            note: String::new(),
            conns: HashMap::new(),
            prompts: VecDeque::new(),
            secret_input: TextEdit::new(""),
            keyboard_answers: Vec::new(),
            last_prompt_conn: None,
            explorer: ExplorerState::default(),
            next_seq: 1,
        }
    }

    fn seq(&mut self) -> u64 {
        let v = self.next_seq;
        self.next_seq += 1;
        v
    }

    pub fn has_active_work(&self) -> bool {
        !self.conns.is_empty()
            || !self.prompts.is_empty()
            || self.explorer.loading
            || self.explorer.transfers.iter().any(|t| t.active)
    }

    fn expected_key(&self, host: &str, port: u16) -> Option<ExpectedHostKey> {
        self.known_hosts
            .iter()
            .find(|k| k.host == host && k.port == port)
            .map(|k| ExpectedHostKey {
                algorithm: k.algorithm.clone(),
                fingerprint: k.fingerprint.clone(),
            })
    }

    fn persist_sessions(&self) {
        let state = SshSessionsState {
            version: 1,
            sessions: self.sessions.clone(),
        };
        let _ = session::ssh_sessions::save_ssh_sessions(
            &session::ssh_sessions::ssh_sessions_path(),
            &state,
        );
    }

    fn persist_known_hosts(&self) {
        let state = KnownHostsState {
            version: 1,
            hosts: self.known_hosts.clone(),
        };
        let _ = session::known_hosts::save_known_hosts(
            &session::known_hosts::known_hosts_path(),
            &state,
        );
    }
}

fn current_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn os_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

impl State {
    // -- connect dialog ----------------------------------------------------

    pub fn open_connect_dialog(&mut self) {
        self.ssh.connect_open = true;
        self.ssh.explorer.open = false;
        if self.ssh.form.host.text.is_empty()
            && let Some(first) = self.ssh.sessions.first()
        {
            self.select_ssh_session(&first.id.clone());
        }
    }

    pub fn select_ssh_session(&mut self, id: &str) {
        let Some(sess) = self.ssh.sessions.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.ssh.form.selected_id = Some(sess.id.clone());
        self.ssh.form.name = TextEdit::new(sess.name.clone());
        self.ssh.form.host = TextEdit::new(sess.host.clone());
        self.ssh.form.port = TextEdit::new(sess.port.to_string());
        self.ssh.form.user = TextEdit::new(sess.user.clone());
        self.ssh.form.auth_kind = sess.auth_kind.clone();
        self.ssh.form.key_path = TextEdit::new(sess.key_path.clone().unwrap_or_default());
        self.ssh.form.remote_dir = TextEdit::new(sess.remote_dir.clone().unwrap_or_default());
        self.ssh.note = String::new();
    }

    pub fn new_ssh_form(&mut self) {
        self.ssh.form.selected_id = None;
        self.ssh.form.name = TextEdit::new("");
        self.ssh.form.host = TextEdit::new("");
        self.ssh.form.port = TextEdit::new("22");
        self.ssh.form.user = TextEdit::new("");
        self.ssh.form.auth_kind = "password".to_string();
        self.ssh.form.key_path = TextEdit::new("");
        self.ssh.form.remote_dir = TextEdit::new("");
        self.ssh.note = String::new();
    }

    pub fn delete_selected_ssh_session(&mut self) {
        let Some(id) = self.ssh.form.selected_id.take() else {
            return;
        };
        self.ssh.sessions.retain(|s| s.id != id);
        self.ssh.persist_sessions();
        self.new_ssh_form();
        self.ssh.note = "Session deleted.".to_string();
    }

    fn form_session(&self) -> SshSession {
        let user = form_user(&self.ssh.form.user.text, &self.settings.ssh.default_user);
        let host = self.ssh.form.host.text.trim().to_string();
        let port = self.ssh.form.port.text.trim().parse::<u16>().unwrap_or(22);
        let name = {
            let n = self.ssh.form.name.text.trim().to_string();
            if n.is_empty() {
                if user.is_empty() {
                    host.clone()
                } else {
                    format!("{user}@{host}")
                }
            } else {
                n
            }
        };
        SshSession {
            id: self
                .ssh
                .form
                .selected_id
                .clone()
                .unwrap_or_else(session::new_ssh_session_id),
            name,
            host,
            port,
            user,
            auth_kind: self.ssh.form.auth_kind.clone(),
            key_path: opt_string(&self.ssh.form.key_path.text),
            remote_dir: opt_string(&self.ssh.form.remote_dir.text),
            folder: None,
            color: None,
        }
    }

    pub fn save_form_session(&mut self) {
        let sess = self.form_session();
        if sess.host.is_empty() {
            self.ssh.note = "Host is required.".to_string();
            return;
        }
        match self.ssh.sessions.iter_mut().find(|s| s.id == sess.id) {
            Some(existing) => *existing = sess.clone(),
            None => self.ssh.sessions.push(sess.clone()),
        }
        self.ssh.form.selected_id = Some(sess.id.clone());
        self.ssh.persist_sessions();
        self.ssh.note = format!("Saved {}.", sess.title());
    }

    pub fn connect_from_form(&mut self) {
        self.save_form_session();
        if self.ssh.note == "Host is required." {
            return;
        }
        let Some(sess) = self
            .ssh
            .sessions
            .iter()
            .find(|s| Some(&s.id) == self.ssh.form.selected_id.as_ref())
            .cloned()
        else {
            return;
        };
        self.ssh.connect_open = false;
        self.connect_session(&sess);
    }

    pub fn quick_connect(&mut self) {
        let text = self.ssh.form.quick.text.trim().to_string();
        let Some((user, host, port)) = session::parse_quick_connect(&text) else {
            self.ssh.note = format!("Cannot parse \"{text}\" as [user@]host[:port].");
            return;
        };
        let user = user.unwrap_or_else(|| {
            form_user(&self.ssh.form.user.text, &self.settings.ssh.default_user)
        });
        let name = if user.is_empty() {
            host.clone()
        } else {
            format!("{user}@{host}")
        };
        let sess = SshSession {
            id: session::new_ssh_session_id(),
            name,
            host,
            port,
            user,
            auth_kind: "password".to_string(),
            key_path: None,
            remote_dir: None,
            folder: None,
            color: None,
        };
        self.ssh.connect_open = false;
        self.connect_session(&sess);
    }

    pub fn connect_saved_ssh(&mut self, id: &str) {
        let Some(sess) = self.ssh.sessions.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.connect_session(&sess);
    }

    pub fn connect_session(&mut self, sess: &SshSession) {
        if self.tabs.len() >= session::MAX_TABS {
            self.ssh.note = format!("Tab limit ({}) reached.", session::MAX_TABS);
            self.ssh.connect_open = true;
            return;
        }
        if session::total_panes(&self.tabs) >= session::MAX_TOTAL_PANES {
            self.ssh.note = format!("Pane limit ({}) reached.", session::MAX_TOTAL_PANES);
            self.ssh.connect_open = true;
            return;
        }
        let pane_id = format!("ssh-pane-{}", self.ssh.seq());
        let title = sess.title();
        let leaf = session::PaneNode::Leaf {
            pane_id: pane_id.clone(),
            cwd: None,
            profile_id: None,
            ssh_session_id: Some(sess.id.clone()),
        };
        self.tabs.push(session::TabState {
            title: title.clone(),
            custom_title: None,
            pinned: None,
            color: None,
            root: leaf,
        });
        self.active_tab = self.tabs.len() - 1;
        self.focused_pane = Some(pane_id.clone());
        self.persist_session();
        self.start_ssh_connection(sess, Some(pane_id), title);
    }

    /// Reconnect a restored SSH leaf into its existing pane.
    pub fn start_ssh_for_pane(&mut self, pane_id: &str, session_id: &str) {
        if self.hub.get(pane_id).is_some() {
            return;
        }
        let Some(sess) = self
            .ssh
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .cloned()
        else {
            return;
        };
        let title = sess.title();
        self.start_ssh_connection(&sess, Some(pane_id.to_string()), title);
    }

    fn start_ssh_connection(
        &mut self,
        sess: &SshSession,
        pane_id: Option<String>,
        title: String,
    ) {
        let conn_id = format!("ssh-conn-{}", self.ssh.seq());
        let user = if sess.user.trim().is_empty() {
            form_user("", &self.settings.ssh.default_user)
        } else {
            sess.user.clone()
        };
        let params = ConnectParams {
            host: sess.host.clone(),
            port: sess.port,
            user: user.clone(),
            auth: auth_params_for(&sess.auth_kind, sess.key_path.as_deref()),
            expected_host_key: self.ssh.expected_key(&sess.host, sess.port),
            open_shell: pane_id.is_some(),
            cols: 80,
            rows: 24,
            term: "xterm-256color".to_string(),
            wake: self.hub.wake_fn(),
        };
        let handle = ssh::SshHandle::connect(params);
        if let Some(pid) = &pane_id {
            let _ = self.hub.spawn_ssh(pid.clone(), handle.clone(), 80, 24);
        }
        self.ssh.conns.insert(
            conn_id.clone(),
            SshConn {
                id: conn_id,
                pane_id,
                title,
                host: sess.host.clone(),
                port: sess.port,
                user,
                session_id: Some(sess.id.clone()),
                handle,
                closed: false,
            },
        );
    }

    fn start_url_connection(&mut self, url: &session::SshUrl, pane_id: Option<String>) -> String {
        let conn_id = format!("ssh-conn-{}", self.ssh.seq());
        let user = url
            .user
            .clone()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| form_user("", &self.settings.ssh.default_user));
        let title = if user.is_empty() {
            url.host.clone()
        } else {
            format!("{user}@{}", url.host)
        };
        let params = ConnectParams {
            host: url.host.clone(),
            port: url.port,
            user: user.clone(),
            auth: AuthParams::PasswordPrompt,
            expected_host_key: self.ssh.expected_key(&url.host, url.port),
            open_shell: pane_id.is_some(),
            cols: 80,
            rows: 24,
            term: "xterm-256color".to_string(),
            wake: self.hub.wake_fn(),
        };
        let handle = ssh::SshHandle::connect(params);
        if let Some(pid) = &pane_id {
            let _ = self.hub.spawn_ssh(pid.clone(), handle.clone(), 80, 24);
        }
        self.ssh.conns.insert(
            conn_id.clone(),
            SshConn {
                id: conn_id.clone(),
                pane_id,
                title,
                host: url.host.clone(),
                port: url.port,
                user,
                session_id: None,
                handle,
                closed: false,
            },
        );
        conn_id
    }

    pub fn queue_url_open(&mut self, url: session::SshUrl) {
        self.ssh.prompts.push_back(PendingPrompt::Url { url });
    }

    // -- prompt answers ------------------------------------------------------

    pub fn answer_host_key_prompt(&mut self, accept: bool) {
        let Some(PendingPrompt::HostKey {
            algorithm,
            fingerprint,
            responder,
            ..
        }) = self.ssh.prompts.pop_front()
        else {
            return;
        };
        if accept {
            // Trust is recorded against the connection awaiting the answer;
            // the prompt itself carries no host, so find it via the conn
            // identified in `ssh_host_key_conn` bookkeeping below.
            if let Some((host, port)) = self.pending_host_key_target() {
                let now = now_ms();
                match self
                    .ssh
                    .known_hosts
                    .iter_mut()
                    .find(|k| k.host == host && k.port == port)
                {
                    Some(existing) => {
                        existing.algorithm = algorithm.clone();
                        existing.fingerprint = fingerprint.clone();
                        existing.updated_ms = now;
                    }
                    None => self.ssh.known_hosts.push(session::KnownHost {
                        host,
                        port,
                        algorithm: algorithm.clone(),
                        fingerprint: fingerprint.clone(),
                        first_seen_ms: now,
                        updated_ms: now,
                    }),
                }
                self.ssh.persist_known_hosts();
            }
        }
        let _ = responder.send(accept);
    }

    fn pending_host_key_target(&self) -> Option<(String, u16)> {
        // The awaiting connection is the one whose handle still has unread
        // events handled most recently; prompts are created from a specific
        // conn in drain_ssh_events, which records it on the prompt via the
        // conn id map below. Simpler: keep the last prompted conn id.
        self.ssh
            .last_prompt_conn
            .as_ref()
            .and_then(|id| self.ssh.conns.get(id))
            .map(|c| (c.host.clone(), c.port))
    }

    pub fn cancel_front_prompt(&mut self) {
        let Some(prompt) = self.ssh.prompts.pop_front() else {
            return;
        };
        match prompt {
            PendingPrompt::HostKey { responder, .. } => {
                let _ = responder.send(false);
            }
            PendingPrompt::Secret { responder, .. } => {
                let _ = responder.send(None);
            }
            PendingPrompt::Keyboard { responder, .. } => {
                let _ = responder.send(Vec::new());
            }
            PendingPrompt::Url { .. } => {}
        }
    }

    pub fn submit_secret_prompt(&mut self) {
        if !matches!(self.ssh.prompts.front(), Some(PendingPrompt::Secret { .. })) {
            return;
        }
        let value = self.ssh.secret_input.text.clone();
        self.ssh.secret_input = TextEdit::new("");
        let Some(PendingPrompt::Secret { responder, .. }) = self.ssh.prompts.pop_front() else {
            return;
        };
        let _ = responder.send(Some(value));
    }

    pub fn submit_keyboard_prompt(&mut self) {
        if !matches!(
            self.ssh.prompts.front(),
            Some(PendingPrompt::Keyboard { .. })
        ) {
            return;
        }
        let values: Vec<String> = self
            .ssh
            .keyboard_answers
            .iter()
            .map(|e| e.text.clone())
            .collect();
        self.ssh.keyboard_answers.clear();
        let Some(PendingPrompt::Keyboard { responder, .. }) = self.ssh.prompts.pop_front()
        else {
            return;
        };
        let _ = responder.send(values);
    }

    pub fn keyboard_answer_mut(&mut self, i: usize) -> &mut TextEdit {
        let i = i.min(self.ssh.keyboard_answers.len().saturating_sub(1));
        &mut self.ssh.keyboard_answers[i]
    }

    pub fn accept_url_prompt(&mut self) {
        let Some(PendingPrompt::Url { url }) = self.ssh.prompts.pop_front() else {
            return;
        };
        if url.scheme == "sftp" {
            let conn_id = self.start_url_connection(&url, None);
            let start_path = if url.path.is_empty() {
                ".".to_string()
            } else {
                url.path.clone()
            };
            self.open_explorer_for_conn(&conn_id, &start_path);
        } else {
            if self.tabs.len() >= session::MAX_TABS {
                self.ssh.note = format!("Tab limit ({}) reached.", session::MAX_TABS);
                return;
            }
            let pane_id = format!("ssh-pane-{}", self.ssh.seq());
            let title = match url.user.as_deref() {
                Some(u) if !u.is_empty() => format!("{u}@{}", url.host),
                _ => url.host.clone(),
            };
            let leaf = session::PaneNode::Leaf {
                pane_id: pane_id.clone(),
                cwd: None,
                profile_id: None,
                ssh_session_id: None,
            };
            self.tabs.push(session::TabState {
                title,
                custom_title: None,
                pinned: None,
                color: None,
                root: leaf,
            });
            self.active_tab = self.tabs.len() - 1;
            self.focused_pane = Some(pane_id.clone());
            self.persist_session();
            self.start_url_connection(&url, Some(pane_id));
        }
    }

    // -- explorer ------------------------------------------------------------

    pub fn open_explorer_for_pane(&mut self, pane_id: &str) {
        let conn_id = self
            .ssh
            .conns
            .values()
            .find(|c| c.pane_id.as_deref() == Some(pane_id) && !c.closed)
            .map(|c| c.id.clone());
        match conn_id {
            Some(id) => {
                let sess_dir = self
                    .ssh
                    .conns
                    .get(&id)
                    .and_then(|c| c.session_id.as_ref())
                    .and_then(|sid| self.ssh.sessions.iter().find(|s| &s.id == sid))
                    .map(|s| s.remote_dir.clone().unwrap_or_default())
                    .unwrap_or_default();
                let start = if sess_dir.trim().is_empty() {
                    ".".to_string()
                } else {
                    sess_dir
                };
                self.open_explorer_for_conn(&id, &start);
            }
            None => {
                self.ssh.note = "No active SSH connection for this pane.".to_string();
            }
        }
    }

    pub fn open_explorer(&mut self) {
        if let Some(pid) = self.focused_pane_id() {
            let has = self
                .ssh
                .conns
                .values()
                .any(|c| c.pane_id.as_deref() == Some(pid.as_str()) && !c.closed);
            if has {
                self.open_explorer_for_pane(&pid);
                return;
            }
        }
        if let Some(id) = self
            .ssh
            .conns
            .values()
            .find(|c| !c.closed)
            .map(|c| c.id.clone())
        {
            self.open_explorer_for_conn(&id, ".");
            return;
        }
        self.open_connect_dialog();
        self.ssh.note = "Connect to a host first, then open the SFTP explorer.".to_string();
    }

    fn open_explorer_for_conn(&mut self, conn_id: &str, start_path: &str) {
        self.ssh.explorer.open = true;
        self.ssh.connect_open = false;
        self.ssh.explorer.conn_id = Some(conn_id.to_string());
        self.ssh.explorer.remote_path = start_path.to_string();
        self.ssh.explorer.remote_entries.clear();
        self.ssh.explorer.selected_remote = None;
        self.refresh_local_listing();
        self.explorer_canonicalize();
        self.refresh_remote_listing();
    }

    fn explorer_canonicalize(&mut self) {
        let Some(handle) = self.explorer_handle() else {
            return;
        };
        let request = self.ssh.seq();
        self.ssh.explorer.pending_path_request = Some(request);
        let path = self.ssh.explorer.remote_path.clone();
        handle.send(SshCmd::SftpCanonicalize { request, path });
    }

    pub fn refresh_remote_listing(&mut self) {
        let Some(handle) = self.explorer_handle() else {
            return;
        };
        let request = self.ssh.seq();
        self.ssh.explorer.pending_request = Some(request);
        self.ssh.explorer.loading = true;
        let path = self.ssh.explorer.remote_path.clone();
        handle.send(SshCmd::SftpList { request, path });
    }

    pub fn refresh_local_listing(&mut self) {
        self.ssh.explorer.local_path_edit =
            TextEdit::new(self.ssh.explorer.local_path.to_string_lossy().to_string());
        match read_local_dir(&self.ssh.explorer.local_path) {
            Ok(entries) => {
                self.ssh.explorer.local_entries = entries;
                self.ssh.explorer.message = String::new();
            }
            Err(e) => {
                self.ssh.explorer.local_entries.clear();
                self.ssh.explorer.message = format!("Local folder: {e}");
            }
        }
    }

    fn explorer_handle(&self) -> Option<SshHandle> {
        let id = self.ssh.explorer.conn_id.as_ref()?;
        self.ssh.conns.get(id).map(|c| c.handle.clone())
    }

    pub fn explorer_click_local(&mut self, name: &str, _is_dir: bool) {
        if self.ssh.explorer.selected_local.as_deref() == Some(name) {
            let path = self.ssh.explorer.local_path.join(name);
            if path.is_dir() {
                self.ssh.explorer.local_path = path;
                self.ssh.explorer.selected_local = None;
                self.refresh_local_listing();
                return;
            }
        }
        self.ssh.explorer.selected_local = Some(name.to_string());
    }

    pub fn explorer_click_remote(&mut self, name: &str, is_dir: bool) {
        if self.ssh.explorer.selected_remote.as_deref() == Some(name) && is_dir {
            self.ssh.explorer.remote_path =
                ssh::remote_join(&self.ssh.explorer.remote_path, name);
            self.ssh.explorer.selected_remote = None;
            self.refresh_remote_listing();
            return;
        }
        self.ssh.explorer.selected_remote = Some(name.to_string());
    }

    pub fn explorer_local_up(&mut self) {
        if let Some(parent) = self.ssh.explorer.local_path.parent() {
            self.ssh.explorer.local_path = parent.to_path_buf();
        }
        self.ssh.explorer.selected_local = None;
        self.refresh_local_listing();
    }

    pub fn explorer_remote_up(&mut self) {
        self.ssh.explorer.remote_path =
            ssh::remote_parent(&self.ssh.explorer.remote_path).to_string();
        self.ssh.explorer.selected_remote = None;
        self.refresh_remote_listing();
    }

    pub fn explorer_set_local_path(&mut self) {
        let text = self.ssh.explorer.local_path_edit.text.trim().to_string();
        let p = PathBuf::from(&text);
        if p.is_dir() {
            self.ssh.explorer.local_path = p;
            self.ssh.explorer.selected_local = None;
            self.refresh_local_listing();
        } else {
            self.ssh.explorer.message = format!("Not a folder: {text}");
        }
    }

    pub fn explorer_set_remote_path(&mut self) {
        let t = self.ssh.explorer.remote_path_edit.text.trim().to_string();
        if !t.is_empty() {
            self.ssh.explorer.remote_path = t;
            self.ssh.explorer.selected_remote = None;
            self.explorer_canonicalize();
            self.refresh_remote_listing();
        }
    }

    pub fn explorer_upload_selected(&mut self) {
        let Some(name) = self.ssh.explorer.selected_local.clone() else {
            self.ssh.explorer.message = "Select a local file first.".to_string();
            return;
        };
        let local = self.ssh.explorer.local_path.join(&name);
        if !local.is_file() {
            self.ssh.explorer.message = format!("{name} is not a file.");
            return;
        }
        let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
        let remote = ssh::remote_join(&self.ssh.explorer.remote_path, &name);
        self.explorer_start_or_confirm(TransferSpec::Upload {
            local,
            remote,
            size,
        });
    }

    pub fn explorer_download_selected(&mut self) {
        let Some(name) = self.ssh.explorer.selected_remote.clone() else {
            self.ssh.explorer.message = "Select a remote file first.".to_string();
            return;
        };
        let entry = self
            .ssh
            .explorer
            .remote_entries
            .iter()
            .find(|e| e.name == name)
            .cloned();
        let Some(entry) = entry else { return };
        if entry.is_dir {
            self.ssh.explorer.message = format!("{name} is a folder.");
            return;
        }
        let local = self.ssh.explorer.local_path.join(&name);
        self.explorer_start_or_confirm(TransferSpec::Download {
            remote: ssh::remote_join(&self.ssh.explorer.remote_path, &name),
            local,
            size: entry.size,
        });
    }

    fn explorer_start_or_confirm(&mut self, spec: TransferSpec) {
        let exists = match &spec {
            TransferSpec::Upload { remote, .. } => self
                .ssh
                .explorer
                .remote_entries
                .iter()
                .any(|e| e.name == remote.rsplit('/').next().unwrap_or(remote)),
            TransferSpec::Download { local, .. } => local.exists(),
        };
        if exists {
            self.ssh.explorer.confirm_overwrite = Some(spec);
        } else {
            self.explorer_begin_transfer(spec);
        }
    }

    pub fn explorer_confirm_overwrite(&mut self, overwrite: bool) {
        let Some(spec) = self.ssh.explorer.confirm_overwrite.take() else {
            return;
        };
        if overwrite {
            self.explorer_begin_transfer(spec);
        }
    }

    fn explorer_begin_transfer(&mut self, spec: TransferSpec) {
        let Some(handle) = self.explorer_handle() else {
            return;
        };
        let id = self.ssh.seq();
        let (label, total) = match &spec {
            TransferSpec::Upload { local, remote, size } => (
                format!(
                    "↑ {} → {}",
                    local.file_name().unwrap_or_default().to_string_lossy(),
                    remote.rsplit('/').next().unwrap_or(remote)
                ),
                *size,
            ),
            TransferSpec::Download { remote, local, size } => (
                format!(
                    "↓ {} → {}",
                    remote.rsplit('/').next().unwrap_or(remote),
                    local.file_name().unwrap_or_default().to_string_lossy()
                ),
                *size,
            ),
        };
        self.ssh.explorer.transfers.push(TransferRow {
            id,
            label,
            done: 0,
            total,
            active: true,
            ok: false,
            message: String::new(),
        });
        let cmd = match spec {
            TransferSpec::Upload { local, remote, .. } => SshCmd::Upload {
                id,
                local,
                remote,
            },
            TransferSpec::Download { remote, local, .. } => SshCmd::Download {
                id,
                remote,
                local,
            },
        };
        handle.send(cmd);
    }

    pub fn explorer_cancel_transfer(&mut self, id: u64) {
        if let Some(handle) = self.explorer_handle() {
            handle.send(SshCmd::CancelTransfer { id });
        }
        if let Some(row) = self.ssh.explorer.transfers.iter_mut().find(|t| t.id == id) {
            row.active = false;
            row.message = "Cancelling…".to_string();
        }
    }

    pub fn explorer_open_new_folder_prompt(&mut self) {
        self.ssh.explorer.confirm_delete = None;
        self.ssh.explorer.prompt = Some(ExplorerPromptKind::NewFolder);
        self.ssh.explorer.prompt_edit = TextEdit::new("");
    }

    pub fn explorer_open_rename_prompt(&mut self) {
        let Some(name) = self.ssh.explorer.selected_remote.clone() else {
            self.ssh.explorer.message = "Select a remote entry first.".to_string();
            return;
        };
        self.ssh.explorer.prompt = Some(ExplorerPromptKind::RenameRemote(name.clone()));
        self.ssh.explorer.prompt_edit = TextEdit::new(name);
    }

    pub fn explorer_submit_prompt(&mut self) {
        let Some(kind) = self.ssh.explorer.prompt.take() else {
            return;
        };
        let value = self.ssh.explorer.prompt_edit.text.trim().to_string();
        if value.is_empty() || value.contains('/') {
            self.ssh.explorer.message = "Name must be one path segment.".to_string();
            return;
        }
        let Some(handle) = self.explorer_handle() else {
            return;
        };
        match kind {
            ExplorerPromptKind::NewFolder => {
                let request = self.ssh.seq();
                let path = ssh::remote_join(&self.ssh.explorer.remote_path, &value);
                handle.send(SshCmd::SftpMkdir { request, path });
            }
            ExplorerPromptKind::RenameRemote(old) => {
                let request = self.ssh.seq();
                let from = ssh::remote_join(&self.ssh.explorer.remote_path, &old);
                let to = ssh::remote_join(&self.ssh.explorer.remote_path, &value);
                handle.send(SshCmd::SftpRename {
                    request,
                    from,
                    to,
                });
            }
        }
    }

    pub fn explorer_ask_delete(&mut self) {
        if let Some(name) = self.ssh.explorer.selected_remote.clone() {
            self.ssh.explorer.confirm_delete = Some(name);
        } else {
            self.ssh.explorer.message = "Select a remote entry first.".to_string();
        }
    }

    pub fn explorer_confirm_delete(&mut self) {
        let Some(name) = self.ssh.explorer.confirm_delete.take() else {
            return;
        };
        let Some(handle) = self.explorer_handle() else {
            return;
        };
        let path = ssh::remote_join(&self.ssh.explorer.remote_path, &name);
        let is_dir = self
            .ssh
            .explorer
            .remote_entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.is_dir)
            .unwrap_or(false);
        let request = self.ssh.seq();
        handle.send(SshCmd::SftpRemove {
            request,
            path,
            is_dir,
        });
        self.ssh.explorer.selected_remote = None;
    }

    pub fn forget_all_host_keys(&mut self) {
        self.ssh.known_hosts.clear();
        self.ssh.persist_known_hosts();
    }

    // -- event drain ---------------------------------------------------------

    pub fn drain_ssh_events(&mut self) -> bool {
        let mut changed = false;
        let conn_ids: Vec<String> = self.ssh.conns.keys().cloned().collect();
        for cid in conn_ids {
            let events = self
                .ssh
                .conns
                .get(&cid)
                .map(|c| c.handle.drain_events())
                .unwrap_or_default();
            for event in events {
                changed = true;
                self.handle_ssh_event(&cid, event);
            }
        }
        // Prune fully-closed connections whose pane is gone.
        let dead: Vec<String> = self
            .ssh
            .conns
            .values()
            .filter(|c| c.closed && c.pane_id.as_ref().is_none_or(|p| self.hub.get(p).is_none()))
            .map(|c| c.id.clone())
            .collect();
        for id in dead {
            self.ssh.conns.remove(&id);
        }
        changed
    }

    fn handle_ssh_event(&mut self, conn_id: &str, event: SshEvent) {
        let pane_id = self
            .ssh
            .conns
            .get(conn_id)
            .and_then(|c| c.pane_id.clone());
        match event {
            SshEvent::Data(bytes) => {
                if let Some(pid) = &pane_id
                    && let Some(handle) = self.hub.get(pid)
                {
                    handle.feed_output(&bytes);
                }
            }
            SshEvent::Status(msg) => {
                if let Some(pid) = &pane_id {
                    self.feed_pane_line(pid, &format!("[involvex ssh] {msg}"));
                }
            }
            SshEvent::Failed(msg) => {
                if let Some(pid) = &pane_id {
                    self.feed_pane_line(pid, &format!("[involvex ssh] failed: {msg}"));
                }
                if self.ssh.explorer.conn_id.as_deref() == Some(conn_id) {
                    self.ssh.explorer.message = msg;
                    self.ssh.explorer.loading = false;
                }
            }
            SshEvent::Closed => {
                if let Some(conn) = self.ssh.conns.get_mut(conn_id) {
                    conn.closed = true;
                }
                if let Some(pid) = &pane_id {
                    self.feed_pane_line(pid, "[involvex ssh] connection closed.");
                }
                if self.ssh.explorer.conn_id.as_deref() == Some(conn_id) {
                    self.ssh.explorer.loading = false;
                    self.ssh.explorer.message = "Connection closed.".to_string();
                }
            }
            SshEvent::HostKeyPrompt {
                algorithm,
                fingerprint,
                changed,
                responder,
            } => {
                self.ssh.last_prompt_conn = Some(conn_id.to_string());
                self.ssh.prompts.push_back(PendingPrompt::HostKey {
                    algorithm,
                    fingerprint,
                    changed,
                    responder,
                });
            }
            SshEvent::SecretPrompt {
                kind,
                label,
                responder,
            } => {
                self.ssh.secret_input = TextEdit::new("");
                self.ssh.prompts.push_back(PendingPrompt::Secret {
                    kind,
                    label,
                    responder,
                });
            }
            SshEvent::KeyboardPrompt {
                name,
                instructions,
                prompts,
                responder,
            } => {
                self.ssh.keyboard_answers =
                    prompts.iter().map(|_| TextEdit::new("")).collect();
                self.ssh.prompts.push_back(PendingPrompt::Keyboard {
                    name,
                    instructions,
                    prompts,
                    responder,
                });
            }
            SshEvent::SftpList {
                request,
                path,
                entries,
            } => {
                if self.ssh.explorer.pending_request == Some(request) {
                    self.ssh.explorer.pending_request = None;
                    self.ssh.explorer.loading = false;
                    self.ssh.explorer.remote_entries = entries;
                    self.ssh.explorer.remote_path_edit = TextEdit::new(path.clone());
                    self.ssh.explorer.remote_path = path;
                    self.ssh.explorer.selected_remote = None;
                }
            }
            SshEvent::SftpPath { request, path } => {
                if self.ssh.explorer.pending_path_request == Some(request) {
                    self.ssh.explorer.pending_path_request = None;
                    self.ssh.explorer.remote_path_edit = TextEdit::new(path.clone());
                    self.ssh.explorer.remote_path = path;
                }
            }
            SshEvent::SftpOpDone {
                ok, message, ..
            } => {
                self.ssh.explorer.message = if ok {
                    message
                } else {
                    format!("Operation failed: {message}")
                };
                if ok {
                    self.refresh_remote_listing();
                }
            }
            SshEvent::TransferProgress { id, done, total } => {
                if let Some(row) = self.ssh.explorer.transfers.iter_mut().find(|t| t.id == id) {
                    row.done = done;
                    row.total = total;
                }
            }
            SshEvent::TransferDone { id, ok, message } => {
                if let Some(row) = self.ssh.explorer.transfers.iter_mut().find(|t| t.id == id) {
                    row.active = false;
                    row.ok = ok;
                    row.message = message;
                }
                self.refresh_local_listing();
                self.refresh_remote_listing();
            }
        }
    }

    fn feed_pane_line(&self, pane_id: &str, line: &str) {
        if let Some(handle) = self.hub.get(pane_id) {
            let text = format!("\r\n{line}\r\n");
            handle.feed_output(text.as_bytes());
        }
    }
}

fn form_user(typed: &str, configured_default: &str) -> String {
    let t = typed.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let d = configured_default.trim();
    if !d.is_empty() {
        return d.to_string();
    }
    os_username()
}

fn auth_params_for(kind: &str, key_path: Option<&str>) -> AuthParams {
    match kind {
        "key" => AuthParams::KeyFile {
            path: PathBuf::from(key_path.unwrap_or("").trim()),
            passphrase: None,
        },
        "agent" => AuthParams::Agent,
        "keyboard" => AuthParams::KeyboardInteractive,
        "none" => AuthParams::None,
        _ => AuthParams::PasswordPrompt,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn read_local_dir(dir: &Path) -> Result<Vec<LocalEntry>, String> {
    let mut entries = Vec::new();
    let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for item in rd.flatten() {
        let md = item.metadata().ok();
        let is_dir = md.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let mtime = md
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        entries.push(LocalEntry {
            name: item.file_name().to_string_lossy().to_string(),
            path: item.path(),
            is_dir,
            size: md.map(|m| m.len()).unwrap_or(0),
            mtime,
        });
    }
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    Ok(entries)
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_unix(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    // Howard Hinnant civil-from-days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100 + yoe / 400);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn opt_string(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}
