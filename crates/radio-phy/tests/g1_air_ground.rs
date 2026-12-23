//! G1 gate for the drone's air-to-ground channel (R0-07d; `docs/gates/channel.md`, G0 of
//! 2026-12-14).
//!
//! References we did not write:
//! 1. 3GPP TR 36.777 V15.0.0 (2017-12), Annex B: Tables B-1 (LOS probability), B-2 (path
//!    loss), B-3 (shadow fading), B.1.1-1 and B.1.1-2 (K-factor, delay spread). The formulas
//!    are transcribed here, in the test, from the document — not imported from the library.
//! 2. The flat-earth two-ray model's textbook limits (Goldsmith, Wireless Communications,
//!    §2.4): Γ → −1 at grazing incidence; beyond the crossover 4·h_G·h_D/λ the two rays
//!    together fall as 1/d⁴, |1 + ρ|² → (4π·h_G·h_D/(λ·d))²; and the excess path
//!    √(d² + (h_D + h_G)²) − √(d² + (h_D − h_G)²) ≈ 2·h_G·h_D/d.

use radio_phy::air_ground::{
    los_probability, path_loss_db, reflection_coefficient, shadow_sigma_db, taps, taps_with,
    two_ray, two_ray_gain_db, Ground, Polarisation, Scenario,
};
use radio_phy::channel::{Doppler, Multipath, Rng};
use std::f64::consts::PI;

const C: f64 = 3.0e8;
/// Base-station heights the LOS probability was derived for (Table B-1, Note 1).
const H_BS_RMA: f64 = 35.0;
const H_BS_UMA: f64 = 25.0;
const H_BS_UMI: f64 = 10.0;

fn lg(x: f64) -> f64 {
    x.log10()
}

fn d3(h_ut: f64, h_bs: f64, d2: f64) -> f64 {
    (d2 * d2 + (h_ut - h_bs) * (h_ut - h_bs)).sqrt()
}

// ---- Table B-1, transcribed ----
fn ref_plos(s: Scenario, h: f64, d2: f64) -> Option<f64> {
    let (p1, d1) = match s {
        Scenario::RmaAv if h > 10.0 && h <= 40.0 => (
            (15021.0 * lg(h) - 16053.0).max(1000.0),
            (1350.8 * lg(h) - 1602.0).max(18.0),
        ),
        Scenario::RmaAv if h > 40.0 && h <= 300.0 => return Some(1.0),
        Scenario::UmaAv if h > 22.5 && h <= 100.0 => {
            (4300.0 * lg(h) - 3800.0, (460.0 * lg(h) - 700.0).max(18.0))
        }
        Scenario::UmaAv if h > 100.0 && h <= 300.0 => return Some(1.0),
        Scenario::UmiAv if h > 22.5 && h <= 300.0 => {
            (233.98 * lg(h) - 0.95, (294.05 * lg(h) - 432.94).max(18.0))
        }
        _ => return None,
    };
    Some(if d2 <= d1 {
        1.0
    } else {
        d1 / d2 + (-d2 / p1).exp() * (1.0 - d1 / d2)
    })
}

// ---- Table B-2, transcribed (fc in GHz, metres) ----
fn ref_pl(s: Scenario, los: bool, h: f64, h_bs: f64, d2: f64, fc: f64) -> Option<f64> {
    let d = d3(h, h_bs, d2);
    let f40 = 20.0 * lg(40.0 * PI * fc / 3.0);
    let rma_los = (23.9 - 1.8 * lg(h)).max(20.0) * lg(d) + f40;
    let umi_los = {
        let fs = 20.0 * lg(4.0 * PI * d * fc * 1e9 / C);
        fs.max(30.9 + (22.25 - 0.5 * lg(h)) * lg(d) + 20.0 * lg(fc))
    };
    match (s, los) {
        (Scenario::RmaAv, _) if !(h > 10.0 && h <= 300.0 && d2 <= 10_000.0) => None,
        (Scenario::RmaAv, true) => Some(rma_los),
        (Scenario::RmaAv, false) => Some(rma_los.max(-12.0 + (35.0 - 5.3 * lg(h)) * lg(d) + f40)),
        (Scenario::UmaAv, true) if h > 22.5 && h <= 300.0 && d2 <= 4000.0 => {
            Some(28.0 + 22.0 * lg(d) + 20.0 * lg(fc))
        }
        // The table starts at 10 m; the model takes UMa-AV from 22.5 m (G0).
        (Scenario::UmaAv, false) if h > 22.5 && h <= 100.0 && d2 <= 4000.0 => {
            Some(-17.5 + (46.0 - 7.0 * lg(h)) * lg(d) + f40)
        }
        (Scenario::UmiAv, _) if !(h > 22.5 && h <= 300.0 && d2 <= 4000.0) => None,
        (Scenario::UmiAv, true) => Some(umi_los),
        (Scenario::UmiAv, false) => {
            Some(umi_los.max(32.4 + (43.2 - 7.6 * lg(h)) * lg(d) + 20.0 * lg(fc)))
        }
        _ => None,
    }
}

// ---- Table B-3, transcribed ----
fn ref_sigma(s: Scenario, los: bool, h: f64) -> Option<f64> {
    match (s, los) {
        (Scenario::RmaAv, true) if h > 10.0 && h <= 300.0 => Some(4.2 * (-0.0046 * h).exp()),
        (Scenario::RmaAv, false) if h > 10.0 && h <= 40.0 => Some(6.0),
        (Scenario::UmaAv, true) if h > 22.5 && h <= 300.0 => Some(4.64 * (-0.0066 * h).exp()),
        (Scenario::UmaAv, false) if h > 22.5 && h <= 100.0 => Some(6.0),
        (Scenario::UmiAv, true) if h > 22.5 && h <= 300.0 => {
            Some((5.0 * (-0.01 * h).exp()).max(2.0))
        }
        (Scenario::UmiAv, false) if h > 22.5 && h <= 300.0 => Some(8.0),
        _ => None,
    }
}

