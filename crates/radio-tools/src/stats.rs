//! What a block of raw samples says about the radio that took it (R1-01, R1-03): its level, its
//! DC offset, how well its I and Q branches match, which bits it uses, and where the level jumps.

/// Samples in a window of [`Stats::windows`]: 16 µs at 20 Msample/s.
pub const WINDOW: usize = 320;
/// The model's ADC: full scale of its 12 bits.
const FULL: f64 = 2048.0;

/// Sums over some samples, in the units of the raw samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sums {
    n: u64,
    i: i64,
    q: i64,
    ii: u64,
    qq: u64,
    iq: i64,
}

impl Sums {
    fn add(&mut self, (i, q): (i16, i16)) {
        let (i, q) = (i64::from(i), i64::from(q));
        self.n += 1;
        self.i += i;
        self.q += q;
        self.ii += (i * i) as u64;
        self.qq += (q * q) as u64;
        self.iq += i * q;
    }

    /// The mean of I and of Q.
    pub fn dc(&self) -> (f64, f64) {
        let n = self.n as f64;
        (self.i as f64 / n, self.q as f64 / n)
    }

    /// Variance of I, variance of Q, their covariance.
    fn spread(&self) -> (f64, f64, f64) {
        let (n, (i, q)) = (self.n as f64, self.dc());
        (
            self.ii as f64 / n - i * i,
            self.qq as f64 / n - q * q,
            self.iq as f64 / n - i * q,
        )
    }

    /// The level without the DC offset, `shift` low bits dropped: 0 dBFS is a complex tone that
    /// just fills the model's 12-bit ADC.
    pub fn level_dbfs(&self, shift: u32) -> f64 {
        let (ii, qq, _) = self.spread();
        let full = FULL * f64::from(1u32 << shift);
        10.0 * ((ii + qq) / (full * full)).log10()
    }
}

/// The figures of a block of samples, in whatever pieces it comes.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    all: Sums,
    now: Sums,
    windows: Vec<Sums>,
    bits: u16,
    /// Samples by how many low bits must be dropped before they stand at a rail of 12 bits.
    rails: [u64; 5],
}

impl Stats {
    /// Takes the next samples.
    pub fn push(&mut self, samples: &[(i16, i16)]) {
        for &(i, q) in samples {
            self.all.add((i, q));
            self.now.add((i, q));
            if self.now.n == WINDOW as u64 {
                self.windows.push(std::mem::take(&mut self.now));
            }
            self.bits |= (i | q) as u16;
            for (shift, count) in self.rails.iter_mut().enumerate() {
                let rail = |v: i16| !(-2047..=2046).contains(&(v >> shift));
                *count += u64::from(rail(i) || rail(q));
            }
        }
    }

    /// Samples taken.
    pub fn len(&self) -> usize {
        self.all.n as usize
    }

    /// No samples yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The mean of I and of Q, in the units of the raw samples.
    pub fn dc(&self) -> (f64, f64) {
        self.all.dc()
    }

    /// See [`Sums::level_dbfs`].
    pub fn level_dbfs(&self, shift: u32) -> f64 {
        self.all.level_dbfs(shift)
    }

    /// The gain of the I branch over the Q branch. This and the two below hold for a signal
    /// whose own I and Q are alike and independent: noise, a tone, OFDM.
    pub fn gain_db(&self) -> f64 {
        let (ii, qq, _) = self.all.spread();
        10.0 * (ii / qq).log10()
    }

    /// How far the two branches are from a right angle: Q late is positive.
    pub fn phase_rad(&self) -> f64 {
        let (ii, qq, iq) = self.all.spread();
        -(iq / (ii * qq).sqrt()).asin()
    }

    /// The signal over its image, from the gain g and the phase φ of the two branches:
    /// (g² + 1 + 2g·cos φ) / (g² + 1 − 2g·cos φ).
    pub fn image_rejection_db(&self) -> f64 {
        let (ii, qq, _) = self.all.spread();
        let (g, cos) = ((ii / qq).sqrt(), self.phase_rad().cos());
        10.0 * ((g * g + 1.0 + 2.0 * g * cos) / (g * g + 1.0 - 2.0 * g * cos)).log10()
    }

    /// What [`Stats::image_rejection_db`] reads on average for white noise of so many samples
    /// from two perfect branches, by chance alone: the image is then 1/(2n) of the signal.
    /// No radio's image below this can be seen in the block.
    pub fn image_floor_db(&self) -> f64 {
        10.0 * (2.0 * self.all.n as f64).log10()
    }

    /// Low bits that are 0 in every sample: the shift that brings the radio's word down to the
    /// bits it uses. `None` if every sample is 0.
    pub fn idle_low_bits(&self) -> Option<u32> {
        (self.bits != 0).then(|| self.bits.trailing_zeros())
    }

    /// Samples with I or Q at the end of the 12-bit range or beyond it, `shift` (0 to 4) low
    /// bits dropped.
    pub fn at_rails(&self, shift: u32) -> u64 {
        self.rails.get(shift as usize).copied().unwrap_or(0)
    }

    /// The whole windows of [`WINDOW`] samples, in order.
    pub fn windows(&self) -> &[Sums] {
        &self.windows
    }

    /// Where a window's level is at least `db` away from the one before it: the window's first
    /// sample and the change in dB. A jump inside a window can show as two smaller ones.
    pub fn steps(&self, db: f64) -> Vec<(usize, f64)> {
        self.windows
            .windows(2)
            .enumerate()
            .filter_map(|(k, w)| {
                let change = w[1].level_dbfs(0) - w[0].level_dbfs(0);
                (change.abs() >= db).then_some(((k + 1) * WINDOW, change))
            })
            .collect()
    }
}
