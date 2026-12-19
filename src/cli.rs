//! The command line and environment, resolved into one [`Config`].
//!
//! Precedence is flag, then environment variable, then default. Environment
//! variables are read through a lookup function rather than by clap, so tests
//! pass their own environment and never depend on, or change, the process's.
//! An empty variable counts as unset.

use std::{ffi::OsString, fmt, path::PathBuf, time::Duration};

use clap::{CommandFactory, Parser, ValueEnum, error::ErrorKind};

/// Flare's own default listen address.
pub const DEFAULT_URL: &str = "http://127.0.0.1:8000";
/// Time between samples when `--interval` is not given.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(1);
/// Shortest accepted `--interval`, in seconds.
pub const MIN_INTERVAL_SECS: f64 = 0.2;
/// Longest accepted `--interval`, in seconds.
pub const MAX_INTERVAL_SECS: f64 = 3600.0;
/// Largest `--demo=GPUS` count.
pub const MAX_DEMO_GPUS: u16 = 64;
/// Largest width or height accepted by `--snapshot`.
pub const MAX_SNAPSHOT_SIDE: u16 = 1000;

/// Environment variables flare-top reads.
pub mod env {
    /// Flare base URL; `--url` overrides it.
    pub const URL: &str = "FLARE_TOP_URL";
    /// Colour depth; `--color` overrides it.
    pub const COLOR: &str = "FLARE_TOP_COLOR";
    /// Look; `--theme` overrides it.
    pub const THEME: &str = "FLARE_TOP_THEME";
    /// Bearer key for `/v1/*`; never accepted as a flag.
    pub const API_KEY: &str = "FLARE_TOP_API_KEY";
}

const HTTPS_HINT: &str = "https is not supported: flare-top speaks plain HTTP. \
     For a remote server, forward its port (for example `ssh -L 8000:127.0.0.1:8000 HOST`) \
     and use --url 127.0.0.1:8000";

/// Everything flare-top needs to know before it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The Flare server to watch.
    pub url: FlareUrl,
    /// Time between samples.
    pub interval: Duration,
    /// Which GPUs to show.
    pub gpus: GpuChoice,
    /// Colour depth as chosen; `Auto` means detect it from the terminal.
    pub color: ColorChoice,
    /// Look as chosen.
    pub theme: ThemeChoice,
    /// Seven-bit ASCII only (`--ascii`): for the Linux console or a non-UTF-8 terminal.
    pub ascii: bool,
    /// What to do: run the monitor, print a report, or render one frame.
    pub mode: Mode,
    /// What `--demo` simulates; `None` reads real Flare and GPUs.
    pub demo: Option<Demo>,
    /// Bearer key for `/v1/models`, from `FLARE_TOP_API_KEY` only.
    pub api_key: Option<ApiKey>,
}

/// What `--demo` simulates besides Flare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demo {
    /// This many discrete GPUs (0 to 64); with two or more the last one throttles.
    Gpus(u16),
    /// One GB10-style integrated GPU whose memory is the system's (`--demo=gb10`).
    Gb10,
}

impl Demo {
    /// Parses `--demo`'s value: a GPU count, or `gb10`.
    pub fn parse(raw: &str) -> Result<Demo, String> {
        let raw = raw.trim();
        if raw.eq_ignore_ascii_case("gb10") {
            return Ok(Demo::Gb10);
        }
        match raw.parse::<u16>() {
            Ok(count) if count <= MAX_DEMO_GPUS => Ok(Demo::Gpus(count)),
            _ => Err(format!(
                "'{raw}' is not a GPU count (0 to {MAX_DEMO_GPUS}) or gb10"
            )),
        }
    }

    /// Whether the demo has any GPU.
    pub fn has_gpus(self) -> bool {
        self != Demo::Gpus(0)
    }
}

/// Which GPUs to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuChoice {
    /// Every GPU NVML reports (the default).
    All,
    /// Only GPUs matching one of these selectors (`--gpu`, repeatable).
    Only(Vec<GpuSelector>),
    /// No GPUs and no NVML (`--no-gpu`).
    Off,
}

/// A Bearer key, sent only to `/v1/*`. `Debug` hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The key itself, for the `Authorization` header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

