//! Visible grid snapshot extracted from alacritty_terminal.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AColor, NamedColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb8 {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_srgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }
}

/// SGR attributes carried on a color run. Inverse and dim are resolved into
/// `fg` / `bg` at extract time; bold, italic, underline, and strikethrough
/// stay on the run so the renderer can paint them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellAttrs {
    pub bold: bool,
    pub italic: bool,
    pub dim: bool,
    pub inverse: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorRun {
    pub start: usize,
    pub end: usize,
    pub fg: Rgb8,
    pub bg: Option<Rgb8>,
    pub attrs: CellAttrs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleRow {
    pub text: String,
    pub runs: Vec<ColorRun>,
    /// Wide-character spacer columns. The placeholder is a space so column index
    /// stays equal to the grid column; the renderer skips painting it.
    pub spacers: Vec<bool>,
}

/// Inclusive cell selection in viewport coordinates (row 0 is the top visible line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewSelection {
    pub start_row: usize,
    pub start_col: usize,
    pub end_row: usize,
    pub end_col: usize,
}

#[derive(Debug, Clone)]
pub struct VisibleSnapshot {
    pub cols: usize,
    pub rows: usize,
    pub lines: Vec<VisibleRow>,
    pub cursor: Option<(usize, usize)>,
    pub revision: u64,
    pub display_offset: usize,
    pub history_size: usize,
    pub selection: Option<ViewSelection>,
}

#[derive(Debug, Clone, Copy)]
pub struct TermGeom {
    pub cols: usize,
    pub rows: usize,
}

impl TermGeom {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols: cols.max(1),
            rows: rows.max(1),
        }
    }
}

impl Dimensions for TermGeom {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

pub const DEFAULT_FG: Rgb8 = Rgb8::new(0x06, 0xd7, 0x00);
pub const DEFAULT_BG: Rgb8 = Rgb8::new(0x00, 0x00, 0x00);

/// Default cell colors from settings theme. ANSI named/indexed colors stay on the xterm palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    pub fg: Rgb8,
    pub bg: Rgb8,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
        }
    }
}

impl ThemeColors {
    pub fn from_hex(fg: &str, bg: &str) -> Self {
        Self {
            fg: parse_hex_rgb(fg).unwrap_or(DEFAULT_FG),
            bg: parse_hex_rgb(bg).unwrap_or(DEFAULT_BG),
        }
    }
}

pub fn parse_hex_rgb(s: &str) -> Option<Rgb8> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(Rgb8::new(
        ((n >> 16) & 0xff) as u8,
        ((n >> 8) & 0xff) as u8,
        (n & 0xff) as u8,
    ))
}

fn named_rgb(named: NamedColor, theme: ThemeColors) -> Rgb8 {
    match named {
        NamedColor::Black => Rgb8::new(0x00, 0x00, 0x00),
        NamedColor::Red => Rgb8::new(0xcd, 0x31, 0x31),
        NamedColor::Green => Rgb8::new(0x0d, 0xbc, 0x79),
        NamedColor::Yellow => Rgb8::new(0xe5, 0xe5, 0x10),
        NamedColor::Blue => Rgb8::new(0x24, 0x72, 0xc8),
        NamedColor::Magenta => Rgb8::new(0xbc, 0x3f, 0xbc),
        NamedColor::Cyan => Rgb8::new(0x11, 0xa8, 0xcd),
        NamedColor::White => Rgb8::new(0xe5, 0xe5, 0xe5),
        NamedColor::BrightBlack => Rgb8::new(0x66, 0x66, 0x66),
        NamedColor::BrightRed => Rgb8::new(0xf1, 0x4c, 0x4c),
        NamedColor::BrightGreen => Rgb8::new(0x23, 0xd1, 0x8b),
        NamedColor::BrightYellow => Rgb8::new(0xf5, 0xf5, 0x43),
        NamedColor::BrightBlue => Rgb8::new(0x3b, 0x8e, 0xea),
        NamedColor::BrightMagenta => Rgb8::new(0xd6, 0x70, 0xd6),
        NamedColor::BrightCyan => Rgb8::new(0x29, 0xb8, 0xdb),
        NamedColor::BrightWhite => Rgb8::new(0xe5, 0xe5, 0xe5),
        NamedColor::Foreground => theme.fg,
        NamedColor::Background => theme.bg,
        NamedColor::Cursor => theme.fg,
        _ => theme.fg,
    }
}

