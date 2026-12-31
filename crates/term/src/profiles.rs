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

/// PowerShell prompt wrap that emits OSC 633 A/B/C/D, OSC 7 CWD, and OSC 633 E.
///
/// The saved `prompt` ScriptBlock still runs. OSC writes go through `[Console]`
/// so they do not change the returned prompt text. `B` is appended after that
/// text; `C`/`E` fire from a PSReadLine history handler when the module is
/// present, otherwise from an Enter key handler that still calls `AcceptLine`.
/// The next prompt also emits `E` from `Get-History` so a missed pre-exec hook
/// still feeds shell memory.
pub const PWSH_OSC7_INIT: &str = concat!(
    "$__it_pb=(Get-Item function:prompt -EA SilentlyContinue).ScriptBlock;",
    "$global:__it_seen=$false;",
    "function global:__it_esc633([string]$s){",
    "if([string]::IsNullOrEmpty($s)){return ''};",
    "$sb=New-Object System.Text.StringBuilder;",
    "foreach($ch in $s.ToCharArray()){$c=[int]$ch;",
    "if($ch-eq'\\'){[void]$sb.Append('\\\\')}",
    "elseif($c-lt 32 -or $ch-eq';' -or $c-eq 127){[void]$sb.Append(('\\x{0:x2}' -f $c))}",
    "else{[void]$sb.Append($ch)}};$sb.ToString()};",
    "function global:__it_preexec([string]$cmd){",
    "try{[Console]::Write([char]27+']633;E;'+(__it_esc633 $cmd)+[char]7+[char]27+']633;C'+[char]7)}catch{}};",
    "function global:prompt{",
    "try{",
    "if($global:__it_seen){$ec=0;if(-not $?){if($null-ne$LASTEXITCODE){$ec=[int]$LASTEXITCODE}else{$ec=1}};",
    "$h=Get-History -Count 1 -EA SilentlyContinue;",
    "if($h -and $h.CommandLine){[Console]::Write([char]27+']633;E;'+(__it_esc633 $h.CommandLine)+[char]7)};",
    "[Console]::Write([char]27+']633;D;'+$ec+[char]7)};",
    "$global:__it_seen=$true;",
    "[Console]::Write([char]27+']633;A'+[char]7);",
    "[Console]::Write([char]27+']7;file://localhost/'+[uri]::EscapeDataString($PWD.Path)+[char]7)",
    "}catch{};",
    "$p=if($__it_pb){&$__it_pb}else{'PS '+$PWD.Path+'> '};",
    "\"$p$([char]27)]633;B$([char]7)\"};",
    "try{",
    "if(Get-Module -ListAvailable PSReadLine){",
    "Import-Module PSReadLine -EA SilentlyContinue;",
    "try{Set-PSReadLineOption -AddToHistoryHandler {param($c) __it_preexec $c; $true}}",
    "catch{Set-PSReadLineKeyHandler -Key Enter -ScriptBlock {",
    "$line=$null;$cur=$null;",
    "try{[Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line,[ref]$cur)}catch{};",
    "__it_preexec ([string]$line);",
    "[Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()}}}",
    "}catch{}"
);

/// cmd prompt: OSC 633 A, OSC 9;9 cwd, visible prompt, OSC 633 B. ST (`$E\`) terminates each OSC.
pub const CMD_OSC9_PROMPT: &str = "prompt $E]633;A$E\\$E]9;9;$P$E\\$P$G$E]633;B$E\\";

/// Bash helper script: OSC 7 plus OSC 633 A/B/C/D/E. Loaded from a rcfile after the user's bashrc.
pub const BASH_OSC_INIT: &str = concat!(
    "__it_osc7(){ printf '\\033]7;file://localhost%s\\007' \"${PWD// /%20}\"; };",
    "__it_esc633(){ local s=${1-}; s=${s//\\\\/\\\\\\\\}; s=${s//;/\\\\x3b}; printf '%s' \"$s\"; };",
    "__it_prompt_command(){ local ec=$?; printf '\\033]633;D;%s\\007' \"$ec\"; __it_osc7; ",
    "printf '\\033]633;A\\007'; __it_at_prompt=1; };",
    "__it_preexec(){ if [ -n \"$COMP_LINE\" ]; then return; fi; ",
    "if [ \"${__it_at_prompt-}\" != 1 ]; then return; fi; __it_at_prompt=0; ",
    "printf '\\033]633;E;%s\\007' \"$(__it_esc633 \"$BASH_COMMAND\")\"; printf '\\033]633;C\\007'; };",
    "export -f __it_osc7 __it_esc633 __it_prompt_command __it_preexec;",
    "PROMPT_COMMAND=\"__it_prompt_command${PROMPT_COMMAND:+; $PROMPT_COMMAND}\";",
    "export PROMPT_COMMAND;",
    "PS1=\"${PS1}\\[\\033]633;B\\007\\]\";",
    "trap '__it_preexec' DEBUG;",
);

