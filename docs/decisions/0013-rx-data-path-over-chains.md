# ADR 0013 — The data path over one to eight chains: a slice per chain up to the products, one back half

Status: **accepted** (the founder, 2026-12-15: option A as proposed; proposed by Claude the same day) · **amended**
2026-12-22 by two searching chains and the stronger as the master (Q26; the amendment below, its text
approved by the founder on 2026-12-23) · **amended** 2026-12-30: which of the two is the master (Q43,
the last amendment below) · settles the item
"More than one chain (ADR 0009, R0-17): one data path per chain up to the equaliser, or
shared; combining" in ADR 0010's Open list · amends nothing decided.

## In plain words

The receiver must combine one to eight antennas (ADR 0009). The arithmetic is decided and
modelled (`rx_ofdm_fixed`, G2 in `docs/gates/rx_ofdm.md`, 2026-12-15: ≤ 0.09 dB lost in
PER over 1 to 8 chains). What is open is how much of the hardware is copied per antenna.

- **Decided:** each antenna gets its own copy of the front of the data path — the FFT, the
  channel estimate's memory and the product Z·H* — and one shared back half does the
  combining, the phase tracking, the demapper and the decoder.
- **Why:** sharing one FFT between antennas is cheaper in area, but from three antennas on
  it falls behind the air, and from two it eats into the 16 µs SIFS deadline.
