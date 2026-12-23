//! Soft-decision Viterbi decoder for the 802.11 K = 7, (133, 171)₈ convolutional code with the
//! rate-2/3 and rate-3/4 puncturing of IEEE 802.11-2024 §17.3.5.6.
//!
//! The mirror of [`crate::convolutional`]: same state numbering, same output order. Maximum
//! likelihood over the whole block (full traceback); the definitions — soft-value sign, branch
//! metric, tie rules, termination — are in `docs/gates/viterbi.md` and are part of the spec the
//! RTL will match.

use crate::convolutional::{CodeRate, PartialPeriod, G0, G1};
use std::ops::{Add, Mul, Sub};

/// Number of trellis states (2^(K−1)).
pub const STATES: usize = 64;

/// Soft-input width of the hardware decoder (G2, `docs/gates/viterbi.md`): values in
/// ±[`SOFT_MAX`], 0 = erasure.
pub const SOFT_BITS: u32 = 8;
/// Largest soft magnitude, 2^(SOFT_BITS−1) − 1.
pub const SOFT_MAX: i32 = (1 << (SOFT_BITS - 1)) - 1;
/// Matched-filter level (signal amplitude 1) that maps to ±[`SOFT_MAX`]: the demapper's
/// scaling contract (R0-09). Chosen by G2 together with [`SOFT_BITS`].
pub const SOFT_CLIP: f64 = 3.0;
/// Traceback window of the hardware decoder ([`decode_windowed`]). 96 by the founder's
/// decision of 2026-11-23 on the receiver's frames lost (`docs/gates/rx_ofdm.md`,
/// `viterbi.md`); R0-10's G2 had chosen 64 on the bit error rate of BPSK in white noise,
/// which through the receiver loses 11 to 25 % more frames of 1000 octets at the rates
/// with a code rate of 3/4.
pub const TRACEBACK_DEPTH: usize = 96;
/// Path-metric register width for modulo arithmetic: 2^METRIC_BITS > 2·24·SOFT_MAX.
pub const METRIC_BITS: u32 = 13;

/// Where the decoder may assume the encoder's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Termination {
    /// Nothing known: trace back from the state with the best final metric.
    Free,
    /// The encoder was in state 0 after this many input bits (802.11: 16 + 8·LENGTH + 6, the
    /// end of the tail). Later bits (the pad) follow the best final state.
    ZeroAfter(usize),
}

/// Errors from the decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViterbiError {
    /// The soft stream does not end on a whole puncturing period.
    Punctured(PartialPeriod),
    /// The depunctured stream must hold an (A, B) pair per input bit.
    OddLength(usize),
    /// `ZeroAfter(at)` lies beyond the `len` decoded bits.
    TerminationBeyondEnd {
        /// Requested termination point.
        at: usize,
        /// Number of input bits in the block.
        len: usize,
    },
}

impl std::fmt::Display for ViterbiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViterbiError::Punctured(p) => write!(f, "{p}"),
            ViterbiError::OddLength(n) => write!(f, "rate-1/2 stream of odd length {n}"),
            ViterbiError::TerminationBeyondEnd { at, len } => {
                write!(f, "termination after {at} bits in a block of {len}")
            }
        }
    }
}

impl std::error::Error for ViterbiError {}

/// Re-inserts an erasure (0) at every position the rate's pattern stole, giving the rate-1/2
/// stream A0 B0 A1 B1 …
pub fn depuncture(soft: &[i32], rate: CodeRate) -> Result<Vec<i32>, ViterbiError> {
    let pattern = rate.pattern();
    let kept = pattern.iter().filter(|&&k| k == 1).count();
    if !soft.len().is_multiple_of(kept) {
        return Err(ViterbiError::Punctured(PartialPeriod {
            len: soft.len(),
            period: kept,
        }));
    }
    let mut out = Vec::with_capacity(soft.len() / kept * pattern.len());
    for chunk in soft.chunks(kept) {
        let mut it = chunk.iter();
        for &keep in pattern {
            out.push(if keep == 1 {
                it.next().copied().unwrap_or(0)
            } else {
                0
            });
        }
    }
    Ok(out)
}

/// The (A, B) output bits of the branch leaving `state` with input `bit`.
fn branch_output(state: usize, bit: usize) -> (i64, i64) {
    let window = ((bit << 6) | state) as u8;
    let parity = |g: u8| i64::from((window & g).count_ones() & 1);
    (parity(G0), parity(G1))
}

