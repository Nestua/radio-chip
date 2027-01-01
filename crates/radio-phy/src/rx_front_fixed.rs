//! Receiver front, fixed point (R0-08b part 2): the streaming receiver of [`crate::rx_front`]
//! step by step in integer arithmetic — the model the RTL must match bit for bit.
//!
//! Every width is a field of [`FixedRxConfig`]; the defaults are the widths the G2 sweep chose
//! (`docs/gates/rx_front.md`, `docs/gates/reports/rx_front_g2.txt`). The control flow (detector
//! run counter, search window, running maximum, latest start, drop-and-restart) is the float
//! model's; only the arithmetic differs, and every sum of products is an exact integer, so
//! re-summing a window from the history buffer equals a running accumulator read through a
//! delay line (the RTL may use either).
//!
//! Integer conventions: a value with `b` bits is a two's-complement integer in
//! [−2^(b−1), 2^(b−1)); narrowing rounds half to even and saturates (R0-11 `requantize`). Angles are
//! in units of 2π/2^A, NCO phases and CFO in units of 2π/2^P per sample (fs·2^−P Hz).

use crate::fixed::{requantize, Overflow, QFormat, Rounding};
use crate::ppdu::{data_symbols, Rate, MAX_PSDU_LEN};
use crate::rx_front::{
    backoff_samples, long_training_symbol, Pending, Ring, RxConfig, AUTOCORR_LEN,
    COARSE_END_BEFORE_T1, COARSE_LEN, FINE_GUARD, FINE_LEN, GI2_LEN, GI_LEN, HISTORY, LATCH_LAG,
    LTF_SYMBOL_LEN, MATCHED_PERIODS, MAX_DECISION_LATENCY, PAIR_LEN, RISE_GAP, RISE_LONG,
    RISE_SHORT, RISE_WAIVER, SEARCH_LEN, SEARCH_OFFSET, STF_PERIOD,
};
use crate::rx_ofdm::{Signal, SignalCheck};
use std::f64::consts::PI;

/// ADC full scale: a 12-bit converter gives integers in [−2048, 2048).
pub const ADC_FULL_SCALE: i32 = 2048;
/// Bits of the ADC samples.
pub const ADC_BITS: u32 = 12;
/// Bits of the DC blocker's output (one more than the ADC: x − m spans twice the range).
pub const Y_BITS: u32 = ADC_BITS + 1;

/// An integer complex sample.
pub type IQ = (i64, i64);

/// Bits of detector A's threshold register θ² (`FixedRxConfig::theta_num`): a value below
/// 2^10 at 2^−10, θ from 0 to just under 1 in steps of 0.002 or finer above θ 0.25 (Q18).
pub const THETA_BITS: u32 = 10;

/// Bits of detector B's threshold register θ_B (`FixedRxConfig::theta_b_num`), a value below
/// 2^10 at 2^−10 (Q22).
pub const THETA_B_BITS: u32 = 10;

/// Bits of a component of detector B's taps (Q22: `rxfront slotbq`, 3 bits as good as exact).
pub const B_TAP_BITS: u32 = 3;

/// Detector B's taps q: the STF's period (IEEE 802.11-2020 §17.3.3, Table I-2's 16 samples)
/// with each component rounded to [`B_TAP_BITS`] signed bits, the largest at ±3; ‖q‖² = 100.
/// A table, so that no floating point enters the fixed-point path; `rx_front_fixed`'s test
/// derives it from `rx_front::short_training_period`, the G1 from the standard's printed one.
pub const DETECTOR_B_TAPS: [IQ; STF_PERIOD] = [
    (1, 1),
    (-3, 0),
    (0, -2),
    (3, 0),
    (2, 0),
    (3, 0),
    (0, -2),
    (-3, 0),
    (1, 1),
    (0, -3),
    (-2, 0),
    (0, 3),
    (0, 2),
    (0, 3),
    (-2, 0),
    (0, -3),
];

/// [`DETECTOR_B_TAPS`].
pub fn detector_b_taps() -> [IQ; STF_PERIOD] {
    DETECTOR_B_TAPS
}

/// One sample of detector B (the RTL gate's per-sample values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DetectorBTrace {
    /// The matched filter's output m(n) = Σ_{i<16} conj(q_i)·x(n−15+i), exact (0 before
    /// sample 15).
    pub m: IQ,
    /// Σ_{p<4} |m(n−16p)|², exact.
    pub num: i128,
    /// E(n), the energy of the 64 samples ending at n (those before the first taken as 0).
    pub e: i64,
    /// 2^10·num ≥ θ_B·‖q‖²·E on a full window (n ≥ 63) with E > 0.
    pub fire: bool,
    /// A detection event: `fire` with the search enable set (run 1, `rx_front::MATCHED_RUN`).
    pub event: bool,
}

/// Detector B in integer arithmetic (Q22, the founder 2026-12-20): the STF matched filter with
/// [`DETECTOR_B_TAPS`] over four periods, normalised by the window's energy, as
/// `rx_front::matched_filter_metric` defines it, compared exactly:
/// 2^[`THETA_B_BITS`]·Σ_{p<4}|m(n−16p)|² ≥ `theta_b_num`·‖q‖²·E(n). The samples are `y`
/// ([`Y_BITS`] bits a component) narrowed to `det_bits` as detector A takes them; `search`
/// as detector A's enable (an event only with it set). With 13-bit samples |m| < 2^18 a
/// component, the sum < 2^38, E ≤ 2^31, reached only by 64 samples at −4096 both
/// ways; `dc_block` gives ±4095 at most, so the RTL's E (detector A's S) takes 31 bits
/// unsigned. Empty for an invalid configuration or a `search` of another length.
pub fn detector_b_trace_fixed(
    y: &[IQ],
    search: &[bool],
    fx: &FixedRxConfig,
) -> Vec<DetectorBTrace> {
    if !fx.is_valid() || search.len() != y.len() {
        return Vec::new();
    }
    let (d, span) = (STF_PERIOD, STF_PERIOD * MATCHED_PERIODS);
    let q = DETECTOR_B_TAPS;
    let q_energy: i128 = q.iter().map(|t| i128::from(t.0 * t.0 + t.1 * t.1)).sum();
    let x: Vec<IQ> = y
        .iter()
        .map(|&s| narrow_iq(s, Y_BITS, fx.det_bits))
        .collect();
    let e2 = |v: IQ| v.0 * v.0 + v.1 * v.1;
    let mut m2: Vec<i128> = Vec::with_capacity(x.len());
    let mut e = 0i64;
    let mut out = Vec::with_capacity(x.len());
    for n in 0..x.len() {
        let m = if n + 1 >= d {
            let base = n + 1 - d;
            q.iter().enumerate().fold((0i64, 0i64), |a, (i, t)| {
                let v = x[base + i];
                (a.0 + t.0 * v.0 + t.1 * v.1, a.1 + t.0 * v.1 - t.1 * v.0)
            })
        } else {
            (0, 0)
        };
        m2.push(i128::from(m.0) * i128::from(m.0) + i128::from(m.1) * i128::from(m.1));
        e += e2(x[n]);
        if n >= span {
            e -= e2(x[n - span]);
        }
        let full = n + 1 >= span;
        let num: i128 = if full {
            (0..MATCHED_PERIODS).map(|p| m2[n - d * p]).sum()
        } else {
            0
        };
        let fire = full
            && e > 0
            && num << THETA_B_BITS >= i128::from(fx.theta_b_num) * q_energy * i128::from(e);
        out.push(DetectorBTrace {
            m,
            num,
            e,
            fire,
            event: fire && search[n],
        });
    }
    out
}

/// Detector B one sample at a time, inside [`RxFrontFixed`]: the same rule and arithmetic as
/// [`detector_b_trace_fixed`] (which `tests` hold it to), on the samples narrowed to D bits.
#[derive(Debug, Clone)]
struct DetBFixed {
    x: Ring<IQ>,
    /// The last [`STF_PERIOD`] samples, each written twice so that they always lie in one
    /// piece, the oldest first: re, im.
    last: [[i32; 2 * STF_PERIOD]; 2],
    m2: Ring<i64>,
    e: i64,
    n: usize,
}

impl DetBFixed {
    fn new() -> Self {
        Self {
            x: Ring::new(STF_PERIOD * MATCHED_PERIODS + 1, (0, 0)),
            last: [[0; 2 * STF_PERIOD]; 2],
            m2: Ring::new(STF_PERIOD * (MATCHED_PERIODS - 1) + 1, 0),
            e: 0,
            n: 0,
        }
    }

    /// Takes sample n (D bits a component); whether B fires at it.
    fn push(&mut self, s: IQ, fx: &FixedRxConfig) -> bool {
        let (d, span) = (STF_PERIOD, STF_PERIOD * MATCHED_PERIODS);
        let n = self.n;
        self.n += 1;
        self.x.put(n, s);
        // D ≤ Y_BITS bits a component and 3-bit taps: the sums are far inside i32.
        let at = n % d;
        for (l, v) in self.last.iter_mut().zip([s.0, s.1]) {
            l[at] = v as i32;
            l[at + d] = v as i32;
        }
        let m = if n + 1 >= d {
            let [re, im] = &self.last;
            let (re, im) = (&re[at + 1..], &im[at + 1..]);
            let mut m = (0i32, 0i32);
            for ((t, &a), &b) in DETECTOR_B_TAPS.iter().zip(re).zip(im) {
                let t = (t.0 as i32, t.1 as i32);
                m.0 += t.0 * a + t.1 * b;
                m.1 += t.0 * b - t.1 * a;
            }
            (i64::from(m.0), i64::from(m.1))
        } else {
            (0, 0)
        };
        self.m2.put(n, m.0 * m.0 + m.1 * m.1);
        let e2 = |v: IQ| v.0 * v.0 + v.1 * v.1;
        self.e += e2(s);
        if n >= span {
            self.e -= e2(self.x.get(n - span));
        }
        if n + 1 < span || self.e <= 0 {
            return false;
        }
        // The sum of four |m|² < 2^38 and E ≤ 2^31 (`detector_b_trace_fixed`), θ_B < 2^10 and
        // the taps' energy < 2^8: both sides are below 2^49.
        let num: i64 = (0..MATCHED_PERIODS).map(|p| self.m2.get(n - d * p)).sum();
        let q_energy: i64 = DETECTOR_B_TAPS.iter().map(|t| t.0 * t.0 + t.1 * t.1).sum();
        num << THETA_B_BITS >= fx.theta_b_num * q_energy * self.e
    }
}

/// The fewest samples between two of the front's events (Q25): an event that comes sooner
/// after the last one is not taken. Each event starts the latch's CORDIC, which takes several
/// samples; A alone never comes sooner (its run is 8, `rx_front::AUTOCORR_RUN`), but A and B
/// together, and B with its run of 1, can. The first event of a frame is never dropped.
pub const EVENT_GAP: usize = 8;

/// A chain beside chain 0 at the front: its DC blocker, detector A's sums and the history of
/// its blocker's outputs.
#[derive(Debug, Clone)]
struct OtherChain {
    dc: Option<DcFixed>,
    det: DetFixed,
    y: Ring<IQ>,
}

/// Word lengths and constants of the fixed-point receiver front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedRxConfig {
    /// Fractional bits F of the DC blocker's accumulator (m·2^F).
    pub dc_frac: u32,
    /// Bits D of the samples entering detector A and the provisional latch.
    pub det_bits: u32,
    /// Detector threshold θ² as `theta_num / 2^theta_shift`: `rx_front::AUTOCORR_THRESHOLD`
    /// squared, 185/2^10 (θ 0.425046, the value 11840/2^16 had) — the nearest at or above
    /// 0.425². In the RTL a register of [`THETA_BITS`] bits at 2^−10 that the MAC writes
    /// (Q18, the founder 2026-12-20), its reset value this one; below 2^[`THETA_BITS`].
    pub theta_num: i64,
    /// See [`FixedRxConfig::theta_num`].
    pub theta_shift: u32,
    /// Detector B's threshold θ_B (on Σ|m|²/(‖q‖²·E), which is ≤ 1) as
    /// `theta_b_num / 2^THETA_B_BITS` (Q22, the founder 2026-12-20): 410/2^10 (0.4004), the
    /// whole frame's at half the budget in `rxfront slotbq`; the slot's 20 µs window takes
    /// 333 (0.325). A register of [`THETA_B_BITS`] bits in the RTL, below 2^[`THETA_B_BITS`].
    pub theta_b_num: i64,
    /// Detector A's energy rise as `rho_num / 2^rho_shift`: `rx_front::RISE_RATIO`,
    /// 1624/2^10 (2.0029 dB) — the nearest 10-bit numerator at or above it with 5 set bits
    /// (1623, the nearest, has 7); 0: no rise check (the model's only: the RTL refuses 0). The fixed model reads this, not
    /// `RxConfig::rise`: set both for a paired run.
    pub rho_num: i64,
    /// See [`FixedRxConfig::rho_num`].
    pub rho_shift: u32,
    /// The chains whose detector A sums (C, P₁, P₂ and the rise's two) are added before the
    /// one comparison, 1 to 4, chain 0 first (Q26, the founder 2026-12-21; the RTL has 1).
    /// θ and ρ are this number's own (`rxfront chains`); detector B stays chain 0's. Read by
    /// [`RxFrontFixed`] and what is built on it; the traces of one chain's detector do not.
    pub search_chains: usize,
    /// The chains the front chooses its master from at an event, 1 to 8, chain 0 first: the
    /// one with the most power over the rise's recent window (`rx_front::RISE_SHORT` samples)
    /// gives the samples of everything after the event. The master can change with every event
    /// until the LTF search has a candidate; the rotated history is not rebuilt then, so the
    /// correlator's windows across such an event mix two chains. 1: chain 0 always (Q12, the RTL). A
    /// model for a measurement (`rxlink event`), not a decision.
    pub master_chains: usize,
    /// What makes a chain the stronger of [`FixedRxConfig::master_chains`]. A model for a
    /// measurement (`rxlink hard`) but for its default, ADR 0013's amendment.
    pub master_by: MasterBy,
    /// Whether a change of the master rotates the new master's last samples into the history
    /// of the LTF correlators (the reach of one window, at the event's new step), in place of
    /// leaving the old master's there. A model for a measurement (`rxlink hard`).
    pub master_rebuild: bool,
    /// Samples in a row that a chain's own metric, detector A's |C|²/(P₁·P₂), is at 1/2 or
    /// above before the chain leaves the search's sum and the choice of the master: a constant
    /// tone, if loud beside the chains that are not steady ([`STEADY_SHARE`]). It is back at the
    /// first sample under 1/2. A preamble's short symbols hold the metric for at most 160
    /// samples; the DC blocker's tail after a strong frame can hold it for longer, with no frame
    /// lost to it (`docs/gates/rx_front.md`, 2026-12-30). With every chain of the front steady
    /// none leaves. For [`MasterBy::MetricRisen`]: the metric alone takes the chain of a quiet
    /// tone, which stays, for its master. When the master leaves, the search in progress
    /// ends: its samples are the tone's. 0: no chain leaves. A model for a measurement
    /// (`rxlink hard`), not a decision.
    pub steady_out: usize,
    /// θ² of detector A ([`FixedRxConfig::theta_num`]) while a searching chain is out: one
    /// chain's, right for two chains with one left. The sum's own θ on one chain fires on noise
    /// some 900 times over the budget (the same entry). With more than one left it is stricter
    /// than need be and costs acquisitions at low SNR.
    pub theta_num_out: i64,
    /// The rise ([`FixedRxConfig::rho_num`]) while a searching chain is out, one chain's.
    pub rho_num_out: i64,
    /// The searching chains brought to one level of noise before detector A sums them: a chain
    /// whose reference window (`rx_front::RISE_LONG`) holds less power than the loudest's counts
    /// 2^k times, the nearest power of two (from 3/2 on the next), with k at most this. 0: the
    /// chains are summed as they are. A bound of 2 takes in 6 dB; a
    /// greater one lifts a chain that hears nothing to the level of the one with the packet. A
    /// chain whose own metric is at 1/2 or above counts once: lifted, a quiet tone would fire by
    /// itself (`docs/gates/rx_front.md`, 2026-12-31). A model for a measurement
    /// (`rxlink weights`), not a decision.
    pub level_shift: u32,
    /// Whether an event of detector A opens the rise's waiver only when the rise holds at the
    /// event itself, so that events under the waiver do not renew it. `false`: every event
    /// of A does (R0-08c's rule, the RTL). Read by [`RxFrontFixed`] alone. A model for a
    /// measurement (`rxlink spur`: a steady tone renews the waiver until an acquisition), not a decision;
    /// the detector's traces (`detector_a_trace_search` and the like) do not know it.
    pub waiver_needs_rise: bool,
    /// CORDIC micro-rotations N.
    pub cordic_iters: u32,
    /// Width W_c the CORDIC input is block-normalised to.
    pub cordic_bits: u32,
    /// Angle resolution A: angles in units of 2π/2^A.
    pub angle_bits: u32,
    /// NCO phase accumulator width P (CFO resolution fs·2^−P).
    pub nco_phase_bits: u32,
    /// NCO table address bits L (the phase's top L bits).
    pub nco_lut_bits: u32,
    /// NCO table amplitude bits Q (signed; full scale 2^(Q−1) − 1).
    pub nco_amp_bits: u32,
    /// Bits Z of the rotated samples entering the LTF correlators.
    pub z_bits: u32,
    /// Bits T of the LTF taps (1: sign only, ±1 ± j).
    pub tap_bits: u32,
    /// Bits K the search correlator's output keeps before |c|².
    pub corr_bits: u32,
    /// Bits E of the samples entering the final coarse and fine CFO correlations.
    pub est_bits: u32,
    /// Weight w of the coarse CFO estimate in the CFO handed on, in 64ths (0..=64):
    /// `cfo = coarse + round((64 − w)·(fine − coarse)/64)`. 0 by decision (ADR 0007): the
    /// fine estimate, exactly. 15 is the AWGN optimum (`rx_front::FINE_WEIGHT` ≈ 49/64).
    pub coarse_weight_64: i64,
}

