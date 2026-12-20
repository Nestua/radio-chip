//! R0-08c: detector A gated by an energy rise, as the founder decided on 2026-12-14 (L 48,
//! run 8, θ 0.425, ρ 2 dB; `docs/gates/rx_front.md`).
//!
//! The rule is the one `rxfront rise` measured, with the rise waived for 264 samples after an
//! event (the search window it opens): written out here again from its definition (direct
//! sums, the power ratio in dB), and compared event for event with the float model and with
//! the integer one on the same blocker outputs. The independent reference of the
//! detector as a whole stays the standard's Annex I.1 frame (`g1_annex_i1`).

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::{
    detections, detector_metric, front, short_training_period, RxConfig, AUTOCORR_RUN,
    AUTOCORR_THRESHOLD, RISE_GAP, RISE_LONG, RISE_RATIO, RISE_SHORT,
};
use radio_phy::rx_front_fixed::{
    detector_a_trace_fixed, detector_a_trace_search, FixedRxConfig, IQ, THETA_BITS,
};
use std::f64::consts::PI;

type C = (f64, f64);

fn frame(rng: &mut Rng) -> Vec<C> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    let data: Vec<u8> = (0..40).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    build_ppdu(&data, Rate::R6, 0x5d, &cfg)
        .unwrap()
        .iter()
        .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
        .collect()
}

/// The measured rule: mean power of the last 64 samples ≥ ρ (in dB) over that of the 128
/// ending 16 before them, samples before the stream's start taken as 0; true on a silent
/// long window.
fn rise_db(y: &[C], n: usize) -> f64 {
    let p = |a: isize, b: isize| {
        (a.max(0)..b.max(0))
            .map(|k| y[k as usize].0 * y[k as usize].0 + y[k as usize].1 * y[k as usize].1)
            .sum::<f64>()
    };
    let e = n as isize + 1;
    let ps = p(e - RISE_SHORT as isize, e) / RISE_SHORT as f64;
    let l_end = e - (RISE_SHORT + RISE_GAP) as isize;
    let pl = p(l_end - RISE_LONG as isize, l_end) / RISE_LONG as f64;
    if pl <= 0.0 {
        f64::INFINITY
    } else {
        10.0 * (ps / pl).log10()
    }
}

/// Events of the joint rule over blocker outputs `y` with the float metric `m`; also the
/// samples where the metric is within `eps` of θ or the rise within `eps_db` of ρ (the
/// integer constants and rounding may decide there).
fn reference(y: &[C], m: &[f64], eps: f64, eps_db: f64) -> (Vec<usize>, Vec<usize>) {
    reference_at(y, m, 0.425, &vec![true; y.len()], eps, eps_db)
}

/// [`reference`] at threshold `theta`, counting only the samples with `search` set (Q18: the
/// slot's window; a sample outside it restarts the run, as one that does not fire).
fn reference_at(
    y: &[C],
    m: &[f64],
    theta: f64,
    search: &[bool],
    eps: f64,
    eps_db: f64,
) -> (Vec<usize>, Vec<usize>) {
    let (mut run, mut ev, mut near) = (0, Vec::new(), Vec::new());
    // After an event the rise is waived for its search window (264 samples).
    let mut waive_until = 0;
    // A sample on the boundary moves the run counter's phase for the rest of the stretch
    // the rule holds over: every sample of it counts as near.
    let mut stretch: Vec<usize> = Vec::new();
    let mut stretch_near = false;
    for (n, &mn) in m.iter().enumerate().take(y.len()) {
        let r = rise_db(y, n);
        let rise = r >= 2.0 || n < waive_until;
        let on = search[n];
        let on_edge =
            on && ((mn - theta).abs() < eps || (n >= waive_until && (r - 2.0).abs() < eps_db));
        if on && mn >= theta && rise || on_edge {
            stretch.push(n);
            stretch_near |= on_edge;
        } else {
            if stretch_near {
                near.append(&mut stretch);
            }
            stretch.clear();
            stretch_near = false;
        }
        if on_edge {
            near.push(n);
        }
        if on && mn >= theta && rise {
            run += 1;
            if run >= 8 {
                ev.push(n);
                run = 0;
                waive_until = n + 264;
            }
        } else {
            run = 0;
        }
    }
    if stretch_near {
        near.append(&mut stretch);
    }
    near.sort_unstable();
    near.dedup();
    (ev, near)
}

