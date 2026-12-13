//! OpenCode session poll + launch helpers (type into the pane).

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpencodeSession {
    pub id: String,
    pub title: String,
    pub directory: String,
    pub updated: u64,
    pub created: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpencodeStatus {
    pub available: bool,
    pub session_count: usize,
    pub latest: Option<OpencodeSession>,
    pub project_match: bool,
    pub sessions: Vec<OpencodeSession>,
    pub truncated: bool,
}

static AVAIL: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
static STATUS: Mutex<Option<(String, Instant, OpencodeStatus)>> = Mutex::new(None);

const AVAIL_TTL: Duration = Duration::from_secs(60);
const STATUS_TTL: Duration = Duration::from_secs(4);
pub const FOOTER_LIMIT: usize = 10;

fn norm_path(p: &str) -> String {
    p.trim_end_matches(['/', '\\']).to_ascii_lowercase()
}

pub fn opencode_available() -> bool {
    let mut g = AVAIL.lock();
    if let Some((at, v)) = *g
        && at.elapsed() < AVAIL_TTL
    {
        return v;
    }
    let ok = if cfg!(windows) {
        Command::new("where.exe")
            .arg("opencode")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        Command::new("which")
            .arg("opencode")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    *g = Some((Instant::now(), ok));
    ok
}

fn parse_sessions(stdout: &str) -> Vec<OpencodeSession> {
    let Ok(raw) = serde_json::from_str::<serde_json::Value>(stdout) else {
        return Vec::new();
    };
    let Some(arr) = raw.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|row| {
            let r = row.as_object()?;
            let id = r.get("id")?.as_str()?.to_string();
            if id.is_empty() {
                return None;
            }
            Some(OpencodeSession {
                id,
                title: r
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("(untitled)")
                    .to_string(),
                directory: r
                    .get("directory")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                updated: r.get("updated").and_then(|v| v.as_u64()).unwrap_or(0),
                created: r.get("created").and_then(|v| v.as_u64()).unwrap_or(0),
            })
        })
        .collect()
}

pub fn get_opencode_status(cwd: &str, limit: usize) -> OpencodeStatus {
    let key = format!("{cwd}|{limit}");
    {
        let g = STATUS.lock();
        if let Some((k, at, st)) = g.as_ref()
            && k == &key
            && at.elapsed() < STATUS_TTL
        {
            return st.clone();
        }
    }

    if !opencode_available() {
        let st = OpencodeStatus::default();
        *STATUS.lock() = Some((key, Instant::now(), st.clone()));
        return st;
    }

    let out = Command::new("opencode")
        .args(["session", "list", "--json"])
        .output();
    let mut sessions = match out {
        Ok(o) if o.status.success() => parse_sessions(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    };
    sessions.sort_by_key(|a| std::cmp::Reverse(a.updated));
    let truncated = sessions.len() > limit;
    if sessions.len() > limit {
        sessions.truncate(limit);
    }

    let cwd_n = norm_path(cwd);
    let project = sessions.iter().find(|s| {
        !s.directory.is_empty() && {
            let d = norm_path(&s.directory);
            cwd_n == d || cwd_n.starts_with(&(d.clone() + std::path::MAIN_SEPARATOR_STR)) || {
                Path::new(cwd).starts_with(Path::new(&s.directory))
            }
        }
    });

    let project_match = project.is_some();
    let latest = project.cloned().or_else(|| sessions.first().cloned());
    let st = OpencodeStatus {
        available: true,
        session_count: sessions.len(),
        latest,
        project_match,
        sessions,
        truncated,
    };
    *STATUS.lock() = Some((key, Instant::now(), st.clone()));
    st
}

/// Bytes to write into the focused pane to launch or continue OpenCode.
pub fn launch_command(session_id: Option<&str>) -> String {
    match session_id {
        Some(id) if !id.is_empty() => format!("opencode -s {id}\r"),
        _ => "opencode\r".into(),
    }
}

/// Soft interrupt then launch (Ctrl+C, brief pause left to caller).
pub fn interrupt_bytes() -> &'static [u8] {
    b"\x03"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_commands() {
        assert_eq!(launch_command(None), "opencode\r");
        assert_eq!(launch_command(Some("ses_1")), "opencode -s ses_1\r");
    }
}
