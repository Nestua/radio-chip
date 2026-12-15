//! Antenna selection (R0-17; ADR 0009: more antennas than chains, a switch in front of the
//! chains, the choice made by the MAC from what each antenna last received).
//!
//! The PHY's part: a metric per antenna from the packet it received last — the channel's
//! energy Σ_k |Hs(k)|² from the integer path's channel estimate, which the receiver has
//! anyway (`rx_ofdm_fixed::FixedChannel::hs`) — and the rule that turns the metrics into a
//! choice of n antennas, the strongest. Over Rayleigh branches this is generalised selection
//! combining (G1: `tests/g1_antenna_select.rs`, `docs/gates/rx_ofdm.md`).

use crate::rx_front_fixed::IQ;

/// Σ |Hs(k)|² over every bin, exact (bins off the 52 used subcarriers are 0 in a channel
/// estimate). Each term < 2^(2W+3) for W + 2-bit Hs, so 64 of them fit 2W + 9 bits; u128
/// holds any W the path allows.
pub fn chain_energy(hs: &[IQ]) -> u128 {
    hs.iter()
        .map(|h| {
            let (r, i) = (i128::from(h.0), i128::from(h.1));
            (r * r + i * i).unsigned_abs()
        })
        .fold(0u128, u128::saturating_add)
}

/// The `n` antennas of the largest metrics, in index order; of equal metrics the lower
/// index. `None` for `n` of 0 or more than there are antennas.
pub fn select_chains(metric: &[u128], n: usize) -> Option<Vec<usize>> {
    if n == 0 || n > metric.len() {
        return None;
    }
    let mut order: Vec<usize> = (0..metric.len()).collect();
    // Stable: equal metrics keep their index order.
    order.sort_by(|&a, &b| metric[b].cmp(&metric[a]));
    let mut chosen = order.get(..n)?.to_vec();
    chosen.sort_unstable();
    Some(chosen)
}