/// What flare-top does once configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The full-screen monitor.
    Monitor,
    /// One plain-text report (`--once`), with diagnostics when `verbose`.
    Once {
        /// `--verbose`: append the diagnostics block.
        verbose: bool,
    },
    /// One rendered frame (`--snapshot WxH`), to stdout as text or to `out`.
    Snapshot {
        /// Frame size.
        size: Size,
        /// `--out FILE`; `None` writes plain text to stdout.
        out: Option<OutFile>,
    },
}

/// `--color`: how many colours to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    /// Detect from NO_COLOR, COLORTERM and TERM.
    Auto,
    /// 24-bit RGB.
    #[value(name = "truecolor")]
    TrueColor,
    /// The xterm 256-colour palette.
    #[value(name = "256")]
    Xterm256,
    /// The terminal theme's own 16 ANSI colours.
    #[value(name = "16")]
    Ansi16,
    /// No colour: bold, dim and reverse only.
    Never,
}

/// `--theme`: the look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ThemeChoice {
    /// The terminal's own background and foreground, with Flare's colours.
    Terminal,
    /// Flare's navy canvas painted on every cell.
    Flare,
}

/// A frame size for `--snapshot`, in terminal cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Columns.
    pub width: u16,
    /// Rows.
    pub height: u16,
}

/// The file `--snapshot` writes, and the format its extension picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutFile {
    /// Where to write.
    pub path: PathBuf,
    /// Chosen by the extension.
    pub format: SnapshotFormat,
}

/// Snapshot file formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotFormat {
    /// `.txt`: plain text.
    Text,
    /// `.ans`: text with ANSI colour escapes.
    Ansi,
    /// `.svg`: a vector image.
    Svg,
}

/// A normalised Flare base URL: `http://HOST[:PORT][/PREFIX]`, with no trailing
/// slash and no `/v1`.
///
/// A user and password in the input are dropped: they are never shown and
/// never sent (Flare authenticates with a Bearer key, not the URL).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlareUrl {
    base: String,
    authority: String,
}

/// One `--gpu` selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuSelector {
    /// An NVML index, as `nvidia-smi` numbers GPUs. Input of digits only.
    Index(u32),
    /// A PCI bus id such as `01:00.0` or `00000000:01:00.0`.
    BusId(PciBusId),
    /// A UUID or a prefix of one, such as `GPU-3f2a`, matched case-insensitively.
    Uuid(String),
}

/// A PCI address: domain, bus, device and function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciBusId {
    /// PCI domain (segment); 0 when the input omits it.
    pub domain: u32,
    /// Bus number.
    pub bus: u8,
    /// Device number, 0 to 31.
    pub device: u8,
    /// Function number, 0 to 7.
    pub function: u8,
}

/// The arguments as clap sees them, before the environment and defaults apply.
#[derive(Parser, Debug)]
#[command(
    name = "flare-top",
    version,
    about = "A full-screen terminal monitor for a Flare inference server and its NVIDIA GPUs.",
    long_about = None,
    after_help = "FLARE_TOP_API_KEY: Bearer key for /v1/models (never a flag). \
                  Empty environment variables count as unset. \
                  NO_COLOR selects no colour unless --color or FLARE_TOP_COLOR is given."
)]
struct Cli {
    /// Flare base URL, as HOST:PORT or http://HOST:PORT
    /// [env: FLARE_TOP_URL] [default: http://127.0.0.1:8000]
    #[arg(long, value_name = "URL", value_parser = FlareUrl::parse)]
    url: Option<FlareUrl>,

    /// Seconds between samples, at least 0.2 [default: 1.0].
    /// Below 0.5 adds load to Flare, which serves HTTP on two worker threads
    #[arg(long, value_name = "SECONDS", value_parser = parse_interval)]
    interval: Option<Duration>,

    /// Show only this GPU: an NVML index, a UUID prefix or a PCI bus id. Repeatable
    #[arg(long = "gpu", value_name = "INDEX|UUID|BUSID", value_parser = GpuSelector::parse)]
    gpus: Vec<GpuSelector>,

    /// Do not read GPUs; NVML is not loaded
    #[arg(long, conflicts_with = "gpus")]
    no_gpu: bool,

