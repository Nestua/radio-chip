//! `rxfront` — Monte-Carlo measurements behind the R0-08a detector choice
//! (`docs/gates/rx_front.md`). Multi-threaded; long runs go to the build server.
//!
//! Usage: `cargo run -q --release -p radio-tools --bin rxfront -- <command> [args]`
//! - `tail <million samples>`: detection events per sample on complex white noise, per
//!   detector, threshold and run length — the false-alarm law the thresholds are chosen from.
//! - `pd <frames per point>`: detection probability within 4 µs, acquisition rate and CFO RMS
//!   versus SNR, per detector, in AWGN and TGn B/D/E, CFO uniform in ±235 kHz.
//! - `robust <million samples>`: detections on noise plus a CW tone or DC offset at several
//!   levels relative to the noise, and on noise with AGC gain steps.
//! - `frames <per SNR>`: impaired 6 Mb/s frames as int16 IQ for the outside-receiver black box
//!   (`tools/ref/rx_front_openofdm.py`); `tests/g1_rx_front_openofdm.rs` rebuilds them from the
//!   same recipe and checks the hash.
//!
//! - `g2 <frames per case>`: G2 of the fixed-point model (R0-08b): one-at-a-time word-length
//!   sweep against the float model on paired ADC frames, with detector false alarms on noise.
//! - `g2joint <frames per case>`: the chosen widths and a generous set on many paired frames,
//!   listing every FFT-start disagreement.
//! - `tailfx <million>`: false alarms of the fixed detector on noise at five input levels.
//! - `latency <streams per kind>`: open question 13, the acquisition decision applied L samples
//!   after acceptance — differences from L = 0 on clean, CW-tone, AGC-step, two-packet and
//!   noise-only streams, float and fixed.
//!
//! - `agc <frames per case>`: the fixed receiver on packets whose start goes through an AGC
//!   settling transient (clipping, gain steps with phase jumps and DC changes inside the STF):
//!   acquisition, timing, and the error of the CFO handed on (output) and of the coarse and
//!   fine estimates.
//! - `tailbw <million>`: detector events and acquisitions of the fixed receiver on noise that
//!   went through a channel-select low-pass filter (band-limited noise is correlated at lag 16).
//! - `agcmodel <frames per point>`: the same, with the gain steps placed by the gain control
//!   model (`channel::FastAttackAgc`) instead of by hand: when the gain is still, where the
//!   packet's level ends, and what the fixed receiver makes of it.
//! - `agcdc <frames per point>`: packets through the gain control model with a DC offset per
//!   gain state, decoded by the float receiver, for what the DC blocker could do at a gain
//!   change (nothing, hold, rescale, restart) and for which samples the decoder is handed.
//! - `level <frames per point>`: float and fixed receiver on the same ADC samples against the
//!   packet's level in the ADC, at three SNRs.
//! - `calib <million>`: the threshold registers per analog-filter setting (Q23): `theta` and
//!   `theta_b` for the front's A ∨ B behind four channel filters, always on and slot-gated.
//!
//! The output goes into the gate journal / `docs/gates/reports/`; it is not a generated file.

use std::f64::consts::PI;
use std::process::ExitCode;

use radio_phy::channel::{
    add_tone, agc_transient, awgn, fractional_delay, frequency_offset, gain_step, mean_power,
    tgn_taps, AgcTrace, Doppler, FastAttackAgc, GainDc, GainState, Multipath, Rng, TgnModel,
};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::{
    acquire, acquisitions, autocorrelation_metric, backoff_samples, correct, detect, detections,
    detector_metric, front, matched_filter_metric, matched_filter_taps, short_training_period,
    DcBlocker, Detector, RxConfig, AUTOCORR_LEN, AUTOCORR_RUN, AUTOCORR_THRESHOLD, MATCHED_PERIODS,
    MATCHED_RUN,
};
use radio_phy::rx_front_fixed::{
    acquire_fixed, acquisitions_fixed, detections_fixed, detector_b_taps, detector_b_trace_fixed,
    to_adc, FixedRxConfig, RxFrontFixed, ADC_FULL_SCALE,
};
use radio_phy::rx_ofdm::{decode_ppdu, RxOfdmConfig};

type C = (f64, f64);

const FS: f64 = 20e6;

/// An impairment applied to a noise stream.
type Impairment = Box<dyn Fn(&[C]) -> Vec<C> + Sync>;
const DETECTORS: [Detector; 3] = [
    Detector::Autocorrelation,
    Detector::MatchedFilter,
    Detector::MatchedExact,
];
const T1: usize = 192;

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Runs `f(thread index)` on every core and collects the results.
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

fn noise(len: usize, rng: &mut Rng) -> Vec<C> {
    awgn(&vec![(0.0, 0.0); len], 0.0, 1.0, rng)
}

fn tail(million: usize) {
    let thetas: [&[f64]; 3] = [
        &[0.45, 0.475, 0.5, 0.525, 0.55, 0.575, 0.6],
        &[0.25, 0.275, 0.3, 0.325, 0.35, 0.375, 0.4],
        &[0.25, 0.275, 0.3, 0.325, 0.35, 0.375, 0.4],
    ];
    const RUNS: usize = 8;
    let per_thread = million.div_ceil(threads());
    println!("# rxfront tail: detection events per sample on complex white noise");
    println!(
        "# {} threads x {per_thread} M samples; columns: run length 1..{RUNS}",
        threads()
    );
    for (d, detector) in DETECTORS.iter().enumerate() {
        let cfg = RxConfig::new(FS).with_detector(*detector);
        let counts = par(|t| {
            let mut rng = Rng::new(0x7a11_0000 + (d * 1000 + t) as u64);
            let mut c = vec![[0u64; RUNS]; thetas[d].len()];
            let mut n = 0u64;
            for _ in 0..per_thread {
                let x = noise(1_000_000, &mut rng);
                let m = detector_metric(&front(&x, &cfg), &cfg);
                let valid = &m[200..];
                n += valid.len() as u64;
                for (i, th) in thetas[d].iter().enumerate() {
                    let mut run = 0usize;
                    for v in valid {
                        if v >= th {
                            run += 1;
                            for (r, cnt) in c[i].iter_mut().enumerate() {
                                if run.is_multiple_of(r + 1) {
                                    *cnt += 1;
                                }
                            }
                        } else {
                            run = 0;
                        }
                    }
                }
            }
            (c, n)
        });
        let n: u64 = counts.iter().map(|c| c.1).sum();
        println!("\n## {detector:?}: {n} samples");
        println!("# θ      events per sample for run length 1..{RUNS}");
        for (i, th) in thetas[d].iter().enumerate() {
            let line: Vec<String> = (0..RUNS)
                .map(|r| {
                    let k: u64 = counts.iter().map(|c| c.0[i][r]).sum();
                    format!("{:8.1e}", k as f64 / n as f64)
                })
                .collect();
            println!("  {th:.3} {}", line.join(" "));
        }
    }
}

