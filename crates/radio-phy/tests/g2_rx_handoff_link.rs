//! Gate for the hand-off over N chains (R0-17, the G0 of 2026-12-18 in `docs/gates/rx_front.md`;
//! the founder's Q12: chain 0 the master): `RxHandoffFixed::push_link`.
//!
//! References:
//! - every chain's stream is [`handoff_fixed`] of that chain's own ADC samples from chain 0's
//!   T1 window, with chain 0's CFO word: the batch hand-off, gated on its own in
//!   `g2_rx_front.rs` by hand and against the float chain;
//! - at one chain, `push_link` is `push`, beat for beat and hold for hold;
//! - the control (acquisitions, hold, marks, the beats' periods) is chain 0's alone: the
//!   other chains' samples never change it.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, resample, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::{RxConfig, RISE_WAIVER};
use radio_phy::rx_front_fixed::{
    dc_block_fixed, handoff_fixed, to_adc, FixedAcquisition, FixedRxConfig, HandoffBeat,
    HandoffConfig, HandoffLinkBeat, HandoffStart, MasterBy, RxFrontFixed, RxHandoffFixed,
    SignalVerdict, ADC_FULL_SCALE, IQ,
};

use radio_phy::rx_data::{DataTiming, RxDataSchedule};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent};
use radio_phy::rx_handoff::{run_handoff, run_handoff_link, HandoffReader, HandoffTiming};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{clock_ratio, FixedOfdmConfig};

type C = (f64, f64);

const FS: f64 = 20e6;
const CARRIER: f64 = 5.8e9;
/// Samples from the FFT window of T1 to the end of SIGNAL's window.
const SIGNAL_END: usize = 128 + 80;

/// Frames of random octets at −12 dBFS and `snr_db` behind `lead` samples of noise and `gap`
/// after each, the transmitter's clock off by `ppm`, received on `chains` antennas: each
/// chain its own complex gain, its own noise and its own DC offset at the ADC.
fn scene(
    chains: usize,
    snr_db: f64,
    frames: &[(Rate, usize)],
    lead: usize,
    gap: usize,
    ppm: f64,
    seed: u64,
) -> Vec<Vec<(i16, i16)>> {
    let tx = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << tx.data.frac_bits());
    let mut rng = Rng::new(seed);
    let mut x = vec![(0.0, 0.0); lead];
    let mut p = 1.0;
    for &(rate, octets) in frames {
        let psdu: Vec<u8> = (0..octets).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        let f: Vec<C> = build_ppdu(&psdu, rate, 0x5d, &tx)
            .unwrap()
            .iter()
            .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
            .collect();
        p = mean_power(&f);
        x.extend_from_slice(&f);
        x.extend(vec![(0.0, 0.0); gap]);
    }
    let x = if ppm == 0.0 { x } else { resample(&x, ppm) };
    let x = frequency_offset(&x, ppm * 1e-6 * CARRIER, FS, 2.0);
    let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(-12.0 / 20.0) / p.sqrt();
    (0..chains)
        .map(|c| {
            // Chain c: a gain of 0.6 to 1.0 at an angle of 1.1·c rad, its own noise and DC.
            let (a, th) = (1.0 - 0.4 * (c as f64 / 8.0), 1.1 * c as f64);
            let (gr, gi) = (a * th.cos(), a * th.sin());
            let y: Vec<C> = x
                .iter()
                .map(|s| (s.0 * gr - s.1 * gi, s.0 * gi + s.1 * gr))
                .collect();
            let y = awgn(&y, snr_db, p * a * a, &mut rng);
            let dc = 10f64.powf((-20.0 - 2.0 * c as f64) / 20.0) / gain * f64::from(ADC_FULL_SCALE);
            let (dr, di) = ((0.7 * c as f64).cos(), (0.7 * c as f64).sin());
            let y: Vec<C> = y.iter().map(|s| (s.0 - dr * dc, s.1 + di * dc)).collect();
            to_adc(&y, gain)
        })
        .collect()
}

/// What a run over N chains gave.
#[derive(Default)]
struct LinkLog {
    acquired: Vec<FixedAcquisition>,
    hold: Vec<bool>,
    beats: Vec<(usize, HandoffLinkBeat)>,
}

/// Pushes the chains' samples through `push_link`, the reader taking `room(n)` in period n
/// and the decoder's verdict, with `symbols` data symbols, 180 samples after SIGNAL's window
/// of each acquisition.
fn run_link(adc: &[Vec<(i16, i16)>], room: impl Fn(usize) -> usize, symbols: usize) -> LinkLog {
    let fx = FixedRxConfig::default();
    let pace = HandoffConfig::default();
    let mut rx = RxHandoffFixed::new_link(RxConfig::new(FS), fx, pace, adc.len());
    let mut log = LinkLog::default();
    for n in 0..adc[0].len() {
        let x: Vec<(i16, i16)> = adc.iter().map(|c| c[n]).collect();
        let step = rx.push_link(&x, room(n));
        assert_eq!(step.hold, rx.hold());
        log.acquired.extend(step.acquired);
        log.hold.push(step.hold);
        log.beats.extend(step.beats.into_iter().map(|b| (n, b)));
        if let Some(a) = log.acquired.last() {
            if n == a.fft_start + SIGNAL_END + 180 {
                let tag = log
                    .beats
                    .iter()
                    .rev()
                    .find_map(|b| match &b.1 {
                        HandoffLinkBeat::Sample { first: Some(s), .. } => Some(s.packet),
                        _ => None,
                    })
                    .unwrap_or(0);
                rx.signal(
                    tag,
                    Some(SignalVerdict {
                        data_symbols: symbols,
                        patient: false,
                    }),
                );
            }
        }
    }
    log
}

/// The streams of every packet: for each first beat, chain c's samples up to the next mark.
fn packets(log: &LinkLog, chains: usize) -> Vec<(HandoffStart, Vec<Vec<IQ>>)> {
    let mut out: Vec<(HandoffStart, Vec<Vec<IQ>>)> = Vec::new();
    let mut open = false;
    for (_, b) in &log.beats {
        match b {
            HandoffLinkBeat::Sample { z, first } => {
                assert_eq!(z.len(), chains);
                if let Some(s) = first {
                    out.push((*s, vec![Vec::new(); chains]));
                    open = true;
                }
                if open {
                    let last = out.last_mut().unwrap();
                    for (c, v) in z.iter().enumerate() {
                        last.1[c].push(*v);
                    }
                }
            }
            HandoffLinkBeat::End(_) => open = false,
        }
    }
    out
}

/// 100 octets at 54 Mb/s: four data symbols.
const SHORT: (Rate, usize) = (Rate::R54, 100);

#[test]
fn each_chain_is_the_hand_off_of_its_own_samples_at_chain_0s_acquisition() {
    let fx = FixedRxConfig::default();
    for (chains, seed, ppm) in [(2usize, 1u64, 12.5), (4, 2, -33.0), (8, 3, 0.3)] {
        let adc = scene(
            chains,
            30.0,
            &[SHORT, (Rate::R12, 300), SHORT],
            700,
            900,
            ppm,
            seed,
        );
        let log = run_link(&adc, |_| usize::MAX, 4);
        assert_eq!(log.acquired.len(), 3, "{chains} chains");
        let streams = packets(&log, chains);
        assert_eq!(streams.len(), 3);
        for (a, (start, per_chain)) in log.acquired.iter().zip(&streams) {
            assert_eq!(start.cfo_phase, a.cfo_phase);
            for (c, got) in per_chain.iter().enumerate() {
                let want = handoff_fixed(&adc[c][a.fft_start..], 0, a.cfo_phase, &fx).unwrap();
                assert!(got.len() > 300, "chain {c}: {} samples", got.len());
                assert_eq!(got[..], want[..got.len()], "{chains} chains, chain {c}");
            }
        }
        // The chains differ: chain 1's stream is not chain 0's.
        assert_ne!(streams[0].1[0], streams[0].1[1]);
    }
}