const SCENARIOS: [(Scenario, f64); 3] = [
    (Scenario::RmaAv, H_BS_RMA),
    (Scenario::UmaAv, H_BS_UMA),
    (Scenario::UmiAv, H_BS_UMI),
];
/// Heights across every row's edges (just inside and just outside each limit).
const HEIGHTS: [f64; 16] = [
    1.5, 9.99, 10.0, 10.01, 15.0, 22.5, 22.51, 30.0, 40.0, 40.01, 60.0, 100.0, 100.01, 200.0,
    300.0, 300.01,
];
const DISTANCES: [f64; 10] = [
    1.0, 17.0, 18.0, 50.0, 300.0, 1000.0, 3999.0, 4000.0, 4001.0, 10_001.0,
];
const FREQS_GHZ: [f64; 3] = [2.4, 5.2, 5.8];

#[test]
fn los_probability_is_table_b1() {
    let mut n = 0;
    for (s, _) in SCENARIOS {
        for h in HEIGHTS {
            for d in DISTANCES {
                let got = los_probability(s, h, d);
                match ref_plos(s, h, d) {
                    Some(want) => {
                        let got = got.unwrap_or_else(|e| panic!("{s:?} h {h} d {d}: {e:?}"));
                        assert!(
                            (got - want).abs() <= 1e-12,
                            "{s:?} h {h} d {d}: {got} vs {want}"
                        );
                        n += 1;
                    }
                    None => assert!(got.is_err(), "{s:?} h {h} d {d}: {got:?} outside Table B-1"),
                }
            }
        }
    }
    println!("Table B-1: {n} points inside the ranges, every other point refused");
    assert!(n > 200);
}

