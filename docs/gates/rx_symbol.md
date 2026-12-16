# Gate journal: `rx_symbol`

Block: per OFDM symbol, the products, the pilots for the tracker, the common phase, and the
soft pass (rotation, demapper, scale) — R0-09's data path, ADR 0010 decisions 1 and 6.2 ("the
products, rotation, demapper and scale"), with the data path's own iterative CORDIC. Model:
`radio_phy::rx_ofdm_fixed::{symbol_pilots, symbol_from_bins}` — `symbol_soft_fixed` after its
FFT and its tracker step, split out without a change of behaviour (every `radio-phy` test as
before; G1/G2 of the integer receiver in `docs/gates/rx_ofdm.md`). RTL: `hw/rtl/rx_symbol.sv`,
`hw/rtl/cordic_iter.sv`; gates `make -C hw rx_symbol`, `make -C hw cordic_iter`.

## 2026-11-24 · G0 · the specification and the architecture

**Two slots: decided by the founder, 2026-11-24** (the recommendation). `fft64` hands its bins
on without a stop; SIGNAL's bins can come before the channel is in (the products need Hs and
the shift), and the first data symbol's while SIGNAL is still being processed (its window is
known at the first beat, ADR 0010 decision 3). The alternative, one slot with the next window
held until the soft pass has read it, saves ~2 kbit of RAM but adds a rule to the reader and
the schedule and ~50 to 80 clocks a symbol while the history catches up.

### What the block computes (fixed by the model)

Per symbol, from its 64 bins Z (W = 16 bits, bin order) and the packet's channel (Hs, W + 2 = 18
bits a part; g, 15 bits; the shift, 0 … 19; n = bit length of Σg, 1 … 21):
- u(k) = Z(k)·Hs*(k) / 2^shift, half to even, saturated to U = 16 bits (the sum of two
  products: 35 bits).
- The pilots at −21, −7, 7, 21 (IEEE 802.11-2020 §17.3.5.9): u times the base sign {1, 1, 1, −1}
  times the polarity p_n (§17.3.5.10; n = 0 for SIGNAL, k + 1 for data symbol k, modulo 127).
  **U + 1 = 17 bits**: the sign of −2^15 is not saturated (the model keeps it whole).
- With the tracker's slope θ (P + 1 = 23 bits, saturated by the tracker): each pilot rotated by
  −c·θ through the front's rotator (the phase in P = 22 bits plus half a table step, the table's
  top L = 9 bits, Q = 11-bit values, the product (28 bits) narrowed by 10, half to even,
  saturated to 16); summed (18 bits); φ = the CORDIC's angle (A = 16 bits) · 2^(P − A).
  **Only θ's low P bits matter**: the phase is kept modulo 2^P (tested: θ and θ ± 2^P give the
  same symbol).
- The soft pass, data subcarriers −26 … 26: u rotated by −(φ + c·θ) as above; the demapper of
  each axis (−v; |v| − t_hi; ||v| − t_hi| − t_lo, t = g·κ / 2^10 half to even, κ = 324 for
  16-QAM's c = 2, 316 and 158 for 64-QAM's c = 4 and 2: 24-bit products, 15-bit thresholds);
  the values are 17 bits with |m| ≤ 2^15; each times the packet's quotient q (< 2^20) — 36 bits
  — then (|m|·q + 2^(down − 1)) >> down, down = n + F = 5 … 25, clipped to 127, the sign
  restored. N_BPSC values a subcarrier in on-air order (the deinterleaver is the next block).
