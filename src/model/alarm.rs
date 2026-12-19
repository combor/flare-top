//! Alarms: a rule plus debounce settings. The debounce state lives in the
//! `Store`, which evaluates every alarm after each update.

use std::time::Duration;

use super::{
    metric::{Instance, Metric},
    store::Store,
};

/// How bad a state is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Severity {
    /// Nothing to say.
    Quiet,
    /// Worth a look (gold `▲`).
    Notice,
    /// Something is wrong (red, reverse badge).
    Alert,
}

/// A rule evaluated once per instance of `over` after every store update.
pub struct Alarm {
    /// Unique name; panels ask `store.active(name, &instance)`.
    pub name: &'static str,
    /// The severity while raised.
    pub level: Severity,
    /// The metric whose instances the rule is evaluated for.
    pub over: &'static Metric,
    /// Consecutive true evaluations before it is raised.
    pub raise_after: u8,
    /// How long it stays raised after the rule turns false.
    pub hold: Duration,
    /// The rule.
    pub test: fn(&Store, &Instance) -> bool,
}
