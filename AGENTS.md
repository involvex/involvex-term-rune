# AGENTS.md

## Commands

- `rune dev` — desktop hot reload / watch-and-restart
- `rune check` — verify pins and `cargo check`
- `rune check --pins-only` — fail if rune URL/rev pins drift
- `rune pins sync --rev <sha>` — bump rune crates together and refresh `.rune-pin.json`
- `pwsh -File scripts/check-rune-pins.ps1` — same pin check without the rune CLI
- `cargo test -p ssh -p term -p session -p app --locked` — unit + headless shell tests (ssh engine test spins a localhost russh server fixture)
- `cargo build --workspace --locked` — reproducible workspace build
- `cargo clippy --workspace --locked -- -D warnings` — CI lint gate
- `cargo run -p desktop` — run without hot patch
- `pwsh -File scripts/release.ps1` — bump version, changelog, tag, and push a GitHub release
- `pwsh -File scripts/release.ps1 -DryRun` — print the next release without writing files
- `pwsh -File scripts/build-explorer-command.ps1` — Win11 Explorer IExplorerCommand DLL + sparse MSIX
- `pwsh -File scripts/build-installer.ps1` — per-user Inno setup exe, standalone sparse MSIX, sha256

## Layout

- `crates/app` — OpenCode kit chrome (`view.rs` + `ui/` are hot-patchable)
- `crates/desktop` — thin desktop binary (`app::run_desktop`; Windows GUI subsystem; `resources/icon.ico` + `icon.png`)
- `crates/term` — portable-pty + alacritty_terminal VTE, OSC cwd sniff
- `crates/session` — pane tree, full settings.json schema, git spawn, OpenCode poll/CLI argv, env hooks, CPU/mem sample, SSH stores (`ssh-sessions.json`, `ssh-known-hosts.json`), `ssh://`/`sftp://` URL parsing + scheme registration (`protocol.rs`), Explorer context-menu verbs (`explorer_menu.rs`), Gist sync (`settings_sync.rs`, `sync.json`)
- `crates/ssh` — russh engine: one tokio current-thread runtime per connection on its own thread; shell channel feeds the same VTE panes; SFTP subsystem + transfers on the same connection; auth secrets only via UI prompt channels, never logged or stored
- `native/explorer-command` — Win11 IExplorerCommand DLL + sparse MSIX (`dev.involvex.term.explorer`, CLSID shared with Electron)
- `installer/windows` — per-user Inno Setup (`involvex-term.iss`); writes the same HKCU Explorer verbs as `explorer_menu.rs`
- `.agents/skills` — rune-ui / rune-cli / rune-kit

## Conventions

- Keep `rune`, `rune-kit`, `rune-theme-opencode`, and every remaining `[patch.crates-io]` entry on one URL + rev (`https://github.com/anomalyco/rune` @ `080b6271e3f0d3e15b2d7c0a718265217a6a8084`). Bump every `rev` together (`rune pins sync --rev <sha>`); see `docs/ROADMAP.md`. This pin vendors no crates-io patches.
- Prefer `rune_theme_opencode::kit` semantic colors for chrome; terminal grid default cells follow `settings.theme.fg` / `bg` (fresh-install defaults fg `#06D700` / bg `#000000`; existing `settings.json` stays).
- Pad with `Cx::safe_area()` and `Cx::keyboard_inset()`.
- Never `pty.write` shell init into a live session — inject OSC hooks via spawn args.
- Settings live at `~/.involvex-term/settings.json` (unknown keys preserved on write). Full original Electron schema plus Rune extras (`schemaVersion`, ligatures, copyOnSelect, cursorBlink, cursorColor). `schemaVersion` / session `version` 1; missing versions migrate on load. Settings is live-apply (no Save) across nine tabs (the eight Electron tabs plus SSH). `terminal.pasteWarn` (default false) asks before a multi-line paste even when the pane is in bracketed-paste mode. `terminal.osc52` (default false) lets programs store clipboard text via OSC 52; reads always prompt.

## Gotchas

