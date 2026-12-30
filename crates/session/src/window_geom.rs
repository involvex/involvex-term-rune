//! Window geometry helpers shared with Electron `settings.window` bounds.
//!
//! Electron stores `x` / `y` / `width` / `height` as DIP (logical) pixels and
//! restores only when the saved origin still sits on a connected display.

/// A display work area in the same logical desktop points as `Tx::set_window_frame`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl WorkRect {
    pub fn contains_origin(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Electron `onScreen`: the saved origin lies inside some display's bounds.
pub fn origin_on_screen(x: i32, y: i32, areas: &[WorkRect]) -> bool {
    let xf = x as f32;
    let yf = y as f32;
    areas.iter().any(|area| area.contains_origin(xf, yf))
}

fn clamp_size(w: f32, h: f32, area: WorkRect) -> (f32, f32) {
    let max_w = area.w.max(640.0);
    let max_h = area.h.max(400.0);
    (
        w.clamp(640.0, 4000.0).min(max_w),
        h.clamp(400.0, 3000.0).min(max_h),
    )
}

fn clamp_into(area: WorkRect, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    let (w, h) = clamp_size(w, h, area);
    let max_x = area.x + (area.w - w).max(0.0);
    let max_y = area.y + (area.h - h).max(0.0);
    [x.clamp(area.x, max_x), y.clamp(area.y, max_y), w, h]
}

fn area_for_origin(x: f32, y: f32, areas: &[WorkRect]) -> Option<WorkRect> {
    areas
        .iter()
        .copied()
        .find(|area| area.contains_origin(x, y))
        .or_else(|| {
            areas.iter().copied().min_by(|a, b| {
                let da = (a.x - x).hypot(a.y - y);
                let db = (b.x - x).hypot(b.y - y);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
        })
}

/// Clamp a saved frame onto a visible work area. Returns `None` when no display
/// is known so the caller can keep the work-area fallback.
pub fn clamp_window_frame(x: f32, y: f32, w: f32, h: f32, areas: &[WorkRect]) -> Option<[f32; 4]> {
    let area = area_for_origin(x, y, areas)?;
    Some(clamp_into(area, x, y, w, h))
}

/// Fallback used when `window.x` / `window.y` are unset: size-clamp onto the
/// primary work area and pin the origin to that area's top-left.
pub fn fallback_window_frame(w: f32, h: f32, primary: WorkRect) -> [f32; 4] {
    let (w, h) = clamp_size(w, h, primary);
    [primary.x, primary.y, w, h]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary() -> WorkRect {
        WorkRect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1040.0,
        }
    }

    fn secondary() -> WorkRect {
        WorkRect {
            x: 1920.0,
            y: 0.0,
            w: 1280.0,
            h: 720.0,
        }
    }

    #[test]
    fn origin_on_primary_or_secondary() {
        let areas = [primary(), secondary()];
        assert!(origin_on_screen(100, 80, &areas));
        assert!(origin_on_screen(2000, 40, &areas));
        assert!(!origin_on_screen(-40, 10, &areas));
        assert!(!origin_on_screen(100, 2000, &areas));
    }

    #[test]
    fn clamp_keeps_on_screen_frame() {
        let frame = clamp_window_frame(120.0, 80.0, 1200.0, 800.0, &[primary()]).unwrap();
        assert_eq!(frame, [120.0, 80.0, 1200.0, 800.0]);
    }

    #[test]
    fn clamp_pulls_offscreen_origin_onto_nearest_display() {
        let frame =
            clamp_window_frame(4000.0, 40.0, 900.0, 600.0, &[primary(), secondary()]).unwrap();
        assert!(frame[0] >= 1920.0);
        assert!(frame[0] + frame[2] <= 1920.0 + 1280.0 + 0.1);
        assert_eq!(frame[2], 900.0);
        assert_eq!(frame[3], 600.0);
    }

    #[test]
    fn clamp_shrinks_oversized_window_to_work_area() {
        let frame = clamp_window_frame(10.0, 10.0, 3000.0, 2000.0, &[primary()]).unwrap();
        assert_eq!(frame[2], 1920.0);
        assert_eq!(frame[3], 1040.0);
        assert_eq!(frame[0], 0.0);
        assert_eq!(frame[1], 0.0);
    }

    #[test]
    fn fallback_pins_to_primary_origin() {
        assert_eq!(
            fallback_window_frame(1200.0, 800.0, primary()),
            [0.0, 0.0, 1200.0, 800.0]
        );
    }
}
