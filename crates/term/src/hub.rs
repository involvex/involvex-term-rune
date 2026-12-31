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
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{ClipboardType, Config as TermConfig, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use anyhow::{Context, Result, bail};
use parking_lot::{Mutex, RwLock};
use portable_pty::{CommandBuilder, MasterPty, PtySize, PtySystem, native_pty_system};

use crate::cwd::{self, clear_pending};
use crate::marks::{self, MAX_PROMPT_MARKS, MarkKind, PromptMark, RawMark};
use crate::profiles::{
    ResolvedProfile, ShellProfile, default_profile_id, pick_profile, resolve_profile,
    resolve_spawn_cwd,
};
use crate::rows::{TermGeom, ThemeColors, VisibleSnapshot, extract_visible_with_theme};
use crate::select::{CellPos, TermSelection, line_bounds, selected_text, view_selection, word_at};

/// Hard ceiling matching Electron MAX_LIVE_PTYS.
pub const MAX_LIVE_PTYS: usize = 24;

/// OSC 52 store/reply size cap, matching the clipboard-ring entry cap.
pub const MAX_OSC52_BYTES: usize = 64 * 1024;

const MAX_PENDING_MARK_OSC: usize = 4096;

const MAX_PENDING_CLIPBOARD_STORES: usize = 8;

/// Cap on raw B→C command bytes kept while a shell types a line.
const MAX_BC_CAPTURE: usize = 4096;

/// Cap on a sanitized B→C command recorded into shell memory.
const MAX_BC_COMMAND_CHARS: usize = 512;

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

/// Byte sink for a pane: a live PTY writer, or an SSH connection handle
/// whose input/resize/disconnect travel over its command channel.
enum PaneWriter {
    Pty(Box<dyn Write + Send>),
    Ssh(ssh::SshHandle),
}

impl PaneWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        match self {
            PaneWriter::Pty(w) => {
                w.write_all(bytes).context("pty write")?;
                w.flush().ok();
                Ok(())
            }
            PaneWriter::Ssh(handle) => {
                handle.write_input(bytes);
                Ok(())
            }
        }
    }

    fn is_ssh(&self) -> bool {
        matches!(self, PaneWriter::Ssh(_))
    }
}

type ClipboardLoadFormat = Arc<dyn Fn(&str) -> String + Sync + Send + 'static>;

fn pane_term_config(history: usize, osc52: bool) -> TermConfig {
    TermConfig {
        scrolling_history: history,
        // App default is off. Alacritty's own default is OnlyCopy, so this
        // helper is the only place panes pick a mode.
        osc52: if osc52 {
            Osc52::CopyPaste
        } else {
            Osc52::Disabled
        },
        ..TermConfig::default()
    }
}

