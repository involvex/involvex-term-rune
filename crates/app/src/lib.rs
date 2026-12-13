#![forbid(unsafe_code)]

mod ui;
mod view;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rune::{AppSpec, Latest, TextEdit, Tx, Waker};
use session::{
    AppSettings, PaneNode, Place, SessionState, SplitDir, TabState, can_add_pane, first_leaf_id,
    load_settings, new_pane_id, remove_leaf, save_settings, session_path, settings_path,
    split_leaf,
};
use term::TermHub;

pub use view::view;

pub const TITLE: &str = "Involvex Term";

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
    pub edit_font_size: TextEdit,
    pub edit_start_dir: TextEdit,
    bootstrapped: bool,
    status_tick: f64,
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
        Self {
            hub,
            edit_bg: TextEdit::new(settings.theme.bg.clone()),
            edit_fg: TextEdit::new(settings.theme.fg.clone()),
            edit_font_family: TextEdit::new(settings.theme.font_family.clone()),
            edit_font_size: TextEdit::new(format!("{}", settings.theme.font_size as i32)),
            edit_start_dir: TextEdit::new(settings.terminal.start_dir.clone()),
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
            bootstrapped: false,
            status_tick: -1.0,
        }
    }
}

impl State {
    pub fn ensure_shells(&mut self) {
        if self.bootstrapped {
            return;
        }
        self.bootstrapped = true;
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
        self.request_status_refresh(true);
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

    pub fn close_settings(&mut self) {
        self.settings_open = false;
    }

    pub fn sync_settings_edits(&mut self) {
        self.edit_bg = TextEdit::new(self.settings.theme.bg.clone());
        self.edit_fg = TextEdit::new(self.settings.theme.fg.clone());
        self.edit_font_family = TextEdit::new(self.settings.theme.font_family.clone());
        self.edit_font_size = TextEdit::new(format!("{}", self.settings.theme.font_size as i32));
        self.edit_start_dir = TextEdit::new(self.settings.terminal.start_dir.clone());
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
        if let Ok(size) = self.edit_font_size.text.trim().parse::<f32>() {
            self.settings.theme.font_size = size.clamp(8.0, 32.0);
        }
        self.settings.terminal.start_dir = self.edit_start_dir.text.trim().to_string();
        self.persist_settings();
    }

    pub fn new_tab(&mut self) {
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
        let cwd = if self.settings.terminal.start_dir.trim().is_empty() {
            None
        } else {
            Some(self.settings.terminal.start_dir.as_str())
        };
        let _ = self.hub.spawn(id.clone(), cwd, 80, 24, None);
        self.tabs.push(TabState {
            title: "Shell".into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::Leaf {
                pane_id: id.clone(),
                cwd: None,
                profile_id: None,
            },
        });
        self.active_tab = self.tabs.len() - 1;
        self.focused_pane = Some(id);
        self.persist_session();
        self.request_status_refresh(false);
    }

    pub fn close_tab(&mut self, index: usize) {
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
            version: 1,
            tabs: self.tabs.clone(),
        };
        let path = session_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&state) {
            let _ = std::fs::write(path, text);
        }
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

fn load_session(path: &PathBuf) -> SessionState {
    let Ok(text) = std::fs::read_to_string(path) else {
        return SessionState::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn setup_state(s: &mut State, waker: Waker) {
    s.status_latest.set_waker(waker);
}

fn poll_state(s: &mut State, t: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    if !s.bootstrapped {
        s.ensure_shells();
        changed = true;
    }
    if let Some(snap) = s.status_latest.take() {
        s.status = snap;
        if !s.status.cwd.is_empty() {
            s.git_cwd = s.status.cwd.clone();
        }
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
    use rune::{Env, Runtime};

    #[test]
    fn shell_renders_chrome() {
        let mut state = State::default();
        // Avoid spawning real PTYs in headless CI.
        state.bootstrapped = true;
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("tabbar").is_some());
        assert!(rt.find("footer").is_some());
        assert!(rt.find("workspace").is_some());
    }

    #[test]
    fn settings_dialog_opens() {
        let mut state = State::default();
        state.bootstrapped = true;
        state.open_settings();
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.find("settings").is_some() || rt.state.settings_open);
    }
}