#[test]
fn at_one_chain_push_link_is_push() {
    let fx = FixedRxConfig::default();
    let pace = HandoffConfig::default();
    let adc = scene(1, 25.0, &[SHORT, (Rate::R6, 60), SHORT], 500, 700, 20.0, 9);
    let mut one = RxHandoffFixed::new(RxConfig::new(FS), fx, pace);
    let mut link = RxHandoffFixed::new_link(RxConfig::new(FS), fx, pace, 1);
    // `push_into` adds to what its buffer holds; and a receiver of two chains given chain 0
    // alone hands on chain 0's samples, one beat each.
    let mut two = RxHandoffFixed::new_link(RxConfig::new(FS), fx, pace, 2);
    let (mut all, mut into) = (Vec::new(), Vec::new());
    // A reader that is sometimes away, so the pace and the marks are exercised.
    let room = |n: usize| if n % 7 == 3 { 0 } else { 3 };
    for (n, &x) in adc[0].iter().enumerate() {
        let a = one.push(x, room(n));
        let b = link.push_link(&[x], room(n));
        assert_eq!(a.acquired, b.acquired, "push {n}");
        assert_eq!(a.hold, b.hold, "push {n}");
        let mapped: Vec<HandoffBeat> = b
            .beats
            .iter()
            .map(|x| match x {
                HandoffLinkBeat::Sample { z, first } => HandoffBeat::Sample {
                    z: z[0],
                    first: *first,
                },
                HandoffLinkBeat::End(e) => HandoffBeat::End(*e),
            })
            .collect();
        assert_eq!(a.beats, mapped, "push {n}");
        let (acquired, hold) = two.push_into(x, room(n), &mut into);
        assert_eq!((a.acquired, a.hold), (acquired, hold), "push {n}");
        all.extend(a.beats);
        assert_eq!(all.len(), into.len(), "push {n}");
        if n % 401 == 0 {
            two.signal(
                1,
                Some(SignalVerdict {
                    data_symbols: 4,
                    patient: false,
                }),
            );
            one.signal(
                1,
                Some(SignalVerdict {
                    data_symbols: 4,
                    patient: false,
                }),
            );
            link.signal(
                1,
                Some(SignalVerdict {
                    data_symbols: 4,
                    patient: false,
                }),
            );
        }
    }
    assert!(all.len() > 1000);
    assert_eq!(all, into);
}

#[test]
fn the_control_is_chain_0s_alone() {
    // The same chain 0 with other chains of noise, of a full-scale square wave, or of chain
    // 0 itself: the acquisitions, the hold and the beats' periods and marks are the same.
    let base = scene(1, 30.0, &[SHORT, SHORT], 600, 800, -8.0, 4);
    let n = base[0].len();
    let noise: Vec<(i16, i16)> = (0..n)
        .map(|k| (((k * 37) % 61) as i16 - 30, ((k * 11) % 53) as i16 - 26))
        .collect();
    let rail: Vec<(i16, i16)> = (0..n)
        .map(|k| {
            let v = if k % 2 == 0 {
                ADC_FULL_SCALE - 1
            } else {
                -ADC_FULL_SCALE
            };
            (v as i16, v as i16)
        })
        .collect();
    let control = |log: &LinkLog| {
        let marks: Vec<(usize, Option<HandoffStart>, bool)> = log
            .beats
            .iter()
            .map(|(k, b)| match b {
                HandoffLinkBeat::Sample { first, .. } => (*k, *first, false),
                HandoffLinkBeat::End(_) => (*k, None, true),
            })
            .collect();
        (log.acquired.clone(), log.hold.clone(), marks)
    };
    let room = |k: usize| if k.is_multiple_of(5) { 1 } else { 8 };
    let alone = control(&run_link(&base, room, 4));
    assert!(!alone.0.is_empty());
    for other in [noise, rail, base[0].clone()] {
        let adc = vec![base[0].clone(), other.clone(), other];
        assert_eq!(control(&run_link(&adc, room, 4)), alone);
    }
}

/// Records every link beat a reader takes and passes it on.
struct Recorder<'a> {
    inner: &'a mut RxDataSchedule,
    beats: Vec<(usize, HandoffBeat, Vec<IQ>)>,
    ready: std::collections::BTreeSet<usize>,
    strobes: std::collections::BTreeMap<usize, (u8, Option<SignalVerdict>)>,
}

impl HandoffReader for Recorder<'_> {
    fn ready(&mut self, clock: usize) -> bool {
        let r = self.inner.ready(clock);
        if r {
            self.ready.insert(clock);
        }
        r
    }
    fn link_beat(&mut self, clock: usize, beat: &HandoffBeat, others: &[IQ]) {
        self.beats.push((clock, *beat, others.to_vec()));
        self.inner.link_beat(clock, beat, others);
    }
    fn verdict(&mut self, clock: usize) -> Option<(u8, Option<SignalVerdict>)> {
        let v = self.inner.verdict(clock);
        if let Some(v) = v {
            self.strobes.insert(clock, v);
        }
        v
    }
}

/// A reader answering as a recorded one did, cycle for cycle.
struct Replay {
    ready: std::collections::BTreeSet<usize>,
    strobes: std::collections::BTreeMap<usize, (u8, Option<SignalVerdict>)>,
}

impl HandoffReader for Replay {
    fn ready(&mut self, clock: usize) -> bool {
        self.ready.contains(&clock)
    }
    fn verdict(&mut self, clock: usize) -> Option<(u8, Option<SignalVerdict>)> {
        self.strobes.get(&clock).copied()
    }
}

/// The closed loop over a link (`run_handoff_link` with `RxDataSchedule::new_link` as its
/// reader, gate 3's reference): its cycles are `run_handoff`'s on chain 0 alone, and every
/// sample beat carries what `push_link` hands on for the other chains, beat for beat, given the
/// same room and the same verdicts.
#[test]
fn the_closed_loop_over_a_link_carries_push_links_samples() {
    let ratio = clock_ratio(FS, CARRIER);
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let pace = HandoffConfig::default();
    let t = HandoffTiming::default();
    let idle = |n: usize| usize::from(n % 5 == 4) + 2 * usize::from(n % 13 == 12);
    // The maps: T of 2, 2 and 4 (the data path takes T ≤ 6; docs/gates/rx_data.md).
    let maps: [&[usize]; 3] = [&[0, 1], &[0, 0, 1, 1], &[0, 1, 2, 3, 0, 1, 2, 3]];
    for (map, seed) in maps.into_iter().zip(71u64..) {
        let chains = map.len();
        let adc = scene(
            chains,
            18.0,
            &[(Rate::R12, 60), (Rate::R36, 200), (Rate::R6, 30)],
            400,
            300,
            12.0,
            seed,
        );
        let others: Vec<&[(i16, i16)]> = adc[1..].iter().map(Vec::as_slice).collect();
        let mut s = RxDataSchedule::new_link(
            RxOfdmConfig::default(),
            FixedOfdmConfig::default(),
            pace,
            ratio,
            DataTiming::default(),
            map,
        )
        .unwrap();
        let mut rec = Recorder {
            inner: &mut s,
            beats: Vec::new(),
            ready: Default::default(),
            strobes: Default::default(),
        };
        let run =
            run_handoff_link(&adc[0], &others, &cfg, &fx, &pace, &t, &idle, &mut rec).unwrap();
        let (beats, ready, strobes) = (rec.beats, rec.ready, rec.strobes);
        assert!(
            s.violations().is_empty(),
            "{chains} chains: {:?}",
            s.violations()
        );
        let decoded = s
            .events()
            .iter()
            .filter(|e| matches!(e.1, RxDataEvent::End(RxDataEnd::Decoded)))
            .count();
        assert_eq!(decoded, 3, "{chains} chains: every frame decoded");

        // Chain 0 alone, the reader answering as the link's did: the same cycles and beats.
        let mut one = Replay { ready, strobes };
        let alone = run_handoff(&adc[0], &cfg, &fx, &pace, &t, &idle, &mut one).unwrap();
        assert_eq!(
            alone.beats, run.beats,
            "{chains} chains: chain 0's beats and cycles"
        );
        assert_eq!(alone.hold, run.hold);
        let link: Vec<(usize, HandoffBeat)> = beats.iter().map(|b| (b.0, b.1)).collect();
        assert_eq!(link, run.beats);

        // push_link with the run's room and verdicts, free pace (the clocks set the pace).
        let free = HandoffConfig {
            rate: usize::MAX,
            ..pace
        };
        let mut m = RxHandoffFixed::new_link(cfg.clone(), fx, free, chains);
        let mut want: Vec<Vec<IQ>> = Vec::new();
        let mut v = 0;
        for n in 0..adc[0].len() {
            while let Some(st) = run.verdicts.get(v).filter(|st| st.before <= n) {
                m.signal(st.packet, st.verdict);
                v += 1;
            }
            let xs: Vec<(i16, i16)> = adc.iter().map(|c| c[n]).collect();
            for b in m.push_link(&xs, run.room[n]).beats {
                if let HandoffLinkBeat::Sample { z, .. } = b {
                    want.push(z);
                }
            }
        }
        let got: Vec<Vec<IQ>> = beats
            .iter()
            .filter_map(|(_, b, o)| match b {
                HandoffBeat::Sample { z, .. } => {
                    assert_eq!(o.len(), chains - 1);
                    Some(std::iter::once(*z).chain(o.iter().copied()).collect())
                }
                HandoffBeat::End(_) => {
                    assert!(o.is_empty());
                    None
                }
            })
            .collect();
        assert!(
            got.len() > 1000,
            "{chains} chains: {} sample beats",
            got.len()
        );
        assert_eq!(got.len(), want.len(), "{chains} chains: sample beats");
        for (k, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{chains} chains, sample beat {k}");
        }
    }
}

