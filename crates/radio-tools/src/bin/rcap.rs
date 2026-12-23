//! `rcap` — IQ capture files (SigMF) for the SDR and field stages (R0-13, `docs/gates/capture.md`).
//!
//! Usage: `cargo run -q --release -p radio-tools --bin rcap -- <command> <file.sigmf-meta> [args]`
//! - `info`: the metadata, the number of samples and the duration.
//! - `verify`: reads the dataset through and checks its length and SHA-512.
//! - `synth [frames] [snr dB] [rate Mb/s]`: writes a simulated capture (data frames with a MAC
//!   header and an FCS, at 6 Mb/s unless given, through the channel simulator into the 12-bit
//!   ADC, `ci16_le`), with an annotation at each frame: a known capture for testing whatever
//!   reads captures.
//! - `replay [shift]`: runs the fixed-point receiver front over a `ci16_le` capture and lists
//!   its acquisitions. `shift` (default 0) drops that many low bits first: an SDR's 16-bit
//!   samples to the model's 12-bit ADC is 4.
//! - `decode [shift]`: the whole fixed-point receiver over the capture: every frame it finds
//!   with its rate, length, CFO, level, SNR, whether its FCS holds, and what the MAC header
//!   says; then the counts, and of `tx`'s frames how many of the numbers sent came.
//!   Packets of 802.11n, ac and ax are named, not read.
//! - `listen <rate Hz> [carrier Hz] [shift]` (no file): `decode` over raw `ci16_le` samples from
//!   standard input as they come, for a radio's program to pipe into; the carrier, if given,
//!   lets the receiver derive the sampling clock's error from the CFO (0: not known). It ends
//!   with the input, and says how far it fell behind it.
//! - `stats <rate Hz> [shift]` (no file): what raw `ci16_le` samples from standard input say
//!   about the radio: level, DC offset, the match of I and Q, the bits in use, samples at the
//!   rails, the spread of the level over 16 us windows at 20 Msample/s, and its jumps.
//! - `cable <snr dB> [frames] [rate Mb/s] [ppm]` (no file): writes to standard output what a
//!   radio at the other end of a cable would give for `tx`'s frames of 1000 octets, 200 us
//!   apart: the frames at -20 dBFS, white noise at the SNR over the whole 20 MHz, the sender's
//!   oscillator `ppm` (10 unless given) fast at 5.18 GHz. For `listen`: the prediction R1-02's
//!   measurement is held against. It imitates no other fault of a radio.
//! - `tx [frames] [rate Mb/s] [octets] [gap us]`: writes numbered test frames as the samples a
//!   radio would send, 16 bits, `ci16_le` (100 frames of 1000 octets at 6 Mb/s, 1000 us apart,
//!   unless given). It writes a file and sends nothing: what may go on the air, where and at
//!   what power is for whoever connects a radio.

use radio_tools::format::{classify, duration, Format, NEEDED};
use radio_tools::intake::{Intake, BLOCK};
use radio_tools::pipeline::{RxPacket, RxPipeline};
use radio_tools::stats::{Stats, WINDOW};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use radio_capture::sigmf::{Annotation, Datatype, Meta, Reader, Recording};
use radio_mac::frame::{check, fcs, Header};
use radio_phy::channel::{awgn, fractional_delay, frequency_offset, mean_power, resample, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent};
use radio_phy::rx_front::RxConfig;
use radio_phy::rx_front_fixed::{to_adc, FixedRxConfig, RxFrontFixed, ADC_FULL_SCALE};
use radio_phy::rx_ofdm_fixed::clock_ratio;

const FS: f64 = 20e6;

fn info(path: &Path) -> Result<(), String> {
    let reader = Reader::open(path).map_err(|e| e.to_string())?;
    let m = &reader.meta;
    let data = radio_capture::sigmf::data_path(path).map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(data).map_err(|e| e.to_string())?.len();
    let samples = bytes / m.datatype.sample_bytes() as u64;
    println!("datatype     {}", m.datatype.name());
    println!("sample rate  {} Hz", m.sample_rate_hz);
    println!(
        "samples      {samples} ({:.6} s)",
        samples as f64 / m.sample_rate_hz
    );
    println!("version      {}", m.version);
    for (name, v) in [
        ("description", &m.description),
        ("hw", &m.hw),
        ("author", &m.author),
    ] {
        if let Some(v) = v {
            println!("{name:<12} {v}");
        }
    }
    println!("sha512       {}", m.sha512.as_deref().unwrap_or("(none)"));
    for s in &m.captures {
        println!(
            "capture      from sample {}: {} Hz, {}",
            s.sample_start,
            s.frequency_hz.map_or("?".into(), |f| f.to_string()),
            s.datetime.as_deref().unwrap_or("no time")
        );
    }
    println!("annotations  {}", m.annotations.len());
    Ok(())
}

