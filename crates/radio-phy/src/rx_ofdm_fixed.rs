//! The OFDM receiver's data path in integers (R0-09 G2, stage A): FFT, channel estimate,
//! equaliser, demapper and soft values as the hardware computes them. The definitions, the
//! table of widths and the budget are in `docs/gates/rx_ofdm.md` (G0 of 2026-11-19, stage A);
//! the float receiver [`crate::rx_ofdm`] is the reference it is measured against (gate G2,
//! `tests/g2_rx_ofdm.rs`).
//!
//! The float receiver divides every data point by |H|² and multiplies its metric by the weight
//! |H|²/mean. Here the two cancel: with Hs = T1 + T2 (twice the channel), u = Z·Hs* and
//! g = |Hs|², the soft value is (2·√E·52·soft_max/clip)·m/Σg, where m is the demapper's value
//! on u with its thresholds scaled by g. One division per packet and modulation.
//!
//! The timing tracker (stage B, [`FixedTracking`]) is the float one's
//! ([`crate::rx_ofdm::Tracking`]) least-squares fit in its batch form: integer sums and one
//! division per symbol, the pilot pairs' weights three quotients per packet
//! ([`tracker_constants`]). No floating point between the samples and the soft values; the
//! tracker's start from a clock offset in ppm is the one conversion at the boundary.

use std::f64::consts::PI;

use crate::channel::Sample;
use crate::fixed::{quantize, Overflow, QFormat, Rounding};
use crate::interleaver::interleaved_index;
use crate::mapper::mean_energy;
use crate::modulation::Modulation;
use crate::ofdm::{
    data_subcarriers, fft_bin, pilot_polarity, FFT_SIZE, PILOT_BASE, PILOT_SUBCARRIERS,
};
use crate::ppdu::{data_symbols, long_training_sequence};
use crate::rx_front_fixed::{
    cordic_table, cordic_with, nco_table, rotate_with, FixedRxConfig, IQ, Y_BITS,
};
use crate::rx_ofdm::{
    descramble, signal_checked, symbol_start, Decoded, RxOfdmConfig, RxOfdmError, Signal,
    SignalCheck, SymbolLog, TIMING_MEASUREMENT_STD, TIMING_PRIOR_PPM,
};
use crate::viterbi::{decode, decode_windowed, Termination, TRACEBACK_DEPTH};

/// How the integer path weighs the chains of a link (R0-20, `docs/gates/rx_ofdm.md`): from
/// Dᵢ = Σ|T1ᵢ(k) − T2ᵢ(k)|² and Sᵢ = Σ|T1ᵢ(k) + T2ᵢ(k)|² over the used subcarriers, noise alone
/// and the channel with its noise. (D over the 12 other bins where that is more: a tone there.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkWeight {
    /// Every chain alike.
    #[default]
    Equal,
    /// (Sᵢ − Dᵢ)/(Sᵢ·Dᵢ), the float receiver's ρᵢ/σᵢ² (`rx_ofdm::link_weights`), from the three
    /// operands' leading bits ([`WEIGHT_OPERAND`] more than these), rounded to this
    /// many leading bits (1 to 24) and a shift: 1 is a power of two. A chain's subcarriers with
    /// a tone on them ([`TONE_LIMIT`], [`TONE_BESIDE`]) are left out of its S and of the link, not of its D; a
    /// link of one chain keeps them.
    Heard(u32),
}

/// The fractional bits of [`FixedLink::weight`]. They span what 1/D can at the
/// default widths (D under 2^39): a chain with next
/// to no noise may have the largest weight by far while its channel is next to nothing, and the
/// good chains must not round to 0 against it. The hardware needs no wide word for them, only a
/// longer shift.
pub const WEIGHT_BITS: u32 = 40;

/// The leading bits of S − D, S and D that go into a weight, over the bits the weight is rounded
/// to; the rest is cut off.
pub const WEIGHT_OPERAND: u32 = 2;

/// The bits a weighted chain's term of u and g keeps under their unit: each term is cut to them
/// (floor) before the sum over the chains, so that the hardware's adders need the result's
/// width and not the products'.
pub const WEIGHT_GUARD: u32 = 2;

/// A subcarrier of a chain is taken for a tone, not a channel, if its |T1 + T2|² is longer by
/// more than this than the fourth smallest of the chain's eight groups' largest. Lengths are in
/// quarters of a bit: four times the bit length plus the two bits under the leading one, near
/// four times the logarithm; ten are a power ratio of about 6. A group is the subcarriers of
/// eight neighbouring FFT bins. A tone on a subcarrier is the same in both training symbols: to D
/// and S it is a signal without noise.
///
/// It stands in for 16 times the median of the 52, which needs a sort; whole bit lengths in its
/// place lost far more to a tone over a packet. A fading channel is taken for a tone too now and
/// then: about 0.2 points of the frames more than by that median (`docs/gates/rx_ofdm.md`, 2026-12-30).
pub const TONE_LIMIT: u32 = 10;

/// A weaker subcarrier is taken for a tone too if it is longer by more than this, in quarters of a
/// bit (a power ratio of about 3), than each used subcarrier next to it, and by more than
/// [`TONE_BESIDE_FLOOR`] than the groups' fourth: a channel changes little from one subcarrier to
/// the next, a tone stands alone. The floor keeps out the noise of a weak chain, which without it
/// cost 1.9 points of the frames (`docs/gates/rx_ofdm.md`, 2026-12-30).
pub const TONE_BESIDE: u32 = 6;

/// See [`TONE_BESIDE`]; a power ratio of about 2.4.
pub const TONE_BESIDE_FLOOR: u32 = 5;

/// The FFT bins of the used subcarriers of a chain that hold a tone (see [`TONE_LIMIT`] and
/// [`TONE_BESIDE`]).
fn tones(t1: &[IQ; FFT_SIZE], t2: &[IQ; FFT_SIZE]) -> Vec<usize> {
    let length = |k: usize| {
        let r = i128::from(t1[k].0 + t2[k].0);
        let i = i128::from(t1[k].1 + t2[k].1);
        // Two bits more, so that the shortest have two under the leading one.
        let p = (r * r + i * i) << 2;
        let n = bit_len(p);
        4 * n + (p >> n.saturating_sub(3)) as u32 % 4
    };
    let used = || (-26i8..=26).filter(|&k| k != 0).map(fft_bin);
    let mut largest = [0u32; 8];
    for k in used() {
        largest[k >> 3] = largest[k >> 3].max(length(k));
    }
    largest.sort_unstable();
    let limit = largest[3] + TONE_LIMIT;
    let over_beside = |k: usize| {
        used()
            .filter(|&n| n + 1 == k || n == k + 1)
            .all(|n| length(k) > length(n) + TONE_BESIDE)
    };
    used()
        .filter(|&k| {
            length(k) > limit || (length(k) > largest[3] + TONE_BESIDE_FLOOR && over_beside(k))
        })
        .collect()
}

/// The chains' weights from their (D, S), the largest in [2^([`WEIGHT_BITS`] − 1),
/// 2^`WEIGHT_BITS`]. 0 for a chain with S ≤ D: it hears no signal (or is dead). D counts as at
/// least 1. All alike where every weight is 0.
fn weights_of(ds: &[(i128, i128)], by: LinkWeight) -> Vec<i64> {
    let LinkWeight::Heard(bits) = by else {
        return vec![1; ds.len()];
    };
    let bits = bits.clamp(1, 24);
    // v = m·2^e, m of `bits` bits, rounded (half up; a carry leaves 2^bits).
    let of = |&(d, s): &(i128, i128)| {
        let d = d.max(1);
        if s <= d {
            return None;
        }
        // S and D of the widest words, each cut to 60 bits so that their product fits: S's
        // cut leaves the quotient (S − D)/S as it is, D's goes to the exponent.
        let cut_s = bit_len(s).saturating_sub(60);
        let cut = bit_len(d).saturating_sub(60);
        let num = (s - d) >> cut_s;
        let up = 126 - bit_len(num);
        // The three to their leading bits: the hardware divides words this short.
        let lead = |v: i128| {
            let c = bit_len(v).saturating_sub(bits + WEIGHT_OPERAND);
            (v >> c) << c
        };
        let q = (lead(num) << up) / (lead(s >> cut_s) * lead(d >> cut));
        let drop = bit_len(q).saturating_sub(bits);
        let m = if drop == 0 {
            q
        } else {
            ((q >> (drop - 1)) + 1) >> 1
        };
        Some((m, i64::from(drop) - i64::from(up) - i64::from(cut)))
    };
    let v: Vec<Option<(i128, i64)>> = ds.iter().map(of).collect();
    let top = |&(m, e): &(i128, i64)| e + i64::from(bit_len(m));
    let Some(most) = v.iter().flatten().map(top).max() else {
        return vec![1; ds.len()];
    };
    let place = |v: &Option<(i128, i64)>| match v {
        Some((m, e)) => {
            let up = i64::from(WEIGHT_BITS) + e - most;
            let shift = u32::try_from(up.unsigned_abs()).unwrap_or(127).min(127);
            (if up >= 0 { m << shift } else { m >> shift }) as i64
        }
        None => 0,
    };
    v.iter().map(place).collect()
}

/// Widths of the integer data path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedOfdmConfig {
    /// Bits Z of the input samples (the front's CFO-corrected stream,
    /// [`crate::rx_front_fixed::handoff_fixed`]).
    pub in_bits: u32,
    /// Left shift of the input into the FFT word (fractional bits kept through the stages).
    pub in_shift: u32,
    /// Bits W of every FFT stage and of the bins, saturating.
    pub fft_bits: u32,
    /// Bit s set: the outputs of stage s (0 first) are halved. Three bits set: the float
    /// transform over 8.
    pub fft_halve: u8,
    /// Bits T of the twiddle ROM, Q(T, T − 2) as the transmitter's.
    pub twiddle_bits: u32,
    /// Bits U of the products u = Z·Hs* and g = |Hs|² after the per-packet shift.
    pub prod_bits: u32,
    /// Fractional bits C of the demapper's threshold constants.
    pub kappa_bits: u32,
    /// Fractional bits F of the per-modulation scale constant.
    pub scale_frac: u32,
    /// Fractional bits R of the tracker's drift rate (units of 2π/2^P per subcarrier per fifth
    /// of a symbol).
    pub rate_frac: u32,
    /// Bits M the denominator of the tracker's per-packet quotients is normalised to.
    pub track_bits: u32,
    /// Fractional bits K of the two pilot-pair coefficients.
    pub coef_frac: u32,
    /// Fractional bits V of the measurement's relative variance.
    pub var_frac: u32,
    /// Over T > 1 transceivers, the bits the larger pilot-pair sum S is cut to before the
    /// tracker's constants are formed ([`link_tracker_constants`]; R0-17 gate 3b, its G2 in
    /// `docs/gates/rx_track.md`); `None`: not cut.
    pub link_s_bits: Option<u32>,
    /// With `link_s_bits`: each of S_o, S_i, D_o, D_i and Σg cut to `link_s_bits` bits by its
    /// own shift, the products aligned after, so that every product is bounded; `false`: D by
    /// 2k as S by k (gate 3b's first G2).
    pub link_float: bool,
    /// The weights of a link's chains; the hardware has [`LinkWeight::Equal`].
    pub link_weight: LinkWeight,
    /// Half a table address is added to the data path's rotation phases before the table is
    /// addressed (rounding instead of the front's truncation).
    pub rot_round: bool,
    /// The Viterbi decoder's traceback window for the DATA field, in trellis steps
    /// ([`crate::viterbi::decode_windowed`]: the hardware's decoder, ADR 0010); 0: a
    /// traceback over the whole block ([`crate::viterbi::decode`]).
    pub traceback: usize,
    /// The front's rotator (P, L, Q) and CORDIC (N, W_c, A), shared.
    pub front: FixedRxConfig,
}

impl Default for FixedOfdmConfig {
    /// The working widths (`docs/gates/rx_ofdm.md`; the G2 sweep confirms or changes them).
    fn default() -> Self {
        Self {
            // ADR 0008, decision 1: the hand-off's 13 bits, one fractional bit.
            in_bits: Y_BITS,
            in_shift: 1,
            fft_bits: 16,
            fft_halve: 0b10_1010,
            twiddle_bits: 12,
            prod_bits: 16,
            kappa_bits: 10,
            scale_frac: 4,
            rate_frac: 10,
            track_bits: 16,
            coef_frac: 16,
            var_frac: 10,
            // R0-17 gate 3b (docs/gates/rx_track.md, rx_channel.md, 2026-12-16): the hardware's
            // form of the constants over T > 1.
            link_s_bits: Some(16),
            link_float: true,
            link_weight: LinkWeight::Equal,
            rot_round: true,
            traceback: TRACEBACK_DEPTH,
            front: FixedRxConfig::default(),
        }
    }
}