fn preamble() -> Vec<C> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    build_ppdu(&[0x5a; 3], Rate::R6, 0x5d, &cfg)
        .map(|f| {
            f.iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
enum Channel {
    Awgn,
    Tgn(TgnModel),
}

fn pd(frames: usize) {
    let f = preamble();
    let snrs = [0.0, 2.0, 4.0, 6.0, 9.0, 12.0];
    let channels = [
        ("AWGN", Channel::Awgn),
        ("TGn B", Channel::Tgn(TgnModel::B)),
        ("TGn D", Channel::Tgn(TgnModel::D)),
        ("TGn E", Channel::Tgn(TgnModel::E)),
    ];
    let per_thread = frames.div_ceil(threads());
    println!(
        "# rxfront pd: {} frames per point, CFO uniform ±235 kHz, random start and",
        per_thread * threads()
    );
    println!("# fractional delay, static TGn realisation per frame (NLOS).");
    println!("# Pd = detected within 80 samples (4 µs) of the STF start; acq = acquired with");
    println!(
        "# the FFT window within ±2 samples of first path − back-off (AWGN) / acquired (TGn);"
    );
    println!("# CFO = RMS error of acquired frames in Hz.");
    for (cname, ch) in channels {
        println!("\n## {cname}");
        println!(
            "# detector          {}",
            snrs.iter()
                .map(|s| format!("{s:>5.0} dB: Pd    acq   CFO"))
                .collect::<Vec<_>>()
                .join(" |")
        );
        for detector in DETECTORS {
            let cfg = RxConfig::new(FS).with_detector(detector);
            let b = backoff_samples(&cfg) as f64;
            let mut cells = Vec::new();
            for (si, &snr) in snrs.iter().enumerate() {
                let res = par(|t| {
                    let mut rng = Rng::new(0x9d00_0000 + (si * 1000 + t) as u64);
                    let (mut det, mut acq, mut e2, mut na) = (0usize, 0usize, 0.0, 0usize);
                    for _ in 0..per_thread {
                        let lead = 200 + (rng.uniform() * 200.0) as usize;
                        let delay = rng.uniform();
                        let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                        let mut x = vec![(0.0, 0.0); lead];
                        x.extend_from_slice(&f);
                        x.extend(vec![(0.0, 0.0); 64]);
                        let x = match ch {
                            Channel::Awgn => fractional_delay(&x, delay),
                            Channel::Tgn(m) => {
                                Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                                    .apply(&x)
                            }
                        };
                        let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                        let x = awgn(&x, snr, mean_power(&f), &mut rng);
                        if let Some(d) = detect(&x, 0, &cfg) {
                            if d >= lead && d < lead + 80 {
                                det += 1;
                            }
                        }
                        if let Some(a) = acquire(&x, 0, &cfg) {
                            let first = (lead + T1) as f64
                                + if matches!(ch, Channel::Awgn) {
                                    delay
                                } else {
                                    0.0
                                };
                            let ok = match ch {
                                Channel::Awgn => (a.fft_start as f64 - (first - b)).abs() <= 2.0,
                                Channel::Tgn(_) => (a.fft_start as f64 - first).abs() <= 16.0,
                            };
                            if ok {
                                acq += 1;
                                e2 += (a.cfo_hz - cfo).powi(2);
                                na += 1;
                            }
                        }
                    }
                    (det, acq, e2, na)
                });
                let n = (per_thread * threads()) as f64;
                let det: usize = res.iter().map(|r| r.0).sum();
                let acq: usize = res.iter().map(|r| r.1).sum();
                let e2: f64 = res.iter().map(|r| r.2).sum();
                let na: usize = res.iter().map(|r| r.3).sum();
                let rms = if na > 0 {
                    (e2 / na as f64).sqrt()
                } else {
                    f64::NAN
                };
                cells.push(format!(
                    "{:>9.4} {:.4} {:5.0}",
                    det as f64 / n,
                    acq as f64 / n,
                    rms
                ));
            }
            println!("  {:<16} {}", format!("{detector:?}"), cells.join(" |"));
        }
    }
}

fn robust(million: usize) {
    let per_thread = million.div_ceil(threads()).max(1);
    let total = per_thread * threads();
    println!(
        "# rxfront robust: detection events in {total} M samples of unit noise plus an impairment"
    );
    let cases: Vec<(String, Impairment)> = {
        let mut v: Vec<(String, Impairment)> = Vec::new();
        for db in [-10.0, -3.0, 0.0, 3.0, 10.0, 20.0, 30.0] {
            v.push((
                format!("DC {db:+} dB"),
                Box::new(move |x: &[C]| add_tone(x, 10f64.powf(db / 10.0), 0.0, FS, 0.4)),
            ));
        }
        for f in [0.3e6, 1.25e6, 3.1e6] {
            for db in [-10.0, -3.0, 0.0, 3.0, 10.0, 20.0] {
                v.push((
                    format!("CW {:.2} MHz {db:+} dB", f / 1e6),
                    Box::new(move |x: &[C]| add_tone(x, 10f64.powf(db / 10.0), f, FS, 0.0)),
                ));
            }
        }
        for db in [10.0, 20.0, 30.0] {
            v.push((
                format!("gain steps ±{db} dB every 0.1 M, DC 0 dB"),
                Box::new(move |x: &[C]| {
                    let mut y = add_tone(x, 1.0, 0.0, FS, 0.3);
                    for (i, k) in (100_000..x.len()).step_by(100_000).enumerate() {
                        y = gain_step(&y, k, if i % 2 == 0 { db } else { -db });
                    }
                    y
                }),
            ));
        }
        v
    };
    println!("# cells: detections / false acquisitions (detections the LTF stage confirmed)");
    println!(
        "# case                            {}",
        DETECTORS
            .map(|d| format!("{:>18}", format!("{d:?}")))
            .join("")
    );
    for (ci, (name, imp)) in cases.iter().enumerate() {
        let mut row = Vec::new();
        for detector in DETECTORS {
            let cfg = RxConfig::new(FS).with_detector(detector);
            let r = par(|t| {
                let mut rng = Rng::new(0xb0b0_0000 + (ci * 1000 + t) as u64);
                let (mut d, mut a) = (0usize, 0usize);
                for _ in 0..per_thread {
                    let x = imp(&noise(1_000_000, &mut rng));
                    d += detections(&x, &cfg).len();
                    a += acquisitions(&x, &cfg).len();
                }
                (d, a)
            });
            let d: usize = r.iter().map(|v| v.0).sum();
            let a: usize = r.iter().map(|v| v.1).sum();
            row.push(format!("{:>18}", format!("{d} / {a}")));
        }
        println!("  {name:<32}{}", row.join(""));
    }
    // Packets under the impairment: 10 dB SNR frames (noise power 1), CFO ±235 kHz.
    let f = preamble();
    let frames = 100 * threads();
    println!("\n# acquisition rate of 10 dB frames under the impairment ({frames} frames):");
    println!("# FFT start within ±2 samples and CFO within 2 % of the subcarrier spacing");
    for (ci, (name, imp)) in cases.iter().enumerate() {
        let mut row = Vec::new();
        for detector in DETECTORS {
            let cfg = RxConfig::new(FS).with_detector(detector);
            let ok: usize = par(|t| {
                let mut rng = Rng::new(0xacc0_0000 + (ci * 1000 + t) as u64);
                let mut ok = 0;
                for _ in 0..100 {
                    let lead = 300 + (rng.uniform() * 200.0) as usize;
                    let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend_from_slice(&f);
                    x.extend(vec![(0.0, 0.0); 64]);
                    let g = (10.0 / mean_power(&f)).sqrt(); // signal power 10 = 10 dB over noise
                    let x: Vec<C> = x.iter().map(|s| (g * s.0, g * s.1)).collect();
                    let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                    let x = awgn(&x, 10.0, 10.0, &mut rng);
                    let x = imp(&x);
                    if let Some(a) = acquire(&x, 0, &cfg) {
                        // Timing within ±2 samples and CFO within 2 % of the subcarrier spacing.
                        if (a.fft_start as f64 - (lead + T1) as f64 + 4.0).abs() <= 2.0
                            && (a.cfo_hz - cfo).abs() <= 0.02 * FS / 64.0
                        {
                            ok += 1;
                        }
                    }
                }
                ok
            })
            .iter()
            .sum();
            row.push(format!("{:>18.3}", ok as f64 / frames as f64));
        }
        println!("  {name:<32}{}", row.join(""));
    }
}

/// SNRs of the black-box frames.
const BB_SNRS: [f64; 4] = [2.0, 4.0, 6.0, 9.0];
const BB_LEAD: usize = 437;
const BB_TRAIL: usize = 400;
const BB_SCALE: f64 = 20000.0;

/// Frame `k` of the black-box set (the recipe `g1_rx_front_openofdm.rs` repeats): zeros, a
/// 6 Mb/s frame with a random 20-octet PSDU, fractional delay, CFO, noise over the frame only
/// (OpenOFDM's absolute power trigger cannot work in continuous noise), int16 at ×20000.
fn bb_frame(k: usize, per_snr: usize) -> (f64, f64, Vec<(i16, i16)>) {
    let snr = BB_SNRS[(k / per_snr).min(BB_SNRS.len() - 1)];
    let mut rng = Rng::new(0x0fd0_0000 + k as u64);
    let psdu: Vec<u8> = (0..20).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    let seed = 1 + (rng.next_u64() % 127) as u8;
    let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
    let delay = rng.uniform();
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let f: Vec<C> = build_ppdu(&psdu, Rate::R6, seed, &cfg)
        .map(|f| {
            f.iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect()
        })
        .unwrap_or_default();
    let mut x = vec![(0.0, 0.0); BB_LEAD];
    x.extend_from_slice(&f);
    x.extend(vec![(0.0, 0.0); BB_TRAIL]);
    let x = fractional_delay(&x, delay);
    let mut x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
    let span = BB_LEAD..BB_LEAD + f.len() + 32;
    let noisy = awgn(&x[span.clone()], snr, mean_power(&f), &mut rng);
    x[span].copy_from_slice(&noisy);
    let q = |v: f64| (v * BB_SCALE).round().clamp(-32768.0, 32767.0) as i16;
    (snr, cfo, x.iter().map(|s| (q(s.0), q(s.1))).collect())
}

fn frames(per_snr: usize) {
    println!(
        "# rxfront frames: {per_snr} per SNR {BB_SNRS:?}, 6 Mb/s, 20-octet PSDU, int16 x{BB_SCALE}"
    );
    println!("# <k> <snr dB> <cfo Hz> <i,q>...");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for k in 0..per_snr * BB_SNRS.len() {
        let (snr, cfo, iq) = bb_frame(k, per_snr);
        for (i, q) in &iq {
            for b in i.to_le_bytes().iter().chain(q.to_le_bytes().iter()) {
                h ^= u64::from(*b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        let body: Vec<String> = iq.iter().map(|(i, q)| format!("{i},{q}")).collect();
        println!("{k} {snr} {cfo:.3} {}", body.join(" "));
    }
    // FNV-1a over every frame's int16 samples (i then q, little-endian), in order.
    println!(
        "# frames {} per-snr {per_snr} fnv {h:016x}",
        per_snr * BB_SNRS.len()
    );
}

/// One paired G2 frame: ADC samples, STF start, true CFO and the float model's outcome.
struct G2Frame {
    case: usize,
    adc: Vec<(i16, i16)>,
    stf: usize,
    cfo: f64,
    det: bool,
    acq: Option<(usize, f64)>,
}

/// A fixed-model outcome: frame index, detected in time, (FFT start, CFO Hz) if acquired.
type G2Row = (usize, bool, Option<(usize, f64)>);

/// The G2 cases: name, SNR, TGn D or AWGN.
const G2_CASES: [(&str, f64, bool); 4] = [
    ("AWGN 4 dB", 4.0, false),
    ("AWGN 10 dB", 10.0, false),
    ("AWGN 25 dB", 25.0, false),
    ("TGn D 9 dB", 9.0, true),
];

fn g2_frames(per_case: usize) -> Vec<G2Frame> {
    let f = preamble();
    let cfg = RxConfig::new(FS);
    let d_taps = tgn_taps(TgnModel::D, false);
    let per_thread = per_case.div_ceil(threads());
    par(|t| {
        let mut rng = Rng::new(0x9200_0000 + t as u64);
        let mut out = Vec::new();
        for (case, &(_, snr, tgn)) in G2_CASES.iter().enumerate() {
            for _ in 0..per_thread {
                let lead = 200 + (rng.uniform() * 300.0) as usize;
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 400]);
                let x = if tgn {
                    Multipath::new(d_taps.clone(), Doppler::Static, 1, FS, &mut rng).apply(&x)
                } else {
                    fractional_delay(&x, rng.uniform())
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let p = mean_power(&f);
                let x = awgn(&x, snr, p, &mut rng);
                let rms = (p * (1.0 + 10f64.powf(-snr / 10.0))).sqrt();
                let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(-15.0 / 20.0) / rms;
                let adc = to_adc(&x, gain);
                let xf: Vec<C> = adc
                    .iter()
                    .map(|&(a, b)| (f64::from(a), f64::from(b)))
                    .collect();
                let det = detections(&xf, &cfg)
                    .iter()
                    .any(|&d| d >= lead && d < lead + 80);
                let acq = acquire(&xf, 0, &cfg).map(|a| (a.fft_start, a.cfo_hz));
                out.push(G2Frame {
                    case,
                    adc,
                    stf: lead,
                    cfo,
                    det,
                    acq,
                });
            }
        }
        out
    })
    .into_iter()
    .flatten()
    .collect()
}

/// Budget check of one configuration on the paired frames: per case Pd and acquisition
/// differences, CFO RMS ratio; overall the FFT starts that differ and the largest such shift,
/// two samples allowed (until 2027-01-01: differing in 0.1 % of the frames at most). That the
/// shifts lose no frame is `rxper taps`'s and the G2 test's. Returns (pass, summary).
fn g2_eval(frames: &[G2Frame], fx: &FixedRxConfig) -> (bool, String) {
    let cfg = RxConfig::new(FS);
    let chunk = frames.len().div_ceil(threads());
    let rows: Vec<G2Row> = par(|t| {
        frames
            .iter()
            .enumerate()
            .skip(t * chunk)
            .take(chunk)
            .map(|(i, fr)| {
                let det = detections_fixed(&fr.adc, &cfg, fx)
                    .iter()
                    .any(|&d| d >= fr.stf && d < fr.stf + 80);
                let acq = acquire_fixed(&fr.adc, &cfg, fx).map(|a| (a.fft_start, a.cfo_hz(fx, FS)));
                (i, det, acq)
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    let mut pass = true;
    let mut parts = Vec::new();
    let (mut both_all, mut mism_all, mut furthest) = (0usize, 0usize, 0usize);
    for case in 0..G2_CASES.len() {
        let (mut dpf, mut dpx, mut ddis, mut of, mut ox, mut both, mut mism) =
            (0i64, 0i64, 0i64, 0i64, 0i64, 0, 0);
        let (mut ef, mut ex) = (0.0, 0.0);
        let mut n = 0;
        for &(i, det, acq) in &rows {
            let fr = &frames[i];
            if fr.case != case {
                continue;
            }
            n += 1;
            dpf += i64::from(fr.det);
            ddis += i64::from(fr.det != det);
            dpx += i64::from(det);
            match (fr.acq, acq) {
                (Some(a), Some(b)) => {
                    both += 1;
                    mism += usize::from(a.0 != b.0);
                    furthest = furthest.max(a.0.abs_diff(b.0));
                    ef += (a.1 - fr.cfo).powi(2);
                    ex += (b.1 - fr.cfo).powi(2);
                }
                (Some(_), None) => of += 1,
                (None, Some(_)) => ox += 1,
                (None, None) => {}
            }
        }
        let tol = n as f64 * 0.01 + 3.0 * (n as f64 * 0.01).sqrt();
        let ratio = (ex / ef.max(1e-30)).sqrt();
        pass &= (ddis as f64) <= tol && ((of + ox) as f64) <= tol && ratio <= 1.10;
        both_all += both;
        mism_all += mism;
        parts.push(format!(
            "Pd{:+} (≠{ddis}) acq≠{} cfo{:+.1}%",
            dpx - dpf,
            of + ox,
            (ratio - 1.0) * 100.0
        ));
    }
    pass &= furthest <= 2;
    (
        pass,
        format!(
            "timing≠ {mism_all}/{both_all} (by {furthest}) | {}",
            parts.join(" | ")
        ),
    )
}

/// False alarms of the fixed detector on `million` M noise samples per level.
fn g2_noise(fx: &FixedRxConfig, million: usize) -> usize {
    let cfg = RxConfig::new(FS);
    let levels = [-15.0, -30.0, -45.0, -55.0, -65.0];
    let per_thread = (million * levels.len()).div_ceil(threads());
    par(|t| {
        let mut rng = Rng::new(0x9300_0000 + t as u64);
        let mut n = 0;
        for k in 0..per_thread {
            let level: f64 = levels[(t * per_thread + k) % levels.len()];
            let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(level / 20.0);
            n += detections_fixed(&to_adc(&noise(1_000_000, &mut rng), gain), &cfg, fx).len();
        }
        n
    })
    .iter()
    .sum()
}

/// `g2 <frames per case>`: one-at-a-time word-length sweep of the fixed-point receiver front
/// against the float model on paired frames (all other widths at their defaults).
fn g2(per_case: usize) {
    let frames = g2_frames(per_case);
    let base = FixedRxConfig::default();
    println!(
        "# rxfront g2: fixed-point receiver front vs float on {} paired frames",
        frames.len()
    );
    println!(
        "# ({per_case} per case: {}), packet at -15 dBFS, CFO ±235 kHz",
        G2_CASES.map(|c| c.0).join(", ")
    );
    println!(
        "# budget: frames where detection or acquisition disagree ≤ 1 % + 3σ per case, CFO RMS"
    );
    println!(
        "# ≤ +10 % per case, FFT start within 2 samples in every frame; FA = detector events on"
    );
    println!(
        "# 5 × 3 M noise samples at -15/-30/-45/-55/-65 dBFS (detector widths only; must be 0)"
    );
    let (ok, s) = g2_eval(&frames, &base);
    println!(
        "\n## defaults {base:?}\n  {} {s}",
        if ok { "PASS" } else { "FAIL" }
    );
    type Set = fn(&mut FixedRxConfig, u32);
    let sweeps: [(&str, std::ops::RangeInclusive<u32>, Set, bool); 12] = [
        ("dc_frac F", 2..=12, |f, v| f.dc_frac = v, true),
        ("det_bits D", 6..=13, |f, v| f.det_bits = v, true),
        ("cordic_iters N", 6..=16, |f, v| f.cordic_iters = v, false),
        ("cordic_bits W_c", 8..=20, |f, v| f.cordic_bits = v, false),
        (
            "angle_bits A (N = min(16, A))",
            8..=16,
            |f, v| {
                f.angle_bits = v;
                f.cordic_iters = v.min(16)
            },
            false,
        ),
        (
            "nco_phase_bits P",
            22..=28,
            |f, v| f.nco_phase_bits = v,
            false,
        ),
        ("nco_lut_bits L", 4..=12, |f, v| f.nco_lut_bits = v, false),
        ("nco_amp_bits Q", 4..=14, |f, v| f.nco_amp_bits = v, false),
        ("z_bits Z", 3..=12, |f, v| f.z_bits = v, false),
        ("tap_bits T", 1..=8, |f, v| f.tap_bits = v, false),
        ("corr_bits K", 6..=18, |f, v| f.corr_bits = v, false),
        ("est_bits E", 6..=13, |f, v| f.est_bits = v, false),
    ];
    for (name, range, set, noise_check) in sweeps {
        println!("\n## {name}");
        for v in range {
            let mut fx = base;
            set(&mut fx, v);
            let (ok, s) = g2_eval(&frames, &fx);
            let fa = noise_check.then(|| g2_noise(&fx, 3));
            let ok = ok && fa.is_none_or(|n| n == 0);
            let fa = fa.map_or(String::new(), |n| format!(" | FA {n}"));
            println!("  {v:>2} {} {s}{fa}", if ok { "PASS" } else { "FAIL" });
        }
    }
}

/// `tailfx <million>`: detection events of the fixed detector (defaults) on noise, per level.
fn tailfx(million: usize) {
    let fx = FixedRxConfig::default();
    let n = g2_noise(&fx, million);
    println!("# rxfront tailfx: fixed detector (defaults), {million} M noise samples at each of -15/-30/-45/-55/-65 dBFS: {n} events");
}

/// `g2joint <frames per case>`: the chosen widths and a generous set on many paired frames,
/// with every FFT-start disagreement listed (fixed − float, in samples).
fn g2joint(per_case: usize) {
    let frames = g2_frames(per_case);
    let cfg = RxConfig::new(FS);
    let generous = FixedRxConfig {
        dc_frac: 14,
        cordic_iters: 18,
        cordic_bits: 24,
        angle_bits: 18,
        nco_phase_bits: 28,
        nco_lut_bits: 14,
        nco_amp_bits: 16,
        z_bits: 13,
        tap_bits: 10,
        corr_bits: 24,
        est_bits: 13,
        ..FixedRxConfig::default()
    };
    println!(
        "# rxfront g2joint: {} paired frames ({per_case} per case)",
        frames.len()
    );
    let c = FixedRxConfig::default();
    let first = FixedRxConfig {
        angle_bits: 14,
        cordic_iters: 14,
        cordic_bits: 15,
        z_bits: 10,
        nco_amp_bits: 9,
        corr_bits: 17,
        ..c
    };
    let variants = [
        ("chosen", c),
        ("generous", generous),
        ("first joint set (A14 N14 W_c15 Z10 Q9 K17)", first),
    ];
    for (name, fx) in variants {
        let (ok, s) = g2_eval(&frames, &fx);
        let chunk = frames.len().div_ceil(threads());
        let offs: Vec<(usize, i64)> = par(|t| {
            frames
                .iter()
                .skip(t * chunk)
                .take(chunk)
                .filter_map(|fr| {
                    let a = fr.acq?;
                    let b = acquire_fixed(&fr.adc, &cfg, &fx)?;
                    (a.0 != b.fft_start).then_some((fr.case, b.fft_start as i64 - a.0 as i64))
                })
                .collect::<Vec<_>>()
        })
        .into_iter()
        .flatten()
        .collect();
        println!(
            "## {name}: {} {s}\n   disagreements (case, fixed − float): {offs:?}",
            if ok { "PASS" } else { "FAIL" }
        );
    }
}

/// Decision latencies swept by `latency` (samples at 20 MHz).
const LATENCIES: [usize; 8] = [0, 16, 32, 48, 63, 64, 79, 128];

/// One `latency` trial: a stream exercising the decision path. Kinds: 0 a clean packet
/// (AWGN or static TGn D), 1 a CW tone over the whole stream (failing candidates before the
/// packet), 2 an AGC gain step down before the packet (the DC transient), 3 two packets with
/// a gap of 0–400 samples (re-arm after an acquisition), 4 noise only (false acquisitions),
/// 5 two packets at 20 dB under a CW tone at −6…+6 dB relative to the signal (the detector
/// keeps firing after an acquisition).
fn latency_stream(kind: usize, t: u64) -> Vec<C> {
    let mut rng = Rng::new(0x1a7e_0000 + 1_000_000 * kind as u64 + t);
    let snr = if kind == 5 {
        20.0
    } else {
        [0.0, 3.0, 6.0, 12.0][(rng.next_u64() % 4) as usize]
    };
    let packet = |rng: &mut Rng| -> Vec<C> {
        let psdu: Vec<u8> = (0..20).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        let seed = 1 + (rng.next_u64() % 127) as u8;
        let cfg = IfftConfig::tx_default();
        let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
        build_ppdu(&psdu, Rate::R6, seed, &cfg)
            .map(|f| {
                f.iter()
                    .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                    .collect()
            })
            .unwrap_or_default()
    };
    let f = packet(&mut rng);
    let p = mean_power(&f);
    let lead = 300 + (rng.next_u64() % 300) as usize;
    let mut x = vec![(0.0, 0.0); lead];
    if kind != 4 {
        x.extend_from_slice(&f);
    }
    if kind == 3 || kind == 5 {
        let gap = (rng.next_u64() % 401) as usize;
        x.extend(vec![(0.0, 0.0); gap]);
        x.extend(packet(&mut rng));
    }
    x.extend(vec![(0.0, 0.0); 400]);
    if kind == 4 {
        x.extend(vec![(0.0, 0.0); 4000]);
    }
    let x = if kind == 0 && rng.next_u64() % 2 == 1 {
        Multipath::new(
            tgn_taps(TgnModel::D, false),
            Doppler::Static,
            1,
            FS,
            &mut rng,
        )
        .apply(&x)
    } else {
        fractional_delay(&x, rng.uniform())
    };
    let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
    let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
    let x = awgn(&x, snr, p, &mut rng);
    match kind {
        1 => {
            let noise_p = p * 10f64.powf(-snr / 10.0);
            let rel = [0.0, 6.0, 12.0][(rng.next_u64() % 3) as usize];
            let fhz = (rng.uniform() * 2.0 - 1.0) * 5e6;
            add_tone(
                &x,
                noise_p * 10f64.powf(rel / 10.0),
                fhz,
                FS,
                2.0 * PI * rng.uniform(),
            )
        }
        5 => {
            let rel = [-6.0, 0.0, 6.0][(rng.next_u64() % 3) as usize];
            let fhz = (rng.uniform() * 2.0 - 1.0) * 5e6;
            add_tone(
                &x,
                p * 10f64.powf(rel / 10.0),
                fhz,
                FS,
                2.0 * PI * rng.uniform(),
            )
        }
        2 => gain_step(
            &x,
            lead.saturating_sub(40 + (rng.next_u64() % 200) as usize),
            -20.0,
        ),
        _ => x,
    }
}

/// `latency <trials per kind>`: the explicit decision latency of open question 13. Each
/// stream runs through the float and the fixed receiver at every latency in [`LATENCIES`].
/// Counted per stream and model against latency 0: `grid` — the acquisitions differ in
/// anything but `detected_at` and `decided_at` (count, timing, CFO, metric); `det` — they
/// differ in `detected_at` only; `late` — the decision comes more than L after the latency-0
/// one (most extra samples in brackets).
fn latency(trials: usize) {
    const KINDS: [&str; 6] = [
        "clean",
        "CW tone",
        "AGC step",
        "two packets",
        "noise only",
        "tone+2 pkts",
    ];
    let per_thread = trials.div_ceil(threads());
    let fx = FixedRxConfig::default();
    println!(
        "# rxfront latency: {} streams per kind, SNR 0/3/6/12 dB (tone+2 pkts: 20 dB), CFO ±235 kHz, 20 MHz",
        per_thread * threads()
    );
    println!("# per L, float / fixed: streams whose acquisitions differ from L = 0 in timing/CFO/");
    println!("# metric/count (grid), in detected_at only (det), decided more than L later (late,");
    println!("# most extra samples). Last column: acquisitions at L = 0, float / fixed.");
    print!("# {:<14}", "kind");
    for l in LATENCIES.iter().skip(1) {
        print!(" {:>13}", format!("L={l}"));
    }
    println!(" {:>13}", "acq at L=0");
    // [model][latency] -> (grid, det, late, max extra)
    type Cell = (usize, usize, usize, usize);
    type Tally = [[Cell; LATENCIES.len()]; 2];
    for (kind, name) in KINDS.iter().enumerate() {
        let res = par(|t| {
            let mut tally: Tally = [[(0, 0, 0, 0); LATENCIES.len()]; 2];
            let mut acq = [0usize; 2];
            for k in 0..per_thread {
                let x = latency_stream(kind, (t * per_thread + k) as u64);
                let rms = mean_power(&x).sqrt().max(1e-12);
                let adc = to_adc(
                    &x,
                    f64::from(ADC_FULL_SCALE) * 10f64.powf(-15.0 / 20.0) / rms,
                );
                let xf: Vec<C> = adc
                    .iter()
                    .map(|&(a, b)| (f64::from(a), f64::from(b)))
                    .collect();
                // (key without detected_at/decided_at, detected_at, decided_at) per acquisition
                type Row = (Vec<u64>, usize, usize);
                let run = |l: usize| -> [Vec<Row>; 2] {
                    let cfg = RxConfig {
                        decision_latency: l,
                        ..RxConfig::new(FS)
                    };
                    let f = acquisitions(&xf, &cfg)
                        .iter()
                        .map(|a| {
                            let key = vec![
                                a.ltf_start as u64,
                                a.fft_start as u64,
                                a.cfo_hz.to_bits(),
                                a.coarse_cfo_hz.to_bits(),
                                a.fine_cfo_hz.to_bits(),
                                a.ltf_metric.to_bits(),
                            ];
                            (key, a.detected_at, a.decided_at)
                        })
                        .collect();
                    let x = acquisitions_fixed(&adc, &cfg, &fx)
                        .iter()
                        .map(|a| {
                            let key = vec![
                                a.ltf_start as u64,
                                a.fft_start as u64,
                                a.cfo_phase as u64,
                                a.coarse_phase as u64,
                                a.fine_phase as u64,
                            ];
                            (key, a.detected_at, a.decided_at)
                        })
                        .collect();
                    [f, x]
                };
                let base = run(0);
                acq[0] += base[0].len();
                acq[1] += base[1].len();
                for (li, &l) in LATENCIES.iter().enumerate().skip(1) {
                    let got = run(l);
                    for m in 0..2 {
                        let (g, b) = (&got[m], &base[m]);
                        let tl = &mut tally[m][li];
                        if g.len() != b.len() || g.iter().zip(b).any(|(x, y)| x.0 != y.0) {
                            tl.0 += 1;
                            continue;
                        }
                        if g.iter().zip(b).any(|(x, y)| x.1 != y.1) {
                            tl.1 += 1;
                        }
                        let extra = g
                            .iter()
                            .zip(b)
                            .map(|(x, y)| x.2 as i64 - y.2 as i64 - l as i64)
                            .max()
                            .unwrap_or(0);
                        if extra > 0 {
                            tl.2 += 1;
                            tl.3 = tl.3.max(extra as usize);
                        }
                    }
                }
            }
            (tally, acq)
        });
        let mut tally: Tally = [[(0, 0, 0, 0); LATENCIES.len()]; 2];
        let mut acq = [0usize; 2];
        for (tr, ar) in &res {
            for m in 0..2 {
                acq[m] += ar[m];
                for (d, v) in tally[m].iter_mut().zip(&tr[m]) {
                    *d = (d.0 + v.0, d.1 + v.1, d.2 + v.2, d.3.max(v.3));
                }
            }
        }
        let row = |label: &str, f: &dyn Fn(&Cell) -> String| {
            print!("  {label:<14}");
            for (a, b) in tally[0].iter().zip(&tally[1]).skip(1) {
                print!(" {:>13}", format!("{}/{}", f(a), f(b)));
            }
        };
        println!("  {name}");
        row("   grid", &|t| t.0.to_string());
        println!(" {:>13}", format!("{}/{}", acq[0], acq[1]));
        row("   det", &|t| t.1.to_string());
        println!();
        row("   late", &|t| {
            if t.2 == 0 {
                "0".into()
            } else {
                format!("{}({})", t.2, t.3)
            }
        });
        println!();
    }
}

/// One `agc` case: gain steps as (offset from the STF's first sample, dB above the settled gain
/// before it), a phase jump uniform in ±`jump_deg` at each step, a DC offset per state at
/// `dc_dbfs` with a random phase, and the level the packet settles at.
struct AgcCase {
    name: String,
    steps: Vec<(usize, f64)>,
    jump_deg: f64,
    dc_dbfs: Option<f64>,
    settled_dbfs: f64,
}

/// The fixed receiver on packets through an AGC settling transient. Before the first step the
/// chain is at a higher gain (the idle state on noise); at −15 dBFS settled a +20 dB start
/// clips in the ADC, at −40 dBFS it does not.
///
/// The phase jumps are an assumption, not a measurement: no capture of a real AGC is behind
/// them yet (R1). The cases separate the causes so that the result can be reread when one is.
fn agc(frames: usize) {
    const SNR_DB: f64 = 20.0;
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let frame = preamble();
    let p = mean_power(&frame);
    let full = f64::from(ADC_FULL_SCALE);
    let unit = FS / 2f64.powi(fx.nco_phase_bits as i32);
    let b = backoff_samples(&cfg);
    let mut cases: Vec<(&str, Vec<AgcCase>)> = Vec::new();
    let case =
        |name: String, steps: &[(usize, f64)], jump: f64, dc: Option<f64>, lvl: f64| AgcCase {
            name,
            steps: steps.to_vec(),
            jump_deg: jump,
            dc_dbfs: dc,
            settled_dbfs: lvl,
        };
    cases.push((
        "causes apart, one event at STF sample 48",
        vec![
            case("no gain change".into(), &[], 0.0, None, -15.0),
            case(
                "no gain change, settled at −40 dBFS".into(),
                &[],
                0.0,
                None,
                -40.0,
            ),
            case(
                "−6 dB, no clipping, no jump".into(),
                &[(48, 6.0)],
                0.0,
                None,
                -15.0,
            ),
            case(
                "−20 dB, no clipping (−40 dBFS), no jump".into(),
                &[(48, 20.0)],
                0.0,
                None,
                -40.0,
            ),
            case(
                "−20 dB, clipping before, no jump".into(),
                &[(48, 20.0)],
                0.0,
                None,
                -15.0,
            ),
            case(
                "no gain change, jump ±10°".into(),
                &[(48, 0.0)],
                10.0,
                None,
                -15.0,
            ),
            case(
                "no gain change, jump ±30°".into(),
                &[(48, 0.0)],
                30.0,
                None,
                -15.0,
            ),
            case(
                "no gain change, jump ±90°".into(),
                &[(48, 0.0)],
                90.0,
                None,
                -15.0,
            ),
        ],
    ));
    let mut combined = Vec::new();
    for jump in [10.0, 30.0, 90.0] {
        combined.push(case(
            format!("−20 dB at 48, clipping, jump ±{jump}°"),
            &[(48, 20.0)],
            jump,
            None,
            -15.0,
        ));
    }
    for jump in [0.0, 30.0] {
        combined.push(case(
            format!("−20, −10 dB at 32, 64, DC −30 dBFS, jump ±{jump}°"),
            &[(32, 30.0), (64, 10.0)],
            jump,
            Some(-30.0),
            -15.0,
        ));
        combined.push(case(
            format!("−20, −10 dB at 48, 96, DC −30 dBFS, jump ±{jump}°"),
            &[(48, 30.0), (96, 10.0)],
            jump,
            Some(-30.0),
            -15.0,
        ));
    }
    cases.push(("causes together", combined));
    let mut sweep = Vec::new();
    // STF 0…159, GI2 160…191, T1 192…255, T2 256…319.
    for at in [16, 32, 48, 64, 80, 96, 112, 128, 144, 176, 208, 272] {
        sweep.push(case(
            format!("−20 dB at {at}, clipping, jump ±30°"),
            &[(at, 20.0)],
            30.0,
            None,
            -15.0,
        ));
    }
    cases.push(("position of a −20 dB step", sweep));
    let mut trim = Vec::new();
    for at in [100, 144, 176, 208, 272] {
        for jump in [0.0, 10.0, 30.0] {
            trim.push(case(
                format!("−2 dB trim at {at}, jump ±{jump}°"),
                &[(at, 2.0)],
                jump,
                None,
                -15.0,
            ));
        }
    }
    cases.push(("position of a −2 dB trim", trim));
    println!(
        "# rxfront agc: RxFrontFixed, {frames} frames per case, SNR {SNR_DB} dB, CFO uniform in ±235 kHz.\n\
         # Steps are offsets from the STF's first sample (STF 0…159, GI2 160…191, T1 192…255, T2\n\
         # 256…319); the gain before a step is that many dB above the settled gain. Settled at\n\
         # −15 dBFS unless stated. The phase jumps are assumed, not measured on a real AGC.\n\
         # timing = FFT start exact; ±64 = off by one whole long training symbol.\n\
         # RMS errors in Hz over the frames with exact timing; slips = of those, fine estimate off\n\
         # by more than fs/256 (its lag-64 ambiguity resolved wrongly), left out of the fine RMS."
    );
    let mut ci = 0u64;
    for (title, group) in &cases {
        println!(
            "\n## {title}\n# case                                          acquired  timing    ±64     output     coarse       fine  slips"
        );
        for c in group {
            ci += 1;
            let settled = full * 10f64.powf(c.settled_dbfs / 20.0) / p.sqrt();
            let mut rng = Rng::new(0xa6c0 + ci);
            let (mut acq, mut tim, mut sym, mut slips) = (0usize, 0usize, 0usize, 0usize);
            let (mut se, mut sc, mut sf) = (0.0f64, 0.0f64, 0.0f64);
            for _ in 0..frames {
                let lead = 600 + (rng.uniform() * 50.0) as usize;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&frame);
                x.extend(vec![(0.0, 0.0); 300]);
                let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, SNR_DB, p, &mut rng);
                let mut phase = 0.0;
                let mut states: Vec<GainState> = Vec::new();
                // Phases accumulate backwards from the settled chain (phase 0 after the last
                // step).
                for &(at, db) in c.steps.iter().rev() {
                    phase += (2.0 * rng.uniform() - 1.0) * c.jump_deg.to_radians();
                    let a = c
                        .dc_dbfs
                        .map_or(0.0, |d| full * 10f64.powf(d / 20.0) / settled);
                    let t = 2.0 * PI * rng.uniform();
                    states.push(GainState {
                        until: lead + at,
                        gain_db: db,
                        phase,
                        dc: (a * t.cos(), a * t.sin()),
                    });
                }
                states.reverse();
                let adc = to_adc(&agc_transient(&x, &states), settled);
                if let Some(a) = acquire_fixed(&adc, &cfg, &fx) {
                    acq += 1;
                    let want = lead + T1 - b;
                    sym += usize::from(a.fft_start.abs_diff(want) == 64);
                    if a.fft_start != want {
                        continue;
                    }
                    tim += 1;
                    let e = a.cfo_hz(&fx, FS) - cfo;
                    let ec = a.coarse_phase as f64 * unit - cfo;
                    let ef = a.fine_phase as f64 * unit - cfo;
                    se += e * e;
                    sc += ec * ec;
                    if ef.abs() > FS / 256.0 {
                        slips += 1;
                    } else {
                        sf += ef * ef;
                    }
                }
            }
            let rms = |s: f64, n: usize| (s / n.max(1) as f64).sqrt();
            println!(
                "{:<48} {acq:>8} {tim:>7} {sym:>6} {:>10.0} {:>10.0} {:>10.0} {slips:>6}",
                c.name,
                rms(se, tim),
                rms(sc, tim),
                rms(sf, tim - slips)
            );
        }
    }
}

/// Packets through the gain control model. The noise sits at `IDLE_DBFS` at the largest gain
/// (where the control idles); a packet `snr` dB above it arrives after 600 to 650 samples of
/// noise. Reported per point: when the gain last changed relative to the STF's first sample,
/// the packet's level after it, and the fixed receiver on the result (a phase jump uniform
/// in ±30° at each gain change: an assumption, as in `agc`).
fn agcmodel(frames: usize) {
    const IDLE_DBFS: f64 = -30.0;
    const JUMP_DEG: f64 = 30.0;
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    // A packet long enough for its data symbols to matter: 1000 octets at 54 Mb/s.
    let tx = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << tx.data.frac_bits());
    let frame: Vec<C> = build_ppdu(&[0x5a; 1000], Rate::R54, 0x5d, &tx)
        .map(|f| {
            f.iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect()
        })
        .unwrap_or_default();
    let p = mean_power(&frame);
    let full = f64::from(ADC_FULL_SCALE);
    let b = backoff_samples(&cfg);
    let reset = FastAttackAgc::ad9361_reset(2);
    let short = |power_samples, unlock_on_overload| FastAttackAgc {
        power_samples,
        unlock_on_overload,
        ..reset
    };
    let variants: [(&str, FastAttackAgc); 7] = [
        (
            "reset values (power over 512 samples, unlock by power)",
            reset,
        ),
        ("power over 16 samples, unlock by power", short(16, false)),
        (
            "power over 16 samples, unlock on a large overload",
            short(16, true),
        ),
        (
            "power over 32 samples, unlock on a large overload",
            short(32, true),
        ),
        (
            "power over 64 samples, unlock on a large overload",
            short(64, true),
        ),
        (
            "power over 16 samples, unlock on a large overload, 1 clock per sample",
            FastAttackAgc {
                power_samples: 16,
                unlock_on_overload: true,
                ..FastAttackAgc::ad9361_reset(1)
            },
        ),
        (
            "power over 16 samples, unlock on a large overload, lock level −14 dBFS",
            FastAttackAgc {
                lock_dbfs: -14.0,
                ..short(16, true)
            },
        ),
    ];
    println!(
        "# rxfront agcmodel: channel::FastAttackAgc (AD9361 reset values at 2 detector clocks per\n\
         # sample except where the section says otherwise), {frames} frames per point, noise at {IDLE_DBFS} dBFS at the largest\n\
         # gain, CFO uniform in ±235 kHz, RxFrontFixed behind a 12-bit ADC, phase jump ±{JUMP_DEG}° per\n\
         # gain change (assumed). Samples count from the STF's first (STF 0…159, LTF 160…319).\n\
         # moved = frames whose gain changed during the packet; last change: median / 95th\n\
         # percentile / latest, over those; ≤159 = frames whose gain is still from the end of the\n\
         # STF (unmoved frames count); level = the packet's RMS after the last change, dBFS,\n\
         # lowest / mean / highest; window = frames inside −15 … −3 dBFS; early = frames whose\n\
         # gain changed in the 400 samples of noise before the packet; data = frames whose gain\n\
         # changed after the LTF (sample 320 on). The packet: 1000 octets at 54 Mb/s."
    );
    for (vi, (name, agc)) in variants.iter().enumerate() {
        println!(
            "\n## {name}\n#  SNR  moved   last change (med/95%/max)  ≤159   level dBFS (min/mean/max)  window  early   data  acquired  timing   fine Hz"
        );
        for (si, snr) in [5.0, 10.0, 15.0, 20.0, 30.0, 40.0, 50.0, 60.0]
            .into_iter()
            .enumerate()
        {
            let mut rng = Rng::new(0xa6c1_0000 + (vi * 100 + si) as u64);
            // Noise power p / 10^(snr/10) is IDLE_DBFS at the largest gain.
            let k = (10f64.powf((IDLE_DBFS - agc.max_gain_db + snr) / 10.0) / p).sqrt();
            let mut last: Vec<usize> = Vec::new();
            let (mut still, mut window, mut early, mut data) = (0usize, 0usize, 0usize, 0usize);
            let (mut lo, mut hi, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
            let (mut acq, mut tim) = (0usize, 0usize);
            let mut sf = 0.0f64;
            for _ in 0..frames {
                let lead = 600 + (rng.uniform() * 50.0) as usize;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&frame);
                let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x: Vec<C> = awgn(&x, snr, p, &mut rng)
                    .iter()
                    .map(|s| (s.0 * k, s.1 * k))
                    .collect();
                let t = agc.run(&x);
                early += usize::from(t.changes.iter().any(|c| c.0 + 400 >= lead && c.0 < lead));
                let at = t
                    .changes
                    .iter()
                    .rev()
                    .find(|c| c.0 >= lead)
                    .map(|c| c.0 - lead);
                if let Some(at) = at {
                    last.push(at);
                }
                still += usize::from(at.is_none_or(|a| a <= 159));
                data += usize::from(at.is_some_and(|a| a >= 320));
                let (settled, states) = t.gain_states(JUMP_DEG, &mut rng);
                let level = 10.0 * (p * k * k).log10() + settled;
                lo = lo.min(level);
                hi = hi.max(level);
                sum += level;
                window += usize::from((-15.0..=-3.0).contains(&level));
                let g = 10f64.powf(settled / 20.0);
                let at_settled: Vec<C> = x.iter().map(|s| (s.0 * g, s.1 * g)).collect();
                let adc = to_adc(&agc_transient(&at_settled, &states), full);
                if let Some(a) = acquire_fixed(&adc, &cfg, &fx) {
                    acq += 1;
                    if a.fft_start == lead + T1 - b {
                        tim += 1;
                        let e = a.cfo_hz(&fx, FS) - cfo;
                        sf += e * e;
                    }
                }
            }
            last.sort_unstable();
            let pick = |q: f64| {
                last.get(((last.len() as f64 - 1.0) * q).round() as usize)
                    .map_or("-".to_string(), |v| v.to_string())
            };
            println!(
                "  {snr:>4} {:>6} {:>12} {:>6} {:>6} {:>6} {:>10.1} {:>7.1} {:>7.1} {window:>7} {early:>6} {data:>6} {acq:>9} {tim:>7} {:>9.0}",
                last.len(),
                pick(0.5),
                pick(0.95),
                pick(1.0),
                still,
                lo,
                sum / frames as f64,
                hi,
                (sf / tim.max(1) as f64).sqrt()
            );
        }
    }
}

/// What the DC blocker does with what the gain control tells it (`agcdc`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum DcPolicy {
    /// No blocker at all.
    Off,
    /// The blocker as it is: it is told nothing.
    Free,
    /// Held from the first gain change of a search to the lock.
    Hold,
    /// The estimate scaled by every gain change.
    Rescale,
    /// The gear restarted at 2^(−k) at every gain change.
    Restart(u32),
    /// Held during the search, then restarted at 2^(−k) at the lock.
    HoldRestart(u32),
}

/// The stream `x` (after the gain, pole 2^(−7)) through the DC blocker under `policy`, the
/// gain control's changes and locks taken from `t`.
fn dc_block_told(x: &[C], t: &AgcTrace, policy: DcPolicy) -> Vec<C> {
    dc_block_frozen(x, t, policy, usize::MAX)
}

/// [`dc_block_told`] with the estimate frozen from sample `from` on (the receiver has
/// acquired a packet: from there the offset is a constant to subtract).
fn dc_block_frozen(x: &[C], t: &AgcTrace, policy: DcPolicy, from: usize) -> Vec<C> {
    if policy == DcPolicy::Off {
        return x.to_vec();
    }
    let mut b = DcBlocker::new(7);
    let mut change = t.changes.windows(2).map(|w| (w[1].0, w[1].1 - w[0].1));
    let mut next = change.next();
    let mut locks = t.locks.iter().copied().peekable();
    // Whether a search is under way (a gain change since the last lock).
    let mut held = false;
    x.iter()
        .enumerate()
        .map(|(n, &v)| {
            let step = next.filter(|c| c.0 == n).map(|c| c.1);
            if step.is_some() {
                next = change.next();
            }
            let lock = locks.next_if_eq(&n).is_some();
            match policy {
                DcPolicy::Rescale => {
                    if let Some(db) = step {
                        b.rescale(db);
                    }
                }
                DcPolicy::Restart(k) => {
                    if step.is_some() {
                        b.restart(k);
                    }
                }
                DcPolicy::Hold | DcPolicy::HoldRestart(_) => {
                    if lock {
                        b.hold(false);
                        if let (DcPolicy::HoldRestart(k), true) = (policy, held) {
                            b.restart(k);
                        }
                        held = false;
                    } else if step.is_some() {
                        b.hold(true);
                        held = true;
                    }
                }
                DcPolicy::Off | DcPolicy::Free => {}
            }
            if n >= from {
                b.hold(true);
            }
            b.push(v)
        })
        .collect()
}

/// Packets through the gain control model (power over 16 samples, the lock left on a large
/// overload: the working variant of `agcmodel`) with a DC offset per gain state
/// (`channel::GainDc`), through a 12-bit ADC, acquired and decoded by the float receiver.
/// Columns: what the DC blocker does at a gain change, and whether the decoder is handed the
/// blocker's output or the samples before it.
fn agcdc(frames: usize) {
    const IDLE_DBFS: f64 = -30.0;
    const JUMP_DEG: f64 = 30.0;
    const OCTETS: usize = 1000;
    let cfg = RxConfig {
        dc_shift: None,
        ..RxConfig::new(FS)
    };
    let ofdm = RxOfdmConfig::default();
    let tx = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << tx.data.frac_bits());
    let full = f64::from(ADC_FULL_SCALE);
    let b = backoff_samples(&cfg);
    let agc = FastAttackAgc {
        power_samples: 16,
        unlock_on_overload: true,
        ..FastAttackAgc::ad9361_reset(2)
    };
    // (front, decoder): the policy whose output the acquisition sees, and the one whose
    // output is corrected and decoded.
    let columns: [(&str, DcPolicy, DcPolicy); 10] = [
        ("none", DcPolicy::Off, DcPolicy::Off),
        ("free/raw", DcPolicy::Free, DcPolicy::Off),
        ("free", DcPolicy::Free, DcPolicy::Free),
        ("hold", DcPolicy::Hold, DcPolicy::Hold),
        ("rescale", DcPolicy::Rescale, DcPolicy::Rescale),
        ("restart4", DcPolicy::Restart(4), DcPolicy::Restart(4)),
        (
            "hold+r4",
            DcPolicy::HoldRestart(4),
            DcPolicy::HoldRestart(4),
        ),
        (
            "hold+r6",
            DcPolicy::HoldRestart(6),
            DcPolicy::HoldRestart(6),
        ),
        ("freeze", DcPolicy::Free, DcPolicy::Free),
        ("r4+freeze", DcPolicy::Restart(4), DcPolicy::Restart(4)),
    ];
    // Columns from this one on: the estimate is frozen from the sample the acquisition is
    // declared at to the end of the stream.
    const FREEZE_FROM: usize = 8;
    // (name, per-index level dBFS, before-gain level dBFS at the largest gain).
    let none = f64::NEG_INFINITY;
    let cases: [(&str, f64, f64); 9] = [
        ("no DC", none, none),
        ("per index −50 dBFS", -50.0, none),
        ("per index −40 dBFS", -40.0, none),
        ("per index −30 dBFS", -30.0, none),
        ("per index −20 dBFS", -20.0, none),
        ("before the gain, −40 dBFS at the largest", none, -40.0),
        ("before the gain, −30 dBFS at the largest", none, -30.0),
        ("before the gain, −20 dBFS at the largest", none, -20.0),
        ("before the gain, −10 dBFS at the largest", none, -10.0),
    ];
    println!(
        "# rxfront agcdc: channel::FastAttackAgc (power over 16 samples, lock left on a large\n\
         # overload, 2 detector clocks per sample), {frames} frames per point (rounded up to the threads), a new\n\
         # PSDU of {OCTETS} octets per frame, noise at {IDLE_DBFS} dBFS at the largest gain, CFO uniform in\n\
         # ±235 kHz, phase jump ±{JUMP_DEG}° per gain change (assumed), 12-bit ADC, the float receiver\n\
         # (RxFront without its own blocker + rx_ofdm with its defaults) on the ADC's samples.\n\
         # DC per gain state: channel::GainDc, levels in dBFS at the ADC (0 dBFS = full-scale\n\
         # amplitude 1); 'per index' has that size at every gain with a direction per index,\n\
         # 'before the gain' has that size at the largest gain (73 dB) and falls with the gain.\n\
         # The gain control's detectors see the offset with the signal.\n\
         # Columns, the DC blocker (pole 2^-7): none = no blocker; free/raw = the blocker as it\n\
         # is before the acquisition, the decoder handed the samples before it (what rxper\n\
         # does); free = the decoder handed the blocker's output, as in all further columns;\n\
         # hold = estimate held from the first gain change to the lock; rescale = estimate\n\
         # scaled by each gain change; restart4 = gear restarted at 2^-4 at each change;\n\
         # hold+r4, hold+r6 = held, then restarted at 2^-4 or 2^-6 at the lock; freeze,\n\
         # r4+freeze = free or restart4, the estimate frozen from the sample at which the\n\
         # acquisition is declared (the decoder's stream; the acquisition sees the unfrozen).\n\
         # Each cell: frames lost (not decoded to the PSDU) / of those, not acquired with the\n\
         # exact timing. The gain is held from the first lock inside the packet (assumed: a\n\
         # hold driven by the receiver); held = frames in which it would otherwise have\n\
         # changed again before the packet's end."
    );
    for (ri, rate) in [Rate::R54, Rate::R6].into_iter().enumerate() {
        let snrs: &[f64] = if ri == 0 {
            &[25.0, 30.0, 40.0, 60.0]
        } else {
            &[10.0, 30.0, 60.0]
        };
        println!(
            "\n## {} Mb/s\n# {:<42} {:>4} {:>6} {:>5} {}",
            if ri == 0 { 54 } else { 6 },
            "DC",
            "SNR",
            "frames",
            "held",
            columns
                .iter()
                .map(|c| format!("{:>9}", c.0))
                .collect::<Vec<_>>()
                .join(" ")
        );
        for (ci, (name, per_index, before)) in cases.iter().enumerate() {
            for (si, &snr) in snrs.iter().enumerate() {
                let per_thread = frames.div_ceil(threads());
                let r = par(|th| {
                    let mut rng = Rng::new(
                        0xa6cd_0000 + ((ri * 100 + ci) * 100 + si) as u64 * 4096 + th as u64,
                    );
                    let mut lost = [0usize; 10];
                    let mut miss = [0usize; 10];
                    let mut data = 0usize;
                    for _ in 0..per_thread {
                        let psdu: Vec<u8> =
                            (0..OCTETS).map(|_| (rng.next_u64() & 0xff) as u8).collect();
                        let frame: Vec<C> = build_ppdu(&psdu, rate, 0x5d, &tx)
                            .map(|f| {
                                f.iter()
                                    .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let p = mean_power(&frame);
                        let k = (10f64.powf((IDLE_DBFS - agc.max_gain_db + snr) / 10.0) / p).sqrt();
                        let lead = 600 + (rng.uniform() * 50.0) as usize;
                        let mut x = vec![(0.0, 0.0); lead];
                        x.extend_from_slice(&frame);
                        x.extend(vec![(0.0, 0.0); 100]);
                        let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                        let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                        let x: Vec<C> = awgn(&x, snr, p, &mut rng)
                            .iter()
                            .map(|s| (s.0 * k, s.1 * k))
                            .collect();
                        let a = 10f64.powf((before - agc.max_gain_db) / 20.0);
                        let th0 = 2.0 * PI * rng.uniform();
                        let dc = GainDc {
                            per_index: 10f64.powf(per_index / 20.0),
                            seed: rng.next_u64(),
                            before_gain: (a * th0.cos(), a * th0.sin()),
                        };
                        // The control's detectors see the offset with the signal.
                        let mut t = agc.run_dc(&x, Some(&dc));
                        // The gain is held from the first lock inside the packet (the
                        // chip has a pin for it; who drives it is ADR 0008's question):
                        // without that a peak of the data unlocks it again.
                        let end = lead + frame.len();
                        if let Some(&held) = t.locks.iter().find(|l| **l > lead) {
                            data += usize::from(t.changes.iter().any(|c| c.0 > held && c.0 < end));
                            t.changes.retain(|c| c.0 <= held);
                            t.locks.retain(|l| *l <= held);
                            t.unlocks.retain(|u| *u < held);
                        }
                        let (settled, states) = t.gain_states_dc(JUMP_DEG, &dc, &mut rng);
                        let g = 10f64.powf(settled / 20.0);
                        let at_settled: Vec<C> = x.iter().map(|s| (s.0 * g, s.1 * g)).collect();
                        let adc: Vec<C> = to_adc(&agc_transient(&at_settled, &states), full)
                            .iter()
                            .map(|s| (f64::from(s.0) / full, f64::from(s.1) / full))
                            .collect();
                        let mut cache: Vec<(DcPolicy, Vec<C>)> = Vec::new();
                        for pol in columns.iter().flat_map(|c| [c.1, c.2]) {
                            if cache.iter().all(|c| c.0 != pol) {
                                cache.push((pol, dc_block_told(&adc, &t, pol)));
                            }
                        }
                        let stream =
                            |pol: DcPolicy| cache.iter().position(|c| c.0 == pol).unwrap_or(0);
                        for (col, (_, front, dec)) in columns.iter().enumerate() {
                            let (fi, di) = (stream(*front), stream(*dec));
                            let acq = acquire(&cache[fi].1, 0, &cfg);
                            let exact = acq.is_some_and(|a| a.fft_start == lead + T1 - b);
                            let ok = acq.is_some_and(|a| {
                                let frozen;
                                let dec = if col >= FREEZE_FROM {
                                    frozen = dc_block_frozen(&adc, &t, *dec, a.decided_at);
                                    &frozen
                                } else {
                                    &cache[di].1
                                };
                                let y = correct(dec, a.cfo_hz, FS);
                                decode_ppdu(&y, a.fft_start, &ofdm).is_ok_and(|d| d.psdu == psdu)
                            });
                            lost[col] += usize::from(!ok);
                            miss[col] += usize::from(!ok && !exact);
                        }
                    }
                    (lost, miss, data)
                });
                let total = per_thread * threads();
                let mut lost = [0usize; 10];
                let mut miss = [0usize; 10];
                let mut data = 0;
                for (l, m, d) in &r {
                    for c in 0..10 {
                        lost[c] += l[c];
                        miss[c] += m[c];
                    }
                    data += d;
                }
                println!(
                    "  {name:<42} {snr:>4} {total:>6} {data:>5} {}",
                    (0..10)
                        .map(|c| format!("{:>9}", format!("{}/{}", lost[c], miss[c])))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
        }
    }
}

/// A Hamming-windowed sinc low-pass filter, cutoff in cycles per sample, unit DC gain.
fn lowpass(cutoff: f64, taps: usize) -> Vec<f64> {
    let mid = (taps - 1) as f64 / 2.0;
    let h: Vec<f64> = (0..taps)
        .map(|i| {
            let t = i as f64 - mid;
            let sinc = if t == 0.0 {
                2.0 * cutoff
            } else {
                (2.0 * PI * cutoff * t).sin() / (PI * t)
            };
            sinc * (0.54 - 0.46 * (2.0 * PI * i as f64 / (taps - 1) as f64).cos())
        })
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter().map(|v| v / sum).collect()
}

fn fir(x: &[C], h: &[f64]) -> Vec<C> {
    (h.len()..x.len())
        .map(|n| {
            h.iter().enumerate().fold((0.0, 0.0), |a, (k, c)| {
                (a.0 + c * x[n - k].0, a.1 + c * x[n - k].1)
            })
        })
        .collect()
}

/// False alarms of the fixed receiver on band-limited noise at −30 dBFS: the white-noise law
/// (`tail`, `tailfx`) does not hold behind a channel filter. An excursion is a group of events
/// less than 1000 samples apart (events of one excursion are not independent).
fn tailbw(million: usize) {
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let per_thread = million.div_ceil(threads()).max(1);
    println!(
        "# rxfront tailbw: RxFrontFixed on noise at −30 dBFS behind a 65-tap low-pass filter,\n\
         # {} M samples per case ({} threads x {per_thread} M; the streams depend on the thread count).\n\
         # Budget: 5e-8 detector events per sample (1 per second at 20 MS/s).\n\
         # The 802.11 signal occupies ±8.3 MHz: the two narrowest filters cut into it and are not\n\
         # usable channel filters; they show the trend.\n\
         # passband        detector events  excursions   per sample   acquisitions",
        per_thread * threads(),
        threads()
    );
    for (ci, (name, cutoff)) in [
        ("white", 0.0),
        ("±9.0 MHz", 0.45),
        ("±8.3 MHz", 0.415),
        ("±7.5 MHz (cuts)", 0.375),
        ("±6.0 MHz (cuts)", 0.30),
    ]
    .into_iter()
    .enumerate()
    {
        let h = lowpass(cutoff, 65);
        let r = par(|t| {
            let mut rng = Rng::new(0xfa00_0000 + ((ci as u64) << 20) + t as u64);
            let (mut d, mut e, mut a, mut n) = (0usize, 0usize, 0usize, 0usize);
            for _ in 0..per_thread {
                let x = noise(1_000_000, &mut rng);
                let x = if cutoff > 0.0 { fir(&x, &h) } else { x };
                // Unit power before the filter; the level is set on what the ADC sees.
                let gain =
                    f64::from(ADC_FULL_SCALE) * 10f64.powf(-30.0 / 20.0) / mean_power(&x).sqrt();
                let adc = to_adc(&x, gain);
                let det = detections_fixed(&adc, &cfg, &fx);
                d += det.len();
                e += det
                    .iter()
                    .zip(std::iter::once(&usize::MAX).chain(det.iter()))
                    .filter(|(now, before)| **before == usize::MAX || **now - **before >= 1000)
                    .count();
                a += acquisitions_fixed(&adc, &cfg, &fx).len();
                n += adc.len();
            }
            (d, e, a, n)
        });
        let (d, e, a, n) = r.iter().fold((0, 0, 0, 0), |s, v| {
            (s.0 + v.0, s.1 + v.1, s.2 + v.2, s.3 + v.3)
        });
        println!(
            "{name:<16} {d:>16} {e:>11}   {:>10.1e}   {a:>12}",
            d as f64 / n as f64
        );
    }
}

/// Float and fixed receiver on the same ADC samples against the packet's level in the ADC.
fn level(frames: usize) {
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let frame = preamble();
    let p = mean_power(&frame);
    let b = backoff_samples(&cfg);
    println!(
        "# rxfront level: {frames} frames per point, CFO uniform in ±235 kHz, random fractional delay;\n\
         # both receivers on the same 12-bit ADC samples. timing = FFT start within ±1 sample.\n\
         # SNR  level     float: acquired timing CFO RMS   fixed: acquired timing CFO RMS   fixed/float"
    );
    for snr in [4.0, 10.0, 25.0] {
        for lvl in [-3.0, -9.0, -15.0, -30.0, -45.0, -55.0, -60.0] {
            let mut rng = Rng::new(0x1e7e1);
            let (mut af, mut ax, mut tf, mut tx) = (0usize, 0usize, 0usize, 0usize);
            let (mut sf, mut sx) = (0.0f64, 0.0f64);
            for _ in 0..frames {
                let lead = 600;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&frame);
                x.extend(vec![(0.0, 0.0); 300]);
                let x = fractional_delay(&x, rng.uniform());
                let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, p, &mut rng);
                let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(lvl / 20.0) / p.sqrt();
                let adc = to_adc(&x, gain);
                let xf: Vec<C> = adc
                    .iter()
                    .map(|s| (f64::from(s.0), f64::from(s.1)))
                    .collect();
                let ok = |start: usize| start.abs_diff(lead + T1 - b) <= 1;
                if let Some(a) = acquire(&xf, 0, &cfg) {
                    af += 1;
                    tf += usize::from(ok(a.fft_start));
                    sf += (a.cfo_hz - cfo).powi(2);
                }
                if let Some(a) = acquire_fixed(&adc, &cfg, &fx) {
                    ax += 1;
                    tx += usize::from(ok(a.fft_start));
                    sx += (a.cfo_hz(&fx, FS) - cfo).powi(2);
                }
            }
            let (rf, rx) = (
                (sf / af.max(1) as f64).sqrt(),
                (sx / ax.max(1) as f64).sqrt(),
            );
            println!(
                "{snr:>5} {lvl:>6} dBFS {af:>12} {tf:>6} {rf:>7.0} Hz {ax:>12} {tx:>6} {rx:>7.0} Hz   {:>6.2}",
                rx / rf.max(1e-9)
            );
        }
    }
}

/// First index at or after `from` where `run` consecutive metric samples are ≥ `th` (the
/// rule of `rx_front::events`, restated here for a window the model does not expose).
fn first_run(m: &[f64], from: usize, th: f64, run: usize) -> Option<usize> {
    let mut c = 0;
    for (n, &v) in m.iter().enumerate().skip(from) {
        if v >= th {
            c += 1;
            if c >= run {
                return Some(n);
            }
        } else {
            c = 0;
        }
    }
    None
}

/// R0-08c: detector A's window L and run length against Pd and latency at the false-alarm
/// budget (5·10⁻⁸ events per sample = 1/s at 20 MHz). Phase 1 sets, for each (L, run), the
/// lowest threshold on a 0.005 grid whose event rate on `million` M samples of noise (after
/// the DC blocker) is within the budget, for white noise and for noise behind the ±8.3 MHz
/// 65-tap low-pass of `tailbw` (the narrowest filter that keeps the signal; its correlation
/// at lag 16 raises the tail, `docs/gates/rx_front.md` 2026-11-21); the filtered one sets the
/// threshold. Phase 2 measures Pd within 80 samples of the STF start and the mean detection
/// latency from the STF start, on AWGN and static TGn D frames with CFO ±235 kHz, as `pd`
/// does (frames unfiltered, as in `pd`).
fn tune(million: usize) {
    const LS: [usize; 6] = [32, 40, 48, 56, 64, 72];
    const RUNS: [usize; 6] = [1, 2, 4, 6, 8, 12];
    const BUDGET: f64 = 5e-8;
    let grid: Vec<f64> = (0..=100).map(|i| 0.30 + 0.005 * i as f64).collect();
    let cfg = RxConfig::new(FS);
    let per_thread = million.div_ceil(threads());
    println!("# rxfront tune: detector A, window L x run length at the 1 FA/s budget");
    println!(
        "# phase 1: {} threads x {per_thread} M noise samples per L and noise; threshold = lowest on a 0.005 grid with events/sample <= {BUDGET:.0e}",
        threads()
    );
    let h = lowpass(0.415, 65);
    let mut thresholds = Vec::new();
    for (ni, nname) in ["white", "±8.3 MHz"].into_iter().enumerate() {
        // counts[l][r][g]
        let res = par(|t| {
            let mut rng = Rng::new(0x08c0_0000 + ((ni as u64) << 20) + t as u64);
            let mut c = vec![vec![vec![0u64; grid.len()]; RUNS.len()]; LS.len()];
            let mut n = 0u64;
            for _ in 0..per_thread {
                let x = noise(1_000_000, &mut rng);
                let x = if ni == 1 { fir(&x, &h) } else { x };
                let y = front(&x, &cfg);
                n += (y.len() - 200) as u64;
                for (li, &l) in LS.iter().enumerate() {
                    let m = autocorrelation_metric(&y, l);
                    let valid = &m[200..];
                    for (ri, &r) in RUNS.iter().enumerate() {
                        // Counted as `rx_front::events` does, re-arming after each event.
                        for (gi, &g) in grid.iter().enumerate() {
                            let mut run = 0usize;
                            let mut k = 0u64;
                            for &v in valid {
                                if v >= g {
                                    run += 1;
                                    if run >= r {
                                        k += 1;
                                        run = 0;
                                    }
                                } else {
                                    run = 0;
                                }
                            }
                            c[li][ri][gi] += k;
                            if k == 0 {
                                // No run of r at g: none at any higher threshold either.
                                break;
                            }
                        }
                    }
                }
            }
            (c, n)
        });
        let n: u64 = res.iter().map(|r| r.1).sum();
        println!("\n## {nname} noise, n = {n} samples per L");
        println!("# L   run  threshold  events/sample there               rate at today's 0.575");
        // Today's threshold is a grid point (0.30 + 0.005·55); the column is its rate.
        let Some(g575) = grid
            .iter()
            .position(|g| (g - AUTOCORR_THRESHOLD).abs() < 1e-9)
        else {
            println!("# today's threshold is not on the grid");
            return;
        };
        let mut chosen = Vec::new();
        for (li, &l) in LS.iter().enumerate() {
            for (ri, &r) in RUNS.iter().enumerate() {
                let rate =
                    |gi: usize| res.iter().map(|x| x.0[li][ri][gi]).sum::<u64>() as f64 / n as f64;
                // The budget itself, and with a margin of 2 and 4 (today's threshold has about
                // 4 under this noise): for L 48 to 64 those rows go to phase 2 as well.
                for (mi, margin) in [1.0, 2.0, 4.0].into_iter().enumerate() {
                    if let Some(gi) = (0..grid.len()).find(|&gi| rate(gi) <= BUDGET / margin) {
                        println!(
                            "  {l:<3} {r:<4} {:.3}      {:.1e}  (margin {margin})  {:.1e}",
                            grid[gi],
                            rate(gi),
                            rate(g575)
                        );
                        if mi == 0 || (48..=64).contains(&l) {
                            chosen.push((l, r, grid[gi]));
                        }
                    } else {
                        println!("  {l:<3} {r:<4} none on the grid (margin {margin})");
                    }
                }
            }
        }
        // The white-noise thresholds are printed only; the filtered pass (last) sets them.
        thresholds = chosen;
    }
    let mut chosen = thresholds;
    chosen.push((AUTOCORR_LEN, AUTOCORR_RUN, AUTOCORR_THRESHOLD));

    let f = preamble();
    let frames = 4000usize;
    let points: [(&str, Channel, f64); 5] = [
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("AWGN 2 dB", Channel::Awgn, 2.0),
        ("AWGN 4 dB", Channel::Awgn, 4.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
        ("TGn D 9 dB", Channel::Tgn(TgnModel::D), 9.0),
    ];
    let fpt = frames.div_ceil(threads());
    println!(
        "\n# phase 2, thresholds of the ±8.3 MHz noise: {} frames per point (the same frames for every row); Pd within 80 samples of the STF start, latency = mean (detection - STF start) in samples",
        fpt * threads()
    );
    println!(
        "# L   run  thr    {}",
        points
            .iter()
            .map(|p| format!("{:>10}: Pd    lat", p.0))
            .collect::<Vec<_>>()
            .join(" |")
    );
    let rows = chosen.len();
    // stats[row][point] = (det, latency sum)
    let stats = par(|t| {
        let mut out = vec![vec![(0usize, 0usize); points.len()]; rows];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (pi * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                for (ci, &(l, r, th)) in chosen.iter().enumerate() {
                    let m = autocorrelation_metric(&y, l);
                    if let Some(d) = first_run(&m, 0, th, r) {
                        if d >= lead && d < lead + 80 {
                            out[ci][pi].0 += 1;
                            out[ci][pi].1 += d - lead;
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    for (ci, &(l, r, th)) in chosen.iter().enumerate() {
        let cells: Vec<String> = (0..points.len())
            .map(|pi| {
                let det: usize = stats.iter().map(|s| s[ci][pi].0).sum();
                let lat: usize = stats.iter().map(|s| s[ci][pi].1).sum();
                let mean = if det > 0 {
                    lat as f64 / det as f64
                } else {
                    f64::NAN
                };
                format!("{:>12.4} {:5.1}", det as f64 / total, mean)
            })
            .collect();
        let tag = if ci + 1 == rows {
            "  (today's constants)"
        } else {
            ""
        };
        println!("  {l:<3} {r:<4} {th:.3} {}{tag}", cells.join(" |"));
    }
}

/// Energy rise at each sample: 10·log10 of the mean power over the last `short` samples over
/// the mean power over `long` samples ending `gap` samples before the short window; −∞ where
/// the long window is not yet full.
fn energy_rise_db(y: &[C], short: usize, gap: usize, long: usize) -> Vec<f64> {
    let mut cum = Vec::with_capacity(y.len() + 1);
    cum.push(0.0);
    for s in y {
        let last = cum.last().copied().unwrap_or(0.0);
        cum.push(last + s.0 * s.0 + s.1 * s.1);
    }
    (0..y.len())
        .map(|n| {
            let span = short + gap + long;
            if n + 1 < span {
                return f64::NEG_INFINITY;
            }
            let e = n + 1;
            let ps = (cum[e] - cum[e - short]) / short as f64;
            let l_end = e - short - gap;
            let pl = (cum[l_end] - cum[l_end - long]) / long as f64;
            if pl <= 0.0 {
                f64::INFINITY
            } else {
                10.0 * (ps / pl).log10()
            }
        })
        .collect()
}

/// Events of a run of `r` samples where both the metric ≥ `th` and the rise ≥ `rho_db` (the
/// rule of `rx_front::events` on the joint condition, re-arming after each).
fn joint_events(m: &[f64], rise: &[f64], th: f64, rho_db: f64, r: usize) -> u64 {
    let (mut run, mut k) = (0usize, 0u64);
    for (v, e) in m.iter().zip(rise) {
        if *v >= th && *e >= rho_db {
            run += 1;
            if run >= r {
                k += 1;
                run = 0;
            }
        } else {
            run = 0;
        }
    }
    k
}

/// R0-08c: detector A gated by an energy rise. A packet raises the power at its start, noise
/// does not: an event needs the run of `tune` and, on the same samples, the mean power of the
/// last 64 samples at least ρ dB above that of 128 samples ending 16 before them. Phase 1, on
/// `million` M samples of ±8.3 MHz filtered noise per case: the lowest threshold on `tune`'s
/// grid within the budget with a margin of 2, for each window, run and ρ. Phase 2: Pd and
/// latency as in `tune` (the same frame seeds).
fn rise(million: usize) {
    const CASES: [(usize, usize); 4] = [(48, 4), (48, 8), (56, 6), (56, 8)];
    const RHOS: [f64; 7] = [f64::NEG_INFINITY, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0];
    const BUDGET: f64 = 5e-8 / 2.0;
    const SHORT: usize = 64;
    const GAP: usize = 16;
    const LONG: usize = 128;
    let grid: Vec<f64> = (0..=100).map(|i| 0.30 + 0.005 * i as f64).collect();
    let cfg = RxConfig::new(FS);
    let h = lowpass(0.415, 65);
    let per_thread = million.div_ceil(threads());
    println!("# rxfront rise: detector A gated by an energy rise (last {SHORT} samples over {LONG} ending {GAP} before), ±8.3 MHz noise");
    println!(
        "# phase 1: {} threads x {per_thread} M samples; threshold = lowest on a 0.005 grid with events/sample <= {BUDGET:.1e} (margin 2)",
        threads()
    );
    let res = par(|t| {
        let mut rng = Rng::new(0x08c2_0000 + t as u64);
        let mut c = vec![vec![vec![0u64; grid.len()]; RHOS.len()]; CASES.len()];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let x = fir(&noise(1_000_000, &mut rng), &h);
            let y = front(&x, &cfg);
            let e = energy_rise_db(&y, SHORT, GAP, LONG);
            n += (y.len() - 400) as u64;
            for (ci, &(l, r)) in CASES.iter().enumerate() {
                let m = autocorrelation_metric(&y, l);
                for (ri, &rho) in RHOS.iter().enumerate() {
                    for (gi, &g) in grid.iter().enumerate() {
                        let k = joint_events(&m[400..], &e[400..], g, rho, r);
                        c[ci][ri][gi] += k;
                        if k == 0 {
                            // Fewer samples qualify at a higher threshold: no run there either.
                            break;
                        }
                    }
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    println!("# L   run  rise     threshold  events/sample   (n = {n})");
    let mut chosen = Vec::new();
    for (ci, &(l, r)) in CASES.iter().enumerate() {
        for (ri, &rho) in RHOS.iter().enumerate() {
            let rate =
                |gi: usize| res.iter().map(|x| x.0[ci][ri][gi]).sum::<u64>() as f64 / n as f64;
            if let Some(gi) = (0..grid.len()).find(|&gi| rate(gi) <= BUDGET) {
                println!(
                    "  {l:<3} {r:<4} {rho:>5.1} dB  {:.3}      {:.1e}",
                    grid[gi],
                    rate(gi)
                );
                chosen.push((l, r, rho, grid[gi]));
            } else {
                println!("  {l:<3} {r:<4} {rho:>5.1} dB  none on the grid");
            }
        }
    }

    let f = preamble();
    let points: [(&str, Channel, f64); 6] = [
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("AWGN 2 dB", Channel::Awgn, 2.0),
        ("AWGN 4 dB", Channel::Awgn, 4.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
        ("TGn D 9 dB", Channel::Tgn(TgnModel::D), 9.0),
        // Last, so that the other points keep the frame seeds of `tune`.
        ("AWGN −2 dB", Channel::Awgn, -2.0),
    ];
    let fpt = 4000usize.div_ceil(threads());
    println!(
        "\n# phase 2: {} frames per point (the seeds of `tune`); Pd within 80 samples of the STF start, latency = mean (detection - STF start)",
        fpt * threads()
    );
    println!(
        "# L   run  rise     thr    {}",
        points
            .iter()
            .map(|p| format!("{:>10}: Pd    lat", p.0))
            .collect::<Vec<_>>()
            .join(" |")
    );
    let rows = chosen.len();
    let stats = par(|t| {
        let mut out = vec![vec![(0usize, 0usize); points.len()]; rows];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (pi * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                let e = energy_rise_db(&y, SHORT, GAP, LONG);
                for (ci, &(l, r, rho, th)) in chosen.iter().enumerate() {
                    let m = autocorrelation_metric(&y, l);
                    let q: Vec<f64> = m
                        .iter()
                        .zip(&e)
                        .map(|(v, ev)| if *ev >= rho { *v } else { 0.0 })
                        .collect();
                    if let Some(d) = first_run(&q, 0, th, r) {
                        if d >= lead && d < lead + 80 {
                            out[ci][pi].0 += 1;
                            out[ci][pi].1 += d - lead;
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    for (ci, &(l, r, rho, th)) in chosen.iter().enumerate() {
        let cells: Vec<String> = (0..points.len())
            .map(|pi| {
                let det: usize = stats.iter().map(|s| s[ci][pi].0).sum();
                let lat: usize = stats.iter().map(|s| s[ci][pi].1).sum();
                let mean = if det > 0 {
                    lat as f64 / det as f64
                } else {
                    f64::NAN
                };
                format!("{:>12.4} {:5.1}", det as f64 / total, mean)
            })
            .collect();
        println!(
            "  {l:<3} {r:<4} {rho:>5.1} dB  {th:.3} {}",
            cells.join(" |")
        );
    }
}

/// R0-08c, open question 6: detector A in the TDMA mode, searching only inside the slot's
/// window, one part in D of the time (D = 250: a 20 µs window in R0-18's 5 ms frame). The
/// budget stays 1 false event a second, so a searched sample may give D times more: 2.5·10⁻⁸·D
/// events a sample with the margin of 2. The shipped rule (L 48, run 8, ρ 2 dB; θ 0.425 at
/// D = 1, `rise`) keeps its window, run and rise; only θ moves. Phase 1, on `million` M samples
/// of ±8.3 MHz filtered noise: the lowest θ on a 0.005 grid within each D's budget. Phase 2:
/// `rise`'s frames (the same seeds, the window opening 200 to 400 samples before the STF):
/// Pd within 80 samples of the STF start, and `early` = frames whose first event falls in the
/// window before the STF (in hardware, a search that runs and fails while the packet passes).
fn slot(million: usize) {
    const DUTIES: [f64; 5] = [1.0, 10.0, 100.0, 250.0, 1000.0];
    const BUDGET: f64 = 5e-8 / 2.0;
    const L: usize = 48;
    const RUN: usize = 8;
    const RHO: f64 = 2.0;
    const SHIPPED: f64 = 0.425;
    let grid: Vec<f64> = (0..=100).map(|i| 0.20 + 0.005 * i as f64).collect();
    let cfg = RxConfig::new(FS);
    let h = lowpass(0.415, 65);
    let per_thread = million.div_ceil(threads());
    println!("# rxfront slot: detector A (L {L}, run {RUN}, rise {RHO} dB) searching one part in D of the time, the budget 1 FA/s");
    println!(
        "# phase 1: {} threads x {per_thread} M samples of ±8.3 MHz noise; θ = lowest on a 0.005 grid with events/sample <= {BUDGET:.1e}·D (margin 2)",
        threads()
    );
    let res = par(|t| {
        let mut rng = Rng::new(0x08c6_0000 + t as u64);
        let mut c = vec![0u64; grid.len()];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let x = fir(&noise(1_000_000, &mut rng), &h);
            let y = front(&x, &cfg);
            let e = energy_rise_db(&y, 64, 16, 128);
            n += (y.len() - 400) as u64;
            let m = autocorrelation_metric(&y, L);
            for (gi, &g) in grid.iter().enumerate() {
                let k = joint_events(&m[400..], &e[400..], g, RHO, RUN);
                c[gi] += k;
                if k == 0 {
                    break;
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    let rate = |gi: usize| res.iter().map(|x| x.0[gi]).sum::<u64>() as f64 / n as f64;
    println!("# D      window/5 ms   θ       events/sample  (n = {n})");
    let mut chosen = Vec::new();
    for &d in &DUTIES {
        let found = (0..grid.len()).find(|&gi| rate(gi) <= BUDGET * d);
        // At D = 1 the sample is too small to resolve the budget: the shipped θ, measured on
        // 2000 M samples by `rise`, stands.
        let th = if d == 1.0 {
            SHIPPED
        } else {
            found.map_or(f64::NAN, |gi| grid[gi])
        };
        let shown = found.map_or(f64::NAN, rate);
        println!(
            "  {d:<6} {:>7.1} µs   {th:.3}   {shown:.1e}{}",
            5000.0 / d,
            if d == 1.0 {
                "  (shipped θ; this run's rate at the grid's θ)"
            } else {
                ""
            }
        );
        if th.is_finite() {
            chosen.push((d, th));
        }
    }

    let f = preamble();
    let points: [(&str, Channel, f64); 7] = [
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("AWGN 2 dB", Channel::Awgn, 2.0),
        ("AWGN 4 dB", Channel::Awgn, 4.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
        ("TGn D 9 dB", Channel::Tgn(TgnModel::D), 9.0),
        ("AWGN −2 dB", Channel::Awgn, -2.0),
        ("AWGN −4 dB", Channel::Awgn, -4.0),
    ];
    let fpt = 4000usize.div_ceil(threads());
    println!(
        "\n# phase 2: {} frames per point (`rise`'s seeds); Pd within 80 samples of the STF start; early = first event before the STF",
        fpt * threads()
    );
    println!(
        "# D      θ      {}",
        points
            .iter()
            .map(|p| format!("{:>10}: Pd   early", p.0))
            .collect::<Vec<_>>()
            .join(" |")
    );
    let rows = chosen.len();
    let stats = par(|t| {
        let mut out = vec![vec![(0usize, 0usize); points.len()]; rows];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (pi * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                let e = energy_rise_db(&y, 64, 16, 128);
                let m = autocorrelation_metric(&y, L);
                let q: Vec<f64> = m
                    .iter()
                    .zip(&e)
                    .map(|(v, ev)| if *ev >= RHO { *v } else { 0.0 })
                    .collect();
                for (ci, &(_, th)) in chosen.iter().enumerate() {
                    match first_run(&q, 0, th, RUN) {
                        Some(d) if d >= lead && d < lead + 80 => out[ci][pi].0 += 1,
                        Some(d) if d < lead => out[ci][pi].1 += 1,
                        _ => {}
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    for (ci, &(d, th)) in chosen.iter().enumerate() {
        let cells: Vec<String> = (0..points.len())
            .map(|pi| {
                let det: usize = stats.iter().map(|s| s[ci][pi].0).sum();
                let early: usize = stats.iter().map(|s| s[ci][pi].1).sum();
                format!("{:>12.4} {:6.4}", det as f64 / total, early as f64 / total)
            })
            .collect();
        println!("  {d:<6} {th:.3} {}", cells.join(" |"));
    }
}

/// R0-08c: open question 6 for detector B, and the hybrid A + B, inside the TDMA slot's
/// window. As `slot`, on its noise, its duties D, its budget (1 FA/s with a margin of 2,
/// spent on one sample in D) and its seven points with `rise`'s frame seeds; four rules:
/// A as shipped (L 48, run 8, 2 dB rise), B with sign taps, B with exact taps (both four
/// periods, run 1, no rise: the matched filter is the shape check), and A ∨ exact B, each
/// held to half the budget (the union's rate is at most the sum). Phase 1 sets each rule's
/// θ per D; phase 2 counts, per frame, the first event: within 80 samples of the STF start
/// (Pd, as `slot`), 80 to 160 after it (late: still in the STF, outside the window the
/// timing search assumes), or before it (early).
/// One rule of `slotb`'s phase 1: metric, rise, θ grid, ρ in dB, run.
type SlotCase<'a> = (&'a [f64], &'a [f64], &'a [f64], f64, usize);

fn slotb(million: usize) {
    const DUTIES: [f64; 5] = [1.0, 10.0, 100.0, 250.0, 1000.0];
    const BUDGET: f64 = 5e-8 / 2.0;
    const L: usize = 48;
    const RUN: usize = 8;
    const RHO: f64 = 2.0;
    // Rules: 0 A, 1 B sign, 2 B exact, 3 A at half, 4 B exact at half.
    let grids: [Vec<f64>; 2] = [
        (0..=100).map(|i| 0.20 + 0.005 * i as f64).collect(),
        (0..=120).map(|i| 0.05 + 0.005 * i as f64).collect(),
    ];
    let taps = [matched_filter_taps(), short_training_period()];
    let cfg = RxConfig::new(FS);
    let h = lowpass(0.415, 65);
    let per_thread = million.div_ceil(threads());
    println!("# rxfront slotb: detector B (sign and exact taps, {MATCHED_PERIODS} periods, run 1) and A ∨ exact B inside the slot's window; A as `slot` (L {L}, run {RUN}, rise {RHO} dB)");
    println!(
        "# phase 1: {} threads x {per_thread} M samples of ±8.3 MHz noise (`slot`'s seed per thread); θ = lowest on a 0.005 grid with events/sample <= {BUDGET:.1e}·D, or half that for the two halves of A ∨ B",
        threads()
    );
    let res = par(|t| {
        let mut rng = Rng::new(0x08c6_0000 + t as u64);
        let mut c = [
            vec![0u64; grids[0].len()],
            vec![0u64; grids[1].len()],
            vec![0u64; grids[1].len()],
        ];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let x = fir(&noise(1_000_000, &mut rng), &h);
            let y = front(&x, &cfg);
            n += (y.len() - 400) as u64;
            let e = energy_rise_db(&y, 64, 16, 128);
            let none = vec![f64::INFINITY; y.len()];
            let ma = autocorrelation_metric(&y, L);
            let mb = taps.map(|q| matched_filter_metric(&y, &q));
            let cases: [SlotCase; 3] = [
                (&ma, &e, &grids[0], RHO, RUN),
                (&mb[0], &none, &grids[1], f64::NEG_INFINITY, MATCHED_RUN),
                (&mb[1], &none, &grids[1], f64::NEG_INFINITY, MATCHED_RUN),
            ];
            for (ci, (m, r, g, rho, run)) in cases.iter().enumerate() {
                for (gi, &th) in g.iter().enumerate() {
                    let k = joint_events(&m[400..], &r[400..], th, *rho, *run);
                    c[ci][gi] += k;
                    if k == 0 {
                        break;
                    }
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    let rate =
        |ci: usize, gi: usize| res.iter().map(|x| x.0[ci][gi]).sum::<u64>() as f64 / n as f64;
    let pick = |ci: usize, budget: f64| {
        let g = &grids[ci.min(1)];
        (0..g.len())
            .find(|&gi| rate(ci, gi) <= budget)
            .map(|gi| g[gi])
    };
    println!("# D      window/5 ms   θ A     θ B sign  θ B exact  θ A half  θ B half   (n = {n})");
    let mut chosen: Vec<(f64, [f64; 5])> = Vec::new();
    for &d in &DUTIES {
        let b = BUDGET * d;
        let th = [
            pick(0, b),
            pick(1, b),
            pick(2, b),
            pick(0, b / 2.0),
            pick(2, b / 2.0),
        ];
        let show = |v: Option<f64>| v.map_or("  -  ".to_string(), |v| format!("{v:.3}"));
        println!(
            "  {d:<6} {:>7.1} µs   {}   {}     {}      {}     {}",
            5000.0 / d,
            show(th[0]),
            show(th[1]),
            show(th[2]),
            show(th[3]),
            show(th[4])
        );
        if th.iter().all(Option::is_some) {
            chosen.push((d, th.map(|v| v.unwrap_or(f64::NAN))));
        }
    }

    let f = preamble();
    let points: [(&str, Channel, f64); 7] = [
        ("AWGN −4 dB", Channel::Awgn, -4.0),
        ("AWGN −2 dB", Channel::Awgn, -2.0),
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("AWGN 2 dB", Channel::Awgn, 2.0),
        ("AWGN 4 dB", Channel::Awgn, 4.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
        ("TGn D 9 dB", Channel::Tgn(TgnModel::D), 9.0),
    ];
    // `slot`'s order of points, so the frame seeds (by the point's index there) match it.
    let seed_index = [6usize, 5, 0, 1, 2, 3, 4];
    let fpt = 4000usize.div_ceil(threads());
    let names = ["A", "B sign", "B exact", "A ∨ B exact"];
    let rows = chosen.len();
    // [row][rule][point] = (pd, late, early)
    let stats = par(|t| {
        let mut out = vec![vec![vec![(0usize, 0usize, 0usize); points.len()]; names.len()]; rows];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (seed_index[pi] * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                let e = energy_rise_db(&y, 64, 16, 128);
                let qa: Vec<f64> = autocorrelation_metric(&y, L)
                    .iter()
                    .zip(&e)
                    .map(|(v, ev)| if *ev >= RHO { *v } else { 0.0 })
                    .collect();
                let mb = taps.map(|q| matched_filter_metric(&y, &q));
                for (ri, &(_, th)) in chosen.iter().enumerate() {
                    let first = [
                        first_run(&qa, 0, th[0], RUN),
                        first_run(&mb[0], 0, th[1], MATCHED_RUN),
                        first_run(&mb[1], 0, th[2], MATCHED_RUN),
                        match (
                            first_run(&qa, 0, th[3], RUN),
                            first_run(&mb[1], 0, th[4], MATCHED_RUN),
                        ) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        },
                    ];
                    for (k, d) in first.iter().enumerate() {
                        let cell = &mut out[ri][k][pi];
                        match *d {
                            Some(d) if d < lead => cell.2 += 1,
                            Some(d) if d < lead + 80 => cell.0 += 1,
                            Some(d) if d < lead + 160 => cell.1 += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    println!(
        "\n# phase 2: {} frames per point; Pd = first event within 80 samples of the STF start; late = 80 to 160; early = before the STF",
        fpt * threads()
    );
    println!(
        "# D      rule          {}",
        points
            .iter()
            .map(|p| format!("{:>10}: Pd  late  early", p.0))
            .collect::<Vec<_>>()
            .join(" |")
    );
    for (ri, &(d, _)) in chosen.iter().enumerate() {
        for (k, name) in names.iter().enumerate() {
            let cells: Vec<String> = (0..points.len())
                .map(|pi| {
                    let s = (0..stats.len()).fold((0, 0, 0), |a, t| {
                        let c = stats[t][ri][k][pi];
                        (a.0 + c.0, a.1 + c.1, a.2 + c.2)
                    });
                    format!(
                        "{:>11.4} {:5.4} {:5.4}",
                        s.0 as f64 / total,
                        s.1 as f64 / total,
                        s.2 as f64 / total
                    )
                })
                .collect();
            println!("  {d:<6} {name:<13} {}", cells.join(" |"));
        }
    }
}

/// The STF period with I and Q rounded to `bits`-bit signed integers (the largest component
/// at 2^(bits−1) − 1). Detector B's metric is normalised by ‖q‖², so the scale is free.
fn stf_taps_bits(bits: u32) -> [C; 16] {
    let p = short_training_period();
    let max = p
        .iter()
        .fold(0.0f64, |m, s| m.max(s.0.abs()).max(s.1.abs()));
    let k = f64::from((1u32 << (bits - 1)) - 1) / max;
    p.map(|s| ((s.0 * k).round(), (s.1 * k).round()))
}

/// R0-08c, for Q22: how many bits detector B's taps need. The hybrid A ∨ B of `slotb` at
/// the whole frame (D 1) and the 20 µs window (D 250), with B's taps rounded to 2, 3, 4, 5
/// and 8 bits a component and exact. A keeps `slotb`'s half-budget thresholds (0.435,
/// 0.290); B's are set on `slot`'s noise at half the budget, per width; then `slotb`'s
/// frames (Pd within 80 samples of the STF start, late 80 to 160).
fn slotbq(million: usize) {
    const BITS: [u32; 6] = [2, 3, 4, 5, 8, 0];
    const BUDGET: f64 = 5e-8 / 2.0 / 2.0;
    const DUTIES: [(f64, f64); 2] = [(1.0, 0.435), (250.0, 0.290)];
    const L: usize = 48;
    const RUN: usize = 8;
    const RHO: f64 = 2.0;
    let grid: Vec<f64> = (0..=120).map(|i| 0.05 + 0.005 * i as f64).collect();
    let taps: Vec<[C; 16]> = BITS
        .iter()
        .map(|&b| {
            if b == 0 {
                short_training_period()
            } else {
                stf_taps_bits(b)
            }
        })
        .collect();
    let label = |b: u32| {
        if b == 0 {
            "exact".to_string()
        } else {
            format!("{b} bits")
        }
    };
    let cfg = RxConfig::new(FS);
    let h = lowpass(0.415, 65);
    let per_thread = million.div_ceil(threads());
    println!("# rxfront slotbq: A ∨ B with B's taps rounded (bits a component, the largest at 2^(bits-1)-1); A at slotb's half-budget θ");
    for (b, t) in BITS.iter().zip(&taps) {
        let s: Vec<String> = t.iter().map(|c| format!("{}{:+}j", c.0, c.1)).collect();
        if *b != 0 && *b <= 4 {
            println!("#   taps {}: {}", label(*b), s.join(" "));
        }
    }
    println!(
        "# phase 1: {} threads x {per_thread} M samples of ±8.3 MHz noise; B's θ = lowest on a 0.005 grid with events/sample <= {BUDGET:.2e}·D",
        threads()
    );
    let none_rho = f64::NEG_INFINITY;
    let res = par(|t| {
        let mut rng = Rng::new(0x08c6_0000 + t as u64);
        let mut c = vec![vec![0u64; grid.len()]; taps.len()];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let x = fir(&noise(1_000_000, &mut rng), &h);
            let y = front(&x, &cfg);
            n += (y.len() - 400) as u64;
            let none = vec![f64::INFINITY; y.len()];
            for (ti, q) in taps.iter().enumerate() {
                let m = matched_filter_metric(&y, q);
                for (gi, &th) in grid.iter().enumerate() {
                    let k = joint_events(&m[400..], &none[400..], th, none_rho, MATCHED_RUN);
                    c[ti][gi] += k;
                    if k == 0 {
                        break;
                    }
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    let rate =
        |ti: usize, gi: usize| res.iter().map(|x| x.0[ti][gi]).sum::<u64>() as f64 / n as f64;
    // th[duty][taps]
    let th: Vec<Vec<f64>> = DUTIES
        .iter()
        .map(|&(d, _)| {
            (0..taps.len())
                .map(|ti| {
                    (0..grid.len())
                        .find(|&gi| rate(ti, gi) <= BUDGET * d)
                        .map_or(f64::NAN, |gi| grid[gi])
                })
                .collect()
        })
        .collect();
    println!("# B's θ (n = {n})");
    for (di, &(d, _)) in DUTIES.iter().enumerate() {
        let s: Vec<String> = BITS
            .iter()
            .zip(&th[di])
            .map(|(b, v)| format!("{}: {v:.3}", label(*b)))
            .collect();
        println!("  D {d:<6} {}", s.join("   "));
    }

    let f = preamble();
    let points: [(&str, Channel, f64); 4] = [
        ("AWGN −4 dB", Channel::Awgn, -4.0),
        ("AWGN −2 dB", Channel::Awgn, -2.0),
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
    ];
    let seed_index = [6usize, 5, 0, 3];
    let fpt = 4000usize.div_ceil(threads());
    // [duty][taps][point] = (pd, late)
    let stats = par(|t| {
        let mut out = vec![vec![vec![(0usize, 0usize); points.len()]; taps.len()]; DUTIES.len()];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (seed_index[pi] * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                let e = energy_rise_db(&y, 64, 16, 128);
                let qa: Vec<f64> = autocorrelation_metric(&y, L)
                    .iter()
                    .zip(&e)
                    .map(|(v, ev)| if *ev >= RHO { *v } else { 0.0 })
                    .collect();
                let mb: Vec<Vec<f64>> = taps.iter().map(|q| matched_filter_metric(&y, q)).collect();
                for (di, &(_, tha)) in DUTIES.iter().enumerate() {
                    let a = first_run(&qa, 0, tha, RUN);
                    for (ti, m) in mb.iter().enumerate() {
                        let b = first_run(m, 0, th[di][ti], MATCHED_RUN);
                        let first = match (a, b) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        };
                        let cell = &mut out[di][ti][pi];
                        match first {
                            Some(d) if d >= lead && d < lead + 80 => cell.0 += 1,
                            Some(d) if d >= lead + 80 && d < lead + 160 => cell.1 += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    println!(
        "\n# phase 2: {} frames per point; A ∨ B, Pd (late)",
        fpt * threads()
    );
    for (di, &(d, _)) in DUTIES.iter().enumerate() {
        for (ti, b) in BITS.iter().enumerate() {
            let cells: Vec<String> = (0..points.len())
                .map(|pi| {
                    let s = stats.iter().fold((0, 0), |a, st| {
                        (a.0 + st[di][ti][pi].0, a.1 + st[di][ti][pi].1)
                    });
                    format!(
                        "{}: {:.4} ({:.4})",
                        points[pi].0,
                        s.0 as f64 / total,
                        s.1 as f64 / total
                    )
                })
                .collect();
            println!("  D {d:<6} {:<8} {}", label(*b), cells.join(" | "));
        }
    }
}

/// R0-08c, Q22 (G2): detector B in integer arithmetic (`detector_b_trace_fixed`: 3-bit taps,
/// samples at 13 bits) against the float metric with the same taps on the unrounded samples.
/// The samples are scaled so that each record's rms is 15 dB below full scale (2048), as
/// `g1_rx_detector_b` does. Phase 1 (`million` M samples of ±8.3 MHz noise): events a sample
/// of each on a 0.005 grid of θ_B, the lowest within half the 1 FA/s budget at D 1 and
/// D 250 (as `slotbq`). Phase 2: B alone, Pd (first event within 80 samples of the STF's
/// start) of each at its own θ_B, on `slotb`'s frames.
fn slotbfix(million: usize) {
    const BUDGET: f64 = 5e-8 / 2.0 / 2.0;
    const DUTIES: [f64; 2] = [1.0, 250.0];
    let grid: Vec<f64> = (0..=80).map(|i| 0.20 + 0.005 * i as f64).collect();
    let qi = detector_b_taps();
    let q: [C; 16] = qi.map(|t| (t.0 as f64, t.1 as f64));
    let q_energy: f64 = q.iter().map(|t| t.0 * t.0 + t.1 * t.1).sum();
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let h = lowpass(0.415, 65);
    let to_int = |y: &[C]| -> Vec<(i64, i64)> {
        let k = 2048.0 * 10f64.powf(-15.0 / 20.0) / mean_power(y).sqrt();
        y.iter()
            .map(|v| {
                (
                    ((v.0 * k).round() as i64).clamp(-4095, 4095),
                    ((v.1 * k).round() as i64).clamp(-4095, 4095),
                )
            })
            .collect()
    };
    // The integer metric num/(‖q‖²·E) of each sample, 0 before a full window.
    let int_metric = |y: &[(i64, i64)]| -> Vec<f64> {
        detector_b_trace_fixed(y, &vec![true; y.len()], &fx)
            .iter()
            .map(|t| {
                if t.e > 0 && t.num > 0 {
                    t.num as f64 / (q_energy * t.e as f64)
                } else {
                    0.0
                }
            })
            .collect()
    };
    let per_thread = million.div_ceil(threads());
    println!("# rxfront slotbfix: detector B, 3-bit taps, integer (13-bit samples) against float");
    println!(
        "# phase 1: {} threads x {per_thread} M samples of ±8.3 MHz noise at -15 dBFS rms",
        threads()
    );
    let res = par(|t| {
        let mut rng = Rng::new(0x08c6_0000 + t as u64);
        let mut c = vec![vec![0u64; grid.len()]; 2];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let x = fir(&noise(1_000_000, &mut rng), &h);
            let y = front(&x, &cfg);
            n += (y.len() - 400) as u64;
            let ms = [matched_filter_metric(&y, &q), int_metric(&to_int(&y))];
            for (k, m) in ms.iter().enumerate() {
                for (gi, &th) in grid.iter().enumerate() {
                    let e = m[400..].iter().filter(|&&v| v >= th).count() as u64;
                    c[k][gi] += e;
                    if e == 0 {
                        break;
                    }
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    let rate = |k: usize, gi: usize| res.iter().map(|x| x.0[k][gi]).sum::<u64>() as f64 / n as f64;
    let th: Vec<[f64; 2]> = DUTIES
        .iter()
        .map(|&d| {
            [0, 1].map(|k| {
                (0..grid.len())
                    .find(|&gi| rate(k, gi) <= BUDGET * d)
                    .map_or(f64::NAN, |gi| grid[gi])
            })
        })
        .collect();
    println!("# θ_B at half the budget (n = {n}): float / integer");
    for (di, d) in DUTIES.iter().enumerate() {
        println!("  D {d:<6} {:.3} / {:.3}", th[di][0], th[di][1]);
    }
    for gi in (0..grid.len()).step_by(5) {
        println!(
            "  θ {:.3}: events/sample float {:.2e} integer {:.2e}",
            grid[gi],
            rate(0, gi),
            rate(1, gi)
        );
    }

    let f = preamble();
    let points: [(&str, Channel, f64); 4] = [
        ("AWGN −4 dB", Channel::Awgn, -4.0),
        ("AWGN −2 dB", Channel::Awgn, -2.0),
        ("AWGN 0 dB", Channel::Awgn, 0.0),
        ("TGn D 6 dB", Channel::Tgn(TgnModel::D), 6.0),
    ];
    let seed_index = [6usize, 5, 0, 3];
    let fpt = 4000usize.div_ceil(threads());
    // [duty][float, integer][point]
    let stats = par(|t| {
        let mut out = vec![vec![vec![0usize; points.len()]; 2]; DUTIES.len()];
        for (pi, &(_, ch, snr)) in points.iter().enumerate() {
            let mut rng = Rng::new(0x08c1_0000 + (seed_index[pi] * 1000 + t) as u64);
            for _ in 0..fpt {
                let lead = 200 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = match ch {
                    Channel::Awgn => fractional_delay(&x, delay),
                    Channel::Tgn(m) => {
                        Multipath::new(tgn_taps(m, false), Doppler::Static, 1, FS, &mut rng)
                            .apply(&x)
                    }
                };
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                let y = front(&x, &cfg);
                let ms = [matched_filter_metric(&y, &q), int_metric(&to_int(&y))];
                for di in 0..DUTIES.len() {
                    for (k, m) in ms.iter().enumerate() {
                        if let Some(d) = first_run(m, 0, th[di][k], 1) {
                            if d >= lead && d < lead + 80 {
                                out[di][k][pi] += 1;
                            }
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    println!(
        "\n# phase 2: {} frames per point; B alone, Pd within 80 samples",
        fpt * threads()
    );
    for (di, d) in DUTIES.iter().enumerate() {
        for (k, name) in ["float", "integer"].iter().enumerate() {
            let cells: Vec<String> = (0..points.len())
                .map(|pi| {
                    let s: usize = stats.iter().map(|st| st[di][k][pi]).sum();
                    format!("{}: {:.4}", points[pi].0, s as f64 / total)
                })
                .collect();
            println!("  D {d:<6} {name:<8} {}", cells.join(" | "));
        }
    }
}

/// Detector A's sums over chains `0..n`: per sample the metric |ΣC|/√(ΣP1·ΣP2) over the
/// chains (C, P1, P2 each the window of `len` lag-16 products ending at the sample, as
/// `autocorrelation_metric`'s, 0 before a full window) and the energy rise in dB of the power
/// summed over the chains (`energy_rise_db`'s windows).
fn summed_metric(ys: &[Vec<C>], n: usize, len: usize) -> (Vec<f64>, Vec<f64>) {
    const D: usize = 16;
    let t = ys[0].len();
    let mut c = vec![(0.0, 0.0); t];
    let mut p1 = vec![0.0; t];
    let mut p2 = vec![0.0; t];
    let mut pw = vec![0.0; t];
    for y in ys.iter().take(n) {
        // Prefix sums of x(k)·conj(x(k+16)), |x(k)|², |x(k+16)|² over k.
        let mut ca = vec![(0.0, 0.0); t + 1];
        let mut a1 = vec![0.0; t + 1];
        let mut a2 = vec![0.0; t + 1];
        for k in 0..t {
            let (pr, q1, q2) = if k + D < t {
                let (a, b) = (y[k], y[k + D]);
                (
                    (a.0 * b.0 + a.1 * b.1, a.1 * b.0 - a.0 * b.1),
                    a.0 * a.0 + a.1 * a.1,
                    b.0 * b.0 + b.1 * b.1,
                )
            } else {
                ((0.0, 0.0), 0.0, 0.0)
            };
            ca[k + 1] = (ca[k].0 + pr.0, ca[k].1 + pr.1);
            a1[k + 1] = a1[k] + q1;
            a2[k + 1] = a2[k] + q2;
        }
        for m in D..t {
            let k = m - D;
            if k + 1 >= len {
                let lo = k + 1 - len;
                c[m].0 += ca[k + 1].0 - ca[lo].0;
                c[m].1 += ca[k + 1].1 - ca[lo].1;
                p1[m] += a1[k + 1] - a1[lo];
                p2[m] += a2[k + 1] - a2[lo];
            }
        }
        for (w, s) in pw.iter_mut().zip(y) {
            *w += s.0 * s.0 + s.1 * s.1;
        }
    }
    let metric = (0..t)
        .map(|m| {
            if p1[m] > 0.0 && p2[m] > 0.0 {
                ((c[m].0 * c[m].0 + c[m].1 * c[m].1) / (p1[m] * p2[m])).sqrt()
            } else {
                0.0
            }
        })
        .collect();
    // The summed power as the power of one stream, for energy_rise_db's windows.
    let z: Vec<C> = pw.iter().map(|&w| (w.sqrt(), 0.0)).collect();
    (metric, energy_rise_db(&z, 64, 16, 128))
}

/// R0-17, Q17 (the founder, 2026-12-20): detector A's metric summed over the chains of a link
/// against chain 0's alone (Q12), in the model. The shipped rule (L 48, run 8) with the sums
/// ΣC, ΣP1, ΣP2 and the energy rise on the summed power, at the shipped rise (2 dB) and at
/// 1, 0.5 dB and none: the summed rise is steadier than one chain's, so the shipped 2 dB
/// gates the sensitivity (a first run showed it). One θ for each N and rise at the shipped
/// budget (1 FA/s with a margin of 2) on independent ±8.3 MHz noise a chain (phase 1,
/// `million` M samples on 8 chains). Phase 2: Pd (the first event within 80 samples of the
/// STF's start) at N = 1, 2, 4, 8, chain 0's SNR −10 to 2 dB, each chain with a gain of
/// 1 down to 0.65 over eight (the 40-scene table's gains, here lowering the weaker chains'
/// SNR), its own angle, noise and, under TGn D, its own
/// channel; the delay and CFO shared (one clock). The SNR is chain 0's.
fn chains(million: usize) {
    const NS: [usize; 4] = [1, 2, 4, 8];
    const BUDGET: f64 = 5e-8 / 2.0;
    const L: usize = 48;
    const RUN: usize = 8;
    const RHOS: [f64; 4] = [2.0, 1.0, 0.5, f64::NEG_INFINITY];
    let grid: Vec<f64> = (0..=150).map(|i| 0.05 + 0.005 * i as f64).collect();
    let cfg = RxConfig::new(FS);
    let h = lowpass(0.415, 65);
    let cases: Vec<(usize, f64)> = NS
        .iter()
        .flat_map(|&n| RHOS.iter().map(move |&r| (n, r)))
        .collect();
    let rho_label = |r: f64| {
        if r.is_finite() {
            format!("{r} dB")
        } else {
            "none".to_string()
        }
    };
    {
        // One chain: the summed metric is autocorrelation_metric's.
        let mut rng = Rng::new(0x0170_ffff);
        let y = front(&fir(&noise(20_000, &mut rng), &h), &cfg);
        let (m, _) = summed_metric(std::slice::from_ref(&y), 1, L);
        let want = autocorrelation_metric(&y, L);
        let worst = m
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        println!(
            "# check: one chain against autocorrelation_metric, largest difference {worst:.2e}"
        );
    }
    let per_thread = million.div_ceil(threads());
    println!("# rxfront chains: detector A's metric summed over N chains (Q17), L {L}, run {RUN}, rise on the summed power");
    println!(
        "# phase 1: {} threads x {per_thread} M samples on 8 chains of ±8.3 MHz noise; θ = lowest on a 0.005 grid with events/sample <= {BUDGET:.2e}",
        threads()
    );
    let res = par(|t| {
        let mut rng = Rng::new(0x0170_0000 + t as u64);
        let mut c = vec![vec![0u64; grid.len()]; cases.len()];
        let mut n = 0u64;
        for _ in 0..per_thread {
            let ys: Vec<Vec<C>> = (0..8)
                .map(|_| front(&fir(&noise(1_000_000, &mut rng), &h), &cfg))
                .collect();
            n += (ys[0].len() - 400) as u64;
            for (ni, &nc) in NS.iter().enumerate() {
                let (m, r) = summed_metric(&ys, nc, L);
                for (ri, &rho) in RHOS.iter().enumerate() {
                    let ki = ni * RHOS.len() + ri;
                    for (gi, &th) in grid.iter().enumerate() {
                        let k = joint_events(&m[400..], &r[400..], th, rho, RUN);
                        c[ki][gi] += k;
                        if k == 0 {
                            break;
                        }
                    }
                }
            }
        }
        (c, n)
    });
    let n: u64 = res.iter().map(|r| r.1).sum();
    let rate =
        |ni: usize, gi: usize| res.iter().map(|x| x.0[ni][gi]).sum::<u64>() as f64 / n as f64;
    let th: Vec<f64> = (0..cases.len())
        .map(|ni| {
            (0..grid.len())
                .find(|&gi| rate(ni, gi) <= BUDGET)
                .map_or(f64::NAN, |gi| grid[gi])
        })
        .collect();
    println!("# θ (n = {n} samples)");
    for (ki, &(nc, rho)) in cases.iter().enumerate() {
        println!("  N {nc}, rise {}: θ {:.3}", rho_label(rho), th[ki]);
    }

    let f = preamble();
    let snrs: [f64; 7] = [-10.0, -8.0, -6.0, -4.0, -2.0, 0.0, 2.0];
    let channels: [(&str, Channel); 2] = [
        ("AWGN", Channel::Awgn),
        ("TGn D", Channel::Tgn(TgnModel::D)),
    ];
    let fpt = 4000usize.div_ceil(threads());
    // [channel][snr][N]
    let stats = par(|t| {
        let mut out = vec![vec![vec![0usize; cases.len()]; snrs.len()]; channels.len()];
        for (ci, &(_, ch)) in channels.iter().enumerate() {
            for (si, &snr) in snrs.iter().enumerate() {
                let mut rng = Rng::new(0x0171_0000 + ((ci * 16 + si) * 1000 + t) as u64);
                for _ in 0..fpt {
                    let lead = 200 + (rng.uniform() * 200.0) as usize;
                    let delay = rng.uniform();
                    let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                    let ph0 = 2.0 * PI * rng.uniform();
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend_from_slice(&f);
                    x.extend(vec![(0.0, 0.0); 64]);
                    let ys: Vec<Vec<C>> = (0..8)
                        .map(|c| {
                            let g = 1.0 - 0.35 * c as f64 / 7.0;
                            let ang = 2.0 * PI * rng.uniform();
                            let xc = match ch {
                                Channel::Awgn => fractional_delay(&x, delay),
                                Channel::Tgn(m) => Multipath::new(
                                    tgn_taps(m, false),
                                    Doppler::Static,
                                    1,
                                    FS,
                                    &mut rng,
                                )
                                .apply(&x),
                            };
                            let (ca, sa) = (g * ang.cos(), g * ang.sin());
                            let xc: Vec<C> = xc
                                .iter()
                                .map(|v| (v.0 * ca - v.1 * sa, v.0 * sa + v.1 * ca))
                                .collect();
                            let xc = frequency_offset(&xc, cfo, FS, ph0);
                            front(&awgn(&xc, snr, mean_power(&f), &mut rng), &cfg)
                        })
                        .collect();
                    for (ni, &nc) in NS.iter().enumerate() {
                        let (m, r) = summed_metric(&ys, nc, L);
                        for (ri, &rho) in RHOS.iter().enumerate() {
                            let ki = ni * RHOS.len() + ri;
                            let qa: Vec<f64> = m
                                .iter()
                                .zip(&r)
                                .map(|(v, e)| if *e >= rho { *v } else { 0.0 })
                                .collect();
                            if let Some(d) = first_run(&qa, 0, th[ki], RUN) {
                                if d >= lead && d < lead + 80 {
                                    out[ci][si][ki] += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    println!(
        "\n# phase 2: {} frames per point; Pd within 80 samples, chain 0's SNR",
        fpt * threads()
    );
    for (ci, &(name, _)) in channels.iter().enumerate() {
        for &rho in &RHOS {
            println!("  {name}, rise {}", rho_label(rho));
            for (si, snr) in snrs.iter().enumerate() {
                let cells: Vec<String> = cases
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.1 == rho || (c.1.is_infinite() && rho.is_infinite()))
                    .map(|(ki, c)| {
                        let s: usize = stats.iter().map(|st| st[ci][si][ki]).sum();
                        format!("N {}: {:.4}", c.0, s as f64 / total)
                    })
                    .collect();
                println!("    {snr:+.0} dB  {}", cells.join(" | "));
            }
        }
    }
}

/// R0-08c: a threshold that follows the noise. Detector A's metric is normalised by power,
/// so the noise's level does not move it, but its colour does: behind a filter narrower than
/// the ±8.3 MHz the thresholds were set on, neighbouring samples correlate and the metric's
/// idle values rise (`tailbw`: ×5 the events at ±7.5 MHz). Phase 1, per filter (±8.3, 7.5,
/// 6.5, 5 MHz; `million` M samples each): the idle metric's mean m̄ over all samples, and
/// the lowest θ on a 0.005 grid within the budget (1 FA/s, margin 2) for the shipped rule
/// (L 48, run 8, 2 dB rise). Two adaptive rules: the mean shift θ = 0.425 + (m̄ − m̄₀), and
/// θ = m̄ + k·σ with k set at ±8.3 MHz (m̄₀, σ₀). m̄ and σ are the idle metric's, taken as
/// known (long averages: the hardware's estimator is not modelled). Phase 2: Pd of the
/// shipped θ, the two adaptive ones and each filter's own, with the frame and the white
/// noise both passed through the filter (SNR before the filter).
fn adapt(million: usize) {
    const BW: [f64; 4] = [8.3, 7.5, 6.5, 5.0];
    const BUDGET: f64 = 5e-8 / 2.0;
    const L: usize = 48;
    const RUN: usize = 8;
    const RHO: f64 = 2.0;
    const SHIPPED: f64 = 0.425;
    const TAPS: usize = 65;
    let grid: Vec<f64> = (0..=120).map(|i| 0.30 + 0.005 * i as f64).collect();
    let cfg = RxConfig::new(FS);
    let filters: Vec<Vec<f64>> = BW.iter().map(|b| lowpass(b * 1e6 / FS, TAPS)).collect();
    let per_thread = million.div_ceil(threads());
    println!("# rxfront adapt: detector A (L {L}, run {RUN}, rise {RHO} dB) behind channel filters of ±{BW:?} MHz");
    println!(
        "# phase 1: {} threads x {per_thread} M samples per filter; θ = lowest on a 0.005 grid with events/sample <= {BUDGET:.1e}",
        threads()
    );
    let res = par(|t| {
        let mut out = Vec::new();
        for (fi, h) in filters.iter().enumerate() {
            let mut rng = Rng::new(0x08ca_0000 + (fi * 1000 + t) as u64);
            let mut c = vec![0u64; grid.len()];
            let (mut n, mut sum, mut sq) = (0u64, 0.0f64, 0.0f64);
            for _ in 0..per_thread {
                let x = fir(&noise(1_000_000, &mut rng), h);
                let y = front(&x, &cfg);
                let e = energy_rise_db(&y, 64, 16, 128);
                let m = autocorrelation_metric(&y, L);
                n += (y.len() - 400) as u64;
                sum += m[400..].iter().sum::<f64>();
                sq += m[400..].iter().map(|v| v * v).sum::<f64>();
                for (gi, &g) in grid.iter().enumerate() {
                    let k = joint_events(&m[400..], &e[400..], g, RHO, RUN);
                    c[gi] += k;
                    if k == 0 {
                        break;
                    }
                }
            }
            out.push((c, n, sum, sq));
        }
        out
    });
    let mut theta = Vec::new();
    let mut means = Vec::new();
    let mut sigmas = Vec::new();
    println!("# filter   idle mean  idle σ    θ needed   rate at 0.425   θ mean-shift  rate     θ m̄+kσ   rate");
    for fi in 0..BW.len() {
        let n: u64 = res.iter().map(|r| r[fi].1).sum();
        let mean = res.iter().map(|r| r[fi].2).sum::<f64>() / n as f64;
        let sigma = (res.iter().map(|r| r[fi].3).sum::<f64>() / n as f64 - mean * mean).sqrt();
        let rate = |th: f64| {
            // The grid point at or above th (the counts stop at the first zero).
            let gi = grid
                .iter()
                .position(|&g| g >= th - 1e-9)
                .unwrap_or(grid.len() - 1);
            res.iter().map(|r| r[fi].0[gi]).sum::<u64>() as f64 / n as f64
        };
        let need = grid
            .iter()
            .copied()
            .find(|&g| rate(g) <= BUDGET)
            .unwrap_or(f64::NAN);
        means.push(mean);
        sigmas.push(sigma);
        theta.push(need);
        let ad = SHIPPED + (mean - means[0]);
        let ks = mean + (SHIPPED - means[0]) * sigma / sigmas[0];
        println!(
            "  ±{:<4} MHz  {mean:.4}    {sigma:.4}    {need:.3}      {:.1e}         {ad:.3}        {:.1e}  {ks:.3}    {:.1e}   (n = {n})",
            BW[fi],
            rate(SHIPPED),
            rate(ad),
            rate(ks)
        );
    }

    let f = preamble();
    let snrs = [0.0, 2.0, 4.0];
    let fpt = 4000usize.div_ceil(threads());
    // [filter][snr][rule] = pd
    let stats = par(|t| {
        let mut out = vec![vec![[0usize; 4]; snrs.len()]; BW.len()];
        for (fi, h) in filters.iter().enumerate() {
            let ths = [
                SHIPPED,
                SHIPPED + (means[fi] - means[0]),
                means[fi] + (SHIPPED - means[0]) * sigmas[fi] / sigmas[0],
                theta[fi],
            ];
            for (si, &snr) in snrs.iter().enumerate() {
                let mut rng = Rng::new(0x08cb_0000 + (fi * 100 + si * 10) as u64 * 1000 + t as u64);
                for _ in 0..fpt {
                    let lead = 200 + (rng.uniform() * 200.0) as usize;
                    let delay = rng.uniform();
                    let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend_from_slice(&f);
                    x.extend(vec![(0.0, 0.0); 64]);
                    let x = fractional_delay(&x, delay);
                    let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                    let x = fir(&awgn(&x, snr, mean_power(&f), &mut rng), h);
                    // fir drops its first TAPS samples and delays by (TAPS − 1)/2.
                    let start = lead + (TAPS - 1) / 2 - TAPS;
                    let y = front(&x, &cfg);
                    let e = energy_rise_db(&y, 64, 16, 128);
                    let q: Vec<f64> = autocorrelation_metric(&y, L)
                        .iter()
                        .zip(&e)
                        .map(|(v, ev)| if *ev >= RHO { *v } else { 0.0 })
                        .collect();
                    for (ri, &th) in ths.iter().enumerate() {
                        if matches!(first_run(&q, 0, th, RUN), Some(d) if d >= start && d < start + 80)
                        {
                            out[fi][si][ri] += 1;
                        }
                    }
                }
            }
        }
        out
    });
    let total = (fpt * threads()) as f64;
    println!(
        "\n# phase 2: {} frames per point (AWGN, CFO ±235 kHz, fractional delay), frame and noise through the filter; Pd within 80 samples of the STF start",
        fpt * threads()
    );
    println!("# filter    SNR    shipped 0.425   mean-shift   m̄+kσ      filter's own θ");
    for fi in 0..BW.len() {
        for (si, snr) in snrs.iter().enumerate() {
            let p = |ri: usize| stats.iter().map(|s| s[fi][si][ri]).sum::<usize>() as f64 / total;
            println!(
                "  ±{:<4} MHz {snr:>4} dB   {:.4}          {:.4}       {:.4}    {:.4}",
                BW[fi],
                p(0),
                p(1),
                p(2),
                p(3)
            );
        }
    }
}

/// `x` through the gain control and a converter clipping at ±1, with the gain held from the
/// control's first lock inside `packet` to sample `release` (`rxagc`'s `FromLock`).
fn behind_agc(
    agc: &FastAttackAgc,
    x: &[C],
    packet: std::ops::Range<usize>,
    release: usize,
) -> (Vec<C>, AgcTrace) {
    let free = agc.run_held(x, None, &[]);
    let holds: Vec<(usize, usize)> = free
        .locks
        .iter()
        .find(|l| packet.contains(l))
        .map(|l| (*l, release))
        .into_iter()
        .collect();
    let tr = agc.run_held(x, None, &holds);
    let clip = |v: f64| v.clamp(-1.0, 1.0);
    let y = x
        .iter()
        .zip(&tr.gain_db)
        .map(|(s, g)| {
            let a = 10f64.powf(g / 20.0);
            (clip(s.0 * a), clip(s.1 * a))
        })
        .collect();
    (y, tr)
}

/// R0-08c: the energy-rise check behind the gain control. Packets (the short preamble frame,
/// 560 samples) at SNRs from 2 to 50 dB over idle noise at the largest gain go through
/// `FastAttackAgc` without a timer (`lock_hold` 0; ADR 0008, decision 2 as amended: the
/// front's hold alone keeps the gain), power over 16 samples, unlock on a large overload, and
/// the hold of the tool's own `FromLock` in `rxagc`: from the control's first lock inside the
/// packet to the packet's end, released there as by an unlock (the gain back to the maximum).
/// The gain is applied sample by sample, I and Q clipped at ±1, no phase jump at a change. The
/// noise is the ±8.3 MHz filtered noise the thresholds were set on (`rise`, phase 1: 2.0·10⁻⁸
/// and 2.5·10⁻⁸ events per sample). Detector A (L 48, run 8) counted three ways on the same
/// stream: no rise check (θ 0.545), the 2 dB rise of the power after the gain (θ 0.425), and of
/// the power with each sample divided by its own gain before both power sums (θ 0.425). Pd
/// within 80 samples of the STF start; `changed` = frames whose gain moved before that window
/// closed. Then 3000 samples of noise after the frame: `gain up` = frames whose gain rose at or
/// after the packet's end; per way, the frames with at least one detector event from 80
/// samples past the frame on, and the events (the rule of `events`, re-arming).
fn riseagc(frames: usize) {
    const L: usize = 48;
    const RUN: usize = 8;
    const TAIL: usize = 3000;
    let agc = FastAttackAgc {
        power_samples: 16,
        unlock_on_overload: true,
        ..FastAttackAgc::ad9361_reset(2)
    };
    let h = lowpass(0.415, 65);
    let f = preamble();
    let p = mean_power(&f);
    let fpt = frames.div_ceil(threads());
    println!(
        "# rxfront riseagc: detector A (L {L}, run {RUN}) and the 2 dB energy rise behind FastAttackAgc without a timer\n\
         # (lock_hold {}, power over 16, unlock on a large overload) with a hold from its first lock in the packet to\n\
         # the packet's end; ±8.3 MHz filtered noise; ADC clipping at ±1; {} frames per point.\n\
         # Pd within 80 samples of the STF start. Tail: 3000 samples after the frame, counted from 80 past it;\n\
         # frames with >= 1 event / events. The noise alone gives about 1.2 (no rise) and 1.5 (rise) events a point.",
        agc.lock_hold,
        fpt * threads()
    );
    let sections: [(&str, f64, Option<u32>); 3] = [
        (
            "idle noise −30 dBFS, DC blocker on (2^-7)",
            -30.0,
            RxConfig::new(FS).dc_shift,
        ),
        ("idle noise −30 dBFS, DC blocker off", -30.0, None),
        (
            "idle noise −12 dBFS (2 dB under the lock level), DC blocker on",
            -12.0,
            RxConfig::new(FS).dc_shift,
        ),
    ];
    for (bi, (name, idle_dbfs, dc_shift)) in sections.into_iter().enumerate() {
        let cfg = RxConfig {
            dc_shift,
            ..RxConfig::new(FS)
        };
        println!("\n## {name}");
        println!("#  SNR  changed  Pd: no rise  after gain  gain out | gain up | tail frames/events: no rise    after gain     gain out");
        for (si, snr) in [2.0, 6.0, 10.0, 15.0, 20.0, 30.0, 40.0, 50.0]
            .into_iter()
            .enumerate()
        {
            // The noise at idle_dbfs at the largest gain; the packet snr above it.
            let noise_amp = 10f64.powf((idle_dbfs - agc.max_gain_db) / 20.0);
            let sig_amp = noise_amp * (10f64.powf(snr / 10.0) / p).sqrt();
            let r = par(|t| {
                let mut rng = Rng::new(0x08c4_0000 + ((bi * 100 + si) * 1000 + t) as u64);
                let mut c = [0usize; 11];
                for _ in 0..fpt {
                    let lead = 600 + (rng.uniform() * 50.0) as usize;
                    let end = lead + f.len();
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend(f.iter().map(|s| (s.0 * sig_amp, s.1 * sig_amp)));
                    x.extend(vec![(0.0, 0.0); TAIL]);
                    let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                    let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                    let w = fir(&noise(x.len() + 64, &mut rng), &h);
                    let wa = noise_amp / mean_power(&w).sqrt();
                    let x: Vec<C> = x
                        .iter()
                        .zip(&w[64..])
                        .map(|(s, v)| (s.0 + v.0 * wa, s.1 + v.1 * wa))
                        .collect();
                    let (y, tr) = behind_agc(&agc, &x, lead..end, end);
                    let z = front(&y, &cfg);
                    let m = autocorrelation_metric(&z, L);
                    let post = energy_rise_db(&z, 64, 16, 128);
                    let out: Vec<C> = z
                        .iter()
                        .zip(&tr.gain_db)
                        .map(|(s, g)| {
                            let a = 10f64.powf(-g / 20.0);
                            (s.0 * a, s.1 * a)
                        })
                        .collect();
                    let pre = energy_rise_db(&out, 64, 16, 128);
                    let gate = |e: &[f64]| -> Vec<f64> {
                        m.iter()
                            .zip(e)
                            .map(|(v, ev)| if *ev >= 2.0 { *v } else { 0.0 })
                            .collect()
                    };
                    let hit = |d: Option<usize>| d.is_some_and(|d| d >= lead && d < lead + 80);
                    let (gp, gr) = (gate(&post), gate(&pre));
                    c[0] += usize::from(tr.changes.iter().any(|ch| ch.0 > 0 && ch.0 < lead + 80));
                    c[1] += usize::from(hit(first_run(&m, 0, 0.545, RUN)));
                    c[2] += usize::from(hit(first_run(&gp, 0, 0.425, RUN)));
                    c[3] += usize::from(hit(first_run(&gr, 0, 0.425, RUN)));
                    c[4] += usize::from(
                        tr.changes
                            .windows(2)
                            .any(|w| w[1].0 >= end && w[1].1 > w[0].1),
                    );
                    let from = end + 80;
                    let ones = vec![f64::INFINITY; m.len()];
                    for (i, (q, th)) in [(&m, 0.545), (&gp, 0.425), (&gr, 0.425)]
                        .into_iter()
                        .enumerate()
                    {
                        let k = joint_events(&q[from..], &ones[from..], th, 0.0, RUN) as usize;
                        c[5 + 2 * i] += usize::from(k > 0);
                        c[6 + 2 * i] += k;
                    }
                }
                c
            });
            let n = (fpt * threads()) as f64;
            let sum = |i: usize| r.iter().map(|c| c[i]).sum::<usize>();
            let frac = |i: usize| sum(i) as f64 / n;
            println!(
                "  {snr:>4} {:>8.4} {:>11.4} {:>11.4} {:>9.4} | {:>7.4} | {:>21} {:>13} {:>12}",
                frac(0),
                frac(1),
                frac(2),
                frac(3),
                frac(4),
                format!("{}/{}", sum(5), sum(6)),
                format!("{}/{}", sum(7), sum(8)),
                format!("{}/{}", sum(9), sum(10)),
            );
        }
    }
}

/// R0-08c, open question 4: the integer front with its waiver as shipped and with
/// `waiver_needs_rise`, behind `riseagc`'s gain control: the case the waiver was made for (a
/// strong packet's first samples, before the gain settles, fill the rise's reference window).
/// The packet is the short preamble frame at the stated SNR over idle noise, with or without a
/// CW tone at the noise's power anywhere within ±7.5 MHz. Right = the first acquisition from
/// the packet's start on has its window within 2 samples of its place; then the events and
/// the acquisitions in 3000 samples of noise after the packet, from 80 past it.
fn waiveragc(frames: usize) {
    const TAIL: usize = 3000;
    let agc = FastAttackAgc {
        power_samples: 16,
        unlock_on_overload: true,
        ..FastAttackAgc::ad9361_reset(2)
    };
    let h = lowpass(0.415, 65);
    let f = preamble();
    let p = mean_power(&f);
    let n = threads();
    let cfg = RxConfig::new(FS);
    let want = T1 - backoff_samples(&cfg);
    println!("# rxfront waiveragc: the integer front behind FastAttackAgc (riseagc's), {frames} frames a point: right | events, acquisitions after the packet; the waiver as shipped, then opened only by an event with a rise");
    for (bi, (name, idle_dbfs, tone)) in [
        ("idle noise −30 dBFS", -30.0, false),
        ("idle noise −12 dBFS", -12.0, false),
        ("idle noise −30 dBFS, a tone at its level", -30.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        println!("\n## {name}");
        for (si, snr) in [2.0, 4.0, 6.0, 10.0, 15.0, 20.0, 30.0, 40.0, 50.0]
            .into_iter()
            .enumerate()
        {
            let noise_amp = 10f64.powf((idle_dbfs - agc.max_gain_db) / 20.0);
            let sig_amp = noise_amp * (10f64.powf(snr / 10.0) / p).sqrt();
            let r = par(|t| {
                let mut c = [[0usize; 3]; 2];
                for k in (t..frames).step_by(n) {
                    let mut rng = Rng::new(0x08c4_5000_0000 + ((bi * 100 + si) << 24 | k) as u64);
                    let lead = 1500 + (rng.uniform() * 50.0) as usize;
                    let end = lead + f.len();
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend(f.iter().map(|s| (s.0 * sig_amp, s.1 * sig_amp)));
                    x.extend(vec![(0.0, 0.0); TAIL]);
                    let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                    let mut x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                    let sign = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
                    let hz = sign * (0.3e6 + 7.2e6 * rng.uniform());
                    if tone {
                        x = add_tone(&x, noise_amp * noise_amp, hz, FS, 0.4);
                    }
                    let w = fir(&noise(x.len() + 64, &mut rng), &h);
                    let wa = noise_amp / mean_power(&w).sqrt();
                    let x: Vec<C> = x
                        .iter()
                        .zip(&w[64..])
                        .map(|(s, v)| (s.0 + v.0 * wa, s.1 + v.1 * wa))
                        .collect();
                    let (y, _) = behind_agc(&agc, &x, lead..end, end);
                    let adc = to_adc(&y, f64::from(ADC_FULL_SCALE));
                    for (c, waiver_needs_rise) in c.iter_mut().zip([false, true]) {
                        let fx = FixedRxConfig {
                            waiver_needs_rise,
                            ..FixedRxConfig::default()
                        };
                        let mut front = RxFrontFixed::new(cfg.clone(), fx);
                        let mut first = None;
                        for (k, &v) in adc.iter().enumerate() {
                            let (a, tr) = front.push_traced(v);
                            if k >= lead {
                                first = first.or(a);
                            }
                            if k >= end + 80 {
                                c[1] += usize::from(tr.event);
                                c[2] += usize::from(a.is_some());
                            }
                        }
                        c[0] += usize::from(
                            first.is_some_and(|a| a.fft_start.abs_diff(lead + want) <= 2),
                        );
                    }
                }
                c
            });
            let sum = |i: usize, j: usize| r.iter().map(|c| c[i][j]).sum::<usize>();
            let row = |i: usize| {
                format!(
                    "{:.4} | {:>7} {:>3}",
                    sum(i, 0) as f64 / frames as f64,
                    sum(i, 1),
                    sum(i, 2)
                )
            };
            println!("  {snr:>4} dB   {}    {}", row(0), row(1));
        }
    }
}

/// R0-17, Q26 (the founder, 2026-12-21: before any RTL of the summed search): `riseagc` over
/// N chains. Detector A's sums and the energy rise over the chains (`summed_metric`), each
/// chain behind its own `FastAttackAgc`, held from that control's first lock inside the packet
/// to the packet's end; the rise is of the power after the gains, as shipped. (N, ρ, θ) from
/// `chains`' phase 1: (1, 2 dB, 0.425) shipped, (2, 1 dB, 0.350), (4, 1 dB, 0.220). The chains
/// have `chains`' gains, angles, noises and, in the TGn D section, channels of their own; the
/// delay and CFO are shared, the SNR is chain 0's. Pd within 80 samples of the STF's start;
/// then 3000 samples of noise after the frame, events counted from 80 past it. The last
/// section is the control of the count itself: the gains held 1000 samples past the packet,
/// which the entry of 2026-12-14 saw fire. The TGn D section, whose channel costs far more
/// than the rest, takes a tenth of the frames.
fn riseagcn(frames: usize) {
    const L: usize = 48;
    const RUN: usize = 8;
    const TAIL: usize = 3000;
    const CASES: [(usize, f64, f64); 3] = [(1, 2.0, 0.425), (2, 1.0, 0.350), (4, 1.0, 0.220)];
    const SNRS: [f64; 10] = [-4.0, -2.0, 0.0, 2.0, 6.0, 10.0, 20.0, 30.0, 40.0, 50.0];
    let agc = FastAttackAgc {
        power_samples: 16,
        unlock_on_overload: true,
        ..FastAttackAgc::ad9361_reset(2)
    };
    let h = lowpass(0.415, 65);
    let f = preamble();
    let p = mean_power(&f);
    let fpt = frames.div_ceil(threads());
    let n = (fpt * threads()) as f64;
    // `changed`: the gain of any of the four chains moved before the detection window closed.
    println!(
        "# rxfront riseagcn: detector A and the rise summed over N chains, each behind its own FastAttackAgc held\n\
         # from its first lock in the packet to the packet's end; ±8.3 MHz noise; {n} frames per point.\n\
         # (N, rise, θ): {CASES:?}. Pd within 80 samples of the STF start; tail: frames with >= 1 event / events\n\
         # in 3000 samples after the frame. The budget (2.5e-8 a sample) allows about {:.1} events a point.",
        2.5e-8 * (TAIL - 80) as f64 * n
    );
    let dc = RxConfig::new(FS).dc_shift;
    let d = Channel::Tgn(TgnModel::D);
    let sections: [(&str, f64, Option<u32>, Channel, usize); 5] = [
        (
            "idle noise −30 dBFS, DC blocker on (2^-7)",
            -30.0,
            dc,
            Channel::Awgn,
            0,
        ),
        (
            "idle noise −30 dBFS, DC blocker off",
            -30.0,
            None,
            Channel::Awgn,
            0,
        ),
        (
            "idle noise −12 dBFS, DC blocker on",
            -12.0,
            dc,
            Channel::Awgn,
            0,
        ),
        (
            "idle noise −30 dBFS, DC blocker on, TGn D a chain",
            -30.0,
            dc,
            d,
            0,
        ),
        (
            "control: gains held 1000 samples past the packet, −30 dBFS, DC blocker on",
            -30.0,
            dc,
            Channel::Awgn,
            1000,
        ),
    ];
    for (bi, (name, idle_dbfs, dc_shift, ch, late)) in sections.into_iter().enumerate() {
        let cfg = RxConfig {
            dc_shift,
            ..RxConfig::new(FS)
        };
        let fpt = match ch {
            Channel::Awgn => fpt,
            Channel::Tgn(_) => fpt.div_ceil(10),
        };
        let n = (fpt * threads()) as f64;
        println!("\n## {name}; {n} frames per point");
        println!("#  SNR  changed    Pd: N 1     N 2     N 4 | tail frames/events: N 1          N 2          N 4");
        for (si, snr) in SNRS.into_iter().enumerate() {
            let noise_amp = 10f64.powf((idle_dbfs - agc.max_gain_db) / 20.0);
            let sig_amp = noise_amp * (10f64.powf(snr / 10.0) / p).sqrt();
            let r = par(|t| {
                let mut rng = Rng::new(0x0172_0000 + ((bi * 100 + si) * 1000 + t) as u64);
                // changed, then per case: hits, tail frames, tail events
                let mut c = [0usize; 10];
                for _ in 0..fpt {
                    let lead = 600 + (rng.uniform() * 50.0) as usize;
                    let end = lead + f.len();
                    let mut x = vec![(0.0, 0.0); lead];
                    x.extend(f.iter().map(|s| (s.0 * sig_amp, s.1 * sig_amp)));
                    x.extend(vec![(0.0, 0.0); TAIL]);
                    let cfo = (2.0 * rng.uniform() - 1.0) * 235e3;
                    let ph0 = 2.0 * PI * rng.uniform();
                    let mut changed = false;
                    let zs: Vec<Vec<C>> = (0..4)
                        .map(|k| {
                            let g = 1.0 - 0.35 * k as f64 / 7.0;
                            let ang = 2.0 * PI * rng.uniform();
                            let xc = match ch {
                                Channel::Awgn => x.clone(),
                                Channel::Tgn(m) => Multipath::new(
                                    tgn_taps(m, false),
                                    Doppler::Static,
                                    1,
                                    FS,
                                    &mut rng,
                                )
                                .apply(&x),
                            };
                            let xc = frequency_offset(&xc, cfo, FS, ph0 + ang);
                            let w = fir(&noise(x.len() + 64, &mut rng), &h);
                            let wa = noise_amp / mean_power(&w).sqrt();
                            let xc: Vec<C> = xc
                                .iter()
                                .zip(&w[64..])
                                .map(|(s, v)| (s.0 * g + v.0 * wa, s.1 * g + v.1 * wa))
                                .collect();
                            let (y, tr) = behind_agc(&agc, &xc, lead..end, end + late);
                            changed |= tr.changes.iter().any(|v| v.0 > 0 && v.0 < lead + 80);
                            front(&y, &cfg)
                        })
                        .collect();
                    c[0] += usize::from(changed);
                    for (i, &(nc, rho, th)) in CASES.iter().enumerate() {
                        let (m, e) = summed_metric(&zs, nc, L);
                        let q: Vec<f64> = m
                            .iter()
                            .zip(&e)
                            .map(|(v, ev)| if *ev >= rho { *v } else { 0.0 })
                            .collect();
                        let hit =
                            first_run(&q, 0, th, RUN).is_some_and(|d| d >= lead && d < lead + 80);
                        c[1 + 3 * i] += usize::from(hit);
                        let k = joint_events(&m[end + 80..], &e[end + 80..], th, rho, RUN) as usize;
                        c[2 + 3 * i] += usize::from(k > 0);
                        c[3 + 3 * i] += k;
                    }
                }
                c
            });
            let sum = |i: usize| r.iter().map(|c| c[i]).sum::<usize>();
            let pd = |i: usize| sum(1 + 3 * i) as f64 / n;
            let tail = |i: usize| format!("{}/{}", sum(2 + 3 * i), sum(3 + 3 * i));
            println!(
                "  {snr:>4} {:>8.4} {:>10.4} {:>7.4} {:>7.4} | {:>23} {:>12} {:>12}",
                sum(0) as f64 / n,
                pd(0),
                pd(1),
                pd(2),
                tail(0),
                tail(1),
                tail(2),
            );
        }
    }
}

/// R0-08c, Q23: the calibration table of the two threshold registers. The front's event is
/// A ∨ B (Q25), and both metrics' idle tails grow behind a filter narrower than the ±8.3 MHz
/// they were set on (`adapt`, for A alone). Per filter and duty D (1 FA/s with a margin of 2,
/// spent on one sample in D: 1 always searching, 250 a slot's 20 µs in 5 ms) each detector
/// gets half the budget, since the union's rate is at most the sum. Phase 1, on `million` M
/// samples of filtered noise: the lowest register value within it, `theta` (θ² = theta/2^10,
/// the shipped L 48, run 8, 2 dB rise) and `theta_b` (θ_B = theta_b/2^10, 3-bit taps, run 1),
/// and the rate the reset values give. Phase 2, 4000 frames a point through the same filter:
/// Pd of the union (first event within 80 samples of the STF's start) at the reset values and
/// at the table's. Every block of noise and every frame has its own seed, so the result does
/// not depend on the number of threads.
fn calib(million: usize) {
    const BW: [f64; 4] = [8.3, 7.5, 6.5, 5.0];
    const HALF: f64 = 5e-8 / 2.0 / 2.0;
    const DUTIES: [f64; 2] = [1.0, 250.0];
    const RESET: (i64, i64) = (185, 410);
    const L: usize = 48;
    const RUN: usize = 8;
    const RHO: f64 = 2.0;
    const TAPS: usize = 65;
    const SNRS: [f64; 4] = [-2.0, 0.0, 2.0, 4.0];
    const FRAMES: usize = 4000;
    let root = |code: i64| (code as f64 / 1024.0).sqrt();
    let codes: Vec<i64> = (60..=560).step_by(5).collect();
    let q: [C; 16] = detector_b_taps().map(|t| (t.0 as f64, t.1 as f64));
    let cfg = RxConfig::new(FS);
    let filters: Vec<Vec<f64>> = BW.iter().map(|b| lowpass(b * 1e6 / FS, TAPS)).collect();
    let nt = threads();
    println!("# rxfront calib: theta (A, θ² = theta/2^10) and theta_b (B, θ_B = theta_b/2^10) per channel filter");
    println!("# phase 1: {million} M samples per filter; each detector within {HALF:.2e}·D events/sample");
    // Per filter: A's events per code, B's samples per 1/1024 of its metric, samples.
    let res = par(|t| {
        let mut out = vec![(vec![0u64; codes.len()], vec![0u64; 1025], 0u64); BW.len()];
        for (fi, h) in filters.iter().enumerate() {
            for b in (t..million).step_by(nt) {
                let mut rng = Rng::new(0x1000_0000 + (fi * 0x0100_0000 + b) as u64);
                let y = front(&fir(&noise(1_000_000, &mut rng), h), &cfg);
                let e = energy_rise_db(&y, 64, 16, 128);
                let a = autocorrelation_metric(&y, L);
                let o = &mut out[fi];
                o.2 += (y.len() - 400) as u64;
                for (gi, &code) in codes.iter().enumerate() {
                    let k = joint_events(&a[400..], &e[400..], root(code), RHO, RUN);
                    o.0[gi] += k;
                    if k == 0 {
                        break;
                    }
                }
                for v in &matched_filter_metric(&y, &q)[400..] {
                    o.1[((v * 1024.0) as usize).min(1024)] += 1;
                }
            }
        }
        out
    });
    // [filter][duty] = (theta, theta_b)
    let mut table = Vec::new();
    println!("# filter     D     theta (θ, events)      theta_b (θ_B, events)   rate at the reset values: A, B (their sum over 1 FA/s)");
    for (fi, bw) in BW.iter().enumerate() {
        let n: u64 = res.iter().map(|r| r[fi].2).sum();
        let ca: Vec<u64> = (0..codes.len())
            .map(|g| res.iter().map(|r| r[fi].0[g]).sum())
            .collect();
        // Samples at or above each code of theta_b.
        let mut cb = vec![0u64; 1026];
        for k in (0..=1024).rev() {
            cb[k] = cb[k + 1] + res.iter().map(|r| r[fi].1[k]).sum::<u64>();
        }
        let ra = ca[codes.iter().position(|&c| c == RESET.0).unwrap_or(0)] as f64 / n as f64;
        let rb = cb[RESET.1 as usize] as f64 / n as f64;
        let mut row = Vec::new();
        for d in DUTIES {
            let most = (HALF * d * n as f64) as u64;
            let ga = ca
                .iter()
                .position(|&c| c <= most)
                .unwrap_or(codes.len() - 1);
            let gb = cb.iter().position(|&c| c <= most).unwrap_or(1023).min(1023);
            row.push((codes[ga], gb as i64));
            println!(
                "  ±{bw:<4} MHz {d:>4}  {:>4} ({:.3}, {:>5})      {gb:>4} ({:.3}, {:>5})      {ra:.1e} {rb:.1e} (x{:.1})",
                codes[ga],
                root(codes[ga]),
                ca[ga],
                gb as f64 / 1024.0,
                cb[gb],
                (ra + rb) / (4.0 * HALF)
            );
        }
        table.push(row);
    }

    let f = preamble();
    // [filter][snr][rule: reset, table at D 1, table at D 250] = detections of A ∨ B
    let stats = par(|t| {
        let mut out = vec![vec![[0usize; 3]; SNRS.len()]; BW.len()];
        for (si, &snr) in SNRS.iter().enumerate() {
            for k in (t..FRAMES).step_by(nt) {
                let mut rng = Rng::new(0x2000_0000 + (si * 0x0010_0000 + k) as u64);
                let lead = 300 + (rng.uniform() * 200.0) as usize;
                let delay = rng.uniform();
                let cfo = (rng.uniform() * 2.0 - 1.0) * 235e3;
                let mut x = vec![(0.0, 0.0); lead];
                x.extend_from_slice(&f);
                x.extend(vec![(0.0, 0.0); 64]);
                let x = fractional_delay(&x, delay);
                let x = frequency_offset(&x, cfo, FS, 2.0 * PI * rng.uniform());
                // The same frame and noise for every filter.
                let x = awgn(&x, snr, mean_power(&f), &mut rng);
                for (fi, h) in filters.iter().enumerate() {
                    let rules = [RESET, table[fi][0], table[fi][1]];
                    let y = front(&fir(&x, h), &cfg);
                    // fir drops its first TAPS samples and delays by (TAPS − 1)/2.
                    let start = lead + (TAPS - 1) / 2 - TAPS;
                    let e = energy_rise_db(&y, 64, 16, 128);
                    let a: Vec<f64> = autocorrelation_metric(&y, L)
                        .iter()
                        .zip(&e)
                        .map(|(v, r)| if *r >= RHO { *v } else { 0.0 })
                        .collect();
                    let b = matched_filter_metric(&y, &q);
                    for (ri, r) in rules.iter().enumerate() {
                        let first = [
                            first_run(&a, 64, root(r.0), RUN),
                            first_run(&b, 64, r.1 as f64 / 1024.0, 1),
                        ];
                        let first = first.into_iter().flatten().min();
                        out[fi][si][ri] +=
                            usize::from(first.is_some_and(|d| d >= start && d < start + 80));
                    }
                }
            }
        }
        out
    });
    println!("\n# phase 2: {FRAMES} frames a point (AWGN, CFO ±235 kHz, fractional delay), frame and noise through the filter; Pd of A ∨ B");
    println!("# filter      SNR     reset      table D 1   table D 250");
    for (fi, bw) in BW.iter().enumerate() {
        for (si, snr) in SNRS.iter().enumerate() {
            let p = |ri: usize| {
                stats.iter().map(|s| s[fi][si][ri]).sum::<usize>() as f64 / FRAMES as f64
            };
            println!(
                "  ±{bw:<4} MHz {snr:>4} dB   {:.4}     {:.4}      {:.4}",
                p(0),
                p(1),
                p(2)
            );
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    let n: Option<usize> = args.next().and_then(|v| v.parse().ok());
    match cmd.as_str() {
        "tail" => tail(n.unwrap_or(20)),
        "pd" => pd(n.unwrap_or(2000)),
        "robust" => robust(n.unwrap_or(4)),
        "frames" => frames(n.unwrap_or(200)),
        "g2" => g2(n.unwrap_or(300)),
        "tailfx" => tailfx(n.unwrap_or(100)),
        "g2joint" => g2joint(n.unwrap_or(3000)),
        "latency" => latency(n.unwrap_or(500)),
        "agc" => agc(n.unwrap_or(500)),
        "tailbw" => tailbw(n.unwrap_or(400)),
        "agcmodel" => agcmodel(n.unwrap_or(400)),
        "agcdc" => agcdc(n.unwrap_or(200)),
        "level" => level(n.unwrap_or(400)),
        // n: M noise samples per L and noise; phase 2 is 4000 frames per point.
        "tune" => tune(n.unwrap_or(2000)),
        // n: M noise samples; phase 2 is 4000 frames per point.
        "rise" => rise(n.unwrap_or(2000)),
        // n: frames per point.
        "riseagc" => riseagc(n.unwrap_or(2000)),
        "riseagcn" => riseagcn(n.unwrap_or(2000)),
        "waiveragc" => waiveragc(n.unwrap_or(2000)),
        // n: M noise samples; phase 2 is 4000 frames per point.
        "slot" => slot(n.unwrap_or(400)),
        // n: M noise samples; phase 2 is 4000 frames per point.
        "slotb" => slotb(n.unwrap_or(400)),
        // n: M noise samples; phase 2 is 4000 frames per point.
        "slotbq" => slotbq(n.unwrap_or(400)),
        // n: M noise samples per filter; phase 2 is 4000 frames per point.
        "adapt" => adapt(n.unwrap_or(400)),
        // n: M noise samples per filter; phase 2 is 4000 frames per point.
        "calib" => calib(n.unwrap_or(2000)),
        // n: M noise samples (each on 8 chains); phase 2 is 4000 frames per point.
        "chains" => chains(n.unwrap_or(400)),
        // n: M noise samples; phase 2 is 4000 frames per point.
        "slotbfix" => slotbfix(n.unwrap_or(400)),
        _ => {
            eprintln!("usage: rxfront tail|pd|robust|frames|g2|g2joint|tailfx|latency|agc|agcmodel|agcdc|tailbw|level|tune|rise|riseagc|riseagcn|slot|slotb|slotbq|adapt|calib|slotbfix|chains [n]");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
