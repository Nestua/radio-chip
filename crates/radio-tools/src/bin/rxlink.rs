//! `rxlink` — packet error rate of the receivers over N chains on T transceivers (R0-17): the
//! loss of the integer data path with the default words against the float receiver, and the
//! diversity gain, through static TGn channels. A measurement for `docs/gates/rx_ofdm.md`;
//! multi-threaded.
//!
//! Usage: `cargo run -q --release -p radio-tools --bin rxlink -- [frames per point] [S bits]
//! [float]`
//!
//!        `rxlink search [frames per point]`: the closed loop with detector A's search summed
//! over the chains (Q26), see [`search`]; `rxlink ceiling [frames per point]`: the same frames
//! behind a perfect front, see [`ceiling`]; `rxlink masters [frames per point]`: with the strongest
//! chain as the master, `rxlink event [frames per point]`: chosen by the front, see [`masters`];
//! `rxlink weights [frames per point]`: chains combined by what each hears, see [`weights`];
//! `rxlink noise [million samples]`: their false alarms, see [`noise`]; `rxlink hard [frames per
//! point]`: that choice with unequal chains, longer frames, eight chains and Doppler, see [`hard`].
//!
//! `S bits`: the tracker's constants over T > 1 with the pair sums cut to that many bits
//! (`FixedOfdmConfig::link_s_bits`, R0-17 gate 3b's G2); absent, not cut. `float`: every
//! factor to that many bits by its own shift (`link_float`).
//!
//! Each frame: 1000 octets, one clock offset for the link (uniform in ±40 ppm: the chains
//! share the reference clock, ADR 0009 as decided 2026-12-14), each chain its own static TGn D
//! channel and noise at the stated SNR (per chain, against the frame's power), each
//! transceiver its own phase (a random start, wandering 0.002 rad a sample). The carrier
//! offset is taken out before (as the front does; not modelled here) and the FFT window's
//! place is known (the front over N chains is not built yet): this measures the data path.
//! One gain for the link puts the chains' mean power at −12 dBFS of the 12-bit ADC; the float
//! and the integer receiver decode the same samples, each tracker started from the clock
//! offset. The SNR is per chain: N chains collect N times the energy, so the gain over one
//! chain is the array's 10·log₁₀N plus what diversity takes out of the fading. The loss is
//! the data path's alone: the front's (rotator, DC removal, acquisition) is not in it.

use std::process::ExitCode;
use std::sync::OnceLock;

use radio_phy::channel::{
    add_tone, awgn, doppler_hz, frequency_offset, mean_power, resample, tgn_taps, Doppler,
    Multipath, Rng, TgnModel,
};
use radio_phy::ofdm::IfftConfig;
use radio_phy::ppdu::{build_ppdu, Rate};
use radio_phy::rx_data::{DataTiming, RxDataSchedule};
use radio_phy::rx_data_fixed::{RxDataEnd, RxDataEvent};
use radio_phy::rx_front::{backoff_samples, RxConfig};
use radio_phy::rx_front_fixed::{
    handoff_fixed, to_adc, FixedRxConfig, HandoffConfig, MasterBy, RxFrontFixed, ADC_FULL_SCALE, IQ,
};
use radio_phy::rx_handoff::{run_handoff_link, HandoffTiming};
use radio_phy::rx_ofdm::{decode_ppdu_transceivers, RxOfdmConfig, Tracking};
use radio_phy::rx_ofdm_fixed::{
    clock_ratio, decode_ppdu_link, to_fixed, FixedOfdmConfig, FixedTracking, LinkWeight,
};

type C = (f64, f64);

const FS: f64 = 20e6;
/// The 12-bit ADC's full scale. The samples go to the integer receiver as the ADC gives them,
/// in its 13-bit input word with one bit to spare (`in_bits` 13, `in_shift` 1), as the
/// hand-off of ADR 0008 does; the float receiver gets the same integers.
const FULL: f64 = 2048.0;

/// The cut of the tracker's link constants (the second argument).
static S_BITS: OnceLock<Option<u32>> = OnceLock::new();
/// `link_float` (the third argument `float`).
static FLOAT: OnceLock<bool> = OnceLock::new();

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

