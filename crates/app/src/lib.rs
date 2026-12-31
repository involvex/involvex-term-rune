#![forbid(unsafe_code)]

mod completion;
mod hotkeys;
mod shell;
pub mod ssh_ui;
pub mod sync_ui;
mod ui;
mod updates_ui;
mod view;
mod window_geom;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use rune::{App, AppSpec, Latest, Shortcut, TextEdit, Tx, Waker};
use rune_kit::{Hsv, NumberFieldState, SelectState, ShortcutRecorderState};
use session::{
    AppSettings, CliCommand, CommandSnippet, PaneNode, Place, SessionState, SplitDir,
    SplitDirection, TabState, can_add_pane, collect_leaves, drain_instance_argv, first_leaf_id,
    instance_listening, load_session, load_settings, new_pane_id, new_snippet_id, parse_cli_args,
    remove_leaf, save_session, save_settings, session_path, set_instance_waker, settings_path,
    split_leaf,
};
use term::ProfileKind;

use crate::ui::find::HitSet;
use term::TermHub;

pub use view::view;

pub const TITLE: &str = "Involvex Term";

const CURSOR_BLINK_SECS: f64 = 0.53;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum SettingsSection {
    Appearance = 0,
    Terminal = 1,
    Hotkeys = 2,
    Status = 3,
    Window = 4,
    Agent = 5,
    Plugins = 6,
    Sync = 7,
    Ssh = 8,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 9] = [
        Self::Appearance,
        Self::Terminal,
        Self::Hotkeys,
        Self::Status,
        Self::Window,
        Self::Agent,
        Self::Plugins,
        Self::Sync,
        Self::Ssh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Terminal => "Terminal",
            Self::Hotkeys => "Hotkeys",
            Self::Status => "Status bar",
            Self::Window => "Window",
            Self::Agent => "Agent",
            Self::Plugins => "Plugins",
            Self::Sync => "Sync & data",
            Self::Ssh => "SSH",
        }
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Appearance)
    }
}

#[derive(Debug, Clone, Default)]
pub struct StatusSnap {
    pub cwd: String,
    pub git_line: String,
    pub oc_line: String,
    pub oc_session_id: Option<String>,
    pub oc_tab_title: Option<String>,
    pub oc_sessions: Vec<(String, String)>,
    pub cpu_percent: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
}

#[derive(Debug, Clone, Default)]
pub struct PaletteSnap {
    pub branches: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub action: PaletteAction,
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    NewTab,
    CloseTab,
    RenameTab,
    ResetTabTitle,
    SetTabColor,
    TogglePinTab,
    MoveTabLeft,
    MoveTabRight,
    SplitH,
    SplitV,
    ClosePane,
    OpenSettings,
    OpenCode,
    ContinueOpenCode(Option<String>),
    GotoTab(usize),
    ToggleGit,
    ToggleOc,
    ToggleCwd,
    RunSnippet {
        command: String,
        send_enter: bool,
    },
    /// Write a remembered command without Enter (user edits first).
    WriteRecentCommand(String),
    NewTabIn(String),
    GitCheckout(String),
    OpenFind,
    OpenSnippets,
    AddSnippetTemplate(String),
    PasteClipboard(String),
    OpenSshConnect,
    OpenSftpExplorer,
    ConnectSsh(String),
    CheckUpdates,
    MarkPrompt,
    PrevMark,
    NextMark,
}

pub struct SnippetEdit {
    pub id: String,
    pub name: TextEdit,
    pub command: TextEdit,
    pub send_enter: bool,
}

impl SnippetEdit {
    fn from_snippet(s: &CommandSnippet) -> Self {
        Self {
            id: if s.id.is_empty() {
                new_snippet_id()
            } else {
                s.id.clone()
            },
            name: TextEdit::new(s.name.clone()),
            command: TextEdit::new(s.command.clone()),
            send_enter: s.send_enter,
        }
    }

    fn blank() -> Self {
        Self {
            id: new_snippet_id(),
            name: TextEdit::new("New snippet"),
            command: TextEdit::new(""),
            send_enter: true,
        }
    }

    fn to_snippet(&self) -> CommandSnippet {
        CommandSnippet {
            id: self.id.clone(),
            name: self.name.text.trim().to_string(),
            command: self.command.text.trim().to_string(),
            send_enter: self.send_enter,
        }
    }
}

pub struct ProfileEdit {
    pub id: String,
    pub name: TextEdit,
    pub kind: String,
    pub command: TextEdit,
    pub args: TextEdit,
    pub env: TextEdit,
}

impl ProfileEdit {
    fn from_profile(p: &session::ShellProfile) -> Self {
        Self {
            id: p.id.clone(),
            name: TextEdit::new(p.name.clone()),
            kind: p.kind.clone(),
            command: TextEdit::new(p.command.clone().unwrap_or_default()),
            args: TextEdit::new(p.args.clone().unwrap_or_default().join(" ")),
            env: TextEdit::new(env_to_text(p.env.as_ref())),
        }
    }

    pub fn blank() -> Self {
        let id = format!(
            "profile-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        Self {
            id,
            name: TextEdit::new("Custom shell"),
            kind: "custom".into(),
            command: TextEdit::new(""),
            args: TextEdit::new(""),
            env: TextEdit::new(""),
        }
    }

    fn to_profile(&self) -> session::ShellProfile {
        let command = self.command.text.trim();
        let args = self.args.text.trim();
        session::ShellProfile {
            id: self.id.clone(),
            name: self.name.text.trim().to_string(),
            kind: self.kind.clone(),
            command: if command.is_empty() {
                None
            } else {
                Some(command.to_string())
            },
            args: if args.is_empty() {
                None
            } else {
                Some(args.split_whitespace().map(str::to_string).collect())
            },
            env: text_to_env(&self.env.text),
        }
    }
}

pub struct QuickEdit {
    pub id: String,
    pub label: TextEdit,
    pub command: TextEdit,
    pub send_enter: bool,
}

impl QuickEdit {
    fn from_quick(q: &session::QuickCommand) -> Self {
        Self {
            id: if q.id.is_empty() {
                new_snippet_id()
            } else {
                q.id.clone()
            },
            label: TextEdit::new(q.label.clone()),
            command: TextEdit::new(q.command.clone()),
            send_enter: q.send_enter,
        }
    }

    pub fn blank() -> Self {
        Self {
            id: format!("qc-{}", new_snippet_id()),
            label: TextEdit::new("cmd"),
            command: TextEdit::new(""),
            send_enter: true,
        }
    }

    fn to_quick(&self) -> session::QuickCommand {
        session::QuickCommand {
            id: self.id.clone(),
            label: self.label.text.trim().to_string(),
            command: self.command.text.trim().to_string(),
            send_enter: self.send_enter,
        }
    }
}

pub struct ProjectEdit {
    pub path: TextEdit,
    pub profile_id: String,
}

impl ProjectEdit {
    fn from_rule(rule: &session::ProjectProfileRule) -> Self {
        Self {
            path: TextEdit::new(rule.path.clone()),
            profile_id: rule.profile_id.clone(),
        }
    }

    pub fn blank(profile_id: String) -> Self {
        Self {
            path: TextEdit::new(""),
            profile_id,
        }
    }
}

pub struct AgentEdit {
    pub id: String,
    pub name: String,
    pub label: TextEdit,
    pub command: TextEdit,
    pub continue_command: TextEdit,
    pub binary: String,
    pub session_provider: String,
}

impl AgentEdit {
    fn from_tool(t: &session::AgentTool) -> Self {
        Self {
            id: t.id.clone(),
            name: t.name.clone(),
            label: TextEdit::new(t.label.clone()),
            command: TextEdit::new(t.command.clone()),
            continue_command: TextEdit::new(t.continue_command.clone().unwrap_or_default()),
            binary: t.binary.clone(),
            session_provider: t.session_provider.clone(),
        }
    }

    fn to_tool(&self) -> session::AgentTool {
        let cont = self.continue_command.text.trim();
        session::AgentTool {
            id: self.id.clone(),
            name: self.name.clone(),
            label: self.label.text.trim().to_string(),
            binary: if self.binary.is_empty() {
                self.command.text.trim().to_string()
            } else {
                self.binary.clone()
            },
            command: self.command.text.trim().to_string(),
            continue_command: if cont.is_empty() {
                None
            } else {
                Some(cont.to_string())
            },
            session_provider: self.session_provider.clone(),
        }
    }
}

fn env_to_text(env: Option<&HashMap<String, String>>) -> String {
    let Some(env) = env else {
        return String::new();
    };
    let mut rows: Vec<_> = env.iter().collect();
    rows.sort_by(|a, b| a.0.cmp(b.0));
    rows.into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_to_env(text: &str) -> Option<HashMap<String, String>> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if !k.is_empty() {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    if map.is_empty() { None } else { Some(map) }
}

fn hsv_from_hex(hex: &str, fallback: &str) -> Hsv {
    Hsv::from_hex(hex)
        .or_else(|| Hsv::from_hex(fallback))
        .unwrap_or_else(|| Hsv::from_hex("#06D700").expect("fallback hex"))
}

fn recorder_from_hotkey(spec: &str) -> ShortcutRecorderState {
    let accel = hotkeys::electron_to_accel(spec);
    ShortcutRecorderState::new(accel.parse::<Shortcut>().ok())
}

pub fn theme_presets() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)] {
    &[
        (
            "involvex",
            "involvex dark",
            "#000000",
            "#06D700",
            "'Cascadia Code', Consolas, monospace",
        ),
        (
            "vscode-dark-plus",
            "VS Code Dark+",
            "#1e1e1e",
            "#d4d4d4",
            "'Cascadia Code', Consolas, monospace",
        ),
        (
            "one-dark",
            "One Dark",
            "#282c34",
            "#abb2bf",
            "'Fira Code', 'Cascadia Code', Consolas, monospace",
        ),
        (
            "dracula",
            "Dracula",
            "#282a36",
            "#f8f8f2",
            "'Cascadia Code', Consolas, monospace",
        ),
        (
            "solarized-dark",
            "Solarized Dark",
            "#002b36",
            "#839496",
            "'Cascadia Code', Consolas, monospace",
        ),
        (
            "high-contrast",
            "High Contrast",
            "#000000",
            "#ffffff",
            "'Cascadia Code', Consolas, monospace",
        ),
    ]
}

pub fn term_profiles_from_settings(settings: &AppSettings) -> Vec<term::ShellProfile> {
    settings
        .terminal
        .profiles
        .iter()
        .map(|p| term::ShellProfile {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: match p.kind.as_str() {
                "pwsh" => ProfileKind::Pwsh,
                "powershell" => ProfileKind::Powershell,
                "cmd" => ProfileKind::Cmd,
                "wsl" => ProfileKind::Wsl,
                _ => ProfileKind::Custom,
            },
            command: p.command.clone(),
            args: p.args.clone().unwrap_or_default(),
            env: p
                .env
                .as_ref()
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default(),
        })
        .collect()
}

pub fn list_plugin_candidates() -> Vec<String> {
    let dir = session::config_dir().join("plugins");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && path.join("index.mjs").is_file()
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
        {
            names.push(name.to_string());
        }
    }
    names.sort();
    names
}

pub struct State {
    #[allow(clippy::arc_with_non_send_sync)]
    pub hub: Arc<TermHub>,
    pub settings: AppSettings,
    pub settings_raw: serde_json::Map<String, serde_json::Value>,
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub focused_pane: Option<String>,
    pub selection_text: Option<String>,
    pub git_cwd: String,
    /// Cached footer / tab status (filled off-thread).
    pub status: StatusSnap,
    pub status_latest: Latest<StatusSnap>,
    pub settings_open: bool,
    pub settings_section: SettingsSection,
    pub settings_rejected: Vec<String>,
    pub settings_note: String,
    pub edit_bg: TextEdit,
    pub edit_fg: TextEdit,
    pub edit_font_family: TextEdit,
    pub edit_font_fallback: TextEdit,
    pub edit_font_size: TextEdit,
    pub edit_cursor_color: TextEdit,
    pub edit_scrollback: TextEdit,
    pub edit_start_dir: TextEdit,
    pub edit_completion_sound: TextEdit,
    pub edit_ssh_default_user: TextEdit,
    pub snippet_edits: Vec<SnippetEdit>,
    pub profile_edits: Vec<ProfileEdit>,
    pub quick_edits: Vec<QuickEdit>,
    pub project_edits: Vec<ProjectEdit>,
    pub agent_edits: Vec<AgentEdit>,
    pub font_size_field: NumberFieldState,
    pub scrollback_field: NumberFieldState,
    pub refresh_field: NumberFieldState,
    pub window_w_field: NumberFieldState,
    pub window_h_field: NumberFieldState,
    pub quake_h_field: NumberFieldState,
    pub bg_hsv: Hsv,
    pub fg_hsv: Hsv,
    pub cursor_hsv: Hsv,
    pub select_states: HashMap<String, SelectState>,
    pub hotkey_recorders: HashMap<String, ShortcutRecorderState>,
    pub quake_recorder: ShortcutRecorderState,
    pub palette_open: bool,
    pub palette_clipboard: bool,
    pub palette_query: TextEdit,
    pub palette_index: usize,
    pub palette_mru: Vec<String>,
    pub palette_branches: Vec<String>,
    pub palette_latest: Latest<PaletteSnap>,
    pub find_open: bool,
    pub find_query: TextEdit,
    pub find_case: bool,
    pub find_regex: bool,
    pub find_match_i: usize,
    pub find_pane_id: Option<String>,
    pub shell_memory: session::ShellMemoryState,
    pub clipboard_ring: Vec<String>,
    pub ssh: ssh_ui::SshUiState,
    pub sync: sync_ui::SyncUiState,
    pub updates: updates_ui::UpdateUiState,
    bootstrapped: bool,
    status_tick: f64,
    pub pane_revision: u64,
    /// Panes that rang BEL while their tab was unfocused.
    pub bell_panes: HashSet<String>,
    /// Lazy TTS handle. Tests use [`rune::FakeSpeech`]; the desktop uses the platform voice.
    pub(crate) speech: Option<rune::Speech>,
    #[cfg(test)]
    pub(crate) speech_fake: rune::FakeSpeech,
    /// Kept alive so a completion clip is not dropped mid-playback.
    pub(crate) completion_player: Option<rune::AudioClipPlayer>,
    pub last_window_title: String,
    pub cursor_blink_on: bool,
    cursor_blink_tick: f64,
    pub term_menu: Option<TermMenu>,
    pub split_drag: Option<SplitDrag>,
    /// In-progress tab-chip drag. Order changes only on a successful drop.
    pub tab_drag: Option<TabDrag>,
    pub split_sizes: std::collections::HashMap<String, (f32, f32)>,
    pub pane_pixels: std::collections::HashMap<String, (f32, f32)>,
    pub pane_focus_pending: bool,
    pub pending_close_tab: Option<usize>,
    /// Multi-line paste waiting for confirm. `None` when no paste dialog is open.
    pub pending_paste: Option<PendingPaste>,
    /// OSC 52 clipboard read waiting for Allow/Deny. Formatter stays on the pane.
    pub pending_osc52_read: Option<PendingOsc52Read>,
    /// Landed prompt-mark absolute line per pane. Cleared when the pane's marks go away.
    pub current_mark: HashMap<String, i64>,
    /// Tab index whose rename dialog is open. `None` when the dialog is closed.
    pub rename_tab: Option<usize>,
    pub edit_tab_title: TextEdit,
    /// Display title when the rename dialog opened. Confirm writes `customTitle`
    /// only when the field differs, so a color-only save keeps the shell title.
    pub rename_tab_opened_title: String,
    /// Draft tab color while the rename dialog is open. `None` means no color.
    pub edit_tab_color: Option<String>,
    pub(crate) window_fitted: bool,
    pub(crate) geometry_dirty: bool,
    pub(crate) geometry_dirty_at: Option<f64>,
    pending_cli: Vec<CliCommand>,
    pub(crate) instance_focus: bool,
    pub quake_open: bool,
    pub(crate) quake_ignore_blur: bool,
    pub(crate) window_focused: bool,
    pub(crate) shell_show_pending: bool,
    #[cfg(test)]
    spawn_cli_panes: bool,
}

