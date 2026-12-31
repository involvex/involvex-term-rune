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
- Clipboard history (`Ctrl+Shift+V` or pane-menu Paste from history): recent copies and pastes stay in a local ring; persist across restarts is opt-in under Settings → Terminal
- Right-click URL / path / email: Open and Copy; Ctrl+click opens the hit under the cursor. Shift+right-click still copies a selection or pastes
- Single desktop instance: `involvex-term sp` / `nt` (and `@involvex/term`) open a split or tab in the running window
- Tray icon: close or minimize can hide the window while shells stay alive; Quit from the tray menu
- Quake dropdown: global hotkey (default `Alt+\``) summons a top-docked window; `Ctrl+\`` toggles visibility while focused
- Explorer context menu (Windows): Settings → Window installs the classic `Open in involvex-term` verbs for folders, folder backgrounds, and drives
- Windows installer: per-user `involvex-term-Windows-<version>-Setup.exe` plus a sparse MSIX so Win11 shows Open in involvex-term on the top-level Explorer menu
- Panic/crash logs in `~/.involvex-term/logs/`
- Gist sync: Settings → Sync signs in with GitHub Device Flow and pushes/pulls portable prefs through a private gist shared with the Electron app
- Window geometry: move/resize/maximize is saved to `settings.json` and restored on the next launch, clamped to a visible work area
- Check for updates: `Ctrl+Shift+U` or Settings looks up the latest GitHub Release and shows a banner when a newer version exists (no download or install)
- SGR attributes: bold, italic, underline, strikethrough, inverse, and dim paint on the terminal grid
- Shell titles: OSC 0/2 update the tab label (custom title still wins) and the window title follows the focused pane
- Bell badges: a background pane BEL marks its tab when Settings → Terminal completion toast is on; focusing the tab clears the badge
- Completion speech and sound: Settings → Terminal can speak `{tab} finished` and play a local audio file when a background pane bells
- Tab management: rename from the palette or by right-clicking a tab chip, Reset title, pin/unpin (pinned tabs cannot be closed), and move left/right (`Ctrl+Alt+Shift+Left` / `Ctrl+Alt+Shift+Right` or palette)
- Tab color: the rename dialog (chip right-click or palette "Tab color…") offers preset swatches plus None. The chip shows a small accent bar, and the color is saved in `session.json`
- Multi-line paste confirmation: a paste with more than one line asks first when the pane is not in bracketed-paste mode. Settings → Terminal → Warn before pasting multiple lines (`terminal.pasteWarn`) also prompts during bracketed paste. A single trailing newline stays a one-line paste so copy-and-run still works.
- OSC 52 clipboard: Settings → Terminal → Allow programs to use the clipboard (`terminal.osc52`, off by default). When on, a program may write the clipboard (stores also enter clipboard history); every clipboard read asks first.
- Prompt marks: built-in PowerShell, bash, zsh, and WSL profiles emit OSC 633 A/B/C/D (cmd emits A/B). `Ctrl+Shift+Up` / `Ctrl+Shift+Down` jump to the previous or next prompt; `Ctrl+Shift+M` plants a mark. Shells that omit OSC 633 `E` still fill recent commands from the typed line.

Not yet: Store full-package MSIX, Node plugins, updater download/install.

Fresh installs default to green-on-black (`#06D700` / `#000000`) and start directory `D:\repos`. An existing `~/.involvex-term/settings.json` is left unchanged.

## Rune pin

Rune is pre-release. This repo pins `rune`, `rune-kit`, `rune-theme-opencode`, and every remaining `[patch.crates-io]` entry to one git URL and rev:

- URL: `https://github.com/anomalyco/rune`
- Rev: `080b6271e3f0d3e15b2d7c0a718265217a6a8084`

Do not bump a single crate. Change every `rev` together, refresh the patch list from that revision's root `Cargo.toml` (or `rune pins sync --rev <sha>`), then run `rune check --pins-only` and `pwsh -File scripts/check-rune-pins.ps1`. This revision no longer vendors `naga`, `parley_engine`, `sctk-adwaita`, `wgpu-hal`, or `winit`.

## Develop

```powershell
rune check --pins-only
pwsh -File scripts/check-rune-pins.ps1
rune check
rune dev
cargo build --workspace --locked
cargo clippy --workspace --locked -- -D warnings
cargo test -p ssh -p term -p session -p app --locked
pwsh -File scripts/release.ps1 -DryRun
pwsh -File scripts/build-installer.ps1
```

A `v*` tag builds `involvex-term` and publishes Windows/Linux binaries plus the Windows setup exe and sparse Explorer MSIX on the GitHub Release. Unsigned sparse packages need Developer Mode (or a trusted cert) for the Win11 top-level menu; classic HKCU verbs still work. Set `INVOLVEX_SIGN_PFX` (and `INVOLVEX_SIGN_PASSWORD` if needed) to sign.

## Layout

| Crate | Role |
| --- | --- |
| `crates/app` | Kit chrome + terminal grid view (hot-patchable) |
| `crates/desktop` | Native binary |
| `crates/term` | PTY hub, VTE, OSC cwd |
| `crates/session` | Panes, settings, git, OpenCode, CLI argv |

## License

MIT
