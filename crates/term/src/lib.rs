//! PTY + VTE engine for involvex-term-rune.

#![forbid(unsafe_code)]

pub mod cwd;
pub mod hub;
pub mod profiles;
pub mod rows;

pub use hub::{MAX_LIVE_PTYS, PaneHandle, PaneId, TermHub};
pub use profiles::{
    ProfileKind, ResolvedProfile, ShellProfile, builtin_profiles, default_profile_id, pick_profile,
    resolve_profile, resolve_spawn_cwd,
};
pub use rows::{ColorRun, Rgb8, TermGeom, VisibleRow, VisibleSnapshot};