impl FixedOfdmConfig {
    /// Whether the widths are usable: every product fits 64 bits (W ≤ 30), the input fits
    /// the FFT word, the front's widths are valid. The functions here do nothing otherwise.
    pub fn is_valid(&self) -> bool {
        (2..=24).contains(&self.in_bits)
            && self.in_shift <= 8
            && self.in_bits + self.in_shift <= self.fft_bits
            && self.fft_bits <= 30
            && self.fft_halve < 64
            && (4..=24).contains(&self.twiddle_bits)
            && (6..=40).contains(&self.prod_bits)
            && (2..=20).contains(&self.kappa_bits)
            && self.scale_frac <= 8
            && self.rate_frac <= 20
            && (4..=30).contains(&self.track_bits)
            && (4..=24).contains(&self.coef_frac)
            && (2..=16).contains(&self.var_frac)
            && self.front.nco_phase_bits >= 8
            && self.front.is_valid()
            && self.front.angle_bits <= self.front.nco_phase_bits
    }
}

/// v / 2^s, rounded half to even.
fn rsh_even(v: i128, s: u32) -> i128 {
    if s == 0 {
        return v;
    }
    let floor = v >> s;
    let rem = v - (floor << s);
    let half = 1i128 << (s - 1);
    if rem > half || (rem == half && floor & 1 == 1) {
        floor + 1
    } else {
        floor
    }
}

/// `v` saturated to a `bits`-wide two's-complement word.
fn sat(v: i128, bits: u32) -> i64 {
    let top = (1i128 << (bits - 1)) - 1;
    v.clamp(-top - 1, top) as i64
}

fn bit_len(v: i128) -> u32 {
    i128::BITS - v.unsigned_abs().leading_zeros()
}

/// Float samples as `bits`-wide integers: round(x·`full_scale`), half away from zero,
/// saturated (an ADC and the scaling in front of it, for the gates and measurements). A
/// sample that is not a number is 0.
pub fn to_fixed(x: &[Sample], full_scale: f64, bits: u32) -> Vec<IQ> {
    let bits = bits.clamp(2, 48);
    let q = |v: f64| {
        let r = (v * full_scale).round();
        if r.is_nan() {
            0
        } else {
            sat(r.clamp(-1e18, 1e18) as i128, bits)
        }
    };
    x.iter().map(|s| (q(s.0), q(s.1))).collect()
}

/// e^(−j2πk/64), k < 32, in Q(T, T − 2), half to even: the transmitter's twiddle ROM
/// conjugated. A constant ROM in the RTL.
fn twiddles(fx: &FixedOfdmConfig) -> Option<[IQ; FFT_SIZE / 2]> {
    let format = QFormat::new(fx.twiddle_bits, fx.twiddle_bits - 2).ok()?;
    let mut rom = [(0i64, 0i64); FFT_SIZE / 2];
    for (k, w) in rom.iter_mut().enumerate() {
        let phase = 2.0 * PI * k as f64 / FFT_SIZE as f64;
        let q = |v: f64| quantize(v, format, Rounding::HalfEven, Overflow::Saturate).ok();
        *w = (q(phase.cos())?, q(-phase.sin())?);
    }
    Some(rom)
}

/// The FFT's twiddle ROM, e^(−j2πk/64) for k < 32 in Q(T, T − 2), half to even (the RTL's
/// generated ROM, `rvec fft64-rom`). `None` for unusable widths.
pub fn fft64_twiddles(fx: &FixedOfdmConfig) -> Option<[IQ; FFT_SIZE / 2]> {
    if !fx.is_valid() {
        return None;
    }
    twiddles(fx)
}

/// The window's samples as the FFT takes them (`in_bits` wide, the receiver's input): each
/// saturated to `in_bits` and shifted left by `in_shift` into the word, then transformed by
/// [`fft64_fixed`]. The receiver's own transform of a window; `fft64`'s G3 reference.
pub fn fft64_window_fixed(window: &[IQ], fx: &FixedOfdmConfig) -> Option<[IQ; FFT_SIZE]> {
    if !fx.is_valid() {
        return None;
    }
    window_fft(window, fx, &tables(fx)?)
}

/// The 64-point forward FFT of 64 samples already in the W-bit word: radix 2, decimation in
/// time, every butterfly output narrowed to W bits (half to even, saturating), the stages of
/// [`FixedOfdmConfig::fft_halve`] halved. `None` for another length or unusable widths.
pub fn fft64_fixed(x: &[IQ], fx: &FixedOfdmConfig) -> Option<[IQ; FFT_SIZE]> {
    if !fx.is_valid() {
        return None;
    }
    fft_with(x, fx, &twiddles(fx)?)
}

// IEEE 802.11-2020 §17.3.5.10: the transmitter's 64-point inverse transform; this is its
// forward counterpart, over 8.
fn fft_with(x: &[IQ], fx: &FixedOfdmConfig, rom: &[IQ; FFT_SIZE / 2]) -> Option<[IQ; FFT_SIZE]> {
    if x.len() != FFT_SIZE {
        return None;
    }
    let ft = fx.twiddle_bits - 2;
    let w_bits = fx.fft_bits;
    let mut v = [(0i64, 0i64); FFT_SIZE];
    for (k, slot) in v.iter_mut().enumerate() {
        // Bit-reversed order; the input saturates into the word.
        let s = x[(k as u8).reverse_bits() as usize >> 2];
        *slot = (sat(i128::from(s.0), w_bits), sat(i128::from(s.1), w_bits));
    }
    let mut half = 1;
    let mut stage = 0;
    while half < FFT_SIZE {
        let step = FFT_SIZE / (2 * half);
        let down = ft + u32::from(fx.fft_halve >> stage & 1);
        let narrow = |t: i128| sat(rsh_even(t, down), w_bits);
        for start in (0..FFT_SIZE).step_by(2 * half) {
            for j in 0..half {
                let w = rom[j * step];
                let (a, b) = (v[start + j], v[start + j + half]);
                let (wr, wi) = (i128::from(w.0), i128::from(w.1));
                let (br, bi) = (i128::from(b.0), i128::from(b.1));
                // w·b with T − 2 fractional bits, exact.
                let (tr, ti) = (wr * br - wi * bi, wr * bi + wi * br);
                let (ar, ai) = (i128::from(a.0) << ft, i128::from(a.1) << ft);
                v[start + j] = (narrow(ar + tr), narrow(ai + ti));
                v[start + j + half] = (narrow(ar - tr), narrow(ai - ti));
            }
        }
        half *= 2;
        stage += 1;
    }
    Some(v)
}

/// The channel as the integer path keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedChannel {
    /// Hs(k) = L(k)·(T1(k) + T2(k)) per FFT bin: twice the channel; 0 off the 52 used
    /// subcarriers. W + 2 bits: W + 1 hold every sum but +2^W, which L(k) = −1 makes of two
    /// bins at −2^(W−1) (`docs/gates/rx_channel.md`, G0).
    pub hs: [IQ; FFT_SIZE],
    /// The per-packet right shift of u and g.
    pub shift: u32,
    /// g(k) = |Hs(k)|² after the shift, U − 1 bits.
    pub gain: [i64; FFT_SIZE],
    /// Σ g over the 52 used subcarriers.
    pub gain_sum: i64,
}

/// The ROMs and derived constants of one configuration.
#[derive(Debug, Clone)]
pub(crate) struct Tables {
    twiddle: [IQ; FFT_SIZE / 2],
    nco: Vec<IQ>,
    cordic: Vec<i64>,
}

pub(crate) fn tables(fx: &FixedOfdmConfig) -> Option<Tables> {
    fx.is_valid().then_some(())?;
    Some(Tables {
        twiddle: twiddles(fx)?,
        nco: nco_table(&fx.front),
        cordic: cordic_table(&fx.front),
    })
}

fn window_fft(window: &[IQ], fx: &FixedOfdmConfig, t: &Tables) -> Option<[IQ; FFT_SIZE]> {
    if window.len() != FFT_SIZE {
        return None;
    }
    let x: Vec<IQ> = window
        .iter()
        .map(|s| {
            // The input saturates to its stated width, then takes its place in the word.
            (
                sat(i128::from(s.0), fx.in_bits) << fx.in_shift,
                sat(i128::from(s.1), fx.in_bits) << fx.in_shift,
            )
        })
        .collect();
    fft_with(&x, fx, &t.twiddle)
}

/// The channel from the two long training symbols: `ltf` holds T1 and T2 (128 samples from
/// the FFT window's start, `in_bits` wide). `None` if it is shorter or the widths unusable.
pub fn estimate_channel_fixed(ltf: &[IQ], fx: &FixedOfdmConfig) -> Option<FixedChannel> {
    channel_with(ltf, fx, &tables(fx)?)
}

pub(crate) fn channel_with(ltf: &[IQ], fx: &FixedOfdmConfig, t: &Tables) -> Option<FixedChannel> {
    let t1 = window_fft(ltf.get(..FFT_SIZE)?, fx, t)?;
    let t2 = window_fft(ltf.get(FFT_SIZE..2 * FFT_SIZE)?, fx, t)?;
    channel_from_bins(&t1, &t2, fx)
}

/// The channel from the two long training symbols' bins (`fft64_fixed`'s output, bin order,
/// `fft_bits` wide): the part of [`estimate_channel_fixed`] after the transforms, which the
/// channel block (`hw/rtl/rx_channel.sv`, `docs/gates/rx_channel.md`) computes. Bins wider
/// than `fft_bits` are taken as they are (the transform never makes them). `None` for
/// unusable widths.
pub fn channel_from_bins(
    t1: &[IQ; FFT_SIZE],
    t2: &[IQ; FFT_SIZE],
    fx: &FixedOfdmConfig,
) -> Option<FixedChannel> {
    fx.is_valid().then_some(())?;
    let mut hs = [(0i64, 0i64); FFT_SIZE];
    let mut full = [0i128; FFT_SIZE];
    // IEEE 802.11-2020 §17.3.3: L(k) = ±1 on the 52 used subcarriers.
    for (k, &l) in (-26i8..=26).zip(long_training_sequence().iter()) {
        if l != 0 {
            let b = fft_bin(k);
            let l = i64::from(l);
            hs[b] = (l * (t1[b].0 + t2[b].0), l * (t1[b].1 + t2[b].1));
            full[b] = i128::from(hs[b].0) * i128::from(hs[b].0)
                + i128::from(hs[b].1) * i128::from(hs[b].1);
        }
    }
    // One shift for the packet: the largest gain just fits U − 1 bits.
    let largest = full.iter().copied().max().unwrap_or(0);
    let shift = bit_len(largest).saturating_sub(fx.prod_bits - 1);
    let mut gain = [0i64; FFT_SIZE];
    for (g, f) in gain.iter_mut().zip(&full) {
        *g = sat(rsh_even(*f, shift), fx.prod_bits);
    }
    let gain_sum = gain.iter().sum();
    Some(FixedChannel {
        hs,
        shift,
        gain,
        gain_sum,
    })
}

/// a·e^(jφ) for a P-bit phase φ, narrowed back to U bits (half to even, saturating).
fn rotate(a: IQ, phase: i64, fx: &FixedOfdmConfig, t: &Tables) -> IQ {
    let step = fx.front.nco_phase_bits - fx.front.nco_lut_bits;
    let half = if fx.rot_round && step > 0 {
        1i64 << (step - 1)
    } else {
        0
    };
    let r = rotate_with(phase.wrapping_add(half), &fx.front, &t.nco);
    let (ar, ai) = (i128::from(a.0), i128::from(a.1));
    let (rr, ri) = (i128::from(r.0), i128::from(r.1));
    let down = fx.front.nco_amp_bits - 1;
    (
        sat(rsh_even(ar * rr - ai * ri, down), fx.prod_bits),
        sat(rsh_even(ar * ri + ai * rr, down), fx.prod_bits),
    )
}

/// κ_c = round(c/(2·√E)·2^C): the constant of the demapper's threshold at grid value `c`, a
/// ROM entry (for C = 10: 324 for 16-QAM's c = 2; 316 and 158 for 64-QAM's c = 4 and 2).
/// 0 for unusable widths.
pub fn threshold_constant(c: u32, modulation: Modulation, fx: &FixedOfdmConfig) -> i64 {
    if !fx.is_valid() {
        return 0;
    }
    let kappa = f64::from(c) / (2.0 * f64::from(mean_energy(modulation)).sqrt());
    (kappa * f64::from(1u32 << fx.kappa_bits)).round() as i64
}

/// A = round(2·√E·52·soft_max/clip·2^F): the constant the per-packet scale is made from, one
/// per modulation and soft format (for six bits, clip 2, F = 4: 25792, 36475, 81561, 167151).
/// 0 — every soft value an erasure — for a clip that is not a positive number, a negative
/// `soft_max` or unusable widths.
pub fn scale_constant(modulation: Modulation, cfg: &RxOfdmConfig, fx: &FixedOfdmConfig) -> i64 {
    if !fx.is_valid() {
        return 0;
    }
    let limit = f64::from(cfg.soft_max.max(0));
    let a = 2.0 * f64::from(mean_energy(modulation)).sqrt() * 52.0 * limit / cfg.clip
        * f64::from(1u32 << fx.scale_frac);
    if a.is_finite() && a > 0.0 {
        a.round().min(1e15) as i64
    } else {
        0
    }
}

