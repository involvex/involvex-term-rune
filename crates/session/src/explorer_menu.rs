//! Classic Explorer context-menu verbs for "Open in involvex-term".
//!
//! Windows: per-user HKCU keys under Directory, Directory\Background, and
//! Drive — the same roots and `nt -d "%V"` command as the Electron app, so
//! Rune and Electron share one menu. No admin. Win11 top-level (sparse MSIX)
//! registration is owned by the installer; this module keeps classic verbs.
//!
//! Registry is the live source of truth; `window.explorerContextMenu` stores
//! the Settings toggle intent. Linux/macOS have no Explorer verbs.

#[cfg(windows)]
use crate::process::command;
#[cfg(windows)]
use crate::protocol::current_exe_string;

pub const CONTEXT_MENU_KEY: &str = "InvolvexTerm";
pub const CONTEXT_MENU_LABEL: &str = "Open in involvex-term";

/// HKCU roots Electron's `contextMenu.ts` writes. Keep these identical.
pub const CONTEXT_MENU_ROOTS: [&str; 3] = [
    r"HKCU\Software\Classes\Directory\shell\InvolvexTerm",
    r"HKCU\Software\Classes\Directory\Background\shell\InvolvexTerm",
    r"HKCU\Software\Classes\Drive\shell\InvolvexTerm",
];

/// The shell command registered for every verb. `%V` is the folder Explorer
/// passes for Directory, Directory\Background, and Drive.
pub fn context_menu_command(exe: &str) -> String {
    format!("\"{exe}\" nt -d \"%V\"")
}

pub fn context_menu_icon(exe: &str) -> String {
    format!("\"{exe}\",0")
}

/// `reg` argv batches that install the classic verbs. Pure so Linux CI can
/// assert quoting without touching the registry.
pub fn install_reg_steps(exe: &str) -> Vec<Vec<String>> {
    let command = context_menu_command(exe);
    let icon = context_menu_icon(exe);
    let mut steps = Vec::with_capacity(CONTEXT_MENU_ROOTS.len() * 3);
    for root in CONTEXT_MENU_ROOTS {
        steps.push(vec![
            "add".into(),
            root.into(),
            "/ve".into(),
            "/t".into(),
            "REG_SZ".into(),
            "/d".into(),
            CONTEXT_MENU_LABEL.into(),
            "/f".into(),
        ]);
        steps.push(vec![
            "add".into(),
            root.into(),
            "/v".into(),
            "Icon".into(),
            "/t".into(),
            "REG_SZ".into(),
            "/d".into(),
            icon.clone(),
            "/f".into(),
        ]);
        steps.push(vec![
            "add".into(),
            format!(r"{root}\command"),
            "/ve".into(),
            "/t".into(),
            "REG_SZ".into(),
            "/d".into(),
            command.clone(),
            "/f".into(),
        ]);
    }
    steps
}

pub fn uninstall_reg_steps() -> Vec<Vec<String>> {
    CONTEXT_MENU_ROOTS
        .iter()
        .map(|root| vec!["delete".into(), (*root).into(), "/f".into()])
        .collect()
}

pub fn explorer_menu_supported() -> bool {
    cfg!(windows)
}

