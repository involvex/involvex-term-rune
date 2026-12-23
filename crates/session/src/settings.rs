//! Lenient settings.json load/save with unknown-key preservation.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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
    "#1e1e1e".into()
}
fn default_fg() -> String {
    "#cccccc".into()
}
fn default_font() -> String {
    "Consolas".into()
}
fn default_font_size() -> f32 {
    11.0
}
fn default_font_fallback() -> String {
    "Cascadia Mono, Lucida Console, DejaVu Sans Mono, Symbols Nerd Font Mono, Noto Color Emoji"
        .into()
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
    vec![
        "cwd".into(),
        "git".into(),
        "opencode".into(),
        "cpu".into(),
        "mem".into(),
    ]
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
pub struct AgentSettings {
    #[serde(default = "default_agent_id", rename = "activeId")]
    pub active_id: String,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalSettings {
    #[serde(default, rename = "startDir")]
    pub start_dir: String,
    #[serde(default, rename = "defaultProfileId")]
    pub default_profile_id: String,
    #[serde(default = "default_scrollback")]
    pub scrollback: u32,
    #[serde(default = "default_true")]
    pub scrollbar: bool,
    #[serde(default = "default_true", rename = "copyOnSelect")]
    pub copy_on_select: bool,
    #[serde(default = "default_cursor_style", rename = "cursorStyle")]
    pub cursor_style: String,
    #[serde(default = "default_true", rename = "cursorBlink")]
    pub cursor_blink: bool,
    #[serde(default = "default_cursor_color", rename = "cursorColor")]
    pub cursor_color: String,
    #[serde(default)]
    pub snippets: Vec<CommandSnippet>,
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

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            start_dir: String::new(),
            default_profile_id: String::new(),
            scrollback: default_scrollback(),
            scrollbar: true,
            copy_on_select: true,
            cursor_style: default_cursor_style(),
            cursor_blink: true,
            cursor_color: default_cursor_color(),
            snippets: Vec::new(),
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

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default, rename = "schemaVersion")]
    pub schema_version: u32,
    #[serde(default)]
    pub theme: ThemeSettings,
    #[serde(default)]
    pub footer: FooterSettings,
    #[serde(default)]
    pub tabs: TabsSettings,
    #[serde(default)]
    pub terminal: TerminalSettings,
    #[serde(default)]
    pub agent: AgentSettings,
    #[serde(default)]
    pub startup: StartupSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            theme: ThemeSettings::default(),
            footer: FooterSettings::default(),
            tabs: TabsSettings::default(),
            terminal: TerminalSettings::default(),
            agent: AgentSettings::default(),
            startup: StartupSettings::default(),
        }
    }
}

pub fn migrate_settings(settings: &mut AppSettings) {
    if settings.schema_version < SETTINGS_SCHEMA_VERSION {
        settings.schema_version = SETTINGS_SCHEMA_VERSION;
    }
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
            // Field-wise lenient: start from defaults, overlay known sections.
            let mut s = defaults;
            if let Some(t) = raw.get("theme") {
                if let Ok(theme) = serde_json::from_value::<ThemeSettings>(t.clone()) {
                    s.theme = theme;
                } else {
                    rejected.push("theme".into());
                }
            }
            if let Some(t) = raw.get("footer") {
                if let Ok(footer) = serde_json::from_value::<FooterSettings>(t.clone()) {
                    s.footer = footer;
                } else {
                    rejected.push("footer".into());
                }
            }
            if let Some(t) = raw.get("agent") {
                if let Ok(agent) = serde_json::from_value::<AgentSettings>(t.clone()) {
                    s.agent = agent;
                } else {
                    rejected.push("agent".into());
                }
            }
            if let Some(t) = raw.get("tabs") {
                if let Ok(tabs) = serde_json::from_value::<TabsSettings>(t.clone()) {
                    s.tabs = tabs;
                } else {
                    rejected.push("tabs".into());
                }
            }
            if let Some(t) = raw.get("terminal") {
                if let Ok(terminal) = serde_json::from_value::<TerminalSettings>(t.clone()) {
                    s.terminal = terminal;
                } else {
                    rejected.push("terminal".into());
                }
            }
            if let Some(t) = raw.get("startup") {
                if let Ok(startup) = serde_json::from_value::<StartupSettings>(t.clone()) {
                    s.startup = startup;
                } else {
                    rejected.push("startup".into());
                }
            }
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
            merged.insert(k, v);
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
        assert_eq!(loaded.settings.theme.bg, "#1e1e1e");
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
}
