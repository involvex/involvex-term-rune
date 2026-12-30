//! Machine-local shell memory: recent directories + recent commands.
//! Lives at `~/.involvex-term/shell-memory.json` (shared with Electron).
//! Portable gist export/import lives in `settings_sync` and never includes
//! `clipboardRing`. Rune's live clipboard history is `clipboard-ring.json`.
//! This file still round-trips Electron `clipboardRing` so a Rune save does not drop it.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const RECENT_DIRS_CAP: usize = 15;
pub const RECENT_COMMANDS_CAP: usize = 50;
pub const PALETTE_RECENT_CMDS: usize = 16;
pub const PALETTE_RECENT_DIRS: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ShellMemoryState {
    #[serde(default)]
    pub version: u32,
    #[serde(default, rename = "recentDirs")]
    pub recent_dirs: Vec<String>,
    #[serde(default, rename = "recentCommands")]
    pub recent_commands: Vec<String>,
    /// Electron overlap key. Rune does not use this as the live ring.
    #[serde(
        default,
        rename = "clipboardRing",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub clipboard_ring: Vec<String>,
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

pub fn load_shell_memory(path: &Path) -> ShellMemoryState {
    let Ok(text) = fs::read_to_string(path) else {
        return ShellMemoryState {
            version: 1,
            ..Default::default()
        };
    };
    let Ok(mut raw) = serde_json::from_str::<ShellMemoryState>(&text) else {
        return ShellMemoryState {
            version: 1,
            ..Default::default()
        };
    };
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
        .take(super::clipboard_ring::CLIPBOARD_RING_CAP)
        .collect();
    raw
}

pub fn save_shell_memory(path: &Path, state: &ShellMemoryState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let out = ShellMemoryState {
        version: 1,
        recent_dirs: state
            .recent_dirs
            .iter()
            .take(RECENT_DIRS_CAP)
            .cloned()
            .collect(),
        recent_commands: state
            .recent_commands
            .iter()
            .take(RECENT_COMMANDS_CAP)
            .cloned()
            .collect(),
        clipboard_ring: state
            .clipboard_ring
            .iter()
            .filter(|c| !c.trim().is_empty())
            .take(super::clipboard_ring::CLIPBOARD_RING_CAP)
            .cloned()
            .collect(),
    };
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
        save_shell_memory(&path, &s).unwrap();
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
        save_shell_memory(&path, &loaded).unwrap();
        let again = load_shell_memory(&path);
        assert_eq!(again.version, 1);
    }

    #[test]
    fn save_preserves_electron_clipboard_ring() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("shell-memory.json");
        fs::write(
            &path,
            r#"{"version":1,"recentDirs":[],"recentCommands":["bun test"],"clipboardRing":["from-electron"]}"#,
        )
        .unwrap();
        let loaded = load_shell_memory(&path);
        assert_eq!(loaded.clipboard_ring, vec!["from-electron".to_string()]);
        save_shell_memory(&path, &loaded).unwrap();
        let again = load_shell_memory(&path);
        assert_eq!(again.clipboard_ring, vec!["from-electron".to_string()]);
        assert_eq!(again.recent_commands, vec!["bun test".to_string()]);
    }
}