    /// Colour depth [env: FLARE_TOP_COLOR] [default: auto]
    #[arg(long, value_enum, value_name = "WHEN", ignore_case = true)]
    color: Option<ColorChoice>,

    /// Look: terminal keeps your terminal's background, flare paints Flare's navy canvas
    /// [env: FLARE_TOP_THEME] [default: terminal]
    #[arg(long, value_enum, value_name = "LOOK", ignore_case = true)]
    theme: Option<ThemeChoice>,

    /// Draw with ASCII only: no braille, box lines or symbols (the Linux console gets block plots without it)
    #[arg(long)]
    ascii: bool,

    /// Print one plain-text report of every figure and exit, with no terminal UI
    #[arg(long)]
    once: bool,

    /// With --once, append the diagnostics block
    #[arg(long, requires = "once")]
    verbose: bool,

    /// Use synthetic Flare and GPU data; no server, GPU or driver is needed. GPUS is a count (default 2) or gb10 for one GPU with unified memory
    #[arg(
        long,
        value_name = "GPUS",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "2",
        value_parser = Demo::parse,
    )]
    demo: Option<Demo>,

    /// Render one frame at this size, for example 160x48, and exit
    #[arg(long, value_name = "WxH", value_parser = parse_size, conflicts_with = "once")]
    snapshot: Option<Size>,

    /// Write the snapshot to FILE; the extension .txt, .ans (ANSI colour) or .svg picks the format
    #[arg(long, value_name = "FILE", value_parser = parse_out, requires = "snapshot")]
    out: Option<OutFile>,
}

impl Config {
    /// Reads the process's arguments and environment. On a usage error it prints
    /// the error and exits with status 2; `--help` and `--version` print and exit 0.
    pub fn from_process() -> Config {
        match Self::parse_from(std::env::args_os(), |key| std::env::var_os(key)) {
            Ok(config) => config,
            Err(err) => err.exit(),
        }
    }

    /// Parses `args` (the first item is the program name) with `env` as the environment.
    ///
    /// Errors are clap errors: usage errors exit with status 2, and the
    /// `--help` and `--version` "errors" carry their text and exit 0.
    pub fn parse_from<I, T>(
        args: I,
        env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Config, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let cli = Cli::try_parse_from(args)?;
        cli.resolve(&env)
    }
}

impl Cli {
    fn resolve(self, env: &dyn Fn(&str) -> Option<OsString>) -> Result<Config, clap::Error> {
        let url = match self.url {
            Some(url) => url,
            None => match env_value(env, env::URL)? {
                Some(raw) => {
                    FlareUrl::parse(&raw).map_err(|msg| env_error(env::URL, &raw, &msg))?
                }
                None => FlareUrl::parse(DEFAULT_URL).map_err(|msg| usage_error(&msg))?,
            },
        };
        let color = match self.color {
            Some(color) => color,
            None => match env_value(env, env::COLOR)? {
                Some(raw) => ColorChoice::from_str(&raw, true)
                    .map_err(|msg| env_error(env::COLOR, &raw, &msg))?,
                None => ColorChoice::Auto,
            },
        };
        let theme = match self.theme {
            Some(theme) => theme,
            None => match env_value(env, env::THEME)? {
                Some(raw) => ThemeChoice::from_str(&raw, true)
                    .map_err(|msg| env_error(env::THEME, &raw, &msg))?,
                None => ThemeChoice::Terminal,
            },
        };
        let gpus = if self.no_gpu {
            GpuChoice::Off
        } else if self.gpus.is_empty() {
            GpuChoice::All
        } else {
            GpuChoice::Only(self.gpus)
        };
        let mode = match (self.once, self.snapshot) {
            (true, _) => Mode::Once {
                verbose: self.verbose,
            },
            (false, Some(size)) => Mode::Snapshot {
                size,
                out: self.out,
            },
            (false, None) => Mode::Monitor,
        };
        Ok(Config {
            url,
            interval: self.interval.unwrap_or(DEFAULT_INTERVAL),
            gpus,
            color,
            theme,
            ascii: self.ascii,
            mode,
            demo: self.demo,
            api_key: env_value(env, env::API_KEY)?.map(ApiKey),
        })
    }
}

