//! Opt-in speech and sound for a background-pane BEL.

use std::fs;
use std::path::Path;

use rune::{AudioClip, AudioClipPlayer, SpeechOptions};
use session::{completion_speech_text, is_completion_sound_path};

use crate::State;

const MAX_SOUND_BYTES: u64 = 8 * 1024 * 1024;

impl State {
    pub(crate) fn completion_alerts_armed(&self) -> bool {
        self.settings.terminal.completion_bell
            || self.settings.terminal.completion_speech
            || !self.settings.terminal.completion_sound.trim().is_empty()
    }

    pub(crate) fn announce_background_completion(&mut self, pane_id: &str) {
        let label = self.completion_label(pane_id);
        if self.settings.terminal.completion_speech {
            self.speak_completion(&label);
        }
        let path = self.settings.terminal.completion_sound.clone();
        if !path.trim().is_empty() {
            self.play_completion_sound(&path);
        }
    }

    fn completion_label(&self, pane_id: &str) -> String {
        for tab in &self.tabs {
            if !leaf_has_pane(&tab.root, pane_id) {
                continue;
            }
            if let Some(custom) = tab
                .custom_title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                return custom.to_string();
            }
            let title = tab.title.trim();
            if !title.is_empty() {
                return title.to_string();
            }
            break;
        }
        "Background pane".into()
    }

    fn speak_completion(&mut self, label: &str) {
        let speech = self.speech_handle();
        speech.stop();
        let _ = speech.speak(completion_speech_text(label), &SpeechOptions::new());
    }

    fn speech_handle(&mut self) -> rune::Speech {
        if self.speech.is_none() {
            #[cfg(test)]
            {
                self.speech = Some(rune::Speech::fake(&self.speech_fake));
            }
            #[cfg(not(test))]
            {
                self.speech = Some(rune::Speech::new());
            }
        }
        self.speech.clone().expect("speech handle")
    }

    fn play_completion_sound(&mut self, path: &str) {
        let Some(clip) = load_completion_clip(path) else {
            return;
        };
        let opened = if cfg!(test) {
            AudioClipPlayer::open_silent(clip)
        } else {
            AudioClipPlayer::open(clip)
        };
        let Ok(player) = opened else {
            return;
        };
        player.play();
        self.completion_player = Some(player);
    }
}

fn leaf_has_pane(node: &session::PaneNode, pane_id: &str) -> bool {
    match node {
        session::PaneNode::Leaf { pane_id: id, .. } => id == pane_id,
        session::PaneNode::Split { first, second, .. } => {
            leaf_has_pane(first, pane_id) || leaf_has_pane(second, pane_id)
        }
    }
}

fn load_completion_clip(path: &str) -> Option<AudioClip> {
    if !is_completion_sound_path(path) {
        return None;
    }
    let path = Path::new(path.trim());
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SOUND_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    AudioClip::decode(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use session::{PaneNode, TabState};

    fn tab(title: &str, pane: &str) -> TabState {
        TabState {
            title: title.into(),
            custom_title: None,
            pinned: None,
            color: None,
            root: PaneNode::leaf(pane),
        }
    }

    #[test]
    fn speech_announces_background_label() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        state.tabs = vec![tab("build", "pane-a")];
        state.settings.terminal.completion_speech = true;
        state.announce_background_completion("pane-a");
        let spoken = state.speech_fake.spoken();
        assert_eq!(spoken.len(), 1);
        assert_eq!(spoken[0].text, "build finished");
    }

    #[test]
    fn speech_stays_quiet_when_opt_in_is_off() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        state.tabs = vec![tab("build", "pane-a")];
        state.settings.terminal.completion_speech = false;
        state.announce_background_completion("pane-a");
        assert!(state.speech_fake.spoken().is_empty());
    }

    #[test]
    fn custom_title_wins_for_speech() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        let mut named = tab("pwsh", "pane-a");
        named.custom_title = Some("deploy".into());
        state.tabs = vec![named];
        state.settings.terminal.completion_speech = true;
        state.announce_background_completion("pane-a");
        assert_eq!(state.speech_fake.spoken()[0].text, "deploy finished");
    }

    #[test]
    fn invalid_sound_path_is_ignored() {
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        state.play_completion_sound(r"C:\notes\readme.txt");
        assert!(state.completion_player.is_none());
        state.play_completion_sound("");
        assert!(state.completion_player.is_none());
    }

    #[test]
    fn wav_sound_starts_a_silent_player() {
        let path = std::env::temp_dir().join("involvex-completion-done.wav");
        fs::write(&path, silent_wav()).expect("wav");
        let mut state = State {
            bootstrapped: true,
            spawn_cli_panes: false,
            ..State::default()
        };
        state.play_completion_sound(path.to_str().expect("utf8"));
        let started = state.completion_player.is_some();
        let _ = fs::remove_file(&path);
        assert!(started);
    }

    fn silent_wav() -> Vec<u8> {
        // 8-bit mono PCM, 8 kHz, 8 silent samples.
        let samples = [128u8; 8];
        let data_len = samples.len() as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&samples);
        out
    }
}
