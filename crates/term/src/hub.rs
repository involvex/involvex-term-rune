//! Multi-pane PTY hub: portable-pty + alacritty_terminal.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use anyhow::{Context, Result, bail};
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, PtySize, PtySystem, native_pty_system};

use crate::cwd::{self, clear_pending};
use crate::profiles::{
    ResolvedProfile, ShellProfile, default_profile_id, pick_profile, resolve_profile,
    resolve_spawn_cwd,
};
use crate::rows::{TermGeom, VisibleSnapshot, extract_visible};

/// Hard ceiling matching Electron MAX_LIVE_PTYS.
pub const MAX_LIVE_PTYS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PaneId(pub String);

impl PaneId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

struct EventProxy {
    tx: Sender<Event>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.tx.send(event);
    }
}

struct PaneInner {
    term: Term<EventProxy>,
    parser: Processor<StdSyncHandler>,
    writer: Box<dyn Write + Send>,
    cwd: PathBuf,
    geom: TermGeom,
    revision: u64,
    snapshot: VisibleSnapshot,
    event_rx: Receiver<Event>,
    alive: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    /// OSC 633 E command lines pending drain into shell memory.
    pending_commands: Vec<String>,
    /// OSC cwd updates pending drain into shell memory.
    pending_dirs: Vec<String>,
    /// Kept so the PTY stays open for the child lifetime.
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    child_killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    pid: Option<u32>,
}

pub struct PaneHandle {
    id: PaneId,
    inner: Arc<Mutex<PaneInner>>,
    rev: Arc<AtomicU64>,
}

impl PaneHandle {
    pub fn id(&self) -> &PaneId {
        &self.id
    }

    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> VisibleSnapshot {
        let mut g = self.inner.lock();
        g.drain_events();
        g.snapshot.clone()
    }

    pub fn cwd(&self) -> PathBuf {
        self.inner.lock().cwd.clone()
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut g = self.inner.lock();
        g.writer.write_all(bytes).context("pty write")?;
        g.writer.flush().ok();
        Ok(())
    }

    /// Drain OSC-sniffed cwd + command lines (newest-ish order preserved).
    pub fn drain_shell_events(&self) -> (Vec<String>, Vec<String>) {
        let mut g = self.inner.lock();
        (
            std::mem::take(&mut g.pending_dirs),
            std::mem::take(&mut g.pending_commands),
        )
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let mut g = self.inner.lock();
        let geom = TermGeom::new(cols as usize, rows as usize);
        g.geom = geom;
        g.term.resize(geom);
        let Some(master) = g.master.as_mut() else {
            bail!("pty already closed");
        };
        master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("pty resize")?;
        g.bump();
        Ok(())
    }

    pub fn process_id(&self) -> Option<u32> {
        self.inner.lock().pid
    }

    pub fn kill(&self) {
        let reader = {
            let mut g = self.inner.lock();
            g.alive.store(false, Ordering::Release);
            let _ = g.child_killer.kill();
            // Drop the master so a blocked reader returns and the ConPTY child can exit.
            g.master.take();
            g.reader.take()
        };
        if let Some(reader) = reader {
            let _ = reader.join();
        }
        let child = {
            let mut g = self.inner.lock();
            g.pid = None;
            g.child.take()
        };
        if let Some(mut child) = child {
            wait_child(&mut *child);
        }
        clear_pending(self.id.as_str());
    }
}

fn wait_child(child: &mut dyn portable_pty::Child) {
    for _ in 0..50 {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl PaneInner {
    fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            if let Event::PtyWrite(text) = ev {
                let _ = self.writer.write_all(text.as_bytes());
                let _ = self.writer.flush();
            }
        }
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.snapshot = extract_visible(&self.term, self.revision);
    }

    fn advance(&mut self, bytes: &[u8], pane_id: &str) {
        let sniff = cwd::sniff_cwd(pane_id, &String::from_utf8_lossy(bytes));
        if let Some(c) = sniff.cwd {
            let next = PathBuf::from(&c);
            if next != self.cwd {
                self.pending_dirs.push(c.clone());
            }
            self.cwd = next;
        }
        for cmd in sniff.commands {
            if !cmd.is_empty() {
                self.pending_commands.push(cmd);
            }
        }
        // Feed original bytes so VTE still sees OSC it understands; stripped path is for noise-free display.
        self.parser.advance(&mut self.term, bytes);
        self.drain_events();
        self.bump();
    }
}

