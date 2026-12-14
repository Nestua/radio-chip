//! G1 gate for R0-17: the common phase per transceiver (the founder's decision of
//! 2026-12-14, `docs/gates/rx_ofdm.md`). The chains of a link share one reference clock but
//! each transceiver's synthesiser has its own phase noise, so each transceiver's chains are
//! turned by their own common phase ψ_t.
//!
//! References: a phase common to a transceiver's chains is removed exactly, so without noise
//! the receiver must give the transmitted symbols and the very tracker state it gives
//! without the phases; with noise, maximal-ratio combining's gain γ_Σ = Σᵢ γᵢ (Goldsmith,
//! Wireless Communications, §7.2.4) less the small cost of one phase estimate per
//! transceiver; and one transceiver is `equalise_chains` to the bit.

#![allow(clippy::unwrap_used)]

use std::f64::consts::PI;

use radio_phy::channel::{ifft, Rng, Sample};
use radio_phy::modulation::Modulation;
use radio_phy::ofdm::{data_subcarriers, fft_bin, pilot_polarity, PILOT_SUBCARRIERS};
use radio_phy::rx_ofdm::{
    equalise_chains, equalise_transceivers, timing_weights, ChannelEstimate, RxOfdmConfig, Tracking,
};

fn cn(rng: &mut Rng, var: f64) -> Sample {
    let s = (var / 2.0).sqrt();
    (rng.gaussian() * s, rng.gaussian() * s)
}