fn par<T: Send>(f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let n = threads();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..n)
            .map(|i| {
                s.spawn({
                    let f = &f;
                    move || f(i)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    })
}

/// SplitMix64's output function (as `rxper`): a frame's seed from the point's and its number.
fn mix(a: u64, b: u64) -> u64 {
    let mut z = a
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(b)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn frame(psdu: &[u8], rate: Rate) -> Vec<C> {
    let cfg = IfftConfig::tx_default();
    let scale = 1.0 / f64::from(1u32 << cfg.data.frac_bits());
    build_ppdu(psdu, rate, 0x5d, &cfg)
        .map(|f| {
            f.iter()
                .map(|s| (s.re as f64 * scale, s.im as f64 * scale))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the float and the integer receiver return frame `number`'s PSDU.
fn one(rate: Rate, groups: &[usize], snr: f64, seed: u64, number: u64) -> (bool, bool) {
    let mut rng = Rng::new(mix(seed, number));
    let psdu: Vec<u8> = (0..1000).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    let f = frame(&psdu, rate);
    let power = mean_power(&f);
    let mut x = f.clone();
    x.extend(vec![(0.0, 0.0); 200]);
    let ppm = (rng.uniform() * 2.0 - 1.0) * 40.0;
    let x = resample(&x, ppm);
    let n_tx = groups.iter().max().map_or(1, |m| m + 1);
    let walks: Vec<(f64, u64)> = (0..n_tx)
        .map(|_| (std::f64::consts::TAU * rng.uniform(), rng.next_u64()))
        .collect();
    let ys: Vec<Vec<C>> = groups
        .iter()
        .map(|&t| {
            let y = Multipath::new(
                tgn_taps(TgnModel::D, false),
                Doppler::Static,
                1,
                FS,
                &mut rng,
            )
            .apply(&x);
            let (start, s) = walks[t];
            let mut walk = Rng::new(s);
            let mut a = start;
            let y: Vec<C> = y
                .iter()
                .map(|v| {
                    a += 0.002 * walk.gaussian();
                    (v.0 * a.cos() - v.1 * a.sin(), v.0 * a.sin() + v.1 * a.cos())
                })
                .collect();
            awgn(&y, snr, power, &mut rng)
        })
        .collect();
    // One gain for the link: the chains' mean power over the frame at −12 dBFS.
    let span = f.len().min(ys[0].len());
    let mean = ys.iter().map(|y| mean_power(&y[..span])).sum::<f64>() / ys.len() as f64;
    let k = (10f64.powf(-1.2) / mean).sqrt();
    let zs: Vec<Vec<IQ>> = ys
        .iter()
        .map(|y| {
            let s: Vec<C> = y.iter().map(|v| (v.0 * k, v.1 * k)).collect();
            to_fixed(&s, FULL, 12)
        })
        .collect();
    // The float receiver on the same quantised samples.
    let yq: Vec<Vec<C>> = zs
        .iter()
        .map(|z| z.iter().map(|v| (v.0 as f64, v.1 as f64)).collect())
        .collect();
    let yr: Vec<&[C]> = yq.iter().map(|y| y.as_slice()).collect();
    let zr: Vec<&[IQ]> = zs.iter().map(|z| z.as_slice()).collect();
    // T1's window: 160 + 32 samples after the frame's start, 4 back into the guard.
    let fft_start = 160 + 32 - 4;
    let cfg = RxOfdmConfig::default();
    let fx = FixedOfdmConfig {
        link_s_bits: S_BITS.get().copied().flatten(),
        link_float: FLOAT.get().copied().unwrap_or(false),
        ..FixedOfdmConfig::default()
    };
    let fl = decode_ppdu_transceivers(
        &yr,
        groups,
        fft_start,
        &cfg,
        Tracking::from_clock_offset(ppm),
    )
    .is_ok_and(|d| d.psdu == psdu);
    let it = decode_ppdu_link(
        &zr,
        groups,
        fft_start,
        &cfg,
        &fx,
        FixedTracking::from_clock_offset(ppm, &fx),
    )
    .is_ok_and(|d| d.psdu == psdu);
    (fl, it)
}

/// PER of the float and the integer receiver at one point.
fn per(rate: Rate, groups: &[usize], snr: f64, frames: usize, seed: u64) -> (f64, f64) {
    let n = threads();
    let r = par(|t| {
        let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
        for k in (t..frames).step_by(n) {
            let (fl, it) = one(rate, groups, snr, seed, k as u64);
            a += usize::from(!fl);
            b += usize::from(!it);
            c += 1;
        }
        (a, b, c)
    });
    // Over the frames actually run: a thread that panicked must not lower the PER.
    let (a, b, c) = r
        .iter()
        .fold((0, 0, 0), |s, v| (s.0 + v.0, s.1 + v.1, s.2 + v.2));
    if c != frames {
        eprintln!("rxlink: {c} of {frames} frames run");
    }
    let c = c.max(1) as f64;
    (a as f64 / c, b as f64 / c)
}

/// SNR at 10 % PER, interpolated in log PER.
fn crossing(points: &[(f64, f64)]) -> Option<f64> {
    points.windows(2).find_map(|w| {
        let ((s0, p0), (s1, p1)) = (w[0], w[1]);
        (p0 > 0.1 && p1 <= 0.1).then(|| {
            let (l0, l1) = (p0.log10(), p1.max(1e-4).log10());
            s0 + (s1 - s0) * (l0 + 1.0) / (l0 - l1)
        })
    })
}

/// The searches compared: name, chains summed, θ² and ρ as numerators over 2^10, θ_B's.
/// 1023 puts detector B out of the way. (N, ρ, θ) of the summed ones from `rxfront chains`.
const SEARCHES: [(&str, usize, i64, i64, i64); 6] = [
    ("A", 1, 185, 1624, 1023),
    ("A,B", 1, 185, 1624, 410),
    ("2A", 2, 126, 1289, 1023),
    ("2A,B", 2, 126, 1289, 410),
    ("4A", 4, 50, 1289, 1023),
    ("4A,B", 4, 50, 1289, 410),
];

/// The channel filter the thresholds were set behind (`rxfront`'s `lowpass(0.415, 65)`):
/// Hamming-windowed sinc, ±8.3 MHz at 20 MHz.
fn channel_filter() -> Vec<f64> {
    let w = std::f64::consts::TAU * 0.415;
    let h: Vec<f64> = (0..65)
        .map(|i| {
            let t = f64::from(i) - 32.0;
            let sinc = if i == 32 { w } else { (w * t).sin() / t };
            sinc * (0.54 - 0.46 * (std::f64::consts::TAU * f64::from(i) / 64.0).cos())
        })
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter().map(|v| v / sum).collect()
}

/// `x` through `h`, zeros before the first sample; as long as `x`.
fn filtered(x: &[C], h: &[f64]) -> Vec<C> {
    (0..x.len())
        .map(|n| {
            h.iter()
                .zip(x[..=n].iter().rev())
                .fold((0.0, 0.0), |a, (c, v)| (a.0 + c * v.0, a.1 + c * v.1))
        })
        .collect()
}

/// The carrier of [`search`]'s frames, Hz.
const CARRIER: f64 = 5.8e9;
/// Where [`search`]'s four chains sit: two on each transceiver.
const FOUR: [usize; 4] = [0, 1, 0, 1];
/// Eight chains' transceivers: four of two chains each.
const EIGHT: [usize; 8] = [0, 1, 2, 3, 0, 1, 2, 3];

/// The transceiver of each of `chains` chains.
fn transceivers(chains: usize) -> &'static [usize] {
    if chains > FOUR.len() {
        &EIGHT[..chains.min(EIGHT.len())]
    } else {
        &FOUR[..chains]
    }
}
/// [`search`]'s sections: name, rate, octets, TGn D a chain (or AWGN), SNRs.
type Section = (&'static str, Rate, usize, bool, &'static [f64]);
const LOW: &[f64] = &[-6.0, -4.0, -3.0, -2.0, -1.0, 0.0, 2.0, 4.0];
const SECTIONS: [Section; 4] = [
    ("6 Mb/s, 60 octets, AWGN", Rate::R6, 60, false, LOW),
    ("6 Mb/s, 60 octets, TGn D a chain", Rate::R6, 60, true, LOW),
    (
        "6 Mb/s, 1000 octets, AWGN",
        Rate::R6,
        1000,
        false,
        &[-3.0, 0.0, 3.0],
    ),
    (
        "24 Mb/s, 1000 octets, TGn D a chain",
        Rate::R24,
        1000,
        true,
        &[3.0, 6.0, 9.0, 12.0],
    ),
];

/// The seed of [`search`]'s section `si`, SNR `ki`.
fn section_seed(si: usize, ki: usize) -> u64 {
    (si * 100 + ki) as u64 + 9000
}

/// One frame of [`search`] at the four ADCs, and what a perfect front would know of it.
struct Scene {
    psdu: Vec<u8>,
    adc: Vec<Vec<(i16, i16)>>,
    /// The frame's first sample behind the channel filter.
    start: usize,
    ppm: f64,
}

/// The scene of one frame (the SNR is chain 0's).
fn scene(rate: Rate, octets: usize, tgn: bool, snr: f64, seed: u64) -> Scene {
    scene_with(rate, octets, tgn, snr, seed, 500, None)
}

/// [`scene`] behind at least `least_lead` samples of noise, with a CW tone of its own random
/// phase on every chain: its power over the noise's in 20 MHz (dB) and its frequency (Hz),
/// from the first sample to the last, before the channel filter.
fn scene_with(
    rate: Rate,
    octets: usize,
    tgn: bool,
    snr: f64,
    seed: u64,
    least_lead: usize,
    tone: Option<(f64, f64)>,
) -> Scene {
    let around = Around::default();
    scene_around(rate, octets, tgn, snr, seed, least_lead, tone, &around)
}

/// What [`hard`] changes around a scene's chains; the default is [`scene`]'s own.
#[derive(Clone, Copy)]
struct Around {
    chains: usize,
    /// The whole scene's level against [`scene`]'s, dB.
    level_db: f64,
    /// Chain 0's and chain 1's gain behind the noise (an AGC's), dB.
    gain_db: [f64; 2],
    /// Chain 0's and chain 1's noise over the stated SNR's, dB.
    noise_db: [f64; 2],
    /// A chain whose ADC gives nothing.
    dead: Option<usize>,
    /// A chain that hears no signal: (chain, its noise in steps of the ADC (rms an axis), a tone
    /// on subcarrier 9 in steps).
    deaf: Option<(usize, f64, f64)>,
    doppler: Doppler,
}

impl Default for Around {
    fn default() -> Self {
        Around {
            chains: 4,
            level_db: 0.0,
            gain_db: [0.0; 2],
            noise_db: [0.0; 2],
            dead: None,
            deaf: None,
            doppler: Doppler::Static,
        }
    }
}

/// [`scene_with`] with the chains as [`Around`] has them.
#[allow(clippy::too_many_arguments)]
fn scene_around(
    rate: Rate,
    octets: usize,
    tgn: bool,
    snr: f64,
    seed: u64,
    least_lead: usize,
    tone: Option<(f64, f64)>,
    around: &Around,
) -> Scene {
    let mut rng = Rng::new(seed);
    let psdu: Vec<u8> = (0..octets).map(|_| (rng.next_u64() & 0xff) as u8).collect();
    let f = frame(&psdu, rate);
    let p = mean_power(&f);
    let lead = least_lead + (rng.uniform() * 64.0) as usize;
    let mut x = vec![(0.0, 0.0); lead];
    x.extend_from_slice(&f);
    x.extend(vec![(0.0, 0.0); 400]);
    let ppm = (rng.uniform() * 2.0 - 1.0) * 40.0;
    let x = frequency_offset(&resample(&x, ppm), ppm * 1e-6 * CARRIER, FS, 2.0);
    let gain = f64::from(ADC_FULL_SCALE) * 10f64.powf(-12.0 / 20.0) / p.sqrt();
    let h = channel_filter();
    let len = match around.doppler {
        Doppler::Static => 1,
        _ => x.len(),
    };
    let mut adc: Vec<Vec<(i16, i16)>> = (0..around.chains)
        .map(|c| {
            let own = |of: &[f64; 2]| of.get(c).copied().unwrap_or(0.0);
            let snr = snr - own(&around.noise_db);
            let on = f64::from(u8::from(around.dead != Some(c)));
            let gain = on * gain * 10f64.powf((around.level_db + own(&around.gain_db)) / 20.0);
            // `rxfront chains`' gains, an angle of its own, or a TGn D channel of its own.
            let (a, th) = (
                1.0 - 0.35 * c as f64 / 7.0,
                std::f64::consts::TAU * rng.uniform(),
            );
            let y = if tgn {
                Multipath::new(
                    tgn_taps(TgnModel::D, false),
                    around.doppler,
                    len,
                    FS,
                    &mut rng,
                )
                .apply(&x)
            } else {
                x.clone()
            };
            let (gr, gi) = (a * th.cos(), a * th.sin());
            let y: Vec<C> = y
                .iter()
                .map(|s| (s.0 * gr - s.1 * gi, s.0 * gi + s.1 * gr))
                .collect();
            let mut y = awgn(&y, snr, p, &mut rng);
            if let Some((inr, hz)) = tone {
                let power = p * 10f64.powf((inr - snr) / 10.0);
                y = add_tone(&y, power, hz, FS, std::f64::consts::TAU * rng.uniform());
            }
            to_adc(&filtered(&y, &h), gain)
        })
        .collect();
    if let Some((c, noise, tone)) = around.deaf {
        let mut rng = Rng::new(mix(seed, 0xdeaf));
        for (n, v) in adc[c].iter_mut().enumerate() {
            let (sin, cos) = (std::f64::consts::TAU * 9.0 / 64.0 * n as f64).sin_cos();
            let mut axis = |t: f64| (rng.gaussian() * noise + tone * t).round() as i16;
            *v = (axis(cos), axis(sin));
        }
    }
    Scene {
        psdu,
        adc,
        start: lead + 32,
        ppm,
    }
}

/// Whether the scene's PSDU comes out of a perfect front: the window at its place and the
/// true carrier offset, every chain's DC offset still from its own long symbols.
fn genie(s: &Scene) -> bool {
    genie_on(s, &(0..s.adc.len()).collect::<Vec<_>>(), LinkWeight::Equal)
}

/// [`genie`] with the chains of `chains` alone combined, weighed as `link_weight` says.
fn genie_on(s: &Scene, chains: &[usize], link_weight: LinkWeight) -> bool {
    let cfg = RxConfig::new(FS);
    let fx = FixedRxConfig::default();
    let fft_start = s.start + 192 - backoff_samples(&cfg);
    let word = s.ppm * 1e-6 * CARRIER / FS * 2f64.powi(fx.nco_phase_bits as i32);
    let zs: Option<Vec<Vec<IQ>>> = chains
        .iter()
        .map(|&c| handoff_fixed(&s.adc[c], fft_start, word.round() as i64, &fx))
        .collect();
    let Some(zs) = zs else {
        return false;
    };
    let zs: Vec<&[IQ]> = zs.iter().map(Vec::as_slice).collect();
    let (cfg, fx) = (
        RxOfdmConfig::default(),
        FixedOfdmConfig {
            link_weight,
            ..FixedOfdmConfig::default()
        },
    );
    let tracking = FixedTracking::from_clock_offset(s.ppm, &fx);
    let map: Vec<usize> = chains
        .iter()
        .map(|&c| transceivers(s.adc.len())[c])
        .collect();
    decode_ppdu_link(&zs, &map, fft_start, &cfg, &fx, tracking).is_ok_and(|d| d.psdu == s.psdu)
}

/// [`FixedRxConfig::steady_out`] where a chain with a steady tone leaves the search.
const STEADY_OUT: usize = 256;

/// [`FixedRxConfig::level_shift`] where the searching chains are brought to one level.
const LEVEL_SHIFT: u32 = 2;

/// What chain 1 hears in a table of [`noise`] in the place of the others' noise.
#[derive(Clone, Copy)]
enum Heard {
    /// A constant tone of so many steps.
    Tone(f64),
    /// The noise of the others, so many times as large.
    Noise(f64),
}

/// [`noise`]'s tables after the first: a tone whose chain stays, one near an eighth of the power,
/// which must not be lifted, one whose chain leaves, a chain 6 and 12 dB quieter.
const OTHERWISE: [Heard; 5] = [
    Heard::Tone(4.0),
    Heard::Tone(24.0),
    Heard::Tone(400.0),
    Heard::Noise(0.5),
    Heard::Noise(0.25),
];

/// False alarms of the integer front on noise alone: `million` M samples of ±8.3 MHz noise on
/// four chains at −30 dBFS, each of [`SEARCHES`] with
/// the master chosen from the chains it sums, its events and its acquisitions. The budget of detector A is 2.5·10⁻⁸ events
/// a sample (1 a second with a margin of 2); the rows with B add B's. Then, for each
/// of [`OTHERWISE`] on chain 1, the searches of two chains where a chain with a steady tone
/// leaves, beside the one where none does.
fn noise(million: usize) -> ExitCode {
    noise_table(million, None);
    for heard in OTHERWISE {
        noise_table(million, Some(heard));
    }
    ExitCode::SUCCESS
}

/// One table of [`noise`].
fn noise_table(million: usize, heard: Option<Heard>) {
    const BLOCK: usize = 1_000_000;
    const SKIP: usize = 400;
    let h = channel_filter();
    let blocks = million.max(1);
    // Each search with the master by power, then "2A,B" with the other rules.
    let mut fronts: Vec<(String, FixedRxConfig)> = (0..SEARCHES.len())
        .map(|i| {
            let fx = front_of(i);
            let master_chains = fx.search_chains;
            let fx = FixedRxConfig {
                master_chains,
                ..fx
            };
            (SEARCHES[i].0.to_string(), fx)
        })
        .collect();
    for (name, master_by, master_rebuild, steady_out) in [
        ("2A,B by |C|", MasterBy::Correlation, false, 0),
        ("2A,B by the metric", MasterBy::Metric, false, 0),
        ("2A,B by the metric, rebuilt", MasterBy::Metric, true, 0),
        (
            "2A,B by the metric, level risen, rebuilt",
            MasterBy::MetricRisen,
            true,
            0,
        ),
        (
            "2A,B by the metric, rebuilt, steady out",
            MasterBy::Metric,
            true,
            STEADY_OUT,
        ),
        (
            "2A,B by the metric, level risen, rebuilt, steady out",
            MasterBy::MetricRisen,
            true,
            STEADY_OUT,
        ),
    ] {
        let fx = FixedRxConfig {
            master_by,
            master_rebuild,
            steady_out,
            ..fronts[3].1
        };
        fronts.push((name.to_string(), fx));
    }
    let levelled = FixedRxConfig {
        level_shift: LEVEL_SHIFT,
        ..fronts[fronts.len() - 1].1
    };
    let name = "2A,B by the metric, level risen, rebuilt, steady out, one level";
    fronts.push((name.to_string(), levelled));
    if heard.is_some() {
        // The rule, and beside it the front no chain leaves.
        fronts.retain(|(_, fx)| fx.steady_out > 0 || fx.master_by == MasterBy::MetricRisen);
    }
    let n = threads();
    let r = par(|t| {
        let mut c = [[0usize; 2]; SEARCHES.len() + 7];
        for b in (t..blocks).step_by(n) {
            let mut rng = Rng::new(mix(0x0173_0000, b as u64));
            let sigma = f64::from(ADC_FULL_SCALE) * 10f64.powf(-30.0 / 20.0) / 2f64.sqrt();
            let mut adc: Vec<Vec<(i16, i16)>> = (0..4)
                .map(|_| {
                    let w: Vec<C> = (0..BLOCK)
                        .map(|_| (rng.gaussian(), rng.gaussian()))
                        .collect();
                    let y = filtered(&w, &h);
                    // The filter takes a part of the noise: back to −30 dBFS.
                    let k = sigma * (2.0 / mean_power(&y)).sqrt();
                    to_adc(&y, k)
                })
                .collect();
            for (k, v) in adc[1].iter_mut().enumerate() {
                match heard {
                    None => {}
                    Some(Heard::Tone(tone)) => {
                        let (sin, cos) = (std::f64::consts::TAU * 9.0 / 64.0 * k as f64).sin_cos();
                        let mut at = |t: f64| (tone * t + 0.6 * rng.gaussian()).round() as i16;
                        *v = (at(cos), at(sin));
                    }
                    Some(Heard::Noise(by)) => {
                        let of = |x: i16| (by * f64::from(x)).round() as i16;
                        *v = (of(v.0), of(v.1));
                    }
                }
            }
            for (c, (_, fx)) in c.iter_mut().zip(&fronts) {
                let mut front = RxFrontFixed::new(RxConfig::new(FS), *fx);
                for k in 0..BLOCK {
                    let rest = [adc[1][k], adc[2][k], adc[3][k]];
                    let (a, t) = front.push_link_traced(adc[0][k], &rest);
                    if k >= SKIP {
                        c[0] += usize::from(t.event);
                        c[1] += usize::from(a.is_some());
                    }
                }
            }
        }
        c
    });
    let samples = (blocks * (BLOCK - SKIP)) as f64;
    match heard {
        None => println!("# rxlink noise: events and acquisitions on {samples:.3e} samples of ±8.3 MHz noise at −30 dBFS; the budget of A gives {:.0} events", samples * 2.5e-8),
        Some(Heard::Tone(tone)) => {
            println!("\n# with a tone of {tone} steps on chain 1 and 0.6 of noise")
        }
        Some(Heard::Noise(by)) => println!("\n# with {by} times the noise on chain 1"),
    }
    for (i, (name, _)) in fronts.iter().enumerate() {
        let sum = |k: usize| r.iter().map(|c| c[i][k]).sum::<usize>();
        println!(
            "  {name:>5}: {} events ({:.2e} a sample), {} acquisitions",
            sum(0),
            sum(0) as f64 / samples,
            sum(1)
        );
    }
}

/// Where [`spur`]'s tone sits: on the STF's own grid (a multiple of 1.25 MHz but 0), half-way
/// between two lines of it, or anywhere; within ±7.5 MHz and at least 0.3 MHz from DC (the
/// blocker's).
const PLACES: [&str; 3] = ["on the STF's grid", "between its lines", "anywhere"];

fn tone_hz(place: usize, rng: &mut Rng) -> f64 {
    let sign = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
    let u = rng.uniform();
    sign * match place {
        0 => 1.25e6 * (1.0 + (u * 6.0).floor()),
        1 => 1.25e6 * (0.5 + (u * 6.0).floor()),
        _ => 0.3e6 + u * 7.2e6,
    }
}

/// Open question 4 (R0-08c): one chain under a CW tone. Frames of 6 Mb/s and 60 octets in
/// AWGN through the closed loop with the shipped front (A and B) and with
/// `waiver_needs_rise`, beside the
/// same frames behind a perfect front ([`genie`]): what the tone takes from the front and what
/// it takes from the data whatever the front does. Then the idle front: the events and
/// acquisitions the tone makes on noise alone, `frames` / 100 M samples a row.
fn spur(frames: usize) -> ExitCode {
    const INRS: [Option<f64>; 7] = [
        None,
        Some(-10.0),
        Some(-3.0),
        Some(0.0),
        Some(3.0),
        Some(10.0),
        Some(20.0),
    ];
    let label = |i: Option<f64>| i.map_or("none".into(), |v| format!("{v:+}"));
    let n = threads();
    let fronts = [
        front_of(1),
        FixedRxConfig {
            waiver_needs_rise: true,
            ..front_of(1)
        },
    ];
    println!("# rxlink spur: 6 Mb/s, 60 octets, AWGN, one chain, {frames} frames a point; a CW tone, its power over the noise's");
    println!(
        "# A,B: event, window in place, decoded | the waiver only from an event with a rise: the same | a perfect front: decoded"
    );
    for (pi, place) in PLACES.iter().enumerate() {
        for snr in [2.0, 4.0, 10.0, 20.0] {
            println!("\n## {place}, SNR {snr} dB");
            for inr in INRS {
                let r = par(|t| {
                    let mut c = [0usize; 8];
                    for k in (t..frames).step_by(n) {
                        // The same frames, noise and tone frequencies in every row of an SNR.
                        let seed = mix(0x5b00 + (pi * 100) as u64 + snr as u64, k as u64);
                        let hz = tone_hz(pi, &mut Rng::new(seed ^ 0x7031));
                        let tone = inr.map(|i| (i, hz));
                        let mut s = scene_with(Rate::R6, 60, false, snr, seed, 1500, tone);
                        s.adc.truncate(1);
                        let mut o = [false; 7];
                        for (i, fx) in fronts.iter().enumerate() {
                            let Some(l) = closed_loop(&s, fx, 0) else {
                                eprintln!("rxlink spur: a frame did not run");
                                continue;
                            };
                            o[3 * i] = l[3];
                            o[3 * i + 1] = l[0];
                            o[3 * i + 2] = l[2];
                        }
                        o[6] = genie(&s);
                        for (c, o) in c.iter_mut().zip(o) {
                            *c += usize::from(o);
                        }
                    }
                    c
                });
                let f = |k: usize| {
                    let c: usize = r.iter().map(|c| c[k]).sum();
                    format!("{:.3}", c as f64 / frames as f64)
                };
                println!(
                    "  {:>5} dB  {} {} {} | {} {} {} | {}",
                    label(inr),
                    f(0),
                    f(1),
                    f(2),
                    f(3),
                    f(4),
                    f(5),
                    f(6)
                );
            }
        }
    }
    const BLOCK: usize = 1_000_000;
    const SKIP: usize = 2000;
    let blocks = frames.div_ceil(100);
    let h = channel_filter();
    println!("\n## noise at −30 dBFS and the tone, {blocks} M samples a row: A,B events, acquisitions | the waiver only from an event with a rise");
    for (pi, place) in PLACES.iter().enumerate() {
        for inr in INRS {
            let r = par(|t| {
                let mut c = [0usize; 4];
                for b in (t..blocks).step_by(n) {
                    let mut rng = Rng::new(mix(0x5bff + pi as u64, b as u64));
                    let hz = tone_hz(pi, &mut rng);
                    let mut y: Vec<C> = (0..BLOCK)
                        .map(|_| (rng.gaussian(), rng.gaussian()))
                        .collect();
                    if let Some(i) = inr {
                        y = add_tone(&y, 2.0 * 10f64.powf(i / 10.0), hz, FS, 0.4);
                    }
                    let sigma = f64::from(ADC_FULL_SCALE) * 10f64.powf(-30.0 / 20.0) / 2f64.sqrt();
                    let adc = to_adc(&filtered(&y, &h), sigma);
                    for (i, fx) in fronts.iter().enumerate() {
                        let mut front = RxFrontFixed::new(RxConfig::new(FS), *fx);
                        for (k, &x) in adc.iter().enumerate() {
                            let (a, t) = front.push_traced(x);
                            if k >= SKIP {
                                c[2 * i] += usize::from(t.event);
                                c[2 * i + 1] += usize::from(a.is_some());
                            }
                        }
                    }
                }
                c
            });
            let f = |k: usize| r.iter().map(|c| c[k]).sum::<usize>();
            println!(
                "  {place:<18} {:>5} dB  {} {} | {} {}",
                label(inr),
                f(0),
                f(1),
                f(2),
                f(3)
            );
        }
    }
    ExitCode::SUCCESS
}

/// The idle front under a tone from three starts, since an acquisition ends the waiver: the tone
/// there from power-on; then a frame (20 dB over the noise) acquired; then, after such a frame,
/// 10 µs of noise 20 dB up, the start of something this receiver does not take. `runs` runs a
/// row of 100 000 samples each, the tone anywhere ([`tone_hz`]), counted 2000 samples after
/// the last of these: runs whose front still makes events in the last 10 000 samples, and
/// events in all, with the waiver as shipped and with `waiver_needs_rise`.
fn spur_idle(runs: usize) -> ExitCode {
    const LEN: usize = 100_000;
    const FRAME_AT: usize = 3000;
    const BURST_AT: usize = 10_000;
    println!("# rxlink spuridle: noise at −30 dBFS and a CW tone anywhere, {runs} runs of {LEN} samples a row");
    println!("# frames acquired; runs still searching at the end, events: the waiver as shipped | only from an event with a rise");
    let h = channel_filter();
    let n = threads();
    for (start, name) in [
        "the tone from power-on",
        "after an acquired frame",
        "after a frame, then a 10 µs burst",
    ]
    .iter()
    .enumerate()
    {
        println!("\n## {name}");
        for inr in [-3.0, 0.0, 3.0, 10.0] {
            let r = par(|t| {
                let mut c = [[0usize; 3]; 2];
                for k in (t..runs).step_by(n) {
                    let mut rng = Rng::new(mix(0x5c00, k as u64));
                    let hz = tone_hz(2, &mut rng);
                    let mut y: Vec<C> =
                        (0..LEN).map(|_| (rng.gaussian(), rng.gaussian())).collect();
                    if start > 0 {
                        let f = frame(&[0x5a; 60], Rate::R6);
                        let a = (2.0 * 100.0 / mean_power(&f)).sqrt();
                        for (v, s) in y[FRAME_AT..].iter_mut().zip(&f) {
                            *v = (v.0 + a * s.0, v.1 + a * s.1);
                        }
                    }
                    if start > 1 {
                        for v in &mut y[BURST_AT..BURST_AT + 200] {
                            *v = (v.0 * 10.0, v.1 * 10.0);
                        }
                    }
                    let y = add_tone(&y, 2.0 * 10f64.powf(inr / 10.0), hz, FS, 0.4);
                    let sigma = f64::from(ADC_FULL_SCALE) * 10f64.powf(-30.0 / 20.0) / 2f64.sqrt();
                    let adc = to_adc(&filtered(&y, &h), sigma);
                    for (c, waiver_needs_rise) in c.iter_mut().zip([false, true]) {
                        let fx = FixedRxConfig {
                            waiver_needs_rise,
                            ..FixedRxConfig::default()
                        };
                        let mut front = RxFrontFixed::new(RxConfig::new(FS), fx);
                        let mut late = false;
                        for (k, &x) in adc.iter().enumerate() {
                            let (a, tr) = front.push_traced(x);
                            let near = (FRAME_AT..FRAME_AT + 1000).contains(&k);
                            c[0] += usize::from(near && a.is_some());
                            c[2] += usize::from(tr.event && k >= BURST_AT + 2000);
                            late |= tr.event && k >= LEN - 10_000;
                        }
                        c[1] += usize::from(late);
                    }
                }
                c
            });
            let sum = |i: usize, j: usize| r.iter().map(|c| c[i][j]).sum::<usize>();
            println!(
                "  {inr:>+4} dB  {:>4} {:>4} {:>8} | {:>4} {:>4} {:>8}",
                sum(0, 0),
                sum(0, 1),
                sum(0, 2),
                sum(1, 0),
                sum(1, 1),
                sum(1, 2)
            );
        }
    }
    ExitCode::SUCCESS
}

/// The ceiling of [`search`]: its frames decoded behind a perfect front ([`genie`]).
fn ceiling(frames: usize) -> ExitCode {
    println!("# rxlink ceiling: rxlink search's frames, {frames} a point, the window and the carrier offset known");
    for (si, (name, rate, octets, tgn, snrs)) in SECTIONS.into_iter().enumerate() {
        println!("\n## {name}");
        for (ki, &snr) in snrs.iter().enumerate() {
            let n = threads();
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .filter(|&k| {
                        genie(&scene(
                            rate,
                            octets,
                            tgn,
                            snr,
                            mix(section_seed(si, ki), k as u64),
                        ))
                    })
                    .count()
            });
            println!(
                "  {snr:>4} dec {:.4}",
                r.iter().sum::<usize>() as f64 / frames as f64
            );
        }
    }
    ExitCode::SUCCESS
}

/// What the closed loop made of one frame: whether chain 0's front placed the window within
/// 16 samples of the frame's own, whether it acquired anything else, whether the PSDU came
/// out whole, and whether an event came inside the preamble (the search alone, before chain
/// 0's confirmation).
type Outcome = [bool; 4];

/// The front of one of [`SEARCHES`].
fn front_of(search: usize) -> FixedRxConfig {
    let (_, search_chains, theta_num, rho_num, theta_b_num) = SEARCHES[search];
    FixedRxConfig {
        search_chains,
        theta_num,
        rho_num,
        theta_b_num,
        ..FixedRxConfig::default()
    }
}

/// The scene through the closed loop on its chains (four, or the first two; two
/// transceivers), chain `master` in chain 0's place and chain 0 in its.
fn closed_loop(scene: &Scene, fx: &FixedRxConfig, master: usize) -> Option<Outcome> {
    closed_loop_weighted(scene, fx, master, LinkWeight::Equal)
}

/// [`closed_loop`] with the data path's chains weighed as `link_weight` says.
fn closed_loop_weighted(
    scene: &Scene,
    fx: &FixedRxConfig,
    master: usize,
    link_weight: LinkWeight,
) -> Option<Outcome> {
    let mut adc: Vec<&[(i16, i16)]> = scene.adc.iter().map(Vec::as_slice).collect();
    let mut map = transceivers(adc.len()).to_vec();
    adc.swap(0, master);
    map.swap(0, master);
    // The master's transceiver is transceiver 0: it changes places with the one that was.
    let own = map[0];
    for t in &mut map {
        *t = match *t {
            t if t == own => 0,
            0 => own,
            t => t,
        };
    }
    let (cfg, pace) = (RxConfig::new(FS), HandoffConfig::default());
    let mut s = RxDataSchedule::new_link(
        RxOfdmConfig::default(),
        FixedOfdmConfig {
            link_weight,
            ..FixedOfdmConfig::default()
        },
        pace,
        clock_ratio(FS, CARRIER),
        DataTiming::default(),
        &map,
    )?;
    let t = HandoffTiming::default();
    let run = run_handoff_link(adc[0], &adc[1..], &cfg, fx, &pace, &t, &|_| 0, &mut s).ok()?;
    let mut o = [false; 4];
    // T1's FFT window: 160 + 32 samples after the frame's start (the back-off is inside the
    // 16).
    let want = scene.start + 192;
    for a in run.acquired.iter().flatten() {
        let near = (want.saturating_sub(16)..=want + 16).contains(&a.fft_start);
        o[usize::from(!near)] = true;
    }
    let octets: Vec<u8> = s
        .events()
        .iter()
        .filter_map(|e| match e.1 {
            RxDataEvent::Octet { octet, .. } => Some(octet),
            _ => None,
        })
        .collect();
    o[2] = octets == scene.psdu
        && s.events()
            .iter()
            .any(|e| matches!(e.1, RxDataEvent::End(RxDataEnd::Decoded)));
    let mut front = RxFrontFixed::new(cfg, *fx);
    for n in 0..scene.start + 320 {
        let rest: Vec<(i16, i16)> = adc[1..].iter().map(|c| c[n]).collect();
        o[3] |= front.push_link_traced(adc[0][n], &rest).1.event && n >= scene.start;
    }
    Some(o)
}

/// One frame through the closed loop with each of [`SEARCHES`], chain 0 the master.
fn searched(scene: &Scene) -> Option<[Outcome; SEARCHES.len()]> {
    let mut out = [[false; 4]; SEARCHES.len()];
    for (i, o) in out.iter_mut().enumerate() {
        *o = closed_loop(scene, &front_of(i), 0)?;
    }
    Some(out)
}

/// The searches of [`masters`] (into [`SEARCHES`]): the shipped one, the sums over two and
/// over four chains, each with detector B.
const MASTERED: [usize; 3] = [1, 3, 5];

/// What a better choice of the master would give, on [`search`]'s 60-octet frames: chain 0
/// always (Q12), and the chain with the most power over the frame's first 64 samples. The
/// choice is made with the frame's place known, before the search, so detector B and a
/// one-chain search look at the strongest chain as well: a reference for a front that
/// chooses at its event, not a strict bound (one look at 64 samples can pick wrongly too).
///
/// `at_event`: instead, the front chooses for itself at its event, from chains 0 and 1 and
/// from all four (`FixedRxConfig::master_chains`).
fn masters(frames: usize, at_event: bool) -> ExitCode {
    if at_event {
        println!("# rxlink event: rxlink search's frames, {frames} a point; A,B  2A,B  4A,B with the master chosen at the event from 2 chains | from 4");
    } else {
        println!("# rxlink masters: rxlink search's frames, {frames} a point; A,B  2A,B  4A,B with chain 0 the master | with the strongest");
    }
    for (si, (name, rate, octets, tgn, snrs)) in SECTIONS.into_iter().enumerate().take(2) {
        println!("\n## {name}");
        for (ki, &snr) in snrs
            .iter()
            .enumerate()
            .filter(|(_, snr)| (-3.0..=2.0).contains(*snr))
        {
            let n = threads();
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .filter_map(|k| {
                        let s = scene(rate, octets, tgn, snr, mix(section_seed(si, ki), k as u64));
                        let power = |c: &usize| -> i64 {
                            s.adc[*c][s.start..s.start + 64]
                                .iter()
                                .map(|v| i64::from(v.0).pow(2) + i64::from(v.1).pow(2))
                                .sum()
                        };
                        let best = (0..4).max_by_key(power)?;
                        let mut o = [[false; 4]; 6];
                        for (i, &q) in MASTERED.iter().enumerate() {
                            let fx = front_of(q);
                            let from = |master_chains| FixedRxConfig {
                                master_chains,
                                ..fx
                            };
                            (o[i], o[i + 3]) = if at_event {
                                (closed_loop(&s, &from(2), 0)?, closed_loop(&s, &from(4), 0)?)
                            } else {
                                (closed_loop(&s, &fx, 0)?, closed_loop(&s, &fx, best)?)
                            };
                        }
                        Some(o)
                    })
                    .collect::<Vec<_>>()
            });
            let all: Vec<_> = r.into_iter().flatten().collect();
            if all.len() != frames {
                eprintln!("rxlink masters: {} of {frames} frames run", all.len());
            }
            for (label, what) in [("acq", 0), ("dec", 2)] {
                let c: Vec<String> = (0..6)
                    .map(|i| {
                        let c = all.iter().filter(|o| o[i][what]).count();
                        format!("{:.4}", c as f64 / all.len().max(1) as f64)
                    })
                    .collect();
                println!(
                    "  {snr:>4} {label} {} | {}",
                    c[..3].join(" "),
                    c[3..].join(" ")
                );
            }
        }
    }
    ExitCode::SUCCESS
}

