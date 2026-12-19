//! A braille line plot over the last 120 seconds.
//!
//! x is proportional to time over `[now − span, now]`, not to the sample
//! index, so a pause never distorts the axis. Each dot column is a time bucket
//! holding the maximum of its samples, so peaks survive coarse buckets.
//! Consecutive values are joined by straight segments, also across empty
//! buckets (samples sparser than dot columns); a NaN breaks the line.

use std::time::{Duration, Instant};

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

use crate::model::series::Series;

/// One dot column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bucket {
    /// The largest finite value in the bucket.
    pub value: Option<f64>,
    /// A NaN (a gap) fell in the bucket.
    pub gap: bool,
}

/// Buckets `series` over `[now − span, now]` into `columns` dot columns.
pub fn plot_points(series: &Series, columns: usize, now: Instant, span: Duration) -> Vec<Bucket> {
    let mut buckets = vec![Bucket::default(); columns];
    if columns == 0 || span.is_zero() {
        return buckets;
    }
    let start = now.checked_sub(span);
    for (t, value) in series.iter() {
        let offset = match start {
            Some(start) if t >= start => t.duration_since(start),
            Some(_) => continue,
            None => span.saturating_sub(now.saturating_duration_since(t)),
        };
        if t > now {
            continue;
        }
        let position = offset.as_secs_f64() / span.as_secs_f64();
        let column = ((position * columns as f64) as usize).min(columns - 1);
        let bucket = &mut buckets[column];
        if value.is_finite() {
            bucket.value = Some(bucket.value.map_or(value, |v| v.max(value)));
        } else {
            bucket.gap = true;
        }
    }
    buckets
}

/// The largest value among `buckets`.
pub fn peak(buckets: &[Bucket]) -> Option<f64> {
    buckets.iter().filter_map(|b| b.value).reduce(f64::max)
}

/// Braille dots, two columns by four rows per cell.
struct Canvas {
    width: usize,
    height: usize,
    dots: Vec<u8>,
    owner: Vec<usize>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Canvas {
        Canvas {
            width,
            height,
            dots: vec![0; width * height],
            owner: vec![0; width * height],
        }
    }

    fn set(&mut self, x: usize, y: usize, series: usize) {
        let (cx, cy) = (x / 2, y / 4);
        if cx >= self.width || cy >= self.height {
            return;
        }
        const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        let cell = cy * self.width + cx;
        self.dots[cell] |= BITS[x % 2][y % 4];
        self.owner[cell] = series;
    }

    /// A straight segment, one dot per column and per row crossed.
    fn line(
        &mut self,
        (x0, y0): (usize, usize),
        (x1, y1): (usize, usize),
        series: usize,
        every: usize,
    ) {
        let (dx, dy) = (x1 as isize - x0 as isize, y1 as isize - y0 as isize);
        let steps = dx.abs().max(dy.abs()).max(1);
        for step in 0..=steps {
            let x = x0 as isize + dx * step / steps;
            let y = y0 as isize + dy * step / steps;
            if x >= 0 && y >= 0 && (x as usize).is_multiple_of(every) {
                self.set(x as usize, y as usize, series);
            }
        }
    }
}

