//! Shell profile resolution + OSC cwd spawn hooks.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileKind {
    Pwsh,
    Powershell,
    Cmd,
    Wsl,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellProfile {
    pub id: String,
    pub name: String,
    pub kind: ProfileKind,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct ResolvedProfile {
    pub shell: PathBuf,
    pub args: Vec<String>,
    pub available: bool,
    pub env: Vec<(String, String)>,
}

/// PowerShell prompt wrap that emits OSC 7 with the CWD before the user's prompt.
pub const PWSH_OSC7_INIT: &str = concat!(
    "$__it_pb=(Get-Item function:prompt -EA SilentlyContinue).ScriptBlock;",
    "function global:prompt{",
    "try{[Console]::Write([char]27+']7;file://localhost/'+[uri]::EscapeDataString($PWD.Path)+[char]7)}catch{};",
    "if($__it_pb){&$__it_pb}else{'PS '+$PWD.Path+'> '}}"
);

pub const CMD_OSC9_PROMPT: &str = "prompt $E]9;9;$P$E\\$P$G";

fn exists(p: &Path) -> bool {
    p.exists()
}

fn find_pwsh7() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"),
        PathBuf::from(r"C:\Program Files\PowerShell\7-preview\pwsh.exe"),
    ];
    if let Some(d) = dirs_local_appdata() {
        candidates.push(d.join(r"Microsoft\WindowsApps\pwsh.exe"));
    }
    candidates.into_iter().find(|p| exists(p))
}

fn dirs_local_appdata() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

fn find_windows_powershell() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

fn find_cmd() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join(r"System32\cmd.exe")
}

fn find_wsl() -> Option<PathBuf> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let p = PathBuf::from(root).join(r"System32\wsl.exe");
    exists(&p).then_some(p)
}

pub fn builtin_profiles() -> Vec<ShellProfile> {
    if cfg!(windows) {
        vec![
            ShellProfile {
                id: "pwsh".into(),
                name: "PowerShell 7".into(),
                kind: ProfileKind::Pwsh,
                command: None,
                args: Vec::new(),
                env: Vec::new(),
            },
            ShellProfile {
                id: "powershell".into(),
                name: "Windows PowerShell".into(),
                kind: ProfileKind::Powershell,
                command: None,
                args: Vec::new(),
                env: Vec::new(),
            },
            ShellProfile {
                id: "cmd".into(),
                name: "Command Prompt".into(),
                kind: ProfileKind::Cmd,
                command: None,
                args: Vec::new(),
                env: Vec::new(),
            },
            ShellProfile {
                id: "wsl".into(),
                name: "WSL".into(),
                kind: ProfileKind::Wsl,
                command: None,
                args: Vec::new(),
                env: Vec::new(),
            },
        ]
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
        let name = Path::new(&shell)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("shell")
            .to_string();
        vec![ShellProfile {
            id: "default".into(),
            name,
            kind: ProfileKind::Custom,
            command: Some(shell),
            args: vec!["--login".into()],
            env: Vec::new(),
        }]
    }
}

pub fn default_profile_id(profiles: &[ShellProfile]) -> String {
    for id in ["pwsh", "powershell", "cmd", "default", "wsl"] {
        if let Some(p) = profiles.iter().find(|x| x.id == id)
            && resolve_profile(p).available
        {
            return id.to_string();
        }
    }
    profiles
        .first()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "powershell".into())
}

pub fn pick_profile(
    profiles: &[ShellProfile],
    profile_id: Option<&str>,
    fallback_id: &str,
) -> ShellProfile {
    let id = profile_id.unwrap_or(fallback_id);
    profiles
        .iter()
        .find(|p| p.id == id)
        .or_else(|| profiles.iter().find(|p| p.id == fallback_id))
        .cloned()
        .or_else(|| profiles.first().cloned())
        .unwrap_or(ShellProfile {
            id: "powershell".into(),
            name: "Windows PowerShell".into(),
            kind: ProfileKind::Powershell,
            command: None,
            args: Vec::new(),
            env: Vec::new(),
        })
}

