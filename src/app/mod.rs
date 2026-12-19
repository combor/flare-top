//! The application: a resolved `Config` in, the terminal UI out.
//!
//! One UI thread owns all state. Source, input and signal threads send `Msg`s
//! over one bounded channel; the loop blocks until a message or the next tick,
//! and redraws only when something changed.

pub mod draw;
pub mod terminal;

use std::{
    io::{self, IsTerminal},
    process::ExitCode,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
};

use crate::{
    cli::{ColorChoice, Config, Mode, ThemeChoice},
    feature::Feature,
    flare,
    model::{batch::SourceEvent, runner, source::Source, store::Store},
    ui::theme::{Depth, FLARE, Look, Theme, detect_depth},
};

use terminal::Screen;

/// Shortest time between two frames.
const MIN_FRAME: Duration = Duration::from_millis(33);
/// The redraw period when nothing else happens: the clock and the badge timer.
const TICK: Duration = Duration::from_secs(1);
/// Messages the channel holds before sources drop samples.
const CHANNEL: usize = 64;

/// Everything the UI thread reacts to.
pub enum Msg {
    /// A key press or repeat.
    Key(KeyEvent),
    /// The terminal changed size.
    Resize(u16, u16),
    /// A signal or failed input asks the app to stop.
    Quit,
    /// A poll result.
    Source(SourceEvent),
}

impl From<SourceEvent> for Msg {
    fn from(event: SourceEvent) -> Msg {
        Msg::Source(event)
    }
}

/// The wall clock for the header: local `HH:MM`. Tests pass a fixed one.
pub type Clock = fn() -> String;

/// Local time as `HH:MM`.
pub fn local_time() -> String {
    jiff::ZonedDateTime::now().strftime("%H:%M").to_string()
}

/// UI state, owned by the UI thread.
pub struct App {
    store: Store,
    authority: String,
    interval: Duration,
    interval_text: String,
    clock: Clock,
    theme: Theme,
    worker_panic: Option<String>,
    quit: bool,
}

impl App {
    /// An app for `config` over `store`, drawn with `theme`, reading the time from `clock`.
    pub fn new(config: &Config, theme: Theme, clock: Clock, store: Store) -> App {
        App {
            store,
            authority: config.url.authority().to_owned(),
            interval: config.interval,
            interval_text: format!("every {} s", seconds(config.interval)),
            clock,
            theme,
            worker_panic: None,
            quit: false,
        }
    }

    /// Applies one message; returns whether the screen needs a redraw.
    pub fn update(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Quit => {
                self.quit = true;
                false
            }
            Msg::Resize(..) => true,
            Msg::Source(event) => {
                self.store.ingest(event);
                true
            }
            Msg::Key(key) => {
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
                    || (ctrl && key.code == KeyCode::Char('c'))
                {
                    self.quit = true;
                }
                false
            }
        }
    }

    /// Whether the user or a signal asked to stop.
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Moves the store's clock to `now`: staleness and the badge timer.
    pub fn advance(&mut self, now: Instant) {
        self.store.advance(now);
    }

    /// The store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Records the last panic on another thread, shown in the hint bar.
    pub fn set_worker_panic(&mut self, message: Option<String>) {
        self.worker_panic = message;
    }

    /// Draws the whole screen into `frame`.
    pub fn view(&self, frame: &mut Frame) {
        let area = frame.area();
        draw::render(self, area, frame.buffer_mut());
    }
}

/// `1.0`, `0.5`, `0.25`, `60.0`: at least one decimal, no trailing zeros.
fn seconds(interval: Duration) -> String {
    let secs = interval.as_secs_f64();
    if secs.fract() == 0.0 {
        format!("{secs:.1}")
    } else {
        format!("{secs}")
    }
}

/// Every module's contribution, in one explicit list.
fn features(config: &Config) -> Vec<Feature> {
    let api_key = config.api_key.as_ref().map(|key| key.expose().to_owned());
    vec![flare::feature(&config.url, api_key)]
}

/// Runs flare-top; the exit code follows docs/design.md section 7.1.
pub fn run(config: &Config) -> ExitCode {
    if let Some(flag) = unbuilt(config) {
        return fail(&format!("{flag} is not built yet"));
    }
    let env = |key: &str| std::env::var(key).ok();
    if let Err(why) = check_terminal(&env) {
        return fail(&format!(
            "{why}; the full-screen view needs a terminal, and the plain-text report (--once) is not built yet"
        ));
    }
    let (depth, _why) = detect_depth(forced_depth(config.color), &env);
    let look = match config.theme {
        ThemeChoice::Terminal => Look::Terminal,
        ThemeChoice::Flare => Look::Flare,
    };
    // Colour decisions are made here, not by crossterm: under NO_COLOR it would
    // otherwise emit resets that cancel bold and reverse.
    ratatui::crossterm::style::force_color_output(true);

    let mut sources: Vec<Box<dyn Source>> = Vec::new();
    let (mut derived, mut alarms) = (Vec::new(), Vec::new());
    for feature in features(config) {
        sources.extend(feature.sources);
        derived.extend(feature.derived);
        alarms.extend(feature.alarms);
    }
    let store = Store::new(config.interval, derived, alarms);
    let mut app = App::new(
        config,
        Theme::resolve(&FLARE, depth, look),
        local_time,
        store,
    );
    match monitor(&mut app, sources, config.interval) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => fail(&format!("terminal error: {err}")),
    }
}

