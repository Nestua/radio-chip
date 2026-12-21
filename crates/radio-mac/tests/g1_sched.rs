//! G1 for the TDMA scheduler (R0-18, `docs/gates/mac_sched.md`, G0 approved by the founder
//! 2026-12-17 as recommended: P = 5 ms, the command uplink as SCS, both video channels on the
//! same aligned P).
//!
//! The reference is the checker (`radio_mac::access`, tied to EN 301 893 V2.2.1 and EN 300 328
//! V2.2.2 by its own G1): every timeline the scheduler makes passes it with no violation. Beside
//! it, arithmetic worked by hand here (not computed by the library): the PPDUs a period holds,
//! the gap a run of busy periods leaves, the command's duty. And the G0's mutants, each made on
//! a timeline the scheduler produced, each caught.

use radio_mac::access::{check_en300328, check_en301893, Kind, Rule, Timeline, MS, US};
use radio_mac::sched::{
    capacity, command, video, Band, Command, PeriodChange, SchedError, Video, VideoRun,
};

/// A video PPDU of 400 µs with 16 µs between PPDUs (SIFS: under the 18 µs gap limit).
fn cfg(band: Band, period: u64) -> Video {
    Video {
        band,
        period,
        ppdu: 400 * US,
        gap: 16 * US,
        ppdu_bytes: 1500,
        // 95 % of P (Q14 c), but not under EN 300 328's 1 ms floor (P = 1 ms declares 1 ms).
        declared_cot: (period * 95 / 100).max(MS),
    }
}

/// The origin: the first frame period starts here, after the first CCA.
const ORIGIN: u64 = 100 * US;

/// A queue that never runs dry: every period is filled to capacity.
fn full(n: usize) -> Vec<u64> {
    vec![1 << 40; n]
}

fn check(band: Band, run: &VideoRun, declared: u64) -> Vec<Rule> {
    let v = match band {
        Band::Ghz5 => check_en301893(&run.timeline),
        Band::Ghz24 => check_en300328(&run.timeline, declared),
    };
    v.iter().map(|x| x.rule).collect()
}

/// A small deterministic generator (xorshift64*), so the runs need no dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn busy(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

#[test]
fn ppdus_per_period_by_hand() {
    // 5 GHz: the COT ≤ 95 % of P and the idle ≥ 100 µs; n PPDUs take n·400 + (n − 1)·16 µs.
    //   P = 1 ms:  limit 900 µs (the 100 µs idle binds): 2 (832 µs; 3 would be 1 248 µs).
    //   P = 2 ms:  limit 1 900 µs: 4 (1 648 µs; 5 would be 2 064 µs).
    //   P = 5 ms:  limit 4 750 µs: 11 (4 560 µs; 12 would be 4 976 µs).
    //   P = 10 ms: limit 9 500 µs: 22 (9 136 µs; 23 would be 9 552 µs).
    for (p, n) in [(1, 2), (2, 4), (5, 11), (10, 22)] {
        assert_eq!(
            capacity(&cfg(Band::Ghz5, p * MS), p * MS),
            n,
            "5 GHz, P = {p} ms"
        );
    }
    // 2.4 GHz with the COT declared at 95 % of P (Q14 c): the COT ≤ the declared one and
    // the idle ≥ 5 % of the COT used, so the COT ≤ P·100/105 as well.
    //   P = 5 ms: limit min(4 750, 4 761.9) = 4 750 µs: 11.
    //   P = 1 ms, declared 1 ms: limit min(1 000, 952.38) µs: 2 (832 µs).
    assert_eq!(capacity(&cfg(Band::Ghz24, 5 * MS), 5 * MS), 11);
    let one = Video {
        declared_cot: MS,
        ..cfg(Band::Ghz24, MS)
    };
    assert_eq!(capacity(&one, MS), 2);
    // A PPDU that just fits: 10 × 460.6 µs + 9 × 16 µs = 4 750 µs exactly at P = 5 ms; one
    // nanosecond longer and the tenth waits for the next period.
    let fits = Video {
        ppdu: 460_600,
        ..cfg(Band::Ghz5, 5 * MS)
    };
    assert_eq!(capacity(&fits, 5 * MS), 10);
    let over = Video {
        ppdu: 460_601,
        ..fits
    };
    assert_eq!(capacity(&over, 5 * MS), 9);
}

