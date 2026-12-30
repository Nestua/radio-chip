# Gate journal: OFDM receiver after acquisition

Block: channel estimation, pilot tracking, equaliser, soft demapper and the decode of SIGNAL and
DATA down to the PSDU (R0-09), IEEE 802.11-2020 §17.3. Model: `crates/radio-phy/src/rx_ofdm.rs`,
float. Mirror of `ppdu.rs` (R0-06); feeds `viterbi.rs` (R0-10); fed by `rx_front.rs` (R0-08).

## 2026-11-19 · G0 · definitions

- **Input:** the stream after the front's CFO correction, and `fft_start`: the first sample of
  T1's FFT window, back-off included (`Acquisition::fft_start`). Symbol i after the long
  training field (0 = SIGNAL) has its window at `fft_start + 128 + 16 + 80·i`.
- **Channel estimate:** least squares on the 52 used subcarriers,
  H(k) = (T1(k) + T2(k)) / (2·L(k)). No smoothing across subcarriers.
- **Pilots:** P(k) = Z(k)·H*(k)·s(k) at k = −21, −7, 7, 21, with s the transmitted ±1 (pilot
  base × polarity p_i; SIGNAL uses p_0).
- **Timing tracker** (sample-clock offset). Each symbol's pilots measure the slope of the
  phase across the subcarriers left after the predicted slope is removed: a least-squares fit
  over the pairs ±21 and ±7. A pair's weight is the harmonic combination of the channel gains
  |H|² at its two pilots (one weak pilot makes the pair worthless), and the same gains give
  the measurement's variance against a flat channel of the same mean gain; a measurement more
  than three times worse than nominal is not used (`TIMING_MAX_VARIANCE`). A clock offset makes the slope grow
  linearly, slope(t) = rate·t, t in symbols from the middle of the long training field (1.4
  for SIGNAL). The measurement also has a part that does not grow: the channel estimate's own
  noise on the four pilots looks like a constant slope, about 0.1 samples at the sensitivity
  limit. The tracker therefore fits measured(t) = offset + rate·t by recursive least squares
  and removes only rate·t from the data. When the slope left in the window passes half a
  sample, the FFT window moves by one sample for the next symbol.
- **The tracker's prior:** the offset's is flat; the rate's is ±40 ppm around zero when nothing
  is known (`Tracking::default`), ±2 ppm around the clock offset the front's CFO implies when
  it is given (`Tracking::from_clock_offset`), with 0.016 rad per subcarrier assumed for one
  measurement (`TIMING_MEASUREMENT_STD`: what it is at the sensitivity limit, 0.0155 measured
  at 3.5 dB).
- **CFO to clock offset:** both ends derive carrier and sample clock from one oscillator
  (§17.3.9.5–6 for the transmitter; our receiver by design), so a transmitter p ppm fast is
  also p·10⁻⁶·fc high: ppm = +CFO / carrier · 10⁶.
- **Common phase:** φ = ∠Σ P(k)·e^(−j·k·slope), removed from every data subcarrier.
- **Equaliser:** point(k) = Z(k)·H*(k)·e^(−j(φ + k·slope)) / (|H(k)|²·K_MOD), on the integer
  grid of the mapper (±1, ±3, ±5, ±7). Weight w(k) = |H(k)|² over the mean |H|² of the 52 used
  subcarriers.
- **Demapper:** per axis, positive = bit 0, unit = half the minimum distance. First bit −v;
  then each further bit folds the axis: |v| − 2 for 16-QAM; |v| − 4, then ||v| − 4| − 2 for
  64-QAM. This is the max-log metric near the decision boundaries and smaller in magnitude
  away from them.
- **Soft value:** round(metric · w · soft_max / clip), saturated to ±soft_max; 7 and 1.5 by
  default, the Viterbi decoder's contract (`viterbi.md`). Rounding is half away from zero.
- **Deinterleaving** per symbol, depuncturing and decoding by R0-10 with the termination at
  16 + 8·LENGTH + 6.
- **SIGNAL:** even parity over the first 17 bits; RATE must be one of the eight; LENGTH 1…4095.
  The reserved bit is not checked.
- **Scrambler seed:** from the first seven decoded bits of SERVICE (they are zero before
  scrambling). An error there loses the frame.

Not in this block yet: fixed point (G2), channel-estimate smoothing, decision-directed
tracking, a SIGNAL plausibility check beyond parity, anything for HT/HE.

## 2026-11-19 · G1 · float receiver

**References we did not write**
| # | Reference | Test (`tests/g1_rx_ofdm.rs` unless stated) |
|---|---|---|
| 1 | The standard's own waveform: the 881 printed samples of Annex I.1 (Tables I-22…I-30) decode to its PSDU, 36 Mb/s, 100 octets, at window back-offs 0, 2, 4, 8, 15 | `g1_annex_i1::annex_waveform_decodes` (local fixture, `--ignored`) |
| 2 | The transmit chain (gated against Annex I.1 and OpenOFDM): 194 clean frames, all eight rates, 1 to 4095 octets, four back-offs, random seeds | `every_rate_and_length_comes_back` |
| 3 | The max-log metric by brute force over the constellation | `demapper_against_brute_force_max_log`, `demapper_inverts_the_mapper` |
| 4 | Textbook symbol error rates in AWGN with the true channel | `equaliser_error_rate_with_the_true_channel_is_the_textbook_one` |
| 5 | Textbook loss of a two-symbol least-squares estimate: error vector 1.5 σ², 1.76 dB | `least_squares_estimate_raises_the_error_vector_by_1_76_db` |
| 6 | CommPy's soft-decision Viterbi BER (black box, ADR 0005) through demapper, deinterleaver, depuncturer and decoder | `coded_bit_error_rate_matches_commpy` |
| 7 | A known residual CFO: the common phase reported per symbol | `pilots_track_a_residual_frequency_offset` |
| 8 | A known sample-clock offset: the timing drift reported per symbol | `pilots_track_a_sample_clock_offset`, `timing_loop_from_zero_has_no_standing_error`, `window_follows_a_drift_longer_than_the_guard_interval` |
| 9 | A symbol built in the frequency domain with a known slope and common phase, on a channel with two pilots in a null and two of unequal gain | `slope_and_phase_on_unequal_pilots` |
| 10 | A channel estimate tilted by 0.3 samples on the four pilots only: a constant slope the data do not have | `a_slope_only_the_pilots_have_is_not_applied_to_the_data` |
| 12 | A channel with nulls at one pilot of each pair (three taps with zeros towards subcarriers +7 and −21), against the same receiver without the tracker | `a_weak_pilot_makes_its_pair_worthless` |
| 11 | Physics of a clock offset: a tone through `resample(+p)` is p·10⁻⁶ higher, so a fast transmitter is also high in carrier | `clock_offset_and_carrier_offset_have_one_sign` |

This closes the receive half of the R0 exit gate on a clean channel: the model decodes the
standard's worked example from the standard's own samples.

**Evidence** (`cargo test --release -p radio-phy --test g1_rx_ofdm -- --nocapture`: 19 tests
pass; `g1_annex_i1 -- --ignored` with the local fixture: 5 pass; this entry's pull request is
the commit)
- Demapper: same decision as max-log on every point of a 145 × 145 grid, never more confident;
  equal to it on all metrics for BPSK and QPSK, 61 % for 16-QAM, 55 % for 64-QAM.
- Symbol errors with the true channel: +0.19, −1.15, +0.63, +0.76 σ from theory (BPSK 6 dB,
  QPSK 9 dB, 16-QAM 16 dB, 64-QAM 22 dB).
- Error vector with the receiver's estimate: 1.498, 1.509, 1.502, 1.505 σ² (theory 1.5).
- Coded BER, fine soft values, true channel:

  | Rate | Eb/N0 | Ours | CommPy |
  |---|---|---|---|
  | 1/2 | 1.5 dB | 1.506·10⁻² | 1.520·10⁻² ± 0.05 |
  | 1/2 | 2.5 dB | 1.47·10⁻³ | 1.62·10⁻³ ± 0.13 |
  | 3/4 | 3.0 dB | 6.14·10⁻³ | 6.59·10⁻³ ± 0.36 |
  | 3/4 | 4.0 dB | 2.8·10⁻⁴ | 3.9·10⁻⁴ ± 0.7 |

- Residual CFO of 700 and −1900 Hz over 57 symbols at 54 Mb/s: common phase within 0.004 and
  0.011 rad of 2π·f·Δn/fs; the same frame is lost without pilot tracking.
- Sample-clock offset of ±40 and +13 ppm, 4095 octets at 6, 24 and 54 Mb/s, the tracker
  started 0.2 ppm off: all decoded; the tracked drift (up to ±4.38 samples over 1367 symbols,
  with window moves) within 0.003 samples of ppm·Δn; lost without the tracker. Started from
  zero, 6 and 24 Mb/s still decode.
- Started from zero at +40 ppm: the estimate is off by at most 0.054 samples in the first 200
  symbols and by 0.0003 after 700.
- The window move: within the standard's limits (±40 ppm, 4095 octets) the drift stays under
  4.4 samples, and a window with a back-off decodes clean frames without moving. Its gate is
  therefore ten times the worst case: ±400 ppm over 5.5 ms, 43.7 samples of drift, decoded.
- Slope and common phase on unequal pilots: the measurement is 0.029452 for a true slope of
  0.029452; with that slope removed, the phase is 0.399999 for 0.4 and every point is within
  0.02 of the grid.
- A slope only the pilots have (reference 10): the tracker puts 0.02951 of a 0.02945 tilt
  into its offset, applies at most 0.0006 samples of drift, and the 54 Mb/s frame has no bit
  error; from a clock offset of 0, none at all.
- Nulls at one pilot of each pair (reference 12), 6 Mb/s at 8 dB, 120 frames: 0 lost started
  from the CFO, 5 from zero, 0 without the tracker.
- The sign of the CFO-to-clock-offset rule (`clock_offset_and_carrier_offset_have_one_sign`):
  a 1 MHz tone through `resample(+1000 ppm)` comes out at 1 001 000.0 Hz, so a transmitter
  that is fast is also high; a 54 Mb/s frame with a fixed tracker decodes with +40 ppm and
  not with −40.
- Hostile arguments (`hostile_arguments_do_not_panic`): window starts and shifts beyond any
  stream, lengths no SIGNAL can carry, a symbol of the wrong size, senseless soft settings:
  errors, never a panic or an overflow (under `cargo test`, as `scripts/check.sh` runs it,
  overflow checks are on; the `--release` command above has them off).
- Soft-value contract: a noiseless BPSK point on a mean-gain subcarrier is ±5, 1.5 and beyond
  ±7, weight 0 gives 0 (`soft_value_contract`), and the values come back in coded order.
- Channel-state weights: two equal paths two samples apart (nulls near k = ±16), 12 Mb/s at
  7 dB: 1 of 150 frames lost; 130 of 150 without the weights (mutation).
- Through the float front (acquisition, CFO correction) at every modulation, AWGN and TGn D:
  `through_the_front_and_a_channel`.

**Mutations** (`rx_ofdm.rs`, one at a time; every one fails the tests named)
| Mutation | Fails |
|---|---|
| estimate from T1 only | error vector |
| sign of bit 0 | 8 tests |
| last fold of 64-QAM | 5 tests |
| deinterleaving direction | 6 tests |
| pilot base signs ignored | CFO tracking, through the front |
| pilot polarity ignored | 3 tests |
| no channel-state weights | notched channel (130 of 150 frames lost) |
| weights not normalised | CommPy BER |
| symbol start without the guard interval | 5 tests |
| termination without the tail | 4 tests |
| no parity check | SIGNAL errors |
| LENGTH MSB first | 5 tests |
| octets MSB first | 3 tests |
| grid without K_MOD | true-channel error rate, all rates, through the front |
| soft scale ignores the clip | CommPy BER, soft-value contract |
| no derotation; derotation sign | CFO tracking, through the front |
| the fit's gain sign | 6 tests |
| covariance never shrinks | SFO tracking, no standing error |
| time counted from SIGNAL instead of the training field | SFO tracking, unequal pilots, long drift |
| slope not applied to the data | sign of the rule, SFO tracking, unequal pilots |
| window's move left out of the prediction; window moves the wrong way | SFO tracking, no standing error, long drift |
| no window move | long drift |
| drift per symbol computed for 64 samples instead of 80 | SFO tracking, unequal pilots, long drift |
| a fixed tracker that learns | sign of the rule |
| inner pilot pair ignored | unequal pilots |
| the offset removed from the data as well; the innovation without the offset; the offset never updated; the CFO's prior as wide as none | a slope only the pilots have |
| every measurement at the nominal variance; no rejection of worthless measurements; a pair's weight as the sum of its gains | a weak pilot |

The last row is the tracker's point, and its first mutation run left three of those four
alive: nothing tested that a slope which only the pilots have stays out of the data.
`a_slope_only_the_pilots_have_is_not_applied_to_the_data` was written for them (reference 10:
a channel estimate tilted on the pilots alone; the data must decode with no drift applied).

**What was wrong first, and what showed it**
- *A test's theory.* The first form of reference 5 expected the 1.76 dB in BPSK hard
  decisions. It is not there: an amplitude error of the estimate cannot move a BPSK point
  across its only boundary (measured 0.3 dB). The loss is in the error vector.
- *A test's bookkeeping.* The first form of reference 6 counted errors after the
  descrambler. One error in the seven seed bits loses the whole frame, which inflated the BER
  by half. It now compares the decoder's output with the transmitter's scrambled bits.
- *The sign of the clock offset.* The first version took ppm = −CFO/carrier, and `rxper`
  built its frames with the same wrong sign, so every test and report agreed. The pre-PR
  reviewer derived the sign from `resample` itself; with the physical pairing the hinted
  start lost 186 of 300 frames where a start from zero lost 92. Fixed, with a test from
  physics rather than from our own scenario. (`channel::resample`'s comment said "receiver
  clock fast" for what is a fast transmitter; corrected.)
- *The timing loop.* The first tracker was a proportional-integral loop on the measured
  slope. It lost 30 to 40 % more frames than no tracker at 0 ppm at the low rates, whatever
  its gains. The cause is not loop noise: the channel estimate's noise on the four pilots is a
  constant slope for the whole frame (0.11 samples RMS at 3.5 dB), the loop converged onto it,
  and applied it to all 48 data subcarriers. The tracker now fits offset + rate·t and removes
  only the drift. A frozen loop cost nothing, which separated the cause.
- *A measurement trusted when it was worthless.* The second review built a channel with a
  null at one pilot of each pair: the tracker lost 458 of 600 frames (6 Mb/s, 6 dB) that a
  receiver without it decoded, and in TGn D at 6 Mb/s it cost 12 % of frames. The pair
  weights were the pilots' own (noisy) magnitudes and cancelled out of the fit, so every
  measurement entered at the same variance. They are now the channel gains, and they set
  the variance.
- *Panics.* The reviewer found overflow and index panics on arguments no caller should
  pass (a start of `usize::MAX`, a symbol with 7 points, a negative `soft_max`); fixed and
  gated.

## 2026-11-19 · measurements · the whole float receiver through the channel simulator

`rxper` (`crates/radio-tools/src/bin/rxper.rs`): float front (acquisition, CFO correction), then
this receiver. Each frame has a clock offset between the two ends, uniform in ±40 ppm, which
sets its CFO (±232 kHz at 5.8 GHz) and its sample-clock offset; the timing tracker starts from
the front's CFO. 1000-octet PSDUs (the frame of the standard's sensitivity requirement,
§17.3.10.2). SNR over the whole sampled band. Report: `reports/rx_ofdm_per.txt`.
These are measurements of the model, not gates: nothing outside the model confirms a PER curve
yet (R1's captures and an outside receiver on the same samples will).

**SNR at 10 % PER, dB** (300 frames per point in AWGN, 200 in TGn; a new static channel per
frame; crossings interpolated on 1 dB and 3 dB grids, so ±0.2 dB at best)

| Rate | AWGN, 4-bit soft | AWGN, fine soft | TGn B, 4-bit | TGn B, fine | TGn D, 4-bit | TGn D, fine |
|---|---|---|---|---|---|---|
| 6 Mb/s | 3.5 | 3.4 | 10.2 | 9.7 | 7.9 | 7.9 |
| 9 Mb/s | 4.4 | 4.3 | 15.7 | 14.2 | 14.7 | 11.7 |
| 12 Mb/s | 6.8 | 6.7 | 13.3 | 13.2 | 12.1 | 11.9 |
| 18 Mb/s | 8.7 | 8.6 | 18.6 | 17.8 | 18.0 | 15.6 |
| 24 Mb/s | 11.6 | 11.3 | 19.3 | 19.2 | 17.0 | 16.9 |
| 36 Mb/s | 14.6 | 14.5 | 23.2 | 22.2 | 22.9 | 21.1 |
| 48 Mb/s | 18.9 | 18.5 | 25.9 | 25.8 | 24.7 | 24.2 |
| 54 Mb/s | 19.9 | 19.7 | 28.3 | 28.0 | 28.0 | 26.5 |

- In AWGN the Viterbi decoder's 4-bit soft values (clip 1.5) cost 0.1 to 0.4 dB.
- In fading they cost 0.8 to 3.0 dB at 9, 18 and 36 Mb/s in both channels and 1.5 dB at
  54 Mb/s in TGn D (0.3 dB in TGn B); 0.5 dB or less at the rate-1/2 and rate-2/3 modes. The
  weights |H|² spread the soft values over more than four bits hold: weak subcarriers round
  to 0 (erasures) and strong ones clip, and a rate-3/4 code has no redundancy to spare. This
  is open question 1 of `viterbi.md`, answered: the format has to be chosen again on the whole
  receiver in fading.

**Soft-value formats** (`rxper soft`, `rxper soft2`; `reports/rx_ofdm_soft.txt`,
`rx_ofdm_soft2.txt`; 200 and 300 frames per point). Loss against fine soft values (8 bits,
clip 6) at 10 % PER: the worst of the eight rates in each channel, and where a format is in
both runs, the worse of the two.

| Format (bits / clip) | Step | AWGN | TGn B | TGn D |
|---|---|---|---|---|
| 4 / 0.75 | 0.11 | 0.97 dB | 0.43 dB | 0.78 dB |
| 4 / 1 | 0.14 | 0.77 | 0.62 | 1.23 |
| 4 / 1.5 (today) | 0.21 | 0.39 | 1.40 | 3.03 |
| 4 / 3 | 0.43 | 0.52 | no crossing | no crossing |
| 5 / 1 | 0.067 | 0.72 | 0.20 | 0.30 |
| 5 / 1.5 | 0.10 | 0.35 | 0.36 | 1.03 |
| 5 / 2 | 0.13 | 0.15 | 0.62 | 0.88 |
| 5 / 3 | 0.20 | 0.16 | 0.96 | 2.53 |
| 6 / 1.5 | 0.048 | 0.37 | 0.03 | 0.26 |
| 6 / 2 | 0.065 | 0.13 | 0.23 | 0.22 |
| 6 / 3 | 0.097 | 0.14 | 0.28 | 1.04 |
| 6 / 6 | 0.19 | 0.16 | 0.83 | 2.50 |

- Fading needs a small step: the weak subcarriers' values must not round to 0. AWGN needs
  the clip at 1.5 or more for 16- and 64-QAM. Four bits cannot have both, five nearly; six
  bits with a clip of 2 is the first format within about 0.25 dB everywhere (clip 1.5:
  0.4 dB, in AWGN).
- These figures rank the formats and no more. Single cells differ by up to 0.3 dB between
  the two runs, and "losses" as low as −0.2 dB occur: that is the noise of 200 to 300
  frames per point with crossings interpolated on 1 and 3 dB grids. The G2 decision needs
  the paired method of `g2 viterbi` on this receiver.
- Six-bit soft values widen the decoder's path metrics from 9 to 11 bits (2·24·31 < 2¹¹).
- Not tried: a format with less dynamic range to cover (weights limited or compressed) at
  four or five bits.

**Sample-clock offset** (40 frames per cell, high SNR): with the tracker, started from the CFO
or from zero, no frame is lost at any length, rate or offset up to ±40 ppm. Without it, every
1000-octet frame at ±40 ppm is lost at 6 and 54 Mb/s and half of them at 24 Mb/s, and 37 to 40
of 40 of the 4095-octet frames from ±10 ppm.

**What the tracker costs and saves** (1000 frames per cell near 10 % PER; frames lost; within
each half of a row the receivers saw the same frames)

| Operating point | ±40 ppm: from the CFO | from zero | no tracker | 0 ppm: from the CFO | from zero | no tracker |
|---|---|---|---|---|---|---|
| AWGN, 6 Mb/s, 3.5 dB | 116 | 149 | 716 | 110 | 128 | 108 |
| AWGN, 24 Mb/s, 11.5 dB | 127 | 143 | 512 | 109 | 116 | 111 |
| AWGN, 54 Mb/s, 20 dB | 104 | 260 | 544 | 105 | 108 | 104 |
| AWGN, 54 Mb/s, 35 dB | 0 | 0 | 153 | 0 | 0 | 0 |
| TGn D, 6 Mb/s, 8.5 dB | 108 | 221 | 583 | 111 | 117 | 110 |
| TGn D, 12 Mb/s, 12.5 dB | 78 | 159 | 414 | 71 | 74 | 72 |
| TGn D, 48 Mb/s, 24.5 dB | 120 | 212 | 401 | 112 | 115 | 112 |
| TGn D, 54 Mb/s, 28.5 dB | 71 | 208 | 447 | 77 | 76 | 77 |

- Started from the CFO, the tracker costs nothing at 0 ppm (−2 to +2 frames in 1000 against
  no tracker), and with a clock offset it loses what the same receiver loses at 0 ppm (−6 to
  +18 frames; different frames, so within their noise).
- Started from zero with a clock offset it loses 16 to 156 frames in 1000 more than from the
  CFO: it has to learn the rate from the frame itself, and it is cautious about its
  measurements. The start from the CFO is the designed mode; the start from zero is what is
  left when the carrier is unknown, and it still saves most of what no tracker loses.
- The proportional-integral loop this replaced lost 153 where no tracker lost 108 (AWGN,
  6 Mb/s, 0 ppm, 1000 paired frames) and 142 against 110 in TGn D. Those figures are from the
  run before the change and are in no committed report; the scratch control that separated
  the cause (97 lost without a loop, 97 with the loop frozen, 145 with it running, 1000
  frames) is not committed either.
- The tracker before the second review's fix (measurements at equal variance) lost 129
  against 110 in TGn D at 6 Mb/s and 0 ppm; with the variance from the channel gains, 111.

**Open questions**
1. Answered 2026-11-19 (entry "decisions" below): six bits with a clip of 2 is the working
   format; a full G2 sweep confirms or corrects it.
2. The tracker's constants (the measurement's assumed deviation, the ±2 ppm of the CFO's
   clock offset, the rejection at three times the nominal variance) were set by reasoning and
   one test, not swept. Two known weaknesses:
   - a transmitter that does not derive carrier and clock from one oscillator breaks the
     start from the CFO, and the tracker then needs hundreds of symbols to outweigh its prior;
   - started from zero in a channel with a null at one pilot of each pair, the tracker still
     loses frames a receiver without it decodes (`a_weak_pilot_makes_its_pair_worthless`: a
     few in 120): the estimate's own noise makes a null's gain look larger than it is, so the
     variance computed for the measurement is too small. A noise estimate would fix it; the
     front has none yet. Started from the CFO it loses none there.
3. The scrambler seed is a single point of failure: one error in seven bits loses the frame.
   The standard gives no protection; a receiver can at best check the result against the
   reserved SERVICE bits (9 zeros).
4. No smoothing of the channel estimate: 1.76 dB of error vector is left on the table in flat
   channels. Smoothing trades it against delay spread; a G2 question with TGn E and F.
5. The demapper's closed form is below the max-log metric away from the boundaries (16- and
   64-QAM). Its cost has not been separated from the quantisation's.
6. The reserved SIGNAL bit and implausible LENGTH values are not used to reject a false
   SIGNAL: parity alone passes half of all noise.
7. Fixed point (G2) for every step of this block.

## 2026-11-19 · decisions · the founder on the soft-value format

- **Six bits with a clip of 2 is the working soft-value format** for the fixed-point receiver
  (R0-09 G2), replacing four bits with a clip of 1.5. Reason: the measurements above (0.8 to
  3.0 dB lost at 9, 18 and 36 Mb/s in TGn B and D with four bits).
