//! The drone's air-to-ground channel (R0-07d): the large-scale loss and the fast-fading taps of
//! the link between a ground antenna (the dock) and the drone. Specification and references:
//! `docs/gates/channel.md`, G0 of 2026-12-14. Simulation only, `f64`.

use crate::channel::Tap;
use std::f64::consts::PI;

type Sample = (f64, f64);

/// The deployment scenarios of 3GPP TR 36.777 V15.0.0 Annex B.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Rural macro, aerial UE (open country, d_2D ≤ 10 km): our link's default.
    RmaAv,
    /// Urban macro, aerial UE.
    UmaAv,
    /// Urban micro, aerial UE.
    UmiAv,
}

/// A height or distance outside the applicability range of the reference's formula.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutOfRange {
    /// Which quantity.
    pub what: &'static str,
    /// Its value.
    pub value: f64,
}

/// LOS probability (TR 36.777 Table B-1) for the drone at `h_ut_m`, `d_2d_m` metres from the
/// ground antenna. The table derives it for ground antennas of 35 m (RMa-AV), 25 m (UMa-AV) and
/// 10 m (UMi-AV).
pub fn los_probability(s: Scenario, h_ut_m: f64, d_2d_m: f64) -> Result<f64, OutOfRange> {
    let h = h_ut_m;
    if d_2d_m.is_nan() || d_2d_m <= 0.0 {
        return Err(OutOfRange {
            what: "d_2D",
            value: d_2d_m,
        });
    }
    let lg = h.log10();
    let (p1, d1) = match s {
        Scenario::RmaAv if h > 10.0 && h <= 40.0 => (
            (15021.0 * lg - 16053.0).max(1000.0),
            (1350.8 * lg - 1602.0).max(18.0),
        ),
        Scenario::RmaAv if h > 40.0 && h <= 300.0 => return Ok(1.0),
        Scenario::UmaAv if h > 22.5 && h <= 100.0 => {
            (4300.0 * lg - 3800.0, (460.0 * lg - 700.0).max(18.0))
        }
        Scenario::UmaAv if h > 100.0 && h <= 300.0 => return Ok(1.0),
        Scenario::UmiAv if h > 22.5 && h <= 300.0 => {
            (233.98 * lg - 0.95, (294.05 * lg - 432.94).max(18.0))
        }
        _ => {
            return Err(OutOfRange {
                what: "h_UT for Table B-1",
                value: h,
            })
        }
    };
    if d_2d_m.is_nan() || d_2d_m <= 0.0 {
        return Err(OutOfRange {
            what: "d_2D",
            value: d_2d_m,
        });
    }
    let d = d_2d_m;
    Ok(if d <= d1 {
        1.0
    } else {
        d1 / d + (-d / p1).exp() * (1.0 - d1 / d)
    })
}

