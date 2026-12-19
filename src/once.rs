//! `--once`: sample every source, print the plain-text report, exit. Also
//! what flare-top does when it has no terminal.

use std::{
    io::{self, Write},
    process::ExitCode,
};

use crate::{
    app::{self, App},
    cli::Config,
    ui::theme::{Depth, FLARE, Look, Theme},
};

/// Prints the report (with diagnostics when `verbose`); exits 1 when no
/// essential source produced a sample.
pub fn run(config: &Config, verbose: bool) -> ExitCode {
    let parts = app::sample(config);
    let theme = Theme::resolve(&FLARE, Depth::Mono, Look::Terminal);
    let mut app = App::new(config, theme, app::local_time, parts.store, parts.panels);
    let env = |key: &str| std::env::var(key).ok();
    app::describe_setup(&mut app, config, &env);
    let text = app.report(verbose);
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        // A reader that stops early (`| head`) is not an error.
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => {}
        Err(err) => return failure(&format!("cannot write the report: {err}")),
    }
    if app.essential_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[expect(clippy::print_stderr, reason = "no terminal UI is up")]
fn failure(message: &str) -> ExitCode {
    eprintln!("flare-top: {message}");
    ExitCode::FAILURE
}
