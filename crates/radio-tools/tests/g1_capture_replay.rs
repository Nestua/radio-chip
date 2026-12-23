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

    // Numbered frames to send, received 4 bits down with frame 3 and the last lost,
    // frame 5 there twice and frame 6 damaged: the loss is between the first and the last that came.
    let sent = run(&["tx", p, "9", "24", "200", "50"]).unwrap();
    assert!(
        sent.contains("9 test frames") && sent.contains("; 0 values held"),
        "{sent}"
    );
    let rec = Recording::read(&path).unwrap();
    let x = rec.to_i16().unwrap();
    // 200 octets at 24 Mb/s: 17 symbols (16 + 1600 + 6 bits, 96 a symbol).
    let (gap, len) = (1000, 320 + 80 + 17 * 80 + 1);
    let step = (x.len() - gap) / 9;
    assert!(step.abs_diff(gap + len) <= 1, "{step}");
    let loud = |s: &[(i16, i16)]| s.iter().any(|v| v.0 != 0 || v.1 != 0);
    assert!(!loud(&x[..gap]) && loud(&x[gap..gap + 16]));
    let mean = x[gap..gap + len - 1]
        .iter()
        .map(|v| f64::from(v.0).powi(2) + f64::from(v.1).powi(2))
        .sum::<f64>()
        / (len - 1) as f64;
    assert!((10.0 * (mean / 32768f64.powi(2)).log10() + 14.0).abs() < 0.1);
    let frame = |k: usize| x[k * step..k * step + step].to_vec();
    let mut seen: Vec<(i16, i16)> = [0, 1, 2, 4, 5, 5, 6, 7]
        .iter()
        .flat_map(|&k| frame(k))
        .collect();
    // Frame 6 with its last symbols hit: its number is readable, its FCS is bad.
    let hit = 6 * step + gap + len - 300;
    let mut state = 7u32;
    for s in &mut seen[hit..hit + 200] {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let sign = |bit: u32| if state >> bit & 1 == 1 { 9000 } else { -9000 };
        *s = (sign(31), sign(30));
    }
    // Each frame that came half a bit weaker than the one before it.
    for (k, frame) in seen.chunks_mut(step).enumerate() {
        let gain = 2f64.powf(-0.5 * k as f64);
        for s in frame {
            *s = (
                (f64::from(s.0) * gain) as i16,
                (f64::from(s.1) * gain) as i16,
            );
        }
    }
    seen.extend(vec![(0, 0); 2000]);
    write(&seen);
    let text = run(&["decode", p, "4"]).unwrap();
    let numbers: Vec<String> = frames(&text)
        .iter()
        .map(|g| g.join(" ").split("test ").nth(1).unwrap_or("-").to_string())
        .collect();
    assert_eq!(numbers, ["0", "1", "2", "4", "5", "5", "-", "7"]);
    for (k, g) in frames(&text).iter().enumerate() {
        let level: f64 = g[2].parse().unwrap();
        assert!((level + 14.0 + 3.01 * k as f64).abs() < 0.6, "{g:?}");
    }
    assert_eq!(
        summary(&text),
        "# test frames 0 to 7: 6 of 8 came, loss 0.2500"
    );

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
        vec!["tx", p, "3", "7"],
        vec!["tx", p, "3", "6", "39"],
        vec!["tx", p, "3", "6", "4096"],
        vec!["tx", p, "0"],
        vec!["decode", "/nonexistent/x.sigmf-meta"],
    ] {
        assert!(run(&args).is_err(), "{args:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// `listen` says of samples from a pipe, in pieces that cut them, what `decode` says of the file:
/// with a known carrier, with bits dropped, and with the input ending inside a sample.
#[test]
fn listen_says_what_decode_says() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("rcap-listen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("known.sigmf-meta");
    let p = path.to_str().unwrap();
    let rcap = env!("CARGO_BIN_EXE_rcap");
    let text = |out: std::process::Output| {
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        String::from_utf8(out.stdout).unwrap()
    };
    text(
        Command::new(rcap)
            .args(["synth", p, "12", "20", "54"])
            .output()
            .unwrap(),
    );
    // A carrier far too low for the simulated CFO makes the receiver correct a clock error that
    // is not there: wrong, and so visible when it is left out.
    let meta = std::fs::read_to_string(&path).unwrap();
    let with = meta.replace("5805000000", "400000000");
    assert_ne!(meta, with);
    let data = std::fs::read(path.with_extension("sigmf-data")).unwrap();
    let mut lines = Vec::new();
    for (meta, carrier, shift) in [
        (&meta, "5805000000", "0"),
        (&with, "400000000", "0"),
        (&with, "400000000", "2"),
    ] {
        std::fs::write(&path, meta).unwrap();
        let file = text(
            Command::new(rcap)
                .args(["decode", p, shift])
                .output()
                .unwrap(),
        );
        for cut in [0, 3] {
            let mut child = Command::new(rcap)
                .args(["listen", "20000000", carrier, shift])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut pipe = child.stdin.take().unwrap();
            let mut sent = data.clone();
            sent.extend(vec![1u8; cut]);
            let writer = std::thread::spawn(move || {
                sent.chunks(10_007).for_each(|c| pipe.write_all(c).unwrap());
            });
            let live = text(child.wait_with_output().unwrap());
            writer.join().unwrap();
            let rest = live
                .strip_prefix(&file)
                .unwrap_or_else(|| panic!("{live}{file}"));
            assert!(rest.starts_with("# behind the input by at most "), "{rest}");
            assert_eq!(rest.contains("ended inside a sample"), cut > 0, "{rest}");
        }
        lines.push(file);
    }
    assert!(
        lines[0].contains("12 frames with a good FCS"),
        "{}",
        lines[0]
    );
    assert_ne!(lines[0], lines[1]);
    assert_ne!(lines[1], lines[2]);
    // The 12-bit ADC holds -2048 to 2047: two of these four samples are beyond it.
    let four: Vec<u8> = [2047i16, -2048, 2048, 0, 0, -2049, 5, 5]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    std::fs::write(&path, four).unwrap();
    let out = Command::new(rcap)
        .args(["listen", "20000000"])
        .stdin(std::fs::File::open(&path).unwrap())
        .output()
        .unwrap();
    let out = text(out);
    assert!(
        out.contains("# 4 samples") && out.contains("; 2 samples beyond"),
        "{out}"
    );
    let bad = Command::new(rcap).args(["listen", "x"]).output().unwrap();
    assert!(!bad.status.success());
    std::fs::remove_dir_all(&dir).unwrap();
}
