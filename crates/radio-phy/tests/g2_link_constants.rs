//! G2 for the tracker's constants over T > 1 transceivers (R0-17 gate 3b,
//! `docs/gates/rx_track.md`): the pair sums cut before their products against the exact
//! `link_tracker_constants`, over random links of 2 to 6 transceivers.

use radio_phy::channel::Rng;
use radio_phy::rx_ofdm_fixed::{link_tracker_constants, FixedLink, FixedOfdmConfig};

/// A link of `t` transceivers whose pilot gains spread over `spread` octaves below 2^15 (the
/// weak pilots of a faded subcarrier), with Σg about 13 times a pilot's mean.
fn link(rng: &mut Rng, t: usize, spread: f64) -> FixedLink {
    let mut gains = Vec::new();
    let mut total = 0f64;
    for _ in 0..t {
        let mut g = [0i64; 4];
        for v in g.iter_mut() {
            let x = (2f64.powf(15.0 - rng.uniform() * spread)).floor() as i64;
            *v = x.clamp(0, (1 << 15) - 1);
            total += *v as f64;
        }
        gains.push(g);
    }
    FixedLink {
        hs: Vec::new(),
        transceiver: (0..t).collect(),
        weight: vec![1; t],
        shift: 0,
        gain: [0; 64],
        gain_sum: ((total / 4.0) * 13.0 * (0.5 + rng.uniform())) as i64,
        pilot_gains: gains,
    }
}

/// The differences of the cut constants from the exact ones: (cases with any difference, the
/// largest |Δ| of outer, inner, variance, the largest relative |Δ| of the two coefficients).
fn compare(bits: u32, float: bool, n: usize) -> (usize, [i64; 3], f64) {
    let fx = FixedOfdmConfig::default();
    let mut rng = Rng::new(0x3b_c0de);
    let (mut differ, mut worst, mut rel) = (0usize, [0i64; 3], 0f64);
    for k in 0..n {
        let l = link(&mut rng, 2 + k % 5, [2.0, 8.0, 15.0][k % 3]);
        let a = link_tracker_constants(&l, &fx);
        let cut = FixedOfdmConfig {
            link_s_bits: Some(bits),
            link_float: float,
            ..fx
        };
        let b = link_tracker_constants(&l, &cut);
        let d = [
            (a.outer - b.outer).abs(),
            (a.inner - b.inner).abs(),
            (a.variance - b.variance).abs(),
        ];
        if d.iter().any(|&x| x != 0) {
            differ += 1;
        }
        for (w, x) in worst.iter_mut().zip(d) {
            *w = (*w).max(x);
        }
        for (x, y) in [(a.outer, d[0]), (a.inner, d[1])] {
            if x > 0 {
                rel = rel.max(y as f64 / x as f64);
            }
        }
    }
    (differ, worst, rel)
}

#[test]
fn the_cut_constants_against_the_exact() {
    for (bits, float) in [12, 14, 16, 18, 20, 24]
        .map(|b| (b, false))
        .into_iter()
        .chain([12, 14, 16, 18, 20].map(|b| (b, true)))
    {
        let (differ, worst, rel) = compare(bits, float, 20_000);
        let how = if float { "every factor" } else { "S" };
        // The form gate 3b's RTL takes (docs/gates/rx_channel.md): within one LSB.
        if float && bits == 16 {
            assert!(
                worst.iter().all(|&w| w <= 1),
                "16 bits per factor: {worst:?}"
            );
        }
        println!(
            "{how} cut to {bits} bits: {differ} of 20000 links differ; largest |Δ| outer {} inner {} \
             variance {}; largest relative coefficient Δ {:.2e}",
            worst[0], worst[1], worst[2], rel
        );
    }
}

/// The rails of the per-factor form against the exact constants, with Σg at its largest
/// (52 gains of 2^15 − 1): weak pilots (no right shift, the variance at its cap) and every
/// pilot at 2^15 − 1 (d near its top).
#[test]
fn the_rails_of_the_per_factor_form() {
    let fx = FixedOfdmConfig::default();
    let cut = FixedOfdmConfig {
        link_s_bits: Some(16),
        link_float: true,
        ..fx
    };
    for (t, g) in (2..=6).flat_map(|t| [(t, 1), (t, (1 << 15) - 1)]) {
        let l = FixedLink {
            hs: Vec::new(),
            transceiver: (0..t).collect(),
            weight: vec![1; t],
            shift: 0,
            gain: [0; 64],
            gain_sum: 52 * ((1 << 15) - 1),
            pilot_gains: vec![[g; 4]; t],
        };
        let (a, b) = (
            link_tracker_constants(&l, &fx),
            link_tracker_constants(&l, &cut),
        );
        if g == 1 {
            let cap = radio_phy::rx_ofdm_fixed::variance_max(&fx) as i64;
            assert_eq!(a.variance, cap, "T {t} g {g}");
        }
        assert_ne!(a, Default::default(), "T {t} g {g}: no constants");
        // At most one LSB, as over the random links.
        for (x, y) in [
            (a.outer, b.outer),
            (a.inner, b.inner),
            (a.variance, b.variance),
        ] {
            assert!((x - y).abs() <= 1, "T {t} g {g}: {a:?} against {b:?}");
        }
    }
}
