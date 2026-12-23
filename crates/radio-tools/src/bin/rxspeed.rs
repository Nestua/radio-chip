//! `rxspeed`: how fast the golden model's streaming receiver runs on this computer, in samples
//! a second, against the 20 Msample/s of a 20 MHz channel (stage R1 of
//! `ROADMAP.md`: the model in real time on a PC).
//!
//! Two million samples a row: noise alone, then frames of 1500 octets back to back (16 µs
//! between them) at 28 dB, 12-bit ADC. `front` is `RxHandoffFixed` alone, `receiver` with
//! `RxDataFixed` behind it, `+N` the same receiver with N worker threads
//! (`radio_tools::pipeline`). Build with `--release`.

use radio_phy::channel::{awgn, mean_power, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent, RxDataFixed};
use radio_phy::rx_front::RxConfig;
use radio_phy::rx_front_fixed::{
    to_adc, FixedRxConfig, HandoffConfig, RxHandoffFixed, ADC_FULL_SCALE,
};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{clock_ratio, FixedOfdmConfig};
use radio_tools::pipeline::RxPipeline;
use std::time::Instant;

const FS: f64 = 20e6;
const CARRIER_HZ: f64 = 5.5e9;
const SAMPLES: usize = 2_000_000;

/// The ADC's samples of one row, and the frames in them.
fn stream(rate: Option<Rate>, rng: &mut Rng) -> (Vec<(i16, i16)>, usize) {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let (mut x, mut power, mut frames): (Vec<Sample>, f64, usize) = (Vec::new(), 0.013, 0);
    while x.len() < SAMPLES {
        x.extend([(0.0, 0.0); 320]);
        let psdu: Vec<u8> = (0..1500).map(|_| rng.next_u64() as u8).collect();
        if let Some(Ok(f)) = rate.map(|r| build_ppdu(&psdu, r, 0x5d, &cfg)) {
            let f: Vec<Sample> = f
                .iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect();
            power = mean_power(&f);
            x.extend(f);
            frames += 1;
        }
    }
    x.extend([(0.0, 0.0); 600]);
    let gain = f64::from(ADC_FULL_SCALE) * (10f64.powf(-1.2) / power).sqrt();
    (to_adc(&awgn(&x, 28.0, power, rng), gain), frames)
}

/// Seconds the receiver takes over `adc`, and the frames it decodes to their end.
fn run(adc: &[(i16, i16)], with_data: bool) -> Option<(f64, usize)> {
    let pace = HandoffConfig::default();
    let mut front = RxHandoffFixed::new(RxConfig::new(FS), FixedRxConfig::default(), pace);
    let mut data = RxDataFixed::new(
        RxOfdmConfig::default(),
        FixedOfdmConfig::default(),
        pace,
        clock_ratio(FS, CARRIER_HZ),
    )?;
    let (mut due, mut decoded) = (None, 0);
    let mut beats = Vec::new();
    let t = Instant::now();
    for (n, &s) in adc.iter().enumerate() {
        front.push_into(s, usize::MAX, &mut beats);
        for beat in beats.drain(..) {
            if !with_data {
                std::hint::black_box(&beat);
                continue;
            }
            for e in data.push(beat) {
                match e {
                    RxDataEvent::Verdict {
                        packet, verdict, ..
                    } => due = Some((n + 50, packet, verdict)),
                    RxDataEvent::End(RxDataEnd::Decoded) => decoded += 1,
                    _ => {}
                }
            }
        }
        if let Some((_, tag, verdict)) = due.filter(|d| d.0 == n) {
            due = None;
            front.signal(tag, verdict);
        }
    }
    Some((t.elapsed().as_secs_f64(), decoded))
}

/// [`run`] with `workers` threads beside this one, the samples in pieces of a millisecond.
fn run_threads(adc: &[(i16, i16)], workers: usize) -> Option<(f64, usize)> {
    let mut rx = RxPipeline::new(FS, clock_ratio(FS, CARRIER_HZ), workers)?;
    let t = Instant::now();
    for piece in adc.chunks(20_000) {
        rx.push(piece);
    }
    let packets = rx.finish()?;
    let seconds = t.elapsed().as_secs_f64();
    let end = Some(&RxDataEvent::End(RxDataEnd::Decoded));
    let decoded = packets.iter().filter(|p| p.events.last() == end);
    Some((seconds, decoded.count()))
}

fn main() {
    println!(
        "# Msample/s, best of 3 | front | receiver | +1 | +2 | +3 | +4 | +6 | +8 | frames decoded"
    );
    let mut rng = Rng::new(7);
    for (name, rate) in [
        ("noise", None),
        ("6 Mb/s", Some(Rate::R6)),
        ("24 Mb/s", Some(Rate::R24)),
        ("54 Mb/s", Some(Rate::R54)),
    ] {
        let (adc, frames) = stream(rate, &mut rng);
        let best = |f: &dyn Fn() -> Option<(f64, usize)>| {
            (0..3)
                .filter_map(|_| f())
                .fold((f64::MAX, usize::MAX), |a, b| (a.0.min(b.0), a.1.min(b.1)))
        };
        let speed = |s: f64| adc.len() as f64 / s / 1e6;
        print!("{name:<8} | {:6.2}", speed(best(&|| run(&adc, false)).0));
        let one = best(&|| run(&adc, true));
        print!(" | {:6.2}", speed(one.0));
        let mut decoded = one.1;
        for workers in [1, 2, 3, 4, 6, 8] {
            let r = best(&|| run_threads(&adc, workers));
            decoded = decoded.min(r.1);
            print!(" | {:6.2}", speed(r.0));
        }
        println!(" | {decoded} of {frames}");
    }
}
