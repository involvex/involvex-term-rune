# Audit Phase 1 — Feel & Rendering

Stand: 23.12.2026. Bestandsaufnahme nach den Phase-1-Merges auf `main` (`092b13b`, `c8113d0`). Kein neuer Feel-Umbau in diesem Schritt. Windows-GUI wurde hier nicht erneut gegen Windows Terminal gemessen.

Quellen: `crates/app/src/ui/grid.rs`, `crates/app/src/lib.rs`, `crates/term/src/hub.rs`, `crates/term/src/rows.rs`, `crates/session/src/settings.rs`.

Harte Regel bleibt: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell. Chrome öffnet die Palette nur mit Ctrl+Shift+P.

## Kurzfazit

Das Grid weckt die UI bei PTY-Output, zeichnet Scrollback, Selektion, Cursor und Scrollbar, und schickt Ctrl+Letter als Control-Bytes. Feel auf WT-Niveau ist trotzdem nicht abgenommen: Key→Glyph und Heavy Output sind nicht gegen WT gemessen, Snapshot bleibt ein Full-Grid-Clone unter Pane-Mutex, Default-Fenster ist 1100×720 statt ~140×40, Theme-Defaults sind `#1e1e1e` / `#cccccc` statt Grün auf Schwarz.

## Checkliste Phase 1

### Eingabe-Latenz (Key → Glyph)

Schon da:
- Fokussiertes Pane schreibt Keys per `handle.write` (`grid.rs` `handle_term_key`).
- Tab geht als `\t` an die Shell. Shift+Tab geht als `\x1b[Z`.
- Ctrl+C ohne Selektion sendet `^C`. Mit Selektion kopiert Ctrl+C und löscht die Auswahl.
- `key_to_bytes` mappt Ctrl+Letter auf `ch & 0x1f`. Tests: Ctrl+L `0x0c`, Ctrl+G `0x07`, Ctrl+P `0x10`.
- Reader setzt `TermHub`-Waker. `poll_state` vergleicht `revision_signature`.
- Cursor-Blink armiert `Tx::wake_after`, damit ein ruhendes Fenster weiter pollt.

Fehlt:
- Messung Key→Glyph gegen WT.
- Headless-Tests prüfen Bytes und Chrome-Reservierung, nicht die sichtbare Echo-Latenz.

### Heavy Output

Schon da:
- Reader liest 64 KiB-Chunks und füttert `alacritty_terminal`.
- PTY-Wake plus Revision verhindern, dass Flood bis zum Footer-Tick liegen bleibt.
- `hub` Tests: `heavy_output_stays_readable`, `key_echo_updates_snapshot`.

Fehlt / Risiko:
- Jeder View-Durchlauf ruft `handle.snapshot()`, nimmt den Pane-Mutex und klont das sichtbare Grid.
- `extract_visible` baut sichtbare Zeilen neu; keine Dirty-Rects.
- Find (`collect_hits`) snapshotet Treffer-Panes erneut.
- Kein Backpressure außer Mutex: Heavy Output und Render serialisieren sich.
- Nicht gegen WT unter Flood gemessen.

### Scrollback

Schon da:
- `ensure_shells` setzt `hub.set_scrollback` aus `terminal.scrollback`.
- `extract_visible` berücksichtigt `display_offset`.
- Mausrad, Shift+PageUp/Down und Scrollbar-Thumb sind verdrahtet.
- Tippen und Schreiben scrollen zurück auf den Live-Screen.

Fehlt:
- Scrollbar ist ein Overlay ohne Drag.
- Keine Marks / Jump-to-mark.

### Auswahl + Clipboard

Schon da:
- Drag-Selektion, Doppelklick-Wort, Dreifachklick-Zeile.
- `copyOnSelect` (Default an) kopiert bei Drag-Ende.
- Ctrl+C kopiert Selektion, sonst Interrupt.
- Grid-`on_paste` und Root-`on_paste` schreiben in das fokussierte Pane, inkl. Bracketed Paste.
- Rechtsklick öffnet ein Pane-Menü.

Fehlt:
- Windows-Clipboard-Feel (Ctrl+V, copyOnSelect, Mehrzeiler) nicht gegen WT abgenommen.
- Clipboard-Ring bleibt Later.

### Resize

Schon da:
- `on_layout` rechnet cols/rows aus gemessener Zellbreite (`rune::text::measure` auf `M`).
- `handle.resize` ist idempotent, wenn cols/rows gleich bleiben (`resize_is_idempotent_when_size_unchanged`).
- Split-Ratio per Drag.