- On Windows, stock `dx` often falls back to watch-and-restart; `RUNE_DX` can point at a patched binary.
- `rune check --pins-only` reads required `[patch.crates-io]` from the CLI tree or `--rune-manifest`. Keep the repo pin on a rev whose root `Cargo.toml` patch list matches `.rune-pin.json`. Trust `scripts/check-rune-pins.ps1` plus that rev's root `Cargo.toml`.
- Prefer shared `CARGO_TARGET_DIR`; avoid `[build] target-dir` in `.cargo/config.toml`.
- Pane budgets: 10 tabs / 20 panes / 6 per tab / hard cap 24 live PTYs.
- Adding fields on `State` restarts under `rune dev`; keep grid data behind `Arc` handles.
- Pane snapshots are published as `Arc<VisibleSnapshot>`. `PaneHandle::snapshot()` clones that Arc and only extracts when the PTY/SSH path marked the grid dirty. `advance()` parses and bumps revision without extracting so flood output does not rebuild the visible grid under the pane mutex on every chunk.
- Resting windows only poll when `Tx::wake_after` is armed. Cursor blink must schedule the next wake from `poll_state`, or the caret freezes until the next key/PTY/footer event. While Settings is open, poll also live-applies edits and arms a 50ms wake.
- Clear buffer from the pane menu sends `ESC[2J ESC[3J ESC[H` into the VTE. If the last visible line looks like a prompt, it also writes `^C` so the shell reprints the prompt without running a half-typed line. A running foreground command is left alone. Do not send Ctrl+L; that chord belongs to the shell.
- If the `pwsh` profile cannot start (broken WindowsApps alias), `TermHub::spawn` falls back to Windows PowerShell, then cmd. Other profiles do not fall back.
- The desktop binary is `target/debug/involvex-term` (`cargo run -p desktop`). On Windows it is a GUI-subsystem exe (`windows_subsystem = "windows"`); helper `git` / `where.exe` / `opencode` use `CREATE_NO_WINDOW`. Rune does not load the exe icon for the live window — call `rune::set_app_icon` with `resources/icon.png` before `app::run_desktop`. On Linux the GUI needs `libxkbcommon-x11-0`.
- Chrome hotkeys come from `settings.hotkeys`. Ctrl+L / Ctrl+G / Ctrl+P and unmodified Tab stay with the shell even if remapped.
- Pane focus cycles with remappable `Ctrl+Alt+Right` / `Ctrl+Alt+Left`. Plain Ctrl+Arrow word-motion stays with the shell. Tab also stays with the shell, so the split divider is not in the Tab order; `Ctrl+Alt+=` / `Ctrl+Alt+-` grow and shrink the focused pane. Shift+F10 and the Menu key open the focused pane menu.
- Tab rename, pin, move, and color: palette "Rename tab…" or right-click a tab chip; "Reset title" clears `customTitle`. The same dialog has preset color swatches plus None; palette "Tab color…" opens it too. Color is stored as `#RRGGBB` on `TabState.color`. Pin blocks close, including the confirm-close path. Move the active tab with remappable `Ctrl+Alt+Shift+Left` / `Ctrl+Alt+Shift+Right` or the palette. Drag a chip on the tab strip to reorder; the landing chip shows an accent border, and the new order persists. Presses on the close `×` do not start a drag.
- Multi-line paste: `paste_into` asks first when the normalized text has an interior newline and either the pane is not in bracketed-paste mode or `terminal.pasteWarn` is on. A trailing newline alone is still a single-line paste. Cancel leaves the clipboard ring unchanged. Esc cancels `pending_paste`.
- OSC 52: `terminal.osc52` is off by default and local-only (not in gist portable settings). When on, the VTE uses `CopyPaste` but the app still gates reads: every `c`-target read prompts (`pending_osc52_read`); Deny/Esc drops the formatter with no reply. Stores cap at 64 KiB and enter the copy ring like a manual copy. `p`/`s` selection targets are ignored. Alacritty's own OSC 52 default is OnlyCopy, so panes must set `Disabled` unless the setting is on. Inbox Windows ConPTY swallows OSC 52 queries, so Windows loads bundled `native/conpty` (`conpty.dll` + `x64/OpenConsole.exe`) via vendored `portable-pty`.
- App tests that persist or reload `session.json` must call `IsolatedSession::start()` first. `cargo test` runs in parallel, and sharing `~/.involvex-term/session.json` makes persist/load assertions flake.
- The Rune desktop is single-instance. A second `involvex-term` launch forwards argv over localhost (`rune-instance.lock` / `rune-instance.port` under `~/.involvex-term/`) and exits. The port file also holds a per-launch IPC token; the listener rejects argv without that token and caps each payload at 64 KiB. `sp` / `nt` apply after shells bootstrap. While the listener is up, `poll_state` arms a 50ms wake so a resting window still drains CLI commands. A second launch also shows a hidden window.
- Desktop launch uses `App::keep_running`. Close-to-tray and quake hide the window without dropping `TermHub`. Tray Quit (or close when tray is off / close-to-tray is off) drops the hub and reaps ConPTY children.
- SSH panes (`crates/ssh` + `TermHub::spawn_ssh`) share the exact `PaneHandle` plumbing and the 24-live budget with local PTYs; their writer is an mpsc to the russh service thread, resize sends `window_change`, and kill disconnects instead of reaping ConPTY. Restored SSH leaves (`sshSessionId`) reconnect on launch and prompt for auth — passwords/passphrases are never stored.
- `ssh://` / `sftp://` links never connect silently: they queue a confirm prompt in `State.ssh` (host key TOFU then applies as usual). Scheme registration is per-user only (HKCU / XDG `.desktop`); `is_registered()` compares the stored command with the current exe so a moved portable exe reads as stale in Settings → SSH.
- Chrome type, spacing, selected-row fills, dialog widths, and terminal selection/cursor/scrollbar constants live in `crates/app/src/ui/mod.rs`. Dialog panels already clamp to the window minus the kit 16px layer margin; keep the existing fixed widths.

