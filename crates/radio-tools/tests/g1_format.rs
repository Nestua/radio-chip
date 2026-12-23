//! G1 for `format` (R1-04): packets built from the standard's description of the two symbols
//! after L-SIG, in the clauses `format` cites, with random bits in them, through a channel with
//! an echo, an offset and noise. The other reference is outside the repository: the 802.11n
//! packets of the OpenOFDM recordings (`docs/gates/capture.md`).
#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, Rng};
use radio_phy::mapper::map_bits;
use radio_phy::modulation::Modulation;
use radio_phy::ofdm::{modulate_symbol_f64, IfftConfig};
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_tools::format::{classify, duration, Format, NEEDED};

type Sample = (f64, f64);
const FS: f64 = 20e6;
/// L-STF, L-LTF, L-SIG.
const LEGACY: usize = 400;
/// T1, behind the L-STF and the L-LTF's guard.
const T1: usize = 192;

#[derive(Clone, Copy)]
enum Next {
    Bpsk,
    Rotated,
    RepeatOfLSig,
}

/// A frame whose L-SIG says 6 Mb/s and `length`, and whose next two symbols are as told.
fn packet(length: usize, next: [Next; 2], rng: &mut Rng) -> Vec<Sample> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let mut x: Vec<Sample> = build_ppdu(&vec![0x5a; length], Rate::R6, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect();
    for (k, n) in next.into_iter().enumerate() {
        let at = LEGACY + 80 * k;
        let bits: Vec<u8> = (0..48).map(|_| u8::from(rng.uniform() < 0.5)).collect();
        let points = map_bits(&bits, Modulation::Bpsk).unwrap();
        // Pilots of the symbols 1 and 2 (17.3.5.10). In the rotated symbols only the data
        // turn; a quarter turn of the whole symbol would turn the pilots too.
        let all = modulate_symbol_f64(&points, Modulation::Bpsk, 1 + k).unwrap();
        let flipped: Vec<u8> = bits.iter().map(|b| 1 - b).collect();
        let other = modulate_symbol_f64(
            &map_bits(&flipped, Modulation::Bpsk).unwrap(),
            Modulation::Bpsk,
            1 + k,
        )
        .unwrap();
        for i in 0..80 {
            let data = ((all[i].0 - other[i].0) / 2.0, (all[i].1 - other[i].1) / 2.0);
            let pilots = ((all[i].0 + other[i].0) / 2.0, (all[i].1 + other[i].1) / 2.0);
            x[at + i] = match n {
                Next::Bpsk => all[i],
                Next::Rotated => (pilots.0 - data.1, pilots.1 + data.0),
                Next::RepeatOfLSig => x[LEGACY - 80 + i],
            };
        }
    }
    x
}

/// Through two paths, an offset and noise; from T1 on, as 12-bit samples.
fn received(x: &[Sample], snr: f64, cfo: f64, rng: &mut Rng) -> Vec<(i16, i16)> {
    let echo = (0.35, -0.25);
    let y: Vec<Sample> = (0..x.len())
        .map(|k| {
            let e = if k >= 5 { x[k - 5] } else { (0.0, 0.0) };
            (
                x[k].0 + e.0 * echo.0 - e.1 * echo.1,
                x[k].1 + e.0 * echo.1 + e.1 * echo.0,
            )
        })
        .collect();
    let p = mean_power(&y);
    let y = frequency_offset(&y, cfo, FS, rng.uniform() * std::f64::consts::TAU);
    let g = 300.0 / p.sqrt();
    // The receiver places its window a few samples into the guard.
    awgn(&y, snr, p, rng)[T1 - 4..]
        .iter()
        .map(|s| ((s.0 * g).round() as i16, (s.1 * g).round() as i16))
        .collect()
}

#[test]
fn every_format_is_told_from_the_others() {
    use Next::{Bpsk, RepeatOfLSig, Rotated};
    // Lengths of every remainder by 3; after a repeated L-SIG the remainder is the format's.
    let cases = [
        ([Bpsk, Bpsk], 141, Format::NonHt),
        ([Bpsk, Bpsk], 142, Format::NonHt),
        ([Rotated, Rotated], 141, Format::Ht),
        ([Bpsk, Rotated], 141, Format::Vht),
        ([RepeatOfLSig, Bpsk], 142, Format::HeSu),
        ([RepeatOfLSig, Bpsk], 143, Format::HeMu),
        ([RepeatOfLSig, Bpsk], 141, Format::Later),
    ];
    let mut rng = Rng::new(0xf0_4a7);
    for snr in [8.0, 15.0, 30.0] {
        for (next, length, want) in cases {
            for _ in 0..50 {
                let cfo = (rng.uniform() * 2.0 - 1.0) * 200e3;
                let x = packet(length, next, &mut rng);
                let y = received(&x, snr, cfo, &mut rng);
                // The offset as a receiver knows it: a few hundred Hz off.
                let known = cfo + (rng.uniform() * 2.0 - 1.0) * 1e3;
                let got = classify(&y[..NEEDED], known / FS, length);
                assert_eq!(
                    got,
                    Some(want),
                    "{snr} dB, CFO {cfo:.0} Hz, length {length}"
                );
            }
        }
    }
}

