# Gate journal: silicon probe (R0-14)

Block: the rehearsal of the R5 flow on the open PDK (IHP SG13G2, 130 nm): R0-14 (a) takes
G3-passed blocks through the open flow for area and timing, with no fab. This journal holds
that evidence. Nothing here is a tape-out: (b), a shuttle submission, is a risk point and has
its own ADR to come.

## 2026-11-19 · probe · the receiver-front blocks through OpenROAD-flow-scripts

**What was run.** Each block on its own through OpenROAD-flow-scripts, platform `ihp-sg13g2`
(typical corner, 1.2 V, 25 °C): yosys synthesis with its SystemVerilog front end, floorplan at
40 % utilisation, placement, clock tree, routing, final report. One clock at 6.25 ns
(160 MHz, the R = 8 of ADR 0006), inputs and outputs constrained at 20 % of the period.
- Script: `tools/syn/orfs_block.sh`. Image `openroad/orfs:latest` as found on the build server
  (image 1671deadac53, built 2026-07-16; OpenROAD 26Q3-528-g20d2d5c16e, Yosys 0.67).
  Sources: `main` at 6f4a2f6 plus this entry's change to the simulation checks.
- Run by hand on the build server (`/data/radio-chip/asic`); no gate reruns it. The server
  was shared with a long simulation, so run times mean nothing.
- No pads, no macros, no sign-off checks beyond the flow's own. Memories are flip-flops.

**Results**

| Block | Cells | Flip-flops | Area after synthesis | Design area (at 40 % utilisation) | Worst slack at 6.25 ns | Stage of the figure |
|---|---|---|---|---|---|---|
| `scrambler` | 50 | 9 | 913 µm² | 1067 µm² (fixed 160 µm die) | +4.44 ns | routed |
| `dc_block` | 1827 | 83 | 0.022 mm² | 0.022 mm² | +1.44 ns | routed |
| `nco` | 6505 | 194 | 0.074 mm² | 0.075 mm² | +0.91 ns | routed |
| `cordic` | 7742 | 797 | 0.110 mm² | 0.115 mm² | +1.13 ns | routed |
| `rx_latch` (with its CORDIC; delay line as flip-flops) | 35 654 | 6030 | 0.68 mm² | 0.71 mm² | +1.21 ns | routed |
| `det_a` | 104 426 | 2166 | 1.16 mm² | 0.81 mm² | −2.46 ns | routed |
| `ltf_corr` | 154 776 | 7932 | 1.67 mm² | 1.22 mm² | +1.42 ns | routed |

(The flow reports "design area" as the cells' area after its own optimisation; for the two
largest blocks it is below the synthesis figure, which counts the cells yosys mapped before
the flow resized and removed buffers.)

**What it says**
- The small blocks close 160 MHz on 130 nm with 0.9 to 1.4 ns to spare.
- `det_a` does not: 2.5 ns short, about 115 MHz. The path is the one Vivado named
  (stage 3: the squares and P1·P2 into the constant multiply and the 80-bit compare). The
  block is 104 000 cells for one comparison per sample.
- `ltf_corr` closes, which it does not on the FPGA at the same
  clock (−1.9 ns, `rx_front.md`): a tree of adders in gates is not a carry chain in LUTs.
- **Area is the finding.** The receiver front's blocks so far are about 3 mm² of cells at
  130 nm (`ltf_corr` 1.2 to 1.7, `det_a` 0.8 to 1.2, `rx_latch` 0.7, the rest 0.2), before
  the decision engine's second correlator (ADR 0006, another `ltf_corr`), the history memory,
  and everything after acquisition. A Tiny Tapeout tile is 0.016 mm². This is the review's
  finding 4 in square millimetres: the multipliers of `ltf_corr` and `det_a` are used one
  clock in eight. It belongs in ADR 0008 (proposed in ADR 0007, decision 2) before the
  decision engine is built.
- `rx_latch` is 6030 flip-flops, 4672 of them the 73 × 64-bit delay line. As a two-port
  macro (`memory.md`, 2026-11-19) it would be a fraction of that.

**What the open flow refused, and what was changed**
- **Procedural `$error`.** The flow's SystemVerilog front end rejects `$error` inside
  `always` blocks. The simulation checks of `ram_1w1r` (collision) and `rx_latch`
  (`CHECK_TIMING`) said "synthesis drops them"; this synthesis does not. They are now inside
  `` `ifndef SYNTHESIS ``. Verilator does not define it, so the gates keep the checks: `make
  -C hw ram latch` unchanged, and D = 3 at R = 6 still stops on the timing check.
  Elaboration-time `$error` in generate blocks (parameter checks) is accepted.
- **Memories as flip-flops.** The flow stops at 4096 bits of inferred memory; `rx_latch`
  needs 4672. For this probe the limit was raised; the real answer is the macro.
- **A block too small for the power grid.** The scrambler at 40 % utilisation is narrower
  than the platform's top-metal straps; it was given a fixed 160 µm die.

**Power** (the flow's estimate at the typical corner with its default activity, 160 MHz; a
ranking, not a budget): `ltf_corr` 650 mW, `det_a` 191 mW, `rx_latch` 125 mW, `nco` 74 mW,
`cordic` 33 mW, `dc_block` 5 mW, `scrambler` 0.1 mW. About 1.1 W for these blocks at 130 nm,
most of it in the correlator's multipliers, which do useful work one clock in eight. For a
radio that flies on a drone this is the second reason, after area, to fold them.

**Open**
- All seven figures are now from routed designs (the table first held global-route estimates
  for the three large blocks: +0.94, −3.22 and +0.95 ns).
- `conv_encoder` (merged after these runs started) and `round_sat` (combinational: it needs
  a registered wrapper) are not in the table.
- One corner, one clock, default flow settings: this ranks the blocks, it does not sign
  anything off.
- Ring oscillators and the Tiny Tapeout harness (R0-14 (a)) are not started.

## 2026-11-21 · probe · the search correlator folded over 8 clocks

**What was run.** `ltf_corr` as folded for ADR 0008's decision 4 (`rx_front.md`, the same
date; sources at 9a2512e) through the same flow, image, platform, corner, clock (6.25 ns)
and settings as the entry above (`tools/syn/orfs_block.sh`'s configuration, 40 %
utilisation). By hand on the build server (`/data/radio-chip/asic/ltf_corr_fold`), which
was running a simulation on every core at the time; no gate reruns it.

| `ltf_corr` | Cells | Flip-flops | Area after synthesis | Design area, routed | Worst slack at 6.25 ns | Power (flow's estimate) |
|---|---|---|---|---|---|---|
| unfolded (the entry above) | 154 776 | 7932 | 1.67 mm² | 1.22 mm² | +1.42 ns | 650 mW |
| folded over 8 | 38 918 | 4507 | 0.60 mm² | **0.58 mm²** | **+1.23 ns** | 110 mW |

**What it says**
- The fold halves the block, it does not take it to ADR 0008's estimate of about 0.4 mm²
  ("the window plus an eighth of today's logic plus an allowance"): 0.58 mm² routed. Of
  the cells after synthesis 0.22 mm² are flip-flops (3072 of the window and 1435 others; the
  pipeline and control declare 1386: the selected entries 384, the multiplicands and taps
  288, 16 products 352, the sums 234, accumulator and output 96, control 32; where the
  other 49 come from was not looked up) and 0.09 mm²
  multiplexers (3567 two-way, most of them the window's shift enable, and 573 four-way, the
  slots' selection); the rest, about 0.29 mm², is the 16 multipliers, the adders and the
  tap table. The estimate left out the pipeline's registers and the selection.
- It closes 160 MHz with 1.2 ns, as the unfolded block did; on the FPGA part it now closes
  too (+1.80 ns, 20 DSP blocks, `rx_front.md`).
- The power figure is the flow's default-activity estimate, a ranking as before; 44 % of it
  is in the flip-flops and 26 % in the clock tree, so the window, which shifts one clock in
  eight, is where clock gating would act. No switching simulation has been run: ADR 0008
  signs no power target before one.
- Against ADR 0008's working target (one chain's front ≤ 2.5 mm²): this block is 0.18 mm²
  above its line in the estimate; the decision's correlator and `det_a` are still estimates.

**Open**
- The window as a shift register costs a multiplexer per bit and clocks 3072 flip-flops; a
  gated clock for it, or a memory with the 8 reads a clock that the slots need, has not
  been tried.
- One corner, default settings, no sign-off, as before.

## 2026-11-23 · probe · the Viterbi decoder (register exchange, a step a clock)

**What was run.** `hw/rtl/viterbi.sv` (R0-10, `viterbi.md` of this date; ADR 0010
decision 4 asked for this run before the blocks around the decoder) through the same flow,
image (1671deadac53), platform, corner, clock (6.25 ns) and settings as above
(`tools/syn/orfs_block.sh`, 40 % utilisation at the floorplan). By hand on the build server
(`/data/radio-chip/asic/viterbi`), beside a simulation on every core; about 40 minutes. The
sources were the branch's RTL one step before the version committed: since then the step
index's reset was removed and state 0's metric reset added (7 and 13 flip-flops' reset
logic); not rerun for that.

| `viterbi` | Cells | Flip-flops | Area after synthesis | Design area, routed | Worst slack at 6.25 ns | Power (flow's estimate) |
|---|---|---|---|---|---|---|
| register exchange, window 96 | 54 432 routed (90 973 after synthesis) | 7012 | 1.43 mm² | **0.96 mm²** | **+0.35 ns** | 241 mW |

**What it says**
- **It closes 160 MHz**, by 0.35 ns. The worst path is the add-compare-select loop (from
  a registered branch metric through a state's two sums, their comparison and the
  selection into a metric register); the best-state tree's three stages are not near it.
- **Area: 0.96 mm² routed, against ADR 0010's estimate of 0.5 to 0.7 mm².** Of it
  0.34 mm² are the 7012 flip-flops (5760 survivor bits, 832 metric bits, the tree's 282,
  the flush's 96, the rest input and control), 0.52 mm² combinational cells, 0.09 mm²
  clock and repair buffers. The 0.6 mm² of buffers after synthesis (the survivor bits'
  select drives 103 multiplexers a state) were mostly removed by the flow's repair. The
  estimate counted one multiplexer per survivor bit; there are two, because the cell
  library has no flip-flop with an enable: the survivor and metric registers hold on idle
  cycles through a second multiplexer each (about 6600 of the 13 400 two-way
  multiplexers after synthesis).
- That second multiplexer is what a gated clock for the 6592 survivor and metric
  flip-flops would remove (about 0.12 mm² by the cells' size, and their share of the
  power on idle cycles); clock gating goes through a wrapper in `hw/rtl/lib/` (CLAUDE.md),
  which does not exist yet. Not tried.
- The power figure is the flow's default-activity estimate, a ranking: 54 % combinational,
  30 % flip-flops, 17 % clock tree. Every survivor bit can toggle on every step, so this
  block's real figure needs a switching simulation more than most.
- The traceback memory of ADR 0010's alternative was not built; its "perhaps a third of
  the area" is still unchecked.
- One corner, default settings, no sign-off, as before.


## 2026-11-25 · probe · the receiver's data path, whole (`rx_data`)

**What was run.** `hw/rtl/rx_data.sv` with every block under it (PR C, #86, at c61b361: the
RTL as committed after its review) through the same flow, image (1671deadac53), platform,
corner, clock (6.25 ns, 160 MHz) and settings as the entries above (`tools/syn/orfs_block.sh`,
40 % utilisation at the floorplan, memories as flip-flops). By hand on the build server
(`/data/radio-chip/asic-top2`; its reports and logs kept in `asic-top2-keep`), about 2.5 hours; nothing else ran there but a first run of the
same top on the RTL before its review (ab2c1fa: σ 4 bits, the verdict's gate; 8 flip-flops and
a gate apart), used here only as a second placement: worst slack −1.17 ns. Its reports were not
kept, so its area is not quoted.

| `rx_data` | Cells | Flip-flops | Area after synthesis | Design area, routed | Worst slack at 6.25 ns | TNS | Power (flow's estimate) |
|---|---|---|---|---|---|---|---|
| the data path, c61b361 | 384 725 after synthesis | 26 493 | 4.61 mm² | **3.77 mm²** | **−1.77 ns** | −83.9 ns | 405 mW |

Flip-flops by block (the final netlist's instance names):

| Block | Flip-flops | What most of them are |
|---|---|---|
| `viterbi` | 7010 | survivors and metrics (its own probe: 7012, 0.96 mm² routed) |
| `rx_symbol` | 5620 | two slots of 64 words (memories as flip-flops) |
| `rx_deint` | 4789 | two banks of 48 × 48 bits (memories as flip-flops) |
| `rx_channel` | 4308 | the channel's and the gains' stores (memories as flip-flops) |
| `fft64` | 2712 | the delay lines (63 words) and the pipeline |
| `rx_track` | 1137 | the shared multiplier's operands, the pilot register, the state |
| the top level's own | 257 | the reader, the packet's state, the FFT's input register |
| `rx_signal`, `div_serial`, `div_share`, `rx_octets`, `cordic_iter`, `cordic_share` | 599 | |

The rows add up to 26 432; the other 61 flip-flops were not attributed (not looked up).

**What it says**
- **Area: 3.77 mm² routed, against ADR 0010's estimate of 1.5 to 2.0 mm² (± 40 %).** About
  12 000 of the 26 493 flip-flops are memories built of flip-flops (`rx_symbol`'s slots,
  2 × 64 × 32; `rx_deint`'s banks, 2 × 48 × 48; `rx_channel`'s stores, 64 × 36 + 64 × 15;
  plus `ram_1w1r`'s registered read words, about 210), out of the three blocks' 14 717: some
  0.6 mm² of flip-flops alone at the probe's 49 µm², before their write multiplexers and read trees. The ADR left them open ("macros or
  flip-flops; the macros' sizes not read from the PDK"); this run is the flip-flop end. The
  next figure to get is the same top with those stores as the PDK's SRAM macros (IHP SG13G2
  has them; the flow places macros, this probe has not tried).
- **It does not close 160 MHz: −1.77 ns, about 125 MHz.** The worst path is `rx_track`'s
  shared 24 × 44 multiplier in one cycle (`ma` → `mp`, 9.38 ns of arrival against 7.60 ns
  required); in the first run, placed differently, it was `rx_channel`'s 37 × 16 product of
  the tracker's constants (`pg` → `po`, −1.17 ns). Both are single-cycle products of wide
  operands in blocks that had not been through the flow on their own (BACKLOG lists them).
  A register in the middle of each product is the obvious fix: one edge more on every step
  that waits for the product (`rx_track` uses its multiplier on consecutive cycles in A0–A7),
  restated in the schedule; not tried.
- **Power: 405 mW** at the flow's default activity, a ranking only: 57 % flip-flops' internal
  power, 38 % the clock tree, 5 % combinational. The memories' flip-flops hold most of the
  time; a switching simulation and clock gating of the stores (the wrapper in `hw/rtl/lib/`)
  are what would make this figure mean something.
- One corner, default settings, no sign-off, as before. 34 nets over the flow's fanout limit
  after repair (no slew or capacitance violations).

**Open**
- `rx_track`'s and `rx_channel`'s products pipelined, the schedule restated, the gates rerun,
  then the flow again.
- The stores as SRAM macros (and the area of the macros themselves from the PDK).
- `fft64`, `rx_channel`, `rx_symbol`, `rx_track`, `rx_deint` and `rx_signal` through the flow
  each on its own, to know each one's share (this run counts flip-flops only).


## 2026-11-25 · probe · `rx_data` again, with the two products pipelined

The founder chose on 2026-11-25 to pipeline the two products that missed 160 MHz. This
probe reruns the same flow, image, platform, corner, clock (6.25 ns) and settings as the
entry above, by hand on the build server. Each run took about 2.5 hours.

| `rx_data` | Flip-flops | Design area, routed | Worst slack at 6.25 ns | TNS | Power (flow's estimate) | Worst path |
|---|---|---|---|---|---|---|
| c61b361 (the entry above) | 26 493 | 3.77 mm² | −1.77 ns | −83.9 ns | 405 mW | `rx_track` 24 × 44 in one cycle |
| 070dad4 (#90: `rx_track` in halves of ma, `rx_channel` in three stages) | 26 802 | 3.79 mm² | −1.71 ns | −82.0 ns | 408 mW | `rx_track` `mb` → `mpl`: a 12 × 44 half-product per cycle |
| d4ba06d (`rx_track`'s first stage in four 12 × 22 products) | 26 827 | 3.76 mm² | **−0.30 ns** | **−0.69 ns** | 405 mW | `fft64` stage 4 `q` → stage 5 `pre`: the twiddle's ROM and complex product in one cycle |

Reports and logs are kept on the server in `/data/radio-chip/asic-pipe-keep` and
`asic-mul4-keep`.

**What it says**
- **Splitting only ma's rows bought 0.06 ns.** A 12 × 44 product still has the full 44-bit
  width and its final adder. Splitting both operands (four 12 × 22 products, then a
  four-term sum) leaves `rx_track` off the worst paths. The latency is the same as #90's,
  so the schedule does not change.
- **`rx_channel`** no longer appears in the worst paths.
- **The data path now misses 160 MHz by 0.30 ns (about 153 MHz).** TNS is −0.69 ns, so only
  a few endpoints fail, all in `fft64`'s stage 5. That stage looks up the twiddle from the
  index and multiplies, in the cycle after stage 4's register. Two fixes are open:
  - register the twiddle one stage ahead, with no latency change (not tried);
  - put a register in the complex product, which adds an edge to the FFT's latency and
    restates the schedule.
- **Area and power are unchanged** (3.76 mm², 405 mW). The stores built of flip-flops are
  still about half of the flip-flops (the entry above).

**SRAM macros**
- **What the PDK offers.** The platform in the image has only single-port macros
  (`RM_IHPSG13_1P_*`: 64×64, 256×48, 256×64, 512×64, 1024×8/16/64, 2048×64, 4096×8/16).
  The smallest, 64×64, is 784.48 × 64.36 µm, which is 0.050 mm².
- **What the stores need.** They are 1-write 1-read (`ram_1w1r`). A count over the
  `rx_data` gate's 57 runs (instrumented in a private copy) shows how often each store reads
  and writes in the same cycle:

  | Store | Same-cycle read and write |
  |---|---|
  | `rx_symbol`'s two slots | 41 520 and 43 296 of about 90 000 writes |
  | `rx_deint`'s two banks | 564 each |
  | `rx_channel`'s `Hs` | 2149 |
  | `rx_channel`'s gains | 0 |

- **The consequence.** Only the gains' store fits a single-port macro as built. The other
  five need a change of architecture (banking, or a slot/bank discipline that never reads
  and writes the same macro in one cycle) before macros can be placed.
- **The size of the prize.** With one 64×64 macro for each of the six stores, the macros
  would take about 0.30 mm² plus halos, against roughly 0.6 mm² of flip-flops alone for
  the same bits, before their multiplexers.

**Open, for the founder**
- `fft64`'s stage 5: register the twiddle a stage ahead (no latency change), or pipeline
  the product (one edge more)?
- The stores: change `rx_symbol`, `rx_deint` and `rx_channel` to single-port access so they
  can be IHP macros, or keep flip-flops and accept the area?


## 2026-11-25 · probe · `rx_data` at 160 MHz, and with the PDK's two-port SRAM macros

These are two more runs with the same flow, image, platform, corner, clock (6.25 ns) and
settings as above, by hand on the build server. Reports are kept in
`/data/radio-chip/asic-fft-keep` and `asic-sram-keep`.

| `rx_data` | Flip-flops | Design area, routed | Worst slack at 6.25 ns | TNS | Power (flow's estimate) | Worst path |
|---|---|---|---|---|---|---|
| 5687060 (#92: `fft64`'s twiddle a stage ahead), stores as flip-flops | 26 891 | 3.74 mm² | **+0.16 ns** | **0** | 437 mW | `rx_symbol` `p1_slot` → `p2_ii` |
| 5687060, stores as SRAM macros (9 macros) | 14 712 | **3.00 mm²** (macros 0.41) | −3.29 ns | −171 ns | **237 mW** | an SRAM macro's read (`rx_symbol`'s slot) into the products in the same cycle |

**What it says**
- **The data path closes 160 MHz at 130 nm** with its stores as flip-flops. This is one
  corner (typical), default settings and no sign-off, as before. It took three changes, all
  without changing a value:
  - `rx_track`'s product in two stages of four 12 × 22 products (#90, #91);
  - `rx_channel`'s product in three stages (#90);
  - `fft64`'s twiddle registered a stage ahead (#92).
- **The PDK has two-port macros, and the stores fit them with no change of architecture.**
  The open PDK (IHP-Open-PDK at e73adb4, Apache-2.0, `ihp-sg13g2/libs.ref/sg13g2_sram`) has
  `RM_IHPSG13_2P_*` with one port per side and one clock on both. That is exactly
  `ram_1w1r`'s contract (`memory.md`, 2026-11-19). The flow's image ships only the
  single-port set, so the entry above wrongly concluded that a change of architecture was
  needed; with the two-port macros none is.
- **How the macros were used.** `tools/syn/ihp_sg13g2/ram_1w1r.sv` gives `ram_1w1r` a body
  for this flow alone: macros of 64 × 32 and 64 × 22 side by side, the cheapest mix for the
  width, with port A writing and port B reading. The macros' LEF, Liberty (typ/slow/fast)
  and GDS are passed as `ADDITIONAL_LEFS`, `ADDITIONAL_TYP_LIBS` (and slow, fast) and
  `ADDITIONAL_GDS` in the run's `config.mk`. The IHP platform reads macro libraries from the
  per-corner variables, not `ADDITIONAL_LIBS`; the first attempt failed in synthesis for
  that reason. RTL and gates are unchanged.
- **What the macros buy:**
  - 0.74 mm² of area (−20 %);
  - 12 200 flip-flops fewer;
  - about 200 mW at the flow's default activity (a ranking only, as before).
- **What they cost.** The macro's read takes 3.22 ns from its clock to `B_DOUT` (typical
  corner). `rx_symbol` multiplies the words it reads from its slots and from `rx_channel`'s
  `Hs` in the next cycle, as `ram_1w1r`'s latency of 1 allows, so that path misses by
  3.29 ns. The other consumers register what they read at once (`rx_symbol`'s gains read,
  `r2_g`; `rx_deint`'s banks behind a lane multiplexer), so they are not in this miss. The
  review of this entry pointed that out.
- **The way out** is a register between those reads and `rx_symbol`'s products: one more
  edge in `rx_symbol`'s latencies, with the schedule restated. A read latency of 2 for every
  store would also do it, but it is more than this run shows to be needed. Whether the
  registered reads then close 160 MHz is a further run.
- **The run.** The configuration is committed as `tools/syn/ihp_sg13g2/rx_data_sram.mk`,
  with the steps to repeat it. The script exited 1 at its very end, after the final report
  `6_report` and the merged GDS were written; the figures are from that report.

**Open, for the founder**
- The stores as macros at 160 MHz: register `rx_symbol`'s slot and `Hs` reads (one more
  edge in `rx_symbol`, the schedule restated, then a run with macros) for 0.74 mm² and about
  200 mW, or keep flip-flops?


## 2026-11-26 · probe · `rx_data` with the SRAM macros and `rx_symbol`'s reads registered

This is the same flow, image, platform, corner, clock (6.25 ns), settings and macro
configuration (`tools/syn/ihp_sg13g2/rx_data_sram.mk`) as the entry above, at 1dd55ed (#94:
`rx_symbol`'s slot and `Hs` reads registered; `hw/rtl` is the same on main at 486311b). The
run was by hand on the build server. Its reports, the final database and the list of failing
endpoints (`failing_endpoints.txt`, from `report_checks -format end -slack_max 0` on
`6_final.odb`) are kept in `/data/radio-chip/asic-sram2-keep`.

| `rx_data`, stores as SRAM macros (9 macros) | Flip-flops | Design area, routed | Worst slack at 6.25 ns | TNS | Failing endpoints | Power (flow's estimate) |
|---|---|---|---|---|---|---|
| 5687060, before #94 (entry above) | 14 712 | 3.00 mm² (macros 0.41) | −3.29 ns | −171 ns | 253 | 237 mW |
| 1dd55ed, `rx_symbol`'s reads registered | 14 794 | **3.05 mm²** (macros 0.41) | **−1.19 ns** (about 134 MHz) | −25.2 ns | 68 | 441 mW |
| 5687060, stores as flip-flops (entry above) | 26 891 | 3.74 mm² | +0.16 ns | 0 | 0 | 437 mW |

**What it says**
- **#94 did what it was for.** `rx_symbol`'s slot and `Hs` reads no longer appear among the
  failing paths. The worst slack goes from −3.29 to −1.19 ns.
- **It still misses 160 MHz with the macros.** The 68 failing endpoints are in three groups,
  all in `rx_channel`, `rx_symbol` and `rx_track`:
  1. **`rx_channel`'s first pass, a read, an add and a write in one cycle** (worst −1.19 ns):
     `Hs`'s macro answers 3.00 ns after its clock on this path (the entry above quotes
     3.22 ns: the read's delay depends on its load). `hs1 = word + L·T2` then goes back into
     the same store (`A_DIN`, 0.35 ns setup) and into `s2_re`/`s2_im`. With flip-flops this
     read was nearly free; with the macro, about 3.4 ns are left after it for the add, the
     write multiplexer and the wires (with this run's clock skew: launch 1.26 ns, capture
     1.79 ns).
  2. **`rx_channel`'s multiplier, the 37 × 8 products `mph`/`mpl`** (to −0.80 ns), and the
     sum `d = 9·no + ni` (to −0.11 ns).
  3. **`rx_symbol`'s `r6_mag`** (to −0.58 ns), `soft_v` (−0.03 ns), and `rx_track`'s `mlh`
     (−0.01 ns).

  Groups 2 and 3 are logic between flip-flops. They passed in the run with flip-flops (worst
  +0.16 ns), so the placement around the macros cost them about 1 ns or more (at least
  0.96 ns on `mpl`). That is one placement on one seed, and it may move from run to run.
- **Area:** 3.05 mm² against 3.74 with flip-flops (−18 %). The 82 flip-flops more than the
  previous macro run are #94's registers.
- **Power:** the flow's estimate is 441 mW, against 237 mW for the previous macro run and
  437 mW with flip-flops. The switching part is 141 mW against 40. #94 adds 82 flip-flops,
  which does not explain it. The clock tree differs visibly: 3 958 clock buffers against
  2 751 in the previous macro run, 148 fanout violations against 24
  (`finish__timing__drv__max_fanout`), and a worst VDD drop of 0.103 V against 0.010 V. That may account for the switching
  part. Until a run with real activity (a VCD from the gate's stimulus),
  this estimate should not be used to compare the runs, even as a ranking.
- **The run.** The script exited 1 at its very end, after `6_report` and the merged GDS were
  written, as before; the figures are from that report.

**Open, for the founder.** With the macros, 160 MHz needs at least the following. All of
these are proposals, and none has been decided:
- **Group 1 (−1.19 ns):** register `Hs`'s read before the first pass's add. That is one more
  edge between a T2 bin and its write. The 52 used bins of a window have distinct addresses,
  so no read meets a pending write. The next packet's first T1 write comes only after the
  block is back in READY, after `chan_valid`, long after the first pass's last write. Whether `chan_valid` moves depends on the slack between the
  first pass's last write and the second pass's first read, which needs checking against the
  gate. The alternative is to keep `Hs` as flip-flops: one store of 64 × 44 bits, about
  2 800 flip-flops.
- **Groups 2 and 3 (to −0.80 ns):** a fourth stage in `rx_channel`'s multiplier (its
  latencies restated or absorbed), and the same question for `rx_symbol`'s `r6_mag`. Or
  first try floorplanning: place the macros at the edge or near their users, by hand
  (`MACRO_PLACEMENT`). That changes no RTL, and it may be enough for the logic paths.
- **Or the stores stay flip-flops for now.** 160 MHz is R = 8 clocks a sample at 20 MS/s
  (ADR 0006, 0008). A slower clock is not a setting: ADR 0006's named fallback, R = 6
  (120 MHz), needs a third read port and L = 71, and every latency in µs grows by 8/6. It
  would be an architecture decision. The flip-flop build closes
  160 MHz today. The macros can be taken up again with the ASIC stage's floorplan, so the
  0.7 mm² is deferred rather than given up.

## 2026-11-26 · probe · `rx_data` with the SRAM macros placed by hand

The founder chose on 2026-11-26 to try placing the macros by hand first, with no RTL change.
This run uses the same flow, image, platform, corner, clock (6.25 ns), settings and RTL as the
entry above (`hw/rtl` on main at ddac8ed is the same as at 486311b). The only change is
`MACRO_PLACEMENT_TCL = tools/syn/ihp_sg13g2/rx_data_macros.tcl` in the run's `config.mk`. The
run was by hand on the build server. Its reports, the final database, the placement script
and the failing endpoints are kept in `/data/radio-chip/asic-mp40-keep`.

**Why this placement.** The automatic placement of the entry above (read back from its
`6_final.odb`) put all nine macros in three rows along the bottom edge, about 80 µm apart.
All of a macro's pins lie on one long edge (526 or 703 µm), so `rx_symbol`'s two slots sat
directly in front of `Hs`'s pins. Also, `Hs`'s high half was mirrored (R180) beside its low
half, so the add's carry from bit 21 to bit 22 crossed about 600 µm. On the worst path two
`o21ai_1` cells each drove about 70 fF, 0.52 ns each (0.75 to 0.8 ns with the buffer that
follows). The script places the macros in one row on the
bottom edge (pins up) and one on the top edge (pins down), so no macro faces another:
- bottom: `Hs` low half, then `Hs` high half, in bit order, then the gains `G`, then
  `rx_deint`'s bank 0;
- top: `rx_symbol`'s two slots, then `rx_deint`'s bank 1.

The positions are computed from the core box. A first attempt put the slots on the right
edge, rotated; the flow's `place_macro` stopped with MPL-0034 ("outside of the core") at a
position that fits only with the unrotated size (that log was not kept). A second run at
`CORE_UTILIZATION = 50` was set up but dropped, because the two rows do not fit that core
without rotation.

| `rx_data`, stores as SRAM macros (9 macros) | Design area, routed | Worst slack at 6.25 ns | TNS | Failing endpoints | Power (flow's estimate) |
|---|---|---|---|---|---|
| automatic placement (entry above) | 3.05 mm² | −1.19 ns | −25.2 ns | 68 | 441 mW |
| **placed by hand** | **2.99 mm²** (macros 0.41) | **−0.92 ns** (about 140 MHz) | **−10.3 ns** | 39 | 380 mW |
| stores as flip-flops (2026-11-25) | 3.74 mm² | +0.16 ns | 0 | 0 | 437 mW |

Flip-flops: 14 794, as in the entry above.

**What it says**
- **The placement bought 0.27 ns on the worst path and more on the logic paths, but not
  160 MHz.** The 39 failing endpoints are now all in `rx_channel` (33) and `rx_symbol` (6).
  `rx_track` no longer appears.
- **`rx_channel`'s first pass is still the worst** (`s2_re` −0.92 ns, `Hs`'s `A_DIN`
  −0.80 ns), but most of the path is now the flow's own repair, not the add. The launch
  clock reaches `Hs`'s `B_CLK` at 1.31 ns, and the macro answers at 4.37 ns (3.07 ns read).
  That leaves 3.12 ns to the required time (7.49 ns). Of the 4.04 ns after the read, about
  2.4 ns are a chain of 37 `buf_1` cells in series named `rebuffer*`, all within about
  25 × 65 µm next to `s2_re[8]`. The add and the multiplexer themselves take about 1.65 ns,
  so without the chain this path would pass by about 1.4 ns. The chain is not for hold: the
  endpoint's hold slack is +0.55 ns, and the repair after global routing reports no hold
  violations. That repair (`repair_timing` in `5_1_grt`) inserted 1 864 buffers. The other
  failing endpoints checked carry such buffers too: 39 and 40 on the worst paths to
  `s2_re[8]` and `Hs`'s `A_DIN[4]`, 14 to `s2_re[17]`, 48 to `mpl[20]` (cells on the path). Why the repair builds them,
  and what the path is once they are gone, has not been found yet. The previous run's worst
  path had no such chain.
- **The logic paths moved both ways:** `rx_channel`'s `mpl`/`mph` to −0.74 ns (was −0.80),
  `rx_symbol`'s `r6_mag` to −0.14 ns (was −0.58), but `d` to −0.25 ns (was −0.11). This is one placement on one seed. With flip-flops all of them passed.
- **Power:** the estimate is 380 mW (internal 259, switching 120). As in the entry above,
  it is not comparable between runs without real activity.
- One corner, default settings, no sign-off, as before. There are 15 nets over the flow's
  fanout limit and 4 capacitance violations after repair.

**Open.** First, why the flow's repair builds the buffer chains, and a run without them
(the repair's settings, no RTL change). If the paths then still fail, the founder chooses:
register `Hs`'s read before the first pass's add (whether `chan_valid` moves is to be
checked against the gate), or keep the stores as flip-flops until the ASIC stage.

## 2026-11-27 · probe · `rx_data` with macros: the repair's chains, and `Hs`'s add mapped by itself

Four runs after the entry above and one synthesis-only experiment, all with the same flow,
image, platform, corner, clock (6.25 ns), macros and hand placement. Runs A, B and C change
only the flow's settings (RTL on main at 91c8601). Run D adds one change of RTL with no
change of function: `hw/rtl` as in this entry's PR (branch commit f4a5865; the server's copy
was synchronised from that tree by checksum; later commits of the PR change comments only).
All were by hand on the build server; each run's `config.mk`, reports, logs, final database
and failing endpoints are kept in `/data/radio-chip/asic-rep{A,B,C,D}-keep` (A has no
endpoint list). The static-timing scripts and their outputs for the synthesis comparison are
in `/data/radio-chip/mp` (`s1.tcl`, `s1-base.out`, `s1-add.out`); the experiment's own
synthesis run was not kept, D's `1_synth.odb` is the same design.

| Run | Change against the hand-placed run | Worst slack at 6.25 ns | TNS | Failing endpoints | Design area, routed |
|---|---|---|---|---|---|
| hand-placed (entry above) | — | −0.92 ns | −10.3 ns | 39 | 2.99 mm² |
| A | `SKIP_INCREMENTAL_REPAIR = 1` (no timing repair after global routing) | −1.55 ns | −13.6 ns | 71 | 2.97 mm² |
| B | `SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split` (repair may not insert buffers) | −0.83 ns | −8.4 ns | 35 | 2.98 mm² |
| C | B and `ABC_CLOCK_PERIOD_IN_PS = 3000` | −0.83 ns | −8.4 ns | 35 | 2.98 mm² |
| **D** | B and `Hs`'s two adds each in a module of its own (`hw/rtl/lib/add_alone.sv`) | **−0.37 ns** (about 151 MHz) | **−1.2 ns** | **5** | 3.00 mm² |
| stores as flip-flops (2026-11-25) | | +0.16 ns | 0 | 0 | 3.74 mm² |

Flip-flops: 14 794 in every run.

**What the runs say**
- **The buffer chains were not the main cause (A, B).** With the repair after global routing
  skipped (A) everything is worse, and the worst path (`Hs` → `s2_re[8]`) still carries
  `rebuffer*` cells from the earlier repair steps. With buffer insertion forbidden (B) the
  worst path has 3 buffers in place of 37 and is still `Hs`'s: read at 4.34 ns, arrival at
  `Hs`'s `A_DIN[13]` at 8.69 ns against 7.85 required (−0.83 ns before rounding). The entry above said this path would
  pass by about 1.4 ns without the chain. That was wrong: it took the add's delay from a
  path whose add had been restructured by the repair.
- **The add is a ripple-carry chain, and it leaves synthesis that way.** In B and C the
  4.35 ns after the read are about 3.3 ns of carry (the group `a21oi`, `a21oi`, `a21o`,
  `o21ai`, `inv` repeated along the 18 bits) and about 1.0 ns for the sum bit, the write multiplexer and the
  way to the macro's pin. Static timing on C's `1_synth.odb` (before placement, no wires)
  shows the same chain: 5.0 ns after the read, slack −1.89 ns to `s2_im`. Yosys does read
  the flow's Kogge-Stone carry map (`lcu_kogge_stone.v` in the log); the chain is what ABC
  makes of it afterwards.
- **ABC's clock target does nothing in this flow (C).** The log shows `-D 3000` on the ABC
  command against `-D 6250` in B, and the result is B's to the last digit of the synthesised
  area (3 767 844.78 µm²), slack and TNS. No command in the flow's `abc_speed.script` uses
  the target. So C did not test the explanation it was run for.
- **Alone in a module, the add is mapped fast (the synthesis experiment, then D).** With each
  add in a module of its own, kept through synthesis, the same static timing after synthesis
  shows 13 cells and 1.19 ns after the read, slack +1.89 ns. The explanation that fits both
  results, not shown beyond them: ABC maps a module to the depth of its longest path and
  recovers area on every shorter one, and a macro's output is to it an input at time 0, so
  in the flattened design the add has "slack" up to the depth of the products. Synthesised
  area grows by 1.2 % (3 813 044 against 3 767 845 µm²), more than the two adds themselves
  (2 268 µm² each); where the rest comes from has not been looked at.
- **Routed (D): 5 failing endpoints against 35.** No endpoint behind `Hs`'s read is
  among the twelve worst paths (all others at 0.00 ns or better). The five that fail are all
  `rx_channel`'s `mpl`, the 37 × 8 product of the multiplier's second stage, flip-flop to
  flip-flop: about 40 cells, 6.5 ns, −0.37 ns at `mpl[43]`. Close behind and passing:
  `rx_symbol`'s `r6_mag` (+0.04 ns), `rx_track`'s `y0` (+0.14 ns).
- **Power:** the flow's estimate is 374 mW (A), 376 mW (B, C) and 245 mW (D; switching 45 mW
  against 119). Why D's is lower is not known; as before, it is not comparable between runs
  without real activity.
- One corner, default settings, no sign-off, as before. After D: 21 nets over the fanout
  limit, 3 capacitance violations.

**The change of RTL (D).** `hw/rtl/lib/add_alone.sv` is `y = a + b` with yosys's
`keep_hierarchy` attribute; `rx_channel` uses it for the first pass's two adds. Gates on the
changed RTL: `make -C hw rx_channel` (338 packets × 3 passes, 8293 quotients, PASS),
`make -C hw rx_data` (58 runs, 590 038 cycles, 0 mismatches), `make -C hw lint` clean. The
mutant `y = a − b` fails `rx_channel`. `tools/syn/ihp_sg13g2/rx_data_sram.mk` lists the new
file; D's `config.mk` is that file with the two lines `MACRO_PLACEMENT_TCL` and
`SETUP_MOVE_SEQUENCE` above (both now named in that file's header).

**Open.** A run E is in flight: D with the flow's default repair moves (buffers allowed
again), to see whether the repair closes `mpl` now that `Hs`'s path no longer asks for the
chains. If `mpl` still fails, the choices are the founder's: split the multiplier's second
stage further (a change of RTL, latency to be checked against the gate), or accept about
151 MHz with macros in this flow until the ASIC stage. The rule "an add or a product behind
a macro's read goes in a module of its own" may apply to other stores' reads; not surveyed.

## 2026-11-27 · probe · `rx_data` with macros closes 160 MHz: the products mapped by themselves

See 2026-11-28 below: one of four placement seeds fails this run's constraints (−1.00 ns,
the port path `end_stamp` → `rx_age`).

"Closes" here is what it was in the entries above: the typical corner (1.2 V, 25 °C), one
seed, the flow's default settings, no sign-off.

Runs E to I after the entry above, same flow, image, platform, corner, clock (6.25 ns),
macros and hand placement; from E on with the flow's default repair moves (the line
`SETUP_MOVE_SEQUENCE` of runs B to D removed). E is the RTL of main at f72fbb8. F and G were
run on scratch trees on the build server (`/data/radio-chip/src-mul`, `src-sym`: the same
logic as this entry's PR, with the new modules written inside `rx_channel.sv` and
`rx_symbol.sv` and the product's widths fixed, not parameters). **I is the RTL of this
entry's PR (branch commit 8f9cbb8; the server's copy was made from that tree and is called
`src-pr98`, a name given before the PR had a number: #98 is another PR; later commits of
the PR change comments only)**, with the source list of `tools/syn/ihp_sg13g2/rx_data_sram.mk`.
Each run's `config.mk`, reports, logs, final database and endpoint list are kept in
`/data/radio-chip/asic-rep{E,F,G}-keep` and `asic-{I,G55}-keep`; H2's and G65's directories
(`asic-H2`, `asic-G65`) are left as they stopped. G55, G65, H2 and I were started with
`tools/syn/probe_run.sh` at 8 threads each, the others by hand. H and H2 are apart from the
rest: the RTL of main at 91c8601 (before `add_alone`), with two of the flow's options.

| Run | Change | Worst slack at 6.25 ns | TNS | Failing endpoints | Design area, routed |
|---|---|---|---|---|---|
| D (entry above) | adds alone, repair without buffer moves | −0.37 ns | −1.2 ns | 5 | 3.00 mm² |
| E | D with the default repair | −0.34 ns | −1.1 ns | 4 | 3.01 mm² |
| F | E and `rx_channel`'s two 37 × 8 products each in a module | −0.12 ns | −0.12 ns | 1 | 3.01 mm² |
| G | F and `rx_symbol`'s six \|m\|·q products each in a module | **+0.33 ns** | 0 | 0 | 3.06 mm² |
| **I** | G's logic as committed (8f9cbb8) | **+0.33 ns** | 0 | 0 | 3.06 mm² |
| G55 | G with `PLACE_DENSITY = 0.55` | +0.31 ns | 0 | 0 | 3.05 mm² |
| stores as flip-flops (2026-11-25) | | +0.16 ns | 0 | 0 | 3.74 mm² |

Flip-flops: 14 794 in every run.

**What the runs say**
- **The default repair does not close `mpl` (E).** With buffers allowed again the four
  failing endpoints are all `rx_channel`'s `mpl`, as in D.
- **The product has the add's disease (F).** Static timing after synthesis, before placement
  (`/data/radio-chip/mp/s2.tcl`, `s2-base.out`, `s2-mul.out`): `mqb` → `mpl` is 8.13 ns deep
  in the flattened design (slack −2.00 ns) and 2.98 ns with each 37 × 8 product in a module
  of its own (slack +3.14 ns). Routed, no `rx_channel` endpoint fails; the one that does is
  `rx_symbol`'s `r5_m` → `r6_mag[3][7]`, the |m|·q product, −0.12 ns.
- **With the six |m|·q products in modules as well, nothing fails (G, I).** G's worst paths:
  `end_stamp` → `rx_age` +0.33 ns, `u_sym.cur_down` → `soft_v` +0.34, the Viterbi decoder's
  `metric` → `ma` +0.35 and `bm_pm` → `path` +0.38, `r5_m` → `r6_mag` +0.39. So the margin is
  no longer one path's: five groups sit within 0.1 ns of each other. I, on
  the committed RTL and at 8 threads, is G to the last digit printed: the same slack, worst
  paths, design area (3 056 077 µm²), synthesised area and power estimate.
- **Synthesised area** (µm², yosys): 3 767 845 with nothing wrapped, 3 813 044 with the adds
  (E), 3 823 782 with `rx_channel`'s products (F), 3 760 057 with all of them (G). Why the
  last step makes it smaller has not been looked at.
- **Placement density (G55, G65).** At 0.65 the estimates before routing were worse at every
  stage (−0.78, −0.14, −0.46 ns after placement, clock tree and global routing, against G's
  −0.22, +0.01, −0.16) and the run was stopped there. At 0.55 they were close to G's after the clock tree and
  global routing and 0.13 ns worse after placement (−0.35, 0.00, −0.15), and the run ends at +0.31 ns with other paths on top: `rx_track`'s `err` → `mb`
  (+0.31) and `err` → `y0`, the decoder's `bm_pp` → `path`, the CORDIC's `state` → `x`.
  The repair works until nothing fails and no further, so about +0.3 ns over many groups
  may be where it stops rather than what the design has; not looked at.
- **Power:** the flow's estimate is 245 mW (E), 280 mW (F), 239 mW (G); not comparable
  between runs without real activity, as before.
- One corner, default settings, no sign-off, as before. After G: 20 nets over the fanout
  limit, 2 capacitance violations, no slew, setup or hold violation.

**The common cause, as far as it was looked for.** The flow maps with ABC through
`abc_speed.script` (`&st; &dch; &nf`, then five rounds of `&st; &syn2; &if -g -K 6;
&synch2; &nf`, then `buffer; upsize; dnsize`). No command in it takes the clock target (run
C above), so `&nf` has no target to map to. The reading that fits the test below, not checked against
ABC's source: it maps for the best depth it finds for the module's longest path and recovers
area on every shorter one. A small test (`/data/radio-chip/abct`: `src/t.sv`,
`run.sh`, the script variants in `scripts/`, one synthesis each, static timing before
placement), without any macro:

| Module | ABC script | The 18-bit add, flip-flop to flip-flop |
|---|---|---|
| the add alone | the flow's | 9 cells, 1.14 ns |
| the add beside a 37 × 8 product | the flow's | 25 cells, 2.52 ns (the product: 29 cells, 3.15 ns) |
| the same | only the first `&nf`, no rounds | 18 cells, 1.85 ns |
| the same | the rounds without `&syn2` and `&synch2` | 18 cells, 1.91 ns |
| the same | `&nf -F 1` | 24 cells, 2.41 ns |
| the same | the flow's, with `SWAP_ARITH_OPERATORS = 1` | 11 cells, 1.24 ns |

In this one test module the add is mapped more than twice as slow beside a deeper path that
shares nothing with it. The restructuring rounds account for about 0.6 ns of that; area
recovery for at most 0.1 ns in the one variant that ran (`&nf -F 0`, none at all, ends ABC
with status 86 in this image). That fits `Hs`'s add, where the macro's read (3.07 ns) is
outside what ABC sees. **It is not shown for the products**: `mqb` → `mpl` was 101 cells and
8.13 ns after synthesis in the flattened design, and no deeper path of that design has been
named that would leave it such room (static timing on the synthesised database without
buffering puts the decoder's enables on top at over 100 ns, which says nothing). What is
measured is only that each operator, alone in a module, comes out fast.

**The flow's own option, tried once and not pursued (H, H2).** `SWAP_ARITH_OPERATORS = 1` with
`OPENROAD_HIERARCHICAL = 1` keeps every operator as a module in several architectures and
lets the repair swap them (the flow's documentation calls it in development). No change of
RTL (main at 91c8601). H stopped at macro placement: the synthesised area fell to
2.94 mm² (from 3.77), the core sized by utilisation shrank, and the hand placement's
coordinates fell outside it (`MPL-0034`). H2, with the die and core of the earlier runs
fixed (`DIE_AREA = 0 0 3122.54 3122.54`, `CORE_AREA = 17.5 17.5 3105.04 3105.04`), was
stopped after the clock tree: −7.97 ns after placement, −4.92 ns after the clock tree, 2000
or more failing endpoints (the list is cut there), the worst `fft64`'s `pre` → `fr` at 11.2 ns of logic, then the decoder's
`path` (1448 or more endpoints) — paths that pass by themselves in every other run. The repair's
log has `ODB-0453` (a module cannot be swapped: 68 ports against 54). H2 was never routed, the two
options were not tried apart, and in the small test above the first of them gives the best
add; the smaller synthesised area is unverified.

**Reading a run early.** The worst slack the flow reports after placement, the clock tree
and global routing, against the final one (ns):

| Run | placement | clock tree | global routing | final |
|---|---|---|---|---|
| A | −1.91 | −1.19 | −1.98 | −1.55 |
| B | −1.91 | −1.61 | −1.76 | −0.83 |
| D | −1.06 | −0.84 | −1.05 | −0.37 |
| E | −1.06 | −0.72 | −0.97 | −0.34 |
| F | −0.36 | −0.13 | −0.63 | −0.12 |
| G | −0.22 | +0.01 | −0.16 | +0.33 |

The estimate after global routing is 0.4 to 0.9 ns below the final slack and keeps the order
of all six; the clock tree's inverts A and B; placement's separates only changes of RTL (A
and B, D and E are the same there). They rank variants; they decide nothing. A run took 88
minutes at the server's default thread count (F: synthesis 6, floorplan and placement 18,
clock tree 3, global routing 15, detailed routing 35, the final report 11).

**The change of RTL.** `hw/rtl/lib/mul_alone.sv` (`y = a · b`, unsigned, exact) and
`hw/rtl/lib/absmul_alone.sv` (`y = |m| · q`), both with yosys's `keep_hierarchy`, as
`add_alone` is; `rx_channel` uses the first for the two byte products of its multiplier's
second stage, `rx_symbol` the second for the six of its stage r6. No change of function or
latency. Gates at branch commit 8f9cbb8: `make -C hw rx_channel` (338 packets × 3 passes, 0 mismatches,
PASS), `make -C hw rx_symbol` (127 packets × 2 passes, 0 mismatches), `make -C hw rx_data`
(58 runs, 590 038 cycles, 0 mismatches), `make -C hw lint` clean. Mutants: in `mul_alone`,
`b ^ 1` fails `rx_channel`, and `a` cast one bit narrower is equivalent (a is 37 bits, the
product is still taken in 45); the two instances' bytes swapped in `rx_channel` fail it; in
`absmul_alone`, `~m` for `−m` and `q >> 1` each fail `rx_symbol`; the six instances in
reverse order in `rx_symbol` fail it. 5 of 6, one equivalent.

**Open.** The margin is +0.33 ns at one corner with one seed, five groups of paths within
0.1 ns of each other; a denser placement (0.65) was 0.3 ns worse after global routing. Whether the rule
("an operator that must be fast goes in a module of its own in this flow") should be
applied to the next groups (the decoder's compare-select, `rx_symbol`'s rounding) is not
decided. The power estimate's drop at D and its changes since (245, 280, 239 mW), and
the synthesised area's changes, are unexplained.

## 2026-11-28 · probe · `rx_data` with macros over four placement seeds

Run I of the entry above again with the flow's
`GPL_RANDOM_SEED` at 1, 2, 3 and 4 and nothing else changed: the same RTL (the server's
`src-pr98`, which is main at f0ad070 but for comments), config, macros and hand placement,
typical corner, no sign-off. Started together with `tools/syn/probe_run.sh` at 8 threads
each (`start S<n> I /data/radio-chip/src-pr98 GPL_RANDOM_SEED=<n>`); kept in
`/data/radio-chip/asic-S{1,2,3,4}-keep`. Four at once took 173 to 201 minutes each by the
flow's own count, against about 90 for one alone.

| Seed | After placement | clock tree | global routing | Final worst slack | Failing endpoints | Worst register-to-register path |
|---|---|---|---|---|---|---|
| 1 | −0.22 | +0.01 | −0.16 | +0.33 ns | 0 | +0.34 ns, `u_sym.cur_down` → `soft_v` |
| 2 | −0.29 | 0.00 | −0.07 | +0.35 ns | 0 | +0.35 ns, `u_sym.r5_m` → `r6_mag` |
| 3 | −0.42 | −0.21 | −1.36 | **−1.00 ns** | 1 | +0.30 ns, `u_vit.bm_pp` → `path` |
| 4 | −0.46 | +0.01 | −0.09 | +0.25 ns | 0 | +0.25 ns, `u_vit.bm_pp` → `path` |

**What the runs say**
- **Seed 1 is the default:** S1 is run I to the last digit printed (slack, worst paths,
  design area 3 056 077 µm², power estimate).
- **No endpoint at a flip-flop fails in any seed** (the endpoint lists); the worst
  register-to-register path in each run's list of worst paths is +0.25 to +0.35 ns, and its
  group changes with the seed (the soft values, |m|·q, the decoder's compare-select).
- **Seed 3 fails on one path that is not between flip-flops:** the input port `end_stamp` to
  the output port `rx_age[5]`, through combinational logic only
  (`rx_age = adc_count − end_stamp`, `rx_data.sv`). The probe's constraint file (written by
  `tools/syn/orfs_block.sh`) gives every input and every output 20 % of the period as
  external delay, a placeholder chosen for the probe, not a requirement of the receiver; so
  this path has 3.75 ns, not 6.25. The path is 3.37 ns in S1 (+0.33 ns, also that run's
  worst path) and 4.68 ns in S3, where 50 lines of the path report name cells the flow
  inserted (rebuffer, split, clone, wire); how many cells that is and which step put them
  there was not counted. Only bit 5 of the sixteen fails. Why it is 1.3 ns slower than in S1
  has not been looked at: the pins' positions in S1 and S3 were not compared (the config
  constrains none). The estimate after global routing was already S3's worst by far
  (−1.36 ns); that it is the same path was not checked.
- So the earlier entry's "+0.33 ns" was this port-to-port path, whose budget is the probe's
  assumption. By the two modules' headers `adc_count` and `end_stamp` are both registers of
  `rx_handoff` on the same clock and `rx_age` is meant for the MAC; no top level joins them
  yet and the MAC does not exist, so the real budget on the output side is unknown.
- Design area 3.04 to 3.06 mm², power estimate 239 mW in all four, 19 to 21 nets over the
  fanout limit, 2 to 6 capacitance violations.

**Open (the founder's).** What `rx_age`'s path should be held to:
(a) keep the RTL and take the placeholder out of the probe: the real budget on the three
input buses (`adc_count`, `end_stamp` behind `rx_handoff`'s registers), and pin positions
for them; the output side stays a guess until there is a MAC;
(b) register `rx_age` in `rx_data`. `rx_age_valid` is combinational from `rx_end` and the
age changes every sample, so this either moves the age off `rx_end`'s cycle, against the G0
choice of 2026-11-25, or computes it a cycle early: a change of the golden model's
`rx_end_age`, not only of a latency;
(c) nothing until the block above `rx_data` goes through the flow with it.
Seeds were tried at one density and one corner only.

## 2026-11-28 · probe · `rx_age`'s pins in one group, its inputs at their own delay

The founder chose (a) of the entry above (2026-11-28): the RTL stays, the probe's set-up
changes. No change of RTL, model or vectors; the source is the same tree as for the seeds
(`src-pr98`; `git diff f0ad070 HEAD -- hw/rtl` is empty).

**What seed 3's failure was.** Read from the kept databases (pin boxes of `6_final.odb`):
in S1 the 48 pins of `adc_count`, `end_stamp` and `rx_age` are all on the left edge, in
bit order within 560 µm; in S3 the pin placer split each bus, eleven bits on the left edge
and five on the top edge (x ≈ 930 to 960 µm, y = 3100), bit 5 among the five. The path to
`rx_age[5]` there holds 49 `rebuffer` cells in series, 0.06 to 0.12 ns each, about 3.5 ns
of its 4.68: the borrow from the low bits crossing to the top edge. So the failure was
where the probe let the pins fall, not the subtraction.

**What changed in the probe** (commit 93a244e, `tools/syn/`):
- `ihp_sg13g2/rx_data_io.tcl` (the flow's `IO_CONSTRAINTS`): the three buses as one ordered
  group on the left edge, a bit of each side by side. Every other pin is left to the placer.
- `ihp_sg13g2/rx_data_io.sdc`: 0.5 ns of external delay on `adc_count` and `end_stamp` in
  place of the placeholder's 1.25. Both are registers of `rx_handoff` with no logic behind
  them; the flip-flops on S1's worst paths have 0.17 to 0.43 ns from clock to output (39
  of them, median 0.25), and the rest of the 0.5 is an allowance for the wire between the
  blocks, chosen, not measured: `rx_handoff` and `rx_data` have not been placed together.
  **Two buses, not the three the entry above says:** every other input of `rx_data` from
  `rx_handoff` has logic behind it (`rx_handoff.sv`: `out_valid`, `out_re`, …) and stays on
  the placeholder, as do all outputs, `rx_age` included: there is no MAC.
- `orfs_block.sh` appends a block's `io.sdc` to the constraints it writes.

**The budget by itself, on the old databases** (static timing on S1 to S4's final
databases and parasitics with the 0.5 ns set on the two buses, nothing rerun; server,
`/data/radio-chip/mp/tri.tcl`):

| Seed | `rx_age` worst | Run's worst slack |
|---|---|---|
| 1 | +1.08 ns | +0.34 ns |
| 2 | +1.20 ns | +0.35 ns |
| 3 | **−0.25 ns** (`rx_age[5]`) | −0.25 ns |
| 4 | +1.19 ns | +0.25 ns |

The budget alone does not close seed 3; the pins are needed.

**Four seeds again with both** (runs P1 to P4: the S runs' set-up plus
`IO_CONSTRAINTS` and the appended delay, `probe_run.sh start P<n> ioT
/data/radio-chip/src-pr98 GPL_RANDOM_SEED=<n>` from a template `ioT` made of S1's set-up;
four at once, 8 threads each, 10 953 to 11 844 s each by the flow's count; typical corner, no
sign-off; kept in `/data/radio-chip/asic-P{1,2,3,4}-keep`):

| Seed | After placement | clock tree | global routing | Final worst slack | Failing endpoints | Worst path | `rx_age` worst |
|---|---|---|---|---|---|---|---|
| 1 | −0.57 | +0.02 | −0.08 | +0.32 ns | 0 | `u_vit.bm_pp` → `path` | +1.12 ns |
| 2 | −0.34 | 0.00 | −0.23 | +0.24 ns | 0 | `u_vit.bm_pm` → `path` | +1.14 ns |
| 3 | −0.45 | 0.00 | −0.12 | +0.28 ns | 0 | `u_vit.bm_pm` → `path` | +0.96 ns |
| 4 | −0.27 | +0.01 | −0.11 | +0.31 ns | 0 | `u_vit.bm_pm` → `metric` | +1.14 ns |

**What the runs say**
- **All four seeds close 160 MHz with no failing endpoint**, +0.24 to +0.32 ns, and the
  worst path of each is now between flip-flops (the decoder's compare-select in all four).
- **The pins went where asked:** 48 pins on the left edge in one run of 39.5 µm in each
  run (`3_2_place_iop.tcl`; in P3 y = 1762.7 to 1802.2 µm).
- **`rx_age` has +0.96 to +1.14 ns** against 0.5 ns in and the placeholder's 1.25 ns out;
  its path is 3.36 to 3.54 ns from port to port, the worst bit is bit 15 (the whole borrow
  chain) and no cell of the path is one the flow's repair inserted (the path reports,
  `asic-P3-keep/age_P<n>.out`). Of the 1.25 ns assumed for the MAC about 1 ns more is
  free; that is the figure a MAC's use of `rx_age` has to fit, at this corner.
- **The other placeholder ports** are no closer than +0.65 ns (`rx_end` and `rx_end_info`
  in P4; `in_ready`'s flip-flop from the inputs +1.15 ns or more).
- The pin group moved the rest of the placement: the per-seed slacks are not S1 to S4's
  (seed 2 was +0.35, is +0.24), all inside the spread the seeds showed before.
- Design area 3.05 to 3.06 mm², power estimate 239 mW, 15 to 27 nets over the fanout
  limit, 2 to 7 capacitance violations, one slew violation (P2).

**Not shown.** The 0.5 ns is an allowance, the output side a guess; one corner, one
density, four seeds; the subtraction left synthesis as a borrow chain (3.4 ns for 16 bits)
and was not put in a module of its own as the adds of 2026-11-27 were, since it fits.
**Open:** the same question returns with the block above `rx_data` (`rx_handoff` beside
it, then a MAC), where the real wire and the real output budget exist.

## 2026-11-28 · probe · the data path's six blocks, each alone

`BACKLOG.md` asked for `fft64`, `rx_channel`, `rx_symbol`, `rx_track`, `rx_deint` and
`rx_signal` through the open flow by themselves. No change of RTL, model or vectors: the
source is main at e87bec3 (`git archive HEAD hw/rtl`, on the server `src-e87bec3`).

**What was run.** Each block as its own top level, the same image (1671deadac53), platform,
corner (typical), clock (6.25 ns) and settings as `rx_data` (40 % utilisation at the
floorplan, density 0.60, the stores as the PDK's SRAM macros through
`tools/syn/ihp_sg13g2/ram_1w1r.sv`, the macros placed by the flow, not by hand). Set up and
started by `tools/syn/ihp_sg13g2/blocks.sh /data/radio-chip/src-e87bec3` (new; runs
`b_<block>` of `probe_run.sh`), six at once with 5 threads each; 268 to 3170 s a run by the
flow's count, about 55 minutes in all. Kept in `/data/radio-chip/asic-b_<block>-keep`.
`rx_deint` did not start at 40 %: its 703 µm macro with the placer's 40 µm halo does not
fit a 703 µm core, so its die was given (860 × 720 µm, in the script). Every port has the
placeholder of 20 % of the period as external delay a side, so only the paths between
flip-flops (and macros) say something about the block; the slack by kind of path is from
static timing on each final database and its parasitics (server,
`/data/radio-chip/tools/blk_paths.sh`).

| Block | Design area, routed | of it macros | Flip-flops | Worst slack, flip-flop to flip-flop | its path | Input to flip-flop | Flip-flop to output | Power (flow's estimate) |
|---|---|---|---|---|---|---|---|---|
| `fft64` | 0.472 mm² | none | 2783 | **+0.45 ns** | stage 3's twiddle product (`bi` → `pim`) | +3.66 | +2.56 | 42 mW |
| `rx_channel` | 0.383 mm² | 0.118 (3) | 1204 | **+0.78 ns** | the square `s2_im` → `s3_pi` | +1.81 | +0.89 (`Hs`'s read to `hs_rdata_re`) | 22 mW |
| `rx_symbol` | 0.700 mm² | 0.105 (2) | 1569 | **+0.48 ns** | a \|m\|·q product (`r5_m` → `r6_mag`) | +2.41 | +2.35 | 63 mW |
| `rx_track` | 0.242 mm² | none | 1294 | **+0.46 ns** | into the multiplier's operand (`pm` → `mb`) | +2.32 | +3.00 | 39 mW |
| `rx_deint` | 0.206 mm² | 0.184 (4) | 87 | **+2.12 ns** | bank 1's read → `v_b` | +3.36 | +3.74 | 6 mW |
| `rx_signal` | 0.042 mm² | none | 225 | **+1.99 ns** | the symbol count (`z` → `sig_symbols`) | +3.24 | +4.43 | 4 mW |

No block has a path from an input to an output without a flip-flop, and none has a failing
setup endpoint. The estimates before routing were, as for `rx_data`, about 0.5 ns below
the final figure where they were near zero (`fft64` −0.09 and `rx_track` −0.03 after global
routing).

**What the runs say**
- **Each of the six closes 160 MHz alone**, the closest by 0.45 ns (`fft64`, `rx_track`,
  `rx_symbol`), where `rx_data` as a whole closes by 0.24 to 0.32 ns on the decoder's
  compare-select (the entry above). The worst path of each block is one of the products
  the earlier entries worked on, or a macro's read.
- **Area by block, which `rx_data`'s flattened netlist does not give:** `rx_symbol` is the
  largest (0.70 mm², 0.46 of it combinational cells: the six products and the rotation),
  then `fft64` (0.47 mm²: 0.29 combinational, 0.14 its 2783 flip-flops, the delay lines
  among them), `rx_channel` 0.38, `rx_track` 0.24, `rx_deint` 0.21 (nine tenths its four
  macros), `rx_signal` 0.04. The six sum to 2.05 mm²; with the decoder's 0.96 mm² of
  2026-11-23 (an older tree, alone) 3.01 mm², against `rx_data`'s 3.05 mm², which also
  holds the CORDIC, the divider, the arbiters and `rx_octets`. The sums agree to within
  what blocks placed alone at 40 % can show.
- **One hold violation, in `rx_channel`:** −0.016 ns at `Hs`'s write address
  (`s1_k[0]` through one multiplexer to the macro's `A_ADDR[0]`; the macro asks 0.45 ns of
  hold, the flow repairs hold to a margin of zero before detailed routing and found none
  then). The same run with `HOLD_SLACK_MARGIN = 0.1` (`b_rx_channel_h`, three hold buffers
  inserted after the clock tree) has no hold or setup violation, +0.84 ns, the same area.
  `rx_data`'s four runs P1 to P4 report no hold violation; they ran with the zero margin
  too, so that is by placement, not by margin.
- **`rx_channel`'s `Hs` read has +0.89 ns to the block's pins** with 1.25 ns assumed
  outside: the macro's read (3.2 ns) leaves little for whatever the reader does in the
  same cycle. Inside `rx_data` the reader is `rx_symbol`'s register (2026-11-25), which is
  why it closes there; the figure is the reason that register exists, seen again.
- Other violations, none of timing: fanout 4 (`fft64`), 2 (`rx_symbol`); slew 2
  (`rx_channel`), 3 (`rx_symbol`), 19 (`rx_deint`); capacitance 1, 3 and 2 in the same
  three. `rx_track` and `rx_signal` have none.
- The power figures are the flow's default-activity estimates and rank only (the decoder
  alone was 241 mW by the same estimate, `rx_data` whole 239 mW).

**Not shown.** One seed, one corner, no sign-off; the port figures are against a
placeholder, not a neighbour; the macros are where the flow put them, not where
`rx_data_macros.tcl` puts them, and `rx_deint`'s die is a choice. `cordic_iter`,
`div_serial`, the two arbiters and `rx_octets` were not run alone (not asked; about 0.02 mm² of named cells,
mostly flip-flops, between them in `rx_data` P1). **Open:** a hold margin above zero for the runs
with macros (it cost nothing here); the founder's call with the next run of `rx_data`.

## 2026-11-28 · probe · `rx_handoff` with its history as a macro, and with `rx_data`

The block above `rx_data` in the receiver is `rx_handoff` (with `dc_estimate`); the two
were run through the open flow, first `rx_handoff` alone, then both joined at their ports.
Two changes of RTL came out of it, neither of function, model, schedule or vectors; their
gates and mutants are in `rx_front.md` (this date, the entries on `rx_handoff`'s history and on S·d*).

**What was run.** The image, platform, corner (typical), clock (6.25 ns), 40 % utilisation
and density 0.60 of the entries above; `HOLD_SLACK_MARGIN = 0.1` in every run here; every
port with the placeholder of 20 % of the period as external delay a side. Started with
`probe_run.sh`, kept in `/data/radio-chip/asic-<run>-keep`; slack by kind of path from
`/data/radio-chip/tools/blk_paths.sh` on each final database.
- `rx_handoff` alone: `b_ho_f` (main e87bec3, the history as flip-flops), `b_ho_m` (the
  same RTL, the history as the PDK's `RM_IHPSG13_2P_512x32_c2_bm_bist` through
  `tools/syn/ihp_sg13g2/ram_1w1r.sv`, which now builds one for a memory of 65 to 512 words
  and up to 32 bits), `b_ho_m2` (cb1191a: the four adds `s1/s2 += w` and the two
  subtractions `y0 = w − dc` as `add_alone`).
- Both blocks: `tools/syn/ihp_sg13g2/rx_handoff_data.sv` (new; the two modules joined by
  their own port names, nothing between them; for the probe only, not the chip's RTL and
  not simulated), ten macros placed by `rx_handoff_data_macros.tcl` (`rx_data`'s nine as
  before, the history on the left edge at mid height), `rx_age`'s 16 pins one ordered
  group (`rx_handoff_data_io.tcl`). `HD1`: cb1191a, seed 1. `HE1` to `HE3`: 75e896b
  (`dc_estimate`'s four products of S·d* as `smul_alone`), seeds 1 to 3. The four at once,
  8 threads each, 3.6 to 4.2 h by the wall clock. The server's trees were checked against
  the commits by the hash of `dc_estimate.sv` and `rx_handoff.sv` (and `smul_alone.sv`).

| Run | Design area, routed | of it macros | Flip-flops | Worst slack, flip-flop to flip-flop | its path | Failing endpoints (sum) | Flip-flop to output | Worst hold | Power (flow's estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `b_ho_f` | 1.659 mm² | none | 13 767 | **+0.26 ns** | `d_im` → `m_ri` | 0 | n/a | +0.19 | 479 mW |
| `b_ho_m` | 0.604 mm² | 0.151 (1) | 1455 | **−0.96 ns** | the history's read → `s1_re` | 38 (−23.7 ns) | n/a | +0.09 | 181 mW |
| `b_ho_m2` | 0.615 mm² | 0.151 (1) | 1455 | **+0.26 ns** | the history's read → `s1_im`; `ss_re` → `m_ri` | 0 | n/a | +0.17 | 168 mW |
| `HD1` | 3.664 mm² | 0.558 (10) | 16 249 | **−0.73 ns** | `d_re` → `m_rr` | 30 (−10.1 ns) | +0.42 (`rx_age`) | +0.00 | 564 mW |
| `HE1` | 3.684 mm² | 0.558 (10) | 16 251 | **−0.05 ns** | `e_im` → `pe_im[29]` | 1 (−0.05 ns) | +0.46 (`rx_age`) | +0.08 | 512 mW |
| `HE2` | 3.675 mm² | 0.558 (10) | 16 251 | **+0.16 ns** | `s1_im` → `pe_im[29]` | 0 | +0.32 (`rx_age`) | +0.05 | 512 mW |
| `HE3` | 3.677 mm² | 0.558 (10) | 16 251 | **+0.19 ns** | `s1_im` → `pe_im[29]` | 0 | +0.64 (`rx_age`) | +0.11 | 514 mW |

(The port figures of the three runs of `rx_handoff` alone were not read. Inputs to
flip-flops in the four joint runs: +1.94 to +2.28 ns, all from `rst_n`.)

**What the runs say**
- **The history as a macro takes `rx_handoff` from 1.66 to 0.60 mm²** (12 312 flip-flops
  become one macro of 0.15 mm²) **and its power estimate from 479 to 181 mW.** With the
  RTL as it was the macro's read (about 3.9 ns) and the add behind it in the same cycle
  miss by 0.96 ns (38 endpoints, all `s1`, `s2`, `y1`); with the adds mapped by themselves
  the block closes by 0.26 ns. The same finding as `Hs`'s add in `rx_channel`
  (2026-11-27).
- **Joined with `rx_data`, `dc_estimate`'s products fail where they closed alone.** `HD1`:
  30 endpoints, all but one in `m_rr`, `m_ri`, `m_ii`, `m_ir` (31 × 13 signed), 56 to 63
  cells on the path, where `b_ho_m2` closes the same RTL's products by 0.26 ns. Mapped by
  themselves (`smul_alone`, `HE1` to `HE3`) no endpoint of the four fails in any seed.
- **What is left is `pe_im`, within 0.2 ns either way:** `pe = e · s1`, two products and
  an add in one cycle, still in `dc_estimate`'s flattened body. One endpoint, `pe_im[29]`,
  is the worst path of all three seeds: −0.05, +0.16 and +0.19 ns. It was −0.08 ns in
  `HD1` too. **Two seeds of three close 160 MHz with both blocks; the third misses by
  0.05 ns on that one endpoint.**
- Everything else holds: the next paths are the history's read into `s1`/`s2`/`y1` (+0.24
  to +0.36 ns) and the decoder's compare-select (+0.32 to +0.33 ns), as in `rx_data`
  alone. `rx_age`, now from `rx_handoff`'s registers to the pins, has +0.32 to +0.64 ns
  against the placeholder's 1.25 ns outside. No hold violation with the margin of 0.1 ns;
  `HD1`'s worst hold is +0.001 ns at the history's read address.
- **Area of both: 3.68 mm²**, 0.56 of it the ten macros (`rx_data` alone 3.05 mm², the
  hand-off alone 0.61). Other violations, none of timing: fanout 20 to 25, capacitance 4
  to 6, slew 0 to 2.
- The estimate after global routing was 0.3 to 0.5 ns below the final figure here
  (`HE1` −0.35, `HE2` −0.17, `HE3` −0.32, `HD1` −1.26 against −0.73).
- The power figures are the flow's default-activity estimates and rank only; the joint
  512 mW is more than the two blocks' separate estimates together (239 + 168 mW), not
  looked into.

**Not shown.** One corner, three seeds, no sign-off; the ports are against a placeholder,
`rx_front` is not in the run; `rx_handoff_data.sv` is the probe's wiring and no decision
about the block above `rx_data`. **Open:** `pe`'s products mapped by themselves, as the
four of S·d* are, and the three seeds again.

## 2026-11-29 · probe · `rx_handoff` with `rx_data`: `pe`'s products mapped by themselves

The follow-up the entry above left open. RTL at c0f1f53 (`dc_estimate`'s four products of
e·Σ₁ as `smul_alone`; gates and mutants in `rx_front.md`, 2026-11-28, third entry), no
change of function. Runs `HF1` to `HF3`: the set-up of `HE1` to `HE3` unchanged (seeds 1
to 3, ten macros by hand, `HOLD_SLACK_MARGIN = 0.1`), three at once, 3.4 to 3.8 h by the
wall clock; the server's `dc_estimate.sv` checked against the commit by hash. Kept in
`/data/radio-chip/asic-HF{1,2,3}-keep`.

| Run | Seed | Design area, routed | Worst slack, flip-flop to flip-flop | its path | Failing endpoints (sum) | Flip-flop to output | Worst hold | Power (flow's estimate) | After global routing |
|---|---|---|---|---|---|---|---|---|---|
| `HF1` | 1 | 3.675 mm² | **+0.22 ns** | `fft64` stage 4 (`br` → `pim`); the history's read → `s1_re` | 0 | +0.24 (`rx_age`) | +0.15 | 445 mW | −0.23 |
| `HF2` | 2 | 3.676 mm² | **+0.29 ns** | the decoder's compare-select (`bm_pm` → `path`) | 0 | +0.70 (`rx_age`) | +0.15 | 446 mW | −0.12 |
| `HF3` | 3 | 3.680 mm² | **−0.42 ns** | `s1_re` → `pe_re[10]` | 3 (−1.19 ns) | +0.50 (`rx_age`) | +0.13 | 447 mW | −0.92 |

**What the runs say**
- **Seeds 1 and 2 close 160 MHz and `pe` is no longer among their worst paths** (`HE1`
  −0.05 → `HF1` +0.22 ns, `HE2` +0.16 → `HF2` +0.29 ns). Their worst paths are now the
  ones `rx_data` alone has: the FFT's twiddle product, the decoder's compare-select, the
  history's read into `s1`/`s2`.
- **Seed 3, which closed by 0.19 ns before the change, now fails on three endpoints**: two
  bits of `pe_re` (−0.42 ns) and `rx_symbol`'s `r4_re[14]` (−0.36 ns, from `r3_ii`; a path
  in `rx_data` that no earlier run had failing). Neither is logic depth: the path into
  `pe_re[10]` holds 41 cells named `rebuffer*` in series (`buf_1`, about 3.3 ns of its
  6.46 ns), the one into `r4_re[14]` 37. These are the chains of the flow's timing repair
  found on 2026-11-26 (`rx_channel`, 37 in series) and 2026-11-28 (`rx_age`, 49). The
  estimate after global routing showed it (−0.92 ns against −0.12 and −0.23).
- So **two seeds of three close again, a different two.** The change removed the path it
  was made for; whether a seed closes is decided here by whether the repair builds such a
  chain on some path, which this entry does not explain.
- No hold violation in the three (worst +0.13 ns). Other violations, none of timing:
  fanout 19 to 29, capacitance 3 to 8, slew 0 to 1. The power estimate (445 mW against
  512 mW for `HE`) ranks only.

**Not shown.** Why the repair builds the chains, and in which step; one corner; no
sign-off. **Open, started 2026-11-29:** `HG3` (seed 3 with
`SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split`, the repair forbidden to insert
buffers, as run B of 2026-11-27) and seeds 4 and 5 (`HF4`, `HF5`).

## 2026-11-29 · probe · `rx_handoff` with `rx_data`: seed 3 without the repair's buffers, seeds 4 and 5

The three runs the entry above left open; the same RTL (c0f1f53) and set-up, three at
once, 3.2 to 3.5 h. Kept in `/data/radio-chip/asic-{HG3,HF4,HF5}-keep`.

| Run | Seed | Change | Worst slack, flip-flop to flip-flop | its path | Failing endpoints (sum) | Flip-flop to output | Worst hold | After global routing |
|---|---|---|---|---|---|---|---|---|
| `HG3` | 3 | `SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split` | **−0.41 ns** | `r3_ii` → `r4_re[3]` (`rx_symbol`) | 4 (−0.81 ns), all `r4_re` | +0.44 | +0.13 | −1.23 |
| `HF4` | 4 | none | **−0.14 ns** | `r3_ii` → `r4_re[8]` | 1 (−0.14 ns) | +0.23 | +0.04 | −0.62 |
| `HF5` | 5 | none | **+0.25 ns** | the decoder's compare-select | 0 | +0.45 | +0.15 | −0.25 |

**What the runs say**
- **Three seeds of five close 160 MHz at c0f1f53** (1, 2, 5: +0.22, +0.29, +0.25 ns); 3
  and 4 fail, both on `rx_symbol`'s rotation, `r3_ii` → `r4_re`.
- **That path is slow by itself, not only by the repair's chains.** With buffer insertion
  forbidden (`HG3`) `pe_re` closes and `r4_re` still fails by 0.41 ns with no `rebuffer`
  cell on it: about 35 cells, 6.20 ns, the multiplexer-and-carry cells of a ripple chain
  (11 `o21ai`, 6 `a21oi`, 5 `a221oi`). `HF4`'s is the same path, 3 `rebuffer` cells on it.
  It is a 28-bit subtraction and `round_sat` behind it in one cycle, in `rx_symbol`'s
  flattened body. It was not among the nine worst paths of any earlier run with macros
  (`I`, `P1` to `P4`, `HE1` to `HE3`, `HF1`, `HF2`, `HF5`): the netlist of the flattened
  design is mapped anew with every change of RTL, and how this path came out before
  c0f1f53 was not read.
- Forbidding the repair's buffers is no setting to keep on this evidence: `HG3` is no
  better than `HF3` (−0.41 against −0.42 ns) and its next paths are closer (+0.14 ns the
  decoder, +0.17 ns `rx_track`'s `mlh`, against +0.27 ns in `HF3`).
- No hold violation in the three.

**Not shown.** One corner; no sign-off; why seed 3 built the chains in `HF3`. **Open,
started 2026-11-29:** the rotation's sums and narrowing mapped by themselves
(`hw/rtl/lib/addround_alone.sv`; `rx_symbol.md`, this date), seeds 1, 3, 4, 5 as `HH1`,
`HH3`, `HH4`, `HH5`.

## 2026-11-29 · probe · `rx_handoff` with `rx_data`: the rotation's sums mapped by themselves, four seeds

The runs the entry above left open: be01b00 (`rx_symbol`'s `v_re`, `v_im` through
`addround_alone`), the set-up of `HF` otherwise (ten macros, `HOLD_SLACK_MARGIN = 0.1`,
160 MHz, the typical corner), four at once with a fifth run beside them from 07:50,
4.2 to 4.7 h. Source `/data/radio-chip/src-ho5` (`rx_symbol.sv` md5 f4f020b3…,
`addround_alone.sv` d517a113…, equal to the commit's). Kept in
`/data/radio-chip/asic-{HH1,HH3,HH4,HH5}-keep`.

| Run | Seed | Worst slack, flip-flop to flip-flop | its path | Failing endpoints | Flip-flop to output | Worst hold | After global routing |
|---|---|---|---|---|---|---|---|
| `HH1` | 1 | **+0.03 ns** | `cur_down` → `soft_v[23]` (`rx_symbol`) | 0 | +0.25 | +0.16 | −0.29 |
| `HH3` | 3 | **+0.09 ns** | `pq_hre` → `p2_rr[20]` (`rx_symbol`) | 0 | +0.27 | +0.15 | −0.45 |
| `HH4` | 4 | **+0.01 ns** | `cur_down` → `soft_v[46]` | 0 | +0.33 | +0.05 | −0.39 |
| `HH5` | 5 | **+0.09 ns** | `cur_down` → `soft_v[32]` | 0 | +0.45 | +0.14 | −0.41 |

**What the runs say**
- **All four seeds close 160 MHz at be01b00**, 3 and 4 among them, which failed at c0f1f53
  on `r3_ii` → `r4_re`. That path is not among the worst listed of any of the four (the
  lists end at +0.35, +0.31, +0.33 and +0.36 ns).
- **The margin is thinner than before**: +0.01 to +0.09 ns against +0.22 to +0.29 ns in the
  seeds that closed at c0f1f53. The worst path of three is new: `rx_symbol`'s soft pass,
  `cur_down` → `soft_v`, 64 to 69 output pins and 5.98 to 6.08 ns; `HH3`'s is the product
  Z·Hs* (`pq_hre` → `p2_rr`, 67 pins). Neither was touched by the change; the flattened
  design was mapped anew. So the pattern of the entries above holds: one operator taken
  out, another comes up.
- **These four worst paths are the repair's buffers, not slow logic.** Each carries a
  chain of `rebuffer` cells (`buf_1`) in series: 45, 31, 38 and 37 of them, 3.23, 2.22,
  2.82 and 2.71 ns of the path's delay (`tools/syn/path_cells.sh`, the first path of
  `paths_6_final.out`; `HH4`'s `5_1_grt.log`: the repair after global routing inserted
  1102 buffers). In `HH4` the chain's cells sit within
  about 10 µm of one another (`6_final.def`), so it bridges no distance. Without the
  chain each path would have 2 ns and more to spare. The same chains made `HF3` fail
  (entry of this date above); here they end at or just above zero. So the worst slack of
  these runs measures where the repair stopped, not the logic, and it is not known that
  it always stops above zero.
- Next behind them: `fft64`'s stage (+0.12 to +0.20 ns), the decoder's compare-select
  (+0.26 to +0.33), the history macro's read in `rx_handoff` (+0.21 to +0.31),
  `rx_symbol`'s `r4_re` → `r5_m` (+0.21, +0.35), `dc_estimate`'s `pe_im` (+0.28, +0.32).
- No hold violation (worst +0.05 ns, `HH4`). 3.68 to 3.69 mm², 16 251 flip-flops, macros
  0.56 mm². Other violations, none of timing: fanout 26 to 30, capacitance 5 to 10, slew 0.
  The power estimate (404 to 409 mW) ranks only.

**Not shown.** One corner; no sign-off; seed 2 at this commit; a margin of 0.01 ns is no
margin for another corner; which step of the flow builds the chains and why (`HG3`
above, with buffer insertion forbidden in the repair, had no such cell on the paths
read; one seed, and its next paths were closer). **Open, started 2026-11-29:** every remaining product of the
data path and of `rx_handoff` in a module of its own (ADR 0011, proposed in PR #103; the
RTL on the branch `r0-09-operators-alone`, not in this one), seeds 1, 3, 4, 5
as `HJ1`, `HJ3`, `HJ4`, `HJ5`; and `HH1`, `HH4` again with
`SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split` (`HK1`, `HK4`), to read the
margin without the chains.

**Set-up and figures, for the entries from 2026-11-28 on.** The joint runs' `config.mk`
as run is `tools/syn/ihp_sg13g2/rx_handoff_data.mk` (`HH1`'s; the others differ in the
seed, in the file list as the RTL grew, and `HG3`, `HK` in `SETUP_MOVE_SEQUENCE`); the
constraints are `orfs_block.sh`'s placeholder alone. The slack by kind of path is
`tools/syn/blk_paths.sh`'s, the chains' counts `tools/syn/path_cells.sh`'s. The "1.16 ns
short after placement" of `rx_front.md` (2026-11-28, S·d*) and of `smul_alone.sv`'s
header is `HD1`'s estimate after placement (`probe_run.sh status`: −1.16, −0.64 after
the clock tree, −1.26 after global routing, −0.73 ns final), not written in that entry.

## 2026-11-29 · probe · `rx_handoff` with `rx_data`: without the repair's buffers, and with every product mapped by itself

Two sets of runs the entry above left open, the same set-up (ten macros,
`HOLD_SLACK_MARGIN = 0.1`, 160 MHz, the typical corner), up to six runs at once on the
server's 32 threads, 4.5 to 5 h each. Kept in `/data/radio-chip/asic-{HK1,HK4,HJ1,HJ3,HJ4,HJ5}-keep`.

- `HK1`, `HK4`: be01b00 (`src-ho5`), as `HH1` and `HH4`, with
  `SETUP_MOVE_SEQUENCE = unbuffer,sizeup,swap,clone,split`.
- `HJ1`, `HJ3`, `HJ4`, `HJ5`: every remaining product of the data path and of `rx_handoff`
  in a module of its own (ADR 0011; the RTL of this branch before `shclip_alone`,
  `src-ho6`, the six changed files' md5 equal to the tree's), the repair as the flow has it.

| Run | Seed | Worst slack, flip-flop to flip-flop | its path | `rebuffer` cells on it | Failing endpoints | Flip-flop to output | Worst hold | After global routing |
|---|---|---|---|---|---|---|---|---|
| `HK1` | 1 | **+0.09 ns** | `cur_down` → `soft_v[19]` (`rx_symbol`) | 0 | 0 | +0.45 | +0.17 | −0.47 |
| `HK4` | 4 | **+0.19 ns** | history macro → `s2_re[16]` (`rx_handoff`) | 0 | 0 | +0.42 | +0.05 | −0.40 |
| `HJ1` | 1 | **+0.18 ns** | history macro → `s2_re[14]` | 1 | 0 | +0.57 | +0.02 | −0.12 |
| `HJ3` | 3 | **+0.10 ns** | `cur_down` → `soft_v[23]` | 3 | 0 | +0.45 | +0.02 | −0.21 |
| `HJ4` | 4 | **+0.25 ns** | history macro → `s2_im[14]` | 1 | 0 | +0.28 | **−0.008** | −0.11 |
| `HJ5` | 5 | **+0.19 ns** | history macro → `s2_im[15]` | 0 | 0 | +0.47 | **−0.044** | −0.28 |

**What the runs say**
- **A correction to the entry above.** It said that without its chain each of `HH`'s worst
  paths would have 2 ns and more to spare. That was a subtraction, and `HK1` shows it
  wrong for the soft pass: with no buffer inserted, `cur_down` → `soft_v` is 44 cells of
  logic and 6.02 ns, +0.09 ns (13 `o21ai`, 5 `a21oi`, 4 `a221oi`: a ripple chain). The
  soft pass's rounding add, shift and clip is slow as mapped; in `HH` the listed path was
  another branch of the same cone, padded by the chain to about the same arrival. What
  the chains cost is the difference of the runs, not the chain's delay: seed 1 +0.03 →
  +0.09 ns, seed 4 +0.01 → +0.19 ns.
- **With every product mapped by itself all four seeds close with more margin**: +0.10 to
  +0.25 ns against +0.01 to +0.09 ns (`HH`), and the estimate after global routing is
  −0.11 to −0.28 ns against −0.29 to −0.45. The repair inserted 612 to 692 buffers
  against 1102 (`HH4`), and the worst paths carry 0 to 3 `rebuffer` cells against 31 to
  45: the chains did not form. This is the first set of this probe in which the worst
  path is the same kind in three seeds of four and is not an operator: the history
  macro's read (its clock-to-output, then `rx_handoff`'s `s1`/`s2` sums through
  `add_alone`), +0.18 to +0.25 ns. The soft pass is the worst of `HJ3` (+0.10) and
  within +0.29 to +0.35 in the others.
- **Hold fails in two of the four**: `HJ4` −0.008 ns at `rx_deint`'s bank 1 data input
  (`A_DIN[5]`), `HJ5` −0.044 ns at the gain store's write address (`A_ADDR[2]`), 1 and 2
  endpoints; `HJ1` and `HJ3` hold by 0.02 ns. All at macro pins. The repair after global
  routing left `HJ5`'s endpoint at +0.107 ns by its estimate (the margin asked is 0.1);
  after detailed routing it is −0.044: the estimate was 0.15 ns optimistic there. So a
  margin of 0.1 ns does not cover this design's macro pins on every seed. In `HH` and `HK`
  the worst hold was +0.05 to +0.17 ns, so 0.1 was near its edge there too.
- Cost of the modules: 3.80 to 3.81 mm² against 3.68 to 3.69 (+3 %), the power estimate
  476 to 478 mW against 402 to 409 (ranks only), 16 260 flip-flops against 16 251. The
  nine more are not explained (no register was added in the RTL; the gates are bit-exact).
- Other violations, none of timing: fanout 24 to 33, capacitance 3 to 12, slew 0 to 1.

**Not shown.** One corner; no sign-off; seed 2; where the nine flip-flops come from;
whether the chains' absence in `HJ` is the modules' doing or chance over four seeds.
**Open, started 2026-11-29:** the soft pass's round, shift and clip in a module of its own
(`hw/rtl/lib/shclip_alone.sv`; `rx_symbol.md`, this date) and `HOLD_SLACK_MARGIN = 0.2`,
seeds 1, 3, 4, 5 as `HL1`, `HL3`, `HL4`, `HL5` (`src-ho7`).

**Decided (the founder, 2026-11-29):** `HOLD_SLACK_MARGIN = 0.2` is the standing setting of the probe's
runs with macros, replacing 0.1 (asked on 2026-11-28, used since without an answer). `HL` is
the first set with it; `tools/syn/ihp_sg13g2/rx_handoff_data.mk` follows with `HL`'s config.

## 2026-11-29 · probe · `rx_handoff` with `rx_data`: the soft pass's clip mapped by itself, hold margin 0.2 ns, four seeds

The runs the entry above left open. `HL1`, `HL3`, `HL4`, `HL5` (seeds 1, 3, 4, 5): the
RTL of 1c3f336 (`src-ho7`; the md5 of `rx_symbol`, `fft64`, `rx_track`, `rx_channel`,
`rx_handoff`, `dc_estimate` and `lib/shclip_alone` equal to that commit's), which is
`HJ`'s plus `shclip_alone` in the soft pass, and `HOLD_SLACK_MARGIN = 0.2`; the rest as
`HJ` (ten macros, 160 MHz, the typical corner, the repair as the flow has it). Four at
once, 4 h 15 to 4 h 35 each. Kept in `/data/radio-chip/asic-{HL1,HL3,HL4,HL5}-keep`.
`shclip_alone` as run had its clip as a parameter of value 127; since 6b7dc82 it is
derived from the output's width, the same value, the same logic.

| Run | Seed | Worst slack, flip-flop to flip-flop | its path | `rebuffer` cells on it | Failing endpoints | Flip-flop to output | Worst hold | at | After global routing |
|---|---|---|---|---|---|---|---|---|---|
| `HL1` | 1 | **+0.28 ns** | history macro → `s2_re[15]` (`rx_handoff`) | 0 | 0 | +0.33 | **+0.14** | `rx_deint` bank 0, a macro pin | −0.07 |
| `HL3` | 3 | **+0.19 ns** | history macro → `s1_re[17]` | 0 | 0 | +0.38 | **+0.15** | the history macro, from `rd_ptr` | −0.08 |
| `HL4` | 4 | **+0.23 ns** | history macro → `s1_re[17]` | 0 | 0 | +0.40 | **+0.08** | `rx_deint` bank 1, from `soft_v[43]` | −0.20 |
| `HL5` | 5 | **+0.28 ns** | `bm_pm` → `path` (`viterbi`) | not counted | 0 | +0.23 | **+0.09** | the history macro, from `rd_ptr` | −0.11 |

**What the runs say**
- **All four seeds close 160 MHz with no setup and no hold violation**, +0.19 to +0.28 ns
  between flip-flops (`HJ`: +0.10 to +0.25, `HH`: +0.01 to +0.09). It is the first set of
  this probe of the two blocks together in which every seed closes both checks.
- **The soft pass is no longer among the worst paths.** No endpoint `soft_v` is in any of
  the four reports' lists, which go up to +0.38 to +0.43 ns; it was the worst of `HK1`
  (+0.09) and `HJ3` (+0.10). That is `shclip_alone`'s doing as far as four seeds show.
- **The worst path is the history macro's read in three seeds of four** (its
  clock-to-output, then `rx_handoff`'s `s1`/`s2` sums through `add_alone`), 13 to 20 pins
  and 5.86 to 6.04 ns: +0.19 to +0.28 ns. What follows it is `viterbi`'s add-compare-select
  (+0.28 to +0.37), `fft64`'s stage (+0.25 to +0.39), `rx_track` (+0.37), `dc_estimate`
  (+0.39 to +0.43). None carries a chain; `HL5`'s worst of all is the output `rx_age`
  (+0.23 ns against the placeholder's output delay, 9 `rebuffer`/`split`/`clone` cells on
  it), not a path between flip-flops.
- **A hold margin of 0.2 ns leaves +0.08 to +0.15 ns after detailed routing**, all four
  worst endpoints at macro pins. So the repair's estimate was 0.05 to 0.12 ns optimistic
  there, as `HJ5` showed (0.15); 0.2 covers these four seeds and 0.1 would not have. Its
  cost in buffers: 390 to 399 hold buffers after the clock tree and 16 to 27 after global
  routing (`HL5`: none there).
- Cost: 3.85 mm² in three seeds and 3.92 in `HL3` (`HJ`: 3.80 to 3.81), the power
  estimate 483 mW and 532 in `HL3` (ranks only), 16 260 flip-flops as `HJ`. `HL3`'s 0.07
  mm² and 49 mW over the others are not explained.
- Other violations, none of timing: fanout 25 to 30, capacitance 7 to 14, slew 0 to 1.

`tools/syn/ihp_sg13g2/rx_handoff_data.mk` is now `HL1`'s config as run.

**Not shown.** One corner; no sign-off; seed 2; the nine flip-flops over `HH`; `HL3`'s
area; whether 0.2 ns of hold margin holds on other seeds and corners. The receiver front
(`rx_front.md`) has not been through the flow since its products moved to modules.

## 2026-11-29 · probe · four blocks of the receiver front, each alone, before and after their products moved to modules

`nco`, `ltf_corr`, `ltf_corr1` and `det_a` (the front's blocks without memories), each
alone through the flow at 160 MHz, the typical corner, 40 % utilisation, every port with
the placeholder of 20 % of the period: `tools/syn/ihp_sg13g2/front_blocks.sh` (as run,
from the server's `tools/`). Twice: `f0_*`, the files as at fb15ff3 (products in the
blocks' bodies; md5 of the four files equal to that commit's), and `f1_*`, as at 134b06a
(ADR 0011: each product an `smul_alone` or `mul_alone`; md5 equal). Eight at once, four
threads each, 9 to 80 min. Kept in `/data/radio-chip/asic-{f0,f1}_{nco,ltf_corr,ltf_corr1,det_a}-keep`.

| Block | Worst slack between flip-flops, before | after | Cells, before | after | Cell area, before | after | Flip-flops |
|---|---|---|---|---|---|---|---|
| `nco` | +0.91 ns | **+1.10 ns** | 18 790 | 19 471 | 0.075 mm² | 0.079 mm² | 194 |
| `ltf_corr` | +1.23 ns | **+1.95 ns** | 125 737 | 114 741 | 0.58 mm² | 0.60 mm² | 4507 |
| `ltf_corr1` | +1.03 ns | **+1.56 ns** | 210 773 | 135 705 | 0.60 mm² | 0.63 mm² | 3577 |
| `det_a` | −2.46 ns | **−1.40 ns** | 273 660 | 204 985 | 0.81 mm² | 0.89 mm² | 2166 |

**What the runs say**
- The three that closed close with more margin, +0.19 to +0.72 ns more, for 3 to 6 % of
  area; hold is met in all eight (+0.11 to +0.20 ns). The worst path of each is a product
  into its register, before and after.
- **`det_a` does not close 160 MHz either way**: −2.46 ns and 88 failing endpoints before
  (the same −2.46 ns as on 2026-11-19), −1.40 ns and 59 after, all of them now in stage 3.
  After: `p1` → `rhs3` is 76 pins and 7.52 ns (P1·P2, 31 × 31 bits, then the product by
  `THETA_NUM` in the same cycle), `c_re` → `lhs3` 62 pins and 6.91 ns (a 32 × 32 square and
  the sum of the two). Before, stage 1 failed too (`an1`, `a_re1`, `sq1`, `p1`, `c_im`, `ak1`: −0.59 to
  −0.03 ns, the worst from an input port, against the placeholder); after, the worst from
  an input is +0.58 ns.
- So a module of its own is not enough for stage 3: one product of this size takes most
  of a cycle here, and stage 3 has two operators in series on each side. It needs another
  register (the product, then the constant multiply and the sum), or two cycles for the
  path (the sums it reads change once a sample, eight clocks apart in the front).

**Not shown.** One seed each, one corner, no sign-off. The front's blocks with memories
(`rx_search`, `rx_decide`, `rx_latch`) and the front whole have not been through the flow
in their present form. `rx_decide`'s four products of the second commit of #106 were not
in these runs' blocks.
**Open:** `det_a`'s stage 3 at 160 MHz.

## 2026-11-30 · probe · `det_a` alone closes 160 MHz with its threshold as one sum in stage 4

`det_a` as in `rx_front.md` of this date, alone, the set-up of `f1_det_a` above with
`lib/sumge_alone.sv` in the file list (`front_blocks.sh` has it now). `g1_det_a`,
`g2_det_a`, `g3_det_a`: the tree as committed (`src-da3`; md5 of `det_a.sv` and
`lib/sumge_alone.sv` equal, but for a sentence of the module's header added after), the flow's own placement seed and `GPL_RANDOM_SEED` 2 and 3,
six threads each, 54 min. Before them `f2_det_a`, the first form: one operand a bit of
`THETA_NUM`, nine of the fifteen zero. Kept in `/data/radio-chip/asic-{f2,g1,g2,g3}_det_a-keep`
(and `f3_det_a`: `g1`'s logic before the checks at elaboration, the same figures to the digit).

| Run | Worst slack between flip-flops | its path | Failing endpoints | From an input | Hold | Cells | Cell area | `sumge_alone` after synthesis | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `f1_det_a` (above) | −1.40 ns | `p1` → `rhs3`, 76 pins, 7.52 ns | 59 | +0.58 | +0.19 | 204 985 | 0.89 mm² | — | 2166 |
| `f2_det_a`, fifteen operands | +0.41 ns | `c_im` → `sq_im3`, 56 pins, 5.60 ns | 0 | +0.50 | +0.12 | 214 103 | 0.86 mm² | 0.101 mm² | 2217 |
| `g1_det_a` | **+0.47 ns** | `c_re` → `sq_re3`, 41 pins, 5.69 ns | **0** | +0.72 | +0.19 | 199 024 | 0.80 mm² | 0.052 mm² | 2217 |
| `g2_det_a`, seed 2 | **+0.36 ns** | `c_re` → `sq_re3`, 45 pins, 5.79 ns | **0** | +0.57 | +0.22 | 199 200 | 0.80 mm² | 0.052 mm² | 2217 |
| `g3_det_a`, seed 3 | **+0.55 ns** | `h_re` → `so1`, 32 pins, 5.47 ns | **0** | +0.64 | +0.19 | 199 174 | 0.80 mm² | 0.052 mm² | 2217 |

- **`det_a` closes 160 MHz in all three seeds**, +0.36 to +0.55 ns, no setup or hold
  violation. Stage 3 is now a product a path (the squares and P1·P2, +0.36 to +0.61 ns),
  and stage 1 is as near (+0.46 to +0.62 ns). No path of stage 4 (`sq_re3`, `sq_im3`,
  `pp3` → `fire`, the count) is among the six to nine worst of any run, which go to
  +0.61 ns and more: eight operands of 80 bits and one carry chain fit a cycle with the
  counter behind them.
- **A constant operand is not free behind a kept module's ports.** With the nine zero
  operands the module was 0.101 mm² after synthesis, more than the 31 × 31 product
  (0.087); with only the six set bits' operands it is 0.052 mm², and the block 0.80 mm²
  against 0.86. The pre-PR review found it. The low bits that the shifts leave zero are
  still constants the module does not see.
- Against the form with the products, the sum and the constant in one cycle (`f1`): 10 %
  less cell area, 51 more flip-flops (the three products registered in place of the two
  sides, whose constant bits the tool had dropped).

**Not shown.** One corner, no sign-off. `det_a` inside the front; the front's blocks with
memories and the front whole have not been through the flow in their present form.

## 2026-11-30 · probe · the front's blocks with memories alone, and the front whole: `rx_latch` and `rx_decide` close, `rx_search` and the front do not

`rx_latch`, `rx_search`, `rx_decide` each alone and `rx_front` whole (`dc_block`, `det_a`,
the CORDICs, `nco`, `rx_latch`, `ltf_corr`, `rx_search`, `ltf_corr1`, `rx_decide`), tree
`src-da3` (main de7ed0f's `hw/rtl` but for a sentence of `sumge_alone.sv`'s header),
`tools/syn/ihp_sg13g2/front_mem_blocks.sh m1 src-da3` (in the repository with this entry,
as run): IHP SG13G2, typical corner, 160 MHz, utilisation 40 %, placement density 0.60,
`HOLD_SLACK_MARGIN` 0.2, every port with 20 % of the period as external delay, the flow's
own seed, six threads each, the four at once. The stores go through the probe's wrapper:
`rx_decide`'s history (512 × 26, two read ports) is two of the PDK's 512 × 32 macros,
placed by the flow; `rx_latch`'s line (73 × 64, two read ports) and `rx_search`'s ring
(81 × 44) are flip-flops (deeper than the 64-word macros, wider than the 512-word one).
Macro views and wrapper from `asic-HL1`. Kept in `/data/radio-chip/asic-m1_rx_{latch,search,decide,front}-keep`.

| Run | Worst slack between flip-flops | its path | Failing endpoints | From an input | Hold | Cell area | Flip-flops | Macros | Wall time |
|---|---|---|---|---|---|---|---|---|---|
| `m1_rx_latch` | **+1.29 ns** | `wa` → `u_cline.u_a.rdata`, 16 pins, 4.88 ns | **0** | +1.75 | +0.28 | 0.60 mm² | 5252 | 0 | 23 min |
| `m1_rx_search` | +2.04 ns | `e` → `acc_imax`, 20 pins, 4.10 ns | 6, from the input | **−0.14** | +0.20 | 0.55 mm² | 4433 | 0 | 17 min |
| `m1_rx_decide` | **+0.41 ns** | `tb_im` → `qb_im`, 32 pins, 5.66 ns | **0** | +1.28 | +0.19 | 1.79 mm² | 5771 | 2 | 1 h 28 min |
| `m1_rx_front` | **−1.01 ns** | `u_corr.out_im` → `u_search.pair`, 63 pins, 7.13 ns | **41** | +0.53 | +0.11 | 4.66 mm² | 23 220 | 2 | 3 h 50 min |

The front's failing endpoints by register (count, worst slack):

| Register | Endpoints | Worst | Path | The same path in the block alone |
|---|---|---|---|---|
| `u_search.pair` | 13 | −1.01 ns | `u_corr.out_im` → a 20 × 20 square (3.2 ns) → the sum of the two squares (3.8 ns) | from the port, 4.26 ns of logic: −0.14 ns against the placeholder |
| `u_decide.res_energy` | 7 | −0.72 ns | `u_decide.u_nco.out_re` → a square (2.5 ns) → `en + wz_re + wz_im`, 29 `rebuffer` cells in series on it (1.8 ns) | +0.50 ns |
| `u_decide.na_re` | 10 | −0.08 ns | the history macro's read (clock to output 3.95 ns) → `round_sat` → the multiplier's input register (2.28 ns) | +0.44 ns |
| `u_decide.na_im` | 11 | −0.06 ns | the same | +0.45 ns |

**What the runs say**
- **`rx_latch` and `rx_decide` close 160 MHz alone**, with no setup or hold violation.
  `rx_decide`'s eleven worst paths are within +0.41 to +0.57 ns: its products into their
  registers, the macro's read, the energy sum. It has little to give.
- **`rx_search` does not close against the placeholder, and not in the front**: its first
  stage squares the correlator's output and sums the two squares in one cycle,
  `pair <= sq_re + sq_im`. That is the shape `det_a`'s stage 3 had (entry above): a
  product and another operator in series. Everything behind `pair` has 2 ns to spare.
- **The front whole fails where its blocks alone had the least margin, and by more**: the
  same three paths are 0.5 to 1.2 ns slower in the front than in the block. In a design of
  23 220 flip-flops and 4.66 mm² of cells the repair leaves more on them (63 pins against
  49 on `pair`; a chain of 29 `rebuffer` cells on `res_energy`, the pattern of the entries
  of 2026-11-29 for the data path, here after a product that is in a module
  of its own). **A block's margin alone of half a nanosecond did not carry into the
  front.**
- No hold violation in any of the four (+0.11 ns in the front, with macros).
- Every other block of the front is clear in the front: `det_a`, `ltf_corr`, `ltf_corr1`,
  `nco`, `rx_latch`, the CORDICs and `dc_block` have no failing endpoint.

**Not shown.** One seed, one corner, no sign-off. The front with `rx_handoff` and the data
path. What the `rebuffer` chain on `res_energy` costs (the path's slack without it).
**Open:** `rx_search`'s first stage (the squares, then their sum a cycle on, the block's
latency kept); `rx_decide`'s energy sum and the logic after the history's read, in the
front; then the front whole again, over several seeds.

## 2026-11-30 · probe · the front whole closes 160 MHz in three seeds once the three paths are moved; hold at the history macro's pins does not hold in every seed

The three changes of `docs/gates/rx_front.md` (this date; no result and no cycle of a
result at a block's port differs, gates 0 mismatches): (1) `rx_search`'s squares registered
alone and both terms of the energy's sum a cycle on (`hw/rtl/lib/sum_alone.sv`, new);
(2) `rx_decide`'s energy the same way; (3) the narrowing of the history's samples made at
the write and its carries stored with the word (`narrow_wr.sv`, `narrow_rd.sv`), so that a
read of the macro is followed by 4-bit increments, not `round_sat`. Set-up as the entry
above (`front_mem_blocks.sh`, as run; `HOLD_SLACK_MARGIN` 0.2, macros placed by the flow),
seven runs at once, six threads each. Trees on the server: `src-sq1` (7f4284a, change 1),
`src-sq2` (020be55, changes 1 and 2), `src-sq3` (8e28194, all three, the carries as
functions in `rx_decide`), `src-sq4` (3677d26, all three, the carries as the two modules:
the tree of this PR; the same logic as `src-sq3`). Kept in
`/data/radio-chip/asic-{s1_rx_search,t1_rx_decide,u1_rx_decide,v1_rx_decide,t1_rx_front,u1_rx_front,u2_rx_front,u3_rx_front}-keep`.

The blocks alone:

| Run | Tree | Worst slack between flip-flops | its path | Failing endpoints | From an input | Hold | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|
| `s1_rx_search` | `src-sq1` | +2.41 ns | `np` → `e` | **0** (was 6) | **+0.52** (was −0.14) | +0.20 | 0.53 mm² | 4473 (was 4433) |
| `t1_rx_decide` | `src-sq2` | +0.14 ns | history macro → `na_re`, 16 pins, 6.10 ns | 0 | +1.29 | +0.07 | 1.79 mm² | 5820 (was 5771) |
| `u1_rx_decide` | `src-sq3` | **+0.39 ns** | `ts_im` → `qs_im`, 50 pins, 5.61 ns | 0 | +1.03 | +0.18 | 1.79 mm² | 5820 |
| `v1_rx_decide` | `src-sq4` | **+0.36 ns** | `oc` → `ts_re`, 27 pins, 5.68 ns | 0 | +0.94 | +0.19 | 1.80 mm² | 5820 |

`sum_alone` is 0.0115 mm² in `rx_search` (four 44-bit operands) and 0.0057 mm² in
`rx_decide` (three of 31 bits; the port with no operand to subtract passes the flow's
front end).

The front whole (`m1_rx_front` of the entry above: −1.01 ns, 41 endpoints, hold +0.11):

| Run | Tree | Seed | Worst setup slack | its path | Failing endpoints | Hold | its path | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `t1_rx_front` | `src-sq2` | the flow's | −0.12 ns | `u_det.c_im` → `u_det.sq_im3`, 50 pins, 6.26 ns | 19: `u_det.sq_im3` 5, `u_decide.na_*`, `nb_*` 14 (to −0.05) | **−0.09**, 2 endpoints | `u_decide.rm` → the history macro `u_a` | 4.53 mm² | 23 309 |
| `u1_rx_front` | `src-sq3` | the flow's | **+0.17 ns** | `u_det.c_im` → `u_det.sq_im3`, 40 pins, 5.94 ns | **0** | +0.17 | | 4.52 mm² | 23 309 |
| `u2_rx_front` | `src-sq3` | 2 | **+0.07 ns** | history macro `u_a` → `u_decide.na_im`, 9 pins, 5.73 ns | **0** | +0.03 | `u_dc.out_im` → the history macro `u_b` | 4.52 mm² | 23 309 |
| `u3_rx_front` | `src-sq3` | 3 | **+0.19 ns** | `u_latch.wa` → `u_latch.u_cline.u_b.rdata`, 17 pins, 5.92 ns | **0** | **−0.02**, 1 endpoint | `u_decide.t1x` → the history macro `u_a` | 4.52 mm² | 23 309 |

About 5 h each with seven runs on the server (10:29 to 10:48).

**What the runs say**
- **With the three changes the front closes setup at 160 MHz in each of three seeds**, by
  +0.07 to +0.19 ns, no failing endpoint. `u_search.pair`, the energy sums of `rx_search`
  and `rx_decide` and `res_energy` are in no run's list of worst paths (those reach +0.47
  ns); no chain of `rebuffer` cells is on a worst path.
- **The third change is needed.** Without it (`t1_rx_front`) 14 endpoints behind the
  history's read fail, as in `m1`, and alone the block's worst path is that read (+0.14);
  with it the read has 8 to 10 pins after the macro in place of 14 to 16, and is still
  among the worst (+0.07 to +0.20): the macro's clock to output is 3.95 ns and what is left
  is wire and the multiplier's input register.
- **The margin is thin and is where it was not looked for before:** `det_a`'s stage 3
  squares (`c_im` → `sq_im3`: −0.12 ns in `t1`, +0.17 to +0.28 in the others; +0.36 to
  +0.55 alone, entry of this date), `dc_block`'s `m`, `rx_latch`'s line read. As in the
  entry above, a block's margin alone is 0.2 to 0.4 ns more than in the front.
- **Hold at the history macro's pins fails in two runs of four** (−0.09 ns, two endpoints,
  in `t1`; −0.02 ns, one, in `u3`) and holds by +0.03 and +0.17 in the others, with the
  margin of 0.2 ns that held the data path's ten macros in four seeds (2026-11-29). The
  endpoints are address and data pins of the 512 × 32 macros.

**Not shown.** The typical corner, no sign-off. The front as a whole from the tree of
this PR (`src-sq4`; `rx_decide` alone from it is `v1`): run `x1_rx_front` is started.
Whether a hold margin of 0.3 ns holds the macro's pins: `x3_rx_front` (seed 3, 0.3) is
started. The receiver whole (front, `rx_handoff`, data path, twelve macros): `w1_rx_all`
is running (`tools/syn/ihp_sg13g2/rx_all.sh`, `rx_all.sv`, `rx_all_macros.tcl`, in the
repository with this entry, as run); its estimate after the clock tree is −1.52 ns, worse
than the front's was at that step. All three to the next entry.
**Open:** the hold margin for runs with the 512-word macros (a setting of the probe, the
founder's since 2026-11-29); `det_a`'s stage 3 squares in the front, the least setup
margin after the history's read.

## 2026-11-30 · probe · the front from the merged tree fails by `det_a`'s square in two runs; the receiver whole, one seed; `det_a`'s squares in halves

Four sets of runs, set-ups as the entry above. Kept in
`/data/radio-chip/asic-{x1_rx_front,x3_rx_front,w1_rx_all,d1_det_a,d2_det_a,d3_det_a,y1_rx_front,y2_rx_front}-keep`.

**1. The front from the tree of #110** (`src-sq4`, 3677d26's `hw/`; the three runs of the
entry above were from the tree before the carries became modules, the same logic), two
runs of eight threads, 3 h 50 min:

| Run | Seed | Hold margin | Worst setup slack | its path | Failing endpoints | Hold |
|---|---|---|---|---|---|---|
| `x1_rx_front` | the flow's | 0.2 | **−0.08 ns** | `u_det.c_im` → `u_det.sq_im3`, 46 pins, 6.14 ns | 5, all `u_det.sq_im3` | +0.04 |
| `x3_rx_front` | 3 | 0.3 | **−0.29 ns** | `u_det.c_im` → `u_det.sq_im3`, 50 pins, 6.34 ns | 7, all `u_det.sq_im3` | +0.25 |

- **"Closes in three seeds" of the entry above did not hold for a fourth and a fifth
  run.** Of five runs of the front with the three changes, three close (+0.07 to +0.19)
  and two fail, both at one place: `det_a`'s square of C in stage 3, a 32 × 32 product a
  cycle (+0.36 to +0.55 ns alone). Nothing behind the three changes fails in any of the
  five; the history's read is +0.31 and +0.42 here.
- A hold margin of 0.3 ns holds the macro's pins in the one run made with it (+0.25 ns;
  −0.02 ns with 0.2 and the same seed in `u3`). The run is also the worst for setup; one
  run does not say whether the margin cost it.

**2. The receiver whole**, `w1_rx_all` (`rx_all.sh w1 src-sq4 1`: `rx_front`, `rx_handoff`
and `rx_data` as `rx_all.sv` joins them, twelve macros placed by `rx_all_macros.tcl`,
`rx_handoff_data`'s set-up otherwise, seed 1, hold margin 0.2), eight threads, 9 h 50 min:
8.95 mm² of cells, 39 560 flip-flops, 12 macros, core 23.4 mm². **−0.49 ns, 11 failing
endpoints, no hold violation (+0.07 ns).**

| Endpoints | Count | Worst | Path |
|---|---|---|---|
| `rx_age` (output port) | 4 | −0.49 ns | `u_ho.end_stamp` → the subtraction → the pin: 2.95 ns behind a clock network delay of 2.53 ns, against the placeholder of 1.25 ns at the port |
| `u_ho.u_est.pe_re` | 3 | −0.22 ns | `dc_estimate`'s product, 53 pins, 6.34 ns, nine buffers of the repair on it |
| `u_front.u_decide.na_re` | 1 | −0.05 ns | the history macro's read, 7 pins, 6.21 ns |
| `u_ho.s1_im` | 2 | −0.02 ns | `rx_handoff`'s history macro's read, 12 pins, 6.17 ns |
| `u_data.u_vit.ma` | 1 | −0.00 ns | the Viterbi decoder's metric, 40 pins, 6.03 ns |

- **The flow takes the receiver whole with the twelve macros placed by hand**, routed,
  with no hold violation.
- **Between flip-flops it fails by 0.22 ns in this seed**, and three more groups are within
  0.06 ns of zero: every block's least path, each some tenths slower than in its smaller
  run (`pe_re` and the macros' reads closed in `rx_handoff_data`'s four seeds, 2026-11-29). `det_a`'s square is not among them here (+0.16 ns).
- **`rx_age` is the probe's set-up, not logic**: the output is required 1.25 ns before the
  ideal clock edge at the port, and the launching flip-flop's clock arrives 2.53 ns late
  through the tree (1.51 ns in `HL1`, where the same path had +0.33). The path itself is
  2.95 ns. Open with the set-up: an output delay that follows the clock tree.
  Re-timed on the final database (the same parasitics; the outputs required 1.25 ns
  before a clock that arrives 2.0 ns late, the tree's earliest leaf being 2.03 and its
  latest 2.54 ns): `rx_age` +1.51 ns, no output fails setup or hold, and the run is
  −0.22 ns with 7 failing endpoints, all between flip-flops.

**3. `det_a` alone with each square in halves** (`docs/gates/rx_front.md`, this date;
`src-dq1`, d2b3ae5's `hw/`; the set-up of `g1` to `g3`, ten threads each, 40 min):

| Run | Seed | Worst slack between flip-flops | its path | Failing endpoints | From an input | Hold | Cell area | `sumge_alone` after synthesis | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `g1`–`g3` (before) | 1, 2, 3 | +0.36 to +0.55 ns | `c_re` → `sq_re3` in two of three | 0 | +0.57 to +0.72 | +0.19 to +0.22 | 0.80 mm² | 0.052 mm² | 2217 |
| `d1_det_a` | the flow's | **+0.53 ns** | `h_re` → `s_im1`, 37 pins, 5.43 ns | **0** | +0.59 | +0.20 | 0.78 mm² | 0.070 mm² | 2281 |
| `d2_det_a` | 2 | **+0.49 ns** | `p2` → `pp3`, 38 pins, 5.64 ns | **0** | +0.68 | +0.20 | 0.78 mm² | 0.070 mm² | 2281 |
| `d3_det_a` | 3 | **+0.54 ns** | `h_im` → `s_im1`, 37 pins, 5.49 ns | **0** | +0.68 | +0.19 | 0.78 mm² | 0.070 mm² | 2281 |

- The half-width products are in no run's twelve worst paths (to +0.72 ns). Stage 4,
  with four operands and the constant more, is +0.62 to +0.72 ns (`sqd_*3` → `count`,
  `fire`, `event_o`). The block's least paths are now stage 1 (a history sample's
  products and their sum, +0.52 to +0.54) and P1·P2 (+0.49 to +0.58).
- 2 % less cell area with 64 more flip-flops: three products of half width are smaller
  than one of full width by more than the sum grows.

**4. The front whole with that `det_a`** (`src-dq1`; the set-up of `x1`, hold margin 0.2),
two runs of sixteen threads, 2 h 43 and 2 h 52 min: 4.48 and 4.51 mm² of cells, 23 373
flip-flops, 2 macros.

| Run | Seed | Worst setup slack | its path | Failing endpoints | From an input | Hold |
|---|---|---|---|---|---|---|
| `y1_rx_front` | the flow's | **+0.06 ns** | `u_latch.wa` → `u_latch.u_cline.u_b.rdata`, 16 pins, 6.05 ns | **0** | +0.47 | +0.10 |
| `y2_rx_front` | 2 | **+0.16 ns** | the history macro → `u_decide.na_im`, 7 pins, 5.69 ns | **0** | +0.53 | +0.19 |

- **Both runs close setup and hold; `det_a`'s squares are out of the worst paths.** The
  half-width products are in neither run's twelve worst; stage 4 is +0.42 ns in `y2`
  (`sqd_re3` → `count`) and above +0.41 in `y1`. `det_a`'s least path in the front is now
  stage 1 (`h_re` → `ak1`, +0.40 and +0.22 ns), as alone.
- **The margin is still seed-sized.** +0.06 ns in `y1` is a path not seen near zero before:
  the write address into the latch-built line of `rx_latch` (`u_cline`), next +0.25 (the
  history's read). After the clock tree `y1` was estimated 0.00 and `y2` −0.05 ns. Two
  runs; of seven runs of the front with the three changes of #110, five close and the two
  that fail are both before this change, at the place it removes.
- Hold with the margin of 0.2 ns over the seven runs of the front made with it (the six
  with the three changes that are not `x3`, and `t1` with two): five hold (+0.03 to
  +0.19 ns), two fail (−0.02 ns, `u3`; −0.09 ns, `t1`), at the 512-word macros' pins.
- Sixteen threads a run: 2 h 50 min against 3 h 50 min with eight.

**Open:** the hold margin for runs with the 512-word macros (the founder's setting); the
probe's output delay against the clock tree (`rx_age`); in the receiver whole,
`dc_estimate`'s `pe_re`, the macros' reads and the Viterbi metric within 0.25 ns of zero
or below, one seed; `rx_latch`'s line write in the front (+0.06 ns in one run of seven).
Not covered, as before: the slow corner, sign-off.

## 2026-12-01 · probe · the receiver whole, two more seeds: each fails in another place; `det_a`'s running sums as modules

Set-ups as the entry above. Kept in
`/data/radio-chip/asic-{w2_rx_all,w3_rx_all,e1_det_a,e2_det_a,e3_det_a}-keep`.

**1. The receiver whole**, `rx_all.sh w2 src-dq1 2` and `w3 … 3` (d2b3ae5's `hw/`, `det_a`
with the squares in halves; hold margin 0.2), sixteen threads each, 6 h 40 and 6 h 23 min
(9 h 50 min for `w1` with eight): 8.35 and 8.43 mm² of cells, 39 624 flip-flops, 12 macros.

| Run | Seed | Worst setup slack | Failing endpoints | Hold | Between flip-flops | From an input | `rx_age` |
|---|---|---|---|---|---|---|---|
| `w1_rx_all` (entry above, `src-sq4`) | 1 | −0.49 ns | 11 | +0.07 | **−0.22**: `u_ho.u_est.pe_re`, 53 pins, 9 buffers of the repair | — | −0.49 |
| `w2_rx_all` | 2 | −0.57 ns | 8 | +0.16 | **−0.57**: `u_front.u_det.c_re` → itself, 72 pins, 6.73 ns, 7 endpoints | +0.42 | −0.03 |
| `w3_rx_all` | 3 | −0.36 ns | 7 | +0.09 | **−0.32**: the front's history macro → `u_decide.na_re`, 8 pins, 6.47 ns, 3 endpoints | 0.00 | −0.36 |

- **Between flip-flops: three seeds, three places, none of them the same.** No hold
  violation in any. Each seed's failing place between flip-flops is at +0.12 ns or more in
  the other two. (`rx_age`, the output, is negative in all three; last bullet.)
- **`w2`: the repair's buffers again, not depth.** `c_re`'s running sum in `det_a`'s stage 2
  (the sum, plus a term, minus a term, 32 bits, in the block's body) has about 25 cells of
  logic and **41 `rebuffer` cells in series in the middle of it** (3.0 ns of the 6.73).
  The same chains were seen in `rx_symbol` and `dc_estimate` before their operators became
  modules (2026-11-29). The sum was above ADR 0011's width and had not been moved: part 2.
- **`w3`: the macro's own delay leaves little.** The 512 × 32 macro's output is 4.02 ns
  after its clock; the 2.1 ns left hold the narrowing's read side (three cells) and the
  wire to `na_re`, which here took 2.45 ns (an `xnor` of 1.03 ns and a buffer of 0.79 ns:
  load and distance, not logic). The same path was 1.64 and 1.71 ns in the front's runs
  `y1` and `y2`. Open: a register at the macro's output would end it and costs a cycle of
  the decision's schedule — the founder's question, not asked yet.
- `rx_age` as in the entry above (the probe's output delay against the clock tree).

**2. `det_a` alone with the running sums as modules** (`docs/gates/rx_front.md`, this
date; `src-dr1`, 3765d52's `hw/`; the set-up of `d1` to `d3` with `sum_alone.sv` added,
ten threads each, 40 min): 0.79 mm², 2281 flip-flops, no failing endpoint, hold +0.17 to
+0.24 ns.

| Run | Seed | Worst slack between flip-flops | its path | From an input |
|---|---|---|---|---|
| `d1`–`d3` (before) | the flow's, 2, 3 | +0.53, +0.49, +0.54 ns | stage 1 or P1·P2 | +0.59 to +0.68 |
| `e1_det_a` | the flow's | +0.38 ns | `p1` → `pp3`, 37 pins, 5.68 ns | +0.61 |
| `e2_det_a` | 2 | +0.51 ns | `p1` → `pp3`, 38 pins, 5.67 ns | +0.54 |
| `e3_det_a` | 3 | +0.41 ns | `p1` → `pp3`, 40 pins, 5.65 ns | +0.63 |

- The running sums are in no run's twelve worst paths (to +0.76 ns). They were not there
  before either: alone the block does not show the chain, so these runs say only that the
  change costs nothing in the sums. Whether the chain is gone is for the whole to say
  (`v1_rx_all`, `v2_rx_all`, from this tree, started with this entry).
- The block's least path is P1·P2 in all three (+0.38, +0.51, +0.41 ns), logic this
  change does not touch: a 31 × 31 product a cycle, in two runs of three under the 0.5 ns
  that the working practice asks of a block alone (`tools/syn/README.md`). The flow's
  seed went from +0.53 (`d1`) to +0.38 ns. It could be made of halves as the squares were.

**Open:** as the entry above, and: a register after the history macros' read (a cycle of
the schedule; the founder's); P1·P2 in halves; `dc_estimate`'s `pe_re`.

## 2026-12-01 · probe · `rx_handoff` alone after `dc_estimate`'s change: the history macro's read is its least path

`rx_handoff` alone with its 512 × 32 macro (the set-up of `b_ho_m2`, 2026-11-29, with
`sum_alone.sv` added and the hold margin 0.2 in place of 0.1; `src-pe1`, 6ed4a49's `hw/`;
`docs/gates/rx_front.md`, this date), three seeds, six threads each, 35 min beside two
runs of the receiver. Kept in `/data/radio-chip/asic-{p1,p2,p3}_rx_handoff-keep`.

| Run | Seed | Worst slack between flip-flops | its path | `dc_estimate`'s least path | Failing endpoints | Hold | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|
| `b_ho_m2` (before, hold margin 0.1) | the flow's | +0.26 ns | the macro → `s1_im`, 14 pins; `ss_re` → `m_ri` the same | +0.26 (`ss_re` → `m_ri`), +0.39 (`e_im` → `pe_re`) | 0 | +0.17 | 0.615 mm² | 1455 |
| `p1_rx_handoff` | the flow's | +0.19 ns | the macro → `s1_im`, 20 pins, 5.99 ns | +0.66 (`d_im` → `m_ii`) | 0 | +0.15 | 0.655 mm² | 1513 |
| `p2_rx_handoff` | 2 | +0.23 ns | the macro → `s1_im`, 17 pins, 5.94 ns | +0.65 (`d_im` → `m_ii`) | 0 | +0.16 | 0.655 mm² | 1513 |
| `p3_rx_handoff` | 3 | +0.18 ns | the macro → `s1_im`, 20 pins, 6.00 ns | +0.60 (`d_im` → `m_ii`) | 0 | +0.17 | 0.655 mm² | 1513 |

- **`dc_estimate` is out of the block's worst paths**: +0.60 to +0.66 ns in the three runs
  (+0.26 and +0.39 before, one run). The products of e·Σ₁ and the sum S are in no run's
  list (to +0.73 ns).
- **The block's least path in every run is the history macro's read into the sums `s1`,
  `s2`** (+0.18 to +0.25 ns, four to five of the worst five paths): the macro's output
  4.0 ns after its clock, then the sum's add. With the front's macro read (`w3`, −0.32 ns
  in the whole; entry above) this is the same thing twice: a read of a 512-word macro and
  logic after it in one cycle. Under the 0.5 ns asked of a block alone; in the whole it
  was −0.02 ns (`w1`), +0.25 and +0.27 (`w2`, `w3`).
- The area is 0.04 mm² more than `b_ho_m2`'s; the two differ in the hold margin as well as
  in the RTL, so the share of each is not known.

**Open:** a register after the history macros' read, in `rx_decide` and in `rx_handoff`
(a cycle of each schedule; the founder's).

## 2026-12-01 · probe · `rx_decide` alone with a register behind the history memory: the read is 2 ns clear

`rx_decide` alone with its two 512 × 32 macros (the set-up of `v1_rx_decide`, 2026-11-30:
hold margin 0.2, utilisation 40 %; `src-hr1`, e80ca55's `hw/`; the RTL and its gates in
`docs/gates/rx_front.md`, this date), three seeds, four threads each, 2 h 20 beside two
runs of the receiver. The run directories are `/data/radio-chip/asic-{h1,h2,h3}_rx_decide`.

| Run | Seed | Worst slack between flip-flops | its path | Into `rq_a`, `rq_b` (the macros' read) | Out of `rq_*` | Failing endpoints | Hold | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `v1_rx_decide` (before) | the flow's | +0.36 ns | `oc` → `ts_re`, 27 pins, 5.68 ns | — | — | 0 | +0.19 | 1.80 mm² | 5820 |
| `h1_rx_decide` | the flow's | +0.34 ns | `ts_re` → `qs_re`, 36 pins, 5.71 ns | +2.17 | +1.24 (`cq_im`, an output) | 0 | +0.18 | 1.80 mm² | 5887 |
| `h2_rx_decide` | 2 | +0.44 ns | `ts_re` → `qs_re`, 35 pins, 5.69 ns | +2.09 | +1.49 (`cq_im`) | 0 | +0.13 | 1.80 mm² | 5887 |
| `h3_rx_decide` | 3 | +0.38 ns | `ta_re` → `qa_re`, 37 pins, 5.69 ns | +2.08 | +1.30 (`cq_im`) | 0 | +0.17 | 1.80 mm² | 5887 |

The two columns of the register are from `report_checks -to`/`-from` its pins on each
run's `6_final` database (the worst endpoint of each); the rest from the flow's reports.

- **The macros' read ends in the register with 2.1 ns to spare** in the three runs (the
  macro's output 4.0 ns after its clock, then the flip-flop), and the least path out of
  the register has +1.24 ns or more. In the receiver whole the same read with the logic
  after it was the least path of one seed (`w3`, −0.32 ns, `u_decide.na_re`; entry above).
- **The block's least paths are the products it had before** (`t*` → `q*`, `oc` → `ts_*`,
  `na_re` → `pr_*`: +0.34 to +0.69 ns), the same level as `v1`'s +0.36; none of the worst
  ten of any run starts at a macro or at `rq_*`.
- 67 flip-flops more (of the RTL's two words of 32 bits and five flags of the schedule), the area the
  same to 0.01 mm². Hold is met in each (+0.13 ns at the least; the register's own data
  pins +3.7 ns).

**Not shown:** the receiver whole with this register (and `rx_handoff`'s, which is not
made yet); the block's +0.34 ns is under the 0.5 ns asked of a block alone, as before.

## 2026-12-01 · probe · `rx_handoff` alone with a register behind its history: +0.38 to +0.52 ns, the read 2 ns clear

`rx_handoff` alone with its 512 × 32 macro (the set-up of `p1_rx_handoff`, entry above:
hold margin 0.2; `src-hh1`, the `hw/` of this entry's branch before the review's commit,
which changed no RTL; the RTL and its gates in `docs/gates/rx_front.md`, this date),
three seeds, four threads each, 1 h 10 beside two runs of the receiver. The run
directories are `/data/radio-chip/asic-{k1,k2,k3}_rx_handoff`.

| Run | Seed | Worst slack between flip-flops | its path | Into `rq_word` (the macro's read) | Out of `rq_word` | Failing endpoints | Hold | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `p1`–`p3` (before) | the flow's, 2, 3 | +0.19, +0.23, +0.18 ns | the macro → `s1_im`, 17 to 20 pins | — | — | 0 | +0.15 to +0.17 | 0.655 mm² | 1513 |
| `k1_rx_handoff` | the flow's | +0.52 ns | `s2` → `p3_re`, 33 pins, 5.56 ns (the rotator's product) | +2.16 | +3.60 (`s1_re`) | 0 | +0.14 | 0.659 mm² | 1551 |
| `k2_rx_handoff` | 2 | +0.52 ns | `c2` → `p3_re`, 36 pins, 5.60 ns | +2.09 | +3.47 (`s1_re`) | 0 | +0.08 | 0.659 mm² | 1551 |
| `k3_rx_handoff` | 3 | +0.38 ns | `u_est.d_im` → `u_est.m_ri`, 30 pins, 5.77 ns | +2.17 | +3.76 (`s1_re`) | 0 | +0.13 | 0.659 mm² | 1551 |

The register's two columns are from `report_checks -to`/`-from` its pins on each run's
`6_final` database (the worst endpoint of each); the rest from the flow's reports.

- **The macro's read is out of the block's worst paths**: it ends in the register with
  2.1 ns to spare, and the sums and the replay's subtraction behind the register have
  3.5 ns or more. Before, the read with the sum's add behind it was the least path of
  every run.
- **The block's least paths are now products**: the replay's rotator (`s2`, `c2` →
  `p3_*`) and `dc_estimate`'s S·d* (`d_*` → `m_*`), +0.38 to +0.62 ns at the worst of
  each run. Two runs of three are above the 0.5 ns asked of a block alone; `k3` is not
  (+0.38, one endpoint group under 0.6).
- 38 flip-flops more in the netlist (51 in the RTL; the tool's count, not looked into),
  the area 0.004 mm² more. Hold is met in each; `k2`'s least is +0.08 ns, not at the
  register (its data pins have +3.85 ns).

**Not shown:** the receiver whole with the two registers (`rx_decide`'s, #115, and this
one); the runs of the whole in flight (`z1`, `z2`) are of the tree before both.

## 2026-12-01 · probe · the receiver whole from the tree before the two registers: two seeds fail in two new places; `rx_symbol`'s folds, phase and table as modules

Set-up as the whole receiver's entries above, with one change to the probe:
`rx_all.sh` now takes `OUT_CLOCK_LATENCY`, and these runs have it at 2.0 ns: the outputs
are required against a clock that arrives 2.0 ns after the port's edge (the tree's earliest
leaf in `w1`), in place of the edge itself. `rx_age` was negative in `w1` to `w3` for the
tree's delay alone (entries of 2026-11-30 and above), and the repair worked on it. **The
output figures below are not comparable with those entries.** Hold margin 0.2.

**1. The receiver whole**, `OUT_CLOCK_LATENCY=2.0 rx_all.sh z1 src-m2 1` and `z2 … 2`
(fc9830a's `hw/`: `dc_estimate`'s S as one sum, `det_a`'s sums as modules; before the
registers behind the two history macros), sixteen threads each, 7 h 28 and 7 h 34 min
beside each other and, from 12:30, beside two more runs of sixteen: 8.65 and 8.47 mm² of
cells, 39 680 flip-flops, 12 macros. Kept on the server in `asic-z{1,2}_rx_all`.

| Run | Seed | Worst setup slack | Failing endpoints | Hold | Between flip-flops | From an input | `rx_age` |
|---|---|---|---|---|---|---|---|
| `z1_rx_all` | 1 | −0.51 ns | 25 | +0.08 | **−0.51**: `u_data.u_sym.r4_im` → `r5_m`, 56 pins, 6.57 ns | +0.17 | +1.59 |
| `z2_rx_all` | 2 | −0.33 ns | 6 | +0.19 | **−0.33**: `u_ho.u_est.e_re` → `e_ri`, 20 pins, 6.45 ns | +0.12 | +1.68 |

- **Five seeds of the whole now, five places** (`w1` to `w3`, these two). What failed in
  `w1` to `w3` is positive here where the tree has the change for it: `det_a`'s running
  sums are in neither run's twelve worst paths, `dc_estimate`'s S is at +0.09 ns
  (`e_ii` → `ss_re`, `z2`). The history macros' reads, not yet registered in this tree,
  are at +0.16 and +0.22 ns in `z1` (`u_decide`'s → `na_im`, `u_ho`'s → `s1_re`).
- **`z1`: `rx_symbol`, three groups, 25 endpoints.** (a) `r4_im` → `r5_m` (3 endpoints,
  −0.51): the demapper's `||v| − t_hi| − t_lo`, four carry chains of 17 bits in the block's
  body, about 17 cells of logic and **35 `rebuffer` cells, 33 of them in series** (2.8 ns
  of the 6.57), the pattern of 2026-11-29 and of `w2`. (b) `r_cnt` → flip-flops named `ts`, `tc`
  (20 endpoints, −0.39, −0.36; 58 and 52 pins) and (c) `r_cnt` → `r1_tab` (2, −0.11; 57 pins): the
  issue's phase, the coefficient's table, `c·θ` (6 × 22 bits) and two subtractions of 22
  bits, and in (b) the quarter-wave table behind them in the same cycle. The RTL has the
  register `r1_tab` between the phase and the table; the netlist (`1_2_yosys.v`) has
  `r1_tab`'s two quadrant bits only (of 9) and 9 + 9 flip-flops `ts`, `tc` behind the table: the
  synthesis took the table for a memory with a registered read and moved the register to
  its output. The same is in `rx_handoff`'s rotator (`u_ho.tc`), where the cycle in front
  is an accumulator's add.
- **`z2`: `dc_estimate`'s product `e_re · Σ₁.im`, 6 endpoints.** Inside `smul_alone`, 20
  pins and no `rebuffer` cell; four cells of drive 1 take 0.90, 0.43, 1.12 and 0.48 ns
  (a `nand2_1` behind the register, a `nor4_1`), and the register's own output 0.42 ns:
  load and distance, not depth. The same product is at +0.19 ns for `e_rr` in this run
  and is in no worst path of `z1`. Not changed here; open.
- No hold violation; no failing path from an input or to an output.

**2. `rx_symbol` alone with the folds, the phase and the table as modules**
(`docs/gates/rx_symbol.md`, this date; `src-sy1`, the working tree of that entry; the
set-up of 2026-11-28's `b_rx_symbol` with today's file list, hold margin 0.2, four threads
each beside the two runs of the whole, 1 h 55 to 2 h 10 min). `sx1` is the same set-up
from 9c206af's `hw/` (`src-m3`), before the change. 0.79 mm² of cells in each, two
macros, no failing endpoint, no hold violation (+0.12 to +0.17 ns).

| Run | Tree | Seed | Worst slack between flip-flops | its path | The phase | The folds (`r4` → `r5_m`) | Flip-flops |
|---|---|---|---|---|---|---|---|
| `sx1_rx_symbol` | before | the flow's | +0.46 ns | `r5_m` → `r6_mag` | +0.62: `r_cnt` → `tc` (31 pins) | above +0.63 | 1574 |
| `sy1_rx_symbol` | after | 1 | +0.48 ns | `r5_m` → `r6_mag` | +0.61: `r_cnt` → `r1_tab` (39 pins) | above +0.70 | 1561 |
| `sy2_rx_symbol` | after | 2 | +0.43 ns | `pq_zre` → `p2_rr` | above +0.70 | +0.70 | 1561 |
| `sy3_rx_symbol` | after | 3 | +0.50 ns | `r5_m` → `r6_mag` | +0.58: `r_cnt` → `r1_tab` (33 pins) | above +0.67 | 1561 |

- **The register is back in front of the table.** `sx1`'s netlist has 9 + 9 flip-flops
  `ts`, `tc` and two of `r1_tab`; `sy1`'s has none of the first and all nine of `r1_tab`
  (`1_2_yosys.v`, by the names of its flip-flops). The block has 13 flip-flops fewer; the
  names account for 11 of them, the other two were not looked for.
- **Alone the block shows no gain and no cost**, as with `det_a`'s sums (entry above): the
  block's least paths are the products `|m|·q` and the first stage's, before and after,
  and what failed in the whole was at +0.62 ns and more alone before the change. One run
  of three is under the 0.5 ns asked of a block alone (`sy2`, +0.43, a product of the
  first stage that this change does not touch). Whether the two places are gone is for
  the whole to say; no run of the whole from this tree is made yet.

**Not shown.** One corner; no sign-off; two seeds of the whole, three of the block. Why
the repair leaves cells of drive 1 on `z2`'s path. The whole from the tree with the two
registers (`a1_rx_all`, `a2_rx_all`, 9c206af, in flight) and from this one.

**Open:** `dc_estimate`'s `e` products by load (`z2`); the table behind a register in
`rx_handoff`'s rotator and `nco` (moved by the synthesis as it was here); as the entries
above otherwise.

## 2026-12-02 · probe · the receiver whole closes setup at 160 MHz in two seeds from 25c212b; hold fails by 0.02 ns at a macro's pins in one; the reader's ready in `rx_data`

The receiver whole (`tools/syn/ihp_sg13g2/rx_all.sh`, the set-up of the entry above:
twelve macros placed by hand, hold margin 0.2, `OUT_CLOCK_LATENCY=2.0`, typical corner,
6.25 ns) from two trees, two seeds each.

| Run | Tree | Seed | Worst slack between flip-flops | Failing endpoints | Hold | From an input | `rx_age` | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|---|
| `a1_rx_all` | 9c206af (`src-m3`) | 1 | **−0.04 ns** | 1 | +0.05 ns | +0.19 | +1.63 | 8.37 mm² | 39 785 |
| `a2_rx_all` | 9c206af | 2 | **−0.14 ns** | 1 | +0.02 ns | +0.09 | +1.53 | 8.36 mm² | 39 785 |
| `b1_rx_all` | 25c212b (`src-m4`) | 1 | **+0.26 ns** | 0 | **−0.02 ns, 4 endpoints** | +0.51 | +1.52 | 8.39 mm² | 39 772 |
| `b2_rx_all` | 25c212b | 2 | **+0.19 ns** | 0 | +0.11 ns | +0.28 | +1.58 | 8.47 mm² | 39 772 |

9c206af has the registers behind the two history memories (#115, #116) and not
`rx_symbol`'s modules; 25c212b has both. `a1`, `a2`: 12:30 to 20:25 and 20:39 UTC on
2026-12-01. `b1`, `b2`: started 18:35 UTC, 16 threads each, routed by 02:38 and 01:57 UTC.

**`b1` and `b2` were finished in two goes.** The server's disk filled (0 bytes free) while
they were in their last steps: `b1` failed copying the routed database for the fill step,
`b2` writing the final report. Both were started again with the flow's own `make` line on
the same directories after the truncated files were removed, so the fill (which this
set-up does not use: a copy), the extraction and the final report are from the second go
and everything up to and including the detailed route from the first. The routed
databases (`5_route.odb`, written 02:38 and 01:57) are whole files of the size of the
other runs'. `c1` and `c2` (below) were in the detailed route at the time and kept
running.

**Findings.**
- **No setup violation in either seed from 25c212b: the first runs of the whole receiver
  that close setup at 160 MHz.** Least paths: `b1` `rx_decide`'s `ts_im` → `qs_im` (+0.26), the
  Viterbi's `bm_pm` → `path` (+0.29), `rx_symbol`'s `r5_m` → `r6_mag` (+0.36); `b2`
  `cordic`'s `y` → `y` and `fft64`'s `nw_i` → `pre` (+0.19 each). Two seeds, one corner:
  under the 0.5 ns asked of a block alone, and each run of the whole so far has had its
  least path in another place.
- **`rx_symbol`'s two places of `z1` are in no worst path.** The folds (`r4` → `r5_m`,
  −0.51 ns in `z1`) and the phase with the table (`r_cnt` → `ts`/`tc`, −0.39) are not
  among the worst paths listed for `b1` or `b2` (40 a path group); the block's least is the product behind them
  (+0.36). `dc_estimate`'s `e` products (`z2`, −0.33) are not among them either, without
  a change: in `a1` they are at +0.02 and +0.17. That one is placement.
- **`a1`, `a2`: one endpoint each, the reader's `in_ready` in `rx_data`**, from `sigma_q`
  (46 pins, 6.13 ns) and `base_q` (50 pins, 6.26 ns): a chain of logic, no slow cell and
  five `rebuffer` cells in `a2`'s. The window's start, its comparison with the beat count,
  the state after the window, a second sum and the ready's comparisons follow each other
  in a cycle. In `b1` and `b2` (the same `rx_data.sv`) the endpoint is not among the
  worst paths listed.
- **Hold: `b1` fails by 0.02 ns at four data pins of the deinterleaver's 64 × 22 macro**
  (`u_deint.u_bank0`, from `rx_symbol`'s `soft_v`), with the margin of 0.2 asked of the
  repair. The same pins are the least hold of `a1` and `a2` (+0.05, +0.02). The entry of
  2026-11-30 had the same at the 512-word history macro. A larger margin for runs with
  macros is a question for the founder; not changed here.

**The reader's ready** (`docs/gates/rx_data.md`, this date; no change of function): the
ready is formed for a window's end and for none side by side, and `win_last` selects.
`c1_rx_all`, `c2_rx_all` (`src-r1`: that entry's `rx_data.sv` before the review's two
changes of naming and comment, the same logic; seeds 1 and 2, 8
threads each, started 20:59 UTC) are in the detailed route as this is written; their
estimates so far, against `b`'s:

| Run | After placement | After the clock tree | After the global route |
|---|---|---|---|
| `b1` / `b2` | −0.89 / −0.78 | −0.02 / −0.08 | −0.20 / −0.22 |
| `c1` / `c2` | −0.77 / −1.29 | −0.16 / −0.09 | −0.11 / −0.18 |

The estimates do not tell the two trees apart, and `b` shows the path passes without the
change in two seeds; the change is for the path that failed on the tree before (`a1`, `a2`, the same two
seeds); on the tree it is applied to, the endpoint has not failed.

**Not shown.** One corner (typical); no sign-off; two seeds a tree. That `c1`, `c2` end
as `b` did. That the change of the ready gains anything: the endpoint failed in two runs
of four without it. Hold at the macros' pins in every seed.

**Open:** the hold margin for runs with macros; the ready as `ready_0` alone
(`rx_data.md`); as the entries above otherwise.

**Housekeeping.** To free the disk, the working directories (`<top>/run`) of fourteen runs
journalled above were removed: `w1` to `w3`, `z1`, `z2` (`rx_all`) and `m1`, `t1`, `u1` to
`u3`, `x1`, `x3`, `y1`, `y2` (`rx_front`). Each has its kept copy (`asic-<run>-keep`:
reports, logs, the final database, parasitics and netlist).

## 2026-12-02 · probe · the whole with the reader's ready: one seed closes, the other fails in `dc_estimate` (−0.32 ns) and hold at the history macro; the hold margin is 0.3 from here on; `dc_estimate`'s products in halves

**1. `c1_rx_all`, `c2_rx_all`** (the entry above: `src-r1`, main's `hw/` at 25c212b with
#118's `rx_data.sv` in its logic; hold margin 0.2, `OUT_CLOCK_LATENCY=2.0`, 8 threads
each; 20:59 UTC on 12-01 to 07:02 and 07:21).

| Run | Seed | Worst slack between flip-flops | Failing endpoints | Hold | From an input | `rx_age` | Cell area | Flip-flops |
|---|---|---|---|---|---|---|---|---|
| `c1_rx_all` | 1 | **+0.06 ns** | 0 | +0.08 ns | +0.29 | +1.47 | 8.50 mm² | 39 772 |
| `c2_rx_all` | 2 | **−0.32 ns** | 5 | **−0.03 ns, 1 endpoint** | +0.28 | +1.57 | 8.66 mm² | 39 772 |

- **`c2`: all five endpoints are in `dc_estimate`.** Four of `m_ii` (S·d*'s product,
  31 × 13, inside `smul_alone`): from `d_im` −0.32 ns, 38 pins, 6.15 ns, with the launch's
  clock 0.31 ns behind the capture's (2.42 against 2.11 ns) and two cells of 0.46 and
  0.50 ns; from `ss_im` −0.10. One of `pa_re` (A·Σ₂, a product by a constant in the
  block's body): from `rx_handoff`'s `s2_re`, −0.07 ns, 59 pins of which 47 are `rebuffer`
  cells of the timing repair in series (2.8 ns), the chain of `det_a`'s sums (2026-12-01)
  on an expression that is not in a kept module.
- **`c1`: no failing endpoint; the least path is again `dc_estimate`'s** (`e_im` → `e_ii`,
  +0.06 ns, 25 pins, 6.05 ns), then the Viterbi's (+0.22).
- **The reader's `in_ready` is not among the worst paths listed in either run** (40 a
  path group), as in `b1`, `b2` without the change: these four runs do not show a gain
  from it.
- **Hold: `c2` fails by 0.03 ns at one pin of `rx_decide`'s 512-word history macro**
  (from `fi`), the pins of 2026-11-30's entry; `c1`'s least hold is the same macro's
  (+0.08).
- **The same tree does not close from one seed to the next**: `b1`/`b2` +0.26/+0.19,
  `c1`/`c2` +0.06/−0.32, where the two trees differ in the reader's ready only and the
  failing block is another. `dc_estimate`'s products have been the least path of the
  whole in three runs now (2026-11-30, −0.22; `z2`, −0.33; `c2`), each time another
  product.

**2. The hold margin is 0.3 ns for runs with memory macros** (the founder, 2026-12-02):
`rx_all.sh` sets it whatever the set-up taken has, `front_mem_blocks.sh` likewise
(`tools/syn/README.md`). 0.2 failed at a macro's pins in `b1` (0.02 ns) and `c2`
(0.03 ns) and on 2026-11-30. `d1_rx_all`, `d2_rx_all` (main 35136a9, `src-m5`, seeds 1
and 2, margin 0.3, 12 threads each, started 06:45 UTC) are in flight.

**3. `dc_estimate` with every product in two halves and A·Σ₂ in a module**
(`docs/gates/rx_front.md`, this date; no change of function or latency). Alone: +0.71 ns
before, +1.03 to +1.05 ns after in three seeds, 13 % more cell area (that entry has the
table). `g1_rx_all`, `g2_rx_all` (that entry's tree before the review's changes of an
unread operand and comments, `src-e1`; seeds 1 and 2, margin 0.3, 4 threads each, started
08:28 UTC) are in flight.

**Not shown.** That either change holds in the whole (`d`, `g` in flight). One corner; no
sign-off; two seeds a tree. What the margin 0.3 costs in setup.

**Housekeeping.** The working directories of `a1`, `a2`, `b1`, `b2`, `c1`, `c2` were
removed after their kept copies were made (reports, logs, the final database).

## 2026-12-02 · probe · the whole with the hold margin 0.3: hold is met (+0.10 ns at a macro, +0.17 ns), setup fails in both seeds (−0.30, −0.39 ns) in four places of three blocks; the final report stops at the grid's check, and rows are cut beside the macros

**1. `d1_rx_all`, `d2_rx_all`** (main 35136a9, `src-m5`; seeds 1 and 2, hold margin 0.3,
`OUT_CLOCK_LATENCY=2.0`, 12 threads each; 06:45 to 13:55 and 14:15 UTC). Both were routed
and extracted; **the flow's final report did not complete** (item 2), so the figures are
static timing on `6_final.odb` with `6_final.spef` (`tools/probe_run.sh paths`, and
`report_worst_slack`, `report_checks -path_delay min` on the same; typical corner). No
area or cell counts for that reason.

| Run | Seed | Worst slack between flip-flops | Failing endpoints | Hold | From an input | `rx_age` | Hold buffers |
|---|---|---|---|---|---|---|---|
| `d1_rx_all` | 1 | **−0.30 ns** | 6 | **+0.10 ns** | +0.14 | +1.57 | 1925 + 101 |
| `d2_rx_all` | 2 | **−0.39 ns** | 22 | **+0.17 ns** | +0.21 | +1.51 | 2009 + 79 |

- **Hold is met in both, with the least at a macro's pins in `d1`** (+0.10 ns,
  `rx_symbol`'s slot memory, 64 × 32, `A_DIN`, from `p4_im` through one mux; its library
  hold time is 0.53 ns); `d2`'s least is +0.17 ns, between flip-flops (`rx_latch`'s
  `out_im` to `nco`'s `y1_im`). At 0.2 the four runs before gave −0.02, +0.11, +0.08 and
  −0.03 (`b1`, `b2`, `c1`, `c2`): two runs against four, 0.14 ns apart among themselves.
- **What it cost in cells**: 2026 and 2088 hold buffers, against 745 and 678 in `c1`,
  `c2` at 0.2 (endpoints with hold violations found by the repair after the clock tree:
  2235 and 2306 against 1002 and 779).
- **`d1`'s failing endpoints**: five of `rx_decide`'s correlator's sum (`u_corr`,
  `q_re` → `g_re`, −0.30 ns, 44 pins, with one `a221oi_1` of 1.23 ns, a cell of the
  least size left on a heavy net) and one of `dc_estimate`'s products (`e_im` → `e_ir`,
  −0.09 ns, 29 pins, launch clock 0.06 ns late).
- **`d2`'s**: one of `dc_estimate`'s `e_rr` (−0.39 ns, 23 pins, the launch's
  clock 0.12 ns behind the capture's and one `nand2_1` of 1.05 ns: not depth alone) and eight more of its
  `e_ii`, `e_ri` (to −0.13); eight of the front's CORDIC, stage 2 (`y` → `x`, −0.37 ns,
  43 pins, one `nand4_1` of 1.26 ns and an `o21ai_1` of 0.70 ns); five of `rx_decide`'s
  `rhs` (from `res_energy`, −0.31 ns, 52 pins, no slow cell: depth).
- **`dc_estimate`'s e·Σ₁ products fail in both** (they are the products #119 has since
  put in halves; `g1`, `g2`, in flight, have that change as it was before the review,
  `src-e1`). The other three places closed
  in `b1`, `b2`, `c1` and are new as failing endpoints of the whole: the correlator's sum
  and the CORDIC's stage each with one unsized cell of over 1.2 ns, which reads as the
  repair's residue, not the logic's depth; `rhs` was the third least path of `d1` too
  (+0.11).
- **Whether the larger margin is what cost the setup is not shown.** The same tree at
  0.2 gave +0.06 and −0.32 (`c1`, `c2`; `src-r1` and `src-m5` differ in #118's review changes, not in function), so
  seed 1 lost 0.35 ns and seed 2 0.06 ns with three times the hold buffers; four runs,
  each placed anew, do not separate the margin from the placement.

**2. The final report stopped at the check of the supply grid** (`[ERROR PSM-0069] Check
connectivity failed on VSS`, the same in both runs: 860 shapes and 220 filler cells, of
ten ground rails). The rails are those of the rows in the 40 µm between two macros of the
upper row (`rx_deint`'s second bank's two; x 3245.8 to 3281.3 µm, y 4736 to 4805). Not
timing, and nothing of the design: the hand placement of `rx_all_macros.tcl`.

- **A stripe grazes the gap's edge.** The grid's ground stripes on TopMetal1 are 75.6 µm
  apart (the power stripes between them), 2.2 µm wide; the one here lies at 3281.06 to
  3283.26 and overlaps the rails' ends by 0.22 µm, where no via is made: each run's
  `2_4_floorplan_pdn.log` has ten lines `[WARNING PDN-0110] No via inserted between
  Metal1 and TopMetal1 at (3281.06, …) … on VSS`, seven hours before the final report.
  The other gaps have a stripe in mid-gap for each net (off the pitch for one of them;
  read from `d1`'s final database by the review); this one has that for VDD only. The row
  of macros is centred in the core and the core follows the cell area, so the place moves
  with the die: 4863.6 µm here, 4864.7 in `b1`/`b2` (no such line, and their reports
  completed), 4879.6 in `c1`, 4870.9 in `g1` (no such line; its report is not reached yet).
- Reproduced from `d1`'s `2_2_floorplan_macro.odb` in a minute
  (`tools/syn/ihp_sg13g2/pdn_check.sh d1_rx_all`: `cut_rows`, the platform's `pdn.tcl`,
  `pdngen`, `check_power_grid`): VSS fails with those ten rails, VDD passes. With
  `-halo_width_x 20.5` given to `cut_rows` both pass (no row is left in a 40 µm gap).
  `g1`'s floorplan as it is passes. (That floorplan of `d1` went with its working
  directory; the script wants a run whose directory is still there.)
- **`rx_all.sh` now writes `cut_rows -halo_width_x 20.5` as the run's `TAPCELL_TCL`**
  (the platform sets it with `?=`; `make print-TAPCELL_TCL` with the line added to
  `d1`'s config printed `/work/rx_all/tapcell.tcl`). It applies to all twelve macros: every
  row beside one ends 20.5 µm from it, not 2, and the strips between the 512-word
  macros and the core's edge (about 38 µm wide over 220 and 460 µm) are halved.
  `h3_rx_all`, `h4_rx_all` (main 5fe0992, `src-m6`, seeds 3 and 4, margin 0.3, 12 threads
  each, started 14:40 UTC) run with it; their floorplan's log will say first.

**Not shown.** Area and counts of `d1`, `d2`. The grid with the wider cut on any die but
`d1`'s, the narrowed strips at the core's edge among it; a whole run with it. That the margin 0.3 costs setup, or how
much. `g1`, `g2`, `h3`, `h4` in flight. One corner; no sign-off.

**Housekeeping.** `d1`, `d2`: the flow's working directories (`rx_all/run`) removed after the kept copies (reports,
logs, final database, with the extraction and constraints added this time).

## 2026-12-03 · probe · the whole with `dc_estimate`'s halves, four runs at hold margin 0.3: hold met (+0.15 to +0.22 ns), setup short by 0.04 to 0.31 ns, the path now `rx_data`'s `sigma_q` to `mend_q` in three of four; the final report completes with the rows cut

**Runs** (`OUT_CLOCK_LATENCY=2.0`, hold margin 0.3, typical corner; the flow's own final
report in all four):

- `g1_rx_all`, `g2_rx_all`: `src-e1`, main 35136a9 with #119's `dc_estimate.sv` as it was
  before the review (it differs from main's in a comment and in a zero operand given by a
  named signal); seeds 1 and 2, 4 threads each, 08:28 UTC on 12-02 to 23:29 and 00:13;
  `rx_all.sh` before the rows' cut.
- `h3_rx_all`, `h4_rx_all`: main 5fe0992 (`src-m6`), seeds 3 and 4, 12 threads each, 14:40
  to 22:34 and 22:11 UTC on 12-02; `rx_all.sh` with `cut_rows -halo_width_x 20.5`.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers |
|---|---|---|---|---|---|---|---|---|---|
| `g1_rx_all` | 1 | **−0.07 ns** | +0.30 | 5 | +0.19 ns | +1.59 | 8.72 mm² | 39 878 | 2696 + 114 |
| `g2_rx_all` | 2 | **−0.31 ns** | +0.35 | 7 | +0.22 ns | +1.43 | 8.53 mm² | 39 878 | 2155 + 78 |
| `h3_rx_all` | 3 | +0.05 ns | **−0.04** | 1 | +0.15 ns | +1.31 | 8.44 mm² | 39 878 | 2303 + 99 |
| `h4_rx_all` | 4 | **−0.08 ns** | +0.42 | 1 | +0.16 ns | +1.28 | 8.74 mm² | 39 878 | 3206 + 125 |

- **No run closes setup; none fails hold.** The least hold is at a macro's pins in each
  (`rx_deint`'s first bank in `g1`, `rx_decide`'s history in `g2`, `rx_symbol`'s slot
  memory in `h3`, `h4`). Six runs at 0.3 now, +0.10 to +0.22 ns (`d1`, `d2` by
  static timing on the final database).
- **`rx_data`'s `sigma_q` → `mend_q`, `ended_q`, `mark_q` is the least path between
  flip-flops in `g1` (−0.07, −0.06, −0.03 ns), `g2` (−0.31, −0.30, −0.28) and `h4`
  (−0.08; `ended_q` +0.02, `mark_q` +0.05).** 43 to 46 pins, 6.07 to 6.31 ns, the launch's
  clock 0.14 ns behind the capture's in `g1`, `g2` (0.06 in `h4`), and one cell of over 1 ns two thirds along (an `o21ai_1`, the least size, of 1.06 and
  1.13 ns, the same cell of the netlist, in `g1`, `g2`; a `nor4_2` of 1.03 ns in `h4`);
  the listed paths to `idx_q`, `base_q`, `wd_q` and others of the reader's state pass the
  same cell. In `b`, `c`, `d` it was not among the forty worst
  listed; the logic is #118's and before.
- **`dc_estimate`**: in `g1` two endpoints of one half-product fail by 0.05 and 0.04 ns
  (`e_re` → `e_ri_h`, 18 pins, 5.96 ns, clocks level); in `g2`, `h3`, `h4` no path of
  `dc_estimate` is among the forty listed (in `g1` eleven of the forty are
  `e_re` → `e_ri_h`, −0.05 to +0.27 ns). In `d1`, `d2`,
  before the halves, its products failed by 0.09 and 0.39 ns with 1 and 9 endpoints.
- **`g2`'s other four endpoints are the front's CORDIC, stage 2** (`y` → `y`, `x`,
  −0.13 ns, 45 pins; the launch's clock 0.08 to 0.09 ns behind), as in `d2`.
- **`h3`'s one failing endpoint is from an input** (`in_re[8]` → `dc_block`'s `m_re`,
  −0.04 ns, 37 pins, 7.12 ns from the port), and its path carries nine delay cells of the
  hold repair (`hold*`, `dlygate4sd3_1`, 3.43 ns together: three before the input's
  buffer, five in the logic, one before the flip-flop) beside two `buf_1` of 0.71 and
  0.45 ns. A reading, not shown: the input is timed from the port's edge and the
  flip-flop's clock comes 2.19 ns later, so the repair delays the input for hold and the
  path then misses setup; no hold figure of these endpoints before the repair was taken,
  and the cells in the logic may serve other short paths. `d1`'s input paths carry seven
  to nine such cells too (3.47 to 3.68 ns, +0.14 ns); `h3` is where it crosses zero. The
  outputs had the like from the other side (`OUT_CLOCK_LATENCY`, 2026-11-30); the inputs
  have no such constraint. Between flip-flops `h3` has +0.05 ns (`rx_handoff`'s `ft` →
  `vm`).
- **The final report completes with the rows cut** (`h3`, `h4`: `All shapes on net VSS
  are connected`, and VDD; no `PDN-0110` between Metal1 and TopMetal1 in the floorplan's
  log; die 4878.8 µm). `g1`, `g2` completed without it (die 4870.9).
- **Hold buffers**: 2233 to 3331 a run, against 745 and 678 at 0.2 (`c1`, `c2`). Cell area
  8.44 to 8.74 mm² against 8.50 and 8.66 in `c`, which has 106 fewer flip-flops (the
  halves' registers).

**Read together.** At margin 0.2 the tree before the halves gave +0.26, +0.19, +0.06,
−0.32 ns (`b`, `c`); at 0.3, −0.30, −0.39 before the halves (`d`) and −0.07, −0.31,
−0.04, −0.08 with them (`g`, `h`). The halves take `dc_estimate` out of the worst paths
(one residue of 0.05 ns in four runs). The least path is `rx_data`'s reader's in three
runs and an input's in the fourth; the CORDIC's stage fails beside the reader in one.

**Not shown.** Whether 0.3 costs setup against 0.2 on the same tree and seed (no pair
differs in the margin alone). `g` and `h` differ in the rows' cut, the seeds, the threads
(4 and 12) and the synthesised netlist (top area 9.361 against 9.391 mm² in
`synth_stat.txt`, from trees that differ in `dc_estimate`'s zero operand and comments;
which of these moves the area was not looked for), so the cut's effect on timing is not
separated either. One corner; no sign-off.

**Housekeeping.** `g1`, `g2`, `h3`, `h4`: the flow's working directories removed after the
kept copies (reports, logs, final database, extraction, constraints, path reports).

## 2026-12-03 · probe · the whole with `rx_data`'s end by a mark off `win_last`: two seeds of four close setup (+0.09, +0.08 ns), the other two fail by 0.08 and 0.04 ns in `dc_block`'s accumulator; hold +0.05 to +0.12 ns

**Runs.** `i1_rx_all` to `i4_rx_all`: `src-s1`, main 5fe0992's `hw/` with this entry's
commit's `rx_data.sv` (`docs/gates/rx_data.md`, 2026-12-03); seeds 1 to 4, hold margin
0.3, `OUT_CLOCK_LATENCY=2.0`, rows cut beside the macros, 8 threads each; 00:30 UTC to
11:38, 10:41, 11:34, 10:53. The flow's own final report in all four (the grid's check
passes); typical corner.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers |
|---|---|---|---|---|---|---|---|---|---|
| `i1_rx_all` | 1 | **−0.08 ns** | +0.05 | 1 | +0.09 ns | +0.93 | 8.54 mm² | 39 878 | 2275 + 61 |
| `i2_rx_all` | 2 | +0.03 ns | **−0.04** | 2 | +0.12 ns | +1.67 | 8.52 mm² | 39 878 | 2129 + 76 |
| `i3_rx_all` | 3 | **+0.09 ns** | +0.37 | 0 | +0.06 ns | +1.62 | 8.44 mm² | 39 878 | 2153 + 60 |
| `i4_rx_all` | 4 | +0.15 ns | **+0.08** | 0 | +0.05 ns | +1.57 | 8.41 mm² | 39 878 | 1941 + 64 |

- **`i3` and `i4` have no failing endpoint** (worst of all groups +0.09 and +0.08 ns, the
  latter from an input).
- **No path from `rx_data`'s `sigma_q` is among the forty listed in any run**; in `g1`,
  `g2`, `h4` it was the least (−0.07, −0.31, −0.08 ns).
- **Both failures are `dc_block`'s accumulator `m`** (the front's first block).
  `i1`: `m_re` → `m_re`, −0.08 ns, one endpoint, 59 pins of which 30 are `rebuffer` cells
  of the timing repair (2.19 ns together) and one is a delay cell of the hold repair
  (`dlygate4sd3_1`, 0.38 ns, the path's largest cell and more than the 0.08 ns it lacks),
  clocks level (2.06, 2.07): the chain of
  2026-12-01's `det_a` and 12-02's `dc_estimate`, on a sum that is in the block's body.
  `i2`: `in_im[8]` → `m_im`, −0.04 ns and a second endpoint, 34 pins, with seven of the hold
  repair's delay cells on the path (3.13 ns together), as `h3`'s; `i4`'s least path is
  the like (+0.08 ns, nine cells, 3.78 ns).
- **Hold** is met in all four: the least at `rx_decide`'s 512-word history macro in `i1`,
  `i2`, `i4` and at `rx_symbol`'s slot memory in `i3`. Ten runs at 0.3 now, +0.05 to
  +0.22 ns.
- `i3`'s least path is `rx_handoff`'s `out_cfo` → `dc_estimate`'s `e_re` (+0.09 ns, 20
  pins, one `a21oi_1` of 1.32 ns).

**Read together.** With hold margin 0.3, seeds 1 to 4: −0.07, −0.31, −0.04, −0.08 ns
before this change (`g1`, `g2`, `h3`, `h4`) and −0.08, −0.04, +0.09, +0.08 ns with it.
The pairs of the same seed differ in threads (and `g` from `i` in the rows' cut and
`dc_estimate`'s text) as well, and one seed's place is not the next's: what the runs show
is that the reader's path is gone from the list, and that the failures left are the
front's first accumulator, from itself behind the repair's buffers and from the input,
with the hold repair's delay cells on the failing path in both.

**Not shown.** That the same tree closes in every seed (two of four do). The slow corner;
sign-off. Why the hold repair delays the inputs (read on 2026-12-03 as the port's ideal
edge against a clock 2 ns later; no measurement yet).

**Housekeeping.** `i1` to `i4`: the flow's working directories (`rx_all/run`) removed after the
kept copies.

## 2026-12-04 · probe · the whole with the inputs' clock 2 ns late and `dc_block`'s sums in modules: the hold repair's cells on the input paths read are none to two (0.8 ns) where they were seven to nine (3.1–3.8 ns), and its second pass stops short of the margin in three runs of four; `dc_block`'s accumulator −0.57 and +0.27 ns before the modules, +1.02 and +0.86 ns with them; one seed of two closes either way (+0.19, +0.04 ns), `m1` fails by 0.22 ns in `det_a`'s first stage

**The constraint** (`tools/syn/ihp_sg13g2/rx_all.sh`, `IN_CLOCK_LATENCY`, this entry's
commit; the runs had the same lines from a copy of the script on the server). The inputs
are launched by a second clock, `clk_in`, that is 2.0 ns after the port's edge, as the
outputs have been required against `clk_out` since 2026-11-30: whatever gives the samples
is on a tree like ours. `constraint.sdc` of all four runs ends
`set_input_delay [expr $clk_period * 0.2] -clock clk_in $non_clock_inputs`.

**Runs.** Seeds 1 and 2, hold margin 0.3, `OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`,
rows cut, 8 threads each, started 2026-12-03 12:52 UTC, typical corner, the flow's own
final report in all four. `k1_rx_all`, `k2_rx_all`: `src-s1`, main 41d5c0b's `hw/` (ended
23:11, 23:50). `m1_rx_all`, `m2_rx_all`: `src-s2`, that with this entry's commit's
`dc_block.sv` (`docs/gates/rx_front.md`, 2026-12-04; ended 22:16, 22:46).

| Run | Tree | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers |
|---|---|---|---|---|---|---|---|---|---|---|
| `k1_rx_all` | main | 1 | −0.45 ns | **−0.57** | 5 | +0.19 ns | +0.99 | 8.97 mm² | 39 878 | 2502 + 3 |
| `k2_rx_all` | main | 2 | **+0.19 ns** | +0.27 | 0 | +0.12 ns | +1.49 | 8.96 mm² | 39 878 | 2277 + 0 |
| `m1_rx_all` | with `dc_block`'s modules | 1 | **−0.22 ns** | +0.30 | 4 | +0.13 ns | +1.53 | 8.42 mm² | 39 878 | 2395 + 0 |
| `m2_rx_all` | with `dc_block`'s modules | 2 | **+0.04 ns** | +0.39 | 0 | +0.08 ns | +1.52 | 8.72 mm² | 39 878 | 2144 + 90 |

(Hold buffers: after the clock tree and after the global route. Cell area includes the
macros and the clock tree; the runs differ in it by far more than `dc_block`'s 0.02 mm²,
and it is not read here.)

- **The hold repair's second pass stopped short of the margin in `k1`, `k2`, `m1`**
  (`[WARNING RSZ-0064] Unable to repair all hold checks within margin` in `5_1_grt.log`):
  it ended at 0.226, 0.226 and 0.250 ns of the 0.3 asked, keeping 3, 0 and 0 buffers.
  `m2` reached 0.301 with 90, and each of `i1`–`i4` reached 0.300 with 60 to 76 and no
  warning. Hold is met in the final report of all four all the same (the table). Whether
  the inputs' constraint does this is not shown: three runs of four with it, none of four
  without.

- **The inputs' delay cells.** The shortest path from `in_im[8]` to the 512-word history
  macro's `A_DIN[8]` has two `dlygate4sd3_1` in `k1` and in `m2` (0.75 and 0.82 ns
  together; timing analysis on the kept final databases with their parasitics), where `i2`
  had seven (3.13 ns) and `h3`, `i4` nine. On the other input paths read: two on `m1`'s
  and `m2`'s worst to the accumulator (0.78, 0.80 ns), one on `k2`'s (0.36 ns), none on
  `k1`'s (a `buf_16` named for the repair, 0.06 ns). The hold slack at `A_DIN[8]` is +2.03
  and +1.88 ns, and the least of the thirty endpoints listed from the sample inputs +1.28
  and +1.59 ns; most of that is the constraint itself (the 1.25 ns given to the outside
  counts for the minimum too, on a clock as late as ours), not a measured margin. Why two
  cells are left was not looked into. The count of hold buffers in the whole did not fall
  (both passes: 2234 to 2505, against 2005 to 2336 in `i1`–`i4`).
- **`dc_block`'s accumulator, the worst path to any of its 48 flip-flops** (the same
  analysis):

  | Run | From a flip-flop | From an input |
  |---|---|---|
  | `k1` | −0.45 ns (`n` → `m_re[22]`) | −0.57 ns (`in_re[0]` → `m_re[22]`) |
  | `k2` | +0.34 ns | +0.27 ns |
  | `m1` | +1.63 ns | +1.02 ns |
  | `m2` | +1.38 ns | +0.86 ns |

  `k1`'s five failing endpoints are all `m_re`. Its failing paths carry no chain: one
  buffer named for the hold repair (`buf_16`, 0.06 ns) and two `rebuffer` cells (0.20 ns)
  on the input's, none on the flip-flop's; both go through one `a221oi_1` of 1.04 ns. So
  the accumulator still failed in this seed with no chain and no delay cell on the path
  (`k2`, the same tree, has +0.27 and +0.34 ns, and the block alone +1.44 ns). With the
  sums in modules the accumulator is not among the listed paths of either run; `m1`'s and
  `m2`'s figures from an input include the two delay cells' 0.8 ns.
- **`m1`'s failure is `det_a`'s first stage**: `dc_block`'s `out_im[4]` → `a_re1[23]`,
  −0.22 ns, four endpoints, all `a_re1`. The path is a product (`u_m_ki_xi`, a module) and
  then the sum of two products in `det_a`'s body, in one cycle: five `buf_16` in series
  from the launching flip-flop (0.84 ns, one of them a `rebuffer`), the product, then the body's sum ending in six
  `rebuffer` cells of drive 1 (0.44 ns), the capture's clock 0.14 ns before the launch's
  (2.00 against 2.14). In `m2` the same path is the least, +0.04 ns. It is not among the
  paths listed for `i1`–`i4` or `k1`, `k2` (eighty a run).
- **Hold** is met in all four; the least is at `rx_symbol`'s slot memory in `k1`, `k2` and
  at the deinterleaver's first bank in `m1`, `m2`. Fourteen runs at 0.3 now, +0.05 to
  +0.22 ns.
- `k2`'s least path is the Viterbi decoder's `metric` → `ma` (+0.19 ns).

**Read together.** Same seeds, same settings, the sources differing in `dc_block.sv` only
(the synthesised flat logic differs throughout: the mapping of the top's body is not the
same cells in `k` and `m`): −0.57 and +0.19 ns without the modules, −0.22 and +0.04 ns
with them, the failing block `dc_block` in the one and `det_a` in the other. Two seeds a
tree do not order the trees by their worst slack; what the runs show is narrower: the
accumulator's own paths have 0.9 to 1.6 ns to spare with the modules in both seeds where
they had −0.57 to +0.34 ns without. `det_a`'s first stage is the least path in both `m`
runs and is listed in none of the six runs before; whether the modules exposed it or the
remapping made it is not shown.

**Not shown.** That either tree closes in every seed. What the inputs' constraint does to
setup by itself: `k` against `i` differs in the constraint alone (same `hw/`), −0.57 and
+0.19 ns against −0.08 and −0.04 ns in seeds 1 and 2, which is one worse and one better.
The slow corner; sign-off.

**Next.** `det_a`'s first-stage sum (two products added in the body) as a module, by
ADR 0011 (an add behind products, once the probe shows it failing), without a change of
latency.

**Housekeeping.** `k1`, `k2`, `m1`, `m2`: the flow's working directories (`rx_all/run`)
removed after the kept copies (reports, logs, final database, parasitics, constraints).

## 2026-12-04 · probe · the whole with `det_a`'s first-stage sums in modules: seed 1 closes (+0.27 ns, where it failed by 0.22 ns in that stage), seed 2 fails by 0.30 ns in the front's CORDIC; hold +0.06 and +0.19 ns, the repair reaching its margin in both

**Runs.** `n1_rx_all`, `n2_rx_all`: `src-s3`, main b03cb6d's `hw/` with this entry's
commit's `det_a.sv` (a comment's wording apart; `docs/gates/rx_front.md`, the second entry of
2026-12-04); seeds 1
and 2, hold margin 0.3, `OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 8
threads each, 00:34 UTC to 08:36 and 08:24, typical corner, the flow's own final report in
both. The runs to compare are `m1`, `m2` of the entry before: the same seeds and settings,
the sources differing in `det_a.sv` only.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers |
|---|---|---|---|---|---|---|---|---|---|
| `m1_rx_all` (before) | 1 | −0.22 ns | +0.30 | 4 | +0.13 ns | +1.53 | 8.42 mm² | 39 878 | 2395 + 0 |
| `n1_rx_all` | 1 | **+0.27 ns** | +0.58 | 0 | +0.06 ns | +1.63 | 8.46 mm² | 39 882 | 2152 + 70 |
| `m2_rx_all` (before) | 2 | +0.04 ns | +0.39 | 0 | +0.08 ns | +1.52 | 8.72 mm² | 39 878 | 2144 + 90 |
| `n2_rx_all` | 2 | **−0.30 ns** | +0.83 | 7 | +0.19 ns | +1.49 | 8.47 mm² | 39 882 | 2124 + 64 |

- **`det_a`'s first stage.** `n1`: `dc_block`'s `out_im` → `a_re1` +0.28 ns and `out_re` →
  `a_im1` +0.29 ns, the second and fourth of the listed paths (`m1`: −0.22 ns, the worst).
  Of the 0.50 ns, 0.12 is the clocks (the launch's 0.14 ns behind the capture's in `m1`,
  0.02 ns in `n1`); the data path went from 6.21 to 5.83 ns. The path still carries the
  timing repair's buffers: 33 `rebuffer` cells among 41 buffers (3.53 ns together) of its
  57 pins, 29 of them one run inside the product's module (`u_m_ki_xi`, about 2.0 ns) and
  two inside the sum's. The chain is in the product now; it is not gone. `n2`: no path
  into the first stage's registers among the forty endpoints listed for `clk`, so +0.34 ns
  or better (`m2`: the worst, +0.04 ns).
- **`n2`'s failure is the front's CORDIC** (`cordic.sv` under `cordic_arb`), seven
  endpoints, all from the RTL's `y[2]` in micro-rotation 1 (the netlist packs two stages
  to an index: its `y[1][1]` is `y[2]` bit 1, `y[1][35]` is `y[3]` bit 17, `x[1][25]` is
  `x[3]` bit 7). Both kinds of path begin with the test of `y` (`y_pos`, a zero detect:
  `nor4`, `nand3`, `or4`, `or4`, `nor3`) and then the add or subtract it selects:
  - to `y[3][17]`, −0.30 ns, one endpoint: 35 cells of logic and one `rebuffer`, the last
    cell an `xnor2_1` of 1.26 ns, the flip-flop's setup time 0.45 ns (0.12 ns on most
    paths, 0.13 to 0.31 ns on the other six failing), and the capture's clock 0.26 ns
    before the launch's (2.18 against 2.44). The same last cell is 1.37 ns in `n1` and
    0.99 ns in `m1`; its load was not looked at.
  - to `x[3]`, −0.22 ns the worst of six endpoints: on the worst, six cells of logic and
    **73 `rebuffer` cells of drive 1, 5.13 ns of the path's 6.22**, in two runs of 44 and
    29, on the select and not in a carry; the other five have 14 to 20 cells of logic and
    45 to 47 `rebuffer` cells (3.2 to 3.4 ns).
  - The same block's `y` → `y` was the second path of `m1` (+0.02 ns) and is the sixth of
    `n1` (+0.35 ns). Its adds and negations are expressions in the body.
- **Hold** is met in both, and the repair's second pass reached the margin in both (0.302
  and 0.300 ns with 70 and 64 buffers, no `RSZ-0064`). With the inputs' clock that pass
  has now stopped short in three runs of six (`k1`, `k2`, `m1`) and reached it in three
  (`m2`, `n1`, `n2`); sixteen runs at 0.3 in all, +0.05 to +0.22 ns.
- **Four flip-flops more** (39 882): `a_re1`, `a_im1`, `s_re1`, `s_im1` have 28 each in
  `n1`'s netlist where `m1`'s has 27. The register's top bit repeats the sign (two
  products of 26 bits summed in 28), and the synthesis merged the two while the sum was in
  the body.

**Read together.** One pair of seeds: the first stage's path went from −0.22 to +0.28 ns
in seed 1 and from the worst listed to not listed in seed 2, and the whole's worst slack
from −0.22 and +0.04 ns to +0.27 and −0.30 ns, the failure now in another block. In
seed 1 a quarter of the path's gain is the clocks', and the repair's chain is still on it,
inside the product. As before, two seeds do not order the trees, and the placement is not the same placement:
what the pair shows is where the first stage's path stands in each.

**Not shown.** That the tree closes in every seed (one of two does). The slow corner;
sign-off.

**Next.** The front's CORDIC, the block alone first (`q0`, `q1`, started with this
entry): what stands on `y_pos` and on the `y` register's last cell, and whether having
both results of a micro-rotation ready (two `sum_alone` each for x and y) with the test
only selecting takes the test off the carry's path. ADR 0011's decision 1 does not oblige
it: the 18-bit add or subtract shares its cycle with a zero test and a select, not with a
memory read or a second carry.

**Housekeeping.** `n1`, `n2`: the flow's working directories removed after the kept
copies.

## 2026-12-04 · probe · the whole with the front's CORDIC selecting late: both seeds close setup (+0.15, +0.00 ns) and hold (+0.15, +0.18 ns); the CORDIC's least path +0.45 and +0.49 ns where it was +0.35 and −0.30 ns; 0.15 mm² of cells and a tenth of the estimated power more

**Runs.** `r1_rx_all`, `r2_rx_all`: `src-s4`, main cc4db15's `hw/` (a comment in
`det_a.sv` apart) with this entry's commit's `cordic.sv` (`docs/gates/rx_front.md`, the
third entry of 2026-12-04); seeds 1 and 2, hold margin 0.3, `OUT_CLOCK_LATENCY=2.0`,
`IN_CLOCK_LATENCY=2.0`, rows cut, 8 threads each, 09:01 UTC to 17:03 and 17:11, typical
corner, the flow's own final report in both. The runs to compare are `n1`, `n2` of the
entry before: the same seeds and settings, the sources differing in `cordic.sv` only.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|---|
| `n1_rx_all` (before) | 1 | +0.27 ns | +0.58 | 0 | +0.06 ns | +1.63 | 8.46 mm² | 39 882 | 2152 + 70 | 1.08 W |
| `r1_rx_all` | 1 | **+0.15 ns** | +0.50 | 0 | +0.15 ns | +1.62 | 8.62 mm² | 39 882 | 2387 + 87 | 1.18 W |
| `n2_rx_all` (before) | 2 | −0.30 ns | +0.83 | 7 | +0.19 ns | +1.49 | 8.47 mm² | 39 882 | 2124 + 64 | 1.07 W |
| `r2_rx_all` | 2 | **+0.00 ns** | +0.72 | 0 | +0.18 ns | +1.46 | 8.62 mm² | 39 882 | 1955 + 83 | 1.19 W |

- **The CORDIC in the whole** (the timing analysis run again on the kept results, the
  worst path into any of the 779 flip-flops of its `x`, `y`, `z` and `zero`): `n1` +0.35 ns and
  `n2` −0.30 ns, both from `y` of micro-rotation 1 through the test and the add or
  subtract; `r1` +0.45 ns and `r2` +0.49 ns, both from the block's input register to
  `x[0]` (the normalisation, which this change does not touch), no `rebuffer` cell on
  either. Every path of a micro-rotation is therefore at +0.45 ns or better in `r1` and
  +0.49 ns or better in `r2`; which is the worst of them was not read.
- **The whole's worst path is `rx_decide`'s `res_energy` → `rhs` in both** (+0.15 ns,
  49 pins; +0.0008 ns, 64 pins): seed 2 closes by less than a picosecond. The forty worst
  endpoints listed for `clk`, to +0.37 ns in `r1` and +0.35 ns in `r2`, are in 15 and 14
  groups of paths, and the list ends there: `rx_decide`, `rx_handoff`'s estimator and
  divider, the data path's divider, `rx_track`, `rx_symbol`, the Viterbi decoder,
  `det_a` (from `dc_block` too), `fft64`, `ltf_corr`, the latch's memory read, `rx_data`'s
  `sigma_q` → `exp_q`.
- **Hold** is met in both and the repair's second pass reached its margin in both (0.300
  ns with 87 and 83 buffers, no `RSZ-0064`): with the inputs' clock that pass has stopped
  short in three runs of eight (`k1`, `k2`, `m1`); eighteen runs at 0.3 in all, +0.05 to
  +0.22 ns.
- **The cost in the whole.** Cell area after routing 8.464 → 8.621 mm² (seed 1) and
  8.467 → 8.616 mm² (seed 2), +0.157 and +0.149 mm², 1.9 and 1.8 %; the synthesis's area
  9.479 → 9.821 mm², and with the floorplan at 40 % of that the core is 3.6 % larger
  (23.57 → 24.43 mm² with fill). **Most of it is not the adders.** The block alone
  accounts for 0.084 of the 0.15 mm² routed and 0.074 of the 0.342 mm² synthesised
  (0.110 → 0.183 mm²). In the whole's synthesis report the CORDIC's new modules are
  +0.090 mm², the other kept modules −0.010 mm² (26 `smul_alone` differ), and the
  flattened top's own area +0.27 mm² (6.31 → 6.58 mm²) with 10 297 cells fewer: the rest
  of the netlist was mapped anew with larger cells, as ADR 0011's context says each
  change of RTL does. Which cells and why was not looked at. The flow's power figure (no activity given, so every node at its default rate;
  the CORDIC in use works at detection events and decisions only) 1.08 → 1.18 W and
  1.07 → 1.19 W; in `n1` → `r1` 0.053 W of the 0.096 is the clock network's and 0.041 W
  combinational, the flip-flops' unchanged. Why the clock network's figure rose by a
  fifth with the same flip-flops was not looked at (the larger core and the remapped
  netlist are the differences known).

**Read together.** The first tree of which both seeds of a pair close setup and hold,
the second by nothing. The pair does not show that the change made the whole close: `n1` closed
without it by more than `r1` does, and two seeds do not order two trees. What it shows is
that the path that failed is gone from the CORDIC (its least path now the input's, 0.79 ns
better in seed 2, 0.10 ns in seed 1), and that no block's path took its place below zero in these two
placements.

**Not shown.** That the tree closes in every seed. The slow corner; sign-off. A cheaper
form of the same (one add-or-subtract with the test's result registered a stage ahead)
was not tried.

**Next.** `rx_decide`'s `res_energy` → `rhs`, the worst path of both runs, the block
alone first. The working directories of `r1` and `r2` are removed; the kept copies are
`asic-r1_rx_all-keep`, `asic-r2_rx_all-keep`.

## 2026-12-04 · probe · `cordic_iter` alone, for ADR 0012: 0.031 mm², 61 flip-flops, +1.83 ns between flip-flops; the same unit in the whole's data path +0.45 and +0.41 ns

**Run.** `ci0_cordic_iter`: `src-s5`, whose `cordic_iter.sv` and `rx_front_rom_pkg.sv` are
main b418ad8's (compared by checksum); the recipe of the blocks alone (seed 1, 160 MHz,
20 % external delay a port, 4 threads), typical corner, the flow's own final report.

| Run | Least path between flip-flops | From the input port | To the output port | Hold | Cell area | Flip-flops | Power (estimate) |
|---|---|---|---|---|---|---|---|
| `q0_cordic` (pipelined, before #126) | +2.16 ns | +1.13 | +3.99 | +0.18 ns | 0.115 mm² | 797 | 33 mW |
| `q1_cordic` (pipelined, now) | +3.32 ns | +0.90 | +3.69 | +0.13 ns | 0.199 mm² | 797 | 61 mW |
| `ci0_cordic_iter` | +1.83 ns | +0.79 | +4.00 | +0.29 ns | 0.031 mm² | 61 | 4 mW |

- The unit's least path between flip-flops is from the iteration count `i` to `y` (the
  variable shift, then the add), 23 pins, 4.27 ns; from the input port, the normalisation.
- **The same unit in the receiver whole** (the data path's, `u_data.u_cordic`; the timing
  analysis run again on the kept results of `r1` and `r2`, the worst path into any of its
  61 flip-flops): +0.45 ns and +0.41 ns, both from `rx_track`'s request `req_o`.

**Not shown.** Two units behind the front's arbiter, alone or in the whole (ADR 0012 was
accepted after this run; nothing of it is in the repo yet). More than one seed; the slow corner.

## 2026-12-05 · probe · the whole with `rx_decide`'s product by the constant in a module: both seeds close setup (+0.24, +0.20 ns) and hold (+0.13, +0.11 ns); the path into `rhs` +0.60 and +0.65 ns where it was +0.15 and +0.00 ns

**Runs.** `sa1_rx_all`, `sa2_rx_all`: `src-s5`, which is `src-s4` (main b418ad8's `hw/`,
a comment in `det_a.sv` apart) with this entry's commit's `rx_decide.sv`
(`docs/gates/rx_front.md`, 2026-12-05); seeds 1 and 2, hold margin 0.3,
`OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 2026-12-04 19:22 UTC to
04:52 and 05:45 of the 5th, typical corner, the flow's own final report in both. The
runs to compare are `r1`, `r2` of the third entry of 2026-12-04: the same seeds and
settings, the sources differing in `rx_decide.sv` only. The block alone before and after
(`t0_rx_decide`, `rh1_rx_decide`) is in `rx_front.md`.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|---|
| `r1_rx_all` (before) | 1 | +0.15 ns | +0.50 | 0 | +0.15 ns | +1.62 | 8.62 mm² | 39 882 | 2387 + 87 | 1.18 W |
| `sa1_rx_all` | 1 | **+0.24 ns** | +0.78 | 0 | +0.13 ns | +1.44 | 8.64 mm² | 39 884 | 1984 + 75 | 1.19 W |
| `r2_rx_all` (before) | 2 | +0.00 ns | +0.72 | 0 | +0.18 ns | +1.46 | 8.62 mm² | 39 882 | 1955 + 83 | 1.19 W |
| `sa2_rx_all` | 2 | **+0.20 ns** | +0.54 | 0 | +0.11 ns | +1.46 | 8.52 mm² | 39 884 | 1791 + 50 | 1.12 W |

- **The product in the whole** (the timing analysis run again on the kept results, the
  worst path into any flip-flop of `rhs`): `r1` +0.15 ns and `r2` +0.00 ns, 8.02 and
  8.46 ns of arrival; `sa1` +0.60 ns and `sa2` +0.65 ns, 7.62 and 7.60 ns, all four from
  `res_energy`; less the launching clock's delay 5.88, 6.10 → 5.51, 5.53 ns of data
  path, through 40 cells of logic (`r1`) and 18 with 39 `rebuffer` cells (`r2`) → 25
  and 25. `rhs` is 51 flip-flops where it was 49: the constant's two zero bits are
  not folded behind the kept module's port.
- **The whole's worst paths** are now the Viterbi decoder's `bm_pm` → `path` in `sa1`
  (+0.24 ns; `det_a`'s `p1` → `pp3` +0.28 ns beside it) and `rx_data`'s `idx_q` →
  `rx_channel`'s `ovf` in `sa2` (+0.20 ns; `fft64`'s `nw_r` → `pim` +0.21 ns, `rx_symbol`'s
  `cur_down` → `soft_v` +0.24 ns, `dc_block` → `det_a` +0.25 ns). One `rebuffer` cell on
  the worst path of `sa2`, none on that of `sa1`.
- **Hold** is met in both and the repair's second pass reached its margin in both (0.300
  and 0.302 ns with 75 and 50 buffers, no `RSZ-0064`); the final figures, +0.13 and
  +0.11 ns, are within the +0.05 to +0.22 ns of the runs at 0.3 before.
- **Area.** The synthesis's area 9.821 → 9.457 mm², all of what the CORDIC's change
  had added (9.479 → 9.821 mm²) and 0.022 mm² more gone with a change of one product: the flattened
  netlist mapped anew, as ADR 0011's context says each change of RTL does, and this
  time smaller. After routing 8.621 → 8.644 mm² (seed 1) and 8.616 → 8.524 mm² (seed 2);
  the estimate of power 1.18 → 1.19 W and 1.19 → 1.12 W. Neither direction is the
  product's own cost, which the block alone puts at 0.018 mm².

**Read together.** The second tree of which both seeds close setup and hold, and the
first with both above +0.2 ns. The path that was the worst of both runs is 0.45 and
0.65 ns better and out of the worst listed. Two seeds do not order two trees; what the
pair shows is that nothing took the product's place below +0.2 ns in these two
placements.

**Not shown.** That the tree closes in every seed. The slow corner; sign-off.

**Next.** The front's CORDIC folded (ADR 0012), whose whole runs (`fw1`, `fw2`) are from
the tree without this change. The working directories of `sa1` and `sa2` are removed;
the kept copies are `asic-sa1_rx_all-keep`, `asic-sa2_rx_all-keep`.

## 2026-12-05 · probe · the whole with the front's CORDIC folded (ADR 0012): both seeds close setup (+0.08, +0.05 ns) and hold (+0.10, +0.16 ns); 605 flip-flops, 0.11 to 0.12 mm² of cells and 0.06 to 0.08 W of the estimate less; the arbiter alone 0.206 → 0.070 mm²

**Runs.** The arbiter alone, seed 1: `fa0_cordic_arb` (`src-s4`, main b418ad8's `hw/`,
the pipelined CORDIC) and `fa1_cordic_arb` (`src-s6`, that tree with the folded
`cordic_arb.sv` of `docs/gates/rx_front.md`, the second entry of 2026-12-05). The whole:
`fw1_rx_all`, `fw2_rx_all` from `src-s6`, seeds 1 and 2, hold margin 0.3,
`OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 6 threads each, 2026-12-04
19:57 UTC to 06:19 and 07:21 of the 5th, typical corner, the flow's own final report in
both. The runs to compare are `r1`, `r2` (the third entry of 2026-12-04): the same seeds
and settings, the sources differing in the CORDIC only. `src-s6` is without
`rx_decide`'s product in a module (the entry before); the tree with both is in flight
(`fx1`, `fx2`, `src-s7`).

| Run | Cell area | Flip-flops | Between flip-flops | Hold | Power (estimate) |
|---|---|---|---|---|---|
| `fa0_cordic_arb` (pipelined) | 0.2056 mm² | 885 | +1.68 ns (`in_im` → `u_cordic.y`) | +0.18 ns | 63.6 mW |
| `fa1_cordic_arb` (folded) | 0.0702 mm² | 262 | +1.40 ns (`ar` → `u_a.y`) | +0.33 ns | 11.4 mW |

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|---|
| `r1_rx_all` (before) | 1 | +0.15 ns | +0.50 | 0 | +0.15 ns | +1.62 | 8.62 mm² | 39 882 | 2387 + 87 | 1.18 W |
| `fw1_rx_all` | 1 | **+0.08 ns** | +0.48 | 0 | +0.10 ns | +1.56 | 8.50 mm² | 39 277 | 1998 + 69 | 1.12 W |
| `r2_rx_all` (before) | 2 | +0.00 ns | +0.72 | 0 | +0.18 ns | +1.46 | 8.62 mm² | 39 882 | 1955 + 83 | 1.19 W |
| `fw2_rx_all` | 2 | **+0.05 ns** | +0.37 | 0 | +0.16 ns | +1.55 | 8.51 mm² | 39 277 | 1930 + 77 | 1.11 W |

- **The folded units in the whole** (the timing analysis run again on the kept results,
  the worst path into any of the 124 flip-flops of `u_a` and `u_b`): +0.49 ns in `fw1`
  and +0.55 ns in `fw2`, both from the arbiter's register of b's operand into unit b's
  `y` or `x`, the normalisation; the pipeline's least path was +0.45 and +0.49 ns in
  `r1` and `r2`, the same step. The micro-rotation's own loop, +1.83 ns in the unit
  alone (`ci0_cordic_iter`), is behind it; its slack in the whole was not read.
- **The whole's worst paths**: the Viterbi decoder's `bm_pm` → `path` in `fw1` (+0.08 ns,
  no `rebuffer` cell; the next is +0.28 ns) and `det_a`'s `p2` → `pp3` in `fw2`
  (+0.05 ns, 7 `rebuffer` cells; `rx_symbol`'s `r5_m` → `r6_mag` +0.07 ns, the Viterbi
  decoder +0.11 ns). Neither is of the front's CORDIC or touched by the change.
- **`rx_decide`'s product**, the worst path of `r1` and `r2`, is at +0.49 and +0.50 ns
  here with its RTL as it was: a third and a fourth synthesis and placement of the same
  expression (the netlist is mapped anew with each tree),
  0.34 and 0.50 ns better than the first two. What the module bought in `sa1` and `sa2`
  (+0.60, +0.65 ns) is therefore less than those runs against `r1` and `r2` suggest.
- **Hold** is met in both and the repair's second pass reached its margin in both (0.302
  and 0.301 ns with 69 and 77 buffers, no `RSZ-0064`).
- **What the fold saves in the whole.** 605 flip-flops (623 in the arbiter alone; where
  the 18 are was not looked at). Cells after routing 8.621 → 8.498 mm² (seed 1) and
  8.616 → 8.506 mm² (seed 2), −0.123 and −0.110 mm², where the arbiter alone gives
  −0.135 mm²; the synthesis's area 9.821 → 9.375 mm², −0.446 mm², more than three times
  the block's own, the flattened netlist mapped anew once more (the tree of the entry
  before went 9.821 → 9.457 mm² with one product changed). The estimate of power
  1.18 → 1.12 W and 1.19 → 1.11 W, with no activity given.

**Read together.** The third tree of which both seeds close setup and hold; by less than
the tree before (+0.24, +0.20 ns) and about as `r1`, `r2` did, on paths that are not the
CORDIC's. The fold was not asked for timing and these runs do not show it gains any: they
show that it costs none in two placements, and what it saves.

**Not shown.** That the tree closes in every seed. The slow corner; sign-off. The fold
together with `rx_decide`'s product in a module (`fx1`, `fx2`, in flight).

**Next.** `fx1`, `fx2`. The working directories of `fw1` and `fw2` are removed; the kept
copies are `asic-fw1_rx_all-keep`, `asic-fw2_rx_all-keep`, and those of the blocks alone
`asic-fa0_cordic_arb-keep`, `asic-fa1_cordic_arb-keep`.

## 2026-12-05 · probe · the whole with both changes (the folded CORDIC and `rx_decide`'s product by the constant in a module): both seeds fail setup in a new place, `rx_decide`'s `na`, `nb` → `pr` (−0.13, −0.11 ns), hold met (+0.17, +0.18 ns)

**Runs.** `fx1_rx_all`, `fx2_rx_all` from `src-s7` (main a645609's `hw/rtl` less the
comments and `rx_decide`'s elaboration check that the review of #129 added), seeds 1 and
2, hold margin 0.3, `OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 8 threads
each, 2026-12-05 06:48 UTC to 16:03 and 14:45, typical corner, the flow's own final
report in both. The runs to compare are `fw1`, `fw2` (the entry before: the same seeds
and settings, the sources differing in `rx_decide`'s `rhs` and a comment of
`mul_alone.sv` only) and `sa1`, `sa2`
(differing in the CORDIC only).

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | `rx_age` | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|---|
| `fw1_rx_all` (before) | 1 | +0.08 ns | +0.48 | 0 | +0.10 ns | +1.56 | 8.50 mm² | 39 277 | 1998 + 69 | 1.12 W |
| `fx1_rx_all` | 1 | **−0.13 ns** | +0.60 | 2 | +0.17 ns | +1.54 | 8.95 mm² | 39 279 | 2407 + 107 | 1.38 W |
| `fw2_rx_all` (before) | 2 | +0.05 ns | +0.37 | 0 | +0.16 ns | +1.55 | 8.51 mm² | 39 277 | 1930 + 77 | 1.11 W |
| `fx2_rx_all` | 2 | **−0.11 ns** | +0.81 | 1 | +0.18 ns | +1.52 | 8.53 mm² | 39 279 | 1740 + 104 | 1.12 W |

- **The failing paths** are of one expression, `pr_re <= wn_rr + wn_ii` and
  `pr_im <= wn_ir − wn_ri` in `rx_decide`: the four products of na · conj(nb) are modules
  (`smul_alone`) and the add behind each pair was in the block's body. `fx1`: `nb_im` →
  `pr_im` −0.13 ns (39 pins, 6.11 ns) and → `pr_re` −0.06 ns; `fx2`: `na_re` → `pr_im`
  −0.11 ns (39 pins). The next paths are +0.10 and +0.11 ns, of the same expression, and
  then the Viterbi decoder's `bm_pm` → `path` (+0.15, +0.20 ns).
- **The same expression in the six runs before** (the timing analysis run again on the
  kept results, the worst path into the 50 flip-flops of `pr_re`, `pr_im`): +0.52 and
  +0.42 ns in `r1`, `r2`, +0.38 and +0.44 ns in `sa1`, `sa2`, +0.47 and +0.39 ns in
  `fw1`, `fw2`. Its RTL is the same in all eight; `fx1` and `fx2` have it 0.5 ns worse
  than any of them. ADR 0011, decision 1 leaves such an add in the body "once the
  products are modules" until the probe shows it failing; it is the third to fail so
  (`dc_estimate`'s `pe`, 2026-11-30, in that ADR's amendment; `det_a`'s first stage,
  2026-12-04).
- **What was changed and held**: the units of the folded CORDIC +0.46 and +0.55 ns (the
  worst path into the 124 flip-flops of `u_a`, `u_b`; +0.49 and +0.55 ns in `fw1`,
  `fw2`), `res_energy` → `rhs` +0.44 and +0.39 ns (+0.60, +0.65 in `sa1`, `sa2` with the
  module; +0.49, +0.50 in `fw1`, `fw2` without it). The module has bought `rhs` nothing
  that these four runs can show.
- **Hold** is met and the repair's second pass reached its margin in both (0.301 ns with
  107 and 104 buffers).
- **`fx1`'s area and power**: 8.95 mm² and 1.38 W where the other three runs of the
  folded tree have 8.50 to 8.53 mm² and 1.11 to 1.12 W. The area by stage: the placement
  ends at 8.09 mm² as `fx2`'s (8.08) and the stage of the clock tree and its timing
  repair ends at 8.93 mm² (8.50 in `fx2`, 8.47 in `fw1`): 0.4 mm² more of that stage's
  cells. Which cells was not looked at.

**Read together.** The first tree with both changes fails in both seeds, on an expression
neither change touched and that six earlier runs had at +0.38 ns or better: the flattened
netlist is mapped anew with each tree, and an add left in a block's body behind products
is not safe by having closed before. The fix is the rule's: the two sums as modules
(`docs/gates/rx_front.md`, this date).

**The ports' clock.** `rx_all.sh` gives 2.0 ns to `OUT_CLOCK_LATENCY` and
`IN_CLOCK_LATENCY` by default from this date (the founder; PR #130); an empty value is
the port's ideal edge. These runs and the next were given both by hand.

**Not shown.** The slow corner; sign-off. Why `fx1`'s repair took 0.4 mm².

**Next.** `gx1`, `gx2` from `src-s8` (main 27ffc3d's `hw/rtl` with the two sums in
modules), seeds 1 and 2, started 16:31 UTC. The working directories of `fx1` and `fx2`
are removed (the founder's standing permission of this date for a run's working
directory once its copy is kept); the kept copies are `asic-fx1_rx_all-keep`,
`asic-fx2_rx_all-keep`.

## 2026-12-06 · probe · the whole with `rx_decide`'s sum and difference behind the products as modules: both seeds fail setup in the same place still (−0.02, −0.89 ns), hold met (+0.19, +0.15 ns)

**Runs.** `gx1_rx_all`, `gx2_rx_all` from `src-s8` (the tree of `fx1`, `fx2` with `pr_re`,
`pr_im` registered from two instances of `sum_alone`: main 27ffc3d's `hw/rtl` with the
change of #133, which main has had since fdfd172; a comment of `sum_alone.sv` differs),
seeds 1 and 2, hold margin 0.3, `OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows
cut, 8 threads each, 2026-12-05 16:31 UTC to 2026-12-06 00:14 and 00:54, typical corner,
the flow's own final report in both.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `fx1_rx_all` (before) | 1 | −0.13 ns | +0.60 | 2 | +0.17 ns | 8.95 mm² | 39 279 | 2407 + 107 | 1.38 W |
| `gx1_rx_all` | 1 | **−0.02 ns** | +0.48 | 1 | +0.19 ns | 8.44 mm² | 39 279 | 1867 + 77 | 1.06 W |
| `fx2_rx_all` (before) | 2 | −0.11 ns | +0.81 | 1 | +0.18 ns | 8.53 mm² | 39 279 | 1740 + 104 | 1.12 W |
| `gx2_rx_all` | 2 | **−0.89 ns** | +0.68 | 15 | +0.15 ns | 8.73 mm² | 39 279 | 2401 + 81 | 1.26 W |

- **The failing endpoints are all `pr_re`, `pr_im`**, as before the change. `gx1`:
  `nb_im` → `pr_re` −0.02 ns (29 pins, 6.03 ns), the next path of the run +0.19 ns
  (`na_re` → `pr_im`). `gx2`: `nb_im` → `pr_im` −0.89 ns (39 pins, 6.86 ns; ten endpoints
  of `pr_im`, their slacks −4.65 ns together) and `na_im` → `pr_re` −0.17 ns (five
  endpoints); the next path of the run +0.14 ns, in the data path.
- **`gx2`'s worst path, cell by cell** (the timing analysis run again on the kept
  result): 5.10 ns from the clock pin of the operand's flip-flop to the last cell of the
  product `u_n_ri` (0.44 ns of them the flip-flop and a buffer before the module) and
  1.76 ns in the sum `u_pr_im` behind it, 6.86 ns. In the product two cells take 1.72 ns
  between them (an `xnor2_1` 0.75 ns and an `a221oi_1` 0.97 ns, each before a buffer of
  the placement's). The cycle holds a 12 × 12 signed product and a 25-bit sum one behind
  the other: 6.03, 6.11 and 6.86 ns on the worst path of `gx1`, `fx1` and `gx2`, where
  the clock's period is 6.25 ns.
- **Hold** is met and the repair's second pass reached its margin in both (0.300 and
  0.301 ns with 77 and 81 buffers).
- **Area and power move with the seed, not with the change**: `gx1` 8.44 mm² and 1.06 W,
  `gx2` 8.73 mm² and 1.26 W; `fx1` had the larger figures of its pair and `gx2` has them
  of this one.

**Read together.** The sum as a module (#133) did not close the path: one seed is at the
edge and the other is worse than before by 0.78 ns. What #133's entry in `rx_front.md`
called the same shape as `det_a`'s first stage is the same shape, and there it gained
0.5 ns in one seed; here it gained nothing that two seeds can show. The module rule keeps
a sum from being mapped badly; it does not make a product and a sum fit one cycle. The
fix is `rx_search`'s of 2026-11-30: the products alone in their cycle, registered, and
their sum a term of the running sum a cycle on (`docs/gates/rx_front.md`, this date). No
cycle at a port moves.

**Not shown.** The slow corner; sign-off. Which cells of `gx2`'s product are slow by
their load and which by their size.

**Next.** `hx1`, `hx2` from `src-s9` (this change, less a comment the review added),
seeds 1 and 2, and `rx_decide` alone
(`pq1_rx_decide`), started 2026-12-06 01:12 UTC. The working directories of `gx1` and
`gx2` are removed (the standing permission of 2026-12-05); the kept copies are
`asic-gx1_rx_all-keep`, `asic-gx2_rx_all-keep`.

## 2026-12-06 · probe · the whole with `rx_decide`'s products registered: both seeds fail in the products alone (−0.25, −0.33 ns) on wire, not logic; the four multipliers lie on both sides of the block's two history macros, whose pins are 460 µm apart

**Runs.** `hx1_rx_all`, `hx2_rx_all` from `src-s9` (main 3cd6b6e's `hw/rtl` less a
comment: the products of na · conj(nb) registered, #134), seeds 1 and 2, hold margin
0.3, `OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 8 threads each,
2026-12-06 01:12 UTC to 09:30 and 08:55, typical corner, the flow's own final report in
both. And `rx_decide` alone from the same tree, `pq1_rx_decide` (the set-up of
`rh1_rx_decide`, hold margin 0.2).

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Flip-flops | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `gx1_rx_all` (before) | 1 | −0.02 ns | +0.48 | 1 | +0.19 ns | 8.44 mm² | 39 279 | 1867 + 77 | 1.06 W |
| `hx1_rx_all` | 1 | **−0.25 ns** | +0.28 | 5 | +0.18 ns | 8.71 mm² | 39 325 | 2557 + 1 | 1.32 W |
| `gx2_rx_all` (before) | 2 | −0.89 ns | +0.68 | 15 | +0.15 ns | 8.73 mm² | 39 279 | 2401 + 81 | 1.26 W |
| `hx2_rx_all` | 2 | **−0.33 ns** | +0.77 | 7 | +0.10 ns | 8.42 mm² | 39 325 | 2888 + 13 | 1.14 W |
| `pq1_rx_decide` (alone) | as `rh1` | +0.33 ns | | 0 | +0.19 ns | 1.51 mm², 1.81 with its macros | 5935 | | |

- **Alone the block closes** and the products are not among its eight worst paths (the
  worst `ts_re` → `qs_re`, +0.33 ns; the eighth +0.61 ns).
- **In the whole the failing endpoints are all of one product's register**: `hx1`
  `na_re` → `pq_rr` −0.25 ns (five endpoints), `hx2` `nb_re` → `pq_ir` −0.33 ns (seven);
  the next paths are +0.22 ns (the Viterbi decoder) and +0.07 ns (`nb_re` → `pq_rr`).
  The 46 flip-flops more are the change's.
- **The paths are short in cells and long in wire.** `hx2`'s has 18 pins and 6.17 ns,
  `hx1`'s 25 pins and 6.33 ns (the timing analysis run again on the kept results, with
  loads). In `hx2` three nets take 3.0 ns: the operand's flip-flop, a `dfrbpq_1` with
  0.20 pF on it (0.72 ns); a `nand4_1` with one load and 0.16 pF (1.51 ns); the last
  buffer, a `buf_1` with 0.24 pF to the product's register (0.78 ns with the wire). In
  `hx1` the flip-flop has 0.21 pF (0.71 ns) and two cells of one load each 0.13 and
  0.12 pF (0.83 and 0.80 ns). The two cells that took 1.72 ns of `gx2`'s path (the entry
  before) look the same; that path was not read with its loads.
- **Where the multipliers lie** (the kept final databases read: the ten runs of the
  whole since the tree of `sa1`; `r1`, `r2` and earlier were not read). The block's
  two history macros are on the right edge, back to back 20 µm apart, the lower with its
  pins down and the upper with its pins up (`rx_all_macros.tcl`), so the two words read leave the macros 460 µm apart. A product
  is two register stages behind them (`rq_a`, `rq_b`, then `na`, `nb`; `na` takes port
  a's word or port b's by the pass, `nb` port b's), and the failing paths start at `na`,
  `nb`, not at a macro. The cells of the four `smul_alone`
  instances, by their place beside the pair:

  | Run | Worst slack | below the pair | in the 20 µm between | above | beside or elsewhere |
  |---|---|---|---|---|---|
  | `sa1` | +0.24 ns | 0 | 0 | 5655 | 0 |
  | `sa2` | +0.20 ns | 0 | 0 | 4298 | 1339 |
  | `fw1` | +0.08 ns | 5627 | 0 | 0 | 0 |
  | `fw2` | +0.05 ns | 5583 | 0 | 0 | 0 |
  | `fx1` | −0.13 ns | 5887 | 0 | 0 | 0 |
  | `fx2` | −0.11 ns | 5917 | 0 | 0 | 0 |
  | `gx1` | −0.02 ns | 5609 | 58 | 0 | 63 |
  | `gx2` | −0.89 ns | 3450 | 62 | 1337 | 1013 |
  | `hx1` | −0.25 ns | 2377 | 78 | 3135 | 3 |
  | `hx2` | −0.33 ns | 2746 | 20 | 2751 | 0 |

  In the four runs that close, and in `fx1`, `fx2`, `gx1` that miss by 0.13 ns or less,
  the multipliers are on one side (but for a quarter of them beside the pair in `sa2`,
  and 58 cells in the gap in `gx1`). In `gx2`, `hx1` and `hx2` they are on both. In
  `hx2`, by instance: `u_n_ii` wholly above, the other three each from below the pair to
  above it (the y of `u_n_ir`'s cells 1969 to 2838 µm, the pair 2193 to 2652), and the
  flip-flops of `na`, `nb` and `pq` on both sides as well (y 2150 to 2691, 2071 to 2774,
  2048 to 2891); two cells of its worst path are in the gap and the next is 245 µm
  below. In `fw2` `na` and `nb` are all below (y 1992 to 2120) with the four
  multipliers.
- **Hold** is met. `hx1`'s second pass of the repair stopped at 0.205 ns with one buffer
  and the flow's warning that it could not reach the margin; `hx2`'s reached it (0.300 ns
  with 13).

**Read together.** One cause is shown and a second is a hypothesis. Shown: a product and
a sum behind it in one cycle were 6.11 and 6.03 ns in `fx1` and `gx1`, with the
multipliers on one side of the macros (`fx2`, on one side too, missed by as much as
`fx1`); #134 takes the sum out of that cycle, and alone the block has the products at
+0.6 ns or better. The hypothesis: the larger failures (`gx2`, `hx1`, `hx2`) are the
placement's. With the pair back to back the words that feed `na` and `nb` come from
opposite sides of 460 µm of macro, and where the placer divides those registers and the
multipliers between the two sides the repair leaves cells of the least size on wires of
0.12 to 0.24 pF. What speaks for it is the table and the paths' shape. What it does not
exclude: the split appears in none of six runs before #133, one of two with it and both
with #134, which are two seeds over five trees and not ten placements; #134 may itself
invite the split, since the sum that tied a pair of products to one register is gone,
and seed 1 is worse with it (−0.25 ns) than before it (−0.02 ns). #133's sums as
modules gained 0.11 ns in seed 1 and nothing that two seeds can show; they are gone with
#134. That #134's registers help the whole is not shown by any run of the whole.

**Not shown.** That another placement of the pair closes it; that the split is the
placer's chance and not a consequence of #133 or #134. The lengths and routes of the
long nets (a net from below the pair to above it goes round 685 µm of macro or over it,
so 460 µm may not be the distance that matters). Where `rq_a`, `rq_b` lie in each run,
and the split by instance in the runs other than `hx2`. Why the repair leaves those
cells as they are (the library has one size of `nand4`; the flip-flop and the buffer have
larger ones). The slow corner; sign-off.

**Next.** The pair with its pins facing each other across a channel, the lower macro
with its pins up (MX) and the upper with its pins down (R0): `ja1`, `ja2` with a channel
of 160 µm and `jb1`, `jb2` with 240 µm, seeds 1 and 2, from `src-s9`, started 09:50 UTC
(`rx_all.sh` with `DECIDE_CHANNEL=160` and `=240`, new with this entry; on the server
the same two lines of the placement were changed by hand). It reverses the reason the
pair was put back to back (neither macro in front of the other's pins); with rows cut
20.5 µm beside a macro in x only, the channel's rows are its whole height. It is the
probe's set-up that changes, not the RTL. The working directories of `hx1` and
`hx2` are removed (the standing permission of 2026-12-05); the kept copies are
`asic-hx1_rx_all-keep`, `asic-hx2_rx_all-keep`, `asic-pq1_rx_decide-keep`.

## 2026-12-06 · probe · `rx_decide`'s two history macros with their pins facing across a channel: with 240 µm nine tenths of the multipliers are in the channel in both seeds and the products close (−0.03, +0.07 ns in the whole); with 160 µm one seed closes (+0.25 ns) and one fails (−0.33 ns); the flow's last setup repair aims at zero of an estimate, and the final report differs from it by 0.3 ns down and 0.6 ns up

**Runs.** `ja1_rx_all`, `ja2_rx_all` (channel 160 µm) and `jb1_rx_all`, `jb2_rx_all`
(240 µm) from `src-s9` (the tree of `hx1`, `hx2`), seeds 1 and 2, hold margin 0.3,
`OUT_CLOCK_LATENCY=2.0`, `IN_CLOCK_LATENCY=2.0`, rows cut, 8 threads each, 2026-12-06
09:50 UTC to 19:42, 20:23, 20:11 and 20:51, typical corner, the flow's own final report
in all four. The placement of the pair is the only change from `hx1`, `hx2`: on the
server the two lines of `rx_all_macros.tcl` changed by hand, as `rx_all.sh` with
`DECIDE_CHANNEL` writes them (the kept `macros.tcl` of each run has them).

| Run | Channel | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `hx1_rx_all` (before) | back to back | 1 | −0.25 ns | +0.28 | 5 | +0.18 ns | 8.71 mm² | 2557 + 1 | 1.32 W |
| `ja1_rx_all` | 160 µm | 1 | **+0.25 ns** | +0.43 | 0 | +0.17 ns | 8.53 mm² | 2603 + 94 | 1.21 W |
| `jb1_rx_all` | 240 µm | 1 | **−0.03 ns** | +0.75 | 1 | +0.22 ns | 8.53 mm² | 2248 + 89 | 1.22 W |
| `hx2_rx_all` (before) | back to back | 2 | −0.33 ns | +0.77 | 7 | +0.10 ns | 8.42 mm² | 2888 + 13 | 1.14 W |
| `ja2_rx_all` | 160 µm | 2 | **−0.33 ns** | +0.42 | 7 | +0.09 ns | 8.72 mm² | 2170 + 1 | 1.31 W |
| `jb2_rx_all` | 240 µm | 2 | **+0.07 ns** | +0.71 | 0 | +0.17 ns | 8.56 mm² | 2759 + 3 | 1.18 W |

39 325 flip-flops and 12 macros in all four. Hold is met in all; the second pass of the
repair stopped short of the margin in `ja2` (0.103 ns) and `jb2` (0.191 ns) with the
flow's warning.

- **Where the multipliers lie** (the cells of the four `smul_alone` instances, the kept
  final databases read as in the entry before):

  | Run | Worst slack | below the pair | in the channel | above | beside or elsewhere |
  |---|---|---|---|---|---|
  | `ja1` | +0.25 ns | 0 | 3633 | 1388 | 539 |
  | `ja2` | −0.33 ns | 1494 | 3235 | 0 | 816 |
  | `jb1` | −0.03 ns | 0 | 4940 | 0 | 602 |
  | `jb2` | +0.07 ns | 0 | 4847 | 0 | 675 |

  With 240 µm 88 and 89 % of the multipliers' cells are in the channel in the two
  seeds and none is above or below the pair. With 160 µm 65 and 58 % are in the channel
  and about a quarter is above the pair in one seed and below it in the other. The channel holds 11 500 to 11 800 cells at 160 µm
  and 17 600 to 17 800 at 240 µm.
- **The products.** No path into `pq_*` fails with 240 µm, and none is among the twelve
  worst paths of `jb1`, `jb2` or `ja1`. In `ja2` two endpoints of `pq_ir` fail, by
  0.13 and 0.03 ns (`na_im` → `pq_ir`, 21 pins, 6.02 ns; the operand's flip-flop, a `dfrbpq_1`,
  with 0.14 pF, an `o21ai_1` with 0.16 pF taking 1.12 ns, a `buf_1` with 0.19 pF).
- **What fails instead.** `ja2`: five endpoints of `rx_handoff`, the worst `tkn` →
  `hold` −0.33 ns (34 pins, 6.31 ns, one `o21ai_1` with 0.12 pF taking 0.97 ns, the
  capturing clock 0.15 ns before the launching one), `acq_fft_q` → `end_stamp` −0.20 ns.
  `jb1`: `p_fine` → `res_fine_re` −0.03 ns, through the running sum's `sum_alone` (18
  pins, 6.06 ns; the flag's flip-flop with 0.21 pF, a `buf_1` with 0.19 pF, a `nand3_1`
  with 0.13 pF and a `nor2b_1` with 0.15 pF, 0.7 to 1.0 ns each); `p_fine` →
  `res_coarse_re` beside it is +0.01 ns. In `jb2` those two are +0.23 and +0.25 ns, and
  its worst path is `det_a`'s `p1` → `pp3`, +0.07 ns.
- **The repair's last look.** The flow repairs setup for the last time after global
  routing, against that step's estimate of the wires, with a margin of zero
  (`repair_timing -setup_margin 0`; the logs). It ended with the estimate's worst slack
  at 0.00 ns in `hx1`, −0.03 in `ja2`, −0.11 in `hx2`, −0.14 in `jb2`, −0.18 in `jb1`
  and −0.35 in `ja1`. The endpoint it could not bring up was one of `det_a`'s (`pp3`,
  `s_im1`) in four of the five that ended below zero and `rx_handoff`'s `p3_re` in
  `ja2`, and none of those fails in the final report (`ja1`'s `s_im1`: −0.35 ns in the
  estimate, +0.25 ns final). `ja2`'s `hold` was the estimate's worst endpoint before
  the repair (−1.35 ns) and `jb1`'s `res_fine_re` was worked on as well (−0.28 ns
  midway): the repair left them no worse than its last worst slack, −0.03 and −0.18 ns
  of the estimate, and they are −0.33 and −0.03 ns after detailed routing.

**Read together.** The hypothesis of the entry before is not contradicted, and four
runs do not show it: with the pins facing across 240 µm the multipliers are together in
both seeds and the products close; with 160 µm a quarter of them is outside the pair in
both seeds, and the products close in one (`ja1`, the best run of the four, so a split
is not by itself a failure) and fail in the other as they did in `hx2`, with a path of
the same shape. The whole does not close with either width: −0.03 and +0.07 ns with
240 µm, and a margin under 0.2 ns has not held from seed to seed (here +0.25 and
−0.33 ns at one width). Beside `ja2`'s products, what fails is `rx_handoff` in `ja2`
and `rx_decide`'s running sum in `jb1`, each with
one to four cells of the least size on wires of 0.12 to 0.21 pF. The repair's last look
is at an estimate: `ja2`'s `hold` was no worse than −0.03 ns in it and is −0.33 ns in
the final report, and `ja1`'s `s_im1` was −0.35 ns in it and is +0.25 ns. A repair that
aims at zero of that estimate leaves the result to the difference; that this is why
these endpoints fail is a hypothesis, for the slack of each failing endpoint in the
estimate after the repair was not read (`end_stamp` and `patient` are not named in the
repair's log at all).

**Not shown.** That 240 µm is better than 160 µm beyond these two seeds (`ja1` is the
best of the four). That the split of the multipliers is what fails the products. That #134's
registers help: no run of the whole has the channel without them. That a setup margin in the repair closes the whole, or what it costs in
area, hold buffers and time. The default of `rx_all_macros.tcl` is unchanged until the
runs below are read. The slow corner; sign-off.

**Next.** `kb1_rx_all`, `kb2_rx_all`: as `jb1`, `jb2` (240 µm, `src-s9`, seeds 1 and 2)
with `SETUP_SLACK_MARGIN = 0.3` in the config, which the flow gives to the repair after
the clock tree and after global routing; 16 threads each, started 21:22 UTC. The
placement before the clock tree should be that of `jb1`, `jb2`, so the pair of runs
differs by the margin alone. Two runs and not four for the disk: the four working
directories of `ja`, `jb` (13 GB each) took the server's volume to 4.4 GB free. They
are emptied of the flow's working tree (the standing permission of 2026-12-05); the kept copies are
`asic-{ja1,ja2,jb1,jb2}_rx_all-keep`, each with the database after the clock tree as
well as the final one.

## 2026-12-07 · probe · the whole with a setup margin of 0.3 ns asked of the flow's repair, the history macros across 240 µm: both seeds close setup (+0.25, +0.10 ns) and hold (+0.18, +0.20 ns), from the placements that ended at −0.03 and +0.07 ns without the margin

**Runs.** `kb1_rx_all`, `kb2_rx_all`: the set-up of `jb1`, `jb2` (the entry before:
`src-s9`, seeds 1 and 2, the channel of 240 µm, hold margin 0.3, both clock latencies
2.0, rows cut) with `export SETUP_SLACK_MARGIN = 0.3` added to the config and 16
threads each where `jb1`, `jb2` had 8, 2026-12-06 21:22 UTC to 2026-12-07 04:21 and 04:02, typical corner, the flow's
own final report in both. The flow gives the margin to three repairs: one at the floorplan, before any
placement, one after the clock tree and one after global routing (`repair_timing
-setup_margin 0.3` in the three logs). The first did the same in all four runs (two
cells resized, one pin swap), and the placement before the clock tree is that of
`jb1`, `jb2`: the same count and area of instances and the same worst slack after
detailed placement in each pair (540 354 and 541 558 instances). In the final
databases the count of multiplier cells in the channel is the same too (4940 and
4847).

| Run | Setup margin | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `jb1_rx_all` (before) | 0 | 1 | −0.03 ns | +0.75 | 1 | +0.22 ns | 8.53 mm² | 2248 + 89 | 1.22 W |
| `kb1_rx_all` | 0.3 ns | 1 | **+0.25 ns** | +0.89 | 0 | +0.18 ns | 8.56 mm² | 2248 + 89 | 1.24 W |
| `jb2_rx_all` (before) | 0 | 2 | +0.07 ns | +0.71 | 0 | +0.17 ns | 8.56 mm² | 2759 + 3 | 1.18 W |
| `kb2_rx_all` | 0.3 ns | 2 | **+0.10 ns** | +0.73 | 0 | +0.20 ns | 8.58 mm² | 2743 + 3 | 1.19 W |

39 325 flip-flops and 12 macros in both. `kb2`'s second pass of the hold repair stopped
at 0.191 ns with the flow's warning, as `jb2`'s did.

- **The repair after global routing** found 2286 and 1508 endpoints under the margin
  where it had found 718 and 520 under zero, and made 2586 and 2983 buffers and 1421
  and 1824 larger cells where it had made 1003 and 1462 and 386 and 743. It ended with
  the estimate's worst slack at −0.02 ns and 381 endpoints under the margin in `kb1`,
  −0.16 ns and 590 in `kb2` (`jb1` −0.18, `jb2` −0.14 ns): the flow's note that it could
  not repair all is in all four logs. The two repairs together took 26 min more in
  `kb1` and 13 min more in `kb2` (48 and 54 min in all), with twice the threads, so the
  margin's cost in time is at least that; the cells are 0.02 mm² more.
- **`kb1`**: the worst path is `rx_handoff`'s `acq_fft_q` → `end_stamp`, +0.25 ns
  (+0.08 in `jb1`); `p_fine` → `res_fine_re`, which failed in `jb1` by 0.03 ns, is
  +0.34 ns.
- **`kb2`**: the worst paths are `det_a`'s `p1` → `pp3` +0.10 ns and `p2` → `pp3`
  +0.12 ns, the endpoint the repair could not bring up in the estimate in `jb2` and
  `kb2` both (+0.07 ns in `jb2`); the next is `p_fine` → `res_fine_re` +0.20 ns. The
  margin moved the paths the repair can move and left this one.

**Read together.** With the placement held, asking the repair for 0.3 ns in its
estimate took seed 1 from −0.03 to +0.25 ns and seed 2 from +0.07 to +0.10 ns. Both
seeds of one set-up close with the folded CORDIC (ADR 0012), `rx_decide`'s product by
the constant in a module (#128) and its products registered (#134), which no pair of
seeds did before (`ja1` and `jb2` did singly). It supports the reading of the entry before, that the repair aimed at zero of
an estimate left the result to the estimate's error; it does not show it for the
endpoints that failed in `ja2`, which was not run again. `kb2`'s +0.10 ns is under the
0.2 ns that has not held from seed to seed, and its limit is a path the repair did not
move in that seed (in seed 1 the estimate's last worst endpoint was `pp3` without the
margin and another with it): `det_a`'s third stage (`p1`, `p2` → `pp3`) is the next thing to look at in RTL,
alone first.

**Not shown.** More than two seeds. Any other margin than 0.3 (a larger one costs
repair time and area, and `kb2` gained 0.03 ns from this one). The margin with the
pair back to back or across 160 µm. That `rx_all.sh` as committed reproduces `kb1`,
`kb2`: the runs were started from the kept set-up of `jb1`, `jb2` with the line added,
not by the script. The slow corner; sign-off.

**The script.** `rx_all.sh` now takes `SETUP_SLACK_MARGIN` (0.3 unless given, empty for
the flow's zero) and `DECIDE_CHANNEL` is 240 unless given (empty for back to back):
the channel and the margin of `kb1`, `kb2` are the default of the next runs of the
whole (the threads are not: `PROBE_CORES` is 8 unless given).
`rx_all_macros.tcl` is unchanged. The working trees of `kb1`, `kb2` are removed from
the server (the standing permission of 2026-12-05); the kept copies are
`asic-kb1_rx_all-keep`, `asic-kb2_rx_all-keep`.

## 2026-12-07 · probe · `det_a` alone with P1·P2 as two products: +0.42 and +0.52 ns in two seeds where it was +0.30 and +0.35 ns, the product's paths +0.45 and +0.55 ns; as four products the sum of stage 4 is the worst path (+0.23, +0.43 ns)

**Why.** `p1`, `p2` → `pp3` was `kb2`'s worst path (+0.10 ns, the entry before) and
`jb2`'s (+0.07 ns): P1·P2, 31 by 31 bits in one cycle, the widest product of a cycle in
the front. `kb2`'s path has 54 pins and 6.05 ns, 17 of them `rebuffer` cells of drive 1
in series (1.2 ns), the pattern of the entries of 2026-11-30 and 12-01 inside a kept
module.

**Runs.** `det_a` alone, the set-up of `p1_det_a` (`front_blocks.sh`: no margins, the
flow's defaults), seeds 1 and 2, 2 threads each, 2026-12-07, started between 20:30 and 20:55 UTC and under an hour each,
typical corner, beside three runs of the whole. `q0`, `q0b`: `src-s10` (main f97e4a9's
`hw/rtl`). `q1`, `q1b`: `src-v1`, P1·P2 as P1 by each half of P2 (the change of
`rx_front.md`, this date, before its comments were finished). `q2`, `q2b`: `src-v2`, a
variant not committed, P1·P2 as four products of the halves (hi·hi and lo·lo one word,
two cross terms), 22 operands in stage 4.

| Run | Variant | Seed | Worst slack | its path | P1·P2's paths | Stage 4's sum | Flip-flops | Cells (the flow's `stdcell` area) | Hold |
|---|---|---|---|---|---|---|---|---|---|
| `q0_det_a` | whole product | 1 | +0.30 ns | `p2` → `pp3` | +0.30 | +0.45 | 2285 | 0.793 mm² | +0.19 ns |
| `q0b_det_a` | whole product | 2 | +0.35 ns | `p1` → `pp3` | +0.35 | +0.47 | 2285 | 0.795 mm² | +0.20 ns |
| `q1_det_a` | two products | 1 | **+0.42 ns** | `sqd_im3` → `count` | +0.45 | +0.42 | 2316 | 0.824 mm² | +0.21 ns |
| `q1b_det_a` | two products | 2 | **+0.52 ns** | `h_re` → `so1` | +0.55 | +0.54 | 2316 | 0.821 mm² | +0.24 ns |
| `q2_det_a` | four products | 1 | +0.23 ns | `sqd_im3` → `count` | +0.69 or better | +0.23 | 2347 | 0.858 mm² | +0.19 ns |
| `q2b_det_a` | four products | 2 | +0.43 ns | `sqd_im3` → `event_o` | +0.74 | +0.43 | 2347 | 0.858 mm² | +0.19 ns |

- With two products the product's paths gain 0.15 and 0.20 ns and stage 4's sum, with
  sixteen operands for ten, is where it was (+0.42, +0.54 against +0.45, +0.47). The
  block's worst path is no longer the product in either seed.
- With four products the products are at the end of the nine worst paths or out of them (+0.69 ns or better)
  and the sum of 22 operands is the worst, 0.22 and 0.04 ns under the sum beside the whole
  product (the block 0.07 ns worse in seed 1 and 0.08 ns better in seed 2). Not taken.
- The cost of two products: 31 flip-flops and 0.03 mm² by the flow's count.

**Not shown.** The whole with the change (to be run when `mb1`, `mb3`, `mb4` end): alone
the margin is under the 0.5 ns that `tools/syn/README.md` asks of a block alone in one
seed of two, and the same path has been 0.2 to 1.2 ns slower in the whole. Whether the
`rebuffer` chain appears in the two narrower products. More seeds.

## 2026-12-08 · probe · the whole from main with `det_a`'s two products, four seeds: all four fail with the history macros across the channel (−0.54, −0.35, −0.03, −0.14 ns), in the two read on nets with pins on both sides of a history macro, routed round it; with every macro on an edge of the core two seeds close and two fail on `dc_block` → `det_a`, 5 mm apart (+0.10, −0.19, +0.11, −0.14 ns); with the three history macros together on one edge all four close (+0.27, +0.34, +0.29, +0.31 ns; hold +0.20 to +0.23 ns); `rx_all.sh`: that placement is the default

**Runs.** `nb1_rx_all` to `nb4_rx_all`: `src-s11` (`hw/rtl` of main cd11e7a, #138), seeds
1 to 4, started by `rx_all.sh` as committed in #137 with nothing given but
`PROBE_CORES=8` (the channel of 240 µm, setup margin 0.3, hold margin 0.3, both clock
latencies 2.0, rows cut), 2026-12-07 23:08 UTC to 2026-12-08 08:40, 09:36, 08:55 and
09:03. They are the first runs of the whole with #138 and the first started by the
script with its defaults: `config.mk`, `macros.tcl` and `constraint.sdc` of `nb1` are
those of `kb1` byte for byte. `eb1_rx_all` to `eb4_rx_all`: the same tree, seeds and
settings with `MACROS_TCL=rx_all_macros_edge.tcl` (below), 2026-12-08 10:13 UTC to
19:43, 20:19, 19:33 and 20:54. `ec1_rx_all` to `ec4_rx_all`: the same again with
`MACROS_TCL=rx_all_macros_edge2.tcl`, 2026-12-08 21:41 UTC to 2026-12-09 07:59, 08:24,
07:21 and 07:53. `ed1_rx_all`: seed 1 with `MACROS_TCL=rx_all_macros_edge3.tcl`,
2026-12-08 22:57 UTC to 2026-12-09 09:38, beside the four `ec`. Typical corner, the
flow's own final report in all thirteen; 39 356 flip-flops and 12 macros.

| Run | Macros | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|---|
| `nb1_rx_all` | channel 240 µm | 1 | −0.54 ns | +0.22 | 5 | +0.26 ns | 8.45 mm² | 1697 + 63 | 1.03 W |
| `nb2_rx_all` | channel 240 µm | 2 | −0.35 ns | +0.61 | 6 | +0.14 ns | 8.56 mm² | 1896 + 52 | 1.08 W |
| `nb3_rx_all` | channel 240 µm | 3 | −0.03 ns | +0.59 | 1 | +0.09 ns | 8.47 mm² | 1628 + 48 | 1.03 W |
| `nb4_rx_all` | channel 240 µm | 4 | +0.26 ns | **−0.14** | 1 | +0.24 ns | 8.76 mm² | 2613 + 69 | 1.21 W |
| `eb1_rx_all` | on the edges | 1 | **+0.10 ns** | +0.60 | 0 | +0.22 ns | 8.75 mm² | 2352 + 25 | 1.22 W |
| `eb2_rx_all` | on the edges | 2 | −0.19 ns | +0.41 | 11 | +0.23 ns | 8.76 mm² | 2430 + 41 | 1.23 W |
| `eb3_rx_all` | on the edges | 3 | **+0.11 ns** | +0.47 | 0 | +0.18 ns | 8.46 mm² | 1752 + 24 | 1.05 W |
| `eb4_rx_all` | on the edges | 4 | −0.14 ns | +0.76 | 7 | +0.22 ns | 8.98 mm² | 2273 + 39 | 1.36 W |
| `ec1_rx_all` | on the edges, histories together | 1 | **+0.27 ns** | +0.76 | 0 | +0.22 ns | 8.53 mm² | 2149 + 49 | 1.04 W |
| `ec2_rx_all` | on the edges, histories together | 2 | **+0.34 ns** | +0.75 | 0 | +0.21 ns | 8.44 mm² | 1769 + 22 | 1.00 W |
| `ec3_rx_all` | on the edges, histories together | 3 | **+0.29 ns** | +0.74 | 0 | +0.23 ns | 8.42 mm² | 1564 + 70 | 0.98 W |
| `ec4_rx_all` | on the edges, histories together | 4 | **+0.31 ns** | +0.53 | 0 | +0.20 ns | 8.42 mm² | 1679 + 2 | 0.97 W |
| `ed1_rx_all` | the same, no cells behind a macro | 1 | **+0.34 ns** | +0.90 | 0 | +0.19 ns | 8.54 mm² | 1834 + 91 | 1.05 W |

The repair after global routing (`5_1_grt.log` of each keep copy): the setup pass ended
with the flow's warning that it could not repair every violation in all thirteen, at a
worst slack in its table of −0.07, −0.12, −0.02 and −0.10 ns in `nb1` to `nb4`, +0.01,
−0.15, −0.27 and −0.19 ns in `eb1` to `eb4`, +0.01, −0.07, −0.03 and +0.02 ns in `ec1`
to `ec4` and −0.08 ns in `ed1`. The final report is below that estimate in the four `nb` (by
0.47, 0.23, 0.01 and 0.04 ns) and in `eb2` (0.04 ns), and above it in the eight
others (by 0.05 to 0.42 ns). The hold pass reached its margin in twelve (0.300 to 0.302 ns, no
warning) and ended at 0.240 ns with the flow's warning in `ec4`.

- **`nb1`, `nb2`, `nb3`** fail in `rx_decide`'s product: `nb_re` → `pq_ir`, four,
  five and one endpoints (`nb1` also `dc_block`'s `out_re` → `det_a`'s `a_im1` by
  0.01 ns, `nb2` `dc_block`'s `n` → `m_im` by 0.05 ns). The worst path of `nb1` has 21
  pins and 6.52 ns; three cells of drive 1 or 2 on it carry 0.15, 0.18 and 0.20 pF and take 1.10,
  0.56 and 0.82 ns. Each of those nets has its driver on one side of the lower history
  macro and its loads on the other (y 2328 and 2086 to 2090, the macro at 2100 to 2319,
  x 4311 to 4407 with the macro from 4139): 242, 271 and 259 µm between the pins after
  placement and after the clock tree, 242, 263 and 286 µm after global routing. In the
  final DEF they are 628, 817 and 823 µm of wire. `nb2`'s worst path has four nets of
  0.15 pF and two of 0.17 pF; where their pins lie was not read, and no path of `nb3`
  was read.
- **`nb4`** fails from an input: `in_im` → `dc_block`'s `m_im`, 0.14 ns, one endpoint.
  One cell of drive 1 on it (`u_m_im`'s `_269_`) takes 0.93 ns; its net has its pins
  below and above `rx_handoff`'s history macro on the left edge, 247 µm apart, and is
  525 µm of wire in the final DEF. The worst path between flip-flops, `dc_block`'s
  `n` → `m_im` at +0.26 ns, passes the same cell (0.13 pF, 0.99 ns there) and one more
  of drive 1 across the same macro (0.15 pF, 1.07 ns; 331 µm between the pins, 680 µm
  of wire).
- **Where the multipliers lie** in `nb1` to `nb4` (as in the entry of 2026-12-06): 3679
  to 3936 cells in the channel (66 to 71 %), 598 to 1069 below the pair, none above,
  801 to 1046 beside. In `jb1`, `jb2` (and `kb1`, `kb2`) none was below and 88 and 89 %
  were in the channel, which then held 17 600 to 17 800 cells; here it holds 17 275 to
  17 441.
- **Nets with pins on both sides of a macro** (a signal net of 2 to 20 pins, none of
  them a macro's, whose pins lie below and above a macro within its width less 30 µm
  a side, or left and right of it within its height; final databases): 277, 265, 281
  and 307 in `nb1` to `nb4`, 267 in `jb1`, 269 and 251 in `kb1`, `kb2`. All but one of
  them are at the three history macros (220 µm high); the nine lower macros of
  `rx_data` have one in one run. `kb1` and `kb2`, which closed, have as many as the
  runs that fail, 73 and 112 of them driven from `rx_decide`.
- **`rx_all_macros_edge.tcl`**: every macro on the top or the bottom edge of the core,
  40 µm from it, pins towards the core: `rx_handoff`'s history at the left of
  `rx_data`'s bottom row, `rx_decide`'s two at the right of its top row. After
  placement 18 to 21 nets have pins on both sides of a macro and 23 to 28 in the final
  databases, all at `rx_handoff`'s history and all driven by buffers of the top level
  (`buf_8`, `buf_16` in the rows left behind the macro, the twelve read). The grid's
  warnings at the floorplan are the 36 of `nb1`.
- **`eb1` to `eb4`**: no path into `pq_*` is among the twelve worst of any. The
  worst path of `eb1`, `eb2` and `eb4` and the second of `eb3` is `dc_block`'s `out_re`
  → `det_a`'s `a_re1` or `a_im1`: +0.10, −0.19, +0.13 and −0.14 ns (11 and 7 endpoints
  fail). `eb2`'s has 52 pins and 6.32 ns: seven `buf_16` and two `buf_8` from the
  flip-flop to the product (1.42 ns; the flip-flop's first buffer is at x 1335, y 774
  and the product at 3350, 3900, the buffers 259 to 1163 µm apart), then the product
  `k_im · x_re` with **20 `rebuffer` cells in series** (1.46 ns), then the sum. The
  positions and that chain were read in `eb2` alone. `eb3`'s worst is the tracker's `back` → `y0`, +0.11 ns.
- **`rx_all_macros_edge2.tcl`**: as the file before, with the three history macros
  together: `rx_decide`'s two, `rx_handoff`'s and `rx_symbol`'s two slots on the top
  edge, `rx_chan`'s three and the deinterleaver's four on the bottom. The grid's
  warnings are the same 36.
- **`ec1` to `ec4`**: no endpoint fails. The worst path is the Viterbi decoder's in
  all four (`bm_pp` or `bm_pm` → `path` or `metric`, +0.27 to +0.34 ns), and every
  path listed is at +0.27 ns or more. `dc_block`'s `out_re` → `det_a`'s `a_re1` is
  +0.37 ns in `ec1` (38 pins, 5.68 ns: three `buf_16`, one `buf_8` and three smaller
  buffers to the product, 1.14 ns, and no `rebuffer` cell) and +0.41 ns in `ec2`; it is
  not among the paths listed of `ec3`, `ec4`. No path into `pq_*` is listed in any.
  Nets with pins on both sides of a macro, final databases: 68, 68, 72 and 69, of them
  20 to 24 at `rx_handoff`'s history (all but one from buffers of the top level) and 39 to 45 at the
  two macros of the deinterleaver's first bank on the bottom edge (75 µm high), 15 to 29 of those driven from `rx_data`'s
  logic (`u_oct`, `u_sig`).
- **`rx_all_macros_edge3.tcl`, `ed1`**: the placement of `edge2` with a placement
  blockage from the back of every macro to the core's edge, 20.5 µm wider than the
  macro on either side, so that the rows left behind a macro take no cell. One seed.
  Nets with pins on both sides of a macro: 12 after placement and 12 in the final
  database, where `ec1` has 68. The twelve are nets of two pins from buffers of the
  top level, all in the row at y 136.08 µm, the first in front of the deinterleaver's
  macros (their pin side is at 133.77 µm), running left to right past the second
  macro: the count's 5 µm of tolerance takes them, and no net has a pin behind a
  macro. No endpoint fails: +0.34 ns (the Viterbi decoder's `metric` → `ma`),
  `rx_handoff`'s `y2_re` → `p3_re` +0.45 ns, `dc_block`'s `out_re` → `det_a`'s `a_im1`
  +0.55 ns. Hold +0.19 ns, where the four `ec` have +0.20 to +0.23 ns.

**Read together.** The channel did not hold what it held in `jb` and `kb`: with a
netlist that differs in `det_a` alone, 11 to 19 % of the multipliers' cells lay below the
lower macro in all four seeds and the products failed in three. In the two runs whose
failing paths were placed (`nb1`, `nb4`) the slow cells drive single nets across a
history macro, and the detailed router made the five read two to three times as long
as the distance between their pins; `nb1` and `nb2` ended 0.47 and 0.23 ns below
the repair's last estimate, where no other run here is more than 0.04 ns below it.
Such nets were there in the runs that
closed too (`kb1`, `kb2`), so their count decides nothing. With the macros on the
edges 23 to 28 and 68 to 72 are left, none of them on a path listed, and no path at a
history macro fails in those eight runs; what was left in `eb` is one path of logic
and distance, which in `eb2` runs from `dc_block` near the bottom left to `det_a` near
the top right, with `rx_handoff`'s history and `rx_decide`'s at opposite corners.
With the three histories side by side that path is at +0.37 and +0.41 ns in the two
runs where it is listed, and four seeds of one set-up close, each above the 0.2 ns
that has not held from seed to seed: no set-up of the whole closed in more than two
seeds before. With the blockage no net has a pin behind a macro, and its one seed
closed 0.07 ns above `ec1`: one seed does not rank it against `edge2`, whose four
are the evidence, and `edge2` stays the default.

**The script.** `rx_all.sh` takes `MACROS_TCL`, the placement file beside it, and its
default is now `rx_all_macros_edge2.tcl`; `DECIDE_CHANNEL` is applied with
`MACROS_TCL=rx_all_macros.tcl` alone, which repeats `nb1` to `nb4`, and a
`DECIDE_CHANNEL` given with another placement stops the script. The `eb`, `ec` and
`ed` runs were started by the script before that change of default, with `MACROS_TCL`
given: the `macros.tcl` in each of the nine keep copies is byte for byte the placement
file of this commit that the run was given, and the script with its new default has
started no run yet. Kept on the server: `asic-<run>_rx_all-keep` of all thirteen (reports, logs, final
database, SPEF, netlist, set-up); their working directories are removed.

**Not shown.** Why the router goes round (the layers the macros block were not read). That every net across a macro is routed
so: five were read. The repair's estimate of those five nets. The edge
placement with a tree other than this one, or with more than four seeds. Where the
slow nets of `nb2` and `nb3` lie; the `dc_block` → `det_a` path's placement in `eb1`,
`eb3`, `eb4`. What the
nets behind the deinterleaver's macro cost; `edge3` in more than one seed. A run
started by the script with its new default. The slow corner; sign-off.

## 2026-12-14 · probe · the whole from the script's default, four more seeds: all close (+0.39, +0.27, +0.25, +0.40 ns; hold +0.17 to +0.27 ns), eight seeds of eight with that placement; re-timed at the slow corner (1.08 V, 125 °C) the nine runs with the three history macros together (eight of `edge2`, `ed1` of `edge3`) fail setup by 3.12 to 3.58 ns, hold met

**Runs.** `fd5_rx_all` to `fd8_rx_all`: `src-s11` (`hw/rtl` of main cd11e7a; main has
changed no RTL since, to 52833c4), seeds 5 to 8, started by `rx_all.sh` as merged in #139
with nothing given but `PROBE_CORES=8`, 2026-12-12 16:07 UTC to 2026-12-13 02:59, 01:16,
01:57 and 02:51. They are the first runs started by the script with
`rx_all_macros_edge2.tcl` as its default: their `config.mk` and `constraint.sdc` are
`ec1`'s but for `GPL_RANDOM_SEED`, and their `macros.tcl` is the placement file of main
byte for byte (it differs from `ec1`'s in two comment lines, which #139's review
rewrote). Typical corner, the flow's own final report; 39 356 flip-flops and 12 macros.

| Run | Seed | Worst slack between flip-flops | From an input | Failing endpoints | Hold | Cell area | Hold buffers | Power (estimate) |
|---|---|---|---|---|---|---|---|---|
| `fd5_rx_all` | 5 | **+0.39 ns** | +0.74 | 0 | +0.22 ns | 8.45 mm² | 1688 + 43 | 0.99 W |
| `fd6_rx_all` | 6 | **+0.27 ns** | +0.69 | 0 | +0.27 ns | 8.43 mm² | 1621 + 8 | 0.99 W |
| `fd7_rx_all` | 7 | **+0.25 ns** | +0.61 | 0 | +0.17 ns | 8.42 mm² | 1804 + 0 | 0.99 W |
| `fd8_rx_all` | 8 | **+0.40 ns** | +0.84 | 0 | +0.18 ns | 8.44 mm² | 1624 + 73 | 1.00 W |

- The repair after global routing (`5_1_grt.log`): the setup pass ended with the flow's
  warning (RSZ-0062) in all four, at +0.03, +0.02, −0.05 and +0.00 ns in its table; the
  final report is 0.36, 0.25, 0.30 and 0.40 ns above that. The hold pass reached its
  margin (0.300 ns) in `fd5`, `fd6`, `fd8` and ended at 0.207 ns with the flow's warning
  (RSZ-0064) and no buffer added in `fd7`, whose final hold is the lowest of the
  thirteen runs of the edges (+0.17 ns).
- The worst path: the Viterbi decoder's in `fd5` and `fd8` (`bm_pm`, `bm_pp` →
  `metric`), as in `ec1` to `ec4`; in `fd6` `rx_decide`'s NCO (`u_nco.s2` → `p3_re`,
  59 pins), with `dc_block`'s `out_re` → `det_a`'s `a_re1` third at +0.30 ns; in `fd7`
  `rx_symbol`'s `r5_m` → `r6_mag` (through `absmul_alone`). Every path listed in the four
  is at +0.25 ns or more; to an output +0.80 ns or more.

**The slow corner.** `tools/syn/ihp_sg13g2/corner.sh <run> slow` (this commit) reads a
keep copy's final database and SPEF with the standard cells' and the macros' slow Liberty
(`slow_1p08V_125C`) and times it again. The wires are the run's own extraction: the
platform has one RC set, so this changes the cells' corner and not the wires', and it
times a layout that the flow repaired at the typical corner, not one repaired at the
slow. `corner.sh ec1 typ` gives +0.27 ns setup and +0.22 ns hold, the flow's final report
of `ec1`. The nine runs with the three history macros together, eight of `rx_all_macros_edge2.tcl` and `ed1` of `edge3`:

| Run | Typical (flow) | Slow: worst between flip-flops | TNS | From an input | To an output | Hold | The worst path |
|---|---|---|---|---|---|---|---|
| `ec1_rx_all` | +0.27 ns | **−3.58 ns** | −22 632 ns | −0.95 | −1.10 | +0.24 ns | `rx_symbol` slot 0's macro → `r2_aim` |
| `ec2_rx_all` | +0.34 ns | **−3.18 ns** | −22 246 ns | −0.93 | −1.87 | +0.32 ns | the same |
| `ec3_rx_all` | +0.29 ns | **−3.24 ns** | −22 402 ns | −0.96 | −1.05 | +0.31 ns | `rx_symbol`'s `r5_m` → `r6_mag` |
| `ec4_rx_all` | +0.31 ns | **−3.22 ns** | −22 499 ns | −1.29 | −1.42 | +0.20 ns | slot 1's macro → `r2_are` |
| `ed1_rx_all` | +0.34 ns | **−3.12 ns** | −20 249 ns | −0.76 | −1.66 | +0.21 ns | slot 1's macro → `r2_are` |
| `fd5_rx_all` | +0.39 ns | **−3.27 ns** | −20 579 ns | −0.96 | −1.97 | +0.20 ns | slot 1's macro → `r2_are` |
| `fd6_rx_all` | +0.27 ns | **−3.32 ns** | −21 923 ns | −1.04 | −1.37 | +0.29 ns | slot 1's macro → `r2_are` |
| `fd7_rx_all` | +0.25 ns | **−3.35 ns** | −22 646 ns | −1.19 | −2.51 | +0.25 ns | slot 0's macro → `r2_aim` |
| `fd8_rx_all` | +0.40 ns | **−3.23 ns** | −22 616 ns | −0.80 | −1.14 | +0.28 ns | slot 0's macro → `r2_aim` |

- The macro's read: `rx_symbol`'s 64 × 32 slot macro takes 3.13 ns from its clock to
  `B_DOUT` at the typical corner (`ec1`) and 5.17 to 5.27 ns at the slow (all nine). On
  `ec1`'s path from slot 0's macro to `r2_aim[16]` the logic behind the read takes
  2.55 ns at the typical corner and 4.08 ns at the slow, and the clock's skew and the
  flip-flop's setup together 0.26 ns at the typical corner and 0.49 ns at the slow: the read alone leaves 0.5 ns of the 6.25 at
  the slow corner. Not only macros fail: among
  the twelve worst paths listed are the Viterbi decoder's (`bm_pp` → `path`, −3.09 ns in
  `ec2`; `bm_pm` → `metric`, −3.22 ns in `ec3`; `metric` → `ma`, −3.10 ns in `ed1`),
  `rx_symbol`'s `absmul_alone`, the tracker's `err` → `y0` (−3.12 ns in `ec4`),
  `rx_decide`'s NCO and the FFT's stage 4 (`fd6`, −3.28 and −3.24 ns), `rx_chan`'s
  macro (−3.34 ns in `ec1`). A TNS of 20 to 23 µs says thousands of endpoints fail, not a
  few; the count was not read.
- From an input and to an output the margins rest on the 2.0 ns of latency the
  constraint gives the outside of the block, which is an assumption at any corner. At the slow
  corner the chip's own clock tree grows to 2.7 to 2.95 ns while those 2.0 ns stay, so
  these two columns also carry that mismatch.
- Hold is met at the slow corner in all nine (+0.20 to +0.32 ns), as expected of it.
- What the slow corner asks, read off the worst path: a cycle of about 9.4 to 9.8 ns
  (102 to 107 MHz) with this layout, where the design was built for 6.25 ns.

**Read together.** Eight seeds of eight close with `rx_all_macros_edge2.tcl` at the
typical corner, four of them started by the script with nothing given, from +0.25 to
+0.40 ns; none ends below the 0.2 ns that once did not hold from seed to seed. That is
the evidence the default needed. At the slow corner every one of the nine fails by about half a cycle or more, in macro reads and in logic alike: closing 160 MHz there would be a
different design (more pipeline stages in most blocks, other macros or none), not a
repair of a few paths. Which corner 160 MHz must close at was a decision for the founder.

**The founder's answer** (2026-12-14): the probe on IHP 130 nm closes at the typical
corner and no other; the other corners are read with `corner.sh`, not closed. Sign-off at
real corners belongs to the product's node (ROADMAP: 130 nm for test chips of blocks,
22FDX for the product). A test chip on IHP would be measured at room temperature and
nominal supply; for a mode at the slow corner, a 10 MHz channel at 80 MHz has
the R of 20 MHz at 160 (ADR 0006: the 10 and 5 MHz modes have twice and four times the R);
whether the RTL runs it as it stands was not checked. `tools/syn/README.md` states the rule.

**Kept** on the server: `asic-fd5_rx_all-keep` to `asic-fd8_rx_all-keep` (reports, logs,
final database, SPEF, netlist, set-up), each with the final database of its run, checked
with `cmp`; their working directories are removed. The slow-corner outputs were not kept on
the server; `corner.sh` makes them again in minutes.

**Not shown.** The fast corner, and hold there (`corner.sh` takes `fast`; not run). An RC
corner for the wires. On-chip variation, derating, voltage drop: no sign-off. A layout
repaired at the slow corner, and what clock it would reach. How many endpoints fail at the
slow corner. The `asic-fd1_rx_all` to `asic-fd4_rx_all` directories (21 MB each), starts of seeds
1 to 4 stopped after a minute since they would have repeated `ec1` to `ec4`, are removed
(the founder, 2026-12-14).

## 2026-12-14 · probe · the nine runs with the history macros together re-timed at the fast corner: hold met in all nine (+0.07 to +0.16 ns), setup +1.57 ns or more

**Runs.** The keep copies of `ec1` to `ec4`, `ed1` and `fd5` to `fd8` (entries of
2026-12-08 and 2026-12-14), re-timed with `tools/syn/ihp_sg13g2/corner.sh <run> fast`
(main 488c28a): the standard cells' `fast_1p32V_m40C` Liberty and the macros'
`fast_1p32V_m55C` (the macros ship no −40 °C one), wires as extracted, no derating. Read,
not closed: the probe closes at the typical corner only (the founder, 2026-12-14).

| Run | Hold (fast) | Hold (typical, flow) | The worst hold path | Setup between flip-flops | From an input | To an output |
|---|---|---|---|---|---|---|
| `ec1_rx_all` | +0.13 ns | +0.22 ns | `rx_decide`'s `acq_cfo` → `rx_handoff`'s `acq_cfo_q` | +2.32 | +1.72 | +3.16 |
| `ec2_rx_all` | +0.12 ns | +0.21 ns | `rx_search`'s shift register `sr` | +2.35 | +1.72 | +2.91 |
| `ec3_rx_all` | +0.10 ns | +0.23 ns | `rx_symbol`'s `r1_j` → `r2_j` | +2.33 | +1.74 | +3.21 |
| `ec4_rx_all` | +0.14 ns | +0.20 ns | `rx_symbol`'s `r5_j` → `r6_j` | +2.34 | +1.57 | +3.13 |
| `ed1_rx_all` | +0.13 ns | +0.19 ns | `rx_symbol`'s `soft_v` → the deinterleaver's macro | +2.37 | +1.75 | +2.99 |
| `fd5_rx_all` | +0.13 ns | +0.22 ns | `rx_decide`'s correlator window `win_im` | +2.39 | +1.69 | +2.94 |
| `fd6_rx_all` | +0.16 ns | +0.27 ns | the Viterbi decoder's `path` → `fvec` | +2.30 | +1.72 | +3.15 |
| `fd7_rx_all` | +0.07 ns | +0.17 ns | `rx_symbol`'s `r1_j` → `r2_j` | +2.36 | +1.66 | +2.70 |
| `fd8_rx_all` | +0.09 ns | +0.18 ns | `rx_search`'s shift register `sr` | +2.40 | +1.80 | +3.33 |

- Hold is 0.06 to 0.13 ns lower than at the typical corner in each run and met in all
  nine. The worst hold paths are flip-flop to flip-flop with no logic between (shift
  registers, pipeline copies) and one at a macro's pin (`ed1`); in `fd7`'s the clock
  reaches the capturing flip-flop 0.13 ns after the launching one and the data takes
  0.16 ns.
- From an input is the least setup margin at this corner: the clock tree shrinks to
  about 1.5 ns while the constraint's 2.0 ns of latency outside the block stays.

**Not shown.** Hold with on-chip variation or derating; an RC corner; hold at the macros'
−40 °C model, which the PDK does not ship. The outputs were made again with
`corner.sh` and not kept.

## 2026-12-16 · `rx_data_n` over 1, 2 and 8 chains: area (R0-17, ADR 0013's consequence)

**The question.** What does a chain beyond the first cost in area? ADR 0013 estimated
0.5 to 0.65 mm² of cells per chain (±40 %, from ADR 0010's table), which makes eight chains
3.5 to 4.6 mm² more than one.

**The runs.** `rx_data_n` at NCH = 1, 2, 8 (NTX = 1, 2, 6), each with a wrapper top, set up
as `blocks.sh`'s macro blocks: the PDK's SRAM macros from P1, a 160 MHz clock, and 40 %
utilisation. The source is 81dbdef (#181's head, the tree merged as 9199c9c). Script:
`tools/syn/ihp_sg13g2/rx_data_n_area.sh`, runs `asic-dn1`, `dn2`, `dn8`. Only the area was
asked, so each run was stopped after placement; timing was not read.

| NCH | Area after synthesis | of it macros | Design area, placed (`3_4_place_resized`) |
|---|---|---|---|
| 1 | 3.69 mm² (9 macros) | 0.41 | 3.07 mm² |
| 2 | 4.98 mm² (13 macros) | 0.59 | 4.18 mm² |
| 8 | 11.77 mm² | — | 10.22 mm² |

**Per chain beyond the first:**
- placed: 1.11 mm² at N = 2, and (10.22 − 3.07) / 7 = 1.02 mm² over eight;
- after synthesis: 1.29 and 1.15 mm²;
- the macros are about 0.18 mm² of each chain (two stores more: Hs and |Hs|²);
- placement keeps 0.83 to 0.87 of the synthesised area at every N.

**About twice ADR 0013's estimate:**
- eight chains are 10.2 mm² of placed design against one chain's 3.1;
- the ADR expected one chain's area plus 3.5 to 4.6 mm², 6.6 to 7.7 mm² in all.

**Where it goes (N = 1 → 2, after synthesis).** Only the `*_alone` arithmetic stays a module
after synthesis, so the split is partial:
- 14 more signed multipliers (`smul_alone`): 0.32 mm²;
- 7 more adders (`sum_alone`): 0.03 mm²;
- the rest, about 0.94 mm², is flattened logic and flip-flops: the second `fft64` (0.47 mm²
  placed when run alone, 2026-11-28, about half of it flip-flops), the channel and symbol
  slices, and the wider combining.

The FFT alone nearly fills the ADR's whole per-chain estimate; the ADR counted the slices'
stores and products at about half of what they take.

**What it means.**
- The arithmetic and the gates do not change.
- The area of 8 chains is a question for the founder (Q13): ADR 0013 names two chains per
  FFT as the later area option (ADR 0013's C, ≈ half the transforms).
- ADR 0013's area line stands corrected by this entry; the ADR itself is not edited.

**Not shown.** Timing over N (the runs were stopped before routing); one seed; the typical
corner only.

## 2026-12-16 · probe · the front after R0-08c's detector A: −0.80 ns after the clock tree; with the waiver's and the run's tests registered, **+0.34 ns**, hold +0.15 ns

**Runs.** `rx_front` with its macros, `tools/syn/ihp_sg13g2/front_mem_blocks.sh` as in the repo
(`ONLY=rx_front`, hold margin 0.3, the flow's seed, eight threads; the server's older copy, with
0.2 and `cordic.sv`, was not used). The first run of the front since #157.

| Run | Source | Placement | Clock tree | Global route | Final | Hold | Failing endpoints |
|---|---|---|---|---|---|---|---|
| `fr1_rx_front` | main 1b4d254 | −1.21 | **−0.80** | −0.94 | stopped | | 16 after the clock tree |
| `fr2_rx_front` | d1cd56f (`r0-08d-det-a-timing`) | −0.23 | −0.07 | −0.06 | **+0.34 ns** | **+0.15 ns** | **0** |

- **`fr1`.** After the clock tree: `u_det.sqd_im3` → `u_det.wv` −0.85 (9 endpoints), → `count`
  −0.64 (3), → `event_o` −0.48 (1), and `u_dc.m_re` → itself −0.63 (3). The first three are the
  waiver and the run that R0-08c added after the threshold's comparison (`rx_front.md`, this
  date); stopped there.
- **`fr2`**, with `wv != 0` and `count + 1 ≥ DET_RUN` as flip-flops of their own: the same paths
  lead with margin, `u_det.sqd_re3` → `wv` +0.34 (49 pins, 5.71 ns), → `count` +0.36, → `at_run`
  +0.48; `in_re` → `u_dc.m_re` +0.40 (from an input). 4.27 mm² of standard cells (304 279 instances as the flow counts
  them), 4 macros (0.60 mm²; detector A's sum store and the two of the history),
  4 h 26 min. Kept as `asic-fr2_rx_front-keep`.
- `u_dc.m_re`'s −0.63 in `fr1` (unchanged since #124, +0.05 in earlier runs) is +0.40 in `fr2`:
  placement, not the block.

**Not shown.** The whole receiver (`rx_all`) after this change; other seeds; the fast and slow
corners.

## 2026-12-16 · probe · the whole after R0-08c: detector A's last stage fails by about 1 ns in three placements (−0.84, −1.29, −1.15 ns after the clock tree); the front alone closes

**Runs.** `rx_all.sh` from main 9f53f2a (#185 merged), eight threads, the flow's seed, hold
margin 0.3. The whole's first runs since #157 (detector A's store, two 512-word macros) and
#181 (`rx_data` a wrapper of `rx_data_n`, its macros one level down). The scripts needed three
changes, on this branch:

- the macro names of every placement file: `u_data.u_chan.u_n.*`, `u_data.u_sym.u_n.*` and
  `u_data.u_deint.*` are now `u_data.u_n.u_chan.*`, `u_data.u_n.u_sym.*`, `u_data.u_n.u_deint.*`;
- `rx_all.sh` adds the data path's `_n` files to the set-up's (HL1's) list, which predates them;
- detector A's two macros placed: on the left edge (`rx_all_macros_edge2.tcl`, the default;
  neither edge row has room: the top one is 3.6 mm of the core's 4.9, the bottom one 4.3), or
  in the top row beside the front's histories with `rx_symbol`'s slots on the left edge
  (`rx_all_macros_edge4.tcl`), or no macros at all: `RAM_MID_FLOPS=1` builds a memory of 65 to
  511 words from flip-flops in the probe's wrapper (`ram_1w1r.sv`), here detector A's store
  alone.

| Run | Detector A's store | Placement | Clock tree | Global route | Final | Worst path after the clock tree |
|---|---|---|---|---|---|---|
| `ra1_rx_all` | macros, left edge | −2.64 | **−0.84** | −1.08 | **−0.53**, hold +0.18 | `u_det.sqd_im3` → `u_det.wv` −0.97, 57 pins |
| `ra2_rx_all` | macros, top row | −2.04 | **−1.29** | | stopped | `u_det.sqd_re3` → `u_det.wv` −1.53, 63 pins |
| `ra3_rx_all` | flip-flops | −2.34 | **−1.15** | | stopped | `u_det.l80_3` → `u_det.wv` −1.23, 49 pins |

- **Placement's figures are the reset's**: every one of `ra1`'s worst paths there starts at
  `rst_n`, not yet buffered (it ends at +1.94 ns or more, entry of 2026-11-30).
- **After the clock tree every run fails in detector A's stage 4**: the threshold's and the
  rise's sums (`sqd_*3`, `l80_3`) into the run counter, the waiver and `event_o` (16 of
  the 23 to 41 failing endpoints), then `rx_age` (−0.37 to −0.76) and `dc_block` → detector A
  (−0.31 to −0.32 in `ra1`, `ra3`).
- **Where detector A lands** (cell centres from the clock tree's database, `tools/where.tcl` on
  the server; core 4.93 mm square):

  | Run | `dc_block` | detector A (cells) | its store | its extent |
  |---|---|---|---|---|
  | `ra1` | (2302, 4598) | (700, 2381), 74 671 | (492, 2249) | 1.6 × 2.5 mm |
  | `ra2` | (3815, 4594) | (1245, 4146), 74 393 | (1394, 4679) | 2.7 × 1.5 mm |
  | `ra3` | (2467, 4879) | (1782, 3170), 89 958 | (2375, 1134), 15 996 flip-flops | 3.1 × 3.9 mm |

  Detector A sits 1.8 to 2.8 mm from its input and is spread over millimetres wherever its
  store is. Its stage 4 is 5.71 ns in the front alone (`fr2`, +0.34 ns); the whole adds wire.

- **`ra1`'s final**: −0.53 ns, 21 failing endpoints, every one in detector A's stage 4:
  `wv` −0.53 (9; from `l80_3` and from `sqd_re3` alike), `wv_on` −0.24, `event_o` −0.23,
  `count` −0.20 (4), `at_run` −0.14, `an1` −0.11 (5, from `dc_block`); hold +0.18 ns, no
  violation. Everything else meets, `rx_age` included. Kept as `asic-ra1_rx_all-keep`.

**Reading.** Not a matter of where the store goes: since R0-08c one stage of detector A holds
two wide comparisons and the run and waiver behind them, and in the whole that stage misses by
about a nanosecond. The fix proposed to the founder is one more register in detector A
(its event a clock later; the cycle model's `det_latency` 4 → 5 with `rx_front`, `rx_latch` and
the decision's `clear` moved by an edge); not started until they answer.

**Not shown.** Other seeds; `ra2` and `ra3` after the clock tree (stopped there).

## 2026-12-17 · probe · `ra1_rx_all` at the fast corner: hold met (+0.12 ns), setup +1.46 ns or more

`tools/syn/ihp_sg13g2/corner.sh ra1 typ` and `… fast` on the keep copy of `ra1` (entry of
2026-12-16; main faaf270), as for the nine runs of 2026-12-14: cells at the corner's Liberty
(the macros' `fast_1p32V_m55C`), the run's own wires. Read, not closed (the probe closes at the
typical corner only).

| Corner | Setup between flip-flops | From an input | To an output | Hold | Worst hold path |
|---|---|---|---|---|---|
| typical | **−0.53** (TNS −6.14) | | | +0.18 | |
| fast | +1.70 | +1.46 | +3.02 | **+0.12** | `rx_symbol`'s `p4_im` → slot 1's macro |

- `typ` gives the flow's final report again (−0.53, hold +0.18): the read is the run's.
- Hold at the fast corner is 0.06 ns under the typical, within the nine runs' range (+0.07 to
  +0.16 ns); the worst is at a macro's pin, as in `ed1`. Detector A's setup miss is a typical-
  corner matter: at the fast corner every path between flip-flops has 1.70 ns.

## 2026-12-18 · probe · the whole with detector A's fifth stage (#192): **closes**, +0.22 and +0.10 ns, hold met at the typical and fast corners

**Runs.**
- `rq1_rx_all` and `rq2_rx_all`: the RTL of main after #192 (`src-rq1`), seed 2.
- Detector A's macros on the left edge (`rx_all_macros_edge2.tcl`, the default), as `ra1`.
- `rx_all.sh`'s defaults otherwise.
- 16 threads each, started 2026-12-17 23:23 server time.

The two runs differ only in the placement's random start.

| Run | Placement | Clock tree | Global route | Final, setup | Hold, typical | Fast corner: setup / hold |
|---|---|---|---|---|---|---|
| `ra1_rx_all` (before #192, entry above) | −2.64 | −0.84 | −1.08 | −0.53 | +0.18 | +1.46 / +0.12 |
| `rq1_rx_all` | −1.97 | −0.82 | −0.40 | **+0.22** | +0.15 | +1.82 / +0.15 |
| `rq2_rx_all` | −2.65 | −0.96 | −0.20 | **+0.10** | +0.02 | +1.62 / +0.08 |

Hold and the fast corner are from `tools/syn/ihp_sg13g2/corner.sh <run> typ|fast` on the keep
copies. `typ` reproduces the flow's final: +0.22 and +0.10.

Other figures, the same in both runs:
- synthesised area 9.81 mm²;
- power 1.06 and 1.05 W (internal, switching, leakage at the flow's defaults);
- 0 failing endpoints.

**Where the margin is now.**
- **`rq1`'s worst paths are still detector A's** (+0.22 to +0.38 ns):
  - `sqd_re3` → `f5` (the threshold's comparison, now a register of its own);
  - `dc_block`'s output → `a_im1`, `an1` (+0.27, +0.30);
  - `l80_3` → `r5` (+0.31).
- **In `rq2`**, `l80_3` → `r5` is +0.10, and `u_ho.end_stamp` → `rx_age` +0.12 (58 pins).
  Behind them come the Viterbi's metric and the tracker's output at +0.24.
- **Detector A's stage 4 no longer sets the clock.** Its two comparisons end in `f5`/`r5`.
  The run, the waiver and the event are a stage later. The ~1 ns it missed by in
  `ra1`..`ra3` is gone.
- **`rx_age`**: after the clock tree `rq1` showed −1.03 at that output. It is combinational
  `adc_count − end_stamp` to the pin, with the launch clock arriving at 3.47 ns against the
  2.0 ns `OUT_CLOCK_LATENCY`. It ends at +0.12 in `rq2` and better in `rq1`. Registering it
  (a cycle later; the model's `rx_end_age` and `rx_top`'s vectors would move) is no longer
  needed for closure. It is left as it is, and noted.
- **The thinnest hold** is `rq2`'s +0.02 at the typical corner: `dc_block`'s `out_re` into the
  decision's history macro, whose library hold is 0.55 ns. At the fast corner it is +0.08.
  `rq1`'s +0.15 is the NCO's `y1_im` → `y2_im`. No violation in either run, at either corner.

**Kept.**
- `asic-rq1_rx_all-keep` and `asic-rq2_rx_all-keep` (1.7 GB each; final database, SPEF,
  reports, logs, set-up).
- Both runs' working directories are removed (13 GB each; standing permission for own runs
  after keep copies). /data at 94 %, 57 GB free.

**Reading.** With #192 the whole receiver (`rx_all`: front, hand-off and data path, one
chain) closes 160 MHz at the typical corner in two placements of two, with hold met at the
typical and fast corners. That is the probe's sign-off rule (founder, 2026-12-14: typical
only on IHP 130; slow and fast read, not closed). R0-08d's "`det_a`'s timing fixed with its
retune" is met.

**Not shown.** Other seeds; the slow corner (read, not closed); the 8-chain whole
(`rx_top_n`, R0-17) through the flow.

## 2026-12-18 · `rx_handoff_n` over 1, 2 and 8 chains: area (R0-17, the front over N chains)

**The question.** What does the hand-off cost per chain beyond the first? A chain adds a
history, the LTF sums, the packet's offset estimate, the rotator's products and the
narrowing (`rx_hand_slice`). #182 measured the data path at about 1.0 mm² per chain
(entry of 2026-12-16).

**The runs.** `rx_handoff_n` at NCH = 1, 2 and 8, each with a wrapper top fixing NCH. They are
set up as `rx_data_n_area.sh`'s runs: macros and their files from HL1 (the 512 × 32 history
macro), 160 MHz, 40 % utilisation.
- Source: main at 8b0187f (#202), `src-hn1`.
- Script: `tools/syn/ihp_sg13g2/handoff_n_area.sh`.
- Runs: `asic-hn1`, `hn2`, `hn8`. `hn8` was stopped after placement. `hn1` and `hn2` ran on
  into routing, but their timing was not read: the server stopped accepting SSH on
  2026-12-19 (it answers ping).

| NCH | Area after synthesis | of it the history macros | Design area, placed (`3_4_place_resized`) |
|---|---|---|---|
| 1 | 0.70 mm² | 0.15 (1) | 0.69 mm² |
| 2 | 1.34 mm² | 0.30 (2) | 1.32 mm² |
| 8 | 5.20 mm² | 1.21 (8) | 5.11 mm² |

**Per chain beyond the first:** 0.64 mm² after synthesis at both N = 2 and over eight; placed,
0.63 mm². Of it:
- **0.15 mm²** is the chain's history macro (512 × 32, 24 bits used).
- **0.33 mm²** is `dc_estimate`'s `*_alone` arithmetic (the modules of slice 1 in `hn2`). Eight
  products of 0.020 to 0.021 mm² each take the sums back through the CFO's turn, plus the two
  quotients (0.018 mm² each) and the numerators.
- 0.06 mm² is the rotator's four products (`smul_alone`, 0.014 mm² each).
- About 0.10 mm² is the rest: sums, flip-flops, the narrowing and the sample buffer.

**What it means.**
- Over eight chains the hand-off is 5.1 mm² placed, against 0.7 for one.
- With #182's data path, a chain beyond the first costs about **1.6 mm²**: about 1.0 for the
  data path and about 0.63 for the hand-off.
- **Half of a slice is its offset estimate**, which works once per packet (128 words, then
  one division). One `dc_estimate` taken in turn by the chains would save about 0.3 mm² per
  chain beyond the first: about 2.2 mm² at eight. The cost is the stream's start, an
  estimate per chain later.
  - Today the start waits for chain 0's estimate (`opens`, the start delay of 19 samples).
  - N estimates in turn need the sums kept per chain (cheap) and the division and turn
    repeated N times.
  - Whether that fits the start delay is to be measured in the cycle model. It is an area
    option of the kind of ADR 0013's C, and the founder's decision with Q13's.
- The arithmetic and the gates do not change.

**Not shown.** Timing of the slices (not read, see above); one seed; the typical corner only.

## 2026-12-19 · R0-14 (a): the Tiny Tapeout harness, first two blocks, G3 through the pins

**What.** `hw/asic/tt/tt_probe.sv` puts the scrambler and the convolutional encoder behind the
shuttle tile's pins: 8 inputs, 8 outputs, 8 bidirectional pins with their enables, `ena`,
`clk` and `rst_n`.
- **Inputs.** `ui_in[1:0]` selects the block. `ui_in[2]`, `[3]` and `[4]` are `in_valid`,
  `in_bit`, and load/clear. `uio_in[6:0]` is the scrambler's seed; the bidirectional pins are
  inputs only.
- **Outputs.** `uo_out[0]` is `out_valid`; `uo_out[1]` and `[2]` are the data bits.
- **Pin registers.** Every pin is registered once before the blocks. The latency is two
  cycles, pin to pin.
- **The selector.** The output selector follows the select that went in with the outputs'
  inputs, a cycle late. A change of block on the pins therefore never shows one block's last
  bit as the other's.
- **Not here yet.** The submission top, named by the shuttle's rule, is a wrapper added with
  (b). The remaining pins are reserved for the blocks R0-14 lists next (CORDIC, `round_sat`,
  Viterbi) and the ring oscillators.

**The gate.** `make -C hw tt_probe` (`hw/tb/tb_tt_probe.cpp`) drives the committed vectors
through the pins only, as (c) will drive a returned chip.
- The inputs are `scrambler.txt` (127 seeds × 256 bits) and `conv_encoder.txt` (65 lines).
- The session also changes block back to back with a bit in flight (scrambler → encoder →
  scrambler), and runs a select of no block with every other pin high.
- Checked on every step: `out_valid` (low wherever no bit is due), the data bits, the
  reserved outputs (low) and the bidirectional pins (never driven).
- Result: 127 + 65 vectors, 68 858 bits, 51 344 steps, **0 mismatches**.
- `verilator -Wall` lint is clean (`tt_probe` is in `BLOCKS`).

**The test tested.** Each mutant was restored with `cp` + `touch`.

| Mutant | Mismatches |
|---|---|
| encoder's A and B swapped on the pins | 8 841 |
| seed pins rotated | 16 256 |
| encoder's clear not wired | 266 |
| scrambler's bit also on `uo_out[2]` | 16 208 |
| selector on the undelayed select | 2 |

The undelayed select first survived, at 0 mismatches. The session then always idled before
changing block, so the back-to-back changes were added; the 2 are exactly those two changes.

**Not shown.** No area or timing: the open flow runs on the build server, which has not
accepted SSH since 2026-12-19. The harness's flops (8 + 7 + 2) and the two blocks are a few
hundred cells, which should fit one tile (0.016 mm²); that is to be measured. No ring
oscillator yet: a combinational loop needs the flow's and the lint's waivers, which is its
own entry.

## 2026-12-19 · R0-14 (a): the CORDIC behind the Tiny Tapeout harness, G3 through the pins

**What.** `cordic_iter` is block 2 of `tt_probe`.
- **Input.** Its two 35-bit inputs arrive through the bidirectional pins a byte at a time.
  With `ui_in[4]` high, `uio_in` shifts into a 72-bit word, most significant byte first;
  `{re, im}` is its low 70 bits.
- **Start.** `ui_in[2]` starts the CORDIC, which takes the word only while it is idle. A start
  clears `done`.
- **Result.** The angle is kept in a register until the next start.
- **Views.** The `uo_out` view is chosen by `ui_in[6:5]`: 0 is the status `{busy, done}`, 1 the
  angle's low byte, 2 its high byte. Like the block select, the view is delayed to match the
  outputs.
- **Other changes.** `uio_in[7]` is now used. Only `ui_in[7]` remains reserved, for `round_sat`
  and the Viterbi. The no-block select is now 3.

**The gate.** `make -C hw tt_probe` now also replays `cordic.txt`: all 6 196 angles, each with
nine shift steps, a start and 20 wait steps.
- On the first wait step the status must be exactly busy-not-done (`02`). On the last it must
  be done-not-busy (`01`); the CORDIC's 18 clocks fit with two to spare.
- Each angle is then read as two whole bytes, compared exactly.
- In all: 127 + 65 + 6 196 vectors, 167 994 bits, 249 618 steps, **0 mismatches**. The first
  two blocks' checks are unchanged. Lint is clean.

**The test tested.** Each mutant was restored with `cp` + `touch`, and the test was seen to
fail before the CORDIC was added.

| Mutant | Mismatches |
|---|---|
| re and im swapped into the CORDIC | 9 796 |
| the angle's bytes swapped in the views | 11 102 |
| `done` never cleared by a start | 6 195 |
| bytes shifted in least significant first | 11 569 |
| status bits swapped | 12 392 |

**Not shown.** A start while busy is ignored by design (`start` requires `!busy`); no vector
exercises it. Area and timing in the flow are still to be read (the server is unreachable).

## 2026-12-19 · R0-14 (a): `round_sat` behind the Tiny Tapeout harness, G3 through the pins

**What.** `ui_in[7]` becomes the third bit of the block select, `{ui_in[7], ui_in[1:0]}`.
Block 4 is `round_sat`, 5 is kept for the Viterbi, and 3, 6 and 7 are none.
- **Instances.** Eight `round_sat` instances, one per set of `round_sat.txt`: shift and width
  1/12, 1/10, 4/9, 4/8, 4/6, 8/4, 11/2, 11/1. They share one 12-bit input, shifted in as two
  bytes on `uio_in` (`ui_in[4]` high).
- **Outputs.** Each result is registered and sign-extended to 16 bits. It is read a byte at a
  time through the view `{ui_in[6:5], ui_in[3:2]}` = 2·set + byte, the low byte first.
- **Delay.** The view is delayed with the select, as before. In CORDIC mode the view's high
  bits are the old `ui_in[6:5]`, so that protocol is unchanged.

**The gate.** `make -C hw tt_probe` now also drives all 4 096 inputs of `round_sat.txt` through
the pins and reads all eight results of each, as 16 exact bytes.
- The no-block checks now cover selects 3, 6 and 7.
- In all: 127 + 65 + 6 196 + 4 096 vectors, 692 282 bits, 323 362 steps, **0 mismatches**.
- The test was seen to fail before `round_sat` was added (the select ignored `ui_in[7]`).
  Lint is clean.

**The test tested.** Each mutant was restored with `cp` + `touch`.

| Mutant | Mismatches |
|---|---|
| results zero-extended | 20 190 |
| the last two sets' widths exchanged | 2 046 |
| result bytes swapped | 49 934 |
| input bytes least significant first | 44 326 |
| `round_sat` on select 5 | 43 536 |

An exchange of two sets' shifts is refused by `round_sat`'s own parameter check at
elaboration, so the width exchange was used instead. An equivalent rewrite of the select
passed, as it should (a control).

**Not shown.** Area and timing (server unreachable). Eight 12-bit narrowings and their
registers add about 80 flops; the harness is now some 330 flops, so it is probably a
multi-tile design. Its size is to be read from the flow before (b) picks the tile count.

## 2026-12-19 · R0-14 (a): the Viterbi does not fit the Tiny Tapeout probe; dropped from it

R0-14 lists "a serial-ACS Viterbi if it fits". It does not fit, and a variant that would fit
is not worth building. The estimate comes from the RTL's own parameters and this journal's
measured area per flip-flop.

**The repo's decoder** (`hw/rtl/viterbi.sv`) is a register exchange:
- 64 states × 90 register bits (window D = 96, R = D − 6) = 5 760 flip-flops;
- 64 × 13-bit path metrics = 832 more;
- 64 add-compare-select units on top.

**The area.** At `rx_latch`'s 113 µm² per flip-flop (6 030 flip-flops placed in 0.68 mm², this
journal's first table), the decoder is at least 0.7 mm². That is about 45 of the 0.016 mm²
tiles; the probe plan assumed a tile holds hundreds of cells.

**A serial-ACS decoder does not help.** One ACS unit taken in turn removes the 64 adders, but
not the survivors: a traceback of the same window still stores 64 × 96 decisions (6 144
bits). The shuttle tile has no memory macro, so those would be flip-flops again.

**A shorter window would fit** but would no longer be bit-exact with
`radio_phy::viterbi::decode_windowed` (window 96). It would need a model variant and its own
G1, G2 and G3 for a block the radio does not use. That is not worth a probe tile.

**Decision (within the plan's "if it fits").**
- The Viterbi is not in the Tiny Tapeout probe. Block 5 of `tt_probe` stays none.
- The decoder's silicon evidence remains the whole receiver through the open flow, where it is
  part of `rx_data` (rq1/rq2 entries).

**Next for R0-14 (a).**
- The harness's area and timing in the flow. It has about 330 flip-flops, so about 0.04 mm² at
  the same rate, probably two to four tiles: to be measured.
- The ring oscillators. Both need the build server, which has not accepted SSH since
  2026-12-19.

## 2026-12-19 · `rx_handoff_n` at 1 and 2 chains: timing (closes the area entry's "not shown")

The area entry of 2026-12-18 left the slices' timing unread: the build server stopped
accepting SSH. Its firewall allows SSH from a list of addresses only, and this machine had
moved off them. The runs had finished meanwhile. Re-timed with `corner.sh` from keep copies
(`asic-hn1-keep`, `asic-hn2-keep`; symlinked as `asic-hn{1,2}_rx_all-keep`, the name the
script reads). Same source and set-up as the area entry: 160 MHz, macros from HL1, one seed.

| Run | Setup, typical | Hold, typical | Setup, fast | Hold, fast |
|---|---|---|---|---|
| `hn1` (1 chain) | +0.78 ns | **−0.03 ns** | +2.67 ns | −0.00 ns |
| `hn2` (2 chains) | +0.53 ns | +0.04 ns | +2.51 ns | +0.04 ns |

- **Setup closes** at both chain counts, with 0.5 to 0.8 ns at the typical corner.
- **Hold misses by 0.03 ns at one chain.** The path runs from the read pointer (`rd_ptr[4]`)
  into the history macro's address pins (`u_hist.g_macro512.u_m`); arrival 0.93 ns, required
  0.97 ns. It is the same kind of path as `rq2`'s worst hold in the whole receiver (+0.02 ns,
  into the decision's history macro): the macros' hold requirement on their address pins, which
  the flow's hold repair barely meets. In the whole receiver both placements met it (rq1/rq2
  entry). Nothing is changed for a block run alone at one seed; it is a point to watch when
  the product's flow signs off hold at real corners.
- `hn8` was stopped after placement (area only). Its logs and reports are kept in
  `asic-hn8-keep`. The three working directories were removed after the keeps; `/data` has
  49 GB free.

## 2026-12-19 · R0-14 (a): the Tiny Tapeout harness through the open flow, and its routed netlist through the G3 vectors

**The run.** `tt_probe` (the scrambler, the encoder, the CORDIC and `round_sat` behind the
tile's pins, entries above) went through the same flow, image and platform as this journal's
other runs.
- Clock: 20 ns (50 MHz). The shuttle's clock is a few to a few tens of MHz, so 160 MHz is not
  the question here.
- No macros; 40 % utilisation; one seed.
- Source: main at 9d67398, `src-tt1`. Script: `tools/syn/ihp_sg13g2/tt_probe_flow.sh`.
- Run `asic-tt1`, kept as `asic-tt1-keep` (13 MB).

| | |
|---|---|
| Cells after synthesis | 3 623 (0.049 mm²), 253 flip-flops |
| Design area, placed | 0.048 mm² (core 0.12 mm² at 40 %) |
| Setup / hold, typical | +14.06 / +0.25 ns |
| Setup / hold, slow (1.08 V, 125 °C) | +11.84 / +0.40 ns |
| Setup / hold, fast | +14.71 / +0.17 ns |
| Routing | 0 DRC violations, 0 antenna violations |
| Power (flow's estimate, typical, default activity) | 2.0 mW |

- **Timing.** The worst path is from a pin into the CORDIC (the 20 % input delay). The worst
  register path is the CORDIC's input word into its micro-rotation, +14.88 ns: the harness
  would close near 170 MHz at the typical corner. Timing is not a question for the probe.
- **Area.** 0.048 mm² of cells is three of the 0.016 mm² tiles this journal has used, before
  the tile's own utilisation. Two by two tiles is the likely order, to be set with (b) from
  the shuttle's rules for its tile size on this PDK.

**The netlist through the G3 vectors** (R0-14 (a)'s reference column, "the RTL's own G3
vectors through the gate-level netlist").
- **Making the netlist.** `tools/syn/ihp_sg13g2/gl_netlist.sh tt1 tt_probe` writes the routed
  netlist from `6_final.odb` with OpenROAD. Yosys then gives the standard cells functional
  models from the typical Liberty, flattens the netlist and writes plain gates.
  - Cells whose Liberty has no function are skipped; the clock-gating latch `sg13g2_lgcp_1` is
    the one that stopped the first try.
  - `hierarchy -check` would refuse a netlist that used a skipped cell. This one uses none.
- **The gate.** `make -C hw tt_probe_gl GL=<netlist>` runs the same testbench and vectors as
  `make -C hw tt_probe`, with random initial register values.
- **Result:** 127 + 65 + 6 196 + 4 096 vectors, 692 282 bits, 323 362 steps, **0 mismatches**.
- **Scope.** Zero delay: the check is the netlist's function after synthesis, placement, clock
  tree, repair and routing; timing is the table's. The target is outside `BLOCKS`, because CI
  has no flow to make the netlist.

**The test tested.** Mutants of the netlist file, each built from a copy:

| Mutant | Mismatches |
|---|---|
| `uo_out[0]` and `[1]` exchanged | 46 030 |
| AND turned OR at netlist line 9 747 | 7 441 |
| … at line 11 534 | 244 |
| … at line 13 243 | 810 |
| … at line 14 778 | 210 |
| … at line 16 406 | 7 710 |

The five gate mutants are at evenly spaced places among the netlist's 3 237 AND assignments:
1/10, 3/10, 5/10, 7/10 and 9/10 of the way through the list.

**Left for R0-14 (a).** The ring oscillators (ADR 0014, proposed, waits for the founder).
**(b)**, the submission, is a risk point: the founder's decision, after an independent review.

## 2026-12-20 · R0-14 (a), ADR 0014 step 1: the ring oscillators' meter (`ring_meter.sv`, G3)

**What.** `hw/asic/tt/ring_meter.sv` covers everything of the rings that lives in the harness's
clock (ADR 0014 decisions 3 and 5):
- the divider's output comes in through two flip-flops, with a third for the edge;
- a start, taken while idle, clears the count and opens a window of 2^W cycles (W = 14);
- the rising edges seen in the window are counted;
- `busy` is high for exactly the window, and `done` and the count hold until the next start.

**Count width.** An edge is counted at most every second cycle, so the W-bit count never
exceeds 2^(W−1) and cannot overflow at any input frequency; above clk/2 it aliases. ADR 0014's
limit of clk/4 after the divider is for accuracy and settling margin, not for the width.

The rings themselves (PDK cells), their divider, the byte read-out and the harness's select come
next.

**G3** (`make -C hw ring_meter`, `tb/tb_ring_meter.cpp`): **62 cases, 0 failures.**
- The divided output is an input sampled at clk's rising edges; Verilator models no
  metastability.
- 12 periods are tested, each at 5 phases, plus the input held low and held high:
  - from P/T = 2.0 (clk/2: 8 192 edges, the count's full width),
  - through 2.5, 3.0 and 3.9 (faster than ADR 0014 allows),
  - and 4.0 (the fastest allowed),
  - up to 1000.7.
- The DUT is deterministic, so the count is checked **exactly**. It must equal the input's
  rising edges in (t_start − 2T, t_start + (2^W − 2)·T]: the window moved by the synchroniser's
  two stages. For a periodic input this is within ±1 of its edges in any 2^W cycles, which is
  the physical claim.
- Busy must last exactly 2^W cycles. A start while busy must be ignored, done must hold the
  result, and a second start must clear it.

**The first version's gate was weaker** (pre-PR review). It allowed ±1, which hid:
- a lost first or last cycle of the window,
- a one- or three-stage synchroniser,
- falling edges counted.

It also tested nothing faster than clk/4, so a counter one bit short passed. Its "one stage
equivalent in simulation" was wrong. The exact reference and the faster periods close all of
these.

**Mutants** against the exact gate (restored with `cp` + `touch`), cases failing of 62:

| Mutant | Fail |
|---|---|
| High cycles counted, not edges | 51 |
| One synchroniser stage | 15 |
| Three stages | 13 |
| Falling edges | 22 |
| Last cycle of the window not counted | 15 |
| First cycle not counted | 15 |
| Window one cycle short | 62 (77 checks) |
| `done` never set | 62 (124 checks) |
| A start while busy restarts | 62 (76 checks) |
| Count not cleared at a start | 60 |
| An edge counted twice | 51 |
| Counter one bit short | 5 |

All 12 mutants are caught. What simulation cannot show is metastability. The flow covers that
part: a false path on tick → s1, and the two flip-flops kept adjacent, recorded when the rings
go through it.

## 2026-12-20 · R0-14 (a), ADR 0014 step 2: the ring oscillators through the flow, their frequencies at three corners

**What.** `hw/asic/tt/ring_osc.sv` is one ring of N stages: the enable NAND and N − 1
inverters.
- The cells are instanced by their PDK names, `sg13g2_nand2_1` and `sg13g2_inv_1`, with `keep`.
- With the enable low the ring stops with its tap high, and it restarts when the enable rises.
- A ripple divider of D toggle flip-flops follows in the ring's own clock: the first on the
  tap's rise, each next on the previous one's fall. Its last stage, `tick`, is the only signal
  that leaves that clock.
- The divider has no reset. Its starting state costs at most one count. In a gate-level
  simulation it stays X, which matters only if a ring measurement is ever simulated.
- An even or too-short N is refused at elaboration.
- `make -C hw lint` covers it through behavioural stand-ins of the two cells
  (`asic/tt/sim/sg13g2_cells_lint.sv`).
- The waivers in `lint.vlt`:
  - the loop's UNOPTFLAT, for `ring_osc.sv` and its `n` nets only;
  - the stand-ins' file name, a second file outside ADR 0014's `ring_*.sv` (a naming rule
    only).

A ring has no simulation gate (ADR 0014 decision 6). Its gate is the flow's estimate here, and
later the count on silicon.

**The run.**

```
tools/syn/ihp_sg13g2/ring_flow.sh src-ring1 ring1 51 101 8
```

- `ring_flow.sh` builds the block-alone top: two rings, N₁ = 51 and N₂ = 101, behind
  registered enables, feeding `ring_meter` (W = 14), at 20 ns.
- Run `ring1`, 2026-12-20, on the build server, 4 threads.
- `src-ring1` is this commit's `ring_osc.sv` and `ring_flow.sh` with D = 8 as the default and
  given. D only changes the divider; the tap's load is the first flip-flop either way.
- It ended with a final slack of +15.25 ns in `clk`. It was kept (`asic-ring1-keep`).
- The synthesised netlist keeps both loops: 150 `u_inv` instances and both enable NANDs.
- After routing, every loop cell is still `sg13g2_inv_1` or `sg13g2_nand2_1`.
  - Nothing in the flow forbids resizing them. The repair simply left them, so it is checked
    again in tt2; the script prints the masters.
- The placer hung a `sg13g2_buf_1` on each tap (`place100`, `place101`). The buffer drives the
  divider's first flip-flop and is outside the loop: the loop closes from the last inverter to
  the NAND's B. The script lists every cell on each tap's net.

**The crossing.** The rings have no clock in the flow, so tick → s1 is unconstrained, which is
what ADR 0014's false path asks. Nothing places s1 and s2 next to each other: in ring1 they
are 21 µm apart (Manhattan, `ring_period.sh`'s `@@ sync`), read again in tt2.

**The flow's estimate.**

```
tools/syn/ihp_sg13g2/ring_period.sh ring1 typ|fast|slow
```

This is the committed script, the same file as run. It reads the kept final database with one
corner's Liberty and the run's own SPEF; only the cells change corner, as in `corner.sh`.
- In one period every stage switches once each way.
- The script opens the loop at the NAND's B → Y and defines a clock at its output. The clock's
  propagated arrival back at the NAND's B is the chain's delay, **wires included**, rising and
  falling.
- The NAND's own B → Y arcs, both ways, are added. The script checks that it found exactly two
  arcs for each cell, and it found no error.

| Corner | N = 51 period / frequency | N = 101 | Stage delay, (T₂ − T₁) / (2 · 50) | Cells only, without wires |
|---|---|---|---|---|
| typ 1.20 V 25 °C | 2.690 ns / 371.8 MHz | 5.272 ns / 189.7 MHz | 25.8 ps | 2.675 / 5.243 ns |
| fast 1.32 V −40 °C | 1.885 ns / 530.5 MHz | 3.698 ns / 270.4 MHz | 18.1 ps | 1.869 / 3.667 ns |
| slow 1.08 V 125 °C | 4.168 ns / 240.0 MHz | 8.161 ns / 122.5 MHz | 39.9 ps | 4.154 / 8.134 ns |

- The wires add 0.3 to 0.8 % to the period, and do not cancel in the difference.
- The difference cancels what both rings share, which is the NAND and the tap's load (ADR 0014
  decision 2).
- The wires are the flow's single RC set at every corner. These figures are therefore a
  model's, to compare silicon with. They are not a prediction of it.

**The divider at the rings' own periods.** The same script then times the first flip-flop
(its toggle loop) with each ring's clock at the period above.

| Corner | Setup (r1 / r2) | Hold (r1 / r2) | Clock pulse width, low (r1) |
|---|---|---|---|
| fast | +1.68 / +3.49 ns | +0.155 / +0.158 ns | +0.86 ns |
| typ | +2.38 / +4.95 ns | +0.234 / +0.239 ns | +1.20 ns |
| slow | +3.66 / +7.64 ns | +0.366 / +0.375 ns | +1.84 ns |

The next stages run at half the rate or less.

**The divider and the window.** The ADR requires the ring after the divider to stay below a
quarter of the slowest harness clock, at the fast corner.
- With D = 8 the fastest ring gives 2.07 MHz after the divider, which needs a clock of at least
  8.3 MHz.
- With **D = 10** (now the default) it gives 0.52 MHz, so any clock from 2.1 MHz works.
- At a 10 MHz clock, a window of 2^16 cycles (6.55 ms) counts about 2 380 (N = 51) and
  1 210 (N = 101) at the typical corner, so "a few thousand" is met.
- W = 16 is the value the harness **will** set. It is not set anywhere yet.

**Next.**
1. The two rings and the meter go behind the harness's select 5, with a byte read-out of the
   count.
2. The harness goes through the flow again (tt2). The ring cells' masters and the synchroniser
   flip-flops' distance are read there.
3. Then its netlist goes through the G3 vectors.

**Found by the pre-PR review, fixed here.**
- The first version of `ring_period.sh` summed the cells' own delays only, which left out the
  wires (the last column of the table).
- Its second version took the clock's latency to the divider's flip-flop. That counted the
  placer's tap buffer, which is outside the loop, and made the periods 3 to 5 % too long. This
  was found in tt2 before merging, and the PR first carried those figures. The arrival at the
  NAND's B replaced it.
- It did not check the NAND's arcs.
- The divider was not timed at all.
- The journal claimed a false path the SDC does not set, and a W = 16 that no file sets.
- An earlier try opened the loop and asked for the unconstrained path back to the NAND. That
  query returns nothing, because the opened pin is not a timing endpoint; the clock latency
  replaced it.

## 2026-12-20 · R0-14 (a), ADR 0014 step 3: the rings behind the harness (select 5), through the flow (tt4), the netlist through G3

**What.** `tt_probe.sv` puts the two rings (N = 51 and 101, D = 10) and `ring_meter` (W = 16)
behind select 5, which the Viterbi left free.
- **Enable.** A 2-bit register, loaded from `uio_in[1:0]` under select 5 and only while no
  count runs, so one window counts one ring:
  - 01 runs the short ring and 10 the long one;
  - 00 and 11 run none, so at most one ring is on at a time;
  - it is cleared by reset.
- **Stopping.** The reset pin and `ena` also stop both rings combinationally
  (`en = ringX_on && rst_n && ena`). No ring runs during reset, whatever the registers hold
  before their first reset edge, and none runs while the tile is deselected.
- **Meter input.** The running ring's divided output is the meter's input.
- **Start and views.** `ui_in[2]` starts a count, and `ui_in[6:5]` chooses the view:
  - the status {enable, busy, done};
  - the count's low byte;
  - the count's high byte.
- **Frequency.** It is count · 2^10 / (2^16 · T_clk).
- **Simulation model.** The simulation reads `asic/tt/sim/ring_osc_sim.sv`, with ring_osc's
  name and ports. The testbench drives its divided output through a public signal, built with
  `-DTT_RING_SIM`. Lint and the flow read the real ring.

**G3** (`make -C hw tt_probe`): every earlier vector, plus 7 ring counts, gives 0 mismatches.
- Before any ring command, after every other block has run, the status must read 0. The other
  blocks ran with their control pin high and `uio_in` at 0xff under the selects of no block, so
  an enable loaded by them shows here. That covers loads under selects 3, 6 and 7, or under
  any select; a load under select 0, 1, 2 or 4 only if that block's last control byte had
  non-zero low bits.
- **Enables 01, 10, 00, 11, 10, 01** are each checked:
  - **Status:** busy two cycles after the start, done after the window.
  - **A load during the count:** the opposite enable is loaded while counting and must be
    ignored.
  - **Count, through the two byte views:** 8 192 for the short ring (driven at 8 cycles), 4 681
    for the long one (14 cycles), within ±1, and 0 for 00 and 11.
  - **View 3:** zero.
- **ena low:** the short ring enabled with `ena` low must count 0.

**Mutants** (restored with `cp` + `touch`):

| Mutant | Mismatches |
|---|---|
| The rings swapped at the meter's input | 4 |
| Enable 11 also runs the short ring | 1 |
| The count's bytes swapped | 4 |
| busy and done swapped in the status | 12 |
| Start taken under any select | 4 |
| Enable loaded under any select | 1 |
| The long ring on for enable 01 | 4 |
| Enable loaded during a count | 10 |
| `ena` not gating the short ring | 1 |

**Found on the way, by run and by review:**
- **tt2** (`src-tt2`, no reset gating):
  - The placer hung a `sg13g2_buf_1` on each tap, outside the loop, driving the divider's first
    flip-flop. `ring_period.sh` had counted it in the period, which corrected PR #225 before it
    merged.
  - The netlist simulation did not converge (Verilator: DIDNOTCONVERGE). Its registers start
    random, so a ring could be enabled before reset and never stop; hence the reset gating.
- **tt3** (`src-tt3`, the reset gating) converged.
- **The pre-PR review then found:**
  - the enable could change in the middle of a count, so one window could count a mix of two
    rings;
  - `ena` was ignored;
  - the netlist ran none of select 5.

  All three are fixed here. The tt3 netlist fails the new check that a load during a count is
  ignored (3 mismatches); tt4 passes it.

**tt4** (`tools/syn/ihp_sg13g2/tt_probe_flow.sh src-tt4 tt4`, the tree of this commit, 20 ns,
2026-12-20, kept as `asic-tt4-keep`).

Harness, clk, against tt1 (no rings) at the same corner:

| | tt4 | tt1 |
|---|---|---|
| Design area | 0.056 mm² (42 %) | 0.048 mm² |
| Setup / hold, typical | +13.85 / +0.26 ns | +14.06 / +0.25 ns |
| Setup / hold, fast | +14.58 / +0.175 ns | +14.71 / +0.17 ns |
| Setup / hold, slow | +11.61 / +0.41 ns | +11.84 / +0.40 ns |

The rings, from `ring_period.sh tt4 <corner>`:

| Corner | N = 51 | N = 101 | Stage, (T₂ − T₁) / 100 | Divider's first stage: setup / hold / pulse width |
|---|---|---|---|---|
| typ | 2.756 ns / 362.8 MHz | 5.326 ns / 187.8 MHz | 25.7 ps | +2.44 / +0.234 / +1.23 ns |
| fast | 1.925 ns / 519.5 MHz | 3.730 ns / 268.1 MHz | 18.1 ps | +1.71 / +0.155 / +0.88 ns |
| slow | 4.285 ns / 233.4 MHz | 8.255 ns / 121.1 MHz | 39.7 ps | +3.76 / +0.366 / +1.90 ns |

- Every loop cell is still `sg13g2_inv_1` or `sg13g2_nand2_1`.
- Each tap's net holds the last inverter, the NAND's B and one placer buffer.
- The short ring is 2.4 % slower here than alone (ring1, 371.8 MHz), from its placement. The
  stage delay from the difference moved by less than 0.5 %.
- At the fast corner the short ring gives 0.507 MHz after the divider, so the harness clock
  must be at least 2.03 MHz.
- The synchroniser's two flip-flops are 43 µm apart (Manhattan; 35 and 20 µm in tt2 and tt3).
  Their distance moves from run to run. It is a wire of picoseconds within a 100 ns cycle at
  10 MHz.

**The netlist through G3.** Two commands:
1. `tools/syn/ihp_sg13g2/gl_netlist.sh tt4 tt_probe`
2. `make -C hw tt_probe_gl GL=<netlist>`

The result is 0 mismatches over 323 375 steps from random register values. That covers every
earlier block's vectors and select 5's protocol with both rings off: enables 00 and 11, the
start, busy and done, a load during the count ignored, the views, and a count of 0.

The rings themselves are not run on the netlist: they are real cells and cannot oscillate in
Verilator. What the netlist shows of them is that the simulation converges with both rings
off; tt2's did not.

**Next.** R0-14 (b), the submission to a shuttle, is a risk point (non-negotiable 9): it waits
for the founder. Before it:
- the shuttle's top wrapper;
- if the founder wants it before a submission, a netlist simulation of a ring with delays
  (an event simulator, not Verilator).

## 2026-12-20 · probe · the whole after Q18 step 2 (θ and the search enable at the pins, #218): one placement closes, one misses by under 5 ps

**Runs.**
- `tq1_rx_all` and `tq2_rx_all`, started with `rx_all.sh`'s seed argument 2 and 1.
- The tree of #218's branch (`src-tq`), with detector A's threshold as a register input and the
  search enable at the pins of `rx_front`, `rx_top` and `rx_top_n`.
- `rx_all.sh`'s defaults (detector A's macros on the left edge, `rx_all_macros_edge2.tcl`),
  16 threads each.
- Kept as `asic-tq1_rx_all-keep` and `asic-tq2_rx_all-keep`.

| Run | Placement | Clock tree | Global route | Final, setup | Hold, typical | Fast corner: setup / hold | Placed area | Power |
|---|---|---|---|---|---|---|---|---|
| `rq1_rx_all` (before Q18, 2026-12-18) | −1.97 | −0.82 | −0.40 | +0.22 | +0.15 | +1.82 / +0.15 | 8.85 mm² | 1.05 W |
| `rq2_rx_all` | −2.65 | −0.96 | −0.20 | +0.10 | +0.02 | +1.62 / +0.08 | 8.83 mm² | 1.05 W |
| `tq1_rx_all` | −2.44 | −0.75 | −0.46 | **−0.00** (under 5 ps) | +0.19 | +1.72 / +0.12 | 9.18 mm² | 1.28 W |
| `tq2_rx_all` | −2.26 | −0.51 | −0.06 | **+0.31** | +0.23 | +1.66 / +0.14 | 8.90 mm² | 1.10 W |

- Hold and the fast corner are from `tools/syn/ihp_sg13g2/corner.sh <run> typ|fast` on the
  keep copies. `typ` reproduces the flow's final figures.
- Area is the placed design area, and power is the flow's final report (internal, switching,
  leakage at its defaults).

**Where the margin is.**
- **`tq1`'s only failing path:** the DC blocker's output `out_re[4]` → detector A's first
  product `a_re1[27]`, −0.00 ns. Its neighbours `a_re1[26:22]`, `an1[25]` and `a_im1[25]` are at
  +0.05 to +0.13.
  - This is the path class `rq1` already showed at +0.27 / +0.30 (`dc_block`'s output →
    `a_im1`, `an1`).
  - Q18's threshold register does not sit on it.
- **`tq2`'s worst path:** detector A's `l80_3` → `r5` (+0.31, as `rq2`'s +0.10). Next come the
  correlator's `q_im` → `g_im` (+0.40) and the Viterbi's metric (+0.41 to +0.43).
- **Hold at the fast corner:** `tq1` is +0.12 (the decision's correlator `ph1` → `t_a`), `tq2`
  is +0.14.
- **`tq1` repaired more** than the other three runs: 0.28 to 0.35 mm² more placed area and 0.18
  to 0.23 W more power.

**Reading.**
- Q18 step 2 costs nothing systematic. Against `rq1` and `rq2` the finals moved by −0.22 and
  +0.21 ns, inside the spread `tools/syn/README.md` records (the front's final slack moved by
  0.5 ns between seeds with the same logic), not a trend.
- But the whole's margin at 160 MHz is now set by `dc_block` → detector A's first stage, and
  one placement in two misses on it. The README already notes two seeds of four failing
  between `dc_block` and `det_a` at some corners.
- The README's rule asks a margin alone of 0.5 ns for a path that runs 0.2 to 1.2 ns slower in
  the whole.

**Next.** Detector A's first stage alone:
- the DC blocker's output into the products in the same cycle, so no latency change;
- fixed on the block alone (`front_blocks.sh`'s `det_a`, run by itself) to 0.5 ns or more;
- then the whole once more.

If that needs an input register (one cycle of latency on detector A's path), it becomes a
question to the founder.

## 2026-12-21 · probe · `dc_block`'s copy for the decision's history memory: detector A's input path +0.76 / +0.84; the whole +0.11 and −0.37, the tracker now the limit

**Why.** `tq1`'s only failing path (entry above, −0.00) was `dc_block`'s output → detector A's
first product.
- **Alone, detector A closes.** `da1_det_a` (main, alone, `front_blocks.sh`'s `det_a` with its
  memory wrappers) ends at +0.32 ns. Its worst path is the threshold's comparison `th3` → `f5`.
  The input → products path has +0.93.
- **In `tq1` the path carried a hold cell.** A `dlygate4sd3` of 0.58 ns sat on the trunk that
  `dc_block`'s `out_re[4]` shares with the decision's history memory. Hold repair put it there for
  the macro's `A_DIN` (hold time 0.47 ns). Without it the path would have had about +0.5.
- **The same appears in every seed-2 run.** Delay cells sit on 40 (`rq1`) and 58 (`tq1`) of the
  60 worst `dc_block` → detector A paths. The seed-1 runs (`rq2`, `tq2`) have 1 of 60.

**Change (RTL, behaviour unchanged).**
- `dc_block` registers its output twice. `out_h_re`/`out_h_im` feed `rx_decide` only (its history
  memory and the carries written with it); `out_re`/`out_im` feed detector A and the latch.
- The copy is reset and `out_re` is not, so synthesis cannot merge them. `dd1`'s netlist has 26
  copy flops beside the 13 of `out_re`.
- The reset shows only while `out_valid` is low, when nothing is written.

**Gates.**
- G3 with 0 mismatches: `det`, `latch`, `search`, `decide`, `decide_t1`, `front`, `rx_top`,
  `rx_top_n`.
- The mutant feeding the copy `y_im` for `y_re` fails `decide` (941 mismatches), `front` (131) and
  `rx_top` (304 584).

**Runs.**
- `dd1_rx_all` (seed argument 2) and `dd2_rx_all` (1), from `src-dd`, 16 threads each.
- `rx_all.sh`'s defaults.
- Kept as `asic-dd1_rx_all-keep` and `asic-dd2_rx_all-keep`.

| Run | Placement | Clock tree | Global route | Final, setup | Hold, typical | Fast corner: setup / hold | `dc_block` → detector A | Placed area | Power |
|---|---|---|---|---|---|---|---|---|---|
| `tq1_rx_all` (before) | −2.44 | −0.75 | −0.46 | −0.00 | +0.19 | +1.72 / +0.12 | −0.00 | 9.18 mm² | 1.28 W |
| `tq2_rx_all` (before) | −2.26 | −0.51 | −0.06 | +0.31 | +0.23 | +1.66 / +0.14 | +0.46 | 8.90 mm² | 1.10 W |
| `dd1_rx_all` | −2.51 | −0.48 | −0.73 | **−0.37** (TNS −1.92) | +0.25 | +1.49 / +0.16 | **+0.76** | 9.18 mm² | 1.21 W |
| `dd2_rx_all` | −2.70 | −0.44 | −0.06 | **+0.11** | +0.19 | +1.50 / +0.12 | **+0.84** | 9.17 mm² | 1.20 W |

**Reading.**
- **The change does what it was for.** `dc_block` → detector A gains 0.76 ns in the seed that
  failed and 0.38 ns in the other. Delay cells on those 60 paths: 1 of 60 in both runs, as in the
  seed-1 runs before.
- **The whole still misses in one seed of two.** The limit has moved to the tracker:
  - `dd1` fails on `rx_track`'s `mp` → `o_im`/`i_im` (−0.37 to −0.23).
  - About 3.4 ns of that path is buffers (`buf_1` 1.9 ns, `buf_2` 1.05 ns), with no hold cells:
    a long wire inside the tracker, not logic.
  - `rq2` had the tracker's output at +0.24, and `dd1`'s global route already listed it.
  - `dd2`'s limit is detector A's history → `s_re1` (+0.11).
- 160 MHz on this whole is at the edge in either seed. The README's rule (0.5 ns alone, the whole
  0.2 to 1.2 ns slower) is not met for the tracker.

**The tracker alone** (`trk1_rx_track`, the tree of `dd1`, `blocks.sh`'s `rx_track` with its
present file list, 4 threads; kept as `asic-trk1_rx_track-keep`): +0.65 ns. Its worst paths are
the same `mp` → `i_re`, `i_im`, `o_im` (+0.65 to +0.82), so the README's 0.5 ns alone holds.

**In the whole** the tracker's registers sit within about 0.5 mm of each other in both runs:
- `mp` at x 3648–4169 µm, `o_im` at x 3572–3887 µm in `dd1`; nearly the same in `dd2`.
- `mp`'s bits drive 8 to 21 loads in the netlist.

`dd2` closes those paths and `dd1` misses them by 0.37 ns on about the same placement: the
repair's choices of one run, not a structure.

**Where this leaves 160 MHz.**
- The whole has several paths whose margin alone is 0.3 to 0.65 ns: detector A's threshold
  comparison (+0.32), its history → `s_re1`, and the tracker (+0.65).
- In the whole each loses 0.2 to 1.2 ns, so any one of them can miss in a given seed.
- Fixing them one at a time costs a probe of about 10 hours each, and is not converging.
- The way forward is a question to the founder (Q30, 2026-12-21): keep chasing per path, add
  pipeline stages (latency, the model's schedule), or harden the blocks as macros.
- Placement regions are not an option in this flow: a test fence (an OpenDB region around the
  tracker alone, `global_placement`) was ignored, and 7212 of 12 347 fenced cells landed outside.

## 2026-12-22 · R0-08d · The whole's power grid: the flow's IR-drop figure is wrong, and what the LEF gives

ORFS's `6_report.log` has a static IR-drop report that this journal had not read. It gives a worst
drop on VDD of 40.9 % in `mh2_rx_all`, 22.7 % in `tq1`, 16.8 % in `tq2` and 19.9 % in `rq1`, with
an average near 0.02 %.

**Where.** In `mh2` 188 of 2.35 million supply nodes are below 1.0 V, in a few cell rows of
detector A's multipliers (x 880–1080 µm, y 3500–3610 µm).
- Every VDD row there has all its connections to the TopMetal1 stripes, 75.6 µm apart.
- No cell draws an unusual power. The rows are dense: 4 to 7 mW each over 200 µm, against 5.3 mW
  at the 99th percentile of all rows in the same columns.

**Why the figure is wrong.** The platform's `setRC.tcl` replaces the resistances the report uses:

| Layer | Used by the report | `sg13g2_tech.lef` |
|---|---|---|
| Metal1 | 1.367 Ω/sq | 0.135 Ω/sq |
| Via1 to Via4 | 2 Ω a cut | 20 Ω a cut |
| TopVia1 | 0.4 Ω a cut | 4 Ω a cut |

**With the LEF's values** (`tools/syn/ihp_sg13g2/ir_drop.sh <run>`; typical corner, VDD only,
the flow's default activity):

| Run | Worst drop, platform values | Worst drop, LEF values |
|---|---|---|
| `mh2_rx_all` | 40.9 % (491 mV; recomputed, equal to the flow's) | **6.1 %** (74 mV) |
| `tq1_rx_all` | 22.7 % | **4.3 %** (52 mV) |
| `tq2_rx_all` | 16.8 % | **3.1 %** (37 mV) |

**Not shown:** the current of `mh2`'s two hardened blocks, whose views have no internal power
(next entry: about 0.44 W more at the flow's default activity), so its row does not compare with the others; VSS, the other
corners, real activity, and dynamic drop. Timing here is at the full
1.20 V, so a cell in the worst rows is slower than its report says. The project has no budget for
the drop yet; one is needed before a tape-out of the whole.

## 2026-12-22 · R0-08d · Q30: the tracker and the Viterbi decoder as macros, and the clock tree

**Result:** the whole receiver with detector B and three hardened blocks, `mk7_rx_all`, meets setup at
160 MHz at the typical corner by **0.04 ns** (one run, one seed), hold +0.19 ns, no routing violation. It
is not clean: 8, 40 and 60 pins over the slew, load and fanout limits, one antenna violation, and the
slow corner fails (the end of this entry). Each block is hardened alone (`hard/block.sh`) and placed in the whole as macros (`HARD` in `rx_all.sh`). Setup in ns at the
typical corner, 160 MHz:

| Run | Clock tree options | Placement | Clock tree | Global route | Final, setup | Hold |
|---|---|---|---|---|---|---|
| `mh1_rx_all` | default | −2.95 | −0.67 | −0.48 | **−0.22** (30 endpoints) | −0.10 (1 endpoint) |
| `mh2_rx_all` | default | −2.60 | −0.51 | −0.79 | **−0.54** (30 endpoints) | +0.12 |
| `mh3_rx_all` | default | −3.58 | −0.68 | stopped | | |
| `mh5_rx_all` | macro groups of 2 within 500 µm | `mh3`'s | −0.66 | −0.58 | stopped in routing | |
| `mh7_rx_all` | the same, clustering exponent 2 | `mh4`'s, −3.03 | −0.27 | −0.52 | **−0.32** (30 endpoints) | +0.12 |

`mh1`, `mh2` and `mh7` have 0 routing violations, and all 30 endpoints of each are the tracker
macro's output into `u_cordic`'s input registers: the path #240 shortens (these three have the old
`cordic_iter`).

| | Instances | Pins over the slew / load / fanout limit |
|---|---|---|
| `mh1` | 12.39 mm² | 3 / 75 / 194 |
| `mh2` | 12.23 mm² | 1 / 47 / 203 |
| `mh7` | 12.21 mm² | 3 / 44 / 198 |

`mh1` and `mh2` have the first tries of the two blocks (`mt1`, `mv1`: 0.2 of the period left outside on
inputs and outputs), `mh3` to `mh7` the second (`mt2`, `mv2`, below).

`mh7`'s IR drop is 4.6 % (`ir_drop.sh`, without the hardened blocks' current, see below).

**Why: the macros' clock.** In `mh3` the clock reaches the tracker's pin at 4.38 ns and the
register that takes its output at 3.85 ns. TritonCTS puts up to four macros on one buffer, up to
3.8 mm apart, and repairs the long wires with more buffers. The clock tree alone on `mh3`'s
placement, before timing repair (`hard/cts_trial.tcl`):

| Macro groups | Clock at the tracker | Worst from the tracker | Worst from the Viterbi |
|---|---|---|---|
| default (4, 3 816 µm) | 4.42 ns | −0.87 | +0.19 |
| 2, 500 µm | 3.66 ns | **−0.11** | +0.68 |

In `mh5` that path is at −0.05 after global route. Groups of 1 within 50 µm crash OpenROAD.

**The clock tree can hang.** `fb1_rx_front` and `mh6_rx_all` (`mh5`'s options on `mh4`'s
placement) stood for over an hour in the macros' H-tree, which takes seconds. On `fb1`'s
placement only `-clustering_exponent 2` (default 4) got through; other group sizes, no sink
clustering, buffer distance, wire unit, obstruction awareness and the unbalance ratio did not.

**What limits `mh5` now** is `rx_symbol_n`'s `r4_re`/`r4_im` → `r5_m` and `sum_*`. About 2.6 ns
of the worst path is buffers on the wire from `r4_im`, and 16 small buffers in a row were added
by timing repair. Another repair does not help (`hard/repair_trial.tcl`, `mh3`'s placement,
clock tree and setup repair only):

| Repair | After repair | After legalising | TNS |
|---|---|---|---|
| default (reproduces `mh5`: −0.66, 481 buffers) | −0.66 | −0.81 | −17.7 |
| no buffer insertion | −1.00 | −1.00 | −19.2 |
| sizing first | −0.66 | −0.81 | −17.7 |
| default, clustering exponent 2 | −0.63 | −0.87 | −19.8 |

So the exponent alone did not help on `mh3`'s placement; `mh7` has another placement (one of each).

**`mh1`'s hold violation** is one pair of FFT registers with no logic between them
(`g_stage[4].q[32]` → `g_stage[5].pprev`), on different branches of the clock tree.

**A third block, and the tracker's outputs earlier.** `hard/block.sh` can now harden
`rx_symbol_n`, with its two SRAMs inside, and give chosen outputs a tighter budget
(`OUT_TIGHT="cr_*:0.7"`: the requests into the CORDIC). Alone, 160 MHz, typical corner, inputs at
0.3 and outputs at 0.5 of the period, 0.05 pF a pin:

| Block | Setup | Hold | Routing violations | Size | `cr_re` after the clock pin |
|---|---|---|---|---|---|
| `mt2_rx_track_n` (`mh3` to `mh7`) | +0.58 | +0.29 | 0 | 0.864 mm square | 2.05 ns |
| `mt3_rx_track_n`, `cr_*` at 0.7 | +0.27 | +0.29 | 0 | 0.864 mm square | 1.77 ns |
| `ms3_rx_symbol_n`, `cr_*` at 0.7 | +0.36 | +0.27 | 0 | 1.452 mm square | 1.53 ns |

`mv2_viterbi` (`mh3` on, inputs 0.3, outputs 0.5): setup +0.39, hold +0.29, 0 routing violations,
1.908 mm square, no pin over a limit.

The last column is the median of the Liberty arc's table, for comparing the blocks. `ms3` has 2 pins
over the slew limit, 6 over the load limit and 1 over the fanout limit; the trackers have none.

**A supply that did not reach the SRAMs.** The first try of the symbol block (`ms1`) looked fine in
timing, but at least 24 of the SRAMs' Metal4 supply pieces touched no stripe: they are 21 µm long
and the Metal5 stripes of a net were 40 µm apart. A block with SRAMs now has them 20 µm apart,
and `block.sh abstract` gives no views unless OpenROAD's grid check finds every shape connected.
`mt2` and `mv2`, whose views are older than that check, pass it too (run by hand, 2026-12-22).

**The whole with three macros**, `mk1_rx_all`: `mt3`, `mv2`, `ms3`, the shorter CORDIC input
(#240), the clock tree options above, seed 2. Its floorplan has 15 macros, none closer than 20 µm to
another, and both supplies whole. It was stopped after the clock tree at **−2.38 ns** (TNS −65):
- **The worst path is in the front**, `u_decide`'s `qb_im` → `m_b`: about 2.7 ns of it is two
  buffers and three long wires.
- **The likely cause: the macros in a row across the middle are a wall:** x 823 to 5 206 of the core's 6 011 µm. The
  middle 80 % of `u_decide`'s registers spread over 2.50 mm in y, against 1.20 mm in `mh7`.

So the blocks can also stand in a column on the right edge (`HARD_PLACE=column`), which leaves the
rest of the logic one region.

**The clock tree's size.** `-clustering_exponent 2` alone gives the register tree one H-tree level
more in some placements. One more level of register clustering (`-sink_clustering_levels 1`) takes
a third of the clock buffers off (31 and 36 %) and about 0.1 W; setup moves by +0.10 and −0.03 ns.
Clock tree synthesis alone, repeated on two kept placements (estimated wires, before
any timing repair, power by OpenROAD's default activity):

| Placement | Option | Clock buffers | Setup | Clock power | Total power |
|---|---|---|---|---|---|
| `fb1_rx_front` | without | 8 593 | −0.56 ns | 0.301 W | 0.833 W |
| | levels 1 | 5 459 | −0.46 ns | 0.196 W | 0.728 W |
| `mh3_rx_all` | without | 10 229 | −1.75 ns | 0.343 W | 1.11 W |
| | levels 1 | 7 036 | −1.78 ns | 0.252 W | 1.02 W |

The totals of `mh3` leave out its two hardened blocks (see below). The option is now in
`rx_all.sh`'s default with hardened blocks. `mk4_rx_all` (seed 2) and `mk5_rx_all`
(seed 1) are `mk1` with it and the column. Setup in ns:

| Run | Macros | Placement | Clock tree | of it, registers to registers |
|---|---|---|---|---|
| `mk1` | row | −3.89 | −2.38 | −2.38 |
| `mk4` | column | −1.93 | −1.90 | −0.70 (`rx_symbol_n` → `u_cordic`) |
| `mk5` | column | −1.96 | −1.93 | **−0.16** (the same path) |

Routed, both without routing violations, 13.5 and 13.6 mm² of placed cells and macros, typical
corner unless named:

| Run | Global route | Setup | Hold | Fast corner, hold | Over the slew / load limit | Clock buffers | IR drop |
|---|---|---|---|---|---|---|---|
| `mk4` | −0.20 | **−0.37** (TNS −5.0) | +0.20 | +0.15 | 0 / 32 pins | 6 805 | 4.4 % |
| `mk5` | −0.09 | **−0.32** (131 endpoints, TNS −11.6) | +0.14 | +0.09 | 9 / 44 pins | 7 312 | 3.1 % |

- **What fails in `mk5`:** 29 endpoints on the symbol block's request into the CORDIC (−0.32), and 102
  in groups whose worst path starts at the pin `rst_n` (−0.19 at worst), which the wrapper's new flip-flop removes in `mk7`.
- The IR drop leaves out the current of the three hardened blocks (0.50 W at the default activity, below).
- The slow corner fails as in every run so far: `mk4` −3.45 and `mk5` −3.36 ns.
- **The column is not better than `mh7` at the end** (−0.32, two macros, no symbol block): it removed
  the row's −2.38, and the third macro has not gained anything in setup yet.

**A wrong turn: the clock assumed at the pins.** After the clock tree the worst path of `mk4` and
`mk5` is a register to the output `rx_age`. The pins are constrained against clocks that arrive
2.0 ns after the port (`OUT_CLOCK_LATENCY`, `IN_CLOCK_LATENCY`), and the flow's report at that stage
has the registers' clock at 3.9 to 5.2 ns. So `mk6_rx_all` was `mk5`'s placement continued with 4.4 ns
(`recut.sh`, `IO_LATENCY`). That was a mistake: the wires at that stage are estimates, and the same
trees arrive much earlier once routed (setup's launch / capture in `report_clock_skew`, ns):

| Run | After the clock tree | After global route | Final |
|---|---|---|---|
| `mk5` | 5.18 / 3.91 | 2.75 / 2.15 | 2.78 / 1.97 |
| `mk6` | 5.18 / 3.91 | 2.75 / 2.15 | stopped |
| `mh7` | 4.80 / 3.51 | 3.06 / 2.16 | 3.25 / 2.24 |

`mk6` ended global route at −0.88 ns with 773 failing endpoints and TNS −135 (`mk5`: −0.09 ns, 10 endpoints, TNS −0.48), and was
stopped. Its worst path starts at the pin `rst_n` at 4.40 ns and ends at a register whose clock comes
at 2.49: about 1.9 ns of it is the assumption. The 2.0 ns stays; the `rx_age` figure after the clock
tree is false, and goes away after global route.

**The reset gets a flip-flop** in the probe's wrapper (`rx_all.sv`), as a chip would give it:
synthesis folds the synchronous reset into the logic, so the pin's path runs through about twenty
gates of the blocks. `mk7_rx_all` has it with everything else: main a1f90d2 (detector B, #242's age
register), the macros in the column, the smaller clock tree, 2.0 ns for the pins and, before the
tree, for the registers' clock (`CORE_CLOCK_LATENCY`), seed 1.

**`mk7`, final.** Setup in ns, typical corner unless named:

| Placement | Clock tree | Global route | Final | Hold | Fast corner, setup / hold | Slow corner, setup |
|---|---|---|---|---|---|---|
| −0.41 | −0.34 | −0.10 | **+0.04** | +0.19 | +1.54 / +0.12 | −3.48 |

- 0 routing violations, 1 antenna violation left; 13.86 mm² of placed cells and macros, 7 409 clock buffers, 0.869 W (default activity, without the hardened blocks),
  IR drop 2.17 % of VDD, without the hardened blocks' current.
- Not clean: 8 pins over the slew limit, 40 over the load limit, 60 over the fanout limit.
- +0.04 ns is no margin: a second seed has not been run, and `mk4` and `mk5` differ from each other by 0.05.
  `mk7` differs from them by detector B, `rx_age`'s register, the reset's flip-flop and the clock
  latency assumed in placement together, so what each gave is not separated.
- **The corners do not cover the hardened blocks' pins,** in `mk4` and `mk5` above as well: the blocks have a
  typical Liberty view only, and `corner.sh` reads the cells' and the SRAMs'. Paths into and out of them
  are timed at the typical corner alone.
- Command, on the build server, with a1f90d2 as the source tree and this branch's scripts: `HARD="rx_track_n:mt3
  viterbi:mv2 rx_symbol_n:ms3" HARD_PLACE=column CORE_CLOCK_LATENCY=2.0 rx_all.sh mk7 <source> 1`.

**Power and IR drop leave the hardened blocks out.** Their Liberty views, as OpenROAD writes them,
have no internal power, so the whole's report counts next to nothing for them (0.013 W for all
macros). Alone the Viterbi decoder is 0.394 W, the tracker 0.050 and the symbol block 0.053, all at the flow's
default activity, which is too high for the decoder: 0.22 W from its own switching (`viterbi.md`,
2026-12-22). For comparing totals at the default activity only,
`mh1`, `mh2` and `mh7` are about 1.55, 1.44 and 1.44 W, not 1.11, 1.00 and 1.00, and their IR drop is
too low by those blocks' current: neither compares with `tq1` and `tq2`.

## 2026-12-22 · R0-08d · Clock gates in the whole receiver

*`mg1_rx_all`'s final is in the entry of 2026-12-23 below; `mg2_rx_all`'s (seed 2) in the one after.* What the gates do and what they
save in the front and in the Viterbi decoder: `rx_front.md` and `viterbi.md` of this date. It is a trial in the
probe; how the chip gates its clock was open (Q33; decided since, ADR 0004's amendment). `clock_gate/synth.sh`,
groups of at least 8 flip-flops, no RTL change, `mk7`'s set-up (above):

| Netlist | Clock gates | Synthesised area, before → after |
|---|---|---|
| The whole without its three hardened blocks | 272 | 14.47 → 13.38 mm² |
| Viterbi decoder | 6 | 1.403 → 1.251 mm² |
| Tracker | 30 | 0.275 → 0.251 mm² |
| Symbol block | 15 | 0.806 → 0.797 mm² (not used: 1 %) |

**The gated netlists against the golden vectors,** no delays (`clock_gate/g3.sh`). With one
netlist's gates held open the test must fail, which shows that it sees some of them, not each:

| Netlist | `g3.sh` | Result | Gates held open |
|---|---|---|---|
| The whole with the four netlists above | `rx_top` | 21 runs, 85 976 samples, 2 498 events, 0 mismatches | one netlist at a time: 408 142 (the whole), 401 966 (Viterbi), 9 010 (tracker), 382 652 (symbol block) mismatches |
| Viterbi decoder | `viterbi` | 147 blocks, 44 837 bits, 0 mismatches | 16 384 mismatches |
| Tracker (one transmitter) | `rx_track` | 20 923 symbols, 0 mismatches | stopped by an assertion of `div_serial.sv` |

The test of the whole had the gated symbol block; `mg1` and `mg2` place the ungated one, `ms3`.

**The blocks hardened again,** 160 MHz, typical corner, 0 pins over the slew and load limits:

| Block | Setup | Hold | Area of cells |
|---|---|---|---|
| `mv2_viterbi` → `mv3`, gated | +0.39 → +0.13 | +0.29 → +0.22 | 0.946 → 0.836 mm² |
| `mt3_rx_track_n` → `mt4`, gated | +0.27 → +0.15 | +0.29 → +0.28 | 0.283 → 0.267 mm² |

Commands (RTL of a1f90d2; the blocks' trees are older, with the same files for these blocks): `clock_gate/synth.sh
<run> <top> 8 <out>` on `mk7_rx_all`, `mv2_viterbi`, `mt3_rx_track_n` and
`ms3_rx_symbol_n`; each block's own set-up again with `SYNTH_NETLIST_FILES=/work/gated.v`, then `hard/block.sh
abstract`; `mg1` is `mk7`'s set-up with the two new views and the whole's `gated.v`, `mg2` the same with seed 2.

## 2026-12-22 · R0-08d · The CORDIC's input stage without its two negations (0.71 ns)

**Why.** With the tracker and the Viterbi decoder as macros (Q30), the whole receiver failed in
`mh1_rx_all` (−0.22 ns) and `mh2_rx_all` (−0.54 ns) on the tracker's request into `u_cordic`'s
`x` and `y`, 30 endpoints in both (`6_finish.rpt` of the kept runs `asic-mh1_rx_all-keep` and
`asic-mh2_rx_all-keep` on the build server; seeds, set-up and the other figures come with the
macros' own entry, branch `r0-08d-hard`). After the tracker's output that edge holds `cordic_share`'s
multiplexer and `cordic_iter`'s block normalisation: |re| and |im| (two 35-bit negations), the
leading one of their OR, and the shift.

**What changed.** No bit and no cycle:
- `cordic_iter` takes the length from the ones' complement. For a negative v, ~v = |v| − 1 has
  |v|'s length unless |v| = 2^k; then ~v is k ones, and the operands move one more place right.
- `cordic_share` chooses the operands by `a_valid`, not `a_take`, so the CORDIC's `busy` is not on
  their path. They differ only without `c_valid`, when the CORDIC does not read them.

**Evidence**

| Check | Result |
|---|---|
| SAT proof over every input, old against new (`tools/syn/ihp_sg13g2/cordic_norm_eq.sh`) | proved; a variant without the short case is refused |
| `make -C hw cordic_iter`, `cordic_arb` | 6 196 cases, 2 951 + 3 038 angles, 0 mismatches |
| The normalisation alone, Yosys and ABC, typical corner, no wires | 3.35 → **2.64 ns**, 11 647 → 12 265 µm² |

| Mutant | Mismatches |
|---|---|
| the short case dropped for re | 61 |
| im's ones not tested | 732 |
| −1 not short | 5 |
| re's sign not tested | 2 |
| zero taken from the ones' complement | 16 |
| `cordic_share` with im's operands exchanged (`make -C hw rx_track`) | 83 109 |

**Not shown yet:** the gain in the placed whole. The other users of `cordic_iter`, the front's
two and the silicon probe's harness, get the same change; results of placed runs above are with
the old one.

## 2026-12-22 · R0-14 (b): the Tiny Tapeout submission package (prepared, not submitted)

**Status.** A risk point (fab): nothing is submitted, and no submission repository exists. The
founder decided on 2026-12-21 (Q29) to prepare it and approved this package on 2026-12-22.
Submitting needs an explicit go for a named shuttle and its cost.

**Finding: the open IHP shuttle is on another process variant.** Read on 2026-12-22 from Tiny
Tapeout's public repositories:

| Shuttle | PDK (its `config.yaml`) | Closes |
|---|---|---|
| TTIHP26b | `ihp-sg13g2` | 2026-09-21, closed |
| TTIHP27a | `ihp-sg13cmos5l` | 2027-03-08 |

Tiny Tapeout's chips page lists no later IHP shuttle. Every result of this probe so far is on
SG13G2.
- **The standard cells' timing is the same.** The liberty files of the two libraries are equal,
  apart from the library's name, at the three corners used here (typ 1.20 V 25 °C, fast 1.32 V
  −40 °C, slow 1.08 V 125 °C; IHP-Open-PDK's default branch). So the rings on TTIHP27a test the
  same cell models that R5 would use.
- **The metal is not.** The technology LEF has five routing layers (Metal1 to Metal4, TopMetal1)
  against seven, and the shuttle's tools let a tile route on fewer: up to Metal4 (four layers)
  on SG13CMOS5L, up to TopMetal1 (six) on SG13G2. Wires and the routed result differ, so tt4's figures (area, slack, the rings'
  363/188 MHz with wires) do not carry over and need a run on that PDK.

**The package.**
- **Top:** `hw/asic/tt/tt_um_nestua_radio_probe.sv`, the shuttle's name and ports around
  `tt_probe`. `make -C hw tt_probe` now drives the vectors through it.
- **Rings:** `ring_osc.sv` takes SG13CMOS5L's cell names with `TT_SG13CMOS5L` defined. Lint
  reads both.
- **`hw/asic/tt/submission/`:** `info.yaml` (24 pins, 10 MHz, 2x2 tiles) and the datasheet page.
  2x2 is 0.132 mm² of die for tt4's 0.056 mm² of cells, 43 %; 3x1 would be 57 %.
- **`tools/tt_submission.sh`:** puts the tree together on a checkout of the shuttle's template,
  for either PDK. No template file is kept here. It adds `USE_SLANG` (the package imports) and
  the cell define to the shuttle's configuration. `--check` tests the package alone and runs
  first in `make -C hw tt_probe`.

**Evidence** (this branch on 7d03dd9):
- `make -C hw tt_probe`: 0 mismatches through the new top (692 282 bits, 7 ring counts).
- `make -C hw lint` is clean with both cell sets.
- Both trees were assembled from `ttihp-verilog-template` at 3b87b05; their `config.json` parses.

| Mutant | Result |
|---|---|
| wrapper: `ui_in[2]` and `[3]` swapped | 85 348 mismatches |
| wrapper: `ena` tied high | 1 mismatch |
| wrapper: `uio_in` rotated | 70 022 mismatches |
| wrapper: `uo_out[0]` and `[1]` swapped | 56 984 mismatches |
| `info.yaml`: another top; the top not the first source; a source missing; a pin missing; size 2x3; a clock that is no integer | each refused by `--check` |

**Not shown yet:**
- **The shuttle's own flow and precheck.** LibreLane has not run on this design: the results
  above are from ORFS on SG13G2. What to look at there: the rings' loops kept as instanced
  (`ring_period.sh`'s check) and no buffer inside them.
- **The netlist LibreLane makes** has not been through the gate below: there is none yet.
- **The price.** Tiny Tapeout gives it only in its calculator, which I could not read.

**The pre-PR review found two errors that would have stopped the shuttle's workflow**, both by
running its tools (tt-support-tools, Yosys 0.72's slang) on the assembled tree. Both are fixed,
and the reviewer's trial of the same two fixes passed:
- The shuttle's port check reads the sources with plain Yosys, first file first, and stopped at
  `cordic_iter.sv`'s package import. The top is now the first source, and `--check` requires it.
- `tt_probe.sv` used `m_busy` above its declaration. ORFS's slang took it in tt4; stock slang
  does not. The declaration moved up; the logic is unchanged.

**The gate for the shuttle's netlist** (2026-12-22, later). `make -C hw tt_probe_gl` now takes the
top as `GL_TOP`, and `tools/syn/ihp_sg13g2/gl_file.sh` turns any flow's netlist and its PDK's
Liberty into the plain-gate file it reads. After a LibreLane run (and `ring_check.py`, below):
1. `gl_file.sh <netlist without power pins> tt_um_nestua_radio_probe <typical Liberty> $PWD/gl.v`
2. `make -C hw tt_probe_gl GL=$PWD/gl.v GL_TOP=tt_um_nestua_radio_probe`

*Tried on a stand-in*, since LibreLane has not run: the submission's sources with
`TT_SG13CMOS5L`, mapped by ORFS's Yosys and flattened (3 060 cells). The Liberty was SG13G2's
typical one with its cells renamed to SG13CMOS5L's (the tables are equal, see above).
- **0 mismatches** over 692 282 bits and 323 375 steps, from random register values.
- `tt4`'s netlist of `tt_probe` still passes with the default top (0 mismatches).
- The stand-in has no placement, clock tree or routing, and its names are Yosys's. LibreLane's
  file may need a change in the script.

| Mutant of the stand-in's plain-gate netlist | Result |
|---|---|
| AND turned OR, at 1/10, 3/10, 5/10, 7/10 and 9/10 of its 2 644 plain AND assignments | 8 654, 2 497, 4 437, 722 and 4 014 mismatches |
| `uo_out[0]` and `[1]` exchanged | 56 976 mismatches |
| a cell the Liberty does not have (in the mapped netlist) | refused by `gl_file.sh` |

**What this gate does not see: the rings.** They are off in the netlist simulation, so a netlist
whose rings cannot run passes. The pre-PR review showed it with three mutants, each 0 mismatches:
- `ena` removed from both rings' enables (the RTL gate catches this one);
- both enables tied low;
- both loops' NAND tied low.

**So the rings have their own check**, `tools/syn/ihp_sg13g2/ring_check.py <netlist> 51 101`, on the
mapped netlist (before `gl_file.sh`):
- the netlist's combinational loops are exactly the two rings, of 51 and 101 cells;
- each is one `nand2_1` and otherwise `inv_1`, so a buffer or a resized cell inside is refused;
- each ring's enable is no constant, and `ena` low forces it low.

It accepts the stand-in (3 060 cells) and `tt4`'s routed netlist (12 599 cells with fill). Six
mutants of each, on the short ring, are all refused: enable tied low, tied high, taken from
`rst_n`; an inverter resized; an inverter made a buffer; `ena` replaced by `rst_n` in the logic.

*Not covered:* an enable that the logic holds low for ever without being a constant, and the
divider behind the ring. Timing of the loop is `ring_period.sh`'s.

## 2026-12-23 · R0-08d · The whole receiver with clock gates, routed: setup +0.15 ns, but three flip-flops miss hold at the slow corner (`mg1`)

`mg1_rx_all` (set-up in the entry "Clock gates in the whole receiver", 2026-12-22) against `mk7`, the
same without gates. Seed 1, 160 MHz, wires extracted, ns; the corners leave out the paths at the
hardened blocks' pins in both:

| Run | Placement | Clock tree | Global route | **Final** | Hold typ | Fast, setup / hold | Slow, setup / hold inside |
|---|---|---|---|---|---|---|---|
| `mk7` | −0.41 | −0.34 | −0.10 | +0.04 | +0.19 | +1.54 / +0.12 | −3.48 / +0.31 |
| **`mg1`** | −0.50 | −1.05 | +0.12 | **+0.15** | 0.00 | +1.50 / +0.02 | −3.27 / **−0.08** |

| Run | DRC | Slew / load / fanout | Clock buffers | Cells and macros | Power, default activity, without the hardened blocks | IR drop, the same |
|---|---|---|---|---|---|---|
| `mk7` | 0 | 8 / 40 / 60 | 7 409 | 13.86 mm² | 0.869 W | 2.17 % |
| **`mg1`** | 0 | 9 / 48 / 82 | 8 611 | 13.19 mm² | 0.668 W | 4.62 % |

- **It does not pass ADR 0004's fifth condition** (a gated layout meets hold at three corners). At the slow
  corner 3 of the 5 000 worst endpoints fail, all on one bus: `u_front.u_latch.l_re/l_im` to
  `u_front.u_cordic.ar/ai`, the pair that failed in `fg1`. The latch sits behind a clock gate and the
  CORDIC's input stage behind another branch: 0.39 ns apart there, with no logic between the two.
  `mk7` has none.
- **The remedy is known from the front alone:** `HOLD_SLACK_MARGIN` 0.5 (`fg3`, `rx_front.md`, 2026-12-23)
  left 0.55 ns there. `mg1` had 0.3. `mg3_rx_all`, `mg1` with 0.5, is in the flow.
- The slow corner's worst hold over all paths, −0.83 ns, is at an input (`search_b_en`): the
  constraint's clock latency for the pins is a fixed 2 ns, the tree's is 5.7 there.
- Setup: +0.15 ns is one seed. The worst path is the tracker's request into the CORDIC, as in `mh1` and `mh2`
  (in `mk7` the symbol block's). One antenna violation is left, as in `mk7`. At the clock tree's stage the −1.05 ns was at the output pins only.
- The default activity is too high (2.6 times the recorded one in the front), and the gates save
  most where little moves, so 0.869 against 0.668 W is not the saving. The whole's power from
  recorded switching is not measured.
- The IR drop (`ir_drop.sh`) is twice `mk7`'s at less power: the default activity's doing, see the entry
  on `mg2` of the same day.
- Commands: `probe_run.sh paths mg1_rx_all final`, `corner.sh mg1 typ|fast|slow`, `ir_drop.sh mg1_rx_all`.
  The endpoints were counted with `corner.sh`'s set-up and `find_timing_paths -path_delay min`.

## 2026-12-23 · R0-08d · Power of the whole receiver from recorded switching: 0.43 W in a 54 Mb/s packet, 0.85 without clock gates

**What is measured.** The routed netlist of `mg1_rx_all` and those of the three hardened blocks placed in it
(`mt4` tracker, `mv3` Viterbi decoder, `ms3` symbol block: the typical Liberty views in `mg1` are theirs,
byte for byte), joined pin by pin into one simulation (`switching/join.py`), every cell and wire
with its own extracted delay, 160 MHz, typical corner, 20 MS/s. The packets are the G3 gate's: runs of
`hw/vectors/rx_top.txt` cycle for cycle, the outputs compared with the golden model. In the other two
modes nothing may come out. `mk7_rx_all`, the same receiver without clock gates (blocks `mt3`, `mv2`, `ms3`), measured the same way.

| Mode | What runs | Output values checked, `mg1` | Wrong, `mg1` and `mk7` |
|---|---|---|---|
| `rate7` | the packet at 54 Mb/s, counted from the acquisition to `rx_end` | 54 214 (3 454 ones) | 0 |
| `rate0` | the packet at 6 Mb/s, the same | 85 724 (9 719 ones) | 0 |
| `noise` | 1 200 samples of noise, both detectors searching | 48 000, all 0 | 0 |
| `off` | the clock, no samples | 48 000, all 0 | 0 |

**Power, W** (SRAMs by their accesses, see below):

| Mode | `mg1` without the three blocks | Tracker | Viterbi | Symbol block | **`mg1`, sum** | of it flip-flops and clock tree | **`mk7`, no gates** |
|---|---|---|---|---|---|---|---|
| `rate7` | 0.317 | 0.005 | 0.073 | 0.035 | **0.43** | 0.32 | 0.85 |
| `rate0` | 0.310 | 0.005 | 0.014 | 0.031 | **0.36** | 0.28 | 0.80 |
| `noise` | 0.284 | 0.005 | 0.006 | 0.025 | **0.32** | 0.26 | 0.76 |
| `off` | 0.196 | 0.005 | 0.006 | 0.025 | **0.23** | 0.23 | 0.68 |

- **The gates halve the packet's power and take 58 % off the search's.** One layout each.
- **The clock is still the bill:** 0.23 W with nothing to do. Of the 31 754 flip-flops outside the
  blocks 7 781 have no clock gate, a third of them in `u_front.u_decide` (2 562), then the hand-off (1 110),
  `u_corr` (899) and `u_det` (832).
- **The symbol block costs 25 mW doing nothing**, because it stands there ungated: its gated netlist saved 1 %
  of area, and that was the reason not to use it (entry of 2026-12-22). For power that was the
  wrong measure. The gated netlist passed G3 then; `ms4_rx_symbol_n` hardens it.
- The flow's default activity gives 0.89 W for `mg1`, twice the packet's, and 1.37 W for `mk7`: totals from it
  (all entries above) are not the chip's power.
- **SRAMs:** OpenSTA's figure is several times too low, because it multiplies the probabilities of enable pins that are
  one signal (`rx_front.md`, 2026-12-22). `sram_power.py` takes the Liberty's energy of an access times the recorded
  accesses: 12.1 mW in `rate7`, 9.1 in `rate0`, 5.3 in `noise`, instead of 2.1, 1.3 and 0.8. The table has the former.
- *Not in it:* the wires driven by SRAMs and hardened blocks, whose Liberty views give them no switching power
  (0.1 mW in `rate7`, from the SPEF's capacitances and the recorded toggles). The blocks' clock is ideal, their
  outputs' load the 0.05 pF of their own constraint. One packet each, typical silicon at 1.2 V and 25 °C.
  Receiver baseband only: no ADC, no radio, no transmitter, no MAC. `mg1` still misses hold at the slow corner (entry
  above), so this is not the final layout.
- **The check bites.** With two of the decoder's input bits exchanged in the joined netlist (`in_a[7]`, `in_b[7]`), `rate7`
  gives 2 799 wrong outputs; with the symbol block's `cr_take` or the tracker's `ca_valid` tied low, 647 each.
  The decoder alone (`steady`, 2026-12-22) through the changed `gates.py` and `esim.cpp` gives the same activity file byte for byte.
- `power.sh` now refuses a report in which more pins lack a recorded activity than the design has
  ports (before: a thousandth of all pins); here they are equal, 139, 502, 24 and 486.
- `mk7` was run with the scripts before the review of this entry (the last cycle not compared, no delay on the
  wire from a block's last cell to its pin, at most 0.2 ns); `mg1` gave the same power to three digits before and after.
- Command, on the build server, `R` its root: `HARD="rx_track_n=<mt4's results> viterbi=<mv3's>
  rx_symbol_n=<ms3's>" HARD_LIBS=$R/asic-mg1_rx_all/macros MACROS=<the SRAMs' views> power.sh
  $R/asic-mg1_rx_all-keep/results rx_all rx_all_stim.py rate7 rate0 noise off`; about 25 minutes.

## 2026-12-23 · R0-08d · Idle pipelines hold their registers: 3 726 more flip-flops behind clock gates

**Why.** Of the 31 754 flip-flops of `mg1_rx_all` outside its hardened blocks 7 781 had no clock gate, and most of
them did not change once in noise (recorded switching): pipeline registers written in every cycle, whose valid
bits alone say whether the data mean anything. The synthesis can gate only what has an enable.

**What changed.** No bit and no cycle of any output with its valid. Each stage's data registers take a new value only
with that stage's valid, in `ltf_corr1.sv` (the decision's correlator), `fft64.sv` (input, twiddle, product and
butterfly registers), `rx_hand_slice.sv` (the rotator; the control's `v0` to `v3` are new inputs) and `dc_estimate.sv`
(products and sums, from `start` until the estimate is out). `rx_decide.sv`: the decision's own arithmetic holds while no decision is
in hand (`busy`). `fft64.sv`: stage 0's twiddle, 1 for every label, is no
longer a register. Between valids these outputs now hold their last value.

**The whole receiver without its hardened blocks,** `clock_gate/synth.sh` with groups of at least 8, `mk7`'s set-up:

| RTL | Clock gates | Flip-flops behind them | On the free clock | Synthesised area |
|---|---|---|---|---|
| a1f90d2 (`mg1`'s) | 272 | 23 973 | 7 781 | 13.38 mm² |
| the pipelines | 289 | 26 942 | 4 812 | 13.29 mm² |
| and `rx_decide`'s own registers | 290 | 27 699 | **4 055** | 13.32 mm² |

**G3,** the golden vectors unchanged: `fft64`, `decide`, `decide_t1`, `front`, `dc_estimate`, `handoff`, `handoff_n`,
`handoff_forced`, `rx_data`, `rx_data_n`, `rx_top`, `rx_top_n`: 0 mismatches.

**Mutants:** fourteen, each with one enable taken from the stage before or after it, without `start`, or (three, in `rx_decide`) from
a signal that covers only part of the decision. Thirteen are refused by the block's own
gate. The fourteenth, the FFT's twiddle register enabled a stage early, passes, and is no error: the twiddle
depends only on label bits that stay the same from the first half of a group, which is not multiplied, into the second.

**The gated netlist** of the whole (290 gates) with the three gated blocks of 2026-12-22 passes G3 without delays
(`clock_gate/g3.sh rx_top`): 21 runs, 85 976 samples, 2 498 events, 0 mismatches. With its gates held open: 408 142.

**An independent review** ran the old and the new modules side by side on random stimulus (gaps, drops, resets, restarts;
6 seeds of 3 million cycles): no difference in any valid output. It was before `rx_decide`'s change, which has the gates and mutants above only.

*Not measured yet:* the power and the timing of a layout. The latest enable is `dc_estimate`'s, from the hand-off's
`est_start` (an 8-bit compare): the first clock gate to look at. Left on the free clock, among others:
the detectors 974, the search's correlator `ltf_corr` 923 (working in every sample; but a sample comes every 8 clocks, so the
detectors' stages stand still in seven of them: see "Registers held between samples"), the channel 411, the two oscillators 334, the front's CORDIC 138; the rest is control.

## 2026-12-23 · R0-08d · A second seed of the gated whole meets hold at three corners (`mg2`); the symbol block with clock gates; the IR drop was the default activity's

**`mg2_rx_all`** is `mg1` with placement seed 2 (the RTL before the idle pipelines). 160 MHz, wires extracted, ns; the
corners leave out the paths at the hardened blocks' pins:

| Run | Placement | Clock tree | Global route | **Final** | Hold typ | Fast, setup / hold inside | Slow, setup / hold inside |
|---|---|---|---|---|---|---|---|
| `mg1` | −0.50 | −1.05 | +0.12 | +0.15 | 0.00 | +1.50 / +0.02 | −3.27 / −0.08 |
| **`mg2`** | −0.51 | −1.07 | +0.02 | **+0.07** | +0.15 | +1.34 / +0.08 | −3.35 / **+0.25** |

- **Between its flip-flops it meets hold at the three corners,** the fifth condition of ADR 0004, with the same `HOLD_SLACK_MARGIN` of 0.3 that
  failed in `mg1`: none of the 5 000 worst endpoints between flip-flops fails. (Over all paths the slow corner has −0.83 ns at an input, `theta[8]`: the constraint's fixed latency for the pins, as in `mg1`.) One seed of two, so 0.3 is not
  enough to rely on; `mg3` (seed 1, 0.5) is in the flow. Setup at the slow corner fails, as in every run of the whole.
- Slew / load / fanout violations 9 / 42 / 88, 8 626 clock buffers, 13.19 mm². The worst path is the input `in_im` into the DC
  blocker, the next one inside is the CORDIC's (+0.19).

**`ms4_rx_symbol_n`,** the symbol block alone with clock gates and a hold margin of 0.5: setup +0.22 ns (typical), hold between
flip-flops +0.44 typical, +0.29 fast, +0.69 slow, 0.802 mm². It takes `ms3`'s place in the next whole.

**The IR drop with the default activity is not the grid's** (`ir_drop.sh`: `mk7` 2.17 %, `mg1` 4.62, `mg2` 3.74). With the
voltage of every cell written, the 99 cells of `mg1` above 4 % all lie on one supply rail; the 50 that are not
fillers belong to two adders of detector A (`u_a_im1` 44, `u_a_re1` 6). By the activity given to `report_power`:

| Activity | `u_a_re1` | `u_a_im1` | The whole, without the hardened blocks' inside | Worst drop on VDD |
|---|---|---|---|---|
| `mg1`, default | 54.5 mW | 51.4 mW | 0.668 W | 4.62 % |
| `mg1`, recorded, 54 Mb/s packet | 0.35 | 0.36 | 0.308 W | **0.19 %** |
| `mg1`, recorded, noise | not read | not read | 0.279 W | 0.19 % |
| `mk7`, default | 7.7 | 10.7 | 0.869 W | 2.17 % |
| `mk7`, recorded, 54 Mb/s packet | not read | not read | 0.640 W | 0.19 % |

- The default activity is propagated through the logic by estimate; in these adders it gives about 150 times the recorded
  power, and in `mk7` five to seven times less than in `mg1`. So drops from the default activity do not
  compare two layouts. `mg2` has no recorded activity, so for it this is by analogy.
- **What 0.19 % leaves out,** so it is no verdict on the supply: the way from the pads (the supply pins of the
  layout are all 156 stripes of the top two metals, ideal along their whole length, so only the drop below them is
  counted), VSS, the current of the hardened blocks' inside, most of the SRAMs' (OpenSTA under-reports them, see the
  entry on the whole's power), the package, and any dynamic drop. Static, typical corner.
- `ir_drop.sh` takes the recorded activity now, and refuses a file that leaves more than 1 % of the pins without one
  (tested: `mg1`'s own file leaves 139 of 1 394 510 and passes, `mk7`'s leaves 382 051 and is refused).
- Commands: `probe_run.sh status mg2_rx_all`; `corner.sh mg2 typ|fast|slow`, `corner.sh ms4 typ|fast|slow rx_symbol_n`;
  the endpoints counted as for `mg1`; `ir_drop.sh mg2_rx_all`; `SAIF=<power.sh's rate7.saif> ir_drop.sh mg1_rx_all`.

## 2026-12-23 · R0-08d · Registers held between samples: 1 787 more flip-flops behind clock gates

**Why.** After the idle pipelines 4 055 flip-flops of the whole (without its hardened blocks) were on the free clock. The largest
groups after the search's correlator were stages that work for one clock a sample, and a sample comes every 8 clocks at the fewest.

**What changed.** As before: data registers take a new value only with their stage's valid; no bit and no cycle of an output
with its valid. `det_a.sv` and `det_b.sv` (stages 1 to 4), `nco.sv`, `cordic_arb.sv` (each requester's operands with its
request), `rx_chan_slice.sv` (the controller's valids `s0_v` to `s3_v` are new inputs), `rx_channel_n.sv` (the multiplier, from
`QUOT`'s first clock until the constants are made), `rx_handoff_n.sv` (the rotator's phase and table).
`tb_det_ge.cpp` writes stage 2's registers itself, so it now writes their valid too; it failed until it did.

**The whole receiver without its hardened blocks,** `clock_gate/synth.sh`, groups of at least 8, `mk7`'s set-up:

| RTL | Clock gates | Flip-flops behind them | On the free clock | Synthesised area |
|---|---|---|---|---|
| a1f90d2 (`mg1`'s) | 272 | 23 973 | 7 781 | 13.38 mm² |
| 0abf083 (the idle pipelines, `is1`'s) | 290 | 27 699 | 4 055 | 13.32 mm² |
| **this change** | 308 | 29 507 | **2 268** | 13.31 mm² |

**G3,** the golden vectors unchanged, 0 mismatches: `nco`, `cordic_arb`, `det`, `det_y`, `det_b`, `det_ge`, `latch`, `search`, `front`,
`handoff`, `handoff_n`, `handoff_forced`, `rx_channel`, `rx_channel_n`, `rx_data_n`, `rx_top`, `rx_top_n`.

**Mutants:** 24, each with one enable taken from another stage, the other requester or a shorter span: all refused by the block's own
gate. Two more in `rx_decide` (its last stage held one clock too long at either of its last two strobes) are refused by `decide`.

**The gated netlist** of the whole with the three gated blocks of 2026-12-22 passes G3 without delays (`clock_gate/g3.sh rx_top`):
21 runs, 85 976 samples, 2 498 events, 0 mismatches. With its gates held open: 408 142.

**An independent review** ran the old and the new RTL side by side with random data in every cycle without a valid, `rx_decide` included this
time: each block alone (5 to 20 million cycles), `rx_front` over 30 million cycles with 2 237 acquisitions, `rx_top_n` over 12 million: no
difference in any valid output. Not run: several chains on one transmitter in `rx_channel_n`, detection runs of 3 and 5, a window advance of 4 and 8
(the last three are in `search`'s and `front`'s own gates).

*Not measured yet:* power and timing of a layout; `is1` (in the flow) has the RTL before this. Left on the free clock: `ltf_corr` 923 (it
works in all 8 clocks), the hand-off 220 and more, and registers with both a reset and an enable (detector A's running sums, the
oscillators' phases), which the tool leaves without a gate.

## 2026-12-23 · R0-08d · The search correlator stands still outside a search

**Why.** ADR 0008 (decision 4's consequences) has the correlators' arithmetic enabled only while a search is open; the
RTL ran the search's correlator in every clock. In `mg1`'s recorded power it is the largest block after the clock tree:
44 of 279 mW in noise, 45 of 308 mW in a 54 Mb/s packet (OpenSTA's sums without the hardened blocks' inside; the clock tree 106 and 110).

**What changed.** `ltf_corr.sv` has an input `in_en`, taken with the sample; `rx_front` drives it with `rx_search`'s
`searching`. Without it the window still takes the sample and `out_valid` still marks it, but the multiplexers, products and sums
hold. The first energy a search uses rests on correlations from 151 samples after the opening event, and `searching` reaches the correlator
about 3 samples after it. The running energy subtracts the squares it added, so W correlations clear it of old ones.

- **G3,** the golden vectors unchanged, 0 mismatches: `ltf_corr`, `search`, `search_alone`, `decide`, `decide_t1`, `front`, `rx_top`, `rx_top_n`.
- **`tb_search`** compares an energy with the model's while a search is open (at W = 12 13 720 of 21 251 energies; the other
  7 531 only by their valid). Acceptances, their energies and the ring's words are compared as before.
  **`tb_ltf_corr`** replays every segment once more with `in_en` low at two samples in five: 2 630 such outputs.
- **Mutants:** 15, 13 refused by the gates (never enabled, inverted, enabled one clock a sample, always enabled, never disabled again, the
  window held too, each stage's enable from its neighbour); two were stopped by lint and repeated in a form it accepts.
- **An independent review** ran old and new `rx_front` side by side on packets, tones, noise and resets: 180 million cycles at
  W = 1, 8, 12 and 16, 16 858 searches, 29 692 acceptances, 14 084 acquisitions, 304 040 ring words: no difference. An
  enable delayed by 150 samples fails there, by 145 passes, as the margin says. Its two remarks, on wording in comments, are in.

**The whole receiver without its hardened blocks,** `clock_gate/synth.sh`, groups of at least 8, `mk7`'s set-up:

| RTL | Clock gates | Flip-flops behind them | On the free clock | Synthesised area |
|---|---|---|---|---|
| 7f2465c (registers held between samples) | 308 | 29 507 | 2 268 | 13.31 mm² |
| **this change** | 313 | 30 374 | **1 402** | 13.38 mm² |

**The gated netlist** with the three gated blocks of 2026-12-22 passes G3 without delays (`clock_gate/g3.sh rx_top`): 21 runs, 85 976
samples, 2 498 events, 0 mismatches; each of the four netlists with its gates held open is refused.

*Not measured yet:* the power. Under a steady tone at or above the noise the search can stay open (R0-08c, open question 4, Q34), and then
the correlator runs as before.

## 2026-12-23 · R0-08d · Idle pipelines in silicon (`is1`): 0.37 W in a 54 Mb/s packet, 0.26 W searching, hold met at three corners; the larger hold margin (`mg3`)

**Two layouts of the whole with clock gates,** seed 1, 160 MHz, wires extracted, ns; "inside" is between flip-flops, by the 5 000 worst endpoints:
- `mg3_rx_all` is `mg1` with `HOLD_SLACK_MARGIN` 0.5 instead of 0.3.
- `is1_rx_all` has the RTL whose idle pipelines hold their registers (4 055 flip-flops on the free clock instead of 7 781), the symbol block with clock gates
  (`ms4` for `ms3`) and the margin of 0.5.

| Run | Final setup | Hold inside: typical | Fast | Slow | Setup fast / slow | Slew / load / fanout | Clock buffers | Area, mm² |
|---|---|---|---|---|---|---|---|---|
| `mg1` | +0.15 | 0.00 | +0.02 | −0.08, 3 fail | +1.50 / −3.27 | 9 / 48 / 82 | 8 611 | 13.19 |
| `mg3` | +0.17 | +0.04 | +0.05 | **−0.04, 2 fail** | +1.50 / −3.33 | 12 / 54 / 81 | 8 611 | 13.26 |
| **`is1`** | **+0.16** | +0.20 | +0.17 | **+0.20, none** | +1.44 / −3.39 | 8 / 59 / 80 | 8 794 | 13.28 |

- **The margin alone does not close hold:** `mg3`'s last two failures are where `mg1`'s are, from the latch's sum `l_re`, `l_im` to the CORDIC's input
  registers. `is1` has none; one seed, so whether by its RTL or by its placement is not known.
- **Setup at the slow corner fails by 3.4 ns,** as in every run of the whole: 160 MHz is met at the typical corner only. The slew, load and fanout violations are open too.

**Power, W,** from recorded switching, measured as `mg1` was (entry "Power of the whole receiver from recorded switching"; the same packets, `ctsx/wp5` on
the build server; blocks `mt4`, `mv3`, `ms4`; the memories by their accesses). All 235 938 output values checked are right.

| Mode | `is1` without the three blocks | Tracker | Viterbi | Symbol block | **`is1`, sum** | of it flip-flops and clock tree | `mg1`, sum | Less |
|---|---|---|---|---|---|---|---|---|
| `rate7`, a packet at 54 Mb/s | 0.261 | 0.005 | 0.073 | 0.031 | **0.37** | 0.25 | 0.43 | 14 % |
| `rate0`, a packet at 6 Mb/s | 0.253 | 0.005 | 0.014 | 0.026 | **0.30** | 0.21 | 0.36 | 17 % |
| `noise`, both detectors searching | 0.227 | 0.005 | 0.006 | 0.020 | **0.26** | 0.19 | 0.32 | 19 % |
| `off`, the clock alone | 0.136 | 0.005 | 0.006 | 0.020 | **0.17** | 0.17 | 0.23 | 28 % |

- Against `mk7`, no clock gates at all: 0.85, 0.80, 0.76 and 0.68 W.
- The symbol block's own gates give 4.6 mW of the 60 to 65 in every mode; the rest is the pipelines' registers and their clock.
- One packet each, typical silicon at 1.2 V and 25 °C, the receiver's baseband only. The other limits of the `mg1` entry hold here too.
- **IR drop** on VDD below the top metals: 0.19 % with the recorded 54 Mb/s activity, 5.18 % with the flow's default one, which is not to be believed (entry on `mg2`).

`co1` (registers held between samples, the search's correlator idle: 1 402 on the free clock) is in the flow.

## 2026-12-23 · R0-08d · Registers held between samples, in silicon (`co1`): 0.28 W in a 54 Mb/s packet, 0.16 W searching

**`co1_rx_all`** has the RTL of the two entries just before `is1`'s: the stages that work one clock a sample hold their registers, and the search's correlator
stands still outside a search (1 402 flip-flops on the free clock; `is1` 4 055). Seed 1, `HOLD_SLACK_MARGIN` 0.5, the hardened blocks of `is1`. 160 MHz, wires extracted, ns;
"inside" is between flip-flops, by the 5 000 worst endpoints:

| Run | Final setup | Hold inside: typical | Fast | Slow | Setup fast / slow | Slew / load / fanout | Clock buffers | Area, mm² |
|---|---|---|---|---|---|---|---|---|
| `is1` | +0.16 | +0.20 | +0.17 | +0.20 | +1.44 / −3.39 | 8 / 59 / 80 | 8 794 | 13.28 |
| **`co1`** | **+0.22** | +0.31 | +0.19 | +0.46 | +1.54 / −3.10 | 8 / 45 / 75 | 8 991 | 13.28 |

- **It meets hold inside at the three corners,** the second whole in a row with the margin of 0.5 to do so.
- **Setup at the slow corner fails by 3.1 ns:** 160 MHz is met at the typical corner only. The slew, load and fanout violations are open too.

**Power, W,** from recorded switching, as in `is1`'s entry (`ctsx/wp7` on the build server). All 235 938 output values checked are right.

| Mode | `co1` without the three blocks | Tracker | Viterbi | Symbol block | **`co1`, sum** | of it flip-flops and clock tree | `is1`, sum | Less |
|---|---|---|---|---|---|---|---|---|
| `rate7`, a packet at 54 Mb/s | 0.167 | 0.005 | 0.073 | 0.031 | **0.28** | 0.20 | 0.37 | 25 % |
| `rate0`, a packet at 6 Mb/s | 0.158 | 0.005 | 0.014 | 0.026 | **0.20** | 0.16 | 0.30 | 32 % |
| `noise`, both detectors searching | 0.134 | 0.005 | 0.006 | 0.020 | **0.16** | 0.14 | 0.26 | 36 % |
| `off`, the clock alone | 0.087 | 0.005 | 0.006 | 0.020 | **0.12** | 0.12 | 0.17 | 30 % |

- From `mk7`, no clock gates, to `co1`: 0.85 to 0.28 W in a 54 Mb/s packet, 0.76 to 0.16 W searching.
- **The clock tree is now the largest part:** 0.11 W of the 0.28, 0.09 W of the 0.16.
- One packet each, typical silicon at 1.2 V and 25 °C, the receiver's baseband only. The other limits of the `mg1` entry hold here too.
- **IR drop** on VDD below the top metals: 0.15 % with the recorded 54 Mb/s activity.

**A fault in the measurement's tool, corrected** (`switching/gates.py`). OpenSTA writes one delay for an arc whose rise and fall are equal; the script knew only pairs. It
refused `co1` for one such arc and had taken such a wire as 0 ps in the earlier runs without saying so. On `is1` the correction changes 19 lines of the
simulator's list of 2.2 million cells, by a few ps: its power was not measured again.

## 2026-12-23 · R0-14 (b): the submission through the shuttle's own flow and precheck; its netlist is bit-exact

**Status.** The founder approved the public repository and, the same day, the shuttle's 635 € (calculator: 4 tiles 320, one board 300, shipping 15). **Nothing is submitted or paid yet:** the
founder does both, TTIHP27a closes 2027-03-08.

`github.com/Nestua/ttihp-radio-probe`, commit 153461c, is `tools/tt_submission.sh`'s output from a28ed8d on the template at 3b87b05, for `ihp-sg13cmos5l`. Run 51396036439
(`tt-gds-action@ttihp27a`, LibreLane), first try:

| Job | Result |
|---|---|
| gds | passed |
| precheck (Tiny Tapeout's own) | passed |
| docs (its own run) | passed |
| viewer | failed: it publishes a preview on GitHub Pages, which is not switched on in that repository |

| The layout | |
|---|---|
| Tile | 2x2, 419.52 × 313.74 µm, 50.7 % full, routed on up to Metal4 |
| Routing, Magic DRC, LVS, antenna | 0 errors each |
| Setup slack at the flow's 20 ns clock (the datasheet says 100 ns), typ/fast/slow | +12.52 / +14.11 / +8.34 ns |
| Hold slack, typ/fast/slow | +0.33 / +0.13 / +0.68 ns |
| Slew and load violations | 0 at the three corners |

**The gate for the shuttle's netlist** (the entry of 2026-12-22 says how), on `final/nl/tt_um_nestua_radio_probe.nl.v` from the run's `GDS_logs`:
- `ring_check.py <netlist> 51 101`: the only loops are the two rings, 51 and 101 stages, nothing inserted in them, both held by `ena`.
- `gl_file.sh` with SG13CMOS5L's typical Liberty, then `make -C hw tt_probe_gl GL=… GL_TOP=tt_um_nestua_radio_probe`: **0 mismatches** over 692 282 bits and 323 375 steps.
- The same netlist with one AND gate inverted: 1 025 mismatches.

**Not shown:** the rings' frequencies with this layout's wires (`ring_period.sh` reads ORFS runs only), and KLayout's DRC, which the flow skipped and the precheck may cover (not looked up).

## 2026-12-23 · R0-19 · The clock tree before the gates is the largest consumer left: 59 of 87 mW with the clock alone, 19 mW of it delay buffers

**Question.** With `co1`'s clock gates the clock tree is the largest part of the power. Where in it? `co1`'s layout and its recorded `off` mode (the clock runs, no
samples), without the three hardened blocks; `tools/syn/ihp_sg13g2/clock_tree/levels.py` and `arrival.py` on the build server (`ctsx/wp7`, `ctsx/hot_co1_off`).

| Clock cells and registers in `off` | Count | Power |
|---|---|---|
| Buffers before the clock gates | 1 725 | **58.9 mW** |
| of them delay buffers (`delaybuf_*`, all `buf_16`) | 663 | **19.3 mW** |
| Flip-flops on the free clock | 1 402 | 12.3 mW |
| Buffers behind the gates | 6 953 | 5.7 mW |
| Flip-flops behind the gates | 30 374 | 4.1 mW |
| Clock gates | 315 | 0.8 mW |

**The clock arrives later than it did without gates** (SDF, typical, rising edge, median in ns):

| Run | Free flip-flops | Gated flip-flops | Gates' pins | Viterbi's pin | Tracker's | Symbol block's | Delay buffers |
|---|---|---|---|---|---|---|---|
| `mk7`, no gates | 2.37 | none | none | 2.33 | 2.09 | 2.33 | 4 |
| `mg1` | 3.87 | 3.80 | 3.42 | 2.36 | 2.83 | 2.56 | 512 |
| `co1` | 4.06 | 4.00 | 3.63 | 2.27 | 3.06 | 2.74 | 663 |

- A free flip-flop in `co1` is behind 50 buffers, 33 of them only delay.
- The three blocks' pins get the clock before the rest. By their Liberty views their own trees take up to 1.30 ns (Viterbi), 0.85 (tracker) and 1.15 (symbol block), so inside them it arrives at
  about 3.6 to 3.9 ns, where the gates' and flip-flops' arrivals are too.
- **Probable cause, not shown yet:** the clock-tree step's latency balancing (`CTS-0033`) holds the whole tree back to the blocks' inner delay and the gates' subtrees.
- **The test:** `co2_rx_all`, `co1` with `-no_insertion_delay` in `CTS_ARGS`, is in the flow. What it may cost is timing at the blocks' pins. The most the delay buffers can give is their 19 mW;
  a shorter tree may also help the slow corner.

### 2026-12-23, later · Without the blocks' inner delay the layout does not close (`co2`); the deep trees are under a few large gates

**The cause above is shown, the remedy is not one.** `-no_insertion_delay` removes all 663 delay buffers, but `co2_rx_all` was at −1.83 ns after the repair that follows global routing (tns −34.2,
78 endpoints), where `co1` was at −0.03 (−0.2). It was stopped there. After the clock tree step alone it had looked better than `co1` (−0.82 against −1.54): **that step does not foretell the end.**

**What the delay buffers did** can be read on `co2`'s worst path, `sigma_q` to `in_ready` in the data path. Before repair the launching flip-flop, behind a clock gate and six more levels of
buffers, gets its edge at 4.61 ns, the capturing one, on the free clock, at 3.63. The delay buffers held the free clock back by that 1 ns.

**Why the trees under gates are deep:** of the 316 clock nets, 269 have up to 64 pins and 28 up to 256, but 19 have 257 to 3 072 each (18 behind gates, one the free clock).

**The clock tree step alone,** repeated from `co2`'s placement (`ctsx/sweep` on the build server), ns; after its setup repair. The clock's power is the tool's estimate at its default activity:
good between rows, not to be set beside the recorded figures.

| Variant | Setup before repair | After (tns) | Hold after, inputs included | Clock buffers | of them delay | Clock, mW |
|---|---|---|---|---|---|---|
| as `co1` | −3.79 | −1.54 (−8.7) | −2.91 | 8 662 | 663 | 71 |
| as `co2` | −3.77 | −0.82 (−13.3) | −2.14 | 7 686 | 0 | 38 |
| `co1`, leaf clusters to 20 pins, 100 µm | −3.70 | −1.55 (−19.5) | −2.91 | 8 898 | 638 | 82 |
| `co1`, leaf clusters to 30 pins, 200 µm | −3.62 | −1.47 (−18.5) | −2.91 | 8 732 | 646 | 74 |
| `co1`, gates split at 64 | −4.02 | −1.48 (−16.7) | −2.72 | 9 664 | 693 | 85 |
| **`co2`, gates split at 64** | −3.73 | −1.04 (−12.2) | −1.21 | 8 445 | 0 | **47** |
| `co2`, gates split at 32 | −3.93 | −1.04 (−14.7) | −1.77 | 8 476 | 0 | 50 |

- `-delay_buffer_derate` at 0.5 and 0.25 leaves the same 663 delay buffers; `-buf_list` with `buf_8` added leaves the same tree.
- **Splitting** (`clock_tree/split_gates.tcl`): before the tree is built, a gate with more than N flip-flops is cloned, one clone per group of neighbours, on the same clock and enable. At 64: 46 gates
  split, 358 clones. The path to `in_ready` then has the 0.3 ns margin asked for; the worst endpoint is a gate's enable.
- `co3_rx_all`, `co2` with the gates split at 64, went through the whole flow: next entry.

### 2026-12-24 · With the large gates split (`co3`) the clock costs 24 to 27 mW less; one path fails, by 0.28 ns

`co3_rx_all`: `co1`'s netlist and settings (source `src-is5`), with `-no_insertion_delay` and `PRE_CTS_TCL=split_gates.tcl CTS_SPLIT_GATES=64`. After routing:

| | `co1` | `co3` |
|---|---|---|
| Setup, typical corner, ns | +0.22 | **−0.28** (30 endpoints) |
| Hold between flip-flops, typ / fast / slow, ns | +0.31 / +0.19 / +0.46 | +0.33 / +0.21 / +0.50 |
| Setup skew, ns | 2.01 | 0.79 |
| IR drop on VDD, recorded 54 Mb/s activity | 0.15 % | 0.10 % |

**Power, W,** measured as for `co1` (`ctsx/wp8`); all 235 938 output values checked are right.

| Mode | `co1`, sum | `co3` without the three blocks | `co3`, sum | Less, mW |
|---|---|---|---|---|
| `rate7`, a packet at 54 Mb/s | 0.275 | 0.143 | **0.251** | 24 |
| `rate0`, a packet at 6 Mb/s | 0.203 | 0.134 | **0.179** | 24 |
| `noise`, both detectors searching | 0.164 | 0.109 | **0.139** | 25 |
| `off`, the clock alone | 0.117 | 0.059 | **0.090** | 27 |

These are figures of a layout that does not meet its clock: they show what the shorter tree is worth and wait for one that closes.

**The path that fails** is one group: `rx_symbol_n`'s request (`cr_valid`) through `cordic_share` into `cordic_iter`'s x and y, 6.58 ns. The hardened block gives its output 1.33 ns after its clock pin,
the wires and buffers across the chip take 0.8 ns, and then come the leading-one search and two shifts, all before one edge. The next paths have +0.34 ns or more.

**The remedy is in the RTL, at no clock.** `cordic_iter` has a parameter `IN_REG`: the taking edge only stores the operands, and the normalisation moves into the next clock, which until now did the
half turn alone. The data path sets it; the front, whose arbiter has a register of its own, and the Tiny Tapeout harness do not. Latency, the model and the vectors are unchanged.

- G3: `make -C hw cordic_iter` now builds both settings, 6 196 cases each, 0 mismatches; `rx_track`, `rx_data` and `rx_data_n` (2, 4 and 8 chains) have 0 mismatches.
- **Mutants** with `IN_REG` = 1: `zero` not written in the half turn's clock, the half turn left out, x and y written only on a half turn, the wrong operand stored: all four refused. A fifth, no `!busy` in the
  store's enable, passed: the protocol already forbids an input while busy, so the term was removed.
- **Tried first and dropped:** a register in `cordic_share`. It costs one clock an angle, which moves the model's schedule (`rx_data`, `rx_track` and `rx_data_n` failed at once), and at T = 6 the
  receiver has 5 clocks a symbol to spare (`rx_symbol.md`).
- `co4_rx_all`, `co3` with this change and nothing else (source `src-is6`; 315 gates, 31 846 flip-flops), went into the flow: next entry.

### 2026-12-24, night · The shorter tree closes at 160 MHz (`co5` +0.05 ns, `co6` +0.10): hold met at three corners, 23 to 29 mW less than `co1`

`co4_rx_all` and `co5_rx_all` are the same netlist and settings; `co5` has the placement's seed 2,
and `co6` is `co4` with 160 µm between the hardened blocks in place of 80.

| | `co1` | `co3` | `co4` | **`co5`** | **`co6`** |
|---|---|---|---|---|---|
| Setup after the clock tree step, ns | −1.54 | | −0.32 | −2.02 | +0.30 |
| after global routing | −0.03 | | +0.10 | +0.06 | +0.04 |
| after routing, typical corner | +0.22 | −0.28 | not routed | **+0.05** | **+0.10** |
| Hold between flip-flops, typ / fast / slow, ns | +0.31 / +0.19 / +0.46 | +0.33 / +0.21 / +0.50 | | **+0.29 / +0.13 / +0.47** | **+0.28 / +0.13 / +0.50** |
| Setup skew, ns | 2.01 | 0.79 | | 0.93 | 1.00 |
| Routing and antenna violations left | 0 | 0 | 2 shorts | **0** | **0** |
| IR drop on VDD, recorded 54 Mb/s activity | 0.15 % | 0.10 % | | 0.11 % | 0.22 % |

**Power, W,** measured as for `co1` and `co3` (`ctsx/wp10`, `wp11`); all 235 938 output values checked are right in each, so both netlists after layout still equal the model.

| Mode | `co1`, sum | `co5`, sum | `co6` without the three blocks | `co6`, sum | Less, `co5` / `co6`, mW |
|---|---|---|---|---|---|
| `rate7`, a packet at 54 Mb/s | 0.275 | 0.252 | 0.142 | **0.250** | 23 / 25 |
| `rate0`, a packet at 6 Mb/s | 0.203 | 0.179 | 0.133 | **0.177** | 24 / 26 |
| `noise`, both detectors searching | 0.164 | 0.140 | 0.107 | **0.138** | 24 / 27 |
| `off`, the clock alone | 0.117 | 0.090 | 0.058 | **0.088** | 27 / 29 |

- **The gate of R0-19 is met** by `co5` and by `co6`: setup at the typical corner, hold at three corners, the netlist bit-exact. `co6` is the one to go on from.
- **What it costs is margin:** +0.05 and +0.10 ns against `co1`'s +0.22, one run each. `co5`'s worst path is inside the CORDIC, `n_im` to y, 5.96 ns; the next group has +0.27. The path that failed in `co3` is gone from the
  worst list. At the slow corner, which no layout here meets at 160 MHz, setup is −3.58 and −3.54 ns (`co1` −3.10).
- `co6`'s worst path is in detector A, `h_re` to `so1`, 5.96 ns; the next has +0.34 and the CORDIC +0.38.
- `co6`'s voltage drop is twice `co5`'s, 0.22 %, and still small; where it arises was not looked at.

**`co4` was stopped with two shorts left.** It stood at one short from its main routing's end and at two for some 40 passes of the antenna round, always at (5655, 3622) µm. `co5` had its last ones at (4207, 3627) and
lost them only in its antenna round, after some 40 passes at one. Both places are top corners of `rx_symbol_n`, at the 80 µm between it and `rx_track_n`. `co1` and `co3` have the same gap and had no
trouble there, so the gap is the suspect.

**With 160 µm (`co6`) the shorts are gone:** the main routing reached 0 in 19 passes, the antenna rounds (508, then 24 nets) too, and the whole flow took under 6 hours. One run, so a strong hint and no proof.

**Settings.** `rx_all.sh` has `SHORT_TREE=1` (`-no_insertion_delay`, and gates of more than `CTS_SPLIT_GATES`, 64, flip-flops cloned) and `HARD_GAP=<um>`. Both are off by default, because they are measured on gated
netlists only. Checked with a stub in the launcher's place: without them the set-up written is the one of `co5`'s template, with them it adds the lines `co6` ran with. For the next gated layout: both, `HARD_GAP=160`.

### 2026-12-25 · The symbol block's pipelines never stood still: 1 248 of its 1 618 flip-flops were always clocked

**Found** by listing the flip-flops whose clock pin is not a gate's output. With only the clock running (`off`) `co6` takes 88 mW, and 20 of them are `rx_symbol_n`'s, a block of 1 618 flip-flops. The Viterbi decoder
has 7 012 and takes 6 mW. The products' and the rotation's pipelines wrote every stage at every clock, whether it held a word or not.

**The change** (`hw/rtl/rx_symbol_n.sv`, `rx_sym_slice.sv`): a stage is written only when the valid tag before it says that it takes a word. Clocks, model and vectors are unchanged.

- **G3:** `make -C hw rx_symbol rx_symbol_n rx_data rx_data_n`, 0 mismatches at 1, 2, 4 and 8 chains.
- **Mutants:** each of the 17 enables replaced by a neighbouring stage's: all 17 refused by the gate itself; a control with an equivalent text passes.
- **Gated synthesis** (`clock_gate/synth.sh`, gates of 8 and more): 1 476 flip-flops behind 30 gates; before, 370 behind 15.
- **G3 of the gated netlists,** the whole receiver (`g3.sh rx_top` with `co4`'s netlist, this block's, the tracker's and the Viterbi decoder's): 0 mismatches in 21 runs. With one netlist's gates held open at a time
  each of the four is refused.

**`ms6_rx_symbol_n`,** the block hardened as `ms4` was, with the placement's seed 2: setup +0.12 ns at the typical corner, hold between flip-flops met at three corners (at the slow one 0.06 ns
is missing at the block's inputs alone; `ms4` had +0.03 there), 0.813 mm² of cells (`ms4` 0.802), no routing or antenna violations. `ms5`, the same with seed 1, was stopped with one spacing violation left in the sine table
for some 25 passes.

**In the whole, `co7_rx_all`** (`co6` with `ms6` in place of `ms4`, nothing else): **17 to 19 mW less in every mode.** Power as for `co6` (`ctsx/wp12`), W; all 235 938 output values checked are right.

| Mode | `co1` | `co6` | `co7` | The symbol block, `co6` → `co7`, mW |
|---|---|---|---|---|
| `rate7`, a packet at 54 Mb/s | 0.275 | 0.250 | **0.232** | 30.5 → 13.5 |
| `rate0`, a packet at 6 Mb/s | 0.203 | 0.177 | **0.160** | 26.0 → 10.6 |
| `noise`, both detectors searching | 0.164 | 0.138 | **0.121** | 20.0 → 4.5 |
| `off`, the clock alone | 0.117 | 0.088 | **0.072** | 20.0 → 4.5 |

**`co7` does not meet its clock: −0.04 ns, one endpoint.** The path is `u_oct`'s `end_valid` into the symbol block's `drop`; the repair put a chain of 31 buffers into it. The next group has +0.37 ns (`co6` +0.10 at its
worst). Hold is met at three corners, the blocks' pins included (worst +0.13, at the fast one); no routing violations, the second run with 160 µm between the blocks and again no lasting short; one net with an antenna violation is left. IR drop on VDD at 54 Mb/s: 0.14 %. So the power above
is of a layout 0.04 ns short, and the claim waits for one that closes.

**`co8_rx_all` closes: +0.31 ns, the most of the wholes with clock gates and hardened blocks** (`co7` with the placement's seed 2, nothing else; `co6` +0.10, `co1` +0.22; the ungated `fd8` had +0.40). No setup or hold violation in the flow's report, no routing or antenna violation at the end (the first time at 0 after 17 passes,
three of them in a row at 83). Hold, ns, worst with the blocks' pins: typical +0.16, fast +0.11, slow +0.28; 0 of 5 000 paths between flip-flops and 0 of 1 194 at the blocks' pins fail at each corner. Setup at the slow corner −2.97.
IR drop on VDD at 54 Mb/s: 0.35 %. All 235 938 output values checked are right. Power (`ctsx/wp13`), W:

| Mode | `co6` | `co7` | `co8` | `co8` against `co6`, mW |
|---|---|---|---|---|
| `rate7` | 0.250 | 0.232 | **0.233** | −17 |
| `rate0` | 0.177 | 0.160 | **0.162** | −15 |
| `noise` | 0.138 | 0.121 | **0.123** | −15 |
| `off` | 0.088 | 0.072 | **0.073** | −15 |

So the claim is **15 to 17 mW less**, on a layout that meets its clock; `co7`'s 17 to 19 included 2 mW of a lighter placement.

**Left on the free clock elsewhere:** 1 396 of 31 846 outside the blocks, in groups of 44 and fewer; 230 of 1 303 in the tracker, 208 of them the multiplier's partial products (`mp`, `mll` to `mhh`); 318 of 7 027 in the
Viterbi decoder, 276 of them `ma`, `mb` and `ba`.

### 2026-12-25 · Hold at the hardened blocks' pins, checked at three corners for the first time (`co6`)

The corner readings so far left out every path into and out of the three hardened blocks, because the flow writes their Liberty view at the typical corner only (entry of 2026-12-22, `mk7`). `hard/corner_lib.sh`
writes it at any corner, from the block's final database and wires, as the flow's own step does. **Control:** at the typical corner its file equals the flow's, byte for byte, for `mt4`, `mv3`, `ms4` and `ms6`.
`corner.sh` takes the views by `BLOCK_LIBS` and prints the hold at the blocks' pins.

`co6`, worst hold in ns, 0 of 1 194 endpoints failing at each corner:

| Paths | Endpoints | Typical | Fast | Slow |
|---|---|---|---|---|
| into the symbol block | 171 | +0.25 | +0.16 | +0.41 |
| out of it | 377 | +1.35 | +0.93 | +2.04 |
| into the tracker | 245 | +0.46 | +0.29 | +0.79 |
| out of it | 323 | +0.49 | +0.33 | +0.79 |
| into the Viterbi decoder | 20 | +0.47 | +0.24 | +0.89 |
| out of it | 58 | +2.15 | +1.47 | +3.44 |

Setup at the typical corner stays +0.10 ns with these paths in; at the slow corner the worst is unchanged, −3.54.

**`co5` is thinner than its entry says:** at the fast corner its worst hold is +0.01 ns, from the FFT's `out_im` into the symbol block, not the +0.13 read without the blocks' pins. It still meets hold. `co6` has +0.13 with
or without them. So a whole's hold is read with `BLOCK_LIBS` from here on.

### 2026-12-25 · The same in the tracker's multiplier and the decoder's best-state search: 548 always clocked flip-flops become 68

What the entry on the symbol block left. Two enables, no output moves:

- `viterbi.sv`: the search's first stage (`ma`, `ba`) is written only behind a step whose decision is due (`acs_tag`), its second (`mb`, `bb`) only behind the first (`va`). At rest, and while a block's first 95 steps fill
  the window, both stand still.
- `rx_track_n.sv`: the multiplier's four partial products and their sum are written only inside a step (`st != IDLE`); every product is issued and read there.

**G3**: `make -C hw rx_track_n viterbi rx_data_n lint`: 0 mismatches. **Mutants:** 26 of 26 refused by the block's own gate: the decoder's two enables each taken a stage early and a stage late, and the tracker's
taken away in each of 22 states in which a product is under way. The two controls (the same condition written otherwise) pass.

**Synthesis with clock gates** (`clock_gate/synth.sh`, 8 and more flip-flops a gate, `src-is8`), flip-flops on the free clock: tracker 230 → **22** of 1 303, decoder 318 → **46** of 7 035. The blocks' own gates on these netlists
(`g3.sh rx_track`, `g3.sh viterbi`): 0 mismatches, and each netlist with its clock gates held open is refused.

**Hardened again**, set up as `mt4` and `mv3`, no routing violations, ns:

| Run | Block | Setup, typical (before) | Hold between flip-flops, typical / fast / slow |
|---|---|---|---|
| `mt5` | tracker | +0.02 (+0.15) | +0.28 / +0.19 / +0.44 |
| `mv4` | decoder | +0.18 (+0.13) | +0.25 / +0.14 / +0.41 |

**In the whole, `co9_rx_all`** (`co8` with `mt5` and `mv4` in place of `mt4` and `mv3`, the same seed): **closes with +0.34 ns** at the typical corner; no setup, hold, routing or antenna violations; hold with the blocks' pins, worst,
+0.28 typical, +0.15 fast, +0.45 slow; setup at the slow corner −3.12. IR drop on VDD at 54 Mb/s: 0.19 %. All 235 938 output values checked are right. Power (`ctsx/wp14`), mW:

| Mode | Tracker | Decoder | Symbol block | The rest | The whole, `co8` → `co9` |
|---|---|---|---|---|---|
| `rate7` | 5.4 → 2.7 | 72.4 → 71.3 | 13.5 | 141.8 → 144.2 | 233.3 → **231.9** |
| `rate0` | 5.2 → 2.6 | 13.6 → 9.6 | 10.6 | 132.6 → 134.7 | 162.1 → **157.5** |
| `noise` | 4.7 → 1.6 | 6.0 → 1.8 | 4.5 | 107.3 → 109.4 | 122.5 → **117.4** |
| `off` | 4.7 → 1.6 | 6.0 → 1.8 | 4.5 | 58.0 → 59.8 | 73.2 → **67.8** |

The two blocks take 7 mW less at rest (3.4 instead of 10.7); the whole gains 5 of them at rest and 1 at 54 Mb/s, for the rest of the layout, whose logic did not change, came out 2 mW heavier. That much is the spread from one placement to
another (`co7` against `co8`: 1.7 mW), so the blocks' figures are the measure of the change, not the whole's.

### 2026-12-25 · Clock gates for registers with a synchronous reset: 1 396 always clocked flip-flops outside the blocks become 638

**Cause of half of them.** Of the 1 396, 727 have an enable in the RTL already and a reset that acts without it (`if (!rst_n) ... else if (en)`, Yosys `$_SDFFE_`). `clockgate` takes an enable only when it stands over the reset
(`$_SDFFCE_`), and left them on the free clock.

**The tool.** `clock_gate/reset_enable.v`, applied by `synth.sh` before `clockgate`, raises the enable by the reset also, which is the same flip-flop. Proved for all eight kinds (Yosys `equiv_induct`, original against
replacement); with the reset's sense broken in four of them, those four are refused and the other four still pass. The first try gained nothing, 315 gates as before, with every test green: `clockgate` compares enables by wire
name, and without `opt_clean` each bit has its own. On a 32-bit register with reset and enable: 0 gates without it, 1 with it. So the count of gates is read after a change here, not only the tests.

**The RTL.** Three groups that had no enable: `dc_block`'s output (52, with the sample), `rx_hand_slice`'s word (24, a cycle after a read) and `dc_estimate`'s angle (71, with the new input `pre`, the cycle before start,
and until done). G3: `make -C hw dc_estimate front handoff handoff_n rx_top rx_top_n lint`, 0 mismatches. Mutants: 8 refused by the gates (each enable late, early or tied off), two controls pass. A ninth lived: `start` in the
estimate's enable changed nothing, so it was taken out.

| Netlist (`synth.sh`, least 8) | Clock gates | On the free clock | Cells and SRAMs, mm² |
|---|---|---|---|
| before, the whole without the blocks | 315 | 1 396 of 31 846 | 12.906 |
| `cgi/gr1`, the tool | 340 | 785 | 12.913 |
| `cgi/gr2`, the tool and the RTL | 343 | **638** | 12.893 |
| symbol block, `cgi/gs1`, the tool | 30 → 32 | 143 → **98** of 1 619 | 0.800 → 0.799 |

`g3.sh rx_top` with `gr2`, `mt5`, `mv4` and `gs1`: 0 mismatches in 21 runs; each of the four with its clock gates held open is refused.

What is left is the tags and counters that move every cycle or every sample, in groups of 21 and fewer.

**In the whole, `co10_rx_all`** (`gr2` with `mt5`, `mv4` and `ms8`, the symbol block hardened again from `gs1`, +0.15 ns alone; the seed and settings of `co9`): **closes with +0.07 ns** at the typical corner; no setup, hold, routing or antenna violations; hold with the
blocks' pins, worst, +0.19 typical, +0.12 fast, +0.28 slow; setup at the slow corner −3.16. IR drop on VDD at 54 Mb/s: 0.09 %. All 235 938 output values checked are right. Power (`ctsx/wp15`), mW:

| Mode | Symbol block | Outside the blocks | The whole, `co9` → `co10` |
|---|---|---|---|
| `rate7` | 13.5 → 12.7 | 144.2 → 125.4 | 231.9 → **212.2** |
| `rate0` | 10.6 → 9.7 | 134.7 → 116.0 | 157.5 → **137.9** |
| `noise` | 4.5 → 3.6 | 109.4 → 91.0 | 117.4 → **98.1** |
| `off` | 4.5 → 3.6 | 59.8 → 42.8 | 67.8 → **49.9** |

**18 to 20 mW less in every mode**, ten times the scatter between two placements (1.7 mW). 758 flip-flops left the free clock outside the blocks, so 22 µW each: their own clock pins and the root tree's buffers over them (2 103 sinks on the root net in `co9`, 1 378 in `co10`). The margin fell
from +0.34 to +0.07 ns; the lead is within what placements differ by (`co7` −0.04, `co8` +0.31), and was not looked into further than that.

### 2026-12-26 · The clock tree from buffers of half the size (`co11`): 6 to 12 mW less

**Cause.** The flow builds the tree from one buffer, `sg13g2_buf_16`. In `co9` these buffers took 47 of the 105 mW outside the hardened blocks in a noise search.

**Tried first on `co10`'s placement** (clock tree step only, default activity; the report's clock group and the worst slacks before the repair, `ctsx/ctt*`):

| Buffers | Clock, mW | Setup, ns | Hold, ns |
|---|---|---|---|
| `buf_16` (the flow's) | 40.6 | −2.87 | −0.94 |
| **`buf_8`, the root too** | **31.6** | −2.99 | −1.05 |
| `buf_4`, the root `buf_8` | 29.4 | −3.03 | −1.64 |
| `buf_4` | 26.5 | −3.07 | −1.76 |

A list of 8 and 16 changed nothing; larger sink clusters (43.0 and 49.5 mW) and gates split at 128 flip-flops instead of 64 (44.7 mW) took more. `buf_4` saves 2 to 5 mW more, but its hold is 0.6 to 0.7 ns worse, to be repaired with delay cells, so `buf_8` went to a layout.

**In the whole, `co11_rx_all`:** the netlist, blocks, seed, constraint and settings of `co10` with `-buf_list sg13g2_buf_8 -root_buf sg13g2_buf_8` and nothing else. It **closes with +0.19 ns** at the typical corner (`co10` +0.07); no setup, hold, routing or
antenna violations. Hold with the blocks' pins, worst: +0.23 typical, +0.14 fast, +0.38 slow. Setup at the slow corner −3.42 (`co10` −3.16). IR drop on VDD at 54 Mb/s 0.21 % (0.09 %). All 235 938 output values checked are right. Clock buffers: 8 812 on 0.208 mm² instead of
8 566 on 0.387 mm²; the design's area 13.113 mm² instead of 13.294.

| Mode | Outside the blocks, mW | The whole, `co10` → `co11`, mW |
|---|---|---|
| `rate7` | 125.4 → 113.1 | 212.2 → **199.9** |
| `rate0` | 116.0 → 104.3 | 137.9 → **126.2** |
| `noise` | 91.0 → 81.6 | 98.1 → **88.7** |
| `off` | 42.8 → 37.2 | 49.9 → **44.3** |

One layout against one; two placements of the same netlist differ by 1.7 mW. The hardened blocks still have their own trees from `buf_16`.

**Setting.** `SHORT_TREE=1` in `rx_all.sh` now builds the tree from `CTS_BUF`, `sg13g2_buf_8` unless given; `CTS_BUF=""` gives the set-up of `co5` to `co10`. Checked by running the script's own lines for both: the options are those in the two layouts' `config.mk`.

### 2026-12-25 · Detector A computed again what leaves its windows: 10 of its 16 multipliers and 48 of its 64 samples replaced by three small memories

**Found** by the power of each cell of `co9` in a noise search (`ctsx/hot.sh`): of the 105 mW outside the hardened blocks 47 are the clock's buffers, and detector A follows with 17. It kept 64 samples in a shift register (1 664 flip-flops, 2.6 mW) and made, for every sample, the
products that enter its sums and those that leave them. But what leaves is what came in 48 or 64 samples before: x(n−64)·conj(x(n−48)) is the product sample n−48 brought, |x(n−48)|² and |x(n−64)|² the powers of those samples.

**The RTL** (`det_a.sv`). The products (2 × 27 bits) and the powers (26 bits, read at two places) of the last 64 samples go to `ram_1w1r` and `ram_1w2r` of 64 words; the shift register keeps one lag, 16 samples, for the product that enters and for detector B. The words sample n needs are
read while sample n−1 is taken and registered beside sample n's own products, so interface, latency and rate (a sample a clock) are as before, and no memory's output is in a long path. The four macros stand on the left edge beside the detector's store of sums (`rx_all_macros_edge2.tcl`).

**G3**: `make -C hw det det_y det_ge det_b front latch rx_top lint`: 0 mismatches, vectors and testbenches unchanged. Mutants: each delay off by one, the two powers swapped, one taken for the other, real and imaginary part swapped, either sign lost, the wrong power written, the
read a clock late: 11 of 11 refused by `det` and `det_y`; the control (a comment) passes.

**Gated netlist** (`ctsx/cgi/gd1`, on top of the clock gates of the entry before): 12.857 mm² against `gr2`'s 12.893, 30 595 flip-flops against 31 847; four more macros (0.20 mm²) and 0.24 mm² less of cells. `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**In the whole, `co12_rx_all`** (`gd1`, the blocks, seed and settings of `co11`): **closes with +0.08 ns** at the typical corner (`co11` +0.19); no setup, hold or routing violations. Hold with the blocks' pins, worst: +0.20 typical, +0.12 fast, +0.39 slow; setup at the slow corner −3.36.
IR drop on VDD at 54 Mb/s 0.18 %. All 235 938 output values checked are right. Design area 13.053 mm² against 13.113.

**One antenna violation is left**: a pin with a cumulative metal-to-gate ratio of 216 against the 200 allowed. The flow repairs antennas after routing five times at most (`MAX_REPAIR_ANTENNAS_ITER_DRT`) and the fifth left this one; `co7` ended with one too, `co5`, `co6` and `co8` to `co11` with none. It takes one more
diode and says nothing of the RTL, but this layout is not one to hand in as it is. The next runs get ten rounds.

| Mode | Outside the blocks, mW | The whole, `co11` → `co12`, mW |
|---|---|---|
| `rate7` | 113.1 → 110.1 | 199.9 → **196.9** |
| `rate0` | 104.3 → 101.4 | 126.2 → **123.3** |
| `noise` | 81.6 → 79.0 | 88.7 → **86.1** |
| `off` | 37.2 → 36.9 | 44.3 → **44.0** |

2.6 to 3.0 mW less wherever samples arrive, against 1.7 mW between two placements of one netlist, and nothing at rest, as expected of a change that takes away arithmetic. One layout against one.

### 2026-12-25 · The search correlator's window shifted all the time and is read only in a search

**Found** in the same list: `ltf_corr`'s window of 128 samples (2 × 128 × 12 = 3 072 flip-flops) took 4.7 mW in a noise search with no search open. The products behind it already stood still (2026-12-22), the window did not, "so that the first sample is right at once".
Nobody needs that: the search's first position is `SEARCH_OFFSET` = 24 samples after the event that opens it (`rx_front_fixed.rs`, `Search::first`), and `searching` reaches the correlator about 3 samples after the event.

**The RTL.** `ltf_corr` takes a sample into its window only with `in_en`; `nco` has a new `in_en` that leaves a sample's product out while the phase goes on, and the front ties it to `searching` (the decision's and the latch gate's instances to 1). The contract of `in_en` changed: a
correlation is the stream's from the 128th sample in a row with it on.

**The tests** follow the new contract, written first: `ltf_corr`'s replay puts samples with `in_en` low among the segment's own (one or two at a time, 150 in a row) and wants the segment's outputs unchanged; the block as it was is refused with 12 312 mismatches. `nco`'s replay leaves samples
out singly and 40 at a time. `search` compares the energies from the 142nd sample of an open search on, not from the 15th; every energy the search uses is still compared (its first is at the event + 162).

**G3**: `make -C hw nco ltf_corr search search_alone latch decide decide_t1 front rx_top lint`: 0 mismatches, vectors unchanged (`front`: 248 010 samples, 164 acquisitions). Mutants: the window always shifting, or only when it should not, the phase held, a stage's enable a clock late, the window opened
13 or 26 samples late: refused; two that only cost power (a stage held by `v` in place of `w`, `w` without `in_en`) pass, as they change no output.

**Gated netlist** (`ctsx/cgi/gd2`): 12.882 mm², 30 598 flip-flops (`gd1` 12.857 and 30 595: the RTL adds three flip-flops, the other 0.02 mm² is the synthesis's own scatter). `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**In the whole, `co13_rx_all`** (netlist `gd3`: this change and the gains' sum of the next entry; the blocks, seed and settings of `co12`): **closes with +0.04 ns** at the typical corner (`co12` +0.08); no setup, hold, routing or antenna violations. The worst path is an input of the chip into the DC filter; between
flip-flops the worst is +0.34. Hold with the blocks' pins, worst: +0.17 typical, +0.08 fast, +0.20 slow; setup at the slow corner −3.07. IR drop on VDD at 54 Mb/s 0.14 %. All 235 938 output values checked are right. Design area 13.056 mm² (`co12` 13.053).

| Mode | Outside the blocks, mW | The whole, `co12` → `co13`, mW |
|---|---|---|
| `rate7` | 110.1 → 101.6 | 196.9 → **188.4** |
| `rate0` | 101.4 → 92.8 | 123.3 → **114.7** |
| `noise` | 79.0 → 70.7 | 86.1 → **77.9** |
| `off` | 36.9 → 37.0 | 44.0 → **44.1** |

**8 to 9 mW less wherever samples arrive**, five times what two placements of one netlist differ by. The list had 4.7 mW for the window's own flip-flops; the rest is the logic behind the window, which switched with it, the clock over it and the oscillator's products. How it divides was not measured. One layout
against one.

### 2026-12-25 · The channel gains' sum in a module of its own: 40 buffers in series in `co11`

`co11`'s worst path after global routing (−0.21 ns) is `u_chan.gsum` → itself: 40 buffers one behind the other inside the sum of the channel's 52 gains, 21 bits behind the gain's rounding, which stood in the block's body against ADR 0011 (an add of 16 bits or more behind another carry chain). The
same register led `co10` after placement (−2.00). It is the flow's repair again, as in detector A's `c_re` (2026-12-01).

`rx_channel_n.sv`: the sum is an `add_alone`. No change of function. **G3**: `make -C hw rx_channel rx_channel_n rx_data rx_data_n lint`: 0 mismatches; a wrong lowest bit and a sum one short at the last bin are refused by `rx_channel`. In the whole: `co13`, the entry before; its clock tree step no longer has this register among its worst paths.

### 2026-12-26 · The half-size clock buffers inside the hardened blocks too: 6 mW less in the decoder at 54 Mb/s, 2 mW at rest

The entry of `co11` gave the whole's clock tree `sg13g2_buf_8` for the flow's `sg13g2_buf_16`; the three blocks still had the flow's. `mt6`, `mv5` and `msa` are the netlists and settings of `mt5`, `mv4` and `ms8` with `CTS_ARGS = -sink_clustering_enable -repair_clock_nets -buf_list sg13g2_buf_8 -root_buf sg13g2_buf_8`; nothing else in the set-up differs (compared). No RTL change.

| Block | Setup, ns, typical | Area, mm² |
|---|---|---|
| Tracker, `mt5` → `mt6` | +0.02 → +0.08 | 0.266 → 0.260 |
| Decoder, `mv4` → `mv5` | +0.18 → +0.16 | 0.843 → 0.811 |
| Symbol block, `ms8` → `msa` | +0.15 → +0.15 | 0.811 → 0.801 |

No routing or antenna violations. Hold between flip-flops is met at three corners. `msa` alone shows −0.24 ns at the slow corner on its inputs (`ms8` −0.14), whose assumed arrival does not scale with the corner; in the whole the same pins have +0.43.

**In the whole, `co14_rx_all`** (the netlist, seed and settings of `co13`, the three new blocks, and up to ten rounds of antenna repair after routing where the flow has five): **closes with +0.06 ns** at the typical corner (`co13` +0.04); no setup, hold, routing or antenna violations. The worst path is an input of the chip
into the packet's age counter; the next one is at +0.30. Hold with the blocks' pins, worst: +0.27 typical, +0.14 fast, +0.43 slow (`co13` +0.17, +0.08, +0.20); setup at the slow corner −3.10. IR drop on VDD at 54 Mb/s 0.15 %. All 235 938 output values checked are right. Design area 13.069 mm² (`co13` 13.056).

| Mode | The three blocks, mW | The whole, `co13` → `co14`, mW |
|---|---|---|
| `rate7` | 86.9 → 78.8 | 188.4 → **180.7** |
| `rate0` | 21.9 → 18.8 | 114.7 → **112.1** |
| `noise` | 7.0 → 5.0 | 77.9 → **75.8** |
| `off` | 7.0 → 5.0 | 44.1 → **42.0** |

6 of the 8 mW at 54 Mb/s are the decoder's. Outside the blocks nothing moved (0.5 mW or less). One layout against one.

**Setting.** `hard/block.sh` takes `CTS_BUF`, `sg13g2_buf_8` unless given; `CTS_BUF=""` leaves the choice to the flow, as for the blocks before these. Checked by running the script with a stub in place of `probe_run.sh`: the line it writes is that of the three runs, and without the setting its configuration has only that line less. The three runs
themselves were started from copies of the older set-ups, not by the script.

### 2026-12-26 · The data path's clock stands still between packets

**Why.** In a noise search `co13`'s clock buffers took 27 mW, 21.9 of them the 946 buffers that stand before any gate and never rest (per cell, shared out among the blocks whose flip-flops they feed). About 6 mW of that feeds `rx_data_n`, which has nothing to do until a packet comes. The synthesis's gates cannot take it: each stands behind those buffers.

**The RTL.** `hw/rtl/lib/clock_gate.sv`, the wrapper ADR 0004 asks for (item 2): a latch and an AND, for the open flow `sg13g2_lgcp_1`. All of `rx_data_n` runs behind one: its clock stops after 255 cycles with no beat offered, no packet open and none waiting for its end; a beat offered starts it in its own cycle, so no output
moves. An FPGA build puts a wire in its place.

**G3**: `make -C hw rx_data rx_data_n rx_top rx_top_n lint`: 0 mismatches, no event moved. The runs of `rx_data` had no silence long enough for the clock to stop (it ran in every cycle), so `rvec` has three more (`silent-behind-*`: 3 000 clocks behind SIGNAL's window, behind the last data window, between two packets). In `rx_top`'s the
clock runs in 59 % of the cycles. Mutants: a clock that may stop in an open packet (107 mismatches in `rx_data`) or before a cut packet's end (5 439 in `rx_top`), and one that a beat starts a cycle late (14) are refused; a shorter wait of 60 or 8 cycles passes: the 255 are a margin, and no output is known to need them.

**Review** (an independent reader): the block against itself with the clock always running, in lockstep over 3.4 million cycles with random gaps, cuts, marks and resets, for 1, 2 and 8 chains: no difference. The bench was a temporary one.

**Gated netlist** (`gd5`, with the decoder of `viterbi.md`, 2026-12-26): 346 clock gates; `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**The set-ups.** `rx_all.sh` and `rx_data_n_area.sh` supply the gate's cell (not run yet since; `co16`'s set-up was made by hand). `synth.sh` refuses a set-up whose copies of sources differ from the source: `co15` had an old one. Tried on a right one, that old one, and one with a parameter changed.

**In the whole, `co16_rx_all`** (netlist `gd5`; the blocks, seed and settings of `co15`): **does not close, −0.03 ns** at the typical corner, one endpoint: inside `rx_data_n`'s CORDIC, `n_im[5]` to `x[14]`. `co15`'s worst path in the CORDIC had +0.49, with the same source of that block. No hold, routing or antenna violations; hold with the blocks' pins,
worst: +0.17 typical, +0.12 fast, +0.25 slow; setup at the slow corner −3.70. IR drop on VDD at 54 Mb/s 0.15 % (`co15` 0.25).

The CORDIC alone (`IN_REG = 1`; Yosys with the flow's speed script, placed and repaired at a 3.5 ns clock, no clock tree, wires estimated) has its worst path between registers at 4.0 ns, where `co16`'s path takes 6.1.

**A second seed misses too: `co17_rx_all`** (`co16` with placement seed 1): **−0.05 ns**, one endpoint, the same path's (`n_re[34]` to `x[12]`). So it is not one unlucky placement. No hold, routing or antenna violations; hold with the blocks' pins, worst: +0.22 typical, +0.13 fast, +0.37 slow; setup at the slow corner −3.74. The path is made shorter in the RTL: `rx_data.md`, 2026-12-27.
The last antenna violation went in the seventh round of repair: the flow's five would have left it.

A tree in place of the ripple over
the leading-one search was tried and dropped: 4.4 ns, slower than what the synthesis makes of the ripple. Mended on the way: `cordic_norm_eq.sh` could not read `cordic_iter.sv` since that has `IN_REG`; it now proves today's normalisation equal to the one before `95975d9` for every input, and refuses one with a shift changed.

The gate's enable, where the beat offered passes a 17-bit comparison in the hand-off first, read at every gate its register `awake_q` reaches (the flow copies the gate; 12 in `co16`, 14 in `co18` below), worst in ns: setup +1.87 typical, +3.41 fast, −0.85 slow, where the whole misses by 3.70; hold +0.62, +0.43, +0.96. In `co18`: setup +2.47, +3.68, +0.25; hold +0.67, +0.45, +1.07. It is not what limits the clock.

Power from recorded switching on each layout's wires, all 235 968 output values checked right in each:

| Mode | `co15` → `co16`, mW | `co17`, mW | `co18`, mW |
|---|---|---|---|
| `rate7` | 147.6 → 148.8 | 149.2 | 148.6 |
| `rate0` | 106.9 → 108.6 | 109.0 | 108.2 |
| `noise` | 74.3 → **66.6** | 66.5 | 64.9 |
| `off` | 40.6 → **33.0** | 32.7 | 31.4 |

About 8 mW less where no packet is, the 6 expected and a little more; 1 to 2 mW more in a packet. `co16` and `co17`, two seeds of one netlist, agree within 0.4 mW; `co15` is one layout, so how much of the rise in a packet is the gate is not known.

**2026-12-27: with the CORDIC's path shortened the whole closes: `co18_rx_all`, +0.11 ns** (netlist `gd6`, the seed and settings of `co16`; `g3.sh rx_top` 0 mismatches). No setup, hold, routing or antenna violations; hold with the blocks' pins, worst: +0.34 typical, +0.21 fast, +0.41 slow; setup at the slow corner −3.65; the flow's design area 12.011 mm²; IR drop on VDD at 54 Mb/s 0.11 %.
Its power is in the table above. Against `co14`, the last whole on `main` before the decoder's memory, the CORDIC and this gate: 180.7 → 148.6 mW at 54 Mb/s, 112.1 → 108.2 at 6 Mb/s, 75.8 → 64.9 in a noise search, 42.0 → 31.4 with only the clock running.

After the clock tree the flow reported −2.53 ns, at a register behind two gates in a row; with the wires of the global route it was −0.04. The figure of that step is the placement's estimate and says little here either.

### 2026-12-27 · The acquisition decision's clock stands still outside a decision

**Why.** In a noise search of `co13`, 3.7 mW of the clock buffers before any gate fed `rx_decide`, which works only from an accepted candidate's strobe to its result. The registers of its arithmetic already hold then; the buffers in front of the synthesis's gates did not rest.

**The RTL.** A `clock_gate` (`hw/rtl/lib/`) over the block but the history's memory and its write address: on from the strobe's own cycle to `dec_valid`'s, and in reset. No output moves. `front_mem_blocks.sh` takes the gate's cell (not run since).

**G3**: `make -C hw decide decide_t1 front handoff rx_top lint`: 0 mismatches, vectors unchanged. Mutants, each refused by at least one gate: the strobe not starting the clock (829 mismatches in `decide`, 480 in `decide_t1`), the clock not kept through the decision and stopped two cycles before its end (the blocks' own checks stop both gates), no clock in reset (stopped by a check in `decide`; `decide_t1` passes).

**Gated netlist** (`gd7`: `gd6` with this change): 348 clock gates; `g3.sh rx_top`: 0 mismatches; with the gates held open refused.

**Review** (an independent reader): no fault. Gated against ungated in lockstep, every output each cycle: two `rx_front` over 180 million cycles (24 576 acceptances, 7 724 resets inside a decision) and two `rx_decide` with the CORDIC's arbiter over 80 million (58 564 and 18 239), W 4, 12 and 16: no difference; five mutants of the enable are caught.
The one input that would tell them apart, a strobe in `dec_valid`'s own cycle, the front cannot give, and the block's check stops on it. The bench was a temporary one.

**The whole, `co19`** (`co18`'s recipe and seed with the netlist `gd7`; checks and power as for `co18`):

| | `co18` | `co19` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.11 / −3.65 ns | **+0.13** / −3.43 ns |
| Hold, typical / fast / slow, with the pins | +0.34 / +0.21 / +0.41 | +0.15 / +0.13 / +0.21 |
| 54 Mb/s | 148.6 mW | **144.8** |
| 6 Mb/s | 108.2 | **104.5** |
| Noise search | 64.9 | **61.4** |
| Only the clock running | 31.4 | **27.4** |
| IR drop, 54 Mb/s | 0.11 % | 0.09 % |

- No routing or antenna violations. In each mode's replay every output value is right (235 968 in all).
- 3.5 to 4.0 mW less in every mode; the estimate from `co13`'s buffers was 3.7. The decision hardly works in any of the four, so the saving is the same in all.
- The enables at the gates behind `busy` (22 of them): setup +3.15 / +4.18 / +1.32 ns (typical / fast / slow), hold +0.63 / +0.40 / +1.04. The data path's gates, behind `awake_q`: +2.03 / +3.37 / **−0.26**. At the slow corner `co18` had +0.25 there; 160 MHz is not met at that corner in either layout, by far more on other paths.

### 2026-12-28 · The buffers in front of the clock gates: 12 mW in every mode; a fifth of it is buffers that drive one buffer

**Where the clock's power is** (`co23`, per cell, without the three hardened blocks; mW):

| | Buffers | Noise search | 54 Mb/s | Only the clock |
|---|---|---|---|---|
| Before any gate | 504 | 12.0 | 12.0 | 12.0 |
| Behind one gate | 5 308 | 2.3 | 7.4 | 0.5 |
| Behind two gates | 4 160 | 0.0 | 5.2 | 0.0 |

Every buffer of the clock is counted; the 13.6 and 23.4 mW in `rx_front.md` are the clock tree step's own (`clkbuf`), without those that later steps put into its long wires.

The 504 end at 390 gates and 343 flip-flops spread over the chip. 7.2 of the 12.0 mW are the two last levels but one, 359 buffers; 202 of the 504 drive one input each.

**Variants of the clock tree step on one placement** (`co22`'s, netlist `gd10`, seed 3), so that no spread between layouts is in the comparison. Buffers of the clock, wires estimated from the placement, activity from `co21`'s recorded replay (the same netlist); mW.
For the present settings the step alone gives 12.0 to 12.1 mW before the gates, and `co23`'s finished layout has 12.0.

| Gates split at | Gathered in squares of | Before the gates | All, noise search | All, 54 Mb/s | Setup skew, ns |
|---|---|---|---|---|---|
| 64 (as now) | – | 12.1 | 15.0 | 24.9 | −1.6 |
| 128 | – | 11.4 | 14.6 | 23.5 | −1.8 |
| 96 | 400 µm | 8.4 | 12.2 | 24.0 | 3.2 |
| 128 | 300 µm | 8.4 | 12.3 | 23.2 | −2.5 |
| **128** | **400 µm** | **8.2** | **12.1** | **23.0** | −2.5 |
| 128 | 600 µm | 8.1 | 12.1 | 23.0 | −2.4 |
| 160 | 400 µm | 8.0 | 11.9 | 32.7 | −3.6 |

- The skew's sign is the tool's, which gives the worse of the two directions. Why 160 costs 32.7 mW in a packet was not looked into.
- The step's own settings give little: leaf clusters to 30 pins and 200 µm 11.5 mW before the gates, to 20 pins and 100 µm 15.2, no leaf clusters 20.1. The ends of the tree are far apart, whatever the grouping.
- **Gathering**, tried and not kept: the gates on the free clock are moved together, one group a square, before the step, and held there during it (the step otherwise moves every gate to where it likes).
- **A trap:** gates put at one and the same point are one sink to the step; it left 255 gates and flip-flops without a clock and gave no error, and the power looked better still. Side by side they all have one; a check after the step refuses the first form.

**Whole layouts of the first form** (`co23`'s recipe, netlist `gd11`, seed 2), after global routing at the typical corner:

| | Split | Gathered | Setup, ns | Endpoints missed |
|---|---|---|---|---|
| `co24` | 128 | 400 µm | −0.99 | 143 |
| `co26` | 128 | 200 µm | −0.84 | 276 |
| `co25` | 128 | – | −0.11 | 5 |

`co24` and `co26` were stopped there: the final slack had been 0.3 to 0.9 ns better than this step's in the layouts before, too little to count on (`co25`: 0.24). In both the worst path starts in `u_dc.out_im` and ends in detector A. In `co26` its launching clock comes 1.1 ns after the capturing one: the gate is held far from its flip-flops, and the wire behind it has a 0.67 ns edge and two more buffers.

**Mended:** each gate at the middle of its flip-flops before the gathering, and gates with other gates behind them left to the step. The same placement and measure as the table above:

| Gates split at | Gathered in squares of | Before the gates | All, noise search | All, 54 Mb/s | Setup skew, ns |
|---|---|---|---|---|---|
| 128 | 200 µm | 11.2 | 14.9 | 23.8 | −1.8 |
| 128 | 300 µm | 10.9 | 14.6 | 23.4 | −1.7 |
| 128 | 400 µm | 10.5 | 14.3 | 23.1 | −1.7 |
| 96 | 300 µm | 10.9 | 14.5 | 23.1 | −2.0 |

- The skew is back at the ungathered 1.8 ns, and so is most of the power: at best 0.3 mW less in a noise search and 0.4 in a packet than the split at 128 alone. Two layouts of nearly one netlist differ by up to 2.3 mW. Not worth a step of our own in the flow; no whole layout was made of it.
- What is left of this is the split at 128 instead of 64: 0.3 mW less in a noise search and 1.4 in a packet, in the estimate.
- **Correction (2026-12-29): the columns "All" of both tables are not to be used,** nor the packet and noise figures of the joined buffers and of the split by distance further down. The sweep's script had two faults. It asked for the power of each buffer by name, and the tool did not find names with brackets in them (the net behind the data path's own clock gate): it warned and left them out, more of them for larger groups.
  And it took the activity from another layout's recording, by net name, while the clones' names mean other nets as soon as the groups change (2026-12-29, clock tree). The column "Before the gates" stands: that clock always runs. So the 1.4 mW for the split at 128 is not shown; `co25` below has 1.1 mW more. The settings kept were measured in whole layouts, each with its own recording (`power.sh`).

**Split at 128, the whole (`co25`)**, against `co23`, the same netlist, seed and placement but for that setting; checks and power as for `co23`:

| | `co23`, 64 | `co25`, 128 |
|---|---|---|
| Setup at 160 MHz, typical / slow | +0.20 / −3.29 ns | +0.13 / −3.50 ns |
| Hold with the blocks' pins, typical / fast / slow | +0.04 / +0.04 / +0.04 | +0.18 / +0.17 / +0.23 |
| 54 Mb/s | **137.6 mW** | 138.7 |
| 6 Mb/s | **97.3** | 98.5 |
| Noise search | 54.7 | **54.1** |
| Only the clock running | 24.5 | **23.5** |
| IR drop, 54 Mb/s | 0.15 % | 0.23 % |

- No setup, hold, routing or antenna violations; all 235 968 output values right.
- The estimate was wrong for the packet: 1.1 mW more, not less. The registers, logic and memories use the same in both; in the clock, the buffers behind one gate take 9.6 mW instead of 7.4. The data path's gate `u_data.u_n.u_clk.u_g` keeps 52 scattered flip-flops and 11 gates of its own, and the step gives them 111 buffers, 49 of which drive one load.
- **64 stays.**
- Splitting by distance as well (a gate of 16 flip-flops or more whose flip-flops fill a box of a half perimeter over 500, 1 000, 1 500 or 2 200 µm), on `co25`'s placement: every one dearer than the same split without it, by 0.6 to 8.8 mW in a packet and 1.2 to 10 in a noise search. Not kept.

**Buffers that drive one buffer.** Of the 504 in front of the gates, 185 drive nothing but another buffer: the step puts them in to even out its levels. Taken out after the step where the joined wire stays under a length; `co25`'s placement, split at 64, clock buffers and gates, mW:

| Joined wire under | Taken out | Before the gates | All, noise search | All, 54 Mb/s | Setup skew, ns |
|---|---|---|---|---|---|
| – | 0 | 12.3 | 16.3 | 26.6 | −1.21 |
| 300 µm | 82 | 10.9 | 14.9 | 25.2 | −1.28 |
| 600 µm | 142 | 10.0 | 14.0 | 24.2 | −1.30 |
| **1 000 µm** | **166** | **9.6** | **13.6** | **23.9** | −1.31 |
| 1 500 µm | 175 | 9.4 | 13.4 | 23.7 | −1.31 |

- The first row's 26.6 mW stand against 26.3 in `co23`'s finished layout.
- Behind the gates there is one such buffer in this layout.
- `CTS_JOIN_SINGLE` in `clock_tree/split_gates.tcl`.

**The whole with 1 000 µm (`co27`)**, all else as `co23`:

| | `co23` | `co27` |
|---|---|---|
| Setup at 160 MHz, typical / slow | +0.20 / −3.29 ns | +0.17 / −3.25 ns |
| Hold with the blocks' pins, typical / fast / slow | +0.04 / +0.04 / +0.04 | +0.03 / **−0.01** / +0.02 |
| 54 Mb/s | 137.6 mW | **134.9** |
| 6 Mb/s | 97.3 | **94.5** |
| Noise search | 54.7 | **51.9** |
| Only the clock running | 24.5 | **21.8** |
| IR drop, 54 Mb/s | 0.15 % | 0.20 % |

- 2.7 to 2.8 mW less in every mode, as the estimate said. No routing or antenna violations; all 235 968 output values right.
- **Not good enough yet: hold misses by 5 ps at the fast corner**, at one pin, `u_chan.shift[3]` into the symbol block. The same pin has the worst hold in `co23` (+0.04), and an input of that block is the worst one in most layouts so far: its clock is late inside, so its inputs must hold 0.7 to 0.8 ns (typical). The repair after the global route leaves the 0.5 ns it is asked for, and the finished layout has 0.03 left.
- `CTS_HOLD_EXTRA` asks for more at a block's clock pin only (a hold uncertainty, kept in the run's SDC). On `co27`'s finished layout 0.2 ns there moves the hold of that block's inputs by 0.2 ns, and no setup path or other block's hold. `corner.sh` takes it off before it measures.

**With 0.2 ns more hold margin at the symbol block (`co28`)**, all else as `co27`:

| | `co23` | `co27` | `co28` |
|---|---|---|---|
| Setup at 160 MHz, typical / slow | +0.20 / −3.29 ns | +0.17 / −3.25 ns | **+0.11** / −3.46 ns |
| Hold with the blocks' pins, typical / fast / slow | +0.04 / +0.04 / +0.04 | +0.03 / −0.01 / +0.02 | **+0.28 / +0.17 / +0.47** |
| Hold at the symbol block's inputs, the same | +0.04 / +0.04 / +0.04 | +0.03 / −0.01 / +0.02 | +0.40 / +0.26 / +0.62 |
| 54 Mb/s | 137.6 mW | 134.9 | **134.9** |
| 6 Mb/s | 97.3 | 94.5 | **94.5** |
| Noise search | 54.7 | 51.9 | **51.9** |
| Only the clock running | 24.5 | 21.8 | **21.8** |
| IR drop, 54 Mb/s | 0.15 % | 0.20 % | 0.20 % |

- No setup, hold, routing or antenna violations; all 235 968 output values right. The margin costs no power that shows.
- Per cell the saving is where it was meant to be: 338 buffers before any gate instead of 504, 9.3 mW instead of 12.0; behind the gates 7.4 and 5.2 mW in a packet as before.
- Both steps are now `rx_all.sh`'s defaults with `SHORT_TREE=1` (`CTS_JOIN_SINGLE`, `CTS_HOLD_EXTRA`; empty turns one off). On the saved placement the script takes out the same 166 buffers, passes over a pin that the netlist does not have, and with both empty does neither.
- The slow corner misses 160 MHz as in every layout.
- **Review** (an independent reader): nothing that breaks the clock network or hides a violation. Taken up: the flow's own hold figure is too low by the margin after such a layout (said in the script), `corner.sh` takes the margin off at whatever pins the run asked for (the figures of `co27` and `co28` are unchanged by it), and figures in this entry.
- **Left in the clock:** 9.3 mW before the gates in every mode. The step's own settings, the split and the gathering are tried above. What feeds these buffers' ends are 343 flip-flops and 390 gates that the logic keeps awake.

## 2026-12-29 · `co30`: the registers that were clocked for nothing, in the whole

`co28`'s recipe and seed with the netlist `gd13` (`rx_front.md` and `rx_data.md`, the same day: the hand-off's counters, the oscillators' table and the data path's wide registers under enables of their own; source at the commit `[R0-19] The data path's wide registers under their own enables`).

| | `co28` | `co30` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.11 / −3.46 ns | **+0.21** / −3.45 ns |
| Hold, typical / fast / slow, with the pins | +0.28 / +0.17 / +0.47 | +0.16 / +0.08 / +0.30 |
| 54 Mb/s | 134.9 mW | 136.2 |
| 6 Mb/s | 94.5 | 95.7 |
| Noise search | 51.9 | **50.7** |
| Only the clock running | 21.8 | **20.9** |
| IR drop, 54 Mb/s | 0.20 % | 0.10 % |

No setup, hold (typical, fast, slow) or routing violations; setup at the slow corner misses as in every layout before. In each mode's replay every output value is right (235 968 in all).

**In a packet the total went up.** By cell, outside the hardened blocks, `co28` → `co30`:

| mW | Noise search | 54 Mb/s |
|---|---|---|
| Flip-flops | 8.75 → 7.61 | 22.48 → 20.61 |
| of them the changed registers | 1.15 → 0.02 | 2.29 → 0.43 |
| Clock buffers | 11.11 → 11.36 | 21.30 → 24.03 |
| Everything else | 18.79 → 18.41 | 31.16 → 31.68 |

- The change gives what was expected in the registers: 1.1 mW in a search, 1.9 in a packet. The clock tree of this layout takes 2.7 mW more in a packet, and with it the whole of that and more. The tree is another one in each layout (`co20`, `co21` and `co23` differed in the same way), so the change is judged by its cells; one layout of each, so the tree's part is seen, not explained.
- **For the next step:** the tree behind the data path's clock gate is where layouts differ by milliwatts in a packet. Until its spread is made smaller, or several trees are built on one placement and the best is taken, savings of 1 to 2 mW in a packet do not show in the total.

## 2026-12-29 · Clock tree: small groups for the data path's own gate

**Where layouts differ in a packet.** The clock buffers of `co28` and `co30` by the gate they hang from, 54 Mb/s: nearly all of the 2.7 mW between the two is in one net, that of the gate over the whole data path (`u_data.u_n.u_clk`). It drives about 350 flip-flops, gates and blocks, spread over the data path's whole area.
`split_gates.tcl` cut it into groups of at most 64; one group of `co30` had 64 buffers for 24 flip-flops (1.84 mW), another 58 for 21 (1.23).

**Trees on two placements,** this net's groups at 64 and at 16, each three times with the other gates' groups at 64, 56 and 72: a change that has nothing to do with this net, to see what is chance. The buffers behind this net's gates, mW, wires estimated from the placement, no recorded activity (the clock through this gate all the time, as in a packet):

| Placement | Groups of 64 | Groups of 16 | Buffers |
|---|---|---|---|
| `gd11`, seed 2 | 5.26, 5.37, 4.80 | 4.62, 4.92, 4.22 | 196 to 247 → 191 to 218 |
| `gd13`, seed 2 (`co30`'s) | 8.76, 9.19, 8.79 | **5.99, 6.03, 4.72** | 347 to 370 → 207 to 253 |

- Groups of 16 are the better ones in all six pairs: by 0.4 to 0.6 mW where the net is cheap, by 2.8 to 4.1 where it is dear. What they give is mostly that the dear case does not come: 4.2 to 6.0 mW, against 4.8 to 9.2.
- The buffers before all the gates, 9.2 to 11.4 mW, move by more than 1 mW by chance alone; with groups of 16, 0.4 to 0.8 more on the first placement (more gates to reach), 0.7 to 2.0 less on the second. The setup skew is no worse (−1.2 to −1.8 ns, against −1.3 to −2.1).
- **A trap, and what it cost:** the earlier trials, those of 2026-12-28 too, took the activity from another layout's recording. It is read by net name, and the clones' numbers mean other nets as soon as the groups change: buffers of one and the same net then took 0.2 or 25 µW. The first choice of 16 was made on such figures; the table above replaces them. A layout's own recording (`power.sh`) has no such fault.
- `CTS_SPLIT_FOR` in `split_gates.tcl` sets the groups of single gates; `rx_all.sh` gives 16 for this one. `co31` (groups of 32) was stopped in the clock tree step.

**The whole, `co32`:** `co30`'s recipe, seed and netlist (`gd13`) with groups of 16 for this one net, nothing else changed.

| | `co30` | `co32` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.21 / −3.45 ns | **+0.42 / −2.97** ns |
| Hold, typical / fast / slow, with the pins | +0.16 / +0.08 / +0.30 | +0.33 / +0.17 / +0.55 |
| 54 Mb/s | 136.2 mW | **132.6** |
| 6 Mb/s | 95.7 | **92.1** |
| Noise search | 50.7 | **49.8** |
| Only the clock running | 20.9 | **20.1** |
| IR drop, 54 Mb/s | 0.10 % | 0.11 % |

- No setup, hold (typical, fast, slow), routing or antenna violations; setup at the slow corner misses as in every layout before. In each mode's replay every output value is right (235 968 in all).
- **By cell, 54 Mb/s,** the buffers behind this net's gates: `co28` 4.79 mW (groups of 64, 247 buffers), `co30` 8.22 (64, 360), `co32` 5.44 (16, 253). So 2.8 of the 3.6 mW against `co30` are in this net; against `co28` it saves nothing, `co28`'s was a cheap one.
- **What the whole shows and what not:** `co32` is the best layout so far in power and in slack, and the setting does no harm. That the setting is the cause rests on the trees above, not on one layout against one. The 0.9 mW in a noise search are not from this net, whose gate is closed there, and may be chance; so may the slack.

## 2026-12-29 · Clock tree: one gate before the flip-flop memories

**Why.** The clock buffers before all the gates take 9.0 mW in `co32` in every mode. 308 of `gd13`'s 422 clock gates hang there, and 154 of these are the word gates of two memories in flip-flops: the search's ring (81 words) and the C delay line (73). One word is written every 8 clocks.
One clock gate before the words of each memory, open for a write (`ram_1w1r.sv`, `ram_1w2r.sv`; test and review in `memory.md`), leaves 156 gates on the always running clock (`gd14`: 424 gates, the same 30 995 flip-flops, 290 always clocked). `g3.sh rx_top`: 0 mismatches, refused with the gates held open.

**Trees with and without, on one placement each time.** The gates are taken out again in the placed netlist and their loads hung on the free clock; the other gates' groups are changed from trial to trial to see what is chance. Buffers before the gates, mW, wires estimated from the placement:

| Groups | without | with the memories' gates | difference |
|---|---|---|---|
| placement of `co34`: 64 | 12.16 | 10.35 | −1.81 |
| 56 | 12.12 | 10.84 | −1.28 |
| 72 | 11.83 | 10.38 | −1.45 |
| placement of `co35`: 48 | 8.93 | 7.86 | −1.07 |
| 56 | 8.74 | 7.84 | −0.90 |
| 60 | 8.61 | 7.85 | −0.76 |
| 64 | 9.54 | 8.98 | −0.56 |
| 68 | 8.52 | 7.74 | −0.78 |
| 72 | 9.67 | 8.98 | −0.69 |
| 80 | 9.36 | 9.11 | −0.25 |

- Less in all ten pairs: 1.5 mW on the first placement, 0.7 on the second. About 0.15 mW goes back to the buffers now behind the two gates, which run one clock in eight.
- The word gates themselves took 0.40 mW in `co32`'s noise search (recorded activity); `co36` below shows what is left of it.
- **Compare on one placement.** Against the trees on `gd13`'s placement (9.4 to 9.6 mW) the change first looked like a loss of 1 mW: two placements differ by more than the effect.

**The slack after the clock tree does not judge a run; the one after global routing says more.** `co34` (the memories' gates, seed 2) was stopped after its clock tree at −1.48 ns. That was a mistake: finished layouts had been later at that step. Setup, ns, typical corner, from the flow's own reports:

| Run | after the clock tree | after global routing | finished |
|---|---|---|---|
| `co18` | −2.53 | −0.04 | +0.11 |
| `co19` | +0.30 | 0.00 | +0.13 |
| `co20` | −2.86 | −0.08 | +0.18 |
| `co25` | −1.64 | −0.11 | +0.13 |
| `co28` | −1.17 | +0.11 | +0.11 |
| `co30` | +0.11 | 0.00 | +0.21 |
| `co32` | +0.03 | +0.06 | +0.42 |

`co24` and `co26` (2026-12-28) were stopped on the second column, −0.99 and −0.84, not on the first. Nothing is known of `co34`'s timing, for or against the change.

**Tried and left out: the same for four small stores** (detector B's 48 powers, detector A's 16, the hand-off's buffer and flags; 68 gates fewer on the free clock, `gd17`). On `co35`'s placement, against the memories' gates alone, in the order of the table: −0.14, +1.81, +1.76, −0.41, −0.16, −0.50, −0.86 mW. Five times a little less, twice a tree of another shape and much dearer: no gain on average (+0.2), so no reason for a gate by hand (ADR 0004, item 2).
The RTL passed all its gates and a review and is kept on the branch `r0-19-word-stores`, not merged.

**The whole, `co36`:** `co32`'s recipe with the memories' gates (netlist `gd14`, source tree `src-rg1`) and placement seed 3. Two things differ from `co32`, the gates and the seed.

| | `co32` | `co36` |
|---|---|---|
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.42 / −2.97 ns | +0.11 / −3.46 ns |
| Hold, typical / fast / slow, with the pins | +0.33 / +0.17 / +0.55 | +0.35 / +0.20 / +0.56 |
| 54 Mb/s | 132.6 mW | 132.0 |
| 6 Mb/s | 92.1 | 91.4 |
| Noise search | 49.8 | 50.5 |
| Only the clock running | 20.1 | 19.7 |
| IR drop, 54 Mb/s | 0.11 % | 0.15 % |

- No setup or hold violations at the typical corner, no hold violations at the fast and the slow one, no routing violations; setup at the slow corner misses as in every layout. In each mode's replay every output value is right (235 968 in all).
- **By cell, traced through the netlist** (the same in a noise search and at 54 Mb/s): the memories' word gates take 0.08 mW where they took 0.42, and their new gates 0.02. The buffers on the free clock before all gates take 8.74 mW (391) against 9.04 (403).
- **What the whole shows and what not:** the change does no harm and its own cells take less. The totals move by −0.7 to +0.7 mW, which is no more than two placements differ by; that the clock tree gains rests on the ten pairs above. `co36` is not the better layout: `co32` keeps the best slack.

## 2026-12-31 — R0-19: detector A keeps its windows in one memory instead of three

**0.37 mm² less in the present receiver, the same bits.** `det_a` kept three windows: the products of the last 64 samples, their powers, and the energy sums S of the last 144. In the flow they were six SRAM macros, 0.499 mm², the two of 512 words filled to a half with the same words. The three have 448 words of at most 31 bits: they fit one macro of 512 × 32.

**How.** A sample comes once in 8 clocks (ADR 0008). In the clocks behind sample n the block writes its four words and reads the six that sample n + 1 needs, all of samples n − 47 and older, so nothing is read that was just written. The words wait in registers that took the place of stage 1's and stage 3's copies. The schedule is in `det_a.sv`'s header.

**A narrower contract:** `det_a` now needs 7 clocks a sample; before, it took one every clock. The front never gave it more than one in 8 (`ltf_corr` needs 8). A sample too soon stops the simulation. The gates `det`, `det_y` and `det_b` fed samples back to back and now feed them every 8 clocks, with the same irregular gaps on top.

**G3**, all on the committed vectors, which did not change: `det`, `det_y`, `det_b`, `det_ge`, `latch`, `front` 0 mismatches; `scripts/check.sh` green.
- **Mutants, 16 of 16 fail:** each address off by one sample or in another window's words, S not written, S or a product a bit short, the counts at 80 and 144 off by one or left out, the two S registers without a reset. Two of them, the counts one late, fail in `det` only.
- The first run had one mismatch a segment: at the first sample after a reset nothing has been read for it, and S(n − 80) was the run before's. The two registers got a reset.
- **`latch` lost its edge and has it back.** It ran `rx_latch`'s contract, D_SAMPLES samples in 25 clocks, at 5 samples of 5 clocks, which `det_a` no longer takes; the next nearest had 2 clocks to spare, and the review showed that a CORDIC two clocks late passed. Now three samples take 25 clocks (R = 25/3): a result one clock late stops the gate.
- **Review** (independent, no defect in the block): old and new side by side, every clock compared, 16 runs of 10⁶ samples with 7 to 20 clocks between them and resets at any moment: 0 differences; 4 of 4 mutants caught.

**The detector alone**, IHP SG13G2, 160 MHz, typical corner, the same set-up (runs `dm2`, `dm3`; source trees `src-fd1`, `src-dm1`):

| | three memories | **one** |
|---|---|---|
| Cells and macros after synthesis | 1.166 mm² | **0.815** |
| placed and routed | 1.207 | **0.840** |
| of it macros | 0.499 (six) | 0.151 (one) |
| Core at the same utilisation | 2.91 | 2.03 |
| Setup / hold at the end | +0.44 / +0.15 ns | +0.46 / +0.21 |
| Routing violations | 0 | 0 |

**The whole, `co37`:** `co36`'s recipe and placement seed with this detector (netlist `gd18`, source tree `src-dm2`), the macro on the left edge, the core 0.84 mm² smaller.

| | `co36` | `co37` |
|---|---|---|
| Cells and macros | 12.01 mm² | **11.66** |
| of it macros and hardened blocks | 6.27 | 5.92 |
| Setup at 160 MHz, typical / slow, with the blocks' pins | +0.11 / −3.46 ns | +0.12 / −3.54 ns |
| Hold, typical / fast / slow, with the pins | +0.35 / +0.20 / +0.56 | +0.24 / +0.11 / +0.42 |
| 54 Mb/s | 132.0 mW | 133.5 |
| 6 Mb/s | 91.4 | 92.9 |
| Noise search | 50.5 | 51.9 |
| Only the clock running | 19.7 | 19.5 |
| IR drop, 54 Mb/s | 0.15 % | 0.13 % |

- No setup or hold violations at the typical corner, no hold violations at the fast and the slow one, no routing or antenna violations; setup at the slow corner misses as in every layout. In each mode's replay every output value is right (235 968 in all).
- **The power does not fall, it rises by 1.4 to 1.5 mW whenever samples come.** 1.1 to 1.3 of it is in the memories: the one macro is written four times and read six times a sample. The area is the gain, not the power.

**Looked at and left:** `rx_decide`'s history is two macros of 512 words with the same content (0.15 mm² each), read twice a clock. One would need about 60 clocks more by count: the coarse sum 16 (with a store of 16 samples), the fine sum's reads in the rotation's gaps and behind it the rest. The decision takes 366 of its 460 clocks (398 at W = 16, `rx_decision.rs`); some 6 % would be left for the CORDIC's waits, or less. Not worth 0.13 mm².

**Next, from the same look:** the multipliers of `det_a`'s third stage (0.22 mm²) work one clock in eight. Taken in two halves they would be half as many, for one clock of the event's latency. The front stood at 4.5 mm² of cells when last built alone (2026-11-30), against the 2.5 of ADR 0008.

## 2026-12-31 — R0-19: the latch's delay line in one memory

**0.38 mm² less placed, the same bits at the same clocks.** `rx_latch` keeps detector A's C of the last 72 samples, 64 bits each, and read two of them in the clock it wrote one. With two read ports and more than 32 bits a word no macro of the flow fits, so the line was 4 672 flip-flops, 0.522 mm², the largest thing of the front that was no arithmetic. It showed when the front was read by module (run `fs1`, synthesis only: 4.75 mm², source tree `src-df2`).

**How.** One `ram_1w1r` of 256 words of 32 bits, one macro of 512 × 32. C's parts are written in two clocks; the four words of the next sample's sum are read in the four clocks from this sample's `d_valid` on, each into a register, and one adder behind the registers makes both parts of it. The block now needs 6 clocks between samples (`det_a` asks for 7); samples closer than that stop the simulation.

**A first version added straight from the memory's output, and that was too slow.** Alone it closed with +0.13 ns (run `lm2`, `src-lm1`). In the whole receiver it was at −2.33 ns after placement, from the macro to the two sums (run `co39`, `src-ds2`, stopped there). A macro gives its word some 3 ns into the clock, and in the whole it stands far from the adder. The registers are 33 flip-flops more.

**The latch alone**, IHP SG13G2, 160 MHz, typical corner (runs `lm0`, `lm3`; source trees `src-df2`, `src-rm3`):

| | flip-flops | **one memory** |
|---|---|---|
| Cells and macros after synthesis | 0.564 mm² | **0.196** |
| placed and routed | 0.589 | 0.207 |
| Setup / hold at the end | +1.17 / +0.29 ns | +2.01 / +0.20 ns |
| Routing violations | 0 | 0 |

**G3** on vectors that did not change: `latch`, `search`, `front`, `decide`, `rx_top` 0 mismatches.
- **Mutants:** 12 of 13 fail in `latch`. The one that passes, no read after an event, changes nothing: the sample after an event cannot have one.
- **Review** of the first version (independent, no defect in the block): old and new side by side, C random and at full scale, samples 5 to 16 clocks apart, irregular, and after long gaps, 40 resets a run: 0 differences. It found that the new macro had no place in the whole's floor plan, where the run would have stopped; it now stands beside detector A's (`rx_all_macros_edge2.tcl`). The same comparison was run again by the author on the version with the registers: 6 to 16 clocks apart, irregular from 7 up, and after gaps of 5 000 clocks, 0 differences.

**Not measured yet:** the whole receiver with the registers, and its power. It is being laid out together with three more changes to the front that wait behind this one.

## 2026-12-31 — R0-19: detector A's squares in two clocks, half the multipliers

**0.11 mm² less, the same bits, the event one clock later.** `det_a`'s third stage made |C|² and P1·P2 in one clock of the eight a sample has: for each of C's two parts hi², lo² and hi·lo, and P1 by each half of P2, eight multipliers. Four now make them in two clocks: the real part and P2's lower half, then the imaginary part and the upper half. Their operands stand still from one sample to the next.

**The detector alone**, IHP SG13G2, 160 MHz, typical corner, the same set-up (runs `dm3`, `df1`; source trees `src-dm1`, `src-df1` = 95a0dc2's RTL, whose logic is the present one):

| | before the memory | one memory | **and four multipliers** |
|---|---|---|---|
| Cells and macros after synthesis | 1.166 mm² | 0.815 | **0.704** |
| placed and routed | 1.207 | 0.840 | **0.733** |
| Core at the same utilisation | 2.91 | 2.03 | 1.75 |
| Setup / hold at the end | +0.44 / +0.15 ns | +0.46 / +0.21 | +0.51 / +0.24 |
| Routing violations | 0 | 0 | 0 |

**What the clock costs.** The event comes 6 clocks after the sample at `det_a`'s input, not 5, so `rx_latch`'s contract is D_SAMPLES·R ≥ 26, not 25 (ADR 0006's note; Q46). At the schedule in use, D = 4 and R = 8, 6 of 32 clocks are left; what the note allows, D = 3 from R = 9 and D = 4 from R = 7, stays. The decision's schedule does not move: `clear` is taken in the same clock as before, now the second of the squares.

**G3:** `det`, `det_y`, `det_b`, `det_ge`, `latch`, `search`, `decide`, `front`, `handoff`, `rx_top`: 0 mismatches. Of the vectors only `decide.txt` changed.
- The latch and the decision now ask the CORDIC in the same clock at other back-offs than before: with the testbench's clock pattern at W = 16 (coarse) and W = 4 (fine), no longer at 12. The generator looks for a coarse wait at 16. The file holds 2 waits where it held 11; an arbiter that ignores the latch fails at both.
- **Mutants:** 9 fail in at least one gate. Two pass and change nothing: the real and the imaginary part exchanged (their squares are added), and `clear` also taken a clock later (the decision never gives it there).
- `latch` at its edge, three samples in 26 clocks: 0 mismatches; in 25 the simulation stops.
- **Review** (independent, no defect): old, a clock later, against new, side by side, six runs of 1.5·10⁶ samples 7, 8 and 7 to 36 clocks apart, `clear`, threshold and resets at random: 0 differences; 3 of 3 mutants caught.

The whole receiver is laid out with the next changes, not with this one alone (its gated netlist `gd19`: `rx_top` 0 mismatches). The front's six multipliers of the products (0.105 mm²) also work one clock in eight.

## 2026-12-31 — R0-19: the decision's squares on two multipliers instead of six

**0.34 mm² less, the same bits, the decision a clock later.** For each pair of correlations c1, c2 `rx_decide` squared both parts of c1, c2 and c1 + c2 at once, with six multipliers of 27 and 28 bits, 0.45 mm². A correlation comes once in 4 clocks at the fewest. Now |c1|² goes into the confirmation as c1 comes, |c2|² as c2 comes, and |c1 + c2|² into the coherence a clock behind it, all on one pair.

**The schedule** is 8·w + 271 clocks, not 270 (ADR 0008's text; Q46): 367 of 460 at W = 12, 399 at W = 16. Below W = 5 the fine sum's branch is the longer one and nothing moves.

**Area**, the front by module, synthesis only (runs `fs1`, `fs2`; source trees `src-df2`, `src-ds1`):

| | before the latch's memory | **with it and this** |
|---|---|---|
| `rx_decide` | 1.878 mm² | **1.543** |
| `rx_latch` | 0.566 | 0.196 |
| `det_a` | 0.708 | 0.708 |
| `ltf_corr` | 0.581 | 0.581 |
| `rx_search` | 0.473 | 0.473 |
| `det_b` | 0.365 | 0.365 |
| The front | 4.754 | **4.049** |

ADR 0008's target is 2.5 mm². The largest parts left: the decision's correlator 0.65, its history 0.30, the search's ring in flip-flops 0.31.

**G3:** `decide`, `decide_t1`, `front`, `handoff`, `rx_top` 0 mismatches. In `decide.txt` only the decisions' cycles changed. The schedule model's tests keep the new count, worked by hand, and the refusals on both sides of the budget.
- **Mutants:** 12 fail in `decide`, among them the counterparts of four that lint alone had stopped. One passes: the square's upper eight bits of 56 taken as 0. No vector reaches them (the largest confirmation is one of 47 bits), nor did any before this change. What holds them is the review's comparison below, with correlations at full scale.
- **Review** (independent, no defect): old and new side by side for nine values of W, 600 decisions each, a fifth of them reset in the middle, correlations also at full scale: 0 differences, the result one clock later from W = 5 on.

**Not measured yet:** a layout with it, and its power.

## 2026-12-31 — R0-19: the search's ring in the open flow's memories

**0.15 mm² less, the same bits, the decision one more clock later.** `rx_search` keeps its last 81 energies of 44 bits in a ring, which `rx_decide` reads back to find T1. The flow's small macro has 64 words, so the ring was flip-flops, 0.310 mm².

**How.** Only the flow's memory body changed for the ring (`tools/syn/ihp_sg13g2/ram_1w1r.sv`; `hw/rtl` keeps its generic one): a memory of 65 to 128 words wider than 32 bits is two banks of 64 words, two macros of 64 × 22 each. The bank that was read is remembered with the read.

**The macro's word comes late, so it has a register.** Run `fr3` (the front alone, `src-rm1`) was at −0.40 ns after global routing, from the ring's macro through the comparison with 7/8 of the maximum to T1 (11 endpoints; stopped there). A register behind the comparison took the path off the front's worst (`fr5`, `src-rm3`), but in the whole it was again at −0.70 ns after placement and −0.08 with the clock tree (`co40`). A register behind the word was worse, −0.96 ns with the clock tree (`co41`, `src-rm4`): what the comparison says opens the clock gate of T1's register, and a gate's clock comes earlier than a flip-flop's, here 4.3 ns against 5.1. Now the word is compared in four parts of 11 bits before the register, and the parts are put together behind it. The clocks are the same.

**The schedule** is 8·w + 272 clocks: 368 of 460 at W = 12, 400 at W = 16 (Q46). The decision's requests meet the latch's at the CORDIC at W = 12 and W = 4 with the vectors' clock spacing, and `decide.txt` holds both.

**Area**, synthesis only (runs `fs2`, `fr3`): the ring 0.310 → **0.159 mm²**, the front 4.049 → **3.898**. ADR 0008's target is 2.5.

**The front alone with all five changes**, placed and routed at 160 MHz, typical corner (run `fr5`, `src-rm3`, the register behind the comparison): cells and macros 3.90 mm² after synthesis, 4.38 mm² placed and routed (0.76 of it macros), setup +0.37 ns, hold +0.37 ns, no routing violations.

**G3:** `ram`, `ram_asic`, `latch`, `decide`, `decide_t1`, `front`, `handoff`, `rx_top` 0 mismatches; `g2_rx_decision` 8 of 8; `scripts/check.sh` "all gates green" at `65f08e3`.
- **Mutants of the memory:** 3 of 5 fail in `ram_asic`. The two that pass change nothing a user can see: the bank's register clocked at every clock, and both banks read. The bench had been blind to a bank chosen by the wrong clock's address; address and enable now move after the edge.
- **Mutants of the split comparison and its register:** 14 of 14 fail in `decide_t1`, 12 of them in `decide` too.
- **Review** (of the version with the register behind the comparison): independent, no defect found. Old and new side by side with random stimulus: `rx_decide` at eight values of W from 1 to 16, about 128 000 results and 64 000 resets in flight; `rx_latch` at 6 to 11 clocks a sample, 400 000 samples a run; the whole front on the vectors' streams with random gaps and resets, also with the macros' models: 0 differences. At 5 clocks a sample the latch's sums are wrong and its check stops the run, so 6 is the true limit; the committed `latch` vectors come no closer than 7. Two comments that were wrong are corrected.

**In the whole's floor plan** the four macros stand in the left column, two below and two above detector A's and the latch's. **Not measured yet:** the whole receiver with it, and its power.

## 2026-12-31 — R0-19: two paths that kept the whole receiver from its clock

**With all five changes of the front the whole did not meet 160 MHz.** Runs `co40` to `co44`, different netlists and seeds, setup slack of the worst path of each kind behind the clock tree, typical corner:

| Path | `co40` | `co41` | `co42` | `co43` | `co44` |
|---|---|---|---|---|---|
| `dc_block`'s output through a product and the pair's sum to detector A's stage 1 | −0.76 | −0.85 | −0.55 (global routing) | −0.08 | −1.03 |
| the reset, or the symbol index through `drop`, into the clock gates of `rx_channel_n`'s pilot gains | none seen | none seen | −2.05 | −1.64 | −1.09 |

After global routing `co42` had −0.31 ns by the flow's own figure and `co43` −0.54; both were stopped there. No layout of the whole with the five changes has met timing so far.

**The two cures**, neither costs a clock:
- **Detector A:** the six products are registered as they are, and stage 2's sums take both products of a pair (one operand more each). The pair's own sum is made behind the registers, for the memory and the 16 words alone.
- **Pilot gains:** `pg` has no reset and no `drop` any more. Each is written before `chan_valid` in every packet, and nothing reads it earlier.

**G3** at `5b9778d`: `det`, `det_y`, `det_b`, `det_ge`, `latch`, `search`, `front`, `rx_channel`, `rx_channel_n`, `rx_symbol_n`, `rx_data`, `rx_data_n`, `rx_top` 0 mismatches.
- **Mutants:** detector A, 9 of 9 fail in `det` and in `det_y`. Pilot gains, 3 of 5 fail in `rx_channel_n`; the two that pass change no result: written a clock early (the second pass writes over it), and the four in reverse order (one transceiver uses only the sums of the pairs 0 + 3 and 1 + 2).
- **Review** (independent, no functional defect), old and new RTL side by side with random stimulus, 0 differences: the ring's comparison in four parts (about 5 800 results at each of W = 4, 12, 16), detector A (787 000 samples, full scale and −4096 included), `rx_channel_n` (1/1, 2/1, 2/2 and 4/2 chains/transceivers, about 5 600 packets and 15 000 drops or resets each). It found one comment without its bound: 8·w + 272 holds from w = 5 on, w + 302 below (306 at W = 4); corrected here and in ADR 0008's note.

**With the two cures the whole meets 160 MHz.** Two runs of one netlist (`gd25`, source tree `src-sp2`) that differ in the placement seed, `co45` with +0.19 ns and `co46` with +0.22 ns at the end, both without a routing or antenna violation left. A third seed, `co47`, had −0.05 ns after global routing and was stopped there. `co37` is the last layout before the five changes and the latch's memory:

| | `co37` | `co46` |
|---|---|---|
| Cells and macros | 11.66 mm² | **10.84** |
| of it macros and hardened blocks | 5.92 (14) | 6.23 (19) |
| Flip-flops outside the hardened blocks | 30 956 | 22 333 |
| Setup at 160 MHz, typical / slow | +0.12 / −3.54 ns | +0.22 / −3.32 ns |
| Hold, typical / fast / slow, with the pins | +0.24 / +0.11 / +0.42 | +0.32 / +0.19 / +0.53 |
| 54 Mb/s | 133.5 mW | 137.3 |
| 6 Mb/s | 92.9 | 96.8 |
| Noise search | 51.9 | 55.5 |
| Only the clock running | 19.5 | 19.4 |
| IR drop, 54 Mb/s, worst (average) | 1.6 mV, 0.13 % (0.03 mV) | 2.9 mV, 0.24 % (0.03 mV) |

- No setup violation at the typical corner, no hold violation at any of the three; setup at the slow corner misses as in every layout. In each mode's replay every output value is right (235 968 in all).
- **0.82 mm² less, and 3.6 to 3.9 mW more whenever samples come.** The memories take 4.6 mW more in all three modes; the logic and the clock give back up to 1.0. As with detector A's windows, the gain is the area, not the power.
- The worst path now runs from the search's largest energy to the decision's register `gd_t`.
- **The second placement says the same.** `co45`: +0.19 / −3.40 ns, hold +0.26 / +0.15 / +0.50, 10.84 mm², 137.2 / 96.7 / 55.3 / 18.7 mW in the order of the table, IR drop 0.13 %, every output value right. So `co46`'s 0.24 % belongs to its placement, not to the netlist.

## 2026-12-31 — R0-19: SIGNAL's window flags in registers of their own

**No change of behaviour, no clock more, a shorter head of the receiver's longest control path.** After the two cures above, the worst path after placement in two runs of the whole of three (`co45` −2.07 ns, `co46` −0.44; netlist `gd25`) started at `rx_data_n`'s count of windows `idx_q`. It went through "more than 2" and "no data window yet" into `rx_end`, and from there as `drop` into every block of the data path in the same clock. In `co46` the comparison took 1.1 of the path's 6.6 ns.

Two flags now follow the count: `sig_done` (`idx_q` > 2) and `sig_last` (`idx_q` = 3, the same as no data window behind SIGNAL's). They are set on the edge that completes a window and cleared by a packet's first beat.

**G3** at `e64d01a`: `rx_data`, `rx_data_n`, `rx_top`, `rx_top_n` 0 mismatches. A check in the simulation stops it when a flag and the count disagree inside a packet.
- **Mutants**, with that check taken out: 3 of 4 fail in `rx_data` (`sig_done` a window early, `sig_last` kept up, `sig_last` a window late). `sig_done` not cleared by a new packet passes every vector: none has a mark before SIGNAL's window in a run's second packet or later. The new check stops the simulation on it.
- **Review** (independent, no defect): the old and the new `rx_data_n` (one chain) in lockstep with random packets, gaps, cuts and resets, about 93 million cycles and 42 000 packets, 10 700 marks before SIGNAL's window in a run's second packet or later among them: 0 differences. That stimulus catches the fourth mutant too.

**Synthesis** of the whole (netlist `gd26`, source tree `src-sp3`): 275 clock gates and 22 335 flip-flops, two more than `gd25`. `clock_gate/g3.sh rx_top` on it: 0 mismatches on 92 816 samples, and the four netlists with a clock gate held open are refused.

**Not measured yet:** a layout with it. The whole meets 160 MHz without it (`co46`).

## 2026-12-31 — R0-19: the hand-off's offset estimator with four multipliers instead of sixteen

**0.24 mm² less, the same offsets in the same clock.** `dc_estimate` makes S = A·Σ₂ − e·Σ₁ and S·d* once a packet. Its sixteen half-width products each had a multiplier of their own, at work for a few clocks of a packet; each chain of the hand-off has such a block.

**How.** Three complex products X·K are made one after the other by the same four multipliers, a component of X against K, then the other one against K turned by a quarter. Two of them need only the first long symbol's sum and the CFO word: |d|² = d*·d (two squarers less) and Σ₁·e. That sum is there 64 clocks before the second, so they are made in between: a new input `first`, 9 clocks before `start` at least, takes the place of `pre`. Behind `start` only S·d* is left. S is made in `start`'s own clock, a clock earlier than before, and that pays for the second pass through the multipliers. `done` stays 17 clocks after `start`; no contract of the hand-off changes.

**Area** of the whole, synthesis only (netlists `gd26`, `gd27`; source trees `src-sp3`, `src-sp4` = b4713dc):

| | sixteen | **four** |
|---|---|---|
| The whole | 10.733 mm² | **10.492** |
| Flip-flops outside the hardened blocks | 22 335 | 22 004 |

**G3** at 602f176: `dc_estimate` (1 736 vectors, 248 estimates abandoned), `handoff`, `handoff_n`; at b4713dc, the same logic, also `rx_top` and `rx_top_n`: 0 mismatches. No vector changed. The test bench gives every input garbage outside the clocks in which the contract asks for it.
- **The synthesised whole** (`gd27`, `clock_gate/g3.sh rx_top`): 0 mismatches on 92 816 samples; the four netlists with a clock gate held open are refused.
- **Mutants:** 12 of 12 of the estimator fail in `dc_estimate`. In the hand-off, no `first` at all and one that takes the first sum before its last word fail in `handoff`; a `first` one clock early changes nothing, because the sum is read five clocks behind it.
- **Review** (independent, no functional defect): old and new estimator side by side on 12 million random and extreme inputs, old and new hand-off in lockstep for 200 million clocks with 211 000 declarations and 13 300 resets, one and two chains: 0 differences. It found the simulation's check of the contract too weak, a second `start` for one `first` passed; corrected, and the corrected check stops both kinds of misuse.

## 2026-12-31 — R0-19: detector B's squares on one multiplier

**0.036 mm² less in the block, the same bits, no contract changed.** `det_b` squared both parts of m in one clock of the eight a sample has, with a multiplier each, and since detector A takes its squares in two clocks it was ready a clock before it was asked. One multiplier now makes both squares, the real part's first; B's event comes a clock later, in the clock of A's. The front's event, the latch's contract and every later clock stay. `det_b` itself now needs two clocks between samples; the front has eight.

**Area**, synthesis only (source trees `src-sp4`, `src-sp5`):

| | two | **one** |
|---|---|---|
| `det_b` alone, the front by module (`fr10`, `fr11`) | 0.365 mm² | **0.329** |
| The front, by module | 3.912 | 3.874 |
| The whole, flat (`gd27`, `gd28`) | 10.492 | 10.496 |

**The whole's figure does not show it.** The multiplier is gone there too (0.034 mm²), but the flat logic around it came out 0.04 larger. A change of this size cannot be read from one netlist of the whole.

**G3** (`make -C hw det_b front decide handoff rx_top` at cedbc08): `det_b` with the clocks of num, E and the event one later, the others as they were, 0 mismatches; no vector changed. The synthesised whole (`gd28`): 0 mismatches on 92 816 samples, the four netlists with a clock gate held open refused.
- **Mutants:** 4 of 4 fail in `det_b` (the real part squared twice; the imaginary square taken a clock early; the history written a clock early; the real square off by one), and B's event one more clock late fails in `front`.
- **Review** (independent, no functional defect): old and new front in lockstep for 720 million clocks, 70 million samples and 15 594 resets, detector B's event 667 047 times, 8 956 of them with A's: 0 differences in any output. `theta_b` is read a clock later than before, which only a write with B's search on could show, and the contract excludes that. The test bench's sample before a reset now meets all five stages.

## 2027-01-01 — R0-19: the data path's clock gate off the reset's net

**No layout of the netlist `gd27` closed.** `co48` and `co49` (the whole with the five merged changes and the hand-off's estimator on four multipliers; seeds 1 and 3, set-up `cp30`) stood at −0.20 and −0.33 ns after the repair of the global route and were stopped there.

**The worst path of `co48`** at that step was the reset: 6.35 ns from its register to the gate in front of the data path's clock (−0.34 ns). The net resets the whole receiver, and the gate's enable took it directly.

**The change:** the enable loses `!rst_n`. `awake_q`, a register on the free clock, is set at the reset's first edge and starts the clock at the second. **A reset now lasts two cycles at least**; `rx_data_n` and the modules above it say so at their pins, and a check in simulation stops on a shorter one. A receiver that is reset while its clock is running sees no difference. `rx_decide`'s gate still takes the reset directly.

**G3** (`make -C hw rx_data rx_data_n rx_top rx_top_n lint` at 83c0ff6): 0 mismatches, no vector changed.
- **The gate did not test the new path.** With a reset that no longer wakes the clock, `rx_data_n` and `rx_top_n` still passed: from the one power-up state they start in, the clock was running. `rx_data_n` now also runs a short packet from 32 random power-up states; that mutant fails 7 of them.
- **Review** (independent): old and new in lockstep, 18 180 resets of 2 to 40 cycles at random moments, 5 810 of them with the clock asleep: 0 differences in any output from the reset's second edge on. During the first two cycles after power-up, an output's garbage can last one cycle longer than before. It found the length check blind to half the one-cycle resets at power-up; the check now keeps a 32-bit mark instead of a bit.
- **The synthesised whole** (`gd29`, source tree `src-sp6` = 83c0ff6, set-up `cp32`; ded5ab5 changes only the simulation's check and comments after it): 0 mismatches on 92 816 samples, the four netlists with a clock gate held open refused. 22 004 flip-flops, 278 clock gates.

**Looked at and left: the two correlators** (`ltf_corr` 0.58 mm², `ltf_corr1` 0.65, by module). They cannot be one: the shadow search runs during a decision (ADR 0006). `ltf_corr1`'s products over 8 clocks instead of 4 would take 96 clocks more at w = 12, and the decision has 92 to spare (368 of 460, ADR 0008).

## 2027-01-01 — R0-19: the hardened blocks placed denser

**More than half of the three hardened blocks' place was empty.** They stand in the whole with 5.01 mm² of footprint, which the figure "cells and macros" counts in full, and hold 2.0 mm² of cells and SRAMs: they were placed at 40 % of their core, the setting of the first probe. The same netlists at higher settings (`CORE_UTILIZATION`; the placement's density 0.13 above it, 0.11 at 75 %), nothing else changed:

| Block, run | Setting | Footprint | Setup, typical | Hold, typical | Power, default activity |
|---|---|---|---|---|---|
| Tracker `mt6` (in the whole) | 40 % | 0.683 mm² | +0.08 ns | +0.27 | 21.6 mW |
| `mt7` | 55 % | 0.504 | +0.07 | +0.28 | 22.1 |
| `mt8` | 65 % | 0.430 | +0.07 | +0.30 | 21.5 |
| `mt9` | 75 % | **0.376** | +0.08 | +0.30 | 21.7 |
| Symbol block `msa` (in the whole) | 40 % | 2.092 | +0.15 | +0.42 | 5.6 |
| `msb` | 55 % | 1.534 | +0.06 | +0.43 | 5.5 |
| `msc` | 65 % | **1.305** | +0.10 | +0.46 | 5.5 |
| Decoder `mvb` (in the whole) | 40 % | 2.238 | +0.47 | +0.29 | 62.9 |
| `mvc` | 55 % | **1.641** | +0.21 | +0.26 | 65.1 |
| `mvd` | 65 % | 1.4 | not routed | | |

- No routing or antenna violations in any but `mvd`. That one stood between 300 and 500 routing violations for twenty iterations, 299 at the 34th, and was stopped.
- **Hold between flip-flops** is met at three corners in `mt8`, `mt9`, `msb`, `msc` and `mvc`, the least +0.15 ns (`mvc`, fast). `msb` and `msc` alone show −0.23 and −0.26 ns at the slow corner on their inputs, as `msa` does (−0.24): the assumed arrival does not scale with the corner.
- `hard/block.sh` takes the setting as `UTIL`, 55 unless given.
- **The decoder at 60 %** (`mve`, density 0.73, the flow's seed) routed without violations and missed the clock by 0.42 ns.

**The whole with denser blocks closes: `co51`.** The netlist `gd29` (detector B on one multiplier, the offset estimator on four, the clock gate off the reset's net), placement seed 1, `mt8`, `msb` and `mvc` in the place of `mt6`, `msa` and `mvb` (set-up `cp33`), all else as `co46`:

| | `co46` | **`co51`** |
|---|---|---|
| Setup, typical corner, 160 MHz | +0.22 ns | **+0.01** |
| Cells and macros | 10.84 mm² | **9.21** |
| Die | 27.87 mm² | **23.74** |
| Routing and antenna violations | 0 | 0 |
| Hold at three corners, the hardened blocks' pins too | met | met, the least +0.14 ns (fast, into the tracker) |
| Setup, slow corner | −3.32 | −4.00 |
| Power: 54 Mb/s, 6 Mb/s, noise, clock only | 137.3, 96.8, 55.5, 19.4 mW | 137.0, 95.5, 55.7, 18.0 |
| IR drop, 54 Mb/s | 0.24 % | 0.08 % |

The powers are from recorded switching, 48 000 to 86 000 output values checked in each mode, 0 wrong. They do not fall with the area: the same cells work, and only the empty place between them went.

**What the chip costs is its die, not "cells and macros".** The entries before this one compare the second figure alone; the core is 40 % full in all of them, so the die is 2.5 times as large.

**The +0.01 ns is the hold repair's.** The worst path goes from the search ring's SRAM to the decision's comparison (`gq_gt`), and the next group of paths has +0.37. Four delay cells stand in it, 1.57 ns together, put there for hold: the decision's clock arrives 1.09 ns later than the SRAM's (2.98 ns after the chip's pin against 1.89). The repair takes what setup leaves it, so the slack of such a path says little about the logic.

## 2027-01-01 — R0-19: the whole's own core fuller, and the decision's comparison in eight parts

**The decoder at 60 % closes with another seed.** `mvf` (density 0.73, seed 2): +0.09 ns, 1.508 mm², hold between flip-flops +0.27, +0.43 and +0.15 ns (typical, slow, fast), no routing or antenna violation. `mve`, the same but for the seed, had −0.42.

**The whole at 55 % of its core instead of 40: `co54`.** The netlist of `co51` (`gd29`), the densest blocks (`mt9`, `msc`, `mvc`), placement seed 1, set-up `cp36`:

| | `co51` | `co54` |
|---|---|---|
| Core utilisation asked | 40 % | 55 % |
| Die | 23.74 mm² | **16.79** |
| Cells and macros | 9.21 mm² | 8.91 |
| Routing and antenna violations | 0 | 0 |
| Hold, typical corner | +0.34 ns | +0.19 |
| Setup, typical corner, 160 MHz | +0.01 ns | **−0.26, does not close** |

Two registers fail and nothing else: `gq_eq[1]` and `gq_gt[1]` of `rx_decide`, −0.26 and −0.21 ns, from the search ring's SRAM. The next group of paths has +0.24. It is the worst path of `co51` too. The SRAM's word takes 3.1 ns of the clock, the choice between the ring's macros and a quarter of the comparison the rest; no delay cell of the hold repair stands in it here, unlike in `co51`. Weak gates on long wires do: the exclusive-or behind the SRAM drives 0.17 pF and takes 1.0 ns, the four-input gate after it 1.3. Behind the register, where the quarters are put together for the clock gate of `t1x`, 2.65 ns are unused (`co51`: 3.20).

**Eight parts instead of four, to shorten it** (`rx_decide.sv`, `KP`). No clock more, so ADR 0008's 8·w + 272 stands. At commit `9e4e463`, `make -C hw lint decide decide_t1 front`: 0 mismatches. Three mutants, each stopped by `decide_t1` and by `decide`: equality of all parts counted as less, the lowest part left out, the equality of part 5 (of 0 to 7) always true. An independent check: the comparison against `>=` over every pair at widths 1 to 12 and over every pattern of the parts at 44 bits, the old and the new `rx_decide` side by side for some 9.8 million clocks at each of six W, 0 differences. `scripts/check.sh` green at `ba9ed69`. The netlist (`gd30`, 278 gates, 22 012 flip-flops against 22 004): 0 mismatches on 92 816 samples, refused with its gates held open. The layout with it is `co57`, below.

**With it the whole closes at 55 %: `co57`.** The netlist `gd30` (`src-sp7`, commit `9e4e463`), the blocks and the seed of `co54`, set-up `cp40`:

| | `co51` | `co54` | **`co57`** |
|---|---|---|---|
| Setup, typical corner, 160 MHz | +0.01 ns | −0.26 | **+0.18** |
| Die | 23.74 mm² | 16.79 | **16.75** |
| Cells and macros | 9.21 mm² | 8.91 | **8.89** |
| Routing violations | 0 | 0 | 0 |
| Antenna violations | 0 | 0 | **1** |
| Hold: typical, fast, slow corner | +0.34, +0.18, +0.57 ns | +0.19, +0.04, +0.46 | +0.30, +0.18, +0.56 |
| Hold, the least at the hardened blocks' pins | +0.14 ns | +0.26 | +0.24 |
| Setup, slow corner | −4.00 ns | −4.70 | −3.36 |
| Power: 54 Mb/s | 137.0 mW | 135.9 | 136.3 |
| 6 Mb/s | 95.5 mW | 94.5 | 94.8 |
| noise | 55.7 mW | 54.1 | 54.6 |
| clock only | 18.0 mW | 16.7 | 17.1 |
| IR drop, 54 Mb/s | 0.08 % | 0.12 % | 0.11 % |

- The powers are from recorded switching, 48 000 to 86 000 output values checked in each mode, 0 wrong, in both.
- The comparison is no longer among the worst paths: the slowest is the FFT's multiplier (+0.18), then detector B's sums (+0.33).
- **One antenna violation is left**, so `co57` is not clean for a fab as it is: Metal2 at the D pin of `u_front.u_latch.l_im[1]`, 256 of the gate's area against 200 allowed. Ten rounds of the router's own repair put a diode in each time and the router brought it back. One net, to be mended by hand; not tried.
- After global routing the flow's own figure was −0.35 ns and the path report's −0.07. Neither said how it would end.

**The reset's net.** That −0.07 was a path from the wrapper's one reset register, 525 pins over the whole core, through two delay cells of the hold repair. `rx_all.sv` has one register for each of the three parts now. Written as three registers with `keep` on the signals they came out of the synthesis as one (`gd31`: 1, 1 and 525 pins); as three library cells they stay (`gd32`: 469, 55 and 13 pins, 280 clock gates, 22 021 flip-flops, 0 mismatches on 92 816 samples). In no finished layout yet.

**The supply grid sets a limit to where the raised SRAM stands.** `co55` (`co54` with `mvf` for `mvc` and seed 3; a slightly smaller core, 4.03 mm) stopped at the grid: between the channel's gains, raised over the row's first place, and the left column the cuts of the cell rows left a strip of 4 µm, too narrow for a strap. The gains stand over the row's second place now (`rx_all_macros_edge2.tcl`), and the grid of `co56`, the same run with that, is connected. In a large core all 18 places the script names are the same. Below a core of about 3.9 mm the bottom row meets the left column: 60 % utilisation needs another arrangement.

## 2027-01-01 — The whole at 60 % of its core closes: a die of 15.5 mm² (R0-19)

**`co59`: +0.19 ns, a die of 15.52 mm² against `co57`'s 16.75, nothing left to mend in routing or antennas.** The netlist `gd32` (`src-sp9`, main's RTL as of #318), the blocks `mt9`, `mvf`, `msc`, seed 2, set-up `cp44`, `CORE_UTILIZATION=60`:

| | `co57` (55 %) | **`co59` (60 %)** |
|---|---|---|
| Setup, typical corner, 160 MHz | +0.18 ns | **+0.19** |
| Die | 16.75 mm² | **15.52** |
| Cells and macros | 8.89 mm² | 8.77 |
| Routing violations | 0 | 0 |
| Antenna violations | 1 | **0** |
| Hold: typical, fast, slow corner | +0.30, +0.18, +0.56 ns | +0.37, +0.22, +0.46 |
| Hold, the least at the hardened blocks' pins | +0.24 ns | +0.19 (the decoder's input, fast) |
| Setup, slow corner | −3.36 ns | −3.39 |
| Power: 54 Mb/s | 136.3 mW | 136.0 |
| 6 Mb/s | 94.8 mW | 93.9 |
| noise | 54.6 mW | 53.7 |
| clock only | 17.1 mW | 16.3 |
| IR drop, 54 Mb/s | 0.11 % | 0.11 % |

- The powers are from recorded switching, 48 000 to 86 000 output values checked in each mode, 0 wrong (`ctsx/wp63`).
- The flow's electrical limits are not all met: 36 nets over their maximum capacitance and 56 over the flow's fan-out limit, none over the slew. `co57` has 24, 65 and 5. The worst nets carry 0.39 pF where the library allows 0.30; to be mended before a fab, with a stronger cell or a buffer.
- After global routing the path report said −0.22 ns. As in `co57`, it did not say how it would end.
- The slowest path is the search's greatest energy into the decision's (+0.19), then detector A's products (+0.23).

**Another placement at 60 % does not route: `co58`** (netlist `gd30`, seed 1, otherwise the same blocks) was stopped with 6 violations, three of them shorts, after 52 iterations of the detailed router; from the 50th on the number did not change. All are at the upper right corner of detector A's SRAM (`u_front.u_det.u_mem`, its edge at 278, 2288 µm), on Metal4, where the search ring's next SRAM stands 40 µm above it. `co59` has the same gap there, so the corner is tight and the seed decides. If later placements stick there, the ring's two upper SRAMs can go up: some 100 µm are free above them in `co58`. Not tried.

## 2027-01-02 — The whole with taps of 6 bits at 60 %: a die of 15.07 mm² (R0-19)

**`co62`: +0.18 ns, a die of 15.07 mm² against `co59`'s 15.52, no routing violation, one antenna left.** The netlist `gd34` (`src-sp11`, main as of #319; `rx_top` on it 0 mismatches over 92 816 samples; 10.702 mm² by synthesis against `gd32`'s 10.970), the same blocks, seed and settings as `co59`, the placement of `c3263d6` (set-up `cp49`):

| | `co59` (8 bits) | **`co62` (6 bits)** | `co61` (6 bits, `co59`'s placement) |
|---|---|---|---|
| Setup, typical corner, 160 MHz | +0.19 ns | **+0.18** | +0.18 |
| Die | 15.52 mm² | **15.07** | 15.07 |
| Cells and macros | 8.77 mm² | 8.55 | 8.55 |
| Routing violations | 0 | **0** | 10 |
| Antenna violations | 0 | 1 | 0 |
| Hold: typical, fast, slow corner | +0.37, +0.22, +0.46 ns | +0.30, +0.22, +0.42 | +0.37, +0.24, +0.47 |
| Hold, the least at the hardened blocks' pins | +0.19 ns | +0.16 | |
| Setup, slow corner | −3.39 ns | −3.40 | −3.33 |
| Power: 54 Mb/s | 136.0 mW | 135.4 | 134.2 |
| 6 Mb/s | 93.9 mW | 93.6 | 92.3 |
| noise | 53.7 mW | 53.1 | 52.5 |
| clock only | 16.3 mW | 15.9 | 15.3 |
| IR drop, 54 Mb/s | 0.11 % | 0.13 % | 0.12 % |

- Powers from recorded switching, 0 wrong outputs in every mode (`ctsx/wp65`, `ctsx/wp66`). `co61` and `co62` are the same netlist: the 0.6 to 1.3 mW between them are the placement's, as large as what the shorter taps save.
- **The corner of detector A's SRAM, cured by room.** `co61` ended with 10 violations at that memory's upper edge, on Metal4, as `co58` did. In `co62` the search ring's SRAMs stand 100 µm further from it: the router reached 0. `rx_all_macros_edge2.tcl` gives the room in a core too low for the whole column and leaves wider cores as they were (compared for cores of 4.06 and 4.80 mm).
- Left to mend before a fab: the antenna (284 against 200 allowed), 33 nets over their maximum capacitance, 64 over the flow's fan-out limit; none over the slew.

**At 65 %, `co64`: a die of 13.92 mm² that routes clean and misses by 0.06 ns.** As `co62` with `CORE_UTILIZATION=65` and the placement of `413b0a5` (set-up `cp51`), a core of 3.69 mm: 0 routing and 0 antenna violations, setup −0.06 ns with 5 endpoints below zero, all in detector A's products (`p2` to `pph3` and `ppl3`; the next block is at +0.21), hold +0.38, +0.24, +0.59 ns, the least at the blocks' pins +0.20; 134.9, 93.0, 52.7 and 15.7 mW, 0 wrong outputs (`ctsx/wp68`), IR drop 0.17 %; 35 nets over their maximum capacitance, 9 over the slew.

- The bottom row no longer fits: the deinterleaver's small memory of the first bank stands over its large one, as the channel's gains already did at 60 %.
- A first start at 65 % (`co63`) was stopped: the left column ended 12 µm under the pins of the top edge's memory. The column's room now counts that memory's height; the script gives the same places as before for cores of 3.85 mm and more.

**The nets over their capacitance limit: 33 to 3, by a margin in the repair (`co65`).** In `co62` the flow's own count was 3 after global routing and 33 in the finished layout: the repair works on estimated wires, and the extracted ones were heavier, the worst 27 % over the limit (0.38 pF of 0.30). `co65` is `co62` with `CAP_MARGIN=25`, which makes the repair aim 25 % under the limit, and nothing else changed:

| | `co62` | **`co65`** |
|---|---|---|
| Nets over their maximum capacitance | 33 | **3** (the worst 0.31 of 0.30 pF) |
| Pins over the maximum slew | 0 | 3 (0.52 of 0.48 ns at the most, at memories' inputs) |
| Setup, typical corner | +0.18 ns | **+0.22** |
| Routing, antenna violations | 0, 1 | **0, 0** |
| Hold: typical, fast, slow corner | +0.30, +0.22, +0.42 ns | +0.29, +0.15, +0.47 |
| Hold, the least at the blocks' pins | +0.16 ns | +0.19 |
| Die; cells and macros | 15.07; 8.55 mm² | 15.07; 8.55 |
| Power: 54 Mb/s, 6 Mb/s, noise, clock only | 135.4, 93.6, 53.1, 15.9 mW | 135.4, 93.4, 53.4, 15.9 |

0 wrong outputs (`ctsx/wp69`). It costs nothing measurable, so `rx_all.sh` now sets 25 unless told otherwise. For a fab: a little more than 25, and the same kind of margin for the slew (`SLEW_MARGIN`), not tried.

**At 65 % with the margin: `co66` closes, +0.18 ns, a die of 13.92 mm².** `co64` again (`gd34`, `cp51`, seed 2) with `CAP_MARGIN=25` and nothing else changed:

| | `co65` (60 %) | `co64` (65 %) | **`co66` (65 %, the margin)** |
|---|---|---|---|
| Setup, typical corner, 160 MHz | +0.22 ns | −0.06 | **+0.18** |
| Die | 15.07 mm² | 13.92 | **13.92** |
| Cells and macros | 8.55 mm² | 8.55 | 8.56 |
| Routing, antenna violations | 0, 0 | 0, 0 | **0, 0** |
| Nets over their maximum capacitance; pins over the slew | 3; 3 | 35; 9 | 9; 7 |
| Hold: typical, fast, slow corner | +0.29, +0.15, +0.47 ns | +0.38, +0.24, +0.59 | +0.39, +0.25, +0.52 |
| Hold, the least at the blocks' pins | +0.19 ns | +0.20 | +0.18 |
| Setup, slow corner | −3.27 ns | −3.75 | −3.43 |
| Power: 54 Mb/s, 6 Mb/s, noise, clock only | 135.4, 93.4, 53.4, 15.9 mW | 134.9, 93.0, 52.7, 15.7 | 135.0, 93.2, 53.0, 15.9 |
| IR drop, 54 Mb/s | 0.13 % | 0.17 % | 0.10 % |

0 wrong outputs (`ctsx/wp70`). One pair of runs: how much of the 0.24 ns is the margin's and how much another placement's is not known. The slowest paths are detector A's products (+0.18) and the search's greatest energy into the decision (+0.19).

**Detector A's operands in registers of their own; `co67` misses by one path, and not by this one.** The slowest path of `co64` starts at the multiplexers in front of detector A's shared multipliers (`p2` to `pph3`, −0.06 ns); `co66`'s, in the same products, starts at `p1`, which has none. `det_a.sv` now chooses the operands a clock earlier and registers them (`cx`, `px`); no cycle moves, and the multipliers' inputs change twice a sample instead of three times.

- G3: `make -C hw det latch search front` 0 mismatches; three mutants of the choice refused by `det` (998, 7 166 and 1 599 mismatches). `det_ge`, which writes the registers of stage 2 from its testbench, was not run with them and failed in `check.sh` (1 155 723 mismatches): it left `cx` and `px` as they were. The fault was the testbench's; it now writes both as stage 1 loads them: 0 mismatches in 2 725 361 cases, and three mutants of the second load and of the lower half refused (1 089 969, 367 891 and 346 069). Netlist `gd35` (`src-sp12`): `rx_top` 0 mismatches over 92 816 samples, 10.736 mm² by synthesis against `gd34`'s 10.702.
- `co67` is `co64`'s set-up with that netlist (65 %, seed 2, without the margin): 0 routing and 0 antenna violations, hold +0.37, +0.22, +0.45 ns, the least at the blocks' pins +0.19, 0 wrong outputs (`ctsx/wp71`), **setup −0.38 ns with one endpoint below zero, −4.33 in the slow corner (`co64`: −3.75), IR drop 0.25 % (0.17 %)**: the channel estimate's square (`rx_chan_slice`, `s2_re` to `s3_pr`), where the repair of the timing after global routing left more than forty buffers in series. The next path is at +0.28 ns, detector A's products from `p1`, which this change does not shorten.
- No power saved: 135.6, 93.6, 53.0 and 16.4 mW against `co64`'s 134.9, 93.0, 52.7 and 15.7, a difference within the placement's. The registers stay for the timing of the paths from `p2` and C alone, on the evidence of one pair of runs.
- 39 nets over their maximum capacitance (`co64`: 35), as expected without the margin.

**At 70 %, the same chains of buffers in the hand-off: two placements stopped.** With `gd34` and the margin, the repair put more than fifty buffers in series into the hand-off's comparisons of sums (`tkn` to `mark_v`, `rx_handoff_n.sv`). `co68` (seed 2) stood at −3.57 ns after the clock tree and −5.5 after the repair that follows global routing; `co69` (seed 1) at −2.43 ns and about −3.4, in the same block. Both were stopped there; neither is a finished layout. (From their reports after the clock tree, `4_cts_final.rpt`, and the repair's tables in `flow.log`, kept on the server in `asic-co68_rx_all` and `asic-co69_rx_all`; set-ups `cp53`, seeds 2 and 1, `tools/probe_run.sh` with `CORE_UTILIZATION=70 CAP_MARGIN=25`.)

- The comparisons (the reader at the stream's end, and the reader overrun) are now two instances of `sumge_alone`, as ADR 0011 asks of wide sums. The same function: no sum there passes the counters' bits.
- G3: `make -C hw handoff handoff_n handoff_forced lint` 0 mismatches in all twelve runs; two mutants (each constant off by one) refused by `handoff` (6 and 31 317 mismatches). `handoff_forced` does not see either.
- Netlist `gd36` (`src-sp13`, `9bca2f3`, with both changes): `rx_top` 0 mismatches over 92 816 samples, 10.693 mm² by synthesis.
