# AGENTS.md

## Commands

- `rune dev` — desktop hot reload / watch-and-restart
- `rune check` — verify pins and `cargo check`
- `cargo test -p term -p session -p app` — unit + headless shell tests
- `cargo run -p desktop` — run without hot patch

## Layout

- `crates/app` — OpenCode kit chrome (`view.rs` + `ui/` are hot-patchable)
- `crates/desktop` — thin `rune::run` binary
- `crates/term` — portable-pty + alacritty_terminal VTE, OSC cwd sniff
- `crates/session` — pane tree, settings.json, git spawn, OpenCode poll/CLI argv
- `.agents/skills` — rune-ui / rune-cli / rune-kit

## Conventions

- Keep `rune`, `rune-kit`, `rune-theme-opencode`, and every `[patch.crates-io]` entry on one URL + rev.
- Prefer `rune_theme_opencode::kit` semantic colors for chrome; terminal grid uses settings theme (`#1e1e1e` / `#cccccc`).
- Pad with `Cx::safe_area()` and `Cx::keyboard_inset()`.
- Never `pty.write` shell init into a live session — inject OSC hooks via spawn args.
- Settings live at `~/.involvex-term/settings.json` (unknown keys preserved on write).

## Gotchas

- On Windows, stock `dx` often falls back to watch-and-restart; `RUNE_DX` can point at a patched binary.
- Prefer shared `CARGO_TARGET_DIR`; avoid `[build] target-dir` in `.cargo/config.toml`.
- Pane budgets: 10 tabs / 20 panes / 6 per tab / hard cap 24 live PTYs.
- Adding fields on `State` restarts under `rune dev`; keep grid data behind `Arc` handles.

## Current work

- See `ROADMAP.md`. Settings (`⚙` / Ctrl+,); command palette (`⌘P` / Ctrl+Shift+P) including “Add snippet: …” templates + shell memory (`Recent:` / `New tab in …` from OSC 633 / `shell-memory.json`); find (`⌘F` / Ctrl+Shift+F); snippet editor (Settings → Terminal). Git/OpenCode status and palette branches refresh on `Latest` + `poll`.

## Learned preferences

## Learned workspace facts

- Product settings/session share `~/.involvex-term/` with the Electron app during overlap.
- Shell memory lives at `~/.involvex-term/shell-memory.json` (recent dirs/commands; clipboard ring still Later).
- VTE is `alacritty_terminal` 0.25; PTY is `portable-pty` 0.9 (ConPTY on Windows).
