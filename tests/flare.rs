//! `FlareSource` over real HTTP against a fake server on a loopback port:
//! a good answer, a refused port, a wrong server and a truncated body.

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
};

use flare_top::{
    cli::FlareUrl,
    flare::{metrics, source::FlareSource},
    model::{batch::Batch, source::Source, source::SourceError},
};

const FIXTURE: &str = include_str!("fixtures/metrics.txt");

/// Serves `answer(path)` for each request until the test ends, one request per
/// connection, and records the request lines.
fn serve(answer: fn(&str) -> String) -> (FlareUrl, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("an address").port();
    let (seen, requests) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let Some((path, headers)) = read_request(&stream) else {
                continue;
            };
            let _ = seen.send(format!("{path} {headers}"));
            let mut stream = stream;
            let _ = stream.write_all(answer(&path).as_bytes());
        }
    });
    let url = FlareUrl::parse(&format!("127.0.0.1:{port}")).expect("a valid URL");
    (url, requests)
}

/// The request path and the headers joined with `;`.
fn read_request(stream: &TcpStream) -> Option<(String, String)> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let path = first.split_whitespace().nth(1)?.to_owned();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end().to_owned();
        if line.is_empty() {
            break;
        }
        headers.push(line);
    }
    Some((path, headers.join(";")))
}

fn http(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn poll(source: &mut FlareSource) -> Result<Batch, SourceError> {
    let mut batch = Batch::default();
    source.poll(&mut batch).map(|()| batch)
}

#[test]
fn a_flare_server_answers() {
    let (url, requests) = serve(|path| {
        if path == "/v1/models" {
            http(
                "200 OK",
                "application/json",
                r#"{"data":[{"id":"m","root":"org/model"}]}"#,
            )
        } else {
            http("200 OK", "text/plain; version=0.0.4", FIXTURE)
        }
    });
    let mut source = FlareSource::new(&url, Some("secret".to_owned()));
    let batch = poll(&mut source).expect("the poll succeeds");
    assert_eq!(batch.value(&metrics::GENERATED_TOKENS), Some(322_237.0));
    let first = requests.recv().expect("a /metrics request");
    assert!(first.starts_with("/metrics?format=prometheus "), "{first}");
    assert!(
        !first.contains("Authorization"),
        "the key is never sent to /metrics: {first}"
    );
    let second = requests.recv().expect("a /v1/models request");
    assert!(second.starts_with("/v1/models "), "{second}");
    assert!(second.contains("Bearer secret"), "{second}");
}

#[test]
fn a_refused_port_is_unreachable() {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("an address")
        .port();
    let url = FlareUrl::parse(&format!("127.0.0.1:{port}")).expect("a valid URL");
    let error = poll(&mut FlareSource::new(&url, None))
        .err()
        .expect("the poll fails");
    assert_eq!(
        error,
        SourceError::Unreachable(format!(
            "cannot reach http://127.0.0.1:{port}/metrics: connection refused"
        ))
    );
}

#[test]
fn a_web_server_is_not_flare() {
    let (url, _) = serve(|_| {
        http(
            "404 Not Found",
            "text/html",
            "<html><body>Not Found</body></html>",
        )
    });
    let error = poll(&mut FlareSource::new(&url, None))
        .err()
        .expect("the poll fails");
    assert!(
        matches!(&error, SourceError::Malformed(m) if m.ends_with("returned 404: this does not look like a Flare server")),
        "{error}"
    );
}

#[test]
fn a_truncated_body_is_an_error_not_a_partial_sample() {
    let (url, _) = serve(|_| {
        let body = &FIXTURE[..200];
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            FIXTURE.len()
        )
    });
    let error = poll(&mut FlareSource::new(&url, None))
        .err()
        .expect("the poll fails");
    assert!(
        matches!(&error, SourceError::Unreachable(m) if m.starts_with("cannot reach")),
        "{error}"
    );
}
