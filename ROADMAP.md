# Roadmap — involvex-term-rune

Rust rewrite of involvex-term. Electron app remains the shipping channel until this catches up.

## Now

- [x] Desktop kit scaffold (`create-rune-app`)
- [x] PTY spike (portable-pty + alacritty_terminal, resize, keyboard)
- [x] Tabs + binary-tree splits with budgets
- [x] Footer Git + OpenCode launch/continue
- [x] settings.json / session.json (lenient, unknown keys kept)
- [x] In-app Settings dialog (Appearance / Terminal / Status / Agent)
- [x] Defer PTY spawn + cache git/OpenCode via `Latest` (first-frame IO)

## Later

1. Command palette, find, snippets, shell memory
2. Single-instance argv (`sp` / `nt`) for `@involvex/term` CLI
3. Tray, quake, Gist sync
4. Explorer context menu + installers
5. Selection copy ring + right-click paste polish
6. Richer settings parity (profiles, hotkeys, theme presets, sync)
7. Pane a11y polish + cursor overlay

## Out of scope (for now)

- Microsoft Store / MSIX
- Embedding Node for `~/.involvex-term/plugins`
- Android
- In-app AI chat / git commit UI