/// Decodes a transmitted soft stream at `rate`: depunctures, then runs the Viterbi algorithm
/// with a whole-block traceback (maximum likelihood). Returns one bit per rate-1/2 pair.
pub fn decode(
    soft: &[i32],
    rate: CodeRate,
    termination: Termination,
) -> Result<Vec<u8>, ViterbiError> {
    let trellis = forward(soft, rate, termination)?;
    Ok(trellis.traceback(termination, None))
}

/// The hardware-style variant: bit i is decided `depth` steps later by tracing back from the
/// best state at step i + depth (ties: lowest state). Bits within `depth` of the termination
/// point are flushed from there, as in [`decode`]. With `depth` ≥ the block length this equals
/// [`decode`]. Its loss against [`decode`] is a G2 figure (`docs/gates/viterbi.md`).
pub fn decode_windowed(
    soft: &[i32],
    rate: CodeRate,
    termination: Termination,
    depth: usize,
) -> Result<Vec<u8>, ViterbiError> {
    let trellis = forward(soft, rate, termination)?;
    Ok(trellis.traceback(termination, Some(depth.max(1))))
}

/// Largest spread (best − worst reachable path metric) seen over the block: what a fixed-width
/// metric register must hold (G2). Bounded by 24·max|soft| (any state is reachable from any
/// other in K − 1 = 6 steps, each changing a metric by at most 2·max|soft|).
pub fn metric_spread(soft: &[i32], rate: CodeRate) -> Result<i64, ViterbiError> {
    Ok(forward(soft, rate, Termination::Free)?.max_spread)
}

struct Trellis {
    len: usize,
    /// survivor[t], bit s: dropped (oldest) bit of the predecessor chosen for state s at step t.
    survivor: Vec<u64>,
    /// best[t]: the best state after t + 1 steps (ties: lowest index).
    best: Vec<usize>,
    max_spread: i64,
}

const UNREACHABLE: i64 = i64::MIN / 4;

/// The branches of one step as ±1 signs (c = 0 → +1, c = 1 → −1, so a branch's metric is
/// Σ s·(1 − 2c)): of the branch that leaves state 2j with input 0, for each j. Both generators
/// tap the newest and the oldest bit, so the other three branches of the butterfly (2j and
/// 2j + 1 into j and j + 32) have the same signs or both opposite ones.
#[derive(Debug, Clone)]
struct Signs {
    a: [i8; HALF],
    b: [i8; HALF],
}

const HALF: usize = STATES / 2;

fn sign_table() -> Signs {
    let mut sign = Signs {
        a: [0; HALF],
        b: [0; HALF],
    };
    for (j, (sa, sb)) in sign.a.iter_mut().zip(sign.b.iter_mut()).enumerate() {
        let (a, b) = branch_output(2 * j, 0);
        (*sa, *sb) = (1 - 2 * a as i8, 1 - 2 * b as i8);
    }
    sign
}

/// The largest soft magnitude the 16-bit path metrics take.
const NARROW_SOFT: i32 = 127;
/// Steps between two shifts of the 16-bit metrics' zero.
const REBASE: u32 = 64;
/// The unreachable states' first metric in 16 bits.
const NARROW_UNREACHABLE: i16 = -16_000;

/// The path metrics. Only their differences decide, so while the soft values stay within
/// ±[`NARROW_SOFT`] (the hardware's do) they are kept in 16 bits, less a common value taken
/// off every [`REBASE`] steps; from the first larger soft value on, in 64.
///
/// In 16 bits: a step moves a metric by at most 254. Six steps reach every state, by then a
/// reachable metric is within ±1524 and one from an unreachable state below −14 476, so the
/// two never meet. From there the spread is at most 24·127 = 3048, and 64 steps on from a best
/// metric of 0 (which never falls) all are between −3048 and 16 256.
#[derive(Debug, Clone)]
enum Metrics {
    Narrow { m: [i16; STATES], steps: u32 },
    Wide(Box<[i64; STATES]>),
}

impl Metrics {
    /// The metrics before the first step: the encoder starts in state 0.
    fn start() -> Self {
        let mut m = [NARROW_UNREACHABLE; STATES];
        m[0] = 0;
        Self::Narrow { m, steps: 0 }
    }