pub fn resolve_profile(profile: &ShellProfile) -> ResolvedProfile {
    let extra = profile.args.clone();
    let mut env = profile.env.clone();

    if cfg!(windows) {
        match profile.kind {
            ProfileKind::Pwsh => {
                let shell = profile
                    .command
                    .as_ref()
                    .map(PathBuf::from)
                    .filter(|p| exists(p))
                    .or_else(find_pwsh7);
                let available = shell.is_some();
                let shell = shell.unwrap_or_else(find_windows_powershell);
                let mut args = vec![
                    "-NoLogo".into(),
                    "-NoExit".into(),
                    "-Command".into(),
                    PWSH_OSC7_INIT.into(),
                ];
                args.extend(extra);
                return ResolvedProfile {
                    shell,
                    args,
                    available,
                    env,
                };
            }
            ProfileKind::Powershell => {
                let shell = profile
                    .command
                    .as_ref()
                    .map(PathBuf::from)
                    .filter(|p| exists(p))
                    .unwrap_or_else(find_windows_powershell);
                let available = exists(&shell);
                let mut args = vec![
                    "-NoLogo".into(),
                    "-NoExit".into(),
                    "-Command".into(),
                    PWSH_OSC7_INIT.into(),
                ];
                args.extend(extra);
                return ResolvedProfile {
                    shell,
                    args,
                    available,
                    env,
                };
            }
            ProfileKind::Cmd => {
                let shell = profile
                    .command
                    .as_ref()
                    .map(PathBuf::from)
                    .filter(|p| exists(p))
                    .unwrap_or_else(find_cmd);
                let args = if extra.is_empty() {
                    vec!["/k".into(), CMD_OSC9_PROMPT.into()]
                } else {
                    extra
                };
                return ResolvedProfile {
                    available: exists(&shell),
                    shell,
                    args,
                    env,
                };
            }
            ProfileKind::Wsl => {
                let shell = profile
                    .command
                    .as_ref()
                    .map(PathBuf::from)
                    .filter(|p| exists(p))
                    .or_else(find_wsl);
                let available = shell.is_some();
                let shell = shell.unwrap_or_else(find_cmd);
                let custom_cmd = extra
                    .iter()
                    .any(|a| matches!(a.as_str(), "-e" | "--exec" | "--" | "-u"));
                let args = if available && !custom_cmd {
                    let mut a = extra;
                    // WSL OSC 9;9 via bash PROMPT_COMMAND
                    let script = r#"PROMPT_COMMAND='printf "\033]9;9;%s\033\\" "$(wslpath -w "$PWD")"'; export PROMPT_COMMAND"#;
                    let b64 = base64_encode(script.as_bytes());
                    a.extend([
                        "-e".into(),
                        "bash".into(),
                        "-c".into(),
                        format!("eval $(echo {b64}|base64 -d);exec bash -i"),
                    ]);
                    a
                } else {
                    extra
                };
                return ResolvedProfile {
                    shell,
                    args,
                    available,
                    env,
                };
            }
            ProfileKind::Custom => {
                let shell = profile
                    .command
                    .as_ref()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(find_cmd);
                let available = profile
                    .command
                    .as_ref()
                    .map(|s| !s.trim().is_empty() && exists(Path::new(s.trim())))
                    .unwrap_or(true);
                return ResolvedProfile {
                    shell,
                    args: extra,
                    available,
                    env,
                };
            }
        }
    }

    // Non-Windows
    let shell = profile
        .command
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into()))
        });
    let base = shell
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let login = extra.is_empty() || extra.iter().any(|a| a == "--login" || a == "-l");
    let rest: Vec<String> = extra
        .into_iter()
        .filter(|a| a != "--login" && a != "-l")
        .collect();

    if base == "bash" || base == "sh" {
        let script = concat!(
            "__it_osc7(){ printf '\\033]7;file://localhost%s\\007' \"${PWD// /%20}\"; };",
            "export -f __it_osc7;",
            "PROMPT_COMMAND=\"__it_osc7${PROMPT_COMMAND:+; $PROMPT_COMMAND}\";",
            "export PROMPT_COMMAND;",
            "exec bash -i"
        );
        let b64 = base64_encode(script.as_bytes());
        let mut args = rest;
        if login {
            args.push("--login".into());
        }
        args.push("-c".into());
        args.push(format!("eval \"$(echo {b64} | base64 -d)\""));
        return ResolvedProfile {
            available: true,
            shell,
            args,
            env,
        };
    }

    if base == "zsh" {
        if let Ok(zdot) = ensure_zsh_osc7_zdotdir() {
            env.push(("ZDOTDIR".into(), zdot.display().to_string()));
        }
        let mut args = rest;
        if login {
            args.push("-l".into());
        }
        args.push("-i".into());
        return ResolvedProfile {
            available: true,
            shell,
            args,
            env,
        };
    }

    let args = if rest.is_empty() {
        vec!["--login".into()]
    } else {
        rest
    };
    ResolvedProfile {
        available: true,
        shell,
        args,
        env,
    }
}

