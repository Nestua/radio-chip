//! G1 for the channel-access checker (R0-18): the clauses themselves, transcribed here (not
//! imported from the library), as timelines one unit either side of every limit.
//!
//! - ETSI EN 301 893 V2.2.1 (2024-11) §4.2.7.3.1.4–.6 and §4.2.7.3.3.3 (5 GHz FBE, SCS);
//! - ETSI EN 300 328 V2.2.2 (2019-07) §4.3.2.6.3.2.2 and §4.3.2.6.4.2 (2.4 GHz FBE, SCS).
//!
//! The standards' Figure 5 (EN 301 893) and Figure 2 (EN 300 328) are the shape of the base
//! timelines: a CCA slot at the end of the idle period, the occupancy from the frame period's
//! start, idle to the next.

use radio_mac::access::{
    check_en300328, check_en301893, edt_en301893, tl_en300328, Cca, Device, Frame, Kind, Rule,
    Timeline, Tx, MS, US,
};

const I: Device = Device::Initiator;
const R: Device = Device::Responder;

fn tx(start: u64, end: u64, by: Device) -> Tx {
    Tx {
        start,
        end,
        by,
        kind: Kind::Occupancy,
    }
}

fn scs(start: u64, len: u64) -> Tx {
    Tx {
        start,
        end: start + len,
        by: I,
        kind: Kind::Scs,
    }
}

fn cca(end: u64, len: u64, by: Device, clear: bool) -> Cca {
    Cca {
        start: end - len,
        end,
        by,
        clear,
    }
}

/// `n` frames of `period` from `t0`, a clear CCA slot of `slot` ending at each frame's start
/// and one initiator transmission of `cot` from it.
fn fbe(t0: u64, period: u64, n: usize, slot: u64, cot: u64) -> Timeline {
    let mut t = Timeline::default();
    for k in 0..n as u64 {
        let s = t0 + k * period;
        t.frames.push(Frame { start: s, period });
        t.cca.push(cca(s, slot, I, true));
        t.tx.push(tx(s, s + cot, I));
    }
    t
}

fn rules5(t: &Timeline) -> Vec<Rule> {
    let mut r: Vec<Rule> = check_en301893(t).iter().map(|v| v.rule).collect();
    r.sort();
    r.dedup();
    r
}

fn rules24(t: &Timeline, declared: u64) -> Vec<Rule> {
    let mut r: Vec<Rule> = check_en300328(t, declared).iter().map(|v| v.rule).collect();
    r.sort();
    r.dedup();
    r
}

// ---- EN 301 893 V2.2.1, 5 GHz ----

#[test]
fn figure5_shape_passes() {
    // 10 ms FFP, a 9 µs slot, a 9.5 ms COT (95 %), idle 500 µs.
    let t = fbe(MS, 10 * MS, 5, 9 * US, 9500 * US);
    assert_eq!(rules5(&t), vec![]);
}

#[test]
fn cot_95_percent() {
    // §4.2.7.3.1.5 4): COT ≤ 95 % of the FFP.
    assert_eq!(rules5(&fbe(MS, 10 * MS, 2, 9 * US, 9500 * US)), vec![]);
    assert_eq!(
        rules5(&fbe(MS, 10 * MS, 2, 9 * US, 9500 * US + 1)),
        vec![Rule::Occupancy]
    );
    let v = check_en301893(&fbe(MS, 10 * MS, 1, 9 * US, 9501 * US));
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].clause, "EN 301 893 V2.2.1 §4.2.7.3.1.5 4)");
}

#[test]
fn idle_100_us_floor() {
    // §4.2.7.3.1.5 4): idle ≥ max(5 % of COT, 100 µs). At a 1 ms FFP the 95 % rule allows
    // 950 µs and the floor 900.
    assert_eq!(rules5(&fbe(MS, MS, 3, 9 * US, 900 * US)), vec![]);
    assert_eq!(
        rules5(&fbe(MS, MS, 3, 9 * US, 900 * US + 1)),
        vec![Rule::Idle]
    );
}

#[test]
fn idle_counts_gaps_and_the_responder() {
    // The COT runs to the end of the last transmission in the FFP, the responder's included.
    let mut t = fbe(MS, MS, 1, 9 * US, 500 * US);
    t.tx.push(tx(MS + 510 * US, MS + 900 * US, R));
    assert_eq!(rules5(&t), vec![]);
    t.tx[1].end += 1;
    assert_eq!(rules5(&t), vec![Rule::Idle]);
}