    /// The step on a rate-1/2 pair of soft values.
    fn step(&mut self, sign: &Signs, pair: &[i32]) -> Step {
        let sa = pair.first().copied().unwrap_or(0);
        let sb = pair.get(1).copied().unwrap_or(0);
        let fits = |v: i32| (-NARROW_SOFT..=NARROW_SOFT).contains(&v);
        if let Self::Narrow { m, steps } = self {
            if fits(sa) && fits(sb) {
                let out = acs(m, sign, sa as i16, sb as i16);
                *steps += 1;
                if steps.is_multiple_of(REBASE) {
                    let top = m[out.best];
                    m.iter_mut().for_each(|v| *v -= top);
                }
                return out;
            }
            // Before every state is reachable the unreachable ones move to their place in
            // 64 bits, far below what these soft values can make up.
            let early = *steps < STATES.trailing_zeros();
            *self = Self::Wide(Box::new(m.map(|v| {
                if early && v < NARROW_UNREACHABLE / 2 {
                    UNREACHABLE + i64::from(v) - i64::from(NARROW_UNREACHABLE)
                } else {
                    i64::from(v)
                }
            })));
        }
        match self {
            // A step moves a metric by at most 2^32 and UNREACHABLE is −2^61: an i64 holds
            // 2^30 steps of the largest soft values, a PPDU has under 2^16.
            Self::Wide(m) => acs(m, sign, i64::from(sa), i64::from(sb)),
            // Not reached: the soft values that do not fit have just made it wide.
            Self::Narrow { m, .. } => acs(m, sign, sa as i16, sb as i16),
        }
    }
}

/// A path metric's integer.
trait Metric:
    Copy
    + Default
    + Ord
    + From<i8>
    + Into<i64>
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
{
}
impl Metric for i16 {}
impl Metric for i64 {}

/// What one trellis step leaves besides the new metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Step {
    /// Bit s: the dropped (oldest) bit of the predecessor chosen for state s.
    survivor: u64,
    /// The best state after the step (ties: lowest index).
    best: usize,
    /// Best minus worst metric after the step.
    spread: i64,
}

/// One add-compare-select step on a rate-1/2 pair of soft values: the decoder's arithmetic,
/// shared by the block decoders and [`WindowedViterbi`]. Butterfly by butterfly, each loop
/// over whole arrays, so that the compiler can take several states at once; the tests hold it
/// to the same step written state by state.
fn acs<T: Metric>(metric: &mut [T; STATES], sign: &Signs, sa: T, sb: T) -> Step {
    let zero = [T::default(); HALF];
    let (mut even, mut odd, mut m) = (zero, zero, zero);
    for (j, p) in metric.as_chunks::<2>().0.iter().enumerate() {
        (even[j], odd[j]) = (p[0], p[1]);
    }
    for j in 0..HALF {
        m[j] = sa * T::from(sign.a[j]) + sb * T::from(sign.b[j]);
    }
    let mut survivor = [0u8; STATES];
    let (lo_half, hi_half) = metric.split_at_mut(HALF);
    let (sv_lo, sv_hi) = survivor.split_at_mut(HALF);
    // Ties keep the predecessor whose dropped bit is 0.
    for j in 0..HALF {
        let (m0, m1) = (even[j] + m[j], odd[j] - m[j]);
        lo_half[j] = m0.max(m1);
        sv_lo[j] = u8::from(m1 > m0);
    }
    for j in 0..HALF {
        let (m0, m1) = (even[j] - m[j], odd[j] + m[j]);
        hi_half[j] = m0.max(m1);
        sv_hi[j] = u8::from(m1 > m0);
    }
    let best_m = metric.iter().fold(metric[0], |a, &v| a.max(v));
    let worst = metric.iter().fold(metric[0], |a, &v| a.min(v));
    Step {
        survivor: pack(&survivor),
        // Best state, ties: lowest index.
        best: pack(&metric.map(|v| u8::from(v == best_m))).trailing_zeros() as usize,
        spread: best_m.into() - worst.into(),
    }
}