#[test]
fn path_loss_is_table_b2() {
    let (mut n, mut free_space) = (0, 0);
    // The table's mast, our dock's 3 m, and 20 m: a mast near the drone's height brings d_3D
    // under the ~10 m where UMi-AV's free-space term PL′ is the larger.
    for (s, h_table) in SCENARIOS {
        for h_bs in [h_table, 3.0, 20.0] {
            for los in [true, false] {
                for h in HEIGHTS {
                    for d in DISTANCES {
                        for fc in FREQS_GHZ {
                            let got = path_loss_db(s, los, h, h_bs, d, fc);
                            match ref_pl(s, los, h, h_bs, d, fc) {
                                Some(want) => {
                                    let got = got.unwrap_or_else(|e| {
                                        panic!("{s:?} los {los} h {h} d {d} fc {fc}: {e:?}")
                                    });
                                    assert!(
                                        (got - want).abs() <= 1e-9,
                                        "{s:?} los {los} h {h} d {d} fc {fc}: {got} vs {want}"
                                    );
                                    n += 1;
                                    if s == Scenario::UmiAv && los {
                                        let dd = d3(h, h_bs, d);
                                        let fs = 20.0 * lg(4.0 * PI * dd * fc * 1e9 / C);
                                        if (want - fs).abs() < 1e-12 {
                                            free_space += 1;
                                        }
                                    }
                                }
                                None => assert!(
                                got.is_err(),
                                "{s:?} los {los} h {h} d {d} fc {fc}: {got:?} outside Table B-2"
                            ),
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "Table B-2: {n} points inside the ranges ({free_space} on UMi-AV's free-space term), every other point refused"
    );
    assert!(n > 3000);
    assert!(free_space > 0, "no point reached PL′");
}

#[test]
fn shadowing_is_table_b3() {
    let mut n = 0;
    for (s, _) in SCENARIOS {
        for los in [true, false] {
            for h in HEIGHTS {
                let got = shadow_sigma_db(s, los, h);
                match ref_sigma(s, los, h) {
                    Some(want) => {
                        let got = got.unwrap_or_else(|e| panic!("{s:?} los {los} h {h}: {e:?}"));
                        assert!(
                            (got - want).abs() <= 1e-12,
                            "{s:?} los {los} h {h}: {got} vs {want}"
                        );
                        n += 1;
                    }
                    None => assert!(
                        got.is_err(),
                        "{s:?} los {los} h {h}: {got:?} outside Table B-3"
                    ),
                }
            }
        }
    }
    println!("Table B-3: {n} points inside the ranges, every other point refused");
    assert!(n > 40);
}

#[test]
fn taps_carry_table_b11_k_and_delay_spread() {
    for s in [Scenario::RmaAv, Scenario::UmaAv] {
        for (los, k_db, ds) in [(true, 20.0, 10e-9), (false, 10.0, 30e-9)] {
            let t = taps(s, los, 123.0).unwrap_or_else(|e| panic!("{s:?} {los}: {e:?}"));
            assert_eq!(t[0].delay_s, 0.0, "the line of sight leads");
            assert!(t[0].k_factor.is_infinite());
            let p: f64 = t.iter().map(|x| x.power).sum();
            assert!((p - 1.0).abs() < 1e-12, "{s:?} los {los}: total power {p}");
            // K of the whole channel: line-of-sight power over all scattered power.
            let los_p: f64 = t
                .iter()
                .map(|x| {
                    if x.k_factor.is_infinite() {
                        x.power
                    } else {
                        x.power * x.k_factor / (x.k_factor + 1.0)
                    }
                })
                .sum();
            let k = 10.0 * (los_p / (1.0 - los_p)).log10();
            assert!(
                (k - k_db).abs() < 1e-9,
                "{s:?} los {los}: K {k} dB vs {k_db}"
            );
            let mean: f64 = t.iter().map(|x| x.power * x.delay_s).sum();
            let rms = (t
                .iter()
                .map(|x| x.power * (x.delay_s - mean).powi(2))
                .sum::<f64>())
            .sqrt();
            assert!(
                (rms - ds).abs() < 1e-15,
                "{s:?} los {los}: DS {rms} vs {ds}"
            );
            assert!(t
                .iter()
                .any(|x| x.los_doppler_hz == 123.0 && x.k_factor > 0.0));
        }
    }
    assert!(
        taps(Scenario::UmiAv, true, 0.0).is_err(),
        "UMi-AV has no K or DS in B.1.1"
    );
}

const DRY: Ground = Ground {
    eps_r: 15.0,
    sigma_s_per_m: 0.005,
};

#[test]
fn reflection_tends_to_minus_one_at_grazing() {
    for p in [Polarisation::Vertical, Polarisation::Horizontal] {
        for fc in [2.4e9, 5.8e9] {
            let (re, im) = reflection_coefficient(DRY, p, fc, 1e-6);
            assert!(
                (re + 1.0).abs() < 1e-4 && im.abs() < 1e-4,
                "{p:?} {fc}: Γ = {re} + j{im}"
            );
            // A passive ground never reflects more than it receives.
            for psi_deg in [0.1, 1.0, 10.0, 45.0, 89.0] {
                let (re, im) = reflection_coefficient(DRY, p, fc, psi_deg * PI / 180.0);
                assert!(
                    re.hypot(im) <= 1.0 + 1e-12,
                    "{p:?} {fc} {psi_deg}°: |Γ| > 1"
                );
            }
        }
    }
}

#[test]
fn two_ray_excess_delay_and_far_limit() {
    // The G0's example: h_G = 3 m, h_D = 100 m, d = 1 km.
    let t = two_ray(3.0, 100.0, 1000.0, 5.2e9, DRY, Polarisation::Vertical);
    let want = ((1000.0f64.powi(2) + 103.0f64.powi(2)).sqrt()
        - (1000.0f64.powi(2) + 97.0f64.powi(2)).sqrt())
        / C;
    assert!(
        (t.excess_delay_s - want).abs() < 1e-18,
        "{} vs {want}",
        t.excess_delay_s
    );
    // 2·h_G·h_D/d is the first term of the expansion; its error here is 0.5 % (0.597 against
    // 0.600 m), of the order of ((h_D ± h_G)/d)².
    let approx = 2.0 * 3.0 * 100.0 / 1000.0;
    assert!((t.excess_delay_s * C / approx - 1.0).abs() < 0.01);

    // Far beyond the crossover (h_G = 1.5 m, h_D = 10 m, 2.4 GHz: 480 m), horizontal
    // polarisation: 40 dB a decade and the textbook level.
    let (hg, hd, fc) = (1.5, 10.0, 2.4e9);
    let lambda = C / fc;
    let cross = 4.0 * hg * hd / lambda;
    let g = |d: f64| two_ray_gain_db(&two_ray(hg, hd, d, fc, DRY, Polarisation::Horizontal));
    let (d1, d2) = (50.0 * cross, 500.0 * cross);
    // With the free-space 1/d² of the direct ray, the total falls 40 dB a decade.
    let slope = (g(d1) - 20.0 * lg(d1)) - (g(d2) - 20.0 * lg(d2));
    assert!((slope - 40.0).abs() < 0.1, "slope {slope} dB a decade");
    let level = 20.0 * lg(4.0 * PI * hg * hd / (lambda * d2));
    assert!(
        (g(d2) - level).abs() < 0.1,
        "{} vs the textbook {level}",
        g(d2)
    );
    println!("two-ray: crossover {cross:.0} m; 40 dB/decade within 0.1 dB, level within 0.1 dB");
}

// Complex helpers for the references below, written here, not taken from the library.
fn cm(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
fn cd(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let n = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / n, (a.1 * b.0 - a.0 * b.1) / n)
}
fn cs(a: (f64, f64)) -> (f64, f64) {
    let r = a.0.hypot(a.1);
    let im = ((r - a.0) / 2.0).sqrt();
    (((r + a.0) / 2.0).sqrt(), if a.1 < 0.0 { -im } else { im })
}
fn close(a: (f64, f64), b: (f64, f64), tol: f64) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= tol
}

#[test]
fn reflection_at_normal_incidence_and_brewster() {
    // Normal incidence (ψ = 90°): Γ_h = (1 − √ε)/(1 + √ε) and Γ_v = −Γ_h, ε = ε_r − jσ/(ωε0)
    // (Goldsmith §2.4 with ψ = 90°).
    let eps0 = 8.854_187_812_8e-12;
    for fc in [2.4e9, 5.8e9] {
        for g in [
            DRY,
            Ground {
                eps_r: 81.0,
                sigma_s_per_m: 5.0,
            },
        ] {
            let eps = (g.eps_r, -g.sigma_s_per_m / (2.0 * PI * fc * eps0));
            let r = cs(eps);
            let gh = cd((1.0 - r.0, -r.1), (1.0 + r.0, r.1));
            let got_h = reflection_coefficient(g, Polarisation::Horizontal, fc, PI / 2.0);
            let got_v = reflection_coefficient(g, Polarisation::Vertical, fc, PI / 2.0);
            assert!(
                close(got_h, gh, 1e-12),
                "{fc} {g:?}: Γ_h {got_h:?} vs {gh:?}"
            );
            assert!(
                close(got_v, (-gh.0, -gh.1), 1e-12),
                "{fc} {g:?}: Γ_v {got_v:?} vs {:?}",
                (-gh.0, -gh.1)
            );
        }
    }
    // A lossless ground reflects nothing of the vertical polarisation at the Brewster angle,
    // tan ψ_B = 1/√ε_r (grazing angle).
    let g = Ground {
        eps_r: 15.0,
        sigma_s_per_m: 0.0,
    };
    let psi_b = (1.0 / 15.0f64.sqrt()).atan();
    let v = reflection_coefficient(g, Polarisation::Vertical, 5.2e9, psi_b);
    assert!(v.0.hypot(v.1) < 1e-12, "Γ_v at Brewster {v:?}");
}

#[test]
fn reflected_ray_is_its_definition() {
    // A near geometry, where the rays' lengths differ: ρ = (d_3D/r)·Γ(ψ)·e^(−j2π f Δτ), the
    // reflected ray arriving later by Δτ (a delay τ is e^(−j2π f τ) at baseband).
    for p in [Polarisation::Vertical, Polarisation::Horizontal] {
        let (hg, hd, d, fc): (f64, f64, f64, f64) = (3.0, 100.0, 10.0, 5.2e9);
        let direct = (d * d + (hd - hg) * (hd - hg)).sqrt();
        let r = (d * d + (hd + hg) * (hd + hg)).sqrt();
        let tau = (r - direct) / C;
        let gamma = reflection_coefficient(DRY, p, fc, ((hd + hg) / d).atan());
        let ph = -2.0 * PI * fc * tau;
        let want = cm(gamma, ((direct / r) * ph.cos(), (direct / r) * ph.sin()));
        let t = two_ray(hg, hd, d, fc, DRY, p);
        assert!((direct / r - 0.94).abs() < 0.01);
        assert!(
            close(t.reflected, want, 1e-9),
            "{p:?}: {:?} vs {want:?}",
            t.reflected
        );
        let g = 10.0 * ((1.0 + want.0).powi(2) + want.1.powi(2)).log10();
        assert!((two_ray_gain_db(&t) - g).abs() < 1e-9);
    }
}

#[test]
fn bad_inputs_are_refused() {
    for d in [f64::NAN, 0.0, -1.0] {
        // The 100 % rows too (RMa-AV above 40 m, UMa-AV above 100 m).
        for (s, h) in [
            (Scenario::RmaAv, 30.0),
            (Scenario::RmaAv, 100.0),
            (Scenario::UmaAv, 200.0),
        ] {
            assert!(los_probability(s, h, d).is_err(), "{s:?} h {h} d {d}");
        }
        assert!(path_loss_db(Scenario::RmaAv, true, 100.0, 3.0, d, 5.2).is_err());
    }
    for h_bs in [f64::NAN, -1.0, f64::INFINITY] {
        assert!(path_loss_db(Scenario::RmaAv, true, 100.0, h_bs, 1000.0, 5.2).is_err());
    }
    for fc in [f64::NAN, 0.0, -2.4] {
        assert!(path_loss_db(Scenario::RmaAv, true, 100.0, 3.0, 1000.0, fc).is_err());
    }
    assert!(taps_with(f64::NAN, 10e-9, 0.0).is_err());
    assert!(taps_with(20.0, -1e-9, 0.0).is_err());
    assert!(taps_with(20.0, 10e-9, f64::NAN).is_err());
}

#[test]
fn multipath_carries_the_line_of_sight_tap() {
    // The first tap has K infinite: through R0-07b's Multipath its gain is √p0·e^(j(2π·f·t + θ)),
    // a constant modulus turning at the line of sight's Doppler, with no scattered part.
    let (fs, f) = (20e6, 1234.5);
    let t = taps(Scenario::RmaAv, true, f).unwrap();
    let p0 = t[0].power;
    let mut rng = Rng::new(7);
    let m = Multipath::new(t, Doppler::Jakes { fd_hz: 500.0 }, 4096, fs, &mut rng);
    let step = 2.0 * PI * f / fs;
    for n in 0..4095 {
        let (a, b) = (m.gain(0, n), m.gain(0, n + 1));
        assert!(a.0.is_finite() && a.1.is_finite(), "sample {n}: {a:?}");
        assert!(
            (a.0.hypot(a.1) - p0.sqrt()).abs() < 1e-12,
            "sample {n}: |g| {}",
            a.0.hypot(a.1)
        );
        // b·conj(a) turns by the Doppler step.
        let rot = (b.0 * a.0 + b.1 * a.1, b.1 * a.0 - b.0 * a.1);
        assert!((rot.1.atan2(rot.0) - step).abs() < 1e-9, "sample {n}");
    }
}

/// The specular path over a sphere of radius `a` (the 4/3 effective Earth): the ground
/// antenna at `h1` above the surface, the drone at `h2`, `d` metres apart along the surface;
/// the reflection point minimises the reflected path's length (Fermat). Returns the excess
/// path in metres and the grazing angle in radians.
fn spherical_two_ray(h1: f64, h2: f64, d: f64, a: f64) -> (f64, f64) {
    let th = d / a;
    let p1 = (0.0, a + h1);
    let p2 = ((a + h2) * th.sin(), (a + h2) * th.cos());
    let dist = |u: (f64, f64), v: (f64, f64)| (u.0 - v.0).hypot(u.1 - v.1);
    let at = |p: f64| (a * p.sin(), a * p.cos());
    let len = |p: f64| dist(p1, at(p)) + dist(at(p), p2);
    let (mut lo, mut hi) = (0.0, th);
    for _ in 0..200 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if len(m1) < len(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let p = (lo + hi) / 2.0;
    let r = at(p);
    let v = (r.0 - p1.0, r.1 - p1.1);
    let psi = (-(v.0 * p.sin() + v.1 * p.cos()) / v.0.hypot(v.1)).asin();
    (len(p) - dist(p1, p2), psi)
}

#[test]
fn flat_earth_against_the_curved_earth() {
    // Not a pass/fail of the reference but the flat model's limit, recorded (G0's promise):
    // within 1 km the two agree; at 10 km the curved Earth shortens the excess path by
    // millimetres, tens of degrees of phase at 5.8 GHz, moving the interference nulls.
    let a = 4.0 / 3.0 * 6.371e6;
    let lambda = C / 5.8e9;
    for (hd, d) in [
        (30.0, 1000.0),
        (100.0, 1000.0),
        (30.0, 10_000.0),
        (100.0, 10_000.0),
        (300.0, 10_000.0),
    ] {
        let flat = two_ray(3.0, hd, d, 5.8e9, DRY, Polarisation::Vertical).excess_delay_s * C;
        let (curved, psi) = spherical_two_ray(3.0, hd, d, a);
        let phase_deg = 360.0 * (flat - curved) / lambda;
        println!(
            "h_D {hd:>5} m, d {d:>6} m: excess path flat {flat:.4} m, curved {curved:.4} m, phase {phase_deg:5.1}° at 5.8 GHz, grazing {:.3}° vs {:.3}°",
            ((hd + 3.0) / d).atan().to_degrees(),
            psi.to_degrees()
        );
        assert!(curved < flat, "the bulge shortens the excess path");
        if d <= 1000.0 {
            assert!(
                phase_deg.abs() < 3.0,
                "within 1 km the flat Earth holds: {phase_deg}°"
            );
        } else {
            assert!(phase_deg > 15.0, "at 10 km it does not: {phase_deg}°");
        }
    }
}

// ---- Along a flight path (R0-07d's join of the two rays to the taps) ----
//
// References: the free-space ray's phase −2π·f·d(t)/c and amplitude 1/d(t), whose rate is the
// Doppler shift f_D = −(f/c)·(v · unit vector from the ground antenna to the drone) (Goldsmith
// §3.2.1, Rappaport §5.2); and the two-ray pattern's nulls over a perfectly conducting ground
// with horizontal polarisation (Γ = −1), where the excess path is a whole number of wavelengths,
// 2·h_G·h_D/d_n ≈ n·λ (Goldsmith §2.4), i.e. d_n ≈ 2·h_G·h_D/(n·λ). The reflection-free ground
// is air itself (ε_r = 1, σ = 0: Γ = 0 at every angle).

use radio_phy::air_ground::{flight_los_gains, Flight};

const AIR: Ground = Ground {
    eps_r: 1.0,
    sigma_s_per_m: 0.0,
};
const PEC: Ground = Ground {
    eps_r: 1.0,
    sigma_s_per_m: 1.0e12,
};

fn arg(a: (f64, f64)) -> f64 {
    a.1.atan2(a.0)
}

fn mag(a: (f64, f64)) -> f64 {
    a.0.hypot(a.1)
}

/// Mean phase rate (Hz) of a gain sequence between samples a and b, unwrapped.
fn phase_rate_hz(g: &[(f64, f64)], a: usize, b: usize, fs: f64) -> f64 {
    let mut acc = 0.0;
    for n in a..b {
        let p = (
            g[n + 1].0 * g[n].0 + g[n + 1].1 * g[n].1,
            g[n + 1].1 * g[n].0 - g[n + 1].0 * g[n].1,
        );
        acc += arg(p);
    }
    acc / (2.0 * PI * (b - a) as f64 / fs)
}

#[test]
fn flight_doppler_follows_the_radial_speed() {
    // Outbound and climbing, no reflection: the phase rate at each instant is the Doppler of the
    // velocity projected on the line of sight.
    let (fc, fs, hg): (f64, f64, f64) = (5.8e9, 20_000.0, 3.0);
    for &(d0, h0, vr, vz) in &[
        (500.0f64, 100.0f64, 20.0f64, 0.0f64),
        (500.0, 100.0, -15.0, 0.0),
        (300.0, 50.0, 10.0, 5.0),
        (1000.0, 120.0, 0.0, -4.0),
    ] {
        let f = Flight {
            d_2d_m: d0,
            h_d_m: h0,
            v_radial_mps: vr,
            v_vertical_mps: vz,
        };
        let g = flight_los_gains(f, hg, fc, AIR, Polarisation::Vertical, 40_000, fs, None).unwrap();
        for &n in &[0usize, 20_000, 39_000] {
            let t = (n as f64 + 25.0) / fs;
            let (d, h) = (d0 + vr * t, h0 + vz * t);
            let d3 = (d * d + (h - hg).powi(2)).sqrt();
            let want = -(fc / C) * (vr * d + vz * (h - hg)) / d3;
            let got = phase_rate_hz(&g, n, n + 50, fs);
            assert!(
                (got - want).abs() < 1e-3 * want.abs().max(1.0),
                "{d0} {h0} {vr} {vz} n {n}: {got} Hz, want {want}"
            );
        }
    }
}

#[test]
fn flight_amplitude_is_free_space_relative_to_the_start() {
    let (fc, fs, hg): (f64, f64, f64) = (2.4e9, 100.0, 3.0);
    let f = Flight {
        d_2d_m: 200.0,
        h_d_m: 60.0,
        v_radial_mps: 20.0,
        v_vertical_mps: 2.0,
    };
    let g = flight_los_gains(f, hg, fc, AIR, Polarisation::Horizontal, 3000, fs, None).unwrap();
    let d3 = |t: f64| ((200.0 + 20.0 * t).powi(2) + (57.0 + 2.0 * t).powi(2)).sqrt();
    for n in [0usize, 1000, 2999] {
        let want = d3(0.0) / d3(n as f64 / fs);
        assert!(
            (mag(g[n]) - want).abs() < 1e-12,
            "n {n}: {} want {want}",
            mag(g[n])
        );
    }
    assert!((g[0].0 - 1.0).abs() < 1e-12 && g[0].1.abs() < 1e-12);
}

#[test]
fn flight_two_ray_nulls_where_the_excess_path_is_whole_wavelengths() {
    // h_G 3 m, h_D 30 m, 2.4 GHz: d_n = 2·3·30/(n·0.125) = 1440/n m. Outbound from 400 to 1600 m
    // at 20 m/s; the nulls of |g|·d/d0 (the two-ray factor) at n = 1, 2, 3.
    let (fc, fs, hg, hd): (f64, f64, f64, f64) = (2.4e9, 1000.0, 3.0, 30.0);
    let lam = C / fc;
    let f = Flight {
        d_2d_m: 400.0,
        h_d_m: hd,
        v_radial_mps: 20.0,
        v_vertical_mps: 0.0,
    };
    let len = 60_000;
    let g = flight_los_gains(f, hg, fc, PEC, Polarisation::Horizontal, len, fs, None).unwrap();
    let d0 = (400.0f64.powi(2) + (hd - hg).powi(2)).sqrt();
    let factor: Vec<f64> = (0..len)
        .map(|n| {
            let d = 400.0 + 20.0 * n as f64 / fs;
            mag(g[n]) * (d * d + (hd - hg).powi(2)).sqrt() / d0
        })
        .collect();
    let mut nulls = vec![];
    for n in 1..len - 1 {
        if factor[n] < factor[n - 1] && factor[n] <= factor[n + 1] && factor[n] < 0.1 {
            nulls.push(400.0 + 20.0 * n as f64 / fs);
        }
    }
    let want: Vec<f64> = (1..=3)
        .rev()
        .map(|k| 2.0 * hg * hd / (k as f64 * lam))
        .collect();
    assert_eq!(nulls.len(), 3, "nulls at {nulls:?}, want {want:?}");
    for (got, w) in nulls.iter().zip(&want) {
        assert!((got - w).abs() < 0.01 * w, "null at {got} m, want {w}");
    }
    // Between nulls the two rays add: the factor reaches 2 (6 dB) within 1 %.
    let peak = factor.iter().cloned().fold(0.0, f64::max);
    assert!((peak - 2.0).abs() < 0.02, "peak {peak}");
}

#[test]
fn flight_refuses_a_path_through_the_ground_or_the_mast() {
    let base = Flight {
        d_2d_m: 100.0,
        h_d_m: 50.0,
        v_radial_mps: -20.0,
        v_vertical_mps: 0.0,
    };
    // Inbound for 10 s at 20 m/s: reaches the mast (d = 0) at 5 s.
    assert!(flight_los_gains(
        base,
        3.0,
        2.4e9,
        AIR,
        Polarisation::Vertical,
        1000,
        100.0,
        None
    )
    .is_err());
    let down = Flight {
        v_radial_mps: 0.0,
        v_vertical_mps: -10.0,
        ..base
    };
    assert!(flight_los_gains(
        down,
        3.0,
        2.4e9,
        AIR,
        Polarisation::Vertical,
        1000,
        100.0,
        None
    )
    .is_err());
    assert!(flight_los_gains(
        base,
        3.0,
        2.4e9,
        AIR,
        Polarisation::Vertical,
        100,
        100.0,
        None
    )
    .is_ok());
    assert!(flight_los_gains(
        base,
        3.0,
        0.0,
        AIR,
        Polarisation::Vertical,
        100,
        100.0,
        None
    )
    .is_err());
}

#[test]
fn multipath_carries_the_flight_on_its_line_of_sight_tap() {
    // The taps with K infinite on tap 0 and the flight's gains on its line of sight: tap 0's
    // gain is the flight's, up to one constant phase.
    let (fc, fs) = (5.8e9, 20e6);
    let f = Flight {
        d_2d_m: 800.0,
        h_d_m: 100.0,
        v_radial_mps: 25.0,
        v_vertical_mps: 0.0,
    };
    let los = flight_los_gains(f, 3.0, fc, PEC, Polarisation::Vertical, 4000, fs, None).unwrap();
    let t = taps_with(20.0, 10e-9, 0.0).unwrap();
    let mut rng = Rng::new(7);
    let m = Multipath::with_los(t, &los, Doppler::Static, 4000, fs, &mut rng);
    let p0 = taps_with(20.0, 10e-9, 0.0).unwrap()[0].power.sqrt();
    let rot = {
        let g = m.gain(0, 0);
        (
            (g.0 * los[0].0 + g.1 * los[0].1),
            (g.1 * los[0].0 - g.0 * los[0].1),
        )
    };
    let rot = (rot.0 / mag(rot), rot.1 / mag(rot));
    for n in [0usize, 1999, 3999] {
        let w = (
            p0 * (los[n].0 * rot.0 - los[n].1 * rot.1),
            p0 * (los[n].0 * rot.1 + los[n].1 * rot.0),
        );
        let g = m.gain(0, n);
        assert!(
            (g.0 - w.0).abs() < 1e-12 && (g.1 - w.1).abs() < 1e-12,
            "n {n}"
        );
    }
    // A shorter path holds its last gain.
    let mut rng = Rng::new(7);
    let t = taps_with(20.0, 10e-9, 0.0).unwrap();
    let short = Multipath::with_los(t, &los[..2000], Doppler::Static, 4000, fs, &mut rng);
    assert_eq!(short.gain(0, 3999), m.gain(0, 1999));
    // With a finite K (20 dB) the path carries the line of sight's share √(K/(K+1)): with a
    // static scattered part, gain(n) − gain(0) = √P·√(K/(K+1))·e^(jθ)·(los[n] − los[0]).
    let k = 100.0;
    let tap = radio_phy::channel::Tap {
        delay_s: 0.0,
        power: 1.0,
        k_factor: k,
        los_doppler_hz: 0.0,
    };
    let mut rng = Rng::new(9);
    let m = Multipath::with_los(vec![tap], &los, Doppler::Static, 4000, fs, &mut rng);
    for n in [1999usize, 3999] {
        let (a, b) = (m.gain(0, n), m.gain(0, 0));
        let got = mag((a.0 - b.0, a.1 - b.1));
        let want = (k / (k + 1.0)).sqrt() * mag((los[n].0 - los[0].0, los[n].1 - los[0].1));
        assert!((got - want).abs() < 1e-12, "n {n}: {got} want {want}");
    }
}

// ---- The curved Earth (R0-07d, 2026-12-23) ----
//
// References: the reflection point by Fermat's principle (`spherical_two_ray` above; the model
// balances the two grazing angles instead), and the divergence factor by tracing a tube of rays
// off the sphere in three dimensions (the model has the closed form of a convex mirror).

use radio_phy::air_ground::{two_ray_curved, EARTH_4_3_M};

type V3 = [f64; 3];
fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn axpy(a: V3, k: f64, b: V3) -> V3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}
fn unit(a: V3) -> V3 {
    let n = dot3(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

/// Amplitude of the reflected ray over that of one that travelled as far without the curvature,
/// from the cross-section of a tube of rays: launched from `h1` at the reflection point `phi1`
/// (radians of arc), reflected off the sphere, cut by the plane across the ray at `h2`, `phi`.
fn traced_divergence(h1: f64, h2: f64, phi: f64, phi1: f64, a: f64) -> f64 {
    // The origin is the reflection point, z up there: small numbers, no cancellation of `a`.
    let at = |h: f64, ph: f64| -> V3 {
        [
            (a + h) * ph.sin(),
            0.0,
            h - 2.0 * (a + h) * (ph / 2.0).sin().powi(2),
        ]
    };
    let (src, dst) = (at(h1, -phi1), at(h2, phi - phi1));
    let axis = unit([-src[0], -src[1], -src[2]]);
    let out = unit(dst);
    let side: V3 = [0.0, 1.0, 0.0];
    let up: V3 = [-axis[2], 0.0, axis[0]];
    let hit = |du: f64, dv: f64| -> V3 {
        let k = unit(axpy(axpy(axis, du, up), dv, side));
        // |src + t·k + (0, 0, a)|² = a², the nearer root.
        let b = dot3(src, k) + a * k[2];
        let c = dot3(src, src) + 2.0 * a * src[2];
        let t = c / (-b + (b * b - c).sqrt());
        let q = axpy(src, t, k);
        let n = unit([q[0], q[1], q[2] + a]);
        let r = axpy(k, -2.0 * dot3(k, n), n);
        let s = (dot3(dst, out) - dot3(q, out)) / dot3(r, out);
        axpy(q, s, r)
    };
    let e = 1e-6;
    let width =
        |p: V3, m: V3| axpy(p, -1.0, m).iter().map(|x| x * x).sum::<f64>().sqrt() / (2.0 * e);
    let area = width(hit(e, 0.0), hit(-e, 0.0)) * width(hit(0.0, e), hit(0.0, -e));
    let path = dot3(src, src).sqrt() + dot3(dst, dst).sqrt();
    path / area.sqrt()
}

/// The reflection point's arc from the ground antenna, by Fermat (golden section on the path).
fn fermat_arc(h1: f64, h2: f64, phi: f64, a: f64) -> f64 {
    let leg = |h: f64, p: f64| (h * h + 4.0 * a * (a + h) * (p / 2.0).sin().powi(2)).sqrt();
    let len = |p: f64| leg(h1, p) + leg(h2, phi - p);
    let (mut lo, mut hi) = (0.0, phi);
    for _ in 0..300 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if len(m1) < len(m2) {
            hi = m2
        } else {
            lo = m1
        }
    }
    (lo + hi) / 2.0
}

const PLACES: [(f64, f64, f64); 7] = [
    (3.0, 30.0, 1000.0),
    (3.0, 100.0, 1000.0),
    (3.0, 30.0, 10_000.0),
    (3.0, 100.0, 10_000.0),
    (3.0, 300.0, 10_000.0),
    (10.0, 100.0, 25_000.0),
    (100.0, 30.0, 10_000.0),
];

#[test]
fn curved_two_ray_is_fermats_path() {
    for (hg, hd, d) in PLACES {
        let t = two_ray_curved(hg, hd, d, 5.8e9, DRY, Polarisation::Vertical, EARTH_4_3_M).unwrap();
        let (excess, _) = spherical_two_ray(hg, hd, d, EARTH_4_3_M);
        // A tenth of a degree of phase at 5.8 GHz is 14 µm.
        let err = (t.excess_delay_s * C - excess).abs();
        assert!(
            err < 14e-6,
            "{hg} m, {hd} m, {d} m: excess path off by {err} m"
        );
    }
}

#[test]
fn curved_two_ray_spreads_the_reflected_ray_as_a_traced_tube() {
    for (hg, hd, d) in PLACES {
        let (a, phi) = (EARTH_4_3_M, d / EARTH_4_3_M);
        let t = two_ray_curved(hg, hd, d, 5.8e9, PEC, Polarisation::Horizontal, a).unwrap();
        let div = traced_divergence(hg, hd, phi, fermat_arc(hg, hd, phi, a), a);
        let flat = two_ray(hg, hd, d, 5.8e9, PEC, Polarisation::Horizontal);
        println!(
            "{hg} m, {hd} m, {d} m: divergence {div:.4}, model {:.4}",
            mag(t.reflected)
        );
        // |Γ| = 1 here and the path ratio is 1 to within the flat one's distance from it.
        let ratio = mag(flat.reflected);
        assert!(
            (mag(t.reflected) / (div * ratio) - 1.0).abs() < 2e-4,
            "{hg} {hd} {d}"
        );
        assert!(div < 1.0);
    }
}

#[test]
fn curved_two_ray_becomes_the_flat_one_and_ends_at_the_horizon() {
    for (hg, hd, d) in PLACES {
        for p in [Polarisation::Vertical, Polarisation::Horizontal] {
            let c = two_ray_curved(hg, hd, d, 5.8e9, DRY, p, 1e13).unwrap();
            let f = two_ray(hg, hd, d, 5.8e9, DRY, p);
            assert!((c.excess_delay_s - f.excess_delay_s).abs() * C < 1e-6);
            assert!(close(c.reflected, f.reflected, 1e-3), "{hg} {hd} {d}");
        }
    }
    // The radio horizon √(2a)(√h_G + √h_D): 3 m and 30 m see each other to 29.7 km.
    let horizon = (2.0 * EARTH_4_3_M).sqrt() * (3f64.sqrt() + 30f64.sqrt());
    let at = |d: f64| {
        two_ray_curved(
            3.0,
            30.0,
            d,
            5.8e9,
            DRY,
            Polarisation::Vertical,
            EARTH_4_3_M,
        )
    };
    assert!(at(0.99 * horizon).is_ok());
    assert_eq!(
        at(1.01 * horizon).unwrap_err().what,
        "distance beyond the horizon"
    );
    for (hg, hd, d, a) in [
        (0.0, 30.0, 1e3, 8e6),
        (3.0, f64::NAN, 1e3, 8e6),
        (3.0, 30.0, 0.0, 8e6),
        (3.0, 30.0, 1e3, 0.0),
        (3.0, 30.0, 1e3, f64::INFINITY),
    ] {
        assert!(two_ray_curved(hg, hd, d, 5.8e9, DRY, Polarisation::Vertical, a).is_err());
    }
}

#[test]
fn flight_over_the_curved_earth_follows_its_geometry() {
    // From 9.9 km outwards at 25 m/s: at each instant the direct ray alone (air for ground) turns
    // by the chord over the sphere, and with a ground 1 + ρ is Fermat's excess path and the
    // traced tube's amplitude (Γ = −1).
    let (hg, hd, fc, fs, a) = (3.0, 100.0, 5.8e9, 50.0, EARTH_4_3_M);
    let f = Flight {
        d_2d_m: 9_900.0,
        h_d_m: hd,
        v_radial_mps: 25.0,
        v_vertical_mps: 0.5,
    };
    let go = |g| flight_los_gains(f, hg, fc, g, Polarisation::Horizontal, 401, fs, Some(a));
    let (free, both) = (go(AIR).unwrap(), go(PEC).unwrap());
    let chord = |d: f64, h: f64| {
        let th = d / a;
        ((a + h) * th.sin()).hypot((a + h) * th.cos() - (a + hg))
    };
    let r0 = chord(f.d_2d_m, hd);
    for n in (0..401).step_by(50) {
        let t = n as f64 / fs;
        let (d, h) = (f.d_2d_m + 25.0 * t, hd + 0.5 * t);
        let r = chord(d, h);
        assert!((mag(free[n]) - r0 / r).abs() < 1e-9);
        let ph = -2.0 * PI * fc * (r - r0) / C;
        let err = arg(cm(free[n], (ph.cos(), -ph.sin())));
        assert!(err.abs() < 1e-3, "sample {n}: direct phase off by {err}");
        let (excess, _) = spherical_two_ray(hg, h, d, a);
        let phi = d / a;
        let k = traced_divergence(hg, h, phi, fermat_arc(hg, h, phi, a), a) * r / (r + excess);
        let w = -2.0 * PI * fc * excess / C;
        let want = (1.0 - k * w.cos(), -k * w.sin());
        assert!(close(cd(both[n], free[n]), want, 3e-3), "sample {n}");
    }
    let far = Flight {
        d_2d_m: 60_000.0,
        ..f
    };
    let e = flight_los_gains(far, hg, fc, PEC, Polarisation::Horizontal, 2, fs, Some(a));
    assert_eq!(e.unwrap_err().what, "distance beyond the horizon");
}

#[test]
fn curved_two_ray_on_a_small_sphere_where_every_term_counts() {
    // On the Earth h/a and q·sin ψ are lost in the tolerance; on a sphere of 20 km they are not.
    assert!((EARTH_4_3_M - 8_494_667.0).abs() < 1.0);
    let a = 20_000.0;
    for (hg, hd, d) in [
        (300.0, 500.0, 3_000.0),
        (2_000.0, 3_000.0, 4_000.0),
        (500.0, 4_000.0, 8_000.0),
    ] {
        let t = two_ray_curved(hg, hd, d, 5.8e9, PEC, Polarisation::Horizontal, a).unwrap();
        let (excess, _) = spherical_two_ray(hg, hd, d, a);
        assert!((t.excess_delay_s * C - excess).abs() < 14e-6, "{hg} {hd}");
        let phi = d / a;
        let div = traced_divergence(hg, hd, phi, fermat_arc(hg, hd, phi, a), a);
        let r = ((a + hd) * phi.sin()).hypot((a + hd) * phi.cos() - (a + hg));
        let want = div * r / (r + excess);
        let got = mag(t.reflected);
        assert!((got / want - 1.0).abs() < 2e-4, "{hg} {hd}: {got} {want}");
    }
}
