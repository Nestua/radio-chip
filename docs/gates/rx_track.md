# Gate journal: `rx_track`

Block: the timing tracker, R0-09's data path, ADR 0010 decisions 1 and 6.2 ("the tracker"),
with the data path's shared units: the iterative CORDIC (`cordic_iter`, now behind
`cordic_share`) and the serial divider (`div_serial`, now behind `div_share`). Model:
`radio_phy::rx_ofdm_fixed::FixedTracking::{from_cfo_word, unknown, step, move_window}`. `step`
is `track_fixed` with the packet's constants as an argument, and `move_window` is the window's
move that `symbol_with` made inline. Both were split out without a change of behaviour: every
`radio-phy` test passes as before. G1/G2 of the integer tracker are in `docs/gates/rx_ofdm.md`.
RTL: `hw/rtl/rx_track.sv`, `hw/rtl/cordic_share.sv`, `hw/rtl/div_share.sv`. Gate:
`make -C hw rx_track`.

## 2026-11-24 · G0 · the specification and the architecture

**One shared multiplier: decided by the founder, 2026-11-24** (the recommendation). The
alternatives were a multiplier for every product (some ten to fourteen of them, θ about ten
clocks sooner) and the pair products on the symbol block's products unit (the schedule model's
assumption, which would reopen `rx_symbol`).

### What the block computes (fixed by the model)

Formats: P = 22, R = 10, K = 16, V = 10, A = 16. Per packet:
- **rate0** = CFO word (P bits) × ratio (16 bits) / 2^12, half to even, with the prior's weight
  of a known offset. A ratio of 0 (no register written) gives rate0 = 0 and the weight of an
  unknown offset. The two weights are ROM constants (`rx_track_pkg`: 25 938 223 and 64 846).
  rate0 always fits its 26 bits, so the model's saturation never acts.
- **SIGNAL's θ** = rate0·7 / 2^R, half to even, saturated to P + 1 bits, together with its move.
  δ is 0 before SIGNAL and after it: with one measurement the fit's numerator is 7z − 7z (ADR
  0010, decision 3).
- **From the channel block's quotients** (the outer and inner coefficients, below 2^14; the
  variance, 12 bits): λ = weight·variance / 2^V, half to even. The packet measures when
  0 < variance ≤ 3·2^V.

