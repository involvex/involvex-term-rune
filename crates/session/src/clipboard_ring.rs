//! Machine-local clipboard copy ring.
//! Lives at `~/.involvex-term/clipboard-ring.json`. Persist only when
//! `terminal.clipboardPersist` is on. Never written into gist sync or
//! `shell-memory.json`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const CLIPBOARD_RING_CAP: usize = 50;
pub const CLIPBOARD_ENTRY_MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipboardRingState {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<String>,
}

pub fn clipboard_ring_path() -> PathBuf {
    super::settings::config_dir().join("clipboard-ring.json")
}

fn clip_text(text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    if text.len() <= CLIPBOARD_ENTRY_MAX_BYTES {
        return Some(text.to_string());
    }
    let mut end = CLIPBOARD_ENTRY_MAX_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let clipped = &text[..end];
    if clipped.trim().is_empty() {
        None
    } else {
        Some(clipped.to_string())
    }
}

fn sanitize_entries(entries: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(next) = clip_text(&entry) else {
            continue;
        };
        if out.iter().any(|e| e == &next) {
            continue;
        }
        out.push(next);
        if out.len() >= CLIPBOARD_RING_CAP {
            break;
        }
    }
    out
}

pub fn load_clipboard_ring(path: &Path) -> ClipboardRingState {
    let Ok(text) = fs::read_to_string(path) else {
        return ClipboardRingState {
            version: 1,
            ..Default::default()
        };
    };
    let Ok(mut raw) = serde_json::from_str::<ClipboardRingState>(&text) else {
        return ClipboardRingState {
            version: 1,
            ..Default::default()
        };
    };
    if raw.version < 1 {
        raw.version = 1;
    }
    raw.entries = sanitize_entries(raw.entries);
    raw
}

pub fn save_clipboard_ring(path: &Path, state: &ClipboardRingState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let out = ClipboardRingState {
        version: 1,
        entries: sanitize_entries(state.entries.clone()),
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

pub fn clear_persisted_clipboard_ring(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Newest first. Dedupes, skips blank text, and caps count plus entry size.
pub fn record_clipboard(entries: &mut Vec<String>, text: &str) {
    let Some(next) = clip_text(text) else {
        return;
    };
    *entries = std::iter::once(next.clone())
        .chain(entries.iter().filter(|c| c.as_str() != next).cloned())
        .take(CLIPBOARD_RING_CAP)
        .collect();
}

pub fn list_clipboard_ring(entries: &[String]) -> Vec<String> {
    entries.iter().take(CLIPBOARD_RING_CAP).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn records_newest_first_and_dedupes() {
        let mut ring = Vec::new();
        record_clipboard(&mut ring, "alpha");
        record_clipboard(&mut ring, "beta");
        record_clipboard(&mut ring, "alpha");
        assert_eq!(list_clipboard_ring(&ring), vec!["alpha", "beta"]);
    }

    #[test]
    fn skips_blank_and_caps() {
        let mut ring = Vec::new();
        record_clipboard(&mut ring, "  ");
        record_clipboard(&mut ring, "");
        assert!(ring.is_empty());
        for i in 0..(CLIPBOARD_RING_CAP + 5) {
            record_clipboard(&mut ring, &format!("clip-{i}"));
        }
        assert_eq!(ring.len(), CLIPBOARD_RING_CAP);
        assert_eq!(ring[0], format!("clip-{}", CLIPBOARD_RING_CAP + 4));
    }

    #[test]
    fn caps_entry_bytes_on_char_boundary() {
        let mut ring = Vec::new();
        let huge = "x".repeat(CLIPBOARD_ENTRY_MAX_BYTES + 32);
        record_clipboard(&mut ring, &huge);
        assert_eq!(ring[0].len(), CLIPBOARD_ENTRY_MAX_BYTES);
    }

    #[test]
    fn persist_roundtrip_and_missing_version() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("clipboard-ring.json");
        let mut state = ClipboardRingState::default();
        record_clipboard(&mut state.entries, "one");
        record_clipboard(&mut state.entries, "two");
        save_clipboard_ring(&path, &state).unwrap();
        let loaded = load_clipboard_ring(&path);
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.entries, vec!["two".to_string(), "one".to_string()]);

        fs::write(&path, r#"{"entries":["kept"]}"#).unwrap();
        let migrated = load_clipboard_ring(&path);
        assert_eq!(migrated.version, 1);
        assert_eq!(migrated.entries, vec!["kept".to_string()]);
    }

    #[test]
    fn clear_persisted_removes_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("clipboard-ring.json");
        save_clipboard_ring(
            &path,
            &ClipboardRingState {
                version: 1,
                entries: vec!["secret".into()],
            },
        )
        .unwrap();
        clear_persisted_clipboard_ring(&path);
        assert!(!path.exists());
        let loaded = load_clipboard_ring(&path);
        assert!(loaded.entries.is_empty());
    }
}