#[test]
fn ffp_range() {
    // §4.2.7.3.1.5 1): FFP from 1 ms to 10 ms.
    assert_eq!(rules5(&fbe(MS, MS, 2, 9 * US, 500 * US)), vec![]);
    assert_eq!(
        rules5(&fbe(MS, MS - 1, 2, 9 * US, 500 * US)),
        vec![Rule::FrameRange]
    );
    assert_eq!(rules5(&fbe(MS, 10 * MS, 2, 9 * US, 500 * US)), vec![]);
    assert_eq!(
        rules5(&fbe(MS, 10 * MS + 1, 2, 9 * US, 500 * US)),
        vec![Rule::FrameRange]
    );
}

/// FFPs of 2 ms, then 4 ms from `a`, then 2 ms again from `b`.
fn changes(a: u64, b: u64) -> Timeline {
    let mut t = Timeline::default();
    let mut s = 0;
    while s < b + 20 * MS {
        let p = if s >= a && s < b { 4 * MS } else { 2 * MS };
        t.frames.push(Frame {
            start: s,
            period: p,
        });
        if s > 0 {
            t.cca.push(cca(s, 9 * US, I, true));
        }
        t.tx.push(tx(s, s + MS, I));
        s += p;
    }
    t
}

#[test]
fn ffp_changes_200_ms_apart() {
    // §4.2.7.3.1.5 1): the FFP changes at most once every 200 ms.
    let pass = changes(20 * MS, 220 * MS);
    assert_eq!(
        rules5(&pass),
        vec![Rule::CcaMissing],
        "only the first frame's missing slot"
    );
    let fail = changes(20 * MS, 216 * MS);
    assert_eq!(rules5(&fail), vec![Rule::FrameChange, Rule::CcaMissing]);
}

/// FFPs of 1 ms to 20 ms, then of `p` for 100 frames, then of 1 ms for 20.
fn changes_by(p: u64) -> Timeline {
    let mut t = Timeline::default();
    let mut s = 0;
    let periods = (0..20)
        .map(|_| MS)
        .chain((0..100).map(|_| p))
        .chain((0..20).map(|_| MS));
    for q in periods {
        t.frames.push(Frame {
            start: s,
            period: q,
        });
        if s > 0 {
            t.cca.push(cca(s, 9 * US, I, true));
        }
        t.tx.push(tx(s, s + 500 * US, I));
        s += q;
    }
    t
}

#[test]
fn ffp_changes_199_ms_apart() {
    // Changes at 20 ms and at 20 + 100·p: p = 2 ms is 200 ms apart, p = 1.99 ms 199 ms.
    assert_eq!(rules5(&changes_by(2 * MS)), vec![Rule::CcaMissing]);
    assert_eq!(
        rules5(&changes_by(1990 * US)),
        vec![Rule::FrameChange, Rule::CcaMissing]
    );
}

#[test]
fn schedule_must_be_contiguous() {
    let mut t = fbe(MS, 2 * MS, 3, 9 * US, MS);
    t.frames[2].start += 1;
    t.cca[2].start += 1;
    t.cca[2].end += 1;
    t.tx[2].start += 1;
    t.tx[2].end += 1;
    assert_eq!(rules5(&t), vec![Rule::Schedule]);
}

#[test]
fn transmissions_start_at_the_ffp() {
    // §4.2.7.3.1.5 1): transmissions start only at the beginning of an FFP.
    let mut t = fbe(MS, 2 * MS, 2, 9 * US, MS);
    t.tx[1].start += 1;
    t.cca[1].start += 1;
    t.cca[1].end += 1;
    assert_eq!(rules5(&t), vec![Rule::StartOfFrame]);
}

#[test]
fn cca_slot_of_9_us() {
    // §4.2.7.3.1.5: an observation slot of not less than 9 µs, immediately before.
    assert_eq!(rules5(&fbe(MS, 2 * MS, 2, 9 * US, MS)), vec![]);
    assert_eq!(
        rules5(&fbe(MS, 2 * MS, 2, 9 * US - 1, MS)),
        vec![Rule::CcaMissing]
    );
    let mut t = fbe(MS, 2 * MS, 2, 9 * US, MS);
    t.cca.remove(1);
    assert_eq!(rules5(&t), vec![Rule::CcaMissing]);
    // Not immediately before: the slot ends 1 ns early.
    let mut t = fbe(MS, 2 * MS, 2, 9 * US, MS);
    t.cca[1].start -= 1;
    t.cca[1].end -= 1;
    assert_eq!(rules5(&t), vec![Rule::CcaMissing]);
}

