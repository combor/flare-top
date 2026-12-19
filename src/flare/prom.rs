//! A Prometheus text scanner: one pass, line by line, allocating only its
//! result. How a family folds comes from its `Metric`, not from `# TYPE`.

use std::{collections::HashMap, sync::Arc};

use crate::model::{
    batch::Batch,
    metric::{Agg, Instance, Metric},
};

/// Instances kept per `ByLabel` metric; the rest are counted, not stored.
pub const MAX_INSTANCES: usize = 64;
/// Buckets a histogram may have; one with more is dropped as malformed.
pub const MAX_BUCKETS: usize = 64;

/// What one scan saw. Every non-comment line is exactly one of matched,
/// unknown or malformed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    /// Lines of a known metric.
    pub matched: usize,
    /// Well-formed lines of metrics nobody asked for.
    pub unknown: usize,
    /// Lines with no parsable name or value.
    pub malformed: usize,
    /// `ByLabel` instances beyond `MAX_INSTANCES`.
    pub over_cap: usize,
}

/// Scans Prometheus text for a fixed set of metrics.
pub struct Scanner {
    table: HashMap<&'static str, &'static Metric>,
}

enum Fold {
    One(f64),
    Sum {
        total: f64,
        any: bool,
    },
    Max(Option<f64>),
    ByLabel(Vec<(Arc<str>, f64)>),
    Buckets {
        buckets: Vec<(f64, f64)>,
        lines: usize,
        broken: bool,
    },
}

impl Scanner {
    /// A scanner for `metrics`, looked up by Prometheus name.
    pub fn new(metrics: &[&'static Metric]) -> Scanner {
        Scanner {
            table: metrics.iter().map(|m| (m.id, *m)).collect(),
        }
    }

    /// Scans `text`, folds matching series and pushes the results into `out`.
    pub fn scan(&self, text: &str, out: &mut Batch) -> ScanStats {
        let mut stats = ScanStats::default();
        let mut order: Vec<&'static Metric> = Vec::new();
        let mut folds: HashMap<&'static str, Fold> = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(sample) = parse_line(line) else {
                stats.malformed += 1;
                continue;
            };
            let Some(&metric) = self.table.get(sample.name) else {
                stats.unknown += 1;
                continue;
            };
            stats.matched += 1;
            let fold = folds.entry(metric.id).or_insert_with(|| {
                order.push(metric);
                match metric.agg {
                    Agg::One => Fold::One(f64::NAN),
                    Agg::Sum => Fold::Sum {
                        total: 0.0,
                        any: false,
                    },
                    Agg::Max => Fold::Max(None),
                    Agg::ByLabel(_) => Fold::ByLabel(Vec::new()),
                    Agg::Buckets => Fold::Buckets {
                        buckets: Vec::new(),
                        lines: 0,
                        broken: false,
                    },
                }
            });
            let value = sample.value;
            match (fold, metric.agg) {
                (Fold::One(v), _) => *v = value,
                (Fold::Sum { total, any }, _) if value.is_finite() => {
                    *total += value;
                    *any = true;
                }
                (Fold::Max(max), _) if value.is_finite() => {
                    *max = Some(max.map_or(value, |m| m.max(value)))
                }
                (Fold::ByLabel(instances), Agg::ByLabel(key)) => {
                    let label = label_value(sample.labels, key).unwrap_or_default();
                    if let Some(i) = instances.iter().position(|(l, _)| **l == *label) {
                        instances[i].1 = value;
                    } else if instances.len() < MAX_INSTANCES {
                        instances.push((Arc::from(label), value));
                    } else {
                        stats.over_cap += 1;
                    }
                }
                (
                    Fold::Buckets {
                        buckets,
                        lines,
                        broken,
                    },
                    _,
                ) => {
                    *lines += 1;
                    let le = label_value(sample.labels, "le")
                        .and_then(|le| le.trim().parse::<f64>().ok());
                    match le {
                        Some(le) if value.is_finite() && buckets.len() < MAX_BUCKETS => {
                            buckets.push((le, value));
                        }
                        _ => *broken = true,
                    }
                }
                _ => {}
            }
        }
        for metric in order {
            match folds.remove(metric.id) {
                Some(Fold::One(v)) => {
                    out.push(metric, v);
                }
                Some(Fold::Sum { total, any }) => {
                    out.push(metric, if any { total } else { f64::NAN });
                }
                Some(Fold::Max(max)) => {
                    out.push(metric, max.unwrap_or(f64::NAN));
                }
                Some(Fold::ByLabel(instances)) => {
                    for (label, value) in instances {
                        out.push_at(metric, Instance::Label(label), value);
                    }
                }
                Some(Fold::Buckets {
                    buckets,
                    lines,
                    broken,
                }) => match cumulative(buckets, broken) {
                    Some((bounds, counts)) => {
                        out.histogram(metric, bounds, counts);
                    }
                    None => {
                        stats.matched -= lines;
                        stats.malformed += lines;
                    }
                },
                None => {}
            }
        }
        stats
    }
}