/// 64 bits, one a byte, into a word: entry s in bit s.
fn pack(bits: &[u8; STATES]) -> u64 {
    // Eight bytes of 0/1 times this constant gather in the product's top byte.
    const GATHER: u64 = 0x0102_0408_1020_4080;
    let mut out = 0;
    for (k, c) in bits.as_chunks::<8>().0.iter().enumerate() {
        let w = c.iter().rev().fold(0u64, |a, &b| (a << 8) | u64::from(b));
        out |= (w.wrapping_mul(GATHER) >> 56) << (8 * k);
    }
    out
}

/// One step back: the state before the step that left `state`, from the step's survivors.
fn back(state: usize, survivor: u64) -> usize {
    ((state << 1) & (STATES - 1)) | (survivor >> state & 1) as usize
}

/// [`decode_windowed`] as a stream, for a block terminated in state 0 after `anchor` steps
/// (802.11: 16 + 8·LENGTH + 6): soft values go in a whole number of puncture periods at a
/// time (a symbol), and each bit comes out in the push that brings the trellis `depth` steps
/// past it; the last `depth` bits before the anchor come out in the push that reaches it,
/// traced back from state 0. Its bits are those of `decode_windowed` up to the anchor, bit
/// for bit (`tests/viterbi_stream.rs`); the pad after the anchor is not decoded. The model of
/// the hardware decoder in the streaming data path (ADR 0010, decisions 4 and 6.1b).
#[derive(Debug, Clone)]
pub struct WindowedViterbi {
    rate: CodeRate,
    /// The window, at most the anchor (a longer one decides nothing before the flush).
    depth: usize,
    anchor: usize,
    sign: Signs,
    metric: Metrics,
    /// Steps taken.
    steps: usize,
    /// Survivors of the last `depth` − 6 steps, by step modulo the length: a decided bit is
    /// the top bit of the state after i + 1 steps, which is bit 0 of the state after i + 6
    /// (each step back shifts the state), so the walk's first five steps back read nothing
    /// that matters. The same count as the register exchange's 90 bits a survivor for a
    /// window of 96 (ADR 0010, decision 4).
    survivor: Vec<u64>,
    /// The best state after the latest step.
    best: usize,
    /// The states of the latest walk back, by step modulo the length: from where the next walk
    /// meets it, the two are one path, and the walk need not go on. An aid of the software: the
    /// decided bits are those of the whole walk.
    path: Vec<u8>,
}

impl WindowedViterbi {
    /// A decoder at `rate` with a window of `depth` steps (0 is taken as 1, as
    /// [`decode_windowed`] does) for a block terminated after `anchor` steps.
    pub fn new(rate: CodeRate, depth: usize, anchor: usize) -> Self {
        let depth = depth.max(1).min(anchor);
        Self {
            rate,
            depth,
            anchor,
            sign: sign_table(),
            metric: Metrics::start(),
            steps: 0,
            path: vec![u8::MAX; depth + 1],
            survivor: vec![
                0u64;
                depth
                    .saturating_sub(STATES.trailing_zeros() as usize)
                    .max(1)
            ],
            best: 0,
        }
    }

    /// Whether every bit up to the anchor has come out.
    pub fn is_done(&self) -> bool {
        self.steps >= self.anchor
    }

    fn at(&self, t: usize) -> usize {
        t % self.survivor.len()
    }

    /// The bits of the last `depth` steps before the anchor, traced back from state 0 there,
    /// oldest first.
    fn flush(&self) -> Vec<u8> {
        let mut state = 0;
        let mut tail = Vec::with_capacity(self.depth);
        for t in (self.anchor - self.depth..self.anchor).rev() {
            tail.push((state >> 5) as u8);
            state = back(state, self.survivor[self.at(t)]);
        }
        tail.reverse();
        tail
    }

    /// The bit of step `to` − 1: that of the state after `to` steps on the way back from the
    /// best state after the latest one (`to` at most `depth` − 1 steps back).
    ///
    /// Stops at a state the latest walk passed after the same step. Below it the two agree in
    /// every bit that is read: a decided bit is a bit of the state up to five steps on, and
    /// the survivors in between are the same ones.
    fn decide(&mut self, to: usize) -> u8 {
        let len = self.path.len();
        let mut state = self.best;
        for t in (to..=self.steps).rev() {
            let slot = &mut self.path[t % len];
            if usize::from(*slot) == state && t < self.steps {
                break;
            }
            *slot = state as u8;
            if t > to {
                state = back(state, self.survivor[(t - 1) % self.survivor.len()]);
            }
        }
        self.path[to % len] >> 5
    }

