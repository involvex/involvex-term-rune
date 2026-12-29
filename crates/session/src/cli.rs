//! Second-instance argv parsing (sp / nt), matching Electron cliArgs.ts.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Split {
        direction: SplitDirection,
        dir: Option<String>,
        profile: Option<String>,
    },
    NewTab {
        dir: Option<String>,
        profile: Option<String>,
    },
    /// `ssh://[user@]host[:port][/path]` — open an SSH terminal tab.
    OpenSsh(SshUrl),
    /// `sftp://[user@]host[:port][/path]` — open the SFTP explorer.
    OpenSftp(SshUrl),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshUrl {
    /// `ssh` or `sftp` (lowercase).
    pub scheme: String,
    pub user: Option<String>,
    pub host: String,
    pub port: u16,
    /// Percent-decoded path (leading `/` kept), empty when absent.
    pub path: String,
}

impl SshUrl {
    pub fn is_sftp(&self) -> bool {
        self.scheme == "sftp"
    }

    pub fn default_port(&self) -> u16 {
        match self.scheme.as_str() {
            "sftp" => 22,
            _ => 22,
        }
    }
}

/// Decode `%XX` escapes; invalid escapes stay literal. `+` is kept literal
/// (it is not a space outside form encoding).
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `ssh://[user@]host[:port][/path]` and the `sftp://` form.
/// The user part is percent-encoded (`john%40corp` means user `john@corp`),
/// matching OpenSSH/PuTTY link handling.
pub fn parse_ssh_url(text: &str) -> Option<SshUrl> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let rest_of = |prefix: &str| {
        lower
            .strip_prefix(prefix)
            .map(|r| &text[text.len() - r.len()..])
    };
    let found = [
        ("sftp", rest_of("sftp://")),
        ("ssh", rest_of("ssh://")),
        // Treat scp:// links as SFTP explorer targets.
        ("sftp", rest_of("scp://")),
    ]
    .into_iter()
    .find_map(|(scheme, rest)| rest.map(|rest| (scheme, rest)));
    let (scheme, rest) = found?;
    if rest.is_empty() {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, String::new()),
    };
    if authority.is_empty() {
        return None;
    }
    let (user, hostport) = match authority.split_once('@') {
        Some((u, h)) if !u.is_empty() && !h.is_empty() => {
            (Some(percent_decode(u)), h)
        }
        _ => (None, authority),
    };
    let (host, port) = if let Some(stripped) = hostport.strip_prefix('[') {
        let (h, after) = stripped.split_once(']')?;
        let p = match after.strip_prefix(':') {
            Some(p) => p.parse::<u16>().ok()?,
            None => 22,
        };
        (h.to_string(), p)
    } else if hostport.matches(':').count() >= 2 {
        (hostport.to_string(), 22)
    } else {
        match hostport.split_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()?),
            None => (hostport.to_string(), 22),
        }
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    Some(SshUrl {
        scheme: scheme.to_string(),
        user,
        host: percent_decode(&host),
        port,
        path: percent_decode(&path),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

/// Parse argv tokens after the executable.
///
/// Accepts the `@involvex/term` / Electron commands: `sp` / `split-pane` and
/// `nt` / `st` / `new-tab`, with `-d` / `--startingDirectory`, `-p` /
/// `--profile`, and `-H` / `-V`. Command names are case-insensitive. `sp`
/// defaults to a horizontal split, matching Electron and the CLI README.
pub fn parse_cli_args(args: &[String]) -> Option<CliCommand> {
    if args.is_empty() {
        return None;
    }
    if let Some(url) = parse_ssh_url(&args[0]) {
        return Some(if url.is_sftp() {
            CliCommand::OpenSftp(url)
        } else {
            CliCommand::OpenSsh(url)
        });
    }
    let cmd = args[0].to_ascii_lowercase();
    let rest = &args[1..];

    let is_split = matches!(cmd.as_str(), "sp" | "split" | "split-pane");
    let is_new = matches!(cmd.as_str(), "nt" | "st" | "new-tab");
    if !is_split && !is_new {
        return None;
    }

    let mut dir: Option<String> = None;
    let mut profile: Option<String> = None;
    let mut direction = SplitDirection::Horizontal;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "-H" | "--horizontal" => direction = SplitDirection::Horizontal,
            "-V" | "--vertical" => direction = SplitDirection::Vertical,
            "-d" | "--dir" | "--startingDirectory" => {
                i += 1;
                if i < rest.len() {
                    dir = Some(rest[i].clone());
                }
            }
            "-p" | "--profile" => {
                i += 1;
                if i < rest.len() {
                    profile = Some(rest[i].clone());
                }
            }
            other if other.starts_with('-') => {}
            other if dir.is_none() => dir = Some(other.to_string()),
            _ => {}
        }
        i += 1;
    }

    if is_split {
        Some(CliCommand::Split {
            direction,
            dir,
            profile,
        })
    } else {
        Some(CliCommand::NewTab { dir, profile })
    }
}

/// Resolve a relative `-d` path against `base`. Absolute paths are unchanged.
pub fn absolutize_cli_dir(dir: &str, base: &Path) -> String {
    let path = PathBuf::from(dir);
    if path.is_absolute() {
        dir.to_string()
    } else {
        base.join(path).to_string_lossy().into_owned()
    }
}