- Only the default configuration is hardware: pilot and timing tracking on, soft 8 bits / clip
  3 (the model's other branches are for the float comparisons).

### The architecture

- **Two slots**, each a `ram_1w1r` 64 × 32: a symbol's 52 used bins are written to the empty
  slot as they come (the others ignored); the slots alternate. `bins_ok` tells the top level
  whether the next symbol's bins may come (the slot they would go to is empty or filling); a bin
  for a slot that is not stops simulation.
- **The products engine**, once a slot is full and `chan_valid` has come: 52 reads of Z (the
  slot) and Hs (the channel block's read port, a clock later) — the pilots first, then the data
  subcarriers — four real products (16 × 18), their sums, the shift (floor, half bit, sticky,
  even), the saturation, u written back in place. The pilots, their signs removed, go to the
  tracker with `pil_valid`.
- **The rotation engine**, symbol by symbol, once a slot's products are in and its θ has come
  (one θ may wait; θ is used in the cycle it comes): the four pilots read again, re-signed,
  rotated by −c·θ (c·θ: a 6-bit by 22-bit product modulo 2^P), summed, sent to the CORDIC
  (held until taken); φ from its angle; then, once the symbol's soft scale is in (SIGNAL: BPSK's;
  data: the data modulation's, which needs `mod_valid`), the soft pass — a subcarrier a clock:
  u and g read, the phase, the table (folded by quadrant), four products (17 × 11), the
  narrowing, two threshold products (15 × 9), the demapper, six |m|·q products (16 × 20), the
  rounding and clip — and the slot is empty after its 48th read. One rotator for the pilots and
  the data; the pipeline carries a tag (pilot, subcarrier, slot).
- **The CORDIC**: `cordic_iter`, the pipelined `cordic`'s arithmetic on one set of registers, a
  micro-rotation a clock (17 edges from input to angle, as the pipelined block's; a new input in
  the cycle the angle comes out: one every 18 clocks). The data path's only CORDIC (ADR 0010:
  the tracker's two angles a symbol and the common phase); its arbitration comes with the
  tracker. Gated on the CORDIC's own vectors.
- **Interfaces**: bins with valid and index (no ready: `bins_ok` is the top level's to obey);
  `chan_valid` with the shift and n; read ports to the channel block's Hs and g stores (a word a
  clock after the read, as `rx_channel` answers); `scale_valid` with a modulation's q (from
  `rx_channel`'s quotients), `mod_valid` with the data's modulation; `pil_valid` and four
  pilots out, θ in; the CORDIC's request and answer; `phi_valid`; `soft_valid` with the
  subcarrier's number, the modulation, the last flag and six 8-bit lanes (lanes N_BPSC … 5 are
  0). No ready on the soft values (a subcarrier a clock; the deinterleaver takes them). `drop`
  returns to a packet's start, both slots empty; the top level drops at every packet's end.

**Evidence** (`cargo test --release -p radio-phy --test g0_rx_symbol`, 5 tests green): a
register-for-register model of this architecture (`tests/g0_rx_symbol.rs`) against the model
on 816 symbols on channels of one to eight taps at 2^0 … 2^16 (64-QAM-like points through the
channel, a common phase and a slope, noise; every modulation), 1500 symbols at the inputs'
limits (Hs, g, shift, Σg anywhere in their formats, random bins, θ at both rails and random),
and the rails (every bin and Hs at −2^15 / −2^17 and the other corners, shifts 0, 1 and 19, Σg
1 and 2^21 − 1, θ 0 and ±2^22, polarity +1 and −1, every modulation). Every width above is
asserted on every case; equal on all. θ modulo 2^P: 50 cases. Mutations of the architecture
model (no saturation of u, no half step, a truncating soft rounding, no clip, truncated
thresholds, the pilots' sign not removed, ||m1|| for |m1|, no saturation after the rotation,
φ widened by 5, θ kept in 21 bits, φ + c·θ for φ − c·θ, m1 = v − t for |v| − t, the polarity
index off by one, Z·Hs for Z·Hs*): **14 of 14 fail**.

**Not decided here** (with the top level, ADR 0010 6.2): the schedule model (`radio_phy::rx_data`)
keeps its allowances — products 3, rotator 4, demap 9, CORDIC 18 — until it is restated (the
RTL below, in edges after the last of each event's triggers: pilots 9, φ's request 10, φ 18
after the CORDIC takes it, the first soft value 8); the reader's rule that the next window waits for `bins_ok`
(by the schedule's margins it never waits, but nothing structural guarantees it); the tracker's
pair products (the schedule put them on the products unit; here the tracker gets the pilots);
the CORDIC's arbitration between the tracker and this block.

## 2026-11-24 · G3 · `hw/rtl/rx_symbol.sv` and `hw/rtl/cordic_iter.sv`

**`make -C hw cordic_iter`**: the CORDIC's vectors (`hw/vectors/cordic.txt`, 6196 inputs,
`cordic_angle`), one input at a time — in the cycle the previous angle comes out (every third),
or after a gap of one to three clocks — every 50th aborted at a random edge in flight (by reset
every 150th), `busy` checked high until the angle and low with it, the angle's edge checked.
`cordic_iter G3: 6196 cases, 6073 outputs, 123 aborted, 2066 back to back, 0 mismatches` — PASS.

**`make -C hw rx_symbol`**: `symbol_chain` (the block and `cordic_iter` on one drop) against
`hw/vectors/rx_symbol.txt` (`rvec rx_symbol`: 127 packets, 437 symbols — 68 channels through
the model's estimate at every level and modulation, 48 at the inputs' limits (θ at both rails in
half of them), 10 at the rails (shift 0 and 19, Σg 1 and 2^21 − 1), one of 131 symbols past the
polarity sequence's period; constants in the generated `rtl/gen/rx_symbol_pkg.sv`,
`rvec rx-symbol-pkg`, whose polarity sequence begins 1, 1, 1, 1, −1, −1, −1, 1 as §17.3.5.10
prints it). The bench is the block's surroundings: the channel's stores (a word a clock after
the read, random words on a cycle without one), the tracker (θ after the symbol's pilots, in
order; SIGNAL's at any time, also before its bins), the quotients and the modulation at random
times from `chan_valid` on (late enough that the soft pass waits, 88 times), the FFT (a symbol's
64 bins in a random order, a bin a clock, every 8 clocks or random gaps per packet; the next
symbol's first bin only on `bins_ok`, which held them 14 489 times). Two passes; packets dropped
at their end; one in five aborted at a random edge (one in four of those by reset), nothing may
come out after it, half replayed at once. Every pilot, φ and soft value (and the unused lanes'
zeros, `soft_j`, `soft_last`, `soft_mod`) against the model; **every event's edge** against the
latencies in the block's header (pilots 9, φ's request 10, φ 18 after the CORDIC took it, the
first soft value 8, then one a clock). Registers start random (`+verilator+rand+reset+2`).

The CORDIC's arbiter is the bench's too (`cordic_hold`: half the requests wait 1 to 30
clocks, as when the tracker has it), and one aborted packet in three is aborted in the third
clock a request waits.

`rx_symbol G3: 127 packets x 2 passes, 237 completed, 833 symbols, 870 pilots, 848 phases, 40577
soft subcarriers, 36 aborts (13 resets, 19 replayed), 16032 bins held, 78 scales late, 157
SIGNAL thetas before the pilots, 428 CORDIC requests held (11 aborted waiting), 273936 edges, 0
mismatches` — PASS. Lint clean (`make -C hw lint`). Commit 18fa0d3, `scripts/check.sh` all green.

**A defect the gate found in the first run**: every 16- and 64-QAM threshold was 0. Both
`rx_channel_pkg` (the tracker's K = 16) and `rx_symbol_pkg` declared `K_FRAC`; `rx_symbol`
imports both, and Verilator resolved the name to the first import's without a warning (the
standard makes it an error). The constants are now `KAPPA_BITS`/`KAPPA_FRAC`, and a test of
`rvec` (`generated_packages_declare_distinct_names`) fails when two generated packages declare
one name differently (it fails on the old name).

**Mutations** (each on a private copy of `hw/`, the full gate). `cordic_iter` (its own gate):
the iteration count, the half turn, the drop, `busy`, the sign test of y, the shift of x, the
zero flag, the counter's start — **8 of 8 fail**. `rx_symbol`, the final run on the final bench:
the products' rounding (round to odd) and saturation, the product's sign, the pilots' base sign
(as written and as re-read), the polarity's wrap at 127, the half table step, the phase's sign,
φ in the pilots' phase, the quadrant fold, the rotation's sign, the second fold, the lanes'
order, the soft rounding, the clip (at 126), n + F − 1, the scale's three waits (q of the
modulation, `mod_ok`, BPSK's q standing in), SIGNAL's modulation, θ's bypass and buffer, the
pilots' count, the sum's reset, the slot emptied, every reset of a drop (slots, stage valid,
`p_wait`, the channel, the scales, the modulation, θ, the first symbol, the fill count, the
polarity, the engine, the CORDIC request), the slot of the store's word (`rsel` for the
pipeline's tag: only the last subcarrier differs), the products' order, the Hs and g addresses,
`bins_ok`, the last product, `pil_valid` a product early, the soft pass's length, the second
threshold's constant, `soft_last`, `p_wait` never set, SIGNAL's flag, the request not cleared
when taken, the pilots' imaginary sign; and two checks of the new assertions (a bench giving θ
a cycle before its pilots' `pil_valid`; a shift bound of 2) — **53 of 54 fail**.

How the bench got there: the first run, 50 of 51 failed, seven of them only by a lint warning
(each rewritten as a twin that compiles and fails in simulation, all seven now fail). The one
that passed: **the CORDIC request not cleared by a drop** — the bench's CORDIC was always free,
so a request lived one clock and no abort met it. The bench got the arbiter (`cordic_hold`) and
the abort while a request waits; it fails now. **Equivalent, argued and found by the review**:
`th_cur` taken from θ's input whenever θ comes, instead of from the buffer when one waits —
different only when a data symbol's θ comes in the cycle the previous symbol takes its buffered
θ, which needs θ before its own pilots; the header now forbids that and an assertion stops
simulation on it (its check above fails).

### The review (fresh agent, 2026-11-24)

It reran every gate, regenerated the vectors and the package byte for byte, rebuilt every width
and bound by hand (none can overflow on the inputs' formats; the products' narrowing is exact
for every shift up to 31), the rounding at each step against the model, the phase modulo 2^P,
the polarity sequence against the scrambler and the standard, the lanes' order, the slots'
collisions, the θ buffer, every latency of the header by its own count, and killed ten mutants
of its own. **No defect in the RTL.** It found, and this entry fixed:
- the G3 evidence above was from the bench before the CORDIC's arbiter and had no commit: now
  the current output, the commit below;
- one order of θ the header allowed and the bench never drove (the equivalent mutant above):
  now forbidden and asserted;
- no G3 mutation record: above;
- "Not decided here" counted the offsets from the engines' start instead of the triggers: fixed;
- **the package test let a name appear twice with the same declaration** — still ambiguous
  under IEEE 1800, and `W_BITS` was in both `fft64_rom_pkg` and `rx_channel_pkg`: the test now
  refuses every duplicate, and the FFT's width is `FFT_W_BITS` (`fft64` gate rerun: 0
  mismatches);
- `SOFT_BITS` and `SQ_BITS` were written as numbers in the generator: now derived (soft_max,
  2·A); the input ranges (`chan_shift` ≤ 19, n in 1 … 21) are asserted; the header says the
  CORDIC's answer must be routed by the arbiter (it carries no tag).

## 2026-11-25 · G3 · the slot's and Hs's reads registered (the founder's choice)

**Why.** With the stores built as the PDK's two-port SRAM macros (`silicon_probe.md`,
2026-11-25), a macro's read takes 3.22 ns. This block multiplied the slot's and `Hs`'s words
in the cycle after the read, as `ram_1w1r`'s latency of 1 allows, and that path missed
160 MHz by 3.29 ns. The founder chose on 2026-11-25 to register those two reads here,
rather than lengthen every store's read.

