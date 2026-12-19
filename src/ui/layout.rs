//! The layout planner: panels in, rectangles out. Pure.
//!
//! Consecutive half-width panels share a row. While the rows do not fit, the
//! row with the lowest `keep` is dropped (ties drop the lower row). Leftover
//! height is shared among `Fill` rows, the odd row going to the top; an odd
//! width gives the extra column to the left, as Flare does.

use ratatui::layout::Rect;

use super::panel::{Rows, Width};

/// What the planner needs to know about one panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// Half or full width.
    pub width: Width,
    /// Height.
    pub rows: Rows,
    /// Drop priority.
    pub keep: u8,
}

struct Row {
    panels: Vec<usize>,
    min: u16,
    fill: bool,
    keep: u8,
}

/// Places `requests` (in page order) in `area`; returns `(index, rect)` for
/// each panel that fits. In compact mode every panel is full width.
pub fn plan(requests: &[Request], area: Rect, compact: bool) -> Vec<(usize, Rect)> {
    let mut rows: Vec<Row> = Vec::new();
    let mut i = 0;
    while i < requests.len() {
        let paired = !compact
            && requests[i].width == Width::Half
            && requests
                .get(i + 1)
                .is_some_and(|next| next.width == Width::Half);
        let members: Vec<usize> = if paired { vec![i, i + 1] } else { vec![i] };
        i += members.len();
        rows.push(Row {
            min: members
                .iter()
                .map(|&m| requests[m].rows.min())
                .max()
                .unwrap_or(0),
            fill: members
                .iter()
                .any(|&m| matches!(requests[m].rows, Rows::Fill(_))),
            keep: members.iter().map(|&m| requests[m].keep).max().unwrap_or(0),
            panels: members,
        });
    }
    while rows.iter().map(|r| u32::from(r.min)).sum::<u32>() > u32::from(area.height) {
        let lowest = rows.iter().map(|r| r.keep).min().unwrap_or(0);
        if let Some(drop) = rows.iter().rposition(|r| r.keep == lowest) {
            rows.remove(drop);
        }
    }
    let used: u16 = rows.iter().map(|r| r.min).sum();
    let fills = u16::try_from(rows.iter().filter(|r| r.fill).count()).unwrap_or(u16::MAX);
    let leftover = area.height - used;
    let share = leftover.checked_div(fills).unwrap_or(0);
    let mut extra = leftover.checked_rem(fills).unwrap_or(0);

    let mut placed = Vec::new();
    let mut y = area.y;
    for row in rows {
        let mut height = row.min;
        if row.fill {
            height += share;
            if extra > 0 {
                height += 1;
                extra -= 1;
            }
        }
        match row.panels.as_slice() {
            [left, right] => {
                let left_width = area.width.div_ceil(2);
                placed.push((*left, Rect::new(area.x, y, left_width, height)));
                placed.push((
                    *right,
                    Rect::new(area.x + left_width, y, area.width - left_width, height),
                ));
            }
            [only] => placed.push((*only, Rect::new(area.x, y, area.width, height))),
            _ => {}
        }
        y += height;
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn half(min: u16, keep: u8) -> Request {
        Request {
            width: Width::Half,
            rows: Rows::Fill(min),
            keep,
        }
    }

    const fn full(rows: u16, keep: u8) -> Request {
        Request {
            width: Width::Full,
            rows: Rows::Fixed(rows),
            keep,
        }
    }

    /// The Overview: four plots, a GPU band of `band` rows, three ledger panels.
    fn overview(band: u16) -> Vec<Request> {
        vec![
            half(7, 8),
            half(7, 9),
            half(7, 5),
            half(7, 5),
            full(band, 7),
            full(1, 9),
            full(1, 6),
            full(2, 3),
        ]
    }

    fn heights(placed: &[(usize, Rect)]) -> Vec<(usize, u16)> {
        placed.iter().map(|(i, r)| (*i, r.height)).collect()
    }

    #[test]
    fn the_overview_at_160x48_with_one_gpu() {
        let placed = plan(&overview(4), Rect::new(0, 2, 160, 45), false);
        assert_eq!(
            heights(&placed),
            vec![
                (0, 19),
                (1, 19),
                (2, 18),
                (3, 18),
                (4, 4),
                (5, 1),
                (6, 1),
                (7, 2)
            ]
        );
        assert_eq!(placed[0].1, Rect::new(0, 2, 80, 19));
        assert_eq!(placed[1].1, Rect::new(80, 2, 80, 19));
    }

    #[test]
    fn the_overview_at_80x24_with_two_gpus_drops_the_cache_ledger() {
        let placed = plan(&overview(4), Rect::new(0, 2, 80, 21), false);
        assert_eq!(
            heights(&placed),
            vec![(0, 8), (1, 8), (2, 7), (3, 7), (4, 4), (5, 1), (6, 1)]
        );
    }

    #[test]
    fn the_overview_at_80x20_drops_the_verify_row_too() {
        let placed = plan(&overview(4), Rect::new(0, 2, 80, 17), false);
        let indices: Vec<usize> = placed.iter().map(|(i, _)| *i).collect();
        assert_eq!(indices, vec![0, 1, 4, 5, 6]);
    }

    #[test]
    fn the_overview_at_64x22() {
        let placed = plan(&overview(4), Rect::new(0, 2, 64, 19), false);
        assert_eq!(
            heights(&placed),
            vec![(0, 13), (1, 13), (4, 4), (5, 1), (6, 1)]
        );
    }

    #[test]
    fn a_lone_half_panel_takes_the_full_width() {
        let placed = plan(
            &[half(7, 1), half(7, 1), half(7, 1)],
            Rect::new(0, 0, 81, 21),
            false,
        );
        assert_eq!(placed[0].1.width, 41, "the odd column goes to the left");
        assert_eq!(placed[1].1.width, 40);
        assert_eq!(
            placed[2].1,
            Rect::new(0, 11, 81, 10),
            "two fill rows share 7 spare rows, the odd one on top"
        );
    }

    #[test]
    fn compact_mode_stacks_full_width() {
        let placed = plan(&[half(1, 1), half(1, 1)], Rect::new(0, 0, 40, 10), true);
        assert!(placed.iter().all(|(_, r)| r.width == 40));
    }

    #[test]
    fn too_small_for_anything_places_nothing() {
        assert!(plan(&overview(4), Rect::new(0, 0, 10, 0), false).is_empty());
        assert!(plan(&[], Rect::new(0, 0, 10, 10), false).is_empty());
    }
}
