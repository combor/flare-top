//! Figures computed from Flare's counters.

use crate::model::derived::Derived;

use super::metrics::{
    ACCEPTANCE, ACCEPTED_DRAFT_TOKENS, DECODE_WEIGHT_BYTES, DEPTH, DRAFT_REQUEST_ROUNDS,
    SPECULATIVE_ROUNDS, VERIFICATION_DRAFT_TOKENS, VERIFICATION_REQUEST_ROUNDS, WEIGHT_BANDWIDTH,
};

/// Acceptance (drafts accepted per round), depth (drafts per verify step,
/// zero-draft rounds included) and the estimated weight bandwidth (verify
/// steps per second times the declared decode weight bytes).
pub fn derived() -> Vec<Derived> {
    vec![
        Derived {
            out: &ACCEPTANCE,
            needs: &[&ACCEPTED_DRAFT_TOKENS, &DRAFT_REQUEST_ROUNDS],
            calc: |w| w.ratio(&ACCEPTED_DRAFT_TOKENS, &DRAFT_REQUEST_ROUNDS),
        },
        Derived {
            out: &DEPTH,
            needs: &[&VERIFICATION_DRAFT_TOKENS, &VERIFICATION_REQUEST_ROUNDS],
            calc: |w| w.ratio(&VERIFICATION_DRAFT_TOKENS, &VERIFICATION_REQUEST_ROUNDS),
        },
        Derived {
            out: &WEIGHT_BANDWIDTH,
            needs: &[&SPECULATIVE_ROUNDS, &DECODE_WEIGHT_BYTES],
            calc: |w| {
                let bytes = w.gauge(&DECODE_WEIGHT_BYTES).filter(|b| *b > 0.0)?;
                Some(w.rate(&SPECULATIVE_ROUNDS)? * bytes)
            },
        },
    ]
}
