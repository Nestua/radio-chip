//! The TDMA scheduler for one link (R0-18, ADR 0009 decisions 7 and 8): the drone's video
//! down at 5.2 GHz and 2.4 GHz as the initiator of frame-based equipment, the ground's command
//! up at 2.4 GHz as short control signalling (SCS).
//!
//! It adds no rule of its own: every timeline it makes is one [`crate::access`] passes
//! (`docs/gates/mac_sched.md`, G0 approved by the founder 2026-12-17 as recommended: a frame
//! period P of 5 ms by default, the command as SCS within 10 % duty and with no CCA, both video
//! channels on the same aligned P). Pure and deterministic, in integer nanoseconds.
//!
//! The CCA outcomes are given (in the gates, given or random; on the chip, the energy
//! detector's), one per frame period: a clear CCA at the end of the previous period's idle
//! opens a channel occupancy from the period's start, a busy one leaves the period silent.

use crate::access::{Cca, Device, Frame, Kind, Timeline, Tx, MS, US};
use radio_phy::he_timing::{he_su_time, HeSuParams, TimingError};

/// Which video channel, and so which rule set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    /// 5.2 GHz, EN 301 893 V2.2.1 §4.2.7.3.1: a CCA of one 9 µs slot, the COT at most 95 % of
    /// the frame period and the idle at least 5 % of the COT and 100 µs.
    Ghz5,
    /// 2.4 GHz, EN 300 328 V2.2.2 §4.3.2.6.3.2.2: an 18 µs CCA, the COT at most the declared
    /// one, and an idle of at least 5 % of the COT used.
    Ghz24,
}

/// Which of the chip's profiles sends the PPDU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// The long-range TDMA profile: its PPDUs are decoded by our own receiver only.
    Tdma,
    /// Wi-Fi: PPDUs other stations decode, so the standard's rules as written.
    Wifi,
}

/// aSignalExtension a profile sends with its own HE PPDUs, in ns.
///
/// Wi-Fi follows 802.11ax-2021 Table 27-54: 6 µs in the 2.4 GHz band, none at 5 GHz. The TDMA
/// profile sends none in either band (TXVECTOR NO_SIG_EXTN; the founder, 2026-12-21, Q28): the
/// extension is decoding time for 802.11g/n receivers, which never decode these PPDUs, and with
/// it a SIFS burst leaves 22 µs of silence, over the 18 µs a COT allows without a new CCA.
pub fn signal_extension_ns(profile: Profile, band: Band) -> u64 {
    match (profile, band) {
        (Profile::Wifi, Band::Ghz24) => 6 * US,
        _ => 0,
    }
}

/// One video channel's parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Video {
    /// The rule set.
    pub band: Band,
    /// The frame period P, ns (1 to 10 ms; 5 ms the founder's default).
    pub period: u64,
    /// One video PPDU's length on the air, ns (from `radio-phy`'s frame timing for the MCS).
    pub ppdu: u64,
    /// The gap between two PPDUs of one COT, ns (at most 18 µs: no new CCA inside it).
    pub gap: u64,
    /// The video bytes one PPDU carries.
    pub ppdu_bytes: u64,
    /// The declared maximum COT, ns (2.4 GHz only, 1 to 10 ms; 95 % of P by Q14 c).
    pub declared_cot: u64,
}

/// A request to change the frame period: applied at the first frame start at or after `at`
/// that is also 200 ms or more after the last change (EN 301 893 §4.2.7.3.1.5 1)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodChange {
    /// The earliest time, ns.
    pub at: u64,
    /// The new period, ns.
    pub period: u64,
}

/// What one frame period carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// Its start, ns.
    pub start: u64,
    /// Its length, ns.
    pub period: u64,
    /// The CCA before it found the channel clear.
    pub clear: bool,
    /// The PPDUs sent.
    pub ppdus: u64,
    /// The video bytes sent.
    pub bytes: u64,
    /// The end of its COT (its start when nothing was sent), ns.
    pub end: u64,
}

/// A video channel's schedule: the timeline the checker takes, and per frame period what it
/// carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoRun {
    /// The CCAs, transmissions and frame periods.
    pub timeline: Timeline,
    /// One entry per frame period, in order.
    pub periods: Vec<Period>,
}

