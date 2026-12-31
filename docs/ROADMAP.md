# Roadmap — involvex-term-rune

Stand: 26.12.2026. Daily-Driver-Ziel: Rune-Terminal soll Windows Terminal ersetzen.

Die volle Phasenliste liegt in der Produkt-Roadmap. Diese Datei ist der Repo-Stand für Agenten.

## Rune pin

- Git: `https://github.com/anomalyco/rune`
- Rev: `080b6271e3f0d3e15b2d7c0a718265217a6a8084`
- `rune`, `rune-kit`, `rune-theme-opencode` und jedes verbleibende `[patch.crates-io]` teilen URL + rev.
- Bump: alle `rev`-Felder zusammen ändern, Patch-Liste aus dem Root-`Cargo.toml` jener Revision holen (oder `rune pins sync --rev <sha>`), dann `rune check --pins-only` und `pwsh -File scripts/check-rune-pins.ps1`.
- Diese Revision vendort `naga`, `parley_engine`, `sctk-adwaita`, `wgpu-hal` und `winit` nicht mehr.

## Phase 0 — Basis härten

- [x] Rune-Revision pinnen, Build reproduzierbar (CI: build + clippy + test)
- [x] Panic-/Crash-Logging, sauberes Beenden aller ConPTY-Prozesse
- [x] Settings/Session-Schema versionieren, Migration alter Dateien

Akzeptanz: Clean Build auf frischer Maschine, kein Zombie-pwsh nach Schließen.

## Phase 1 — Feel & Rendering

Audit nach dem Windows-Feel-Gate: [AUDIT-phase1.md](AUDIT-phase1.md). Theme-Zellen, PSReadLine-Tasten, Clipboard, Pane-Menü und Settings-Live-Apply sind verdrahtet. Das 8-Punkte-Feel-Gate gegen Windows Terminal ist am 26.12.2026 auf der Windows-GUI gelaufen; die bestätigten Fehler sind behoben.

- Eingabe-Latenz (Key → Glyph)
- Rendering unter Heavy Output
- Scrollback, Auswahl/Clipboard, Resize, Schrift, Cursor

Harte Regel: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell (PSReadLine).

## Later

SSH/SFTP-Client ist verdrahtet: Connect-Dialog mit gespeicherten Sessions (`ssh-sessions.json`), russh-Terminalpanes, Zwei-Spalten-SFTP-Explorer mit Transfer-Queue, `ssh://`/`sftp://`-URLs mit Bestätigungsdialog und In-App-Registrierung der URL-Schemes (Settings → SSH; HKCU unter Windows, XDG-Desktopdatei unter Linux). Per-User-Inno-Setup und Win11-Sparse-MSIX (`scripts/build-installer.ps1`) sind verdrahtet; URL-Schemes registriert der Installer nicht.

Settings-Schema und die acht Original-Tabs sind verdrahtet (Live-Apply, Profile, Hotkeys, Agent-Env). Single-instance argv (`sp` / `nt`) ist verdrahtet. Clipboard-History (`Ctrl+Shift+V`) und Rechtsklick/Ctrl+Klick für URLs und Pfade sind verdrahtet. Tray und Quake sind verdrahtet. Explorer-Kontextmenü (klassisches HKCU-Verb plus Win11-Sparse-Package über den Installer) ist verdrahtet. Pane-A11y (lesbare Labels, Ctrl+Alt+Links/Rechts Fokuswechsel, Shift+F10-Menü) ist verdrahtet. Gist-Sync (Device Flow, Push/Pull, Startup-Pull) ist verdrahtet und teilt `sync.json` mit Electron. Plugin-Loader und Updater bleiben Later.

Fenstergeometrie (`window.x` / `y` / maximized) wird wiederhergestellt. Check-only Update-Suche gegen GitHub Releases ist verdrahtet. Completion-Speech und Completion-Sound sind verdrahtet (opt-in, gleicher Hintergrund-BEL wie die Tab-Badges). Tab-Umbenennen, Pin, Verschieben (Hotkey + Palette), Drag-Reorder und optionale Tab-Farbe (Preset-Swatches plus None im Rename-Dialog) auf der Tableiste sind verdrahtet. Mehrzeiliges Einfügen fragt nach, wenn Bracketed Paste aus ist oder `terminal.pasteWarn` an ist. Prompt-Marks (OSC 133/633 A/B/C/D) und Sprung mit `Ctrl+Shift+Up` / `Ctrl+Shift+Down` sind verdrahtet; eingebaute pwsh/PowerShell-, bash-, zsh- und WSL-Profile senden die Marks selbst, cmd sendet A/B. Fehlt OSC 633 `E`, speist der getippte Befehl zwischen B und C die Shell-Memory. Acrylic/Mica, Plugin-Loader, WebGL und Updater-Download bleiben in der Rune-Build nicht verfügbar; die Keys persistieren weiter.

Phasen 2–7 (Shell-Integration, Panes/Workspaces, Agent-Awareness, Windows-Integration, Release) erst nach Phase 0/1.

Siehe auch die MVP-Liste in [`../ROADMAP.md`](../ROADMAP.md).