/// [`masters`]' frames on a receiver with chains 0 and 1 alone, one on each transceiver:
/// the shipped front, the search over both with chain 0 the master, the same with the master
/// chosen at the event, and [`genie`] over the two.
fn pair(frames: usize) -> ExitCode {
    println!("# rxlink pair: rxlink search's frames on 2 chains (2 transceivers), {frames} a point, decoded: A,B  2A,B  2A,B with the master of 2 at the event  a perfect front");
    for (si, (name, rate, octets, tgn, snrs)) in SECTIONS.into_iter().enumerate().take(2) {
        println!("\n## {name}");
        for (ki, &snr) in snrs.iter().enumerate().filter(|(_, snr)| **snr >= -3.0) {
            let n = threads();
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .filter_map(|k| {
                        let seed = mix(section_seed(si, ki), k as u64);
                        let mut s = scene(rate, octets, tgn, snr, seed);
                        s.adc.truncate(2);
                        let choice = FixedRxConfig {
                            master_chains: 2,
                            ..front_of(3)
                        };
                        Some([
                            closed_loop(&s, &front_of(1), 0)?[2],
                            closed_loop(&s, &front_of(3), 0)?[2],
                            closed_loop(&s, &choice, 0)?[2],
                            genie(&s),
                        ])
                    })
                    .collect::<Vec<_>>()
            });
            let all: Vec<[bool; 4]> = r.into_iter().flatten().collect();
            if all.len() != frames {
                eprintln!("rxlink pair: {} of {frames} frames run", all.len());
            }
            let c: Vec<String> = (0..4)
                .map(|i| {
                    let c = all.iter().filter(|o| o[i]).count();
                    format!("{:.4}", c as f64 / all.len().max(1) as f64)
                })
                .collect();
            println!("  {snr:>4} {}", c.join(" "));
        }
    }
    ExitCode::SUCCESS
}

