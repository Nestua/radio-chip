//! `rxspeed`: how fast the golden model's streaming receiver runs on this computer, in samples
//! a second on one thread, against the 20 Msample/s of a 20 MHz channel (stage R1 of
//! `ROADMAP.md`: the model in real time on a PC).
//!
//! Two million samples a row: noise alone, then frames of 1500 octets back to back (16 µs
//! between them) at 28 dB, 12-bit ADC. `front` is `RxHandoffFixed` alone, `receiver` with
//! `RxDataFixed` behind it. Build with `--release`.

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

fn main() {
    println!("# Msample/s on one thread, best of 3 | front | receiver | frames decoded");
    let mut rng = Rng::new(7);
    for (name, rate) in [
        ("noise", None),
        ("6 Mb/s", Some(Rate::R6)),
        ("24 Mb/s", Some(Rate::R24)),
        ("54 Mb/s", Some(Rate::R54)),
    ] {
        let (adc, frames) = stream(rate, &mut rng);
        let best = |with_data| {
            (0..3)
                .filter_map(|_| run(&adc, with_data))
                .fold((f64::MAX, 0), |a, b| (a.0.min(b.0), b.1))
        };
        let (front, all) = (best(false), best(true));
        let speed = |s: f64| adc.len() as f64 / s / 1e6;
        println!(
            "{name:<8} | {:6.2} | {:6.2} | {} of {frames}",
            speed(front.0),
            speed(all.0),
            all.1
        );
    }
}