/// Path loss in dB (TR 36.777 Table B-2); `fc_ghz` in GHz, heights and distances in metres,
/// `h_bs_m` the ground antenna. UMa-AV is taken from 22.5 m, where its LOS probability and
/// shadowing start (the table's NLOS row starts at 10 m; G0 of 2026-12-14).
pub fn path_loss_db(
    s: Scenario,
    los: bool,
    h_ut_m: f64,
    h_bs_m: f64,
    d_2d_m: f64,
    fc_ghz: f64,
) -> Result<f64, OutOfRange> {
    let (h, d2) = (h_ut_m, d_2d_m);
    if d2.is_nan() || d2 <= 0.0 {
        return Err(OutOfRange {
            what: "d_2D",
            value: d2,
        });
    }
    if !h_bs_m.is_finite() || h_bs_m < 0.0 {
        return Err(OutOfRange {
            what: "h_BS",
            value: h_bs_m,
        });
    }
    // The tables state no frequency range; a carrier must at least be a positive number.
    if !fc_ghz.is_finite() || fc_ghz <= 0.0 {
        return Err(OutOfRange {
            what: "f_c",
            value: fc_ghz,
        });
    }
    let (h_lo, h_hi, d_hi) = match (s, los) {
        (Scenario::RmaAv, _) => (10.0, 300.0, 10_000.0),
        (Scenario::UmaAv, true) => (22.5, 300.0, 4000.0),
        (Scenario::UmaAv, false) => (22.5, 100.0, 4000.0),
        (Scenario::UmiAv, _) => (22.5, 300.0, 4000.0),
    };
    if !(h > h_lo && h <= h_hi) {
        return Err(OutOfRange {
            what: "h_UT for Table B-2",
            value: h,
        });
    }
    if d2 > d_hi {
        return Err(OutOfRange {
            what: "d_2D for Table B-2",
            value: d2,
        });
    }
    let d = (d2 * d2 + (h - h_bs_m) * (h - h_bs_m)).sqrt();
    let lh = h.log10();
    let ld = d.log10();
    let f40 = 20.0 * (40.0 * PI * fc_ghz / 3.0).log10();
    let rma_los = (23.9 - 1.8 * lh).max(20.0) * ld + f40;
    // Free space, Note 3: 20·log10(4π·d·f/c) = 20·log10(40π·d·f_c/3), f_c in GHz.
    let umi_los = (ld * 20.0 + f40).max(30.9 + (22.25 - 0.5 * lh) * ld + 20.0 * fc_ghz.log10());
    Ok(match (s, los) {
        (Scenario::RmaAv, true) => rma_los,
        (Scenario::RmaAv, false) => rma_los.max(-12.0 + (35.0 - 5.3 * lh) * ld + f40),
        (Scenario::UmaAv, true) => 28.0 + 22.0 * ld + 20.0 * fc_ghz.log10(),
        (Scenario::UmaAv, false) => -17.5 + (46.0 - 7.0 * lh) * ld + f40,
        (Scenario::UmiAv, true) => umi_los,
        (Scenario::UmiAv, false) => {
            umi_los.max(32.4 + (43.2 - 7.6 * lh) * ld + 20.0 * fc_ghz.log10())
        }
    })
}

/// Shadow fading standard deviation in dB (TR 36.777 Table B-3). RMa-AV NLOS has a value only
/// to 40 m, above which its LOS probability is 1.
pub fn shadow_sigma_db(s: Scenario, los: bool, h_ut_m: f64) -> Result<f64, OutOfRange> {
    let h = h_ut_m;
    let v = match (s, los) {
        (Scenario::RmaAv, true) if h > 10.0 && h <= 300.0 => 4.2 * (-0.0046 * h).exp(),
        (Scenario::RmaAv, false) if h > 10.0 && h <= 40.0 => 6.0,
        (Scenario::UmaAv, true) if h > 22.5 && h <= 300.0 => 4.64 * (-0.0066 * h).exp(),
        (Scenario::UmaAv, false) if h > 22.5 && h <= 100.0 => 6.0,
        (Scenario::UmiAv, true) if h > 22.5 && h <= 300.0 => (5.0 * (-0.01 * h).exp()).max(2.0),
        (Scenario::UmiAv, false) if h > 22.5 && h <= 300.0 => 8.0,
        _ => {
            return Err(OutOfRange {
                what: "h_UT for Table B-3",
                value: h,
            })
        }
    };
    Ok(v)
}

/// Polarisation of the ground reflection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Polarisation {
    /// Electric field in the plane of incidence.
    Vertical,
    /// Electric field parallel to the ground.
    Horizontal,
}

/// The ground's electrical constants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    /// Relative permittivity.
    pub eps_r: f64,
    /// Conductivity in S/m.
    pub sigma_s_per_m: f64,
}

fn cmul(a: Sample, b: Sample) -> Sample {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn cdiv(a: Sample, b: Sample) -> Sample {
    let n = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / n, (a.1 * b.0 - a.0 * b.1) / n)
}

/// The principal square root (non-negative real part).
fn csqrt(a: Sample) -> Sample {
    let r = a.0.hypot(a.1);
    let re = ((r + a.0) / 2.0).max(0.0).sqrt();
    let im = ((r - a.0) / 2.0).max(0.0).sqrt();
    (re, if a.1 < 0.0 { -im } else { im })
}

