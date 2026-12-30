//! Gist sync UI state. Network work runs on a background thread; results
//! return through an mpsc drained from `poll_state`. One field on `State`
//! keeps hot-patch restarts rare.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use rune::TextEdit;
use session::{
    AppSettings, DeviceCodePending, PullOutcome, PushOutcome, ShellMemoryState, SyncStatus,
    SyncTokenState, SyncValidation,
};

use crate::State;

pub enum SyncResult {
    DeviceReady(u64, DeviceCodePending),
    LoginDone(u64, Result<SyncStatus, String>),
    Push(PushOutcome),
    Pull(Result<PullOutcome, String>),
    StartupPull(Result<Option<PullOutcome>, String>),
    Validated(SyncValidation),
    Unlinked(SyncStatus),
    ClientIdSaved(SyncStatus),
}

pub struct SyncUiState {
    pub status: SyncStatus,
    pub validation: Option<SyncValidation>,
    pub busy: bool,
    pub message: String,
    pub pending_code: Option<String>,
    pub pending_uri: Option<String>,
    pub confirm_remote_at: Option<u64>,
    pub client_id_edit: TextEdit,
    pub cancel: Arc<AtomicBool>,
    login_gen: u64,
    tx: Sender<SyncResult>,
    rx: Receiver<SyncResult>,
    startup_started: bool,
    pub tab_refreshed: bool,
}

impl SyncUiState {
    pub fn load() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            status: session::get_sync_status(),
            validation: None,
            busy: false,
            message: String::new(),
            pending_code: None,
            pending_uri: None,
            confirm_remote_at: None,
            client_id_edit: TextEdit::new(""),
            cancel: Arc::new(AtomicBool::new(false)),
            login_gen: 0,
            tx,
            rx,
            startup_started: false,
            tab_refreshed: false,
        }
    }

    pub fn has_active_work(&self) -> bool {
        self.busy
    }
}

impl State {
    pub fn persist_settings_quiet(&self) {
        let _ = session::save_settings(
            &session::settings_path(),
            &self.settings,
            &self.settings_raw,
        );
    }

    pub fn refresh_sync_status(&mut self) {
        self.sync.status = session::get_sync_status();
    }

    pub fn on_sync_tab_opened(&mut self) {
        self.refresh_sync_status();
        if self.sync.tab_refreshed || self.sync.busy {
            return;
        }
        self.sync.tab_refreshed = true;
        if self.sync.status.linked {
            #[cfg(not(test))]
            self.start_sync_validate();
        }
    }

