//! R0-08c: detector A gated by an energy rise, as the founder decided on 2026-12-14 (L 48,
//! run 8, θ 0.425, ρ 2 dB; `docs/gates/rx_front.md`).
//!
//! The rule is the one `rxfront rise` measured: written out here again from its definition
//! (direct sums, the power ratio in dB), and compared event for event with the float model
//! and with the integer one on the same blocker outputs. The independent reference of the
//! detector as a whole stays the standard's Annex I.1 frame (`g1_annex_i1`).

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::{
    detections, detector_metric, front, short_training_period, RxConfig, AUTOCORR_RUN,
    AUTOCORR_THRESHOLD, RISE_GAP, RISE_LONG, RISE_RATIO, RISE_SHORT,
};
use radio_phy::rx_front_fixed::{detector_a_trace_fixed, FixedRxConfig, IQ};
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
    let (mut run, mut ev, mut near) = (0, Vec::new(), Vec::new());
    // A sample on the boundary moves the run counter's phase for the rest of the stretch
    // the rule holds over: every sample of it counts as near.
    let mut stretch: Vec<usize> = Vec::new();
    let mut stretch_near = false;
    for (n, &mn) in m.iter().enumerate().take(y.len()) {
        let r = rise_db(y, n);
        let on_edge = (mn - 0.425).abs() < eps || (r - 2.0).abs() < eps_db;
        if mn >= 0.425 && r >= 2.0 || on_edge {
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
        if mn >= 0.425 && r >= 2.0 {
            run += 1;
            if run >= 8 {
                ev.push(n);
                run = 0;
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
    // θ² = 11840/2^16 (θ 0.425046), ρ = 1624/2^10 (2.0029 dB): at or above the decision,
    // the nearest with 5 set bits each.
    assert_eq!((fx.theta_num, fx.theta_shift), (11840, 16));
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
    // The short training period repeated from the first sample at a constant power: the
    // autocorrelation is high throughout; the power rises from the silence before the stream
    // only, so events at the start alone; without the check, events all along.
    let stf = short_training_period();
    let x: Vec<C> = (0..4000).map(|n| stf[n % 16]).collect();
    let cfg = RxConfig::new(20e6);
    let ev = detections(&x, &cfg);
    assert!(!ev.is_empty() && ev.iter().all(|&e| e < 208), "{ev:?}");
    let off = RxConfig {
        rise: None,
        ..cfg.clone()
    };
    assert!(detections(&x, &off).len() > 100);
    // A step of 3 dB in it fires once the short window has risen by 2 dB.
    let a = 10f64.powf(3.0 / 20.0);
    let y: Vec<C> = x
        .iter()
        .enumerate()
        .map(|(n, v)| if n < 2000 { *v } else { (v.0 * a, v.1 * a) })
        .collect();
    let ev: Vec<usize> = detections(&y, &cfg)
        .into_iter()
        .filter(|&e| e >= 208)
        .collect();
    assert!(!ev.is_empty() && ev[0] > 2000 && ev[0] < 2064, "{ev:?}");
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
        // θ² 11840/2^16 is θ + 4.6·10⁻⁵, ρ 1624/2^10 is 2.0029 dB.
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
