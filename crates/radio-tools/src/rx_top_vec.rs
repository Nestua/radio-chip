//! `rvec rx_top`: the receiver's vectors (`hw/rtl/rx_top.sv`: the front, the hand-off and the
//! data path joined; `docs/gates/rx_front.md`, 2026-12-15), from the closed loop of
//! `radio_phy::rx_handoff::run_handoff` with `radio_phy::rx_data::RxDataSchedule` as its reader
//! (as `g2_rx_data_schedule` runs it): the ADC's samples in, the MAC's events out, each in its
//! cycle.
//!
//! A run: the receiver reset, then cycle 0, 1, …; sample n at the pins in cycle X(n) =
//! X(n − 1) + 8 + idle(n), X(−1) = 0, idle(n) rvec's `tb_idle` (the hand-off bench's); idle
//! cycles carry garbage. `hold` from each H line's cycle on (0 after reset). Events are what the pins show in the cycle given; no other cycle
//! shows one. The verdict (V) is inside the block: listed for the reader, not at the pins.

use std::io::{self, Write};

use radio_phy::ppdu::Rate;
use radio_phy::rx_data::{rx_end_ages, DataTiming, RxDataSchedule};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent};
use radio_phy::rx_front_fixed::{FixedRxConfig, HandoffConfig};
use radio_phy::rx_handoff::{run_handoff, HandoffTiming};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{clock_ratio, FixedOfdmConfig};

use crate::rx_data_vec::{adc, adc_seed_zero, kind, rate_code, why};
use crate::{handoff_rails, search_config, tb_idle};

const FS: f64 = 20e6;
const CARRIER_HZ: f64 = 5.8e9;
/// The back-off of the gate (rx_top's default W, SEARCH_W).
const W: usize = 12;

/// What the runs exercise, so the gate cannot pass empty.
#[derive(Default)]
struct Cover {
    runs: usize,
    samples: usize,
    ends: [usize; 5],
    octets: usize,
    ages: usize,
    holds: usize,
}

fn one(out: &mut impl Write, c: &mut Cover, label: &str, x: &[(i16, i16)]) -> io::Result<()> {
    let ratio = clock_ratio(FS, CARRIER_HZ);
    let mut s = RxDataSchedule::new(
        RxOfdmConfig::default(),
        FixedOfdmConfig::default(),
        HandoffConfig::default(),
        ratio,
        DataTiming::default(),
    )
    .ok_or_else(|| io::Error::other("schedule"))?;
    let run = run_handoff(
        x,
        &search_config(W),
        &FixedRxConfig::default(),
        &HandoffConfig::default(),
        &HandoffTiming::default(),
        &tb_idle,
        &mut s,
    )
    .map_err(|e| io::Error::other(format!("{label}: the schedule refuses: {e:?}")))?;
    if !s.violations().is_empty() {
        return Err(io::Error::other(format!(
            "{label}: violations {:?}",
            s.violations()
        )));
    }
    writeln!(out, "R {label} {}", ratio.unwrap_or(0))?;
    for &(re, im) in x {
        writeln!(out, "x {re} {im}")?;
    }
    // The hold: a register showing each tick's result from the cycle after the tick.
    let mut held = false;
    for (n, &h) in run.hold.iter().enumerate() {
        if h != held {
            writeln!(out, "H {} {}", run.ticks[n] + 1, u8::from(h))?;
            c.holds += usize::from(h);
            held = h;
        }
    }
    let ages: std::collections::HashMap<usize, Option<u16>> =
        rx_end_ages(&run, &s).into_iter().collect();
    for &(cy, e) in s.events() {
        match e {
            RxDataEvent::Verdict {
                packet, verdict, ..
            } => {
                let (fail, sym, pat) =
                    verdict.map_or((1, 0, 0), |v| (0, v.data_symbols, usize::from(v.patient)));
                writeln!(out, "V {cy} {packet:x} {fail} {sym} {pat}")?;
            }
            RxDataEvent::Start { signal, .. } => {
                writeln!(out, "T {cy} {} {}", rate_code(signal.rate), signal.length)?;
            }
            RxDataEvent::Octet { octet, first } => {
                c.octets += 1;
                let (f, seed, service) = first.map_or((0, 0, 0), |f| (1, f.seed, f.service));
                writeln!(out, "O {cy} {octet:02x} {f} {seed:02x} {service:04x}")?;
            }
            RxDataEvent::End(end) => {
                let (status, info) = match end {
                    RxDataEnd::Decoded => (0, 0),
                    RxDataEnd::Seed => (1, 0),
                    RxDataEnd::Signal(e) => (2, why(e)),
                    RxDataEnd::Truncated => (3, 0),
                    RxDataEnd::Aborted(k) => (4, kind(k)),
                };
                c.ends[status] += 1;
                let (valid, age) = ages.get(&cy).copied().flatten().map_or((0, 0), |a| (1, a));
                c.ages += valid;
                writeln!(out, "E {cy} {status} {info} {valid} {age}")?;
            }
        }
    }
    // The pins stay quiet to the end of the samples and well past the last event.
    let mut end = 0usize;
    for n in 0..x.len() {
        end += 8 + tb_idle(n);
    }
    writeln!(out, "Z {}", s.last_event().max(end) + 400)?;
    c.runs += 1;
    c.samples += x.len();
    Ok(())
}