/// Frames decoded right (Decoded, every octet the PSDU's) by the closed loop over the first
/// `chains` chains of `trials` scenes of one 6 Mb/s frame of 60 octets at `snr_db`.
fn link_frames_right(chains: usize, snr_db: f64, trials: u64) -> (usize, usize) {
    let ratio = clock_ratio(FS, CARRIER);
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let pace = HandoffConfig::default();
    let t = HandoffTiming::default();
    let idle = |_: usize| 0;
    let (mut right, mut acquired) = (0, 0);
    for seed in 0..trials {
        let seed = 0x9e00 + seed;
        let adc = scene(8, snr_db, &[(Rate::R6, 60)], 500, 400, 10.0, seed);
        let mut rng = Rng::new(seed);
        let psdu: Vec<u8> = (0..60).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        let map: Vec<usize> = (0..chains).map(|c| c % 2).collect();
        let others: Vec<&[(i16, i16)]> = adc[1..chains].iter().map(Vec::as_slice).collect();
        let mut s = if chains == 1 {
            RxDataSchedule::new(
                RxOfdmConfig::default(),
                FixedOfdmConfig::default(),
                pace,
                ratio,
                DataTiming::default(),
            )
        } else {
            RxDataSchedule::new_link(
                RxOfdmConfig::default(),
                FixedOfdmConfig::default(),
                pace,
                ratio,
                DataTiming::default(),
                &map,
            )
        }
        .unwrap();
        let run = run_handoff_link(&adc[0], &others, &cfg, &fx, &pace, &t, &idle, &mut s).unwrap();
        acquired += usize::from(run.acquired.iter().any(Option::is_some));
        assert!(s.violations().is_empty());
        let octets: Vec<u8> = s
            .events()
            .iter()
            .filter_map(|e| match e.1 {
                RxDataEvent::Octet { octet, .. } => Some(octet),
                _ => None,
            })
            .collect();
        let decoded = s
            .events()
            .iter()
            .any(|e| matches!(e.1, RxDataEvent::End(RxDataEnd::Decoded)));
        right += usize::from(decoded && octets == psdu);
    }
    (right, acquired)
}

#[test]
#[ignore = "measurement: prints the closed loop's frames right over 1, 2, 4, 8 chains"]
fn measure_link_frames_right() {
    for snr in [-2.0, 0.0, 2.0, 4.0] {
        let r: Vec<(usize, usize)> = [1, 2, 4, 8]
            .iter()
            .map(|&n| link_frames_right(n, snr, 40))
            .collect();
        println!("snr {snr:5.1} dB: (right, acquired) of 40 over 1, 2, 4, 8 chains: {r:?}");
    }
}

/// The G0's gate 1, third clause: over a link the closed loop decodes at least what chain 0
/// alone does, and more where chain 0 alone fails (MRC's gain behind one acquisition). At
/// 0 dB: no fewer frames right with each doubling of the chains, at least 20 more of 40 on
/// four chains than on one, and from four chains on every frame chain 0 acquires is right
/// (the acquisition, chain 0's alone, is then the limit: Q12's cost, Q17).
#[test]
fn over_a_link_the_closed_loop_decodes_at_least_chain_0s_frames() {
    for snr in [0.0, 2.0] {
        let r: Vec<(usize, usize)> = [1, 2, 4, 8]
            .iter()
            .map(|&n| link_frames_right(n, snr, 40))
            .collect();
        for w in r.windows(2) {
            assert!(w[1].0 >= w[0].0, "{snr} dB: {r:?}");
        }
        assert!(
            r.iter().all(|x| x.1 == r[0].1),
            "{snr} dB: one acquisition for all: {r:?}"
        );
        assert_eq!(r[2].0, r[2].1, "{snr} dB, 4 chains: {r:?}");
        assert_eq!(r[3].0, r[3].1, "{snr} dB, 8 chains: {r:?}");
        if snr == 0.0 {
            assert!(r[2].0 >= r[0].0 + 20, "{snr} dB: {r:?}");
        }
    }
}

/// The search summed over `chains` chains (Q26, the founder 2026-12-21): θ and ρ of
/// `rxfront chains`' phase 1 at 2 and 4 chains (2's at 3, for the test only), θ² to the nearest 2^-10 at or above it and
/// ρ 1 dB as 1289/2^10.
fn summed(chains: usize) -> FixedRxConfig {
    FixedRxConfig {
        search_chains: chains,
        theta_num: if chains >= 4 { 50 } else { 126 },
        rho_num: 1289,
        ..FixedRxConfig::default()
    }
}

/// The events of detector A summed over the chains, from its definition: every sum taken anew
/// at every sample over the blocker's outputs, the run and the rise's waiver after an event
/// counted from them and ended by an acquisition (`acquired`, the front's own).
fn summed_events(
    adc: &[Vec<(i16, i16)>],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
    acquired: &[bool],
) -> Vec<usize> {
    let ys: Vec<Vec<IQ>> = adc.iter().map(|x| dc_block_fixed(x, cfg, fx)).collect();
    let ys = &ys[..fx.search_chains];
    let e = |v: IQ| i128::from(v.0 * v.0 + v.1 * v.1);
    let (mut run, mut waive_until, mut events) = (0, 0, Vec::new());
    for (n, &acquired) in acquired.iter().enumerate() {
        let (mut re, mut im, mut p1, mut p2) = (0i128, 0i128, 0i128, 0i128);
        let (mut short, mut long) = (0i128, 0i128);
        // Each chain's own reference; the summed search counts a chain below the greatest of them
        // twice for each of `level_shift` doublings that 2/3 of the greatest still holds.
        let refs: Vec<i128> = ys
            .iter()
            .map(|y| match n {
                0..80 => 0,
                _ => (n.saturating_sub(207)..=n - 80).map(|k| e(y[k])).sum(),
            })
            .collect();
        let top = refs.iter().copied().max().unwrap_or(0);
        for (y, &reference) in ys.iter().zip(&refs) {
            // 48 products of lag 16, the last with sample n; the rise's 64 samples, a gap of
            // 16 and 128 more, zeros before the first.
            let (mut cr, mut ci, mut a2, mut b2) = (0i128, 0i128, 0i128, 0i128);
            if n >= 16 + 47 {
                for k in n - 16 - 47..=n - 16 {
                    let (a, b) = (y[k], y[k + 16]);
                    cr += i128::from(a.0 * b.0 + a.1 * b.1);
                    ci += i128::from(a.1 * b.0 - a.0 * b.1);
                    a2 += e(a);
                    b2 += e(b);
                }
            }
            // A chain as clean as a tone counts once.
            let tone = a2 * b2 > 0 && 2 * (cr * cr + ci * ci) >= a2 * b2;
            let mut w = 1i128;
            for _ in 0..if tone { 0 } else { fx.level_shift } {
                w *= if 2 * top >= 3 * w * reference { 2 } else { 1 };
            }
            re += w * cr;
            im += w * ci;
            p1 += w * a2;
            p2 += w * b2;
            short += w * (n.saturating_sub(63)..=n).map(|k| e(y[k])).sum::<i128>();
            long += w * reference;
        }
        let fire =
            p1 > 0 && p2 > 0 && (re * re + im * im) * 1024 >= i128::from(fx.theta_num) * p1 * p2;
        let rise = short * 128 * 1024 >= i128::from(fx.rho_num) * long * 64;
        run = if fire && (rise || n < waive_until) {
            run + 1
        } else {
            0
        };
        if run == cfg.run {
            events.push(n);
            run = 0;
            if rise || !fx.waiver_needs_rise {
                waive_until = n + RISE_WAIVER;
            }
        }
        if acquired {
            run = 0;
            waive_until = 0;
        }
    }
    events
}

/// The front's events with detector B off, and the samples at which it acquired.
fn front_events(
    adc: &[Vec<(i16, i16)>],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
) -> (Vec<usize>, Vec<bool>) {
    let mut front = RxFrontFixed::new(cfg.clone(), *fx);
    front.set_search_b(false);
    let (mut events, mut acquired) = (Vec::new(), Vec::new());
    for n in 0..adc[0].len() {
        let rest: Vec<(i16, i16)> = adc[1..].iter().map(|c| c[n]).collect();
        let (a, t) = front.push_link_traced(adc[0][n], &rest);
        acquired.push(a.is_some());
        if t.event {
            events.push(n);
        }
    }
    (events, acquired)
}

#[test]
fn the_summed_searchs_events_are_its_definitions() {
    let cfg = RxConfig::new(FS);
    let (mut found, mut moved, mut acquisitions) = (0, 0, 0);
    for seed in 0..24 {
        let snr = [-6.0, -3.0, 0.0, 6.0][seed as usize % 4];
        let frames = [(Rate::R6, 30), (Rate::R6, 20)];
        let adc = scene(4, snr, &frames, 500, 300, 8.0, 0xa100 + seed);
        let mut of = |fx: &FixedRxConfig| {
            let (events, acquired) = front_events(&adc, &cfg, fx);
            assert_eq!(
                events,
                summed_events(&adc, &cfg, fx, &acquired),
                "seed {seed} {fx:?}"
            );
            acquisitions += acquired.iter().filter(|a| **a).count();
            events
        };
        let one = of(&FixedRxConfig::default());
        let (two, three, four) = (of(&summed(2)), of(&summed(3)), of(&summed(4)));
        found += usize::from(!four.is_empty());
        moved += usize::from(four != one && four != two && three != two);
    }
    assert!(
        found >= 18 && moved >= 12 && acquisitions >= 40,
        "found {found}, moved {moved}, acquired {acquisitions}"
    );
}

