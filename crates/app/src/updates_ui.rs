//! Update banner state: check-only lookup, verified Windows download, and
//! installer launch behind an explicit user action. Network and hashing work
//! run off the UI thread; a download is only installable after the published
//! `.sha256` sidecar verified it (see `session::updates`).

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

#[cfg(not(test))]
use std::thread;

use session::{
    LatestRelease, VerifiedDownload, WindowsUpdate, current_version, select_windows_update,
    version_is_newer,
};
#[cfg(all(windows, not(test)))]
use session::{download_and_verify_windows_update, update_download_dir};

#[derive(Debug, Clone)]
pub struct UpdateBanner {
    pub tag: String,
    pub html_url: String,
    /// Versioned Windows Setup asset + sidecar, when the release ships both.
    /// `None` keeps the banner check-only (Open release still works).
    pub windows_update: Option<WindowsUpdate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    Downloading,
    /// Verified file is on disk; installing still needs a separate click.
    ReadyToInstall,
    /// Installer was spawned; the app is quitting so Setup can replace files.
    Installing,
    /// Last check or download failed; `status` carries the message.
    Failed,
}

#[cfg_attr(test, allow(dead_code))]
pub enum UpdateCheckResult {
    Latest(LatestRelease),
    Failed(String),
}

// Only the Windows download thread constructs these; elsewhere the channel
// still exists so `poll_updates` can drain it uniformly.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum UpdateDownloadResult {
    Verified(VerifiedDownload),
    Failed(String),
}

pub struct UpdateUiState {
    pub banner: Option<UpdateBanner>,
    pub busy: bool,
    pub phase: UpdatePhase,
    /// Last failure message shown in the banner / settings note.
    pub status: Option<String>,
    /// Verified Setup file waiting for the install click. Never set from an
    /// unverified download.
    pub verified: Option<VerifiedDownload>,
    startup_started: bool,
    manual: bool,
    tx: Sender<UpdateCheckResult>,
    rx: Receiver<UpdateCheckResult>,
    // Cloned only by the Windows download thread; see `UpdateDownloadResult`.
    #[cfg_attr(not(windows), allow(dead_code))]
    download_tx: Sender<UpdateDownloadResult>,
    download_rx: Receiver<UpdateDownloadResult>,
}

impl UpdateUiState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (download_tx, download_rx) = mpsc::channel();
        Self {
            banner: None,
            busy: false,
            phase: UpdatePhase::Idle,
            status: None,
            verified: None,
            startup_started: false,
            manual: false,
            tx,
            rx,
            download_tx,
            download_rx,
        }
    }

    pub fn has_active_work(&self) -> bool {
        self.busy
    }
}

/// Arguments for the verified Inno Setup exe. Visible wizard on purpose:
/// `/VERYSILENT` would trigger the installer's `skipifsilent` post-install
/// launch flag and the app would stay closed after updating. `/CLOSEAPPLICATIONS`
/// restates the `.iss` default explicitly.
pub(crate) fn windows_installer_args() -> Vec<&'static str> {
    vec!["/CLOSEAPPLICATIONS"]
}

