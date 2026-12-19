//! Numbers, units and durations as the screen shows them. Pure functions.
//!
//! Rates and gauges use three significant digits so widths stay stable:
//! round to three significant digits first, then pick the tier, so 9.996
//! prints `10.0` and 999.6 prints `1.00k`.

/// What an unknown figure prints.
pub const UNKNOWN: &str = "—";

/// Three significant digits with `k`, `M`, `G`, `T` tiers: `0`, `1.24`, `12.4`,
/// `812`, `1.24k`, `12.4k`, `812k`, `9.81M`.
pub fn sig3(value: f64) -> String {
    if !value.is_finite() {
        return UNKNOWN.to_owned();
    }
    if value < 0.0 {
        return format!("-{}", sig3(-value));
    }
    let rounded = round3(value);
    if rounded < 0.005 {
        return "0".to_owned();
    }
    let mut scaled = rounded;
    for suffix in ["", "k", "M", "G"] {
        if scaled < 1000.0 {
            return format!("{}{suffix}", plain3(scaled));
        }
        scaled /= 1000.0;
    }
    format!("{}T", plain3(scaled))
}

/// An exact integer, as Flare's ledger prints counts: `2623466`.
pub fn count(value: f64) -> String {
    if !value.is_finite() {
        return UNKNOWN.to_owned();
    }
    let rounded = value.round();
    if rounded == 0.0 {
        "0".to_owned()
    } else {
        format!("{rounded:.0}")
    }
}

const IEC: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

/// Bytes in IEC units, switching at 1024: `512 B`, `12.4 GiB`.
pub fn bytes(value: f64) -> String {
    scaled_unit(value, 1024.0, &IEC)
}

/// A part and its whole in the whole's IEC unit: `14.4/16.0 GiB`.
pub fn bytes_of(part: f64, whole: f64) -> String {
    if !part.is_finite() || !whole.is_finite() || part < 0.0 || whole < 0.0 {
        return UNKNOWN.to_owned();
    }
    let (mut scale, mut unit) = (1.0, 0);
    while whole / scale >= 1024.0 && unit + 1 < IEC.len() {
        scale *= 1024.0;
        unit += 1;
    }
    let show = |v: f64| {
        if unit == 0 {
            format!("{}", v.round())
        } else {
            plain3(round3(v / scale))
        }
    };
    format!("{}/{} {}", show(part), show(whole), IEC[unit])
}

/// Bytes per second in SI units, switching at 1000: `120 MB/s`, `2.31 GB/s`.
pub fn byte_rate(value: f64) -> String {
    scaled_unit(value, 1000.0, &["B/s", "KB/s", "MB/s", "GB/s", "TB/s"])
}

/// A latency: `420 ms` below a second, `1.24 s` from there.
pub fn latency(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return UNKNOWN.to_owned();
    }
    let rounded = round3(seconds);
    if rounded < 1.0 {
        format!("{} ms", plain3(round3(seconds * 1000.0)))
    } else {
        format!("{} s", plain3(rounded))
    }
}