**What changed.** A stage `pq` holds Z and Hs between the read and the four products. The
products pipeline is one edge longer, so **pil_valid comes 10 edges after its triggers**
(it was 9). Every other latency in the header is counted from pil_valid or from the last
product written, so it moves with it. Values are unchanged.

| Gate | Command | Result |
|---|---|---|
| G3 | `make -C hw rx_symbol` (`kPil` 10) | 127 packets × 2 passes, 821 symbols, 40 462 soft subcarriers, 0 mismatches |
| The data path | `make -C hw rx_data` on regenerated vectors | 58 runs, 0 mismatches |

**Mutants**, each in a private copy:
- The first three made a signal unused and died only at lint (`-Wall`): pq bypassed in the
  valid chain, bypassed in the index chain, and `hs_rdata_re` replaced by `_im`.
- With `UNUSEDSIGNAL` off in that copy, the gate itself kills each of these:

| Mutant | Mismatches |
|---|---|
| `pq_v` from the issue (data a cycle late) | 1 |
| `pq_k` from the issue counter | 4108 |
| Z's I and Q swapped into `pq` | 72 382 |

## 2026-11-27 · G3 · the six |m|·q products in modules of their own (no change of function)

Through the open flow with the stores as SRAM macros, once `rx_channel`'s products were
mapped by themselves, the one endpoint short of 160 MHz was this block's `r5_m` →
`r6_mag` (−0.12 ns; `silicon_probe.md`, 2026-11-27, the second entry). Stage r6's six
products are now instances of `hw/rtl/lib/absmul_alone.sv` (`y = |m| · q`, kept as a module
through synthesis); the bound on |m| (≤ 2^(U−1), G0) is unchanged and stated at the
instances. Nothing else changed: no latency, no width. At branch commit 8f9cbb8:

| Gate | Command | Result |
|---|---|---|
| G3 | `make -C hw rx_symbol` | 127 packets × 2 passes, 821 symbols, 40 462 soft subcarriers, 0 mismatches |
| G3 | `make -C hw rx_data` | 58 runs, 590 038 cycles, 189 793 beats, 0 mismatches |
| lint | `make -C hw lint` | clean |

**Mutants**, each restored by copy; each fails `make -C hw rx_symbol`:
- `absmul_alone`: `~m` for `−m` (the magnitude one short for a negative value);
- `absmul_alone`: `q >> 1` for `q`;
- `rx_symbol`: the six instances fed `r5_m` in reverse order.

## 2026-11-29 · G3 · the rotation's sums and their narrowing, each mapped by itself

For the silicon probe (`silicon_probe.md`, this date, second entry: inside the flattened
`rx_handoff` with `rx_data` the path `r3_ii` → `r4_re` missed 160 MHz in two placement
seeds of five, about 35 cells and 6.2 ns with no repair buffer on it). No change of
function, model, schedule or vectors: `rr − ii` and `ri + ir` with their `round_sat` to U
bits are two instances of the new `hw/rtl/lib/addround_alone.sv` (`round_sat(a ± b)`, the
sum modulo 2^W as before, kept as a module through synthesis). `hw/Makefile`,
`tools/syn/ihp_sg13g2/blocks.sh` and `rx_data_sram.mk` list it beside `rx_symbol.sv`.

**Gates** (working tree on d34f836 plus this change): `make -C hw rx_symbol`: 127 packets
× 2 passes, 40 462 soft subcarriers, 326 661 edges, 0 mismatches; `make -C hw rx_data`: 58
runs, 590 038 cycles, 189 793 beats, 0 mismatches; `make -C hw lint` clean.

**Mutants** (each on a private copy of `hw/`, each fails `make -C hw rx_symbol`): `u_rv_re`
as a sum (65 832 mismatches); `u_rv_im` as a difference (64 150); the module's shift one
more (64 743); the module's difference as `b − a` (70 393). A fifth, `u_rv_im` taking
`r3_rr` for `r3_ir`, does not pass lint (`r3_ir` unused) and so was not simulated.

