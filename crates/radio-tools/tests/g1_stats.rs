//! G1 for `stats` (`docs/gates/capture.md`, 2026-12-23, R1-01): blocks whose figures are known
//! before they are measured. The image is measured a second way, as the power a tone leaves at
//! the opposite frequency, which the code under test does not do.
#![allow(clippy::unwrap_used)]

use radio_tools::stats::{Stats, WINDOW};
use std::f64::consts::TAU;
use std::io::Write;
use std::process::{Command, Stdio};

fn of(samples: &[(i16, i16)]) -> Stats {
    let mut s = Stats::default();
    // In uneven pieces: the figures must not depend on how the samples come.
    for piece in samples.chunks(1000) {
        s.push(piece);
    }
    s
}

/// A tone of `cycles` whole periods in `n` samples through a mixer whose I branch has `gain`
/// times Q's gain and whose Q branch is late by `phase` radians.
fn tone(n: usize, cycles: f64, amp: f64, gain: f64, phase: f64) -> Vec<(i16, i16)> {
    (0..n)
        .map(|k| {
            let a = TAU * cycles * k as f64 / n as f64;
            (
                (amp * gain * a.cos()).round() as i16,
                (amp * (a - phase).sin()).round() as i16,
            )
        })
        .collect()
}

/// Power of `x` at `cycles` periods per block.
fn bin(x: &[(i16, i16)], cycles: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (k, &(i, q)) in x.iter().enumerate() {
        let (s, c) = (TAU * cycles * k as f64 / x.len() as f64).sin_cos();
        re += f64::from(i) * c + f64::from(q) * s;
        im += f64::from(q) * c - f64::from(i) * s;
    }
    (re * re + im * im) / (x.len() as f64).powi(2)
}

fn close(got: f64, want: f64, by: f64) {
    assert!((got - want).abs() <= by, "{got} is not {want} within {by}");
}

#[test]
fn a_full_scale_tone_is_0_dbfs_and_half_of_it_6_db_less() {
    close(
        of(&tone(65_536, 1000.0, 2047.0, 1.0, 0.0)).level_dbfs(0),
        0.0,
        0.01,
    );
    close(
        of(&tone(65_536, 1000.0, 1024.0, 1.0, 0.0)).level_dbfs(0),
        -6.02,
        0.01,
    );
    // Four bits higher in a 16-bit word: the same level once they are dropped.
    close(
        of(&tone(65_536, 1000.0, 16_384.0, 1.0, 0.0)).level_dbfs(4),
        -6.02,
        0.01,
    );
}

#[test]
fn the_offset_is_told_from_the_level() {
    let x: Vec<_> = tone(65_536, 1000.0, 300.0, 1.0, 0.0)
        .iter()
        .map(|&(i, q)| (i + 40, q - 25))
        .collect();
    let s = of(&x);
    close(s.dc().0, 40.0, 0.01);
    close(s.dc().1, -25.0, 0.01);
    // And from the match of the two branches, which is perfect here.
    close(s.phase_rad(), 0.0, 0.0005);
    close(s.gain_db(), 0.0, 0.005);
    // The level is what is left without the offset: 300 of 2048.
    close(s.level_dbfs(0), 20.0 * (300.0f64 / 2048.0).log10(), 0.01);
}

#[test]
fn the_image_is_what_the_tone_leaves_at_the_opposite_frequency() {
    for (gain, phase) in [(1.1, 0.0), (1.0, 0.05), (0.93, -0.08), (1.02, 0.01)] {
        let x = tone(65_536, 1000.0, 20_000.0, gain, phase);
        let s = of(&x);
        let seen = 10.0 * (bin(&x, 1000.0) / bin(&x, -1000.0)).log10();
        close(s.image_rejection_db(), seen, 0.05);
        close(s.gain_db(), 20.0 * f64::log10(gain), 0.005);
        close(s.phase_rad(), phase, 0.0005);
    }
}

#[test]
fn noise_alone_shows_an_image_at_the_floor() {
    // Uniform independent I and Q; the mean image power over 400 blocks of 2 000.
    let mut state = 1u64;
    let mut draw = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 53) as i16 - 1024
    };
    let (mut image, mut floor) = (0.0, 0.0);
    for _ in 0..400 {
        let x: Vec<_> = (0..2000).map(|_| (draw(), draw())).collect();
        let s = of(&x);
        image += 10f64.powf(-s.image_rejection_db() / 10.0) / 400.0;
        floor = s.image_floor_db();
    }
    // Uniform samples have the kurtosis 1.8, not 3: the gain's half of the scatter is 0.4 of
    // the Gaussian one, so the image is 0.7 of the floor.
    close(
        -10.0 * f64::log10(image),
        floor - 10.0 * f64::log10(0.7),
        0.4,
    );
}

