//! `lowrate`: e022 item 7 (R0-15, ADR 0009 "modes below QPSK 1/2"; the founder, 2026-12-15:
//! measure now). A mode 15 to 17 dB below QPSK 1/2 built from 802.11a's 6 Mb/s PPDU sent R
//! times back to back; the receiver finds the train, estimates the CFO from it, sums the R
//! copies coherently and decodes the sum with the model's float receiver.
//!
//! Three receivers (float, measurements, not designs):
//! - `train`, the one measured: detection by the lag-P autocorrelation over the whole train
//!   (|Σ y[j]·y*[j+P]| over Σ |y|², P the PPDU's length, slid in O(1) a step), threshold for a
//!   false alarm of 1e-3 per search window from noise alone; the CFO from its phase, ambiguous by
//!   1/(P·Ts); for each alias inside ±27.5 kHz the copies summed coherently at every candidate
//!   start and the whole LTF's |xcorr|² taken on the sum; the start refined, the lag-P phase
//!   taken again from it, and the alias chosen by the whole known preamble (STF and LTF) on the
//!   summed copy (a whole alias step turns each copy by one full turn, so only the copy's own
//!   preamble tells aliases apart); then the copies summed and the sum decoded (`decode_ppdu`);
//! - `genie`: the true start and CFO, the copies summed and decoded: the combining alone;
//! - `sync`: per-copy lag-16 detection and a three-step CFO; kept for the record, it has a PER
//!   floor that grows with SNR in the Rician channel at R = 1 (its own timing, not the channel's:
//!   `genie` has none), so the R = 1 baselines are `genie`.
//!
//! Usage: lowrate per <rate 6|12> <R> <octets> <channel awgn|rice> <snr0> <snr1> <step>
//!          [frames] [sync|train|genie]
//!        lowrate detect <R> <octets> <snr> [trials] [sync|train]
//! SNR is per sample over 20 MHz, of the signal's mean power.

use std::f64::consts::PI;

use radio_phy::channel::{awgn, frequency_offset, mean_power, Doppler, Multipath, Rng, Tap};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_ofdm::{decode_ppdu, RxOfdmConfig};

type S = (f64, f64);
const FS: f64 = 20e6;
/// The window of candidate starts searched, in samples (before the train's true start
/// lie `LEAD` samples of noise).
const LEAD: usize = 800;
const SEARCH: usize = 1600;

fn cm(a: S, b: S) -> S {
    (a.0 * b.0 + a.1 * b.1, a.1 * b.0 - a.0 * b.1) // a · conj(b)
}

fn frame(rate: Rate, octets: usize, rng: &mut Rng) -> (Vec<u8>, Vec<S>) {
    let psdu: Vec<u8> = (0..octets).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let seed = 1 + (rng.next_u64() % 127) as u8;
    let f = build_ppdu(&psdu, rate, seed, &cfg)
        .unwrap_or_default()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect();
    (psdu, f)
}

/// The received train: LEAD samples of noise, R copies, LEAD of noise; CFO uniform in
/// ±25 kHz (±2 ppm at each end at 5.8 GHz); `rice`: a Rician tap (K 10 dB) and a second at
/// 50 ns, Bell Doppler of 240 Hz (30 m/s at 2.4 GHz) on the scattered part.
fn received(f: &[S], r: usize, snr: f64, rice: bool, rng: &mut Rng) -> (Vec<S>, f64) {
    let p = mean_power(f);
    let mut x = vec![(0.0, 0.0); LEAD];
    for _ in 0..r {
        x.extend_from_slice(f);
    }
    x.extend(vec![(0.0, 0.0); LEAD]);
    let x = if rice {
        let k = 10.0;
        let taps = vec![
            Tap {
                delay_s: 0.0,
                power: 0.9,
                k_factor: k,
                los_doppler_hz: 0.0,
            },
            Tap {
                delay_s: 50e-9,
                power: 0.1,
                k_factor: 0.0,
                los_doppler_hz: 0.0,
            },
        ];
        let m = Multipath::new(taps, Doppler::Bell { fd_hz: 240.0 }, x.len(), FS, rng);
        let mut y = m.apply(&x);
        y.truncate(x.len());
        y
    } else {
        x
    };
    let cfo = (rng.uniform() * 2.0 - 1.0) * 25e3;
    let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
    (awgn(&x, snr, p, rng), cfo)
}

