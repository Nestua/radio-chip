//! Gate for the streaming data path over N chains (R0-17 gate 4, `docs/gates/rx_data.md`
//! 2026-12-16): `RxDataFixed` over a link takes beats of N samples and must decide what the
//! whole-buffer decoder over the link, `decode_ppdu_link`, decides on the same samples.
//!
//! References (our models: the data path's consistency, not G1): `RxDataFixed::push` on one
//! chain, which `g2_rx_data_stream.rs` holds to `decode_ppdu_fixed`; and `decode_ppdu_link`,
//! which has its own gates (`g1_rx_decode_chains.rs`, `g2_rx_link.rs`) and `rxlink`'s PER.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{mean_power, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data_fixed::{LinkBeat, RxDataEnd, RxDataEvent, RxDataFixed};
use radio_phy::rx_front_fixed::{HandoffBeat, HandoffConfig, HandoffEnd, HandoffStart, IQ};
use radio_phy::rx_ofdm::{RxOfdmConfig, RxOfdmError};
use radio_phy::rx_ofdm_fixed::{
    decode_ppdu_link, to_fixed, FixedOfdmConfig, FixedTracking, LinkWeight,
};

/// A frame from T1's window on (the stream's first beat), with 200 samples of silence after.
fn frame(psdu: &[u8], rate: Rate) -> Vec<Sample> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let mut x: Vec<Sample> = build_ppdu(psdu, rate, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .skip(192)
        .collect();
    x.extend(std::iter::repeat_n((0.0, 0.0), 200));
    x
}

/// x through a three-tap Rayleigh channel, its transceiver's phase (a start, walking 0.02 rad
/// a sample, the chains of one transceiver alike), and noise for a mean SNR of `snr` dB.
fn fading(x: &[Sample], walk: (f64, u64), snr: f64, rng: &mut Rng) -> Vec<Sample> {
    let taps: Vec<Sample> = [0.6f64, 0.3, 0.1]
        .iter()
        .map(|&v| {
            let s = (v / 2.0).sqrt();
            (rng.gaussian() * s, rng.gaussian() * s)
        })
        .collect();
    let (mut a, seed) = walk;
    let mut w = Rng::new(seed);
    let n0 = mean_power(x) / 10f64.powf(snr / 10.0);
    let s = (n0 / 2.0).sqrt();
    (0..x.len())
        .map(|n| {
            let v = taps.iter().enumerate().fold((0.0, 0.0), |acc, (d, t)| {
                let v = if n >= d { x[n - d] } else { (0.0, 0.0) };
                (acc.0 + v.0 * t.0 - v.1 * t.1, acc.1 + v.0 * t.1 + v.1 * t.0)
            });
            a += 0.02 * w.gaussian();
            let r = (v.0 * a.cos() - v.1 * a.sin(), v.0 * a.sin() + v.1 * a.cos());
            (r.0 + rng.gaussian() * s, r.1 + rng.gaussian() * s)
        })
        .collect()
}

/// The chains of one link at a common level (one gain, −15 dBFS on average), 12-bit.
fn link(x: &[Sample], map: &[usize], snr: f64, rng: &mut Rng) -> Vec<Vec<IQ>> {
    let t = map.iter().max().unwrap() + 1;
    let walks: Vec<(f64, u64)> = (0..t)
        .map(|_| (std::f64::consts::TAU * rng.uniform(), rng.next_u64()))
        .collect();
    let ys: Vec<Vec<Sample>> = map.iter().map(|&t| fading(x, walks[t], snr, rng)).collect();
    let p = ys.iter().map(|y| mean_power(y)).sum::<f64>() / ys.len() as f64;
    let k = (10f64.powf(-1.5) / p).sqrt();
    ys.iter()
        .map(|y| {
            to_fixed(
                &y.iter().map(|v| (v.0 * k, v.1 * k)).collect::<Vec<_>>(),
                2048.0,
                12,
            )
        })
        .collect()
}

fn start(k: usize) -> Option<HandoffStart> {
    (k == 0).then_some(HandoffStart {
        cfo_phase: 0,
        packet: 7,
    })
}

/// The stream model's events over the link, the stream closed by a stop mark.
fn stream(zs: &[Vec<IQ>], map: &[usize], fx: FixedOfdmConfig) -> Vec<RxDataEvent> {
    let mut m = RxDataFixed::new_link(
        RxOfdmConfig::default(),
        fx,
        HandoffConfig::default(),
        None,
        map,
    )
    .unwrap();
    let mut ev = Vec::new();
    for k in 0..zs[0].len() {
        let beat = LinkBeat::Sample {
            zs: zs.iter().map(|z| z[k]).collect(),
            first: start(k),
        };
        ev.extend(m.push_link(&beat));
    }
    ev.extend(m.push_link(&LinkBeat::End(HandoffEnd::Stopped)));
    ev
}