/// Reads one variable; unset and empty are both `None`, and a value that is not
/// UTF-8 is a usage error.
fn env_value(
    env: &dyn Fn(&str) -> Option<OsString>,
    key: &str,
) -> Result<Option<String>, clap::Error> {
    match env(key) {
        None => Ok(None),
        Some(raw) if raw.is_empty() => Ok(None),
        Some(raw) => raw
            .into_string()
            .map(Some)
            .map_err(|_| usage_error(&format!("{key} is not valid UTF-8"))),
    }
}

fn env_error(key: &str, raw: &str, msg: &str) -> clap::Error {
    usage_error(&format!("invalid value '{raw}' in {key}: {msg}"))
}

fn usage_error(msg: &str) -> clap::Error {
    Cli::command().error(ErrorKind::ValueValidation, msg)
}

fn parse_interval(raw: &str) -> Result<Duration, String> {
    let secs: f64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("'{raw}' is not a number of seconds"))?;
    if !secs.is_finite() {
        return Err(format!("'{raw}' is not a number of seconds"));
    }
    if secs < MIN_INTERVAL_SECS {
        return Err(format!(
            "the interval must be at least {MIN_INTERVAL_SECS} seconds"
        ));
    }
    if secs > MAX_INTERVAL_SECS {
        return Err(format!(
            "the interval must be at most {MAX_INTERVAL_SECS} seconds"
        ));
    }
    Duration::try_from_secs_f64(secs).map_err(|err| err.to_string())
}

fn parse_size(raw: &str) -> Result<Size, String> {
    let bad = || format!("'{raw}' is not a size: use WIDTHxHEIGHT, for example 160x48");
    let (w, h) = raw.trim().split_once(['x', 'X']).ok_or_else(bad)?;
    let side = |s: &str| -> Result<u16, String> {
        let n: u16 = s.parse().map_err(|_| bad())?;
        if n == 0 || n > MAX_SNAPSHOT_SIDE {
            return Err(format!("width and height must be 1 to {MAX_SNAPSHOT_SIDE}"));
        }
        Ok(n)
    };
    Ok(Size {
        width: side(w)?,
        height: side(h)?,
    })
}

fn parse_out(raw: &str) -> Result<OutFile, String> {
    let path = PathBuf::from(raw);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let format = match ext.as_str() {
        "txt" => SnapshotFormat::Text,
        "ans" => SnapshotFormat::Ansi,
        "svg" => SnapshotFormat::Svg,
        _ => return Err(format!("'{raw}' must end in .txt, .ans or .svg")),
    };
    Ok(OutFile { path, format })
}

impl FlareUrl {
    /// Parses and normalises a base URL.
    ///
    /// Accepted: `HOST:PORT`, `http://HOST:PORT`, an IPv6 host in brackets, a
    /// path prefix, a trailing `/` and a trailing `/v1`. A missing port means 80,
    /// as in any `http://` URL. Refused: `https://` (with a hint to forward the
    /// port), other schemes, a query or fragment, and malformed hosts or ports.
    pub fn parse(input: &str) -> Result<FlareUrl, String> {
        let s = input.trim();
        if s.is_empty() {
            return Err("the URL is empty".to_owned());
        }
        if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("the URL contains a space or control character".to_owned());
        }
        let rest = match s.split_once("://") {
            Some((scheme, rest)) => match scheme.to_ascii_lowercase().as_str() {
                "http" => rest,
                "https" => return Err(HTTPS_HINT.to_owned()),
                other => {
                    return Err(format!(
                        "unsupported scheme '{other}://': use http://HOST:PORT"
                    ));
                }
            },
            None => s,
        };
        if rest.contains(['?', '#']) {
            return Err("a query or fragment is not allowed in the URL".to_owned());
        }
        let (authority, path) = match rest.find('/') {
            Some(i) => rest.split_at(i),
            None => (rest, ""),
        };
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host_port)| host_port);
        check_host_port(host_port)?;
        let mut path = path.trim_end_matches('/');
        if let Some(prefix) = path.strip_suffix("/v1") {
            path = prefix.trim_end_matches('/');
        }
        Ok(FlareUrl {
            base: format!("http://{host_port}{path}"),
            authority: host_port.to_owned(),
        })
    }

    /// The normalised URL, for example `http://127.0.0.1:8000`.
    pub fn as_str(&self) -> &str {
        &self.base
    }

    /// `HOST[:PORT]` as given, for the header.
    pub fn authority(&self) -> &str {
        &self.authority
    }
}

