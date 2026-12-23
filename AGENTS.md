# AGENTS.md

## Commands

- `rune dev` — desktop hot reload / watch-and-restart
- `rune check` — verify pins and `cargo check`
- `rune check --pins-only` — fail if rune URL/rev pins drift
- `pwsh -File scripts/check-rune-pins.ps1` — same pin check without the rune CLI
- `cargo test -p term -p session -p app --locked` — unit + headless shell tests
- `cargo build --workspace --locked` — reproducible workspace build
- `cargo clippy --workspace --locked -- -D warnings` — CI lint gate
- `cargo run -p desktop` — run without hot patch

## Layout

- `crates/app` — OpenCode kit chrome (`view.rs` + `ui/` are hot-patchable)
- `crates/desktop` — thin `rune::run` binary
- `crates/term` — portable-pty + alacritty_terminal VTE, OSC cwd sniff
- `crates/session` — pane tree, settings.json, git spawn, OpenCode poll/CLI argv
- `.agents/skills` — rune-ui / rune-cli / rune-kit

## Conventions

- Keep `rune`, `rune-kit`, `rune-theme-opencode`, and every `[patch.crates-io]` entry on one URL + rev (`https://github.com/anomalyco/rune` @ `cfb58d28f7ac4e3633835bc3104ff0ae0c290b81`). Bump every `rev` together; see `docs/ROADMAP.md`.
- Prefer `rune_theme_opencode::kit` semantic colors for chrome; terminal grid uses settings theme (`#1e1e1e` / `#cccccc`).
- Pad with `Cx::safe_area()` and `Cx::keyboard_inset()`.
- Never `pty.write` shell init into a live session — inject OSC hooks via spawn args.
- Settings live at `~/.involvex-term/settings.json` (unknown keys preserved on write). `schemaVersion` / session `version` 1; missing versions migrate on load.

## Gotchas

- On Windows, stock `dx` often falls back to watch-and-restart; `RUNE_DX` can point at a patched binary.
- `rune check --pins-only` uses the installed CLI's own Rune tree. If the CLI is newer than the repo pin, it can false-fail on `[patch.crates-io]`. Trust `scripts/check-rune-pins.ps1` plus the pinned rev's root `Cargo.toml`.
- Prefer shared `CARGO_TARGET_DIR`; avoid `[build] target-dir` in `.cargo/config.toml`.
- Pane budgets: 10 tabs / 20 panes / 6 per tab / hard cap 24 live PTYs.
- Adding fields on `State` restarts under `rune dev`; keep grid data behind `Arc` handles.
- Resting windows only poll when `Tx::wake_after` is armed. Cursor blink must schedule the next wake from `poll_state`, or the caret freezes until the next key/PTY/footer event.
- The desktop binary is `target/debug/involvex-term` (`cargo run -p desktop`). On Linux the GUI needs `libxkbcommon-x11-0`.

## Current work

- Phase 0 and Phase 1 feel/rendering are on `main` (`docs/ROADMAP.md`, `docs/AUDIT-phase1.md`). Existing chrome: Settings (`⚙` / Ctrl+,); command palette (`⌘P` / Ctrl+Shift+P); find (`⌘F` / Ctrl+Shift+F); snippet editor. Ctrl+L / Ctrl+G / Ctrl+P / Tab stay with the shell.

## Learned preferences

- Ctrl+L, Ctrl+G, Ctrl+P, and Tab belong to the shell (PSReadLine). Do not bind them in terminal chrome. Palette is Ctrl+Shift+P.

## Learned workspace facts

- Product settings/session share `~/.involvex-term/` with the Electron app during overlap.
- Shell memory lives at `~/.involvex-term/shell-memory.json` (recent dirs/commands; clipboard ring still Later).
- VTE is `alacritty_terminal` 0.25; PTY is `portable-pty` 0.9 (ConPTY on Windows).
- Panic/crash logs go to `~/.involvex-term/logs/crash-<millis>.log`.
- Closing the window drops `TermHub`, which kills ConPTY children, joins reader threads, and waits.