/// Bounds and counts in `le` order, if they make a histogram: distinct bounds
/// ending at `+Inf` and counts that never decrease.
fn cumulative(mut buckets: Vec<(f64, f64)>, broken: bool) -> Option<(Vec<f64>, Vec<f64>)> {
    if broken {
        return None;
    }
    buckets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ends_at_inf = buckets.last().is_some_and(|(le, _)| *le == f64::INFINITY);
    let ordered = buckets
        .windows(2)
        .all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1);
    (ends_at_inf && ordered).then(|| buckets.into_iter().unzip())
}

struct Sample<'a> {
    name: &'a str,
    labels: &'a str,
    value: f64,
}

/// `name{labels} value [timestamp]`; `None` if malformed. NaN and ±Inf parse
/// (as unknown values), and a timestamp must be an integer.
fn parse_line(line: &str) -> Option<Sample<'_>> {
    let name_end = line
        .find(|c: char| c == '{' || c.is_ascii_whitespace())
        .unwrap_or(line.len());
    let name = &line[..name_end];
    if !valid_name(name) {
        return None;
    }
    let mut rest = &line[name_end..];
    let mut labels = "";
    if rest.starts_with('{') {
        let close = closing_brace(rest)?;
        labels = &rest[1..close];
        rest = &rest[close + 1..];
    }
    let mut tokens = rest.split_ascii_whitespace();
    let value = tokens.next()?.parse::<f64>().ok()?;
    if let Some(timestamp) = tokens.next() {
        timestamp.parse::<i64>().ok()?;
    }
    if tokens.next().is_some() {
        return None;
    }
    Some(Sample {
        name,
        labels,
        value,
    })
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
}

/// The index of the `}` closing a label set that starts at index 0, honouring
/// quotes and backslash escapes.
fn closing_brace(text: &str) -> Option<usize> {
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        match (in_quotes, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') => in_quotes = false,
            (false, _, '"') => in_quotes = true,
            (false, _, '}') => return Some(i),
            _ => {}
        }
    }
    None
}

