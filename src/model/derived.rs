//! Derived figures: ordinary metrics computed from others after each update,
//! so a plot or ledger can show them like any other.

use super::{metric::Metric, store::Store};

/// A metric computed from others.
pub struct Derived {
    /// The metric it produces (a gauge).
    pub out: &'static Metric,
    /// The metrics it reads; it is recomputed when a poll carries any of them.
    pub needs: &'static [&'static Metric],
    /// The formula; `None` means unknown, shown as `—` and a plot gap.
    pub calc: fn(&Window<'_>) -> Option<f64>,
}

/// What a formula can read: current values and changes over the rate window.
pub struct Window<'a> {
    store: &'a Store,
}

impl<'a> Window<'a> {
    pub(crate) fn new(store: &'a Store) -> Window<'a> {
        Window { store }
    }

    /// A counter's per-second rate.
    pub fn rate(&self, metric: &Metric) -> Option<f64> {
        self.store.latest(metric)
    }

    /// A counter's raw change over the rate window.
    pub fn delta(&self, metric: &Metric) -> Option<f64> {
        self.store.delta(metric)
    }

    /// A gauge's value.
    pub fn gauge(&self, metric: &Metric) -> Option<f64> {
        self.store.latest(metric)
    }

    /// A histogram's `q` quantile over the last minute.
    pub fn quantile(&self, buckets: &Metric, q: f64) -> Option<f64> {
        self.store.quantile(buckets, q)
    }

    /// `delta(num) / delta(den)`; `None` while the denominator did not move.
    pub fn ratio(&self, num: &Metric, den: &Metric) -> Option<f64> {
        let den = self.delta(den)?;
        if den == 0.0 {
            return None;
        }
        Some(self.delta(num)? / den)
    }

    /// `ratio`, but 0 while the denominator did not move.
    pub fn ratio_or_zero(&self, num: &Metric, den: &Metric) -> Option<f64> {
        let (num, den) = (self.delta(num)?, self.delta(den)?);
        Some(if den == 0.0 { 0.0 } else { num / den })
    }
}
