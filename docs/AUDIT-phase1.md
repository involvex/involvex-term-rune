# Audit Phase 1 — Feel & Rendering

Stand: 25.12.2026. Feel-gap close-out für Fonts, PSReadLine-Tasten, Clipboard, Rechtsklick-Menü und Settings. Headless-Tests sind grün. Windows-GUI gegen Windows Terminal ist in diesem Schritt nicht erneut gemessen.

Quellen: `crates/app/src/ui/grid.rs`, `crates/app/src/lib.rs`, `crates/app/src/ui/settings.rs`, `crates/app/src/view.rs`, `crates/term/src/hub.rs`, `crates/term/src/rows.rs`, `crates/session/src/settings.rs`.

Harte Regel bleibt: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell. Chrome öffnet die Palette nur mit Ctrl+Shift+P.

## Kurzfazit

Das Grid weckt die UI bei PTY-Output, zeichnet Scrollback, Selektion, Cursor und Scrollbar, und schickt Ctrl+Letter als Control-Bytes. Default-Zellen folgen jetzt `settings.theme.fg` / `bg` statt festem Grau. PSReadLine-Bewegungstasten, Ctrl+Shift+C, Copy-on-select ohne hängende Selektion, das Pane-Menü und Live-Appearance sind verdrahtet. Feel auf WT-Niveau ist trotzdem nicht abgenommen: Key→Glyph, Flood, Resize und Startzeit bleiben Messpunkte. Snapshot bleibt ein Full-Grid-Clone unter Pane-Mutex. Default-Fenster ist 1100×720.

## Checkliste Phase 1

### Eingabe-Latenz (Key → Glyph)

Schon da:
- Fokussiertes Pane schreibt Keys per `handle.write` (`grid.rs` `handle_term_key`).
- Tab geht als `\t` an die Shell. Shift+Tab geht als `\x1b[Z`.
- Ctrl+C ohne Selektion sendet `^C`. Mit Selektion kopiert Ctrl+C und löscht die Auswahl.
- Ctrl+Shift+C kopiert immer, auch ohne sichtbare Selektion.
- `key_to_bytes` mappt Ctrl+Letter auf `ch & 0x1f`. Tests: Ctrl+L `0x0c`, Ctrl+G `0x07`, Ctrl+P `0x10`.
- Ctrl+Pfeil / Shift / Alt als xterm CSI (`ESC [ 1 ; 5 D` und Freunde). Ctrl+Backspace als `0x08`. F1–F12. `TermMode::APP_CURSOR` für unmodifizierte Pfeile.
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
- `extract_visible_with_theme` baut sichtbare Zeilen neu; keine Dirty-Rects.
- Find (`collect_hits`) snapshotet Treffer-Panes erneut.
- Kein Backpressure außer Mutex: Heavy Output und Render serialisieren sich.
- Nicht gegen WT unter Flood gemessen.

### Scrollback

Schon da:
- `ensure_shells` setzt `hub.set_scrollback` aus `terminal.scrollback`. Settings kann die Zeilenzahl ändern (Save).
- `extract_visible_with_theme` berücksichtigt `display_offset`.
- Mausrad, Shift+PageUp/Down und Scrollbar-Thumb sind verdrahtet.
- Tippen und Schreiben scrollen zurück auf den Live-Screen.

Fehlt:
- Scrollbar ist ein Overlay ohne Drag.
- Keine Marks / Jump-to-mark.

### Auswahl + Clipboard

Schon da:
- Drag-Selektion, Doppelklick-Wort, Dreifachklick-Zeile.
- `copyOnSelect` (Default an) kopiert bei Drag-Ende und löscht die Selektion, damit das nächste Ctrl+C unterbricht.
- Ctrl+C kopiert Selektion, sonst Interrupt. Ctrl+Shift+C kopiert immer.
- Grid-`on_paste` und Root-`on_paste` schreiben in das fokussierte Pane, inkl. Bracketed Paste. Rechtsklick-Paste nutzt `tx.request_paste()`.
- Rechtsklick öffnet Copy / Paste / Select all / Clear buffer / Split / Close. Shift+Rechtsklick kopiert bei Selektion, sonst Paste.
- Escape, Klick außerhalb und Pane-Press schließen das Menü. Menüzeilen sind gepolstert.
- Copy überspringt Wide-Char-Spacer.

Fehlt:
- Windows-Clipboard-Feel nicht gegen WT / Electron abgenommen.
- Clipboard-Ring bleibt Later.
- Pfad Open / Reveal (OSC 8) bleibt Phase 2.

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
- Grid nutzt `fontFamily`, `fontFallback`, `fontSize`, Ligatur-Flag. CSS-Stacks mit Anführungszeichen bleiben erhalten.
- Default-Zellen nehmen Theme-fg; Test `default_cells_follow_theme_fg` für `#07f217`.
- Zellbreite folgt der geshapten Advance. Font-Stack-Test deckt Cascadia / Nerd Font und Umlaute bei Größe 15 ab (Shape, nicht ClearType).
- Appearance in Settings gilt live (gültiges Hex, Familie, Fallback, Größe).

Fehlt:
- Nerd-Font-Icons und ClearType nicht visuell gegen WT geprüft.

### Cursor

Schon da:
- Overlay für Block/Bar, Theme-Cursorfarbe, Blinken. Settings schaltet Stil und Blink.
- Fokus-Rahmen am aktiven Pane.
- Blink hält Idle-Wake.

Fehlt:
- Unterline-Cursor und inaktive Hollow-Cursor fehlen.
- Blink vs. WT nicht gemessen.

### Settings

