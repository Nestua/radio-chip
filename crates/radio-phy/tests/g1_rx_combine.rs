//! G1 gate for R0-17: combining over one to eight receive chains in the float receiver
//! (`docs/gates/rx_ofdm.md`, G0 of 2026-12-14).
//!
//! References we did not write: maximal-ratio combining's SNR gain on independent noise,
//! γ_Σ = Σᵢ γᵢ (Goldsmith, Wireless Communications, §7.2.4), and the closed-form bit error
//! rate of BPSK with L-fold maximal-ratio combining in Rayleigh fading (Proakis, Digital
//! Communications, 4th ed., eq. 14.4-15). And the single-chain receiver as the case N = 1.

// The helpers outside #[test] functions unwrap too (an inverse FFT of 64 points).
#![allow(clippy::unwrap_used)]

use radio_phy::channel::{ifft, Rng, Sample};
use radio_phy::modulation::Modulation;
use radio_phy::ofdm::{data_subcarriers, fft_bin, PILOT_SUBCARRIERS};
use radio_phy::rx_ofdm::{
    equalise, equalise_chains, equalise_weighted, estimate_channel, link_weights, noise_variance,
    signal_share, ChannelEstimate, RxOfdmConfig, Tracking,
};

/// A complex Gaussian sample of variance `var` (var/2 per axis).
fn cn(rng: &mut Rng, var: f64) -> Sample {
    let s = (var / 2.0).sqrt();
    (rng.gaussian() * s, rng.gaussian() * s)
}

