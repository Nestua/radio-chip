//! The threaded receiver (`radio_tools::pipeline`) against the plain loop over the golden
//! model on one thread: the same packets, in the same order, with the same events.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent, RxDataFixed};
use radio_phy::rx_front::RxConfig;
use radio_phy::rx_front_fixed::{
    to_adc, FixedRxConfig, HandoffBeat, HandoffConfig, RxHandoffFixed,
};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{clock_ratio, FixedOfdmConfig};
use radio_tools::pipeline::{RxPacket, RxPipeline, VERDICT_LATENCY};
use std::collections::BTreeMap;

const FS: f64 = 20e6;

/// Frames of random rate, length, level and CFO at random places: some apart, some closer
/// than the receiver's tail, some over one another, some too weak for SIGNAL; the last is cut.
fn scene(rng: &mut Rng, frames: usize) -> Vec<(i16, i16)> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let rates = [Rate::R6, Rate::R12, Rate::R24, Rate::R36, Rate::R54];
    let mut x: Vec<Sample> = vec![(0.0, 0.0); 700];
    for _ in 0..frames {
        let mut pick = |n: u64| (rng.next_u64() % n) as usize;
        let len = 1 + pick(400);
        let psdu: Vec<u8> = (0..len).map(|_| pick(256) as u8).collect();
        let f = build_ppdu(&psdu, rates[pick(5)], 0x5d, &cfg).unwrap();
        // The weakest are near the noise, the strongest reach the ADC's rails.
        let gain = scale * 10f64.powf((pick(43) as f64 - 34.0) / 20.0);
        let cfo = pick(200_000) as f64 - 100_000.0;
        let f: Vec<Sample> = f
            .iter()
            .map(|s| (s.re as f64 * gain, s.im as f64 * gain))
            .collect();
        let f = frequency_offset(&f, cfo, FS, 0.0);
        let at = match pick(3) {
            0 => x.len() + pick(1500),
            1 => x.len() + pick(40),
            _ => x.len() - pick(600),
        };
        x.resize(x.len().max(at + f.len()), (0.0, 0.0));
        for (a, b) in x[at..].iter_mut().zip(&f) {
            *a = (a.0 + b.0, a.1 + b.1);
        }
    }
    x.truncate(x.len() - 150);
    // Noise 36 dB below the loudest frames' nominal level.
    to_adc(&awgn(&x, 36.0, 0.013, rng), 2048.0)
}

/// The receiver on one thread, as `rxper stream` has it: the packets, and the hold on the
/// gain after every sample.
fn plain(adc: &[(i16, i16)], ratio: Option<u16>) -> (Vec<RxPacket>, Vec<bool>) {
    let pace = HandoffConfig::default();
    let mut front = RxHandoffFixed::new(RxConfig::new(FS), FixedRxConfig::default(), pace);
    let (cfg, fx) = (RxOfdmConfig::default(), FixedOfdmConfig::default());
    let mut data = RxDataFixed::new(cfg, fx, pace, ratio).unwrap();
    let mut packets: Vec<RxPacket> = Vec::new();
    let mut holds = Vec::new();
    // The data path's events belong to the packet whose first beat came last; the tags count
    // the declarations from 1 and wrap at 256.
    let mut by_tag: BTreeMap<u8, usize> = BTreeMap::new();
    let (mut reading, mut due) = (0, None);
    for (n, &s) in adc.iter().enumerate() {
        let step = front.push(s, usize::MAX);
        if let Some(a) = step.acquired {
            packets.push(RxPacket {
                acquired: a,
                events: Vec::new(),
            });
            by_tag.insert(packets.len() as u8, packets.len() - 1);
        }
        for beat in step.beats {
            let opens = match &beat {
                HandoffBeat::Sample { first, .. } => first.map(|f| by_tag[&f.packet]),
                HandoffBeat::End(_) => None,
            };
            let events = data.push(beat);
            for e in &events {
                if let RxDataEvent::Verdict {
                    packet, verdict, ..
                } = e
                {
                    due = Some((n + VERDICT_LATENCY, *packet, *verdict));
                }
            }
            if !events.is_empty() {
                packets[reading].events.extend(events);
            }
            reading = opens.unwrap_or(reading);
        }
        if let Some((_, tag, verdict)) = due.filter(|d| d.0 == n) {
            due = None;
            front.signal(tag, verdict);
        }
        holds.push(front.hold());
    }
    (packets, holds)
}

#[test]
fn the_threads_give_what_one_gives() {
    let ratio = clock_ratio(FS, 5.5e9);
    let mut rng = Rng::new(0x71fe);
    // How often each kind of packet came, by its last event.
    let mut kinds = BTreeMap::new();
    for round in 0..150 {
        let mut adc = scene(&mut rng, 12);
        let (mut want, mut holds) = plain(&adc, ratio);
        if round % 5 == 0 {
            // The samples end between the last declaration and its first beat.
            adc.truncate(want[want.len() - 1].acquired.decided_at + 1);
            (want, holds) = plain(&adc, ratio);
            assert!(want[want.len() - 1].events.is_empty());
        }
        for p in &want {
            let kind = match p.events.last() {
                None => "never read",
                Some(RxDataEvent::End(RxDataEnd::Decoded)) => "decoded",
                Some(RxDataEvent::End(RxDataEnd::Signal(_))) => "no SIGNAL",
                Some(RxDataEvent::End(RxDataEnd::Aborted(_))) => "aborted",
                Some(RxDataEvent::End(_)) => "other end",
                Some(_) => "cut",
            };
            *kinds.entry(kind).or_insert(0) += 1;
        }
        // The samples in pieces of any size, the packets taken as they come.
        for workers in [0, 1, 3] {
            let mut rx = RxPipeline::new(FS, ratio, workers).unwrap();
            let (mut got, mut declared) = (Vec::new(), Vec::new());
            let mut n = 0;
            for piece in adc.chunks([1, 97, 4096][round % 3]) {
                declared.extend(rx.push(piece));
                n += piece.len();
                assert_eq!(rx.hold(), holds[n - 1], "round {round}, sample {n}");
                got.extend(std::iter::from_fn(|| rx.poll()));
            }
            got.extend(rx.finish().unwrap());
            assert!(got == want, "round {round}, {workers} workers");
            assert!(declared.iter().eq(want.iter().map(|p| &p.acquired)));
        }
    }
    println!("{kinds:?}");
    for (kind, least) in [
        ("decoded", 100),
        ("no SIGNAL", 10),
        ("aborted", 10),
        ("cut", 5),
    ] {
        assert!(
            kinds.get(kind).is_some_and(|&n| n >= least),
            "{kind}: {kinds:?}"
        );
    }
}

#[test]
fn a_receiver_let_go_ends_its_threads() {
    let adc = scene(&mut Rng::new(5), 12);
    let mut rx = RxPipeline::new(FS, None, 2).unwrap();
    rx.push(&adc);
    drop(rx);
    // And one that was given nothing has nothing.
    assert_eq!(
        RxPipeline::new(FS, None, 2).unwrap().finish(),
        Some(Vec::new())
    );
}
