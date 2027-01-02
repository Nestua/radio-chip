# Gate journal: receiver front (packet detection, CFO, timing)

Block: the first receiver stage (R0-08): find an 802.11a/g PPDU in the sample stream, estimate
and remove its carrier frequency offset, and place the FFT window of the first long training
symbol. Model: `crates/radio-phy/src/rx_front.rs` (float reference in R0-08a, fixed-point model in
R0-08b). Downstream: channel estimation and equalisation (R0-09), SIGNAL decode, Viterbi (R0-10).

## 2026-11-17 · G0 · design, revised after independent review (PHY architecture decision)

**Founder decisions, 2026-11-18**: build both detectors and choose by measured data; targets
split by mode as below; our boards use a **TCXO ≤ ±2 ppm**.

An independent reviewer (fresh agent, given the draft and the standard, not our conclusions)
checked the first draft. Confirmed: the 9 dB sensitivity SNR (also at 10 and 5 MHz), the CFO
tolerances, the coarse range, the preamble facts, Doppler ≈ 0.6 kHz at 30 m/s. Found and fixed
below: (B1) θ ≈ 0.7 cannot reach 99 % at 4 dB with an acceptable false-alarm rate — the metric
|C|/P tends to SNR/(1+SNR) = 0.716 at 4 dB, while ≤ 1 false alarm/s needs θ ≈ 0.59 (Pfa per sample
= e^(−θ²L) on noise); (B2) the CFO variance formula held only for L ≤ D and high SNR; plus the
fine range per bandwidth, combining the STF and LTF estimates, latency budget, AGC/DC, timing
details, a stronger detector alternative, an air-to-ground channel, and stronger tests.

### Requirements
- **Standard (IEEE 802.11-2024 §17.3.10.6.1)**: a PPDU at minimum sensitivity must be detected
  with probability > 90 % within 4 µs at 20 MHz (8 µs at 10, 16 µs at 5 MHz). With the
  standard's assumptions (noise figure 10 dB, §17.3.10.2) that is **SNR 9 dB** at every
  bandwidth (−82 vs −91 dBm, −85 vs −94, −88 vs −97). The 4 µs budget (80 samples) includes
  correlator length, run length, filter and pipeline delay and AGC settling — all counted.
- **Ours — 802.11 mode**: meet the standard with margin; **Pd ≥ 90 % at 4 dB**, false alarms
  ≤ 1 per second on noise (5·10⁻⁸ per sample at 20 MHz).
- **Ours — TDMA long-range mode (ADR 0001)**: the receiver knows its slot, so detection is
  **gated to the expected slot window**; the false-alarm budget relaxes by orders of magnitude and
  **Pd ≥ 99 % at 4 dB** becomes realistic. A longer TDMA preamble is a protocol decision left to
  the MAC design (open question 1).
- **CFO range**: ±40 ppm between two stations (§17.3.9.5) at up to 5.885 GHz = **±235 kHz**.
  Coarse (STF, lag 16) is unambiguous to ±fs/32: 625 / 312 / 156 kHz at 20 / 10 / 5 MHz; fine
  (LTF, lag 64) to ±fs/128: 156 / 78 / 39 kHz. At 5 MHz a ±25 ppm crystal pair (±290 kHz) exceeds
  the coarse range, so **our boards need a TCXO** (≤ ±2 ppm proposed; the standard's ±10 ppm at
  5 MHz is the floor) — a hardware requirement for R3/R4, **decided: ≤ ±2 ppm**.
- **Timing**: the FFT window must start inside the cyclic prefix after the channel's delay
  spread. Sample-clock drift (40 ppm over a 5.5 ms maximum 6 Mb/s PSDU ≈ 4.4 samples) exceeds any
  fixed back-off, so R0-09 tracks it with the pilots and slips samples; TDMA frames are capped.

### Algorithms (textbook, none proprietary) — two detectors compared before committing
1. **Detector A — normalised delay-and-correlate on the STF** (Schmidl & Cox 1997):
   C(n) = Σ_{k<L} r(n+k)·r*(n+k+16), normalised by √(P₁P₂) (both windows' energies, so the
   metric ≤ 1); detect when |C|² ≥ θ²·P₁P₂ for N consecutive samples. Immune to CFO and channel.
   Weak at low SNR because of the noise×noise term.
2. **Detector B — sign-quantised 16-tap STF matched filter** (±1 ± j coefficients, adders only),
   magnitudes summed non-coherently over STF periods, normalised by energy. Loses only ~0.5 dB
   to a 232 kHz CFO at 20 MHz (more at 5 MHz — another reason for the TCXO) and avoids the
   noise×noise term, so it is expected to win at low SNR. Its product between periods also gives
   a coarse CFO.
   **R0-08a implements both and picks by measured Pd at the false-alarm budget** (and by
   robustness to DC, a CW tone and a gain step). Either may be followed by a confirmation stage
   (the LTF cross-correlation below) before the acquisition is declared.
3. **DC blocker** in front of the detector (a DC offset or CW spur correlates perfectly at lag 16
   and would trigger constantly).
4. **CFO — both estimates, combined**: coarse from lag 16 over the STF after detection, fine from
   lag 64 over GI2 + both LTF symbols (L = 96), the fine one resolved against the coarse one, the
   two combined by inverse variance. Accumulation stops before GI2 for the STF part.
5. **Timing — cross-correlation with the 64-sample long training symbol** on the coarse-corrected
   signal, searched in a window derived from the detection-plateau uncertainty (~96 samples); the
   symbol grid is set by the **maximum energy of |xcorr|² over a sliding window of GI − B
   samples** (captures the multipath cluster, not just the strongest tap), then the FFT window
   **backs off B into the cyclic prefix, B specified in ns** (≈ 200 ns: 4 / 2 / 1 samples at
   20 / 10 / 5 MHz). The linear phase this adds is absorbed by channel estimation (R0-09).
6. **Correction**: an NCO rotates every following sample by the combined CFO. Residual CFO and
   clock drift: pilots, R0-09.
7. **AGC interaction** (AGC itself is R1/R3): the CFO accumulators are frozen until gain has
   settled; the channel simulator gains DC offset, CW tone and gain-step impairments to test it.

### CFO estimator variance (the theory the G1 gate checks; SNR = Ps/σ², σ² complex noise)
var(Δf̂) = var(φ̂)/(2π·D/fs)², φ̂ the angle of a lag-D correlation over L samples:
- L ≤ D (no overlap): var(φ̂) = (1/(L·SNR))·(1 + 1/(2·SNR));
- L ≥ D (overlapping; both the STF and the LTF case — corrected 2026-11-18, see G1): var(φ̂) =
  (D·SNR + L/2)/(L²·SNR²);
both reduce at high SNR to 1/(L·SNR) and D/(L²·SNR). Gate: Monte-Carlo variance within ±20 % of
these, unbiased, at 6–25 dB; also not below the Cramér–Rao bound.

### Interfaces
- In: complex baseband samples at fs (20/10/5 MHz) from a 12-bit ADC (AD9361 in R3);
  R0-08a takes `(f64, f64)`, R0-08b fixes the formats.
- Out: `Acquisition { detected_at, ltf_start, fft_start, cfo_hz }` and the CFO-corrected samples.

### Fixed point (R0-08b, after the float reference passes G1)
Correlators, the product comparison, a CORDIC for ∠, an NCO, the sign-quantised filters. Budget:
Pd/Pfa unchanged within Monte-Carlo noise, CFO RMS within +10 % of float, the start of the packet
within two samples of float's and no more frames lost than with taps of 8 bits (the founder, 2027-01-01, Q47; until
then: identical in ≥ 99.9 % of frames).

### Gates
- **G1 (R0-08a)**, references we did not write:
  1. Ground truth: `build_ppdu` frames (G1 against Annex I) through the channel simulator (G1
     against theory) with known CFO, delay and first-path delay.
  2. Theory: the variance expressions above and the Cramér–Rao bound.
  3. An outside receiver as a black box (gr-ieee802-11 under ADR 0005, or OpenOFDM's Python
     receiver): Pd and CFO-RMS curves on the same impaired frames — ours must be no worse.
  4. End to end: front end + genie channel knowledge + R0-10 decode the frames the front end
     accepted.
  Required tests: noise only ≥ 6·10⁷ samples with zero false alarms (≤ 1/s at 95 % confidence);
  DC, CW-tone and gain-step cases; CFO at ±235 kHz, at the ±fs/32 edge and at the 5 MHz fine
  edge; drift over a maximum-length frame; known first-path delay; a truncated STF without LTF
  must not acquire; mutations flipping a conjugate or a lag sign.
  The standard's CCA figure is a requirement checked by these runs, not a reference.
- Channels: AWGN, TGn B/D/E (E's 730 ns is inside the 800 ns guard; only F exceeds it) and an
  air-to-ground Rician case (two-ray, K from R0-07d) for the drone link.

### Open questions
1. TDMA preamble: slot gating is assumed; a longer preamble (doubled STF) is a protocol choice
   for the MAC design.
2. ~~TCXO tolerance~~ — decided: ≤ ±2 ppm on our boards (R3/R4 hardware requirement).
3. First-path vs energy-window timing in TGn F (delay spread > guard): measure after R0-09.

## 2026-11-18 · G1 · R0-08a float reference: detector chosen by measurement
Model: `crates/radio-phy/src/rx_front.rs`. Gates: `tests/g1_rx_front.rs` (15 tests, ~9 s),
`tests/g1_rx_front_openofdm.rs` (outside receiver). Measurements: `radio-tools` bin `rxfront`
(`tail`, `pd`, `robust`, `frames`); full output in `docs/gates/reports/rx_front_detectors.txt`.
Command: `cargo test --release -p radio-phy --test g1_rx_front --test g1_rx_front_openofdm`
(rustc 1.98.1, base 2ad2f79). Test-first: the gate was written against the planned API and
failed to compile; the first run of the model then failed 9 of 14 tests (findings below).

### Decision (founder delegated "pick by data"; confirmed 2026-11-18: "берем А", with a follow-up
to tune it to the maximum — BACKLOG R0-08c)
**Detector A — normalised lag-16 autocorrelation, L = 48, θ = 0.575, 4 consecutive samples.**
Pd within 4 µs, CFO uniform ±235 kHz, 4000 frames per point:

| Pd | AWGN 2 dB | AWGN 4 dB | TGn B 9 dB | TGn D 9 dB | TGn E 9 dB |
|---|---|---|---|---|---|
| A autocorrelation | 0.825 | **0.999** | **0.936** | **0.988** | **0.998** |
| B sign-quantised matched filter | 0.301 | 0.471 | 0.536 | 0.367 | 0.272 |
| B exact-tap matched filter | **0.966** | **0.999** | 0.948 | 0.886 | 0.720 |

(TGn is a static Rayleigh realisation per frame, so its Pd includes deep fades.) B with exact
taps wins only at ≤ 2 dB in AWGN; any frequency-selective channel, and even a half-sample
delay (noise-free peak metric 0.49–0.56), distorts the STF it is matched to. B sign-quantised
has a ceiling, not just a loss: its taps cost 2.6 dB (below) and at a half-sample delay with
±235 kHz CFO its noise-free peak metric is 0.23–0.37 against the 0.35 threshold, so some frames
are never detected (Pd stops at 0.73 at 12 dB). False-alarm budget,
`rxfront tail` on 10⁹ noise samples: A at θ = 0.575, run 4 had **no event** (< 10⁻⁹ per sample;
budget 5·10⁻⁸ = 1/s); B (both) at θ = 0.35 ≈ 10⁻⁸. Robustness (`rxfront robust`, 10⁷ samples
per case): **no false acquisition by any detector** under DC to +30 dB, CW tones −10…+20 dB
and ±10…30 dB gain steps. A *detects* on CW ≥ −3 dB over the noise and on DC transients after
gain steps; the LTF stage rejects all of it. Packets at 10 dB SNR under CW, counted only with
the FFT start within ±2 samples *and* the CFO within 2 % of the subcarrier spacing: ≥ 97 % up
to a spur 3 dB under the noise; 74–88 % at 0 dB; 42–60 % at +3 dB (timing still exact: the
spur, 7 dB under the signal, pulls both lag correlations toward its own frequency); nothing at
+10 dB. The same for every detector — the CFO estimators are shared — so CW above the noise is
an estimator limit (open question 4), not a detector property.

### Findings while building the gate (each fixed, the gate catches each)
1. **The fine CFO window overlaps** (L = 96 > D = 64), so the G0 text's "L ≤ D, the LTF case" was
   wrong: both estimators follow the overlapping form. Derivation (now the gate's theory): a
   noise sample entering both as n_m and n*_m contributes only to the real part; the angle
   variance is [σ²/2·Σ_m |α_m − β_m*|² + L·σ⁴/2]/|A|², which for constant envelope gives
   (D·SNR + L/2)/(L²·SNR²) for L ≥ D and (1/(L·SNR))(1 + 1/(2SNR)) for L ≤ D. Combination weight
   recomputed from the constants (below).
2. **Sign-quantised taps cost 2.6 dB**: ρ² = |⟨q, s⟩|²/(‖q‖²‖s‖²) = 0.553 for the STF period
   — not in the G0 review. Exact-tap B added to the comparison as the bound.
3. **Search window**: detection can fire as early as STF + 15 (noise-free); the LTF search now
   spans [d + 24, d + 264) and a maximum in its last 64 + (GI − B) positions is not trusted
   (the next detection retries) — GI2 is half an LTF symbol, so T1 − 64 matches partly and
   won when the true T1 lay beyond the window, which a tone triggering A early provoked.
4. **LTF correlation is coherent over T1 T2** (128 samples): 64 late (T2 + SIGNAL) now keeps
   0.23 of the peak instead of 0.5 (the T2 ambiguity), while 64 early keeps 0.59 (GI2 is half a
   symbol), a margin of only 2.3 dB that the edge-peak rule (3) covers. With (3) this took packets under a +3 dB spur on the
   STF grid (1.25 MHz) from 0.72 to 1.00. A peak-to-average confirmation tried on the way
   proved redundant once (3) and (4) were in and was removed.
5. **DC blocker start-up**: m[−1] = x[0] made a ringing DC estimate that triggered A at stream
   start; it is now the mean of the first 2^shift samples.
6. **Fine-window guard**: our frames are not windowed; through the sinc interpolator a
   half-sample delay smears STF→GI2 and T2→SIGNAL, biasing the fine estimate by −300 Hz at
   20 dB. 4 samples are kept clear at each end (L = 88): −70 Hz left (σ/6 at 20 dB), std +9 %;
   8 samples would remove it at +20 % std. The AWGN gate bounds the bias at 5σ_mean + σ/4.

7. **Coarse CFO re-anchored on the timing** (independent review, below): anchored on the
   detection, the coarse window began before the STF at ≥ 10 dB (A fires at STF + 26…34) and ran
   into GI2 at 0–2 dB; under a spur that keeps A firing it sat on the spur (coarse error RMS
   46 kHz, 23 % of it leaking into the result). Now a provisional detection-anchored estimate
   serves only the LTF search, and the final coarse estimate uses products [T1 − 160, T1 − 64)
   of the STF located from the timing. CFO RMS against the combined theory went from +5…11 %
   to −0.4…+2 %.

### Independent review (risk point), 2026-11-18
A fresh reviewer, given the code and the standard but not our conclusions, confirmed the sign
conventions (including OpenOFDM's), the combination weight and the independence of the two
estimates, the index arithmetic of every window, the statistical basis of the threshold (0 in
6·10⁷ ⇒ ≤ 5·10⁻⁸ at 95 %) and licence hygiene; it agreed the detector choice follows from the
data. Its findings and what was done:
1. Coarse window mis-anchored under a spur, CW claims checked timing only → finding 7, CFO now
   part of the robustness criterion and the claims above restated.
2. Coarse window not inside the STF → finding 7.
3. Timing is a block search with retries over overlapping data (decision needs samples to
   d + 404) → scoped into R0-08b: restate as a streaming rule first (open question 8).
4. DC-blocker start-up averages *future* samples → scoped into R0-08b (open question 9).
5. "64 early keeps a quarter" was the single-symbol figure → finding 4 corrected.
6. Sign-tap B has a ceiling, not only a 2.6 dB loss → decision text corrected.
7. OpenOFDM comparison: our SIGNAL ignored parity; its CFO is coarse-only → parity now required
   on our side, the CFO row labelled; nits: the false-alarm law is checked at L = D = 16 where it
   is exact — the deployed L = 48 windows overlap, so its threshold rests on measurement alone.

### Model as merged
- DC blocker μ = 2^−7; detector A as above; provisional coarse CFO lag 16 over products
  [d − 40, d + 56) for the LTF search only;
  LTF timing by coherent 128-sample cross-correlation, energy over a GI − B window, latest start
  within 7/8 of the maximum; confirmation by normalised window energy ≥ 0.5 (≈ SNR/(1 + SNR) for
  a packet, (GI − B)/128 for noise); fine CFO lag 64 over GI2 + T1 vs T1 + T2 less the guard;
  final coarse CFO lag 16 over STF products [T1 − 160, T1 − 64);
  combined Δf = coarse + w·residual, **w = 0.771** = v_c/(v_c + v_f) from v ∝ 1/(L²·D); back-off
  200 ns (4/2/1 samples); `Acquisition { detected_at, ltf_start, fft_start, cfo_hz, … }`.

### Evidence
1. **Theory, CFO** (`lag_correlation_cfo_is_unbiased_with_the_theoretical_variance`, 4000 trials
   per point): STF (L 96, D 16) and LTF (L 96, D 64) at 6/10/15/25 dB — std within 3 % of the
   first-order theory (e.g. STF 10 dB 2967 vs 2988 Hz, LTF 25 dB 233.5 vs 233.4 Hz), unbiased,
   above the known-waveform CRB (efficiency 0.6–0.9).
2. **Theory, false alarms**: with L = D the two windows are independent and
   P(|ρ̂| ≥ θ) = (1 − θ²)^(L−1): measured 0.2423/0.0334/0.00132 vs 0.2430/0.0336/0.00124.
3. **Noise only**: 6·10⁷ samples, zero detections (chosen detector).
4. **Pd**: 0.999 at 4 dB (target ≥ 0.90), 1.000 at 9 dB (standard: > 0.90).
5. **Ground truth** at 20/10/5 MHz, 10 and 20 dB, 1000 frames each, random start, fractional
   delay and CFO (±235 kHz; ±25 kHz at 5 MHz, the TCXO pair): FFT start within ±1.5 samples of
   first path − B every time; CFO RMS within −0.4…+2.2 % of the combined theory (gate ±8 %;
   1339 vs 1330 Hz at 20 MHz 10 dB, 408 vs 399 at 20 dB, 99.4 vs 99.8 Hz at 5 MHz 20 dB), with
   the combination weight derived independently in the test. CFO edges ±235 kHz, ±600 kHz (fs/32 = 625),
   5 MHz ±150 kHz and the fine edge ±39/−45 kHz: within 1 % of the subcarrier spacing.
   ±40 ppm SFO + CFO: timing and CFO right. Truncated STF without LTF: detected 200/200,
   acquired 0/200. Two-path (0.3 at 0, 0.7 at 6 samples): FFT start B before the first path.
   TGn B and D: ISI-free in 100 % of realisations; E: 0.5 % ISI-free (its tail exceeds
   GI − B), mean ISI power 1.9·10⁻³ (−27 dB).
6. **End to end**: front end + LS channel from the LTF + pilot phase + R0-10 Viterbi decode
   100/100 6 Mb/s 100-octet frames at 8 dB, CFO ±235 kHz.
7. **Outside receiver**: OpenOFDM's Python decoder (Apache-2.0, ea638eb, unmodified, black box,
   `tools/ref/rx_front_openofdm.py`; its input file wrapped to raise at EOF because
   `decode_next` spins forever on a frame it cannot find) on 800 frames (`rxfront frames 200`,
   FNV f1ee656c89b4b18c), noise over the frame only (its absolute power trigger), same int16
   samples into ours:

   | SNR | SIGNAL ours / OpenOFDM | PSDU ours / OpenOFDM | CFO RMS ours / OpenOFDM |
   |---|---|---|---|
   | 2 dB | 0.995 / 0.695 | 0.935 / 0.445 | 4424 / 16012 Hz |
   | 4 dB | 1.000 / 0.730 | 1.000 / 0.710 | 3090 / 10429 Hz |
   | 6 dB | 1.000 / 0.840 | 1.000 / 0.825 | 2420 / 7469 Hz |
   | 9 dB | 1.000 / 0.905 | 1.000 / 0.890 | 1613 / 4839 Hz |

   SIGNAL requires good parity on both sides. Its CFO is coarse-only (the fine estimate is
   disabled in that commit) and each RMS is over the frames that receiver located, so the CFO
   row is a low bar; its timing is the two strongest LTF correlation peaks. Required: ours no
   worse at every SNR — met with wide margin.

Mutation check (each restored with `cp` + `touch`; 14 mutations, all caught):
| Mutation | Fails |
|---|---|
| lag-correlation conjugate flipped | CFO theory, ground truth, edges, SFO, DC, CW, gain, e2e |
| CFO sign flipped | same 8 |
| detector lag 15 instead of 16 | 9 tests incl. truncated STF, multipath |
| coarse correction sign | ground truth, edges, SFO, DC, CW, gain, e2e |
| energy window keeps the earliest start | ground truth, edges, SFO, multipath, DC, CW, gain |
| combination weight 0.5 | ground truth (weight and CFO RMS vs independently derived theory) |
| final coarse anchored on the detection again | ground truth (CFO RMS vs theory, ±8 %) |
| DC blocker frozen after start-up | DC (offset switched on mid-stream) |
| back-off ignored | ground truth, edges, SFO, multipath, DC, CW, gain |
| single-symbol LTF correlation | 8 tests |
| edge-peak rejection removed | CW (+3 dB spur on the STF grid) |
| LTF confirmation off | truncated STF, CW, gain |
| detector threshold 0.45 | noise only, DC, gain |
Two mutations (blocker frozen, edge rejection) first survived; the DC-mid-stream and the
randomised 1.25 MHz spur cases were added for them. A conjugate flip inside the detector's
own |C| is an equivalent mutation (|C| unchanged), so the lag was mutated instead.

### Open questions
4. **Interference above the noise**: a CW spur ≥ 0 dB over the noise keeps A firing (harmless
   for acquisitions, but in hardware the LTF stage then runs continuously) and biases both CFO
   estimators toward the spur (≈ −0.5 kHz at −10 dB INR; 7 kHz RMS at +3 dB, 10 dB SNR). Candidates: switch to
   exact-tap B while A is saturated, or a spur notch. Decide with R3 hardware spur data.
5. **AGC interface** (+ R0-08b G2: idle noise must stay ≥ ≈ 1 LSB rms, −65 dBFS, or the ADC
   makes it sparse and the detector false-alarms): on a gain step the DC estimate should be rescaled by the same step (the
   AGC knows it) and detection blanked while gain settles; today the LTF stage absorbs the
   transient detections. Defined with the AGC (R1/R3). Measured on 2026-11-19 (the entry
   "the DC blocker at a gain change" below): a rescale or a restart matters only for large offsets.
6. **TDMA mode** (slot-gated, relaxed false-alarm budget): exact-tap B is 0.83 vs 0.23 at 0 dB
   AWGN; with a gated window either detector's threshold can drop. Re-measure in the MAC design.
7. **Fixed point (R0-08b)**: the 128-tap complex LTF correlator over a 240-position search is
   the largest block; sign- or 3-bit-quantised LTF taps and the combination weight as a shift
   sum (0.771 ≈ 0.75 + 1/64) go to G2.
8. ~~**Streaming timing**~~ — done in R0-08b part 1 (below). Was: restate the block search with retries as
   a causal rule (running maximum of the energy metric, accepted once 64 + (GI − B) positions
   pass without a larger one) and size the sample buffer from it; the final coarse estimate
   also needs the STF products kept until the timing is known (≈ 250 samples of buffering).
9. ~~**Causal DC start-up**~~ — done in R0-08b part 1 (gear-shifted μ). Was: the model's m[−1] averages the first 2^shift samples ahead;
   the RTL needs a causal equivalent (delayed enable or a gear-shifted μ) and the model must
   match it. Packets starting 10–130 samples into the stream still acquire 100/100 at 20 dB.

## 2026-11-18 · G1 · R0-08b part 1: streaming receiver, causal DC blocker (open questions 8, 9)
Model: `RxFront` and `DcBlocker` in `crates/radio-phy/src/rx_front.rs`; `acquire`/`acquisitions`
run it sample by sample. Command: `cargo test --release -p radio-phy --test g1_rx_front
--test g1_rx_front_openofdm` (rustc 1.98.1, base 3e65564); measurements `rxfront pd 4000`,
`rxfront robust 10` (report updated; the R0-08a block-model figures are in its git history).
Test-first: the new gates were written against the planned API; on a shim around the block
model `dc_blocker_is_causal` and `streaming_decisions_are_causal_and_bounded` failed
(future-sample start-up; decisions up to d + 404); the spur gate (below) failed on the first
streaming draft (261/400).

### What changed (fixed point and RTL follow this form)
1. **DC blocker, causal (OQ 9)**: m[−1] = 0 and a gear-shifted pole μ_n = 2^(−min(7, ⌊log₂(n+1)⌋)):
   a power-of-two running mean that is the steady-state 2^−7 pole from n = 127 (an 8-bit
   saturating counter and a barrel shifter). A stream opening on DC loses it at n = 0 (μ₀ = 1).
2. **Streaming timing (OQ 8)**, one sample in, at most one acquisition out, no sample processed
   twice, one search at a time:
   - The detector (same arithmetic, now a streaming state also behind `detect`) opens an LTF
     search at its first event (positions from d + 24); every later event moves the window end
     to event + 264; with no event for that long the search closes (power: the RTL gates the
     128-tap correlator while idle).
   - **Provisional CFO latched at every event** from the lag-16 sum over the 96 products whose
     later sample is ≤ n − 24 (`LATCH_LAG`: the last event on a packet falls ≈ 10–25 samples
     into GI2), driving an NCO on the stream the correlator sees. It replaces the old window
     that reached 56 samples *after* the detection, and the retries: under a spur that keeps A
     firing, the latch follows the STF once it arrives.
   - Correlator |Σ z(i+k)·[L L]*(k)|² for i = n − 127, energy over GI − B positions, **running
     maximum accepted once 64 + (GI − B) later positions inside the window are no larger** (the
     old edge rule, stated causally); latest start ≥ 7/8 of the maximum. A candidate that fails
     confirmation is dropped and the running maximum restarts at the next position.
   - **Confirmation, two rules, on the history corrected by the final coarse CFO**: the
     non-coherent energy Σ|xc(T1)|² + |xc(T2)|² (64-sample correlations) normalised ≥ 0.5,
     tolerant of a CFO error (sinc²(64δ/fs) instead of sinc²(128δ/fs)); and the coherent
     |xc(T1) + xc(T2)|² normalised ≥ 0.25 (`LTF_COHERENCE`; noise ≈ 0.09): the LTF repeats.
   - Fine CFO from the lag-64 sum on the DC-blocked stream (independent of the NCO), resolved
     against the final coarse estimate (±fs/128); final coarse as before, [T1 − 160, T1 − 64).
     All read a 512-sample history: oldest sample T1 − 160, decision by T1 + 64 + 2(GI − B) +
     127, i.e. ≤ 381 samples back.

### Independent review (PHY architecture, risk point), 2026-11-18
A fresh reviewer, given the diff, the old model and the standard but not our conclusions,
verified every ring read against its capacity, the latency bound at 20/10/5 MHz, the index
arithmetic against the block model, the gear shift and no livelock under spurs (400/400 at
+3…+10 dB). No must-fix. Findings and what was done:
1. **Spur at the noise level at the 4 dB target: 256/400 placed vs the block model's 319/400**
   (its retries gave several provisional estimates a chance). Diagnosis: the true T1 was found
   but failed the coherent confirmation — a spur at the noise level biases even the final coarse
   estimate by ≈ 50–60 kHz (open question 4), costing the 128-sample coherent correlation
   ≈ 2 dB at a metric already ≈ SNR/(1+SNR+INR). Latch ending before GI2 + confirmation on the
   final coarse: 294/400; **non-coherent confirmation: 390/400** (block model on the same gate
   332/400). Gate `spur_at_the_noise_level_at_the_4_db_target` (≥ 360 = the 0.90 target).
   The non-coherent rule alone then confirmed one DC transient after a −30 dB AGC step in
   `rxfront robust` (normalised 0.62: a small correlation at every window position, coherent
   0.007), hence the coherence rule, and that case is now gated (`gain_step_robustness`).
2. The drop-and-restart comment claimed no T1 can be lost: wrong — a weaker true T1 within
   63 + (GI − B) positions after a stronger failing candidate (a strong burst ending just before
   a packet) is lost; the block model retried. Accepted and documented; not observed.
3. Gate gaps: bound and causality now also at 10 and 5 MHz; the "+ (GI − B)" in the acceptance
   rule survives mutation (kept: it is the old rule, and the latest start can move the grid
   GI − B past the maximum); the DC gear schedule one sample early survives (G3 vectors pin it).
4. `acquire(x, from)` filters on the opening detection: documented. Nits: the history guard is
   kept (the HISTORY = 256 mutation shows it bites); latches during T1T2 happen only with a spur
   stronger than the signal (none observed below it) — noted for open question 4.
5. Hardware realism, for the fixed-point step: the model re-sums 96 products per latch and
   96 + 88 + 2·w·64 at the decision; the RTL needs running accumulators (lag 16 delayed, lag 64)
   or a stated multi-cycle decision; the float `rem_euclid` phase becomes a wrapping integer
   phase with a LUT/CORDIC; the recompute-every-4096 exists only for float drift.

### Evidence
1. All R0-08a gates and the OpenOFDM comparison pass; printed figures equal the block model's
   to within 0.1 Hz of CFO RMS (e.g. 1338.8 vs 1339, 408.0, 99.4 Hz; OpenOFDM set unchanged:
   ours SIGNAL 0.995/1/1/1, PSDU 0.935/1/1/1 at 2/4/6/9 dB). +3 dB spur on the STF grid 200/200
   placed, CFO RMS 7138 Hz (as before). End to end 100/100.
2. New gates (6): causal DC prefix property; stream opening on DC 10 dB over noise: no
   acquisition, residual DC < 0.05 over samples 128..384; packets 10–130 samples into the stream
   50/50 each exact; decisions unchanged when the stream is cut after `decided_at` or its tail
   replaced, `decided_at` ≤ T1 + 64 + 2(GI − B) + 127 (500 frames, 4–25 dB, 20/10/5 MHz); a
   search without a packet closes in bounded time and stays open before; 20 back-to-back frames;
   the spur at the noise level at 4 dB (390/400).
3. `rxfront pd 4000`, detector A, acquisition rate streaming vs block: AWGN 0 dB 0.559 vs 0.513,
   2 dB 0.992 vs 0.990, ≥ 4 dB 1.000 both; TGn B/D/E higher or equal at every SNR (B 2 dB 0.586
   vs 0.570, D 4 dB 0.876 vs 0.865, E 0 dB 0.464 vs 0.434). Pd within ±0.0008 (DC start-up).
   Exact-tap B also gains (AWGN 0 dB 0.938 vs 0.918).
4. `rxfront robust 10`: **no false acquisition** in any case or detector; acquisition rates
   under DC/CW/gain steps within ±0.006 of the block model.

Mutation check on the final model (each restored with `cp` + `touch`):
| Mutation | Fails |
|---|---|
| accept the running maximum at once | 14 tests |
| latch the provisional CFO only at the first event | 12 tests |
| NCO sign flipped | 11 tests |
| window end not moved by later events | search-closes, spur 4 dB, CW |
| search never closes (both close rules) | search-closes |
| no gear shift (μ = 2^−7 from m = 0) | start-up, DC |
| DC estimate frozen after start-up | start-up, DC |
| fine not resolved against coarse | edges, ground truth, SFO, e2e |
| earliest start instead of latest | 10 tests |
| HISTORY 256 instead of 512 | 11 tests |
| lag-correlation conjugate flipped | 11 tests |
| detector lag 15 | 15 tests |
| weight 0.5 | ground truth |
| back-off ignored | 10 tests |
| single-symbol search template | 12 tests |
| detector threshold 0.45 | noise only, DC |
| final coarse anchored on the opening detection | 8 tests |
| confirmation without the coarse correction | 8 tests |
| coherent-only confirmation | spur 4 dB |
| non-coherent rule off | truncated STF, gain step, CW, spur 4 dB |
| coherence rule off | gain step (±30 dB) |
Survivors: `LATCH_LAG` 0 (measured 382 vs 390/400 on the spur gate, ~1σ: a real but small
gain below the gate's resolution); acceptance without the "+ (GI − B)" (above); restarting the
running maximum over the stored positions instead of dropping them (simplest kept, item 2).

### Open questions
10. **Fixed point (R0-08b part 2)**: running accumulators instead of re-sums at latch/decision
    (review item 5), integer NCO phase, CORDIC for both angles, the 128-tap search correlator
    (open question 7), the non-coherent/coherent confirmation (2·w 64-tap correlations at the
    decision, multi-cycle), weight 0.771 as a shift sum; G2 budget as in the G0 entry.

## 2026-11-18 · G0 · R0-08b part 2: fixed-point datapath and G2 method
The fixed-point model `RxFrontFixed` (`crates/radio-phy/src/rx_front_fixed.rs`) repeats
`RxFront` step by step in integer arithmetic; every width below is a parameter of
`FixedRxConfig`, chosen by the G2 sweep and then frozen as the default.

### Datapath (all integer; rounding stated per step)
- **In**: 12-bit two's-complement I/Q from the ADC (AD9361, R3), `(i16, i16)`. The ADC is common
  to both models: the float reference runs on the same integers as `f64`, so G2 measures the
  receiver's arithmetic, not the ADC.
- **DC blocker**: accumulator M = m·2^F (F fractional bits); error e = x·2^F − M (exact);
  M += e >> k (arithmetic shift, floor), k the gear shift; y = e·2^−F rounded (G2: half to
  even, not half up — finding 1 below), 13 bits.
- **Detector A**: y reduced to D bits (round, saturate); C, P₁, P₂ exact running integer sums
  (no recompute: integers do not drift); fire when den·|C|² ≥ num·P₁·P₂ with num/den = 85/256
  ≥ 0.575² (θ_eff = 0.5762, so the false-alarm rate cannot rise from the threshold itself).
  (G2 changed this: D = 13, exact comparison, num/den = 21668/2^16 — see the G2 entry.)
- **Angles**: CORDIC vectoring (N iterations, angles in units of 2π/2^A, input block-normalised
  to W_c bits by a leading-zero shift). Used for the provisional latch, final coarse and fine.
- **NCO**: P-bit phase accumulator; lag 16 makes the step the latched angle shifted right by 4;
  e^(jφ) from a quarter-wave LUT (L address bits, Q-bit amplitude); z = y·e^(jφ) rounded to Z
  bits.
- **Search correlator**: 128 taps [L L]* quantised to T bits (scaled to the LTF's peak);
  output c rounded to K bits before |c|²; energy sum, running maximum, latest-start rule as in
  the float model (the 7/8 factor as a shift: e ≥ e_max − e_max/8).
- **Confirmation**: the history (y) rotated by the final coarse angle through the same NCO/LUT
  design; 2·w correlations of 64 taps; both rules as integer comparisons with the quantised
  template's own energy in the normalisation.
- **CFO**: in phase units per sample, 2π/2^P. ω_c = angle_c·2^(P−A)/16, ω_f = angle_f·2^(P−A)/64
  resolved modulo 2^P/64 into ±2^P/128 around ω_c; combined ω_c + d·(1/2 + 1/4 + 1/64)
  (0.765625 for 0.771: the variance penalty of the weight error is < 0.1 %; G2: one rounded
  product (49·d + 32) >> 6, since three floored shifts bias by −1.5 LSB).

### G2 budget (from the G0 entry) and method
Pd within Monte-Carlo noise of the float model; false alarms: zero in 6·10⁷ noise samples at
several input levels, plus a 10⁹-sample tail for the chosen widths; CFO RMS ≤ +10 % of the
float model's; timing (fft_start) within two samples in every frame both acquire, no more frames
lost than with taps of 8 bits (since 2027-01-01, Q47; before: identical in ≥ 99.9 %). Frames: the
R0-08a scenes scaled so the packet's RMS sits at −15 dBFS (AGC settled; PAPR headroom ≈ 15 dB),
AWGN 4/10/25 dB and TGn D 9 dB, CFO ±235 kHz, fractional delay. Each width is swept with the
others generous, the smallest meeting the budget taken, then the joint set verified by the gate
`tests/g2_rx_front.rs`. The sweep goes into `docs/gates/reports/rx_front_g2.txt`.

## 2026-11-18 · G2 · R0-08b part 2: fixed-point receiver front
Model: `RxFrontFixed` in `crates/radio-phy/src/rx_front_fixed.rs` (control flow of `RxFront`,
integer arithmetic). Gate: `tests/g2_rx_front.rs` (7 tests, ~6 s). Sweep: `rxfront g2 300`,
`g2joint 3000`, `tailfx 200` → `docs/gates/reports/rx_front_g2.txt`. Command:
`cargo test --release -p radio-phy --test g2_rx_front -- --nocapture` (rustc 1.98.1, base
8e4a71c). Test-first: the gate was written against the planned API (failed to compile); the
onset/high-SNR test was written for the review's finding and failed (743 vs 0 events) before
the fix.

### Chosen formats (`FixedRxConfig::default()`)
| Stage | Format | Smallest passing alone (sweep) |
|---|---|---|
| ADC in | 12 bits | — |
| DC blocker | accumulator F = 10 fractional bits; output y 13 bits, convergent rounding | F ≥ 8 (below: dead zone ⇒ residual DC ⇒ 10⁵–10⁶ false alarms) |
| Detector A | full 13-bit y (D = 13), exact sums, exact comparison 2^16·\|C\|² ≥ 21668·P₁P₂ (θ_eff 0.575002) | D 8–12 false-alarm; D 6–7 pass only because the five sampled levels miss their sparse level (finding 2) |
| CORDIC | N = 16 micro-rotations, input normalised to W_c − 3 magnitude bits so x/y fit W_c = 18-bit registers (modelled as wrapping), angles A = 16 bits | N ≥ 10, W_c ≥ 14, A ≥ 12 |
| NCO | phase P = 22 bits (CFO step 4.8 Hz at 20 MHz), quarter-wave table L = 9 address bits, Q = 11-bit amplitude | P 22 is the floor tried, L ≥ 7, Q ≥ 6 |
| Search correlator | z Z = 12 bits, taps T = 8 bits (6 since 2027-01-01), output K = 20 bits before \|c\|² | Z ≥ 10, T ≥ 6, K ≥ 15 |
| Coarse/fine CFO | E = 12-bit inputs to the lag-16/lag-64 sums | E ≥ 9 (+6 % at 25 dB); 11: +1.6 %, 12: +0.7 % |
| Combination | (49·d + 32) >> 6 = 0.765625·d, rounded | — |
The joint set sits above the one-at-a-time minima on the angle path (A/N/W_c) and the
correlator path (Z/Q/K): every perturbation flips the same rare near-ties of the energy window,
so their effects add. On 12 000 paired frames (`g2joint`): the chosen set disagrees on the FFT
start in 5 (0.042 %; budget 0.1 %; Poisson 95 % upper bound ≈ 10.5, 0.088 %), all ±1 sample,
in AWGN 25 dB and TGn D; a lower joint set (A14 N14 W_c15 Z10 Q9 K17) in 12 (0.100 %, fails);
a generous set (all widths +2…+6) in 0 — precision, not an irreducible floor.

### Findings
1. **Rounding must be unbiased.** Narrowing with half-up (or floor) adds up to ½ LSB of DC; on a
   quiet input that DC correlates perfectly at lag 16. All narrowing is convergent (half to
   even, R0-11's `requantize`).
2. **The detector must see the full 13 bits.** Narrowing to D < 13 makes the idle noise sparse
   at some input level — D = 8 at −45 dBFS (1562 false alarms in 3·10⁶), D = 10 at −55, D = 12
   at −65 — and the normalised correlation of sparse sequences has a heavy tail.
3. **AGC floor requirement (R1/R3)**: below ≈ 1 LSB rms (−75 dBFS, σ ≈ 0.36 LSB) the ADC itself
   makes the noise sparse and *both* models false-alarm (float 1205, fixed 919 in 3·10⁶). The
   AGC must keep idle noise at or above ≈ −65 dBFS. Added to open question 5.
4. The DC accumulator needs F > 7 (the steady-state shift): with F ≤ 7 the floored e >> 7
   freezes errors below 2^(7−F) LSB.

### Pre-PR review (fresh agent, code only), 2026-11-18
Confirmed control-flow parity line by line, the integer identities (7/8 keep, both
confirmation rules as 2x ≥ E_L·rx), signs, wraps, no runtime float on the data path. Findings:
1. **Must-fix — detector normalisation**: a common shift sized on max(P₁, P₂) (block floating
   point, 10 bits) zeroed the smaller sum at a power onset and fired unconditionally: 743
   events vs 0 (float) within 64 samples of 200 −65 → −15 dBFS onsets; `detected_at` off in all
   frames at 40/50 dB. Fixed: exact comparison in i128 (|C|, P₁, P₂ < 2^32). An RTL may
   normalise each term separately only with the model. Gate: onsets 0 vs 0; same detection as
   float in 197/200 (40 dB) and 199/200 (50 dB).
   On the way: with θ² = 85/256 (θ_eff 0.5762) the detection came one sample late in 15 % of
   40 dB frames (steep ramp); now 21668/2^16 (θ_eff 0.575002).
2. CORDIC x/y need headroom for √2 × gain 1.65: normalised to W_c − 3 bits (was W_c − 2,
   which overflows an 18-bit register at full-scale diagonals); the register is modelled
   wrapping, so the old margin now fails the CORDIC test (mutation).
3. The gate netted float-only against fixed-only frames; now per-frame disagreements (both
   ways) ≤ 1 % + 3σ, in the gate and in `rxfront g2`.
4. Docs said half-up; the first joint-set and float spur numbers were not in the report — now
   `g2joint` runs the lower set and the gate measures float and fixed on the same spur frames.
5. `RxConfig::detector/threshold` are ignored by the fixed model (documented);
   `FixedRxConfig::is_valid` guards widths (the receiver does nothing on an invalid set).
   Nits taken: CORDIC bound called "derived (loose)", tables computed once per receiver,
   combination rounded; NCO top-L-bit truncation (−π/2^L constant phase) left as is.

### Evidence (budget from the G0 entries)
1. **Paired frames** (gate, 1500 frames: AWGN 4/10/25 dB, TGn D 9 dB, −15 dBFS, CFO ±235 kHz):
   Pd 398/400/400/295 both models, 0 frames disagreeing on detection or acquisition; FFT start
   identical 1499/1499; CFO RMS fixed vs float 2936/2923, 1349/1346, 228/228, 1819/1813 Hz
   (≤ +0.5 %; budget +10 %). `g2joint` 12 000 frames: 0 detection/acquisition disagreements,
   CFO −0.1…+0.3 %, FFT start 5 disagreements.
2. **False alarms**: gate 6·10⁷ noise samples at −15/−30/−45/−55/−65 dBFS: 0; `tailfx 200`:
   10⁹ samples over the same five levels: 0 (budget 5·10⁻⁸ per sample).
3. **Robustness through the ADC** (gate): no acquisition under DC 10 dB, CW +3 dB, ±30 dB AGC
   steps (the `rxfront robust` seeds); spur at the noise level, 4 dB: fixed 390/400, float
   390/400 on the same frames; stream opening on DC: residual DC at the noise level by sample
   128, no acquisition; power onsets and 40/50 dB detections as float (review item 1).
4. **Primitives against references we did not write**: CORDIC vs `f64::atan2` on 20 000 inputs
   (magnitudes 1…2⁴⁰, all quadrants, axes): worst 3.8·10⁻⁴ rad, derived (loose) bound
   2.4·10⁻³; NCO table vs `f64::sin_cos` over 2¹⁶ phases: worst 1.27·10⁻² (bound 1.30·10⁻²).

Mutation check (each restored with `cp` + `touch`):
| Mutation | Fails |
|---|---|
| NCO step sign | frames, robustness, onsets/high SNR |
| coarse CFO sign | frames |
| CORDIC rotation direction | CORDIC, frames, robustness |
| CORDIC normalised to W_c − 2 (old margin) | CORDIC, frames |
| NCO quadrant fold | NCO, frames, robustness |
| common normalising shift in the detector (pre-review) | onsets/high SNR |
| threshold 85/256 | onsets/high SNR |
| threshold 70/256 | false alarms |
| DC accumulator F = 6 | false alarms |
| detector input narrowed to 10 bits | false alarms |
| non-coherent rule at 1.0 | frames, robustness |
| coherence rule off | robustness (±30 dB steps) |
| weight 1/2 | frames (CFO RMS) |
| fine not resolved against coarse | frames |
| sign-only taps | frames, robustness |
| confirmation without the coarse rotation | frames, robustness |
| earliest start instead of latest | frames, robustness |
| keep 1/2 instead of 7/8 | frames, robustness |
| no gear shift in the DC blocker | DC start-up (added for it; first survived) |
| latch lag 0 | frames |
Survivor: weight 48/64 instead of 49/64 — equivalent within the budget by design (+0.3 % var).
(The rows above the review were run before its fixes; the review's rows and the weight rows
after them, on the final model.)

### Open questions
11. **G3 (RTL)**: `hw/rtl/rx_front.sv` against vectors from `rvec` (the fixed model's
    acquisitions and, for the arithmetic blocks, the CORDIC/NCO/correlator outputs). The
    decision-time sums (96 + 88 products, 2·w 64-tap correlations, rotation of 128 + w history
    samples) are multi-cycle in hardware or running accumulators with delay lines — integer
    sums are exact, so both are bit-exact with the model. The detector's exact comparison
    needs 33-bit squares/products (or per-term normalisation, modelled first).
12. The 128-tap complex correlator (12 × 8-bit products) is the largest block; 4-bit taps cost
    6/1200 timing disagreements alone — revisit with an area estimate. Answered 2026-12-31 and
    2027-01-01: 6 bits.

## 2026-11-18 · G3 · R0-08b part 3a: LTF search correlator RTL (open question 12)

The receiver front's RTL is split into blocks, one PR each, all bit-exact with `RxFrontFixed`:
(a) the LTF search correlator (this entry); (b) CORDIC and NCO; (c) DC blocker, detector A
and run counter; (d) the top level: provisional latch, |c|², energy window, search control and
the acquisition decision. The model now exposes the correlator as `ltf_corr` (used by
`RxFrontFixed::push`) and a per-sample trace (`push_traced`: y, z, correlator output) for the
vectors of later blocks.

### Design (`hw/rtl/ltf_corr.sv`)
- One sample per `in_valid`, never stalls; output 5 clocks after the clock edge that takes the
  sample, from the 128th sample after reset on. Window = 128 × 2 × 12-bit flops (all 128 taps
  are read every sample, so a memory would not save the storage).
- Two exact folds (open question 12): T1 = T2 gives u(k) = z(k) + z(k+64); the LTF is real in
  frequency, so the quantised taps are Hermitian, t(64−k) = conj(t(k)), t(0) and t(32) real
  (unit test `ltf_taps_are_hermitian` for T = 2…16; `rvec` refuses non-Hermitian taps). Pairs
  (k, 64−k) then need 4 real products instead of 8: **128 constant 14 × 8-bit multiplications
  instead of 512 general 12 × 8** (plus 128 + 124 adders before them), all exact integer sums.
- Narrowing to K = 20 by `hw/rtl/round_sat.sv` (half to even, saturating), the generic form of
  the model's `narrow`, reused by later blocks.
- Taps come from a generated package, `hw/rtl/gen/rx_front_rom_pkg.sv` (`rvec rx-front-rom`,
  `make -C hw vectors`); `scripts/check.sh` now diffs `hw/rtl/gen` as it does `hw/vectors`.
  Later blocks add the CORDIC and NCO tables to it.

### Evidence
Command: `make -C hw ltf_corr` (Verilator 5.054, `-Wall` clean via `make -C hw lint`).
Vectors `hw/vectors/ltf_corr.txt` (`rvec ltf_corr`): four received frames through
`RxFrontFixed` (its own z and correlator trace: AWGN 25 and 4 dB, TGn D 9 dB, a −3 dBFS frame),
2000 uniformly random full-scale samples, and extremes (z matched to the tap signs at full scale,
its negation, all −2048, alternating corners). The testbench inserts idle cycles (after every
5th and 13th sample) so the window must advance on `in_valid` only.
Result: 9 segments, 7618 samples, 6475 outputs, **0 mismatches**. Stub RTL first: 6475/6475
mismatches.

Mutation check (each restored with `cp` + `touch`):
| Mutation | Mismatches |
|---|---|
| Hermitian fold: sign of the b·(ur_m − ur_k) term | 6371 |
| T1/T2 fold index off by one | 6425 |
| tap index off by one | 6475 |
| tap re/im swapped | 6475 |
| rounding ties up (half-up) | 25 |
| rounding ties down | 34 |
| out_valid one sample early | 6467 |
| window shifts every clock instead of on in_valid | 6458 |

`round_sat` has its own gate (pre-PR review): `make -C hw round_sat` drives every 12-bit input
through eight parameter sets (`hw/tb/round_sat_bank.sv`: SHIFT 1/4/8/11, OUT_W at its bound
IN_W − SHIFT + 1 and below, saturating and not) against `requantize(HalfEven, Saturate)`
(`hw/vectors/round_sat.txt`, `rvec round_sat`): 4096 inputs, 32 768 checks, 0 mismatches.
Mutations: no positive / no negative saturation 3714 mismatches each, ties up 1833, ties down
1829, sticky missing bit 0 1829; an out-of-range OUT_W stops elaboration (`$error`). In
`ltf_corr` itself the saturation branch is unreachable (|c| < 2^26, narrowed < 2^18).

### Open questions
13. **Acquisition decision in RTL (PHY architecture, risk point — independent review and
    founder decision before part d).** `decide()` re-reads the history at the decision sample:
    final coarse sum (96 products), rotation of 128 + w samples, 2·w 64-tap correlations and the
    fine sum (88) — about 1900 complex MACs — and its result feeds back at once (search closed
    or restarted, run counter reset). Either the hardware does it within one sample (≈ 240
    MACs per clock at 8 clocks/sample), or the model gains an explicit decision latency
    (search frozen for L samples, result applied at n + L) and G1/G2 are rerun. The latter is
    the likely choice; measure the Pd/timing effect first.
14. The provisional latch at an event is C(n − 24) + C(n − 72) of the detector's own lag-16
    sum (windows [n−87, n−40] and [n−135, n−88]): a 72-deep delay line of C instead of a second
    accumulator. The CORDIC latency then delays the NCO path: run NCO/correlator/search a fixed
    L samples behind the detector (bit-exact, a delay line on y), part b/d.

## 2026-11-18 · G1/G2 · R0-08b part 3b: explicit decision latency (open question 13)

**Founder decision (2026-11-18):** the model gains an explicit decision latency, fixed once its
effect is measured. **Risk point (PHY architecture):** independent review done (below); founder
approval before merge.

### Change
- `RxConfig::decision_latency` (default `DECISION_LATENCY` = 64, clamped to
  `MAX_DECISION_LATENCY` = 128) applies to the float and the fixed model alike.
  - At the acceptance sample n, `decide()` runs on the history as of n.
  - Its result is applied at n + L (`Pending`, `apply_pending`).
- While a decision is pending:
  - the search keeps a fresh running maximum, which now restarts on every acceptance;
  - the detector keeps counting;
  - a second acceptance waits for the first result.
- An acquisition closes the search and resets the run counter when it is applied.
- **What L ≤ 63 + (GI − B) leaves unchanged (75 samples at 20 MHz, 200 ns back-off):** every
  acquisition except `decided_at`, unless its search opened within L samples after the previous
  acquisition. The next acceptance needs 64 + (GI − B) positions after the restarted maximum, so
  it cannot come before the pending result.
- **What can change:** a search opened in that interval. This needs the detector to keep firing
  after an acquisition, e.g. under a tone near the signal level. The run counter is reset at the
  result rather than at the acceptance, so the search can open at another sample with another
  provisional latch:
  - its `detected_at` differs in ≈ 5 % of such streams;
  - rarely its grid or CFO as well: in the fixed model, 1 or 2 streams in 2000, with the same
    acquisition count.
- **Clock budget:** a decision is ≈ 2000 complex operations at GI − B = 12 and ≈ 2400 at B = 0.
  - The 2000 break down as: final coarse sum 96, 2·(GI − B) 64-tap correlations 1536, fine
    sum 88, energy 128, 140 rotations.
  - The chain is partly serial: coarse sum → angle → rotation → correlations → angle.
  - At an assumed 8 clocks per sample at 20 MHz, 64 samples are 512 clocks: 4 complex
    multipliers leave no slack, 5–6 do. The clock rate is not a decided target yet.
  - At 10 and 5 MHz the budget doubles and quadruples.
- **History:** the `y` ring (`HISTORY` = 512) covers reading until the result is due
  (T1 − 160 … T1 + 223 + 64, 448 samples).
  - The energy ring (81 positions) does not. The w + 1 energies that choose the grid are already
    63 + w old at acceptance, so the hardware must choose the grid, or latch those energies,
    within a few samples of acceptance.
  - Part d must respect this; the `HISTORY` doc comment says so.

### Evidence
- **Float** (`g1_rx_front::decision_latency_only_delays_the_result`):
  - 150 scenes: clean packets at 4 and 10 dB, CW spur at the noise level and +6 dB, an AGC step
    of −20 dB, two packets 0–40 samples apart.
  - At L ∈ {1, 17, 64, 75} the acquisitions equal those at L = 0, with `decided_at` + L.
  - Two packets at 10 dB are both acquired, each from its own detection.
  - 60 scenes of a tone at the signal level with two packets at 20 dB: the first acquisition is
    unchanged, and `detected_at` of later ones moves in fewer than all.
- **Fixed** (`g2_rx_front::fixed_decision_latency_only_delays_the_result`): 80 ADC scenes, bit
  for bit at L ∈ {1, 64, 75}.
- **Measurement** (`rxfront latency 2000`, report `reports/rx_front_latency.txt`):
  - 2000 streams per kind, float and fixed counted separately.
  - Kinds: clean, CW tone, AGC step, two packets, noise only, and tone + two packets
    (20 dB, tone −6…+6 dB relative to the signal).
  - Up to L = 64 the first five kinds show no difference of any sort.
  - L = 79: one CW-tone stream decides 4 samples later.
  - L = 128: one CW-tone stream differs.
  - Tone + two packets at L = 64: `detected_at` differs in 99 / 98 streams (float / fixed) of
    2000. The grid differs in 0 / 1.
- **Equivalence at L = 0, side by side with main** (independent reviewer, harness outside the
  repo): 1500 streams, SNR 0–30 dB, tones, AGC steps, two packets, 1295 acquisitions. No
  difference in the full output, float and fixed.
- **Existing gates at the new default:**
  - The causality and bound test has its bound raised by L.
  - The G2 report does not involve `decided_at`.
  - `hw/vectors` regenerate identically.

### Mutations
| Mutation | Result |
|---|---|
| `decided_at` not moved to the apply sample | caught (2 tests) |
| result applied one sample early | caught |
| search not closed at apply | survives, equivalent on legal streams |
| run counter not reset at apply | survives |
| pending dropped when the search window closes | survives, unreachable |
| running maximum not restarted after acceptance | survives (open question 15) |

- **Search not closed at apply.** The window ends ≈ T1 + 392 samples, before the first detection
  of the shortest legal next packet.
- **Pending dropped when the window closes.** Acceptance comes ≈ 180 positions before the window
  ends.
- **Why the survivors survive.** Each of these mutations changes L = 0 and L > 0 alike, so the
  latency tests cannot see them. They test the pre-existing acquisition semantics.

### Independent review (fresh agent, code only), 2026-11-18
- **HIGH:** "only `decided_at` changes" was false. The run-counter reset moves `detected_at` of a
  search opened after an acquisition under a tone (counterexample at 20 dB with a tone at the
  signal level). Fixed by restating the claim, adding the tone + two-packet scenes to G1 and to
  `rxfront latency`, and measuring it (above).
- **MEDIUM:** the energy ring does not last the latency → documented (History, above).
- **LOW–MEDIUM:** the MAC budget was undercounted (≈ 1700) → restated as ≈ 2000–2400 with the
  clock assumption.
- **LOW:** the latency was unbounded → `MAX_DECISION_LATENCY` = 128, and the sweep stops at 128.
- **Minor:**
  - The tool counts float and fixed separately, with full keys and a signed extra delay.
  - The `push` and `RxFront` docs now describe the latency.
- **Confirmed:** L = 0 is bit-identical to main, and the fixed model is the exact counterpart.

### Open questions
13. *Resolved, pending founder approval:* a decision latency of 64 samples, with the caveat
    above for searches opened within L after an acquisition.
15. *Resolved 2026-11-18:* the restart of the running maximum now has a gate (entry below).
16. The number of multipliers and the clock rate for `decide()` in part d: 5–6 complex
    multipliers at 160 MHz, or a faster clock.

## 2026-11-18 · G1/G2 · R0-08b: gate for the restart after a failed candidate (open question 15)

**Scene.** The setup is meant to produce a candidate that fails confirmation, followed by a
weaker true T1 that comes after the acceptance point:
- An STF fragment 10 dB above the packet opens a search.
- A 120-sample noise burst at +10 dB then makes the running maximum, which fails confirmation.
- 20–60 samples of silence follow, then the real packet: 15 dB SNR, 50 kHz CFO.

**Gates:**
- `g1_rx_front::a_failed_candidate_does_not_block_a_weaker_packet_after_it`: float model,
  40 scenes, ≥ 38 must be acquired with the grid within ±1 sample.
- `g2_rx_front::fixed_failed_candidate_does_not_block_a_weaker_packet_after_it`: fixed model,
  packet at −25 dBFS so the burst stays inside the ADC range.
- Both pass: 40/40 at commit base `67a2932`.

**Mutation.** Removing the running maximum's restart after acceptance makes the failing burst
stay the maximum, and 0/40 packets are acquired, in the float model and in the fixed model.

**Still open:** a true T1 that is weaker than a failing candidate and lies within the 63 + w
positions after it is still lost. This is unchanged from the streaming design (journal,
R0-08b) and is not a gate.

## 2026-11-18 · G3 · R0-08b part 3c: CORDIC and NCO RTL

**Blocks**
- **`hw/rtl/cordic.sv`** is the vectoring CORDIC (golden `cordic_angle`).
  - Input: 34 bits signed, the provisional latch's lag-16 sum (|·| < 2^33 at D = 13). The same
    block serves the final coarse and fine CFO.
  - Datapath, as in the model:
    - block normalisation to T = W_c − 3 = 15 magnitude bits (leading-one detect on
      |re| | |im|, arithmetic shift right or left);
    - half turn when x < 0;
    - 16 micro-rotations in 18-bit registers, angle wrapping at 16 bits;
    - an explicit zero input gives 0.
  - Fully pipelined, one stage per step: out_valid is seen 17 clock edges after the edge that
    takes the input, as gated by the testbench. An iterative (folded) version is a part-d area
    option.
- **`hw/rtl/nco.sv`** is the phase accumulator plus mixer (golden `nco_mix`, new public function
  that `RxFrontFixed` now calls, so the receiver and the vectors share one implementation).
  - 22-bit phase, advanced on `in_valid` by the sample's step.
  - Quarter-wave table of 128 × (cos, sin) at 11 bits, folded by quadrant.
  - Exact complex product of 24 bits, then `round_sat` to 12 bits (drop 11, half to even,
    saturate).
  - Latency 3 clock edges, gated.
- **Shared support:**
  - `rx_front_rom_pkg` gains the formats and the `cordic_atan`, `nco_cos`, `nco_sin` ROMs
    (generated, `rvec rx-front-rom`).
  - `hw/lint.vlt` waives UNUSEDPARAM for the generated package only.
  - `SampleTrace` gains the NCO `phase` and `step` per sample (behaviour-preserving; the
    G1/G2 gates are unchanged).

**Vectors** (`rvec cordic`, `rvec nco`)
- **cordic:**
  - edges in all pairwise combinations: 0, ±1, ±2, 3, 2^33 − 1, −2^33 and their
    neighbours, ±2^14, 2^15 − 1, −2^15;
  - 6000 random inputs, re and im at independent magnitudes from 1 to 34 bits.
- **nco:**
  - the receiver's own y and step traces of four frames (AWGN 25/4 dB, TGn D 9 dB,
    −3 dBFS); the generator checks that the traced phase is the accumulation of the steps;
  - 3000 random full-scale samples with random 22-bit steps;
  - a table sweep over two turns, one address per sample, y at the extremes;
  - the most negative y at quadrant steps.

**Evidence**
- `make -C hw cordic`: 6196 cases, 0 mismatches.
  - Idle cycles between inputs.
  - Every output must arrive exactly 17 edges after its input.
  - Five inputs are in flight at a mid-file reset, and none may come out.
- `make -C hw nco`: 7 segments, 8554 samples, 0 mismatches.
  - Idle cycles with garbage on `in_step`.
  - Latency exactly 3 edges.
  - Three junk samples are in flight at each segment's reset, and none may come out.
- Stub RTL fails both: 6126 and 7685 mismatches.

**Mutations, CORDIC**
| Mutation | Mismatches |
|---|---|
| `y > 0` becomes `y ≥ 0` | 713 |
| no half turn | 713 |
| logical shift in the x update, y ≤ 0 branch | 6109 |
| normalise to 14 bits | 1262 |
| zero not special | 62 |
| right shift one too far | 3129 |

Two further CORDIC mutations, for the timing checks:

| Mutation | Mismatches |
|---|---|
| valid pipeline not cleared by reset | 5877 |
| out_valid one stage early | 11856 |

The same logical-shift mutation in the `y > 0` branch is equivalent: y is positive there.

**Mutations, NCO**
| Mutation | Mismatches |
|---|---|
| quadrants 1 and 3 swapped | 1698 |
| phase moves every clock | 6487 |
| one bit too few dropped | 8545 |
| table address bit 0 flipped | 8545 |
| conjugate rotation | 8430 |
| valid not cleared by reset | 700 |

"NCO out_valid one stage early" leaves a bit unused and is stopped by lint (-Wall), so it never
builds.

**Note on the method.** The first run of the "normalise to 14 bits" mutation reported 0
mismatches. A rerun gave 1262, and the model confirms that 14 and 15 bits differ in 21 % of
random inputs. The first run reused a stale Verilator build after the previous restore (the
mtime gotcha in CLAUDE.md). Survivors are therefore re-run before they are trusted.

**Pre-PR review (fresh agent, code only), 2026-11-18:** nothing significant.
- The reviewer's own stress run reached 0 mismatches:
  - cordic: 2.4 M cases, including every input in [−300, 300]² and every ±2^b ± 1 pair;
  - nco: 3.0 M samples, including all 512 table addresses × 36 extreme y.
- Fixed after the review:
  - independent re/im magnitudes in the vectors;
  - the latency and reset-flush checks above (the module headers had the latency one too
    high);
  - the confirmation path now also calls `nco_mix_with`, so the receiver has one mixer;
  - explicit sign-extended operands in the NCO products, so they do not depend on a tool's
    cast semantics;
  - the |sh| ≤ 2^T comment.
- Noted, not changed: `CORDIC_IN_BITS` = 34 is set in `rvec`, not derived from `det_bits`.

**Not yet:** a Vivado OOC timing run. The NCO's 13 × 11 products and the CORDIC's 18-bit adders
are each registered, so they are not expected to be critical; it will be run with the top level.

## 2026-11-18 · G3 · R0-08b part 3d: DC blocker and detector A RTL; corrected mutation records

**Blocks**
- **`hw/rtl/dc_block.sv`** is the causal DC blocker (golden `DcFixed`).
  - Accumulator M = m·2^10 in 24 bits; e = x·2^F − M; M += e >>> k.
  - k = min(⌊log2(n + 1)⌋, 7), from a sample counter that stops once k = 7.
  - y = e·2^−F through `round_sat` to 13 bits. Saturation is unreachable: |e|·2^−F < 4095.5.
  - y is registered at the edge that takes x (latency 0 in the testbench's count).
- **`hw/rtl/det_a.sv`** is detector A with its run counter (golden `DetFixed` and the counter of
  the new public `detector_trace_fixed`, which `detections_fixed` now uses).
  - A 64-deep history and exact running sums: C 32 bits, P1 and P2 31 bits.
  - The comparison 2^16·|C|² ≥ 21668·P1·P2 is done in 80 bits, with no normalisation.
  - The model's add (n ≥ 16), subtract (n ≥ 64) and full-window (n ≥ 63) rules are
    reproduced by a saturating sample counter, so the history needs no reset.
  - Run counter to 4, with a `clear` input for the top level's acquisition.
  - 4 pipeline stages; fire/event come 4 edges after the sample's x edge.
- `hw/tb/det_chain.sv` wires the two as the top level will.

**Vectors** (`rvec det`): x, y, fire and event per sample.
- Four received frames.
- Noise alone at −30 dBFS: no events.
- A CW tone at the noise level and at +10 dB.
- A −20 dB AGC step before a frame.
- A DC offset of (+1500, −1200) under a frame.
- 2000 full-scale random samples.
- Full-scale steps.
- Totals: 18 943 samples, 5302 fires, 1306 events.

**Evidence**
- `make -C hw det`: 0 mismatches in y, fire and event.
- Exact latencies: y 0, fire/event 4.
- Junk samples in flight at each reset never come out.
- Idle cycles carry garbage inputs.
- The stub fails with 67 024 mismatches.

**Mutations, `det`** (each built from scratch)
| Mutation | Mismatches |
|---|---|
| no start-up gear | 6686 |
| logical shift in the M update | 32 071 |
| sample counter wraps | 16 563 |
| y off by one LSB of e | 23 |
| subtract one sample early | 4226 |
| add one sample early | 5094 |
| threshold halved | 3294 |
| no P > 0 check | 103 |
| run length 3 | 1315 |
| conjugate on the wrong factor | 9930 |
| first window one sample late | 1469 |

- "P2 subtracts the wrong term" is stopped by lint, because a term becomes unused.
- `clear` is driven 0 here, so its gate is the top level's.

**Correction to parts 3a and 3c: stale builds.** Two mutations in a row reported the same count
(713/713 and 8545/8545 in 3c, 6475/6475 in 3a). Verilator's incremental build had reused the
model of the previous mutation after the file was restored, so a result could belong to the
previous mutation. Rerun with clean builds:
- **3c, CORDIC:**

  | Mutation | Mismatches |
  |---|---|
  | `y ≥ 0` | 554 |
  | no half turn | 2208 |
  | logical shift, y ≤ 0 branch | 6170 |
  | normalise to 14 bits | 1321 |
  | right shift one too far | 2397 |
  | zero not special | 4 |
  | valid not cleared | 5877 |
  | out_valid early | 11 856 |

- **3c, NCO:**

  | Mutation | Mismatches |
  |---|---|
  | one bit too few dropped | 8545 |
  | table address bit 0 | 5900 |
  | quadrants 1/3 | 1698 |
  | phase every clock | 6487 |
  | conjugate | 8430 |
  | valid not cleared | 700 |

- **3a, `ltf_corr`:** tap index (pair 31 uses tap 1) 6458; re/im swap 6418.

Every mutation is still caught; the counts in the 3a and 3c tables above are superseded.

**Pre-PR review (fresh agent, code only), 2026-11-18:** nothing blocking.
- Its stress harness ran ≈ 4.9 M samples with 0 mismatches. The streams covered:
  - a 300 k-sample segment;
  - cuts at n = 15, 16, 62, 63 and 64;
  - P1 and P2 returning to 0 after being positive;
  - the largest DC step;
  - period-16 full-scale patterns.
- The harness bites: with no P > 0 check it gives 15 132 mismatches, and with CMP_W = 72
  135 941.
- `clear` aligned to stage 4 matched the model's reset at `apply_pending` (0 mismatches), and
  misaligned versions failed. The header now states this contract; its gate is the top level's.
- Fixed after the review:
  - the counter width is derived from the parameters;
  - the stage-3 multiplies use natural widths;
  - idle garbage is on both inputs.
- Open:
  - the `g_narrow` path (DET_BITS < Y_BITS) has no G3 evidence while D = Y_BITS;
  - the top bits of C, P and M are unreachable through the DC blocker (by analysis), so a
    mutation that shrinks them by one bit is not caught.
`hw/Makefile` now builds every gate from scratch, so the hazard is gone for gates and mutation
runs alike.

## 2026-11-19 · G3 · R0-08b part d, step 1: provisional latch and the delayed NCO path

**Blocks**
- **`hw/rtl/rx_latch.sv`** (golden: `RxFrontFixed::push` steps 1–2, `SampleTrace.step`).
  - The latch sum is C(n − 24) + C(n − 72) from a 73-deep delay line of `det_a`'s C
    (`ram_1w2r`, 2 × 32 bits; written with C(n) and read at n − 24 and n − 72 in the same
    cycle, never the written address). ADR 0006 said "72-deep"; reading n − 72 while writing n
    needs 73.
  - Events before sample 135 do not latch (a saturating sample counter, the model's
    `checked_sub`).
  - CORDIC, then the step: angle·2^(P−A−S). The model's rounding in `per_sample` is a no-op at
    P − A ≥ S (an elaboration check), so the RTL has no rounding adder; the "no rounding"
    mutation was equivalent, which is how this was found.
  - The NCO path runs `D_SAMPLES` behind: sample k leaves when sample k + D enters, with the
    step in effect at k. Latch results carry the tag of their sample and wait in a small FIFO,
    so the output does not depend on when the CORDIC answers, only on the contract: the
    result is back within D samples. Measured: 23 clocks from the sample's x edge, so
    D·R ≥ 23: D = 3 at R = 8, 4 at R = 6, 5 at R = 5. These are ADR 0006's examples, but its
    formula "⌈23/R⌉ + 1" has one sample more than they do; the examples are right, and the
    margin is 1–2 clocks, not a sample. A register added on the CORDIC path (step 3's
    arbiter) makes D = 4 at R = 8.
  - A simulation check (`CHECK_TIMING`) stops the run when the contract is broken. Hardware
    has no guard: a late result is applied late, and one later than its sample blocks the
    following latches for up to 256 samples (the module header says so).
- **`det_a`** now exports C of the sample in stage 2 (`c_valid`, `c_re`, `c_im`).
- `hw/tb/latch_chain.sv` wires dc_block → det_a → rx_latch → nco as the top level will. `clear`
  comes from the vectors (the sample an acquisition is applied at) until the decision engine
  exists, delayed to det_a's stage 4.
- Model: `SampleTrace.event` added (trace only). The ROM package gains `LATCH_LAG` and
  `COARSE_LEN`.

**Vectors** (`rvec latch`): x, acq, event, step and z per sample from `push_traced`; 11 segments,
14 787 samples, 1794 events (75 before the latch start), 1641 step changes, 7 acquisitions.
- The four frames of `det`.
- A tone 10 dB over the noise from sample 0.
- Clean tones with an event exactly at sample 135 (the first that latches) and at 134.
- Two frames under a weak tone.
- A frame under a tone 3 dB above it: the acquisition falls inside a run of fires, so the
  counter reset moves later events. `rvec` refuses to write the file unless it does.
- Full-scale random samples and full-scale steps.

**Evidence** (`make -C hw latch`: three builds, four runs; branch commit 3e17fc9 and its review
fixes, squashed into the PR of this entry)
| Build | Run | Mismatches (event, step, z) |
|---|---|---|
| D = 3 | R = 8 | 0 |
| D = 3 | R = 16 | 0 |
| D = 4 | R = 6 | 0 |
| D = 5 | R = 5 | 0 |

- Samples come every R clocks plus an idle clock after every 5th and two after every 13th; idle
  inputs carry garbage (including `in_clear` = 1).
- Exact latencies: event 4 edges after its sample; step 1 and z 5 edges after sample k + D.
- Before each segment: a one-clock reset with a latch in flight (the segment up to its first
  latching event, then 8 clocks: the CORDIC is mid-way and the FIFO holds the entry). 10 such
  resets per run. Nothing may reach the run that follows.
- Three junk samples in the detector's pipeline at each segment's end reset: nothing comes out.
- Registers without a reset and the delay line start from random values
  (`+verilator+rand+reset+2`).
- D = 3 at R = 6 (contract broken) stops with the `CHECK_TIMING` error.
- The first run failed as expected for a wrong assumption of mine: z latency is 5, not 4.

**Mutations** (each built from scratch, three builds each; the counts were equal across builds)
| Mutation | Mismatches |
|---|---|
| old window read at n − 73 | 16 185 |
| lag window read at n − 25 | 16 556 |
| no start gate | 6979 |
| start gate one sample early | 6146 |
| start gate one sample late | 268 |
| one window only | 19 999 |
| im of the old window replaced by its re | 20 389 |
| step shifted one bit too far | 20 018 |
| step one sample late | 11 013 |
| step one sample early | stopped by `CHECK_TIMING` |
| NCO path delay D − 1 | 14 531 |
| result written at the issue pointer | 19 694 |
| step register not updated | 18 344 |
| `clear` one stage early | 111 |
| `clear` never | 111 |
| C tapped one stage late | 16 825 |
| CORDIC valid chain not reset | 18 711 |
| FIFO pointers not reset | stopped by `CHECK_TIMING` ("a latch result was skipped") |
| step register not reset | 19 075 |
| emission tag not reset | stopped by `CHECK_TIMING` |

Three mutations survived the first vector set and each led to a change:
- "start gate one sample late": no event fell on sample 135. Added the two clean-tone segments.
- "`clear` early" and "`clear` never": no acquisition fell inside a run of fires. Added the
  strong-tone segment. This is the gate of the `clear` contract left open in part 3d.
- "no rounding in `per_sample`": equivalent; the adder was removed.

**Pre-PR review (fresh agent, code only), 2026-11-19:** no RTL bug.
- Its stress harness: 3 × 40 segments of ≈ 42 000 samples from `push_traced` (tones at the ±π
  angle edge and at zero CFO, hops, bursts, DC), random idle gaps, resets after random prefixes;
  D/R from 3/8 to 30/1, including back-to-back samples. 0 mismatches. D = 22 at R = 1 and
  D = 3 at R = 7 trip the check, D = 23 at R = 1 passes: the bound is exactly D·R ≥ 23.
- Fixed after the review:
  - a reset with a latch in flight was not exercised (the old run drained 40 clocks first):
    "CORDIC valid chain not reset" passed. The in-flight reset above was added; the four reset
    mutations in the table are its evidence;
  - the contract in the module header (the formula, the zero margin, the silent failure in
    hardware);
  - random initial values in the gate's runs.
- Noted, not changed: the resets of the delay line's write address and of the read-valid flag
  are redundant (removing either changes nothing: the start gate covers stale contents). They
  stay, for a defined state after reset.
- Not covered by the gate: R < 5, and jitter that removes clocks (the pattern only adds them).
  The reviewer's harness covered both.

**Open**
- The CORDIC is inside `rx_latch`. Sharing it with the decision engine (ADR 0006, latch
  priority) moves it out; that is step 3's change and step 3's gate.
- With events at least `DET_RUN` = 4 samples apart, the FIFO holds two results only at D = 5;
  D ≤ 4 never has more than one.
## 2026-11-19 · measurements · the phase review's findings rerun (AGC transient, band-limited noise, input level)

An independent review of everything through R0-08b (`docs/reviews/2026-11-19-r0-phase-review.md`)
made three claims about the receiver front that can be measured. Each was rerun with a committed
tool, and the reruns were reviewed by a second fresh reviewer (its corrections are in the text).
No model behaviour changed; the decisions are in ADR 0007 (proposed, in its own pull request).

**New in the model:** `channel::agc_transient` (gain, phase and DC per state while the gain
control settles; the ADC clips). Test: `g1_channel_impairments::agc_transient_states`, against
its definition and against `gain_step` and `add_tone`, which it generalises (`channel.md`).

**1. AGC transient** — `rxfront agc 500`, `reports/rx_front_agc.txt` (this run is kept as
`rx_front_agc_combined.txt` since R0-08d). Fixed receiver, 20 dB SNR.
The phase jumps in these cases are assumed (±10°, ±30°, ±90° per gain change); no capture of a
real AGC is behind them yet. The cases separate the causes.

One event at STF sample 48, inside the coarse window (STF samples 32…144):

| Case | Combined | Coarse | Fine |
|---|---|---|---|
| no gain change | 422 Hz | 866 Hz | 477 Hz |
| −6 dB step, no clipping, no jump | 444 Hz | 1.2 kHz | 461 Hz |
| −20 dB step, no clipping, no jump | 923 Hz | 3.5 kHz | 520 Hz |
| −20 dB step, the start clipped (+5 dBFS), no jump | 3.2 kHz | 13.4 kHz | 448 Hz |
| no gain change, phase jump ±10° | 928 Hz | 3.5 kHz | 457 Hz |
| no gain change, phase jump ±30° | 2.3 kHz | 9.8 kHz | 454 Hz |
| no gain change, phase jump ±90° | 6.1 kHz | 25.9 kHz | 467 Hz |

- What damages the coarse estimate is the clipped stretch and the phase jump. A gain step
  alone costs little (−6 dB: nothing measurable; −20 dB: 2×).
- The damage reaches the output through the 0.771/0.229 combination, about a quarter of it.
- A step at sample 16 or 32 costs nothing measurable (407 and 458 Hz against 422): the coarse
  window starts at 32, as designed.
- The fine estimate is untouched by anything before the long training field, and damaged in
  the same way by anything inside it: a −2 dB trim with a ±30° jump at sample 176, 208 or 272
  gives 2.4, 8.3 and 7.0 kHz fine and leaves the coarse estimate at 0.8 kHz. Handing on the
  fine estimate alone moves the deadline for the AGC from STF sample 32 to the end of the STF;
  it does not remove it.
- Timing: a −20 dB step at sample 144 (the last STF period) puts 214 of 500 frames one whole
  training symbol off (±64 samples); at 176, 419 of 500. The timing search has no protection
  against a gain step near the LTF. A −2 dB trim anywhere leaves the timing exact.
- With a clipped −20 dB step and ±90° jumps, 316 of 500 frames are acquired and 39 of those
  are 64 samples off: the confirmation rotates the LTF by the damaged coarse estimate. The
  coarse RMS of that row is over the survivors only.
- "Slips" are 0 in every row, but a damaged coarse estimate fails the confirmation before it
  can resolve the fine ambiguity wrongly, so this says little.
- The existing gate `gain_step_robustness` steps at sample 24, before the coarse window, with
  no clipping and no phase jump: it could not see any of this.

**2. Band-limited noise** — `rxfront tailbw 2000`, `reports/rx_front_tailbw.txt`. Fixed
receiver, 2·10⁹ samples per passband (10 threads), noise at −30 dBFS behind a 65-tap low-pass
filter. An excursion is a group of events less than 1000 samples apart.

| Noise passband | Detector events | Excursions | Per sample | Acquisitions |
|---|---|---|---|---|
| white | 0 | 0 | — | 0 |
| ±9.0 MHz | 12 | 8 | 6.0·10⁻⁹ | 0 |
| ±8.3 MHz (the occupied band) | 28 | 18 | 1.4·10⁻⁸ | 0 |
| ±7.5 MHz (cuts into the signal) | 129 | 85 | 6.5·10⁻⁸ | 0 |
| ±6.0 MHz (cuts into the signal) | 3248 | 2085 | 1.6·10⁻⁶ | 0 |

- The budget is 5·10⁻⁸ events per sample. Behind a filter that keeps the signal's own
  subcarriers the detector stays under it by a factor of 3.5 to 8, not the fifty of white
  noise. The two narrower filters are not usable channel filters and show the trend.
- No acquisition in 10¹⁰ samples (about 2200 searches opened).
- So "0 false alarms in 10⁹" (part 2, G2) is a white-noise statement about detector events.
  With a channel filter the rate depends on the filter, and the search duty cycle with it.
  R0-08c measures with this, and with an adjacent-channel STF, which is not tested yet.

**3. Input level** — `rxfront level 400`, `reports/rx_front_level.txt`. Float and fixed on the
same ADC samples.
- −3 to −15 dBFS: fixed CFO RMS equal to float within 0.5 % at 4, 10 and 25 dB SNR.
- −30 dBFS: +1 %, 0 %, +6 %. −45 dBFS: +2 %, +3 %, +62 %. −55 dBFS: +17 %, +33 %, 2.6×.
  −60 dBFS: up to 5.4×.
- Acquisition and timing: 400 of 400 in every cell.
- The G2 claim "CFO ≤ +0.5 %" was measured at −15 dBFS and holds from −3 to −15 dBFS. The
  loss at low levels is largest at high SNR, where the quantisation is the only noise.
- This is the CFO estimate only. A packet at −3 dBFS RMS clips its peaks, which the data
  symbols will not tolerate: the AGC's target window comes from R0-09's measurements, with
  this as its lower edge.

**4. Timing probe** — Vivado 2024.2, out of context, xck26-sfvc784-2LV-c (KV260), one clock at
6.25 ns (160 MHz), synthesis to routing with default settings, sources at 464d270. Script:
`tools/syn/ooc_probe.tcl`; report excerpts: `reports/rx_front_timing_ooc.txt`. Run by hand on
the build server; no gate reruns it.

| Block | WNS | LUTs | Registers | DSPs |
|---|---|---|---|---|
| `dc_block` | +3.41 ns | 189 | 83 | 0 |
| `nco` | +2.58 ns | 96 | 52 | 4 |
| `cordic` | +3.72 ns | 1212 | 779 | 0 |
| `rx_latch` (with its CORDIC and delay line) | +0.84 ns | 1758 | 1111 | 0 |
| `det_a` | −0.64 ns (53 endpoints) | 642 | 300 | 30 |
| `ltf_corr` | −1.89 ns (729 endpoints) | 1932 | 3320 | 124 |

- `det_a` fails in stage 3, as the review predicted: P1·P2 into the 15-bit constant multiply,
  6.85 ns through three DSP stages and ten carry blocks. One more register there closes it and
  moves fire/event from 4 to 5 edges; `rx_latch` and the `clear` alignment take their
  latencies from that. Not done here: R0-08c retunes this block, and the compare is a
  candidate for a narrower form in the model first (ADR 0007).
- `ltf_corr` is the known −1.9 ns (part 3a): its adder tree is not pipelined.
- `rx_latch`'s worst path is the latch sum into the CORDIC's normalisation (14 levels).
- The 73 × 64-bit delay line maps to distributed RAM (33 LUTs), no block RAM. The NCO's
  quarter-wave table became a block RAM (a ROM in logic for the ASIC).
- This is the first timing evidence for these blocks; "not expected to be critical" in part 3c
  holds for the CORDIC and the NCO.

**Open questions**
17. Which CFO the acquisition hands on (ADR 0007, decision 1).
18. What a real AGC does to the phase and for how long it clips (AD9361 fast attack first,
    from R1 captures). Every conclusion of item 1 scales with it.
20. The timing search under a gain step in the last STF period or in the LTF (whole-symbol
    errors).
19. The hand-off of samples to the rest of the receiver and the latency budget to SIGNAL and
    to the ACK (ADR 0007, decision 2).

## 2026-11-19 · note · the same blocks on the open ASIC flow

`docs/gates/silicon_probe.md` has the receiver-front blocks through OpenROAD-flow-scripts on
IHP SG13G2 at the same 6.25 ns: `det_a` fails there too (−3.2 ns), `ltf_corr` passes at the
global-route estimate, and the blocks together are about 3 mm² of cells. The simulation
checks of `rx_latch` and `ram_1w1r` moved inside `` `ifndef SYNTHESIS `` because the open
flow's front end rejects procedural `$error`; the `latch` and `ram` gates are unchanged.

## 2026-11-19 · G1/G2 · R0-08d(1): the acquisition hands on the fine CFO estimate (ADR 0007)

ADR 0007, decision 1, accepted by the founder on 2026-11-19. Both models change; no RTL and no
vector does (`make -C hw vectors` leaves `hw/vectors/` untouched: no vector carries the CFO
that is handed on).

- **Float** (`rx_front.rs`): `cfo_hz = fine + coarse_weight·(coarse − fine)`, with
  `RxConfig::coarse_weight` 0 by default. `FINE_WEIGHT` stays as the AWGN optimum:
  `coarse_weight = 1 − FINE_WEIGHT` is the rule used until today (the same value up to
  float rounding: the expression is reordered).
- **Fixed** (`rx_front_fixed.rs`): `cfo = coarse + round((64 − w)·d/64)`, `w =
  FixedRxConfig::coarse_weight_64`, 0 by default: `fine` exactly, so the decision engine
  needs no multiplier for it. `w = 15` is the old 49/64 rule bit for bit. `is_valid` refuses
  a weight outside 0…64.
- The two models carry the weight separately (`RxConfig::coarse_weight` is ignored by the
  fixed model, which reads `FixedRxConfig::coarse_weight_64`): a paired run with a
  non-default weight must set both, and 15/64 is not 1 − 0.771 exactly, as before.
- The coarse estimate still resolves the fine one's ambiguity and still rotates the LTF for
  the confirmation: what ADR 0007 lists as not solved stays not solved.

**Gates (written first, seen failing against the old default)**
| Gate | What it holds |
|---|---|
| `g1_rx_front::the_acquisition_hands_on_the_fine_estimate` | default output = fine estimate; a set weight gives `fine + w·(coarse − fine)`; with a 30° carrier jump at STF sample 48 (20 dB, 300 frames) the output's RMS error is 428 Hz, the lag-64 theory 454 Hz (gate ±15 %), where the AWGN weight gives 3947 Hz (gate: more than 4×) |
| `g1_rx_front::acquires_timing_and_cfo_in_awgn` | the default against the fine estimate's own variance theory at 20, 10 and 5 MHz, 10 and 20 dB: RMS/theory 1.01 to 1.03 (gate ±8 %); the AWGN weight on the same frames still against the combined theory |
| `g2_rx_front::fixed_acquisition_hands_on_the_fine_estimate` | fixed default `cfo_phase == fine_phase` on 200 frames; `w = 15` equals the old rule exactly; weights −1 and 65 are invalid |

**Mutations** (each fails the gates named; sources restored with `cp` + `touch`)
| Mutation | Fails |
|---|---|
| float hands on the old combination | hands-on gate, AWGN theory gate |
| float: sign of the weight | hands-on gate, AWGN theory gate |
| float hands on the coarse estimate | those two, `sample_clock_offset_does_not_disturb_acquisition`, `gain_step_robustness` |
| fixed: old rule (49/64) regardless of the weight | fixed hands-on gate |
| fixed: no rounding | fixed hands-on gate |
| fixed: weight ignored (always 64/64) | fixed hands-on gate |
| fixed: weight not validated | survived at first; the gate now asserts `is_valid` and fails |

**Reruns** (`docs/gates/reports/`, replaced: `rx_front_agc.txt`, `rx_front_level.txt`, the
`g2` and `g2joint` parts of `rx_front_g2.txt`; `rxfront latency 2000` is identical line for
line and was left; `tailfx` is the detector alone)
- **G2 holds.** Chosen widths: FFT start differs in 0 of 1200 frames, fixed against float CFO
  RMS +0.0 to +0.2 % per case (was +0.2 to +0.4 %); joint run 5 of 11 983, CFO within 0.05 %.
  The one-at-a-time sweep gives the same PASS/FAIL verdict in every row but one: W_c = 12
  now passes (CFO +8.8 % at 25 dB against the +10 % budget, was +23.4 %; W_c = 13 still
  fails on timing). The coarse angle no longer reaches the output, so its width matters
  less there. The chosen widths are not changed on this: W_c is 18, and "they can only
  shrink" is a question for G2 restated as PER loss (ADR 0007, order of work).
- **What it buys** (`rxfront agc`, 20 dB, 500 frames per case, the phase jumps assumed): with
  a gain change inside the STF the output's error is 430 to 540 Hz in every row where the
  timing is right; it was 380 Hz to 8.5 kHz (13.5 kHz in the ±90° row, where the timing is
  exact in 277 of 500 frames). A −20 dB clipped step at sample 48 with ±30°: 8133 Hz →
  478 Hz. The gain is confined to events inside the coarse window (samples 32 to 144); in
  the seven rows where the old output was already 380 to 458 Hz (a step before sample 32, a
  −6 dB step, a trim without a jump or at sample 144) the new one is 4 to 16 % worse, the
  AWGN cost below. The old run is kept as `rx_front_agc_combined.txt`; the report's first
  error column is now called "output".
- **What it costs.** With a still front end: 477 Hz instead of 422 Hz at 20 dB (+13 %; in
  the G1 run 465 against 454 Hz of theory at 20 MHz). Over SNR (`rxfront level`, float,
  −15 dBFS, against the run before): +6 % at 4 dB (3110 against 2925 Hz), +14 % at 10 dB
  (1420 against 1249 Hz), +16 % at 25 dB (250 against 215 Hz; the high-SNR limit of the
  theory is +13.9 %). And a jump inside the LTF now reaches the output whole instead of
  0.77 of it: a −2 dB trim with ±30° at sample 176, 2402 Hz (was 1853); at 208, 8311 Hz
  (was 6360); at 272, 6978 Hz (was 5345). The requirement on the AGC is the one ADR 0007 states: still from the end
  of the STF.
- **Level** (`rxfront level`): the fixed model's CFO error against float is within 1 % from
  −3 to −15 dBFS at every SNR and +7 % at −30 dBFS at 25 dB (was +6 %); the picture below
  −45 dBFS is as before (quantisation of the estimate's input).
- Not rerun: `rx_ofdm_per.txt` and the soft-format reports of R0-09 (their frames start the
  timing tracker from the CFO; the estimate they see is 6 to 16 % noisier in AWGN, most at the high SNR of
  the fast modes). They are
  rerun with R0-09 G2, which changes the receiver they measure anyway.

**Evidence:** `cargo test -p radio-phy --test g1_rx_front --test g2_rx_front` — 24 + 10 pass;
`scripts/check.sh` green; this entry's pull request.

**Pre-PR review (fresh agent, the diff only), 2026-11-19:** no defect in either model (the
fixed rule checked for every sign of the residual and for overflow; `w = 15` is the old
expression literally). Corrected after it, all in this entry or in labels: the "was" range
of the AGC rows (it had been stated as 0.8 to 13.5 kHz, ignoring seven rows that were
already below 460 Hz and are now slightly worse), the AWGN cost given per SNR instead of
one point, the report column still called "combined", the old report kept for ADR 0007's
figures, the two separate weight parameters stated. Not verified by the reviewer: the
mutation table and `scripts/check.sh` (both run here).

## 2026-11-19 · G1 + measurements · R0-07e, second half: the DC blocker at a gain change

**Question** (ADR 0007's backlog item, open question 5 above, the phase review's finding 8):
should the DC blocker be told about a gain change, and what does a DC offset that changes
with the gain cost a packet? Until now nothing measured it: `rxper` hands the decoder the
samples before the blocker, and no scene carried a DC offset into the data symbols.

**New in the float model:** three controls on `rx_front::DcBlocker`, candidates for ADR 0008.
The fixed-point blocker and `hw/rtl/dc_block.sv` are unchanged (no vector changes).
- `hold(on)`: the estimate and the gear do not move; y = x − m still.
- `rescale(gain_db)`: the estimate times 10^(g/20); acts while held too.
- `restart(k)`: the gear restarted from the present estimate at 2^(−k); a hold stays.

**Gate:** `cargo test -p radio-phy --test g1_rx_front dc_blocker` — 6 pass (4 new; the
first three were seen failing before the controls existed: they did not compile). The
reference is the definition worked by hand on inputs of a few samples: a consistency gate
of the model, not an outside reference. **Mutations** (10, each fails its test): the gear
advancing while held; the hold ignored; the rescale as a power ratio; its guard against a
step that is not a number removed; the restart one sample on; its cap removed; the estimate
cleared by it; and after the review a step of −∞ zeroing the estimate (the guard had let
it through), the rescale ignored while held, the restart releasing the hold.

**Measurement:** `rxfront agcdc 2000` → `reports/rx_front_agcdc.txt`. Packets of 1000
random octets through `FastAttackAgc` (power over 16 samples, the lock left on a large
overload), a DC offset per gain state from `channel::GainDc` (`channel.md`) which the gain
control's detectors see with the signal (`run_dc`), a phase jump within ±30° per gain
change (assumed), a 12-bit ADC, the **float** receiver (`RxFront` and `rx_ofdm` with its
defaults). Noise at −30 dBFS at the largest gain. Without an offset the packet settles at
−10 dBFS at every SNR; at 25 dB that is one change of −5 dB at the lock, on average 74
samples into the STF (the reviewer's count on the first run), from 30 dB up several steps.
The gain is held from the first lock inside the packet (see the last finding).
Frames lost of 2000, 54 Mb/s, the four SNRs (25 / 30 / 40 / 60 dB):

| DC offset | no blocker | blocker as it is | hold | rescale | restart at 2⁻⁴ | frozen after acquisition |
|---|---|---|---|---|---|---|
| none | 0 / 0 / 0 / 0 | 8 / 1 / 2 / 0 | 8 / 0 / 2 / 2 | 8 / 1 / 1 / 1 | 13 / 1 / 2 / 1 | 35 / 15 / 9 / 13 |
| per index, −40 dBFS | 0 / 0 / 0 / 0 | 5 / 0 / 1 / 1 | 5 / 2 / 0 / 1 | 5 / 1 / 0 / 2 | 13 / 3 / 1 / 3 | 47 / 23 / 11 / 13 |
| per index, −30 dBFS | 198 / 86 / 56 / 76 | 13 / 3 / 2 / 1 | 13 / 5 / 4 / 1 | 12 / 3 / 1 / 2 | 18 / 3 / 1 / 3 | 59 / 23 / 13 / 13 |
| per index, −20 dBFS | 1600 / 1519 / 1526 / 1477 | 88 / 18 / 16 / 22 | 88 / 21 / 35 / 29 | 51 / 9 / 10 / 13 | 17 / 6 / 1 / 4 | 135 / 55 / 54 / 34 |
| before the gain, −30 dBFS at the largest gain | 8 / 0 / 0 / 0 | 6 / 4 / 0 / 2 | 6 / 2 / 3 / 3 | 6 / 4 / 0 / 2 | 11 / 4 / 2 / 3 | 43 / 21 / 12 / 16 |
| before the gain, −20 dBFS | 1000 / 92 / 0 / 0 | 12 / 2 / 1 / 6 | 12 / 3 / 3 / 10 | 5 / 3 / 0 / 2 | 13 / 1 / 0 / 2 | 51 / 18 / 14 / 21 |
| before the gain, −10 dBFS | 1901 / 1486 / 74 / 0 | 810 / 49 / 40 / 42 | 851 / 87 / 117 / 200 | 693 / 0 / 1 / 2 | 707 / 2 / 2 / 2 | 869 / 109 / 89 / 99 |

("Blocker as it is" is the column `free`: the decoder is handed the blocker's output. At
25 dB the hold is the blocker as it is by construction: the one gain change is the lock's.
The report also has −50 dBFS rows, hold followed by a restart, a restart with freezing,
and `free/raw`, the blocker before the acquisition only, which at 54 Mb/s loses what "no
blocker" loses.)

- **The decoder must be handed samples without the DC offset.** With none removed, an
  offset of −30 dBFS (20 dB below the packet) loses 3 to 10 % of the 54 Mb/s frames and one
  of −20 dBFS three quarters. 6 Mb/s tolerates everything but an offset above the packet
  (10 dB SNR, the packet at −20 dBFS: half the frames at −20 dBFS, where the acquisition
  itself fails without a blocker; with the blocker before the acquisition only, none are
  lost there, and 1715 of 2000 under the largest offset). What the hand-off delivers is
  ADR 0008's to decide; this is its first number.
- **The blocker in the decoder's path is not free:** with no offset at all it loses 8 of
  2000 frames at 25 dB where the samples before it lose none, and 0 to 2 at 30 dB and above.
  Its estimate follows the signal (pole 2⁻⁷). Not measured: a slower pole once the packet
  is acquired.
- **Freezing the estimate once the packet is acquired is worse, not better** (35 of 2000
  at 25 dB against 8, 9 to 15 against 0 to 2 above): the frozen value keeps the error it
  had at that sample for the whole packet. I expected the opposite.
- **Told nothing, the blocker shows no loss up to a per-index offset of −30 dBFS and an
  offset before the gain of −30 dBFS at the largest gain.** At −20 dBFS before the gain the
  totals are still small (12 / 2 / 1 / 6), but the columns are paired (the same frames),
  and on the first run the reviewer's count of frames lost by one column only already
  separated them there (rescale against the blocker as it is 5 : 19 over the four SNRs;
  hold worse at 40 dB, 7 : 0). The paired counts were not redone for this run.
- **Beyond that a restart at each gain change is the control that works for both kinds**
  (per index −20 dBFS: 17 / 6 / 1 / 4 against 88 / 18 / 16 / 22; before the gain −10 dBFS
  from 30 dB up: 2 against 40 to 49). At 25 dB without an offset it loses 13 against 8, and
  11 to 15 against 5 to 7 in the other small-offset rows: there it is one restart at 2⁻⁴
  some 74 samples into the STF, which is the late case, not a general cost; no pair is
  significant alone.
- **Rescaling is exact for the offset before the gain and half a cure for the per-index
  one** (51 / 9 / 10 / 13), and costs nothing measurable without an offset. It needs the
  size of the step from the gain control, a restart only the fact.
- **Holding the estimate while the gain searches never helps and hurts with a large
  offset** of either kind (before the gain −10 dBFS: 200 lost at 60 dB against 42; per
  index −20 dBFS: 35 against 16 at 40 dB): the estimate stays at the idle gain's offset
  and has the whole change to work off after the lock.
- **A large offset blinds the gain control itself.** Before the gain at −10 dBFS and a
  packet at 25 dB (−5 dBFS at the largest gain): about 450 of 2000 frames get a timing one
  long symbol early in every column, and 700 to 870 are lost whatever the blocker does.
  The control is locked on the offset, the packet is not 10 dB above it, and nothing
  unlocks the gain until a peak overloads: in the frames probed (100, the rescale column)
  the first gain change came at samples 169 to 243, inside the long training field, which
  is the case ADR 0007 already names (a step there puts the timing a symbol off). A probe of
  the control alone (8 frames, no CFO, the offset on I) had its first change at sample 6:
  whether the peak comes early depends on how signal and offset add. The power
  detector of a real control must not see the offset, or the lock must be left on less
  than 10 dB; the published state machine does neither by itself.
- **Without a hold on the gain the model's control leaves the lock inside the packet** on a
  peak of the data: in 2 to 4 % of the 54 Mb/s frames (3400 samples; 8 to 9 % with a
  per-index offset of −20 dBFS) and 37 to 60 % of the 6 Mb/s ones at 30 and 60 dB (27 000
  samples; none at 10 dB, where the gain does not move). The measurement holds the gain
  from the first lock inside the packet, which no receiver here does yet (`channel.md`,
  R0-07e, open item 3; the column `held` of the report). The fixed 0x5a payload of
  `rxfront agcmodel` did not show it.

**What this is not.** No level of the AD9361's residual offset is published (`channel.md`),
so the rows are a tolerance, not a prediction: which row R1's captures land in decides
whether the blocker needs a control at all. The receiver is the float one; the fixed
blocker rounds and the fixed OFDM receiver (R0-09 G2) does not exist yet. The phase jumps
and the hold on the gain are assumptions. One seed per cell. The columns of a row are the
same frames, so a difference inside a row can be real where the totals look alike; between
rows a difference of a few frames is noise. `dc_block_told` and `dc_block_frozen` in the
tool have no test of their own (the reviewer read their indexing against the trace).

**For ADR 0008** (inputs, nothing decided here): (1) the decoder's samples come after a DC
removal; (2) if the gain control tells the blocker anything, "the gain changed" (restart)
covers both kinds of offset and "by this much" (rescale) is the cheaper one for the offset
before the gain; a hold is not worth a wire; (3) the receiver must hold the gain once it
has acquired; (4) the gain control's power measurement needs the offset removed before it;
(5) the cost of the blocker's own pole on 64-QAM near its sensitivity (8 of 2000 at 25 dB)
wants a look with R0-09 G2.

**Pre-PR review (fresh agent, the diff and the report), 2026-11-19**, on the first run,
in which the gain control did not see the offset. It reran the tool instrumented (same
seeds, identical output) and found no defect in the indexing, the units, the random
streams or the accounting, and the table equal to the report. Found and corrected: the
control ran on the signal without the offset (now `FastAttackAgc::run_dc`; the run above
is the new one, and the finding on the blinded control exists because of it); "at 25 dB
the gain barely moves" was wrong (one −5 dB change at the lock, about sample 74); "less
than the run can resolve" ignored that the columns are paired; the hold also hurts with a
per-index offset; two cells, not one, had timing misses; `free/raw` equals "no blocker"
only at 54 Mb/s; the 38 % at 6 Mb/s was for 30 and 60 dB; `rescale(−∞)` zeroed the
estimate against its own comment; five mutations of the reviewer's survived (tests added,
`channel.md`); the usage line lacked the command; hold-then-restart restarted only when
the lock itself changed the gain. The five UG-570 quotes in `channel.md` matched the
document's text and pages. Not checked by the reviewer: the 6 Mb/s rows beyond the first,
`scripts/check.sh`, the listed mutations, the register remarks.

**Open**
- The same through the fixed receiver, with R0-09 G2 (`BACKLOG.md`, R0-07e).
- Paired counts printed by the tool; a slower pole after acquisition; a restart at 2⁻⁵ or
  2⁻⁶ at each change (only after a hold was tried here).
- The chip's own tracking in front of ours (R1): its transient at a gain change is what the
  per-index rows stand in for.

## 2026-11-20 · note · the same through the fixed receiver

Done with R0-09 G2, stage B, second part: `docs/gates/rx_ofdm.md` (2026-11-20, `rxagc`,
`reports/rx_ofdm_agc_*.txt`). For this journal's open items: the integer chain follows the
float one under every DC offset measured; the blocker's own pole in the decoder's path
("8 of 2000 at 25 dB" above) is far larger with a sample-clock offset in the scene, near the
sensitivity and through fading (54 Mb/s: 403 frames lost against 167 in AWGN at 20 dB, a
floor of 13 % through TGn D), and a slower pole does not cure it. `restart` and `rescale`
were not rerun in integers.

## 2026-11-21 · G0 · R0-08d (2): what the decoder is handed (for ADR 0008)

**Question.** `rx_ofdm.md` (2026-11-20) found that the decoder can be handed neither the DC
blocker's output (it costs 54 Mb/s 0.9 dB and a 13 % floor through TGn D with nothing to
remove) nor the samples before it (an offset 20 dB below the packet loses a fifth of the
frames), and left the cause as a guess. Two things to settle before ADR 0008: is the
blocker's cost the CFO's, and is there a removal that costs nothing when there is nothing
to remove.

**The candidate.** Behind a CFO of ω per sample the long training field repeats after 64
samples turned by φ = 64·ω; a DC offset D of the receiver repeats unturned. For every n of
the first long symbol's FFT window

  x[n + 64] − e^(jφ)·x[n] = D·(1 − e^(jφ)),

whatever the channel (the field stays periodic through any linear channel shorter than
GI2) and whatever the transmitter leaks at its own carrier (that is part of the periodic
field). The estimate is the mean over the 64 pairs divided by 1 − e^(jφ). Once the CFO is
out the offset is a tone φ/2π subcarrier spacings from the unused subcarrier: where
|1 − e^(jφ)| is small the division magnifies the noise, and there the tone does no harm.
Below |1 − e^(jφ)| = 1/16 (a CFO of 3.1 kHz at 20 MHz, the tone within 0.01 of a spacing)
zero is returned. The error of the estimate, as a tone, reaches subcarrier k with a power
of 1/(2π²(k − δ)²) of that subcarrier's noise, δ = φ/2π: bounded however small the divisor
(0.2 of the noise on the nearest subcarrier at δ = 0.5, 0.75 at δ = 0.74), a few per cent
on the next ones.

**Interface and formats.**
- Float: `rx_front::ltf_dc_offset(x, fft_start, cfo_hz, fs) -> Option<Sample>`;
  `DC_MIN_TURN` = 1/16. `None` when the stream does not hold the 128 samples.
- Integers: `rx_front_fixed::ltf_dc_offset_fixed(x, fft_start, cfo_phase, fx) -> Option<IQ>`
  on the ADC's 12-bit samples. e = the front's rotator (`nco_table`, L = 9, Q = 11,
  amplitude A = 1023) at the phase 64·`cfo_phase` with half a table address added before it
  is cut to the address; d = A − e; S = Σ (x[n + 64]·A − e·x[n]) exactly (below 2²⁹);
  D = S·d*/(64·|d|²), each component rounded half to even and saturated to 12 bits, in ADC
  LSB. Zero where 256·|d|² < A². One division per packet (a 42-bit by a 28-bit number).
- `rx_front_fixed::remove_dc_fixed(x, D) -> Vec<IQ>`: x − D, saturated to the 13 bits of
  the rotator's input (two 12-bit numbers never reach the limit). `correct_fixed` then
  turns it as it turns the blocker's output today.
- The acquisition (detector, CFO, timing) still runs on the blocker's output. Nothing of
  `RxFrontFixed`, `hw/rtl` or `hw/vectors` changes.

**References.** No outside reference exists for this estimator; the gates are the
definition worked by hand on single samples and the identity above on fields that are not
ours (random 64-periodic sequences behind random CFOs), which is a consistency gate of the
model and is recorded as such. Its worth is measured as packet error rate
(`rxagc cfo`, `cand`).

**Budget (G2).** The integer estimate against the float one on the same ADC samples:
within half an LSB (its rounding) plus the table's address rounding (π/512 of phase) times
the field's own level over |d|. Through the receiver: frames lost by the integer chain with
this estimate against the float chain with the float estimate, paired, as stage B's.

## 2026-11-21 · G1/G2 + measurements · R0-08d (2): the DC offset from the long training field

**Tests first.** The eight tests below were written against the planned API and failed (the
test files did not compile: `ltf_dc_offset`, `ltf_dc_offset_fixed`, `remove_dc_fixed`
unresolved) before the functions existed. One expectation of mine was wrong and was
corrected with the implementation: a phase exactly between two table addresses goes up
(half an address is added, then the phase is cut), so −5.5 addresses is −5, inside the
guard, where I had written it symmetric.

**Gates** (`cargo test -p radio-phy --test g1_rx_front --test g2_rx_front`, rustc 1.98.1,
commit 2ff20a4: 31 and 19 pass; after the review, b65c6d1: 31 and 20):
- `g1_rx_front`: `ltf_dc_offset_worked_by_hand` (single samples at φ = π and ±π/2, the
  window's four edges), `..._is_left_alone_where_the_cfo_is_too_small_to_divide_by` (both
  sides of 3109.0 Hz, a constant stream as its own offset, the stream's length),
  `..._is_exact_behind_a_repeating_field` (200 random fields, CFOs and offsets, to 10⁻¹¹).
- `g2_rx_front`: `ltf_dc_offset_fixed_worked_by_hand` (the same by hand in integers, ties
  to even of either sign, the CFO word negative and wrapped), `..._guard_and_limits`
  (addresses 5 and 6 of the table by hand, the tie, full scale, saturation, the stream's
  length, an invalid configuration), `remove_dc_fixed_worked_by_hand`,
  `ltf_dc_offset_fixed_follows_the_float_one` (600 ADC streams of the preamble, AWGN and
  TGn D at 10, 20 and 35 dB, offsets up to ±300 LSB: against the float estimate within the
  budget above and against the offset put in within five standard deviations of the
  noise's reach; both bounds are approached to within a factor of twenty),
  `the_ltf_estimate_takes_a_dc_offset_out_of_the_decoders_samples` (frames at 54 and
  6 Mb/s, ±31 / 27 / 20.7 ppm at 5.8 GHz, an offset 8 dB below the frame: decoded at the
  three hand-off widths with the estimate taken out, not decoded at 54 Mb/s with it left
  in).

**Mutations** (30, each run against the two test files, the source restored with a copy and
a touch; all fail a test): float — the sign of φ; the guard as |d|² < 1/16; the guard
removed; the window one sample late; one sample short; 63 in the divisor; d in place of
its conjugate; the turned sample added; the guard at 1/32. Integers — no half address; the
guard at 128 and at 512; half up and half down in the division; the upper limit 2048; the
lower −2047; 63 samples of phase; d's imaginary part unsigned; the turned sample added
(each component); 32 in the divisor; the window one sample late; d in place of its
conjugate; `remove_dc_fixed` adding; its limits 4096 and −4095; the Q offset taken from I;
the configuration's check removed; the rotator's phase negated; A + 1.
Not killed because equivalent: the CFO word reduced modulo 2^P before the multiplication by
64 (the rotator reduces again; the reduction only keeps the product inside 64 bits).

**Measurements** (`rxagc`, 2000 frames of 1000 octets per row, the scene of `rx_ofdm.md`'s
stage B part 2: the gain-control model, ±40 ppm at 5.8 GHz, 12-bit ADC; a frame's random
stream from the row and the frame's number).

**1. The blocker's cost is the CFO's** (`rxagc cfo` → `reports/rx_front_dc_cfo.txt`, binary
of 2ff20a4, run locally; no DC offset; 54 Mb/s; the clock offset's size in the band of the
row; frames lost of 2000):

| Clock offset | AWGN 20 dB: before the blocker / blocker 2⁻⁷ / LTF estimate (float) | TGn D 26.5 dB | TGn D 40 dB |
|---|---|---|---|
| 0 to 2 ppm | 189 / 190 / 188 | 213 / 213 / 215 | 0 / 0 / 0 |
| 2 to 10 ppm | 186 / 188 / 192 | 236 / 231 / 235 | 0 / 0 / 0 |
| 10 to 20 ppm | 189 / 208 / 192 | 231 / 241 / 237 | 0 / 3 / 0 |
| 20 to 30 ppm | 178 / 268 / 179 | 235 / 483 / 237 | 0 / 195 / 0 |
| 30 to 40 ppm | 163 / 919 / 166 | 223 / 1134 / 227 | 0 / 912 / 0 |

- Below 10 ppm (58 kHz) the blocker in the decoder's path costs nothing; from 20 ppm on it
  is the largest loss in the receiver. AWGN at 25 dB: 0 / 0 / 0 / 1 / 112 lost by band,
  none before the blocker. The integer chain's columns say the same (report).
- The guess of `rx_ofdm.md` holds as far as this test goes: the dependence on the CFO is
  measured, the mechanism (the subcarrier next to DC on the skirt of a high-pass whose
  memory is longer than a symbol) is the explanation that fits and was not isolated further.
- The LTF estimate with nothing to remove is the samples before the blocker within the
  run's noise in every band (paired: at most +17 −14).

**2. The estimate from the long training field removes the offset and costs nothing**
(`rxagc cand` → `reports/rx_front_dc_cand.txt`, binary of 2ff20a4 built and run on the build
server; frames lost of 2000; float before the blocker / integer chain as it is (13 / 2,
blocker 2⁻⁷) / float with the LTF estimate / integers 12 / 2 with it / integers 13 / 2 with it):

| DC offset | AWGN 54 Mb/s 40 dB | AWGN 54 Mb/s 20 dB | AWGN 6 Mb/s 3.5 dB | TGn D 54 Mb/s 26.5 dB | TGn D 54 Mb/s 40 dB |
|---|---|---|---|---|---|
| none | 0 / 12 / 0 / 0 / 0 | 167 / 412 / 162 / 167 / 170 | 213 / 210 / 222 / 220 / 217 | 226 / 517 / 232 / 231 / 230 | 0 / 251 / 0 / 0 / 0 |
| per index −40 dBFS | 0 / 11 / 0 / 0 / 0 | 231 / 416 / 163 / 177 / 179 | 256 / 217 / 219 / 223 / 222 | 334 / 515 / 230 / 228 / 231 | 42 / 250 / 0 / 0 / 0 |
| per index −30 dBFS | 377 / 19 / 0 / 0 / 0 | 1207 / 403 / 162 / 172 / 170 | 1001 / 215 / 221 / 214 / 220 | 1231 / 535 / 229 / 231 / 228 | 978 / 264 / 0 / 0 / 0 |
| per index −20 dBFS | 1636 / 98 / 0 / 0 / 0 | 1844 / 808 / 453 / 460 / 458 | 1801 / 215 / 219 / 224 / 223 | 1838 / 771 / 235 / 235 / 241 | 1744 / 418 / 0 / 0 / 0 |
| before the gain −20 dBFS at the largest | 0 / 36 / 0 / 0 / 0 | 1834 / 636 / 417 / 427 / 434 | 1810 / 216 / 219 / 216 / 220 | 1540 / 544 / 238 / 235 / 238 | 125 / 283 / 0 / 0 / 0 |
| before the gain −10 dBFS | 386 / 215 / 0 / 0 / 0 | 1989 / 1778 / 1743 / 1741 / 1741 | 1927 / 212 / 220 / 220 / 220 | 1905 / 1027 / 451 / 457 / 457 | 1047 / 642 / 0 / 0 / 0 |

- Under every offset of the table the chain with the LTF estimate loses what it loses with
  no offset, except where the gain control itself is disturbed: AWGN 20 dB under the
  offsets at −20 dBFS (453 and 417 against 162: the gain changes in 0.39 of the frames
  where it otherwise does not, report column `chg`), and the offset before the gain at
  −10 dBFS at 20 and 26.5 dB, the blinded control of the 2026-11-19 entry (at 25 dB: 842 of
  2000 in every LTF column). Which of these the acquisition loses is in 4 below (I first
  wrote "lost before the decoder" here without having separated them; at 20 dB that was
  wrong).
- The integer estimate (whole ADC LSB) follows the float one: paired differences of the
  13 / 2 column against the float LTF column are at most +23 −13 in the rows above and in
  the size of stage B's own integer-against-float differences.
- With the noise at the largest gain lowered to −48 and −54 dBFS (report, last two
  sections) the 13-bit column with the estimate loses 214 and 254 at 6 Mb/s against the
  float column's 214 and 238, and 196 and 224 against 186 and 199 at 54 Mb/s: the lower
  edge of `rx_ofdm_agc_level.txt`, not moved by an estimate in whole LSB. The 12-bit
  hand-off loses 240 and 336, 211 and 272 there.
- 6 Mb/s at 10 dB loses no frame in any column but the unremoved one.

**3. The gain held by the receiver instead of by the control's first lock**
(`rxagc hold` → `reports/rx_front_dc_hold.txt`, binary of b65c6d1, local; first run with 6349c95): held from 479
samples after the packet's first (T1 + 223 + 64, the latest declaration) with the control
free until then, the float chain with the LTF estimate loses 2, 1, 5 and 0 frames of 2000
at 54 Mb/s in AWGN at 25, 30, 40 and 60 dB, 2 and 4 through TGn D at 40 and 60 dB, where
it loses none with the assumed hold; none at 6 Mb/s. The integer 13 / 1 column is the same
frames. 530 to 546 of the 2000 6 Mb/s frames would leave the lock later without any hold.

**4. What `cand` left out** (`rxagc edge` → `reports/rx_front_dc_edge.txt`, binary of
a562eb1, local; asked for by the ADR's reviewer; float before the blocker / float blocker /
float LTF / integers 13 / 1 LTF, then frames the float and the integer acquisition lost: none,
or an FFT start more than 16 samples off):

| Row | lost | not acquired |
|---|---|---|
| AWGN 54 Mb/s 20 dB, no offset | 167 / 403 / 162 / 172 | 0 / 0 |
| …, per index −20 dBFS | 1844 / 801 / 453 / 460 | 0 / 0 |
| …, before the gain −20 dBFS | 1834 / 626 / 417 / 435 | 0 / 0 |
| …, before the gain −10 dBFS | 1989 / 1778 / 1743 / 1743 | 0 / 0 |
| AWGN 54 Mb/s 25 dB, before the gain −10 dBFS | 1933 / 1115 / 842 / 843 | 508 / 508 |
| AWGN 54 Mb/s 40 dB, per index −30 / −20 dBFS | 377 / 19 / 0 / 0 and 1636 / 99 / 0 / 0 | 0 / 0 |
| clock offset 0 to 2 ppm, 54 Mb/s 40 dB, none / −30 / −20 dBFS | 0 / 0 / 0 / 0 in each | 0 / 0 |
| …, 54 Mb/s 20 dB | 174 / 173 / 178 / 179, 181 / 175 / 178 / 176, 499 / 509 / 470 / 471 | 0 / 0 |
| …, 6 Mb/s 3.5 dB | 187 / 188 / 190 / 195, 191 / 187 / 189 / 187, 225 / 192 / 190 / 193 | 0 / 0 |
| 54 Mb/s 20 dB, noise at −48 / −54 dBFS, no offset | 179 / 402 / 186 / 196 and 200 / 406 / 199 / 227 | 0 / 0 |
| 6 Mb/s 3.5 dB, noise at −48 / −54 dBFS, no offset | 212 / 219 / 214 / 221 and 233 / 230 / 238 / 276 | 0 / 0 |

- The 13 / 1 hand-off with the estimate is the 13 / 2 one of `cand` within a few frames,
  under an offset and at the lower edge.
- **The frames lost under the −20 dBFS offsets at 20 dB are not lost by the acquisition**
  (none of 2000 not acquired or mistimed, in either chain). At 20 dB the control has no
  lock inside the packet, so no hold starts, and the offset provokes gain changes (`chg`
  0.39 to 0.92 against 0.00) that fall somewhere in the frame; which of them cost the frame
  was not separated. Only the blinded control at 25 dB loses acquisitions (508 of the 842).
  So nothing here asks for a control on the DC blocker in the acquisition's path.
- With the clock offset within 2 ppm, where the estimate is mostly or wholly left out, the
  offset does no harm even unremoved at 40 dB, and the chain with the estimate is level
  with the float one.

**Reviews (two fresh agents, 2026-11-21).**
*The code and G0* (not the results or the ADR), on 6349c95. Confirmed by rederivation: the
identity, the sign against `correct_fixed` and `cfo_phase`, the rounding, the widths at the
default configuration, every hand-worked number, the bound 1/(2π²(k − δ)²) within ±40 ppm,
the tool's pairing of frames, `ppm_band`, `hold_after`. Found and corrected:
- **a defect:** the integer estimate's products overflowed 64 bits for rotators the
  configuration allows (Q from 24 with 12-bit samples, from 22 with full 16-bit ones): a
  panic in library code. The products are 128 bits wide now; the default's results are
  the same integers (reports unaffected); test `..._off_the_default_configuration`;
- six surviving mutants of its twenty: the float guard on the angle instead of the chord,
  and zero above 300 kHz (no test went near a full turn; G0's "the tone does no harm" was
  false there, and the doc now says the offset is left in on a subcarrier at a CFO of one
  spacing, outside the standard's range); the guard's constant at 200 and the half address
  hard-coded (nothing tested another table: L = 12 by hand and L = P now); the guard
  before the length check in either model (a short stream with no CFO now tested). All six
  fail a test now, with two of mine (the widening cut to 32 bits; R1 to R7 of the rerun);
  one of mine survives, half an address of 1 added at L = P, a phase unit of 2⁻²² of a
  turn that no test stream can see;
- the bound of `ltf_dc_offset_fixed_follows_the_float_one` was loose (worst 0.44 of it, a
  2 LSB error would have passed) and had a term G0 did not: replaced by the reviewer's
  derivation from the samples, 0.5 + 1.1·(π/512 + √2/1023)·|mean(T2) − mean(T1)|/|d|²,
  approached to within a factor of two;
- wording: the integer guard's edge is the table's (CFO word 704, 3.36 kHz) against the
  float 3.11 kHz, so the two chains decide differently in about 0.1 % of frames;
  `remove_dc_fixed`'s "never reach"; `hold`'s header (the hold is at a fixed sample, not
  the chain's own acquisition; the general header said "held from the first lock" above
  rows that are not; rerun with the corrected text, same numbers).
- Its instrumented `hold` run: see ADR 0008, decision 2.
Not checked by it: the `cfo` and `cand` reports as reruns, the TGn D rows of `hold`,
release-mode behaviour of the overflow, the RTL feasibility of the division.

*ADR 0008's first draft*, on a4589ad: recorded at the end of the ADR.

**What this is not.** One seed per row; `cand` was run once (on the server), `cfo`, `edge`
and `hold` locally (`hold` twice, identical rows). The offset is constant through a packet at a held gain by
construction of the model; a real front end's drift and its transient at a gain change are
not in it. The estimate uses the true model of the field (two identical symbols): a gain
change or a phase jump inside the long training field breaks it and was not separated
here. The hand-off measured with the estimate is 12 / 2 and 13 / 2 in `cand` and 13 / 1 in
`hold`; ADR 0008 proposes 13 / 1 on `rx_ofdm_agc_level.txt`'s evidence that the two 13-bit
ones do not differ. TGn B and E and other frame lengths were not run. The streaming front
(`RxFrontFixed`) does not hold the second history or the replay yet.

**Open**
- The founder's decisions on ADR 0008.
- `rxper` and `FixedOfdmConfig`'s defaults moved to the proposed hand-off, with the G2 rerun.
- The estimate and the replay inside `RxFrontFixed` as a streaming model, then vectors.

## 2026-11-21 · G2 · ADR 0008's hand-off as one function of the model

Commit: the one carrying this entry, on 613d358 (ADR 0008 accepted). Command:
`cargo test -p radio-phy --test g2_rx_front` (23 pass). First of the model follow-ups the
ADR names; the decoder's side (its default input, `rxper`, the G2 rerun) is in
`rx_ofdm.md` under the same date.

**What was added.** `handoff_fixed(x, fft_start, cfo_phase, fx)`: decision 1's stream as one
function, `correct_fixed(remove_dc_fixed(x, ltf_dc_offset_fixed(x, fft_start, cfo_phase)),
cfo_phase, Y_BITS)` — the ADC's samples less the offset estimated from the two long training
symbols, the CFO word taken out by the front's rotator, 13 bits with the ADC's LSB kept.
`None` when the stream does not hold the two symbols or the widths are unusable. It rotates
the whole stream from its sample 0; where the hardware's replay starts (and so the first
sample's phase) belongs to the streaming model and is not fixed here.

**Tests, written before the function** (the import failed to compile, then):
- `handoff_fixed_worked_by_hand`: a CFO word of 0 (inside the estimate's guard, the rotator
  at (1023, 0)): v·1023/1024 half to even at 1, 511, 512 (the tie), 513, 2047 and −2048,
  zeros elsewhere; a word of 2¹⁸ + 2¹⁵ (half a turn between the two symbols, so the estimate
  is the offset exactly): a stream that is the offset (100, −50) alone comes out as zeros,
  one sample 1024 above it at index 32 as (0, −1023) and at index 192 as (−1023, 0); the two
  symbols taken eight samples early see that sample and no longer return zeros; a stream one
  sample short, and an invalid table, return nothing.
- `handoff_fixed_is_the_estimate_the_subtraction_and_the_rotation`: the three steps one by
  one on seven words (both sides of the guard's edge, ±40 ppm at 5.8 GHz, beyond half a
  turn) and samples over the ADC's whole range, with outputs beyond 12 bits where an offset
  was taken off.
- `the_default_receiver_decodes_the_hand_off`: `acquire_fixed`, `handoff_fixed` and
  `decode_ppdu_fixed` at their defaults on 54, 36 and 6 Mb/s frames (300 octets, 30 dB,
  +33, −12.5 and −38 ppm, a DC offset of −20 dBFS at the ADC). This one passed as soon as
  the function existed, at the old default input too (a 12-bit input clips nothing at
  −12 dBFS): it shows the chain whole, not the width. With decision 7's start
  (`rx_ofdm.md`, same date) the tracker is started from the acquisition's CFO word and
  nothing between the ADC and the PSDU is in floating point; the test then also holds the
  sign to the clock: the last symbol's tracked timing is ε·(112 + 80·i) samples within
  0.03 (−0.31 at the end of the 6 Mb/s frame), and with the word negated it is not.

**Mutations** (each built clean, the file restored by `cp` and `touch`; all six fail):
no offset removed (the three tests); 12 bits out (by hand, steps); the rotation the other
way (the three); `fft_start + 1` in the estimate (by hand, steps); the estimate with the
word negated (steps, the chain); a short stream not refused (by hand).

**Open**
- The second history and the replay inside `RxFrontFixed`, with the phase of the replay's
  first sample; then the hand-off's vectors.
- The gain control's timer and hold input (`FastAttackAgc`).

## 2026-11-21 · measurements · decision 2 as a closed loop: the control's timer and the front's hold

Commit: the report from the commit before this entry's (the tool as reviewed). Command:
`rxagc loop 2000` → `reports/rx_front_agc_loop.txt` (locally, 10 threads, about 15
minutes). The model's side (`lock_hold`, `lock_hold_at_max`, `run_held`) is in `channel.md`
under the same date.

**What the loop is.** Per frame and per column: the gain control runs on the stream; the
ADC's samples are formed from its trace; the integer front (`RxFrontFixed`) declares an
acquisition; a hold is raised at that sample (or 40 or 400 samples later) and the control
is run again with it; the decoder (`handoff_fixed`, `decode_ppdu_fixed`, tracker from the
CFO word) reads SIGNAL. A SIGNAL that decodes drops the hold at the end its length gives
(4 samples of back-off after the last FFT window), and a frame counts only if it decodes
from the stream with the hold dropped there; a SIGNAL that fails drops the hold 180
samples after its symbol (decision 3's 9 µs) and the front searches again from there. A
hold that would act only after its own end is not raised. A released control returns to
the largest gain and searches. Gains and phase jumps are absolute and a jump is drawn from
its change's own sample, so the samples before a decision do not depend on what is decided
after it (the first version of the tool referred them to the last gain and did not have
this property; the review found it, below). The first nine rows are the frames of `hold`;
the others are new.

**Results** (frames lost of 2000; in brackets, where not 0, the frames whose gain changed
after the short training field and more than 16 samples before the frame's end):

| Row | from the lock (the old assumption) | timer on every lock + front | timer below the largest gain + front | front alone | that timer alone | nothing | timer below + front, hold 40 late | 400 late |
|---|---|---|---|---|---|---|---|---|
| AWGN 54 Mb/s 25 dB | 0 | 0 | 0 | 0 | 61 (61) | 67 (67) | 0 | 5 (5) |
| AWGN 54 Mb/s 30 dB | 0 | 0 | 0 | 1 (1) | 68 (68) | 70 (70) | 0 | 7 (7) |
| AWGN 54 Mb/s 40 dB | 0 | 0 | 0 | 4 (4) | 55 (55) | 61 (61) | 0 | 8 (8) |
| AWGN 54 Mb/s 60 dB | 0 | 0 | 0 | 0 | 60 (60) | 60 (60) | 0 | 14 (14) |
| AWGN 6 Mb/s 30 dB | 0 | 0 | 0 | 0 (2) | 0 (528) | 0 (530) | 0 | 0 (6) |
| AWGN 6 Mb/s 60 dB | 0 | 0 | 0 | 0 (2) | 26 (543) | 24 (546) | 0 | 0 (3) |
| TGn D 54 Mb/s 40 dB | 0 | 0 | 0 | 2 (2) | 85 (85) | 87 (87) | 0 | 12 (12) |
| TGn D 54 Mb/s 60 dB | 0 | 0 | 0 | 3 (3) | 64 (64) | 68 (68) | 0 | 8 (8) |
| TGn D 6 Mb/s 30 dB | 0 | 0 | 0 | 0 | 1 (536) | 1 (539) | 0 | 0 (9) |
| AWGN 6 Mb/s 5 dB | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| preamble alone, then 54 Mb/s 30 dB | — | 1991 | 478 | 479 | — | — | 478 | 483 |
| preamble alone, then 6 Mb/s 30 dB | — | 503 | 503 | 503 | — | — | 503 | 503 |
| frame, SIFS, 54 Mb/s 30 dB | — | **2000** | 0 | 3 (3) | — | — | 0 | 2 (2) |
| frame, SIFS, 6 Mb/s 30 dB | — | **2000** | 0 | 0 (2) | — | — | 0 | 0 (4) |
| noise −5 dBFS: 54 Mb/s 30 dB | 0 | 20 | 19 | 2 (2) | 65 | 51 | 19 | 22 |
| noise −5 dBFS: preamble alone, then 54 Mb/s | — | 1577 | 1577 | 499 | — | — | 1576 | 1725 |
| noise −5 dBFS: frame, SIFS, 54 Mb/s | — | **2000** | **2000** | 1 (1) | — | — | 2000 | 1978 |

("—": these columns try the stream's first acquisition only and lose every such frame by
construction. "preamble alone": the frame's two training fields, nothing behind them, 280
to 330 samples before the frame. "frame, SIFS": a whole frame of 100 octets at the same
rate and level, the counted frame 320 samples after its end. "noise −5 dBFS": the noise at
−5 dBFS at the largest gain, above the lock level of −10, so the control locks on it below
the largest gain; elsewhere it is at −30 dBFS.)

1. **A timer on every lock (ADR 0008's first wording) loses every frame that follows
   another after a SIFS.** The hold is dropped at the first frame's end, the control
   returns to the largest gain and locks on noise 26 samples later; the next frame comes
   320 samples after the end, 218 samples before the timer runs out, and its overload is
   not answered until then: 2000 of 2000 lost at 54 and at 6 Mb/s. After a preamble alone
   the same happens within a few µs of the drop (1991 at 54 Mb/s; 6 Mb/s survives the
   clipping of its first samples there).
2. **A timer that spares a lock at the largest gain cures that only while the idle noise
   locks the control at the largest gain.** At −30 dBFS: 0 lost after a SIFS and 478 after
   a preamble alone (finding 4). At −5 dBFS the lock on noise is below the largest gain,
   is kept, and the rows are those of the first timer: 2000 and 1577; even the ordinary
   row loses 19 against 2.
3. **The front's hold alone, without any timer, is the one column that holds in every
   row:** 0 to 4 of 2000 at 54 Mb/s in the ordinary rows, each a frame whose gain changed
   between the control's lock and the declaration (it was 0 to 5 with a fixed sample in
   `hold`), none at 6 Mb/s; 3 and 0 after a SIFS; 2, 499 and 1 at the loud noise.
   **The founder decided on this (2026-11-21, a second amendment the same day): no timer;
   ADR 0008's decision 2 is its step 2 alone.**
4. **After a preamble with nothing behind it a quarter of the frames are lost in every
   column:** 478 to 503 of 2000. The SIGNAL read there is noise; about 1500 fail (parity,
   rate or length) and drop the hold, the rest pass and hold the gain and the front for
   the length they claim. One parity bit and eight valid rates of sixteen give
   2000/4 = 500 ± 19. The decoder does not check SIGNAL's reserved bit (IEEE 802.11-2020 §17.3.4 says it
   is 0): checking it would halve this. A receiver that restarts on a stronger packet
   would remove it; not designed.
5. **Without the front's hold** 55 to 87 of 2000 are lost at 54 Mb/s — every frame whose
   gain changed inside the data. At 6 Mb/s a quarter of the frames have such a change and
   nearly all survive it (0 to 26 lost).
6. **How late the hold may act** (measured with the timer of finding 2, at −30 dBFS):
   40 samples (2 µs) late costs nothing; 400 (20 µs) late 5 to 14 of 2000 at 54 Mb/s.
   Without a timer it was not run: the cost of a late hold there is at least finding 3's
   and grows with the delay.
7. The ten ordinary rows could not show finding 1: the control's first lock on noise is at
   sample 26 and the packet comes after 600, when its timer has run out.

**Independent review (fresh agent, the code and the G0 text, not the conclusions),
2026-11-21,** on the first version of the tool and model (815eec2). The model matched G0
at every boundary it probed and the hand-worked numbers were right. Found and corrected:
- *the tool's ADC stream was not causal* (gains and phases referred to the last gain: a
  later hold rotated and rescaled every earlier sample, so the stream that was decoded was
  not the one the acquisition was found on; it measured 150 of 206 re-acquisitions
  differing). Absolute gains and phases now; the columns that share the physics of a row
  agree exactly where the first report had 473 / 477 / 490 / 500;
- the first ADR amendment said the frame came 15 µs after a dropped hold (it was 1.2 to
  3.7 µs) and extended the finding to "every ACK and every next frame of a burst" without
  the case having been run: the "frame, SIFS" rows are that case, run;
- "a lock at the largest gain" is "a lock on noise" at one noise level only: the "noise
  −5 dBFS" rows, which changed the decision;
- the hold's end from SIGNAL was never applied to a frame that counted, and was 4 samples
  (the back-off) early: applied now, with the back-off;
- "nothing here reduces it": the reserved bit (finding 4);
- model: a release that coincides with the stream's end was not recorded; no test with a
  timer without end, with an offset per gain across a release, with an overload on an
  unkept lock's first sample, or with a quiet signal after a hold from sample 0 (five of
  its twenty mutants survived; all fail now, `channel.md`).
It also confirmed by instrumenting single frames that the loss in the preamble rows is the
kept lock on noise (the whole frame received at the largest gain, a third of its samples
clipped), that the columns do not share a code path, and that `hold`, `cfo` and `edge` give
byte-identical output before and after `stream()` was taken out of `one()`.
Not checked by it: runs above 300 frames, the TGn rows under instrumentation, the other
commands' outputs, the AD9361's documents.

**What this is not.** One seed per row, one run. The timer and the release's behaviour (to
the largest gain, the search from scratch) are assumptions about a radio, not the AD9361's
documented behaviour. The watchdog at the longest PPDU never acts: a length SIGNAL can
carry ends before it. The front between a drop and the next search is the streaming
model's whole-stream run filtered by the detection's sample, not a front restarted at the
drop. No DC offset; two noise levels; frames of 1000 octets; TGn B and E not run; the
bursts are one gap and the frame's own level each. The first frame of a "frame, SIFS" row
is not counted. The float chain is not in the loop. `rxagc`'s other commands still hold
from the control's lock and start the tracker through the float conversion; their reports
were not rerun.

**Open**
- The second history and the replay inside `RxFrontFixed`; the hold's raise and drop as
  outputs of the streaming front (they are the tool's here).
- SIGNAL's reserved bit in the decoder (float first, then integer): its own gate.
- At R1: how the radio's hold pin acts and how fast; a late hold without a timer.
- A restart of the receiver on a stronger packet while it holds on a false SIGNAL.
- A timer that ignores only the data's own peaks and still answers a large overload was
  not modelled; the 0 to 4 frames of 2000 are what it could win back.

## 2026-11-21 · G0 + model gate + measurement · the streaming hand-off: second history, replay, hold

Commits cae398e (first version) and the one carrying this entry (after the review below),
on 128c559 (after #57 and #58). Commands:
`cargo test -p radio-phy --test g2_rx_handoff` (12 pass), `--test g2_rx_ofdm` (27 pass),
`--test g2_rx_front` (23 pass);
`cargo run -q --release -p radio-tools --bin rxper -- stream 2000` →
`reports/rx_front_stream.txt` (2.5 min on 10 cores).

**G0 — `RxHandoffFixed`** (ADR 0008, decisions 1 to 3; what the ADR left to "the streaming
model" is fixed here and marked *new*). `RxFrontFixed` is inside it unchanged: its
acquisitions, traces and G3 vectors are the same.

- **Second history:** the ADC's samples as they come, 512 deep (`ADC_HISTORY`), written
  every sample.
- **Opening:** at the sample an acquisition is declared the offset is taken from the 128
  samples of the two long symbols in that history (`ltf_dc_offset_fixed`, with the CFO word
  handed on), the hold is raised and a packet is opened with a tag (*new*: a counter of
  the packets opened, modulo 256). Its first beat comes `start_delay` periods later (20:
  the ≈ 160 clocks of the estimate at 8 clocks a sample; beyond some 230 periods T1's
  window has left the history and the stream is always lost).
- **Stream:** beats of one 13-bit sample each, `handoff_fixed` of the ADC's stream cut at
  T1's FFT window: *new* — the first sample is rotated by the phase zero, the phase steps
  back by the CFO word per sample. The first beat carries the CFO word and the tag. At most
  `rate` beats a sample period (8) and at most what the reader takes (`room`), never a
  sample the antenna has not given: eight a period until the reader has caught up, one a
  period after. Neither number changes a sample.
- **Verdict:** the decoder calls `signal(tag, Some(data symbols))` or `signal(tag, None)`
  (`decode_signal_fixed` gives it from the stream's first 208 samples). *New:* it counts
  only for the open packet of that tag, and only the first time: the verdict comes beside
  the stream and may arrive after a new acquisition has replaced its packet.
- **Hold:** covers the samples from the declaration's to the frame's nominal last, the one
  before T1's window + 208 + 80·N + the back-off (`end`). The level reported with a sample
  is the hold over that sample: it is down with sample `end`, whether the verdict came long
  before or in the last sample's period; a verdict that comes after sample `end` was pushed
  drops it at once, as `signal(tag, None)` does. Without a verdict the watchdog is
  N = 1366 (4095 octets at 6 Mb/s, 5.47 ms). The radio's delay is its own (`rxagc loop`:
  2 µs late costs nothing).
- **End:** *new* — the stream runs `HANDOFF_TAIL` = 8 samples past the hold's end and
  closes with an end mark, a beat of its own. The tail is for the decoder's timing
  tracker: from a transmitter 40 ppm slow the longest frame is 4.4 samples longer and the
  last window is moved 4 late; the default back-off of 4 just holds it, a front with none
  does not.
- **Marks:** end (`Packet`; `Stopped` after `signal(tag, None)`) and abort (`Acquisition`:
  a new declaration while a packet is open — its own stream follows and the hold stays up;
  `Overrun`: the next sample to hand on is 512 behind the newest — the hold drops).
  *New:* every opened packet ends in one mark, also one whose first sample was never
  taken, with these rules: a mark waits for a beat of room, and one that finds the mark
  before it still waiting is not sent (one register; the first stays: it closes the stream
  the reader was in); a packet whose last sample has been taken ends as `Packet` even if a
  new declaration comes before its mark is taken; a new declaration and an overrun in the
  same period give `Acquisition`. With `rate` 0 nothing is ever sent.
- The front goes on searching while a packet is open, as `RxFrontFixed` does; what it
  should search for then is still not decided (ADR 0008, decision 1).
- Timing is in sample periods; the clock-exact schedule is the RTL's.

**Gate.** The reference for the samples is `handoff_fixed` (gated by hand and against the
float chain above); pace, hold and marks are worked by hand from the rules. The tests were
written before the model and failed to compile; 7 of 10 passed on the first run of the
model, 3 failed on the tests' own expectations (the declaration is 274 to 277 samples
after T1's window in these scenes, not "some 290"; a fast transmitter moves the windows
early, a slow one late; an invalid configuration panicked, below). The tests for the
review's findings were written after it, with the corrections. Scenes: frames at −12 dBFS,
30 dB, ±12.5 to ±40 ppm, a DC offset of −20 dBFS.
- samples = `handoff_fixed(&adc[fft_start..], 0, word)` to the sample, the word and tag on
  the first beat only, the hold exactly [declaration, T1 + 208 + 80·N + 4), the mark in the
  last sample's period (three scenes); the same with a coarse weight of 15/64, where the
  word handed on is neither estimate, and at 6 dB in the frames where the offset's estimate
  differs between the two words;
- catching up by hand: with L samples waiting at the first push, eight beats for
  ⌊(L − 8)/7⌋ + 1 periods, then the rest, then one a period: 43 periods at L = 295
  (ADR 0008, decision 3, said 43 for 300); also at 3 beats a period;
- the same beats whatever the reader's pace (5 beats every third period; 1 a period with
  a start delay of 100);
- `signal(None)`: hold down with the call, `Stopped` alone in the next period, the next
  frame its own stream; a late verdict ends hold and stream at once; a verdict in the last
  sample's period and one a period later, to the sample; a second verdict changes nothing;
  a length of no symbols ends the packet at SIGNAL's window as a packet; the watchdog at
  N = 1366 (also for a verdict above it);
- a verdict with the tag of a packet a new acquisition has replaced, as a failure and as a
  length: the new packet's hold, stream and own verdict are untouched;
- a reader that takes nothing loses hold and stream 512 periods after T1; at half the
  antenna's pace the loss is at the period the hand count gives, to the sample; an end
  mark waiting 700 periods for room is not an overrun;
- two frames without a verdict: `Acquisition` in the period of the second declaration,
  the second stream 20 periods later with its own word and tag, one hold across both; a
  delivered first packet whose mark waited ends as `Packet`; a loss and a declaration in
  one period give `Acquisition`, a loss one period earlier `Overrun`; two streams lost to
  a stalled reader give one mark, and it is the first one's;
- the longest frame (4095 octets, 6 Mb/s, −40 ppm) decodes from the stream's samples with
  the same timing log as from the whole buffer; cut at the hold's end it decodes with the
  default back-off and not with none.

**Mutations** (cp + touch; `g2_rx_handoff` and `g2_rx_front` after each). First version:
32 of 32 failed. After the review, on the corrected model: 42 mutants, 41 failed and one
survived (the offset estimated with the fine word instead of the one handed on: no scene
told the two apart), which fails now with the 6 dB scenes — both comparisons of the hold's
end in `push` and in `signal`, the overrun's bound and its `read < last`, the stream's end
test, `read > n`, the first beat, the first phase, the tail (in the verdict and at
opening), the start delay, the rate, a free mark, the last mark winning, a close that
keeps the hold, the back-off, the symbol's 80, the clamp at 1366, the verdict's flag, the
tag ignored, the tag never counted, a delivered packet aborted, no abort at all, the word
and the offset from the fine estimate, no symbols as a stop, the overrun tested before the
declaration, `open_at`, the word's sign, a history of 256, SIGNAL's end at 200, a hold not
raised, the rotator's output width, five configuration guards. Not killable and left: no
mark for a replaced stream that was never read (no true frames declare twice within the
history's depth), and the validity guard in `push` (the front inside does nothing either).

**Also changed in the model.**
- `decode_signal_fixed`: SIGNAL alone from the two long symbols and its window, the head
  of `decode_ppdu_fixed` taken out as one function (`signal_with`; the length's second
  check there was a copy of `signal_from_soft`'s and is gone). Gate
  (`signal_alone_is_the_frames_signal_from_its_first_208_samples`): rate and length as
  transmitted for the eight rates and random lengths, equal to the whole decoder's; one
  sample short is `Truncated`; the caller's tracker places the window (moved one sample it
  needs 209); on noise its errors are the whole decoder's. Two of three mutants of the
  moved head survived at first (SIGNAL decoded as symbol 1; the tracker not stepped over
  SIGNAL) — a gap older than this change: nothing pinned the first entries of the timing
  log. `the_timing_log_starts_at_signal` does (ε·(112 + 80·i) by hand for a tracker that
  applies 40 ppm); 4 of 4 fail now (the fourth: the caller's tracker ignored).
- **A panic found by the new gate:** `RxFrontFixed::new`, `nco_table`, `nco_rotator`,
  `cordic_table`, `cordic_angle` and `ltf_taps` panicked (or would have built a table of
  2^28 entries) on an invalid `FixedRxConfig`, against `RxFrontFixed`'s own documentation.
  They return empty tables, zeros and a front that never acquires now. No caller used an
  invalid configuration on purpose (`rvec` uses the default; `tables()` already required a
  valid front).
- `correct_fixed` and `remove_dc_fixed` share their per-sample step with the replay (their
  by-hand gates unchanged).

**Measurement — `rxper stream 2000`** (the seven points, frames and receiver of `fixedw`;
frames lost of 2000, 1000 octets, clock offset uniform in ±40 ppm, the frame at −12 dBFS;
`rxper fixedw 40` is byte-identical before and after the tool's change).
`whole` is the hand-off rotated from the buffer's first sample (`fixedw`'s column
`word start`, reproduced to the frame); `slice` is rotated from T1's window; `stream` is
every sample through `RxHandoffFixed` with the integer decoder as reader: it sees the
beats alone, takes each at once, gives SIGNAL's verdict with the stream's tag 50 periods
after the beat that completes SIGNAL's window, and decodes at the end mark.

| Point | whole | slice | stream | lost by whole only / slice only | by stream only / slice only | declared again / aborted / stopped |
|---|---|---|---|---|---|---|
| AWGN 6 Mb/s 3.5 dB | 220 | 219 | 219 | 3 / 2 | 0 / 0 | 0 / 0 / 0 |
| AWGN 54 Mb/s 20 dB | 191 | 189 | 189 | 19 / 17 | 0 / 0 | 0 / 0 / 0 |
| AWGN 54 Mb/s 35 dB | 0 | 0 | 0 | 0 / 0 | 0 / 0 | 0 / 0 / 0 |
| TGn D 18 Mb/s 15.5 dB | 181 | 179 | 179 | 2 / 0 | 0 / 0 | 0 / 0 / 0 |
| TGn D 54 Mb/s 26.5 dB | 221 | 217 | 217 | 9 / 5 | 0 / 0 | 0 / 0 / 0 |
| TGn E 54 Mb/s 26.5 dB | 143 | 145 | 145 | 8 / 10 | 0 / 0 | 0 / 0 / 0 |
| TGn E 54 Mb/s 45 dB | 0 | 0 | 0 | 0 / 0 | 0 / 0 | 0 / 0 / 0 |

1. **The stream loses the frames the slice loses, frame for frame**, at every point: the
   replay, the verdict from the stream and the end from SIGNAL's length change nothing
   with a reader that always has room.
2. **Where the rotation starts decides single frames near the edge:** up to 19 frames of
   2000 are lost by one start only and 17 by the other at 54 Mb/s; the counts differ by
   −2 to +4. G2 was measured with `whole`; the hardware's stream is `slice`. The full G2
   grid was not rerun with it. (That the cause is the rotator's table being read at other
   addresses is reasoned, not measured.)
3. **The front did not declare a second time in any of 14 000 frames** of 1000 octets, so
   no stream was aborted by its own packet's data; none was stopped on a failed SIGNAL
   either (at 6 Mb/s and 3.5 dB the frames are lost in the data). These two columns are
   zero by measurement; a loss to the reader cannot occur in this tool and has no column.

**Independent review (fresh agent; the code, the tests and ADR 0008's clauses, not the
conclusions), 2026-11-21, on cae398e.** It confirmed by its own runs and reading: the
samples' identity with `handoff_fixed` (also after a new declaration, after a stop and on
a wrapped history), no stuck state, no panic on hostile pace numbers, `decode_ppdu_fixed`
unchanged in the order of its checks and errors, `fixedw 40` byte-identical with `main`,
the hand arithmetic, and that the tool's paths for stopped, aborted and lost streams work
when forced. Found and corrected:
- *a verdict had no packet identity:* one arriving after a new acquisition had replaced
  its packet stopped the new packet (a failure) or set its length and blocked its own
  verdict (a length). The tag above;
- *a delivered packet got an abort mark* when a new declaration came before its end mark
  was taken: `Packet` now;
- *the hold's end was two comparisons,* a period apart between a timely and a last-period
  verdict: one rule now, stated above;
- *the tool's reader used the acquisition's position* to time its verdict, and its
  `overrun` column was zero by construction: the verdict is timed from the beats now and
  the column is gone; the report was regenerated (same counts);
- the first journal text said the rotation's start "moves 1 to 4 frames": those were
  differences of counts; per frame it is up to 19 and 17, now a column;
- the ADR's paragraph said every packet ends in one mark without the exceptions; the
  history's bound in the constant's documentation was not derived (restated as what the
  decision guarantees and what the scenes measure); the start delay's limit was unstated;
- ten surviving mutants: eight fail now (above), two are the unkillable ones named above;
  one more it listed, the `needed` of a later `Truncated` in `decode_ppdu_fixed`, is older
  than this change and is left.
Not checked by it: the 2000-frame run, the first 35 mutants, `scripts/check.sh`, the
clock-level buildability of a write and a read of the history in one period.

**What this is not.** A model in sample periods with two pace numbers, not the hardware's
schedule. A still gain (no gain control in `rxper`): `rxagc loop` still models the hold in
the tool and is to be moved onto this model. One frame per buffer in the measurement, a
reader that always has room; frames after a SIFS, a false SIGNAL with a long length, a
stale verdict and an overrun are in the unit tests only. The verdict's latency is one
number (50 periods after SIGNAL's window is read). No vectors for the RTL yet: they come
with the hand-off's RTL, the last step of part d.

**Open**
- What the front searches for while a packet is open; a second declaration aborts the
  stream as the ADR says, and none was seen on true frames.
- `rxagc`'s commands onto `RxHandoffFixed` (the hold, the release) and their reruns.
- The G2 grid with the replay's phase.
- A hold on a phantom SIGNAL (the entry above, finding 4): see the correction below.

**Correction to the entry above (decision 2 as a closed loop), finding 4 and its "Open".**
It proposed checking SIGNAL's reserved bit to halve the holds on a SIGNAL decoded from
noise. The standard forbids rejecting a frame for it: "Bit 4 is reserved. It shall be set
to 0 on transmit and ignored on receive" (IEEE Std 802.11-2024 §17.3.4.4, read in the local
copy on 2026-11-21; `rx_ofdm.rs` already says so beside `decode_signal`). A receiver that
checks it would drop frames of a future amendment that sets it. So that item is withdrawn
as written; what else can end a hold on a phantom length (the level falling by the packet's
height, a restart on a stronger packet) is a question for the founder, not yet asked.

## 2026-11-21 · measurements · `rxagc` on the streaming hand-off: decision 2 as a loop a sample at a time

Commits: 171a3f3 (the control stepped), 94bf573 and 2785e4c (the tool). The reports are
from the binary of 2785e4c (`loop`) and of 94bf573 (the others; the commits between them
change `loop`'s extra column, texts and a test), built and run on the build server (Linux
x86-64, 32 threads, `rust:1-slim`), 2000 frames per row.

**What changed in the tool.**
- *The loop is the model's.* Until now `loop` formed the ADC's stream from a batch run of
  the control, took the acquisitions of a whole-stream run, raised and dropped a hold by
  the tool's own rules and ran everything again after each decision. Now, in every
  column, a frame goes a sample at a time through the control
  (`FastAttackAgc::start`, `AgcRun::push`: the same control stepped, `channel.md`), the
  ADC, the streaming front (`RxHandoffFixed`) and the decoder as its reader, which sees
  the beats alone: SIGNAL's verdict (`decode_signal_fixed` on the stream's first 208
  samples, with the stream's tag) 50 periods after the beat that completes them, the
  stream decoded when its end mark comes. The front's `hold()` after sample n − 1 holds
  the control at sample n (40 or 400 samples later in two columns). The hold's rise, its
  end from SIGNAL's length, its fall on a failed SIGNAL and the watchdog are
  `RxHandoffFixed`'s, not the tool's.
- *The front searches all through,* in every column: a frame is received if any stream
  decodes to it. The columns without the front's hold therefore no longer lose the rows
  with something before the frame by construction, and a SIGNAL that passes on noise no
  longer loses the frame behind it by construction (the old tool held the front for the
  length it claimed): a second declaration aborts that stream and opens the frame's.
- *Rows with a DC offset* (per index −20 dBFS; before the gain, −10 dBFS at the largest),
  on the frames of three rows: the loop had none.
- *A column `stream`* in `per`, `level` and `dc`: the loop's "front alone" on the row's
  frame. The integer chains of the other columns start their tracker from the CFO word
  and the register (`FixedTracking::from_cfo_word`), as `rxper` does; no float is left
  between the ADC and the PSDU. Those reports: the entry after this one.

**Results of `loop`** (`reports/rx_front_agc_loop.txt`; frames lost of 2000):

| Row | from the lock (the tool knows the packet) | timer on every lock + front | timer below the largest gain + front | **front alone** | that timer alone | nothing | front alone, clip release (tool only) |
|---|---|---|---|---|---|---|---|
| AWGN 54 Mb/s 25 / 30 / 40 / 60 dB | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 | 1 / 1 / 4 / 0 | 61 / 68 / 55 / 60 | 67 / 70 / 61 / 60 | 1 / 1 / 4 / 0 |
| AWGN 6 Mb/s 30 / 60 dB | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 28 | 0 / 26 | 0 / 0 |
| TGn D 54 Mb/s 40 / 60 dB | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 3 | 85 / 64 | 87 / 68 | 4 / 3 |
| TGn D 6 Mb/s 30 dB; AWGN 6 Mb/s 5 dB | 0; 2 | 0; 2 | 0; 2 | 0; 2 | 1; 2 | 1; 2 | 0; 2 |
| preamble alone, then 54 / 6 Mb/s 30 dB | 0 / 0 | 1525 / 0 | 6 / 0 | **477 / 3** | 64 / 0 | 70 / 0 | 1 / 0 |
| frame, SIFS, then 54 / 6 Mb/s | 0 / 0 | 2000 / 2000 | 0 / 0 | 3 / 0 | 62 / 0 | 67 / 0 | 3 / 0 |
| noise −5 dBFS: 54 Mb/s; after a preamble; after a SIFS | 0; 0; 0 | 20; 1409; 2000 | 19; 1408; 2000 | 2; **508**; 1 | 65; 1643; 1979 | 51; 63; 56 | 2; 2; 1 |
| DC per index −20 dBFS: 54 Mb/s; after a preamble; after a SIFS | 0; 19; 14 | 0; 1520; 2000 | 0; 10; 1 | 1; **375**; 6 | 155; 158; 152 | 160; 163; 161 | 1; 5; 6 |
| DC before the gain −10 dBFS: the same three | 0; 0; 0 | 0; 1538; 2000 | 0; 7; 0 | 3; **472**; 5 | 133; 123; 113 | 139; 125; 119 | 3; 4; 5 |

(The two columns with the hold 40 and 400 samples late are in the report. They are on the
timer below the largest gain and share its loud-noise rows; elsewhere 40 late loses 0 to
41 and 400 late 0 to 813. The delay now moves both edges of the hold.)

1. **The ordinary rows, the SIFS rows and the loud-noise rows are the old report's,** to
   the frame in the columns with the front's hold: "front alone" 1, 1, 4, 0 at AWGN
   54 Mb/s, 2 and 3 through TGn D, 3 and 0 after a SIFS, 1 after a SIFS in loud noise. What
   the tool modelled by hand and what `RxHandoffFixed` does agree where both were right.
   The amendment of decision 2 stands on the same numbers: a timer on every lock loses
   every frame after a SIFS; the timer below the largest gain loses every one in loud
   noise.
2. **A SIGNAL read from noise does not by itself lose the frame behind it.** After a
   preamble alone the front declares twice per frame (4000 declarations); about 1510 of
   the first streams are stopped on a failed SIGNAL and about 470 are ended by the frame's
   own declaration: those are the SIGNALs that passed on noise (2000/4 by parity and the
   valid rates). With the gain right (from the lock; the timer below the largest gain
   that happens to keep the preamble's lock) the frame is then received: 0 and 6 lost of
   2000, where the old tool lost 478 in every column because its front did not search
   under a hold. The old finding 4 ("a quarter are lost in every column") was the tool's.
3. **What does lose them is the gain the hold freezes.** With the front's hold alone the
   preamble has ended (sample 320) before the front declares it; the control has left its
   lock on the lost power and is back at the largest gain when the hold is raised. When
   SIGNAL then passes on noise the hold stays, and the frame arrives at the largest gain:
   **477 of 2000 at 54 Mb/s (24 %), 508 in loud noise, 375 and 472 with an offset;** 3 at
   6 Mb/s, which survives the clipping. This is the open question of the entry before last
   (what ends a hold on a phantom SIGNAL) with its mechanism measured: a hold whose packet
   is not there, at a gain that was not taken for the packet that comes.
4. **A candidate, in the tool only (not in the model, not in ADR 0008): the hold stops
   acting on the control when 2 of the last 4 ADC samples under it sit on a rail,** until
   the front declares again or its hold falls. It takes the four cells of finding 3 to 1,
   2, 5 and 4 of 2000, and leaves every other cell as "front alone" but TGn D 54 Mb/s
   40 dB (4 against 2); frames whose gain moved inside the data rise at 6 Mb/s (5, 5 and
   14 of 2000 against 2, 2 and 0), none of them lost. Other settings were tried at 200
   frames only and were worse in the preamble rows (8 of 16: 30 and 21 lost of 200 at 54
   and 6 Mb/s; 4 of 8: 10 and 6; 2 of 2: 21 and 8; 2 of 4: 0 and 0): the release has to
   come as fast as the control's own overload detector or the gain settles too late in the
   short training field. One setting, one scene: an input for the founder's question, not
   a design.
5. **With an offset the tool's own assumption is not the best column:** "from the lock"
   loses 19 after a preamble and 14 after a SIFS at −20 dBFS per index (it holds from the
   control's first lock inside the packet, which the offset moves); the front's hold loses
   6 after the SIFS.
6. **Without the front's hold** the rows are as before (55 to 87 of 2000 at 54 Mb/s), and
   with an offset twice that (113 to 163): the offset is one more thing the detectors see.

**Independent review (fresh agent, the diff and ADR 0008, not the conclusions).** No
defect found in the stepped control or in the loop: a randomized differential test of
`run_held` against the old function (300 000 cases: holds from sample 0, overlapping,
reversed, to the stream's end and beyond, NaN and infinite samples, offsets) differed in
none with finite parameters; with a largest gain that is not a number the list of changes
gets entries on held samples (gains, locks and unlocks the same; not changed). It traced
the hold's line, the verdict's period, the sample a phase jump is drawn at, the offset per
gain, and that the reader uses the beats, the stream's word and its tag only. Found and
corrected:
- *the stepped control's new test could not fail:* both of its sides ran on the stepper
  (five mutants passed it; the older hand-worked tests caught them). It now carries the
  first case worked by hand through two holds (locks at 45, 150 and 255, releases reported
  at 105 and 210, the gains around them); four of those five mutants fail it and the
  fifth (a held sample still decides: nothing to decide at a quiet lock) fails
  `a_hold_freezes_the_gain…` as before;
- the header of `loop` described both kinds of offset as "per index"; the header of
  `per`/`level`/`dc` said every column tries the first acquisition only and did not say
  that `level`, `chg` and `held` describe the assumed hold, not the `stream` column;
- the delay columns' text did not say that both edges move.
It also read finding 3 off a 40-frame run before the journal said it.
Not checked by it: `RxHandoffFixed` beyond `push`/`signal`/`open`, `from_cfo_word`'s
numerics, `per` and `level`, any 2000-frame number.

**What this is not.** One seed per row, one run. The release's behaviour (to the largest
gain, the search from scratch) is an assumption about a radio. Frames of 1000 octets; one
gap after a preamble (280 to 330 samples) and one level; the first frame of a "frame,
SIFS" row is not counted. The reader always has room. The verdict's latency is one number
(50 periods). The float chain is not in the loop.

**Open**
- What ends a hold on a phantom SIGNAL: for the founder, with findings 3 and 4.
- The clip release, if chosen, belongs in `RxHandoffFixed` with its own gate, and needs
  the scenes it has not seen (a stronger packet inside a true one; an interferer).

## 2026-11-21 · measurements · `rxagc`'s other reports on the word start, with the `stream` column

Commit: 94bf573 (the binary; the build and the run as in the entry before this one, 2000
frames per row). Commands: `rxagc per`, `level`, `dc`, `cand`, `hold`, `cfo`, `pole`,
`edge`, each to its report (`reports/rx_ofdm_agc_{per,level,dc,pole}.txt`,
`reports/rx_front_dc_{cand,hold,cfo,edge}.txt`). Two things changed against the committed
reports: the integer chains start their tracker from the CFO word and the register
(`FixedTracking::from_cfo_word`), and `per`, `level` and `dc` carry the column `stream`
(the loop's "front alone" on the row's frame).

**The old columns, cell by cell against the reports they replace** (a script over the data
rows, the new column left out):

| Report | cells | changed | largest change of a count |
|---|---|---|---|
| `per` | 1407 | 10 | 1 frame |
| `level` | 350 | 7 | 1 |
| `cand` | 965 | 8 | 2 |
| `edge` | 352 | 1 | 1 |
| `dc` | 476 | 0 | |
| `hold`, `cfo`, `pole` | 138, 204, 182 | 0 | |

Every changed cell is in an integer column; no float cell moved. The start from the word
in place of the float conversion costs or gains a frame in 26 cells of 3674, and `per`'s
lines of the SNR at 10 % PER are the old report's to the printed digit in every old column.

**The `stream` column.** It is the first place the receiver of ADR 0008 as a whole (the
streaming front, its own hold, the offset of the two long training symbols removed, no DC
blocker before the decoder, 13 bits) stands next to the chains with the blocker on the
same frames.

1. **`per`, around 10 % PER: the same as "float known" up to 24 Mb/s, better above it.**
   SNR at 10 % PER against "float known" (a gain that knows the frame, no gain control):

   | | 6 | 9 | 12 | 18 | 24 | 36 | 48 | 54 Mb/s |
   |---|---|---|---|---|---|---|---|---|
   | AWGN | +0.00 | +0.01 | +0.00 | −0.01 | +0.03 | −0.10 | −0.39 | −0.84 dB |
   | TGn D, static | +0.05 | +0.00 | −0.01 | +0.01 | −0.10 | −0.84 | −2.12 | (26.79 dB; no other column reaches 10 %) |

   The gain at the high rates is not the stream's merit over an ideal chain: every other
   column, "known" included, has the 2⁻⁷ blocker in the decoder's path, and `rx_ofdm.md`
   (2026-11-20, finding 3) measured that it more than doubles the frames lost at 54 Mb/s.
   The stream is what that entry's "raw" column was, now with the offset handled.
2. **`per`, above the noise's reach** (30 to 60 dB; frames lost of 10 000 per rate): at
   54 Mb/s the stream loses 12 in AWGN and 49 through TGn D where float loses 70 and
   1437; at 6 Mb/s 0 and 1 (float 0 and 0). **At 24 Mb/s in AWGN it loses 12 of 10 000
   (1, 2, 4, 4, 1 over the five SNRs) where every other column loses none**: a small
   floor of the stream's own, not looked into (the frames whose gain moves under the
   front's later hold are the first suspect: `chg` is 3 to 10 per frame there).
3. **`level`** (the noise from −24 to −60 dBFS at the largest gain, at the SNR of about
   10 % PER): at 6 Mb/s the stream follows the 13-bit integer columns down the level
   (487 lost at −60 dBFS; int 13/1 470, float 302); at 54 Mb/s it loses about half of
   every other column at every level (185 to 374 against 387 to 736 for int 13/1), again
   the blocker's absence.
4. **`dc`** (54 Mb/s; frames lost of 2000): 1 to 4 in every row but one, where the chains
   with the blocker lose 5 to 239 and the decoder handed the raw samples up to 1666. The
   one row: an offset before the gain of −10 dBFS at the largest gain, at 25 dB: 850
   (float 1115, raw 1933); 3, 2 and 1 at 30, 40 and 60 dB. At 6 Mb/s the stream loses
   none in any row.

**What this is not.** One seed per row, one run. The `stream` column's phase jumps are its
own draws, so a frame's gain history differs from the other columns': the pairs +a−b
against "float" are wider than between the other columns (for example 6 Mb/s 2.5 dB:
+39−32 around 1024 against 1017) with the totals equal. `level`, `chg` and `held` describe
the assumed hold, not the stream's. No independent review of these numbers beyond the
review of the tool recorded in the entry before this one.

**Open**
- The stream's 12 of 10 000 at 24 Mb/s in AWGN above 30 dB.
- The row of `dc` at −10 dBFS before the gain and 25 dB (850 of 2000): whether it is the
  offset estimate or the ADC's range.

## 2026-11-21 · G3 · the search correlator folded over 8 clocks (ADR 0008, decision 4)

**What changed.** `hw/rtl/ltf_corr.sv` makes the same sums (the two exact folds of part 3a:
T1 + T2, then the Hermitian pairs) with 16 multipliers of 14 × 8 bits over the 8 clocks of
a sample, in place of 128 constant multiplications in one. A slot is one pair k = 1 … 31
(four products) or the two real taps t(0), t(32) together; clock p of a sample takes slots
4p … 4p + 3, their window entries through 8-to-1 multiplexers and their taps from the
generated table. The window of 128 samples stays a shift register. The model is untouched
and so are the vectors (`hw/vectors/ltf_corr.txt`): the sums are the same integers.

**Interface (G0).** One sample per `in_valid`, at most one in 8 clocks; no `ready`. The
output is registered **14 clocks** after the clock edge that takes the sample (was 5): 1
select, 1 fold, 1 product, 2 of sums, the accumulator after the 8th clock, 1 of narrowing.
A sample taken sooner than 8 clocks after the one before abandons that one's correlation
(no `out_valid` for it) and is itself correlated. The decision's schedule (part d, step 3)
takes the 14 from here; ADR 0008 counted "a sample later", 8 clocks, and this is 9.

**Gate.** `make -C hw ltf_corr` (Verilator 5.054; `make -C hw lint` clean), with the
review's additions below. The testbench feeds a sample every 8th clock with one more idle
clock after every 5th and two after every 13th, other values on the data inputs between
samples; it requires every output exactly 14 clocks after its sample's edge and equal to
the model; it replays the first segment with the sample after every 97th coming after 7, 5
and 1 clocks (no output for the abandoned one, the model's for the early one); and it
resets the block 1 to 13 clocks after a sample with a full window and requires that
nothing comes out. The simulation starts flip-flops without a reset at random values
(`+verilator+rand+reset+2`).
Result: 9 segments, 7618 samples, 9517 outputs, 13 resets in flight, **0 mismatches**. Seen
failing first: the unfolded RTL against the first version of the new testbench, 13 190
mismatches of 7489 outputs (its outputs come at 5 clocks: every one is counted as early and
as missing).

Mutations (each restored with `cp` + `touch`; mismatches of the 7489 outputs of the
testbench before the review's additions, timing errors counted too):
| Mutation | Mismatches |
|---|---|
| tap of the neighbouring pair | 7489 |
| the real tap table for the b products | 7472 |
| sign of the b term of the real part / of the imaginary part | 7398 / 7383 |
| sign of a product in the imaginary sum | 7480 |
| the accumulator never restarts | 7485 |
| t(0) and t(32) swapped / slot 0 treated as a pair / its second entry off by one | 7485 / 7483 / 7292 |
| the T2 half of the window off by one | 7472 |
| slots of a clock in the other order | 7472 |
| the last clock's mark a clock early | 22 465 |
| the first clock's mark a clock late | 7489 |
| an output before the window is full | 7491 |
| an early sample does not restart the clocks | 7507 (4043 outputs) |
| the window shifts once more in a sample's 8 clocks | 7472 |
One survives and is equivalent: the accumulator also clocked outside a sample's clocks (its
enable is there to keep it still, not for the value: the first clock's mark reloads it).

**Independent review (fresh agent, the diff and decision 4).** No defect found in the RTL:
it derived the worst cases of every width by hand (sums within 13 and 14 bits, products
within 2^20 of 22 bits, the accumulator within 2^26 of 28; the saturation unreachable),
rebuilt the correlator from the tap table in a model of its own, and ran a bench of its own
(spacings 1 to 12 at random, bursts of three samples on consecutive clocks, other data
between samples, resets in flight, random initial state: nothing wrong in 20 runs). Found
in the gate and corrected:
- *the marks' reset was not tested:* the reset branch of the marks removed passed (the
  testbench reset only an idle block, and the simulation started every flip-flop at 0). The
  resets in flight and the random start are in the gate now: that mutant gives 1036
  mismatches;
- *the early sample was tried at 5 clocks only:* the last clock's mark taken from the
  delayed phase passed and let out a sample abandoned 7 clocks after it was taken. Spacings
  7, 5 and 1 now: 968 mismatches;
- the data inputs held the last sample between samples: other values now (a window that
  takes its input on another clock: 9517 of 9517).
It also confirmed the 14 clocks stage by stage and that the surviving mutant is equivalent.
Not checked by it: the synthesis tools, the journal's mutation counts, timing and area.

**Timing and area** (probes run by hand on the build server; no gate reruns them):
- KV260 part, out of context, 6.25 ns (`tools/syn/ooc_probe.tcl`, Vivado 2024.2; excerpt
  appended to `reports/rx_front_timing_ooc.txt`): **+1.80 ns** (was −1.89 ns, 729 failing
  endpoints), 1370 LUTs (1932), 3611 registers (3320), **20 DSP blocks (124)**. The worst
  path is the sum of a clock's four slots, which Vivado put into DSP blocks.
- IHP SG13G2, 6.25 ns: `docs/gates/silicon_probe.md` (2026-11-21).

**What this is not.** No enable from the search control yet (ADR 0008: the correlators'
arithmetic runs only while a search is open): it comes with the top level. Nothing checks
the block beyond its vectors (G4 is not started); the early-sample rule is exercised at one
spacing (5 clocks). The decision's own correlator (a window of 64 folded over 4) is a
separate block of part d.

## 2026-11-22 · G0 + model gate + measurement · the hold given up on a clipping ADC (ADR 0008, decision 2, third amendment)

Decision: the founder, 2026-11-22, on findings 3 and 4 of the entry of 2026-11-21 ("`rxagc`
on the streaming hand-off"): the release goes into the model and into ADR 0008, with its own
gate and the scenes the candidate had not seen.

**G0 (the rule; ADR 0008, decision 2, amendment of 2026-11-22).**
- A *rail sample* is an ADC sample with I or Q at −2048 or 2047 (`ADC_FULL_SCALE`).
- The front keeps the rail flags of the last `clip_window` = 4 ADC samples (sample n − 3
  to n), from reset on and whatever the hold is.
- After the push of a sample that makes `clip_count` = 2 of them set, the hold is down. In
  the order of one push: the hold's end by length, a new declaration (raises the hold), the
  release. So a declaration with two rail samples in its window shows no hold at all.
- Nothing else changes: the stream, its marks, the verdict's handling, the watchdog. A
  verdict after the release leaves the hold down. Only a new declaration raises it.
- `clip_count` = 0: no release. A count above the window: never reached.
- Interface: `HandoffConfig::clip_window`, `clip_count`; the hold is still
  `HandoffStep::hold` / `RxHandoffFixed::hold`.

**Gate** (`crates/radio-phy/tests/g2_rx_handoff.rs`, three tests; reference: the rule
worked by hand on streams with chosen samples replaced by rail values).
- `two_of_four_samples_on_a_rail_give_up_the_hold_and_the_stream_goes_on`: twelve
  placements (one rail sample; two that never share a window; two at distances 1, 2, 3;
  each rail of each part; one count short of a rail; the hold's first sample its last),
  the hold's stretch exact in each, the beats in the same periods and equal to
  `handoff_fixed` of the altered samples, no end mark; a count of 0 with 40 rail samples;
  3 of 8; a count the window cannot reach.
- `a_hold_given_up_stays_down_through_the_verdict_and_a_new_declaration_raises_it`.
- `rail_samples_before_the_declaration_count_in_the_window`.

Seen to fail first: with the two fields in `HandoffConfig` and no rule, all three fail
(the hold's stretch `[(1162, 4420)]` against `[(1162, 1265)]` in the first).
Command: `cargo test -p radio-phy --test g2_rx_handoff` — 15 passed (commit 58fe414).

**Mutations** (each applied to `rx_front_fixed.rs`, the gate run, the file restored with
`cp` and `touch`; all eleven fail the gate):

| Mutant | Fails |
|---|---|
| window of 3 | test 1 |
| count + 1 | all three |
| upper rail one count lower | test 1 |
| lower rail never | all three |
| Q not looked at, upper rail; lower rail | test 1; tests 1 and 3 |
| the window starts with the hold | test 3 |
| the window cleared at a declaration | test 3 |
| a count of 0 does not switch it off | test 1 |
| the release ends the stream | tests 1 and 2 |
| the verdict raises the hold again | test 2 |

**The tool on the model's rule.** `rxagc loop`'s candidate column was the tool's own
code; it is `RxHandoffFixed`'s now ("front + release"; "front alone" runs the model with
`clip_count` 0). Check: the binary before the change against the binary after it, `loop`
at 100 frames, the 23 rows of the old report: every data row identical in every column.
The `stream` column of `per`, `level` and `dc` runs the model's default, the release on.

**Review's additions to the gate** (below): a fourth test,
`the_release_acts_anywhere_under_the_hold_and_for_any_window` — the release 1000 and
20 000 samples after a verdict with a length and two samples before the hold's end, 20 000
samples into the watchdog's hold, samples beyond the rails (the input is 16 bits wide),
windows of 16, 63, 64, 65, 1000 and `usize::MAX` at the distance that just fits and the one
that just does not, windows of 1 and 0, 64 of 64. 16 passed (commit ffc8af5).

**Measurement: `rxagc loop`** (commit ffc8af5, the build server, 2000 frames per row;
`reports/rx_front_agc_loop.txt`). New rows: a weaker frame of the same rate and length
being received when the frame begins 1200 samples into it ("under"), and white noise
added over L samples 1000 samples into the frame ("hit"). New column: the release acting
40 samples (2 µs) late with its hold. Frames lost of 2000:

| Row | from the lock | front alone (no release) | **front + release** | release 2 µs late | nothing |
|---|---|---|---|---|---|
| the 23 rows of the report of 2026-11-21 | as there | as there | as the candidate there | | as there |
| preamble alone, then 54 Mb/s 30 dB (idle; loud noise; DC per index; DC before the gain) | 0; 0; 19; 0 | 477; 508; 375; 472 | **1; 2; 5; 4** | 3; 85; 6; 8 | 70; 63; 163; 125 |
| under −25 dB: 54 Mb/s 50 dB | 0 | **2000** | **2** | 279 | 59 |
| under −25 dB: 6 Mb/s 50 dB | 0 | 43 | 1 | 246 | 11 |
| under −10 dB: 6 Mb/s 50 dB | 0 | 0 | 9 | 188 | 62 |
| hit 4, +10 dB: 54 Mb/s 30 dB | 2000 | 2000 | 2000 | 2000 | 2000 |
| hit 4, +20 dB: 6 Mb/s 30 dB | 91 | 91 | 94 | 91 | 141 |
| hit 8, +20 dB: 6 Mb/s 30 dB | 710 | 710 | **1010** | 709 | 1249 |
| hit 8, +10 dB: 6 Mb/s 30 dB | 21 | 21 | **54** | 21 | 116 |
| hit 16, +10 dB: 6 Mb/s 30 dB | 384 | 383 | **766** | 384 | 950 |

1. **The model's rule is the candidate, to the frame.** All 23 rows of the old report are
   identical in all nine old columns at 2000 frames (and at 100 frames against the binary
   before the change): the plain rows, the SIFS rows and the loud-noise rows are untouched
   by the release, TGn D 54 Mb/s 40 dB is 4 against 2 as before, and the four rows after a
   preamble alone are 1, 2, 5 and 4 of 2000 against 477, 508, 375 and 472.
2. **A stronger frame inside a weaker one is the same failure, and complete.** With the
   hold alone every one of 2000 frames at 54 Mb/s is lost: the gain is held for a frame
   25 dB weaker. With the release 2 are lost; the front declares the stronger frame
   (4000 declarations, 2000 streams aborted by the second). At 6 Mb/s the frame mostly
   survives the clipping (43 lost) and the release still helps (1). With the weaker frame
   only 10 dB below, at 6 Mb/s, the hold alone loses none and the release 9: the gain
   moves in 97 frames and the weaker frame is then interference at 10 dB.
3. **The cost: a clipping burst inside a 6 Mb/s frame.** A frame at 6 Mb/s often survives
   a short burst under a still gain; with the release the gain moves under it (in 1299 to
   2000 of the 2000 frames) and with it the carrier's phase and the offset. 8 samples
   20 dB above the frame: 1010 lost against 710; 8 samples at +10 dB: 54 against 21; 16
   samples at +10 dB: 766 against 383; 4 samples at +20 dB: 94 against 91. Of the frames
   that the burst alone spares, the release loses up to a quarter (300 of 1290; 383 of
   1617).
   At 54 Mb/s the burst loses the frame in every column, with and without a hold.
   No hold at all is worse than either in every one of these rows (116 to 1249).
4. **A release that acts 2 µs late is a different rule.** It costs nothing in the burst
   rows (the burst is over when it acts; the gain still moves in as many frames, and why
   that then costs no frame was not looked into) — and it loses 279, 246 and
   188 of 2000 in the "under" rows and 85 after a preamble in loud noise, because the
   stronger frame's short training field is half over before the control may answer. So
   the release wants the same speed as the control's own overload detector for what it is
   for, and a burst is what that speed costs. Both cannot be had by a delay.
5. **Where it does not matter:** every row without a burst, a preamble before it or a
   frame under it differs by single frames between the three columns with the front's
   hold.

**Reading for the decision.** The release trades frames lost for certain (a quarter of
those after an aborted preamble, all of the stronger-inside-weaker ones at 54 Mb/s)
against a higher loss among 6 Mb/s frames that a clipping burst hits. How often each
happens on air is not something this model knows: capture effect (a stronger frame over a
weaker one) is ordinary in a busy channel; a burst of 0.4 to 0.8 µs that clips the ADC
without being a frame is radar or an impulsive interferer. The founder decided for the
release before these rows existed; the rows are for R1 to weigh against captures.

**Independent review (fresh agent, the diff of 27b2e30..58fe414 and ADR 0008, not the
conclusions).** No defect found in the rule: order inside `push`, `signal`, `close`, the
watchdog, an overrun, windows of 0, 1, 64 and above, no panic path; a randomized
differential test of its own (600 trials, 102 with a release; slow and stalled readers,
all four verdicts, windows and counts from 0 to `usize::MAX`) found the beats and the
acquisitions identical to a run with the release off in every trial and the hold equal to
an independent oracle. Old binary against new, `loop` at 40 frames: the 23 old rows
identical. Found and corrected:
- *holes in the gate:* of its 32 mutants 8 survived, 7 of them real — no release once the
  verdict is in; none later than 200 samples after the stream's opening; `==` on the
  rails; a window of 64 or more seeing nothing; windows from 16 up treated as 64; a rail
  register of 8 bits; a shift by 64 at a window of 64; a window of 0 treated as 1. The
  fourth test (above) was added and all eight now fail it; the ninth survivor (the release
  only while a stream is open) is equivalent;
- the ADR's amendment was cited by the code and not yet written (it is in this PR);
- "under": the frame began 1152 to 1197 samples into the weaker one, not 1200 (the weaker
  frame was placed at a fixed sample): placed at the frame's own lead now; a dead branch
  removed;
- "hit": the text did not say the burst is added, that its power is one draw (2.6 to
  11.9 dB measured for "4, +10 dB" over 6 frames) and that it goes through the channel's
  delay and clock offset;
- the header did not say the release is off in the timer columns; stale comments
  (`Chain::Stream`, "the hold stays up", the window's limit).
Noted and left: the row "hit 4 +10 dB, 54 Mb/s" is saturated in every column (kept: it
says a clipping burst costs the 54 Mb/s frame whatever holds the gain); a burst row has
no row with the same frames and no burst; `Burst::Frame`'s "650 samples into the stream"
is 600 to 649.
Not checked by it: any 2000-frame number, `per`/`level`/`dc`, how far a burst spreads
after the fractional delay, `rxper stream` before and after (argued from the code: it
never reads the hold), `scripts/check.sh`.

**What this is not.** One seed per row, one run. The numbers 4 and 2 were chosen on the
preamble rows at 200 frames; nothing here searched for better ones against the burst rows.
The released control returns to the largest gain and searches (an assumption about a
radio). The rails are the ADC's: a radio that clips before its ADC needs its own flag. The
weaker frame under the frame has the same rate, length and channel; the burst is white
noise through the frame's channel. No float chain in the loop.

**The `stream` column with the release** (`rxagc dc`, `level`, `per` at commit 5a9a9fa,
whose `stream` path is that of ffc8af5; 2000 frames per row; the three reports replaced).
The old columns are identical cell for cell. The `stream` column, against the run with the
hold alone: `level` no cell of 35 changed; `dc` one of 49, by one frame; `per` 12 of 126,
every one upward: one frame in seven cells, and through TGn D above the noise's reach
6 Mb/s 50 and 60 dB 5 and 2 of 2000 (0 and 0 before), 24 Mb/s 30, 50 and 60 dB 3, 2 and 4
(1, 0, 1). So in a fading channel at a high level the release costs a few frames of 2000
that the hold alone kept (a frame's own peaks at a gain held a little high). The SNR at
10 % PER moves in one line, by 0.01 dB.

**Rules in between, in the tool only** (`rxagc release`, commit of the tool after
ffc8af5, 2000 frames per row on `loop`'s frames; `reports/rx_front_agc_release.txt`). The
founder asked for something between the hold alone and the release as it is. Tried: other
counts and windows, and a rule by the rate — 2 of 4 until the verdict on SIGNAL of the open
stream names 6, 9 or 12 Mb/s, another rule from then on. Frames lost of 2000:

| Row | hold alone | **2 of 4 (the model)** | 4 of 8 | 8 of 16 | 24 of 32 | by rate: none | by rate: 8/16 | by rate: 24/32 |
|---|---|---|---|---|---|---|---|---|
| preamble alone, then 54 Mb/s | 477 | 1 | 100 | 290 | 477 | 175 | 101 | 175 |
| preamble alone, then 6 Mb/s | 3 | 0 | 41 | 136 | 3 | 1 | 48 | 1 |
| the same at 54 Mb/s in loud noise | 508 | 2 | 2 | 2 | 5 | 189 | 2 | 3 |
| under −25 dB, 54 Mb/s | 2000 | 2 | 2 | 2 | 4 | 2 | 2 | 2 |
| under −25 dB, 6 Mb/s | 43 | 1 | 1 | 1 | 2 | 23 | 1 | 2 |
| under −10 dB, 6 Mb/s | 0 | 9 | 19 | 40 | 8 | 62 | 39 | 69 |
| hit 4, +20 dB, 6 Mb/s | 91 | 94 | 67 | 91 | 91 | 91 | 91 | 91 |
| hit 8, +20 dB, 6 Mb/s | 710 | 1010 | 795 | 529 | 710 | 711 | 530 | 711 |
| hit 8, +10 dB, 6 Mb/s | 21 | 54 | 19 | 21 | 21 | 21 | 21 | 21 |
| hit 16, +10 dB, 6 Mb/s | 383 | 766 | 496 | 383 | 383 | 384 | 383 | 384 |

(6 of 8 and 12 of 16 are in the report: 477 after a preamble, 530 and 303 in "under
−10 dB". The four rows without a burst, a preamble or a frame under are 0 to 4 in every
column; "hit 4, +10 dB, 54 Mb/s" is 2000 in every column.)

6. **No rule tried has both ends.** The preamble row wants the release within a few
   samples (the gain stands at its largest and the control needs the whole short training
   field to come down): 2 of 4 loses 1, 4 of 8 loses 100, 8 of 16 loses 290, 24 of 32
   all 477. The burst rows want patience: 24 of 32 costs nothing there, 4 of 8 a quarter
   of what 2 of 4 costs.
7. **The rule by the rate removes the burst's cost and keeps the stronger-frame case, and
   pays 175 of 2000 after a preamble alone:** the SIGNALs read from noise that name 6, 9
   or 12 Mb/s (three rates of eight, of the 470 that pass) put the front into its patient
   rule just when the frame arrives at the largest gain. What it would need is fewer
   noise SIGNALs believed: a quality threshold on SIGNAL's decoding. Not built.
8. **A frame 10 dB under at 6 Mb/s is lost more by every slower rule** (19 to 530
   against 9): a release that comes during the frame's training fields is worse than one
   at its first samples or none.
9. A release some samples after an 8-sample burst (6 of 8: 485; 8 of 16: 529) loses
   fewer frames than no release (710). Not looked into.

Nothing of this is in the model: it runs 2 of 4, as decided.

## 2026-11-22 · model gate + measurement · SIGNAL's check, and a release by the rate (tool only)

Asked by the founder the same day: something between the hold alone and the release as it
is, and then the rule by the rate with a threshold on SIGNAL's quality.

**SIGNAL's check (model).** `rx_ofdm::signal_checked` and
`rx_ofdm_fixed::decode_signal_checked_fixed` give, with the field, `SignalCheck`: of
SIGNAL's 48 coded bits, how many soft values agree in sign with the decoded field encoded
again (`agree`) and how many have the other sign (`disagree`); a soft value of 0 is in
neither. The decoded 24 bits are encoded as they were decoded, the reserved bit included
(§17.3.4.3: it is not refused). `decode_signal_fixed` is the same decoding without the
check; nothing that existed changes its result.

Gate: `crates/radio-phy/tests/g1_signal_check.rs`, four tests. Reference: the
transmitter's SIGNAL (`signal_bits`, `encode`, held to Annex I.1 Tables I-7 and I-8 by
`g1_annex_i1`) with coded bits chosen in the test turned over (one to four, the code's
free distance being 10) or erased: the counts must be those numbers, for every rate and
four lengths each; the reserved bit set; a failed field has no check; the integer decoder
reports 48 and 0 at 30 dB for every rate and its plain form the same field. Seen to fail
first with a count that was always 0 (all four tests). Mutants, all nine failing the gate:
the sign the other way; an erasure counted; the tail not encoded; the soft values read
backwards; the reserved bit taken as 0; every other coded bit only; the integer decoder
reporting a fixed check; the two counts swapped; `agree` as 48 less `disagree`.
Command: `cargo test -p radio-phy --test g1_signal_check` — 4 passed.

**What the two counts are worth** (`rxagc release`, 2000 frames per row, the column
"front + release"; the report's second table):
- `disagree` does not tell a noise SIGNAL behind a true preamble from a true one: there
  the symbol at SIGNAL's place is near silence against the channel estimate, the 4-bit
  soft values are mostly 0, and the count is 1 to 5 (seen at 100 frames with the first
  form of the check, which had this count alone).
- `agree` does. The frame's own SIGNAL: 48 in every one of 2000 in AWGN at 30 dB and
  more; 44 or more in 1999 of 2000 at 6 Mb/s 5 dB; through TGn D 40 or more in 1999 of
  2000 at 6 Mb/s 30 dB (one at 36 to 39) and in all at 54 Mb/s 40 dB. The others (SIGNALs
  read behind a preamble alone): 16 to 35 in quiet noise (488 and 495 of them), 12 to 43
  in loud noise (4 of 518 at 40 to 43, none above).

**A release by the rate, in the tool only** (`reports/rx_front_agc_release.txt`, commit
a480af1; frames lost of 2000). The rule: 2 of 4 as the model has it; once SIGNAL of the
open stream has named 6, 9 or 12 Mb/s with `agree` ≥ 40, 24 of 32 from then on
("patient"); and a declaration under a hold that is up and patient, with nothing released,
leaves it patient until its own SIGNAL's verdict ("inherited").

| Row | hold alone | 2 of 4 (the model) | by rate, no threshold | by rate, agree ≥ 40 | **the same, inherited** |
|---|---|---|---|---|---|
| preamble alone, then 54 Mb/s | 477 | 1 | 175 | 1 | **1** |
| the same in loud noise | 508 | 2 | 3 | 2 | **2** |
| preamble alone, then 6 Mb/s | 3 | 0 | 1 | 0 | **0** |
| under −25 dB, 54 Mb/s | 2000 | 2 | 2 | 2 | **2** |
| under −25 dB, 6 Mb/s | 43 | 1 | 2 | 2 | **2** |
| under −10 dB, 6 Mb/s | 0 | 9 | 69 | 69 | **8** |
| hit 4, +20 dB, 6 Mb/s | 91 | 94 | 91 | 91 | **91** |
| hit 8, +20 dB, 6 Mb/s | 710 | 1010 | 711 | 711 | **711** |
| hit 8, +10 dB, 6 Mb/s | 21 | 54 | 21 | 21 | **21** |
| hit 16, +10 dB, 6 Mb/s | 383 | 766 | 384 | 384 | **384** |
| TGn D 54 Mb/s 40 dB | 2 | 4 | 4 | 4 | **4** |

(The other rows are the same in every column. Thresholds of 24, 32 and 44 are in the
report: 94, 2 and 1 in the first row; 40 and 44 agree in every row.)

1. **With the threshold the rule has both ends:** what 2 of 4 gains after a preamble and
   for a stronger frame at 54 Mb/s, and what the hold alone keeps of the 6 Mb/s frames a
   burst hits. The 175 of the rule without a threshold were noise SIGNALs naming a slow
   rate; none has 40 agreeing bits in quiet noise.
2. **Without the inheritance one row is worse than both** (69): the weaker frame's true
   SIGNAL makes the hold patient, the frame 10 dB above it clips too little for 24 of 32,
   and the front's declaration of that frame put the rule back to 2 of 4 — which then
   released in the middle of the frame. Inherited: 8, with the model's 9 and the hold
   alone's 0.
3. With "no release at all" as the patient rule, inherited: 43 in "under −25 dB, 6 Mb/s"
   (the hold alone's), 4 in the loud preamble row. 24 of 32 is the better patient rule.
4. The gain moves inside far fewer frames: at 6 Mb/s 30 dB in 2 of 2000 against 5, through
   TGn D in 1 against 14.

**What this is not.** In the tool, not in the model; one seed per row; the same scenes the
rule was shaped on (the inheritance was added after the 2000-frame run showed row 6, and
run again on the same frames). The slow rates are 6, 9 and 12 Mb/s by judgement; 18 Mb/s
and above were not tried as slow. The burst is white noise; the weaker frame has the
frame's rate. A noise SIGNAL in loud noise reached 43 agreeing bits: at a threshold of 40
four of 518 would be believed there (and cost nothing in that row). No independent review
yet: it belongs with the change to the model.

**Open**
- Whether the rule goes into `RxHandoffFixed` and ADR 0008 (the founder).
- If it does: `signal()` has to be told the rate and the check, and the gate needs scenes
  the rule has not seen (other rates under, an interferer that is a frame, TGn channels).

## 2026-11-22 · G0 + model gate + measurement · the release by the rate in the model (ADR 0008, decision 2, fourth amendment)

Decision: the founder, 2026-11-22, on the entry before this one: the rule by the rate with
the threshold on SIGNAL's agreeing bits and the inheritance goes into `RxHandoffFixed` and
ADR 0008 in place of plain 2 of 4, with its gate, rows it has not seen and a review.

**G0 (the rule; ADR 0008, decision 2, fourth amendment).**
- The decoder's verdict on SIGNAL is `SignalVerdict { data_symbols, patient }`.
  `SignalVerdict::of(signal, check, pace)`: `patient` when the rate is 6, 9 or 12 Mb/s
  and `check.agree` ≥ `patient_agree` = 40 (`rx_ofdm::SignalCheck`, the entry before).
- The front has one bit more, *patient*. The first verdict on the open stream sets it to
  the verdict's (a failed SIGNAL ends the stream and the hold as before). A second
  verdict, or one for a stream that is not the open one, changes nothing.
- The release: with the bit clear, `clip_count` = 2 of the last `clip_window` = 4 ADC
  samples on a rail, as the third amendment has it; with it set, `patient_count` = 24 of
  the last `patient_window` = 32. One history of rail flags serves both (64 samples, from
  reset on): a verdict changes which window is read from the next push on, not what is
  in it.
- A declaration raises the hold; it starts patient when the hold was up and patient at
  that push (after the hold's end by length has been applied, before this sample's
  release) and not otherwise, and stays so until its own first verdict. This passes
  through any number of declarations that get no verdict.
- The bit is only read while the hold is up. Nothing in the stream, its marks or the
  acquisitions depends on it.
- A count of 0 switches that rule's release off; a window of 64 or more is 64.
- Interface: `HandoffConfig::patient_window`, `patient_count`, `patient_agree`;
  `RxHandoffFixed::signal(packet, Option<SignalVerdict>)`.

**Gate** (`crates/radio-phy/tests/g2_rx_handoff.rs`, eight tests of the rule in its 23;
reference: the rule worked by hand on streams with chosen samples replaced by rail
values and verdicts given at chosen samples).
- `a_patient_hold_is_given_up_by_24_of_32_and_not_by_2_of_4`
- `a_declaration_under_a_patient_hold_inherits_…`
- `the_verdict_is_patient_for_a_slow_rate_with_forty_agreeing_bits` (every rate; 39, 40
  and 48 agreeing; 30 agreeing with none against; another threshold)
- `the_patience_is_the_open_streams_first_verdict_and_nothing_elses`
- `the_rail_flags_are_one_history_for_both_rules`
- `the_inheritance_lasts_passes_on_and_needs_the_hold_up_at_the_declaration` (three
  declarations with a verdict on the first alone; a declaration at the very sample of the
  hold's end by length; a verdict that is not patient with rail samples just before it)
- `a_verdict_of_any_length_field_does_not_panic`
- and the older tests on `SignalVerdict` in place of a bare length.

Seen to fail first: against the model with the fields and a verdict that is never patient
and no second rule, the first three fail (the hold's stretch `[(1162, 2277)]` against
`[(1162, 27900)]` in the first). Command:
`cargo test -p radio-phy --test g2_rx_handoff` — 23 passed (commit 0b63cb3).

**Mutations** (each applied to `rx_front_fixed.rs`, the gate run, the file restored with
`cp` and `touch`). Sixteen of the author's: the patient rule never used; its window one
short; its count one more; its window with the fast count; the verdict never patient;
every verdict patient; a verdict that cannot end the patience; no inheritance; inherited
also with the hold down; every declaration patient; 18 Mb/s slow; 12 Mb/s not slow;
`agree` strictly above the threshold; a count of 0 that releases — fourteen failed at
once; the threshold put on `disagree` passed, a case was added (30 agreeing, none
against) and it fails; `close` not clearing the bit passed and is equivalent (the bit is
read only under a hold, and every hold is raised by a declaration that sets it): that
line was removed. Seven of the reviewer's that the gate of 19 tests let through, all
failing the four tests added for them: the rail history cleared at a patient verdict; a
second verdict setting the bit; a verdict for another stream setting it; inherited
patience running out 30 periods after the opening; inherited only from a stream that had
a verdict; the hold judged before its end by length at a declaration; a verdict judging
the window at once instead of at the next push.

**The tools on the model's rule.** `rxagc` and `rxper stream` give the model
`SignalVerdict::of` of `decode_signal_checked_fixed`. `rxagc loop` has a column "front +
release by rate" (the model's default) beside "front + release" (2 of 4: the model with no
verdict ever patient) and "front alone"; `rxagc release` a column "the model" beside the
tool's own trial of the same rule. The `stream` column of `per`, `level` and `dc` runs the
model's default.

**Measurement: `rxagc release`** (commit 0b63cb3, the build server, 2000 frames per row;
`reports/rx_front_agc_release.txt`).
1. **The model is the trial, to the frame:** in all 27 rows the column "the model" equals
   "24/32, >=40, inherited" cell for cell (frames lost, declarations, stopped streams,
   frames with the gain moved). The 17 rows and 15 columns of the report of the entry
   before are unchanged.
2. **Ten rows the rule had not seen** (added with the model, after the numbers 40, 24 and
   32 were fixed; frames lost of 2000):

| Row | from the lock | hold alone | 2 of 4 | by rate, not inherited | **the model** |
|---|---|---|---|---|---|
| 6 Mb/s under −25 dB: 54 Mb/s 50 dB | 0 | 2000 | 3 | 4 | **4** |
| 6 Mb/s under −10 dB: 54 Mb/s 50 dB | 2000 | 2000 | 2000 | 2000 | **2000** |
| under −25 dB: 12 Mb/s 50 dB | 0 | 1793 | 0 | 0 | **0** |
| under −10 dB: 12 Mb/s 50 dB | 0 | 12 | 29 | 483 | **12** |
| hit 8, +20 dB: 12 Mb/s 30 dB | 1911 | 1910 | 1958 | 1910 | **1910** |
| hit 8, +20 dB: 24 Mb/s 30 dB | 2000 | 2000 | 2000 | 2000 | **2000** |
| TGn D: preamble alone, then 54 Mb/s 40 dB | 0 | 188 | 6 | 6 | **6** |
| TGn D: under −25 dB: 54 Mb/s 50 dB | 3 | 2000 | 1 | 1 | **1** |
| TGn D: hit 8, +20 dB: 6 Mb/s 30 dB | 1375 | 1374 | 1644 | 1375 | **1375** |
| TGn D 6 Mb/s 50 dB | 1 | 1 | 3 | 1 | **1** |

   In every one the model is the better of the hold alone and 2 of 4, or within a frame
   of it. The case the rule was built for, the other way round — a 54 Mb/s frame over a
   true 6 Mb/s one that made the hold patient — is released by 24 of 32 (4 lost, 3 with
   2 of 4). A 54 Mb/s frame 10 dB above a 6 Mb/s one is lost in every column, the gain
   held from the lock included: that is the interference, not the hold. The burst at
   24 Mb/s loses the frame whatever holds the gain, so that 24 Mb/s is not a slow rate
   costs nothing in this row. Without the inheritance the 12 Mb/s row is 483.
3. **SIGNAL's agreeing bits in the new rows.** The frame's own SIGNAL through TGn D: 36 to
   39 in 1 of 2000 (6 Mb/s 30 dB), 2 of 2000 (6 Mb/s 50 dB) and 3 of 4000 (54 Mb/s
   50 dB), 40 or more in the rest. Read behind a preamble alone through TGn D: 0 to 35 in
   all 217.

**Measurement: `rxagc loop`** (commit 0b63cb3, the build server, 2000 frames per row;
`reports/rx_front_agc_loop.txt`: 35 rows and the 6 with a DC offset, the ten new rows
among them, and the new column). Every cell of the 31 rows and ten columns of the report
before is unchanged. Frames lost of 2000, and in brackets the frames inside which the gain
moved:

| Row | from the lock | front alone | front + release (2 of 4) | **front + release by rate** |
|---|---|---|---|---|
| preamble alone, then 54 Mb/s 30 dB (idle; loud noise; DC per index; DC before the gain) | 0; 0; 19; 0 | 477; 508; 375; 472 | 1; 2; 5; 4 | **1; 2; 5; 4** |
| TGn D: preamble alone, then 54 Mb/s 40 dB | 0 | 188 | 6 | **6** |
| under −25 dB: 54 Mb/s 50 dB (AWGN; TGn D) | 0; 3 | 2000; 2000 | 2; 1 | **2; 1** |
| under −25 dB: 6 Mb/s; 12 Mb/s | 0; 0 | 43; 1793 | 1; 0 | **2; 0** |
| under −10 dB: 6 Mb/s; 12 Mb/s | 0; 0 | 0; 12 | 9 (97); 29 (48) | **8 (44); 12 (3)** |
| hit 4, +20 dB: 6 Mb/s 30 dB | 91 | 91 | 94 (1993) | **91 (4)** |
| hit 8, +20 dB: 6 Mb/s 30 dB (AWGN; TGn D) | 710; 1375 | 710; 1374 | 1010 (2000); 1644 (1999) | **711 (1); 1375 (2)** |
| hit 8, +10 dB: 6 Mb/s 30 dB | 21 | 21 | 54 (1299) | **21 (3)** |
| hit 16, +10 dB: 6 Mb/s 30 dB | 384 | 383 | 766 (1813) | **384 (2)** |
| hit 8, +20 dB: 12 Mb/s 30 dB | 1911 | 1910 | 1958 (2000) | **1910 (1)** |
| TGn D 6 Mb/s 30 dB; 50 dB | 0; 1 | 0; 1 | 0 (14); 3 (12) | **0 (1); 1 (1)** |
| TGn D 54 Mb/s 40 dB | 0 | 2 | 4 | **4** |

4. **The rule has both ends at 2000 frames, in the model.** Where 2 of 4 gained (after a
   preamble alone, a stronger frame inside a weaker one) the model's rule has 2 of 4's
   count, but for one frame in "under −25 dB, 6 Mb/s". Where 2 of 4 cost (a burst on
   a frame at 6 or 12 Mb/s) it has the hold alone's count, within a frame: the gain moves inside 1 to
   4 frames of 2000 where it moved inside 1299 to 2000.
5. **The other rows lose the same number of frames** in the two release columns (plain,
   SIFS, loud noise, DC), but TGn D 6 Mb/s 50 dB: 1 against 3. At 6 Mb/s the gain moves
   inside fewer frames (2 of 2000 against 5 to 8; through TGn D 1 against 12 to 14).
6. What remains of 2 of 4's cost is at the rates that are not slow: TGn D 54 Mb/s 40 dB
   is 4 against the hold alone's 2, as before.

**The `stream` column with the rule** (`rxagc dc`, `level`, `per` at commit ca2a97d, whose
receiver and `stream` path are those of 0b63cb3; the build server, 2000 frames per row;
the three reports replaced). Against the reports of the third amendment: every other
column identical cell for cell; `stream` unchanged in all of `dc` (49 rows) and `level`
(35), and in `per` (126 rows) two cells changed, both through TGn D at 6 Mb/s: 50 dB 0 of
2000 against 5, 60 dB 0 against 2 — the frames 2 of 4 had cost there. The cells that the
third amendment raised at 24 Mb/s through TGn D (3, 2 and 4 of 2000) stay: 24 Mb/s is not
a slow rate.
One line of these three reports' header was written after the run: the column was named
"the column `front + release` of `loop`" by the binary of ca2a97d and is "`loop`'s column
`front + release by rate`" in the tool now; the reports carry the tool's present line
(checked: `rxagc level 2` of the present tool against the report, the header lines differ
in the number of frames alone). `rxper stream` at 0b63cb3
(`reports/rx_front_stream.txt`): every number as before, one header line names
`decode_signal_checked_fixed`.

**Independent review (fresh agent in its own worktree, the diff at ca2a97d and ADR 0008,
not the conclusions).** No defect found in the rule: the order inside `push`, verdicts
after a release, after the stream's end, repeated, with another tag; windows and counts
of 0 and above 64; no panic path; `patient` and `hold` never read on the beat path. Its
own oracle against the model on 6000 random scenes (2 to 4 frames at four rates, rail
bursts, windows up to 99, counts of 0, verdicts at random times with current, stale and
random tags, five reader paces with stalls): the hold equal at every push and after every
verdict, beats and acquisitions identical to a run with both releases off (16 215
acquisitions, 1994 inherited, 4719 fast and 4415 patient releases). `rxagc release` at 40
frames: "the model" equal to the tool's trial in all 27 rows. `rxper stream` at 100
frames from main and from the branch: identical. Found and corrected (commit 0b63cb3):
- *holes in the gate:* of its 25 mutants of the hand-off 7 survived that are not
  equivalent (listed above); four tests added, all seven fail them. Four more survivors
  are equivalent (the bit cleared or kept at `close`, at a release, at the hold's end by
  length, at a failed SIGNAL): the bit is read only under a hold. Of its 11 mutants of
  `signal_checked` 10 fail `g1_signal_check`; the one that passes (the parity bit forced
  even before encoding again) is equivalent;
- `SignalVerdict::of` could overflow on a `Signal` built by hand with a length the
  decoder cannot give: the length is clamped to the longest PSDU, with a test;
- doc comments of `RxHandoffFixed`, `signal` and `clip_count` that still described 2 of 4
  alone; the tools' headers naming `decode_signal_fixed`; "'2 of 4' is the model's"; the
  rows "6 Mb/s under" did not say the weaker frame of 1000 octets outlasts the stream;
  the usage line without `release`.
Noted by it: two places where the tool's trial and the model can differ by construction
(the trial switches rule in the verdict's own period, the model at the next push; a
declaration at the very sample of the hold's end) — not seen at 40 frames, and not at
2000 (item 1).
Not checked by it: any 2000-frame number, `loop`, `per`, `level`, `dc`; the journal's
numbers; `signal_checked` against a reference outside the crate's own encoder; the tag's
wrap at 256 streams (as before this change); whether the rule is good for a radio.

**What this is not.** One seed per row, one run. 40, 24 and 32 and the three slow rates
were chosen on the rows of the entry before; the ten new rows were run after and nothing
was retuned on them, but they are the same kinds of scene (a frame under, a white-noise
burst, a preamble alone) at other rates and through TGn D — not an interferer that is a
frame of another network, not radar's pulse shape, no adjacent channel. A patient hold
waits 24 samples (1.2 µs) of clipping, so a stronger frame over a believed slow one that
clips less than three samples in four is held through: "under −10 dB" at 6 and 12 Mb/s is
8 and 12 of 2000, and the gain is then right only by the frame's luck. In loud noise a
noise SIGNAL reached 40 to 43 agreeing bits in 4 of 518 (the entry before): it would be
believed if it also named a slow rate. The released control returns to the largest gain
(an assumption about a radio); the rails are the ADC's. No float chain in the loop.

**Open**
- The cycle-exact schedule of the decision, now with the verdict's second bit: when
  `signal()` may arrive in clocks, and that the rule changes at the next sample.
- R1: the rule against captures (how often a clipping burst that is not a frame, how
  often a stronger frame over a slow one).
- As before: the stream's 12 of 10 000 at 24 Mb/s in AWGN above 30 dB; the `dc` row
  −10 dBFS before the gain at 25 dB.

## 2026-11-22 · G0 + model gate · the decision's schedule in clocks (part d step 3, first deliverable)

ADR 0008, decision 4: "the cycle-exact schedule, with the energy ring's margin and
`det_a`'s latency in it, is the first deliverable of part d step 3, before any RTL of the
decision engine". This entry is that schedule. No RTL, and no change to what the model
decides.

**What it is.** `radio_phy::rx_decision::run_schedule` makes every decision of
`RxFrontFixed` again from memories *as they stand in the clock each word is read*: the
history (512 words, one write port, two read ports) and the energy ring (81 words) are
written a sample at a time on the clock grid, and the schedule says in which cycle each
word is read. A word read after it was overwritten or in the cycle that overwrites it, a
read port used twice in a cycle, or a result registered after its deadline is an error.
The gate holds its decisions and their sums to the model's, bit for bit.

**G0: the clocks.** Counts are from cycle to cycle: a block with latency k and its input
in cycle X shows its registered output in cycle X + k. (The RTL headers count clock edges
after the edge that takes the input, one less: `ltf_corr`'s 14 is 15 here, the CORDIC's
17 is 18, the NCO's 3 is 4.) Cycle Y(n) is the one in which sample n of the DC blocker's
output is at the history's write port and at detector A's input; samples are at least R
cycles apart. With the NCO path D samples behind (ADR 0006, decision 3):
- the acceptance at model sample n is a registered strobe in cycle
  a = Y(n + D) + 5 (`rx_latch` and `nco`, as `tb_latch` requires) + 15 (`ltf_corr`) + 3
  (the search: square, running sum, comparison — an allowance for step 2);
- the result is applied at model sample n + L: the run counter of `det_a` is cleared in
  the cycle sample n + L is in its last stage, so the result is due as a register's output
  in cycle Y(n + L) + 4 − 1, and in any case inside that sample's R cycles (the hand-off
  and the gain's hold start with it: a slower, serial `det_a` does not move the deadline
  past the sample);
- with samples exactly R apart: (L − D)·R − 23 + 3 cycles. **460 at R = 8, D = 4,
  L = 64.** D = 4: `rx_latch`'s contract is D·R ≥ 24 with a register for the CORDIC's
  arbiter, which D = 3 meets with nothing to spare.

**G0: the schedule** (cycles after the strobe; w = GI − B, F the fold of the decision's
correlator):

| Cycles | What | Reads |
|---|---|---|
| 0 … w | the grid: the energies at imax … imax + w, oldest first; T1 is the last that keeps 7/8 of the maximum | ring, one a cycle |
| w + 2 | T1 registered (the word, the comparison) | |
| c = w + 3 … c + 95 | final coarse sum: product i from y(T1 − 160 + i) and y(T1 − 144 + i) at E bits, one a cycle on one complex multiplier | ports 0 and 1 |
| c + 99 | the sum registered (the words 1, narrowed 1, the product 1, the accumulator 1), the CORDIC asked; a latch asking in the same cycle goes first and the decision asks again in the next | |
| g + 1; g + 19; g + 20 | the sum at the CORDIC's input (g: the cycle of the grant; the arbiter's register); the coarse angle; the step | |
| r = g + 20 … | y(T1 + m), m = 0 … 126 + w, through a second NCO into the decision's correlator, one a cycle; after each sample that completes a window to be correlated (m = 63 … 62 + w, 127 … 126 + w) the stream waits F − 1 cycles | port 0 |
| f = c + 96 … f + 175 | fine sum on the same multiplier: product i from y(T1 − 28 + i) in cycle f + 2i and y(T1 + 36 + i) in the next | port 1 |
| f + 179; + 19; + 2 | the fine sum registered and the CORDIC asked; its angle; the resolved CFO | |
| last read + 5 | the last sample out of the NCO, at the correlator (memory 1, NCO 4) | |
| + F + 7 | its correlation (`ltf_corr`'s stages with F in place of 8) | |
| + 3 + 1 + 2 | the squares, the sums, the two comparisons | |
| + 1 | **the result registered** | |

Without a wait at the CORDIC: **8·w + 268 cycles at F = 4** (the fine sum's branch ends at
w + 300 and is the longer one only below w = 5). Words read: port 0 96 + 127 + w, port 1
96 + 176, the ring w + 1.

| | w = 8 (back-off 400 ns) | **w = 12 (200 ns, the default)** | w = 16 (none) |
|---|---|---|---|
| cycles, F = 4 | 332 | **364** | 396 |
| spare of 460 | 128 (28 %) | **96 (21 %)** | 64 (14 %) |
| cycles, F = 8 | 396 | 460: none to spare | 524: does not fit |
| history words to spare (of 512), at least | 138 | 130 | 121 |
| ring words to spare (of 81) | 9 | 5 | 1 |

A latch that asks for the CORDIC in the cycle the coarse sum does costs one cycle; one
that meets the fine sum costs nothing above w = 4 (that branch has 52 cycles to spare at
w = 12). On a grid of exactly 8 cycles a sample the stream's own latches (5 cycles after
their sample) can only meet a decision's requests when w is a multiple of 8.
*(Corrected 2026-11-22, step 3a's review: the latch asks 4 cycles after its sample, and
meets a decision's requests when w is 7 more than a multiple of 8; see that entry.)*

**Which counts are whose.** The stages of blocks that exist are theirs: the memory (1),
`cordic` (18), `nco` (4), and the correlator's are `ltf_corr`'s (F + 7). The others are
allowances for RTL not yet written, none through synthesis: the search's 3, the
multiplier's 3 with its accumulator (`nco`'s product alone, from flip-flops, routed with
0.9 ns to spare), the arbiter's 1, the squares' 3, the sums' 1, the comparisons' 2. A
stage more in any of them is a cycle more; 96 cycles are what absorbs that at w = 12.

**What the schedule found against the ADRs' estimates.**
1. **The write does not take a read slot.** ADR 0006's formula stretched every read by
   R/(R − 1) for the history's write. The wrapper as built and gated (`ram_1w2r`,
   `memory.md`) has its own write port: a read is only illegal at the address being
   written, and the decision reads words at least 60 samples old. ADR 0008's "about 406
   clocks, 13 % of slack" by that formula is 364 of 460, 21 %.
2. **The rotation is 127 + w samples, not 128 + w.** The model rotates one more
   (`rot` has 128 + w entries) and no sum reads it.
3. **Two tests of the model are always true at an acceptance** and need no hardware: the
   grid's `p < deadline` (the acceptance is at a position j < deadline with
   imax + w ≤ j − 63) and `kc + HISTORY > n` (n − kc ≤ 349 + 2·w). The model keeps both.
   Of the `checked_sub` cases only T1 < 160 (a stream that begins inside a frame) can
   happen; the hardware needs a saturating sample count for it.
4. **The ring is read oldest first.** At w = 16 it has one word to spare; read newest
   first (the order the model's search runs in) the oldest energy is gone before its
   turn.
5. **F = 8 (16 multipliers in place of 32) has no cycle to spare at w = 12 and does not
   fit at w = 16.** ADR 0008's choice of F = 4 stands on the count as well as on its
   formula.
6. A decision that ends early (no coarse window in the stream, a failed rule) is given
   its whole schedule here; the RTL may answer sooner.
7. **ADR 0008 counted D = 5 and a budget of 464;** with `det_a` as it is the budget is
   460 at D = 4 and 452 at D = 5. A serial `det_a` (R0-08c, then ADR 0008's option C)
   needs D = 5 if its event comes more than 12 cycles after its sample (the latch's
   contract D·R ≥ that latency + 20).

**Gate.** `crates/radio-phy/tests/g2_rx_decision.rs`, eight tests, and four unit tests
(`rx_decision::tests`, `rx_front_fixed::tests`). It is a model gate, as `g2_rx_handoff`
is: no reference from outside the project. References: the decisions and their sums are
`RxFrontFixed::push`'s (`SampleTrace::accepted`, `sums`, new; `decide` is gated by
`g2_rx_front`); the cycle counts, the budget and the memories' margins are worked by hand
from the table above; the trace's energy is checked against the sum of the squared
correlator outputs of the same trace, and an acceptance's deadline against the events.
- `the_schedule_makes_the_models_decisions`: twelve scenes (frames at 30, 6 and 2 dB; a
  strong short-training fragment and a noise burst before a weaker frame; frames under a
  tone of their own power; no back-off, with and without failed candidates and under the
  tone; back-offs of 400 and 50 ns; frames whose second long symbol is negated; a stream
  cut 40 samples into a frame): every acquisition and the five sums of every decision.
- `each_way_out_of_a_decision_is_taken` (no coarse window in the stream; both rules
  failed; the confirmation alone; accepted — no scene fails the coherence alone, and the
  rules' comparison has its own unit test), `a_decision_ends_at_the_clock_the_schedule_says`
  (the counts above, the words read on each port),
  `the_latch_goes_first_at_the_cordic_and_costs_a_clock` (a latch every 4 samples at each
  of its 32 phases; the stream's own latches under a tone, met without back-off and not
  with the default; w = 4, where the fine sum's wait counts; no cycle to spare and one
  wait: late; a latch in every cycle: late),
  `the_memories_hold_what_the_schedule_reads` (the margins; one word fewer and the read is
  stale, in the memory named; a read in the cycle that overwrites),
  `idle_clocks_between_samples_only_add_slack` (the strobe's cycle and the budget with
  the testbenches' idle pattern), `what_does_not_fit_is_refused` (F = 8 with one wait;
  R = 6; D = 17; L = 51; a serial detector's deadline; a decision that ends early),
  `the_models_trace_names_the_energy_and_the_accepted_maximum`.

Seen to fail first: against a module that returned no decision and a length of 0, five of
the first six tests failed and the sixth passed on nothing (it now requires decisions).
The first real model then failed the hand count by 3 cycles: the hand count had the
rotation's last sample correlated, the model had one sample more rotated than any sum
reads (finding 2).
Command: `cargo test -p radio-phy --test g2_rx_decision` — 8 passed;
`cargo test -p radio-phy --lib` — 5 passed.

**Mutations** (each applied to `rx_decision.rs`, the gate and the unit tests run, the
file restored with `cp` and `touch`): 61, of which 59 fail. They cover the grid (order,
first or last, the rule, the reads' cycles and port), each sum's window, lag, port and
read cycles, the rotation's start, waits and phase, the CORDIC's priority and each stage
count, the stream's own latches a cycle either way or left out, the strobe and the
deadline, the memory's rule in the overwriting cycle, the ports' check, and each field of
the result. The two that pass: the ring written in the strobe's cycle instead of the one
before (the margin does not depend on it: nothing to observe), and a fallback for a
decision with a coarse window and no fine one, which cannot happen (removed). Seven more
on the model's side (`confirmed`, the trace's energy and maximum): all fail.

**Independent review (fresh agent in its own worktree; the code, the ADRs and the RTL
headers, not the conclusions).** The schedule is sound in structure: a simulation of its
own (memories of 512 and 81 words addressed modulo their depth, reads at the cycles of
the table) agreed with `run_schedule` and the model in 126 configurations (three scenes,
w from 1 to 16, D = 3 to 5, with and without idle clocks): every word, sum, acquisition,
end, wait, budget and least depth. `scripts/check.sh` green on the change, the vectors
regenerated without a difference. It confirmed that `ram_1w2r` has no write slot to wait
for (finding 1), that the rotation's last sample and the two tests of finding 3 are
dead, the ring's and the history's margins, and the deadline against `det_a` as built.
Found and corrected:
- *the counts mixed two conventions.* The first version took `ltf_corr`'s 14, the
  CORDIC's 17 and the NCO's 3 as cycles; they are edges after the taking edge, one less.
  With that, one register for the arbiter and a stage more for the multiplier (its
  judgement from `nco`'s routed slack) the count went from 359 of 461 to 364 of 460, and
  "F = 8 fits by 6 cycles" to "none to spare". Every count is from cycle to cycle now and
  the module says so;
- *the read cycles were not tied to the result's:* a read could be moved by hundreds of
  cycles and the reported end stayed. Every time is now taken from the memories' own
  record of the reads;
- *the stream's own latches never met a decision* in the gate (their cycle and the
  decision's are 4 apart modulo 8 at w = 12): the tone scene without back-off, where
  they do;
- the ring had no port and its reads no cycle that mattered; the error did not say
  which memory; the history's bound in the test was one short at w = 7 and 15 (a scene
  at w = 15 added); the deadline let a slow detector push the result past its sample; a
  comment said no scene fails one rule alone (the confirmation alone does); the trace's
  deadline was not checked.
Of its 121 mutants 32 passed the first gate; the corrected one fails all it listed as
not equivalent but the ring's write cycle (above).
Noted by it and left: `hw/Makefile`'s latch gate does not run D = 4 at R = 8;
`DecisionTiming` does not check the latch's contract; the file is named `g2_` and is not
a fixed-point budget.
Not checked by it: synthesis or timing of any stage; the macro's access time; R other
than 8 beyond the probes; `FixedRxConfig` off its defaults; whether three stages are
enough for the search.

**What this is not.** Not RTL and not a proof of timing: the allowances are stage counts,
and the squares (54 bits), the comparisons (about 60) and a 12 × 12 complex product behind
a memory's output have not been synthesised. One clock (R = 8) and samples never closer
than R. The schedule of the hand-off (the DC estimate, the replay, when the decoder's
verdict may arrive) is not in it.

**Open (for the RTL of steps 2 and 3)**
- Detection events delayed into the search's timeline, tagged as the latch's results
  are: where `opened_by` and the deadline live.
- A saturating sample count for T1 < 160; the w correlations of the first symbol kept
  64 samples for the coherent sum (about 16 × 54 bits); a reset in the middle of a
  decision (the memories keep their contents).
- L above 63 + w is not lossless in the model, and by the reviewer's probe the ring has
  no word to spare at L = 80.
- The latch gate at D = 4, R = 8; the hand-off's own schedule and the verdict's.

## 2026-11-22 · G0 + G3 · R0-08d part d, step 2: the LTF search (`rx_search`)

**Block.** `hw/rtl/rx_search.sv`; golden: `RxFrontFixed::search_step` with the search control
of `push` step 1 (open, extend) and of `apply_pending` (the acquisition closes the search).
Gate: `make -C hw search` on the chain dc_block → det_a → rx_latch → nco → ltf_corr →
rx_search (`hw/tb/search_chain.sv`), as the top level will wire it. The decision engine
(step 3) does not exist: the vectors say at which sample an acquisition is applied, as they
do for `det_a.clear` in the latch gate.

**G0: what it computes** (w = GI − B, the parameter `W`, 1 … 16; L the decision latency)
- |c|² of each correlator output (K = 20 bits a component, so 2·K bits unsigned), the
  energy e(j) = Σ of the w squares from position j on (2·K + 4 = 44 bits), as a running
  sum: plus the new square, minus the one w back. Exact, so equal to the model's fresh sum.
- The energy ring: 64 + GI + 1 = 81 words of 44 bits through `ram_1w1r`, e(j) at address
  j mod 81, with a read port for the decision (the schedule's grid: imax … imax + w, oldest
  first, one a cycle from the strobe's cycle on).
- The search's state in counts of its own samples, no absolute numbers in any comparison:
  `wait` (150 + w at the opening event, down to 0: position j has reached `first`), `left`
  (389 + w at every event; 0: j + 1 has reached the deadline, the search closes after this
  sample), the running maximum with its age, the decision in flight (L samples from the
  acceptance, counted here).
- Per sample, in the model's order: the event (open, or the deadline moved); the position
  (maximum, acceptance when the maximum is 63 + w positions old); the end of a decision
  in flight (an acquisition closes the search, also one opened at this very sample).

**G0: the timeline.** The search lives on the NCO path's samples, `D_SAMPLES` behind the
detector. `rx_latch` gains `out_event`: the event flag of the sample it emits, kept by the
sample's tag (the detector's flag is there 4 clocks after the sample, the emission D
samples after it: inside the latch's own contract). From the emission the flag and the
sample's tick go down a shift register of `PATH_DELAY` = 19 clocks (`nco` 4, `ltf_corr`
15, cycle to cycle) and meet the correlator's output; a simulation check stops the run if a
correlator output and a tick do not coincide. Events before the first correlator output
(the first 127 samples) open the search as in the model: the tick does not depend on the
correlator.

**G0: clocks** (the schedule's allowance of 3, cycle to cycle from the correlator's
output in cycle C): the squares registered for C + 1; the energy for C + 2, at the ring's
write port in that cycle; the comparison and the state for C + 3, the cycle of the
acceptance strobe: a = Y(n + D) + 5 + 15 + 3, as `rx_decision` assumes. Nothing of it is
through synthesis yet: two 20 × 20 squares and their sum in one clock, a 44-bit sum of
three, a 44-bit comparison with the control behind it.

**G0: the interface to the decision (step 3).** Strobe `acc_valid` with: `acc_n`, the
sample of the acceptance, and `acc_imax`, both sample numbers modulo 2^9 (the history's
depth: its addresses); `acc_lapped`, whether the maximum's position is 512 or more;
`acc_ring`, the ring address of e(imax); `acc_emax`; `acc_opened`, the opening event's
sample modulo 2^9 (a search under a tone stays open without bound: the number is a tag,
not an age). Back: `acquired`, a strobe from the cycle of `acc_valid` to the cycle before
the one in which the search takes its own sample n + L (in the detector's timeline the
result is due D samples and 20 clocks earlier than that); no strobe: not acquired.
- **T1 < 160 is the decision's test, from `acc_lapped`** (added after the review). The
  model gives no decision when the first symbol is less than 160 samples into the stream
  (`checked_sub`; the schedule's open item "a saturating sample count"). While
  `acc_lapped` is 0, `acc_imax` is the position itself and T1 = imax + k can be compared
  with 160; step 3 owns the comparison.
- **The deadline is not handed over.** `Accepted::deadline` has no use in hardware (the
  schedule's finding 3); it lives in `left` and is gated through `searching` per sample.
- **`pending.is_none()` needs no hardware when L ≤ 63 + w.** After an acceptance the next
  maximum starts a position later and cannot be 63 + w old before sample n + 64 + w, which
  is after n + L. An elaboration check requires L ≤ 63 + W; a simulation check stops on an
  acceptance with a decision in flight. (Beyond that bound the model itself reads energies
  that its ring has dropped: the open item of the schedule's entry.) The maximum is
  therefore always exactly 63 + w old at an acceptance, which is what keeps e(imax) in the
  81 words.

**Changed besides.** The generated package gains the search's constants (`SEARCH_OFFSET`,
`SEARCH_LEN`, `SEARCH_W`, `DECISION_LATENCY`, `HISTORY`, `GI_LEN`, `LTF_SYMBOL_LEN`).
`rvec`'s latch scenes moved into a function the search shares; `hw/vectors/latch.txt` is
byte for byte the same. The latch gate now also runs D = 4 at R = 8, the schedule's
default (0 mismatches; the item noted in the schedule's review).

**Vectors** (`rvec search`, `hw/vectors/search.txt`): per sample x, the acquisition applied,
the event, `searching()` after the sample, the energy completed at it and the accepted
candidate (imax, emax, opened by), from `push_traced`; 20 segments and 24 011 samples for
w = 12 and 16, 19 and 22 511 for w = 8 (a segment names its w; a build runs those of its
`W`).
- The eleven scenes of the latch gate.
- A tone burst, then silence: equal (zero) energies after a maximum.
- Two bursts placed, by shift and seed, so that an event falls on a search's last position
  (the deadline moves instead of closing), and on the sample after its close.
- Lone bursts over noise chosen by seed: an acceptance at a search's last position; a
  maximum at its first; a larger energy just before the first.
- A frame with a tone 10 dB above it beginning in its data, placed so that an event falls on
  the sample the acquisition is applied at. (The latch gate's frame under a tone of +3 dB
  does not acquire at a back-off of 400 ns.)
- The reviewer's scene (below): a bare long training field between two tones, placed so
  that the acquisition closes a search opened by an event at its very sample. Not at
  w = 8, where no placement tried acquires.
- The long symbol's signs at full scale.
`rvec` counts sixteen cases per w and refuses to write the file if one is missing (the
reviewer's scene is required at w = 12 and 16): events before the first correlator output
(65), events in an open search, acquisitions (9 / 10 / 7 at w = 12 / 16 / 8), failed
candidates (67 / 62 / 64), searches closed by their deadline (7 / 7 / 6), the placed cases
above (1 to 5 each), maxima below and above position 512 (33 and 43 / 30 and 42 / 30 and
41), second acceptances in one search (53 / 48 / 51).

**Evidence** (`make -C hw search`: five builds, fifteen runs; commit c0c64aa)
| Build | Runs | Compared in each | Mismatches |
|---|---|---|---|
| D = 4, W = 12 | R = 8, 11, 16 | 24 011 samples, 21 251 energies, 76 acceptances, 988 ring words | 0 |
| D = 4, W = 16 | R = 8, 11, 16 | 24 011, 21 171, 72, 1224 | 0 |
| D = 4, W = 8 | R = 8, 11, 16 | 22 511, 19 965, 71, 639 | 0 |
| D = 3, W = 12 | R = 8, 11, 16 | as the first | 0 |
| D = 5, W = 12 | R = 8, 11, 16 | as the first | 0 |

- Seen to fail first: against a module with the ports and no output, every segment failed
  (0 energies and 0 strobes of 19 889 and 22 511, the first vector set). The RTL then
  passed at its first run, which is why the mutations and the review below matter more
  than usual.
- Exact latencies, in clock edges after sample n + D: the energy 22, the strobe 23 — the
  schedule's Y(n + D) + 5 + 15 + 3. (Constants of the testbench; nothing derives them from
  `DecisionTiming`.)
- Per sample: `searching`, the acceptance and its six fields (`acc_n`, `acc_imax` and
  `acc_opened` modulo 512, `acc_lapped`, `acc_ring` = imax mod 81, `acc_emax`).
- After every acceptance the testbench reads the ring as the schedule does (imax … imax + w,
  one a cycle from the strobe's cycle on) and requires the model's energies: at W = 16 the
  ring has the one word to spare the schedule counted, with the real write clock.
- Samples every R clocks plus an idle clock after every 5th and two after every 13th; idle
  inputs carry garbage.
- Before each segment two one-clock resets with state in flight: in the clocks in which the
  search takes an accepted sample (19 … 24 clocks after it, in turn; 18 a run at W = 12),
  and between an acquisition's strobe and the search's own sample of it (8 a run). The
  first version reset 8 clocks after a later sample and three reset mutations passed
  (`p_valid`, `e_valid`, `acc_valid`); the second kind came from the review.
- Registers without a reset, the squares' delay line and the ring start from random values
  (`+verilator+rand+reset+2`).
- `acquired` delayed in a copy of the chain (D = 4, W = 12, R = 8): by 50 clocks 0
  mismatches; by 51 (the cycle the decision ends) and by 52 the run stops on the RTL's
  checks.

**Mutations** (each built from scratch in a private copy of `hw/`, D = 4, R = 8, both W;
the numbers are mismatches, "stopped" a simulation check of the RTL; the table is the third
round, on the gate as committed): 63, of which 58 fail.
| Mutation | W = 12 | W = 16 |
|---|---|---|
| im square from re | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| sum never subtracts | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| sum subtracts one square early | 21727 | 21656 |
| first energy one square early | 43303 | 43378 |
| first energy one square late | 43244 | 43319 |
| energy keeps 32 bits | **passes** | **passes** |
| energy keeps 31 bits | 38 | 50 |
| ring one word short | stopped: ring read and written at one address | stopped: ring read and written at one address |
| ring address not advanced at the wrap | stopped: ring read and written at one address | stopped: ring read and written at one address |
| ring written a cycle late | 2 | 2 |
| first position one early | 27 | 32 |
| first position one late | 16 | 27 |
| deadline one early | 15 | 15 |
| deadline one late | 12 | 10 |
| every event restarts the first position | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| only the opening event sets the deadline | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| the last of equal energies | 3 | 3 |
| accepted one position early | 169 | 161 |
| accepted one position late | 157 | 153 |
| accepted only at the exact age | **passes** | **passes** |
| maximum kept after an acceptance | stopped: acceptance with a decision in flight | stopped: acceptance with a decision in flight |
| maximum kept across searches | 6 | 15 |
| decision ends a sample early | 25 | 25 |
| decision ends a sample late | 9 | 10 |
| acquisition does not close | 706 | 686 |
| every decision closes | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| an event survives the acquisition | 18 | 16 |
| an acquisition closes only a search open before the sample | 9 | 8 |
| acc_lapped is the count's wrap at the acceptance | 9 | 8 |
| wrap flag set at the first position | 33 | 30 |
| wrap flag not reset | 33 | 30 |
| acquired flag not cleared | 104 | 190 |
| deadline closes in spite of an event | 8 | 10 |
| no acceptance at the last position | 2 | 1 |
| opened_by follows every event | 75 | 72 |
| acc_imax is the current position | 76 | 72 |
| acc_ring is the write address | 76 | 72 |
| acc_emax is the current energy | 73 | 69 |
| acc_n one late | 76 | 72 |
| maximum's position one late | 76 | 72 |
| maximum's ring address one late | 76 | 72 |
| state a cycle early | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| event a cycle off the tick | **passes** | **passes** |
| PATH_DELAY 18 | stopped: sample without its correlator output | stopped: sample without its correlator output |
| ticks not reset | stopped: sample without its correlator output | stopped: sample without its correlator output |
| p_valid not reset | 10018 | 9279 |
| np not reset | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| e not reset | 22315 | 22467 |
| e_valid not reset | 9492 | 5577 |
| ring address not reset | stopped: ring read and written at one address | stopped: ring read and written at one address |
| npos not reset | 152 | 144 |
| jpos not reset | 93 | 94 |
| open not reset | 3236 | stopped: `acquired` without a decision |
| busy not reset | **passes** | **passes** |
| acq_seen not reset | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| best_v not reset | **passes** | **passes** |
| out_valid not reset | 3978 | 3061 |
| acc_valid not reset | 2 | 1 |
| latch: event read one tag late | 114 | 114 |
| latch: event written one tag late | 612 | 1181 |
| latch: event of the entering sample | stopped: `acquired` without a decision | stopped: `acquired` without a decision |
| chain: the detector's event undelayed | 180 | 182 |
| chain: acquired never | 706 | 686 |

The five that pass:
- *energy keeps 32 bits*: **a gap of the gate.** The largest energy in the vectors has 32
  bits (31 kept: mismatches). The chain cannot be driven higher: the correlator's largest
  output over full-scale inputs is 108 486 a component (`ltf_corr`'s `matched` segment),
  38 bits of energy at W = 16, and in the chain the detector's events turn the NCO and the
  match is lost. The 44 bits are the bound for K = 20-bit inputs, by argument only; the
  reviewer's masks of the squares and of the comparison at 32 bits pass as well.
- *accepted only at the exact age*, and the age's saturation (removed from the RTL after it
  passed the first round): equivalent. The age is read only while a maximum is held, and a
  maximum is accepted the sample it is 63 + W old.
- *event a cycle off the tick*: equivalent in this chain. `rx_latch` holds `out_event` from
  one emission to the next, so the flag is the same a cycle later.
- *`busy`, `best_v` not reset*: no output changes (the reviewer's analysis as well): a stale
  decision in flight only matters through a remembered `acquired`, which is reset; a stale
  maximum is dropped at the next opening. Both resets stay, for a defined state.

**Independent review (fresh agent in its own worktree; the code, the model and
`rx_decision`'s module text, not the conclusions), on d0fba2e.** No input found on which
`rx_search` or `rx_latch.out_event` differs from the model: its own derivation of the
counters and of the dead condition; a generator of its own over `push_traced` (random
bursts, frames whole and cut, frames under tones, chopped preambles, random idle clocks):
W = 1, 2, 5, 12, 16 at D = 3, 4, 5 with L = 20, 64, 71, 75, 79 in nine sets of 35 scenes,
and W = 2 … 16 at L = 64 and at L = 63 + W, all 0 mismatches; `out_event` at D = 1 to 14
(flag memories of 4, 8 and 16). Of its 100 mutants the gate of d0fba2e killed 61. Found
and corrected:
- *a reset between `acquired` and the search's sample of the result was never made.*
  "`acq_seen` not reset" passed, and I had recorded it as equivalent: it is not (the
  remembered strobe closes the next search at its first failed candidate). The second
  in-flight reset above; the mutant now stops the run.
- *"also a search opened at that very sample" was not in the vectors.* My counter took any
  event at the acquisition's sample, and in the scene the search was already open. Its
  scene and a counter for the case itself; "an acquisition closes only a search open
  before the sample" now fails (9 and 8 mismatches).
- *`acquired` in the cycle the decision ends was lost without a word* (51 clocks late in
  its sweep: 226 mismatches and no `$error`). Unreachable on the schedule; the header now
  names the last legal cycle and a check stops the simulation there.
- *T1 < 160 could not be told from numbers modulo 512* (13 of 228 acceptances in one of its
  sets had imax < 160): `acc_lapped`.
- The journal's entry had G0 only at that commit (the evidence came a commit later); the
  testbench's header overstated the junk samples in flight.
Noted and left: the energy's upper bits (above; its proposal: a bench of the block alone,
or narrower widths with a stated bound); the latencies 22 and 23 are typed constants; the
RTL refuses W = 0, L = 0 and L above 63 + W, which the model accepts; `lint` covers the
default W and D only (the gate's builds cover the others).
Not checked by it: synthesis or timing; R below 8; `FixedRxConfig` off its defaults; a
reset of `rx_search` alone; the decision engine.

**Timing probe** (Vivado 2024.2, out of context, KV260 part, 6.25 ns, `tools/syn/ooc_probe.tcl`
on the build server, sources at c0c64aa; excerpt appended to
`docs/gates/reports/rx_front_timing_ooc.txt`): **+3.05 ns**, 512 LUTs (129 as the ring's
memory), 410 registers, 2 DSP blocks; the worst path is the energy's comparison into the
maximum's enable. The script constrains no input, so that figure does not time the squares;
with an input delay of 0.5 ns on every input (a copy of the script on the server) the
squares are the worst path at **+1.82 ns**. The three cycles of the schedule's allowance
hold on this part. Not run: the open ASIC flow.

**Not covered**
- Energies above 32 bits (above).
- In the committed vectors: `L` other than 64, `W` other than 8, 12, 16 (the reviewer's
  runs covered both); `PATH_DELAY` other than 19.
- R below 8 (the correlator's limit) and clock patterns that remove clocks.
- A search opened at an acquisition's sample at W = 8.

**Open (for step 3)**
- The decision engine's own sample count in the detector's timeline must agree with
  `acc_n` (both count from reset, modulo 512): the top level's gate.
- `acc_opened` is nine bits of the opening event's sample; `FixedAcquisition::detected_at`
  as a full number needs a wider count at the top level if anything uses it.
- The energy's upper bits: a bench of `rx_search` alone driven over the full range of the
  correlator's output, or the widths narrowed to the taps' bound (38 bits), or a formal
  property (G4). The founder's choice at the review of this PR.

## 2026-11-22 · G0 + G3 · R0-08d part d, step 3a: the CORDIC's arbiter (`cordic_arb`)

The first piece of the decision engine: the front has one CORDIC, the latch and the decision
both need it, and until now it sat inside `rx_latch` (the open item of part d step 1).

**G0.** `hw/rtl/cordic_arb.sv`: the CORDIC (`cordic`, unchanged; the angles are the model's
`cordic_angle`) behind an arbiter with one register. Requester a, the latch: a pulse, always
taken (ADR 0006: the latch first). Requester b, the decision engine: holds its request and
its input until `b_grant`, which is every cycle the latch does not ask; a decision that
meets a latch asks again in the next cycle. The owner travels beside the CORDIC's stages;
`a_valid` or `b_valid` marks the angle 18 clock edges after the edge that takes the request:
the schedule's g + 19 (`rx_decision`: the arbiter's register 1, the CORDIC 18, cycle to
cycle).

**`rx_latch`** asks through it (`rq_valid`, `rq_re`, `rq_im`; `a_valid`, `a_angle`). Its
contract is now D_SAMPLES·R ≥ 24 (the sample periods between a sample and its emission
must add up to 24 clocks): D = 3 at R = 8 and D = 4 at R = 6 with nothing to spare; the
schedule's own D = 4 at R = 8 has a sample. The edge was probed with the testbench's
idle pattern at one clock a sample: D = 18 (23 clocks in the shortest span) stops on
`CHECK_TIMING`, D = 19 (24) passes.

**Gate** `make -C hw cordic_arb` (`hw/tb/tb_cordic_arb.cpp`) on `hw/vectors/cordic.txt`:
every request must get the model's angle of its own input on its own valid, exactly 18
edges later, and `b_grant` must be "b asks and a does not" in every cycle. Phases: a alone
back to back; b alone back to back; both at random for 20 000 cycles, b holding its input
while it waits; a in every cycle for 200 with b waiting, then released; a reset with
requests in the pipeline (nothing comes out), and requests after it.
- Seen to fail first: against a module with the ports and no output, 0 angles and 18 662
  mismatches. The first real version then failed 7310 times: the owner was a stage short
  of the CORDIC (an angle on the other requester's valid whenever the two alternated).
- Result (commit 8569271 and its review fixes, squashed into the PR of this entry): 7476 angles for the latch, 8805 for the decision, 4139 cycles with
  both asking, 0 mismatches.
- The latch gate through the arbiter: five runs, 0 mismatches. The search gate: fifteen
  runs, 0 mismatches.

**Mutations** (each built from scratch in a private copy of `hw/`; mismatches in the arbiter's
gate, and in the latch gate at D = 3, R = 8, where the decision never asks): 14, all fail
in at least one.

| Mutation | `cordic_arb` | latch |
|---|---|---|
| b before a | 4139 | passes |
| b's input when both ask | 3046 | passes |
| im from re's choice inverted | 14568 | 20013 |
| grant under a | 3703 | passes |
| grant never with a idle | 14085 | passes |
| valid only for a | 8805 | passes |
| valid not reset | 1 (after the testbench's change below) | passes |
| owner a stage early | 7310 | stopped by `CHECK_TIMING` |
| owner always a | 8805 | passes |
| no arbiter register (valid) | 39874 | stopped by `CHECK_TIMING` |
| latch: request a cycle late | — | stopped by `CHECK_TIMING` |
| latch: im request from re | — | 20541 |
| latch: request at every event | — | 12192 |
| chain: the latch takes b's answers | — | stopped by `CHECK_TIMING` |

- "valid not reset" passed the first testbench, whose reset came with the inputs idle: a
  request at the inputs in the reset's own cycle is now part of it.
- A mutant that never grants hung the first testbench (it waited for the grant without
  a bound); the wait is four cycles now and an error after them.
- The mutants on the decision's side pass the latch gate, as they must: nothing asks on
  that side until step 3b.

**Pre-PR review (fresh agent in its own worktree; the code, `rx_decision` and the ADRs).**
The arbiter agrees with the schedule on the decision's side (who wins, one cycle a
collision, the angle in g + 19), and the contract's 24 is exact (its probes: 23 clocks stop,
24 pass, at one and at two clocks a sample). Found and corrected:
- *the schedule model had the latch ask a cycle late.* `rx_decision` put the stream's own
  latches 5 cycles after their sample; `rx_latch` asks in the event's own cycle, 4 after
  (as it has since step 1: its request is combinational on the event). No decision's value
  depends on it, but which decisions wait a cycle does, and step 3b will be held to those
  cycles. The model follows the RTL as built: `own` is `det_latency` cycles after the
  sample. In its gate the stream's latches now meet a decision's requests at a back-off of
  50 ns (w = 15: 8 coarse and 9 fine waits in the tone scene) and at neither 0 nor 200 ns;
  the first version had them meet without back-off. `cargo test -p radio-phy --test
  g2_rx_decision`: 8 passed.
- The texts: `rx_latch`'s count of the 24 mixed two conventions; D = 4 at R = 6 has no
  clock to spare either (the header and the Makefile said otherwise); ADR 0006's "≈ 23
  clocks" has a dated note; the arbiter's header now says that a latch in every cycle
  starves the decision and that both sides share the reset.
Its mutants: owner from the decision's request 4139, owner a stage late 8246, the CORDIC's
valid chain not reset 1160; two on the reset's own cycle pass (`b_grant` gated with the
reset; the decision alone taken during a reset): the contract above, not a gate.
Not checked by it: synthesis (the path from the event through the request to `b_grant`
and the input's multiplexer); a reset longer than a clock.

**Open**
- A request of the decision in a reset cycle is not defined beyond "dropped": step 3b's
  engine shares the reset.
- The decision's side is driven by the testbench only; its first real user is step 3b.
- `docs/gates/silicon_probe.md`'s figures for `rx_latch` include the CORDIC it no longer
  holds; not rerun.

## 2026-11-22 · G0 · R0-08d part d, step 3b: the decision's datapath (`rx_decide`)

**Block.** `hw/rtl/rx_decide.sv` with `hw/rtl/ltf_corr1.sv` (the one-symbol correlator);
golden: `RxFrontFixed::decide` for the values (`SampleTrace::t1`, `sums`, the acquisition
`push` returns), `rx_decision::run_schedule` for the cycles (the two grants of the CORDIC,
the rotation's first read, the result's cycle). Gate: `make -C hw decide` on the chain of the search's gate
with the decision behind it and the loop closed: `det_a.clear` and `rx_search.acquired` come
from the decision, no longer from the vectors.

**G0: what it holds**
- The history: 512 words of 2 × 13 bits through `ram_1w2r`, y(n) at address n mod 512,
  written in cycle Y(n).
- One complex multiplier with two accumulators (the coarse and the fine sum: products of
  samples narrowed to E = 12 bits, half to even, 34-bit sums as the CORDIC takes them).
- A second `nco` (the phase from 0 at each decision, the step the coarse angle's) and the
  one-symbol correlator: 64 taps, the Hermitian fold of `ltf_corr` without the T1 + T2
  sum, 32 multipliers over F = 4 clocks, the full sum out (Z + T + 7 = 27 bits).
- The first symbol's w correlations kept for the second's (w × 2 × 27 bits); three squared
  magnitudes a pair (54 bits) into the confirmation and the coherence (62 bits each:
  2 · 27 + 8); the energy of the 128 rotated samples (31 bits); the two rules as
  2·x ≥ E_L·energy in two stages (the difference, then its sign), E_L the taps' energy
  from the generated package (an elaboration check holds it to 20 bits).
- The CFO: coarse = −(angle << 2); the fine angle is the lag-64 step itself; the residual
  is the difference's low 16 bits, signed; the word handed on is coarse + residual (the
  coarse weight is 0, ADR 0007: no multiplier).

**G0: the cycles** are the schedule's table (`rx_decision`), with nothing added: the grid
in the strobe's cycle and the w after it, T1 registered at w + 2, the coarse sum's reads
from w + 3 on both ports, its request at c + 99, the fine sum behind it on port 1, the
rotation from g + 20 on port 0 with three cycles of wait after each sample that completes a
correlated window, the result registered 8·w + 268 cycles after the strobe when nothing
waits (from w = 5 up; below, the fine sum's branch is the longer one: 304 at w = 4). The
gate holds four cycles of every full decision to `run_schedule`'s, with the testbench's
own clock pattern given to the model: the coarse grant (w + 102 and the wait), the
rotation's first read (20 later), the fine grant (w + 278 and its wait), the result.

**G0: the result.** Kept until sample n + L of the detector's timeline (the history's
write count equal to `acc_n` + L) and given in cycle Y(n + L) + 3, the cycle `det_a` takes
its clear: `dec_valid` for every decision, `acquired` with T1 (modulo 512) and the three
CFO words. A result not registered by then stops the simulation.
- **No decision** when the grid's T1 is less than 160 samples into the stream
  (`acc_lapped` = 0 and T1 < 160): the model's `checked_sub`. The model's two other tests
  are always true at an acceptance (the schedule's finding 3).
- A rejected candidate runs its whole schedule (the fine sum is made beside the rotation,
  before the rules are known); the model does not make it, and the gate does not compare
  it then.

## 2026-11-22 · G3 · R0-08d part d, steps 3b and 3c: the decision's datapath, the loop closed

The G0 is the entry above. With the decision in the chain, `det_a.clear` and
`rx_search.acquired` are the decision's own `acquired`: step 3c is this gate, not a block.

**Order of work, as it was.** The model first (`SampleTrace::t1`, with its test seen to
fail on a mutation), then the vectors, then the RTL, and the testbench after the RTL. The
first run of the gate passed. So nothing here was "seen to fail first" but by mutation: the
table below is that evidence, and the review's. The gate was then changed twice: after the
first mutation round (f19631a) and after the independent review (973018b). The numbers
below are the last ones.

**Model.** `SampleTrace::t1`: the grid's T1 of an accepted candidate (trace only).
`g2_rx_decision` holds it to the energies of the same trace (the latest of the w + 1
positions keeping 7/8 of the maximum) and requires that the grid moves T1 off the maximum
somewhere; with `t1` set to the maximum the test fails. 8 passed.

**Vectors** (`rvec decide`, `hw/vectors/decide.txt`): the ADC samples with the detector's
event of each; after an acceptance's sample T1, the five sums as far as the model made
them, and by `rx_decision::run_schedule` on the testbench's own clock pattern (R = 8,
D = 4, an idle clock after every fifth sample and two after every thirteenth) the result's
cycle after the strobe and the cycles waited behind a latch with the coarse and with the
fine sum; after an acquisition's sample T1 and the three phase words. For w = 12, 16, 8
(eighteen segments, 26 312 samples each) and w = 4 (fifteen, 22 869; the back-off at which
the fine sum's branch of the schedule is the longer one):
- the four frames, two frames under a weak tone, a frame under a strong one, a tone alone,
  five frames under a tone of their own power (the detector's events go on while decisions
  are made: the stream's own latches meet a decision's requests of the CORDIC, 6 cycles of
  coarse wait and 4 of fine at w = 12, 7 and 6 at w = 4, none at 16 and 8 with this clock
  pattern). At w = 4 the TGn D frame, the hot frame and the frame under a strong tone are
  left out;
- a tone burst and then silence: candidates of zero energy;
- streams cut to put T1 at sample 160 (the first with a coarse window: a decision) and at
  159 (none), found by seed; a stream that begins 40 samples into a frame;
- after the review: a frame 18 dB over full scale (the ADC clips nearly every sample: the
  widest sums); a tone burst and then noise of a few LSB, found by seed, where the rounding
  of 7/8 of the maximum decides T1; frames whose frequency steps between the short and the
  long training field, found by seed: a step of 78 to 94 kHz acquired with a residual of
  2^14 or more and of −2^14 or less, a step of 94 to 138 kHz that holds the confirmation
  rule and fails the coherence rule; a frame with a tone 10 dB above it beginning in its
  data, found by seed, so that the acquisition's clear of the run counter falls inside a
  run of fires and moves the events after it.
`rvec` refuses to write the file without, per w: a timed decision, an acquisition, a
rejected candidate, a candidate of zero energy, T1 at 160 and at 159, a first symbol too
early, a candidate failing the coherence rule alone, a residual on each side of ±2^14, a
clear that moves a later event, a grid decided by the rounding, a coarse sum and an energy
of 28 bits; a coarse wait at w = 12 and a fine wait at w = 4 (a wait moves the result only
on the schedule's longer branch); and overall a grid that moves T1. It also refuses if the
schedule's sums are not the model's. The widest values in the file: the coarse sum 28 bits
of 34, the energy 28 of 31, the confirmation 47 of 62.

**Evidence** (`make -C hw decide` at 973018b: six builds, eighteen runs, 0 mismatches in
each; where the three runs of a build differ, R = 8 / 11 / 16)
| Build | Runs | Acceptances | Results | With sums | With the fine sum | Held to the schedule (R = 8): results, grants and rotation starts | Decisions delivered | Acquisitions | Resets in flight | Mismatches |
|---|---|---|---|---|---|---|---|---|---|---|
| D = 4, W = 12 | R = 8, 11, 16 | 74 | 71 | 69 | 19 | 68, 204 | 70 | 19 | 72 | 0 |
| D = 4, W = 16 | R = 8, 11, 16 | 66 | 63 | 60 | 20 | 59, 177 | 62 | 20 | 72 | 0 |
| D = 4, W = 8 | R = 8, 11, 16 | 85 | 84 | 80 | 17 | 78, 234 | 82 | 17 | 72 | 0 |
| D = 4, W = 4 | R = 8, 11, 16 | 84 | 82 / 83 / 84 | 78 / 79 / 80 | 14 | 77, 231 | 81 | 14 | 60 | 0 |
| D = 3, W = 12 | R = 8, 11, 16 | 74 | 71 | 69 | 19 | — | 70 | 19 | 72 | 0 |
| D = 5, W = 12 | R = 8, 11, 16 | 74 | 71 | 69 | 19 | — | 70 | 19 | 72 | 0 |

- Compared: the detector's event of every sample (a run fails unless as many events were
  compared as it has samples); an acceptance strobe at exactly the model's samples (with
  the loop closed, a wrong or missing acquisition moves every later one); at each result
  T1, whether the decision got to its sums, the final coarse sum, the confirmation, the
  coherence, the energy, and the fine sum where the model made one; at sample n + L, three
  edges after it, whether an acquisition is applied, with T1 and the cfo, coarse and fine
  words.
- Held to `run_schedule`, for every decision that runs its schedule and ends inside its
  segment, in the run at R = 8 and D = 4 (the clock pattern the model was given), in cycles
  after the strobe: the grant of the coarse sum's request of the CORDIC (w + 102 and the
  model's wait), the rotation's first read (20 later), the grant of the fine sum's (w + 278
  and its wait), the result. Without a wait the result is at 364 (w = 12), 396 (16), 332
  (8), as 8·w + 268; at w = 4 at 304, the fine sum's branch. A run at R = 8, D = 4 fails
  unless three grants and starts are held for each result held.
- Before each segment four one-clock resets in the middle of a decision or at its delivery
  (the segment up to its first acceptance and 0 to 71 samples and 0 to 7 clocks more: the
  grid, the sums, the rotation, the tail, the result waiting for its sample, the delivery
  at 64); after each, 30 clocks in which nothing may come out, neither a result nor a
  delivery.
- Idle clocks and garbage on idle inputs as in the other chains; registers without a reset
  and both memories from random values.

**Mutations** (each built from scratch in a private copy of `hw/`, D = 4, R = 8, on the
builds W = 12 and W = 4, at 973018b; mismatches, the first kind in brackets; "stopped": a
simulation check of the RTL): 83, of which 76 fail in at least one build. Log
`target/handoff/dec_mut.log` (not committed), runner `mutate_dec.py` beside it.
| Mutation | W = 12 | W = 4 |
|---|---|---|
| grid keeps 3/4 | 187 (T1 at the result) | 214 (T1 at the result) |
| grid: above, not at, 7/8 | stopped: read and write of address 301 in the same cycle | stopped: read and write of address 351 in the same cycle |
| grid: the first that keeps, not the last | 571 (T1 at the result) | 434 (T1 at the result) |
| grid: T1 a position late | 659 (T1 at the result) | 663 (T1 at the result) |
| grid: one word fewer read | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| no decision up to T1 = 160 | 5 (sums made) | 5 (sums made) |
| no decision below T1 = 159 | 4 (sums made) | 4 (sums made) |
| early test ignores acc_lapped | 60 (sums made) | 62 (sums made) |
| early test ignores the grid's carry | 5 (sums made) | 5 (sums made) |
| coarse window a sample late | 376 (coarse re) | 376 (coarse re) |
| coarse lag 15 | 376 (coarse re) | 376 (coarse re) |
| coarse product conjugates the other sample | 942 (coarse im) | 353 (coarse im) |
| product's real part a difference | 585 (coarse re) | 510 (coarse re) |
| port a's im from its re | 555 (coarse re) | 555 (coarse re) |
| no narrowing's rounding (port b re truncated) | 333 (coarse re) | 346 (coarse re) |
| fine window a sample late | 76 (fine re) | 56 (fine re) |
| fine lag 63 | 76 (fine re) | 56 (fine re) |
| fine sum added to the coarse one | 204 (coarse re) | 200 (coarse re) |
| fine first operand from port a | 76 (fine re) | 56 (fine re) |
| step: angle << 1 | 192 (confirmation) | 216 (confirmation) |
| coarse word without its sign | 31 (cfo) | 22 (cfo) |
| residual from +fine angle | 38 (cfo) | 28 (cfo) |
| residual 15 bits | 6 (cfo) | 4 (cfo) |
| cfo word is the coarse one | 38 (cfo) | 28 (cfo) |
| CORDIC given the other sum | 428 (confirmation) | 418 (confirmation) |
| request dropped without the grant | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| rotation one sample short | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| rotation from T1 + 1 | 421 (confirmation) | 416 (confirmation) |
| rotation waits two cycles | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| rotation never waits | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| one window more correlated | 200 (confirmation) | 156 (confirmation) |
| one window fewer correlated | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| second NCO not restarted | 147 (confirmation) | 179 (confirmation) |
| energy of 127 samples | 62 (energy) | 72 (energy) |
| energy of every rotated sample | 97 (energy) | 73 (energy) |
| energy: im from re | 66 (energy) | 98 (energy) |
| confirmation without the second symbol | 161 (confirmation) | 139 (confirmation) |
| coherence from the first symbol alone | 161 (coherence) | 139 (coherence) |
| first symbol's correlation always offset 0 | 66 (confirmation) | 85 (confirmation) |
| coherent sum a difference | 103 (coherence) | 73 (coherence) |
| rule: confirmation against the whole energy | 98 (acquired) | 69 (acquired) |
| rule: coherence against the whole energy | 35 (acquired) | 24 (acquired) |
| rule: coherence against a quarter | 3 (acquired) | 3 (acquired) |
| acquired without the coherence rule | 3 (acquired) | 3 (acquired) |
| acquired without the confirmation rule | 247 (acquired) | 15 (acquired) |
| acquired without the energy test | 3 (acquired) | 4 (acquired) |
| half the taps' energy | 1544 (acquired) | 18 (acquired) |
| tail ready a stage early | 69 (result's cycle after the strobe) | **passes** |
| fine word a cycle early | **passes** | 77 (result's cycle after the strobe) |
| result at sample n + L + 1 | 272 (dec_valid at a sample that is no acceptance + L) | 270 (dec_valid at a sample that is no acceptance + L) |
| result at sample n + L - 1 | 270 (dec_valid at a sample that is no acceptance + L) | 271 (dec_valid at a sample that is no acceptance + L) |
| dec_valid a cycle early | 273 (dec_valid at a sample that is no acceptance + L) | 271 (dec_valid at a sample that is no acceptance + L) |
| busy never cleared | stopped: an acceptance with a decision in flight | stopped: an acceptance with a decision in flight |
| reset: busy | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| reset: the read control | **passes** | stopped: read and write of address 0 in the same cycle |
| reset: the multiplier's valids | **passes** | **passes** |
| reset: the tail's valids | **passes** | **passes** |
| reset: the CORDIC's flags | **passes** | **passes** |
| reset: the result's flags | **passes** | **passes** |
| reset: the delivery | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| reset: the history's write address | stopped: an acceptance with a decision in flight | stopped: the result is not registered at its sample |
| corr1: im tap from re | 367 (confirmation) | 351 (confirmation) |
| corr1: pair partner off by one | 183 (confirmation) | 195 (confirmation) |
| corr1: im difference reversed | 189 (confirmation) | 207 (confirmation) |
| corr1: sum never restarted | 2173 (confirmation) | 2248 (confirmation) |
| corr1: real taps both t(0) | 133 (confirmation) | 161 (confirmation) |
| corr1: a slot left out of the clock's sum | 133 (confirmation) | 156 (confirmation) |
| corr1: valid chain not reset | **passes** | **passes** |
| corr1: run not reset | **passes** | **passes** |
| residual's top bit dropped | 6 (cfo) | 4 (cfo) |
| 7/8 of the maximum rounded down | 2 (T1 at the result) | 6 (T1 at the result) |
| confirmation keeps 46 bits | 5 (confirmation) | 5 (confirmation) |
| coarse sum keeps 28 bits | 8 (coarse re) | 8 (coarse re) |
| energy keeps 28 bits | **passes** | **passes** |
| energy keeps 27 bits | 1 (energy) | 1 (energy) |
| chain: the detector cleared a cycle late | 135 (event) | 109 (event) |
| rules a stage early | 69 (result's cycle after the strobe) | **passes** |
| rotation a cycle late | 136 (rotation's first read, cycles after the strobe) | 77 (rotation's first read, cycles after the strobe) |
| rotation a cycle late and the tail a stage early | 69 (rotation's first read, cycles after the strobe) | 77 (rotation's first read, cycles after the strobe) |
| the six resets the first round let pass, together | 1 (outputs after a reset in flight) | **passes** |
| chain: the detector not cleared | 135 (event) | 109 (event) |
| chain: the search not told | 98 (acceptance the model does not make, at sample) | 90 (acceptance the model does not make, at sample) |
| chain: the history of the delayed stream | 273 (dec_valid at a sample that is no acceptance + L) | 271 (dec_valid at a sample that is no acceptance + L) |

The seven that pass both builds:
- *reset: the multiplier's valids, the tail's valids, the CORDIC's flags, the result's
  flags; `ltf_corr1`: the valid chain, run*: **not seen singly.** All six together fail
  at W = 12 (a stray `res_valid` after a reset near a decision's end: "outputs after a
  reset in flight") and pass at W = 4. I do not call any of them equivalent: no single one
  has been shown to matter or not to. They stay, for a defined state.
- *energy keeps 28 bits*: the widest energy in the vectors is 28 bits of 31 (27 kept bits
  fail, once in each build). The top three bits are by derivation only: a stream without a
  DC offset of half the scale does not reach them.

Five pass one build and fail the other. Three as they should: the tail's ready flag and
the rules a stage early (the tail is the longer branch at w = 12: 69 results a cycle
early) and the fine word a cycle early (the longer branch at w = 4: 77). Two that I have
not explained: the read control without its reset stops at W = 4 on the memory's collision
check and passes at W = 12 (in the round at f19631a it stopped in both); and the six
resets together, above, are seen at W = 12 only.

**The rounds before this one.** The first (73 mutants, before f19631a) found three cases
missing, each now in the vectors: an energy equal to 7/8 of the maximum (zero energies: the
mutant now reads a stale T1 and stops on the memory's collision check); T1 at 159 and 160;
the energy test of the rules (zero energy). A fourth, the correlator restarted at each
strobe, was dead logic and is removed. The second (72, at f19631a) left nine passing both
builds; I wrote two of them down as gaps with an argument (the residual's top bit, the
coherence rule alone) and the six resets with another. The review showed the first
argument false and the last untested; see below.

**Independent review** (a fresh agent on f19631a, given the code and the model, not the
conclusions). It found no input on which `rx_decide` and `ltf_corr1` differ from the model
in values or in the result's cycle. Its own stress: 48 scenes at four W over the eighteen
runs; W = 1, 2, 3, 5, 15; 40 scenes with a frequency step; 160 scenes; 60 low-level
scenes; 35 mutants. What it found in the gate and the journal, each corrected in 973018b:
1. **A false claim of mine.** The journal said the residual stays below 2^14 in every
   acquisition. An acquisition with residual −32 170 was already in the vectors at w = 16,
   and a frame whose frequency steps between the short and the long field gives
   |residual| ≥ 2^14 (78 to 94 kHz) at any w. Now scenes found by seed, with counters.
2. The same construction with a step of 94 to 138 kHz fails the coherence rule with the
   confirmation rule held: the case I had called absent. Now a scene per w, with a counter;
   both coherence mutants fail (3 mismatches in each build).
3. Six reset mutants invisible singly give together a stray `res_valid` after a reset near
   a decision's end. The testbench now requires silence after each reset in flight and
   resets up to 71 samples after the acceptance (the delivery at 64 included).
4. The cycle check held only the total: a rotation a cycle late with the tail a stage
   early passed. The two grants and the rotation's first read are now held, and the rules
   are two real stages (difference, sign) so that the tail has no slack of its own.
5. `det_a.clear` was thinly covered and not at all at W = 4. The detector's event of every
   sample is now compared, and a scene with the clear inside a run of fires is required
   per w ("the detector not cleared" and "cleared a cycle late": 135 and 109 mismatches).
6. The sums' upper bits: the clipping scene brings the coarse sum and the energy to 28
   bits and the confirmation to 47 of 62. The energy's top 3 bits, squares above 46 bits
   and the correlator's top 3 bits stay by derivation only.
7. The rounding of `keep` (floor of 7/8 against emax − (emax >> 3)): a scene of faint
   noise found by seed, with a counter.
8. T1 on the `A` line was parsed and never compared: now compared at every result. A
   check that could not fail ("acquired without dec_valid") is removed; `acq_cfo` and
   `acq_fine` are one wire (the coarse weight is 0).
9. The wait counters: a coarse wait is required at w = 12 and a fine one at w = 4, where
   each moves the result.
10. An elaboration check that `LTF_TAP_ENERGY` fits the rule's 20 bits.

Not checked by the review: L other than 64, R below 8, resets longer than a clock,
synthesis.

**Timing probe** (Vivado 2024.2, out of context, KV260 part, 6.25 ns, the probe script
with an input delay of 0.5 ns on every input; `rx_decide` with its `nco` and `ltf_corr1`;
sources at 973018b; excerpt in `docs/gates/reports/rx_front_timing_ooc.txt`): **+0.24 ns.**
1913 LUTs, 3064 registers, 68 DSP blocks, 2 block RAMs (the history). The run at 84c9ac6,
before the correlator's reset was simplified and the rules were two stages, gave +0.12 ns.
The worst path is `ltf_corr1`'s sum of a clock's eight slots, which Vivado folded into the
DSP blocks of the stage before. It meets, with nothing to speak of: a stage there costs
one cycle of the schedule's 96 to spare (and `rx_decision`'s count of the correlator's
stages). The squares (54 bits), the multiplier with its two sums and the rules are not the
worst paths. Not run: the open ASIC flow, where `ltf_corr` and `det_a` were the tight ones.

**Not covered**
- The six reset mutants singly, and the two unexplained one-build results above.
- The energy's top 3 bits, squares above 46 bits, the correlator's top 3 bits.
- The schedule's cycles at any clock pattern but R = 8, D = 4 (the values and the
  delivery's sample are held in all eighteen runs).
- At w = 4: the TGn D frame, the hot frame, the frame under a strong tone.
- `L` other than 64; R below 8; a reset longer than a clock or of `rx_decide` alone.
- A decision that does not fit its budget (the check stops the simulation; in hardware
  `acquired` is not given and the candidate is lost).
- The search's own outputs: they are the search gate's, which still takes `acquired`
  from the vectors.

**Open (for step 4, the top level)**
- `acq_t1` is T1 modulo 512; the hand-off needs the FFT window's start (GI − W before
  it) in its own sample count.
- The second history (the ADC's samples, ADR 0008 decision 1), the hold and the replay:
  the hand-off's RTL, with its own schedule.
- `ltf_corr1`'s tight path; the open ASIC flow for the search and the decision.

## 2026-11-22 · G0 + G3 · R0-08d part d, step 4a: the front's top level (`rx_front`)

**Block.** `hw/rtl/rx_front.sv`: the front up to the acquisition as one synthesisable
module, dc_block → det_a → rx_latch → nco → ltf_corr → rx_search → rx_decide, the CORDIC
through `cordic_arb`, the loop closed. Golden: `RxFrontFixed::push` (the
`FixedAcquisition` it returns). Gates: `make -C hw front` at the pins, and `make -C hw
decide`, whose wrapper `hw/tb/decide_chain.sv` no longer wires the chain itself: it
instantiates `rx_front` and brings the probes out of it. There is one wiring, and both
gates run on it. The hand-off (ADR 0008, decision 1: the second history, the DC estimate,
the replay, the hold) is step 4b and is not here.

**G0: the pins**
- In: 12-bit I and Q with a valid (ADR 0008, decision 6), a sample in R clocks, R at
  least 8 (`ltf_corr`) and D·R at least 24 (`rx_latch`). No ready: the front never stalls.
- Out: `acq_valid` for one cycle: the cycle after the third clock edge from the edge that
  takes the sample the acquisition is applied at (the model's `decided_at`; the cycle
  `det_a` takes its clear). In that cycle `acq_t1` and `acq_fft` (T1 and the first sample
  of its FFT window, GI − W before it, both modulo 512: the model's `ltf_start` + 32 and
  `fft_start`) and the three phase words `acq_cfo`, `acq_coarse`, `acq_fine`.
- **The data pins are valid in that cycle only.** They are `rx_decide`'s working
  registers: the next candidate's decision moves them, acquisition or not, and they have
  no reset value. Whoever uses them latches them at `acq_valid`. (The first text of this
  entry and of the module's header said "held until the next"; the review showed 821
  changes of `acq_t1` with `acq_valid` low on the gate's own stream.)
- Samples count from reset, the first is 0. A 512-deep memory written with the input at
  the sample's number modulo 512 (the hand-off's history) holds the window's first sample
  at address `acq_fft`. With L = 64 an acquisition is applied 189 + w + L to 189 + 2w + L
  samples after its T1: the maximum's position is at most w before T1 and the acceptance
  189 + 2w after the maximum (the review's derivation from the model's code; `rvec front`
  refuses to write the vectors if an acquisition is outside it, and both ends are met at
  w = 8 and 4, the lower one at w = 12 and 16). So the window's first sample is at most 285
  samples old, its age is (the memory's write count − `acq_fft`) modulo 512, and 227
  samples remain before it is overwritten. The bound is L = 64's.
- Not at the pins, because nothing takes them: a decision that is not an acquisition
  (`dec_valid`), whether a search is open, the opening event's sample (`acc_opened`;
  `FixedAcquisition::detected_at` is not compared anywhere). The model of the hand-off
  (`RxHandoffFixed`) takes `fft_start`, `cfo_phase` and the sample of the declaration,
  nothing else of the front (the review's reading).

**Order of work.** The vectors and the testbench first. The gate was then run on a top
level complete but for the window's start (`acq_fft` = `acq_t1`): 69 mismatches at
W = 12, all "FFT window's start", every other word and every sample of an acquisition
right. With the subtraction in, the gate passed. The wiring itself was copied from the
wrapper the gate `decide` had passed on, so it was never seen to fail but by mutation
(below). The vectors and the testbench's resets were then changed after the independent
review; the numbers below are the last ones.

**Vectors** (`rvec front`, `hw/vectors/front.txt`): the ADC samples, and after the sample
an acquisition is applied at its `FixedAcquisition` (the two starts as full numbers).
Segments, each one run of the model from reset with nothing reset inside it:
- *long_stream*, per w: short frames (560 samples) over a noise floor at −46 dBFS, each at
  its own level (−40 to −4 dBFS; every seventh 6 dB over full scale), CFO within ±235 kHz
  and phase; every sixth through a TGn D channel, the others delayed by a fraction of a
  sample; from a frame's last sample to the next one's first a SIFS (320 samples), 60 to
  120 samples, or 150 to 900; a tone burst in some gaps, a tone of the frame's own power
  over some frames. 76 frames and 69 480 samples at w = 12 (the last acquisition at sample
  69 043, past 2^16: 134 laps of the 512-deep counters); 20 frames at w = 16, 8, 4.
- *window_before_the_wrap*, for w below 16: a frame placed by its lead (found by search)
  so that T1 modulo 512 is less than GI − w and the window's address borrows.
- *two_paths* (the review's construction): six frames with a second path w or w + 1
  samples behind the first and 0.94 to 0.99 of it, chosen by seed so that an acquisition's
  T1 is the grid's last position (the maximum's and w more).
`rvec` refuses to write the file without, per w: an acquisition for half the long
stream's frames, an acquisition less than 900 samples after another in it, a window
before the wrap (w below 16), a T1 at the grid's last position, and at w = 12 an
acquisition past sample 2^16. It also refuses when an acquisition is not returned at its
own `decided_at`, when its two starts disagree, or when it is outside the bound above.
| w | Samples | Long stream: frames, acquisitions | Less than 900 samples after another (870 to 899: after a SIFS) | Other segments' acquisitions | Window a lap before T1 | Samples from T1 to the acquisition's sample |
|---|---|---|---|---|---|---|
| 12 | 78 810 | 76, 74 | 41 (17) | 2 + 6 | 1 | 265 to 275 |
| 16 | 25 709 | 20, 19 | 12 (5) | 6 | — | 269 to 281 |
| 8 | 28 062 | 20, 20 | 12 (4) | 2 + 6 | 1 | 261 to 269 |
| 4 | 28 672 | 20, 19 | 9 (4) | 2 + 6 | 2 | 257 to 261 |

(Whether each acquisition of the long stream is a frame's own, and which frames are missed
and why, was not looked into: this gate holds the RTL to the model, not the model to the
frames.)

**Evidence** (commit of this entry; `make -C hw front`: six builds, eighteen runs, and
`make -C hw decide` on the same top level: eighteen runs as before, 0 mismatches in each)
| Build | Runs | Segments | Samples | Acquisitions | Window a lap before T1 | Resets in flight | Mismatches |
|---|---|---|---|---|---|---|---|
| D = 4, W = 12 | R = 8, 11, 16 | 3 | 78 810 | 82 | 1 | 12 | 0 |
| D = 4, W = 16 | R = 8, 11, 16 | 2 | 25 709 | 25 | — | 8 | 0 |
| D = 4, W = 8 | R = 8, 11, 16 | 3 | 28 062 | 28 | 1 | 12 | 0 |
| D = 4, W = 4 | R = 8, 11, 16 | 3 | 28 672 | 27 | 2 | 12 | 0 |
| D = 3, W = 12 | R = 8, 11, 16 | 3 | 78 810 | 82 | 1 | 12 | 0 |
| D = 5, W = 12 | R = 8, 11, 16 | 3 | 78 810 | 82 | 1 | 12 | 0 |

- Compared: `acq_valid` at exactly the samples the model applies an acquisition at, in
  its cycle, and in no other; in that cycle the window's start, T1 and the three phase
  words; the count of acquisitions of each segment. The data pins are not looked at in
  any other cycle.
- Before each segment four one-clock resets on the way to its first acquisition: the feed
  stopped 1 + 37·k mod 190 samples before the acquisition's sample (k counts the resets of
  the run: 1, 38, 75, 112, 149, 186, 33, 70, 107, 144, 181, 28) and 0 to 7 clocks on. Less
  than 64 samples before, the decision is in flight; more, the search or the detection.
  After each, 520 samples of zeros, more than a lap of the history, in which no
  acquisition may come out.
- Idle clocks and garbage on idle inputs as in the other chains; registers without a reset
  and the memories from random values.
- `decide` after the change of its wrapper: the run lines are those of the entry above,
  number for number (74 / 66 / 85 / 84 acceptances, 19 / 20 / 17 / 14 acquisitions).

**Mutations** (each built from scratch in a private copy of `hw/`, D = 4, R = 8, against
`front` at W = 12 and W = 4, `decide` at W = 12, and `front` at W = 12 again with every
register starting from zero instead of a random value, which leaves the resets in flight
as the only ones that matter; mismatches, the first kind in brackets; "stopped": a
simulation check of the RTL): 32, of which 30 fail in at least one run. Logs
`target/handoff/front_mut.log` and `front_mut2.log` (not committed), runner
`mutate_front.py` beside them. The first 24 are of `rx_front.sv`'s wiring, the next five
remove one reset inside `rx_decide` or `rx_search`, the last three tie a block's reset
off in `rx_front.sv`.
| Mutation | front, W = 12 | front, W = 4 | decide, W = 12 | front, W = 12, from zero |
|---|---|---|---|---|
| the detector not cleared | **passes** | **passes** | 135 (event) | **passes** |
| the detector cleared at every decision | **passes** | **passes** | 1357 (event) | **passes** |
| the search not told | **passes** | **passes** | 98 (acceptance the model does not make, at sample) | **passes** |
| the search told at every decision | 1 (acquisitions in the segment) | 3 (acquisitions in the segment) | 82 (no dec_valid for the acceptance at sample) | 1 (acquisitions in the segment) |
| the history of the delayed stream | 85 (acquisition the model does not make, at sample) | 30 (acquisition the model does not make, at sample) | 273 (dec_valid at a sample that is no acceptance + L) | 85 (acquisition the model does not make, at sample) |
| window's start: T1 itself | 82 (FFT window's start) | 27 (FFT window's start) | **passes** | 82 (FFT window's start) |
| window's start: GI - W after T1 | 82 (FFT window's start) | 27 (FFT window's start) | **passes** | 82 (FFT window's start) |
| window's start: a sample early | 82 (FFT window's start) | 27 (FFT window's start) | **passes** | 82 (FFT window's start) |
| window's start: the back-off, not GI - W | 82 (FFT window's start) | 27 (FFT window's start) | **passes** | 82 (FFT window's start) |
| acq_valid at every decision | 72 (acquisition the model does not make, at sample) | 34 (acquisition the model does not make, at sample) | 51 (acquired) | 72 (acquisition the model does not make, at sample) |
| the search at W - 1 | 79 (acquisition the model does not make, at sample) | 30 (acquisition the model does not make, at sample) | 405 (acceptance the model does not make, at sample) | 79 (acquisition the model does not make, at sample) |
| the decision at W - 1 | 5 (FFT window's start) | 5 (FFT window's start) | 464 (coarse grant, cycles after the strobe) | 5 (FFT window's start) |
| the latch at D + 1 | **passes** | **passes** | 162 (acceptance the model does not make, at sample) | **passes** |
| the CORDIC's two answers swapped | stopped: the latch of sample tag 36 is not back before its emission | stopped: the latch of sample tag 35 is not back before its emission | stopped: the latch of sample tag 164 is not back before its emission | stopped: the latch of sample tag 36 is not back before its emission |
| the search correlator's I and Q swapped | 9 (acquisition the model does not make, at sample) | 5 (acquisitions in the segment) | 525 (acceptance the model does not make, at sample) | 9 (acquisition the model does not make, at sample) |
| the search's event not delayed | **passes** | **passes** | 29 (acceptance the model does not make, at sample) | **passes** |
| the search's samples counted at the NCO's output | stopped: a correlator output without its sample's tick | stopped: a correlator output without its sample's tick | stopped: a correlator output without its sample's tick | stopped: a correlator output without its sample's tick |
| the NCO's step zero | 57 (acquisition the model does not make, at sample) | 16 (acquisition the model does not make, at sample) | 323 (acceptance the model does not make, at sample) | 57 (acquisition the model does not make, at sample) |
| the latch's event from fire | 3 (acquisition the model does not make, at sample) | **passes** | 125 (coarse grant, cycles after the strobe) | 3 (acquisition the model does not make, at sample) |
| the latch's C with I and Q swapped | 41 (acquisition the model does not make, at sample) | 5 (acquisition the model does not make, at sample) | 602 (acceptance the model does not make, at sample) | 41 (acquisition the model does not make, at sample) |
| the detector's I and Q swapped | 53 (acquisition the model does not make, at sample) | 14 (acquisition the model does not make, at sample) | 362 (acceptance the model does not make, at sample) | 53 (acquisition the model does not make, at sample) |
| cfo and coarse words swapped | 164 (cfo) | 54 (cfo) | 38 (cfo) | 164 (cfo) |
| the decision's angle valid from the latch's | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| the decision's ring address stuck | stopped: read and write of address 159 in the same cycle | stopped: read and write of address 465 in the same cycle | stopped: read and write of address 3 in the same cycle | stopped: read and write of address 288 in the same cycle |
| reset: the decision's busy | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample |
| reset: the decision's delivery (q1, q2, dec_valid) | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | **passes** |
| reset: the search's open | **passes** | **passes** | 43 (acceptance the model does not make, at sample) | **passes** |
| reset: the search's busy | **passes** | **passes** | **passes** | **passes** |
| reset: the search's best_v | **passes** | **passes** | **passes** | **passes** |
| no reset: the decision | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: acquired without a decision in flight |
| no reset: the search | stopped: acquired without a decision in flight | stopped: acquired without a decision in flight | stopped: a correlator output without its sample's tick | stopped: a sample without its correlator output |
| no reset: the decision and the search | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: the result is not registered at its sample | stopped: a sample without its correlator output |

What the table says:
- **Two pass everything: the search's `busy` and `best_v` without their reset.** Not seen
  by either gate, from random values or from zero. I do not call them equivalent.
- **The gate at the pins alone lets five of the wiring's 24 pass in both its builds**: the
  detector not cleared, the detector cleared at every decision, the search not told, the
  search's event not delayed, the latch at D + 1; a sixth, the latch's event from `fire`,
  passes at W = 4 and fails at W = 12 (3). The
  first four need a detector still firing when a decision is applied, which the long
  stream does not give; `decide` has the scenes made for it. (On the vectors before the
  review "cleared at every decision" failed `front` with 2 mismatches; on these it does
  not.) The latch's delay is not in the model at all: an acquisition does not depend on D,
  so no gate at the pins can see it.
- **`decide` lets the four mutants of the window's start pass**: it does not look at
  `acq_fft`. They are the gate `front`'s (82 and 27 mismatches).
- So the top level needs both gates, and both are in `make -C hw`.
- **The decision at W − 1** passed `front` before the review; the two-path segment now
  fails it (5 mismatches in each build).
- **The resets.** Every mutant that lets a decision live through a reset is stopped by the
  RTL's own simulation checks (`rx_decide`: the result not registered at its sample;
  `rx_search`: acquired without a decision in flight), before the testbench's own check
  ("an acquisition after a reset in flight") has anything to say. **That check of the
  testbench has not been seen to fail.** The delivery's flags without their reset (`q1`,
  `q2`, `dec_valid`) pass from zero and are stopped only from random values, which is the
  power-on reset, not one in flight. The search's `open` without its reset is `decide`'s
  alone (43).

**Independent review** (a fresh agent on the uncommitted tree, given the code, the ADRs
and the journal, not the conclusions). It found no input on which the pins differ from
the model: the gate reproduced; three further seeds of the long stream (one with a DC
offset), 40 back-to-back truncated preambles and two-path frames at W = 12, 16, 8, 4 and
1, R = 8 and 11: 663 632 samples, 721 acquisitions, 0 mismatches (its vectors are not in
the repo). What it found, each corrected here unless said:
1. **A false statement of mine**: the data pins "held until the next" acquisition. They
   move with the next candidate's decision (821 changes of `acq_t1` and 137 of each phase
   word with `acq_valid` low on the gate's stream; the soonest 248 samples after an
   acquisition on its streams). The contract is now "valid in the cycle of `acq_valid`,
   latch them"; nothing was registered. Its bound "stable for 214 + 2·W samples" is not
   in the contract and not gated.
2. "At most 287 samples after T1" was observed, not shown. Its derivation from the model's
   code gives 189 + w + L to 189 + 2w + L; `rvec` now refuses an acquisition outside it.
3. "Three edges after": said precisely (the cycle after the third edge; a register takes
   it at the fourth).
4. **The resets in flight were not what the testbench said**: 0, 7, 14, 21 samples before
   the acquisition only, never in the search, and the first of every run after the
   acquisition had been delivered (counted as in flight all the same). Now 1 to 190
   samples before, never 0.
5. The silence after a reset could not fail: no sample was fed, and a delivery needs one.
   Now 520 samples of zeros are fed. Its reset mutants are in the table; the check is
   still unproven (above).
6. The decision at W − 1 need not give the same acquisitions: the model takes the latest
   of w + 1 positions keeping 7/8 of the maximum, and a second path w samples behind and
   nearly as strong puts T1 at the last. Its construction is the segment *two_paths*.
7. The stream's gaps were 40 samples longer than described (the channel's tail), so no
   pair after a SIFS was among the "less than 900 samples" ones. The gaps are now from a
   frame's last sample to the next one's first.
8. The journal's numbers matched the logs.
9. Nothing against the RTL conventions. Noted: `acq_valid` and `acq_fft` are
   combinational at the pins (an AND of two registers, a 9-bit subtraction); the input's
   contract (R at least 8, D·R at least 24) is checked only by the blocks' simulation
   checks.
10. For the hand-off the pins suffice (G0 above).
Not adopted: its back-to-back preambles, on which "the search not told" fails at the pins
(31 acquisitions against 32). Not checked by the review: D = 3 and 5 and R = 16 in its own
runs, synthesis, the ADRs in full, L other than 64.

**Timing probe** (Vivado 2024.2, out of context, KV260 part, 6.25 ns,
`tools/syn/ooc_probe.tcl` as committed, no input delays; `rx_front` whole, before the
review's changes, which touched its comments only; excerpt appended to
`docs/gates/reports/rx_front_timing_ooc.txt`): **−0.38 ns, 29 failing endpoints.** 6561
LUTs, 8622 registers, 124 DSP blocks, 3 block RAMs. The three worst paths end in
`det_a`'s `rhs3` register (−0.379, −0.349, −0.348 ns): the block that misses alone by
0.64 ns and is to be made serial after R0-08c's retune (ADR 0008, decision 4). The report
lists no failing path outside `det_a`; I did not list all 29 endpoints. The front does
not meet 160 MHz on this part until `det_a` is redone. Not run: the open ASIC flow on the
whole front (area against ADR 0008's 2.5 mm²).

**Not covered**
- At the pins: the six mutants above; they rest on `decide`. The two reset mutants that
  pass everything. The testbench's silence check, never seen to fail.
- A reset within three clocks of a delivery; a reset longer than a clock; resets other
  than before a segment's first acquisition.
- The data pins outside the cycle of `acq_valid` (by contract, nothing).
- `acq_fft` at W = 16 is T1 itself; the borrow is exercised once or twice per w below.
- A sample count past 2^16 at w other than 12; streams longer than 69 480 samples.
- R below 8; clock patterns other than the testbench's; `L` other than 64 (the bound on
  the window's age is L = 64's).
- The enable of the correlators' arithmetic while no search is open (ADR 0008, decision 4;
  the journal's entry on the folded `ltf_corr` left it to the top level): not built. It is
  a power measure, and there is no power figure to hold it to yet.
- `FixedAcquisition::detected_at`: not at the pins, not compared.

**Open (for step 4b, the hand-off)**
- The hand-off's own schedule in clocks first, as the decision's was (`rx_decision`): the
  DC estimate's 128 reads, the replay, when `signal()` may arrive.
- It latches `acq_fft` and `acq_cfo` at `acq_valid`, and its history must count the same
  `in_valid` from the same reset as the front.
- `det_a` serial after R0-08c, and with it this top level through timing; then the open
  ASIC flow on the whole front.

## 2026-11-22 · G0 + model gate · R0-08d part d, step 4b: the hand-off's schedule in clocks

The first deliverable of step 4b, as the decision's schedule was of step 3: no RTL, and no
change to what the model hands on. `RxHandoffFixed` works in sample periods (it reads the
history in the instant of a declaration, hands on `room` beats "in the period", takes the
verdict between two samples); `radio_phy::rx_handoff::run_handoff` makes the same stream a
beat a clock, from a history read at the cycles a schedule says, with a reader that is
ready or not in each cycle and a verdict strobe in any cycle. The gate holds every
period's beats, the hold and the acquisitions to `RxHandoffFixed::push`, bit for bit.

**G0: the clocks.** Counts are from cycle to cycle, as in `rx_decision`. X(n) is the cycle
ADC sample n is at the front's pins and at the second history's write port (address n
modulo 512, the same `in_valid` and reset as the front: `acq_fft` is this memory's
address).
- **The tick.** Everything the model does "at sample n" is done in one cycle,
  T(n) = X(n) + 6 (memory 1, rotator 4, buffer 1): the last cycle before sample n itself
  can be at the stream's pins. `acq_valid` comes in X(n) + 4 (`rx_front`'s header: the
  cycle after the third edge from the taking edge) and is carried two cycles with the
  window's address and the CFO word. *(My note before this step said X(n) + 3: the edges
  and cycles mixed again.)*
- **A period** is the cycles T(n) + 1 … T(n + 1). The beats taken in them are the beats of
  the model's `push` of sample n, with the model's `room` = the cycles of the period in
  which the reader was ready and its `rate` out of the way. So `room` and `rate` stay as
  they are in the model: at R = 8 a reader that is always ready has a room of 8, which is
  the model's default rate. Nothing but the taking of beats changes state between two
  ticks.
- **In the tick, in the order of `push`:** the verdict kept since the last tick; the hold
  down at the frame's last sample; a declaration (the open stream closed with its mark,
  the buffer and the rotator's pipeline dropped, the new packet opened, the hold up); the
  rail window and the release; the overrun. A beat taken in the tick's own cycle belongs
  to the period before and is counted before the tick looks at the reader's position.
- **The verdict** is a strobe (tag, failed, data symbols, patient) in any cycle. The first
  strobe since the last tick that carries the open packet's tag is kept in one register
  and applied at the next tick, if that packet is still open then and has no verdict; a
  strobe in a tick's own cycle waits for the next. *New against the model:* a verdict acts
  up to one sample period (50 ns) late and never inside a period. Applied in the cycle it
  arrives, the stream's end would move in the middle of a period, which no call of the
  model expresses.

**G0: the DC estimate** (cycles after the tick t of a declaration; `ltf_dc_offset_fixed`'s
sum is linear, so the hardware needs two sums and no multiplier per sample):

| Cycles | What |
|---|---|
| t | the window's address and the CFO word latched; an estimate or a replay in flight dropped |
| t + 1 … t + 128 | the addresses of the two long symbols' samples, oldest first, on the history's one read port |
| t + 2 … t + 129 | the words, each added to the first or the second symbol's sum (18 bits a component) |
| t + 130 | both sums registered. Meanwhile e (the rotator's table at 64 CFO words and half an address), d = A − e, 64·\|d\|², the test 256·\|d\|² < A² |
| t + 132 | S = A·Σ₂ − e·Σ₁ (30 bits) |
| t + 134 | the numerator S·d* (41 bits by the reviewer's maximum over the table, below 2⁴⁰ in magnitude; `ltf_dc_offset_fixed`'s text says 42; the divisor 28) |
| t + 135 | the two magnitudes in two dividers side by side |
| t + 146 | 11 quotient bits each (restoring, a bit a cycle); a quotient of 2¹¹ or more is known before the first step and is a rail of the ADC's range |
| t + 147 | **the offset registered** (half to even from the remainder, the sign, 12 bits); the replay's first address in this cycle |
| t + 153 | the window's first sample at the stream's pins |
| T(n + 20) + 1 = t + 161 at R = 8 | the first cycle the stream hands it on: **8 cycles to spare**; idle clocks only add |

One divider used twice ends 12 cycles later: late by 4 at the model's start delay of 20
periods, in time at 21. The stages of the sums, S and the numerator (1, 2, 2) are
allowances, none through synthesis.

**G0: the replay.** One address a cycle on the same port (never while an estimate runs:
a declaration drops the replay), each word less the offset through a rotator whose phase
is zero at the window's first sample. The rotator does not stall and the reader may: an
address is issued only while the words on their way and the beats in the buffer are fewer
than the buffer's depth, counted as the cycle starts. Pins, by precedence: the mark in its
register; the end mark of a packet whose last sample was taken; the buffer's oldest beat.
The reader's position (the model's `read`) counts beats taken; what was read ahead is
dropped with its stream.

**G0: what the RTL needs that does not exist yet** (for `hw/rtl/rx_handoff.sv`):
- the second history: `ram_1w1r`, 512 × 24;
- a rotator with a phase that can be set to zero and a 13-bit output (`nco.sv` has a
  phase cleared by reset only and Z = 12 bits out), and e from the same table at a phase
  given once per packet;
- two 11-step dividers; sample counters for the window's age, the reader's position, the
  hold's end and the watchdog (80 · 1366 + 220 samples: 17 bits);
- pins: the stream (valid, ready, 13 + 13 bits, first, the CFO word and the 8-bit tag
  with first, end with its kind of four), `hold`, the verdict strobe (tag, failed, 11 bits
  of data symbols, patient).

**What the schedule found**
1. **The model's `push` needs no change; its default rate of 8 is the pace only with
   samples exactly 8 clocks apart.** With the tick 6 cycles after the sample, a
   buffer of 7 and a registered count, a ready reader gets a beat in every cycle while the
   model has one: the periods of the run are the model's with `rate` out of the way and
   `room` the ready cycles, for every pattern of readiness tried. A period with idle
   clocks is longer than 8 cycles and hands on more than the model at rate 8 does (up to
   10 with the gate's idle pattern; the reviewer counted 30 such periods in one run): the
   samples are the same, the pace is the clock's. A buffer of 6 starves the reader one
   cycle in seven (6 do with a count that is free in the cycle of the beat, 5 do not).
2. **Two dividers, or a start delay of 21.** One divider is late by 4 cycles at R = 8.
3. **11 quotient bits are enough** (the first model had 13): a quotient of 2¹¹ or more is
   −2048 or beyond 2047 after rounding, and it is known from the dividend's upper bits
   before the first step. That early test is what keeps the remainder below twice the
   divisor, in a register of the divisor's bits and one (29). In unbounded arithmetic it
   changes no result (without it the steps give 2047 and a remainder that rounds up), so
   the model keeps the remainder in a register of that width: a divider without the test
   then gives wrong offsets.
4. **The history has six words to spare in the worst case**, the buffer's depth less one:
   a reader 511 behind at a tick, awake after the next sample is written and before its
   tick, makes the next word read 505 old.
5. **A CFO word whose 64-fold is a whole turn** (a multiple of 2¹⁶: 312.5 kHz, a
   subcarrier spacing) skips the division like no CFO at all: the model's rule, seen here
   on the largest word. Outside the acquisition's range.

**Gate.** `crates/radio-phy/tests/g2_rx_handoff_schedule.rs`, eighteen tests (fifteen
before the review below, three for its findings), and a unit
test of the divider (`rx_handoff::tests`). A model gate:
no reference from outside the project. References: `RxHandoffFixed::push` (gated in
`g2_rx_handoff`) for beats, hold and acquisitions; `ltf_dc_offset_fixed` (gated by hand in
`g2_rx_front`) for the offset; the cycle counts by hand from the table; for the divider
the definition (the nearest integer, of two the even one) on every numerator within
±2100 quotients for the divisors 1 to 24, and at the default widths.
- `every_periods_beats_hold_and_acquisition_are_the_models`: five scenes (a frame and its
  length; a failed SIGNAL; two frames and no verdict; a verdict 500 periods late; three
  frames a SIFS apart) × seven readers (always; every other cycle; half and a sixth of the
  cycles at random; the first cycle of a period only; the tick's own cycle only; away 700
  cycles in 2100) × with and without idle clocks: 70 runs, each period compared.
- `the_estimate_ends_and_the_stream_opens_at_the_clocks_of_the_table` (147, 153, 161; the
  offset `ltf_dc_offset_fixed`'s; idle clocks move the opening only),
  `a_ready_reader_gets_a_beat_a_clock_until_it_is_at_the_antenna` (consecutive cycles for
  ⌊(L − 8)/7⌋ + 1 periods of eight, then each sample in the first cycle of its period, the
  end mark the cycle after the last; the same counts as the model at its rate of 8),
  `a_reader_too_slow_loses_the_stream_and_no_word_is_read_stale` (asleep; half pace by
  hand; asleep to the last period before the loss: six words to spare),
  `a_verdict_acts_at_the_tick_after_its_strobe` (the cycle before a tick, the tick's, the
  one after; in time and late; a failure; five orders of strobes between two ticks; a
  strobe before any packet), `a_verdict_is_taken_before_the_declaration_of_its_tick`,
  `the_release_and_the_patience_act_at_the_tick` (both rules and both rails; the windows'
  lengths: two in four and not in five, 24 in 32 and not in 33),
  `without_a_verdict_the_watchdog_ends_the_hold_and_the_stream` (1366 symbols, also for a
  length above), `the_word_handed_on_is_the_acquisitions_with_a_coarse_weight`,
  `a_declaration_inherits_the_patience_only_under_a_hold`,
  `a_packet_read_to_its_last_sample_ends_as_a_packet_whatever_comes_first`,
  `a_failure_told_during_the_estimate_stops_it_and_the_first_mark_stays`,
  `what_cannot_be_built_is_refused` (one divider; 18 periods; R = 7; a buffer of 6, and of
  5 with the faster count; a history of 256; a tick before `acq_valid`; 19 periods fit to
  the cycle), `the_tick_and_the_estimate_are_the_tables`,
  `the_offset_of_two_sums_and_two_dividers_is_the_models` (55 CFO words × 60 fields:
  noise about an offset, full-scale noise, both rails; 300 skipped divisions; a constant
  is its own offset to the bit; ties to the even number on both sides of zero).

Seen to fail first: against a module of the types alone (no beats, no offset) 9 of the 9
tests then written failed. The first real model passed 7; the other two failed on the
tests' own expectations (the largest CFO word, finding 5; the half-pace reader's count,
which I had not worked by hand). Six tests were **written after the model**, for mutants
I expected to pass or that had passed (`a_declaration_inherits_…`,
`a_packet_read_to_its_last_sample_…`, `a_failure_told_during_the_estimate_…`, the
watchdog's, the verdict before the declaration, the coarse weight), with the windows'
lengths, the count of words read and the divider's unit test: of these only one failed
at its first run, on my expectation (a reader away a sample before the stream's end loses
it to the overrun before the next declaration; it is not aborted by it). The others have
been seen to fail by mutation only (below).
Commands: `cargo test -p radio-phy --test g2_rx_handoff_schedule` — 18 passed;
`cargo test -p radio-phy --lib` — 6 passed.

**Mutations** (each applied to `rx_handoff.rs` in a private copy of the workspace, five
copies in parallel; the gate and the library's unit tests after each; runner
`target/handoff/mutate_handoff.py`, logs `handoff_mut.log` and `handoff_mut2.log` beside
it, not committed). A first run of 128 against the twelve tests then written: 114
failed and 14 passed. Those 14 are what the tests written after the model are for
(above), together with one change of the model (the remainder's register, finding 3) and
one mutant withdrawn because it changed nothing (two statements in another order). The
run on the fifteen tests: 128 mutants, 126 failed. **On the gate as committed, with the
review's eleven: 139 mutants, 137 fail** (`handoff_mut3.log`). They cover the offset's
arithmetic (the phase of e, d, the threshold, each sum's role, both signs of the
numerator, the divisor, the components), the divider (the early test, its sign, the
register's width, the number of steps, the comparison, each way of rounding, the sign,
the clamp), each term of the table's lengths, the tick a cycle either way, idle clocks,
the pins (a cycle late, the stream's gate, the end mark, each of the three kinds of beat
taken), the credit and its sense, each of the estimate's and the replay's read
conditions, the first beat's flag, tag and word, the offset's subtraction, the word's
sign, the width, both lateness checks, the verdict (once only, its length, the tail, the
patience, a failure, the kept flag, the strobe's tick, first or last, the tag), the hold's
end, the declaration (the inheritance and its condition, which mark, the tag's count, the
watchdog, the word, the start delay and the opening cycle, where the reader and the
replay start, the first phase, the tail), the rails and both rules' windows and counts,
the overrun's bound and its condition, and what a close keeps. The two that pass:
- *the skipped division's test with ≤ for <*: 256·|d|² is even and A² is odd
  (A = 2^(Q−1) − 1 for every valid table, the reviewer's reading), so the two never
  differ. An argument; not gated.
- *the starving check a sample short* (a reader left without the sample of the period
  that has just begun is not refused): the tick is derived from the pipeline's length in
  this model, so that sample is at the pins by construction and the case cannot be
  configured. The check's stricter half has not been seen to bite.

**Independent review** (a fresh agent in its own worktree on c578b5a; the code, ADR 0008
and the RTL headers, not the conclusions). It found no wrong result. By its own runs: the
clock model against `RxHandoffFixed` in 4975 runs (3000 at the defaults, half of them
with truncated frames; 1975 with other `HandoffConfig`, `FixedRxConfig`, `RxConfig` and
`HandoffTiming`; 11 798 acquisitions, some 26 700 strobes with wrong tags, repeats,
failures and both kinds of verdict at arbitrary cycles, rail bursts, 6 to 35 dB, ±40 ppm;
every kind of mark more than 900 times), ticks, rooms and each strobe's tick recomputed
by itself, and each period's beats in that period's first ready cycles: 0 mismatches, no
false refusal. The serial offset against `ltf_dc_offset_fixed` in 59 160 cases over 1479
valid configurations (Q 2 to 30, L 2 to 13, P 8 to 40; 17 813 saturated): equal, and
|d|² < 2^(2Q) at every table address. The numbers of the tables rebuilt (the buffer of 6
starving one cycle in seven; the history's spare 6 as the least over 3000 runs; the
widths; the cycle conventions against `rx_front.sv`, `nco.sv`, `ram_1w1r`). Its vectors
and scratch tests are not in the repo. Found, each corrected here:
1. **Ten mutants of its own that the gate let pass and that are not equivalent** (of 20
   tried): each rail tested on one component only (my `on_rails` put I on the upper and Q
   on the lower rail, never the other way: "both rails" was half true); the patience
   looked at before the hold's end; no release on a declaring sample; the rail flags
   cleared at a declaration; the overrun tested before the declaration; a count of 0; a
   window of 64; the back-off fixed at 4 (at a verdict and at a declaration); a tick in
   `acq_valid`'s own cycle refused. Three tests added
   (`each_rail_of_each_component_counts_and_a_declaring_sample_can_give_up_its_hold`,
   `a_hold_that_ends_at_a_declaration_and_a_loss_at_one_follow_the_models_order`,
   `the_back_off_is_the_receivers`) and one case in `what_cannot_be_built_is_refused`;
   the first of them failed once on my own expectation of the hold across an abort.
   Its ten, written again as eleven mutants of the runner, all fail now (one test each).
2. **Finding 1 was overstated** ("the model's pace needs no change"): restated above.
3. The numerator is 41 bits, not 42; a comment said |d| < 2·A (it passes 2·A by the
   table's rounding at four addresses; < 2^Q is what holds and what the width needs);
   `run_handoff`'s text named an error that cannot occur and did not say what an invalid
   configuration gives; `done` echoes the formula. Corrected or stated above.
4. What a tick asks of one cycle (above).
Not checked by it: a declaration during an estimate or within 20 periods of another (it
could not force one either: the closest pair in 1500 truncated-frame scenes was 305
samples apart), a tag's wrap, a reset in flight, R below 8, `acq_latency` other than 4,
other stage counts of the estimate, synthesis or timing, the history of this entry.

**What this is not.** Not RTL and not timing: the stage counts of what is not built are
allowances (an 18 × 12 and a 30 × 13 complex product, a 28-bit subtraction a divider
step). One clock (R = 8; R = 7 only as a refusal), one idle pattern, `FixedRxConfig` at
its defaults but for one run with a coarse weight, `RxConfig` at its defaults but for one
test with a back-off of 400 ns. Counter widths are not modelled (the model counts samples
without a limit). `EstimateRun::done` is the table's formula, not an observation: what the
gate observes is the first sample at the pins (153) and the first beat (161).

**What the RTL has to do in one cycle** (the reviewer's reading; allowances like the
stage counts, and a tick spread over several cycles would be another model):
- the tick: a verdict kept in T − 1 gives, in T, the hold's end (80 × an 11-bit count and
  two additions), its comparison with the sample count, the hold, the kind of mark
  against the new last sample, and the overrun's test;
- `ready` reaches control state: a beat taken in the tick's own cycle is counted before
  the tick compares the reader's position (comparisons "one short" prepared beforehand);
- a strobe in a tick's cycle is compared with the tag as it is after that tick's
  declaration.

**Not covered**
- A declaration while an estimate runs, or less than 20 periods after another: the
  schedule drops and restarts, and no scene of the real front declares twice that close
  (the model's own gate found none within the history's depth). The RTL's bench has to
  force it at `acq_valid`, and there is no model run to hold it to yet.
- A reset in flight. A replay started from outside on a chain that did not acquire (ADR
  0008, decision 5; R0-17).
- A tag that wraps (256 packets).

**Open (for the RTL of step 4b)**
- The rotator: `nco.sv` with a phase clear and a width parameter, or a block of its own.
- Whether the memory's output through a 13-bit subtraction into the rotator's first
  register closes timing, or costs a stage (the tick moves with it, the spare stays 8).
- Vectors: the pins a cycle at a time from `run_handoff` (`rvec`), testbench first.

## 2026-11-23 · G0 + G3 · R0-08d part d, step 4b: the hand-off's RTL (`rx_handoff`, `dc_estimate`)

**Blocks.** `hw/rtl/rx_handoff.sv`: the second history (`ram_1w1r`, 512 × 24), the tick,
the packet's state, the two sums, the replay's rotator, the buffer and the pins.
`hw/rtl/dc_estimate.sv`: the offset from the two sums (e, d, S, the numerator, two
restoring dividers). Golden: `RxHandoffFixed` for every value, `rx_handoff::run_handoff`
for every cycle, `rx_handoff::dc_offset_of_sums` for the offset. Gates:
`make -C hw handoff` (behind `rx_front`, through `hw/tb/handoff_chain.sv`),
`make -C hw dc_estimate`, and `make -C hw handoff_forced` (the hand-off alone with its
acquisitions forced, held to itself: added with the independent review, below).

**G0: the pins of `rx_handoff`**
- In: the front's own stream and reset (`in_valid`, 12-bit I and Q), `acq_valid` with
  `acq_fft` and `acq_cfo` from `rx_front` (four cycles after the sample's cycle); the
  verdict's strobe `sig_valid` with `sig_tag` (8), `sig_fail`, `sig_symbols` (11; above
  1366 is 1366) and `sig_patient`; `out_ready`.
- Out: `out_valid`, `out_end` with `out_kind` (0 packet, 1 stopped, 2 acquisition,
  3 overrun), `out_re`/`out_im` (13 bits), `out_first` with `out_cfo` and `out_tag`
  (meaning nothing on other beats); `hold`, a register.
- The schedule is the model's (the entry above): the tick six cycles after the sample,
  the offset registered 147 cycles after a declaration's tick, a buffer of 7, the verdict
  at the next tick.

**What the RTL settled of that entry's open points**
- *The rotator* is the hand-off's own: `nco.sv`'s four stages with the phase given per
  sample (zero at the window's first, a register stepped back by the CFO word at each
  read) and 13 bits out. `nco.sv` is untouched.
- *The memory's output through the 13-bit subtraction into the rotator's first register*
  closes: it is not among the probe's worst paths (below).
- *Sample counts* are relative to the window's first sample, 17 bits: the newest sample
  written, the reader's position, the replay's, the hold's end, the last sample. The
  window's age at the declaration is (samples written − 1 − `acq_fft`) modulo 512.
- *Resets:* `open`, `hold`, the mark's valid, the tag, the rail flags and their count,
  the sample count, the tick's shift register and the waiting acquisition; also the
  rotator's valids, the buffer's pointers and count, and `dc_estimate`'s clock and `done`
  (the review's list: these last look redundant by the same argument and were left; no
  mutant without them was run). Everything
  else of a packet hangs on `open` and is loaded by a declaration: nine resets I had
  written first changed nothing at the pins (mutation, below) and are gone.
- *What was read ahead* is dropped by the next declaration only: the pins show the buffer
  of an open stream, so the first version's flushes at a packet's end, a failure and an
  overrun changed nothing either.
- *The last sample* follows the hold's end at every tick; a declaration loads the hold's
  end alone.

**Order of work, as it was.** The vectors (`rvec handoff`) and the testbench came first,
but the RTL was written before the gate was ever run, and **the gate passed at its first
run** (0 mismatches in 1.8 million cycles, a cycle at a time). So the testbench was never
seen to fail on an unfinished block. What shows that it bites is mutation, and the first
mutation run showed how little the first vectors held: **of 163 mutants 48 passed.** The
gate was then rebuilt in two rounds (the offset's arithmetic into a module with a gate of
its own; 35 scripted segments; a probe of the offset; resets in flight followed by a
compared run), the RTL lost what the mutants showed to be without effect, and the numbers
below are the last ones. Neither of those two gates has failed on the RTL itself at any
point. **The RTL did have a defect, which they could not see and the independent review
found** (below): the third gate was written for it and failed on the RTL as it then was.

**Vectors**
- `hw/vectors/dc_estimate.txt` (`rvec dc_estimate`): 1736 lines `<cfo> <Σ₁> <Σ₂> <offset>`
  over 62 CFO words (none; the skipped division's edge 703, 704, 705 and their negatives;
  half a turn in 64 samples, the largest divisor; a whole turn; random ones) × sums of
  noise about an offset, of full-scale noise, of two symbols at opposite rails, of a
  constant (its own offset), of a constant and a half (ties), any 18-bit numbers, and
  −2^17 (a quotient of exactly −2048: the early test's edge). The tool refuses to write
  without both rails (118 and 85 lines), ties to even and to odd (101, 111), skipped
  divisions (180) and the edge (212).
- `hw/vectors/handoff.txt` (`rvec handoff`, 4.6 MB): per segment the ADC samples with the
  hold after each one's tick, the reader's pattern and the intervals it is away, the
  verdict strobes by cycle, every beat by cycle with its fields (or, for 10 segments,
  their count and a digest), and the cycle and value of each offset. The tool runs
  `run_handoff` on the testbench's clock pattern and **holds it to `RxHandoffFixed::push`
  period by period before it writes a segment.** 57 segments:
  - the front's long stream of short frames (7 to 12 frames, every seventh over full
    scale) with each of six reader patterns at w = 12, R = 8, and at w = 16, 8, 4 and
    R = 11, 16; the reader's verdict for its k-th stream one of eight kinds (a length;
    none; a failure; a patient length; another packet's tag; 5000 symbols; the next
    cycle; patient and far too long);
  - eight frames of 35 data symbols on a DC offset, one for each kind of verdict, two
    of them with a reader at three quarters of the antenna's pace;
  - 37 scripted segments, each made for one outcome that the tool checks before it
    writes: the release's windows (2 in 4 and not in 5; 24 in 32, not in 33, not 23),
    samples a unit inside each rail, a release by the declaring sample; strobes the cycle before a tick, in it and after;
    another tag, two of its own, a failure after a length, a second verdict periods later,
    a failure twice, a failure before any packet and during the estimate, a late length;
    an end mark waiting 600 periods; a reader 512 behind but for the beat of the tick's
    own cycle, and a cycle later; a length at the very tick of a loss; two frames 30
    samples apart with the first one's mark
    waiting, its last sample taken in the declaring tick's cycle and the cycle after, a
    loss at the very sample of the declaration and a sample before; two frames a SIFS
    apart with an abort, a length the cycle before the declaring tick, the old and the
    new tag in that tick's cycle, the patience inherited and not, and a hold that ends at
    the sample of the declaration (the gap found by search);
  - the watchdog: a frame told 5000 symbols and 5.4 ms of silence (beats as a digest).
  The tool refuses to write without every kind of mark, each kind of verdict, a release,
  an offset that is not zero, a period of more than 8 beats and a full buffer. Over the
  file: 333 715 samples, 147 acquisitions, 243 045 beats; marks 53 packet, 16 stopped,
  47 acquisition, 4 overrun; the history's spare down to 6 words.

**Evidence** (commit of this entry; `scripts/check.sh` green)
- `make -C hw dc_estimate`: 1736 vectors, 1736 offsets compared, 248 estimates abandoned
  by a new start, 0 mismatches. `done` in exactly the 17th cycle after `start` and in no
  other; the offset still there after the inputs have gone.
- `make -C hw handoff_forced`: 240 cases (a declaration 1 to 80 samples before another,
  three readers), 216 000 sample beats compared, 0 cases differ from the declaration alone.
- `make -C hw handoff`: four builds (W = 12, 16, 8, 4 at D = 4), six runs, 0 mismatches
  in each.

| Run | Segments | Samples | Resets in flight |
|---|---|---|---|
| W = 12, R = 8 | 52 | 298 031 | 150 |
| W = 12, R = 11 | 1 | 7303 | 3 |
| W = 12, R = 16 | 1 | 6413 | 3 |
| W = 16, R = 8 | 1 | 7653 | 3 |
| W = 8, R = 8 | 1 | 7489 | 3 |
| W = 4, R = 8 | 1 | 6826 | 3 |

- Compared in every cycle: `hold` against the model's value after the latest tick; a beat
  taken in exactly the cycles of the model's beats and no other, with its fields; the
  offset registered in the schedule's cycle, not the cycle before, with its value;
  `out_valid` and the pins the same with `out_ready` turned round (a beat waits for the
  reader in 478 152 cycles of the main run); no `out_first` on a mark.
- The first segment of a run is played straight after the power-on reset (registers
  without a reset and the memories from random values). Before every other one the same
  segment is played part of the way and reset for one clock, three times: five cycles
  after the sample of its first declaration; some way into the stream; further, with a
  reader that takes nothing. After the first two of those resets the whole segment is
  played and compared, as after the third. After a segment, a reset: no beat, no hold.

**Mutations** (each built from scratch in a private copy of `hw/`, five in parallel;
runner `target/handoff/mutate_handoff_rtl.py`, logs `handoff_rtl_mut.log`, `_mut2.log`,
`_mut3.log` beside it, not committed). Mutants of `rx_handoff.sv` against `handoff` at
W = 12 (R = 8 and 11) and, if both pass, at W = 4 and against `handoff_forced`; mutants
of `dc_estimate.sv` against `dc_estimate`.
- **First run, on the first vectors: 163 mutants, 115 fail, 48 pass.** Among the 48: the
  patient rule's count and window, the inheritance, five ways of taking a verdict, the
  overrun's conditions, which mark a declaration leaves, the dividers' early test, ties
  and rails, a quotient of 10 bits, an estimate a cycle long, twelve resets.
- Second run, after the first round (167 mutants): 18 pass.
- Third run, before the review (158 mutants): 6 pass.
- **Last run, on the gates and the RTL as committed, with the review's seven
  (`handoff_rtl_mut4.log`): 165 mutants, 159 fail, 6 pass.** Ten
  of the 159 are stopped by a simulation check of the RTL before the comparison says
  anything (a read and a write of one address in a cycle; a word for a full buffer); one
  of those, *words in flight survive a declaration*, passes at R = 11 and is stopped at
  R = 8 only. Two fail `handoff_forced` alone: the review's defect put back (45 of 240
  cases), and *a buffer of 8*, which is the same at the pins and is refused by that
  bench's look at the buffer's fill (7 is the least that keeps a beat a clock). The six:
  - *the acquisition's address and word follow the pins* (no latch at `acq_valid`):
    behind `rx_front` the pins do not move in the two cycles to the tick; alone it is not
    equivalent (the review's), and `handoff_forced` gives garbage only without the strobe
    in other cycles than those two;
  - *a mark taken also ends the stream*: a mark waits while the stream behind it stands
    at its end only if the reader took that stream's samples past the mark, which the
    pins' order forbids. My argument; no scene can be built for it;
  - *the dividers' early test with > for ≥*: at equality the steps give 2047 and a
    remainder of the divisor and the dividend's low bits (inside the register: the
    divisor and 2047 are below 2^28), which rounds to 2048, a rail by the RTL's own test
    of the twelfth bit (the vectors have the case: 212 lines);
  - *the dividers' comparison with > for ≥*: it changes a result only if a prefix of the
    dividend is an exact multiple of the divisor and the rest more than half of it, which
    needs a divisor below 2^11; the divisor is 64·|d|², at least 261 632 where the
    division is not skipped. My argument, checked by the reviewer;
  - *no reset of the estimate's clock* in `dc_estimate`: a stray `done` after power-on,
    which `rx_handoff` does not use (its own count of the 147 cycles hangs on `open`).
    Not equivalent for the module alone: its gate passes because no stray `done` lands in
    an idle cycle of this run;
  - *no reset of the tick's shift register*: a tick without a sample in the six cycles
    after a reset, which shifts one more flag into the rail window and nothing else.
    Not seen at the pins; I do not call it equivalent.

**Timing probe** (Vivado 2024.2, out of context, KV260 part, 6.25 ns,
`tools/syn/ooc_probe.tcl` with `dc_estimate.sv` as an extra source, on the RTL as
committed; excerpt appended to `docs/gates/reports/rx_front_timing_ooc.txt`):
**+1.693 ns, no failing endpoint of 2997.** 1242 LUTs, 785 registers, 18 DSP blocks,
1.5 block RAM tiles. The worst path is the tick: from the reader's position through the
comparisons to `open` (14 logic levels, 4.6 ns). The tick was the worst path in three
earlier versions too (+1.00, +1.57, +1.36 ns). **The probe sets a clock and no input or
output delays** (the reviewer's point): the paths from `out_ready` through the beat's
count and the tick's comparisons into `open`, `hold` and the mark, from the verdict's
pins, and from the buffer's read and the end's comparison to the output pins are not
timed. A reader whose `out_ready` is combinational is the risk. Not run: the open ASIC
flow (`dc_estimate` holds some 14 multipliers used once a packet).

**What this is not**
- The gate holds the RTL to the schedule model, and the tool holds that model to
  `RxHandoffFixed` on the same streams; it has no reference from outside the project.
- A declaration while an estimate runs, or within 20 periods of another: the real front
  gives none and there is no model run for a forced one. `handoff_forced` holds the RTL
  to its own run of the later declaration alone, for 1 to 80 samples between them at
  R = 8; that the front cannot declare twice within 16 samples is not shown anywhere.
- `out_cfo` and `out_tag` off a stream's first beat, I and Q on a mark: not compared (by
  contract, nothing). That `out_valid` stays up and the pins stay still between ticks
  while a beat waits: not checked as such.
- A tag's wrap; a reset longer than a clock or in the cycle of a tick; R below 8; D other
  than 4; a `sig_valid` held for more than a cycle.
- `hw/vectors/handoff.txt` is 4.6 MB, more than twice any other vector file.

**Independent review** (a fresh agent in its own worktree on b0489e3; the code, the
schedule model and ADR 0008, not the conclusions). On everything the front can produce it
found no mismatch: the RTL read line by line against `run_handoff`; 132 random segments
of its own through the gate (other seeds, one to three frames at random gaps, clipping
bursts, six reader patterns, random absences, strobes at random cycles and around ticks;
R = 8 to 13 and 24; W = 1, 4, 6, 8, 12, 15, 16), none refused by the generator's check
against `RxHandoffFixed`, 0 mismatches; 207 312 further vectors through `dc_estimate`,
0 mismatches; the arithmetic's bounds rebuilt; both vector files regenerated byte for
byte and this entry's counts checked. Its vectors are not in the repo. Found:
1. **A defect in the case this entry had called unproven.** A declaration within 16
   samples of the one before (the abandoned estimate still reading) left that estimate's
   last word, which arrives a cycle after the sums are cleared, in the new sums: 129
   words, a wrong offset, every beat of the new stream wrong (its forced bench: all of
   k = 1 to 16, none of 17 to 80). The first text here said "the RTL restarts the estimate
   and drops what was read ahead; unproven": false for those k. Corrected (the word is not
   taken in the declaring cycle), and its bench is the gate `handoff_forced`, which
   **failed on the RTL as it was: 45 of 240 cases** (k = 2 to 16 for each reader; at
   k = 1 the offset happens to round the same) and passes now.
2. **`out_valid` was looked at only where `out_ready` was up**: a block that waits for
   ready before it shows valid passed. The testbench now turns ready round in every cycle.
3. Mutants of its own that passed and are not equivalent: the overrun tested against the
   last sample of before the verdict (a length at the tick of the loss: a segment now), a
   unit inside each rail taken for the rail (a segment now), `out_first` on a mark
   (compared now), the acquisition's latch (above). All but the last fail now.
4. This entry's list of resets was incomplete; a comment's sum was 110 024 for 110 008;
   "at least 2^18" was 261 632; one product in `dc_estimate` relied on the tool widening
   it; a start in the finishing cycle overwrote the offset. Corrected.
5. The timing probe has no input or output delays (above); the buffer is a register array
   outside `hw/rtl/lib/`, as `det_a`'s line is.
Not checked by it: a tag's wrap, a reader asleep past 2^17 samples, a reset longer than a
clock or in a tick's cycle, R below 8, D other than 4, synthesis, mutants of
`dc_estimate.sv`, `scripts/check.sh`.

**Open**
- The decoder's side of the stream (R0-09's RTL): who gives the verdict and when, and
  whether its `out_ready` is a register.
- `det_a` serial after R0-08c, then the front with its hand-off through timing as one
  block, and the open ASIC flow on it (area against ADR 0008's 2.5 mm²).
- The enable of the correlators' arithmetic while no search is open (power).

## 2026-11-23 · decision · the search energy's upper bits: a bench of `rx_search` alone

Open since part d step 2 (#65, "*energy keeps 32 bits*: a gap of the gate"): the chain
cannot drive the search's energy above 32 of its 44 bits (38 at most at W = 16 by the
correlator's largest output), so the upper 12 bits and the comparison at full width are
tested by no gate. Three ways were put to the founder: a testbench of `rx_search` alone,
driven at its own inputs past what the chain can give (recommended); narrower widths cut
to what the chain reaches; formal properties later (G4).

**Decided (the founder, 2026-11-23): a bench of `rx_search` alone.** The 44 bits stay;
the bench drives the correlator's input port directly (full-scale values the chain does
not produce, energies up to the bound), with its reference from the model's search
arithmetic, and the mutant "energy keeps 32 bits" must fail on it. Order: after the
Viterbi decoder's RTL (R0-10, `viterbi.md`), before the data path's other blocks.

## 2026-11-23 · G3 · R0-08d: the bench of `rx_search` alone (`search_alone`)

The founder's decision above, carried out: `rx_search` is the top module, its correlator's
port driven with values the chain cannot give, against the model's own search.

**Reference.** The search's arithmetic and control (step 1's event, step 3's energy, window,
maximum and acceptance) moved out of `RxFrontFixed` into one private type, `LtfSearch`,
which the front now runs; `SearchAloneFixed` runs the same code at the correlator's output,
with step 4 (the decision in flight, `decision_latency` samples, an acquisition closing the
search) and the decision's result as an input. Evidence that nothing moved: `make -C hw
vectors` regenerates every committed file without a diff after the change, and
`crates/radio-phy/tests/rx_search_alone.rs` feeds `SearchAloneFixed` the events and
correlator outputs of `RxFrontFixed::push_traced` (frames, failed candidates, a tone; w = 12,
16, 8, 1, 4; L = 64, 20, 79, including L > 63 + w, where an acceptance is held back by a
decision in flight) and requires every energy, acceptance, acquisition and search state, sample
for sample. That test was mutated four ways (no close on an acquisition; acceptance with a
decision in flight; the result a sample late; the correlator's window a sample off): all four
fail (the second only after the segment with L > 63 + w was added: below that it is
equivalent, as the RTL's header says).

**G0 of the bench.** At W = 16 both components of every correlator output at −2^19 give
e = 16 · 2 · 2^38 = 2^43, the 44th bit (the test `full_scale_correlator_outputs_reach_the_
energys_top_bit`). Vectors `hw/vectors/search_alone.txt` (`rvec search_alone`), per (W, L):
every output at the negative rail (the bound, all energies equal: the first maximum kept, a
search acquired, then one whose decision fails and that closes by its deadline); the rails'
combinations in turn (energies near the bound that differ in their low bits only); two
heavy-tailed segments (each component's magnitude below 2^b, b uniform in 0 … 19, one in
sixteen at a rail) under random events and decisions, chosen by their seed for acceptances
where the energies' low 32 bits would choose another maximum; a peak late in the window, so
the search closes by its deadline with the decision in flight and an event on the
acquisition's sample opens a search it closes. `rvec` refuses to write a (W, L) without each
of: the bound for that W, energies and accepted maxima above 32 bits, a maximum the low 32
bits would not choose (9 to 18 per W), a tie with the maximum, an acquisition, a failed
decision, a deadline close, an event in an open search, a search opened at an acquisition.

**The testbench** (`hw/tb/tb_search_alone.cpp`): every energy in its cycle (sample edge
F + PATH_DELAY + 1), every sample's strobe with `searching` and the acceptance's six fields
(F + PATH_DELAY + 2), the ring read back after each acceptance as the decision reads it
(W + 1 words, oldest first). `acquired` in turn in the cycle of `acc_valid` (the earliest)
and in the cycle before the search takes sample n + L (the latest legal one: a cycle later
is the RTL's own `$error`). Before each segment a one-clock reset at one of four phases
after its first acceptance (the energy registered, the strobe, the ring being read, a
decision in flight with `acquired` remembered), the whole segment run again after it; junk
samples with their correlator outputs in flight at each end reset, and nothing may come out
after it.

**Result** (commit 40a5183, `make -C hw search_alone`, Verilator 5.054): five builds
W.L.PATH_DELAY = 16.64.19, 12.64.19, 8.20.7, 4.67.1 (L = 63 + W, the largest the RTL takes),
1.64.19, each at R = 8 and 13: **0 mismatches in all ten runs**; per run 5800 samples, 5090
to 5165 energies (2751 to 4271 above 32 bits), 14 to 23 acceptances, 5 to 10 acquisitions,
5 resets in flight.

**The gate bites** (`hw/rtl/rx_search.sv` mutated, `make -C hw search_alone`, then the chain's
gate `make -C hw search` on the same mutant):

| Mutant | `search_alone` | `search` (chain) |
|---|---|---|
| energy keeps 32 bits (the founder's named mutant) | **fails** (energy 142 of `full_scale`) | passes |
| energy keeps 43 bits | **fails** (the same) | passes |
| squares at 32 bits | **fails** (the same) | passes |
| squares lose their carry (39 bits) | **fails** (the same) | passes |
| comparison at 32 bits | **fails** (acceptance at 258 of `rails`) | passes |
| maximum kept at 32 bits | **fails** (acceptance at 248 of `full_scale`) | passes |
| ring written at 32 bits | **fails** (ring word 27 of `full_scale`) | passes |
| the square of a zero-extended input | **fails** (energy 142 of `rails`) | fails (the RTL's `$error`: `acquired` without a decision) |

Seven of eight pass the chain's gate: the gap recorded at part d step 2 was real, and this
bench closes it. (Mutation script in the session's scratchpad, not in the repository.)

**Not covered**
- L above 63 + W: the RTL refuses it at elaboration, and the model's held-back acceptance is
  covered by the model's test only.
- Resets longer than a clock; clock patterns that remove clocks; R below 8.
- The decision engine (`rx_decide`) on energies above 32 bits: it reads `acc_emax` and the
  ring at full width, but its own gate (`decide`) is on the chain's values.

## 2026-11-23 · G3 · R0-08d: the decision's T1 on full-width energies (`decide_t1`)

The open item of the bench of `rx_search` alone: `rx_decide` was gated (`decide`) on the
chain's energies only, which stay within 32 of their 44 bits.

**G0: where `rx_decide` sees the search's energies.** Two places, both in the choice of T1:
`keep <= acc_emax - (acc_emax >> 3)` at the strobe (`hw/rtl/rx_decide.sv:333`) and
`ring_data >= keep` over the grid's w + 1 words (`:358`), T1 the last offset that holds
(`acq_t1`, `:257`). Nothing else of the decision reads an energy: the sums are made from the
history. The model's rule is the same with one more condition, positions before the search's
deadline; that cut never acts on a candidate the search hands over (it accepts at
imax + 63 + w, before the deadline, so the whole grid is), and the RTL has no deadline input.
The narrowest honest bench is therefore the decision engine alone with T1 as its output.
keep ≤ 7/8 of the bound 2^43 < 2^43: its top bit is always 0 (the mutant that drops it is
equivalent; the register could be 43 bits).

**Reference.** `latest_start(emax, grid)` in `radio_phy::rx_front_fixed`, the rule moved
out of `RxFrontFixed::decide`, which now calls it (the grid cut at the deadline as before).
`make -C hw vectors`: no diff in any committed file. `crates/radio-phy/tests/rx_decide_t1.rs`:
the threshold worked by hand at full width (keep = 7·2^40 at emax = 2^43; ties; the low 32
bits deciding otherwise both ways; the shift floors).

**Vectors** `hw/vectors/decide_t1.txt` (`rvec decide_t1`): 240 candidates for each of
w = 16, 12, 8, 1; e(imax) = emax and every later word at most emax, as the search hands them;
maxima at the bound, the bound − 1, 2^42 + 2^34 (keep's low word 2^31) and log-uniform; the
words about keep (equal, ±1, ±2^32, across the low word's carry both ways, between keep and
emax, below); lapped, unlapped with T1 < 160 (no decision) and unlapped above. `rvec` refuses
a w without the bound, a tie at keep, a word above 32 bits at T1, a T1 that the low 32 bits
would place elsewhere (75 to 96 per w), or either unlapped case.

**Testbench** (`hw/tb/decide_alone.sv` + `tb_decide_t1.cpp`): `rx_decide` behind the real
`cordic_arb` and CORDIC; the ring the testbench's (81 words, the grid at the candidate's
address on, wrapping, every other word 2^44 − 1 or 0 in turn, garbage on `ring_data` when not
read); the history written a sample every 8 clocks; the strobe where the front would give it
(acc_n = imax + 189 + 2w, the write port 4 samples on: a first version with the strobe
anywhere stopped on `ram_1w1r`'s read-and-write check, the decision's history reads must stay
behind the write). At each `res_valid`: T1 and `res_sums`; every candidate delivered.

**Result** (commit 3499c7d, `make -C hw decide_t1`, Verilator 5.054): w = 16, 12, 8, 1 —
240 candidates each, 240 results, 75 to 80 with no decision, 122 to 130 T1 words above 32
bits, **0 mismatches**.

**The gate bites** (`hw/rtl/rx_decide.sv` mutated; built with `-Wno-fatal`, since a narrowed
mutant draws width warnings; the chain's gate `decide` on the same mutants):

| Mutant | `decide_t1` | `decide` (chain) |
|---|---|---|
| keep at 32 bits | **fails** (T1 of case 0: 406 for 402) | passes |
| keep drops its top bit (43 bits) | passes: **equivalent** (keep < 2^43 always) | passes |
| keep at 42 bits | **fails** (406 for 402) | passes |
| emax >> 2 | **fails** (37 for 36) | fails (T1 333 for 331) |
| emax >> 4 | **fails** (390 for 402) | fails (157 for 163) |
| comparison at 32 bits | **fails** (406 for 402) | passes |
| ring word truncated to 32 bits | **fails** (155 for 402) | passes |
| > for >= | **fails** (486 for 488) | fails (442 for 15) |

Every mutant of the width passes the chain's gate and fails this one. (Mutation script in
the fork's scratch, not in the repository.)

**Not covered**
- The deadline's cut (unreachable from the search; no input).
- Resets in the middle of a decision (gate `decide` has them on the chain's values).
- The sums and phase words on this bench (the history is not a frame).

## 2026-11-28 · G3 · `rx_handoff`: the adds behind the history's read, each mapped by itself

For the silicon probe (`silicon_probe.md`, this date: with the history as the PDK's
512 × 32 SRAM macro `rx_handoff` alone missed 160 MHz by 0.96 ns, the macro's 3.9 ns read
followed in the same cycle by the offset's sums and by the replay's subtraction). No change
of function, model, schedule or vectors: the four adds `s1/s2 += w` and the two
subtractions `y0 = w − dc` are now instances of `hw/rtl/lib/add_alone.sv` (the subtraction
as an add of `−dc`, which is registered long before the word; the same 13 bits), as
`rx_channel`'s adds are since 2026-11-27. `hw/Makefile` lists `add_alone.sv` for the two
gates.

**Gates** (working tree on e87bec3 plus this change): `make -C hw handoff`: the six
configurations, 0 mismatches (R = 8, W = 12: 53 segments, 9 000 080 cycles, 645 277 beats);
`make -C hw handoff_forced`: 240 cases, 0 differ; `make -C hw lint` clean.

**Mutants** (each fails `make -C hw handoff`, R = 8, W = 12; restored by copy and the gate
rerun, 0 mismatches): `u_s1_re`'s operand `w_im` for `w_re` (430 723 mismatches); `ndc_re`
without its sign (422 323); `u_s2_im` adding to `s1_im` (433 417). A fourth, `u_y0_im`
taking `ndc_re`, does not pass lint (`ndc_im` unused) and so was not simulated.

## 2026-11-28 · G3 · `dc_estimate`: the four products of S·d*, each mapped by itself

For the silicon probe (`silicon_probe.md`, this date: inside the flattened `rx_handoff`
with `rx_data` the paths into `m_ri`, `m_rr`, `m_ir` and `m_ii` were 1.16 ns short of
160 MHz after placement, where `rx_handoff` alone closes on them by 0.26 ns). No change of
function, model, schedule or vectors: the four 31 × 13 signed products are instances of
the new `hw/rtl/lib/smul_alone.sv` (`y = a · b`, signed, exact in 44 bits, kept as a
module through synthesis), sign-extended to the numerator's 45 bits as before.
`hw/Makefile` lists it wherever `dc_estimate.sv` is.

**Gates** (working tree on cb1191a plus this change): `make -C hw dc_estimate`: 1736
vectors, 0 mismatches; `make -C hw handoff`: the six configurations, 0 mismatches;
`make -C hw handoff_forced`: 240 cases, 0 differ; `make -C hw lint` clean.

**Mutants** (each fails `make -C hw dc_estimate`; restored by copy and the gate rerun, 0
mismatches): `u_m_ri` with `d_re` for `d_im` (2704 mismatches); `u_m_ii` with `ss_re` for
`ss_im` (2642); `smul_alone` taking `a` as unsigned (3253).

## 2026-11-28 · G3 · `dc_estimate`: the four products of e·Σ₁, each mapped by itself

For the silicon probe (`silicon_probe.md`, this date, the entry on `rx_handoff` with
`rx_data`: with the four products of S·d* mapped by themselves the worst path of all three
seeds ends at `pe_im[29]`, −0.05, +0.16 and +0.19 ns at 160 MHz). No change of function,
model, schedule or vectors: the four 11 × 18 signed products of `pe = e · Σ₁` are instances
of `hw/rtl/lib/smul_alone.sv` (exact in 29 bits), and `pe_re`, `pe_im` are their
difference and sum in 30 bits as before. Two products and an add are still one cycle.

**Gates** (working tree on e16278c plus this change): `make -C hw dc_estimate`: 1736
vectors, 0 mismatches; `make -C hw handoff`: the six configurations, 0 mismatches (R = 8,
W = 12: 53 segments, 9 000 080 cycles, 645 277 beats); `make -C hw handoff_forced`: 240
cases, 0 differ; `make -C hw lint` clean.

**Mutants** (each on a private copy of `hw/`, each fails `make -C hw dc_estimate`):
`u_e_rr` with `s1_im` for `s1_re` (3848 mismatches); `u_e_ir` with `e_re` for `e_im`
(3768); `pe_im` as a difference (3769). A fourth, `pe_re` taking `e_ri_w` for `e_ii_w`,
does not pass lint (`e_ii_w` unused) and so was not simulated.

**Not shown here:** whether it closes the path. Runs `HF1` to `HF3` (seeds 1 to 3, the
set-up of `HE1` to `HE3`) were started on the server with this tree; their result goes to
`silicon_probe.md`.

## 2026-11-29 · G3 · `rx_handoff`'s rotator and `dc_estimate`'s |d|², each product mapped by itself (ADR 0011)

Under ADR 0011 (the founder, 2026-11-29: wide adds and products as instances of the
`*_alone` modules of `hw/rtl/lib/`, so that the open flow's synthesis maps each by
itself). No change of function, model, schedule or vectors. `hw/Makefile` names the four
modules once (`ALONE`) for every block that uses them. Working tree on b1533bf (the
branch of PR #104 before its squash into 5021747; `hw/` equal to it but for one comment
line) plus the sweep; `make -C hw lint` clean. Mutants each on a private copy of `hw/`.

`rx_handoff`: the rotator's four products (`u_m_rc`, `u_m_is`, `u_m_rs`, `u_m_ic`,
13 × 11 signed) are `smul_alone`. `dc_estimate`: the two squares of |d|² (`u_dq_re`,
`u_dq_im`, 13 × 13 signed) likewise; `pa = Σ₂ · A` is a product by a constant and stays.

**Gates:** `make -C hw dc_estimate`: 1736 vectors, 0 mismatches; `make -C hw handoff`:
the six configurations, 0 mismatches; `make -C hw handoff_forced`: 240 cases, 0 differ.

**Mutants:** `make -C hw handoff` fails on `u_m_rc` with `s2` (223 385 mismatches),
`u_m_ic` with `y2_re` (223 814), `p3_re` as a sum (223 287), `p3_im` as a difference
(223 755); `make -C hw dc_estimate` fails on `u_dq_re` as `d_re · d_im` (3695) and on
|d|² as a difference (3975). Two that made a wire unused did not pass lint and were
not simulated.

**Not shown here:** what it does to timing; the probe's runs go to `silicon_probe.md`.

## 2026-11-29 · G3 · the receiver front's products, each mapped by itself (ADR 0011)

Under ADR 0011 (accepted 2026-11-29): every product of the front whose narrower operand
is 8 bits or more is an instance of `hw/rtl/lib/smul_alone.sv` or `mul_alone.sv`. No
change of function, model, schedule or vectors. Working tree on fb15ff3 (main) plus the sweep;
`make -C hw lint` clean. `hw/Makefile` names the modules (`ALONE`) for the front's targets.

- `nco`: the rotation's four products (13 × 11 signed); their sum and difference stay.
- `det_a`: the sixteen products of stage 1 (D × D signed, exact in 2D bits and
  sign-extended where they are summed; the function `mul` is gone), the two squares of
  C and P1·P2 (unsigned). `THETA_NUM · pp` is a product by a constant and stays.
- `ltf_corr`, `ltf_corr1`: the 4 · SLOTS products of a sum by a tap, in a generate loop.
- `rx_search`: the two squares of |c|².
- `rx_decide`: the six squares of the tail's sums, the two of the energy, and the four
  products of the estimates' correlation na · conj(nb) (12 × 12 signed, exact in 2E bits
  and sign-extended where they are summed; found left in the body by the pre-PR
  review). `en · LTF_TAP_ENERGY` is a product by a constant and stays.

**Gates** (0 mismatches each): `make -C hw nco` (8554 outputs), `ltf_corr` (9517
outputs), `det` (18 943 samples), `latch`, `search`, `search_alone`, `decide`,
`decide_t1` (240 candidates, both widths), `front` (78 810 samples, both configurations),
`handoff` (the six configurations); `handoff_forced`: 240 cases, 0 differ.

**Mutants** (each on a private copy of `hw/`):
- `make -C hw nco` fails on `u_m_rc` with `s2` (8199 mismatches), `u_m_ic` with `y2_re`
  (7869), `p3_re` as a sum (6881), `p3_im` as a difference (8430).
- `make -C hw det` fails on `u_m_kr_xr` with `x_im` (8813), `u_m_oi_qr` with `o_re`
  (7248), `u_m_kr_kr` with `k_im` (5081), `u_m_qi_qi` with `q_re` (5141), `a_im1` as a sum
  (9570), `u_sq_re` with `c_im` (7510), `u_pp` as P1² (1205). **One passes:** `so1` summed
  in 2D bits before its extension (0 mismatches). It differs only when both components of
  a sample are −2^(D−1): the sum of the squares is then 2^(2D−1), outside a signed sum
  of 2D bits. The vectors hold no such sample, and with D = 13 the input can be one
  (no saturation before it). Not an equivalent mutant; the gate does not bind that
  case. **Open:** a directed sample (both components at −2^(D−1)) in `det`'s vectors.
- `make -C hw ltf_corr` fails on `u_ra` with the other tap (9498), `u_ia` with the other
  tap (9502), `u_ib` with its sum negated (9500).
- `make -C hw search_alone` fails on `u_sq_re` with `c_im` (5474), `u_sq_im` with `c_re`
  (4822).
- `make -C hw decide` fails on `ltf_corr1`'s `u_ra` and `u_rb` with the other tap (342,
  296), its `u_ia` with the sum negated (169), `rx_decide`'s `u_qa_re` with `ta_im` (306),
  `u_qb_im` with `tb_re` (306), `u_qs_re` with `ts_im` (68), `u_ez_re` with `z_im` (305),
  the energy as a difference (1531), `u_n_rr` with `nb_im` (361), `u_n_ii` with `nb_re`
  (452), `u_n_ir` with `na_re` (390), `u_n_ri` with `na_re` negated (421), `pr_re` as a
  difference (585), `pr_im` as a sum (421). The gate `decide_t1` passes the first eight of these
  (`ltf_corr1`'s and the squares) (run by mistake against it first): it compares T1's words, not the
  tail's sums; they are `decide`'s.
- Three that made a wire unused did not pass lint and were rerun in the forms above.

**Not shown here:** what it does to timing; the front has not been through the open flow
since (`silicon_probe.md`). The front's wide adds are not swept: the ADR keeps an add
behind products in the body until a probe shows it failing.

## 2026-11-30 · G3 · `det_a`: the threshold's sum, constant product and comparison as one sum in stage 4

For 160 MHz (`silicon_probe.md`, 2026-11-29: `det_a` alone missed it by 1.40 ns in stage
3, with every product already a module). Stage 3 now registers the three products only
(`sq_re3`, `sq_im3`, `pp3`); stage 4 decides 2^16·(sq_re + sq_im) ≥ THETA_NUM·P1·P2 as the
sign of one sum, in the new `hw/rtl/lib/sumge_alone.sv` (y = Σ a ≥ Σ b, exact, parameters
widths and counts only): the left side's two operands shifted, the right side as P1·P2
shifted to each set bit of `THETA_NUM` (six operands). `lhs3` and `rhs3` are gone. The
same function and the same latency (fire and the event 4 edges after the sample's), so no
change of model, schedule or vectors, and none in `rx_latch` or `rx_front`. Elaboration
stops if the operands do not fit `CMP_W` or the shifts do not add up to `THETA_NUM`.
Working tree on 6588f4a (main) plus the change.

**A gate of the module's own**, `make -C hw sumge` (`hw/tb/tb_sumge.cpp`, in `make -C hw
all`): `sumge_alone` at W = 80, NA = 2, NB = 6 against exact 128-bit sums, 1 000 004
cases: the four corners, 400 000 random, 200 000 constructed equalities each with its two
neighbours. 0 mismatches (591 903 true).

**Gates** (0 mismatches each): `make -C hw lint` clean; `sumge`; `det` (18 943 samples,
5302 fires, 1306 events), `latch`, `front`; `scripts/check.sh` green on the tree as
committed but for the journals and a sentence of `sumge_alone.sv`'s header.

**Mutants** (each on a private copy of `hw/`):
- `make -C hw det` fails on: the left side's first operand shifted by 15 (1355
  mismatches), its second by 17 (779), `sq_im3` halved (719); every shift of the right
  side one more (1638; `make -C hw front`: 6), the lowest set bit's operand zero (5), the
  set bits taken as the clear ones (11 136); in `sumge_alone` the right side added
  (13 689), the sign inverted (18 147), the last left operand dropped (880), the last right
  operand dropped (3512).
- `make -C hw sumge` fails on: y as a strict comparison (200 038 mismatches: the
  equalities), y true also at Σ a − Σ b = −1 (200 041), the sign inverted (all), the right
  side added (408 101), an operand of either side dropped (199 982, 404 746).
- Elaboration stops on: the k-th shift taken from the (k+1)-th set bit (the shifts then
  add up to 21665). `make -C hw det` passed this one before the check was there: the
  constant 3 off moves no sample of the vectors across the threshold.
- **One passes every gate:** `pp3 <= pp + 1`. It differs only when 2^16·|C|² −
  21668·P1·P2 is in 0 … 21667, and no sample of `det`'s vectors is that near the
  threshold. So this gate does not bind `det_a`'s threshold to better than a few parts
  in 10^4 of the constant, before this change either; the model's own tests are where the
  constant is bound (not rechecked here). Not an equivalent mutant. **Open:** a sample at
  the threshold in `det`'s vectors.

**The pre-PR review** (an independent agent, 2026-11-30) did not refute the equivalence:
by widths (no side reaches 2^80; the squares are never negative, bit 63 never set), and
by a comparison of its own, not in the repo, of the old and the new expressions and an
exact reference on 6.2 million register values with constructed equalities, 0 mismatches.
It found the zero operands of the first form (below) and the missing checks at
elaboration.

**The open case of the entry above** (a sample with both components at −2^(D−1), where a
mutant of `so1` passes): by reading, not by a gate, it does not reach `det_a` in the
front. Its input is `dc_block`'s y = x − the tracked DC; x is a 12-bit ADC's (−2048 …
2047) and the tracked DC stays between the samples it has seen, so y ≥ −4095 while
D = 13 needs −4096. It stays a hole of `det_a` taken alone.

**Not shown here:** the timing; it is in `silicon_probe.md`, this date.

## 2026-11-30 · G3 · `rx_search` and `rx_decide`: three paths that failed 160 MHz in the front whole, moved inside the blocks

The front whole missed 160 MHz in three places (`silicon_probe.md`, this date, the runs
`m1`). Each is changed inside its block: no result and no cycle of a result at a block's
port differs, so the model, the schedule (`radio_phy::rx_decision`) and the vectors stand
as they are. (One probe does differ between results: `res_energy` shows the growing sum a
cycle later; nothing reads it before the result, and the gate samples it with the result.)

1. **`rx_search`, |c|².** `pair <= sq_re + sq_im` had two 20 × 20 squares and their sum in
   one cycle. Now the squares are registered by themselves (`sq_re1`, `sq_im1`, cycle
   C + 1); a cycle on, the energy's next value takes both as terms of one sum,
   e + re² + im² − the square W back, in the new `hw/rtl/lib/sum_alone.sv`
   (y = Σ a − Σ b modulo 2^W; ADR 0011), and the line of squares takes re² + im² through
   `add_alone`. e is registered in C + 2 as before.
2. **`rx_decide`, the rotation's energy.** `en <= en + z_re² + z_im²` stood behind the
   NCO's output register with both squares. Now the squares are registered (`ez_re`,
   `ez_im`, with `ez_v`), and `en` takes both a cycle on (`sum_alone`, no operand
   subtracted). `en` is complete one cycle later than before; the rules read it (`rhs`,
   `en_pos`) after the last correlation's squares and sums, which the correlator alone puts
   more than seven cycles behind the last rotated sample.
3. **`rx_decide`, the history's read.** The memory's output went through `round_sat`
   (13 → 12 bits, half to even) into the multiplier's input registers. The narrowing is
   now made once, at the write, from the DC blocker's register: v = `round_sat`(y) = q + up,
   q = y without its low bit, and the word holds y and, a component, three carries (carry g
   = up with every bit of q below group g set), 32 bits in place of 26, the width of the
   512-word macro. A read is followed by three 4-bit increments, group g of q plus carry g,
   nothing rippling between groups. The NCO's input still reads y. The two sides are
   modules, `hw/rtl/narrow_wr.sv` (`round_sat` and the carries) and `narrow_rd.sv`, with a
   gate of their own, `make -C hw narrow` (in `make -C hw all`): every y through both,
   against `round_sat` and against the rounding written out in the testbench (floor, half
   to even, saturate), in rx_decide's shape (13 → 12 bits, groups of 4: 8192 values, 1
   saturated, 2047, 255 and 15 words with the first, second and third carry) and two more
   (16 → 12 by 3, 13 → 8 by 2). 0 mismatches. The gate fails a build in which a group
   never carries or nothing saturates.

**Gates** (0 mismatches each, on the tree as committed, 3677d26): `make -C hw lint` clean;
`narrow`; `search` and `search_alone` (every build), `decide`, `decide_t1`, `front`
(every R, D, W build), `handoff`.

**Mutants** (each on a private copy of `hw/`):
- Change 1, `make -C hw search_alone` fails on (mismatches): a bit forced in `sq_re1`
  (5598); im² twice in the energy's sum (5097); re² twice in the line of squares (4986);
  im² halved in the sum (6536; `make -C hw front`: 10); the newest square subtracted in
  place of the oldest (5096); the squares taken a cycle late (6125); in `sum_alone` the
  right side added (6187), the last left operand dropped (6242), the left operands not
  summed (6499). `make -C hw search` fails on the second, third and seventh of these too
  (the energies differ and the search's own check stops the simulation).
- Change 2, `make -C hw decide` fails on: a bit forced in `ez_re` (69); `ez_im` halved in
  the sum (168; `front`: 2); `ez_re` doubled (152); the energy taken past the 128th
  rotated sample (97), or short of it by one (62); `sum_alone`'s left operands not summed
  (2021).
- Change 3, `make -C hw narrow` fails on: up set also at the largest q (2 mismatches: the
  saturation corner, y = 4094 and 4095); a carry made from one bit of q too few (272); up
  inverted (all 8192); the last group's carry never set (15); the groups' carries in
  reverse order (2032); the carry subtracted (2047); the second group's carry dropped for
  negative y (128). `make -C hw decide` fails on: a carry made from one bit of q too few
  (480); the carries of the two components mixed at a read port (410, 418) or swapped at
  the write (493); `make -C hw front` on the carries in reverse order (192). Before the
  two sides were modules (the first form, functions in `rx_decide`, the same logic),
  `decide` failed nine such mutants (222 to 487 mismatches) — and passed the first of the
  list above, which is why the gate `narrow` exists (the review, below).
- **Two pass every gate, both by construction:** in change 1, `sq_re1` sign-extended into
  the sum in place of zero-extended (its top bit is never set: a square of a 20-bit value
  is at most 2^38 in 40 bits); in change 2, `en <= en_next` without its `!acc_valid` (a
  decision's rotation never runs into the next acceptance; the guard is the same one every
  sum of this block has).
- `make -C hw decide_t1` passes mutants of changes 2 and 3, as it must: it compares T1,
  not the sums.

**The pre-PR review** (an independent agent, 2026-11-30, on the first form of change 3)
did not refute the three changes: widths (e ≤ 2^43 in 44 bits, the energy ≤ 2^30 in 31),
the cycles in which `pair`, `e`, the ring's write and `en`'s readers see their values, for
every W from 1 to 16, an early decision, an acceptance or a reset in the middle; and a
harness of its own, not in the repo, of the carries against `round_sat` on every y (0
mismatches, in five shapes). It found:
- **A hole of the gates:** a mutant of the carries wrong only at y = 4094 and 4095 passed
  `decide`, `decide_t1` and `front`: no vector puts a full-scale sample into a decision's
  windows, and the corner had moved out of `round_sat`, whose own gate has it. Closed by
  the gate `narrow` above.
- That `res_energy` is not the same in every cycle (the note at the top), a line of
  `front_mem_blocks.sh` that still said 512 × 26, and that the journals were not yet
  written. All three are in this PR.
- Three more mutants that pass every gate, of the same kind as the second of the two
  above: `ez_v` without its reset, and the energy's two `!acc_valid` taken away one at a
  time. They differ only with an acceptance while a decision is in flight, which
  `rx_search` excludes (the check at elaboration on L, and its simulation check). The
  guards stay.

**Not shown here:** the timing; it is in `silicon_probe.md`, this date. The flow's front
end on `sum_alone`'s port with no operand to subtract is shown there by the runs.

## 2026-11-30 · G3 · `det_a`: each square of stage 3 as three half-width products, summed in stage 4

In the front whole the square of C in stage 3 (`c_im` → `sq_im3`, a 32 × 32 signed product
a cycle) was the least setup margin after the three changes above, and failed in two runs
of five (−0.08, −0.29 ns; `silicon_probe.md`, this date). Changed inside the block: no
value and no cycle at a port differs (`fire` and `event_o` 4 edges after the sample, as
before), so the model and the vectors stand.

- With c = hi·2^H + lo (H = C_W / 2 = 16; hi the upper half, signed; lo the lower,
  unsigned), c² = hi²·2^(2H) + lo² + hi·lo·2^(H+1). Stage 3 makes hi², lo² and hi·lo of
  each component (two `smul_alone` and one `mul_alone`, 16 × 16 and 16 × 17 bits, in
  place of one 32 × 32) and registers {hi², lo²} as one word (the two do not overlap) and
  hi·lo with its sign bit inverted, which is hi·lo + 2^(C_W−1), unsigned.
- Stage 4's `sumge_alone` sums them with the threshold: four operands on the left in
  place of two, and the two offsets as a constant on the right, 2^65. The constant is a
  parameter of the module, `KB` (new; y = Σ a ≥ Σ b + KB), folded inside it: a constant
  operand at its ports is not free (entry of this date on the block alone).
- 2 × 32 more flip-flops in stage 3 (the squares' 2 × 64 bits become 2 × 96).

**Gates** (0 mismatches each, at d2b3ae5): `make -C hw lint` clean; `make -C hw sumge` in
the new shape (W = 80, NA = 4, NB = 6, KB = 2^65: 1 100 004 cases, 525 858 true; the
equalities Σ a = Σ b + KB and their two neighbours shared among the four operands, and
small sums around the constant); `make -C hw det` (11 segments, 18 943 samples, 5302
fires, 1306 events); `scripts/check.sh` green (every gate that holds `det_a`). The gate
`sumge` was changed first and failed to build against the module without `KB`.
After the review (below), at the commit of this entry: `make -C hw det_ge`, new, in
`make -C hw all`: 2 763 725 cases, 1 701 035 true, 294 699 exact equalities, 345 792 with
|C| of 2^30 or more, 0 mismatches; `scripts/check.sh` green again.

**Mutants** (each on a private copy of `hw/`; 18, two of them run through `front` as
well; every one fails its gate on mismatches):
- `make -C hw det`: the cross term a bit low (1407); its sign bit not inverted, real part
  (5347), imaginary (7186), or taken from the other component (3036); the constant half
  (11 138), with a second bit (4513), or not subtracted in the module (11 151); {lo², hi²}
  for {hi², lo²} (13 843); lo taken a bit high (844); the imaginary part's hi from the
  real part (3480); lo sign-extended into the cross product (1514); a square's shift a bit
  low (894); lo² without lo's top bit in one factor (78); hi² negated (10 713).
- `make -C hw sumge`: the constant not subtracted (371 247), added (498 128), one more
  subtracted (200 017, the equalities); the last operand of a left out (416 992).
- `make -C hw front`: the cross term's sign bit not inverted (43), the cross term a bit
  low (15).
- Four first forms failed lint only (an unused signal or parameter) and are not counted;
  each was rerun in a form that compiles, above.

**The pre-PR review** (an independent agent, 2026-11-30 to 12-01) did not refute the
change: the identity and every width by derivation; `main`'s `det_a` beside the branch's
with every port compared each cycle (2 457 268 cycles with gaps, clears and resets, 0
differing; a harness of its own, not in the repo); thirteen mutants of its own. It found:
- **A hole of the gates.** Three mutants passed `sumge`, `det`, `latch`, `search`,
  `decide` and a build of `front`: the constant one more (wrong only at equality of the
  two sides); the cross term's second bit a copy of its sign (wrong only for |hi·lo| of
  2^30 or more); hi² zero for hi = −2^15 (not reachable: |C| < 2^31). Every vector comes
  through a 12-bit ADC and keeps |C| under 2^29, and `sumge` has the constant typed in,
  not `det_a`'s. The old square had the same range unseen, but as one `*`.
  **Closed by the gate `det_ge`** (`hw/tb/tb_det_ge.cpp`): `det_a` itself, stage 2's
  registers written by the testbench, the comparison against exact 128-bit arithmetic
  over any C of 32 bits and P of 31, thresholds within ±2 of each C's own, constructed
  equalities. On private copies it fails all three (294 699 mismatches, every equality;
  2318; 34 613) and five more: the cross term's sign bit not inverted (1 085 175), lo
  sign-extended (423 281), the constant half (803 531), lo without its top bit in the
  cross term (423 189), `≥` made `>` in `sumge_alone` (294 699).
- `KB` is a parameter that is not a width, and `sumge_alone` has a gate of its own,
  against ADR 0011's decision 3 as written: the ADR is amended in this PR.
- `sumge_alone`'s header still said eight operands; wording of the journals. Corrected.

**Not shown here:** the timing, in `silicon_probe.md`, this date. The probe's runs are
from d2b3ae5's `hw/`; the commits after it change no RTL but a comment. **Open, as
before:** a sample at the threshold in `det`'s vectors (the equalities are in the gates
`sumge` and `det_ge`).

## 2026-12-01 · G3 · `det_a`: the four running sums of stage 2 as `sum_alone` instances

Stage 2's sums (C's two components, 32 bits; P1 and P2, 31 bits: the sum, plus the term
entering, minus the term leaving) were expressions in the block's body, above ADR 0011's
width for an add. In the receiver whole, seed 2, the flow's repair put 41 buffers in
series into `c_re`'s sum (−0.57 ns; `silicon_probe.md`, this date). Each is now an
instance of `lib/sum_alone.sv` (NA = 2, NB = 1), the leaving term gated by `sub1` at the
port as before. No value and no cycle differs anywhere: the registers, their enable and
their reset are as they were.

**Gates** (0 mismatches each, at 3765d52): `make -C hw lint` clean; `make -C hw det`
(11 segments, 18 943 samples, 5302 fires, 1306 events); `make -C hw det_ge` (2 763 725
cases); `scripts/check.sh` green.

**Mutants** (each on a private copy of `hw/`; 11, every one fails its gate on
mismatches). `make -C hw det`: the imaginary sum fed the real sum's register (3165); the
entering term of C not sign-extended (12 308); P2's leaving term taken when `sub1` is low
(4826); `sum_alone` adding b (2494); the leaving term of C's real part mixed with the
imaginary's (9230); P1's with P2's (4046); P2's entering term mixed with P1's (3855); C's
imaginary register mixed with the real sum (8835); P1's with P2's sum (3698); P1 fed back
without its lowest bit (10). `make -C hw front`: the leaving term of C's imaginary part
negated (50). Five first forms failed lint only (an unused signal) and are not counted;
each was rerun in a form that compiles, above. `make -C hw det_ge` passes a mutant of
stage 2, as it must: it writes stage 2's registers itself.

**The pre-PR review** (an independent agent, 2026-12-01) did not refute the change: the
widths and signs of every operand by reading, and `main`'s `det_a` beside the branch's
for 20 M cycles at full scale with gaps, clears and resets, C, P1, P2 and every output
compared each cycle (0 differing; a harness of its own, not in the repo; it fails two
mutants). Six more mutants of its own fail `det`. It found:
- **A hole of the gates, older than this change:** P1's top bit dropped in the feedback
  passes `det`, `front`, `latch`, `search` and `decide`. No vector takes P1 or P2 to 2^30
  (a 12-bit ADC; P can reach 48·2^25), and `det_ge` writes stage 2's registers itself.
  For this change the reviewer's harness covers that range. **Open:** a full-scale segment
  in `det`'s vectors, from `rvec`.
- Wording of the probe's entry of this date. Corrected.

**Not shown here:** the timing, in `silicon_probe.md`, this date.

## 2026-12-01 · G3 · `det_a` alone at full scale: the gate `det_y`

Closes the hole of the entry above (the review of the running sums): through a 12-bit ADC
and the DC blocker no vector of `det` takes P1, P2 or |C| to 2^30, so a mutant of a sum's
top bit passed every gate. The blocker's output is 13 bits and the detector's sums are
sized for it (|C|, P up to 48·2·4096² < 2^31); only the detector alone, fed y directly,
reaches them.

- **Model:** `rx_front_fixed::detector_a_trace_fixed` (new, public): detector A and the run
  counter on y given directly — `detector_trace_fixed`'s second half, the same `DetFixed` —
  returning C, fire and event a sample. Two tests in the module: on the blocker's outputs
  it gives the detection path's fire and event (1500 samples with events and quiet
  stretches); and at full scale (components of ±4095, a share of samples repeating at lag
  16) C and fire equal the sums written out from the definition over each window of 48
  products (not the running sums), with more than 200 samples firing, 200 not, 200 with
  |C| ≥ 2^30 and 2000 with both energies ≥ 2^30. Mutants on a private copy of the
  workspace: P1's bit 30 cleared in the running sum fails the second test (fire at 842);
  the leaving term of C's imaginary part added (C at 433).
- **Vectors:** `rvec det_y` → `hw/vectors/det_y.txt`, five segments, 14 000 samples: each
  takes a sample from the one 16 before with a probability that changes along it (8 to 0
  of 8), so the metric crosses the threshold both ways with the sums large. Components of
  ±4095; of −4096 and 4095; the earlier sample turned by a quarter either way; by a half;
  any 13-bit value. The generator fails if a segment of the first four holds fewer than
  500 samples that fire, 500 that do not, 500 with |C| ≥ 2^30 or 1000 with both energies
  ≥ 2^30 (the fifth, any value, peaks at 2^29.4: 500 firing, 500 not), or all hold fewer
  than 100 events. The metric crosses the threshold with the energies large, never with
  |C| ≥ 2^30 (next paragraph).
- **Gate:** `make -C hw det_y` (in `make -C hw all`; `hw/tb/tb_det_y.cpp`): `det_a` alone,
  C at `c_valid` one edge after the edge that takes the sample and fire/event three edges
  after it (the 4 of `det` less the blocker's one), idle cycles between samples, junk in
  flight at each reset. **14 000 samples, 7998 fires, 1965 events, 5014 with |C| ≥ 2^30,
  0 mismatches**, at the commit of this entry; `scripts/check.sh` green.

**Mutants** (each on a private copy of `hw/`). `det_y` fails on: P1's top bit dropped in
the feedback (3279 mismatches; passes `det`, as the review found); P2's (3279); C's
imaginary part's (9356). `det_y` passes, as `det` does, the two mutants that only
`det_ge` fails — the cross term's second bit a copy of its sign, and the constant one
more: with |C| ≥ 2^30 the metric is far above the threshold (P cannot exceed 2^30.6), so
no fire turns on those bits. The three gates together: `det` the chain at the levels of
a receiver, `det_y` the sums at full scale, `det_ge` the comparison over any operands.

`clear` is in none of the three (tied low in `det_y`); `make -C hw latch` has it.

**The pre-PR review** (an independent agent, 2026-12-01) found nothing wrong and these
weak: the generator's minima were totals over the segments and did not count the
energies (now a segment each, with the energies); the run counter was written twice in
the model (`detector_trace_fixed` now calls the new function; `det.txt` regenerates
without a difference); `det_a`'s header named one gate of three. It recomputed all
14 000 lines from the definition outside the model (0 differences, partial windows and
the counter included), and ran 22 mutants of `det_a` through `det_y`: 20 fail it, six of
those pass `det` (the sums' top bits, a product's top bit, C's imaginary sign); the two
that pass `det_y` are the P ≠ 0 guard (`det` fails it) and `clear` ignored (`latch` fails
it; `det`, `det_ge` and `front` pass it).

**Open:** none new. The sample at the threshold in `det`'s vectors stays as it was
(equalities are in `sumge` and `det_ge`).

## 2026-12-01 · G3 · `dc_estimate`: the products of e·Σ₁ registered alone, S as one sum a cycle on

`pe_re` (two products of e·Σ₁ and their difference in one cycle) was the receiver's least
path between flip-flops in one seed of the whole (−0.22 ns; `silicon_probe.md`,
2026-11-30). e·Σ₁ is no longer formed: each of its four products has a register of its
own, and S = A·Σ₂ − e·Σ₁ takes A·Σ₂ and a component's two products as one sum in the
cycle that took the difference before (`lib/sum_alone.sv`, 31 bits; NA = 2, NB = 1 for the
real part, NA = 1, NB = 2 for the imaginary). The same count of cycles from Σ₁, Σ₂ and e
to S; these registers follow their inputs and have no enable. 56 more flip-flops by the
RTL (four products of 29 bits in place of two sums of 30; 58 more counted in the flow's
runs, which differ in the hold margin too). No value of S and nothing after it differs.

**Gates** (0 mismatches each, at 6ed4a49): `make -C hw lint` clean; `make -C hw
dc_estimate` (1736 vectors, 1736 offsets, 248 estimates abandoned); `make -C hw handoff`
(the six configurations); `scripts/check.sh` green.

**Mutants** (each on a private copy of `hw/`; 8, every one fails its gate on
mismatches). `make -C hw dc_estimate`: the real part's two products exchanged (3993); a
product of the imaginary part not sign-extended (2090); one negated at its register
(3758); the imaginary part's first product mixed with its second at the sum (3559) or at
its register (3559); A·Σ₂'s real part mixed with its imaginary (3957); S's imaginary
register mixed with the real sum (3837). `make -C hw handoff`: a product of the imaginary
part negated at the sum (437 032). Six first forms failed lint only and are not counted;
five were rerun in forms that compile, above. The sixth, a product taken before its
register (a cycle early), was run by the reviewer (below) and passes both gates.

**The pre-PR review** (an independent agent, 2026-12-01) did not refute the change:
widths by reading, and `main`'s `dc_estimate` beside the branch's with S, the numerator
and every output compared each cycle, three seeds of 20 M cycles with inputs changing
every cycle, full-scale sums and resets (0 differing; a harness of its own, not in the
repo; it fails a product a cycle early or late in 13 M cycles). Six more mutants of its
own fail `dc_estimate`; two that pass are equivalent by the operands' bounds. It found:
- **A product taken a cycle early passes `dc_estimate` and `handoff`.** It is equivalent
  under the module's contract — the sums and the CFO word are held from before start
  until done — and no vector breaks the contract. As before the change for `pe`: these
  registers were never seen moving by a gate. Not closed; the contract is `rx_handoff`'s.
- The flip-flop count, a stale line of the module's header and of `sum_alone`'s, ADR
  0011's example. Corrected.

**Not shown here:** the timing, in `silicon_probe.md`, this date.

## 2026-12-01 · G0 + G2 + G3 · `rx_decide`: a register behind the history memory; the decision's schedule 8·w + 270

**Why.** The 512-word macro's output comes 4.0 ns after its clock of 6.25 ns. With the
narrowing's read side and the wire to the multiplier's registers in the same cycle the
read failed in one run of the receiver whole (−0.32 ns, `w3`) and was the least path of
`rx_handoff` alone in three seeds of three (`silicon_probe.md`, 2026-12-01). The founder
decided on 2026-12-01, asked on its own with the figures: a register behind the memory
in `rx_decide` and in `rx_handoff`, a cycle of each schedule (ADR 0008, decision 4's
note of that date). This entry is `rx_decide`; `rx_handoff` follows in its own.

**The schedule (G0, `radio_phy::rx_decision`).** A word of the history is used two cycles
after its address (`HIST` = the memory's cycle + 1); the energy ring, flip-flops, keeps
one. Worked by hand from the module's table: the coarse sum is registered and asks the
CORDIC in c + 100 (c + 99 before), so the rotation starts a cycle later, and its last
word is at the NCO a cycle later again; the fine sum asks in f + 180. **8·w + 270 cycles
from the strobe to the result** (268 before): 366 of 460 at w = 12, 398 at w = 16; the
fine branch w + 301. What does not change: the cycle of a read's address relative to
its sum's start, L, D, and the sample at which a result is applied (`dec_valid` at
Y(n + L) + 3), so nothing outside the block sees it. **A fold of 8 no longer fits at
w = 12** (462 cycles of 460; it had none to spare).

**Model gate (G2, `cargo test -p radio-phy --test g2_rx_decision`, 8 tests pass).** The
tests' cycle counts were changed first and failed against the model as it was (364 for
366, four tests). After the model's change: every decision still equals
`RxFrontFixed::push` bit for bit (unchanged tests); the lengths 366, 398, 334, w + 301
below w = 5; a latch met by both requests now at w = 14 (the requests come 23 + w + 103
and 23 + w + 279 cycles after a sample's; w = 15 before); no cycle to spare at a model
latency of 53 samples with a search six cycles longer (366 of 366), where one wait is
late; D = 15 fits and 16 does not (16 and 17 before); a latency of 53 fits and 52 does
not (52 and 51); a fold of 8 is late, and fits with none to spare only with a search two
cycles shorter.

**RTL (G3).** `rq_a`, `rq_b` register the memory's two outputs every cycle; the
narrowing's read side, the multiplier's operands and the second NCO read those. The
flags that say what the memory shows (`m_co`, `m_f0`, `m_f1`, `m_last`, `ro_mv`) are
followed by the ones that say what the registers show (`d_*`, `ro_dv`). 2 × 32 flip-flops
and five. `hw/vectors/decide.txt` regenerated (the schedule's waits and results; no other
vector file differs). `hw/tb/tb_decide.cpp` holds the grants and the rotation's first
read to w + 103, w + 123 and w + 279 cycles after the strobe (102, 122, 278); it failed
all 204 of them at R = 8, W = 12 before its constants followed (rtl 115, golden 114, and
so on).
Gates at the commit of this entry, 0 mismatches each: `make -C hw lint` clean; `decide`
(18 builds; at R = 8, D = 4: 68, 59, 78, 77 results held to the schedule's cycle and
204, 177, 234, 231 grants and rotation starts, for W = 12, 16, 8, 4); `decide_t1`;
`front` (every build); `handoff`; `scripts/check.sh` green.

**Mutants** (each on a private copy of `hw/`; the 9 listed, every one fails its gate).
`make -C hw decide` on mismatches: the word used a cycle early at the coarse sum (322),
at the fine sum's first read (76), at the NCO's real part (286), at one narrowing (556);
port a's register mixed with port b's word (558) and the reverse (466; `front`: 163);
the fine sum's second flag set by the first read too (57). `decide` stopped by the
block's own simulation checks: the last-product flag set early ("an angle nobody asked
for"); the rotation's valid a cycle early ("the result is not registered at its
sample", and `acquired` 0 for 1). Five first forms failed lint only and are not counted;
each was rerun in a form that compiles, above.

**Not shown here:** the timing, in `silicon_probe.md`, this date.

**Open (the review before the PR, 2026-12-01):** `decide` does not bite the reset of the
schedule's flags: with the line `{m_co, m_f0, m_f1, m_last, ro_mv} <= '0` deleted the
gate passes every build (the reviewer's run, on a copy), and so it does with the older
line of `d_*`, `ro_dv` deleted, on main as well. The gate's resets in flight do not land
in a cycle where one of these flags is set and matters afterwards. The RTL keeps both
lines; a reset aimed at those cycles is owed to the testbench.

## 2026-12-01 · G0 + G2 + G3 · `rx_handoff`: a register behind the second history; the tick seven cycles after a sample

The second half of the founder's decision of this date (ADR 0008, the note under decision
4): the word of `rx_handoff`'s 512-word history goes to a register and to nothing else.
The block's least path alone was that read with an add behind it (+0.18 to +0.23 ns in
three seeds; `silicon_probe.md`, this date).

**The schedule (G0, `radio_phy::rx_handoff`'s module text).** `HIST = MEM + 1` where a
word of the history is used. K, the cycles from a sample to its tick, is 7 (memory 1, its
register 1, rotator 4, buffer 1): the last value samples 8 cycles apart allow, the cycle
after the tick being the next sample's. The buffer is K + 1 = 8 beats. The estimate's
words come in t + 3 … t + 130, the sums are registered in t + 131, the offset in t + 148
(147); the first sample is at the pins in t + 155 (153) of the t + 161 given: six cycles
to spare, eight before. What does not change: the beats of a period are one call of
`RxHandoffFixed::push`, and the verdict, the hold and the marks act at the tick.

**Model gate (G2, `cargo test -p radio-phy --test g2_rx_handoff_schedule`, 18 tests
pass).** The tests' numbers were changed first and six tests failed against the model as
it was (the tick 6 for 7 and what follows from it). After the model's change two more
moved: a start delay of 19 samples is now late (153 given, 155 needed; the exact fit is
shown with a rotator of two stages instead), and the reader that sleeps to the edge of
the overrun has seven words to spare, the buffer's depth less one (six). A buffer of 7
with a registered count is late, 7 with a count free in the beat's cycle fits, 6 does
not; a rotator of no stage puts the tick before `acq_valid`, one stage in its cycle.
After the review before the PR: a schedule whose tick is not before the next sample's
cycle (K ≥ R) is refused by the model whatever the start delay; R = 7 with a start delay
of 30 samples was accepted before that test was written (it failed first).
`cargo test --workspace` passes.

**Vectors.** `rvec`'s reader "the first cycle after a tick" follows the tick
(`c mod 8 = 0`), and its cover asks for a buffer of 8. `hw/vectors/handoff.txt`
regenerated; no other vector file differs (`rx_data`'s are behind the stream).

**RTL (G3).** `rq_word` registers the memory's output every cycle; the sums and the
replay's subtraction read it. `m_v`, `m_second` (the estimate's word in the memory's
output) are followed by `w_v`, `w_second` (in the register), each cut by a declaration;
the replay's valid, first flag and phase wait a cycle with the word (`vm`, `fm`, `phm`).
`tk_sr` is seven bits, `BUF` 8, `EST_LEN` 148, `dc_estimate` started at `ec` = 131.
51 flip-flops in the RTL: the word's 24, the phase's 22, four flags and the tick's
one. Against the RTL as it was, `make -C hw handoff` on the
new vectors: 460 575 mismatches in its first run (with the testbench's tick still 6;
460 986 with the testbench of this commit, the reviewer's run).

**The testbench had a fault the old tick hid.** `tb_handoff.cpp` took a sample's hold
"from the cycle after its tick" after it had moved the tick's cycle on for the sample of
that cycle, which with K = 7 and R = 8 is every sample's: the hold of each sample was
dropped and the next shown a period late (7176 mismatches of `hold` with the RTL right).
The comparison now takes the hold before the cycle's sample is played.

Gates at the commit of this entry, 0 mismatches each: `handoff` (six runs: R = 8, 11, 16
at W = 12; W = 16, 8, 4 at R = 8; 53 segments and 645 280 beats in the first),
`handoff_forced` (240 cases, 0 differ), `rx_data` (58 runs), `dc_estimate`; `make -C hw
lint` clean; `scripts/check.sh` green.

**Mutants** (each on a private copy of `hw/`; 13, every one fails a gate). `handoff` on
mismatches, its first run: the word's real part read before the register (413 885), its
imaginary part (435 373); the estimate started a cycle early (415 543); `EST_LEN` 147
(310, the offsets' cycle); `BUF` 7 (152 659); the tick a cycle early (185 278); the
replay's first flag a cycle early (794), its phase (359 816), its valid (455 368); the
second symbol's flag a cycle early (416 265). `handoff_forced` only, `handoff` passing:
`w_v` without the declaration's cut (48 cases of 240), `m_v` without it (45). `BUF` 9 is
stopped by the block's own check ("a word for a full buffer"). Seven first forms failed
lint only (a signal left without a reader) and are not counted; each was rerun in a form
that compiles, above. `rx_data` passes every mutant: it does not see the hand-off's
cycles.

**Not shown here:** the timing, in `silicon_probe.md`, this date.

## 2026-12-02 · G3 · `dc_estimate`: every product in two halves, A·Σ₂ as a module; no change of function or latency

**Why.** In the receiver whole the estimator's products have been the least path in three
runs, each time in another product and by load or the clock's skew, not by depth
(`silicon_probe.md`): e·Σ₁ −0.22 ns (2026-11-30, before its registers) and −0.33 ns (`z2`,
drive-1 cells of 0.9 to 1.1 ns); S·d* −0.32 ns in `c2` (2026-12-02: `d_im` → `m_ii`, 38
pins, the launch's clock 0.31 ns behind the capture's, two cells of 0.46 and 0.50 ns). In
`c2` also A·Σ₂, a product by a constant in the body: `s2_re` → `pa_re` −0.07 ns with 47
buffers of the timing repair in series (the chain of `det_a`'s sums, 2026-12-01).

**The change** (`hw/rtl/dc_estimate.sv` only; this entry's commit).
- e·Σ₁: Σ₁ in halves of 9 bits (the low one without a sign), eight products 11 × 10 and
  11 × 9 where four were 11 × 18, each `smul_alone` and a register; S takes A·Σ₂ and four
  halves in `sum_alone` (five operands, 31 bits) where it took two products.
- S·d*: S in halves of 16 and 15 bits, eight products 17 × 13 and 15 × 13 where four were
  31 × 13; the numerator is `sum_alone` of four halves (45 bits) where it was one add in
  the body.
- A·Σ₂ = (Σ₂ << 10) − Σ₂ in `sum_alone` (A = 2^(Q−1) − 1 by its definition).
- The products' registers are pairs (232 + 164 flip-flops where 180 + 116 were); `pa`,
  `ss`, `num` and everything behind hold what they held, in the same cycles.

**Gates.** `make -C hw lint` clean; `make -C hw dc_estimate`: 1736 vectors, 1736 offsets
compared, 248 estimates abandoned, 0 mismatches; `make -C hw handoff`: 228 152 cycles, 0
mismatches; `make -C hw handoff_forced`: 240 cases, none differs. The vectors are not
regenerated (nothing in the model changes).

**Mutants** (private copies of `hw/`, one change each, `dc_estimate` and `handoff`): 18 of
18 fail both gates. Four failed in lint only at first (a bit left unread) and were made
again as an exclusive-or with the wrong source; their second result is counted.

| Mutant | `dc_estimate` | `handoff` |
|---|---|---|
| `pa_re` shifted by Q | 3518 | 434 602 |
| `pa_im` less twice Σ₂ | 1880 | 11 373 |
| Σ₁'s low half with a sign (`s1l_re`) | 1690 | 242 400 |
| `s1l_im` mixed with the real part | 2578 | 303 315 |
| `s1h_re` mixed with the imaginary part | 3918 | 438 201 |
| `e_rr_h` shifted one more | 3631 | 422 361 |
| `e_ii_l` and `e_rr_l` exchanged in S | 3245 | 415 906 |
| `e_ir_h` not shifted | 3683 | 426 477 |
| `e_ri_h` by `e_im` | 3748 | 435 657 |
| `e_ii_l` by `e_re` | 2674 | 382 593 |
| S's low half with a sign (`ssl_re`) | 1200 | 183 144 |
| `ssh_im` mixed with the real part | 3835 | 417 063 |
| `m_ii_h` shifted one less | 2458 | 401 454 |
| `m_rr_h` not shifted | 2572 | 393 564 |
| `m_ri_l` and `m_ir_l` exchanged in the numerator | 1500 | 299 055 |
| `m_ir_h` by `d_im` | 2612 | 419 360 |
| `m_rr_l` from S's imaginary part | 456 | 26 518 |
| `m_ri_h`'s register mixed with the low half | 2464 | 449 057 |

(mismatches as each bench prints them.)

**The block alone through the open flow** (IHP SG13G2, typical corner, 6.25 ns, 40 %
utilisation, every port with 20 % of the period as external delay, no macro, 4 threads
each beside two runs of the whole, 39 min; set-up `asic-Te_dc_estimate` on the build
server: `rx_front_rom_pkg.sv`, `lib/smul_alone.sv`, `lib/sum_alone.sv`, `dc_estimate.sv`).
`e0` is main's `hw/` (35136a9, `src-m5`), the others this entry's (`src-e1`, before a line
of the header's comment was added).

| Run | Tree | Seed | Worst slack between flip-flops | its path | From an input | Hold | Flip-flops | Cell area |
|---|---|---|---|---|---|---|---|---|
| `e0_dc_estimate` | before | the flow's | +0.71 ns | `d_im` → `m_ii` (30 pins) | +1.17 | +0.27 | 707 | 0.344 mm² |
| `e1_dc_estimate` | after | 1 | +1.03 ns | `d_im` → `m_ii_l` (28 pins) | +1.38 | +0.27 | 813 | 0.390 mm² |
| `e2_dc_estimate` | after | 2 | +1.03 ns | `d_re` → `m_ir_h` (29 pins) | +1.46 | +0.27 | 813 | 0.390 mm² |
| `e3_dc_estimate` | after | 3 | +1.05 ns | `d_re` → `d2` (31 pins) | +1.49 | +0.27 | 813 | 0.390 mm² |

- **+0.32 ns alone, for 13 % more cell area.** The pairs are 100 flip-flops more than
  the products' registers were; the netlists differ by 106 (the run before has 6 fewer
  than the RTL's 713; not looked for). The least path
  after is still a half product of S·d* in two seeds and |d|²'s square in the third
  (`d2`, +0.77 before, not changed).
- No run of the whole from this tree is made yet; what failed there was load and skew
  (above), which a block alone at 40 % does not show. One run before, three after.

**Review** (independent, 2026-12-02): no defect in the RTL. The reviewer ran main's module
and this one side by side for 60 million cycles (three seeds, corner-weighted operands,
abandoned estimates): outputs, `pa`, `ss`, `num`, the dividers' state and the halves put
together against the old products' registers, 0 differences; the split expressions on
free operands, 60 million samples, 0 differences; three mutants differ there. Taken from
it: `c2`'s result is journalled with this change (`silicon_probe.md`, 2026-12-02, second
entry), the flip-flop count above, `sum_alone`'s header, the numerator's unread operand
as `rx_decide` passes it. Each low half's product has one bit that is always a copy of
its sign (a signed multiplier with an operand that has none): eight flip-flops, left.

## 2026-12-04 · G3 · `dc_block`: the difference and the accumulator's sum as modules; no change of function or latency

**Why.** `dc_block`'s accumulator M was the failing path of the receiver whole in `i1`
(M → M, −0.08 ns, 30 buffers of the timing repair in series), in `h3` and `i2` from the
input, and in `k1` by itself (−0.45 ns from a flip-flop, −0.57 ns from the input, no chain;
`silicon_probe.md`, 2026-12-03 and 12-04). The cycle holds two carry chains of 24 bits,
e = (x << 10) − M and M + (e >> k), written as expressions in the body; ADR 0011 asks for
modules at that width.

**The change** (`hw/rtl/dc_block.sv` only; this entry's commit). e in
`sum_alone #(.W(24), .NA(1), .NB(1))` and M's next value in
`sum_alone #(.W(24), .NA(2), .NB(0))`, one pair for each of re and im; the registers take
the modules' outputs. No register added or moved.

**G3.** `make -C hw det` (the gate the block's header names) on the committed vectors,
which were not regenerated: `det G3: 11 segments, 18943 samples (5302 fires, 1306 events),
18943 y and 18943 fire/event outputs, 0 mismatches`. `make -C hw lint` clean;
`scripts/check.sh` green.

**Mutants** (private copies of `hw/`, `make -C hw det` each; none in the repo):

| Mutant | Mismatches |
|---|---|
| e_re: operands exchanged | 24909 |
| e_im less `m_re` | 19341 |
| e_re shifted one less | 19595 |
| `m_re`'s shift logical | 32071 |
| `m_im`'s term from `e_re` | 19341 |
| `m_re`'s shift one more | 16488 |
| `m_im` from `m_re` | 19362 |
| `in_im` not sign-extended | 20175 |
| `m_re` takes `m_im_n` (the unused sum kept by a term masked to zero, lint-clean) | 19559 |
| e_im from `in_re` | stops at lint (`in_im` unused) |
| the two inputs exchanged (the lint-clean relative of the last) | 18721 |
| `lib/sum_alone.sv`: the `b` operands added (ADR 0011, decision 3) | 33666 |

Eleven of twelve fail on the vectors; the twelfth does not compile under the gate's lint,
and that is not evidence for the vectors.

**The probe.**
- The block alone (`front_blocks.sh`'s pattern, 160 MHz, typical corner): +1.44 ns before
  (`j0_dc_block`, `src-s1`, seed 1) and +1.38, +1.35, +1.35 ns after (`j1`–`j3`, `src-s2`,
  seeds 1 to 3); cell area 0.0219 mm² before, 0.0235 mm² after. Alone the change gains
  nothing and costs 7 % of the block's area.
- In the receiver whole, seeds 1 and 2: the worst path to the accumulator −0.57 and
  +0.27 ns before (`k1`, `k2`), +1.02 and +0.86 ns after (`m1`, `m2`); `silicon_probe.md`,
  2026-12-04, has the table. The whole's worst slack is then `det_a`'s first stage in `m1`
  (−0.22 ns).

**Not shown.** More than two seeds of the whole a tree; the slow corner.

## 2026-12-04 · G3 · `det_a`: the first stage's eight sums as modules; no change of function or latency

**Why.** With `dc_block`'s sums in modules the receiver whole failed in `det_a`'s first
stage in seed 1 and had it as the least path in seed 2 (`m1`: `dc_block`'s `out_im` →
`a_re1`, −0.22 ns, six `rebuffer` cells in the sum; `m2` +0.04 ns; `silicon_probe.md`,
2026-12-04). The stage is a product and then the sum of two products in one cycle; the
products are modules already, the sums were expressions in the body. ADR
0011, decision 1: an add behind a product goes into a module once the probe shows it
failing.

**The change** (`hw/rtl/det_a.sv` only; this entry's commit). The four complex sums
(`a_re1`, `a_im1`, `s_re1`, `s_im1`; 28 bits, two of them differences) and the four sums
of squares (`ak1`, `an1`, `so1`, `sq1`; 27 bits) are `sum_alone` instances; the registers
take their outputs. No register added or moved. All eight and not only the one that
failed: they are the same shape behind products of the same shape. That is a judgement
beyond the decision's letter, which obliges `a_re1` alone (`a_im1` was at +0.10 and
+0.16 ns).

**G3.** `make -C hw det` on the committed vectors, not regenerated: `det G3: 11 segments,
18943 samples (5302 fires, 1306 events), 18943 y and 18943 fire/event outputs, 0
mismatches`. `make -C hw lint` clean; `scripts/check.sh` green.

**Mutants** (private copies of `hw/`, `make -C hw det` each; none in the repo; all compile
under the gate's lint):

| Mutant | Mismatches |
|---|---|
| `a_re1`: the second product subtracted | 8078 |
| `a_im1`: operands exchanged | 9930 |
| `s_re1`: the second product subtracted | 7742 |
| `s_im1`: operands exchanged | 9930 |
| `a_im1`: the sum in place of the difference | 9570 |
| `a_re1` and `s_re1` exchanged at the registers | 6187 |
| `a_re1` and `a_im1` exchanged at the registers | 10675 |
| `ak1` and `an1` exchanged | 506 |
| `so1` and `sq1` exchanged | 506 |
| `ak1` and `so1` exchanged | 5178 |
| `a_re1`: a product not sign-extended | 13250 |
| `s_im1`: a product not sign-extended | 13578 |
| `an1`: the squares' difference | 5044 |
| `sq1`: the squares' difference | 5099 |

Fourteen of fourteen fail. `sum_alone`'s own mutant is in the entry before (33666).

**The probe.**
- The block alone (160 MHz, typical corner, seed 1): +0.38 ns before (`p0_det_a`,
  `src-s2`) and +0.30 ns after (`p1_det_a`, `src-s3`), hold +0.24 and +0.19 ns, the least
  path the third stage's (`p1`/`p2` → `pp3`) in both; cell area 0.787 and 0.793 mm²,
  flip-flops 2281 and 2285. Alone the change gains nothing.
- In the receiver whole, seeds 1 and 2: the path into `a_re1` −0.22 → +0.28 ns (0.12 ns
  of it the clocks; 29 `rebuffer` cells still on it, inside the product's module) and
  +0.04 ns → none among the forty endpoints listed (+0.34 ns or better); the whole −0.22,
  +0.04 → +0.27, −0.30 ns, the failure of seed 2 in the front's CORDIC (`silicon_probe.md`,
  the second entry of 2026-12-04).

**Cost.** Four flip-flops: the top bit of each complex sum's register repeats the sign and
is no longer merged with it.

**Not shown.** More than two seeds of the whole; the slow corner.

## 2026-12-04 · G3 · `cordic`: the negations and each micro-rotation's sum and difference as modules, the test only selecting; no change of function or latency

**Why.** With `det_a`'s first-stage sums in modules the receiver whole failed in the
front's CORDIC in seed 2 (`n2`: −0.30 ns into `y`, −0.22 ns into `x` behind 73 `rebuffer`
cells on the select; `silicon_probe.md`, the second entry of 2026-12-04). A micro-rotation
was one add-or-subtract for x and one for y in the body, with the test of y (a zero detect
of 18 bits) before the carry and driving every operand bit. ADR 0011's decision 1 does not
oblige this change (no memory read and no second carry chain shares the cycle); it is made
on the probe's evidence and at a cost, below.

**The change** (`hw/rtl/cordic.sv`; `hw/Makefile` names `rtl/lib/sum_alone.sv` for the
gates `cordic` and `cordic_arb`; this entry's commit). The half turn's two negations are
`sum_alone` instances (0 − x, 0 − y). Each micro-rotation has four: x + (y >>> i),
x − (y >>> i), y + (x >>> i), y − (x >>> i); `y_pos` selects a pair at the registers and
the sign of the angle's step. No register added or moved: the angle is out
`CORDIC_ITERS` + 1 edges after the input is taken, as before.

**G3.** On the committed vectors, not regenerated: `cordic G3: 6196 cases, 6196 outputs,
0 mismatches`; `cordic_arb G3: 7476 angles for the latch, 8805 for the decision, 4139
cycles with both asking, 0 mismatches`. `make -C hw` whole on the change: every gate
passes. `make -C hw lint` clean; `scripts/check.sh` green.

**Mutants** (private copies of `hw/`, `make -C hw cordic` and `make -C hw cordic_arb`
each; none in the repo; all compile under the gates' lint):

| Mutant | `cordic` | `cordic_arb` |
|---|---|---|
| `x[1]` not negated | 2566 | 6751 |
| `x0_neg` and `y0_neg` exchanged | 3083 | 8118 |
| `x0_neg`: the sum 0 + x | 2566 | 6751 |
| `y0_neg`: the sum 0 + y | 2495 | 6569 |
| x: add and subtract exchanged at the registers | 6192 | 16270 |
| y: add and subtract exchanged at the registers | 6192 | 16270 |
| `x_add`'s shift one more | 4608 | 12113 |
| `x_sub`'s shift one more | 4011 | 10509 |
| `y_add`'s shift one more | 6192 | 16270 |
| `y_sub`'s shift one more | 6192 | 16270 |
| `x_sub`: operands exchanged | 6192 | 16270 |
| `y_sub`: operands exchanged | 6192 | 16270 |
| `y_add` from y and y | 6192 | 16270 |
| `x_add` from x and x | 6148 | 16157 |
| `x_sub`'s shift logical | 6170 | 16213 |
| `x_add`'s shift logical | 0 | 0 |
| `y_add`'s shift logical | 0 | 0 |
| `y_sub`'s shift logical | 0 | 0 |
| `sum_alone`: a subtracted operand added (the review's run) | 6192 | 16270 |

Fifteen of the eighteen of `cordic.sv` fail, and the module's own. The three that pass change no selected value: `x_add` is taken
only when y > 0, and `y_add` and `y_sub` shift x, which is not negative after the half
turn (and grows from there), so a logical shift of either is the arithmetic one.

**The probe.**
- The block alone (160 MHz, typical corner, seed 1; `q0_cordic` from `src-s3` before,
  `q1_cordic` from `src-s4` after): the least path between flip-flops +2.16 ns (`y` → `x`
  of a micro-rotation) → +3.32 ns (`y` → `z`); the least path of all is from the input
  port in both, +1.13 and +0.90 ns, hold +0.18 and +0.13 ns; 797 flip-flops in both.
- In the receiver whole, seeds 1 and 2 (`r1`, `r2` against `n1`, `n2`): the CORDIC's
  least path +0.35, −0.30 → +0.45, +0.49 ns, now the input's normalisation; the whole
  +0.27, −0.30 → +0.15, +0.00 ns, both seeds closing setup and hold (`silicon_probe.md`,
  the third entry of 2026-12-04).

**Cost.** The adders of the micro-rotations twice over. The block alone 0.115 → 0.199 mm²
of cells (24 830 → 45 118 instances) and 33 → 61 mW in the flow's estimate; in the whole
+0.15 mm² of cells after routing (1.8 to 1.9 %), the core 3.6 % larger at the floorplan's
40 %, and the estimate 1.08 → 1.18 W; of the whole's figures the block accounts for
0.084 of the 0.15 mm² routed and 0.074 of the 0.342 mm² synthesised, the rest being the
flattened netlist mapped anew with larger cells (`silicon_probe.md`). Against ADR 0008's
working target for the front (≤ 2.5 mm²) the 0.084 mm² is 3.4 %. The two negations pass a
constant zero through the module's port, an adder row each (1493 µm² in synthesis against
1630 for a subtraction); they were not on the failing path.

**Not shown.** More than two seeds of the whole; the slow corner. That the whole needs
it: seed 1 closed without. A cheaper form (the test's result registered a stage ahead,
one add-or-subtract kept) was not tried.

**Open, to the founder.** Whether 0.08 mm² and the doubled adders are the price to pay
here, or the CORDIC is to be folded (one micro-rotation a clock; the module's header
names that as possible), which would make both the area and this path moot
at the cost of latency.

## 2026-12-04 · prototype, not in the repo · `cordic_arb` with two `cordic_iter` units: the chain gates 0 mismatches on the committed vectors; the arbiter's own gate stops, its bench asking back to back

For ADR 0012 (proposed). A private copy of main b418ad8's `hw/`, two files changed:
`rtl/cordic_arb.sv` (ports as they are; a register a requester in place of the one; a
`cordic_iter` behind each; `b_grant = b_req && !a_req` kept; `angle` taken from the unit
whose valid is up) and `Makefile` (`cordic_iter.sv` for `cordic.sv` in the lists that
build the arbiter).

`make -C hw <gate>` each, vectors not regenerated:

| Gate | Runs | Result |
|---|---|---|
| `latch` (D = 3 at R = 8, 16; D = 4 at R = 6, 8; D = 5 at R = 5) | 5 | 0 mismatches |
| `search` | 15 | 0 mismatches |
| `decide` | 18 | 0 mismatches |
| `decide_t1` | 4 | 0 mismatches |
| `front` | 18 | 0 mismatches |
| `handoff` | 6 | 0 mismatches |
| `cordic_arb` | — | stops: `cordic_iter: an input while busy` (unit a) |

The 66 result lines are main's own, counts of resets in flight included (the review's
comparison). The arbiter's bench asks in consecutive cycles, which the folded unit does
not take; under ADR 0012 the gate is rewritten first and run on the present block.

**Not shown.** Anything about the prototype beyond these vectors: no mutants, no flow, no
gate of its own. It is evidence for the ADR, not a block.

## 2026-12-05 · G3 · `rx_decide`: the energy's product by the constant as a module; no change of function or latency

**Why.** `res_energy` → `rhs`, the product E_L·energy of the decision's threshold, was the
worst path of the receiver whole in both runs of the tree before (`r1` +0.15 ns, `r2`
+0.0008 ns behind 39 buffers of the timing repair; `silicon_probe.md`, the third entry of
2026-12-04). ADR 0011 exempts a product by a constant, so the rule did not ask for this;
the probe's two runs do.

**The change** (`hw/rtl/rx_decide.sv`, and a line of `lib/mul_alone.sv`'s header; this
entry's commit). The product in
`mul_alone #(.AW(N_W), .BW(20))`, the constant `LTF_TAP_ENERGY` (507 834) passed through
the module's port as 20 bits; `rhs` takes the module's output. No register added or
moved. Behind the kept module's port the constant is not folded: `rhs` has 51 flip-flops
where it had 49 (the constant's bit 0 and bit 19 are zero, and two bits of the product
were constant with them).

**G3.** On the committed vectors, which were not regenerated (the three gates run on a
private copy with the same `rx_decide.sv`, and again within `scripts/check.sh` on this
tree): `make -C hw decide` (18
runs over R, D and W, each `0 mismatches`; that of R = 11, D = 5, W = 12: `18 segments,
26312 samples, 74 acceptances, 71 results`), `make -C hw decide_t1` (four widths, `240
candidates, 240 results`, 0 mismatches each) and `make -C hw front` (`front G3 (R = 8,
D = 5, W = 12): 3 segments, 78810 samples (the longest 69480), 82 acquisitions (1 with
the window a lap before T1), 12 resets in flight, 0 mismatches`, and the same for R = 11
and 16). `make -C hw lint` clean; `scripts/check.sh` green.

**Mutants** (private copies of `hw/`, the three gates each; none in the repo; the count
is of the first run that fails, the gate stopping there; `decide_t1` bites none of them:
it holds `rx_decide` but does not compare `acquired`):

| Mutant | `decide` | `front` |
|---|---|---|
| `rhs` from the energy a cycle early (`en_next`) | 1 | 0 |
| the constant one more | **0** | **0** |
| the constant one less | **0** | **0** |
| the constant's top set bit dropped | 98 | 2 |
| the energy's top bit dropped | **0** | **0** |
| the product halved | 1529 | 12 |
| the product doubled | 98 | 2 |
| `lib/mul_alone.sv`: the sum in place of the product (ADR 0011, decision 3) | 6225 | 140 |

Five of eight fail, the first by one mismatch in `decide` and not in `front`. **The three
that pass are older than this change**: the module computes the product the expression did, so the same three edits
of the expression are the same three functions (argued, not run). No
committed decision's outcome changes when the threshold moves by one energy (about 2⁻¹⁹
of it): a hole of the vectors. The energy's top bit is next to equivalent: the energy is
at most 2³⁰ (the block's comment at the product), so bit 30 is set only when all 256
components of the window are −2048, and the mutant then gives a threshold of zero,
which can only turn a rejection into an acceptance.

**The probe.**
- The block alone (`front_mem_blocks.sh`, 160 MHz, typical corner, seed 1, hold margin
  0.3): +0.34 ns before (`t0_rx_decide`, `src-s4`) and +0.42 ns after (`rh1_rx_decide`,
  `src-s5`), the worst path `ts_re` → `qs_re` in both and the product not among the ten
  worst of either; hold +0.18 and +0.016 ns (where the 0.016 is was not looked at; the
whole's hold is below); to the block's outputs +1.19 → +0.71 ns; cells 1.797 → 1.815 mm², 5887 → 5889
  flip-flops. Alone the block does not show the path: it is the whole's placement that
  made it the worst.
- In the receiver whole, seeds 1 and 2 (`sa1`, `sa2` against `r1`, `r2`): the worst path
  into `rhs` +0.15, +0.00 → +0.60, +0.65 ns; the whole +0.15, +0.00 → +0.24, +0.20 ns,
  hold +0.15, +0.18 → +0.13, +0.11 ns (`silicon_probe.md`, 2026-12-05).

**Not shown.** More than two seeds of the whole; the slow corner. The constant as a
parameter of the module (ADR 0011's amendment of 2026-12-01, as `sumge_alone`'s `KB`),
which would keep it folded: behind the port it is a general 31 × 20 multiplier, and bit
50 of `rhs`, zero in function, is a flip-flop (in `sa1` the worst path into `rhs` ends
at it).

**Open.** `decide`'s and `front`'s vectors do not bite the last bit of the constant (the
table above); a decision at its threshold, from `rvec`, would. Whether the rotator's
output can make a window of 256 components at −2048 was not worked out; if it cannot,
the energy's top bit is dead and the mutant equivalent.

## 2026-12-05 · G3 · `cordic_arb`: an iterative unit a requester (ADR 0012); the pipelined `cordic` and its gate removed; the arbiter's gate on the new contract

**Why.** ADR 0012 (accepted 2026-12-04): the front's CORDIC, a pipeline of 16
micro-rotations behind an arbiter, becomes two `cordic_iter` units, one a requester, with
the arbiter's ports, its rule and every cycle of the schedule as they are.

**The gate first.** `hw/tb/tb_cordic_arb.cpp` rewritten to the ADR's contract (a
requester's taken requests 18 clocks apart or more; it asked back to back, which the
pipeline took and a folded unit does not): a alone at exactly 18 and at random spacing,
b alone, b at every offset 0 to 20 from a, both at random for 40 000 cycles, a reset in
the cycle after one request (of a, of b, in turn), a reset at each phase with both units
at work and a request of a, of b or of both at the inputs in turn, and the cycles after
it; no valid may follow a reset's edge. Run on main's pipelined block (a private copy of
main 0ac26b9's `hw/` with this bench, `make -C hw cordic_arb`; ADR 0012, decision 5):
`cordic_arb G3: 2951 angles for the latch, 3038 for the decision, 124 cycles with both
asking, 0 mismatches`.

**The change** (this entry's commit). `hw/rtl/cordic_arb.sv`: a register of the request
and its operands a requester, a `cordic_iter` behind each (`drop` tied low),
`b_grant = b_req && !a_req` kept, `angle` from the unit whose valid is up; an
elaboration check that the latch's spacing holds the contract
(DET_RUN · 8 ≥ CORDIC_ITERS + 2), and one in `rx_decide.sv` for the decision's
(2·FINE_LEN − 1 ≥ CORDIC_ITERS + 2: 175 clocks against 18). `hw/rtl/cordic.sv`, `hw/tb/tb_cordic.cpp` and the gate
`cordic` are removed; the vectors `cordic.txt` stay, `cordic_iter`'s gate reading them
(`VEC_ONLY` in the Makefile). The probe's scripts list `cordic_iter.sv` in its place.

**G3.** On the committed vectors, none regenerated: `make -C hw cordic_arb`, the line
above, the same counts as on the pipelined block; `make -C hw cordic_iter`:
`cordic_iter G3: 6196 cases, 6073 outputs, 123 aborted, 2066 back to back, 0
mismatches`; `make -C hw` whole, every line `0 mismatches` (`latch`, `search`, `decide`,
`decide_t1`, `front`, `handoff` among them, the result lines main's own);
`make -C hw lint` clean; `scripts/check.sh` green.

**Mutants** (private copies of `hw/`, `rtl/cordic_arb.sv` edited, four gates each; none
in the repo; a count is of the first run that fails; "stops" is a check in the RTL that
ends the simulation, named below):

| Mutant | `cordic_arb` | `latch` | `decide` | `front` |
|---|---|---|---|---|
| a's valid a cycle late | 13029 | stops (L) | 24 | stops (L) |
| the grant rule dropped (grant and take) | 405 | 0 | 6 | 0 |
| b taken under a, the grant as it was | stops (I) | 0 | stops (I) | stops (I) |
| unit a not reset | stops (I) | 18711 | 0 | 0 |
| unit b not reset | stops (I) | stops (I) | 0 | stops (I) |
| the angles exchanged at the port | 5838 | 20570 | 504 | 75 |
| the valids exchanged | 11827 | stops (L) | stops (L) | stops (L) |
| `b_grant` without a | 139 | 0 | fails (the grant's cycle) | stops (D) |
| `angle` always a's | 2956 | 0 | 361 | 237 |
| a's real part from b | 2609 | 20475 | 469 | 58 |
| b's imaginary part from a | 2701 | 0 | 394 | 125 |
| a request in the reset cycle taken (a) | stops (I) | 0 | 0 | 0 |
| a request in the reset cycle taken (b) | stops (I) | 0 | 0 | 0 |
| `av` held through the reset (the review's) | 6 | not run | not run | not run |
| `bv` held through the reset | fails (cycle 74) | not run | not run | not run |

(I) `cordic_iter`'s "an input while busy"; (L) `rx_latch`'s "the latch … is not back
before its emission"; (D) `rx_decide`'s "the result is not registered at its sample".
All fifteen fail the arbiter's gate. Five of the first thirteen stop at the unit's own
check of its contract, a simulation check and not the bench's; with that check taken
out of `cordic_iter.sv` the same five fail by the bench's comparison (372, 44, 841, 23
and 43 mismatches, in the table's order). `latch` stopping at (I) for "unit b not
reset" is the unit's random state at power-up, b never asking in that gate. **The bench
had two holes that mutants found**: "a request in the reset cycle taken (b)" passed its
first form, every reset in it having both sides asking (resets with one side asking
alone closed it), and the review before the PR found that "`av` held through the
reset" passed the second, a's request never being in the arbiter's register at a
reset's edge (the reset in the cycle after one request closed it; the table's last two
rows are on the bench as committed). The mux's priority reversed is equivalent: the
valids never coincide. Three of the first forms (`angle` always
a's and the two operand exchanges) did not compile under the gate's lint and are in the
table in a lint-clean form.

**The probe.**
- The arbiter alone (160 MHz, typical corner, seed 1): pipelined (`fa0_cordic_arb`,
  `src-s4`) 0.2056 mm² of cells, 885 flip-flops, +1.68 ns between flip-flops, hold
  +0.18 ns, 64 mW in the flow's estimate; folded (`fa1_cordic_arb`, `src-s6`)
  0.0702 mm², 262 flip-flops, +1.40 ns (`ar` → `u_a.y`, the normalisation of the
  operand, as before), hold +0.33 ns, 11 mW. 0.135 mm² and 623 flip-flops less, where
  the ADR counted 0.136 mm² and 625. (`fa1` ran from the tree four minutes before its
  two files were copied to `src-s6` again; the copy before differed from the committed
  `cordic_iter.sv` in the header's comment only, by the review's comparison.)
- In the receiver whole: `silicon_probe.md`, 2026-12-05.

**Not shown.** The contract at the latch gate's R = 5 and 6 by a check (20 and 24
clocks an event there; the elaboration check is for the front's R ≥ 8). The slow corner.

## 2026-12-05 · G3 · `decide`: resets aimed at the schedule's flags; the two reset lines the gate did not bite, it bites

Closes the open point of 2026-12-01 (the review before PR #115): with either of
`rx_decide`'s reset lines `{m_co, m_f0, m_f1, m_last, ro_mv} <= '0` and
`{d_co, …, p_last, ro_dv} <= '0` deleted, `make -C hw decide` passed every build. No RTL,
model or vector change; `hw/tb/tb_decide.cpp` only.

**What the bench does now.** Before each of the first three segments with a full decision
(`reset_at_flags`): the segment is run once without a check to take the cycles of the two
grants of the CORDIC after the first strobe, then run again 22 times, each stopped and
reset (one clock) at one of the eleven cycles from nine before a grant to one after it,
for the coarse sum's grant and the fine sum's. With no wait at the CORDIC the last read's
flags are set four (`m_*`), three (`d_*`), two (`n_*`) and one (`p_*`) cycles before the
grant; the other cycles of `m_co` and the rest (the reads before the last) are not swept.
After these resets and the older ones in flight (30 clocks) and after the reset that ends
a segment (60), no output may show and now also no grant of the CORDIC and no start of
the rotation (`cq_granted`, `rot_start` of `decide_chain`): a flag of the pipeline behind
the last read of a sum, left set by the reset, asks the CORDIC four cycles later with no
decision in flight. The one-clock reset before a compared run has no such check. The
run's line counts them ("66 resets at the flags" a run) and a run with any other count
is refused.

**Gate** (working tree on a645609 plus this change): `make -C hw decide`, 18 runs
(6 builds × R = 8, 11, 16), 0 mismatches each, 66 resets at the flags in each.

**Mutants** (each on a private copy of `hw/`, `make -C hw decide`; the counts are of the
first failing run, R = 8, D = 4, W = 12):

| the reset left out of | result |
|---|---|
| the whole first line (`m_*`, `ro_mv`) | fails, 6 mismatches: a grant after the reset at 111 and 287 cycles after the strobe, in each of the three segments |
| the whole second line (`d_*`, `n_*`, `p_*`, `ro_dv`) | fails, 19: resets at 112 to 114 and 288 to 290 in the three segments, 18; the last was not printed (the bench prints 16) |
| `p_v`, `p_last` | fails, 7: resets at 114 and 290, 6, and one of the older resets in flight (`frame_hot_-3dBFS`, sample 724), which the grant now counted after a reset catches |
| `m_last` alone | passes |
| `d_last`, `n_last`, `p_last` | passes |
| `m_co`, `m_f0`, `m_f1` | passes |
| `ro_mv` alone | passes |
| `ro_dv` alone | passes |

The five that pass are read as without effect on the valids, the requests and a
delivered result, by the RTL and the independent review's reading of it, not by a proof.
The sums' ports do move after such a reset, with no valid beside them. A `last` flag acts
only beside its valid, which the reset clears. A valid without its `last` adds one
product to `cc` or `cf`. A stale rotation word advances the NCO's phase, shifts
`ltf_corr1`'s window, adds a term to the energy and its count, and where the count stands
at a correlated word it starts one correlation (`oc`, a word of `c1` or a term of the
confirmation and the coherence). The next strobe clears all of these (its branch in
`rx_decide`, and the phase), and the window is flushed by the samples before the first
correlated one; no strobe can come within the few cycles a stale flag lives. The whole
first line bites at one cycle of the eleven, the one in which the last read's `m_co` and
`m_last` are both set. The RTL keeps every flag in its reset.

**Not done.** The other hole of this date's first entry stays open: no vector of `decide`
or `front` bites the last bit of `LTF_TAP_ENERGY`. A vector for it needs a decision whose
2·confirmation (or coherence) is within one energy of the constant times the energy, a
band of about one part in the constant; that is a search in `rvec`, not tried here.

**The founder, 2026-12-05, on two notes of 2026-12-01:** a fold of 8 no longer fitting at
w = 12 (462 cycles of 460) and a start delay of 19 samples being late for `rx_handoff`
(155 needed, 153 given) are accepted as they are, with no change to the design: the fold
is 4 (ADR 0008) and the start delay 20.

## 2026-12-05 · G3 · `rx_decide`: the sum and the difference behind the four products of na · conj(nb) as modules; no change of function or latency

For the silicon probe (`silicon_probe.md`, this date, `fx1`, `fx2`: `na`, `nb` → `pr`
missed 160 MHz by 0.13 and 0.11 ns in the two seeds of the receiver whole). `pr_re` and
`pr_im` are registered from two instances of `sum_alone` (W = `PR_W`; NA = 2, NB = 0 for
the sum and NA = 1, NB = 1 for the difference), where the two adds were expressions
behind the `smul_alone` products. The same shape as `det_a`'s first stage (2026-12-04).
No change of model, schedule or vectors.

**Gates** (working tree on 27ffc3d plus this change): `make -C hw lint` clean;
`decide` (18 runs), `decide_t1` (4), `front` (18): 0 mismatches each.

**Mutants** (each on a private copy of `hw/`, `make -C hw decide`; mismatches of the
first failing run, R = 8, D = 4, W = 12). All six fail: the sum made a difference (585);
the difference's operands exchanged (936); the difference made a sum (421); `wn_ii`
extended as unsigned (456); `wn_ri` extended as unsigned (498); `pr_re` one more (160).
Four first forms failed lint only (an unused signal) and are not counted; three were run
again in a form that compiles, above, and the fourth (`pr_im` from the sum) was not.
In `sum_alone` itself (ADR 0011, decision 3), the same gate: `b` added where it is
subtracted (6311, the first of them an event of the detector, whose sums are the same
module); one more where NA = 2 (634).

**Not shown here:** the timing; `gx1`, `gx2` are in flight (`silicon_probe.md`).

## 2026-12-06 · G3 · `rx_decide`: the four products of na · conj(nb) registered as they are, their sum and difference terms of the running sums a cycle on; no change of function or latency

For the silicon probe (`silicon_probe.md`, this date, `gx1`, `gx2`: with the sum and the
difference as modules behind the products, `na`, `nb` → `pr` still missed 160 MHz, by
0.02 and 0.89 ns). The entry before this one is superseded: `pr_re`, `pr_im` and the two
instances of `sum_alone` behind the products are gone. The four products are registered
in 2E = 24 bits each (`pq_rr`, `pq_ii`, `pq_ir`, `pq_ri`) in the cycle `pr` was, and the
running sum they belong to (the fine or the coarse, by `p_fine`) takes them in the cycle
it took `pr`: re + rr + ii in one instance of `sum_alone` (W = `S_W`, NA = 3, NB = 0) and
im + ir − ri in another (NA = 2, NB = 1). Each product is sign-extended to `S_W` = 34 bits where it is summed, as the 25-bit `pr`
was, so the sums are the same modulo 2^`S_W`. As `rx_search`'s energy
(2026-11-30). No change of model, schedule or vectors; no cycle at a port moves.

**Cost.** 46 flip-flops in the RTL: 4 × 24 for the products where `pr` had 2 × 25. Two
adders of three operands and a select of the running sum before them, where there were
four adders of two.

**Gates** (working tree on d5dfe4c plus this change): `make -C hw lint` clean; `decide`
(18 runs), `decide_t1` (4), `front` (18): 0 mismatches each.

**Mutants** (each on a private copy of `hw/`, `make -C hw decide`; mismatches of the
first failing run, R = 8, D = 4, W = 12). All thirteen fail: the real sum's select of fine
and coarse exchanged (404); the imaginary one's (329); `pq_ii` negated in the sum (585);
`pq_ir` and `pq_ri` exchanged (936); the difference made a sum (421); `pq_ir`'s last bit
flipped (180); `pq_ii`'s top bit flipped (487); `cf_re` from the imaginary sum (57);
`cc_im` from the real one (567); `pq_ii`, `pq_ri`, `pq_ir` each extended as unsigned
(316, 501, 500; the review's, run again here); the real sum's select by `n_fine`, a
cycle early (55; the review's). Four first forms failed lint only (an unused signal) and
are not counted; three were run again in a form that compiles, above, and the fourth (the
real sum from `cc_re` whatever `p_fine` says) was not: the first of the thirteen covers it. In `sum_alone` itself (ADR 0011, decision
3), the same gate, on this tree: `b` added where it is subtracted (6311, the first of
them an event of the detector); one more where NA = 3 (212).

**Not shown here:** the timing; `hx1`, `hx2` and the block alone are in flight
(`silicon_probe.md`).

## 2026-12-07 · G3 · `det_a`: P1·P2 as two products, P1 by each half of P2, both terms of stage 4's sum; no change of function or latency

For the silicon probe (`silicon_probe.md`, this date: P1·P2, 31 by 31 bits in one cycle,
was the worst path of `det_a` alone and of the whole in seed 2, `p1`, `p2` → `pp3`
+0.10 ns in `kb2`, an endpoint the flow's repair did not bring up). With
P2 = hi·2^16 + lo (PL = 16, PH = 15 bits) stage 3 registers P1·lo (`ppl3`, 47 bits) and
P1·hi (`pph3`, 46 bits), each a `mul_alone`, where it registered P1·P2 (`pp3`, 62 bits).
Stage 4's `sumge_alone` takes both, shifted to each set bit of THETA_NUM, the second
16 bits further: twelve operands on the right where there were six, sixteen in all with
the squares' four. THETA_NUM·(P1·lo + P1·hi·2^16) is THETA_NUM·P1·P2 exactly; every
operand is within `CMP_W` as before (the same bound, 2·P_W + TN_W). As the squares of C
in halves (2026-11-30). No change of model, schedule or vectors; no cycle at a port
moves.

**Cost.** 31 flip-flops (47 + 46 for 62). Two products of 31 by 16 and 31 by 15 bits for
one of 31 by 31; six operands more in the sum.

**Gates** (working tree on f97e4a9 plus this change): `make -C hw lint` clean; `det`
(18 943 samples), `det_y` (14 000), `det_ge` (2 763 725 cases, 294 699 exact equalities):
0 mismatches each; `sumge` 0 mismatches (its own gate has NB = 6; NB = 12 is `det_ge`'s).

**Mutants** (each on a private copy of `hw/`; `det`, `det_y`, `det_ge` and `front` run
on each; mismatches of `det_ge`). Nine fail `det_ge`: the lower half of P2 without its
top bit (154 561; `det` 285, `det_y` 0); the upper part's shift by the half one bit short
(444 204); the upper part not shifted by the half (539 271); the upper half of P2
without its top bit (52 508; `det` 0, `front` passes, `det_y` 3279); P1·lo registered
without its top bit (42 778) and P1·hi so (35 838), both of which fail lint as well (an
unused bit) and so do not build for `det`, `det_y`, `front` (`det_ge` builds with
every signal public); P1·lo at the first set
bit's shift for every bit (697 880); P1 without its top bit into the upper product
(128 940; `det` 0, `det_y` 3279) and into the lower (233 004; `det`, `det_y`, `front`
all pass). A tenth, the halves cut one bit lower (PL = 15), passes every gate, as it
must: any cut gives the same product. Of the seven that build, `det`'s vectors alone miss three and
`det_y`'s three; `det_ge`, which writes P1 and P2 of 31 bits, catches all. `det_ge` reads the
comparison alone, two clocks on with no sample: a part registered a cycle late passes it
and fails `det` (the review's, 153 and 863 mismatches), and `ok3`'s test of P2 for zero,
not changed here, is `latch`'s and `front`'s to catch (the review's mutant of it over
the upper half alone: 2361 and 1 mismatches there, none in `det`, `det_y`, `det_ge`).

**Not shown here:** the timing in the whole; the block alone is in `silicon_probe.md`,
this date.

## 2026-12-12 · G3 · `decide`: a vector that the last bit of `LTF_TAP_ENERGY` decides

Open since 2026-12-05 ("Not done", the second entry of that date): no vector of `decide`
or `front` bit the last bit of the constant in `rx_decide`'s rules (2·confirmation and
2·coherence against `LTF_TAP_ENERGY` · energy; the constant is 507 834). No change of the
RTL or of the model.

**The search** (`rvec decide`, at w = 12): the scene is the one of `residual_high` and
`coherence_alone`, a frame whose frequency steps between the short and the long training
field. For seed after seed (0xDEC1_5000 + k) the step at which the candidate is no longer
acquired is bisected between 60 and 138 kHz, 24 halvings (the ADC's stream repeats past some 21), and every stream on the way is
tried; the first with a decision that holds with E_L and fails with E_L + 1 is kept
(`DecideCover::tap_lsb`, counted where the result falls inside the segment and required
at w = 12; 1000 seeds at most, the generator fails without a hit). One trial is a
millisecond of the model; the hit is seed k = 33 at its eleventh halving, and the search
adds 1.4 to 2 s to `rvec decide` (the review's measurement).

**The segment** `tap_energy_lsb_33` (993 lines): one decision, T1 358, confirmation
3544785659499, coherence 3133253529409, energy 12339656. 2·coherence − 507 834 · energy = 10 193 714, less than
the energy; with 507 835 it is −2 145 942. The confirmation rule holds by
823 074 453 894. The candidate is acquired (`Q 358 21006 -688 21006`).

`make -C hw vectors`, `make -C hw decide` (18 runs, six builds by three clock patterns, 0 mismatches in each; the last):

```
decide G3 (R = 16, D = 5, W = 12): 19 segments, 27302 samples, 75 acceptances, 72 results (70 with sums, 20 with the fine sum, 0 held to the schedule's cycle, 0 grants and rotation starts held), 71 decisions delivered, 20 acquisitions, 76 resets in flight, 66 resets at the flags, 0 mismatches
```

The other segments of `hw/vectors/decide.txt` are as they were (the four lines that
changed besides are the covers' comment lines, with the new count).

**Mutant** (a private copy of `hw/`): `LTF_TAP_ENERGY = 507835` in
`rtl/gen/rx_front_rom_pkg.sv`. On the vectors of main (18 segments at w = 12) the gate
passes, 0 mismatches in all 18 runs. On the new vectors it fails in the first run
(R = 8, D = 4, W = 12, where the gate stops): 7 mismatches, all in `tap_energy_lsb_33`,
the first `acquired 627: rtl=0 golden=1` (the RTL rejects the candidate the model
acquires).

**Review.** The independent pre-PR review rebuilt both trees and found two statements of
this entry's draft wrong (the segment's length, the first mismatch), corrected above; from
it also the count only of decisions the testbench sees, and the shorter bisection.

**Not shown.** The bit from the other side (a decision that fails with 507 834 and would
hold with 507 833: the same comparison, one energy lower); the confirmation rule within
one energy of the constant (here the coherence rule binds); `front`'s vectors, which do
not bite the bit; w other than 12.


## 2026-12-14 · probe · `rx_decide`'s E_L·energy with the constant as a module's parameter: 0.011 mm² of cells less, no flip-flop less; not adopted

**Why.** The entry of 2026-12-05 left open the constant as a parameter of the module: through
`mul_alone`'s port it is not folded, and bit 50 of `rhs`, zero in function, is a flip-flop.

**What was tried** (branch `r0-09-mulk`, not merged): `lib/mulk_alone.sv`, y = a · K with K
a parameter, kept as a module like the others; `u_rhs` as
`mulk_alone #(.AW(N_W), .KW(20), .K(20'(LTF_TAP_ENERGY)))`. `make -C hw decide decide_t1
front`: 0 mismatches. Mutants on private copies (`decide`, then `front`): K + 1 fails
`decide` (7), K less its bit 18 fails both (488, 12), the module's product halved fails
both (1529, 12), a sum in place of the product fails both (2096, 37); K − 1 passes both,
the hole of the vectors already named on 2026-12-05; K without its bit 19 passes both
and is equivalent (bit 19 of 507 834 is zero).

**The probe.** `rx_decide` alone, `front_mem_blocks.sh` of main, seed as the script sets it,
typical corner, hold margin 0.3: `km0_rx_decide` from `src-s11` (main's `hw/rtl`) and
`km1_rx_decide` from the same tree with the change.

| Run | Worst slack | Hold | Cells | Flip-flops | Flip-flops of `rhs` | Power (estimate) |
|---|---|---|---|---|---|---|
| `km0_rx_decide` (main) | +0.33 ns | +0.26 ns | 1.818 mm² | 5935 | 51 | 97.2 mW |
| `km1_rx_decide` (K a parameter) | +0.46 ns | +0.23 ns | 1.807 mm² | 5935 | 51 | 97.5 mW |

The module after synthesis: 0.050 mm² as `mul_alone`, 0.037 mm² as `mulk_alone`. The worst
path of both is `ts_re` → `qs_re`; `res_energy` → `rhs` is at +0.63 ns in `km0` and not among
the eight worst of `km1` (all at +0.64 ns or less). **`rhs[0]` and `rhs[50]` are flip-flops in
both**: the constant is folded inside the kept module, but the bits of its output that are
zero do not cross the kept port either, so the parent keeps their registers.

**Not adopted.** 0.011 mm² of a block of 1.8 is the whole gain; it would take a new shape in
`hw/rtl/lib/` and an amendment of ADR 0011 (decision 3, "parameters for widths only"). The
item of 2026-12-05 is closed by this entry. Kept on the server: `asic-km0_rx_decide-keep`,
`asic-km1_rx_decide-keep`; working directories removed.

**Not shown.** More than one seed; the receiver whole with the change.

## 2026-12-14 · R0-08c · detector A: window and run length against Pd at the false-alarm budget; today's constants are L = 48's run-4 threshold at a margin of 4

Command: `rxfront tune 4000` on the build server (32 threads, docker `rust:1-slim`, sources of
branch `r0-08c-tune`), output `reports/rx_front_tune.txt`. Float model (`front` then
`autocorrelation_metric` with the window as a parameter; the rule of `events` restated in the
tool). Phase 1: 4·10⁹ noise samples per window L ∈ {32, 40, 48, 56, 64, 72}, white and behind
`tailbw`'s ±8.3 MHz 65-tap low-pass (the narrowest filter that keeps the signal); for each run
length ∈ {1, 2, 4, 6, 8, 12} the lowest threshold on a 0.005 grid within the budget 5·10⁻⁸
events per sample (1/s), and within half and a quarter of it. Phase 2: Pd within 80 samples of
the STF start and the mean latency from it, 4000 frames per point (the same frames for every
row; CFO ±235 kHz, AWGN or static TGn D, as `rxfront pd`), with the thresholds of the filtered
noise; the frames themselves are not filtered (as in `pd`), which makes Pd slightly
pessimistic for a filtered receiver.

- **The filtered noise sets the threshold.** Its lag-16 correlation raises the tail: for L =
  48, run 4 the threshold at the budget is 0.515 on white noise and 0.555 behind the filter.
  Where the report has the filtered rate at a white-noise threshold, a threshold chosen on
  white noise exceeds the budget about tenfold behind the filter (L 32 run 8 and L 40 run 2,
  both 0.575 on white noise: 5.0·10⁻⁷ and 6.4·10⁻⁷). The rate of today's constants behind the
  filter, 1.2·10⁻⁸, agrees with the fixed receiver's 1.4·10⁻⁸ (`tailbw`, 2026-11-21).
- **Today's constants (L 48, run 4, θ 0.575) are exactly the margin-4 row of L = 48, run 4.**
  At that margin the other run lengths of L = 48 gain at most 0.04 in Pd at 2 dB (run 6:
  0.847 at 0.4 samples more latency; run 12: 0.862 at 3.8 more).

Pd (2 dB / 0 dB AWGN; TGn D 6 dB) and mean latency at 2 dB, selected rows:

| L | run | margin | θ | Pd 2 dB | Pd 0 dB | TGn D 6 dB | latency 2 dB |
|---|---|---|---|---|---|---|---|
| 48 | 4 | 4 (today) | 0.575 | 0.826 | 0.225 | 0.916 | 61.1 |
| 48 | 8 | 2 | 0.545 | 0.871 | 0.293 | 0.928 | 62.1 |
| 48 | 8 | 1 | 0.530 | 0.914 | 0.372 | 0.937 | 60.9 |
| 56 | 8 | 4 | 0.525 | 0.906 | 0.326 | 0.933 | 66.3 |
| 56 | 6 | 2 | 0.520 | 0.931 | 0.389 | 0.942 | 63.9 |
| 56 | 8 | 1 | 0.500 | 0.959 | 0.466 | 0.946 | 63.7 |
| 64 | 2 | 1 | 0.510 | 0.948 | 0.414 | 0.942 | 64.1 |
| 72 | 4 | 1 | 0.470 | 0.894 | 0.325 | 0.927 | 64.0 |

- L = 56 is the best window of those measured at each margin (margins 2 and 4 were run for
  L 48–64 only); 64 is close; at margin 1, 72 and 32–40 are worse. Comparing each window's
  best run at the same margin, L = 56 gains about 0.04 at 2 dB over L = 48 (margin 4: 0.906
  against 0.862; 2: 0.931 against 0.889; 1: 0.959 against 0.917). At 4 dB every row of
  L ≥ 48 is ≥ 0.996; at TGn D 9 dB 0.984–0.994. The table's rows are a selection, not each
  margin's best (L 48's best is run 12 at margins 1 and 2).
- Two kinds of change: **the threshold and run alone** (`THETA_NUM`, `DET_RUN`: parameters of
  `det_a`, vectors regenerated, G3 rerun) gain up to 0.09 at 2 dB by giving up margin; **the
  window** gains about 0.04 more at the same margin, but `rx_latch` requires `COARSE_LEN = 2·L`, so the
  coarse CFO window, the latch depth and the acquisition's timing move with it (G1/G2 of the
  front, G3 of `det_a` and `rx_latch`, the probe).
- A detector event is not a false packet: behind the same filter no acquisition in 2·10⁹
  samples (`tailbw`, 2026-11-21). The margin buys a lower search duty cycle (power) and tolerance to a
  filter narrower than ±8.3 MHz (×5 the rate at ±7.5 MHz, `tailbw`); its value is a decision
  (founder question, 2026-12-14). No constant is changed here.

Not measured yet (R0-08c's other items): per-mode thresholds for slot-gated TDMA (open
question 6), plateau-shape and energy-rise checks, an adaptive threshold from the noise
floor, spur resilience (open question 4), the hybrid A + B for TDMA. The fixed receiver at a
new setting (`tailbw`, G2) follows a decision.

## 2026-12-14 · R0-08c · detector A gated by an energy rise: at a margin of 2, ρ = 2 dB takes Pd at 0 dB from 0.29 to 0.83 and at 2 dB from 0.87 to 0.997, without changing the window

Command: `rxfront rise 4000` on the build server (32 threads, docker `rust:1-slim`), output
`reports/rx_front_rise.txt`. An event needs the run of detector A and, on the same samples, the
mean power of the last 64 samples at least ρ dB above the mean power of 128 samples ending 16
before them (`energy_rise_db`, `joint_events` in the tool: the rule of `rx_front::events` on the
joint condition). Phase 1: 4·10⁹ samples of the ±8.3 MHz filtered noise; per window, run and ρ
the lowest threshold on `tune`'s grid within half the budget (2.5·10⁻⁸, a margin of 2). Phase 2:
Pd within 80 samples and mean latency, on the frames of `tune` (same seeds) plus AWGN −2 dB.

| L | run | ρ | θ | Pd −2 dB | Pd 0 dB | Pd 2 dB | TGn D 6 dB | latency 2 dB |
|---|---|---|---|---|---|---|---|---|
| 48 | 8 | none | 0.545 | 0.030 | 0.293 | 0.871 | 0.928 | 62.1 |
| 48 | 8 | 1.0 dB | 0.500 | 0.104 | 0.545 | 0.964 | 0.951 | 58.2 |
| 48 | 8 | 2.0 dB | 0.425 | 0.232 | 0.826 | 0.997 | 0.974 | 50.9 |
| 48 | 8 | 2.5 dB | 0.360 | 0.195 | 0.794 | 0.998 | 0.970 | 46.9 |
| 48 | 8 | 3.0 dB | 0.300 | 0.076 | 0.517 | 0.976 | 0.951 | 49.0 |
| 48 | 4 | 2.0 dB | 0.460 | 0.207 | 0.789 | 0.995 | 0.969 | 50.3 |
| 56 | 8 | 2.0 dB | 0.400 | 0.252 | 0.864 | 0.999 | 0.976 | 51.9 |

- **The rise check is the larger lever.** At the same margin it gains more than the window
  (L 48 → 56: +0.04 at 2 dB, `tune`) and more than giving up the margin (margin 2 → 1: +0.04,
  `tune`). Detection is also earlier, 51 samples from the STF start at 2 dB against 62.
- **ρ = 2 to 2.5 dB is the optimum** of those measured: 2 dB is best at −2 and 0 dB for run 6
  and 8, 2.5 dB for L 48 run 4 (0.819 against 0.789 at 0 dB); at 2 dB SNR the two are within
  0.003. Above it the check cuts real packets at low SNR: a packet at 0 dB SNR raises the
  power by 10·log10(2) = 3 dB in expectation over a full short window, at −2 dB by 2.1 dB; and
  the detection usually comes before the 64-sample window is all STF (latency 46–66), e.g. at
  50 samples about 2.55 dB at 0 dB SNR. At ρ = 3 dB, L 48 run 4 is at the budget (θ 0.310) and
  loses (0.592 at 0 dB); runs 6 and 8 reach the grid's floor (0.300) with the event rate below
  the budget there (3.3–6.5·10⁻⁹), so for them ρ = 3 dB is not measured at the budget.
- With the rise check the run length matters little (L 48: run 4 0.995, run 8 0.997 at 2 dB).
- The rows without the rise check repeat `tune`'s margin-2 thresholds on new noise (0.565,
  0.545, 0.520 equal; 56/8 0.510 against 0.515) and, where the threshold is the same, its Pd
  on the same frames exactly.

**What the check assumes, not measured yet.**
- **The AGC.** The rise has to be measured on the power before the gain changes: a fast-attack
  AGC lowers the gain on a strong packet's STF and would cancel its rise. The AGC knows its own
  step (ADR 0007), so the comparison can add it in dB; to be measured with `agcmodel`'s
  `FastAttackAgc` before the check enters the model.
- **The 128 samples before the packet must be noise.** True after SIFS (16 µs = 320 samples
  > 208); a packet arriving during a weaker ongoing transmission rises by 10·log10(1 + P₂/P₁),
  ≥ 3 dB when it is the stronger one, and one weaker than the ongoing one could not be decoded
  anyway. TDMA slot timing (R0-18) to be checked against the window.
- **Cost.** Two new running power sums, over 64 and 128 samples (detector A's P₁, P₂ are over
  L = 48 and are not reused), and about 144 samples of history beyond the 64 detector A keeps;
  a compare with a constant (1 + 1/2 + 1/16 + 1/64 = 1.578, 1.98 dB, for 2 dB). Not
  synthesised.
- Phase 1's noise is filtered; the phase-2 frames and their noise are not (as in `tune`).
- In phase 2 the long window falls in the DC blocker's start-up (its gear shift, samples
  ≈ 25–190), which adds about 1–3 % to the noise power estimate and lowers the rise by
  0.05–0.13 dB: Pd slightly pessimistic. Phase 1 counts from sample 400, after it.

## 2026-12-14 · R0-08c · the energy-rise check behind the AGC (ADR 0008's hold): Pd holds at 0.995 at 2 dB, and the noise after a packet gives no more events than the budget

Command: `rxfront riseagc 20000` on the build server, output `reports/rx_front_riseagc.txt`.
The short preamble frame (560 samples) at 2–50 dB SNR over the ±8.3 MHz filtered noise the
thresholds were set on (`rise`, phase 1), through `FastAttackAgc` without a timer (`lock_hold`
0, ADR 0008 decision 2 as amended), power over 16 samples, unlock on a large overload, and a
hold from the control's first lock inside the packet to the packet's end, released there with
the gain back to the maximum (the tool's knowledge of the packet, as `rxagc`'s `FromLock`;
the front's own hold and its release on a clipping ADC are not modelled). The gain applied per
sample, I and Q clipped at ±1, no phase jump at a change. Detector A (L 48, run 8) three ways
on the same stream: no rise check (θ 0.545), the 2 dB rise of the power after the gain, and
of the power with each sample divided by its own gain before both power sums (θ 0.425 both).
Then 3000 samples of noise after the frame, events counted from 80 samples past it. Three
cases: idle noise at −30 dBFS at the largest gain with the DC blocker on and off, and idle
noise at −12 dBFS, 2 dB under the lock level, where a packet of 6 dB already moves the gain.
20000 frames per point; a tail is 5.84·10⁷ samples a point, where the noise alone gives about
1.2 events at 0.545 (2.0·10⁻⁸) and 1.5 at 0.425 with the rise (2.5·10⁻⁸).

- **Pd holds behind the control.** At 2 dB, 0.9958, 0.9950 and 0.9949 with the rise check
  (either form) against 0.8601, 0.8604 and 0.8608 without (`rise`, no control: 0.997 and
  0.871); 1.0000 at 6 dB and above in every case, where the gain moves inside the detection
  window (`changed` 1.0 from 30 dB at −30 dBFS, from 10 dB at −12 dBFS; 0.22 at 6 dB).
- **The tails stay at the noise budget.** Over the 24 points: 27 events without the rise check
  (≈ 29 expected) and 44 with it (≈ 35 expected), at most 6 at a point, including the points
  where the gain rose at or after the packet's end in every frame (`gain up` 1.0). No firing
  after strong packets and no false rise when the gain comes back up, within what 5.84·10⁷
  samples a point can show.
- **After the gain or with the gain out: identical** in every cell (Pd and tail counts); why,
  sample by sample, not traced. The simpler form, after the gain, suffices with this control.
- **A correction.** A first version of this run (not kept in the repo) used the control's
  withdrawn 512-sample timer instead of the hold. There the gain stayed low after the packet
  until the control's own power comparison left the lock, and detector A fired 0.3–0.7 times a
  strong packet in the tail on the DC blocker's leftover (6802–14543 events per 20000 frames at
  30–50 dB, none with the blocker off). With ADR 0008's release at the packet's end it does
  not happen. A front whose gain stays low after a packet would see it.

Not covered: the phase jump at a gain change (`agc_transient`), a DC offset per gain state
(`GainDc`), the front's own hold and its release on a clipping ADC, the fixed receiver.

## 2026-12-14 · decision · the founder on detector A (R0-08c)

On the measurements of 2026-12-14 (`rxfront tune`, `rise`, `riseagc`) the founder chose
(2026-12-14) the recommendation: **window 48, run 8, margin 2 (θ 0.425), plus the energy-rise
check of 2 dB** (power of the last 64 samples against 128 samples ending 16 before them).
Next under R0-08c: the rise check and the new constants in the model (`rx_front`), G1/G3
vectors, then `det_a.sv` and the rise block in RTL.

## 2026-12-15 · G3 · R0-08d: the receiver whole (`rx_top`: front, hand-off, data path)

The open item of 2026-11-23, "the decoder's side of the stream": the three blocks joined at
their pins with nothing between them, `hw/rtl/rx_top.sv`. The ADC's 12-bit samples go in.
Out come the MAC's events (rx_data's) and `hold` for the gain control (rx_handoff's). The
joins:
- rx_data's `in_ready` is rx_handoff's `out_ready`. It is a register in rx_data, so the
  loop has no combinational path (the second half of the open item: it already was one);
- rx_data's verdict goes to rx_handoff, which takes it on the next edge;
- rx_handoff's `adc_count` and `end_stamp` feed rx_data's age.
No new logic.

**Reference:** the closed loop the two schedules already form in the model:
`run_handoff` with `RxDataSchedule` as its reader, as `g2_rx_data_schedule` runs it. Its
events and their cycles, and `run_handoff`'s hold after each tick, are written by `rvec rx_top`
(`crates/radio-tools/src/rx_top_vec.rs`). This is a G3 against the model; the pieces' own
G1/G2/G3 are in their journals.

**Gate:** `make -C hw rx_top` (`hw/tb/tb_rx_top.cpp`, W = 12, R = 8, the hand-off bench's
idle pattern):
- every `rx_start`, octet and `rx_end` in its cycle with its fields, and no other cycle
  showing one, to well past the last event;
- `rx_age_valid` and `rx_age` exactly with the ends;
- `hold` in every cycle.

Result: **20 runs, 83 136 samples, 702 464 cycles, 388 197 of them held, 2 376 events,
18 ages, 0 mismatches**. The runs:
- one frame at each of the 8 rates (30 dB, −22 to +20 ppm);
- a frame sent with a seed of 0;
- two frames 0.8 µs apart (called a SIFS here by mistake; corrected below);
- four 6 Mb/s frames at 1 to −2 dB, one of which fails SIGNAL (parity);
- a frame 20 dB stronger inside a long one's data (the first aborted, the second decoded);
- a 1200-octet frame at 30 ppm;
- 6 Mb/s frames hit in their data by clipping bursts of 4 to 24 samples.

Ends: 17 decoded, 1 seed zero, 1 SIGNAL, 1 aborted.

**Mutants** of the joins (built with `-Wno-fatal`, since `-Wall` alone already rejects a
dropped port as unused): 10 run, 9 fail.
- Fail: the verdict never delivered; the hand-off ignoring the reader's ready; the count and
  the stamp swapped; `sig_patient`, `sig_symbols` and `sig_tag` lost; the CFO word not handed
  on; `ratio` not passed; the mark's kind lost.
- Two passed in the first round:
  - `sig_patient` lost: the clipping scenes and the `hold` check were added for it;
  - the CFO word not handed on: the 30 ppm frame was added for it.
- **Equivalent at the pins:** `sig_fail` lost. A failed verdict carries 0 data symbols, so
  the hand-off's end of the frame by its length falls where its stop would. The only
  difference is the stamp, and no decoded end reads it.

**Open:** the joined receiver through timing and the open ASIC flow (area against ADR 0008's
2.5 mm²); `det_a` serial after R0-08c (PR #157), which regenerates these vectors.

## 2026-12-15 · G0 · R0-08c: detector A with the energy-rise check, as decided (run 8, θ 0.425, ρ 2 dB)

The founder's decision of 2026-12-14 (above) in the model and the RTL. The rule is the one
measured by `rxfront rise`/`riseagc` (`joint_events`, `energy_rise_db`), on detector A's own
input y (the DC blocker's output), with two additions the implementation found it needs:

- **fire_A(n)**: the metric |C|/√(P₁P₂) ≥ θ over the window of L = 48 (unchanged).
- **rise(n)**: the mean power of y(n−63) … y(n) at least ρ times that of the 128 samples ending
  16 before them, y(n−207) … y(n−80); true when that window's power is 0. **The samples
  before the stream's first are taken as 0** (the measurement had noise from the first sample,
  so it did not decide): a packet right after the receiver starts rises from silence; with
  "false until both windows are full" every packet in the first 10 µs was lost
  (`dc_blocker_start_up_settles_and_packets_near_the_stream_start_are_acquired`).
- **The run counter counts samples with fire_A and (rise or the waiver)**; an event at
  DET_RUN = 8, the counter restarting after each event, on a sample that does not count, and
  on the acquisition's clear.
- **The waiver** (`RISE_WAIVER` = SEARCH_OFFSET + SEARCH_LEN = 264): after an event the rise is
  not asked for 263 samples, the search window the event opens or moves; the acquisition's
  clear ends it. Without it, a strong packet behind the AGC failed: its first samples, before
  the gain settles, are clipped and land in the reference window 80 samples later, the rise
  then fails for up to 208 samples, the events that keep the search open stop, and the search
  closed on the maximum a symbol early (`g1_agc`, 2 of 40 frames at 45 dB, 5 of 40 at 60 dB;
  the same with θ 0.575 and run 4 plus the rise, so the rise alone). A first version waived
  the rise while the LTF search was open; it is the same for an open search but asks the
  detector for the search's state, a path back from the end of the front's pipeline, so the
  waiver is the detector's own. Noise gives an event about once a second, so the measured
  false-alarm rate stays the rule's.

**Integer form** (`rx_front_fixed`, the RTL): S(n) = Σ |y|² over the 64, the reference
S(n−80) + S(n−144) (Y_BITS = 13: |y|² < 2^25, S < 2^31, exact). rise ⇔ S·2^(RHO_SHIFT+1) ≥
RHO_NUM·(S(n−80) + S(n−144)). Constants: **θ² = 11840/2^16** (θ 0.425046) and **ρ =
1624/2^10** (2.0029 dB), the nearest at or above the decision with **5 set bits** each — every
set bit is an operand of the RTL's comparison, and the threshold's sum was the front's least
timing margin (silicon_probe.md, 2026-11-30); the nearest at or above (11838, 8 bits; 1623,
7 bits) would take the threshold from 12 operands to 16. 4.6·10⁻⁵ in θ and 0.003 dB in ρ are far below the
grids measured on (0.005, 0.5 dB). The float model takes θ = 0.425 and ρ = 10^0.2.

**Where.** Float: `rx_front` (`AUTOCORR_THRESHOLD`, `AUTOCORR_RUN`, `RISE_*`, `RxConfig::rise`,
`RiseState`, the waiver in `events` and `RxFront::push`). Integer: `DetFixed` (S, its history,
the rise), the counter and waiver of `detector_a_trace_fixed` / `RxFrontFixed::push` step 1;
`FixedRxConfig` gains `rho_num`, `rho_shift` (0: no check). RTL: in `det_a` (not a block of its
own): S from the two terms P₂ adds and P₁ drops (stage 1), its memory of 256 (`ram_1w2r`, read
in stage 1 for S(n−80) and S(n−144), masked to 0 before they exist), the comparison in stage
4 (`sumge_alone`, one operand against ten), the waiver a down-counter that `clear` empties;
a new output `rise`. Constants through `rx_front_rom_pkg` (`rvec`).

**What it costs**, beyond the measured gain:
- **A second packet at the power of the first within ≈ 10 µs is not detected** (it does not
  rise): RIFS (2 µs, obsolete since 802.11-2016) is lost; after a 2.4 GHz SIFS (10 µs, 200
  samples) the reference window holds a few samples of the first and the second rises
  (`a_second_packet_needs_its_own_rise_or_a_gap`: RIFS 0 of 20, SIFS 20 of 20).
- **A tone no longer holds the search open** before a packet: under a spur of the noise's
  power at 4 dB SNR the float receiver acquired 386 of 400 with θ 0.425/run 8 and no rise,
  368 with the rise and no waiver; with the waiver the gates' bound (≥ 360 placed) holds.

**Gates.**
- G1: the float model's events equal the measured rule (with the waiver) written out from its
  definition; the Annex I.1 frame (`g1_annex_i1`) is still detected.
- G2: the integer detector's events equal the float's except in a stretch with a sample on
  the edge; count them.
- G3: `make -C hw` bit-exact on regenerated vectors; `det_y` with power steps and the waiver's
  edges; a mutant each.

## 2026-12-15 · gate · R0-08c: detector A with the rise and the waiver — G1, G2, G3

Commands (rustc 1.100.0, Verilator 5.054): `cargo test --release --workspace` all pass;
`cargo test --release -p radio-phy --test g1_rx_rise -- --nocapture` 6 passed; `make -C hw
vectors` then `make -C hw` exit 0, every gate 0 mismatches. Test written first, failed to
compile.

- **G1** (`g1_rx_rise`): the default is the decision (θ 0.425, run 8, windows 64/16/128, ρ
  10^0.2; integer 11840/2^16, 1624/2^10); on six streams of 24 packets at 0–6 dB with CFO, the
  float model's events equal the rule written out (direct sums, the ratio in dB, the waiver):
  1524 events, no sample on an edge; a steady short-training period at the noise's power
  never fires, without the check it fires all along, a 3 dB step fires within 64 samples; RIFS
  and SIFS as above; an acquisition under a steady tone ends the waiver: no search reopens
  after it in 10 of 10 frames, float and integer acquiring at the same sample.
- **G2**: detector A alone on the same 13-bit samples: 1524 events, 40 differ, every one in a
  stretch with a sample within 10⁻³ of θ or 0.01 dB of ρ (an edge moves the counter's phase
  for the rest of its stretch); bound 5 %. `rx_front_fixed::tests`: the rise against its
  definition at full scale (sums to half their bounds, both sides, silence, ρ 0 off).
- **The front's gates, rerun** (every existing test of `g1_rx_front`, `g2_rx_front`, `g1_agc`,
  `g2_rx_decision`): what changed and why — `g2_rx_decision` runs with ρ 0 (it gates the
  decisions' schedule; its tone scenes need a detector that fires under a steady tone);
  `decision_latency_only_delays_the_result` keeps the rise: its close pairs (the second packet
  0–40 samples after the first) now give one acquisition, both without the rise; every
  acquisition still moves by exactly L (with the waiver ending at the result); under a tone,
  with the rise no later acquisition moves (0 of 18: the acquisition ends the waiver and the
  tone does not rise), without it every one moves with L (26 of 26 with run 8; with run 4
  some did not), both asserted; `dc_offset_needs_the_
  blocker` unchanged.
- **G3**: `det` 18 943 samples, `det_y` 26 500 (power steps over the rise's range; two
  segments chosen so that a waiver one sample shorter, and one longer, changes an event),
  `det_ge` with THETA_NUM 11840 (equalities built from 11840 = 2^6·185), the latch, search,
  decide, front and handoff chains: 0 mismatches. Scenes of `rvec` re-placed for the new
  detector (the tone that opens a search at an acquisition, the burst lengths for ties and
  zero energies, the tone placement for the latch's waits, the second of two frames 30
  samples apart 6 dB stronger).

**Mutants** (restored with `cp` and `touch`). RTL, 9 run, 9 fail: the rise's shift, the mask
of S(n−80), the read address 79, the waiver not emptied by `clear`, the waiver one longer and
one shorter, no waiver, S's subtraction always, a rise operand's bit. The pre-PR review ran 7
more, all failing: the mask of S(n−144) removed, either mask a sample early or late, the
S(n−144) read at 145, an event given priority over `clear` for the waiver (`decide`: so an
event and an acquisition on one sample are in the vectors). Model, 8 run, 8 fail: the
reference window 16 samples late, no waiver after an event, the waiver left by an acquisition
(float, integer), the ratio swapped, no rise in the integer and in the float receiver, no
zero history (a first version of this mutant was equivalent: at the start the reference is 0
and the comparison holds anyway).

Open: the PER reports that include the front (`rxper fixed` front cases, `rxagc`) are rerun on
the build server after the merge and recorded.

## 2026-12-15 · decision · the founder accepts the two additions (R0-08c)

The founder (2026-12-15) accepted both additions as implemented:
- the rise waived for an event's search window (264 samples), with an acquisition ending
  the waiver;
- the samples before the stream's start taken as 0.

Rebased on `rx_top` (#166), the vectors regenerated with this detector. Two runs changed,
and both are the rise's known behaviour, not a fault:
- `two_frames` had its second frame 16 samples (0.8 µs) after the first; the #166 entry
  called that gap a SIFS by mistake (a SIFS is 16 µs, 320 samples). With the rise the
  second frame is missed: the accepted cost for equal-power packets closer than ≈ 10 µs.
  The scene is now two runs: `sifs_pair` (320 samples, both frames decoded) and
  `close_pair` (16 samples, the second missed, kept to record the cost).
- `weak1` (6 Mb/s at 0 dB): nothing was found before; now it is found and fails SIGNAL.

`make -C hw rx_top`: **21 runs, 2 439 events, 19 ages, 390 996 held cycles, 0 mismatches**.
The ends are 18 decoded, 1 seed zero, 2 SIGNAL and 1 aborted.

## 2026-12-16 · gate · detector A: the waiver's and the run's tests as registers of their own (timing, no change of function)

The first run of the front through the open flow since R0-08c (`fr1_rx_front`, main 1b4d254;
`silicon_probe.md`, this date) failed setup by 0.85 ns after the clock tree on paths from the
threshold's sum (`sqd_im3`) into the counter `count`, the waiver `wv` and `event_o`: R0-08c put
`wv != 0` (an OR of its bits) and `count + 1 >= DET_RUN` (a compare) behind the threshold's
result. Both depend on registers only, so `det_a.sv` now keeps them as flip-flops of their own
(`wv_on`, `at_run`), their next values taken by the same selects as `wv`'s and `count`'s; the
threshold meets only the selects. Same values every cycle.

| Gate (branch `r0-08d-det-a-timing`, d1cd56f) | Result |
|---|---|
| `make -C hw det` | 11 segments, 18 943 samples, 902 events, **0 mismatches** |
| `make -C hw det_y` | 8 segments, 26 500 samples, 1 735 events, **0 mismatches** |
| `make -C hw front` (R = 11, 16) | 78 810 samples, 74 acquisitions, **0 mismatches** each |
| `make -C hw rx_top` | 21 runs, 2 439 events, 726 587 cycles, **0 mismatches** |
| `make -C hw lint` | clean |

Mutants (restored with `cp` + `touch`): `at_run`'s next value one sample late (`count + 3`)
gives **1 706 mismatches** in `det`; `wv_on` ending the waiver a sample early (`wv > 2`) gives
0 in `det` and `front` and **36** in `det_y` (its `waiver_shorter_edge` segment, made for that
length). The same early end written into main's `wv != 0` also passes `det`: `det_y` is the gate
of the waiver's length.

Through the flow (`fr2_rx_front`): **+0.34 ns setup, hold +0.15 ns, 0 failing endpoints** (was
−0.80 ns after the clock tree in `fr1`). `scripts/check.sh` green.

## 2026-12-16 · report · the front's PER reports rerun after R0-08c (detector A's run 8, θ 0.425, the rise and its waiver)

The seven committed reports that pass through detector A, made again from main c4d200f (the
detector of #157; no change to it since but #185's timing, which keeps every value) on the
build server: `cargo build --release -p radio-tools --bins`, then `<bin> <mode> 2000` for
`rxper fixed`, `rxper stream`, `rxagc loop`, `release`, `level`, `dc`, `per`, all exit 0. The
files in `docs/gates/reports/` are replaced by them.

| Report | Lines changed | What moves |
|---|---|---|
| `rx_ofdm_fixed.txt` | 18 of 85 | PER by ≤ 0.001 a cell; the SNR at 10 % PER by ≤ 0.1 dB, the integer receiver's loss against float by ≤ 0.01 dB |
| `rx_front_stream.txt` | 1 of 18 | TGn D 54 Mb/s: 219 → 218 errors of 2000, 10 → 11 of one kind |
| `rx_front_agc_loop.txt` | 20 of 93 | in the model's default column (front + release by rate) errors by ≤ 1 of 2000 a cell; in the variant *front + release +40* the rows *under −25 dB* lose 31 to 48 errors (276 → 228 at 12 Mb/s), and *t<max + front +400* moves by up to 10 (56 → 66, noise −5, frame + SIFS); detections of the 4000 by up to 3 (467 → 470) |
| `rx_front_agc_release.txt` | 13 of 122 | errors by ≤ 6 of 2000 a cell (29 → 35, *under −10 dB* 12 Mb/s, fifth column), ≤ 3 elsewhere; detections of the 4000 by up to 8 |
| `rx_ofdm_agc_level.txt` | 12 of 81 | ≤ 1 frame of 2000 a cell down to −48 dBFS; up to 4 at −54 and −60 dBFS (413 → 409), where 200 to 900 fail |
| `rx_ofdm_agc_dc.txt` | 1 of 90 | 850 → 849 of 2000 in one cell |
| `rx_ofdm_agc_per.txt` | 22 of 187 | ≤ 2 frames of 2000 a cell; every SNR at 10 % PER within 0.01 dB |

The changes are a few frames of 2000 a cell, larger only in a variant of `rxagc loop` that
was measured and not chosen (*front + release +40*); no conclusion drawn from these reports
changes. The detector of R0-08c is the one the
journals' figures stand for from here on.

## 2026-12-18 · G3 · detector A's fifth stage (Q15)

The founder's answer to Q15, 2026-12-17: yes. The whole receiver missed 160 MHz by about 1 ns
after the clock tree in three placements (`silicon_probe.md` 2026-12-16, `ra1`–`ra3`), all on
detector A's stage 4: the threshold's and the rise's wide comparisons and the run, the waiver
and the event behind them in one clock.

**What changed.**
- `det_a.sv`: stage 4 registers the two comparisons' results (`f5`, `r5`), their valid (`v4`)
  and `clear` (`clr5`); the run counter, `at_run`, the waiver and the event are made from them
  in stage 5. `fire`/`rise`/`event_o` are 5 edges after the sample's (4 before).
- `clear` is still taken in the cycle sample n is in stage 4 (`clr5` registers it with that
  sample), so the run's reset stays on the same sample and the decision's deadline,
  Y(n + L) + 3, does not move. No acquisition and no per-sample output moved: of the vectors only
  `decide.txt` changed, and only in its schedule's cycles.
- `rx_latch`'s contract: the latch's CORDIC request is in the event's cycle, a clock later, so
  D·R ≥ 25 (24 before). The front's default D = 4 at R = 8 keeps 7 clocks. D = 3 at R = 8 and
  D = 4 at R = 6 no longer meet it: the `latch` gate now runs D = 3 at R = 9 and 16, D = 4 at
  R = 7 and 8, D = 5 at R = 5 (nothing to spare) and 6; `front`, `search` and `decide` skip
  D·R < 25 (D = 3 at R = 8). ADR 0006 and ADR 0012 have a note.
- The cycle model (`rx_decision.rs`): `det_latency` 4 → 5 (the latch's request cycle) and a new
  `clear_latency` = 3 (the deadline, which used `det_latency − 1`). Its gate's "the latch goes
  first" case now meets the latch at w = 15 (a back-off of 50 ns; 100 ns before).
- Testbenches: the event latency in `tb_det` (5), `tb_det_y` (4, from its own reference point),
  `tb_latch` (5) and `tb_decide` (5).

**Evidence** (branch `r0-08d-det-a-stage5`): `make -C hw det det_y latch front search decide
decide_t1 handoff rx_top`: 0 mismatches in every build; lint clean;
`cargo test -p radio-phy --test g2_rx_decision`: 8 passed.

**Test the test.** Before the model change `decide` failed with 10 mismatches (the CORDIC's
grants one cycle off where a decision met a latch); before the testbench changes `det` and
`det_y` failed on every sample (the latency). Mutant: stage 5's counter reset on the raw `clear`
instead of `clr5` (the clear a sample late): `decide` 52 mismatches (`latch` passes: its chain
clears outside a run). Restored with `cp` + `touch`.

Next: the whole receiver again on the server (`rx_all`, the left-edge placement of `ra1`).

## 2026-12-18 · G0 · the front over N chains, chain 0 the master (R0-17, Q12)

**Decided.** The founder answered Q12 on 2026-12-17, as recommended (ADR 0013, notes of
2026-12-17). Chain 0, where the MAC puts its chosen antenna, places the link's window. Its
carrier estimate drives every chain's rotator: one reference clock gives one offset (ADR 0009).
The other chains follow chain 0's hand-off. The data path (`rx_data_n`) already takes N
lockstep streams with one set of metadata (gate 4).

**What runs per chain.**

| Part | Chain 0 | Chains 1 … N − 1 |
|---|---|---|
| `rx_front` (DC blocker, detector A, latch, NCO, search, decision) | yes, as today | none |
| The second history (the ADC's samples, sample n at n mod HISTORY) | yes | yes, written in the same cycles: one ADC clock for all |
| The packet's DC offset from its two long training symbols (`dc_estimate`) | yes | yes, its own, at chain 0's addresses and cycles |
| The replay: offset out, CFO turned out, narrowed to 13 bits | yes | yes, chain 0's CFO word and phase, its own offset |
| The tick: declarations, verdict, marks, overrun, hold | yes | none: chain 0's |
| The rail check and the hold's release | chain 0's (**Q16**) | none (**Q16**) |

**The split** follows `rx_channel` / `rx_symbol` (ADR 0013, decision 4):
- `rx_handoff` becomes its control, unchanged, plus a slice: `rx_hand_slice`, holding the
  history, the LTF sums, `dc_estimate`, the rotator and the narrowing.
- A new top, `rx_handoff_n` (NCH a parameter, 1 to 8), runs one control and N slices in
  lockstep.
- Its out stream is `rx_data_n`'s in: one valid, ready, end, kind, first and tag, and N
  samples.
- `rx_top_n` joins `rx_front` (chain 0), `rx_handoff_n` and `rx_data_n` at their pins, as
  `rx_top` does.
- With N = 1 everything is today's `rx_handoff` and `rx_top`, to the bit and the cycle. Their
  committed vectors and G3 gates stand.

**The model.**
- `RxHandoffFixed` gains `push_link`: N ADC samples a step. Chain 0's sample goes through the
  front as today. Every chain's sample goes into its own history. Each beat carries N samples,
  each less its own chain's offset and turned by chain 0's phase.
- `run_handoff`'s cycles do not change: the control is chain 0's alone.
- The closed loop over N chains is `run_handoff` with `RxDataSchedule::new_link` as its reader.

**Gates, in order.**
1. **Model G1 (composition).**
   - Chain c's stream from `push_link` equals that of a single-chain `RxHandoffFixed` fed
     chain c's samples with chain 0's acquisitions forced (the existing forced-acquisition
     path, `handoff_forced`'s).
   - At N = 1, `push_link` equals `push`.
   - Over N chains, the PER of the closed loop at least that of chain 0 alone (MRC gain, ADR
     0013's `rxlink` runs).
2. **G3 `rx_handoff_n`:**
   - at 1 chain, unchanged;
   - at 2, 4 and 8 chains, against `push_link` (every beat) and `run_handoff` (every cycle).
3. **G3 `rx_top_n`** at 2, 4 and 8 chains, against the closed loop: every event and its
   cycle.
4. **Mutants:**
   - a slice reading one address off;
   - a slice with chain 0's offset;
   - a slice's phase not reset at the window;
   - the slices' streams one beat apart.

**Q16 (to the founder, a default taken): the rail check over N chains.** The hand-off gives up
a packet's hold when its ADC clips (2 of 4 samples on a rail; 24 of 32 once SIGNAL said
patient): a clipping ADC is not receiving the packet the hold was raised for.
- **Default, recommended:** chain 0's rails only. The hold and its release belong to the
  master, and a clipping chain c only spoils its own share of the combined sum, which MRC
  weights by its channel.
- **Alternative:** any chain's rails. This is safer against one chain overdriven by a nearby
  transmitter, but one bad antenna can then end every packet.
- **Changing it later:** an OR over the slices' flags. It is local to `rx_handoff_n`.

**Open (ADR 0013):** a chain other than 0 has no acquisition of its own. If chain 0 misses a
packet, the link loses it (the cost the founder accepted with Q12).

## 2026-12-18 · G1 · the hand-off over N chains in the model: `RxHandoffFixed::push_link`

Gate 1 of the G0 above. `RxHandoffFixed::new_link(…, chains)` keeps a history per chain and,
at chain 0's acquisition, each chain's offset from its own two long symbols (chain 0's T1 and
CFO word). `push_link` turns every chain's sample by chain 0's phase of that sample. The
control (front, tick, hold, rail check, marks, pace) is chain 0's. `push` is now `step` with
no other chain.

**Gate** (`crates/radio-phy/tests/g2_rx_handoff_link.rs`, 3 tests):
- **Each chain is the hand-off of its own samples.** At 2, 4 and 8 chains, each chain with
  its own gain, angle, noise and DC, three packets per run (±33 ppm): chain c's stream of
  every packet equals `handoff_fixed` of chain c's ADC samples from chain 0's T1 window with
  chain 0's CFO word. `handoff_fixed` is the batch hand-off, gated by hand and against the
  float chain.
- **At one chain, `push_link` is `push`:** beat for beat, hold for hold and acquisition for
  acquisition, with a reader away one period in seven.
- **The control is chain 0's alone:** with the other chains noise, a full-scale square wave
  (every sample on a rail) or a copy of chain 0, the acquisitions, the hold, and every beat's
  period, first flag and mark are the same. The default of Q16 holds: other chains' rails do
  not release.

**Test the test:** four mutants, each failing one test:
- the other chains with chain 0's offset;
- their phase taken after chain 0's step;
- their address one off;
- their offset's window one sample off.

The file was restored with `cp` + `touch`. The existing hand-off gates
(`g2_rx_handoff*.rs`) are unchanged and pass (`check.sh`).

Next: gate 2, `rx_hand_slice` and `rx_handoff_n`, with the vectors from `push_link`.

## 2026-12-18 · G3 (one chain) · `rx_handoff` split into `rx_handoff_n` and `rx_hand_slice`

The first half of gate 2 of the G0 above.
- **The slice** (`rx_hand_slice.sv`) holds one chain's datapath: the second history (the
  512-word memory), `rq_word`, the two LTF sums, `dc_estimate`, the offset's subtraction, the
  rotator's four products and the rounding, and an 8-word buffer of samples.
- **The control** (`rx_handoff_n.sv`) keeps the rest: the counts and addresses, the tick, the
  phase and the quarter-wave table (`c2`/`s2` go to every slice), the valid and first-flag
  pipelines, and the buffer's pointers and flags.
- **The rail check** reads chain 0's samples: Q16's default.
- **`rx_handoff.sv`** is now `rx_handoff_n` with NCH = 1, with its ports as they were.
- **Hierarchical names that changed:**
  - the testbenches' probes: `u_handoff.u_n.…`;
  - the placement files: the history's macro is `u_ho.u_n.g_slice\[0\].u_slice.u_hist.…`.

**Evidence** (branch `r0-17-handoff-n`), unchanged to the bit and the cycle:
- `make -C hw handoff`: 0 mismatches in all six runs;
- `make -C hw handoff_forced`: 0 of 240 cases differ;
- `make -C hw rx_top`: 0 mismatches;
- lint clean, and `scripts/check.sh` green.

Next: the bench over N chains (`handoff_n`, vectors from `push_link`) at 2, 4 and 8 chains,
with the G0's mutants.

## 2026-12-18 · G3 · the hand-off over 2, 4 and 8 chains (`make -C hw handoff_n`)

The second half of gate 2 of the G0 above.

**Vectors** (`rvec handoff_n` → `hw/vectors/handoff_n.txt`): three segments of the front's
stream at W = 12:
- R = 8 with the always-ready reader;
- R = 8 with the slow one;
- R = 11 with the random one.

Chain 0 is as in `handoff`, with cycles and beats from `run_handoff`. Chains 1 … 7 are chain
0's ADC samples turned by c quarter turns, scaled, offset by (37c, −23c) and dithered,
clamped to the ADC's range. Their expected samples in every sample beat come from
`RxHandoffFixed::push_link`, run beside the one-chain model on the same verdicts and reader.
rvec refuses to write a segment where chain 0 of `push_link` differs from the one-chain model
in any period.

**Bench:** `tb_handoff.cpp` built with `-DNCH=k` on `handoff_n_chain.sv`.
- Chain 0 is held to everything `handoff` holds it to: beats in their cycles, the hold, the
  offset's probe, the count and the stamp.
- Every other chain's I and Q is compared in every beat taken.
- No chain's pins follow `out_ready`.
- With NCH = 1 the bench is the `handoff` gate as before.

**Result:** 0 mismatches in all six runs:

| Chains | R | Other chains' samples compared |
|---|---|---|
| 2 | 8 | 4 600 |
| 2 | 11 | 9 376 |
| 4 | 8 | 13 800 |
| 4 | 11 | 28 128 |
| 8 | 8 | 32 200 |
| 8 | 11 | 65 632 |

`make -C hw handoff` is unchanged: 0 mismatches.

**Test the test.** Mutants of `rx_handoff_n`'s slice instantiation, on chains c ≥ 1 only. Every
one fails:

| Mutant | Mismatches |
|---|---|
| The read address one off | 9 168 |
| The quarter-wave table a stage early (`tc`/`ts` for `c2`/`s2`) | 8 693 |
| The buffer read one beat ahead | 9 141 |
| No offset estimate | 9 200 |
| The input Q's lowest bit flipped | 5 910 |

The G0's "chain 0's offset" mutant, as first written (chain 0's Q into a slice), was caught by
lint as an unused input before it could run, so the LSB flip replaces it. The file was
restored with `cp` + `touch`.

Next: gate 3, `rx_top_n` (`rx_front`, `rx_handoff_n` and `rx_data_n`) against the closed loop
over N chains.

## 2026-12-18 · G1 · the closed loop over a link: `run_handoff_link` (gate 3's reference)

The G0 says the closed loop over N chains is `run_handoff` with `RxDataSchedule::new_link`
as its reader. `run_handoff` handed on chain 0's samples only, so it gains a link form.

**The model.**
- `run_handoff_link(x, others, …)` is `run_handoff` carrying chains 1 … N − 1.
  - Every cycle, beat and decision is chain 0's, as before.
  - Each other chain sums its own history at chain 0's estimate addresses, makes its own
    offset with `offset_of_sums`, and turns each word by a copy of chain 0's phase of that
    word.
  - Its samples travel with chain 0's through the rotator's flight and the buffer, and are
    dropped with them.
- `run_handoff` is now `run_handoff_link` with no other chains.
- `HandoffReader` gains `link_beat(clock, beat, others)`. By default it is `beat`.
  `RxDataSchedule` takes a link beat as one `LinkBeat` when it was made by `new_link`.

**The gate:** `the_closed_loop_over_a_link_carries_push_links_samples`, in
`g2_rx_handoff_link.rs`. It runs three frames (12, 36 and 6 Mb/s) at 18 dB and 12 ppm,
each chain with its own gain, noise and DC. The maps are [0 1], [0 0 1 1] and
[0 1 2 3 0 1 2 3]. The data path takes T ≤ 6: on 8 transceivers its schedule reports
CORDIC requests out of order, as `rx_data.md` says it would. The test holds:
- no violation of the schedule, and every frame `Decoded`;
- the beats and cycles, and the hold, equal `run_handoff` on chain 0 alone with a reader
  answering as the link's did, cycle for cycle;
- every sample beat's N samples equal `RxHandoffFixed::push_link`'s, given the run's room
  and verdicts (more than 1 000 sample beats each).

The reference is `push_link`, which is G1 against the batch `handoff_fixed` (above) and the
gate `handoff_n` holds the RTL to.

**Test the test.** Each mutant of `run_handoff_link` fails the gate:
- chain 0's offset in another chain's turn;
- another chain's replay one word off;
- another chain's sums one word off.

`g2_rx_data_schedule`, `g2_rx_data_schedule_link` and the vectors are unchanged
(`check.sh`).

Next: `rvec rx_top_n` from this loop, and `rx_top_n.sv` with its G3.

## 2026-12-18 · G3 · the receiver over a link: `rx_top_n` at 2, 4 and 8 chains (gate 3)

**The RTL.** `hw/rtl/rx_top_n.sv` (parameters NCH, NTX, D_SAMPLES, W) is `rx_top` with
`rx_handoff_n` and `rx_data_n`:
- chain 0's ADC feeds the front;
- every chain's ADC feeds the hand-off's slices;
- `xcvr[c]` is `rx_data_n`'s map;
- the joins are `rx_top`'s.

`rx_top.sv` is unchanged.

**The vectors** (`rvec rx_top_n` → `hw/vectors/rx_top_n.txt`, 2.2 MB) come from the closed
loop of `run_handoff_link` with `RxDataSchedule::new_link` (gated above). The format is
`rx_top`'s, plus an X line (N, T and the map) and N pairs on each x line. The maps are
[0 1], [0 0 1 1] and [0 1 2 3 0 1 2 3], with T of 2, 2 and 4.

Each map has seven runs:
- frames at 6, 18, 36 and 54 Mb/s, at 28 dB and from +20 to −19 ppm;
- a 6 Mb/s frame at 1 dB, which decodes over the link;
- a frame 20 dB stronger inside a long one, which aborts the first;
- chain 0 clipping 24 samples in a 6 Mb/s frame's data (Q16's default: chain 0's rails).

`adc_link` makes the chains from one transmission and one clock. Each chain has its own
gain, its own angle, its own noise and its own DC.

Cover: 21 runs, 21 decoded, 3 aborted, 1 350 octets, 21 ages. `rx_top.txt` is unchanged
byte for byte.

**The bench** is `tb_rx_top.cpp` built with `-DNCH=k`. It replays the runs with k chains:
- every chain's sample at the pins in its cycle, and garbage on all of them while idle;
- the map set before reset;
- the same checks as `rx_top`: every event in its cycle with its fields, the age, and the
  hold in every cycle.

**Evidence** (`make -C hw rx_top_n`):

| NCH | NTX | runs | samples | cycles | events | mismatches |
|---|---|---|---|---|---|---|
| 2 | 2 | 7 | 18 920 | 160 839 | 466 | 0 |
| 4 | 2 | 7 | 18 920 | 160 839 | 466 | 0 |
| 8 | 4 | 7 | 18 920 | 160 839 | 466 | 0 |

`make -C hw rx_top` (one chain, the same bench at NCH = 1): 21 runs, 2 439 events,
0 mismatches.

**Mutants.** Each was restored with `cp` + `touch`, and `cmp` confirmed the restore.

| Mutant | Result |
|---|---|
| The last chain's beats conjugated into the data path | 6 381 mismatches |
| The map rotated by a chain (`{xcvr[0], xcvr[NCH-1:1]}`) | survives at every N: equivalent here, see below |
| One input bit of chains ≥ 1 flipped in the hand-off | survives: below the pins' resolution, see below |

- **The rotated map is equivalent in these scenes.** All chains share one oscillator, and
  no transceiver has a phase of its own. Which chains share a transceiver therefore changes
  no decoded bit, and a rotation keeps T, which sets the schedule. `rx_data_n`'s G3 gates
  the map itself: its "T taken as NTX" mutant gave 5 604 mismatches.
- **The one-bit mutant is caught one level down.** The receiver's pins carry decoded octets
  and their cycles. One LSB on one chain at 28 dB changes neither. `handoff_n` gates the
  hand-off's samples bit for bit, and caught the same mutant with 5 910 mismatches.

**The G0's gates are done:** 1 (model), 2 (`handoff_n`), 3 (`rx_top_n`) and the mutants.
The rail check over N chains stays on Q16's default, chain 0 only, until the founder answers.
## 2026-12-18 · G1/measurement · the closed loop over a link decodes at least chain 0's frames; the acquisition then sets the limit (Q17)

This is the G0's gate 1, third clause: over N chains, the closed loop's PER is at least chain
0's alone. #195 did not cover it. It can be run now that the closed loop exists over a link
(`run_handoff_link`, above).

**The run.** 40 scenes of one 6 Mb/s frame of 60 octets at 10 ppm. Each chain has its own
gain (1 to 0.65), angle, noise at the stated SNR and DC (`scene` in
`g2_rx_handoff_link.rs`). The closed loop runs over the first N chains, with the map
alternating 0, 1, … (T = 2 from two chains on). A frame is right when it ends `Decoded` with
every octet equal to the PSDU's. A frame is acquired when chain 0's front acquires.

| SNR | 1 chain | 2 chains | 4 chains | 8 chains | acquired |
|---|---|---|---|---|---|
| −2 dB | 0 | 0 | 7 | 8 | 8 |
| 0 dB | 3 | 20 | 37 | 37 | 37 |
| 2 dB | 30 | 38 | 40 | 40 | 40 |
| 4 dB | 40 | 40 | 40 | 40 | 40 |

(`cargo test --release -p radio-phy --test g2_rx_handoff_link measure -- --ignored --nocapture`.)

**The gate:** `over_a_link_the_closed_loop_decodes_at_least_chain_0s_frames`. At 0 and 2 dB:
- no fewer frames are right with each doubling of the chains;
- the acquisitions are the same at every N;
- from four chains on, every acquired frame is right;
- at 0 dB, four chains get at least 20 more frames right than one (they get 34 more).

Mutant: every chain is handed chain 0's samples (no diversity). Both this gate and the
`push_link` gate fail; the file was restored with `cp` + `touch`.

**Finding (Q17 to the founder).** From four chains on, the data path decodes every frame
the front acquires. The front searches chain 0 alone (Q12). At −2 dB it acquires 8 frames
of 40, at 0 dB 37, and the link's sensitivity stops there. The combining is worth about
4 dB in the data path at 4 chains, but cannot reach below chain 0's detection.

A search over the link, for example detector A's metric summed over the chains, would move
the limit. That is a PHY architecture decision, a risk point, and the founder's to take.
Q17 in the founder's questions carries the options, with the recommendation first.

## 2026-12-18 · R0-08c · open question 6: detector A searching only inside the TDMA slot's window

**Question.** In the TDMA mode the receiver knows when its slot begins: R0-18's 5 ms frame
and the scheduler's timeline. Searching only inside a window around that time spends the
1 false-event-a-second budget on a fraction of the samples. How far can the threshold drop,
and what does it buy?

**Method** (`rxfront slot`, `reports/rx_front_slot.txt`). The shipped rule keeps its window,
run and rise: L 48, run 8, ρ 2 dB, θ 0.425 at full duty.
- **Phase 1:** 400 M samples of ±8.3 MHz filtered noise. For each D, the lowest θ on a 0.005
  grid at or below 2.5·10⁻⁸·D events a sample: the budget with the margin of 2, spent on one
  sample in D.
- **Phase 2:** `rise`'s 4 000 frames a point, with the same seeds. The window opens 200 to 400
  samples before the STF. Pd is a first event within 80 samples of the STF start. *early* is
  a first event before the STF: in hardware, a search that runs and fails while the packet
  passes.

**Result.** Pd (*early* in brackets where not zero):

| D (window in a 5 ms frame) | θ | AWGN −4 dB | −2 dB | 0 dB | 2 dB | TGn D 6 dB |
|---|---|---|---|---|---|---|
| 1 (always searching; shipped) | 0.425 | 0.023 | 0.230 | 0.820 | 0.997 | 0.976 |
| 10 (500 µs) | 0.370 | 0.055 | 0.383 | 0.914 | 1.000 | 0.983 |
| 100 (50 µs) | 0.300 | 0.115 | 0.521 | 0.949 | 1.000 | 0.988 |
| 250 (20 µs) | 0.265 | 0.147 (0.0003) | 0.558 | 0.955 (0.0003) | 1.000 | 0.989 |
| 1000 (5 µs) | 0.200 | 0.191 (0.0005) | 0.587 (0.0003) | 0.956 (0.0013) | 1.000 | 0.989 |

**Reading.**
- A 20 µs window lowers θ from 0.425 to 0.265.
  - Pd at −2 dB more than doubles, from 0.23 to 0.56.
  - At 0 dB Pd goes from 0.82 to 0.955.
  - That is about 1 to 1.5 dB of acquisition sensitivity.
- Beyond D ≈ 100 the gain flattens. At 0 dB Pd stops near 0.955: detector A's window and
  its run, not the threshold, then limit the plateau. *Early* events appear, but stay
  ≤ 0.13 %.
- It bears on Q17's limit, chain 0's acquisition. Inside the slot, the gain comes for free:
  one threshold value, no new hardware beyond making θ settable.
- The whole-frame θ stays for the Wi-Fi profiles and for the TDMA mode before it has the
  frame's timing (acquisition of the link).

**What it takes.** θ² is a constant in `det_a` today (11840/2¹⁶). A per-mode threshold
makes it a register written by the MAC: the default stays 0.425, and in the slot 0.265. The
MAC also needs a "search enable" that gates the window. That is a change to the front's
interface and to the TDMA profile's acquisition rule: an architecture point for the founder
(Q18). Nothing is changed here; the measurement closes open question 6's "re-measure".

## 2026-12-19 · R0-08c · detector B and the hybrid A ∨ B inside the TDMA slot's window

**Question.** The backlog's "hybrid A + B for TDMA at ≤ 2 dB", and open question 6's other
half: exact-tap B found more frames than A at 0 dB AWGN. The entry of 2026-12-18 measured A
alone inside the slot's window. What do B, and A and B together, add there?

**Method** (`rxfront slotb 400`, on the build server: 24 threads, 408 M noise samples,
4 008 frames a point). It uses `slot`'s budget, duties D, noise, frames and seed rule (by
the thread's index).
- **Four rules.**
  - A as shipped: L 48, run 8, 2 dB rise.
  - B with sign taps (±1 ± j, adders only, as in the model).
  - B with exact taps.
  - A ∨ exact B, the first event of either, each half held to half the budget. The union's
    false-alarm rate is at most the sum.
- **B's settings.** Four STF periods, run 1, no rise check: the matched filter is itself the
  shape check.
- **Thresholds.** Phase 1 sets each rule's θ per D, as in `slot`.
- **Counting.** Phase 2 takes each frame's first event:
  - *Pd*: within 80 samples of the STF start, the window the timing search assumes, as `slot`;
  - *late*: 80 to 160 samples after it, still inside the STF;
  - *early*: before the STF.
- **Check against `slot`.** The A rows reproduce `slot`'s table:
  - θ at every D;
  - Pd 0.023 / 0.225 / 0.820 / 0.9975 / 0.974 at D = 1, against 0.023 / 0.230 / 0.820 /
    0.997 / 0.976.

**Thresholds (θ).**

| D (window in 5 ms) | A | B sign | B exact | A, half budget | B exact, half budget |
|---|---|---|---|---|---|
| 1 | 0.425 | 0.390 | 0.390 | 0.435 | 0.410 |
| 10 (500 µs) | 0.365 | 0.360 | 0.365 | 0.385 | 0.375 |
| 100 (50 µs) | 0.300 | 0.325 | 0.330 | 0.320 | 0.345 |
| 250 (20 µs) | 0.265 | 0.310 | 0.320 | 0.290 | 0.330 |
| 1000 (5 µs) | 0.200 | 0.290 | 0.295 | 0.235 | 0.305 |

**Pd** (late in brackets) at D = 1 and at the 20 µs window (D = 250).

| Rule | D | AWGN −4 dB | −2 dB | 0 dB | 2 dB | TGn D 6 dB | TGn D 9 dB |
|---|---|---|---|---|---|---|---|
| A | 1 | 0.024 (0.019) | 0.225 (0.130) | 0.820 (0.107) | 0.998 | 0.974 | 0.998 |
| B sign | 1 | 0.001 | 0.008 | 0.060 (0.071) | 0.184 (0.126) | 0.181 | 0.271 |
| B exact | 1 | 0.072 (0.107) | 0.351 (0.232) | 0.708 (0.139) | 0.895 (0.081) | 0.682 (0.078) | 0.807 (0.050) |
| A ∨ B exact | 1 | 0.056 (0.075) | 0.371 (0.243) | **0.898** (0.076) | 0.999 | 0.972 | 0.998 |
| A | 250 | 0.138 (0.080) | 0.552 (0.130) | 0.962 (0.021) | 1.000 | 0.987 | 0.999 |
| B sign | 250 | 0.025 | 0.100 (0.126) | 0.279 (0.167) | 0.487 (0.154) | 0.411 | 0.525 |
| B exact | 250 | 0.306 (0.246) | 0.686 (0.178) | 0.918 (0.068) | 0.992 | 0.845 (0.061) | 0.922 (0.033) |
| A ∨ B exact | 250 | **0.328** (0.247) | **0.808** (0.132) | **0.991** (0.008) | 1.000 | 0.988 | 0.999 |

The other duties fall between these two rows. At 5 µs the hybrid reaches 0.46 / 0.88 /
0.995 at −4 / −2 / 0 dB. *Early* stays ≤ 0.07 %.

**Reading.**
- **Sign-tap B is out.** Its taps lose too much: at the 20 µs window it finds 0.28 of the
  frames at 0 dB, where A finds 0.96. That matches the 2.6 dB the taps cost in the G1 entry,
  plus B's loss on the plateau.
- **Exact-tap B on its own** wins at low SNR in AWGN: 0.69 against 0.55 at −2 dB in the
  20 µs window. It loses under multipath (0.85 against 0.99 in TGn D at 6 dB), because a
  matched filter sees only the strongest path's share of the energy. Its first crossing also
  lands late more often: it needs a cleaner period than A's plateau does.
- **The hybrid keeps A's multipath behaviour and adds B's low-SNR gain.** In the 20 µs
  window it reaches 0.81 at −2 dB, against 0.55 for A alone; A alone reaches 0.81 at about
  −1 dB by interpolation. Against the shipped A over the whole frame (0.82 at 0 dB), the
  hybrid in the slot reaches the same Pd about **2 dB lower**: the backlog's "≤ 2 dB" is
  reached, roughly half from the window (the 2026-12-18 entry) and half from B.
- **The hybrid also helps over the whole frame** (D = 1): 0.90 against 0.82 at 0 dB AWGN,
  with TGn D unchanged. That is the Wi-Fi profiles' own case, at the same budget.
- **Late detections.**
  - About 13 % of the hybrid's frames at −2 dB fire 80 to 160 samples into the STF.
  - Counting them, the hybrid finds 0.94 at −2 dB in the 20 µs window.
  - Using them needs the timing search's window (derived from A's plateau, ≈ 96 samples) to
    open wider, or B's event placed by B's own peak. Not measured here.

**What it costs.**
- **Hardware.** Exact-tap B is a 16-tap complex correlator with real coefficients: about 16
  complex multiplies a sample, which the 160 MHz front would share four-way. Plus four-period
  magnitude sums and its own normaliser, beside A.
- **Taps.** A few bits per tap probably keep most of the gain, between sign taps and exact
  ones. That is a G2 sweep.
- **Decision for the founder.** Whether to add B, and in which profiles, is a PHY
  architecture decision (Q22). Nothing is changed in the model or the RTL.

## 2026-12-19 · R0-08c · how many bits detector B's taps need (for Q22)

**Question.** The entry above found exact-tap B worth adding beside A in the slot, and
sign-tap B useless. Where in between does B stop losing? That sets B's cost.

**Method** (`rxfront slotbq 400`, build server, 408 M noise samples, 4 008 frames a point).
- **Taps.** The STF period's I and Q are rounded to b-bit signed integers, with the largest
  component at 2^(b−1) − 1. The metric divides by ‖q‖², so the scale is free.
- **Widths.** b = 2 (values −1, 0, +1), 3, 4, 5, 8 and exact.
- **The hybrid A ∨ B,** as in the entry above:
  - A at that entry's half-budget θ (0.435 at D = 1, 0.290 at D = 250);
  - B's θ set per width at half the budget on `slot`'s noise.
- **Points.** The whole frame (D = 1) and the 20 µs window (D = 250), with that entry's
  frames.
- **Check.** The exact rows reproduce the entry above to the digit: 0.0559 / 0.3710 /
  0.8977 at D = 1, and 0.3276 / 0.8084 / 0.9913 at D = 250.

**The taps.**
- **3 bits** (±3 at most): 1+1j −3 −2j 3 2 3 −2j −3 1+1j −3j −2 3j 2j 3j −2 −3j.
- **2 bits:** the same pattern with −1, 0 and +1, two of the sixteen taps zero.

**Result** (Pd of A ∨ B; the 80-to-160 *late* share is within 0.01 of exact everywhere).

| B's taps | θ_B D 1 / D 250 | D 1: −2 dB | D 1: 0 dB | D 250: −4 dB | D 250: −2 dB | D 250: 0 dB | TGn D 6 dB (D 250) |
|---|---|---|---|---|---|---|---|
| 2 bits (−1, 0, +1) | 0.395 / 0.315 | 0.318 | 0.878 | 0.303 | 0.786 | 0.991 | 0.988 |
| 3 bits | 0.400 / 0.325 | 0.388 | 0.900 | 0.336 | 0.808 | 0.991 | 0.988 |
| 4 bits | 0.405 / 0.330 | 0.387 | 0.903 | 0.330 | 0.811 | 0.992 | 0.988 |
| 5 bits | 0.405 / 0.330 | 0.386 | 0.901 | 0.327 | 0.807 | 0.992 | 0.988 |
| 8 bits | 0.410 / 0.330 | 0.371 | 0.897 | 0.327 | 0.808 | 0.991 | 0.988 |
| exact | 0.410 / 0.330 | 0.371 | 0.898 | 0.328 | 0.808 | 0.991 | 0.988 |

**Reading.**
- **Three bits a component are as good as exact.** The spread between 3, 4, 5, 8 bits and
  exact (±0.02 at −2 dB, D = 1) is the size of the threshold grid's step and of 4 008 frames'
  noise, not a trend.
- **Two bits (−1, 0, +1) lose a little.** −0.07 at −2 dB over the whole frame, −0.02 to −0.03
  in the slot: a fraction of a dB. The gain over A alone stays: 0.786 against 0.552 at −2 dB
  in the slot.
- **Why the sign taps failed.** Rounding to −1, 0, +1 keeps the two near-zero taps at zero;
  the sign rounds them to ±1 at full weight. That error, not the coarseness, is what cost B
  its 2.6 dB.
- **What it costs.**
  - With 3-bit taps (|v| ≤ 3), each tap is a shift and an add: 16 complex taps of at most two
    adders a component, about 64 adders a sample, before the four-period sums and the
    normaliser.
  - With 2-bit taps, adders only: no more than the sign taps that are in the model today.
  - Either way no multipliers. That is the hardware Q22 asks about, smaller than the entry
    above assumed.

**Nothing is changed.** The detector's taps stay as the model has them. Choosing 2 or 3 bits
goes with Q22.

## 2026-12-19 · R0-08c · a threshold that follows the noise: m̄ + k·σ holds the budget behind narrower filters, the mean alone does not

**Question.** The backlog's "adaptive threshold from the noise floor". Detector A's metric
is normalised by power, so the noise's *level* does not move it. Its *colour* does: behind
a channel filter narrower than the ±8.3 MHz the threshold was set on, neighbouring samples
correlate, the idle metric rises, and the events grow (`tailbw`: ×5 at ±7.5 MHz). Can a
threshold computed from the idle metric hold the 1 FA/s budget whatever the filter?

**Method** (`rxfront adapt 400`, build server, 408 M noise samples per filter, 4 008
frames a point).
- **Filters:** the tool's 65-tap low-pass at ±8.3, 7.5, 6.5 and 5 MHz.
- **The rule:** the shipped one, L 48, run 8, 2 dB rise.
- **Phase 1, per filter:**
  - the idle metric's mean m̄ and standard deviation σ over all samples;
  - the lowest θ on a 0.005 grid within 2.5·10⁻⁸ events a sample (1 FA/s with the margin
    of 2).
- **Two adaptive rules,** both reading 0.425 at ±8.3 MHz:
  - the mean shift, θ = 0.425 + (m̄ − m̄₀);
  - θ = m̄ + k·σ, with k = (0.425 − m̄₀)/σ₀ = 3.98.
  - m̄ and σ are taken as known: long averages. The hardware's estimator is not modelled.
- **Phase 2:** the frame and white noise both go through the filter. The SNR is the one
  before the filter, so a narrower filter also removes noise.

**Phase 1.** The rate is in events a sample; the budget with the margin is 2.5·10⁻⁸, 1 FA/s
is 5·10⁻⁸.

| Filter | m̄ | σ | θ needed | rate at 0.425 | mean shift: θ, rate | m̄ + kσ: θ, rate |
|---|---|---|---|---|---|---|
| ±8.3 MHz | 0.1395 | 0.0718 | 0.425 | 2.2·10⁻⁸ | 0.425, 2.2·10⁻⁸ | 0.425, 2.2·10⁻⁸ |
| ±7.5 MHz | 0.1469 | 0.0756 | 0.465 | 9.6·10⁻⁸ (×4) | 0.432, 6.4·10⁻⁸ | 0.447, 3.9·10⁻⁸ |
| ±6.5 MHz | 0.1570 | 0.0805 | 0.495 | 4.1·10⁻⁷ (×16) | 0.443, 1.9·10⁻⁷ | 0.477, 3.7·10⁻⁸ |
| ±5 MHz | 0.1791 | 0.0913 | 0.585 | 6.3·10⁻⁶ (×250) | 0.465, 2.0·10⁻⁶ | 0.542, 1.0·10⁻⁷ |

**Phase 2** (Pd within 80 samples of the STF start):

| Filter | SNR | θ 0.425 | mean shift | m̄ + kσ | the filter's own θ |
|---|---|---|---|---|---|
| ±8.3 MHz | 0 dB | 0.945 | 0.945 | 0.945 | 0.945 |
| ±7.5 MHz | 0 dB | 0.922 | 0.912 | 0.887 | 0.845 |
| ±6.5 MHz | 0 dB | 0.923 | 0.900 | 0.830 | 0.773 |
| ±6.5 MHz | 2 dB | 0.9995 | 0.999 | 0.996 | 0.993 |
| ±5 MHz | 0 dB | 0.817 | 0.729 | 0.468 | 0.309 |
| ±5 MHz | 2 dB | 0.993 | 0.980 | 0.886 | 0.779 |

At 4 dB every rule finds ≥ 0.99 behind every filter.

**Reading.**
- **The mean alone does not follow the tail.** A narrower filter raises the idle metric's
  mean by 0.007 to 0.04. The θ the budget needs rises by 0.04 to 0.16, 4 to 4.5 times as
  much. The mean shift leaves ×2.6 to ×80 the budget.
- **m̄ + k·σ follows it.** One k, set at ±8.3 MHz, keeps the rate within 1 FA/s at ±7.5
  and ±6.5 MHz (×1.5 the budget with the margin, inside the margin). At ±5 MHz it is
  ×4, i.e. 2 FA/s. Its θ stays below each filter's own (0.447 against 0.465, 0.542 against
  0.585): it spends the margin, not Pd.
- **What it costs in Pd** is what the filter costs, not the rule. At 2 dB every rule stays
  ≥ 0.996 down to ±6.5 MHz. Below that the filter itself cuts the STF's outer tones (they
  reach ±8.1 MHz): at ±5 MHz even the threshold held at 0.425 loses Pd.
- **When it matters.**
  - The design's filter is ±8.3 MHz, and today's θ is set for it.
  - Adaptation matters only if the analog filter differs: another RFIC, or a filter set
    narrower for adjacent-channel rejection. Or if the noise is not white: interference,
    open question 4, not measured here.
  - For a known filter, a θ per filter setting, chosen at calibration (this table's "θ
    needed"), does the same with no estimator. That needs only the settable θ of Q18.
- **The hardware it would take.** Online tracking needs running means of m and m² over the
  idle metric, frozen during packets, and a square root or a σ² comparison. A small block,
  but a change to the detector's rule: a PHY architecture point (Q23). Nothing is changed.

## 2026-12-20 · R0-08c · Q18: detector A's threshold a register, and a search enable

The founder decided Q18 on 2026-12-20. Detector A's θ² becomes a register that the MAC
writes, reset to 0.425², and the front gets a search-enable input. The model and gates
G1–G3 come first. Behind this: a TDMA slot searches only inside its window (`rxfront slot`,
2026-12-18), and a θ per analog-filter setting is chosen at calibration (`rxfront adapt`, Q23).
This entry is step 1, `det_a` and the model. Step 2 brings both inputs to the pins of
`rx_front`, `rx_top` and `rx_top_n`; until then `rx_front` ties them to 1 and `THETA_NUM`.

**The register.** θ² = `theta`/2^10, `theta` a 10-bit input (`THETA_BITS`). Its reset value
is 185: 185/2^10 is exactly the 11840/2^16 shipped before, θ 0.425046.
- The steps in θ are 0.002 or finer above θ 0.25 (θ 0.265 is 72).
- `theta` is registered once in stage 3 and applies to every sample from the second clock on.
  It is meant to change between packets, with the search off.
- In stage 4 the right side of the comparison becomes P1·P2's two parts at each of the ten
  bit positions, each gated by its bit: 20 operands of `sumge_alone` in place of the 10 the
  constant's five set bits gave. The comparison's width falls from 4D + 28 to 4D + 22 bits.

**The search enable.** `search_en` comes with each sample and travels with it through stages
1 to 3 and the fifth stage's registers. A sample taken with it low does not count for the
run: the run restarts and no event is made, as for a sample that does not fire. C, P, `fire`,
`rise` and the waiver go on, so the window opens with warm sums.

**Model.**
- `FixedRxConfig::theta_num`/`theta_shift` now default to 185/10.
  `is_valid` requires `theta_num` < 2^`THETA_BITS`.
- `detector_a_trace_search(y, search, …)` is the run counter with the enable;
  `detector_a_trace_waiver` calls it with the enable always set.
- The decisions at the default are unchanged: regenerating every vector changed only the θ²
  line in `det.txt`'s header, plus `det_y.txt`, which has new columns and segments.

**G1** (`g1_rx_rise::a_settable_threshold_and_a_search_window_follow_the_written_out_rule`).
- The reference is the rule written out in the test (direct sums, the metric in floating
  point), now at a θ and with a window as arguments.
- θ² = 72, 93, 126, 185 and 256 /2^10 (θ 0.265 to 0.5), one scene of 16 packets each.
  Windows of 400 samples are searched in 2000.
- Result: 181 events inside the windows, 1177 removed by them, 0 differing.
- Mutants:
  - The model ignoring the enable fails ("event … differs away from the boundary").
  - θ² fixed at 185 in the comparison fails.
  - Restored with `cp` and `touch`, the test passes.

**G3.**
- **`make -C hw det_y`.** The segment's `theta` is on its `reset` line, and `search_en` is a
  column of each sample (garbage while idle). Added segments:
  - the corners at θ registers 72, 0x155, 0x2aa, 1023 and 16, so each bit is set and clear
    somewhere;
  - windows of 30 to 285 samples on and off over the power steps and a waiver scene, at
    185 and at 72. The generator refuses windows that keep fewer than 3 events, or that
    remove fewer than 3.

  Result: 16 segments, 54 000 samples, 2 989 events, 0 mismatches.
- **`make -C hw det_ge`.** `theta` is drawn per case: any 10-bit value, or a corner (0, 1, the
  largest, single bits, 0x155, 0x2aa, 72, 185). The exact equalities are built for each θ
  (θ = 2^t·K, P1 = 2^(10−t)·K). Result: 2 725 361 cases, 296 518 exact equalities, 0 mismatches.

RTL mutants:

| Mutant | `det_y` | `det_ge` |
|---|---|---|
| enable ignored in the run (`(en5 \|\| 1) && f5`) | 1092 | — |
| enable one stage early | 2989 | — |
| enable `en3 \|\| en2` | 536 | — |
| bit 9's lower operand dropped | 0 | 288 837 |
| bit 0's upper operand dropped | 316 | 159 672 |
| upper operand one bit off | 12 152 | 640 423 |
| `theta` replaced by 185 | — (lint: unused input) | 891 660 |

The table counts mismatches; a dash means not run. Every mutant fails a gate. Mutants that
leave a signal unused (the enable removed outright) stop at lint (`-Wall`).
`det_ge` alone catches bit 9's lower operand: the `det_y` segments with bit 9 set keep
P1·P2's lower part small.

**Silicon probe of `det_a` alone** (IHP SG13G2, 160 MHz, typical corner, the S memory in the
probe's wrapper). `front_mem_blocks.sh` with a `det_a` line added (`ONLY=det_a`), 2026-12-20.
The tree before this change is `thm` (main e081ea1's `hw/rtl`); this branch is `thb`.

| Run | Design area | Setup | Worst setup path | Hold |
|---|---|---|---|---|
| `thm_det_a` | 1.169 mm² | +0.55 ns | `p2[8]` → `ppl3[43]` (P1·P2's product) | +0.17 ns |
| `thb_det_a` | 1.216 mm² (+0.047) | +0.34 ns | `th3[8]` → `f5` (θ's bits through the gated sum) | +0.26 ns |

- **Area.** The register and the gated operands cost 0.047 mm², 4 %.
- **Timing.** The block alone loses 0.21 ns but still closes.
- **Why the worst path moved.** It now starts at the θ register: each bit drives the gates of
  two operands of up to 45 bits.
- **What decides it.** The whole receiver closed at +0.22 and +0.10 ns at the typical corner
  (`rq1`, `rq2`, `silicon_probe.md`). Step 2's probe of the whole is the measurement that
  counts.
- **Fixes held in reserve**, none applied:
  - θ's bits copied per operand (they are static);
  - θ times P1 formed a stage earlier.

## 2026-12-20 · R0-08c · Q18 step 2: θ and the search enable at the receiver's pins

Step 1 gave `det_a` the threshold register's input and the search enable. Step 2 carries
both to the pins of `rx_front`, `rx_top` and `rx_top_n`: `theta` (`THETA_BITS`) and
`search_en`, the latter coming with each sample.
- `rx_front` registers `search_en` once, so it passes `dc_block`'s register stage together
  with its sample.
- The test chains (`decide_chain`, `handoff_chain`, `handoff_n_chain`) tie the inputs to 1
  and `THETA_NUM`.

**Model.** `RxFrontFixed::set_search(on)` holds for the samples pushed after it. θ comes from
the front's `FixedRxConfig`.
- Unit test `the_streaming_front_searches_only_inside_its_windows`: at θ² 185 and 72 /2^10,
  the streaming front's events equal `detector_a_trace_search`'s over windows of 170 samples
  off in every 510 (a stream without acquisitions).
- A mutant whose streaming front ignores the enable fails it.

**G3, `make -C hw front`, at the pins.** The segment's `theta` is on its `reset` line, and
`search_en` is a column of each sample (garbage while idle). At W = 12 three segments were
added on a stream of 30 frames:

| Segment | θ² | Windows | Acquisitions |
|---|---|---|---|
| `search_windows` | 185/2^10 | about 1300 samples on, 1300 off | 13 of the 27 acquired with search always on |
| `search_slot_theta` | 72/2^10 | the same | 13 of 27 |
| `theta_high` | 900/2^10 | always on | 23 of the 27 acquired at 185 |

- The generator refuses windows that keep fewer than 3 acquisitions, or that remove fewer
  than 3.
- It refuses a θ that does not lose at least 3 acquisitions; `theta_high` exists because θ 72
  acquires exactly what 185 does, so a `theta` pin tied inside would have passed.

Result: every build gives 0 mismatches (at W = 12: 6 segments, 163 410 samples,
123 acquisitions).

Mutants of `rx_front`'s wiring:
- `search_en` unaligned with its sample (`dc_block`'s stage skipped): 34 mismatches.
- `search_en` tied to 1 inside: 28.
- `theta`'s bits rotated: 18.
- `theta` tied to `THETA_NUM` inside: stopped by lint (unused input).

`rx_top` and `rx_top_n` pass the pins straight to `rx_front`. Their gates (`make -C hw rx_top
rx_top_n`) drive the reset value and the search on: the closed-loop model they replay runs so.

## 2026-12-20 · R0-08c · Q22: detector B in integer arithmetic, 3-bit taps (G0, G1, G2)

The founder decided Q22 on 2026-12-20: add detector B for the TDMA slot's search, with 3-bit
taps. The model and G1/G2 come first, then the RTL and an area probe. Whether Wi-Fi uses it is
decided once the area is known. This entry is the model.

**G0, the block.** `radio_phy::rx_front_fixed::detector_b_trace_fixed(y, search, fx)`.
- **Samples:** detector A's, y at 13 bits narrowed to `det_bits`.
- **Taps:** `DETECTOR_B_TAPS`, the STF period (§17.3.3) with each component rounded to
  `B_TAP_BITS` = 3 bits, the largest at ±3:
  1+1j, −3, −2j, 3, 2, 3, −2j, −3, 1+1j, −3j, −2, 3j, 2j, 3j, −2, −3j. ‖q‖² = 100.
- **Matched filter:** m(n) = Σ_{i<16} conj(q_i)·x(n−15+i), exact, below 2^18 a component.
  Each tap is a shift and an add: no multipliers.
- **Metric:** num(n) = Σ_{p<4} |m(n−16p)|² (below 2^38), with E(n) the energy of the 64
  samples ending at n (at most 2^31, reached only by 64 samples at −4096 on both axes: 32
  bits unsigned in the RTL). It is `rx_front::matched_filter_metric`'s definition.
- **Fire:** 2^10·num ≥ θ_B·‖q‖²·E, exact, on a full window with E > 0.
- **θ_B:** `theta_b_num` at 2^−10, a 10-bit register (`THETA_B_BITS`). The default is 410
  (0.400); the slot's 20 µs window takes 333 (0.325).
- **Run and enable:** the run is 1 (`MATCHED_RUN`). An event needs the search enable, as for
  A (Q18).

**G1** (`tests/g1_rx_detector_b.rs`).
- **The taps against the standard.** The reference is the short period in OpenOFDM's tables,
  run as a black box (`tests/fixtures/preamble_openofdm.txt`, the Annex's 3-decimal values).
  Rounded to 3 bits it gives `DETECTOR_B_TAPS` exactly; no component lies within 0.1 of a
  rounding edge. A unit test derives the same table from the model's STF.
- **The decisions against the float metric.** At θ_B 333 and 410, on scenes of 12 frames
  each at −4 to 2 dB SNR with a CFO, `fire` is the float metric ≥ θ_B at every sample.
  - 519 samples fire and 154 451 on a full window do not.
  - No sample lies within 10⁻⁹ of θ_B.
- **The enable.** Events are `fire` with the enable set, and `fire` itself is unchanged by it.
- **Mutants**, each failing the gate:
  - one tap's sign flipped;
  - the energy window one sample short;
  - the threshold one bit off;
  - three periods summed in place of four.

**G2** (`rxfront slotbfix 400`, build server, 400 M noise samples, 4 000 frames a point).
- **What is compared.** The integer detector on 13-bit samples (rms 15 dB below the ADC's 12-bit
  full scale, 2048) against the float metric with the same taps on the unrounded samples.
- **Thresholds.** θ_B at half the 1 FA/s budget, as in `slotbq`:

  | D | Float θ_B | Integer θ_B |
  |---|---|---|
  | 1 | 0.390 | 0.390 |
  | 250 | 0.325 | 0.325 |

  Events a sample agree within 1 % on the whole grid, for example at 0.325: 2.59·10⁻⁶
  float, 2.60·10⁻⁶ integer; at 0.350, 4.63·10⁻⁷ and 4.60·10⁻⁷.
- **B alone, Pd within 80 samples of the STF's start:**

  | D | Arithmetic | AWGN −4 dB | AWGN −2 dB | AWGN 0 dB | TGn D 6 dB |
  |---|---|---|---|---|---|
  | 1 | float | 0.0668 | 0.3285 | 0.6863 | 0.6747 |
  | 1 | integer | 0.0668 | 0.3280 | 0.6863 | 0.6745 |
  | 250 | float | 0.2670 | 0.6442 | 0.8860 | 0.8300 |
  | 250 | integer | 0.2670 | 0.6445 | 0.8860 | 0.8300 |

- **Result.** The integer detector loses nothing measurable: Pd within 0.0005 everywhere,
  the same thresholds. The comparison is exact in the model (the G1 shows it), so the
  only difference is the samples' rounding to 13 bits. The measurement compares the integer
  ratio with the grid's values (0.325, 0.390), not the register's 333/2^10 (0.3252) and
  410/2^10 (0.4004); both register values lie just above the thresholds measured, on the
  conservative side.
- **About the default θ_B.** At D 1 the budget θ_B is 0.390 here and 0.400 in `slotbq`. That
  gap comes from different noise samples (another thread count, so other seeds), with few
  events at those θ; the default 410 (0.400) is the conservative of the two.

**Next.** The RTL `det_b` (G3 against `detector_b_trace_fixed`), then its area alone and
beside `det_a` (Q22: the Wi-Fi decision waits for the area). The hybrid A ∨ B at the front's
event, and B's θ_B register at the pins, come with the RTL.

## 2026-12-20 · R0-08c · Q22: detector B in RTL (`det_b.sv`, G3)

`hw/rtl/det_b.sv` is `detector_b_trace_fixed` in hardware. The rule, the taps and the widths
are the model's (entry above).
- **Inputs:** a 13-bit sample with `in_valid`, `search_en` with the sample, and `theta_b`
  (`THETA_B_BITS`, a register the MAC writes, reset value `THETA_B_NUM` = 410 at the top).
- **Package:** `THETA_B_BITS`, `THETA_B_NUM`, `B_TAP_ENERGY` (100), `MATCHED_PERIODS` and
  the taps `b_tap_re(k)`/`b_tap_im(k)` come from rvec (`rx_front_rom_pkg.sv`), so the RTL has
  no table of its own.
- **No multipliers in the filter.** Each conj(q_i)·x is a product by a 2-bit constant, so
  shifts and at most one add (exempt under ADR 0011). The sixteen terms of a component are
  two `sum_alone` of eight in stage 1, added in stage 2. The block's only products are the two
  squares of m (19 × 19) and the energy's four (13 × 13).
- **Pipeline:**
  1. tap terms, half-sums, |x(n)|² and |x(n−64)|²;
  2. m and E (E 32 bits unsigned: 2^31 is reached by 64 samples at −4096 on both axes);
  3. the squares of m, and 100·E as a product by a constant;
  4. |m|² into a 48-deep history (flip-flops) and num, the sum of five operands;
  5. 2^10·num ≥ Σ_k θ_k·100·E·2^k in `sumge_alone` (θ_B's bits gate the operands, as for A).
- **Outputs and latency** (counted from the edge that takes the sample): m 1 edge later,
  num and E 3, fire and event 4. The history has no reset; a sample counter saturating at
  64 decides what of it is used.

**G3 (`make -C hw det_b`)**, vectors `hw/vectors/det_b.txt` from rvec, nine segments, each
from reset:
- **θ_B segments:** STF bursts over noise at peaks 400 to 3000 against noise of 400, with a
  frequency offset of 0.004 cycles a sample. θ_B = 333 (the slot's), 410 (default), 0x155,
  0x2aa, 64 and 1023. At 1023 nothing fires: 3-bit taps keep a clean STF's metric below
  1023/1024.
- **`full_scale`:** E reaches 2^31 at 37 samples and |m| 2^17 at 88.
- **`zeros_theta_0`:** 200 zeros first, so 137 full windows with E = 0. At θ_B 0 only the
  E > 0 condition keeps them from firing.
- **`search_windows`:** at 333 the enable is off for 370 samples in every 740, keeping 76
  events of 137.
- **Feed:** idle cycles after every 5th and 13th sample, garbage on the inputs while idle,
  and junk in flight at each reset.
- **Result:** 45 000 samples (4 487 fire, 40 513 do not, 4 426 events), and m, num, E, fire
  and event of every sample equal: **0 mismatches**.

**Mutants of `det_b.sv`**, each failing the gate (mismatches out of the 45 000 samples' five
outputs):

| Mutant | Mismatches |
|---|---|
| tap 5's real part's sign | 89 874 |
| the tap window one sample older | 91 799 |
| conj: QI·w_re added in the imaginary part | 91 309 |
| the second period read at 31 for 32 | 45 300 |
| x(n−64) subtracted from sample 63 | 41 354 |
| ‖q‖² + 1 in 100·E | 41 |
| θ_B's operands shifted one bit up | 1 777 |
| θ_B's bit 9 ignored | 278 |
| the event without the enable | 61 |
| the E > 0 condition dropped | 137 |
| E's top bit dropped in 100·E | 37 |
| m from sample 16 for 15 | 16 |
| the square's top bit dropped | 99 |

The three single-bit mutants at the end bite only through the full-scale, zeros and θ
segments, which were added for them.

**Area** (`ONLY=det_b tools/syn/ihp_sg13g2/front_mem_blocks.sh db1 <src>`, IHP SG13G2,
160 MHz, typical corner, the probe's 20 % port delays and 0.3 ns hold margin; run
`db1_det_b` at this branch's RTL; `front_mem_blocks.sh` now takes `det_a` and `det_b` in
`ONLY`):

| Block alone | Area (final) | Setup | Hold | Worst path |
|---|---|---|---|---|
| `det_b` (`db1`) | 0.588 mm² | +0.86 ns (fmax 185.6 MHz) | +0.23 ns | `in_im` → `an1` (\|x\|²) |
| `det_a` (`thb`, Q18, journal above) | 1.216 mm² | +0.34 ns | +0.26 ns | `th3` → `f5` |

- **Where det_b's area goes.** Synthesis gives 0.540 mm²:
  - 3 859 flip-flops, 0.189 mm² (35 %);
  - the two squares of m (19 × 19), 0.071 mm²;
  - the energy's four products (13 × 13), 0.070 mm²;
  - the compare (`sumge_alone`, 11 operands of 49 bits), 0.040 mm²;
  - the four half-sums of the taps, 0.032 mm².
- **The flip-flops are mostly history:** 64 samples (1 664) and 48 values of |m|² (1 728).
  The ports that exist only for the gate (m, num, E) and their registers add about 100.
- **What sharing with A would save.** Beside det_a, B needs neither its own history of
  samples nor its own E. det_a keeps x(n−1) … x(n−64), and its rise sum S(n) is the energy
  of the 64 samples ending at n, the same as E(n) with the same zero start. Taking both from
  det_a removes about 1 664 flip-flops, the four energy products and E's sum: roughly
  0.16 mm², leaving B at about 0.43 mm² placed, 35 % of A.
- **Not done yet:** that merge (B inside `rx_front`, A ∨ B at the front's event, θ_B at the
  pins) waits for the founder's Wi-Fi decision (Q22), now that the area is known.

## 2026-12-20 · R0-17 · Q17: detector A's metric summed over the chains (model measurement)

**Question** (the founder, 2026-12-20, Q17). Over a link the data path decodes every frame
the front acquires from four chains on (entry of 2026-12-18), and the front searches chain 0
alone (Q12). The founder asked: does detector A's metric summed over the chains help? Measure
it in the model, at one θ for the same false-alarm budget, from −4 to 0 dB. If it gains
≥ 2 dB at 4 chains, an ADR 0013 amendment goes to the founder with its area.

**Rule measured** (`rxfront chains`, float model, no RTL):
- **Metric:** |ΣC|/√(ΣP1·ΣP2), each chain's C, P1, P2 being detector A's 48 lag-16
  products. The chains share one clock (ADR 0009), so every chain's C carries the same CFO
  phase. Each chain's own angle cancels inside x(k)·conj(x(k+16)), so the sum is coherent
  with no phase alignment.
- **Rule:** run 8, and the energy rise measured on the power summed over the chains.
- **Check:** with one chain the metric equals `autocorrelation_metric` (largest difference
  8·10⁻¹⁴).
- **Phase 1:** 420 M samples on 8 chains of independent ±8.3 MHz noise. θ is the lowest on a
  0.005 grid within the shipped budget (1 FA/s with a margin of 2), for each N and each rise
  threshold ρ.
- **Phase 2:** 4 004 frames a point. Each chain has a gain of 1 down to 0.65 over eight (the
  40-scene table's gains; there each chain is at the stated SNR, here the gain lowers the
  weaker chains' SNR by up to 3.7 dB, which understates the gain of more chains), its own
  angle and noise and, under TGn D, its own channel; the delay and CFO
  are shared. The SNR is chain 0's. Pd counts the first event within 80 samples of the STF's
  start.

**First finding: the shipped 2 dB rise caps the summed search.**
- Over several chains the summed rise is steady near its true value, which the weaker
  chains lower. At −2 dB it is about 2.1 dB for chain 0, 1.9 dB summed over 4 and 1.6 dB
  over 8 (calculated from the gains, not measured).
- One chain's rise is noisy and sometimes crosses 2 dB. So at 2 dB the summed search gains
  little and at 8 chains loses: AWGN −2 dB gives 0.23 at N = 1, 0.55 at 2, 0.36 at 4 and
  0.03 at 8.
- ρ was therefore measured at 2 (shipped), 1, 0.5 dB and none, each at its own θ:

| N | ρ 2 dB | ρ 1 dB | ρ 0.5 dB | no rise |
|---|---|---|---|---|
| 1 | 0.425 | 0.500 | 0.520 | 0.545 |
| 2 | 0.205 | 0.350 | 0.390 | 0.400 |
| 4 | (0.050, floor) | 0.220 | 0.260 | 0.285 |
| 8 | (0.050, floor) | 0.105 | 0.185 | 0.215 |

At N = 1 the 420 M samples give back the shipped θ (0.425 at 2 dB).

**Pd, AWGN** (rows: N and ρ; columns: chain 0's SNR):

| N, ρ | −6 dB | −4 dB | −2 dB | 0 dB | 2 dB |
|---|---|---|---|---|---|
| 1, 2 dB (shipped) | 0.001 | 0.018 | 0.231 | 0.823 | 0.999 |
| 2, 1 dB | 0.007 | 0.120 | 0.673 | 0.991 | 1.000 |
| 4, 1 dB | 0.075 | 0.653 | 0.996 | 1.000 | 1.000 |
| 4, 0.5 dB | 0.045 | 0.487 | 0.978 | 1.000 | 1.000 |
| 8, 0.5 dB | 0.132 | 0.824 | 1.000 | 1.000 | 1.000 |
| 8, 1 dB | 0.084 | 0.613 | 0.996 | 1.000 | 1.000 |

**Pd, TGn D, a channel a chain:**

| N, ρ | −6 dB | −4 dB | −2 dB | 0 dB | 2 dB |
|---|---|---|---|---|---|
| 1, 2 dB (shipped) | 0.028 | 0.114 | 0.305 | 0.543 | 0.783 |
| 2, 1 dB | 0.050 | 0.224 | 0.538 | 0.834 | 0.965 |
| 4, 1 dB | 0.153 | 0.557 | 0.905 | 0.993 | 1.000 |
| 8, 0.5 dB | 0.200 | 0.706 | 0.981 | 0.999 | 1.000 |

For one chain the shipped 2 dB stays the best ρ: lower rises cost Pd there. The full table,
with every ρ at every N, is `rxfront chains 400` on the build server (output in the PR).

**Gain at Pd 0.9** (SNR interpolated linearly between the 2 dB points):

| | N = 1 (shipped) | N = 2, ρ 1 dB | N = 4, ρ 1 dB | N = 8, ρ 0.5 dB |
|---|---|---|---|---|
| AWGN | +0.9 dB | −0.6 dB (1.4 dB) | −2.6 dB (**3.4 dB**) | −3.1 dB (4.0 dB) |
| TGn D | above +2 dB (0.78 there) | ≈ +1.0 dB (≥ 1 dB) | ≈ −2.0 dB (**≥ 4 dB**) | −2.6 dB (≥ 4.6 dB) |

The gains pick, for each N, the best of four ρ on the same 4 004 frames they report, and
interpolate linearly over a 2 dB grid: good to roughly ±0.3 dB, well inside the margin
over 2 dB.

**Result.** At 4 chains the summed search gains 3.4 dB in AWGN and at least 4 dB under
TGn D. That passes the founder's 2 dB threshold, and the rise threshold must go down with
N (1 dB at 2 and 4 chains, 0.5 dB at 8). By the founder's rule this is an ADR 0013 amendment
for the founder, with the area (Q26 in the founder's questions).

**Area, estimated from `det_a` alone** (`thb`, synthesis 1.19 mm²):
- **Per extra chain:** stages 1 and 2 of `det_a`. That is the sixteen 13 × 13 products
  (0.280 mm²), their pair sums and running sums (about 0.06 mm²) and the 64-sample history
  (1 664 flip-flops, about 0.08 mm²). About 0.42 mm² synthesised, roughly 0.45 mm² placed, a
  chain. ΣC, ΣP1 and ΣP2 then take a small adder tree, and the shared stage widens by 2 to
  3 bits at 4 to 8 chains (the squares, P1·P2 and the compare), not counted here.
- **Shared, once:** the squares, P1·P2, the compare, the rise memory (on the summed S) and
  the run counter.
- **Totals:** about +1.4 mm² at 4 chains and +3.2 mm² at 8. Against the slice per chain of
  about 1.0 mm² placed (2026-12-16), that is roughly 45 % more a chain.
- **Not measured:** an RTL probe. Neither is whether the hand-off slices' sample histories
  could be shared.

**Caveats.**
- The rise check guards against the AGC's gain steps and the tail of a strong packet
  (`riseagc`, 2026-12-14). Its lower ρ over the summed power has not been run through the
  AGC; that run comes before any RTL.
- Only detection is measured, not the acquisition after it. Chain 0 still places the window
  (Q12); the closed loop over a link with a summed search was not run.

## 2026-12-21 · R0-08c · Q25 step 1: detector B inside the front's model

**Decision** (the founder, 2026-12-21, Q25, as recommended): one detector B in `rx_front`,
beside A, in both profiles. The front's event is A's or B's, whichever comes first. B has its
own θ_B register and search enable, so the MAC can turn it off per profile.

**The model.** `RxFrontFixed` now carries B one sample at a time (`DetBFixed`: the same
rule and arithmetic as `detector_b_trace_fixed`, on the samples narrowed to D bits, as A
takes them).
- The front's event is A's event (its threshold, run and rise, as before) or B's
  (`theta_b_num`, run 1).
- **Neither resets the other.** A's run, rise and waiver are A's own: B's event opens the LTF
  search and the provisional latch, but not A's rise waiver, which in the RTL is inside
  `det_a` and set by its own events. An acquisition clears A as before; B has nothing to
  clear (`det_b.sv` has no `clear`).
- **The enables.** `set_search` (A's, Q18) and the new `set_search_b` (B's, the RTL's
  `search_b_en` to come).
- **B is off from `new` for now.** Until `rx_front.sv` has B, the vectors and every gate
  after the front stay as they were. Step 2 puts B into the RTL and turns it on, with the
  vectors regenerated.

**G1** (`cargo test -p radio-phy --release --test g1_rx_front_b`, 4 tests, on main e4010ad plus
this change). The reference is each detector alone, as its own gates hold it: A by
`detector_a_trace_search` (`g1_rx_rise`), B by `detector_b_trace_fixed`
(`g1_rx_detector_b`). Both run on the DC-blocked samples the front took, in
`g1_rx_detector_b`'s scenes at −4 to 2 dB.
- **A off:** the front's events are B's, over whole scenes of 8 packets, at θ_B 333 and 410.
- **B off:** the front's events are A's, up to the first acquisition. An acquisition clears
  A's run and waiver inside the front, which A alone does not model.
- **Both on:** the events are the union, up to the first acquisition. 305 events: 80 of them
  A's alone and 225 B's alone.
- **Default:** with the enables as `new` sets them, the events are A's alone, and differ
  from the union's.

**Mutants**, each fails:
- B's event left out of the front's event;
- B's event opening A's waiver as well;
- B's enable ignored;
- B on from `new`.

**Next (step 2).**
- `det_b` inside `rx_front.sv`. Its event comes 4 edges after the sample against A's 5,
  so it is delayed by one. `theta_b` and `search_b_en` go to the pins of `rx_front`,
  `rx_top` and `rx_top_n`.
- B on from `new` in the model, the vectors regenerated, G3.
- The sharing of A's history and energy sum is an area step after that, with the same
  outputs.
- **At the reset values the union's false-alarm rate is about 1.5 a second:** A at 0.425 is
  the whole 1 FA/s budget and B at 410 about half of it. The pair measured at one budget is A
  0.435 with B 0.410 (`rxfront slotb`). Both are registers the MAC writes; the calibration
  table (Q23) sets them.

## 2026-12-21 · R0-08c · Q25 step 2: detector B in `rx_front.sv` (G1, G3)

**Change.** `det_b` sits in `rx_front.sv` beside `det_a`, on the same DC-blocked samples.
`theta_b` and `search_b_en` are pins of `rx_front`, `rx_top`, `rx_top_n` and the probe's
`rx_all.sv`. In the model, B is on from `new`. rvec keeps the A-only scenes A-only
(`set_search_b(false)`: latch, search) and gives the front's gate its own B segments.

**Found on the way: the front's events need a gap.** The plan in step 1 was to delay B's event
by one edge. That was wrong: `det_a` and `det_b` both register `out_valid` from their own
stage 4, so B's event already lands on A's `d_valid`. Without the delay, the front's G3 met
`cordic_iter: an input while busy`. A's event a few samples after B's started the latch's
CORDIC again before it had finished. A alone never does this, since its run is 8. So the
front takes no event sooner than `EVENT_GAP` = 8 samples after its last one:
- **model:** `rx_front_fixed::EVENT_GAP`, a saturating counter in `step_sample`;
- **RTL:** `since` in `rx_front.sv`; the constant comes from `rx_front_rom_pkg` (rvec);
- the first event of a frame is never dropped.

**G1** (`cargo test -p radio-phy --release --test g1_rx_front_b`, 4 tests). The references
are the same as step 1, each detector alone, now with the gap applied to the list:
- **B alone:** its events are already 16 apart; its four-period sum peaks once a period.
  The gap drops none, and the test asserts that.
- **A alone:** the gap drops none of its events (asserted).
- **Both on:** the union minus the events within the gap. 262 events before the first
  acquisitions: 80 A's alone, 225 B's alone, and 43 of the union inside the gap (asserted > 5).
- **Default:** both on from `new`.

**G3** (`make -C hw vectors`, then the gates, on b962fa3 plus this change):

| Gate | Mismatches | Coverage |
|---|---|---|
| `front` | 0 | every (D, W, R) build; 9 segments, 248 010 samples, 164 acquisitions, 36 resets in flight. New segments: B alone (`b_windows`, `b_slot_theta`) and B's threshold above A's (`theta_b_high`). |
| `decide` | 0 | 19 segments, 20 acquisitions. Its bench probes the front's event (`f_event`), no longer A's alone. |
| `rx_top` | 0 | 21 runs, 2 498 events |
| `rx_top_n` | 0 | 4 and 8 chains |
| `handoff`, `handoff_n`, `latch`, `search`, `ltf_corr`, `nco`, `det_b`, `decide_t1` | 0 | |

`make -C hw lint` is clean.

**Mutants** of `rx_front.sv`, each fails the front's G3:

| Mutant | Result |
|---|---|
| B's event left out | 5 mismatches |
| `search_b_en` or'ed with `search_en` | 17 mismatches |
| `theta_b` halved | 37 mismatches |
| the gap set to 1 | `cordic_iter` assertion |

**G2.** `g2_rx_front::fixed_detector_follows_the_float_one_at_onsets_and_high_snr` compares
A's fixed point with its float model. With B on, it fell to the same detection in 0 of 200
frames at 40 dB: B detects first in clean frames, and that is the front's choice, not A's
precision. The test now builds its front with B off and passes as before (23 tests).
`acquire_fixed` and the report tools (`rxfront`, `rxper`, `rxagc`) keep both detectors, as
Q25 has it; their earlier reports were A's alone.

Two first tries tied a pin to a constant. Lint caught those as unused pins, so I replaced
them with the two mutants above that keep the pins in use.

**Next.** Share A's history and energy sum with B (area, same outputs), then measure the
front's area with B in the probe. The thresholds' calibration stays with Q23.

## 2026-12-22 · R0-08c · Q25 step 3: detector B on A's history and energy sum (G3)

**Change.** `det_b` no longer has a history of samples or an energy sum of its own. `det_a`
gives it both:
- **Samples:** `w_re`/`w_im[k]` = x(n−k) for k < 16, combinational with the sample at the input.
  The matched filter needs no more than these.
- **Energy:** `s_sum` = S(n), the rise's power of the last 64 samples. It is the same number as
  B's E(n), with the same zero start, registered at the same edge as B's own was. No latency
  changes.

Removed from `det_b`: 1 664 flip-flops of history, the energy's four 13 × 13 products and its
sums. The model is unchanged.

**One contract is narrower.** S(n) has 2D + 5 = 31 bits. It would wrap only on 64 samples of
−4096 in both components (2^31), which `dc_block` never gives (`det_a.sv`'s header). `det_b`'s
own E had 32 bits and its vectors went there. The generator now clips at ±4095, so `full_scale`
reaches the largest value the front can give, 64·2·4095², on 37 samples.

**G3** (this branch on 415948b; `make -C hw <gate>`):

| Gate | Mismatches | Coverage |
|---|---|---|
| `det_b` | 0 | now `tb/det_b_chain.sv`, B on `det_a`'s outputs as `rx_front` wires them: 9 segments, 45 000 samples, 4 487 fire, 4 426 events |
| `front` | 0 | 9 segments, 248 010 samples, 164 acquisitions |
| `det`, `det_y`, `det_ge`, `latch`, `search`, `decide`, `decide_t1`, `handoff`, `handoff_n`, `rx_top`, `rx_top_n` | 0 | |

`make -C hw lint` is clean. The front's vectors did not change; only `det_b.txt` did.

**Mutants**, each failing `det_b`:

| Mutant | Mismatches |
|---|---|
| `det_a`'s window one sample older, real part, k ≥ 1 | 91 799 |
| the taps on the window in reverse, real part | 92 394 |
| the counter stops one short of a full window | 48 746 |
| a full window one sample early | 8 |
| S's top bit dropped in 100·E | 176 |
| the E > 0 condition dropped | 137 |

A seventh, E > 0 taken from S's bits 9 and up, passed: no full window in the vectors has
0 < E < 512, so the gate does not tell it from the original.

**Scripts.** `det_b.sv` was missing from the source lists of `rx_all.sh` and of
`front_mem_blocks.sh`'s `rx_front` since step 2; both have it now. No whole run on step 2's
RTL had been started.

**Area** (`ONLY=det_b tools/syn/ihp_sg13g2/front_mem_blocks.sh db2 <src>`, the recipe of `db1`;
synthesis):

| `det_b` alone | Area | Flip-flops |
|---|---|---|
| `db1`, own history and energy | 0.540 mm² | 3 859 |
| `db2`, on `det_a`'s | 0.337 mm² (−38 %) | 2 107 |

That is 0.203 mm² less; the estimate in the `db1` entry was about 0.16. What is left is mostly
the |m|² history (1 728 flip-flops), the two squares of m and the compare. `db2` was routing
when this was written; its setup slack was +0.43 ns after global routing. The front as a whole
with B is not measured yet: `det_a`'s window now drives B's taps as well, so its timing is a
question for that run.

**Next.** `rx_front` whole with B, area and timing. The thresholds' calibration stays with Q23.

## 2026-12-22 · R0-08c · Q23: the threshold registers per analog-filter setting, and Q25's final area for `det_b`

**Question.** The founder decided on 2026-12-20 (Q23) that the thresholds come from a table, one
entry per analog-filter setting, written at calibration. The entry of 2026-12-19 has the numbers
for detector A alone. Since Q25 the front's event is A ∨ B, and B had none.

**Method** (`rxfront calib 2000`, 2 000 M noise samples per filter, 4 000 frames a point, the
same frames and noise for every filter in the Pd part; seeds per block, so the result does not depend on the
thread count).
- **Filters:** the tool's 65-tap low-pass at ±8.3, 7.5, 6.5 and 5 MHz, as before.
- **Budget:** 1 FA/s with a margin of 2, spent on one sample in D. Each detector gets half, since
  the union's rate is at most the sum.
- **Values:** in the registers' own units, θ² = `theta`/2^10 (searched in steps of 5) and
  θ_B = `theta_b`/2^10. B has its 3-bit taps. Both metrics are the float ones.

**The table.** D 1 is a search that is always on, D 250 a slot's 20 µs in 5 ms. "At reset" is the
rate of the reset values 185 and 410, always on, both detectors summed, against 1 FA/s.

| Filter | `theta`, D 1 | `theta_b`, D 1 | `theta`, D 250 | `theta_b`, D 250 | At reset |
|---|---|---|---|---|---|
| ±8.3 MHz | 205 | 407 | 90 | 331 | ×0.7 |
| ±7.5 MHz | 230 | 410 | 110 | 330 | ×2.1 |
| ±6.5 MHz | 270 | 390 | 140 | 316 | ×9.2 |
| ±5 MHz | 370 | 386 | 210 | 318 | ×122 |

The D 1 values rest on 18 to 24 events each, so on a rate known to
no better than about ±22 % (B counts every sample over its threshold, and neighbouring samples
are not independent). The D 250 ones rest on about 5 000.

**Pd of A ∨ B** (first event within 80 samples of the STF's start):

| Filter | SNR | At reset | Table, D 1 | Table, D 250 |
|---|---|---|---|---|
| ±8.3 MHz | −2 dB | 0.669 | 0.638 | 0.929 |
| ±8.3 MHz | 0 dB | 0.979 | 0.971 | 0.998 |
| ±7.5 MHz | −2 dB | 0.601 | 0.521 | 0.898 |
| ±7.5 MHz | 0 dB | 0.967 | 0.932 | 0.998 |
| ±6.5 MHz | −2 dB | 0.552 | 0.402 | 0.848 |
| ±6.5 MHz | 0 dB | 0.956 | 0.873 | 0.994 |
| ±6.5 MHz | 2 dB | 1.000 | 0.996 | 0.999 |
| ±5 MHz | −2 dB | 0.371 | 0.048 | 0.426 |
| ±5 MHz | 0 dB | 0.837 | 0.335 | 0.882 |
| ±5 MHz | 2 dB | 0.992 | 0.822 | 0.994 |

At 4 dB every entry finds at least 0.993.

**Reading.**
- **Only A needs the table.** B's threshold hardly moves with the filter, and never upward by more
  than 3 codes: its reset value 410 and the slot's 333 hold the budget behind all four filters.
  A's grows from 205 to 370.
- **The design's own filter needs nothing.** At ±8.3 MHz the reset pair gives 0.7 FA/s: inside
  1 FA/s, but not inside the margin of 2. The entry that keeps the margin costs 0.03 of Pd at
  −2 dB and 0.008 at 0 dB.
- **In a slot the narrow filters cost little at 0 dB, not below.** Down to ±6.5 MHz the D 250
  entries find at least 0.99 at 0 dB. At −2 dB Pd falls from 0.93 to 0.90 (±7.5 MHz), 0.85
  (±6.5) and 0.43 (±5).
- **Always on behind ±5 MHz, holding the budget is expensive:** Pd at 0 dB falls from 0.84 to
  0.33. The entry of 2026-12-19 found the same for A alone with the whole budget (0.31), so the
  filter and the budget cost it, not the union. Another split of the budget was not measured.

**Nothing in the RTL or the model changes.** The reset values stay. The table is for whoever
writes the registers (the MAC's driver, R3), and it assumes white noise ahead of the filter: a real
RFIC's filter is not this 65-tap one, so its entries come from this method on its own response.

**Q25, `db2_det_b` final** (`ONLY=det_b front_mem_blocks.sh db2` on #237's RTL, build server,
`6_report.json` of `asic-db2_det_b`; typical corner; the entry above had synthesis only):

| `det_b` alone | Placed area | Setup | Hold | DRC |
|---|---|---|---|---|
| `db1`, own history and energy | 0.588 mm² | +0.86 ns | +0.23 ns | |
| `db2`, on `det_a`'s | 0.366 mm² (−38 %) | +0.86 ns | +0.29 ns | 0 |

## 2026-12-22 · R0-08c · Q25: the front as a whole with detector B meets 160 MHz setup and hold, with 17 slew and load violations left

`fb3_rx_front`: `rx_front` of 7d03dd9 (#237), IHP SG13G2, 160 MHz, typical corner, through the
flow on the build server (`6_report.json`, `5_2_route.json` of the kept copy
`asic-fb3_rx_front-keep`). `fr2` is the last front run without B (d1cd56f):

| | `fr2`, without B | `fb3`, with B |
|---|---|---|
| Setup | +0.34 ns | **+0.21 ns**, 0 failing endpoints |
| Hold | +0.15 ns | **+0.16 ns**, 0 failing endpoints |
| Routing and antenna violations | 0 | 0 |
| Pins over the slew limit (worst) | 0 | **8** (21 % over: 0.58 for 0.48 ns) |
| Pins over the load limit (worst) | 0 | **9** (12 % over) |
| Pins over the fanout limit | 40 | 191 |
| Cells and SRAMs | 4.876 mm² | 5.541 mm² |
| Flip-flops | 23 092 | 25 184 |
| Clock buffers (count, area) | 3 799, 0.172 mm² | 9 541, 0.433 mm² |
| Power (default activity) | 0.545 W | 0.838 W |

- **The open question of the `db1`/`db2` entry is answered:** `det_a`'s window drives B's taps as
  well, and its paths still have +0.42 ns or more. The worst path is in the latch's memory
  (`u_latch.wa` → `u_cline.u_b.rdata`).
- **Not clean yet:** 8 pins are over the slew limit and 9 over the load limit, where `fr2` had none.
  The 8 slew pins are inputs of 512-word SRAMs: seven data pins of `det_a`'s history, one address
  pin of `rx_decide`'s. They have to go before this front could be a macro.
- **The differences are not B's price alone.** Other RTL changed between the two commits
  (`det_a`, `dc_block`, `rx_latch`), and the clock tree is another one. `det_b` alone is 0.366 mm².
- **0.26 mm² of the 0.665 is clock buffers.** Clock tree synthesis got no further in the H-tree on
  `fb1` (default options, stopped after about 68 min) and `fb2` (macro clusters of 2 within 500 µm,
  about 6 min); `fb3` is `fb1`'s placement continued with
  `-clustering_exponent 2` added to `fb2`'s options, and its H-tree is deeper than `fr2`'s. In a
  repeat of that step alone, one more level of register clustering (`-sink_clustering_levels 1`)
  took the tree from 8 593 buffers to 5 459 and the estimated power from 0.833 to 0.728 W. That is
  not carried through routing yet.
- **IR drop** (VDD, static, typical): the flow prints 21.9 %, with the platform's wrong wire and via
  resistances; with the LEF's values it is **3.4 %**.

**Corners** (`corner.sh fb3|fr2 <corner> rx_front`, which now takes the top as a third argument; the
cells change corner, the wires do not; the SRAMs' fast Liberty is their −55 °C one). `typ` gives the
flow's figures back:

| Setup / hold, ns | typ 1.20 V 25 °C | slow 1.08 V 125 °C | fast 1.32 V −40 °C |
|---|---|---|---|
| `fr2`, without B | +0.34 / +0.15 | −3.10 / +0.15 | +2.07 / +0.11 |
| `fb3`, with B | +0.21 / +0.16 | **−3.36** / +0.15 | +2.18 / **+0.12** |

Hold is met in all three. The slow corner asks for a cycle of about 9.6 ns, inside the 9.4 to 9.8 ns
that nine wholes gave (`silicon_probe.md`): the front does not close 160 MHz there, as
the whole does not.

Not shown: the front with the smaller tree through routing; a second placement (one seed here, and
the front has moved 0.5 ns between seeds before); main's `cordic_iter` (#240), newer than this run.

## 2026-12-22 · R0-08d · The frame's age as one register of the hand-off: no logic before the output

In two wholes with macros, `mk4` and `mk5` (build server, reports `paths_4_cts.out` of
`asic-mk4_rx_all` and `asic-mk5_rx_all`, still in the flow), the worst path after the clock tree is `u_ho.u_n.end_stamp` → `rx_age`: −2.02 and −1.96 ns, a 16-bit subtraction and the wire
to the pins. About 2.4 ns of the shortfall is the probe's own constraint (it assumes a clock arriving
after 2.0 ns; it arrives after 3.8 to 4.8), but an output bus behind a subtraction is a cost to
whatever reads it as well.

**The change.** `rx_handoff_n` kept `adc_count` and `end_stamp`, and `rx_data_n` subtracted them. Now
the hand-off keeps the difference, `age`: a sample adds 1; a verdict loads
`in_valid + 1 + (wr_off or age0) − sig_hend`. `rx_age` is that register. 16 flip-flops and the
subtraction less, in both the one-chain and the N-chain modules. No model, vector or cycle changes.

**Checks** (working tree on 8040c44):
- **Equality for any input**, `tools/syn/ihp_sg13g2/age_eq.sh <old> <new>` (Yosys SAT, on the build
  server): the old file's counter and stamp load are put as text into the new module, beside its own
  signals. From any state where `age = adc_count − end_stamp`, it holds a clock later, for every
  input. "Proved" for this change; refused for five wrong versions (below: 1, 3, 4, 8, and a load
  that ignores a declaration in its own cycle).
- **G3**, vectors unchanged, 0 mismatches each: `handoff` (six runs), `handoff_n` (2, 4, 8 chains),
  `rx_data`, `rx_data_n`, `rx_top`, `rx_top_n`; `handoff_forced`: 0 of 240 cases differ. `tb_handoff`
  now compares `age` in every cycle, before the first stamp too.
- **Mutants**, in `make handoff` (7 in `make rx_data`): (1) the load without `in_valid`: 117 654
  mismatches; (2) without the 1: 4 979 017; (3) with the previous verdict's length: 2 061 889;
  (4) on a failed verdict: 297 078; (5) the count stopped: 8 998 397; (6) the increment over the
  load: 117 654; (7) `rx_age` one more: 62; (8) `wr_off` for `age0`, a verdict in the very cycle of
  a new declaration: **0, in `handoff` and `handoff_forced`** (the others were not tried). Those
  vectors do not have that cycle; the proof refuses it.

Not shown: the timing in a placed whole.

## 2026-12-22 · R0-08d · Power from the front's own switching: 0.61 W listening, 0.53 of it the clock
The front is the block that never sleeps. `fb3` (routed, with detector B) was simulated as a netlist
with its own cell and wire delays, its four SRAMs included, and OpenSTA was given the toggles
(`switching/power.sh`, the method of `viterbi.md`, 2026-12-22; the script now takes SRAMs and checks
the outputs against their expected values cycle by cycle). Typical corner, extracted wires, 160 MHz,
a sample every 8 clocks.

| W | Flip-flops | Logic | Clock tree | Total |
|---|---|---|---|---|
| The flow's default activity | 0.232 | 0.297 | 0.302 | **0.838** (SRAMs 0.007) |
| Two packets and the noise around them | 0.242 | 0.066 | 0.302 | **0.609** |
| Noise of 100 LSB a rail | 0.240 | 0.065 | 0.302 | **0.607** |
| Clock running, no samples | 0.225 | 0.000 | 0.302 | **0.527** |

- **The clock is 0.527 of the 0.609 W, 87 %:** the tree, and the clock pins of 25 184 flip-flops. The
  logic, a third in the flow's estimate, is a tenth. Noise of 100 LSB a rail costs as much as the
  packets, whose 1 700 samples are 7 to 83 LSB rms a rail.
- **Most of that clock moves nothing.** 20 076 of the flip-flops (80 %) have an enable, built as a
  multiplexer that writes the old value back, and on average one flip-flop in twenty changes in a
  cycle. Clock gating is the lever for the front, before any work on its logic. What it saves is not
  measured here: the gating cells and the tree above them stay.
- **The SRAMs are 5 mW, not the 0.8 OpenSTA reports from this activity:** it multiplies the
  probabilities of enable pins that are one signal. From the access rates with packets (0.12 writes
  a clock each, 0.04 to 0.12 reads; in noise the two history SRAMs are not read, 4.6 mW) and the
  Liberty energies (42 and 36 pJ). The totals above have OpenSTA's figure.

How far to trust it:

- The netlist gives both acquisitions of the golden vectors' first 1 700 samples (`long_stream`) bit
  for bit in their cycles, and no other in any mode: `acq_valid` in every cycle, the data in the two
  that have it, 0 wrong. With 20 gates inverted, two address lines of a history SRAM swapped or one
  of its write-mask bits low, the simulation is refused.
- Two mistakes on the way, both mine and both in the test: inputs applied 3.5 ns after the edge,
  where the constraint says 1.25, made the DC block's first flip-flops miss them and the netlist
  found no packet (the same netlist in Verilator without delays did); and cell names with a `/`
  were not accepted by OpenSTA.
- A glitch counts as a full swing; one netlist, typical corner. `fb3` has the larger clock tree of the
  two tried (8 593 buffers).

Command, on the build server: `MACROS=<the SRAMs' views> switching/power.sh <fb3's results> rx_front
switching/front_stim.py packets noise off`.

## 2026-12-22 · R0-08d · Clock gates and a smaller clock tree in the front

**Result:** `fg1_rx_front`, the front with clock gates, routed: setup +0.22 ns, hold +0.03, 0 routing
violations. With packets it takes 0.211 W where `fb3` takes 0.609: about 0.26 W of the difference is the
clock gates, 0.13 the smaller clock tree. Its hold is short of margin and fails at the slow corner (below).

**A trial in the timing probe, not the chip's way to gate its clock.** ADR 0004 allows clock gating in the
RTL only through a wrapper in `hw/rtl/lib/`; it does not speak of gates the synthesis inserts. `hw/rtl/` is
untouched here. Which way the chip takes is the founder's decision (Q33).

**What changed.** Nothing in the RTL. The entry above found four fifths of the flip-flops behind an
enable built as a multiplexer. Yosys (`clockgate`) now gives every group of at least 8 flip-flops with
one enable the library's clock gate, `sg13g2_lgcp_1`, before the flip-flops are mapped
(`clock_gate/synth.sh`): 217 gates, about 17 000 multiplexers fewer, and the synthesised area goes
from 5.92 to 5.18 mm² (−12.5 %).

**The gated netlist against the golden model** (`clock_gate/g3.sh front`, no delays): the front's own G3 gate.

| Clocks a sample | Samples | Acquisitions | Resets in flight | Mismatches |
|---|---|---|---|---|
| 8 | 248 010 | 164 | 36 | 0 |
| 11 | 248 010 | 164 | 36 | 0 |
| 16 | 248 010 | 164 | 36 | 0 |

With all the clock gates held open the same test is refused (9 mismatches): it sees some of them, which does not show that
it sees each of the 217.

**Power** from recorded activity (`switching/power.sh`, typical corner, 160 MHz, 0 wrong outputs):

| W | Clock tree options | Packets | Noise | No samples | Wires |
|---|---|---|---|---|---|
| `fb3` | without `-sink_clustering_levels 1` | 0.609 | 0.607 | 0.527 | routed |
| `fb7` | with it | 0.475 | 0.472 | 0.393 | routed |
| `fg1`, clock gates | with it | **0.211** | **0.208** | **0.121** | routed |
| `fg1`, earlier | with it | 0.213 | 0.210 | 0.122 | estimated, after the clock tree |

- With packets the smaller tree accounts for 0.134 W of the saving (tree 0.302 → 0.168 W) and the clock gates
  for about 0.26: flip-flops 0.242 → 0.078, tree 0.168 → 0.073.
- `fg1`'s figure on the flow's default activity is 0.548 W, 2.6 times the recorded one.
- The runs also differ in slew and load margins and in SRAM places, and `fb7` is not a clean run (below), so
  the split is not exact.

**Two runs that are not usable: `fb6` and `fb7`** (no clock gates, the smaller tree, 20 % slew and load
margin, seeds 1 and 2). Final, typical corner unless named:

| Run | Setup | Hold | Hold, fast corner | Routing violations | Over the slew / load limit |
|---|---|---|---|---|---|
| `fb3` | +0.21 | +0.16 | +0.12 | 0 | 8 / 9 pins |
| `fb6` | +0.14 | **−0.29** | −0.55 | **12** | 20 / 0 pins |
| `fb7` | +0.45 | **−0.24** | −0.36 | **10** | 24 / 3 pins |

- `fb6`'s worst hold path ends at an address pin of a detector SRAM: the library asks for 1.27 ns of
  hold there, and the SRAM's clock came 0.27 ns after the flip-flop's.
- `fb6`'s routing violations are on Metal4 at the pin edge of `u_decide`'s history SRAM. In both runs
  the flow's macro placer put that SRAM and a detector SRAM pins to pins, 80 µm apart; in `fb3` and
  `fg1` it did not. That is the likely cause of the violations, not shown by a run that changes only it.
- The 20 % margin did not cure the slew violations.

**`fg1`, final** (seed 1, 20 % slew and load margin, SRAMs where the flow's placer put them: a row on the bottom
edge, pins to the logic):

| | Setup, typical | Hold, typical | Hold, fast | Setup / hold, slow | Routing violations | Slew / load / fanout | Clock buffers | Area |
|---|---|---|---|---|---|---|---|---|
| `fb3` | +0.21 | +0.16 | +0.12 | −3.36 / +0.15 | 0 | 8 / 9 / 191 | 9 541 | 5.54 mm² |
| `fb7` | +0.45 | −0.24 | −0.36 | −2.97 / −0.06 | 10 | 24 / 3 / 51 | 4 717 | 5.31 mm² |
| **`fg1`** | **+0.22** | **+0.03** | **+0.04** | −3.42 / **−0.06** | 0 | 0 / 2 / 64 | 6 287 | 5.15 mm² |

- IR drop 3.3 % of VDD (`ir_drop.sh`).
- **Hold is the weak point:** the worst path at all three corners is `u_latch.l_re[27]` → `u_cordic.ar[27]`, a wire between
  two flip-flops. At the slow corner the second one's clock comes 0.36 ns later (3.36 against 3.00 ns).
  The flow repairs hold after the clock tree to a margin of 0.3 ns on estimated wires; that was not
  enough here. A larger margin or a repair on the routed wires is the next thing to try.
- `fg2`, the same netlist without the 20 % margins and with the SRAMs fixed in those places
  (`clock_gate/front_macros.tcl`), is still in detailed routing (−0.04 ns after global route, `fg1` −0.32). It
  changes two things against `fg1`, so it will not show what the places do by themselves.
- Commands, on the build server, source e44c6e2 (the front's files are those of a1f90d2), this branch's scripts: `clock_gate/synth.sh fb7_rx_front rx_front 8
  <out>`; `probe_run.sh start fg1_rx_front <fb7's set-up with gated.v> <source> SYNTH_NETLIST_FILES=/work/gated.v`;
  `MACROS=<the SRAMs' views> switching/power.sh <fg1's results> rx_front switching/front_stim.py packets noise
  off`; `corner.sh fg1 slow rx_front`.

## 2026-12-22 · R0-17 · Q26's two model runs: the summed search passes the AGC, gains nothing in AWGN and 1 dB in fading; the strongest chain as the master gains more

The founder's condition on the summed search (Q26, 2026-12-21): no RTL before two model runs,
the lowered rise through the AGC's gain steps and the closed loop over a link. Both are done,
and the second changes the recommendation. ADR 0013's amendment (PR #235) is not merged.

Commits: `riseagcn` f55c5f6, `search` 5e3ab29, `ceiling` e36e5c6, `masters` aabb93c.

**The model.** `FixedRxConfig::search_chains` (1 to 4, default 1: the RTL's) adds detector A's
C, P₁, P₂ and the rise's two sums over the first chains before the one comparison
(`RxFrontFixed::push_link`; both hand-offs pass the samples). Detector B stays chain 0's. Fewer
chains than the search sums are refused. Gate `tests/g2_rx_handoff_link.rs`:
- the events over 1, 2, 3 and 4 chains equal the definition's (every sum taken anew at every
  sample, the run, the rise and its waiver) through two frames, 24 scenes from −6 to 6 dB;
- copies of one chain give that chain's own run, trace for trace;
- the cycle model acquires as `push_link` does, and with B out of the way 4 chains find at
  least 9 of 12 frames at −2 dB where chain 0 finds at most 4.
- Seen to fail on a stub that ignored the other chains; 11 of 11 mutants fail (each sum not
  added, a chain too few, the raw samples summed, chain 1 taken for all, the waiver dropped or
  kept after an acquisition, missing chains taken, the cycle model without the others).

**Run 1: behind the AGC** (`rxfront riseagcn 20000`, `reports/rx_front_riseagcn.txt`, 7 threads on
the build server; the float model, each chain behind its own `FastAttackAgc` held to the
packet's end). (N, ρ, θ) = (1, 2 dB, 0.425), (2, 1 dB, 0.350), (4, 1 dB, 0.220):
- **No more false events after a packet than one chain gives.** Over the 30 AWGN points (−4 to
  50 dB; idle noise at −30 dBFS with the DC blocker on and off, and at −12 dBFS): 36 events at
  N = 1, 15 at 2, 38 at 4; the budget allows about 44. Passed.
- **Pd holds through the gain steps:** at least 0.9995 from 6 dB on at N = 2 and 4 (all
  sections), as at N = 1 in AWGN.
- **The count can see a failure:** with the gains held 1000 samples past the packet it reads
  415, 44 and 448 events, most of them from 30 dB on.

**Run 2: the closed loop** (`rxlink search 4000`, `reports/rx_link_search.txt`): four chains on two
transceivers, `run_handoff_link` with the integer data path, ±40 ppm, white noise at the stated
SNR (chain 0's) and the ±8.3 MHz channel filter, every search on the same frames. Frames
decoded, 6 Mb/s, 60 octets, detector B on:

| SNR | AWGN: chain 0 | over 2 | over 4 | TGn D: chain 0 | over 2 | over 4 |
|---|---|---|---|---|---|---|
| −3 dB | 0.063 | 0.068 | 0.072 | 0.099 | 0.122 | 0.126 |
| −2 dB | 0.485 | 0.490 | 0.488 | 0.247 | 0.298 | 0.306 |
| −1 dB | 0.870 | 0.871 | 0.870 | 0.412 | 0.498 | 0.505 |
| 0 dB | 0.983 | 0.983 | 0.983 | 0.635 | 0.722 | 0.724 |
| 2 dB | 1.000 | 1.000 | 1.000 | 0.869 | 0.927 | 0.928 |
| 4 dB | 1.000 | 1.000 | 1.000 | 0.963 | 0.984 | 0.984 |

- **The criterion holds:** the summed search decodes no fewer frames than chain 0 alone at any
  SNR, within the frames' own spread (at −2 dB in AWGN over 4 chains 39 frames lost, 50 won).
- **In AWGN there is nothing to gain.** Detector B, in the front since Q25, already finds what
  detector A alone missed (A alone: 0.326 at −2 dB).
- **In TGn D the gain is about 1 dB at 10 % of frames lost** (2.7 dB to 1.7 dB, interpolated),
  and two chains give what four do.
- **At 24 Mb/s, 1000 octets, TGn D the search is not the limit:** 0.434, 0.942 and 1.000 of the
  frames at 6, 9 and 12 dB with every search, one to five frames of 4000 apart. The gain is at
  the lowest rate, near its sensitivity. 6 Mb/s with 1000 octets in AWGN: no difference (0.782 at 0 dB).
- **Why it is not Q17's 3.4 dB:** Q17 counted A alone, and only events within 80 samples of the
  STF's start. What follows the event is chain 0's alone: at −2 dB in TGn D four chains see an
  event in 0.979 of the frames and chain 0 confirms 0.676.

**What a perfect front would give** (`rxlink ceiling 1000`, `reports/rx_link_ceiling.txt`: the same
frames with the window and the carrier offset known). AWGN 0.090, 0.517, 0.885, 0.986 at −3 to 0 dB,
against the shipped front's 0.063, 0.485, 0.870, 0.983: at most 0.03 to gain. TGn D 0.362, 0.586, 0.827, 0.972 at −2, −1, 0, 2 dB: the summed
search closes about half of the gap.

**The other half is Q12's fixed master.** `rxlink masters 4000` (`reports/rx_link_masters.txt`)
puts the chain with the most power over the frame's first 64 samples in chain 0's place:

| TGn D, decoded | chain 0 the master | over 4 chains | the strongest the master | both |
|---|---|---|---|---|
| −2 dB | 0.247 | 0.306 | 0.357 | 0.371 |
| −1 dB | 0.412 | 0.505 | 0.584 | 0.593 |
| 0 dB | 0.635 | 0.724 | 0.796 | 0.802 |
| 2 dB | 0.869 | 0.928 | 0.972 | 0.972 |

- **The strongest chain as the master comes close to the ceiling with the one-chain search:**
  0.796 of 0.827 at 0 dB, equal within the spread at the other SNRs; 1.5 dB at 10 % of frames lost.
- **In AWGN it costs a little** (0.485 to 0.452 at −2 dB, 0.983 to 0.981 at 0 dB): there chain 0
  is the strongest by construction, and noise sometimes picks another.
- **It is a reference, not something a front can do:** the choice is made with the frame's place
  known and before the search, so both detectors look at the strongest chain. Nor is it a strict
  bound: one look at 64 samples picks wrongly at times.

**Not measured.** The false-alarm rate of the integer thresholds over several chains (θ from
the float run; the rows with detector B have about 1.5 times the rate of those without, entry
of 2026-12-21). A DC offset at the ADC in the closed loop. Chains whose powers differ by more
than the fading makes them.

**Recommendation for Q26 / PR #235** (the founder decides): do not build the sum over four
chains. Measure first a front that chooses its master at the event; if it holds most of that
gain, amend ADR 0013 with it in place of the sum. (Done: the next entry.)

## 2026-12-22 · R0-17 · A front that takes its packet from the stronger of two chains, chosen at its event: 1.4 dB in fading with four chains combined, 0.2 dB with two

**What.** The entry above measured a better master with the frame's place known. Here
the front chooses for itself, in the integer model (`FixedRxConfig::master_chains`, default 1:
chain 0, Q12 and the RTL). A model for a measurement, not a decision. Commits: `event` 8a61e09,
`noise` ae8f750; the gate and `pair` in this entry's own commit.
- At an event the master becomes the chain with the most power over the rise's recent window
  (64 samples). The latch, the rotator, the LTF search and the decision then read that chain's
  samples.
- It stays while the search has a candidate or a decision is under way. Before the first
  candidate every event may change it. The rotated history is not rebuilt then, so correlator
  windows across such an event mix two chains; the STF's last events come before T1's window.
- Detector B stays on chain 0. The hold and the rail check stay chain 0's (Q16). The hand-off
  is unchanged: every chain keeps its own DC offset at the shared window.

**Gate** (`tests/g2_rx_handoff_link.rs`):
- with one chain hearing the frames, the front gives acquisition for acquisition what it gives
  with that chain in chain 0's place, for each of the four;
- copies of one chain give that chain's own run, trace for trace;
- a louder burst on the other chain under a candidate does not take the packet over.
- behind a chosen master `RxHandoffFixed` hands on, sample for sample, what the link with that
  chain in chain 0's place does, and the cycle model acquires as it does;
- a chain beyond `master_chains` is not chosen, and the choice does not depend on
  `search_chains`.
- 10 of 11 mutants fail (weakest or neighbour chosen, never switched, the latch, the rotator or
  the confirmation left on chain 0, a switch under a candidate, the choice bounded by the
  chains searched, a chain too many, the other chains' phase). The eleventh breaks ties the
  other way, which only equal powers can show, and copies give the same samples.

**Closed loop** (`rxlink event 4000`, `reports/rx_link_event.txt`; the frames of `rxlink search`,
detector B on). Frames decoded in TGn D, 6 Mb/s, 60 octets:

| SNR | shipped | sum over 4, chain 0 | choice of 2, no sum | **sum and choice of 2** | sum and choice of 4 | perfect front (1000 frames) |
|---|---|---|---|---|---|---|
| −3 dB | 0.099 | 0.126 | 0.101 | **0.144** | 0.163 | 0.169 |
| −2 dB | 0.247 | 0.306 | 0.249 | **0.345** | 0.369 | 0.362 |
| −1 dB | 0.412 | 0.505 | 0.417 | **0.561** | 0.595 | 0.586 |
| 0 dB | 0.635 | 0.724 | 0.638 | **0.774** | 0.802 | 0.827 |
| 2 dB | 0.869 | 0.928 | 0.875 | **0.962** | 0.973 | 0.972 |

- **Sum and choice belong together.** The choice without the sum gives nothing: chain 0 has to
  see the packet first.
- **Two chains give most of it:** 10 % of frames lost at 1.3 dB, against 2.7 dB shipped, 1.7 dB
  for the sum over four with chain 0 the master, and 1.1 dB with four (interpolated).
- **AWGN is unchanged within the noise at two chains** (0.487 at −2 dB against 0.485, 0.868 at
  −1 dB against 0.870). At four it loses up to 0.007 there.

**A receiver with two chains only gains little** (`rxlink pair 4000`, `reports/rx_link_pair.txt`:
the same frames, chains 0 and 1 alone, one a transceiver, detector B on). TGn D, 6 Mb/s, 60 octets:

| SNR | shipped | sum over 2 | sum and choice of 2 | perfect front |
|---|---|---|---|---|
| −1 dB | 0.174 | 0.190 | 0.205 | 0.206 |
| 0 dB | 0.334 | 0.352 | 0.365 | 0.368 |
| 2 dB | 0.654 | 0.678 | 0.691 | 0.693 |
| 4 dB | 0.894 | 0.906 | 0.917 | 0.916 |

- The sum and the choice reach the perfect front there, but it is only about 0.2 dB away (1.04
  to 0.83 dB at half of the frames): with two chains combined, a frame whose chain 0 has faded
  mostly does not decode either. In AWGN nothing changes.
- **So the gain above belongs to receivers with four chains combined.** Their data path works
  at SNRs where one chain's search fails.

**False alarms of the integer search** (`rxlink noise 800`, `reports/rx_link_noise.txt`: 8·10⁸
samples of ±8.3 MHz noise at −30 dBFS; the master chosen from the chains summed). Detector A's
budget, 2.5·10⁻⁸ a sample, allows 20 events:

| Summed over | A alone | A and B |
|---|---|---|
| 1 | 21 | 32 |
| 2 | 16 | 27 |
| 4 | 18 | 29 |

No acquisition from noise in any. The summed θ and ρ, set on the float model, hold in integers.

**Cost, estimated** (nothing here is synthesised but `det_a` itself):
- detector A's products, sums and history for one more chain, about 0.45 mm² placed (entry of
  2026-12-20);
- **not in that figure:** a DC blocker for the second chain (0.022 mm² for one, `dc_block`'s
  probe); a 64-sample power sum for each of the two chains, because the rise's memory holds
  the summed power only; their compare; a second blocker-output history of the decision's
  depth, and the switches in front of its readers.

**Not measured.**
- Behind the AGC the chains' gains differ once a gain has moved, and the powers then compare
  wrongly. At such levels any chain serves, but no run shows it.
- Chains with unequal noise. A chain that is louder without being better would be chosen.
- The choice on longer frames and other rates; Doppler.
- No acquisition in 8·10⁸ samples (40 s of air) only bounds their rate at about one in 13 s.

**For the founder (Q26, PR #235):** amend ADR 0013 with "a receiver of four or more
chains searches over two of them and takes the stronger as the master at the event", in place of
the sum over four; one and two chains keep Q12. Eight chains were not run. What carries it: static TGn D, 6 Mb/s, 60 octets, equal noise on the chains. The crossings at 10 %
are straight lines between points 2 dB apart, good to about 0.2 dB.

## 2026-12-23 · R0-08c · Open question 4: under a CW tone the shipped search can stay on until the next acquisition, because its waiver renews itself; what a tone costs the receiver

**Question.** Open question 4 (2026-11-18): a tone at or above the noise keeps detector A firing.
Its figures are older than the rise (2026-12-15) and detector B (2026-12-22). What does the
shipped front do now, and is a notch or a switch to detector B worth building?

**Method** (`rxlink spur 4000`, commit 0f11237, `reports/rx_link_spur.txt`): one chain, 6 Mb/s, 60 octets,
AWGN, ±40 ppm, ±8.3 MHz filter, a tone from the first sample to the last, on the STF's grid
(k·1.25 MHz), half-way between its lines, or anywhere within ±7.5 MHz. The closed loop with the
integer data path; the same frames behind a perfect front. Then 40 M samples of noise and tone.

**1. The idle search stays on.** Events in 40 M samples, a tone anywhere from power-on, the worst
start (the empty reference window is a rise):

| Tone over the noise | shipped | the waiver only from an event with a rise |
|---|---|---|
| none | 0 | 0 |
| −10 dB | 19 | 19 |
| −3 dB | 89 947 | 12 278 |
| 0 dB | 4 562 513 | 17 062 |
| +3 dB | 4 989 934 | 1 770 |
| +10, +20 dB | 4 990 000 (one in 8 samples) | 0 |

- **The cause is the rise's waiver.** An event waives the rise for 264 samples, and an event under the
  waiver opens it again. A tone correlates at lag 16 by itself, so one event is enough to keep the
  search open until an acquisition. The rise, which would stop it, is never asked.
- **An acquisition ends it** (the entry of 2026-12-15 has that), until a rise opens the waiver again.
  `rxlink spuridle 400` (`reports/rx_link_spuridle.txt`): runs of 100 000 samples (5 ms) out of
  400 whose front still makes events in the last 10 000, shipped / with the rule of part 2:

  | Tone over the noise | from power-on | after an acquired frame | after a frame and a 10 µs burst it does not take |
  |---|---|---|---|
  | −3 dB | 108 / 95 | 108 / 95 | 108 / 95 |
  | 0 dB | 400 / 64 | 278 / 64 | 269 / 64 |
  | +3 dB | 400 / 3 | 43 / 3 | 78 / 3 |
  | +10 dB | 400 / 0 | 0 / 0 | **348 / 0** |

  So it takes a tone and, for a strong one, something else on the air that is not taken as a packet.
- The entry of 2026-12-15 counts the waiver's false alarms on noise alone, where an event comes
  once a second. It did not cover a tone.
- It costs power (the LTF search does not idle), not packets: 7 acquisitions in 40 M samples at worst.

**2. A waiver that needs a rise** (`FixedRxConfig::waiver_needs_rise`, default off: the RTL's rule):
only an event at which the rise itself holds opens the waiver. STF events still come under
the waiver of the first.
- **Decoded frames are the same** within 0.002 at 83 of the 84 points and never more than 0.006 apart.
  The largest loss, 0.068 to 0.062, is at 20 dB SNR with the tone as strong as the signal, on the
  STF's grid. The window's place moves more where hardly anything decodes: 0.335 to 0.289 (2 dB,
  tone +3 dB, grid), but also up by as much as 0.037 between the lines.
- It does not silence a tone within 3 dB of the noise: 1 400 to 17 000 events in 40 M samples (2 s)
  are left, where the budget is one a second.
- **Behind the gain control, the waiver's own reason, packets are found as before**
  (`rxfront waiveragc 10000`, commit ce2fa24, `reports/rx_front_waiveragc.txt`): the share right is the
  same at each of 18 points without a tone (2 to 50 dB, idle noise at −30 and −12 dBFS); with a
  tone at the noise's level it is 0.342 against 0.332 at 2 dB and equal within 0.003 from 4 dB on.
  Without a tone that is what the rule's form gives (the first event needs a rise under both
  rules, and its 264 samples outlast the STF's 160), so those points confirm it, not stress it.
  The 0.893 at 6 dB over −12 dBFS is the same under both rules and not looked into here.
- With the tone 2 dB under the signal or stronger some frames no longer see an event: 0.975 to 1.000
  of them do at equal powers, none to 0.08 when the tone is 6 dB and more over the signal, where
  nothing decodes either way.
- **Gate** (`g2_rx_handoff_link.rs`): under a tone the events follow the definition written out with
  direct sums for both rules, the idle front falls silent, and the packet is found within 2
  samples of the shipped front's place. 3 of 3 mutants fail (never, always, no waiver at all).

**3. What a tone costs a packet.** Frames decoded, a tone anywhere, shipped / behind a perfect front:

| SNR | tone 10 dB under the noise | 3 dB under | at the noise | 3 dB over | 10 dB over | 20 dB over |
|---|---|---|---|---|---|---|
| 4 dB | 0.962 / 0.964 | 0.550 / 0.603 | 0.123 / 0.241 | 0.002 / 0.043 | 0 / 0 | 0 / 0 |
| 10 dB | 1.000 / 1.000 | 0.995 / 0.995 | 0.954 / 0.956 | 0.930 / 0.933 | 0.004 / 0.142 | 0 / 0 |
| 20 dB | 1.000 / 1.000 | 1.000 / 1.000 | 1.000 / 1.000 | 1.000 / 1.000 | 0.964 / 0.966 | 0.017 / 0.333 |

- **Most of the loss is in the data,** which one tone spoils whatever the front does: at 4 dB SNR a tone
  3 dB under the noise takes 0.40 of the frames there and 0.05 more at the front.
- **The front loses more as the tone nears the signal's power:** with the two equal it keeps 0.02 of the
  frames a perfect front would give 0.33 of (20 dB SNR). With the new rule, whose
  events the tone alone does not make, 0.996 of those frames have one, so the loss comes after the
  event. Which part of the front loses them (the provisional CFO, the search, the confirmation, the
  CFO handed on) is not measured, nor is detector B alone.
- So a remedy has to take the tone out before the whole receiver (a notch), or mark the subcarriers
  it hits. Which is worth it depends on the spurs a real radio has: open, with R3's data, as before.

**Not measured.** The scene has no gain control: a tone 20 dB over the noise clips the ADC at 2 and
4 dB SNR, where nothing decodes anyway. A tone over the noise behind the AGC; the rule over several
chains; interference with a bandwidth; TGn channels; the tone against the ax format; the
power the idle LTF search costs. The model alone has the rule: no RTL, no vector changed.

**For the founder (Q34):** adopt the waiver that needs a rise. It is one condition in `det_a`, new
vectors, G3 and a probe. What it buys is power under interference, not packets. **Its limit:** the
rise fails about 160 samples after a packet's start, so events end about 425 samples after it. A
short training field longer than that would need a longer waiver.

## 2026-12-23 · R0-08d · The gated front meets hold at all three corners once the margins are gone and the SRAMs are placed by hand (`fg2`)

`fg2_rx_front` is `fg1`'s gated netlist (entry of 2026-12-22) without the 20 % slew and load margins
and with the SRAMs fixed where `fg1` had them (`clock_gate/front_macros.tcl`). Routed, wires
extracted, 160 MHz, seed 1:

| Run | Setup typ | Hold typ | Hold fast | Setup / hold slow | DRC | Slew / cap / fanout | Clock buffers | Area | Power, packets / noise / off |
|---|---|---|---|---|---|---|---|---|---|
| `fg1` | +0.22 | +0.03 | +0.04 | −3.42 / **−0.06** | 0 | 0 / 2 / 64 | 6 287 | 5.15 mm² | 0.211 / 0.208 / 0.121 W |
| **`fg2`** | +0.08 | +0.11 | +0.09 | −3.42 / **+0.07** | 0 | 4 / 3 / 72 | 6 378 | 5.15 mm² | **0.207 / 0.205 / 0.119 W** |

- **Hold is positive at the typical, fast and slow corners:** what ADR 0004's amendment asks of a
  gated layout. `fg1` missed the slow one by 0.06 ns.
- Setup fails at the slow corner, as in every run at 160 MHz. The worst path is an input
  path (`in_re` to `u_dc.m_re`).
- Two things changed at once, so the run does not say which of them moved the hold.
- 4 slew and 3 load violations are left; `fg1`, with the margins, had 0 and 2. They are not looked into.
- Power is from recorded switching; the netlist gave 0 wrong of 13 779 output values with packets, 9 611
  each on noise and with the input off. IR drop 3.26 % with the LEF's resistances (`ir_drop.sh`;
  the flow's own report says 17.1 %, wrong for the reason in `silicon_probe.md`, 2026-12-22). 818 antenna cells.
- Commands: `corner.sh fg2 typ|fast|slow rx_front`; `MACROS=<the SRAMs' views> switching/power.sh
  <fg2's results> rx_front switching/front_stim.py packets noise off`.

## 2026-12-23 · R0-08c · What a search kept on by a tone costs: 17 mW of the front's 0.22 W (Q34)

The entry above on open question 4 leaves open what the idle LTF search costs. On `fg2`'s routed
netlist, recorded switching, typical corner, 160 MHz (`switching/front_stim.py`, modes `tone` and
`toneidle`; noise at 100 LSB a rail and a tone 10 dB over it, 1 200 samples):

| Input | Power |
|---|---|
| noise | 0.205 W |
| noise and tone, the search on from power-on (as shipped) | 0.220 W |
| the same samples, detector A's search disabled: how the front idles with `waiver_needs_rise` | 0.203 W |

- 0 wrong of 9 611 output values in each. The front with packets gives 0.207 W, as in the entry of `fg2`.
- **So the rule of Q34 saves 0.017 W, 8 % of the front, and only while a tone holds the search on.** It is
  worth making with the next change to `det_a`, not worth a change of its own.
- One tone (0.9 MHz) and one level. The decision engine and the hand-off outside the front are not in it.
- Command: `MACROS=<the SRAMs' views> switching/power.sh <fg2's results> rx_front
  switching/front_stim.py packets noise tone toneidle`. The modes that were there before give the
  same stimulus files byte for byte.

## 2026-12-23 · R0-08d · A hold margin of 0.5 ns works inside the gated front, and costs 1.2 % of area (`fg3`); a "violation" at an input is the constraint's

`fg3_rx_front` is `fg1` with `HOLD_SLACK_MARGIN = 0.5` and nothing else changed. Routed, wires
extracted, 160 MHz, seed 1. `corner.sh` now also prints the worst hold path between flip-flops:

| Run | Setup typ | Hold typ, all / inside | Hold fast, all / inside | Setup slow | Hold slow, all / inside | DRC | Slew / cap / fanout | Repair buffers | Area | Power, packets / noise / off |
|---|---|---|---|---|---|---|---|---|---|---|
| `fg1` | +0.22 | +0.03 / – | +0.04 / – | −3.42 | −0.06 / **−0.06** | 0 | 0 / 2 / 64 | 31 037 | 5.15 mm² | 0.211 / 0.208 / 0.121 W |
| `fg2` | +0.08 | +0.11 / +0.11 | +0.09 / +0.09 | −3.42 | +0.07 / +0.07 | 0 | 4 / 3 / 72 | 30 467 | 5.15 mm² | 0.207 / 0.205 / 0.119 W |
| **`fg3`** | +0.17 | +0.23 / +0.37 | +0.25 / +0.25 | −3.51 | **−0.10 / +0.55** | 0 | 0 / 0 / 56 | 34 882 | 5.21 mm² | 0.213 / 0.210 / 0.121 W |

- **Inside the block the margin does its work:** the worst hold path between flip-flops has 0.25 ns
  or more at every corner, where `fg1` missed by 0.06 at the slow one.
- **The −0.10 ns is at an input** (`theta[8]` to `u_det.th3[8]`). The constraint gives an input's delay
  as a fixed 1.25 ns, while the clock reaches the flip-flop at 3.34 ns at the slow corner. In a
  chip that input would come from a flip-flop on the same slow clock (in the probe's whole it is still a pin). So a block's hold at an input
  at the slow corner says nothing about the block; `fg1`'s violation, between `u_latch` and
  `u_cordic`, was a real one.
- The margin costs 3 845 repair buffers, 0.063 mm² (1.2 %) and 2 mW against `fg1`.
- **Which to use:** `fg2` meets hold everywhere by 0.07 ns; the margin buys 0.16 to 0.48 ns more
  inside the block. One seed each. For the front as a macro the margin is the safer choice.
- IR drop 3.30 % (`ir_drop.sh`). 673 antenna cells, 6 287 clock buffers, as `fg1`'s tree.
- Commands: `corner.sh fg3 typ|fast|slow rx_front`, `ir_drop.sh fg3_rx_front`, `switching/power.sh`
  as in the entry of `fg2`.

## 2026-12-27 · R0-19 · `det_b` writes one word of its history a sample, not 48

**Why.** `det_b` kept |m|² of the last 48 samples in a shift register: 1 728 flip-flops, all of which moved at every sample. In a noise search of `co18` they took 2.28 mW, and the clock buffers behind the block's gates 1.33 mW more. The detectors run in a packet too.

**The RTL.** num is a *sum* of the words 16, 32 and 48 samples back, so their order does not matter. The history is now three banks of 16 words. The three words at one address are the three wanted, and the new one takes the oldest's place: 36 flip-flops are written a sample. A count of the address and of the bank is new (6 flip-flops), and a choice of one in 16 in each bank stands before the sum. No latency or output changes.

**G3**: `make -C hw det_b front rx_top lint`: 0 mismatches, vectors unchanged.

**Mutants of `det_b`:**
- Refused, six: the bank never past the second (45 135 mismatches), one bank only (45 864), a bank read twice (44 955), the address by 2 (46 732), the count running without a sample (47 620), the bank not turning back to the first (34 025).
- Pass, four, because they are the same function: the bank turned at address 14 or twice a lap, the address by 3, the count one stage earlier. Each still puts the three words at one address and overwrites the oldest.

**Alone** (`ONLY=det_b tools/syn/ihp_sg13g2/front_mem_blocks.sh db3 <src>`): 0.368 mm² in synthesis (`db2`: 0.337, +9 %, the three choices); 160 MHz met with +0.86 ns, the worst path from the address to num.

**Gated netlist** (`gd8`: the whole with this and the decision's clock gate): 396 clock gates (`gd7`: 348, one more for each word of the history); `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**Review** (an independent reader): no fault. The new and the old block in lockstep over 173 million clocks, 1.41 million resets and 20 120 power-ups: every output equal from its first valid on; the reader's bench refuses the six mutants.
The reader found a gap in the gate: without the reset of `bank`, `make -C hw det_b` passed. `bank` has two bits and three values, and only a power-up can give the fourth. The gate now runs the vectors from 16 random power-up states as well, and that mutant fails (2 mismatches with seed 2).

## 2026-12-27 · R0-19 · The search correlator's data behind a clock gate

**Why.** `ltf_corr` works only while a search is open; its registers hold otherwise. The clock buffers in front of their gates took 1.89 mW of `co18` all the same, in every mode.

**The RTL.** The window and the stages up to the sum run on a `clock_gate`'s clock, on from the taking of a sample with `in_en` to its last clock in stage 6. The marks and the result stay on `clk`: `out_valid` comes for samples outside a search too. No output moves.

**G3**: `make -C hw ltf_corr search front rx_top lint`: 0 mismatches, vectors unchanged. Mutants of the enable, each refused by `ltf_corr`: without the taking (12 323 mismatches), without the sample's eight clocks (4 925), without the stages (9 456), without the last stage, `w[5]` (8 398).

**Gated netlist** (`gd9`: `gd8` with this): 397 clock gates; `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**Review** (an independent reader): no fault. Gated against ungated in lockstep over 180 million clocks, 22.3 million samples (5.42 million correlations abandoned) and 1.52 million resets: outputs, window, stages and sum the same; nine mutants of the enable are caught.
Five of the nine pass `make -C hw ltf_corr`: the enable without one of `w[1]` … `w[4]`, or closed in reset. They differ only in values the header calls meaningless (what is left of an abandoned correlation; samples offered in reset), so the gate stays as it is.

## 2026-12-27 · R0-19 · `co20`: the whole with `det_b`'s new history and the correlator's clock gate

`co19`'s recipe and seed with the netlist `gd9`; checks and power as for `co18` (`silicon_probe.md`).

| | `co19` | `co20` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.13 / −3.43 ns | **+0.18** / −3.25 ns |
| Hold, typical / fast / slow, with the pins | +0.15 / +0.13 / +0.21 | +0.28 / +0.18 / +0.48 |
| 54 Mb/s | 144.8 mW | **138.2** |
| 6 Mb/s | 104.5 | **97.9** |
| Noise search | 61.4 | **54.8** |
| Only the clock running | 27.4 | **24.2** |
| IR drop, 54 Mb/s | 0.09 % | 0.10 % |

- No routing or antenna violations. In each mode's replay every output value is right (235 968 in all).
- **Where it went**, noise search, against `co18` (`co19` was not split): `det_b`'s cells but its clock buffers 5.53 → 3.62 mW and its buffers behind gates 1.33 → 0.21; the correlator's buffers before gates 1.89 → 0.47.
- The enables of the gates behind the correlator's `w`: setup +2.55 / +3.79 / +0.18 ns (typical / fast / slow), hold +0.57 / +0.36 / +0.98. Behind the decision's `busy`: +1.96 / +3.21 / −0.25. Behind `awake_q`: +1.83 / +3.20 / −0.61. Two of the three miss at the slow corner, where 160 MHz is not met anyway; a lower clock there has to count them too.
- **Left before the gates** in a noise search, 11.7 mW (`co18`: 15.0): search 2.1, hand-off 2.0, latch 1.5, detectors 2.3. These blocks work at every sample, so a gate over a block would save only part of it.

## 2026-12-27 · R0-19 · `det_a` makes its products once a sample, with two multipliers less

**Why.** In a noise search of `co20` detector A takes 9.5 mW besides its clock, 6.6 of it logic (`report_power -instances` on `co20`'s layout with the replay's switching, summed over `u_front.u_det`). Two parts of that work were not needed:
- x(n) comes to the input with `in_valid`, but x(n−16) was read straight from the history, which shifts a clock later. So the four products of x(n−16)·conj(x(n)) switched twice a sample.
- |x(n−16)|² was computed with two multipliers, though it is the |x(n)|² of 16 samples before.

**The RTL.**
- x(n−16) has a register of its own, loaded at the edge that brings x(n). For that `det_a` takes `in_next`, `in_valid` a cycle early: in the front, the DC blocker's `in_valid`. A check in simulation stops on a sample without it (not in reset).
- The last 16 powers are kept in 16 words, one written a sample.
- No output moves.

**G3**: `make -C hw det det_y det_ge det_b latch search front rx_top lint`: 0 mismatches, vectors unchanged.

**Mutants** (`det_y`): refused, three: x(n−16) a sample late when samples follow each other (67 707 mismatches), a sample early after a gap (57 953), the power read at the place of the sample last taken, `i1` (4 633). Pass, two, because the values are the same: the register loaded with `in_valid` instead of `in_next` (that is the old double switching, seen only in power) and the power written a stage later.

**Review** (an independent reader): no fault. Old and new in lockstep over 720 million clocks from 60 seeds, directly and behind the DC blocker: 561 million samples, 671 000 resets, gaps of 0 to over 32 clocks, full scale included, no difference.
The bench also covers what the repository's gates do not: a sample offered in the DC blocker's reset (`in_next` with no sample after it) and gaps of more than three clocks in `det_a` alone. In the whole, `in_next` puts the enable of 26 flip-flops on the pin `in_valid`: its timing is to be read in the layout.

**Gated netlist** (`gd10`: the whole of `gd9` with this): 413 clock gates (`gd9`: 397, one more for each of the 16 words); `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**In the whole: `co21`, no saving to be seen** (2026-12-28; `co20`'s recipe and seed with the netlist `gd10`; checks and power as for `co20`).

| | `co20` | `co21` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.18 / −3.25 ns | **+0.32** / −3.24 ns |
| Hold, typical / fast / slow, with the pins | +0.28 / +0.18 / +0.48 | +0.12 / +0.14 / +0.12 |
| 54 Mb/s | 138.2 mW | 139.9 |
| 6 Mb/s | 97.9 | 99.6 |
| Noise search | 54.8 | 54.8 |
| Only the clock running | 24.2 | 24.8 |
| IR drop, 54 Mb/s | 0.10 % | 0.18 % |

- No setup, hold, routing or antenna violations; in each mode's replay every output value is right (235 968 in all).
- **Where it went** (per cell, `co20` → `co21`): the detector's own cells 9.51 → 8.97 mW in a noise search and 10.06 → 9.53 at 54 Mb/s. The clock buffers outside the hardened blocks 13.16 → 13.88 and 23.45 → 25.64: the tree is another one in each layout, and takes back more than the detector gives.
- **A fault of this change, found by the split:** with only the clock running detector A went from 0.17 to 0.39 mW. The hold of the last history word, `in_valid ? h[14] : h[15]`, is the very choice at the input of the new register, so the synthesis shared the two, and 26 flip-flops were left without a clock gate.
  The bits are right either way, so no gate of G3 sees it. The register's input is now written as gates (AND, OR); the same function, all gates of the change again with 0 mismatches.
  The netlist with it (`gd11`; `g3.sh rx_top`: 0 mismatches, with the gates held open refused): 413 clock gates and 325 flip-flops always clocked, as `gd9`; `gd10` had 351, the 26 more by name `h_re[15]` and `h_im[15]`. `synth.sh` now counts them and lists them by register (`free_clock.txt`), tried on the three netlists: the next such loss shows after the synthesis, not after a layout.
- **`co22`** (the same netlist, seed 3) was stopped at −1.05 ns after global routing, from `rx_data_n`'s `idx_q` to `fft_in_next`. `co21` stood at −0.37 there, on a path in `rx_channel`, and ended at +0.32. In both the clock reached the start of the path later than its end (0.45 and 1.33 ns), through two gates in a row.
  `co21` had been stopped by hand there as well, too early (`tools/syn/README.md` says how far that estimate is from the end), and went on from its global route.

**In the whole with the gate back: `co23`** (`co21`'s recipe and seed with `gd11`). Per cell, the detector's own cells, `co20` → `co23`: **9.51 → 8.55 mW in a noise search, 10.06 → 9.13 at 54 Mb/s**, 0.17 → 0.16 with only the clock running.

| | `co20` | `co23` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.18 / −3.25 ns | +0.20 / −3.29 ns |
| Hold, typical / fast / slow, with the pins | +0.28 / +0.18 / +0.48 | +0.04 / +0.04 / +0.04 |
| 54 Mb/s | 138.2 mW | 137.6 |
| 6 Mb/s | 97.9 | 97.3 |
| Noise search | 54.8 | 54.7 |
| Only the clock running | 24.2 | 24.5 |
| IR drop, 54 Mb/s | 0.10 % | 0.15 % |
| The flow's design area | 12.040 mm² | 12.031 |

- No setup, hold, routing or antenna violations; every output value right (235 968). The tightest hold is at inputs of the hardened symbol block; between flip-flops it is +0.28 / +0.17 / +0.48.
- **What it is worth:** 1 mW in the detector, by its cells. In the totals 0.1 to 0.6 mW, less than two layouts of nearly one netlist differ by (`co21` and `co23`: up to 2.3 mW, nearly all of it clock buffers). So the totals alone do not show the saving.
- **For the next step of R0-19:** changes of 1 mW in a block can no longer be judged by the whole's total, and the clock tree's spread is larger than what is left to win in this way. What is left to win is the tree itself: 13.6 of `co23`'s 54.7 mW in a noise search are clock buffers outside the hardened blocks, 23.4 of 137.6 at 54 Mb/s.
- The pin `in_valid`, which now enables 26 flip-flops, is inside the setup and hold figures above; it is not among the six worst paths.

## 2026-12-29 · G3 · hand-off and oscillators: 131 registers that were clocked for nothing

**Found** in `co28`'s power by cell, noise search (`silicon_probe.md`, 2026-12-28): a flip-flop whose clock runs takes about 8.5 µW even if it never changes. 95 of the hand-off's (`phase`, `ft`, `tkn`, `wr_off`, `rd_ptr`, `ec`) sat behind a clock gate whose enable was `rst_q` alone, so open always, though in a search no packet is there to count.
36 more were on the free clock: the sine table's registers (`tc`, `ts`) of the front's oscillator and the hand-off's.

**Why.** The counters were written in the `else` of `if (!rst_n)` without a reset value, and the synthesis took the reset as their only enable. The table stood behind an enabled register, `r1`; Yosys moved the register behind the table and the enable was lost.

**What.** The counters are in an `always_ff` of their own, each under its own enable, a declaration first. Both oscillators read the table through `nco_table`, the module kept through synthesis since 2026-12-01. No output and no cycle changes.

**Evidence** (commits `[R0-19] The hand-off's counters under their own enables; the NCOs' table in its module` and the two after it).
- `make -C hw lint nco latch search decide decide_t1 front handoff handoff_n handoff_forced rx_top rx_top_n`: 0 mismatches in every run.
- Mutants of the enables and loads: 14, each refused by `handoff`. One was first stopped by a lint warning only; written another way, the gate refused it.
- **Review** (an independent reader): no fault. Old and new hand-off in lockstep, 16 runs of 20 million cycles, one and four chains, random with resets; the oscillator 20 million: no difference from the change. With random power-up contents a few payload words differ in some seeds; the old module against itself gives the same counts in the one-chain runs, and the four-chain runs had no such control.
  Not covered: a formal proof.
- Gated netlist `gd12`: 290 flip-flops always clocked (`gd11`: 325); `g3.sh rx_top` 0 mismatches, refused with the gates held open.

## 2026-12-30 · R0-17 · Two searching chains that are not alike: the louder one is the wrong master when it is the noisier one; the better metric with the history rebuilt is the right one; and the combining loses more than the choice at 6 dB

**Question.** ADR 0013's amendment (two chains search, the one with more power is the master) rests on static TGn D, 6 Mb/s, 60 octets and equal noise. It lists what to measure before the RTL: gains apart after an AGC step, unequal noise, longer frames and other rates, eight chains, Doppler.

**Method** (`rxlink hard 2000`, commit 73a1de9, `reports/rx_link_hard.txt`). The closed loop of `rxlink event` with the integer data path, 2000 frames a point, the same frames for every front of a row.
- "Gain" is one chain's level behind its noise, constant over the frame; "noise" is one chain's noise at the same signal, with the whole scene 6 dB lower (that control alone moves no column by more than 0.3 points); "dead" is an ADC that gives zeros.
- The first row repeats 2026-12-22. The tool's first run (74e96f4, 4000 frames, output not kept in the reports, the amendment's rule only) gave that day's figures to the last digit: 0.5613, 0.7735, 0.9617.
- More choices, in the model alone (`FixedRxConfig::master_by`, default the power as decided): the larger |C| of detector A; the larger metric |C|²/(P₁·P₂); the metric with `master_rebuild`, which at a change of the master turns the new master's last 127 samples into the correlators' history. Without it the old master's stay there (known since 2026-12-22).

**Tests** (`tests/g2_rx_handoff_link.rs`, `rx_front_fixed.rs`)
- Each rule goes by its own measure, in at least 13 of 16 frames of three constructed cases. 5 of 5 mutants fail (each rule on another's measure, the metric's products uncrossed or reversed, P₂ left out).
- A dead chain is never the master, whichever it is. **It failed when written:** the metric as first built stayed on a dead chain 0 and decoded nothing (the review's finding); 0 of 16 before, 16 of 16 after.
- With the rebuild the frame is found at its place in 64 of 64 where the master changes late in the short symbols, against 31 without; all 128 samples of the window are compared with the new master's, each on its phase. Of 8 mutants 7 fail (the zero case, the step's sign, 16 samples or 64 in place of 127, the phase one step off, no rebuild, not rotated); the eighth matters only with both chains dead.

**Frames decoded at +2 dB**, TGn D, four chains, 6 Mb/s, 60 octets:

| | shipped | sum of 2, chain 0 the master | by power (the amendment) | by \|C\| | by the metric | **metric, rebuilt** | perfect front |
|---|---|---|---|---|---|---|---|
| all alike | 0.872 | 0.926 | 0.961 | 0.959 | 0.955 | 0.955 | 0.973 |
| chain 1's gain −6 dB | 0.864 | 0.913 | 0.914 | 0.924 | 0.921 | 0.936 | 0.958 |
| chain 0's gain −6 dB | 0.843 | 0.894 | 0.891 | 0.912 | 0.918 | 0.926 | 0.946 |
| chain 1's gain −12 dB | 0.830 | 0.875 | 0.875 | 0.875 | 0.850 | 0.885 | 0.913 |
| chain 0's gain −12 dB | 0.807 | 0.852 | 0.848 | 0.850 | 0.856 | 0.884 | 0.904 |
| chain 1's noise +3 dB | 0.813 | 0.849 | **0.793** | 0.843 | 0.859 | 0.860 | 0.900 |
| chain 1's noise +6 dB | 0.527 | 0.515 | **0.300** | 0.448 | 0.513 | 0.515 | 0.573 |
| chain 0's noise +6 dB | 0.188 | 0.311 | 0.340 | 0.431 | 0.501 | 0.501 | 0.577 |
| chain 0 dead | 0.000 | 0.000 | 0.814 | 0.814 | 0.814 | 0.814 | 0.876 |
| chain 1 dead | 0.814 | 0.850 | 0.850 | 0.850 | 0.850 | 0.850 | 0.891 |

- **The power rule fails where the chains' noise differs.** With chain 1 noisier by 3 dB it decodes less than the shipped front with its one searching chain, by 6 dB much less (503 frames of 2000 lost against the shipped front, 50 gained).
- **With the gains apart it adds little to the sum alone at +2 dB, or loses:** chain 1 at −6 dB +0.1 points, chain 0 at −6 dB −0.3, where the metric with the rebuild gives +2.3 and +3.2. With chain 0 the weaker one it does gain at lower SNR (at −1 dB +3.7 points for −6 dB and +4.1 for −12 dB; the metric +6.4 and +5.9).
- **The metric with the rebuild** is above the power in all 21 points with unequal gain or noise. Where the chains are alike it costs up to 0.6 points with four chains and 1.05 with eight (−1 dB).
- With chain 1 noisier by 6 dB it is still a little below the shipped front (66 frames lost, 43 gained).
- **The rebuild** is what the metric needs with unequal gains: at chain 1 −12 dB it turns −2.5 points against the power into +1.0. With unequal noise it changes next to nothing.
- |C| lies between power and metric with unequal noise; with four chains alike the three are within 0.7 points, with eight within 1.2.

**The rest of the list:**

| | shipped | by power | metric, rebuilt | perfect front |
|---|---|---|---|---|
| 1000 octets, +2 dB | 0.800 | 0.874 | 0.871 | 0.876 |
| eight chains, −1 dB | 0.495 | 0.692 | 0.682 | 0.784 |
| 20 m/s (Jakes, 387 Hz), 60 octets, 0 dB | 0.641 | 0.770 | 0.769 | 0.798 |
| 24 Mb/s, 1000 octets, 8 dB | 0.839 | 0.836 | 0.837 | 0.844 |

- The amendment's gain holds on 1000 octets, over eight chains and, for 60 octets, at 20 m/s. At 24 Mb/s the search is not the limit, as on 2026-12-22: no choice gains.
- 1000 octets at 20 m/s decode under no front, the perfect one included (under 0.01): the frame lasts 1.4 ms, longer than this channel stands still (no line of sight), and 802.11a estimates it once, at the start. That is the data path's limit and why ADR 0009 takes 802.11ax with its midamble.
- With eight chains the perfect front is 9 to 10 points ahead at −1 dB (5 to 6 at −3 dB, 2 at −4 dB): more searching chains might pay there. Not run.

**False events** (`rxlink noise 800`, same commit, `reports/rx_link_noise.txt`): 27 in 8·10⁸ samples with two chains and detector B under every rule, and no acquisition. The events are alike by construction (neither detector reads the master); what the run tests is the acquisitions, on 27 events.

**The larger loss is in the data path.** Its combining, Σ Z·H*, gives every chain the weight of its channel and none for its noise. The same frames behind the perfect front, with the noisier chain left out:

| 60 octets | all four chains, −1 / 0 / +2 dB | without the noisier chain |
|---|---|---|
| chain 1's noise +3 dB | 0.328 / 0.558 / 0.900 | 0.376 / 0.589 / 0.891 |
| chain 1's noise +6 dB | 0.051 / 0.154 / 0.573 | **0.376 / 0.589 / 0.891** |
| chain 0's noise +6 dB | 0.056 / 0.158 / 0.577 | **0.334 / 0.541 / 0.875** |

One chain 6 dB noisier makes four chains worse than the other three. At 3 dB the choice of the master moves more (5 to 8 points) than leaving the chain out (−1 to 5).

The gain rows most likely show the same loss from the other side. A gain behind the noise leaves the chain's SNR as it was, yet the perfect front falls from 0.589 / 0.815 / 0.973 with all alike to 0.410 / 0.624 / 0.913 with chain 1 at −12 dB: the quiet chain, as good as the others, hardly counts in the sum. That is inferred from Σ Z·H*, not tried with other weights; the ADC's rounding has a part too.

So "perfect front" is no ceiling for the receiver in the noise rows or the gain rows. Weights by each chain's noise, or leaving a chain out, are R0-20 in the backlog.

**For the founder (Q43):** in the amendment's point 3, the metric in the place of the power, with the history rebuilt. A change of an accepted decision, so it waits; nothing of it is in the RTL.
**Its price is not known.** The compare is needed only at an event, on sums that detector A forms anyway; the rebuild is 127 rotations. Whether the detector's and the oscillator's own multipliers have the clocks for it is neither modelled nor synthesised.
**Not measured:** a gain that steps inside the packet, interference instead of noise, three chains, the new rules in AWGN.

## 2026-12-30 · R0-17 · A tone on a chain without a packet makes the metric the wrong master; the metric among the chains whose level rose stands a quiet one, none a loud one

**Question.** The entry above found the metric, rebuilt, to be the better rule for the master of two searching chains (Q43). It did not try a chain that hears no packet but something else. In `rxlink weights` (R0-20) such a chain with a constant tone let the metric's front decode nothing. A tone is the cleanest signal there is to |C|²/(P₁·P₂).

**Rule** (`MasterBy::MetricRisen`, model only, default still the power): a chain counts as risen when its own recent mean power is at least 3/2 of its reference window's, both sums of detector A's rise. A risen chain goes before one that has not; between two alike the metric decides; where none has risen, late in the short symbols, the master stays.

**Tests** (`g2_rx_handoff_link.rs`): `a_quiet_tone_does_not_hide_the_packet_by_the_rise`, a tone of 4 and 40 steps on either chain (the packet has about 550), found at its place 16 of 16 each; the metric under 4 of 16 with the one of 4 on chain 0. The older tests of the rules and the dead chain take the new rule too. 7 of 7 mutants fail (the preference turned or left out, power in the metric's place, the threshold at 1 and at 30, the master not kept, a chain without power counted as risen).
The test drove two steps of the rule: a threshold of 9/8, at which the noise on a tone "rose", found 14 of 16; with the master kept where none has risen, 15; with 3/2 as well, 16.

**Frames decoded at +2 dB** (`rxlink hard 2000`, commit cf2c994 of the branch, `reports/rx_link_hard.txt`; five rows are new, chains that hear no packet):

| | shipped | sum of 2, chain 0 the master | by power (the amendment) | by \|C\| | metric, rebuilt | **metric, level risen, rebuilt** | perfect front |
|---|---|---|---|---|---|---|---|
| all alike | 0.872 | 0.926 | 0.961 | 0.959 | 0.955 | 0.952 | 0.973 |
| chain 1's gain −12 dB | 0.830 | 0.875 | 0.875 | 0.875 | 0.885 | 0.885 | 0.913 |
| chain 0's gain −12 dB | 0.807 | 0.852 | 0.848 | 0.850 | 0.884 | 0.882 | 0.904 |
| chain 1's noise +3 dB | 0.813 | 0.849 | 0.793 | 0.843 | 0.860 | 0.842 | 0.900 |
| chain 1's noise +6 dB | 0.527 | 0.515 | 0.300 | 0.448 | 0.515 | 0.511 | 0.573 |
| chain 0's noise +6 dB | 0.188 | 0.311 | 0.340 | 0.431 | 0.501 | 0.493 | 0.577 |
| chain 0 dead | 0.000 | 0.000 | 0.814 | 0.814 | 0.814 | 0.800 | 0.876 |
| chain 0 only noise, 20 steps | 0.000 | 0.000 | 0.813 | 0.813 | 0.812 | 0.793 | 0.876 |
| chain 0 only a tone, 4 steps | 0.000 | 0.000 | 0.814 | 0.814 | 0.000 | 0.799 | 0.876 |
| chain 1 only a tone, 4 steps | 0.814 | 0.850 | 0.850 | 0.850 | 0.000 | 0.849 | 0.891 |
| chain 0 only a tone, 400 steps | 0.000 | 0.000 | 0.029 | 0.000 | 0.000 | 0.300 | 0.447 |
| chain 1 only a tone, 400 steps | 0.450 | 0.358 | 0.031 | 0.000 | 0.000 | 0.354 | 0.485 |
| 1000 octets | 0.800 | 0.844 | 0.874 | 0.875 | 0.871 | 0.864 | 0.876 |
| 20 m/s, 60 octets | 0.876 | 0.930 | 0.965 | 0.963 | 0.963 | 0.958 | 0.972 |

- **With a quiet tone** (4 steps) the metric decodes nothing at all, whichever chain has it. The new rule is within 1.6 points of the best other rule.
- **A loud tone (400 steps, near the packet's level) no rule stands.** With it on chain 1 the new rule has 0.354, but the sum with chain 0 always the master has 0.358, and more at the other two SNRs too: the rule does not find the packet's chain, it mostly stays on chain 0. The review traced why: while the rise's windows fill after the start (208 samples) every chain with power counts as risen, and the tone gives the search a candidate before the packet comes, which holds the master. With the tone on chain 0 it decodes 0.080 / 0.175 / 0.300 at −1 / 0 / +2 dB (perfect front 0.154 / 0.259 / 0.447), the power 0.112 / 0.182 / 0.029, the shipped front, chain 0 its only searcher, nothing. A guard for the first 208 samples alone was tried in the review and is no cure (outside the reports: with the tone on chain 0 0.041 against 0.289 at +2 dB). The shipped front has 0.450 with the tone on chain 1, the chain it does not search.
- **With unequal noise it keeps nearly all of the metric's gain**: within 1.75 points of it in those rows, 21 points above the power with chain 1 6 dB noisier. The shipped front is still up to 1.6 points ahead there.
- **What it costs:** over the 51 points without a tone it is under the metric in 38, by up to 2.05 points (a chain 0 that hears only noise; 1.5 where it is dead, 1.75 at 20 m/s and −1 dB); with all alike 0.15 to 0.9. Against the power the most is 2.05 points as well, a loud tone at −1 and 0 dB (up to 3.25) aside.
- The 48 points of the entry above came out the same to the last digit in every column.

**False events** (`rxlink noise 800`, commit cfbb394 of the branch, `reports/rx_link_noise.txt`): 27 in 8·10⁸ samples as under every other rule, no acquisition.

**Tried and dropped** (runs outside the reports)
- *The rise alone, the chain with the largest short/long.* With the chains alike 0.512 / 0.740 / 0.934 at −1 / 0 / +2 dB against the metric's 0.539 / 0.777 / 0.955, rebuilt both. Probably the ratio of two short windows is a noisier measure; stopped there.
- *A threshold of 5/4 instead of 3/2.* 300 frames at +2 dB: the loss with chain 0 dead goes (0.780 → 0.787), but a chain with noise alone is taken more often (0.773 → 0.740), and alike it is 0.947 → 0.933.

**For the founder (Q43, renewed):** in the amendment's point 3, this rule in the place of the power, with the history rebuilt; a loud tone stays open under every rule. Nothing of it is in the RTL. **Its price is not known:** one more compare per chain on sums that detector A forms anyway, beside what the metric and the rebuild need.
**Open:** a loud tone on a searching chain. The master would have to change though the search has a candidate, or the tone's chain leave the sum.
**Not measured:** a gain step of the AGC on a tone's chain (it would count as a rise), a tone together with a packet on the same chain, a tone that starts inside a frame, interference that comes and goes, three chains, AWGN.

## 2026-12-30 · R0-17 · A chain with a steady tone leaves the search: the loud tone is stood, 0.300 to 0.404 decoded with it on chain 0

**Question.** The entry above left one thing open under every rule: a loud tone on one of two searching chains. It gives the search a candidate before the packet comes, and the candidate holds the master.

**G0, the rule** (`FixedRxConfig::steady_out`, model only, 0 = off by default):
- A chain counts the samples in a row at which its own |C|²/(P₁·P₂) is 1/2 or more. At 256, and once its power P₁ is a quarter or more of its own and that of the chains that are not steady (`STEADY_SHARE`), it leaves the summed search and the choice of the master; at the first sample under 1/2 it is back. The short symbols of a preamble are 160 samples.
- If every chain of the front is steady, none leaves.
- When the chain that is the master leaves, the search in progress and its decision end: they rest on the tone's samples.
- While a searching chain is out, detector A asks for one chain's θ² and rise (185 and 1624 of 2¹⁰) in place of the sum's (126, 1289).

**Tests, seen to fail first** (`g2_rx_handoff_link.rs`): a tone of 4 to 1100 steps on either chain, the frame found by the metric among the risen, by the metric too for the loud ones; a quiet tone's chain that stays and a loud one's that is kept out while the other's level rises; a tone on both, the packet's chain under a weak one; a tone that starts 50 to 150 samples before the packet; a chain back when its tone ends; packets alone and tones on both, the same to the bit as without the rule; a lone chain on noise; `a_metric_of_a_half_is_steady` by hand. **Mutants** at 62e7769: 19 of 19 fail (one only after the two-tone test was given a noisier spur); the resets of the run's count and of the rise's waiver, taken as after an acquisition, no test tells.

**Frames decoded** (`rxlink hard 2000`, commit 62e7769, `reports/rx_link_hard.txt`), 400 steps of tone and 0.6 of noise on one chain; 2A,B, the history rebuilt:

| Tone on | SNR | shipped | metric | with the rule | metric among the risen | with the rule | a perfect front |
|---|---|---|---|---|---|---|---|
| chain 0 | −1 dB | 0 | 0 | 0.117 | 0.080 | **0.117** | 0.154 |
| | 0 | 0 | 0 | 0.205 | 0.175 | **0.205** | 0.259 |
| | +2 | 0 | 0 | 0.404 | 0.300 | **0.404** | 0.447 |
| chain 1 | −1 | 0.137 | 0 | 0.137 | 0.107 | **0.137** | 0.171 |
| | 0 | 0.231 | 0 | 0.231 | 0.194 | **0.231** | 0.262 |
| | +2 | 0.450 | 0 | 0.450 | 0.354 | **0.450** | 0.485 |

- At the report's other 57 points, a tone of 4 steps among them, the rule changes no column by a frame. The columns that were there are `origin/main`'s to the last digit.
- With the tone on chain 1 the search over two chains was worse than the shipped one; now it is its equal, no better: the one chain left is the shipped search's.

**False events** (`rxlink noise 800`, 62e7769, `reports/rx_link_noise.txt`, 8·10⁸ samples):

| 2A,B, the metric among the risen, rebuilt | no chain leaves | with the rule |
|---|---|---|
| no tone | 27 | 27 |
| 4 steps on chain 1 | 16 829 | 16 829 |
| 400 steps on chain 1 | 99 720 323, 5 acquisitions | **32**, the shipped A,B's number |

- No acquisitions but those 5. By the metric alone the rule's three numbers are the same.
- With the sum's θ left in force the lone chain fired 4 570 times in 2·10⁸ samples (a trial, outside the reports), 2.3·10⁻⁵ a sample against the budget of 2.5·10⁻⁸.

**Why the share** (trials outside the reports). In the first form every steady chain left. With a tone of 4 steps that cost: chain 0 0.799 to 0.761 at +2 dB, chain 1 0.849 to 0.814 (2000 frames, commit 4023768): a quiet tone hides nothing in the sum, and the chain left alone needs the stricter θ. By the share asked for, 200 frames a point at +2 dB, the metric among the risen:

| Tone, on chain 0 / 1 | no chain leaves | any | an eighth | **a quarter** |
|---|---|---|---|---|
| 50 steps | 0.785 / 0.870 | 0.740 / 0.825 | 0.785 / 0.870 | 0.785 / 0.870 |
| 100 | 0.765 / 0.870 | 0.735 / 0.825 | 0.765 / 0.870 | 0.765 / 0.870 |
| 150 | 0.750 / 0.810 | 0.715 / 0.800 | 0.715 / 0.800 | 0.750 / 0.810 |
| 200 | 0.575 / 0.650 | 0.670 / 0.765 | 0.670 / 0.765 | 0.665 / 0.765 |

**The review** (its own scenes: flat channels, white noise, 300 paired frames a point, the front alone, "found" is an acquisition at its place)
- **It found a defect in the first form.** The search was ended when the master's own count reached 256. With a weak spur on the packet's chain too, of 2 steps or more, every chain is steady at that moment and none leaves; when the packet came and the tone's chain left, nothing was ended: 0 found by the metric, up to 0.24 by the metric among the risen. Now the change of the set that is out decides: all found.
- **A second look found a defect in the share's first form** (29e0420), where the power was compared with all the chains': with a spur on the packet's chain more than √3 times the tone on the other, the packet's chain left alone, and when the packet brought it back the quiet tone's stayed with the search open: 0 of 300 by the metric, by the metric among the risen as without the rule (0.07 to 0.32 with tones of 10 and 30). Now steady chains are left out of the comparison: 300 of 300 in the reviewer's scenes with spurs up to 200 steps, 0.77 to 0.95 with 300, 16 of 16 in the test, which failed first.
- **Keeping a quiet tone's chain has a price at idle:** with 4 steps the sum is one noise chain under two chains' θ, 2.1·10⁻⁵ events a sample, 840 times the budget, as without the rule.
- A third look at 62e7769: no defect; `steady_out` = 0 again `origin/main`'s to the bit (448 runs).
- **The metric alone is not enough even so:** it takes a quiet tone's chain, which stays; with the tone starting 50 or 100 samples before the packet it finds none, the metric among the risen 0.97 to 1.00. The amendment's rule (Q43) stays as it is.
- A tone together with the packet on one chain, 1000 steps on 500: at 10 dB 0.11 to 0.14 without the rule, 0.77 with it.
- With `steady_out` = 0 the front is `origin/main`'s to the bit (1200 runs, 1 to 8 chains, every rule). It is 3 to 8 % slower for one chain.

**What it does not stand** (the review)
- A tone under some 5 dB over its own chain's noise: the metric does not stay at 1/2.
- A tone of 200 to 400 samples on and 100 off: no useful gain.
- A tone that starts with the packet: 0.06.
- **A quiet tone's chain can count as loud for good:** if the other chain is steady for 256 samples (a tone of its own that ends), nothing is left to compare with, and the quiet one leaves until its own metric breaks. It costs what leaving costs: 0.763 of 1000 found against 0.815 at −2 dB, 0.968 against 0.975 at −1, nothing from 0 dB.
- **A dead chain is not steady,** so the only chain that hears anything can leave: with chain 0 dead and a spur of 300 steps under the packet 0.470 found against 0.577; none lost with spurs up to 200.
- **Four searching chains with one out:** one chain's θ for the three left is too strict, 289 of 1000 found at −3 dB against 452 without the rule, 983 against 970 at −1. It needs a θ for each number of chains before anyone uses it there.

**For the hardware, not built:** a counter of 9 bits, a flag, one compare of the share, one of |C|² with P₁·P₂/2 a chain (each chain's own products; the sum's are there), the second pair of thresholds.

**Open:** the loss that is left with a loud tone is the combining's, which `LinkWeight::Heard` cures (`rx_ofdm.md`, same day); the two together through the whole receiver are not measured. Three chains, a gain step on the tone's chain, HT preambles were not tried.

## 2026-12-31 · R0-17, R0-20 · The two cures of a loud tone together through the whole receiver: 0.395 to 0.768 with it on chain 0

**Question.** The rule above cures the search, the link's weights (`LinkWeight::Heard`, `rx_ofdm.md`) the combining. Each was measured alone. What do four chains decode with both?

**The run** (`rxlink weights 1000`, commit f5a2491, `reports/rx_link_weights.txt`): 63 points of 1000 frames, TGn D, four chains, 6 Mb/s and 60 octets where not said. The two-chain front of the report is now the amendment's (ADR 0013, Q43: the metric among the chains whose level rose, rebuilt) with `steady_out` = 256, in place of the plain metric; its weights are shown with two bits (what Q44 asks for) and three. New rows: the tone on chain 0. The columns behind the perfect and the shipped front are those of #302's report to the last digit.

**With 400 steps of tone and 0.6 of noise on one chain:**

| Tone on | SNR | shipped, alike | shipped, 3 bits | new search, alike | **new search, 2 bits** | a perfect front, 2 bits |
|---|---|---|---|---|---|---|
| chain 0 | −1 dB | 0 | 0 | 0.119 | **0.249** | 0.344 |
| | 0 | 0 | 0 | 0.207 | **0.425** | 0.557 |
| | +2 | 0 | 0 | 0.395 | **0.768** | 0.875 |
| chain 1 | −1 | 0.128 | 0.292 | 0.128 | **0.290** | 0.367 |
| | 0 | 0.244 | 0.525 | 0.244 | **0.526** | 0.601 |
| | +2 | 0.444 | 0.807 | 0.444 | **0.809** | 0.886 |

- Neither is enough alone: on chain 0 the weights without the search decode nothing, the search without the weights half.

**The other 57 points**, in points of a hundred, mean (worst, best):
- The new search with two bits against the shipped front without weights: +15.8 (−2.5, +80.3). The worst are 24 and 54 Mb/s with 1000 octets and all chains alike.
- Of these the search alone +7.5 (−2.3, +79.6), the weights behind it +8.3 (−2.6, +33.9).
- Three bits against two: +0.14 (−0.6, +1.9). Two are enough here too.

**What the front still loses:** 6.0 points on average against a perfect one, and most with unequal noise. With 6 dB more noise on a searching chain, +2 dB, two bits: 0.761 (chain 1) and 0.694 (chain 0) against 0.917 and 0.906. With it on chain 1 the shipped search of chain 0 alone is the better one (0.832 with three bits against 0.764). The sum of detector A takes the chains alike, as the link did before R0-20.

**Test of the report:** the columns that did not change are the check that the scenes are the same; no code of the receiver changes here.

**Open:** a search that weighs its chains by their noise, or leaves the noisier one out; the price in hardware of the amendment's front.

## 2026-12-31 · R0-17 · The searching chains brought to one level of noise before they are summed: 0.694 to 0.790 decoded with 6 dB more noise on chain 0

**Question.** The entry above left the search over chains of unequal noise as the front's greatest loss. Detector A sums the chains as the ADC gives them, so the noisier one rules the sum. What if it does not?

**G0, the rule** (`FixedRxConfig::level_shift`, model only, 0 = off by default, 2 in the reports):
- Each searching chain's sums (C, P₁, P₂, the rise's two) are shifted left by k before they are added. k is the nearest power of two (from 3/2 on the next) of the loudest reference window over the chain's own, at most `level_shift`. The reference window is the rise's: 128 samples that end 80 before this one.
- A chain out of the search (`steady_out`) and one that only the master is chosen from do not set the level. The master is chosen from the chains as they are.
- A chain whose own |C|²/(P₁·P₂) is 1/2 or more at this sample is not shifted: a tone.

**The bound** (400 frames a point, trial outside the reports, before the tone's clause; four chains, two-bit weights in the link, decoded):

| Row | SNR | 0 | 1 | **2** | 3 | none (8) |
|---|---|---|---|---|---|---|
| chain 1's noise +6 dB | 0 dB | 0.500 | 0.543 | **0.585** | 0.585 | 0.585 |
| chain 0's noise +6 dB | 0 | 0.365 | 0.433 | **0.483** | 0.483 | 0.483 |
| chain 1's gain −12 dB | 0 | 0.745 | 0.758 | **0.770** | 0.778 | 0.785 |
| alike | 0 | 0.788 | 0.788 | **0.788** | 0.788 | 0.788 |

- With no bound a chain that hears nothing but 20 steps of noise is lifted to the packet's chain: 0.845 to 0.760 at +2 dB (200 frames). By the square of the ratio in place of the ratio itself: more with unequal noise (0.503 against 0.483), less with unequal gain (0.750 against 0.788).

**Tests, seen to fail first** (`g2_rx_handoff_link.rs`): the events of 2, 3 and 4 searching chains equal to the definition written out in the test, every sum taken anew at every sample; a noisy chain that hides 45 of 64 packets from the plain sum; a tone of 4 and of 37 steps, there from the start or from 400 samples before the packet; what sets the level; the master, the same to the bit. **Mutants** at f542af9: 17 of 17 fail.

**Frames decoded** (`rxlink weights 1000`, commit f542af9, `reports/rx_link_weights.txt`), two-bit weights:

| Row | SNR | shipped front, 3 bits | new front | **with one level** | a perfect front | lost / won of 1000 |
|---|---|---|---|---|---|---|
| chain 0's noise +6 dB | −1 dB | 0.023 | 0.162 | **0.255** | 0.374 | 4 / 97 |
| | 0 | 0.051 | 0.341 | **0.458** | 0.606 | 7 / 124 |
| | +2 | 0.221 | 0.694 | **0.790** | 0.906 | 16 / 112 |
| chain 1's noise +6 dB | −1 | 0.298 | 0.237 | **0.283** | 0.386 | 4 / 50 |
| | 0 | 0.543 | 0.465 | **0.549** | 0.634 | 8 / 92 |
| | +2 | 0.832 | 0.761 | **0.825** | 0.917 | 9 / 73 |
| chain 1's noise +3 dB | 0 | 0.586 | 0.612 | **0.627** | 0.695 | 8 / 23 |
| chain 1's gain −6 dB | −1 | 0.402 | 0.520 | **0.543** | 0.588 | 10 / 33 |
| alike | 0 | 0.650 | 0.776 | **0.775** | 0.819 | 1 / 0 |

- Over the 63 points +1.06 points of a hundred on average, from −0.1 to +11.7; the front's loss against a perfect one 6.3 to 5.2.
- With 6 dB more noise on chain 1 the new front was worse than the shipped search on chain 0 alone by 6 to 8 points; now it is level with it within 1.5.
- With a tone, a dead or a deaf chain nothing changes but 2 frames lost and 2 won in all. Those rows have a deaf chain 1 or a much quieter one, not the case under "what it costs".
- The column for the new front with three bits made room in the report; the entry above has its figures. The other columns are `origin/main`'s to the last digit.

**False events** (`rxlink noise 800`, f542af9, `reports/rx_link_noise.txt`, 8·10⁸ samples):

| 2A,B, the amendment's front, steady tones out; events | as they are | one level |
|---|---|---|
| noise alike | 27 | 27 |
| half the noise on chain 1 (6 dB) | 755 | **33** |
| a quarter (12 dB) | 7 672 | **755** |
| a tone of 4 steps on chain 1 | 16 829 | 16 829 |
| 24 steps | 31 232 | 31 232 |
| 400 steps | 32 | 32 |

- No acquisitions in any of these. **The plain sum of two chains is over its budget as soon as their noise differs:** its θ is for two chains alike, and with 6 dB it has nearly one. The level cures that up to the bound; at 12 dB the 6 that are left are what 755 is.

**The review** (its own scenes: flat channels, 300 paired packets a point, the front alone, "found" is an acquisition at its place)
- **It found that the first form (e575c10) lifted a quiet tone over θ.** A tone with 0.06 to 0.15 of the power stays in the search; four times as strong it fires by itself. 0.98 to 1.00 found became 0.27 to 0.36.
- **The first cure, no lift after 256 steady samples (c2aaa32), was not enough,** and it was the reviewer's own proposal: a tone that starts 200 to 600 samples before the packet was lifted until then, and the search it opened lived on (0.96 to 0.99 found became 0.01 to 0.02). Hence the clause without a count.
- A last look at f542af9: no defect; tones that start 50 to 800 samples before the packet 13 frames lost of 60 000 against no level, bursts 77 lost and 108 won of 30 000; `level_shift` = 0 `origin/main`'s to the bit (640 runs, 1 to 4 searching chains, every rule for the master).

**What it costs, and does not stand**
- **A chain that hears no packet and has less noise than the one that does.** The plain sum happens to weigh it down, the level gives it its full part: chain 0 deaf with 0.7 times the noise 0.973 found to 0.670 at 0 dB, with half of it 0.980 to 0.680. Two chains of equal noise find the same 0.67. With the deaf chain as chain 1, 0.767 to 0.727 at most.
- **12 dB more noise on chain 0: the tone's clause takes much of the gain back.** A packet on the quiet chain crosses 1/2 inside its short symbols and counts once from then on. 1000 packets a point, packet on both chains, found with no level / no clause / as it is: 0.012 / 0.306 / 0.273 at 2 dB, 0.114 / 0.923 / 0.633 at 4, 0.621 / 0.979 / 0.800 at 6. With the packet only on the quiet chain 0.001 / 0.659 / 0.254 at 4 dB. Never worse than no level. At 6 dB more noise the clause costs nothing; between 6 and 12 it was not measured. Kept: at its start a tone looks as a packet does to this metric, and without the clause it hides nearly every one.
- A tone only 3 dB over its own chain's noise is under 1/2 now and then and is lifted then: 0.81 to 0.89 found at 0 dB with 0.15 to 0.20 of the power, against 0.96 to 1.00.
- A strong frame on one chain and 60 samples later a weak one only on the other: 0.823 to 0.473. The reference still holds the strong one. From 150 samples on, a SIFS among them, no difference.

**For the hardware, not built:** k is two compares of the references, a shift of five words by 0 to 2 a chain; the tone's compare is the one `steady_out` needs too.

## 2026-12-31 — R0-17: what the search over two chains costs in hardware, a sketch

ADR 0013 (2026-12-22) put the second searching chain at about 0.45 mm² and its amendment of 2026-12-30 left the price of the master's rule open. **It comes to about 0.86 mm² more than one chain's search, nearly twice the estimate.** A sketch, not RTL of the chip and not a gate: it stands on no vectors.

**What was drawn** (`fd.sv`, not in the repo): everything behind the two chains' running sums. The steady tones that leave, the one level (`level_shift` = 2), the sum and its threshold and rise, the master among the risen, the refill's phases and addresses.
- One set of squarers, P₁·P₂ and the threshold's comparison serves three times a sample: chain 0 and chain 1 with θ² = 512/2¹⁰, which is the steady rule, then the levelled sum with its own θ.
- The master's compare, |C₀|²·(P₁P₂)₁ < |C₁|²·(P₁P₂)₀ at full width, goes nine bits a clock from the low end, seven clocks.
- **Checked** in simulation against the rules written out in exact arithmetic: 400 000 random samples, one in eight clocks, tones, equal chains and chains without power among them (277 850 fires, 67 279 with a chain out): no difference in fire, rise, the master and its hold. The refill was not checked.
- The check found one mistake, now mended: the next sample's product was overwritten by the compare's last shift.

**Area**, IHP SG13G2, after synthesis at 160 MHz, typical corner (runs `fd2`, `dm3`):

| Part | mm² |
|---|---|
| the sketch | 0.784 |
| what it takes the place of: one chain's squarers, P₁·P₂, threshold and rise | −0.381 |
| the second chain's own part of `det_a` (products, sums, registers) | +0.283 |
| its windows' memory, one macro of 512 × 32 (`silicon_probe.md`, 2026-12-31) | +0.151 |
| its DC blocker | +0.022 |
| **the second searching chain** | **+0.859** |

- The first subtraction leaves out some 0.02 mm² of registers, so the sum is a little high.
- With detector A's memories as they were until today the second chain would have brought six macros, 0.498 mm² in place of 0.151: 1.21 in all.
- The sketch placed and routed: 0.803 mm² of cells, no routing violation, setup −0.03 ns at the end (q → `steady`, `fire`: the comparison and the AND behind it in one clock; `det_a` has had a register there since Q15, the sketch has not). It does not close as it is.

**Where it can shrink, not tried:** the six 13 × 13 multipliers of the products serve one clock in eight, one set could serve both chains (0.105 mm² less, some 0.005 back for a held sample and the selectors); the master's compare (about 0.13 mm²) could use the squarers, idle five clocks in eight.

**The refill.** 127 rotations, one a clock, on the present oscillator: 0.8 µs, 16 samples, in which it has its own sample to turn every eighth clock. The correlator takes a sample in eight clocks; it would have to take the refill's into its window without correlating. Neither is drawn.

**Not in it:** the selectors of the master's samples for the latch, the search and the decision, the refill's path into the correlator, detector B, the control.

**Open:** the price goes back to ADR 0013, as its amendment asks (Q45, the founder): 0.76 mm² by count with the products shared, 0.86 as drawn.

## 2026-12-31 — Open question 12: shorter long-training taps, frames and area (R0-19; approved 2027-01-01, Q47)

**With taps of 6 or 4 bits instead of 8 the receiver loses no more frames, and the front is 0.24 or 0.37 mm² smaller. Below 7 bits the G2 rule on the start of a packet is broken**, so the width needed a decision on that rule: the next entry.

**Frames** (`rxper taps 3000`: twelve points, 36 000 paired frames, AWGN and TGn B, D, E, 6, 18 and 54 Mb/s, 0 to 45 dB):

| Taps | lost where 8 bits decode | decoded where 8 bits lose | largest shift of the start |
|---|---|---|---|
| 6 bits | 0 | 1 | 2 samples |
| 5 bits | 0 | 2 | 2 |
| 4 bits | 0 | 4 | 2 |
| 3 bits | 4 | 7 | 64 |

**False acquisitions** (`rxper tapsfa 40000`): none at any width on noise under a quarter of the threshold, on short training symbols with noise behind them, or with a random symbol sent twice. With a tone behind them, of 40 000: 213 at 8 bits, 242 at 6, 170 at 5, 177 at 4, 709 at 3.

**The G2 rule: the same start as the float receiver's in 99.9 % of the frames.** `rxfront g2joint 3000`, 11 995 paired frames, 12 allowed: 8 bits differ in 12 (the front has changed since 2026-11-18, when it was 5), 7 bits in 8, **6 bits in 21**. All by one sample. The smaller test in CI (1 500 frames) passes at 6 bits and refuses 4 (7 differ).

**Area** of the front, synthesis only, IHP SG13G2 (runs `fr6`, `fr9`, `fr7`; the RTL of `245eb30`):

| Taps | front | search's correlator | decision's correlator |
|---|---|---|---|
| 8 bits | 3.912 mm² | 0.581 | 0.653 |
| 6 bits | 3.674 | 0.509 | 0.522 |
| 4 bits | 3.541 | 0.467 | 0.458 |

**G3 at 6 bits:** `ltf_corr`, `search`, `search_alone`, `decide`, `decide_t1`, `front`, `handoff`, `handoff_n`, `rx_top`, `rx_top_n` 0 mismatches. One scene of `decide.txt` needed a longer search by its generator (a burst's length varies with the seed now).

## 2027-01-01 — The G2 rule on the start changed, taps of 6 bits (R0-19; the founder's yes to Q47)

**Approved by the founder with its exception, its tolerance and its price, as they stand below (2027-01-01, PR #319).**

**The rule now:** the start within two samples of the float receiver's, and no more frames lost than before the change, with taps of 8 bits. It was: the same start in 99.9 % of the frames. The old rule counted shifts of one sample, which cost nothing behind a guard interval of 16; the new one counts what they do.

**Where it is checked**
- `fixed_point_meets_the_g2_budget_on_frames` and `rxfront g2joint`: every start within two samples, on the scenes of the G2 budget. `g2joint 3000` at 6 bits: 21 of 11 995 starts differ, all by one sample; passes.
- `the_fixed_front_loses_no_more_frames_than_with_taps_of_eight_bits` (new, `crates/radio-phy/tests/g2_rx_front.rs`): 4 000 whole frames at four points of TGn B, D and E near the decoder's limit, the front as it is against the same front with taps of 8 bits. A frame not acquired is a lost one. Against the float front besides: another start in one frame of a hundred at most, nine frames missed at most.

`cargo test -p radio-phy --test g2_rx_front -- --nocapture the_fixed_front_loses`:

| The front | acquired | other than with 8 bits | lost anew / gained | other start than float | missed | |
|---|---|---|---|---|---|---|
| 6 bits | 3 907 | 6 | 0 / 0 | 6 | 0 | passes |
| 3 bits | 3 904 | 50 | 1 / 0 | 49 | 3 | refused: starts |
| both widths two samples early | 3 907 | 6 | 0 / 0 | 3 893 | 0 | refused: starts |
| both widths miss one frame in twenty | 3 701 | 5 | 0 / 0 | 5 | 205 | refused: missed |

Before the two bounds against the float front were added: 2 bits lost 6 and gained 2, five starts wrong, refused; 6 bits two samples late (8 bits as they are) lost 22 and gained 15, four starts wrong, refused; 6 bits missing one frame in twenty lost 190, refused.

**What the test can see.** The frames lost anew may outnumber the gained ones by three standard deviations of their sum: ten lost and none gained are refused, nine are not. Where frames also flip the other way it takes more: 25 lost and 8 gained pass (the start one sample late, run by the reviewer). So a loss of about 0.5 % of the frames near the limit is caught reliably only when few flip. A fault both widths share cancels there; the two bounds against the float front are for that.

An independent review found the test's first form decided by one frame, and its second blind to what both widths share. `rxper taps 3000` is the larger measurement and only prints: 6 bits lost none of 36 000.

**An exception to the two samples, where the float receiver is the one in error.** TGn B at 5 dB, one frame: the float front starts 67 samples early, the integer one does not; the same with taps of 6, 8 and 10 bits. So on these harder frames a start further than two samples from the float one has to lie within two samples of the true beginning. On the scenes of the budget there is no such exception.

**The price: more false acquisitions on a tone.** `rxper tapsfa 40000`, short training symbols with a tone behind them: 242 with 6 bits against 213 with 8. The streams are the same, 53 are declared only with 6 bits and 24 only with 8, 3.3 standard deviations: a real rise, by a seventh. On noise and on a random symbol sent twice there are none at either width.

**RTL:** the widths follow `TAP_BITS`; the product by the taps' energy in `rx_decide` takes its width from the constant now, 15 bits instead of 20; `decide` and lint pass.

**ADR 0011:** the correlators' products are 14 × 6 and 13 × 6 bits now, under the width from which a module is a duty. They stay `smul_alone`, because the blocks are written for any `TAP_BITS` and from 8 bits on the rule asks for it. No path was measured without them, so the ADR has an amendment of this date for it, approved by the founder.

The area runs of the entry above are of `245eb30`, in main as `5848b25` (#311). The front's RTL has changed since (#314, #317), so the 0.24 mm² is a difference measured there.

## 2027-01-01 — A trial: the latch's delay line read at an event only (R0-19, Q48; branch `r0-19-latch-event`, not to be merged without the founder's word)

**What:** `rx_latch` read its memory four times every sample, for a sum that only a detection event uses. Here the four reads begin at the event. The request to the CORDIC goes out 5 clocks after the event instead of in its cycle.

**The contract, D·R ≥ 31 instead of 26.** `make -C hw latch`: 0 mismatches at 31/3 clocks a sample with D = 3 and at 31/4 with D = 4; at 30/3 and 30/4 the contract's check stops the simulation. The schedule in use, D = 4 at R = 8, keeps 1 clock of 32, where it had 6.

**The decision.** A latch's request now falls on the decision's own at the default back-off (w = 12) in an even stream: the decision then takes 369 clocks instead of 368, of 460. The model's schedule has the 5 clocks as `latch_latency`; `g2_rx_decision` passes.

**Gates** (at `798c05a`): `latch`, `search`, `front`, `handoff`, `decide` 0 mismatches. The first `decide` run, on vectors of the old schedule, differed in 6 cycles by one, the results' values agreeing; with the schedule in the model the vectors were made anew.

**The rhythm of `tb_decide` changed.** With idle clocks all along the segment a coarse request at w = 12 could not meet a latch's any more: they have to be 128 clocks apart, and 15 samples take 125 to 127, 16 at least 133. So every other 128 samples come evenly now (`decide_idle` in `rvec`, the same in the bench), and the gate asks for the meeting as before.

**Mutants, both refused by `latch` and by `decide`:** the older word read one sample off; the request a clock early.

**The netlist** of the whole with it (`gd33`, source `798c05a`): `rx_top` 0 mismatches on 92 816 samples, 10.908 mm² by synthesis against `gd32`'s 10.970, which was main before the taps of 6 bits.

**Power, measured on a layout: some 3 mW less whenever samples come.** `co60` is `co57`'s set-up, blocks and seed with this netlist (`cp46`, 55 %); powers from recorded switching, 0 wrong outputs in both (`ctsx/wp61`, `ctsx/wp64`):

| | `co57` | `co60` | |
|---|---|---|---|
| The latch's memory, samples coming | 4.32 mW | 1.44 | **−2.88** |
| All SRAMs of the top: 54 Mb/s, 6 Mb/s, noise | 19.8, 17.2, 14.6 mW | 16.9, 14.3, 11.7 | −2.9 |
| The whole, 54 Mb/s | 136.3 mW | 132.3 | −4.0 |
| The whole, 6 Mb/s | 94.8 mW | 90.9 | −3.9 |
| The whole, noise | 54.6 mW | 51.3 | −3.3 |
| The whole, clock only | 17.1 mW | 17.5 | +0.4 |
| Setup, typical corner | +0.18 ns | +0.35 | |
| Die | 16.75 mm² | 17.04 | |

The memory's 2.88 mW is the change's own: 4.3 mW for two writes and four reads a sample, 1.4 for the writes. The whole's differences are not a clean before and after: the two netlists (`gd30` of `9e4e463`, `gd33` of `798c05a`) also differ in the chip's reset registers (`rx_all.sv`: three instead of one) and in the placement script, and the placement came out another. Both are from before the taps of 6 bits; `rx_latch`'s logic is the same after them, so the memory's figure stands. The die follows the netlist's area by synthesis, 10.746 mm² for `co57`'s and 10.908 for this; between `gd32` and this one, which differ in the latch alone, it is 0.06 mm² the other way. `co60` has no routing violation, one antenna left, hold +0.38, +0.24, +0.55 ns (typical, fast, slow), a supply drop of 0.18 %.

**After the rebase onto the taps of 6 bits** (`4ba0db9`): the vectors made anew, `decide` and `latch` 0 mismatches.

**A hole in the gate, found by the independent review (2027-01-02) and closed.** The request now comes out of the read's own registers, so their reset matters. `tb_latch` reset the chain 15 clocks or more after an event, when the read is over: with the reset of `rs` taken out, or that of the flags behind it, `latch` and `decide` passed. The bench now runs the start of each segment with an event again behind a reset at each of the 32 clocks after that event's sample. `make -C hw latch`: 0 mismatches in all seven runs; at R = 31/3, D = 3, the first, the mutant without `rs`'s reset gives 2 071 and the one without the flags' 1 014. The review found no fault in the block or the schedule.

`scripts/check.sh` at `da2046d`: all gates green.