/// The search summed over `chains` chains brought to one level by at most 2^`shift`.
fn levelled(chains: usize, shift: u32) -> FixedRxConfig {
    FixedRxConfig {
        level_shift: shift,
        ..summed(chains)
    }
}

/// `adc` with chain `c`'s samples `gain` times as large.
fn scaled(mut adc: Vec<Vec<(i16, i16)>>, c: usize, gain: f64) -> Vec<Vec<(i16, i16)>> {
    for v in &mut adc[c] {
        let of = |x: i16| (gain * f64::from(x)).round().clamp(-2048.0, 2047.0) as i16;
        *v = (of(v.0), of(v.1));
    }
    adc
}

/// The search over chains brought to one level follows its definition, for each bound and any
/// chain the quiet one, and differs from the plain sum.
#[test]
fn the_levelled_searchs_events_are_its_definitions() {
    let cfg = RxConfig::new(FS);
    let mut moved = [0; 3];
    for seed in 0..24 {
        let snr = [-6.0, -3.0, 0.0, 6.0][seed as usize % 4];
        let frames = [(Rate::R6, 30), (Rate::R6, 20)];
        let gain = [0.5, 0.35, 0.2, 0.7][seed as usize / 4 % 4];
        let adc = scene(4, snr, &frames, 500, 300, 8.0, 0xb400 + seed);
        let adc = scaled(adc, seed as usize % 3, gain);
        let of = |fx: &FixedRxConfig| {
            let (events, acquired) = front_events(&adc, &cfg, fx);
            assert_eq!(
                events,
                summed_events(&adc, &cfg, fx, &acquired),
                "seed {seed} {fx:?}"
            );
            events
        };
        for (chains, moved) in [2, 3, 4].into_iter().zip(&mut moved) {
            let plain = of(&levelled(chains, 0));
            *moved += [1, 2, 5]
                .iter()
                .filter(|&&k| of(&levelled(chains, k)) != plain)
                .count();
        }
    }
    assert!(moved.iter().all(|&m| m >= 24), "{moved:?}");
}

/// With 7 dB more noise on one of two chains, its packet the same, more packets at a low SNR are
/// found with the chains brought to one level, and none is lost on chains alike. Chain 0's packet
/// is the stronger one: its noise hides the other's.
#[test]
fn a_noisy_chain_hides_fewer_packets_from_the_levelled_search() {
    let cfg = RxConfig::new(FS);
    let found = |shift: u32, noisy: Option<usize>| -> usize {
        let of = |seed: u64| {
            let mut adc = scene(2, 1.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xb500 + seed);
            let clean = scene(2, 40.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xb500 + seed);
            let place = first(&cfg, summed(2), &clean).unwrap();
            if let Some(c) = noisy {
                // Noise of twice the amplitude it has: 7 dB more in all.
                let mut rng = Rng::new(seed);
                let s = 2.0 * f64::from(ADC_FULL_SCALE) * 10f64.powf(-13.0 / 20.0) / 2f64.sqrt();
                for v in &mut adc[c] {
                    let mut at = |x: i16| (f64::from(x) + s * rng.gaussian()).round() as i16;
                    *v = (at(v.0), at(v.1));
                }
            }
            let fx = FixedRxConfig {
                level_shift: shift,
                ..steady(MasterBy::MetricRisen, 256)
            };
            usize::from(first(&cfg, fx, &adc).is_some_and(|f| f.abs_diff(place) <= 4))
        };
        (0..64).map(of).sum()
    };
    let gain = [0, 1].map(|c| (found(0, Some(c)), found(2, Some(c))));
    assert!(gain[0].1 >= gain[0].0 + 24, "{gain:?}");
    assert!(gain[1].1 >= 56, "{gain:?}");
    assert_eq!([found(0, None), found(2, None)], [64, 64]);
}

/// A tone of an eighth of the power stays in the search and would fire by itself once lifted: a
/// chain as clean as a tone is not, from the tone's first samples on. As many events on noise as
/// without the levelling, by any bound and for a tone of 4 steps too, and the packets on the
/// other chain are found, the tone there from the start or from 400 samples before them.
#[test]
fn a_tone_is_not_lifted() {
    let cfg = RxConfig::new(FS);
    let of = |shift: u32| FixedRxConfig {
        level_shift: shift,
        ..steady(MasterBy::MetricRisen, 256)
    };
    for tone_on in [0, 1] {
        let mut rng = Rng::new(0xb700);
        let mut adc = vec![vec![(0i16, 0i16); 30_000]; 2];
        for v in &mut adc[1 - tone_on] {
            let mut at = || (70.7 * rng.gaussian()).round() as i16;
            *v = (at(), at());
        }
        for tone in [4.0, 37.0] {
            let adc = with_tone(adc.clone(), tone_on, tone, 0..30_000, &mut rng);
            let events = |shift| front_events(&adc, &cfg, &of(shift)).0.len();
            for shift in [2, 8] {
                let (lifted, plain) = (events(shift), events(0));
                assert!(lifted <= plain + 10, "{tone} {shift}: {lifted} {plain}");
            }
        }

        // Noise of 163 steps rms under the packet.
        let found = |seed: u64, from: usize| {
            let mut adc = scene(2, 10.0, &[(Rate::R6, 30)], 1500, 300, 8.0, 0xb800 + seed);
            let mut alone = RxFrontFixed::new(cfg.clone(), summed(1));
            let place = adc[1 - tone_on].iter().find_map(|&x| alone.push(x));
            let place = place.unwrap().fft_start;
            let end = adc[0].len();
            adc[tone_on].fill((0, 0));
            let mut rng = Rng::new(seed);
            let adc = with_tone(adc, tone_on, 0.0, 0..from, &mut rng);
            let adc = with_tone(adc, tone_on, 68.0, from..end, &mut rng);
            let got = first(&cfg, of(2), &adc);
            usize::from(got.is_some_and(|f| f.abs_diff(place) <= 4))
        };
        for from in [0, 1100] {
            let found: usize = (0..16).map(|seed| found(seed, from)).sum();
            assert!(
                found >= 15,
                "{found} with the tone on {tone_on} from {from}"
            );
        }
    }
}

/// The level is that of the chains that search: neither a chain out of the search for its loud
/// tone nor one that only the master is chosen from sets it.
#[test]
fn only_searching_chains_set_the_level() {
    let cfg = RxConfig::new(FS);
    let (mut out, mut beyond) = (0, 0);
    for seed in 0..8 {
        let lead = 3000;
        let adc = scene(4, 0.0, &[(Rate::R6, 30)], lead, 300, 8.0, 0xb900 + seed);
        let adc = scaled(adc, seed as usize % 2, 0.5);
        let late = |events: Vec<usize>| -> Vec<usize> {
            events.into_iter().filter(|&n| n >= lead - 500).collect()
        };

        let fx = FixedRxConfig {
            level_shift: 2,
            steady_out: 256,
            ..summed(3)
        };
        let end = adc[0].len();
        let toned = with_tone(adc[..3].to_vec(), 2, 1000.0, 0..end, &mut Rng::new(seed));
        let (events, acquired) = front_events(&toned, &cfg, &fx);
        // The two chains left, by the thresholds of a search with a chain out.
        let left = FixedRxConfig {
            theta_num: fx.theta_num_out,
            rho_num: fx.rho_num_out,
            ..levelled(2, 2)
        };
        let events = late(events);
        assert_eq!(
            events,
            late(summed_events(&toned, &cfg, &left, &acquired)),
            "seed {seed}"
        );
        out += events.len();

        let adc = scaled(adc, 3, 2.0);
        let fx = FixedRxConfig {
            master_chains: 4,
            ..levelled(2, 2)
        };
        let (events, acquired) = front_events(&adc, &cfg, &fx);
        assert_eq!(
            events,
            summed_events(&adc, &cfg, &fx, &acquired),
            "seed {seed}"
        );
        beyond += events.len();
    }
    assert!(out >= 40 && beyond >= 40, "{out} {beyond}");
}

