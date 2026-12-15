//! `ldpcframe`: the frame error rate of 802.11n's LDPC code at a frame size, for e022 item 5
//! (`docs/reviews/2026-12-15-e022.md`): K information bits in a frame of C coded bits, coded
//! by the PPDU encoding process of IEEE 802.11-2020 §19.3.11.7.5 (`ldpc::LdpcPlan`: the number
//! and length of codewords, shortening, puncturing, repetition), sent as BPSK over AWGN, decoded
//! by belief propagation (sum-product, flooding, 20 iterations: the rule and count of Sionna's
//! `LDPC5GDecoder` as e021 ran it), a frame wrong if any payload bit is.
//!
//! ```text
//! ldpcframe frame  <K> <C> <1/2|3/4> <snr0> <snr1> <step> [max_frames] [min_errors]
//! ldpcframe anchor <snr0> <snr1> <step> [max_frames] [min_errors]   # one (1944, 1/2) codeword
//! ldpcframe checks                                                 # H of (1944, 1/2), JSON rows
//! ```
//! SNR is Es/N0 of a BPSK symbol (one coded bit), dB. The plan takes N_CBPS = C rounded down
//! to what the rate divides, so N_avbits fills the frame; the payload is K bits (no SERVICE).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use radio_phy::channel::Rng;
use radio_phy::ldpc::{LdpcCode, LdpcLength, LdpcPlan, LdpcRate};
use radio_phy::ldpc_decoder::{CheckRule, LdpcDecoder, Schedule, LLR_LIMIT};
use std::sync::atomic::{AtomicUsize, Ordering};

const ITERATIONS: usize = 20;

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// LLRs of BPSK (0 → +1) at Es/N0 = snr_db: 2y/σ², σ² = N0/2 per real dimension.
fn channel(bits: &[u8], snr_db: f64, rng: &mut Rng) -> Vec<f64> {
    let sigma2 = 0.5 / 10f64.powf(snr_db / 10.0);
    let s = sigma2.sqrt();
    bits.iter()
        .map(|&b| {
            let x = if b == 0 { 1.0 } else { -1.0 };
            2.0 * (x + s * rng.gaussian()) / sigma2
        })
        .collect()
}

