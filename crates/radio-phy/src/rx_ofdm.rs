//! OFDM receiver after acquisition (R0-09), float reference: channel estimate from the long
//! training field, pilot phase tracking, one-tap equaliser, soft demapper, and the decode of
//! SIGNAL and DATA down to the PSDU (IEEE 802.11-2020 §17.3). The mirror of [`crate::ppdu`].
//!
//! Input: the stream after the front's CFO correction ([`crate::rx_front::correct`]) and the
//! first sample of T1's FFT window ([`crate::rx_front::Acquisition::fft_start`], which already
//! includes the timing back-off). Definitions that the fixed-point model and the RTL will have
//! to match — the soft-value scaling above all — are in `docs/gates/rx_ofdm.md`.

use std::f64::consts::PI;

use crate::channel::{fft, Sample};
use crate::convolutional::{CodeRate, ConvolutionalEncoder};
use crate::interleaver::interleaved_index;
use crate::mapper::mean_energy;
use crate::modulation::Modulation;
use crate::ofdm::{
    data_subcarriers, fft_bin, pilot_polarity, CP_LEN, FFT_SIZE, PILOT_BASE, PILOT_SUBCARRIERS,
    SYMBOL_LEN,
};
use crate::ppdu::{data_symbols, long_training_sequence, Rate, MAX_PSDU_LEN};
use crate::scrambler::Scrambler;
use crate::viterbi::{decode, Termination, ViterbiError, SOFT_CLIP, SOFT_MAX};

/// A channel estimate: the complex gain of each FFT bin (zero on unused bins).
pub type ChannelEstimate = [Sample; FFT_SIZE];

/// Receiver settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RxOfdmConfig {
    /// Largest soft magnitude handed to the Viterbi decoder (with `mid_rise`: the largest
    /// magnitude index; the values then reach 2·soft_max + 1).
    pub soft_max: i32,
    /// Soft metric (in half minimum distances of the constellation, on a subcarrier of mean
    /// gain) that maps to `soft_max`.
    pub clip: f64,
    /// Remove the common phase of each symbol measured on its four pilots.
    pub pilot_tracking: bool,
    /// Track the timing drift of a sample-clock offset on the pilots' phase slope (needs
    /// `pilot_tracking`).
    pub timing_tracking: bool,
    /// Quantise without a zero level (mid-rise): the magnitude index i = ⌊|x|·(soft_max+1)/clip⌋,
    /// at most `soft_max`, comes out as ±(2i + 1), so a weak bit keeps its sign instead of
    /// becoming an erasure. `soft_max + 1` magnitudes and a sign: the same word as the
    /// rounding quantiser. An experiment of the G2 sweep (`rxper softg4`); the integer path
    /// does not have it.
    pub mid_rise: bool,
}

impl Default for RxOfdmConfig {
    /// The Viterbi decoder's contract: 4-bit soft values, clip 1.5 (`docs/gates/viterbi.md`).
    fn default() -> Self {
        Self {
            soft_max: SOFT_MAX,
            clip: SOFT_CLIP,
            pilot_tracking: true,
            timing_tracking: true,
            mid_rise: false,
        }
    }
}

/// Standard deviation assumed for one symbol's slope measurement on a flat channel, radians
/// per subcarrier: what it is at the sensitivity limit (0.0155 measured at 3.5 dB). At a
/// higher SNR the measurement is better than assumed and the tracker merely learns more slowly
/// than it could. It sets how fast the measurements outweigh the prior on the drift.
pub const TIMING_MEASUREMENT_STD: f64 = 0.016;
/// A measurement whose variance is more than this many times the nominal one is not used: a
/// pilot that weak has a phase that wraps, and the channel estimate's own noise makes its gain
/// look larger than it is, so the variance computed for it is too small as well.
pub const TIMING_MAX_VARIANCE: f64 = 3.0;
/// Prior on the clock offset when nothing is known: the standard's worst case between two
/// stations, ppm (IEEE 802.11-2020 §17.3.9.5–6: ±20 ppm each).
pub const TIMING_PRIOR_PPM: f64 = 40.0;
/// Prior on the error of a clock offset taken from the front's CFO, ppm.
pub const TIMING_HINT_PPM: f64 = 2.0;

/// The timing tracker's state across the symbols of a PPDU.
///
/// The pilots of each symbol measure the slope of the phase across the subcarriers. A window
/// late by δ samples against the channel estimate's turns subcarrier k by 2π·k·δ/64, so a
/// sample-clock offset shows as a slope that grows linearly with time: slope(t) = rate·t, t in
/// symbols from the middle of the long training field. But the measured slope also has a part
/// that does not grow: the channel estimate's own noise on the four pilots looks like a
/// constant slope (about 0.1 samples at the sensitivity limit). Following it would turn every
/// data subcarrier by an error the pilots alone have. So the tracker fits both, measured(t) =
/// offset + rate·t, by recursive least squares, and removes only rate·t from the data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tracking {
    /// Estimated drift of the slope, radians per subcarrier per symbol.
    pub rate: f64,
    /// Estimated constant part of the measured slope (not removed from the data).
    pub offset: f64,
    /// Covariance of (offset, rate) in units of the measurement variance: [offset, cross, rate].
    pub covariance: [f64; 3],
    /// Whole samples the FFT window has been moved (negative: earlier) to keep the slope left
    /// in the window within half a sample.
    pub shift: i64,
    /// Slope removed from the last symbol's data, radians per subcarrier (rate·t, less what
    /// the window's move took).
    pub slope: f64,
    /// The last symbol's measured slope against what was predicted, radians per subcarrier.
    pub measured: f64,
    /// rate·t of the last symbol, radians per subcarrier.
    pub drift: f64,
}

/// Slope per subcarrier of one sample of timing offset.
pub(crate) const ONE_SAMPLE: f64 = 2.0 * PI / FFT_SIZE as f64;

/// Drift of the slope per symbol for a clock offset in ppm.
fn rate_of(ppm: f64) -> f64 {
    ONE_SAMPLE * SYMBOL_LEN as f64 * ppm * 1e-6
}

