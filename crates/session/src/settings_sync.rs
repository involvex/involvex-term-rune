//! Portable settings sync via a private GitHub Gist and OAuth Device Flow.
//!
//! Mirrors Electron `settingsSync.ts` so Rune and Electron share
//! `~/.involvex-term/sync.json` and the `involvex-term-settings.json` gist.
//! The access token lives only in `sync.json` (mode 0600 on Unix). It is never
//! written to `settings.json`, a gist payload, or logs.

use crate::settings::{
    AgentEnvHooks, AgentSettings, AgentTool, AppSettings, CommandSnippet, FooterSettings, Hotkeys,
    QuakeSettings, QuickCommand, ShellProfile, TabsSettings, ThemeSettings,
};
use crate::shell_memory::{RECENT_COMMANDS_CAP, RECENT_DIRS_CAP, ShellMemoryState};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Lazily derived so a relocated settings dir is honoured.
pub fn sync_path() -> PathBuf {
    crate::settings::config_dir().join("sync.json")
}

pub const GIST_FILENAME: &str = "involvex-term-settings.json";

/// Public OAuth App client ID (Device Authorization Grant).
/// Override at runtime with `INVOLVEX_GITHUB_CLIENT_ID`.
const DEFAULT_GITHUB_CLIENT_ID: &str = "Ov23liwlPtuvxNwGp4Tt";

static SYNC_LOCK: Mutex<()> = Mutex::new(());