fn verify(path: &Path) -> Result<(), String> {
    let mut reader = Reader::open(path).map_err(|e| e.to_string())?;
    let mut samples = 0usize;
    loop {
        let chunk = reader.next_chunk(1 << 16).map_err(|e| e.to_string())?;
        if chunk.is_empty() {
            break;
        }
        samples += chunk.len();
    }
    let checked = if reader.meta.sha512.is_some() {
        "SHA-512 matches"
    } else {
        "no core:sha512 to check"
    };
    println!("{samples} samples, whole; {checked}");
    Ok(())
}

/// The rate of `mbps` megabits a second (at 20 MHz).
fn rate_of(mbps: f64) -> Result<Rate, String> {
    [
        Rate::R6,
        Rate::R9,
        Rate::R12,
        Rate::R18,
        Rate::R24,
        Rate::R36,
        Rate::R48,
        Rate::R54,
    ]
    .into_iter()
    .find(|r| f64::from(r.mbps()) == mbps)
    .ok_or(format!("no rate of {mbps} Mb/s"))
}

/// A data frame of `len` octets with its FCS, between locally administered addresses.
fn data_frame(len: usize, number: usize) -> Vec<u8> {
    let mut f = vec![0x08, 0x00, 0x00, 0x00];
    f.extend([0x02, 0, 0, 0, 0, 0x01]);
    f.extend([0x02, 0, 0, 0, 0, 0x02]);
    f.extend([0x02, 0, 0, 0, 0, 0x03]);
    f.extend(((number as u16) << 4).to_le_bytes());
    f.extend((f.len()..len.saturating_sub(4)).map(|i| (i * 29 + number) as u8));
    f.extend(fcs(&f));
    f
}

/// The first octets of a test frame's body, before its number (four octets, low first).
const TEST_MARK: [u8; 8] = *b"nestua-t";
/// Octets of a test frame at the least: header, mark, number, FCS.
const TEST_MIN: usize = 24 + 8 + 4 + 4;
/// The level `tx` writes at: OFDM's peaks stand some 10 dB above its mean.
const TX_DBFS: f64 = -14.0;

/// Test frame `number`, of `len` octets with its FCS.
fn test_frame(len: usize, number: u32) -> Vec<u8> {
    let mut f = data_frame(len.max(TEST_MIN), number as usize);
    let end = f.len() - 4;
    f[24..32].copy_from_slice(&TEST_MARK);
    f[32..36].copy_from_slice(&number.to_le_bytes());
    let sum = fcs(&f[..end]);
    f[end..].copy_from_slice(&sum);
    f
}

/// The number of a test frame, from its octets without the FCS.
fn test_number(body: &[u8]) -> Option<u32> {
    let rest = body.get(24..)?.strip_prefix(&TEST_MARK)?;
    rest.first_chunk::<4>().map(|n| u32::from_le_bytes(*n))
}

