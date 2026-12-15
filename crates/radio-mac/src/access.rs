//! Channel access as frame-based equipment (FBE), checked (R0-18, ADR 0009 decisions 7, 8).
//!
//! A pure checker: a timeline of the equipment's clear channel assessments (CCA) and
//! transmissions on one channel, with its frame schedule, in; every violated rule, with its
//! clause and the time, out. Two rule sets:
//! - ETSI EN 301 893 V2.2.1 §4.2.7.3.1 (5 GHz, the drone as the initiating device) and
//!   §4.2.7.3.3 (short control signalling, SCS): [`check_en301893`];
//! - ETSI EN 300 328 V2.2.2 §4.3.2.6.3.2.2 (2.4 GHz, the ground's uplink) and §4.3.2.6.4:
//!   [`check_en300328`].
//!
//! Times are integer nanoseconds from the timeline's origin. Not modelled (recorded in the
//! journal): the responses after a correct reception (§4.2.7.3.1.5 item 5, §4.3.2.6.3.2.2
//! item 4), non-adaptive mode, several channels at once, the unwanted-signal test.

/// One microsecond in the timeline's unit (nanoseconds).
pub const US: u64 = 1_000;
/// One millisecond in the timeline's unit.
pub const MS: u64 = 1_000_000;

/// Which device of the link acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// The initiating device (it owns the frame schedule and the channel occupancy).
    Initiator,
    /// A responding device, transmitting on the initiator's grant (EN 301 893 §4.2.7.3.1.6).
    Responder,
}

/// What a transmission is, for the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Part of a frame period's channel occupancy (data, grants, the responder's replies).
    Occupancy,
    /// A short control signalling transmission (SCS), outside the CCA rules.
    Scs,
}

/// One transmission, `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tx {
    /// First instant on the air.
    pub start: u64,
    /// First instant off the air.
    pub end: u64,
    /// Who transmits.
    pub by: Device,
    /// What it is.
    pub kind: Kind,
}

/// One clear channel assessment, observing `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cca {
    /// Start of the observation.
    pub start: u64,
    /// End of the observation.
    pub end: u64,
    /// Who assesses.
    pub by: Device,
    /// The channel found unoccupied (below the threshold).
    pub clear: bool,
}

/// One frame period, `[start, start + period)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Start of the frame period.
    pub start: u64,
    /// Its length.
    pub period: u64,
}

/// What the equipment did on one channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    /// The frame periods, in order (each should start where the previous one ends).
    pub frames: Vec<Frame>,
    /// The assessments.
    pub cca: Vec<Cca>,
    /// The transmissions.
    pub tx: Vec<Tx>,
}

/// The rule a timeline broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// A frame period does not start where the previous one ends.
    Schedule,
    /// A frame period outside 1 ms to 10 ms (5 GHz).
    FrameRange,
    /// The frame period changed twice within 200 ms (5 GHz).
    FrameChange,
    /// The occupancy does not start at the frame period's start (5 GHz).
    StartOfFrame,
    /// No clear assessment of the required length immediately before the occupancy.
    CcaMissing,
    /// An occupancy after an assessment that found the channel occupied.
    CcaBusy,
    /// A gap of more than 18 µs inside the occupancy without a new assessment (5 GHz).
    Gap,
    /// A responding device outside the initiator's occupancy, or late without its own
    /// assessment (5 GHz).
    Responder,
    /// The occupancy too long: above 95 % of the frame period (5 GHz), above the declared
    /// maximum (2.4 GHz).
    Occupancy,
    /// The idle period after the occupancy too short.
    Idle,
    /// The declared maximum occupancy outside 1 ms to 10 ms (2.4 GHz).
    DeclaredOccupancy,
    /// More than 50 SCS transmissions in 50 ms (5 GHz).
    ScsCount,
    /// SCS transmissions of 2 500 µs or more in 50 ms (5 GHz).
    ScsTime,
    /// SCS transmissions above 10 % of any 50 ms (2.4 GHz).
    ScsDuty,
}