- **Price:** about 0.5 to 0.65 mm² of cells per antenna beyond the first (a rough estimate,
  ±40 %, as ADR 0010's area table): eight antennas ≈ 4 to 5 mm² of slices.
- **Reversible:** the slice is one module instantiated N times (a build parameter); two
  antennas per FFT can be added later as an area option without changing the arithmetic.

## Context

Notation as ADR 0010: R = 8 clocks a sample (160 MHz at 20 MS/s), a symbol 80 samples,
**640 clocks of air time**. ADR 0010, decision 3: one data path takes one symbol after
another at **215 to 280 clocks a symbol** (2.3 to 3 times real time), of which the
transform is 96 clocks and the 52 products one a clock; its verdict on SIGNAL comes about
650 clocks after the declaration's tick and leaves **about 9 µs of the SIFS** for the
radio's delay, its turn-around and our transmit chain.

The model over N chains on T transceivers (`symbol_soft_link`, G0 2026-12-15):
- **per chain**, every symbol: the window, the transform, u_i(k) = Z_i(k)·Hs_i*(k) over the 52
  used bins; once a packet: Hs_i from T1 + T2 and |Hs_i|²;
- **per transceiver**: u_t = Σ_{i∈t} u_i at full width then the shift, the pilots p_t, the
  angle φ_t (one CORDIC angle), the rotation of u_t by −(φ_t + k·θ);
- **per link**: g = Σ_i |Hs_i|² and its shift, Σg, the tracker (pair products summed over
  t), the sum v = Σ_t rotated u_t, the demapper, the soft scale, the decoder.

Every chain of a link is sampled together (one window position, ADR 0009 and the founder's
decision of 2026-12-14 on one shared reference clock), so N streams arrive in lockstep.

## The options, counted

| | A: a slice per chain (accepted) | B: one data path, chains in turn | C: one FFT per two chains |
|---|---|---|---|
| per symbol | 215–280 + 18·(T−1) + 52·(T−1) clocks (the back half's CORDIC and rotator shared over T) | 96·N + 52·N + ≈ 100 | 2·148 + ≈ 100 + the back half's T terms |
| real time (640) at N = 8, T = 4 | ≈ 425 to 490: **holds** | ≈ 1280: **fails** (holds to N = 3) | ≈ 600: holds, no margin |
| verdict on SIGNAL, extra latency | ≈ +54 clocks (T − 1 angles), **+0.3 µs** | (N − 1)·(3·96 + 2·52) ≈ +390 clocks a chain: **+2.4 µs at N = 2**, +17 µs at 8 | +2.4 µs (any N) |
| area beyond one chain | N − 1 slices of ≈ 0.5–0.65 mm²: **≈ 3.5–4.6 mm² at N = 8** | ≈ 0 (the stores grow: N channel estimates) | ≈ half of A's transforms: ≈ 2.5–3.4 mm² at 8 |
| ADR 0009's clock gating of unused chains | per slice | none needed | per pair |

The slice's area: `fft64` ≈ 0.25, the channel store (52 × 34 bits Hs, 52 × 16 bits |Hs|²)
≈ 0.1–0.25 as macros or flip-flops, one 16 × 17 complex product ≈ 0.1, the window reader and
control ≈ 0.05 (ADR 0010's area table; none of it through the flow yet).

B is what one would build for two antennas and nothing more; it fails the pool of eight.
C saves about a quarter of A's slices and costs 2.4 µs of the 9 µs left before the SIFS
deadline, which the radio's delay and turn-around, unknown until R1, may need.

## Decision

1. **A slice per chain** (`rx_slice`, a new top of existing blocks): the window reader over
   its own stream (the link's window position, so all slices move together), `fft64`, the
   channel's per-chain part (Hs_i, |Hs_i|² at full width, the pilots' gains per chain), and
   the product u_i(k) at full width. N slices, N a build parameter (1 to 8); each slice
   clock-gated through the `hw/rtl/lib/` wrapper when its chain is not in use (ADR 0009).
2. **One back half per link** in lockstep with its slices: the per-transceiver sums Σ_{i∈t}
   (adder trees on the slices' outputs, the transceiver map a register), the gain's sum and
   the packet's shift, the tracker's constants (widths of the G0 of 2026-12-15 in `rx_ofdm.md`: S²·D up to ≈ 119 bits for
   T > 1, sequential on the one divider, once a packet), **one iterative CORDIC and one
   rotator taken in turn over the T transceivers**, the sum v, the demapper, the soft scale,
   the deinterleaver and the Viterbi decoder, all as in ADR 0010.
3. **One transceiver of one chain is today's path to the bit and to the cycle**: with N = 1
   the slice and the back half are `rx_channel`, `rx_symbol`, `rx_track` as they are, and
   their committed vectors and G3 gates stand. The splits are made so that this holds.
4. **Gates, in this order** (G0 of each in `docs/gates/`): `rx_channel` split into its
   per-chain part and the link's sum and shift (G3 at N = 1 unchanged, a new chain bench at
   N = 2, 4, 8 against `estimate_link_fixed`); `rx_symbol` with the per-transceiver sums, φ_t
   and the rotation in turn (against `symbol_soft_link`); `rx_track` with the summed pair
   products and the T > 1 constants (against `link_tracker_constants`); then the slice and
   the back half together on whole packets from `decode_ppdu_link`.
5. **Two chains per FFT (C) is left as a later area option**, a parameter of the slice,
   to be taken only if the radio's turn-around, measured at R1, leaves the 2.4 µs.

## Consequences

- ADR 0010, Open: the "more than one chain" item is settled by this one.
- ADR 0008's area target (2.5 mm² for the front, per chain) and ADR 0010's data path (≈ 1.5
  to 2.0 mm²) gain ≈ 0.5 to 0.65 mm² a chain beyond the first; for eight chains the receiver's
  digital part is of the order of 8 × (front + slice) + one back half — the number the
  prototype's FPGA and the ASIC's area budget have to carry, to be measured through the flow
  with the first slice.
- The front (`rx_front` with its hand-off) is per chain already; one front per chain feeds one
  slice. Which front's acquisition places the link's window (one master chain, or the first to
  acquire) is the front's question, not this ADR's; until it is settled the benches give the
  window as the model does (known `fft_start`).
- Antenna selection (ADR 0009: more antennas than chains, chosen by the MAC) is in front of
  the slices and does not change them.

## Notes, 2026-12-17 (the founder's answers to Q11, Q12 and Q13)

- **One rotator taken in turn stays (Q11).** The table above undercounts it: with one rotator
  over the T transceivers, SIGNAL's soft pass also waits 48·(T − 1) clocks, so the latency to
  SIGNAL's verdict is about +1.2 µs at T = 4, not +0.3 µs (option C: +2.4 µs). The SIFS margin
  goes from about 9 to about 7.8 µs; real time holds to T = 6, and the prototype needs T ≤ 4.
  A rotator per transceiver (about +0.3 µs) is revisited only if the radio's turn-around,
  measured at R1, needs the 0.9 µs.
- **One master chain, chain 0, places the link's window (Q12).** Its front's acquisition places
  the window for every slice, and its carrier estimate drives every chain's rotator (one
  reference clock, so one offset, ADR 0009). The other fronts keep their DC removal and their
  rotator and follow chain 0's hand-off. The MAC puts its chosen antenna on chain 0. The cost:
  a packet chain 0 misses is lost though another chain might have caught it; the first chain
  to acquire as the packet's master (an arbiter and a mux of the metadata) can be added later.
- **The area is accepted as measured (Q13).** The probe of 2026-12-16 (`silicon_probe.md`,
  #182) gave about 1.0 mm² a chain, about twice this ADR's estimate. A slice per chain stays
  for the gates and the FPGA prototype; two chains per FFT (option C, decision 5) becomes an
  R1 area item, to be taken before any MPW.

## Amendment, 2026-12-22: two chains search, and the stronger of them is the master (Q26)

**In plain words.** One antenna alone finds packets today (Q12), so a packet is lost when that
antenna fades, although the others hear it. In a receiver of four or more antennas two of them
now search together, and the packet is taken from the one that hears it better. The drone and
the dock are to have four (`ROADMAP.md`). Receivers of one or two antennas stay as they are.

This replaces the first text of this amendment (the sum over up to four chains, chain 0 always
the master), which the founder had tied to two model runs. They were done on 2026-12-22 and
showed something cheaper and better.

**Evidence** (`docs/gates/rx_front.md`, 2026-12-22, two R0-17 entries; the closed loop with the
integer data path, four chains, detector B on, 4000 frames a point):

| Frames decoded, 6 Mb/s, TGn D | −2 dB | −1 dB | 0 dB | 2 dB |
|---|---|---|---|---|
| chain 0 searches and is the master (Q12) | 0.247 | 0.412 | 0.635 | 0.869 |
| the sum over four chains, chain 0 the master | 0.306 | 0.505 | 0.724 | 0.928 |
| **the sum over two, the stronger the master** | **0.345** | **0.561** | **0.774** | **0.962** |
| the sum over four, the strongest the master | 0.369 | 0.595 | 0.802 | 0.973 |
| a perfect front (1000 frames) | 0.362 | 0.586 | 0.827 | 0.972 |

- In AWGN nothing changes: the shipped front is within 0.03 of a perfect one there.
- False events on noise stay within the budget (16 in 8·10⁸ samples for detector A over two
  chains, 20 allowed), and behind the AGC's gain steps there are no more than with one chain.
- The choice without the sum gives nothing: the packet has to be seen first.
- **The gain is for four chains combined, at the lowest rate:** 1.4 dB at 10 % of frames lost. A
  receiver with only two chains gains 0.2 dB (at 0 dB 0.334 to 0.365, a perfect front 0.368). At
  24 Mb/s with 1000 octets the sum gains nothing over four chains: the search is not the limit there.

**Decision** (the founder agreed to the direction on 2026-12-22 and approved this text on
2026-12-23; it is built with the first receiver of four chains).
1. This holds for receivers of four or more chains; with one or two Q12's front stays. Three and
   eight chains were not run.
2. Detector A's C, P₁, P₂ and the rise's two sums are added over chains 0 and 1 before the one
   comparison, with θ² = 126/2¹⁰ and ρ = 1289/2¹⁰ (1 dB). One chain keeps 185/2¹⁰ and 2 dB.
3. (Replaced on 2026-12-30, the amendment below.) At an event the master becomes the chain of
   the two with the more power over the last 64 samples. The latch, the rotator, the LTF search and the decision read its samples. It stays
   while the search has a candidate or a decision is under way. **This changes Q12** (chain 0
   always the master).
4. Detector B, the hold and the rail check stay chain 0's (Q25, Q16). The hand-off is unchanged.
5. Chains beyond the second do not search.
6. The model is `FixedRxConfig::search_chains` = `master_chains` = 2; the RTL follows it bit for
   bit (ADR 0003), one chain staying a build parameter.

**Area.** About +0.45 mm² placed for the second searching chain (estimate of 2026-12-20), against
+1.4 mm² for four. Not in it, and not synthesised: a DC blocker for the second chain (0.022 mm² for one), a 64-sample
power sum for each of the two chains and their compare, the second history and the switches of
the master. The RTL's probe decides whether the price holds.

*(Note, 2026-12-31: a sketch by synthesis says about 0.86 mm², 0.76 by count with one set of product
multipliers for both chains (`docs/gates/rx_front.md`). The founder keeps the decision at that price,
Q45, the same day.)*

**To measure before or with the RTL.** Chains whose gains differ after an AGC step, chains with
unequal noise, the choice on longer frames and other rates, eight chains, Doppler.

**Not chosen.**
- The sum over four with chain 0 the master: dearer and worse.
- Sum and choice over four: 0.2 dB more (at 10 % of frames lost) for about 0.9 mm² more.
- Chain 0 alone: 1.4 dB worse than the proposal in fading.

**Reversible.** The number of searching chains is a build parameter; 1 is Q12's front. Nothing
is built before the first receiver of four chains.

## Amendment, 2026-12-30: the master is the cleanest of the chains whose level rose (Q43)

**In plain words.** Two antennas search together, and one of them leads. Until now the louder one
did. The louder one can be the one with more noise, and then packets are lost. Now the one with the
cleanest signal leads, among those whose level went up when the packet came. An antenna that hears
only a steady tone looks very clean, but its level did not go up. (Just after a start this does not hold
yet: see below.)

**This replaces point 3 of the amendment of 2026-12-22.** Its other points stay.

**Decision** (the founder agreed to the rule on 2026-12-30; built with the first receiver of four
chains).
1. A chain has risen when its own mean power over detector A's recent window is above 0 and at least
   3/2 of the mean over its reference window. Both sums are those of the detector's rise.
2. At an event the master becomes, of the two chains, one that has risen before one that has not, and
   between two that have the one with the larger detector A metric |C|²/(P₁·P₂); on a tie chain 0.
   A chain with P₁·P₂ = 0 has the metric 0. The compare is the exact one, |C₁|²·(P₁·P₂)₀ >
   |C₀|²·(P₁·P₂)₁, at full width; a shorter one needs the model changed first (ADR 0003).
   Where neither has risen the master stays as it is.
3. As before, the master stays while the search has a candidate or a decision is under way, and the
   latch, the rotator, the LTF search and the decision read its samples. **New:** when the master
   changes, the correlators' history is filled again. The order at the event's sample n is: choose
   the master, latch (the new step, from the new master's samples), refill. The refill takes the
   new master's 127 samples n−127 … n−1, sample k rotated with the new step at phase(n) −
   step·(n−k) modulo the accumulator, phase(n) being the oscillator's running phase. Sample n
   follows on the normal path and makes 128.
4. The model is `FixedRxConfig::master_by` = `MasterBy::MetricRisen` with `master_rebuild`. The
   model's default stays the power until the RTL of the four-chain receiver takes this rule.

**Evidence** (`docs/gates/rx_front.md`, the two R0-17 entries of 2026-12-30; `rxlink hard 2000`, four
chains, 6 Mb/s, TGn D, +2 dB):

| Frames decoded | chain 0 alone (Q12) | sum of two, chain 0 the master | the louder (2026-12-22) | **this rule** | a perfect front |
|---|---|---|---|---|---|
| all chains alike | 0.872 | 0.926 | 0.961 | 0.952 | 0.973 |
| chain 0's gain 12 dB down | 0.807 | 0.852 | 0.848 | 0.882 | 0.904 |
| chain 1 with 3 dB more noise | 0.813 | 0.849 | 0.793 | 0.842 | 0.900 |
| chain 1 with 6 dB more noise | 0.527 | 0.515 | 0.300 | 0.511 | 0.573 |
| chain 0 with 6 dB more noise | 0.188 | 0.311 | 0.340 | 0.493 | 0.577 |
| chain 0 dead | 0.000 | 0.000 | 0.814 | 0.800 | 0.876 |
| chain 0 hears only noise | 0.000 | 0.000 | 0.813 | 0.793 | 0.876 |
| chain 0 hears only a quiet tone | 0.000 | 0.000 | 0.814 | 0.799 | 0.876 |
| chain 0 hears only a loud tone | 0.000 | 0.000 | 0.029 | 0.300 | 0.447 |
| chain 1 hears only a loud tone | 0.450 | 0.358 | 0.031 | 0.354 | 0.485 |

- **Where only chain 1 is bad, not choosing at all is a little better:** with 6 dB more noise there
  chain 0 alone has 0.527 against this rule's 0.511. Which antenna goes bad is not known beforehand,
  and with chain 0 the bad one those two fronts decode 0 to 0.31 (12 dB of gain aside).
- The perfect front is no ceiling in the noise rows: the combining loses more there. With the noisy
  chain left out it has 0.891 and 0.875; the weights of R0-20 are for that. This rule was not run
  together with them.
- False events on noise are the same: 27 in 8·10⁸ samples for both rules, no acquisition.
- **What it costs** against the louder: up to 2 points where a chain is dead or hears only noise and
  at 20 m/s, up to 1 where all are alike, 1.6 with eight chains at −1 dB.

**What it does not solve.** A loud tone on a searching chain, near the packet's level. No rule tried
stands it. For the first 208 samples after a start every chain with power counts as risen, because the
reference window is still filling, and the tone gives the search a candidate before the packet comes,
which holds the master. The 0.354 with the tone on chain 1 is chain 0 kept, not a choice well made
(0.358 with chain 0 always the master). A gain step of the AGC on a tone's chain would count as a rise
too.

**Not known: the price in hardware.** It takes the place of "a 64-sample power sum for each of the two
chains and their compare" in the area list of 2026-12-22. Per chain the sums of the rise and of the
metric are to be kept, not only their total over the chains. The compare multiplies factors of up to 64
bits and has to end before the latch, which reads the new master; the refill is 127 rotations. Whether
the detector's and the oscillator's multipliers have the clocks for them is neither modelled nor
synthesised. The RTL's probe decides, and a price that does not hold comes back to this ADR.

**Not chosen.**
- The larger metric alone, first proposed on 2026-12-30 and withdrawn the same day: a chain that hears
  only a constant tone wins it, and nothing is decoded.
- The larger |C|: with 6 dB more noise behind (0.448 and 0.431), with 3 dB as good at +2 dB and a
  point behind at 0 dB.
- The larger rise alone: 2 to 4 points behind the metric with all chains alike (a run that was
  stopped there, not in the reports).

**Not measured:** AWGN, three chains, a gain step on a chain with a tone, a tone on top of a packet or
one that starts inside a frame, interference that comes and goes.

## Open

- What a chain that has not acquired does while chain 0 has (the front over N chains: an item
  for R0-17 or R0-08d).
- The channel store's form (macros or flip-flops) and with it the slice's area.
