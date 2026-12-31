//! PTY + VTE engine for involvex-term-rune.

#![forbid(unsafe_code)]

pub mod crash;
pub mod cwd;
pub mod find;
pub mod hub;
pub mod marks;
pub mod profiles;
pub mod rows;
pub mod select;

pub use find::{FindError, FindHit, FindOpts, find_in_lines};
pub use hub::{MAX_LIVE_PTYS, MAX_OSC52_BYTES, PaneHandle, PaneId, TermHub};
pub use marks::{MAX_PROMPT_MARKS, MarkKind, PromptMark};
pub use profiles::{
    ProfileKind, ResolvedProfile, ShellProfile, builtin_profiles, default_profile_id, pick_profile,
    resolve_profile, resolve_spawn_cwd,
};
pub use rows::{
    CellAttrs, ColorRun, DEFAULT_BG, DEFAULT_FG, Rgb8, TermGeom, ThemeColors, ViewSelection,
    VisibleRow, VisibleSnapshot, extract_visible_with_theme, parse_hex_rgb,
};
pub use select::{CellPos, TermSelection, line_bounds, selected_text, word_at};
