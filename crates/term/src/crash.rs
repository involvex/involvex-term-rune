//! Best-effort crash log for PTY reader-thread panics.

use std::any::Any;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

fn logs_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".involvex-term")
        .join("logs")
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any>".into()
    }
}

pub fn log_thread_panic(thread_label: &str, payload: Box<dyn Any + Send>) {
    let dir = logs_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("crash-{ms}.log"));
    let thread = thread::current();
    let name = thread.name().unwrap_or(thread_label);
    let report = format!(
        "involvex-term crash\nthread: {name}\nlocation: <reader>\nmessage: {}\n\nbacktrace:\n{}\n",
        panic_message(payload.as_ref()),
        std::backtrace::Backtrace::force_capture()
    );
    let _ = fs::write(path, report);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_message_from_str() {
        let payload: Box<dyn Any + Send> = Box::new("reader died");
        assert_eq!(panic_message(payload.as_ref()), "reader died");
    }
}