pub fn is_explorer_registered() -> bool {
    #[cfg(windows)]
    {
        let expected = context_menu_command(&current_exe_string());
        CONTEXT_MENU_ROOTS
            .iter()
            .all(|root| query_command(root).as_deref() == Some(expected.as_str()))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_explorer_registered(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if on {
            install_windows()
        } else {
            uninstall_windows()
        }
    }
    #[cfg(not(windows))]
    {
        if on {
            Err("Explorer context menu is Windows-only".into())
        } else {
            Ok(())
        }
    }
}

#[cfg(windows)]
fn run_reg(args: &[String]) -> Result<std::process::Output, String> {
    command("reg")
        .args(args)
        .output()
        .map_err(|e| format!("reg {}: {e}", args.join(" ")))
}

#[cfg(windows)]
fn install_windows() -> Result<(), String> {
    let exe = current_exe_string();
    for args in install_reg_steps(&exe) {
        let out = run_reg(&args)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("reg {} failed: {err}", args.join(" ")));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn uninstall_windows() -> Result<(), String> {
    for args in uninstall_reg_steps() {
        let out = run_reg(&args)?;
        // `reg delete` exits 1 when the key is already gone.
        let code = out.status.code().unwrap_or(1);
        if code != 0 && code != 1 {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("reg {} failed: {err}", args.join(" ")));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn query_command(root: &str) -> Option<String> {
    let args = ["query".into(), format!(r"{root}\command"), "/ve".into()];
    let out = run_reg(&args).ok()?;
    if !out.status.success() {
        return None;
    }
    parse_reg_default(&String::from_utf8_lossy(&out.stdout))
}

/// Parse `reg query ... /ve` stdout the same way Electron's contextMenu.ts does.
pub fn parse_reg_default(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some(after_name) = trimmed.strip_prefix('(') else {
            continue;
        };
        let Some((_, rest)) = after_name.split_once(')') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(value) = rest
            .strip_prefix("REG_EXPAND_SZ")
            .or_else(|| rest.strip_prefix("REG_SZ"))
            .map(str::trim_start)
        else {
            continue;
        };
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quoting_keeps_spaces_and_percent_v() {
        assert_eq!(
            context_menu_command(r"C:\Apps\involvex-term.exe"),
            r#""C:\Apps\involvex-term.exe" nt -d "%V""#
        );
        assert_eq!(
            context_menu_command(r"C:\Program Files\Involvex Term\involvex-term.exe"),
            r#""C:\Program Files\Involvex Term\involvex-term.exe" nt -d "%V""#
        );
        assert_eq!(
            context_menu_icon(r"C:\Program Files\Involvex Term\involvex-term.exe"),
            r#""C:\Program Files\Involvex Term\involvex-term.exe",0"#
        );
    }

    #[test]
    fn install_steps_cover_directory_background_and_drive() {
        let exe = r"C:\Program Files\Involvex Term\involvex-term.exe";
        let steps = install_reg_steps(exe);
        assert_eq!(steps.len(), 9);
        assert_eq!(CONTEXT_MENU_ROOTS.len(), 3);
        for (i, root) in CONTEXT_MENU_ROOTS.iter().enumerate() {
            let label = &steps[i * 3];
            assert_eq!(label[0], "add");
            assert_eq!(&label[1], *root);
            assert!(label.contains(&CONTEXT_MENU_LABEL.to_string()));

            let icon = &steps[i * 3 + 1];
            assert!(icon.contains(&"Icon".to_string()));
            assert!(icon.contains(&context_menu_icon(exe)));

            let cmd = &steps[i * 3 + 2];
            assert_eq!(cmd[1], format!(r"{root}\command"));
            assert!(cmd.contains(&context_menu_command(exe)));
        }
    }

    #[test]
    fn uninstall_steps_delete_only_involvex_roots() {
        let steps = uninstall_reg_steps();
        assert_eq!(steps.len(), 3);
        for (step, root) in steps.iter().zip(CONTEXT_MENU_ROOTS) {
            assert_eq!(
                step,
                &vec!["delete".to_string(), root.to_string(), "/f".to_string()]
            );
            assert!(root.contains(CONTEXT_MENU_KEY));
        }
    }

    #[test]
    fn parse_reg_default_reads_command_line() {
        let stdout = "\r\nHKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\InvolvexTerm\\command\r\n    (Default)    REG_SZ    \"C:\\Program Files\\Involvex Term\\involvex-term.exe\" nt -d \"%V\"\r\n";
        assert_eq!(
            parse_reg_default(stdout).as_deref(),
            Some(r#""C:\Program Files\Involvex Term\involvex-term.exe" nt -d "%V""#)
        );
        assert_eq!(
            parse_reg_default("ERROR: The system was unable to find"),
            None
        );
    }

    #[test]
    fn linux_or_non_windows_reports_unsupported() {
        if !cfg!(windows) {
            assert!(!explorer_menu_supported());
            assert!(!is_explorer_registered());
            assert!(set_explorer_registered(true).is_err());
            assert!(set_explorer_registered(false).is_ok());
        }
    }
}