/// The packet's soft scale for `modulation`: (q, n) with n the bit length of Σg and
/// q = ⌊A·2ⁿ/Σg⌋ (A = [`scale_constant`]), a soft value being |m|·q / 2^(n + F). One division
/// per packet and modulation in hardware (the channel block's quotients). q = 0 for Σg ≤ 0.
pub fn soft_scale(
    gain_sum: i64,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
) -> (i128, u32) {
    let a = i128::from(scale_constant(modulation, cfg, fx));
    let n = bit_len(i128::from(gain_sum));
    let q = if gain_sum > 0 {
        (a << n) / i128::from(gain_sum)
    } else {
        0
    };
    (q, n)
}

/// round(κ_c·g): the demapper's threshold at grid value `c` on a subcarrier of gain `g`.
fn threshold(g: i64, c: u32, modulation: Modulation, fx: &FixedOfdmConfig) -> i64 {
    let k = i128::from(threshold_constant(c, modulation, fx));
    rsh_even(i128::from(g) * k, fx.kappa_bits) as i64
}

/// The demapper's values of one axis `v` for `n` bits (IEEE 802.11-2020 §17.3.5.8 Gray
/// levels, as [`crate::rx_ofdm::demap`]), thresholds scaled by the gain.
fn demap_axis(
    v: i64,
    g: i64,
    n: usize,
    modulation: Modulation,
    fx: &FixedOfdmConfig,
    out: &mut Vec<i64>,
) {
    out.push(-v);
    let mut fold = v.abs();
    let mut centre = 1u32 << (n - 1);
    for _ in 1..n {
        let m = fold - threshold(g, centre, modulation, fx);
        out.push(m);
        fold = m.abs();
        centre /= 2;
    }
}

/// The timing tracker's per-packet constants, from the channel gains of the four pilots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrackerConstants {
    /// Coefficient of the outer pair's angle (pilots at ±21), K fractional bits:
    /// 3·N_o/(14·D).
    pub outer: i64,
    /// Coefficient of the inner pair's angle (pilots at ±7), K fractional bits: N_i/(14·D).
    pub inner: i64,
    /// The measurement's variance against a flat channel of the same mean gain, V fractional
    /// bits: 5·Σg·a·b/(52·D), saturated to [`variance_max`] (V + 2 bits; only values up to 3
    /// nominal ones are used). 0: neither pair has both its pilots (or the variance is below
    /// 2^−V).
    pub variance: i64,
}

impl TrackerConstants {
    /// Whether the packet's measurements go into the fit: a variance above 0 and at most 3
    /// nominal ones ([`crate::rx_ofdm::TIMING_MAX_VARIANCE`]).
    pub fn usable(&self, fx: &FixedOfdmConfig) -> bool {
        fx.var_frac <= 16 && self.variance > 0 && self.variance <= MAX_VARIANCE << fx.var_frac
    }
}

/// The tracker's constants for one packet. With g the gains at −21, −7, 7, 21, a = g₀ + g₃
/// and b = g₁ + g₂, the float tracker's pair weights g₀g₃/a and g₁g₂/b are cleared of their
/// divisions: N_o = g₀·g₃·b, N_i = g₁·g₂·a, D = 9·N_o + N_i. D is cut to M bits (and the
/// numerators by the same shift, truncating) and three quotients are taken: the slope left
/// in a symbol is `outer`·∠outer + `inner`·∠inner, its variance `variance`. All zero for
/// unusable widths, no pair with both its pilots, or gains no estimate can produce. A pair
/// whose two pilots are both gone has no weight; the other pair measures alone.
pub fn tracker_constants(ch: &FixedChannel, fx: &FixedOfdmConfig) -> TrackerConstants {
    constants_of(ch, fx).unwrap_or_default()
}

fn constants_of(ch: &FixedChannel, fx: &FixedOfdmConfig) -> Option<TrackerConstants> {
    let mut g = [0i128; 4];
    for (slot, &c) in g.iter_mut().zip(&PILOT_SUBCARRIERS) {
        *slot = i128::from(ch.gain[fft_bin(c)].max(0));
    }
    constants_one(g, ch.gain_sum, fx)
}

/// [`tracker_constants`] from the four pilot gains `g` and Σg (one transceiver).
fn constants_one(g: [i128; 4], gain_sum: i64, fx: &FixedOfdmConfig) -> Option<TrackerConstants> {
    fx.is_valid().then_some(())?;
    // A pair with both pilots gone has no weight and must not take the other pair's with
    // it: its sum counts as 1 (the pair's own numerator is 0 either way).
    let (a, b) = (
        g[0].checked_add(g[3])?.max(1),
        g[1].checked_add(g[2])?.max(1),
    );
    let no = g[0].checked_mul(g[3])?.checked_mul(b)?;
    let ni = g[1].checked_mul(g[2])?.checked_mul(a)?;
    let spread = i128::from(gain_sum.max(0)).checked_mul(a)?.checked_mul(b)?;
    finish_constants(no, ni, spread, fx)
}

/// The three quotients from the cleared numerators N_o, N_i and the variance's numerator
/// Σg·(the factor the weights were cleared by): D = 9·N_o + N_i cut to M bits, and the rest
/// by the same shift.
fn finish_constants(
    no: i128,
    ni: i128,
    spread: i128,
    fx: &FixedOfdmConfig,
) -> Option<TrackerConstants> {
    let d = no.checked_mul(9)?.checked_add(ni)?;
    if d <= 0 {
        return None;
    }
    let s = bit_len(d).saturating_sub(fx.track_bits);
    let dn = d >> s;
    // Rounded half up; everything here is non-negative.
    let coefficient = |num: i128| -> Option<i64> {
        let q = ((num << (fx.coef_frac + 1)).checked_add(14 * dn)?) / (28 * dn);
        i64::try_from(q).ok()
    };
    let variance = ((spread >> s).checked_mul(5)? << fx.var_frac) / (52 * dn);
    // Saturated to the register's V + 2 bits: every value it changes is above the
    // MAX_VARIANCE nominal ones, which are not used either way.
    let variance = variance.min(variance_max(fx));
    Some(TrackerConstants {
        outer: coefficient(3 * (no >> s))?,
        inner: coefficient(ni >> s)?,
        variance: i64::try_from(variance).ok()?,
    })
}

/// The largest variance [`tracker_constants`] reports: 2^(V + 2) − 1, the register's V + 2
/// bits (the channel block, `docs/gates/rx_channel.md`), above `MAX_VARIANCE`·2^V.
pub fn variance_max(fx: &FixedOfdmConfig) -> i128 {
    (1i128 << (fx.var_frac + 2)) - 1
}

/// A measurement whose variance is more than this many times the nominal one is not used
/// ([`crate::rx_ofdm::TIMING_MAX_VARIANCE`], an integer here).
const MAX_VARIANCE: i64 = 3;

/// Widths of the tracker's counting registers ([`FixedTracking`]): n, Στ, Στ². The others
/// follow the phase width P: z is P − 2 bits, Σz P + 9, Στz P + 21, δ P + R − 4.
const N_BITS: u32 = 11;
const S1_BITS: u32 = 23;
const S2_BITS: u32 = 35;

/// Fractional bits of the clock-ratio register ([`clock_ratio`]).
pub const CLOCK_RATIO_FRAC: u32 = 20;

/// The channel's fs/fc as the 16-bit register of ADR 0008's decision 7:
/// round(`sample_rate_hz`/`carrier_hz`·2^20). 3616 for 20 MHz at 5.8 GHz; ratios below
/// 1/16 fit (160 MHz at 2.6 GHz is 64 528). `None` when the ratio is not a number, rounds
/// to 0 or does not fit. A float helper for the MAC's side: the receiver sees the register only.
pub fn clock_ratio(sample_rate_hz: f64, carrier_hz: f64) -> Option<u16> {
    let v = (sample_rate_hz / carrier_hz * f64::from(1u32 << CLOCK_RATIO_FRAC)).round();
    (v >= 1.0 && v <= f64::from(u16::MAX)).then_some(v as u16)
}

/// The timing tracker's state across the symbols of a PPDU, in integers: the float
/// [`crate::rx_ofdm::Tracking`]'s fit measured(τ) = offset + rate·τ in its batch form. Time τ
/// is in fifths of a symbol from the middle of the long training field (7 for SIGNAL, then
/// 5 per symbol: 112 samples and 80), phases in units of 2π/2^P per subcarrier (one sample
/// of timing is 2^(P−6)), rates with R more fractional bits per unit of τ.
///
/// The sums n, Στ, Στ², Σz, Στz of the measurements z (each taken against the prior rate)
/// give the correction to the prior rate as one quotient per symbol,
/// δ = 2^R·(n·Στz − Στ·Σz) / (n·(Στ² + λ) − (Στ)²), truncated toward zero, where λ is the
/// prior's weight times the packet's variance.
///
/// The registers, for P = 22 and R = 10. z is 20 bits signed (P − 2) and saturates: 8
/// samples of timing, a prior on the clock offset wrong by 190 ppm over the longest frame
/// (the standard's worst case is 40). δ is 28 bits signed (P + R − 4) and saturates. n is
/// 11 bits, Στ 23 and Στ² 35 unsigned, Σz 31 (P + 9) and Στz 43 (P + 21) signed: the longest
/// frame, 1367 symbols with one measurement each, cannot overflow them (the model
/// saturates them all the same, for a caller that feeds a symbol twice). The numerator is
/// then 55 bits, 65 with its R fractional bits, and the divisor 43. With a signal present
/// nothing saturates; when the signal ends inside a frame the pilots are noise, the
/// measurement no longer answers the prediction and the rate runs away, in the float
/// tracker and here alike — here up to z's limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedTracking {
    /// Prior drift rate (R fractional bits).
    pub rate0: i64,
    /// Weight of the prior: 25·(σ/drift per symbol of the prior's deviation)², σ the nominal
    /// measurement's deviation ([`TIMING_MEASUREMENT_STD`]). Negative: the tracker learns
    /// nothing and applies `rate0`.
    pub weight: i64,
    /// Learned correction δ to `rate0` (R fractional bits).
    pub delta: i64,
    /// Whole samples the FFT window has been moved (negative: earlier).
    pub shift: i64,
    /// Slope removed from the last symbol's data: its drift plus what the window's moves
    /// took.
    pub theta: i64,
    /// The last symbol's drift, (rate0 + δ)·τ.
    pub drift: i64,
    /// The last symbol's measured slope against what was predicted.
    pub measured: i64,
    n: i128,
    s1: i128,
    s2: i128,
    y0: i128,
    y1: i128,
}

impl FixedTracking {
    /// A tracker whose prior is a clock offset of `ppm` (the transmitter fast against the
    /// receiver) known to `std_ppm` (1 σ); `std_ppm` of 0 or less: applied and never
    /// corrected. The one place a float enters: in hardware the rate comes from the front's
    /// CFO word times a constant of the channel, and the two weights used are ROM constants.
    /// Values that are not numbers give a rate of 0 and a tracker that learns nothing.
    pub fn start(ppm: f64, std_ppm: f64, fx: &FixedOfdmConfig) -> Self {
        let p = fx.front.nco_phase_bits.clamp(8, 40);
        // A fifth of a symbol is 16 samples; a sample of timing is 2^(P−6) units of slope.
        let per_ppm = 16e-6 * (1u64 << (p - 6)) as f64 * f64::from(1u32 << fx.rate_frac.min(20));
        let limit = (1u64 << (p - 6 + fx.rate_frac.min(20))) as f64;
        let rate0 = if ppm.is_finite() {
            (ppm * per_ppm).round().clamp(-limit, limit) as i64
        } else {
            0
        };
        // σ against the drift per symbol of one deviation of the prior, squared, in τ units.
        let per_symbol = 2.0 * PI / FFT_SIZE as f64 * 80e-6 * std_ppm;
        let weight = if std_ppm.is_finite() && std_ppm > 0.0 && ppm.is_finite() {
            (25.0 * (TIMING_MEASUREMENT_STD / per_symbol).powi(2))
                .round()
                .clamp(0.0, (1u64 << 40) as f64) as i64
        } else {
            -1
        };
        Self {
            rate0,
            weight,
            delta: 0,
            shift: 0,
            theta: 0,
            drift: 0,
            measured: 0,
            n: 0,
            s1: 0,
            s2: 0,
            y0: 0,
            y1: 0,
        }
    }

