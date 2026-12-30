//! G2 gate of the integer data path over N chains on T transceivers (R0-17,
//! `docs/gates/rx_ofdm.md`, G0 of 2026-12-15): `rx_ofdm_fixed::{link_from_bins,
//! estimate_link_fixed, link_tracker_constants, symbol_soft_link}`.
//!
//! References:
//! 1. One chain on one transceiver is the single-chain integer path to the bit (which has its
//!    own G2 and G3 and its pinned hashes in `g2_rx_ofdm`).
//! 2. The float receiver over transceivers (`rx_ofdm::equalise_transceivers`, G1 in
//!    `g1_rx_transceivers` and `g1_rx_combine` against MRC's textbook gain and Proakis'
//!    diversity curve): with wide words the integer path must give its soft values.
//!
//! The loss in dB with the default words is a measurement, not a test.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, mean_power, resample, Rng, Sample};
use radio_phy::modulation::Modulation;
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front_fixed::{FixedRxConfig, IQ};
use radio_phy::rx_ofdm::{
    equalise_transceivers, equalise_weighted, estimate_channel, link_weights, soft_bits,
    ChannelEstimate, RxOfdmConfig, Tracking,
};
use radio_phy::rx_ofdm_fixed::{
    decode_ppdu_link, estimate_channel_fixed, estimate_link_fixed, link_tracker_constants,
    symbol_soft_fixed, symbol_soft_link, to_fixed, tracker_constants, FixedOfdmConfig,
    FixedTracking, LinkWeight, WEIGHT_BITS,
};

fn frame(psdu: &[u8], rate: Rate) -> Vec<Sample> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    build_ppdu(psdu, rate, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect()
}