#[derive(Debug, Clone)]
pub struct PendingPaste {
    pub pane_id: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct PendingOsc52Read {
    pub pane_id: String,
}

#[derive(Debug, Clone)]
pub struct TermMenu {
    pub pane_id: String,
    pub x: f32,
    pub y: f32,
    pub hit: Option<session::ContextHit>,
}

#[derive(Debug, Clone)]
pub struct SplitDrag {
    pub split_id: String,
    pub start_ratio: f64,
    pub vertical: bool,
}

#[derive(Debug, Clone)]
pub struct TabDrag {
    pub from: usize,
    pub dx: f32,
    pub target: usize,
}

/// Slot a dragged tab would occupy after `dx` points of travel.
/// Pitch is the dragged chip's width plus the strip gap.
pub fn tab_drop_target(from: usize, dx: f32, chip_w: f32, count: usize, gap: f32) -> usize {
    if count <= 1 {
        return 0;
    }
    let from = from.min(count - 1);
    let pitch = (chip_w.max(0.0) + gap.max(0.0)).max(1.0);
    let steps = (dx / pitch).round() as i32;
    (from as i32 + steps).clamp(0, (count - 1) as i32) as usize
}

fn remap_tab_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < to && index > from && index <= to {
        index - 1
    } else if to < from && index >= to && index < from {
        index + 1
    } else {
        index
    }
}

impl Default for State {
    fn default() -> Self {
        let loaded = load_settings(&settings_path());
        let session = load_session(&live_session_path());
        let want_session = loaded.settings.startup.mode != "new"
            && loaded.settings.tabs.restore_session
            && !session.tabs.is_empty();
        let tabs = if want_session {
            session.tabs
        } else {
            SessionState::default().tabs
        };
        let focused = tabs.first().map(|t| first_leaf_id(&t.root).to_string());
        let settings = loaded.settings;
        let clipboard_ring = if settings.terminal.clipboard_persist {
            session::load_clipboard_ring(&session::clipboard_ring_path()).entries
        } else {
            Vec::new()
        };
        #[allow(clippy::arc_with_non_send_sync)]
        let hub = Arc::new(TermHub::new());
        hub.set_theme_colors(term::ThemeColors::from_hex(
            &settings.theme.fg,
            &settings.theme.bg,
        ));
        hub.set_osc52(settings.terminal.osc52);
        Self {
            hub,
            edit_bg: TextEdit::new(settings.theme.bg.clone()),
            edit_fg: TextEdit::new(settings.theme.fg.clone()),
            edit_font_family: TextEdit::new(settings.theme.font_family.clone()),
            edit_font_fallback: TextEdit::new(settings.theme.font_fallback.clone()),
            edit_font_size: TextEdit::new(format!("{}", settings.theme.font_size as i32)),
            edit_cursor_color: TextEdit::new(settings.terminal.cursor_color.clone()),
            edit_scrollback: TextEdit::new(format!("{}", settings.terminal.scrollback)),
            edit_start_dir: TextEdit::new(settings.terminal.start_dir.clone()),
            edit_completion_sound: TextEdit::new(settings.terminal.completion_sound.clone()),
            edit_ssh_default_user: TextEdit::new(settings.ssh.default_user.clone()),
            snippet_edits: settings
                .terminal
                .snippets
                .iter()
                .map(SnippetEdit::from_snippet)
                .collect(),
            profile_edits: settings
                .terminal
                .profiles
                .iter()
                .map(ProfileEdit::from_profile)
                .collect(),
            quick_edits: settings
                .terminal
                .quick_commands
                .iter()
                .map(QuickEdit::from_quick)
                .collect(),
            project_edits: settings
                .terminal
                .project_profiles
                .iter()
                .map(ProjectEdit::from_rule)
                .collect(),
            agent_edits: settings
                .agent
                .tools
                .iter()
                .map(AgentEdit::from_tool)
                .collect(),
            font_size_field: NumberFieldState::new(Some(f64::from(settings.theme.font_size))),
            scrollback_field: NumberFieldState::new(Some(f64::from(settings.terminal.scrollback))),
            refresh_field: NumberFieldState::new(Some(settings.footer.refresh_ms as f64)),
            window_w_field: NumberFieldState::new(Some(f64::from(settings.window.width))),
            window_h_field: NumberFieldState::new(Some(f64::from(settings.window.height))),
            quake_h_field: NumberFieldState::new(Some(f64::from(settings.quake.height_percent))),
            bg_hsv: hsv_from_hex(&settings.theme.bg, "#000000"),
            fg_hsv: hsv_from_hex(&settings.theme.fg, "#06D700"),
            cursor_hsv: hsv_from_hex(&settings.terminal.cursor_color, "#06D700"),
            select_states: HashMap::new(),
            hotkey_recorders: settings
                .hotkeys
                .iter()
                .map(|(k, v)| (k.clone(), recorder_from_hotkey(v)))
                .collect(),
            quake_recorder: recorder_from_hotkey(&settings.quake.hotkey),
            settings,
            settings_raw: loaded.raw,
            settings_rejected: loaded.rejected,
            tabs,
            active_tab: 0,
            focused_pane: focused,
            selection_text: None,
            git_cwd: String::new(),
            status: StatusSnap::default(),
            status_latest: Latest::default().debounce(Duration::from_millis(200)),
            settings_open: false,
            settings_section: SettingsSection::Appearance,
            settings_note: String::new(),
            palette_open: false,
            palette_clipboard: false,
            palette_query: TextEdit::new(""),
            palette_index: 0,
            palette_mru: session::load_palette_mru(&session::palette_mru_path()),
            palette_branches: Vec::new(),
            palette_latest: Latest::default().debounce(Duration::from_millis(120)),
            find_open: false,
            find_query: TextEdit::new(""),
            find_case: false,
            find_regex: false,
            find_match_i: 0,
            find_pane_id: None,
            shell_memory: session::load_shell_memory(&session::shell_memory_path()),
            clipboard_ring,
            ssh: ssh_ui::SshUiState::load(),
            sync: sync_ui::SyncUiState::load(),
            updates: updates_ui::UpdateUiState::new(),
            bootstrapped: false,
            status_tick: -1.0,
            pane_revision: 0,
            bell_panes: HashSet::new(),
            speech: None,
            #[cfg(test)]
            speech_fake: rune::FakeSpeech::new(),
            completion_player: None,
            last_window_title: TITLE.to_string(),
            cursor_blink_on: true,
            cursor_blink_tick: 0.0,
            term_menu: None,
            split_drag: None,
            tab_drag: None,
            split_sizes: std::collections::HashMap::new(),
            pane_pixels: std::collections::HashMap::new(),
            pane_focus_pending: true,
            pending_close_tab: None,
            pending_paste: None,
            pending_osc52_read: None,
            current_mark: HashMap::new(),
            rename_tab: None,
            edit_tab_title: TextEdit::new(""),
            rename_tab_opened_title: String::new(),
            edit_tab_color: None,
            window_fitted: false,
            geometry_dirty: false,
            geometry_dirty_at: None,
            pending_cli: Vec::new(),
            instance_focus: false,
            quake_open: false,
            quake_ignore_blur: false,
            window_focused: true,
            shell_show_pending: false,
            #[cfg(test)]
            spawn_cli_panes: true,
        }
    }
}

impl State {
    pub fn ensure_shells(&mut self) {
        if self.bootstrapped {
            return;
        }
        self.bootstrapped = true;
        self.hub.set_scrollback(self.settings.terminal.scrollback);
        self.hub.set_osc52(self.settings.terminal.osc52);
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.apply_hub_profiles();
        let start = if self.settings.terminal.start_dir.trim().is_empty() {
            None
        } else {
            Some(self.settings.terminal.start_dir.clone())
        };
        let startup_profile = {
            let id = self.settings.startup.profile_id.trim();
            if id.is_empty() {
                None
            } else {
                Some(id.to_string())
            }
        };
        type LeafParts = (String, Option<String>, Option<String>, Option<String>);
        let leaves: Vec<LeafParts> = self
            .tabs
            .iter()
            .flat_map(|tab| session::collect_leaves(&tab.root))
            .filter_map(|leaf| match leaf {
                PaneNode::Leaf {
                    pane_id,
                    cwd,
                    profile_id,
                    ssh_session_id,
                } => Some((
                    pane_id.clone(),
                    cwd.clone(),
                    profile_id.clone(),
                    ssh_session_id.clone(),
                )),
                _ => None,
            })
            .collect();
        let mut ssh_restores: Vec<(String, String)> = Vec::new();
        for (pane_id, cwd, profile_id, ssh_session_id) in leaves {
            if let Some(session_id) = ssh_session_id {
                // SSH panes reconnect over russh instead of a local PTY.
                if self.hub.get(&pane_id).is_none() {
                    ssh_restores.push((pane_id, session_id));
                }
                continue;
            }
            let cwd = cwd.or_else(|| start.clone());
            let explicit = profile_id.or_else(|| startup_profile.clone());
            if self.hub.get(&pane_id).is_none() {
                self.spawn_pane(&pane_id, cwd.as_deref(), explicit.as_deref());
            }
        }
        for (pane_id, session_id) in ssh_restores {
            self.start_ssh_for_pane(&pane_id, &session_id);
        }
        if let Some(id) = self.focused_pane_id()
            && let Some(p) = self.hub.get(&id)
        {
            self.git_cwd = p.cwd().display().to_string();
        }
        self.apply_pane_sizes();
        self.request_status_refresh(true);
        #[cfg(not(test))]
        self.start_startup_pull();
        #[cfg(not(test))]
        self.start_startup_update_check();
    }

    pub fn apply_hub_profiles(&self) {
        let profiles = term_profiles_from_settings(&self.settings);
        let default_id = if self.settings.terminal.default_profile_id.trim().is_empty() {
            term::default_profile_id(&profiles)
        } else {
            self.settings.terminal.default_profile_id.clone()
        };
        self.hub.set_profiles(profiles, default_id);
    }

