//! OSC 7 / 633 / 9;9 cwd sniffing (ported from involvex-term cwdTracker).

use std::collections::HashMap;
use std::sync::Mutex;

const MAX_PENDING: usize = 4096;

static PENDING: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn pending_map() -> std::sync::MutexGuard<'static, Option<HashMap<String, String>>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

fn map_mut(guard: &mut Option<HashMap<String, String>>) -> &mut HashMap<String, String> {
    guard.get_or_insert_with(HashMap::new)
}

pub fn clear_pending(pane_id: &str) {
    let mut g = pending_map();
    if let Some(m) = g.as_mut() {
        m.remove(pane_id);
    }
}

fn normalize_win_path(mut s: String) -> String {
    if !cfg!(windows) {
        return s;
    }
    s = s.replace('/', "\\");
    // Strip stray leading backslash before drive letter: \C:\x -> C:\x
    if s.len() >= 3 {
        let bytes = s.as_bytes();
        if bytes[0] == b'\\'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
            && (bytes.len() == 3 || bytes[3] == b'\\')
        {
            return s[1..].to_string();
        }
    }
    s
}

fn decode_uri_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h1), Some(h2)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((h1 << 4) | h2) as u8 as char);
            i += 3;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

pub fn decode_osc_path(p: &str) -> String {
    normalize_win_path(decode_uri_component(p.trim()))
}

pub fn decode_osc9_path(p: &str) -> String {
    let t = p.trim();
    let unquoted = t
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(t);
    normalize_win_path(unquoted.to_string())
}

/// VS Code shell-integration escapes `;` and other specials as `\xHH`.
pub fn decode_osc633_command(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    let cmd_part = raw.split(';').next().unwrap_or("");
    let mut out = String::with_capacity(cmd_part.len());
    let bytes = cmd_part.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1] == b'x'
            && let (Some(h1), Some(h2)) = (
                (bytes[i + 2] as char).to_digit(16),
                (bytes[i + 3] as char).to_digit(16),
            )
        {
            out.push(((h1 << 4) | h2) as u8 as char);
            i += 4;
            continue;
        }
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
            out.push('\\');
            i += 2;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out.trim().to_string()
}

fn incomplete_tail_start(data: &str) -> Option<usize> {
    let i = data.rfind("\x1b]")?;
    let body = &data[i + 2..];
    if data.len() - i > MAX_PENDING {
        return None;
    }
    if body.contains('\x07') || body.contains("\x1b\\") {
        return None;
    }
    const STARTS: &[&str] = &["7;file://", "633;", "9;9;"];
    let ok = STARTS
        .iter()
        .any(|s| s.starts_with(body) || body.starts_with(s));
    if ok { Some(i) } else { None }
}

pub struct CwdSniff {
    pub cwd: Option<String>,
    pub commands: Vec<String>,
    /// Bytes with cwd OSCs stripped (safe to feed a VTE that would otherwise show noise).
    pub cleaned: String,
}

/// Scan pty output for cwd OSCs. Split sequences across chunks are held pending.
pub fn sniff_cwd(pane_id: &str, data: &str) -> CwdSniff {
    if !pending_map()
        .as_ref()
        .map(|m| m.contains_key(pane_id))
        .unwrap_or(false)
        && !data.contains("\x1b]")
    {
        return CwdSniff {
            cwd: None,
            commands: Vec::new(),
            cleaned: data.to_string(),
        };
    }

    let combined = {
        let mut g = pending_map();
        let m = map_mut(&mut g);
        let prior = m.remove(pane_id).unwrap_or_default();
        prior + data
    };

    let (complete, pending_tail) = match incomplete_tail_start(&combined) {
        Some(cut) => (
            combined[..cut].to_string(),
            Some(combined[cut..].to_string()),
        ),
        None => (combined, None),
    };

    {
        let mut g = pending_map();
        let m = map_mut(&mut g);
        if let Some(tail) = pending_tail {
            m.insert(pane_id.to_string(), tail);
        } else {
            m.remove(pane_id);
        }
    }

    sniff_complete(pane_id, &complete)
}

