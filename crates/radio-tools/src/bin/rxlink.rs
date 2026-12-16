//! `rxlink` — packet error rate of the receivers over N chains on T transceivers (R0-17): the
//! loss of the integer data path with the default words against the float receiver, and the
//! diversity gain, through static TGn channels. A measurement for `docs/gates/rx_ofdm.md`;
//! multi-threaded.
//!
//! Usage: `cargo run -q --release -p radio-tools --bin rxlink -- [frames per point] [S bits]
//! [float]`
//!
//! `S bits`: the tracker's constants over T > 1 with the pair sums cut to that many bits
//! (`FixedOfdmConfig::link_s_bits`, R0-17 gate 3b's G2); absent, not cut. `float`: every
//! factor to that many bits by its own shift (`link_float`).
//!
//! Each frame: 1000 octets, one clock offset for the link (uniform in ±40 ppm: the chains
//! share the reference clock, ADR 0009 as decided 2026-12-14), each chain its own static TGn D
//! channel and noise at the stated SNR (per chain, against the frame's power), each
//! transceiver its own phase (a random start, wandering 0.002 rad a sample). The carrier
//! offset is taken out before (as the front does; not modelled here) and the FFT window's
//! place is known (the front over N chains is not built yet): this measures the data path.
//! One gain for the link puts the chains' mean power at −12 dBFS of the 12-bit ADC; the float
//! and the integer receiver decode the same samples, each tracker started from the clock
//! offset. The SNR is per chain: N chains collect N times the energy, so the gain over one
//! chain is the array's 10·log₁₀N plus what diversity takes out of the fading. The loss is
//! the data path's alone: the front's (rotator, DC removal, acquisition) is not in it.

use std::process::ExitCode;
use std::sync::OnceLock;

use radio_phy::channel::{awgn, mean_power, resample, tgn_taps, Doppler, Multipath, Rng, TgnModel};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front_fixed::IQ;
use radio_phy::rx_ofdm::{decode_ppdu_transceivers, RxOfdmConfig, Tracking};
use radio_phy::rx_ofdm_fixed::{decode_ppdu_link, to_fixed, FixedOfdmConfig, FixedTracking};

type C = (f64, f64);

const FS: f64 = 20e6;
/// The 12-bit ADC's full scale. The samples go to the integer receiver as the ADC gives them,
/// in its 13-bit input word with one bit to spare (`in_bits` 13, `in_shift` 1), as the
/// hand-off of ADR 0008 does; the float receiver gets the same integers.
const FULL: f64 = 2048.0;

/// The cut of the tracker's link constants (the second argument).
static S_BITS: OnceLock<Option<u32>> = OnceLock::new();
/// `link_float` (the third argument `float`).
static FLOAT: OnceLock<bool> = OnceLock::new();

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

