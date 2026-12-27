//! Machine-local shell memory: recent directories, recent commands, and an
//! optional clipboard ring. Lives at `~/.involvex-term/shell-memory.json`
//! (shared with Electron; clipboard ring stays local, never in gist sync).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const RECENT_DIRS_CAP: usize = 15;
pub const RECENT_COMMANDS_CAP: usize = 50;
pub const CLIPBOARD_RING_CAP: usize = 50;
pub const PALETTE_RECENT_CMDS: usize = 16;
pub const PALETTE_RECENT_DIRS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellMemoryState {
    #[serde(default)]
    pub version: u32,
    #[serde(default, rename = "recentDirs")]
    pub recent_dirs: Vec<String>,
    #[serde(default, rename = "recentCommands")]
    pub recent_commands: Vec<String>,
    /// Newest first. Written to disk only when clipboard persist is on.
    #[serde(default, rename = "clipboardRing")]
    pub clipboard_ring: Vec<String>,
    /// Index for Ctrl+Shift+V cycling; `-1` means the next cycle starts at 0.
    #[serde(skip)]
    pub clip_cycle: i32,
    /// Characters written by the last history paste, used to replace on repress.
    #[serde(skip)]
    pub history_paste_len: usize,
}

impl Default for ShellMemoryState {
    fn default() -> Self {
        Self {
            version: 0,
            recent_dirs: Vec::new(),
            recent_commands: Vec::new(),
            clipboard_ring: Vec::new(),
            clip_cycle: -1,
            history_paste_len: 0,
        }
    }
}

pub fn shell_memory_path() -> PathBuf {
    super::settings::config_dir().join("shell-memory.json")
}

fn normalize_path_key(p: &str) -> String {
    let t = p.trim();
    if t.is_empty() {
        return String::new();
    }
    if cfg!(windows) {
        t.replace('/', "\\").to_ascii_lowercase()
    } else {
        t.to_string()
    }
}

fn only_controls(s: &str) -> bool {
    s.chars().all(|c| (c as u32) <= 0x1f)
}

fn sanitize_loaded(mut raw: ShellMemoryState) -> ShellMemoryState {
    if raw.version < 1 {
        raw.version = 1;
    }
    raw.recent_dirs = raw
        .recent_dirs
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .take(RECENT_DIRS_CAP)
        .collect();
    raw.recent_commands = raw
        .recent_commands
        .into_iter()
        .filter(|c| !c.trim().is_empty())
        .take(RECENT_COMMANDS_CAP)
        .collect();
    raw.clipboard_ring = raw
        .clipboard_ring
        .into_iter()
        .filter(|c| !c.trim().is_empty())
        .take(CLIPBOARD_RING_CAP)
        .collect();
    raw.clip_cycle = -1;
    raw.history_paste_len = 0;
    raw
}

/// Load dirs, commands, and any persisted clipboard ring. Caller decides
/// whether to keep the ring (clipboard persist on) or drop it for this session.
pub fn load_shell_memory(path: &Path) -> ShellMemoryState {
    let Ok(text) = fs::read_to_string(path) else {
        return ShellMemoryState {
            version: 1,
            ..Default::default()
        };
    };
    let Ok(raw) = serde_json::from_str::<ShellMemoryState>(&text) else {
        return ShellMemoryState {
            version: 1,
            ..Default::default()
        };
    };
    sanitize_loaded(raw)
}

pub fn save_shell_memory(
    path: &Path,
    state: &ShellMemoryState,
    persist_clipboard: bool,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = serde_json::Map::new();
    out.insert("version".into(), serde_json::json!(1));
    out.insert(
        "recentDirs".into(),
        serde_json::json!(
            state
                .recent_dirs
                .iter()
                .take(RECENT_DIRS_CAP)
                .cloned()
                .collect::<Vec<_>>()
        ),
    );
    out.insert(
        "recentCommands".into(),
        serde_json::json!(
            state
                .recent_commands
                .iter()
                .take(RECENT_COMMANDS_CAP)
                .cloned()
                .collect::<Vec<_>>()
        ),
    );
    if persist_clipboard {
        out.insert(
            "clipboardRing".into(),
            serde_json::json!(
                state
                    .clipboard_ring
                    .iter()
                    .filter(|c| !c.trim().is_empty())
                    .take(CLIPBOARD_RING_CAP)
                    .cloned()
                    .collect::<Vec<_>>()
            ),
        );
    }
    let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into());
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).or_else(|_| {
        fs::copy(&tmp, path)?;
        fs::remove_file(&tmp)
    })?;
    Ok(())
}

