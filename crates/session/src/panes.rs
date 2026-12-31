//! Binary-tree split pane model (ported from involvex-term panes.ts).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static PANE_SEQ: AtomicU64 = AtomicU64::new(0);
static SPLIT_SEQ: AtomicU64 = AtomicU64::new(0);

pub const MAX_TABS: usize = 10;
pub const MAX_TOTAL_PANES: usize = 20;
pub const MAX_PANES_PER_TAB: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaneNode {
    Leaf {
        #[serde(rename = "paneId")]
        pane_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, rename = "profileId", skip_serializing_if = "Option::is_none")]
        profile_id: Option<String>,
        /// Saved SSH session id when this leaf is an SSH pane (`ssh-sessions.json`).
        #[serde(
            default,
            rename = "sshSessionId",
            skip_serializing_if = "Option::is_none"
        )]
        ssh_session_id: Option<String>,
    },
    Split {
        id: String,
        dir: SplitDir,
        ratio: f64,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

impl PaneNode {
    pub fn leaf(pane_id: impl Into<String>) -> Self {
        Self::Leaf {
            pane_id: pane_id.into(),
            cwd: None,
            profile_id: None,
            ssh_session_id: None,
        }
    }

    /// The saved SSH session id for a leaf pane, if any.
    pub fn ssh_session_id(&self) -> Option<&str> {
        match self {
            PaneNode::Leaf { ssh_session_id, .. } => ssh_session_id.as_deref(),
            PaneNode::Split { .. } => None,
        }
    }
}

pub fn new_pane_id() -> String {
    let n = PANE_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    format!(
        "pane-{}-{n}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    )
}

pub fn new_split_id() -> String {
    let n = SPLIT_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    format!(
        "split-{}-{n}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    )
}

pub fn normalize_pane_tree(node: PaneNode) -> PaneNode {
    match node {
        PaneNode::Leaf { .. } => node,
        PaneNode::Split {
            id,
            dir,
            ratio,
            first,
            second,
        } => PaneNode::Split {
            id: if id.is_empty() { new_split_id() } else { id },
            dir,
            ratio: if ratio > 0.0 && ratio < 1.0 && ratio.is_finite() {
                ratio
            } else {
                0.5
            },
            first: Box::new(normalize_pane_tree(*first)),
            second: Box::new(normalize_pane_tree(*second)),
        },
    }
}

pub fn count_leaves(node: &PaneNode) -> usize {
    match node {
        PaneNode::Leaf { .. } => 1,
        PaneNode::Split { first, second, .. } => count_leaves(first) + count_leaves(second),
    }
}

pub fn collect_leaves(node: &PaneNode) -> Vec<&PaneNode> {
    match node {
        PaneNode::Leaf { .. } => vec![node],
        PaneNode::Split { first, second, .. } => {
            let mut out = collect_leaves(first);
            out.extend(collect_leaves(second));
            out
        }
    }
}

pub fn first_leaf_id(node: &PaneNode) -> &str {
    match node {
        PaneNode::Leaf { pane_id, .. } => pane_id,
        PaneNode::Split { first, .. } => first_leaf_id(first),
    }
}

pub fn find_leaf<'a>(node: &'a PaneNode, pane_id: &str) -> Option<&'a PaneNode> {
    match node {
        PaneNode::Leaf { pane_id: id, .. } if id == pane_id => Some(node),
        PaneNode::Leaf { .. } => None,
        PaneNode::Split { first, second, .. } => {
            find_leaf(first, pane_id).or_else(|| find_leaf(second, pane_id))
        }
    }
}

pub fn split_leaf(
    node: PaneNode,
    pane_id: &str,
    new_leaf: PaneNode,
    dir: SplitDir,
    place_new: Place,
) -> PaneNode {
    match node {
        PaneNode::Leaf {
            pane_id: ref id, ..
        } if id == pane_id => {
            let (first, second) = match place_new {
                Place::Before => (new_leaf, node),
                Place::After => (node, new_leaf),
            };
            PaneNode::Split {
                id: new_split_id(),
                dir,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            }
        }
        PaneNode::Leaf { .. } => node,
        PaneNode::Split {
            id,
            dir: d,
            ratio,
            first,
            second,
        } => PaneNode::Split {
            id,
            dir: d,
            ratio,
            first: Box::new(split_leaf(
                *first,
                pane_id,
                new_leaf.clone(),
                dir,
                place_new,
            )),
            second: Box::new(split_leaf(*second, pane_id, new_leaf, dir, place_new)),
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Before,
    After,
}

/// Remove a leaf; surviving sibling collapses into the parent slot.
pub fn remove_leaf(node: PaneNode, pane_id: &str) -> Option<PaneNode> {
    match node {
        PaneNode::Leaf {
            pane_id: ref id, ..
        } => {
            if id == pane_id {
                None
            } else {
                Some(node)
            }
        }
        PaneNode::Split {
            id,
            dir,
            ratio,
            first,
            second,
        } => {
            if matches!(&*first, PaneNode::Leaf { pane_id: pid, .. } if pid == pane_id) {
                return Some(*second);
            }
            if matches!(&*second, PaneNode::Leaf { pane_id: pid, .. } if pid == pane_id) {
                return Some(*first);
            }
            match (remove_leaf(*first, pane_id), remove_leaf(*second, pane_id)) {
                (None, None) => None,
                (Some(f), Some(s)) => Some(PaneNode::Split {
                    id,
                    dir,
                    ratio,
                    first: Box::new(f),
                    second: Box::new(s),
                }),
                (Some(f), None) => Some(f),
                (None, Some(s)) => Some(s),
            }
        }
    }
}

pub fn update_split_ratio(node: PaneNode, split_id: &str, ratio: f64) -> PaneNode {
    if !ratio.is_finite() {
        return node;
    }
    let ratio = ratio.clamp(0.1, 0.9);
    match node {
        PaneNode::Leaf { .. } => node,
        PaneNode::Split {
            id,
            dir,
            ratio: old,
            first,
            second,
        } => {
            if id == split_id {
                return PaneNode::Split {
                    id,
                    dir,
                    ratio,
                    first,
                    second,
                };
            }
            if find_split(&first, split_id) {
                PaneNode::Split {
                    id,
                    dir,
                    ratio: old,
                    first: Box::new(update_split_ratio(*first, split_id, ratio)),
                    second,
                }
            } else if find_split(&second, split_id) {
                PaneNode::Split {
                    id,
                    dir,
                    ratio: old,
                    first,
                    second: Box::new(update_split_ratio(*second, split_id, ratio)),
                }
            } else {
                PaneNode::Split {
                    id,
                    dir,
                    ratio: old,
                    first,
                    second,
                }
            }
        }
    }
}

fn find_split(node: &PaneNode, split_id: &str) -> bool {
    match node {
        PaneNode::Leaf { .. } => false,
        PaneNode::Split {
            id, first, second, ..
        } => id == split_id || find_split(first, split_id) || find_split(second, split_id),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridArea {
    pub row_start: f64,
    pub row_end: f64,
    pub col_start: f64,
    pub col_end: f64,
}

/// Map every leaf to 0..1 fractions of the container (flat layout).
pub fn layout_panes(root: &PaneNode) -> HashMap<String, GridArea> {
    let mut areas = HashMap::new();
    walk(root, 0.0, 1.0, 0.0, 1.0, &mut areas);
    areas
}

fn walk(
    node: &PaneNode,
    r0: f64,
    r1: f64,
    c0: f64,
    c1: f64,
    areas: &mut HashMap<String, GridArea>,
) {
    match node {
        PaneNode::Leaf { pane_id, .. } => {
            areas.insert(
                pane_id.clone(),
                GridArea {
                    row_start: r0,
                    row_end: r1,
                    col_start: c0,
                    col_end: c1,
                },
            );
        }
        PaneNode::Split {
            dir,
            ratio,
            first,
            second,
            ..
        } => match dir {
            SplitDir::Horizontal => {
                let m = r0 + (r1 - r0) * ratio.clamp(0.1, 0.9);
                walk(first, r0, m, c0, c1, areas);
                walk(second, m, r1, c0, c1, areas);
            }
            SplitDir::Vertical => {
                let m = c0 + (c1 - c0) * ratio.clamp(0.1, 0.9);
                walk(first, r0, r1, c0, m, areas);
                walk(second, r0, r1, m, c1, areas);
            }
        },
    }
}

pub fn total_panes(tabs: &[TabState]) -> usize {
    tabs.iter().map(|t| count_leaves(&t.root)).sum()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    pub title: String,
    #[serde(
        default,
        rename = "customTitle",
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub root: PaneNode,
}

/// True when a tab is pinned and must not be closed until unpinned.
pub fn tab_is_pinned(tab: &TabState) -> bool {
    tab.pinned == Some(true)
}

/// Named preset tab colors. Stored as `#RRGGBB` so a shared `session.json`
/// stays a plain hex string for the Electron app.
pub const TAB_COLOR_PRESETS: &[(&str, &str)] = &[
    ("Red", "#E06C75"),
    ("Orange", "#D19A66"),
    ("Yellow", "#E5C07B"),
    ("Green", "#98C379"),
    ("Cyan", "#56B6C2"),
    ("Blue", "#61AFEF"),
    ("Purple", "#C678DD"),
];

/// Accept a preset `#RRGGBB` (case-insensitive). Empty input clears the color.
/// Non-preset values return `None` and must not be written.
pub fn sanitize_tab_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let needle = trimmed.trim_start_matches('#');
    if needle.len() != 6 || !needle.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = format!("#{}", needle.to_ascii_uppercase());
    TAB_COLOR_PRESETS
        .iter()
        .find(|(_, value)| value.eq_ignore_ascii_case(&hex))
        .map(|(_, value)| (*value).to_string())
}

/// Parse a stored tab color for painting. Presets and any other `#RRGGBB` both
/// paint; an unparseable value stays stored and renders as no tint.
pub fn parse_tab_color_hex(raw: &str) -> Option<u32> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

/// Preset name for a stored color, used on the chip accessibility label.
pub fn tab_color_name(raw: &str) -> Option<&'static str> {
    let hex = format!(
        "#{}",
        raw.trim().trim_start_matches('#').to_ascii_uppercase()
    );
    TAB_COLOR_PRESETS
        .iter()
        .find(|(_, value)| *value == hex)
        .map(|(name, _)| *name)
}

/// Longest custom tab title stored in `session.json`.
pub const MAX_CUSTOM_TITLE_CHARS: usize = 128;

/// Trim, drop control characters, and cap a user-entered tab title.
/// Empty input clears the custom title so the shell/profile title shows again.
pub fn sanitize_custom_title(raw: &str) -> Option<String> {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        out.push(ch);
        if out.chars().count() >= MAX_CUSTOM_TITLE_CHARS {
            break;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub const SESSION_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub tabs: Vec<TabState>,
}

pub fn migrate_session(state: &mut SessionState) {
    if state.version < SESSION_SCHEMA_VERSION {
        state.version = SESSION_SCHEMA_VERSION;
    }
    if state.tabs.is_empty() {
        *state = SessionState::default();
    }
}

pub fn load_session(path: &Path) -> SessionState {
    let Ok(text) = fs::read_to_string(path) else {
        return SessionState::default();
    };
    match serde_json::from_str::<SessionState>(&text) {
        Ok(mut state) => {
            migrate_session(&mut state);
            state
        }
        Err(_) => SessionState::default(),
    }
}

pub fn save_session(path: &Path, state: &SessionState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = state.clone();
    migrate_session(&mut out);
    let text = serde_json::to_string_pretty(&out)?;
    fs::write(path, text)
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            version: 1,
            tabs: vec![TabState {
                title: "Shell".into(),
                custom_title: None,
                pinned: None,
                color: None,
                root: PaneNode::leaf(new_pane_id()),
            }],
        }
    }
}

pub fn can_add_pane(tabs: &[TabState], tab_index: usize) -> Result<(), &'static str> {
    if tabs.len() > MAX_TABS {
        return Err("too many tabs");
    }
    if total_panes(tabs) >= MAX_TOTAL_PANES {
        return Err("pane budget exceeded");
    }
    if let Some(tab) = tabs.get(tab_index)
        && count_leaves(&tab.root) >= MAX_PANES_PER_TAB
    {
        return Err("too many panes in this tab");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_remove_roundtrip() {
        let a = PaneNode::leaf("a");
        let b = PaneNode::leaf("b");
        let split = split_leaf(a, "a", b, SplitDir::Vertical, Place::After);
        assert_eq!(count_leaves(&split), 2);
        let areas = layout_panes(&split);
        assert!(areas.contains_key("a"));
        assert!(areas.contains_key("b"));
        let back = remove_leaf(split, "b").unwrap();
        assert_eq!(count_leaves(&back), 1);
        assert_eq!(first_leaf_id(&back), "a");
    }

    #[test]
    fn ratio_clamped() {
        let split = PaneNode::Split {
            id: "s1".into(),
            dir: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneNode::leaf("a")),
            second: Box::new(PaneNode::leaf("b")),
        };
        let next = update_split_ratio(split, "s1", 0.95);
        match next {
            PaneNode::Split { ratio, .. } => assert!((ratio - 0.9).abs() < 1e-9),
            _ => panic!("expected split"),
        }
        let nan = update_split_ratio(
            PaneNode::Split {
                id: "s1".into(),
                dir: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(PaneNode::leaf("a")),
                second: Box::new(PaneNode::leaf("b")),
            },
            "s1",
            f64::NAN,
        );
        match nan {
            PaneNode::Split { ratio, .. } => assert!((ratio - 0.5).abs() < 1e-9),
            _ => panic!("expected split"),
        }
    }

    #[test]
    fn session_json_roundtrip() {
        let s = SessionState::default();
        let j = serde_json::to_string(&s).unwrap();
        let back: SessionState = serde_json::from_str(&j).unwrap();
        assert_eq!(back.version, 1);
        assert_eq!(back.tabs.len(), 1);
    }

    #[test]
    fn custom_title_and_pinned_round_trip() {
        let state = SessionState {
            version: SESSION_SCHEMA_VERSION,
            tabs: vec![TabState {
                title: "Shell".into(),
                custom_title: Some("deploy".into()),
                pinned: Some(true),
                color: None,
                root: PaneNode::leaf("p1"),
            }],
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"customTitle\":\"deploy\""));
        assert!(json.contains("\"pinned\":true"));
        let back: SessionState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs[0].custom_title.as_deref(), Some("deploy"));
        assert!(tab_is_pinned(&back.tabs[0]));
    }

    #[test]
    fn sanitize_custom_title_trims_and_caps() {
        assert_eq!(sanitize_custom_title("  build  ").as_deref(), Some("build"));
        assert_eq!(sanitize_custom_title("\n\t"), None);
        assert_eq!(sanitize_custom_title(""), None);
        let long = "x".repeat(MAX_CUSTOM_TITLE_CHARS + 8);
        let capped = sanitize_custom_title(&long).expect("capped");
        assert_eq!(capped.chars().count(), MAX_CUSTOM_TITLE_CHARS);
        assert_eq!(sanitize_custom_title("a\u{0007}b").as_deref(), Some("ab"));
    }

    #[test]
    fn sanitize_tab_color_accepts_presets_and_clears() {
        assert_eq!(
            sanitize_tab_color("  #e06c75  ").as_deref(),
            Some("#E06C75")
        );
        assert_eq!(sanitize_tab_color("61AFEF").as_deref(), Some("#61AFEF"));
        assert_eq!(sanitize_tab_color(""), None);
        assert_eq!(sanitize_tab_color("   "), None);
        assert_eq!(sanitize_tab_color("#ABCDEF"), None);
        assert_eq!(sanitize_tab_color("not-a-color"), None);
        assert_eq!(parse_tab_color_hex("#abcdef"), Some(0xabcdef));
        assert_eq!(parse_tab_color_hex("nope"), None);
        assert_eq!(tab_color_name("#98c379"), Some("Green"));
        assert_eq!(tab_color_name("#abcdef"), None);
    }

    #[test]
    fn tab_color_round_trip_keeps_foreign_hex() {
        let state = SessionState {
            version: SESSION_SCHEMA_VERSION,
            tabs: vec![TabState {
                title: "Shell".into(),
                custom_title: None,
                pinned: None,
                color: Some("#ABCDEF".into()),
                root: PaneNode::leaf("p1"),
            }],
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"color\":\"#ABCDEF\""));
        let back: SessionState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs[0].color.as_deref(), Some("#ABCDEF"));
    }

    #[test]
    fn missing_session_version_keeps_tabs() {
        let json = r#"{"tabs":[{"title":"Shell","root":{"kind":"leaf","paneId":"p1"}}]}"#;
        let mut state: SessionState = serde_json::from_str(json).unwrap();
        assert_eq!(state.version, 0);
        assert_eq!(state.tabs.len(), 1);
        migrate_session(&mut state);
        assert_eq!(state.version, SESSION_SCHEMA_VERSION);
        assert_eq!(state.tabs[0].root, PaneNode::leaf("p1"));
    }

    #[test]
    fn load_session_migrates_file_without_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        fs::write(
            &path,
            r#"{"tabs":[{"title":"Shell","root":{"kind":"leaf","paneId":"keep-me"}}]}"#,
        )
        .unwrap();
        let loaded = load_session(&path);
        assert_eq!(loaded.version, SESSION_SCHEMA_VERSION);
        assert_eq!(loaded.tabs.len(), 1);
        assert_eq!(first_leaf_id(&loaded.tabs[0].root), "keep-me");
    }
}