/// The Fresnel reflection coefficient of a flat ground at grazing angle `psi_rad` (Goldsmith
/// §2.4): Γ_h = (sin ψ − Z)/(sin ψ + Z), Γ_v = (ε sin ψ − Z)/(ε sin ψ + Z), Z = √(ε − cos²ψ),
/// ε = ε_r − jσ/(2π f ε_0) the complex relative permittivity. Caller's preconditions:
/// `fc_hz` > 0, 0 ≤ `psi_rad` ≤ π/2, ε_r ≥ 1, σ ≥ 0 (otherwise the result may be NaN).
pub fn reflection_coefficient(g: Ground, p: Polarisation, fc_hz: f64, psi_rad: f64) -> Sample {
    const EPS0: f64 = 8.854_187_812_8e-12;
    let eps = (g.eps_r, -g.sigma_s_per_m / (2.0 * PI * fc_hz * EPS0));
    let (s, c) = psi_rad.sin_cos();
    let z = csqrt((eps.0 - c * c, eps.1));
    let a = match p {
        Polarisation::Horizontal => (s, 0.0),
        Polarisation::Vertical => (eps.0 * s, eps.1 * s),
    };
    cdiv((a.0 - z.0, a.1 - z.1), (a.0 + z.0, a.1 + z.1))
}

/// The flat-earth two-ray geometry of one position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoRay {
    /// Path length of the ground-reflected ray minus the direct one, over c, in seconds.
    pub excess_delay_s: f64,
    /// The reflected ray relative to the direct one: (d_3D / r) · Γ · e^(−j2π f Δτ).
    pub reflected: Sample,
}

/// Speed of light used throughout (TR 38.901's 3·10⁸ m/s).
pub const C_MPS: f64 = 3.0e8;

/// The two rays between a ground antenna at `h_g_m` and the drone at `h_d_m`, `d_2d_m` apart.
/// Caller's preconditions: `d_2d_m` > 0, heights ≥ 0, `fc_hz` > 0, the ground as for
/// [`reflection_coefficient`] (otherwise the result may be NaN).
pub fn two_ray(
    h_g_m: f64,
    h_d_m: f64,
    d_2d_m: f64,
    fc_hz: f64,
    g: Ground,
    p: Polarisation,
) -> TwoRay {
    let d = d_2d_m;
    let direct = (d * d + (h_d_m - h_g_m).powi(2)).sqrt();
    let r = (d * d + (h_d_m + h_g_m).powi(2)).sqrt();
    let excess_delay_s = (r - direct) / C_MPS;
    let gamma = reflection_coefficient(g, p, fc_hz, ((h_d_m + h_g_m) / d).atan());
    let ph = -2.0 * PI * fc_hz * excess_delay_s;
    let rot = cmul(gamma, (ph.cos(), ph.sin()));
    let a = direct / r;
    TwoRay {
        excess_delay_s,
        reflected: (a * rot.0, a * rot.1),
    }
}

/// The Earth's radius for radio paths in the standard atmosphere, 4/3 of 6371 km, whose bending of
/// the rays it stands for (ITU-R P.834).
pub const EARTH_4_3_M: f64 = 4.0 / 3.0 * 6.371e6;

/// The direct path between two heights an arc `phi` (radians) apart over a sphere of radius `a`;
/// written so that the radius never cancels.
fn chord(a: f64, h1: f64, h2: f64, phi: f64) -> f64 {
    ((h2 - h1).powi(2) + 4.0 * (a + h1) * (a + h2) * (phi / 2.0).sin().powi(2)).sqrt()
}