fn tx(path: &Path, frames: u32, rate: Rate, octets: usize, gap_us: usize) -> Result<(), String> {
    let cfg = IfftConfig::tx_default();
    let gap = gap_us * (FS / 1e6) as usize;
    let mut meta = Meta::new(Datatype::Ci16Le, FS, None);
    meta.description = Some(format!(
        "rcap tx: {frames} numbered test frames of {octets} octets at {} Mb/s, {gap_us} us apart, mean level {TX_DBFS} dBFS, to be sent",
        rate.mbps()
    ));
    let mut out: Vec<(i16, i16)> = vec![(0, 0); gap];
    let (mut gain, mut held) = (None, 0usize);
    for number in 0..frames {
        let x =
            build_ppdu(&test_frame(octets, number), rate, 0x5d, &cfg).map_err(|e| e.to_string())?;
        let x: Vec<(f64, f64)> = x.iter().map(|s| (s.re as f64, s.im as f64)).collect();
        // One gain for all: a receiver's level then says the path's.
        let g = *gain
            .get_or_insert_with(|| 32768.0 * (10f64.powf(TX_DBFS / 10.0) / mean_power(&x)).sqrt());
        let mut q = |v: f64| {
            let v = (v * g).round();
            held += usize::from(!(-32768.0..=32767.0).contains(&v));
            v.clamp(-32768.0, 32767.0) as i16
        };
        out.extend(x.iter().map(|s| (q(s.0), q(s.1))));
        out.extend(std::iter::repeat_n((0, 0), gap));
    }
    let rec = Recording::from_i16(meta, &out);
    rec.write(path).map_err(|e| e.to_string())?;
    println!(
        "{} samples ({:.3} s), {frames} test frames written to {}; {held} values held at the rails",
        rec.len(),
        rec.len() as f64 / FS,
        path.display()
    );
    Ok(())
}

fn synth(path: &Path, frames: usize, snr_db: f64, rate: Rate) -> Result<(), String> {
    let mbps = rate.mbps();
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let mut rng = Rng::new(0xca97_0001);
    let mut x: Vec<(f64, f64)> = Vec::new();
    let mut meta = Meta::new(Datatype::Ci16Le, FS, Some(5.805e9));
    meta.description = Some(format!(
        "rcap synth: {frames} simulated {mbps} Mb/s frames, SNR {snr_db} dB, packets at -15 dBFS of a 12-bit ADC"
    ));
    meta.hw = Some("none (radio_phy channel simulator)".into());
    let mut power = 1.0;
    for k in 0..frames {
        let psdu = data_frame(40 + 7 * (k % 580), k);
        let frame: Vec<(f64, f64)> = build_ppdu(&psdu, rate, 0x5d, &cfg)
            .map_err(|e| e.to_string())?
            .iter()
            .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
            .collect();
        power = mean_power(&frame);
        let lead = 400 + (rng.uniform() * 300.0) as usize;
        let mut burst = vec![(0.0, 0.0); lead];
        burst.extend_from_slice(&frame);
        let burst = fractional_delay(&burst, rng.uniform());
        let cfo = (rng.uniform() * 2.0 - 1.0) * 100e3;
        meta.annotations.push(Annotation {
            sample_start: (x.len() + lead) as u64,
            sample_count: Some(frame.len() as u64),
            label: Some("ppdu".into()),
            comment: Some(format!(
                "{mbps} Mb/s, {} octets, CFO {cfo:.0} Hz",
                psdu.len()
            )),
            other: Vec::new(),
        });
        x.extend(frequency_offset(
            &burst,
            cfo,
            FS,
            rng.uniform() * std::f64::consts::TAU,
        ));
    }
    x.extend(vec![(0.0, 0.0); 400]);
    let x = awgn(&x, snr_db, power, &mut rng);
    let rms = (power * (1.0 + 10f64.powf(-snr_db / 10.0))).sqrt();
    let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(-15.0 / 20.0) / rms;
    let rec = Recording::from_i16(meta, &to_adc(&x, gain));
    rec.write(path).map_err(|e| e.to_string())?;
    println!(
        "{} samples, {frames} frames written to {}",
        rec.len(),
        path.display()
    );
    Ok(())
}

/// A 16-bit sample without its `shift` low bits, held to the model's ADC, and whether it was
/// beyond it.
fn to_model((i, q): (f64, f64), shift: u32) -> ((i16, i16), bool) {
    let limit = f64::from(ADC_FULL_SCALE);
    let s = |v: f64| {
        let v = (v / f64::from(1u32 << shift)).floor();
        (
            v.clamp(-limit, limit - 1.0) as i16,
            v < -limit || v >= limit,
        )
    };
    let ((i, ci), (q, cq)) = (s(i), s(q));
    ((i, q), ci || cq)
}