#[test]
fn occupied_channel_costs_the_ffp() {
    // §4.2.7.3.1.5 2): occupied → no transmission during the FFP; SCS still allowed.
    let mut t = fbe(MS, 2 * MS, 3, 9 * US, MS);
    t.cca[1].clear = false;
    assert_eq!(rules5(&t), vec![Rule::CcaBusy]);
    t.tx.remove(1);
    assert_eq!(rules5(&t), vec![]);
    t.tx.push(scs(3 * MS, 50 * US));
    assert_eq!(rules5(&t), vec![]);
}

#[test]
fn gap_of_18_us() {
    // §4.2.7.3.1.5 2): gaps up to 18 µs without CCA; longer needs a clear slot in the gap,
    // immediately before the transmission.
    let base = |gap: u64| {
        let mut t = fbe(MS, 2 * MS, 1, 9 * US, 500 * US);
        t.tx.push(tx(MS + 500 * US + gap, MS + 900 * US, I));
        t
    };
    assert_eq!(rules5(&base(18 * US)), vec![]);
    assert_eq!(rules5(&base(18 * US + 1)), vec![Rule::Gap]);
    let mut t = base(30 * US);
    t.cca.push(cca(MS + 530 * US, 9 * US, I, true));
    assert_eq!(rules5(&t), vec![]);
    t.cca[1].clear = false;
    assert_eq!(rules5(&t), vec![Rule::Gap]);
    let mut t = base(30 * US);
    t.cca.push(cca(MS + 530 * US, 9 * US - 1, I, true));
    assert_eq!(rules5(&t), vec![Rule::Gap]);
}

#[test]
fn responder_inside_the_cot() {
    // §4.2.7.3.1.5 3), §4.2.7.3.1.6: the responder transmits within the current COT, without
    // CCA when it starts ≤ 18 µs after the initiator's last transmission, otherwise after one
    // clear slot within the 27 µs before its transmission.
    let base = |gap: u64| {
        let mut t = fbe(MS, 2 * MS, 1, 9 * US, 500 * US);
        t.tx.push(tx(MS + 500 * US + gap, MS + 900 * US, R));
        t
    };
    assert_eq!(rules5(&base(18 * US)), vec![]);
    assert_eq!(rules5(&base(18 * US + 1)), vec![Rule::Responder]);
    // A slot inside the 27 µs before.
    let mut t = base(40 * US);
    t.cca.push(Cca {
        start: MS + 513 * US,
        end: MS + 522 * US,
        by: R,
        clear: true,
    });
    assert_eq!(rules5(&t), vec![]);
    t.cca[1].start -= 1;
    t.cca[1].end -= 1;
    assert_eq!(
        rules5(&t),
        vec![Rule::Responder],
        "starts 27 µs + 1 ns before"
    );
    // The initiator's slot does not stand in for the responder's.
    let mut t = base(40 * US);
    t.cca.push(Cca {
        start: MS + 531 * US,
        end: MS + 540 * US,
        by: I,
        clear: true,
    });
    assert_eq!(rules5(&t), vec![Rule::Responder]);
    // No COT in the FFP: the responder may not transmit.
    let mut t = fbe(MS, 2 * MS, 2, 9 * US, 500 * US);
    t.tx.remove(1);
    t.tx.push(tx(3 * MS + 10 * US, 3 * MS + 100 * US, R));
    assert_eq!(rules5(&t), vec![Rule::Responder]);
}

#[test]
fn responder_before_the_initiator() {
    // The COT starts with the initiator's transmission; a responder ahead of it has no grant.
    let mut t = fbe(MS, 2 * MS, 1, 9 * US, 500 * US);
    t.tx.push(tx(MS, MS + 5 * US, R));
    t.tx[0].start = MS + 10 * US;
    t.cca[0].start += 10 * US;
    t.cca[0].end += 10 * US;
    assert_eq!(rules5(&t), vec![Rule::StartOfFrame, Rule::Responder]);
}