/// The measure by which [`RxFrontFixed`] picks its master at an event; a tie keeps the chain
/// with the lower number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MasterBy {
    /// The power over the rise's recent window: a noisier chain is louder too.
    #[default]
    Power,
    /// |C|, detector A's lag-16 correlation: noise adds nothing to its mean, a gain does.
    Correlation,
    /// Detector A's metric |C|²/(P₁·P₂): neither a gain nor the noise's level moves it but
    /// through the SNR. A chain without power (P₁·P₂ = 0) has the metric 0.
    /// A chain that hears no packet but a constant tone has the best metric of all.
    Metric,
    /// The metric among the chains whose own level has risen, detector A's recent mean power
    /// at least 3/2 of its reference before ([`DetSums::rise`]'s sums): what was there before
    /// the packet, a tone, is out. Where none has risen, the master stays.
    MetricRisen,
}

impl Default for FixedRxConfig {
    /// The widths chosen by the G2 sweep.
    fn default() -> Self {
        Self {
            dc_frac: 10,
            det_bits: 13,
            theta_num: 185,
            theta_shift: 10,
            theta_b_num: 410,
            rho_num: 1624,
            rho_shift: 10,
            search_chains: 1,
            master_chains: 1,
            master_by: MasterBy::Power,
            master_rebuild: false,
            steady_out: 0,
            theta_num_out: 185,
            rho_num_out: 1624,
            level_shift: 0,
            waiver_needs_rise: false,
            cordic_iters: 16,
            cordic_bits: 18,
            angle_bits: 16,
            nco_phase_bits: 22,
            nco_lut_bits: 9,
            nco_amp_bits: 11,
            z_bits: 12,
            tap_bits: 6,
            corr_bits: 20,
            est_bits: 12,
            coarse_weight_64: 0,
        }
    }
}

impl FixedRxConfig {
    /// Whether the widths are usable: `P ≥ A + 6` (the lag-64 step is an exact shift), table
    /// and register widths in range. The receiver functions do nothing on an invalid set.
    pub fn is_valid(&self) -> bool {
        (2..=24).contains(&self.nco_lut_bits)
            && self.nco_lut_bits <= self.nco_phase_bits
            && (2..=30).contains(&self.nco_amp_bits)
            && (2..=30).contains(&self.angle_bits)
            && self.nco_phase_bits <= 40
            && self.nco_phase_bits >= self.angle_bits + 6
            && (1..=Y_BITS).contains(&self.det_bits)
            && (1..=Y_BITS).contains(&self.est_bits)
            && (2..=30).contains(&self.z_bits)
            && (1..=16).contains(&self.tap_bits)
            && (2..=40).contains(&self.corr_bits)
            && (4..=40).contains(&self.cordic_bits)
            && self.cordic_iters <= 30
            && (1..=30).contains(&self.dc_frac)
            && (0..=64).contains(&self.coarse_weight_64)
            && self.theta_shift <= 16
            && (0..1 << THETA_BITS).contains(&self.theta_num)
            && (0..1 << THETA_B_BITS).contains(&self.theta_b_num)
            && (0..1 << 16).contains(&self.rho_num)
            && (0..1 << THETA_BITS).contains(&self.theta_num_out)
            && (0..1 << 16).contains(&self.rho_num_out)
            && self.level_shift <= 8
            && self.rho_shift <= 16
            && (1..=4).contains(&self.search_chains)
            && (1..=8).contains(&self.master_chains)
    }

    /// The chains whose samples the front reads.
    pub(crate) fn front_chains(&self) -> usize {
        self.search_chains.max(self.master_chains)
    }
}

/// Narrows a `from`-bit integer to `to` bits: drops the low bits with convergent rounding
/// (half to even) and saturates; widening shifts left, exactly. Convergent, because half-up
/// (or floor) adds a DC bias of up to ½ LSB, and on a quiet input that DC correlates perfectly
/// at lag 16 and trips the detector (G2 sweep, `docs/gates/rx_front.md`).
fn narrow(v: i64, from: u32, to: u32) -> i64 {
    match QFormat::new(to, to.saturating_sub(1)) {
        Ok(q) => requantize(
            v,
            from.saturating_sub(1),
            q,
            Rounding::HalfEven,
            Overflow::Saturate,
        ),
        Err(_) => 0,
    }
}

pub(crate) fn narrow_iq(v: IQ, from: u32, to: u32) -> IQ {
    (narrow(v.0, from, to), narrow(v.1, from, to))
}

pub(crate) fn imul(a: IQ, b: IQ) -> IQ {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

pub(crate) fn iconj(a: IQ) -> IQ {
    (a.0, -a.1)
}

pub(crate) fn iadd(a: IQ, b: IQ) -> IQ {
    (a.0 + b.0, a.1 + b.1)
}

pub(crate) fn iabs2(a: IQ) -> i128 {
    i128::from(a.0) * i128::from(a.0) + i128::from(a.1) * i128::from(a.1)
}

/// The low `bits` bits of `v`, sign-extended (a `bits`-wide register).
fn wrap(v: i64, bits: u32) -> i64 {
    let unused = 64 - bits.clamp(1, 64);
    (v << unused) >> unused
}

/// Bits needed for |v| (0 for 0).
fn bit_len(v: i64) -> u32 {
    u64::BITS - v.unsigned_abs().leading_zeros()
}

/// The CORDIC arctangent table: round(atan(2^−i)·2^A/(2π)), i < N. A constant ROM in the RTL.
/// Empty for an invalid configuration.
pub fn cordic_table(fx: &FixedRxConfig) -> Vec<i64> {
    if !fx.is_valid() {
        return Vec::new();
    }
    let scale = f64::from(1u32 << fx.angle_bits.min(30)) / (2.0 * PI);
    (0..fx.cordic_iters)
        .map(|i| (2f64.powi(-(i as i32)).atan() * scale).round() as i64)
        .collect()
}

/// ∠(re + j·im) in units of 2π/2^A, in [−2^(A−1), 2^(A−1)), by CORDIC vectoring: block
/// normalisation to W_c bits (a leading-zero count and a shift), a half-turn when re < 0, then N
/// shift-and-add micro-rotations driving im to zero. 0 for a zero input and for an invalid
/// configuration.
pub fn cordic_angle(re: i64, im: i64, fx: &FixedRxConfig) -> i64 {
    if !fx.is_valid() {
        return 0;
    }
    cordic_with(re, im, fx, &cordic_table(fx))
}

pub(crate) fn cordic_with(re: i64, im: i64, fx: &FixedRxConfig, table: &[i64]) -> i64 {
    if re == 0 && im == 0 {
        return 0;
    }
    // Components keep W_c − 3 magnitude bits: the vector can grow by √2 (both components at
    // full scale) times the CORDIC gain (≈ 1.65) < 4, so x and y fit W_c-bit registers.
    let target = fx.cordic_bits.saturating_sub(3).max(2);
    let len = bit_len(re).max(bit_len(im));
    let (mut x, mut y) = if len > target {
        let s = len - target;
        (re >> s, im >> s)
    } else {
        let s = target - len;
        (re << s, im << s)
    };
    let half_turn = 1i64 << (fx.angle_bits - 1);
    let mut z = 0i64;
    if x < 0 {
        x = -x;
        y = -y;
        z = half_turn;
    }
    for (i, a) in table.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if y > 0 {
            x += dx;
            y -= dy;
            z += a;
        } else {
            x -= dx;
            y += dy;
            z -= a;
        }
        // The x/y registers are W_c bits wide (two's complement): with W_c − 3 magnitude bits
        // in, they never wrap; the model wraps as the RTL would if they did.
        (x, y) = (wrap(x, fx.cordic_bits), wrap(y, fx.cordic_bits));
    }
    let full = 1i64 << fx.angle_bits;
    (z + half_turn).rem_euclid(full) - half_turn
}

/// e^(jφ) for a P-bit phase φ (units 2π/2^P): the top L bits address a quarter-wave table of
/// round((2^(Q−1) − 1)·cos/sin(2π·r/2^L)), r < 2^(L−2), folded by quadrant (exact negations
/// and swaps).
pub fn nco_rotator(phase: i64, fx: &FixedRxConfig) -> IQ {
    if !fx.is_valid() {
        return (0, 0);
    }
    rotate_with(phase, fx, &nco_table(fx))
}

/// The NCO's quarter-wave table: (cos, sin) for r < 2^(L−2). A constant ROM in the RTL.
/// Empty for an invalid configuration.
pub fn nco_table(fx: &FixedRxConfig) -> Vec<IQ> {
    if !fx.is_valid() {
        return Vec::new();
    }
    let l = fx.nco_lut_bits;
    let amp = f64::from((1u32 << (fx.nco_amp_bits - 1)) - 1);
    (0..1u64 << (l - 2))
        .map(|r| {
            let a = 2.0 * PI * r as f64 / f64::from(1u32 << l);
            (
                (amp * a.cos()).round() as i64,
                (amp * a.sin()).round() as i64,
            )
        })
        .collect()
}

/// The NCO mixer of the receiver's step 2: z = y·e^(jφ) for a [`Y_BITS`]-bit sample y and a
/// P-bit phase φ, the product narrowed (half to even, saturating) to Z bits. `None` for an
/// invalid configuration.
pub fn nco_mix(y: IQ, phase: i64, fx: &FixedRxConfig) -> Option<IQ> {
    fx.is_valid()
        .then(|| nco_mix_with(y, phase, fx, &nco_table(fx)))
}

pub(crate) fn nco_mix_with(y: IQ, phase: i64, fx: &FixedRxConfig, table: &[IQ]) -> IQ {
    let prod = imul(y, rotate_with(phase, fx, table));
    narrow_iq(prod, Y_BITS + fx.nco_amp_bits - 1, fx.z_bits)
}

/// The CFO taken out of the decoder's samples (R0-09 G2, stage B; G0 in
/// `docs/gates/rx_ofdm.md`): z(n) = y(n)·e^(−jφ·n) for the DC blocker's [`Y_BITS`]-bit output
/// y and the acquisition's CFO word φ ([`FixedAcquisition::cfo_phase`], 2π/2^P per sample),
/// with the front's own rotator ([`nco_mix`]: a P-bit accumulator that wraps, the table
/// addressed by the phase's top L bits) and its narrowing (half to even, saturating) to
/// `out_bits`. At `out_bits` = Z this is the mixer of the receiver's step 2; one bit more
/// keeps the ADC's last bit. Sample 0 is the stream's first: a constant phase is the channel
/// estimate's to absorb. Nothing (an empty stream) for an invalid configuration or an
/// `out_bits` outside 2..=30.
///
/// Where the hardware forms this stream and how wide it is handed on is ADR 0008's decision;
/// this is the candidate the measurements are made with.
pub fn correct_fixed(y: &[IQ], cfo_phase: i64, out_bits: u32, fx: &FixedRxConfig) -> Vec<IQ> {
    if !fx.is_valid() || !(2..=30).contains(&out_bits) {
        return Vec::new();
    }
    let table = nco_table(fx);
    let mut phase = 0i64;
    y.iter()
        .map(|&v| turn(v, &mut phase, cfo_phase, out_bits, fx, &table))
        .collect()
}

/// One sample of [`correct_fixed`]: `v` turned by `phase`, which then steps back by the CFO
/// word.
pub(crate) fn turn(
    v: IQ,
    phase: &mut i64,
    cfo_phase: i64,
    out_bits: u32,
    fx: &FixedRxConfig,
    table: &[IQ],
) -> IQ {
    let p = fx.nco_phase_bits;
    let prod = imul(v, rotate_with(*phase, fx, table));
    *phase = (*phase - cfo_phase.rem_euclid(1i64 << p)).rem_euclid(1i64 << p);
    narrow_iq(prod, Y_BITS + fx.nco_amp_bits - 1, out_bits)
}

/// n / d for d > 0, rounded half to even.
fn div_half_even(n: i128, d: i128) -> i128 {
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
        std::cmp::Ordering::Less => q,
    }
}

/// The DC offset of the ADC's samples `x` in ADC LSB, estimated from the two long training
/// symbols whose FFT windows start at `fft_start` and 64 samples on; the integer counterpart
/// of [`crate::rx_front::ltf_dc_offset`] (candidate for ADR 0008's hand-off; G0 in
/// `docs/gates/rx_front.md`). With e the front's rotator at the phase 64·`cfo_phase`
/// (rounded to the table's address), A its amplitude and d = A − e:
/// S = Σ (x[n + 64]·A − e·x[n]) over the 64 pairs, exactly, and D = S·d*/(64·|d|²) rounded
/// half to even and saturated to the ADC's 12 bits. One division per packet.
///
/// Zero where 256·|d|² < A² (the float model's [`crate::rx_front::DC_MIN_TURN`], decided on
/// the table's entry: with the default table from a CFO word of 704, 3.36 kHz at 20 MHz,
/// where the float model's edge is 3.11 kHz): the offset is then within about a hundredth
/// of a subcarrier spacing of the unused subcarrier. `None` when the stream does not hold
/// the 128 samples (whatever the CFO) or the configuration is invalid.
pub fn ltf_dc_offset_fixed(
    x: &[(i16, i16)],
    fft_start: usize,
    cfo_phase: i64,
    fx: &FixedRxConfig,
) -> Option<IQ> {
    if !fx.is_valid() {
        return None;
    }
    let field = x.get(fft_start..fft_start.checked_add(PAIR_LEN)?)?;
    let table = nco_table(fx);
    let (p, l) = (fx.nco_phase_bits, fx.nco_lut_bits);
    // Half a table address, added before the phase is cut to the address (a tie goes up).
    let half_address = p.checked_sub(l + 1).map_or(0, |k| 1i64 << k);
    let turn = cfo_phase.rem_euclid(1i64 << p) * LTF_SYMBOL_LEN as i64 + half_address;
    let e = rotate_with(turn, fx, &table);
    let a = rotate_with(0, fx, &table).0;
    let d = (a - e.0, -e.1);
    let d2 = iabs2(d);
    if 256 * d2 < i128::from(a) * i128::from(a) {
        return Some((0, 0));
    }
    let (first, second) = field.split_at(LTF_SYMBOL_LEN);
    let s = first.iter().zip(second).fold((0i64, 0i64), |s, (&u, &v)| {
        let turned = imul(e, (i64::from(u.0), i64::from(u.1)));
        (
            s.0 + i64::from(v.0) * a - turned.0,
            s.1 + i64::from(v.1) * a - turned.1,
        )
    });
    // With the default rotator (Q = 11) and 12-bit samples |S| < 2^29, the numerator has 42
    // bits and the divisor 28: the hardware's widths. The model keeps the products in 128
    // bits, so that no rotator the configuration allows (Q up to 30) and no 16-bit sample
    // overflows them.
    let wide = |v: i64| i128::from(v);
    let num = (
        wide(s.0) * wide(d.0) + wide(s.1) * wide(d.1),
        wide(s.1) * wide(d.0) - wide(s.0) * wide(d.1),
    );
    let den = LTF_SYMBOL_LEN as i128 * d2;
    let (lo, hi) = (-(1i128 << (ADC_BITS - 1)), (1i128 << (ADC_BITS - 1)) - 1);
    let q = |n: i128| div_half_even(n, den).clamp(lo, hi) as i64;
    Some((q(num.0), q(num.1)))
}

