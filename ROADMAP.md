# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

## Later

1. Share pane a11y polish: free announcement draft in SHARE.md
2. Share Gist sync: free announcement draft in SHARE.md
3. Acrylic/Mica backdrop (Rune window backdrop API is not present in the current pin)
4. OS toast notifications for background bells (needs an external crate)
5. Plugin loader (Node embedding remains out of scope)
6. Split the pane writer lock if echo still trails Windows Terminal after snapshot coalescing
7. Share completion speech and sound: free announcement draft in SHARE.md
8. Exact-rect tab drop hit-testing if mixed-width chips feel off after drag reorder
9. Share tab drag reorder: free announcement draft in SHARE.md
10. Share OSC 52 clipboard: free announcement draft in SHARE.md

## Done

- [x] In-app updater download/install (Windows): the update banner downloads the versioned `involvex-term-Windows-<version>-Setup.exe` only after fetching its published `.sha256` sidecar, verifies the SHA-256 of the file on disk, and discards the temp file on any missing/invalid checksum or mismatch. Only a verified file gets the Install & restart action, which spawns Inno Setup (`/CLOSEAPPLICATIONS`, visible wizard) and quits so Setup can replace the running binary and relaunch
- [x] Built-in shell integration: pwsh/PowerShell, bash, zsh, and WSL emit OSC 633 A/B/C/D (cmd emits A/B at the prompt). OSC 7 / 9;9 cwd hooks stay in place. When a shell sends no OSC 633 `E`, the pane records sanitized B→C command text into shell memory
- [x] Share prompt marks: SHARE.md now describes built-in profile emission and jump keys
- [x] Prompt marks and jump to previous/next command: OSC 133/633 A/B/C/D recorded in the pane OSC intercept; `Ctrl+Shift+M` plants a manual mark; `Ctrl+Shift+Up` / `Ctrl+Shift+Down` jump in the focused pane and paint the command block; OSC 633 `E` still feeds shell memory
- [x] OSC 52 clipboard: opt-in `terminal.osc52` (default off). Stores write the system clipboard and the copy ring; reads prompt every time; 64 KiB cap; unknown-key preservation keeps `settings.json` safe for Electron
- [x] Optional tab color: preset swatches plus None in the rename dialog (chip right-click or palette "Tab color…"); `session.json` `color` stays a `#RRGGBB` string; the chip paints a small accent bar and names the color in its label. A foreign hex from Electron still paints and is kept on save
- [x] Tab drag reorder: drag a tab chip across the strip; the landing chip shows an accent border; order persists in `session.json`
- [x] Multi-line paste confirmation: a paste with interior line breaks asks first when bracketed paste is off, or whenever `terminal.pasteWarn` is on. Bracketed paste with the toggle off stays unchanged. A trailing newline alone does not prompt. Clipboard history records the paste only after it is written
- [x] Tab management core: palette and chip right-click rename (`customTitle`), "Reset title", pin/unpin that blocks close, and move left/right with `Ctrl+Alt+Shift+Left` / `Ctrl+Alt+Shift+Right` plus palette
- [x] Completion speech and sound: a background-pane BEL speaks `{tab} finished` when `terminal.completionSpeech` is on, and plays `terminal.completionSound` when the path is a supported audio file; badges stay independent
- [x] Window geometry persistence: save and restore `window.x` / `window.y` / width / height / maximized from Rune placement events, debounced into `settings.json`; re-clamp to a visible work area on restore and when a monitor disappears; unset `x` / `y` keeps the work-area fallback
- [x] Check for updates (check only): `Ctrl+Shift+U`, palette, and Settings query GitHub Releases `tag_name` and show a non-blocking banner/link when newer; startup honours `window.checkUpdatesOnStartup`; no download or install
- [x] Settings reality pass: Acrylic/Mica, plugin loader, and `terminal.webgl` are labeled unavailable in the Rune build; keys still round-trip. Update download/install stays Later
- [x] CI: test jobs run `cargo test -p ssh -p term -p session -p app --locked` so the localhost russh fixture runs on every PR
- [x] SGR text attributes: `ColorRun` carries bold/italic/dim/inverse/underline/strikethrough; inverse and dim resolve into fg/bg; the grid paints weight, italic, underline, and strikeout
- [x] Shell title (OSC 0/2): pane handles surface sanitized titles; tabs prefer custom title, then OSC title, then profile title; the window title follows the focused pane
- [x] Bell badges: `Event::Bell` badges an unfocused tab when `terminal.completionBell` is on (shared schema default remains true); focusing the tab clears the badge. Speech and sound shipped separately
- [x] Snapshot/mutex decoupling: PTY/SSH output marks the grid dirty instead of extracting every chunk; `PaneHandle::snapshot()` publishes an `Arc` and extracts at most once per refresh so flood output does not stall echo
- [x] Gist sync: GitHub Device Flow sign-in, private gist push/pull with overwrite confirm, token check, client-ID override, shell-memory opt-in, and startup pull — shared `~/.involvex-term/sync.json` and `involvex-term-settings.json` with Electron
- [x] Pane a11y polish: human pane labels, Ctrl+Alt+Left/Right focus cycle, Shift+F10 / Menu pane menu, labeled divider and scrollbar; Tab stays with the shell so Ctrl+Alt+= / Ctrl+Alt+- grow and shrink the focused pane
- [x] Installers: per-user Inno setup exe plus Win11 sparse Explorer MSIX (`scripts/build-installer.ps1`); classic HKCU verbs stay the fallback; unsigned unless `INVOLVEX_SIGN_PFX` is set
- [x] Explorer context menu: Settings → Window toggle installs/removes the classic HKCU `InvolvexTerm` verbs (`nt -d "%V"`) shared with Electron; Win11 sparse MSIX ships with the installer
- [x] SSH/SFTP client: PuTTY-like connect dialog + saved sessions, russh terminal panes, two-pane SFTP explorer with transfer queue, `ssh://`/`sftp://` URL confirm-and-open, in-app scheme registration toggle (installer does not write scheme keys)
- [x] Tray icon, close/minimize to tray, quake dropdown, and `toggle-app` hide/show
- [x] Single-instance argv (`sp` / `nt`) for `@involvex/term` CLI
- [x] Phase 1 feel-gate: Windows GUI vs Windows Terminal on 26.12.2026; confirmed failures fixed (`docs/AUDIT-phase1.md`)
- [x] Daily-driver defaults for fresh installs: green-on-black (`#06D700`), start `D:\repos`, copy-on-select; existing `settings.json` unchanged
- [x] Phase 0: pin docs, reproducible CI, crash log, ConPTY shutdown, schema versions (`docs/ROADMAP.md`)
- [x] Phase 1 audit only: [`docs/AUDIT-phase1.md`](docs/AUDIT-phase1.md) — refreshed 25.12.2026 after the feel-gap close-out
- [x] Desktop kit scaffold (`create-rune-app`)
- [x] PTY spike (portable-pty + alacritty_terminal, resize, keyboard)
- [x] Tabs + binary-tree splits with budgets
- [x] Footer Git + OpenCode launch/continue
- [x] settings.json / session.json (lenient, unknown keys kept)
- [x] In-app Settings dialog (Appearance / Terminal / Status / Agent)
- [x] Launch as a Windows GUI exe (no extra Terminal tab); original Term icon; helper git/where/opencode hidden
- [x] Full original Settings schema + eight tabs (profiles, hotkeys, theme presets, window/agent/plugins/sync persist; Gist/plugin loader/updater runtime still Later)
- [x] Runtime: saved profiles + project-profile match, startup mode, remappable chrome hotkeys, agent tools/env hooks, footer CPU/mem, underline cursor, tab-bar quick commands
- [x] Defer PTY spawn + cache git/OpenCode via `Latest` (first-frame IO)
- [x] Command palette (Ctrl+Shift+P): fuzzy filter, MRU, tabs/splits/OC/snippets/git checkout
- [x] Find in terminal (Ctrl+Shift+F): live match, case/regex, next/prev, pane jump
- [x] Snippet editor UI in Settings (add/remove, Enter, persist to settings.json)
- [x] Palette “Add snippet: …” templates (Git, Bun, OpenCode, Docker)
- [x] Shell memory (OSC 633 + app writes) in the palette — recent commands / dirs via `shell-memory.json`
- [x] Clipboard history ring (`Ctrl+Shift+V`) + pane-menu Paste from history + right-click / Ctrl+click URL and path Open/Copy

## Out of scope (for now)

- Microsoft Store / MSIX
- Embedding Node for `~/.involvex-term/plugins`
- Android
- In-app AI chat / git commit UI