fn resolve_color(c: AColor, cell_fg: bool, theme: ThemeColors) -> Rgb8 {
    let fallback = if cell_fg { theme.fg } else { theme.bg };
    match c {
        AColor::Named(n) => named_rgb(n, theme),
        AColor::Spec(rgb) => Rgb8::new(rgb.r, rgb.g, rgb.b),
        AColor::Indexed(i) => indexed_rgb(i, theme).unwrap_or(fallback),
    }
}

fn cell_attrs(flags: Flags) -> CellAttrs {
    CellAttrs {
        bold: flags.intersects(Flags::BOLD),
        italic: flags.intersects(Flags::ITALIC),
        dim: flags.intersects(Flags::DIM),
        inverse: flags.intersects(Flags::INVERSE),
        underline: flags.intersects(
            Flags::UNDERLINE
                | Flags::DOUBLE_UNDERLINE
                | Flags::UNDERCURL
                | Flags::DOTTED_UNDERLINE
                | Flags::DASHED_UNDERLINE,
        ),
        strikethrough: flags.intersects(Flags::STRIKEOUT),
    }
}

fn dim_rgb(color: Rgb8, toward: Rgb8) -> Rgb8 {
    let mix = |c: u8, t: u8| ((u16::from(c) * 2 + u16::from(t)) / 3) as u8;
    Rgb8::new(
        mix(color.r, toward.r),
        mix(color.g, toward.g),
        mix(color.b, toward.b),
    )
}

/// Resolve inverse/dim into concrete colors. Default background stays `None`
/// so the pane fill can paint the theme background unless inverse needs a fill.
fn resolve_cell_colors(
    mut fg: Rgb8,
    mut bg: Option<Rgb8>,
    attrs: CellAttrs,
    theme: ThemeColors,
) -> (Rgb8, Option<Rgb8>) {
    if attrs.inverse {
        let filled = bg.unwrap_or(theme.bg);
        bg = Some(fg);
        fg = filled;
    }
    if attrs.dim {
        fg = dim_rgb(fg, bg.unwrap_or(theme.bg));
    }
    (fg, bg)
}

fn indexed_rgb(i: u8, theme: ThemeColors) -> Option<Rgb8> {
    if i < 16 {
        let named = match i {
            0 => NamedColor::Black,
            1 => NamedColor::Red,
            2 => NamedColor::Green,
            3 => NamedColor::Yellow,
            4 => NamedColor::Blue,
            5 => NamedColor::Magenta,
            6 => NamedColor::Cyan,
            7 => NamedColor::White,
            8 => NamedColor::BrightBlack,
            9 => NamedColor::BrightRed,
            10 => NamedColor::BrightGreen,
            11 => NamedColor::BrightYellow,
            12 => NamedColor::BrightBlue,
            13 => NamedColor::BrightMagenta,
            14 => NamedColor::BrightCyan,
            _ => NamedColor::BrightWhite,
        };
        return Some(named_rgb(named, theme));
    }
    if (16..232).contains(&i) {
        let n = i - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let ramp = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
        return Some(Rgb8::new(ramp(r), ramp(g), ramp(b)));
    }
    if (232..=255).contains(&i) {
        let v = 8 + 10 * (i - 232);
        return Some(Rgb8::new(v, v, v));
    }
    None
}

pub fn extract_visible<T>(term: &Term<T>, revision: u64) -> VisibleSnapshot {
    extract_visible_with_theme(term, revision, ThemeColors::default())
}

