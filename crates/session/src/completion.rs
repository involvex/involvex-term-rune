//! Completion-alert helpers shared with the Electron `completionSound` path rules.

const AUDIO_EXTS: &[&str] = &["wav", "mp3", "ogg", "m4a", "aac", "webm", "flac"];

/// True when `path` looks like a local audio file the completion player may open.
pub fn is_completion_sound_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(ext) = trimmed.rsplit('.').next() else {
        return false;
    };
    if ext.len() == trimmed.len() {
        return false;
    }
    AUDIO_EXTS
        .iter()
        .any(|known| ext.eq_ignore_ascii_case(known))
}

/// Spoken line for a background pane. Empty labels fall back to the Electron wording.
pub fn completion_speech_text(label: &str) -> String {
    let label = label.trim();
    if label.is_empty() {
        "Background pane finished".into()
    } else {
        format!("{label} finished")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_common_audio_extensions() {
        assert!(is_completion_sound_path(r"C:\sounds\done.wav"));
        assert!(is_completion_sound_path("/tmp/ping.mp3"));
        assert!(is_completion_sound_path("notify.ogg"));
        assert!(is_completion_sound_path("  clip.FLAC  "));
    }

    #[test]
    fn rejects_empty_and_non_audio_paths() {
        assert!(!is_completion_sound_path(""));
        assert!(!is_completion_sound_path("   "));
        assert!(!is_completion_sound_path(r"C:\notes\readme.txt"));
        assert!(!is_completion_sound_path("no-extension"));
    }

    #[test]
    fn speech_text_uses_label_or_fallback() {
        assert_eq!(completion_speech_text("pwsh"), "pwsh finished");
        assert_eq!(completion_speech_text("  "), "Background pane finished");
    }
}