/// WSL bash: OSC 9;9 cwd plus OSC 633 marks. `wslpath` keeps the Windows cwd.
pub const WSL_OSC_INIT: &str = concat!(
    "__it_osc99(){ printf '\\033]9;9;%s\\033\\\\' \"$(wslpath -w \"$PWD\")\"; };",
    "__it_esc633(){ local s=${1-}; s=${s//\\\\/\\\\\\\\}; s=${s//;/\\\\x3b}; printf '%s' \"$s\"; };",
    "__it_prompt_command(){ local ec=$?; printf '\\033]633;D;%s\\007' \"$ec\"; __it_osc99; ",
    "printf '\\033]633;A\\007'; __it_at_prompt=1; };",
    "__it_preexec(){ if [ -n \"$COMP_LINE\" ]; then return; fi; ",
    "if [ \"${__it_at_prompt-}\" != 1 ]; then return; fi; __it_at_prompt=0; ",
    "printf '\\033]633;E;%s\\007' \"$(__it_esc633 \"$BASH_COMMAND\")\"; printf '\\033]633;C\\007'; };",
    "export -f __it_osc99 __it_esc633 __it_prompt_command __it_preexec;",
    "PROMPT_COMMAND=\"__it_prompt_command${PROMPT_COMMAND:+; $PROMPT_COMMAND}\";",
    "export PROMPT_COMMAND;",
    "PS1=\"${PS1}\\[\\033]633;B\\007\\]\";",
    "trap '__it_preexec' DEBUG;",
);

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
                    // WSL: OSC 9;9 cwd + OSC 633 marks. Prefer a rcfile so DEBUG/PS1
                    // survive `exec`; fall back to an inline script.
                    if let Ok(rc) = ensure_wsl_osc_rcfile() {
                        let win = rc.display().to_string();
                        a.extend([
                            "-e".into(),
                            "bash".into(),
                            "-c".into(),
                            format!(
                                "rc=$(wslpath -u {}); exec bash --rcfile \"$rc\" -i",
                                bash_single_quote(&win)
                            ),
                        ]);
                    } else {
                        let b64 = base64_encode(WSL_OSC_INIT.as_bytes());
                        a.extend([
                            "-e".into(),
                            "bash".into(),
                            "-c".into(),
                            format!("eval $(echo {b64}|base64 -d);exec bash -i"),
                        ]);
                    }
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
        let mut args = rest;
        if login {
            args.push("--login".into());
        }
        // `--rcfile` is ignored for login shells, so a login launch execs a
        // second interactive bash that loads our rc after the user's bashrc.
        if let Ok(rc) = ensure_bash_osc_rcfile() {
            let rc = rc.display().to_string();
            if login {
                args.push("-c".into());
                args.push(format!("exec bash --rcfile {} -i", bash_single_quote(&rc)));
            } else {
                args.push("--rcfile".into());
                args.push(rc);
                args.push("-i".into());
            }
        } else {
            let script = format!("{BASH_OSC_INIT}exec bash -i");
            let b64 = base64_encode(script.as_bytes());
            args.push("-c".into());
            args.push(format!("eval \"$(echo {b64} | base64 -d)\""));
        }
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

fn bash_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn write_bash_rcfile(dir_name: &str, init: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(dir_name);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("bashrc");
    let body = format!(
        "# involvex-term OSC\n\
         if [ -f /etc/bash.bashrc ]; then . /etc/bash.bashrc; fi\n\
         if [ -f \"$HOME/.bashrc\" ]; then . \"$HOME/.bashrc\"; fi\n\
         {init}\n"
    );
    std::fs::write(&path, body)?;
    Ok(path)
}

fn ensure_bash_osc_rcfile() -> std::io::Result<PathBuf> {
    write_bash_rcfile("involvex-term-bash-osc", BASH_OSC_INIT)
}