/// Noise, then packets at 0 to 6 dB SNR and a CFO, with gaps of noise; the noise level fixed.
fn scene(rng: &mut Rng, packets: usize) -> Vec<C> {
    let mut x = vec![(0.0, 0.0); 700];
    let mut level = 0.0;
    for k in 0..packets {
        let f = frame(rng);
        level = mean_power(&f);
        let snr = (k % 4) as f64 * 2.0;
        let a = 10f64.powf(snr / 20.0);
        let f = frequency_offset(
            &f,
            200e3 * (rng.uniform() - 0.5),
            20e6,
            2.0 * PI * rng.uniform(),
        );
        x.extend(f.iter().map(|v| (v.0 * a, v.1 * a)));
        x.extend(vec![(0.0, 0.0); 300 + (rng.uniform() * 400.0) as usize]);
    }
    awgn(&x, 0.0, level, rng)
}

#[test]
fn the_default_is_the_founders_decision() {
    let cfg = RxConfig::new(20e6);
    assert_eq!((AUTOCORR_THRESHOLD, AUTOCORR_RUN), (0.425, 8));
    assert_eq!((cfg.threshold, cfg.run), (0.425, 8));
    assert_eq!((RISE_SHORT, RISE_GAP, RISE_LONG), (64, 16, 128));
    assert!((10.0 * RISE_RATIO.log10() - 2.0).abs() < 1e-12);
    assert_eq!(cfg.rise, Some(RISE_RATIO));
    // The matched filters are not gated.
    let b = cfg.with_detector(radio_phy::rx_front::Detector::MatchedFilter);
    assert_eq!(b.rise, None);
    let fx = FixedRxConfig::default();
    // θ² = 185/2^10 (θ 0.425046, a 10-bit register since Q18), ρ = 1624/2^10 (2.0029 dB):
    // the nearest at or above the decision.
    assert_eq!((fx.theta_num, fx.theta_shift), (185, 10));
    assert_eq!((fx.rho_num, fx.rho_shift), (1624, 10));
}

#[test]
fn the_float_model_is_the_measured_rule() {
    let cfg = RxConfig::new(20e6);
    let mut rng = Rng::new(0x08c_e001);
    let mut events = 0;
    for _ in 0..6 {
        let x = scene(&mut rng, 24);
        let y = front(&x, &cfg);
        let m = detector_metric(&y, &cfg);
        let (want, near) = reference(&y, &m, 1e-9, 1e-9);
        assert!(near.is_empty(), "a sample on the boundary: {near:?}");
        assert_eq!(detections(&x, &cfg), want);
        events += want.len();
    }
    println!("{events} events, all the rule's");
    assert!(events > 100, "too few events to test: {events}");
}

#[test]
fn a_steady_preamble_does_not_fire_without_a_rise() {
    // Noise, then the short training period repeated at the noise's power: the
    // autocorrelation is high from the switch on, the power does not rise, so no event;
    // without the check, events all along. A step of 3 dB later fires once the short window
    // has risen by 2 dB (and, the rise waived after each event, the steady signal goes on
    // firing: an acquisition would end that).
    let stf = short_training_period();
    let p = stf.iter().map(|v| v.0 * v.0 + v.1 * v.1).sum::<f64>() / 16.0;
    let mut rng = Rng::new(0x08c_e004);
    let mut x = awgn(&vec![(0.0, 0.0); 1000], 0.0, p, &mut rng);
    x.extend((0..3000).map(|n| stf[n % 16]));
    let cfg = RxConfig::new(20e6);
    assert_eq!(detections(&x, &cfg), Vec::<usize>::new());
    let off = RxConfig {
        rise: None,
        ..cfg.clone()
    };
    assert!(detections(&x, &off).len() > 100);
    let a = 10f64.powf(3.0 / 20.0);
    let y: Vec<C> = x
        .iter()
        .enumerate()
        .map(|(n, v)| if n < 2500 { *v } else { (v.0 * a, v.1 * a) })
        .collect();
    let ev = detections(&y, &cfg);
    assert!(!ev.is_empty() && ev[0] > 2500 && ev[0] < 2564, "{ev:?}");
    assert!(ev.windows(2).all(|w| w[1] - w[0] == 8), "{ev:?}");
}

