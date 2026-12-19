//! Memory for integrated GPUs (GB10, Tegra), which have none of their own:
//! the system's RAM from `/proc/meminfo`, clamped by the cgroup v2 limit,
//! since `/proc/meminfo` shows the whole machine even in a memory-limited
//! container.

use std::fs;

/// Bytes used and total, as the GPU sees them: the cgroup's usage and limit
/// when a limit below the machine's memory applies, else the machine's.
pub fn memory() -> Option<(f64, f64)> {
    let machine = parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)?;
    let group = cgroup_dir().and_then(|dir| {
        let max = fs::read_to_string(format!("{dir}/memory.max")).ok()?;
        let current = fs::read_to_string(format!("{dir}/memory.current")).ok()?;
        parse_limit(&max, &current)
    });
    Some(combine(machine, group))
}

/// `MemTotal` and `MemAvailable` in bytes.
pub fn parse_meminfo(text: &str) -> Option<(f64, f64)> {
    let kib = |key: &str| {
        text.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?.strip_prefix(':')?;
            rest.trim().strip_suffix("kB")?.trim().parse::<f64>().ok()
        })
    };
    Some((kib("MemTotal")? * 1024.0, kib("MemAvailable")? * 1024.0))
}

/// The cgroup's limit and usage in bytes; `None` without a limit (`max`).
pub fn parse_limit(max: &str, current: &str) -> Option<(f64, f64)> {
    let max = max.trim().parse::<f64>().ok()?;
    let current = current.trim().parse::<f64>().ok()?;
    Some((max, current))
}

/// Used and total from the machine's `(total, available)` and the cgroup's
/// `(limit, usage)`, the tighter of the two.
pub fn combine(machine: (f64, f64), group: Option<(f64, f64)>) -> (f64, f64) {
    let (total, available) = machine;
    match group {
        Some((limit, usage)) if limit < total => (usage.min(limit), limit),
        _ => ((total - available).max(0.0), total),
    }
}

/// This process's cgroup v2 directory, from the `0::/path` line.
fn cgroup_dir() -> Option<String> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    Some(format!("/sys/fs/cgroup{}", path.trim_end_matches('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    #[test]
    fn meminfo_and_cgroup_limits() {
        let meminfo = "MemTotal:       125829120 kB\nMemFree:  1 kB\nMemAvailable:   62914560 kB\n";
        assert_eq!(parse_meminfo(meminfo), Some((120.0 * GIB, 60.0 * GIB)));
        assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
        assert_eq!(parse_limit("max\n", "5\n"), None, "no limit");
        assert_eq!(parse_limit("1024\n", "512\n"), Some((1024.0, 512.0)));

        let machine = (120.0 * GIB, 60.0 * GIB);
        assert_eq!(combine(machine, None), (60.0 * GIB, 120.0 * GIB));
        assert_eq!(
            combine(machine, Some((32.0 * GIB, 20.0 * GIB))),
            (20.0 * GIB, 32.0 * GIB),
            "a container sees its own limit"
        );
        assert_eq!(
            combine(machine, Some((500.0 * GIB, 20.0 * GIB))),
            (60.0 * GIB, 120.0 * GIB),
            "a limit above the machine changes nothing"
        );
    }

    #[test]
    fn reads_this_machine() {
        let (used, total) = memory().expect("Linux has /proc/meminfo");
        assert!(
            total > 0.0 && used >= 0.0 && used <= total,
            "{used} of {total}"
        );
    }
}