/// One violation: the rule, its clause, and the time it is seen at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Violation {
    /// The rule.
    pub rule: Rule,
    /// The clause of the standard.
    pub clause: &'static str,
    /// The time, nanoseconds.
    pub at: u64,
}

const C5_1: &str = "EN 301 893 V2.2.1 §4.2.7.3.1.5 1)";
const C5_2: &str = "EN 301 893 V2.2.1 §4.2.7.3.1.5 2)";
const C5_4: &str = "EN 301 893 V2.2.1 §4.2.7.3.1.5 4)";
const C5_RESP: &str = "EN 301 893 V2.2.1 §4.2.7.3.1.6";
const C5_SCS: &str = "EN 301 893 V2.2.1 §4.2.7.3.3.3";
const C24_FRAME: &str = "EN 300 328 V2.2.2 §4.3.2.6.3.2.2 (Frame Period)";
const C24_1: &str = "EN 300 328 V2.2.2 §4.3.2.6.3.2.2 1)";
const C24_2: &str = "EN 300 328 V2.2.2 §4.3.2.6.3.2.2 2)";
const C24_3: &str = "EN 300 328 V2.2.2 §4.3.2.6.3.2.2 3)";
const C24_SCS: &str = "EN 300 328 V2.2.2 §4.3.2.6.4.2";

/// The 5 GHz observation slot (§4.2.7.3.1.5): not less than 9 µs.
const SLOT_5: u64 = 9 * US;
/// The 2.4 GHz CCA observation time (§4.3.2.6.3.2.2 1)): not less than 18 µs.
const SLOT_24: u64 = 18 * US;
/// The longest gap inside a COT without a new CCA, and the responder's turnaround without one
/// (§4.2.7.3.1.5 2), §4.2.7.3.1.6).
const GAP: u64 = 18 * US;
/// The responder's slot lies within this time before its transmission (§4.2.7.3.1.6).
const RESP_WINDOW: u64 = 27 * US;
/// The SCS observation period, both standards.
const SCS_WINDOW: u64 = 50 * MS;

fn v(rule: Rule, clause: &'static str, at: u64) -> Violation {
    Violation { rule, clause, at }
}

/// A clear assessment by `by` of at least `slot`, observing `[lo, hi)` or inside it, ending
/// at `end` exactly when `end` is given.
fn has_clear(t: &Timeline, by: Device, slot: u64, lo: u64, hi: u64, end: Option<u64>) -> bool {
    t.cca.iter().any(|c| {
        c.by == by
            && c.clear
            && c.end.saturating_sub(c.start) >= slot
            && c.start >= lo
            && c.end <= hi
            && end.is_none_or(|e| c.end == e)
    })
}

/// The frame periods' contiguity: each starts where the previous ends.
fn schedule(t: &Timeline, clause: &'static str, out: &mut Vec<Violation>) {
    for w in t.frames.windows(2) {
        if w[1].start != w[0].start + w[0].period {
            out.push(v(Rule::Schedule, clause, w[1].start));
        }
    }
}

/// A busy assessment by the initiator ending in `[s, first]`, before the occupancy's first
/// transmission, forbids occupancy from its end to the frame's end (§4.2.7.3.1.5 2),
/// §4.3.2.6.3.2.2 2)). A busy assessment inside a gap is the gap rule's.
fn busy_ban(t: &Timeline, occ: &[Tx], s: u64, first: u64) -> Option<u64> {
    t.cca
        .iter()
        .filter(|c| c.by == Device::Initiator && !c.clear && c.end >= s && c.end <= first)
        .find_map(|c| occ.iter().find(|x| x.start >= c.end).map(|x| x.start))
}

/// The occupancy transmissions starting in `[s, e)`, in order of start.
fn occupancy(t: &Timeline, s: u64, e: u64) -> Vec<Tx> {
    let mut o: Vec<Tx> =
        t.tx.iter()
            .filter(|x| x.kind == Kind::Occupancy && x.start >= s && x.start < e)
            .copied()
            .collect();
    o.sort_by_key(|x| x.start);
    o
}

