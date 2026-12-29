//! Trusted SSH host keys (TOFU store).
//! Lives at `~/.involvex-term/ssh-known-hosts.json`. Entries are keyed by
//! `(host, port)` and matched on algorithm + SHA256 fingerprint string as
//! presented by russh (`SHA256:…`).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const KNOWN_HOSTS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHost {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    #[serde(default)]
    pub first_seen_ms: u64,
    #[serde(default)]
    pub updated_ms: u64,
}

fn default_port() -> u16 {
    22
}

impl KnownHost {
    pub fn matches_key(&self, algorithm: &str, fingerprint: &str) -> bool {
        self.algorithm == algorithm && self.fingerprint == fingerprint
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KnownHostsState {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub hosts: Vec<KnownHost>,
}

pub fn known_hosts_path() -> PathBuf {
    super::settings::config_dir().join("ssh-known-hosts.json")
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn migrate_known_hosts(state: &mut KnownHostsState) {
    if state.version < KNOWN_HOSTS_SCHEMA_VERSION {
        state.version = KNOWN_HOSTS_SCHEMA_VERSION;
    }
    state.hosts.retain(|h| {
        !h.host.trim().is_empty()
            && h.port != 0
            && !h.algorithm.is_empty()
            && !h.fingerprint.is_empty()
    });
}

pub fn load_known_hosts(path: &Path) -> KnownHostsState {
    let mut state = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<KnownHostsState>(&text).unwrap_or_default(),
        Err(_) => KnownHostsState::default(),
    };
    migrate_known_hosts(&mut state);
    state
}

pub fn save_known_hosts(path: &Path, state: &KnownHostsState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = state.clone();
    migrate_known_hosts(&mut out);
    let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into());
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).or_else(|_| {
        fs::copy(&tmp, path)?;
        fs::remove_file(&tmp)
    })?;
    Ok(())
}

impl KnownHostsState {
    pub fn lookup(&self, host: &str, port: u16) -> Option<&KnownHost> {
        self.hosts
            .iter()
            .find(|h| h.host.eq_ignore_ascii_case(host) && h.port == port)
    }

    /// Record (or replace) the trusted key for `(host, port)`.
    pub fn trust(&mut self, host: &str, port: u16, algorithm: &str, fingerprint: &str) {
        let now = now_ms();
        if let Some(existing) = self
            .hosts
            .iter_mut()
            .find(|h| h.host.eq_ignore_ascii_case(host) && h.port == port)
        {
            existing.algorithm = algorithm.to_string();
            existing.fingerprint = fingerprint.to_string();
            existing.updated_ms = now;
            return;
        }
        self.hosts.push(KnownHost {
            host: host.to_string(),
            port,
            algorithm: algorithm.to_string(),
            fingerprint: fingerprint.to_string(),
            first_seen_ms: now,
            updated_ms: now,
        });
    }

    pub fn forget_all(&mut self) {
        self.hosts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn trust_lookup_and_replace() {
        let mut state = KnownHostsState::default();
        state.trust("Example.COM", 22, "ssh-ed25519", "SHA256:aaa");
        let found = state.lookup("example.com", 22).expect("found");
        assert!(found.matches_key("ssh-ed25519", "SHA256:aaa"));
        assert!(!found.matches_key("ssh-rsa", "SHA256:aaa"));
        assert!(state.lookup("example.com", 2222).is_none());

        state.trust("example.com", 22, "ssh-ed25519", "SHA256:bbb");
        assert_eq!(state.hosts.len(), 1);
        assert!(
            state
                .lookup("example.com", 22)
                .unwrap()
                .matches_key("ssh-ed25519", "SHA256:bbb")
        );

        state.forget_all();
        assert!(state.hosts.is_empty());
    }

    #[test]
    fn roundtrip_and_migration() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("ssh-known-hosts.json");
        let mut state = KnownHostsState::default();
        state.trust("h.example", 22, "ssh-ed25519", "SHA256:xyz");
        save_known_hosts(&path, &state).unwrap();
        let loaded = load_known_hosts(&path);
        assert_eq!(loaded.version, KNOWN_HOSTS_SCHEMA_VERSION);
        assert_eq!(loaded.hosts.len(), 1);

        fs::write(
            &path,
            r#"{"hosts":[{"host":"","port":22,"algorithm":"a","fingerprint":"f"},{"host":"ok","port":22,"algorithm":"a","fingerprint":"f"}]}"#,
        )
        .unwrap();
        let migrated = load_known_hosts(&path);
        assert_eq!(migrated.hosts.len(), 1);
        assert_eq!(migrated.version, KNOWN_HOSTS_SCHEMA_VERSION);
    }
}