pub struct TermHub {
    panes: Mutex<HashMap<String, Arc<PaneHandle>>>,
    profiles: Mutex<Vec<ShellProfile>>,
    default_profile: Mutex<String>,
    pty_system: Box<dyn PtySystem + Send>,
}

impl Default for TermHub {
    fn default() -> Self {
        Self::new()
    }
}

impl TermHub {
    pub fn new() -> Self {
        let profiles = crate::profiles::builtin_profiles();
        let default_profile = default_profile_id(&profiles);
        Self {
            panes: Mutex::new(HashMap::new()),
            profiles: Mutex::new(profiles),
            default_profile: Mutex::new(default_profile),
            pty_system: native_pty_system(),
        }
    }

    pub fn count(&self) -> usize {
        self.panes.lock().len()
    }

    pub fn set_profiles(&self, profiles: Vec<ShellProfile>, default_id: String) {
        *self.profiles.lock() = profiles;
        *self.default_profile.lock() = default_id;
    }

    pub fn get(&self, id: &str) -> Option<Arc<PaneHandle>> {
        self.panes.lock().get(id).cloned()
    }

    pub fn ids(&self) -> Vec<String> {
        self.panes.lock().keys().cloned().collect()
    }

    pub fn spawn(
        &self,
        id: impl Into<String>,
        cwd: Option<&str>,
        cols: u16,
        rows: u16,
        profile_id: Option<&str>,
    ) -> Result<Arc<PaneHandle>> {
        let id = id.into();
        {
            let panes = self.panes.lock();
            if panes.len() >= MAX_LIVE_PTYS {
                bail!("pane budget exceeded (max {MAX_LIVE_PTYS} live PTYs)");
            }
            if panes.contains_key(&id) {
                bail!("pane `{id}` already exists");
            }
        }

        let profiles = self.profiles.lock().clone();
        let fallback = self.default_profile.lock().clone();
        let profile = pick_profile(&profiles, profile_id, &fallback);
        let resolved = resolve_profile(&profile);
        let cwd_path = resolve_spawn_cwd(cwd.unwrap_or(""));

        let handle = spawn_pane(
            self.pty_system.as_ref(),
            PaneId::new(id.clone()),
            &resolved,
            cwd_path,
            cols.max(1),
            rows.max(1),
        )?;
        let arc = Arc::new(handle);
        self.panes.lock().insert(id, arc.clone());
        Ok(arc)
    }

    /// Spawn using the built-in `cmd` profile on Windows so shutdown tests stay fast.
    #[cfg(test)]
    pub fn spawn_test_shell(&self, id: impl Into<String>) -> Result<Arc<PaneHandle>> {
        let profile = if cfg!(windows) { Some("cmd") } else { None };
        self.spawn(id, None, 80, 24, profile)
    }

    pub fn kill(&self, id: &str) {
        if let Some(p) = self.panes.lock().remove(id) {
            p.kill();
        }
    }

    pub fn kill_all(&self) {
        let mut panes = self.panes.lock();
        for (_, p) in panes.drain() {
            p.kill();
        }
    }
}

impl Drop for TermHub {
    fn drop(&mut self) {
        self.kill_all();
    }
}