/// The ground's command uplink as SCS: one PPDU of `len` every `period`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// The command PPDU's length, ns.
    pub len: u64,
    /// Its period, ns.
    pub period: u64,
}

/// What the scheduler refuses to schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedError {
    /// A frame period outside 1 to 10 ms.
    Period,
    /// A gap between PPDUs above 18 µs.
    Gap,
    /// A declared COT outside 1 to 10 ms (2.4 GHz).
    DeclaredCot,
    /// The first CCA does not fit before the origin.
    Origin,
    /// The CCA outcomes and the arrivals differ in length, or a PPDU or period is empty.
    Input,
    /// The command's duty above 10 % of some 50 ms (EN 300 328 §4.3.2.6.4.2).
    Duty,
    /// The PHY's frame timing refuses the PPDU.
    Phy(TimingError),
}

/// The 5 GHz CCA slot (EN 301 893 §4.2.7.3.1.5).
const SLOT_5: u64 = 9 * US;
/// The 2.4 GHz CCA observation time (EN 300 328 §4.3.2.6.3.2.2 1)).
const SLOT_24: u64 = 18 * US;
/// The longest gap inside a COT without a new CCA.
const GAP_MAX: u64 = 18 * US;
/// The least idle at 5 GHz.
const IDLE_MIN_5: u64 = 100 * US;
/// The SCS window, EN 300 328 §4.3.2.6.4.2.
const SCS_WINDOW: u64 = 50 * MS;

fn cca_len(band: Band) -> u64 {
    match band {
        Band::Ghz5 => SLOT_5,
        Band::Ghz24 => SLOT_24,
    }
}

/// The longest COT a frame period of `period` allows on `v`'s band.
fn cot_limit(v: &Video, period: u64) -> u64 {
    match v.band {
        // cot·100 ≤ 95·P keeps the idle at 5 % of P, so 5 % of the COT; the 100 µs floor binds
        // below P = 2 ms.
        Band::Ghz5 => (period * 95 / 100).min(period.saturating_sub(IDLE_MIN_5)),
        // (P − cot)·100 ≥ 5·cot: cot ≤ P·100/105.
        Band::Ghz24 => v.declared_cot.min(period * 100 / 105),
    }
}

/// The PPDUs one frame period of `period` holds on `v`'s channel: the largest n with
/// n·ppdu + (n − 1)·gap within the COT allowed.
pub fn capacity(v: &Video, period: u64) -> u64 {
    let limit = cot_limit(v, period);
    if v.ppdu == 0 || limit < v.ppdu {
        return 0;
    }
    (limit + v.gap) / (v.ppdu + v.gap)
}

/// A video channel's parameters with its PPDU from `radio-phy`'s frame timing: an HE SU
/// PPDU of `apep_length` octets carrying `ppdu_bytes` video bytes, `gap` of silence between
/// two PPDUs, and the declared COT at 95 % of P (Q14 c), not under 1 ms.
///
/// The signal extension (802.11ax-2021 Table 27-54, 6 µs at 2.4 GHz) is part of TXTIME but
/// nothing is sent in it: the PPDU on the air is TXTIME less it, and the silence after each
/// PPDU is `gap` plus it, which must stay within the 18 µs a COT allows.
///
/// # Errors
/// [`SchedError::Phy`] when the frame timing refuses the PPDU; [`SchedError::Gap`] when the
/// gap and the extension pass 18 µs; [`SchedError::Input`] for no video bytes, or more than
/// the PPDU's APEP length.
pub fn video_he(
    band: Band,
    period: u64,
    gap: u64,
    apep_length: u64,
    ppdu_bytes: u64,
    phy: &HeSuParams,
) -> Result<Video, SchedError> {
    let apep = usize::try_from(apep_length).map_err(|_| SchedError::Input)?;
    let t = he_su_time(apep, phy).map_err(SchedError::Phy)?;
    let gap = gap.saturating_add(phy.signal_extension_ns);
    if gap > GAP_MAX {
        return Err(SchedError::Gap);
    }
    if ppdu_bytes == 0 || ppdu_bytes > apep_length {
        return Err(SchedError::Input);
    }
    Ok(Video {
        band,
        period,
        ppdu: t.txtime_ns - phy.signal_extension_ns,
        gap,
        ppdu_bytes,
        declared_cot: (period * 95 / 100).max(MS),
    })
}