/// Runs `each` over the samples of a `ci16_le` capture as the 12-bit ADC would give them:
/// `shift` low bits dropped, held at the rails. Returns the samples and how many were beyond.
fn for_each_chunk(
    reader: &mut Reader,
    shift: u32,
    mut each: impl FnMut(&[(i16, i16)]),
) -> Result<(usize, usize), String> {
    if reader.meta.datatype != Datatype::Ci16Le {
        return Err(format!(
            "needs ci16_le, not {}",
            reader.meta.datatype.name()
        ));
    }
    let (mut n, mut clipped) = (0usize, 0usize);
    loop {
        let chunk = reader.next_chunk(1 << 16).map_err(|e| e.to_string())?;
        if chunk.is_empty() {
            return Ok((n, clipped));
        }
        let chunk: Vec<_> = chunk
            .into_iter()
            .map(|v| {
                let (s, clip) = to_model(v, shift);
                clipped += usize::from(clip);
                s
            })
            .collect();
        n += chunk.len();
        each(&chunk);
    }
}

fn replay(path: &Path, shift: u32) -> Result<(), String> {
    let mut reader = Reader::open(path).map_err(|e| e.to_string())?;
    let fx = FixedRxConfig::default();
    let rate = reader.meta.sample_rate_hz;
    let mut rx = RxFrontFixed::new(RxConfig::new(rate), fx);
    let mut found = 0usize;
    println!("# decided_at  fft_start  CFO Hz   (sample rate {rate} Hz, {shift} low bits dropped)");
    let (n, clipped) = for_each_chunk(&mut reader, shift, |chunk| {
        for a in chunk.iter().filter_map(|&s| rx.push(s)) {
            found += 1;
            println!(
                "{:>12} {:>10} {:>8.0}",
                a.decided_at,
                a.fft_start,
                a.cfo_hz(&fx, rate)
            );
        }
    })?;
    println!("# {n} samples, {found} acquisitions, {clipped} samples beyond the 12-bit ADC");
    Ok(())
}

/// Samples `decode` keeps: a piece, the front's history before it, and a piece more, since a
/// packet's format is read from samples that can be in the piece after its declaration.
const KEPT: usize = 3 * PIECE;
/// Samples `decode` hands to the receiver at a time.
const PIECE: usize = 4096;

/// The level (dB of the ADC's full scale) and the SNR (dB) over the two long training symbols
/// `t1` and `t2`: they are equal but for the CFO's turn and the noise, so with P their mean power
/// and c their correlation, |c| is the signal's power and P − |c| the noise's. An ADC's DC offset
/// counts as signal. No SNR when no noise is left to see.
fn level_and_snr(t1: &[(i16, i16)], t2: &[(i16, i16)]) -> (f64, Option<f64>) {
    let (mut p, mut re, mut im) = (0.0, 0.0, 0.0);
    for (a, b) in t1.iter().zip(t2) {
        let (ar, ai, br, bi) = (
            f64::from(a.0),
            f64::from(a.1),
            f64::from(b.0),
            f64::from(b.1),
        );
        p += (ar * ar + ai * ai + br * br + bi * bi) / 2.0;
        re += ar * br + ai * bi;
        im += ar * bi - ai * br;
    }
    let c = re.hypot(im);
    let n = t1.len().max(1) as f64;
    let full = f64::from(ADC_FULL_SCALE);
    let level = 10.0 * (p / n / (full * full)).log10();
    (
        level,
        (c > 0.0 && p > c).then(|| 10.0 * (c / (p - c)).log10()),
    )
}

/// Counts of a capture.
#[derive(Default)]
struct Counts {
    acquired: usize,
    good: usize,
    bad_fcs: usize,
    no_signal: usize,
    unfinished: usize,
    /// Packets of formats this receiver does not read, by name.
    others: BTreeMap<&'static str, usize>,
    /// Acquisitions inside such packets, and the sample where the last such packet ends.
    inside: usize,
    busy: usize,
    /// The numbers of the test frames that came with a good FCS.
    tests: BTreeSet<u32>,
}