/// What ADR 0013's amendment of 2026-12-22 left unmeasured, on TGn D: the search over two chains
/// with the stronger as the master, where "stronger" can be the wrong word (the chains' gains
/// apart, or their noise), on longer frames and another rate, over eight chains and in a
/// channel that moves; and with a chain that hears no packet, only noise or a tone. Every row's receivers take the same frames; the SNR is the one
/// before [`Around::noise_db`].
fn hard(frames: usize) -> ExitCode {
    let a = Around::default();
    let apart = |gain_db| Around { gain_db, ..a };
    // The noisier chain must not clip: the whole scene 6 dB lower.
    let noisy = |noise_db| Around {
        noise_db,
        level_db: -6.0,
        ..a
    };
    let moving = |mps| Around {
        doppler: Doppler::Jakes {
            fd_hz: doppler_hz(mps, CARRIER),
        },
        ..a
    };
    let eight = Around { chains: 8, ..a };
    let r6 = |around| (Rate::R6, 60, [-1.0, 0.0, 2.0], around);
    type Row = (&'static str, (Rate, usize, [f64; 3], Around));
    let dead = |c| Around { dead: Some(c), ..a };
    let deaf = |c, noise, tone| Around {
        deaf: Some((c, noise, tone)),
        ..a
    };
    let rows: [Row; 21] = [
        ("as measured on 2026-12-22", r6(a)),
        ("6 dB lower, all chains", r6(noisy([0.0, 0.0]))),
        ("chain 1's gain -6 dB", r6(apart([0.0, -6.0]))),
        ("chain 0's gain -6 dB", r6(apart([-6.0, 0.0]))),
        ("chain 1's gain -12 dB", r6(apart([0.0, -12.0]))),
        ("chain 0's gain -12 dB", r6(apart([-12.0, 0.0]))),
        ("chain 1's noise +3 dB", r6(noisy([0.0, 3.0]))),
        ("chain 1's noise +6 dB", r6(noisy([0.0, 6.0]))),
        ("chain 0's noise +6 dB", r6(noisy([6.0, 0.0]))),
        ("chain 0 dead", r6(dead(0))),
        ("chain 1 dead", r6(dead(1))),
        (
            "chain 0 hears nothing, 20 steps of noise",
            r6(deaf(0, 20.0, 0.0)),
        ),
        (
            "chain 0 hears a tone, 0.6 steps, 4 steps of tone",
            r6(deaf(0, 0.6, 4.0)),
        ),
        (
            "chain 1 hears a tone, 0.6 steps, 4 steps of tone",
            r6(deaf(1, 0.6, 4.0)),
        ),
        (
            "chain 0 hears a tone, 0.6 steps, 400 steps of tone",
            r6(deaf(0, 0.6, 400.0)),
        ),
        (
            "chain 1 hears a tone, 0.6 steps, 400 steps of tone",
            r6(deaf(1, 0.6, 400.0)),
        ),
        ("1000 octets", (Rate::R6, 1000, [-1.0, 0.0, 2.0], a)),
        (
            "24 Mb/s, 1000 octets",
            (Rate::R24, 1000, [6.0, 8.0, 10.0], a),
        ),
        ("eight chains", (Rate::R6, 60, [-4.0, -3.0, -1.0], eight)),
        ("20 m/s", r6(moving(20.0))),
        (
            "20 m/s, 1000 octets",
            (Rate::R6, 1000, [-1.0, 0.0, 2.0], moving(20.0)),
        ),
    ];
    println!("# rxlink hard: {frames} frames a point, TGn D, 6 Mb/s and 60 octets where not said; decoded: A,B (shipped)  2A,B chain 0 the master | 2A,B, the master of two by power  by |C|  by |C|^2/(P1 P2)  the same, the history rebuilt  by the metric among the chains whose level rose  the same, rebuilt | rebuilt, a chain with a steady tone out: by the metric  by the metric among the risen | a perfect front  one without the row's changed chain (without chain 1 where none is)");
    println!("# then for each of the eight choices: frames it does not decode and the shipped one does / the reverse");
    for (name, (rate, octets, snrs, around)) in rows {
        println!("\n## {name}");
        for snr in snrs {
            // The points of `LOW` take the frames of `event`.
            let ki = LOW
                .iter()
                .position(|&l| l == snr)
                .unwrap_or(snr as usize + 100);
            // The chain a row makes worse, for the perfect front without it.
            let worse = usize::from(
                around.dead != Some(0)
                    && around.deaf.is_none_or(|d| d.0 != 0)
                    && around.gain_db[0] == 0.0
                    && around.noise_db[0] == 0.0,
            );
            let rest: Vec<usize> = (0..around.chains).filter(|&c| c != worse).collect();
            let n = threads();
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .filter_map(|k| {
                        let seed = mix(section_seed(1, ki), k as u64);
                        let s = scene_around(rate, octets, true, snr, seed, 500, None, &around);
                        let by = |master_by, master_rebuild, steady_out| {
                            let fx = FixedRxConfig {
                                master_chains: 2,
                                master_by,
                                master_rebuild,
                                steady_out,
                                ..front_of(3)
                            };
                            closed_loop(&s, &fx, 0).map(|o| o[2])
                        };
                        Some([
                            closed_loop(&s, &front_of(1), 0)?[2],
                            closed_loop(&s, &front_of(3), 0)?[2],
                            by(MasterBy::Power, false, 0)?,
                            by(MasterBy::Correlation, false, 0)?,
                            by(MasterBy::Metric, false, 0)?,
                            by(MasterBy::Metric, true, 0)?,
                            by(MasterBy::MetricRisen, false, 0)?,
                            by(MasterBy::MetricRisen, true, 0)?,
                            by(MasterBy::Metric, true, STEADY_OUT)?,
                            by(MasterBy::MetricRisen, true, STEADY_OUT)?,
                            genie(&s),
                            genie_on(&s, &rest, LinkWeight::Equal),
                        ])
                    })
                    .collect::<Vec<_>>()
            });
            let all: Vec<[bool; 12]> = r.into_iter().flatten().collect();
            if all.len() != frames {
                eprintln!("rxlink hard: {} of {frames} frames run", all.len());
            }
            let count = |f: &dyn Fn(&[bool; 12]) -> bool| all.iter().filter(|&o| f(o)).count();
            let c: Vec<String> = (0..12)
                .map(|i| format!("{:.4}", count(&|o| o[i]) as f64 / all.len().max(1) as f64))
                .collect();
            let pairs: Vec<String> = (2..10)
                .map(|i| {
                    format!(
                        "{}/{}",
                        count(&|o| o[0] && !o[i]),
                        count(&|o| o[i] && !o[0])
                    )
                })
                .collect();
            println!("  {snr:>4} {}   {}", c.join(" "), pairs.join("  "));
        }
    }
    ExitCode::SUCCESS
}

