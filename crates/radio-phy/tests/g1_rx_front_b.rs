//! R0-08c, Q25 (the founder, 2026-12-21): detector B inside the receiver front, in both
//! profiles. The front's event is A's or B's, whichever comes; each has its own search enable
//! and threshold, and neither resets the other (A's run, rise and waiver are its own).
//!
//! The reference is each detector alone, as its own gates hold it
//! (`detector_a_trace_search`: `g1_rx_rise`; `detector_b_trace_fixed`: `g1_rx_detector_b`),
//! run here on the same DC-blocked samples the front took. An acquisition clears A's run and
//! waiver inside the front, which A alone does not model, so with A on the events are
//! compared up to the front's first acquisition; B has nothing to clear and is compared over
//! the whole scene.

#![allow(clippy::unwrap_used)]

use radio_phy::channel::{awgn, frequency_offset, mean_power, Rng};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_front::{RxConfig, RISE_WAIVER};
use radio_phy::rx_front_fixed::{
    detector_a_trace_search, detector_b_trace_fixed, FixedRxConfig, RxFrontFixed, IQ,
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

/// Noise, then packets at −4 to 2 dB SNR with a CFO and gaps of noise, as 13-bit integers
/// 15 dB below full scale (`g1_rx_detector_b`'s scenes).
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

/// The front's events, the DC-blocked samples it took, and its first acquisition.
fn front(x: &[IQ], a_on: bool, b_on: bool, fx: FixedRxConfig) -> (Vec<usize>, Vec<IQ>, usize) {
    let mut f = RxFrontFixed::new(RxConfig::new(20e6), fx);
    f.set_search(a_on);
    f.set_search_b(b_on);
    let (mut ev, mut y, mut first) = (Vec::new(), Vec::new(), x.len());
    for (n, s) in x.iter().enumerate() {
        let (acq, t) = f.push_traced((s.0 as i16, s.1 as i16));
        if t.event {
            ev.push(n);
        }
        y.push(t.y);
        if acq.is_some() && first == x.len() {
            first = n;
        }
    }
    (ev, y, first)
}

fn a_events(y: &[IQ], fx: &FixedRxConfig) -> Vec<usize> {
    detector_a_trace_search(
        y,
        &vec![true; y.len()],
        &RxConfig::new(20e6),
        fx,
        RISE_WAIVER,
    )
    .iter()
    .enumerate()
    .filter(|(_, t)| t.event)
    .map(|(n, _)| n)
    .collect()
}

fn b_events(y: &[IQ], fx: &FixedRxConfig) -> Vec<usize> {
    detector_b_trace_fixed(y, &vec![true; y.len()], fx)
        .iter()
        .enumerate()
        .filter(|(_, t)| t.event)
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn b_is_off_from_the_start_until_the_rtl_has_it() {
    // With both enables left as `new` sets them, the front's events are A's alone: B joins
    // the vectors (and so every gate after the front) with `rx_front.sv`'s B.
    let fx = FixedRxConfig::default();
    let mut rng = Rng::new(0x08c_f251);
    let x = scene(&mut rng, 4);
    let mut f = RxFrontFixed::new(RxConfig::new(20e6), fx);
    let mut ev = Vec::new();
    for (n, s) in x.iter().enumerate() {
        if f.push_traced((s.0 as i16, s.1 as i16)).1.event {
            ev.push(n);
        }
    }
    let (a_only, _, _) = front(&x, true, false, fx);
    let (both, _, _) = front(&x, true, true, fx);
    assert_eq!(ev, a_only);
    assert_ne!(ev, both);
}

#[test]
fn with_a_off_the_events_are_bs() {
    let mut rng = Rng::new(0x08c_f252);
    let mut total = 0;
    for &num in &[333i64, 410] {
        let fx = FixedRxConfig {
            theta_b_num: num,
            ..FixedRxConfig::default()
        };
        for _ in 0..3 {
            let x = scene(&mut rng, 8);
            let (ev, y, _) = front(&x, false, true, fx);
            assert_eq!(ev, b_events(&y, &fx), "θ_B {num}");
            total += ev.len();
        }
    }
    assert!(total > 100, "{total}");
}

#[test]
fn with_b_off_the_events_are_as() {
    let fx = FixedRxConfig::default();
    let mut rng = Rng::new(0x08c_f253);
    let mut total = 0;
    for _ in 0..12 {
        let x = scene(&mut rng, 3);
        let (ev, y, first) = front(&x, true, false, fx);
        let want: Vec<usize> = a_events(&y, &fx)
            .into_iter()
            .filter(|&n| n <= first)
            .collect();
        let got: Vec<usize> = ev.into_iter().filter(|&n| n <= first).collect();
        assert_eq!(got, want);
        total += got.len();
    }
    assert!(total > 5, "{total}");
}

#[test]
fn with_both_on_the_events_are_a_or_b() {
    let mut rng = Rng::new(0x08c_f254);
    let (mut total, mut b_only, mut a_only) = (0, 0, 0);
    for &num in &[333i64, 410] {
        let fx = FixedRxConfig {
            theta_b_num: num,
            ..FixedRxConfig::default()
        };
        for _ in 0..12 {
            let x = scene(&mut rng, 3);
            let (ev, y, first) = front(&x, true, true, fx);
            let a: Vec<usize> = a_events(&y, &fx)
                .into_iter()
                .filter(|&n| n <= first)
                .collect();
            let b: Vec<usize> = b_events(&y, &fx)
                .into_iter()
                .filter(|&n| n <= first)
                .collect();
            let mut want: Vec<usize> = a.iter().chain(&b).copied().collect();
            want.sort_unstable();
            want.dedup();
            let got: Vec<usize> = ev.into_iter().filter(|&n| n <= first).collect();
            assert_eq!(got, want, "θ_B {num}");
            total += got.len();
            b_only += b.iter().filter(|n| !a.contains(n)).count();
            a_only += a.iter().filter(|n| !b.contains(n)).count();
        }
    }
    println!(
        "{total} events before the first acquisitions: {a_only} A's alone, {b_only} B's alone"
    );
    assert!(b_only > 5 && a_only > 5, "{a_only} {b_only}");
}
