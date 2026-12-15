//! G1 gate of antenna selection (R0-17, ADR 0009: more antennas than chains; `docs/gates/
//! rx_ofdm.md`, G0 of 2026-12-15 "antenna selection"): `antenna_select::{chain_energy,
//! select_chains}`.
//!
//! References (not ours):
//! 1. Generalised selection combining over i.i.d. Rayleigh branches: the n strongest of M,
//!    combined by maximal ratio, have a mean SNR of Γ·n·(1 + Σ_{k=n+1}^{M} 1/k) (M.-S. Alouini,
//!    M. K. Simon, "An MGF-based performance analysis of generalized selection combining over
//!    Rayleigh fading channels", IEEE Trans. Commun. 48(3), 2000; n = M is MRC's M·Γ, n = 1
//!    selection's Γ·Σ 1/k).
//! 2. Selection of the strongest of M: P(γ ≤ x) = (1 − e^{−x/Γ})^M (Jakes, *Microwave Mobile
//!    Communications*, §5.2; Proakis, *Digital Communications*).
//!
//! The metric is measured as the receiver measures it: each antenna's two long training
//! symbols through the integer path's channel estimate, 12-bit samples, noise at 10 dB.

#![allow(clippy::unwrap_used)]

use radio_phy::antenna_select::{chain_energy, select_chains};
use radio_phy::channel::{awgn, mean_power, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_ofdm_fixed::{estimate_channel_fixed, to_fixed, FixedOfdmConfig};

const M: usize = 8;
const GAMMA_DB: f64 = 10.0;
const FFT_START: usize = 188;

fn ltf_field() -> Vec<Sample> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let x: Vec<Sample> = build_ppdu(&[0u8; 20], Rate::R6, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect();
    let k = 1.0 / mean_power(&x).sqrt();
    x.iter().map(|s| (s.0 * k, s.1 * k)).collect()
}

/// One draw: M flat Rayleigh gains (E|h|² = 1), each antenna's samples at Γ, the metric of
/// each from its channel estimate. Returns (|h_i|², metric_i).
fn draw(x: &[Sample], rng: &mut Rng) -> (Vec<f64>, Vec<u128>) {
    let fx = FixedOfdmConfig::default();
    let mut power = Vec::with_capacity(M);
    let mut metric = Vec::with_capacity(M);
    for _ in 0..M {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let h = (s * rng.gaussian(), s * rng.gaussian());
        let y: Vec<Sample> = x
            .iter()
            .map(|v| (v.0 * h.0 - v.1 * h.1, v.0 * h.1 + v.1 * h.0))
            .collect();
        // Noise against the antenna's mean power (Γ per antenna), one gain for all
        // antennas: 1.0 is −12 dBFS of 12 bits, so a deep fade sits low in the converter.
        let y = awgn(&y, GAMMA_DB, 1.0, rng);
        let z = to_fixed(&y, 2048.0 * 10f64.powf(-12.0 / 20.0), 12);
        let ch = estimate_channel_fixed(&z[FFT_START..FFT_START + 128], &fx).unwrap();
        power.push(h.0 * h.0 + h.1 * h.1);
        metric.push(chain_energy(&ch.hs));
    }
    (power, metric)
}

fn gsc_mean(n: usize) -> f64 {
    n as f64 * (1.0 + (n + 1..=M).map(|k| 1.0 / k as f64).sum::<f64>())
}

#[test]
fn the_n_strongest_of_eight_give_generalised_selection_combinings_mean() {
    let x = ltf_field();
    let mut rng = Rng::new(0x0001_75e1);
    let trials: usize = 4000;
    let ns = [1usize, 2, 4, 8];
    let mut sum = [0.0f64; 4];
    let mut genie = [0usize; 4];
    for _ in 0..trials {
        let (power, metric) = draw(&x, &mut rng);
        let mut order: Vec<usize> = (0..M).collect();
        order.sort_by(|&a, &b| power[b].total_cmp(&power[a]));
        for (j, &n) in ns.iter().enumerate() {
            let sel = select_chains(&metric, n).unwrap();
            assert_eq!(sel.len(), n);
            sum[j] += sel.iter().map(|&i| power[i]).sum::<f64>();
            let mut best: Vec<usize> = order[..n].to_vec();
            best.sort_unstable();
            genie[j] += usize::from(sel == best);
        }
    }
    for (j, &n) in ns.iter().enumerate() {
        let mean = sum[j] / trials as f64;
        let want = gsc_mean(n);
        println!(
            "n = {n} of {M}: mean SNR/Γ {mean:.3}, Alouini–Simon {want:.3} ({:+.2} %), the genie's choice in {} of {trials}",
            100.0 * (mean / want - 1.0),
            genie[j]
        );
        // The mean's standard error is under 1 % at 4000 draws; estimation at 10 dB over
        // 104 bins costs a few swaps between nearly equal antennas, worth far less.
        assert!(
            (mean / want - 1.0).abs() < 0.03,
            "n = {n}: {mean} against {want}"
        );
        assert!(genie[j] * 100 >= trials * 90, "n = {n}: {}", genie[j]);
    }
}

/// Kolmogorov–Smirnov distance of the sorted `v` to (1 − e^{−x})^M.
fn ks_to_selection(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len() as f64;
    v.iter()
        .enumerate()
        .map(|(i, &x)| {
            let f = (1.0f64 - (-x).exp()).powi(M as i32);
            (f - i as f64 / n).abs().max((f - (i + 1) as f64 / n).abs())
        })
        .fold(0.0, f64::max)
}

#[test]
fn the_strongest_of_eight_follows_selections_distribution() {
    let x = ltf_field();
    let mut rng = Rng::new(0x0001_75e2);
    let trials: usize = 16000;
    let (mut picked, mut genie): (Vec<f64>, Vec<f64>) = (0..trials)
        .map(|_| {
            let (power, metric) = draw(&x, &mut rng);
            let best = power.iter().copied().fold(0.0, f64::max);
            (power[select_chains(&metric, 1).unwrap()[0]], best)
        })
        .unzip();
    // The 1 % critical value: a gate that fails one run in a hundred by chance is too many.
    let critical = 1.63 / (trials as f64).sqrt();
    let (d, d_genie) = (ks_to_selection(&mut picked), ks_to_selection(&mut genie));
    println!(
        "KS distance: the choice from the estimates {d:.4}, the true strongest {d_genie:.4} (1 % critical value {critical:.4})"
    );
    // The draws themselves follow the reference: the true strongest passes the test at 1 %.
    assert!(
        d_genie < critical,
        "KS distance of the true strongest {d_genie}"
    );
    // The estimates at 10 dB swap nearly equal antennas in a few % of the draws, which moves
    // the distribution down by a little in its middle: bounded at twice the critical value.
    assert!(d < 2.0 * critical, "KS distance {d}");
}

#[test]
fn the_choice_is_the_largest_metrics_ties_to_the_lower_index_in_index_order() {
    assert_eq!(select_chains(&[5, 9, 1, 9, 7], 2), Some(vec![1, 3]));
    assert_eq!(select_chains(&[5, 9, 1, 9, 7], 3), Some(vec![1, 3, 4]));
    assert_eq!(select_chains(&[4, 4, 4], 2), Some(vec![0, 1]));
    assert_eq!(select_chains(&[3, 1, 2], 3), Some(vec![0, 1, 2]));
    assert_eq!(select_chains(&[3, 1, 2], 0), None);
    assert_eq!(select_chains(&[3, 1, 2], 4), None);
    assert_eq!(select_chains(&[], 1), None);
}

#[test]
fn the_metric_is_the_channels_energy_over_the_used_subcarriers() {
    let fx = FixedOfdmConfig::default();
    let x = ltf_field();
    let z = to_fixed(&x, 2048.0 * 10f64.powf(-12.0 / 20.0), 12);
    let ch = estimate_channel_fixed(&z[FFT_START..FFT_START + 128], &fx).unwrap();
    let want: u128 = ch
        .hs
        .iter()
        .map(|h| (i128::from(h.0).pow(2) + i128::from(h.1).pow(2)) as u128)
        .sum();
    assert_eq!(chain_energy(&ch.hs), want);
    // At full scale of W + 2 bits on all 64 bins (only 52 are ever used): no overflow.
    let top = -(1i64 << (fx.fft_bits + 1));
    let big = [(top, top); 64];
    assert_eq!(
        chain_energy(&big),
        64 * 2 * (1u128 << (2 * (fx.fft_bits + 1)))
    );
}
