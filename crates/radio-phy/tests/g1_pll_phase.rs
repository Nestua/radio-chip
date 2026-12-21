//! G1 for the PLL-shaped phase noise (R0-07f, Q31: the founder, 2026-12-21).
//!
//! The AD9361 manual gives no RF PLL loop bandwidth, so the bandwidth is a parameter. The
//! level is set so that the phase integrated over 100 Hz–100 MHz equals the datasheet's
//! integrated LO phase noise. That datasheet figure is the reference we did not write. Each
//! closed form is checked against an independent computation:
//! - the band integral against quadrature of the spectrum;
//! - the spectrum against a Welch estimate of generated paths;
//! - the signal's error against the Gaussian characteristic function.

use radio_phy::channel::{pll_phase_noise, PllPhaseNoise, Rng, AD9361_LO_RMS_DEG};
use std::f64::consts::PI;

const BAND: (f64, f64) = (100.0, 100e6);
const LOOPS: [f64; 5] = [50e3, 100e3, 200e3, 500e3, 1e6];

/// 2∫ S(f) df over [f1, f2] by Simpson's rule on a logarithmic grid (f = e^u, df = f du).
fn quadrature(pn: &PllPhaseNoise, f1: f64, f2: f64) -> f64 {
    let n = 20_000; // even
    let (u1, u2) = (f1.ln(), f2.ln());
    let h = (u2 - u1) / n as f64;
    let g = |u: f64| {
        let f = u.exp();
        pn.psd(f) * f
    };
    let mut s = g(u1) + g(u2);
    for i in 1..n {
        s += if i % 2 == 1 { 4.0 } else { 2.0 } * g(u1 + h * i as f64);
    }
    2.0 * s * h / 3.0
}

#[test]
fn the_datasheet_figures_integrate_back_at_every_loop_bandwidth() {
    // AD9361 datasheet Rev. G, LO synthesizer: integrated phase noise, 100 Hz to 100 MHz.
    assert_eq!(
        AD9361_LO_RMS_DEG,
        [(800e6, 0.13), (2.4e9, 0.37), (5.5e9, 0.59)]
    );
    for &(_, deg) in &AD9361_LO_RMS_DEG {
        for &fc in &LOOPS {
            let pn = PllPhaseNoise::from_integrated(fc, deg, BAND.0, BAND.1);
            let closed = pn.band_variance(BAND.0, BAND.1).sqrt().to_degrees();
            let quad = quadrature(&pn, BAND.0, BAND.1).sqrt().to_degrees();
            assert!(
                (closed - deg).abs() < 1e-12_f64,
                "{deg}° at {fc} Hz: closed {closed}"
            );
            assert!(
                (quad - deg).abs() < 1e-6 * deg,
                "{deg}° at {fc} Hz: quadrature {quad}"
            );
            // The whole line holds slightly more than the band: what lies below 100 Hz and
            // above 100 MHz.
            assert!(pn.variance() > pn.band_variance(BAND.0, BAND.1));
            assert!(
                pn.variance() < 1.01 * pn.band_variance(BAND.0, BAND.1),
                "{fc}"
            );
        }
    }
}

#[test]
fn the_spectrum_is_flat_to_the_loop_bandwidth_then_falls_20_db_a_decade() {
    let pn = PllPhaseNoise::from_integrated(200e3, 0.59, BAND.0, BAND.1);
    let db = |f: f64| 10.0 * pn.psd(f).log10();
    assert!((db(1e3) - db(10.0)).abs() < 1e-3);
    assert!((db(10.0) - db(200e3) - 10.0 * 2f64.log10()).abs() < 1e-6); // −3 dB at f_c
    assert!((db(2e6) - db(20e6) - 20.0).abs() < 0.05);
}