/// The master is chosen from the chains as they are: with θ and ρ at 0 the events do not hang on
/// the level, and every sample's values are those of the front without it, a chain a little
/// under the other lifted over it or not.
#[test]
fn the_level_does_not_choose_the_master() {
    let cfg = RxConfig::new(FS);
    use MasterBy::{Correlation, Metric, MetricRisen, Power};
    for by in [Power, Correlation, Metric, MetricRisen] {
        for quiet in [0, 1] {
            let adc = scene(2, 6.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xba00);
            let adc = scaled(adc, quiet, 0.7);
            let fx = |shift: u32| FixedRxConfig {
                theta_num: 0,
                rho_num: 0,
                level_shift: shift,
                ..steady(by, 0)
            };
            let [mut a, mut b] = [0, 2].map(|k| RxFrontFixed::new(cfg.clone(), fx(k)));
            for n in 0..adc[0].len() {
                let rest = [adc[1][n]];
                let one = a.push_link_traced(adc[0][n], &rest);
                let two = b.push_link_traced(adc[0][n], &rest);
                assert_eq!(format!("{one:?}"), format!("{two:?}"), "{by:?} {quiet} {n}");
            }
        }
    }
}

/// A steady tone 10 dB over the noise (R0-08c, open question 4). As shipped, an event renews
/// the rise's waiver and the tone keeps the front searching for ever; with the waiver opened
/// only by an event with a rise the idle front falls silent, and a packet 20 dB over the noise
/// is still found within 2 samples of where the shipped front finds it. Both follow the definition.
#[test]
fn a_tone_does_not_keep_the_search_open_when_the_waiver_needs_a_rise() {
    let cfg = RxConfig::new(FS);
    let shipped = FixedRxConfig::default();
    let needs_rise = FixedRxConfig {
        waiver_needs_rise: true,
        ..shipped
    };
    let lead = 3000;
    for seed in 0..6u64 {
        let clean = scene(1, 20.0, &[(Rate::R6, 30)], lead, 300, 8.0, 0xa900 + seed);
        // The packet is at -12 dBFS, the noise at -32, the tone at -22.
        let a = f64::from(ADC_FULL_SCALE) * 10f64.powf(-22.0 / 20.0);
        let hz = [0.9e6, -3.3e6, 6.1e6][seed as usize % 3];
        let adc: Vec<(i16, i16)> = clean[0]
            .iter()
            .enumerate()
            .map(|(n, v)| {
                let (sin, cos) = (std::f64::consts::TAU * hz / FS * n as f64).sin_cos();
                let of = |v: i16, t: f64| (f64::from(v) + a * t).round() as i16;
                (of(v.0, cos), of(v.1, sin))
            })
            .collect();
        let adc = [adc];
        let run = |fx: &FixedRxConfig| {
            let (events, acquired) = front_events(&adc, &cfg, fx);
            assert_eq!(
                events,
                summed_events(&adc, &cfg, fx, &acquired),
                "seed {seed}"
            );
            let idle = events.iter().filter(|n| (1000..lead).contains(*n)).count();
            (idle, acquired.iter().position(|a| *a).unwrap())
        };
        let (busy, at) = run(&shipped);
        assert_eq!(busy, (lead - 1000) / 8, "seed {seed}");
        let (idle, found) = run(&needs_rise);
        assert_eq!(idle, 0, "seed {seed}");
        // The last events before the long symbols differ, and with them the provisional CFO.
        assert!(found.abs_diff(at) <= 2, "seed {seed}: {found} {at}");
        assert!((lead + 300..lead + 480).contains(&at), "seed {seed}: {at}");
    }
}

/// A search over more chains than are there does nothing: their θ on fewer chains would fire
/// on noise.
#[test]
fn a_search_over_missing_chains_does_not_run() {
    let cfg = RxConfig::new(FS);
    let pace = HandoffConfig::default();
    let adc = scene(4, 20.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xa400);
    let (events, acquired) = front_events(&adc[..3], &cfg, &summed(4));
    assert!(events.is_empty() && acquired.iter().all(|a| !a));
    let mut rx = RxHandoffFixed::new_link(cfg.clone(), summed(4), pace, 3);
    for n in 0..adc[0].len() {
        let x: Vec<(i16, i16)> = adc[..3].iter().map(|c| c[n]).collect();
        assert_eq!(rx.push_link(&x, 1).acquired, None);
    }
    let others: Vec<&[(i16, i16)]> = adc[1..3].iter().map(Vec::as_slice).collect();
    let mut none = Replay {
        ready: Default::default(),
        strobes: Default::default(),
    };
    let t = HandoffTiming::default();
    assert!(run_handoff_link(
        &adc[0],
        &others,
        &cfg,
        &summed(4),
        &pace,
        &t,
        &|_| 0,
        &mut none
    )
    .is_err());
    assert!(!front_events(&adc, &cfg, &summed(4)).0.is_empty());
}

#[test]
fn a_search_over_copies_of_one_chain_is_that_chains() {
    let cfg = RxConfig::new(FS);
    let one = FixedRxConfig::default();
    for seed in 0..6 {
        let adc = scene(
            1,
            3.0,
            &[(Rate::R12, 60), (Rate::R6, 30)],
            400,
            300,
            8.0,
            0xa200 + seed,
        );
        let mut alone = RxFrontFixed::new(cfg.clone(), one);
        let mut links: Vec<RxFrontFixed> = [2, 3, 4]
            .iter()
            .map(|&search_chains| {
                RxFrontFixed::new(
                    cfg.clone(),
                    FixedRxConfig {
                        search_chains,
                        master_chains: search_chains,
                        ..one
                    },
                )
            })
            .collect();
        let mut acquired = 0;
        for &x in &adc[0] {
            let want = alone.push_traced(x);
            acquired += usize::from(want.0.is_some());
            for l in &mut links {
                assert_eq!(l.push_link_traced(x, &[x; 7]), want);
            }
        }
        assert!(acquired >= 1);
    }
}

/// The cycle model and `push_link` search alike, and with detector B out of the way (its
/// threshold at the register's top) the summed search finds frames that chain 0's misses.
#[test]
fn both_hand_offs_take_the_summed_search() {
    let cfg = RxConfig::new(FS);
    let pace = HandoffConfig::default();
    let t = HandoffTiming::default();
    let mut found = [0usize; 2];
    for seed in 0..12 {
        let adc = scene(4, -2.0, &[(Rate::R6, 60)], 500, 400, 10.0, 0xa300 + seed);
        let others: Vec<&[(i16, i16)]> = adc[1..].iter().map(Vec::as_slice).collect();
        for (i, fx) in [FixedRxConfig::default(), summed(4)]
            .into_iter()
            .enumerate()
        {
            let fx = FixedRxConfig {
                theta_b_num: 1023,
                ..fx
            };
            let mut rx = RxHandoffFixed::new_link(cfg.clone(), fx, pace, 4);
            let want: Vec<Option<FixedAcquisition>> = (0..adc[0].len())
                .map(|n| {
                    let x: Vec<(i16, i16)> = adc.iter().map(|c| c[n]).collect();
                    rx.push_link(&x, 1).acquired
                })
                .collect();
            let mut none = Replay {
                ready: Default::default(),
                strobes: Default::default(),
            };
            let run = run_handoff_link(&adc[0], &others, &cfg, &fx, &pace, &t, &|_| 0, &mut none)
                .unwrap();
            assert_eq!(run.acquired, want, "seed {seed}");
            found[i] += usize::from(want.iter().any(Option::is_some));
        }
    }
    assert!(found[1] >= 9 && found[0] <= 4, "{found:?}");
}

/// A front that chooses its master is the front of the scene with that chain in chain 0's
/// place: one chain hears the frames and the others noise 20 dB down, so the choice is known;
/// the search sums all four, which no order of the chains changes (detector B, chain 0's own,
/// off).
#[test]
fn the_chosen_master_is_chain_0_of_the_reordered_scene() {
    let cfg = RxConfig::new(FS);
    let mut acquisitions = 0;
    for seed in 0..12u64 {
        let frames = [(Rate::R6, 30), (Rate::R12, 40)];
        let mut adc = scene(4, 6.0, &frames, 500, 300, 8.0, 0xa500 + seed);
        let mut rng = Rng::new(seed);
        for c in &mut adc[1..] {
            for v in c.iter_mut() {
                *v = (
                    (rng.gaussian() * 20.0) as i16,
                    (rng.gaussian() * 20.0) as i16,
                );
            }
        }
        for heard in 0..4 {
            let mut moved = adc.clone();
            moved.swap(0, heard);
            let choice = FixedRxConfig {
                master_chains: 4,
                ..summed(4)
            };
            let mut fixed = RxFrontFixed::new(cfg.clone(), summed(4));
            let mut choosing = RxFrontFixed::new(cfg.clone(), choice);
            for f in [&mut fixed, &mut choosing] {
                f.set_search_b(false);
            }
            for n in 0..adc[0].len() {
                let of = |a: &[Vec<(i16, i16)>]| [a[1][n], a[2][n], a[3][n]];
                let want = fixed.push_link(adc[0][n], &of(&adc));
                let got = choosing.push_link(moved[0][n], &of(&moved));
                assert_eq!(got, want, "seed {seed} chain {heard}");
                acquisitions += usize::from(want.is_some());
            }
        }
    }
    assert!(acquisitions >= 80, "{acquisitions}");
}