/// [`two_ray`] over a sphere of radius `radius_m` ([`EARTH_4_3_M`]), the heights above it and
/// `d_2d_m` along it. The reflection point is where the two rays meet the ground at the same
/// angle. The convex ground also spreads the reflected ray: its amplitude carries the divergence
/// factor of a convex spherical mirror, 1/√((1 + q/sin ψ)(1 + q·sin ψ)), q = 2·r₁·r₂/(a(r₁ + r₂)).
/// Refuses heights, a distance or a radius that are not positive and finite, and a drone beyond
/// the horizon, where no ray is reflected. Preconditions on the rest as for [`two_ray`].
pub fn two_ray_curved(
    h_g_m: f64,
    h_d_m: f64,
    d_2d_m: f64,
    fc_hz: f64,
    g: Ground,
    p: Polarisation,
    radius_m: f64,
) -> Result<TwoRay, OutOfRange> {
    for (what, value) in [
        ("ground antenna height", h_g_m),
        ("drone height", h_d_m),
        ("horizontal distance", d_2d_m),
        ("Earth radius", radius_m),
    ] {
        if !(value.is_finite() && value > 0.0) {
            return Err(OutOfRange { what, value });
        }
    }
    let a = radius_m;
    let phi = d_2d_m / a;
    // A leg from height h to the ground an arc x away: its length, and the sine of its angle there.
    let leg = |h: f64, x: f64| {
        let r = chord(a, h, 0.0, x);
        (r, (h - 2.0 * (a + h) * (x / 2.0).sin().powi(2)) / r)
    };
    // The angle falls along a leg, so the two legs' angles cross once.
    let (mut lo, mut hi) = (0.0, phi);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if leg(h_g_m, mid).1 > leg(h_d_m, phi - mid).1 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let x = 0.5 * (lo + hi);
    let ((r1, sin_psi), (r2, _)) = (leg(h_g_m, x), leg(h_d_m, phi - x));
    if sin_psi <= 0.0 {
        return Err(OutOfRange {
            what: "distance beyond the horizon",
            value: d_2d_m,
        });
    }
    let direct = chord(a, h_g_m, h_d_m, phi);
    let r = r1 + r2;
    let excess_delay_s = (r - direct) / C_MPS;
    let q = 2.0 * r1 * r2 / (a * r);
    let divergence = 1.0 / ((1.0 + q / sin_psi) * (1.0 + q * sin_psi)).sqrt();
    let gamma = reflection_coefficient(g, p, fc_hz, sin_psi.asin());
    let ph = -2.0 * PI * fc_hz * excess_delay_s;
    let rot = cmul(gamma, (ph.cos(), ph.sin()));
    let k = divergence * direct / r;
    Ok(TwoRay {
        excess_delay_s,
        reflected: (k * rot.0, k * rot.1),
    })
}

/// A straight flight at constant velocity, relative to the ground antenna: at t = 0 the drone
/// is `d_2d_m` away horizontally at height `h_d_m`, and moves `v_radial_mps` away from the
/// antenna (negative: towards it) and `v_vertical_mps` up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    /// Horizontal distance at t = 0, m.
    pub d_2d_m: f64,
    /// Drone height at t = 0, m.
    pub h_d_m: f64,
    /// Horizontal speed away from the ground antenna, m/s.
    pub v_radial_mps: f64,
    /// Vertical speed, m/s.
    pub v_vertical_mps: f64,
}

/// The line of sight along a flight (the G0 of 2026-12-14: the two rays summed into the first
/// tap's line of sight at each position), one gain per sample at `fs_hz`:
/// g(t) = (d(0)/d(t)) · e^(−j2π f (d(t) − d(0))/c) · (1 + ρ(t)), with d the direct path and ρ
/// [`two_ray`]'s reflected ray at the position of time t. Normalised to the direct ray at
/// t = 0 (the large-scale loss of the start is [`path_loss_db`]'s); its phase rate is the
/// Doppler shift of the velocity on the line of sight. For [`crate::channel::Multipath::with_los`].
/// Refuses a carrier, sample rate or ground antenna height that is not positive and finite,
/// and a flight whose horizontal distance or height leaves (0, ∞) or whose height falls under
/// the ground antenna's during the `len` samples. With `earth_m` the ground is a sphere of that
/// radius ([`two_ray_curved`], refusals included); `None` is the flat Earth, good within 1 km.
#[allow(clippy::too_many_arguments)] // the link's geometry, its carrier, its ground, the sampling
pub fn flight_los_gains(
    f: Flight,
    h_g_m: f64,
    fc_hz: f64,
    g: Ground,
    p: Polarisation,
    len: usize,
    fs_hz: f64,
    earth_m: Option<f64>,
) -> Result<Vec<Sample>, OutOfRange> {
    for (what, v) in [
        ("carrier", fc_hz),
        ("sample rate", fs_hz),
        ("ground antenna height", h_g_m),
    ] {
        if !(v.is_finite() && v > 0.0) {
            return Err(OutOfRange { what, value: v });
        }
    }
    let end = len.saturating_sub(1) as f64 / fs_hz;
    for (what, x0, v) in [
        ("horizontal distance", f.d_2d_m, f.v_radial_mps),
        ("drone height", f.h_d_m - h_g_m, f.v_vertical_mps),
    ] {
        // Both ends inside, so the straight line is (the motion is linear).
        let x1 = x0 + v * end;
        if !(x0.is_finite() && v.is_finite() && x0 > 0.0 && x1 > 0.0) {
            return Err(OutOfRange {
                what,
                value: x0.min(x1),
            });
        }
    }
    let direct = |d: f64, h: f64| match earth_m {
        Some(a) => chord(a, h_g_m, h, d / a),
        None => (d * d + (h - h_g_m).powi(2)).sqrt(),
    };
    let r0 = direct(f.d_2d_m, f.h_d_m);
    (0..len)
        .map(|n| {
            let t = n as f64 / fs_hz;
            let (d, h) = (
                f.d_2d_m + f.v_radial_mps * t,
                f.h_d_m + f.v_vertical_mps * t,
            );
            let r = direct(d, h);
            let rho = match earth_m {
                Some(a) => two_ray_curved(h_g_m, h, d, fc_hz, g, p, a)?.reflected,
                None => two_ray(h_g_m, h, d, fc_hz, g, p).reflected,
            };
            let ph = -2.0 * PI * fc_hz * (r - r0) / C_MPS;
            let a = r0 / r;
            Ok(cmul((a * ph.cos(), a * ph.sin()), (1.0 + rho.0, rho.1)))
        })
        .collect()
}

