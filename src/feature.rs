//! What one module contributes: its sources, derived figures, alarms and
//! panels. `app` collects every feature in one list; nothing registers itself.

use crate::{
    model::{alarm::Alarm, derived::Derived, source::Source},
    ui::panel::Panel,
};

/// A module's contribution.
#[derive(Default)]
pub struct Feature {
    /// Sources, each polled on its own thread.
    pub sources: Vec<Box<dyn Source>>,
    /// Figures computed from other figures.
    pub derived: Vec<Derived>,
    /// Alarm rules.
    pub alarms: Vec<Alarm>,
    /// Panels, placed on pages.
    pub panels: Vec<Box<dyn Panel>>,
}
