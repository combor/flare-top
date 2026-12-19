//! A source of figures: Flare over HTTP, GPUs over NVML, anything else.

use std::{fmt, time::Duration};

use super::{batch::Batch, metric::Metric};

/// Something that can be polled for figures. Object safe, and `Send` so it can
/// move to its own thread.
pub trait Source: Send + 'static {
    /// A short name, unique among sources (`"flare"`).
    fn name(&self) -> &'static str;

    /// The metrics this source can produce.
    fn metrics(&self) -> &'static [&'static Metric];

    /// Whether `--once` fails when this source produced nothing.
    fn essential(&self) -> bool {
        false
    }

    /// Time between polls; the default is the global interval.
    fn period(&self, tick: Duration) -> Duration {
        tick
    }

    /// Reads once into `out`. May block, but must bound itself (an HTTP
    /// timeout); must not print or read the clock.
    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError>;
}

/// Why a poll produced nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// Could not reach it, or it crashed; try again next interval.
    Unreachable(String),
    /// Reached it, but the answer made no sense; try again.
    Malformed(String),
    /// Will never work here, or crashed three times in a minute: stop polling.
    Unavailable(String),
}

impl SourceError {
    /// The message without its kind.
    pub fn message(&self) -> &str {
        match self {
            SourceError::Unreachable(m)
            | SourceError::Malformed(m)
            | SourceError::Unavailable(m) => m,
        }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}