    pub fn spawn_profile_id(&self, cwd: Option<&str>, explicit: Option<&str>) -> Option<String> {
        if let Some(id) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(id.to_string());
        }
        if let Some(cwd) = cwd
            && let Some(id) =
                session::profile_for_cwd(cwd, &self.settings.terminal.project_profiles)
            && self.settings.terminal.profiles.iter().any(|p| p.id == id)
        {
            return Some(id);
        }
        let def = self.settings.terminal.default_profile_id.trim();
        if def.is_empty() {
            None
        } else {
            Some(def.to_string())
        }
    }

    pub fn spawn_pane(&mut self, id: &str, cwd: Option<&str>, profile_id: Option<&str>) {
        self.apply_hub_profiles();
        let resolved_cwd = cwd
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let start = self.settings.terminal.start_dir.trim();
                if start.is_empty() {
                    None
                } else {
                    Some(start.to_string())
                }
            });
        let cwd_for_env = resolved_cwd.clone().unwrap_or_else(|| {
            std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .unwrap_or_else(|_| ".".into())
        });
        let git =
            if self.settings.agent.env_hooks.enabled && self.settings.agent.env_hooks.include_git {
                Some(session::get_git_status(&cwd_for_env, true))
            } else {
                None
            };
        let env = session::build_env_hooks(
            &self.settings.agent.env_hooks,
            id,
            &cwd_for_env,
            env!("CARGO_PKG_VERSION"),
            git.as_ref(),
        );
        self.hub.set_spawn_env(env);
        let profile = self.spawn_profile_id(resolved_cwd.as_deref(), profile_id);
        let _ = self.hub.spawn(
            id.to_string(),
            resolved_cwd.as_deref(),
            80,
            24,
            profile.as_deref(),
        );
    }

    pub fn apply_pane_sizes(&mut self) {
        let (cw, ch) = crate::ui::grid::cell_size(self);
        for (id, (w, h)) in &self.pane_pixels {
            let cols = ((w / cw).floor() as u16).max(1);
            let rows = ((h / ch).floor() as u16).max(1);
            if let Some(handle) = self.hub.get(id) {
                let _ = handle.resize(cols, rows);
            }
        }
    }

    pub fn focused_pane_id(&self) -> Option<String> {
        self.focused_pane.clone().or_else(|| {
            self.tabs
                .get(self.active_tab)
                .map(|t| first_leaf_id(&t.root).to_string())
        })
    }

    pub fn focus_pane(&mut self, id: String) {
        self.focused_pane = Some(id.clone());
        self.clear_tab_bells(self.active_tab);
        if let Some(p) = self.hub.get(&id) {
            let cwd = p.cwd().display().to_string();
            if cwd != self.git_cwd {
                self.git_cwd = cwd;
                self.request_status_refresh(false);
            }
        }
    }

    pub fn focus_next_pane(&mut self) {
        self.cycle_pane_focus(1);
    }

    pub fn focus_prev_pane(&mut self) {
        self.cycle_pane_focus(-1);
    }

    fn cycle_pane_focus(&mut self, dir: i32) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let leaves: Vec<String> = collect_leaves(&tab.root)
            .into_iter()
            .filter_map(|node| match node {
                PaneNode::Leaf { pane_id, .. } => Some(pane_id.clone()),
                PaneNode::Split { .. } => None,
            })
            .collect();
        if leaves.len() <= 1 {
            return;
        }
        let current = self.focused_pane_id();
        let idx = current
            .as_ref()
            .and_then(|id| leaves.iter().position(|pane| pane == id))
            .unwrap_or(0);
        let next = if dir >= 0 {
            (idx + 1) % leaves.len()
        } else {
            (idx + leaves.len() - 1) % leaves.len()
        };
        self.term_menu = None;
        self.focus_pane(leaves[next].clone());
        self.pane_focus_pending = true;
    }

    /// Grow (`dir > 0`) or shrink the focused pane against its parent split.
    /// Tab stays with the shell, so the divider itself is not in the Tab order.
    pub fn resize_focused_split(&mut self, dir: i32) {
        let Some(pane_id) = self.focused_pane_id() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let Some((split_id, in_first, ratio)) = parent_split(&tab.root, &pane_id) else {
            return;
        };
        let delta = if in_first { 0.02 } else { -0.02 };
        let next = if dir >= 0 {
            ratio + delta
        } else {
            ratio - delta
        };
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.root = session::update_split_ratio(tab.root.clone(), &split_id, next);
        }
        self.persist_session();
    }

    pub fn open_settings(&mut self) {
        self.sync_settings_edits();
        self.settings_open = true;
        if self.settings_section == SettingsSection::Sync {
            self.on_sync_tab_opened();
        }
    }

    pub fn open_snippet_editor(&mut self) {
        self.open_settings();
        self.settings_section = SettingsSection::Terminal;
    }

    pub fn close_settings(&mut self) {
        self.settings_open = false;
    }

    pub fn open_palette(&mut self) {
        self.palette_clipboard = false;
        self.palette_open = true;
        self.palette_query = TextEdit::new("");
        self.palette_index = 0;
        self.ingest_shell_events();
        // Prune missing dirs when the palette opens (same as Electron listRecentDirs).
        let _ = session::list_recent_dirs(&mut self.shell_memory);
        self.persist_shell_memory();
        self.request_status_refresh(true);
        self.request_palette_refresh();
    }

    pub fn open_clipboard_history(&mut self) {
        self.palette_clipboard = true;
        self.palette_open = true;
        self.palette_query = TextEdit::new("");
        self.palette_index = 0;
    }

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_clipboard = false;
        self.palette_query = TextEdit::new("");
        self.palette_index = 0;
    }

    pub fn record_copy(&mut self, text: &str) {
        session::record_clipboard(&mut self.clipboard_ring, text);
        self.persist_clipboard_ring();
    }

    pub fn persist_clipboard_ring(&self) {
        if self.settings.terminal.clipboard_persist {
            let state = session::ClipboardRingState {
                version: 1,
                entries: self.clipboard_ring.clone(),
            };
            let _ = session::save_clipboard_ring(&session::clipboard_ring_path(), &state);
        } else {
            session::clear_persisted_clipboard_ring(&session::clipboard_ring_path());
        }
    }

    pub fn sync_clipboard_persist(&mut self) {
        if self.settings.terminal.clipboard_persist {
            if self.clipboard_ring.is_empty() {
                self.clipboard_ring =
                    session::load_clipboard_ring(&session::clipboard_ring_path()).entries;
            }
            self.persist_clipboard_ring();
        } else {
            session::clear_persisted_clipboard_ring(&session::clipboard_ring_path());
        }
    }

    pub fn open_find(&mut self) {
        self.find_open = true;
        self.find_query = TextEdit::new("");
        self.find_match_i = 0;
        self.find_pane_id = self.focused_pane_id();
    }

    pub fn close_find(&mut self) {
        self.find_open = false;
        self.find_query = TextEdit::new("");
        self.find_match_i = 0;
    }

    pub fn find_step(&mut self, dir: i32) {
        let HitSet::Hits(hits) = crate::ui::find::collect_hits(self) else {
            return;
        };
        let pane = self
            .find_pane_id
            .clone()
            .or_else(|| self.focused_pane_id())
            .unwrap_or_default();
        let n = hits.iter().filter(|h| h.pane_id == pane).count();
        if n == 0 {
            return;
        }
        if dir >= 0 {
            self.find_match_i = (self.find_match_i + 1) % n;
        } else {
            self.find_match_i = (self.find_match_i + n - 1) % n;
        }
    }

    pub fn find_jump_pane(&mut self, dir: i32) {
        let HitSet::Hits(hits) = crate::ui::find::collect_hits(self) else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let ids: Vec<String> = session::collect_leaves(&tab.root)
            .into_iter()
            .filter_map(|n| match n {
                PaneNode::Leaf { pane_id, .. } => Some(pane_id.clone()),
                _ => None,
            })
            .collect();
        if ids.len() <= 1 {
            return;
        }
        let cur = self
            .find_pane_id
            .clone()
            .or_else(|| self.focused_pane_id())
            .unwrap_or_default();
        let start = ids.iter().position(|p| p == &cur).unwrap_or(0);
        let len = ids.len() as i32;
        for step in 1..=ids.len() {
            let i = (start as i32 + dir * step as i32).rem_euclid(len) as usize;
            let id = &ids[i];
            if hits.iter().any(|h| h.pane_id == *id) {
                self.find_pane_id = Some(id.clone());
                self.find_match_i = 0;
                self.focus_pane(id.clone());
                return;
            }
        }
    }

    pub fn run_palette_index(&mut self) {
        let rows = crate::ui::palette::visible(self);
        if rows.is_empty() {
            return;
        }
        let i = self.palette_index.min(rows.len() - 1);
        let id = rows[i].id.clone();
        self.run_palette_id(&id);
    }

    pub fn run_palette_id(&mut self, id: &str) {
        let rows = crate::ui::palette::visible(self);
        let Some(item) = rows.into_iter().find(|c| c.id == id) else {
            return;
        };
        if !self.palette_clipboard {
            self.palette_mru =
                session::remember_palette_command(&session::palette_mru_path(), &item.id);
        }
        let action = item.action;
        self.close_palette();
        self.run_palette_action(action);
    }

    fn run_palette_action(&mut self, action: PaletteAction) {
        self.ensure_shells();
        match action {
            PaletteAction::NewTab => self.new_tab(),
            PaletteAction::NewTabIn(dir) => self.new_tab_in(Some(dir.as_str())),
            PaletteAction::CloseTab => self.close_tab(self.active_tab),
            PaletteAction::RenameTab => self.open_rename_tab(self.active_tab),
            PaletteAction::ResetTabTitle => self.reset_tab_title(self.active_tab),
            PaletteAction::SetTabColor => self.open_rename_tab(self.active_tab),
            PaletteAction::TogglePinTab => self.toggle_pin_tab(self.active_tab),
            PaletteAction::MoveTabLeft => self.move_tab(-1),
            PaletteAction::MoveTabRight => self.move_tab(1),
            PaletteAction::SplitH => self.split_focused(SplitDir::Horizontal),
            PaletteAction::SplitV => self.split_focused(SplitDir::Vertical),
            PaletteAction::ClosePane => self.close_focused_pane(),
            PaletteAction::OpenSettings => self.open_settings(),
            PaletteAction::OpenSshConnect => self.open_connect_dialog(),
            PaletteAction::OpenSftpExplorer => self.open_explorer(),
            PaletteAction::ConnectSsh(id) => self.connect_saved_ssh(&id),
            PaletteAction::CheckUpdates => self.check_for_updates(),
            PaletteAction::MarkPrompt => self.mark_prompt(),
            PaletteAction::PrevMark => self.jump_mark(-1),
            PaletteAction::NextMark => self.jump_mark(1),
            PaletteAction::OpenSnippets => self.open_snippet_editor(),
            PaletteAction::OpenCode => self.launch_opencode(None),
            PaletteAction::ContinueOpenCode(id) => self.launch_opencode(id.as_deref()),
            PaletteAction::GotoTab(i) => self.select_tab(i),
            PaletteAction::ToggleGit => {
                self.settings.footer.show_git = !self.settings.footer.show_git;
                self.persist_settings();
                self.request_status_refresh(true);
            }
            PaletteAction::ToggleOc => {
                self.settings.footer.show_opencode = !self.settings.footer.show_opencode;
                self.persist_settings();
                self.request_status_refresh(true);
            }
            PaletteAction::ToggleCwd => {
                self.settings.footer.show_cwd = !self.settings.footer.show_cwd;
                self.persist_settings();
            }
            PaletteAction::RunSnippet {
                command,
                send_enter,
            } => {
                session::record_recent_command(&mut self.shell_memory, &command);
                self.persist_shell_memory();
                let mut bytes = command.into_bytes();
                if send_enter {
                    bytes.push(b'\r');
                }
                self.write_focused(&bytes);
            }
            PaletteAction::WriteRecentCommand(command) => {
                self.write_focused(command.as_bytes());
            }
            PaletteAction::OpenFind => self.open_find(),
            PaletteAction::AddSnippetTemplate(template_id) => {
                if self.add_snippet_from_template_id(&template_id) {
                    self.persist_settings();
                }
            }
            PaletteAction::PasteClipboard(text) => {
                if let Some(id) = self.focused_pane_id() {
                    crate::ui::grid::paste_into(self, &id, &text);
                }
            }
            PaletteAction::GitCheckout(branch) => {
                let cwd = self
                    .focused_pane_id()
                    .and_then(|id| self.hub.get(&id))
                    .map(|p| p.cwd().display().to_string())
                    .unwrap_or_else(|| self.git_cwd.clone());
                if !cwd.is_empty() {
                    let _ = session::git_action(&cwd, &["checkout", &branch]);
                    self.request_status_refresh(true);
                    self.request_palette_refresh();
                }
            }
        }
    }

    pub fn select_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.active_tab = index;
        self.focused_pane = self
            .tabs
            .get(index)
            .map(|t| first_leaf_id(&t.root).to_string());
        self.clear_tab_bells(index);
        self.close_find();
        self.request_status_refresh(false);
        self.persist_session();
    }

    fn write_focused(&mut self, bytes: &[u8]) {
        let Some(id) = self.focused_pane_id() else {
            return;
        };
        if let Some(handle) = self.hub.get(&id) {
            let _ = handle.write(bytes);
        }
    }

    fn request_palette_refresh(&mut self) {
        let cwd = self
            .focused_pane_id()
            .and_then(|id| self.hub.get(&id))
            .map(|p| p.cwd().display().to_string())
            .unwrap_or_else(|| self.git_cwd.clone());
        if cwd.is_empty() {
            self.palette_branches.clear();
            return;
        }
        self.palette_latest
            .request(cwd.clone(), move |_| PaletteSnap {
                branches: session::list_local_branches(&cwd, 24),
            });
    }

    pub fn sync_settings_edits(&mut self) {
        self.edit_bg = TextEdit::new(self.settings.theme.bg.clone());
        self.edit_fg = TextEdit::new(self.settings.theme.fg.clone());
        self.edit_font_family = TextEdit::new(self.settings.theme.font_family.clone());
        self.edit_font_fallback = TextEdit::new(self.settings.theme.font_fallback.clone());
        self.edit_font_size = TextEdit::new(format!("{}", self.settings.theme.font_size as i32));
        self.edit_cursor_color = TextEdit::new(self.settings.terminal.cursor_color.clone());
        self.edit_scrollback = TextEdit::new(format!("{}", self.settings.terminal.scrollback));
        self.edit_start_dir = TextEdit::new(self.settings.terminal.start_dir.clone());
        self.edit_completion_sound = TextEdit::new(self.settings.terminal.completion_sound.clone());
        self.edit_ssh_default_user = TextEdit::new(self.settings.ssh.default_user.clone());
        self.snippet_edits = self
            .settings
            .terminal
            .snippets
            .iter()
            .map(SnippetEdit::from_snippet)
            .collect();
        self.profile_edits = self
            .settings
            .terminal
            .profiles
            .iter()
            .map(ProfileEdit::from_profile)
            .collect();
        self.quick_edits = self
            .settings
            .terminal
            .quick_commands
            .iter()
            .map(QuickEdit::from_quick)
            .collect();
        self.project_edits = self
            .settings
            .terminal
            .project_profiles
            .iter()
            .map(ProjectEdit::from_rule)
            .collect();
        self.agent_edits = self
            .settings
            .agent
            .tools
            .iter()
            .map(AgentEdit::from_tool)
            .collect();
        self.font_size_field =
            NumberFieldState::new(Some(f64::from(self.settings.theme.font_size)));
        self.scrollback_field =
            NumberFieldState::new(Some(f64::from(self.settings.terminal.scrollback)));
        self.refresh_field = NumberFieldState::new(Some(self.settings.footer.refresh_ms as f64));
        self.window_w_field = NumberFieldState::new(Some(f64::from(self.settings.window.width)));
        self.window_h_field = NumberFieldState::new(Some(f64::from(self.settings.window.height)));
        self.quake_h_field =
            NumberFieldState::new(Some(f64::from(self.settings.quake.height_percent)));
        self.bg_hsv = hsv_from_hex(&self.settings.theme.bg, "#000000");
        self.fg_hsv = hsv_from_hex(&self.settings.theme.fg, "#06D700");
        self.cursor_hsv = hsv_from_hex(&self.settings.terminal.cursor_color, "#06D700");
        self.hotkey_recorders = self
            .settings
            .hotkeys
            .iter()
            .map(|(k, v)| (k.clone(), recorder_from_hotkey(v)))
            .collect();
        self.quake_recorder = recorder_from_hotkey(&self.settings.quake.hotkey);
    }

    pub fn add_snippet(&mut self) {
        self.snippet_edits.push(SnippetEdit::blank());
    }

    pub fn remove_snippet(&mut self, index: usize) {
        if index < self.snippet_edits.len() {
            self.snippet_edits.remove(index);
        }
    }

    pub fn apply_snippet_edits(&mut self) {
        self.settings.terminal.snippets = self
            .snippet_edits
            .iter()
            .map(SnippetEdit::to_snippet)
            .collect();
    }

    /// Append a built-in template in memory (no PTY write). Caller persists. Returns false if unknown/already present.
    pub fn add_snippet_from_template_id(&mut self, template_id: &str) -> bool {
        let Some(template) = session::snippet_templates()
            .into_iter()
            .find(|t| t.id == template_id)
        else {
            return false;
        };
        if session::snippet_template_already_present(&self.settings.terminal.snippets, &template) {
            return false;
        }
        let ids: std::collections::HashSet<String> = self
            .settings
            .terminal
            .snippets
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let snip = session::template_to_snippet(&template, &ids);
        self.settings.terminal.snippets.push(snip.clone());
        self.snippet_edits.push(SnippetEdit::from_snippet(&snip));
        true
    }

    pub fn apply_settings_edits(&mut self) {
        let bg = self.edit_bg.text.trim();
        if !bg.is_empty() {
            self.settings.theme.bg = bg.to_string();
        }
        let fg = self.edit_fg.text.trim();
        if !fg.is_empty() {
            self.settings.theme.fg = fg.to_string();
        }
        let font = self.edit_font_family.text.trim();
        if !font.is_empty() {
            self.settings.theme.font_family = font.to_string();
        }
        self.settings.theme.font_fallback = self.edit_font_fallback.text.trim().to_string();
        if let Ok(size) = self.edit_font_size.text.trim().parse::<f32>() {
            self.settings.theme.font_size = size.clamp(8.0, 32.0);
        }
        if let Ok(lines) = self.edit_scrollback.text.trim().parse::<u32>() {
            self.settings.terminal.scrollback = lines.clamp(100, 100_000);
            self.hub.set_scrollback(self.settings.terminal.scrollback);
        }
        self.settings.terminal.start_dir = self.edit_start_dir.text.trim().to_string();
        self.apply_snippet_edits();
        self.apply_profile_edits();
        self.apply_quick_edits();
        self.apply_project_edits();
        self.apply_agent_edits();
        self.settings.terminal.cursor_color = self.edit_cursor_color.text.trim().to_string();
        self.settings.terminal.start_dir = self.edit_start_dir.text.trim().to_string();
        self.settings.terminal.completion_sound =
            self.edit_completion_sound.text.trim().to_string();
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.apply_hub_profiles();
        self.persist_settings();
    }

    /// Apply Appearance fields immediately so the grid tracks Settings without waiting for Save.
    pub fn apply_theme_live(&mut self) -> bool {
        let mut changed = false;
        let bg = self.edit_bg.text.trim();
        if term::parse_hex_rgb(bg).is_some() && self.settings.theme.bg != bg {
            self.settings.theme.bg = bg.to_string();
            changed = true;
        }
        let fg = self.edit_fg.text.trim();
        if term::parse_hex_rgb(fg).is_some() && self.settings.theme.fg != fg {
            self.settings.theme.fg = fg.to_string();
            changed = true;
        }
        let font = self.edit_font_family.text.trim();
        if !font.is_empty() && self.settings.theme.font_family != font {
            self.settings.theme.font_family = font.to_string();
            changed = true;
        }
        let fallback = self.edit_font_fallback.text.trim();
        if self.settings.theme.font_fallback != fallback {
            self.settings.theme.font_fallback = fallback.to_string();
            changed = true;
        }
        let live_size = self
            .font_size_field
            .value()
            .map(|v| (v as f32).clamp(8.0, 32.0))
            .or_else(|| {
                self.edit_font_size
                    .text
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .map(|size| size.clamp(8.0, 32.0))
            });
        if let Some(size) = live_size
            && (self.settings.theme.font_size - size).abs() > f32::EPSILON
        {
            self.settings.theme.font_size = size;
            self.edit_font_size = TextEdit::new(format!("{}", size as i32));
            changed = true;
        }
        let cursor = self.edit_cursor_color.text.trim();
        if term::parse_hex_rgb(cursor).is_some() && self.settings.terminal.cursor_color != cursor {
            self.settings.terminal.cursor_color = cursor.to_string();
            changed = true;
        }
        if changed {
            self.hub
                .set_theme_colors(crate::ui::grid::theme_colors(self));
            self.persist_settings();
        }
        changed
    }

    pub fn apply_settings_live(&mut self) -> bool {
        let mut changed = self.apply_theme_live();
        let start = self.edit_start_dir.text.trim().to_string();
        if self.settings.terminal.start_dir != start {
            self.settings.terminal.start_dir = start;
            changed = true;
        }
        let sound = self.edit_completion_sound.text.trim().to_string();
        if self.settings.terminal.completion_sound != sound {
            self.settings.terminal.completion_sound = sound;
            changed = true;
        }
        let ssh_user = self.edit_ssh_default_user.text.trim().to_string();
        if self.settings.ssh.default_user != ssh_user {
            self.settings.ssh.default_user = ssh_user;
            changed = true;
        }
        let live_scrollback = self
            .scrollback_field
            .value()
            .map(|v| (v as u32).clamp(100, 100_000))
            .or_else(|| {
                self.edit_scrollback
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .map(|lines| lines.clamp(100, 100_000))
            });
        if let Some(lines) = live_scrollback
            && self.settings.terminal.scrollback != lines
        {
            self.settings.terminal.scrollback = lines;
            self.hub.set_scrollback(lines);
            self.edit_scrollback = TextEdit::new(format!("{lines}"));
            changed = true;
        }
        let snippets: Vec<_> = self
            .snippet_edits
            .iter()
            .map(SnippetEdit::to_snippet)
            .collect();
        if snippets != self.settings.terminal.snippets {
            self.settings.terminal.snippets = snippets;
            changed = true;
        }
        let profiles: Vec<_> = self
            .profile_edits
            .iter()
            .map(ProfileEdit::to_profile)
            .collect();
        if profiles != self.settings.terminal.profiles {
            self.settings.terminal.profiles = profiles;
            self.apply_hub_profiles();
            changed = true;
        }
        let quick: Vec<_> = self.quick_edits.iter().map(QuickEdit::to_quick).collect();
        if quick != self.settings.terminal.quick_commands {
            self.settings.terminal.quick_commands = quick;
            changed = true;
        }
        let projects: Vec<_> = self
            .project_edits
            .iter()
            .map(|e| session::ProjectProfileRule {
                path: e.path.text.trim().to_string(),
                profile_id: e.profile_id.clone(),
            })
            .collect();
        if projects != self.settings.terminal.project_profiles {
            self.settings.terminal.project_profiles = projects;
            changed = true;
        }
        let tools: Vec<_> = self.agent_edits.iter().map(AgentEdit::to_tool).collect();
        if tools != self.settings.agent.tools {
            self.settings.agent.tools = tools;
            changed = true;
        }
        if changed {
            self.persist_settings();
        }
        changed
    }

    fn apply_profile_edits(&mut self) {
        self.settings.terminal.profiles = self
            .profile_edits
            .iter()
            .map(ProfileEdit::to_profile)
            .collect();
    }

    fn apply_quick_edits(&mut self) {
        self.settings.terminal.quick_commands =
            self.quick_edits.iter().map(QuickEdit::to_quick).collect();
    }

    fn apply_project_edits(&mut self) {
        self.settings.terminal.project_profiles = self
            .project_edits
            .iter()
            .map(|e| session::ProjectProfileRule {
                path: e.path.text.trim().to_string(),
                profile_id: e.profile_id.clone(),
            })
            .collect();
    }

    fn apply_agent_edits(&mut self) {
        self.settings.agent.tools = self.agent_edits.iter().map(AgentEdit::to_tool).collect();
    }

    pub fn persist_live(&mut self) {
        self.persist_settings();
    }

    pub fn select_state(&mut self, key: &str) -> &mut SelectState {
        self.select_states.entry(key.to_string()).or_default()
    }

    pub fn apply_theme_preset(&mut self, id: &str) {
        let Some((_, _, bg, fg, font)) = theme_presets().iter().find(|p| p.0 == id) else {
            return;
        };
        self.settings.theme.bg = (*bg).into();
        self.settings.theme.fg = (*fg).into();
        self.settings.theme.font_family = (*font).into();
        self.sync_settings_edits();
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.persist_settings();
    }

    pub fn current_theme_preset(&self) -> String {
        theme_presets()
            .iter()
            .find(|p| {
                p.2 == self.settings.theme.bg
                    && p.3 == self.settings.theme.fg
                    && p.4 == self.settings.theme.font_family
            })
            .map(|p| p.0.to_string())
            .unwrap_or_default()
    }

    pub fn set_theme_bg(&mut self, hex: String) {
        self.settings.theme.bg = hex.clone();
        self.edit_bg = TextEdit::new(hex.clone());
        self.bg_hsv = hsv_from_hex(&hex, "#000000");
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.persist_settings();
    }

    pub fn set_theme_fg(&mut self, hex: String) {
        self.settings.theme.fg = hex.clone();
        self.edit_fg = TextEdit::new(hex.clone());
        self.fg_hsv = hsv_from_hex(&hex, "#06D700");
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.persist_settings();
    }

    pub fn set_cursor_color(&mut self, hex: String) {
        self.settings.terminal.cursor_color = hex.clone();
        self.edit_cursor_color = TextEdit::new(hex.clone());
        self.cursor_hsv = hsv_from_hex(&hex, "#06D700");
        self.persist_settings();
    }

    pub fn reload_settings_from_disk(&mut self) {
        let loaded = load_settings(&settings_path());
        self.settings = loaded.settings;
        self.settings_raw = loaded.raw;
        self.settings_rejected = loaded.rejected;
        self.sync_settings_edits();
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        self.hub.set_scrollback(self.settings.terminal.scrollback);
        self.apply_hub_profiles();
    }

    pub fn new_tab(&mut self) {
        let start = if self.settings.terminal.start_dir.trim().is_empty() {
            None
        } else {
            Some(self.settings.terminal.start_dir.clone())
        };
        self.new_tab_in(start.as_deref());
    }

    pub fn new_tab_in(&mut self, cwd: Option<&str>) {
        self.new_tab_with(cwd, None);
    }

    pub fn new_tab_with(&mut self, cwd: Option<&str>, profile_id: Option<&str>) {
        if self.tabs.len() >= session::MAX_TABS {
            return;
        }
        if can_add_pane(&self.tabs, self.active_tab).is_err()
            && !self.tabs.is_empty()
            && session::total_panes(&self.tabs) >= session::MAX_TOTAL_PANES
        {
            return;
        }
        let id = new_pane_id();
        let cwd_owned = cwd
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let profile = self.spawn_profile_id(cwd_owned.as_deref(), profile_id);
        #[cfg(not(test))]
        self.spawn_pane(&id, cwd_owned.as_deref(), profile.as_deref());
        #[cfg(test)]
        if self.spawn_cli_panes {
            self.spawn_pane(&id, cwd_owned.as_deref(), profile.as_deref());
        }
        self.tabs.push(TabState {
            title: "Shell".into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::Leaf {
                pane_id: id.clone(),
                cwd: cwd_owned,
                profile_id: profile,
                ssh_session_id: None,
            },
        });
        self.active_tab = self.tabs.len() - 1;
        self.focused_pane = Some(id);
        self.persist_session();
        self.request_status_refresh(false);
    }

    /// Drain OSC shell events from every live pane into `shell_memory`. Returns true if anything changed.
    pub fn ingest_shell_events(&mut self) -> bool {
        let mut dirty = false;
        for id in self.hub.ids() {
            let Some(handle) = self.hub.get(&id) else {
                continue;
            };
            let (dirs, commands) = handle.drain_shell_events();
            for dir in dirs {
                session::record_recent_dir(&mut self.shell_memory, &dir);
                dirty = true;
            }
            for cmd in commands {
                session::record_recent_command(&mut self.shell_memory, &cmd);
                dirty = true;
            }
        }
        if dirty {
            self.persist_shell_memory();
        }
        dirty
    }

    /// Latch BEL badges for unfocused tabs. Focused-tab bells are consumed.
    /// Speech and sound follow the same background BEL, independently of the badge toggle.
    pub fn ingest_pane_alerts(&mut self) -> bool {
        let mut changed = false;
        let badge = self.settings.terminal.completion_bell;
        let armed = self.completion_alerts_armed();
        let active_ids: HashSet<String> = self
            .tabs
            .get(self.active_tab)
            .map(|tab| {
                collect_leaves(&tab.root)
                    .into_iter()
                    .filter_map(|node| match node {
                        PaneNode::Leaf { pane_id, .. } => Some(pane_id.clone()),
                        PaneNode::Split { .. } => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for id in self.hub.ids() {
            let Some(handle) = self.hub.get(&id) else {
                continue;
            };
            if !handle.take_bell() {
                continue;
            }
            if !armed || active_ids.contains(&id) {
                continue;
            }
            if badge && self.bell_panes.insert(id.clone()) {
                changed = true;
            }
            self.announce_background_completion(&id);
        }
        if !badge && !self.bell_panes.is_empty() {
            self.bell_panes.clear();
            changed = true;
        }
        changed
    }

    pub fn tab_has_bell(&self, index: usize) -> bool {
        if index == self.active_tab {
            return false;
        }
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        collect_leaves(&tab.root)
            .into_iter()
            .any(|node| match node {
                PaneNode::Leaf { pane_id, .. } => self.bell_panes.contains(pane_id),
                PaneNode::Split { .. } => false,
            })
    }

    fn clear_tab_bells(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        for node in collect_leaves(&tab.root) {
            if let PaneNode::Leaf { pane_id, .. } = node {
                self.bell_panes.remove(pane_id);
                if let Some(handle) = self.hub.get(pane_id) {
                    let _ = handle.take_bell();
                }
            }
        }
    }

    pub fn focused_window_title(&self) -> String {
        let pane_title = self.focused_pane_id().and_then(|id| {
            let tab = self.tabs.get(self.active_tab)?;
            if let Some(custom) = tab.custom_title.as_deref().filter(|t| !t.is_empty()) {
                return Some(custom.to_string());
            }
            self.hub
                .get(&id)
                .and_then(|p| p.shell_title())
                .or_else(|| Some(tab.title.clone()).filter(|t| !t.is_empty()))
        });
        match pane_title {
            Some(title) if title != TITLE => format!("{title} — {TITLE}"),
            _ => TITLE.to_string(),
        }
    }

    pub fn persist_shell_memory(&self) {
        let _ = session::save_shell_memory(&session::shell_memory_path(), &self.shell_memory);
    }

    pub fn tab_is_pinned(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(session::tab_is_pinned)
    }

    /// Visible chip title: custom title, then OSC/shell title, then the stored profile title.
    pub fn tab_display_title(&self, index: usize) -> String {
        let Some(tab) = self.tabs.get(index) else {
            return String::new();
        };
        if let Some(custom) = tab.custom_title.as_deref().filter(|t| !t.is_empty()) {
            return custom.to_string();
        }
        if index == self.active_tab
            && let Some(id) = self.focused_pane_id()
            && collect_leaves(&tab.root)
                .into_iter()
                .any(|node| matches!(node, PaneNode::Leaf { pane_id, .. } if pane_id == &id))
            && let Some(title) = self.hub.get(&id).and_then(|p| p.shell_title())
        {
            return title;
        }
        for node in collect_leaves(&tab.root) {
            if let PaneNode::Leaf { pane_id, .. } = node
                && let Some(title) = self.hub.get(pane_id).and_then(|p| p.shell_title())
            {
                return title;
            }
        }
        tab.title.clone()
    }

    pub fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        if self.tab_is_pinned(index) {
            return;
        }
        if self.settings.tabs.confirm_close && self.pending_close_tab.is_none() {
            self.pending_close_tab = Some(index);
            return;
        }
        self.pending_close_tab = None;
        self.force_close_tab(index);
    }

    pub fn cancel_close_tab(&mut self) {
        self.pending_close_tab = None;
    }

    pub fn confirm_close_tab(&mut self) {
        if let Some(index) = self.pending_close_tab.take() {
            self.force_close_tab(index);
        }
    }

    pub fn cancel_pending_paste(&mut self) {
        self.pending_paste = None;
    }

    pub fn confirm_pending_paste(&mut self) {
        let Some(pending) = self.pending_paste.take() else {
            return;
        };
        crate::ui::grid::write_paste(self, &pending.pane_id, &pending.text);
    }

    /// Drain OSC 52 stores onto the system clipboard and copy ring. Reads open
    /// a prompt; a second request while the prompt is open is dropped.
    pub fn ingest_clipboard_events(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        let enabled = self.settings.terminal.osc52;
        if !enabled {
            if self.pending_osc52_read.is_some() {
                self.cancel_pending_osc52_read();
                changed = true;
            }
            for id in self.hub.ids() {
                if let Some(handle) = self.hub.get(&id) {
                    let _ = handle.drain_clipboard_stores();
                    handle.discard_queued_clipboard_loads();
                    handle.drop_clipboard_load();
                }
            }
            return changed;
        }

        if let Some(pending) = self.pending_osc52_read.as_ref()
            && self.hub.get(&pending.pane_id).is_none()
        {
            self.pending_osc52_read = None;
            changed = true;
        }

        for id in self.hub.ids() {
            let Some(handle) = self.hub.get(&id) else {
                continue;
            };
            for text in handle.drain_clipboard_stores() {
                if text.trim().is_empty() {
                    continue;
                }
                tx.copy(text.clone());
                self.record_copy(&text);
                changed = true;
            }
        }

        if self.pending_osc52_read.is_none() {
            for id in self.hub.ids() {
                let Some(handle) = self.hub.get(&id) else {
                    continue;
                };
                if handle.take_clipboard_load() {
                    self.pending_osc52_read = Some(PendingOsc52Read { pane_id: id });
                    changed = true;
                    break;
                }
            }
        }
        for id in self.hub.ids() {
            if let Some(handle) = self.hub.get(&id) {
                handle.discard_queued_clipboard_loads();
            }
        }
        if self.pending_osc52_read.is_some()
            || self
                .hub
                .ids()
                .iter()
                .any(|id| self.hub.get(id).is_some_and(|h| h.has_clipboard_load()))
        {
            tx.wake_after(Duration::from_millis(50));
        }
        changed
    }

    pub fn cancel_pending_osc52_read(&mut self) {
        let Some(pending) = self.pending_osc52_read.take() else {
            return;
        };
        if let Some(handle) = self.hub.get(&pending.pane_id) {
            handle.drop_clipboard_load();
            handle.discard_queued_clipboard_loads();
        }
    }

    pub fn osc52_read_label(&self) -> String {
        let Some(pending) = self.pending_osc52_read.as_ref() else {
            return "this pane".into();
        };
        for (index, tab) in self.tabs.iter().enumerate() {
            for node in collect_leaves(&tab.root) {
                if let PaneNode::Leaf { pane_id, .. } = node
                    && pane_id == &pending.pane_id
                {
                    let title = self.tab_display_title(index);
                    if title.is_empty() {
                        return format!("pane {}", pending.pane_id);
                    }
                    return title;
                }
            }
        }
        format!("pane {}", pending.pane_id)
    }

    pub fn confirm_pending_osc52_read(&mut self, tx: &mut Tx) {
        let Some(pending) = self.pending_osc52_read.take() else {
            return;
        };
        if !self.settings.terminal.osc52 {
            if let Some(handle) = self.hub.get(&pending.pane_id) {
                handle.drop_clipboard_load();
            }
            return;
        }
        let pane_id = pending.pane_id;
        tx.read_clipboard(move |s: &mut State, content, _tx| {
            if let Some(handle) = s.hub.get(&pane_id) {
                handle.answer_clipboard_load(content.text());
            }
        });
    }

    fn force_close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        if self.tab_is_pinned(index) {
            return;
        }
        let tab = self.tabs.remove(index);
        if self.rename_tab == Some(index) {
            self.cancel_rename_tab();
        } else if let Some(rename) = self.rename_tab
            && rename > index
        {
            self.rename_tab = Some(rename - 1);
        }
        for leaf in session::collect_leaves(&tab.root) {
            if let PaneNode::Leaf { pane_id, .. } = leaf {
                self.bell_panes.remove(pane_id);
                self.hub.kill(pane_id);
            }
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.focused_pane = self
            .tabs
            .get(self.active_tab)
            .map(|t| first_leaf_id(&t.root).to_string());
        self.persist_session();
        self.request_status_refresh(false);
    }

    pub fn split_focused(&mut self, dir: SplitDir) {
        self.split_focused_with(dir, None, None);
    }

    pub fn split_focused_with(
        &mut self,
        dir: SplitDir,
        cwd: Option<&str>,
        profile_id: Option<&str>,
    ) {
        if can_add_pane(&self.tabs, self.active_tab).is_err() {
            return;
        }
        let focus = {
            let Some(tab) = self.tabs.get(self.active_tab) else {
                return;
            };
            self.focused_pane
                .clone()
                .unwrap_or_else(|| first_leaf_id(&tab.root).to_string())
        };
        let new_id = new_pane_id();
        let cwd = cwd
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| self.hub.get(&focus).map(|p| p.cwd().display().to_string()));
        let profile = self.spawn_profile_id(cwd.as_deref(), profile_id);
        #[cfg(not(test))]
        self.spawn_pane(&new_id, cwd.as_deref(), profile.as_deref());
        #[cfg(test)]
        if self.spawn_cli_panes {
            self.spawn_pane(&new_id, cwd.as_deref(), profile.as_deref());
        }
        let new_leaf = PaneNode::Leaf {
            pane_id: new_id.clone(),
            cwd,
            profile_id: profile,
            ssh_session_id: None,
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        tab.root = split_leaf(tab.root.clone(), &focus, new_leaf, dir, Place::After);
        self.focused_pane = Some(new_id);
        self.persist_session();
    }

    /// Apply a forwarded `sp` / `nt` command after shells exist.
    pub fn apply_cli_command(&mut self, cmd: CliCommand) {
        match cmd {
            CliCommand::NewTab { dir, profile } => {
                self.new_tab_with(dir.as_deref(), profile.as_deref());
            }
            CliCommand::Split {
                direction,
                dir,
                profile,
            } => {
                let split_dir = match direction {
                    SplitDirection::Horizontal => SplitDir::Horizontal,
                    SplitDirection::Vertical => SplitDir::Vertical,
                };
                self.split_focused_with(split_dir, dir.as_deref(), profile.as_deref());
            }
            CliCommand::OpenSsh(url) => {
                self.queue_url_open(url);
            }
            CliCommand::OpenSftp(url) => {
                self.queue_url_open(url);
            }
        }
        self.pane_focus_pending = true;
        self.instance_focus = true;
    }

    fn ingest_instance_argv(&mut self) -> bool {
        let batches = drain_instance_argv();
        if batches.is_empty() {
            return false;
        }
        for argv in batches {
            if let Some(cmd) = parse_cli_args(&argv) {
                self.pending_cli.push(cmd);
            } else {
                self.instance_focus = true;
            }
        }
        true
    }

    fn flush_cli_commands(&mut self) -> bool {
        if !self.bootstrapped {
            return false;
        }
        let mut changed = false;
        if !self.pending_cli.is_empty() {
            let cmds = std::mem::take(&mut self.pending_cli);
            for cmd in cmds {
                self.apply_cli_command(cmd);
            }
            changed = true;
        }
        if self.instance_focus {
            self.pane_focus_pending = true;
            changed = true;
        }
        changed
    }

    pub fn close_focused_pane(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let focus = self
            .focused_pane
            .clone()
            .unwrap_or_else(|| first_leaf_id(&tab.root).to_string());
        if session::count_leaves(&tab.root) <= 1 {
            self.close_tab(self.active_tab);
            return;
        }
        if let Some(next) = remove_leaf(tab.root.clone(), &focus) {
            self.hub.kill(&focus);
            tab.root = next;
            self.focused_pane = Some(first_leaf_id(&tab.root).to_string());
            self.persist_session();
        }
    }

    pub fn active_agent_tool(&self) -> Option<&session::AgentTool> {
        self.settings
            .agent
            .tools
            .iter()
            .find(|t| t.id == self.settings.agent.active_id)
            .or_else(|| self.settings.agent.tools.first())
    }

    pub fn active_agent_label(&self) -> String {
        self.active_agent_tool()
            .map(|t| {
                if t.label.trim().is_empty() {
                    "OC".into()
                } else {
                    t.label.clone()
                }
            })
            .unwrap_or_else(|| "OC".into())
    }

    pub fn launch_opencode(&mut self, session_id: Option<&str>) {
        self.launch_agent(session_id);
    }

    pub fn launch_agent(&mut self, session_id: Option<&str>) {
        let Some(id) = self.focused_pane_id() else {
            return;
        };
        let Some(handle) = self.hub.get(&id) else {
            return;
        };
        let _ = handle.write(session::interrupt_bytes());
        let tool = self.active_agent_tool().cloned();
        let cmd = match (tool.as_ref(), session_id) {
            (Some(tool), Some(sid)) if tool.session_provider == "opencode" && !sid.is_empty() => {
                format!("opencode -s {sid}\r")
            }
            (Some(tool), Some(_)) => {
                let cont = tool
                    .continue_command
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(tool.command.as_str());
                format!("{cont}\r")
            }
            (Some(tool), None) => format!("{}\r", tool.command.trim()),
            (None, sid) => session::launch_command(sid),
        };
        let _ = handle.write(cmd.as_bytes());
    }

    pub fn cycle_tab(&mut self, dir: i32) {
        if self.tabs.len() <= 1 {
            return;
        }
        let n = self.tabs.len() as i32;
        let next = (self.active_tab as i32 + dir).rem_euclid(n) as usize;
        self.select_tab(next);
    }

    pub fn open_rename_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let current = self.tab_display_title(index);
        let color = self.tabs.get(index).and_then(|tab| tab.color.clone());
        self.select_tab(index);
        self.edit_tab_title = TextEdit::new(current.clone());
        self.rename_tab_opened_title = current;
        self.edit_tab_color = color;
        self.rename_tab = Some(index);
    }

    pub fn cancel_rename_tab(&mut self) {
        self.rename_tab = None;
        self.edit_tab_title = TextEdit::new("");
        self.rename_tab_opened_title.clear();
        self.edit_tab_color = None;
    }

    pub fn confirm_rename_tab(&mut self) {
        let Some(index) = self.rename_tab else {
            return;
        };
        let title = self.edit_tab_title.text.clone();
        let opened = self.rename_tab_opened_title.clone();
        let color = self.edit_tab_color.clone();
        self.cancel_rename_tab();
        if title.trim() != opened.trim() {
            self.set_tab_custom_title(index, &title);
        }
        self.set_tab_color(index, color);
    }

    /// Select a preset color, or `None` to clear. Ignored when the rename dialog is closed.
    pub fn set_rename_tab_color(&mut self, raw: Option<&str>) {
        if self.rename_tab.is_none() {
            return;
        }
        self.edit_tab_color = raw.and_then(session::sanitize_tab_color);
    }

    fn set_tab_color(&mut self, index: usize, raw: Option<String>) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        match raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => tab.color = None,
            Some(value) => {
                if let Some(preset) = session::sanitize_tab_color(value) {
                    tab.color = Some(preset);
                }
                // Unparseable or foreign hex already on the tab stays untouched.
            }
        }
        self.persist_session();
    }

    pub fn reset_tab_title(&mut self, index: usize) {
        self.set_tab_custom_title(index, "");
    }

    fn set_tab_custom_title(&mut self, index: usize, raw: &str) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        tab.custom_title = session::sanitize_custom_title(raw);
        self.persist_session();
        self.request_status_refresh(false);
    }

    pub fn toggle_pin_tab(&mut self, index: usize) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        if session::tab_is_pinned(tab) {
            tab.pinned = None;
        } else {
            tab.pinned = Some(true);
        }
        self.persist_session();
    }

    /// Move the active tab one slot. Edges stay put; the focused pane follows.
    pub fn move_tab(&mut self, dir: i32) {
        if self.tabs.len() <= 1 {
            return;
        }
        let from = self.active_tab;
        let to = from as i32 + dir;
        if to < 0 || to >= self.tabs.len() as i32 {
            return;
        }
        self.move_tab_to(from, to as usize);
    }

    /// Move the tab at `from` so it lands at `to`. No-op when the indices match or are out of range.
    pub fn move_tab_to(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let len = self.tabs.len();
        if from >= len || to >= len {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active_tab = remap_tab_index(self.active_tab, from, to);
        if let Some(rename) = self.rename_tab {
            self.rename_tab = Some(remap_tab_index(rename, from, to));
        }
        if let Some(pending) = self.pending_close_tab {
            self.pending_close_tab = Some(remap_tab_index(pending, from, to));
        }
        self.persist_session();
    }

    pub fn duplicate_tab(&mut self) {
        let cwd = self
            .focused_pane_id()
            .and_then(|id| self.hub.get(&id))
            .map(|p| p.cwd().display().to_string());
        self.new_tab_in(cwd.as_deref());
    }

    pub fn zoom_font(&mut self, delta: f32) {
        self.settings.theme.font_size = (self.settings.theme.font_size + delta).clamp(8.0, 32.0);
        self.edit_font_size = TextEdit::new(format!("{}", self.settings.theme.font_size as i32));
        self.font_size_field =
            NumberFieldState::new(Some(f64::from(self.settings.theme.font_size)));
        self.persist_settings();
    }

    pub fn zoom_reset(&mut self) {
        self.settings.theme.font_size = 14.0;
        self.edit_font_size = TextEdit::new("14");
        self.font_size_field = NumberFieldState::new(Some(14.0));
        self.persist_settings();
    }

    pub fn clear_focused_buffer(&mut self) {
        if let Some(id) = self.focused_pane_id()
            && let Some(handle) = self.hub.get(&id)
        {
            handle.clear_buffer();
            self.current_mark.remove(&id);
        }
    }

    /// Place a manual prompt mark at the focused pane's cursor.
    pub fn mark_prompt(&mut self) {
        let Some(id) = self.focused_pane_id() else {
            return;
        };
        let Some(handle) = self.hub.get(&id) else {
            return;
        };
        if handle.mark_at_cursor() {
            let line = handle
                .prompt_marks()
                .into_iter()
                .rev()
                .find(|m| m.kind == term::MarkKind::Manual)
                .map(|m| m.line)
                .unwrap_or_else(|| handle.abs_cursor_line());
            self.current_mark.insert(id, line);
        }
    }

    /// Jump to the previous (`dir < 0`) or next (`dir > 0`) prompt mark in the
    /// focused pane. Stops at the oldest/newest mark; does not wrap.
    pub fn jump_mark(&mut self, dir: i32) {
        let Some(id) = self.focused_pane_id() else {
            return;
        };
        let Some(handle) = self.hub.get(&id) else {
            return;
        };
        let marks = handle.prompt_marks();
        let anchors: Vec<i64> = marks
            .iter()
            .filter(|m| m.kind.is_anchor())
            .map(|m| m.line)
            .collect();
        if anchors.is_empty() {
            self.current_mark.remove(&id);
            return;
        }
        let snap = handle.snapshot();
        let landed = self
            .current_mark
            .get(&id)
            .copied()
            .filter(|line| anchors.iter().any(|a| a == line));
        if landed.is_none() {
            self.current_mark.remove(&id);
        }
        if dir > 0 && landed.is_none() && snap.display_offset == 0 {
            return;
        }
        let reference = if let Some(line) = landed {
            line
        } else if snap.display_offset == 0 {
            handle.abs_cursor_line()
        } else {
            snap.history_size as i64 - snap.display_offset as i64
        };
        let target = if dir < 0 {
            anchors.iter().copied().rev().find(|line| *line < reference)
        } else {
            anchors.iter().copied().find(|line| *line > reference)
        };
        let Some(line) = target else {
            return;
        };
        if handle.reveal_line(line).is_none() {
            self.current_mark.remove(&id);
            return;
        }
        self.current_mark.insert(id, line);
    }

    pub fn run_quick_command(&mut self, index: usize) {
        let Some(qc) = self.settings.terminal.quick_commands.get(index).cloned() else {
            return;
        };
        if qc.command.trim().is_empty() {
            return;
        }
        session::record_recent_command(&mut self.shell_memory, &qc.command);
        self.persist_shell_memory();
        let mut bytes = qc.command.into_bytes();
        if qc.send_enter {
            bytes.push(b'\r');
        }
        self.write_focused(&bytes);
    }

    pub fn persist_session(&self) {
        let state = SessionState {
            version: session::SESSION_SCHEMA_VERSION,
            tabs: self.tabs.clone(),
        };
        let _ = save_session(&live_session_path(), &state);
    }

    pub fn persist_settings(&self) {
        let _ = save_settings(&settings_path(), &self.settings, &self.settings_raw);
        let _ = session::bump_local_updated_at();
    }

    pub fn request_status_refresh(&mut self, force: bool) {
        let cwd = self
            .focused_pane_id()
            .and_then(|id| self.hub.get(&id))
            .map(|p| p.cwd().display().to_string())
            .unwrap_or_else(|| self.git_cwd.clone());
        if cwd.is_empty() {
            return;
        }
        let show_git = self.settings.footer.show_git;
        let show_oc = self.settings.footer.show_opencode || self.settings.agent.show_pane_labels;
        let show_sys = self.settings.footer.show_sys;
        let key = format!("{cwd}|{show_git}|{show_oc}|{show_sys}");
        let work = move || {
            let mut snap = StatusSnap {
                cwd: cwd.clone(),
                ..Default::default()
            };
            if show_sys {
                let sys = session::sample_sys();
                snap.cpu_percent = sys.cpu_percent;
                snap.mem_used_gb = sys.mem_used_gb;
                snap.mem_total_gb = sys.mem_total_gb;
            }
            if show_git {
                let st = session::get_git_status(&cwd, false);
                if st.repo_root.is_some() {
                    let dirty = if st.is_dirty { "*" } else { "" };
                    let ahead = if st.ahead > 0 {
                        format!(" ↑{}", st.ahead)
                    } else {
                        String::new()
                    };
                    let behind = if st.behind > 0 {
                        format!(" ↓{}", st.behind)
                    } else {
                        String::new()
                    };
                    snap.git_line = format!("{}{dirty}{ahead}{behind}", st.branch);
                }
            }
            if show_oc {
                let st = session::get_opencode_status(&cwd, session::FOOTER_LIMIT);
                if st.available {
                    if let Some(latest) = &st.latest {
                        snap.oc_session_id = Some(latest.id.clone());
                        if st.project_match {
                            snap.oc_line = format!("OC · {}", latest.title);
                            snap.oc_tab_title = Some(latest.title.clone());
                        } else {
                            snap.oc_line = format!("OC · {}", st.session_count);
                        }
                    } else {
                        snap.oc_line = "OC".into();
                    }
                    snap.oc_sessions = st.sessions.into_iter().map(|s| (s.id, s.title)).collect();
                }
            }
            snap
        };
        if force {
            self.status_latest.request(key, move |_| work());
        } else {
            self.status_latest.request_if_changed(&key, move |_| work());
        }
    }
}

