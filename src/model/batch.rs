//! What one poll produces.

use std::{
    any::{Any, TypeId},
    time::{Duration, Instant},
};

use super::{
    metric::{Instance, Metric},
    source::SourceError,
};

/// One value read for one instance of a metric.
#[derive(Clone, Debug)]
pub struct Reading {
    /// The figure.
    pub metric: &'static Metric,
    /// Which series of it.
    pub instance: Instance,
    /// The value; for a counter, the raw total.
    pub value: f64,
}

/// A fact as stored: its type and the value.
pub(crate) type Fact = (TypeId, Box<dyn Any + Send>);

/// The readings, facts and boot id of one poll.
#[derive(Default)]
pub struct Batch {
    readings: Vec<Reading>,
    facts: Vec<Fact>,
    boot_id: Option<u64>,
}

impl Batch {
    /// Adds a value for the whole metric.
    pub fn push(&mut self, metric: &'static Metric, value: f64) -> &mut Batch {
        self.push_at(metric, Instance::Whole, value)
    }

    /// Adds a value for one instance.
    pub fn push_at(
        &mut self,
        metric: &'static Metric,
        instance: Instance,
        value: f64,
    ) -> &mut Batch {
        self.readings.push(Reading {
            metric,
            instance,
            value,
        });
        self
    }

    /// Adds a non-numeric fact (a model name, a GPU list). A fact replaces the
    /// previous fact of the same type.
    pub fn fact<T: Any + Send>(&mut self, value: T) -> &mut Batch {
        self.facts.push((TypeId::of::<T>(), Box::new(value)));
        self
    }

    /// Sets the source's boot id; a change restarts its rate baselines.
    pub fn boot_id(&mut self, id: u64) -> &mut Batch {
        self.boot_id = Some(id);
        self
    }

    /// The readings, in push order.
    pub fn readings(&self) -> &[Reading] {
        &self.readings
    }

    /// The boot id, if the source set one.
    pub fn boot(&self) -> Option<u64> {
        self.boot_id
    }

    /// The value pushed for the whole metric, if any (the last one wins).
    pub fn value(&self, metric: &Metric) -> Option<f64> {
        self.readings
            .iter()
            .rev()
            .find(|r| r.metric.id == metric.id && r.instance == Instance::Whole)
            .map(|r| r.value)
    }

    /// Whether nothing was read.
    pub fn is_empty(&self) -> bool {
        self.readings.is_empty() && self.facts.is_empty()
    }

    pub(crate) fn into_parts(self) -> (Vec<Reading>, Vec<Fact>, Option<u64>) {
        (self.readings, self.facts, self.boot_id)
    }
}

/// One poll's result, as the runner sends it.
pub struct SourceEvent {
    /// The source's name.
    pub source: &'static str,
    /// The midpoint of the request: the time the values belong to.
    pub at: Instant,
    /// How long the poll took.
    pub latency: Duration,
    /// What it read, or why it could not.
    pub result: Result<Batch, SourceError>,
}