impl Default for Tracking {
    /// Nothing known about the clock offset: [`TIMING_PRIOR_PPM`].
    fn default() -> Self {
        Self::with_prior(0.0, TIMING_PRIOR_PPM)
    }
}

impl Tracking {
    fn with_prior(ppm: f64, std_ppm: f64) -> Self {
        Self {
            rate: rate_of(ppm),
            offset: 0.0,
            // The offset's prior is flat: nothing is assumed about it.
            covariance: [
                1e6,
                0.0,
                (rate_of(std_ppm) / TIMING_MEASUREMENT_STD).powi(2),
            ],
            shift: 0,
            slope: 0.0,
            measured: 0.0,
            drift: 0.0,
        }
    }

    /// The tracker's start when the transmitter's clock is `ppm` fast against the receiver's
    /// ([`crate::channel::resample`]'s parameter), known to [`TIMING_HINT_PPM`]. A transmitter
    /// derives its carrier and its symbol clock from one oscillator (IEEE 802.11-2020
    /// §17.3.9.5–6), and so does this receiver, so a fast transmitter is also high in
    /// frequency and the front's CFO gives the offset: ppm = +CFO / carrier · 10⁶.
    pub fn from_clock_offset(ppm: f64) -> Self {
        Self::with_prior(ppm, TIMING_HINT_PPM)
    }

    /// A tracker that applies the drift of a clock offset of `ppm` and learns nothing.
    pub fn fixed(ppm: f64) -> Self {
        Self {
            covariance: [0.0; 3],
            ..Self::with_prior(ppm, 0.0)
        }
    }

    /// How late the nominal window of the last symbol was, in samples (the drift since the
    /// long training field).
    pub fn timing(&self) -> f64 {
        self.drift / ONE_SAMPLE
    }

    /// One symbol's measurement `error` (slope left after `predicted` was removed) at time `t`
    /// symbols, with variance `variance` in units of the nominal measurement's: the recursive
    /// least-squares step for measured = offset + rate·t.
    fn update(&mut self, error: f64, predicted: f64, t: f64, variance: f64) {
        self.measured = error;
        if !(variance > 0.0 && variance <= TIMING_MAX_VARIANCE) {
            // No usable pilot pair: the measurement says nothing.
            return;
        }
        let [pbb, pbr, prr] = self.covariance;
        // Gain K = P·φ / (φᵀ·P·φ + R), φ = (1, t).
        let (gb, gr) = (pbb + pbr * t, pbr + prr * t);
        let s = gb + gr * t + variance;
        let (kb, kr) = (gb / s, gr / s);
        let innovation = error + predicted - (self.offset + self.rate * t);
        self.offset += kb * innovation;
        self.rate += kr * innovation;
        self.covariance = [pbb - kb * gb, pbr - kb * gr, prr - kr * gr];
    }
}

/// Why a PPDU was not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxOfdmError {
    /// The stream ends before the field: `needed` samples, `have` given.
    Truncated {
        /// Samples the field needs.
        needed: usize,
        /// Samples in the stream.
        have: usize,
    },
    /// SIGNAL fails its even parity.
    SignalParity,
    /// SIGNAL's RATE bits are none of the eight rates.
    SignalRate([u8; 4]),
    /// SIGNAL's LENGTH is 0 (or a [`Signal`] handed in has a length outside 1…4095).
    SignalLength,
    /// The Viterbi decoder rejected the stream (cannot happen for whole symbols).
    Viterbi(ViterbiError),
    /// The first seven descrambled bits fit no scrambler state (they are all zero).
    ScramblerSeed,
}

impl std::fmt::Display for RxOfdmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RxOfdmError::Truncated { needed, have } => {
                write!(f, "stream of {have} samples, the field needs {needed}")
            }
            RxOfdmError::SignalParity => write!(f, "SIGNAL parity"),
            RxOfdmError::SignalRate(r) => write!(f, "SIGNAL rate bits {r:?}"),
            RxOfdmError::SignalLength => write!(f, "SIGNAL length 0"),
            RxOfdmError::Viterbi(e) => write!(f, "{e}"),
            RxOfdmError::ScramblerSeed => write!(f, "no scrambler seed"),
        }
    }
}

impl std::error::Error for RxOfdmError {}

/// The decoded SIGNAL field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// Rate of the DATA field.
    pub rate: Rate,
    /// PSDU length in octets, 1…4095.
    pub length: usize,
}

/// A decoded PPDU.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    /// The SIGNAL field.
    pub signal: Signal,
    /// The PSDU, `signal.length` octets.
    pub psdu: Vec<u8>,
    /// The transmitter's scrambler seed, recovered from the SERVICE field.
    pub scrambler_seed: u8,
    /// Common phase removed from each symbol (SIGNAL first), radians.
    pub common_phase: Vec<f64>,
    /// Timing drift tracked at each symbol (SIGNAL first), samples: [`Tracking::timing`].
    pub timing: Vec<f64>,
}

/// One equalised symbol: the 48 data points on the unnormalised constellation grid (±1, ±3, …)
/// and the weight of each (|H|² over the mean |H|² of the used subcarriers).
#[derive(Debug, Clone, PartialEq)]
pub struct Equalised {
    /// Data points in subcarrier order (−26 … 26 without DC and pilots), grid units.
    pub points: Vec<Sample>,
    /// Channel-state weight of each point.
    pub weights: Vec<f64>,
    /// Common phase measured on the pilots (0 without tracking), radians.
    pub common_phase: f64,
}