/// The vectors: one frame at each rate through AWGN and a clock offset, a frame sent with a
/// seed of 0, two frames a SIFS and 0.8 µs apart, weak frames, a stronger frame inside a
/// long one, a long frame at 30 ppm, and clipping bursts.
pub fn write(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "# rvec rx_top — generated, do not edit. Regenerate: make -C hw vectors"
    )?;
    writeln!(
        out,
        "# R <label> <ratio>: reset, a run from cycle 0; x <re> <im>: the next ADC sample"
    )?;
    writeln!(out, "# V <cycle> <tag> <failed> <symbols> <patient>: the verdict (inside, not checked at the pins)")?;
    writeln!(
        out,
        "# T <cycle> <rate> <length>; O <cycle> <octet> <first> <seed> <service>;"
    )?;
    writeln!(out, "# E <cycle> <status> <info> <age valid> <age>; H <cycle> <hold from that cycle on>; Z <last cycle>")?;
    let mut c = Cover::default();
    let rates = [
        Rate::R6,
        Rate::R9,
        Rate::R12,
        Rate::R18,
        Rate::R24,
        Rate::R36,
        Rate::R48,
        Rate::R54,
    ];
    for (i, &r) in rates.iter().enumerate() {
        let x = adc(
            r,
            40 + 13 * i,
            30.0,
            20.0 - 6.0 * i as f64,
            0x70_0000 + i as u64,
        )?;
        one(out, &mut c, &format!("rate{}", rate_code(r)), &x)?;
    }
    let x = adc_seed_zero(Rate::R24, 30, 0x70_0100)?;
    one(out, &mut c, "seed_zero", &x)?;
    // Two frames at one level, the second `gap` samples after the first's last sample: a
    // SIFS (16 µs, 320 samples at 20 MHz), and 16 samples (0.8 µs, a RIFS-like gap, where
    // the energy rise misses the second: the founder's accepted cost, R0-08c).
    let a = adc(Rate::R36, 60, 30.0, 10.0, 0x70_0200)?;
    let b = adc(Rate::R12, 25, 30.0, -10.0, 0x70_0201)?;
    for (label, gap) in [("sifs_pair", 320usize), ("close_pair", 16)] {
        let mut x = a[..a.len() - 600 + gap].to_vec();
        x.extend_from_slice(&b[400..]);
        one(out, &mut c, label, &x)?;
    }
    // Frames near the floor: SIGNAL's verdict fails on some (the seeds are fixed; the cover
    // below requires a failure among them).
    for (i, snr) in [1.0, 0.0, -1.0, -2.0].iter().enumerate() {
        let x = adc(Rate::R6, 30, *snr, 0.0, 0x70_0300 + i as u64)?;
        one(out, &mut c, &format!("weak{i}"), &x)?;
    }
    // A frame 20 dB stronger arrives inside a long one's data: the first is aborted (or cut)
    // and the second decoded.
    let a = adc(Rate::R6, 200, 30.0, 0.0, 0x70_0400)?;
    let b = adc(Rate::R24, 40, 30.0, 5.0, 0x70_0401)?;
    let at = 400 + 320 + 80 * 20;
    let mut x: Vec<(i16, i16)> = a.iter().map(|&(re, im)| (re / 10, im / 10)).collect();
    x.resize(x.len().max(at + b.len() - 400), (0, 0));
    for (k, &(re, im)) in b[400..].iter().enumerate() {
        let y = &mut x[at + k];
        *y = (y.0.saturating_add(re), y.1.saturating_add(im));
    }
    one(out, &mut c, "stronger_inside", &x)?;
    // A long frame with a large clock offset (the tracker starts from the CFO word and moves
    // the windows along the frame).
    let x = adc(Rate::R6, 1200, 30.0, 30.0, 0x70_0500)?;
    one(out, &mut c, "long_30ppm", &x)?;
    // A 6 Mb/s frame (a patient verdict) hit in its data by clipping bursts: the hold's
    // release counts 24 of the last 32 samples on a rail, not 2 of 4.
    for (i, n) in [4usize, 8, 16, 24].iter().enumerate() {
        let x = adc(Rate::R6, 60, 30.0, 0.0, 0x70_0600 + i as u64)?;
        let x = handoff_rails(&x, 400 + 400 + 80 * 4, *n);
        one(out, &mut c, &format!("rails{n}"), &x)?;
    }
    writeln!(
        out,
        "# cover: {} runs, {} samples, ends {:?}, {} octets, {} ages",
        c.runs, c.samples, c.ends, c.octets, c.ages
    )?;
    if c.ends[0] < 9 || c.ends[2] == 0 || c.ends[3] + c.ends[4] == 0 || c.ages < 9 || c.octets == 0
    {
        return Err(io::Error::other(format!(
            "rx_top: too little covered: ends {:?}, {} ages",
            c.ends, c.ages
        )));
    }
    Ok(())
}