/// One packet's line, and its place in the counts; `level` and `snr` as measured on its
/// training field.
fn report(p: &RxPacket, head: &[(i16, i16)], rate: f64, counts: &mut Counts) {
    let fx = FixedRxConfig::default();
    counts.acquired += 1;
    let (level, snr) = match head.get(..128) {
        Some(pair) => level_and_snr(&pair[..64], &pair[64..]),
        None => (f64::NAN, None),
    };
    let (mut signal, mut octets) = (None, Vec::new());
    for e in &p.events {
        match e {
            RxDataEvent::Start { signal: s, .. } => signal = Some(*s),
            RxDataEvent::Octet { octet, .. } => octets.push(*octet),
            _ => {}
        }
    }
    let end = match p.events.last() {
        Some(RxDataEvent::End(e)) => Some(*e),
        _ => None,
    };
    // The formats after 802.11a say 6 Mb/s in L-SIG; what this receiver reads behind it, or
    // finds in the rest of such a packet, is not a frame.
    let good = end == Some(RxDataEnd::Decoded) && check(&octets).is_some();
    let start = p.acquired.fft_start;
    if !good && start < counts.busy {
        counts.inside += 1;
        return;
    }
    let other = signal
        .filter(|s| !good && s.rate == Rate::R6)
        .and_then(|s| {
            let format = classify(head, p.acquired.cfo_hz(&fx, rate) / rate, s.length)?;
            (format != Format::NonHt).then_some((format, s.length))
        });
    let what = match (end, signal) {
        _ if other.is_some() => {
            let (format, length) = other.unwrap_or((Format::NonHt, 0));
            counts.busy = start + duration(length);
            *counts.others.entry(format.name()).or_default() += 1;
            // T1 is 9.6 us into a packet at 20 Msample/s.
            let us = (duration(length) + 192) as f64 / rate * 1e6;
            format!("{}, {us:.0} us: not for this receiver", format.name())
        }
        (Some(RxDataEnd::Signal(_)), _) => {
            counts.no_signal += 1;
            "SIGNAL did not decode".into()
        }
        (_, None) => {
            counts.unfinished += 1;
            "not read to SIGNAL".into()
        }
        (Some(RxDataEnd::Decoded), Some(s)) => {
            let body = check(&octets);
            match body {
                Some(_) => counts.good += 1,
                None => counts.bad_fcs += 1,
            }
            let number = body.and_then(test_number);
            counts.tests.extend(number);
            // The rate's name is that of 20 MHz; the bits on the air go with the sample rate.
            let mbps = f64::from(s.rate.mbps()) * rate / 20e6;
            let mac = |a: [u8; 6]| a.map(|o| format!("{o:02x}")).join(":");
            let head = body.and_then(Header::parse).map(|h| {
                format!(
                    "  {}{}  to {}{}",
                    h.name(),
                    if h.retry { " (retry)" } else { "" },
                    mac(h.ra),
                    h.ta.map(|a| format!(" from {}", mac(a)))
                        .unwrap_or_default()
                )
            });
            format!(
                "{mbps:>4} Mb/s {:>4} octets  FCS {}{}{}",
                s.length,
                if body.is_some() { "good" } else { "bad " },
                head.unwrap_or_default(),
                number.map(|n| format!("  test {n}")).unwrap_or_default()
            )
        }
        (end, Some(s)) => {
            counts.unfinished += 1;
            let why = end.map_or("the capture ends".into(), |e| format!("{e:?}"));
            format!("{} octets not read to their end: {why}", s.length)
        }
    };
    println!(
        "{:>12} {:>8.0} {:>7.1} {:>6}  {what}",
        p.acquired.fft_start,
        p.acquired.cfo_hz(&fx, rate),
        level,
        snr.map_or("-".into(), |v| format!("{v:.1}")),
    );
}

/// The whole receiver over a capture, on as many threads as the computer has cores
/// (`radio_tools::pipeline`).
fn decode(path: &Path, shift: u32) -> Result<(), String> {
    let mut reader = Reader::open(path).map_err(|e| e.to_string())?;
    let rate = reader.meta.sample_rate_hz;
    let carrier = reader.meta.captures.first().and_then(|c| c.frequency_hz);
    receive(rate, carrier, shift, |push| {
        for_each_chunk(&mut reader, shift, push)
    })
}

