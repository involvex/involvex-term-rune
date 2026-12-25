//! Hidden helper spawns so GUI builds do not flash a Windows Terminal tab.

use std::ffi::OsStr;
use std::process::Command;

/// Windows `CREATE_NO_WINDOW` (`0x0800_0000`).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `Command` that will not flash a console when the parent is a GUI process.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    apply_no_window(&mut cmd);
    cmd
}

#[cfg(windows)]
fn apply_no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn apply_no_window(_cmd: &mut Command) {}