/// The ADC's samples less a DC offset in ADC LSB, saturated to the [`Y_BITS`] of the
/// rotator's input: what [`correct_fixed`] is handed when the offset comes from
/// [`ltf_dc_offset_fixed`] instead of the DC blocker. Two 12-bit values never exceed the limit.
pub fn remove_dc_fixed(x: &[(i16, i16)], dc: IQ) -> Vec<IQ> {
    x.iter().map(|&v| remove_dc(v, dc)).collect()
}

/// One sample of [`remove_dc_fixed`].
pub(crate) fn remove_dc(x: (i16, i16), dc: IQ) -> IQ {
    let (lo, hi) = (-(1i64 << (Y_BITS - 1)), (1i64 << (Y_BITS - 1)) - 1);
    (
        (i64::from(x.0) - dc.0).clamp(lo, hi),
        (i64::from(x.1) - dc.1).clamp(lo, hi),
    )
}

/// The stream the decoder is handed (ADR 0008, decision 1): the ADC's samples `x` less the
/// offset [`ltf_dc_offset_fixed`] finds in the two long training symbols at `fft_start`
/// ([`remove_dc_fixed`]), with the CFO word `cfo_phase` taken out by the front's rotator
/// ([`correct_fixed`]) and narrowed to [`Y_BITS`]: the ADC's LSB is kept, and
/// `rx_ofdm_fixed`'s default input is this width. The whole stream is rotated from its
/// sample 0 with the one offset of this packet; `None` when the stream does not hold the two
/// symbols or the configuration is invalid.
///
/// Where the hardware's replay starts, and so the phase its first sample is rotated by, is
/// the streaming model's to fix (`RxFrontFixed`'s second history, before the hand-off's RTL).
pub fn handoff_fixed(
    x: &[(i16, i16)],
    fft_start: usize,
    cfo_phase: i64,
    fx: &FixedRxConfig,
) -> Option<Vec<IQ>> {
    let dc = ltf_dc_offset_fixed(x, fft_start, cfo_phase, fx)?;
    Some(correct_fixed(
        &remove_dc_fixed(x, dc),
        cfo_phase,
        Y_BITS,
        fx,
    ))
}

pub(crate) fn rotate_with(phase: i64, fx: &FixedRxConfig, table: &[IQ]) -> IQ {
    let l = fx.nco_lut_bits;
    let p = fx.nco_phase_bits;
    let addr = (phase.rem_euclid(1i64 << p) >> (p - l)) as usize;
    let quarter = 1usize << (l - 2);
    let (q, r) = (addr / quarter, addr % quarter);
    let (c, s) = table.get(r).copied().unwrap_or((0, 0));
    match q {
        0 => (c, s),
        1 => (-s, c),
        2 => (-c, -s),
        _ => (s, -c),
    }
}

/// The LTF symbol's taps in T bits, scaled to its largest component (T = 1: signs, ±1 ± j).
/// Zeros for an invalid configuration.
pub fn ltf_taps(fx: &FixedRxConfig) -> [IQ; LTF_SYMBOL_LEN] {
    if !fx.is_valid() {
        return [(0, 0); LTF_SYMBOL_LEN];
    }
    let ltf = long_training_symbol();
    let peak = ltf
        .iter()
        .flat_map(|s| [s.0.abs(), s.1.abs()])
        .fold(0.0f64, f64::max);
    let mut out = [(0, 0); LTF_SYMBOL_LEN];
    for (o, s) in out.iter_mut().zip(ltf.iter()) {
        *o = if fx.tap_bits <= 1 {
            let sgn = |v: f64| if v < 0.0 { -1 } else { 1 };
            (sgn(s.0), sgn(s.1))
        } else {
            let full = f64::from((1u32 << (fx.tap_bits - 1)) - 1);
            let q = |v: f64| (v / peak * full).round() as i64;
            (q(s.0), q(s.1))
        };
    }
    out
}

/// The LTF search correlator: c = Σ_{k<128} z(k)·conj(tap(k mod 64)) over a window of 128
/// Z-bit samples (oldest first, T1 T2), narrowed to K bits (half to even, saturating).
/// |c| ≤ 128·2^(Z−1)·2^(T−1)·2, so the full sum is a (Z + T + 8)-bit value whose top K bits are
/// kept. `None` when `fx` is not valid.
pub fn ltf_corr(window: &[IQ; PAIR_LEN], fx: &FixedRxConfig) -> Option<IQ> {
    fx.is_valid()
        .then(|| ltf_corr_with(window, fx, &ltf_taps(fx)))
}

fn ltf_corr_with(window: &[IQ; PAIR_LEN], fx: &FixedRxConfig, taps: &[IQ; LTF_SYMBOL_LEN]) -> IQ {
    let c = window.iter().enumerate().fold((0, 0), |a, (k, z)| {
        iadd(a, imul(*z, iconj(taps[k % LTF_SYMBOL_LEN])))
    });
    let full = fx.z_bits + fx.tap_bits + 8;
    narrow_iq(c, full, fx.corr_bits)
}

/// The last [`PAIR_LEN`] rotated samples for the search correlator, each written twice so that
/// the window always lies in one piece, the oldest first: re and im (Z ≤ 30 bits).
#[derive(Debug, Clone)]
struct CorrWindow {
    z: [[i32; 2 * PAIR_LEN]; 2],
    /// The taps T, conjugated.
    taps: [[i32; LTF_SYMBOL_LEN]; 2],
    /// Whether the sums fit 32 bits: 256 products under 2^(Z−1)·2^(T−1), so under 2^(Z+T+6).
    small: bool,
}

impl CorrWindow {
    fn new(fx: &FixedRxConfig, taps: &[IQ; LTF_SYMBOL_LEN]) -> Self {
        Self {
            z: [[0; 2 * PAIR_LEN]; 2],
            taps: [taps.map(|t| t.0 as i32), taps.map(|t| -t.1 as i32)],
            small: fx.z_bits.saturating_add(fx.tap_bits) <= 24,
        }
    }

    fn put(&mut self, n: usize, z: IQ) {
        let at = n % PAIR_LEN;
        for (w, v) in self.z.iter_mut().zip([z.0, z.1]) {
            w[at] = v as i32;
            w[at + PAIR_LEN] = v as i32;
        }
    }

    /// [`ltf_corr_with`] of the window that ends at sample n, the last one put.
    fn corr(&self, n: usize, fx: &FixedRxConfig) -> IQ {
        let from = n % PAIR_LEN + 1;
        let half = |c: usize, h: usize| {
            let from = from + h * LTF_SYMBOL_LEN;
            &self.z[c][from..from + LTF_SYMBOL_LEN]
        };
        // Both halves meet the same taps: their sum does once.
        let re = half(0, 0).iter().zip(half(0, 1)).map(|(a, b)| a + b);
        let im = half(1, 0).iter().zip(half(1, 1)).map(|(a, b)| a + b);
        let taps = self.taps[0].iter().zip(&self.taps[1]);
        let c = if self.small {
            let mut c = (0i32, 0i32);
            for ((re, im), (&tr, &ti)) in re.zip(im).zip(taps) {
                c.0 += re * tr - im * ti;
                c.1 += re * ti + im * tr;
            }
            (i64::from(c.0), i64::from(c.1))
        } else {
            re.zip(im)
                .zip(taps)
                .fold((0, 0), |a, ((re, im), (&tr, &ti))| {
                    let v = (i64::from(re), i64::from(im));
                    iadd(a, imul(v, (i64::from(tr), i64::from(ti))))
                })
        };
        narrow_iq(c, fx.z_bits + fx.tap_bits + 8, fx.corr_bits)
    }
}

/// Scales float samples by `gain` into the 12-bit ADC: round, saturate.
pub fn to_adc(x: &[(f64, f64)], gain: f64) -> Vec<(i16, i16)> {
    let q = |v: f64| {
        (v * gain)
            .round()
            .clamp(-f64::from(ADC_FULL_SCALE), f64::from(ADC_FULL_SCALE - 1)) as i16
    };
    x.iter().map(|&(a, b)| (q(a), q(b))).collect()
}

/// Causal DC blocker in integers: M = m·2^F, e = x·2^F − M, M += e >> k (k the gear shift of
/// [`crate::rx_front::DcBlocker`]), y = e·2^−F rounded half to even, saturated to [`Y_BITS`].
/// F must exceed the steady-state shift: the floored e >> k has a dead zone of 2^k LSB of M,
/// i.e. a residual DC up to 2^(k−F) LSB that trips the detector on a quiet input.
#[derive(Debug, Clone)]
struct DcFixed {
    shift: u32,
    frac: u32,
    m: IQ,
    n: u64,
}

impl DcFixed {
    fn push(&mut self, x: IQ) -> IQ {
        let k = (u64::BITS - 1 - self.n.saturating_add(1).leading_zeros()).min(self.shift);
        let e = ((x.0 << self.frac) - self.m.0, (x.1 << self.frac) - self.m.1);
        self.m = (self.m.0 + (e.0 >> k), self.m.1 + (e.1 >> k));
        self.n = self.n.saturating_add(1);
        (
            narrow(e.0, Y_BITS + self.frac, Y_BITS),
            narrow(e.1, Y_BITS + self.frac, Y_BITS),
        )
    }
}

/// Detector A in integers: D-bit inputs, exact running sums over [`AUTOCORR_LEN`] lag-16
/// products, fire when 2^s·|C|² ≥ num·P₁·P₂.
#[derive(Debug, Clone)]
struct DetFixed {
    hist: Ring<IQ>,
    n: usize,
    c: IQ,
    p1: i64,
    p2: i64,
    /// |x|² of the last [`RISE_SPAN`] inputs, and the rise's two sums over them.
    pow: Ring<i64>,
    short: i64,
    long: i64,
}

/// What detector A compares after a sample: its sums, which add over chains (Q26).
#[derive(Debug, Clone, Copy, Default)]
struct DetSums {
    c: IQ,
    p1: i64,
    p2: i64,
    short: i64,
    long: i64,
    /// Whether the window of lag products is full.
    full: bool,
}

impl DetSums {
    /// Another chain's sums of the same sample added (one clock: the windows fill together).
    fn add(&mut self, o: &Self) {
        self.c = iadd(self.c, o.c);
        self.p1 += o.p1;
        self.p2 += o.p2;
        self.short += o.short;
        self.long += o.long;
    }

    /// The sums 2^k times as large, the nearest power of two to `loudest` over this chain's
    /// reference, k ≤ `most` ([`FixedRxConfig::level_shift`]).
    fn levelled(&self, loudest: i64, most: u32) -> Self {
        // Sums under 2^40: with k ≤ 8 nothing here passes 2^50.
        let k = (0..most)
            .take_while(|&k| 2 * loudest >= (3 * self.long) << k)
            .count() as u32;
        Self {
            c: (self.c.0 << k, self.c.1 << k),
            p1: self.p1 << k,
            p2: self.p2 << k,
            short: self.short << k,
            long: self.long << k,
            full: self.full,
        }
    }

    /// The energy rise: short·LONG·2^s ≥ num·long·SHORT, i.e. the recent mean power at least
    /// num/2^s times the reference's; true on a silent reference.
    fn rise(&self, fx: &FixedRxConfig) -> bool {
        fx.rho_num == 0
            || self.long == 0
            || (i128::from(self.short) * RISE_LONG as i128) << fx.rho_shift
                >= i128::from(fx.rho_num) * i128::from(self.long) * RISE_SHORT as i128
    }

    /// Whether the chain's recent mean power is at least 3/2 of that of its reference window.
    /// Far under the rise that detector A asks of a packet (`rho_num`): a chain at −1 dB has
    /// 1.8 once the window is full; a tone of 4 steps under 0.6 of noise has 1 and spreads by 5 %.
    fn risen(&self) -> bool {
        // Both sums are under 2^40: the products fit i128.
        self.short > 0
            && 2 * i128::from(self.short) * RISE_LONG as i128
                >= 3 * i128::from(self.long) * RISE_SHORT as i128
    }

    /// Whether the metric |C|²/(P₁·P₂) is at 1/2 or above: a chain with a clean tone, or a clean
    /// packet's short symbols.
    fn steady(&self) -> bool {
        // As in `fire`: |C|² ≤ P₁·P₂ < 2^64.
        let p = i128::from(self.p1) * i128::from(self.p2);
        self.full && p > 0 && 2 * iabs2(self.c) >= p
    }

    /// Whether this chain's sums make it a better master than `o`'s.
    fn better(&self, o: &Self, by: MasterBy) -> bool {
        match by {
            MasterBy::Power => self.short > o.short,
            MasterBy::Correlation => iabs2(self.c) > iabs2(o.c),
            MasterBy::Metric => {
                // One chain's |C|² ≤ P₁·P₂ < 2^64 (`fire`): the products fit u128.
                let c2 = |s: &Self| iabs2(s.c).unsigned_abs();
                let p = |s: &Self| (i128::from(s.p1) * i128::from(s.p2)).unsigned_abs();
                // A chain without power has no metric to cross-multiply: any other beats it.
                c2(self) > 0 && (p(o) == 0 || c2(self) * p(o) > c2(o) * p(self))
            }
            MasterBy::MetricRisen => match (self.risen(), o.risen()) {
                (a, b) if a != b => a,
                _ => self.better(o, MasterBy::Metric),
            },
        }
    }

    /// Whether the metric is at or above the threshold.
    fn fire(&self, fx: &FixedRxConfig) -> bool {
        // Exact: a chain's |C|, P₁, P₂ < 48·2·4096² < 2^32, four chains' < 2^34, 2^42 with the
        // greatest `level_shift`, so 2^16·|C|² < 2^101 and θ_num·P₁·P₂ < 2^100 fit i128.
        // (A common normalising shift sized on max(P₁, P₂) zeroed the smaller sum at a power
        // onset and fired on it — pre-PR review; an RTL may normalise each term separately only
        // if the model changes with it.)
        self.full
            && self.p1 > 0
            && self.p2 > 0
            && (iabs2(self.c) << fx.theta_shift)
                >= i128::from(fx.theta_num) * i128::from(self.p1) * i128::from(self.p2)
    }
}

/// A chain with a steady tone leaves the search ([`FixedRxConfig::steady_out`]) if its power P₁
/// is once at least one in so many of its own and that of the chains that are not steady. Measured
/// (`docs/gates/rx_front.md`, 2026-12-30): a quieter tone costs more frames by leaving, since the
/// chains left need the stricter θ, than by staying. A quarter is under the 0.35 of the sum at
/// which a tone alone fires two chains' θ (0.35² = 126/2^10), over the 0.22 of four chains'.
const STEADY_SHARE: i64 = 4;