fn ensure_zsh_osc7_zdotdir() -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("involvex-term-zsh-osc7");
    std::fs::create_dir_all(&dir)?;
    let user_zdot = std::env::var("ZDOTDIR").unwrap_or_else(|_| {
        dirs_home()
            .map(|h| h.display().to_string())
            .unwrap_or_else(|| ".".into())
    });
    let q = |s: &str| s.replace('\'', "'\\''");
    let zshrc = format!(
        "# involvex-term OSC7\n\
         __it_user_zdot='{u}'\n\
         if [ -f \"$__it_user_zdot/.zshrc\" ]; then . \"$__it_user_zdot/.zshrc\"; \
         elif [ -f \"$HOME/.zshrc\" ]; then . \"$HOME/.zshrc\"; fi\n\
         __it_osc7() {{ print -n \"\\033]7;file://localhost${{PWD// /%20}}\\007\"; }}\n\
         typeset -ga precmd_functions\n\
         precmd_functions=(${{precmd_functions:#__it_osc7}} __it_osc7)\n",
        u = q(&user_zdot)
    );
    std::fs::write(dir.join(".zshrc"), zshrc)?;
    Ok(dir)
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Never pass an invalid cwd to the PTY (Windows error 267).
pub fn resolve_spawn_cwd(cwd: &str) -> PathBuf {
    let home = dirs_home().unwrap_or_else(|| PathBuf::from("."));
    let candidate = if cwd.trim().is_empty() {
        home.clone()
    } else {
        PathBuf::from(cwd)
    };
    if candidate.is_dir() { candidate } else { home }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_non_empty() {
        assert!(!builtin_profiles().is_empty());
    }

    #[test]
    fn resolve_spawn_cwd_falls_back() {
        let p = resolve_spawn_cwd("/this/path/does/not/exist-xyzzy");
        assert!(p.is_dir());
    }

    #[cfg(not(windows))]
    #[test]
    fn bash_osc7_hook_survives_exec() {
        let profile = ShellProfile {
            id: "bash".into(),
            name: "bash".into(),
            kind: ProfileKind::Custom,
            command: Some("/bin/bash".into()),
            args: vec!["--login".into()],
            env: Vec::new(),
        };
        let resolved = resolve_profile(&profile);
        let joined = resolved.args.join(" ");
        assert!(
            joined.contains("export -f __it_osc7") || joined.contains("base64"),
            "bash launch must keep the OSC 7 helper across exec: {joined}"
        );
        // The encoded script is what bash actually evaluates.
        let encoded = resolved
            .args
            .iter()
            .find(|a| a.contains("base64 -d"))
            .expect("bash -c payload");
        let b64 = encoded
            .split("echo ")
            .nth(1)
            .and_then(|s| s.split(" |").next())
            .expect("base64 token");
        let decoded = String::from_utf8(base64_decode(b64)).expect("utf8 script");
        assert!(decoded.contains("export -f __it_osc7"), "{decoded}");
        assert!(decoded.contains("exec bash -i"), "{decoded}");
    }
}

#[cfg(test)]
fn base64_decode(input: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|c| *c != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let n = chunk
            .iter()
            .fold(0u32, |acc, c| (acc << 6) | u32::from(val(*c).unwrap_or(0)));
        let pad = 4 - chunk.len();
        let n = n << (pad * 6);
        out.push(((n >> 16) & 255) as u8);
        if chunk.len() > 2 {
            out.push(((n >> 8) & 255) as u8);
        }
        if chunk.len() > 3 {
            out.push((n & 255) as u8);
        }
    }
    out
}