pub fn record_recent_dir(state: &mut ShellMemoryState, cwd: &str) {
    let next = cwd.trim();
    if next.is_empty() {
        return;
    }
    let key = normalize_path_key(next);
    state.recent_dirs = std::iter::once(next.to_string())
        .chain(
            state
                .recent_dirs
                .iter()
                .filter(|d| normalize_path_key(d) != key)
                .cloned(),
        )
        .take(RECENT_DIRS_CAP)
        .collect();
}

pub fn record_recent_command(state: &mut ShellMemoryState, command: &str) {
    let next = command.trim();
    if next.is_empty() || only_controls(next) {
        return;
    }
    state.recent_commands = std::iter::once(next.to_string())
        .chain(
            state
                .recent_commands
                .iter()
                .filter(|c| c.as_str() != next)
                .cloned(),
        )
        .take(RECENT_COMMANDS_CAP)
        .collect();
}

/// Existing directories only, newest first. Drops missing paths and persists if pruned.
pub fn list_recent_dirs(state: &mut ShellMemoryState) -> Vec<String> {
    let mut kept = Vec::new();
    let mut changed = false;
    for d in &state.recent_dirs {
        let path = Path::new(d);
        if path.is_dir() {
            kept.push(d.clone());
        } else {
            changed = true;
        }
    }
    if changed {
        state.recent_dirs = kept.clone();
    }
    kept.into_iter().take(RECENT_DIRS_CAP).collect()
}

pub fn list_recent_commands(state: &ShellMemoryState) -> Vec<String> {
    state
        .recent_commands
        .iter()
        .take(RECENT_COMMANDS_CAP)
        .cloned()
        .collect()
}

/// Push text the app copied or pasted into the ring. Newest first, cap 50.
pub fn record_clipboard(state: &mut ShellMemoryState, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    if state.clipboard_ring.first().map(String::as_str) == Some(text) {
        return;
    }
    state.clipboard_ring = std::iter::once(text.to_string())
        .chain(
            state
                .clipboard_ring
                .iter()
                .filter(|c| c.as_str() != text)
                .cloned(),
        )
        .take(CLIPBOARD_RING_CAP)
        .collect();
    state.clip_cycle = -1;
}

pub fn list_clipboard_ring(state: &ShellMemoryState) -> Vec<String> {
    state
        .clipboard_ring
        .iter()
        .take(CLIPBOARD_RING_CAP)
        .cloned()
        .collect()
}

/// Advance the ring and return the next older clip (or `None` if empty).
/// First press after a new push returns `clips[0]`; later presses walk older.
pub fn cycle_clipboard(state: &mut ShellMemoryState) -> Option<String> {
    if state.clipboard_ring.is_empty() {
        return None;
    }
    let last = (state.clipboard_ring.len() as i32) - 1;
    state.clip_cycle = (state.clip_cycle + 1).min(last);
    state.clipboard_ring.get(state.clip_cycle as usize).cloned()
}

/// Reset cycle cursor after a normal paste of the system clipboard.
pub fn reset_clipboard_cycle(state: &mut ShellMemoryState) {
    state.clip_cycle = -1;
    state.history_paste_len = 0;
}