/// Samples the energy rise spans: its recent window, the gap, its reference window.
const RISE_SPAN: usize = RISE_SHORT + RISE_GAP + RISE_LONG;

impl DetFixed {
    fn new() -> Self {
        Self {
            hist: Ring::new(AUTOCORR_LEN + STF_PERIOD + 1, (0, 0)),
            n: 0,
            c: (0, 0),
            p1: 0,
            p2: 0,
            pow: Ring::new(RISE_SPAN + 1, 0),
            short: 0,
            long: 0,
        }
    }

    /// The energy rise's two sums at sample n (exact; with components in ±4095, as the DC
    /// blocker gives, |x|² < 2^25, the recent sum < 2^31 — the RTL's width — the reference
    /// < 2^32), the inputs before the first taken as 0.
    fn rise_step(&mut self, n: usize, s: IQ) {
        let e = s.0 * s.0 + s.1 * s.1;
        self.pow.put(n, e);
        self.short += e;
        if n >= RISE_SHORT {
            self.short -= self.pow.get(n - RISE_SHORT);
        }
        if n >= RISE_SHORT + RISE_GAP {
            self.long += self.pow.get(n - RISE_SHORT - RISE_GAP);
        }
        if n >= RISE_SPAN {
            self.long -= self.pow.get(n - RISE_SPAN);
        }
    }

    /// The sums after this sample.
    fn push(&mut self, s: IQ) -> DetSums {
        let (d, len, n) = (STF_PERIOD, AUTOCORR_LEN, self.n);
        self.hist.put(n, s);
        self.rise_step(n, s);
        self.n += 1;
        if n >= d {
            let x = |j: usize| self.hist.get(j);
            let k = n - d;
            let e2 = |v: IQ| v.0 * v.0 + v.1 * v.1;
            self.c = iadd(self.c, imul(x(k), iconj(x(n))));
            self.p1 += e2(x(k));
            self.p2 += e2(x(n));
            if k >= len {
                let old = k - len;
                let p = imul(x(old), iconj(x(old + d)));
                self.c = (self.c.0 - p.0, self.c.1 - p.1);
                self.p1 -= e2(x(old));
                self.p2 -= e2(x(old + d));
            }
        }
        DetSums {
            c: self.c,
            p1: self.p1,
            p2: self.p2,
            short: self.short,
            long: self.long,
            full: n + 1 >= d + len,
        }
    }
}

/// One sample of the fixed-point detection path (the RTL gate's per-sample values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DetectorTrace {
    /// DC blocker output, [`Y_BITS`] bits.
    pub y: IQ,
    /// Detector A's metric at or above the threshold at this sample.
    pub fire: bool,
    /// The energy rise met at this sample.
    pub rise: bool,
    /// A detection event: the run counter (of samples with `fire` and `rise`, or `fire` alone
    /// for `rx_front::RISE_WAIVER` samples after an event) reached `run` (it restarts after
    /// each event).
    pub event: bool,
}

/// The fixed-point detection path per sample: DC blocker, detector A, run counter restarting
/// after each event — the receiver's step 1 without the acquisition's counter reset. Empty for
/// an invalid configuration.
pub fn detector_trace_fixed(
    x: &[(i16, i16)],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
) -> Vec<DetectorTrace> {
    if !fx.is_valid() {
        return Vec::new();
    }
    let y = dc_block_fixed(x, cfg, fx);
    let det = detector_a_trace_fixed(&y, cfg, fx);
    y.iter()
        .zip(&det)
        .map(|(&y, d)| DetectorTrace {
            y,
            fire: d.fire,
            rise: d.rise,
            event: d.event,
        })
        .collect()
}

/// One sample of detector A alone (the RTL gate `det_y`'s per-sample values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DetectorATrace {
    /// The lag-16 correlation sum C after this sample, exact.
    pub c: IQ,
    /// The two energies P₁, P₂ after this sample, exact.
    pub p: (i64, i64),
    /// The metric is at or above the threshold at this sample.
    pub fire: bool,
    /// The energy rise met at this sample.
    pub rise: bool,
    /// A detection event: as [`DetectorTrace::event`].
    pub event: bool,
}

/// Detector A with its run counter on blocker outputs given directly ([`Y_BITS`] bits a
/// component), without the DC blocker in front: [`detector_trace_fixed`]'s second half.
/// For the RTL gate of the detector over the whole range of its sums, which a 12-bit ADC
/// behind the blocker does not reach (|C|, P₁, P₂ of 2^30 and more need |y| near 4095 over
/// a window). The components of y are taken as [`Y_BITS`]-bit values; the caller keeps
/// them in range. Empty for an invalid configuration.
pub fn detector_a_trace_fixed(y: &[IQ], cfg: &RxConfig, fx: &FixedRxConfig) -> Vec<DetectorATrace> {
    detector_a_trace_waiver(y, cfg, fx, RISE_WAIVER)
}

/// [`detector_a_trace_fixed`] with the rise waived for `waiver` samples after an event in
/// place of `rx_front::RISE_WAIVER`: for choosing gate vectors on which the waiver's length
/// decides an event (`rvec det_y`). Empty for an invalid configuration.
pub fn detector_a_trace_waiver(
    y: &[IQ],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
    waiver: usize,
) -> Vec<DetectorATrace> {
    detector_a_trace_search(y, &vec![true; y.len()], cfg, fx, waiver)
}

/// [`detector_a_trace_waiver`] with a search enable a sample at a time (Q18, the founder
/// 2026-12-20: a TDMA slot searches only its window): a sample with `search[n]` false counts
/// as one that does not fire for the run (the run restarts; no event), while C, P, `fire`,
/// `rise` and the waiver's count go on. Empty for an invalid configuration or a `search` of
/// another length.
pub fn detector_a_trace_search(
    y: &[IQ],
    search: &[bool],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
    waiver: usize,
) -> Vec<DetectorATrace> {
    if !fx.is_valid() || search.len() != y.len() {
        return Vec::new();
    }
    let mut det = DetFixed::new();
    let run = cfg.run.max(1);
    let mut count = 0;
    let mut waive_until = 0;
    y.iter()
        .enumerate()
        .map(|(n, &s)| {
            let sums = det.push(narrow_iq(s, Y_BITS, fx.det_bits));
            let (fire, rise) = (sums.fire(fx), sums.rise(fx));
            let mut event = false;
            if search[n] && fire && (rise || n < waive_until) {
                count += 1;
                if count >= run {
                    event = true;
                    count = 0;
                    waive_until = n + waiver;
                }
            } else {
                count = 0;
            }
            DetectorATrace {
                c: sums.c,
                p: (sums.p1, sums.p2),
                fire,
                rise,
                event,
            }
        })
        .collect()
}

/// Every detection event of the fixed-point detector (DC blocker, detector A, run counter
/// restarting after each event).
pub fn detections_fixed(x: &[(i16, i16)], cfg: &RxConfig, fx: &FixedRxConfig) -> Vec<usize> {
    detector_trace_fixed(x, cfg, fx)
        .iter()
        .enumerate()
        .filter_map(|(n, t)| t.event.then_some(n))
        .collect()
}

/// The fixed-point DC blocker over a whole stream (a copy when it is disabled).
pub fn dc_block_fixed(x: &[(i16, i16)], cfg: &RxConfig, fx: &FixedRxConfig) -> Vec<IQ> {
    let mut dc = dc_fixed(cfg, fx);
    x.iter()
        .map(|&(a, b)| dc_out(&mut dc, (i64::from(a), i64::from(b))))
        .collect()
}

fn dc_fixed(cfg: &RxConfig, fx: &FixedRxConfig) -> Option<DcFixed> {
    cfg.dc_shift.map(|shift| DcFixed {
        shift: shift.min(30),
        frac: fx.dc_frac.max(1),
        m: (0, 0),
        n: 0,
    })
}

fn dc_out(dc: &mut Option<DcFixed>, x: IQ) -> IQ {
    match dc {
        Some(d) => d.push(x),
        None => x,
    }
}

/// An acquisition by the fixed-point receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedAcquisition {
    /// The sample at which the acquisition was declared.
    pub decided_at: usize,
    /// The detection that opened the LTF search.
    pub detected_at: usize,
    /// First sample of GI2 on the first-path grid.
    pub ltf_start: usize,
    /// First sample of the FFT window of T1 (first path − back-off).
    pub fft_start: usize,
    /// The CFO handed on (the fine estimate unless `coarse_weight_64` is set), in units of
    /// 2π/2^P per sample: the downstream NCO's step is its negative.
    pub cfo_phase: i64,
    /// Coarse (STF) estimate alone, same units.
    pub coarse_phase: i64,
    /// Fine estimate alone (coarse + resolved LTF residual), same units.
    pub fine_phase: i64,
}

impl FixedAcquisition {
    /// The CFO handed on, in Hz.
    pub fn cfo_hz(&self, fx: &FixedRxConfig, sample_rate_hz: f64) -> f64 {
        self.cfo_phase as f64 * sample_rate_hz / 2f64.powi(fx.nco_phase_bits as i32)
    }
}

#[derive(Debug, Clone, Copy)]
struct Search {
    opened_by: usize,
    first: usize,
    deadline: usize,
    best: Option<(usize, i128)>,
}

/// The LTF search's arithmetic and control (steps 1 and 3 of [`RxFrontFixed`]): the energy
/// metric of the correlator's outputs, the search window an event opens or extends, the
/// running maximum and its acceptance. One copy of it, run by the front and by
/// [`SearchAloneFixed`].
#[derive(Debug, Clone)]
struct LtfSearch {
    w: usize,
    pair: Ring<i128>,
    energy: Ring<i128>,
    search: Option<Search>,
    /// The positions given since the last gap: from the first to before the second.
    given: (usize, usize),
}

impl LtfSearch {
    fn new(w: usize) -> Self {
        Self {
            w,
            pair: Ring::new(GI_LEN, 0),
            energy: Ring::new(LTF_SYMBOL_LEN + GI_LEN + 1, 0),
            search: None,
            given: (0, 0),
        }
    }

    fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// Step 1: a detection event at sample `n` opens a search or moves its deadline.
    fn event(&mut self, n: usize) {
        let deadline = n + SEARCH_OFFSET + SEARCH_LEN;
        match &mut self.search {
            Some(s) => s.deadline = deadline,
            None => {
                self.search = Some(Search {
                    opened_by: n,
                    first: n + SEARCH_OFFSET,
                    deadline,
                    best: None,
                })
            }
        }
    }

    /// Whether the open search holds a maximum.
    fn has_candidate(&self) -> bool {
        self.search.is_some_and(|s| s.best.is_some())
    }

    /// An acquisition closes the search.
    fn close(&mut self) {
        self.search = None;
    }

    /// Step 3: the correlator's output `cq` of the window that starts at position `i`. Returns
    /// the energy completed by it and the candidate accepted, if any (only while
    /// `decision_free`: no decision in flight).
    fn position(
        &mut self,
        i: usize,
        cq: IQ,
        decision_free: bool,
    ) -> (Option<i128>, Option<Accepted>) {
        self.pair.put(i, iabs2(cq));
        if self.given.1 != i {
            self.given.0 = i;
        }
        self.given.1 = i + 1;
        if self.w == 0 {
            return (None, None);
        }
        // An energy is of positions that were all given.
        let Some(j) = (i + 1).checked_sub(self.w).filter(|&j| j >= self.given.0) else {
            return (None, None);
        };
        let e: i128 = (j..j + self.w).map(|p| self.pair.get(p)).sum();
        self.energy.put(j, e);
        let Some(mut s) = self.search else {
            return (Some(e), None);
        };
        if j < s.first {
            return (Some(e), None);
        }
        if j >= s.deadline {
            self.search = None;
            return (Some(e), None);
        }
        if s.best.is_none_or(|(_, emax)| e > emax) {
            s.best = Some((j, e));
        }
        let mut accepted = None;
        if let Some((imax, emax)) = s.best {
            if decision_free && j >= imax + LTF_SYMBOL_LEN + self.w - 1 {
                accepted = Some(Accepted {
                    imax,
                    emax,
                    deadline: s.deadline,
                    opened_by: s.opened_by,
                });
                s.best = None;
            }
        }
        self.search = if j + 1 >= s.deadline { None } else { Some(s) };
        (Some(e), accepted)
    }
}

/// The first long symbol's place on the decision's grid: of the search's energies `grid` =
/// e(imax) … e(imax + w), cut at the search's deadline, the offset of the last that keeps 7/8
/// of the maximum `emax` (keep = emax − ⌊emax / 8⌋, at the energies' full width). `None` when
/// none does. The rule of [`RxFrontFixed`]'s decision, alone: the reference of the bench of
/// `rx_decide` on energies the chain cannot produce.
pub fn latest_start(emax: i128, grid: &[i128]) -> Option<usize> {
    let keep = emax - (emax >> 3);
    grid.iter().rposition(|&e| e >= keep)
}

/// What [`SearchAloneFixed::push`] gives for a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStep {
    /// The energy completed at this sample ([`SampleTrace::energy`]).
    pub energy: Option<i128>,
    /// The candidate accepted at this sample ([`SampleTrace::accepted`]).
    pub accepted: Option<Accepted>,
    /// Whether an acquisition was applied at this sample (it closed the search).
    pub acquired: bool,
    /// Whether a search is open after this sample ([`RxFrontFixed::searching`]).
    pub searching: bool,
}

/// The LTF search of [`RxFrontFixed`] alone, driven at the correlator's output: the reference
/// of the RTL's `rx_search` on values the chain in front of it cannot produce (full-scale
/// correlator outputs, energies up to 2^(2K+3)). The same code as the front's steps 1, 3 and
/// 4, in the same order; the decision is not modelled, its result is an input.
#[derive(Debug, Clone)]
pub struct SearchAloneFixed {
    search: LtfSearch,
    latency: usize,
    n: usize,
    /// The decision in flight: the sample it is applied at, and whether it acquires.
    pending: Option<(usize, bool)>,
}

impl SearchAloneFixed {
    /// A search over `w` = GI − B energy positions whose decisions take `decision_latency`
    /// samples (at most [`MAX_DECISION_LATENCY`], as [`RxConfig::decision_latency`]).
    pub fn new(w: usize, decision_latency: usize) -> Self {
        Self {
            search: LtfSearch::new(w),
            latency: decision_latency.min(MAX_DECISION_LATENCY),
            n: 0,
            pending: None,
        }
    }

    /// The next sample: its detection event and the correlator's output of the window ending
    /// at it ([`SampleTrace::corr`]; ignored for the first [`PAIR_LEN`] − 1 samples, which have
    /// none). `acquire` is read only when a candidate is accepted at this sample: the result
    /// of its decision, applied `decision_latency` samples later.
    pub fn push(&mut self, event: bool, corr: IQ, acquire: bool) -> SearchStep {
        let n = self.n;
        self.n += 1;
        if event {
            self.search.event(n);
        }
        let mut out = SearchStep::default();
        if let Some(i) = n.checked_sub(PAIR_LEN - 1) {
            let (e, a) = self.search.position(i, corr, self.pending.is_none());
            out.energy = e;
            if a.is_some() {
                out.accepted = a;
                self.pending = Some((n + self.latency, acquire));
            }
        }
        if let Some((_, acq)) = self.pending.filter(|&(due, _)| due == n) {
            self.pending = None;
            if acq {
                self.search.close();
                out.acquired = true;
            }
        }
        out.searching = self.search.searching();
        out
    }
}