#[test]
fn the_integer_rule_is_the_float_one_on_the_same_samples() {
    // Detector A alone on 13-bit blocker outputs: integer and float events agree except where
    // the float metric or rise lies within a rounding of its threshold.
    let cfg = RxConfig::new(20e6);
    let fx = FixedRxConfig::default();
    let mut rng = Rng::new(0x08c_e002);
    let (mut events, mut differ) = (0, 0);
    for _ in 0..6 {
        let x = scene(&mut rng, 24);
        let k = 2048.0 * 10f64.powf(-15.0 / 20.0) / mean_power(&x).sqrt();
        let y: Vec<IQ> = x
            .iter()
            .map(|v| ((v.0 * k).round() as i64, (v.1 * k).round() as i64))
            .collect();
        let yf: Vec<C> = y.iter().map(|v| (v.0 as f64, v.1 as f64)).collect();
        let m = radio_phy::rx_front::autocorrelation_metric(&yf, 48);
        // θ² 185/2^10 is θ + 4.6·10⁻⁵, ρ 1624/2^10 is 2.0029 dB.
        let (want, near) = reference(&yf, &m, 1e-3, 0.01);
        let got: Vec<usize> = detector_a_trace_fixed(&y, &cfg, &fx)
            .iter()
            .enumerate()
            .filter(|(_, t)| t.event)
            .map(|(n, _)| n)
            .collect();
        events += want.len();
        if got != want {
            // Only near the boundary: every differing event lies in a stretch with a sample on
            // it.
            let only: Vec<usize> = got
                .iter()
                .filter(|e| !want.contains(e))
                .chain(want.iter().filter(|e| !got.contains(e)))
                .copied()
                .collect();
            for e in &only {
                assert!(
                    near.binary_search(e).is_ok(),
                    "event {e} differs away from the boundary"
                );
            }
            differ += only.len();
        }
    }
    println!("{events} events, {differ} differing near the boundary");
    assert!(events > 100);
    // Each differing event is explained above; a sample on the edge moves every later event
    // of its stretch, so they come in groups.
    assert!(differ * 20 <= events, "{differ} of {events}");
}

#[test]
fn a_settable_threshold_and_a_search_window_follow_the_written_out_rule() {
    // Q18 (the founder, 2026-12-20): θ² a register of THETA_BITS bits at 2^-10, and a search
    // enable a sample at a time. At θ from the slot's 0.265 to above the shipped 0.425, with
    // windows of 400 samples searched in 2000 (the slot's gating, `rxfront slot`), the integer
    // events are the rule's except within a rounding of θ or ρ.
    let cfg = RxConfig::new(20e6);
    assert_eq!(THETA_BITS, 10);
    let mut rng = Rng::new(0x08c_e018);
    let (mut events, mut differ, mut gated) = (0, 0, 0);
    for &num in &[72i64, 93, 126, 185, 256] {
        let fx = FixedRxConfig {
            theta_num: num,
            theta_shift: 10,
            ..FixedRxConfig::default()
        };
        let theta = (num as f64 / 1024.0).sqrt();
        let x = scene(&mut rng, 16);
        let k = 2048.0 * 10f64.powf(-15.0 / 20.0) / mean_power(&x).sqrt();
        let y: Vec<IQ> = x
            .iter()
            .map(|v| ((v.0 * k).round() as i64, (v.1 * k).round() as i64))
            .collect();
        let yf: Vec<C> = y.iter().map(|v| (v.0 as f64, v.1 as f64)).collect();
        let m = radio_phy::rx_front::autocorrelation_metric(&yf, 48);
        let search: Vec<bool> = (0..y.len()).map(|n| n % 2000 < 400).collect();
        let (all, _) = reference_at(&yf, &m, theta, &vec![true; y.len()], 1e-3, 0.01);
        let (want, near) = reference_at(&yf, &m, theta, &search, 1e-3, 0.01);
        gated += all.len() - want.len().min(all.len());
        let got: Vec<usize> = detector_a_trace_search(&y, &search, &cfg, &fx, 264)
            .iter()
            .enumerate()
            .filter(|(_, t)| t.event)
            .map(|(n, _)| n)
            .collect();
        events += want.len();
        let only: Vec<usize> = got
            .iter()
            .filter(|e| !want.contains(e))
            .chain(want.iter().filter(|e| !got.contains(e)))
            .copied()
            .collect();
        for e in &only {
            assert!(
                near.binary_search(e).is_ok(),
                "θ² {num}/2^10: event {e} differs away from the boundary"
            );
            assert!(
                search[*e],
                "θ² {num}/2^10: an event outside the window at {e}"
            );
        }
        differ += only.len();
    }
    println!("{events} events in the windows, {gated} the windows removed, {differ} differing near the boundary");
    assert!(events > 50 && gated > 50, "{events} {gated}");
    assert!(differ * 20 <= events, "{differ} of {events}");
}