#[test]
fn one_chain_is_the_one_chain_stream() {
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x4d_a7a0);
    for rate in [Rate::R6, Rate::R24, Rate::R54] {
        for snr in [5.0, 25.0] {
            let data: Vec<u8> = (0..120).map(|_| rng.next_u64() as u8).collect();
            let zs = link(&frame(&data, rate), &[0], snr, &mut rng);
            let mut one =
                RxDataFixed::new(RxOfdmConfig::default(), fx, HandoffConfig::default(), None)
                    .unwrap();
            let mut want = Vec::new();
            for (k, &z) in zs[0].iter().enumerate() {
                want.extend(one.push(HandoffBeat::Sample { z, first: start(k) }));
            }
            want.extend(one.push(HandoffBeat::End(HandoffEnd::Stopped)));
            assert_eq!(stream(&zs, &[0], fx), want, "{rate:?} {snr} dB");
        }
    }
}

#[test]
fn the_link_stream_decodes_what_the_link_buffer_decodes() {
    stream_against_buffer(LinkWeight::Equal);
}

/// The same with the chains weighed by what they hear (R0-20), the first chain at an eighth of
/// the others' level, signal and noise.
#[test]
fn the_weighted_link_stream_decodes_what_the_link_buffer_decodes() {
    stream_against_buffer(LinkWeight::Heard(3));
}

fn stream_against_buffer(link_weight: LinkWeight) {
    let fx = FixedOfdmConfig {
        link_weight,
        ..FixedOfdmConfig::default()
    };
    let cfg = RxOfdmConfig::default();
    let maps: [&[usize]; 6] = [
        &[0, 0],
        &[0, 1],
        &[0, 0, 1, 1],
        &[0, 1, 2, 0],
        &[0, 0, 1, 1, 2, 2, 3, 3],
        &[0, 1, 2, 3, 4, 5, 0, 1],
    ];
    let mut rng = Rng::new(0x4d_a7a1);
    let (mut decoded, mut failed, mut truncated, mut cases) = (0, 0, 0, 0);
    for map in maps {
        for rate in [Rate::R6, Rate::R24, Rate::R54] {
            for snr in [-8.0, 0.0, 6.0, 12.0, 25.0] {
                let data: Vec<u8> = (0..150).map(|_| rng.next_u64() as u8).collect();
                let mut zs = link(&frame(&data, rate), map, snr, &mut rng);
                if link_weight != LinkWeight::Equal {
                    zs[0].iter_mut().for_each(|v| *v = (v.0 >> 3, v.1 >> 3));
                }
                let ev = stream(&zs, map, fx);
                let zr: Vec<&[IQ]> = zs.iter().map(|z| z.as_slice()).collect();
                let whole = decode_ppdu_link(&zr, map, 0, &cfg, &fx, FixedTracking::unknown(&fx));
                let octets: Vec<u8> = ev
                    .iter()
                    .filter_map(|e| match e {
                        RxDataEvent::Octet { octet, .. } => Some(*octet),
                        _ => None,
                    })
                    .collect();
                let end = ev.iter().rev().find_map(|e| match e {
                    RxDataEvent::End(x) => Some(*x),
                    _ => None,
                });
                let what = format!("{map:?} {rate:?} {snr} dB");
                match whole {
                    Ok(d) => {
                        assert_eq!(end, Some(RxDataEnd::Decoded), "{what}");
                        assert_eq!(octets, d.psdu, "{what}");
                        decoded += usize::from(d.psdu == data);
                    }
                    // A SIGNAL that decodes to a frame longer than the stream: the buffer
                    // says Truncated, the stream ends Truncated after what it decoded (ADR
                    // 0010, Context 3, as g2_rx_data_stream.rs compares).
                    Err(RxOfdmError::Truncated { .. }) => {
                        assert_eq!(end, Some(RxDataEnd::Truncated), "{what}");
                        truncated += 1;
                    }
                    Err(e) => {
                        assert_eq!(end, Some(RxDataEnd::Signal(e)), "{what}");
                        assert!(octets.is_empty(), "{what}");
                        failed += 1;
                    }
                }
                cases += 1;
            }
        }
    }
    println!(
        "{cases} frames: {decoded} decoded right, {failed} SIGNAL failed, {truncated} truncated, both alike"
    );
    assert!(
        decoded > cases / 3 && failed > 0,
        "the cases do not span: {decoded} {failed}"
    );
}