/// The fixed-point streaming receiver front; the float counterpart is
/// [`crate::rx_front::RxFront`] (same control flow, see its documentation). Detectors A and B
/// together (Q25, the founder 2026-12-21: in both profiles): the front's event is A's (the
/// threshold `theta_num/2^theta_shift`, the run, the rise) or B's (`theta_b_num`, run 1,
/// [`detector_b_trace_fixed`]), whichever comes; neither resets the other. Each has its own
/// search enable ([`RxFrontFixed::set_search`], [`RxFrontFixed::set_search_b`]), both on from
/// `new`. `RxConfig::detector` and `threshold` are not used (its sample rate, run length, DC
/// shift and back-off are). Does nothing (never acquires) when `fx` is not
/// [`FixedRxConfig::is_valid`].
#[derive(Debug, Clone)]
pub struct RxFrontFixed {
    cfg: RxConfig,
    fx: FixedRxConfig,
    /// [`FixedRxConfig::is_valid`] of `fx`, which does not change.
    valid: bool,
    w: usize,
    b: usize,
    n: usize,
    dc: Option<DcFixed>,
    det: DetFixed,
    /// The other chains' blockers, detector sums (Q26) and histories.
    others: Vec<OtherChain>,
    /// The chain whose samples the latch, the rotator and the decision read.
    master: usize,
    /// Each chain's samples in a row with a steady metric ([`FixedRxConfig::steady_out`]),
    /// saturating there; and its sums at this sample.
    steady: Vec<usize>,
    own: Vec<DetSums>,
    /// The chains with a steady tone that has been loud, a bit each; and those out of the search at
    /// the last sample: the same, or none if that is every chain.
    loud: u32,
    gone: u32,
    det_b: DetBFixed,
    count: usize,
    /// Detector A's search enable for the next samples (Q18; `rx_front.sv`'s `search_en`).
    det_search: bool,
    /// Detector B's search enable (Q25; `rx_front.sv`'s `search_b_en`).
    det_b_search: bool,
    /// Samples since the front's last event, saturating at [`EVENT_GAP`].
    since_event: usize,
    /// The rise is waived for samples before this one (`rx_front::RISE_WAIVER`).
    waive_until: usize,
    y: Ring<IQ>,
    z: CorrWindow,
    step: i64,
    phase: i64,
    taps: [IQ; LTF_SYMBOL_LEN],
    tap_energy: i128,
    cordic: Vec<i64>,
    nco: Vec<IQ>,
    search: LtfSearch,
    pending: Option<Pending<FixedAcquisition>>,
    trace: SampleTrace,
    /// The sample's trace is wanted: the correlator runs outside a search too.
    traced: bool,
}

/// Whether a candidate's sums confirm a long training field: there is energy, and both
/// conf/(E_L·rx) ≥ 1/2 and coh/(2·E_L·rx) ≥ 1/4 of the float rules, i.e. 2·x ≥ E_L·rx for
/// each (`tap_energy` is E_L, the taps' energy).
pub(crate) fn confirmed(sums: &DecisionSums, tap_energy: i128) -> bool {
    let rhs = tap_energy * sums.energy;
    sums.energy > 0 && 2 * sums.confirmation >= rhs && 2 * sums.coherence >= rhs
}

/// An angle (2π/2^A) as a P-bit phase per sample of a lag-`lag` correlation, rounded.
pub(crate) fn phase_per_sample(angle: i64, lag: u32, fx: &FixedRxConfig) -> i64 {
    let up = fx.nco_phase_bits - fx.angle_bits;
    let v = i128::from(angle) << up;
    let s = lag.trailing_zeros();
    ((v + (1i128 << (s - 1))) >> s) as i64
}

/// The intermediate values of one sample of [`RxFrontFixed`] (what the RTL gates compare).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SampleTrace {
    /// DC blocker output, [`Y_BITS`] bits.
    pub y: IQ,
    /// NCO phase that rotated this sample, P bits (units 2π/2^P), in [0, 2^P).
    pub phase: i64,
    /// NCO step in effect at this sample (after this sample's latch, if any): the next
    /// sample's phase is (phase + step) mod 2^P.
    pub step: i64,
    /// NCO-rotated sample entering the LTF correlator, Z bits.
    pub z: IQ,
    /// LTF search correlator output (K bits) of the window ending at this sample; `None` before
    /// the first full window.
    pub corr: Option<IQ>,
    /// Whether detector A's run counter produced an event at this sample (step 1).
    pub event: bool,
    /// The search's energy metric completed at this sample: the sum of GI − B squared
    /// correlator outputs from position n + 1 − [`PAIR_LEN`] − (GI − B) on. `None` before
    /// the first one, and after a sample pushed untraced outside a search (which makes no
    /// correlator output) until GI − B outputs have been made again.
    pub energy: Option<i128>,
    /// The candidate accepted at this sample, whose decision is applied
    /// `decision_latency` samples later.
    pub accepted: Option<Accepted>,
    /// The first long symbol's start T1 that the decision of that candidate placed on the
    /// grid (the latest position within GI − B of the maximum keeping 7/8 of its energy);
    /// `None` without an acceptance.
    pub t1: Option<usize>,
    /// The sums of that candidate's decision, as far as the decision got.
    pub sums: Option<DecisionSums>,
}

/// The sums a decision is taken from (what the RTL of the decision engine is compared on,
/// besides the acquisition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecisionSums {
    /// The final coarse sum: 96 lag-16 products of the history narrowed to E bits.
    pub coarse: IQ,
    /// Σ |c1(o)|² + |c2(o)|² over the GI − B offsets, c1 and c2 the correlations of the
    /// rotated history with the long symbol at T1 + o and 64 later.
    pub confirmation: i128,
    /// Σ |c1(o) + c2(o)|².
    pub coherence: i128,
    /// The energy of the 128 rotated samples from T1 on.
    pub energy: i128,
    /// The fine sum (88 lag-64 products), of a confirmed candidate.
    pub fine: Option<IQ>,
}

/// What the search hands the decision when it accepts a candidate (the inputs of the
/// decision besides the memories; `rx_decision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted {
    /// Position of the running maximum of the energy metric.
    pub imax: usize,
    /// That maximum.
    pub emax: i128,
    /// The search's deadline at the acceptance: positions at or beyond it are not taken.
    pub deadline: usize,
    /// The detection that opened the search.
    pub opened_by: usize,
}

impl RxFrontFixed {
    /// A receiver in the idle state.
    pub fn new(cfg: RxConfig, fx: FixedRxConfig) -> Self {
        let b = backoff_samples(&cfg);
        let w = GI_LEN.saturating_sub(b);
        let taps = ltf_taps(&fx);
        Self {
            dc: dc_fixed(&cfg, &fx),
            det: DetFixed::new(),
            others: vec![
                OtherChain {
                    dc: dc_fixed(&cfg, &fx),
                    det: DetFixed::new(),
                    y: Ring::new(HISTORY, (0, 0)),
                };
                fx.front_chains().clamp(1, 8) - 1
            ],
            master: 0,
            steady: vec![0; fx.front_chains().clamp(1, 8)],
            own: Vec::with_capacity(8),
            loud: 0,
            gone: 0,
            det_b: DetBFixed::new(),
            cfg,
            fx,
            valid: fx.is_valid(),
            w,
            b,
            n: 0,
            count: 0,
            det_search: true,
            det_b_search: true,
            since_event: EVENT_GAP,
            waive_until: 0,
            y: Ring::new(HISTORY, (0, 0)),
            z: CorrWindow::new(&fx, &taps),
            step: 0,
            phase: 0,
            tap_energy: taps.iter().map(|t| iabs2(*t)).sum(),
            taps,
            cordic: cordic_table(&fx),
            nco: nco_table(&fx),
            search: LtfSearch::new(w),
            pending: None,
            trace: SampleTrace::default(),
            traced: false,
        }
    }

    /// Whether an LTF search is open.
    pub fn searching(&self) -> bool {
        self.search.searching()
    }

    /// The master's history.
    fn history(&self) -> &Ring<IQ> {
        match self.master.checked_sub(1).and_then(|i| self.others.get(i)) {
            Some(o) => &o.y,
            None => &self.y,
        }
    }

    /// Σ_{k<len} v(start+k)·v*(start+k+lag) over the history narrowed to `bits`.
    fn lag_sum(&self, start: usize, len: usize, lag: usize, bits: u32) -> IQ {
        let v = |k: usize| narrow_iq(self.history().get(k), Y_BITS, bits);
        (start..start + len).fold((0, 0), |a, k| iadd(a, imul(v(k), iconj(v(k + lag)))))
    }

    /// See [`phase_per_sample`].
    fn per_sample(&self, angle: i64, lag: u32) -> i64 {
        phase_per_sample(angle, lag, &self.fx)
    }

    /// Sets detector A's search enable for the samples pushed from now on (Q18, the founder
    /// 2026-12-20; `rx_front.sv`'s `search_en`, which comes with each sample): a sample pushed
    /// with it off does not count for the run, as one that does not fire. On from `new`, kept
    /// across acquisitions. θ is the configuration's
    /// (`FixedRxConfig::theta_num`, the RTL's `theta`).
    pub fn set_search(&mut self, on: bool) {
        self.det_search = on;
    }

    /// Sets detector B's search enable for the samples pushed from now on (Q25, the founder
    /// 2026-12-21; `rx_front.sv`'s `search_b_en`, with each sample): with it off B makes no
    /// event. On from `new`, kept across acquisitions. θ_B is the configuration's
    /// (`FixedRxConfig::theta_b_num`, the RTL's `theta_b`).
    pub fn set_search_b(&mut self, on: bool) {
        self.det_b_search = on;
    }

    /// Processes the next ADC sample; returns the acquisition decided at it, if any.
    pub fn push(&mut self, x: (i16, i16)) -> Option<FixedAcquisition> {
        self.push_link(x, &[])
    }

    /// [`RxFrontFixed::push`] over a link: `rest` holds the other chains' samples, chain 1
    /// first. The first `search_chains` − 1 of them ([`FixedRxConfig::search_chains`]) add
    /// their detector sums to chain 0's, and the master is chosen from the first `master_chains`;
    /// the rest are not read. With fewer than either needs nothing is done, as for an invalid configuration: θ of several chains on one is far over the
    /// false-alarm budget.
    pub fn push_link(&mut self, x: (i16, i16), rest: &[(i16, i16)]) -> Option<FixedAcquisition> {
        if self.traced {
            self.trace = SampleTrace::default();
        }
        if rest.len() < self.others.len() {
            return None;
        }
        self.step_sample(x, rest)
    }

    /// [`RxFrontFixed::push_link`] with the sample's intermediate values: `y` is chain 0's,
    /// `event` the summed search's, everything after the event the master's.
    pub fn push_link_traced(
        &mut self,
        x: (i16, i16),
        rest: &[(i16, i16)],
    ) -> (Option<FixedAcquisition>, SampleTrace) {
        self.traced = true;
        let acq = self.push_link(x, rest);
        self.traced = false;
        (acq, self.trace)
    }

    /// [`RxFrontFixed::push`], also returning the intermediate values of this sample (the
    /// internal signals the RTL gates compare, `rvec`).
    pub fn push_traced(&mut self, x: (i16, i16)) -> (Option<FixedAcquisition>, SampleTrace) {
        self.push_link_traced(x, &[])
    }

    fn step_sample(&mut self, x: (i16, i16), rest: &[(i16, i16)]) -> Option<FixedAcquisition> {
        let fx = self.fx;
        if !self.valid {
            return None;
        }
        let n = self.n;
        self.n += 1;
        let yv = dc_out(&mut self.dc, (i64::from(x.0), i64::from(x.1)));
        self.y.put(n, yv);

        // 1. Detector, run counter, search control, provisional latch.
        let mut event = false;
        // The rise is waived for the search window an event opens, until an acquisition
        // (`rx_front::RISE_WAIVER`, `rx_front::RxFront::push`).
        let waived = n < self.waive_until;
        let xd = narrow_iq(yv, Y_BITS, fx.det_bits);
        self.own.clear();
        self.own.push(self.det.push(xd));
        for (o, v) in self.others.iter_mut().zip(rest) {
            let y = dc_out(&mut o.dc, (i64::from(v.0), i64::from(v.1)));
            o.y.put(n, y);
            self.own.push(o.det.push(narrow_iq(y, Y_BITS, fx.det_bits)));
        }
        let gone = self.leavers();
        let out = |i: usize| gone >> i & 1 == 1;
        // The loudest reference of the chains that search ([`FixedRxConfig::level_shift`]).
        let searching = self.own.iter().take(fx.search_chains.max(1)).enumerate();
        let loudest = searching
            .filter(|&(i, _)| !out(i))
            .map(|(_, own)| own.long)
            .max()
            .unwrap_or(0);
        let mut sums: Option<DetSums> = None;
        let mut strongest: Option<(usize, DetSums)> = None;
        for (i, own) in self.own.iter().enumerate().filter(|&(i, _)| !out(i)) {
            if i < fx.search_chains.max(1) {
                // Not a chain as clean as a tone at this sample: lifted, one with a tenth of the
                // power fires by itself. A packet that needs the lift is under it with 6 dB more
                // noise on the other chain; with 12 dB this takes a part of the gain back.
                let tone = own.steady();
                let own = own.levelled(loudest, if tone { 0 } else { fx.level_shift });
                match &mut sums {
                    Some(s) => s.add(&own),
                    None => sums = Some(own),
                }
            }
            if i < fx.master_chains.max(1)
                && strongest.is_none_or(|s| own.better(&s.1, fx.master_by))
            {
                strongest = Some((i, *own));
            }
        }
        let sums = sums.unwrap_or_default();
        // Fewer chains than θ and ρ are for: one chain's.
        let alone = FixedRxConfig {
            theta_num: fx.theta_num_out,
            rho_num: fx.rho_num_out,
            ..fx
        };
        let det_fx = if (0..fx.search_chains).any(out) {
            alone
        } else {
            fx
        };
        let event_b = self.det_b.push(xd, &fx) && self.det_b_search;
        if self.det_search && sums.fire(&det_fx) && (sums.rise(&det_fx) || waived) {
            self.count += 1;
            if self.count >= self.cfg.run.max(1) {
                self.count = 0;
                event = true;
            }
        } else {
            self.count = 0;
        }
        // A's own event opens its rise waiver (det_a's, inside the block); B's does not.
        if event && (sums.rise(&det_fx) || !fx.waiver_needs_rise) {
            self.waive_until = n + RISE_WAIVER;
        }
        event = (event || event_b) && self.since_event >= EVENT_GAP;
        self.since_event = if event {
            1
        } else {
            (self.since_event + 1).min(EVENT_GAP)
        };
        if event {
            let before = self.master;
            // The master stays while the search has a candidate or a decision is under way:
            // both rest on its samples.
            // By `MetricRisen` it stays too where no chain has risen: late in the short symbols
            // the reference window is full of the packet itself.
            let known = strongest.filter(|s| fx.master_by != MasterBy::MetricRisen || s.1.risen());
            if let Some((i, _)) = known {
                if self.pending.is_none() && !self.search.has_candidate() {
                    self.master = i;
                }
            }
            self.search.event(n);
            if let Some(k0) = (n + 1).checked_sub(LATCH_LAG + STF_PERIOD + COARSE_LEN) {
                let c = self.lag_sum(k0, COARSE_LEN, STF_PERIOD, fx.det_bits);
                // The correction step is +∠/16 per sample (rx_front: step = −2π·cfo/fs).
                let angle = cordic_with(c.0, c.1, &fx, &self.cordic);
                self.step = self.per_sample(angle, STF_PERIOD as u32);
            }
            if fx.master_rebuild && self.master != before {
                for k in n.saturating_sub(PAIR_LEN - 1)..n {
                    let back = self.phase - self.step * (n - k) as i64;
                    let phase = back.rem_euclid(1i64 << fx.nco_phase_bits);
                    let zv = nco_mix_with(self.history().get(k), phase, &fx, &self.nco);
                    self.z.put(k, zv);
                }
            }
        }

        // 2. NCO: z = y·e^(jφ), rounded to Z bits.
        let zv = nco_mix_with(self.history().get(n), self.phase, &fx, &self.nco);
        self.z.put(n, zv);
        if self.traced {
            self.trace = SampleTrace {
                y: yv,
                phase: self.phase,
                step: self.step,
                z: zv,
                corr: None,
                event,
                energy: None,
                accepted: None,
                t1: None,
                sums: None,
            };
        }
        self.phase = (self.phase + self.step).rem_euclid(1i64 << fx.nco_phase_bits);

        // 3. LTF search; 4. the result of an accepted candidate, `decision_latency` later.
        self.search_step(n);
        self.apply_pending(n)
    }