#[expect(
    clippy::print_stderr,
    reason = "runs only when the terminal UI is not up"
)]
fn fail(message: &str) -> ExitCode {
    eprintln!("flare-top: {message}");
    ExitCode::FAILURE
}

fn unbuilt(config: &Config) -> Option<&'static str> {
    match config.mode {
        Mode::Once { .. } => Some("--once"),
        Mode::Snapshot { .. } => Some("--snapshot"),
        Mode::Monitor if config.demo.is_some() => Some("--demo"),
        Mode::Monitor => None,
    }
}

fn check_terminal(env: &dyn Fn(&str) -> Option<String>) -> Result<(), &'static str> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("stdin or stdout is not a terminal");
    }
    match env("TERM").as_deref() {
        None | Some("") => Err("TERM is not set"),
        Some("dumb") => Err("TERM is dumb"),
        Some(_) => Ok(()),
    }
}

fn forced_depth(color: ColorChoice) -> Option<Depth> {
    match color {
        ColorChoice::Auto => None,
        ColorChoice::TrueColor => Some(Depth::TrueColor),
        ColorChoice::Xterm256 => Some(Depth::Xterm256),
        ColorChoice::Ansi16 => Some(Depth::Ansi16),
        ColorChoice::Never => Some(Depth::Mono),
    }
}

fn monitor(app: &mut App, sources: Vec<Box<dyn Source>>, interval: Duration) -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel(CHANNEL);
    terminal::install_panic_hook();
    terminal::spawn_signals(tx.clone())?;
    let mut screen = Screen::enter()?;
    terminal::spawn_input(tx.clone())?;
    // Each handle stops its source's thread when dropped, at the end of this function.
    let _handles = sources
        .into_iter()
        .map(|source| runner::spawn(source, interval, tx.clone()))
        .collect::<io::Result<Vec<_>>>()?;
    drop(tx);
    let result = event_loop(&mut screen, app, &rx);
    drop(screen);
    result
}

fn event_loop(screen: &mut Screen, app: &mut App, rx: &Receiver<Msg>) -> io::Result<()> {
    let mut dirty = true;
    let mut last_draw: Option<Instant> = None;
    let mut next_tick = Instant::now() + TICK;
    while !app.quit_requested() {
        if dirty && last_draw.is_none_or(|t| t.elapsed() >= MIN_FRAME) {
            app.advance(Instant::now());
            app.set_worker_panic(terminal::last_panic());
            screen.draw(|frame| app.view(frame))?;
            if last_draw.is_none() {
                crash_switch();
            }
            dirty = false;
            last_draw = Some(Instant::now());
        }
        let wake = match (dirty, last_draw) {
            (true, Some(t)) => t + MIN_FRAME,
            _ => next_tick,
        };
        match rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
            Ok(msg) => {
                dirty |= app.update(msg);
                while let Ok(msg) = rx.try_recv() {
                    dirty |= app.update(msg);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if Instant::now() >= next_tick {
            dirty = true;
            next_tick = Instant::now() + TICK;
        }
    }
    Ok(())
}

/// Debug builds only: `FLARE_TOP_CRASH=ui` panics on the UI thread after the
/// first frame, `FLARE_TOP_CRASH=thread` panics on another thread. `tests/pty.sh`
/// uses it to check that the terminal is restored.
#[cfg(debug_assertions)]
fn crash_switch() {
    match std::env::var("FLARE_TOP_CRASH").as_deref() {
        Ok("ui") => panic!("crash test on the UI thread"),
        Ok("thread") => {
            let _ = std::thread::Builder::new()
                .name("crash-test".to_owned())
                .spawn(|| panic!("crash test on a worker thread"));
        }
        _ => {}
    }
}

#[cfg(not(debug_assertions))]
fn crash_switch() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_text() {
        let cases = [
            (1000, "1.0"),
            (500, "0.5"),
            (250, "0.25"),
            (200, "0.2"),
            (60_000, "60.0"),
            (1500, "1.5"),
        ];
        for (ms, expected) in cases {
            assert_eq!(seconds(Duration::from_millis(ms)), expected, "{ms} ms");
        }
    }

    #[test]
    fn unbuilt_modes_are_named() {
        let parse = |args: &[&str]| {
            let argv = std::iter::once("flare-top").chain(args.iter().copied());
            Config::parse_from(argv, |_| None).unwrap()
        };
        assert_eq!(unbuilt(&parse(&[])), None);
        assert_eq!(unbuilt(&parse(&["--once"])), Some("--once"));
        assert_eq!(
            unbuilt(&parse(&["--snapshot", "80x24"])),
            Some("--snapshot")
        );
        assert_eq!(unbuilt(&parse(&["--demo"])), Some("--demo"));
    }
}
