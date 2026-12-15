//! Gates of R0-17's whole receivers over N chains on T transceivers
//! (`docs/gates/rx_ofdm.md`): `rx_ofdm::decode_ppdu_transceivers` (float) and
//! `rx_ofdm_fixed::decode_ppdu_link` (integer).
//!
//! References: the single-chain receivers as the case of one chain (each with its own G1/G2
//! and the standard's printed waveform behind it); the transmitter's PSDU; and diversity —
//! frames a single chain loses in deep fades must come back over four.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{mean_power, resample, Rng, Sample};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front_fixed::IQ;
use radio_phy::rx_ofdm::{
    decode_ppdu_from, decode_ppdu_transceivers, Decoded, RxOfdmConfig, RxOfdmError, Tracking,
};
use radio_phy::rx_ofdm_fixed::{
    decode_ppdu_fixed, decode_ppdu_link, to_fixed, FixedOfdmConfig, FixedTracking,
};

fn frame(psdu: &[u8], rate: Rate) -> Vec<Sample> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    // 192 samples of nothing before T1's window, as after an acquisition with no back-off.
    build_ppdu(psdu, rate, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect()
}

fn psdu(len: usize, rng: &mut Rng) -> Vec<u8> {
    (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect()
}

/// x through a three-tap Rayleigh channel of unit mean power, its transceiver's phase walk
/// (`walk`: start and seed; the chains of one transceiver turned alike, 0.02 rad a sample),
/// and noise for a mean SNR of `snr` dB (against the channel's mean gain, not this draw's).
fn fading(x: &[Sample], walk: (f64, u64), snr: f64, rng: &mut Rng) -> Vec<Sample> {
    let p = [0.6, 0.3, 0.1];
    let taps: Vec<Sample> = p
        .iter()
        .map(|&v: &f64| {
            let s = (v / 2.0).sqrt();
            (rng.gaussian() * s, rng.gaussian() * s)
        })
        .collect();
    let y: Vec<Sample> = (0..x.len())
        .map(|n| {
            taps.iter().enumerate().fold((0.0, 0.0), |a, (d, t)| {
                let v = if n >= d { x[n - d] } else { (0.0, 0.0) };
                (a.0 + v.0 * t.0 - v.1 * t.1, a.1 + v.0 * t.1 + v.1 * t.0)
            })
        })
        .collect();
    let (mut a, seed) = walk;
    let mut w = Rng::new(seed);
    let n0 = mean_power(x) / 10f64.powf(snr / 10.0);
    let s = (n0 / 2.0).sqrt();
    y.iter()
        .map(|v| {
            a += 0.02 * w.gaussian();
            let t = (v.0 * a.cos() - v.1 * a.sin(), v.0 * a.sin() + v.1 * a.cos());
            (t.0 + rng.gaussian() * s, t.1 + rng.gaussian() * s)
        })
        .collect()
}

#[test]
fn one_chain_is_the_single_chain_receiver() {
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x17_e000);
    for rate in [Rate::R6, Rate::R24, Rate::R54] {
        for snr in [8.0, 25.0] {
            let x = frame(&psdu(200, &mut rng), rate);
            let y = fading(&x, (0.0, rng.next_u64()), snr, &mut rng);
            let z = to_fixed(&y, 2048.0, 12);
            let a = decode_ppdu_from(&y, 188, &cfg, Tracking::default());
            let b = decode_ppdu_transceivers(&[&y], &[0], 188, &cfg, Tracking::default());
            assert_eq!(a, b, "float {rate:?} {snr}");
            let c = decode_ppdu_fixed(&z, 188, &cfg, &fx, FixedTracking::unknown(&fx));
            let d = decode_ppdu_link(&[&z], &[0], 188, &cfg, &fx, FixedTracking::unknown(&fx));
            assert_eq!(c, d, "integer {rate:?} {snr}");
        }
    }
}

