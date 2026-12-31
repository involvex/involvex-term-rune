# Changelog

## [0.1.2] - 2026-12-31

### Features
- feat(term): emit OSC 633 prompt marks from built-in shells
- feat(term): add OSC 133/633 prompt marks with prev/next jump
- feat(term): add opt-in OSC 52 clipboard with prompt-gated reads
- feat(app): add optional tab color on the tab strip
- feat(app): drag to reorder tabs on the tab strip
- feat(app): confirm multi-line pastes and add terminal.pasteWarn
- feat(app): unify chrome UI tokens and overflow
- feat(app): add tab rename, pin, and move

### Fixes
- fix(app): isolate tab persistence tests from shared session.json

### Docs
- docs: record built-in prompt-mark emission
- docs: reconcile tab color roadmap state
- docs: record multi-line paste confirmation

### Tests
- test(app): keep prompt-mark jump scroll stable on Windows

## [0.1.1] - 2026-12-31

### Features
- feat(app): speak and play sound on background pane completion
- feat(app): persist window geometry and check GitHub releases
- feat(term): paint SGR attributes, OSC titles, and bell badges
- feat(session): add GitHub gist settings sync
- feat(app): polish pane labels, keyboard focus, and split resize
- feat(session): add pane focus and split resize hotkey defaults
- feat(packaging): add Win11 sparse Explorer package and Inno setup exe
- feat(session): add Explorer context menu install toggle
- feat(ssh): add native russh SSH/SFTP client with connect dialog, explorer, and URL schemes
- feat(desktop): add tray hide and quake dropdown
- feat(session): add clipboard history ring and paste-from-history
- feat(app): add clipboard history and pane link actions
- feat(desktop): make Rune a single instance for sp/nt argv

### Fixes
- fix(session): harden gist sync token handling
- fix(ssh): satisfy clippy field-reassign lint in unix upload path
- fix(session): authenticate Rune single-instance IPC
- fix(term): narrow spawn fallback and prompt-gated clear
- fix(term): close the Phase 1 Windows feel-gate

### Performance
- perf(term): coalesce pane snapshots during flood output

### Docs
- docs(roadmap): fill Now and extend Later with verified gaps
- docs: mark pane a11y polish done and draft SHARE.md

### Other
- style: run cargo fmt over the SSH/SFTP changes

## [Unreleased]

### Features
- feat(term): emit OSC 633 prompt marks from built-in shell profiles
- feat(term): wire OSC 52 clipboard store with prompt-gated reads behind terminal.osc52
- feat(app): add optional tab color on the tab strip
- feat(app): confirm multi-line pastes and add terminal.pasteWarn
- feat(app): unify chrome UI tokens and overflow
- feat(app): add tab rename, pin, and move

## [0.1.0] - 2026-12-26

### Features
- feat: add Windows GUI launch, icons, and Settings parity
- feat: render scrollback, selection, and pane focus in the grid
- feat: default terminal font, cursor, and copy-on-select
- feat: wake the UI from PTY output and add scrollback selection
- feat: version settings, session, and shell-memory schemas
- feat: write panic and reader crash logs
- feat: add OSC 633 shell memory to the palette
- feat: add palette Add snippet templates
- feat: add find-in-terminal and snippet settings editor
- feat: add Ctrl+Shift+P command palette
- feat: initial Rune desktop MVP with in-app settings

### Fixes
- fix: close Phase 1 feel gaps for theme, keys, clipboard, and settings
- fix: keep cursor blink alive and show full settings tabs
- fix: align terminal glyphs to measured cell width
- fix: reap ConPTY children when panes and the hub drop

### Docs
- docs: refresh the Phase 1 feel audit
- docs: audit Phase 1 feel and rendering gaps
- docs: pin and document the Rune revision

### Tests
- test: keep Ctrl+L/G/P and Tab with the shell

### Maintenance
- ci: adapt release scripts and workflow for Involvex Term
- chore(rune): bump pin to 080b6271 and drop stale crate patches
- ci: run build, clippy, and test on Linux and Windows

### Other
- style(palette): reformat RunSnippet enum variant
- style: format assertions