- It is a working format, not a G2 result: the evidence is a ranking on 200 to 300 frames per
  point. R0-09 G2 runs the full sweep (thousands of frames, AWGN and TGn B, D, E, the eight
  rates, 4, 5 and 6 bits). If five bits hold the budget the question returns to the founder
  with those figures.
- Cost accepted: the decoder's path metrics widen from 9 to 11 bits. No decoder RTL exists
  yet, so nothing is rewritten.
- `SOFT_BITS`, `SOFT_CLIP` and `METRIC_BITS` in the model change with R0-09 G2, behind their
  own gates (the Viterbi G2 of `docs/gates/viterbi.md` is rerun at the new widths), not with
  this note.

## 2026-11-19 · G0 · R0-09 G2, stage A: the receiver's data path in integers

Model: `crates/radio-phy/src/rx_ofdm_fixed.rs` (`FixedOfdmConfig`). Stage A is the data path
from the FFT to the soft values; the timing tracker's arithmetic (a recursive least-squares
fit with a division per symbol) stays in float behind an integer interface and is stage B.
**Budget:** the whole fixed receiver within 0.2 dB of the float one at 10 % PER, every rate,
AWGN and TGn B, D, E, on the same ADC samples (`docs/testing.md`, G2).

The float receiver divides every data point by |H|² and multiplies the metric by the weight
|H|²/mean. The two cancel; the integer path never divides per subcarrier:

| Step | Arithmetic | Width (parameter) |
|---|---|---|
| Input | the front's CFO-corrected samples, `in_bits`, shifted left by `in_shift` into the FFT word | Z = 12, shift 2 |
| FFT, 64 points | radix 2, decimation in time, twiddles e^(−j2πk/64) in Q(T, T−2) (the transmit ROM conjugated), every butterfly output narrowed to W bits half to even with saturation; three of the six stages halve (`fft_halve`), so a bin is the float FFT's over 8 | W, T |
| Channel | Hs(k) = L(k)·(T1(k) + T2(k)) = 2·H(k), exact, W + 1 bits | — |
| Products | u(k) = Z(k)·Hs*(k), g(k) = \|Hs(k)\|², both shifted right by one per-packet shift chosen so that the largest g of the 52 fits U − 1 bits, half to even | U |
| Pilots | p = ±u at −21, −7, 7, 21 (base × polarity) | U |
| Tracker (stage B: float) | takes the four p and their g; gives the slope θ as a P-bit phase per subcarrier and the window's move | P of the front's NCO |
| Common phase | φ = angle of Σ p·e^(−j·k·θ) by the front's CORDIC (A bits, widened to P) | the front's N, W_c, A |
| Rotation | v(k) = u(k)·e^(−j(φ + k·θ)) with the front's rotator (table of 2^L entries, Q-bit amplitude), narrowed back to U bits | the front's L, Q |
| Demapper | per axis on v: first bit −v; then \|v\| − t₄, \|\|v\| − t₄\| − t₂ with the thresholds t_c = κ_c·g(k), κ_c = c/(2·√E) (E the constellation's mean energy: 1/√10 for 16-QAM; 4/(2√42) and half of it for 64-QAM), κ in C fractional bits | C |
| Scale | once per packet and modulation: n = bit length of Σg, q = ⌊A·2ⁿ / Σg⌋ with A = round(2·√E·52·soft_max/clip·2^F); soft = sign·⌊(\|m\|·q + half) / 2^(n+F)⌋, saturated to ±soft_max (half away from zero, the float contract) | F |
| Deinterleave, depuncture, decode | as the float receiver (R0-10) | soft format |

Why it is the same receiver: with Hs = 2H the float point is 2√E·u/g and its weight g/ḡ,
ḡ = Σg/52, so metric × weight × soft_max/clip = (2√E·52·soft_max/clip)·m/Σg with m the
demapper's value on v and the thresholds scaled by g. One division per packet and
modulation (two per frame: SIGNAL's BPSK and the data's) replaces 48 per symbol.

**Gates:** `tests/g2_rx_ofdm.rs`. (1) The integer FFT against the float FFT of the same
samples, and exact on inputs whose transform is known by hand. (2) With wide words the soft
values equal the float receiver's. (3) With the default words every rate decodes, through a
notched channel too, and the standard's printed waveform decodes where the local fixture
is present. (4) The loss at 10 % PER and the sweep that chose each width:
`rxper fixed`, a report.

**Not in stage A:** the tracker in integers; channel-estimate smoothing; the DC removal in
front of the decoder (`rx_front.md`, 2026-11-19: its first numbers); the Viterbi decoder at
the new soft format (R0-10's G2 is rerun when `softg2` has confirmed it).

## 2026-11-19 · G2 · stage A: the integer data path against the float receiver

Commits 3965195 (model, gate), f37f56a and the one carrying this entry (measurements).
Commands: `cargo test -p radio-phy --test g2_rx_ofdm` (14 pass);
`cargo test -p radio-phy --test g1_annex_i1 -- --ignored` (the standard's printed waveform,
local fixture: decodes through `decode_ppdu_fixed` to the annex's message);
`rxper fixedw 2000` → `reports/rx_ofdm_fixedw.txt`; `rxper fixed 2000` →
`reports/rx_ofdm_fixed.txt`.

**Outside references.** The FFT is checked on inputs whose transform is known by hand (a
constant, an impulse, the alternating sequence, (−j)ⁿ → bin 48, ties, saturation) and against
the float transform; the receiver against the float receiver (itself G1 against the
standard's Annex I waveform) and, where the fixture is present, against that waveform
directly.

**The gate bites.** 31 mutations of `rx_ofdm_fixed.rs`, one at a time, each restored with
`cp` and `touch`; every one fails at least one test of `g2_rx_ofdm`. They are: twiddle sign; no stage halved; ties
rounded up; ties rounded down; FFT word not saturated; L(k) ignored; T2 not used; u not
conjugated; the packet shift one short; no packet shift; pilot polarity ignored; pilot base
ignored; slope sign on the pilots; common phase not removed; slope not removed from the
data; angle not widened to the phase word; threshold twice too large; centre threshold not
halved; fold without magnitude; first-bit sign; scale over 48 instead of 52; soft value
truncated; soft value not saturated; not deinterleaved; window moves the wrong way; window
never moves; input shift ignored; rotation not narrowed back; Q of BPSK demapped; the gain
of bin 0 used for every threshold; window moves one way only. One survived at first — "the
window never moves" — because no test ran long enough for the window to walk; the test
`the_window_walks_over_a_drift_longer_than_the_guard_interval` was added and kills it, and
"the window moves one way only" after it.

*After the review (2026-11-20).* Those 31 were faults of the architecture; the reviewer's
own 33 were faults of the bits — a rounding, a saturation, a default width — and 20 of them
passed, because the gate compared with float at wide words and only decoded at the default
ones. Added: `the_default_words_bit_for_bit` (a pin: hashes of the soft values and phases
of five frames, two soft formats, one frame with its data four times louder than its
training field), `the_constants_worked_by_hand` (κ and A against values worked outside the
model), `wide_words_with_a_slope_on_unequal_pilots_and_with_the_loops_off`,
`samples_outside_the_input_width_saturate`, `the_common_phase_log_is_the_float_receivers`,
`the_window_stays_when_the_timing_loop_is_off`, `a_channel_with_an_impossible_shift_is_refused`
(14 tests). Of the reviewer's survivors rerun, with the four default widths and two guards
(27 mutations), 24 now fail a test. Three do not, and are recorded as not pinned:
"gain not saturated" (the packet shift leaves the largest gain inside the word; only a
round-up to exactly 2^(U−1) could reach the saturation); "rotator output not saturated" (a
value that large saturates the soft value either way, and the model's mutant does not wrap
as hardware without the saturation would); "soft value half up on the signed value" (differs
from half away from zero only on an exact tie, one in 2^(n+F) values). The RTL's G3 on whole
vectors is where these three get pinned or shown unreachable.

**Constants for the ROM** (C = 10, F = 4; `threshold_constant`, `scale_constant`):
κ: 16-QAM c = 2 → 324; 64-QAM c = 4 → 316, c = 2 → 158. A at six bits, clip 2: BPSK 25792,
QPSK 36475, 16-QAM 81561, 64-QAM 167151 (at four bits, clip 1.5: 7765, 10982, 24556, 50325).

**Open, found by the review, for stage B:**

- The rotator's table is addressed by the phase's top L bits, truncated (the front's NCO,
  whose RTL and vectors exist, so it is not changed here). In the data path that is a mean
  turn of −π/512 on the data and, once θ is not zero, a common phase read π/512 = 0.006 rad
  low (the phase-log test shows exactly this step and allows for it). Half an address added
  to the phase before the table would remove both; whether it is the few frames that
  L11 Q14 recovers is to be measured when stage B reruns the reports.
- The slope's conversion to θ and the tracker call libm (`cos`, `sin`, `atan2`): a
  last-bit difference between platforms could move θ by one unit, which would matter for
  vectors regenerated in CI. Stage B puts the tracker in integers.
- A `FixedChannel` built by hand with a shift no estimate can produce panicked in a debug
  build (a shift wider than the word); refused now, with a test.
- A clip that is not a positive number gives a scale of 0, every soft value an erasure
  (the float receiver saturates instead); documented on `scale_constant`.

**Measurement set-up.** The same frames for every receiver: the float front acquires and
corrects, the corrected stream is scaled to −12 dBFS RMS and quantised to 12 bits
(full scale 2048), and *every* receiver, the float one too, decodes those samples; soft
values six bits with a clip of 2 (the working format). 1000-octet frames, 2000 per point,
clock offset uniform in ±40 ppm.

**Loss at 10 % PER, integer data path − float** (`reports/rx_ofdm_fixed.txt`; default widths
W16 s2 T12 U16 C10 F4, the front's rotator L9 Q11 and CORDIC N16; dB, + is a loss):

| Rate, Mb/s | AWGN | TGn B | TGn D | TGn E |
|---|---|---|---|---|
| 6 | −0.00 | +0.00 | −0.01 | −0.00 |
| 9 | −0.00 | +0.00 | +0.01 | −0.00 |
| 12 | −0.00 | +0.00 | −0.01 | −0.01 |
| 18 | −0.01 | +0.04 | +0.00 | +0.01 |
| 24 | −0.01 | +0.00 | +0.01 | −0.00 |
| 36 | +0.02 | +0.10 | +0.03 | +0.01 |
| 48 | +0.03 | +0.05 | +0.01 | +0.02 |
| 54 | +0.01 | +0.02 | +0.01 | +0.00 |

The worst cell is +0.10 dB (TGn B, 36 Mb/s); the budget is 0.2 dB. **Stage A's data path
adds no loss that 2000 frames per point resolve.** How far that goes:

- A single cell is not resolved below about 0.1 dB in fading. At the worst cell the PERs at
  23.5 dB are 0.099 and 0.100 — two frames — on a curve of about 30 frames per dB there, so
  the whole budget is about six frames; the report prints PER to three decimals and no
  counts of the frames on which the receivers disagree, so a paired test per cell cannot be
  made from it. The sum can: frames lost, integer minus float, over all the grid points of a
  channel: AWGN +72 of 112 000, TGn B +46 of 112 000, TGn D +42 of 112 000, TGn E +2 of
  144 000. A mean cost of a few hundredths of a dB at most.
- **This is the data path's share, not G2 passed.** The float receiver it is compared with
  already has the six-bit soft values with a clip of 2; G0's budget is for the whole fixed
  receiver against float with fine soft values, and the format's own loss (next entry: up
  to +0.32 dB) adds to this one.
- One input level, −12 dBFS, set from each frame's own power. The level test of the gate
  (−3 to −40 dBFS) has no noise. The reviewer's paired check (AWGN, 54 Mb/s, 19 dB, 600 to
  2000 frames per level, not a committed report) found no difference from −5 to −42 dBFS
  and the integer path losing on its own below: 1461 against 1514 frames decoded of 2000 at
  −45 dBFS, 1147 against 1233 at −48. The lower edge is to be measured with the gain
  control in front (stage B, R0-07e's open item).
- Not covered: the tracker's arithmetic and the slope's conversion to θ (float here, stage
  B); the front in integers on the same frames (the front here is the float one; its own
  G2 is in `rx_front.md`).

**Widths** (`reports/rx_ofdm_fixedw.txt`: frames lost of the same 2000 at seven scenes, one
width changed per column).

- With every width far beyond need the integer path loses what the float receiver loses
  (186/186, 188/189, 233/233, 195/195, 141/141 frames; 0 at 35 and 45 dB). The
  architecture — no division per subcarrier, thresholds scaled by g, one division per
  packet — costs nothing measurable.
- The default's few extra frames at 54 Mb/s (196 against 189 in AWGN, 203 against 195 in
  TGn D, 144 against 141 in TGn E) go with the rotator table: with L11 Q14 the counts are
  193, 195, 141. In dB at 10 % PER the wider table changes nothing that the grid resolves
  (third column of `rx_ofdm_fixed.txt`: within 0.03 dB of the default except TGn B 48 Mb/s,
  −0.03 against +0.05; TGn B 36 Mb/s stays +0.10). **The shared table L9 Q11 stays**; a
  second table for the data path is not bought by these numbers.
- Too narrow: products of 10 bits (U10: 270 against 203 in TGn D, 255 against 144 in TGn E,
  34 frames lost at 45 dB); an FFT word with less than two bits above the input after the
  shift (W14 s2 and W16 s4: 32–33 frames lost at 45 dB in TGn E — saturation on a strong
  signal; the default leaves two); C6 (216 against 196 in AWGN); L7 (229).
- No difference found, so candidates for narrowing when area is counted (ADR 0008): W15,
  T10, U14, F0, N10–N12. Not narrowed now: each is within the noise of 2000 frames at these
  scenes, and that is not evidence that it is free everywhere.
- Not candidates, though close: U12 (one frame lost at 45 dB in TGn E, where every
  adequate width loses none and U10 loses 34; 149 against 144 at 26.5 dB) and C8 (202
  against 196 in AWGN at 54 Mb/s, on the trend C6 216, C8 202, C10 196, C14 196).
- "CORDIC wide alone" is not a valid set of widths (the angle word must stay six bits
  below the phase word) and has no column.

## 2026-11-20 · G2 · the soft-value format: the sweep

Commands: `rxper softg2 2000` → `reports/rx_ofdm_softg2.txt` (float receiver, a fine
reference of soft_max 255 clip 6, eight candidates on the same frames; grids of 0.5 dB in
AWGN and 1 dB in TGn B, D, E). Worst loss at 10 % PER against the fine reference, dB (rate
in Mb/s where it happens):

| Format (bits / clip) | AWGN | TGn B | TGn D | TGn E |
|---|---|---|---|---|
| 4 / 1 | +0.68 (48) | +0.99 (36) | +0.90 (18) | +0.98 (18) |
| 4 / 1.5 (R0-10's contract) | +0.31 (48) | +1.96 (9) | +2.74 (18) | +2.76 (18) |
| 5 / 1 | +0.63 (48) | +0.29 (36) | +0.21 (18) | +0.21 (36) |
| 5 / 1.5 | +0.28 (48) | +0.65 (36) | +0.39 (18) | +0.46 (36) |
| 5 / 2 | +0.10 (24) | +0.89 (36) | +0.70 (18) | +0.84 (18) |
| 6 / 1.5 | +0.24 (48) | +0.21 (36) | +0.06 (18) | +0.13 (36) |
| 6 / 2 (working format) | +0.10 (24) | +0.32 (36) | +0.15 (18) | +0.21 (36) |
| 6 / 3 | +0.02 (48) | +0.53 (36) | +0.32 (18) | +0.44 (36) |

Findings:

- **No format of six bits or fewer holds 0.2 dB everywhere.** The working format 6 / 2
  misses in TGn B (36 Mb/s +0.32, 9 Mb/s +0.23) and in TGn E (+0.21); 6 / 1.5 misses in
  AWGN, on a cell the count resolves (48 Mb/s at 18.5 dB: PER 0.134 against 0.091, some
  86 frames), and in TGn B (+0.21). Single fading cells within a few hundredths of the
  limit are not resolved (see the entry above); the conclusion does not rest on them.
- Two different things cost. In AWGN it is the clip: 5 / 2 and 6 / 2 lose the same
  (+0.10 at 24 Mb/s, +0.09 at 48), 6 / 3 nothing; the rates hit are 24 and 48 Mb/s. In
  fading it is the step, clip over levels: at one width the smaller clip is the better
  (5 / 1 beats 5 / 2, 6 / 1.5 beats 6 / 3), and every rate hit has the 3/4 code (9, 18, 36,
  54 Mb/s); in fading 6, 12, 24, 48 Mb/s lose under 0.1 dB with any six-bit format.
- A reading, not measured: a weak subcarrier's soft values, already scaled down by its
  gain, round to zero, and a zero is what a punctured bit is; the 3/4 code has the least
  distance to spare. The quantiser without a zero level (`softg4`) tests it.
- Five bits are out: the question "do five bits hold the budget" has the answer no.

## 2026-11-20 · G2 · the soft-value format: seven and eight bits, and a quantiser without zero

Commands: `rxper softg3 2000` → `reports/rx_ofdm_softg3.txt` (the same frames and grids as
`softg2`; 6 / 2 repeated as the paired reference — its column is `softg2`'s, cell for cell);
`rxper softg4 2000` → `reports/rx_ofdm_softg4.txt` (AWGN, TGn B, TGn E).

Worst loss at 10 % PER against the fine reference, dB (rate), and — the steadier figure —
the frames lost beyond the fine reference's, summed over all grid points of the rates with
the 3/4 code in fading (TGn B / D / E, of 56 000 / 56 000 / 72 000) and of the other rates
in AWGN (of 56 000):

| Format | AWGN | TGn B | TGn D | TGn E | extra frames, 3/4 code, B / D / E | extra frames, AWGN, other rates |
|---|---|---|---|---|---|---|
| 6 / 2 | +0.10 (24) | +0.32 (36) | +0.15 (18) | +0.21 (36) | +184 / +266 / +376 | +310 |
| 7 / 2 | +0.09 (24) | +0.02 (12) | +0.04 (36) | +0.07 (9) | +10 / +40 / +86 | +288 |
| 7 / 3 | +0.00 (24) | +0.28 (36) | +0.06 (18) | +0.16 (36) | +76 / +134 / +184 | +8 |
| 7 / 4 | +0.02 (48) | +0.35 (36) | +0.17 (18) | +0.20 (36) | +194 / +258 / +352 | +18 |
| 8 / 3 | +0.01 (48) | +0.01 (54) | −0.00 (48) | +0.02 (36) | +0 / −2 / +2 | +16 |
| 8 / 4 | +0.01 (9) | +0.02 (24) | +0.04 (36) | +0.07 (36) | +14 / +34 / +86 | +2 |

Findings:

- **The two costs are separate and each has one cause.** The step (clip over levels)
  sets the loss of the 3/4-code rates in fading: 7 / 2 and 8 / 4 have one step and one
  loss (+10 / +40 / +86 and +14 / +34 / +86 frames), as have 6 / 2 and 7 / 4. The clip sets
  the loss in AWGN at 24 and 48 Mb/s: about +300 frames with a clip of 2 at six or seven
  bits, under +20 with 3 or 4.
- **7 / 2 holds 0.2 dB everywhere** (worst +0.09 dB, in AWGN, the clip's). **8 / 3 loses
  nothing that the measurement resolves** (worst +0.02 dB). 7 / 3 and 7 / 4 miss in TGn B.
- The quantiser without a zero level (`softg4`, the `m` columns) is not the remedy the
  earlier entry guessed at: 6m / 2 loses +126 frames at the 3/4 rates in TGn B where 6 / 2
  loses +184 — about what half a step finer buys, no more — and the same as 6 / 2 in AWGN.
  A weak bit rounding to zero is not the mechanism; the step is. (`mid_rise` stays in the
  float receiver's config as the experiment's record and is off by default; the integer
  path does not have it.)
- What the format costs downstream is for ADR 0008's count: a bit more per soft value in
  the deinterleaver's 288 words and in the Viterbi's branch and path metrics per bit added.
- Open: the LDPC decoder's input was fixed at six bits with a clip of 2 by its own G2
  (R0-12), in AWGN. Whether fading asks the same of it as of the Viterbi path here has not
  been measured.

**Decision (the founder, 2026-11-20): eight bits, clip 3** — soft values of ±127, 3 half
minimum distances on a subcarrier of mean gain mapping to 127. It replaces the working
format of 2026-11-19 (six bits, clip 2). Reason: it is the one candidate that leaves the
0.2 dB budget to the data path, the tracker and the front; 7 / 2 holds the budget alone but
spends half of it.

Follows, each behind its own gate and not in this change: `SOFT_BITS` 4 → 8, `SOFT_CLIP`
1.5 → 3 and `METRIC_BITS` (2^M > 2·24·127, so 13) in `viterbi.rs` with R0-10's G1 and G2
rerun; `rxper fixed` and `fixedw` rerun at the new format (they were measured at 6 / 2), the
pin of `g2_rx_ofdm` and the constants A regenerated; the LDPC input's question above.

## 2026-11-20 · G2 · the data path at eight bits, clip 3

Commit: the one carrying this entry, on ec240fb (`SOFT_BITS` 8, `SOFT_CLIP` 3,
`METRIC_BITS` 13 in `viterbi.rs`; the decoder's own G1 and G2 at the format are in
`docs/gates/viterbi.md`). Commands: `cargo test -p radio-phy --test g2_rx_ofdm` (14 pass;
the bit-for-bit pin and the constants A regenerated for the format: 70443, 99621, 222759,
456521); `rxper fixed 2000` → `reports/rx_ofdm_fixed.txt`; `rxper fixedw 2000` →
`reports/rx_ofdm_fixedw.txt`. Both reports replace the ones measured at 6 / 2.

`rxper fixed` now runs three receivers on the same frames: the float receiver with fine
soft values (the reference the budget is counted from), the float receiver at 8 / 3, and
the integer data path at 8 / 3. 2000 frames of 1000 octets per point, clock offset uniform
in ±40 ppm, the front in float.

SNR at 10 % PER against the fine float receiver, worst rate of each channel (Mb/s), and
frames over all points of the channel:

| Channel | float 8 / 3, worst | integer 8 / 3, worst | frames lost, fine | float 8 / 3 − fine | integer − float 8 / 3 |
|---|---|---|---|---|---|
| AWGN | +0.01 dB (36) | +0.02 dB (48) | 14958 | +6 | +36 |
| TGn B | +0.02 dB (24) | +0.04 dB (48) | 10868 | +2 | +32 |
| TGn D | +0.01 dB (36) | +0.03 dB (36, 48, 54) | 10492 | +6 | +18 |
| TGn E | +0.02 dB (9) | +0.03 dB (36) | 11562 | +0 | +22 |

Findings:

- **The format and the integer data path together cost at most +0.04 dB** in one cell
  (TGn B, 48 Mb/s) against a budget of 0.2 dB for the whole fixed receiver. The interpolated
  crossings scatter by a few hundredths either way (the most negative cell is −0.03 dB), so
  the single cells are at the resolution of the measurement; the frame sums are the
  steadier figure: the format adds 0 to 6 frames per channel, the integer arithmetic 18 to
  36 of some 11 000 to 15 000 lost.
- At 6 / 2 the same comparison gave +0.10 dB in the worst cell and +72 / +46 / +42 / +2
  frames (entry of 2026-11-19), with the format's own loss of up to 0.32 dB on top and not
  counted there. The integer path's remaining cost is the same order as before; the
  format's has gone.
- **The widths stand** (`fixedw`, frames lost of 2000, same frames in every column). The
  default (W16 s2 T12 U16 C10 F4, L9 Q11, N16) against float: 190 / 190, 188 / 184, 215 /
  215, 194 / 188, 130 / 130 at the five points with errors, and no frame lost at the two
  high-SNR points. The columns that failed at 6 / 2 fail the same way: W14 s2 and W16 s4
  leave a floor (33 frames at 45 dB in TGn E), U10 loses 254 against 130, C6 205 against
  188, L7 218 against 188 and 152 against 130. C8, which cost 6 frames at 6 / 2 in AWGN at
  54 Mb/s, shows none here (188 / 188); one point is not ground to narrow κ on, and C10
  stays.
- Where the default differs from float it is with the rotator: "data wide" equals the
  default to within 1 frame at every point, while "front wide" and L11 Q14 come back to
  float's count or near it (AWGN 54 Mb/s: 184 and 185 against 188; TGn D 54 Mb/s: 190 and
  190 against 194). That is 3 to 4 frames of 2000 at single points — the same finding as
  at 6 / 2, and not enough to widen the table (L9 Q11 stays); the rotator's phase rounding
  is on stage B's list.

Not measured here, unchanged from stage A's list: the timing tracker in integers, the
rotator's phase rounding, PER through the gain-control model and the lower edge of the
input level, DC removal before the decoder (stage B); the LDPC input's format in fading.

## 2026-11-20 · G0 · R0-09 G2, stage B: the timing tracker in integers

Model: `rx_ofdm_fixed.rs`, `FixedTracking`, `tracker_constants`. It replaces the float
tracker that stage A left behind an integer interface; between the samples and the soft
values there is no floating point now. The reference is the float tracker (`rx_ofdm.rs`,
`Tracking`: a recursive least-squares fit of measured(t) = offset + rate·t, of which only
rate·t is removed from the data).

**Units.** Phases in units of 2π/2^P per subcarrier (P the rotator's 22: one sample of
timing is 2^(P−6) = 65 536). Time τ in fifths of a symbol from the middle of the long
training field: 7 for SIGNAL (112 samples), then 5 per symbol, an integer. Rates per unit
of τ with R more fractional bits.

**Per packet** (after the channel estimate; three quotients on one denominator). With g the
gains at −21, −7, 7, 21, a = g₀ + g₃, b = g₁ + g₂, the float tracker's pair weights g₀g₃/a
and g₁g₂/b are cleared of their divisions:

| Quantity | Arithmetic | Width |
|---|---|---|
| N_o, N_i, D | g₀·g₃·b, g₁·g₂·a, 9·N_o + N_i | 46, 46, 50 bits for U = 16 |
| normalisation | D cut to M bits by a right shift (leading-zero count), the same shift on N_o, N_i and Σg·a·b, truncating. A pair with both its pilots at zero gain has no weight; its sum (a or b) counts as 1 so that the other pair still measures | M |
| pair coefficients | c_o = 3·N_o/(14·D), c_i = N_i/(14·D), K fractional bits, rounded half up (at most 1/42 and 1/14) | K |
| variance | v = 5·Σg·a·b/(52·D), V fractional bits, truncated: the measurement's variance against a flat channel of the same mean gain | V |
| prior's weight | λ = round(w·v), w a ROM constant: 25·(σ/drift per symbol of the prior's deviation)², σ = 0.016 rad: 64 846 for the 40 ppm prior, 25 938 223 for the front's CFO hint (2 ppm); half to even | 27 bits (v ≤ 3) |

**Per symbol** i (τ = 7 + 5i):

| Step | Arithmetic |
|---|---|
| Prediction | drift = round((r₀ + δ)·τ / 2^R), half to even; θ_pred = drift + shift·2^(P−6) (what the window's moves took) |
| Measurement | the CORDIC's angle of p₃·p₀* and of p₂·p₁* (A bits, widened to P), less 42·θ_pred and 14·θ_pred modulo a turn; e = round((c_o·∠outer + c_i·∠inner)/2^K), half to even. Subtracting the predicted turn from the angle is the float tracker's rotation of the pilots before it measures, without the rotator |
| Fit | if 0 < v ≤ 3: z = e + round(δ·τ/2^R), saturated to P − 2 bits; n += 1, Στ += τ, Στ² += τ², Σz += z, Στz += τ·z; δ = 2^R·(n·Στz − Στ·Σz) / (n·(Στ² + λ) − (Στ)²), truncated toward zero, saturated to P + R − 4 bits |
| Applied | drift with the new δ; θ = drift + shift·2^(P−6) goes to the rotator; beyond half a sample (2^(P−7)) the window moves by one for the next symbol |

The quotient is the float recursion's rate exactly (the batch form of the same least
squares; the float tracker's prior on the offset, 10⁶ nominal variances, is taken as flat).

**Registers** (P = 22, R = 10). e is at most half a turn over 14: 19 bits signed. z is 20
bits signed and saturates: 8 samples of timing, which a prior on the clock offset wrong by
190 ppm reaches over the longest frame (the standard's worst case is 40 ppm). For the
longest frame (1367 symbols) n, Στ, Στ² need 11, 23 and 35 bits, and with z bounded Σz and
Στz cannot exceed 31 and 43 bits signed. δ is 28 bits signed, saturating. The division is
65 bits by 43, once per symbol (4 µs), so a serial divider. With a signal present nothing
saturates. When the signal ends inside a frame the pilots are noise, the measurement no
longer answers the prediction, and the rate runs away — in the float tracker too (the
review drove both: the float timing reached 635 samples); the integer one stops at z's
limit. What a receiver does with a frame whose signal has gone is not the tracker's
business, but the widths above hold only because z saturates.

r₀ is the prior rate: 0, or
from the clock offset the front's CFO gives. Here that conversion is the one float at the
boundary (`FixedTracking::start`, ppm in); in hardware it is the CFO word times a constant
of the channel's centre frequency, and where that product is formed is ADR 0008's hand-off.

**Parameters** (`FixedOfdmConfig`): R = 10, M = 16, K = 16, V = 10 to start with; the sweep
(`rxper fixedw`) confirms or narrows them. `rot_round` adds half a table address to the
data path's rotation phases (the open item of stage A's review: the front's rotator
truncates).

**Gates:** `tests/g2_rx_ofdm.rs`. (1) The per-packet constants worked by hand. (2) The fit
worked by hand on three symbols, both signs, and the starts' constants. (3) The fit against
the float recursion written out in the test, 1367 symbols, two priors, three variances.
(4) In the receiver: each symbol's measured slope and applied drift against the float
receiver on the same samples, from 6 dB up, three starts. (5) A notch on a pilot: measured,
reported, not followed. (6) The bit-for-bit pin.

## 2026-11-20 · G2 · stage B: the integer tracker and the rotator's rounding

Commits 16283ae and the one carrying this entry. Commands:
`cargo test -p radio-phy --test g2_rx_ofdm` (19 pass);
`cargo test -p radio-phy --test g1_annex_i1 -- --ignored` (the standard's printed waveform
decodes through the all-integer path, local fixture);
`rxper fixedw 2000` → `reports/rx_ofdm_fixedw.txt`.

**Order of work.** The tracker's tests were written after its first version, not before
it (the rule is the other way round). What stands in for the failing run: the float
tracker is the reference and existed first, and each of the 41 mutations below was seen to
fail a test.

**Against the float tracker.** In the receiver, on the same 12-bit samples (6 Mb/s at
6 dB, 12 at 9 dB, 24 at 18 dB, 54 at 28 dB, a two-path channel, ±40 ppm and less, three
starts): over 2085 symbols the measured slope differs by at most 9.6·10⁻⁵ rad per
subcarrier and the drift applied by at most 0.00015 samples. The fit alone against the
float recursion written out in the test: within one unit of the quotient's last bit (2⁻¹⁰
of 2π/2²² per subcarrier per fifth of a symbol) over 1367 symbols, two priors, three
variances.

**A finding about both trackers.** In one of the 6 dB frames a pilot was all but cancelled
by noise and the outer pair's angle fell within 2·10⁻⁴ rad of ±π: the float receiver read
−π, the integer one +π, and the two measurements differ by a turn times the pair's
coefficient (0.12 rad per subcarrier, eight nominal deviations). Neither is right: a pair
angle near ±π is a measurement that has wrapped, and both trackers take it at face value.
The test ends that frame's comparison there and counts the event. Open: whether resolving
the outer pair's turn from the inner pair's angle (three times closer to zero), or
dropping a symbol whose two pairs disagree, is worth having at the sensitivity limit. It
would change the float receiver first.

**The gate bites.** 41 mutations of `rx_ofdm_fixed.rs`, one at a time, restored with `cp`
and `touch`; each fails at least one test (the list is of the code before the review; the
review's additions follow it). The per-packet constants: the outer
coefficient without its 3; D = N_o + N_i; N_o with a; N_i with b; coefficient truncated;
variance with 4 for 5; variance over 48; the gains of the wrong pilots; D not cut to M
bits. The fit: τ from 0; τ in steps of 4; z without the prediction; the prediction
truncated; the determinant without λ; the numerator's sign; the quotient not scaled; the
quotient floored; a fixed tracker that learns; λ without the variance; the weight without
its 25; the rate per symbol instead of per fifth. The step: τ from 0 in the drift; the
outer span 21; the inner span 7; the pairs swapped; the pair product not conjugated; the
prediction without the window's moves; θ without them; the angle not widened; the angle
saturated instead of wrapped; half a sample taken as a whole one; the window moving the
wrong way; the error one bit too large; the drift not refreshed after learning; the timing
log in half samples. Three survived the first run — the variance limit at 30, weak
measurements used, the error truncated — the first two because no test had a weak pilot
(`a_weak_pilot_pair_is_not_followed` added, kills both), the third is a last-bit rounding
that the bit-for-bit pin kills. The rotator: phase truncated; a whole address added; half
an address subtracted (the phase-log test, whose tolerance went from 8·10⁻³ to
1.5·10⁻³ rad, and the pin).

**Widths** (`fixedw`, frames lost of 2000, the same frames in every column; base = the
tracker in integers, the rotator's phase truncated):

| Point | float | base | round | round L8 | R6 | R8 | M8 | M12 | K8 | K12 | V4 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| AWGN 6 Mb/s 3.5 dB | 190 | 190 | 189 | 190 | 190 | 190 | 190 | 190 | 191 | 190 | 190 |
| AWGN 54 Mb/s 20 dB | 184 | 188 | 189 | 192 | 188 | 188 | 188 | 188 | 188 | 188 | 188 |
| TGn D 18 Mb/s 15.5 dB | 215 | 215 | 213 | 215 | 215 | 215 | 215 | 215 | 215 | 215 | 215 |
| TGn D 54 Mb/s 26.5 dB | 188 | 194 | 188 | 191 | 194 | 194 | 194 | 194 | 194 | 194 | 194 |
| TGn E 54 Mb/s 26.5 dB | 130 | 130 | 130 | 135 | 130 | 130 | 130 | 130 | 130 | 130 | 130 |

(No frame lost at the two high-SNR points in any of these columns.)

- **The integer tracker costs nothing that these points resolve:** the base column is the
  one measured with the float tracker inside (entry above: 190, 188, 215, 194, 130).
- **The rotator's phase is rounded now** (`rot_round`, default on: half a table address
  added before the table is addressed, one adder). Over the five points it gives back 8
  frames of the 10 the base loses against float; the common phase the receiver reports
  agrees with the float receiver's to 5·10⁻⁴ rad (was 6·10⁻³, the truncation's bias). With
  rounding, a table of 2⁸ entries is not enough (+14 frames over the five points against
  2⁹), so L stays 9. The front's own rotator (CFO correction, RTL and vectors exist) is
  not changed: a constant phase offset there is absorbed by the channel estimate.
- **The tracker's widths show slack at these points.** R 6, M 8, K 8, V 4 lose nothing here
  (K 8: one frame at one point). That is not yet a licence to narrow them: the frames are
  1000 octets (at most 335 symbols) and R's rounding grows with the frame's length, up to
  τ = 6837; and every column varies one width around the base with the truncating rotator,
  not around today's default. The defaults R 10, M 16, K 16, V 10 stay; ADR 0008 counts
  what each bit costs, and a narrower set is measured on the full grids and the longest
  frame before it is taken.

**After the review** (an independent reviewer on commit 37134f6, with the code and the
float reference, not this entry). It rederived the estimator from the float code and
found it the same in normal operation, recomputed every hand-worked number, and found
three faults, all fixed in commit 923fdb3:

- The register widths stated in G0 were not in the model: with the signal gone after 20
  symbols of a long frame z reached 27 bits and the numerator 67, where the model's
  128-bit integers went on and a register would have wrapped. z and δ saturate now, at
  the widths G0 states, and the other widths follow from them (G0's paragraph on the
  registers was rewritten; its "35 bits" for λ was wrong, it is 27, and the divisor is 43
  bits, not 45).
- `FixedTracking::learn` could be driven to a shift overflow with unusable widths
  (a `rate_frac` of 128); it refuses them now, and symbols beyond any frame's.
- A pair with both pilots at zero gain switched the whole tracker off, where the float
  tracker goes on with the other pair. Fixed (the pair's sum counts as 1); it needs both
  pilots some 48 dB below the strongest subcarrier, so no measured figure moves.

Of the reviewer's own 46 mutations 14 survived. Tests added
(`the_tracker_constants_at_their_edges`, `the_tracker_registers_saturate_and_refuse`,
`the_window_moves_beyond_half_a_sample_only`; 22 pass) and 20 mutations rerun, 17 killed:
the variance limit at 4, exclusive, and 0 taken as usable; λ truncated; D cut to M − 1
bits; the coefficient's rounding constant 13 for 14; the window moving at exactly half a
sample, either sign; a dead pair taking the other with it, either pair; z not saturated
and one bit wider; δ not saturated and one bit wider; symbols beyond the frame learned;
unusable widths learned. Not pinned, because no frame reaches them: the widths of Σz and
Στz (they cannot overflow once z is bounded) and the divisor's sign test (it is positive
whenever λ ≥ 0). The pin's first frame now runs z into its limit (its prior is wrong by
318 ppm) and so pins the saturation; the other four hashes did not change with the
review's fixes, which is why the report below, started before them, stands for this code:
its frames have clock offsets within ±40 ppm.

**The whole grid at these defaults** (`rxper fixed 2000` → `reports/rx_ofdm_fixed.txt`;
run on the build server, 32 threads, Linux x86-64, rustc 1.100.0, from the tree of
commit bfd619e — the code before the review's fixes, which do not touch these frames,
see above. The frames are not those of the report it replaces:
they depend on the thread count). Float with fine soft values, float at 8 / 3, and the
all-integer receiver at 8 / 3 on the same frames; SNR at 10 % PER against the first,
worst rate (Mb/s), and frames over all points of the channel:

| Channel | float 8 / 3, worst | integer 8 / 3, worst | frames lost, fine | float 8 / 3 − fine | integer − float 8 / 3 |
|---|---|---|---|---|---|
| AWGN | +0.01 dB (18) | +0.02 dB (54) | 14926 | +24 | +10 |
| TGn B | +0.03 dB (18) | +0.07 dB (54) | 10772 | +6 | +22 |
| TGn D | +0.01 dB (6) | +0.05 dB (54) | 10416 | +10 | −2 |
| TGn E | +0.00 dB (12) | +0.04 dB (48) | 11630 | +2 | +26 |

- **The receiver with nothing in floating point after the front is within 0.07 dB of the
  float receiver with fine soft values in every cell** (worst: TGn B, 54 Mb/s; the most
  negative cell is −0.05 dB, TGn E at 24 Mb/s, so single cells are at the measurement's
  resolution). Budget for the whole fixed receiver: 0.2 dB.
- In frames the integer arithmetic costs −2 to +26 per channel of some 10 000 to 15 000
  lost, 56 over the four channels; the run before it (float tracker inside, truncating
  rotator, other frames) had 108. The two runs do not share frames, so the difference
  between them is not a measurement of the tracker or of the rounding; the paired figure
  for the rounding is `fixedw`'s above.
- Not in this figure: the front in integers on the same frames (the front here is the
  float one; its own G2 is in `rx_front.md`), the gain control and DC in front, input
  levels other than −12 dBFS.

Open: the frames
of every `rxper` report depend on the number of threads (the seed is per thread), so a
report is reproduced only on a machine with as many cores as the one that made it — the
tool should draw each frame's seed from the frame's number.

## 2026-11-20 · G0 · R0-09 G2, stage B, second part: the receiver behind the gain control

**Question.** Every figure above was measured with the frame placed at −12 dBFS by a gain
that knows the frame, with the float front, and with nothing removed or added between the
ADC and the decoder. What does the all-integer receiver lose when the level is the one a
gain control leaves, the samples are the ADC's, the DC blocker is in the decoder's path and
the CFO is taken out by the integer rotator? And where is the lower edge of the input level?

**The chain measured** (all integers from the ADC to the PSDU):

| Step | Model | Format |
|---|---|---|
| gain control, DC, ADC | `channel::FastAttackAgc::run_dc` (power over 16 samples, the lock left on a large overload), `GainDc`, `agc_transient`, `rx_front_fixed::to_adc`; the gain held from the first lock inside the packet (assumed, as in `rxfront agcdc`) | 12 bits |
| DC blocker | `dc_block_fixed`, pole 2⁻⁷, as it is (told nothing) | Y = 13 bits |
| acquisition | `RxFrontFixed` on the same ADC samples: FFT start and the CFO word (2π/2^P per sample) | P = 22 |
| CFO out of the data | **new:** `rx_front_fixed::correct_fixed`: z(n) = y(n)·e^(−jφ·n), φ the CFO word, the front's own rotator (table of 2^L entries, amplitude 2^(Q−1) − 1, phase truncated to L bits) and its narrowing (half to even, saturating) to O bits | O bits |
| decoder | `decode_ppdu_fixed`, `FixedTracking::from_clock_offset` of the CFO word (the one float at the boundary, see stage B's G0) | `in_bits` = O |

**The hand-off's scale is the thing to measure.** The front's rotator output is Z = 12 bits
of a 13-bit sample times an 11-bit amplitude: z ≈ y/2, the ADC's last bit rounded away and
the frame 6 dB lower in the decoder's 12-bit word than in the ADC's. The reviewer's check in
stage A (one rate, not a committed report) put the integer data path level with the float one from −5 to −42 dBFS *of its own word*: at
O = 12 that is +1 to −36 dBFS at the ADC, and a frame near the sensitivity sits wherever the
radio's noise sits at the largest gain. Variants, the front itself unchanged (its Z stays 12):

| Name | O | `in_shift` | FFT word for an ADC sample a |
|---|---|---|---|
| 12 / 2 | 12 | 2 | 2·a, the ADC's last bit rounded away (the arithmetic of the front's rotator as it is) |
| 13 / 1 | 13 | 1 | 2·a, the rotated sample rounded to the ADC's last bit, not to twice it |
| 13 / 2 | 13 | 2 | 4·a, one bit less headroom |

**Reference.** The float receiver on the same ADC samples (float blocker, pole 2⁻⁷, float
front and `rx_ofdm` at 8 / 3), and the same frame without a gain control: placed at −12 dBFS
by a gain that knows it, the all-integer chain. For `correct_fixed` alone: the rotation
`rx_front::correct` makes, written out in the gate. (In all three variants the amplitude is
1023/1024 of the table's; in hardware the CFO word exists only once the acquisition is
declared, so the stream this function makes from sample 0 on is the hand-off's to arrange.) The budget of the whole fixed receiver stays 0.2 dB.

**Gates** (`tests/g2_rx_front.rs`): `correct_fixed` (1) worked by hand on a few samples,
(2) against the float rotation within the bound its table and rounding give, (3) equal to
the front's mixer at the phase −φ·n over streams in which that phase wraps, (4) saturating
and refusing unusable widths, (5) the whole chain bringing a frame back from ADC samples.

**Measurements** (`rxagc`, a new tool; every frame's random stream is drawn from the point
and the frame's number, so a report does not depend on the machine's thread count):
`per` — frames lost against SNR through the gain control; `level` — against the noise level
at the largest gain (the lower edge); `dc` — seven of the DC cases of `rxfront agcdc` through
the integer chain (another scene: its counts are not that report's). Clock offset uniform in ±40 ppm setting CFO and sample-clock offset at 5.8 GHz, as
in `rxper`.

## 2026-11-20 · G2 + measurements · stage B, second part: the receiver behind the gain control

Commits 0697d36 (G0, `correct_fixed`, its gates), d06cc0e (after the review), 762575d,
16875f6 and 2f7ce65 (`rxagc`). Commands:
`cargo test -p radio-phy --test g2_rx_front` (14 pass, 4 new);
`rxagc per 2000` → `reports/rx_ofdm_agc_per.txt` (build server, Linux x86-64, rustc 1.100.0,
the binary of 762575d: the header's wording was corrected after it, the arithmetic not);
`rxagc level 2000`, `rxagc dc 2000`, `rxagc pole 2000` → `reports/rx_ofdm_agc_level.txt`,
`…_dc.txt`, `…_pole.txt` (this machine, macOS arm64; `level` and `dc` were run twice, with
the binaries of 762575d and of 16875f6: every figure identical). A frame's random stream comes from
the row and the frame's number, so the reports do not depend on the thread count (the
reviewer ran 3 threads against 10: identical output); between the two machines the frames
agree only as far as their `sin` and `cos` do.

**`correct_fixed`, the gate.** The four tests were written before the function and seen
failing (they did not compile). Mutations, one at a time, restored with `cp` and `touch`,
each fails at least one test — mine (16): the step added; the phase advanced before use;
one bit fewer dropped; the width guard removed, 2..=31, 1..=30, 3..=29, 2..=24, 3..=30; the
rotator conjugated; the sample conjugated; the step halved; the output floored; the phase
starting one step in; half up at 13 bits; the negative limit −4095 at 13 bits. The reviewer's
(24, own list in the review below): 19 killed at first, the five survivors are the last
five of mine and die with the tests added after the review. Not observable, so not a
mutation: the accumulator's own wrap (the table reduces the phase again).

**1. Through the gain control the all-integer receiver is the float one**
(`per`; noise at −30 dBFS at the largest gain, no DC offset; both chains have the DC blocker
at 2⁻⁷ in the decoder's path). SNR at 10 % PER against the float chain behind a gain that
knows the frame, worst rate, and frames lost over the grid (paired against the float chain
behind the gain control: lost by the column alone / by float alone):

| Grid | float, gain control | int 12 / 2 | int 13 / 1 | int 13 / 2 | frames lost by float | int 12 / 2, paired | int 13 / 2, paired |
|---|---|---|---|---|---|---|---|
| AWGN, 8 rates × 6 points | −0.02 … +0.01 dB | −0.03 … +0.02 | −0.03 … +0.03 | −0.02 … +0.02 | 16 966 | +564 / −451 | +475 / −401 |
| TGn D, 8 rates × 6 points (54 Mb/s does not cross 10 %) | −0.01 … +0.10 dB | −0.03 … +0.11 | −0.02 … +0.16 | −0.03 … +0.15 | 13 602 | +222 / −188 | +226 / −170 |

- In AWGN no cell is further than 0.03 dB from the reference; the gain control costs the
  float chain nothing there (16 966 lost against 16 983 behind the known gain).
- The +0.10 to +0.16 dB are one rate, 36 Mb/s through TGn D, in every column including the
  integer chain behind the known gain (+0.16): its curve is shallow there (303 → 207 → 173
  frames over 2 dB), so 8 frames move the crossing by that much. In frames the integer
  chain loses 34 more than float of 13 602 over the TGn D grid, 113 of 16 966 in AWGN
  (0.7 %; the 13-bit hand-offs 74 to 83).
- 54 Mb/s through TGn D does not cross 10 % inside its grid in any column, and the AWGN
  crossings of 48 and 54 Mb/s stand at 18.9 and 20.8 dB where `rxper fixed` has 18.5 and
  19.9: that is finding 3, not the gain control.
- Where the gain moves (30 to 60 dB, 3 to 11 changes per frame, 6 / 24 / 54 Mb/s): no frame
  of 6 or 24 Mb/s is lost in AWGN by any chain, and the integer chains lose within 6 frames
  of float in every row (the TGn D block: 1442 against 1439 over its fifteen rows).
- Near the sensitivity the gain hardly moves with the noise at −30 dBFS (in AWGN the column
  `chg` is 0.00 up to 20 dB, through TGn D it reaches one change per frame from 24 dB): the
  low rates' rows measure a fixed level of −27 to −10 dBFS, not a transient.

**2. The lower edge of the input level is the hand-off's last bit** (`level`; the same
frames at every level; frames lost of 2000; "float known" is the reference behind the known
gain, 208 / 170 / 398 / 195 / 498 for the five points):

| Noise at the largest gain | AWGN 6 Mb/s 3.5 dB: float / 12-2 / 13-1 / 13-2 | AWGN 24 Mb/s 11.5 dB | AWGN 54 Mb/s 20 dB | TGn D 6 Mb/s 8.5 dB | TGn D 54 Mb/s 26.5 dB |
|---|---|---|---|---|---|
| −36 dBFS | 211 / 212 / 206 / 208 | 170 / 174 / 174 / 174 | 399 / 411 / 410 / 412 | 198 / 201 / 197 / 196 | 499 / 494 / 498 / 497 |
| −42 dBFS | 210 / 213 / 223 / 219 | 179 / 182 / 181 / 181 | 397 / 414 / 408 / 412 | 200 / 202 / 200 / 199 | 496 / 501 / 500 / 501 |
| −48 dBFS | 219 / 240 / 233 / 223 | 174 / 191 / 183 / 185 | 402 / 442 / 423 / 422 | 197 / 208 / 202 / 201 | 500 / 506 / 500 / 506 |
| −54 dBFS | 230 / 350 / 272 / 260 | 182 / 257 / 216 / 199 | 406 / 545 / 447 / 458 | 204 / 226 / 212 / 207 | 497 / 517 / 519 / 512 |
| −60 dBFS | 302 / 936 / 470 / 412 | 223 / 629 / 343 / 300 | 474 / 1029 / 736 / 683 | 218 / 316 / 242 / 233 | 510 / 607 / 560 / 558 |

- With the front's rotator as it is (12 / 2) the integer chain starts to lose against the
  float one when the noise at the largest gain is at −48 dBFS (17 to 40 frames of 2000 in
  the AWGN rows, +10 % of the losses) and has lost a third to a half as many frames again
  at −54 dBFS.
  **Requirement for the radio in front (to ADR 0008): the noise at the largest gain at or
  above −42 dBFS at the ADC**, or one more bit in the hand-off.
- One more bit (13 / 1 or 13 / 2) moves the edge down by about one row (6 dB): at −54 dBFS
  the 13-bit hand-offs lose what 12 / 2 loses at −48. 13 / 1 and 13 / 2 differ by less than
  the rows resolve (13 / 2 a little better at the lowest levels), so the loss is the
  rotator's rounding of the ADC's last bit, not the FFT word. Stage A's "level with float
  down to −42 dBFS of its own word" is the same fact seen from the decoder's side.
- The float chain on the same ADC samples loses from −54 dBFS on: there the ADC's own
  12 bits are the limit, which no hand-off recovers.
- The upper edge was not approached: the control locks at −10 dBFS and the three hand-offs
  agree there, 13 / 2 with one bit less headroom included.

**3. The DC blocker at 2⁻⁷ in the decoder's path costs the high rates more than everything
else in this entry** (`pole`; no DC offset; the blocker's pole in both paths; "raw" is the
float chain with the decoder handed the samples before the blocker; frames lost of 2000):

| Point | float raw | float 2⁻⁷ | 2⁻⁸ | 2⁻⁹ | 2⁻¹¹ | int 13 / 2: 2⁻⁷ | 2⁻⁸ | 2⁻⁹ |
|---|---|---|---|---|---|---|---|---|
| AWGN 54 Mb/s 25 / 30 / 40 / 60 dB | 0 / 0 / 0 / 0 | 32 / 16 / 12 / 8 | 2 / 1 / 0 / 1 | 0 | 0 | 31 / 16 / 12 / 5 | 3 / 1 / 0 / 1 | 0 |
| AWGN 24 Mb/s 11.5 dB | 158 | 171 | 164 | 159 | 161 | 169 | 166 | 161 |
| AWGN 36 Mb/s 14.5 dB | 214 | 251 | 227 | 225 | 212 | 252 | 234 | 233 |
| AWGN 48 Mb/s 18.5 dB | 213 | 326 | 283 | 241 | 221 | 334 | 273 | 255 |
| AWGN 54 Mb/s 20 dB | 167 | 403 | 278 | 200 | 172 | 412 | 287 | 202 |
| TGn D 6 Mb/s 8.5 dB | 182 | 183 | 182 | 182 | 183 | 183 | 181 | 183 |
| TGn D 24 Mb/s 17 dB | 208 | 216 | 208 | 209 | 207 | 216 | 212 | 211 |
| TGn D 36 Mb/s 21.5 dB | 184 | 281 | 225 | 197 | 187 | 284 | 222 | 194 |
| TGn D 54 Mb/s 26.5 dB | 226 | 511 | 415 | 304 | 259 | 517 | 416 | 310 |
| TGn D 54 Mb/s 40 dB | 0 | 251 | 153 | 55 | 14 | 251 | 152 | 61 |
| TGn D 54 Mb/s 60 dB | 0 | 267 | 175 | 67 | 29 | 267 | 177 | 68 |

- With nothing to remove, the blocker as it is more than doubles the frames lost at
  54 Mb/s near the sensitivity (403 against 167 in AWGN, 511 against 226 through TGn D) and
  leaves a floor of 13 % of the 54 Mb/s frames through TGn D at 40 and 60 dB, where the
  samples before it lose none. It is why `per`'s 48 and 54 Mb/s crossings stand 0.4 and
  0.9 dB above `rxper fixed`'s and 54 Mb/s through TGn D never reaches 10 %. 6 Mb/s does
  not feel it, 24 Mb/s hardly.
- A slower pole helps by about a factor of two per two bits and is not a cure at any pole
  an F = 10 blocker can hold: at 2⁻⁹ the fading floor is still 3 %, at 2⁻¹¹ (float only)
  1 %.
- `rx_front.md` (R0-07e, second half) had this as "8 of 2000 at 25 dB" in a scene without
  a sample-clock offset and asked for a look with R0-09 G2; this is the look. The cause is
  not established here. A guess to be tested, not a finding: the blocker is a high-pass
  with a memory of 128 samples, longer than a symbol, placed before the CFO is taken out,
  so at the largest CFOs (±232 kHz of a 312.5 kHz spacing) the subcarrier next to DC falls
  on its skirt and carries its own earlier symbols.
- **For ADR 0008: the decoder cannot be handed the output of this blocker.** What it is
  handed instead (the estimate frozen was worse in `rxfront agcdc`; an offset estimated
  over the long training field and subtracted; a notch after the CFO is out; a pole
  switched after the acquisition) is to be measured there with `rxagc`.

**4. With a DC offset the integer chain follows the float one, and the offset must be
removed** (`dc`; 54 Mb/s at 25 / 30 / 40 / 60 dB; frames lost of 2000):

| DC offset | float | float raw | int 12 / 2 | int 13 / 2 | int 13 / 2 raw |
|---|---|---|---|---|---|
| none | 32 / 16 / 12 / 8 | 0 / 0 / 0 / 0 | 32 / 16 / 11 / 6 | 31 / 16 / 12 / 5 | 0 / 0 / 0 / 0 |
| per index, −40 dBFS | 39 / 15 / 10 / 8 | 1 / 0 / 0 / 0 | 36 / 14 / 11 / 9 | 36 / 15 / 11 / 10 | 1 / 0 / 0 / 0 |
| per index, −30 dBFS | 62 / 18 / 19 / 14 | 507 / 385 / 377 / 344 | 61 / 20 / 19 / 15 | 62 / 20 / 19 / 15 | 504 / 385 / 375 / 345 |
| per index, −20 dBFS | 234 / 69 / 99 / 89 | 1664 / 1625 / 1636 / 1634 | 239 / 72 / 102 / 93 | 238 / 72 / 98 / 94 | 1666 / 1626 / 1634 / 1636 |
| before the gain, −20 dBFS at the largest | 68 / 30 / 36 / 30 | 1347 / 385 / 0 / 0 | 67 / 30 / 36 / 29 | 70 / 31 / 36 / 30 | 1342 / 385 / 0 / 0 |
| before the gain, −10 dBFS | 1115 / 199 / 218 / 209 | 1933 / 1604 / 386 / 0 | 1115 / 199 / 218 / 208 | 1119 / 199 / 215 / 207 | 1933 / 1610 / 387 / 0 |

- In every row the integer chains are within a few frames of the float chain, paired
  (at most +9 / −4). The fixed blocker and the 12-bit hand-off add nothing of their own
  under an offset.
- Without a removal an offset 20 dB below the packet (−30 dBFS) loses a fifth of the
  54 Mb/s frames and one 10 dB below it four fifths, in integers as in float. 6 Mb/s
  (report) loses no frame in any blocked column and, raw, only under an offset above the
  packet (10 dB SNR: 179 per index at −20 dBFS; before the gain 182 at −20 and 1808 at
  −10 dBFS).
- So finding 3 and this one pull against each other: the decoder needs the offset gone
  and cannot afford this blocker. With the blocker the columns of this table carry its
  own floor (the row "none").
- The row before the gain at −10 dBFS at 25 dB (1115 lost in every blocked column) is the
  blinded gain control of `rx_front.md`, unchanged in integers.

**What this is not.** One seed per row. The gain control is a model after one chip's
published state machine; the hold on the gain, the phase jumps and every DC level are
assumptions (`channel.md`). The blocker is told nothing; `restart` and `rescale` exist in
the float model only and were not rerun. A lost frame is not split into not acquired and
not decoded. Only the first acquisition of a stream is tried. TGn B and E, frames other
than 1000 octets and the upper edge of the level were not run. The front's own G2 on
these frames is not separated from the data path's (the integer columns share one
acquisition, so differences among them are the hand-off alone; float against integer
includes the front).

**Independent review (fresh agent, the code and G0, not this entry), 2026-11-20,** on
commit 762575d. No defect in `correct_fixed` or in the tool's arithmetic: it rederived the
function, recomputed every hand-worked number, found the float bound tight (worst error
0.93 to 0.98 of it), the three hand-offs to be what G0's table says, the draw order to
support "the same frames", the hold's indexing equal to `rxfront agcdc`'s, the two chains
treated alike, and the output identical at 3 and 10 threads. Found and corrected: rounding,
negative limit and the guard's inner edges not pinned at 13 bits (five surviving mutants,
tests added); the chain test started the tracker from nothing while its comment said from
the CFO word, and had no sample-clock offset (now ±31 ppm in both); the mean-phase check
passed for the slowest CFOs by the stream's length (the stream is whole table periods
now, and the tolerance says what a CFO of one unit can average); G0's "unpaired check",
"nothing rounded away", "the front's rotator as it is", "the rows of `rxfront agcdc`" and
the tool's "nothing in floating point"; the header's description of `level` and `chg`.
Left as they are: a panicking thread would show only in the `frames` column; `level` is a
float sum whose last digit could depend on the thread partition. Not checked by the
reviewer: any run above 30 frames per point, `scripts/check.sh`, the `is_valid` guard's
removal (it would allocate a 2²⁸-entry table), the `pole` command (written after it).

**Open**
- What the decoder is handed instead of the 2⁻⁷ blocker's output, and the guess about the
  cause tested (losses against |CFO|): ADR 0008, with `rxagc`.
- The hand-off's width: 12 bits with a requirement on the radio's noise level, or 13.
- `restart` / `rescale` in the fixed blocker if ADR 0008 keeps a control.
- `rxper` still seeds per thread; `rxagc`'s per-frame seed is the pattern to move it to.

## 2026-11-21 · G0 + G2 · behind ADR 0008's hand-off: the default input, the tracker's start from the CFO word, the G2 rerun

Commit: the one carrying this entry, on 613d358 (ADR 0008 accepted). Commands:
`cargo test -p radio-phy --test g2_rx_ofdm` (25 pass) and `--test g2_rx_front` (23 pass);
`rxper fixed 2000` → `reports/rx_ofdm_fixed.txt`; `rxper fixedw 2000` →
`reports/rx_ofdm_fixedw.txt` (both on the build server, 32 threads; they replace the reports
of 2026-11-20). The first two of the model follow-ups ADR 0008 names; the hand-off as a
function is in `rx_front.md` under the same date.

**G0 — what changed in the definitions.**

- *The decoder's input* (decision 1): `FixedOfdmConfig::default()` takes 13 bits
  (`in_bits` = `Y_BITS`) with one fractional bit (`in_shift` 1) in the 16-bit FFT word,
  instead of 12 and two. The sample's LSB is the ADC's; the word holds twice the ADC's full
  scale.
- *The tracker's start* (decision 7): `clock_ratio(fs, fc)` = round(fs/fc·2²⁰) as a 16-bit
  register (3616 for 20 MHz at 5.8 GHz; ratios below 1/16 fit), written by the MAC with
  the channel. `FixedTracking::from_cfo_word(word, ratio, fx)`: a clock offset
  ε = word·(fs/fc)/2^P (both ends derive carrier and sample clock from one oscillator,
  IEEE 802.11-2020 §17.3.9.5–6) drifts 16·ε samples in a fifth of a symbol, each 2^(P−6)
  units of slope, so with R fractional bits rate0 = word·ratio/2^(22−R), half to even, in
  a signed register of P − 6 + R bits (26 at the defaults): one 22 × 16-bit product per
  packet. A P-bit word and a 16-bit ratio stay below 2^(P+R−7), so the register never
  saturates in hardware; the model saturates a word no accumulator holds. The weight is the constant
  of the start from an offset known to 2 ppm (25 938 223). `from_clock_offset` (ppm as a
  float) stays for the tests and the float comparison. The model still computes the two
  weights' constants in floating point from `TIMING_HINT_PPM` and `TIMING_PRIOR_PPM`; in
  hardware they are two ROM words.

**Tests, written before the code** (each seen failing: the default's constants; the missing
functions):
- `the_default_input_is_the_hand_off_of_adr_0008`: the constants; and a 54 Mb/s frame
  whose mean power is the 12-bit full scale squared, handed at 13 bits, decodes with the
  default input and not with a 12-bit one.
- `the_tracker_starts_from_the_cfo_word_by_hand`: the register for three channels and its
  limits (0, 65535, 65535.5, not a number); the rate at R = 10 (ties to even on both sides
  of zero), R = 0 and R = 20; 48 654 (232 kHz, 40 ppm at 5.8 GHz) → 42 952 against 42 950
  from 40 ppm itself; the largest word and ratio inside the register, words no accumulator
  holds saturating at its ends (2²⁵ − 1 and −2²⁵; 2³³ − 1 and −2³³ at P = 30), a word
  whose product does not fit 64 bits among them; widths `is_valid` refuses (no panic); the
  weight.
- `the_start_from_the_cfo_word_is_the_start_from_the_offset`: against the float conversion
  the tools used (word → Hz → ppm → `from_clock_offset`) over five channels, R of 6, 10
  and 20, P of 22 and 30, offsets to ±60 ppm: the rates differ by at most
  1 + |word|·2^(R−23) (two roundings and the register's half LSB); the largest difference
  is 0.98 of that bound.
- The chain from the ADC with this start, and its sign held to the clock:
  `the_default_receiver_decodes_the_hand_off` (`rx_front.md`).

**Tests changed by the default.** Four of the older tests fed 12-bit samples to the default
words and now run with one fractional bit fewer:
- `the_default_words_bit_for_bit`: the five pins are new (they were 797987032209841876,
  2722506916840601925, 2803077607927797426, 16026798777574690161,
  12466612513770086848).
- `samples_outside_the_input_width_saturate`: overdrives 13 bits now.
- `the_tracker_in_the_receiver_is_the_float_one`: the bound on the measured slope's
  difference is 5·10⁻⁴ rad per subcarrier instead of 2·10⁻⁴. The largest difference was
  9.6·10⁻⁵ with two fractional bits and is 4.0·10⁻⁴ in one symbol (6 Mb/s, 6 dB, +40 ppm,
  symbol 184) and at most 1.6·10⁻⁴ in every other of 2316; the drift differs by at most
  0.00019 of a sample (was 0.00015). The measurement's own deviation at that SNR is two
  orders above.
- The other tests pass unchanged, the standard's own waveform among them
  (`g1_annex_i1`).

**Mutations** (clean build each, restored by `cp` + `touch`). The default: `in_bits` 12,
`in_shift` 2, `in_shift` 0 — all fail. `from_cfo_word` and `clock_ratio`, thirteen: the
shift one less and one more, floor instead of half to even, the limit halved, the sign,
the word cut to 32 bits, the unknown start's weight, the register floored, 0 accepted,
65536 accepted, 19 fractional bits, R fixed at 10, P fixed at 22. Twelve failed at once;
the last survived (no test left P = 22 with a saturating word) and fails since the P = 30
cases were added. After the review (below) seven more, all failing: R and P taken unclamped,
a 64-bit wrapping product, a register value of 1 refused, the register one bit wider and
one narrower, `handoff_fixed`'s width taken from the front's `z_bits`.

**`rxper` after ADR 0008.** With an integer receiver in the set (`fixed`, `fixedw`) every
receiver now starts from the same 12-bit ADC samples (the frame at −12 dBFS by a gain that
knows it, no DC offset in the scene) and the same acquisition, the integer front's
(`acquire_fixed`, its DC blocker in its own path). The integer receiver is handed
`handoff_fixed`'s stream and starts its tracker from the CFO word and the register; the
float receivers are handed the same samples less the float estimate (`ltf_dc_offset`),
rotated by `correct` at the word's frequency. Until now the float front acquired and
corrected the channel's samples and only then were they quantised to 12 bits: the rotator,
the offset's estimate and the 13 / 1 hand-off were outside `rxper`'s comparison (they were
measured in `rxagc`). Frames are seeded by the point and the frame's number (`rxagc`'s
pattern), so a report no longer depends on the thread count and the count of frames is
exact; the frames are therefore not those of the earlier reports. The float-only commands
(`awgn`, `tgn`, `soft*`, `timing`, `sfo`) keep the float front and get the new seeding
too: their committed reports were not rerun and are at their own commits.
`rxagc` still starts its integer chains through the float conversion; it moves to the word
with the gain control's timer and hold, when its reports are rerun.

**G2 results** (`rxper fixed`, 2000 frames of 1000 octets per point, clock offset uniform
in ±40 ppm; SNR at 10 % PER against the float receiver with fine soft values, worst rate
of each channel in Mb/s, and frames lost over all points of the channel):

| Channel | float 8 / 3, worst | integer, worst | most negative | frames lost, fine | float 8 / 3 − fine | integer − float 8 / 3 |
|---|---|---|---|---|---|---|
| AWGN | +0.02 dB (24) | +0.04 dB (48, 54) | −0.01 dB | 15076 | +12 | +84 |
| TGn B | +0.03 dB (36) | +0.03 dB (24, 36, 54) | −0.05 dB | 10840 | +8 | +32 |
| TGn D | +0.00 dB | +0.04 dB (9, 12) | −0.02 dB | 10534 | −6 | +50 |
| TGn E | +0.01 dB (9, 12) | +0.03 dB (54) | −0.03 dB | 11486 | −8 | +52 |

- **The integer receiver from the ADC on — the hand-off's rotator, the offset's estimate,
  13 / 1, the data path and the tracker started from the CFO word — costs at most
  +0.04 dB in a cell** against the budget of 0.2 dB for the whole fixed receiver. The
  crossings scatter by a few hundredths either way (the most negative cell is −0.05 dB),
  so single cells are at the measurement's resolution; the frame sums are the steadier
  figure: 32 to 84 frames more than the float receiver at the same soft format, of some
  10 500 to 15 000 lost.
- The sums are larger than in the report this one replaces (+10, +22, −2, +26 with the
  float front correcting the samples before they were quantised): the hand-off's rotator
  is inside the comparison now. They are still a few tenths of a percent of the frames
  lost.

**The widths** (`rxper fixedw`, frames lost of 2000, the same frames in every column; rows
AWGN 6 Mb/s 3.5 dB, AWGN 54 Mb/s 20 dB, TGn D 18 Mb/s 15.5 dB, TGn D 54 Mb/s 26.5 dB,
TGn E 54 Mb/s 26.5 dB; no column but U10 and U12 loses a frame at the two high-SNR points):

| Column | lost |
|---|---|
| float | 217 / 181 / 182 / 220 / 144 |
| the defaults, tracker from ppm | 220 / 191 / 181 / 221 / 143 |
| the defaults, tracker from the CFO word | 220 / 191 / 181 / 221 / 143 |
| every width far beyond need | 218 / 182 / 182 / 217 / 146 |
| the front's widths alone beyond need | 218 / 181 / 182 / 217 / 143 |
| the data path's alone | 221 / 194 / 182 / 221 / 148 |
| rotator L11 Q14 | 218 / 184 / 181 / 221 / 144 |
| rotator L8 | 223 / 206 / 181 / 229 / 154 |
| rotator L7 | 218 / 246 / 180 / 248 / 177 |
| rotator Q9 | 220 / 202 / 182 / 225 / 145 |
| hand-off 12 bits, two fractional (Z12 s2) | 221 / 191 / 183 / 216 / 146 |
| 13 bits, two fractional (W16 s2) | 221 / 189 / 182 / 220 / 144 |
| 13 bits, none (W16 s0) | 218 / 192 / 182 / 221 / 145 |
| FFT word 14 bits (W14 s1) | 221 / 191 / 182 / 224 / 145 |

- **The start from the CFO word loses exactly the frames the float conversion loses**, at
  every point.
- **13 / 1 against 12 / 2 and 13 / 2: within 8 frames either way at every point**
  (the default with the truncated phase, the base of these columns: 221 / 191 / 182 / 224 / 145), at
  this level (−12 dBFS, where the ADC's last bit is not what limits; the lower edge of the
  level is `rxagc level`'s). One fractional bit is enough, as is none at this level.
- **Where the default differs from float it is the rotator, and more than before:** AWGN
  54 Mb/s 20 dB loses 191 against 181 (it was 188 against 184 when only the data path's
  rotation was in integers); with the front's widths beyond need 181, with L11 Q14 184.
  Ten frames of 2000 at the steepest point of the grid, inside the +0.04 dB above. L8 costs
  15 more there and L7 55: L9 Q11 stays, and a wider table (L11) is the first place to
  buy back the difference if the budget is ever short.
- The floors that W14 s2 and W16 s4 left with a 12-bit input (33 frames at 45 dB in
  TGn E) are gone: those columns no longer exist (13 + 2 does not fit 14, 13 + 4 not 16),
  and W14 s1 and W16 s3 lose nothing at 45 dB. U10 still does (41), U12 one frame.
- The other columns are as on 2026-11-20 (C6, T8, U10, Q8 lose; the tracker's R6, M8, K8,
  V4 do not): the report has them.

Both reports are byte for byte the same rows on 10 and on 32 threads (`fixedw` was run on
both machines).

**Independent review (fresh agent, the code and ADR 0008's decisions 1 and 7, not this
entry), 2026-11-21,** on 6c94df0. No defect in the arithmetic: it rederived
`from_cfo_word` (units, sign, independence of P, the shift, no panic path for any widths),
recomputed every hand-worked number, confirmed the bound of the float comparison, that the
draws do not depend on the receiver set, the same samples and acquisition for float and
integer, the output identical at 3 threads, and `word_at` for the columns at P = 30.
Found and corrected:
- five surviving mutants of its twelve (R and P unclamped — a panic for widths `is_valid`
  refuses; a 64-bit wrapping product; a register value of 1 refused; `handoff_fixed`'s
  width from `z_bits`): tests added, all fail now;
- the rate's saturation was ±2^(P−6+R) inclusive, a limit no register width has: it is a
  signed register of P − 6 + R bits now (reachable values unchanged);
- wording: "ratios up to 1/16"; a stale comment on the ±π event (none in this run any
  more, so that branch of the test is not taken); `fixedw`'s header on "wide" (the
  acquisition is the default front's in every column) and on "round" (the same
  configuration as "word start");
- `rxper`: a missing offset estimate lost the frame for the integer receiver at 13 bits
  and decoded without removal elsewhere (unreachable today; the same now).
Its measurement of the tracker comparison against the fractional bits (rms 2.2·10⁻⁵ at two
and three, 3.4·10⁻⁵ at one, 8.1·10⁻⁵ at none; the maximum one heavy-tailed symbol) is why
the bound of 5·10⁻⁴ is recorded as close to that one sample and not as a margin.
Left as they are: `rxper` has no DC offset in its scenes, so the equivalence of the float
and integer offset removal is not shown by these reports (it is `rxagc`'s, `rx_front.md`),
nor is the 0.1 % of frames in which the two guards decide differently; `word_at`'s
narrowing branch is dead; a panicking thread would under-report; TGn D and E at 54 Mb/s
26.5 dB share a seed in `fixedw` (different channels).
Not checked by it: any run above 100 frames, `rxper fixed`, the journal's numbers,
`scripts/check.sh`.

**What this is not.** One seed per point. A gain that knows the frame and no DC offset:
the gain control, the level's lower edge and the offset are `rxagc`'s. The reports were
run at 6c94df0; the commits after it change the saturation of unreachable rates, tests,
texts and the tool's handling of a stream too short for the estimate, and `fixedw` was run
again on the final code with the same rows.

**Open**
- The second history and the replay in `RxFrontFixed`; the gain control's hold; then RTL.
- `rxagc` on the word start with its reruns: done 2026-11-21, `rx_front.md` ("`rxagc`'s other
  reports on the word start"): 26 integer cells of 3674 move, by one or two frames.
- Narrowing the tracker (R 6, M 8, K 8, V 4 lose nothing here either) before its RTL.

## 2026-11-23 · model gate + measurement + decision · the hardware's traceback window in the receiver (ADR 0010, decision 6.1a)

ADR 0010 (Context 1): `decode_ppdu_fixed` decoded the data with a traceback over the whole
block; the hardware decides a bit a fixed number of steps later (`viterbi::decode_windowed`).
Every packet error figure of this journal before this entry is the whole block's.

**Model.** `FixedOfdmConfig::traceback`: the window in trellis steps for the DATA field, 0
for the whole block; the default is `viterbi::TRACEBACK_DEPTH`. SIGNAL's 24 bits are
shorter than any window and are decoded as before. Nothing else changes.

**Gate** (`g2_rx_ofdm`, `the_data_is_decoded_with_the_hardwares_traceback_window`; a model
gate, its reference the Viterbi model's own two functions, gated in `g1_viterbi`): 60
frames of 300 octets at 54 Mb/s and 17.5 dB; for each whose SIGNAL decodes, the receiver's
PSDU is `decode_windowed` of the receiver's own soft values (rebuilt in the test from
`symbol_soft_fixed`, descrambled there), the PSDU at a window of 0 is `decode` of the same
values, a window longer than the frame is the whole block; some frames must differ between
the two, some decode and some not. Written before the change: it failed to build, then
failed on the decoder that still used the whole block (frame 1), then passed. One mutant
(the window 8 steps short): fails. `cargo test -p radio-phy --test g2_rx_ofdm` — 28 passed.

**Measurement** (`rxper fixedw 2000` on the build server, 4 min; the report
`reports/rx_ofdm_fixedw.txt` is regenerated: frames lost of 2000, 1000 octets, the same
frames in every column, clock offset uniform in ±40 ppm; the column `whole block` is the
model's defaults with a window of 0 and reproduces the old report's `word start` to the
frame, 220, 191, 0, 181, 221, 143, 0):

| Point | float | whole block | 48 | 64 | 80 | **96** | 128 | 192 |
|---|---|---|---|---|---|---|---|---|
| AWGN 6 Mb/s 3.5 dB | 217 | 220 | 220 | 220 | 220 | **220** | 220 | 220 |
| AWGN 54 Mb/s 20 dB | 181 | 191 | 361 | 239 | 208 | **195** | 192 | 191 |
| TGn D 18 Mb/s 15.5 dB | 182 | 181 | 247 | 211 | 190 | **186** | 184 | 182 |
| TGn D 54 Mb/s 26.5 dB | 220 | 221 | 286 | 245 | 229 | **224** | 221 | 221 |
| TGn E 54 Mb/s 26.5 dB | 144 | 143 | 225 | 176 | 153 | **144** | 143 | 143 |

(54 Mb/s at 35 and 45 dB: no frame lost in any column.)

1. **The window of 64 that R0-10's G2 chose loses 11 to 25 % more frames** than the whole
   block at the three points coded at rate 3/4 (239 against 191, 211 against 181, 245
   against 221, 176 against 143), and nothing at rate 1/2. Its G2 figure, 0.024 dB, was
   the bit error rate of BPSK in white noise at 10⁻⁴: a frame of 1000 octets is lost by
   one wrong bit in 8000, and a rare wrong decision of the window is enough.
2. A window of 96 loses 1 to 5 frames of 2000 more than the whole block (1 to 3 %), 128
   at most 3, 192 none.
3. Not converted to dB: the slopes of the error rate at these points are in
   `rx_ofdm_per.txt` and were not applied. Against the 0.2 dB budget the window of 64 is
   probably over it in the fading rows; 96 is a few hundredths.

**Decision (the founder, 2026-11-23, asked with this table): the window is 96.**
`viterbi::TRACEBACK_DEPTH` = 96; ADR 0010's decision 4 is amended (90 bits a survivor for
58, the last octet 0.2 µs later). The other columns of `rx_ofdm_fixedw.txt` are now
measured with the window of 96 and moved by a few frames with it.

**What this is not.** One seed per point, 2000 frames, 1000 octets: longer frames lose
more to a window, shorter ones less. Rates 2/3 (48 Mb/s) and 9, 12, 24, 36 Mb/s not run.
`rxper fixed` (the full G2 grid, 2.3 h) was not rerun: the float column there decodes
over the whole block, so the integer receiver's loss against it grows by what this table
shows. `rxper stream`, `rxagc` and their reports are older than the window.

**Open**
- The full G2 grid and the `stream` and `rxagc` reports with the window of 96.
- The window's loss on the longest frame and at 48 Mb/s.

## 2026-11-23 · decision · the order of ADR 0010's next steps, and when the reports are rerun

Asked of the founder at the start of the session, each on its own, with a recommendation:
1. **The Viterbi decoder's RTL and its run through the open flow first, then the streaming
   data path `RxDataFixed` (6.1b) and its schedule (6.1c), one after the other** (ADR 0010
   allowed them side by side). The founder: first the one, then the other, as recommended:
   the decoder's area and timing can still change decision 4. The RTL's record is
   `viterbi.md` (2026-11-23).
2. **`rxper stream` and `rxagc` are rerun with the window of 96 when the streaming data
   path's model exists**, not now (recommended): the stream's reports will then be made
   through `RxDataFixed` anyway. Until then `rx_ofdm_stream*.txt` and the `rxagc` reports
   stay as measured, with the whole-block traceback.
   The full G2 grid (`rxper fixed 2000`) with the window is running on the build server
   (started 2026-11-23); its entry follows when it is in.

## 2026-11-23 · G2 rerun · the full grid with the window of 96

Command: `rxper fixed 2000` on the build server (sources of `main` at 3ae897f, the window of
96 in `decode_ppdu_fixed`; docker `ubuntu:24.04`, about 4 h beside other work). Report:
`reports/rx_ofdm_fixed.txt`, replacing the one measured with the whole-block traceback. The
two float columns decode over the whole block as before and repeat the old report to the
frame; only the integer column moved.

Loss of the integer receiver against float at PER 10 %, worst cell per channel (dB):

| Channel | whole block (old report) | window 96 |
|---|---|---|
| AWGN | +0.04 | +0.07 (54 Mb/s) |
| TGn B | +0.03 | +0.04 (54 Mb/s) |
| TGn D | +0.04 | +0.08 (9 Mb/s) |
| TGn E | +0.03 | +0.07 (9 Mb/s) |

The worst cell of the whole grid went from +0.04 to +0.08 dB, within the 0.2 dB budget.
What moved is at the rates coded at 3/4 (9, 18, 36, 54 Mb/s), as the measurement of 6.1a
said. Loss at the PER-10 % crossing, as the report's summary lines give it; one seed a
point. The journal's last open item "the full G2 grid with the window of 96" is closed;
`stream` and `rxagc` wait for `RxDataFixed` (the decision above).

## 2026-11-23 · G0 + gate · ADR 0010 step 6.1b: the streaming data path (`RxDataFixed`)

**Block.** `radio_phy::rx_data_fixed::RxDataFixed`: the hand-off's beats in, one at a time;
out, as events in order: `Verdict` (the stream's tag, SIGNAL's `SignalVerdict` or `None`),
`Start` (the SIGNAL field, the frame's end at the antenna), `Octet` (the PSDU descrambled,
the seed and SERVICE with the first), `End` (a status). Golden: `decode_ppdu_fixed` and
`decode_signal_checked_fixed` — its arithmetic is theirs (`channel_with`, `symbol_with`,
`signal_checked`, the seed's search, now one function `scrambler_seed_of` that both use).

**G0: what it holds.** The long training field (128 samples, for the channel) until
SIGNAL's verdict, then one FFT window of 64 samples. One symbol after another (ADR 0010,
decision 2): symbol i + 1's window starts at its nominal place plus the tracker's shift as
symbol i's step left it, so 15, 16 or 17 samples pass between two windows. No addressed
buffer of samples.

**G0: the decoder.** `radio_phy::viterbi::WindowedViterbi`: `decode_windowed` as a stream,
soft values in whole puncture periods (a symbol), bit i out in the push that brings the
trellis `depth` steps past it, the last `depth` bits before the anchor (16 + 8·LENGTH + 6)
from state 0 in the push that reaches it; the pad is not decoded. The add-compare-select step
is now one function (`acs`) shared with the block decoders. It keeps the survivors of the
last depth − 6 steps: a decided bit is the top bit of the state after i + 1 steps, which is
bit 0 of the state after i + 6, so the walk's first five steps back read nothing that matters
— the register exchange's 90 bits a survivor for a window of 96 (ADR 0010, decision 4).
Found by mutation: rings of depth + 1, depth, depth − 1 … depth − 6 all passed the test; one
of depth − 7 fails it.

**G0: ADR 0010's Context 3, settled** (the founder to see in the PR):
1. *A scrambler seed of zero* is known from the first seven SERVICE bits, before the first
   octet: no octet, `End(Seed)`.
2. *A window past the stream's end* (the end mark first): `End(Truncated)`, after the octets
   already out.
3. *The number of data symbols* for the verdict: `SignalVerdict::of`'s.
4. *An abort mark after some octets*: `End(Aborted(kind))`; the frame check is the MAC's.
5. *A new packet's first beat while the last is being decoded*: the last is finished first,
   the new stream waits in the hand-off's history. Here nothing takes time (a frame is done
   at the beat that completes its last window); that the wait fits is 6.1c's. A first beat
   with no mark before it ends the packet in flight as `Aborted(Acquisition)` (the hand-off
   always marks; defensive, not reached by the gate).
6. *The frame's end at the antenna*: with the start, in samples from the stream's first one
   (208 + 80·N_SYM, by the rate and length, not by the tracker); the top level adds the
   stream's place.

**Evidence** (commit 99f21a8; `cargo test -p radio-phy --test viterbi_stream --test
g2_rx_data_stream`; the workspace's tests green; `make -C hw vectors`: no file changed, so
the shared `acs` and the factored seed search change no bit).
- `viterbi_stream.rs`: 252 random blocks (three code rates; depths 1, 2, 7, 64, 96, 300 and
  unbounded; anchors anywhere in the block; pieces of 12 to 96 values) equal to
  `decode_windowed` up to the anchor; a bit comes out exactly `depth` steps after it; a piece
  of a partial puncture period is refused. Mutants: the flush from the best state instead of
  state 0, the best state a step early, no clamp of the window to the anchor, the flush
  reversed, the survivor ring one short: all fail.
- `g2_rx_data_stream.rs`, through the front: `RxHandoffFixed` with `RxDataFixed` as its
  reader (every beat taken, the verdict back 50 periods later, as `rxper stream`; the verdict's
  pace off its default), each stream compared when its mark comes with the whole-buffer
  decoder on the same samples: the verdict and its beat, the start, the seed, every octet, the
  status; SERVICE zero on clean right frames; the frame's end against the hand-off's end mark
  (12 later: the back-off and `HANDOFF_TAIL`) where the verdict came in time. Scenes: the
  eight rates at 1, 24 and 300 octets with ±20 to ±40 ppm; 2000 octets at 6 Mb/s and ±40 ppm;
  480 frames of 4 to 6 octets at −1 to 6.5 dB; a frame starting inside another's data.
  Result: **409 streams decoded as the buffer decodes them (182 right PSDUs, the rest wrong
  octets handed on as the MAC would get them), 4 SIGNAL failures, 3 seeds of zero, 7 aborts,
  4 window moves, 13 frame ends against the mark; 0 differences.**
- The same file, from the buffer: 8 frames (every rate, ±40 ppm) cut every 37 samples and
  closed by an end mark: 177 streams `Truncated` exactly where the buffer's decoder says so,
  the rest decoded.
- The gate was written after the code, so it was shown to bite by mutation: 14 mutants of
  `rx_data_fixed.rs` — the window without the tracker's shift; no end on a failed SIGNAL; a
  seed of zero taken as 1; the octet's bit order; a cut stream reported decoded; the whole-block
  traceback; SERVICE's head, and its reserved bits, not descrambled; the anchor a step late;
  an abort reported as truncated; one octet too many; the pilots' polarity a symbol off; the
  verdict by the default pace; the frame's end a window short — **all 14 fail**. (The last
  two passed the first version of the gate, which compared neither; it does now.)
- Found on the way: a seed of zero decided from the first data symbol and then an abort mark —
  the buffer's decoder says `Truncated` because it wants the whole stream first. The streaming
  answer (`Seed`, rule 1) is the right one; the gate runs the buffer's decoder on such a stream
  padded with zeros, which cannot change bits the window has already decided.

**Not covered**
- Time: the order of the events only. Cycles, the shared CORDIC, divider and multipliers,
  and whether a new stream's wait fits the history are 6.1c (the schedule in clocks).
- A first beat with no mark before it (rule 5's defensive case); an overrun mark (the reader
  here always has room).
- `traceback = 0` (the whole-block decoder) through `RxDataFixed`: equal by
  `viterbi_stream.rs`'s unbounded depth, not run through the stream.

**Next.** `rxper stream` and `rxagc` rerun with `RxDataFixed` as the reader (the decision of
2026-11-23 above); then 6.1c, the schedule in clocks.

## 2026-11-23 · reruns · `rxper stream` and `rxagc` through `RxDataFixed`, window 96

The decision above ("rerun when the streaming data path's model exists") carried out: both
tools now read the hand-off's stream with `RxDataFixed` (its `Verdict` event carries SIGNAL's
check, which `rxagc`'s columns read; `g2_rx_data_stream` compares it). Before the long runs,
the old tools (buffer reader, `decode_ppdu_fixed`) and the new ones were run side by side at
10 to 20 frames (`rxper stream 20`, `rxagc loop 10`, `rxagc per 20`): reports equal byte for
byte but for the header's lines that name the reader.

Command: `rxper stream 2000`, `rxagc loop|release|level|dc 2000` on the build server (branch
`r0-09-rxdata` at 34bd75e, the tree of d658771; docker `rust:1-slim`). Reports replaced:
`reports/rx_front_stream.txt`, `rx_front_agc_loop.txt`, `rx_front_agc_release.txt`,
`rx_ofdm_agc_level.txt`, `rx_ofdm_agc_dc.txt`, and (its own commit, the same run)
`rx_ofdm_agc_per.txt`.

What moved against the reports measured with the whole-block traceback:
- **Frames lost: the window's cost, where 6.1a put it.** `level`, AWGN 54 Mb/s: the integer
  columns lose 8 to 30 more of 2000 per row (2 to 3 %), the `stream` column 10 to 15 more; the
  float columns, which decode over the whole block, repeat to the frame. Elsewhere in `level`
  and `dc`: 0 to 2 frames a cell. `stream`: whole/slice/stream 191/189/189 → 195/194/194 (AWGN
  54 Mb/s 20 dB), 181/179/179 → 186/185/185 (TGn D 18 Mb/s), 221/217/217 → 224/219/219 and
  143/145/145 → 144/148/148 (TGn D, E 54 Mb/s); the stream still loses no frame the slice
  decodes (s/s 0 / 0 in every row). `loop`, `release`: 0 to 2 frames a cell (1727 → 1729 in the
  worst; one cell of `release` 2 → 3).
- **Streams ended by a new declaration** (`loop`, `release`, the third number of a cell): 0 to
  9 fewer per cell. Not the window: with `RxDataFixed` a frame whose last window is in before
  the abort mark (which comes in the hand-off's tail) is decoded and handed on, as ADR 0010's
  Context 3, rule 5, settles it; the old reader decoded only at an end mark. The column now
  counts the streams aborted before the data path had finished.
- The acquisitions declared, the streams stopped on a failed SIGNAL and the frames with a
  gain change (the cell's other three numbers) are unchanged in every cell.

The founder's decisions that rest on these reports (decision 2's amendments: the hold, the
clip release, the release by rate) keep their margins: the cells they were taken on move by
at most 2 frames of 2000.

**`rxagc per`** (the same run, finished later): 51 of 126 rows move, by a few frames, at the
rates coded at 3/4. SNR at 10 % PER against 'float known' (which decodes over the whole
block), integer columns, worst per channel: AWGN 54 Mb/s int 12/2 −0.03 → +0.00 dB, 36 Mb/s
+0.01 → +0.03; **TGn D (static) 36 Mb/s: +0.16 → +0.27 (int 13/1)**, 9 and 18 Mb/s +0.04 →
+0.10. Against the column 'float' behind the same gain control (also over the whole block)
the 36 Mb/s point is +0.16 (it was +0.05): the window of 96 costs about 0.1 dB there, inside
the 0.2 dB budget, and larger than the +0.08 of the G2 grid (`rxper fixed`, no gain control) by
about the spread of one seed a point at 2000 frames (±0.05). The 'stream' column moves with
the integer ones (TGn D 36 Mb/s −0.83 → −0.81; its offsets against 'float known' are the
loop's own hold and front, as before).

## 2026-11-23 · G0 + gate · ADR 0010 step 6.1c: the data path's schedule in clocks (`RxDataSchedule`)

**Block.** `radio_phy::rx_data::RxDataSchedule`: `RxDataFixed` on a schedule in clocks. It
is a reader of the hand-off (`rx_handoff::HandoffReader`), so `run_handoff` runs the front's
stream and this data path together, the verdict going back in the cycle the schedule gives
it. The model decides what comes out (every beat taken is pushed into `RxDataFixed`, and its
events are given back in its order); the schedule decides when: the reader's ready, each
window's transform, each job on the shared units, the trellis steps, and the cycle of every
event. The module's text is the G0 in full; in short:

**G0: the structure** (the decision here):
- *The reader*: T1, T2, SIGNAL and the first data symbol at places known at the first beat
  (SIGNAL's fit is identically zero, ADR 0010 decision 3). Data symbol i + 1's window waits
  for symbol i's shift (cycle Sᵢ + 1), but the samples before the earliest place it can have
  (the old place less one: a shift moves a sample a symbol at most) are taken and dropped
  whenever they come. Two window stores, each held from its first sample to its transform's
  start + 64. After the last window, or once the model has ended the frame, the tail is
  taken and dropped; after a mark nothing is taken until the packet's last event is out
  (Context 3's rule 5).
- *One transform at a time*; the channel from T2's bins; per symbol the products unit (four
  pilots, the two pair products as soon as the pilots are registered, the 48 data products
  around them); the CORDIC, iterative, in a fixed order (SIGNAL: the common phase first, the
  pair angles after, as they feed only the fit's sums; a data symbol: the pair angles, then
  the phase); the divider, serial, in a fixed order (BPSK's scale, the two coefficients and
  the variance from the channel; per data symbol its fit; the data's scale after the first
  fit, asked at the verdict); the rotator (the pilots by θ, then the soft pass); a soft buffer
  of two symbols; the decoder a step a clock, the bits out `depth` steps late and the window's
  last bits from state 0 a bit a clock; the products' store free once the soft pass has read
  it.
- *Quotient widths*: the scale bit-length(A) + 1 (A·2ⁿ/Σg lies in (A, 2A]: 18 bits for BPSK,
  20 for 64-QAM at 8 / 3), the coefficients K − 2 = 14, the variance V + 2 = 12 (it is compared
  with 3 nominal ones), the fit P + R − 4 = 28 (the model's saturation of δ).

**G0: the allowances** (`DataTiming::default()`; RTL that does not exist yet, each replaced
when its block has RTL): FFT 96 a transform (ADR 0010's figure; `fft64`'s G0 settles it),
its window read in 64; channel 110 (two passes over 52 bins); products 3; CORDIC 18 an angle;
a division its quotient bits + 2; the fit asked 5 after the inner angle, θ 2 after the
quotient; rotator 4; soft pass 9 from a subcarrier's issue to its values written, six scale
products (one subcarrier a clock at every modulation); the best state's tree 3; SIGNAL's
checks 10 after its 24th step; an octet 1 after its last bit.

**The table of ADR 0010's decision 3, made exact** (24 octets at 54 Mb/s, one data symbol,
beats offered every cycle; ADR 0010 counts from the declaration's tick t, the first beat
being t + 161): T1, T2, SIGNAL, data transforms done at 160, 256, 352, 448 after the first
beat (ADR: 321, 417, 513, 609 after t — the same); the channel 366; SIGNAL's φ 398, its soft
values 455, **the verdict 489 (650 after t; ADR ≈ 650)**; the data symbol's θ 531, φ 557, soft
values 614, its 214 steps 615 … 828; **the last octet 922 (1083 after t; ADR ≈ 1070)**: the
flush puts octets 12 to 23 a bit a clock behind the anchor's step. Worked by hand in the
module's text and held to the cycle by the gate.

**Evidence** (commit bf717ee; `cargo test --release -p radio-phy --test
g2_rx_data_schedule`, 7 tests green; clippy clean):
- *The table by hand*: every window (first, last, transform, bins), every division (asked,
  start, quotient), SIGNAL's and the data symbol's products, angles, θ, φ, scale, soft pass
  and steps, the verdict, the start and all 24 octets at the cycles worked by hand.
- *The pace*: a frame of 1500 octets at each of the eight rates, beats offered every cycle:
  **245 clocks from one shift to the next at every rate** (the window 1 + 64, the transform
  1 + 96, the pilots 6, the pair products 4, two angles 36, the fit 5 + 30 + 2): 2.6 times real
  time (ADR 0010: 215 to 280 clocks, 2.3 to 3 times). The decoder's 216 steps a symbol at
  54 Mb/s do not limit it; the tracker's loop does.
- *With the front* (`run_handoff` with the schedule as its reader, the verdict back in its
  cycle): the eight rates at 1, 24 and 300 octets, ±40 ppm, 30 dB — every PSDU right, the
  events the model's on the beats taken, every strobe the hand-off saw a verdict event of the
  same cycle and tag, no overrun. **The verdict 7.20 to 7.35 µs after SIGNAL's end at the
  antenna (ADR 0010: 6.9 to 7.5); the last octet 6.06 µs after the frame's end for 24 octets
  at 54 Mb/s (ADR: 5.6 to 6.2), 1.9 to 4.5 µs for a frame of one octet, 2.1 to 2.8 µs for 300
  octets** (caught up with: one symbol's work behind the antenna). So ADR 0010's SIFS budget
  stands: about 9 µs of the 16 left after the MAC's decision.
- *Rule 5*: two frames of 1500 and 24 octets at 54 Mb/s and then one at every rate, each a
  SIFS after the last: all decoded; the reader's closest approach to the history's end is 215
  samples to spare of 512 — the same as for a frame alone: it is the acquisition's own lag
  at the first beat, and the wait for the last frame's end adds nothing. A stream cut by an
  abort mark just after a data window: the end comes after that window's octets (more than
  100 clocks after the mark), and the next stream's first beat after the end. A frame 10 dB
  stronger inside another's data: the first aborted, the second decoded.
- *The stores*: one window store delays T2's and SIGNAL's first samples to the transform's
  read; a soft buffer of one symbol makes each soft pass wait for the last symbol's steps, and
  then the products' store makes the next symbol's products wait (more than 10 times in a
  frame of 600 octets at 54 Mb/s).
- *Mutants* (the gate was written beside the code, so it was shown to bite): a store too many;
  the strobe a cycle late; no wait after a mark; no guard sample taken early; one fewer taken
  early; the transform in its window's last cycle; the pair products a slot early; SIGNAL's
  phase after its pair angles; the data's scale asked at 0; no soft-buffer slot; the products'
  store free when the soft pass starts; the flush without the tree's latency — **all 12
  fail**. Two waits of the first version were dropped because no latency makes them bind,
  which their mutants showed (no cycle changed): the soft pass reading a data product before
  it is registered (D₀ > φ ≥ P + 3 + product + 4 + rotator, the product of subcarrier j
  registered by P + 6 + j + product), and a data symbol's fit before the previous symbol's
  sums (its angles follow that symbol's on the CORDIC). The argument is in the module's text.

**Not covered**
- The allowances themselves: no block behind the hand-off has RTL yet. Each block's RTL is
  held to its line of this schedule when it comes (ADR 0010, decision 6.2: the top level
  "a cycle at a time against the schedule model").
- The FFT's bin stores (T1's bins kept for the channel, the symbols' bins until the products
  have read them) are not modelled: `fft64`'s G0 with its architecture.
- The hold's and the patience's interplay with the verdict's exact cycle beyond these scenes
  (`g2_rx_handoff_schedule.rs` gates the hand-off for any reader).
- A first beat with no mark before it; `traceback = 0` (the whole-block decoder has no
  schedule: it is not the hardware's).

**Next.** RTL in ADR 0010's order: the Viterbi decoder's gated clock and the decoder's G3,
then `fft64` (its G0 with the architecture first).

## 2026-11-24 · the schedule model's SIGNAL check from the RTL

`DataTiming::signal_check` 10 → **30**: `hw/rtl/rx_signal.sv` behind `viterbi.sv` gives the
verdict 29 edges after the edge that took SIGNAL's last step (the decoder's flush, a bit a
clock, which the allowance had not counted; `docs/gates/rx_signal.md`), 30 cycle to cycle. In
the hand-worked table of `radio_phy::rx_data` the verdict and the start move from 489 to **509**
after the first beat (650 → 670 after the declaration's tick: about 0.12 µs of ADR 0010's SIFS
budget, which had some 9 µs left); nothing else in the table moves, since the data's scale,
asked at the verdict, waits for the divider until 529 as before. Evidence: `cargo test --release
-p radio-phy --test g2_rx_data_schedule`, 7 tests green with the table's 489 replaced by 509 (and
held at 489 before the change). Open: `viterbi_out` (3) against the RTL's 5, with the top level.

## 2026-12-14 · G0 · R0-17: combining over one to eight chains (float first)

ADR 0009 (accepted 2026-11-20): a link uses one to eight receive chains, combined per
subcarrier, u = Σᵢ Zᵢ·Hᵢ*, g = Σᵢ |Hᵢ|², the form the integer data path already has for one
chain. This entry specifies the float step; the integer path (`rx_ofdm_fixed`, G2) follows
with its own G0 (widths: u and g grow by log₂N bits; the shift shared by the chains).

**Interface.** `equalise_chains(windows, channels, polarity_index, modulation, cfg,
tracking)`: one 64-sample FFT window and one channel estimate per chain, the same symbol
index, modulation, settings and tracker for all. Assumed and stated: the chains of a link
share one oscillator and one sample clock (one CFO, one sampling offset) and are sampled
together, so one window position and one tracker serve them all; the CFO is removed before,
as for one chain. Each chain's own synchronisation (ADR 0009 counts it per chain) is the
front's question, not this block's. **Open:** ADR 0009's prototype builds eight chains from
four two-channel transceivers, each with its own receive synthesiser. A fixed phase between
synthesisers is absorbed by each chain's H, but the assumption needs one reference clock for
all transceivers of a link (else each chain has its own CFO and sampling offset), and the
relative phase noise of two synthesisers gives each pair of chains its own common phase,
which one φ does not track. To settle before the integer step and in R0-16: per-chain
(or per-transceiver) common phase before the sum, or a shared LO.

**What changes against one chain** (`equalise`, IEEE 802.11-2020 §17.3.5.9 pilots and
§17.3.3 estimate unchanged per chain):
- data point k: Σᵢ Zᵢ(k)·Hᵢ*(k) · e^(−j(φ + k·slope)) / (Σᵢ |Hᵢ(k)|² · K_MOD) on the grid;
  its weight Σᵢ |Hᵢ(k)|² over the mean of Σᵢ |Hᵢ|² over the 52 used subcarriers;
- the pilots: P(k) = Σᵢ Zᵢ(k)·Hᵢ*(k) with the transmitted sign removed; the common phase
  and the timing measurement from them as for one chain, the timing's gains Σᵢ |Hᵢ(k)|²;
- N = 1 is `equalise` exactly (the same operations in the same order; `equalise` becomes
  the case N = 1).

**G1 references** (`crates/radio-phy/tests/g1_rx_combine.rs`):
1. N = 1 against `equalise`: equal to the bit, points, weights, phase and tracker state.
2. Maximal-ratio combining's textbook gain on independent noise: N chains of equal gain and
   equal noise give N times one chain's SNR on the equalised points (Goldsmith, Wireless
   Communications, §7.2.4: γ_Σ = Σᵢ γᵢ), measured as the error variance at N = 1, 2, 4, 8.
3. Diversity in Rayleigh fading: BPSK hard decisions after combining L independent
   unit-power Rayleigh chains with a known channel against the closed form (Proakis, Digital
   Communications, 4th ed., eq. 14.4-15): P_b = ((1−μ)/2)^L · Σ_{k=0}^{L−1} C(L−1+k, k)
   ((1+μ)/2)^k, μ = √(γ̄/(1+γ̄)), γ̄ the mean SNR per chain, for L = 1, 2, 4.

## 2026-12-14 · G1 · R0-17: the float receiver combines N chains by maximal ratio; the textbook gain and Proakis' diversity curve hold, N = 1 is the receiver as it was

Command: `cargo test --release -p radio-phy --test g1_rx_combine -- --nocapture` (rustc
1.100.0): 7 passed, 44 s. Model: `rx_ofdm::equalise_chains`; `equalise` is now its case N = 1.
The test was written first and failed to compile (no `equalise_chains`).

- **MRC gain on independent noise** (Goldsmith §7.2.4): unit-modulus channels of random phase,
  equal noise (n0 0.1), QPSK, 3000 symbols × 48 points: the equalised points' error variance
  0.19978, 0.09979, 0.05003, 0.02497 at N = 1, 2, 4, 8, a gain of 3.015, 6.013, 9.031 dB
  against 3.010, 6.021, 9.031 (bound 0.1 dB).
- **Rayleigh diversity** (Proakis eq. 14.4-15): BPSK hard decisions after combining L
  independent unit-power Rayleigh chains with the true channel, at γ̄ = 0, 5, 10 dB per chain,
  at least 2000 errors and 96 000 bits a point: L = 1: 1.453e-1, 6.299e-2, 2.318e-2 against
  1.464e-1, 6.418e-2, 2.327e-2; L = 2: 5.942e-2, 1.203e-2, 1.630e-3 against 5.806e-2,
  1.183e-2, 1.599e-3; L = 4: 1.109e-2, 5.126e-4, 9.747e-6 against 1.110e-2, 5.073e-4,
  9.698e-6; every point within 4 binomial standard deviations.
- **The pilots combine too**: the common phase from N = 4 chains' pilots has 4.08 times less
  error variance than from one (20 000 symbols each; bound 4 ± 0.4).
- **Without noise** the points are the transmitted 16-QAM symbols for any N = 1…8 Rayleigh
  channels (1e-9), and the weights are Σᵢ|Hᵢ(k)|² over its mean, computed in the test.
- **N copies of one chain** (same window and estimate, pilot and timing tracking on, the tracker starting at
  40 ppm, the window drifting 0.02 samples a symbol):
  points, weights, phase and tracker equal one chain's over 40 symbols (1e-9; the receiver
  uses only ratios of u and g).
- **N = 1**: the test against `equalise` now checks only the wrapper. That N = 1 is the
  receiver as it was is shown by every single-chain gate of the crate, unchanged and passing
  on this code (`cargo test --release -p radio-phy`).
- Refused: no chain, a different number of windows and estimates, a short window.

**Mutants** (`equalise_chains`, restored with `cp` and `touch`): 10 run, 10 fail — g from the
first chain only, u from the last chain only, u summed with the wrong sign, no conjugate,
√|H|² for |H|², only the first window's FFT, the mean gain from the first chain, the pilots
from the first chain, the timing's gains from the first chain, the length check removed. In
the first round 4 of them passed (√|H|², the mean gain, the pilots, the timing's gains: the
first tests had tracking off and unit-modulus channels); the noise-free, copies and pilot
tests were added for them. The equal-gain test alone would pass equal-gain combining too
(unit-modulus channels); the Rayleigh and noise-free tests pin the weights to MRC.

**Not done here.** The integer data path (`rx_ofdm_fixed`: u and g grow by log₂N bits, the
estimate's shift shared by the chains), its G2 against this float model, the chains in the
whole receiver (`decode_ppdu` over N streams) and antenna selection: next, under R0-17.

## 2026-12-14 · decision · the founder on the chains' oscillators (R0-17)

The open point of the G0 above, decided by the founder (2026-12-14): **one reference clock for
all transceivers of a link is a hard requirement** (one CFO and one sampling offset for all
chains), and **the common phase is estimated and removed per transceiver before the sum**
(each synthesiser's phase noise its own). Today's `equalise_chains` takes one φ for all
chains; the per-transceiver φ (a pilot sum and a CORDIC per transceiver, the chains grouped by
transceiver) comes with the integer step, and its G1 with a channel whose transceivers have
independent phase noise.

## 2026-12-14 · G1 · R0-17: the common phase per transceiver (float); one transceiver is the one-phase receiver to the bit

Command: `cargo test --release -p radio-phy --test g1_rx_transceivers -- --nocapture` (rustc
1.100.0): 7 passed. Model: `rx_ofdm::equalise_transceivers(windows, channels, transceiver, …)`,
`transceiver[i]` chain i's transceiver; `equalise_chains` is its case of one transceiver. Test
written first, failed to compile (no `equalise_transceivers`).

**What it does** (the founder's decision above): per transceiver t the pilots
P_t = Σ_{i∈t} Zᵢ·Hᵢ*·s and φ_t = ∠Σ_k P_t(k)·e^(−j·k·slope); the timing sums each
transceiver's pilot-pair products (P(21)·P(−21)*, P(7)·P(−7)*), in which φ_t cancels; the data
point Σ_t u_t·e^(−j(φ_t + k·slope)) / (g·K_MOD), g over all chains. The pairs' weights (and the
measurement's variance the tracker is told) come from each transceiver's pilot gains,
`timing_weights`: w = (Σ_t A_t)² / Σ_t A_t·(a_t + b_t), A_t = a_t·b_t, which is the
single-chain ab/(a + b) for one transceiver (kept in that form, to the bit). Cost against one
phase: per transceiver a pilot sum, an angle, the two pair products and their gains.

- **One transceiver is the receiver as it was, to the bit.** In the repo,
  `one_transceiver_is_equalise_chains` only checks the wrapper (N = 1, 2, 4, 8, 64-QAM). The
  evidence is outside it, run once: a seeded dump of `equalise_chains` (N = 1, 2, 3, 8, 200
  symbols, tracking on / timing off / pilots off; every point, weight and phase as f64 bits
  and the tracker) from this branch and from `origin/main` b2b4a93: 2400 lines, identical
  (`cmp`). And every single-chain gate of the crate passes unchanged.
- **Without noise, each transceiver's phase is removed exactly**: 8 chains on 4 transceivers,
  each ψ_t wandering (0.3 rad a symbol), the window drifting 0.03 samples a symbol, 60
  symbols: points and tracker equal to the same receiver on the signal without ψ (1e-6/1e-9),
  each φ_t is that run's φ_t + ψ_t, and the first symbol is the transmitted QPSK exactly. (The
  reference is the same receiver, not one common phase: each φ_t, weighted by its own chains,
  sees a little of the slope the tracker has not learnt yet.)
- **The combining gain survives wandering phases**: 4 Rayleigh chains on 2 transceivers,
  n0 0.1, 4000 symbols, timing off, error variance weighted by the combined gain: one
  oscillator 0.05692; phases wandering 0.5 rad a symbol: per transceiver 0.05882 (+0.14 dB,
  bound 0.5 dB, the cost of two phase estimates from two chains' pilots each), one common
  phase 0.81302 (+11.55 dB, bound > 3 dB).
- **The timing uses every transceiver**: the raw timing measurement's variance with 4
  transceivers of one chain each (unit-modulus channels, independent ψ) is 3.92 times less
  than with one (2.558e-5 against 6.532e-6; bound 4 ± 0.6, 4000 symbols each, n0 0.05).
- **The timing's variance model holds for every grouping** (found by the pre-PR review: the
  first version weighted the pairs by the gains summed over all chains, h(Σa, Σb), which
  overstates a split pair's weight; the review measured ×1.2–1.7 understated variance in
  Rayleigh). Rayleigh chains, n0 0.01, 20 000 symbols, a fresh tracker each: mean(measured² ×
  42²·w_outer + 14²·w_inner) is 0.0050 for 4 chains on one transceiver, 0.0050 on two (ratio
  1.004) and 0.0051 on four (1.016); 2 chains on one and on two transceivers 0.0051 and 0.0051
  (0.999). Bound ±10 %.
- **Crossed fades give no timing measurement**: transceiver 0 hears only +7/+21, transceiver 1
  only −7/−21: no transceiver has both ends of a pair, the tracker's covariance is unchanged;
  the same chains on one transceiver do update it.
- Refused: a grouping of another length, a transceiver with no chain, no chain.
- `Equalised::common_phase` is transceiver 0's φ; the per-transceiver phases are returned
  beside it. `receive` (single chain) logs it unchanged; to revisit when the whole receiver
  takes N streams.

**Mutants** (`equalise_transceivers`, `track_timing`, `timing_weights`; restored with `cp` and
`touch`): 12 run, 12 fail — the pair weights from the totals (the first version), the weights
without the square, each transceiver's gains over all chains, transceiver 0's φ for all, the
timing from the first transceiver's products only, from the last only, from the summed pilots
(one phase), u over all chains in each transceiver, the data from transceiver 0 only, φ's
sign, the gap check and the length check removed. In earlier rounds the first-transceiver
timing mutant passed (the noise-free test compares two runs of the same code) until the
timing-variance test was added, and the totals weighting passed every test until the
calibration and crossed-fades tests.

## 2026-12-15 · G0 · R0-17: the integer data path over N chains on T transceivers

The float model of the two entries above (`equalise_transceivers`) in the integer path of
`rx_ofdm_fixed`, the hardware's arithmetic. **One transceiver of one chain is today's path to
the bit**, so every existing G2/G3 gate and vector stays as it is; the new widths only appear
for N > 1.

**Channel (per link, once a packet).** Each chain keeps its Hs_i (W + 2 bits, as today). The
gain is summed before the packet's shift: g_full(k) = Σᵢ |Hs_i(k)|² (2W + 5 + ⌈log₂N⌉ bits),
one shift for the link so that max g_full fits U − 1 bits, g(k) and Σg as today. Each
transceiver's pilot gains G_t(k) = Σ_{i∈t}|Hs_i(k)|² at the four pilots, after the same
shift, for the tracker's constants.

**Products (per symbol).** u_t(k) = Σ_{i∈t} Zᵢ(k)·Hs_i*(k) at full width, then the shift and
saturation to U bits as today (one rounding per transceiver, not per chain). Pilots per
transceiver p_t (U + 1 bits); φ_t = the CORDIC's angle of Σ_k p_t(k) turned by −k·θ, as
today's φ per transceiver. Data: v(k) = Σ_t rotate(u_t(k), −(φ_t + k·θ)), saturated to U bits
(the combined point is as large as one chain's of the same total gain; G2 counts saturations),
then the demapper with g(k) and the soft scale from Σg as today.

**Tracker.** The pair products Σ_t p_t(hi)·p_t(lo)* summed at full width before the CORDIC
(one angle per pair, as today). Constants from the per-transceiver gains: with
S = Σ_t A_t, A_t = G_t(a)·G_t(b), and D = Σ_t A_t·(G_t(a) + G_t(b)) for each pair, the float
weight is S²/D; cleared of divisions N_o = S_o²·D_i, N_i = S_i²·D_o (both today's N times the
common factor A_o·A_i when T = 1, so the quotients are the same; **for T = 1 today's form is
kept**, to the bit and to the width). D, the coefficients and the variance from N_o, N_i as
today (cut to M bits first). The width before the cut grows from ≈ 3·(U − 1) + 2 to
≈ 7·(U − 1) + 3·⌈log₂T⌉ + 5 bits for T > 1 (S ≈ 2g + log₂T bits, D ≈ 3g + 1 + log₂T, N = S²·D;
≈ 116 for U = 16, T = 4; corrected 2026-12-15 after the pre-PR review, the first text said
4·(U − 1)): the channel block's once-a-packet arithmetic, sequential, not per symbol. G3 of
`rx_track` may cut S and D separately before the products to shorten it.

**Gates.**
- G2 against the float model: `equalise_transceivers` with the same chains, the loss in dB on
  the equalised points and PER at 1, 2, 4, 8 chains on 1, 2, 4 transceivers (bounds as the
  single-chain G2: ≤ 0.2 dB at the sensitivity points).
- Bit-identity: N = 1 against today's `symbol_soft_fixed`/`symbol_from_bins`/`tracker_constants`
  over the committed vectors' inputs.
- G3 later, block by block: `rx_channel` (the sums and the shift), `rx_symbol` (u_t, φ_t, the
  sum), `rx_track` (the summed products, the constants).

Open for G2 to settle: whether u_t's saturation should be U + ⌈log₂T⌉ bits before the rotation
(the sum then narrowed), and the cut width M for T > 1.

## 2026-12-15 · G2 (structure) · R0-17: the integer path over N chains on T transceivers gives the float receiver's soft values with wide words; one chain is today's path to the bit

Command: `cargo test --release -p radio-phy --test g2_rx_link -- --nocapture` (rustc
1.100.0): 4 passed. Model: `rx_ofdm_fixed::{FixedLink, link_from_bins, estimate_link_fixed,
link_tracker_constants, symbol_soft_link}`, as the G0 above; `track_fixed` now takes the
pilots of each transceiver and sums the pair products before the CORDIC, `soft_pass` is split
so the link shares its demapper and soft scale, and the tracker's constants share their last
step (`finish_constants`). Test written first, failed to compile.

- **One chain is today's path to the bit**: every rate (6, 18, 36, 54), a two-path channel,
  25 dB, 12-bit samples, the default words, both soft formats, the tracker started at 300 ppm:
  soft values, φ and the tracker equal to `symbol_soft_fixed`'s, the constants to
  `tracker_constants`. And every single-chain gate passes unchanged, among them the pinned
  hashes of `the_default_words_bit_for_bit` (`cargo test --release -p radio-phy`), so no
  vector or G3 gate moves.
- **Wide words give the float receiver's soft values** (`equalise_transceivers` + `soft_bits`,
  the G1s above): the same 20-bit samples, each chain its own two-path channel and noise
  (22 dB), each transceiver its own phase (a random start, wandering 0.002 rad a sample, the
  chains of a transceiver turned alike), six-bit soft values, every modulation: all within ±1
  and equal in at least 99.5 % — 2 chains on 2 transceivers: 2016/2016, 2063/2064, 1391/1392,
  1486/1488 (rates 6, 12, 36, 54); 4 on 2: all equal (2016, 2064, 1392, 1488); 8 on 4:
  2016/2016, 2064/2064, 1392/1392, 1486/1488.
- **Through a clock offset**, the tracker over transceivers at work (added after the pre-PR
  review): the sample clock off by +60 or −100 ppm (`channel::resample`), the windows
  following the receivers' moves, which must stay equal (float and integer): 2 chains on one
  transceiver at +60 ppm (the one-transceiver constants of summed gains), 4 on 3 (1, 1, 2) at
  −100, 8 on 8 at +60, 4 on 2 at −100; rates 6 (800 bytes) and 54 (4000 bytes): every soft
  value within ±1; at 6 Mb/s all 12 864 equal, at 54 Mb/s 42 641, 42 645, 42 646, 42 657 of
  42 672; the window moved −1, 2/1, −1, 2/1 samples.
- Refused: no chain, lengths that differ, a transceiver with no chain, a short field, a
  number of windows other than the link's chains, a hand-built link whose chain names a
  transceiver it has no gains for.
- How far one chain's bit-identity reaches: `symbol_from_bins` and `FixedTracking::step`
  (the RTL's entry points) pass a one-element slice to the same `track_fixed`, whose sums start
  at 0, and the committed vectors regenerate unchanged (`make -C hw vectors`, in
  `scripts/check.sh`).

**Widths.** Above one transceiver the cleared constants S²·D reach ≈ 7·g + 3·log₂T + 5 bits
(≈ 119 for g = 15, T = 8, with the 9·N_o): with the default words (g < 2^15) they fit 128; wider gains are cut to 15 bits first
(`LINK_GAIN_BITS`, truncating, Σg by the same shift), which the wide-word test exercises
(U = 40). u_t is saturated to U bits per transceiver and the turned sum again to U bits.

**Mutants** (`rx_ofdm_fixed.rs`, restored with `cp` and `touch`): 15 run, 15 fail — φ of
transceiver 0 for all, the data from transceiver 0 only, u_t over all chains, the tracker from
the first transceiver's products only, S without the square, D_o for D_i, the variance without
D_o·D_i, Σg without the cut, the shift from the first chain only, each transceiver's pilot
gains over all chains, no cut of the gains, the window-count check and the gap check removed;
after the review, halved gains in the one-transceiver constants and the transceiver-range
check removed. The review saw S without the square caught at 12 Mb/s only (6 Mb/s 2012 of
2016, inside the bound); the clock-offset test alone now fails it and the other three tracker
mutants (D_o for D_i, the variance without D_o·D_i, the first transceiver's products).

**Not done here.** The loss with the default words needs the whole receiver over N streams
(`decode_ppdu` with N windows a symbol, the next step); it is measured there in PER against
the float receiver at 1, 2, 4, 8 chains, with the count of saturated sums (G0's open point on
U + log₂T bits before the sum). Then G3 block by block (`rx_channel`, `rx_symbol`, `rx_track`).

## 2026-12-15 · gate · R0-17: the whole receivers over N streams (`decode_ppdu_transceivers`, `decode_ppdu_link`)

Command: `cargo test --release -p radio-phy --test g1_rx_decode_chains -- --nocapture` (rustc
1.100.0): 4 passed. Models: `rx_ofdm::decode_ppdu_transceivers` (float, over
`equalise_transceivers`) and `rx_ofdm_fixed::decode_ppdu_link` (integer, over
`estimate_link_fixed` and `symbol_soft_link`): each chain's estimate from its own long
training symbols, every symbol's windows taken at the one moved start, SIGNAL and DATA
combined, the log's common phase transceiver 0's. Test written first, failed to compile.

What the references are: the single-chain receivers (G1 against the standard's printed
waveform, G2, G3) as the case of one chain — agreement of our own code, G3-like, not G1; and
the transmitter's PSDU with a diversity check, functional. The independent references of
the combining itself are the G1s above (MRC's gain, Proakis' curve).

- **One chain is the single-chain receiver**: 6, 24 and 54 Mb/s at 8 and 25 dB through
  Rayleigh fading: `Decoded` or the error equal to `decode_ppdu_from`'s and, at the default
  words with the windowed traceback, to `decode_ppdu_fixed`'s.
- **Four chains bring back what one loses**: 24 Mb/s, 1000 octets, the sample clock 300 ppm
  off (the trackers started from it; the window moved by up to 2.05 samples by the last
  symbol), 10 dB a chain in three-tap Rayleigh fading, 4 chains on 2 transceivers whose phases
  wander apart (0.02 rad a sample each), 300 frames: one chain received 57 (float) and 57
  (integer), four received 297 and 297 (bounds: one < 80 %, four ≥ 95 %).
- **The shortest chain bounds the stream**: a frame on two chains, one cut in the middle of
  DATA: the error is the one a single stream of that length gives, float and integer.
- **Refused before reading** (a truncated stream of no samples): another count of chains than
  of transceiver indices, no chain, a transceiver with no chain.

**Mutants** (restored with `cp` and `touch`): 13 run, 13 fail — the other chains' windows at
the nominal place (the window's moves ignored, float and integer; it survived the first
version of the test, which had no clock offset: found by the pre-PR review), one transceiver
for all (float and integer: four chains fall to 120 of 200 at the earlier settings), every
window from the first chain (both), the whole-block traceback for the windowed one,
`have` from the longest chain (both), the grouping's count check and its gap check removed
(both).

The PER of both receivers over 1, 2, 4 and 8 chains with the default words (`rxlink`) is
measured on the build server and recorded next.

## 2026-12-15 · G2 · R0-17: the default words over N chains lose nothing measurable in PER (`rxlink`)

Command: `cargo run --release -p radio-tools --bin rxlink -- 400` (main ba3a28e, on the build
server, 400 frames a point, about 3 h) → `reports/rx_link.txt`. 1000-octet frames, static
TGn D drawn per chain, a link-wide clock offset uniform in ±40 ppm (the trackers started from
it, the window known: `fft_start` 188), the phase of each transceiver walking 0.002 rad a
sample, AWGN per chain against the frame's power; one gain for the link to −12 dBFS, a
12-bit ADC; the float receiver (`decode_ppdu_transceivers`) and the integer one
(`decode_ppdu_link`, the default words) decode the same samples, frame for frame.

**10 % PER, per-chain SNR in dB, float / integer (loss, + is a loss):**

| Link | 6 Mb/s | 24 Mb/s | 54 Mb/s |
|---|---|---|---|
| 1 chain | 8.06 / 8.06 (+0.00) | 16.97 / 16.97 (+0.00) | 26.59 / 26.62 (+0.03) |
| 2 on 1 transceiver | 3.73 / 3.74 (+0.01) | 11.63 / 11.63 (+0.00) | 20.55 / 20.56 (+0.01) |
| 2 on 2 | 5.45 / 5.41 (−0.04) | 11.76 / 11.76 (+0.00) | 20.80 / 20.82 (+0.02) |
| 4 on 2 | 1.47 / 1.47 (+0.00) | 7.64 / 7.63 (−0.01) | 15.90 / 15.99 (+0.09) |
| 8 on 4 | −0.89 / −0.89 (+0.00) | 4.79 / 4.80 (+0.01) | 12.20 / 12.26 (+0.06) |

The worst cell is +0.09 dB (4 chains on 2 transceivers, 54 Mb/s), inside the data path's
0.2 dB budget (the single-chain entry above). Both receivers see the same frames, so the loss is a
paired figure, much tighter than either curve; 400 frames do not resolve a cell below about
0.1 dB.

What the figures say beyond the loss:

- **The SNR is per chain**: N chains gather N times the energy, so the gain over one chain is
  the array's 10·log₁₀N plus the diversity's. At 6 Mb/s two chains on one transceiver gain
  4.3 dB over one, eight on four 9.0 dB.
- **Two chains on two transceivers are 1.7 dB worse than on one at 6 Mb/s** (0.1 to 0.3 dB at
  24 and 54). The likely reason, not yet isolated: with the founder's common phase per
  transceiver (2026-12-14) each transceiver's phase comes from its own chain's pilots alone,
  half the pilot energy of the one-transceiver case, and at low SNR that estimate is the
  weaker. It is the price of following independent phase walks, which one shared phase
  cannot (+11.55 dB, G1 2026-12-14), and it shrinks as the SNR rises.
- **Not in it**: the front (rotator, DC removal, acquisition) — the window is known — and the
  saturation counts the integer path reports. Not a whole-receiver loss.

## 2026-12-15 · G0 + G1 · R0-17: antenna selection — the PHY's metric and the choice of the n strongest

**G0.** ADR 0009: more antennas than chains, a switch in front of the chains, the choice made
by the MAC from what each antenna last received. The PHY's part, here: a metric per antenna
from the last packet it received and the rule that turns M metrics into n antennas. The MAC's
part (when to look at an antenna not in use, how long a metric is trusted, hysteresis) waits
for the MAC model (`radio-mac`).
- **Metric** (`antenna_select::chain_energy`): Σ_k |Hs(k)|² over the channel estimate the
  integer path makes anyway (`FixedChannel::hs`, W + 2 bits; exact, < 2^(2W+9)). No new
  measurement; the noise is common to the antennas behind one gain, so energy orders them as
  SNR does.
- **Choice** (`select_chains(metric, n)`): the n largest, in index order, of equal metrics the
  lower index; `None` for n = 0 or n > M.
- Over i.i.d. Rayleigh branches this is generalised selection combining (GSC); with ADR
  0013's slices, n is the number of chains, M the antennas behind the switch.

**G1** — `cargo test --release -p radio-phy --test g1_antenna_select -- --nocapture` (rustc
1.100.0): 4 passed. Test written first, failed to compile. Eight antennas, each a flat Rayleigh
gain (E|h|² = 1), the long training field at 10 dB per antenna, one gain to −12 dBFS of 12 bits,
the metric from each antenna's `estimate_channel_fixed`; the outcome is the true Σ|h|² of the
chosen. References: Alouini & Simon (IEEE Trans. Commun. 48(3), 2000), the mean of GSC
Γ·n·(1 + Σ_{k=n+1}^{M} 1/k); Jakes §5.2, selection's (1 − e^{−x/Γ})^M.

| n of 8 | mean SNR/Γ | Alouini–Simon | the true strongest chosen |
|---|---|---|---|
| 1 | 2.705 | 2.718 (−0.47 %) | 3863 of 4000 |
| 2 | 4.429 | 4.436 (−0.16 %) | 3813 |
| 4 | 6.543 | 6.538 (+0.07 %) | 3745 |
| 8 | 8.022 | 8.000 (+0.27 %) | 4000 |

Bound 3 % (the mean's standard error is under 1 %). The distribution of n = 1 against
selection's: Kolmogorov–Smirnov 0.0117 from the estimates, 0.0111 for the true strongest, the
1 % critical value 0.0129 at 16 000 draws (the true strongest must pass it, the estimates'
choice twice it). A first version at 4000 draws and the 5 % value failed on the true strongest
(0.0232 against 0.0215) with its seed; eight other seeds gave 0.008 to 0.017, so a 1-in-40
draw, not a defect; the seed was kept and the test made larger and held at 1 %.

**Mutants** (restored with `cp` and `touch`), 6 run, 6 fail: the weakest chosen, ties to the
higher index, the choice not in index order, the metric of the real part only, the first n
regardless of the metric, n = M refused.

Not here: the switch's timing (which antenna each chain listens to between packets), the
metric's age, and an antenna that has not received for a while — the MAC's.

## 2026-12-20 · R0-09 · TGn F at 20 MHz: the ISI case (`docs/gates/channel.md` open question 5)

**Question.** The channel journal's open question 5. TGn F reaches 1 050 ns, past the 800 ns
guard interval at 20 MHz. The data path's G2 tables stopped at TGn E, whose taps stay inside
the guard. What does F cost, and does the integer data path hold through it?

**Method** (`rxper fixedf 2000`, build server, 2026-12-20; `fixed`'s set-up).
- **Frames:** 1 000-octet, 2 000 a point; clock offset uniform in ±40 ppm; the frame at
  −12 dBFS at the 12-bit ADC.
- **Front:** the integer acquisition for every receiver, and ADR 0008's stream to the
  decoders.
- **Three receivers:** float with fine soft values (G0's reference), float at the 8-bit soft
  format (clip 3), and the integer data path at that format.
- **Channel:** static TGn F, with E's grid one dB higher and eleven points a rate.

**SNR at 10 % PER, and the integer path's loss against the float with fine soft values:**

| Rate, Mb/s | 6 | 9 | 12 | 18 | 24 | 36 | 48 | 54 |
|---|---|---|---|---|---|---|---|---|
| float, fine (dB) | 6.9 | 10.6 | 10.3 | 14.0 | 15.7 | 20.6 | 24.2 | 27.4 |
| integer, loss (dB) | +0.00 | +0.10 | −0.01 | +0.04 | −0.00 | +0.01 | +0.06 | +0.15 |

**The floor at the top rates.** PER of the float receiver, fine soft values:

| Rate | at the grid's top | PER there |
|---|---|---|
| 54 Mb/s | 31.5 to 34.5 dB | 0.021 to 0.035 |
| 48 Mb/s | 30 to 32 dB | 0.005 to 0.007 |
| 36 Mb/s | 27 to 29 dB | 0.001 to 0.002 |

**Reading.**
- **The integer data path holds through F.** The worst cell is +0.15 dB (54 Mb/s), inside the
  0.2 dB budget.
  - Over the grid, the integer path loses 250 frames more than the float at the format, of
    176 000. The format itself costs 2 frames.
  - That is more than TGn E's +2 of 144 000. The extra sits where the channel's
    inter-symbol interference already sets a floor, at 54 Mb/s: 0.308 against 0.291 at
    24.5 dB, and 0.026 against 0.021 at 33.5 dB.
  - Not a defect the grid resolves; a point to watch if F ever becomes a target profile.
- **F is the ISI case it was expected to be.**
  - 54 Mb/s keeps 2 to 3 % PER at 31.5 to 34.5 dB, and 48 Mb/s about 0.5 %. The taps past
    the 800 ns guard put energy of one symbol into the next, which no equaliser in a
    one-tap-per-subcarrier receiver removes.
  - The rates up to 24 Mb/s show no floor on this grid: 0.001 or less at the top.
- **For the profiles.**
  - Wi-Fi at 20 MHz in a large open space (F's setting) loses the top two rates to a
    floor. Rate control would step down, as commodity chips do.
  - The long-range profile's 5 and 10 MHz channels have 1.6 and 3.2 µs guards, which cover
    F's 1 050 ns. The floor is a 20 MHz matter.

**Closed:** `channel.md` open question 5. Nothing in the model or the RTL is changed.

## 2026-12-23 · R0-09 · The exit gate of stage R0: the standard's example back through simulated channels

`ROADMAP.md`'s gate for R0 asks that the model encodes the standard's worked example and decodes it back through a simulated
channel. The annex's waveform had been decoded on a clean channel from a known start, and simulated frames through channels;
never the annex's own frame through a channel.

**Test** (`g1_annex_i1_hashes.rs`, `printed_waveform_decodes_through_simulated_channels`, in CI; commit de96081). The 881 samples of
Annex I.1, held to the print by their hashes and rounded to its three decimals (36 Mb/s, 100 octets), go through a channel, an
oscillator offset uniform in ±40 ppm (carrier at 5.5 GHz and sample clock together), noise, and a 12-bit ADC at −12 dBFS. The
streaming fixed-point receiver (`RxHandoffFixed` → `RxDataFixed`, default words) is told nothing of where the frame is, and
must give the annex's PSDU and scrambler seed.

| Channel | SNR | Lost of 60 |
|---|---|---|
| AWGN, a random fraction of a sample late | 18 dB | 0 |
| TGn B, static, a new draw a frame | 30 dB | 0 |
| TGn D, the same | 30 dB | 0 |
| AWGN, the control | 2 dB | 60 |

- **Command:** `cargo test -p radio-phy --test g1_annex_i1_hashes simulated -- --nocapture`.
- **Mutants:** 5, all refused: the stream handed on 20 samples late (60 lost), the CFO word zeroed (52), the timing tracker started
  with a wrong rate (3), and in the test another PSDU and another seed expected (60 each).
- **What it is not:** a sensitivity figure (`rxper`'s curves are), nor an AGC: the gain is set from the received frame's own level.

## 2026-12-23 · R0-09 · How fast the model runs, and three to six times faster with the same bits

Stage R1 wants "the same model running in real time on a PC". Nobody had measured how far it is. A 20 MHz channel is 20 Msample/s.

**Measured** (new tool `rxspeed`: two million samples a row, frames of 1500 octets 16 µs apart, 28 dB; one thread of an Apple M5, best of
three, other jobs on the machine; Msample/s; all frames decoded in every row):

| Stream | `RxHandoffFixed` before | now | with `RxDataFixed` before | now |
|---|---|---|---|---|
| noise | 5.2 | 28.9 | 5.2 | 28.6 |
| 6 Mb/s | 4.4 | 13.1 | 2.8 | 8.3 |
| 24 Mb/s | 4.3 | 12.7 | 1.5 | 6.1 |
| 54 Mb/s | 4.4 | 11.5 | 1.0 | 4.8 |

**What changed; no output bit did:**
- `viterbi.rs`: the add-compare-select step butterfly by butterfly, path metrics in 16 bits while the soft values stay within ±127
  (64 bits from the first larger one on), survivors in one word, and the streaming decoder's walk back stops where it meets the walk before it.
- `rx_front_fixed.rs`: the search correlator runs only while a search is open, as in the RTL (ADR 0008); a traced sample
  (`push_traced`, what `rvec` uses) still has every value.

**Evidence.**
- The old step, state by state, is kept in the tests as the reference: 280 000 steps, seven kinds of soft values.
- `the_untraced_front_decides_as_the_traced_one` (`g2_rx_front.rs`): 683 searches, 424 acquisitions, no difference.
- Eleven simulations print the same on the old model and on this one, line for line: `rxper stream 120`, `fixedw 60`, `awgn 60`,
  `tgn 30`; `rxlink masters 100`, `event 100`, `pair 100`, `spur 4`; `rxagc loop 40`, `release 40`, `per 40`.
- **Mutants:** 14 refused, the review's below, 11 in the decoder and 2 in the front (the correlator never run, and started 150 samples after the first
  position). Started 127 samples after it nothing is lost; 140 passes the test, for the 13 positions it drops hold no maximum there.
- **An independent review** ran old and new in one program: 200 000 blocks through the decoders (16 kinds of soft values, all depths, clones
  in mid-stream), 2 400 set-ups of the front (17.8 million samples, 5 263 acquisitions, 1 to 8 chains), 1 800 frames through the whole receiver:
  the same decisions, bits and beats. It found one difference, now closed: with traced and untraced samples mixed on one front, the
  trace's energy after a gap summed old values. It is `None` there now, until GI − B correlations have been made again; the test mixes them
  too, and a mutant one position short is refused. Beyond 2^30 steps of the largest 32-bit soft values the 64-bit metrics would overflow (they saturated); a
  PPDU has under 2^16.

**What it means for R1.** A receiver in real time at 20 MHz does not fit in one thread of this model at full air time; listening does. At 54 Mb/s
it is a factor of 4 short. Splitting the front, the symbols and the decoder over threads is the next thing to try; a channel of 5 MHz is
within reach already but for the highest rate. Recording and decoding later needs none of it.

## 2026-12-23 · R0-09 · The front 1.2 to 1.9 times faster again, bit for bit the same

A profile of the receiver at 54 Mb/s showed the front alone at 11.8 Msample/s: threads would not have brought it to 20. About a quarter of its
time went into allocating a list of beats for every sample, and some into checking the configuration again at each one.

**Measured** (`rxspeed`, one thread of an Apple M5, best of three, old and new minutes apart; Msample/s; all frames decoded):

| Stream | Front before | now | Receiver before | now |
|---|---|---|---|---|
| noise | 28.7 | 34.4 | 28.9 | 34.2 |
| 6 Mb/s | 14.5 | 26.8 | 8.5 | 11.8 |
| 24 Mb/s | 13.4 | 23.1 | 6.4 | 7.7 |
| 54 Mb/s | 11.8 | 19.4 | 4.9 | 5.7 |

**What changed** (`rx_front_fixed.rs`): the configuration is checked once, in `new`; `RxHandoffFixed::push_into` adds the beats to the caller's buffer
(`push` and `push_link` are as before); detector B's 16 products run over samples lying in one piece, in 32 bits (13-bit samples, 3-bit taps).

**Evidence.**
- `make -C hw vectors`: no vector changed. `cargo test --release -p radio-phy -p radio-tools`: all pass.
- Eight simulations print the same bytes on main (af055ac) and here: `rxper stream 40`; `rxagc per 20`, `edge 20`, `hold 20`, `loop 20`, `release 20`;
  `rxfront slotbfix 200`, `g2 100`.
- `push_into` gives `push`'s beats, holds and acquisitions, in a buffer that grows over the stream and with a second chain present (`g2_rx_handoff_link.rs`).
- **Mutants:** 10, all refused. "Every configuration is valid" lived at first: the coefficients of an invalid one are zero, so it found nothing anyway.
  The test now looks at the event and the DC blocker's output too.

**What is left for R1:** at 54 Mb/s the front takes 51 ns a sample and the rest about 125. The front, the symbols and the decoder on threads of their own, and
frames decoded side by side (no frame needs another's bits), would leave the front as the limit, at about the 20 Msample/s needed.

## 2026-12-23 · R0-09 · The receiver over several threads

After SIGNAL's verdict nothing of a packet reaches another packet or the front. So the caller's thread runs the front and each packet up to the
verdict, and a worker takes the data path as it stands with the rest of the packet's beats: tracking, demapping, decoder and octets
(`radio_tools::pipeline::RxPipeline`). `radio-phy` is not changed; no thread waits for an answer from another, so the result does not depend on timing.

**Measured** (`rxspeed`, Apple M5 with 4 fast and 6 slow cores, two million samples a row, best of three; Msample/s; all frames decoded in every column):

| Stream | Front alone | One thread | +1 worker | +2 | +3 | +4 |
|---|---|---|---|---|---|---|
| noise | 36.0 | 34.4 | 35.7 | 35.0 | 33.0 | 33.6 |
| 6 Mb/s | 26.6 | 12.1 | 20.2 | 23.8 | 23.8 | 23.6 |
| 24 Mb/s | 22.7 | 7.8 | 11.2 | 18.1 | 18.7 | 18.1 |
| 54 Mb/s | 17.3 | 4.7 | 5.9 | 9.2 | 10.8 | 10.3 |

**The estimate of the entry before was wrong:** 54 Mb/s was to end near 20 and ends at 11 to 12 (ten million samples: 11.7 with 4 workers, 12.3 with 8). The caller's
thread spends about 90 % of its time in the front, so the front is the limit; but the front itself is slower while other cores work. Alone it does 18 to 19 on this
stream; beside 1, 2, 3 and 5 threads that only multiply numbers, sharing nothing with it, 16 to 17, 15, 14 and 12. That is this laptop, not the split.

**For R1:** 20 Msample/s is there for noise and 6 Mb/s without a pause between frames, nearly for 24 Mb/s, and not for 54 Mb/s, which needs a front some 1.7 times faster,
or air that is empty part of the time: noise runs at 33.

**Evidence** (`crates/radio-tools/tests/pipeline.rs`, against the plain loop over the model on one thread):
- 150 scenes of 12 frames, some over one another, some near the noise, some cut by the end: the same acquisitions, packets and events in the same order with
  0, 1 and 3 workers, and the same hold on the gain after every piece of 1, 97 or 4096 samples.
- **Mutants:** 13; 10 refused. Nine lived at first: SIGNAL's verdict only moves the hold, which the pipeline did not show, and no scene
  ended between a declaration and its first beat. `RxPipeline::hold` and such scenes were added. The three that live change nothing: two are in branches the hand-off does
  not reach today (a packet without a mark; two declarations within the start delay of 20 samples), one splits at the verdict instead of the start, which come together.

**Not this:** an answer within a SIFS. Packets are handed over whole, so a PC that must acknowledge needs another arrangement.

## 2026-12-23 · R0-09 · 20 Msample/s at every rate on a laptop; the speeds of the entry before corrected

**Correction.** The table of the entry before was measured minutes after an hour of full load, on a hot laptop. The same program measured cool, 40 minutes later:
54 Mb/s with 3 workers 16.0 instead of 10.8 Msample/s, 24 Mb/s 20.3 instead of 18.7. Its statement that busy cores slow the front from 19 to 12 was
the heat too: cool, the front on 54 Mb/s does 30 alone, 30, 28 to 29, 25 to 27 and 21 to 22 beside 1, 2, 3 and 5 threads busy with something else.

**Measured now** (`rxspeed`, Apple M5, cool, two million samples a row, best of three, the second of two runs; Msample/s; every frame decoded in every column):

| Stream | Front, one thread: entry before | now | Receiver, one thread | +2 workers | +4 | +6 | +8 |
|---|---|---|---|---|---|---|---|
| noise | 36.7 | 41.0 | 40.1 | 38.8 | 38.7 | 39.3 | 38.6 |
| 6 Mb/s | 28.4 | 32.5 | 13.1 | 26.9 | 27.6 | 27.4 | 27.4 |
| 24 Mb/s | 24.5 | 31.1 | 8.3 | 18.2 | 25.1 | 24.9 | 24.4 |
| 54 Mb/s | 19.9 | 28.8 | 6.2 | 12.8 | 18.6 | 22.0 | 21.9 |

**For R1:** a 20 MHz channel's 20 Msample/s is reached at every rate measured with frames 16 µs apart, with 6 workers on a cool laptop. The margin at 54 Mb/s is 10 %, and heat takes more
than that; a real link's air is not full. Not shown: samples arriving from a radio, and what happens when the receiver falls behind it.

**What changed; no output bit did:**
- `fixed.rs`: `requantize` narrows in 64 bits instead of 128.
- `rx_front_fixed.rs`: the search correlator's window lies in one piece, its two halves are added before the taps, and its sums are in 32 bits where Z + T ≤ 24
  (12 and 8 as shipped; 64 bits beyond); detector B compares in 64 bits; the values for `push_traced` are only written when it asks.

**Evidence.**
- `requantize` against its first form in 128 bits, kept in the tests: all shifts from 90 fractional bits down, both overflow modes, the three roundings, ties and their neighbours,
  the ends of 64 bits. The correlator against `ltf_corr` at five pairs of widths, on noise and at the largest sums.
- `make -C hw vectors`: no vector changed.
- Eight simulations print the same bytes on af055ac (before today's speed work) and here: `rxper stream 40`; `rxagc per 20`, `edge 20`, `hold 20`, `loop 20`,
  `release 20`; `rxfront slotbfix 200`, `g2 100`.
- **Mutants:** 12, 10 refused. "Old trace values left in place" lived at first: a sample refused for a missing chain would have told the one before; a test
  was added. The two that live: 32 bits never used (slower, the same), and used up to Z + T = 25, where the bound is exceeded but the real taps' sum is not.

## 2026-12-30 · R0-20 · Chains combined by what each hears: a weight of three bits and a shift, from the two long training symbols, takes back, behind a perfect front, nearly all that a quiet chain costs and most of what a noisy one does

**Question.** Σ Z·H* takes every chain as equally noisy. With one of four chains 6 dB noisier the receiver behind a perfect front decodes 0.57 of the frames where the other three alone give 0.89 (`rx_front.md`, 2026-12-30). Model only: the default is as it was (`LinkWeight::Equal`), no RTL and no vector changes.

**G0.** Maximal-ratio combining takes chain i by Hᵢ*/σᵢ² and has the sum of the chains' SNRs (Goldsmith, Wireless Communications, §7.2.4). The receiver has only an estimate Ĥ of H, off by σ²/2 from two symbols; the linear estimate with the least mean square error is ρ·Ĥ, ρ = P/(P + σ²/2), P the mean of |H|² (the Wiener factor; Kay, Estimation Theory, §12).
- Both long training symbols carry the same H·L (IEEE 802.11-2020 §17.3.3). Over the 52 used subcarriers D = Σ|T1 − T2|² is 104·σ², noise alone, and S = Σ|T1 + T2|² is 208·(P + σ²/2). So ρ = (S − D)/S.
- The weight is ρᵢ/σᵢ², up to a common factor (Sᵢ − Dᵢ)/(Sᵢ·Dᵢ); 0 where S ≤ D. It is known when the channel is, before SIGNAL, and goes on Zᵢ·Hsᵢ* and |Hsᵢ|² in every sum: data, pilots, the timing's gains; the link's shift is taken after it.
- A choice, not a derivation: ρ goes once on both sums, so a chain's own points keep the scale 1/ρ they have now, and the estimate's error is not added to σ².
- Integer path: `LinkWeight::Heard(bits)`, the weight rounded to its leading bits, and a shift.

**G1** (`g1_rx_combine.rs`, float: `noise_variance`, `signal_share`, `link_weights`, `equalise_weighted`; tracking off, so these references cover the data's sums and the weights):

| Four chains, flat, the channel known | off the sum of the SNRs, weighted | not weighted |
|---|---|---|
| alike | 0.10 dB | 0.02 dB |
| one with 6 dB more noise | 0.10 | 1.56 |
| noise +9, 0, +3, 0 dB | 0.10 | 2.96 |
| one with its gain 12 dB down behind the noise | 0.10 | 1.08 |

- The noise measured is the noise put in, within 1.3 % over 2000 fields.
- ρ·Ĥ is off the channel by 0.0476, 0.1310, 0.3409 in the mean square at σ² = 0.1, 0.3, 1, against P·e/(P + e) = 0.0476, 0.1304, 0.3333 (e = σ²/2), and by less than Ĥ, 0.7ρ·Ĥ and 1.4ρ·Ĥ (at most 1.3·Ĥ) are.
- A fourth chain that hears no signal, at any level of noise, moves the error of the other three by 0.01 dB.

**Integer path:** with wide words its soft values are the weighted float's within 1 (99.5 % equal) over 2, 4 and 8 chains and four rates, at 1, 2, 3 and 24 bits (`g2_rx_link.rs`; this alone holds the weights on the pilots and the timing); the weights' rounding by hand; the streaming path decodes what the buffer decodes with weights (`g2_rx_data_link.rs`).
**Mutants:** 16 of 16 fail. Two lived at first (the rounding, the chain with S ≤ D) and brought the test by hand.

**Frames decoded** (`rxlink weights 1000`, commit e4d18ba, `reports/rx_link_weights.txt`; 1000 frames a point, TGn D, four chains, 6 Mb/s and 60 octets at +2 dB where not said). "Two searching" is two chains with the master by the metric, rebuilt (`rx_front.md`):

| | perfect front: alike | 1 bit | **3 bits** | 24 bits | without the changed chain | two searching: alike | 3 bits |
|---|---|---|---|---|---|---|---|
| all alike | 0.972 | 0.972 | 0.976 | 0.977 | – | 0.957 | 0.966 |
| all alike, −1 dB | 0.586 | 0.580 | 0.599 | 0.601 | – | 0.539 | 0.550 |
| eight chains, −1 dB | 0.786 | 0.779 | 0.806 | 0.809 | – | 0.685 | 0.702 |
| chain 1's gain −12 dB | 0.910 | 0.972 | 0.977 | 0.978 | 0.884 | 0.890 | 0.951 |
| chain 1's noise +3 dB | 0.900 | 0.941 | 0.945 | 0.946 | 0.885 | 0.860 | 0.906 |
| chain 1's noise +6 dB | 0.568 | 0.905 | **0.920** | 0.917 | 0.885 | 0.508 | **0.778** |
| chain 0's noise +6 dB | 0.570 | 0.898 | **0.905** | 0.901 | 0.873 | 0.483 | **0.711** |
| chain 1 only noise, 20 steps of the ADC | 0.883 | 0.883 | 0.890 | 0.889 | 0.884 | 0.854 | 0.855 |
| 54 Mb/s, 1000 octets, alike, 16 dB | 0.816 | 0.766 | 0.802 | 0.806 | – | 0.815 | 0.791 |
| the same, chain 1's gain −12 dB | 0.554 | 0.762 | 0.803 | 0.808 | 0.514 | 0.556 | 0.799 |

- A gain behind the noise no longer costs anything: behind the perfect front those rows are the row with all chains alike within 0.5 points, down to −40 dB.
- The front stays the limit where it is one: with 6 dB more noise on chain 0, the only one it searches, the shipped front goes from 0.182 to 0.222 with the weights; a quiet chain still costs the two searching chains up to 5.3 points.
- A noisier chain, behind the perfect front, is worth having again: more frames with it than without it, at every point.
- **Three bits are enough**, at most 1.2 points under 24; a bare power of two up to 4.6 (54 Mb/s, 16 dB) and gains nothing with four chains alike.
- **What it costs:** at 24 and 54 Mb/s with all chains alike, at the lower SNRs, 1.4 points behind the perfect front and 2.4 behind the two searching chains (54 Mb/s, 16 dB: 29 frames of 1000 lost, 5 gained). The weights are estimates and the chains were alike already.

**What was tried first and dropped** (runs not kept in the reports)
- *1/σ² without ρ.* A chain that hears nothing got a full weight, and the noise of its estimate with it: with 160 frames at +2 dB 0.83 decoded against 0.91 not weighted (the review's finding).
- *A shift from each chain's own logarithm.* Equal chains came out a factor of two apart whenever an estimate fell beside a boundary.
- *Seven fractional bits.* An antenna fallen off, with next to no noise, has the largest weight by far, and the good chains' rounded to 0: nothing decoded. The weights now span 40 bits, in hardware a longer shift, and the test by hand holds a ratio of 2^36 (`an_almost_dead_chain_leaves_the_others_in` fails up to 10 bits).

**Still open, before any RTL**
- (Closed the same day for the data path, see the next entry.) **A chain that hears no packet but a constant tone** on a subcarrier (0.6 steps of noise, 4 of tone): 0.654 decoded against 0.884 not weighted. The tone is the same in both training symbols, so it passes for a signal without noise. Probably its one bin sets the link's shift and mean gain; not verified. A floor under D (a noise no working chain is below) or a bound on one bin's gain are to be tried.
- In the same row the two searching chains decode nothing at all, weighted or not: the metric takes the tone's chain for the master. That is the front's matter (R0-17).
- The area is not known: S and D per chain, the quotient to three bits, a shift per chain before the sum.
- Not measured: interference bursts, phase noise, a moving channel, more than one bad chain in a link of this simulation.

## 2026-12-30 · R0-20 · A chain that hears only a tone no longer drowns the weighted link: its subcarriers are left out, its noise is not

**Question.** The first open point of the entry above. A chain that hears no packet but a constant tone passes for one with a signal and next to no noise, gets the largest weight and sets the link's shift and gains.

**G0.** Under `LinkWeight::Heard`, in a link of more than one chain:
- A subcarrier of a chain whose |T1 + T2|² is over 16 times the median of the chain's 52 is taken for a tone: 0 in both training symbols, so in Hs, in the gains and in S (`TONE_SHIFT`).
- **D stays over all 52.** A tone exactly on a subcarrier is the same in T1 and T2 and is gone with its subcarrier. One a little beside it turns between T1 and T2 and leaks to all the others, where it still looks like a signal. How much it leaks and how much it differs between T1 and T2 where it stands grow alike (both as sin²πδ, δ its distance in subcarriers), the difference by more: with those subcarriers in D the chain comes out as noise and gets the weight 0.
- **D is taken over the 12 other bins where that is more**: a tone may stand beside DC or outside ±26 and leak from there (the second review's finding and cure). Noise alone does not give 12 bins more than 52.
- A link of one chain, and `LinkWeight::Equal`, the default, are as before.

**Test, failing first** (`a_tone_on_one_chain_does_not_drown_the_others`, `g2_rx_link.rs`): four chains, 6 Mb/s, −1 dB, 40 frames a case, tones of 4, 40 and 400 steps at ten places, on a subcarrier, beside one, between two, beside DC and beyond the band's edge. At most 4 frames fewer than on the three other chains.
- Without the change 0 of 40 against 36, 4 steps on a subcarrier. With the subcarriers left out of D too, as first built, over half of the cases beside a subcarrier failed, down to 0 of 40: the first review's finding, the test had no such tone then. Without the 12 other bins 6 of the 9 cases beside them failed, 0 to 2 of 40.
- Now, with the tone alone on the chain, all 30 are within one frame of the three others. With the tone on top of the packet all 30 pass, at this rate and SNR.
- By hand, `a_subcarrier_over_sixteen_medians_holds_a_tone`: the limit, the median, the used subcarriers, the sum of both symbols, one chain, `Equal`. **Mutants:** 16 of 16 fail (one lived at first and sharpened the test).

**Frames decoded** (`rxlink weights 1000`, commit 55add59 of the branch, the PR "[R0-20] A chain that hears only a tone", `reports/rx_link_weights.txt`), perfect front, four chains, 6 Mb/s, chain 1 with the tone only, at −1 / 0 / +2 dB:

| | not weighted | 3 bits, before | 3 bits | without the chain |
|---|---|---|---|---|
| 4 steps of tone | 0.355 / 0.606 / 0.884 | 0.247 / 0.427 / 0.654 | 0.372 / 0.620 / 0.892 | 0.355 / 0.606 / 0.884 |
| 400 steps | 0.160 / 0.273 / 0.471 | not measured | **0.372 / 0.620 / 0.892** | 0.355 / 0.606 / 0.884 |

- Against a loud tone the weights are now a gain: not weighted such a chain costs half the frames. Behind the shipped front, chain 0 its searcher, 0.444 → 0.811 at +2 dB.
- **What it costs:** in the 54 points without a tone at most 0.4 points (54 Mb/s, 16 dB), elsewhere at most 0.2. The 12 other bins in D change none of the 60 points. The report now holds this run, so figures of the entry above can differ from it by that much.
- Why it costs anything: a fading channel's strongest subcarriers are taken for a tone now and then. The review simulated it (outside the reports, 50 000 channels or more a row): in TGn D without noise 1 chain in 250 loses some, five on average and 40 % of its power; with a strong line of sight none.
- A limit of 8 cost up to 2 points in a trial of 200 frames, 32 left more of the tone.

**Still open, before any RTL**
- The area: now also a median of 52 (or something cheaper in its place), beside S and D, the quotient and the shift.
- **The search.** With the tone the two searching chains decode nothing in this report: their master goes by the metric. `MasterBy::MetricRisen` stands the quiet tone, no rule the loud one (`rx_front.md`, same day).
- **A tone under the limit on top of a packet's chain**, 40 steps, some 10 dB under the packet. At 6 Mb/s 40 steps on subcarrier 9 cost next to nothing (50 and 60, and any of them on a pilot, far more: the entry below), at higher rates much, weighted or not (the review, 200 frames, chain left out 193 and 198): 24 Mb/s, 7 dB 115 against 112 not weighted, 54 Mb/s, 17 dB 1 against 0.
- One chain alone with a tone on top of its packet keeps the tone. The review saw 300 of 300 frames against 0 with it left out (24 Mb/s, 20 dB, a strong tone on a subcarrier; beside one it does not help): worth its own step, in the stream's one-chain path too.
- Not measured: two tones, a tone wider than a few subcarriers, tones over more than one transceiver.

## 2026-12-30 · R0-20 · The weights in a form the hardware can take, and a first area: about 0.3 mm² for four chains

**Question.** What weighing the chains costs in silicon, the condition of the two entries above. Four things in the model were dear: a median of 52, a sum of terms of 74 bits, a pass over the weighted sums only to find the link's shift, a division of 60-bit words.

**G0, what changed under `LinkWeight::Heard`** (`rx_ofdm_fixed.rs`; `Equal`, the default, is untouched to the bit, the review's comparison of 12 000 random links):
- **The tone's limit** (`TONE_LIMIT`). The length of a power is four times its bit length plus the two bits under the leading one, near four times its logarithm. The subcarriers fall into eight groups by their FFT bin over 8. A subcarrier is a tone if the length of its |T1 + T2|² is more than 10 (a ratio of about 6) over the fourth smallest of the groups' largest. Eight words of 8 bits a chain, no sort.
- **Terms cut before the sum** (`WEIGHT_GUARD`). Each |Hs_i|² and Z_i·Hs_i* is shifted by its weight's leading bit and the link's shift and cut (floor) 2 bits under the result's unit, then multiplied by the weight over its leading bit and cut again, then summed, then rounded as before.
- **The link's shift from a bound:** the bits of each chain's largest |Hs_i|² and of its weight, the largest over the chains, plus ⌈log₂ N⌉. The largest gain then has 12 to 14 of its 15 bits with chains alike, 11 or 12 with one of eight far over the others (the review).
- **The weight from short words** (`WEIGHT_OPERAND`): S − D, S and D cut to 2 bits more than the weight is rounded to.

**Tests, each seen to fail first:** `a_weighted_term_is_cut_before_the_sum` (gains, products, the shift, the order of the cuts, by hand), `a_subcarrier_far_over_the_quieter_groups_holds_a_tone`, two more cases in `the_weights_are_rounded_to_their_leading_bits`, `a_middling_tone_over_a_packet_costs_no_more_than_measured`. The float comparison's tolerance now follows from the widths and holds both ways. **Mutants** at d8d36ce: 18 of 18 fail.

**Frames decoded** (`rxlink weights 1000`, commit d8d36ce, `reports/rx_link_weights.txt`, 60 points):

| Behind a perfect front, mean over the points | against the entry above | largest loss, largest gain in one point | against 3 bits here |
|---|---|---|---|
| 1 bit | −0.28 points | −2.8, +2.8 | −1.17 |
| 2 bits | −0.23 | −1.7, +0.9 | −0.26 |
| **3 bits** | **−0.12** | −0.9, +0.7 | |
| 24 bits | −0.15 | −1.4, +0.2 | +0.15 |
| not weighted | 0 to the digit | | −12.30 |

Behind the front with its master by the metric 3 bits lose 0.09 points on average against the entry above, behind the shipped one 0.08.

**A tone on top of a packet's chain** (1500 frames a case, d8d36ce, 6 Mb/s, −1 dB, four chains, the test's two-path channel, outside the reports), in per cent:

| Tone, steps and place | without the chain | weighted | not weighted |
|---|---|---|---|
| 30 on a subcarrier | 94.0 | 97.9 | 98.9 |
| 40 on it | 94.6 | 90.6 | 94.2 |
| **50 on it** | 94.1 | **79.4** | 61.3 |
| 60 on it | 94.4 | 83.8 | 13.9 |
| 80 on it | 95.0 | 99.1 | 1.1 |
| 60, a tenth of a spacing beside | 94.6 | 81.0 | 20.3 |
| 70, a fifth beside | 94.9 | 87.1 | 19.7 |
| 60, half a spacing beside | 94.1 | 97.7 | 99.3 |
| 200 on it | 95.3 | 99.5 | 0.0 |

- **On a pilot it is far worse**, found by the second review (1000 frames a case, the same set-up):

| Tone, steps and subcarrier | without the chain | weighted | by the rule of the entry above | not weighted |
|---|---|---|---|---|
| 30 on pilot −7 | 94.7 | 65.5 | – | 68.1 |
| 40 on pilot −21 | 95.0 | 41.1 | 35.7 | 22.7 |
| 40 on pilot −7 | 95.0 | 36.1 | 28.3 | 14.4 |
| 40 on pilot 7 | 94.6 | 43.4 | 35.9 | 23.1 |
| **40 on pilot 21** | 94.8 | **34.3** | 28.0 | 13.0 |
| 60 on pilot 21 | 94.8 | 77.3 | 73.5 | 0.0 |
| 80 on pilot 7 | 94.4 | 98.4 | 98.2 | 0.0 |
| 50 on 8, beside a pilot | 92.2 | 69.9 | 63.9 | 32.9 |

- Tones of about 30 to 80 steps, on or near a subcarrier, are too weak to be told from the channel and still do harm against leaving the chain out: up to about 17 points on a data subcarrier, 25 beside a pilot, 60 on one. A limit of 8 for all the subcarriers wins 19 to 27 points back on a pilot at 40 and 50 steps and costs 0.85 without a tone. The rule of the entry above loses up to 20 there; the test then had only 4, 40 and 400 steps.
- **A wrong turn, found by the review.** The limit was first made from whole bit lengths, of the median and then of the groups. It passed the tests and the report and lost far more to these tones. 18 of them, 50 to 100 steps among them, 1000 frames each, decoded in all; and what the rule costs without a tone (500 frames, 15 points, 3 bits, against the median's rule):

| Limit | 18 middling tones | without a tone |
|---|---|---|
| 16 times the median (the entry above) | 16 278 | 0 |
| groups, whole bits, 3 over | 13 765 | not measured against this rule |
| groups, quarters, 11 over | 15 889 | −0.09 |
| **groups, quarters, 10 over** | **16 568** | **−0.17 points** |
| groups, halves, 5 over | 16 230 | −0.16 |
| groups, quarters, 9 over | 17 058 | −0.41 |
| groups, quarters, 8 over | 17 396 | −0.85 |
| the chain left out | 16 890 | |

- The other steps, tried one by one (500 frames a point, 3 bits behind a perfect front, means over the points): a guard of 2 bits 0.00 points, of 0 bits −0.03 (single points to −0.4); the shift from the bound −0.06, single points by 0.6 both ways; operands of 5 bits against 8, +0.02, single points by up to 1.

**Area, a sketch** (not in the repo and not a gate: the weights' divider alone was simulated, against exact arithmetic, 800 000 weights; IHP SG13G2, typical corner, 6.25 ns; on the build server `probe_run.sh start rxw4 T_rxw4 src-rxw4 SYNTH_HIERARCHICAL=1`, `synth_stat.txt` and `6_report.log` of `asic-rxw4`). It is what weighing adds over four chains:

| Part, four chains | After synthesis |
|---|---|
| T1 − T2 and its way into the present squarers, D, S, the groups, the limit | 0.169 mm² |
| the weights and shifts, one chain after another | 0.032 mm² |
| a shift and an add for each chain's gain and the two parts of its product | 0.094 mm² |
| **all** | **0.295 mm²** |

- Placed and routed: 0.315 mm² of cells, no routing violation, +0.45 ns of setup slack at the end (+0.09 ns by the estimate before the detailed routing). Hold and the other corners were not read.
- That is 0.08 mm² a chain, near 5 % of the 1.6 mm² a chain beyond the first costs (`silicon_probe.md`).
- **Not in it:** the control, a stage of tags in the symbol path. Not taken off: the adders over the chains, which get narrower. The sketch's limit is 9 where the rule's is 10, and its shifts lack the constant 14 to be taken off and the floor at 0, without which its terms are 0: a small subtraction (the second review). The divider's check compares the shifts without it.
- It has weights of 2 bits. In the report they cost 0.26 points on average against 3. With 3 bits, multiplied before the shift and the median by counts, a first sketch had 0.557 mm².
- **Time, counted by hand:** D is made while T2's bins come, on the squares |Hs|² needs later. Then three passes over the 52 where there is one now (the groups; S, the tones written back as 0; the gains), 10 clocks for the fourth group, 45 for the weights: about **170 clocks more, 1.06 µs, over four chains**, about 215, 1.3 µs, over eight. ADR 0010 leaves some 9 µs of the SIFS, the radio's own share of them unknown until R1.

**Still open, before any RTL**
- The founder's yes (Q44).
- The middling tones above, on the pilots first: a stricter limit for the four pilots alone is the first thing to try. And what the entry above lists but for the area.

## 2026-12-30 · R0-20 · A tone that stands over its neighbours: the loss on a pilot from about 60 points to about 20

**Question.** The first thing the entry above leaves open: a tone of 30 to 80 steps on top of a packet's chain, too weak for the limit over the groups, cost up to 17 points on the data subcarriers tried there (25 on 26, the band's edge, below) and 60 on a pilot.

**G0, the second condition** (`tones`, `rx_ofdm_fixed.rs`). A subcarrier holds a tone also if the length of its |T1 + T2|² is more than `TONE_BESIDE` = 6 quarters of a bit (a power ratio of about 3) over that of each used subcarrier next to it, and more than `TONE_BESIDE_FLOOR` = 5 (about 2.4) over the fourth smallest of the groups' largest. A channel changes little from one subcarrier to the next, a tone stands alone. `LinkWeight::Equal`, the default, is untouched.

**Tests, seen to fail first:** `a_subcarrier_standing_over_its_neighbours_holds_a_tone` (by hand: both limits, either neighbour, the band's edges and DC, a hole in the channel, uneven groups), and `a_middling_tone_over_a_packet_costs_no_more_than_measured` with its limits from 22 of 100 down to 5 on a subcarrier (10 at 9.2) and from 70 down to 27 on a pilot, 12 for a new case of 50 steps. **Mutants** at 5bf7e97: 28 of 28 fail, 10 of this condition and 18 of the code around it; two that took another group for the floor survived at first and brought the case of uneven groups.

**A tone on top of a packet's chain** (1500 frames a case, 5bf7e97, the set-up of the entry above, outside the reports), in per cent:

| Tone, steps and place | without the chain | **weighted** | without the second condition | not weighted |
|---|---|---|---|---|
| 40 on subcarrier 9 | 94.7 | 97.1 | 90.6 | 94.2 |
| 50 on it | 94.1 | 97.4 | 79.4 | 61.3 |
| 60 on it | 94.3 | 98.7 | 83.8 | 13.9 |
| 60, a tenth of a spacing beside | 95.5 | 96.9 | 79.8 | 18.7 |
| 70, a fifth beside | 93.9 | 96.8 | 87.3 | 21.5 |
| 100, half a spacing beside | 94.7 | 94.7 | 94.8 | 98.7 |
| 50 on 8, beside a pilot | 94.5 | 96.6 | 72.2 | 46.3 |
| 50 on 26, the band's edge | 94.2 | 96.7 | 69.7 | 44.9 |
| 30 on pilot 7 | 94.7 | 86.9 | 77.4 | 78.7 |
| 40 on pilot −21 | 95.5 | 78.8 | 42.0 | 25.4 |
| 40 on pilot −7 | 93.8 | 78.6 | 34.9 | 16.8 |
| 40 on pilot 7 | 94.9 | 82.3 | 43.6 | 25.1 |
| **40 on pilot 21** | 94.9 | **76.9** | 37.8 | 14.0 |
| 50 on pilot 21 | 94.6 | 91.6 | 51.1 | 0.6 |
| 60 on pilot 21 | 93.9 | 97.9 | 79.4 | 0.0 |
| 40, a tenth beside pilot 7 | 94.7 | 74.5 | 43.6 | 27.2 |

- At 6 Mb/s, with one tone on or near a data subcarrier, keeping the chain is in no case measured worse than leaving it out; half a spacing beside, not weighing is better. On a pilot, or a tenth of a spacing beside it, 30 to 50 steps still cost up to about 20 points.

**What it costs without a tone, and what was tried** (`rxlink weights 500`, 15 points, 3 bits behind a perfect front, against the rule of the entry above; the tones 1000 frames a case):

| Rule | without a tone, mean and worst | 40 on pilot 21 | 50 on 9 |
|---|---|---|---|
| the entry above | 0 | 36 % | 77 % |
| the pilots' own limit, 4 for 10 | −4.2, −8.2 | 89 | not touched |
| 6 over the neighbours, the pilots only | −0.77, −3.2 | 85 | not touched |
| 6 over the neighbours, no floor | −1.9, −5.6 | 85 | 96 |
| 8 over the neighbours, no floor | −0.85, −4.0 | 76 | 96 |
| 6, floor 3 | −0.35, −1.6 | 84 | 98 |
| **6, floor 5** | **−0.07, −0.8** | **76** | **98** |
| 8, floor 5 | −0.11, −1.0 | 71 | 96 |
| 6, floor 7 | −0.04, −0.2 | 62 | 95 |

- Without the floor the cost lies mostly at 6 Mb/s and low SNR: noise alone stands over its neighbours there.

**The review** (paired frames, its own set-up without the front, outside the reports)
- **Eight chains near the threshold pay more than the four of the table:** 6 Mb/s, TGn D, 6000 frames a point, 56.5 to 55.0 % at −5 dB, 83.4 to 82.5 at −4, 96.0 to 95.8 at −3; on channels of long delay (TGn F, equal paths over 12 samples) 1.0 to 1.5 points at −4 dB, where weighing was already 1 to 2 points under not weighing. Each chain is weaker there and its noise peaks higher over the rest.
- Two and four chains, 24 and 54 Mb/s, long channels: 0 to −0.4 points.
- **Two tones on neighbouring subcarriers hide each other:** 50 steps on 9 and 10, 56.2 % with and without the condition, 69.1 without the chain; on pilot 7 and on 8, 36.9. On 9 and 11 58.8 to 83.3.
- 54 Mb/s, 16 dB, 20 steps on 9 (400 frames): 36.8 to 48.5 %, 66.0 without the chain. 24 Mb/s, 40 on a pilot: 27.5 to 58.0, 56.2 without it.

**The whole report** (`rxlink weights 1000`, 5bf7e97, `reports/rx_link_weights.txt`, 60 points):

| 3 bits behind a perfect front | points | against the entry above, mean | worst |
|---|---|---|---|
| 6 Mb/s, four chains | 45 | −0.34 | −1.2 |
| 6 Mb/s, eight chains | 3 | −0.7 | −0.8 |
| 24 Mb/s | 6 | +0.02 | −0.2 |
| 54 Mb/s | 6 | 0.00 | 0.0 |
| **all** | 60 | **−0.29** | −1.2 |

- **This is four times the −0.07 of the table of what was tried:** that one has only 6 of its 15 points at 6 Mb/s, of 500 frames. Its figures rank the rules, the price of the one taken is this 0.29. Behind the front with its master by the metric it is 0.21, behind the shipped one 0.16. Taken all the same: 18 to 39 points come back where a tone does stand.
- Weighing with 3 bits still decodes 12.0 points more on average than not weighing (12.3 before), 2 bits 0.32 less than 3.

**For the hardware:** two more lengths of 8 bits held in the pass that makes S, one subcarrier of delay, three comparisons a chain. Not in the area sketch above, and not synthesised.

**Still open:** 30 to 50 steps on a pilot; two tones side by side; weaker tones at 54 Mb/s; eight chains near the threshold, where not weighing is as good or better on long channels; what the entry above lists beside them, the founder's yes (Q44) first.