fn clip_osc52_reply(text: &str) -> &str {
    if text.len() <= MAX_OSC52_BYTES {
        return text;
    }
    let mut end = MAX_OSC52_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

struct PaneInner {
    term: Term<EventProxy>,
    parser: Processor<StdSyncHandler>,
    writer: PaneWriter,
    cwd: PathBuf,
    geom: TermGeom,
    revision: u64,
    snapshot: Arc<VisibleSnapshot>,
    /// True when the VTE changed since the last extract. The PTY/SSH path sets
    /// this instead of extracting so flood output does not rebuild the grid
    /// under the pane lock on every chunk.
    dirty: bool,
    event_rx: Receiver<Event>,
    alive: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    /// OSC 633 E command lines pending drain into shell memory.
    pending_commands: Vec<String>,
    /// OSC cwd updates pending drain into shell memory.
    pending_dirs: Vec<String>,
    /// Prompt / command marks from OSC 133/633 and manual mark-prompt.
    marks: Vec<PromptMark>,
    /// Incomplete OSC 133/633 bytes held until the terminator arrives.
    pending_osc_tail: Vec<u8>,
    /// True between OSC 133/633 `B` and `C` while the command line is echoed.
    bc_capturing: bool,
    /// Raw bytes echoed between `B` and `C`.
    bc_buf: Vec<u8>,
    /// Sanitized B→C command waiting for `D`/`A` unless `633;E` arrived.
    bc_candidate: Option<String>,
    /// `633;E` arrived for the current command, so B→C must not also record it.
    bc_saw_e: bool,
    /// Kept so the PTY stays open for the child lifetime.
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    child_killer: Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
    pid: Option<u32>,
    selection: Option<TermSelection>,
    cols: u16,
    rows: u16,
    theme: ThemeColors,
    /// Last OSC 0/2 title, sanitized. `None` after reset or when never set.
    title: Option<String>,
    /// Sticky BEL until the UI takes it.
    bell: bool,
    /// Scrollback used when rebuilding `TermConfig` for an OSC 52 toggle.
    history: usize,
    osc52: bool,
    /// OSC 52 clipboard stores (`c` target) waiting for the UI.
    pending_clipboard_stores: Vec<String>,
    /// OSC 52 clipboard reads (`c` target) waiting for Allow/Deny.
    pending_clipboard_loads: Vec<ClipboardLoadFormat>,
    /// The read currently shown in the prompt. Formatter stays here until answer/drop.
    claimed_clipboard_load: Option<ClipboardLoadFormat>,
    #[cfg(test)]
    extracts: u64,
}

const MAX_TITLE_CHARS: usize = 128;

fn sanitize_title(raw: &str) -> Option<String> {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        out.push(ch);
        if out.chars().count() >= MAX_TITLE_CHARS {
            break;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

pub struct PaneHandle {
    id: PaneId,
    inner: Arc<Mutex<PaneInner>>,
    rev: Arc<AtomicU64>,
    /// Last published grid. Readers clone the `Arc` without waiting on VTE parse.
    published: Arc<RwLock<Arc<VisibleSnapshot>>>,
}

impl PaneHandle {
    pub fn id(&self) -> &PaneId {
        &self.id
    }

    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> Arc<VisibleSnapshot> {
        let published = self.published.read().clone();
        if published.revision == self.rev.load(Ordering::Acquire) {
            return published;
        }
        self.refresh_snapshot()
    }

    fn publish(&self, snap: Arc<VisibleSnapshot>) {
        *self.published.write() = snap;
    }

    fn refresh_snapshot(&self) -> Arc<VisibleSnapshot> {
        let mut g = self.inner.lock();
        g.drain_events();
        let snap = g.ensure_snapshot();
        self.rev.store(g.revision, Ordering::Release);
        drop(g);
        self.publish(Arc::clone(&snap));
        snap
    }

    fn commit_ui_snapshot(&self, g: &mut PaneInner) -> Arc<VisibleSnapshot> {
        let snap = g.bump();
        self.rev.store(g.revision, Ordering::Release);
        snap
    }

    fn set_theme(&self, theme: ThemeColors) {
        let snap = {
            let mut g = self.inner.lock();
            if g.theme == theme {
                return;
            }
            g.theme = theme;
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn app_cursor(&self) -> bool {
        self.inner.lock().term.mode().contains(TermMode::APP_CURSOR)
    }

    pub fn clear_buffer(&self) {
        let at_prompt = {
            let mut g = self.inner.lock();
            // Check the last visible line before wiping the VTE; the cleared snapshot has no prompt.
            let snap = g.ensure_snapshot();
            let at_prompt = snap
                .lines
                .iter()
                .rev()
                .map(|line| line.text.trim_end())
                .find(|text| !text.is_empty())
                .is_some_and(|text| {
                    text.contains('>') || text.ends_with('$') || text.ends_with('#')
                });
            // MutexGuard does not split-borrow fields; rebind so parser + term can be borrowed together.
            let inner = &mut *g;
            inner
                .parser
                .advance(&mut inner.term, b"\x1b[2J\x1b[3J\x1b[H");
            g.selection = None;
            g.marks.clear();
            g.pending_osc_tail.clear();
            g.reset_bc_capture();
            let snap = self.commit_ui_snapshot(&mut g);
            drop(g);
            self.publish(snap);
            at_prompt
        };
        // Only cancel the line when the shell looks idle at a prompt. A running
        // foreground command must keep running; Clear buffer then only wipes the VTE.
        if at_prompt {
            let _ = self.write(b"\x03");
        }
    }

    pub fn cwd(&self) -> PathBuf {
        self.inner.lock().cwd.clone()
    }

    /// Latest OSC 0/2 title for this pane, if the shell has set one.
    pub fn shell_title(&self) -> Option<String> {
        let mut g = self.inner.lock();
        g.drain_events();
        g.title.clone()
    }

    /// Consume a pending BEL. Returns true once per coalesced burst.
    pub fn take_bell(&self) -> bool {
        let mut g = self.inner.lock();
        g.drain_events();
        let rang = g.bell;
        g.bell = false;
        rang
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut g = self.inner.lock();
        g.writer.write_all(bytes)
    }

    /// Feed remote bytes into the VTE (SSH channel output). Mirrors what
    /// the PTY reader thread does for local panes.
    pub fn feed_output(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut g = self.inner.lock();
        g.advance(bytes, &self.id.0);
        // Parse-only: extract happens on the next snapshot() so flood output
        // does not rebuild the visible grid under this lock on every chunk.
        self.rev.store(g.revision, Ordering::Release);
    }

    pub fn is_ssh(&self) -> bool {
        self.inner.lock().writer.is_ssh()
    }

    /// Drain OSC-sniffed cwd + command lines (newest-ish order preserved).
    pub fn drain_shell_events(&self) -> (Vec<String>, Vec<String>) {
        let mut g = self.inner.lock();
        (
            std::mem::take(&mut g.pending_dirs),
            std::mem::take(&mut g.pending_commands),
        )
    }

    /// Clone live prompt marks, dropping any whose line has left scrollback.
    pub fn prompt_marks(&self) -> Vec<PromptMark> {
        let mut g = self.inner.lock();
        g.prune_evicted_marks();
        g.marks.clone()
    }

    /// Place a manual mark at the cursor. Returns false when an anchor already
    /// sits on that cell.
    pub fn mark_at_cursor(&self) -> bool {
        let snap = {
            let mut g = self.inner.lock();
            if !g.record_mark(MarkKind::Manual, None, true) {
                return false;
            }
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
        true
    }

    /// Scrollback-absolute line of the live cursor.
    pub fn abs_cursor_line(&self) -> i64 {
        let g = self.inner.lock();
        g.abs_cursor().0
    }

    /// Scroll so `abs_line` is the top visible row. Returns the viewport row,
    /// or `None` when the line has been evicted from scrollback.
    pub fn reveal_line(&self, abs_line: i64) -> Option<usize> {
        let snap = {
            let mut g = self.inner.lock();
            let history = g.term.history_size() as i64;
            let line_coord = abs_line - history;
            if line_coord < -history {
                return None;
            }
            let target = (history - abs_line).clamp(0, history) as usize;
            let current = g.term.grid().display_offset();
            if target != current {
                let delta =
                    (target as i64 - current as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                g.term.scroll_display(Scroll::Delta(delta));
                g.selection = None;
            }
            let offset = g.term.grid().display_offset() as i64;
            let row = (line_coord + offset).max(0) as usize;
            let snap = self.commit_ui_snapshot(&mut g);
            (snap, row)
        };
        self.publish(snap.0);
        Some(snap.1)
    }

    /// Drain OSC 52 clipboard stores for the `c` target. Oversize stores were
    /// already dropped at event time.
    pub fn drain_clipboard_stores(&self) -> Vec<String> {
        let mut g = self.inner.lock();
        g.drain_events();
        std::mem::take(&mut g.pending_clipboard_stores)
    }

    /// Claim the oldest unclaimed OSC 52 read. Returns true when this pane now
    /// holds a claimed read waiting for Allow or Deny.
    pub fn take_clipboard_load(&self) -> bool {
        let mut g = self.inner.lock();
        g.drain_events();
        if g.claimed_clipboard_load.is_some() || g.pending_clipboard_loads.is_empty() {
            return false;
        }
        g.claimed_clipboard_load = Some(g.pending_clipboard_loads.remove(0));
        true
    }

    /// True when a claimed or queued OSC 52 read is outstanding.
    pub fn has_clipboard_load(&self) -> bool {
        let mut g = self.inner.lock();
        g.drain_events();
        g.claimed_clipboard_load.is_some() || !g.pending_clipboard_loads.is_empty()
    }

    /// Drop unclaimed OSC 52 reads so a second request cannot stack a prompt.
    pub fn discard_queued_clipboard_loads(&self) {
        let mut g = self.inner.lock();
        g.drain_events();
        g.pending_clipboard_loads.clear();
    }

    /// Reply to the claimed OSC 52 read. Truncates to [`MAX_OSC52_BYTES`] on a
    /// char boundary. No-ops when nothing is claimed or the pane is gone.
    pub fn answer_clipboard_load(&self, text: &str) {
        let formatted = {
            let mut g = self.inner.lock();
            let Some(format) = g.claimed_clipboard_load.take() else {
                return;
            };
            format(clip_osc52_reply(text))
        };
        let mut g = self.inner.lock();
        let _ = g.writer.write_all(formatted.as_bytes());
    }

    /// Deny the claimed OSC 52 read. The requester gets no reply bytes.
    pub fn drop_clipboard_load(&self) {
        let mut g = self.inner.lock();
        g.drain_events();
        g.claimed_clipboard_load = None;
    }

    pub fn set_osc52(&self, enabled: bool) {
        let mut g = self.inner.lock();
        if g.osc52 == enabled {
            return;
        }
        g.osc52 = enabled;
        let history = g.history;
        g.term.set_options(pane_term_config(history, enabled));
        if !enabled {
            g.pending_clipboard_stores.clear();
            g.pending_clipboard_loads.clear();
            g.claimed_clipboard_load = None;
        }
        g.drain_events();
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let mut g = self.inner.lock();
        if g.cols == cols && g.rows == rows {
            return Ok(());
        }
        let geom = TermGeom::new(cols as usize, rows as usize);
        g.geom = geom;
        g.term.resize(geom);
        match &mut g.writer {
            PaneWriter::Ssh(handle) => handle.resize(cols, rows),
            PaneWriter::Pty(_) => {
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
            }
        }
        g.cols = cols;
        g.rows = rows;
        g.selection = None;
        g.marks.clear();
        g.pending_osc_tail.clear();
        g.reset_bc_capture();
        let snap = self.commit_ui_snapshot(&mut g);
        drop(g);
        self.publish(snap);
        Ok(())
    }

    pub fn size(&self) -> (u16, u16) {
        let g = self.inner.lock();
        (g.cols, g.rows)
    }

    pub fn scroll_lines(&self, delta: i32) {
        let snap = {
            let mut g = self.inner.lock();
            g.term.scroll_display(Scroll::Delta(delta));
            g.selection = None;
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn scroll_page(&self, up: bool) {
        let snap = {
            let mut g = self.inner.lock();
            g.term
                .scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
            g.selection = None;
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn scroll_to_bottom(&self) {
        let snap = {
            let mut g = self.inner.lock();
            if g.term.grid().display_offset() == 0 {
                return;
            }
            g.term.scroll_display(Scroll::Bottom);
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn scroll_to_offset(&self, offset: usize) {
        let snap = {
            let mut g = self.inner.lock();
            let current = g.term.grid().display_offset();
            let history = g.term.history_size();
            let target = offset.min(history);
            if target == current {
                return;
            }
            let delta =
                (target as i64 - current as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            g.term.scroll_display(Scroll::Delta(delta));
            g.selection = None;
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn bracketed_paste(&self) -> bool {
        self.inner
            .lock()
            .term
            .mode()
            .contains(TermMode::BRACKETED_PASTE)
    }

    pub fn set_selection(&self, anchor: CellPos, focus: CellPos) {
        let snap = {
            let mut g = self.inner.lock();
            g.selection = Some(TermSelection { anchor, focus });
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn clear_selection(&self) {
        let snap = {
            let mut g = self.inner.lock();
            if g.selection.take().is_none() {
                return;
            }
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn selection(&self) -> Option<TermSelection> {
        self.inner.lock().selection
    }

    pub fn selected_text(&self) -> Option<String> {
        let mut g = self.inner.lock();
        let sel = g.selection?;
        let snap = g.ensure_snapshot();
        let text = selected_text(&snap, sel);
        if text.is_empty() { None } else { Some(text) }
    }

    pub fn select_word(&self, row: usize, col: usize) {
        let snap = {
            let mut g = self.inner.lock();
            let current = g.ensure_snapshot();
            let line = current
                .lines
                .get(row)
                .map(|l| l.text.as_str())
                .unwrap_or("");
            let (start, end) = word_at(line, col);
            g.selection = Some(TermSelection {
                anchor: CellPos { row, col: start },
                focus: CellPos { row, col: end },
            });
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn select_line(&self, row: usize) {
        let snap = {
            let mut g = self.inner.lock();
            let current = g.ensure_snapshot();
            let line = current
                .lines
                .get(row)
                .map(|l| l.text.as_str())
                .unwrap_or("");
            let (start, end) = line_bounds(line);
            g.selection = Some(TermSelection {
                anchor: CellPos { row, col: start },
                focus: CellPos { row, col: end },
            });
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn select_all_visible(&self) {
        let snap = {
            let mut g = self.inner.lock();
            let current = g.ensure_snapshot();
            let rows = current.rows.saturating_sub(1);
            let cols = current.cols.saturating_sub(1);
            g.selection = Some(TermSelection {
                anchor: CellPos { row: 0, col: 0 },
                focus: CellPos {
                    row: rows,
                    col: cols,
                },
            });
            self.commit_ui_snapshot(&mut g)
        };
        self.publish(snap);
    }

    pub fn process_id(&self) -> Option<u32> {
        self.inner.lock().pid
    }

    #[cfg(test)]
    pub fn extract_count(&self) -> u64 {
        self.inner.lock().extracts
    }

    pub fn kill(&self) {
        let reader = {
            let mut g = self.inner.lock();
            g.alive.store(false, Ordering::Release);
            if let PaneWriter::Ssh(handle) = &g.writer {
                handle.disconnect();
            }
            if let Some(killer) = g.child_killer.as_mut() {
                let _ = killer.kill();
            }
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
            match ev {
                Event::PtyWrite(text) => {
                    let _ = self.writer.write_all(text.as_bytes());
                }
                Event::Title(title) => {
                    let next = sanitize_title(&title);
                    if self.title != next {
                        self.title = next;
                        self.mark_dirty();
                    }
                }
                Event::ResetTitle => {
                    if self.title.take().is_some() {
                        self.mark_dirty();
                    }
                }
                Event::Bell if !self.bell => {
                    self.bell = true;
                    self.mark_dirty();
                }
                Event::Bell => {}
                Event::ClipboardStore(ClipboardType::Clipboard, text) => {
                    if text.len() <= MAX_OSC52_BYTES {
                        if self.pending_clipboard_stores.len() >= MAX_PENDING_CLIPBOARD_STORES {
                            self.pending_clipboard_stores.remove(0);
                        }
                        self.pending_clipboard_stores.push(text);
                    }
                }
                Event::ClipboardLoad(ClipboardType::Clipboard, format) => {
                    self.pending_clipboard_loads.push(format);
                }
                Event::ClipboardStore(_, _) | Event::ClipboardLoad(_, _) => {}
                _ => {}
            }
        }
    }

    fn mark_dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
    }

    fn ensure_snapshot(&mut self) -> Arc<VisibleSnapshot> {
        if !self.dirty {
            return Arc::clone(&self.snapshot);
        }
        let mut snap = extract_visible_with_theme(&self.term, self.revision, self.theme);
        snap.selection = self.selection.and_then(view_selection);
        let snap = Arc::new(snap);
        self.snapshot = Arc::clone(&snap);
        self.dirty = false;
        #[cfg(test)]
        {
            self.extracts = self.extracts.wrapping_add(1);
        }
        snap
    }

    fn bump(&mut self) -> Arc<VisibleSnapshot> {
        self.mark_dirty();
        self.ensure_snapshot()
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
                self.note_osc633_e();
                if self.pending_commands.last() != Some(&cmd) {
                    self.pending_commands.push(cmd);
                }
            }
        }
        self.feed_with_marks(bytes);
        self.drain_events();
        // Typing returns the view to the live screen, matching Windows Terminal.
        if self.term.grid().display_offset() != 0 {
            self.term.scroll_display(Scroll::Bottom);
        }
        self.mark_dirty();
    }

    fn feed_with_marks(&mut self, bytes: &[u8]) {
        if self.pending_osc_tail.is_empty() && !contains_osc_intro(bytes) {
            // Feed original bytes so VTE still sees OSC it understands.
            self.capture_bc_bytes(bytes);
            self.parser.advance(&mut self.term, bytes);
            return;
        }

        let owned;
        let feed: &[u8] = if self.pending_osc_tail.is_empty() {
            bytes
        } else {
            let mut buf = std::mem::take(&mut self.pending_osc_tail);
            buf.extend_from_slice(bytes);
            owned = buf;
            &owned
        };

        let (events, incomplete) = marks::scan_marks(feed);
        let oversize =
            incomplete.is_some_and(|start| feed.len().saturating_sub(start) > MAX_PENDING_MARK_OSC);
        let feed_end = if oversize {
            feed.len()
        } else {
            incomplete.unwrap_or(feed.len())
        };

        let mut pos = 0;
        let mut captured = 0;
        for event in events {
            if event.start > pos {
                self.parser.advance(&mut self.term, &feed[pos..event.start]);
            }
            if event.start > captured {
                self.capture_bc_bytes(&feed[captured..event.start]);
            }
            self.record_raw_mark(event);
            pos = event.start;
            captured = event.end;
        }
        if pos < feed_end {
            self.parser.advance(&mut self.term, &feed[pos..feed_end]);
        }
        if feed_end > captured {
            self.capture_bc_bytes(&feed[captured..feed_end]);
        }
        if !oversize && let Some(start) = incomplete {
            self.pending_osc_tail = feed[start..].to_vec();
        }
    }

    fn record_raw_mark(&mut self, event: RawMark) {
        if self.record_mark(event.kind, event.exit_code, false) {
            self.on_mark_for_bc(event.kind);
        }
    }

    fn reset_bc_capture(&mut self) {
        self.bc_capturing = false;
        self.bc_buf.clear();
        self.bc_candidate = None;
        self.bc_saw_e = false;
    }

    fn note_osc633_e(&mut self) {
        // Sniff runs before mark scanning, so `E` in the same chunk as `B`/`C`
        // must stick across CommandStart.
        self.bc_saw_e = true;
        self.bc_candidate = None;
    }

    fn capture_bc_bytes(&mut self, bytes: &[u8]) {
        if !self.bc_capturing || bytes.is_empty() {
            return;
        }
        let room = MAX_BC_CAPTURE.saturating_sub(self.bc_buf.len());
        if room == 0 {
            return;
        }
        self.bc_buf
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    fn on_mark_for_bc(&mut self, kind: MarkKind) {
        match kind {
            MarkKind::CommandStart => {
                self.flush_bc_candidate();
                self.bc_capturing = true;
                self.bc_buf.clear();
            }
            MarkKind::OutputStart => {
                if self.bc_capturing {
                    if !self.bc_saw_e {
                        self.bc_candidate = sanitize_bc_command(&self.bc_buf);
                    }
                    self.bc_capturing = false;
                    self.bc_buf.clear();
                }
            }
            MarkKind::Finished | MarkKind::Prompt => {
                self.flush_bc_candidate();
            }
            MarkKind::Manual => {}
        }
    }

    fn flush_bc_candidate(&mut self) {
        if let Some(cmd) = self.bc_candidate.take()
            && !self.bc_saw_e
            && self.pending_commands.last() != Some(&cmd)
        {
            self.pending_commands.push(cmd);
        }
        self.bc_saw_e = false;
        self.bc_capturing = false;
        self.bc_buf.clear();
    }

    fn record_mark(&mut self, kind: MarkKind, exit_code: Option<i32>, manual: bool) -> bool {
        if !manual && self.term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        self.prune_evicted_marks();
        let (line, col) = self.abs_cursor();
        if kind.is_anchor()
            && self
                .marks
                .iter()
                .any(|m| m.kind.is_anchor() && m.line == line && m.col == col)
        {
            return false;
        }
        self.marks.push(PromptMark {
            line,
            col,
            kind,
            exit_code,
        });
        if self.marks.len() > MAX_PROMPT_MARKS {
            let drop_n = self.marks.len() - MAX_PROMPT_MARKS;
            self.marks.drain(..drop_n);
        }
        true
    }

    fn prune_evicted_marks(&mut self) {
        let history = self.term.history_size() as i64;
        self.marks.retain(|m| m.line - history >= -history);
    }

    fn abs_cursor(&self) -> (i64, usize) {
        let point = self.term.grid().cursor.point;
        (
            self.term.history_size() as i64 + point.line.0 as i64,
            point.column.0,
        )
    }
}

fn contains_osc_intro(bytes: &[u8]) -> bool {
    bytes.windows(2).any(|w| w == [0x1b, b']']) || bytes.last() == Some(&0x1b)
}

/// Turn echoed B→C bytes into a single command line. Hidden-input prompts never
/// echo the secret, so only the visible command text is kept.
fn sanitize_bc_command(raw: &[u8]) -> Option<String> {
    let lossy = String::from_utf8_lossy(raw);
    let last = lossy
        .rsplit(['\r', '\n'])
        .find(|part| !part.trim().is_empty())
        .unwrap_or("");
    let stripped = strip_terminal_controls(last);
    let trimmed = stripped.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c.is_control()) {
        return None;
    }
    let mut out = String::new();
    for ch in trimmed.chars() {
        if ch.is_control() {
            continue;
        }
        out.push(ch);
        if out.chars().count() >= MAX_BC_COMMAND_CHARS {
            break;
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() { None } else { Some(out) }
}

fn strip_terminal_controls(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'[' => {
                    i += 1;
                    while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                }
                b']' => {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                _ => {
                    i += 1;
                }
            }
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub struct TermHub {
    panes: Mutex<HashMap<String, Arc<PaneHandle>>>,
    profiles: Mutex<Vec<ShellProfile>>,
    default_profile: Mutex<String>,
    spawn_env: Mutex<Vec<(String, String)>>,
    pty_system: Box<dyn PtySystem + Send>,
    scrollback: Mutex<usize>,
    theme: Mutex<ThemeColors>,
    osc52: Mutex<bool>,
    waker: Arc<Mutex<Option<WakeFn>>>,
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
            spawn_env: Mutex::new(Vec::new()),
            pty_system: native_pty_system(),
            scrollback: Mutex::new(5_000),
            theme: Mutex::new(ThemeColors::default()),
            osc52: Mutex::new(false),
            waker: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_osc52(&self, enabled: bool) {
        *self.osc52.lock() = enabled;
        for pane in self.panes.lock().values() {
            pane.set_osc52(enabled);
        }
    }

    pub fn set_theme_colors(&self, theme: ThemeColors) {
        let mut current = self.theme.lock();
        if *current == theme {
            return;
        }
        *current = theme;
        drop(current);
        for pane in self.panes.lock().values() {
            pane.set_theme(theme);
        }
    }

    pub fn set_scrollback(&self, lines: u32) {
        *self.scrollback.lock() = lines.clamp(100, 100_000) as usize;
    }

    pub fn set_waker(&self, waker: WakeFn) {
        *self.waker.lock() = Some(waker);
    }

    pub fn wake_fn(&self) -> Option<WakeFn> {
        self.waker.lock().clone()
    }

    pub fn revision_signature(&self) -> u64 {
        let panes = self.panes.lock();
        let mut sig = panes.len() as u64;
        for (id, pane) in panes.iter() {
            sig = sig.wrapping_mul(16777619) ^ pane.revision();
            for b in id.as_bytes() {
                sig = sig.wrapping_mul(16777619) ^ u64::from(*b);
            }
        }
        sig
    }

    pub fn count(&self) -> usize {
        self.panes.lock().len()
    }

    pub fn set_profiles(&self, profiles: Vec<ShellProfile>, default_id: String) {
        *self.profiles.lock() = profiles;
        *self.default_profile.lock() = default_id;
    }

    pub fn set_spawn_env(&self, env: Vec<(String, String)>) {
        *self.spawn_env.lock() = env;
    }

    pub fn profiles(&self) -> Vec<ShellProfile> {
        self.profiles.lock().clone()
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

        let history = *self.scrollback.lock();
        let theme = *self.theme.lock();
        let extra_env = self.spawn_env.lock().clone();
        let osc52 = *self.osc52.lock();
        let opts = SpawnOpts {
            cols: cols.max(1),
            rows: rows.max(1),
            history,
            theme,
            waker: self.waker.clone(),
            extra_env,
            osc52,
        };
        let handle = match spawn_pane(
            self.pty_system.as_ref(),
            PaneId::new(id.clone()),
            &resolved,
            cwd_path.clone(),
            opts.clone(),
        ) {
            Ok(handle) => handle,
            Err(first_err) => {
                // Only the pwsh profile falls back. A missing custom, WSL, or cmd
                // binary should stay failed instead of silently opening another shell.
                if profile.id != "pwsh" {
                    return Err(first_err);
                }
                let mut last_err = first_err;
                let mut spawned = None;
                for fallback_id in ["powershell", "cmd"] {
                    let Some(fallback) = profiles.iter().find(|p| p.id == fallback_id) else {
                        continue;
                    };
                    let resolved_fb = resolve_profile(fallback);
                    match spawn_pane(
                        self.pty_system.as_ref(),
                        PaneId::new(id.clone()),
                        &resolved_fb,
                        cwd_path.clone(),
                        opts.clone(),
                    ) {
                        Ok(handle) => {
                            spawned = Some(handle);
                            break;
                        }
                        Err(err) => last_err = err,
                    }
                }
                spawned.ok_or(last_err)?
            }
        };
        let arc = Arc::new(handle);
        self.panes.lock().insert(id, arc.clone());
        Ok(arc)
    }

    /// Register an SSH connection as a pane. The caller owns the
    /// `SshHandle` lifecycle (connect/prompts/SFTP); this pane only
    /// forwards input, resize, and disconnect to it. Counts against the
    /// same live-pane budget as PTY panes.
    pub fn spawn_ssh(
        &self,
        id: impl Into<String>,
        handle: ssh::SshHandle,
        cols: u16,
        rows: u16,
    ) -> Result<Arc<PaneHandle>> {
        let id = id.into();
        {
            let panes = self.panes.lock();
            if panes.len() >= MAX_LIVE_PTYS {
                bail!("pane budget exceeded (max {MAX_LIVE_PTYS} live panes)");
            }
            if panes.contains_key(&id) {
                bail!("pane `{id}` already exists");
            }
        }
        let cols = cols.max(1);
        let rows = rows.max(1);
        let history = *self.scrollback.lock();
        let theme = *self.theme.lock();
        let osc52 = *self.osc52.lock();
        let (event_tx, event_rx) = mpsc::channel();
        let proxy = EventProxy { tx: event_tx };
        let geom = TermGeom::new(cols as usize, rows as usize);
        let config = pane_term_config(history, osc52);
        let term = Term::new(config, &geom, proxy);
        let snapshot = Arc::new(extract_visible_with_theme(&term, 0, theme));
        let inner = Arc::new(Mutex::new(PaneInner {
            term,
            parser: Processor::<StdSyncHandler>::new(),
            writer: PaneWriter::Ssh(handle),
            cwd: resolve_spawn_cwd(""),
            geom,
            theme,
            revision: 0,
            snapshot: Arc::clone(&snapshot),
            dirty: false,
            event_rx,
            alive: Arc::new(AtomicBool::new(true)),
            reader: None,
            pending_commands: Vec::new(),
            pending_dirs: Vec::new(),
            marks: Vec::new(),
            pending_osc_tail: Vec::new(),
            bc_capturing: false,
            bc_buf: Vec::new(),
            bc_candidate: None,
            bc_saw_e: false,
            master: None,
            child: None,
            child_killer: None,
            pid: None,
            selection: None,
            cols,
            rows,
            title: None,
            bell: false,
            history,
            osc52,
            pending_clipboard_stores: Vec::new(),
            pending_clipboard_loads: Vec::new(),
            claimed_clipboard_load: None,
            #[cfg(test)]
            extracts: 1,
        }));
        let arc = Arc::new(PaneHandle {
            id: PaneId::new(id.clone()),
            inner,
            rev: Arc::new(AtomicU64::new(0)),
            published: Arc::new(RwLock::new(snapshot)),
        });
        self.panes.lock().insert(id, arc.clone());
        Ok(arc)
    }

    /// Spawn a quiet test shell so injected OSC is not mixed with live prompt marks.
    /// Windows `cmd` extra args replace the built-in prompt wrap; production panes
    /// still go through [`resolve_profile`].
    #[cfg(test)]
    pub fn spawn_test_shell(&self, id: impl Into<String>) -> Result<Arc<PaneHandle>> {
        if cfg!(windows) {
            let mut profiles = self.profiles.lock().clone();
            if let Some(cmd) = profiles.iter_mut().find(|p| p.id == "cmd") {
                cmd.args = vec!["/d".into(), "/k".into(), "prompt $P$G".into()];
            }
            *self.profiles.lock() = profiles;
            self.spawn(id, None, 80, 24, Some("cmd"))
        } else {
            self.spawn(id, None, 80, 24, None)
        }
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

#[derive(Clone)]
struct SpawnOpts {
    cols: u16,
    rows: u16,
    history: usize,
    theme: ThemeColors,
    waker: Arc<Mutex<Option<WakeFn>>>,
    extra_env: Vec<(String, String)>,
    osc52: bool,
}

fn spawn_pane(
    pty_system: &dyn PtySystem,
    id: PaneId,
    resolved: &ResolvedProfile,
    cwd: PathBuf,
    opts: SpawnOpts,
) -> Result<PaneHandle> {
    let SpawnOpts {
        cols,
        rows,
        history,
        theme,
        waker,
        extra_env,
        osc52,
    } = opts;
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
    for (k, v) in extra_env {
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
    let config = pane_term_config(history, osc52);
    let term = Term::new(config, &geom, proxy);
    let snapshot = Arc::new(extract_visible_with_theme(&term, 0, theme));

    let alive = Arc::new(AtomicBool::new(true));
    let rev = Arc::new(AtomicU64::new(0));
    let inner = Arc::new(Mutex::new(PaneInner {
        term,
        parser: Processor::<StdSyncHandler>::new(),
        writer: PaneWriter::Pty(writer),
        cwd,
        geom,
        theme,
        revision: 0,
        snapshot: Arc::clone(&snapshot),
        dirty: false,
        event_rx,
        alive: alive.clone(),
        reader: None,
        pending_commands: Vec::new(),
        pending_dirs: Vec::new(),
        marks: Vec::new(),
        pending_osc_tail: Vec::new(),
        bc_capturing: false,
        bc_buf: Vec::new(),
        bc_candidate: None,
        bc_saw_e: false,
        master: Some(pair.master),
        child: Some(child),
        child_killer: Some(killer),
        pid,
        selection: None,
        cols,
        rows,
        title: None,
        bell: false,
        history,
        osc52,
        pending_clipboard_stores: Vec::new(),
        pending_clipboard_loads: Vec::new(),
        claimed_clipboard_load: None,
        #[cfg(test)]
        extracts: 1,
    }));

    let reader_inner = inner.clone();
    let reader_rev = rev.clone();
    let reader_alive = alive.clone();
    let reader_id = id.0.clone();
    let reader_waker = waker.clone();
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
                            drop(g);
                            if let Some(wake) = reader_waker.lock().clone() {
                                wake();
                            }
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

    Ok(PaneHandle {
        id,
        inner,
        rev,
        published: Arc::new(RwLock::new(snapshot)),
    })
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

    fn wait_for_text(pane: &PaneHandle, needle: &str, tries: usize) -> bool {
        for _ in 0..tries {
            let snap = pane.snapshot();
            if snap.lines.iter().any(|l| l.text.contains(needle)) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn hub_starts_empty() {
        let hub = TermHub::new();
        assert_eq!(hub.count(), 0);
    }

    #[test]
    fn key_echo_updates_snapshot() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("echo-latency").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        let started = std::time::Instant::now();
        pane.write(b"echo involvex-latency\r").expect("write");
        assert!(
            wait_for_text(&pane, "involvex-latency", 100),
            "shell echo did not appear"
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "echo took {:?}",
            started.elapsed()
        );
        hub.kill("echo-latency");
    }

    #[test]
    fn heavy_output_stays_readable() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("flood").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        #[cfg(windows)]
        pane.write(b"1..400 | ForEach-Object { $_ }\r")
            .expect("write");
        #[cfg(not(windows))]
        pane.write(b"seq 1 400\n").expect("write");
        assert!(wait_for_text(&pane, "400", 150), "flood tail missing");
        pane.write(&[0x03]).expect("ctrl-c");
        hub.kill("flood");
    }

    #[test]
    fn flood_feed_coalesces_extracts_until_snapshot() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("flood-extracts").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        let _ = pane.snapshot();
        let before = pane.extract_count();
        const CHUNKS: u64 = 80;
        for i in 0..CHUNKS {
            pane.feed_output(format!("flood-line-{i}\r\n").as_bytes());
        }
        let after_feed = pane.extract_count();
        assert_eq!(
            after_feed,
            before,
            "feed_output must mark dirty instead of extracting; extracts rose by {}",
            after_feed.saturating_sub(before)
        );
        let snap = pane.snapshot();
        let after_snap = pane.extract_count();
        let coalesced = after_snap.saturating_sub(before);
        assert!(
            coalesced >= 1 && coalesced <= 3,
            "snapshot refresh should extract the coalesced flood a handful of times, not once per chunk; extracts={coalesced}"
        );
        let again = pane.snapshot();
        assert_eq!(
            again.revision, snap.revision,
            "unchanged published snapshot should keep the same revision"
        );
        assert!(
            pane.extract_count().saturating_sub(after_snap) <= 1,
            "a follow-up snapshot must not rebuild the grid once per prior chunk"
        );
        assert!(
            snap.lines.iter().any(|l| l.text.contains("flood-line-")),
            "flooded grid missing from snapshot: {:?}",
            snap.lines
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
        );
        assert_ne!(pane.revision(), 0, "flood must advance the pane revision");
        hub.kill("flood-extracts");
    }

    #[test]
    fn flood_write_and_snapshot_stay_responsive() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("flood-latency").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        let flooding = pane.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let flood = thread::spawn(move || {
            let mut i = 0u64;
            while !stop_flag.load(Ordering::Acquire) {
                flooding.feed_output(format!("flood-latency-{i}\r\n").as_bytes());
                i = i.wrapping_add(1);
            }
        });
        thread::sleep(Duration::from_millis(20));
        let started = std::time::Instant::now();
        for _ in 0..40 {
            pane.write(b"").expect("write during flood");
            let _ = pane.snapshot();
        }
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Release);
        let _ = flood.join();
        hub.kill("flood-latency");
        assert!(
            elapsed < Duration::from_secs(2),
            "write+snapshot during flood took {elapsed:?}"
        );
    }

    #[test]
    fn resize_is_idempotent_when_size_unchanged() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("resize-same").expect("spawn");
        pane.resize(80, 24).expect("resize");
        let rev = pane.snapshot().revision;
        pane.resize(80, 24).expect("resize again");
        assert_eq!(pane.snapshot().revision, rev);
        pane.resize(100, 30).expect("grow");
        assert_ne!(pane.snapshot().revision, rev);
        assert_eq!(pane.size(), (100, 30));
        hub.kill("resize-same");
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

    #[test]
    fn osc_title_is_sanitized_and_reset() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-title").expect("spawn");
        pane.feed_output(b"\x1b]0;Hello\x01Title\x07");
        assert_eq!(pane.shell_title().as_deref(), Some("HelloTitle"));
        let long = "x".repeat(200);
        pane.feed_output(format!("\x1b]2;{long}\x07").as_bytes());
        let title = pane.shell_title().expect("capped title");
        assert_eq!(title.chars().count(), 128);
        pane.feed_output(b"\x1b]0;\x07");
        assert!(
            pane.shell_title().is_none(),
            "empty OSC title should reset: {:?}",
            pane.shell_title()
        );
        hub.kill("osc-title");
    }

    #[test]
    fn bel_sets_and_clears_pending_flag() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bell").expect("spawn");
        assert!(!pane.take_bell());
        pane.feed_output(b"\x07\x07");
        assert!(pane.take_bell(), "BEL must latch until taken");
        assert!(!pane.take_bell(), "second take should be clear");
        hub.kill("osc-bell");
    }

    fn b64(data: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        let mut i = 0;
        while i < data.len() {
            let b0 = data[i];
            let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
            let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
            out.push(TABLE[(b0 >> 2) as usize] as char);
            out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            if i + 1 < data.len() {
                out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
            } else {
                out.push('=');
            }
            if i + 2 < data.len() {
                out.push(TABLE[(b2 & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
            i += 3;
        }
        out
    }

    fn osc52_store(target: char, text: &str) -> Vec<u8> {
        format!("\x1b]52;{target};{}\x07", b64(text.as_bytes())).into_bytes()
    }

    #[test]
    fn osc52_store_surfaces_when_enabled() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-store").expect("spawn");
        pane.feed_output(&osc52_store('c', "hello"));
        assert_eq!(pane.drain_clipboard_stores(), vec!["hello".to_string()]);
        assert!(pane.drain_clipboard_stores().is_empty());
        hub.kill("osc52-store");
    }

    #[test]
    fn osc52_events_ignored_when_disabled() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc52-off").expect("spawn");
        pane.feed_output(&osc52_store('c', "secret"));
        pane.feed_output(b"\x1b]52;c;?\x07");
        assert!(pane.drain_clipboard_stores().is_empty());
        assert!(!pane.take_clipboard_load());
        hub.kill("osc52-off");
    }

    #[test]
    fn osc52_selection_target_is_dropped() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-sel").expect("spawn");
        pane.feed_output(&osc52_store('p', "primary"));
        pane.feed_output(&osc52_store('s', "select"));
        assert!(pane.drain_clipboard_stores().is_empty());
        pane.feed_output(b"\x1b]52;p;?\x07");
        assert!(!pane.take_clipboard_load());
        hub.kill("osc52-sel");
    }

    #[test]
    fn osc52_oversize_store_is_dropped() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-cap").expect("spawn");
        let huge = "x".repeat(MAX_OSC52_BYTES + 1);
        pane.feed_output(&osc52_store('c', &huge));
        assert!(pane.drain_clipboard_stores().is_empty());
        pane.feed_output(&osc52_store('c', "ok"));
        assert_eq!(pane.drain_clipboard_stores(), vec!["ok".to_string()]);
        hub.kill("osc52-cap");
    }

    #[test]
    fn osc52_load_is_claimed_answered_or_dropped() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-load").expect("spawn");
        pane.feed_output(b"\x1b]52;c;?\x07");
        assert!(pane.take_clipboard_load(), "read query should queue a load");
        assert!(
            !pane.take_clipboard_load(),
            "a claimed load must not be claimed again"
        );
        pane.answer_clipboard_load("clip");
        pane.feed_output(b"\x1b]52;c;?\x07");
        assert!(pane.take_clipboard_load());
        pane.drop_clipboard_load();
        pane.answer_clipboard_load("should-noop");
        hub.kill("osc52-load");
    }

    #[test]
    fn osc52_toggle_off_clears_pending_and_ignores_new() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-toggle").expect("spawn");
        pane.feed_output(&osc52_store('c', "keep"));
        hub.set_osc52(false);
        assert!(pane.drain_clipboard_stores().is_empty());
        pane.feed_output(&osc52_store('c', "later"));
        assert!(pane.drain_clipboard_stores().is_empty());
        hub.kill("osc52-toggle");
    }

    #[test]
    fn osc52_pty_query_queues_load() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-pty-query").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        #[cfg(windows)]
        pane.write(
            b"python -c \"import sys; sys.stdout.buffer.write(b'\\x1b]52;c;?\\x07'); sys.stdout.buffer.flush()\"\r",
        )
        .expect("write query");
        #[cfg(not(windows))]
        pane.write(b"printf '\\033]52;c;?\\007'\n")
            .expect("write query");
        let mut claimed = false;
        for _ in 0..80 {
            if pane.take_clipboard_load() {
                claimed = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        hub.kill("osc52-pty-query");
        assert!(
            claimed,
            "OSC 52 read query from the PTY child should queue a load"
        );
    }

    #[test]
    fn osc52_pty_store_surfaces() {
        let hub = TermHub::new();
        hub.set_osc52(true);
        let pane = hub.spawn_test_shell("osc52-pty-store").expect("spawn");
        thread::sleep(Duration::from_millis(200));
        // hello -> aGVsbG8=
        #[cfg(windows)]
        pane.write(
            b"python -c \"import sys; sys.stdout.buffer.write(b'\\x1b]52;c;aGVsbG8=\\x07'); sys.stdout.buffer.flush()\"\r",
        )
        .expect("write store");
        #[cfg(not(windows))]
        pane.write(b"printf '\\033]52;c;aGVsbG8=\\007'\n")
            .expect("write store");
        let mut stores = Vec::new();
        for _ in 0..80 {
            stores.extend(pane.drain_clipboard_stores());
            if !stores.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        hub.kill("osc52-pty-store");
        assert_eq!(stores, vec!["hello".to_string()]);
    }

    fn prompt_anchors(pane: &PaneHandle) -> Vec<PromptMark> {
        pane.prompt_marks()
            .into_iter()
            .filter(|m| m.kind.is_anchor())
            .collect()
    }

    #[test]
    fn osc133_abcd_records_anchors_and_exit_code() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc133-abcd").expect("spawn");
        pane.feed_output(
            b"\x1b]133;A\x07P1>\x1b]133;B\x07echo one\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07\
              \x1b]133;A\x07P2>\x1b]133;B\x07echo two\r\n\x1b]133;C\x07two\r\n\x1b]133;D;1\x07",
        );
        let marks = pane.prompt_marks();
        let kinds: Vec<_> = marks.iter().map(|m| m.kind).collect();
        assert!(
            kinds.windows(4).any(|w| w
                == [
                    MarkKind::Prompt,
                    MarkKind::CommandStart,
                    MarkKind::OutputStart,
                    MarkKind::Finished
                ]),
            "{kinds:?}"
        );
        let finished: Vec<_> = marks
            .iter()
            .filter(|m| m.kind == MarkKind::Finished)
            .map(|m| m.exit_code)
            .collect();
        assert!(finished.contains(&Some(0)), "{finished:?}");
        assert!(finished.contains(&Some(1)), "{finished:?}");
        let anchors = prompt_anchors(&pane);
        assert!(anchors.len() >= 2, "{anchors:?}");
        assert!(anchors[1].line > anchors[0].line, "{anchors:?}");
        hub.kill("osc133-abcd");
    }

    #[test]
    fn osc633_abcd_and_e_still_records_command() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc633-e").expect("spawn");
        pane.feed_output(
            b"\x1b]633;A\x07P>\x1b]633;B\x07bun test\r\n\x1b]633;C\x07ok\r\n\
              \x1b]633;E;bun\\x20test\x07\x1b]633;D;0\x07",
        );
        let marks = pane.prompt_marks();
        assert!(
            marks.iter().any(|m| m.kind == MarkKind::Prompt),
            "{marks:?}"
        );
        assert!(
            marks
                .iter()
                .any(|m| m.kind == MarkKind::Finished && m.exit_code == Some(0)),
            "{marks:?}"
        );
        let (_, commands) = pane.drain_shell_events();
        assert!(
            commands.iter().any(|c| c == "bun test"),
            "633;E must still feed shell memory: {commands:?}"
        );
        hub.kill("osc633-e");
    }

    #[test]
    fn bc_text_feeds_shell_memory_without_633_e() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bc").expect("spawn");
        pane.feed_output(
            b"\x1b]133;A\x07P>\x1b]133;B\x07echo one\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07",
        );
        let (_, commands) = pane.drain_shell_events();
        assert_eq!(commands, vec!["echo one".to_string()], "{commands:?}");
        hub.kill("osc-bc");
    }

    #[test]
    fn bc_text_does_not_duplicate_633_e() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bc-e").expect("spawn");
        pane.feed_output(
            b"\x1b]633;A\x07P>\x1b]633;B\x07bun test\r\n\
              \x1b]633;E;bun\\x20test\x07\x1b]633;C\x07ok\r\n\x1b]633;D;0\x07",
        );
        let (_, commands) = pane.drain_shell_events();
        assert_eq!(commands, vec!["bun test".to_string()], "{commands:?}");
        hub.kill("osc-bc-e");
    }

    #[test]
    fn bc_text_does_not_duplicate_633_e_after_c() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bc-e-after").expect("spawn");
        pane.feed_output(
            b"\x1b]633;A\x07P>\x1b]633;B\x07bun test\r\n\x1b]633;C\x07ok\r\n\
              \x1b]633;E;bun\\x20test\x07\x1b]633;D;0\x07",
        );
        let (_, commands) = pane.drain_shell_events();
        assert_eq!(commands, vec!["bun test".to_string()], "{commands:?}");
        hub.kill("osc-bc-e-after");
    }

    #[test]
    fn bc_capture_strips_ansi_and_ignores_hidden_prompt_text() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bc-secret").expect("spawn");
        pane.feed_output(
            b"\x1b]133;A\x07P>\x1b]133;B\x07\x1b[32mssh host\x1b[0m\r\n\
              \x1b]133;C\x07Password:\x1b]133;D;0\x07",
        );
        let (_, commands) = pane.drain_shell_events();
        assert_eq!(commands, vec!["ssh host".to_string()], "{commands:?}");
        assert!(
            commands
                .iter()
                .all(|c| !c.to_ascii_lowercase().contains("password")),
            "{commands:?}"
        );
        hub.kill("osc-bc-secret");
    }

    #[test]
    fn bc_capture_spans_chunks_without_osc() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-bc-split").expect("spawn");
        pane.feed_output(b"\x1b]133;B\x07git ");
        pane.feed_output(b"status\r\n");
        pane.feed_output(b"\x1b]133;C\x07\x1b]133;D;0\x07");
        let (_, commands) = pane.drain_shell_events();
        assert_eq!(commands, vec!["git status".to_string()], "{commands:?}");
        hub.kill("osc-bc-split");
    }

    #[cfg(windows)]
    #[test]
    fn builtin_pwsh_emits_prompt_marks_and_records_command() {
        let hub = TermHub::new();
        let pane = match hub.spawn("pwsh-live-marks", None, 80, 24, Some("pwsh")) {
            Ok(pane) => pane,
            Err(_) => return,
        };
        let mut saw_prompt = false;
        for _ in 0..80 {
            if pane
                .prompt_marks()
                .iter()
                .any(|m| m.kind == MarkKind::Prompt)
            {
                saw_prompt = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !saw_prompt {
            hub.kill("pwsh-live-marks");
            panic!("pwsh wrap did not emit OSC 633;A");
        }
        pane.write(b"Write-Output hi\r").expect("write command");
        let mut commands = Vec::new();
        let mut saw_finished = false;
        for _ in 0..80 {
            commands.extend(pane.drain_shell_events().1);
            if pane
                .prompt_marks()
                .iter()
                .any(|m| m.kind == MarkKind::Finished)
            {
                saw_finished = true;
            }
            if saw_finished && commands.iter().any(|c| c.contains("Write-Output")) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        commands.extend(pane.drain_shell_events().1);
        let anchors = prompt_anchors(&pane);
        let jumped = anchors
            .first()
            .and_then(|mark| pane.reveal_line(mark.line))
            .is_some();
        hub.kill("pwsh-live-marks");
        assert!(saw_finished, "pwsh wrap did not emit OSC 633;D");
        assert!(
            commands.iter().any(|c| c.contains("Write-Output")),
            "shell memory missed the live command: {commands:?}"
        );
        assert!(
            jumped,
            "prompt jump could not reveal the live pwsh mark: {anchors:?}"
        );
    }

    #[test]
    fn split_osc_across_chunks_records_once() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-split").expect("spawn");
        pane.feed_output(b"pre\x1b]63");
        assert!(
            pane.prompt_marks()
                .iter()
                .all(|m| m.kind != MarkKind::Prompt),
            "incomplete OSC must not record a mark yet"
        );
        pane.feed_output(b"3;A\x07MARKTEXT");
        let anchors = prompt_anchors(&pane);
        assert_eq!(anchors.len(), 1, "{anchors:?}");
        let snap = pane.snapshot();
        let text: String = snap.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(text.contains("pre"), "{text}");
        assert!(text.contains("MARKTEXT"), "{text}");
        hub.kill("osc-split");
    }

    #[test]
    fn mark_line_tracks_cursor_exactly() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-line").expect("spawn");
        pane.feed_output(b"\x1b]133;A\x07first");
        let first = prompt_anchors(&pane);
        assert_eq!(first.len(), 1, "{first:?}");
        pane.feed_output(b"\r\n\x1b]133;A\x07second");
        let both = prompt_anchors(&pane);
        assert_eq!(both.len(), 2, "{both:?}");
        assert_eq!(both[1].line, both[0].line + 1);
        hub.kill("osc-line");
    }

    #[test]
    fn marks_capped_and_cleared() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-cap").expect("spawn");
        let mut blob = Vec::new();
        for _ in 0..(MAX_PROMPT_MARKS + 8) {
            blob.extend_from_slice(b"\x1b]133;A\x07x\r\n");
        }
        pane.feed_output(&blob);
        let marks = pane.prompt_marks();
        assert!(marks.len() <= MAX_PROMPT_MARKS, "len {}", marks.len());
        pane.clear_buffer();
        assert!(pane.prompt_marks().is_empty());
        hub.kill("osc-cap");
    }

    #[test]
    fn reveal_line_scrolls_history() {
        let hub = TermHub::new();
        hub.set_scrollback(200);
        let pane = hub
            .spawn(
                "osc-reveal",
                None,
                80,
                8,
                Some(if cfg!(windows) { "cmd" } else { "default" }),
            )
            .expect("spawn");
        pane.feed_output(b"\x1b]133;A\x07EARLYPROMPT\r\n");
        let mut flood = Vec::new();
        for i in 0..40 {
            flood.extend_from_slice(format!("line{i}\r\n").as_bytes());
        }
        pane.feed_output(&flood);
        let anchors = prompt_anchors(&pane);
        let early = anchors
            .iter()
            .find(|m| m.kind == MarkKind::Prompt)
            .copied()
            .expect("early prompt");
        let row = pane.reveal_line(early.line).expect("in range");
        let snap = pane.snapshot();
        assert!(snap.display_offset > 0, "offset {}", snap.display_offset);
        assert!(
            snap.lines
                .get(row)
                .is_some_and(|l| l.text.contains("EARLYPROMPT")),
            "row {row} {:?}",
            snap.lines
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
        );
        assert!(pane.reveal_line(-1).is_none());
        hub.kill("osc-reveal");
    }

    #[test]
    fn manual_mark_dedupes_on_same_cell() {
        let hub = TermHub::new();
        let pane = hub.spawn_test_shell("osc-manual").expect("spawn");
        assert!(pane.mark_at_cursor());
        let marks = pane.prompt_marks();
        assert!(
            marks.iter().any(|m| m.kind == MarkKind::Manual),
            "{marks:?}"
        );
        assert!(!pane.mark_at_cursor());
        hub.kill("osc-manual");
    }
}
