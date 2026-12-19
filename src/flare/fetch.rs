//! HTTP GET against Flare. `FlareSource` takes a `Fetch` closure, so tests and
//! `--demo` can answer without a server.

use std::{io::ErrorKind, time::Duration};

/// Every request ends within this, including the body.
pub const TIMEOUT: Duration = Duration::from_secs(2);
/// Connecting gives up after this.
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(750);
/// Bodies larger than this are refused.
pub const BODY_LIMIT: u64 = 4 * 1024 * 1024;

/// A response: status and body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// HTTP status code.
    pub status: u16,
    /// The body as text.
    pub body: String,
}

/// GETs `path` (such as `/metrics?format=prometheus`) relative to the base URL,
/// with an optional Bearer key. The error is a short reason such as
/// `connection refused`.
pub type Fetch = Box<dyn FnMut(&str, Option<&str>) -> Result<Response, String> + Send>;

/// A `Fetch` over plain HTTP/1.1 with one keep-alive connection. No proxy (a
/// loopback poll must never go through `$http_proxy`), no redirects, and every
/// status is returned for the caller to judge.
pub fn http(base: &str) -> Fetch {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(concat!("flare-top/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let base = base.to_owned();
    Box::new(move |path, bearer| {
        let mut request = agent.get(format!("{base}{path}"));
        if let Some(key) = bearer {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = request.call().map_err(|e| reason(&e))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_string()
            .map_err(|e| reason(&e))?;
        Ok(Response { status, body })
    })
}

fn reason(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Io(e) => match e.kind() {
            ErrorKind::ConnectionRefused => "connection refused".to_owned(),
            ErrorKind::ConnectionReset => "connection reset".to_owned(),
            ErrorKind::TimedOut => "timed out".to_owned(),
            _ => e.to_string(),
        },
        ureq::Error::Timeout(_) => format!("no answer within {} s", TIMEOUT.as_secs()),
        ureq::Error::HostNotFound => "host not found".to_owned(),
        ureq::Error::ConnectionFailed => "connection failed".to_owned(),
        ureq::Error::BodyExceedsLimit(_) => {
            format!("the response is larger than {} MiB", BODY_LIMIT >> 20)
        }
        other => other.to_string(),
    }
}