/// The SCS transmissions, in order of start.
fn scs_list(t: &Timeline) -> Vec<Tx> {
    let mut o: Vec<Tx> =
        t.tx.iter()
            .filter(|x| x.kind == Kind::Scs)
            .copied()
            .collect();
    o.sort_by_key(|x| x.start);
    o
}

/// The on-air time of `list` inside `[a, b)`.
fn on_air(list: &[Tx], a: u64, b: u64) -> u64 {
    list.iter()
        .map(|x| x.end.min(b).saturating_sub(x.start.max(a)))
        .sum()
}

/// The windows of `SCS_WINDOW` worth checking: one from each transmission's start. Both the
/// count of starts and the on-air time in a sliding window peak at such a window: a window
/// whose start lies inside a transmission loses nothing by moving back to that start, and one
/// whose start lies in a gap loses nothing by moving forward to the next start.
fn scs_windows(list: &[Tx]) -> Vec<(u64, u64)> {
    list.iter()
        .map(|x| (x.start, x.start + SCS_WINDOW))
        .collect()
}

/// Checks a timeline against EN 301 893 V2.2.1's frame-based equipment (5 GHz).
pub fn check_en301893(t: &Timeline) -> Vec<Violation> {
    let mut out = Vec::new();
    schedule(t, C5_1, &mut out);
    // §4.2.7.3.1.5 1): FFP 1 ms to 10 ms; changed at most once every 200 ms.
    let mut last_change: Option<u64> = None;
    for (k, f) in t.frames.iter().enumerate() {
        if !(MS..=10 * MS).contains(&f.period) {
            out.push(v(Rule::FrameRange, C5_1, f.start));
        }
        if k > 0 && f.period != t.frames[k - 1].period {
            if let Some(c) = last_change {
                if f.start - c < 200 * MS {
                    out.push(v(Rule::FrameChange, C5_1, f.start));
                }
            }
            last_change = Some(f.start);
        }
    }
    for f in &t.frames {
        let (s, e) = (f.start, f.start + f.period);
        let occ = occupancy(t, s, e);
        let Some(first_i) = occ.iter().position(|x| x.by == Device::Initiator) else {
            // No COT in this FFP: a responder has no grant.
            if let Some(x) = occ.first() {
                out.push(v(Rule::Responder, C5_RESP, x.start));
            }
            continue;
        };
        if first_i > 0 {
            out.push(v(Rule::Responder, C5_RESP, occ[0].start));
        }
        let first = occ[first_i];
        if first.start != s {
            out.push(v(Rule::StartOfFrame, C5_1, first.start));
        }
        if let Some(at) = busy_ban(t, &occ, s, first.start) {
            out.push(v(Rule::CcaBusy, C5_2, at));
        } else if !has_clear(t, Device::Initiator, SLOT_5, 0, u64::MAX, Some(first.start)) {
            out.push(v(Rule::CcaMissing, C5_2, first.start));
        }
        for w in occ[first_i..].windows(2) {
            let (prev, next) = (w[0], w[1]);
            let gap = next.start.saturating_sub(prev.end);
            if gap <= GAP {
                continue;
            }
            match next.by {
                Device::Initiator => {
                    if !has_clear(
                        t,
                        Device::Initiator,
                        SLOT_5,
                        prev.end,
                        next.start,
                        Some(next.start),
                    ) {
                        out.push(v(Rule::Gap, C5_2, next.start));
                    }
                }
                Device::Responder => {
                    let lo = next.start.saturating_sub(RESP_WINDOW).max(prev.end);
                    if !has_clear(t, Device::Responder, SLOT_5, lo, next.start, None) {
                        out.push(v(Rule::Responder, C5_RESP, next.start));
                    }
                }
            }
        }
        // §4.2.7.3.1.5 4): COT ≤ 95 % of the FFP, then idle ≥ max(5 % of COT, 100 µs).
        let end = occ.iter().map(|x| x.end).max().unwrap_or(s);
        let cot = end - s;
        if cot * 100 > f.period * 95 {
            out.push(v(Rule::Occupancy, C5_4, end));
        }
        let idle = e.saturating_sub(end);
        if idle * 100 < cot * 5 || idle < 100 * US {
            out.push(v(Rule::Idle, C5_4, end));
        }
    }
    // §4.2.7.3.3.3: in any 50 ms, at most 50 SCS transmissions totalling under 2 500 µs.
    let scs = scs_list(t);
    if let Some(&(a, _)) = scs_windows(&scs)
        .iter()
        .find(|&&(a, b)| scs.iter().filter(|x| x.start >= a && x.start < b).count() > 50)
    {
        out.push(v(Rule::ScsCount, C5_SCS, a));
    }
    if let Some(&(a, _)) = scs_windows(&scs)
        .iter()
        .find(|&&(a, b)| on_air(&scs, a, b) >= 2500 * US)
    {
        out.push(v(Rule::ScsTime, C5_SCS, a));
    }
    out
}