**Not shown here:** whether it closes the path. Runs `HH1`, `HH3`, `HH4`, `HH5` (seeds 1,
3, 4, 5) were started on the server with this tree; their result goes to
`silicon_probe.md`.

## 2026-11-29 · G3 · the remaining products, each mapped by itself (ADR 0011)

Under ADR 0011 (the founder, 2026-11-29: wide adds and products as instances of the
`*_alone` modules of `hw/rtl/lib/`, so that the open flow's synthesis maps each by
itself). No change of function, model, schedule or vectors. `hw/Makefile` names the four
modules once (`ALONE`) for every block that uses them. Working tree on b1533bf (the
branch of PR #104 before its squash into 5021747; `hw/` equal to it but for one comment
line) plus the sweep; `make -C hw lint` clean. Mutants each on a private copy of `hw/`.

`rx_symbol`: the four products of Z·Hs* (`u_p2_*`, 16 × 18 signed) and the rotation's
four (`u_r3_rr` … `u_r3_ir`, 17 × 11 signed) are `smul_alone`; the two thresholds g·κ
(`u_r3_thi`, `u_r3_tlo`, 15 × 9 unsigned) are `mul_alone`. `c_theta` (a 6-bit factor)
stays as it is: under the rule's width.

**Gates:** `make -C hw rx_symbol`: 127 packets × 2 passes, 326 661 edges, 0 mismatches;
`make -C hw rx_data`: 58 runs, 590 038 cycles, 0 mismatches.

**Mutants** (each fails `make -C hw rx_symbol`): `u_p2_rr` with `pq_him` (67 181
mismatches); `u_p2_ir` with `pq_zre` (66 628); `u_r3_rr` with `r2_ci` (67 907);
`u_r3_ir` with `r2_are` (61 335); `u_r3_thi` with κ_lo (31 974); `u_r3_tlo` with κ_hi
(4194); `r3_tlo` one threshold step up (294). **One passes:** `r3_tlo` plus one unit of
the product's last place, below the rounding (0 mismatches): the vectors hold no
g·κ_lo within one unit of a rounding tie. Not an equivalent mutant; the gate does not
bind that bit. A lint-only one (`r3_tlo` taking `r3_thi_w`, `r3_tlo_w` unused) was not
simulated.

**Not shown here:** what it does to timing; the probe's runs go to `silicon_probe.md`.

## 2026-11-29 · G3 · the soft pass's round, shift and clip, each of the six mapped by itself (ADR 0011)

