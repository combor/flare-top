//! A one-row bar of consecutive parts of a whole (KV in use, cached, free),
//! in whole cells. Each part has its own glyph as well as its colour, so the
//! bar reads without colour.

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// One part: its share of the whole (0 to 1), glyph and style.
#[derive(Clone, Copy, Debug)]
pub struct Part<'a> {
    /// Share of the whole; the parts' shares are clamped to sum to at most 1.
    pub fraction: f64,
    /// The glyph its cells show.
    pub glyph: &'a str,
    /// Its style.
    pub style: Style,
}

/// Draws `parts` left to right on `area`'s first row. A part's cells end at
/// its cumulative share rounded to a cell, so the parts never overflow; the
/// rest of the row is `track_glyph` in `track` style.
pub fn draw(area: Rect, buf: &mut Buffer, parts: &[Part<'_>], track: Style, track_glyph: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = f64::from(area.width);
    let mut cumulative = 0.0;
    let mut x = 0u16;
    for part in parts {
        let share = if part.fraction.is_finite() {
            part.fraction.max(0.0)
        } else {
            0.0
        };
        cumulative = (cumulative + share).min(1.0);
        let end = (cumulative * width).round() as u16;
        while x < end.min(area.width) {
            if let Some(cell) = buf.cell_mut((area.x + x, area.y)) {
                cell.set_symbol(part.glyph).set_style(part.style);
            }
            x += 1;
        }
    }
    while x < area.width {
        if let Some(cell) = buf.cell_mut((area.x + x, area.y)) {
            cell.set_symbol(track_glyph).set_style(track);
        }
        x += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(parts: &[(f64, &'static str)], width: u16) -> String {
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
        let parts: Vec<Part<'_>> = parts
            .iter()
            .map(|&(fraction, glyph)| Part {
                fraction,
                glyph,
                style: Style::default(),
            })
            .collect();
        draw(buf.area, &mut buf, &parts, Style::default(), "░");
        (0..width)
            .map(|x| buf[(x, 0)].symbol().to_owned())
            .collect()
    }

    #[test]
    fn parts_in_order_then_the_track() {
        assert_eq!(row(&[(0.25, "█"), (0.5, "▒")], 8), "██▒▒▒▒░░");
        assert_eq!(row(&[(0.7, "█"), (0.7, "▒")], 4), "███▒", "never overflows");
        assert_eq!(row(&[(f64::NAN, "█"), (-1.0, "▒")], 3), "░░░");
        assert_eq!(row(&[], 2), "░░");
    }
}
