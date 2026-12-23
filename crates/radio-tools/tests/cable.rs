//! `rcap cable`: what a board at the end of a cable would receive (R1-02's prediction). The SNR
//! it claims is checked from outside, as the level of its frames over that of its gaps.
#![allow(clippy::unwrap_used)]

use radio_tools::stats::Stats;
use std::io::Write;
use std::process::{Command, Stdio};

fn cable(args: &[&str]) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_rcap"))
        .arg("cable")
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
    out.stdout
}

fn samples(bytes: &[u8]) -> Vec<(i16, i16)> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[a, b, c, d]| (i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])))
        .collect()
}

fn listen(bytes: &[u8]) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rcap"))
        .args(["listen", "20000000", "5180000000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

/// 1000 octets at 24 Mb/s are 84 symbols: 20 + 4·84 µs = 7 120 samples (§17.4.3); the gaps
/// are 200 µs = 4 000 samples.
const FRAME: usize = 7_120;
const GAP: usize = 4_000;

#[test]
fn the_snr_is_the_level_of_the_frames_over_the_gaps() {
    for snr in [5.0, 12.5, 25.0] {
        let x = samples(&cable(&[&snr.to_string(), "10", "24", "0"]));
        assert_eq!(x.len(), GAP + 10 * (FRAME + GAP));
        let (mut frames, mut gaps) = (Stats::default(), Stats::default());
        for k in 0..10 {
            let at = k * (FRAME + GAP);
            gaps.push(&x[at..at + GAP]);
            frames.push(&x[at + GAP..at + GAP + FRAME]);
        }
        let power = |s: &Stats| 10f64.powf(s.level_dbfs(0) / 10.0);
        let signal = power(&frames) - power(&gaps);
        let got = 10.0 * (signal / power(&gaps)).log10();
        assert!((got - snr).abs() < 0.15, "{got} for {snr}");
        let level = 10.0 * signal.log10();
        assert!((level + 20.0).abs() < 0.1, "{level} dBFS");
    }
}

#[test]
fn the_receiver_hears_the_offset_and_every_frame_at_a_good_snr() {
    let text = listen(&cable(&["25", "20", "24", "10"]));
    assert!(
        text.contains("test frames 0 to 19: 20 of 20 came"),
        "{text}"
    );
    // 10 ppm of 5.18 GHz.
    for line in text.lines().filter(|l| l.contains("FCS good")) {
        let cfo: f64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
        assert!((cfo - 51_800.0).abs() < 3_000.0, "{cfo} Hz");
    }
    let text = listen(&cable(&["-8", "20", "24", "10"]));
    assert!(text.contains(" 0 frames with a good FCS"), "{text}");
}

#[test]
fn noise_differs_between_points_and_repeats_for_one() {
    let a = cable(&["10", "1", "24"]);
    assert!(a == cable(&["10", "1", "24"]));
    // The same draws at another SNR would keep almost every sign.
    let alike = |b: &[u8]| {
        let (a, b) = (samples(&a[..4 * GAP]), samples(&b[..4 * GAP]));
        let same = a.iter().zip(&b).filter(|(a, b)| (a.0 > 0) == (b.0 > 0));
        same.count() as f64 / GAP as f64
    };
    assert!(alike(&a) == 1.0);
    for other in [["11", "1", "24"], ["10", "1", "36"]] {
        let share = alike(&cable(&other));
        assert!(
            (share - 0.5).abs() < 0.05,
            "{share} of the signs for {other:?}"
        );
    }
}

/// One oscillator drives the sender's carrier and its samples: 40 ppm fast, its frame is
/// 0.28 samples early at the end, besides the 207.2 kHz that are taken out here.
#[test]
fn the_senders_sample_clock_runs_with_its_carrier() {
    let (x, y) = (
        samples(&cable(&["60", "1", "24", "0"])),
        samples(&cable(&["60", "1", "24", "40"])),
    );
    let z = |s: (i16, i16)| (f64::from(s.0), f64::from(s.1));
    let turn = std::f64::consts::TAU * 40e-6 * 5.18e9 / 20e6;
    // What is left of y after the best constant multiple of x, read `ahead` samples later by
    // a straight line between neighbours: the share of the power, over 500 samples at `at`.
    let left = |at: usize, ahead: f64| {
        let (mut re, mut im, mut xx, mut yy) = (0.0, 0.0, 0.0, 0.0);
        for k in GAP + at..GAP + at + 500 {
            let (a, b) = (z(x[k]), z(x[if ahead < 0.0 { k - 1 } else { k + 1 }]));
            let w = ahead.abs();
            let r = (a.0 * (1.0 - w) + b.0 * w, a.1 * (1.0 - w) + b.1 * w);
            let (s, c) = (turn * k as f64).sin_cos();
            let v = z(y[k]);
            let v = (v.0 * c + v.1 * s, v.1 * c - v.0 * s);
            re += r.0 * v.0 + r.1 * v.1;
            im += r.0 * v.1 - r.1 * v.0;
            xx += r.0 * r.0 + r.1 * r.1;
            yy += v.0 * v.0 + v.1 * v.1;
        }
        1.0 - (re * re + im * im) / (xx * yy)
    };
    assert!(left(0, 0.0) < 0.002, "{}", left(0, 0.0));
    let (early, none, late) = (left(6500, 0.27), left(6500, 0.0), left(6500, -0.27));
    assert!(early < none / 2.0 && none < late, "{early} {none} {late}");
}