/// Draws up to a few series into `area` with y from 0 to `y_max`. With
/// `sparse_second`, the second series uses every other dot column, so it
/// differs from the first without colour.
pub fn draw(
    area: Rect,
    buf: &mut Buffer,
    lines: &[(&[Bucket], Style)],
    y_max: f64,
    sparse_second: bool,
) {
    let (width, height) = (usize::from(area.width), usize::from(area.height));
    if width == 0 || height == 0 || y_max <= 0.0 {
        return;
    }
    let mut canvas = Canvas::new(width, height);
    let rows = height * 4;
    let to_row = |v: f64| {
        let fraction = (v / y_max).clamp(0.0, 1.0);
        ((1.0 - fraction) * (rows - 1) as f64).round() as usize
    };
    for (index, (buckets, _)) in lines.iter().enumerate() {
        let every = if sparse_second && index == 1 { 2 } else { 1 };
        let mut previous: Option<(usize, usize)> = None;
        for (x, bucket) in buckets.iter().enumerate().take(width * 2) {
            if bucket.gap {
                previous = None;
            }
            if let Some(value) = bucket.value {
                let point = (x, to_row(value));
                match previous {
                    Some(from) => canvas.line(from, point, index, every),
                    None if x.is_multiple_of(every) => canvas.set(point.0, point.1, index),
                    None => {}
                }
                previous = Some(point);
            }
        }
    }
    for cy in 0..height {
        for cx in 0..width {
            let cell = cy * width + cx;
            if canvas.dots[cell] == 0 {
                continue;
            }
            let symbol = char::from_u32(0x2800 + u32::from(canvas.dots[cell])).unwrap_or(' ');
            let style = lines
                .get(canvas.owner[cell])
                .map_or_else(Style::default, |(_, s)| *s);
            let position = (area.x + cx as u16, area.y + cy as u16);
            if let Some(target) = buf.cell_mut(position) {
                target.set_char(symbol).set_style(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(points: &[(u64, f64)], t0: Instant) -> Series {
        let mut series = Series::default();
        for &(ms, v) in points {
            series.push(t0 + Duration::from_millis(ms), v);
        }
        series
    }

    #[test]
    fn each_bucket_keeps_its_maximum() {
        let t0 = Instant::now();
        let s = series(&[(0, 1.0), (100, 9.0), (200, 3.0), (5000, 4.0)], t0);
        let buckets = plot_points(
            &s,
            10,
            t0 + Duration::from_secs(10),
            Duration::from_secs(10),
        );
        assert_eq!(buckets[0].value, Some(9.0));
        assert_eq!(buckets[5].value, Some(4.0));
        assert_eq!(buckets[1].value, None);
        assert_eq!(peak(&buckets), Some(9.0));
    }

    #[test]
    fn nan_marks_a_gap_and_old_points_fall_off() {
        let t0 = Instant::now();
        let s = series(&[(0, 5.0), (3000, f64::NAN), (12_000, 7.0)], t0);
        let buckets = plot_points(
            &s,
            10,
            t0 + Duration::from_secs(12),
            Duration::from_secs(10),
        );
        assert_eq!(buckets[0], Bucket::default(), "older than the span");
        assert!(buckets[1].gap);
        assert_eq!(buckets[9].value, Some(7.0));
    }

    #[test]
    fn time_not_index_sets_x() {
        let t0 = Instant::now();
        let s = series(&[(0, 1.0), (1000, 1.0)], t0);
        let buckets = plot_points(
            &s,
            120,
            t0 + Duration::from_secs(120),
            Duration::from_secs(120),
        );
        assert_eq!(buckets.iter().filter(|b| b.value.is_some()).count(), 2);
        assert!(buckets[0].value.is_some() && buckets[1].value.is_some());
    }

    #[test]
    fn segments_stretch_over_empty_buckets_and_break_at_gaps() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        let joined = [
            Bucket {
                value: Some(1.0),
                gap: false,
            },
            Bucket::default(),
            Bucket::default(),
            Bucket::default(),
            Bucket::default(),
            Bucket::default(),
            Bucket::default(),
            Bucket {
                value: Some(1.0),
                gap: false,
            },
        ];
        draw(
            buf.area,
            &mut buf,
            &[(&joined, Style::default())],
            1.0,
            false,
        );
        let row: String = (0..4).map(|x| buf[(x, 0)].symbol().to_owned()).collect();
        assert!(
            row.chars().all(|c| c != ' '),
            "a flat line across every cell: {row:?}"
        );

        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        let mut broken = joined;
        broken[4].gap = true;
        draw(
            buf.area,
            &mut buf,
            &[(&broken, Style::default())],
            1.0,
            false,
        );
        let row: String = (0..4).map(|x| buf[(x, 0)].symbol().to_owned()).collect();
        assert_eq!(
            row.chars().filter(|c| *c == ' ').count(),
            2,
            "no line across the gap: {row:?}"
        );
    }

    #[test]
    fn values_map_to_rows_from_the_bottom() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 2));
        let buckets = [
            Bucket {
                value: Some(0.0),
                gap: false,
            },
            Bucket {
                value: Some(10.0),
                gap: false,
            },
        ];
        draw(
            buf.area,
            &mut buf,
            &[(&buckets, Style::default())],
            10.0,
            false,
        );
        assert_ne!(buf[(0, 0)].symbol(), " ", "the peak reaches the top row");
        assert_ne!(buf[(0, 1)].symbol(), " ", "zero sits on the bottom row");
    }

    #[test]
    fn nothing_to_draw_is_safe() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 0, 0));
        draw(buf.area, &mut buf, &[(&[], Style::default())], 1.0, false);
        assert!(
            plot_points(
                &Series::default(),
                0,
                Instant::now(),
                Duration::from_secs(1)
            )
            .is_empty()
        );
    }
}