#[test]
fn every_timeline_passes_the_checker() {
    // ≥ 10 000 frame periods of random CCA outcomes, 0 to 100 % busy, at every P of the G0's
    // edges, on both bands; the queue full, and the queue random (empty periods included).
    for band in [Band::Ghz5, Band::Ghz24] {
        for p in [MS, 2 * MS, 5 * MS, 10 * MS] {
            for percent in [0, 10, 50, 90, 100] {
                let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (p + percent));
                let n = 10_000;
                let clear: Vec<bool> = (0..n).map(|_| !rng.busy(percent)).collect();
                let c = cfg(band, p);
                for arrivals in [full(n), (0..n).map(|_| rng.next() % 30_000).collect()] {
                    let run = video(&c, ORIGIN, &clear, &arrivals, &[]).unwrap();
                    assert_eq!(run.periods.len(), n);
                    assert_eq!(
                        check(band, &run, c.declared_cot),
                        vec![],
                        "{band:?} P {p} {percent} %"
                    );
                    // Nothing on the air in a busy period, and never more than the capacity.
                    for (k, q) in run.periods.iter().enumerate() {
                        assert_eq!(q.clear, clear[k]);
                        assert!(q.ppdus <= capacity(&c, p));
                        if !q.clear {
                            assert_eq!(q.ppdus, 0);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_queue_is_sent_in_order_and_whole() {
    // Bytes in = bytes sent + what is left; a period sends what is queued, up to its capacity.
    let c = cfg(Band::Ghz5, 5 * MS);
    let arrivals = [3000, 0, 40_000, 1, 0, 0];
    let clear = [true, true, true, false, true, true];
    let run = video(&c, ORIGIN, &clear, &arrivals, &[]).unwrap();
    let sent: Vec<(u64, u64)> = run.periods.iter().map(|q| (q.ppdus, q.bytes)).collect();
    // 3 000 B: 2 PPDUs. Then 40 000 B: 27 PPDUs' worth, 11 a period: 11, (busy) 0, 11, 5.
    assert_eq!(
        sent,
        vec![
            (2, 3000),
            (0, 0),
            (11, 16_500),
            (0, 0),
            (11, 16_500),
            (5, 7001)
        ]
    );
}

#[test]
fn a_run_of_busy_periods_leaves_k_plus_one_periods_less_the_cot() {
    // After k busy periods in a row the video gap, from the last COT's end to the next COT's
    // start, is (k + 1)·P − COT (the G0's arithmetic). COT = 11 PPDUs = 4 560 µs at P = 5 ms.
    let c = cfg(Band::Ghz5, 5 * MS);
    for k in 0..5usize {
        let mut clear = vec![true];
        clear.extend(std::iter::repeat_n(false, k));
        clear.push(true);
        let run = video(&c, ORIGIN, &clear, &full(k + 2), &[]).unwrap();
        let first_end = run.periods[0].end;
        let next_start = run.periods[k + 1].start;
        assert_eq!(
            next_start - first_end,
            (k as u64 + 1) * 5 * MS - 4_560 * US,
            "k = {k}"
        );
    }
}

#[test]
fn both_video_channels_share_one_aligned_period() {
    // Q14 c: the same P and the same frame starts on 5.2 and 2.4 GHz.
    let n = 400;
    let mut rng = Rng(7);
    let c5: Vec<bool> = (0..n).map(|_| !rng.busy(30)).collect();
    let c24: Vec<bool> = (0..n).map(|_| !rng.busy(30)).collect();
    let a = video(&cfg(Band::Ghz5, 5 * MS), ORIGIN, &c5, &full(n), &[]).unwrap();
    let b = video(&cfg(Band::Ghz24, 5 * MS), ORIGIN, &c24, &full(n), &[]).unwrap();
    assert_eq!(a.timeline.frames, b.timeline.frames);
}

#[test]
fn a_period_change_waits_200_ms_after_the_last() {
    let c = cfg(Band::Ghz5, 5 * MS);
    let n = 200;
    let changes = [
        PeriodChange {
            at: 100 * MS,
            period: 2 * MS,
        },
        PeriodChange {
            at: 150 * MS,
            period: 10 * MS,
        },
    ];
    let run = video(&c, ORIGIN, &vec![true; n], &full(n), &changes).unwrap();
    assert_eq!(check(Band::Ghz5, &run, 0), vec![]);
    let f = &run.timeline.frames;
    // The first change at the first frame start at or after 100 ms: ORIGIN + 20·5 ms.
    let first = f.iter().position(|x| x.period == 2 * MS).unwrap();
    assert_eq!(f[first].start, ORIGIN + 100 * MS);
    // The second no sooner than 200 ms after it: at ORIGIN + 300 ms, a 2 ms boundary.
    let second = f.iter().position(|x| x.period == 10 * MS).unwrap();
    assert_eq!(f[second].start, ORIGIN + 300 * MS);
    // Each period filled to its own P's capacity.
    assert_eq!(run.periods[first].ppdus, 4);
    assert_eq!(run.periods[second].ppdus, 22);
}

#[test]
fn the_command_uplink_as_scs_within_10_percent() {
    // Q14 b: ≈ 200 µs every 5 ms is 4 %. Any 50 ms window holds at most 10 starts.
    let t = command(
        &Command {
            len: 200 * US,
            period: 5 * MS,
        },
        ORIGIN,
        1000,
    )
    .unwrap();
    assert!(t.tx.iter().all(|x| x.kind == Kind::Scs));
    assert!(t.cca.is_empty(), "no CCA for SCS");
    assert_eq!(check_en300328(&t, 5 * MS), vec![]);
    // 500 µs every 5 ms is 10 % exactly: allowed. 1 ns more is not, and the scheduler refuses it.
    let edge = command(
        &Command {
            len: 500 * US,
            period: 5 * MS,
        },
        ORIGIN,
        1000,
    )
    .unwrap();
    assert_eq!(check_en300328(&edge, 5 * MS), vec![]);
    assert_eq!(
        command(
            &Command {
                len: 500 * US + 1,
                period: 5 * MS
            },
            ORIGIN,
            1000
        ),
        Err(SchedError::Duty)
    );
}

#[test]
fn what_the_scheduler_refuses() {
    let c = cfg(Band::Ghz5, 5 * MS);
    let ok = [true; 3];
    let q = full(3);
    let refuse = |v: &Video| video(v, ORIGIN, &ok, &q, &[]).unwrap_err();
    assert_eq!(
        refuse(&Video {
            period: MS - 1,
            ..c
        }),
        SchedError::Period
    );
    assert_eq!(
        refuse(&Video {
            period: 10 * MS + 1,
            ..c
        }),
        SchedError::Period
    );
    assert_eq!(
        refuse(&Video {
            gap: 18 * US + 1,
            ..c
        }),
        SchedError::Gap
    );
    let d = cfg(Band::Ghz24, 5 * MS);
    assert_eq!(
        refuse(&Video {
            declared_cot: MS - 1,
            ..d
        }),
        SchedError::DeclaredCot
    );
    assert_eq!(
        refuse(&Video {
            declared_cot: 10 * MS + 1,
            ..d
        }),
        SchedError::DeclaredCot
    );
    // The first CCA has to fit before the origin.
    assert_eq!(
        video(&c, 8 * US, &ok, &q, &[]).unwrap_err(),
        SchedError::Origin
    );
    assert_eq!(
        video(&c, ORIGIN, &ok, &q[..2], &[]).unwrap_err(),
        SchedError::Input
    );
    let bad = [PeriodChange {
        at: 0,
        period: 11 * MS,
    }];
    assert_eq!(
        video(&c, ORIGIN, &ok, &q, &bad).unwrap_err(),
        SchedError::Period
    );
}

/// The G0's mutants, each on a timeline the scheduler made, each caught by the checker.
#[test]
fn mutants_are_caught() {
    let c = cfg(Band::Ghz5, 5 * MS);
    // The PPDU that just fits makes the COT exactly 95 % of P: the edge the idle mutant needs.
    let edge = Video { ppdu: 460_600, ..c };
    let n = 6;
    let clear = [true, true, false, true, true, true];
    let base = video(&edge, ORIGIN, &clear, &full(n), &[]).unwrap();
    assert_eq!(check(Band::Ghz5, &base, 0), vec![]);
    let caught = |t: Timeline, rule: Rule| {
        let got: Vec<Rule> = check_en301893(&t).iter().map(|x| x.rule).collect();
        assert!(got.contains(&rule), "{rule:?} not caught: {got:?}");
    };
    // The idle shortened by 1 ns (the last PPDU of period 0 one ns longer).
    let mut t = base.timeline.clone();
    let last =
        t.tx.iter()
            .rposition(|x| x.start < ORIGIN + 5 * MS)
            .unwrap();
    t.tx[last].end += 1;
    caught(t, Rule::Occupancy);
    // The CCA taken after the first PPDU.
    let mut t = base.timeline.clone();
    let first_end = t.tx[0].end;
    t.cca[0].start = first_end;
    t.cca[0].end = first_end + 9 * US;
    caught(t, Rule::CcaMissing);
    // A gap of 19 µs: every PPDU after the first of period 0 moved 3 µs later.
    let mut t = base.timeline.clone();
    for x in
        t.tx.iter_mut()
            .filter(|x| x.start > ORIGIN && x.start < ORIGIN + 5 * MS)
    {
        x.start += 3 * US;
        x.end += 3 * US;
    }
    caught(t, Rule::Gap);
    // A transmission in a busy period (period 2).
    let mut t = base.timeline.clone();
    let s = ORIGIN + 10 * MS;
    t.tx.push(radio_mac::access::Tx {
        start: s,
        end: s + 400 * US,
        by: radio_mac::access::Device::Initiator,
        kind: Kind::Occupancy,
    });
    caught(t, Rule::CcaBusy);
    // P changed twice within 200 ms: the scheduler's second change pulled 100 ms earlier.
    let changes = [
        PeriodChange {
            at: 100 * MS,
            period: 2 * MS,
        },
        PeriodChange {
            at: 150 * MS,
            period: 10 * MS,
        },
    ];
    let run = video(&c, ORIGIN, &[true; 200], &full(200), &changes).unwrap();
    // From ORIGIN + 200 ms, 100 ms after the first change, the frames go to 10 ms.
    let mut t = run.timeline.clone();
    let cut = ORIGIN + 200 * MS;
    let k = t.frames.iter().position(|f| f.start == cut).unwrap();
    t.frames.truncate(k);
    t.frames.push(radio_mac::access::Frame {
        start: cut,
        period: 10 * MS,
    });
    t.tx.retain(|x| x.start < cut);
    t.cca.retain(|x| x.end <= cut);
    caught(t, Rule::FrameChange);
    // The command's duty at 10 % + 1 ns (hand-built: the scheduler refuses to make it).
    let edge = command(
        &Command {
            len: 500 * US,
            period: 5 * MS,
        },
        ORIGIN,
        100,
    )
    .unwrap();
    let mut t = edge.clone();
    t.tx[0].end += 1;
    let got: Vec<Rule> = check_en300328(&t, 5 * MS).iter().map(|x| x.rule).collect();
    assert!(got.contains(&Rule::ScsDuty), "{got:?}");
}

// The PPDU from `radio-phy`'s frame timing (`radio_phy::he_timing`, `docs/gates/ppdu.md`) in
// place of the 400 µs above.

use radio_mac::sched::video_he;
use radio_phy::he_timing::{Clock, HeGi, HeLtf, HeSuParams, Midamble, NominalPadding};

fn he(mcs: u8, clock: Clock, signal_extension_ns: u64) -> HeSuParams {
    HeSuParams {
        mcs,
        gi: HeGi::Gi1_6,
        ltf: HeLtf::X2,
        padding: NominalPadding::Us16,
        midamble: Midamble::Every10,
        clock,
        signal_extension_ns,
    }
}

#[test]
fn he_ppdus_per_period_by_hand() {
    // MCS 4, 1 500 octets, 20 MHz: 315.2 µs (the journal's table, `docs/gates/ppdu.md`).
    // 5 GHz at P = 5 ms: the COT ≤ 4.75 ms; n·315.2 + (n − 1)·16 ≤ 4 750 gives n = 14
    // (4 620.8 µs; 15 would be 4 952), so 21 000 video bytes a period, 33.6 Mb/s.
    let v = video_he(
        Band::Ghz5,
        5 * MS,
        16 * US,
        1_500,
        1_500,
        &he(4, Clock::Full, 0),
    )
    .unwrap();
    assert_eq!(v.ppdu, 315_200);
    assert_eq!(v.gap, 16 * US);
    assert_eq!(capacity(&v, 5 * MS), 14);
    // At half clock 630.4 µs: n·630.4 + (n − 1)·16 ≤ 4 750 gives n = 7 (4 508.8; 8 would be
    // 5 155.2).
    let h = video_he(
        Band::Ghz5,
        5 * MS,
        16 * US,
        1_500,
        1_500,
        &he(4, Clock::Half, 0),
    )
    .unwrap();
    assert_eq!(h.ppdu, 630_400);
    assert_eq!(capacity(&h, 5 * MS), 7);
}

#[test]
fn he_signal_extension_is_silence_in_the_gap() {
    // The 2.4 GHz extension (6 µs, 802.11ax Table 27-54) is part of TXTIME but nothing is sent:
    // the PPDU on the air is 6 µs shorter and the silence before the next one 6 µs longer.
    // With SIFS that is 22 µs, over the 18 µs a COT allows without a new CCA.
    let p = he(4, Clock::Full, 6_000);
    assert_eq!(
        video_he(Band::Ghz24, 5 * MS, 16 * US, 1_500, 1_500, &p),
        Err(SchedError::Gap)
    );
    let v = video_he(Band::Ghz24, 5 * MS, 12 * US, 1_500, 1_500, &p).unwrap();
    assert_eq!((v.ppdu, v.gap), (315_200, 18 * US));
    let v0 = video_he(
        Band::Ghz24,
        5 * MS,
        16 * US,
        1_500,
        1_460,
        &he(4, Clock::Full, 0),
    )
    .unwrap();
    assert_eq!((v0.ppdu, v0.gap), (315_200, 16 * US));
    // Declared COT 95 % of P = 4.75 ms (Q14 c); 2.4 GHz's own bound P·100/105 = 4.762 ms, so
    // 14 PPDUs again (4 620.8 µs). The video bytes are what the PPDU carries (1 460 of the
    // 1 500 octets, the rest MAC overhead): a full period sends 14 × 1 460 = 20 440.
    assert_eq!(v0.declared_cot, 4_750 * US);
    assert_eq!(capacity(&v0, 5 * MS), 14);
    let run = video(&v0, ORIGIN, &[true], &full(1), &[]).unwrap();
    assert_eq!(run.periods[0].bytes, 20_440);
    // More video bytes than the PPDU's octets, or none, is refused.
    let q = he(4, Clock::Full, 0);
    assert_eq!(
        video_he(Band::Ghz5, 5 * MS, 16 * US, 1_500, 1_501, &q),
        Err(SchedError::Input)
    );
    assert_eq!(
        video_he(Band::Ghz5, 5 * MS, 16 * US, 1_500, 0, &q),
        Err(SchedError::Input)
    );
    // A PPDU the frame timing refuses is refused here.
    assert!(matches!(
        video_he(Band::Ghz5, 5 * MS, 16 * US, 0, 1, &he(4, Clock::Full, 0)),
        Err(SchedError::Phy(_))
    ));
}

#[test]
fn he_timelines_pass_the_checker_at_every_mcs() {
    let mut rng = Rng(0x5eed_0018);
    for band in [Band::Ghz5, Band::Ghz24] {
        for clock in [Clock::Full, Clock::Half] {
            for mcs in 0..12u8 {
                for apep in [200u64, 1_500, 4_000] {
                    let v = match video_he(band, 5 * MS, 16 * US, apep, apep, &he(mcs, clock, 0)) {
                        Ok(v) => v,
                        Err(e) => panic!("{band:?} {clock:?} MCS {mcs} {apep}: {e:?}"),
                    };
                    let n = 2_000;
                    let clear: Vec<bool> = (0..n).map(|_| !rng.busy(30)).collect();
                    let run = video(&v, ORIGIN, &clear, &full(n), &[]).unwrap();
                    assert!(
                        check(band, &run, v.declared_cot).is_empty(),
                        "{band:?} {clock:?} MCS {mcs} {apep}"
                    );
                    // Every clear period is filled to capacity, or the PPDU does not fit.
                    let cap = capacity(&v, 5 * MS);
                    for p in run.periods.iter().filter(|p| p.clear) {
                        assert_eq!(p.ppdus, cap);
                    }
                }
            }
        }
    }
}

#[test]
fn tdma_profile_sends_no_signal_extension() {
    use radio_mac::sched::{signal_extension_ns, Profile};
    // Wi-Fi follows 802.11ax-2021 Table 27-54: 6 µs at 2.4 GHz, none at 5 GHz. The TDMA
    // profile sends none (TXVECTOR NO_SIG_EXTN; the founder, 2026-12-21, Q28).
    assert_eq!(signal_extension_ns(Profile::Wifi, Band::Ghz24), 6_000);
    assert_eq!(signal_extension_ns(Profile::Wifi, Band::Ghz5), 0);
    assert_eq!(signal_extension_ns(Profile::Tdma, Band::Ghz24), 0);
    assert_eq!(signal_extension_ns(Profile::Tdma, Band::Ghz5), 0);
    // So a TDMA video burst at SIFS fits a 2.4 GHz COT: 14 PPDUs of MCS 4, the gap 16 µs,
    // every period through the checker; the same burst with Wi-Fi's extension is refused.
    let se = |p| signal_extension_ns(p, Band::Ghz24);
    let v = video_he(
        Band::Ghz24,
        5 * MS,
        16 * US,
        1_500,
        1_460,
        &he(4, Clock::Full, se(Profile::Tdma)),
    )
    .unwrap();
    assert_eq!((v.ppdu, v.gap), (315_200, 16 * US));
    assert_eq!(capacity(&v, 5 * MS), 14);
    let mut rng = Rng(0x5eed_0028);
    let n = 2_000;
    let clear: Vec<bool> = (0..n).map(|_| !rng.busy(30)).collect();
    let run = video(&v, ORIGIN, &clear, &full(n), &[]).unwrap();
    assert!(check(Band::Ghz24, &run, v.declared_cot).is_empty());
    assert_eq!(
        video_he(
            Band::Ghz24,
            5 * MS,
            16 * US,
            1_500,
            1_460,
            &he(4, Clock::Full, se(Profile::Wifi))
        ),
        Err(SchedError::Gap)
    );
}
