//! flare-top: a full-screen terminal monitor for a Flare inference server and
//! its NVIDIA GPUs.
//!
//! The crate is a library plus a thin binary (`src/main.rs`), so the tests in
//! `tests/` can reach every module. `docs/design.md` describes the design.

pub mod app;
pub mod cli;
pub mod demo;
pub mod feature;
pub mod flare;
pub mod gpu;
pub mod model;
pub mod once;
pub mod snapshot;
pub mod ui;
