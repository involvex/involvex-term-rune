//! URL-scheme registration for `sftp://` and `ssh://` links.
//!
//! Windows: per-user `HKCU\Software\Classes\<scheme>` keys (no admin,
//! works with the bare-exe release). Linux: an XDG `.desktop` file with
//! `x-scheme-handler` mime types. macOS has no desktop release build yet.
//! The registered command is `"<current_exe>" "%1"`, which lands in the
//! existing single-instance argv forwarding (`cli.rs` / `instance.rs`).

#[cfg(unix)]
use std::path::PathBuf;

pub const REGISTERED_SCHEMES: [&str; 2] = ["sftp", "ssh"];

pub fn current_exe_string() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "involvex-term".into())
}

/// The shell open command registered for a scheme.
pub fn command_for(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

pub fn is_registered() -> bool {
    REGISTERED_SCHEMES.iter().all(|s| scheme_points_at_current_exe(s))
}

pub fn set_registered(on: bool) -> Result<(), String> {
    if on {
        register_all()
    } else {
        unregister_all()
    }
}

#[cfg(windows)]
fn scheme_points_at_current_exe(scheme: &str) -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let Ok(classes) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Classes") else {
        return false;
    };
    let Ok(key) = classes.open_subkey(format!(r"{scheme}\shell\open\command")) else {
        return false;
    };
    let Ok(cmd) = key.get_value::<String, _>("") else {
        return false;
    };
    cmd.contains(&current_exe_string())
}

#[cfg(windows)]
fn register_all() -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let exe = current_exe_string();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for scheme in REGISTERED_SCHEMES {
        let (key, _) = hkcu
            .create_subkey(format!(r"Software\Classes\{scheme}"))
            .map_err(|e| format!("create {scheme} key: {e}"))?;
        key.set_value("", &format!("URL:{scheme}"))
            .map_err(|e| format!("set {scheme} url value: {e}"))?;
        key.set_value("URL Protocol", &"")
            .map_err(|e| format!("set {scheme} protocol value: {e}"))?;
        let (cmd_key, _) = key
            .create_subkey(r"shell\open\command")
            .map_err(|e| format!("create {scheme} command key: {e}"))?;
        cmd_key
            .set_value("", &command_for(&exe))
            .map_err(|e| format!("set {scheme} command: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn unregister_all() -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for scheme in REGISTERED_SCHEMES {
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{scheme}"));
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("applications"));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    Some(home.join(".local/share/applications"))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn desktop_file_content(exe: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Involvex Term\n\
         Exec=\"{exe}\" %u\n\
         MimeType=x-scheme-handler/sftp;x-scheme-handler/ssh;\n\
         NoDisplay=true\n"
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn scheme_points_at_current_exe(_scheme: &str) -> bool {
    let Some(dir) = desktop_dir() else {
        return false;
    };
    let file = dir.join("involvex-term.desktop");
    match std::fs::read_to_string(file) {
        Ok(text) => text.contains(&current_exe_string()),
        Err(_) => false,
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn register_all() -> Result<(), String> {
    let dir = desktop_dir().ok_or_else(|| "no XDG applications dir".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let file = dir.join("involvex-term.desktop");
    std::fs::write(&file, desktop_file_content(&current_exe_string()))
        .map_err(|e| format!("write {}: {e}", file.display()))?;
    let _ = std::process::Command::new("update-desktop-database")
        .arg(&dir)
        .output();
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn unregister_all() -> Result<(), String> {
    if let Some(dir) = desktop_dir() {
        let _ = std::fs::remove_file(dir.join("involvex-term.desktop"));
        let _ = std::process::Command::new("update-desktop-database")
            .arg(&dir)
            .output();
    }
    Ok(())
}

#[cfg(any(not(windows), target_os = "macos"))]
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn scheme_points_at_current_exe(_scheme: &str) -> bool {
    false
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn register_all() -> Result<(), String> {
    Err("URL scheme registration is not supported on this platform".into())
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn unregister_all() -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quoting() {
        assert_eq!(
            command_for(r"C:\Apps\involvex-term.exe"),
            r#""C:\Apps\involvex-term.exe" "%1""#
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn desktop_content_declares_schemes() {
        let text = desktop_file_content("/usr/bin/involvex-term");
        assert!(text.contains("x-scheme-handler/sftp;"));
        assert!(text.contains("x-scheme-handler/ssh;"));
        assert!(text.contains("Exec=\"/usr/bin/involvex-term\" %u"));
    }
}