fn psdu(len: usize, rng: &mut Rng) -> Vec<u8> {
    (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect()
}

fn at_level(x: &[Sample], dbfs: f64) -> Vec<Sample> {
    let k = (10f64.powf(dbfs / 10.0) / mean_power(x)).sqrt();
    x.iter().map(|s| (s.0 * k, s.1 * k)).collect()
}

/// x[n]·a + x[n − d]·b.
fn two_path(x: &[Sample], a: Sample, b: Sample, d: usize) -> Vec<Sample> {
    let m = |p: Sample, q: Sample| (p.0 * q.0 - p.1 * q.1, p.0 * q.1 + p.1 * q.0);
    (0..x.len())
        .map(|n| {
            let e = if n >= d { m(x[n - d], b) } else { (0.0, 0.0) };
            let f = m(x[n], a);
            (f.0 + e.0, f.1 + e.1)
        })
        .collect()
}

/// `x` turned by a phase that starts at `start` and wanders `step` rad (std) a sample.
fn wander(x: &[Sample], start: f64, step: f64, rng: &mut Rng) -> Vec<Sample> {
    let mut a = start;
    x.iter()
        .map(|s| {
            a += step * rng.gaussian();
            (s.0 * a.cos() - s.1 * a.sin(), s.0 * a.sin() + s.1 * a.cos())
        })
        .collect()
}

fn six_bits() -> RxOfdmConfig {
    RxOfdmConfig {
        soft_max: 31,
        clip: 2.0,
        ..RxOfdmConfig::default()
    }
}

fn wide() -> FixedOfdmConfig {
    FixedOfdmConfig {
        in_bits: 20,
        in_shift: 4,
        fft_bits: 28,
        fft_halve: 0b10_1010,
        twiddle_bits: 24,
        prod_bits: 40,
        kappa_bits: 20,
        scale_frac: 8,
        rate_frac: 20,
        track_bits: 30,
        coef_frac: 24,
        var_frac: 16,
        link_s_bits: None,
        link_float: false,
        link_weight: LinkWeight::Equal,
        rot_round: false,
        traceback: 0,
        front: FixedRxConfig {
            cordic_iters: 24,
            cordic_bits: 30,
            angle_bits: 24,
            nco_phase_bits: 30,
            nco_lut_bits: 16,
            nco_amp_bits: 20,
            ..FixedRxConfig::default()
        },
    }
}

/// `n` chains of one frame: each its own two-path channel and noise (`snr[i]` dB), each
/// transceiver its own wandering phase; quantised to `bits` with `full` scale.
fn chains(
    x: &[Sample],
    groups: &[usize],
    snr: &[f64],
    full: f64,
    bits: u32,
    rng: &mut Rng,
) -> Vec<Vec<IQ>> {
    let n_tx = groups.iter().max().unwrap() + 1;
    let starts: Vec<f64> = (0..n_tx)
        .map(|_| std::f64::consts::TAU * rng.uniform())
        .collect();
    let seeds: Vec<u64> = (0..n_tx).map(|_| rng.next_u64()).collect();
    groups
        .iter()
        .zip(snr)
        .map(|(&t, &snr)| {
            let a = (rng.gaussian() * 0.7, rng.gaussian() * 0.7);
            let b = (rng.gaussian() * 0.4, rng.gaussian() * 0.4);
            let y = two_path(x, a, b, 1 + (rng.next_u64() % 4) as usize);
            // Chains of one transceiver share its phase: the same walk from the same seed.
            let y = wander(&y, starts[t], 0.002, &mut Rng::new(seeds[t]));
            let y = at_level(&awgn(&y, snr, mean_power(&y), rng), -12.0);
            to_fixed(&y, full, bits)
        })
        .collect()
}

#[test]
fn one_chain_is_the_single_chain_path() {
    // Every rate, a two-path channel, noise, 12-bit samples, the default words, both soft
    // formats, the tracker started with a drift: soft values, phases and tracker as
    // `symbol_soft_fixed`, and the constants as `tracker_constants`.
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x17_b000);
    for rate in [Rate::R6, Rate::R18, Rate::R36, Rate::R54] {
        let x = frame(&psdu(300, &mut rng), rate);
        let z = chains(&x, &[0], &[25.0], 2048.0, 12, &mut rng).remove(0);
        let ch = estimate_channel_fixed(&z[188..316], &fx).unwrap();
        let link = estimate_link_fixed(&[&z[188..316]], &[0], &fx).unwrap();
        assert_eq!(
            link_tracker_constants(&link, &fx),
            tracker_constants(&ch, &fx)
        );
        for cfg in [six_bits(), RxOfdmConfig::default()] {
            let mut ta = FixedTracking::start(300.0, 40.0, &fx);
            let mut tb = ta;
            for i in 0..(x.len() - 320) / 80 {
                let m = if i == 0 {
                    Modulation::Bpsk
                } else {
                    rate.modulation()
                };
                let s = (188 + 144 + 80 * i) as i64 + ta.shift;
                let w = &z[s as usize..s as usize + 64];
                let a = symbol_soft_fixed(w, &ch, i, m, &cfg, &fx, &mut ta).unwrap();
                let (soft, phases) =
                    symbol_soft_link(&[w], &link, i, m, &cfg, &fx, &mut tb).unwrap();
                assert_eq!((soft, phases[0]), a, "{rate:?} symbol {i}");
                assert_eq!(phases.len(), 1);
                assert_eq!(ta, tb, "{rate:?} symbol {i}: tracker");
            }
        }
    }
}

#[test]
fn wide_words_give_the_float_transceivers_soft_values() {
    wide_words_against_the_float(LinkWeight::Equal);
}

/// The weights of R0-20, chain i under noise of its own (22 dB to 1 dB): the integer path's are
/// the float's (`link_weights`, G1 in `g1_rx_combine`) as stated, and with them it gives the
/// float's soft values.
#[test]
fn wide_words_give_the_weighted_float_soft_values() {
    for bits in [1, 2, 3, 24] {
        wide_words_against_the_float(LinkWeight::Heard(bits));
    }
}

