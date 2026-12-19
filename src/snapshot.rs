//! `--snapshot WxH`: one frame, rendered into a `Buffer` and written as plain
//! text, ANSI colour, or SVG. No terminal is touched.

use std::{
    fmt::Write as _,
    io::{self, Write},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier},
};

use crate::{
    app::{self, App, draw},
    cli::{Config, OutFile, Size, SnapshotFormat},
    demo,
    model::runner::poll_once,
    ui::theme::{Depth, FLARE, Theme},
};

/// Renders one frame of live data (polled twice, one interval apart, so rates
/// exist) or of the demo (with two minutes of history) and writes it.
pub fn run(config: &Config, size: Size, out: Option<&OutFile>) -> ExitCode {
    let mut parts = app::assemble(config);
    if config.demo.is_some() {
        let end = Instant::now() + Duration::from_secs(121);
        demo::backfill(&mut parts.sources, &mut parts.store, end, 121);
        parts.store.advance(end);
    } else {
        for round in 0..2 {
            if round > 0 {
                thread::sleep(config.interval);
            }
            for source in &mut parts.sources {
                parts.store.ingest(poll_once(source.as_mut()));
            }
        }
        parts.store.advance(Instant::now());
    }
    let format = out.map_or(SnapshotFormat::Text, |o| o.format);
    let depth = match format {
        SnapshotFormat::Text => Depth::Mono,
        SnapshotFormat::Ansi | SnapshotFormat::Svg => {
            app::forced_depth(config.color).unwrap_or(Depth::TrueColor)
        }
    };
    let theme = Theme::resolve(&FLARE, depth, app::look(config.theme));
    let app = App::new(config, theme, app::local_time, parts.store, parts.panels);
    let buf = render(&app, size);
    let text = match format {
        SnapshotFormat::Text => to_text(&buf),
        SnapshotFormat::Ansi => to_ansi(&buf),
        SnapshotFormat::Svg => to_svg(&buf),
    };
    let written = match out {
        Some(out) => std::fs::write(&out.path, text),
        None => io::stdout().lock().write_all(text.as_bytes()),
    };
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let target = out.map_or_else(|| "stdout".to_owned(), |o| o.path.display().to_string());
            let _ = writeln!(io::stderr(), "flare-top: cannot write {target}: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Draws `app` into a buffer of `size`.
pub fn render(app: &App, size: Size) -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, size.width, size.height));
    draw::render(app, buf.area, &mut buf);
    buf
}

