# Audit Phase 1 — Feel & Rendering

Stand: 26.12.2026. Windows-GUI gegen Windows Terminal auf einer 1024×768-Maschine gemessen, danach die bestätigten Feel-Fehler behoben und erneut geprüft. Headless-Tests sind grün.

Quellen: `crates/app/src/ui/grid.rs`, `crates/app/src/lib.rs`, `crates/app/src/ui/settings.rs`, `crates/app/src/view.rs`, `crates/term/src/hub.rs`, `crates/term/src/rows.rs`, `crates/term/src/profiles.rs`, `crates/session/src/settings.rs`.

Harte Regel bleibt: Ctrl+L, Ctrl+G, Ctrl+P und Tab gehören der Shell. Chrome öffnet die Palette nur mit Ctrl+Shift+P.

## Kurzfazit

Das 8-Punkte-Feel-Gate ist auf dieser Windows-GUI gegen Windows Terminal gelaufen. Key→Glyph und ein 2000-Zeilen-Flood waren nach Augenmaß vergleichbar. Bestätigte Fehler sind behoben: neue Tabs/Splits bekamen keinen Shell, weil ein kaputter `pwsh`-Alias als verfügbar galt; Clear buffer ließ den Prompt weg oder führte die aktuelle Zeile aus; der Footer fror CPU/MEM ein; die Scrollbar war nicht ziehbar; der unfokussierte Block-Cursor fehlte; das Startfenster ragte über die Arbeitsfläche; das Pane-Menü schnitt in kurzen Bereichen ab.

Rest: Clear buffer lässt die abgebrochene Zeile plus `^C` stehen und setzt den Prompt darunter. Key→Glyph ist nicht instrumentiert, nur gegen Windows Terminal beobachtet. Snapshot/Mutex-Entkopplung landete später: PTY/SSH-Ausgabe markiert das Grid dirty, und `snapshot()` published ein `Arc` statt den sichtbaren Grid unter dem Pane-Mutex bei jedem Chunk neu zu extrahieren.

## Checkliste Phase 1

### Eingabe-Latenz (Key → Glyph)

Schon da:
- Fokussiertes Pane schreibt Keys per `handle.write` (`grid.rs` `handle_term_key`).
- Tab geht als `\t` an die Shell. Shift+Tab geht als `\x1b[Z`.
- Ctrl+C ohne Selektion sendet `^C`. Mit Selektion kopiert Ctrl+C und löscht die Auswahl.
- Ctrl+Shift+C kopiert die aktuelle Selektion. Copy-on-select kopiert beim Loslassen und löscht die Selektion, damit das nächste Ctrl+C unterbricht.
- `key_to_bytes` mappt Ctrl+Letter auf `ch & 0x1f`.
- Reader setzt `TermHub`-Waker. `poll_state` vergleicht `revision_signature`.
- Cursor-Blink armiert `Tx::wake_after`.

Gemessen 26.12.2026:
- `feelgate-abc123` erschien in Involvex Term und Windows Terminal ohne sichtbaren Unterschied.
- Keine Instrumentierung Key→Glyph.

### Heavy Output

Schon da:
- Reader liest 64 KiB-Chunks und füttert `alacritty_terminal`.
- PTY-Wake plus Revision verhindern, dass Flood bis zum Footer-Tick liegen bleibt.
- `hub` Tests: `heavy_output_stays_readable`, `key_echo_updates_snapshot`.

Gemessen:
- `1..2000` und `1..4000` blieben lesbar; Ctrl+C stoppte einen langen Flood.
- Windows Terminal war nach Augenmaß nicht klar schneller. Mutex/Snapshot deshalb damals nicht umgebaut; die Entkopplung folgte später als `Arc`-Publish plus Dirty-Coalesce.

### Scrollback

Schon da:
- Scrollback aus `terminal.scrollback`, Mausrad, Shift+PageUp/Down.
- Scrollbar-Thumb ist ziehbar und setzt `display_offset`. Nachziehen von `1..800` zeigte Zeilen um 442–454.

### Auswahl + Clipboard

Schon da:
- Drag-Selektion mit sichtbarem Highlight während des Ziehens, Doppelklick-Wort, Dreifachklick-Zeile.
- Copy-on-select, Ctrl+C / Ctrl+Shift+C / Ctrl+V, Bracketed Paste, Pane-Menü.
- Rechtsklick-Menü bleibt innerhalb des Panes, inklusive Close pane am unteren Rand.