#[test]
fn a_second_packet_needs_its_own_rise_or_a_gap() {
    // Two packets of one power at 20 dB. Within RIFS (2 µs) the second does not rise over
    // the first and opens no search; after a 2.4 GHz SIFS (10 µs) the reference window holds
    // only a few samples of the first and it rises. Without the rise check both are acquired.
    use radio_phy::rx_front::acquisitions;
    let cfg = RxConfig::new(20e6);
    let off = RxConfig {
        rise: None,
        ..cfg.clone()
    };
    let mut rng = Rng::new(0x08c_e003);
    let (mut rifs, mut sifs, mut rifs_off) = (0, 0, 0);
    for k in 0..40 {
        let f = frame(&mut rng);
        let gap = if k % 2 == 0 { 40 } else { 200 };
        let mut x = vec![(0.0, 0.0); 500];
        x.extend_from_slice(&f);
        x.extend(vec![(0.0, 0.0); gap]);
        let second = x.len();
        x.extend_from_slice(&f);
        x.extend(vec![(0.0, 0.0); 400]);
        let x = awgn(&x, 20.0, mean_power(&f), &mut rng);
        let got = |c: &RxConfig| {
            acquisitions(&x, c)
                .iter()
                .any(|a| a.fft_start.abs_diff(second + 188) <= 1)
        };
        if gap == 40 {
            rifs += usize::from(got(&cfg));
            rifs_off += usize::from(got(&off));
        } else {
            sifs += usize::from(got(&cfg));
        }
    }
    println!("second packet acquired of 20: RIFS {rifs} (without the rise {rifs_off}), SIFS 10 µs {sifs}");
    assert_eq!(rifs, 0);
    assert!(rifs_off >= 19 && sifs >= 19);
}

#[test]
fn an_acquisition_ends_the_waiver() {
    // A frame 3 dB over a steady tone of its own power: the frame rises, is acquired, and the
    // acquisition ends the waiver; the tone alone keeps firing but does not rise, so no search
    // opens after it — in the float and the integer receiver alike. (Without the rise check,
    // or with the waiver left running, the tone reopens a search at once.)
    use radio_phy::channel::add_tone;
    use radio_phy::rx_front::RxFront;
    use radio_phy::rx_front_fixed::{to_adc, RxFrontFixed, ADC_FULL_SCALE};
    let mut rng = Rng::new(0x08c_e005);
    let (mut acquired, mut reopened_f, mut reopened_i) = (0, 0, 0);
    for _ in 0..10 {
        let f = frame(&mut rng);
        let p = mean_power(&f);
        let mut x = vec![(0.0, 0.0); 600];
        x.extend_from_slice(&f);
        x.extend(vec![(0.0, 0.0); 2500]);
        let x = add_tone(&x, p, 1.3e6, 20e6, 2.0 * PI * rng.uniform());
        let x = awgn(&x, 25.0, p, &mut rng);
        let adc = to_adc(&x, f64::from(ADC_FULL_SCALE) * 0.1 / (2.0 * p).sqrt());
        let xf: Vec<C> = adc
            .iter()
            .map(|v| (f64::from(v.0), f64::from(v.1)))
            .collect();
        let mut rf = RxFront::new(RxConfig::new(20e6));
        let mut ri = RxFrontFixed::new(RxConfig::new(20e6), FixedRxConfig::default());
        let (mut af, mut ai) = (None, None);
        for (n, (s, a)) in xf.iter().zip(&adc).enumerate() {
            if rf.push(*s).is_some() {
                af = Some(n);
            }
            if ri.push(*a).is_some() {
                ai = Some(n);
            }
            // From well after the acquisition (its last search closed) to the end.
            if af.is_some_and(|d| n > d) {
                reopened_f += usize::from(rf.searching());
            }
            if ai.is_some_and(|d| n > d) {
                reopened_i += usize::from(ri.searching());
            }
        }
        assert_eq!(af, ai, "float and integer acquire at the same sample");
        acquired += usize::from(af.is_some());
    }
    println!("{acquired} of 10 acquired; samples searching after: float {reopened_f}, integer {reopened_i}");
    assert!(acquired >= 9);
    assert_eq!((reopened_f, reopened_i), (0, 0));
}