    /// Nothing known about the clock offset: the standard's worst case as the prior
    /// ([`TIMING_PRIOR_PPM`]).
    pub fn unknown(fx: &FixedOfdmConfig) -> Self {
        Self::start(0.0, TIMING_PRIOR_PPM, fx)
    }

    /// The start when the front's CFO gave the clock offset
    /// ([`crate::rx_ofdm::Tracking::from_clock_offset`]).
    pub fn from_clock_offset(ppm: f64, fx: &FixedOfdmConfig) -> Self {
        Self::start(ppm, crate::rx_ofdm::TIMING_HINT_PPM, fx)
    }

    /// The start from the front's CFO word, in integers (ADR 0008, decision 7): `cfo_word`
    /// in 2π/2^P per sample ([`crate::rx_front_fixed::FixedAcquisition::cfo_phase`], P the
    /// one of `fx.front`) and `ratio` the channel's fs/fc from [`clock_ratio`], the register
    /// the MAC writes when it tunes. Both ends derive carrier and sample clock from one
    /// oscillator (IEEE 802.11-2020 §17.3.9.5–6), so the clock offset is
    /// ε = word·(fs/fc)/2^P, the drift in a fifth of a symbol 16·ε samples of 2^(P−6) slope
    /// units each: rate0 = word·`ratio`/2^(22−R), half to even, in a signed register of
    /// P − 6 + R bits — one multiplication per packet, where the hand-off's stream starts.
    /// A P-bit word and a 16-bit ratio stay below 2^(P+R−7) and always fit; a word no
    /// accumulator holds saturates at the register's ends. The
    /// prior's weight is the constant of [`Self::from_clock_offset`]
    /// ([`crate::rx_ofdm::TIMING_HINT_PPM`]).
    pub fn from_cfo_word(cfo_word: i64, ratio: u16, fx: &FixedOfdmConfig) -> Self {
        let r = fx.rate_frac.min(20);
        let p = fx.front.nco_phase_bits.clamp(8, 40);
        let product = i128::from(cfo_word) * i128::from(ratio);
        let rate0 = sat(rsh_even(product, CLOCK_RATIO_FRAC + 2 - r), p - 6 + r);
        Self {
            rate0,
            ..Self::from_clock_offset(0.0, fx)
        }
    }

    /// A tracker that applies the drift of a clock offset of `ppm` and learns nothing.
    pub fn fixed(ppm: f64, fx: &FixedOfdmConfig) -> Self {
        Self::start(ppm, 0.0, fx)
    }

    /// How late the nominal window of the last symbol was, in samples.
    pub fn timing(&self, fx: &FixedOfdmConfig) -> f64 {
        self.drift as f64 / (1u64 << (fx.front.nco_phase_bits.clamp(8, 40) - 6)) as f64
    }

    /// (rate0 + δ)·τ for symbol `i`, in slope units.
    fn drift_at(&self, i: usize, fx: &FixedOfdmConfig) -> i64 {
        let tau = 7 + 5 * i as i128;
        let rate = i128::from(self.rate0) + i128::from(self.delta);
        sat(
            rsh_even(rate.saturating_mul(tau), fx.rate_frac),
            fx.front.nco_phase_bits + 1,
        )
    }

    /// The prior's weight for a packet: `weight`·variance, half to even. Negative for a
    /// tracker that learns nothing.
    pub fn lambda(&self, c: &TrackerConstants, fx: &FixedOfdmConfig) -> i128 {
        if self.weight < 0 || fx.var_frac > 16 {
            return -1;
        }
        rsh_even(
            i128::from(self.weight) * i128::from(c.variance.max(0)),
            fx.var_frac,
        )
    }

    /// One symbol's measurement into the fit: `err` is the slope measured in symbol `i`
    /// (0 for SIGNAL) after the predicted drift was removed, `lambda` the prior's weight for
    /// this packet ([`FixedTracking::lambda`]). Updates δ. A tracker that learns nothing, a
    /// negative `lambda`, unusable widths or a symbol index beyond any frame's (1366) leave
    /// δ as it is.
    pub fn learn(&mut self, err: i64, i: usize, lambda: i128, fx: &FixedOfdmConfig) {
        self.measured = err;
        if self.weight < 0 || lambda < 0 || i > 1366 || !fx.is_valid() {
            return;
        }
        // Unsigned registers saturate at 2^bits − 1.
        let cap = |v: i128, bits: u32| v.clamp(0, (1i128 << bits) - 1);
        let tau = 7 + 5 * i as i128;
        // The measurement against the prior rate: what was predicted with δ comes back.
        let back = rsh_even(i128::from(self.delta) * tau, fx.rate_frac);
        let p = fx.front.nco_phase_bits;
        let z = i128::from(sat(i128::from(err).saturating_add(back), p - 2));
        self.n = cap(self.n + 1, N_BITS);
        self.s1 = cap(self.s1 + tau, S1_BITS);
        self.s2 = cap(self.s2 + tau * tau, S2_BITS);
        self.y0 = i128::from(sat(self.y0 + z, p + 9));
        self.y1 = i128::from(sat(self.y1 + tau * z, p + 21));
        // λ beyond 64 bits is a prior nothing outweighs; the divisor stays in range.
        let lambda = lambda.min(1i128 << 64);
        let det = self.n * (self.s2 + lambda) - self.s1 * self.s1;
        if det > 0 {
            let num = self.n * self.y1 - self.s1 * self.y0;
            self.delta = sat((num << fx.rate_frac) / det, p + fx.rate_frac - 4);
        }
    }

    /// The window's move after a symbol (the float receiver's): a sample earlier when the
    /// slope left in it, `theta`, is above half a sample (2^(P−7)), a sample later below minus
    /// half a sample.
    pub fn move_window(&mut self, fx: &FixedOfdmConfig) {
        let half = 1i64 << (fx.front.nco_phase_bits.clamp(8, 40) - 7);
        if self.theta > half {
            self.shift = self.shift.saturating_sub(1);
        } else if self.theta < -half {
            self.shift = self.shift.saturating_add(1);
        }
    }

    /// One symbol's tracker step from its pilots `p` at −21, −7, 7, 21 (U + 1 bits, the
    /// transmitted signs removed, [`symbol_pilots`]) and the packet's constants `c`, symbol
    /// `i` (0 for SIGNAL, k + 1 for DATA symbol k): the two pair angles, the measurement, the
    /// fit (when `c` is usable) and the slope θ to remove (`self.theta`, returned), as
    /// [`symbol_soft_fixed`] does before its soft pass; the window's move is
    /// [`Self::move_window`], after. What the tracker block computes (`hw/rtl/rx_track.sv`,
    /// `docs/gates/rx_track.md`). `None` for unusable widths.
    pub fn step(
        &mut self,
        p: &[IQ; 4],
        c: &TrackerConstants,
        i: usize,
        fx: &FixedOfdmConfig,
    ) -> Option<i64> {
        let t = tables(fx)?;
        track_fixed(std::slice::from_ref(p), c, i, self, fx, &t);
        Some(self.theta)
    }

    /// [`Self::step`] over a link's T transceivers (R0-17): `p[t]` transceiver t's pilots
    /// ([`link_symbol_pilots`]), each pair product summed over the transceivers before its
    /// angle, `c` the link's constants ([`link_tracker_constants`]). What the tracker block over
    /// T pilot sets computes (`docs/gates/rx_track.md`, G0 2026-12-15). One set is
    /// [`Self::step`]. `None` for unusable widths or no pilots.
    pub fn step_link(
        &mut self,
        p: &[[IQ; 4]],
        c: &TrackerConstants,
        i: usize,
        fx: &FixedOfdmConfig,
    ) -> Option<i64> {
        let t = tables(fx)?;
        if p.is_empty() {
            return None;
        }
        track_fixed(p, c, i, self, fx, &t);
        Some(self.theta)
    }
}

/// `v` wrapped to a `bits`-wide two's-complement word.
fn wrap(v: i128, bits: u32) -> i64 {
    let full = 1i128 << bits;
    ((v + full / 2).rem_euclid(full) - full / 2) as i64
}

/// The tracker's step for one symbol: the pilots `p` at −21, −7, 7, 21 (U bits, the
/// transmitted signs removed), symbol `i`. The angles of the two pairs' products come from
/// the CORDIC, widened to P bits; the predicted slope's turn (42 and 14 subcarriers of it)
/// is subtracted from them modulo a turn, which is the float tracker's rotation of the pilots
/// before it measures. Leaves the slope to remove in `tracking.theta`.
fn track_fixed(
    p: &[[IQ; 4]],
    c: &TrackerConstants,
    i: usize,
    tracking: &mut FixedTracking,
    fx: &FixedOfdmConfig,
    t: &Tables,
) {
    let p_bits = fx.front.nco_phase_bits;
    let moved = i128::from(tracking.shift) << (p_bits - 6);
    let predicted = i128::from(tracking.drift_at(i, fx)) + moved;
    let angle = |h: usize, l: usize, span: i128| -> i128 {
        // Σ_t hi_t·conj(lo_t) over the transceivers (each one's common phase cancels in its
        // own product), cut to the CORDIC's 64-bit inputs (it normalises further itself).
        let (mut re, mut im) = (0i128, 0i128);
        for q in p {
            let (ar, ai) = (i128::from(q[h].0), i128::from(q[h].1));
            let (br, bi) = (i128::from(q[l].0), i128::from(q[l].1));
            re += ar * br + ai * bi;
            im += ai * br - ar * bi;
        }
        let s = bit_len(re).max(bit_len(im)).saturating_sub(62);
        let a = cordic_with((re >> s) as i64, (im >> s) as i64, &fx.front, &t.cordic);
        let wide = i128::from(a) << (p_bits - fx.front.angle_bits);
        i128::from(wrap(wide - span * predicted, p_bits))
    };
    let (outer, inner) = (angle(3, 0, 42), angle(2, 1, 14));
    let err = rsh_even(
        i128::from(c.outer) * outer + i128::from(c.inner) * inner,
        fx.coef_frac,
    );
    // |e| is at most half a turn over 14: it fits P − 2 bits; the saturation is for
    // coefficients no estimate produces.
    let err = sat(err, p_bits);
    if c.usable(fx) {
        tracking.learn(err, i, tracking.lambda(c, fx), fx);
    } else {
        tracking.measured = err;
    }
    tracking.drift = tracking.drift_at(i, fx);
    tracking.theta = sat(i128::from(tracking.drift) + moved, p_bits + 1);
}

/// The soft values of one symbol in coded order (deinterleaved), 48·N_BPSC of them, and the
/// common phase removed (units of 2π/2^P): `window` is the symbol's 64-sample FFT window as
/// the tracker has moved it, `polarity_index` 0 for SIGNAL and k + 1 for DATA symbol k.
/// `None` for a short window or unusable widths.
pub fn symbol_soft_fixed(
    window: &[IQ],
    ch: &FixedChannel,
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    tracking: &mut FixedTracking,
) -> Option<(Vec<i32>, i64)> {
    symbol_with(
        window,
        ch,
        polarity_index,
        modulation,
        cfg,
        fx,
        tracking,
        &tables(fx)?,
    )
}

/// u(c) = Z(c)·Hs*(c) after the packet's shift, half to even, saturated to U bits.
fn product(z: &[IQ; FFT_SIZE], ch: &FixedChannel, c: i8, fx: &FixedOfdmConfig) -> IQ {
    let b = fft_bin(c);
    let (zr, zi) = (i128::from(z[b].0), i128::from(z[b].1));
    let (hr, hi) = (i128::from(ch.hs[b].0), i128::from(ch.hs[b].1));
    (
        sat(rsh_even(zr * hr + zi * hi, ch.shift), fx.prod_bits),
        sat(rsh_even(zi * hr - zr * hi, ch.shift), fx.prod_bits),
    )
}

/// The pilots' products at −21, −7, 7, 21 with the transmitted signs removed (U + 1 bits: the
/// sign of −2^(U−1) is not saturated). IEEE 802.11-2020 §17.3.5.9: base {1, 1, 1, −1} times
/// the polarity sequence p_n, `polarity_index` 0 for SIGNAL and k + 1 for DATA symbol k.
fn pilots_of(
    z: &[IQ; FFT_SIZE],
    ch: &FixedChannel,
    polarity_index: usize,
    fx: &FixedOfdmConfig,
) -> [IQ; 4] {
    let polarity = i64::from(pilot_polarity(polarity_index));
    let mut p = [(0i64, 0i64); 4];
    for ((slot, &c), &base) in p.iter_mut().zip(&PILOT_SUBCARRIERS).zip(&PILOT_BASE) {
        let s = polarity * i64::from(base);
        let v = product(z, ch, c, fx);
        *slot = (s * v.0, s * v.1);
    }
    p
}

