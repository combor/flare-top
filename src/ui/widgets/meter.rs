//! A one-row bar drawn with eighth blocks, on a track.

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

const EIGHTHS: [&str; 8] = ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];

/// Draws `fraction` (clamped to 0..=1) of `area`'s first row in `fill`; the
/// rest is the track: `track_glyph` in `track` style, or blank cells in
/// `track` style when the track is a background.
pub fn draw(
    area: Rect,
    buf: &mut Buffer,
    fraction: f64,
    fill: Style,
    track: Style,
    track_glyph: Option<&str>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = usize::from(area.width);
    let eighths = if fraction.is_finite() {
        (fraction.clamp(0.0, 1.0) * (width * 8) as f64).round() as usize
    } else {
        0
    };
    let (full, part) = (eighths / 8, eighths % 8);
    for i in 0..width {
        let position = (area.x + i as u16, area.y);
        let Some(cell) = buf.cell_mut(position) else {
            continue;
        };
        if i < full {
            cell.set_symbol(EIGHTHS[7]).set_style(fill);
        } else if i == full && part > 0 {
            cell.set_symbol(EIGHTHS[part - 1])
                .set_style(track)
                .set_style(fill);
        } else {
            cell.set_symbol(track_glyph.unwrap_or(" ")).set_style(track);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(fraction: f64, width: u16) -> String {
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
        draw(
            buf.area,
            &mut buf,
            fraction,
            Style::default(),
            Style::default(),
            Some("░"),
        );
        (0..width)
            .map(|x| buf[(x, 0)].symbol().to_owned())
            .collect()
    }

    #[test]
    fn eighths_and_track() {
        assert_eq!(row(0.0, 4), "░░░░");
        assert_eq!(row(0.5, 4), "██░░");
        assert_eq!(row(1.0, 4), "████");
        assert_eq!(row(2.0, 4), "████", "clamped");
        assert_eq!(row(0.5 + 1.0 / 32.0, 4), "██▏░");
        assert_eq!(row(f64::NAN, 2), "░░");
    }
}