Per symbol i (0 for SIGNAL, k + 1 for data symbol k, at most 1366; τ = 7 + 5i), from its four
pilots (17 bits each, signs removed: the symbol block's `pil_valid`):
- The pair products p₃·p₀* and p₂·p₁*: 34-bit parts, the CORDIC's input. Their angles are
  widened by 2^(P − A), and the predicted slope's turn (42 and 14 times the prediction) is
  subtracted modulo 2^P. **Only the prediction's low P bits matter**, so the turn is made by
  shifts and adds (42 = 32 + 8 + 2, 14 = 8 + 4 + 2).
- e = (co·∠o + ci·∠i) / 2^K, half to even. It is 38 bits before the shift; |e| < 2^(P−1), so
  no saturation is needed.
- When the packet measures:
  - z = e + δ·τ / 2^R (half to even), saturated to P − 2 bits;
  - the sums n, Στ, Στ², Σz, Στz;
  - det = n·(Στ² + λ) − (Στ)², at most 47 bits and never negative;
  - num = n·Στz − Στ·Σz, 55 bits signed;
  - δ = num·2^R / det, truncated toward zero.
- θ = drift + the window's moves·2^(P−6), saturated to P + 1 bits. The drift is
  (rate0 + δ)·τ / 2^R, half to even, saturated to P + 1 bits. The move is a sample earlier
  when θ > 2^(P−7) and later when θ < −2^(P−7).

**Three of the model's saturations never act**, and the RTL leaves them out:
- **δ never saturates** (`tests/g0_rx_track.rs`, `the_fit_never_saturates`). For n
  measurements at τ = 7, 12, …, |num| ≤ 2^19·Σ|nτ − Στ| (z is saturated) and
  det ≥ n·(Στ² + λ_min) − (Στ)². λ_min = 63 is the smaller weight times a variance of 1. The
  largest quotient is at n = 4, about 5.8·10⁷ against 2^26, so 26 quotient bits always suffice.
  The model's δ register is 28 bits and the RTL's 27.
- **The sums** (n, Στ, Στ², Σz, Στz) cannot overflow in a frame of at most 1367 measurements,
  as the model's own doc says. The emulation asserts their widths at the longest frame.
- **rate0** always fits its 26 bits (above).

The window's shift is 8 bits: the drift saturates at 2^P (64 samples), and a shift follows it
to at most 65 (the longest frame at 1200 ppm reaches 64).

### The architecture

- **One multiplier**, 24 × 44 bits signed. Its operands are registered on the issuing edge and
  its product on the next, so a product issued in cycle c is read in c + 2. All 17 products of a
  step go through it, plus two per packet:
  - eight for the pair products;
  - the predicted drift, δ·τ and τ²;
  - λ (recomputed every step, which keeps the timeline fixed);
  - n·(Στ² + λ) and (Στ)²;
  - co·∠o and ci·∠i;
  - τ·z, n·Στz and Στ·Σz;
  - the fitted drift;
  - per packet: word·ratio and 7·rate0.
- **A sequencer** of 45 states. In order, a step has:
  - eight states for the pair products, each pair's CORDIC request raised as soon as its parts
    are in;
  - the prediction, δ·τ and τ²;
  - a wait for the three quotients;
  - λ, the sums and the determinant;
  - the angles' products as the angles arrive;
  - e, z, Στz and the numerator;
  - the division;
  - the drift, then θ.
- **The pilots held**: one set of 4 × 2 × 17 bits, free once the step has made its pair
  products (8 edges after it starts). SIGNAL's register is free at most 14 edges after its
  pilots (the start's 5 edges, then the step's 9), and the symbol block's pilots are at least
  48 clocks apart. So the first data
  symbol's pilots, which can come while SIGNAL's step still waits for the quotients (its window
  is known at the first beat), find the register free. Every later symbol's come only after the
  last θ, because its window is placed by it. A first draft held two sets; the mutation run
  showed the second was never used.
- **The divider**: |num|·2^R (64 bits) / det (47 bits), 26 quotient bits. The shared
  `div_serial` is widened to 64/47 bits, from the channel block's 48/24.
- **`cordic_share`**: two requesters, each holding its request until taken. The symbol block's
  common phase (a) has priority, as in the schedule's order. The answer is routed to whoever's
  request the CORDIC took.
- **`div_share`**: the channel block (a) pulses its start as built; when the divider is busy,
  its request waits in a register and goes out on the first free edge (or in the same cycle when
  free, so the channel's latencies are unchanged). The tracker (b) holds its request until its
  grant. a has priority.

### Latencies (the RTL's header; every one checked by the bench)

All counts are in edges.
- **θ0**: 5 after start (3 without a ratio).
(Superseded 2026-11-25 by the pipelined multiplier: the latencies below are those before it;
the current ones are in the last section.)

- **A step** starts on T = max(its pilots' edge, the last step's end) + 1. Its outer request is
  up on T + 6 and its inner on T + 10.
- **λ** is asked on C = max(T + 14, the last quotient's edge + 1).
- **The angles' products** go on G0 = max(C + 7, outer + 1) and G1 = max(G0 + 1, inner + 1),
  where outer and inner are the edges the two angles are seen.
- **SIGNAL's step** ends on G1 + 2 (its packet measures nothing) or on G1 + 10.
- **A data symbol whose packet measures nothing** has θ on G1 + 3.
- **A data symbol that measures** has dv_req on G1 + 10; its quotient comes 27 after the grant
  is seen, and θ 5 after that.
- **An angle** is seen 18 edges after its take is seen.

With every unit free, a data symbol's θ comes 87 edges after its pilots. Counted from T:
- the outer angle is in on T + 25 and the inner on T + 43 (the inner waits for the outer on the
  one CORDIC);
- the division is asked on T + 54 and its quotient comes on T + 81;
- θ is out on T + 86.

The schedule model (`rx_data`, default allowances) gives about 77 for the same span. Its
allowances (`fit_in` 5, the division 30, `after_fit` 2, the pair products on the products unit)
are replaced with the top level, as with the earlier blocks.

### Evidence

`tests/g0_rx_track.rs` restates the architecture register by register: the multiplier's operand
and product widths, the divider's restoring algorithm with its bound, the turn by shifts and
adds, and every register's width. It runs this beside `FixedTracking::step` / `move_window` and
requires the same θ, δ and shift after every symbol.
- **Packets on a channel**: 400 packets of 1 to 300 symbols, ±300 ppm, the CFO word near the
  offset or no ratio, a pilot lost now and then.
- **At the limits**: 600 packets with the coefficients and the variance at and inside their
  ends, the CFO word and the ratio at theirs, and pilots on the rails or anywhere. Some reach
  |δ| > 2^25.
- **The longest frame**: six frames of 1367 symbols at ±200 to ±1200 ppm, with the smallest and
  the largest λ.
- **`the_fit_never_saturates`**: the bound above, for every n.
- **`widths_are_the_defaults`**.

Commit: 22f7d8b. Command:
`cargo test --release -p radio-phy --test g0_rx_track`. Result: 5 passed.

**Mutants of the model** (`crates/radio-phy/src/rx_ofdm_fixed.rs`): 16 of 16 fail the G0 tests:
- δ·τ's shift;
- z's width;
- Στz's τ;
- λ in the determinant;
- the outer pair's 42;
- the turn's sign;
- the coefficients swapped;
- the move's threshold (≥);
- rate0's shift;
- λ's shift;
- the drift's saturation;
- the moved shift;
- the variance's bound (<);
- Στ's τ;
- θ's saturation;
- δ's saturation narrowed by two bits.

## 2026-11-24 · G3 · `hw/rtl/rx_track.sv`, `cordic_share.sv`, `div_share.sv`

`make -C hw rx_track`: `track_chain` connects the tracker with `cordic_share` → `cordic_iter`
and `div_share` → `div_serial`, all on one drop. The bench (`hw/tb/tb_rx_track.cpp`) replays
`hw/vectors/rx_track.txt` (rvec `rx_track`, with 400 CORDIC cases for the other requester):
- 110 packets on a channel, 1 to 300 symbols at ±300 ppm;
- 40 at the limits;
- three of 1367 symbols at 1200, −700 and 200 ppm.

157 packets in all: the three groups above, plus four whose θ lands exactly on a move's
threshold (±2^15, which moves nothing): SIGNAL's from the CFO word, and a data symbol's found by
a search in a packet that measures nothing. Every θ and every move is checked against the model, each in the edge of the header's formulas.
The bench is the tracker's surroundings:
- **The quotients** come at random times, a third of them up to 400 clocks late, with the jobs
  the tracker ignores mixed in.
- **The pilots**: SIGNAL's come any time after the start, the first data symbol's at least 48
  clocks after them (often while SIGNAL's step still waits), and each later symbol's only after
  the previous θ.
- **The other CORDIC requester** has priority, sparse or back to back per packet; every answer
  is checked against `cordic_angle`.
- **The other divider requester** issues random operands within the divider's bound, sparse or
  dense per packet; every quotient is checked. Its operands carry garbage outside its start
  cycle, so a waiting request must come from `div_share`'s register.
- **Packets are dropped at their end.** One in five is aborted at a random edge or on the third
  cycle a tracker request waits; one abort in four is by reset. Nothing may come out after an
  abort, and half of the aborted packets are replayed. The bench refuses to pass if any of
  these paths is never taken.

Result (commit 22f7d8b):

> rx_track G3: 157 packets x 2 passes, 281 completed, 20321 symbols, 20404 thetas (18549 fitted,
> 1515 unmeasured; 612 moves early, 490 late), 63 SIGNAL steps unmeasured, 208 first data pilots
> held behind SIGNAL, 142 steps waiting for the quotients, 54734 noise quotients, 506444 tracker
> CORDIC waits, 64656 tracker divider waits, 36593 other angles, 40446 other quotients (7343
> behind the tracker), 60 aborts (16 resets, 29 waiting, 27 replayed), 2185694 edges,
> **0 mismatches**

Besides θ and the move, the bench compares δ after every symbol (`fit_delta`: an error of one
in δ moves θ by only τ/1024). It checks the inner CORDIC request's edge, and the other divider
requester's quotient edge: at once when the divider is free (so the channel's latencies are as
before), and on the tracker's done when it waited in `div_share`'s register (7 343 times).

**Mutants** (each on a private copy of `hw/`, the whole gate rebuilt). The first run had 72
mutants, of which 67 failed. Five of those 67 failed only by lint (a signal left unused); each
was replaced by a functional twin, and all five twins fail in simulation. The five survivors
were findings, and each was fixed:
- **Three move-threshold mutants** (`>` → `≥` and `<` → `≤`, on SIGNAL's θ and on a data
  symbol's) survived because no vector had θ exactly at ±2^15. The four threshold packets were
  added, and all three now fail.
- **The second pilot set was never used** (a mutant of its tail pointer survived), so it was
  removed. Three mutants of the single register fail.
- **The branch for det = 0 is unreachable**: λ ≥ 63 makes det > 0 for every data symbol whose
  packet measures. It was removed and replaced by an assertion.

Against the final RTL: **74 of 75 fail**. The kinds:
- rounding: the half and sticky bits, the saturation values;
- rate0's shift and SIGNAL's 7;
- every pair product's operands and signs;
- the prediction without δ, δ·τ, the move in the prediction, the turn's 42 and 14 and its sign;
- z's saturation;
- the variance's bounds, the weights swapped, the wait for the variance;
- the sums' increments, λ's shift, λ in the determinant, the determinant;
- each coefficient, the waits for each angle, e's shift;
- Σz, Στz and the numerator;
- SIGNAL's skipped division, the divider's numerator shift, δ's sign, the drift's update, the
  fitted rate;
- the moves;
- the step's end and τ's step;
- the CORDIC's request order and the answers' order;
- the grant clearing the request;
- the start's weight and its path;
- the sums' reset;
- in `div_share`: the priority, the pending request (each operand), the routing of done;
- in `cordic_share`: the priority, the owner, the routing, the busy.

Some of these fail on the blocks' simulation assertions (a third angle, a second request, an
input while busy, the divider's bound) rather than on a value. The survivor is
`d_num = pend ? p_num + 1 : …` in `div_share`: it changes floor(num/den) only when num + 1
crosses a multiple of den, rare on random operands, and is nearly equivalent. Its stronger
twins (the live operand in place of the register's; a bit flipped) fail.

### Review (independent, 2026-11-24)

**No defect in the RTL.** The reviewer reran the gate, the G0 tests and lint. It confirmed:
- the proof that δ never saturates (`the_fit_never_saturates`);
- the shift's bound, |shift| ≤ 64 even when δ jumps;
- the remaining widths;
- that one pilot register is enough;
- the header's latencies (θ on T + 86 with every unit free);
- the arbiters' owner changes in the answer's or done's cycle;
- that the model's refactor preserves behaviour.

Findings and what was done:
1. **δ was not compared.** It is now an output (`fit_delta`), checked after every symbol.
2. **A start coinciding with a drop or a quotient** would be lost or would clear the quotient.
   The header now states the contract, and both cases are asserted.
3. **The inner request's edge was not checked.** It is now. A mutant moving the request a clock
   later fails, where before it would have survived.
4. **The coverage of `div_share`'s pending register counted the wrong thing.** It now counts the
   requests that waited behind the tracker's division, and checks their edges.
5. **"The channel's latencies are as before" was untested.** The other requester's quotient
   edges are now checked; see the G3 note above.
6. **The other CORDIC requester never asks in its own answer's cycle.** Not changed: it asks on
   the next clock at the earliest, and `cordic_share` takes either requester on the answer's
   edge (the tracker does so every time it waits).
7. **Nits fixed:** the single-register argument rephrased (SIGNAL's register is free at most 14
   edges after its pilots); the Makefile's comments put back in order. `move_window` clamps P
   to 8…40 as the rest of `FixedTracking` does, which is identical for every valid
   configuration.

After the fixes the survivor `p_num + 1` in `div_share` still survives (nearly equivalent; its
stronger twins fail). The two new mutants (the inner request moved to A10; the pending request
never granted) fail.

### Open, for the top level

- The schedule model's allowances: replace `fit_in`, the division and `after_fit` with the RTL's
  timeline, and move the pair products from the products unit to the tracker.
- `div_share` in front of `rx_channel` at the top level (its gate still drives `div_serial`
  directly at 48/24), and `cordic_share` in front of `rx_symbol` (its bench's `cordic_hold`
  stands for it).
- The top level drops at every packet's end: a start is legal only while the tracker is quiet
  (asserted).
- `rx_track`, `cordic_share`, `div_share` and the widened divider through the open flow. The
  24 × 44 multiplier between two registers is the path to watch at 160 MHz.

## 2026-11-25 · G3 · the multiplier pipelined (the founder's choice)

The whole data path through the open flow (`silicon_probe.md`, 2026-11-25) missed 160 MHz by
1.77 ns. Its worst path was a single-cycle product in this block. The founder chose on
2026-11-25 to pipeline both products, accepting the extra latency and a restated schedule.

**What changed.** The operands are still registered on the issue edge. The next edge
registers the two halves of MA times MB: ma = hi·2^12 + lo, with lo unsigned. The edge after
that registers their sum. Every read of `mp` moves one state later, so a product is read three
states after its issue, where it used to be read two after. The new states are K1W, K4W, A13,
C7, C8, G4, F8, F9 and D5, plus waits where a product feeds the next operand.

The latencies, from the header and the bench (`tb_rx_track.cpp`):

| Edge | Before | After |
|---|---|---|
| θ0 | 5 | 7 |
| θ0 with no ratio | 3 | 4 |
| outer request | T + 6 | T + 7 |
| inner request | T + 10 | T + 11 |
| λ at C | T + 14 | T + 15 |
| G0 | C + 7 | C + 9 |
| SIGNAL's step ends | G1 + 2 / + 10 | G1 + 3 / + 13 |
| θ with nothing measured | G1 + 3 | G1 + 4 |
| dv_req | G1 + 10 | G1 + 13 |
| θ after dv_done | 5 | 6 |

The values are unchanged.

| Gate | Command | Result |
|---|---|---|
| G3 | `make -C hw rx_track` | 157 packets × 2 passes, 21 024 θ, 0 mismatches |
| Lint | `make -C hw lint` | clean |

**Mutants**, each in a private copy, all killed:
- skip D4's wait: 62 843 mismatches;
- the high half shifted by MAL − 1;
- the low half signed;
- skip K1W;
- skip C6's wait.

The schedule restated: `rx_data.md`, same date.

**2026-11-25, later.** Splitting only ma still left a 12 × 44 product per cycle, the data
path's worst path (−1.71 ns, `silicon_probe.md`). The first stage now forms the four
products of the halves of both operands, 12 × 22 each; the second stage sums them. The
latency is unchanged. `make -C hw rx_track` and `make -C hw rx_data` show 0 mismatches.
Three mutants die: the high-high shift one less (38 373 mismatches), bl signed (the
divider's bound assertion), and mlh shifted by MAL (42 175). Through the open flow it is no
longer on the worst paths.

## 2026-11-29 · G3 · the multiplier's four products, each mapped by itself (ADR 0011)

Under ADR 0011 (the founder, 2026-11-29: wide adds and products as instances of the
`*_alone` modules of `hw/rtl/lib/`, so that the open flow's synthesis maps each by
itself). No change of function, model, schedule or vectors. `hw/Makefile` names the four
modules once (`ALONE`) for every block that uses them. Working tree on b1533bf (the
branch of PR #104 before its squash into 5021747; `hw/` equal to it but for one comment
line) plus the sweep; `make -C hw lint` clean. Mutants each on a private copy of `hw/`.

`rx_track`: `mhh`, `mhl`, `mlh`, `mll` (12 × 22, 12 × 23, 13 × 22, 13 × 23 signed) are
`smul_alone`, exact and sign-extended to the product's 68 bits as before.

**Gates:** `make -C hw rx_track`: 157 packets × 2 passes, 2 426 443 edges, 0 mismatches;
`make -C hw rx_data`: 0 mismatches.

**Mutants** (each fails `make -C hw rx_track`): `mhl` and `mlh` exchanged (42 674
mismatches); `mhh` negated (23 868); `mll` plus one (3276); `mlh` doubled (stopped by
`div_serial`'s assertion on its operands). Four that made a product's wire unused did
not pass lint and were not simulated.

**Not shown here:** what it does to timing; the probe's runs go to `silicon_probe.md`.

## 2026-12-15 · G0 · the tracker over T transceivers (ADR 0013, decision 4's third gate)

**The model** (`symbol_soft_link`, `track_fixed` over T pilot sets, `link_tracker_constants`):
- **The pair products are summed over the transceivers**: Σ_t p₃,t·p₀,t* and Σ_t p₂,t·p₁,t*.
  Each transceiver's common phase cancels in its own product. Everything after the two angles
  (e, z, the sums, the fit, θ) is unchanged, with one θ for the link.
- **The constants** come from each transceiver's pilot gains (`pilot_gains`, which
  `rx_channel_n` already gives), cut to 15 bits by the largest:
  - S_o = Σ_t g₀g₃ and D_o = max(Σ_t g₀g₃(g₀ + g₃), 1), and likewise S_i, D_i for g₁, g₂;
  - N_o = S_o²·D_i, N_i = S_i²·D_o, spread = (Σg >> cut)·D_o·D_i;
  - then `finish_constants` as for one transceiver.
  At T = 1 the model takes the one-transceiver path (`constants_one`) to the bit.

**Two widths do not fit today's hardware:**

1. **The CORDIC's input.**
   - A pair product's part is 34 bits, so the sum over T ≤ 6 is 37 bits. The shared CORDIC
     takes `CORDIC_IN_BITS` = 34.
   - The model normalises the full value once, by the bit length of |x| to 15 bits.
   - Normalising before the CORDIC (in `rx_track`) does not compose with the CORDIC's own
     normalisation. After a floor shift a negative value's |x| can keep its bit length (for
     example −(2¹⁶ − 1) >> 1 = −2¹⁵), and the CORDIC would shift it a second time.
   - **Decision: `CORDIC_IN_BITS` = 37** (34 + ⌈log₂ 6⌉) for the shared CORDIC. The front's
     and the symbol block's requests are sign-extended. The normaliser is three bits wider:
     one more level in its bit-length search. At T = 1 the angles are the same to the bit,
     because the normalisation of a sign-extended value is the same.
2. **The constants' products.**
   - S is up to 33 bits and D up to 49, so N_o = S_o²·D_i reaches about 115 bits and the
     spread about 119. They are then cut to M = 16 bits (`finish_constants`).
   - `rx_channel_n` makes today's constants with one 37 × 16 multiplier used six times, at
     46 bits.
   - The ratios depend only on S_o²/D_o, S_i²/D_i and Σg: N_o, N_i and the spread share the
     factor D_o·D_i. So a common cut loses nothing beyond the final 16 bits, provided S is cut
     by k bits and D by 2k bits. N_o, N_i and the spread then all scale by 2^(4k).
   - **Proposal (a model change, then G2 again):**
     - k = max(0, ⌈(bit length of the largest D − 32) / 2⌉), so that D fits 32 bits and S
       fits 33 − k bits;
     - then N_o, N_i and the spread at most 98 + 32 bits before the cut to 16 bits.
     That is still wide. It goes through the shared 37 × 16 multiplier in parts, or a second
     cut to M + 4 bits is taken before the last product.
   - **The decision waits for its G2:** the loss in PER over 2–8 chains of the cut constants
     against today's model (`rxlink`; today's words lose ≤ 0.09 dB), and the multiplier passes
     against the time between chan_valid and the first data symbol's step.
   - The constants are the channel block's quotients and are only consumed by the tracker.
     They are gate 3b. They do not block 3a.

**Gate 3a: `rx_track` over T pilot sets** (constants given, as the bench gives them today):
- pil_valid's T beats (`pil_t`, from `rx_symbol_n`). Each beat's eight pair products go into
  two wide sums (37 bits a part), on the shared multiplier: 8·T products, one a clock, the
  first beat's as today.
- The outer request is up once the last beat's products are summed: 8·(T − 1) edges later
  than at T = 1. Then the inner, as today.
- The pilots' register is free after each beat's products. The beats come one a clock, so
  the block keeps T sets, or the symbol block slows its beats to one per 8 clocks. **Choice:**
  T registers of four pilots (6 × 4 × 34 bits ≈ 816 flops at T = 6), which leaves
  `rx_symbol_n`'s interface as built.
- NTX = 1 is today's block to the bit and to the cycle.
- Real time: 8·(T − 1) ≤ 40 more edges in a step. The step already ends well inside a
  symbol's 640 clocks (journal 2026-11-24); the bench's latencies will show it.
- Vectors: `rvec rx_track_n` from `track_fixed` over T sets with `link_tracker_constants`
  given. N = 2, 4, 8, T ≤ min(N, 6); a packet's pilots from `link_symbol_pilots` over
  `rvec rx_symbol_n`'s kind of link.
- Mutants on the sum over beats, the beat count, the pilot sets' indexing, and the 37-bit
  width.

## 2026-12-15 · G3 · the shared CORDIC's input at 37 bits (gate 3a, its first step)

The G0's decision: `CORDIC_IN_BITS` goes from 34 to 37 bits, in `rvec`'s constant and so in
the generated `rx_front_rom_pkg`. The CORDIC's vectors (`rvec cordic`) draw input lengths up to
the new width, and the benches of `cordic_iter`, `cordic_arb` and `rx_track` drive 37-bit
words. The front's and the symbol block's requests are sign-extended by the `CORDIC_IN_BITS'`
casts they already have. No RTL source changes: every user of the width takes it from the
package.

**Evidence** (`make -C hw` after `make -C hw vectors`): every gate passes, 0 mismatches. That
includes `cordic_iter` (6196 cases), `cordic_arb`, `rx_track`, `rx_symbol`, `rx_symbol_n`,
`rx_data` and `rx_top`. The angles at T = 1 are therefore unchanged to the bit.

**Test of the test:** the package and `tb_cordic_iter` set back to 34 bits, with the new
vectors, give `cordic_iter` 655 mismatches (inputs above 34 bits cut). Restored with `cp` and
a new mtime.

The probe was not rerun. The normaliser's bit-length search is three bits longer.

## 2026-12-16 · G3 · the tracker over T pilot sets (gate 3a): `rx_track_n`; the CORDIC's input corrected to 35 bits

**A correction to the G0 and to #174.** The G0 counted a pair product's part at 34 bits. A
pilot is a 16-bit word negated, so |p| ≤ 2^15. A part (ar·br + ai·bi) is therefore at most
2^31, which is 33 bits signed. Six of them sum below 3·2^32, so 35 bits signed are enough.
`CORDIC_IN_BITS` goes from #174's 37 to **35** (`rvec`'s constant, so the generated
package), and the benches of `cordic_iter`, `cordic_arb` and `rx_track` follow. The mutant
below that wraps the sum at 34 bits shows that 35 is needed.

**Built** (`hw/rtl/rx_track_n.sv`, NTX ≤ 6; `hw/rtl/rx_track.sv` is now its NTX = 1 wrapper):
- `pil_t` and `ntx_m1` (T − 1, held through a packet) are new inputs.
- The pilots go into one register a set. A step starts on the last beat.
- States A0 to A7 issue a set's eight products and repeat for the next set. A later set's
  A0 to A2 also read the set before's inner products (the reads A8 to A10 make for the last
  set).
- The four parts are summed in CI bits (`acc`).
- The outer request goes up with the last set's A6, the inner with A10, so 8·(T − 1) edges
  later than at T = 1. Everything after the requests is unchanged.

**Model and vectors.**
- `FixedTracking::step_link` is `track_fixed` over T sets. Test
  `step_link_of_one_set_is_step` (`crates/radio-phy/tests/g2_rx_link.rs`): one set is `step`
  to the bit over 60 symbols, and no set is refused.
- `rvec rx_track_n` writes 81 packets, 7214 symbols:
  - `rvec rx_track`'s kinds of packet, every other one, with T = 2 to 6 by turns;
  - four packets at the rails with T = 6 and 5, every set's pilots at ±2^15 (the pair sums
    at T·2^31);
  - the CORDIC cases for the other requester, factored out of `rvec rx_track`, whose
    vectors are unchanged by the refactor (same md5).

**The bench**, `hw/tb/tb_rx_track_n.cpp` with `hw/tb/track_chain_n.sv`, built once with
NTX = 6, T set per packet:
- `tb_rx_track.cpp`'s surroundings and rules, with the pilots in T beats on consecutive
  clocks;
- D = 8·(T − 1) on the outer request, the inner request and C.

**Evidence:**

| Gate | Result |
|---|---|
| `make -C hw rx_track_n` | 81 packets × 2 passes, 141 completed, 7214 symbols, 7265 θs (6036 fitted, 1052 unmeasured; 256 moves early, 242 late), 7283 pilot sets in beats, 36 aborts (12 resets, 11 waiting, 15 replayed), 925775 edges, 0 mismatches |
| `make -C hw rx_track` (one set, through the wrapper, before the width change) | the same output line as on `main`, every counter and the edge count (md5 of the line equal) |
| `make -C hw rx_track` (after the width change) | 157 packets × 2 passes, 280 completed, 20923 symbols, 0 mismatches |
| `cordic_iter`, `cordic_arb`, `rx_symbol_n` | 0 mismatches |
| `make -C hw` (all gates, through `check.sh`) | below |

**Mutants** (`rx_track_n.sv`, each run on `rx_track_n` and on `rx_track`; restored with `cp`
and a new mtime). All 6 fail over T and all 6 pass at one set:

| Mutant | Over T |
|---|---|
| the outer sum restarts on every set | 10786 mismatches |
| a later set's inner read counted as the first | 2326 mismatches |
| the outer request goes up with the first set | 831 mismatches |
| every beat goes into set 0 | 11201 mismatches |
| the sum wraps at 34 bits (CI − 1) | 80 mismatches (the rail packets) |
| a step starts on the first beat | stopped by the assertion "pilots while a set is held" |

The wrap mutant first survived with 0 mismatches, against vectors without the rail packets.
That is how the miscount above was found.

**Open:**
1. **A hazard for the integration gate.** At T ≥ 5, the first data symbol's beats can come
   48 clocks after SIGNAL's, the symbol block's own minimum when bins queue at a packet's
   start. That is before SIGNAL's step has read its last set: set t is read until about
   T + 7 + 8t + 3 edges after SIGNAL's last beat. The bench keeps the data beats ≥ 48 + D
   after SIGNAL's last, and the assertion "pilots while a set is held" stops any overlap in
   simulation. The fix belongs to the data path over N: a ready from `rx_track_n` (the sets
   are free) that `rx_symbol_n` waits on before a symbol's products. It costs nothing at
   T ≤ 4.
2. **Gate 3b:** the T > 1 constants (the G0's proposal, after its G2).

## 2026-12-16 · G3 · the pilots' ready (`pil_ready`): the T ≥ 5 hazard closed

The hazard from the entry above (open item 1) is closed in the blocks, not only by the bench:
- `rx_track_n` drives **`pil_ready` = no set held** (`!pq_full`).
- `rx_symbol_n` starts a symbol's products only while it is high. A symbol's beats come 10
  edges after its products start, and the next products at least 52 clocks later, so a ready
  taken at the start is enough.
- The one-transceiver wrappers tie it off: `rx_symbol` takes 1, and `rx_track` leaves it
  unused. Their gates are unchanged.

**Benches:**
- `tb_rx_track_n` now holds a symbol's first beat until `pil_ready`. It drops its +D margin
  for the first data symbol, which therefore comes at SIGNAL's last beat + 48, the symbol
  block's own spacing: the case the hazard was about.
- `tb_rx_symbol_n` drives `pil_ready` low in random stretches (one cycle in 60 starts one, 1
  to 40 cycles long). A symbol's beat 0 must come kPil edges after the first cycle in which
  every condition and the ready hold.

**Evidence** (`make -C hw rx_symbol rx_track rx_symbol_n rx_track_n`):

| Gate | Result |
|---|---|
| `rx_symbol` (one chain) | the same line as before (326661 edges), 0 mismatches |
| `rx_track` (one set) | the same line as before, 0 mismatches |
| `rx_symbol_n` | 0 mismatches at NCH 2, 4, 8, with 230, 231 and 119 symbols waiting on the ready |
| `rx_track_n` | 7959 pilot sets in beats, 91540 cycles a set waited on `pil_ready`, 0 mismatches |

**Mutants:**
- `rx_symbol_n` ignoring `pil_ready`: 214 mismatches at NCH 2 (run with
  `VERILATOR="verilator -Wno-fatal"`, since the unused input is a lint error).
- `rx_track_n` always ready: the first data symbol's beats overwrite a set SIGNAL's step still
  reads, and simulation stops on "pilots while a set is held".

Both were restored with `cp` and a new mtime.

## 2026-12-16 · G2 · gate 3b: the link constants' pair sums cut to 16 bits lose nothing in PER

Over T > 1 transceivers, the exact constants take products of about 115 to 119 bits.
`FixedOfdmConfig::link_s_bits` cuts them before the products are formed:
- S_o and S_i right by k = max(0, bit length of the larger S − bits);
- D_o and D_i right by 2k, each at least 1 after.

This keeps N_o : N_i : spread up to the cuts' rounding. One transceiver is never cut, and the
default is `None` (no cut) until the RTL takes it.

**The constants alone** (`cargo test --release -p radio-phy --test g2_link_constants -- --nocapture`,
ff0633d). 20000 random links of 2 to 6 transceivers, pilot gains spread over 2, 8 or 15 octaves
below 2^15:

| S cut to | Links that differ | Largest \|Δ\| outer / inner / variance |
|---|---|---|
| 12 bits | 14919 | 1136 / 3409 / 1614 |
| 16 bits | 4262 | 282 / 846 / 229 |
| 20 bits | 699 | 34 / 101 / 69 |
| 24 bits | 56 | 4 / 14 / 5 |

The coefficients carry 16 fractional bits and the variance 10.

**PER** (`rxlink 400 16`, ff0633d on the build server, rust:1-slim container) →
`reports/rx_link_s16.txt`. The same seeds and frames as `reports/rx_link.txt` (no cut,
2026-12-15). Every line of every rate and link is **identical**: the same PER at every SNR,
float and integer, so no frame decoded differently. The 20-bit run was stopped as
unneeded.

**Decision: S at 16 bits** for gate 3b's RTL.

**Open, for the RTL's G0.** The cut bounds S' below 2^16, but not D'. D ≤ S·2^16, so
D' < 2^(32−k), and with k = 0 (a weak link whose S already fits 16 bits) N = S'²·D' can reach
2^64. The products then do not fit the 46-bit path of `constants_one`. The RTL needs a bound
on D' as well: cut D by more and S by the matching half, or normalise D before the product.
Its own G2 comes against this model before any RTL.

## 2026-12-16 · G2 · gate 3b: the constants with a shift per factor (the hardware's form)

**Why another form.** The cut of 2026-12-16 above bounded S but not D, so on a weak link
the products could reach 2^64. Two forms with a 16-bit mantissa per factor were measured
(`tests/g2_link_constants.rs`, 20000 random links):

| Form | Largest \|Δ\| at 16 bits | At 20 bits |
|---|---|---|
| one shift shared by D_o and D_i (likewise S, Σg) | 1075 / 3226 / 618 | 520 / 1562 / 205 |
| a shift per factor, products aligned after | **1 / 1 / 1** | 1 / 1 / 1 |

Columns are outer / inner / variance. The shared shift loses because the smaller D takes
the larger one's shift and loses its precision, and it enters N directly. The per-factor
form's products are at most 48 bits, and the spread's left shift is at most 21
(`docs/gates/rx_channel.md`, the G0).

**PER** (`rxlink 400 16 float`, the commit before the spread's saturation, which no case
reaches, on the build server) → `reports/rx_link_f16.txt`. All 15 lines are **identical**
to `reports/rx_link.txt` (no cut): the same PER at every SNR, so no frame decoded
differently.

**Decision:** this form, at 16 bits, is the model's default (`link_s_bits` = Some(16),
`link_float`) and is what `rx_channel_n` builds (G3 in `docs/gates/rx_channel.md`).
