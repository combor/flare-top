//! Flare: its metrics, the `/metrics` scanner, the HTTP source, derived
//! figures, the Overview ledger and plots, the Server page, and the header
//! status.

pub mod alarms;
pub mod derived;
pub mod fetch;
pub mod ledger;
pub mod metrics;
pub mod panels;
pub mod prom;
pub mod server;
pub mod source;

use std::time::Duration;

use crate::{
    cli::FlareUrl,
    feature::Feature,
    model::{
        source::{Source, SourceError},
        store::{Health, Store},
    },
};

use metrics::{ACTIVE_REQUESTS, SLEEPING, UPTIME};
use source::{FlareSource, ModelInfo, NAME};

/// How long `↻ restarted` shows after a restart.
const RESTART_CHIP: Duration = Duration::from_secs(10);

/// Flare's contribution: its HTTP source, derived figures and panels.
pub fn feature(url: &FlareUrl, api_key: Option<String>) -> Feature {
    feature_with(Box::new(FlareSource::new(url, api_key)))
}

/// The same contribution around another source (`--demo`).
pub fn feature_with(source: Box<dyn Source>) -> Feature {
    Feature {
        sources: vec![source],
        derived: derived::derived(),
        alarms: alarms::alarms(),
        panels: panels::panels()
            .into_iter()
            .chain(server::panels())
            .collect(),
    }
}

/// The header badge, in precedence order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// No Flare sample yet.
    Connecting,
    /// The last poll failed; failing for this long.
    Unreachable(Duration),
    /// `flare_sleeping` is 1.
    Sleeping,
    /// Requests are active.
    Running,
    /// Idle and awake.
    Ready,
}

/// Everything the header and footer say about Flare.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// The badge.
    pub badge: Badge,
    /// Server uptime in seconds.
    pub uptime: Option<f64>,
    /// Model name from `/v1/models`.
    pub model: Option<String>,
    /// Latency of the last good poll.
    pub latency: Option<Duration>,
    /// The last poll took longer than the interval.
    pub slow: bool,
    /// Restarted within the last 10 s.
    pub restarted: bool,
    /// Why the last poll failed, while failing.
    pub error: Option<SourceError>,
}

/// Reads Flare's state from the store.
pub fn status(store: &Store, interval: Duration) -> Status {
    let now = store.now();
    let (badge, latency, error) = match store.health(NAME) {
        Health::Pending => (Badge::Connecting, None, None),
        Health::Failing { since, error, .. } => (
            Badge::Unreachable(now.saturating_duration_since(since)),
            None,
            Some(error),
        ),
        Health::Ok { latency, .. } => {
            let badge = if store.latest(&SLEEPING).is_some_and(|v| v >= 1.0) {
                Badge::Sleeping
            } else if store.latest(&ACTIVE_REQUESTS).is_some_and(|v| v > 0.0) {
                Badge::Running
            } else {
                Badge::Ready
            };
            (badge, Some(latency), None)
        }
    };
    Status {
        badge,
        uptime: store.latest(&UPTIME),
        model: store.fact::<ModelInfo>().and_then(|m| m.name.clone()),
        latency,
        slow: latency.is_some_and(|l| l > interval),
        restarted: store
            .restarted(NAME)
            .is_some_and(|t| now.saturating_duration_since(t) < RESTART_CHIP),
        error,
    }
}
