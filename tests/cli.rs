//! The command line: precedence, URL normalisation, value bounds, selectors and
//! exit codes. Parsing tests pass their own environment; the process tests
//! remove flare-top's variables so a developer's shell cannot change results.

use std::{
    ffi::OsString,
    path::PathBuf,
    process::{Command, Output},
    time::Duration,
};

use clap::error::ErrorKind;
use flare_top::cli::{
    ColorChoice, Config, DEFAULT_URL, Demo, FlareUrl, GpuChoice, GpuSelector, Mode, OutFile,
    PciBusId, Size, SnapshotFormat, ThemeChoice, env,
};

fn no_env(_: &str) -> Option<OsString> {
    None
}

fn parse(args: &[&str]) -> Result<Config, clap::Error> {
    parse_with_env(args, &[])
}

fn parse_with_env(args: &[&str], vars: &[(&str, &str)]) -> Result<Config, clap::Error> {
    let argv = std::iter::once("flare-top").chain(args.iter().copied());
    Config::parse_from(argv, |key| {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| OsString::from(v))
    })
}

fn url(input: &str) -> String {
    FlareUrl::parse(input).unwrap().to_string()
}

#[test]
fn defaults() {
    let config = Config::parse_from(["flare-top"], no_env).unwrap();
    assert_eq!(config.url.as_str(), DEFAULT_URL);
    assert_eq!(config.url.authority(), "127.0.0.1:8000");
    assert_eq!(config.interval, Duration::from_secs(1));
    assert_eq!(config.gpus, GpuChoice::All);
    assert_eq!(config.color, ColorChoice::Auto);
    assert_eq!(config.theme, ThemeChoice::Terminal);
    assert_eq!(config.mode, Mode::Monitor);
    assert_eq!(config.demo, None);
}

#[test]
fn flag_beats_environment_beats_default() {
    let vars = [
        (env::URL, "10.0.0.5:9934"),
        (env::COLOR, "256"),
        (env::THEME, "flare"),
    ];

    let from_env = parse_with_env(&[], &vars).unwrap();
    assert_eq!(from_env.url.as_str(), "http://10.0.0.5:9934");
    assert_eq!(from_env.color, ColorChoice::Xterm256);
    assert_eq!(from_env.theme, ThemeChoice::Flare);

    let flags = [
        "--url",
        "127.0.0.1:1234",
        "--color",
        "16",
        "--theme",
        "terminal",
    ];
    let from_flags = parse_with_env(&flags, &vars).unwrap();
    assert_eq!(from_flags.url.as_str(), "http://127.0.0.1:1234");
    assert_eq!(from_flags.color, ColorChoice::Ansi16);
    assert_eq!(from_flags.theme, ThemeChoice::Terminal);
}

#[test]
fn empty_environment_variables_count_as_unset() {
    let vars = [(env::URL, ""), (env::COLOR, ""), (env::THEME, "")];
    let config = parse_with_env(&[], &vars).unwrap();
    assert_eq!(config.url.as_str(), DEFAULT_URL);
    assert_eq!(config.color, ColorChoice::Auto);
    assert_eq!(config.theme, ThemeChoice::Terminal);
}

#[test]
fn environment_values_ignore_case() {
    let config = parse_with_env(&[], &[(env::COLOR, "TrueColor"), (env::THEME, "FLARE")]).unwrap();
    assert_eq!(config.color, ColorChoice::TrueColor);
    assert_eq!(config.theme, ThemeChoice::Flare);
}

#[test]
fn invalid_environment_values_are_usage_errors() {
    for (key, value) in [
        (env::URL, "https://box:8000"),
        (env::COLOR, "lots"),
        (env::THEME, "dark"),
    ] {
        let err = parse_with_env(&[], &[(key, value)]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::ValueValidation, "{key}={value}");
        assert_eq!(err.exit_code(), 2, "{key}={value}");
        assert!(err.to_string().contains(key), "{key}={value}: {err}");
    }
}

#[test]
fn an_invalid_environment_value_is_ignored_when_the_flag_is_given() {
    let config =
        parse_with_env(&["--url", "127.0.0.1:8001"], &[(env::URL, "ftp://nowhere")]).unwrap();
    assert_eq!(config.url.as_str(), "http://127.0.0.1:8001");
}

#[test]
fn non_utf8_environment_values_are_usage_errors() {
    use std::os::unix::ffi::OsStringExt;
    let err = Config::parse_from(["flare-top"], |key| {
        (key == env::URL).then(|| OsString::from_vec(vec![b'h', 0xff]))
    })
    .unwrap_err();
    assert_eq!(err.exit_code(), 2);
    assert!(err.to_string().contains("not valid UTF-8"), "{err}");
}

