//! Persist and restore the desktop window frame through `settings.window`.

use rune::{Tx, WindowPlacement};
use session::{WorkRect, clamp_window_frame, fallback_window_frame, origin_on_screen};

use crate::State;

const GEOMETRY_DEBOUNCE_SECS: f64 = 0.5;

fn scale_of(scale: f64) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale as f32
    } else {
        1.0
    }
}

pub fn logical_work_areas() -> Vec<WorkRect> {
    rune::displays()
        .into_iter()
        .map(|display| {
            let scale = scale_of(display.scale);
            let ((wx, wy), (ww, wh)) = display.work_area();
            WorkRect {
                x: wx as f32 / scale,
                y: wy as f32 / scale,
                w: (ww as f32 / scale).max(1.0),
                h: (wh as f32 / scale).max(1.0),
            }
        })
        .collect()
}

fn primary_work_area(areas: &[WorkRect]) -> Option<WorkRect> {
    let displays = rune::displays();
    let primary = displays.iter().position(|d| d.primary).unwrap_or(0);
    areas
        .get(primary)
        .copied()
        .or_else(|| areas.first().copied())
}

fn placement_logical(placement: &WindowPlacement) -> (i32, i32, f32, f32, bool) {
    let scale = if placement.scale.is_finite() && placement.scale > 0.0 {
        placement.scale
    } else {
        1.0
    };
    let (pos, size) = if placement.maximized || placement.minimized {
        placement
            .restore
            .unwrap_or((placement.position, placement.content_size))
    } else {
        (placement.position, placement.content_size)
    };
    let x = (f64::from(pos.0) / scale).round() as i32;
    let y = (f64::from(pos.1) / scale).round() as i32;
    let w = (f64::from(size.0) / scale) as f32;
    let h = (f64::from(size.1) / scale) as f32;
    (x, y, w, h, placement.maximized)
}

pub fn on_placement(s: &mut State, placement: WindowPlacement, _tx: &mut Tx) -> bool {
    if s.quake_open || placement.minimized {
        return false;
    }
    if placement.content_size.0 == 0 || placement.content_size.1 == 0 {
        return false;
    }
    let (x, y, w, h, maximized) = placement_logical(&placement);
    if !maximized {
        s.settings.window.x = Some(x);
        s.settings.window.y = Some(y);
        if w >= 640.0 {
            s.settings.window.width = w.clamp(640.0, 4000.0);
        }
        if h >= 400.0 {
            s.settings.window.height = h.clamp(400.0, 3000.0);
        }
    }
    s.settings.window.maximized = maximized;
    s.geometry_dirty = true;
    s.geometry_dirty_at = None;
    false
}

pub fn flush_geometry(s: &mut State, t: f64) -> bool {
    if !s.geometry_dirty {
        return false;
    }
    match s.geometry_dirty_at {
        None => {
            s.geometry_dirty_at = Some(t);
            false
        }
        Some(started) if t - started >= GEOMETRY_DEBOUNCE_SECS => {
            s.geometry_dirty = false;
            s.geometry_dirty_at = None;
            persist_geometry_settings(s);
            true
        }
        Some(_) => false,
    }
}

pub fn persist_geometry_now(s: &mut State) {
    if s.geometry_dirty {
        s.geometry_dirty = false;
        s.geometry_dirty_at = None;
        persist_geometry_settings(s);
    }
}

fn persist_geometry_settings(s: &State) {
    // Window bounds are local chrome, not a portable gist field.
    s.persist_settings_quiet();
}

fn apply_maximized(s: &State, tx: &mut Tx) {
    if s.settings.window.maximized && !tx.window_maximized() {
        tx.toggle_maximized();
    }
}

pub fn restore_or_fallback(s: &mut State, tx: &mut Tx) {
    if s.window_fitted {
        return;
    }
    let areas = logical_work_areas();
    let Some(primary) = primary_work_area(&areas) else {
        return;
    };
    let w = s.settings.window.width;
    let h = s.settings.window.height;
    let frame = match (s.settings.window.x, s.settings.window.y) {
        (Some(x), Some(y)) => clamp_window_frame(x as f32, y as f32, w, h, &areas)
            .unwrap_or_else(|| fallback_window_frame(w, h, primary)),
        _ => fallback_window_frame(w, h, primary),
    };
    tx.set_window_frame(frame);
    apply_maximized(s, tx);
    s.window_fitted = true;
}

pub fn reclamp_if_needed(s: &mut State, tx: &mut Tx) {
    if s.quake_open || !s.window_fitted {
        return;
    }
    let areas = logical_work_areas();
    if areas.is_empty() {
        return;
    }
    let (Some(x), Some(y)) = (s.settings.window.x, s.settings.window.y) else {
        return;
    };
    if origin_on_screen(x, y, &areas) {
        return;
    }
    let Some(primary) = primary_work_area(&areas) else {
        return;
    };
    let frame = clamp_window_frame(
        x as f32,
        y as f32,
        s.settings.window.width,
        s.settings.window.height,
        &areas,
    )
    .unwrap_or_else(|| {
        fallback_window_frame(s.settings.window.width, s.settings.window.height, primary)
    });
    tx.set_window_frame(frame);
    s.settings.window.x = Some(frame[0].round() as i32);
    s.settings.window.y = Some(frame[1].round() as i32);
    s.settings.window.width = frame[2];
    s.settings.window.height = frame[3];
    s.geometry_dirty = true;
    s.geometry_dirty_at = None;
}

pub fn on_displays(_event: &rune::DisplayEvent, _displays: &[rune::Display]) {
    if let Some(handle) = crate::shell::app_handle() {
        handle.update(|s: &mut State, tx: &mut Tx| {
            reclamp_if_needed(s, tx);
        });
    }
}