/// `decode` over raw samples from standard input, with a second of them as room between the
/// reading and the receiver.
fn listen(rate: f64, carrier: Option<f64>, shift: u32) -> Result<(), String> {
    let depth = (rate / BLOCK as f64).ceil() as usize;
    // On the reading thread: the receiver's own has little time to spare at 20 Msample/s.
    let convert = move |block: &[(i16, i16)]| {
        let mut clipped = 0;
        let samples: Vec<_> = block
            .iter()
            .map(|&(i, q)| {
                let (s, clip) = to_model((f64::from(i), f64::from(q)), shift);
                clipped += usize::from(clip);
                s
            })
            .collect();
        (samples, clipped)
    };
    let mut input =
        Intake::new(std::io::stdin(), depth, convert).ok_or("the reader did not start")?;
    let mut warned = false;
    receive(rate, carrier, shift, |push| {
        let (mut n, mut clipped) = (0, 0);
        while let Some(block) = input.next_block() {
            let (samples, clips) = block?;
            clipped += clips;
            n += samples.len();
            push(&samples);
            if input.held() > 0 && !warned {
                eprintln!("rcap listen: a second behind, the input has to wait: a radio loses samples now");
                warned = true;
            }
        }
        Ok((n, clipped))
    })?;
    println!(
        "# behind the input by at most {:.1} ms; it had to wait {} times",
        input.most_waiting() as f64 / rate * 1e3,
        input.held()
    );
    if input.odd_bytes() > 0 {
        println!("# the input ended inside a sample");
    }
    Ok(())
}

/// `cable`'s frames: level, octets, the gap between them in samples, the carrier.
const CABLE_DBFS: f64 = -20.0;
const CABLE_OCTETS: usize = 1000;
const CABLE_GAP: usize = 4_000;
const CABLE_CARRIER: f64 = 5.18e9;