fn par<T: Send>(f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let n = threads();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..n)
            .map(|i| {
                s.spawn({
                    let f = &f;
                    move || f(i)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    })
}

/// SplitMix64's output function (as `rxper`): a frame's seed from the point's and its number.
fn mix(a: u64, b: u64) -> u64 {
    let mut z = a
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(b)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn frame(psdu: &[u8], rate: Rate) -> Vec<C> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    build_ppdu(psdu, rate, 0x5d, &cfg)
        .map(|f| {
            f.iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the float and the integer receiver return frame `number`'s PSDU.
fn one(rate: Rate, groups: &[usize], snr: f64, seed: u64, number: u64) -> (bool, bool) {
    let mut rng = Rng::new(mix(seed, number));
    let psdu: Vec<u8> = (0..1000).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    let f = frame(&psdu, rate);
    let power = mean_power(&f);
    let mut x = f.clone();
    x.extend(vec![(0.0, 0.0); 200]);
    let ppm = (rng.uniform() * 2.0 - 1.0) * 40.0;
    let x = resample(&x, ppm);
    let n_tx = groups.iter().max().map_or(1, |m| m + 1);
    let walks: Vec<(f64, u64)> = (0..n_tx)
        .map(|_| (std::f64::consts::TAU * rng.uniform(), rng.next_u64()))
        .collect();
    let ys: Vec<Vec<C>> = groups
        .iter()
        .map(|&t| {
            let y = Multipath::new(
                tgn_taps(TgnModel::D, false),
                Doppler::Static,
                1,
                FS,
                &mut rng,
            )
            .apply(&x);
            let (start, s) = walks[t];
            let mut walk = Rng::new(s);
            let mut a = start;
            let y: Vec<C> = y
                .iter()
                .map(|v| {
                    a += 0.002 * walk.gaussian();
                    (v.0 * a.cos() - v.1 * a.sin(), v.0 * a.sin() + v.1 * a.cos())
                })
                .collect();
            awgn(&y, snr, power, &mut rng)
        })
        .collect();
    // One gain for the link: the chains' mean power over the frame at −12 dBFS.
    let span = f.len().min(ys[0].len());
    let mean = ys.iter().map(|y| mean_power(&y[..span])).sum::<f64>() / ys.len() as f64;
    let k = (10f64.powf(-1.2) / mean).sqrt();
    let zs: Vec<Vec<IQ>> = ys
        .iter()
        .map(|y| {
            let s: Vec<C> = y.iter().map(|v| (v.0 * k, v.1 * k)).collect();
            to_fixed(&s, FULL, 12)
        })
        .collect();
    // The float receiver on the same quantised samples.
    let yq: Vec<Vec<C>> = zs
        .iter()
        .map(|z| z.iter().map(|v| (v.0 as f64, v.1 as f64)).collect())
        .collect();
    let yr: Vec<&[C]> = yq.iter().map(|y| y.as_slice()).collect();
    let zr: Vec<&[IQ]> = zs.iter().map(|z| z.as_slice()).collect();
    // T1's window: 160 + 32 samples after the frame's start, 4 back into the guard.
    let fft_start = 160 + 32 - 4;
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig {
        link_s_bits: S_BITS.get().copied().flatten(),
        link_float: FLOAT.get().copied().unwrap_or(false),
        ..FixedOfdmConfig::default()
    };
    let fl = decode_ppdu_transceivers(
        &yr,
        groups,
        fft_start,
        &cfg,
        Tracking::from_clock_offset(ppm),
    )
    .is_ok_and(|d| d.psdu == psdu);
    let it = decode_ppdu_link(
        &zr,
        groups,
        fft_start,
        &cfg,
        &fx,
        FixedTracking::from_clock_offset(ppm, &fx),
    )
    .is_ok_and(|d| d.psdu == psdu);
    (fl, it)
}

/// PER of the float and the integer receiver at one point.
fn per(rate: Rate, groups: &[usize], snr: f64, frames: usize, seed: u64) -> (f64, f64) {
    let n = threads();
    let r = par(|t| {
        let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
        for k in (t..frames).step_by(n) {
            let (fl, it) = one(rate, groups, snr, seed, k as u64);
            a += usize::from(!fl);
            b += usize::from(!it);
            c += 1;
        }
        (a, b, c)
    });
    // Over the frames actually run: a thread that panicked must not lower the PER.
    let (a, b, c) = r
        .iter()
        .fold((0, 0, 0), |s, v| (s.0 + v.0, s.1 + v.1, s.2 + v.2));
    if c != frames {
        eprintln!("rxlink: {c} of {frames} frames run");
    }
    let c = c.max(1) as f64;
    (a as f64 / c, b as f64 / c)
}

/// SNR at 10 % PER, interpolated in log PER.
fn crossing(points: &[(f64, f64)]) -> Option<f64> {
    points.windows(2).find_map(|w| {
        let ((s0, p0), (s1, p1)) = (w[0], w[1]);
        (p0 > 0.1 && p1 <= 0.1).then(|| {
            let (l0, l1) = (p0.log10(), p1.max(1e-4).log10());
            s0 + (s1 - s0) * (l0 + 1.0) / (l0 - l1)
        })
    })
}

fn main() -> ExitCode {
    let frames: usize = match std::env::args().nth(1).map(|s| s.parse()) {
        None => 400,
        Some(Ok(n)) if n > 0 => n,
        _ => {
            eprintln!("usage: rxlink [frames per point] [S bits]");
            return ExitCode::FAILURE;
        }
    };
    let s_bits = match std::env::args().nth(2).map(|s| s.parse::<u32>()) {
        None => None,
        Some(Ok(b)) if (8..=40).contains(&b) => Some(b),
        _ => {
            eprintln!("usage: rxlink [frames per point] [S bits, 8 to 40]");
            return ExitCode::FAILURE;
        }
    };
    let _ = S_BITS.set(s_bits);
    let float = match std::env::args().nth(3).as_deref() {
        None => false,
        Some("float") => true,
        Some(_) => {
            eprintln!("usage: rxlink [frames per point] [S bits, 8 to 40] [float]");
            return ExitCode::FAILURE;
        }
    };
    let _ = FLOAT.set(float);
    let links: [(&str, &[usize]); 5] = [
        ("1 chain", &[0]),
        ("2 on 1", &[0, 0]),
        ("2 on 2", &[0, 1]),
        ("4 on 2", &[0, 0, 1, 1]),
        ("8 on 4", &[0, 0, 1, 1, 2, 2, 3, 3]),
    ];
    // Where each rate's single-chain curve starts falling in TGn D, and how far each doubling
    // of the chains moves it (from a 20-frame survey).
    let rates = [
        (Rate::R6, 3.0, 3.0),
        (Rate::R24, 13.5, 4.5),
        (Rate::R54, 23.5, 5.0),
    ];
    println!(
        "# rxlink: PER of 1000-octet frames, {frames} frames a point, static TGn D per chain, ±40 ppm, the window known; float / integer (default words, link constants' S cut: {s_bits:?}, every factor: {float})"
    );
    for (ri, (rate, top, step)) in rates.into_iter().enumerate() {
        println!("\n## {} Mb/s", rate.mbps());
        for (li, (name, groups)) in links.iter().enumerate() {
            let start = top - step * (groups.len() as f64).log2() - 1.5;
            let (mut cf, mut ci) = (Vec::new(), Vec::new());
            let mut line = format!("{name:>8}:");
            for k in 0..14 {
                let snr = start + 1.5 * k as f64;
                let (pf, pi) = per(
                    rate,
                    groups,
                    snr,
                    frames,
                    (ri * 1000 + li * 100 + k) as u64 + 1,
                );
                cf.push((snr, pf));
                ci.push((snr, pi));
                line += &format!("  {snr:>5.1} {pf:.3}/{pi:.3}");
                if pf == 0.0 && pi == 0.0 {
                    break;
                }
            }
            println!("{line}");
            match (crossing(&cf), crossing(&ci)) {
                (Some(a), Some(b)) => println!(
                    "#   10 % PER: float {a:.2} dB, integer {b:.2} dB, loss {:+.2} dB",
                    b - a
                ),
                (a, b) => println!("#   10 % PER: float {a:?}, integer {b:?} (not crossed)"),
            }
        }
    }
    ExitCode::SUCCESS
}