fn cmul(a: Sample, b: Sample) -> Sample {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// The time-domain window whose 64-point FFT is `bins` (the receiver takes the FFT).
fn window_of(bins: &[Sample; 64]) -> Vec<Sample> {
    ifft(bins).unwrap()
}

/// One symbol on all used subcarriers: `x` on the data subcarriers (grid units), +1 on the
/// pilots, through channel `h` with noise of variance `n0` per bin.
fn received(x: &[Sample; 48], h: &ChannelEstimate, n0: f64, rng: &mut Rng) -> Vec<Sample> {
    let mut z = [(0.0, 0.0); 64];
    for (c, xv) in data_subcarriers().iter().zip(x) {
        let b = fft_bin(*c);
        let n = cn(rng, n0);
        let y = cmul(h[b], *xv);
        z[b] = (y.0 + n.0, y.1 + n.1);
    }
    for c in PILOT_SUBCARRIERS {
        let b = fft_bin(c);
        let n = cn(rng, n0);
        z[b] = (h[b].0 + n.0, h[b].1 + n.1);
    }
    window_of(&z)
}

fn no_tracking() -> RxOfdmConfig {
    RxOfdmConfig {
        pilot_tracking: false,
        timing_tracking: false,
        ..RxOfdmConfig::default()
    }
}

#[test]
fn one_chain_is_the_single_chain_receiver() {
    // `equalise` is now the case N = 1 of `equalise_chains`, so this only checks the wrapper;
    // that N = 1 is the receiver as it was is shown by the single-chain gates (`g1_rx_ofdm`
    // and the rest), unchanged and passing on the same code.
    let mut rng = Rng::new(17);
    for (i, cfg) in [RxOfdmConfig::default(), no_tracking()]
        .into_iter()
        .enumerate()
    {
        for sym in 0..20 {
            let mut h = [(0.0, 0.0); 64];
            for c in -26i8..=26 {
                if c != 0 {
                    h[fft_bin(c)] = cn(&mut rng, 1.0);
                }
            }
            let window: Vec<Sample> = (0..64).map(|_| cn(&mut rng, 1.0)).collect();
            let mut t1 = Tracking::from_clock_offset(3.0);
            let mut t2 = t1;
            let a = equalise(&window, &h, sym, Modulation::Qam16, &cfg, &mut t1);
            let b = equalise_chains(&[&window], &[h], sym, Modulation::Qam16, &cfg, &mut t2);
            assert_eq!(a, b, "config {i}, symbol {sym}");
            assert_eq!(t1, t2, "config {i}, symbol {sym}: tracker");
        }
    }
}

#[test]
fn equal_chains_give_n_times_the_snr() {
    // Unit-modulus channels of random phase, equal noise: the error variance of the equalised
    // points falls by N (γ_Σ = Σ γᵢ). 3000 symbols × 48 points per N.
    let cfg = no_tracking();
    let n0 = 0.1;
    let mut var = Vec::new();
    for n in [1usize, 2, 4, 8] {
        let mut rng = Rng::new(0x17_0000 + n as u64);
        let (mut e2, mut k) = (0.0, 0usize);
        for sym in 0..3000 {
            let x: [Sample; 48] = std::array::from_fn(|_| {
                let s = |r: &mut Rng| if r.uniform() < 0.5 { -1.0 } else { 1.0 };
                (s(&mut rng), s(&mut rng))
            });
            let hs: Vec<ChannelEstimate> = (0..n)
                .map(|_| {
                    let mut h = [(0.0, 0.0); 64];
                    for c in -26i8..=26 {
                        if c != 0 {
                            let a = 2.0 * std::f64::consts::PI * rng.uniform();
                            h[fft_bin(c)] = (a.cos(), a.sin());
                        }
                    }
                    h
                })
                .collect();
            // On air the QPSK point is x·K_MOD (1/√2, IEEE 802.11-2020 Table 17-11); the
            // receiver returns it to the grid.
            let k_mod = std::f64::consts::FRAC_1_SQRT_2;
            let air: [Sample; 48] = std::array::from_fn(|i| (x[i].0 * k_mod, x[i].1 * k_mod));
            let ws: Vec<Vec<Sample>> = hs.iter().map(|h| received(&air, h, n0, &mut rng)).collect();
            let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
            let mut t = Tracking::from_clock_offset(0.0);
            let eq = equalise_chains(&wr, &hs, sym, Modulation::Qpsk, &cfg, &mut t).unwrap();
            for (p, xv) in eq.points.iter().zip(&x) {
                e2 += (p.0 - xv.0).powi(2) + (p.1 - xv.1).powi(2);
                k += 1;
            }
        }
        var.push(e2 / k as f64);
    }
    for (i, n) in [1.0f64, 2.0, 4.0, 8.0].into_iter().enumerate() {
        let gain_db = 10.0 * (var[0] / var[i]).log10();
        let want = 10.0 * n.log10();
        println!(
            "N = {n}: error variance {:.5}, gain {gain_db:.3} dB (textbook {want:.3})",
            var[i]
        );
        assert!(
            (gain_db - want).abs() < 0.1,
            "N = {n}: {gain_db} dB vs {want}"
        );
    }
}

/// Proakis eq. 14.4-15: BPSK, L-fold MRC, Rayleigh, γ̄ per chain.
fn proakis(l: u32, gamma: f64) -> f64 {
    let mu = (gamma / (1.0 + gamma)).sqrt();
    let binom = |n: u32, k: u32| (1..=k).fold(1.0, |a, i| a * f64::from(n - k + i) / f64::from(i));
    let s: f64 = (0..l)
        .map(|k| binom(l - 1 + k, k) * ((1.0 + mu) / 2.0).powi(k as i32))
        .sum();
    ((1.0 - mu) / 2.0).powi(l as i32) * s
}

#[test]
fn rayleigh_diversity_is_the_closed_form() {
    let cfg = no_tracking();
    for l in [1usize, 2, 4] {
        for gamma_db in [0.0, 5.0, 10.0] {
            let gamma = 10f64.powf(gamma_db / 10.0);
            let n0 = 1.0 / gamma; // BPSK grid ±1: Es = 1, E|h|² = 1
            let mut rng = Rng::new(0x17_1000 + (l as u64) * 100 + gamma_db as u64);
            let (mut err, mut bits) = (0usize, 0usize);
            let want = proakis(l as u32, gamma);
            // Enough bits for about 2000 errors, at least 96 000.
            let symbols = ((2000.0 / want / 48.0).ceil() as usize).max(2000);
            for sym in 0..symbols {
                let x: [Sample; 48] =
                    std::array::from_fn(|_| (if rng.uniform() < 0.5 { -1.0 } else { 1.0 }, 0.0));
                let hs: Vec<ChannelEstimate> = (0..l)
                    .map(|_| {
                        let mut h = [(0.0, 0.0); 64];
                        for c in -26i8..=26 {
                            if c != 0 {
                                h[fft_bin(c)] = cn(&mut rng, 1.0);
                            }
                        }
                        h
                    })
                    .collect();
                let ws: Vec<Vec<Sample>> =
                    hs.iter().map(|h| received(&x, h, n0, &mut rng)).collect();
                let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
                let mut t = Tracking::from_clock_offset(0.0);
                let eq = equalise_chains(&wr, &hs, sym, Modulation::Bpsk, &cfg, &mut t).unwrap();
                for (p, xv) in eq.points.iter().zip(&x) {
                    err += usize::from((p.0 < 0.0) != (xv.0 < 0.0));
                    bits += 1;
                }
            }
            let ber = err as f64 / bits as f64;
            // Binomial: 4 standard deviations of the count.
            let tol = 4.0 * (want * (1.0 - want) / bits as f64).sqrt();
            println!(
                "L = {l}, γ̄ = {gamma_db} dB: BER {ber:.3e} vs {want:.3e} ({err} errors in {bits})"
            );
            assert!(
                (ber - want).abs() < tol,
                "L = {l}, {gamma_db} dB: {ber} vs {want} ± {tol}"
            );
        }
    }
}

#[test]
fn without_noise_the_points_are_the_symbols_and_the_weights_the_gain_shares() {
    // Any channels, no noise: Σ Zᵢ·Hᵢ* = x·K_MOD·Σ|Hᵢ|², so every point is x on the grid; the
    // weight of subcarrier k is Σᵢ|Hᵢ(k)|² over its mean over the 52 used subcarriers.
    let cfg = no_tracking();
    let k_mod = 1.0 / 10f64.sqrt(); // 16-QAM, Table 17-11
    let mut rng = Rng::new(0x17_2000);
    for n in 1..=8usize {
        for sym in 0..10 {
            let levels = [-3.0, -1.0, 1.0, 3.0];
            let pick = |r: &mut Rng| levels[(r.uniform() * 4.0) as usize % 4];
            let x: [Sample; 48] = std::array::from_fn(|_| (pick(&mut rng), pick(&mut rng)));
            let air: [Sample; 48] = std::array::from_fn(|i| (x[i].0 * k_mod, x[i].1 * k_mod));
            let hs: Vec<ChannelEstimate> = (0..n)
                .map(|_| {
                    let mut h = [(0.0, 0.0); 64];
                    for c in -26i8..=26 {
                        if c != 0 {
                            h[fft_bin(c)] = cn(&mut rng, 1.0);
                        }
                    }
                    h
                })
                .collect();
            let ws: Vec<Vec<Sample>> = hs
                .iter()
                .map(|h| received(&air, h, 0.0, &mut rng))
                .collect();
            let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
            let mut t = Tracking::from_clock_offset(0.0);
            let eq = equalise_chains(&wr, &hs, sym, Modulation::Qam16, &cfg, &mut t).unwrap();
            let g = |c: i8| -> f64 {
                hs.iter()
                    .map(|h| h[fft_bin(c)].0.powi(2) + h[fft_bin(c)].1.powi(2))
                    .sum()
            };
            let mean: f64 = (-26i8..=26).filter(|&c| c != 0).map(g).sum::<f64>() / 52.0;
            for ((p, w), (xv, c)) in eq
                .points
                .iter()
                .zip(&eq.weights)
                .zip(x.iter().zip(data_subcarriers()))
            {
                assert!(
                    (p.0 - xv.0).abs() < 1e-9 && (p.1 - xv.1).abs() < 1e-9,
                    "N {n}: {p:?} vs {xv:?}"
                );
                assert!(
                    (w - g(c) / mean).abs() < 1e-9,
                    "N {n}, subcarrier {c}: weight {w}"
                );
            }
        }
    }
}

/// One symbol through `h` with a common phase `phi` and a timing slope of `delay` samples
/// (subcarrier k turned by 2π·k·delay/64), pilots with their transmitted signs.
fn received_turned(
    x: &[Sample; 48],
    h: &ChannelEstimate,
    n0: f64,
    phi: f64,
    delay: f64,
    polarity_index: usize,
    rng: &mut Rng,
) -> Vec<Sample> {
    use radio_phy::ofdm::pilot_polarity;
    let turn = |v: Sample, c: i8| {
        let a = phi + 2.0 * std::f64::consts::PI * f64::from(c) * delay / 64.0;
        cmul(v, (a.cos(), a.sin()))
    };
    let mut z = [(0.0, 0.0); 64];
    for (c, xv) in data_subcarriers().iter().zip(x) {
        let b = fft_bin(*c);
        let n = cn(rng, n0);
        let y = turn(cmul(h[b], *xv), *c);
        z[b] = (y.0 + n.0, y.1 + n.1);
    }
    let base = [1.0, 1.0, 1.0, -1.0];
    let pol = f64::from(pilot_polarity(polarity_index));
    for (c, s) in PILOT_SUBCARRIERS.iter().zip(base) {
        let b = fft_bin(*c);
        let n = cn(rng, n0);
        let y = turn((h[b].0 * s * pol, h[b].1 * s * pol), *c);
        z[b] = (y.0 + n.0, y.1 + n.1);
    }
    window_of(&z)
}

#[test]
fn copies_of_one_chain_are_that_chain() {
    // N identical chains (same window, same estimate): u and g are N times one chain's, and
    // the receiver depends only on their ratios, so points, weights, phase and the tracker
    // are one chain's — with pilot and timing tracking on (the tracker starting at 40 ppm, the window drifting
    // 0.02 samples a symbol).
    let cfg = RxOfdmConfig::default();
    let mut rng = Rng::new(0x17_3000);
    let x: [Sample; 48] = std::array::from_fn(|_| (1.0 / 2f64.sqrt(), -1.0 / 2f64.sqrt()));
    let mut h = [(0.0, 0.0); 64];
    for c in -26i8..=26 {
        if c != 0 {
            h[fft_bin(c)] = cn(&mut rng, 1.0);
        }
    }
    for n in [2usize, 3, 8] {
        let mut t1 = Tracking::from_clock_offset(40.0);
        let mut tn = t1;
        for sym in 0..40 {
            let w = received_turned(&x, &h, 0.05, 0.3, 0.02 * sym as f64, sym, &mut rng);
            let a = equalise_chains(&[&w], &[h], sym, Modulation::Qpsk, &cfg, &mut t1).unwrap();
            let ws: Vec<&[Sample]> = (0..n).map(|_| w.as_slice()).collect();
            let hs = vec![h; n];
            let b = equalise_chains(&ws, &hs, sym, Modulation::Qpsk, &cfg, &mut tn).unwrap();
            assert!(
                (a.common_phase - b.common_phase).abs() < 1e-9,
                "N {n}, symbol {sym}"
            );
            for (p, q) in a.points.iter().zip(&b.points) {
                assert!(
                    (p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9,
                    "N {n}, symbol {sym}"
                );
            }
            for (p, q) in a.weights.iter().zip(&b.weights) {
                assert!((p - q).abs() < 1e-9, "N {n}, symbol {sym}: weights");
            }
            assert!(
                (t1.rate - tn.rate).abs() < 1e-12
                    && (t1.slope - tn.slope).abs() < 1e-12
                    && t1.shift == tn.shift,
                "N {n}, symbol {sym}: tracker {t1:?} vs {tn:?}"
            );
        }
    }
}

#[test]
fn the_pilots_combine_too() {
    // The common phase from the pilots of N independent chains: its error variance falls N
    // times (the pilots combine by maximal ratio like the data). Timing tracking off.
    let cfg = RxOfdmConfig {
        timing_tracking: false,
        ..RxOfdmConfig::default()
    };
    let x: [Sample; 48] = [(1.0 / 2f64.sqrt(), 1.0 / 2f64.sqrt()); 48];
    let mut var = Vec::new();
    for n in [1usize, 4] {
        let mut rng = Rng::new(0x17_4000 + n as u64);
        let (mut e2, trials) = (0.0, 20000);
        for i in 0..trials {
            let phi = 2.0 * std::f64::consts::PI * rng.uniform() - std::f64::consts::PI;
            let hs: Vec<ChannelEstimate> = (0..n)
                .map(|_| {
                    let mut h = [(0.0, 0.0); 64];
                    for c in -26i8..=26 {
                        if c != 0 {
                            let a = 2.0 * std::f64::consts::PI * rng.uniform();
                            h[fft_bin(c)] = (a.cos(), a.sin());
                        }
                    }
                    h
                })
                .collect();
            let sym = i % 127;
            let ws: Vec<Vec<Sample>> = hs
                .iter()
                .map(|h| received_turned(&x, h, 0.2, phi, 0.0, sym, &mut rng))
                .collect();
            let wr: Vec<&[Sample]> = ws.iter().map(|w| w.as_slice()).collect();
            let mut t = Tracking::from_clock_offset(0.0);
            let eq = equalise_chains(&wr, &hs, sym, Modulation::Qpsk, &cfg, &mut t).unwrap();
            let mut d = eq.common_phase - phi;
            d -= 2.0 * std::f64::consts::PI * (d / (2.0 * std::f64::consts::PI)).round();
            e2 += d * d;
        }
        var.push(e2 / trials as f64);
    }
    let ratio = var[0] / var[1];
    println!(
        "common phase error variance: N = 1 {:.3e}, N = 4 {:.3e}, ratio {ratio:.2} (4)",
        var[0], var[1]
    );
    assert!((ratio - 4.0).abs() < 0.4, "ratio {ratio}");
}

#[test]
fn mismatched_chains_are_refused() {
    let cfg = RxOfdmConfig::default();
    let w = vec![(0.1, 0.0); 64];
    let h = [(1.0, 0.0); 64];
    let mut t = Tracking::from_clock_offset(0.0);
    let q = Modulation::Qpsk;
    assert!(
        equalise_chains(&[], &[], 0, q, &cfg, &mut t).is_none(),
        "no chain"
    );
    assert!(
        equalise_chains(&[&w, &w], &[h], 0, q, &cfg, &mut t).is_none(),
        "two windows, one estimate"
    );
    assert!(
        equalise_chains(&[&w], &[h, h], 0, q, &cfg, &mut t).is_none(),
        "one window, two estimates"
    );
    assert!(
        equalise_chains(&[&w[..63]], &[h], 0, q, &cfg, &mut t).is_none(),
        "short window"
    );
}

/// The error variance of 1500 equalised QPSK symbols over chains with a flat channel of
/// magnitude `gain[i]` and random phase, and noise `n0[i]` a bin, in units of the point's
/// energy: the inverse of the combined SNR. With `weighted`, each chain has the weight
/// `link_weights` gives it from two training symbols of its own.
fn combined_error(gain: &[f64], n0: &[f64], weighted: bool) -> f64 {
    let cfg = no_tracking();
    let mut rng = Rng::new(0x20_0000);
    let k_mod = std::f64::consts::FRAC_1_SQRT_2;
    let (mut e2, mut k) = (0.0, 0usize);
    for sym in 0..1500 {
        let x: [Sample; 48] = std::array::from_fn(|_| {
            let mut s = || if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
            (s(), s())
        });
        let air = x.map(|v| (v.0 * k_mod, v.1 * k_mod));
        let hs: Vec<ChannelEstimate> = gain
            .iter()
            .map(|g| {
                let mut h = [(0.0, 0.0); 64];
                for c in (-26i8..=26).filter(|&c| c != 0) {
                    let a = 2.0 * std::f64::consts::PI * rng.uniform();
                    h[fft_bin(c)] = (g * a.cos(), g * a.sin());
                }
                h
            })
            .collect();
        let ltfs: Vec<Vec<Sample>> = hs
            .iter()
            .zip(n0)
            .map(|(h, &n0)| training(h, n0, &mut rng))
            .collect();
        let weight = if weighted {
            link_weights(&ltfs.iter().map(Vec::as_slice).collect::<Vec<_>>()).unwrap()
        } else {
            vec![1.0; gain.len()]
        };
        let ws: Vec<Vec<Sample>> = hs
            .iter()
            .zip(n0)
            .map(|(h, &n0)| received(&air, h, n0, &mut rng))
            .collect();
        let wr: Vec<&[Sample]> = ws.iter().map(Vec::as_slice).collect();
        let mut t = Tracking::from_clock_offset(0.0);
        let one = vec![0; gain.len()];
        let (eq, _) =
            equalise_weighted(&wr, &hs, &weight, &one, sym, Modulation::Qpsk, &cfg, &mut t)
                .unwrap();
        for (p, xv) in eq.points.iter().zip(&x) {
            e2 += ((p.0 - xv.0).powi(2) + (p.1 - xv.1).powi(2)) / 2.0;
            k += 1;
        }
    }
    e2 / k as f64
}

/// Two long training symbols through `h`, noise `n0` a bin.
fn training(h: &ChannelEstimate, n0: f64, rng: &mut Rng) -> Vec<Sample> {
    let l = radio_phy::ppdu::long_training_sequence();
    let mut out = Vec::new();
    for _ in 0..2 {
        let mut z = [(0.0, 0.0); 64];
        for (c, &l) in (-26i8..=26).zip(l.iter()).filter(|(c, _)| *c != 0) {
            let b = fft_bin(c);
            let v = cmul(h[b], (f64::from(l), 0.0));
            let n = cn(rng, n0);
            z[b] = (v.0 + n.0, v.1 + n.1);
        }
        out.extend(window_of(&z));
    }
    out
}

/// Goldsmith §7.2.4: maximal-ratio combining's SNR is the sum of the chains' own, γᵢ = gᵢ²/n0ᵢ,
/// whatever the noises are; that takes each chain by its noise, not its channel alone.
#[test]
fn unequal_noise_gives_the_sum_of_the_snrs() {
    for (gain, n0) in [
        ([1.0, 1.0, 1.0, 1.0], [0.1, 0.1, 0.1, 0.1]),
        ([1.0, 1.0, 1.0, 1.0], [0.1, 0.4, 0.1, 0.1]),
        ([1.0, 1.0, 1.0, 1.0], [0.8, 0.1, 0.2, 0.1]),
        // A gain behind the noise: the chain is as good as the others.
        ([0.25, 1.0, 1.0, 1.0], [0.1 / 16.0, 0.1, 0.1, 0.1]),
    ] {
        let snr: f64 = gain.iter().zip(&n0).map(|(g, n)| g * g / n).sum();
        let loss = |weighted| 10.0 * (combined_error(&gain, &n0, weighted) * snr).log10();
        let (with, without) = (loss(true), loss(false));
        println!("gains {gain:?}, noise {n0:?}: {with:.3} dB off the sum, unweighted {without:.3}");
        // The weights are estimates of 52 values each: 14 % of spread, under 0.1 dB; and the
        // receiver here knows the channel, so the share ρ (0.71 at 1 dB) is a small mismatch.
        assert!((-0.05..0.15).contains(&with), "{gain:?} {n0:?}: {with} dB");
    }
}

/// E|T1 − T2|²/2 over the used subcarriers is the noise of one bin (two independent
/// observations of the same value), whatever the channel.
#[test]
fn the_training_symbols_give_the_noise() {
    let mut rng = Rng::new(0x20_1000);
    for n0 in [0.01, 0.3] {
        let mut sum = 0.0;
        for _ in 0..2000 {
            let mut h = [(0.0, 0.0); 64];
            for c in (-26i8..=26).filter(|&c| c != 0) {
                h[fft_bin(c)] = cn(&mut rng, 1.0);
            }
            sum += noise_variance(&training(&h, n0, &mut rng)).unwrap();
        }
        let got = sum / 2000.0 / n0;
        // 2000 × 52 exponential values: 0.31 % of standard deviation.
        assert!((got - 1.0).abs() < 0.013, "n0 {n0}: {got}");
    }
}

/// The Wiener factor: over channels of mean power P and training noise σ², ρ·Ĥ is off the
/// channel by P·e/(P + e) in the mean square, e = σ²/2 the estimate's own error, less than
/// the estimate's e and less than with any other factor (Kay, §12.5).
#[test]
fn the_signal_share_is_the_wiener_factor() {
    let mut rng = Rng::new(0x20_2000);
    for n0 in [0.1f64, 0.3, 1.0] {
        let e = n0 / 2.0;
        let mut err = [0.0f64; 4];
        for _ in 0..3000 {
            let mut h = [(0.0, 0.0); 64];
            for c in (-26i8..=26).filter(|&c| c != 0) {
                h[fft_bin(c)] = cn(&mut rng, 1.0);
            }
            let ltf = training(&h, n0, &mut rng);
            let est = estimate_channel(&ltf).unwrap();
            let rho = signal_share(&ltf).unwrap();
            for (err, a) in err
                .iter_mut()
                .zip([rho, 1.0, 0.7 * rho, (1.4 * rho).min(1.3)])
            {
                for c in (-26i8..=26).filter(|&c| c != 0) {
                    let (h, g) = (h[fft_bin(c)], est[fft_bin(c)]);
                    *err += (h.0 - a * g.0).powi(2) + (h.1 - a * g.1).powi(2);
                }
            }
        }
        let err = err.map(|v| v / 3000.0 / 52.0);
        let want = e / (1.0 + e);
        println!("n0 {n0}: {err:.4?}, Wiener {want:.4}");
        // The measured ρ spreads by some 14 % at 0 dB: a few per cent above the ideal.
        assert!((0.98..1.06).contains(&(err[0] / want)), "n0 {n0}: {err:?}");
        assert!(err[1..].iter().all(|&v| v > err[0]), "n0 {n0}: {err:?}");
    }
}

/// A chain that hears no signal, whatever its noise, costs the link next to nothing, with the
/// channels estimated: the error is that of the three others within 0.05 dB.
#[test]
fn a_chain_without_a_signal_is_kept_out() {
    let cfg = no_tracking();
    let error = |noise: Option<f64>| {
        let mut rng = Rng::new(0x20_3000);
        let mut quiet = Rng::new(0x20_3001);
        let x: [Sample; 48] = [(1.0, -1.0); 48];
        let air = x.map(|v| (v.0 * 0.5f64.sqrt(), v.1 * 0.5f64.sqrt()));
        let (mut num, mut den) = (0.0, 0.0);
        for sym in 0..1500 {
            let mut ltfs = Vec::new();
            let mut ws = Vec::new();
            for _ in 0..3 {
                let mut h = [(0.0, 0.0); 64];
                for c in (-26i8..=26).filter(|&c| c != 0) {
                    h[fft_bin(c)] = cn(&mut rng, 1.0);
                }
                ltfs.push(training(&h, 0.8, &mut rng));
                ws.push(received(&air, &h, 0.8, &mut rng));
            }
            if let Some(n0) = noise {
                let none = [(0.0, 0.0); 64];
                ltfs.push(training(&none, n0, &mut quiet));
                ws.push(received(&air, &none, n0, &mut quiet));
            }
            let lr: Vec<&[Sample]> = ltfs.iter().map(Vec::as_slice).collect();
            let wr: Vec<&[Sample]> = ws.iter().map(Vec::as_slice).collect();
            let hs: Vec<ChannelEstimate> =
                lr.iter().map(|l| estimate_channel(l).unwrap()).collect();
            let weight = link_weights(&lr).unwrap();
            let mut t = Tracking::from_clock_offset(0.0);
            let one = vec![0; ws.len()];
            let (eq, _) =
                equalise_weighted(&wr, &hs, &weight, &one, sym, Modulation::Qpsk, &cfg, &mut t)
                    .unwrap();
            // The error over the points, each by its weight: what the soft values carry.
            for ((p, xv), w) in eq.points.iter().zip(&x).zip(&eq.weights) {
                num += w * ((p.0 - xv.0).powi(2) + (p.1 - xv.1).powi(2));
                den += w;
            }
        }
        num / den
    };
    let three = error(None);
    for n0 in [1e-6, 0.8, 100.0] {
        let loss = 10.0 * (error(Some(n0)) / three).log10();
        println!("a fourth chain of noise {n0}: {loss:.3} dB");
        assert!(loss.abs() < 0.05, "noise {n0}: {loss} dB");
    }
}
