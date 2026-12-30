# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

1. Window geometry persistence: save and restore `window.x` / `window.y` / width / height / maximized via `on_window_event`, debounced into `settings.json`; re-clamp to a visible work area on restore and when a monitor disappears, keeping the work-area fallback when `x` / `y` are unset
2. Completion speech and sound: opt-in `completion_speech` (needs the Rune `speech` feature, which this app does not enable yet) and `completion_sound`; visual BEL badges already ship
3. Tab management: rename (`custom_title`, persisted, cleared by "Reset title"), move left/right (hotkey + palette), drag reorder on the tab strip, pin/unpin (`pinned`), and optional tab color (`color`)
4. Prompt marks and jump to previous/next command: parse OSC 133 and 633 A/B/C/D in the OSC intercept; `mark-prompt`, `prev-mark`, `next-mark` jump and highlight; command text keeps feeding shell memory
5. Check for updates (check only): `check-updates` hotkey and Settings toggle query GitHub Releases (`tag_name`) and show a non-blocking update banner/link when a newer version exists; startup check honours `window.checkUpdatesOnStartup`; no auto-download or install
6. Multi-line paste confirmation: when pasted text contains line breaks and bracketed paste is off (or `pasteWarn` is on), show a confirm dialog; bracketed paste stays unchanged
7. OSC 52 clipboard: opt-in `terminal.osc52` setting with a size cap; store respects the copy ring, read requires a prompt gate, and it is off by default; unknown-key preservation keeps `settings.json` safe for Electron
8. Reality pass on Settings placeholders: label Acrylic/Mica, plugin loader, updater, and `terminal.webgl` as "not available in the Rune build" (or hide them) instead of leaving dead toggles; keep their keys round-tripping
9. CI: include `-p ssh` in the test job so the localhost russh fixture runs instead of only manually

## Later

1. Share pane a11y polish: free announcement draft in SHARE.md
2. Share Gist sync: free announcement draft in SHARE.md
3. Updater download/install behind the check-only item: verify the published `.sha256` before running Setup
4. Acrylic/Mica backdrop (Rune window backdrop API is not present in the current pin)
5. OS toast notifications for background bells (needs an external crate)
6. Plugin loader (Node embedding remains out of scope)
7. Split the pane writer lock if echo still trails Windows Terminal after snapshot coalescing

## Done

- [x] SGR text attributes: `ColorRun` carries bold/italic/dim/inverse/underline/strikethrough; inverse and dim resolve into fg/bg; the grid paints weight, italic, underline, and strikeout
- [x] Shell title (OSC 0/2): pane handles surface sanitized titles; tabs prefer custom title, then OSC title, then profile title; the window title follows the focused pane
- [x] Bell badges: `Event::Bell` badges an unfocused tab when `terminal.completionBell` is on (shared schema default remains true); focusing the tab clears the badge. Speech and sound stay Now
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
