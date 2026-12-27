//! Session model: panes, settings, git, OpenCode, CLI argv.

#![forbid(unsafe_code)]

pub mod agent;
pub mod cli;
pub mod crash;
pub mod env_hooks;
pub mod git;
pub mod instance;
pub mod palette;
pub mod panes;
pub mod process;
pub mod settings;
pub mod shell_memory;
pub mod snippets;
pub mod sys;

pub use agent::{
    FOOTER_LIMIT, OpencodeSession, OpencodeStatus, get_opencode_status, interrupt_bytes,
    launch_command, opencode_available,
};
pub use cli::{
    CliCommand, SplitDirection, absolutize_cli_args, decode_ipc_argv, encode_ipc_argv,
    parse_cli_args,
};
pub use crash::{
    crash_log_name, format_crash_report, install_panic_hook, log_current_panic, logs_dir,
    write_crash_report,
};
pub use env_hooks::build_env_hooks;
pub use git::{
    GitStatus, find_repo_root, get_git_status, get_remote_url, git_action, list_local_branches,
};
pub use instance::{
    InstanceGuard, InstanceStart, drain_instance_argv, instance_listening, set_instance_waker,
    start_desktop_instance, start_instance_in,
};
pub use palette::{
    filter_commands, load_palette_mru, palette_mru_path, remember_palette_command, score_fuzzy,
};
pub use panes::{
    MAX_PANES_PER_TAB, MAX_TABS, MAX_TOTAL_PANES, PaneNode, Place, SESSION_SCHEMA_VERSION,
    SessionState, SplitDir, TabState, can_add_pane, collect_leaves, count_leaves, first_leaf_id,
    layout_panes, load_session, migrate_session, new_pane_id, new_split_id, normalize_pane_tree,
    remove_leaf, save_session, split_leaf, total_panes, update_split_ratio,
};
pub use settings::{
    AgentEnvHooks, AgentSettings, AgentTool, AppSettings, CommandSnippet, FooterSettings, Hotkeys,
    PluginsSettings, ProjectProfileRule, QuakeSettings, QuickCommand, SETTINGS_SCHEMA_VERSION,
    SettingsLoad, ShellProfile, StartupSettings, SyncSettings, TabsSettings, TerminalSettings,
    ThemeSettings, TraySettings, WindowSettings, config_dir, default_agent_tools, default_hotkeys,
    default_profiles, load_settings, migrate_settings, new_snippet_id, profile_for_cwd,
    save_settings, session_path, settings_path,
};
pub use shell_memory::{
    CLIPBOARD_RING_CAP, PALETTE_RECENT_CMDS, PALETTE_RECENT_DIRS, RECENT_COMMANDS_CAP,
    RECENT_DIRS_CAP, ShellMemoryState, apply_clipboard_persist, cycle_clipboard,
    list_clipboard_ring, list_recent_commands, list_recent_dirs, load_shell_memory,
    record_clipboard, record_recent_command, record_recent_dir, reset_clipboard_cycle,
    save_shell_memory, shell_memory_path,
};
pub use snippets::{
    snippet_template_already_present, snippet_template_palette_id, snippet_templates,
    snippet_templates_for_palette, template_to_snippet,
};
pub use sys::{SysSample, sample_sys};