fn cmul(a: Sample, b: Sample) -> Sample {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn rayleigh(rng: &mut Rng) -> ChannelEstimate {
    let mut h = [(0.0, 0.0); 64];
    for c in -26i8..=26 {
        if c != 0 {
            h[fft_bin(c)] = cn(rng, 1.0);
        }
    }
    h
}

/// One symbol (data `x` on the air, pilots with their signs) through `h`, turned by `psi` and
/// by a timing slope of `delay` samples, plus noise of variance `n0` a bin.
#[allow(clippy::too_many_arguments)]
fn received(
    x: &[Sample; 48],
    h: &ChannelEstimate,
    n0: f64,
    psi: f64,
    delay: f64,
    polarity_index: usize,
    rng: &mut Rng,
) -> Vec<Sample> {
    let turn = |v: Sample, c: i8| {
        let a = psi + 2.0 * PI * f64::from(c) * delay / 64.0;
        cmul(v, (a.cos(), a.sin()))
    };
    let mut z = [(0.0, 0.0); 64];
    for (c, xv) in data_subcarriers().iter().zip(x) {
        let b = fft_bin(*c);
        let n = cn(rng, n0);
        let y = turn(cmul(h[b], *xv), *c);
        z[b] = (y.0 + n.0, y.1 + n.1);
    }
    let pol = f64::from(pilot_polarity(polarity_index));
    for (c, s) in PILOT_SUBCARRIERS.iter().zip([1.0, 1.0, 1.0, -1.0]) {
        let b = fft_bin(*c);
        let n = cn(rng, n0);
        let y = turn((h[b].0 * s * pol, h[b].1 * s * pol), *c);
        z[b] = (y.0 + n.0, y.1 + n.1);
    }
    ifft(&z).unwrap()
}

fn qpsk(rng: &mut Rng) -> [Sample; 48] {
    let s = |r: &mut Rng| if r.uniform() < 0.5 { -1.0 } else { 1.0 };
    std::array::from_fn(|_| (s(rng), s(rng)))
}

fn on_air(x: &[Sample; 48]) -> [Sample; 48] {
    let k = std::f64::consts::FRAC_1_SQRT_2;
    std::array::from_fn(|i| (x[i].0 * k, x[i].1 * k))
}

#[test]
fn one_transceiver_is_equalise_chains() {
    let mut rng = Rng::new(0x17_5000);
    for cfg in [
        RxOfdmConfig::default(),
        RxOfdmConfig {
            timing_tracking: false,
            ..RxOfdmConfig::default()
        },
    ] {
        for n in [1usize, 2, 4, 8] {
            let mut ta = Tracking::from_clock_offset(20.0);
            let mut tb = ta;
            for sym in 0..30 {
                let hs: Vec<ChannelEstimate> = (0..n).map(|_| rayleigh(&mut rng)).collect();
                let ws: Vec<Vec<Sample>> = (0..n)
                    .map(|_| (0..64).map(|_| cn(&mut rng, 1.0)).collect())
                    .collect();
                let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
                let a = equalise_chains(&wr, &hs, sym, Modulation::Qam64, &cfg, &mut ta);
                let b = equalise_transceivers(
                    &wr,
                    &hs,
                    &vec![0; n],
                    sym,
                    Modulation::Qam64,
                    &cfg,
                    &mut tb,
                )
                .map(|(e, phases)| {
                    assert_eq!(phases.len(), 1);
                    assert_eq!(phases[0].to_bits(), e.common_phase.to_bits());
                    e
                });
                assert_eq!(a, b, "N {n}, symbol {sym}");
                assert_eq!(ta, tb, "N {n}, symbol {sym}: tracker");
            }
        }
    }
}

#[test]
fn without_noise_each_transceivers_phase_is_removed() {
    // 8 chains on 4 transceivers, each transceiver turned by its own ψ_t (wandering ±π), the
    // window drifting 0.03 samples a symbol: the points are the symbols, each transceiver's
    // phase is its ψ_t more, and points and tracker are what the same signal gives with no ψ
    // (the first symbol, before any drift, exactly the transmitted points).
    let cfg = RxOfdmConfig::default();
    let mut rng = Rng::new(0x17_6000);
    let groups = [0usize, 0, 1, 1, 2, 2, 3, 3];
    let hs: Vec<ChannelEstimate> = (0..8).map(|_| rayleigh(&mut rng)).collect();
    let mut psi = [0.0f64; 4];
    let mut t_ref = Tracking::from_clock_offset(0.0);
    let mut t = t_ref;
    for sym in 0..60 {
        for p in psi.iter_mut() {
            *p += 0.3 * rng.gaussian();
        }
        let x = qpsk(&mut rng);
        let delay = 0.03 * sym as f64;
        let turned: Vec<Vec<Sample>> = (0..8)
            .map(|i| {
                received(
                    &on_air(&x),
                    &hs[i],
                    0.0,
                    psi[groups[i]],
                    delay,
                    sym,
                    &mut rng,
                )
            })
            .collect();
        let plain: Vec<Vec<Sample>> = (0..8)
            .map(|i| received(&on_air(&x), &hs[i], 0.0, 0.0, delay, sym, &mut rng))
            .collect();
        let tr: Vec<&[Sample]> = turned.iter().map(|w| w.as_slice()).collect();
        let pr: Vec<&[Sample]> = plain.iter().map(|w| w.as_slice()).collect();
        let (r, r_phases) =
            equalise_transceivers(&pr, &hs, &groups, sym, Modulation::Qpsk, &cfg, &mut t_ref)
                .unwrap();
        let (e, phases) =
            equalise_transceivers(&tr, &hs, &groups, sym, Modulation::Qpsk, &cfg, &mut t).unwrap();
        // The tracker removes only the predicted drift, so even without ψ the points are not
        // exactly x while it learns (and each φ_t, weighted by its own chains, sees a little of
        // the slope left): the reference is the same receiver on the same signal without ψ.
        for (p, q) in e.points.iter().zip(&r.points) {
            assert!(
                (p.0 - q.0).abs() < 1e-6 && (p.1 - q.1).abs() < 1e-6,
                "symbol {sym}: {p:?} vs {q:?}"
            );
        }
        if sym == 0 {
            for (p, xv) in e.points.iter().zip(&x) {
                assert!((p.0 - xv.0).abs() < 1e-6 && (p.1 - xv.1).abs() < 1e-6);
            }
        }
        for (tx, ((ph, ps), rp)) in phases.iter().zip(&psi).zip(&r_phases).enumerate() {
            let mut d = ph - ps - rp;
            d -= 2.0 * PI * (d / (2.0 * PI)).round();
            assert!(
                d.abs() < 1e-6,
                "symbol {sym}, transceiver {tx}: {ph} vs {ps}"
            );
        }
        assert!(
            (t.rate - t_ref.rate).abs() < 1e-9
                && (t.slope - t_ref.slope).abs() < 1e-9
                && t.shift == t_ref.shift,
            "symbol {sym}: tracker {t:?} vs {t_ref:?}"
        );
    }
}

/// Error variance of the equalised points over `symbols` symbols, 4 Rayleigh chains on two
/// transceivers whose phases wander independently (`wander` rad a symbol, 0: one phase).
fn error_variance(per_transceiver: bool, wander: f64, seed: u64) -> f64 {
    let cfg = RxOfdmConfig {
        timing_tracking: false,
        ..RxOfdmConfig::default()
    };
    let groups = [0usize, 0, 1, 1];
    let mut rng = Rng::new(seed);
    let (mut e2, mut k) = (0.0, 0usize);
    let mut psi = [0.0f64; 2];
    for sym in 0..4000 {
        for p in psi.iter_mut() {
            *p += wander * rng.gaussian();
        }
        let x = qpsk(&mut rng);
        let hs: Vec<ChannelEstimate> = (0..4).map(|_| rayleigh(&mut rng)).collect();
        let ws: Vec<Vec<Sample>> = (0..4)
            .map(|i| received(&on_air(&x), &hs[i], 0.1, psi[groups[i]], 0.0, sym, &mut rng))
            .collect();
        let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
        let mut t = Tracking::from_clock_offset(0.0);
        let e = if per_transceiver {
            equalise_transceivers(&wr, &hs, &groups, sym, Modulation::Qpsk, &cfg, &mut t)
                .unwrap()
                .0
        } else {
            equalise_chains(&wr, &hs, sym, Modulation::Qpsk, &cfg, &mut t).unwrap()
        };
        // Weighted by the combined gain: the MRC point's noise goes as 1/g.
        for ((p, w), xv) in e.points.iter().zip(&e.weights).zip(&x) {
            e2 += w * ((p.0 - xv.0).powi(2) + (p.1 - xv.1).powi(2));
            k += 1;
        }
    }
    e2 / k as f64
}

#[test]
fn per_transceiver_phase_keeps_the_combining_gain() {
    // Reference: one oscillator (no wander), one phase: MRC of 4 chains. With wandering
    // phases (0.5 rad a symbol), the per-transceiver phase stays within 0.5 dB of it (the cost
    // of two phase estimates from 2 chains' pilots each), one common phase loses several dB.
    let reference = error_variance(false, 0.0, 0x17_7000);
    let per = error_variance(true, 0.5, 0x17_7000);
    let common = error_variance(false, 0.5, 0x17_7000);
    let db = |v: f64| 10.0 * (v / reference).log10();
    println!(
        "weighted error variance: one oscillator {reference:.5}; wandering: per transceiver {per:.5} (+{:.2} dB), one phase {common:.5} (+{:.2} dB)",
        db(per),
        db(common)
    );
    assert!(db(per) < 0.5, "per transceiver +{} dB", db(per));
    assert!(db(common) > 3.0, "one phase only +{} dB", db(common));
}

#[test]
fn bad_groupings_are_refused() {
    let cfg = RxOfdmConfig::default();
    let w = vec![(0.1, 0.0); 64];
    let h = [(1.0, 0.0); 64];
    let mut t = Tracking::from_clock_offset(0.0);
    let q = Modulation::Qpsk;
    assert!(equalise_transceivers(&[&w, &w], &[h, h], &[0], 0, q, &cfg, &mut t).is_none());
    assert!(
        equalise_transceivers(&[&w, &w], &[h, h], &[0, 2], 0, q, &cfg, &mut t).is_none(),
        "a transceiver with no chain"
    );
    assert!(equalise_transceivers(&[], &[], &[], 0, q, &cfg, &mut t).is_none());
}

/// Variance of the tracker's raw timing measurement (`Tracking::measured`) over `trials`
/// symbols, `n_tx` transceivers of one chain each, unit-modulus channels, independent ψ_t.
fn timing_variance(n_tx: usize, seed: u64) -> f64 {
    let cfg = RxOfdmConfig::default();
    let groups: Vec<usize> = (0..n_tx).collect();
    let mut rng = Rng::new(seed);
    let trials = 4000u32;
    let mut e2 = 0.0;
    for i in 0..trials {
        let hs: Vec<ChannelEstimate> = (0..n_tx)
            .map(|_| {
                let mut h = [(0.0, 0.0); 64];
                for c in -26i8..=26 {
                    if c != 0 {
                        let a = 2.0 * PI * rng.uniform();
                        h[fft_bin(c)] = (a.cos(), a.sin());
                    }
                }
                h
            })
            .collect();
        let x = qpsk(&mut rng);
        let sym = (i % 127) as usize;
        let ws: Vec<Vec<Sample>> = (0..n_tx)
            .map(|t| {
                let psi = 2.0 * PI * rng.uniform();
                received(&on_air(&x), &hs[t], 0.05, psi, 0.0, sym, &mut rng)
            })
            .collect();
        let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
        // A fresh tracker each symbol: `measured` is this symbol's measurement alone.
        let mut t = Tracking::from_clock_offset(0.0);
        equalise_transceivers(&wr, &hs, &groups, sym, Modulation::Qpsk, &cfg, &mut t).unwrap();
        e2 += t.measured * t.measured;
    }
    e2 / f64::from(trials)
}

#[test]
fn the_timing_uses_every_transceiver() {
    // At high SNR a pair's phase noise falls as 1/T with T transceivers' products summed:
    // four transceivers measure the slope with a quarter of one's variance.
    let one = timing_variance(1, 0x17_8000);
    let four = timing_variance(4, 0x17_8001);
    let ratio = one / four;
    println!(
        "timing measurement variance: T = 1 {one:.3e}, T = 4 {four:.3e}, ratio {ratio:.2} (4)"
    );
    assert!((ratio - 4.0).abs() < 0.6, "ratio {ratio}");
}

/// The receiver's own model of the timing measurement's inverse variance (up to the noise's
/// scale): 42²·w_outer + 14²·w_inner with its pair weights.
fn model_inverse_variance(gains: &[[f64; 4]]) -> f64 {
    let (wo, wi) = timing_weights(gains);
    42.0 * 42.0 * wo + 14.0 * 14.0 * wi
}

/// mean(measured² · 1/variance) over Rayleigh chains grouped as `groups`, a fresh tracker
/// each symbol: the measurement's true variance in the model's units — the same for every
/// grouping if the model is calibrated.
fn calibration(groups: &[usize], seed: u64) -> f64 {
    let cfg = RxOfdmConfig::default();
    let n_tx = groups.iter().max().unwrap() + 1;
    let mut rng = Rng::new(seed);
    let trials = 20000u32;
    let mut acc = 0.0;
    for i in 0..trials {
        let hs: Vec<ChannelEstimate> = groups.iter().map(|_| rayleigh(&mut rng)).collect();
        let x = qpsk(&mut rng);
        let sym = (i % 127) as usize;
        let psi: Vec<f64> = (0..n_tx).map(|_| 2.0 * PI * rng.uniform()).collect();
        let ws: Vec<Vec<Sample>> = groups
            .iter()
            .zip(&hs)
            .map(|(&t, h)| received(&on_air(&x), h, 0.01, psi[t], 0.0, sym, &mut rng))
            .collect();
        let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
        let mut t = Tracking::from_clock_offset(0.0);
        equalise_transceivers(&wr, &hs, groups, sym, Modulation::Qpsk, &cfg, &mut t).unwrap();
        let gains: Vec<[f64; 4]> = (0..n_tx)
            .map(|tx| {
                std::array::from_fn(|k| {
                    groups
                        .iter()
                        .zip(&hs)
                        .filter(|(&g, _)| g == tx)
                        .map(|(_, h)| {
                            let v = h[fft_bin(PILOT_SUBCARRIERS[k])];
                            v.0 * v.0 + v.1 * v.1
                        })
                        .sum()
                })
            })
            .collect();
        acc += t.measured * t.measured * model_inverse_variance(&gains);
    }
    acc / f64::from(trials)
}

#[test]
fn the_timing_variance_model_holds_for_every_grouping() {
    // Rayleigh chains grouped as one transceiver (the single-chain model's weights, gated
    // since R0-09) or split: the true variance of the measurement in the receiver's own units
    // (`timing_weights`) must not change with the grouping. Weights from the totals over all
    // chains (h(ΣG_a, ΣG_b)) understate it ×1.2–1.7 (pre-PR review, 2026-12-14).
    let one = calibration(&[0, 0, 0, 0], 0x17_9000);
    for (groups, seed) in [
        (&[0usize, 0, 1, 1][..], 0x17_9001),
        (&[0, 1, 2, 3][..], 0x17_9002),
    ] {
        let c = calibration(groups, seed);
        println!(
            "timing calibration: one transceiver {one:.4}, {groups:?} {c:.4}, ratio {:.3}",
            c / one
        );
        assert!((c / one - 1.0).abs() < 0.1, "{groups:?}: {}", c / one);
    }
    let pairs = calibration(&[0, 1], 0x17_9003);
    let one2 = calibration(&[0, 0], 0x17_9004);
    println!(
        "timing calibration: 2 chains, one transceiver {one2:.4}, two {pairs:.4}, ratio {:.3}",
        pairs / one2
    );
    assert!(
        (pairs / one2 - 1.0).abs() < 0.1,
        "two chains: {}",
        pairs / one2
    );
}

#[test]
fn crossed_fades_give_no_timing_measurement() {
    // Transceiver 0 hears the pilots at +7, +21 and not those at −7, −21; transceiver 1 the
    // reverse: no transceiver has both ends of a pair, so the symbol says nothing about the
    // slope and the tracker must not take it (its covariance unchanged). The same chains on
    // one transceiver have every pair.
    let cfg = RxOfdmConfig::default();
    let mut rng = Rng::new(0x17_a000);
    let mk = |pos: f64, neg: f64| {
        let mut h = [(0.0, 0.0); 64];
        for c in -26i8..=26 {
            if c != 0 {
                h[fft_bin(c)] = (if c > 0 { pos } else { neg }, 0.0);
            }
        }
        h
    };
    let hs = [mk(1.0, 1e-3), mk(1e-3, 1.0)];
    let x = qpsk(&mut rng);
    let ws: Vec<Vec<Sample>> = hs
        .iter()
        .map(|h| received(&on_air(&x), h, 0.01, 0.0, 0.0, 3, &mut rng))
        .collect();
    let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
    let start = Tracking::from_clock_offset(0.0);
    let mut split = start;
    equalise_transceivers(&wr, &hs, &[0, 1], 3, Modulation::Qpsk, &cfg, &mut split).unwrap();
    assert_eq!(
        split.covariance, start.covariance,
        "crossed fades updated the tracker"
    );
    let mut joint = start;
    equalise_transceivers(&wr, &hs, &[0, 0], 3, Modulation::Qpsk, &cfg, &mut joint).unwrap();
    assert_ne!(
        joint.covariance, start.covariance,
        "one transceiver must measure"
    );
}