pub fn extract_visible_with_theme<T>(
    term: &Term<T>,
    revision: u64,
    theme: ThemeColors,
) -> VisibleSnapshot {
    let cols = term.columns();
    let rows = term.screen_lines();
    let mut lines = Vec::with_capacity(rows);

    let grid = term.grid();
    for row_i in 0..rows {
        let display_offset = grid.display_offset();
        let line_idx = Line(row_i as i32 - display_offset as i32);
        let mut text = String::with_capacity(cols);
        let mut spacers = Vec::with_capacity(cols);
        let mut runs: Vec<ColorRun> = Vec::new();
        let mut run_start = 0usize;
        let mut run_fg = theme.fg;
        let mut run_bg: Option<Rgb8> = None;
        let mut run_attrs = CellAttrs::default();

        for col in 0..cols {
            let cell = &grid[Point::new(line_idx, Column(col))];
            let flags = cell.flags;
            let spacer = flags.intersects(
                Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER,
            ) || cell.c == '\0';
            let ch = if spacer { ' ' } else { cell.c };
            spacers.push(spacer);
            text.push(ch);

            let attrs = cell_attrs(flags);
            let raw_fg = resolve_color(cell.fg, true, theme);
            let raw_bg = {
                let b = resolve_color(cell.bg, false, theme);
                if b == theme.bg { None } else { Some(b) }
            };
            let (fg, bg) = resolve_cell_colors(raw_fg, raw_bg, attrs, theme);

            if col == 0 {
                run_fg = fg;
                run_bg = bg;
                run_attrs = attrs;
                run_start = 0;
            } else if fg != run_fg || bg != run_bg || attrs != run_attrs {
                runs.push(ColorRun {
                    start: run_start,
                    end: col,
                    fg: run_fg,
                    bg: run_bg,
                    attrs: run_attrs,
                });
                run_start = col;
                run_fg = fg;
                run_bg = bg;
                run_attrs = attrs;
            }
        }
        runs.push(ColorRun {
            start: run_start,
            end: cols,
            fg: run_fg,
            bg: run_bg,
            attrs: run_attrs,
        });

        // Trim trailing spaces from text for LiveText equality, keep full runs for layout.
        let trimmed = text.trim_end();
        let keep = trimmed.chars().count();
        spacers.truncate(keep);
        lines.push(VisibleRow {
            text: trimmed.to_string(),
            runs,
            spacers,
        });
    }

    let display_offset = term.grid().display_offset();
    let history_size = term.history_size();
    let cursor = if term.mode().contains(TermMode::SHOW_CURSOR) {
        let c = term.grid().cursor.point;
        let view_row = c.line.0 + display_offset as i32;
        if view_row >= 0 && (view_row as usize) < rows {
            Some((view_row as usize, c.column.0))
        } else {
            None
        }
    } else {
        None
    };

    VisibleSnapshot {
        cols,
        rows,
        lines,
        cursor,
        revision,
        display_offset,
        history_size,
        selection: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    #[test]
    fn extracts_plain_text() {
        let geom = TermGeom::new(20, 5);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"hi\r\n");
        let snap = extract_visible(&term, 1);
        assert_eq!(snap.rows, 5);
        assert!(
            snap.lines[0].text.starts_with("hi"),
            "{:?}",
            snap.lines[0].text
        );
    }

    #[test]
    fn default_cells_follow_theme_fg() {
        let geom = TermGeom::new(8, 2);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"A");
        let theme = ThemeColors::from_hex("#07f217", "#000000");
        let snap = extract_visible_with_theme(&term, 1, theme);
        let run = snap.lines[0]
            .runs
            .iter()
            .find(|r| r.start == 0)
            .expect("first run");
        assert_eq!(run.fg, Rgb8::new(0x07, 0xf2, 0x17));
        assert_ne!(
            run.fg, DEFAULT_FG,
            "theme fg must replace the default cell color"
        );
        assert!(
            snap.lines[0].runs.iter().all(|r| r.bg.is_none()),
            "default background should stay unset so the pane fill can paint theme bg"
        );
    }

    #[test]
    fn wide_char_marks_the_spacer_column() {
        let geom = TermGeom::new(12, 2);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, "A😀B".as_bytes());
        let snap = extract_visible(&term, 1);
        let line = &snap.lines[0];
        assert!(
            line.text.starts_with("A😀"),
            "wide glyph missing: {:?}",
            line.text
        );
        let emoji_col = line.text.chars().position(|c| c == '😀').expect("emoji");
        assert!(
            line.spacers.get(emoji_col + 1).copied().unwrap_or(false),
            "spacer column not marked: {:?}",
            line.spacers
        );
        let b_col = line.text.chars().position(|c| c == 'B').expect("B");
        assert_eq!(b_col, emoji_col + 2, "B should stay on its grid column");
    }

    #[test]
    fn scrollback_shows_history_lines() {
        let geom = TermGeom::new(8, 2);
        let mut term = Term::new(
            Config {
                scrolling_history: 20,
                ..Config::default()
            },
            &geom,
            VoidListener,
        );
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"one\r\ntwo\r\nthree\r\n");
        term.scroll_display(alacritty_terminal::grid::Scroll::Delta(1));
        let snap = extract_visible(&term, 2);
        assert!(snap.display_offset >= 1, "offset {}", snap.display_offset);
        assert!(
            snap.lines
                .iter()
                .any(|l| l.text.contains("one") || l.text.contains("two")),
            "{:?}",
            snap.lines
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
        );
    }

    fn first_run(snap: &VisibleSnapshot) -> &ColorRun {
        snap.lines[0]
            .runs
            .iter()
            .find(|r| r.start == 0)
            .expect("first run")
    }

    fn feed(bytes: &[u8]) -> VisibleSnapshot {
        let geom = TermGeom::new(16, 2);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, bytes);
        extract_visible(&term, 1)
    }

    #[test]
    fn plain_cells_keep_default_attrs() {
        let snap = feed(b"A");
        let run = first_run(&snap);
        assert_eq!(run.attrs, CellAttrs::default());
        assert_eq!(run.fg, DEFAULT_FG);
        assert!(run.bg.is_none());
    }

    #[test]
    fn sgr_bold_italic_underline_and_strike_split_runs() {
        let snap = feed(b"\x1b[1mB\x1b[0m\x1b[3mI\x1b[0m\x1b[4mU\x1b[0m\x1b[9mS\x1b[0m");
        let line = &snap.lines[0];
        let bold = line.runs.iter().find(|r| r.attrs.bold).expect("bold run");
        let italic = line
            .runs
            .iter()
            .find(|r| r.attrs.italic)
            .expect("italic run");
        let under = line
            .runs
            .iter()
            .find(|r| r.attrs.underline)
            .expect("underline run");
        let strike = line
            .runs
            .iter()
            .find(|r| r.attrs.strikethrough)
            .expect("strike run");
        assert!(!bold.attrs.italic && !italic.attrs.bold);
        assert!(under.attrs.underline);
        assert!(strike.attrs.strikethrough);
        assert!(line.text.starts_with("BIUS"), "{:?}", line.text);
    }

    #[test]
    fn inverse_swaps_fg_and_bg() {
        let theme = ThemeColors::from_hex("#06D700", "#000000");
        let geom = TermGeom::new(8, 2);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"\x1b[7mX");
        let snap = extract_visible_with_theme(&term, 1, theme);
        let run = first_run(&snap);
        assert!(run.attrs.inverse);
        assert_eq!(run.fg, theme.bg);
        assert_eq!(run.bg, Some(theme.fg));
    }

    #[test]
    fn dim_blends_fg_toward_bg() {
        let theme = ThemeColors::from_hex("#06D700", "#000000");
        let geom = TermGeom::new(8, 2);
        let mut term = Term::new(Config::default(), &geom, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"\x1b[2mD");
        let snap = extract_visible_with_theme(&term, 1, theme);
        let run = first_run(&snap);
        assert!(run.attrs.dim);
        assert_ne!(run.fg, theme.fg, "dim must darken the foreground");
        assert!(run.bg.is_none());
        assert_eq!(run.fg, dim_rgb(theme.fg, theme.bg));
    }
}