fn sniff_complete(_pane_id: &str, data: &str) -> CwdSniff {
    if !data.contains("\x1b]") {
        return CwdSniff {
            cwd: None,
            commands: Vec::new(),
            cleaned: data.to_string(),
        };
    }

    let mut cwd: Option<String> = None;
    let mut at: isize = -1;
    let mut commands = Vec::new();

    // OSC 7 — match_indices yields the pattern only; slice from data for the payload.
    const OSC7: &str = "\x1b]7;file://";
    for (idx, _) in data.match_indices(OSC7) {
        let body = &data[idx + OSC7.len()..];
        let end = body
            .find('\x07')
            .or_else(|| body.find("\x1b\\"))
            .unwrap_or(body.len());
        let path_part = &body[..end];
        // path starts after optional hostname
        let path = path_part
            .find('/')
            .map(|i| &path_part[i..])
            .unwrap_or(path_part);
        let next = decode_osc_path(path);
        if !next.is_empty() && idx as isize >= at {
            cwd = Some(next);
            at = idx as isize;
        }
    }

    const OSC633_CWD: &str = "\x1b]633;P;Cwd=";
    for (idx, _) in data.match_indices(OSC633_CWD) {
        let body = &data[idx + OSC633_CWD.len()..];
        let end = body
            .find('\x07')
            .or_else(|| body.find("\x1b\\"))
            .unwrap_or(body.len());
        let next = decode_osc_path(&body[..end]);
        if !next.is_empty() && idx as isize >= at {
            cwd = Some(next);
            at = idx as isize;
        }
    }

    const OSC99: &str = "\x1b]9;9;";
    for (idx, _) in data.match_indices(OSC99) {
        let body = &data[idx + OSC99.len()..];
        let end = body
            .find('\x07')
            .or_else(|| body.find("\x1b\\"))
            .unwrap_or(body.len());
        let next = decode_osc9_path(&body[..end]);
        if !next.is_empty() && idx as isize >= at {
            cwd = Some(next);
            at = idx as isize;
        }
    }

    const OSC633_E: &str = "\x1b]633;E";
    for (idx, _) in data.match_indices(OSC633_E) {
        let rest = &data[idx + OSC633_E.len()..];
        let end = rest
            .find('\x07')
            .or_else(|| rest.find("\x1b\\"))
            .unwrap_or(rest.len());
        let body = &rest[..end];
        let cmd_raw = body.strip_prefix(';');
        let cmd = decode_osc633_command(cmd_raw);
        if !cmd.is_empty() {
            commands.push(cmd);
        }
    }

    let cleaned = strip_cwd_oscs(data);
    CwdSniff {
        cwd,
        commands,
        cleaned,
    }
}

fn strip_cwd_oscs(data: &str) -> String {
    let mut out = String::with_capacity(data.len());
    let mut rest = data;
    while let Some(i) = rest.find("\x1b]") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let is_cwd = after.starts_with("7;file://")
            || after.starts_with("633;")
            || after.starts_with("9;9;");
        if !is_cwd {
            out.push_str("\x1b]");
            rest = after;
            continue;
        }
        if let Some(end) = after.find('\x07') {
            rest = &after[end + 1..];
        } else if let Some(end) = after.find("\x1b\\") {
            rest = &after[end + 2..];
        } else {
            // incomplete — keep as-is
            out.push_str("\x1b]");
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_drive_and_escaped_backslash() {
        let p = decode_osc_path("/C%3A%5CUsers%5Ctest");
        assert!(p.contains("C:"), "{p}");
        assert!(p.contains("Users"), "{p}");
    }

    #[test]
    fn decode_osc9_quoted() {
        assert_eq!(decode_osc9_path(r#""C:\repos\app""#), r"C:\repos\app");
    }

    #[test]
    fn decode_633_command_hex_escapes() {
        assert_eq!(decode_osc633_command(Some(r"echo\x20hi;nonce")), "echo hi");
    }

    #[test]
    fn sniff_osc7_updates_cwd() {
        clear_pending("p1");
        let data = "\x1b]7;file://localhost/C%3A/tmp\x07PS> ";
        let s = sniff_cwd("p1", data);
        assert!(
            s.cwd.as_deref().is_some_and(|c| c.contains("tmp")),
            "{:?}",
            s.cwd
        );
        assert!(!s.cleaned.contains("\x1b]7;"));
    }

    #[test]
    fn split_osc_across_chunks() {
        clear_pending("p2");
        let a = sniff_cwd("p2", "hello\x1b]7;file://localhost/C%3A");
        assert!(a.cwd.is_none());
        let b = sniff_cwd("p2", "/work\x07more");
        assert!(
            b.cwd.as_deref().is_some_and(|c| c.contains("work")),
            "{:?}",
            b.cwd
        );
    }

    #[test]
    fn sniff_osc633_e_commands() {
        clear_pending("p633");
        let data =
            "pre\x1b]633;E;bun\\x20test\x07\x1b]633;P;Cwd=/tmp/proj\x07mid\x1b]633;D;0\x07post";
        let s = sniff_cwd("p633", data);
        assert_eq!(s.commands, vec!["bun test".to_string()]);
        assert!(
            s.cwd.as_deref().is_some_and(|c| c.contains("proj")),
            "{:?}",
            s.cwd
        );
        assert!(!s.cleaned.contains("\x1b]633"));
    }
}