#[test]
fn the_low_bits_that_never_change_are_counted() {
    let x = tone(4096, 7.0, 1500.0, 1.0, 0.0);
    assert_eq!(of(&x).idle_low_bits(), Some(0));
    let up: Vec<_> = x.iter().map(|&(i, q)| (i << 4, q << 4)).collect();
    assert_eq!(of(&up).idle_low_bits(), Some(4));
    // Only one of the two branches uses the low bit.
    let one: Vec<_> = up.iter().map(|&(i, q)| (i, q | 1)).collect();
    assert_eq!(of(&one).idle_low_bits(), Some(0));
    assert_eq!(of(&[(0, 0); 100]).idle_low_bits(), None);
}

#[test]
fn samples_at_the_rails_are_counted() {
    let mut x = tone(4096, 7.0, 1500.0, 1.0, 0.0);
    x[10] = (2047, 0);
    x[20] = (0, -2048);
    x[30] = (2046, -2047);
    assert_eq!(of(&x).at_rails(0), 2);
    let up: Vec<_> = x.iter().map(|&(i, q)| (i << 4, q << 4)).collect();
    assert_eq!(of(&up).at_rails(4), 2);
}

#[test]
fn a_gain_step_shows_in_the_windows() {
    // 20 windows, 30 with ten times the amplitude and an offset of its own, half a window.
    let part = |n: usize, amp: f64, dc: i16| {
        tone(n * WINDOW, (n * 8) as f64, amp, 1.0, 0.0)
            .iter()
            .map(|&(i, q)| (i + dc, q))
            .collect::<Vec<_>>()
    };
    let mut x = part(20, 100.0, 5);
    x.extend(part(30, 1000.0, 60));
    x.extend(vec![(9, 9); WINDOW / 2]);
    let s = of(&x);
    let w = s.windows();
    assert_eq!(w.len(), 50, "the half window is left out");
    let db = |a: f64| 20.0 * (a / 2048.0).log10();
    for (k, win) in w.iter().enumerate() {
        let (amp, dc) = if k < 20 { (100.0, 5.0) } else { (1000.0, 60.0) };
        close(win.level_dbfs(0), db(amp), 0.05);
        close(win.dc().0, dc, 0.1);
        close(win.dc().1, 0.0, 0.1);
    }
    let steps = s.steps(6.0);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, 20 * WINDOW);
    close(steps[0].1, 20.0, 0.1);
    assert!(s.steps(25.0).is_empty());
    let back: Vec<_> = x[..50 * WINDOW].iter().rev().copied().collect();
    let down = of(&back).steps(6.0);
    assert_eq!((down.len(), down[0].0), (1, 30 * WINDOW));
    close(down[0].1, -20.0, 0.1);
}

#[test]
fn nothing_in_nothing_out() {
    let s = of(&[]);
    assert_eq!(s.len(), 0);
    assert!(s.windows().is_empty() && s.steps(1.0).is_empty());
}

#[test]
fn the_command_prints_them() {
    let x = tone(65_536, 1000.0, 1024.0, 1.0, 0.0);
    let run = |samples: &[(i16, i16)], args: &[&str], extra: &[u8]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rcap"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut bytes: Vec<u8> = samples
            .iter()
            .flat_map(|&(i, q)| [i.to_le_bytes(), q.to_le_bytes()].concat())
            .collect();
        bytes.extend(extra);
        // A command that refuses its arguments may close the pipe first.
        let _ = child.stdin.take().unwrap().write_all(&bytes);
        let out = child.wait_with_output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (ok, text) = run(&x, &["stats", "20000000"], &[]);
    assert!(ok);
    for line in [
        "samples 65536, 3.277 ms",
        "level -6.02 dBFS",
        "no bit unused",
    ] {
        assert!(text.contains(line), "{line:?} is not in\n{text}");
    }
    let up: Vec<_> = x.iter().map(|&(i, q)| (i << 3, q << 3)).collect();
    let (_, text) = run(&up, &["stats", "20000000", "3"], &[1, 2]);
    for line in [
        "level -6.02 dBFS",
        "low bits unused: 3",
        "ended inside a sample",
    ] {
        assert!(text.contains(line), "{line:?} is not in\n{text}");
    }
    assert!(
        !run(&[], &["stats", "20000000"], &[]).0,
        "no samples is an error"
    );
    assert!(!run(&x, &["stats", "20000000", "16"], &[]).0);
}