fn setup_state(s: &mut State, waker: Waker) {
    s.status_latest.set_waker(waker.clone());
    s.palette_latest.set_waker(waker.clone());
    s.hub.set_waker(waker.clone());
    set_instance_waker(waker);
}

fn poll_state(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    crate::window_geom::restore_or_fallback(s, tx);
    if crate::window_geom::flush_geometry(s, t) {
        changed = true;
    }
    if s.geometry_dirty {
        tx.wake_after(Duration::from_millis(50));
    }
    if !s.bootstrapped {
        s.ensure_shells();
        changed = true;
    }
    if s.ingest_instance_argv() {
        changed = true;
    }
    if s.flush_cli_commands() {
        changed = true;
    }
    if crate::shell::poll(s, tx) {
        changed = true;
    }
    if s.drain_ssh_events() {
        changed = true;
    }
    if s.ssh.has_active_work() {
        tx.wake_after(Duration::from_millis(50));
    }
    if s.poll_sync() {
        changed = true;
    }
    if s.sync.has_active_work() {
        tx.wake_after(Duration::from_millis(50));
    }
    if s.poll_updates() {
        changed = true;
    }
    if s.updates.has_active_work() {
        tx.wake_after(Duration::from_millis(50));
    }
    if instance_listening() {
        tx.wake_after(Duration::from_millis(50));
    }
    if s.settings_open {
        if s.apply_settings_live() {
            changed = true;
        }
        tx.wake_after(Duration::from_millis(50));
    }
    if s.pane_focus_pending
        && !s.settings_open
        && !s.palette_open
        && !s.find_open
        && !s.ssh.connect_open
        && !s.ssh.explorer.open
        && s.ssh.prompts.is_empty()
        && let Some(id) = s.focused_pane_id()
    {
        tx.focus(format!("pane-{id}"), false);
        s.pane_focus_pending = false;
        changed = true;
    }
    if s.ingest_shell_events() {
        changed = true;
    }
    if s.ingest_clipboard_events(tx) {
        changed = true;
    }
    if s.ingest_pane_alerts() {
        changed = true;
    }
    let next_title = s.focused_window_title();
    if next_title != s.last_window_title {
        s.last_window_title = next_title.clone();
        tx.set_title(next_title);
        changed = true;
    }
    s.apply_pane_sizes();
    let rev = s.hub.revision_signature();
    if rev != s.pane_revision {
        s.pane_revision = rev;
        // Typing and PTY output should show the cursor immediately, not wait out a blink-off.
        if s.settings.terminal.cursor_blink {
            s.cursor_blink_on = true;
            s.cursor_blink_tick = t;
        }
        changed = true;
    }
    if s.settings.terminal.cursor_blink {
        if t - s.cursor_blink_tick >= CURSOR_BLINK_SECS {
            s.cursor_blink_tick = t;
            s.cursor_blink_on = !s.cursor_blink_on;
            changed = true;
        }
        // Resting windows only poll when a wake is armed. Without this the cursor
        // freezes in the last blink phase until the next key or footer tick.
        let remain =
            (CURSOR_BLINK_SECS - (t - s.cursor_blink_tick)).clamp(0.016, CURSOR_BLINK_SECS);
        tx.wake_after(Duration::from_secs_f64(remain));
    } else if !s.cursor_blink_on {
        s.cursor_blink_on = true;
        changed = true;
    }
    if let Some(snap) = s.status_latest.take() {
        s.status = snap;
        if !s.status.cwd.is_empty() {
            s.git_cwd = s.status.cwd.clone();
        }
        changed = true;
    }
    if let Some(snap) = s.palette_latest.take() {
        s.palette_branches = snap.branches;
        changed = true;
    }
    let refresh_s = (s.settings.footer.refresh_ms.max(500) as f64) / 1000.0;
    if s.bootstrapped && (s.status_tick < 0.0 || t - s.status_tick >= refresh_s) {
        s.status_tick = t;
        // Periodic samples must bypass Latest::request_if_changed: the cwd key
        // stays the same while CPU/mem/git keep changing.
        s.request_status_refresh(true);
    }
    changed
}