### Resize

Schon da:
- Gemessene Zellbreite, idempotentes Resize, Split-Drag.
- Schnelles Ziehen der linken Kante reflowte ohne sichtbaren Layoutbruch.
- Startfenster wird auf die primäre Arbeitsfläche gelegt und begrenzt.

### Schrift

Schon da:
- Frische Installs: `#06D700` auf `#000000`, Cascadia-Stack, Live-Apply.
- Bestehende `settings.json` bleibt unverändert.
- Startverzeichnis frischer Windows-Installs ist `D:\repos`; fehlt der Pfad, fällt der Spawn auf das Home-Verzeichnis zurück.

### Cursor

Schon da:
- Block/Bar/Underline, Theme-Farbe, Blinken.
- Unfokussierter Block-Cursor ist ein hohler Rahmen.

### Settings

Schon da:
- Acht Tabs, Live-Apply, kein Save.
- Default-Fenster wird an die Arbeitsfläche angepasst, gespeicherte Größe bleibt in `settings.json`.

## 8-Punkte-Feel-Test (Ist, 26.12.2026)

| # | Punkt | Ist |
| --- | --- | --- |
| 1 | Eingabe-Latenz | `feelgate-abc123` gegen Windows Terminal ohne sichtbaren Unterschied. Nicht instrumentiert. |
| 2 | Heavy Output | Flood lesbar, Ctrl+C stoppt. Nicht klar hinter Windows Terminal. |
| 3 | Auswahl/Clipboard | Highlight beim Ziehen, Wort/Zeile, Copy-on-select, Paste. Ctrl+C ohne Selektion unterbricht. |
| 4 | Resize | Schnelles Ziehen reflowte; Split-Divider ziehbar. |
| 5 | Tabs/Splits | Neue Tabs und Splits starten eine Shell. Kaputter `pwsh`-Alias fällt auf Windows PowerShell zurück. |
| 6 | Schrift/Icons | Frische Defaults grün auf schwarz. Chevron-Icon in Titelleiste und Taskleiste. Jump-List einer frischen Exe-Kopie: `Involvex Term`. |
| 7 | Startzeit | Fenster und Prompt waren nach dem Start bedienbar. Fenster 1024×728 auf der Arbeitsfläche dieser Maschine. |
| 8 | Gewohnheiten | Ctrl+P zeigte `^P`, Tab vervollständigte, Ctrl+L/G/P und Tab bleiben bei der Shell. Palette Ctrl+Shift+P. Settings Ctrl+,. |

## Behobene GUI-Fehler

| Fehler | Fix |
| --- | --- |
| Neue Tabs/Splits zeigten `(no shell)`, wenn `WindowsApps\pwsh.exe` ein nicht startbarer Alias war | `TermHub::spawn` fällt nur für das `pwsh`-Profil auf `powershell` / `cmd` zurück |
| Clear buffer ließ den Prompt weg oder führte die aktuelle Zeile aus | VTE leeren; `^C` nur wenn die letzte Zeile wie ein Prompt aussieht; kein Ctrl+L |
| Footer CPU/MEM blieb auf dem ersten Sample | Periodischer Status-Refresh umgeht `Latest::request_if_changed` |
| Scrollbar-Thumb nicht ziehbar | Track mit Drag setzt `scroll_to_offset` |
| Unfokussierter Block-Cursor unsichtbar | Hohler Rahmen |
| Startfenster größer als die Arbeitsfläche | `set_window_frame` auf die primäre Work-Area |
| Pane-Menü schnitt am unteren Rand ab | Menüposition an Pane-Größe klemmen |
| Frische Defaults wichen vom Daily-Driver-Ziel ab | `#000000` / `#06D700`, Start `D:\repos`, Copy-on-select an; bestehende Dateien unangetastet |

## `rune check`

Repo-Pin bleibt `080b6271e3f0d3e15b2d7c0a718265217a6a8084`.

Headless: `cargo test -p term -p session -p app --locked` und `cargo clippy --workspace --locked -- -D warnings`.

## Nächster Schritt

Phase 2 kann beginnen. Snapshot/Mutex nur anfassen, wenn ein späterer Flood oder Echo hinter Windows Terminal liegt. Clear-buffer-Echo (`^C` auf der alten Zeile) ist kosmetisch.