## Current work

- Phase 1 feel-gate is done (`docs/AUDIT-phase1.md`). Single-instance argv (`sp` / `nt`) is wired for the Rune desktop. Tray and quake hide/show are wired. Classic Explorer context-menu install is wired. Per-user Inno setup + Win11 sparse Explorer MSIX are wired (`scripts/build-installer.ps1`). Pane a11y polish is wired (labels, focus cycle, keyboard pane menu). Gist sync is wired (Device Flow, push/pull, startup pull; token only in `~/.involvex-term/sync.json`). Plugins loader stays Later; the updater download/install is wired (verify the published `.sha256` before running Setup). See `ROADMAP.md`. Rune pin: `080b6271e3f0d3e15b2d7c0a718265217a6a8084`.
- SSH/SFTP client is wired: PuTTY-like connect dialog (`Ctrl+Shift+S`), saved sessions, host-key TOFU prompts, two-pane SFTP explorer (`Ctrl+Shift+E` or pane menu on SSH panes), `ssh://`/`sftp://` confirm-then-open via single-instance forwarding, and the Settings → SSH registration toggle. The installer does not write scheme keys — the toggle still self-registers HKCU (Windows) / XDG `.desktop` (Linux).
- Snapshot/mutex decoupling is wired: pane output marks the VTE dirty, and the UI reads a published `Arc` snapshot refreshed at most once per poll.
- SGR attributes, OSC 0/2 titles, and BEL tab badges are wired. Pinned Rune rev `080b6271` exposes `TextDecoration`, `TextStyle` weight/italic, and `Tx::set_title`. The app enables Rune `speech` and `audio-decode` so opt-in completion speech and sound can run.
- Tab rename/reset, pin (blocks close), move left/right, drag reorder, and optional tab color on the tab strip are wired.
- Multi-line paste confirmation is wired (`terminal.pasteWarn`, confirm dialog). Bracketed paste with the toggle off stays unchanged.
- OSC 52 clipboard is wired (`terminal.osc52`, default off, prompt-gated reads, copy-ring stores).
- Window geometry persistence and GitHub Release updates are wired: check-only on startup, plus Windows download of the versioned Setup asset verified against its published `.sha256` sidecar (temp file discarded on any checksum problem) before Install & restart spawns Inno Setup and quits. Acrylic/Mica, plugin loader, and WebGL stay unavailable in the Rune build; their settings keys still round-trip.
- Chrome tokens live in `crates/app/src/ui/mod.rs`. Tab chips scroll horizontally when the strip overflows; long tab titles and footer CWD/git/sys text truncate. Dialogs keep their current sizes and rely on the pinned kit viewport clamp.
- Prompt marks parse OSC 133/633 A/B/C/D and jump with `Ctrl+Shift+M` / `Ctrl+Shift+Up` / `Ctrl+Shift+Down` in the focused pane. Built-in pwsh/PowerShell, bash, zsh, and WSL profiles emit OSC 633 A/B/C/D plus the existing OSC 7 / 9;9 cwd hooks; cmd emits A/B at the prompt. When OSC 633 `E` is missing, sanitized B→C text feeds shell memory.