    /// The next soft values, a whole number of puncture periods at `rate`; returns the bits
    /// decided by them, in order. Values after the anchor are taken and decide nothing.
    pub fn push(&mut self, soft: &[i32]) -> Result<Vec<u8>, ViterbiError> {
        let full = depuncture(soft, self.rate)?;
        if !full.len().is_multiple_of(2) {
            return Err(ViterbiError::OddLength(full.len()));
        }
        let mut out = Vec::new();
        for pair in full.chunks(2) {
            if self.is_done() {
                break;
            }
            let t = self.steps;
            let s = self.metric.step(&self.sign, pair);
            let k = self.at(t);
            self.survivor[k] = s.survivor;
            self.best = s.best;
            self.steps += 1;
            let d = self.depth;
            if self.steps == self.anchor {
                out.extend(self.flush());
            } else if self.steps >= d && self.steps - d < self.anchor - d {
                // Bit steps − d, decided from the best state now.
                out.push(self.decide(self.steps - d + 1));
            }
        }
        Ok(out)
    }
}

fn forward(
    soft: &[i32],
    rate: CodeRate,
    termination: Termination,
) -> Result<Trellis, ViterbiError> {
    let full = depuncture(soft, rate)?;
    if !full.len().is_multiple_of(2) {
        return Err(ViterbiError::OddLength(full.len()));
    }
    let len = full.len() / 2;
    if let Termination::ZeroAfter(at) = termination {
        if at > len {
            return Err(ViterbiError::TerminationBeyondEnd { at, len });
        }
    }

    let sign = sign_table();
    let mut metric = Metrics::start();
    let mut survivor = vec![0u64; len];
    let mut best = vec![0usize; len];
    let mut max_spread = 0;
    for (t, pair) in full.chunks(2).enumerate() {
        let s = metric.step(&sign, pair);
        survivor[t] = s.survivor;
        best[t] = s.best;
        if t >= STATES.trailing_zeros() as usize {
            // Every state is reachable after K − 1 steps; before that the spread is not defined.
            max_spread = max_spread.max(s.spread);
        }
    }
    Ok(Trellis {
        len,
        survivor,
        best,
        max_spread,
    })
}

impl Trellis {
    /// Follows survivors back from `state` after `from` steps down to step `to`, writing the
    /// bits of steps to..from into `bits` when given; returns the state after `to` steps.
    fn walk(&self, mut bits: Option<&mut [u8]>, from: usize, to: usize, mut state: usize) -> usize {
        for t in (to..from).rev() {
            if let Some(b) = bits.as_deref_mut() {
                b[t] = (state >> 5) as u8;
            }
            state = back(state, self.survivor[t]);
        }
        state
    }

