# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

- [ ] Phase 1 feel-gate: measure the 8-point Windows test against Windows Terminal (`docs/AUDIT-phase1.md`)

## Later

1. Single-instance argv (`sp` / `nt`) for `@involvex/term` CLI
2. Tray, quake, Gist sync
3. Explorer context menu + installers
4. Selection copy ring + right-click paste polish
5. Pane a11y polish
6. Daily-driver defaults: ~140×40, start in `D:\repos`, green-on-black (`#06D700`)
7. Snapshot/mutex decoupling if flood or echo trails Windows Terminal

## Done

- [x] Phase 0: pin docs, reproducible CI, crash log, ConPTY shutdown, schema versions (`docs/ROADMAP.md`)
- [x] Phase 1 audit only: [`docs/AUDIT-phase1.md`](docs/AUDIT-phase1.md) — refreshed 25.12.2026 after the feel-gap close-out; GUI retest still open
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

## Out of scope (for now)

- Microsoft Store / MSIX
- Embedding Node for `~/.involvex-term/plugins`
- Android
- In-app AI chat / git commit UI
