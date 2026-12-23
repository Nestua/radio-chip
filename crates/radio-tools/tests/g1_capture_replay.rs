//! Replay of a known capture (R0-13): what the receiver front finds in a capture file is what
//! it finds in the samples the file was written from, and that is where the frames are.
//!
//! The capture is `rcap synth`'s; its annotations are the ground truth (the simulator placed
//! the frames). The file formats themselves are gated in `radio-capture/tests/g1_capture.rs`.

#![allow(clippy::unwrap_used)]

use std::process::Command;

use radio_capture::sigmf::{Reader, Recording};
use radio_phy::rx_front::{backoff_samples, RxConfig};
use radio_phy::rx_front_fixed::{acquisitions_fixed, FixedRxConfig, RxFrontFixed};

#[test]
fn replay_finds_the_annotated_frames() {
    let dir = std::env::temp_dir().join(format!("rcap-replay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("known.sigmf-meta");
    let rcap = env!("CARGO_BIN_EXE_rcap");
    let run = |args: &[&str]| {
        let out = Command::new(rcap).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "rcap {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let p = path.to_str().unwrap();
    run(&["synth", p, "6", "12"]);
    assert!(run(&["verify", p]).contains("SHA-512 matches"));

    let rec = Recording::read(&path).unwrap();
    let samples = rec.to_i16().unwrap();
    let cfg = RxConfig::new(rec.meta.sample_rate_hz);
    let fx = FixedRxConfig::default();
    let direct = acquisitions_fixed(&samples, &cfg, &fx);

    // The same through the streaming reader, in awkward pieces.
    let mut reader = Reader::open(&path).unwrap();
    let mut rx = RxFrontFixed::new(cfg.clone(), fx);
    let mut streamed = Vec::new();
    loop {
        let chunk = reader.next_chunk(1009).unwrap();
        if chunk.is_empty() {
            break;
        }
        streamed.extend(
            chunk
                .iter()
                .filter_map(|s| rx.push((s.0 as i16, s.1 as i16))),
        );
    }
    assert_eq!(streamed, direct);

    // Every annotated frame is found where the simulator put it: T1 is 192 samples into the
    // frame, the FFT window a back-off earlier; the fractional delay moves it by at most one.
    assert_eq!(rec.meta.annotations.len(), 6);
    assert_eq!(direct.len(), 6);
    for (a, found) in rec.meta.annotations.iter().zip(&direct) {
        let want = a.sample_start as usize + 192 - backoff_samples(&cfg);
        assert!(
            found.fft_start.abs_diff(want) <= 1,
            "{} vs {want}",
            found.fft_start
        );
    }
    // And the tool prints the same acquisitions.
    let listed = run(&["replay", p]);
    for found in &direct {
        assert!(
            listed.contains(&format!(" {} ", found.fft_start)),
            "{listed}"
        );
    }
    assert!(listed.contains("6 acquisitions"));

    // Arguments that are not numbers in range are refused, not replaced by defaults.
    for args in [
        vec!["replay", p, "32"],
        vec!["replay", p, "-1"],
        vec!["replay", p, "abc"],
        vec!["synth", p, "abc"],
        vec!["synth", p, "3", "xyz"],
        vec!["synth", "plain-name", "3"],
    ] {
        let out = Command::new(rcap).args(&args).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
    }
    assert!(
        Recording::read(&path).is_ok(),
        "a refused command must not touch the capture"
    );

    // A damaged capture is refused by the tool.
    let data = radio_capture::sigmf::data_path(&path).unwrap();
    let mut bytes = std::fs::read(&data).unwrap();
    bytes[100] ^= 1;
    std::fs::write(&data, bytes).unwrap();
    let out = Command::new(rcap).args(["verify", p]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("SHA-512"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// `decode` on known captures: every annotated frame comes out where it is, with its rate,
/// length, CFO, level and SNR, its FCS good and the addresses `synth` put in the header; a
/// frame hit by a burst has a bad FCS, one cut short by the capture's end is not called good,
/// and noise gives nothing.
#[test]
fn decode_reads_the_annotated_frames() {
    let dir = std::env::temp_dir().join(format!("rcap-decode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("known.sigmf-meta");
    let p = path.to_str().unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_rcap"))
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        out.status
            .success()
            .then(|| String::from_utf8(out.stdout).unwrap())
            .ok_or(err)
    };
    let frames = |text: &str| -> Vec<Vec<String>> {
        text.lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(String::from).collect())
            .collect()
    };
    let summary = |text: &str| text.lines().last().unwrap().to_string();
    let backoff = backoff_samples(&RxConfig::new(20e6));
    for (rate, snr) in [
        ("6", 12.0),
        ("9", 14.0),
        ("12", 16.0),
        ("18", 18.0),
        ("24", 22.0),
        ("36", 26.0),
        ("48", 28.0),
        ("54", 30.0),
    ] {
        run(&["synth", p, "8", &snr.to_string(), rate]).unwrap();
        let rec = Recording::read(&path).unwrap();
        let text = run(&["decode", p]).unwrap();
        let got = frames(&text);
        assert_eq!(got.len(), 8, "{text}");
        for (k, (a, g)) in rec.meta.annotations.iter().zip(&got).enumerate() {
            // T1, CFO, level, SNR, rate "Mb/s", length "octets", "FCS" "good", the header.
            let v = |i: usize| g[i].parse::<f64>().unwrap();
            let t1 = a.sample_start as f64 + 192.0 - backoff as f64;
            assert!((v(0) - t1).abs() <= 1.0, "{g:?}");
            let said = a.comment.as_ref().unwrap();
            let cfo: f64 = said
                .split_whitespace()
                .rev()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            // Five standard deviations of a phase over 64 samples from 88 products.
            let sigma =
                20e6 / (64.0 * std::f64::consts::TAU) / (88.0 * 10f64.powf(snr / 10.0)).sqrt();
            assert!((v(1) - cfo).abs() < 5.0 * sigma, "{g:?}: {said}");
            assert!((v(2) + 15.0).abs() < 0.5, "{g:?}");
            assert!((v(3) - snr).abs() < 2.0, "{g:?}: {snr} dB");
            assert_eq!(g[4], rate);
            assert_eq!(g[6], (40 + 7 * k).to_string());
            assert_eq!(
                g[8..].join(" "),
                "FCS good data to 02:00:00:00:00:01 from 02:00:00:00:00:02"
            );
        }
        assert!(summary(&text).contains("8 acquisitions: 8 frames with a good FCS, 0 with"));
    }

    // The last capture's samples, changed: a burst over the third frame's data, the end cut in
    // the middle of the last frame's; and four bits up in 16, as an SDR's samples come.
    let rec = Recording::read(&path).unwrap();
    let clean = rec.to_i16().unwrap();
    let at = |k: usize| rec.meta.annotations[k].sample_start as usize;
    let mut x = clean.clone();
    for (i, s) in x[at(2) + 420..at(2) + 470].iter_mut().enumerate() {
        *s = [(900, -900), (-900, -900), (-900, 900)][i % 3];
    }
    x.truncate(at(7) + 420);
    let write = |x: &[(i16, i16)]| {
        let mut meta = rec.meta.clone();
        meta.annotations.clear();
        Recording::from_i16(meta, x).write(&path).unwrap();
    };
    write(&x);
    let text = run(&["decode", p]).unwrap();
    let got = frames(&text);
    assert_eq!(got.len(), 8, "{text}");
    for (k, g) in got.iter().enumerate() {
        assert_eq!(g.join(" ").contains("FCS good"), k != 2 && k != 7, "{g:?}");
    }
    assert!(summary(&text).contains("6 frames with a good FCS, 2 with a bad one"));
    write(
        &clean
            .iter()
            .map(|s| (s.0 * 16 + 5, s.1 * 16 + 9))
            .collect::<Vec<_>>(),
    );
    let text = run(&["decode", p, "4"]).unwrap();
    assert!(
        summary(&text).contains("8 frames with a good FCS"),
        "{text}"
    );
    assert!(summary(&text).ends_with("; 0 samples beyond the 12-bit ADC"));

    // Noise alone.
    let mut state = 1u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as i16 - 128
    };
    write(&(0..60_000).map(|_| (next(), next())).collect::<Vec<_>>());
    let text = run(&["decode", p]).unwrap();
    assert!(
        summary(&text).contains(" 0 frames with a good FCS"),
        "{text}"
    );

    // Rates that are none, and a capture that is not there.
    for args in [
        vec!["synth", p, "3", "20", "7"],
        vec!["synth", p, "3", "20", "108"],
        vec!["decode", p, "16"],
        vec!["decode", "/nonexistent/x.sigmf-meta"],
    ] {
        assert!(run(&args).is_err(), "{args:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
