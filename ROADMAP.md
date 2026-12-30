# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

## Later

1. Snapshot/mutex decoupling if flood or echo trails Windows Terminal
2. Share pane a11y polish: free announcement draft in SHARE.md
3. Share Gist sync: free announcement draft in SHARE.md

## Done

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
