//! Panels: the unit a page is built from. A panel says which metrics it
//! needs, where it goes, how tall it is, and draws itself into a `Buffer`.

use std::{any::TypeId, time::Duration};

use ratatui::{buffer::Buffer, crossterm::event::KeyEvent, layout::Rect, text::Line};

use crate::model::{alarm::Severity, metric::Metric, store::Store};

use super::{glyphs::Glyphs, theme::Theme};

/// A page is data: a feature can declare its own, the tab bar sorts by `order`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page {
    /// Unique id.
    pub id: &'static str,
    /// Tab label.
    pub title: &'static str,
    /// Position in the tab bar.
    pub order: u8,
}

impl Page {
    /// Flare's look with the GPU band.
    pub const OVERVIEW: Page = Page {
        id: "overview",
        title: "Overview",
        order: 0,
    };
    /// Per-GPU detail.
    pub const GPU: Page = Page {
        id: "gpu",
        title: "GPU",
        order: 1,
    };
    /// Flare detail.
    pub const SERVER: Page = Page {
        id: "server",
        title: "Server",
        order: 2,
    };
}

/// Half or full width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Width {
    /// Paired with the next half-width panel.
    Half,
    /// A row of its own.
    Full,
}

/// How tall a panel is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rows {
    /// Exactly this many rows.
    Fixed(u16),
    /// At least this many, plus a share of what is left.
    Fill(u16),
}

impl Rows {
    /// The least it needs.
    pub fn min(self) -> u16 {
        match self {
            Rows::Fixed(n) | Rows::Fill(n) => n,
        }
    }
}

/// Where a panel goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    /// The page.
    pub page: Page,
    /// Position on the page.
    pub order: u16,
    /// Half or full width.
    pub width: Width,
    /// Drop priority when space runs out: the lowest `keep` goes first.
    pub keep: u8,
}

impl Place {
    /// A half-width place.
    pub const fn half(page: Page, order: u16, keep: u8) -> Place {
        Place {
            page,
            order,
            width: Width::Half,
            keep,
        }
    }

    /// A full-width place.
    pub const fn full(page: Page, order: u16, keep: u8) -> Place {
        Place {
            page,
            order,
            width: Width::Full,
            keep,
        }
    }
}

/// A key a panel handles, for the hint bar and help.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyHint {
    /// The keys, as shown: `[ ]`.
    pub keys: &'static str,
    /// What they do.
    pub what: &'static str,
}

/// UI state owned by the app and readable by every panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UiState {
    /// The page shown.
    pub page: Page,
    /// The GPU selected on the GPU page.
    pub gpu_selected: usize,
    /// The focused scrollable panel on the page.
    pub focus: usize,
}

impl Default for UiState {
    fn default() -> UiState {
        UiState {
            page: Page::OVERVIEW,
            gpu_selected: 0,
            focus: 0,
        }
    }
}

/// What a panel draws with.
pub struct Cx<'a> {
    /// Every figure.
    pub store: &'a Store,
    /// Styles.
    pub theme: &'a Theme,
    /// Glyphs.
    pub glyphs: &'a Glyphs,
    /// UI state.
    pub ui: &'a UiState,
    /// Compact mode: the window is too small for plots.
    pub compact: bool,
    /// The body width.
    pub width: u16,
    /// The worst age of the sources this panel needs, when stale.
    pub stale: Option<Duration>,
    /// This panel has the keyboard, and another on the page could have it.
    pub focused: bool,
}

/// A rectangle of the screen with its own figures. Object safe; not `Send`: it
/// lives on the UI thread.
pub trait Panel {
    /// Unique id.
    fn id(&self) -> &'static str;

    /// The metrics it shows.
    fn needs(&self) -> &[&'static Metric];

    /// The fact types it reads, checked like metrics.
    fn needs_facts(&self) -> Vec<TypeId> {
        Vec::new()
    }

    /// Where it goes.
    fn place(&self) -> Place;

    /// How tall it is; may depend on the data (the GPU count).
    fn rows(&self, cx: &Cx<'_>) -> Rows;

    /// Draws into `area`.
    fn render(&self, cx: &Cx<'_>, area: Rect, buf: &mut Buffer);

    /// One line per figure, for compact mode and `--once`.
    fn summary(&self, _cx: &Cx<'_>) -> Vec<Line<'static>> {
        Vec::new()
    }

    /// The worst state it shows.
    fn severity(&self, _cx: &Cx<'_>) -> Severity {
        Severity::Quiet
    }

    /// Keys it handles, for the hint bar.
    fn keys(&self) -> &[KeyHint] {
        &[]
    }

    /// Whether it takes keys (`↑` `↓`) when focused; `f` moves the focus.
    fn focusable(&self, _store: &Store) -> bool {
        false
    }

    /// Handles a key while focused; returns whether it did.
    fn on_key(&mut self, _key: KeyEvent, _ui: &mut UiState, _store: &Store) -> bool {
        false
    }

    /// Whether to show it: by default once any of its metrics was seen.
    fn visible(&self, store: &Store) -> bool {
        self.needs().iter().any(|m| store.has(m))
    }
}