For the silicon probe (`silicon_probe.md`, this date, run `HK1`: `cur_down` →
`soft_v` was 44 cells and 6.0 ns with no repair buffer on it, +0.09 ns at 160 MHz; it
is `HJ3`'s worst path too, +0.10 ns). No
change of function, model, schedule or vectors: the function `clip` and the sign behind it
are six instances of the new `hw/rtl/lib/shclip_alone.sv`
(`y = ± min((mag + 2^(down−1)) >> down, 2^(OUT_W−1) − 1)`, the sum in 37 bits as before,
kept as a module through synthesis; its parameters are widths only, and `rx_symbol`
stops elaboration if the package's `SOFT_MAX` is not that clip). `hw/Makefile`,
`blocks.sh` and `rx_data_sram.mk` name it; `rx_handoff_data.mk` with `HL`'s config.

**Gates** (working tree on b1dc44e plus this change; `make -C hw lint` clean):
`make -C hw rx_symbol`: 127 packets × 2 passes, 326 661 edges, 0 mismatches;
`make -C hw rx_data`: 58 runs, 590 038 cycles, 0 mismatches.

**Mutants** (each on a private copy of `hw/`; each fails `make -C hw rx_symbol`), in the
module: the rounding term 2^down (166 186 mismatches); the shift by down − 1 (196 784);
the term subtracted (196 991); the clip at MAX − 1 (45 781); the comparison against
2·MAX (12 253); the sign inverted (105 930); the one's complement for the negation
(55 112). At the instances: the sign of value 5 − i (52 365); the magnitude of value
5 − i (137 988); `cur_down` + 1 (70 447). Ten of ten.

**Not shown here:** what it does to timing; runs `HL` go to `silicon_probe.md`.

## 2026-12-01 · G3 · the demapper's folds, the issue's phase and the table, each mapped by itself (ADR 0011)

For the silicon probe (`silicon_probe.md`, this date, run `z1_rx_all`, the receiver whole
from fc9830a's `hw/`): `r4_im` → `r5_m` missed 160 MHz by 0.51 ns (56 pins, 33 of the
timing repair's buffers in series on it and two more), `r_cnt` → `ts`/`tc` by 0.39 ns and `r_cnt` →
`r1_tab` by 0.11 ns. No change of function, model, schedule or vectors:

- **The demapper's folds.** `|v| − t_hi` and `||v| − t_hi| − t_lo` of each axis are four
  instances of the new `hw/rtl/lib/abssub_alone.sv` (`y = |a| − b` modulo 2^W, kept as a
  module through synthesis), where an `always_comb` held four carry chains of 17 bits an
  axis. `−v` stays in the body (one chain).
- **The issue's phase.** `c·θ` is an instance of `smul_alone` (6 × 22 bits; θ's low P bits
  read as signed, the same low P bits of the product) and `HALF − φ − c·θ` one of
  `sum_alone`; the function `c_theta` is gone. The product is under ADR 0011's width; it
  is in a module because the path failed.
- **The table.** `nco_cos`/`nco_sin` are read through the new `hw/rtl/nco_table.sv`, kept
  as a module through synthesis. In `z1`'s netlist the flip-flops of `r1_tab`'s low bits
  were not there and flip-flops named `ts`, `tc` were (`1_2_yosys.v`): the synthesis had
  moved the register behind the table, so the table's logic was in the cycle of `c·θ` and
  the two subtractions. A kept module leaves the register where the RTL has it. The same
  move is in `rx_handoff`'s rotator (`u_ho.tc` flip-flops in that netlist), not changed
  here: the cycle before its table is an accumulator's add and no run has it failing.

`hw/Makefile`, `blocks.sh`, `rx_data_sram.mk`, `rx_handoff_data.mk` and `rx_all.sh` name
the new files (`rx_handoff_data.mk` also `sum_alone.sv`, which `dc_estimate` has needed
since #114 and the file did not name; `rx_all.sh` adds only what the server's config lacks).

**Gates** (working tree on 9c206af plus this change; `make -C hw lint` clean):
`make -C hw rx_symbol`: 127 packets × 2 passes, 326 661 edges, 0 mismatches;
`make -C hw rx_data`: 58 runs, 590 038 cycles, 0 mismatches.

**Mutants** (each on a private copy of `hw/`, both gates run; mismatches of `rx_symbol`,
of `rx_data`). In `abssub_alone`: without the magnitude (22 378, 5445); `+ b` (32 120,
6076); `~a` for `−a` (535, **0**: `rx_data`'s vectors do not bind that bit, `rx_symbol`'s
do). At its instances: `m2_re` against t_hi (2055, 2862); `m1_im` from the real part
(14 355, 2913); `m2_im` from `m1_re` (2017, 1990). The phase: without the half step
(9773, 67); φ also in the pilots' phase (73 918, 5481); `c` negated (66 693, 3336); φ
added where it is subtracted (69 272, 4285). In `nco_table`: cos and sin exchanged
(65 771, 7308); the address's bit 0 inverted (19 308, 149). Twelve of twelve fail
`rx_symbol`. The half-step and the bit-0 mutants first failed on lint only (an unused
parameter, a width) and were rerun in forms that compile.

**Not shown here:** what it does to timing; the probe's runs go to `silicon_probe.md`.

## 2026-12-15 · G0 · the symbol block over N chains on T transceivers (ADR 0013, decision 4's second gate)

**The model** (`symbol_soft_link`):
- u_t(k) = Σ_{i∈t} Z_i(k)·Hs_i*(k) at full width, then the link's shift (half to even) and
  U = 16 bits;
- the pilots p_t of each transceiver, their signs removed;
- the tracker from all T sets of pilots, giving one θ for the link;
- φ_t = the angle of the pilots p_t rotated by −c·θ and summed;
- each data point Σ_t rot(u_t(k), −(φ_t + k·θ)), each term at U bits, the sum saturated to
  U bits;
- then the demapper, the scale and the clip as for one chain.

One chain is `symbol_soft_fixed` to the bit.

**The split** (ADR 0013 decisions 1, 2):
- **The slice** (per chain): its two Z slots (64 words each, as today) and the product
  Z_i·Hs_i* at full width. The full width is 2 × (16 + 18) + 1 = 35 bits a part (re, im). The
  product is formed as today's, one bin a clock, the pilots first, and handed to the back
  half without its shift.
- **The back half, products.** For each transceiver: Σ over its chains, which is
  35 + ⌈log2 N⌉ bits, using a masked `sum_alone` per transceiver as in `rx_channel_n`. Then
  the shift and saturation, one rounding unit per transceiver.
- **u_t is written in place** into the Z slot of the transceiver's first chain (its leader).
  That chain's Z at the bin has been read for the product, as today's single store does. No
  store is added: T ≤ N, so each transceiver has a leader, and the other chains' slots are
  simply free after the products pass.
- **The pilots.** pil_valid carries T sets of four, one transceiver a clock, T beats. This is
  the new interface to `rx_track`, whose G0 comes with the third gate.
- **The rotation, in turn.** For each t: its pilots read from its leader, rotated by −c·θ,
  summed, one CORDIC request; φ_t comes back. That is T requests of 18 edges each on the
  shared iterative CORDIC, in transceiver order.
- **The soft pass.** For each data subcarrier, the T leaders' words are read in the same clock
  (one store a leader), then the rotator works through them in turn. That costs T clocks a
  subcarrier, accumulated wide (U + 3 bits) and saturated to U before the demapper.
  soft_valid comes one a T clocks.

**Clocks a symbol** (ADR 0010's 215–280 for one chain; symbol air time 640):
215–280 + 18·(T − 1) + 48·(T − 1).

| T | clocks a symbol | Real time (640)? |
|---|---|---|
| 4 | 413–478 | holds |
| 6 | 545–610 | holds |
| 7 | 611–676 | fails at the worst case |

So the block holds real time to **T = 6**. NTX is a build parameter ≤ 6, asserted. The
prototype's link is at most four two-channel transceivers (ADR 0009, line 249). More than six
would need a second rotator.

**A correction to ADR 0013's table.** The table gives the verdict on SIGNAL ≈ +54 clocks at
T = 4, counting the T − 1 angles only. With one rotator in turn, SIGNAL's 48 soft values also
take 48·(T − 1) more clocks before the decoder has them.
- The extra latency is therefore 66·(T − 1): **≈ +198 clocks, +1.2 µs at T = 4**, not
  +0.3 µs.
- Option C cost +2.4 µs, so A remains the better choice on this count. The margin to the
  SIFS deadline (about 9 µs left, ADR 0010) shrinks to about 7.8 µs.
- A rotator per transceiver would bring the latency back to about +0.3 µs. Its area is
  estimated at 0.05 mm² each, not through the flow. That is a choice for the founder
  (memory: Q11); this G0 is written for one rotator.

**Gate plan** (G3, as `rx_channel_n`):
- `rvec rx_symbol_n`: packets over N = 2, 4, 8 chains, T ≤ min(N, 6), from
  `symbol_soft_link`. Each symbol carries the windows' bins, the link (from `link_from_bins`),
  each transceiver's pilots, θ given to the block as today's bench gives it, φ_t, and the soft
  values.
- The bench is built for NCH = 2, 4, 8. It checks pil_valid's T beats, every φ_t and the soft
  values, and their edges against the formula above.
- One chain: today's `make -C hw rx_symbol` unchanged.
- Mutants on the transceiver masks, the leader's write, the turn order and the wide
  accumulation.

## 2026-12-15 · model · the symbol block's model over a link with θ given

`symbol_soft_link` (which runs the tracker inside) is now built on two public functions that
take each chain's bins and θ from outside, as the block does and as `symbol_pilots` and
`symbol_from_bins` do for one chain:
- `link_symbol_pilots(zs, link, polarity, fx)` gives each transceiver's four pilots, T sets;
- `link_symbol_from_bins(zs, link, polarity, modulation, θ, cfg, fx)` gives the soft values on
  air and each φ_t.

**Evidence** (`crates/radio-phy/tests/g2_rx_link.rs`,
`link_symbol_from_bins_is_the_symbol_blocks_model`):
- One chain is the single chain's pair to the bit, over 40 random symbols with every modulation
  and polarity index up to 39.
- Two transceivers' pilots are each their own chain's at the link's shift.
- A wrong chain count is refused.
- The existing link tests (`one_chain_is_the_single_chain_path`, the wide-word and clock-offset
  runs, `bad_links_are_refused`) pass unchanged on the refactored `symbol_soft_link`.

Command: `cargo test -p radio-phy --test g2_rx_link`.

## 2026-12-15 · G3 · the symbol block over N chains: `rx_sym_slice` and `rx_symbol_n`

**Built as the G0 above** (one rotator, pending the founder's Q11):
- `hw/rtl/rx_sym_slice.sv`, one per chain: its two slots and Z_i·Hs_i* at full width (35 bits a
  part), in lockstep.
- `hw/rtl/rx_symbol_n.sv` (NCH ≤ 8, NTX ≤ min(NCH, 6)), the back half:
  - each transceiver's masked `sum_alone`, then its shift and U bits;
  - u_t written into its leader's slot (the leader is its first chain, from `xcvr`);
  - pil_valid in T beats with `pil_t`;
  - 4·T pilot reads, then T CORDIC requests in turn, with `phi_tx`;
  - the soft pass reads a subcarrier's T leaders one a clock and sums the rotated words wide
    (U + 3 bits, `sum_alone`), saturated to U.
  - With NTX = 1 the sum is not built (`g_one`): the word goes straight to the demapper.
- `hw/rtl/rx_symbol.sv` is now the wrapper with NCH = NTX = 1 and its old ports.

**Clocks a symbol, as built** (the bench checks each term):
- All 4·T pilot reads come first, then the requests, so transceiver 0's request is 4·(T − 1)
  edges later than at T = 1. The G0 had them overlapping the angles.
- Each further request costs 19 edges: it is posted on the previous φ's edge, taken an edge
  later, and its φ comes 18 after that. The G0 counted 18.
- The soft pass costs 48·(T − 1) more.

The extra is therefore 71·(T − 1) clocks. At T = 6 that is 570–635 clocks, under 640 but with
5 to spare: real time holds to T = 6. SIGNAL's extra latency at T = 4 is 213 clocks, +1.3 µs,
not the G0's +1.2 µs.

**One more bound.** The shift assertion is 19 + ⌈log₂ NCH⌉, not 19. The link's sum of the
chains' |Hs|² is up to 3 bits wider: the vectors reach a shift of 22 at 8 chains.
`narrow_u` takes FW = 35 + ⌈log₂ NCH⌉ bits.

**The bench**, `hw/tb/tb_rx_symbol_n.cpp` with `hw/tb/symbol_chain_n.sv`, built for
NCH = 2, 4, 8:
- the surroundings of `tb_rx_symbol.cpp`, with every chain's bins in one clock and each
  chain's Hs store;
- every pilot beat, φ_t and soft value checked against `link_symbol_pilots` and
  `link_symbol_from_bins`;
- every edge checked against the latencies in its header (the formula above).

`rvec rx_symbol_n` writes 120 packets and 640 symbols: maps with T = 1 to 6, chains at levels
apart, random bins, the rails, and one packet of 131 symbols.

**The one-chain bench changed in one line.** Its "store read before the channel" check no
longer runs while reset is held. With random initial state (`+verilator+rand+reset+2`), the
new hierarchy's first edge showed a read that the reset then discarded. Every other check is
as before.

**Evidence** (`make -C hw rx_symbol rx_symbol_n`):

| Gate | Result |
|---|---|
| rx_symbol (one chain) | 127 packets × 2 passes, 231 completed, 821 symbols, 873 pilots, 849 phases, 40462 soft subcarriers, 326661 edges, 0 mismatches. The same counts as the block before the split, run on its parent commit. |
| rx_symbol_n, NCH 2 | 42 packets × 4 passes, 154 completed, 835 symbols, 1009 pilot beats, 979 phases, 40612 soft subcarriers, 373880 edges, 0 mismatches |
| rx_symbol_n, NCH 4 | 42 packets × 4 passes, 150 completed, 584 symbols, 1170 pilot beats, 1112 phases, 28449 soft subcarriers, 190031 edges, 0 mismatches |
| rx_symbol_n, NCH 8 | 36 packets × 4 passes, 128 completed, 648 symbols, 1134 pilot beats, 1067 phases, 31267 soft subcarriers, 199794 edges, 0 mismatches |
| rx_data, rx_top (through the wrapper) | 0 mismatches |

Each run includes aborts by drop and by reset, replays, held bins, late scales, SIGNAL θs
before the pilots, and held CORDIC requests.

**Mutants** (each `rx_symbol_n.sv` change run on `make -C hw rx_symbol_n` and on
`make -C hw rx_symbol`; restored with `cp` and a new mtime). All 8 fail at NCH 2 and all 8
pass at one chain, as they must, since each changes only what more than one transceiver
uses:

| Mutant | Mismatches at NCH 2 |
|---|---|
| mask: chain 0 in every transceiver's sum | 4259 |
| leader's write: transceiver 0's u_t to every leader | 6938 |
| leader's read: the rotation reads transceiver 0's leader | 7764 |
| turn order: every word rotated by φ_0 | 6782 |
| CORDIC in turn: request t + 1 sent with sum t | 5850 |
| wide accumulation in U bits, wrapping | 795 |
| the accumulation restarts on every word | 4034 |
| pilot beats: beat t carries t − 1's pilots | 468 |

**Synthesis inputs.**
- The file lists in `tools/syn/ihp_sg13g2/{blocks.sh, rx_data_sram.mk, rx_handoff_data.mk}`
  take the new files. `blocks.sh`'s `rx_channel` line had been left without `rx_chan_slice.sv`
  and `rx_channel_n.sv` by #169; it is fixed here.
- The macro placement scripts' instance paths follow the new hierarchy, for the symbol's slots
  and for the channel's Hs and g stores (also stale since #169).
- The probe was not rerun. At one chain the new hierarchy adds only kept wires (`sum_alone`
  with one operand).

**Open:**
- `rx_track` with T pilot sets and `link_tracker_constants` (the third gate of ADR 0013
  decision 4).
- The founder's Q11: one rotator or one per transceiver.

## 2026-12-16 · G3 · `rx_symbol_n` waits on the tracker's `pil_ready`

A symbol's products start only while `pil_ready` is high: `rx_track_n` holds no pilot set,
so the T beats overwrite nothing a step still reads. Evidence and mutants are in
`docs/gates/rx_track.md`, entry of the same date. `rx_symbol` (one chain) ties the input to
1, and its gate is unchanged.

## 2026-12-16 · G3 · `rx_symbol_n`'s CORDIC requests back to back

Request t is raised on the edge that takes request t − 1 and held until taken. It no longer
waits for φ_(t−1). The CORDIC therefore takes it in t − 1's answer cycle, and with the symbol
block's priority in `cordic_share` no tracker request comes between them.

The cycle model found the reason: at T = 6 the first data symbol's outer request fell into
SIGNAL's chain. Evidence and mutant are in `docs/gates/rx_data.md`, entry of the same date.
`rx_symbol` is unchanged at one chain.