fn wide_words_against_the_float(link_weight: LinkWeight) {
    // The same 20-bit samples through the float receiver over transceivers and the integer
    // path with wide words, symbol by symbol, every modulation: 2 chains on 2 transceivers,
    // 4 on 2, 8 on 4.
    let fx = FixedOfdmConfig {
        link_weight,
        ..wide()
    };
    let equal = link_weight == LinkWeight::Equal;
    assert!(fx.is_valid());
    let cfg = six_bits();
    let mut rng = Rng::new(0x17_c000);
    let mut seen = std::collections::BTreeSet::new();
    for groups in [&[0usize, 1][..], &[0, 0, 1, 1], &[0, 0, 1, 1, 2, 2, 3, 3]] {
        for rate in [Rate::R6, Rate::R12, Rate::R36, Rate::R54] {
            let x = frame(&psdu(120, &mut rng), rate);
            let snrs: Vec<f64> = (0..groups.len())
                .map(|i| {
                    if equal {
                        22.0
                    } else {
                        22.0 - 7.0 * ((i * 3) % 4) as f64
                    }
                })
                .collect();
            let zs = chains(&x, groups, &snrs, f64::from(1u32 << 19), 20, &mut rng);
            let ys: Vec<Vec<Sample>> = zs
                .iter()
                .map(|z| z.iter().map(|v| (v.0 as f64, v.1 as f64)).collect())
                .collect();
            let fft_start = 188;
            let hs: Vec<ChannelEstimate> = ys
                .iter()
                .map(|y| estimate_channel(&y[fft_start..fft_start + 128]).unwrap())
                .collect();
            let ltfs: Vec<&[IQ]> = zs.iter().map(|z| &z[fft_start..fft_start + 128]).collect();
            let link = estimate_link_fixed(&ltfs, groups, &fx).unwrap();
            let of: Vec<&[Sample]> = ys.iter().map(|y| &y[fft_start..fft_start + 128]).collect();
            let one = (1i64 << WEIGHT_BITS) as f64;
            let weight: Vec<f64> = link.weight.iter().map(|&w| w as f64 / one).collect();
            let float = link_weights(&of).unwrap();
            let most = weight.iter().copied().fold(0.0, f64::max);
            for (w, f) in weight.iter().zip(&float) {
                if let LinkWeight::Heard(bits) = link_weight {
                    // Both are over the largest. With x = 2^-bits: rounding takes a weight up
                    // by (1 + 2x)/(1 + x) at most and down by 1 + x, 1 + 2x between two of
                    // them; the cuts to bits + 2 take S·D down by (1 + x/2)² at most and
                    // S − D by 1 + x/2, (1 + x/2)³ between two.
                    let x = (-f64::from(bits)).exp2();
                    let off = (1.0 + 2.0 * x) * (1.0 + x / 2.0).powi(3) + 1e-4;
                    let ratio = w / most / f;
                    assert!(ratio <= off && ratio * off >= 1.0, "{bits} bits: {ratio}");
                    let m = (w * one) as i64;
                    assert!((m >> m.trailing_zeros()) < 1 << bits, "{bits} bits: {m:b}");
                    seen.insert(m);
                } else {
                    assert_eq!(*w, 1.0 / one);
                }
            }
            let (mut tf, mut ti) = (Tracking::default(), FixedTracking::unknown(&fx));
            let (mut same, mut total) = (0usize, 0usize);
            for i in 0..(x.len() - 320) / 80 {
                let m = if i == 0 {
                    Modulation::Bpsk
                } else {
                    rate.modulation()
                };
                let start = fft_start + 144 + 80 * i;
                let wf: Vec<&[Sample]> = ys.iter().map(|y| &y[start..start + 64]).collect();
                let wi: Vec<&[IQ]> = zs.iter().map(|z| &z[start..start + 64]).collect();
                let (eq, _) =
                    equalise_weighted(&wf, &hs, &weight, groups, i, m, &cfg, &mut tf).unwrap();
                let want = soft_bits(&eq, m, &cfg);
                let (got, _) = symbol_soft_link(&wi, &link, i, m, &cfg, &fx, &mut ti).unwrap();
                assert_eq!(got.len(), want.len());
                for (g, w) in got.iter().zip(&want) {
                    assert!(
                        (g - w).abs() <= 1,
                        "{groups:?} {rate:?} symbol {i}: {g} against {w}"
                    );
                    same += usize::from(g == w);
                    total += 1;
                }
            }
            println!("{groups:?} {rate:?}: {same} of {total} equal");
            assert!(
                same * 1000 >= total * 995,
                "{groups:?} {rate:?}: {same} of {total}"
            );
        }
    }
    assert!(equal || seen.len() >= 3, "{seen:?}");
}

