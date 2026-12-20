//! R0-08c, Q22 (the founder, 2026-12-20): detector B for the TDMA slot's search, the STF
//! matched filter with taps of three bits a component, in the integer arithmetic of the RTL.
//!
//! Two references:
//! - the taps against the standard's short training period as OpenOFDM's tables print it,
//!   run as a black box (`tests/fixtures/preamble_openofdm.txt`, ADR 0005), each component
//!   rounded to 3 bits with the largest at ±3;
//! - the integer detector's decisions against the float metric `matched_filter_metric`
//!   written for the measurements (`rxfront slotbq`), on the same samples and taps: the
//!   integer rule is exact, so the two agree except within a rounding of θ_B.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::matched_filter_metric;
use radio_phy::rx_front_fixed::{
    detector_b_taps, detector_b_trace_fixed, FixedRxConfig, B_TAP_BITS, IQ, THETA_B_BITS,
};
use std::f64::consts::PI;

type C = (f64, f64);

const PREAMBLE: &str = include_str!("fixtures/preamble_openofdm.txt");

fn short_period() -> Vec<C> {
    let line = PREAMBLE.lines().find(|l| l.starts_with("short ")).unwrap();
    line.split_whitespace()
        .skip(1)
        .map(|p| {
            let (a, b) = p.split_once(',').unwrap();
            (a.parse().unwrap(), b.parse().unwrap())
        })
        .collect()
}

#[test]
fn the_taps_are_the_standards_short_period_in_three_bits() {
    assert_eq!(B_TAP_BITS, 3);
    let s = short_period();
    assert_eq!(s.len(), 16);
    let max = s
        .iter()
        .fold(0.0f64, |m, v| m.max(v.0.abs()).max(v.1.abs()));
    let k = 3.0 / max;
    let want: Vec<IQ> = s
        .iter()
        .map(|v| ((v.0 * k).round() as i64, (v.1 * k).round() as i64))
        .collect();
    // No component within 0.1 of a rounding edge: the 3-decimal table decides them all.
    for v in &s {
        for c in [v.0 * k, v.1 * k] {
            assert!((c - c.floor() - 0.5).abs() > 0.1, "{c} is near an edge");
        }
    }
    assert_eq!(detector_b_taps().to_vec(), want);
    let energy: i64 = want.iter().map(|q| q.0 * q.0 + q.1 * q.1).sum();
    assert_eq!(energy, 100);
}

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

/// Noise, then packets at −4 to 2 dB SNR (the slot's range) and a CFO, with gaps of noise,
/// scaled to 13-bit integers 15 dB below full scale.
fn scene(rng: &mut Rng, packets: usize) -> Vec<IQ> {
    let mut x = vec![(0.0, 0.0); 700];
    let mut level = 0.0;
    for k in 0..packets {
        let f = frame(rng);
        level = mean_power(&f);
        let snr = (k % 4) as f64 * 2.0 - 4.0;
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
    let x = awgn(&x, 0.0, level, rng);
    let k = 2048.0 * 10f64.powf(-15.0 / 20.0) / mean_power(&x).sqrt();
    x.iter()
        .map(|v| ((v.0 * k).round() as i64, (v.1 * k).round() as i64))
        .collect()
}

#[test]
fn the_integer_detector_is_the_float_metric_on_the_same_samples() {
    assert_eq!(THETA_B_BITS, 10);
    let q: [C; 16] = detector_b_taps().map(|t| (t.0 as f64, t.1 as f64));
    let mut rng = Rng::new(0x08c_b001);
    let (mut fires, mut quiet, mut near) = (0, 0, 0);
    // θ_B 0.325 (the slot's, `rxfront slotbq`) and 0.400 (the whole frame's), at 2^-10.
    for &num in &[333i64, 410] {
        let fx = FixedRxConfig {
            theta_b_num: num,
            ..FixedRxConfig::default()
        };
        let theta = num as f64 / 1024.0;
        for _ in 0..3 {
            let y = scene(&mut rng, 12);
            let yf: Vec<C> = y.iter().map(|v| (v.0 as f64, v.1 as f64)).collect();
            let m = matched_filter_metric(&yf, &q);
            let search = vec![true; y.len()];
            let tr = detector_b_trace_fixed(&y, &search, &fx);
            assert_eq!(tr.len(), y.len());
            for (n, (t, &mn)) in tr.iter().zip(&m).enumerate() {
                if (mn - theta).abs() < 1e-9 {
                    near += 1;
                    continue;
                }
                assert_eq!(
                    t.fire,
                    mn >= theta,
                    "θ_B {num}/2^10, sample {n}: metric {mn}"
                );
                assert_eq!(t.event, t.fire);
                fires += usize::from(t.fire);
                quiet += usize::from(!t.fire && n >= 63);
            }
        }
    }
    println!("{fires} firing samples, {quiet} not, {near} within 1e-9 of θ_B");
    assert!(fires > 500 && quiet > 500, "{fires} {quiet}");
}

#[test]
fn the_search_enable_keeps_samples_from_firing_an_event() {
    let fx = FixedRxConfig {
        theta_b_num: 333,
        ..FixedRxConfig::default()
    };
    let mut rng = Rng::new(0x08c_b002);
    let y = scene(&mut rng, 8);
    let all = detector_b_trace_fixed(&y, &vec![true; y.len()], &fx);
    let search: Vec<bool> = (0..y.len()).map(|n| (n / 400) % 2 == 0).collect();
    let gated = detector_b_trace_fixed(&y, &search, &fx);
    let (mut kept, mut cut) = (0, 0);
    for (n, (a, g)) in all.iter().zip(&gated).enumerate() {
        assert_eq!(a.fire, g.fire, "sample {n}");
        assert_eq!(g.event, a.event && search[n], "sample {n}");
        kept += usize::from(g.event);
        cut += usize::from(a.event && !search[n]);
    }
    assert!(kept > 10 && cut > 10, "{kept} {cut}");
}