/// The master stays once the search has a candidate: a louder periodic burst that starts on
/// chain 1 at the end of chain 0's long symbols makes an event, and chain 0's packet is still taken
/// from chain 0.
#[test]
fn a_louder_chain_does_not_take_over_a_candidate() {
    let cfg = RxConfig::new(FS);
    for seed in 0..8u64 {
        let mut adc = scene(2, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xa600 + seed);
        let mut rng = Rng::new(seed);
        for (n, v) in adc[1].iter_mut().enumerate() {
            let a = f64::from(u8::from(n >= 500 + 320)) * 1800.0;
            let th = std::f64::consts::TAU * (3 * n) as f64 / 16.0;
            *v = (
                (a * th.cos() + rng.gaussian() * 20.0) as i16,
                (a * th.sin() + rng.gaussian() * 20.0) as i16,
            );
        }
        let first = |master_chains| {
            let mut front = RxFrontFixed::new(
                cfg.clone(),
                FixedRxConfig {
                    master_chains,
                    ..summed(2)
                },
            );
            front.set_search_b(false);
            let mut late_event = false;
            let acquired = (0..adc[0].len()).find_map(|n| {
                let (a, t) = front.push_link_traced(adc[0][n], &[adc[1][n]]);
                late_event |= t.event && n >= 820;
                a
            });
            (acquired.unwrap(), late_event)
        };
        let (want, late_event) = first(1);
        assert!(late_event, "seed {seed}: no event under the candidate");
        assert!(
            (680..=700).contains(&want.fft_start),
            "seed {seed}: {want:?}"
        );
        assert_eq!(first(2).0, want, "seed {seed}");
    }
}

/// The hand-off behind a chosen master: with one chain hearing the frames, a link that chooses
/// hands on what the link with that chain in chain 0's place does, sample for sample with the
/// two chains exchanged; the cycle model acquires as it does. A chain beyond `master_chains`
/// is not chosen.
#[test]
fn both_hand_offs_follow_the_chosen_master() {
    let cfg = RxConfig::new(FS);
    let pace = HandoffConfig::default();
    let t = HandoffTiming::default();
    let choice = FixedRxConfig {
        master_chains: 2,
        theta_b_num: 1023,
        ..summed(4)
    };
    let fixed = FixedRxConfig {
        master_chains: 1,
        ..choice
    };
    let (mut acquisitions, mut samples) = (0, 0);
    for seed in 0..8u64 {
        let mut adc = scene(4, 6.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xa700 + seed);
        let mut rng = Rng::new(seed);
        for c in &mut adc[1..] {
            for v in c.iter_mut() {
                *v = (
                    (rng.gaussian() * 20.0) as i16,
                    (rng.gaussian() * 20.0) as i16,
                );
            }
        }
        let run = |adc: &[Vec<(i16, i16)>], fx: FixedRxConfig| -> Vec<_> {
            let mut rx = RxHandoffFixed::new_link(cfg.clone(), fx, pace, 4);
            (0..adc[0].len())
                .map(|n| {
                    let x: Vec<(i16, i16)> = adc.iter().map(|c| c[n]).collect();
                    rx.push_link(&x, 2)
                })
                .collect()
        };
        let want = run(&adc, fixed);
        for heard in [0, 1, 2] {
            let mut moved = adc.clone();
            moved.swap(0, heard);
            let got = run(&moved, choice);
            if heard == 2 {
                assert!(got.iter().all(|s| s.acquired.is_none()), "seed {seed}");
                continue;
            }
            for (g, w) in got.iter().zip(&want) {
                let mut g = g.clone();
                for b in &mut g.beats {
                    if let HandoffLinkBeat::Sample { z, .. } = b {
                        z.swap(0, heard);
                        samples += 1;
                    }
                }
                assert_eq!(&g, w, "seed {seed} chain {heard}");
                acquisitions += usize::from(w.acquired.is_some());
            }
            let others: Vec<&[(i16, i16)]> = moved[1..].iter().map(Vec::as_slice).collect();
            let mut none = Replay {
                ready: Default::default(),
                strobes: Default::default(),
            };
            let cycles = run_handoff_link(
                &moved[0],
                &others,
                &cfg,
                &choice,
                &pace,
                &t,
                &|_| 0,
                &mut none,
            )
            .unwrap();
            let steps: Vec<_> = got.iter().map(|s| s.acquired).collect();
            assert_eq!(cycles.acquired, steps, "seed {seed} chain {heard}");
        }
    }
    assert!(
        acquisitions >= 14 && samples > 0,
        "{acquisitions} {samples}"
    );
}

/// The master is chosen from `master_chains` chains whatever the search sums: chain 0 searches
/// alone and hears the frame, chain 2 hears the same twice as loud.
#[test]
fn the_choice_does_not_depend_on_the_chains_searched() {
    let cfg = RxConfig::new(FS);
    for seed in 0..8u64 {
        let mut adc = scene(3, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xa800 + seed);
        adc[2] = adc[0].clone();
        adc[0] = adc[2].iter().map(|v| (v.0 / 2, v.1 / 2)).collect();
        adc[1] = vec![(0, 0); adc[0].len()];
        // The rotated samples' power over the long symbols.
        let power = |master_chains| -> i64 {
            let fx = FixedRxConfig {
                master_chains,
                ..FixedRxConfig::default()
            };
            let mut front = RxFrontFixed::new(cfg.clone(), fx);
            (0..820)
                .map(|n| front.push_link_traced(adc[0][n], &[adc[1][n], adc[2][n]]).1)
                .skip(692)
                .map(|t| t.z.0 * t.z.0 + t.z.1 * t.z.1)
                .sum()
        };
        let (one, two, three) = (power(1), power(2), power(3));
        assert_eq!(two, one, "seed {seed}");
        assert!(
            three > 3 * one && three < 5 * one,
            "seed {seed}: {three} {one}"
        );
    }
}

/// What each rule for the master (`FixedRxConfig::master_by`) goes by, chain 0 searching alone
/// and hearing the frame at 10 dB. Chain 1 hears it at half the amplitude under loud noise
/// (louder, its signal weaker), or at twice the amplitude under louder noise (its signal
/// stronger, its SNR worse), or at half the amplitude without the noise (the quieter, its
/// SNR better).
#[test]
fn each_rule_for_the_master_goes_by_its_own_measure() {
    let cfg = RxConfig::new(FS);
    let mut right = [[0; 4]; 3];
    for seed in 0..16u64 {
        let clean = scene(1, 30.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xa900 + seed).remove(0);
        let mut rng = Rng::new(seed);
        // The frame's RMS amplitude, from its short symbols.
        let p = |x: &[(i16, i16)]| -> f64 {
            let e = |v: &(i16, i16)| f64::from(v.0).powi(2) + f64::from(v.1).powi(2);
            x.iter().map(e).sum::<f64>() / x.len() as f64
        };
        let rms = p(&clean[520..640]).sqrt();
        let mut heard = |gain: f64, noise: f64| -> Vec<(i16, i16)> {
            let s = noise * rms / 2f64.sqrt();
            let mut at = |v: i16| (f64::from(v) * gain + s * rng.gaussian()).clamp(-2048.0, 2047.0);
            clean
                .iter()
                .map(|v| (at(v.0) as i16, at(v.1) as i16))
                .collect()
        };
        let own = heard(0.5, 0.15);
        let cases = [
            (heard(0.25, 0.75), [1, 0, 0, 0]),
            (heard(1.0, 0.7), [1, 1, 0, 0]),
            (heard(0.25, 0.0), [0, 0, 1, 1]),
        ];
        for (i, (other, want)) in cases.iter().enumerate() {
            let rules = [
                MasterBy::Power,
                MasterBy::Correlation,
                MasterBy::Metric,
                MasterBy::MetricRisen,
            ];
            for (by, &want) in rules.into_iter().zip(want) {
                let fx = FixedRxConfig {
                    master_chains: 2,
                    master_by: by,
                    ..FixedRxConfig::default()
                };
                let mut front = RxFrontFixed::new(cfg.clone(), fx);
                let mut z = 0.0;
                for n in 0..820 {
                    let t = front.push_link_traced(own[n], &[other[n]]).1;
                    if n >= 692 {
                        z += (t.z.0 * t.z.0 + t.z.1 * t.z.1) as f64;
                    }
                }
                // The rotated samples' power is the master's; a rotation keeps it, the word
                // has one bit less than the ADC's in the 13-bit one. The two
                // chains' powers differ by more than 1.7.
                let (a, b) = (p(&own[692..820]), p(&other[692..820]));
                assert!(a / b > 1.7 || b / a > 1.7, "seed {seed} case {i}: {a} {b}");
                let scale = f64::from(1u32 << 1).powi(2);
                let is = |q: f64| (z / 128.0 * scale / q).ln().abs();
                let got = usize::from(is(b) < is(a));
                right[i][by as usize] += usize::from(got == want);
            }
        }
    }
    // The rules look at 48 or 64 noisy samples: now and then the other chain is ahead.
    assert!(
        right.iter().flatten().all(|&n| n >= 13),
        "right choices of 16, by case and rule: {right:?}"
    );
}