#[test]
fn url_normalisation() {
    let cases = [
        ("127.0.0.1:8000", "http://127.0.0.1:8000"),
        ("http://127.0.0.1:8000", "http://127.0.0.1:8000"),
        ("http://localhost:8000/", "http://localhost:8000"),
        ("localhost:8000/v1", "http://localhost:8000"),
        ("localhost:8000/v1/", "http://localhost:8000"),
        ("HTTP://Gpu-Box:8000", "http://Gpu-Box:8000"),
        ("  gpu-box:8000  ", "http://gpu-box:8000"),
        ("gpu-box", "http://gpu-box"),
        ("http://proxy:80/flare/v1", "http://proxy:80/flare"),
        ("http://proxy:80/flare/", "http://proxy:80/flare"),
        ("[::1]:9934", "http://[::1]:9934"),
        ("http://[fe80::1]", "http://[fe80::1]"),
    ];
    for (input, expected) in cases {
        assert_eq!(url(input), expected, "input {input:?}");
    }
}

#[test]
fn url_credentials_are_dropped() {
    let parsed = FlareUrl::parse("http://admin:hunter2@127.0.0.1:8000/").unwrap();
    assert_eq!(parsed.as_str(), "http://127.0.0.1:8000");
    assert_eq!(parsed.authority(), "127.0.0.1:8000");
    assert!(!format!("{parsed:?}").contains("hunter2"));
}

#[test]
fn https_is_refused_with_a_port_forward_hint() {
    let err = FlareUrl::parse("https://gpu-box:8000").unwrap_err();
    assert!(err.contains("ssh -L"), "{err}");
}

#[test]
fn bad_urls_are_refused() {
    for input in [
        "",
        "   ",
        "ftp://host:21",
        "http://",
        "http://:8000",
        "host:",
        "host:0",
        "host:65536",
        "host:80a",
        "host:+80",
        "::1:8000",
        "[::1",
        "[::1]x",
        "[]:8000",
        "host name:8000",
        "host:8000/?x=1",
        "host:8000/#top",
        "ho$t:8000",
    ] {
        assert!(FlareUrl::parse(input).is_err(), "accepted {input:?}");
    }
}

#[test]
fn interval_bounds() {
    assert_eq!(
        parse(&["--interval", "0.2"]).unwrap().interval,
        Duration::from_millis(200)
    );
    assert_eq!(
        parse(&["--interval", "0.5"]).unwrap().interval,
        Duration::from_millis(500)
    );
    assert_eq!(
        parse(&["--interval", "3600"]).unwrap().interval,
        Duration::from_secs(3600)
    );
    for bad in ["0.19", "0", "-1", "3600.5", "abc", "nan", "inf", ""] {
        let err = parse(&["--interval", bad]).unwrap_err();
        assert_eq!(err.exit_code(), 2, "--interval {bad}");
    }
    let err = parse(&["--interval", "0.1"]).unwrap_err();
    assert!(err.to_string().contains("at least 0.2"), "{err}");
}

#[test]
fn gpu_selectors() {
    let cases = [
        ("0", GpuSelector::Index(0)),
        ("12", GpuSelector::Index(12)),
        (
            "01:00.0",
            GpuSelector::BusId(PciBusId {
                domain: 0,
                bus: 1,
                device: 0,
                function: 0,
            }),
        ),
        (
            "0000:65:1f.7",
            GpuSelector::BusId(PciBusId {
                domain: 0,
                bus: 0x65,
                device: 0x1f,
                function: 7,
            }),
        ),
        (
            "00000001:C1:00.1",
            GpuSelector::BusId(PciBusId {
                domain: 1,
                bus: 0xc1,
                device: 0,
                function: 1,
            }),
        ),
        ("GPU-3f2a", GpuSelector::Uuid("GPU-3f2a".to_owned())),
        ("3f2a", GpuSelector::Uuid("3f2a".to_owned())),
        ("MIG-9b1c", GpuSelector::Uuid("MIG-9b1c".to_owned())),
    ];
    for (input, expected) in cases {
        assert_eq!(
            GpuSelector::parse(input).unwrap(),
            expected,
            "input {input:?}"
        );
    }
    for bad in [
        "",
        "gpu 1",
        "01:00",
        "01:20.0",
        "01:00.8",
        "4294967296",
        "1:2:3:4.0",
        "GPU_3f2a",
    ] {
        assert!(GpuSelector::parse(bad).is_err(), "accepted {bad:?}");
    }
}

#[test]
fn bus_ids_display_like_nvidia_smi() {
    let bus = PciBusId::parse("65:00.0").unwrap();
    assert_eq!(bus.to_string(), "00000000:65:00.0");
    assert_eq!(GpuSelector::BusId(bus).to_string(), "00000000:65:00.0");
}