/// The detection metric at candidate start n: Σ_copies |Σ_{m<144} y[n+kP+m]·y*[n+kP+m+16]|
/// over Σ energy.
fn metric(y: &[S], n: usize, p: usize, r: usize) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for k in 0..r {
        let b = n + k * p;
        let mut c = (0.0, 0.0);
        for m in 0..144 {
            let a = y[b + m];
            let d = y[b + m + 16];
            let t = cm(a, d);
            c.0 += t.0;
            c.1 += t.1;
            den += a.0 * a.0 + a.1 * a.1;
        }
        num += c.0.hypot(c.1);
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

fn peak(y: &[S], p: usize, r: usize) -> (usize, f64) {
    let mut best = (0, f64::MIN);
    for n in 0..SEARCH {
        let v = metric(y, n, p, r);
        if v > best.1 {
            best = (n, v);
        }
    }
    best
}

fn rotate(y: &[S], hz: f64) -> Vec<S> {
    y.iter()
        .enumerate()
        .map(|(n, s)| {
            let ph = -2.0 * PI * hz * n as f64 / FS;
            let (sn, cs) = ph.sin_cos();
            (s.0 * cs - s.1 * sn, s.0 * sn + s.1 * cs)
        })
        .collect()
}

/// Σ over copies of Σ_m y[b+m]·y*[b+m+lag], m in 0..len.
fn lagsum(y: &[S], start: usize, p: usize, r: usize, off: usize, len: usize, lag: usize) -> S {
    let mut c = (0.0, 0.0);
    for k in 0..r {
        let b = start + k * p + off;
        for m in 0..len {
            if let (Some(&a), Some(&d)) = (y.get(b + m), y.get(b + m + lag)) {
                let t = cm(a, d);
                c.0 += t.0;
                c.1 += t.1;
            }
        }
    }
    c
}

/// The synchronised receiver: (start, CFO) or None when nothing is detected.
fn sync(y: &[S], p: usize, r: usize, threshold: f64, ltf_ref: &[S]) -> Option<(usize, f64)> {
    let (n0, v) = peak(y, p, r);
    if v < threshold {
        return None;
    }
    // Lag 16 over the STFs (from the coarse start, 144 samples a copy).
    let c16 = lagsum(y, n0, p, r, 0, 144, 16);
    let f1 = -c16.1.atan2(c16.0) * FS / (2.0 * PI * 16.0);
    let y1 = rotate(y, f1);
    // Fine timing on the whole LTF (its guard and both symbols, 160 samples from offset 160:
    // one peak, where a single symbol also peaks 64 samples on), the |xcorr|² summed over
    // the copies, in ±48 samples of the coarse start.
    let mut best = (n0, f64::MIN);
    for d in 0..97usize {
        let Some(n) = (n0 + d).checked_sub(48) else {
            continue;
        };
        let mut e = 0.0;
        for k in 0..r {
            let b = n + k * p + 160;
            let mut c = (0.0, 0.0);
            for (m, &l) in ltf_ref.iter().enumerate() {
                if let Some(&a) = y1.get(b + m) {
                    let t = cm(a, l);
                    c.0 += t.0;
                    c.1 += t.1;
                }
            }
            e += c.0 * c.0 + c.1 * c.1;
        }
        if e > best.1 {
            best = (n, e);
        }
    }
    let n = best.0;
    // Lag 64 over the LTFs' two symbols (from 192), then lag P between copies.
    let c64 = lagsum(&y1, n, p, r, 192, 64, 64);
    let f2 = f1 - c64.1.atan2(c64.0) * FS / (2.0 * PI * 64.0);
    let y2 = rotate(y, f2);
    if r > 1 {
        let cp = lagsum(&y2, n, p, r - 1, 0, p, p);
        let f3 = f2 - cp.1.atan2(cp.0) * FS / (2.0 * PI * p as f64);
        return Some((n, f3));
    }
    Some((n, f2))
}

/// The lag-P detector over the whole train: |Σ_{j=n}^{n+L−1} y[j]·y*[j+P]| / Σ |y[j]|², L =
/// P·(R − 1), slid over the search window in O(1) a step. Its peak is at the train's start.
fn lagp_peak(y: &[S], p: usize, r: usize) -> (usize, f64, S) {
    let l = p * (r - 1);
    let (mut c, mut e) = ((0.0, 0.0), 0.0);
    for j in 0..l {
        let t = cm(y[j], y[j + p]);
        c.0 += t.0;
        c.1 += t.1;
        e += y[j].0 * y[j].0 + y[j].1 * y[j].1;
    }
    let mut best = (0, f64::MIN, (0.0, 0.0));
    for n in 0..SEARCH {
        let v = if e > 0.0 { c.0.hypot(c.1) / e } else { 0.0 };
        if v > best.1 {
            best = (n, v, c);
        }
        let (a, b) = (y[n], y[n + l]);
        let ta = cm(a, y[n + p]);
        let tb = cm(b, y[n + l + p]);
        c.0 += tb.0 - ta.0;
        c.1 += tb.1 - ta.1;
        e += b.0 * b.0 + b.1 * b.1 - a.0 * a.0 - a.1 * a.1;
    }
    best
}

/// The train receiver: detection by [`lagp_peak`]; the CFO from the lag-P phase at its peak,
/// ambiguous by 1/(P·Ts); for each alias inside ±27.5 kHz the copies summed coherently at
/// every candidate start (S[m] = Σ_k y[m + kP], after the alias's rotation), and the whole
/// LTF's |xcorr|² on that sum over the full search window; the best (alias, start) wins.
fn sync2(
    y: &[S],
    p: usize,
    r: usize,
    threshold: f64,
    ltf_ref: &[S],
    pre_ref: &[S],
) -> Option<(usize, f64)> {
    let (_, v, c) = lagp_peak(y, p, r);
    if v < threshold {
        return None;
    }
    let fp = -c.1.atan2(c.0) * FS / (2.0 * PI * p as f64);
    let step = FS / p as f64;
    let span = SEARCH + 320;
    let mut best = (0usize, 0.0, f64::MIN);
    let kmax = (27.5e3 / step).ceil() as i32 + 1;
    for k in -kmax..=kmax {
        let f = fp + f64::from(k) * step;
        if f.abs() > 27.5e3 {
            continue;
        }
        let yr = rotate(y, f);
        let mut sum = vec![(0.0, 0.0); span];
        for kk in 0..r {
            for (m, v) in sum.iter_mut().enumerate() {
                if let Some(&a) = yr.get(m + kk * p) {
                    v.0 += a.0;
                    v.1 += a.1;
                }
            }
        }
        for n in 0..SEARCH {
            let mut c = (0.0, 0.0);
            for (m, &l) in ltf_ref.iter().enumerate() {
                let t = cm(sum[n + 160 + m], l);
                c.0 += t.0;
                c.1 += t.1;
            }
            let e = c.0 * c.0 + c.1 * c.1;
            if e > best.2 {
                best = (n, f, e);
            }
        }
    }
    // Refined: the lag-P phase over the copies from the found start (exact modulo 1/(P·Ts)).
    // A whole alias step turns every copy by one full turn, so the copies' sum is the same for
    // every alias up to a residual inside the copy; the alias is the one whose residual, removed
    // from the summed copy, best matches the whole known preamble (STF and LTF, 320 samples).
    let n = best.0;
    let cp = lagsum(y, n, p, r - 1, 0, p, p);
    let fr = -cp.1.atan2(cp.0) * FS / (2.0 * PI * p as f64);
    let sum = combine(y, n, fr, p, r);
    let mut pick = (0.0, f64::MIN);
    for k in -kmax..=kmax {
        let f = fr + f64::from(k) * step;
        if f.abs() > 27.5e3 {
            continue;
        }
        let d = f64::from(k) * step;
        let mut c = (0.0, 0.0);
        for (m, &q) in pre_ref.iter().enumerate() {
            let ph = -2.0 * PI * d * m as f64 / FS;
            let (sn, cs) = ph.sin_cos();
            let a = sum[m];
            let a = (a.0 * cs - a.1 * sn, a.0 * sn + a.1 * cs);
            let t = cm(a, q);
            c.0 += t.0;
            c.1 += t.1;
        }
        let e = c.0 * c.0 + c.1 * c.1;
        if e > pick.1 {
            pick = (f, e);
        }
    }
    Some((n, pick.0))
}

fn threshold2(p: usize, r: usize, pfa: f64, trials: usize, rng: &mut Rng) -> f64 {
    let mut peaks: Vec<f64> = (0..trials)
        .map(|_| {
            let z = vec![(0.0, 0.0); SEARCH + r * p + 200];
            let y = awgn(&z, 0.0, 1.0, rng);
            lagp_peak(&y, p, r).1
        })
        .collect();
    peaks.sort_by(f64::total_cmp);
    let i = ((1.0 - pfa) * trials as f64) as usize;
    peaks[i.min(trials - 1)]
}

fn combine(y: &[S], start: usize, cfo: f64, p: usize, r: usize) -> Vec<S> {
    let y = rotate(y, cfo);
    let mut s = vec![(0.0, 0.0); p];
    for k in 0..r {
        for (m, v) in s.iter_mut().enumerate() {
            if let Some(&a) = y.get(start + k * p + m) {
                v.0 += a.0;
                v.1 += a.1;
            }
        }
    }
    let g = 1.0 / r as f64;
    s.iter().map(|v| (v.0 * g, v.1 * g)).collect()
}

fn args() -> Vec<String> {
    std::env::args().collect()
}

fn num<T: std::str::FromStr>(a: &[String], i: usize, d: T) -> T {
    a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d)
}