fn cmul(a: Sample, b: Sample) -> Sample {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn conj(a: Sample) -> Sample {
    (a.0, -a.1)
}

fn abs2(a: Sample) -> f64 {
    a.0 * a.0 + a.1 * a.1
}

/// The 64-point FFT of a 64-sample window (`None` for any other length).
fn fft64(window: &[Sample]) -> Option<Vec<Sample>> {
    (window.len() == FFT_SIZE)
        .then(|| fft(window).ok())
        .flatten()
}

/// Least-squares channel estimate from the two long training symbols: `ltf` holds T1 and T2
/// (128 samples from the FFT window's start). `None` if it is shorter.
///
/// H(k) = (T1(k) + T2(k)) / (2·L(k)) on the 52 used subcarriers (IEEE 802.11-2020 §17.3.3,
/// L(k) = ±1). No smoothing across subcarriers: the estimate's noise is half a data symbol's.
pub fn estimate_channel(ltf: &[Sample]) -> Option<ChannelEstimate> {
    let t1 = fft64(ltf.get(..FFT_SIZE)?)?;
    let t2 = fft64(ltf.get(FFT_SIZE..2 * FFT_SIZE)?)?;
    let mut h = [(0.0, 0.0); FFT_SIZE];
    for (k, &l) in (-26i8..=26).zip(long_training_sequence().iter()) {
        if l != 0 {
            let b = fft_bin(k);
            let s = 0.5 * f64::from(l);
            h[b] = (s * (t1[b].0 + t2[b].0), s * (t1[b].1 + t2[b].1));
        }
    }
    Some(h)
}

/// The noise of one chain's bins from its two long training symbols (128 samples from the FFT
/// window's start): both carry the same H·L (IEEE 802.11-2020 §17.3.3), so their difference is
/// noise alone, twice one symbol's: σ² = Σ|T1(k) − T2(k)|² / (2·52) over the used subcarriers.
/// A carrier offset left between the two symbols counts as noise in proportion to the chain's
/// signal. `None` if the field is shorter.
pub fn noise_variance(ltf: &[Sample]) -> Option<f64> {
    let t1 = fft64(ltf.get(..FFT_SIZE)?)?;
    let t2 = fft64(ltf.get(FFT_SIZE..2 * FFT_SIZE)?)?;
    let used = (-26i8..=26).filter(|&k| k != 0).map(fft_bin);
    let sum: f64 = used
        .map(|b| abs2((t1[b].0 - t2[b].0, t1[b].1 - t2[b].1)))
        .sum();
    Some(sum / 104.0)
}

/// The share of the signal in a chain's channel estimate, ρ = P/(P + σ²/2), P the mean of
/// |H(k)|² over the used subcarriers and σ²/2 the noise of the estimate from two symbols
/// ([`noise_variance`]): the Wiener factor, ρ·Ĥ being the linear estimate of H with the least
/// mean square error (Kay, Fundamentals of Statistical Signal Processing: Estimation Theory,
/// §12). Measured as (E|T1 + T2|² − E|T1 − T2|²)/E|T1 + T2|²; 0 where that is negative or the
/// chain gives nothing. `None` if the field is shorter.
pub fn signal_share(ltf: &[Sample]) -> Option<f64> {
    let h = estimate_channel(ltf)?;
    let used = (-26i8..=26).filter(|&k| k != 0).map(fft_bin);
    // |Ĥ|² = |T1 + T2|²/4, and noise_variance = Σ|T1 − T2|²/104.
    let mean = used.map(|b| abs2(h[b])).sum::<f64>() / 52.0;
    let noise = noise_variance(ltf)? / 2.0;
    Some(if mean > noise {
        (mean - noise) / mean
    } else {
        0.0
    })
}

/// The weights of a link's chains for [`equalise_weighted`], ρᵢ/σᵢ² ([`signal_share`],
/// [`noise_variance`]) over the largest of them. ρ keeps a chain that hears no signal out: 1/σ²
/// alone gives it a full weight, and with it the noise of its channel estimate. All 1 where
/// no chain hears a signal. `None` for a short field.
pub fn link_weights(ltfs: &[&[Sample]]) -> Option<Vec<f64>> {
    let of = |l: &&[Sample]| {
        let (share, noise) = (signal_share(l)?, noise_variance(l)?);
        Some(if share > 0.0 {
            share / noise.max(f64::MIN_POSITIVE)
        } else {
            0.0
        })
    };
    let w = ltfs.iter().map(of).collect::<Option<Vec<_>>>()?;
    let most = w.iter().copied().fold(0.0, f64::max);
    let weight = |v: &f64| if most > 0.0 { v / most } else { 1.0 };
    Some(w.iter().map(weight).collect())
}

/// Soft metrics of one axis value `v` (grid units) for `n` bits, appended to `out`.
///
/// Gray levels of §17.3.5.8: the first bit is the sign, each further bit folds the axis about
/// the middle of what is left (2 for 16-QAM; 4, then 2 for 64-QAM). The first bit's metric is
/// the distance to its only boundary, 0; this is the exact max-log metric near the boundaries
/// and smaller in magnitude away from them (`g1_rx_ofdm`).
fn demap_axis(v: f64, n: usize, out: &mut Vec<f64>) {
    // Bit 0 = 0 is the negative half.
    out.push(-v);
    let mut fold = v.abs();
    let mut centre = f64::from(1u32 << (n - 1));
    for _ in 1..n {
        // Outer levels carry 0, inner levels 1.
        let m = fold - centre;
        out.push(m);
        fold = m.abs();
        centre /= 2.0;
    }
}

/// Max-log soft metrics of one point, N_BPSC values, b0 first: positive means bit 0, and the
/// unit is half the minimum distance (a noiseless BPSK point gives ±1).
pub fn demap(point: Sample, modulation: Modulation) -> Vec<f64> {
    let n = modulation.bits_per_subcarrier();
    let mut out = Vec::with_capacity(n);
    if modulation == Modulation::Bpsk {
        demap_axis(point.0, 1, &mut out);
    } else {
        demap_axis(point.0, n / 2, &mut out);
        demap_axis(point.1, n / 2, &mut out);
    }
    out
}

/// The weights (outer pair −21/21, inner pair −7/7) of the timing measurement, from the
/// channel gains |H|² of the four pilots, one set a transceiver. A pilot's phase noise goes as
/// 1/|H|², a pair's product's as the sum of its two: for one transceiver the pair's weight is
/// the harmonic combination ab/(a + b) (from the estimate, the same for every symbol; the
/// pilots' own magnitudes are noisy), and one weak pilot makes its pair worthless. Summed over
/// transceivers, products of amplitude A_t = a_t·b_t whose noise goes as A_t·(a_t + b_t), the
/// weight is (Σ_t A_t)² / Σ_t A_t·(a_t + b_t), which is ab/(a + b) for one; a pair no
/// transceiver hears at both ends has none (`docs/gates/rx_ofdm.md`, R0-17).
pub fn timing_weights(gain: &[[f64; 4]]) -> (f64, f64) {
    let pair = |a: usize, b: usize| match gain {
        // One transceiver: the form the single-chain receiver has always had, to the bit.
        [g] => {
            let (x, y) = (g[a], g[b]);
            if x + y > 0.0 {
                x * y / (x + y)
            } else {
                0.0
            }
        }
        _ => {
            let s: f64 = gain.iter().map(|g| g[a] * g[b]).sum();
            let d: f64 = gain.iter().map(|g| g[a] * g[b] * (g[a] + g[b])).sum();
            if d > 0.0 {
                s * s / d
            } else {
                0.0
            }
        }
    };
    (pair(3, 0), pair(2, 1))
}

/// The timing tracker's step for one symbol (step 1 of [`equalise`]): `p` are the four pilots
/// P(k) at −21, −7, 7, 21, one set a transceiver (each with its own common phase, which the
/// pairs' products cancel before they are summed over the transceivers), `gain` each
/// transceiver's channel gains |H|² there ([`timing_weights`]), `mean_gain` that of all
/// chains over the 52 used subcarriers (any common scale), `polarity_index` the symbol's place in time. Leaves
/// the slope to remove in `tracking.slope`. The integer receiver's tracker is this fit in
/// its batch form (`rx_ofdm_fixed::FixedTracking`).
pub(crate) fn track_timing(
    p: &[[Sample; 4]],
    gain: &[[f64; 4]],
    mean_gain: f64,
    polarity_index: usize,
    tracking: &mut Tracking,
) {
    let turn = |v: Sample, angle: f64| cmul(v, (angle.cos(), angle.sin()));
    // Middle of T1 and T2 to the middle of this symbol's window: 112 samples for
    // SIGNAL, then 80 per symbol.
    let t = (FFT_SIZE + CP_LEN + FFT_SIZE / 2) as f64 / SYMBOL_LEN as f64 + polarity_index as f64;
    let moved = tracking.shift as f64 * ONE_SAMPLE;
    let predicted = tracking.rate * t;
    // Pilots at −21, −7, 7, 21: the outer pair spans 42 subcarriers, the inner 14. Each
    // transceiver's pairs, then their sum (from the first transceiver's term).
    let pairs = |p: &[Sample; 4]| {
        let q: Vec<Sample> = p
            .iter()
            .zip(&PILOT_SUBCARRIERS)
            .map(|(v, &c)| turn(*v, -f64::from(c) * (predicted + moved)))
            .collect();
        (cmul(q[3], conj(q[0])), cmul(q[2], conj(q[1])))
    };
    let add = |a: Sample, b: Sample| (a.0 + b.0, a.1 + b.1);
    let (outer, inner) = p
        .iter()
        .map(pairs)
        .reduce(|a, v| (add(a.0, v.0), add(a.1, v.1)))
        .unwrap_or(((0.0, 0.0), (0.0, 0.0)));
    // The pairs' weights from the channel gains ([`timing_weights`]).
    let (wo, wi) = timing_weights(gain);
    let den = 42.0 * 42.0 * wo + 14.0 * 14.0 * wi;
    let error = if den > 0.0 {
        (42.0 * wo * outer.1.atan2(outer.0) + 14.0 * wi * inner.1.atan2(inner.0)) / den
    } else {
        0.0
    };
    // The measurement's variance against a flat channel of the same mean gain (where
    // each pair's weight is half that gain): what the tracker trusts it by.
    let flat = (42.0 * 42.0 + 14.0 * 14.0) * mean_gain / 2.0;
    tracking.update(error, predicted, t, flat / den);
    tracking.drift = tracking.rate * t;
    tracking.slope = tracking.drift + moved;
}

/// Equalises one symbol: `window` is its 64-sample FFT window (moved by `tracking.shift`
/// samples from its nominal place), `polarity_index` the pilot polarity index (0 for SIGNAL,
/// k + 1 for DATA symbol k), which is also the symbol's place in time. `None` for a short
/// window.
///
/// With Z the window's FFT and P(k) = Z(k)·H*(k)·s(k) on the four pilots (s the transmitted
/// ±1, so P is a maximum-ratio weighted phasor):
/// 1. Timing: the slope predicted for this symbol (rate·t, less the window's moves) is
///    removed from the pilots; what is left between the pilots at ±21 and at ±7 is the
///    measurement (least squares over the two pairs, weighted by the channel gains of their
///    pilots), which updates the tracker ([`Tracking`]) with a variance from the same gains. The data are then turned back by the updated rate·t.
///    Beyond half a sample the window moves by one sample for the next symbol.
/// 2. Common phase φ = ∠Σ P(k)·e^(−j·k·slope).
/// 3. Each data point is Z(k)·H*(k)·e^(−j(φ + k·slope)) / (|H(k)|²·K_MOD), on the integer grid.
pub fn equalise(
    window: &[Sample],
    h: &ChannelEstimate,
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Option<Equalised> {
    equalise_chains(&[window], &[*h], polarity_index, modulation, cfg, tracking)
}

/// [`equalise`] over the chains of one link (R0-17, ADR 0009): one FFT window and one channel
/// estimate per chain, combined per subcarrier by maximal ratio, u(k) = Σᵢ Zᵢ(k)·Hᵢ*(k) and
/// g(k) = Σᵢ |Hᵢ(k)|², in place of one chain's Z·H* and |H|² everywhere: the pilots, the
/// timing's gains, the data points (u·e^(−j(φ + k·slope)) / (g·K_MOD)) and their weights (g
/// over its mean). The chains share one oscillator and sample clock, so one window position
/// and one tracker serve them all (`docs/gates/rx_ofdm.md`, G0 of 2026-12-14). Sums start
/// from the first chain's term, so one chain is [`equalise`] to the bit. `None` for a window
/// that is not 64 samples, no chain, or a different number of windows and estimates.
pub fn equalise_chains(
    windows: &[&[Sample]],
    channels: &[ChannelEstimate],
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Option<Equalised> {
    let one = vec![0; windows.len()];
    equalise_transceivers(
        windows,
        channels,
        &one,
        polarity_index,
        modulation,
        cfg,
        tracking,
    )
    .map(|(e, _)| e)
}

/// [`equalise_chains`] with a common phase per transceiver (R0-17, the founder's decision of
/// 2026-12-14, `docs/gates/rx_ofdm.md`): the chains share one reference clock (one window,
/// one tracker), but each transceiver's synthesiser turns its chains by a phase of its own.
/// `transceiver[i]` names chain i's transceiver, 0 to T − 1, each with at least one chain.
///
/// Per transceiver t: the pilots P_t(k) = Σ_{i∈t} Zᵢ(k)·Hᵢ*(k)·s(k) and the phase
/// φ_t = ∠Σ_k P_t(k)·e^(−j·k·slope). The timing sums each transceiver's pilot-pair products
/// (in which φ_t cancels). Each data point is Σ_t u_t(k)·e^(−j(φ_t + k·slope)) / (g(k)·K_MOD),
/// u_t = Σ_{i∈t} Zᵢ·Hᵢ*, g = Σᵢ |Hᵢ|² over all chains. Returns the symbol (its
/// `common_phase` transceiver 0's) and φ_t of each transceiver. One transceiver is the
/// one-phase receiver to the bit. `None` as [`equalise_chains`], and for a grouping of
/// another length or a transceiver with no chain.
pub fn equalise_transceivers(
    windows: &[&[Sample]],
    channels: &[ChannelEstimate],
    transceiver: &[usize],
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Option<(Equalised, Vec<f64>)> {
    let equal = vec![1.0; windows.len()];
    equalise_weighted(
        windows,
        channels,
        &equal,
        transceiver,
        polarity_index,
        modulation,
        cfg,
        tracking,
    )
}

/// [`equalise_transceivers`] with a weight wᵢ per chain (R0-20): wᵢ·Zᵢ·Hᵢ* and wᵢ·|Hᵢ|² in
/// place of Zᵢ·Hᵢ* and |Hᵢ|² in every sum. Maximal-ratio combining takes a chain by H*/σ²
/// (Goldsmith, Wireless Communications, §7.2.4), so wᵢ is 1/σᵢ² up to a common factor
/// ([`link_weights`]); all equal, it is [`equalise_transceivers`]. `None` also for another
/// number of weights.
#[allow(clippy::too_many_arguments)]
pub fn equalise_weighted(
    windows: &[&[Sample]],
    channels: &[ChannelEstimate],
    weight: &[f64],
    transceiver: &[usize],
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Option<(Equalised, Vec<f64>)> {
    if windows.is_empty() || [channels.len(), weight.len(), transceiver.len()] != [windows.len(); 3]
    {
        return None;
    }
    let n_tx = transceiver.iter().max().map_or(0, |&m| m + 1);
    if (0..n_tx).any(|t| !transceiver.contains(&t)) {
        return None;
    }
    let zs = windows
        .iter()
        .map(|w| fft64(w))
        .collect::<Option<Vec<_>>>()?;
    let add = |a: Sample, b: Sample| (a.0 + b.0, a.1 + b.1);
    // u_t(b) over transceiver t's chains and g(b) over all, from the first chain's term.
    let u = |t: usize, b: usize| {
        zs.iter()
            .zip(channels)
            .zip(weight)
            .zip(transceiver)
            .filter(|(_, &x)| x == t)
            .map(|(((z, h), &w), _)| {
                let v = cmul(z[b], conj(h[b]));
                (w * v.0, w * v.1)
            })
            .reduce(add)
            .unwrap_or((0.0, 0.0))
    };
    let g = |b: usize| {
        channels
            .iter()
            .zip(weight)
            .map(|(h, &w)| w * abs2(h[b]))
            .reduce(|a, v| a + v)
            .unwrap_or(0.0)
    };
    let turn = |v: Sample, angle: f64| cmul(v, (angle.cos(), angle.sin()));
    let used = (-26i8..=26).filter(|&k| k != 0);
    let mean_gain = used.map(|k| g(fft_bin(k))).sum::<f64>() / 52.0;
    let mut phases = vec![0.0; n_tx];
    if cfg.pilot_tracking {
        let polarity = f64::from(pilot_polarity(polarity_index));
        let p: Vec<[Sample; 4]> = (0..n_tx)
            .map(|t| {
                let mut p = [(0.0, 0.0); 4];
                for ((slot, &c), &base) in p.iter_mut().zip(&PILOT_SUBCARRIERS).zip(&PILOT_BASE) {
                    let v = u(t, fft_bin(c));
                    let s = polarity * f64::from(base);
                    *slot = (s * v.0, s * v.1);
                }
                p
            })
            .collect();
        if cfg.timing_tracking {
            // Each transceiver's pilot gains, Σ |Hᵢ|² over its chains.
            let gains: Vec<[f64; 4]> = (0..n_tx)
                .map(|t| {
                    PILOT_SUBCARRIERS.map(|c| {
                        channels
                            .iter()
                            .zip(weight)
                            .zip(transceiver)
                            .filter(|(_, &x)| x == t)
                            .map(|((h, &w), _)| w * abs2(h[fft_bin(c)]))
                            .reduce(|a, v| a + v)
                            .unwrap_or(0.0)
                    })
                })
                .collect();
            track_timing(&p, &gains, mean_gain, polarity_index, tracking);
        }
        let removed = if cfg.timing_tracking {
            tracking.slope
        } else {
            0.0
        };
        for (phase, p) in phases.iter_mut().zip(&p) {
            let sum = p
                .iter()
                .zip(&PILOT_SUBCARRIERS)
                .map(|(v, &c)| turn(*v, -f64::from(c) * removed))
                .fold((0.0, 0.0), |a, v| (a.0 + v.0, a.1 + v.1));
            *phase = sum.1.atan2(sum.0);
        }
    }
    // Without the tracker nothing is removed and the window stays, whatever the state says.
    let slope = if cfg.pilot_tracking && cfg.timing_tracking {
        tracking.slope
    } else {
        0.0
    };
    let grid = f64::from(mean_energy(modulation)).sqrt();
    let (mut points, mut weights) = (Vec::with_capacity(48), Vec::with_capacity(48));
    for c in data_subcarriers() {
        let b = fft_bin(c);
        let gain = g(b);
        let v = phases
            .iter()
            .enumerate()
            .map(|(t, &phi)| turn(u(t, b), -(phi + f64::from(c) * slope)))
            .reduce(add)
            .unwrap_or((0.0, 0.0));
        // A subcarrier with no gain carries no information: weight 0, any point.
        let scale = if gain > 0.0 { grid / gain } else { 0.0 };
        points.push((v.0 * scale, v.1 * scale));
        weights.push(if mean_gain > 0.0 {
            gain / mean_gain
        } else {
            0.0
        });
    }
    // A window one sample earlier takes 2π/64 off the slope left in it: keep that within half a
    // sample.
    if slope > ONE_SAMPLE / 2.0 {
        tracking.shift = tracking.shift.saturating_sub(1);
    } else if slope < -ONE_SAMPLE / 2.0 {
        tracking.shift = tracking.shift.saturating_add(1);
    }
    let common_phase = phases.first().copied().unwrap_or(0.0);
    Some((
        Equalised {
            points,
            weights,
            common_phase,
        },
        phases,
    ))
}

/// The soft values of one equalised symbol in coded order (deinterleaved), 48·N_BPSC values:
/// weight × metric × soft_max / clip, rounded half away from zero and saturated to ±soft_max.
/// This scaling is the demapper's contract with the Viterbi decoder (`docs/gates/viterbi.md`).
pub fn soft_bits(eq: &Equalised, modulation: Modulation, cfg: &RxOfdmConfig) -> Vec<i32> {
    // A negative `soft_max` would make an empty range to clamp to.
    let limit = f64::from(cfg.soft_max.max(0));
    let scale = limit / cfg.clip;
    let on_air: Vec<i32> = eq
        .points
        .iter()
        .zip(&eq.weights)
        .flat_map(|(p, w)| {
            demap(*p, modulation).into_iter().map(move |m| {
                let x = m * w;
                if cfg.mid_rise {
                    let i = (x.abs() * (limit + 1.0) / cfg.clip)
                        .floor()
                        .clamp(0.0, limit);
                    let v = 2 * (i as i32) + 1;
                    if x < 0.0 {
                        -v
                    } else {
                        v
                    }
                } else {
                    (x * scale).round().clamp(-limit, limit) as i32
                }
            })
        })
        .collect();
    // The interleaver sends coded bit k to position interleaved_index(k). (A symbol with
    // fewer than 48 points has no such position: an erasure.)
    (0..on_air.len())
        .map(|k| {
            on_air
                .get(interleaved_index(k, modulation))
                .copied()
                .unwrap_or(0)
        })
        .collect()
}

/// First sample of the FFT window of symbol `i` after the long training field (0 = SIGNAL),
/// keeping the back-off `fft_start` has inside the cyclic prefix.
pub(crate) fn symbol_start(fft_start: usize, i: usize) -> usize {
    // Saturating: a start beyond any stream is reported as truncation, not as an overflow.
    fft_start
        .saturating_add(2 * FFT_SIZE + CP_LEN)
        .saturating_add(SYMBOL_LEN.saturating_mul(i))
}

fn symbol_soft(
    y: &[Sample],
    fft_start: usize,
    i: usize,
    h: &ChannelEstimate,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Result<(Vec<i32>, f64), RxOfdmError> {
    let nominal = symbol_start(fft_start, i);
    // The window as the timing loop has moved it.
    let start = i64::try_from(nominal)
        .ok()
        .and_then(|n| n.checked_add(tracking.shift))
        .and_then(|n| usize::try_from(n).ok());
    let end = start.and_then(|s| s.checked_add(FFT_SIZE));
    let truncated = RxOfdmError::Truncated {
        needed: end.unwrap_or(usize::MAX),
        have: y.len(),
    };
    let window = start
        .zip(end)
        .and_then(|(s, e)| y.get(s..e))
        .ok_or(truncated)?;
    let eq = equalise(window, h, i, modulation, cfg, tracking).ok_or(truncated)?;
    Ok((soft_bits(&eq, modulation, cfg), eq.common_phase))
}

fn signal_with_phase(
    y: &[Sample],
    fft_start: usize,
    h: &ChannelEstimate,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
) -> Result<(Signal, f64), RxOfdmError> {
    // IEEE 802.11-2020 §17.3.4: one BPSK rate-1/2 symbol; RATE, reserved, LENGTH (LSB first),
    // even parity over the first 17 bits, six tail zeros.
    let (soft, phase) = symbol_soft(y, fft_start, 0, h, Modulation::Bpsk, cfg, tracking)?;
    Ok((signal_from_soft(&soft)?, phase))
}

/// The SIGNAL field from the 48 soft values of its symbol.
pub(crate) fn signal_from_soft(soft: &[i32]) -> Result<Signal, RxOfdmError> {
    signal_checked(soft).map(|s| s.0)
}

/// How SIGNAL's 48 coded bits stand to the decoded field encoded again. A soft value of 0
/// (an erasure) is in neither count. A field read from a true SIGNAL agrees in nearly all
/// 48; one read from noise behind a true preamble finds mostly erasures; one read from
/// noise alone disagrees in many. The decoder's one parity bit and its eight rate patterns
/// pass a quarter of all noise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalCheck {
    /// Coded bits whose soft value has the sign of the encoded field's bit.
    pub agree: usize,
    /// Coded bits whose soft value has the other sign.
    pub disagree: usize,
}

/// The SIGNAL field from the 48 deinterleaved soft values of its symbol, with its
/// [`SignalCheck`].
pub fn signal_checked(soft: &[i32]) -> Result<(Signal, SignalCheck), RxOfdmError> {
    let (field, check) = signal_field(soft)?;
    field.map(|s| (s, check))
}

/// The SIGNAL field (or the check it fails) and its [`SignalCheck`], which is formed whether
/// the field passes or not (`hw/rtl/rx_signal.sv` reports it either way). The outer error is the
/// decoder's only.
pub fn signal_field(
    soft: &[i32],
) -> Result<(Result<Signal, RxOfdmError>, SignalCheck), RxOfdmError> {
    let bits =
        decode(soft, CodeRate::R1_2, Termination::ZeroAfter(24)).map_err(RxOfdmError::Viterbi)?;
    // Rate 1/2: two coded bits per decoded bit, in the order the soft values came.
    let coded = ConvolutionalEncoder::new().encode(&bits);
    let count = |other: bool| {
        coded
            .iter()
            .zip(soft)
            .filter(|(&c, &v)| v != 0 && ((v < 0) != (c == 1)) == other)
            .count()
    };
    let check = SignalCheck {
        agree: count(false),
        disagree: count(true),
    };
    Ok((field_of(&bits), check))
}

/// The field's checks on SIGNAL's decoded bits, in order: parity, rate, length.
fn field_of(bits: &[u8]) -> Result<Signal, RxOfdmError> {
    let field = bits.get(..18).ok_or(RxOfdmError::SignalParity)?;
    if field.iter().fold(0u8, |p, b| p ^ b) != 0 {
        return Err(RxOfdmError::SignalParity);
    }
    let rate_bits = [field[0], field[1], field[2], field[3]];
    let rate = Rate::from_signal_bits(rate_bits).ok_or(RxOfdmError::SignalRate(rate_bits))?;
    let length = (5..17)
        .rev()
        .fold(0usize, |a, i| (a << 1) | usize::from(field[i]));
    if !(1..=MAX_PSDU_LEN).contains(&length) {
        return Err(RxOfdmError::SignalLength);
    }
    Ok(Signal { rate, length })
}

/// Decodes the SIGNAL field with the given channel estimate; `fft_start` as in [`decode_ppdu`].
///
/// The reserved bit is not checked (a receiver must not reject a frame for it, §17.3.4.3).
pub fn decode_signal(
    y: &[Sample],
    fft_start: usize,
    h: &ChannelEstimate,
    cfg: &RxOfdmConfig,
) -> Result<Signal, RxOfdmError> {
    signal_with_phase(y, fft_start, h, cfg, &mut Tracking::default()).map(|s| s.0)
}

/// What the tracking loops did at each symbol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SymbolLog {
    /// Common phase removed, radians.
    pub common_phase: Vec<f64>,
    /// Timing drift tracked, samples ([`Tracking::timing`]).
    pub timing: Vec<f64>,
}

/// The decoded DATA field before descrambling: N_SYM·N_DBPS bits (SERVICE, PSDU, tail, pad as
/// the transmitter's [`crate::ppdu::data_bits`]). `tracking` is the timing loop's state after
/// SIGNAL (or its default); `log` receives one entry per DATA symbol.
pub fn decode_data_bits(
    y: &[Sample],
    fft_start: usize,
    h: &ChannelEstimate,
    signal: Signal,
    cfg: &RxOfdmConfig,
    tracking: &mut Tracking,
    log: &mut SymbolLog,
) -> Result<Vec<u8>, RxOfdmError> {
    let Signal { rate, length } = signal;
    if !(1..=MAX_PSDU_LEN).contains(&length) {
        return Err(RxOfdmError::SignalLength);
    }
    let symbols = data_symbols(rate, length);
    let needed = symbol_start(fft_start, symbols).saturating_add(FFT_SIZE);
    if y.len() < needed {
        return Err(RxOfdmError::Truncated {
            needed,
            have: y.len(),
        });
    }
    let mut soft = Vec::with_capacity(symbols * 48 * rate.modulation().bits_per_subcarrier());
    for i in 1..=symbols {
        let (s, phase) = symbol_soft(y, fft_start, i, h, rate.modulation(), cfg, tracking)?;
        soft.extend(s);
        log.common_phase.push(phase);
        log.timing.push(tracking.timing());
    }
    // §17.3.5.3: the encoder is back in state 0 after SERVICE, the PSDU and the six tail bits.
    let end = 16 + 8 * length + 6;
    decode(&soft, rate.code_rate(), Termination::ZeroAfter(end)).map_err(RxOfdmError::Viterbi)
}

/// Decodes a PPDU with a given channel estimate (a genie's, in the gates).
pub fn decode_ppdu_with_channel(
    y: &[Sample],
    fft_start: usize,
    h: &ChannelEstimate,
    cfg: &RxOfdmConfig,
) -> Result<Decoded, RxOfdmError> {
    decode_tracked(y, fft_start, h, cfg, Tracking::default())
}

fn decode_tracked(
    y: &[Sample],
    fft_start: usize,
    h: &ChannelEstimate,
    cfg: &RxOfdmConfig,
    mut tracking: Tracking,
) -> Result<Decoded, RxOfdmError> {
    let (signal, phase) = signal_with_phase(y, fft_start, h, cfg, &mut tracking)?;
    let mut log = SymbolLog {
        common_phase: vec![phase],
        timing: vec![tracking.timing()],
    };
    let bits = decode_data_bits(y, fft_start, h, signal, cfg, &mut tracking, &mut log)?;
    descramble(&bits, signal, log)
}

/// The scrambler seed whose first seven outputs are `head` (the received first seven SERVICE
/// bits, IEEE 802.11-2020 §17.3.5.5); `None` when they are all zero, which no seed gives.
pub fn scrambler_seed_of(head: &[u8]) -> Option<u8> {
    (1u8..128)
        .find(|&s| Scrambler::new(s).is_ok_and(|mut sc| sc.scramble(head).iter().all(|b| *b == 0)))
}

/// The PSDU from the decoded DATA field: scrambler seed, descrambling, octets.
pub(crate) fn descramble(
    bits: &[u8],
    signal: Signal,
    log: SymbolLog,
) -> Result<Decoded, RxOfdmError> {
    // §17.3.5.5: the first seven SERVICE bits are zero, so their scrambled values are the
    // scrambler's first seven outputs and identify its seed. (Hardware loads them as the state;
    // the model searches the 127 seeds.) An error in these seven bits loses the frame.
    let head = bits.get(..7).ok_or(RxOfdmError::ScramblerSeed)?;
    let scrambler_seed = scrambler_seed_of(head).ok_or(RxOfdmError::ScramblerSeed)?;
    let clear = Scrambler::new(scrambler_seed)
        .map_err(|_| RxOfdmError::ScramblerSeed)?
        .scramble(bits);
    let psdu = clear
        .get(16..16 + 8 * signal.length)
        .ok_or(RxOfdmError::ScramblerSeed)?
        .chunks(8)
        .map(|c| c.iter().rev().fold(0u8, |a, &b| (a << 1) | b))
        .collect();
    Ok(Decoded {
        signal,
        psdu,
        scrambler_seed,
        common_phase: log.common_phase,
        timing: log.timing,
    })
}

/// Decodes the PPDU whose first long training symbol's FFT window starts at `fft_start`.
pub fn decode_ppdu(
    y: &[Sample],
    fft_start: usize,
    cfg: &RxOfdmConfig,
) -> Result<Decoded, RxOfdmError> {
    decode_ppdu_from(y, fft_start, cfg, Tracking::default())
}

/// [`decode_ppdu`] with the timing loop started from `tracking`
/// ([`Tracking::from_clock_offset`]).
pub fn decode_ppdu_from(
    y: &[Sample],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    tracking: Tracking,
) -> Result<Decoded, RxOfdmError> {
    let needed = fft_start.saturating_add(2 * FFT_SIZE);
    let h = y
        .get(fft_start..needed)
        .and_then(estimate_channel)
        .ok_or(RxOfdmError::Truncated {
            needed,
            have: y.len(),
        })?;
    decode_tracked(y, fft_start, &h, cfg, tracking)
}

/// [`decode_ppdu_from`] over the N chains of a link on T transceivers (R0-17,
/// [`equalise_transceivers`]): `ys[i]` chain i's stream, all sampled together (one window
/// position, moved alike), `transceiver[i]` its transceiver. Each chain's channel from its
/// own long training symbols; SIGNAL and every DATA symbol combined over the chains; the
/// log's common phase is transceiver 0's. One chain is [`decode_ppdu_from`]. A grouping that
/// does not fit the chains (another count, or a transceiver with no chain) is reported as a
/// truncated stream of no samples; chains of different lengths are read as far as the
/// shortest.
pub fn decode_ppdu_transceivers(
    ys: &[&[Sample]],
    transceiver: &[usize],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    mut tracking: Tracking,
) -> Result<Decoded, RxOfdmError> {
    let bad = RxOfdmError::Truncated { needed: 0, have: 0 };
    let n_tx = transceiver.iter().max().map_or(0, |&m| m + 1);
    if ys.is_empty()
        || ys.len() != transceiver.len()
        || (0..n_tx).any(|t| !transceiver.contains(&t))
    {
        return Err(bad);
    }
    // The shortest chain bounds what can be read.
    let have = ys.iter().map(|y| y.len()).min().unwrap_or(0);
    let needed = fft_start.saturating_add(2 * FFT_SIZE);
    let hs = ys
        .iter()
        .map(|y| y.get(fft_start..needed).and_then(estimate_channel))
        .collect::<Option<Vec<_>>>()
        .ok_or(RxOfdmError::Truncated { needed, have })?;
    let symbol = |i: usize, modulation: Modulation, tracking: &mut Tracking| {
        let start = i64::try_from(symbol_start(fft_start, i))
            .ok()
            .and_then(|n| n.checked_add(tracking.shift))
            .and_then(|n| usize::try_from(n).ok());
        let end = start.and_then(|s| s.checked_add(FFT_SIZE));
        let truncated = RxOfdmError::Truncated {
            needed: end.unwrap_or(usize::MAX),
            have,
        };
        let windows = ys
            .iter()
            .map(|y| start.zip(end).and_then(|(s, e)| y.get(s..e)))
            .collect::<Option<Vec<_>>>()
            .ok_or(truncated)?;
        let (eq, _) =
            equalise_transceivers(&windows, &hs, transceiver, i, modulation, cfg, tracking)
                .ok_or(truncated)?;
        Ok::<_, RxOfdmError>((soft_bits(&eq, modulation, cfg), eq.common_phase))
    };
    let (soft, phase) = symbol(0, Modulation::Bpsk, &mut tracking)?;
    let signal = signal_from_soft(&soft)?;
    let mut log = SymbolLog {
        common_phase: vec![phase],
        timing: vec![tracking.timing()],
    };
    let Signal { rate, length } = signal;
    if !(1..=MAX_PSDU_LEN).contains(&length) {
        return Err(RxOfdmError::SignalLength);
    }
    let symbols = data_symbols(rate, length);
    let needed = symbol_start(fft_start, symbols).saturating_add(FFT_SIZE);
    if have < needed {
        return Err(RxOfdmError::Truncated { needed, have });
    }
    let mut all = Vec::with_capacity(symbols * 48 * rate.modulation().bits_per_subcarrier());
    for i in 1..=symbols {
        let (s, phase) = symbol(i, rate.modulation(), &mut tracking)?;
        all.extend(s);
        log.common_phase.push(phase);
        log.timing.push(tracking.timing());
    }
    // §17.3.5.3: the encoder is back in state 0 after SERVICE, the PSDU and the six tail bits.
    let end = 16 + 8 * length + 6;
    let bits = decode(&all, rate.code_rate(), Termination::ZeroAfter(end))
        .map_err(RxOfdmError::Viterbi)?;
    descramble(&bits, signal, log)
}