#[test]
fn responder_slot_inside_the_gap() {
    // The responder's slot lies after the initiator's transmission (in the gap) and within
    // the 27 µs before its own: a slot overlapping the initiator's transmission does not count.
    let mut t = fbe(MS, 2 * MS, 1, 9 * US, 500 * US);
    t.tx.push(tx(MS + 520 * US, MS + 900 * US, R));
    t.cca.push(Cca {
        start: MS + 505 * US,
        end: MS + 514 * US,
        by: R,
        clear: true,
    });
    assert_eq!(rules5(&t), vec![]);
    t.cca[1] = Cca {
        start: MS + 495 * US,
        end: MS + 504 * US,
        by: R,
        clear: true,
    };
    assert_eq!(rules5(&t), vec![Rule::Responder]);
}

#[test]
fn idle_5_percent_beside_95() {
    // Above 95 % the 5 % idle rule also binds: a 9.6 ms COT in 10 ms leaves 400 µs, under
    // 5 % of 9.6 ms (480 µs) though above 100 µs.
    let t = fbe(MS, 10 * MS, 1, 9 * US, 9600 * US);
    assert_eq!(rules5(&t), vec![Rule::Occupancy, Rule::Idle]);
}

#[test]
fn scs_50_in_50_ms() {
    // §4.2.7.3.3.3: in 50 ms at most 50 SCS transmissions, totalling under 2 500 µs.
    let run = |n: u64, len: u64| {
        let mut t = Timeline::default();
        for k in 0..n {
            t.tx.push(scs(k * 900 * US, len));
        }
        t
    };
    assert_eq!(rules5(&run(50, 10 * US)), vec![]);
    assert_eq!(
        rules5(&run(51, 10 * US)),
        vec![Rule::ScsCount],
        "51 within 45 ms"
    );
    // 51 spread over more than 50 ms: no window holds 51.
    let mut t = Timeline::default();
    for k in 0..51 {
        t.tx.push(scs(k * MS, 10 * US));
    }
    assert_eq!(rules5(&t), vec![]);
    // Total: 25 × 99.96 µs = 2499 µs passes, 25 × 100 µs = 2500 fails.
    assert_eq!(rules5(&run(25, 99_960)), vec![]);
    assert_eq!(rules5(&run(25, 100 * US)), vec![Rule::ScsTime]);
}

#[test]
fn scs_time_counts_a_partial_overlap() {
    // A window can end inside a transmission: 24 × 100 µs at the start and one of 200 µs
    // that the 50 ms window from the first start cuts after 100 µs.
    let mut t = Timeline::default();
    for k in 0..24 {
        t.tx.push(scs(k * MS, 100 * US));
    }
    t.tx.push(scs(50 * MS - 100 * US, 200 * US));
    assert_eq!(rules5(&t), vec![Rule::ScsTime]);
    t.tx[24].start += 1;
    t.tx[24].end += 1;
    // Now the window from the first start holds 2 499.999 µs; the one from the second
    // (1 ms) holds 23 × 100 + 200 = 2 500 µs.
    assert_eq!(rules5(&t), vec![Rule::ScsTime]);
}

#[test]
fn scs_time_clipped_at_the_window() {
    // 24 × 100 µs and one of 150 µs from 49.95 ms: the window from 0 holds 2 450 µs of it
    // (the long one cut at 50 ms), every other window less.
    let mut t = Timeline::default();
    for k in 0..24 {
        t.tx.push(scs(k * MS, 100 * US));
    }
    t.tx.push(scs(49_950 * US, 150 * US));
    assert_eq!(rules5(&t), vec![]);
}

#[test]
fn edt_equation_2() {
    // §4.2.7.3.1.4 (2).
    let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
    assert!(close(edt_en301893(10.0), -75.0));
    assert!(close(edt_en301893(18.0), -75.0));
    assert!(close(edt_en301893(20.5), -77.5));
    assert!(close(edt_en301893(23.0), -80.0));
    assert!(close(edt_en301893(30.0), -80.0));
}

// ---- EN 300 328 V2.2.2, 2.4 GHz ----

#[test]
fn figure2_shape_passes() {
    // Frame period 10.5 ms: CCA 18 µs, COT 10 ms, idle 500 µs (5 %).
    let t = fbe(MS, 10 * MS + 500 * US, 4, 18 * US, 10 * MS);
    assert_eq!(rules24(&t, 10 * MS), vec![]);
}