    fn traceback(&self, termination: Termination, depth: Option<usize>) -> Vec<u8> {
        let len = self.len;
        let mut bits = vec![0u8; len];
        if len == 0 {
            return bits;
        }
        let best_end = self.best[len - 1];
        let (anchor, anchor_state) = match termination {
            Termination::Free => (len, best_end),
            Termination::ZeroAfter(at) => (at, 0),
        };
        // Pad bits after the anchor follow the best end state.
        self.walk(Some(&mut bits), len, anchor, best_end);
        // The last `depth` bits before the anchor (all of them for a full traceback) are
        // flushed from the anchor state.
        let flush_from = depth.map_or(0, |d| anchor.saturating_sub(d));
        self.walk(Some(&mut bits), anchor, flush_from, anchor_state);
        if let Some(d) = depth {
            // Earlier bits: decided d steps later from the best state at that step.
            for (i, bit) in bits.iter_mut().enumerate().take(flush_from) {
                let state = self.walk(None, i + d, i + 1, self.best[i + d - 1]);
                *bit = (state >> 5) as u8;
            }
        }
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;

    /// Branch outputs as ±1 signs: c = 0 → +1, c = 1 → −1, so the metric is Σ s·(1 − 2c).
    type BranchSigns = [[(i64, i64); 2]; STATES];

    fn branch_signs() -> BranchSigns {
        let mut sign = [[(0i64, 0i64); 2]; STATES];
        for (s, row) in sign.iter_mut().enumerate() {
            for (u, out) in row.iter_mut().enumerate() {
                let (a, b) = branch_output(s, u);
                *out = (1 - 2 * a, 1 - 2 * b);
            }
        }
        sign
    }

    /// The add-compare-select step as first written (R0-10), one state at a time: the reference of
    /// [`acs`].
    fn acs_by_state(metric: &mut [i64; STATES], sign: &BranchSigns, pair: &[i32]) -> Step {
        let sa = i64::from(pair.first().copied().unwrap_or(0));
        let sb = i64::from(pair.get(1).copied().unwrap_or(0));
        let mut next = [UNREACHABLE; STATES];
        let mut survivor = [0u8; STATES];
        let (mut best_s, mut best_m, mut lo) = (0usize, i64::MIN, i64::MAX);
        for (s, slot) in next.iter_mut().enumerate() {
            let u = s >> 5;
            // Predecessors: (s << 1) & 63 with the dropped bit 0 or 1.
            let p0 = (s << 1) & (STATES - 1);
            let p1 = p0 | 1;
            let m = |p: usize| {
                let (ca, cb) = sign[p][u];
                metric[p].saturating_add(sa * ca + sb * cb)
            };
            let (m0, m1) = (m(p0), m(p1));
            // Ties keep the predecessor whose dropped bit is 0.
            if m1 > m0 {
                *slot = m1;
                survivor[s] = 1;
            } else {
                *slot = m0;
            }
            // Best state (ties: lowest index) and the lowest metric, in the same pass.
            if *slot > best_m {
                best_m = *slot;
                best_s = s;
            }
            lo = lo.min(*slot);
        }
        *metric = next;
        Step {
            survivor: (0..STATES).fold(0, |a, s| a | u64::from(survivor[s]) << s),
            best: best_s,
            spread: best_m - lo,
        }
    }

    /// Survivors, best state and spread of the two steps, over blocks from the start state:
    /// hardware soft values, their ends only (the fastest growth), few levels (ties in most
    /// states), values just too large for 16 bits, the ends of an i32, and blocks that turn
    /// from the first kind to the last.
    #[test]
    fn the_butterfly_step_is_the_step_state_by_state() {
        let mut rng = Rng::new(0x5717_ACE5);
        let (sign, by_state) = (sign_table(), branch_signs());
        let (mut ties, mut turned) = (0usize, 0usize);
        for case in 0..700 {
            let mut m = Metrics::start();
            let mut want_m = [UNREACHABLE; STATES];
            want_m[0] = 0;
            let turn = (rng.next_u64() % 100) as usize;
            let held = (rng.next_u64() & 1) as i32 * 254 - 127;
            for t in 0..400 {
                let mut soft = || {
                    let r = rng.next_u64();
                    let wide = [i32::MIN, i32::MAX, r as i32, 128][(r >> 40) as usize % 4];
                    match case % 7 {
                        0 => (r % 255) as i32 - 127,
                        1 => (r % 3) as i32 - 1,
                        2 => [0, 0, 127, -127][(r % 4) as usize],
                        3 => held,
                        4 if t < turn => (r % 255) as i32 - 127,
                        5 => 2000 - (r >> 20) as i32 % 300,
                        _ => wide,
                    }
                };
                let pair = [soft(), soft()];
                let got = m.step(&sign, &pair);
                let want = acs_by_state(&mut want_m, &by_state, &pair);
                assert_eq!(got.survivor, want.survivor, "case {case} step {t}");
                assert_eq!(got.best, want.best, "case {case} step {t}");
                if t >= 5 {
                    assert_eq!(got.spread, want.spread, "case {case} step {t}");
                }
                let top = want_m[want.best];
                ties += usize::from(want_m.iter().filter(|&&v| v == top).count() > 1);
                turned += usize::from(case % 7 == 4 && t == turn && t < 6);
            }
            // The metrics themselves, less a common value.
            let got: Vec<i64> = match &m {
                Metrics::Narrow { m, .. } => m.iter().map(|&v| i64::from(v)).collect(),
                Metrics::Wide(m) => m.to_vec(),
            };
            assert_eq!(case % 7 < 4, matches!(m, Metrics::Narrow { .. }));
            for (g, w) in got.iter().zip(&want_m) {
                assert_eq!(g - got[0], w - want_m[0], "case {case}");
            }
        }
        assert!(ties > 1000, "{ties} steps with two best states");
        assert!(
            turned > 0,
            "no block turned before every state was reachable"
        );
    }
}