#[test]
fn four_chains_bring_back_what_one_loses() {
    // 24 Mb/s, 1000 octets, a sample clock 300 ppm off (the window moves by about two samples
    // over a frame, the trackers started from the offset), a mean SNR of 10 dB per chain in
    // three-tap Rayleigh fading, 4 chains on 2 transceivers whose phases wander apart
    // (0.02 rad a sample each, ≈ 0.18 rad a symbol; a constant phase would be absorbed by each
    // chain's estimate): one chain (the first) loses many frames, the four few — the float and
    // the integer receiver alike, each with a common phase per transceiver.
    let ppm = 300.0;
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig::default();
    let groups = [0usize, 0, 1, 1];
    let mut rng = Rng::new(0x17_f000);
    let frames = 300;
    let (mut one_f, mut four_f, mut one_i, mut four_i) = (0, 0, 0, 0);
    let (mut moved_f, mut moved_i) = (0.0f64, 0.0f64);
    for _ in 0..frames {
        let data = psdu(1000, &mut rng);
        let x = resample(&frame(&data, Rate::R24), ppm);
        let walks = [
            (std::f64::consts::TAU * rng.uniform(), rng.next_u64()),
            (std::f64::consts::TAU * rng.uniform(), rng.next_u64()),
        ];
        let ys: Vec<Vec<Sample>> = groups
            .iter()
            .map(|&t| fading(&x, walks[t], 10.0, &mut rng))
            .collect();
        // One AGC for the link: the chains at a common level, -15 dBFS on average.
        let k = (10f64.powf(-1.5) / (ys.iter().map(|y| mean_power(y)).sum::<f64>() / 4.0)).sqrt();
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
        let yr: Vec<&[Sample]> = ys.iter().map(|y| y.as_slice()).collect();
        let zr: Vec<&[IQ]> = zs.iter().map(|z| z.as_slice()).collect();
        let tf = Tracking::from_clock_offset(ppm);
        let ti = FixedTracking::from_clock_offset(ppm, &fx);
        let ok = |r: &Result<Decoded, RxOfdmError>| r.as_ref().is_ok_and(|d| d.psdu == data);
        let last = |r: &Result<Decoded, RxOfdmError>| {
            r.as_ref()
                .ok()
                .and_then(|d| d.timing.last().copied())
                .unwrap_or(0.0)
                .abs()
        };
        one_f += usize::from(ok(&decode_ppdu_from(&ys[0], 188, &cfg, tf)));
        let f = decode_ppdu_transceivers(&yr, &groups, 188, &cfg, tf);
        four_f += usize::from(ok(&f));
        moved_f = moved_f.max(last(&f));
        one_i += usize::from(ok(&decode_ppdu_fixed(&zs[0], 188, &cfg, &fx, ti)));
        let i = decode_ppdu_link(&zr, &groups, 188, &cfg, &fx, ti);
        four_i += usize::from(ok(&i));
        moved_i = moved_i.max(last(&i));
    }
    println!(
        "frames received of {frames}: float one {one_f}, four {four_f}; integer one {one_i}, four {four_i}; drift at the last symbol up to {moved_f:.2} / {moved_i:.2} samples"
    );
    assert!(
        moved_f > 1.5 && moved_i > 1.5,
        "the windows did not move: {moved_f} {moved_i}"
    );
    assert!(
        one_f < frames * 8 / 10,
        "one chain should lose frames here: {one_f}"
    );
    assert!(
        one_i < frames * 8 / 10,
        "one chain should lose frames here: {one_i}"
    );
    assert!(four_f >= frames * 95 / 100, "four chains: {four_f}");
    assert!(
        four_i >= frames * 95 / 100,
        "four chains, integer: {four_i}"
    );
}

#[test]
fn the_shortest_chain_bounds_the_stream() {
    // A real frame on two chains, the second cut in the middle of DATA: the error is the one
    // a single stream of that length gives.
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x17_e200);
    let x = frame(&psdu(500, &mut rng), Rate::R12);
    let z = to_fixed(&x, 2048.0, 12);
    let cut = x.len() / 2;
    let one = decode_ppdu_from(&x[..cut], 188, &cfg, Tracking::default());
    assert!(matches!(one, Err(RxOfdmError::Truncated { have, .. }) if have == cut));
    assert_eq!(
        decode_ppdu_transceivers(&[&x, &x[..cut]], &[0, 1], 188, &cfg, Tracking::default()),
        one
    );
    let t = FixedTracking::unknown(&fx);
    let one = decode_ppdu_fixed(&z[..cut], 188, &cfg, &fx, t);
    assert!(matches!(one, Err(RxOfdmError::Truncated { have, .. }) if have == cut));
    assert_eq!(
        decode_ppdu_link(&[&z[..cut], &z], &[0, 1], 188, &cfg, &fx, t),
        one
    );
}

#[test]
fn groupings_that_do_not_fit_are_refused() {
    // Refused before anything is read: a truncated stream of no samples.
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x17_e100);
    let x = frame(&psdu(100, &mut rng), Rate::R12);
    let z = to_fixed(&x, 2048.0, 12);
    let none = Err(RxOfdmError::Truncated { needed: 0, have: 0 });
    let start = 160 + 32 - 4;
    assert_eq!(
        decode_ppdu_transceivers(&[&x], &[0, 0], start, &cfg, Tracking::default()),
        none
    );
    assert_eq!(
        decode_ppdu_transceivers(&[], &[], start, &cfg, Tracking::default()),
        none
    );
    let t = FixedTracking::unknown(&fx);
    assert_eq!(decode_ppdu_link(&[&z], &[0, 0], start, &cfg, &fx, t), none);
    assert_eq!(decode_ppdu_link(&[], &[], start, &cfg, &fx, t), none);
    // A transceiver with no chain.
    let two = [&x[..], &x[..]];
    assert_eq!(
        decode_ppdu_transceivers(&two, &[0, 2], start, &cfg, Tracking::default()),
        none
    );
    assert_eq!(
        decode_ppdu_transceivers(&[&x], &[1], start, &cfg, Tracking::default()),
        none
    );
    assert_eq!(
        decode_ppdu_link(&[&z, &z], &[0, 2], start, &cfg, &fx, t),
        none
    );
    assert_eq!(decode_ppdu_link(&[&z], &[1], start, &cfg, &fx, t), none);
    // The same frame decodes when the grouping fits.
    assert!(decode_ppdu_transceivers(&[&x], &[0], start, &cfg, Tracking::default()).is_ok());
    assert!(decode_ppdu_link(&[&z], &[0], start, &cfg, &fx, t).is_ok());
}
