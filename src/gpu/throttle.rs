//! Clock-event (throttle) bits, and the one-word state of a GPU.
//!
//! A non-zero mask does not mean throttled: an idle GPU reports 0x1, and a
//! GPU limiting itself to its power budget under load reports 0x4. Only the
//! hardware bits are faults. Bits 0x200 and 0x400 are not decoded.

use crate::model::alarm::Severity;

/// One clock-event bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reason {
    /// The bit.
    pub bit: u64,
    /// What it means, in a few words.
    pub label: &'static str,
    /// How bad it is.
    pub severity: Severity,
}

const fn reason(bit: u64, label: &'static str, severity: Severity) -> Reason {
    Reason {
        bit,
        label,
        severity,
    }
}

/// Every decoded bit, worst first.
pub const REASONS: [Reason; 9] = [
    reason(0x8, "hw slowdown", Severity::Alert),
    reason(0x40, "hw thermal", Severity::Alert),
    reason(0x80, "hw power brake", Severity::Alert),
    reason(0x20, "sw thermal", Severity::Notice),
    reason(0x4, "sw power cap", Severity::Quiet),
    reason(0x2, "app clocks", Severity::Quiet),
    reason(0x10, "sync boost", Severity::Quiet),
    reason(0x100, "display clock", Severity::Quiet),
    reason(0x1, "idle", Severity::Quiet),
];

/// The decoded reasons in `bits`, worst first.
pub fn decode(bits: u64) -> impl Iterator<Item = &'static Reason> {
    REASONS.iter().filter(move |r| bits & r.bit != 0)
}

/// The decoded reasons joined with `, `, or `none`.
pub fn describe(bits: u64) -> String {
    let labels: Vec<&str> = decode(bits).map(|r| r.label).collect();
    if labels.is_empty() {
        "none".to_owned()
    } else {
        labels.join(", ")
    }
}

/// What the status field of a GPU looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vitals {
    /// The GPU does not answer.
    pub lost: bool,
    /// Clock-event bits.
    pub throttle: Option<u64>,
    /// Temperature, °C.
    pub temp_c: Option<f64>,
    /// Slowdown threshold, °C.
    pub slowdown_c: Option<f64>,
    /// Memory used, bytes.
    pub mem_used: Option<f64>,
    /// Memory total, bytes.
    pub mem_total: Option<f64>,
    /// P-state.
    pub pstate: Option<u8>,
}

/// Within this many degrees of the slowdown threshold is a notice.
const WARM_MARGIN: f64 = 10.0;

/// The worst state of a GPU and one short word for it (at most five
/// characters, so a glyph, a space and the word fit the 7-cell status field).
/// When all is well the word is the P-state, `P0`.
pub fn status(v: &Vitals) -> (Severity, String) {
    let bits = v.throttle.unwrap_or(0);
    let memory = match (v.mem_used, v.mem_total) {
        (Some(used), Some(total)) if total > 0.0 => Some(used / total),
        _ => None,
    };
    let headroom = match (v.temp_c, v.slowdown_c) {
        (Some(temp), Some(slowdown)) => Some(slowdown - temp),
        _ => None,
    };
    let checks: [(bool, Severity, &str); 9] = [
        (v.lost, Severity::Alert, "lost"),
        (bits & 0x8 != 0, Severity::Alert, "hw"),
        (bits & 0x40 != 0, Severity::Alert, "therm"),
        (bits & 0x80 != 0, Severity::Alert, "brake"),
        (headroom.is_some_and(|h| h <= 0.0), Severity::Alert, "hot"),
        (memory.is_some_and(|m| m >= 0.97), Severity::Alert, "mem"),
        (bits & 0x20 != 0, Severity::Notice, "therm"),
        (
            headroom.is_some_and(|h| h <= WARM_MARGIN),
            Severity::Notice,
            "warm",
        ),
        (memory.is_some_and(|m| m >= 0.90), Severity::Notice, "mem"),
    ];
    match checks.iter().find(|(hit, ..)| *hit) {
        Some(&(_, severity, word)) => (severity, word.to_owned()),
        None => (
            Severity::Quiet,
            v.pstate.map_or_else(|| "—".to_owned(), |p| format!("P{p}")),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_worst_first_and_ignores_undecoded_bits() {
        assert_eq!(describe(0), "none");
        assert_eq!(describe(0x400), "none", "reliability is not decoded");
        assert_eq!(describe(0x1), "idle");
        assert_eq!(describe(0x4 | 0x8), "hw slowdown, sw power cap");
        let worst = decode(0x24).next().map(|r| r.severity);
        assert_eq!(worst, Some(Severity::Notice));
    }

    #[test]
    fn status_takes_the_worst_condition() {
        let calm = Vitals {
            pstate: Some(0),
            temp_c: Some(71.0),
            slowdown_c: Some(95.0),
            mem_used: Some(14.0),
            mem_total: Some(16.0),
            throttle: Some(0x4),
            ..Vitals::default()
        };
        let word = |v: Vitals| status(&v);
        assert_eq!(word(calm), (Severity::Quiet, "P0".to_owned()));
        assert_eq!(
            word(Vitals {
                throttle: Some(0x20),
                ..calm
            }),
            (Severity::Notice, "therm".to_owned())
        );
        assert_eq!(
            word(Vitals {
                throttle: Some(0x28),
                ..calm
            }),
            (Severity::Alert, "hw".to_owned())
        );
        assert_eq!(
            word(Vitals {
                temp_c: Some(86.0),
                ..calm
            }),
            (Severity::Notice, "warm".to_owned())
        );
        assert_eq!(
            word(Vitals {
                temp_c: Some(95.0),
                ..calm
            }),
            (Severity::Alert, "hot".to_owned())
        );
        assert_eq!(
            word(Vitals {
                mem_used: Some(15.6),
                ..calm
            }),
            (Severity::Alert, "mem".to_owned())
        );
        assert_eq!(
            word(Vitals { lost: true, ..calm }),
            (Severity::Alert, "lost".to_owned())
        );
        assert_eq!(word(Vitals::default()), (Severity::Quiet, "—".to_owned()));
    }
}
