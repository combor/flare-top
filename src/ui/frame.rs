//! `PanelFrame`: the chrome every panel shares. A rounded muted border, the
//! title with its live value top left, a label top right (or `stale 7s` when
//! the data stopped coming), and `−120s … now`
//! on the bottom border for plots.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::Line,
    widgets::{Block, BorderType, Widget},
};

use super::{panel::Cx, theme::Role};

/// Panel chrome, drawn once per panel.
pub struct PanelFrame<'a> {
    title: Line<'a>,
    top_right: Option<Line<'a>>,
    time_axis: bool,
}

impl<'a> PanelFrame<'a> {
    /// A frame titled `title` (include the surrounding spaces).
    pub fn new(title: Line<'a>) -> PanelFrame<'a> {
        PanelFrame {
            title,
            top_right: None,
            time_axis: false,
        }
    }

    /// A label on the top border, right aligned (`peak 18.0k`).
    pub fn top_right(mut self, label: Line<'a>) -> PanelFrame<'a> {
        self.top_right = Some(label);
        self
    }

    /// `−120s … now` on the bottom border.
    pub fn time_axis(mut self) -> PanelFrame<'a> {
        self.time_axis = true;
        self
    }

    /// Draws the frame; returns the area inside it.
    pub fn render(self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer) -> Rect {
        let muted = cx.theme.role(Role::Muted);
        let border = if cx.focused {
            cx.theme.role(Role::Accent)
        } else {
            muted
        };
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(border)
            .title_top(self.title.left_aligned());
        // Stale data says so where the peak would be.
        if let Some(age) = cx.stale {
            let label = Line::styled(format!(" stale {}s ", age.as_secs()), muted);
            block = block.title_top(label.right_aligned());
        } else if let Some(label) = self.top_right {
            block = block.title_top(label.right_aligned());
        }
        if self.time_axis {
            block = block
                .title_bottom(Line::styled(" −120s ", muted).left_aligned())
                .title_bottom(Line::styled(" now ", muted).right_aligned());
        }
        let inner = block.inner(area);
        block.render(area, buf);
        inner
    }
}