/// Power of the two rays together relative to the direct ray alone, in dB: |1 + reflected|².
pub fn two_ray_gain_db(t: &TwoRay) -> f64 {
    let (re, im) = (1.0 + t.reflected.0, t.reflected.1);
    10.0 * (re * re + im * im).log10()
}

/// The fast-fading taps with the reference's K and delay spread (TR 36.777 B.1.1, Tables
/// B.1.1-1 and B.1.1-2; RMa-AV and UMa-AV: K 20 dB and 10 ns LOS, 10 dB and 30 ns NLOS), as
/// [`taps_with`]. Refuses UMi-AV, for which the reference gives neither.
pub fn taps(s: Scenario, los: bool, los_doppler_hz: f64) -> Result<Vec<Tap>, OutOfRange> {
    if s == Scenario::UmiAv {
        return Err(OutOfRange {
            what: "fast fading for UMi-AV (not in B.1.1)",
            value: 0.0,
        });
    }
    let (k_db, ds_s) = if los { (20.0, 10e-9) } else { (10.0, 30e-9) };
    taps_with(k_db, ds_s, los_doppler_hz)
}

/// Two taps with a given K (dB) and rms delay spread (s): a simplification of TR 36.777 B.1.1,
/// which scales CDL-D to these targets. The line of sight alone on the first tap at delay 0
/// (K infinite, with its Doppler), the scattered power on a Rayleigh tap at τ = DS/√(p0·p1),
/// which gives the delay spread; unit total power. K is a parameter so that a K(θ) can replace
/// the reference's constant (G0 of 2026-12-14, open). Refuses a K or a spread that is not a
/// finite number, a negative spread, and a Doppler that is not finite.
pub fn taps_with(k_db: f64, ds_s: f64, los_doppler_hz: f64) -> Result<Vec<Tap>, OutOfRange> {
    if !k_db.is_finite() {
        return Err(OutOfRange {
            what: "K",
            value: k_db,
        });
    }
    if !ds_s.is_finite() || ds_s < 0.0 {
        return Err(OutOfRange {
            what: "delay spread",
            value: ds_s,
        });
    }
    if !los_doppler_hz.is_finite() {
        return Err(OutOfRange {
            what: "Doppler",
            value: los_doppler_hz,
        });
    }
    let k = 10f64.powf(k_db / 10.0);
    let p0 = k / (k + 1.0);
    let p1 = 1.0 / (k + 1.0);
    Ok(vec![
        Tap {
            delay_s: 0.0,
            power: p0,
            k_factor: f64::INFINITY,
            los_doppler_hz,
        },
        Tap {
            delay_s: ds_s / (p0 * p1).sqrt(),
            power: p1,
            k_factor: 0.0,
            los_doppler_hz: 0.0,
        },
    ])
}