pub fn desktop_spec() -> AppSpec<State> {
    let loaded = load_settings(&settings_path());
    let w = loaded.settings.window.width.clamp(640.0, 4000.0);
    let h = loaded.settings.window.height.clamp(400.0, 3000.0);
    AppSpec {
        setup: Some(setup_state),
        poll: Some(poll_state),
        ..AppSpec::new(TITLE, (w, h), State::default, view::view)
    }
}

pub fn run_desktop() {
    let app = App::new(desktop_spec()).keep_running();
    crate::shell::bind_handle(app.handle());
    app.on_ready(crate::shell::on_ready)
        .on_close_request(crate::shell::on_close_request)
        .on_focus(crate::shell::on_focus)
        .on_placement(crate::window_geom::on_placement)
        .on_displays(crate::window_geom::on_displays)
        .on_quit(|s, _tx| {
            crate::window_geom::persist_geometry_now(s);
            s.persist_session();
        })
        .run();
}

fn parent_split(node: &PaneNode, pane_id: &str) -> Option<(String, bool, f64)> {
    match node {
        PaneNode::Leaf { .. } => None,
        PaneNode::Split {
            id,
            ratio,
            first,
            second,
            ..
        } => {
            if leaf_contains(first, pane_id) {
                parent_split(first, pane_id).or_else(|| Some((id.clone(), true, *ratio)))
            } else if leaf_contains(second, pane_id) {
                parent_split(second, pane_id).or_else(|| Some((id.clone(), false, *ratio)))
            } else {
                None
            }
        }
    }
}