    /// The chains out of the search at this sample, a bit each
    /// ([`FixedRxConfig::steady_out`]), from their sums in `own`. The search that rests on a
    /// master ends when that chain leaves.
    fn leavers(&mut self) -> u32 {
        let most = self.fx.steady_out;
        if most == 0 {
            return 0;
        }
        for (run, own) in self.steady.iter_mut().zip(&self.own) {
            *run = if own.steady() {
                (*run + 1).min(most)
            } else {
                0
            };
        }
        let chains = || self.steady.iter().zip(&self.own);
        // Up to eight chains' sums, each under 2^32.
        let rest: i64 = chains().filter(|c| *c.0 < most).map(|c| c.1.p1).sum();
        let mut gone = 0u32;
        for (i, (run, own)) in chains().enumerate() {
            // Only a chain loud beside those that are not steady: a quieter tone is no worse to
            // the master among the risen than leaving is. Once loud it stays so, though a packet
            // on the others makes its share small.
            let loud = STEADY_SHARE * own.p1 >= rest + own.p1 || self.loud >> i & 1 == 1;
            gone |= u32::from(*run == most && loud) << i;
        }
        self.loud = gone;
        if gone.count_ones() as usize == self.own.len() {
            gone = 0;
        }
        // The edge of the set that is out, not of the chain's own count: that one is over while
        // every chain is steady, before another's packet brings that chain back.
        // The run and the waiver end as after an acquisition; no frame was seen to hang on these
        // two.
        if gone & !self.gone & (1 << self.master) != 0 {
            self.search.close();
            self.pending = None;
            self.count = 0;
            self.waive_until = 0;
        }
        self.gone = gone;
        gone
    }

    /// See [`crate::rx_front::RxFront`]: the same pending decision, bit for bit.
    fn apply_pending(&mut self, n: usize) -> Option<FixedAcquisition> {
        let p = self.pending.filter(|p| p.due == n)?;
        self.pending = None;
        let mut a = p.result?;
        a.decided_at = n;
        self.search.close();
        self.count = 0;
        self.waive_until = 0;
        Some(a)
    }

    fn search_step(&mut self, n: usize) -> Option<()> {
        let fx = self.fx;
        let i = n.checked_sub(PAIR_LEN - 1)?;
        // Outside a search nothing reads the correlator (ADR 0008; `ltf_corr.sv`'s `in_en`):
        // the first position a search reads is of samples after the event that opened it, so
        // every output it sums is made while it is open.
        if !self.traced && !self.search.searching() {
            return None;
        }
        let cq = self.z.corr(n, &fx);
        self.trace.corr = Some(cq);
        let (e, accepted) = self.search.position(i, cq, self.pending.is_none());
        self.trace.energy = e;
        if let Some(a) = accepted {
            self.trace.accepted = Some(a);
            let (mut t1, mut sums) = (None, None);
            let result = self.decide(&a, n, &mut t1, &mut sums);
            self.trace.t1 = t1;
            self.trace.sums = sums;
            self.pending = Some(Pending {
                due: n + self.cfg.decision_latency.min(MAX_DECISION_LATENCY),
                result,
            });
        }
        None
    }

    /// The decision on the candidate at `imax`; `t1` and `sums` are left with the grid's
    /// position and the sums it got to.
    fn decide(
        &self,
        s: &Accepted,
        n: usize,
        t1: &mut Option<usize>,
        sums: &mut Option<DecisionSums>,
    ) -> Option<FixedAcquisition> {
        let fx = self.fx;
        let w = self.w;
        let imax = s.imax;
        let energy = &self.search.energy;
        let emax = energy.get(imax);
        // Latest start within GI − B of the maximum keeping 7/8 of its energy.
        let grid: Vec<i128> = (imax..=imax + w)
            .take_while(|&p| p < s.deadline)
            .map(|p| energy.get(p))
            .collect();
        let sym = imax + latest_start(emax, &grid)?;
        *t1 = Some(sym);

        // Final coarse CFO over the STF located from the timing.
        let kc = sym.checked_sub(COARSE_END_BEFORE_T1 + COARSE_LEN)?;
        if kc + HISTORY <= n {
            return None;
        }
        let cc = self.lag_sum(kc, COARSE_LEN, STF_PERIOD, fx.est_bits);
        let angle_c = cordic_with(cc.0, cc.1, &fx, &self.cordic);

        // Confirmation on the history rotated by the final coarse angle (+∠/16 per sample).
        let step = self.per_sample(angle_c, STF_PERIOD as u32);
        let rot: Vec<IQ> = (0..PAIR_LEN + w)
            .map(|m| {
                let ph = (step as i128 * m as i128).rem_euclid(1i128 << fx.nco_phase_bits) as i64;
                nco_mix_with(self.history().get(sym + m), ph, &fx, &self.nco)
            })
            .collect();
        let xc = |o: usize| {
            (0..LTF_SYMBOL_LEN).fold((0, 0), |a, k| {
                iadd(a, imul(rot[o + k], iconj(self.taps[k])))
            })
        };
        let (conf, coh) = (0..w).fold((0i128, 0i128), |(nc, ch), o| {
            let (a, b) = (xc(o), xc(o + LTF_SYMBOL_LEN));
            (nc + iabs2(a) + iabs2(b), ch + iabs2(iadd(a, b)))
        });
        let rx_energy: i128 = rot[..PAIR_LEN].iter().map(|v| iabs2(*v)).sum();
        let mut got = DecisionSums {
            coarse: cc,
            confirmation: conf,
            coherence: coh,
            energy: rx_energy,
            fine: None,
        };
        *sums = Some(got);
        if !confirmed(&got, self.tap_energy) {
            return None;
        }

        // Fine CFO, lag 64, resolved against the coarse one.
        let fine_start = (sym + FINE_GUARD).checked_sub(GI2_LEN)?;
        let cf = self.lag_sum(fine_start, FINE_LEN, LTF_SYMBOL_LEN, fx.est_bits);
        got.fine = Some(cf);
        *sums = Some(got);
        let coarse = -self.per_sample(angle_c, STF_PERIOD as u32);
        let raw = -self.per_sample(
            cordic_with(cf.0, cf.1, &fx, &self.cordic),
            LTF_SYMBOL_LEN as u32,
        );
        let span = 1i64 << (fx.nco_phase_bits - 6);
        let half = span >> 1;
        let d = (raw - coarse + half).rem_euclid(span) - half;
        let fine = coarse + d;
        // The CFO handed on: coarse + (64 − w)/64 of the resolved residual, rounded. With
        // w = 0 (ADR 0007) this is `fine` exactly and the hardware needs no multiplier; w = 15
        // is the AWGN optimum (49/64 for 0.771).
        let cfo = coarse + (((64 - fx.coarse_weight_64) * d + 32) >> 6);

        Some(FixedAcquisition {
            decided_at: n,
            detected_at: s.opened_by,
            ltf_start: sym - GI2_LEN,
            fft_start: sym.checked_sub(self.b)?,
            cfo_phase: cfo,
            coarse_phase: coarse,
            fine_phase: fine,
        })
    }
}

/// The first acquisition of the fixed-point receiver in the stream.
pub fn acquire_fixed(
    x: &[(i16, i16)],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
) -> Option<FixedAcquisition> {
    let mut rx = RxFrontFixed::new(cfg.clone(), *fx);
    x.iter().find_map(|&s| rx.push(s))
}

/// Every acquisition of the fixed-point receiver in the stream.
pub fn acquisitions_fixed(
    x: &[(i16, i16)],
    cfg: &RxConfig,
    fx: &FixedRxConfig,
) -> Vec<FixedAcquisition> {
    let mut rx = RxFrontFixed::new(cfg.clone(), *fx);
    x.iter().filter_map(|&s| rx.push(s)).collect()
}

/// Depth of the second history, of the ADC's own samples (ADR 0008, decision 1): as deep as
/// the history the decision reads ([`HISTORY`]). The decision refuses a candidate whose
/// short training field has left that history, which keeps T1's window in this one when
/// the acquisition is declared (274 to 277 samples after the window began in the gate's
/// scenes). The first beat must follow while it is still there: a `start_delay` beyond
/// some 230 periods always loses the stream.
pub const ADC_HISTORY: usize = HISTORY;
/// Samples the stream runs on after the hold's end, the frame's nominal last sample: the
/// decoder's timing tracker moves its windows with the transmitter's clock, four samples
/// late at the end of the longest PPDU from a clock 40 ppm slow (the frame is 4.4 samples
/// longer). The default back-off of four samples just holds that window; a smaller one does
/// not.
pub const HANDOFF_TAIL: usize = 8;
/// Data symbols of the longest PPDU, 4095 octets at 6 Mb/s (IEEE 802.11-2020 §17.3.5.4,
/// Table 17-4: 16 + 8·4095 + 6 bits in symbols of 24): the watchdog of the hold and of the
/// stream, 5.47 ms after T1.
pub const MAX_DATA_SYMBOLS: usize = 1366;
/// Samples from the FFT window of T1 to the end of SIGNAL's window.
const SIGNAL_END: usize = PAIR_LEN + GI_LEN + LTF_SYMBOL_LEN;
/// Samples of one data symbol.
const SYMBOL: usize = GI_LEN + LTF_SYMBOL_LEN;

/// The pace of the replay (ADR 0008, decision 3) and the release of the hold (decision 2 as
/// amended 2026-11-22). No number here changes a sample of the stream: the pace decides
/// when a slow reader loses it, the release when the hold stops keeping the gain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandoffConfig {
    /// Beats the stream can hand on in one sample period: the clocks per sample (8 at
    /// 160 MHz and 20 MS/s).
    pub rate: usize,
    /// Sample periods from the declaration to the first beat: the DC estimate's 128 reads,
    /// multiplication and division (≈ 160 clocks, 20 periods).
    pub start_delay: usize,
    /// The ADC samples the release looks back over, the newest included. A number above 64
    /// is 64; 0 sees no sample.
    pub clip_window: usize,
    /// The hold, while it is not patient, is given up when this many samples of the window
    /// sit on a rail of the ADC
    /// (I or Q at or beyond −[`ADC_FULL_SCALE`] or [`ADC_FULL_SCALE`] − 1). 0, or a count
    /// above the window: never.
    pub clip_count: usize,
    /// The window and the count of the release while the hold is patient
    /// ([`SignalVerdict::patient`]); as `clip_window` and `clip_count`.
    pub patient_window: usize,
    /// See [`HandoffConfig::patient_window`].
    pub patient_count: usize,
    /// The fewest agreeing coded bits of SIGNAL ([`SignalCheck::agree`]) at which a slow
    /// rate makes the hold patient ([`SignalVerdict::of`]).
    pub patient_agree: usize,
}

/// The decoder's verdict on a SIGNAL that decoded, as the front needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalVerdict {
    /// The frame's number of data symbols.
    pub data_symbols: usize,
    /// The frame is one that survives a few clipped samples under a still gain, and its
    /// SIGNAL is believed: the hold is given up by the patient rule from now on.
    pub patient: bool,
}

impl SignalVerdict {
    /// The verdict for a decoded SIGNAL and its check: patient at 6, 9 and 12 Mb/s (BPSK
    /// and QPSK at rate 1/2 and BPSK at 3/4) when at least `patient_agree` of the 48 coded
    /// bits agree.
    pub fn of(signal: Signal, check: SignalCheck, pace: &HandoffConfig) -> Self {
        Self {
            // A decoded length is at most 4095; a larger one is the watchdog's.
            data_symbols: data_symbols(signal.rate, signal.length.min(MAX_PSDU_LEN))
                .min(MAX_DATA_SYMBOLS),
            patient: matches!(signal.rate, Rate::R6 | Rate::R9 | Rate::R12)
                && check.agree >= pace.patient_agree,
        }
    }
}

impl Default for HandoffConfig {
    fn default() -> Self {
        Self {
            rate: 8,
            start_delay: 20,
            clip_window: 4,
            clip_count: 2,
            patient_window: 32,
            patient_count: 24,
            patient_agree: 40,
        }
    }
}

/// How a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffEnd {
    /// The end mark: the packet's last sample (by the decoder's verdict, or the watchdog's
    /// longest PPDU) has been handed on.
    Packet,
    /// The end mark after the decoder said SIGNAL did not decode.
    Stopped,
    /// The abort mark: the front declared a new acquisition; that packet's stream follows.
    Acquisition,
    /// The abort mark: the reader fell a whole history behind and the next sample is gone.
    Overrun,
}

/// What a stream's first beat carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandoffStart {
    /// The acquisition's CFO word ([`FixedAcquisition::cfo_phase`]).
    pub cfo_phase: i64,
    /// The packet's tag: a counter of the packets opened, modulo 256. The decoder gives it
    /// back with its verdict ([`RxHandoffFixed::signal`]), so that a verdict on a packet
    /// that a new acquisition has replaced meanwhile is not taken for the new one.
    pub packet: u8,
}

/// One beat of the hand-off's stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffBeat {
    /// A sample of [`handoff_fixed`]'s stream, [`Y_BITS`] wide; `first` is set on the first
    /// sample of T1's FFT window, which is rotated by the phase zero.
    Sample {
        /// The sample.
        z: IQ,
        /// The packet's CFO word and tag, on a stream's first sample only.
        first: Option<HandoffStart>,
    },
    /// The end or abort mark; a beat of its own.
    End(HandoffEnd),
}

/// What one sample period of [`RxHandoffFixed`] gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HandoffStep {
    /// The acquisition declared at this sample, as [`RxFrontFixed::push`] returns it.
    pub acquired: Option<FixedAcquisition>,
    /// The hold on the gain control after this sample.
    pub hold: bool,
    /// The beats handed on in this period, in order.
    pub beats: Vec<HandoffBeat>,
}

/// One beat of [`RxHandoffFixed::push_link`]: a [`HandoffBeat`] with a sample per chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffLinkBeat {
    /// Chain c's sample in `z[c]`, each [`handoff_fixed`] of its own ADC's stream from the
    /// master's T1 window with the master's CFO word (chain 0's at `master_chains` = 1); `first` as [`HandoffBeat::Sample`]'s.
    Sample {
        /// The samples, chain 0 first.
        z: Vec<IQ>,
        /// The packet's CFO word and tag, on a stream's first sample only.
        first: Option<HandoffStart>,
    },
    /// The end or abort mark; a beat of its own.
    End(HandoffEnd),
}

/// What [`RxHandoffFixed`] hands on, before it is a beat of one chain or of all.
enum Out {
    Sample {
        chain: usize,
        z: IQ,
        first: Option<HandoffStart>,
    },
    End(HandoffEnd),
}

/// What one sample period of [`RxHandoffFixed::push_link`] gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HandoffLinkStep {
    /// Chain 0's acquisition declared at this sample.
    pub acquired: Option<FixedAcquisition>,
    /// The hold on the gain control after this sample.
    pub hold: bool,
    /// The beats handed on in this period, in order.
    pub beats: Vec<HandoffLinkBeat>,
}

/// A declared packet whose samples are being handed on.
#[derive(Debug, Clone, Copy)]
struct Replay {
    packet: u8,
    fft_start: usize,
    cfo_phase: i64,
    dc: IQ,
    /// The period of the first beat.
    open_at: usize,
    /// The next sample to hand on, and the phase it is rotated by.
    read: usize,
    phase: i64,
    /// The sample at which the hold is down, and one past the stream's last.
    hold_end: usize,
    last: usize,
    /// Whether the decoder has given its verdict.
    verdict: bool,
}

