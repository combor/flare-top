//! A time series bounded by age, not point count. NaN marks a gap.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// How much history a series keeps.
pub const HISTORY: Duration = Duration::from_secs(120);

/// Points in time order; NaN is a gap.
#[derive(Clone, Debug, Default)]
pub struct Series {
    points: VecDeque<(Instant, f64)>,
}

impl Series {
    /// Appends a point and drops points older than `HISTORY` before it.
    pub fn push(&mut self, at: Instant, value: f64) {
        self.points.push_back((at, value));
        while let Some(&(t, _)) = self.points.front() {
            if at.saturating_duration_since(t) > HISTORY {
                self.points.pop_front();
            } else {
                break;
            }
        }
    }

    /// Appends a gap, unless the series already ends with one.
    pub fn gap(&mut self, at: Instant) {
        if self.points.back().is_some_and(|&(_, v)| !v.is_nan()) {
            self.push(at, f64::NAN);
        }
    }

    /// The newest point, gap or not.
    pub fn last(&self) -> Option<(Instant, f64)> {
        self.points.back().copied()
    }

    /// All points, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = (Instant, f64)> + '_ {
        self.points.iter().copied()
    }

    /// Number of points, gaps included.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether there are no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Drops every point.
    pub fn clear(&mut self) {
        self.points.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_last_120_seconds() {
        let t0 = Instant::now();
        let mut series = Series::default();
        for s in 0..=200 {
            series.push(t0 + Duration::from_secs(s), s as f64);
        }
        let oldest = series.iter().next().map(|(_, v)| v);
        assert_eq!(oldest, Some(80.0));
        assert_eq!(series.len(), 121);
    }

    #[test]
    fn one_gap_at_a_time() {
        let t0 = Instant::now();
        let mut series = Series::default();
        series.gap(t0);
        assert!(series.is_empty(), "no gap before the first point");
        series.push(t0, 1.0);
        series.gap(t0 + Duration::from_secs(1));
        series.gap(t0 + Duration::from_secs(2));
        assert_eq!(series.len(), 2);
        assert!(series.last().is_some_and(|(_, v)| v.is_nan()));
    }
}