fn check_period(p: u64) -> Result<(), SchedError> {
    if (MS..=10 * MS).contains(&p) {
        Ok(())
    } else {
        Err(SchedError::Period)
    }
}

/// Schedules one video channel from `origin` (the first frame period's start), one frame
/// period per entry of `clear` (the CCA outcome before it), with `arrivals[k]` video bytes
/// queued at period k's start. The queue is sent in order, whole PPDUs, the last one of a
/// burst padded.
///
/// # Errors
/// [`SchedError`] for parameters outside the rules (see its variants).
pub fn video(
    v: &Video,
    origin: u64,
    clear: &[bool],
    arrivals: &[u64],
    changes: &[PeriodChange],
) -> Result<VideoRun, SchedError> {
    check_period(v.period)?;
    for c in changes {
        check_period(c.period)?;
    }
    if v.gap > GAP_MAX {
        return Err(SchedError::Gap);
    }
    if v.band == Band::Ghz24 && !(MS..=10 * MS).contains(&v.declared_cot) {
        return Err(SchedError::DeclaredCot);
    }
    if origin < cca_len(v.band) {
        return Err(SchedError::Origin);
    }
    if clear.len() != arrivals.len() || v.ppdu == 0 || v.ppdu_bytes == 0 {
        return Err(SchedError::Input);
    }
    let slot = cca_len(v.band);
    let mut timeline = Timeline::default();
    let mut periods = Vec::with_capacity(clear.len());
    let mut backlog: u64 = 0;
    let mut start = origin;
    let mut period = v.period;
    let mut last_change: Option<u64> = None;
    let mut pending = changes.iter().peekable();
    for (&ok, &arrived) in clear.iter().zip(arrivals) {
        // A requested change applies at this boundary if it is due and 200 ms have passed.
        if let Some(c) = pending.peek() {
            let allowed = last_change.is_none_or(|l| start >= l + 200 * MS);
            if start >= c.at && allowed {
                if c.period != period {
                    period = c.period;
                    last_change = Some(start);
                }
                pending.next();
            }
        }
        timeline.frames.push(Frame { start, period });
        // The CCA: the last slot of the previous period's idle (before the origin for the
        // first).
        timeline.cca.push(Cca {
            start: start - slot,
            end: start,
            by: Device::Initiator,
            clear: ok,
        });
        backlog = backlog.saturating_add(arrived);
        let mut sent = Period {
            start,
            period,
            clear: ok,
            ppdus: 0,
            bytes: 0,
            end: start,
        };
        if ok {
            let n = backlog.div_ceil(v.ppdu_bytes).min(capacity(v, period));
            let mut at = start;
            for i in 0..n {
                if i > 0 {
                    at += v.gap;
                }
                timeline.tx.push(Tx {
                    start: at,
                    end: at + v.ppdu,
                    by: Device::Initiator,
                    kind: Kind::Occupancy,
                });
                at += v.ppdu;
            }
            let bytes = backlog.min(n * v.ppdu_bytes);
            backlog -= bytes;
            sent.ppdus = n;
            sent.bytes = bytes;
            sent.end = at;
        }
        periods.push(sent);
        start += period;
    }
    Ok(VideoRun { timeline, periods })
}

/// Schedules the ground's command uplink as SCS: `count` PPDUs of `c.len`, one every
/// `c.period` from `origin`, with no CCA.
///
/// # Errors
/// [`SchedError::Duty`] when some 50 ms window would hold more than 10 % of it on the air (a
/// window from a PPDU's start holds ⌈50 ms / period⌉ starts); [`SchedError::Input`] for an
/// empty PPDU or one as long as its period.
pub fn command(c: &Command, origin: u64, count: usize) -> Result<Timeline, SchedError> {
    if c.len == 0 || c.len >= c.period {
        return Err(SchedError::Input);
    }
    let starts = SCS_WINDOW.div_ceil(c.period);
    if starts * c.len * 10 > SCS_WINDOW {
        return Err(SchedError::Duty);
    }
    let mut t = Timeline::default();
    for k in 0..count as u64 {
        let s = origin + k * c.period;
        t.tx.push(Tx {
            start: s,
            end: s + c.len,
            by: Device::Initiator,
            kind: Kind::Scs,
        });
    }
    Ok(t)
}