#[test]
fn gpu_choice() {
    let only = parse(&["--gpu", "0", "--gpu", "GPU-ab"]).unwrap();
    assert_eq!(
        only.gpus,
        GpuChoice::Only(vec![
            GpuSelector::Index(0),
            GpuSelector::Uuid("GPU-ab".to_owned())
        ])
    );
    assert_eq!(parse(&["--no-gpu"]).unwrap().gpus, GpuChoice::Off);
    let err = parse(&["--no-gpu", "--gpu", "0"]).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ArgumentConflict);
}

#[test]
fn once_and_verbose() {
    assert_eq!(
        parse(&["--once"]).unwrap().mode,
        Mode::Once { verbose: false }
    );
    assert_eq!(
        parse(&["--once", "--verbose"]).unwrap().mode,
        Mode::Once { verbose: true }
    );
    assert_eq!(
        parse(&["--verbose"]).unwrap_err().kind(),
        ErrorKind::MissingRequiredArgument
    );
}

#[test]
fn demo() {
    let demo = |args: &[&str]| parse(args).unwrap().demo;
    assert_eq!(demo(&["--demo"]), Some(Demo::Gpus(2)));
    assert_eq!(demo(&["--demo=0"]), Some(Demo::Gpus(0)));
    assert_eq!(demo(&["--demo=12"]), Some(Demo::Gpus(12)));
    assert_eq!(demo(&["--demo=64"]), Some(Demo::Gpus(64)));
    assert_eq!(demo(&["--demo=gb10"]), Some(Demo::Gb10));
    assert_eq!(demo(&["--demo=GB10"]), Some(Demo::Gb10));
    assert!(parse(&["--demo=65"]).is_err());
    assert!(parse(&["--demo=gb20"]).is_err());
    assert!(
        parse(&["--demo", "3"]).is_err(),
        "the count needs '=', so a stray word is an error"
    );
}

#[test]
fn snapshot() {
    let text = parse(&["--snapshot", "160x48"]).unwrap();
    assert_eq!(
        text.mode,
        Mode::Snapshot {
            size: Size {
                width: 160,
                height: 48
            },
            out: None
        }
    );

    let svg = parse(&[
        "--demo",
        "--snapshot",
        "80X24",
        "--out",
        "docs/overview.SVG",
    ])
    .unwrap();
    assert_eq!(
        svg.mode,
        Mode::Snapshot {
            size: Size {
                width: 80,
                height: 24
            },
            out: Some(OutFile {
                path: PathBuf::from("docs/overview.SVG"),
                format: SnapshotFormat::Svg
            }),
        }
    );
    for (file, format) in [
        ("a.txt", SnapshotFormat::Text),
        ("a.ans", SnapshotFormat::Ansi),
    ] {
        let config = parse(&["--snapshot", "10x3", "--out", file]).unwrap();
        let Mode::Snapshot { out: Some(out), .. } = config.mode else {
            panic!("--out {file} did not give a snapshot with a file");
        };
        assert_eq!(out.format, format);
    }

    for bad in ["0x10", "10x0", "1001x10", "160*48", "160x", "x48", "big"] {
        assert!(
            parse(&["--snapshot", bad]).is_err(),
            "accepted --snapshot {bad}"
        );
    }
    assert!(parse(&["--snapshot", "10x3", "--out", "a.png"]).is_err());
    assert!(parse(&["--snapshot", "10x3", "--out", "noext"]).is_err());
    assert_eq!(
        parse(&["--out", "a.svg"]).unwrap_err().kind(),
        ErrorKind::MissingRequiredArgument
    );
    assert_eq!(
        parse(&["--once", "--snapshot", "10x3"]).unwrap_err().kind(),
        ErrorKind::ArgumentConflict
    );
}

