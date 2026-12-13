//! Second-instance argv parsing (sp / nt), matching Electron cliArgs.ts.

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

/// Parse argv tokens after the executable (and after Electron's packaged offset).
pub fn parse_cli_args(args: &[String]) -> Option<CliCommand> {
    if args.is_empty() {
        return None;
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];

    let is_split = matches!(cmd, "sp" | "split");
    let is_new = matches!(cmd, "nt" | "st" | "new-tab");
    if !is_split && !is_new {
        return None;
    }

    let mut dir: Option<String> = None;
    let mut profile: Option<String> = None;
    let mut direction = SplitDirection::Vertical;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "-H" | "--horizontal" => direction = SplitDirection::Horizontal,
            "-V" | "--vertical" => direction = SplitDirection::Vertical,
            "-d" | "--dir" => {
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
}