#[test]
fn wide_words_through_a_clock_offset() {
    // The tracker over transceivers at work: the sample clock off by +60 and −100 ppm (the
    // windows following each receiver's moves), longer frames, 2 chains on one transceiver
    // (the one-transceiver constants of summed gains), 4 on 4 (uneven: 1, 1, 2), 8 on 8.
    let fx = wide();
    let cfg = six_bits();
    let mut rng = Rng::new(0x17_d000);
    for (groups, ppm) in [
        (&[0usize, 0][..], 60.0),
        (&[0, 1, 2, 2][..], -100.0),
        (&[0, 1, 2, 3, 4, 5, 6, 7][..], 60.0),
        (&[0, 0, 1, 1][..], -100.0),
    ] {
        for rate in [Rate::R6, Rate::R54] {
            // Long enough for the window to move: 0.7 samples at 60 ppm for 54 Mb/s.
            let len = if rate == Rate::R6 { 800 } else { 4000 };
            let x = resample(&frame(&psdu(len, &mut rng), rate), ppm);
            let zs = chains(&x, groups, &[22.0; 8], f64::from(1u32 << 19), 20, &mut rng);
            let ys: Vec<Vec<Sample>> = zs
                .iter()
                .map(|z| z.iter().map(|v| (v.0 as f64, v.1 as f64)).collect())
                .collect();
            let fft_start = 188;
            let hs: Vec<ChannelEstimate> = ys
                .iter()
                .map(|y| estimate_channel(&y[fft_start..fft_start + 128]).unwrap())
                .collect();
            let ltfs: Vec<&[IQ]> = zs.iter().map(|z| &z[fft_start..fft_start + 128]).collect();
            let link = estimate_link_fixed(&ltfs, groups, &fx).unwrap();
            let (mut tf, mut ti) = (Tracking::default(), FixedTracking::unknown(&fx));
            let (mut same, mut total) = (0usize, 0usize);
            for i in 0..(x.len() - 400) / 80 {
                let m = if i == 0 {
                    Modulation::Bpsk
                } else {
                    rate.modulation()
                };
                assert_eq!(
                    tf.shift, ti.shift,
                    "{groups:?} {ppm} {rate:?} symbol {i}: windows"
                );
                let start = ((fft_start + 144 + 80 * i) as i64 + ti.shift) as usize;
                let wf: Vec<&[Sample]> = ys.iter().map(|y| &y[start..start + 64]).collect();
                let wi: Vec<&[IQ]> = zs.iter().map(|z| &z[start..start + 64]).collect();
                let (eq, _) = equalise_transceivers(&wf, &hs, groups, i, m, &cfg, &mut tf).unwrap();
                let want = soft_bits(&eq, m, &cfg);
                let (got, _) = symbol_soft_link(&wi, &link, i, m, &cfg, &fx, &mut ti).unwrap();
                for (g, w) in got.iter().zip(&want) {
                    assert!(
                        (g - w).abs() <= 1,
                        "{groups:?} {ppm} {rate:?} symbol {i}: {g} against {w}"
                    );
                    same += usize::from(g == w);
                    total += 1;
                }
            }
            println!(
                "{groups:?} {ppm} ppm {rate:?}: {same} of {total} equal, window moved {}",
                ti.shift
            );
            assert!(ti.shift != 0, "{groups:?} {ppm}: the window never moved");
            assert!(
                same * 1000 >= total * 995,
                "{groups:?} {ppm} {rate:?}: {same} of {total}"
            );
        }
    }
}

