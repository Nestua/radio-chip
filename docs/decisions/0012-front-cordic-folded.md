# ADR 0012 — The front's CORDIC folded: an iterative unit a requester

Status: **proposed** · asked for by the founder 2026-12-04 ("prepare it") after the cost of
PR #126 was put to him · amends ADR 0006's "one CORDIC behind an arbiter" in its
implementation only: no result and no cycle at `cordic_arb`'s ports changes for a stream
that meets the contract below.

## Context

The receiver front has one pipelined CORDIC (`hw/rtl/cordic.sv`: 16 micro-rotations, a
stage each, 797 flip-flops) behind an arbiter (`hw/rtl/cordic_arb.sv`). It can give an
angle a clock. What asks of it:

- the latch (`rx_latch`), at detection events, which are `DET_RUN` = 4 samples apart at
  least: one request in 20 clocks at the fewest clocks a sample the front is built for
  (R = 5), in 32 at R = 8;
- the decision (`rx_decide`), two angles a candidate, the coarse sum's and the fine sum's,
  176 cycles apart in the schedule (`radio_phy::rx_decision`: asked at c + 100 and at
  f + 180 with f = c + 96).

In the receiver whole the block failed 160 MHz in one seed of two (`n2`, −0.30 ns: the
test of y before the add or subtract of a micro-rotation, 73 buffers of the timing repair
on the select). PR #126 closed that by making both results of every micro-rotation and
selecting late, sixteen times over: the block alone went from 0.115 to 0.199 mm², and
ADR 0011 does not oblige it (`docs/gates/rx_front.md`, `silicon_probe.md`, the third
entries of 2026-12-04).

The data path already has the same arithmetic one micro-rotation a clock
(`hw/rtl/cordic_iter.sv`, ADR 0010, gate `make -C hw cordic_iter` on the pipelined
block's vectors): the angle 17 edges after the input is taken, as the pipelined block's,
and the next input 18 clocks after the last.

## Measured before this was written

| | Pipelined, before #126 | Pipelined, now | `cordic_iter`, one | two |
|---|---|---|---|---|
| Cell area, routed, alone | 0.115 mm² | 0.199 mm² | 0.031 mm² | 0.063 mm² |
| Flip-flops | 797 | 797 | 61 | 122 |
| Least path between flip-flops at 160 MHz | +2.16 ns | +3.32 ns | +1.83 ns | — |
| Least path of all (from the input port) | +1.13 ns | +0.90 ns | +0.79 ns | — |
| The flow's power estimate | 33 mW | 61 mW | 4 mW | 8 mW |

(`q0_cordic`, `q1_cordic`, `ci0_cordic_iter`: seed 1, the typical corner, each block
alone, no sign-off. The column "two" is twice the one, not a run.)

A prototype on a private copy of `hw/` (main b418ad8; not in the repo): `cordic_arb` with
its ports as they are, a register a requester where the one register was, and a
`cordic_iter` each behind them; the decision still asks again when a latch asks in its
cycle, so its grant is in the cycle it was. The chain gates on the committed vectors, not
regenerated: `latch` (D = 3 at R = 8 and 16, D = 4 at R = 6 and 8, D = 5 at R = 5),
`search`, `decide`, `decide_t1`, `front`, `handoff` — every run 0 mismatches, 66 result
lines in all. The arbiter's own gate, `cordic_arb`, stops at `cordic_iter`'s guard ("an
input while busy"): its bench asks back to back, which the folded unit does not take.

## Decision (proposed)

1. **`cordic_arb` holds two `cordic_iter` units, one for the latch and one for the
   decision.** Its ports, the cycle of every grant and the cycle of every angle stay as
   they are. One unit shared does not fit: a latch's angle is due 24 clocks after its
   sample and cannot wait out a decision's 18, and with the decision pre-empted instead,
   latches 32 clocks apart leave it 14 free clocks of the 18 it needs.
2. **The contract gains one line: a requester's requests are 18 clocks apart at least.**
   The latch's are (4 samples, R ≥ 5); the decision's are by its schedule. "Requests may
   come back to back" is withdrawn. As in `rx_latch` today, simulation stops on a breach
   and hardware has no guard.
3. **The arbiter's rule is kept though nothing is shared any more** (a decision that meets
   a latch asks again in the next cycle), so that the schedule model, its vectors and the
   decision's cycles do not move. Dropping the rule would save one cycle in the cases that
   meet and costs a restated model; it is not proposed here.
4. **`hw/rtl/cordic.sv` and its gate `make -C hw cordic` are removed** once nothing
   instantiates the block; `cordic_iter`'s gate runs the same vectors. The doubled adders
   of PR #126 go with it.
5. **The gate `cordic_arb` is rewritten to the new contract first** (requests of each
   requester 18 clocks apart and more, both asking in one cycle, a reset in flight), seen
   to fail on the present block where the present block differs, and mutated.

## What it buys and what it does not

- 0.136 mm² less than now and 0.052 mm² less than before #126, of the front's working
  target of 2.5 mm² (ADR 0008): 5.4 and 2.1 %. 675 flip-flops fewer on the clock tree.
- The path that failed in `n2` exists once a unit and not sixteen times; alone it has
  1.8 ns to spare. Whether it holds in the whole is for the probe: a variable shift now
  stands before the add, where the pipelined block's shift was wiring.
- No latency is gained or lost.
- It does not make the whole close in every seed. The worst paths of `r1` and `r2` are
  elsewhere (`rx_decide`'s energy product, in work).

## Not shown

- The folded arbiter through the flow, alone and in the whole, over seeds. To be run
  before the implementation is merged.
- That no stream within the front's contract brings two requests of one requester closer
  than 18 clocks. The gates above did not; the argument is `DET_RUN` and the schedule.
  The implementation adds the guard to the benches (it is in `cordic_iter` already).
- The slow corner; sign-off.

## Alternatives

- **Keep PR #126's block.** Works today; 0.136 mm² and 675 flip-flops for a throughput
  nothing uses.
- **One iterative unit behind the arbiter.** Does not fit (decision 1).
- **Go back to the pipelined block before #126.** 0.115 mm² and the failing path back.
