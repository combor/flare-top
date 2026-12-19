//! One thread per source. Each poll is timed and stamped at the midpoint of its
//! request; a panic inside a poll becomes an error instead of ending the
//! thread; polls start one period apart (fixed delay, no catch-up burst).

use std::{
    collections::VecDeque,
    io,
    panic::{self, AssertUnwindSafe},
    sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError},
    thread,
    time::{Duration, Instant},
};

use super::{
    batch::{Batch, SourceEvent},
    source::{Source, SourceError},
};

/// Crashes within this window that make a source `Unavailable`.
const CRASH_WINDOW: Duration = Duration::from_secs(60);
/// The crash that stops a source.
const CRASH_LIMIT: usize = 3;

/// Stops its source's thread when dropped (the thread is never joined: a poll
/// that hangs must not block exit).
pub struct Handle {
    _stop: mpsc::Sender<()>,
}

/// Starts a thread that polls `source` every `source.period(tick)` and sends
/// each result. A full channel drops the sample; an `Unavailable` result is
/// sent with a blocking send and ends the thread.
pub fn spawn<M>(source: Box<dyn Source>, tick: Duration, tx: SyncSender<M>) -> io::Result<Handle>
where
    M: From<SourceEvent> + Send + 'static,
{
    let (stop, stopped) = mpsc::channel::<()>();
    let name = format!("source-{}", source.name());
    thread::Builder::new().name(name).spawn(move || {
        let mut source = source;
        let period = source.period(tick);
        let mut crashes = VecDeque::new();
        loop {
            let event = step(source.as_mut(), &mut crashes);
            let started = event.at - event.latency / 2;
            if matches!(event.result, Err(SourceError::Unavailable(_))) {
                let _ = tx.send(M::from(event));
                return;
            }
            if let Err(TrySendError::Disconnected(_)) = tx.try_send(M::from(event)) {
                return;
            }
            match stopped.recv_timeout(period.saturating_sub(started.elapsed())) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    })?;
    Ok(Handle { _stop: stop })
}

/// Polls once, synchronously: `--once`, `--snapshot` and tests.
pub fn poll_once(source: &mut dyn Source) -> SourceEvent {
    step(source, &mut VecDeque::new())
}

fn step(source: &mut dyn Source, crashes: &mut VecDeque<Instant>) -> SourceEvent {
    let name = source.name();
    let t0 = Instant::now();
    let mut batch = Batch::default();
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| source.poll(&mut batch)));
    let latency = t0.elapsed();
    let result = match outcome {
        Ok(Ok(())) => Ok(batch),
        Ok(Err(err)) => Err(err),
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            let now = Instant::now();
            crashes.push_back(now);
            while crashes
                .front()
                .is_some_and(|t| now.duration_since(*t) > CRASH_WINDOW)
            {
                crashes.pop_front();
            }
            if crashes.len() >= CRASH_LIMIT {
                Err(SourceError::Unavailable(format!(
                    "{name} crashed {CRASH_LIMIT} times in a minute: {message}"
                )))
            } else {
                Err(SourceError::Unreachable(format!(
                    "{name} crashed: {message}"
                )))
            }
        }
    };
    SourceEvent {
        source: name,
        at: t0 + latency / 2,
        latency,
        result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::metric::{Metric, Unit};

    const VALUE: Metric = Metric::gauge("test_value", "VALUE", Unit::Count);

    struct Scripted {
        steps: Vec<Result<f64, &'static str>>,
    }

    impl Source for Scripted {
        fn name(&self) -> &'static str {
            "scripted"
        }
        fn metrics(&self) -> &'static [&'static Metric] {
            &[&VALUE]
        }
        fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError> {
            match self.steps.remove(0) {
                Ok(v) => {
                    out.push(&VALUE, v);
                    Ok(())
                }
                Err(msg) => panic!("{msg}"),
            }
        }
    }

    #[test]
    fn a_poll_is_stamped_at_its_midpoint() {
        let mut source = Scripted {
            steps: vec![Ok(4.0)],
        };
        let before = Instant::now();
        let event = poll_once(&mut source);
        assert_eq!(event.source, "scripted");
        assert!(event.at >= before);
        assert_eq!(event.result.map(|b| b.value(&VALUE)), Ok(Some(4.0)));
    }

    #[test]
    fn panics_become_errors_and_the_third_in_a_minute_stops_the_source() {
        let mut source = Scripted {
            steps: vec![Err("boom"), Err("boom"), Err("boom")],
        };
        let mut crashes = VecDeque::new();
        let results: Vec<_> = (0..3)
            .map(|_| step(&mut source, &mut crashes).result.err())
            .collect();
        assert_eq!(
            results[0],
            Some(SourceError::Unreachable(
                "scripted crashed: boom".to_owned()
            ))
        );
        assert!(matches!(results[1], Some(SourceError::Unreachable(_))));
        assert!(
            matches!(results[2], Some(SourceError::Unavailable(ref m)) if m.contains("3 times"))
        );
    }

    #[test]
    fn the_thread_sends_until_the_handle_is_dropped() {
        let (tx, rx) = mpsc::sync_channel::<SourceEvent>(8);
        let source = Scripted {
            steps: (0..100).map(|i| Ok(f64::from(i))).collect(),
        };
        let handle =
            spawn(Box::new(source), Duration::from_millis(5), tx).expect("the thread starts");
        let first = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("a first sample");
        assert!(first.result.is_ok());
        drop(handle);
        let drained: Vec<_> = rx.iter().collect();
        assert!(
            drained.len() < 99,
            "the thread stops after the handle is dropped"
        );
    }
}