/// The frame as text, one line per row, trailing spaces removed.
pub fn to_text(buf: &Buffer) -> String {
    rows(buf)
        .map(|row| {
            row.iter()
                .map(|c| c.symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
                + "\n"
        })
        .collect()
}

/// The frame with ANSI SGR colour escapes; each row ends with a reset.
pub fn to_ansi(buf: &Buffer) -> String {
    let mut out = String::new();
    for row in rows(buf) {
        let mut current = None;
        for cell in row {
            let style = (cell.fg, cell.bg, cell.modifier);
            if current != Some(style) {
                out.push_str("\x1b[0");
                for (bit, code) in [
                    (Modifier::BOLD, 1),
                    (Modifier::DIM, 2),
                    (Modifier::REVERSED, 7),
                ] {
                    if cell.modifier.contains(bit) {
                        let _ = write!(out, ";{code}");
                    }
                }
                push_color(&mut out, cell.fg, 30);
                push_color(&mut out, cell.bg, 40);
                out.push('m');
                current = Some(style);
            }
            out.push_str(cell.symbol());
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

fn push_color(out: &mut String, color: Color, base: u8) {
    let named = |n: u8| format!(";{}", base + n);
    let bright = |n: u8| format!(";{}", base + 60 + n);
    let code = match color {
        Color::Reset => return,
        Color::Black => named(0),
        Color::Red => named(1),
        Color::Green => named(2),
        Color::Yellow => named(3),
        Color::Blue => named(4),
        Color::Magenta => named(5),
        Color::Cyan => named(6),
        Color::Gray => named(7),
        Color::DarkGray => bright(0),
        Color::LightRed => bright(1),
        Color::LightGreen => bright(2),
        Color::LightYellow => bright(3),
        Color::LightBlue => bright(4),
        Color::LightMagenta => bright(5),
        Color::LightCyan => bright(6),
        Color::White => bright(7),
        Color::Indexed(i) => format!(";{};5;{i}", base + 8),
        Color::Rgb(r, g, b) => format!(";{};2;{r};{g};{b}", base + 8),
    };
    out.push_str(&code);
}

/// Cell size in SVG pixels.
const CELL_W: f64 = 8.4;
const CELL_H: f64 = 18.0;
/// What the terminal's own colours render as in an SVG.
const DEFAULT_FG: &str = "#DDE8F2";
const DEFAULT_BG: &str = "#0D121C";

/// The frame as an SVG: background rectangles and monospace text runs.
pub fn to_svg(buf: &Buffer) -> String {
    let (width, height) = (
        f64::from(buf.area.width) * CELL_W,
        f64::from(buf.area.height) * CELL_H,
    );
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" \
         viewBox=\"0 0 {width:.1} {height:.1}\" font-family=\"monospace\" font-size=\"14\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"{DEFAULT_BG}\"/>\n"
    );
    for (y, row) in rows(buf).enumerate() {
        let top = y as f64 * CELL_H;
        let mut x = 0;
        while x < row.len() {
            let colours = colors(&row[x]);
            let (fg, bg) = (colours.0.as_str(), colours.1.as_str());
            let mut end = x + 1;
            while end < row.len()
                && colors(&row[end]) == colours
                && row[end].modifier == row[x].modifier
            {
                end += 1;
            }
            let left = x as f64 * CELL_W;
            if bg != DEFAULT_BG {
                let _ = writeln!(
                    out,
                    "<rect x=\"{left:.1}\" y=\"{top:.1}\" width=\"{:.1}\" height=\"{CELL_H:.1}\" fill=\"{bg}\"/>",
                    (end - x) as f64 * CELL_W
                );
            }
            let text: String = row[x..end].iter().map(|c| c.symbol()).collect();
            if !text.trim().is_empty() {
                let weight = if row[x].modifier.contains(Modifier::BOLD) {
                    " font-weight=\"bold\""
                } else {
                    ""
                };
                let opacity = if row[x].modifier.contains(Modifier::DIM) {
                    " opacity=\"0.6\""
                } else {
                    ""
                };
                let _ = writeln!(
                    out,
                    "<text x=\"{left:.1}\" y=\"{:.1}\" fill=\"{fg}\"{weight}{opacity} xml:space=\"preserve\">{}</text>",
                    top + CELL_H * 0.75,
                    escape(&text)
                );
            }
            x = end;
        }
    }
    out.push_str("</svg>\n");
    out
}

fn colors(cell: &ratatui::buffer::Cell) -> (String, String) {
    let (mut fg, mut bg) = (hex(cell.fg, DEFAULT_FG), hex(cell.bg, DEFAULT_BG));
    if cell.modifier.contains(Modifier::REVERSED) {
        std::mem::swap(&mut fg, &mut bg);
    }
    (fg, bg)
}

fn hex(color: Color, default: &str) -> String {
    let rgb = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Black => (0, 0, 0),
        Color::Red => (0xF0, 0x50, 0x6E),
        Color::Green => (0x91, 0xDE, 0x8B),
        Color::Yellow => (0xF4, 0xC4, 0x70),
        Color::Magenta => (0xBF, 0x9D, 0xF5),
        Color::Cyan => (0x54, 0xD6, 0xDF),
        _ => return default.to_owned(),
    };
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn rows(buf: &Buffer) -> impl Iterator<Item = &[ratatui::buffer::Cell]> {
    buf.content
        .chunks(usize::from(buf.area.width).max(1))
        .take(usize::from(buf.area.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    fn tiny() -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 2));
        buf.set_string(
            0,
            0,
            "a<b",
            Style::new()
                .fg(Color::Rgb(1, 2, 3))
                .add_modifier(Modifier::BOLD),
        );
        buf.set_string(0, 1, "x", Style::new().bg(Color::Cyan));
        buf
    }

    #[test]
    fn text_trims_trailing_spaces() {
        assert_eq!(to_text(&tiny()), "a<b\nx\n");
    }

    #[test]
    fn ansi_sets_colour_and_resets_each_row() {
        let ansi = to_ansi(&tiny());
        assert!(ansi.starts_with("\x1b[0;1;38;2;1;2;3ma<b"), "{ansi:?}");
        assert!(ansi.contains("\x1b[0;46mx"), "{ansi:?}");
        assert_eq!(ansi.matches("\x1b[0m\n").count(), 2);
    }

    #[test]
    fn svg_escapes_text_and_paints_backgrounds() {
        let svg = to_svg(&tiny());
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains(">a&lt;b</text>"), "{svg}");
        assert!(
            svg.contains("fill=\"#010203\" font-weight=\"bold\""),
            "{svg}"
        );
        assert!(svg.contains("fill=\"#54D6DF\"/>"), "{svg}");
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
