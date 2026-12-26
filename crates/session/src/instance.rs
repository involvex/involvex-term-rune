//! Rune-only single-instance lock and localhost IPC.
//!
//! Electron keeps its own process lock. This channel uses Rune-specific files
//! under `~/.involvex-term/` so the two apps do not steal each other's windows
//! during overlap.

use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;

use crate::cli::{absolutize_cli_args, decode_ipc_argv, encode_ipc_argv, parse_cli_args};
use crate::settings::config_dir;

const LOCK_NAME: &str = "rune-instance.lock";
const PORT_NAME: &str = "rune-instance.port";
const FORWARD_ATTEMPTS: u32 = 40;
const FORWARD_WAIT: Duration = Duration::from_millis(50);
const MAX_IPC_LINE: u64 = 64 * 1024;

pub type InstanceWake = Arc<dyn Fn() + Send + Sync>;

/// Result of claiming the Rune desktop instance.
pub enum InstanceStart {
    /// This process owns the window. Keep the guard alive for the process lifetime.
    Primary(InstanceGuard),
    /// Another Rune window is running; argv was forwarded (or a focus ping sent).
    Secondary,
}

/// Holds the exclusive lock, listener thread, and published port file.
pub struct InstanceGuard {
    dir: PathBuf,
    _lock: File,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
    port: u16,
}

#[derive(Default)]
struct InstanceRuntime {
    pending: Vec<Vec<String>>,
    wake: Option<InstanceWake>,
    listening: bool,
}

fn runtime() -> &'static Mutex<InstanceRuntime> {
    static RUNTIME: std::sync::OnceLock<Mutex<InstanceRuntime>> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| Mutex::new(InstanceRuntime::default()))
}

fn lock_path(dir: &Path) -> PathBuf {
    dir.join(LOCK_NAME)
}

fn port_path(dir: &Path) -> PathBuf {
    dir.join(PORT_NAME)
}

/// Claim the desktop instance in `~/.involvex-term`, or forward argv to the live window.
pub fn start_desktop_instance(args: &[String]) -> InstanceStart {
    start_instance_in(&config_dir(), args)
}

/// Same as [`start_desktop_instance`], with an explicit config directory (tests).
pub fn start_instance_in(dir: &Path, args: &[String]) -> InstanceStart {
    let _ = fs::create_dir_all(dir);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let args = absolutize_cli_args(args, &cwd);

    match try_become_primary(dir) {
        Ok(guard) => {
            {
                let mut rt = runtime().lock();
                rt.pending.clear();
                rt.listening = true;
                if parse_cli_args(&args).is_some() {
                    rt.pending.push(args);
                }
            }
            InstanceStart::Primary(guard)
        }
        Err(LockFail::Busy) => {
            if forward_to_primary(dir, &args) {
                InstanceStart::Secondary
            } else {
                // Primary vanished between lock and connect; try once more as owner.
                match try_become_primary(dir) {
                    Ok(guard) => {
                        let mut rt = runtime().lock();
                        rt.pending.clear();
                        rt.listening = true;
                        if parse_cli_args(&args).is_some() {
                            rt.pending.push(args);
                        }
                        InstanceStart::Primary(guard)
                    }
                    Err(_) => InstanceStart::Secondary,
                }
            }
        }
        Err(LockFail::Io) => {
            // Fail open: still launch a window rather than exiting with no UI.
            InstanceStart::Primary(InstanceGuard::inert(dir))
        }
    }
}

enum LockFail {
    Busy,
    Io,
}

fn try_become_primary(dir: &Path) -> Result<InstanceGuard, LockFail> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path(dir))
        .map_err(|_| LockFail::Io)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(LockFail::Busy),
        Err(TryLockError::Error(_)) => return Err(LockFail::Io),
    }

    let listener =
        TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).map_err(|_| LockFail::Io)?;
    listener.set_nonblocking(true).map_err(|_| LockFail::Io)?;
    let port = listener.local_addr().map_err(|_| LockFail::Io)?.port();
    let token = new_ipc_token();
    fs::write(port_path(dir), format!("{port} {token}")).map_err(|_| LockFail::Io)?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let token_thread = token.clone();
    let handle = thread::Builder::new()
        .name("rune-instance-ipc".into())
        .spawn(move || listen_loop(listener, stop_thread, token_thread))
        .map_err(|_| LockFail::Io)?;

    Ok(InstanceGuard {
        dir: dir.to_path_buf(),
        _lock: file,
        stop,
        listener: Some(handle),
        port,
    })
}

fn listen_loop(listener: TcpListener, stop: Arc<AtomicBool>, token: String) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => handle_client(stream, &token),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
}

fn handle_client(stream: TcpStream, expected_token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reader = BufReader::new(stream.take(MAX_IPC_LINE + 1));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    if line.len() as u64 > MAX_IPC_LINE || !line.ends_with('\n') {
        return;
    }
    let Some((token, payload)) = line.trim().split_once(' ') else {
        return;
    };
    if !tokens_equal(token, expected_token) {
        return;
    }
    let argv = decode_ipc_argv(payload);
    {
        let mut rt = runtime().lock();
        rt.pending.push(argv);
        if let Some(wake) = rt.wake.clone() {
            drop(rt);
            wake();
        }
    }
}

