//! Figures computed from Flare's counters.

use crate::model::derived::Derived;

use super::metrics::{
    ACCEPTANCE, ACCEPTED_DRAFT_TOKENS, CACHE_HITS, CACHE_LOOKUPS, DECODE_WEIGHT_BYTES, DEPTH,
    DRAFT_REQUEST_ROUNDS, ENGINE_BUSY, ENGRAM_HIT_RATE, ENGRAM_HITS, ENGRAM_MISSES,
    EXECUTION_NANOSECONDS, EXECUTIONS, FLARE_CPU, HOST_CACHE_HITS, HOST_CACHE_LOOKUPS,
    HOST_HIT_RATE, PREFIX_HIT_RATE, PROCESS_CPU, SPECULATIVE_ROUNDS, STEP_TIME,
    VERIFICATION_DRAFT_TOKENS, VERIFICATION_REQUEST_ROUNDS, WEIGHT_BANDWIDTH,
};

/// Nanoseconds in a second.
const NANOS: f64 = 1e9;

/// Acceptance (drafts accepted per round), depth (drafts per verify step,
/// zero-draft rounds included), the estimated weight bandwidth (verify steps
/// per second times the declared decode weight bytes), engine busy time and
/// step time, the three cache hit rates, and Flare's CPU use. The plotted
/// ratios (acceptance, depth, prefix and engram hit rates) read 0 while their
/// denominator did not move, so an idle server draws 0, not a gap.
pub fn derived() -> Vec<Derived> {
    vec![
        Derived {
            out: &ACCEPTANCE,
            needs: &[&ACCEPTED_DRAFT_TOKENS, &DRAFT_REQUEST_ROUNDS],
            calc: |w| w.ratio_or_zero(&ACCEPTED_DRAFT_TOKENS, &DRAFT_REQUEST_ROUNDS),
        },
        Derived {
            out: &DEPTH,
            needs: &[&VERIFICATION_DRAFT_TOKENS, &VERIFICATION_REQUEST_ROUNDS],
            calc: |w| w.ratio_or_zero(&VERIFICATION_DRAFT_TOKENS, &VERIFICATION_REQUEST_ROUNDS),
        },
        Derived {
            out: &WEIGHT_BANDWIDTH,
            needs: &[&SPECULATIVE_ROUNDS, &DECODE_WEIGHT_BYTES],
            calc: |w| {
                let bytes = w.gauge(&DECODE_WEIGHT_BYTES).filter(|b| *b > 0.0)?;
                Some(w.rate(&SPECULATIVE_ROUNDS)? * bytes)
            },
        },
        Derived {
            out: &ENGINE_BUSY,
            needs: &[&EXECUTION_NANOSECONDS],
            calc: |w| Some((w.rate(&EXECUTION_NANOSECONDS)? / NANOS * 100.0).clamp(0.0, 100.0)),
        },
        Derived {
            out: &STEP_TIME,
            needs: &[&EXECUTION_NANOSECONDS, &EXECUTIONS],
            calc: |w| Some(w.ratio(&EXECUTION_NANOSECONDS, &EXECUTIONS)? / NANOS),
        },
        Derived {
            out: &PREFIX_HIT_RATE,
            needs: &[&CACHE_HITS, &CACHE_LOOKUPS],
            calc: |w| Some(w.ratio_or_zero(&CACHE_HITS, &CACHE_LOOKUPS)? * 100.0),
        },
        Derived {
            out: &HOST_HIT_RATE,
            needs: &[&HOST_CACHE_HITS, &HOST_CACHE_LOOKUPS],
            calc: |w| Some(w.ratio(&HOST_CACHE_HITS, &HOST_CACHE_LOOKUPS)? * 100.0),
        },
        Derived {
            out: &ENGRAM_HIT_RATE,
            needs: &[&ENGRAM_HITS, &ENGRAM_MISSES],
            calc: |w| {
                let (hits, misses) = (w.delta(&ENGRAM_HITS)?, w.delta(&ENGRAM_MISSES)?);
                let total = hits + misses;
                Some(if total > 0.0 {
                    hits / total * 100.0
                } else {
                    0.0
                })
            },
        },
        Derived {
            out: &FLARE_CPU,
            needs: &[&PROCESS_CPU],
            calc: |w| Some(w.rate(&PROCESS_CPU)? * 100.0),
        },
    ]
}