/// The integer front with ADR 0008's hand-off: [`RxFrontFixed`], the second history of the
/// ADC's samples, the replay and the hold on the gain control (decisions 1 to 3).
///
/// An acquisition raises the hold and opens a stream: the offset of
/// [`ltf_dc_offset_fixed`] is taken from the two long symbols in the history, and from
/// `start_delay` periods on the samples from T1's FFT window are read back, the offset
/// subtracted and the CFO word turned out, at up to `rate` beats a period until the reader is
/// at the antenna and one a period from then on. The samples are [`handoff_fixed`] of the
/// ADC's stream from T1's window, whatever the pace.
///
/// The hold lasts to the frame's last sample: [`RxHandoffFixed::signal`] tells it the
/// length; without it the watchdog ends it at the longest PPDU. The stream runs
/// [`HANDOFF_TAIL`] samples further and closes with an end mark. A new acquisition while a
/// packet is open ends it with an abort mark and opens its own (the hold stays up, unless
/// the release takes it in the same period); a reader
/// that falls [`ADC_HISTORY`] samples behind loses the stream and the hold. The hold is
/// also given up, and the stream left as it is, when `clip_count` of the last `clip_window`
/// ADC samples sit on a rail: the gain it keeps is not the gain of what is arriving (a
/// declaration on a burst that has ended, a stronger packet over the one being read). Only a
/// new acquisition raises it again. Once the decoder's verdict says the frame is one that
/// survives a few clipped samples ([`SignalVerdict::patient`]) the rule is
/// `patient_count` of `patient_window` instead, so that a short burst does not move the
/// gain under the frame; a verdict that does not say so puts the first rule back. A new
/// acquisition under a hold that is up and patient stays patient until its own verdict: the
/// gain has not moved, and going back to the quick rule in the middle of what is arriving
/// would release there. Every packet
/// opened ends in one mark, also one whose first sample was never taken; a mark that finds
/// the one before it still waiting for the reader is not sent. A new acquisition and an
/// overrun in the same period give the acquisition's mark. A packet whose last sample was
/// taken ends as a packet whatever comes before its mark is taken.
///
/// The front searches on while a packet is read; what it should search for then is not
/// decided (ADR 0008, decision 1). The schedule in clocks is [`crate::rx_handoff`].
#[derive(Debug, Clone)]
pub struct RxHandoffFixed {
    front: RxFrontFixed,
    pace: HandoffConfig,
    x: Ring<(i16, i16)>,
    /// The histories of chains 1 … N − 1 (R0-17: chain 0 the master).
    others: Vec<Ring<(i16, i16)>>,
    /// Their offsets for the open packet, from their own long symbols at chain 0's T1.
    others_dc: Vec<IQ>,
    replay: Option<Replay>,
    hold: bool,
    /// Whether the hold is given up by the patient rule. It means something only while
    /// the hold is up: every raising of the hold sets it, and nothing reads it otherwise.
    patient: bool,
    /// Which of the last 64 ADC samples sat on a rail, the newest in bit 0.
    rails: u64,
    mark: Option<HandoffEnd>,
    opened: u8,
}

impl RxHandoffFixed {
    /// A receiver in the idle state.
    pub fn new(cfg: RxConfig, fx: FixedRxConfig, pace: HandoffConfig) -> Self {
        Self {
            front: RxFrontFixed::new(cfg, fx),
            pace,
            x: Ring::new(ADC_HISTORY, (0, 0)),
            others: Vec::new(),
            others_dc: Vec::new(),
            replay: None,
            hold: false,
            patient: false,
            rails: 0,
            mark: None,
            opened: 0,
        }
    }

    /// A receiver over `chains` chains (at least 1) in the idle state: the front's master (chain 0,
    /// or see [`FixedRxConfig::master_chains`]) places every chain's window and turns out its CFO; each chain keeps its own history and its
    /// own packet's offset (the G0 of 2026-12-18, `docs/gates/rx_front.md`).
    pub fn new_link(cfg: RxConfig, fx: FixedRxConfig, pace: HandoffConfig, chains: usize) -> Self {
        let n = chains.max(1) - 1;
        Self {
            others: (0..n).map(|_| Ring::new(ADC_HISTORY, (0, 0))).collect(),
            others_dc: vec![(0, 0); n],
            ..Self::new(cfg, fx, pace)
        }
    }

    /// Processes the next ADC sample of every chain, chain 0 first (as many as
    /// [`RxHandoffFixed::new_link`] was given; otherwise nothing is done). The control —
    /// acquisitions, the hold, the rail check, the marks and the pace — is chain 0's, but for the
    /// search's sums over the first `search_chains` and the acquisition's master.
    pub fn push_link(&mut self, x: &[(i16, i16)], room: usize) -> HandoffLinkStep {
        let Some((&x0, rest)) = x.split_first() else {
            return HandoffLinkStep::default();
        };
        if rest.len() != self.others.len() {
            return HandoffLinkStep::default();
        }
        let mut beats = Vec::new();
        let (acquired, hold) = self.step(x0, rest, room, |out| match out {
            Out::Sample { chain: 0, z, first } => {
                let mut all = Vec::with_capacity(x.len());
                all.push(z);
                beats.push(HandoffLinkBeat::Sample { z: all, first });
            }
            Out::Sample { z, .. } => {
                if let Some(HandoffLinkBeat::Sample { z: all, .. }) = beats.last_mut() {
                    all.push(z);
                }
            }
            Out::End(e) => beats.push(HandoffLinkBeat::End(e)),
        });
        HandoffLinkStep {
            acquired,
            hold,
            beats,
        }
    }

    /// The hold on the gain control as it stands.
    pub fn hold(&self) -> bool {
        self.hold
    }

    /// The decoder's verdict on SIGNAL of the packet tagged `packet` (the tag of its first
    /// beat): its number of data symbols and whether the hold is patient from now on, or
    /// `None` when it did not decode. The first
    /// verdict for a packet counts; one for a packet that is not the open one is ignored.
    /// The hold covers the samples to the back-off after the last symbol's window: it is
    /// down at once if the first sample after them has been pushed, or SIGNAL failed.
    pub fn signal(&mut self, packet: u8, verdict: Option<SignalVerdict>) {
        let Some(r) = self
            .replay
            .as_mut()
            .filter(|r| r.packet == packet && !r.verdict)
        else {
            return;
        };
        match verdict {
            Some(SignalVerdict {
                data_symbols: symbols,
                patient,
            }) => {
                r.verdict = true;
                self.patient = patient;
                r.hold_end = packet_end(r.fft_start, symbols, self.front.b);
                r.last = r.hold_end.saturating_add(HANDOFF_TAIL);
                // As in `push`: the hold is down with sample `hold_end`, not before it.
                if self.front.n > r.hold_end {
                    self.hold = false;
                }
            }
            None => self.close(HandoffEnd::Stopped),
        }
    }

    /// Ends the open packet with `mark` and drops the hold.
    fn close(&mut self, mark: HandoffEnd) {
        self.replay = None;
        self.hold = false;
        self.mark.get_or_insert(mark);
    }

    /// Processes the next ADC sample; the reader takes at most `room` beats in its period.
    pub fn push(&mut self, x: (i16, i16), room: usize) -> HandoffStep {
        let mut beats = Vec::new();
        let (acquired, hold) = self.push_into(x, room, &mut beats);
        HandoffStep {
            acquired,
            hold,
            beats,
        }
    }

    /// [`RxHandoffFixed::push`] with the period's beats added to `beats`, so that a caller in a
    /// hurry can use one buffer for the whole stream; returns the acquisition and the hold.
    pub fn push_into(
        &mut self,
        x: (i16, i16),
        room: usize,
        beats: &mut Vec<HandoffBeat>,
    ) -> (Option<FixedAcquisition>, bool) {
        // A receiver made by `new_link` with more chains takes their samples as zeros.
        let rest = vec![(0, 0); self.others.len()];
        self.step(x, &rest, room, |out| match out {
            Out::Sample { chain: 0, z, first } => beats.push(HandoffBeat::Sample { z, first }),
            Out::Sample { .. } => {}
            Out::End(e) => beats.push(HandoffBeat::End(e)),
        })
    }

    /// One sample period: chain 0's sample `x` and the others' `rest` (as many as `others`).
    /// What is handed on goes to `emit`, a beat's chains in order; returns the acquisition and
    /// the hold.
    fn step(
        &mut self,
        x: (i16, i16),
        rest: &[(i16, i16)],
        room: usize,
        mut emit: impl FnMut(Out),
    ) -> (Option<FixedAcquisition>, bool) {
        let fx = self.front.fx;
        if !self.front.valid || rest.len() < self.front.others.len() {
            return (None, false);
        }
        let n = self.front.n;
        self.x.put(n, x);
        for (h, &v) in self.others.iter_mut().zip(rest) {
            h.put(n, v);
        }
        let acquired = self.front.push_link(x, rest);
        if self.replay.is_some_and(|r| n >= r.hold_end) {
            self.hold = false;
        }
        if let Some(a) = acquired {
            self.open(&a, n);
        }
        // The release (decision 2 as amended): an ADC that clips this much is not receiving
        // the packet the hold was raised for. The window runs whatever the hold is, so a
        // hold raised by this sample can be given up by it.
        let full = i32::from(x.0).min(i32::from(x.1)) <= -ADC_FULL_SCALE
            || i32::from(x.0).max(i32::from(x.1)) >= ADC_FULL_SCALE - 1;
        self.rails = self.rails << 1 | u64::from(full);
        let (window, count) = if self.patient {
            (self.pace.patient_window, self.pace.patient_count)
        } else {
            (self.pace.clip_window, self.pace.clip_count)
        };
        let window = match window {
            w if w >= 64 => u64::MAX,
            w => (1u64 << w) - 1,
        };
        let clipped = (self.rails & window).count_ones() as usize;
        if count > 0 && clipped >= count {
            self.hold = false;
        }
        // The oldest sample the history still holds is n + 1 − ADC_HISTORY.
        if self
            .replay
            .is_some_and(|r| r.read < r.last && r.read + ADC_HISTORY <= n)
        {
            self.close(HandoffEnd::Overrun);
        }

        let mut budget = room.min(self.pace.rate);
        if budget > 0 {
            if let Some(m) = self.mark.take() {
                emit(Out::End(m));
                budget -= 1;
            }
        }
        while budget > 0 {
            let Some(r) = self.replay.as_mut().filter(|r| n >= r.open_at) else {
                break;
            };
            if r.read >= r.last {
                // The hold went down HANDOFF_TAIL samples before the stream's last.
                emit(Out::End(HandoffEnd::Packet));
                self.replay = None;
                break;
            }
            if r.read > n {
                break;
            }
            let first = (r.read == r.fft_start).then_some(HandoffStart {
                cfo_phase: r.cfo_phase,
                packet: r.packet,
            });
            // Every chain is turned by chain 0's phase of this sample.
            let phase = r.phase;
            let v = remove_dc(self.x.get(r.read), r.dc);
            let nco = &self.front.nco;
            emit(Out::Sample {
                chain: 0,
                z: turn(v, &mut r.phase, r.cfo_phase, Y_BITS, &fx, nco),
                first,
            });
            for (i, (h, &dc)) in self.others.iter().zip(&self.others_dc).enumerate() {
                let mut p = phase;
                let v = remove_dc(h.get(r.read), dc);
                emit(Out::Sample {
                    chain: i + 1,
                    z: turn(v, &mut p, r.cfo_phase, Y_BITS, &fx, nco),
                    first,
                });
            }
            r.read += 1;
            budget -= 1;
        }
        (acquired, self.hold)
    }

    /// Opens the packet of an acquisition declared at sample `n`.
    fn open(&mut self, a: &FixedAcquisition, n: usize) {
        // A packet whose last sample has been taken ends as a packet, even if its end mark
        // was still waiting for the reader.
        // A declaration under a hold that is up and patient inherits the patience until its
        // own verdict: the gain has not moved, and what was being read survives a few
        // clipped samples.
        let patient = self.patient && self.hold;
        if let Some(old) = self.replay {
            self.close(if old.read >= old.last {
                HandoffEnd::Packet
            } else {
                HandoffEnd::Acquisition
            });
        }
        // Both long symbols are in the history: a declaration follows them and comes within
        // the history's depth of T1 (see [`ADC_HISTORY`]). The estimate is there for every
        // field of 128 samples and a valid configuration.
        let field: Vec<(i16, i16)> = (0..PAIR_LEN).map(|k| self.x.get(a.fft_start + k)).collect();
        let dc = ltf_dc_offset_fixed(&field, 0, a.cfo_phase, &self.front.fx).unwrap_or_default();
        // Each other chain's offset from its own long symbols, at chain 0's T1 and CFO.
        for (h, d) in self.others.iter().zip(self.others_dc.iter_mut()) {
            let field: Vec<(i16, i16)> = (0..PAIR_LEN).map(|k| h.get(a.fft_start + k)).collect();
            *d = ltf_dc_offset_fixed(&field, 0, a.cfo_phase, &self.front.fx).unwrap_or_default();
        }
        let hold_end = packet_end(a.fft_start, MAX_DATA_SYMBOLS, self.front.b);
        self.opened = self.opened.wrapping_add(1);
        self.replay = Some(Replay {
            packet: self.opened,
            fft_start: a.fft_start,
            cfo_phase: a.cfo_phase,
            dc,
            open_at: n.saturating_add(self.pace.start_delay),
            read: a.fft_start,
            phase: 0,
            hold_end,
            last: hold_end.saturating_add(HANDOFF_TAIL),
            verdict: false,
        });
        self.hold = true;
        self.patient = patient;
    }
}