/// Drop a loaded ring when persist is off, matching Electron's load gate.
pub fn apply_clipboard_persist(state: &mut ShellMemoryState, persist: bool) {
    if !persist {
        state.clipboard_ring.clear();
        state.clip_cycle = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn commands_dedupe_newest_first() {
        let mut s = ShellMemoryState::default();
        record_recent_command(&mut s, "git status");
        record_recent_command(&mut s, "bun test");
        record_recent_command(&mut s, "git status");
        assert_eq!(
            list_recent_commands(&s),
            vec!["git status".to_string(), "bun test".to_string()]
        );
    }

    #[test]
    fn dirs_dedupe_and_roundtrip() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let mut s = ShellMemoryState::default();
        record_recent_dir(&mut s, a.to_str().unwrap());
        record_recent_dir(&mut s, b.to_str().unwrap());
        record_recent_dir(&mut s, a.to_str().unwrap());
        let listed = list_recent_dirs(&mut s);
        assert_eq!(listed[0], a.to_str().unwrap());
        assert_eq!(listed.len(), 2);

        let path = dir.path().join("shell-memory.json");
        save_shell_memory(&path, &s, false).unwrap();
        let loaded = load_shell_memory(&path);
        assert_eq!(loaded.recent_dirs.len(), 2);
        assert_eq!(loaded.recent_commands.len(), 0);
    }

    #[test]
    fn skips_control_only_commands() {
        let mut s = ShellMemoryState::default();
        record_recent_command(&mut s, "\r\n");
        record_recent_command(&mut s, "  ");
        assert!(list_recent_commands(&s).is_empty());
    }

    #[test]
    fn missing_version_migrates_to_v1() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("shell-memory.json");
        fs::write(&path, r#"{"recentCommands":["git status"]}"#).unwrap();
        let loaded = load_shell_memory(&path);
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.recent_commands, vec!["git status".to_string()]);
        save_shell_memory(&path, &loaded, false).unwrap();
        let again = load_shell_memory(&path);
        assert_eq!(again.version, 1);
    }

    #[test]
    fn clipboard_ring_dedupes_newest_first_and_caps() {
        let mut s = ShellMemoryState::default();
        record_clipboard(&mut s, "one");
        record_clipboard(&mut s, "two");
        record_clipboard(&mut s, "one");
        assert_eq!(
            list_clipboard_ring(&s),
            vec!["one".to_string(), "two".to_string()]
        );
        record_clipboard(&mut s, "  ");
        assert_eq!(list_clipboard_ring(&s).len(), 2);
        for i in 0..CLIPBOARD_RING_CAP + 5 {
            record_clipboard(&mut s, &format!("clip-{i}"));
        }
        assert_eq!(s.clipboard_ring.len(), CLIPBOARD_RING_CAP);
        assert_eq!(
            s.clipboard_ring[0],
            format!("clip-{}", CLIPBOARD_RING_CAP + 4)
        );
    }

    #[test]
    fn clipboard_cycle_walks_older_then_sticks() {
        let mut s = ShellMemoryState::default();
        record_clipboard(&mut s, "a");
        record_clipboard(&mut s, "b");
        record_clipboard(&mut s, "c");
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("c"));
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("b"));
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("a"));
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("a"));
        reset_clipboard_cycle(&mut s);
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("c"));
        record_clipboard(&mut s, "d");
        assert_eq!(cycle_clipboard(&mut s).as_deref(), Some("d"));
    }

    #[test]
    fn clipboard_ring_roundtrip_when_persist_on() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("shell-memory.json");
        let mut s = ShellMemoryState::default();
        record_recent_command(&mut s, "git status");
        record_clipboard(&mut s, "copied");
        record_clipboard(&mut s, "pasted");
        save_shell_memory(&path, &s, true).unwrap();
        let loaded = load_shell_memory(&path);
        assert_eq!(
            loaded.clipboard_ring,
            vec!["pasted".to_string(), "copied".to_string()]
        );
        assert_eq!(loaded.recent_commands, vec!["git status".to_string()]);
        assert_eq!(loaded.clip_cycle, -1);
    }

    #[test]
    fn clipboard_ring_omitted_when_persist_off() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("shell-memory.json");
        fs::write(
            &path,
            r#"{"version":1,"recentDirs":[],"recentCommands":["git status"],"clipboardRing":["keep-me"]}"#,
        )
        .unwrap();
        let mut loaded = load_shell_memory(&path);
        assert_eq!(loaded.clipboard_ring, vec!["keep-me".to_string()]);
        save_shell_memory(&path, &loaded, false).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("clipboardRing"));
        assert!(!text.contains("keep-me"));
        apply_clipboard_persist(&mut loaded, false);
        assert!(loaded.clipboard_ring.is_empty());
    }

    #[test]
    fn save_preserves_electron_clipboard_ring_when_persist_on() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("shell-memory.json");
        fs::write(
            &path,
            r#"{"version":1,"recentDirs":[],"recentCommands":["bun test"],"clipboardRing":["from-electron"]}"#,
        )
        .unwrap();
        let mut loaded = load_shell_memory(&path);
        record_recent_command(&mut loaded, "git status");
        save_shell_memory(&path, &loaded, true).unwrap();
        let again = load_shell_memory(&path);
        assert_eq!(again.clipboard_ring, vec!["from-electron".to_string()]);
        assert_eq!(
            again.recent_commands,
            vec!["git status".to_string(), "bun test".to_string()]
        );
    }
}
