//! Which 802.11 format a packet has, from the two symbols after its L-SIG: every format since
//! 802.11n begins like an 802.11a frame at 6 Mb/s whose LENGTH covers the packet, so that older
//! receivers stay away for that long. This receiver reads 802.11a only; this says what the rest
//! was (R1-04). For the tools: floating point, not part of the golden model.
//!
//! - HT (802.11n): both symbols (HT-SIG) carry BPSK turned by 90°. IEEE 802.11-2024 §19.3.9.4.3.
//! - VHT (802.11ac): the first (VHT-SIG-A) is plain BPSK, the second turned. §21.3.8.3.3.
//! - HE (802.11ax): the first (RL-SIG) repeats L-SIG, §27.3.11.6; LENGTH leaves 1 by 3 in an
//!   HE SU or TB PPDU and 2 in an HE MU or ER SU one (Equation (27-11), m = 2 and 1).
//! - A repeated L-SIG with a LENGTH that divides by 3 is none of the 2024 standard's.

use radio_phy::ofdm::{data_subcarriers, fft_bin};
use radio_phy::ppdu::long_training_sequence;

/// Samples [`classify`] needs from the first long training symbol on: that pair, L-SIG and two
/// symbols more.
pub const NEEDED: usize = 128 + 3 * 80;

/// What a packet turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 802.11a/g.
    NonHt,
    /// 802.11n, mixed format.
    Ht,
    /// 802.11ac.
    Vht,
    /// 802.11ax, HE SU or HE TB.
    HeSu,
    /// 802.11ax, HE MU or HE ER SU.
    HeMu,
    /// A format after 802.11ax.
    Later,
}

impl Format {
    /// Its name for a listing.
    pub fn name(self) -> &'static str {
        match self {
            Format::NonHt => "802.11a/g",
            Format::Ht => "802.11n (HT)",
            Format::Vht => "802.11ac (VHT)",
            Format::HeSu => "802.11ax (HE SU or TB)",
            Format::HeMu => "802.11ax (HE MU or ER SU)",
            Format::Later => "later than 802.11ax",
        }
    }
}

type C = (f64, f64);

fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn conj(a: C) -> C {
    (a.0, -a.1)
}

/// `samples` from the first long training symbol on, the carrier's offset in cycles per sample,
/// and L-SIG's LENGTH, L-SIG having said 6 Mb/s. `None` with fewer than [`NEEDED`] samples, or
/// if the two training symbols are not alike: an L-SIG behind such a pair was chance.
pub fn classify(samples: &[(i16, i16)], offset: f64, length: usize) -> Option<Format> {
    let samples = samples.get(..NEEDED)?;
    let x: Vec<C> = samples
        .iter()
        .enumerate()
        .map(|(k, &(i, q))| {
            let (s, c) = (-std::f64::consts::TAU * offset * k as f64).sin_cos();
            mul((f64::from(i), f64::from(q)), (c, s))
        })
        .collect();
    let carriers = data_subcarriers();
    let bins = |at: usize| -> Vec<C> {
        carriers
            .iter()
            .map(|&c| {
                x[at..at + 64]
                    .iter()
                    .enumerate()
                    .fold((0.0, 0.0), |sum, (n, &v)| {
                        let turn = (fft_bin(c) * n % 64) as f64 / 64.0;
                        let (s, c) = (-std::f64::consts::TAU * turn).sin_cos();
                        let p = mul(v, (c, s));
                        (sum.0 + p.0, sum.1 + p.1)
                    })
            })
            .collect()
    };
    let (t1, t2) = (bins(0), bins(64));
    let energy = |s: &[C]| s.iter().map(|v| v.0 * v.0 + v.1 * v.1).sum::<f64>();
    let alike = |a: &[C], b: &[C]| {
        a.iter()
            .zip(b)
            .map(|(&a, &b)| mul(a, conj(b)).0)
            .sum::<f64>()
    };
    let pair = alike(&t1, &t2);
    if pair <= 0.0 || pair < TRAINED * (energy(&t1) * energy(&t2)).sqrt() {
        return None;
    }
    let training = long_training_sequence();
    let channel: Vec<C> = t1
        .iter()
        .zip(&t2)
        .zip(&carriers)
        .map(|((a, b), &c)| {
            let l = f64::from(training[(c + 26) as usize]);
            ((a.0 + b.0) * l, (a.1 + b.1) * l)
        })
        .collect();
    // Each symbol against the channel, so weighted by its power.
    let symbol = |k: usize| -> Vec<C> {
        bins(128 + 80 * k + 16)
            .iter()
            .zip(&channel)
            .map(|(&y, &h)| mul(y, conj(h)))
            .collect()
    };
    let (sig, first, second) = (symbol(0), symbol(1), symbol(2));
    // Squared, BPSK loses its sign and shows its axis: the training's is +1, across it is −1.
    let turned = |s: &[C]| s.iter().map(|&v| mul(v, v).0).sum::<f64>() < 0.0;
    // L-SIG times the next symbol: all of one sign if it repeats, else as many of each.
    let same = alike(&sig, &first) > REPEATED * (energy(&sig) * energy(&first)).sqrt();
    Some(if same {
        match length % 3 {
            1 => Format::HeSu,
            2 => Format::HeMu,
            _ => Format::Later,
        }
    } else {
        match (turned(&first), turned(&second)) {
            (true, _) => Format::Ht,
            (false, true) => Format::Vht,
            (false, false) => Format::NonHt,
        }
    })
}

/// The correlation of the two training symbols from which they count as a pair: 0 dB of SNR on
/// these carriers makes it 0.5.
const TRAINED: f64 = 0.5;

/// The correlation of L-SIG with the symbol after it from which that symbol is its repeat: two
/// different symbols of 48 random signs reach 0.6 about once in 130 000.
const REPEATED: f64 = 0.6;

/// Samples from the first long training symbol to the end of the packet, by an L-SIG of 6 Mb/s
/// and `length`: symbols of 3 octets behind the SERVICE field and the tail.
pub fn duration(length: usize) -> usize {
    128 + 80 * (1 + (length + 3).div_ceil(3))
}