#[test]
fn generated_paths_have_the_spectrum_and_the_variance() {
    let fs = 20e6;
    let pn = PllPhaseNoise::from_integrated(200e3, 0.59, BAND.0, BAND.1);
    let (seg, segs) = (4096usize, 400);
    let w: Vec<f64> = (0..seg)
        .map(|t| 0.5 - 0.5 * (2.0 * PI * t as f64 / seg as f64).cos())
        .collect();
    let u = w.iter().map(|v| v * v).sum::<f64>();
    // ≈ 49, 98, 195, 391, 781 kHz: below, at and above f_c, f ≤ fs/25 (aliasing < 2 %).
    let bins = [10usize, 20, 40, 80, 160];
    let mut acc = vec![0.0; bins.len()];
    let (mut sum2, mut count) = (0.0, 0usize);
    let mut rng = Rng::new(0x07f1);
    for _ in 0..segs {
        let phi = pn.path(seg, fs, &mut rng);
        sum2 += phi.iter().map(|p| p * p).sum::<f64>();
        count += seg;
        for (a, &k) in acc.iter_mut().zip(&bins) {
            for kk in [k - 1, k, k + 1] {
                let (mut re, mut im) = (0.0, 0.0);
                for (t, (p, wt)) in phi.iter().zip(&w).enumerate() {
                    let ang = -2.0 * PI * ((kk * t) % seg) as f64 / seg as f64;
                    re += p * wt * ang.cos();
                    im += p * wt * ang.sin();
                }
                *a += (re * re + im * im) / (u * fs) / 3.0;
            }
        }
    }
    for (a, &k) in acc.iter().zip(&bins) {
        let f = k as f64 * fs / seg as f64;
        let got = a / segs as f64;
        let ratio = got / pn.psd(f);
        println!("{:.0} kHz: measured/model {ratio:.3}", f / 1e3);
        assert!((ratio - 1.0).abs() < 0.1, "{f} Hz: {ratio}");
    }
    // Stationary from the first sample: no ramp in from zero.
    let var = sum2 / count as f64;
    assert!(
        (var / pn.variance() - 1.0).abs() < 0.05,
        "{var} vs {}",
        pn.variance()
    );
}

#[test]
fn the_signal_error_is_the_gaussian_characteristic_function() {
    // E|e^{jφ} − 1|² = 2(1 − e^{−σ²/2}) for φ ~ N(0, σ²), at each sample.
    let fs = 20e6;
    let mut rng = Rng::new(0x07f2);
    for &(_, deg) in &AD9361_LO_RMS_DEG {
        let pn = PllPhaseNoise::from_integrated(1e6, deg, BAND.0, BAND.1);
        let ones = vec![(1.0, 0.0); 2000];
        let (mut e, mut n) = (0.0, 0usize);
        for _ in 0..200 {
            let y = pll_phase_noise(&ones, &pn, fs, &mut rng);
            e += y
                .iter()
                .map(|s| (s.0 - 1.0).powi(2) + s.1 * s.1)
                .sum::<f64>();
            n += y.len();
        }
        let want = 2.0 * (1.0 - (-pn.variance() / 2.0).exp());
        let got = e / n as f64;
        assert!(
            (got / want - 1.0).abs() < 0.05,
            "{deg}°: {got:e} vs {want:e}"
        );
    }
}

#[test]
fn a_path_is_stationary_from_its_first_sample() {
    // A frame starts at any moment of the oscillator's life: the first samples of a path have
    // the whole variance, not a ramp in from zero.
    let pn = PllPhaseNoise::from_integrated(50e3, 0.37, BAND.0, BAND.1);
    let mut rng = Rng::new(0x07f3);
    let (mut s0, mut s9) = (0.0, 0.0);
    let n = 20_000;
    for _ in 0..n {
        let p = pn.path(10, 20e6, &mut rng);
        s0 += p[0] * p[0];
        s9 += p[9] * p[9];
    }
    for (k, s) in [(0, s0), (9, s9)] {
        let r = s / n as f64 / pn.variance();
        assert!((r - 1.0).abs() < 0.05, "sample {k}: {r}");
    }
}