fn forward_to_primary(dir: &Path, args: &[String]) -> bool {
    let payload = encode_ipc_argv(args);
    for _ in 0..FORWARD_ATTEMPTS {
        if let Some((port, token)) = read_endpoint(dir)
            && send_payload(port, &token, &payload)
        {
            return true;
        }
        thread::sleep(FORWARD_WAIT);
    }
    false
}

fn read_endpoint(dir: &Path) -> Option<(u16, String)> {
    let text = fs::read_to_string(port_path(dir)).ok()?;
    let mut parts = text.split_whitespace();
    let port = parts.next()?.parse().ok()?;
    let token = parts.next()?.to_string();
    if token.is_empty() {
        return None;
    }
    Some((port, token))
}

fn send_payload(port: u16, token: &str, payload: &str) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    writeln!(stream, "{token} {payload}").is_ok()
}

fn new_ipc_token() -> String {
    let state = RandomState::new();
    let mut left = state.build_hasher();
    left.write_u32(std::process::id());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    left.write_u128(nanos);
    let mut right = state.build_hasher();
    right.write_u64(left.finish());
    right.write_u128(nanos.rotate_left(17));
    format!("{:016x}{:016x}", left.finish(), right.finish())
}

fn tokens_equal(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// Drain argv forwarded by later launches, plus the first-launch CLI command.
pub fn drain_instance_argv() -> Vec<Vec<String>> {
    let mut rt = runtime().lock();
    std::mem::take(&mut rt.pending)
}

/// True while this process is the primary instance listener.
pub fn instance_listening() -> bool {
    runtime().lock().listening
}

/// Wake the UI when a second instance forwards argv.
pub fn set_instance_waker(wake: InstanceWake) {
    runtime().lock().wake = Some(wake);
}

impl InstanceGuard {
    fn inert(dir: &Path) -> Self {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path(dir))
            .unwrap_or_else(|_| {
                OpenOptions::new()
                    .create(true)
                    .write(true)
                    .read(true)
                    .truncate(false)
                    .open(std::env::temp_dir().join("involvex-term-rune-instance.lock"))
                    .expect("instance lock fallback")
            });
        Self {
            dir: dir.to_path_buf(),
            _lock: file,
            stop: Arc::new(AtomicBool::new(true)),
            listener: None,
            port: 0,
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if self.port != 0 {
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
                Duration::from_millis(100),
            );
        }
        if let Some(handle) = self.listener.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(port_path(&self.dir));
        let mut rt = runtime().lock();
        rt.listening = false;
        rt.wake = None;
        rt.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_lock() -> parking_lot::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock()
    }

    #[test]
    fn second_instance_forwards_argv_to_primary() {
        let _guard = test_lock();
        let dir = tempdir().unwrap();
        let primary = match start_instance_in(dir.path(), &[]) {
            InstanceStart::Primary(guard) => guard,
            InstanceStart::Secondary => panic!("first claim should own the lock"),
        };
        assert!(instance_listening());

        let forwarded = start_instance_in(
            dir.path(),
            &["nt".into(), "-d".into(), dir.path().display().to_string()],
        );
        assert!(matches!(forwarded, InstanceStart::Secondary));

        let mut got = Vec::new();
        for _ in 0..40 {
            got = drain_instance_argv();
            if !got.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(got.len(), 1);
        assert_eq!(got[0][0], "nt");
        drop(primary);
        assert!(!instance_listening());
    }

    #[test]
    fn first_launch_cli_is_queued() {
        let _guard = test_lock();
        let dir = tempdir().unwrap();
        let primary = match start_instance_in(dir.path(), &["sp".into(), "-H".into()]) {
            InstanceStart::Primary(guard) => guard,
            InstanceStart::Secondary => panic!("first claim should own the lock"),
        };
        let queued = drain_instance_argv();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0][0], "sp");
        drop(primary);
    }

    #[test]
    fn plain_second_launch_forwards_focus_ping() {
        let _guard = test_lock();
        let dir = tempdir().unwrap();
        let primary = match start_instance_in(dir.path(), &[]) {
            InstanceStart::Primary(guard) => guard,
            InstanceStart::Secondary => panic!("first claim should own the lock"),
        };
        let forwarded = start_instance_in(dir.path(), &[]);
        assert!(matches!(forwarded, InstanceStart::Secondary));
        let mut got = Vec::new();
        for _ in 0..40 {
            got = drain_instance_argv();
            if !got.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(got.len(), 1);
        assert!(got[0].is_empty());
        drop(primary);
    }

    #[test]
    fn ipc_rejects_missing_token_and_oversized_line() {
        let _guard = test_lock();
        let dir = tempdir().unwrap();
        let primary = match start_instance_in(dir.path(), &[]) {
            InstanceStart::Primary(guard) => guard,
            InstanceStart::Secondary => panic!("first claim should own the lock"),
        };
        let (port, token) = read_endpoint(dir.path()).expect("endpoint");
        {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            writeln!(stream, "[\"nt\"]").unwrap();
        }
        {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            let huge = "x".repeat((MAX_IPC_LINE as usize) + 8);
            let _ = writeln!(stream, "{token} {huge}");
        }
        thread::sleep(Duration::from_millis(80));
        assert!(drain_instance_argv().is_empty());
        drop(primary);
    }
}