impl fmt::Display for FlareUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)
    }
}

fn check_host_port(host_port: &str) -> Result<(), String> {
    let (host, port) = if let Some(inner) = host_port.strip_prefix('[') {
        let (addr, after) = inner
            .split_once(']')
            .ok_or_else(|| format!("'{host_port}' has an unclosed '['"))?;
        if addr.is_empty()
            || !addr
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err(format!("'{addr}' is not an IPv6 address"));
        }
        let port = match after {
            "" => None,
            _ => Some(
                after
                    .strip_prefix(':')
                    .ok_or_else(|| format!("unexpected '{after}' after the IPv6 address"))?,
            ),
        };
        (None, port)
    } else {
        match host_port.rsplit_once(':') {
            Some((host, _)) if host.contains(':') => {
                return Err("put an IPv6 address in brackets, for example [::1]:8000".to_owned());
            }
            Some((host, port)) => (Some(host), Some(port)),
            None => (Some(host_port), None),
        }
    };
    if let Some(host) = host {
        if host.is_empty() {
            return Err("the URL has no host".to_owned());
        }
        if !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        {
            return Err(format!("'{host}' is not a host name or address"));
        }
    }
    if let Some(port) = port {
        match port.parse::<u16>() {
            Ok(p) if p > 0 && port.chars().all(|c| c.is_ascii_digit()) => {}
            _ => return Err(format!("'{port}' is not a port: use 1 to 65535")),
        }
    }
    Ok(())
}

impl GpuSelector {
    /// Classifies one `--gpu` value: digits only is an index, a PCI address is a
    /// bus id, anything else made of letters, digits and `-` is a UUID prefix.
    pub fn parse(raw: &str) -> Result<GpuSelector, String> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("the GPU selector is empty".to_owned());
        }
        if s.chars().all(|c| c.is_ascii_digit()) {
            return s
                .parse()
                .map(GpuSelector::Index)
                .map_err(|_| format!("'{s}' is too large for a GPU index"));
        }
        if let Some(bus_id) = PciBusId::parse(s) {
            return Ok(GpuSelector::BusId(bus_id));
        }
        if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Ok(GpuSelector::Uuid(s.to_owned()));
        }
        Err(format!(
            "'{s}' is not a GPU index, UUID prefix or PCI bus id"
        ))
    }
}

impl fmt::Display for GpuSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuSelector::Index(i) => write!(f, "{i}"),
            GpuSelector::BusId(b) => write!(f, "{b}"),
            GpuSelector::Uuid(u) => f.write_str(u),
        }
    }
}

impl PciBusId {
    /// Parses `[DOMAIN:]BUS:DEVICE.FUNCTION` in hexadecimal; `None` if it is not one.
    pub fn parse(s: &str) -> Option<PciBusId> {
        let parts: Vec<&str> = s.split(':').collect();
        let (domain, bus, dev_fn) = match parts.as_slice() {
            [bus, dev_fn] => ("0", *bus, *dev_fn),
            [domain, bus, dev_fn] => (*domain, *bus, *dev_fn),
            _ => return None,
        };
        let (device, function) = dev_fn.split_once('.')?;
        let hex = |s: &str, max_digits: usize| -> Option<u32> {
            if s.is_empty() || s.len() > max_digits || !s.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(s, 16).ok()
        };
        let device = u8::try_from(hex(device, 2)?).ok().filter(|d| *d <= 0x1f)?;
        let function = u8::try_from(hex(function, 1)?).ok().filter(|f| *f <= 7)?;
        Some(PciBusId {
            domain: hex(domain, 8)?,
            bus: u8::try_from(hex(bus, 2)?).ok()?,
            device,
            function,
        })
    }
}

impl fmt::Display for PciBusId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08x}:{:02x}:{:02x}.{:x}",
            self.domain, self.bus, self.device, self.function
        )
    }
}