fn run(args: &[&str], vars: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_flare-top"));
    for key in [env::URL, env::COLOR, env::THEME] {
        cmd.env_remove(key);
    }
    cmd.args(args).envs(vars.iter().copied());
    cmd.output().expect("the flare-top binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn help_exits_0_and_names_the_environment() {
    let out = run(&["--help"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let help = text(&out.stdout);
    for needle in [
        "--url",
        "--interval",
        "--theme",
        "--demo[=<GPUS>]",
        env::URL,
        env::COLOR,
        env::THEME,
    ] {
        assert!(help.contains(needle), "help lacks {needle}:\n{help}");
    }
}

#[test]
fn version_exits_0() {
    let out = run(&["--version"], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        text(&out.stdout).trim(),
        format!("flare-top {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn usage_errors_exit_2() {
    for (args, vars, needle) in [
        (&["--interval", "0.1"][..], &[][..], "0.2"),
        (&["--url", "https://box:8000"][..], &[][..], "ssh -L"),
        (&["--bogus"][..], &[][..], "--bogus"),
        (&[][..], &[(env::URL, "ftp://box")][..], env::URL),
    ] {
        let out = run(args, vars);
        assert_eq!(out.status.code(), Some(2), "{args:?} {vars:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains(needle), "{args:?} {vars:?}: {stderr}");
        assert!(out.stdout.is_empty(), "{args:?} {vars:?} wrote to stdout");
    }
}

#[test]
fn the_api_key_comes_from_the_environment_only_and_is_hidden() {
    let config = parse_with_env(&[], &[(env::API_KEY, "s3cret")]).unwrap();
    let key = config.api_key.as_ref().expect("a key");
    assert_eq!(key.expose(), "s3cret");
    assert!(
        !format!("{config:?}").contains("s3cret"),
        "Debug hides the key"
    );
    assert_eq!(
        parse_with_env(&[], &[(env::API_KEY, "")]).unwrap().api_key,
        None
    );
    assert!(
        parse(&["--api-key", "x"]).is_err(),
        "there is no flag for it"
    );
}

#[test]
fn demo_snapshots_go_to_stdout_or_a_file() {
    let out = run(&["--demo", "--snapshot", "80x24"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let screen = text(&out.stdout);
    assert_eq!(screen.lines().count(), 24);
    for needle in [
        "flare-top  ● RUNNING",
        "demo-model-8b · demo",
        "╭ PREFILL",
        "ACTIVE",
        "q quit",
    ] {
        assert!(screen.contains(needle), "missing {needle:?}:\n{screen}");
    }

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let svg = dir.join("cli-demo.svg");
    let out = run(
        &[
            "--demo",
            "--snapshot",
            "100x30",
            "--out",
            svg.to_str().expect("a UTF-8 path"),
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty());
    let written = std::fs::read_to_string(&svg).expect("the SVG was written");
    assert!(written.starts_with("<svg ") && written.trim_end().ends_with("</svg>"));

    let ansi = dir.join("cli-demo.ans");
    let out = run(
        &[
            "--demo",
            "--snapshot",
            "100x30",
            "--out",
            ansi.to_str().expect("a UTF-8 path"),
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        std::fs::read_to_string(&ansi)
            .expect("written")
            .contains("\x1b[0;")
    );
}

#[test]
fn an_unwritable_snapshot_file_exits_1() {
    let out = run(
        &[
            "--demo",
            "--snapshot",
            "20x5",
            "--out",
            "/nonexistent-dir/x.txt",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("cannot write /nonexistent-dir/x.txt"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn once_prints_every_page_of_the_demo() {
    let out = run(&["--demo", "--once"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for expected in [
        "flare-top  RUNNING  up ",
        "sources: flare ok 12.0 ms · gpu ok 1.00 ms",
        "\nOVERVIEW\n",
        "\nGPU\n",
        "\nSERVER\n",
        "WEIGHTS 124 GB/s (estimate)",
        "FIRST TOKEN p50 ",
    ] {
        assert!(report.contains(expected), "missing {expected:?}\n{report}");
    }
    assert!(!report.contains('\x1b'), "no escapes");
    assert!(!report.contains('≈'), "estimates are spelled out");
    assert!(!report.contains("DIAGNOSTICS"));
    let verbose = text(&run(&["--demo", "--once", "--verbose"], &[]).stdout);
    assert!(verbose.contains("\nDIAGNOSTICS\n  colour    "), "{verbose}");
}

#[test]
fn once_exits_1_when_no_essential_source_answered() {
    // Port 9 (discard) refuses at once on a machine that does not run it.
    let out = run(
        &[
            "--once",
            "--no-gpu",
            "--interval",
            "0.2",
            "--url",
            "127.0.0.1:9",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    let report = text(&out.stdout);
    assert!(
        report.contains("cannot reach http://127.0.0.1:9/metrics"),
        "{report}"
    );
}

#[test]
fn without_a_terminal_the_report_is_printed() {
    // The test harness pipes stdout, so there is no terminal.
    let out = run(&["--demo=1"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.starts_with("flare-top  RUNNING"), "{report}");
    assert!(report.contains("\nOVERVIEW\n"), "{report}");
    assert!(
        !report.contains("\x1b[?1049h"),
        "the screen was never taken over"
    );
}

#[test]
fn ascii_reports_are_seven_bit() {
    assert!(!parse(&[]).unwrap().ascii);
    assert!(parse(&["--ascii"]).unwrap().ascii);
    let out = run(&["--demo", "--once", "--ascii"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.is_ascii(), "{report}");
    assert!(report.contains("WEIGHTS 124 GB/s (estimate)"), "{report}");
}