#[test]
fn cca_of_18_us() {
    // §4.3.2.6.3.2.2 1): an observation time of not less than 18 µs.
    assert_eq!(
        rules24(&fbe(MS, 3 * MS, 2, 18 * US, 2 * MS), 2 * MS),
        vec![]
    );
    assert_eq!(
        rules24(&fbe(MS, 3 * MS, 2, 18 * US - 1, 2 * MS), 2 * MS),
        vec![Rule::CcaMissing]
    );
    let mut t = fbe(MS, 3 * MS, 2, 18 * US, 2 * MS);
    t.cca[0].clear = false;
    assert_eq!(rules24(&t, 2 * MS), vec![Rule::CcaBusy]);
    t.tx.remove(0);
    t.tx.push(scs(MS + 100 * US, 100 * US));
    assert_eq!(rules24(&t, 2 * MS), vec![]);
}

#[test]
fn transmission_may_start_anywhere_after_a_clear_cca() {
    // §4.3.2.6.3.2.2 1): "may transmit immediately"; nothing ties the start to the frame's.
    let mut t = fbe(MS, 3 * MS, 2, 18 * US, 2 * MS);
    for c in &mut t.cca {
        c.start += 50 * US;
        c.end += 50 * US;
    }
    for x in &mut t.tx {
        x.start += 50 * US;
        x.end += 50 * US;
    }
    assert_eq!(rules24(&t, 2 * MS), vec![]);
}

#[test]
fn declared_cot_1_to_10_ms() {
    // §4.3.2.6.3.2.2 3): the COT in the range 1 ms to 10 ms.
    let t = fbe(MS, 11 * MS, 2, 18 * US, 500 * US);
    assert_eq!(rules24(&t, MS), vec![]);
    assert_eq!(rules24(&t, MS - 1), vec![Rule::DeclaredOccupancy]);
    assert_eq!(rules24(&t, 10 * MS), vec![]);
    assert_eq!(rules24(&t, 10 * MS + 1), vec![Rule::DeclaredOccupancy]);
}

#[test]
fn occupancy_within_the_declared_cot() {
    let t = fbe(MS, 5 * MS, 2, 18 * US, 3 * MS);
    assert_eq!(rules24(&t, 3 * MS), vec![]);
    assert_eq!(rules24(&t, 3 * MS - 1), vec![Rule::Occupancy]);
}

#[test]
fn idle_5_percent_of_the_cot_used() {
    // §4.3.2.6.3.2.2 3): idle ≥ 5 % of the COT used; no 100 µs floor at 2.4 GHz.
    let t = fbe(MS, 2100 * US, 3, 18 * US, 2 * MS);
    assert_eq!(rules24(&t, 2 * MS), vec![]);
    let t = fbe(MS, 2100 * US - 1, 3, 18 * US, 2 * MS);
    assert_eq!(rules24(&t, 2 * MS), vec![Rule::Idle]);
    // 5 % of 1 ms is 50 µs, below EN 301 893's floor: passes here.
    let t = fbe(MS, 1050 * US, 3, 18 * US, MS);
    assert_eq!(rules24(&t, MS), vec![]);
}

#[test]
fn scs_duty_10_percent() {
    // §4.3.2.6.4.2: TxOn / (TxOn + TxOff) ≤ 10 % in any 50 ms.
    let run = |len: u64| {
        let mut t = Timeline::default();
        for k in 0..10 {
            t.tx.push(scs(k * 5 * MS, len));
        }
        t
    };
    assert_eq!(rules24(&run(500 * US), MS), vec![]);
    assert_eq!(rules24(&run(500 * US + 1), MS), vec![Rule::ScsDuty]);
}

#[test]
fn tl_item_5() {
    // §4.3.2.6.3.2.2 5): TL = −70 dBm/MHz + 10·log10(100 mW / Pout).
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(tl_en300328(20.0), -70.0));
    assert!(close(tl_en300328(10.0), -60.0));
    assert!(close(tl_en300328(0.0), -50.0));
}

#[test]
fn clauses_are_named() {
    let mut t = fbe(MS, 2 * MS, 2, 9 * US, MS);
    t.cca[1].clear = false;
    let v = check_en301893(&t);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].clause, "EN 301 893 V2.2.1 §4.2.7.3.1.5 2)");
    assert_eq!(v[0].at, 3 * MS);
    let mut t = fbe(MS, 3 * MS, 2, 18 * US, 2 * MS);
    t.cca[1].clear = false;
    let v = check_en300328(&t, 2 * MS);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].clause, "EN 300 328 V2.2.2 §4.3.2.6.3.2.2 2)");
}