/// R0-20: the chains of a link weighed by their noise in the integer data path
/// ([`LinkWeight`]), over chains that differ in noise or in gain. Every row's receivers take the
/// same frames, those of [`hard`] where the row is one of its.
fn weights(frames: usize) -> ExitCode {
    let a = Around::default();
    let apart = |gain_db| Around { gain_db, ..a };
    let noisy = |noise_db| Around {
        noise_db,
        level_db: -6.0,
        ..a
    };
    let deaf = |c, noise, tone| Around {
        deaf: Some((c, noise, tone)),
        ..a
    };
    let eight = Around { chains: 8, ..a };
    let r6 = |around| (Rate::R6, 60, [-1.0, 0.0, 2.0], around);
    let r24 = |around| (Rate::R24, 1000, [6.0, 8.0, 10.0], around);
    let r54 = |around| (Rate::R54, 1000, [16.0, 18.0, 20.0], around);
    type Row = (&'static str, (Rate, usize, [f64; 3], Around));
    let rows: [Row; 21] = [
        ("alike", r6(a)),
        ("chain 1's gain -6 dB", r6(apart([0.0, -6.0]))),
        ("chain 0's gain -6 dB", r6(apart([-6.0, 0.0]))),
        ("chain 1's gain -12 dB", r6(apart([0.0, -12.0]))),
        ("chain 0's gain -12 dB", r6(apart([-12.0, 0.0]))),
        ("chain 1's gain -40 dB", r6(apart([0.0, -40.0]))),
        ("chain 0's gain -40 dB", r6(apart([-40.0, 0.0]))),
        ("chain 1's noise +3 dB", r6(noisy([0.0, 3.0]))),
        ("chain 1's noise +6 dB", r6(noisy([0.0, 6.0]))),
        ("chain 0's noise +6 dB", r6(noisy([6.0, 0.0]))),
        ("chain 0 dead", r6(Around { dead: Some(0), ..a })),
        (
            "chain 1 hears nothing, 0.6 steps of noise",
            r6(deaf(1, 0.6, 0.0)),
        ),
        ("chain 1 hears nothing, 20 steps", r6(deaf(1, 20.0, 0.0))),
        (
            "chain 1 hears a tone, 0.6 steps, 4 steps of tone",
            r6(deaf(1, 0.6, 4.0)),
        ),
        (
            "chain 0 hears a tone, 0.6 steps, 400 steps of tone",
            r6(deaf(0, 0.6, 400.0)),
        ),
        (
            "chain 1 hears a tone, 0.6 steps, 400 steps of tone",
            r6(deaf(1, 0.6, 400.0)),
        ),
        ("24 Mb/s, 1000 octets, alike", r24(a)),
        (
            "24 Mb/s, 1000 octets, chain 1's gain -12 dB",
            r24(apart([0.0, -12.0])),
        ),
        ("54 Mb/s, 1000 octets, alike", r54(a)),
        (
            "54 Mb/s, 1000 octets, chain 1's gain -12 dB",
            r54(apart([0.0, -12.0])),
        ),
        ("eight chains", (Rate::R6, 60, [-4.0, -3.0, -1.0], eight)),
    ];
    println!("# rxlink weights: {frames} frames a point, TGn D, 6 Mb/s and 60 octets where not said; decoded behind a perfect front: chains alike  weighed by what they hear to 1 bit  2 bits  3 bits  24 bits  alike without the row's changed chain (chain 1 where none is) | behind 2A,B with the master by the metric among the risen, rebuilt, a chain with a steady tone out: alike  2 bits  2 bits, the search's chains brought to one level | behind A,B (shipped): alike  3 bits");
    println!("# then lost/gained against alike: perfect front 1 bit, 3 bits; 2A,B 2 bits, one level against 2 bits; shipped 3 bits");
    for (name, (rate, octets, snrs, around)) in rows {
        println!("\n## {name}");
        for snr in snrs {
            let ki = LOW
                .iter()
                .position(|&l| l == snr)
                .unwrap_or(snr as usize + 100);
            let worse = usize::from(
                around.dead != Some(0)
                    && around.deaf.is_none_or(|d| d.0 != 0)
                    && around.gain_db[0] == 0.0
                    && around.noise_db[0] == 0.0,
            );
            let all: Vec<usize> = (0..around.chains).collect();
            let rest: Vec<usize> = all.iter().copied().filter(|&c| c != worse).collect();
            // The amendment's master (ADR 0013, Q43), a chain with a steady tone out.
            let two = FixedRxConfig {
                master_chains: 2,
                master_by: MasterBy::MetricRisen,
                master_rebuild: true,
                steady_out: STEADY_OUT,
                ..front_of(3)
            };
            let levelled = FixedRxConfig {
                level_shift: LEVEL_SHIFT,
                ..two
            };
            let n = threads();
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .filter_map(|k| {
                        let seed = mix(section_seed(1, ki), k as u64);
                        let s = scene_around(rate, octets, true, snr, seed, 500, None, &around);
                        let front = |fx: &FixedRxConfig, by| {
                            closed_loop_weighted(&s, fx, 0, by).map(|o| o[2])
                        };
                        Some([
                            genie_on(&s, &all, LinkWeight::Equal),
                            genie_on(&s, &all, LinkWeight::Heard(1)),
                            genie_on(&s, &all, LinkWeight::Heard(2)),
                            genie_on(&s, &all, LinkWeight::Heard(3)),
                            genie_on(&s, &all, LinkWeight::Heard(24)),
                            genie_on(&s, &rest, LinkWeight::Equal),
                            front(&two, LinkWeight::Equal)?,
                            front(&two, LinkWeight::Heard(2))?,
                            front(&levelled, LinkWeight::Heard(2))?,
                            front(&front_of(1), LinkWeight::Equal)?,
                            front(&front_of(1), LinkWeight::Heard(3))?,
                        ])
                    })
                    .collect::<Vec<_>>()
            });
            let all: Vec<[bool; 11]> = r.into_iter().flatten().collect();
            if all.len() != frames {
                eprintln!("rxlink weights: {} of {frames} frames run", all.len());
            }
            let count = |f: &dyn Fn(&[bool; 11]) -> bool| all.iter().filter(|&o| f(o)).count();
            let c: Vec<String> = (0..11)
                .map(|i| format!("{:.4}", count(&|o| o[i]) as f64 / all.len().max(1) as f64))
                .collect();
            let pairs = [(0, 1), (0, 3), (6, 7), (7, 8), (9, 10)].map(|(a, b)| {
                let (l, g) = (count(&|o| o[a] && !o[b]), count(&|o| !o[a] && o[b]));
                format!("{l}/{g}")
            });
            println!("  {snr:>4} {}   {}", c.join(" "), pairs.join("  "));
        }
    }
    ExitCode::SUCCESS
}

