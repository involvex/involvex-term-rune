//! Lenient settings.json load/save with unknown-key preservation.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SNIPPET_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeSettings {
    #[serde(default = "default_bg")]
    pub bg: String,
    #[serde(default = "default_fg")]
    pub fg: String,
    #[serde(default = "default_font", rename = "fontFamily")]
    pub font_family: String,
    #[serde(default = "default_font_size", rename = "fontSize")]
    pub font_size: f32,
    #[serde(default = "default_font_fallback", rename = "fontFallback")]
    pub font_fallback: String,
    #[serde(default)]
    pub ligatures: bool,
}

fn default_bg() -> String {
    "#000000".into()
}
fn default_fg() -> String {
    "#06D700".into()
}
fn default_font() -> String {
    "'Cascadia Code', 'CaskaydiaCove Nerd Font', Consolas, monospace".into()
}
fn default_font_size() -> f32 {
    14.0
}
fn default_font_fallback() -> String {
    "'JetBrainsMono Nerd Font', 'FiraCode Nerd Font', monospace".into()
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            bg: default_bg(),
            fg: default_fg(),
            font_family: default_font(),
            font_size: default_font_size(),
            font_fallback: default_font_fallback(),
            ligatures: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FooterSettings {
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

fn default_true() -> bool {
    true
}
fn default_modules() -> Vec<String> {
    vec!["git".into(), "opencode".into(), "sys".into(), "cwd".into()]
}
fn default_refresh() -> u64 {
    1500
}

impl Default for FooterSettings {
    fn default() -> Self {
        Self {
            show_git: true,
            show_sys: true,
            show_cpu: true,
            show_mem: true,
            show_opencode: true,
            show_cwd: true,
            modules_order: default_modules(),
            refresh_ms: default_refresh(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentEnvHooks {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true", rename = "includeGit")]
    pub include_git: bool,
}

impl Default for AgentEnvHooks {
    fn default() -> Self {
        Self {
            enabled: false,
            include_git: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTool {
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

fn default_session_none() -> String {
    "none".into()
}

pub fn default_agent_tools() -> Vec<AgentTool> {
    vec![
        tool(
            "opencode",
            "OpenCode",
            "OC",
            "opencode",
            "opencode",
            Some("opencode -c"),
            "opencode",
        ),
        tool("kilo", "Kilo", "KI", "kilo", "kilo", None, "none"),
        tool(
            "copilot",
            "GitHub Copilot",
            "CP",
            "copilot",
            "copilot",
            None,
            "none",
        ),
        tool(
            "claude",
            "Claude Code",
            "CL",
            "claude",
            "claude",
            None,
            "none",
        ),
        tool("codex", "Codex", "CX", "codex", "codex", None, "none"),
        tool("grok", "Grok", "GK", "grok", "grok", None, "none"),
    ]
}

fn tool(
    id: &str,
    name: &str,
    label: &str,
    binary: &str,
    command: &str,
    continue_command: Option<&str>,
    session_provider: &str,
) -> AgentTool {
    AgentTool {
        id: id.into(),
        name: name.into(),
        label: label.into(),
        binary: binary.into(),
        command: command.into(),
        continue_command: continue_command.map(str::to_string),
        session_provider: session_provider.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSettings {
    #[serde(default = "default_agent_id", rename = "activeId")]
    pub active_id: String,
    #[serde(default = "default_agent_tools")]
    pub tools: Vec<AgentTool>,
    #[serde(default, rename = "envHooks")]
    pub env_hooks: AgentEnvHooks,
    #[serde(default = "default_true", rename = "showPaneLabels")]
    pub show_pane_labels: bool,
}

fn default_agent_id() -> String {
    "opencode".into()
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            active_id: default_agent_id(),
            tools: default_agent_tools(),
            env_hooks: AgentEnvHooks::default(),
            show_pane_labels: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabsSettings {
    #[serde(default, rename = "confirmClose")]
    pub confirm_close: bool,
    #[serde(default = "default_true", rename = "restoreSession")]
    pub restore_session: bool,
}

impl Default for TabsSettings {
    fn default() -> Self {
        Self {
            confirm_close: false,
            restore_session: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CommandSnippet {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default = "default_true", rename = "sendEnter")]
    pub send_enter: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct QuickCommand {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub command: String,
    #[serde(default = "default_true", rename = "sendEnter")]
    pub send_enter: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProjectProfileRule {
    #[serde(default)]
    pub path: String,
    #[serde(default, rename = "profileId")]
    pub profile_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_profile_kind")]
    pub kind: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub env: Option<HashMap<String, String>>,
}

fn default_profile_kind() -> String {
    "custom".into()
}

pub fn default_profiles() -> Vec<ShellProfile> {
    if cfg!(windows) {
        vec![
            profile("pwsh", "PowerShell 7", "pwsh"),
            profile("powershell", "Windows PowerShell", "powershell"),
            profile("cmd", "Command Prompt", "cmd"),
            profile("wsl", "WSL", "wsl"),
        ]
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
        let name = Path::new(&shell)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("shell")
            .to_string();
        vec![ShellProfile {
            id: "default".into(),
            name,
            kind: "custom".into(),
            command: Some(shell),
            args: Some(vec!["--login".into()]),
            env: None,
        }]
    }
}

fn profile(id: &str, name: &str, kind: &str) -> ShellProfile {
    ShellProfile {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        command: None,
        args: None,
        env: None,
    }
}

pub fn new_snippet_id() -> String {
    let n = SNIPPET_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    format!(
        "snip-{}-{n}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    )
}

fn default_snippets() -> Vec<CommandSnippet> {
    vec![
        CommandSnippet {
            id: "git-status".into(),
            name: "Git status".into(),
            command: "git status".into(),
            send_enter: true,
        },
        CommandSnippet {
            id: "bun-build".into(),
            name: "Bun build".into(),
            command: "bun run build".into(),
            send_enter: true,
        },
        CommandSnippet {
            id: "opencode-continue".into(),
            name: "OpenCode continue".into(),
            command: "opencode -c".into(),
            send_enter: true,
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalSettings {
    #[serde(default, rename = "startDir")]
    pub start_dir: String,
    #[serde(default, rename = "defaultProfileId")]
    pub default_profile_id: String,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<ShellProfile>,
    #[serde(default = "default_true", rename = "completionBell")]
    pub completion_bell: bool,
    #[serde(default, rename = "completionSpeech")]
    pub completion_speech: bool,
    #[serde(default, rename = "completionSound")]
    pub completion_sound: String,
    #[serde(default = "default_scrollback")]
    pub scrollback: u32,
    #[serde(default = "default_true")]
    pub scrollbar: bool,
    #[serde(default)]
    pub webgl: bool,
    #[serde(default = "default_true", rename = "copyOnSelect")]
    pub copy_on_select: bool,
    #[serde(default = "default_cursor_style", rename = "cursorStyle")]
    pub cursor_style: String,
    #[serde(default = "default_true", rename = "cursorBlink")]
    pub cursor_blink: bool,
    #[serde(default = "default_cursor_color", rename = "cursorColor")]
    pub cursor_color: String,
    #[serde(default, rename = "clipboardPersist")]
    pub clipboard_persist: bool,
    /// When true, even a bracketed paste asks before writing multi-line text.
    #[serde(default, rename = "pasteWarn")]
    pub paste_warn: bool,
    /// When true, programs may store clipboard text via OSC 52. Reads still
    /// ask on every request. Off by default so a remote shell cannot touch
    /// the local clipboard until the user opts in.
    #[serde(default, rename = "osc52")]
    pub osc52: bool,
    #[serde(default = "default_snippets")]
    pub snippets: Vec<CommandSnippet>,
    #[serde(default, rename = "projectProfiles")]
    pub project_profiles: Vec<ProjectProfileRule>,
    #[serde(default, rename = "quickCommands")]
    pub quick_commands: Vec<QuickCommand>,
}

fn default_cursor_style() -> String {
    "block".into()
}
fn default_cursor_color() -> String {
    "#06D700".into()
}

fn default_scrollback() -> u32 {
    5000
}

fn default_start_dir() -> String {
    if cfg!(windows) {
        r"D:\repos".into()
    } else {
        String::new()
    }
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            start_dir: default_start_dir(),
            default_profile_id: String::new(),
            profiles: default_profiles(),
            completion_bell: true,
            completion_speech: false,
            completion_sound: String::new(),
            scrollback: default_scrollback(),
            scrollbar: true,
            webgl: false,
            copy_on_select: true,
            cursor_style: default_cursor_style(),
            cursor_blink: true,
            cursor_color: default_cursor_color(),
            clipboard_persist: false,
            paste_warn: false,
            osc52: false,
            snippets: default_snippets(),
            project_profiles: Vec::new(),
            quick_commands: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartupSettings {
    #[serde(default = "default_startup_mode")]
    pub mode: String,
    #[serde(default, rename = "profileId")]
    pub profile_id: String,
}

fn default_startup_mode() -> String {
    "session".into()
}

impl Default for StartupSettings {
    fn default() -> Self {
        Self {
            mode: default_startup_mode(),
            profile_id: String::new(),
        }
    }
}

pub type Hotkeys = HashMap<String, String>;

pub fn default_hotkeys() -> Hotkeys {
    [
        ("new-tab", "Ctrl+Shift+T"),
        ("close-tab", "Ctrl+Shift+W"),
        ("next-tab", "Ctrl+Tab"),
        ("prev-tab", "Ctrl+Shift+Tab"),
        ("duplicate-tab", "Ctrl+Shift+D"),
        ("settings", "Ctrl+,"),
        ("find", "Ctrl+Shift+F"),
        ("palette", "Ctrl+Shift+P"),
        ("opencode", "Ctrl+Shift+O"),
        ("split-pane", "Shift+Alt+D"),
        ("split-pane-vertical", "Shift+Alt+V"),
        ("close-pane", "Shift+Alt+C"),
        ("zoom-in", "Ctrl+="),
        ("zoom-out", "Ctrl+-"),
        ("zoom-reset", "Ctrl+0"),
        ("clear-buffer", "Ctrl+Shift+K"),
        ("mark-prompt", "Ctrl+Shift+M"),
        ("prev-mark", "Ctrl+Shift+Up"),
        ("next-mark", "Ctrl+Shift+Down"),
        ("paste-history", "Ctrl+Shift+V"),
        ("check-updates", "Ctrl+Shift+U"),
        ("toggle-app", "Ctrl+`"),
        ("ssh-connect", "Ctrl+Shift+S"),
        ("sftp-explorer", "Ctrl+Shift+E"),
        ("focus-next-pane", "Ctrl+Alt+Right"),
        ("focus-prev-pane", "Ctrl+Alt+Left"),
        ("resize-split-grow", "Ctrl+Alt+="),
        ("resize-split-shrink", "Ctrl+Alt+-"),
        ("move-tab-left", "Ctrl+Alt+Shift+Left"),
        ("move-tab-right", "Ctrl+Alt+Shift+Right"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowSettings {
    #[serde(default = "default_win_w")]
    pub width: f32,
    #[serde(default = "default_win_h")]
    pub height: f32,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub acrylic: bool,
    #[serde(default = "default_true", rename = "checkUpdatesOnStartup")]
    pub check_updates_on_startup: bool,
    /// Rune extra: Settings toggle intent for the classic Explorer verbs.
    /// Electron treats the registry as source of truth and has no schema key;
    /// unknown-key preservation keeps this on a shared `settings.json`.
    #[serde(default, rename = "explorerContextMenu")]
    pub explorer_context_menu: bool,
}

fn default_win_w() -> f32 {
    1200.0
}
fn default_win_h() -> f32 {
    800.0
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            width: default_win_w(),
            height: default_win_h(),
            x: None,
            y: None,
            maximized: false,
            acrylic: false,
            check_updates_on_startup: true,
            explorer_context_menu: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraySettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true", rename = "minimizeToTray")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true", rename = "closeToTray")]
    pub close_to_tray: bool,
    #[serde(default, rename = "storeDefaultsApplied")]
    pub store_defaults_applied: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            minimize_to_tray: true,
            close_to_tray: true,
            store_defaults_applied: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuakeSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_quake_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_quake_height", rename = "heightPercent")]
    pub height_percent: f32,
    #[serde(default = "default_true", rename = "hideOnFocusLoss")]
    pub hide_on_focus_loss: bool,
}

fn default_quake_hotkey() -> String {
    "Alt+`".into()
}
fn default_quake_height() -> f32 {
    50.0
}

impl Default for QuakeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hotkey: default_quake_hotkey(),
            height_percent: default_quake_height(),
            hide_on_focus_loss: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PluginsSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub trusted: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncSettings {
    #[serde(default, rename = "includeShellMemory")]
    pub include_shell_memory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SshSettings {
    #[serde(default, rename = "defaultUser")]
    pub default_user: String,
    /// Reflects the in-app URL-scheme registration toggle (see protocol.rs).
    #[serde(default, rename = "registerSchemes")]
    pub register_schemes: bool,
}

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default, rename = "schemaVersion")]
    pub schema_version: u32,
    #[serde(default)]
    pub theme: ThemeSettings,
    #[serde(default)]
    pub footer: FooterSettings,
    #[serde(default = "default_hotkeys")]
    pub hotkeys: Hotkeys,
    #[serde(default)]
    pub tabs: TabsSettings,
    #[serde(default)]
    pub terminal: TerminalSettings,
    #[serde(default)]
    pub agent: AgentSettings,
    #[serde(default)]
    pub plugins: PluginsSettings,
    #[serde(default)]
    pub startup: StartupSettings,
    #[serde(default)]
    pub window: WindowSettings,
    #[serde(default)]
    pub tray: TraySettings,
    #[serde(default)]
    pub quake: QuakeSettings,
    #[serde(default)]
    pub sync: SyncSettings,
    #[serde(default)]
    pub ssh: SshSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            theme: ThemeSettings::default(),
            footer: FooterSettings::default(),
            hotkeys: default_hotkeys(),
            tabs: TabsSettings::default(),
            terminal: TerminalSettings::default(),
            agent: AgentSettings::default(),
            plugins: PluginsSettings::default(),
            startup: StartupSettings::default(),
            window: WindowSettings::default(),
            tray: TraySettings::default(),
            quake: QuakeSettings::default(),
            sync: SyncSettings::default(),
            ssh: SshSettings::default(),
        }
    }
}

pub fn migrate_settings(settings: &mut AppSettings) {
    if settings.schema_version < SETTINGS_SCHEMA_VERSION {
        settings.schema_version = SETTINGS_SCHEMA_VERSION;
    }
    if settings.terminal.profiles.is_empty() {
        settings.terminal.profiles = default_profiles();
    }
    if settings.agent.tools.is_empty() {
        settings.agent.tools = default_agent_tools();
    }
    for (k, v) in default_hotkeys() {
        settings.hotkeys.entry(k).or_insert(v);
    }
}

/// Longest path prefix wins. Empty rules return None.
pub fn profile_for_cwd(cwd: &str, rules: &[ProjectProfileRule]) -> Option<String> {
    let cwd_n = normalize_path(cwd);
    let mut best: Option<(usize, String)> = None;
    for rule in rules {
        let p = normalize_path(&rule.path);
        if p.is_empty() || rule.profile_id.trim().is_empty() {
            continue;
        }
        if cwd_n == p || cwd_n.starts_with(&(p.clone() + "/")) {
            let len = p.len();
            if best.as_ref().map(|(n, _)| len > *n).unwrap_or(true) {
                best = Some((len, rule.profile_id.clone()));
            }
        }
    }
    best.map(|(_, id)| id)
}

fn normalize_path(p: &str) -> String {
    p.trim()
        .trim_end_matches(['/', '\\'])
        .replace('\\', "/")
        .to_ascii_lowercase()
}

#[derive(Debug, Clone)]
pub struct SettingsLoad {
    pub settings: AppSettings,
    /// Raw object merged on save so unknown keys survive.
    pub raw: Map<String, Value>,
    pub rejected: Vec<String>,
}

pub fn config_dir() -> PathBuf {
    dirs_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".involvex-term")
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn session_path() -> PathBuf {
    config_dir().join("session.json")
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn overlay_section<T: serde::de::DeserializeOwned>(
    raw: &Map<String, Value>,
    key: &str,
    dest: &mut T,
    rejected: &mut Vec<String>,
) {
    if let Some(v) = raw.get(key) {
        match serde_json::from_value::<T>(v.clone()) {
            Ok(parsed) => *dest = parsed,
            Err(_) => rejected.push(key.into()),
        }
    }
}

pub fn load_settings(path: &Path) -> SettingsLoad {
    let defaults = AppSettings::default();
    let Ok(text) = fs::read_to_string(path) else {
        return SettingsLoad {
            settings: defaults,
            raw: Map::new(),
            rejected: Vec::new(),
        };
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return SettingsLoad {
            settings: defaults,
            raw: Map::new(),
            rejected: vec!["<root>".into()],
        };
    };
    let raw = value.as_object().cloned().unwrap_or_default();
    let mut rejected = Vec::new();
    let mut settings = match serde_json::from_value::<AppSettings>(value.clone()) {
        Ok(s) => s,
        Err(e) => {
            rejected.push(format!("parse: {e}"));
            let mut s = defaults;
            overlay_section(&raw, "theme", &mut s.theme, &mut rejected);
            overlay_section(&raw, "footer", &mut s.footer, &mut rejected);
            overlay_section(&raw, "hotkeys", &mut s.hotkeys, &mut rejected);
            overlay_section(&raw, "agent", &mut s.agent, &mut rejected);
            overlay_section(&raw, "tabs", &mut s.tabs, &mut rejected);
            overlay_section(&raw, "terminal", &mut s.terminal, &mut rejected);
            overlay_section(&raw, "startup", &mut s.startup, &mut rejected);
            overlay_section(&raw, "window", &mut s.window, &mut rejected);
            overlay_section(&raw, "tray", &mut s.tray, &mut rejected);
            overlay_section(&raw, "quake", &mut s.quake, &mut rejected);
            overlay_section(&raw, "plugins", &mut s.plugins, &mut rejected);
            overlay_section(&raw, "sync", &mut s.sync, &mut rejected);
            overlay_section(&raw, "ssh", &mut s.ssh, &mut rejected);
            s
        }
    };
    migrate_settings(&mut settings);
    SettingsLoad {
        settings,
        raw,
        rejected,
    }
}

fn merge_value(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => {
            for (k, v) in s {
                if let Some(existing) = d.get_mut(&k) {
                    merge_value(existing, v);
                } else {
                    d.insert(k, v);
                }
            }
        }
        (d, s) => *d = s,
    }
}

pub fn save_settings(
    path: &Path,
    settings: &AppSettings,
    raw: &Map<String, Value>,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let known = serde_json::to_value(settings).unwrap_or(Value::Null);
    let mut merged = raw.clone();
    if let Value::Object(obj) = known {
        for (k, v) in obj {
            if let Some(existing) = merged.get_mut(&k) {
                merge_value(existing, v);
            } else {
                merged.insert(k, v);
            }
        }
    }
    let text = serde_json::to_string_pretty(&Value::Object(merged))?;
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn preserves_unknown_keys() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{"theme":{"bg":"#111111","fg":"#eeeeee","fontSize":16},"customThing":{"a":1}}"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings.theme.bg, "#111111");
        assert!(loaded.raw.contains_key("customThing"));
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again = fs::read_to_string(&path).unwrap();
        assert!(again.contains("customThing"));
        assert!(again.contains("#111111"));
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempdir().unwrap();
        let loaded = load_settings(&dir.path().join("nope.json"));
        assert_eq!(loaded.settings.theme.bg, "#000000");
        assert_eq!(loaded.settings.theme.fg, "#06D700");
        if cfg!(windows) {
            assert_eq!(loaded.settings.terminal.start_dir, r"D:\repos");
        }
        assert!(loaded.settings.terminal.copy_on_select);
    }

    #[test]
    fn loads_terminal_snippets() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{"terminal":{"snippets":[{"id":"s1","name":"gs","command":"git status","sendEnter":true}]}}"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings.terminal.snippets.len(), 1);
        assert_eq!(loaded.settings.terminal.snippets[0].command, "git status");
    }

    #[test]
    fn snippet_ids_are_unique() {
        let a = new_snippet_id();
        let b = new_snippet_id();
        assert_ne!(a, b);
        assert!(a.starts_with("snip-"));
    }

    #[test]
    fn missing_schema_version_migrates_to_v1() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{"theme":{"bg":"#111111","fg":"#eeeeee","fontSize":16},"customThing":{"a":1}}"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(loaded.settings.theme.bg, "#111111");
        assert!(loaded.raw.contains_key("customThing"));
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again = fs::read_to_string(&path).unwrap();
        assert!(again.contains("schemaVersion"));
        assert!(again.contains("customThing"));
        let reloaded = load_settings(&path);
        assert_eq!(reloaded.settings.schema_version, SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn electron_shaped_settings_survive_round_trip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{
              "theme":{"bg":"#1e1e1e","fg":"#cccccc","fontFamily":"Consolas","fontSize":14,"fontFallback":"monospace"},
              "hotkeys":{"new-tab":"Ctrl+Shift+T","palette":"Ctrl+Shift+P"},
              "terminal":{
                "profiles":[{"id":"pwsh","name":"PowerShell 7","kind":"pwsh"}],
                "defaultProfileId":"pwsh",
                "quickCommands":[{"id":"q1","label":"gs","command":"git status","sendEnter":true}],
                "projectProfiles":[{"path":"D:/repos","profileId":"pwsh"}]
              },
              "tray":{"enabled":true,"minimizeToTray":true,"closeToTray":false},
              "quake":{"enabled":false,"hotkey":"Alt+`","heightPercent":50,"hideOnFocusLoss":true},
              "plugins":{"enabled":false,"trusted":["demo"]},
              "sync":{"includeShellMemory":true},
              "window":{"width":1200,"height":800,"acrylic":false,"checkUpdatesOnStartup":true},
              "agent":{"activeId":"opencode","tools":[{"id":"opencode","name":"OpenCode","label":"OC","binary":"opencode","command":"opencode","sessionProvider":"opencode"}],"envHooks":{"enabled":true,"includeGit":true},"showPaneLabels":true}
            }"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings.terminal.profiles[0].id, "pwsh");
        assert_eq!(
            loaded.settings.hotkeys.get("palette").map(String::as_str),
            Some("Ctrl+Shift+P")
        );
        assert!(loaded.settings.sync.include_shell_memory);
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again = load_settings(&path);
        assert_eq!(again.settings.terminal.profiles[0].id, "pwsh");
        assert_eq!(again.settings.terminal.quick_commands[0].label, "gs");
        assert_eq!(again.settings.plugins.trusted, vec!["demo".to_string()]);
        assert!(!again.settings.tray.close_to_tray);
        assert_eq!(again.settings.agent.tools[0].id, "opencode");
        assert!(again.settings.agent.env_hooks.enabled);
        assert!(!again.settings.window.explorer_context_menu);
    }

    #[test]
    fn explorer_context_menu_round_trips_as_window_extra() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{
              "window":{"width":1200,"height":800,"acrylic":false,"checkUpdatesOnStartup":true,"explorerContextMenu":true},
              "customThing":{"keep":true}
            }"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert!(loaded.settings.window.explorer_context_menu);
        assert!(loaded.raw.contains_key("customThing"));
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again_text = fs::read_to_string(&path).unwrap();
        assert!(again_text.contains("explorerContextMenu"));
        assert!(again_text.contains("customThing"));
        let again = load_settings(&path);
        assert!(again.settings.window.explorer_context_menu);
        assert_eq!(again.settings.window.width, 1200.0);
    }

    #[test]
    fn paste_warn_defaults_off_and_round_trips() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r##"{"terminal":{"copyOnSelect":true}}"##).unwrap();
        let loaded = load_settings(&path);
        assert!(!loaded.settings.terminal.paste_warn);

        fs::write(
            &path,
            r##"{"terminal":{"pasteWarn":true},"customThing":{"keep":true}}"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert!(loaded.settings.terminal.paste_warn);
        assert!(loaded.raw.contains_key("customThing"));
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again_text = fs::read_to_string(&path).unwrap();
        assert!(again_text.contains("pasteWarn"));
        assert!(again_text.contains("customThing"));
        let again = load_settings(&path);
        assert!(again.settings.terminal.paste_warn);
    }

    #[test]
    fn osc52_defaults_off_and_round_trips() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r##"{"terminal":{"copyOnSelect":true}}"##).unwrap();
        let loaded = load_settings(&path);
        assert!(!loaded.settings.terminal.osc52);

        fs::write(
            &path,
            r##"{"terminal":{"osc52":true},"customThing":{"keep":true}}"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert!(loaded.settings.terminal.osc52);
        assert!(loaded.raw.contains_key("customThing"));
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again_text = fs::read_to_string(&path).unwrap();
        assert!(again_text.contains("osc52"));
        assert!(again_text.contains("customThing"));
        let again = load_settings(&path);
        assert!(again.settings.terminal.osc52);
    }

    #[test]
    fn window_origin_and_unavailable_keys_round_trip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r##"{
              "window":{"width":1100,"height":700,"x":120,"y":80,"maximized":true,"acrylic":true,"checkUpdatesOnStartup":false},
              "terminal":{"webgl":true,"completionSpeech":true}
            }"##,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings.window.x, Some(120));
        assert_eq!(loaded.settings.window.y, Some(80));
        assert!(loaded.settings.window.maximized);
        assert!(loaded.settings.window.acrylic);
        assert!(!loaded.settings.window.check_updates_on_startup);
        assert!(loaded.settings.terminal.webgl);
        save_settings(&path, &loaded.settings, &loaded.raw).unwrap();
        let again = load_settings(&path);
        assert_eq!(again.settings.window.x, Some(120));
        assert_eq!(again.settings.window.y, Some(80));
        assert!(again.settings.window.acrylic);
        assert!(again.settings.terminal.webgl);
        assert!(again.settings.terminal.completion_speech);
    }

    #[test]
    fn project_profile_longest_prefix() {
        let rules = vec![
            ProjectProfileRule {
                path: "D:/repos".into(),
                profile_id: "pwsh".into(),
            },
            ProjectProfileRule {
                path: "D:/repos/involvex".into(),
                profile_id: "cmd".into(),
            },
        ];
        assert_eq!(
            profile_for_cwd(r"D:\repos\involvex\term", &rules).as_deref(),
            Some("cmd")
        );
        assert_eq!(
            profile_for_cwd(r"D:\repos\other", &rules).as_deref(),
            Some("pwsh")
        );
    }
}