fn ensure_wsl_osc_rcfile() -> std::io::Result<PathBuf> {
    write_bash_rcfile("involvex-term-wsl-osc", WSL_OSC_INIT)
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
        "# involvex-term OSC7 + OSC 633\n\
         __it_user_zdot='{u}'\n\
         if [ -f \"$__it_user_zdot/.zshrc\" ]; then . \"$__it_user_zdot/.zshrc\"; \
         elif [ -f \"$HOME/.zshrc\" ]; then . \"$HOME/.zshrc\"; fi\n\
         __it_osc7() {{ print -n \"\\033]7;file://localhost${{PWD// /%20}}\\007\"; }}\n\
         __it_esc633() {{ local s=\"${{1-}}\"; s=\"${{s//\\\\/\\\\\\\\}}\"; s=\"${{s//;\\\\x3b}}\"; print -rn -- \"$s\"; }}\n\
         __it_precmd() {{ local ec=$?; print -n \"\\033]633;D;${{ec}}\\007\"; __it_osc7; print -n \"\\033]633;A\\007\"; }}\n\
         __it_preexec() {{ print -n \"\\033]633;E;$(__it_esc633 \"$1\")\\007\\033]633;C\\007\"; }}\n\
         typeset -ga precmd_functions preexec_functions\n\
         precmd_functions=(${{precmd_functions:#__it_osc7}})\n\
         precmd_functions=(${{precmd_functions:#__it_precmd}} __it_precmd)\n\
         preexec_functions=(${{preexec_functions:#__it_preexec}} __it_preexec)\n\
         PS1=\"${{PS1}}\"$'%{{\\033]633;B\\007%}}'\n",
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

    #[test]
    fn pwsh_init_emits_633_and_keeps_osc7() {
        assert!(PWSH_OSC7_INIT.contains("]633;A"), "{PWSH_OSC7_INIT}");
        assert!(PWSH_OSC7_INIT.contains("]633;B"), "{PWSH_OSC7_INIT}");
        assert!(PWSH_OSC7_INIT.contains("]633;C"), "{PWSH_OSC7_INIT}");
        assert!(PWSH_OSC7_INIT.contains("]633;D;"), "{PWSH_OSC7_INIT}");
        assert!(PWSH_OSC7_INIT.contains("]633;E;"), "{PWSH_OSC7_INIT}");
        assert!(
            PWSH_OSC7_INIT.contains("]7;file://localhost/"),
            "{PWSH_OSC7_INIT}"
        );
        assert!(
            PWSH_OSC7_INIT.contains("function:prompt"),
            "must chain the existing prompt: {PWSH_OSC7_INIT}"
        );
    }

    #[test]
    fn cmd_prompt_emits_633_ab_and_keeps_osc99() {
        assert!(CMD_OSC9_PROMPT.contains("]633;A"), "{CMD_OSC9_PROMPT}");
        assert!(CMD_OSC9_PROMPT.contains("]633;B"), "{CMD_OSC9_PROMPT}");
        assert!(CMD_OSC9_PROMPT.contains("]9;9;"), "{CMD_OSC9_PROMPT}");
        assert!(
            !CMD_OSC9_PROMPT.contains("]633;C") && !CMD_OSC9_PROMPT.contains("]633;D"),
            "cmd has no clean C/D hook: {CMD_OSC9_PROMPT}"
        );
    }

    #[test]
    fn bash_and_wsl_init_emit_633() {
        for script in [BASH_OSC_INIT, WSL_OSC_INIT] {
            assert!(script.contains("633;A"), "{script}");
            assert!(script.contains("633;B"), "{script}");
            assert!(script.contains("633;C"), "{script}");
            assert!(script.contains("633;D;"), "{script}");
            assert!(script.contains("633;E;"), "{script}");
            assert!(script.contains("trap '__it_preexec' DEBUG"), "{script}");
        }
        assert!(
            BASH_OSC_INIT.contains("7;file://localhost"),
            "{BASH_OSC_INIT}"
        );
        assert!(WSL_OSC_INIT.contains("]9;9;"), "{WSL_OSC_INIT}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_pwsh_and_cmd_spawn_args_carry_633() {
        let pwsh = resolve_profile(&ShellProfile {
            id: "pwsh".into(),
            name: "pwsh".into(),
            kind: ProfileKind::Pwsh,
            command: None,
            args: Vec::new(),
            env: Vec::new(),
        });
        let joined = pwsh.args.join(" ");
        assert!(joined.contains("]633;A"), "{joined}");
        assert!(joined.contains("]7;file://localhost/"), "{joined}");

        let cmd = resolve_profile(&ShellProfile {
            id: "cmd".into(),
            name: "cmd".into(),
            kind: ProfileKind::Cmd,
            command: None,
            args: Vec::new(),
            env: Vec::new(),
        });
        let joined = cmd.args.join(" ");
        assert!(joined.contains("]633;A"), "{joined}");
        assert!(joined.contains("]9;9;"), "{joined}");
    }

    #[cfg(not(windows))]
    #[test]
    fn bash_osc_hook_survives_exec() {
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
            joined.contains("--rcfile") || joined.contains("base64"),
            "bash launch must keep the OSC helper across exec: {joined}"
        );
        let rc = ensure_bash_osc_rcfile().expect("rcfile");
        let text = std::fs::read_to_string(rc).expect("bashrc");
        assert!(text.contains("export -f __it_osc7"), "{text}");
        assert!(text.contains("633;A"), "{text}");
        assert!(text.contains(".bashrc"), "{text}");
    }

    #[cfg(not(windows))]
    #[test]
    fn zsh_zdotdir_emits_633_after_user_rc() {
        let dir = ensure_zsh_osc7_zdotdir().expect("zdotdir");
        let text = std::fs::read_to_string(dir.join(".zshrc")).expect("zshrc");
        assert!(text.contains(".zshrc"), "{text}");
        assert!(text.contains("633;A"), "{text}");
        assert!(text.contains("633;B"), "{text}");
        assert!(text.contains("633;C"), "{text}");
        assert!(text.contains("__it_preexec"), "{text}");
        assert!(text.contains("7;file://localhost"), "{text}");
    }
}
