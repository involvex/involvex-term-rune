# Roadmap — involvex-term-rune

Stand: 22.12.2026. Daily-Driver-Ziel: Rune-Terminal soll Windows Terminal ersetzen.

Die volle Phasenliste liegt in der Produkt-Roadmap. Diese Datei ist der Repo-Stand für Agenten.

## Rune pin

- Git: `https://github.com/anomalyco/rune`
- Rev: `cfb58d28f7ac4e3633835bc3104ff0ae0c290b81`
- `rune`, `rune-kit`, `rune-theme-opencode` und jedes `[patch.crates-io]` teilen URL + rev.
- Bump: alle `rev`-Felder zusammen ändern, Patch-Liste aus dem Root-`Cargo.toml` jener Revision holen, dann `rune check --pins-only` und `pwsh -File scripts/check-rune-pins.ps1`.

## Phase 0 — Basis härten

- [ ] Rune-Revision pinnen, Build reproduzierbar (CI: build + clippy + test)
- [ ] Panic-/Crash-Logging, sauberes Beenden aller ConPTY-Prozesse
- [ ] Settings/Session-Schema versionieren, Migration alter Dateien

Akzeptanz: Clean Build auf frischer Maschine, kein Zombie-pwsh nach Schließen.

## Phase 1 — Feel & Rendering

Noch nicht umbauen. Audit nach Phase 0: [AUDIT-phase1.md](AUDIT-phase1.md).

- Eingabe-Latenz (Key → Glyph)
- Rendering unter Heavy Output
- Scrollback, Auswahl/Clipboard, Resize, Schrift, Cursor

Harte Regel: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell (PSReadLine).

## Later

Phasen 2–7 (Shell-Integration, Theme/Settings-UI, Panes/Workspaces, Agent-Awareness, Windows-Integration, Release) erst nach Phase 0/1.

Siehe auch die MVP-Liste in [`../ROADMAP.md`](../ROADMAP.md).