#[test]
fn bad_links_are_refused() {
    let fx = FixedOfdmConfig::default();
    let z = vec![(1i64, 0i64); 128];
    assert!(estimate_link_fixed(&[], &[], &fx).is_none());
    assert!(estimate_link_fixed(&[&z], &[0, 0], &fx).is_none());
    assert!(estimate_link_fixed(&[&z, &z], &[0, 2], &fx).is_none());
    assert!(estimate_link_fixed(&[&z[..127]], &[0], &fx).is_none());
    let link = estimate_link_fixed(&[&z, &z], &[0, 1], &fx).unwrap();
    let mut t = FixedTracking::unknown(&fx);
    let cfg = RxOfdmConfig::default();
    assert!(symbol_soft_link(&[&z[..64]], &link, 0, Modulation::Bpsk, &cfg, &fx, &mut t).is_none());
    // A link built by hand whose chains name a transceiver it has no gains for.
    let mut bad = link.clone();
    bad.transceiver = vec![0, 2];
    assert!(symbol_soft_link(
        &[&z[..64], &z[..64]],
        &bad,
        0,
        Modulation::Bpsk,
        &cfg,
        &fx,
        &mut t
    )
    .is_none());
}

/// The symbol block's model over a link with θ given (R0-17, for `rvec rx_symbol_n`): one chain
/// is the single chain's `symbol_pilots` and `symbol_from_bins` to the bit; over two
/// transceivers each one's pilots are its own chain's. `symbol_soft_link` is built on the same
/// functions, and its tests above hold.
#[test]
fn link_symbol_from_bins_is_the_symbol_blocks_model() {
    use radio_phy::rx_ofdm_fixed::{
        channel_from_bins, link_from_bins, link_symbol_from_bins, link_symbol_pilots,
        symbol_from_bins, symbol_pilots,
    };
    let fx = FixedOfdmConfig::default();
    let cfg = RxOfdmConfig::default();
    let mut rng = Rng::new(0x51a7);
    let bins = |rng: &mut Rng, bits: u32| {
        let mut z = [(0i64, 0i64); 64];
        for v in z.iter_mut() {
            let r = |rng: &mut Rng| (rng.next_u64() % (1 << bits)) as i64 - (1 << (bits - 1));
            *v = (r(rng), r(rng));
        }
        z
    };
    for case in 0..40 {
        let (t1, t2, z) = (bins(&mut rng, 14), bins(&mut rng, 14), bins(&mut rng, 16));
        let ch = channel_from_bins(&t1, &t2, &fx).expect("channel");
        let link = link_from_bins(&[t1], &[t2], &[0], &fx).expect("link");
        let m = [
            Modulation::Bpsk,
            Modulation::Qpsk,
            Modulation::Qam16,
            Modulation::Qam64,
        ][case % 4];
        let theta = (rng.next_u64() % (1 << 23)) as i64 - (1 << 22);
        let s = case % 130;
        assert_eq!(
            link_symbol_pilots(&[z], &link, s, &fx),
            symbol_pilots(&z, &ch, s, &fx).map(|p| vec![p])
        );
        let (soft, phi) = symbol_from_bins(&z, &ch, s, m, theta, &cfg, &fx).expect("one");
        assert_eq!(
            link_symbol_from_bins(&[z], &link, s, m, theta, &cfg, &fx),
            Some((soft, vec![phi]))
        );
    }
    // Two chains on two transceivers: the pilots are each transceiver's own chain's.
    let (a1, a2, b1, b2) = (
        bins(&mut rng, 14),
        bins(&mut rng, 14),
        bins(&mut rng, 14),
        bins(&mut rng, 14),
    );
    let (za, zb) = (bins(&mut rng, 16), bins(&mut rng, 16));
    let link = link_from_bins(&[a1, b1], &[a2, b2], &[0, 1], &fx).expect("link");
    let ps = link_symbol_pilots(&[za, zb], &link, 3, &fx).expect("pilots");
    let alone = |t1, t2, z| {
        let mut ch = channel_from_bins(&t1, &t2, &fx).expect("channel");
        ch.shift = link.shift;
        symbol_pilots(&z, &ch, 3, &fx).expect("pilots")
    };
    assert_eq!(ps, vec![alone(a1, a2, za), alone(b1, b2, zb)]);
    // A chain count other than the link's is refused.
    assert_eq!(link_symbol_pilots(&[za], &link, 3, &fx), None);
}

