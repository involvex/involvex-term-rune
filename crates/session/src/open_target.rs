//! Open a classified URL, mailto, or local path with a hidden helper process.

use crate::process::command;
use crate::term_links::{HitKind, classify_text, path_for_open};

fn has_controls(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Returns false when the target is empty, contains controls, or is not a URL/path/email.
pub fn open_target(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || has_controls(trimmed) {
        return false;
    }
    let Some(hit) = classify_text(trimmed) else {
        return false;
    };
    match hit.kind {
        HitKind::Url | HitKind::Email => spawn_open(&hit.text),
        HitKind::Path => spawn_open(&path_for_open(&hit.text)),
    }
}

fn spawn_open(target: &str) -> bool {
    if target.is_empty() || has_controls(target) {
        return false;
    }
    #[cfg(windows)]
    {
        command("explorer").arg(target).spawn().is_ok()
    }
    #[cfg(not(windows))]
    {
        command("xdg-open").arg(target).spawn().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_plain_text_and_controls() {
        assert!(!open_target("git status"));
        assert!(!open_target("https://example.com/\u{0007}foo"));
        assert!(!open_target(""));
    }
}
