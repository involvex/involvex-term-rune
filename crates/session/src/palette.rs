//! Command-palette ranking (fuzzy subsequence) and MRU persistence.

use serde_json::Value;
use std::fs;
use std::path::Path;

const MRU_MAX: usize = 40;

/// Ranked subsequence score (higher = better). `None` if needle does not match.
pub fn score_fuzzy(haystack: &str, needle: &str) -> Option<i32> {
    let h = haystack.to_ascii_lowercase();
    let n = needle.trim().to_ascii_lowercase();
    if n.is_empty() {
        return Some(0);
    }
    if h.is_empty() {
        return None;
    }

    let h_bytes = h.as_bytes();
    let mut score = 0i32;
    let mut hi = 0usize;
    let mut consecutive = 0i32;
    let mut first = None;
    for ch in n.bytes() {
        let rest = h_bytes.get(hi..)?;
        let found = rest.iter().position(|&b| b == ch)?;
        let at = hi + found;
        if first.is_none() {
            first = Some(at);
        }
        if found == 0 && consecutive > 0 {
            consecutive += 1;
            score += consecutive * 4;
        } else {
            consecutive = 1;
            score += 1;
            if found > 0 {
                score -= (found as i32).min(3);
            }
        }
        hi = at + 1;
    }
    let first = first.unwrap_or(0) as i32;
    score += (24 - first).max(0);
    let h_len = h.chars().count() as i32;
    let n_len = n.chars().count() as i32;
    score -= (h_len - n_len).min(12);
    Some(score)
}

pub struct RankedItem<T> {
    pub item: T,
    pub score: i32,
}

/// Filter + rank. Empty needle keeps MRU order then original order.
pub fn filter_commands<T>(
    items: Vec<T>,
    filter: &str,
    mru: &[String],
    id: impl Fn(&T) -> &str,
    title: impl Fn(&T) -> &str,
    hint: impl Fn(&T) -> &str,
) -> Vec<T> {
    let needle = filter.trim();
    if needle.is_empty() {
        if mru.is_empty() {
            return items;
        }
        let rank: Vec<(&str, usize)> = mru.iter().map(|s| s.as_str()).zip(0..).collect();
        let mut items = items;
        items.sort_by_key(|a| {
            rank.iter()
                .find(|(rid, _)| *rid == id(a))
                .map(|(_, i)| *i)
                .unwrap_or(usize::MAX)
        });
        return items;
    }

    let mut scored: Vec<RankedItem<T>> = Vec::new();
    for item in items {
        let title_score = score_fuzzy(title(&item), needle);
        let hint_score = score_fuzzy(hint(&item), needle);
        if title_score.is_none() && hint_score.is_none() {
            continue;
        }
        let mut score = title_score.map(|s| s * 10 + 50).unwrap_or(0) + hint_score.unwrap_or(0);
        if mru.iter().any(|m| m == id(&item)) {
            score += 5;
        }
        scored.push(RankedItem { item, score });
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.score));
    scored.into_iter().map(|s| s.item).collect()
}

pub fn load_palette_mru(path: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    parsed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .take(MRU_MAX)
        .collect()
}

pub fn remember_palette_command(path: &Path, id: &str) -> Vec<String> {
    let mut next: Vec<String> = load_palette_mru(path)
        .into_iter()
        .filter(|x| x != id)
        .collect();
    next.insert(0, id.to_string());
    next.truncate(MRU_MAX);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(&next) {
        let _ = fs::write(path, text);
    }
    next
}

pub fn palette_mru_path() -> std::path::PathBuf {
    super::settings::config_dir().join("palette-mru.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    struct Cmd {
        id: &'static str,
        title: &'static str,
        hint: &'static str,
    }

    fn cmds() -> Vec<Cmd> {
        vec![
            Cmd {
                id: "new-tab",
                title: "New tab",
                hint: "Ctrl+Shift+T",
            },
            Cmd {
                id: "settings",
                title: "Open settings",
                hint: "Ctrl+,",
            },
            Cmd {
                id: "git",
                title: "Checkout: main",
                hint: "local",
            },
        ]
    }

    fn rank(items: Vec<Cmd>, filter: &str, mru: &[&str]) -> Vec<&'static str> {
        let mru: Vec<String> = mru.iter().map(|s| (*s).to_string()).collect();
        filter_commands(items, filter, &mru, |c| c.id, |c| c.title, |c| c.hint)
            .into_iter()
            .map(|c| c.id)
            .collect()
    }

    #[test]
    fn empty_filter_keeps_order_then_mru() {
        assert_eq!(rank(cmds(), "", &[]), vec!["new-tab", "settings", "git"]);
        assert_eq!(
            rank(cmds(), "", &["settings", "new-tab"]),
            vec!["settings", "new-tab", "git"]
        );
    }

    #[test]
    fn fuzzy_title_outranks_hint() {
        let ids = rank(cmds(), "set", &[]);
        assert_eq!(ids[0], "settings");
        let ids = rank(cmds(), "ctrl", &[]);
        assert!(ids.contains(&"new-tab"));
        assert!(ids.contains(&"settings"));
    }

    #[test]
    fn mru_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("mru.json");
        let next = remember_palette_command(&path, "a");
        let next = {
            let _ = next;
            remember_palette_command(&path, "b")
        };
        assert_eq!(next, vec!["b".to_string(), "a".to_string()]);
        assert_eq!(load_palette_mru(&path), next);
    }
}