/// The detection threshold for a false-alarm probability of `pfa` per search window, from
/// noise alone (the 1 − pfa quantile of the peak over `trials` windows).
fn threshold(p: usize, r: usize, pfa: f64, trials: usize, rng: &mut Rng) -> f64 {
    let mut peaks: Vec<f64> = (0..trials)
        .map(|_| {
            let z = vec![(0.0, 0.0); SEARCH + r * p + 200];
            let y = awgn(&z, 0.0, 1.0, rng);
            peak(&y, p, r).1
        })
        .collect();
    peaks.sort_by(f64::total_cmp);
    let i = ((1.0 - pfa) * trials as f64) as usize;
    peaks[i.min(trials - 1)]
}

fn ltf_reference() -> Vec<S> {
    // The LTF: samples 160..320 of any PPDU (GI2 and both symbols).
    let mut rng = Rng::new(1);
    let (_, f) = frame(Rate::R6, 1, &mut rng);
    let p = mean_power(&f).sqrt();
    f[160..320].iter().map(|s| (s.0 / p, s.1 / p)).collect()
}

fn preamble_reference() -> Vec<S> {
    // The STF and the LTF: samples 0..320 of any PPDU.
    let mut rng = Rng::new(1);
    let (_, f) = frame(Rate::R6, 1, &mut rng);
    let p = mean_power(&f).sqrt();
    f[..320].iter().map(|s| (s.0 / p, s.1 / p)).collect()
}