/// Spawn the verified Setup exe detached. The running app quits right after a
/// successful spawn (see `install_downloaded_update`), so Inno Setup can close
/// and replace the current binary without corrupting it, then launch the new
/// version from its post-install step.
pub(crate) fn launch_windows_installer(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("verified installer is missing: {}", path.display()));
    }
    #[cfg(windows)]
    {
        std::process::Command::new(path)
            .args(windows_installer_args())
            .spawn()
            .map_err(|err| format!("could not start {}: {err}", path.display()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = windows_installer_args();
        Err("in-app updates are only available on Windows".into())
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
        self.updates.phase = UpdatePhase::Checking;
        self.updates.manual = manual;
        if manual {
            self.settings_note = "Checking for updates…".into();
        }
        let tx = self.updates.tx.clone();
        #[cfg(not(test))]
        thread::spawn(move || {
            let result = match session::fetch_latest_release() {
                Ok(latest) => UpdateCheckResult::Latest(latest),
                Err(err) => UpdateCheckResult::Failed(err),
            };
            let _ = tx.send(result);
        });
        #[cfg(test)]
        {
            let _ = tx;
            self.updates.busy = false;
            self.updates.phase = UpdatePhase::Idle;
            if manual {
                self.settings_note = "Update check skipped in tests.".into();
            }
        }
    }

    /// Start the verified download for the banner release (Windows only).
    /// The checksum sidecar is fetched and checked before the Setup asset;
    /// any failure surfaces in `settings_note`/banner status and leaves no
    /// file behind (handled in `session::updates`).
    pub fn start_update_download(&mut self) {
        #[cfg(not(windows))]
        {
            self.settings_note =
                "In-app updates are only available on Windows; open the release page instead."
                    .into();
        }
        #[cfg(windows)]
        self.start_windows_update_download();
    }

    #[cfg(windows)]
    fn start_windows_update_download(&mut self) {
        if self.updates.busy {
            self.settings_note = "An update check or download is already running.".into();
            return;
        }
        if self.updates.verified.is_some() {
            self.updates.phase = UpdatePhase::ReadyToInstall;
            return;
        }
        let Some(update) = self
            .updates
            .banner
            .as_ref()
            .and_then(|banner| banner.windows_update.clone())
        else {
            self.settings_note =
                "This release has no verified Windows installer; open the release page.".into();
            return;
        };
        self.updates.busy = true;
        self.updates.phase = UpdatePhase::Downloading;
        self.updates.status = None;
        self.settings_note = format!("Downloading update {}…", update.tag);
        let tx = self.updates.download_tx.clone();
        #[cfg(not(test))]
        {
            let dest_dir = update_download_dir();
            thread::spawn(move || {
                let result = match download_and_verify_windows_update(&update, &dest_dir) {
                    Ok(verified) => UpdateDownloadResult::Verified(verified),
                    Err(err) => UpdateDownloadResult::Failed(err),
                };
                let _ = tx.send(result);
            });
        }
        #[cfg(test)]
        {
            let _ = tx;
            self.updates.busy = false;
            self.updates.phase = UpdatePhase::Idle;
            self.settings_note = "Update download skipped in tests.".into();
        }
    }

    /// Install the verified download and quit so Inno Setup can replace the
    /// running binary. On spawn failure the verified file is kept for a retry
    /// and the app stays open.
    pub fn install_downloaded_update(&mut self, tx: &mut rune::Tx) {
        let Some(download) = self.updates.verified.take() else {
            self.settings_note = "No verified update is ready to install.".into();
            return;
        };
        match launch_windows_installer(&download.path) {
            Ok(()) => {
                self.updates.phase = UpdatePhase::Installing;
                self.updates.status = None;
                self.settings_note =
                    "Installer started. Involvex Term will close and restart when it finishes."
                        .into();
                tx.quit();
            }
            Err(err) => {
                self.updates.verified = Some(download);
                self.updates.phase = UpdatePhase::ReadyToInstall;
                self.settings_note = format!("Could not start the installer: {err}");
            }
        }
    }

    pub fn dismiss_update_banner(&mut self) {
        self.updates.banner = None;
        self.updates.status = None;
        if let Some(download) = self.updates.verified.take() {
            let _ = std::fs::remove_file(&download.path);
        }
        if !self.updates.busy {
            self.updates.phase = UpdatePhase::Idle;
        }
    }

    pub fn poll_updates(&mut self) -> bool {
        let mut changed = false;
        while let Ok(result) = self.updates.rx.try_recv() {
            self.updates.busy = false;
            if self.updates.phase == UpdatePhase::Checking {
                self.updates.phase = UpdatePhase::Idle;
            }
            let manual = self.updates.manual;
            self.updates.manual = false;
            match result {
                UpdateCheckResult::Latest(latest) => {
                    if version_is_newer(&latest.tag, current_version()) {
                        let windows_update = select_windows_update(&latest).ok();
                        self.updates.banner = Some(UpdateBanner {
                            tag: latest.tag.clone(),
                            html_url: latest.html_url,
                            windows_update,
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
        while let Ok(result) = self.updates.download_rx.try_recv() {
            self.updates.busy = false;
            match result {
                UpdateDownloadResult::Verified(verified) => {
                    if let Some(banner) = self.updates.banner.as_ref() {
                        let tag = banner.tag.clone();
                        self.updates.status = None;
                        self.updates.verified = Some(verified);
                        self.updates.phase = UpdatePhase::ReadyToInstall;
                        self.settings_note =
                            format!("Update {tag} downloaded and SHA-256 verified.");
                    } else {
                        // Dismissed while the download was running: no banner
                        // left to offer the install action, so discard.
                        let _ = std::fs::remove_file(&verified.path);
                        self.updates.verified = None;
                        self.updates.phase = UpdatePhase::Idle;
                        self.updates.status = None;
                        self.settings_note = "Update download discarded.".into();
                    }
                }
                UpdateDownloadResult::Failed(err) => {
                    self.updates.verified = None;
                    self.updates.phase = UpdatePhase::Failed;
                    self.updates.status = Some(err.clone());
                    self.settings_note = format!("Update download failed: {err}");
                }
            }
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use session::{ReleaseAsset, WindowsUpdate};

    fn fake_windows_update(tag: &str) -> WindowsUpdate {
        let version = session::normalize_version(tag);
        let setup_name = session::windows_setup_asset_name(&version);
        WindowsUpdate {
            tag: tag.into(),
            html_url: "https://example.test/release".into(),
            setup: ReleaseAsset {
                name: setup_name.clone(),
                browser_download_url: "https://example.test/setup.exe".into(),
                size: 3,
            },
            checksum: ReleaseAsset {
                name: format!("{setup_name}.sha256"),
                browser_download_url: "https://example.test/setup.exe.sha256".into(),
                size: 80,
            },
        }
    }

    fn state_with_banner() -> crate::State {
        let mut state = crate::State {
            bootstrapped: true,
            ..crate::State::default()
        };
        state.updates.banner = Some(UpdateBanner {
            tag: "v9.9.9".into(),
            html_url: "https://example.test/release".into(),
            windows_update: Some(fake_windows_update("v9.9.9")),
        });
        state
    }

    #[test]
    fn installer_args_stay_visible_and_close_apps() {
        // No /VERYSILENT: the .iss post-install launch is skipifsilent.
        assert_eq!(windows_installer_args(), vec!["/CLOSEAPPLICATIONS"]);
    }

    #[test]
    fn launch_rejects_missing_installer_file() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope-Setup.exe");
        let err = launch_windows_installer(&missing).unwrap_err();
        assert!(err.contains("verified installer is missing"), "{err}");
    }

    #[test]
    fn poll_verified_download_moves_to_ready_to_install() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("involvex-term-Windows-9.9.9-Setup.exe");
        std::fs::write(&path, b"abc").unwrap();
        let mut state = state_with_banner();
        state.updates.busy = true;
        state.updates.phase = UpdatePhase::Downloading;
        state
            .updates
            .download_tx
            .send(UpdateDownloadResult::Verified(VerifiedDownload {
                path: path.clone(),
                file_name: "involvex-term-Windows-9.9.9-Setup.exe".into(),
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
                bytes: 3,
            }))
            .unwrap();
        assert!(state.poll_updates());
        assert_eq!(state.updates.phase, UpdatePhase::ReadyToInstall);
        assert!(!state.updates.busy);
        assert!(
            state
                .updates
                .verified
                .as_ref()
                .is_some_and(|v| v.path == path)
        );
        assert!(state.settings_note.contains("SHA-256 verified"));
    }

    #[test]
    fn poll_failed_download_shows_error_and_no_verified_file() {
        let mut state = state_with_banner();
        state.updates.busy = true;
        state.updates.phase = UpdatePhase::Downloading;
        state
            .updates
            .download_tx
            .send(UpdateDownloadResult::Failed(
                "SHA-256 mismatch for setup.exe: expected 0, got 1; download discarded".into(),
            ))
            .unwrap();
        assert!(state.poll_updates());
        assert_eq!(state.updates.phase, UpdatePhase::Failed);
        assert!(state.updates.verified.is_none());
        assert!(
            state
                .updates
                .status
                .as_deref()
                .is_some_and(|status| status.contains("SHA-256 mismatch"))
        );
        assert!(state.settings_note.contains("Update download failed"));
    }

    #[test]
    fn dismiss_after_verified_removes_downloaded_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("involvex-term-Windows-9.9.9-Setup.exe");
        std::fs::write(&path, b"abc").unwrap();
        let mut state = state_with_banner();
        state.updates.verified = Some(VerifiedDownload {
            path: path.clone(),
            file_name: "involvex-term-Windows-9.9.9-Setup.exe".into(),
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            bytes: 3,
        });
        state.updates.phase = UpdatePhase::ReadyToInstall;
        state.dismiss_update_banner();
        assert!(state.updates.banner.is_none());
        assert!(state.updates.verified.is_none());
        assert_eq!(state.updates.phase, UpdatePhase::Idle);
        assert!(!path.exists());
    }

    #[test]
    fn poll_verified_after_dismiss_discards_download() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("involvex-term-Windows-9.9.9-Setup.exe");
        std::fs::write(&path, b"abc").unwrap();
        let mut state = state_with_banner();
        state.updates.banner = None;
        state.updates.busy = true;
        state.updates.phase = UpdatePhase::Downloading;
        state
            .updates
            .download_tx
            .send(UpdateDownloadResult::Verified(VerifiedDownload {
                path: path.clone(),
                file_name: "involvex-term-Windows-9.9.9-Setup.exe".into(),
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
                bytes: 3,
            }))
            .unwrap();
        assert!(state.poll_updates());
        assert_eq!(state.updates.phase, UpdatePhase::Idle);
        assert!(state.updates.verified.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn start_download_without_windows_asset_notes_release_page() {
        let mut state = state_with_banner();
        state.updates.banner.as_mut().unwrap().windows_update = None;
        state.start_update_download();
        assert!(!state.updates.busy);
        assert_ne!(state.updates.phase, UpdatePhase::Downloading);
    }
}