/// The common phase φ (P bits, units of 2π/2^P): the CORDIC's angle (A bits, widened) of the
/// sum of the pilots rotated by −c·θ.
fn common_phase(p: &[IQ; 4], theta: i64, fx: &FixedOfdmConfig, t: &Tables) -> i64 {
    let mut sum = (0i64, 0i64);
    for (v, &c) in p.iter().zip(&PILOT_SUBCARRIERS) {
        let r = rotate(*v, -i64::from(c) * theta, fx, t);
        sum = (sum.0 + r.0, sum.1 + r.1);
    }
    cordic_with(sum.0, sum.1, &fx.front, &t.cordic)
        << (fx.front.nco_phase_bits - fx.front.angle_bits)
}

/// The soft pass: each data subcarrier from −26 to 26 rotated by −(φ + c·θ), demapped with
/// thresholds scaled by its gain, scaled by the packet's quotient and clipped. The values in
/// on-air order, N_BPSC a subcarrier.
#[allow(clippy::too_many_arguments)]
fn soft_pass(
    z: &[IQ; FFT_SIZE],
    ch: &FixedChannel,
    modulation: Modulation,
    phi: i64,
    theta: i64,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    t: &Tables,
) -> Vec<i32> {
    soft_pass_with(
        |c| rotate(product(z, ch, c, fx), -(phi + i64::from(c) * theta), fx, t),
        &ch.gain,
        ch.gain_sum,
        modulation,
        cfg,
        fx,
    )
}

/// The demapper and soft scale over the 48 data subcarriers, each point `point(c)` (U bits,
/// turned back) with the gain `gain[bin]` and the packet's Σg: [`soft_pass`]'s second half,
/// shared with the receiver over N chains ([`symbol_soft_link`]).
fn soft_pass_with(
    point: impl Fn(i8) -> IQ,
    gain: &[i64; FFT_SIZE],
    gain_sum: i64,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
) -> Vec<i32> {
    let n_bpsc = modulation.bits_per_subcarrier();
    let limit = i128::from(cfg.soft_max.max(0));
    let (q, n) = soft_scale(gain_sum, modulation, cfg, fx);
    let down = n + fx.scale_frac;
    let soft = |m: i64| -> i32 {
        let mag = i128::from(m).abs() * q;
        // Half away from zero, as the float contract.
        let r = if down == 0 {
            mag
        } else {
            (mag + (1i128 << (down - 1))) >> down
        };
        let r = r.min(limit) as i32;
        if m < 0 {
            -r
        } else {
            r
        }
    };
    let mut on_air = Vec::with_capacity(48 * n_bpsc);
    let mut m = Vec::with_capacity(n_bpsc);
    for c in data_subcarriers() {
        let v = point(c);
        let g = gain[fft_bin(c)];
        m.clear();
        if modulation == Modulation::Bpsk {
            demap_axis(v.0, g, 1, modulation, fx, &mut m);
        } else {
            demap_axis(v.0, g, n_bpsc / 2, modulation, fx, &mut m);
            demap_axis(v.1, g, n_bpsc / 2, modulation, fx, &mut m);
        }
        on_air.extend(m.iter().map(|&v| soft(v)));
    }
    on_air
}

/// The pilots of one symbol from its 64 bins `z` (bin order): u at −21, −7, 7, 21 with the
/// transmitted signs removed, U + 1 bits — what the symbol block hands the tracker
/// (`hw/rtl/rx_symbol.sv`, `docs/gates/rx_symbol.md`). `None` for a shift no estimate has or
/// unusable widths.
pub fn symbol_pilots(
    z: &[IQ; FFT_SIZE],
    ch: &FixedChannel,
    polarity_index: usize,
    fx: &FixedOfdmConfig,
) -> Option<[IQ; 4]> {
    if !fx.is_valid() || ch.shift > 2 * fx.fft_bits + 3 {
        return None;
    }
    Some(pilots_of(z, ch, polarity_index, fx))
}

/// One symbol from its 64 bins `z` (bin order) and the tracker's slope θ (P + 1 bits):
/// the soft values in **on-air order** (before the deinterleaver), N_BPSC a data subcarrier
/// from −26 to 26, and the common phase φ — [`symbol_soft_fixed`] after its FFT and its
/// tracker step, what the symbol block computes (`hw/rtl/rx_symbol.sv`). θ and φ are 0
/// without pilot tracking, as there. `None` for a shift no estimate has or unusable widths.
#[allow(clippy::too_many_arguments)]
pub fn symbol_from_bins(
    z: &[IQ; FFT_SIZE],
    ch: &FixedChannel,
    polarity_index: usize,
    modulation: Modulation,
    theta: i64,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
) -> Option<(Vec<i32>, i64)> {
    let t = tables(fx)?;
    if ch.shift > 2 * fx.fft_bits + 3 {
        return None;
    }
    let (theta, phi) = if cfg.pilot_tracking {
        let theta = if cfg.timing_tracking { theta } else { 0 };
        let p = pilots_of(z, ch, polarity_index, fx);
        (theta, common_phase(&p, theta, fx, &t))
    } else {
        (0, 0)
    };
    Some((soft_pass(z, ch, modulation, phi, theta, cfg, fx, &t), phi))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn symbol_with(
    window: &[IQ],
    ch: &FixedChannel,
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    tracking: &mut FixedTracking,
    t: &Tables,
) -> Option<(Vec<i32>, i64)> {
    // No estimate has a shift this large (a gain is at most 2·W + 3 bits); a record built by
    // hand must not reach the shifter with one.
    if ch.shift > 2 * fx.fft_bits + 3 {
        return None;
    }
    let z = window_fft(window, fx, t)?;
    let (mut theta, mut phi) = (0i64, 0i64);
    if cfg.pilot_tracking {
        let p = pilots_of(&z, ch, polarity_index, fx);
        if cfg.timing_tracking {
            track_fixed(
                std::slice::from_ref(&p),
                &tracker_constants(ch, fx),
                polarity_index,
                tracking,
                fx,
                t,
            );
            theta = tracking.theta;
        }
        phi = common_phase(&p, theta, fx, t);
    }
    let on_air = soft_pass(&z, ch, modulation, phi, theta, cfg, fx, t);
    // The window follows the slope left in it, as the float receiver's.
    if cfg.pilot_tracking && cfg.timing_tracking {
        tracking.move_window(fx);
    }
    Some((deinterleave_soft(&on_air, modulation), phi))
}

/// One symbol's soft values from on-air order (N_BPSC a data subcarrier, as
/// [`symbol_from_bins`] gives them) to coded order: coded value k is on-air value
/// `interleaved_index(k)` (IEEE 802.11-2020 §17.3.5.7). The deinterleaver of the data path
/// (`hw/rtl/rx_deint.sv`, `docs/gates/rx_deint.md`); a position past a short input reads 0.
pub fn deinterleave_soft(on_air: &[i32], modulation: Modulation) -> Vec<i32> {
    (0..on_air.len())
        .map(|k| {
            on_air
                .get(interleaved_index(k, modulation))
                .copied()
                .unwrap_or(0)
        })
        .collect()
}

/// The symbol's window as the tracker has moved it.
fn window_of<'a>(
    z: &'a [IQ],
    fft_start: usize,
    i: usize,
    tracking: &FixedTracking,
) -> Result<&'a [IQ], RxOfdmError> {
    let start = i64::try_from(symbol_start(fft_start, i))
        .ok()
        .and_then(|n| n.checked_add(tracking.shift))
        .and_then(|n| usize::try_from(n).ok());
    let end = start.and_then(|s| s.checked_add(FFT_SIZE));
    start
        .zip(end)
        .and_then(|(s, e)| z.get(s..e))
        .ok_or(RxOfdmError::Truncated {
            needed: end.unwrap_or(usize::MAX),
            have: z.len(),
        })
}

/// The head of the decoder: the channel from the two long symbols at `fft_start` and SIGNAL
/// from the symbol after them (its common phase returned with it), the tracker stepped over
/// that symbol.
fn signal_with(
    z: &[IQ],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    tracking: &mut FixedTracking,
    t: &Tables,
) -> Result<(FixedChannel, Signal, i64, SignalCheck), RxOfdmError> {
    let needed = fft_start.saturating_add(2 * FFT_SIZE);
    let short = RxOfdmError::Truncated {
        needed,
        have: z.len(),
    };
    let ch = z
        .get(fft_start..needed)
        .and_then(|ltf| channel_with(ltf, fx, t))
        .ok_or(short)?;
    let w = window_of(z, fft_start, 0, tracking)?;
    let (soft, phi) =
        symbol_with(w, &ch, 0, Modulation::Bpsk, cfg, fx, tracking, t).ok_or(short)?;
    // A length of 0 is refused there (`SignalLength`).
    let (signal, check) = signal_checked(&soft)?;
    Ok((ch, signal, phi, check))
}

/// SIGNAL alone, from the two long training symbols at `fft_start` and the symbol after
/// them: what [`decode_ppdu_fixed`] reports as the frame's, from the first 208 samples of
/// the hand-off's stream and with the same errors. The front's hold is told the frame's
/// length from it ([`crate::rx_front_fixed::RxHandoffFixed::signal`]; ADR 0008, decision 2).
pub fn decode_signal_fixed(
    z: &[IQ],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    mut tracking: FixedTracking,
) -> Result<Signal, RxOfdmError> {
    let unusable = RxOfdmError::Truncated { needed: 0, have: 0 };
    let t = tables(fx).ok_or(unusable)?;
    signal_with(z, fft_start, cfg, fx, &mut tracking, &t).map(|(_, signal, _, _)| signal)
}

/// [`decode_signal_fixed`] with SIGNAL's check ([`SignalCheck`]): what tells a field read
/// from a frame from one read from noise.
pub fn decode_signal_checked_fixed(
    z: &[IQ],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    mut tracking: FixedTracking,
) -> Result<(Signal, SignalCheck), RxOfdmError> {
    let unusable = RxOfdmError::Truncated { needed: 0, have: 0 };
    let t = tables(fx).ok_or(unusable)?;
    signal_with(z, fft_start, cfg, fx, &mut tracking, &t)
        .map(|(_, signal, _, check)| (signal, check))
}

/// Decodes the PPDU whose first long training symbol's FFT window starts at `fft_start`, from
/// `in_bits`-wide samples, with the timing tracker started from `tracking`: the integer
/// counterpart of [`crate::rx_ofdm::decode_ppdu_from`]. Unusable widths are reported as a
/// truncated stream of no samples.
pub fn decode_ppdu_fixed(
    z: &[IQ],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    mut tracking: FixedTracking,
) -> Result<Decoded, RxOfdmError> {
    let unusable = RxOfdmError::Truncated { needed: 0, have: 0 };
    let t = tables(fx).ok_or(unusable)?;
    let (ch, signal, phi, _) = signal_with(z, fft_start, cfg, fx, &mut tracking, &t)?;
    let short = RxOfdmError::Truncated {
        needed: fft_start.saturating_add(2 * FFT_SIZE),
        have: z.len(),
    };
    let phase = |phi: i64| phi as f64 * 2.0 * PI / (1u64 << fx.front.nco_phase_bits) as f64;
    let symbol = |i: usize, m: Modulation, tr: &mut FixedTracking| {
        let w = window_of(z, fft_start, i, tr)?;
        symbol_with(w, &ch, i, m, cfg, fx, tr, &t).ok_or(short)
    };
    let mut log = SymbolLog {
        common_phase: vec![phase(phi)],
        timing: vec![tracking.timing(fx)],
    };
    let symbols = data_symbols(signal.rate, signal.length);
    let end = symbol_start(fft_start, symbols).saturating_add(FFT_SIZE);
    if z.len() < end {
        return Err(RxOfdmError::Truncated {
            needed: end,
            have: z.len(),
        });
    }
    let modulation = signal.rate.modulation();
    let mut all = Vec::with_capacity(symbols * 48 * modulation.bits_per_subcarrier());
    for i in 1..=symbols {
        let (soft, phi) = symbol(i, modulation, &mut tracking)?;
        all.extend(soft);
        log.common_phase.push(phase(phi));
        log.timing.push(tracking.timing(fx));
    }
    // §17.3.5.3: the encoder is back in state 0 after SERVICE, the PSDU and the six tail bits.
    let tail = 16 + 8 * signal.length + 6;
    // ADR 0010: the hardware's decoder decides a bit `traceback` steps later; SIGNAL's 24
    // bits are shorter than any window and keep their whole-block traceback.
    let end = Termination::ZeroAfter(tail);
    let bits = match fx.traceback {
        0 => decode(&all, signal.rate.code_rate(), end),
        depth => decode_windowed(&all, signal.rate.code_rate(), end, depth),
    }
    .map_err(RxOfdmError::Viterbi)?;
    descramble(&bits, signal, log)
}

