//! What a figure is: one `pub const Metric` per figure. Panels name the const,
//! never a string, so a typo is a compile error.

use std::sync::Arc;

/// Whether a series is a level or a running total.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A level, stored as read.
    Gauge,
    /// A running total; the store keeps its per-second rate and the raw total.
    Counter,
}

/// How a labelled Prometheus family folds into values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agg {
    /// One series; if several appear, the last one wins.
    One,
    /// The sum over every label set.
    Sum,
    /// The maximum over every label set.
    Max,
    /// One instance per value of this label.
    ByLabel(&'static str),
    /// A histogram: the cumulative `_bucket{le}` counts, one vector per scrape.
    Buckets,
}

/// The unit of a gauge, or of a counter's rate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    /// A plain number.
    Count,
    /// 0 to 100.
    Percent,
    /// A quotient such as drafts per round.
    Ratio,
    /// Bytes.
    Bytes,
    /// Bytes per second.
    BytesPerSec,
    /// Tokens per second.
    TokensPerSec,
    /// Events per second.
    PerSec,
    /// Watts.
    Watts,
    /// Degrees Celsius.
    Celsius,
    /// Megahertz.
    Megahertz,
    /// Seconds.
    Seconds,
}

/// One figure. Identity is `id`: the store keys by it, and for a Prometheus
/// source it is the series name. A `&CONST` is promoted to `&'static`, so
/// `&[&A, &B]` can be returned from `Source::metrics()`.
#[derive(Clone, Copy, Debug)]
pub struct Metric {
    /// Unique id; the Prometheus name for Prometheus sources.
    pub id: &'static str,
    /// Short uppercase label for the screen.
    pub label: &'static str,
    /// Level or running total.
    pub kind: Kind,
    /// Unit of the value, or of the rate for a counter.
    pub unit: Unit,
    /// How labelled series fold.
    pub agg: Agg,
}

impl Metric {
    /// A gauge read from one series.
    pub const fn gauge(id: &'static str, label: &'static str, unit: Unit) -> Metric {
        Metric {
            id,
            label,
            kind: Kind::Gauge,
            unit,
            agg: Agg::One,
        }
    }

    /// A counter read from one series; `unit` is the unit of its rate.
    pub const fn counter(id: &'static str, label: &'static str, unit: Unit) -> Metric {
        Metric {
            id,
            label,
            kind: Kind::Counter,
            unit,
            agg: Agg::One,
        }
    }

    /// Sums every label set.
    pub const fn summed(self) -> Metric {
        Metric {
            agg: Agg::Sum,
            ..self
        }
    }

    /// Takes the maximum over every label set.
    pub const fn max_of(self) -> Metric {
        Metric {
            agg: Agg::Max,
            ..self
        }
    }

    /// Keeps one instance per value of the label `key`.
    pub const fn by_label(self, key: &'static str) -> Metric {
        Metric {
            agg: Agg::ByLabel(key),
            ..self
        }
    }

    /// Reads a histogram's cumulative buckets; the id is the `_bucket` series
    /// name and `unit` the unit of its bounds.
    pub const fn buckets(self) -> Metric {
        Metric {
            agg: Agg::Buckets,
            ..self
        }
    }
}

/// Which series of a metric: the whole, a GPU, or one label value.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Instance {
    /// The metric as a whole.
    Whole,
    /// A numbered device, such as GPU 0.
    Index(u16),
    /// One value of the metric's `ByLabel` key, such as `api="chat"`.
    Label(Arc<str>),
}