fn main() {
    let a = args();
    let mode = a.get(1).map(String::as_str).unwrap_or("");
    let cfg = RxOfdmConfig::default();
    let ltf = ltf_reference();
    let pre = preamble_reference();
    match mode {
        "per" => {
            let rate = if num(&a, 2, 6u32) == 12 { Rate::R12 } else { Rate::R6 };
            let r: usize = num(&a, 3, 1);
            let octets: usize = num(&a, 4, 32);
            let rice = a.get(5).map(String::as_str) == Some("rice");
            let (s0, s1, st): (f64, f64, f64) = (num(&a, 6, -10.0), num(&a, 7, 0.0), num(&a, 8, 1.0));
            let frames: usize = num(&a, 9, 400);
            let rx = a.get(10).map(String::as_str).unwrap_or("sync");
            let genie = rx == "genie";
            let train = rx == "train" && r > 1;
            let mut rng = Rng::new(0x7e57_0000 + r as u64);
            let (_, f0) = frame(rate, octets, &mut rng);
            let p = f0.len();
            let th = if genie {
                0.0
            } else if train {
                threshold2(p, r, 1e-3, 2000, &mut rng)
            } else {
                threshold(p, r, 1e-3, 2000, &mut rng)
            };
            println!(
                "# lowrate per: {:?} R {r} octets {octets} P {p} channel {} receiver {} threshold {th:.4} (Pfa 1e-3 a window)",
                rate,
                if rice { "rice K10 fd240" } else { "awgn" },
                if genie { "genie" } else if train { "train" } else { "sync" }
            );
            let mut snr = s0;
            while snr <= s1 + 1e-9 {
                let (mut err, mut miss) = (0, 0);
                for _ in 0..frames {
                    let (psdu, f) = frame(rate, octets, &mut rng);
                    let (y, cfo) = received(&f, r, snr, rice, &mut rng);
                    let s = if genie {
                        Some((LEAD, cfo))
                    } else if train {
                        sync2(&y, p, r, th, &ltf, &pre)
                    } else {
                        sync(&y, p, r, th, &ltf)
                    };
                    let ok = match s {
                        None => {
                            miss += 1;
                            false
                        }
                        Some((n, c)) => {
                            let sum = combine(&y, n, c, p, r);
                            matches!(decode_ppdu(&sum, 192, &cfg), Ok(d) if d.psdu == psdu)
                        }
                    };
                    err += usize::from(!ok);
                }
                println!(
                    "  SNR {snr:6.2} dB  PER {:.4}  errors {err:4}  missed {miss:4}  frames {frames}",
                    err as f64 / frames as f64
                );
                snr += st;
            }
        }
        "detect" => {
            let r: usize = num(&a, 2, 1);
            let octets: usize = num(&a, 3, 32);
            let snr: f64 = num(&a, 4, -10.0);
            let trials: usize = num(&a, 5, 400);
            let train = a.get(6).map(String::as_str) == Some("train") && r > 1;
            let mut rng = Rng::new(0xde7e_0000 + r as u64);
            let (_, f0) = frame(Rate::R6, octets, &mut rng);
            let p = f0.len();
            let th = if train { threshold2(p, r, 1e-3, 2000, &mut rng) } else { threshold(p, r, 1e-3, 2000, &mut rng) };
            let (mut hit, mut terr, mut ferr) = (0, Vec::new(), Vec::new());
            for _ in 0..trials {
                let (_, f) = frame(Rate::R6, octets, &mut rng);
                let (y, cfo) = received(&f, r, snr, false, &mut rng);
                let got = if train { sync2(&y, p, r, th, &ltf, &pre) } else { sync(&y, p, r, th, &ltf) };
                if let Some((n, c)) = got {
                    hit += 1;
                    terr.push(n as f64 - LEAD as f64);
                    ferr.push(c - cfo);
                }
            }
            let mut sorted: Vec<f64> = ferr.iter().map(|x| x.abs()).collect();
            sorted.sort_by(f64::total_cmp);
            let med = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let big = sorted.iter().filter(|&&x| x > 1e3).count();
            println!("  CFO |error| median {med:.1} Hz, > 1 kHz in {big}");
            let rms = |v: &[f64]| (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt();
            let exact = terr.iter().filter(|&&t| t == 0.0).count();
            println!(
                "detect R {r} SNR {snr} dB: Pd {:.3} ({hit}/{trials}); timing exact {exact}, rms {:.2} samples; CFO rms {:.1} Hz",
                hit as f64 / trials as f64,
                rms(&terr),
                rms(&ferr)
            );
        }
        _ => eprintln!("usage: lowrate per <6|12> <R> <octets> <awgn|rice> <snr0> <snr1> <step> [frames] [sync|train|genie] | lowrate detect <R> <octets> <snr> [trials] [sync|train]"),
    }
}
