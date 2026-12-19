//! Flare's Overview panels: the 2x2 plot grid and the ledger lines, in
//! Flare's own order and colours.

use crate::ui::{
    panel::{Page, Panel, Place},
    panels::{LedgerPanel, PlotPanel, PlotSeries},
    theme::Hue,
};

use super::{
    alarms, ledger,
    metrics::{ACCEPTANCE, DEPTH, GENERATED_TOKENS, PREFILL_TOKENS, SPECULATIVE_ROUNDS},
};

/// The alarms of the cache ledger lines.
const CACHE_ALARMS: &[&str] = &[alarms::KV_HIGH, alarms::HOST_CACHE_FAILED];

/// The Overview: PREFILL, GENERATION, VERIFY, ACCEPTANCE/DEPTH, then the
/// ledger lines. The GPU band sits between them at order 50.
pub fn panels() -> Vec<Box<dyn Panel>> {
    let series = |metric, hue, unit| PlotSeries { metric, hue, unit };
    vec![
        Box::new(PlotPanel::new(
            "flare.prefill",
            vec![series(&PREFILL_TOKENS, Hue::Cyan, "tok/s")],
            Place::half(Page::OVERVIEW, 10, 8),
        )),
        Box::new(PlotPanel::new(
            "flare.generation",
            vec![series(&GENERATED_TOKENS, Hue::Green, "tok/s")],
            Place::half(Page::OVERVIEW, 20, 9),
        )),
        Box::new(PlotPanel::new(
            "flare.verify",
            vec![series(&SPECULATIVE_ROUNDS, Hue::Purple, "steps/s")],
            Place::half(Page::OVERVIEW, 30, 5),
        )),
        Box::new(PlotPanel::new(
            "flare.acceptance",
            vec![
                series(&ACCEPTANCE, Hue::Gold, ""),
                series(&DEPTH, Hue::Cyan, ""),
            ],
            Place::half(Page::OVERVIEW, 40, 5),
        )),
        Box::new(
            LedgerPanel::new(
                "flare.ledger.requests",
                ledger::requests,
                ledger::REQUESTS_NEEDS,
                Place::full(Page::OVERVIEW, 60, 9),
                1,
                true,
            )
            .alarms(alarms::REQUEST_ALARMS),
        ),
        Box::new(LedgerPanel::new(
            "flare.ledger.totals",
            ledger::totals,
            ledger::TOTALS_NEEDS,
            Place::full(Page::OVERVIEW, 70, 6),
            1,
            false,
        )),
        Box::new(
            LedgerPanel::new(
                "flare.ledger.caches",
                ledger::caches,
                ledger::CACHES_NEEDS,
                Place::full(Page::OVERVIEW, 80, 3),
                2,
                false,
            )
            .alarms(CACHE_ALARMS),
        ),
    ]
}
