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
    fn absolutize_relative_dir_against_base() {
        let base = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let out = absolutize_cli_args(&args(&["nt", "-d", "."]), &base);
        assert_eq!(out[1], "-d");
        assert!(Path::new(&out[2]).is_absolute() || out[2].ends_with('.'));
        assert!(out[2].contains("work"));
    }
}