Fehlt / Risiko:
- Unklar, ob ConPTY-Reflow bei schnellem Ziehen flackert; nicht gemessen.
- Default-Fenster bleibt 1100×720, nicht 140×40 in `D:\repos`.

### Schrift

Schon da:
- Grid nutzt `fontFamily`, `fontFallback`, `fontSize`, Ligatur-Flag.
- Default Consolas 11 mit Cascadia-/Nerd-Font-/Emoji-Fallback.
- Zellbreite folgt der geshapten Advance.

Fehlt:
- Nerd-Font-Icons und ClearType nicht visuell geprüft.
- Theme-Defaults `#1e1e1e` / `#cccccc`, Cursor `#06d700`. Daily-Driver-Ziel bleibt Grün auf Schwarz.

### Cursor

Schon da:
- Overlay für Block/Bar, Theme-Cursorfarbe, Blinken.
- Fokus-Rahmen am aktiven Pane.
- Blink hält Idle-Wake.

Fehlt:
- Unterline-Cursor und inaktive Hollow-Cursor fehlen.
- Blink vs. WT nicht gemessen.

## Größte Latenz-/Rendering-Risiken (Priorität)

1. **Feel-Gate nicht gemessen.** Code-Pfade existieren; WT-Vergleich für Latenz, Flood, Clipboard, Resize, Startzeit fehlt.
2. **UI-Thread Snapshot unter Pane-Mutex.** Render, Find und Reader serialisieren sich; Full-Grid-Clone pro Frame.
3. **Find und Snapshot doppelt.** Bei offenem Find wird das Grid erneut unter Lock gelesen.
4. **Zeilen-Widgets statt Zellen-Grid.** Jede sichtbare Zeile ist ein Rune-Knoten plus Cursor-/Selektions-Overlay.
5. **Defaults weichen vom Daily-Driver-Ziel ab.** Fenster 1100×720, Farben `#1e1e1e` / `#cccccc`.

## 8-Punkte-Feel-Test (Ist)

| # | Punkt | Ist |
| --- | --- | --- |
| 1 | Eingabe-Latenz | PTY-Wake und Control-Bytes sind verdrahtet. Key→Glyph gegen WT nicht gemessen. |
| 2 | Heavy Output | VTE + Wake + Revision. Mutex/Snapshot bleiben Engpass. Nicht gegen WT gemessen. Ctrl+C sendet `^C` ohne Selektion. |
| 3 | Auswahl/Clipboard | Drag/Wort/Zeile, copyOnSelect, Ctrl+C/V, Bracketed Paste. GUI-Feel nicht abgenommen. |
| 4 | Resize | Gemessene Zellbreite, idempotentes Resize, Split-Drag. Schnelles Ziehen nicht gemessen. |
| 5 | Tabs/Splits | Tastatur: Ctrl+Shift+T/W, Alt+Shift+D/V/C. Kein Richtungs-Schema (Phase 4). |
| 6 | Schrift/Icons | Familie/Fallback/Größe verdrahtet. Nerd-Font und Umlaute nicht visuell gegen WT geprüft. |
| 7 | Startzeit | Fenster 1100×720, PTY nach erstem Poll (`ensure_shells`). Nicht gegen WT gemessen. pwsh lädt volles Profil. |
| 8 | Gewohnheiten | Chrome schluckt Ctrl+L/G/P/Tab nicht. Shell bekommt Ctrl+L/G/P als Control-Bytes. Tab geht als `\t`. Palette bleibt Ctrl+Shift+P. |

## `rune check`

Repo-Pin ist `080b6271e3f0d3e15b2d7c0a718265217a6a8084`. Diese Revision patcht `naga`, `parley_engine`, `sctk-adwaita`, `wgpu-hal` und `winit` nicht mehr. `rune check --pins-only` und `scripts/check-rune-pins.ps1` prüfen denselben Stand.

## Was Phase 1 als Nächstes anfassen sollte

Kein Umbau in diesem Audit-Schritt. Reihenfolge nach Risiko:

1. 8-Punkte-Feel-Gate auf Windows gegen WT messen (Latenz, Flood, Clipboard, Resize, Start).
2. Snapshot/Mutex entkoppeln, falls Flood oder Echo hinter WT liegt.
3. Daily-Driver-Defaults: ~140×40, Start in `D:\repos`, Grün auf Schwarz, `copyOnSelect`.
4. Scrollbar-Drag und restliche Cursor-Formen, falls das Gate sie verlangt.
5. Phase 2 erst nach bestandenem Feel-Gate.
