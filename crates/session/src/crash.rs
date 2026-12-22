//! Panic / crash reports under `~/.involvex-term/logs/`.

use std::backtrace::Backtrace;
use std::fs;
use std::io;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::config_dir;

static HOOK: Once = Once::new();

pub fn logs_dir() -> PathBuf {
    config_dir().join("logs")
}

pub fn crash_log_name(now: SystemTime) -> String {
    let ms = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("crash-{ms}.log")
}

pub fn format_crash_report(
    message: &str,
    location: Option<&str>,
    thread_name: &str,
    backtrace: &str,
) -> String {
    let location = location.unwrap_or("<unknown>");
    format!(
        "involvex-term crash\nthread: {thread_name}\nlocation: {location}\nmessage: {message}\n\nbacktrace:\n{backtrace}\n"
    )
}

pub fn write_crash_report(dir: &Path, report: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(crash_log_name(SystemTime::now()));
    fs::write(&path, report)?;
    Ok(path)
}

pub fn log_panic_to(dir: &Path, info: &PanicHookInfo<'_>) -> io::Result<PathBuf> {
    let message = panic_message(info);
    let location = info.location().map(|loc| loc.to_string());
    let thread = thread::current();
    let thread_name = thread.name().unwrap_or("<unnamed>");
    let backtrace = Backtrace::force_capture();
    let report = format_crash_report(
        &message,
        location.as_deref(),
        thread_name,
        &backtrace.to_string(),
    );
    write_crash_report(dir, &report)
}

pub fn log_current_panic(info: &PanicHookInfo<'_>) {
    let _ = log_panic_to(&logs_dir(), info);
}

/// Install a process-wide panic hook that writes a crash log, then chains the previous hook.
pub fn install_panic_hook() {
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log_current_panic(info);
            previous(info);
        }));
    });
}

fn panic_message(info: &PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any>".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn report_includes_message_location_thread_and_backtrace() {
        let report = format_crash_report(
            "boom",
            Some("src/main.rs:4:5"),
            "main",
            "   0: example::frame",
        );
        assert!(report.contains("message: boom"));
        assert!(report.contains("location: src/main.rs:4:5"));
        assert!(report.contains("thread: main"));
        assert!(report.contains("example::frame"));
    }

    #[test]
    fn writes_crash_file_under_logs_dir() {
        let dir = tempdir().unwrap();
        let logs = dir.path().join("logs");
        let path = write_crash_report(&logs, "message: test\n").unwrap();
        assert!(path.starts_with(&logs));
        assert!(
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".log"))
        );
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("message: test"));
    }

    #[test]
    fn crash_log_name_uses_millis() {
        let name = crash_log_name(UNIX_EPOCH + std::time::Duration::from_millis(42));
        assert_eq!(name, "crash-42.log");
    }
}
