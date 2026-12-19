//! flare-top: a full-screen terminal monitor for a Flare inference server and
//! its NVIDIA GPUs.
//!
//! The crate is a library plus a thin binary (`src/main.rs`), so the tests in
//! `tests/` can reach every module. `docs/design.md` describes the whole design;
//! this build contains its first milestone, the command line.

pub mod cli;

use std::process::ExitCode;

/// Runs flare-top with a resolved configuration.
///
/// The monitor, `--once`, `--snapshot` and `--demo` arrive in later milestones
/// (`docs/design.md`, section 9). This build says so and exits with status 1.
#[expect(clippy::print_stderr, reason = "runs before any terminal UI exists")]
pub fn run(config: &cli::Config) -> ExitCode {
    eprintln!(
        "flare-top {}: this build contains only the command line (milestone M0a); \
         it would watch {} every {:.1} s.",
        env!("CARGO_PKG_VERSION"),
        config.url,
        config.interval.as_secs_f64(),
    );
    ExitCode::FAILURE
}
