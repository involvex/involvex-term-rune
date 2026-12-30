//! Tray icon, quake dropdown, and hide/show lifetime for the desktop window.
//!
//! Hiding keeps `TermHub` and the PTYs alive. Only tray Quit or a real close quits
//! the process and drops the hub.

use std::sync::OnceLock;

use parking_lot::Mutex;
use rune::{
    AppHandle, CloseResponse, Shortcut, ShortcutId, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec,
    Tx,
};

use crate::hotkeys::electron_to_accel;
use crate::{State, TITLE};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../desktop/resources/icon.png");
const TRAY_ID: &str = "Involvex.Term";
const TRAY_SHOW: &str = "show";
const TRAY_HIDE: &str = "hide";
const TRAY_QUIT: &str = "quit";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellRequest {
    ToggleApp,
    ToggleQuake,
    Hide,
}

struct Runtime {
    handle: Option<AppHandle<State>>,
    tray: Option<Tray>,
    quake_id: Option<ShortcutId>,
    tray_enabled: Option<bool>,
    quake_key: Option<(bool, String)>,
    pending: Option<ShellRequest>,
}

fn runtime() -> &'static Mutex<Runtime> {
    static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        Mutex::new(Runtime {
            handle: None,
            tray: None,
            quake_id: None,
            tray_enabled: None,
            quake_key: None,
            pending: None,
        })
    })
}

pub fn bind_handle(handle: AppHandle<State>) {
    runtime().lock().handle = Some(handle);
}

pub fn request(action: ShellRequest) {
    let mut rt = runtime().lock();
    if rt.handle.is_some() {
        rt.pending = Some(action);
    }
}

fn take_request() -> Option<ShellRequest> {
    runtime().lock().pending.take()
}

fn handle() -> Option<AppHandle<State>> {
    runtime().lock().handle.clone()
}

pub fn app_handle() -> Option<AppHandle<State>> {
    handle()
}

pub fn close_hides_to_tray(tray_enabled: bool, close_to_tray: bool) -> bool {
    tray_enabled && close_to_tray
}

pub fn minimize_hides_to_tray(tray_enabled: bool, minimize_to_tray: bool) -> bool {
    tray_enabled && minimize_to_tray
}

pub fn quake_frame(
    work_x: f32,
    work_y: f32,
    work_w: f32,
    work_h: f32,
    height_percent: f32,
) -> [f32; 4] {
    let pct = height_percent.clamp(20.0, 90.0) / 100.0;
    let h = (work_h * pct).max(200.0).min(work_h.max(200.0));
    [work_x, work_y, work_w.max(640.0), h]
}

fn primary_work_area() -> Option<(f32, f32, f32, f32)> {
    let displays = rune::displays();
    let display = displays
        .iter()
        .find(|d| d.primary)
        .or_else(|| displays.first())?;
    let scale = if display.scale.is_finite() && display.scale > 0.0 {
        display.scale as f32
    } else {
        1.0
    };
    let ((wx, wy), (ww, wh)) = display.work_area();
    Some((
        wx as f32 / scale,
        wy as f32 / scale,
        (ww as f32 / scale).max(640.0),
        (wh as f32 / scale).max(400.0),
    ))
}

fn tray_menu() -> Vec<TrayItem> {
    vec![
        TrayItem::Action {
            id: TRAY_SHOW.into(),
            label: "Show".into(),
            enabled: true,
        },
        TrayItem::Action {
            id: TRAY_HIDE.into(),
            label: "Hide".into(),
            enabled: true,
        },
        TrayItem::Separator,
        TrayItem::Action {
            id: TRAY_QUIT.into(),
            label: "Quit".into(),
            enabled: true,
        },
    ]
}

fn tray_icon() -> Result<TrayIcon, rune::TrayError> {
    TrayIcon::from_png_resized(TRAY_ICON_PNG, 32)
}

fn ensure_tray(s: &mut State) {
    let enabled = s.settings.tray.enabled;
    let mut rt = runtime().lock();
    if rt.handle.is_none() {
        return;
    }
    if rt.tray_enabled == Some(enabled) {
        return;
    }
    rt.tray_enabled = Some(enabled);
    if !enabled {
        rt.tray = None;
        return;
    }
    let Some(handle) = rt.handle.clone() else {
        return;
    };
    drop(rt);
    let icon = match tray_icon() {
        Ok(icon) => icon,
        Err(err) => {
            s.settings_note = format!("Tray icon failed: {err}");
            return;
        }
    };
    let spec = TraySpec::new(TRAY_ID, TITLE, icon)
        .tooltip(TITLE)
        .menu(tray_menu());
    let tray_handle = handle.clone();
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token } => {
            if let Some(token) = token {
                tray_handle.activate(token);
            } else {
                tray_handle.open();
            }
            tray_handle.update(|st, _tx| {
                st.quake_open = false;
                st.shell_show_pending = true;
            });
        }
        TrayEvent::Menu(id) => match id.as_str() {
            TRAY_SHOW => {
                tray_handle.open();
                tray_handle.update(|st, _tx| {
                    st.quake_open = false;
                    st.shell_show_pending = true;
                });
            }
            TRAY_HIDE => {
                tray_handle.hide();
                tray_handle.update(|st, _tx| {
                    st.quake_open = false;
                });
            }
            TRAY_QUIT => tray_handle.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => {
            runtime().lock().tray = Some(tray);
        }
        Err(err) => {
            s.settings_note = format!("Tray unavailable: {err}");
        }
    }
}