/// Q26's second model run (the founder, 2026-12-21: before any RTL of the summed search): the
/// closed loop of `run_handoff_link` over four chains with detector A summed over 1, 2 and 4
/// of them, with and without detector B on chain 0 (in the front since 2026-12-22, Q25; the
/// measurement behind Q26 had A alone). Every search takes the same frames. White noise at
/// the stated SNR over 20 MHz, then frame and noise through the ±8.3 MHz channel filter. A
/// keeps its whole false-alarm budget beside B: the rows with B have about 1.5 times the
/// others' rate (`docs/gates/rx_front.md`, 2026-12-21).
fn search(frames: usize) -> ExitCode {
    println!("# rxlink search: the closed loop over 4 chains (2 transceivers), {frames} frames a point, ±40 ppm at 5.8 GHz, ±8.3 MHz filter;");
    println!("# chain 0's SNR, the chains' gains 1 to 0.85. evt = an event inside the preamble; acquired = the window within 16 samples of its place;");
    println!("# lost = frames the summed search with B does not decode and the shipped one (A,B) does / the reverse");
    let names: Vec<String> = SEARCHES.iter().map(|s| format!("{:>6}", s.0)).collect();
    let names = names.join(" ");
    for (si, (name, rate, octets, tgn, snrs)) in SECTIONS.into_iter().enumerate() {
        println!("\n## {name}\n#     | event, acquired, decoded, acquired elsewhere: {names}");
        for (ki, &snr) in snrs.iter().enumerate() {
            let n = threads();
            let seed = section_seed(si, ki);
            let r = par(|t| {
                (t..frames)
                    .step_by(n)
                    .map(|k| searched(&scene(rate, octets, tgn, snr, mix(seed, k as u64))))
                    .collect::<Vec<_>>()
            });
            let all: Vec<_> = r.into_iter().flatten().flatten().collect();
            if all.len() != frames {
                eprintln!("rxlink search: {} of {frames} frames run", all.len());
            }
            let of = |what: usize| -> String {
                (0..SEARCHES.len())
                    .map(|i| {
                        let c = all.iter().filter(|o| o[i][what]).count();
                        format!("{:>6.4}", c as f64 / all.len().max(1) as f64)
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let lost = |i: usize| {
                let c = |a: usize, b: usize| all.iter().filter(|o| !o[a][2] && o[b][2]).count();
                format!("{}/{}", c(i, 1), c(1, i))
            };
            println!(
                "  {snr:>4} evt {}\n       acq {}\n       dec {}   lost 2A,B {}  4A,B {}\n       els {}",
                of(3),
                of(0),
                of(2),
                lost(3),
                lost(5),
                of(1)
            );
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("search") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return search(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("hard") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return hard(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("weights") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return weights(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("masters") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return masters(n.unwrap_or(400), false);
    }
    if std::env::args().nth(1).as_deref() == Some("spur") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return spur(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("spuridle") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return spur_idle(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("pair") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return pair(n.unwrap_or(400));
    }
    if std::env::args().nth(1).as_deref() == Some("event") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return masters(n.unwrap_or(400), true);
    }
    if std::env::args().nth(1).as_deref() == Some("noise") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return noise(n.unwrap_or(8));
    }
    if std::env::args().nth(1).as_deref() == Some("ceiling") {
        let n = std::env::args().nth(2).and_then(|s| s.parse().ok());
        return ceiling(n.unwrap_or(400));
    }
    let frames: usize = match std::env::args().nth(1).map(|s| s.parse()) {
        None => 400,
        Some(Ok(n)) if n > 0 => n,
        _ => {
            eprintln!("usage: rxlink [frames per point] [S bits]");
            return ExitCode::FAILURE;
        }
    };
    let s_bits = match std::env::args().nth(2).map(|s| s.parse::<u32>()) {
        None => None,
        Some(Ok(b)) if (8..=40).contains(&b) => Some(b),
        _ => {
            eprintln!("usage: rxlink [frames per point] [S bits, 8 to 40]");
            return ExitCode::FAILURE;
        }
    };
    let _ = S_BITS.set(s_bits);
    let float = match std::env::args().nth(3).as_deref() {
        None => false,
        Some("float") => true,
        Some(_) => {
            eprintln!("usage: rxlink [frames per point] [S bits, 8 to 40] [float]");
            return ExitCode::FAILURE;
        }
    };
    let _ = FLOAT.set(float);
    let links: [(&str, &[usize]); 5] = [
        ("1 chain", &[0]),
        ("2 on 1", &[0, 0]),
        ("2 on 2", &[0, 1]),
        ("4 on 2", &[0, 0, 1, 1]),
        ("8 on 4", &[0, 0, 1, 1, 2, 2, 3, 3]),
    ];
    // Where each rate's single-chain curve starts falling in TGn D, and how far each doubling
    // of the chains moves it (from a 20-frame survey).
    let rates = [
        (Rate::R6, 3.0, 3.0),
        (Rate::R24, 13.5, 4.5),
        (Rate::R54, 23.5, 5.0),
    ];
    println!(
        "# rxlink: PER of 1000-octet frames, {frames} frames a point, static TGn D per chain, ±40 ppm, the window known; float / integer (default words, link constants' S cut: {s_bits:?}, every factor: {float})"
    );
    for (ri, (rate, top, step)) in rates.into_iter().enumerate() {
        println!("\n## {} Mb/s", rate.mbps());
        for (li, (name, groups)) in links.iter().enumerate() {
            let start = top - step * (groups.len() as f64).log2() - 1.5;
            let (mut cf, mut ci) = (Vec::new(), Vec::new());
            let mut line = format!("{name:>8}:");
            for k in 0..14 {
                let snr = start + 1.5 * k as f64;
                let (pf, pi) = per(
                    rate,
                    groups,
                    snr,
                    frames,
                    (ri * 1000 + li * 100 + k) as u64 + 1,
                );
                cf.push((snr, pf));
                ci.push((snr, pi));
                line += &format!("  {snr:>5.1} {pf:.3}/{pi:.3}");
                if pf == 0.0 && pi == 0.0 {
                    break;
                }
            }
            println!("{line}");
            match (crossing(&cf), crossing(&ci)) {
                (Some(a), Some(b)) => println!(
                    "#   10 % PER: float {a:.2} dB, integer {b:.2} dB, loss {:+.2} dB",
                    b - a
                ),
                (a, b) => println!("#   10 % PER: float {a:?}, integer {b:?} (not crossed)"),
            }
        }
    }
    ExitCode::SUCCESS
}
