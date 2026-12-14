# involvex-term-rune

[![CI](https://github.com/involvex/involvex-term-rune/actions/workflows/ci.yml/badge.svg)](https://github.com/involvex/involvex-term-rune/actions/workflows/ci.yml)

Rust rewrite of [involvex-term](https://github.com/involvex/involvex-term): a dark Git-aware terminal on [Rune](https://github.com/anomalyco/rune) with the OpenCode kit theme.

## Status

Desktop-first MVP:

- ConPTY / portable-pty panes with alacritty_terminal VTE
- Tabs and binary-tree split panes (flat render)
- Footer Git status + OpenCode launch/continue into the focused pane
- Reads/writes `~/.involvex-term/settings.json` and `session.json` (unknown keys kept)
- In-app Settings (`⚙` or Ctrl+,): Appearance, Terminal (snippets), Status, Agent
- Command palette (`⌘P` or Ctrl+Shift+P): tabs, splits, OpenCode, Run/Add snippets, recent commands/dirs (OSC 633), git checkout

Not yet: Store/MSIX, Explorer menu, Node plugins, tray/quake.

## Develop

```powershell
rune check
rune dev
cargo test -p term -p session -p app
```

## Layout

| Crate | Role |
| --- | --- |
| `crates/app` | Kit chrome + terminal grid view (hot-patchable) |
| `crates/desktop` | Native binary |
| `crates/term` | PTY hub, VTE, OSC cwd |
| `crates/session` | Panes, settings, git, OpenCode, CLI argv |

## License

MIT