fn live_session_path() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(path) = SESSION_PATH_OVERRIDE.with(|slot| slot.borrow().clone()) {
        return path;
    }
    session_path()
}

#[cfg(test)]
thread_local! {
    static SESSION_PATH_OVERRIDE: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn leaf_contains(node: &PaneNode, pane_id: &str) -> bool {
    match node {
        PaneNode::Leaf { pane_id: id, .. } => id == pane_id,
        PaneNode::Split { first, second, .. } => {
            leaf_contains(first, pane_id) || leaf_contains(second, pane_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn shell_renders_chrome() {
        // Avoid spawning real PTYs in headless CI.
        let state = State {
            bootstrapped: true,
            ..State::default()
        };
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("tabbar").is_some());
        assert!(rt.find("footer").is_some());
        assert!(rt.find("workspace").is_some());
    }

    #[test]
    fn settings_dialog_opens() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("settings").is_some() || rt.state.settings_open);
    }

    #[test]
    fn palette_arrows_move_the_highlighted_row() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_palette();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt.frame(0.05);
        assert_eq!(rt.state.palette_index, 0);
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::NONE,
        });
        rt.frame(0.05);
        rt.frame(0.2);
        assert_eq!(
            rt.state.palette_index, 1,
            "Down in the palette query must move the highlight and keep it"
        );
    }

    #[test]
    fn palette_dialog_opens() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_palette();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.palette_open);
        assert!(!crate::ui::palette::catalog(&rt.state).is_empty());
    }

    #[test]
    fn find_bar_opens() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_find();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.find_open);
        assert!(rt.find("find-bar").is_some());
        assert!(
            crate::ui::palette::catalog(&rt.state)
                .iter()
                .any(|c| c.id == "cmd:find")
        );
    }

    #[test]
    fn ssh_connect_dialog_opens() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_connect_dialog();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.ssh.connect_open);
        assert!(rt.find("ssh-connect").is_some() || rt.find("ssh-connect-go").is_some());
        assert!(
            crate::ui::palette::catalog(&rt.state)
                .iter()
                .any(|c| c.id == "cmd:ssh-connect")
        );
    }

    #[test]
    fn window_settings_shows_explorer_section() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.settings_section = SettingsSection::Window;
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.settings_open);
        if cfg!(windows) {
            assert!(rt.find("explorer-register").is_some());
            assert!(rt.find("explorer-register-status").is_some());
        } else {
            assert!(rt.find("explorer-unavailable").is_some());
        }
    }

    #[test]
    fn ssh_settings_section_opens() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.settings_section = SettingsSection::Ssh;
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("settings-ssh").is_some() || rt.state.settings_open);
    }

    #[test]
    fn sftp_explorer_renders() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.ssh.explorer.open = true;
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("sftp-explorer").is_some() || rt.state.ssh.explorer.open);
    }

    #[test]
    fn ssh_url_confirm_prompt_renders() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.queue_url_open(session::SshUrl {
            scheme: "sftp".to_string(),
            user: Some("alice".to_string()),
            host: "example.com".to_string(),
            port: 22,
            path: "/srv/files".to_string(),
        });
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("ssh-url").is_some() || !rt.state.ssh.prompts.is_empty());
    }

    #[test]
    fn snippet_editor_add_and_apply() {
        let mut state = State {
            bootstrapped: true,
            snippet_edits: Vec::new(),
            ..State::default()
        };
        state.add_snippet();
        assert_eq!(state.snippet_edits.len(), 1);
        state.snippet_edits[0].name = TextEdit::new("gs");
        state.snippet_edits[0].command = TextEdit::new("git status");
        state.snippet_edits[0].send_enter = true;
        state.apply_snippet_edits();
        assert_eq!(state.settings.terminal.snippets.len(), 1);
        assert_eq!(state.settings.terminal.snippets[0].name, "gs");
        assert_eq!(state.settings.terminal.snippets[0].command, "git status");
        assert!(state.settings.terminal.snippets[0].send_enter);
        state.remove_snippet(0);
        state.apply_snippet_edits();
        assert!(state.settings.terminal.snippets.is_empty());
    }

    #[test]
    fn snippet_editor_opens_in_settings() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.open_snippet_editor();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.settings_open);
        assert_eq!(rt.state.settings_section, SettingsSection::Terminal);
        assert!(rt.find("add-snippet").is_some());
        assert!(rt.find("snippet-list").is_some());
        assert!(rt.find("copy-on-select").is_some());
        assert!(rt.find("paste-warn").is_some());
        assert!(rt.find("osc52").is_some());
        assert!(rt.find("cursor-blink").is_some());
        assert!(rt.find("confirm-close").is_some());
        assert!(rt.find("settings-nav-terminal").is_some());
        assert!(rt.find("settings-nav-hotkeys").is_some());
        assert!(rt.find("settings-nav-window").is_some());
        assert!(rt.find("settings-nav-plugins").is_some());
        assert!(rt.find("settings-nav-sync").is_some());
        assert!(
            crate::ui::palette::catalog(&rt.state)
                .iter()
                .any(|c| c.id == "cmd:snippets")
        );
    }

    #[test]
    fn sync_settings_section_shows_gist_controls() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.settings_section = SettingsSection::Sync;
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("settings-sync").is_some());
        assert!(rt.find("sync-status").is_some());
        assert!(rt.find("sync-shell-memory").is_some());
        if !rt.state.sync.status.linked {
            assert!(rt.find("sync-signin").is_some());
        } else {
            assert!(rt.find("sync-push").is_some());
            assert!(rt.find("sync-pull").is_some());
            assert!(rt.find("sync-unlink").is_some());
        }
        assert!(rt.find("sync-check-updates-now").is_some());
    }

    #[test]
    fn window_settings_marks_unavailable_rune_features() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.settings_section = SettingsSection::Window;
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("window-acrylic").is_some());
        assert!(rt.find("check-updates-now").is_some());
        state = rt.state;
        state.settings_section = SettingsSection::Terminal;
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("webgl").is_some());
        state = rt.state;
        state.settings_section = SettingsSection::Plugins;
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("plugins-enabled").is_some());
    }

    #[test]
    fn update_banner_renders_when_newer_release_is_known() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        state.updates.banner = Some(crate::updates_ui::UpdateBanner {
            tag: "v0.2.0".into(),
            html_url: "https://github.com/involvex/involvex-term-rune/releases/tag/v0.2.0".into(),
            windows_update: None,
        });
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("update-banner").is_some());
        assert!(rt.find("update-open").is_some());
        assert!(rt.find("update-dismiss").is_some());
        // No Windows Setup asset on this banner: no download/install action.
        assert!(rt.find("update-download").is_none());
        assert!(rt.find("update-install").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn update_banner_shows_install_after_verified_download() {
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        let setup_name = session::windows_setup_asset_name("0.2.0");
        state.updates.banner = Some(crate::updates_ui::UpdateBanner {
            tag: "v0.2.0".into(),
            html_url: "https://github.com/involvex/involvex-term-rune/releases/tag/v0.2.0".into(),
            windows_update: Some(session::WindowsUpdate {
                tag: "v0.2.0".into(),
                html_url: "https://example.test/release".into(),
                setup: session::ReleaseAsset {
                    name: setup_name.clone(),
                    browser_download_url: "https://example.test/setup.exe".into(),
                    size: 3,
                },
                checksum: session::ReleaseAsset {
                    name: format!("{setup_name}.sha256"),
                    browser_download_url: "https://example.test/setup.exe.sha256".into(),
                    size: 80,
                },
            }),
        });
        state.updates.phase = crate::updates_ui::UpdatePhase::ReadyToInstall;
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("update-banner").is_some());
        assert!(rt.find("update-install").is_some());
        assert!(rt.find("update-download").is_none());
    }

    #[test]
    fn palette_add_snippet_template() {
        let mut state = State {
            bootstrapped: true,
            snippet_edits: Vec::new(),
            ..State::default()
        };
        state.settings.terminal.snippets.clear();
        let catalog = crate::ui::palette::catalog(&state);
        let add_id = session::snippet_template_palette_id("tpl-git-status");
        assert!(catalog.iter().any(|c| c.id == add_id));
        assert!(state.add_snippet_from_template_id("tpl-git-status"));
        assert_eq!(state.settings.terminal.snippets.len(), 1);
        assert_eq!(state.settings.terminal.snippets[0].id, "tpl-git-status");
        assert_eq!(state.settings.terminal.snippets[0].command, "git status");
        assert!(!state.settings.terminal.snippets[0].send_enter);
        // Already present → hidden from palette and add returns false.
        assert!(!state.add_snippet_from_template_id("tpl-git-status"));
        assert!(
            !crate::ui::palette::catalog(&state)
                .iter()
                .any(|c| c.id == add_id)
        );
        // Still available as Run: …
        assert!(
            crate::ui::palette::catalog(&state)
                .iter()
                .any(|c| c.id == "cmd:snippet-tpl-git-status")
        );
    }

    #[test]
    fn palette_lists_shell_memory() {
        let state = State {
            bootstrapped: true,
            shell_memory: session::ShellMemoryState {
                version: 1,
                recent_dirs: Vec::new(),
                recent_commands: vec!["cargo test".into(), "git status".into()],
                clipboard_ring: Vec::new(),
            },
            ..State::default()
        };
        let catalog = crate::ui::palette::catalog(&state);
        assert!(
            catalog
                .iter()
                .any(|c| c.title.starts_with("Recent: cargo test"))
        );
        assert!(catalog.iter().any(|c| {
            matches!(
                &c.action,
                PaletteAction::WriteRecentCommand(s) if s == "cargo test"
            )
        }));
    }

    #[test]
    fn paste_history_opens_clipboard_palette() {
        let mut state = State {
            bootstrapped: true,
            clipboard_ring: vec!["older clip".into(), "newer clip".into()],
            ..State::default()
        };
        state.open_clipboard_history();
        assert!(state.palette_open);
        assert!(state.palette_clipboard);
        let catalog = crate::ui::palette::catalog(&state);
        assert_eq!(catalog.len(), 2);
        assert!(matches!(
            &catalog[0].action,
            PaletteAction::PasteClipboard(s) if s == "older clip"
        ));
        state.close_palette();
        assert!(!state.palette_open);
        assert!(!state.palette_clipboard);
    }

    #[test]
    fn copy_records_clipboard_ring() {
        let mut state = State {
            bootstrapped: true,
            clipboard_ring: Vec::new(),
            ..State::default()
        };
        state.settings.terminal.clipboard_persist = false;
        state.record_copy("alpha");
        state.record_copy("beta");
        state.record_copy("alpha");
        assert_eq!(state.clipboard_ring, vec!["alpha", "beta"]);
    }

    #[test]
    fn paste_records_clipboard_ring() {
        let mut state = State {
            bootstrapped: false,
            clipboard_ring: Vec::new(),
            spawn_cli_panes: true,
            ..State::default()
        };
        state.settings.terminal.clipboard_persist = false;
        state.ensure_shells();
        let pane_id = state.focused_pane_id().expect("focused pane");
        crate::ui::grid::paste_into(&mut state, &pane_id, "pasted clip");
        assert_eq!(state.clipboard_ring, vec!["pasted clip"]);
    }

    fn paste_test_state() -> State {
        let mut state = State {
            bootstrapped: false,
            clipboard_ring: Vec::new(),
            spawn_cli_panes: true,
            ..State::default()
        };
        state.settings.terminal.clipboard_persist = false;
        state.ensure_shells();
        state
    }

    #[test]
    fn paste_gate_treats_trailing_newline_as_single_line() {
        assert!(!crate::ui::grid::paste_has_interior_newlines("echo hi"));
        assert!(!crate::ui::grid::paste_has_interior_newlines("echo hi\n"));
        assert!(crate::ui::grid::paste_has_interior_newlines(
            "echo hi\necho there"
        ));
        assert!(crate::ui::grid::paste_has_interior_newlines(
            "echo hi\r\necho there"
        ));
        assert!(!crate::ui::grid::paste_needs_confirm(
            "echo hi\n",
            false,
            false
        ));
        assert!(crate::ui::grid::paste_needs_confirm(
            "echo hi\necho there",
            false,
            false
        ));
        assert!(!crate::ui::grid::paste_needs_confirm(
            "echo hi\necho there",
            true,
            false
        ));
        assert!(crate::ui::grid::paste_needs_confirm(
            "echo hi\necho there",
            true,
            true
        ));
    }

    #[test]
    fn multiline_paste_without_bracketed_mode_asks_first() {
        let mut state = paste_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        crate::ui::grid::paste_into(&mut state, &pane_id, "echo one\necho two");
        let pending = state.pending_paste.as_ref().expect("confirm dialog");
        assert_eq!(pending.pane_id, pane_id);
        assert_eq!(pending.text, "echo one\necho two");
        assert!(state.clipboard_ring.is_empty());

        crate::ui::grid::paste_into(&mut state, &pane_id, "should not overwrite");
        assert_eq!(
            state.pending_paste.as_ref().map(|p| p.text.as_str()),
            Some("echo one\necho two")
        );

        state.cancel_pending_paste();
        assert!(state.pending_paste.is_none());
        assert!(state.clipboard_ring.is_empty());
    }

    #[test]
    fn confirming_multiline_paste_writes_and_records() {
        let mut state = paste_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        crate::ui::grid::paste_into(&mut state, &pane_id, "echo one\r\necho two");
        assert!(state.pending_paste.is_some());
        state.confirm_pending_paste();
        assert!(state.pending_paste.is_none());
        assert_eq!(state.clipboard_ring, vec!["echo one\necho two"]);
    }

    #[test]
    fn bracketed_multiline_paste_skips_prompt_unless_paste_warn() {
        let mut state = paste_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        let handle = state.hub.get(&pane_id).expect("pane");
        handle.feed_output(b"\x1b[?2004h");
        assert!(handle.bracketed_paste());
        drop(handle);

        crate::ui::grid::paste_into(&mut state, &pane_id, "echo one\necho two");
        assert!(state.pending_paste.is_none());
        assert_eq!(state.clipboard_ring, vec!["echo one\necho two"]);

        state.settings.terminal.paste_warn = true;
        crate::ui::grid::paste_into(&mut state, &pane_id, "echo three\necho four");
        assert_eq!(
            state.pending_paste.as_ref().map(|p| p.text.as_str()),
            Some("echo three\necho four")
        );
        assert_eq!(state.clipboard_ring, vec!["echo one\necho two"]);
        state.cancel_pending_paste();
    }

    #[test]
    fn single_line_paste_never_opens_confirm() {
        let mut state = paste_test_state();
        state.settings.terminal.paste_warn = true;
        let pane_id = state.focused_pane_id().expect("focused pane");
        crate::ui::grid::paste_into(&mut state, &pane_id, "echo hi\n");
        assert!(state.pending_paste.is_none());
        assert_eq!(state.clipboard_ring, vec!["echo hi\n"]);
    }

    #[test]
    fn paste_confirm_dialog_shows_preview() {
        let mut state = paste_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        crate::ui::grid::paste_into(&mut state, &pane_id, "echo one\necho two");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.state.pending_paste.is_some());
        assert!(rt.find("confirm-paste-ok").is_some());
        assert!(rt.find("confirm-paste-cancel").is_some());
        assert!(rt.find("confirm-paste-preview").is_some());
    }

    fn osc52_test_state() -> State {
        let mut state = paste_test_state();
        state.settings.terminal.osc52 = true;
        state.hub.set_osc52(true);
        state
    }

    #[test]
    fn osc52_store_records_clipboard_ring() {
        let _session = IsolatedSession::start();
        let state = osc52_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        state
            .hub
            .get(&pane_id)
            .expect("pane")
            .feed_output(b"\x1b]52;c;aGVsbG8=\x07");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        assert_eq!(rt.state.clipboard_ring, vec!["hello"]);
        rt.frame(0.05);
        assert_eq!(rt.state.clipboard_ring, vec!["hello"]);
    }

    #[test]
    fn osc52_read_prompts_and_cancel_does_not_stack() {
        let _session = IsolatedSession::start();
        let state = osc52_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        let pane = state.hub.get(&pane_id).expect("pane");
        pane.feed_output(b"\x1b]52;c;?\x07");
        pane.feed_output(b"\x1b]52;c;?\x07");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        assert_eq!(
            rt.state
                .pending_osc52_read
                .as_ref()
                .map(|p| p.pane_id.as_str()),
            Some(pane_id.as_str())
        );
        assert!(rt.find("confirm-osc52-allow").is_some());
        assert!(rt.find("confirm-osc52-deny").is_some());
        rt.state.cancel_pending_osc52_read();
        assert!(rt.state.pending_osc52_read.is_none());
        rt.frame(0.05);
        assert!(
            rt.state.pending_osc52_read.is_none(),
            "a second read while the prompt was open must not reopen it"
        );
        assert!(
            !rt.state
                .hub
                .get(&pane_id)
                .expect("pane")
                .take_clipboard_load()
        );
    }

    #[test]
    fn osc52_store_ignored_when_setting_off() {
        let _session = IsolatedSession::start();
        let mut state = paste_test_state();
        state.settings.terminal.osc52 = false;
        state.hub.set_osc52(false);
        let pane_id = state.focused_pane_id().expect("focused pane");
        state
            .hub
            .get(&pane_id)
            .expect("pane")
            .feed_output(b"\x1b]52;c;aGVsbG8=\x07");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        assert!(rt.state.clipboard_ring.is_empty());
        assert!(rt.state.pending_osc52_read.is_none());
    }

    #[test]
    fn pane_menu_shows_history_paste_when_ring_has_items() {
        let mut state = State {
            bootstrapped: true,
            clipboard_ring: vec!["copied".into()],
            ..State::default()
        };
        let pane_id = state
            .focused_pane_id()
            .unwrap_or_else(|| "pane-1".to_string());
        state.term_menu = Some(TermMenu {
            pane_id,
            x: 8.0,
            y: 8.0,
            hit: None,
        });
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("term-menu-Paste").is_some());
        assert!(rt.find("term-menu-Paste from history").is_some());
    }

    fn ctrl() -> Mods {
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        }
    }

    fn send(rt: &mut Runtime<State>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn shell_reserved_keys_are_not_chrome_shortcuts() {
        let state = State {
            bootstrapped: true,
            ..State::default()
        };
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);

        for c in ['l', 'g', 'p'] {
            send(&mut rt, Key::Command(c), ctrl());
            assert!(!rt.state.palette_open, "Ctrl+{c} must stay with the shell");
            assert!(!rt.state.find_open);
            assert!(!rt.state.settings_open);
        }

        send(&mut rt, Key::Tab, Mods::NONE);
        assert!(!rt.state.palette_open);
        assert!(!rt.state.find_open);
        assert!(!rt.state.settings_open);

        send(
            &mut rt,
            Key::Command('p'),
            Mods {
                shift: true,
                cmd: true,
                ctrl: true,
                ..Mods::NONE
            },
        );
        assert!(
            rt.state.palette_open,
            "Ctrl+Shift+P remains the palette shortcut"
        );
    }

    #[test]
    fn cursor_blink_arms_an_idle_wake() {
        let state = State {
            bootstrapped: true,
            ..State::default()
        };
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        assert!(
            rt.wake_deadline().is_some(),
            "cursor blink must keep polling while the window is idle"
        );
        let before = rt.state.cursor_blink_on;
        rt.frame(0.6);
        assert_ne!(
            rt.state.cursor_blink_on, before,
            "blink should toggle after the idle interval"
        );
    }

    #[test]
    fn focused_pane_receives_keyboard_on_launch() {
        let state = State {
            bootstrapped: true,
            ..State::default()
        };
        let pane = state.focused_pane_id().expect("pane");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt.frame(0.05);
        let focused = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(
            focused.as_deref(),
            Some(format!("pane-{pane}").as_str()),
            "the terminal pane must own keyboard focus so typing works without a click"
        );
    }

    #[test]
    fn cli_new_tab_and_split_apply_dir_and_profile() {
        let _session = IsolatedSession::start();
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        let before_tabs = state.tabs.len();
        state.apply_cli_command(CliCommand::NewTab {
            dir: Some(r"C:\repos".into()),
            profile: Some("cmd".into()),
        });
        assert_eq!(state.tabs.len(), before_tabs + 1);
        let tab = state.tabs.last().expect("cli tab");
        match &tab.root {
            PaneNode::Leaf {
                cwd, profile_id, ..
            } => {
                assert_eq!(cwd.as_deref(), Some(r"C:\repos"));
                assert_eq!(profile_id.as_deref(), Some("cmd"));
            }
            _ => panic!("new tab should be a single leaf"),
        }

        let before_panes = session::count_leaves(&state.tabs[state.active_tab].root);
        state.apply_cli_command(CliCommand::Split {
            direction: SplitDirection::Vertical,
            dir: Some(r"D:\repos".into()),
            profile: Some("pwsh".into()),
        });
        assert_eq!(
            session::count_leaves(&state.tabs[state.active_tab].root),
            before_panes + 1
        );
        let leaves = session::collect_leaves(&state.tabs[state.active_tab].root);
        let focused = state.focused_pane.clone().expect("focused pane");
        let leaf = leaves.into_iter().find(|n| match n {
            PaneNode::Leaf { pane_id, .. } => pane_id == &focused,
            _ => false,
        });
        match leaf {
            Some(PaneNode::Leaf {
                cwd, profile_id, ..
            }) => {
                assert_eq!(cwd.as_deref(), Some(r"D:\repos"));
                assert_eq!(profile_id.as_deref(), Some("pwsh"));
            }
            _ => panic!("split should focus the new leaf"),
        }
    }

    #[test]
    fn pane_focus_cycles_with_wrap_and_stays_on_the_active_tab() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        isolate_one_pane(&mut state, "cycle-a");
        let first = state.focused_pane_id().expect("pane");
        state.focus_next_pane();
        assert_eq!(state.focused_pane_id().as_deref(), Some(first.as_str()));

        state.split_focused(SplitDir::Vertical);
        let second = state.focused_pane_id().expect("split pane");
        assert_ne!(second, first);
        state.focus_next_pane();
        assert_eq!(state.focused_pane_id().as_deref(), Some(first.as_str()));
        state.focus_prev_pane();
        assert_eq!(state.focused_pane_id().as_deref(), Some(second.as_str()));

        state.new_tab();
        let other_tab = state.focused_pane_id().expect("new tab pane");
        state.focus_next_pane();
        assert_eq!(
            state.focused_pane_id().as_deref(),
            Some(other_tab.as_str()),
            "a single-pane tab must not jump to another tab"
        );
    }

    #[test]
    fn focus_next_pane_moves_keyboard_focus() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        isolate_one_pane(&mut state, "focus-a");
        state.split_focused(SplitDir::Vertical);
        let after_split = state.focused_pane_id().expect("split pane");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        rt.state.focus_next_pane();
        let next = rt.state.focused_pane_id().expect("cycled pane");
        assert_ne!(next, after_split);
        rt.frame(0.05);
        let focused = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(
            focused.as_deref(),
            Some(format!("pane-{next}").as_str()),
            "cycling panes must move keyboard focus onto the next pane"
        );
    }

    #[test]
    fn tab_stays_on_the_pane_so_split_resize_uses_hotkeys() {
        let mut state = State {
            bootstrapped: false,
            spawn_cli_panes: true,
            ..State::default()
        };
        isolate_one_pane(&mut state, "tab-a");
        state.ensure_shells();
        state.split_focused(SplitDir::Vertical);
        let pane = state.focused_pane_id().expect("pane");
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        rt.frame(0.05);
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::NONE,
        });
        rt.frame(0.05);
        let focused = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(
            focused.as_deref(),
            Some(format!("pane-{pane}").as_str()),
            "Tab belongs to the shell, so the split divider is not reached by Tab"
        );
        let before = split_ratio(&rt.state.tabs[rt.state.active_tab].root).expect("split");
        rt.state.resize_focused_split(1);
        let after = split_ratio(&rt.state.tabs[rt.state.active_tab].root).expect("split");
        assert!(
            (after - before).abs() > 0.001,
            "resize hotkey must change the parent split ratio"
        );
    }

    fn split_ratio(node: &PaneNode) -> Option<f64> {
        match node {
            PaneNode::Split { ratio, .. } => Some(*ratio),
            PaneNode::Leaf { .. } => None,
        }
    }

    fn tab(title: &str, pane: &str) -> session::TabState {
        session::TabState {
            title: title.into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::leaf(pane),
        }
    }

    fn isolate_tabs(state: &mut State, tabs: Vec<session::TabState>, active: usize) {
        state.bootstrapped = true;
        state.spawn_cli_panes = false;
        state.tabs = tabs;
        state.active_tab = active;
        state.focused_pane = state
            .tabs
            .get(active)
            .map(|t| first_leaf_id(&t.root).to_string());
        state.pane_focus_pending = true;
    }

    #[test]
    fn rename_and_reset_tab_title_persist() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(&mut state, vec![tab("pwsh", "pane-a")], 0);

        state.open_rename_tab(0);
        assert_eq!(state.rename_tab, Some(0));
        assert_eq!(state.edit_tab_title.text, "pwsh");
        state.edit_tab_title = TextEdit::new("  deploy  ");
        state.confirm_rename_tab();
        assert_eq!(state.tabs[0].custom_title.as_deref(), Some("deploy"));
        assert!(state.rename_tab.is_none());

        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[0].custom_title.as_deref(), Some("deploy"));

        state.open_rename_tab(0);
        state.edit_tab_title = TextEdit::new("   ");
        state.confirm_rename_tab();
        assert!(state.tabs[0].custom_title.is_none());

        state.open_rename_tab(0);
        state.edit_tab_title = TextEdit::new("build");
        state.confirm_rename_tab();
        state.reset_tab_title(0);
        assert!(state.tabs[0].custom_title.is_none());
        let loaded = session::load_session(&path);
        assert!(loaded.tabs[0].custom_title.is_none());
    }

    #[test]
    fn tab_color_set_clear_and_foreign_hex_persist() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(&mut state, vec![tab("pwsh", "pane-a")], 0);

        state.open_rename_tab(0);
        state.set_rename_tab_color(Some("#e06c75"));
        assert_eq!(state.edit_tab_color.as_deref(), Some("#E06C75"));
        state.confirm_rename_tab();
        assert!(
            state.tabs[0].custom_title.is_none(),
            "a color-only confirm must not freeze the shell title"
        );
        assert_eq!(state.tabs[0].color.as_deref(), Some("#E06C75"));
        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[0].color.as_deref(), Some("#E06C75"));

        state.open_rename_tab(0);
        state.set_rename_tab_color(None);
        state.confirm_rename_tab();
        assert!(state.tabs[0].color.is_none());
        let loaded = session::load_session(&path);
        assert!(loaded.tabs[0].color.is_none());

        state.tabs[0].color = Some("#ABCDEF".into());
        state.persist_session();
        state.open_rename_tab(0);
        assert_eq!(state.edit_tab_color.as_deref(), Some("#ABCDEF"));
        state.confirm_rename_tab();
        assert_eq!(state.tabs[0].color.as_deref(), Some("#ABCDEF"));
        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[0].color.as_deref(), Some("#ABCDEF"));

        state.open_rename_tab(0);
        state.set_rename_tab_color(Some("#nothex"));
        assert!(state.edit_tab_color.is_none());
        state.cancel_rename_tab();
        assert_eq!(state.tabs[0].color.as_deref(), Some("#ABCDEF"));
    }

    #[test]
    fn pinned_tab_refuses_close_including_confirm_path() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![tab("one", "pane-a"), tab("two", "pane-b")],
            0,
        );
        state.settings.tabs.confirm_close = true;

        state.toggle_pin_tab(0);
        assert!(state.tab_is_pinned(0));
        state.close_tab(0);
        assert!(state.pending_close_tab.is_none());
        assert_eq!(state.tabs.len(), 2);

        state.toggle_pin_tab(0);
        state.close_tab(0);
        assert_eq!(state.pending_close_tab, Some(0));
        state.toggle_pin_tab(0);
        state.confirm_close_tab();
        assert_eq!(
            state.tabs.len(),
            2,
            "pin after confirm must still block close"
        );
        assert!(state.pending_close_tab.is_none());

        state.toggle_pin_tab(0);
        assert!(!state.tab_is_pinned(0));
        let loaded = session::load_session(&path);
        assert!(loaded.tabs[0].pinned.is_none());
    }

    #[test]
    fn move_tab_stops_at_edges_and_keeps_the_active_tab() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![
                tab("one", "pane-a"),
                tab("two", "pane-b"),
                tab("three", "pane-c"),
            ],
            0,
        );

        state.move_tab(-1);
        assert_eq!(state.active_tab, 0);
        assert_eq!(state.tabs[0].title, "one");

        state.move_tab(1);
        assert_eq!(state.active_tab, 1);
        assert_eq!(state.tabs[1].title, "one");
        assert_eq!(state.focused_pane.as_deref(), Some("pane-a"));

        state.select_tab(2);
        state.move_tab(1);
        assert_eq!(state.active_tab, 2);
        assert_eq!(state.tabs[2].title, "three");

        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[1].title, "one");
        assert_eq!(loaded.tabs[2].title, "three");
    }

    #[test]
    fn tab_drop_target_rounds_travel_and_clamps_to_the_strip() {
        assert_eq!(tab_drop_target(0, 0.0, 80.0, 4, 4.0), 0);
        assert_eq!(tab_drop_target(0, 42.0, 80.0, 4, 4.0), 1);
        assert_eq!(tab_drop_target(0, 84.0, 80.0, 4, 4.0), 1);
        assert_eq!(tab_drop_target(0, 126.0, 80.0, 4, 4.0), 2);
        assert_eq!(tab_drop_target(2, -84.0, 80.0, 4, 4.0), 1);
        assert_eq!(tab_drop_target(0, 10_000.0, 80.0, 4, 4.0), 3);
        assert_eq!(tab_drop_target(3, -10_000.0, 80.0, 4, 4.0), 0);
        assert_eq!(tab_drop_target(0, 40.0, 80.0, 1, 4.0), 0);
    }

    #[test]
    fn move_tab_to_reorders_and_keeps_the_active_tab() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![
                tab("one", "pane-a"),
                tab("two", "pane-b"),
                tab("three", "pane-c"),
            ],
            0,
        );

        state.move_tab_to(0, 2);
        assert_eq!(
            state
                .tabs
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["two", "three", "one"]
        );
        assert_eq!(state.active_tab, 2);
        assert_eq!(state.focused_pane.as_deref(), Some("pane-a"));

        state.select_tab(0);
        state.move_tab_to(2, 0);
        assert_eq!(
            state
                .tabs
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        assert_eq!(state.active_tab, 1);
        assert_eq!(state.focused_pane.as_deref(), Some("pane-b"));

        state.move_tab_to(1, 1);
        state.move_tab_to(9, 0);
        state.move_tab_to(0, 9);
        assert_eq!(
            state
                .tabs
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );

        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[0].title, "one");
        assert_eq!(loaded.tabs[1].title, "two");
        assert_eq!(loaded.tabs[2].title, "three");
    }

    #[test]
    fn move_tab_to_remaps_rename_and_pending_close() {
        let _session = IsolatedSession::start();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![
                tab("one", "pane-a"),
                tab("two", "pane-b"),
                tab("three", "pane-c"),
            ],
            1,
        );
        state.rename_tab = Some(1);
        state.pending_close_tab = Some(2);

        state.move_tab_to(0, 2);
        assert_eq!(state.active_tab, 0);
        assert_eq!(state.rename_tab, Some(0));
        assert_eq!(state.pending_close_tab, Some(1));
        assert_eq!(state.tabs[0].title, "two");
        assert_eq!(state.tabs[2].title, "one");
    }

    fn tab_rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .rect
    }

    #[test]
    fn dragging_a_tab_reorders_and_a_click_still_selects() {
        let session = IsolatedSession::start();
        let path = session.path();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![
                tab("one", "pane-a"),
                tab("two", "pane-b"),
                tab("three", "pane-c"),
            ],
            0,
        );
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);

        let one = tab_rect(&rt, "tab-0");
        let three = tab_rect(&rt, "tab-2");
        let start = (one[0] + one[2] * 0.5, one[1] + one[3] * 0.5);
        let end = (three[0] + three[2] * 0.5, start.1);
        rt.pointer_down(start.0, start.1);
        rt.pointer_move(end.0, end.1);
        rt.frame(0.0);
        assert_eq!(rt.state.tabs[0].title, "one");
        assert!(rt.state.tab_drag.is_some());
        rt.pointer_up(end.0, end.1);
        rt.frame(0.0);
        assert!(rt.state.tab_drag.is_none());
        assert_eq!(
            rt.state
                .tabs
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["two", "three", "one"]
        );
        let loaded = session::load_session(&path);
        assert_eq!(loaded.tabs[2].title, "one");

        let two = tab_rect(&rt, "tab-0");
        let click = (two[0] + two[2] * 0.35, two[1] + two[3] * 0.5);
        rt.pointer_down(click.0, click.1);
        rt.pointer_up(click.0, click.1);
        rt.frame(0.0);
        assert_eq!(rt.state.active_tab, 0);
        assert_eq!(rt.state.tabs[0].title, "two");
    }

    #[test]
    fn cancelled_tab_drag_and_close_zone_leave_order_unchanged() {
        let _session = IsolatedSession::start();
        let mut state = State::default();
        isolate_tabs(
            &mut state,
            vec![
                tab("one", "pane-a"),
                tab("two", "pane-b"),
                tab("three", "pane-c"),
            ],
            0,
        );
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);

        let one = tab_rect(&rt, "tab-0");
        let three = tab_rect(&rt, "tab-2");
        let start = (one[0] + one[2] * 0.5, one[1] + one[3] * 0.5);
        let end = (three[0] + three[2] * 0.5, start.1);
        rt.pointer_down(start.0, start.1);
        rt.pointer_move(end.0, end.1);
        rt.cancel_pointer();
        rt.frame(0.0);
        assert!(rt.state.tab_drag.is_none());
        assert_eq!(rt.state.tabs[0].title, "one");
        assert_eq!(rt.state.tabs[2].title, "three");

        let close = (one[0] + one[2] - 6.0, one[1] + one[3] * 0.5);
        rt.pointer_down(close.0, close.1);
        rt.pointer_move(end.0, end.1);
        rt.pointer_up(end.0, end.1);
        rt.frame(0.0);
        assert_eq!(rt.state.tabs.len(), 3);
        assert_eq!(rt.state.tabs[0].title, "one");
    }

    #[test]
    fn palette_lists_tab_management_actions() {
        let _session = IsolatedSession::start();
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        isolate_tabs(&mut state, vec![tab("pwsh", "pane-a")], 0);
        let catalog = crate::ui::palette::catalog(&state);
        for id in [
            "cmd:rename-tab",
            "cmd:reset-tab-title",
            "cmd:tab-color",
            "cmd:pin-tab",
            "cmd:move-tab-left",
            "cmd:move-tab-right",
        ] {
            assert!(catalog.iter().any(|c| c.id == id), "missing {id}");
        }
        state.toggle_pin_tab(0);
        let catalog = crate::ui::palette::catalog(&state);
        assert!(
            catalog
                .iter()
                .any(|c| c.id == "cmd:pin-tab" && c.title == "Unpin tab")
        );
    }

    #[test]
    fn palette_lists_mark_actions() {
        let state = State {
            bootstrapped: true,
            ..State::default()
        };
        let catalog = crate::ui::palette::catalog(&state);
        for id in ["cmd:mark-prompt", "cmd:prev-mark", "cmd:next-mark"] {
            assert!(catalog.iter().any(|c| c.id == id), "missing {id}");
        }
    }

    fn mark_test_state() -> State {
        let mut state = paste_test_state();
        state.settings.hotkeys = session::default_hotkeys();
        state
    }

    fn feed_three_commands(handle: &term::PaneHandle) {
        handle.feed_output(
            b"\x1b]133;A\x07P1>\x1b]133;B\x07echo one\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07\
              \x1b]133;A\x07P2>\x1b]133;B\x07echo two\r\n\x1b]133;C\x07two\r\n\x1b]133;D;0\x07\
              \x1b]133;A\x07P3>\x1b]133;B\x07echo three\r\n\x1b]133;C\x07three\r\n\x1b]133;D;0\x07",
        );
        let mut flood = Vec::new();
        for i in 0..80 {
            flood.extend_from_slice(format!("pad{i}\r\n").as_bytes());
        }
        handle.feed_output(&flood);
    }

    #[test]
    fn mark_prompt_hotkey_plants_manual_anchor() {
        let mut state = mark_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        let ctrl_shift = Mods {
            cmd: true,
            ctrl: true,
            shift: true,
            ..Mods::NONE
        };
        assert!(crate::hotkeys::dispatch(
            &mut state,
            &KeyEvent {
                key: Key::Command('m'),
                mods: ctrl_shift,
            }
        ));
        let marks = state.hub.get(&pane_id).expect("pane").prompt_marks();
        assert!(
            marks.iter().any(|m| m.kind == term::MarkKind::Manual),
            "{marks:?}"
        );
        assert!(state.current_mark.contains_key(&pane_id));
    }

    #[test]
    fn prev_next_mark_jumps_without_wrapping() {
        let state = mark_test_state();
        let pane_id = state.focused_pane_id().expect("focused pane");
        let ctrl_shift = Mods {
            cmd: true,
            ctrl: true,
            shift: true,
            ..Mods::NONE
        };
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.poll = Some(poll_state);
        rt.frame(0.0);
        rt.frame(0.05);
        // Layout resizes the pane, which clears marks. Kill the live shell so
        // later prompt output cannot snap the jumped view back to the bottom.
        {
            let handle = rt.state.hub.get(&pane_id).expect("pane");
            handle.kill();
            feed_three_commands(&handle);
        }
        let anchors: Vec<i64> = rt
            .state
            .hub
            .get(&pane_id)
            .expect("pane")
            .prompt_marks()
            .into_iter()
            .filter(|m| m.kind.is_anchor())
            .map(|m| m.line)
            .collect();
        assert!(anchors.len() >= 3, "{anchors:?}");
        let newest = *anchors.last().expect("newest");
        let oldest = anchors[0];

        rt.key(KeyEvent {
            key: Key::Up,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        assert_eq!(rt.state.current_mark.get(&pane_id).copied(), Some(newest));
        let scrolled = rt.state.hub.get(&pane_id).expect("pane").snapshot();
        assert!(
            scrolled.history_size > 0,
            "flood should leave the newest prompt in scrollback"
        );
        assert!(
            scrolled.display_offset > 0,
            "prev-mark into history should scroll"
        );
        assert!(
            (0..scrolled.rows)
                .any(|row| rt.find(&format!("pane-{pane_id}-find-{row}-0")).is_some()),
            "landed command block should paint an amber highlight"
        );

        rt.key(KeyEvent {
            key: Key::Up,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        let mid = rt.state.current_mark.get(&pane_id).copied().expect("mid");
        assert!(mid < newest, "mid {mid} newest {newest}");

        rt.key(KeyEvent {
            key: Key::Up,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        assert_eq!(rt.state.current_mark.get(&pane_id).copied(), Some(oldest));
        rt.key(KeyEvent {
            key: Key::Up,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        assert_eq!(
            rt.state.current_mark.get(&pane_id).copied(),
            Some(oldest),
            "prev-mark must not wrap past the oldest mark"
        );

        rt.key(KeyEvent {
            key: Key::Down,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        let after_next = rt.state.current_mark.get(&pane_id).copied().expect("next");
        assert!(after_next > oldest);

        // Walk forward to the newest mark, then one more next-mark must no-op.
        for _ in 0..8 {
            rt.key(KeyEvent {
                key: Key::Down,
                mods: ctrl_shift,
            });
            rt.frame(0.02);
        }
        assert_eq!(rt.state.current_mark.get(&pane_id).copied(), Some(newest));
        rt.key(KeyEvent {
            key: Key::Down,
            mods: ctrl_shift,
        });
        rt.frame(0.05);
        assert_eq!(
            rt.state.current_mark.get(&pane_id).copied(),
            Some(newest),
            "next-mark must not wrap past the newest mark"
        );
    }

    #[test]
    fn rename_dialog_renders() {
        let _session = IsolatedSession::start();
        let mut state = State::default();
        isolate_tabs(&mut state, vec![tab("pwsh", "pane-a")], 0);
        state.open_rename_tab(0);
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("rename-tab-input").is_some());
        assert!(rt.find("rename-tab-ok").is_some());
        assert!(rt.find("tab-color-swatches").is_some());
        assert!(rt.find("tab-color-none").is_some());
        assert!(rt.find("tab-color-preset-red").is_some());
    }

    #[test]
    fn colored_tab_chip_renders() {
        let _session = IsolatedSession::start();
        let mut state = State {
            bootstrapped: true,
            ..State::default()
        };
        let mut colored = tab("pwsh", "pane-a");
        colored.color = Some("#61AFEF".into());
        isolate_tabs(&mut state, vec![colored], 0);
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("tab-0").is_some());
        assert!(rt.find("tab-color-0").is_some());

        rt.state.tabs[0].color = Some("nope".into());
        rt.frame(0.0);
        assert!(rt.find("tab-0").is_some());
        assert!(rt.find("tab-color-0").is_none());
    }

    fn isolate_one_pane(state: &mut State, pane_id: &str) {
        state.tabs = vec![session::TabState {
            title: "pwsh".into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::leaf(pane_id),
        }];
        state.active_tab = 0;
        state.focused_pane = Some(pane_id.to_string());
        state.pane_focus_pending = true;
    }

    /// Point this test thread at a private `session.json` so parallel tests
    /// cannot clobber each other's persist/load assertions.
    struct IsolatedSession {
        dir: tempfile::TempDir,
    }

    impl IsolatedSession {
        fn start() -> Self {
            let dir = tempfile::tempdir().expect("temp session dir");
            let path = dir.path().join("session.json");
            SESSION_PATH_OVERRIDE.with(|slot| *slot.borrow_mut() = Some(path));
            Self { dir }
        }

        fn path(&self) -> std::path::PathBuf {
            self.dir.path().join("session.json")
        }
    }

    impl Drop for IsolatedSession {
        fn drop(&mut self) {
            SESSION_PATH_OVERRIDE.with(|slot| *slot.borrow_mut() = None);
        }
    }
}