/// Frames and frame errors at one point, over all threads, until `min_errors` or `max_frames`.
fn point(
    snr_db: f64,
    max_frames: usize,
    min_errors: usize,
    seed: u64,
    one: impl Fn(&mut Rng) -> bool + Sync,
) -> (usize, usize) {
    let frames = AtomicUsize::new(0);
    let errors = AtomicUsize::new(0);
    let n = threads();
    std::thread::scope(|s| {
        for t in 0..n {
            let (frames, errors, one) = (&frames, &errors, &one);
            s.spawn(move || {
                let mut rng =
                    Rng::new(seed ^ (snr_db.to_bits().rotate_left(7)) ^ ((t as u64 + 1) << 40));
                while frames.load(Ordering::Relaxed) < max_frames
                    && errors.load(Ordering::Relaxed) < min_errors
                {
                    let wrong = one(&mut rng);
                    frames.fetch_add(1, Ordering::Relaxed);
                    if wrong {
                        errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    (frames.into_inner(), errors.into_inner())
}

fn grid(a: &[String]) -> Vec<f64> {
    let (s0, s1, st): (f64, f64, f64) = (
        a[0].parse().unwrap(),
        a[1].parse().unwrap(),
        a[2].parse().unwrap(),
    );
    let n = ((s1 - s0) / st).round() as usize;
    (0..=n).map(|i| s0 + st * i as f64).collect()
}

fn sweep(
    points: &[f64],
    max_frames: usize,
    min_errors: usize,
    one: impl Fn(&mut Rng, f64) -> bool + Sync,
) {
    for &snr in points {
        let (f, e) = point(snr, max_frames, min_errors, 0x0e02_2005, |r| one(r, snr));
        println!(
            "  Es/N0 {snr:6.2} dB  FER {:.4}  errors {e:5}  frames {f:7}",
            e as f64 / f as f64
        );
        if e * 1000 < f * 3 {
            break; // below 0.3 %: the 1 % crossing is resolved (e021's stop rule)
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |i: usize, d: usize| args.get(i).map_or(d, |v| v.parse().unwrap());
    match args.first().map(String::as_str) {
        Some("checks") => {
            let code = LdpcCode::new(LdpcLength::N1944, LdpcRate::R1_2).unwrap();
            let rows: Vec<String> = code
                .checks()
                .iter()
                .map(|c| format!("[{}]", c.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")))
                .collect();
            println!("{{\"n\": {}, \"k\": {}, \"checks\": [{}]}}", code.n(), code.k(), rows.join(","));
        }
        Some("anchor") => {
            let code = LdpcCode::new(LdpcLength::N1944, LdpcRate::R1_2).unwrap();
            let dec = LdpcDecoder::new(&code);
            println!("# anchor: one (1944, 1/2) codeword, BPSK/AWGN, sum-product flooding, {ITERATIONS} iterations");
            sweep(&grid(&args[1..4]), opt(4, 20_000), opt(5, 200), |rng, snr| {
                let info: Vec<u8> = (0..code.k()).map(|_| (rng.next_u64() & 1) as u8).collect();
                let cw = code.encode(&info).unwrap();
                let llr = channel(&cw, snr, rng);
                let d = dec.decode_float(&llr, CheckRule::SumProduct, Schedule::Flooding, ITERATIONS).unwrap();
                d.bits[..code.k()] != info[..]
            });
        }
        Some("frame") => {
            let k: usize = args[1].parse().unwrap();
            let c: usize = args[2].parse().unwrap();
            let rate = match args[3].as_str() {
                "1/2" => LdpcRate::R1_2,
                "3/4" => LdpcRate::R3_4,
                r => panic!("rate {r}"),
            };
            let (_, den) = rate.fraction();
            // §19.3.11.7.5 d) adds a symbol (here: the whole frame) when the puncturing would be
            // too deep; the frame cannot grow, so the payload shrinks until the plan fits: the
            // rate this costs is reported beside the curve.
            let k_asked = k;
            let (k, plan) = (1..=k_asked)
                .rev()
                .find_map(|k| {
                    LdpcPlan::new(k, c - c % den, rate, 1)
                        .ok()
                        .filter(|p| p.n_avbits <= c)
                        .map(|p| (k, p))
                })
                .expect("no payload fits");
            println!(
                "# frame K {k} (asked {k_asked}, rate cost {:.3} dB) C {c} rate {}: N_CW {} L {} N_avbits {} N_shrt {} N_punc {} N_rep {}; sum-product flooding, {ITERATIONS} iterations",
                10.0 * (k_asked as f64 / k as f64).log10(),
                args[3], plan.n_cw, plan.length.bits(), plan.n_avbits, plan.n_shrt, plan.n_punc, plan.n_rep
            );
            let code = LdpcCode::new(plan.length, rate).unwrap();
            let dec = LdpcDecoder::new(&code);
            let l = code.n();
            sweep(&grid(&args[4..7]), opt(7, 5_000), opt(8, 100), |rng, snr| {
                let payload: Vec<u8> = (0..k).map(|_| (rng.next_u64() & 1) as u8).collect();
                let sent = plan.encode(&payload).unwrap();
                let llr = channel(&sent, snr, rng);
                let soft = plan.soft_codewords(&llr, LLR_LIMIT).unwrap();
                let mut words = Vec::with_capacity(soft.len());
                for w in soft.chunks(l) {
                    let w: Vec<f64> = w.iter().map(|v| v.clamp(-LLR_LIMIT, LLR_LIMIT)).collect();
                    words.extend(dec.decode_float(&w, CheckRule::SumProduct, Schedule::Flooding, ITERATIONS).unwrap().bits);
                }
                plan.payload(&words).unwrap() != payload
            });
        }
        _ => eprintln!("usage: ldpcframe frame <K> <C> <1/2|3/4> <snr0> <snr1> <step> [max] [min_err] | anchor <snr0> <snr1> <step> [max] [min_err] | checks"),
    }
}