## Learned preferences

- Ctrl+L, Ctrl+G, Ctrl+P, and Tab belong to the shell (PSReadLine). Do not bind them in terminal chrome. Palette is Ctrl+Shift+P.

## Learned workspace facts

- Product settings/session share `~/.involvex-term/` with the Electron app during overlap.
- Shell memory lives at `~/.involvex-term/shell-memory.json` (recent dirs/commands). Clipboard history lives at `~/.involvex-term/clipboard-ring.json` and is written only when `terminal.clipboardPersist` is on. A Rune save still round-trips Electron `clipboardRing` in `shell-memory.json`.
- VTE is `alacritty_terminal` 0.25; PTY is vendored `portable-pty` 0.9 (ConPTY on Windows, sideloaded OpenConsole so OSC 52 queries reach the pane). Pane `drain_events` handles `PtyWrite`, `Title`, `ResetTitle`, `Bell`, and OSC 52 `ClipboardStore`/`ClipboardLoad` for the `c` target; other VTE events are ignored.
- `terminal.completionBell` stays at the shared Electron default (`true`). Visual BEL badges honour that toggle. `completionSpeech` (default off) speaks `{tab title} finished` through Rune speech; a non-empty `completionSound` path plays wav/mp3/ogg/m4a/aac/webm/flac. Both fire on the same unfocused-tab BEL as the badge, even when the badge toggle is off.
- Panic/crash logs go to `~/.involvex-term/logs/crash-<millis>.log`.
- Quitting the app drops `TermHub`, which kills ConPTY children, joins reader threads, and waits. Hiding to tray or quake keeps the hub alive.
- Shared Electron settings include `terminal.profiles`, `hotkeys`, `window`, `tray`, `quake`, `plugins`, and `sync`; a Rune save must round-trip those keys. `window.explorerContextMenu` is a Rune extra (Electron uses the registry as source of truth). Gist sync state is `~/.involvex-term/sync.json`; the OAuth token never goes into `settings.json` or the gist file `involvex-term-settings.json`.
- Explorer context menu is Windows-only: Settings → Window writes the same HKCU `InvolvexTerm` verbs as Electron (`Directory`, `Directory\Background`, `Drive`) with `"<exe>" nt -d "%V"`. Uninstall/toggle deletes only those three keys. Drive stays classic — the Win11 schema has no Drive ItemType.
- Window geometry on launch restores `settings.window.x` / `y` / width / height / maximized when the origin is known; unset `x` / `y` still falls back to the primary work area. Placement is saved debounced from Rune `on_placement` and re-clamped when a monitor disappears.
- Installers: per-user Inno to `%LOCALAPPDATA%\Programs\Involvex Term`. Sparse identity `dev.involvex.term.explorer` / Publisher `CN=involvex` / CLSID `A1B2C3D4-E5F6-7890-ABCD-EF1234567890` match Electron so the last external-location registration wins. Unsigned unless `INVOLVEX_SIGN_PFX` is set; unsigned sparse sideload needs Developer Mode. Build with `scripts/build-installer.ps1`.
- Prompt marks parse OSC 133/633 A/B/C/D by segmented feeding in `PaneInner::advance` (cwd/E sniff unchanged). Anchors are ephemeral per pane (512 cap, cleared on resize and clear-buffer). `Ctrl+Shift+M` / `Ctrl+Shift+Up` / `Ctrl+Shift+Down` jump and paint in the focused pane only. Built-in profiles inject the marks through spawn args / rc files; never `pty.write` the init into a live session.