/// The channel of one link over N receive chains on T transceivers, as the integer path keeps
/// it (R0-17, `docs/gates/rx_ofdm.md`, G0 of 2026-12-15): each chain's Hs, one shift for the
/// link from the gains summed over the chains, g and Σg as [`FixedChannel`]'s, and each
/// transceiver's gains at the four pilots for the tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedLink {
    /// Hs_i per chain, as [`FixedChannel::hs`].
    pub hs: Vec<[IQ; FFT_SIZE]>,
    /// The transceiver of each chain, 0 to T − 1, each with at least one chain.
    pub transceiver: Vec<usize>,
    /// The weight wᵢ of each chain's Z·Hs* and |Hs|², all 1 for [`LinkWeight::Equal`].
    pub weight: Vec<i64>,
    /// The per-link right shift of u and g: the largest Σᵢ wᵢ·|Hs_i|² fits U − 1 bits, of a
    /// weighted link the bound on it that needs no sum.
    pub shift: u32,
    /// g(k) = Σᵢ wᵢ·|Hs_i(k)|² after the shift, U − 1 bits.
    pub gain: [i64; FFT_SIZE],
    /// Σ g over the 52 used subcarriers.
    pub gain_sum: i64,
    /// Each transceiver's Σ_{i∈t} wᵢ·|Hs_i|² at the pilots −21, −7, 7, 21, after the shift.
    pub pilot_gains: Vec<[i64; 4]>,
}

impl FixedLink {
    /// The number of transceivers T.
    pub fn transceivers(&self) -> usize {
        self.pilot_gains.len()
    }
}