/// The unescaped value of label `key` in `a="1",b="2"`.
fn label_value(labels: &str, key: &str) -> Option<String> {
    let mut rest = labels;
    loop {
        rest = rest.trim_start_matches([',', ' ']);
        if rest.is_empty() {
            return None;
        }
        let (name, after) = rest.split_once('=')?;
        let after = after.strip_prefix('"')?;
        let mut value = String::new();
        let mut escaped = false;
        let mut end = None;
        for (i, c) in after.char_indices() {
            match (escaped, c) {
                (true, 'n') => {
                    value.push('\n');
                    escaped = false;
                }
                (true, c) => {
                    value.push(c);
                    escaped = false;
                }
                (false, '\\') => escaped = true,
                (false, '"') => {
                    end = Some(i);
                    break;
                }
                (false, c) => value.push(c),
            }
        }
        let end = end?;
        if name.trim() == key {
            return Some(value);
        }
        rest = &after[end + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        flare::metrics::{self, ALL},
        model::metric::Unit,
    };

    const FIXTURE: &str = include_str!("../../tests/fixtures/metrics.txt");

    fn non_comment_lines(text: &str) -> usize {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .count()
    }

    fn scan(metrics: &[&'static Metric], text: &str) -> (Batch, ScanStats) {
        let mut batch = Batch::default();
        let stats = Scanner::new(metrics).scan(text, &mut batch);
        (batch, stats)
    }

    #[test]
    fn the_fixture_has_every_metric_and_nothing_malformed() {
        let (batch, stats) = scan(ALL, FIXTURE);
        for metric in ALL {
            assert!(
                batch.carries(metric),
                "{} is missing from the fixture",
                metric.id
            );
        }
        assert_eq!(stats.malformed, 0);
        assert_eq!(
            stats.unknown, 3,
            "one unread series and a histogram's _sum and _count"
        );
        assert_eq!(stats.matched + stats.unknown, non_comment_lines(FIXTURE));
    }

    #[test]
    fn sums_include_non_contiguous_groups() {
        let (batch, _) = scan(ALL, FIXTURE);
        assert_eq!(batch.value(&metrics::SPECULATIVE_ROUNDS), Some(1525.0));
        assert_eq!(
            batch.value(&metrics::HOST_CACHE_BYTES_OUT),
            Some(13_314_398_618.0)
        );
    }

    #[test]
    fn hundreds_of_label_sets_are_summed_without_a_cap() {
        let text: String = (0..200)
            .map(|i| {
                format!(
                    "flare_speculative_rounds_total{{batch=\"{}\",width=\"{}\"}} 2\n",
                    i % 64,
                    i
                )
            })
            .collect();
        let (batch, stats) = scan(ALL, &text);
        assert_eq!(batch.value(&metrics::SPECULATIVE_ROUNDS), Some(400.0));
        assert_eq!(stats.over_cap, 0);
    }

    #[test]
    fn awkward_but_valid_lines() {
        const A: Metric = Metric::gauge("a", "A", Unit::Count);
        const B: Metric = Metric::gauge("b", "B", Unit::Count);
        const C: Metric = Metric::gauge("c", "C", Unit::Count);
        let text = "a{x=\"}\"} 1\nb{x=\"\\\"\",y=\"z\"} +Inf 1700000000000\nc 4";
        let (batch, stats) = scan(&[&A, &B, &C], text);
        assert_eq!(
            stats,
            ScanStats {
                matched: 3,
                ..ScanStats::default()
            }
        );
        assert_eq!(batch.value(&A), Some(1.0));
        assert_eq!(
            batch.value(&B),
            Some(f64::INFINITY),
            "matched; the store treats ±Inf as unknown"
        );
        assert_eq!(batch.value(&C), Some(4.0), "no trailing newline");
    }

    #[test]
    fn malformed_lines_are_counted() {
        let text = "flare_active_requests\n{a=\"b\"} 1\nflare_active_requests abc\n\
                    flare_active_requests 1 2 3\nflare_active_requests{a=\"b} 1\n9bad 1\nflare_active_requests 1 1.5";
        let (batch, stats) = scan(ALL, text);
        assert_eq!(stats.malformed, 7);
        assert!(batch.is_empty());
    }

    #[test]
    fn nan_sums_are_unknown_and_one_keeps_the_last_value() {
        const SUM: Metric = Metric::counter("s", "S", Unit::PerSec).summed();
        const ONE: Metric = Metric::gauge("o", "O", Unit::Count);
        const MAX: Metric = Metric::gauge("m", "M", Unit::Count).max_of();
        let (batch, _) = scan(
            &[&SUM, &ONE, &MAX],
            "s{a=\"1\"} NaN\no 1\no 2\nm{c=\"0\"} 3\nm{c=\"1\"} 11\nm{c=\"2\"} 5",
        );
        assert!(batch.value(&SUM).is_some_and(f64::is_nan));
        assert_eq!(batch.value(&ONE), Some(2.0));
        assert_eq!(batch.value(&MAX), Some(11.0));
    }

    #[test]
    fn by_label_keeps_instances_up_to_the_cap() {
        const API: Metric =
            Metric::counter("flare_http_requests_total", "HTTP", Unit::PerSec).by_label("api");
        let (batch, _) = scan(&[&API], FIXTURE);
        let labels: Vec<String> = batch
            .readings()
            .iter()
            .filter_map(|r| match &r.instance {
                Instance::Label(l) => Some(l.to_string()),
                _ => None,
            })
            .collect();
        // The fixture's \" and \\ escapes are undone, so its "\\n" becomes a backslash and an n.
        assert_eq!(
            labels,
            vec!["chat".to_owned(), "say \"}\" twice\\n".to_owned()]
        );

        let many: String = (0..70)
            .map(|i| format!("flare_http_requests_total{{api=\"a{i}\"}} 1\n"))
            .collect();
        let (batch, stats) = scan(&[&API], &many);
        assert_eq!(batch.readings().len(), MAX_INSTANCES);
        assert_eq!(stats.over_cap, 6);
    }

    #[test]
    fn every_truncation_and_mutation_is_safe() {
        let scanner = Scanner::new(ALL);
        let check = |text: &str| {
            let mut batch = Batch::default();
            let stats = scanner.scan(text, &mut batch);
            assert_eq!(
                stats.matched + stats.unknown + stats.malformed,
                non_comment_lines(text)
            );
        };
        for end in (0..=FIXTURE.len()).filter(|&i| FIXTURE.is_char_boundary(i)) {
            check(&FIXTURE[..end]);
        }
        let mut seed: u64 = 0x5eed;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        let replacements = b"{}\"\\ =,#\n0123456789.eE+-xaZ_:";
        for _ in 0..2000 {
            let mut bytes = FIXTURE.as_bytes().to_vec();
            for _ in 0..4 {
                let at = next() % bytes.len();
                bytes[at] = replacements[next() % replacements.len()];
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                check(text);
            }
        }
    }

    #[test]
    fn histograms_fold_into_cumulative_buckets() {
        const H: Metric = Metric::counter("h_bucket", "H", Unit::Seconds).buckets();
        let text = "h_bucket{le=\"0.5\"} 3\nh_bucket{le=\"+Inf\"} 7\nh_bucket{le=\"0.001\"} 1\nh_sum 2.5\nh_count 7";
        let (batch, stats) = scan(&[&H], text);
        let [h] = batch.histograms() else {
            panic!("one histogram");
        };
        assert_eq!(h.bounds, [0.001, 0.5, f64::INFINITY]);
        assert_eq!(h.counts, [1.0, 3.0, 7.0]);
        assert_eq!((stats.matched, stats.unknown), (3, 2));

        for broken in [
            "h_bucket{le=\"0.5\"} 3\nh_bucket{le=\"1\"} 2\nh_bucket{le=\"+Inf\"} 7",
            "h_bucket{le=\"0.5\"} 3\nh_bucket{le=\"1\"} 4",
            "h_bucket{le=\"x\"} 3\nh_bucket{le=\"+Inf\"} 4",
            "h_bucket{le=\"1\"} 3\nh_bucket{le=\"1\"} 3\nh_bucket{le=\"+Inf\"} 4",
        ] {
            let (batch, stats) = scan(&[&H], broken);
            assert!(batch.histograms().is_empty(), "{broken:?}");
            assert_eq!(stats.matched, 0, "{broken:?}");
            assert_eq!(stats.malformed, non_comment_lines(broken), "{broken:?}");
        }
    }
}
