# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

## Later

1. Tray, quake, Gist sync
2. Explorer context menu + installers
3. Pane a11y polish
4. Snapshot/mutex decoupling if flood or echo trails Windows Terminal

## Done

- [x] Clipboard history ring (`Ctrl+Shift+V`) + pane-menu Paste from history; `clipboardPersist` opt-in; shared `shell-memory.json` keeps `clipboardRing`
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
- [x] Full original Settings schema + eight tabs (profiles, hotkeys, theme presets, window/agent/plugins/sync persist; tray/quake/Gist/plugin loader/updater/Explorer runtime still Later)
- [x] Runtime: saved profiles + project-profile match, startup mode, remappable chrome hotkeys, agent tools/env hooks, footer CPU/mem, underline cursor, tab-bar quick commands
- [x] Defer PTY spawn + cache git/OpenCode via `Latest` (first-frame IO)
- [x] Command palette (Ctrl+Shift+P): fuzzy filter, MRU, tabs/splits/OC/snippets/git checkout
- [x] Find in terminal (Ctrl+Shift+F): live match, case/regex, next/prev, pane jump
- [x] Snippet editor UI in Settings (add/remove, Enter, persist to settings.json)
- [x] Palette “Add snippet: …” templates (Git, Bun, OpenCode, Docker)
- [x] Shell memory (OSC 633 + app writes) in the palette — recent commands / dirs via `shell-memory.json`
- [x] Clipboard history ring in `shell-memory.json` (`clipboardRing`; persist opt-in)

## Out of scope (for now)

- Microsoft Store / MSIX
- Embedding Node for `~/.involvex-term/plugins`
- Android
- In-app AI chat / git commit UI
