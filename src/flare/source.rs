//! `FlareSource`: polls `/metrics`, tracks restarts, and asks `/v1/models` for
//! the model name and slot count.

use serde_json::Value;

use crate::{
    cli::FlareUrl,
    model::{
        batch::Batch,
        metric::Metric,
        source::{Source, SourceError},
    },
};

use super::{
    fetch::{self, Fetch},
    metrics::{ALL, PROCESS_START, SPECULATIVE_DRAFT_TOKENS, SPECULATIVE_ROUNDS, UPTIME},
    prom::Scanner,
};

/// The source's name in the store.
pub const NAME: &str = "flare";

/// A start time that moves forward by more than this is a restart; less is
/// clock jitter (the start time follows the wall clock).
const BOOT_TOLERANCE_SECS: f64 = 5.0;

/// What `/v1/models` says; empty when it could not be read (a 401 included).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelInfo {
    /// `root` of each card (else `id`), joined with ` + `.
    pub name: Option<String>,
    /// The exact request-slot total.
    pub max_concurrency: Option<u64>,
    /// The longest context the model accepts.
    pub max_model_len: Option<u64>,
}

/// Polls one Flare server.
pub struct FlareSource {
    fetch: Fetch,
    scanner: Scanner,
    base: String,
    api_key: Option<String>,
    models_due: bool,
    model: ModelInfo,
    boot: BootTracker,
}

impl FlareSource {
    /// A source for `url` over HTTP; `api_key` is sent only to `/v1/*`.
    pub fn new(url: &FlareUrl, api_key: Option<String>) -> FlareSource {
        FlareSource::with_fetch(url.as_str(), fetch::http(url.as_str()), api_key)
    }

    /// A source that answers through `fetch`; `base` is shown in messages.
    pub fn with_fetch(base: &str, fetch: Fetch, api_key: Option<String>) -> FlareSource {
        FlareSource {
            fetch,
            scanner: Scanner::new(ALL),
            base: base.to_owned(),
            api_key,
            models_due: true,
            model: ModelInfo::default(),
            boot: BootTracker::default(),
        }
    }

    fn metrics_failed(&mut self, error: SourceError) -> Result<(), SourceError> {
        self.models_due = true;
        Err(error)
    }

    fn probe_models(&mut self) -> ModelInfo {
        match (self.fetch)("/v1/models", self.api_key.as_deref()) {
            Ok(response) if response.status == 200 => parse_models(&response.body),
            _ => ModelInfo::default(),
        }
    }
}

impl Source for FlareSource {
    fn name(&self) -> &'static str {
        NAME
    }

    fn metrics(&self) -> &'static [&'static Metric] {
        ALL
    }

    fn essential(&self) -> bool {
        true
    }

    fn poll(&mut self, out: &mut Batch) -> Result<(), SourceError> {
        let url = format!("{}/metrics", self.base);
        let response = match (self.fetch)("/metrics?format=prometheus", None) {
            Ok(response) => response,
            Err(reason) => {
                return self.metrics_failed(SourceError::Unreachable(format!(
                    "cannot reach {url}: {reason}"
                )));
            }
        };
        if response.status != 200 {
            return self.metrics_failed(SourceError::Malformed(format!(
                "{url} returned {}: this does not look like a Flare server",
                response.status
            )));
        }
        let stats = self.scanner.scan(&response.body, out);
        if stats.matched == 0 {
            return self.metrics_failed(SourceError::Malformed(format!(
                "{url} has no Flare metrics: this does not look like a Flare server"
            )));
        }
        // The rounds family is absent until the first speculative round and on a
        // non-speculative model; the draft-tokens gauge is always there.
        if out.value(&SPECULATIVE_DRAFT_TOKENS).is_some()
            && out.value(&SPECULATIVE_ROUNDS).is_none()
        {
            out.push(&SPECULATIVE_ROUNDS, 0.0);
        }
        let previous = self.boot.id;
        let boot = self
            .boot
            .observe(out.value(&PROCESS_START), out.value(&UPTIME));
        if boot != previous {
            self.models_due = true;
        }
        out.boot_id(boot);
        if self.models_due {
            self.models_due = false;
            self.model = self.probe_models();
        }
        out.fact(self.model.clone());
        out.fact(stats);
        Ok(())
    }
}