/// An uptime: `02:27:00`, hours not wrapped below a day, then `2d 04:12`.
pub fn uptime(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return UNKNOWN.to_owned();
    }
    let total = seconds.floor() as u64;
    let (days, hours, minutes, secs) = (
        total / 86_400,
        total / 3600 % 24,
        total / 60 % 60,
        total % 60,
    );
    if days > 0 {
        format!("{days}d {hours:02}:{minutes:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    }
}

/// Formats a value that may be unknown.
pub fn known(value: Option<f64>, format: fn(f64) -> String) -> String {
    value.map_or_else(|| UNKNOWN.to_owned(), format)
}

/// Rounds to three significant digits.
fn round3(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let exponent = value.abs().log10().floor() as i32;
    let places = 2 - exponent;
    if places >= 0 {
        let factor = 10f64.powi(places);
        (value * factor).round() / factor
    } else {
        let factor = 10f64.powi(-places);
        (value / factor).round() * factor
    }
}

/// Three significant digits without a tier suffix, for a value below 10000.
fn plain3(value: f64) -> String {
    if value < 10.0 {
        format!("{value:.2}")
    } else if value < 100.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

fn scaled_unit(value: f64, step: f64, units: &[&str]) -> String {
    if !value.is_finite() || value < 0.0 {
        return UNKNOWN.to_owned();
    }
    let mut scaled = value;
    let mut unit = 0;
    while scaled >= step && unit + 1 < units.len() {
        scaled /= step;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", scaled.round(), units[0])
    } else {
        format!("{} {}", plain3(round3(scaled)), units[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_significant_digits_round_first_then_pick_the_tier() {
        let cases = [
            (0.0, "0"),
            (0.0049, "0"),
            (0.0051, "0.01"),
            (1.2449, "1.24"),
            (9.994, "9.99"),
            (9.996, "10.0"),
            (12.44, "12.4"),
            (99.94, "99.9"),
            (99.96, "100"),
            (812.4, "812"),
            (999.4, "999"),
            (999.6, "1.00k"),
            (1244.0, "1.24k"),
            (9994.0, "9.99k"),
            (9996.0, "10.0k"),
            (12_440.0, "12.4k"),
            (99_940.0, "99.9k"),
            (99_960.0, "100k"),
            (812_400.0, "812k"),
            (999_600.0, "1.00M"),
            (9_810_000.0, "9.81M"),
            (4.2e12, "4.20T"),
            (-12.44, "-12.4"),
            (f64::NAN, "—"),
            (f64::INFINITY, "—"),
        ];
        for (value, expected) in cases {
            assert_eq!(sig3(value), expected, "{value}");
        }
    }

    #[test]
    fn counts_are_exact() {
        assert_eq!(count(2_623_466.0), "2623466");
        assert_eq!(count(0.0), "0");
        assert_eq!(count(-0.0), "0");
        assert_eq!(count(f64::NAN), "—");
    }

    #[test]
    fn bytes_are_iec_and_rates_are_si() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(2048.0), "2.00 KiB");
        assert_eq!(bytes(12.4 * 1024.0 * 1024.0 * 1024.0), "12.4 GiB");
        assert_eq!(bytes(-1.0), "—");
        let gib = 1024.0 * 1024.0 * 1024.0;
        assert_eq!(bytes_of(14.4 * gib, 16.0 * gib), "14.4/16.0 GiB");
        assert_eq!(
            bytes_of(4.0 * 1024.0 * 1024.0, 16311.0 * 1024.0 * 1024.0),
            "0.00/15.9 GiB"
        );
        assert_eq!(bytes_of(300.0, 900.0), "300/900 B");
        assert_eq!(bytes_of(f64::NAN, 1.0), "—");
        assert_eq!(byte_rate(999.0), "999 B/s");
        assert_eq!(byte_rate(120_000_000.0), "120 MB/s");
        assert_eq!(byte_rate(2.31e9), "2.31 GB/s");
    }

    #[test]
    fn latencies_and_uptimes() {
        assert_eq!(latency(0.42), "420 ms");
        assert_eq!(latency(0.0123), "12.3 ms");
        assert_eq!(latency(0.9996), "1.00 s");
        assert_eq!(latency(1.244), "1.24 s");
        assert_eq!(uptime(8820.0), "02:27:00");
        assert_eq!(uptime(59.9), "00:00:59");
        assert_eq!(
            uptime(2.0 * 86_400.0 + 4.0 * 3600.0 + 12.0 * 60.0 + 9.0),
            "2d 04:12"
        );
        assert_eq!(uptime(f64::NAN), "—");
    }

    #[test]
    fn unknown_values() {
        assert_eq!(known(None, sig3), "—");
        assert_eq!(known(Some(3.0), sig3), "3.00");
    }
}