/// A chain that gives nothing (its ADC all zeros) is no master under any rule, whichever of the
/// two it is: the summed search fires on the other one, and that one is taken.
#[test]
fn a_dead_chain_is_never_the_master() {
    let cfg = RxConfig::new(FS);
    for by in [
        MasterBy::Power,
        MasterBy::Correlation,
        MasterBy::Metric,
        MasterBy::MetricRisen,
    ] {
        for dead in [0, 1] {
            let mut found = 0;
            for seed in 0..16u64 {
                let mut adc = scene(2, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xaa00 + seed);
                adc[dead].fill((0, 0));
                let fx = FixedRxConfig {
                    master_chains: 2,
                    master_by: by,
                    ..summed(2)
                };
                let mut front = RxFrontFixed::new(cfg.clone(), fx);
                found += (0..adc[0].len())
                    .filter(|&n| front.push_link(adc[0][n], &[adc[1][n]]).is_some())
                    .count();
            }
            assert_eq!(found, 16, "{by:?}, chain {dead} dead");
        }
    }
}

/// `master_rebuild`: chain 0 under loud noise finds the event, and chain 1, a twentieth of its
/// level and clean, hears nothing before sample 620, so that the metric makes it the master late in
/// the short symbols. The correlator's windows over the change hold chain 0's loud samples
/// without the rebuild and chain 1's own with it.
#[test]
fn a_rebuilt_history_is_the_new_masters() {
    let cfg = RxConfig::new(FS);
    let mut found = [0; 2];
    for seed in 0..64u64 {
        let clean = scene(1, 25.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xab00 + seed).remove(0);
        let loud = scene(1, 1.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xab00 + seed).remove(0);
        let mut quiet: Vec<_> = clean.iter().map(|v| (v.0 / 20, v.1 / 20)).collect();
        quiet[..620].fill((0, 0));
        let place = {
            let mut front = RxFrontFixed::new(cfg.clone(), FixedRxConfig::default());
            clean.iter().find_map(|&x| front.push(x)).unwrap().fft_start
        };
        for (found, master_rebuild) in found.iter_mut().zip([false, true]) {
            let fx = FixedRxConfig {
                master_chains: 2,
                master_by: MasterBy::Metric,
                master_rebuild,
                ..summed(2)
            };
            let mut front = RxFrontFixed::new(cfg.clone(), fx);
            let a = (0..loud.len()).find_map(|n| front.push_link(loud[n], &[quiet[n]]));
            *found += usize::from(a.is_some_and(|a| a.fft_start.abs_diff(place) <= 2));
        }
    }
    assert!(found[0] < 48 && found[1] >= 62, "{found:?}");
}

/// A chain that hears no packet but a constant tone, well under the other chain's level, does not
/// hide the packet where the metric asks for a risen level: the tone was there before. The frame
/// is found at its place. To the metric the tone is the cleanest signal of all. (A tone near the
/// packet's level or above it is not stood: the search has a candidate before the packet comes.)
#[test]
fn a_quiet_tone_does_not_hide_the_packet_by_the_rise() {
    let cfg = RxConfig::new(FS);
    let found = |by: MasterBy, tone: f64, deaf: usize| -> usize {
        let of = |seed: u64| {
            let mut adc = scene(2, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xad00 + seed);
            // Where a front with the other chain alone finds the frame.
            let mut alone = RxFrontFixed::new(cfg.clone(), summed(1));
            let place = adc[1 - deaf].iter().find_map(|&x| alone.push(x));
            let place = place.unwrap().fft_start;
            let mut rng = Rng::new(seed);
            for (n, v) in adc[deaf].iter_mut().enumerate() {
                let (sin, cos) = (std::f64::consts::TAU * 9.0 / 64.0 * n as f64).sin_cos();
                let mut at = |t: f64| (tone * t + 0.6 * rng.gaussian()).round() as i16;
                *v = (at(cos), at(sin));
            }
            let fx = FixedRxConfig {
                master_chains: 2,
                master_by: by,
                ..summed(2)
            };
            let mut front = RxFrontFixed::new(cfg.clone(), fx);
            let a = (0..adc[0].len()).find_map(|n| front.push_link(adc[0][n], &[adc[1][n]]));
            usize::from(a.is_some_and(|a| a.fft_start.abs_diff(place) <= 2))
        };
        (0..16).map(of).sum()
    };
    for deaf in [0, 1] {
        for tone in [4.0, 40.0] {
            assert_eq!(
                found(MasterBy::MetricRisen, tone, deaf),
                16,
                "tone {tone}, chain {deaf}"
            );
        }
    }
    assert!(found(MasterBy::Metric, 4.0, 0) < 4);
}

/// `adc` with chain `c` hearing nothing but a tone of `level` steps on subcarrier 9 and 0.6 steps
/// of noise, in the samples `at`.
fn with_tone(
    mut adc: Vec<Vec<(i16, i16)>>,
    c: usize,
    level: f64,
    at: std::ops::Range<usize>,
    rng: &mut Rng,
) -> Vec<Vec<(i16, i16)>> {
    for n in at {
        let (sin, cos) = (std::f64::consts::TAU * 9.0 / 64.0 * n as f64).sin_cos();
        let mut v = |t: f64| (level * t + 0.6 * rng.gaussian()).round() as i16;
        adc[c][n] = (v(cos), v(sin));
    }
    adc
}

/// Two searching chains, the master by `by` of both, a chain with a steady tone out after 256
/// samples (`steady_out`) or never (0).
fn steady(by: MasterBy, steady_out: usize) -> FixedRxConfig {
    FixedRxConfig {
        master_chains: 2,
        master_by: by,
        master_rebuild: true,
        steady_out,
        ..summed(2)
    }
}

/// The first acquisition of a front over two chains.
fn first(cfg: &RxConfig, fx: FixedRxConfig, adc: &[Vec<(i16, i16)>]) -> Option<usize> {
    let mut front = RxFrontFixed::new(cfg.clone(), fx);
    (0..adc[0].len())
        .find_map(|n| front.push_link(adc[0][n], &[adc[1][n]]))
        .map(|a| a.fft_start)
}

/// A chain that hears no packet but a constant tone near the packet's level or twice it does not
/// hide the packet once it leaves the search: the frame is found at its place, by the metric as
/// by the metric among the risen; with no chain leaving these tones hide it. A quiet tone's chain
/// stays, and the metric among the risen finds the frame.
#[test]
fn a_chain_with_a_steady_tone_leaves_the_search() {
    let cfg = RxConfig::new(FS);
    let found = |by: MasterBy, out: usize, tone: f64, deaf: usize| -> usize {
        let of = |seed: u64| {
            let adc = scene(2, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xae00 + seed);
            let mut alone = RxFrontFixed::new(cfg.clone(), summed(1));
            let place = adc[1 - deaf].iter().find_map(|&x| alone.push(x));
            let place = place.unwrap().fft_start;
            let end = adc[0].len();
            let adc = with_tone(adc, deaf, tone, 0..end, &mut Rng::new(seed));
            let got = first(&cfg, steady(by, out), &adc);
            usize::from(got.is_some_and(|f| f.abs_diff(place) <= 2))
        };
        (0..16).map(of).sum()
    };
    let mut hidden = 0;
    for deaf in [0, 1] {
        for tone in [4.0, 40.0, 200.0, 400.0, 1100.0] {
            for by in [MasterBy::Metric, MasterBy::MetricRisen] {
                // A quiet tone's chain stays, and the metric alone takes it.
                if tone < 100.0 && by == MasterBy::Metric {
                    continue;
                }
                let got = found(by, 256, tone, deaf);
                // Without the rule the quiet ones hide a frame now and then too.
                let least = if tone < 100.0 { 15 } else { 16 };
                assert!(got >= least, "{by:?}, tone {tone}, chain {deaf}: {got}");
            }
            hidden += 16 - found(MasterBy::MetricRisen, 0, tone, deaf);
        }
    }
    assert!(hidden >= 32, "{hidden}");
}

