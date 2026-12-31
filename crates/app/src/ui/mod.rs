pub mod find;
pub mod footer;
pub mod grid;
pub mod palette;
pub mod settings;
pub mod sftp;
pub mod ssh_connect;
pub mod tabs;

use rune::{Color, El, TextStyle, text};
use rune_kit::Kit;

/// Caption / hint / footer.
pub const CAPTION: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);
/// Default chrome body copy.
pub const BODY: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
/// Settings nav and similar medium labels.
pub const BODY_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);
/// Selected tab titles and other emphasized chrome.
pub const EMPHASIZED: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
/// Settings section headings.
pub const SECTION: TextStyle = TextStyle::new(13.0, 600.0).lh(18.0);
/// Palette row titles.
pub const PALETTE_TITLE: TextStyle = TextStyle::new(13.0, 560.0).lh(18.0);
/// Pane context-menu items. 18px line height matches the existing row pitch.
pub const MENU_ITEM: TextStyle = TextStyle::new(12.0, 440.0).lh(18.0);

pub const TITLEBAR_H: f32 = 28.0;
pub const TABBAR_H: f32 = 50.0;
pub const TAB_CHIP_H: f32 = 32.0;
pub const TAB_CHIP_MAX_W: f32 = 188.0;
pub const TAB_TITLE_MAX_W: f32 = 132.0;
/// Gap between tab chips; also the extra pitch used when mapping drag travel to a slot.
pub const TAB_STRIP_GAP: f32 = 4.0;
/// Right-edge hit zone of an unpinned chip. Presses here close the tab instead of dragging it.
pub const TAB_CLOSE_HIT: f32 = 22.0;
pub const FIND_BAR_H: f32 = 40.0;
pub const FOOTER_H: f32 = 28.0;
pub const HAIRLINE_H: f32 = 1.0;
pub const NAV_W: f32 = 156.0;
pub const SETTINGS_GAP: f32 = 12.0;
pub const RADIUS_ROW: f32 = 6.0;
pub const RADIUS_DENSE: f32 = 4.0;
pub const ROW_PX: f32 = 8.0;
pub const ROW_PY: f32 = 6.0;
pub const DENSE_PX: f32 = 6.0;
pub const DENSE_PY: f32 = 3.0;

/// Dialog widths. The pinned kit already caps the panel at `max_w(width)` and
/// clamps height to the window minus the 16px layer margin, so these stay fixed.
pub const DIALOG_SM: f32 = 420.0;
pub const DIALOG_KEYBOARD: f32 = 440.0;
pub const DIALOG_OVERWRITE: f32 = 460.0;
pub const DIALOG_MD: f32 = 480.0;
pub const DIALOG_PALETTE: f32 = 540.0;
pub const DIALOG_LG: f32 = 760.0;
pub const DIALOG_XL: f32 = 860.0;
pub const DIALOG_SFTP: f32 = 920.0;
pub const DIALOG_H_SETTINGS: f32 = 640.0;
pub const DIALOG_H_PALETTE: f32 = 480.0;
pub const DIALOG_H_SSH: f32 = 520.0;
pub const DIALOG_H_SFTP: f32 = 600.0;

/// Terminal selection, find, cursor, and scrollbar values that cannot use kit
/// semantic colors: the pane paints `settings.theme` fg/bg, not chrome tokens.
pub const SEL_BG: u32 = 0x264f78;
pub const FIND_BG: u32 = 0x5a4a12;
pub const FIND_CURRENT_BG: u32 = 0xc9a227;
pub const CURSOR_FILL_ALPHA: f32 = 0.55;
pub const CURSOR_HOLLOW_BORDER: f32 = 1.5;
pub const SCROLL_TRACK_W: f32 = 8.0;
pub const SCROLL_THUMB_W: f32 = 4.0;
pub const SCROLL_THUMB_INSET: f32 = 2.0;
pub const SCROLL_THUMB_MIN_H: f32 = 12.0;
pub const SCROLL_THUMB_ALPHA: f32 = 0.35;
pub const DIVIDER_THICKNESS: f32 = 5.0;
pub const PANE_BORDER_FOCUSED: f32 = 2.0;
pub const PANE_BORDER_IDLE: f32 = 1.0;
pub const MENU_W: f32 = 176.0;
pub const MENU_BASE_H: f32 = 232.0;
pub const MENU_ITEM_H: f32 = 30.0;

pub fn unselected_fill(k: &Kit) -> Color {
    k.c.bg_base.alpha(0.0)
}

/// Selected chrome row. Light kit `layer_01` sits too close to the dialog fill,
/// so selected rows use `layer_02` in both cases; `strong` is kept for callers.
pub fn selected_fill(k: &Kit, selected: bool, _strong: bool) -> Color {
    if selected {
        k.c.layer_02
    } else {
        unselected_fill(k)
    }
}

pub fn row_title_color(k: &Kit, selected: bool, strong: bool) -> Color {
    if selected && strong {
        k.c.text_strong
    } else if selected {
        k.c.text_base
    } else {
        k.c.text_muted
    }
}

pub fn empty_caption(k: &Kit, label: impl Into<String>) -> El {
    text(label.into()).font(CAPTION).color(k.c.text_muted)
}

pub fn titlebar_h() -> f32 {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        TITLEBAR_H
    } else {
        0.0
    }
}
