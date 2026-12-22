# Audit Phase 1 — Feel & Rendering

Stand: 22.12.2026. Nur Bestandsaufnahme nach Phase 0. Kein Phase-1-Umbau in diesem Schritt.

Quellen: `crates/app/src/ui/grid.rs`, `crates/app/src/lib.rs`, `crates/term/src/hub.rs`, `crates/term/src/rows.rs`, `crates/session/src/settings.rs`.

Harte Regel bleibt: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell. Chrome öffnet die Palette nur mit Ctrl+Shift+P.

## Kurzfazit

Das MVP zeichnet ein sichtbares VTE-Grid, nimmt Tastatur an und resized Panes über Layout. Feel auf WT-Niveau fehlt: PTY-Output weckt die UI nicht, Scrollback/Auswahl/Cursor/Maus sind praktisch unverdrahtet, Schriftfamilie wird ignoriert. Die größten Risiken sind fehlende Reader→UI-Wakeups, Snapshot+Lock auf dem UI-Thread und Control-Chords, die nicht als Bytes in der PTY ankommen.

## Checkliste Phase 1

### Eingabe-Latenz (Key → Glyph)

Schon da:
- Fokussiertes Pane schreibt Keys per `handle.write` (`grid.rs` `handle_term_key`).
- Tab geht als `\t` an die Shell.
- Ctrl+C ohne Selektion sendet `^C`.

Fehlt:
- Messung Key→Glyph gegen WT.
- Reader-Thread ruft keinen `Waker`. `setup_state` weckt nur Git/OpenCode-`Latest`. Echo kann bis zum nächsten UI-Event oder Footer-Tick (`refreshMs`, Default 1500) liegen bleiben.
- `poll_state` vergleicht keine Pane-`revision`.
- `key_to_bytes` mappt `Key::Command(_)` nicht. Ctrl+L / Ctrl+G / Ctrl+P kommen als Rune-Command an und erzeugen leere Bytes — Chrome fängt sie nicht ab, die Shell sieht sie aber auch nicht. Das ist Feel-kritisch für PSReadLine, gehört aber in Phase 1/2, nicht in diesen Audit-Schritt als Umbau.

### Heavy Output

Schon da:
- Reader liest 64 KiB-Chunks und füttert `alacritty_terminal`.
- VTE parst ANSI; sichtbare Zeilen werden als Snapshot gehalten.

Fehlt / Risiko:
- Jeder View-Durchlauf ruft `handle.snapshot()`, das den Pane-Mutex nimmt und das sichtbare Grid klont.
- `extract_visible` baut pro Frame jede Zelle neu, trimmt Zeilen, keine Dirty-Rects.
- Find (`collect_hits`) snapshotet jedes Leaf erneut.
- Kein Backpressure außer Mutex: Heavy Output blockiert Render, Render blockiert den Reader.
- UI bleibt nur reaktiv, wenn Frames laufen; ohne PTY-Wake kann Flood erst verspätet sichtbar werden und Ctrl+C wirkt verzögert.

### Scrollback

Schon da:
- VTE `scrolling_history: 5_000` hardcoded in `hub.rs`.
- Settings-Feld `terminal.scrollback` und `terminal.scrollbar` existieren.

Fehlt:
- Settings-Werte werden beim Spawn nicht gelesen.
- `extract_visible` zeichnet nur `screen_lines`, keinen `display_offset`.
- Kein Mausrad, kein Shift+PageUp/Down-Scroll im Grid (PageUp/Down gehen als `\x1b[5~` / `\x1b[6~` an die Shell).
- Keine Scrollbar, keine Marks.

### Auswahl + Clipboard

Schon da:
- `State.selection_text` und Ctrl+C-Zweig, falls der Puffer gesetzt wäre.
- Ctrl+V gibt an Rune-Paste weiter (`on_paste` ist im Grid nicht verdrahtet).

Fehlt:
- `selection_text` wird nirgends gesetzt.
- Kein Drag, Doppelklick-Wort, Dreifachklick-Zeile, copyOnSelect, Rechtsklick-Menü, Paste ohne Formatierung.

### Resize

Schon da:
- `on_layout` rechnet cols/rows aus Pane-Pixeln und ruft `handle.resize`.
- VTE und ConPTY werden resized.
- Split-Ratio liegt im Baum, Darstellung über `grow`.

Fehlt / Risiko:
- Jedes Layout resized, auch wenn cols/rows gleich bleiben.
- Zellmaß ist `font_size * 0.6` / `1.3`, unabhängig von der echten Glyph-Breite — Resize und Hit-Testing drifteten.
- Kein Pane-Resize per Drag.
- Unklar, ob ConPTY-Reflow bei schnellem Ziehen flackert; nicht gemessen.

### Schrift