/// Checks a timeline against EN 300 328 V2.2.2's frame-based equipment (2.4 GHz), with the
/// equipment's declared maximum channel occupancy time `declared_cot`.
pub fn check_en300328(t: &Timeline, declared_cot: u64) -> Vec<Violation> {
    let mut out = Vec::new();
    schedule(t, C24_FRAME, &mut out);
    // §4.3.2.6.3.2.2 3): the COT in the range 1 ms to 10 ms.
    if !(MS..=10 * MS).contains(&declared_cot) {
        out.push(v(Rule::DeclaredOccupancy, C24_3, 0));
    }
    for f in &t.frames {
        let (s, e) = (f.start, f.start + f.period);
        let occ = occupancy(t, s, e);
        let Some(first) = occ.first().copied() else {
            continue;
        };
        if let Some(at) = busy_ban(t, &occ, s, first.start) {
            out.push(v(Rule::CcaBusy, C24_2, at));
        } else if !has_clear(
            t,
            Device::Initiator,
            SLOT_24,
            0,
            u64::MAX,
            Some(first.start),
        ) {
            out.push(v(Rule::CcaMissing, C24_1, first.start));
        }
        // §4.3.2.6.3.2.2 3): the COT used, then idle ≥ 5 % of it until the next frame period.
        let end = occ.iter().map(|x| x.end).max().unwrap_or(first.start);
        let cot = end - first.start;
        if cot > declared_cot {
            out.push(v(Rule::Occupancy, C24_3, end));
        }
        if e.saturating_sub(end) * 100 < cot * 5 {
            out.push(v(Rule::Idle, C24_3, end));
        }
    }
    // §4.3.2.6.4.2: SCS TxOn / (TxOn + TxOff) ≤ 10 % in any 50 ms.
    let scs = scs_list(t);
    if let Some(&(a, _)) = scs_windows(&scs)
        .iter()
        .find(|&&(a, b)| on_air(&scs, a, b) * 10 > b - a)
    {
        out.push(v(Rule::ScsDuty, C24_SCS, a));
    }
    out
}

/// EN 301 893 V2.2.1 §4.2.7.3.1.4 equation (2): the energy detection threshold, dBm/MHz, for
/// the maximum configured output power `p_max_dbm`.
pub fn edt_en301893(p_max_dbm: f64) -> f64 {
    if p_max_dbm <= 18.0 {
        -75.0
    } else if p_max_dbm < 23.0 {
        -80.0 + (23.0 - p_max_dbm)
    } else {
        -80.0
    }
}

/// EN 300 328 V2.2.2 §4.3.2.6.3.2.2 item 5: the CCA threshold level, dBm/MHz at a 0 dBi
/// antenna, for the e.i.r.p. `p_out_dbm` (≤ 20 dBm; the formula as printed, Pout in mW).
pub fn tl_en300328(p_out_dbm: f64) -> f64 {
    let p_out_mw = 10f64.powf(p_out_dbm / 10.0);
    -70.0 + 10.0 * (100.0 / p_out_mw).log10()
}