    pub fn start_startup_pull(&mut self) {
        if self.sync.startup_started {
            return;
        }
        self.sync.startup_started = true;
        self.refresh_sync_status();
        if !self.sync.status.linked || self.sync.busy {
            return;
        }
        self.sync.busy = true;
        let settings = self.settings.clone();
        let memory = self.shell_memory.clone();
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let result = session::pull_on_startup(&settings, &memory);
            let _ = tx.send(SyncResult::StartupPull(result));
        });
    }

    #[cfg_attr(test, allow(dead_code))]
    fn start_sync_validate(&mut self) {
        if self.sync.busy {
            return;
        }
        self.sync.busy = true;
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let result = session::validate_sync_token();
            let _ = tx.send(SyncResult::Validated(result));
        });
    }

    pub fn start_sync_login(&mut self) {
        if self.sync.busy {
            return;
        }
        self.sync.busy = true;
        self.sync.message.clear();
        self.sync.confirm_remote_at = None;
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync.cancel = Arc::new(AtomicBool::new(false));
        self.sync.login_gen = self.sync.login_gen.wrapping_add(1);
        let login_id = self.sync.login_gen;
        let cancel = self.sync.cancel.clone();
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let device = match session::start_device_login() {
                Ok(device) => device,
                Err(error) => {
                    let _ = tx.send(SyncResult::LoginDone(login_id, Err(error)));
                    return;
                }
            };
            let _ = tx.send(SyncResult::DeviceReady(login_id, device.clone()));
            let client_id = session::resolve_client_id(&session::load_sync_state());
            match session::poll_access_token(&client_id, &device, &cancel) {
                Ok((token, login)) => {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(SyncResult::LoginDone(
                            login_id,
                            Err("Login canceled".into()),
                        ));
                        return;
                    }
                    let finished = session::finish_device_login(&token, login);
                    let _ = tx.send(SyncResult::LoginDone(login_id, finished));
                }
                Err(error) => {
                    let _ = tx.send(SyncResult::LoginDone(login_id, Err(error)));
                }
            }
        });
    }

    pub fn cancel_sync_login(&mut self) {
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync.login_gen = self.sync.login_gen.wrapping_add(1);
        self.sync.pending_code = None;
        self.sync.pending_uri = None;
        self.sync.busy = false;
        self.sync.message = "Login canceled".into();
    }

    pub fn start_sync_push(&mut self, force: bool) {
        if self.sync.busy {
            return;
        }
        self.sync.busy = true;
        self.sync.message.clear();
        if force {
            self.sync.confirm_remote_at = None;
        }
        let settings = self.settings.clone();
        let memory = self.shell_memory.clone();
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let outcome = session::push_portable(&settings, &memory, force);
            let _ = tx.send(SyncResult::Push(outcome));
        });
    }

    pub fn start_sync_pull(&mut self) {
        if self.sync.busy {
            return;
        }
        self.sync.busy = true;
        self.sync.message.clear();
        self.sync.confirm_remote_at = None;
        let settings = self.settings.clone();
        let memory = self.shell_memory.clone();
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let result = session::pull_portable(&settings, &memory);
            let _ = tx.send(SyncResult::Pull(result));
        });
    }

    pub fn start_sync_unlink(&mut self) {
        if self.sync.busy {
            return;
        }
        self.sync.cancel.store(true, Ordering::Relaxed);
        self.sync.busy = true;
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let status = session::unlink_sync();
            let _ = tx.send(SyncResult::Unlinked(status));
        });
    }

    pub fn save_sync_client_id(&mut self) {
        let id = self.sync.client_id_edit.text.trim().to_string();
        if id.is_empty() || self.sync.busy {
            return;
        }
        self.sync.busy = true;
        let tx = self.sync.tx.clone();
        thread::spawn(move || {
            let status = session::set_sync_client_id(&id);
            let _ = tx.send(SyncResult::ClientIdSaved(status));
        });
    }

    pub fn dismiss_sync_overwrite(&mut self) {
        self.sync.confirm_remote_at = None;
        self.sync.message = "Push canceled".into();
    }

    fn apply_pulled(&mut self, settings: AppSettings, memory: ShellMemoryState) {
        self.settings = settings;
        self.shell_memory = memory;
        self.sync_settings_edits();
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.hub.set_scrollback(self.settings.terminal.scrollback);
        self.apply_hub_profiles();
        self.persist_settings_quiet();
        self.persist_shell_memory();
    }

    pub fn poll_sync(&mut self) -> bool {
        let mut changed = false;
        while let Ok(result) = self.sync.rx.try_recv() {
            changed = true;
            match result {
                SyncResult::DeviceReady(login_id, device) => {
                    if login_id != self.sync.login_gen {
                        continue;
                    }
                    let open = device
                        .verification_uri_complete
                        .clone()
                        .unwrap_or_else(|| device.verification_uri.clone());
                    self.sync.pending_code = Some(device.user_code);
                    self.sync.pending_uri = Some(device.verification_uri);
                    let _ = session::open_target(&open);
                }
                SyncResult::LoginDone(login_id, result) => {
                    if login_id != self.sync.login_gen {
                        continue;
                    }
                    self.sync.busy = false;
                    self.sync.pending_code = None;
                    self.sync.pending_uri = None;
                    match result {
                        Ok(status) => {
                            self.sync.status = status;
                            let who = self
                                .sync
                                .status
                                .login
                                .clone()
                                .unwrap_or_else(|| "GitHub".into());
                            self.sync.message = format!("Signed in as {who}");
                            self.sync.validation = None;
                            self.sync.tab_refreshed = false;
                        }
                        Err(error) => {
                            self.sync.message = error;
                            self.refresh_sync_status();
                        }
                    }
                }
                SyncResult::Push(outcome) => {
                    self.sync.busy = false;
                    match outcome {
                        PushOutcome::Done { status } => {
                            self.sync.status = status;
                            self.sync.confirm_remote_at = None;
                            self.sync.message = "Pushed to gist".into();
                        }
                        PushOutcome::NeedsConfirm {
                            remote_updated_at,
                            status,
                        } => {
                            self.sync.status = status;
                            self.sync.confirm_remote_at = Some(remote_updated_at);
                            self.sync.message =
                                "Remote gist is newer than this machine. Push anyway?".into();
                        }
                        PushOutcome::Error { error, status } => {
                            self.sync.status = status;
                            self.sync.message = error;
                        }
                    }
                }
                SyncResult::Pull(result) => {
                    self.sync.busy = false;
                    match result {
                        Ok(outcome) => {
                            self.apply_pulled(outcome.settings, outcome.shell_memory);
                            self.sync.status = outcome.status;
                            self.sync.message = "Pulled from gist".into();
                        }
                        Err(error) => {
                            self.sync.message = error;
                            self.refresh_sync_status();
                        }
                    }
                }
                SyncResult::StartupPull(result) => {
                    self.sync.busy = false;
                    match result {
                        Ok(Some(outcome)) => {
                            self.apply_pulled(outcome.settings, outcome.shell_memory);
                            self.sync.status = outcome.status;
                        }
                        Ok(None) => {}
                        Err(_) => {
                            self.refresh_sync_status();
                        }
                    }
                }
                SyncResult::Validated(validation) => {
                    self.sync.busy = false;
                    if validation.state == SyncTokenState::Valid
                        && let Some(login) = validation.login.clone()
                    {
                        self.sync.status.login = Some(login);
                    }
                    self.sync.validation = Some(validation);
                }
                SyncResult::Unlinked(status) => {
                    self.sync.busy = false;
                    self.sync.status = status;
                    self.sync.validation = None;
                    self.sync.pending_code = None;
                    self.sync.pending_uri = None;
                    self.sync.message = "Unlinked".into();
                    self.sync.tab_refreshed = false;
                }
                SyncResult::ClientIdSaved(status) => {
                    self.sync.busy = false;
                    self.sync.status = status;
                    self.sync.message = "Client ID saved".into();
                }
            }
        }
        changed
    }
}
