//! Check-only update banner state. Network work runs off the UI thread.

use std::sync::mpsc::{self, Receiver, Sender};
#[cfg(not(test))]
use std::thread;

#[cfg(not(test))]
use session::fetch_latest_release;
use session::{LatestRelease, current_version, version_is_newer};

#[derive(Debug, Clone)]
pub struct UpdateBanner {
    pub tag: String,
    pub html_url: String,
}

#[cfg_attr(test, allow(dead_code))]
pub enum UpdateCheckResult {
    Latest(LatestRelease),
    Failed(String),
}

pub struct UpdateUiState {
    pub banner: Option<UpdateBanner>,
    pub busy: bool,
    startup_started: bool,
    manual: bool,
    tx: Sender<UpdateCheckResult>,
    rx: Receiver<UpdateCheckResult>,
}

impl UpdateUiState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            banner: None,
            busy: false,
            startup_started: false,
            manual: false,
            tx,
            rx,
        }
    }

    pub fn has_active_work(&self) -> bool {
        self.busy
    }
}

impl crate::State {
    pub fn start_startup_update_check(&mut self) {
        if self.updates.startup_started {
            return;
        }
        self.updates.startup_started = true;
        if self.settings.window.check_updates_on_startup {
            self.begin_update_check(false);
        }
    }

    pub fn check_for_updates(&mut self) {
        self.begin_update_check(true);
    }

    fn begin_update_check(&mut self, manual: bool) {
        if self.updates.busy {
            if manual {
                self.settings_note = "Already checking for updates.".into();
            }
            return;
        }
        self.updates.busy = true;
        self.updates.manual = manual;
        if manual {
            self.settings_note = "Checking for updates…".into();
        }
        let tx = self.updates.tx.clone();
        #[cfg(not(test))]
        thread::spawn(move || {
            let result = match fetch_latest_release() {
                Ok(latest) => UpdateCheckResult::Latest(latest),
                Err(err) => UpdateCheckResult::Failed(err),
            };
            let _ = tx.send(result);
        });
        #[cfg(test)]
        {
            let _ = tx;
            self.updates.busy = false;
            if manual {
                self.settings_note = "Update check skipped in tests.".into();
            }
        }
    }

    pub fn dismiss_update_banner(&mut self) {
        self.updates.banner = None;
    }

    pub fn poll_updates(&mut self) -> bool {
        let mut changed = false;
        while let Ok(result) = self.updates.rx.try_recv() {
            self.updates.busy = false;
            let manual = self.updates.manual;
            self.updates.manual = false;
            match result {
                UpdateCheckResult::Latest(latest) => {
                    if version_is_newer(&latest.tag, current_version()) {
                        self.updates.banner = Some(UpdateBanner {
                            tag: latest.tag.clone(),
                            html_url: latest.html_url,
                        });
                        if manual {
                            self.settings_note = format!("Update available: {}", latest.tag);
                        }
                    } else if manual {
                        self.updates.banner = None;
                        self.settings_note =
                            format!("You're on the latest release ({}).", current_version());
                    }
                }
                UpdateCheckResult::Failed(err) => {
                    if manual {
                        self.settings_note = format!("Could not check for updates: {err}");
                    }
                }
            }
            changed = true;
        }
        changed
    }
}