/// A link from each chain's two long training symbols' bins (as [`channel_from_bins`]),
/// `transceiver[i]` chain i's transceiver. One chain is [`channel_from_bins`]'s channel.
/// `None` for unusable widths, no chain, lengths that differ, or a transceiver with no chain.
pub fn link_from_bins(
    t1: &[[IQ; FFT_SIZE]],
    t2: &[[IQ; FFT_SIZE]],
    transceiver: &[usize],
    fx: &FixedOfdmConfig,
) -> Option<FixedLink> {
    fx.is_valid().then_some(())?;
    let n = transceiver.len();
    if n == 0 || t1.len() != n || t2.len() != n {
        return None;
    }
    let n_tx = transceiver.iter().max().map_or(0, |&m| m + 1);
    if (0..n_tx).any(|t| !transceiver.contains(&t)) {
        return None;
    }
    let mut hs = Vec::with_capacity(n);
    // Σ|T1 + sign·T2|² over the used subcarriers, or over the 12 other bins.
    let energy = |a: &[IQ; FFT_SIZE], b: &[IQ; FFT_SIZE], sign: i64, used: bool| {
        (-32i8..32)
            .filter(|&k| (k != 0 && k.abs() <= 26) == used)
            .map(fft_bin)
            .map(|k| {
                let r = i128::from(a[k].0 + sign * b[k].0);
                let i = i128::from(a[k].1 + sign * b[k].1);
                r * r + i * i
            })
            .sum::<i128>()
    };
    // D over all of them, S without the tones: a tone beside a subcarrier leaks to the others as
    // a signal does, but where it stands it differs between T1 and T2 by more than it leaks. It
    // may stand beside one of the 12 bins that hold no subcarrier: they count where they hold
    // more than all 52, which noise alone does not give them.
    let noise = |(a, b)| energy(a, b, -1, true).max(energy(a, b, -1, false));
    let d: Vec<i128> = t1.iter().zip(t2).map(noise).collect();
    let (mut t1, mut t2) = (t1.to_vec(), t2.to_vec());
    if fx.link_weight != LinkWeight::Equal && n > 1 {
        for (a, b) in t1.iter_mut().zip(&mut t2) {
            for k in tones(a, b) {
                a[k] = (0, 0);
                b[k] = (0, 0);
            }
        }
    }
    let s = t1.iter().zip(&t2).map(|(a, b)| energy(a, b, 1, true));
    let ds: Vec<(i128, i128)> = d.into_iter().zip(s).collect();
    let weight = weights_of(&ds, fx.link_weight);
    // |Hs_i|² at full width, per chain.
    let mut fulls = Vec::with_capacity(n);
    for (a, b) in t1.iter().zip(&t2) {
        let ch = channel_from_bins(a, b, fx)?;
        let mut full = [0i128; FFT_SIZE];
        for (f, h) in full.iter_mut().zip(&ch.hs) {
            let (r, i) = (i128::from(h.0), i128::from(h.1));
            *f = r * r + i * i;
        }
        hs.push(ch.hs);
        fulls.push(full);
    }
    fn sum<'a>(chains: impl Iterator<Item = &'a [i128; FFT_SIZE]>, b: usize) -> Option<i128> {
        let mut chains = chains;
        chains.try_fold(0i128, |a, f| a.checked_add(f[b]))
    }
    let top = |f: &[i128; FFT_SIZE]| f.iter().copied().max().unwrap_or(0);
    // One shift for the link: the largest summed gain just fits U − 1 bits. Of a weighted link
    // it is a bound on it, from the bits of each chain's largest |Hs|² and of its weight and
    // from the number of chains: no pass over the weighted sums is needed before the shift.
    let shift = if fx.link_weight == LinkWeight::Equal {
        let mut largest = 0;
        for b in 0..FFT_SIZE {
            largest = sum(fulls.iter(), b)?.max(largest);
        }
        bit_len(largest)
    } else {
        let bits = |(f, &w): (_, &i64)| {
            if w == 0 {
                0
            } else {
                bit_len(top(f)) + bit_len(w.into())
            }
        };
        let most = fulls.iter().zip(&weight).map(bits).max().unwrap_or(0);
        most + n.next_power_of_two().trailing_zeros()
    }
    .saturating_sub(fx.prod_bits - 1);
    if fx.link_weight != LinkWeight::Equal {
        for (full, &w) in fulls.iter_mut().zip(&weight) {
            for f in full.iter_mut() {
                *f = weigh(w, *f, shift);
            }
        }
    }
    let mut full = [0i128; FFT_SIZE];
    for (b, f) in full.iter_mut().enumerate() {
        *f = sum(fulls.iter(), b)?;
    }
    let mut gain = [0i64; FFT_SIZE];
    for (g, f) in gain.iter_mut().zip(&full) {
        *g = sat(rsh_even(*f, shift), fx.prod_bits);
    }
    let gain_sum = gain.iter().sum();
    let pilot_gains = (0..n_tx)
        .map(|t| {
            let mut g = [0i64; 4];
            for (slot, &c) in g.iter_mut().zip(&PILOT_SUBCARRIERS) {
                let own = fulls
                    .iter()
                    .zip(transceiver)
                    .filter(|(_, &x)| x == t)
                    .map(|(f, _)| f);
                *slot = sat(rsh_even(sum(own, fft_bin(c))?, shift), fx.prod_bits);
            }
            Some(g)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(FixedLink {
        hs,
        transceiver: transceiver.to_vec(),
        weight,
        shift,
        gain,
        gain_sum,
        pilot_gains,
    })
}

/// A link from each chain's two long training symbols (`ltfs[i]` 128 samples from the FFT
/// window's start, `in_bits` wide), as [`estimate_channel_fixed`] per chain. `None` as
/// [`link_from_bins`] or for a short field.
pub fn estimate_link_fixed(
    ltfs: &[&[IQ]],
    transceiver: &[usize],
    fx: &FixedOfdmConfig,
) -> Option<FixedLink> {
    let t = tables(fx)?;
    let mut t1 = Vec::with_capacity(ltfs.len());
    let mut t2 = Vec::with_capacity(ltfs.len());
    for ltf in ltfs {
        t1.push(window_fft(ltf.get(..FFT_SIZE)?, fx, &t)?);
        t2.push(window_fft(ltf.get(FFT_SIZE..2 * FFT_SIZE)?, fx, &t)?);
    }
    link_from_bins(&t1, &t2, transceiver, fx)
}

/// Bits the pilot gains are cut to (truncating) before the constants of more than one
/// transceiver are formed, so that S²·D fits 128 bits for up to 8 transceivers; the default
/// words' gains (U − 1 = 15 bits) are not cut.
const LINK_GAIN_BITS: u32 = 15;

/// The tracker's constants for a link. One transceiver: [`tracker_constants`] of its gains,
/// to the bit. More: the float receiver's pair weights S²/D (`rx_ofdm::timing_weights`), with
/// S = Σ_t A_t, A_t = G_t(a)·G_t(b) and D = Σ_t A_t·(G_t(a) + G_t(b)) per pair, cleared of
/// their divisions by D_o·D_i: N_o = S_o²·D_i, N_i = S_i²·D_o, the variance's numerator
/// Σg·D_o·D_i; then as [`tracker_constants`]. All zero as there.
pub fn link_tracker_constants(link: &FixedLink, fx: &FixedOfdmConfig) -> TrackerConstants {
    link_constants(link, fx).unwrap_or_default()
}

/// The spread's saturation in the per-factor form of [`link_constants`]: 2^58 − 1.
const LINK_SPREAD_MAX: i128 = (1 << 58) - 1;

fn link_constants(link: &FixedLink, fx: &FixedOfdmConfig) -> Option<TrackerConstants> {
    fx.is_valid().then_some(())?;
    if let [g] = link.pilot_gains.as_slice() {
        return constants_one(g.map(|v| i128::from(v.max(0))), link.gain_sum, fx);
    }
    let largest = link
        .pilot_gains
        .iter()
        .flatten()
        .map(|&v| v.max(0))
        .max()
        .unwrap_or(0);
    let cut = bit_len(i128::from(largest)).saturating_sub(LINK_GAIN_BITS);
    let gs: Vec<[i128; 4]> = link
        .pilot_gains
        .iter()
        .map(|g| g.map(|v| i128::from(v.max(0)) >> cut))
        .collect();
    let pair = |a: usize, b: usize| -> Option<(i128, i128)> {
        let (mut s, mut d) = (0i128, 0i128);
        for g in &gs {
            let p = g[a].checked_mul(g[b])?;
            s = s.checked_add(p)?;
            d = d.checked_add(p.checked_mul(g[a] + g[b])?)?;
        }
        // A pair no transceiver hears at both ends has no weight and must not take the
        // other pair's with it: its D counts as 1 (its S is 0 either way).
        Some((s, d.max(1)))
    };
    let (mut so, mut d_o) = pair(0, 3)?;
    let (mut si, mut d_i) = pair(1, 2)?;
    // The cut (fx.link_s_bits): S_o, S_i right by k, D_o, D_i right by 2k (each at least 1
    // after), which keeps N_o : N_i : spread up to the cuts' rounding.
    let mut gsum = i128::from(link.gain_sum.max(0) >> cut);
    match (fx.link_s_bits, fx.link_float) {
        (Some(bits), false) => {
            let k = bit_len(so.max(si)).saturating_sub(bits);
            (so, si) = (so >> k, si >> k);
            (d_o, d_i) = ((d_o >> (2 * k)).max(1), (d_i >> (2 * k)).max(1));
        }
        // Each factor to `bits` with its own shift (a floating-point form of 16-bit
        // mantissas): N_o carries 2^(2a_o+b_i), N_i 2^(2a_i+b_o), the spread 2^(c+b_o+b_i).
        // The products are aligned to the larger N's exponent by a right shift (what drops
        // is below d's top bits, which finish_constants keeps), the spread to it either way.
        (Some(bits), true) => {
            let sh = |v: i128| bit_len(v).saturating_sub(bits);
            let (ao, ai, bo, bi, c) = (sh(so), sh(si), sh(d_o), sh(d_i), sh(gsum));
            (so, si) = (so >> ao, si >> ai);
            (d_o, d_i) = ((d_o >> bo).max(1), (d_i >> bi).max(1));
            gsum >>= c;
            let (eo, ei) = (2 * ao + bi, 2 * ai + bo);
            let top = eo.max(ei);
            let no = so.checked_mul(so)?.checked_mul(d_i)? >> (top - eo);
            let ni = si.checked_mul(si)?.checked_mul(d_o)? >> (top - ei);
            let spread = gsum.checked_mul(d_o)?.checked_mul(d_i)?;
            let es = (c + bo + bi) as i32 - top as i32;
            // The left shift saturates at 2^58 − 1 (`LINK_SPREAD_MAX`): d < 10·2^48, so any
            // spread from 2^57 already meets the variance's cap, 5(spread >> s) ≥ 208dn
            // (docs/gates/rx_channel.md, gate 3b's G0).
            let spread = if es >= 0 {
                if bit_len(spread) + es.unsigned_abs() > 58 {
                    LINK_SPREAD_MAX
                } else {
                    spread << es.unsigned_abs()
                }
            } else {
                spread >> es.unsigned_abs().min(127)
            };
            return finish_constants(no, ni, spread, fx);
        }
        (None, _) => {}
    }
    let no = so.checked_mul(so)?.checked_mul(d_i)?;
    let ni = si.checked_mul(si)?.checked_mul(d_o)?;
    let spread = gsum.checked_mul(d_o)?.checked_mul(d_i)?;
    finish_constants(no, ni, spread, fx)
}

/// A weighted chain's term of a sum that is then shifted right by `shift`, its bits under
/// [`WEIGHT_GUARD`] of the result cut off (floor). In the hardware's order: v by the weight's
/// leading bit and the shift, cut; then that by the weight over its leading bit (3/2 or 1 of a
/// weight of two bits), cut.
fn weigh(w: i64, v: i128, shift: u32) -> i128 {
    let w = i128::from(w);
    let lead = bit_len(w).saturating_sub(1);
    let c = shift.saturating_sub(WEIGHT_GUARD);
    ((((v << lead) >> c) * w) >> lead) << c
}

/// u_t(c) = Σ_{i∈t} wᵢ·Z_i·Hs_i* at full width, then the link's shift and U bits (R0-17); of a
/// weighted link each term cut first ([`WEIGHT_GUARD`]).
fn link_product(
    zs: &[[IQ; FFT_SIZE]],
    link: &FixedLink,
    tx: usize,
    c: i8,
    fx: &FixedOfdmConfig,
) -> IQ {
    let b = fft_bin(c);
    let (mut re, mut im) = (0i128, 0i128);
    let term = |w: i64, v: i128| {
        if fx.link_weight == LinkWeight::Equal {
            i128::from(w) * v
        } else {
            weigh(w, v, link.shift)
        }
    };
    for (((z, hs), &w), _) in zs
        .iter()
        .zip(&link.hs)
        .zip(&link.weight)
        .zip(&link.transceiver)
        .filter(|(_, &x)| x == tx)
    {
        let (zr, zi) = (i128::from(z[b].0), i128::from(z[b].1));
        let (hr, hi) = (i128::from(hs[b].0), i128::from(hs[b].1));
        re += term(w, zr * hr + zi * hi);
        im += term(w, zi * hr - zr * hi);
    }
    (
        sat(rsh_even(re, link.shift), fx.prod_bits),
        sat(rsh_even(im, link.shift), fx.prod_bits),
    )
}

/// Each transceiver's pilots: u_t at −21, −7, 7, 21 with the transmitted signs removed.
fn link_pilots(
    zs: &[[IQ; FFT_SIZE]],
    link: &FixedLink,
    polarity_index: usize,
    fx: &FixedOfdmConfig,
) -> Vec<[IQ; 4]> {
    let polarity = i64::from(pilot_polarity(polarity_index));
    (0..link.transceivers())
        .map(|tx| {
            let mut p = [(0i64, 0i64); 4];
            for ((slot, &c), &base) in p.iter_mut().zip(&PILOT_SUBCARRIERS).zip(&PILOT_BASE) {
                let s = polarity * i64::from(base);
                let v = link_product(zs, link, tx, c, fx);
                *slot = (s * v.0, s * v.1);
            }
            p
        })
        .collect()
}

/// The soft pass over a link with the tracker's θ given: φ_t from each transceiver's pilots,
/// each data point Σ_t u_t·e^(−j(φ_t + k·θ)) saturated to U bits, the soft values on air.
#[allow(clippy::too_many_arguments)]
fn link_soft(
    zs: &[[IQ; FFT_SIZE]],
    link: &FixedLink,
    polarity_index: usize,
    modulation: Modulation,
    theta: i64,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    t: &Tables,
) -> (Vec<i32>, Vec<i64>) {
    let n_tx = link.transceivers();
    let mut phis = vec![0i64; n_tx];
    let theta = if cfg.pilot_tracking && cfg.timing_tracking {
        theta
    } else {
        0
    };
    if cfg.pilot_tracking {
        let ps = link_pilots(zs, link, polarity_index, fx);
        for (phi, p) in phis.iter_mut().zip(&ps) {
            *phi = common_phase(p, theta, fx, t);
        }
    }
    let on_air = soft_pass_with(
        |c| {
            let (mut re, mut im) = (0i128, 0i128);
            for (tx, &phi) in phis.iter().enumerate() {
                let v = rotate(
                    link_product(zs, link, tx, c, fx),
                    -(phi + i64::from(c) * theta),
                    fx,
                    t,
                );
                re += i128::from(v.0);
                im += i128::from(v.1);
            }
            (sat(re, fx.prod_bits), sat(im, fx.prod_bits))
        },
        &link.gain,
        link.gain_sum,
        modulation,
        cfg,
        fx,
    );
    (on_air, phis)
}

/// Checks a link's symbol inputs: one bin set a chain, every chain on a transceiver the link
/// has, a shift some link has.
fn link_symbol_ok(n: usize, link: &FixedLink, fx: &FixedOfdmConfig) -> bool {
    fx.is_valid()
        && n == link.hs.len()
        && link.transceiver.len() == link.hs.len()
        && link.transceiver.iter().all(|&t| t < link.transceivers())
        && link.shift <= 2 * fx.fft_bits + 6 + WEIGHT_BITS
        && link.weight.len() == link.hs.len()
}

/// Each transceiver's pilots of one symbol over a link, from each chain's 64 bins (bin
/// order): what the symbol block over N chains hands the tracker, T sets of four, U + 1 bits
/// (`docs/gates/rx_symbol.md`, G0 2026-12-15). One chain is [`symbol_pilots`]. `None` as
/// [`symbol_soft_link`].
pub fn link_symbol_pilots(
    zs: &[[IQ; FFT_SIZE]],
    link: &FixedLink,
    polarity_index: usize,
    fx: &FixedOfdmConfig,
) -> Option<Vec<[IQ; 4]>> {
    link_symbol_ok(zs.len(), link, fx).then(|| link_pilots(zs, link, polarity_index, fx))
}

/// One symbol over a link from each chain's 64 bins (bin order) and the tracker's slope θ:
/// the soft values in **on-air order** and each transceiver's φ_t — [`symbol_soft_link`] after
/// its transforms and its tracker step, what the symbol block over N chains computes. One
/// chain is [`symbol_from_bins`]. `None` as [`symbol_soft_link`].
#[allow(clippy::too_many_arguments)]
pub fn link_symbol_from_bins(
    zs: &[[IQ; FFT_SIZE]],
    link: &FixedLink,
    polarity_index: usize,
    modulation: Modulation,
    theta: i64,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
) -> Option<(Vec<i32>, Vec<i64>)> {
    let t = tables(fx)?;
    link_symbol_ok(zs.len(), link, fx)
        .then(|| link_soft(zs, link, polarity_index, modulation, theta, cfg, fx, &t))
}

/// One symbol over a link's N chains (`windows[i]` chain i's 64-sample FFT window, the tracker
/// having moved them all alike): the soft values in coded order, as [`symbol_soft_fixed`],
/// and each transceiver's common phase φ_t. Per transceiver
/// u_t = Σ_{i∈t} Zᵢ·Hs_i* at full width, then the link's shift and U bits; the pilots and φ_t
/// from u_t; the tracker from the pair products summed over the transceivers; each data point
/// Σ_t u_t·e^(−j(φ_t + k·θ)), saturated to U bits. One chain is [`symbol_soft_fixed`] to the
/// bit. `None` for a short window, a number of windows other than the link's chains, a chain
/// on a transceiver the link has no gains for, a shift no link has, or unusable widths.
#[allow(clippy::too_many_arguments)]
pub fn symbol_soft_link(
    windows: &[&[IQ]],
    link: &FixedLink,
    polarity_index: usize,
    modulation: Modulation,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    tracking: &mut FixedTracking,
) -> Option<(Vec<i32>, Vec<i64>)> {
    let t = tables(fx)?;
    // A summed gain is at most 2·W + 3 + log₂8 bits, and the weights' bits.
    if windows.len() != link.hs.len()
        || link.weight.len() != link.hs.len()
        || link.transceiver.len() != link.hs.len()
        || link.transceiver.iter().any(|&t| t >= link.transceivers())
        || link.shift > 2 * fx.fft_bits + 6 + WEIGHT_BITS
    {
        return None;
    }
    let zs = windows
        .iter()
        .map(|w| window_fft(w, fx, &t))
        .collect::<Option<Vec<_>>>()?;
    let mut theta = 0i64;
    if cfg.pilot_tracking && cfg.timing_tracking {
        let ps = link_pilots(&zs, link, polarity_index, fx);
        track_fixed(
            &ps,
            &link_tracker_constants(link, fx),
            polarity_index,
            tracking,
            fx,
            &t,
        );
        theta = tracking.theta;
    }
    let (on_air, phis) = link_soft(&zs, link, polarity_index, modulation, theta, cfg, fx, &t);
    // The window follows the slope left in it, as the single-chain path's.
    if cfg.pilot_tracking && cfg.timing_tracking {
        tracking.move_window(fx);
    }
    Some((deinterleave_soft(&on_air, modulation), phis))
}

/// [`decode_ppdu_fixed`] over the N chains of a link on T transceivers (R0-17,
/// [`symbol_soft_link`]): `zs[i]` chain i's stream, all sampled together (one window position,
/// moved alike), `transceiver[i]` its transceiver; the log's common phase is transceiver 0's.
/// One chain is [`decode_ppdu_fixed`]. A grouping that does not fit the chains (another count,
/// or a transceiver with no chain) and unusable widths are reported as a truncated stream of no
/// samples; chains of different lengths are read as far as the shortest.
pub fn decode_ppdu_link(
    zs: &[&[IQ]],
    transceiver: &[usize],
    fft_start: usize,
    cfg: &RxOfdmConfig,
    fx: &FixedOfdmConfig,
    mut tracking: FixedTracking,
) -> Result<Decoded, RxOfdmError> {
    let unusable = RxOfdmError::Truncated { needed: 0, have: 0 };
    let n_tx = transceiver.iter().max().map_or(0, |&m| m + 1);
    if zs.is_empty()
        || zs.len() != transceiver.len()
        || (0..n_tx).any(|t| !transceiver.contains(&t))
    {
        return Err(unusable);
    }
    tables(fx).ok_or(unusable)?;
    let have = zs.iter().map(|z| z.len()).min().unwrap_or(0);
    let needed = fft_start.saturating_add(2 * FFT_SIZE);
    let short = RxOfdmError::Truncated { needed, have };
    let ltfs = zs
        .iter()
        .map(|z| z.get(fft_start..needed))
        .collect::<Option<Vec<_>>>()
        .ok_or(short)?;
    let link = estimate_link_fixed(&ltfs, transceiver, fx).ok_or(short)?;
    let symbol = |i: usize, m: Modulation, tr: &mut FixedTracking| {
        let windows = zs
            .iter()
            .map(|z| window_of(z, fft_start, i, tr))
            .collect::<Result<Vec<_>, _>>()
            // The shortest chain's length, as one stream of that length reports it.
            .map_err(|e| match e {
                RxOfdmError::Truncated { needed, .. } => RxOfdmError::Truncated { needed, have },
                other => other,
            })?;
        symbol_soft_link(&windows, &link, i, m, cfg, fx, tr).ok_or(short)
    };
    let phase = |phi: i64| phi as f64 * 2.0 * PI / (1u64 << fx.front.nco_phase_bits) as f64;
    let (soft, phis) = symbol(0, Modulation::Bpsk, &mut tracking)?;
    // A length of 0 is refused there (`SignalLength`).
    let (signal, _) = signal_checked(&soft)?;
    let mut log = SymbolLog {
        common_phase: vec![phase(phis.first().copied().unwrap_or(0))],
        timing: vec![tracking.timing(fx)],
    };
    let symbols = data_symbols(signal.rate, signal.length);
    let end = symbol_start(fft_start, symbols).saturating_add(FFT_SIZE);
    if have < end {
        return Err(RxOfdmError::Truncated { needed: end, have });
    }
    let modulation = signal.rate.modulation();
    let mut all = Vec::with_capacity(symbols * 48 * modulation.bits_per_subcarrier());
    for i in 1..=symbols {
        let (soft, phis) = symbol(i, modulation, &mut tracking)?;
        all.extend(soft);
        log.common_phase
            .push(phase(phis.first().copied().unwrap_or(0)));
        log.timing.push(tracking.timing(fx));
    }
    // §17.3.5.3 and ADR 0010, as `decode_ppdu_fixed`.
    let tail = 16 + 8 * signal.length + 6;
    let end = Termination::ZeroAfter(tail);
    let bits = match fx.traceback {
        0 => decode(&all, signal.rate.code_rate(), end),
        depth => decode_windowed(&all, signal.rate.code_rate(), end, depth),
    }
    .map_err(RxOfdmError::Viterbi)?;
    descramble(&bits, signal, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subcarrier_far_over_the_quieter_groups_holds_a_tone() {
        // T2 is 0 but where it is said: |T1 + T2|² is 4 (100b, length 3·4) at the subcarriers
        // below DC, the groups of FFT bins 32 to 63, and 16 (10000b, 5·4) at those above.
        let none = [(0i64, 0i64); FFT_SIZE];
        let mut t = none;
        for k in (-26i8..=26).filter(|&k| k != 0) {
            t[fft_bin(k)] = if k < 0 { (2, 0) } else { (0, 4) };
        }
        // The unused bins do not count.
        t[0] = (1000, 0);
        t[32] = (1000, 0);
        assert!(tones(&t, &none).is_empty());
        // The fourth from the quietest has the length 12, the limit is 22: 25 (11001b) has
        // 5·4 + 2, 29 (11101b) 5·4 + 3.
        assert_eq!(TONE_LIMIT, 10);
        t[fft_bin(7)] = (5, 0);
        assert!(tones(&t, &none).is_empty());
        t[fft_bin(7)] = (5, 2);
        assert_eq!(tones(&t, &none), [fft_bin(7)]);
        // One of the quiet groups louder: the fourth has 20. 100 (1100100b) has 30, 116
        // (1110100b) 31. Beside it 32 (100000b, 24), and two louder below DC, so that
        // none stands over both its neighbours.
        t[fft_bin(-3)] = (0, 4);
        t[fft_bin(-2)] = (0, 4);
        t[fft_bin(8)] = (4, 4);
        t[fft_bin(7)] = (10, 0);
        assert!(tones(&t, &none).is_empty());
        t[fft_bin(7)] = (10, 4);
        assert_eq!(tones(&t, &none), [fft_bin(7)]);
        // The groups are eight bins each, bins 7 and 8 of two: the first quiet, the last not.
        let mut u = t;
        u[1..=7].fill((2, 0));
        u[8] = (5, 2);
        assert_eq!(tones(&u, &none), [8]);
        u[7] = (0, 4);
        assert!(tones(&u, &none).is_empty());
        // The sum of the two symbols, not one of them.
        let mut u = none;
        u[fft_bin(7)] = (-5, 0);
        assert!(tones(&t, &u).is_empty());
        // Left out of a weighted link, kept in one that is not.
        let mut fx = FixedOfdmConfig::default();
        let equal = link_from_bins(&[t, t], &[t, t], &[0, 0], &fx).unwrap();
        fx.link_weight = LinkWeight::Heard(3);
        let heard = link_from_bins(&[t, t], &[t, t], &[0, 0], &fx).unwrap();
        assert_ne!(equal.hs[0][fft_bin(7)], (0, 0));
        assert_eq!(heard.hs[0][fft_bin(7)], (0, 0));
        assert_eq!(heard.hs[1][fft_bin(-3)], equal.hs[1][fft_bin(-3)]);
        // A link of one chain is `channel_from_bins`'s, tone or not.
        let one = link_from_bins(&[t], &[t], &[0], &fx).unwrap();
        assert_eq!(one.hs[0], equal.hs[0]);
    }

    #[test]
    fn a_subcarrier_standing_over_its_neighbours_holds_a_tone() {
        // |T1 + T2|² is 100² (10011100010000b, length 4·14 + 0 = 56) everywhere: the limit for a
        // lone subcarrier is 66; over its neighbours, more than 62 and more than 61.
        let none = [(0i64, 0i64); FFT_SIZE];
        let mut flat = none;
        for k in (-26i8..=26).filter(|&k| k != 0) {
            flat[fft_bin(k)] = (100, 0);
        }
        // Unused bins are nobody's neighbours.
        flat[0] = (100_000, 0);
        flat[27] = (100_000, 0);
        flat[37] = (100_000, 0);
        let with = |set: &[(i8, i64)]| {
            let mut t = flat;
            for &(k, a) in set {
                t[fft_bin(k)] = (0, a);
            }
            tones(&t, &none)
        };
        assert!(with(&[]).is_empty());
        for k in [-26, -21, -1, 1, 7, 12, 26] {
            // 165² = 27225 (110101001011001b) has 62, 170² = 28900 (111000011100100b) 63.
            assert!(with(&[(k, 165)]).is_empty(), "{k}");
            assert_eq!(with(&[(k, 170)]), [fft_bin(k)], "{k}");
        }
        // One neighbour of 105² = 11025 (10101100010001b), 57, on either side is enough.
        assert!(with(&[(12, 170), (11, 105)]).is_empty());
        assert!(with(&[(12, 170), (13, 105)]).is_empty());
        // In a hole of the channel, 50² = 2500 (100111000100b), 48, the groups' 56 counts:
        // 150² = 22500 (101011111100100b) has 61.
        let hole: Vec<(i8, i64)> = (8..=16).filter(|&k| k != 12).map(|k| (k, 50)).collect();
        assert!(with(&[&hole[..], &[(12, 150)]].concat()).is_empty());
        assert_eq!(with(&[&hole[..], &[(12, 165)]].concat()), [12]);
        // The fourth of the groups' largest, not the third or the fifth: three groups of 48, the
        // tone's own, three of 200² = 40000 (1001110001000000b), 64.
        let mut uneven = hole;
        uneven.extend((17..=26).chain(-8..=-1).map(|k| (k, 50)));
        uneven.extend((-26..=-9).map(|k| (k, 200)));
        assert!(with(&[&uneven[..], &[(12, 150)]].concat()).is_empty());
        assert_eq!(with(&[&uneven[..], &[(12, 165)]].concat()), [12]);
    }

    /// Two weighted chains worked by hand: one subcarrier's gain and product, the shift from
    /// the chains' own largest gains.
    #[test]
    fn a_weighted_term_is_cut_before_the_sum() {
        // Chain 0's bins alternate between 300 and 302 in T2 against 300 in T1, chain 1's
        // between 100 and 104 against 100. Of the 52 subcarriers 26 have the odd value.
        let (mut t1, mut t2) = ([[(0i64, 0i64); FFT_SIZE]; 2], [[(0i64, 0i64); FFT_SIZE]; 2]);
        for (n, k) in (-26i8..=26).filter(|&k| k != 0).enumerate() {
            let odd = (n % 2) as i64;
            t1[0][fft_bin(k)] = (300, 0);
            t2[0][fft_bin(k)] = (300 + 2 * odd, 0);
            t1[1][fft_bin(k)] = (0, 100);
            t2[1][fft_bin(k)] = (0, 100 + 4 * odd);
        }
        let fx = FixedOfdmConfig {
            link_weight: LinkWeight::Heard(3),
            ..FixedOfdmConfig::default()
        };
        let link = link_from_bins(&t1, &t2, &[0, 0], &fx).unwrap();
        // D = 26·4 = 104 and 26·16 = 416, S far over them: the weights are 1/104 and 1/416 to
        // 3 bits, 5·2^-9 and 5·2^-11: a quarter.
        let top = 5i64 << (WEIGHT_BITS - 3);
        assert_eq!(link.weight, [top, top / 4]);
        // The largest gains 602² = 362 404 (19 bits) and 204² = 41 616 (16), the weights of 40
        // and 38 bits: a term under 2^59, two of them under 2^60, a gain of 15 bits.
        assert_eq!(link.shift, 60 - 15);
        // With 2 bits under the unit each term is floor(5·|Hs|²·2^(37 − 43)) and
        // floor(5·|Hs|²·2^(35 − 43)): 5·362404/64 = 28312.8, 5·41616/256 = 812.8 at an odd
        // subcarrier; 5·360000/64 = 28125, 5·40000/256 = 781.25 at an even one.
        assert_eq!(WEIGHT_GUARD, 2);
        assert_eq!(link.gain[fft_bin(-25)], 7281); // (28312 + 812)/4 = 7281.0
        assert_eq!(link.gain[fft_bin(-26)], 7226); // (28125 + 781)/4 = 7226.5, half to even
                                                   // A product at an odd subcarrier, −3 along chain 0's Hs and −48 along chain 1's:
                                                   // −602·3·5/64 = −141.09 to −142, −204·48·5/256 = −191.25 to −192: −334/4 = −83.5 to
                                                   // −84. Cut after the sum it were −333/4, towards 0 or not at all −332/4: −83.
        let mut z = [[(0i64, 0i64); FFT_SIZE]; 2];
        let b = fft_bin(-25);
        z[0][b] = (-3 * link.hs[0][b].0.signum(), 0);
        z[1][b] = (0, -48 * link.hs[1][b].1.signum());
        assert_eq!(link_product(&z, &link, 0, -25, &fx), (-84, 0));
        // Two bits are kept, not one: 602·5·5/64 = 235.2 to 235, 58.75 to 59. In halves it were
        // 117/2 = 58.5, to 58.
        z[0][b].0 = 5 * link.hs[0][b].0.signum();
        z[1][b] = (0, 0);
        assert_eq!(link_product(&z, &link, 0, -25, &fx), (59, 0));
        // The cut comes before the weight's 5/4 and after it: 602·2/16 = 75.25 to 75, 93.75 to
        // 93, 23.25 to 23. Weighed at full width first it were 94.06 to 94, 23.5 to 24.
        z[0][b].0 = 2 * link.hs[0][b].0.signum();
        assert_eq!(link_product(&z, &link, 0, -25, &fx), (23, 0));
        // A louder chain with far more noise: its |Hs|² has 23 bits, its weight about 15 fewer
        // than chain 0's. It does not move the shift.
        for (n, k) in (-26i8..=26).filter(|&k| k != 0).enumerate() {
            t1[1][fft_bin(k)] = (0, 1000);
            t2[1][fft_bin(k)] = (0, 1000 + 400 * (n % 2) as i64);
        }
        let link = link_from_bins(&t1, &t2, &[0, 0], &fx).unwrap();
        assert!(link.weight[1] > 0 && link.weight[1] < top >> 14);
        assert_eq!(link.shift, 60 - 15);
    }

    /// (S − D)/(S·D) by hand: 2/3 of (1, 3), 1/3 of (2, 6), 1/4 of (3, 12), 7/80 of (10, 80),
    /// 0 where S ≤ D. Over 2/3 they are 1, 1/2, 3/8, 21/160.
    #[test]
    fn the_weights_are_rounded_to_their_leading_bits() {
        let ds = [(1, 3), (2, 6), (3, 12), (10, 80), (4, 3), (5, 5), (0, 0)];
        let full = weights_of(&ds, LinkWeight::Heard(24));
        for (w, want) in full
            .iter()
            .zip([1.0, 0.5, 0.375, 21.0 / 160.0, 0.0, 0.0, 0.0])
        {
            let got = *w as f64 / full[0] as f64;
            assert!((got - want).abs() < 1e-6, "{got} for {want}");
        }
        // To 3 bits, each by itself: 0.1010..b to 0.101b, 0.01010..b to 0.0101b, 0.01b,
        // 0.0875 from five bits of its 70, 68, is 0.085: 0.00010101..b to 0.000101b (0.078125).
        let unit = 1i64 << (WEIGHT_BITS - 6);
        let want = [40, 20, 16, 5, 0, 0, 0].map(|v| v * unit);
        assert_eq!(weights_of(&ds, LinkWeight::Heard(3)), want);
        // To one bit: 2/3 to 1/2 (0.1010..b, the next bit 0), 1/3 to 1/4, 1/4, 0.0875 (from three
        // bits of 70, 64: 0.08) to 1/16 (0.000101..b, the next bit 0).
        let want = [32, 16, 16, 4, 0, 0, 0].map(|v| v * unit);
        assert_eq!(weights_of(&ds, LinkWeight::Heard(1)), want);
        // A chain without noise does not push one 2^36 times noisier to 0.
        let far = weights_of(&[(1, 3), (1 << 36, 3 << 36)], LinkWeight::Heard(1));
        assert_eq!(far, [1 << (WEIGHT_BITS - 1), 1 << (WEIGHT_BITS - 37)]);
        // The operands to five bits: 39/(58·19) = 38/(58·18) = 1/27.5 to 1/32, a sixteenth of the
        // other's 1/2. Four or six bits, or all of them, give 5/128.
        let short = weights_of(&[(1, 2), (19, 58)], LinkWeight::Heard(3));
        assert_eq!(short, [1 << (WEIGHT_BITS - 1), 1 << (WEIGHT_BITS - 5)]);
        // Both S and D: 2/(35·33) = 2/(34·32) = 1/544 to 1/512; with either whole it is 7/4096.
        let short = weights_of(&[(1, 2), (33, 35)], LinkWeight::Heard(3));
        assert_eq!(short, [1 << (WEIGHT_BITS - 1), 1 << (WEIGHT_BITS - 9)]);
        // The widest words: D = 100 beside S = 2^66 is not cut with it. (S − D)/S is 1.
        let wide = weights_of(&[(100, 1 << 66), (400, 1 << 66)], LinkWeight::Heard(24));
        assert!((wide[1] as f64 / wide[0] as f64 - 0.25).abs() < 1e-6);
        // No chain hears a signal: all alike. No noise at all counts as 1.
        assert_eq!(weights_of(&[(4, 3), (0, 0)], LinkWeight::Heard(3)), [1, 1]);
        let w = weights_of(&[(0, 1 << 30), (1, 1 << 30)], LinkWeight::Heard(3));
        assert_eq!(w[0], w[1]);
    }
}