/// How many of 16 frames, near sample 500 of `scene`, two searching chains find at their place
/// with a tone of `tone` steps from sample `from` on chain `deaf`, the other chain's packet over a
/// spur of `spur` steps.
fn found_under_a_tone(by: MasterBy, deaf: usize, tone: f64, from: usize, spur: f64) -> usize {
    let cfg = RxConfig::new(FS);
    let of = |seed: u64| {
        let mut adc = scene(2, 15.0, &[(Rate::R6, 30)], 500, 300, 8.0, 0xb200 + seed);
        let mut alone = RxFrontFixed::new(cfg.clone(), summed(1));
        let place = adc[1 - deaf].iter().find_map(|&x| alone.push(x));
        let place = place.unwrap().fft_start;
        let mut rng = Rng::new(seed);
        // Before the packet its chain has the spur alone, a tenth of it as noise under it: the
        // tone's metric is the better one, and its chain the master.
        for (n, v) in adc[1 - deaf].iter_mut().enumerate().take(500) {
            if spur > 0.0 {
                let (sin, cos) = (std::f64::consts::TAU * 5.0 / 64.0 * n as f64).sin_cos();
                let mut at = |t: f64| (spur * (t + 0.1 * rng.gaussian())).round() as i16;
                *v = (at(cos), at(sin));
            }
        }
        // And the tone's chain nothing but noise before the tone.
        let end = adc[0].len();
        adc[deaf].fill((0, 0));
        let adc = with_tone(adc, deaf, 0.0, 0..from, &mut rng);
        let adc = with_tone(adc, deaf, tone, from..end, &mut rng);
        let got = first(&cfg, steady(by, 256), &adc);
        usize::from(got.is_some_and(|f| f.abs_diff(place) <= 2))
    };
    (0..16).map(of).sum()
}

/// Both chains hear a tone before the packet: none leaves until the packet covers its own chain's,
/// and then the search on the other's tone has to end, be that tone the louder of the two or the
/// quieter.
#[test]
fn a_tone_on_both_chains_ends_with_the_packet_on_one() {
    for deaf in [0, 1] {
        for (tone, spur) in [
            (400.0, 2.0),
            (400.0, 4.0),
            (400.0, 30.0),
            (400.0, 100.0),
            (10.0, 100.0),
            (30.0, 100.0),
        ] {
            for by in [MasterBy::Metric, MasterBy::MetricRisen] {
                let got = found_under_a_tone(by, deaf, tone, 0, spur);
                assert_eq!(got, 16, "{by:?}, tone {tone} on {deaf}, spur {spur}");
            }
        }
    }
}

/// The tone starts shortly before the packet, so that its chain leaves inside it: the search
/// that has moved to the packet's chain goes on, the one still on the tone's ends with its
/// decision. At 50 and 100 samples only the metric among the risen finds the packet.
#[test]
fn a_tone_shortly_before_the_packet_does_not_end_its_search() {
    use MasterBy::{Metric, MetricRisen};
    for deaf in [0, 1] {
        for (from, by) in [
            (450, MetricRisen),
            (400, MetricRisen),
            (350, MetricRisen),
            (350, Metric),
        ] {
            let got = found_under_a_tone(by, deaf, 400.0, from, 0.0);
            assert!(got >= 15, "{by:?}, tone on {deaf} from {from}: {got}");
        }
    }
}

/// The chain is back when its tone ends: with the other chain dead the packet that follows is
/// found on it.
#[test]
fn a_chain_is_back_when_its_tone_ends() {
    let cfg = RxConfig::new(FS);
    for tone_on in [0, 1] {
        for seed in 0..8u64 {
            let mut adc = scene(2, 15.0, &[(Rate::R6, 30)], 900, 300, 8.0, 0xaf00 + seed);
            adc[1 - tone_on].fill((0, 0));
            let want = first(&cfg, steady(MasterBy::Metric, 0), &adc);
            assert!(want.is_some());
            let adc = with_tone(adc, tone_on, 400.0, 0..500, &mut Rng::new(seed));
            let got = first(&cfg, steady(MasterBy::Metric, 256), &adc);
            assert_eq!(got, want, "chain {tone_on}, seed {seed}");
        }
    }
}

/// Without a tone no chain leaves: the front over clean packets, whose short symbols hold the
/// metric near 1, is the same to the bit, and so it is with a tone on both chains.
#[test]
fn a_packet_is_no_steady_tone() {
    let cfg = RxConfig::new(FS);
    let both = |adc: &[Vec<(i16, i16)>]| {
        let mut a = RxFrontFixed::new(cfg.clone(), steady(MasterBy::Metric, 0));
        let mut b = RxFrontFixed::new(cfg.clone(), steady(MasterBy::Metric, 256));
        let mut got = 0;
        for n in 0..adc[0].len() {
            let x = a.push_link_traced(adc[0][n], &[adc[1][n]]);
            assert_eq!(x, b.push_link_traced(adc[0][n], &[adc[1][n]]), "{n}");
            got += usize::from(x.0.is_some());
        }
        got
    };
    let frames = [(Rate::R6, 30), (Rate::R54, 300)];
    for seed in 0..8u64 {
        let snr = [5.0, 40.0][seed as usize % 2];
        let adc = scene(2, snr, &frames, 500, 300, 8.0, 0xb000 + seed);
        assert!(both(&adc) >= 1);
        let end = adc[0].len();
        let mut rng = Rng::new(seed);
        let adc = with_tone(adc, 0, 400.0, 0..end, &mut rng);
        both(&with_tone(adc, 1, 300.0, 0..end, &mut rng));
    }
}

/// A chain whose tone is quiet beside the other's noise stays: the front is the same to the bit
/// as without the rule. One at the same level as the noise leaves, and stays out while a packet
/// on the other chain makes its share small.
#[test]
fn a_quiet_tones_chain_stays_in_the_search() {
    const SAMPLES: usize = 6000;
    let cfg = RxConfig::new(FS);
    // Noise of 100 steps rms, from sample 3000 on ten times as loud.
    let of = |tone: f64| {
        let mut rng = Rng::new(0xb300);
        let mut adc = vec![vec![(0i16, 0i16); SAMPLES]; 2];
        for (n, v) in adc[0].iter_mut().enumerate() {
            let s = if n < 3000 { 70.7 } else { 707.0 };
            let mut at = || (s * rng.gaussian()).round().clamp(-2048.0, 2047.0) as i16;
            *v = (at(), at());
        }
        let adc = with_tone(adc, 1, tone, 0..SAMPLES, &mut rng);
        // With no θ and no rise for a chain left alone: an event every few samples while the
        // tone's chain is out.
        let fx = FixedRxConfig {
            theta_num_out: 0,
            rho_num_out: 0,
            ..steady(MasterBy::MetricRisen, 256)
        };
        let mut front = RxFrontFixed::new(cfg.clone(), fx);
        front.set_search_b(false);
        let events: Vec<usize> = (0..SAMPLES)
            .filter(|&n| front.push_link_traced(adc[0][n], &[adc[1][n]]).1.event)
            .collect();
        let count = |r: std::ops::Range<usize>| events.iter().filter(|n| r.contains(n)).count();
        [count(1000..3000), count(3500..SAMPLES)]
    };
    // A tone's share of the power: 0.06, 0.14, 0.31 and 0.5 before the noise rises (over the 48
    // samples of the sums it moves by a fifth).
    assert_eq!(of(25.0), [0, 0]);
    assert_eq!(of(40.0), [0, 0]);
    for tone in [67.0, 100.0] {
        let got = of(tone);
        assert!(got[0] >= 200 && got[1] >= 250, "{tone}: {got:?}");
    }
}

/// With a tone on one of two searching chains the other alone does not fire on noise: it is
/// asked for one chain's θ and rise. Under the sum's it does.
#[test]
fn a_chain_left_alone_searches_with_its_own_threshold() {
    const SAMPLES: usize = 400_000;
    let mut rng = Rng::new(0xb100);
    let mut adc = vec![vec![(0i16, 0i16); SAMPLES]; 2];
    // Noise a little coloured, as a channel filter leaves it: white noise fires more rarely.
    let mut last = (0.0, 0.0);
    for v in &mut adc[0] {
        let w = (40.0 * rng.gaussian(), 40.0 * rng.gaussian());
        let at = |a: f64, b: f64| (a + 0.4 * b).round() as i16;
        *v = (at(w.0, last.0), at(w.1, last.1));
        last = w;
    }
    let adc = with_tone(adc, 1, 400.0, 0..SAMPLES, &mut rng);
    let events = |theta_num_out: i64, rho_num_out: i64| {
        let fx = FixedRxConfig {
            theta_num_out,
            rho_num_out,
            waiver_needs_rise: theta_num_out == 1,
            ..steady(MasterBy::Metric, 256)
        };
        let mut front = RxFrontFixed::new(RxConfig::new(FS), fx);
        front.set_search_b(false);
        (0..SAMPLES)
            .filter(|&n| front.push_link_traced(adc[0][n], &[adc[1][n]]).1.event && n >= 400)
            .count()
    };
    let default = FixedRxConfig::default();
    assert_eq!(events(default.theta_num_out, default.rho_num_out), 0);
    let sums = events(126, 1289);
    assert!(sums >= 3, "{sums}");
    // Each of the two counts by itself: the other wide open (an event at a θ of nothing would
    // renew the rise's waiver for ever).
    let theta = [events(126, 1), events(185, 1)];
    let rise = [events(1, 1289), events(1, 1624)];
    println!("{sums} {theta:?} {rise:?}");
    assert!(
        theta[0] > 2 * theta[1] && rise[0] > 2 * rise[1],
        "{theta:?} {rise:?}"
    );
}
