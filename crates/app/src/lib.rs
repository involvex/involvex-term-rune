#![forbid(unsafe_code)]

mod ui;
mod view;

use std::sync::Arc;
use std::time::Duration;

use rune::{AppSpec, Latest, TextEdit, Tx, Waker};
use session::{
    AppSettings, CommandSnippet, PaneNode, Place, SessionState, SplitDir, TabState, can_add_pane,
    first_leaf_id, load_session, load_settings, new_pane_id, new_snippet_id, remove_leaf,
    save_session, save_settings, session_path, settings_path, split_leaf,
};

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
    Status = 2,
    Agent = 3,
}

#[derive(Debug, Clone, Default)]
pub struct StatusSnap {
    pub cwd: String,
    pub git_line: String,
    pub oc_line: String,
    pub oc_session_id: Option<String>,
    pub oc_tab_title: Option<String>,
    pub oc_sessions: Vec<(String, String)>,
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
    pub edit_bg: TextEdit,
    pub edit_fg: TextEdit,
    pub edit_font_family: TextEdit,
    pub edit_font_fallback: TextEdit,
    pub edit_font_size: TextEdit,
    pub edit_scrollback: TextEdit,
    pub edit_start_dir: TextEdit,
    pub snippet_edits: Vec<SnippetEdit>,
    pub palette_open: bool,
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
    bootstrapped: bool,
    status_tick: f64,
    pub pane_revision: u64,
    pub cursor_blink_on: bool,
    cursor_blink_tick: f64,
    pub term_menu: Option<TermMenu>,
    pub split_drag: Option<SplitDrag>,
    pub split_sizes: std::collections::HashMap<String, (f32, f32)>,
    pub pane_pixels: std::collections::HashMap<String, (f32, f32)>,
    pub pane_focus_pending: bool,
    pub pending_close_tab: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct TermMenu {
    pub pane_id: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct SplitDrag {
    pub split_id: String,
    pub start_ratio: f64,
    pub vertical: bool,
}

impl Default for State {
    fn default() -> Self {
        let loaded = load_settings(&settings_path());
        let session = load_session(&session_path());
        let tabs = if loaded.settings.tabs.restore_session && !session.tabs.is_empty() {
            session.tabs
        } else {
            SessionState::default().tabs
        };
        let focused = tabs.first().map(|t| first_leaf_id(&t.root).to_string());
        let settings = loaded.settings;
        #[allow(clippy::arc_with_non_send_sync)]
        let hub = Arc::new(TermHub::new());
        hub.set_theme_colors(term::ThemeColors::from_hex(
            &settings.theme.fg,
            &settings.theme.bg,
        ));
        Self {
            hub,
            edit_bg: TextEdit::new(settings.theme.bg.clone()),
            edit_fg: TextEdit::new(settings.theme.fg.clone()),
            edit_font_family: TextEdit::new(settings.theme.font_family.clone()),
            edit_font_fallback: TextEdit::new(settings.theme.font_fallback.clone()),
            edit_font_size: TextEdit::new(format!("{}", settings.theme.font_size as i32)),
            edit_scrollback: TextEdit::new(format!("{}", settings.terminal.scrollback)),
            edit_start_dir: TextEdit::new(settings.terminal.start_dir.clone()),
            snippet_edits: settings
                .terminal
                .snippets
                .iter()
                .map(SnippetEdit::from_snippet)
                .collect(),
            settings,
            settings_raw: loaded.raw,
            tabs,
            active_tab: 0,
            focused_pane: focused,
            selection_text: None,
            git_cwd: String::new(),
            status: StatusSnap::default(),
            status_latest: Latest::default().debounce(Duration::from_millis(200)),
            settings_open: false,
            settings_section: SettingsSection::Appearance,
            palette_open: false,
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
            bootstrapped: false,
            status_tick: -1.0,
            pane_revision: 0,
            cursor_blink_on: true,
            cursor_blink_tick: 0.0,
            term_menu: None,
            split_drag: None,
            split_sizes: std::collections::HashMap::new(),
            pane_pixels: std::collections::HashMap::new(),
            pane_focus_pending: true,
            pending_close_tab: None,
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
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
        let start = if self.settings.terminal.start_dir.trim().is_empty() {
            None
        } else {
            Some(self.settings.terminal.start_dir.as_str())
        };
        let profile = if self.settings.terminal.default_profile_id.is_empty() {
            None
        } else {
            Some(self.settings.terminal.default_profile_id.as_str())
        };
        for tab in &self.tabs {
            for leaf in session::collect_leaves(&tab.root) {
                if let PaneNode::Leaf {
                    pane_id,
                    cwd,
                    profile_id,
                    ..
                } = leaf
                {
                    let cwd = cwd.as_deref().or(start);
                    let prof = profile_id.as_deref().or(profile);
                    if self.hub.get(pane_id).is_none() {
                        let _ = self.hub.spawn(pane_id.clone(), cwd, 80, 24, prof);
                    }
                }
            }
        }
        if let Some(id) = self.focused_pane_id()
            && let Some(p) = self.hub.get(&id)
        {
            self.git_cwd = p.cwd().display().to_string();
        }
        self.apply_pane_sizes();
        self.request_status_refresh(true);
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
        if let Some(p) = self.hub.get(&id) {
            let cwd = p.cwd().display().to_string();
            if cwd != self.git_cwd {
                self.git_cwd = cwd;
                self.request_status_refresh(false);
            }
        }
    }

    pub fn open_settings(&mut self) {
        self.sync_settings_edits();
        self.settings_open = true;
    }

    pub fn open_snippet_editor(&mut self) {
        self.open_settings();
        self.settings_section = SettingsSection::Terminal;
    }

    pub fn close_settings(&mut self) {
        self.settings_open = false;
    }

    pub fn open_palette(&mut self) {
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

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_query = TextEdit::new("");
        self.palette_index = 0;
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
        self.palette_mru =
            session::remember_palette_command(&session::palette_mru_path(), &item.id);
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
            PaletteAction::SplitH => self.split_focused(SplitDir::Horizontal),
            PaletteAction::SplitV => self.split_focused(SplitDir::Vertical),
            PaletteAction::ClosePane => self.close_focused_pane(),
            PaletteAction::OpenSettings => self.open_settings(),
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
        self.edit_scrollback = TextEdit::new(format!("{}", self.settings.terminal.scrollback));
        self.edit_start_dir = TextEdit::new(self.settings.terminal.start_dir.clone());
        self.snippet_edits = self
            .settings
            .terminal
            .snippets
            .iter()
            .map(SnippetEdit::from_snippet)
            .collect();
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
        self.hub
            .set_theme_colors(crate::ui::grid::theme_colors(self));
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
        if let Ok(size) = self.edit_font_size.text.trim().parse::<f32>() {
            let size = size.clamp(8.0, 32.0);
            if (self.settings.theme.font_size - size).abs() > f32::EPSILON {
                self.settings.theme.font_size = size;
                changed = true;
            }
        }
        if changed {
            self.hub
                .set_theme_colors(crate::ui::grid::theme_colors(self));
            self.persist_settings();
        }
        changed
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
        let _ = self
            .hub
            .spawn(id.clone(), cwd_owned.as_deref(), 80, 24, None);
        self.tabs.push(TabState {
            title: "Shell".into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::Leaf {
                pane_id: id.clone(),
                cwd: cwd_owned,
                profile_id: None,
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

    pub fn persist_shell_memory(&self) {
        let _ = session::save_shell_memory(&session::shell_memory_path(), &self.shell_memory);
    }

    pub fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index >= self.tabs.len() {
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

    fn force_close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        for leaf in session::collect_leaves(&tab.root) {
            if let PaneNode::Leaf { pane_id, .. } = leaf {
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
        let cwd = self.hub.get(&focus).map(|p| p.cwd().display().to_string());
        let _ = self.hub.spawn(new_id.clone(), cwd.as_deref(), 80, 24, None);
        let new_leaf = PaneNode::Leaf {
            pane_id: new_id.clone(),
            cwd,
            profile_id: None,
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        tab.root = split_leaf(tab.root.clone(), &focus, new_leaf, dir, Place::After);
        self.focused_pane = Some(new_id);
        self.persist_session();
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

    pub fn launch_opencode(&mut self, session_id: Option<&str>) {
        let Some(id) = self.focused_pane_id() else {
            return;
        };
        let Some(handle) = self.hub.get(&id) else {
            return;
        };
        let _ = handle.write(session::interrupt_bytes());
        let cmd = session::launch_command(session_id);
        let _ = handle.write(cmd.as_bytes());
    }

    pub fn persist_session(&self) {
        let state = SessionState {
            version: session::SESSION_SCHEMA_VERSION,
            tabs: self.tabs.clone(),
        };
        let _ = save_session(&session_path(), &state);
    }

    pub fn persist_settings(&self) {
        let _ = save_settings(&settings_path(), &self.settings, &self.settings_raw);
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
        let key = format!("{cwd}|{show_git}|{show_oc}");
        let work = move || {
            let mut snap = StatusSnap {
                cwd: cwd.clone(),
                ..Default::default()
            };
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
    s.hub.set_waker(waker);
}

fn poll_state(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if !s.bootstrapped {
        s.ensure_shells();
        changed = true;
    }
    if s.settings_open {
        if s.apply_theme_live() {
            changed = true;
        }
        tx.wake_after(Duration::from_millis(50));
    }
    if s.pane_focus_pending
        && !s.settings_open
        && !s.palette_open
        && !s.find_open
        && let Some(id) = s.focused_pane_id()
    {
        tx.focus(format!("pane-{id}"), false);
        s.pane_focus_pending = false;
        changed = true;
    }
    if s.ingest_shell_events() {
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
        s.request_status_refresh(false);
    }
    changed
}

pub fn desktop_spec() -> AppSpec<State> {
    AppSpec {
        setup: Some(setup_state),
        poll: Some(poll_state),
        ..AppSpec::new(TITLE, (1100.0, 720.0), State::default, view::view)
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
        assert!(rt.find("cursor-blink").is_some());
        assert!(rt.find("confirm-close").is_some());
        assert!(
            crate::ui::palette::catalog(&rt.state)
                .iter()
                .any(|c| c.id == "cmd:snippets")
        );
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
}
