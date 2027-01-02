# ADR 0012 — The front's CORDIC folded: one iterative unit per requester

Status: **accepted** by the founder 2026-12-04 (asked for the same day, "prepare it", after
the cost of PR #126 was put to him; accepted as proposed with PR #127) · amends ADR 0006 ("One CORDIC", under its shared resources) in the
implementation only: no result and no cycle at `cordic_arb`'s valids and grants is meant
to change, and none was seen to in the chain gates (66 runs); the arbiter's own gate under
the new contract is decision 5.

## In plain words

Today one fast angle calculator serves two users and is far larger than they need.
Proposed: two small slow ones, one per user. Results and timing stay identical.

- **Saving:** about 0.14 mm², which is 5.5 % of the front's 2.5 mm² target and 1.6 % of
  the receiver's 8.6 mm² of cells today, and about 625 flip-flops.
- **Price:** a new rule (a user may not ask twice within 18 clocks; the front leaves 14
  clocks of margin), one gate rewritten, the block run through the flow again. It does not
  by itself fix timing closure.
- **Reversible:** `cordic.sv` stays in git history.

## Context

The receiver front has one pipelined CORDIC (`hw/rtl/cordic.sv`: 16 micro-rotations, a
stage each, 797 flip-flops) behind an arbiter (`hw/rtl/cordic_arb.sv`, 88 more). It can
give an angle a clock. What asks of it:

- the latch (`rx_latch`), at detection events, which are `DET_RUN` = 4 samples apart at
  least (also after a reset or a clear): one request in 32 clocks at the fewest clocks a
  sample the front is built for (R = 8; `rx_front.sv`, ADR 0008 decision 4); the latch
  chain alone is gated down to R = 5, one in 20;
- the decision (`rx_decide`), two angles a candidate, the coarse sum's and the fine sum's,
  176 cycles apart in the schedule (`radio_phy::rx_decision`: asked at c + 100 and at
  f + 180 with f = c + 96; 175 when the coarse request meets a latch).

In the receiver whole the block failed 160 MHz in one seed of two (`n2`: −0.30 ns into
`y`, the test of y before the add or subtract of a micro-rotation, and −0.22 ns into `x`
behind 73 buffers of the timing repair on the select). PR #126 closed that by making both
results of every micro-rotation and selecting late, sixteen times over: the block alone
went from 0.115 to 0.199 mm², and ADR 0011 does not oblige it (`docs/gates/rx_front.md`,
`silicon_probe.md`, the third entries of 2026-12-04).

The data path already has the same arithmetic one micro-rotation a clock
(`hw/rtl/cordic_iter.sv`, ADR 0010 decision 1, gate `make -C hw cordic_iter` on the
pipelined block's vectors): the angle 17 edges after the input is taken, as the pipelined
block's, and the next input 18 clocks after the last. `cordic.sv`'s own header has said
that the front may fold it.

## Measured before this was written

(`docs/gates/silicon_probe.md` and `rx_front.md`, the fourth entries of 2026-12-04.)

| | Pipelined, before #126 | Pipelined, now | `cordic_iter`, one | two |
|---|---|---|---|---|
| Cell area, routed, alone | 0.115 mm² | 0.199 mm² | 0.031 mm² | 0.063 mm² |
| Flip-flops | 797 | 797 | 61 | 122 |
| Least path between flip-flops at 160 MHz | +2.16 ns | +3.32 ns | +1.83 ns | — |
| Least path of all (from the input port) | +1.13 ns | +0.90 ns | +0.79 ns | — |
| The flow's power estimate | 33 mW | 61 mW | 4 mW | 8 mW |

(`q0_cordic`, `q1_cordic`, `ci0_cordic_iter`: seed 1, the typical corner, each block
alone, no sign-off. The column "two" is twice the one, not a run, and leaves out the
arbiter: the prototype's has 138 flip-flops against 88 today, about 0.0025 mm² more, and
a multiplexer at the angle.)

A prototype on a private copy of `hw/` (main b418ad8; not in the repo): `cordic_arb` with
its ports as they are, a register a requester where the one register was, and a
`cordic_iter` each behind them; the decision still asks again when a latch asks in its
cycle, so its grant is in the cycle it was. The chain gates on the committed vectors, not
regenerated: `latch` (D = 3 at R = 8 and 16, D = 4 at R = 6 and 8, D = 5 at R = 5),
`search`, `decide`, `decide_t1`, `front`, `handoff` — every run 0 mismatches, 66 result
lines in all, the same lines as main's. The arbiter's own gate, `cordic_arb`, stops at
`cordic_iter`'s guard ("an input while busy"): its bench asks back to back, which the
folded unit does not take.

## Decision

1. **`cordic_arb` holds two `cordic_iter` units, one for the latch and one for the
   decision.** Its ports, the cycle of every grant and the cycle of every angle stay as
   they are. One unit shared does not fit without moving D and the schedule: a latch's
   angle is ready 24 clocks after its sample and due D·R after it (32 in the front, 8 to
   spare; none in the tightest gated builds; 25 and 7 since detector A's fifth stage,
   2026-12-18, 26 and 6 since 2026-12-31, 31 and 1 if the founder takes Q48, ADR 0006's notes), and a decision's angle in flight would hold
   it up to 17; with the decision pre-empted instead, latches 32 clocks apart (R = 8)
   leave it 14 free clocks of the 18 it needs.
2. **The contract gains one line: a requester's requests are 18 clocks apart at least.**
   The latch's are: `DET_RUN`·R = 32 clocks in the front (R ≥ 8), 20 in the latch gate's
   tightest run (R = 5). The decision's are by its schedule. "Requests may come back to
   back" is withdrawn. `DET_RUN` is generated from the model, so the bound
   `DET_RUN`·8 ≥ `CORDIC_ITERS` + 2 is checked at elaboration. A breach is worse than
   today's: a request to a busy unit is dropped, the latch's results are then one behind
   until a reset, and a decision so dropped gets no angle. Simulation stops on it;
   hardware has no guard; the margin is 14 clocks at R = 8.
3. **The arbiter's rule is kept though nothing is shared any more** (a decision that meets
   a latch asks again in the next cycle; ADR 0006's "at most one clock per collision"
   stands). It keeps the schedule model, its vectors and the decision's cycles where they
   are, and it keeps the two units' angles from being valid in one cycle, which the single
   `angle` port relies on. Dropping it would save one cycle in the cases that meet and
   costs a second angle port and a restated model; not proposed here.
4. **`hw/rtl/cordic.sv` and its gate `make -C hw cordic` are removed** once nothing
   instantiates the block, with what names it (`rx_decision.rs`, `radio-tools`' `main.rs`,
   the headers of `cordic_iter.sv` and `cordic_arb.sv`); the vectors `cordic.txt` stay
   generated, `cordic_iter`'s gate runs them. The doubled adders of PR #126 go with it.
5. **The gate `cordic_arb` is rewritten to the new contract first** (requests of each
   requester 18 clocks apart and more, both asking in one cycle, a reset in flight). It is
   run on the present block and must pass there: that run is the evidence that no cycle
   moves. It is then seen to fail on mutants of the folded block (a unit's valid a cycle
   late, the grant rule dropped, a reset that leaves a unit busy, the two angles exchanged
   at the port).

## What it buys and what it does not

- 0.136 mm² less than now and 0.053 mm² less than before #126 (the arbiter's 0.0025 mm²
  not taken off), of the front's working target of 2.5 mm² (ADR 0008 decision 5): 5.5 and
  2.1 %. 625 flip-flops fewer on the clock tree, the arbiter counted.
- The path that failed in `n2` exists once a unit and not sixteen times. Alone it has
  1.8 ns to spare, which predicts little: the pipelined block had 2.16 ns alone and failed
  in the whole. The nearer evidence is the same unit in the data path of the whole:
  +0.45 ns (`r1`) and +0.41 ns (`r2`), its least path from `rx_track`'s request.
- The front CORDIC's least path in the whole today is the input's normalisation (+0.45,
  +0.49 ns), not a micro-rotation. The fold keeps that path, twice, and alone it is
  0.11 ns tighter (+0.79 against +0.90 ns).
- No latency is gained or lost.
- It does not make the whole close in every seed. The worst path of `r1` and `r2` is
  elsewhere (`rx_decide`'s `res_energy` → `rhs`, in work).

## Not shown

- The folded arbiter through the flow, alone and in the whole, over seeds. To be run
  before the implementation is merged.
- That no stream within the front's contract brings two requests of one requester closer
  than 18 clocks. The gates above did not; the argument is `DET_RUN` and the schedule.
- The slow corner; sign-off.

## Alternatives

- **Keep PR #126's block.** Works today; 0.136 mm² and 625 flip-flops for a throughput
  nothing uses.
- **One iterative unit behind the arbiter.** Does not fit as the front runs (decision 1).
  By arithmetic alone, not run, it would with D = 6 in place of 4, which moves the
  schedule model, its vectors and the decision's cycles for a further 0.031 mm².
- **Go back to the pipelined block before #126.** 0.115 mm² and the failing path back.