fn spawn_pane(
    pty_system: &dyn PtySystem,
    id: PaneId,
    resolved: &ResolvedProfile,
    cwd: PathBuf,
    cols: u16,
    rows: u16,
) -> Result<PaneHandle> {
    let pair = pty_system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .context("openpty")?;

    let mut cmd = CommandBuilder::new(resolved.shell.as_os_str());
    for a in &resolved.args {
        cmd.arg(a);
    }
    cmd.cwd(&cwd);
    for (k, v) in &resolved.env {
        cmd.env(k, v);
    }

    let child = pair
        .slave
        .spawn_command(cmd)
        .with_context(|| format!("spawn {}", resolved.shell.display()))?;
    let pid = child.process_id();
    let killer = child.clone_killer();

    let mut reader = pair.master.try_clone_reader().context("clone pty reader")?;
    let writer = pair.master.take_writer().context("pty writer")?;

    let (event_tx, event_rx) = mpsc::channel();
    let proxy = EventProxy { tx: event_tx };
    let geom = TermGeom::new(cols as usize, rows as usize);
    let config = TermConfig {
        scrolling_history: 5_000,
        ..TermConfig::default()
    };
    let term = Term::new(config, &geom, proxy);
    let snapshot = extract_visible(&term, 0);

    let alive = Arc::new(AtomicBool::new(true));
    let rev = Arc::new(AtomicU64::new(0));
    let inner = Arc::new(Mutex::new(PaneInner {
        term,
        parser: Processor::<StdSyncHandler>::new(),
        writer,
        cwd,
        geom,
        revision: 0,
        snapshot,
        event_rx,
        alive: alive.clone(),
        reader: None,
        pending_commands: Vec::new(),
        pending_dirs: Vec::new(),
        master: Some(pair.master),
        child: Some(child),
        child_killer: killer,
        pid,
    }));

    let reader_inner = inner.clone();
    let reader_rev = rev.clone();
    let reader_alive = alive.clone();
    let reader_id = id.0.clone();
    let reader = thread::Builder::new()
        .name(format!("pty-{}", id.0))
        .spawn(move || {
            let panic_label = format!("pty-{}", reader_id);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut buf = [0u8; 64 * 1024];
                while reader_alive.load(Ordering::Acquire) {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let mut g = reader_inner.lock();
                            g.advance(&buf[..n], &reader_id);
                            reader_rev.store(g.revision, Ordering::Release);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(4));
                        }
                        Err(_) => break,
                    }
                }
                reader_alive.store(false, Ordering::Release);
            }));
            if let Err(payload) = result {
                crate::crash::log_thread_panic(&panic_label, payload);
            }
        })
        .context("spawn reader thread")?;

    {
        let mut g = inner.lock();
        g.reader = Some(reader);
    }

    // Drop slave so the child owns the other end.
    drop(pair.slave);

    Ok(PaneHandle { id, inner, rev })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pid_alive(pid: u32) -> bool {
        #[cfg(windows)]
        {
            let output = std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH"])
                .output()
                .expect("tasklist");
            let text = String::from_utf8_lossy(&output.stdout);
            text.lines()
                .any(|line| line.split_whitespace().any(|tok| tok == pid.to_string()))
        }
        #[cfg(not(windows))]
        {
            std::path::Path::new(&format!("/proc/{pid}")).exists()
        }
    }

    fn wait_until_dead(pid: u32) {
        for _ in 0..50 {
            if !pid_alive(pid) {
                return;
            }
            thread::sleep(Duration::from_millis(40));
        }
        panic!("process {pid} still alive after shutdown");
    }

    #[test]
    fn hub_starts_empty() {
        let hub = TermHub::new();
        assert_eq!(hub.count(), 0);
    }

    #[test]
    fn kill_reaps_child_process() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("kill-one").expect("spawn test shell");
        let pid = pane.process_id().expect("child pid");
        assert!(pid_alive(pid), "child {pid} should be running");
        hub.kill("kill-one");
        wait_until_dead(pid);
        assert_eq!(hub.count(), 0);
    }

    #[test]
    fn drop_hub_reaps_all_children() {
        let pid = {
            let hub = TermHub::new();
            let pane = hub.spawn_test_shell("drop-hub").expect("spawn test shell");
            pane.process_id().expect("child pid")
        };
        wait_until_dead(pid);
    }

    #[test]
    fn drop_hub_reaps_default_shell() {
        let pid = {
            let hub = TermHub::new();
            let pane = hub
                .spawn("drop-default", None, 80, 24, None)
                .expect("spawn default shell");
            pane.process_id().expect("child pid")
        };
        wait_until_dead(pid);
    }
}