Schon da:
- Settings speichern `fontFamily`, `fontSize`, `fontFallback`.
- Appearance-UI editiert Familie und Größe.
- Grid nutzt `fontSize`.

Fehlt:
- Grid ignoriert `font_family` / `font_fallback`; `term_font` setzt nur Größe.
- Default ist IBM Plex Mono 14, nicht Consolas 11 / Lucida Console 10.
- Kein Nerd-Font-Fallback, keine Ligaturen, kein ClearType-Hinweis.
- Farben Default `#1e1e1e` / `#cccccc`, nicht WT `#06D700` / `#000000`.

### Cursor

Schon da:
- Snapshot enthält `cursor: Option<(row, col)>` wenn `SHOW_CURSOR`.

Fehlt:
- Overlay ist ein Stub (`let _ = (cy, cx)`).
- Kein Block/Bar, Blinken, Theme-Cursorfarbe.

## Größte Latenz-/Rendering-Risiken (Priorität)

1. **Kein PTY→UI-Wake.** Reader updated Snapshot/Revision, weckt aber nicht. Tippen und Heavy Output hängen an zufälligen Frames oder dem Footer-Intervall.
2. **UI-Thread Snapshot unter Pane-Mutex.** Render, Find und Reader serialisieren sich; 64-KiB-Flood plus Full-Grid-Clone pro Frame.
3. **Control-Chords ohne PTY-Bytes.** Ctrl+L/G/P sind ungebunden in Chrome, kommen aber nicht als `0x0c`/`0x07`/`0x10` an. PSReadLine-Gewohnheiten brechen, obwohl die harte Regel formal hält.
4. **Layout-Resize bei jedem Pass + geschätzte Zellbreite.** Unnötige ConPTY-Resizes, mögliche Reflow-Fehler.
5. **Zeilen-Widgets statt Zellen-Grid.** Jede sichtbare Zeile ist ein Rune-`text`/`rich`-Knoten; Cursor, Selektion und Scrollback fehlen als Overlay. Skaliert schlecht mit Pane-Zahl und Output.
6. **Find und Snapshot doppelt.** Bei offenem Find wird jedes Pane zweimal unter Lock gelesen.

## 8-Punkte-Feel-Test (Ist)

| # | Punkt | Ist |
| --- | --- | --- |
| 1 | Eingabe-Latenz | Nicht gemessen. Echo ohne PTY-Wake; Control-Chords ohne Bytes. |
| 2 | Heavy Output | VTE nimmt Flood an; UI-Wake und Mutex/Snapshot sind die Engstellen. Ctrl+C sendet `^C`. |
| 3 | Auswahl/Clipboard | Nicht vorhanden außer totem `selection_text`. Ctrl+V unverdrahtet im Grid. |
| 4 | Resize | Fenster/Layout resized. Kein Drag, Zellmaß geschätzt, Resize bei jedem Layout. |
| 5 | Tabs/Splits | Tastatur: Ctrl+Shift+T/W, Alt+Shift+D/V/C. Kein Richtungs-Schema (Phase 4). |
| 6 | Schrift/Icons | Größe ja, Familie/Fallback/Nerd-Font nein. Umlaute hängen an Rune-Text, nicht am Grid-Font. |
| 7 | Startzeit | Fenster 1100×720, PTY nach erstem Poll (`ensure_shells`). Nicht gegen WT gemessen. pwsh lädt volles Profil. |
| 8 | Gewohnheiten | Chrome schluckt Ctrl+L/G/P/Tab nicht (Regressionstest). Shell sieht Ctrl+L/G/P derzeit nicht als Control-Bytes. Tab geht als `\t`. |

## Phase-0-Hinweis zu `rune check`

Der lokale CLI-Stand `rune 0.0.1 (5829e585e00e)` ist neuer als der Repo-Pin `cfb58d28`. `rune check --pins-only` meldet deshalb fälschlich, die Patch-Crates seien weg. Der Pin `cfb58d28` patcht `naga`, `parley_engine`, `sctk-adwaita`, `wgpu-hal` und `winit` weiterhin. Nicht bumpen, nur weil ein neuerer CLI das sagt.

## Was Phase 1 als Nächstes anfassen sollte

Nicht in diesem Schritt bauen. Reihenfolge nach Risiko:

1. PTY-Wake + dirty Revision, Messung Key→Glyph.
2. Control-Bytes für Ctrl+Letter an die Shell, ohne neue Chrome-Bindings auf L/G/P/Tab.
3. Scrollback-Offset, Rad, Shift+Page, Scrollbar.
4. Selektion/Clipboard inkl. copyOnSelect.
5. Echtes Monospace-Grid, Cursor-Overlay, Font-Family/Fallback.
6. Stabiles Resize ohne Layout-Spam und Pane-Drag.
