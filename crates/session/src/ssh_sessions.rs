//! Saved SSH sessions (PuTTY-style connect presets).
//! Lives at `~/.involvex-term/ssh-sessions.json`, separate from
//! `settings.json` so the Electron settings round-trip is untouched.
//! Never stores passwords or passphrases — only where to find a key.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const SSH_SESSIONS_SCHEMA_VERSION: u32 = 1;

static SSH_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshSession {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default)]
    pub user: String,
    /// `password` | `key` | `agent` | `keyboard` | `none`
    #[serde(default = "default_auth_kind")]
    pub auth_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn default_ssh_port() -> u16 {
    22
}

fn default_auth_kind() -> String {
    "password".into()
}

impl SshSession {
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.clone()
        } else if !self.user.trim().is_empty() {
            format!("{}@{}", self.user, self.host)
        } else {
            self.host.clone()
        }
    }

    pub fn is_blank(&self) -> bool {
        self.host.trim().is_empty()
    }
}

pub fn new_ssh_session_id() -> String {
    let n = SSH_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    format!(
        "ssh-{}-{n}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    )
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SshSessionsState {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub sessions: Vec<SshSession>,
}

pub fn ssh_sessions_path() -> PathBuf {
    super::settings::config_dir().join("ssh-sessions.json")
}

fn sanitize(mut sessions: Vec<SshSession>) -> Vec<SshSession> {
    let mut seen = std::collections::HashSet::new();
    sessions.retain(|s| {
        if s.host.trim().is_empty() {
            return false;
        }
        if s.port == 0 {
            return false;
        }
        if s.id.is_empty() {
            return false;
        }
        seen.insert(s.id.clone())
    });
    sessions
}

pub fn migrate_ssh_sessions(state: &mut SshSessionsState) {
    if state.version < SSH_SESSIONS_SCHEMA_VERSION {
        state.version = SSH_SESSIONS_SCHEMA_VERSION;
    }
    state.sessions = sanitize(std::mem::take(&mut state.sessions));
}

pub fn load_ssh_sessions(path: &Path) -> SshSessionsState {
    let mut state = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<SshSessionsState>(&text).unwrap_or_default(),
        Err(_) => SshSessionsState::default(),
    };
    migrate_ssh_sessions(&mut state);
    state
}

pub fn save_ssh_sessions(path: &Path, state: &SshSessionsState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = state.clone();
    migrate_ssh_sessions(&mut out);
    let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into());
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).or_else(|_| {
        fs::copy(&tmp, path)?;
        fs::remove_file(&tmp)
    })?;
    Ok(())
}

/// Parse a PuTTY-style quick-connect target: `[user@]host[:port]`.
/// Bracketed IPv6 (`[::1]:2222`) and a bare IPv6 address are accepted.
/// Returns `(user, host, port)` with user/port defaults applied by caller.
pub fn parse_quick_connect(text: &str) -> Option<(Option<String>, String, u16)> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let (user, rest) = match text.split_once('@') {
        Some((u, r)) if !u.is_empty() && !r.is_empty() => (Some(u.to_string()), r),
        _ => (None, text),
    };
    if let Some(stripped) = rest.strip_prefix('[') {
        let (host, after) = stripped.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None => 22,
        };
        return Some((user, host.to_string(), port));
    }
    // Bare IPv6 has several colons and no port.
    if rest.matches(':').count() >= 2 {
        return Some((user, rest.to_string(), 22));
    }
    match rest.split_once(':') {
        Some((host, p)) => {
            if host.is_empty() {
                return None;
            }
            Some((user, host.to_string(), p.parse().ok()?))
        }
        None => Some((user, rest.to_string(), 22)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_and_migration() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("ssh-sessions.json");
        let state = SshSessionsState {
            version: 0,
            sessions: vec![SshSession {
                id: "s1".into(),
                name: "Prod".into(),
                host: "example.com".into(),
                port: 2222,
                user: "deploy".into(),
                auth_kind: "key".into(),
                key_path: Some(r"C:\keys\prod.ppk".into()),
                remote_dir: None,
                folder: None,
                color: None,
            }],
        };
        save_ssh_sessions(&path, &state).unwrap();
        let loaded = load_ssh_sessions(&path);
        assert_eq!(loaded.version, SSH_SESSIONS_SCHEMA_VERSION);
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.sessions[0].title(), "Prod");
    }

    #[test]
    fn missing_file_and_bad_rows_sanitize() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nope.json");
        assert!(load_ssh_sessions(&path).sessions.is_empty());
        fs::write(
            &path,
            r#"{"sessions":[
                {"id":"","host":"x"},
                {"id":"a","host":""},
                {"id":"b","host":"ok.example","port":0},
                {"id":"c","host":"good.example"}
            ]}"#,
        )
        .unwrap();
        let loaded = load_ssh_sessions(&path);
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.sessions[0].id, "c");
        assert_eq!(loaded.sessions[0].port, 22);
        assert_eq!(loaded.sessions[0].auth_kind, "password");
    }

    #[test]
    fn quick_connect_parsing() {
        assert_eq!(
            parse_quick_connect("user@host.example"),
            Some((Some("user".into()), "host.example".into(), 22))
        );
        assert_eq!(
            parse_quick_connect("host.example:2200"),
            Some((None, "host.example".into(), 2200))
        );
        assert_eq!(
            parse_quick_connect("user@[::1]:2222"),
            Some((Some("user".into()), "::1".into(), 2222))
        );
        assert_eq!(
            parse_quick_connect("2001:db8::1"),
            Some((None, "2001:db8::1".into(), 22))
        );
        assert_eq!(parse_quick_connect(""), None);
        assert_eq!(parse_quick_connect("two words"), None);
        assert_eq!(parse_quick_connect("host:notaport"), None);
    }
}