fn cable(snr_db: f64, frames: u32, rate: Rate, ppm: f64) -> Result<(), String> {
    let cfg = IfftConfig::tx_default();
    // Every point its own noise, the same each time.
    let mut rng = Rng::new(0xcab1_e000 ^ (snr_db.to_bits() >> 32) ^ u64::from(rate.mbps()));
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let power = f64::from(ADC_FULL_SCALE).powi(2) * 10f64.powf(CABLE_DBFS / 10.0);
    let mut write = |x: &[(f64, f64)]| {
        awgn(x, snr_db, power, &mut rng).iter().try_for_each(|s| {
            let limit = f64::from(ADC_FULL_SCALE);
            let q = |v: f64| (v.round().clamp(-limit, limit - 1.0) as i16).to_le_bytes();
            out.write_all(&[q(s.0), q(s.1)].concat())
        })
    };
    let gap = vec![(0.0, 0.0); CABLE_GAP];
    write(&gap).map_err(|e| e.to_string())?;
    for number in 0..frames {
        let x = build_ppdu(&test_frame(CABLE_OCTETS, number), rate, 0x5d, &cfg)
            .map_err(|e| e.to_string())?;
        let x: Vec<(f64, f64)> = x.iter().map(|s| (s.re as f64, s.im as f64)).collect();
        let g = (power / mean_power(&x)).sqrt();
        let mut burst: Vec<_> = x.iter().map(|s| (s.0 * g, s.1 * g)).collect();
        burst.extend_from_slice(&gap);
        // The phase between two free oscillators at a frame is anything.
        let phase = 2.399_963 * f64::from(number);
        let burst = frequency_offset(
            &resample(&burst, ppm),
            ppm * 1e-6 * CABLE_CARRIER,
            FS,
            phase,
        );
        write(&burst).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The level's jumps that `stats` lists, dB, and how many of them.
const JUMP_DB: f64 = 6.0;
const JUMPS: usize = 20;

fn stats(rate: f64, shift: u32) -> Result<(), String> {
    let mut input =
        Intake::new(std::io::stdin(), 64, <[_]>::to_vec).ok_or("the reader did not start")?;
    let mut s = Stats::default();
    while let Some(block) = input.next_block() {
        s.push(&block?);
    }
    if s.is_empty() {
        return Err("no samples".into());
    }
    let ms = |n: usize| n as f64 / rate * 1e3;
    println!("samples {}, {:.3} ms", s.len(), ms(s.len()));
    if input.odd_bytes() > 0 {
        println!("the input ended inside a sample");
    }
    match s.idle_low_bits() {
        None => println!("every sample is 0"),
        Some(0) => println!("no bit unused"),
        Some(b) => println!("low bits unused: {b}"),
    }
    let (i, q) = s.dc();
    println!(
        "level {:.2} dBFS without the DC offset, {shift} low bits dropped",
        s.level_dbfs(shift)
    );
    println!("DC offset I {i:.2}, Q {q:.2} (raw units)");
    println!("at the rails of 12 bits: {} samples", s.at_rails(shift));
    println!(
        "I over Q {:.3} dB, off the right angle {:.3} deg, image {:.1} dB down (white noise alone reads about {:.0})",
        s.gain_db(),
        s.phase_rad().to_degrees(),
        s.image_rejection_db(),
        s.image_floor_db()
    );
    let mut levels: Vec<f64> = s.windows().iter().map(|w| w.level_dbfs(shift)).collect();
    levels.sort_by(f64::total_cmp);
    if let (Some(low), Some(high)) = (levels.first(), levels.last()) {
        println!(
            "windows of {WINDOW} samples: level {low:.2} to {high:.2} dBFS, median {:.2}",
            levels[levels.len() / 2]
        );
        let tenth = s.windows().len().div_ceil(10);
        for (name, part) in [
            ("first", &s.windows()[..tenth]),
            ("last", &s.windows()[s.windows().len() - tenth..]),
        ] {
            let mean = |f: fn((f64, f64)) -> f64| {
                part.iter().map(|w| f(w.dc())).sum::<f64>() / part.len() as f64
            };
            println!(
                "DC offset, {name} tenth: I {:.2}, Q {:.2}",
                mean(|d| d.0),
                mean(|d| d.1)
            );
        }
    }
    let steps = s.steps(JUMP_DB);
    println!(
        "jumps of {JUMP_DB} dB or more between windows: {}",
        steps.len()
    );
    for (at, change) in steps.iter().take(JUMPS) {
        println!("  sample {at}, {:.3} ms: {change:+.1} dB", ms(*at));
    }
    Ok(())
}

/// The whole receiver over the samples `source` pushes, on all the computer's cores; `source`
/// returns how many there were and how many were beyond the ADC.
fn receive(
    rate: f64,
    carrier: Option<f64>,
    shift: u32,
    source: impl FnOnce(&mut dyn FnMut(&[(i16, i16)])) -> Result<(usize, usize), String>,
) -> Result<(), String> {
    let workers = std::thread::available_parallelism().map_or(0, |n| n.get() - 1);
    let ratio = carrier.and_then(|c| clock_ratio(rate, c));
    let mut rx = RxPipeline::new(rate, ratio, workers).ok_or("the receiver did not start")?;
    println!(
        "#  T1 at sample   CFO Hz    dBFS SNR dB   (sample rate {rate} Hz, {shift} low bits dropped)"
    );
    let mut counts = Counts::default();
    let mut kept = vec![(0i16, 0i16); KEPT];
    let mut n = 0usize;
    let mut piece = Vec::with_capacity(PIECE);
    // Acquisitions in order, with their samples from T1 on as soon as there are enough; and
    // packets that wait for theirs.
    let mut starts: VecDeque<usize> = VecDeque::new();
    let mut heads: VecDeque<Vec<(i16, i16)>> = VecDeque::new();
    let mut packets: VecDeque<RxPacket> = VecDeque::new();
    let mut push = |mut samples: &[(i16, i16)]| {
        while !samples.is_empty() {
            let (now, rest) = samples.split_at(samples.len().min(PIECE - piece.len()));
            piece.extend_from_slice(now);
            samples = rest;
            if piece.len() < PIECE {
                return;
            }
            kept[n % KEPT..][..PIECE].copy_from_slice(&piece);
            n += PIECE;
            for a in rx.push(&piece) {
                starts.push_back(a.fft_start);
            }
            while let Some(&from) = starts.front().filter(|&&from| from + NEEDED <= n) {
                starts.pop_front();
                heads.push_back((from..from + NEEDED).map(|k| kept[k % KEPT]).collect());
            }
            piece.clear();
            while let Some(p) = rx.poll() {
                packets.push_back(p);
            }
            while !packets.is_empty() && !heads.is_empty() {
                if let (Some(p), Some(head)) = (packets.pop_front(), heads.pop_front()) {
                    report(&p, &head, rate, &mut counts);
                }
            }
        }
    };
    let (samples, clipped) = source(&mut push)?;
    // What is still in the receiver comes out behind silence; a frame the capture cuts short
    // ends in it, with a bad FCS.
    // (Two pieces of it: what is left in the last one is silence alone.)
    push(&[(0, 0); 2 * PIECE]);
    packets.extend(rx.finish().ok_or("a thread of the receiver was lost")?);
    for p in packets {
        report(
            &p,
            &heads.pop_front().unwrap_or_default(),
            rate,
            &mut counts,
        );
    }
    println!(
        "# {samples} samples ({:.6} s), {} acquisitions: {} frames with a good FCS, {} with a bad one, {} without SIGNAL, {} not finished; {clipped} samples beyond the 12-bit ADC",
        samples as f64 / rate, counts.acquired, counts.good, counts.bad_fcs, counts.no_signal, counts.unfinished
    );
    if !counts.others.is_empty() {
        let list: Vec<String> = counts
            .others
            .iter()
            .map(|(f, n)| format!("{n} {f}"))
            .collect();
        println!(
            "# other formats: {}; {} acquisitions inside them not listed",
            list.join(", "),
            counts.inside
        );
    }
    // The frames before the first one that came and after the last are not known to be sent
    // within the recording, so the loss is between the two.
    if let (Some(first), Some(last)) = (counts.tests.first(), counts.tests.last()) {
        let (sent, came) = (u64::from(last - first) + 1, counts.tests.len() as u64);
        println!(
            "# test frames {first} to {last}: {came} of {sent} came, loss {:.4}",
            1.0 - came as f64 / sent as f64
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cmd), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("usage: rcap info|verify|synth|replay|decode|tx <file.sigmf-meta> [args]\n       rcap listen <rate Hz> [carrier Hz] [shift] < samples\n       rcap stats <rate Hz> [shift] < samples\n       rcap cable <snr dB> [frames] [rate Mb/s] [ppm] > samples");
        return ExitCode::from(2);
    };
    let path = Path::new(file);
    // An argument that is given must be a number in range: no silent defaults.
    let arg = |k: usize, name: &str, default: f64, range: std::ops::RangeInclusive<f64>| match args
        .get(k)
    {
        None => Ok(default),
        Some(t) => t
            .parse::<f64>()
            .ok()
            .filter(|v| range.contains(v) && v.fract() == 0.0 || name == "snr" && range.contains(v))
            .ok_or(format!("{name} must be a number in {range:?}, not {t:?}")),
    };
    let result = match cmd.as_str() {
        "info" => info(path),
        "verify" => verify(path),
        "synth" => arg(2, "frames", 3.0, 1.0..=10_000.0).and_then(|frames| {
            arg(3, "snr", 20.0, -20.0..=100.0).and_then(|snr| {
                let rate = arg(4, "rate", 6.0, 6.0..=54.0).and_then(rate_of)?;
                synth(path, frames as usize, snr, rate)
            })
        }),
        "replay" => arg(2, "shift", 0.0, 0.0..=15.0).and_then(|shift| replay(path, shift as u32)),
        "tx" => (|| {
            let frames = arg(2, "frames", 100.0, 1.0..=100_000.0)?;
            let rate = arg(3, "rate", 6.0, 6.0..=54.0).and_then(rate_of)?;
            let octets = arg(4, "octets", 1000.0, TEST_MIN as f64..=4095.0)?;
            let gap = arg(5, "gap", 1000.0, 20.0..=100_000.0)?;
            tx(path, frames as u32, rate, octets as usize, gap as usize)
        })(),
        "decode" => arg(2, "shift", 0.0, 0.0..=15.0).and_then(|shift| decode(path, shift as u32)),
        "listen" => (|| {
            let rate = arg(1, "rate", FS, 1e6..=100e6)?;
            let carrier = arg(2, "carrier", 0.0, 0.0..=100e9)?;
            let shift = arg(3, "shift", 0.0, 0.0..=15.0)?;
            listen(rate, (carrier > 0.0).then_some(carrier), shift as u32)
        })(),
        "cable" => (|| {
            let snr = arg(1, "snr", 0.0, -20.0..=60.0)?;
            let frames = arg(2, "frames", 100.0, 1.0..=100_000.0)?;
            let rate = arg(3, "rate", 6.0, 6.0..=54.0).and_then(rate_of)?;
            cable(snr, frames as u32, rate, arg(4, "ppm", 10.0, -40.0..=40.0)?)
        })(),
        "stats" => (|| {
            let rate = arg(1, "rate", FS, 1e6..=100e6)?;
            stats(rate, arg(2, "shift", 0.0, 0.0..=4.0)? as u32)
        })(),
        _ => Err("unknown command".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rcap {cmd}: {e}");
            ExitCode::FAILURE
        }
    }
}