Schon da:
- Live-Apply für Appearance. Fallback, copyOnSelect, Cursor, Scrollback sind editierbar.
- `confirm_close` öffnet einen Dialog vor dem Tab-Close.
- CPU-/Memory-Schalter sind aus dem Dialog, bis der Footer sie sampeln kann.
- Unbekannte Electron-Keys bleiben beim Schreiben erhalten.

Fehlt:
- Volle Electron-Parität, Hotkey-Recorder, Theme-Presets (Phase 3).

## Größte Latenz-/Rendering-Risiken (Priorität)

1. **Feel-Gate nicht gemessen.** Die fünf gemeldeten Lücken haben Code. WT-Vergleich für Latenz, Flood, Clipboard, Resize, Startzeit und die fünf Feel-Punkte fehlt noch in der GUI.
2. **UI-Thread Snapshot unter Pane-Mutex.** Render, Find und Reader serialisieren sich; Full-Grid-Clone pro Frame.
3. **Find und Snapshot doppelt.** Bei offenem Find wird das Grid erneut unter Lock gelesen.
4. **Zeilen-Widgets statt Zellen-Grid.** Jede sichtbare Zeile ist ein Rune-Knoten plus Cursor-/Selektions-Overlay.
5. **Defaults weichen vom Daily-Driver-Ziel ab.** Fenster 1100×720. Theme-Defaults der App bleiben `#1e1e1e` / `#cccccc`; eine bestehende `settings.json` mit Grün auf Schwarz erreicht jetzt das Grid.

## 8-Punkte-Feel-Test (Ist)

| # | Punkt | Ist |
| --- | --- | --- |
| 1 | Eingabe-Latenz | PTY-Wake, Control-Bytes und PSReadLine-CSI sind verdrahtet. Key→Glyph gegen WT nicht gemessen. |
| 2 | Heavy Output | VTE + Wake + Revision. Mutex/Snapshot bleiben Engpass. Nicht gegen WT gemessen. Ctrl+C sendet `^C` ohne Selektion. |
| 3 | Auswahl/Clipboard | Drag/Wort/Zeile, copyOnSelect mit Clear, Ctrl+C/V, Ctrl+Shift+C, Bracketed Paste, Pane-Menü. GUI-Feel nicht abgenommen. |
| 4 | Resize | Gemessene Zellbreite, idempotentes Resize, Split-Drag. Schnelles Ziehen nicht gemessen. |
| 5 | Tabs/Splits | Tastatur: Ctrl+Shift+T/W, Alt+Shift+D/V/C. Menü kann Split/Close. Kein Richtungs-Schema (Phase 4). Confirm-Close ist verdrahtet. |
| 6 | Schrift/Icons | Theme-fg/bg, Familie/Fallback/Größe, Live-Apply. Nerd-Font und Umlaute nicht visuell gegen WT geprüft. |
| 7 | Startzeit | Fenster 1100×720, PTY nach erstem Poll (`ensure_shells`). Nicht gegen WT gemessen. pwsh lädt volles Profil. |
| 8 | Gewohnheiten | Chrome schluckt Ctrl+L/G/P/Tab nicht. Shell bekommt Ctrl+L/G/P als Control-Bytes. Tab geht als `\t`. Palette bleibt Ctrl+Shift+P. Ctrl+Pfeil und Ctrl+Backspace sind kodiert. GUI-Feel nicht abgenommen. |

## Fünf gemeldete Feel-Lücken (Code)

| Lücke | Code | GUI |
| --- | --- | --- |
| Fonts / Theme | Default-Zellen folgen Settings-fg/bg; CSS-Font-Stack; Live-Apply | Cascadia 15, `#07f217`, Nerd-Fallback visuell prüfen |
| PSReadLine-Habits | CSI, F-Keys, Ctrl+Backspace, APP_CURSOR; Ctrl+L/G/P/Tab bleiben Shell | Ctrl+Pfeil, Wortlöschen, Prediction |
| Clipboard | Ctrl+Shift+C; copy-on-select räumt Selektion; ein Paste-Pfad | Copy/Paste gegen WT |
| Rechtsklick-Menü | Copy/Paste/Select all/Clear/Split/Close, Shift+Rechtsklick, Dismiss, Padding | Klickbarkeit und Dismiss |
| Settings | Live-Appearance, Fallback/copy/cursor/scrollback, confirm-close | Dialog gegen Runtime |

## `rune check`

Repo-Pin ist `080b6271e3f0d3e15b2d7c0a718265217a6a8084`. Diese Revision patcht `naga`, `parley_engine`, `sctk-adwaita`, `wgpu-hal` und `winit` nicht mehr. `rune check --pins-only` und `scripts/check-rune-pins.ps1` prüfen denselben Stand.

Headless in diesem Schritt: `cargo test -p term -p session -p app --locked` und `cargo clippy --workspace --locked -- -D warnings`.

## Was Phase 1 als Nächstes anfassen sollte

Kein weiterer Feel-Umbau, bevor die GUI die fünf Punkte bestätigt. Reihenfolge:

1. Die fünf gemeldeten Punkte in der Windows-GUI gegen WT / Electron prüfen (Fonts, Ctrl+L/G/P/Tab plus Ctrl+Pfeil, Copy-Paste, Rechtsklick, Settings).
2. Die vier nicht gemeldeten Gate-Punkte messen (Latenz, Flood, Resize, Start).
3. Snapshot/Mutex entkoppeln, falls Flood oder Echo hinter WT liegt.
4. Daily-Driver-Defaults: ~140×40, Start in `D:\repos`, Grün auf Schwarz, `copyOnSelect` — nur für frische Installs; bestehende `settings.json` bleibt.
5. Scrollbar-Drag und restliche Cursor-Formen, falls das Gate sie verlangt.
6. Phase 2 erst nach bestandenem Feel-Gate.
