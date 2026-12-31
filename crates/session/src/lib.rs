//! Session model: panes, settings, git, OpenCode, CLI argv.

#![forbid(unsafe_code)]

pub mod agent;
pub mod cli;
pub mod clipboard_ring;
pub mod completion;
pub mod crash;
pub mod env_hooks;
pub mod explorer_menu;
pub mod git;
pub mod instance;
pub mod known_hosts;
pub mod open_target;
pub mod palette;
pub mod panes;
pub mod process;
pub mod protocol;
pub mod settings;
pub mod settings_sync;
pub mod shell_memory;
pub mod snippets;
pub mod ssh_sessions;
pub mod sys;
pub mod term_links;
pub mod updates;
pub mod window_geom;

pub use agent::{
    FOOTER_LIMIT, OpencodeSession, OpencodeStatus, get_opencode_status, interrupt_bytes,
    launch_command, opencode_available,
};
pub use cli::{
    CliCommand, SplitDirection, SshUrl, absolutize_cli_args, decode_ipc_argv, encode_ipc_argv,
    parse_cli_args, parse_ssh_url, percent_decode,
};
pub use clipboard_ring::{
    CLIPBOARD_ENTRY_MAX_BYTES, CLIPBOARD_RING_CAP, ClipboardRingState,
    clear_persisted_clipboard_ring, clipboard_ring_path, list_clipboard_ring, load_clipboard_ring,
    record_clipboard, save_clipboard_ring,
};
pub use completion::{completion_speech_text, is_completion_sound_path};
pub use crash::{
    crash_log_name, format_crash_report, install_panic_hook, log_current_panic, logs_dir,
    write_crash_report,
};
pub use env_hooks::build_env_hooks;
pub use explorer_menu::{
    CONTEXT_MENU_KEY, CONTEXT_MENU_LABEL, CONTEXT_MENU_ROOTS, context_menu_command,
    context_menu_icon, explorer_menu_supported, install_reg_steps, is_explorer_registered,
    parse_reg_default, set_explorer_registered, uninstall_reg_steps,
};
pub use git::{
    GitStatus, find_repo_root, get_git_status, get_remote_url, git_action, list_local_branches,
};
pub use instance::{
    InstanceGuard, InstanceStart, drain_instance_argv, instance_listening, set_instance_waker,
    start_desktop_instance, start_instance_in,
};
pub use known_hosts::{
    KnownHost, KnownHostsState, known_hosts_path, load_known_hosts, save_known_hosts,
};
pub use open_target::open_target;
pub use palette::{
    filter_commands, load_palette_mru, palette_mru_path, remember_palette_command, score_fuzzy,
};
pub use panes::{
    MAX_CUSTOM_TITLE_CHARS, MAX_PANES_PER_TAB, MAX_TABS, MAX_TOTAL_PANES, PaneNode, Place,
    SESSION_SCHEMA_VERSION, SessionState, SplitDir, TAB_COLOR_PRESETS, TabState, can_add_pane,
    collect_leaves, count_leaves, first_leaf_id, layout_panes, load_session, migrate_session,
    new_pane_id, new_split_id, normalize_pane_tree, parse_tab_color_hex, remove_leaf,
    sanitize_custom_title, sanitize_tab_color, save_session, split_leaf, tab_color_name,
    tab_is_pinned, total_panes, update_split_ratio,
};
pub use protocol::{REGISTERED_SCHEMES, is_registered, set_registered};
pub use settings::{
    AgentEnvHooks, AgentSettings, AgentTool, AppSettings, CommandSnippet, FooterSettings, Hotkeys,
    PluginsSettings, ProjectProfileRule, QuakeSettings, QuickCommand, SETTINGS_SCHEMA_VERSION,
    SettingsLoad, ShellProfile, SshSettings, StartupSettings, SyncSettings, TabsSettings,
    TerminalSettings, ThemeSettings, TraySettings, WindowSettings, config_dir, default_agent_tools,
    default_hotkeys, default_profiles, load_settings, migrate_settings, new_snippet_id,
    profile_for_cwd, save_settings, session_path, settings_path,
};
pub use settings_sync::{
    DeviceCodePending, GIST_FILENAME, GithubApiError, PortableSettings, PortableShellMemory,
    PullOutcome, PushOutcome, SyncState, SyncStatus, SyncTokenState, SyncValidation,
    bump_local_updated_at, extract_portable, finish_device_login, format_sync_time,
    get_sync_status, github_error_message, has_explicit_client_id, import_shell_memory_portable,
    load_sync_state, merge_portable, poll_access_token, pull_on_startup, pull_portable,
    push_portable, request_device_code, resolve_client_id, save_sync_state, set_sync_client_id,
    start_device_login, sync_path, unlink_sync, validate_sync_token, validate_token,
};
pub use shell_memory::{
    PALETTE_RECENT_CMDS, PALETTE_RECENT_DIRS, RECENT_COMMANDS_CAP, RECENT_DIRS_CAP,
    ShellMemoryState, list_recent_commands, list_recent_dirs, load_shell_memory,
    record_recent_command, record_recent_dir, save_shell_memory, shell_memory_path,
};
pub use snippets::{
    snippet_template_already_present, snippet_template_palette_id, snippet_templates,
    snippet_templates_for_palette, template_to_snippet,
};
pub use ssh_sessions::{
    SSH_SESSIONS_SCHEMA_VERSION, SshSession, SshSessionsState, load_ssh_sessions,
    new_ssh_session_id, parse_quick_connect, save_ssh_sessions, ssh_sessions_path,
};
pub use sys::{SysSample, sample_sys};
pub use term_links::{
    ContextHit, HitKind, classify_text, copy_label, hit_at_col, open_label, path_for_open,
    resolve_context_hit, trim_trail,
};
pub use updates::{
    LatestRelease, RELEASES_PAGE, ReleaseAsset, VerifiedDownload, WindowsUpdate, current_version,
    download_and_verify_windows_update, fetch_latest_release, normalize_sha256_digest,
    normalize_version, parse_latest_release, parse_sha256_checksum_file, select_windows_update,
    sha256_file_hex, update_download_dir, verify_sha256_file, version_is_newer,
    windows_setup_asset_name,
};
pub use window_geom::{WorkRect, clamp_window_frame, fallback_window_frame, origin_on_screen};