fn parse_quake_shortcut(spec: &str) -> Result<Shortcut, String> {
    let accel = electron_to_accel(spec);
    accel
        .parse::<Shortcut>()
        .map_err(|err| format!("Quake hotkey `{spec}` is not valid: {err}"))
}

fn quake_handler(_s: &mut State, _tx: &mut Tx) {
    request(ShellRequest::ToggleQuake);
}

fn ensure_quake_hotkey(s: &mut State) {
    let enabled = s.settings.quake.enabled;
    let hotkey = s.settings.quake.hotkey.clone();
    let key = (enabled, hotkey.clone());
    let mut rt = runtime().lock();
    if rt.handle.is_none() {
        return;
    }
    if rt.quake_key.as_ref() == Some(&key) {
        return;
    }
    let Some(handle) = rt.handle.clone() else {
        return;
    };
    if let Some(id) = rt.quake_id.take() {
        let _ = handle.unregister_shortcut(id);
    }
    rt.quake_key = Some(key);
    drop(rt);
    if !enabled {
        return;
    }
    match parse_quake_shortcut(&hotkey) {
        Ok(shortcut) => match handle.register_shortcut_named(
            shortcut,
            "quake",
            "Summon Involvex Term",
            quake_handler,
        ) {
            Ok(id) => {
                runtime().lock().quake_id = Some(id);
                if s.settings_note.starts_with("Quake hotkey") {
                    s.settings_note.clear();
                }
            }
            Err(err) => {
                s.settings_note = format!("Quake hotkey `{hotkey}` failed: {err}");
            }
        },
        Err(err) => s.settings_note = err,
    }
}

fn hide_window(s: &mut State) {
    if let Some(handle) = handle() {
        handle.hide();
    }
    s.quake_open = false;
    s.persist_session();
}

fn show_window(s: &mut State, tx: &mut Tx, quake: bool) {
    if quake {
        if let Some((x, y, w, h)) = primary_work_area() {
            tx.set_window_frame(quake_frame(x, y, w, h, s.settings.quake.height_percent));
        }
        s.quake_open = true;
        s.quake_ignore_blur = true;
    } else if s.quake_open {
        s.window_fitted = false;
        s.quake_open = false;
    }
    if let Some(handle) = handle() {
        handle.open();
    } else {
        let key = tx.window_key().unwrap_or("main").to_string();
        tx.focus_window(key);
    }
    s.pane_focus_pending = true;
}

fn toggle_visible(s: &mut State, tx: &mut Tx, quake: bool) {
    let visible = handle()
        .map(|h| h.is_visible() && h.is_minimized() != Some(true))
        .unwrap_or_else(|| tx.window_visible());
    if visible {
        hide_window(s);
    } else {
        show_window(s, tx, quake);
    }
}

pub fn on_ready(_window: &rune::WindowHandle) {
    if let Some(handle) = handle() {
        handle.update(|st, _tx| {
            ensure_tray(st);
            ensure_quake_hotkey(st);
        });
    }
}

pub fn on_close_request(s: &mut State, tx: &mut Tx) -> CloseResponse {
    if close_hides_to_tray(s.settings.tray.enabled, s.settings.tray.close_to_tray) {
        hide_window(s);
        CloseResponse::Defer
    } else {
        tx.quit();
        CloseResponse::Close
    }
}

pub fn on_focus(s: &mut State, focused: bool, _tx: &mut Tx) {
    s.window_focused = focused;
    if focused {
        s.quake_ignore_blur = false;
        return;
    }
    if s.quake_ignore_blur {
        return;
    }
    if s.quake_open && s.settings.quake.enabled && s.settings.quake.hide_on_focus_loss {
        request(ShellRequest::Hide);
    }
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    ensure_tray(s);
    ensure_quake_hotkey(s);

    if s.shell_show_pending {
        s.shell_show_pending = false;
        show_window(s, tx, false);
        changed = true;
    }

    if let Some(handle) = handle()
        && handle.is_minimized() == Some(true)
        && minimize_hides_to_tray(s.settings.tray.enabled, s.settings.tray.minimize_to_tray)
    {
        hide_window(s);
        changed = true;
    }

    if s.instance_focus {
        show_window(s, tx, false);
        s.instance_focus = false;
        changed = true;
    }

    if let Some(action) = take_request() {
        match action {
            ShellRequest::ToggleApp => toggle_visible(s, tx, false),
            ShellRequest::ToggleQuake => toggle_visible(s, tx, true),
            ShellRequest::Hide => hide_window(s),
        }
        changed = true;
    }

    if !s.settings.tray.enabled && handle().map(|h| !h.is_visible()).unwrap_or(false) {
        show_window(s, tx, false);
        changed = true;
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_to_tray_requires_tray_enabled() {
        assert!(close_hides_to_tray(true, true));
        assert!(!close_hides_to_tray(true, false));
        assert!(!close_hides_to_tray(false, true));
    }

    #[test]
    fn minimize_to_tray_requires_tray_enabled() {
        assert!(minimize_hides_to_tray(true, true));
        assert!(!minimize_hides_to_tray(false, true));
    }

    #[test]
    fn quake_frame_uses_height_percent_at_top_of_work_area() {
        let frame = quake_frame(10.0, 20.0, 1000.0, 800.0, 50.0);
        assert_eq!(frame, [10.0, 20.0, 1000.0, 400.0]);
        let tall = quake_frame(0.0, 0.0, 800.0, 600.0, 90.0);
        assert_eq!(tall[3], 540.0);
    }

    #[test]
    fn quake_hotkey_parses_default_alt_backquote() {
        parse_quake_shortcut("Alt+`").expect("default quake hotkey");
    }
}