#[test]
fn too_few_samples_or_none_at_all_give_no_answer() {
    assert_eq!(classify(&[(100, 0); NEEDED - 1], 0.0, 100), None);
    assert_eq!(classify(&[(0, 0); NEEDED], 0.0, 100), None);
    // L-SIG behind a pair of training symbols that are not alike.
    let mut rng = Rng::new(3);
    let x = packet(141, [Next::Rotated, Next::Rotated], &mut rng);
    let y = received(&x, 30.0, 0.0, &mut rng);
    assert_eq!(classify(&y[..NEEDED], 0.0, 141), Some(Format::Ht));
    for _ in 0..20 {
        let mut y = y.clone();
        let mut draw = || (rng.uniform() * 600.0) as i16 - 300;
        y[64..128].fill_with(|| (draw(), draw()));
        assert_eq!(classify(&y[..NEEDED], 0.0, 141), None);
    }
}

/// The time L-SIG claims is 20 µs and 4 µs for every 3 octets of LENGTH + 3 begun (the inverse
/// of Equation (10-18)): 1 360 µs for 1000, 44 µs for an ACK's 14. T1 is 9.6 µs in.
#[test]
fn the_duration_is_the_one_l_sig_claims() {
    assert_eq!(duration(1000), 20 * 1360 - T1);
    assert_eq!(duration(14), 20 * 44 - T1);
    assert_eq!(duration(15), 20 * 44 - T1);
    assert_eq!(duration(16), 20 * 48 - T1);
}

/// `listen` on an HT packet with a preamble inside it, as HT's own training fields look to this
/// receiver, then an 802.11a frame with a good FCS: one line for each and none for the inside.
#[test]
fn the_command_names_the_packet_and_leaves_its_inside_out() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut rng = Rng::new(7);
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let mut ht = packet(300, [Next::Rotated, Next::Rotated], &mut rng);
    // The inside looks like a packet of its own, of another format and five times as long.
    let inside = packet(1500, [Next::Bpsk, Next::Rotated], &mut rng);
    ht[LEGACY + 160..][..LEGACY + 160].copy_from_slice(&inside[..LEGACY + 160]);
    // An ACK (9.3.1.4) with the check sequence of the MAC crate, which has its own gates.
    let mut ack = vec![0xd4, 0, 0, 0, 2, 0, 0, 0, 0, 1];
    ack.extend(radio_mac::frame::fcs(&ack));
    let good: Vec<Sample> = build_ppdu(&ack, Rate::R24, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect();
    // An 802.11a frame with a wrong check sequence stays what it is.
    let bad: Vec<Sample> = build_ppdu(&[0x55; 60], Rate::R6, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect();
    let gap = vec![(0.0, 0.0); 2000];
    // The first T1 100 samples before the end of the 4096 the command takes at a time.
    let lead = vec![(0.0, 0.0); 4096 - 100 - T1];
    // A packet that breaks off, and a good frame within the time its L-SIG claimed.
    let broken = &ht[..3000];
    let all = [
        &lead[..],
        &ht,
        &gap,
        &good,
        &gap,
        &bad,
        &gap,
        broken,
        &gap,
        &good,
        &gap,
    ]
    .concat();
    let all = frequency_offset(&all, 100e3, FS, 0.0);
    let x = awgn(&all, 25.0, mean_power(&ht), &mut rng);
    let g = 300.0 / mean_power(&ht).sqrt();
    let bytes: Vec<u8> = x
        .iter()
        .flat_map(|s| {
            let q = |v: f64| ((v * g).round() as i16).to_le_bytes();
            [q(s.0), q(s.1)].concat()
        })
        .collect();
    let mut child = Command::new(env!("CARGO_BIN_EXE_rcap"))
        .args(["listen", "20000000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&bytes).unwrap();
    let text = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines.len(), 5, "{text}");
    // LENGTH 300: 20 + 4·101 µs.
    assert!(lines[0].contains("802.11n (HT), 424 us"), "{text}");
    assert!(lines[1].contains("FCS good  ack"), "{text}");
    assert!(lines[2].contains("6 Mb/s   60 octets  FCS bad"), "{text}");
    assert!(lines[3].contains("802.11n (HT), 424 us"), "{text}");
    assert!(lines[4].contains("FCS good  ack"), "{text}");
    assert!(
        text.contains("# other formats: 2 802.11n (HT); 2 acquisitions inside them not listed"),
        "{text}"
    );
    assert!(
        text.contains("1 with a bad one, 0 without SIGNAL, 0 not finished"),
        "{text}"
    );
}