/// The tracker's step over a link (R0-17, for `rvec rx_track_n`): one pilot set is `step` to
/// the bit, θ and the fit's state both; no set is refused.
#[test]
fn step_link_of_one_set_is_step() {
    use radio_phy::rx_ofdm_fixed::TrackerConstants;
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x57e9);
    let c = TrackerConstants {
        outer: 1500,
        inner: 400,
        variance: 900,
    };
    let mut a = FixedTracking::from_cfo_word(123_456, 3616, &fx);
    let mut b = a;
    for i in 0..60 {
        let mut p = [(0i64, 0i64); 4];
        for v in p.iter_mut() {
            *v = (
                (rng.next_u64() % 65536) as i64 - 32768,
                (rng.next_u64() % 65536) as i64 - 32768,
            );
        }
        assert_eq!(a.step(&p, &c, i, &fx), b.step_link(&[p], &c, i, &fx));
        assert_eq!((a.theta, a.delta, a.drift), (b.theta, b.delta, b.drift));
        a.move_window(&fx);
        b.move_window(&fx);
    }
    assert_eq!(b.step_link(&[], &c, 61, &fx), None);
}

/// A chain whose antenna is all but dead, one or two steps of the ADC with no signal, has the
/// least noise of all. It must not cost the link its good chains (R0-20): the frame decodes on
/// the other three, whatever the weights.
#[test]
fn an_almost_dead_chain_leaves_the_others_in() {
    let mut rng = Rng::new(0x20_d000);
    let body = psdu(60, &mut rng);
    let x = frame(&body, Rate::R6);
    let groups = [0usize, 0, 1, 1];
    for link_weight in [
        LinkWeight::Equal,
        LinkWeight::Heard(1),
        LinkWeight::Heard(3),
    ] {
        let fx = FixedOfdmConfig {
            link_weight,
            ..FixedOfdmConfig::default()
        };
        for dead in 0..4 {
            let mut zs = chains(&x, &groups, &[15.0; 4], 2048.0, 12, &mut rng);
            for v in &mut zs[dead] {
                *v = (
                    (rng.gaussian() * 0.6).round() as i64,
                    (rng.gaussian() * 0.6).round() as i64,
                );
            }
            let zs: Vec<&[IQ]> = zs.iter().map(Vec::as_slice).collect();
            let start = FixedTracking::unknown(&fx);
            let got = decode_ppdu_link(&zs, &groups, 188, &RxOfdmConfig::default(), &fx, start);
            let psdu = got.map(|d| d.psdu);
            assert_eq!(psdu.as_ref(), Ok(&body), "{link_weight:?}, chain {dead}");
        }
    }
}

/// Frames decoded of `frames`, 6 Mb/s through two paths at −1 dB on four chains, the last hearing a
/// tone (its bin, its level in steps) and its packet `heard` times: weighted over the four, and
/// over the three others.
fn tone_over_a_chain(
    x: &[Sample],
    body: &[u8],
    (bin, tone, heard): (f64, f64, i64),
    frames: usize,
    rng: &mut Rng,
) -> (usize, usize) {
    let fx = FixedOfdmConfig {
        link_weight: LinkWeight::Heard(3),
        ..FixedOfdmConfig::default()
    };
    let decoded = |zs: &[Vec<IQ>], groups: &[usize]| {
        let zs: Vec<&[IQ]> = zs.iter().map(Vec::as_slice).collect();
        let start = FixedTracking::unknown(&fx);
        let got = decode_ppdu_link(&zs, groups, 188, &RxOfdmConfig::default(), &fx, start);
        usize::from(got.is_ok_and(|d| d.psdu == body))
    };
    let (mut with, mut without) = (0, 0);
    for _ in 0..frames {
        let mut zs = chains(x, &[0; 4], &[-1.0; 4], 512.0, 12, rng);
        let deaf = zs.len() - 1;
        without += decoded(&zs[..deaf], &[0; 3]);
        for (n, v) in zs[deaf].iter_mut().enumerate() {
            let (sin, cos) = (std::f64::consts::TAU * bin / 64.0 * n as f64).sin_cos();
            let mut at = |t: f64| (tone * t + 0.6 * rng.gaussian()).round() as i64;
            let own = (v.0 * heard, v.1 * heard);
            *v = (own.0 + at(cos), own.1 + at(sin));
        }
        with += decoded(&zs, &[0; 4]);
    }
    (with, without)
}