/// Turns the start time and uptime into a boot id that changes on a restart.
#[derive(Default)]
struct BootTracker {
    id: u64,
    start: Option<f64>,
    uptime: Option<f64>,
}

impl BootTracker {
    fn observe(&mut self, start: Option<f64>, uptime: Option<f64>) -> u64 {
        let moved = matches!((self.start, start), (Some(old), Some(new)) if new - old > BOOT_TOLERANCE_SECS);
        let fell = matches!((self.uptime, uptime), (Some(old), Some(new)) if new < old);
        if moved || fell {
            self.id += 1;
        }
        if start.is_some_and(f64::is_finite) {
            self.start = start;
        }
        if uptime.is_some_and(f64::is_finite) {
            self.uptime = uptime;
        }
        self.id
    }
}

/// Reads the model name, slot total and context length from `/v1/models`.
pub fn parse_models(body: &str) -> ModelInfo {
    let Ok(json) = serde_json::from_str::<Value>(body) else {
        return ModelInfo::default();
    };
    let cards = json["data"].as_array().cloned().unwrap_or_default();
    let names: Vec<&str> = cards
        .iter()
        .filter_map(|card| card["root"].as_str().or_else(|| card["id"].as_str()))
        .collect();
    let first = cards.first();
    ModelInfo {
        name: (!names.is_empty()).then(|| names.join(" + ")),
        max_concurrency: first.and_then(|c| c["flare"]["max_concurrency"].as_u64()),
        max_model_len: first.and_then(|c| c["max_model_len"].as_u64()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flare::{fetch::Response, metrics, prom::ScanStats};

    const FIXTURE: &str = include_str!("../../tests/fixtures/metrics.txt");
    const MODELS: &str = r#"{"object":"list","data":[{"id":"flash","root":"deepseek-ai/DeepSeek-V4.1-Flash",
        "max_model_len":131072,"flare":{"max_concurrency":8}}]}"#;

    fn answering(metrics: Result<Response, String>, models: Option<Response>) -> Fetch {
        Box::new(move |path, _| {
            if path.starts_with("/v1/models") {
                models
                    .clone()
                    .ok_or_else(|| "connection refused".to_owned())
            } else {
                metrics.clone()
            }
        })
    }

    fn ok(body: &str) -> Response {
        Response {
            status: 200,
            body: body.to_owned(),
        }
    }

    fn poll(source: &mut FlareSource) -> Result<Batch, SourceError> {
        let mut batch = Batch::default();
        source.poll(&mut batch).map(|()| batch)
    }

    #[test]
    fn a_good_poll_reads_metrics_model_and_boot() {
        let fetch = answering(Ok(ok(FIXTURE)), Some(ok(MODELS)));
        let mut source = FlareSource::with_fetch("http://127.0.0.1:8000", fetch, None);
        let batch = poll(&mut source).expect("the poll succeeds");
        assert_eq!(batch.value(&metrics::ACTIVE_REQUESTS), Some(1.0));
        assert_eq!(batch.boot(), Some(0));
        let model = parse_models(MODELS);
        assert_eq!(
            model.name.as_deref(),
            Some("deepseek-ai/DeepSeek-V4.1-Flash")
        );
        assert_eq!(model.max_concurrency, Some(8));
        assert_eq!(model.max_model_len, Some(131_072));
        assert_eq!(source.model, model);
    }

    #[test]
    fn errors_say_what_failed() {
        let cases = [
            (
                Err("connection refused".to_owned()),
                "cannot reach http://h:1/metrics: connection refused",
            ),
            (
                Ok(Response {
                    status: 404,
                    body: "<html>".to_owned(),
                }),
                "http://h:1/metrics returned 404: this does not look like a Flare server",
            ),
            (
                Ok(ok("<html><body>hello</body></html>")),
                "http://h:1/metrics has no Flare metrics: this does not look like a Flare server",
            ),
        ];
        for (answer, message) in cases {
            let mut source = FlareSource::with_fetch("http://h:1", answering(answer, None), None);
            let error = poll(&mut source).err().expect("the poll fails");
            assert_eq!(error.message(), message);
        }
    }

    #[test]
    fn verify_reads_zero_when_only_the_draft_tokens_gauge_is_present() {
        let fetch = answering(
            Ok(ok(
                "flare_speculative_draft_tokens 0\nflare_active_requests 0\n",
            )),
            None,
        );
        let mut source = FlareSource::with_fetch("http://h:1", fetch, None);
        let batch = poll(&mut source).expect("the poll succeeds");
        assert_eq!(batch.value(&metrics::SPECULATIVE_ROUNDS), Some(0.0));
    }

    #[test]
    fn restarts_change_the_boot_id_and_jitter_does_not() {
        let mut boot = BootTracker::default();
        assert_eq!(boot.observe(Some(1000.0), Some(50.0)), 0);
        assert_eq!(boot.observe(Some(1002.0), Some(51.0)), 0, "+2 s jitter");
        assert_eq!(boot.observe(Some(1000.5), Some(52.0)), 0, "-1.5 s jitter");
        assert_eq!(boot.observe(Some(1000.5), Some(3.0)), 1, "uptime fell");
        assert_eq!(
            boot.observe(Some(1900.0), Some(900.0)),
            2,
            "start moved forward"
        );
        assert_eq!(boot.observe(None, None), 2, "missing values change nothing");
    }

    #[test]
    fn models_are_asked_once_and_again_after_a_failure() {
        use std::{
            collections::VecDeque,
            sync::{Arc, Mutex},
        };
        let metrics_answers: VecDeque<Result<Response, String>> = VecDeque::from([
            Ok(ok(FIXTURE)),
            Err("connection refused".to_owned()),
            Ok(ok(FIXTURE)),
            Ok(ok(FIXTURE)),
        ]);
        let script = Arc::new(Mutex::new((metrics_answers, 0_usize)));
        let shared = script.clone();
        let fetch: Fetch = Box::new(move |path, key| {
            let mut state = shared.lock().expect("the script lock");
            if path == "/v1/models" {
                assert_eq!(key, Some("secret"), "the key goes to /v1/* only");
                state.1 += 1;
                return Ok(Response {
                    status: 401,
                    body: String::new(),
                });
            }
            assert_eq!(key, None, "the key never goes to /metrics");
            state.0.pop_front().expect("a scripted answer")
        });
        let asked = || script.lock().expect("the script lock").1;
        let mut source = FlareSource::with_fetch("http://h:1", fetch, Some("secret".to_owned()));

        assert!(poll(&mut source).is_ok());
        assert_eq!(asked(), 1);
        assert_eq!(
            source.model,
            ModelInfo::default(),
            "a 401 means no name, not an error"
        );
        assert!(poll(&mut source).is_err());
        assert!(poll(&mut source).is_ok());
        assert_eq!(asked(), 2, "asked again after the failure");
        assert!(poll(&mut source).is_ok());
        assert_eq!(asked(), 2, "not asked while nothing changes");
    }

    #[test]
    fn scan_stats_are_a_fact() {
        let mut source = FlareSource::with_fetch(
            "http://h:1",
            answering(Ok(ok("x y\nflare_active_requests 1\n")), None),
            None,
        );
        let batch = poll(&mut source).expect("the poll succeeds");
        let mut store = crate::model::store::Store::new(
            std::time::Duration::from_secs(1),
            Vec::new(),
            Vec::new(),
        );
        store.ingest(crate::model::batch::SourceEvent {
            source: NAME,
            at: std::time::Instant::now(),
            latency: std::time::Duration::ZERO,
            result: Ok(batch),
        });
        assert_eq!(store.fact::<ScanStats>().map(|s| s.malformed), Some(1));
    }

    #[test]
    fn several_cards_join_their_names() {
        let body = r#"{"data":[{"id":"a"},{"id":"b","root":"org/b"}]}"#;
        assert_eq!(parse_models(body).name.as_deref(), Some("a + org/b"));
        assert_eq!(parse_models("not json"), ModelInfo::default());
    }
}