/// The frame's last sample and one: the back-off after the window of the last of `symbols`
/// data symbols (at most [`MAX_DATA_SYMBOLS`]) of the packet whose T1 window starts at
/// `fft_start`.
fn packet_end(fft_start: usize, symbols: usize, backoff: usize) -> usize {
    fft_start
        .saturating_add(SIGNAL_END + SYMBOL * symbols.min(MAX_DATA_SYMBOLS))
        .saturating_add(backoff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half of P₁·P₂ is steady, a hair under it is not; nor is a window that is not full or empty.
    #[test]
    fn a_metric_of_a_half_is_steady() {
        let of = |c: IQ, p1: i64, full: bool| DetSums {
            c,
            p1,
            p2: 50,
            full,
            ..DetSums::default()
        };
        assert!(of((70, 10), 200, true).steady()); // 5000 of 10000
        assert!(!of((70, 9), 200, true).steady()); // 4981
        assert!(!of((70, 10), 200, false).steady());
        assert!(!of((0, 0), 0, true).steady());
    }

    /// The RTL correlator folds tap pairs (k, 64 − k): it relies on the quantised taps keeping
    /// the LTF's Hermitian symmetry t(64 − k) = conj(t(k)) with t(0), t(32) real (the LTF is
    /// real in frequency, IEEE 802.11-2020 §17.3.3).
    #[test]
    fn a_candidate_is_confirmed_by_both_rules_and_some_energy() {
        let sums = |confirmation, coherence, energy| DecisionSums {
            coarse: (0, 0),
            confirmation,
            coherence,
            energy,
            fine: None,
        };
        // E_L = 10, energy 6: each sum must reach 30.
        assert!(confirmed(&sums(30, 30, 6), 10));
        assert!(!confirmed(&sums(29, 30, 6), 10));
        assert!(!confirmed(&sums(30, 29, 6), 10));
        assert!(!confirmed(&sums(1000, 29, 6), 10));
        assert!(!confirmed(&sums(29, 1000, 6), 10));
        // No energy: nothing to confirm, though 0 ≥ 0 twice.
        assert!(!confirmed(&sums(0, 0, 0), 10));
        assert!(!confirmed(&sums(5, 5, -1), 10));
    }

    #[test]
    fn a_sample_not_taken_has_no_trace_of_the_one_before() {
        let fx = FixedRxConfig {
            search_chains: 2,
            ..FixedRxConfig::default()
        };
        let mut rx = RxFrontFixed::new(RxConfig::new(20e6), fx);
        let (_, taken) = rx.push_link_traced((700, -900), &[(5, 6)]);
        assert_ne!(taken.y, (0, 0));
        // Chain 1 is missing: nothing is done, and nothing is told.
        let (_, not) = rx.push_link_traced((700, -900), &[]);
        assert_eq!(not, SampleTrace::default());
    }

    #[test]
    fn the_searchs_correlator_is_ltf_corr() {
        let mut state = 0x1357u64;
        let d = FixedRxConfig::default();
        // The shipped widths, those before 2027-01-01, the widest that stay in 32 bits, the first that do not, the
        // widest there are.
        for (z_bits, tap_bits) in [(12, 6), (12, 8), (16, 8), (8, 16), (17, 8), (30, 16)] {
            let fx = FixedRxConfig {
                z_bits,
                tap_bits,
                ..d
            };
            assert!(fx.is_valid());
            let taps = ltf_taps(&fx);
            let mut w = CorrWindow::new(&fx, &taps);
            let (lo, hi) = (-(1i64 << (z_bits - 1)), (1i64 << (z_bits - 1)) - 1);
            let mut z: Vec<IQ> = Vec::new();
            for n in 0..900 {
                // Noise, then the taps themselves at full scale: the largest sum there is.
                let v = if n < 500 {
                    let mut r = || lo + (next(&mut state) as i64).rem_euclid(hi - lo + 1);
                    (r(), r())
                } else {
                    let t = taps[n % LTF_SYMBOL_LEN];
                    let full = |v: i64| if v < 0 { lo } else { hi };
                    (full(t.0), full(t.1))
                };
                z.push(v);
                w.put(n, v);
                if let Some(window) = z.last_chunk::<PAIR_LEN>() {
                    let want = ltf_corr(window, &fx);
                    assert_eq!(Some(w.corr(n, &fx)), want, "Z {z_bits}, T {tap_bits}, {n}");
                }
            }
        }
    }

    #[test]
    fn ltf_taps_are_hermitian() {
        // Multi-bit taps only: sign-only taps (T = 1) map 0 to +1 and are not symmetric.
        for tap_bits in 2..=16 {
            let fx = FixedRxConfig {
                tap_bits,
                ..FixedRxConfig::default()
            };
            let t = ltf_taps(&fx);
            assert_eq!(t[0].1, 0, "T {tap_bits}");
            assert_eq!(t[32].1, 0, "T {tap_bits}");
            for k in 1..LTF_SYMBOL_LEN {
                assert_eq!(t[LTF_SYMBOL_LEN - k], iconj(t[k]), "T {tap_bits} k {k}");
            }
        }
    }

    /// A small generator for the tests below (xorshift64).
    fn next(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    /// Detector A alone is the second half of the detection path (which calls it): on the
    /// blocker's outputs, computed here by `dc_block_fixed`, it gives the path's y, fire
    /// and event.
    #[test]
    fn detector_a_alone_agrees_with_the_detection_path() {
        let (cfg, fx) = (RxConfig::new(20e6), FixedRxConfig::default());
        let mut s = 0x5eed_0001_u64;
        // A period of 16 under noise: fires and events, and samples that do not fire.
        let period: Vec<(i16, i16)> = (0..16)
            .map(|_| {
                (
                    (next(&mut s) % 1200) as i16 - 600,
                    (next(&mut s) % 1200) as i16 - 600,
                )
            })
            .collect();
        let x: Vec<(i16, i16)> = (0..1500)
            .map(|n| {
                let noise = if (n / 250) % 2 == 0 { 80 } else { 1500 };
                let (a, b) = period[n % 16];
                (
                    a + (next(&mut s) % noise) as i16 - (noise / 2) as i16,
                    b + (next(&mut s) % noise) as i16 - (noise / 2) as i16,
                )
            })
            .collect();
        let path = detector_trace_fixed(&x, &cfg, &fx);
        let y = dc_block_fixed(&x, &cfg, &fx);
        assert!(path.iter().zip(&y).all(|(t, &v)| t.y == v));
        let alone = detector_a_trace_fixed(&y, &cfg, &fx);
        assert_eq!(alone.len(), path.len());
        for (n, (a, p)) in alone.iter().zip(&path).enumerate() {
            assert_eq!(
                (a.fire, a.rise, a.event),
                (p.fire, p.rise, p.event),
                "sample {n}"
            );
        }
        assert!(path.iter().any(|t| t.event) && path.iter().any(|t| !t.fire));
        assert!(path.iter().any(|t| t.rise) && path.iter().any(|t| !t.rise));
        assert!(path[100..].iter().any(|t| t.fire) && path[400..].iter().any(|t| !t.fire));
    }

    /// Q18 step 2: the streaming front with a search enable set between samples and a θ of its
    /// configuration counts the run as `detector_a_trace_search` does (no acquisition in this
    /// stream, so no clear between): at the shipped θ and at the slot's 0.265.
    #[test]
    fn the_streaming_front_searches_only_inside_its_windows() {
        let cfg = RxConfig::new(20e6);
        let mut s = 0x5eed_0018_u64;
        let period: Vec<(i16, i16)> = (0..16)
            .map(|_| {
                (
                    (next(&mut s) % 1200) as i16 - 600,
                    (next(&mut s) % 1200) as i16 - 600,
                )
            })
            .collect();
        let x: Vec<(i16, i16)> = (0..3000)
            .map(|n| {
                let noise = if (n / 250) % 2 == 0 { 80 } else { 1500 };
                let (a, b) = period[n % 16];
                (
                    a + (next(&mut s) % noise) as i16 - (noise / 2) as i16,
                    b + (next(&mut s) % noise) as i16 - (noise / 2) as i16,
                )
            })
            .collect();
        let search: Vec<bool> = (0..x.len()).map(|n| (n / 170) % 3 != 1).collect();
        for theta in [185, 72] {
            let fx = FixedRxConfig {
                theta_num: theta,
                ..FixedRxConfig::default()
            };
            let y = dc_block_fixed(&x, &cfg, &fx);
            let want = detector_a_trace_search(&y, &search, &cfg, &fx, RISE_WAIVER);
            let all = detector_a_trace_fixed(&y, &cfg, &fx);
            let mut rx = RxFrontFixed::new(cfg.clone(), fx);
            for (n, (&v, &on)) in x.iter().zip(&search).enumerate() {
                rx.set_search(on);
                let (acq, t) = rx.push_traced(v);
                assert!(acq.is_none(), "θ {theta}: an acquisition at {n}");
                assert_eq!(t.event, want[n].event, "θ {theta}: sample {n}");
            }
            let (kept, every) = (
                want.iter().filter(|t| t.event).count(),
                all.iter().filter(|t| t.event).count(),
            );
            assert!(kept > 0 && every > kept, "θ {theta}: {kept} of {every}");
        }
    }

    /// Q22: detector B's table is the model's STF period rounded to `B_TAP_BITS` bits a
    /// component, the largest at ±(2^(b−1) − 1), no component within 0.1 of a rounding edge.
    #[test]
    fn detector_b_taps_are_the_stf_period_rounded() {
        let p = crate::rx_front::short_training_period();
        let max = p
            .iter()
            .fold(0.0f64, |m, v| m.max(v.0.abs()).max(v.1.abs()));
        let k = f64::from((1u32 << (B_TAP_BITS - 1)) - 1) / max;
        for (t, v) in DETECTOR_B_TAPS.iter().zip(p) {
            for (got, c) in [(t.0, v.0 * k), (t.1, v.1 * k)] {
                assert_eq!(got, c.round() as i64);
                assert!((c - c.floor() - 0.5).abs() > 0.1);
            }
        }
    }

    /// Detector A's running sums against the sums written out from the definition, at full
    /// scale: C = Σ x(k)·conj(x(k+16)) over the last 48 products, P₁, P₂ the two energies,
    /// fire when 2^16·|C|² ≥ 11840·P₁·P₂ on a full window. Samples of ±4095 a component with
    /// a share of signs repeating at lag 16 take |C| and both energies past 2^30.
    #[test]
    fn detector_a_alone_matches_the_definition_at_full_scale() {
        let (cfg, fx) = (RxConfig::new(20e6), FixedRxConfig::default());
        assert_eq!((fx.det_bits, fx.theta_num, fx.theta_shift), (13, 185, 10));
        let mut s = 0x5eed_0002_u64;
        let mut y: Vec<IQ> = Vec::new();
        for n in 0..3000 {
            // Of 8, how many samples copy the one 16 before: from all to none and back.
            let keep = [8, 7, 6, 5, 4, 2, 0, 6][(n / 375) % 8];
            let fresh = |s: &mut u64| if next(s) & 1 == 0 { 4095 } else { -4095 };
            let v = if n >= 16 && (next(&mut s) % 8) < keep {
                y[n - 16]
            } else {
                (fresh(&mut s), fresh(&mut s))
            };
            y.push(v);
        }
        let tr = detector_a_trace_fixed(&y, &cfg, &fx);
        let (mut fires, mut quiet, mut high_c, mut high_p) = (0, 0, 0, 0);
        for (n, got) in tr.iter().enumerate().skip(63) {
            let (mut c, mut p1, mut p2) = ((0i128, 0i128), 0i128, 0i128);
            for k in n - 63..=n - 16 {
                let (a, b) = (y[k], y[k + 16]);
                let (ar, ai, br, bi) = (
                    i128::from(a.0),
                    i128::from(a.1),
                    i128::from(b.0),
                    i128::from(b.1),
                );
                c = (c.0 + ar * br + ai * bi, c.1 + ai * br - ar * bi);
                p1 += ar * ar + ai * ai;
                p2 += br * br + bi * bi;
            }
            assert_eq!((i128::from(got.c.0), i128::from(got.c.1)), c, "C at {n}");
            let fire = ((c.0 * c.0 + c.1 * c.1) << 16) >= 11840 * p1 * p2;
            assert_eq!(got.fire, fire, "fire at {n}");
            assert_eq!(
                (i128::from(got.p.0), i128::from(got.p.1)),
                (p1, p2),
                "P at {n}"
            );
            fires += usize::from(fire);
            quiet += usize::from(!fire);
            high_c += usize::from(c.0.abs() >= 1 << 30 || c.1.abs() >= 1 << 30);
            high_p += usize::from(p1 >= 1 << 30 && p2 >= 1 << 30);
        }
        assert!(tr[..63].iter().all(|t| !t.fire));
        assert!(fires > 200 && quiet > 200, "{fires} fire, {quiet} do not");
        assert!(
            high_c > 200 && high_p > 2000,
            "{high_c} high C, {high_p} high P"
        );
    }

    /// The energy rise against its definition at full scale: the mean power of the last 64
    /// inputs at least 1624/1024 times that of the 128 ending 16 before them (64·…·2^10 ≥
    /// 1624·…·… written out), the inputs before the first taken as 0, true on a silent
    /// reference. The
    /// magnitude steps among ±4095, a level near the ratio and silence, so both sums reach
    /// half their bounds (2^31, 2^32) and the comparison falls on both sides.
    #[test]
    fn the_energy_rise_matches_its_definition_at_full_scale() {
        let (cfg, fx) = (RxConfig::new(20e6), FixedRxConfig::default());
        assert_eq!((fx.rho_num, fx.rho_shift), (1624, 10));
        let mut s = 0x5eed_0003_u64;
        let levels = [0i64, 4095, 3253, 4095, 2581, 0, 4095, 1, 4095];
        let y: Vec<IQ> = (0..4500)
            .map(|n| {
                let a = levels[(n / 500) % levels.len()];
                let sg = |s: &mut u64| if next(s) & 1 == 0 { a } else { -a };
                (sg(&mut s), sg(&mut s))
            })
            .collect();
        let tr = detector_a_trace_fixed(&y, &cfg, &fx);
        let e = |v: IQ| i128::from(v.0 * v.0 + v.1 * v.1);
        let (mut up, mut down, mut silent, mut big) = (0, 0, 0, 0);
        for (n, got) in tr.iter().enumerate() {
            let want = {
                let at = |k: isize| if k < 0 { 0 } else { e(y[k as usize]) };
                let n = n as isize;
                let short: i128 = (n - 63..=n).map(at).sum();
                let long: i128 = (n - 207..=n - 80).map(at).sum();
                silent += usize::from(long == 0);
                big += usize::from(short >= 1 << 30 && long >= 1 << 31);
                long == 0 || (short * 128) << 10 >= 1624 * long * 64
            };
            assert_eq!(got.rise, want, "rise at {n}");
            up += usize::from(want);
            down += usize::from(!want);
        }
        assert!(
            up > 300 && down > 300 && silent > 50 && big > 300,
            "{up} {down} {silent} {big}"
        );
        // A rho of 0 turns the check off.
        let off = FixedRxConfig { rho_num: 0, ..fx };
        assert!(detector_a_trace_fixed(&y, &cfg, &off)
            .iter()
            .all(|t| t.rise));
    }

    /// The samples `master_rebuild` puts back are turned back by the event's step: a signal
    /// of period 16 with a carrier offset stands still over them, 16 samples apart. Every
    /// sample of the correlators' window is the new master's, on the phase of the next one.
    #[test]
    fn a_rebuilt_history_turns_with_the_step() {
        let mut rng = crate::channel::Rng::new(0xac00);
        let mut noise = |a: f64| (a * rng.gaussian(), a * rng.gaussian());
        let period: Vec<(f64, f64)> = (0..16).map(|_| noise(1.0)).collect();
        for step in [0.05f64, -0.07] {
            // Chain 0 has the signal under noise from sample 600, chain 1 has it clean and
            // quieter from sample 660: the master moves to chain 1 by the metric.
            let at = |n: usize, gain: f64| {
                let (p, a) = (period[n % 16], step * n as f64);
                let (s, c) = a.sin_cos();
                (gain * (p.0 * c - p.1 * s), gain * (p.0 * s + p.1 * c))
            };
            let fx = FixedRxConfig {
                search_chains: 2,
                theta_num: 126,
                rho_num: 1289,
                theta_b_num: 1023,
                master_chains: 2,
                master_by: MasterBy::Metric,
                master_rebuild: true,
                ..FixedRxConfig::default()
            };
            let mut front = RxFrontFixed::new(RxConfig::new(20e6), fx);
            let mut moved = false;
            for n in 0..900 {
                let (w, v) = (noise(100.0), noise(1.0));
                let x = if n < 600 { (0.0, 0.0) } else { at(n, 250.0) };
                let y = if n < 660 { (0.0, 0.0) } else { at(n, 120.0) };
                let adc = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) as i16, (a.1 + b.1) as i16);
                let before = front.master;
                front.push_link(adc(x, w), &[adc(y, v)]);
                if before == 0 && front.master == 1 && n >= 660 + 40 {
                    moved = true;
                    // The whole window is chain 1's samples, sample k turned back by n + 1 − k
                    // steps from the phase that follows sample n.
                    for k in n + 1 - PAIR_LEN..=n {
                        let phase = front.phase - front.step * (n + 1 - k) as i64;
                        let phase = phase.rem_euclid(1 << fx.nco_phase_bits);
                        let want = nco_mix(front.others[0].y.get(k), phase, &fx).unwrap();
                        let got = front.z.z.map(|w| i64::from(w[k % PAIR_LEN]));
                        assert_eq!((got[0], got[1]), want, "step {step}, sample {k} at {n}");
                    }
                    // z(k)·z*(k − 16) over the rebuilt samples that hold the signal.
                    let c = (676..n).fold((0.0, 0.0), |c, k| {
                        let z = |k: usize| front.z.z.map(|w| f64::from(w[k % PAIR_LEN]));
                        let ([a0, a1], [b0, b1]) = (z(k), z(k - 16));
                        (c.0 + a0 * b0 + a1 * b1, c.1 + a1 * b0 - a0 * b1)
                    });
                    let angle = f64::atan2(c.1, c.0);
                    // Uncorrected it is 16·step, 0.8 or 1.1 rad.
                    assert!(angle.abs() < 0.2, "step {step}: {angle}");
                }
            }
            assert!(moved, "step {step}: the master never moved");
        }
    }
}
