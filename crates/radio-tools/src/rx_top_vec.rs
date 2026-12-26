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
use radio_phy::rx_handoff::{run_handoff_link, HandoffTiming};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::{clock_ratio, FixedOfdmConfig};

use crate::rx_data_vec::{adc, adc_link, adc_seed_zero, kind, rate_code, why};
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
    /// Packets cut by a mark whose end waited for the decoder: an octet in the cycle before it.
    cut_waits: usize,
}

fn one(out: &mut impl Write, c: &mut Cover, label: &str, x: &[(i16, i16)]) -> io::Result<()> {
    one_link(out, c, label, &[x.to_vec()], &[])
}

/// A run over a link: `xs[c]` is chain c's ADC, `map[c]` its transceiver. An empty map is
/// `rx_top`'s run (one chain, `RxDataSchedule::new`, no X line); otherwise an X line after R
/// (`X <N> <T> <map…>`) and each x line carries the N chains' samples, chain 0 first.
fn one_link(
    out: &mut impl Write,
    c: &mut Cover,
    label: &str,
    xs: &[Vec<(i16, i16)>],
    map: &[usize],
) -> io::Result<()> {
    let ratio = clock_ratio(FS, CARRIER_HZ);
    let mut s = if map.is_empty() {
        RxDataSchedule::new(
            RxOfdmConfig::default(),
            FixedOfdmConfig::default(),
            HandoffConfig::default(),
            ratio,
            DataTiming::default(),
        )
    } else {
        RxDataSchedule::new_link(
            RxOfdmConfig::default(),
            FixedOfdmConfig::default(),
            HandoffConfig::default(),
            ratio,
            DataTiming::default(),
            map,
        )
    }
    .ok_or_else(|| io::Error::other("schedule"))?;
    let x = &xs[0];
    let others: Vec<&[(i16, i16)]> = xs[1..].iter().map(Vec::as_slice).collect();
    let run = run_handoff_link(
        x,
        &others,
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
    if !map.is_empty() {
        let t = map.iter().max().map_or(1, |m| m + 1);
        let m: Vec<String> = map.iter().map(usize::to_string).collect();
        writeln!(out, "X {} {t} {}", map.len(), m.join(" "))?;
    }
    for n in 0..x.len() {
        let row: Vec<String> = xs
            .iter()
            .map(|v| format!("{} {}", v[n].0, v[n].1))
            .collect();
        writeln!(out, "x {}", row.join(" "))?;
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
    let mut last_octet = 0;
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
                last_octet = cy;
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
                c.cut_waits += usize::from(status >= 3 && last_octet > 0 && last_octet + 1 == cy);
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
    let hit = |at: usize| {
        let mut x: Vec<(i16, i16)> = a.iter().map(|&(re, im)| (re / 10, im / 10)).collect();
        x.resize(x.len().max(at + b.len() - 400), (0, 0));
        for (k, &(re, im)) in b[400..].iter().enumerate() {
            let y = &mut x[at + k];
            *y = (y.0.saturating_add(re), y.1.saturating_add(im));
        }
        x
    };
    let at = 400 + 320 + 80 * 20;
    one(out, &mut c, "stronger_inside", &hit(at))?;
    // The same, moved within a symbol until the mark comes while the decoder still owes the
    // first frame's last octets: its end waits for them (rx_data_n's `mend_of`; a netlist with
    // a wait of the decoder before it passed without this run, 2026-12-26).
    for shift in (4..80).step_by(4) {
        let mut trial = Cover::default();
        let x = hit(at + shift);
        one(&mut io::sink(), &mut trial, "probe", &x)?;
        if trial.cut_waits > 0 {
            one(out, &mut c, &format!("stronger_inside_waits{shift}"), &x)?;
            break;
        }
    }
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
    if c.cut_waits == 0 {
        return Err(io::Error::other(
            "rx_top: no cut packet's end waits for the decoder",
        ));
    }
    if c.ends[0] < 9 || c.ends[2] == 0 || c.ends[3] + c.ends[4] == 0 || c.ages < 9 || c.octets == 0
    {
        return Err(io::Error::other(format!(
            "rx_top: too little covered: ends {:?}, {} ages",
            c.ends, c.ages
        )));
    }
    Ok(())
}

/// `rvec rx_top_n`: the receiver over a link (`hw/rtl/rx_top_n.sv`, R0-17 gate 3 of the G0 of
/// 2026-12-18), from the closed loop of `run_handoff_link` with `RxDataSchedule::new_link`.
/// The format is `rx_top`'s with an X line (N, T, the map) and N pairs on an x line. For
/// N = 2, 4 and 8 (maps of T 2, 2 and 4): frames at four rates, a weak frame, a stronger
/// frame inside a long one, and chain 0 clipping.
pub fn write_n(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "# rvec rx_top_n — generated, do not edit. Regenerate: make -C hw vectors"
    )?;
    writeln!(
        out,
        "# rx_top's format; X <N> <T> <transceiver of chain 0> …: the link; x <re im> per chain, chain 0 first"
    )?;
    let mut c = Cover::default();
    let maps: [&[usize]; 3] = [&[0, 1], &[0, 0, 1, 1], &[0, 1, 2, 3, 0, 1, 2, 3]];
    for (k, map) in maps.into_iter().enumerate() {
        let n = map.len();
        let base = 0x71_0000 + 0x1000 * k as u64;
        for (i, &r) in [Rate::R6, Rate::R18, Rate::R36, Rate::R54]
            .iter()
            .enumerate()
        {
            let xs = adc_link(
                r,
                40 + 17 * i,
                28.0,
                20.0 - 13.0 * i as f64,
                base + i as u64,
                n,
            )?;
            one_link(out, &mut c, &format!("n{n}_rate{}", rate_code(r)), &xs, map)?;
        }
        let xs = adc_link(Rate::R6, 30, 1.0, 5.0, base + 0x100, n)?;
        one_link(out, &mut c, &format!("n{n}_weak"), &xs, map)?;
        // A frame 20 dB stronger inside a long one's data, on every chain.
        let a = adc_link(Rate::R6, 150, 28.0, 0.0, base + 0x200, n)?;
        let b = adc_link(Rate::R24, 40, 28.0, 5.0, base + 0x201, n)?;
        let at = 400 + 320 + 80 * 20;
        let xs: Vec<Vec<(i16, i16)>> = a
            .iter()
            .zip(&b)
            .map(|(a, b)| {
                let mut x: Vec<(i16, i16)> = a.iter().map(|&(re, im)| (re / 10, im / 10)).collect();
                x.resize(x.len().max(at + b.len() - 400), (0, 0));
                for (k, &(re, im)) in b[400..].iter().enumerate() {
                    let y = &mut x[at + k];
                    *y = (y.0.saturating_add(re), y.1.saturating_add(im));
                }
                x
            })
            .collect();
        one_link(out, &mut c, &format!("n{n}_stronger_inside"), &xs, map)?;
        // Chain 0 clipping in a 6 Mb/s frame's data: its rails end the hold (Q16's default).
        let mut xs = adc_link(Rate::R6, 60, 28.0, 0.0, base + 0x300, n)?;
        xs[0] = handoff_rails(&xs[0], 400 + 400 + 80 * 4, 24);
        one_link(out, &mut c, &format!("n{n}_rails"), &xs, map)?;
    }
    writeln!(
        out,
        "# cover: {} runs, {} samples, ends {:?}, {} octets, {} ages",
        c.runs, c.samples, c.ends, c.octets, c.ages
    )?;
    if c.ends[0] < 12 || c.ages < 12 || c.octets == 0 || c.holds == 0 {
        return Err(io::Error::other(format!(
            "rx_top_n: too little covered: ends {:?}, {} ages",
            c.ends, c.ages
        )));
    }
    Ok(())
}