/// Absolutize `-d` / `--startingDirectory` values the way `@involvex/term` does.
pub fn absolutize_cli_args(args: &[String], base: &Path) -> Vec<String> {
    let mut out = args.to_vec();
    let mut i = 1;
    while i < out.len() {
        if matches!(out[i].as_str(), "-d" | "--dir" | "--startingDirectory") {
            if let Some(next) = out.get(i + 1).cloned() {
                out[i + 1] = absolutize_cli_dir(&next, base);
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

/// JSON line payload forwarded from a second instance to the primary window.
pub fn encode_ipc_argv(args: &[String]) -> String {
    serde_json::to_string(args).unwrap_or_else(|_| "[]".into())
}

/// Decode a forwarded argv payload. Invalid JSON yields an empty list.
pub fn decode_ipc_argv(payload: &str) -> Vec<String> {
    serde_json::from_str(payload.trim()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parse_split_horizontal() {
        let c = parse_cli_args(&args(&["sp", "-H", "-d", "C:\\repos"])).unwrap();
        assert_eq!(
            c,
            CliCommand::Split {
                direction: SplitDirection::Horizontal,
                dir: Some("C:\\repos".into()),
                profile: None,
            }
        );
    }

    #[test]
    fn parse_split_defaults_to_horizontal() {
        let c = parse_cli_args(&args(&["sp"])).unwrap();
        assert_eq!(
            c,
            CliCommand::Split {
                direction: SplitDirection::Horizontal,
                dir: None,
                profile: None,
            }
        );
    }

    #[test]
    fn parse_split_pane_alias_and_vertical() {
        let c = parse_cli_args(&args(&[
            "SPLIT-PANE",
            "-V",
            "--startingDirectory",
            "D:\\repos",
            "--profile",
            "pwsh",
        ]))
        .unwrap();
        assert_eq!(
            c,
            CliCommand::Split {
                direction: SplitDirection::Vertical,
                dir: Some("D:\\repos".into()),
                profile: Some("pwsh".into()),
            }
        );
    }

    #[test]
    fn parse_new_tab() {
        let c = parse_cli_args(&args(&["nt", "-p", "pwsh"])).unwrap();
        assert_eq!(
            c,
            CliCommand::NewTab {
                dir: None,
                profile: Some("pwsh".into()),
            }
        );
    }

    #[test]
    fn parse_new_tab_aliases() {
        assert!(matches!(
            parse_cli_args(&args(&["st", "-d", "."])),
            Some(CliCommand::NewTab { .. })
        ));
        assert!(matches!(
            parse_cli_args(&args(&["new-tab"])),
            Some(CliCommand::NewTab { .. })
        ));
    }

    #[test]
    fn parse_rejects_plain_launch() {
        assert!(parse_cli_args(&[]).is_none());
        assert!(parse_cli_args(&args(&["start"])).is_none());
    }

    #[test]
    fn ipc_round_trip_preserves_argv() {
        let raw = args(&["nt", "-d", r"C:\repos", "-p", "pwsh"]);
        let encoded = encode_ipc_argv(&raw);
        assert_eq!(decode_ipc_argv(&encoded), raw);
        assert!(decode_ipc_argv("not-json").is_empty());
    }

    #[test]
    fn parse_ssh_and_sftp_urls() {
        assert_eq!(
            parse_ssh_url("ssh://user@host.example:2222/home/u"),
            Some(SshUrl {
                scheme: "ssh".into(),
                user: Some("user".into()),
                host: "host.example".into(),
                port: 2222,
                path: "/home/u".into(),
            })
        );
        assert_eq!(
            parse_ssh_url("sftp://host.example/var/www"),
            Some(SshUrl {
                scheme: "sftp".into(),
                user: None,
                host: "host.example".into(),
                port: 22,
                path: "/var/www".into(),
            })
        );
        // Percent-encoded user and path.
        let url = parse_ssh_url("ssh://john%40corp@host/my%20dir").expect("url");
        assert_eq!(url.user.as_deref(), Some("john@corp"));
        assert_eq!(url.path, "/my dir");
        // Bracketed IPv6 with port, bare IPv6 without.
        let url = parse_ssh_url("ssh://u@[2001:db8::1]:2200").expect("url");
        assert_eq!(url.host, "2001:db8::1");
        assert_eq!(url.port, 2200);
        let url = parse_ssh_url("sftp://2001:db8::2/share").expect("url");
        assert_eq!(url.host, "2001:db8::2");
        assert_eq!(url.port, 22);
        assert_eq!(url.path, "/share");
        // Scheme case-insensitive; scp maps to sftp explorer.
        assert!(parse_ssh_url("SSH://h").is_some());
        assert_eq!(parse_ssh_url("scp://router/etc").unwrap().scheme, "sftp");
        // Rejects junk.
        assert_eq!(parse_ssh_url("http://h"), None);
        assert_eq!(parse_ssh_url("ssh://"), None);
        assert_eq!(parse_ssh_url("ssh://h:notaport"), None);
        assert_eq!(parse_ssh_url("ssh://h:0"), None);
    }

    #[test]
    fn parse_cli_accepts_url_first_token() {
        assert!(matches!(
            parse_cli_args(&args(&["sftp://u@h:22/data"])),
            Some(CliCommand::OpenSftp(ref u)) if u.host == "h" && u.path == "/data"
        ));
        assert!(matches!(
            parse_cli_args(&args(&["ssh://h"])),
            Some(CliCommand::OpenSsh(_))
        ));
        // URLs survive absolutize untouched (only -d values are rewritten).
        let base = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let out = absolutize_cli_args(&args(&["sftp://u@h/data"]), &base);
        assert_eq!(out[0], "sftp://u@h/data");
    }

    #[test]
    fn absolutize_relative_dir_against_base() {
        let base = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let out = absolutize_cli_args(&args(&["nt", "-d", "."]), &base);
        assert_eq!(out[1], "-d");
        assert!(Path::new(&out[2]).is_absolute() || out[2].ends_with('.'));
        assert!(out[2].contains("work"));
    }
}