/// A chain that hears no packet but a constant tone of 4, 40 or 400 steps costs the weighted link
/// no more than a few frames against the three others alone (R0-20). On a subcarrier the tone is
/// a signal without noise to the two training symbols: weighed as one, it sets the gains. Up to a
/// quarter of a spacing beside it, it still passes for a signal, on every subcarrier it leaks to;
/// so it does beside a bin that holds no subcarrier (DC, the band's edge). On top of the packet
/// the same tones cost at most a tenth of the frames; those between them cost more:
/// `a_middling_tone_over_a_packet_costs_no_more_than_measured`.
#[test]
fn a_tone_on_one_chain_does_not_drown_the_others() {
    let mut rng = Rng::new(0x20_7000);
    let body = psdu(60, &mut rng);
    let x = frame(&body, Rate::R6);
    let mut drowned = Vec::new();
    for (bin, tone, heard) in [9.0, 9.02, 9.05, 9.1, 9.2, 9.5, -20.15, 0.05, 27.05, 31.9]
        .into_iter()
        .flat_map(|b| [(b, 4.0), (b, 40.0), (b, 400.0)])
        .flat_map(|(b, t)| [(b, t, 0), (b, t, 1)])
    {
        let frames = if heard == 1 { 200 } else { 40 };
        let (with, without) = tone_over_a_chain(&x, &body, (bin, tone, heard), frames, &mut rng);
        println!(
            "tone of {tone} at {bin}, packet {heard}: {with} of {frames}, {without} without the chain"
        );
        assert!(without * 4 >= frames * 3, "{without}");
        if with + frames / 10 < without {
            drowned.push((bin, tone, heard, with, without));
        }
    }
    assert!(drowned.is_empty(), "{drowned:?}");
}

/// The tones that cost most on top of a packet, 50 to 70 steps on a subcarrier or a little
/// beside it, and 40 and 50 on a pilot: not far over the channel, but standing over the
/// subcarriers next to them. On a pilot of 40 steps they still cost about a fifth of the frames,
/// a weakness held here so that it does not grow unseen. Without the neighbours' condition they
/// cost up to a quarter elsewhere and 60 of 100 on a pilot (`docs/gates/rx_ofdm.md`, 2026-12-30).
#[test]
fn a_middling_tone_over_a_packet_costs_no_more_than_measured() {
    let mut rng = Rng::new(0x20_7100);
    let body = psdu(60, &mut rng);
    let x = frame(&body, Rate::R6);
    for (bin, tone, lost) in [
        (9.0, 50.0, 15),
        (9.0, 60.0, 15),
        (9.1, 60.0, 15),
        (9.2, 70.0, 30),
        (-7.0, 40.0, 81),
        (21.0, 40.0, 81),
        (21.0, 50.0, 36),
    ] {
        let (with, without) = tone_over_a_chain(&x, &body, (bin, tone, 1), 300, &mut rng);
        println!("tone of {tone} at {bin}: {with} of 300, {without} without the chain");
        assert!(without >= 260, "{without}");
        assert!(with + lost >= without, "{tone} at {bin}: {with}, {without}");
    }
}
