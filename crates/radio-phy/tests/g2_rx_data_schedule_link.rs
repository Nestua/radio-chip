//! Gate for the cycle model over T transceivers (R0-17 gate 4, `docs/gates/rx_data.md`
//! 2026-12-16): `RxDataSchedule::new_link` keeps its own rules (no violation), decodes what
//! the stream model decodes, and keeps real time: a data symbol's period, the stream offered
//! every cycle, at most 640 clocks (80 samples at 8 clocks a sample) up to T = 6.
//!
//! References: the blocks' latencies over T are their G3 gates' (`rx_channel_n`, `rx_symbol_n`,
//! `rx_track_n`); at T = 1 the rules are `g2_rx_data_schedule.rs`'s, 246 clocks a symbol.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{mean_power, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data::{DataTiming, RxDataSchedule};
use radio_phy::rx_data_fixed::{LinkBeat, RxDataEnd, RxDataEvent};
use radio_phy::rx_front_fixed::{HandoffConfig, HandoffEnd, HandoffStart, IQ};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{to_fixed, FixedOfdmConfig};

/// The real-time budget of a data symbol: 80 samples at 8 clocks a sample.
const BUDGET: usize = 640;

/// A link's beats for one frame from T1's window on: each chain the frame through its own
/// two-tap channel and a little noise, at a common level; the stream ends with a packet mark.
fn beats(psdu: &[u8], rate: Rate, map: &[usize], rng: &mut Rng) -> Vec<LinkBeat> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let x: Vec<Sample> = build_ppdu(psdu, rate, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .skip(192)
        .chain(std::iter::repeat_n((0.0, 0.0), 100))
        .collect();
    let ys: Vec<Vec<Sample>> = map
        .iter()
        .map(|_| {
            let (a, b) = (
                (0.8 + 0.2 * rng.uniform(), 0.2 * rng.gaussian()),
                (0.3 * rng.gaussian(), 0.3 * rng.gaussian()),
            );
            let n = (mean_power(&x) * 1e-3 / 2.0).sqrt();
            (0..x.len())
                .map(|k| {
                    let p = if k > 0 { x[k - 1] } else { (0.0, 0.0) };
                    let v = x[k];
                    (
                        v.0 * a.0 - v.1 * a.1 + p.0 * b.0 - p.1 * b.1 + n * rng.gaussian(),
                        v.0 * a.1 + v.1 * a.0 + p.0 * b.1 + p.1 * b.0 + n * rng.gaussian(),
                    )
                })
                .collect()
        })
        .collect();
    let p = ys.iter().map(|y| mean_power(y)).sum::<f64>() / ys.len() as f64;
    let k = (10f64.powf(-1.5) / p).sqrt();
    let zs: Vec<Vec<IQ>> = ys
        .iter()
        .map(|y| {
            to_fixed(
                &y.iter().map(|v| (v.0 * k, v.1 * k)).collect::<Vec<_>>(),
                2048.0,
                12,
            )
        })
        .collect();
    let mut out: Vec<LinkBeat> = (0..zs[0].len())
        .map(|n| LinkBeat::Sample {
            zs: zs.iter().map(|z| z[n]).collect(),
            first: (n == 0).then_some(HandoffStart {
                cfo_phase: 0,
                packet: 3,
            }),
        })
        .collect();
    out.push(LinkBeat::End(HandoffEnd::Packet));
    out
}

/// A beat offered every cycle, taken when the schedule is ready.
fn offer(s: &mut RxDataSchedule, beats: &[LinkBeat]) {
    let mut clock = 0;
    let mut i = 0;
    while i < beats.len() {
        if s.ready_at(clock) {
            s.take_link(clock, &beats[i]);
            i += 1;
        }
        clock += 1;
        assert!(clock < 1000 * beats.len(), "stalled at beat {i}");
    }
}

#[test]
fn over_t_transceivers_a_symbol_keeps_real_time() {
    let maps: [&[usize]; 7] = [
        &[0],
        &[0, 0],
        &[0, 1],
        &[0, 1, 2, 0],
        &[0, 1, 2, 3],
        &[0, 1, 2, 3, 4, 0, 1, 2],
        &[0, 1, 2, 3, 4, 5, 0, 1],
    ];
    let mut rng = Rng::new(0x5c_0de4);
    for map in maps {
        let t = map.iter().max().unwrap() + 1;
        let mut periods = Vec::new();
        for rate in [Rate::R6, Rate::R54] {
            let data: Vec<u8> = (0..400).map(|_| rng.next_u64() as u8).collect();
            let b = beats(&data, rate, map, &mut rng);
            let mut s = RxDataSchedule::new_link(
                RxOfdmConfig::default(),
                FixedOfdmConfig::default(),
                HandoffConfig::default(),
                None,
                DataTiming::default(),
                map,
            )
            .unwrap();
            offer(&mut s, &b);
            let what = format!("{map:?} {rate:?}");
            assert!(s.violations().is_empty(), "{what}: {:?}", s.violations());
            let octets: Vec<u8> = s
                .events()
                .iter()
                .filter_map(|e| match e.1 {
                    RxDataEvent::Octet { octet, .. } => Some(octet),
                    _ => None,
                })
                .collect();
            assert_eq!(octets, data, "{what}");
            assert_eq!(
                s.events().last().map(|e| e.1),
                Some(RxDataEvent::End(RxDataEnd::Decoded)),
                "{what}"
            );
            let thetas: Vec<usize> = s.symbols().iter().skip(1).map(|r| r.theta).collect();
            let period = thetas
                .windows(2)
                .skip(2)
                .map(|w| w[1] - w[0])
                .max()
                .unwrap();
            assert!(period <= BUDGET, "{what}: {period} clocks a symbol");
            if t == 1 {
                assert_eq!(period, 246, "{what}: one transceiver's period");
            }
            periods.push(period);
        }
        println!(
            "T {t} ({} chains): {periods:?} clocks a symbol (6, 54 Mb/s)",
            map.len()
        );
    }
}