const PORTABLE_KINDS: &[&str] = &["pwsh", "powershell", "cmd", "wsl"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncState {
    #[serde(
        default,
        rename = "accessToken",
        skip_serializing_if = "Option::is_none"
    )]
    pub access_token: Option<String>,
    #[serde(default, rename = "gistId", skip_serializing_if = "Option::is_none")]
    pub gist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// Local portable watermark for conflict checks.
    #[serde(default, rename = "localUpdatedAt")]
    pub local_updated_at: u64,
    #[serde(
        default,
        rename = "lastSyncedAt",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_synced_at: Option<u64>,
    /// Optional per-machine override of the OAuth client id.
    #[serde(default, rename = "clientId", skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStatus {
    pub linked: bool,
    pub login: Option<String>,
    pub gist_id: Option<String>,
    pub gist_url: Option<String>,
    pub last_synced_at: Option<u64>,
    pub local_updated_at: u64,
    pub client_id_configured: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTokenState {
    SignedOut,
    Valid,
    Invalid,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncValidation {
    pub state: SyncTokenState,
    pub login: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DeviceCodePending {
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub interval: u64,
    pub expires_in: u64,
    pub device_code: String,
}

#[derive(Debug, Clone)]
pub enum PushOutcome {
    Done {
        status: SyncStatus,
    },
    NeedsConfirm {
        remote_updated_at: u64,
        status: SyncStatus,
    },
    Error {
        error: String,
        status: SyncStatus,
    },
}

#[derive(Debug, Clone)]
pub struct PullOutcome {
    pub settings: AppSettings,
    pub shell_memory: ShellMemoryState,
    pub status: SyncStatus,
}

/// HTTP status + operation context for GitHub API failures.
#[derive(Debug, Clone)]
pub struct GithubApiError {
    pub message: String,
    pub operation: String,
    pub status: Option<u16>,
}

impl std::fmt::Display for GithubApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GithubApiError {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableShellMemory {
    #[serde(default, rename = "recentDirs")]
    pub recent_dirs: Vec<String>,
    #[serde(default, rename = "recentCommands")]
    pub recent_commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableTheme {
    #[serde(default)]
    pub bg: String,
    #[serde(default)]
    pub fg: String,
    #[serde(default, rename = "fontFamily")]
    pub font_family: String,
    #[serde(default, rename = "fontSize")]
    pub font_size: f32,
    #[serde(default, rename = "fontFallback")]
    pub font_fallback: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableFooter {
    #[serde(default = "default_true", rename = "showGit")]
    pub show_git: bool,
    #[serde(default = "default_true", rename = "showSys")]
    pub show_sys: bool,
    #[serde(default = "default_true", rename = "showCpu")]
    pub show_cpu: bool,
    #[serde(default = "default_true", rename = "showMem")]
    pub show_mem: bool,
    #[serde(default = "default_true", rename = "showOpencode")]
    pub show_opencode: bool,
    #[serde(default = "default_true", rename = "showCwd")]
    pub show_cwd: bool,
    #[serde(default = "default_modules", rename = "modulesOrder")]
    pub modules_order: Vec<String>,
    #[serde(default = "default_refresh", rename = "refreshMs")]
    pub refresh_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableTerminal {
    #[serde(default, rename = "defaultProfileId")]
    pub default_profile_id: String,
    #[serde(default)]
    pub profiles: Vec<PortableProfile>,
    #[serde(default = "default_true", rename = "completionBell")]
    pub completion_bell: bool,
    #[serde(default, rename = "completionSpeech")]
    pub completion_speech: Option<bool>,
    #[serde(default = "default_scrollback")]
    pub scrollback: u32,
    #[serde(default = "default_true")]
    pub scrollbar: bool,
    #[serde(default)]
    pub webgl: Option<bool>,
    #[serde(default, rename = "cursorStyle")]
    pub cursor_style: Option<String>,
    #[serde(default, rename = "clipboardPersist")]
    pub clipboard_persist: Option<bool>,
    #[serde(default)]
    pub snippets: Vec<CommandSnippet>,
    #[serde(default, rename = "quickCommands")]
    pub quick_commands: Vec<QuickCommand>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableAgentTool {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub binary: String,
    #[serde(default)]
    pub command: String,
    #[serde(default, rename = "continueCommand")]
    pub continue_command: Option<String>,
    #[serde(default = "default_session_none", rename = "sessionProvider")]
    pub session_provider: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableAgent {
    #[serde(default = "default_agent_id", rename = "activeId")]
    pub active_id: String,
    #[serde(default)]
    pub tools: Vec<PortableAgentTool>,
    #[serde(default, rename = "envHooks")]
    pub env_hooks: Option<AgentEnvHooks>,
    #[serde(default, rename = "showPaneLabels")]
    pub show_pane_labels: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableWindow {
    #[serde(default)]
    pub acrylic: bool,
    #[serde(default = "default_true", rename = "checkUpdatesOnStartup")]
    pub check_updates_on_startup: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableTray {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true", rename = "minimizeToTray")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true", rename = "closeToTray")]
    pub close_to_tray: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableSyncFlag {
    #[serde(default, rename = "includeShellMemory")]
    pub include_shell_memory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableSettings {
    #[serde(default = "default_portable_version")]
    pub version: u32,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: u64,
    #[serde(default)]
    pub theme: PortableTheme,
    #[serde(default)]
    pub footer: PortableFooter,
    #[serde(default)]
    pub hotkeys: Hotkeys,
    #[serde(default)]
    pub tabs: TabsSettings,
    #[serde(default)]
    pub terminal: PortableTerminal,
    #[serde(default)]
    pub agent: PortableAgent,
    #[serde(default)]
    pub startup: PortableStartup,
    #[serde(default)]
    pub window: PortableWindow,
    #[serde(default)]
    pub tray: PortableTray,
    #[serde(default)]
    pub quake: QuakeSettings,
    #[serde(default)]
    pub sync: Option<PortableSyncFlag>,
    #[serde(
        default,
        rename = "shellMemory",
        skip_serializing_if = "Option::is_none"
    )]
    pub shell_memory: Option<PortableShellMemory>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PortableStartup {
    #[serde(default = "default_startup_mode")]
    pub mode: String,
}

impl Default for PortableTheme {
    fn default() -> Self {
        let t = ThemeSettings::default();
        Self {
            bg: t.bg,
            fg: t.fg,
            font_family: t.font_family,
            font_size: t.font_size,
            font_fallback: t.font_fallback,
        }
    }
}

impl Default for PortableFooter {
    fn default() -> Self {
        let f = FooterSettings::default();
        Self {
            show_git: f.show_git,
            show_sys: f.show_sys,
            show_cpu: f.show_cpu,
            show_mem: f.show_mem,
            show_opencode: f.show_opencode,
            show_cwd: f.show_cwd,
            modules_order: f.modules_order,
            refresh_ms: f.refresh_ms,
        }
    }
}

impl Default for PortableTerminal {
    fn default() -> Self {
        Self {
            default_profile_id: String::new(),
            profiles: Vec::new(),
            completion_bell: true,
            completion_speech: None,
            scrollback: default_scrollback(),
            scrollbar: true,
            webgl: None,
            cursor_style: None,
            clipboard_persist: None,
            snippets: Vec::new(),
            quick_commands: Vec::new(),
        }
    }
}

impl Default for PortableAgent {
    fn default() -> Self {
        Self {
            active_id: default_agent_id(),
            tools: Vec::new(),
            env_hooks: None,
            show_pane_labels: None,
        }
    }
}

impl Default for PortableWindow {
    fn default() -> Self {
        Self {
            acrylic: false,
            check_updates_on_startup: true,
        }
    }
}

impl Default for PortableTray {
    fn default() -> Self {
        Self {
            enabled: true,
            minimize_to_tray: true,
            close_to_tray: true,
        }
    }
}

impl Default for PortableSettings {
    fn default() -> Self {
        Self {
            version: 1,
            updated_at: 0,
            theme: PortableTheme::default(),
            footer: PortableFooter::default(),
            hotkeys: Hotkeys::new(),
            tabs: TabsSettings::default(),
            terminal: PortableTerminal::default(),
            agent: PortableAgent::default(),
            startup: PortableStartup::default(),
            window: PortableWindow::default(),
            tray: PortableTray::default(),
            quake: QuakeSettings::default(),
            sync: None,
            shell_memory: None,
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_modules() -> Vec<String> {
    vec!["git".into(), "opencode".into(), "sys".into(), "cwd".into()]
}
fn default_refresh() -> u64 {
    1500
}
fn default_scrollback() -> u32 {
    5000
}
fn default_session_none() -> String {
    "none".into()
}
fn default_agent_id() -> String {
    "opencode".into()
}
fn default_portable_version() -> u32 {
    1
}
fn default_startup_mode() -> String {
    "session".into()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

fn normalize_sync_state(s: SyncState) -> SyncState {
    SyncState {
        access_token: blank_to_none(s.access_token),
        gist_id: blank_to_none(s.gist_id),
        login: blank_to_none(s.login),
        local_updated_at: s.local_updated_at,
        last_synced_at: s.last_synced_at,
        client_id: blank_to_none(s.client_id),
    }
}

pub fn load_sync_state() -> SyncState {
    load_sync_state_from(&sync_path())
}

pub fn load_sync_state_from(path: &Path) -> SyncState {
    let Ok(text) = fs::read_to_string(path) else {
        return SyncState::default();
    };
    match serde_json::from_str::<SyncState>(&text) {
        Ok(parsed) => normalize_sync_state(parsed),
        Err(_) => SyncState::default(),
    }
}

pub fn save_sync_state(next: SyncState) -> SyncState {
    save_sync_state_to(&sync_path(), next)
}

pub fn save_sync_state_to(path: &Path, next: SyncState) -> SyncState {
    let parsed = normalize_sync_state(next);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| "{}".into());
    let tmp = path.with_extension("json.tmp");
    if write_sync_tmp(&tmp, &text).is_ok() {
        let renamed = fs::rename(&tmp, path).or_else(|_| {
            fs::copy(&tmp, path)?;
            fs::remove_file(&tmp)
        });
        if renamed.is_err() {
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::remove_file(&tmp);
    }
    restrict_sync_file(path);
    parsed
}

fn write_sync_tmp(tmp: &Path, text: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(tmp, text)
    }
}

fn restrict_sync_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// GitHub gist `raw_url` hosts that may receive the OAuth bearer token.
pub fn gist_raw_url_allowed(raw_url: &str) -> bool {
    let url = raw_url.trim();
    url.starts_with("https://gist.githubusercontent.com/")
        || url.starts_with("https://api.github.com/")
}

fn with_sync_state<T>(f: impl FnOnce(&mut SyncState) -> T) -> T {
    let _guard = SYNC_LOCK.lock();
    let mut state = load_sync_state();
    let out = f(&mut state);
    save_sync_state(state);
    out
}

/// The client id actually used for device flow, honouring the shipped default.
pub fn resolve_client_id(state: &SyncState) -> String {
    if let Ok(env) = std::env::var("INVOLVEX_GITHUB_CLIENT_ID") {
        let trimmed = env.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(id) = state.client_id.as_deref() {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    DEFAULT_GITHUB_CLIENT_ID.to_string()
}

/// Whether a client id was explicitly supplied, not the shipped default.
pub fn has_explicit_client_id(state: &SyncState) -> bool {
    has_explicit_client_id_from(
        state,
        std::env::var("INVOLVEX_GITHUB_CLIENT_ID").ok().as_deref(),
    )
}

pub fn has_explicit_client_id_from(state: &SyncState, env_value: Option<&str>) -> bool {
    let env_set = env_value.map(|s| !s.trim().is_empty()).unwrap_or(false);
    let stored = state
        .client_id
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    env_set || stored
}

pub fn get_sync_status() -> SyncStatus {
    status_from_state(&load_sync_state())
}

fn status_from_state(s: &SyncState) -> SyncStatus {
    let linked = s.access_token.is_some();
    SyncStatus {
        linked,
        login: s.login.clone(),
        gist_id: s.gist_id.clone(),
        gist_url: s
            .gist_id
            .as_ref()
            .map(|id| format!("https://gist.github.com/{id}")),
        last_synced_at: s.last_synced_at,
        local_updated_at: s.local_updated_at,
        client_id_configured: has_explicit_client_id(s),
    }
}

/// Map a raw GitHub API failure to an actionable message.
pub fn github_error_message(status: Option<u16>, api_message: &str, operation: &str) -> String {
    if status == Some(401) {
        return format!(
            "GitHub rejected the stored token during {operation} ({api_message}). \
             The token is invalid or was revoked — Unlink and Sign in again. \
             This happens if GitHub access was removed or the password changed."
        );
    }
    if status == Some(404) && operation.contains("gist") {
        return format!(
            "Sync gist not found during {operation} ({api_message}). \
             It may have been deleted — Push again to recreate it."
        );
    }
    match status {
        Some(code) => format!("{operation} failed: {api_message} (HTTP {code})"),
        None => format!("{operation} failed: {api_message}"),
    }
}

/// Format an epoch-ms timestamp as UTC `YYYY-MM-DD HH:mm`, or `never`.
pub fn format_sync_time(ms: Option<u64>) -> String {
    let Some(ms) = ms.filter(|v| *v > 0) else {
        return "never".into();
    };
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u32;
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}")
}

/// Howard Hinnant's civil-from-days, Unix epoch.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

fn portable_kind(kind: &str) -> bool {
    PORTABLE_KINDS.contains(&kind)
}

fn portable_session_provider(raw: &str) -> String {
    if raw == "opencode" {
        "opencode".into()
    } else {
        "none".into()
    }
}

/// Build the Electron-shaped portable payload. Custom profiles, window size,
/// start directory, and clipboard history stay local.
pub fn extract_portable(
    settings: &AppSettings,
    shell_memory: &ShellMemoryState,
    updated_at: u64,
) -> PortableSettings {
    let include_shell_memory = settings.sync.include_shell_memory;
    PortableSettings {
        version: 1,
        updated_at,
        sync: Some(PortableSyncFlag {
            include_shell_memory,
        }),
        shell_memory: if include_shell_memory {
            Some(export_shell_memory_portable(shell_memory))
        } else {
            None
        },
        theme: PortableTheme {
            bg: settings.theme.bg.clone(),
            fg: settings.theme.fg.clone(),
            font_family: settings.theme.font_family.clone(),
            font_size: settings.theme.font_size,
            font_fallback: settings.theme.font_fallback.clone(),
        },
        footer: PortableFooter {
            show_git: settings.footer.show_git,
            show_sys: settings.footer.show_sys,
            show_cpu: settings.footer.show_cpu,
            show_mem: settings.footer.show_mem,
            show_opencode: settings.footer.show_opencode,
            show_cwd: settings.footer.show_cwd,
            modules_order: settings.footer.modules_order.clone(),
            refresh_ms: settings.footer.refresh_ms,
        },
        hotkeys: settings.hotkeys.clone(),
        tabs: settings.tabs.clone(),
        terminal: PortableTerminal {
            default_profile_id: settings.terminal.default_profile_id.clone(),
            profiles: settings
                .terminal
                .profiles
                .iter()
                .filter(|p| portable_kind(&p.kind))
                .map(|p| PortableProfile {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                })
                .collect(),
            completion_bell: settings.terminal.completion_bell,
            completion_speech: Some(settings.terminal.completion_speech),
            scrollback: settings.terminal.scrollback,
            scrollbar: settings.terminal.scrollbar,
            webgl: Some(settings.terminal.webgl),
            cursor_style: Some(settings.terminal.cursor_style.clone()),
            clipboard_persist: Some(settings.terminal.clipboard_persist),
            snippets: settings.terminal.snippets.clone(),
            quick_commands: settings.terminal.quick_commands.clone(),
        },
        agent: PortableAgent {
            active_id: settings.agent.active_id.clone(),
            tools: settings
                .agent
                .tools
                .iter()
                .map(|t| PortableAgentTool {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    label: t.label.clone(),
                    binary: t.binary.clone(),
                    command: t.command.clone(),
                    continue_command: t.continue_command.clone(),
                    session_provider: portable_session_provider(&t.session_provider),
                })
                .collect(),
            env_hooks: Some(settings.agent.env_hooks.clone()),
            show_pane_labels: Some(settings.agent.show_pane_labels),
        },
        startup: PortableStartup {
            mode: settings.startup.mode.clone(),
        },
        window: PortableWindow {
            acrylic: settings.window.acrylic,
            check_updates_on_startup: settings.window.check_updates_on_startup,
        },
        tray: PortableTray {
            enabled: settings.tray.enabled,
            minimize_to_tray: settings.tray.minimize_to_tray,
            close_to_tray: settings.tray.close_to_tray,
        },
        quake: settings.quake.clone(),
    }
}

pub fn export_shell_memory_portable(state: &ShellMemoryState) -> PortableShellMemory {
    PortableShellMemory {
        recent_dirs: state
            .recent_dirs
            .iter()
            .filter(|p| !p.trim().is_empty())
            .take(RECENT_DIRS_CAP)
            .cloned()
            .collect(),
        recent_commands: state
            .recent_commands
            .iter()
            .filter(|c| !c.trim().is_empty())
            .take(RECENT_COMMANDS_CAP)
            .cloned()
            .collect(),
    }
}

/// Apply dirs/commands from a gist pull. Never touches the local clipboard ring.
pub fn import_shell_memory_portable(
    local: &ShellMemoryState,
    data: &PortableShellMemory,
) -> ShellMemoryState {
    ShellMemoryState {
        version: 1,
        recent_dirs: data
            .recent_dirs
            .iter()
            .filter(|p| !p.trim().is_empty())
            .take(RECENT_DIRS_CAP)
            .cloned()
            .collect(),
        recent_commands: data
            .recent_commands
            .iter()
            .filter(|c| !c.trim().is_empty())
            .take(RECENT_COMMANDS_CAP)
            .cloned()
            .collect(),
        clipboard_ring: local.clipboard_ring.clone(),
    }
}

/// Merge a remote portable payload onto local settings, keeping non-portable fields.
pub fn merge_portable(local: &AppSettings, portable: &PortableSettings) -> AppSettings {
    let custom_local: Vec<ShellProfile> = local
        .terminal
        .profiles
        .iter()
        .filter(|p| p.kind == "custom")
        .cloned()
        .collect();
    let from_remote: Vec<ShellProfile> = portable
        .terminal
        .profiles
        .iter()
        .map(|p| ShellProfile {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: p.kind.clone(),
            command: None,
            args: None,
            env: None,
        })
        .collect();
    let remote_ids: std::collections::HashSet<&str> =
        from_remote.iter().map(|p| p.id.as_str()).collect();
    let kept_builtin: Vec<ShellProfile> = local
        .terminal
        .profiles
        .iter()
        .filter(|p| p.kind != "custom" && !remote_ids.contains(p.id.as_str()))
        .cloned()
        .collect();
    let mut profiles = from_remote;
    profiles.extend(kept_builtin);
    profiles.extend(custom_local);

    let mut default_profile_id = portable.terminal.default_profile_id.clone();
    if !profiles.iter().any(|p| p.id == default_profile_id) {
        default_profile_id = local.terminal.default_profile_id.clone();
    }

    let mut startup_profile_id = local.startup.profile_id.clone();
    if !startup_profile_id.is_empty() && !profiles.iter().any(|p| p.id == startup_profile_id) {
        startup_profile_id.clear();
    }

    let mut merged = local.clone();
    merged.sync.include_shell_memory = portable
        .sync
        .as_ref()
        .map(|s| s.include_shell_memory)
        .unwrap_or(local.sync.include_shell_memory);
    merged.theme.bg = portable.theme.bg.clone();
    merged.theme.fg = portable.theme.fg.clone();
    merged.theme.font_family = portable.theme.font_family.clone();
    merged.theme.font_size = portable.theme.font_size;
    merged.theme.font_fallback = portable.theme.font_fallback.clone();
    merged.footer = FooterSettings {
        show_git: portable.footer.show_git,
        show_sys: portable.footer.show_sys,
        show_cpu: portable.footer.show_cpu,
        show_mem: portable.footer.show_mem,
        show_opencode: portable.footer.show_opencode,
        show_cwd: portable.footer.show_cwd,
        modules_order: portable.footer.modules_order.clone(),
        refresh_ms: portable.footer.refresh_ms,
    };
    merged.hotkeys = portable.hotkeys.clone();
    merged.tabs = portable.tabs.clone();
    merged.terminal.default_profile_id = default_profile_id;
    merged.terminal.profiles = profiles;
    merged.terminal.completion_bell = portable.terminal.completion_bell;
    merged.terminal.completion_speech = portable
        .terminal
        .completion_speech
        .unwrap_or(local.terminal.completion_speech);
    merged.terminal.scrollback = portable.terminal.scrollback;
    merged.terminal.scrollbar = portable.terminal.scrollbar;
    merged.terminal.webgl = portable.terminal.webgl.unwrap_or(local.terminal.webgl);
    merged.terminal.cursor_style = portable
        .terminal
        .cursor_style
        .clone()
        .unwrap_or_else(|| local.terminal.cursor_style.clone());
    merged.terminal.clipboard_persist = portable
        .terminal
        .clipboard_persist
        .unwrap_or(local.terminal.clipboard_persist);
    merged.terminal.snippets = portable.terminal.snippets.clone();
    merged.terminal.quick_commands = portable.terminal.quick_commands.clone();
    merged.agent = AgentSettings {
        active_id: portable.agent.active_id.clone(),
        tools: portable
            .agent
            .tools
            .iter()
            .map(|t| AgentTool {
                id: t.id.clone(),
                name: t.name.clone(),
                label: t.label.clone(),
                binary: t.binary.clone(),
                command: t.command.clone(),
                continue_command: t.continue_command.clone(),
                session_provider: t.session_provider.clone(),
            })
            .collect(),
        env_hooks: portable
            .agent
            .env_hooks
            .clone()
            .unwrap_or_else(|| local.agent.env_hooks.clone()),
        show_pane_labels: portable
            .agent
            .show_pane_labels
            .unwrap_or(local.agent.show_pane_labels),
    };
    merged.startup.mode = portable.startup.mode.clone();
    merged.startup.profile_id = startup_profile_id;
    merged.window.acrylic = portable.window.acrylic;
    merged.window.check_updates_on_startup = portable.window.check_updates_on_startup;
    merged.tray.enabled = portable.tray.enabled;
    merged.tray.minimize_to_tray = portable.tray.minimize_to_tray;
    merged.tray.close_to_tray = portable.tray.close_to_tray;
    merged.quake = portable.quake.clone();
    merged
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(45)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn api_message(body: &Value, status: u16, reason: &str) -> String {
    body.get("message")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            body.get("error_description")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .or_else(|| {
            body.get("error")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("{status} {reason}"))
}

fn parse_body(text: &str) -> Value {
    if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string()))
    }
}

fn github_json(
    token: Option<&str>,
    method: &str,
    url: &str,
    body: Option<&Value>,
    operation: &str,
) -> Result<Value, GithubApiError> {
    let agent = agent();
    let auth = token.map(|t| format!("Bearer {t}"));
    let result = match method {
        "GET" => {
            let mut req = agent
                .get(url)
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("User-Agent", "involvex-term");
            if let Some(auth) = auth.as_deref() {
                req = req.header("Authorization", auth);
            }
            req.call()
        }
        "POST" | "PATCH" => {
            let mut req = if method == "POST" {
                agent.post(url)
            } else {
                agent.patch(url)
            }
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "involvex-term")
            .header("Content-Type", "application/json");
            if let Some(auth) = auth.as_deref() {
                req = req.header("Authorization", auth);
            }
            let payload = body.map(|v| v.to_string()).unwrap_or_else(|| "{}".into());
            req.send(payload)
        }
        other => {
            return Err(GithubApiError {
                message: format!("{operation} failed: unsupported method {other}"),
                operation: operation.into(),
                status: None,
            });
        }
    };
    let mut response = result.map_err(|e| GithubApiError {
        message: github_error_message(None, &e.to_string(), operation),
        operation: operation.into(),
        status: None,
    })?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let parsed = parse_body(&text);
    if !(200..300).contains(&status) {
        let api = api_message(&parsed, status, "");
        return Err(GithubApiError {
            message: github_error_message(Some(status), api.trim(), operation),
            operation: operation.into(),
            status: Some(status),
        });
    }
    Ok(parsed)
}

fn login_json(url: &str, body: &Value, operation: &str) -> Result<Value, String> {
    let agent = agent();
    let result = agent
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", "involvex-term")
        .send(body.to_string());
    let mut response = result.map_err(|e| format!("{operation} failed: {e}"))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let parsed = parse_body(&text);
    if !(200..300).contains(&status) {
        return Err(api_message(&parsed, status, "request failed"));
    }
    Ok(parsed)
}

/// Liveness check for a token: GET /user without touching gist state.
pub fn validate_token(token: &str) -> SyncValidation {
    match github_json(
        Some(token),
        "GET",
        "https://api.github.com/user",
        None,
        "validate token",
    ) {
        Ok(user) => SyncValidation {
            state: SyncTokenState::Valid,
            login: user
                .get("login")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            message: None,
        },
        Err(e) if e.status == Some(401) => SyncValidation {
            state: SyncTokenState::Invalid,
            login: None,
            message: Some(e.message),
        },
        Err(e) => SyncValidation {
            state: SyncTokenState::Unknown,
            login: None,
            message: Some(e.message),
        },
    }
}

pub fn validate_sync_token() -> SyncValidation {
    let state = load_sync_state();
    match state.access_token {
        Some(token) => validate_token(&token),
        None => SyncValidation {
            state: SyncTokenState::SignedOut,
            login: None,
            message: None,
        },
    }
}

/// Mark local portable settings as newer (call after user edits settings).
pub fn bump_local_updated_at() -> SyncState {
    bump_local_updated_at_at(now_ms())
}

pub fn bump_local_updated_at_at(at: u64) -> SyncState {
    with_sync_state(|s| {
        s.local_updated_at = s.local_updated_at.max(at);
        s.clone()
    })
}

pub fn request_device_code(client_id: &str) -> Result<DeviceCodePending, String> {
    let data = login_json(
        "https://github.com/login/device/code",
        &json!({ "client_id": client_id, "scope": "gist read:user" }),
        "device code",
    )?;
    let device_code = data
        .get("device_code")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let user_code = data
        .get("user_code")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let verification_uri = data
        .get("verification_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if device_code.is_empty() || user_code.is_empty() || verification_uri.is_empty() {
        return Err(data
            .get("error_description")
            .and_then(|v| v.as_str())
            .or_else(|| data.get("error").and_then(|v| v.as_str()))
            .unwrap_or("Device code request failed")
            .to_string());
    }
    let interval = data
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .max(5);
    let expires_in = data
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(900);
    Ok(DeviceCodePending {
        device_code,
        user_code,
        verification_uri,
        verification_uri_complete: data
            .get("verification_uri_complete")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        interval,
        expires_in,
    })
}

pub fn start_device_login() -> Result<DeviceCodePending, String> {
    let state = load_sync_state();
    let client_id = resolve_client_id(&state);
    if client_id.trim().is_empty() {
        return Err(
            "GitHub OAuth client id not configured. Set INVOLVEX_GITHUB_CLIENT_ID or register a Device Flow OAuth App and set clientId in ~/.involvex-term/sync.json."
                .into(),
        );
    }
    request_device_code(&client_id)
}

pub fn poll_access_token(
    client_id: &str,
    device: &DeviceCodePending,
    cancel: &AtomicBool,
) -> Result<(String, Option<String>), String> {
    let deadline = now_ms().saturating_add(device.expires_in.saturating_mul(1000));
    let mut interval_ms = device.interval.saturating_mul(1000);
    while now_ms() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err("Login canceled".into());
        }
        std::thread::sleep(Duration::from_millis(interval_ms));
        if cancel.load(Ordering::Relaxed) {
            return Err("Login canceled".into());
        }
        let data = login_json(
            "https://github.com/login/oauth/access_token",
            &json!({
                "client_id": client_id,
                "device_code": device.device_code,
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
            }),
            "poll token",
        )?;
        if let Some(token) = data.get("access_token").and_then(|v| v.as_str()) {
            let login = github_json(
                Some(token),
                "GET",
                "https://api.github.com/user",
                None,
                "fetch GitHub user",
            )
            .ok()
            .and_then(|user| {
                user.get("login")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            });
            return Ok((token.to_string(), login));
        }
        match data.get("error").and_then(|v| v.as_str()) {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval_ms = interval_ms.saturating_add(5000);
                continue;
            }
            Some("expired_token") => {
                return Err("Device code expired — start login again".into());
            }
            Some("access_denied") => {
                return Err("GitHub authorization was denied".into());
            }
            Some(err) => {
                return Err(data
                    .get("error_description")
                    .and_then(|v| v.as_str())
                    .unwrap_or(err)
                    .to_string());
            }
            None => return Err("Login failed".into()),
        }
    }
    Err("Device code expired — start login again".into())
}

/// Store the token, discover an existing settings gist, and return status.
pub fn finish_device_login(
    access_token: &str,
    login: Option<String>,
) -> Result<SyncStatus, String> {
    let mut gist_id = load_sync_state().gist_id;
    if gist_id.is_none() {
        gist_id = find_existing_gist_id(access_token)?;
    }
    with_sync_state(|s| {
        s.access_token = Some(access_token.to_string());
        s.login = login;
        s.gist_id = gist_id;
    });
    Ok(get_sync_status())
}

pub fn unlink_sync() -> SyncStatus {
    with_sync_state(|s| {
        s.access_token = None;
        s.gist_id = None;
        s.login = None;
        s.last_synced_at = None;
    });
    get_sync_status()
}

/// Persist a public OAuth App client id for Device Flow (no secret). Blank clears.
pub fn set_sync_client_id(client_id: &str) -> SyncStatus {
    let trimmed = client_id.trim();
    with_sync_state(|s| {
        s.client_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    });
    get_sync_status()
}

#[derive(Debug, Deserialize)]
struct GistFile {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    truncated: Option<bool>,
    #[serde(default)]
    raw_url: Option<String>,
}

fn read_gist_portable(
    token: &str,
    gist_id: &str,
) -> Result<Option<PortableSettings>, GithubApiError> {
    let gist = github_json(
        Some(token),
        "GET",
        &format!("https://api.github.com/gists/{gist_id}"),
        None,
        "read gist",
    )?;
    let Some(file_val) = gist.get("files").and_then(|f| f.get(GIST_FILENAME)) else {
        return Ok(None);
    };
    let file: GistFile = serde_json::from_value(file_val.clone()).unwrap_or(GistFile {
        content: None,
        truncated: None,
        raw_url: None,
    });
    let mut content = file.content.unwrap_or_default();
    if file.truncated.unwrap_or(false)
        && let Some(raw_url) = file.raw_url.as_deref()
    {
        content = download_raw(token, raw_url)?;
    }
    if content.trim().is_empty() {
        return Ok(None);
    }
    let portable =
        serde_json::from_str::<PortableSettings>(&content).map_err(|e| GithubApiError {
            message: format!("read gist failed: {e}"),
            operation: "read gist".into(),
            status: None,
        })?;
    Ok(Some(portable))
}

fn download_raw(token: &str, raw_url: &str) -> Result<String, GithubApiError> {
    if !gist_raw_url_allowed(raw_url) {
        return Err(GithubApiError {
            message: "download gist content failed: raw URL host is not GitHub".into(),
            operation: "download gist content".into(),
            status: None,
        });
    }
    let agent = agent();
    let result = agent
        .get(raw_url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("User-Agent", "involvex-term")
        .header("Accept", "application/vnd.github.raw")
        .call();
    let mut response = result.map_err(|e| GithubApiError {
        message: github_error_message(None, &e.to_string(), "download gist content"),
        operation: "download gist content".into(),
        status: None,
    })?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(GithubApiError {
            message: github_error_message(
                Some(status),
                &status.to_string(),
                "download gist content",
            ),
            operation: "download gist content".into(),
            status: Some(status),
        });
    }
    Ok(text)
}

fn find_existing_gist_id(token: &str) -> Result<Option<String>, String> {
    let list = github_json(
        Some(token),
        "GET",
        "https://api.github.com/gists?per_page=100",
        None,
        "list gists",
    )
    .map_err(|e| e.message)?;
    let Some(items) = list.as_array() else {
        return Ok(None);
    };
    for g in items {
        if g.get("files").and_then(|f| f.get(GIST_FILENAME)).is_some()
            && let Some(id) = g.get("id").and_then(|v| v.as_str())
        {
            return Ok(Some(id.to_string()));
        }
    }
    Ok(None)
}

fn gist_body(portable: &PortableSettings) -> Value {
    let content = serde_json::to_string_pretty(portable).unwrap_or_else(|_| "{}".into());
    json!({
        "description": "involvex-term portable settings",
        "public": false,
        "files": {
            GIST_FILENAME: { "content": content }
        }
    })
}

fn ensure_gist(
    token: &str,
    portable: &PortableSettings,
    existing_id: Option<&str>,
) -> Result<String, String> {
    let body = gist_body(portable);
    if let Some(id) = existing_id {
        github_json(
            Some(token),
            "PATCH",
            &format!("https://api.github.com/gists/{id}"),
            Some(&body),
            "update gist",
        )
        .map_err(|e| e.message)?;
        return Ok(id.to_string());
    }
    if let Some(found) = find_existing_gist_id(token)? {
        github_json(
            Some(token),
            "PATCH",
            &format!("https://api.github.com/gists/{found}"),
            Some(&body),
            "update gist",
        )
        .map_err(|e| e.message)?;
        return Ok(found);
    }
    let created = github_json(
        Some(token),
        "POST",
        "https://api.github.com/gists",
        Some(&body),
        "create gist",
    )
    .map_err(|e| e.message)?;
    created
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "create gist failed: missing id".into())
}

pub fn push_portable(
    settings: &AppSettings,
    shell_memory: &ShellMemoryState,
    force: bool,
) -> PushOutcome {
    let state = load_sync_state();
    let Some(token) = state.access_token.clone() else {
        return PushOutcome::Error {
            error: "Not signed in to GitHub".into(),
            status: get_sync_status(),
        };
    };
    let updated_at = now_ms();
    let portable = extract_portable(settings, shell_memory, updated_at);
    let mut gist_id = state.gist_id.clone();
    if let Some(id) = gist_id.as_deref() {
        match read_gist_portable(&token, id) {
            Ok(Some(remote)) if remote.updated_at > state.local_updated_at && !force => {
                return PushOutcome::NeedsConfirm {
                    remote_updated_at: remote.updated_at,
                    status: get_sync_status(),
                };
            }
            Ok(_) => {}
            Err(e) => {
                return PushOutcome::Error {
                    error: e.message,
                    status: get_sync_status(),
                };
            }
        }
    }
    match ensure_gist(&token, &portable, gist_id.as_deref()) {
        Ok(id) => {
            gist_id = Some(id);
            with_sync_state(|s| {
                s.gist_id = gist_id;
                s.local_updated_at = updated_at;
                s.last_synced_at = Some(updated_at);
            });
            PushOutcome::Done {
                status: get_sync_status(),
            }
        }
        Err(error) => PushOutcome::Error {
            error,
            status: get_sync_status(),
        },
    }
}

pub fn pull_portable(
    local: &AppSettings,
    shell_memory: &ShellMemoryState,
) -> Result<PullOutcome, String> {
    let state = load_sync_state();
    let Some(token) = state.access_token.clone() else {
        return Err("Not signed in to GitHub".into());
    };
    let mut gist_id = state.gist_id.clone();
    if gist_id.is_none() {
        gist_id = find_existing_gist_id(&token)?;
        let Some(id) = gist_id.clone() else {
            return Err("No sync gist found — push settings first".into());
        };
        with_sync_state(|s| {
            s.gist_id = Some(id);
        });
    }
    let id = gist_id.expect("gist id set");
    let remote = read_gist_portable(&token, &id).map_err(|e| e.message)?;
    let Some(remote) = remote else {
        return Err("Sync gist is empty — push settings first".into());
    };
    let merged = merge_portable(local, &remote);
    let mut memory = shell_memory.clone();
    if merged.sync.include_shell_memory
        && let Some(portable_mem) = remote.shell_memory.as_ref()
    {
        memory = import_shell_memory_portable(shell_memory, portable_mem);
    }
    let now = now_ms();
    with_sync_state(|s| {
        s.gist_id = Some(id);
        s.local_updated_at = remote.updated_at;
        s.last_synced_at = Some(now);
    });
    Ok(PullOutcome {
        settings: merged,
        shell_memory: memory,
        status: get_sync_status(),
    })
}

/// Startup helper: pull if linked. `Ok(None)` means skipped (signed out).
pub fn pull_on_startup(
    local: &AppSettings,
    shell_memory: &ShellMemoryState,
) -> Result<Option<PullOutcome>, String> {
    if !get_sync_status().linked {
        return Ok(None);
    }
    pull_portable(local, shell_memory).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;
    use tempfile::tempdir;

    fn sync_state(over: SyncState) -> SyncState {
        over
    }

    #[test]
    fn github_error_401_asks_to_sign_in_again() {
        let msg = github_error_message(Some(401), "Bad credentials", "update gist");
        assert!(msg.contains("Bad credentials"));
        assert!(msg.contains("update gist"));
        assert!(msg.contains("Unlink and Sign in again"));
    }

    #[test]
    fn github_error_404_gist_asks_to_push_again() {
        let msg = github_error_message(Some(404), "Not Found", "read gist");
        assert!(msg.contains("deleted"));
        assert!(msg.contains("Push again"));
    }

    #[test]
    fn github_error_keeps_status_context() {
        let msg = github_error_message(Some(422), "Validation Failed", "create gist");
        assert!(msg.contains("HTTP 422"));
        assert!(msg.contains("create gist"));
    }

    #[test]
    fn github_api_error_carries_status_and_operation() {
        let err = GithubApiError {
            message: "nope".into(),
            operation: "update gist".into(),
            status: Some(401),
        };
        assert_eq!(err.status, Some(401));
        assert_eq!(err.operation, "update gist");
    }

    #[test]
    fn has_explicit_client_id_fresh_install_is_false() {
        assert!(!has_explicit_client_id_from(
            &sync_state(SyncState::default()),
            None
        ));
    }

    #[test]
    fn has_explicit_client_id_stored_is_true() {
        assert!(has_explicit_client_id_from(
            &SyncState {
                client_id: Some("Iv23abcdef".into()),
                ..SyncState::default()
            },
            None
        ));
    }

    #[test]
    fn has_explicit_client_id_env_is_true() {
        assert!(has_explicit_client_id_from(
            &SyncState::default(),
            Some("Iv23fromenv")
        ));
    }

    #[test]
    fn has_explicit_client_id_ignores_whitespace() {
        assert!(!has_explicit_client_id_from(
            &SyncState {
                client_id: Some("   ".into()),
                ..SyncState::default()
            },
            None
        ));
        assert!(!has_explicit_client_id_from(
            &SyncState::default(),
            Some("  ")
        ));
    }

    #[test]
    fn extract_omits_shell_memory_when_opt_in_off() {
        let mut memory = ShellMemoryState {
            version: 1,
            recent_dirs: vec!["D:/repos".into()],
            recent_commands: vec!["bun test".into()],
            clipboard_ring: vec!["secret".into()],
        };
        let settings = AppSettings::default();
        assert!(!settings.sync.include_shell_memory);
        let portable = extract_portable(&settings, &memory, 1);
        assert_eq!(
            portable.sync.as_ref().map(|s| s.include_shell_memory),
            Some(false)
        );
        assert!(portable.shell_memory.is_none());
        let json = serde_json::to_value(&portable).unwrap();
        assert!(json.get("shellMemory").is_none());
        assert!(json.get("clipboardRing").is_none());
        memory.clipboard_ring.clear();
    }

    #[test]
    fn extract_includes_dirs_and_commands_when_opt_in_on() {
        let memory = ShellMemoryState {
            version: 1,
            recent_dirs: vec!["D:/repos".into()],
            recent_commands: vec!["bun test".into()],
            clipboard_ring: vec!["secret".into()],
        };
        let mut settings = AppSettings::default();
        settings.sync.include_shell_memory = true;
        let portable = extract_portable(&settings, &memory, 1);
        assert_eq!(
            portable.sync.as_ref().map(|s| s.include_shell_memory),
            Some(true)
        );
        let mem = portable.shell_memory.expect("shell memory");
        assert!(mem.recent_dirs.iter().any(|d| d == "D:/repos"));
        assert!(mem.recent_commands.iter().any(|c| c == "bun test"));
        let json = serde_json::to_value(&mem).unwrap();
        assert!(json.get("clipboardRing").is_none());
    }

    #[test]
    fn extract_drops_custom_profiles_and_non_portable_extras() {
        let mut settings = AppSettings::default();
        settings.terminal.profiles.push(ShellProfile {
            id: "mine".into(),
            name: "Mine".into(),
            kind: "custom".into(),
            command: Some("nu".into()),
            args: None,
            env: None,
        });
        settings.terminal.start_dir = "D:\\secret".into();
        settings.theme.ligatures = true;
        settings.window.width = 999.0;
        let portable = extract_portable(&settings, &ShellMemoryState::default(), 7);
        assert!(
            portable
                .terminal
                .profiles
                .iter()
                .all(|p| p.kind != "custom")
        );
        let json = serde_json::to_value(&portable).unwrap();
        assert!(json["terminal"].get("startDir").is_none());
        assert!(json["terminal"].get("copyOnSelect").is_none());
        assert!(json["terminal"].get("osc52").is_none());
        assert!(json["theme"].get("ligatures").is_none());
        assert!(json["window"].get("width").is_none());
        assert_eq!(portable.updated_at, 7);
        assert_eq!(portable.version, 1);
    }

    #[test]
    fn merge_keeps_local_custom_profiles_and_machine_fields() {
        let mut local = AppSettings::default();
        local.terminal.start_dir = "D:\\repos".into();
        local.window.width = 1400.0;
        local.ssh.default_user = "alice".into();
        local.theme.ligatures = true;
        local.terminal.profiles.push(ShellProfile {
            id: "mine".into(),
            name: "Mine".into(),
            kind: "custom".into(),
            command: Some("nu".into()),
            args: None,
            env: None,
        });
        local.terminal.default_profile_id = "pwsh".into();
        local.startup.profile_id = "missing".into();
        let mut portable = extract_portable(&local, &ShellMemoryState::default(), 123);
        portable.sync = Some(PortableSyncFlag {
            include_shell_memory: true,
        });
        portable.terminal.default_profile_id = "gone".into();
        portable.terminal.profiles = vec![PortableProfile {
            id: "cmd".into(),
            name: "Command Prompt".into(),
            kind: "cmd".into(),
        }];
        let merged = merge_portable(&local, &portable);
        assert!(merged.sync.include_shell_memory);
        assert_eq!(merged.terminal.start_dir, "D:\\repos");
        assert_eq!(merged.window.width, 1400.0);
        assert_eq!(merged.ssh.default_user, "alice");
        assert!(merged.theme.ligatures);
        assert!(
            merged
                .terminal
                .profiles
                .iter()
                .any(|p| p.id == "mine" && p.kind == "custom")
        );
        assert_eq!(merged.terminal.default_profile_id, "pwsh");
        assert!(merged.startup.profile_id.is_empty());
    }

    #[test]
    fn shell_memory_import_ignores_clipboard_and_applies_caps() {
        let local = ShellMemoryState {
            version: 1,
            recent_dirs: vec![],
            recent_commands: vec![],
            clipboard_ring: vec!["local-only".into()],
        };
        let dirs: Vec<String> = (0..20).map(|i| format!("/tmp/d{i}")).collect();
        let cmds: Vec<String> = (0..60).map(|i| format!("cmd {i}")).collect();
        let imported = import_shell_memory_portable(
            &local,
            &PortableShellMemory {
                recent_dirs: dirs,
                recent_commands: cmds,
            },
        );
        assert_eq!(imported.recent_dirs.len(), RECENT_DIRS_CAP);
        assert_eq!(imported.recent_commands.len(), RECENT_COMMANDS_CAP);
        assert_eq!(imported.clipboard_ring, vec!["local-only".to_string()]);
    }

    #[test]
    fn sync_state_round_trip_normalizes_whitespace() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sync.json");
        fs::write(
            &path,
            r#"{"accessToken":"  tok  ","gistId":" abc ","login":"  ","localUpdatedAt":9,"clientId":"  "}"#,
        )
        .unwrap();
        let loaded = load_sync_state_from(&path);
        assert_eq!(loaded.access_token.as_deref(), Some("tok"));
        assert_eq!(loaded.gist_id.as_deref(), Some("abc"));
        assert!(loaded.login.is_none());
        assert!(loaded.client_id.is_none());
        assert_eq!(loaded.local_updated_at, 9);
        save_sync_state_to(&path, loaded.clone());
        let again = load_sync_state_from(&path);
        assert_eq!(again, loaded);
        let missing = load_sync_state_from(&dir.path().join("nope.json"));
        assert_eq!(missing, SyncState::default());
    }

    #[test]
    fn gist_raw_url_rejects_non_github_hosts() {
        assert!(gist_raw_url_allowed(
            "https://gist.githubusercontent.com/involvex/abc/raw/file.json"
        ));
        assert!(gist_raw_url_allowed("https://api.github.com/gists/abc/raw"));
        assert!(!gist_raw_url_allowed("https://evil.example/raw"));
        assert!(!gist_raw_url_allowed(
            "http://gist.githubusercontent.com/involvex/abc/raw/file.json"
        ));
    }

    #[test]
    fn format_sync_time_utc() {
        assert_eq!(format_sync_time(None), "never");
        assert_eq!(format_sync_time(Some(0)), "never");
        assert_eq!(
            format_sync_time(Some(1_704_067_200_000)),
            "2024-01-01 00:00"
        );
    }
}
