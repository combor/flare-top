//! The `flare-top` binary: parse the command line, then run.

use std::process::ExitCode;

fn main() -> ExitCode {
    let config = flare_top::cli::Config::from_process();
    flare_top::app::run(&config)
}
