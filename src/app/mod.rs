//! The application: a resolved `Config` in, the terminal UI out.
//!
//! One UI thread owns all state. Source, input and signal threads send `Msg`s
//! over one bounded channel; the loop blocks until a message or the next tick,
//! and redraws only when something changed.

pub mod draw;
pub mod help;
pub mod report;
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
    cli::{ColorChoice, Config, Demo, GpuChoice, GpuSelector, Mode, ThemeChoice},
    demo,
    feature::Feature,
    flare,
    gpu::{self, GpuInventory},
    model::{batch::SourceEvent, runner, source::Source, store::Store},
    once, snapshot,
    ui::{
        glyphs::{self, Glyphs},
        panel::{KeyHint, Page, Panel, UiState},
        theme::{Depth, FLARE, Look, Theme, detect_depth},
    },
};

use terminal::Screen;

/// Shortest time between two frames.
const MIN_FRAME: Duration = Duration::from_millis(33);
/// The redraw period when nothing else happens: the clock and the badge timer.
const TICK: Duration = Duration::from_secs(1);
/// Messages the channel holds before sources drop samples.
const CHANNEL: usize = 64;
/// Seconds of history `--demo` starts with.
const DEMO_HISTORY: u32 = 121;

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
    panels: Vec<Box<dyn Panel>>,
    ui: UiState,
    glyphs: Glyphs,
    authority: String,
    interval: Duration,
    interval_text: String,
    clock: Clock,
    theme: Theme,
    worker_panic: Option<String>,
    quit: bool,
    /// Whether a GPU source runs (not `--no-gpu`, not `--demo=0`).
    gpus: bool,
    /// When the pause began; samples are dropped while paused.
    paused: Option<Instant>,
    /// The help overlay is open.
    help: bool,
    /// What the help overlay and `--once --verbose` report about the setup.
    setup: Setup,
}

/// How flare-top was set up, for the diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The colour depth in use and why it was chosen.
    pub depth: String,
    /// The charset and why.
    pub charset: String,
    /// The Flare URL (no user or password), or the demo.
    pub url: String,
}

impl App {
    /// An app for `config` over `store` and `panels`, drawn with `theme`,
    /// reading the time from `clock`.
    pub fn new(
        config: &Config,
        theme: Theme,
        clock: Clock,
        store: Store,
        panels: Vec<Box<dyn Panel>>,
    ) -> App {
        let authority = if config.demo.is_some() {
            demo::ADDRESS
        } else {
            config.url.authority()
        };
        let depth = format!("{:?}", theme.depth());
        App {
            store,
            panels,
            ui: UiState::default(),
            glyphs: Glyphs::new(if config.ascii {
                glyphs::Charset::Ascii
            } else {
                glyphs::Charset::Unicode
            }),
            authority: authority.to_owned(),
            interval: config.interval,
            interval_text: format!("every {} s", seconds(config.interval)),
            clock,
            theme,
            worker_panic: None,
            quit: false,
            gpus: gpus_on(config),
            paused: None,
            help: false,
            setup: Setup {
                depth,
                charset: "Unicode".to_owned(),
                url: if config.demo.is_some() {
                    "demo (synthetic data, no server)".to_owned()
                } else {
                    config.url.to_string()
                },
            },
        }
    }

    /// Records how the colour depth and charset were chosen, for the diagnostics.
    pub fn set_setup(&mut self, depth: String, charset: String) {
        self.setup.depth = depth;
        self.setup.charset = charset;
    }

    /// Whether samples are being dropped.
    pub fn paused(&self) -> bool {
        self.paused.is_some()
    }

    /// Whether the help overlay is open.
    pub fn help_open(&self) -> bool {
        self.help
    }

    /// Pauses, or resumes at `now`: the store leaves a gap and restarts its
    /// rate baselines, and staleness counts from `now`.
    pub fn toggle_pause(&mut self, now: Instant) {
        match self.paused.take() {
            Some(_) => self.store.resume(now),
            None => self.paused = Some(now),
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
            Msg::Source(_) if self.paused.is_some() => false,
            Msg::Source(event) => {
                self.store.ingest(event);
                self.select_gpu(0);
                true
            }
            Msg::Key(key) => self.key(key),
        }
    }

    fn key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let pages = self.pages();
        let current = pages.iter().position(|p| *p == self.ui.page).unwrap_or(0);
        let page = match key.code {
            KeyCode::Esc if self.help => {
                self.help = false;
                return true;
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                self.quit = true;
                return false;
            }
            KeyCode::Char('?') => {
                self.help = !self.help;
                return true;
            }
            KeyCode::Char(' ') => {
                self.toggle_pause(Instant::now());
                return true;
            }
            KeyCode::Char('r') => {
                self.store.clear_history();
                return true;
            }
            KeyCode::Char('f') if self.focusable().len() > 1 => {
                self.ui.focus = (self.ui.focus + 1) % self.focusable().len();
                return true;
            }
            KeyCode::Char('c') if ctrl => {
                self.quit = true;
                return false;
            }
            KeyCode::Right | KeyCode::Tab => Some((current + 1) % pages.len()),
            KeyCode::Left | KeyCode::BackTab => Some((current + pages.len() - 1) % pages.len()),
            KeyCode::Char(c @ '1'..='9') => {
                let index = c as usize - '1' as usize;
                (index < pages.len()).then_some(index)
            }
            KeyCode::Char('[') if self.ui.page == Page::GPU => return self.select_gpu(-1),
            KeyCode::Char(']') if self.ui.page == Page::GPU => return self.select_gpu(1),
            _ => return self.panel_key(key),
        };
        match page.and_then(|i| pages.get(i)) {
            Some(&page) if page != self.ui.page => {
                self.ui.page = page;
                self.ui.focus = 0;
                true
            }
            _ => false,
        }
    }

    /// Offers the key to the current page's visible panels, in order, until one handles it.
    fn panel_key(&mut self, key: KeyEvent) -> bool {
        let Some(index) = self.focused() else {
            return false;
        };
        let (panels, ui, store) = (&mut self.panels, &mut self.ui, &self.store);
        panels[index].on_key(key, ui, store)
    }

    /// The current page's visible panels that take keys, in page order.
    fn focusable(&self) -> Vec<usize> {
        (0..self.panels.len())
            .filter(|&i| {
                let panel = &self.panels[i];
                panel.place().page == self.ui.page
                    && panel.visible(&self.store)
                    && panel.focusable(&self.store)
            })
            .collect()
    }

    /// The panel that has the keyboard: the first focusable one unless `f` moved on.
    fn focused(&self) -> Option<usize> {
        let focusable = self.focusable();
        (!focusable.is_empty()).then(|| focusable[self.ui.focus % focusable.len()])
    }

    /// The id of the focused panel, when the page has more than one to choose from.
    pub fn focus_shown(&self) -> Option<&'static str> {
        if self.focusable().len() < 2 {
            return None;
        }
        self.focused().map(|i| self.panels[i].id())
    }

    /// Moves the GPU selection `step` places through the GPUs shown (0 keeps
    /// it, or moves it onto a GPU that is shown); returns whether it changed.
    fn select_gpu(&mut self, step: isize) -> bool {
        let Some(inventory) = self.store.fact::<GpuInventory>() else {
            return false;
        };
        let count = inventory.gpus.len();
        if count == 0 {
            return false;
        }
        let at = inventory
            .gpus
            .iter()
            .position(|g| usize::from(g.index) == self.ui.gpu_selected)
            .unwrap_or(0);
        let next = (at as isize + step).rem_euclid(count as isize) as usize;
        let index = usize::from(inventory.gpus[next].index);
        let changed = index != self.ui.gpu_selected;
        self.ui.gpu_selected = index;
        changed
    }

    /// The keys the current page's visible panels handle, for the hint bar.
    pub fn panel_keys(&self) -> Vec<KeyHint> {
        let mut keys: Vec<KeyHint> = Vec::new();
        for panel in &self.panels {
            if panel.place().page == self.ui.page && panel.visible(&self.store) {
                for key in panel.keys() {
                    if !keys.contains(key) {
                        keys.push(*key);
                    }
                }
            }
        }
        keys
    }

    /// The pages with a visible panel, Overview always first.
    pub fn pages(&self) -> Vec<Page> {
        let mut pages = vec![Page::OVERVIEW];
        for panel in &self.panels {
            let page = panel.place().page;
            if !pages.contains(&page) && panel.visible(&self.store) {
                pages.push(page);
            }
        }
        pages.sort_by_key(|p| p.order);
        pages
    }

    /// Whether the user or a signal asked to stop.
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Moves the store's clock to `now` (not while paused): staleness and the badge timer.
    pub fn advance(&mut self, now: Instant) {
        // Paused: the store's clock stands still with its data.
        if self.paused.is_none() {
            self.store.advance(now);
        }
    }

    /// The store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The glyph set, with the detected charset.
    pub fn set_glyphs(&mut self, glyphs: Glyphs) {
        self.glyphs = glyphs;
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

/// Every feature's sources, a store with their derived figures and alarms, and their panels.
pub struct Parts {
    /// Sources to poll.
    pub sources: Vec<Box<dyn Source>>,
    /// The store, empty.
    pub store: Store,
    /// Every panel.
    pub panels: Vec<Box<dyn Panel>>,
}

/// Whether `config` runs a GPU source: not with `--no-gpu` or `--demo=0`.
fn gpus_on(config: &Config) -> bool {
    config.gpus != GpuChoice::Off && config.demo.is_none_or(Demo::has_gpus)
}

/// Collects every module's contribution from one explicit list.
pub fn assemble(config: &Config) -> Parts {
    let mut features: Vec<Feature> = Vec::new();
    match config.demo {
        Some(_) => features.push(demo::feature()),
        None => {
            let api_key = config.api_key.as_ref().map(|key| key.expose().to_owned());
            features.push(flare::feature(&config.url, api_key));
        }
    }
    if gpus_on(config) {
        let selectors: Vec<GpuSelector> = match &config.gpus {
            GpuChoice::Only(selectors) => selectors.clone(),
            GpuChoice::All | GpuChoice::Off => Vec::new(),
        };
        features.push(match config.demo {
            Some(kind) => demo::gpu_feature(kind, selectors, config.interval),
            None => gpu::feature(selectors, config.interval),
        });
    }
    let (mut sources, mut derived, mut alarms, mut panels) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for feature in features {
        sources.extend(feature.sources);
        derived.extend(feature.derived);
        alarms.extend(feature.alarms);
        panels.extend(feature.panels);
    }
    panels.sort_by_key(|p| (p.place().page.order, p.place().order));
    Parts {
        sources,
        store: Store::new(config.interval, derived, alarms),
        panels,
    }
}

/// Runs flare-top: exit 0 normally, 1 when `--once` read nothing essential or on a runtime error.
pub fn run(config: &Config) -> ExitCode {
    match &config.mode {
        Mode::Once { verbose } => return once::run(config, *verbose),
        Mode::Snapshot { size, out } => return snapshot::run(config, *size, out.as_ref()),
        Mode::Monitor => {}
    }
    let env = |key: &str| std::env::var(key).ok();
    // Without a terminal (a pipe, a cron job, TERM=dumb) print the report instead;
    // no terminal state is touched.
    if check_terminal(&env).is_err() {
        return once::run(config, false);
    }
    let (depth, _) = detect_depth(forced_depth(config.color), &env);
    // Colour decisions are made here, not by crossterm: under NO_COLOR it would
    // otherwise emit resets that cancel bold and reverse.
    ratatui::crossterm::style::force_color_output(true);

    let mut parts = assemble(config);
    // The history ends one interval ago, so the first live poll keeps the demo's
    // one-sample-per-interval spacing and its first rate is not inflated.
    if let (Some(_), Some(end)) = (config.demo, Instant::now().checked_sub(config.interval)) {
        demo::backfill(&mut parts.sources, &mut parts.store, end, DEMO_HISTORY);
    }
    let theme = Theme::resolve(&FLARE, depth, look(config.theme));
    let mut app = App::new(config, theme, local_time, parts.store, parts.panels);
    describe_setup(&mut app, config, &env);
    match monitor(&mut app, parts.sources, config.interval) {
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

/// Every source sampled for a one-shot view (`--once`, `--snapshot`): the
/// demo with two minutes of history, or each live source polled twice, one
/// interval apart, so rates exist.
pub fn sample(config: &Config) -> Parts {
    let mut parts = assemble(config);
    if config.demo.is_some() {
        let end = Instant::now() + Duration::from_secs(u64::from(DEMO_HISTORY));
        demo::backfill(&mut parts.sources, &mut parts.store, end, DEMO_HISTORY);
        parts.store.advance(end);
    } else {
        for round in 0..2 {
            if round > 0 {
                std::thread::sleep(config.interval);
            }
            for source in &mut parts.sources {
                parts.store.ingest(runner::poll_once(source.as_mut()));
            }
        }
        parts.store.advance(Instant::now());
    }
    parts
}

/// Detects the glyph set and records, for the diagnostics, which colour depth
/// and charset the terminal gets and why.
pub fn describe_setup(app: &mut App, config: &Config, env: &dyn Fn(&str) -> Option<String>) {
    let (depth, why) = detect_depth(forced_depth(config.color), env);
    let (charset, charset_why) = glyphs::detect_charset(config.ascii, env);
    app.set_glyphs(Glyphs::new(charset));
    app.set_setup(
        format!("{depth:?} ({why})"),
        format!("{charset:?} ({charset_why})"),
    );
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

/// The depth `--color` or `FLARE_TOP_COLOR` asks for, if any.
pub fn forced_depth(color: ColorChoice) -> Option<Depth> {
    match color {
        ColorChoice::Auto => None,
        ColorChoice::TrueColor => Some(Depth::TrueColor),
        ColorChoice::Xterm256 => Some(Depth::Xterm256),
        ColorChoice::Ansi16 => Some(Depth::Ansi16),
        ColorChoice::Never => Some(Depth::Mono),
    }
}

/// The look `--theme` or `FLARE_TOP_THEME` asks for.
pub fn look(theme: ThemeChoice) -> Look {
    match theme {
        ThemeChoice::Terminal => Look::Terminal,
        ThemeChoice::Flare => Look::Flare,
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
}
