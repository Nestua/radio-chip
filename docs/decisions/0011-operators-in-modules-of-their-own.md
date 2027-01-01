# ADR 0011 — Wide adds and products in modules of their own

Status: **accepted** · the rule chosen by the founder 2026-11-29 (asked as "a standing
rule, or accept N of M placement seeds for the probe"); the threshold and the wording
below proposed by Claude and approved by the founder the same day with PR #103 · an RTL
convention, so `CLAUDE.md` changes with it.

## Context

The open ASIC flow (yosys with ABC, OpenROAD, IHP SG13G2; `docs/gates/silicon_probe.md`)
flattens a design and maps it as one netlist. Its ABC script takes no clock target, and
an operator comes out as slow as the flattened module's deepest path allows: an 18-bit
add left synthesis as a ripple-carry chain (5.0 ns) and as 13 cells (1.2 ns) alone in a
module (2026-11-27). The flow's own option for it (`SWAP_ARITH_OPERATORS` with
`OPENROAD_HIERARCHICAL`) was tried once and was far worse (−4.92 ns after the clock tree).

What was done instead, path by path, each time with no change of function and the block's
gates at 0 mismatches:

| Date | Operator | Module | Before → after at 160 MHz |
|---|---|---|---|
| 2026-11-27 | `rx_channel`'s adds behind `Hs`'s read | `add_alone` | −0.83 → −0.37 ns |
| 2026-11-27 | `rx_channel`'s two 37 × 8 products, `rx_symbol`'s six \|m\|·q | `mul_alone`, `absmul_alone` | −0.37 → +0.33 ns |
| 2026-11-28 | `rx_handoff`'s adds behind the history's read | `add_alone` | −0.96 → +0.26 ns |
| 2026-11-28 | `dc_estimate`'s four products of S·d* | `smul_alone` | −0.73 → −0.05 ns |
| 2026-11-28 | `dc_estimate`'s four products of e·Σ₁ | `smul_alone` | that path gone from the worst |
| 2026-11-29 | `rx_symbol`'s rotation sums with their `round_sat` | `addround_alone` | measured in runs `HH` |

(The entries of 2026-11-28 and 2026-11-29 are on the branch `r0-09-probe-handoff-data`
when this is written.)

Every one of these removed the path it was made for. But each change of RTL has the
flattened netlist mapped anew, and another operator came out slow: after the fifth row
two placement seeds of five failed on a subtraction that no earlier run had among its
worst paths. Chasing them costs a batch of 3.5 hours a path.

## Decision

1. **In `hw/rtl/`, an operator of the kinds below is an instance of a module in
   `hw/rtl/lib/` that carries `(* keep_hierarchy *)`, not an expression in the block's
   body:**
   - a product of two signals where the narrower operand has 8 bits or more;
   - an add, subtraction or comparison of 16 bits or more that shares its cycle with a
     memory's read or with another carry chain of 8 bits or more (a rounding, a
     saturation, a second add).

   An add that follows products in the same cycle stays in the block's body once the
   products are modules: `dc_estimate`'s `pe` closed that way (2026-11-29). If the probe
   shows such an add failing, it goes into a module like any other.
2. **Exempt:** a product by a constant, counters and address arithmetic, anything under
   the widths above, and testbench code. An exemption above the widths is allowed with one
   line of reason next to the operator.
3. **The library stays small and has no function of its own.** One module a shape
   (`add_alone`, `mul_alone`, `smul_alone`, `absmul_alone`, `addround_alone` today), exact
   arithmetic, parameters for widths only. No model and no gate of its own: the caller's
   gate covers it, and a mutant of the module itself is run with the caller's mutants.
4. **Existing blocks are brought under the rule a block at a time**, the data path and
   `rx_handoff` first, the receiver front after it. Each block: no change of function,
   model, schedule or vectors; its gates at 0 mismatches; mutants of the new instances on
   private copies; a journal entry. Then the probe over several seeds.
5. **`CLAUDE.md`, RTL conventions, gains one line** stating the rule and naming this ADR.

## Why not the alternatives

- **Accept N of M seeds for the probe.** Cheaper now; leaves the question to the ASIC
  stage, where the same flow is the only one we have.
- **Change the flow's synthesis script** (a clock target for ABC, or a different mapper).
  It would treat the cause, but it is the flow's file, each of its releases would need
  the change carried, and one attempt at the flow's own option went badly. Worth a try of
  its own later; it does not conflict with the rule.
- **Keep every block's hierarchy.** Tried with the flow's option above; not pursued.

## Amendment, 2026-12-01: sums of several operands

Decision 3 as written ("parameters for widths only", "no gate of its own") does not
describe two modules added since, both of the same kind as the others (exact arithmetic,
no function of its own, kept through synthesis):

- `sum_alone` (y = Σ a − Σ b) and `sumge_alone` (y = Σ a ≥ Σ b + KB) take the counts of
  their operands as parameters, and `sumge_alone` a constant, `KB`. The reason is
  measured: a caller's constant does not pass a kept module's ports, so a zero or constant
  operand costs a full adder row (`silicon_probe.md`, 2026-11-30).
- `sumge_alone` has a gate of its own, `make -C hw sumge`, because its callers' vectors
  hold no equality of the two sides. A library module gets a gate of its own when the
  callers' gates cannot reach its corners; the caller's gate and mutants remain required.

Decision 3 otherwise stands: one module a shape, exact, nothing a caller could not have
written as an expression.

Decision 1's example of an add left in the body after products, `dc_estimate`'s `pe`, is
history: it failed in one seed of the receiver whole (2026-11-30) and went into a module
as the decision says (`docs/gates/rx_front.md`, 2026-12-01).

## Amendment, 2026-12-05: kept modules the decisions do not name

Approved by the founder on this date. The rule is not changed; what came with `rx_symbol`
(`docs/gates/rx_symbol.md`, 2026-12-01, "the demapper's folds, the issue's phase and the
table") is of kinds decisions 1 to 3 do not describe:

- **Shapes with more than a sum in them.** `lib/abssub_alone.sv` (y = |a| − b; four
  chains of 17 bits an axis in one cycle, so decision 1 asks for modules) and
  `lib/shclip_alone.sv` (a rounded shift, clipped and signed: a carry chain, a shifter, a
  comparison and a negation in one cycle; `rx_symbol.md`, 2026-11-29) are two more shapes
  of decision 3's library, whose list of names is of its date.
- **Under the widths.** The issue's phase `c·θ` is 6 × 22 bits, under decision 1's width
  for a product, and an instance of `smul_alone`. A kept module under the widths is
  allowed where a measured path failed without it; the journal entry with the path and
  its slack is the reason.
- **A table.** `nco_table.sv` is not arithmetic and is not in `hw/rtl/lib/`. A table may
  be kept as a module where the synthesis was seen to move the register behind it into
  the next cycle's logic and a measured path through it failed. Seen in the netlist:
  flip-flops named for the table's output where the low bits of the RTL's register were
  gone, and with the kept module all of the register and none of those
  (`docs/gates/silicon_probe.md`, 2026-12-01, `z1` and `sx1` against `sy1`).
  `rx_handoff`'s rotator shows the same move, fails in no run and is not changed.

None of these makes a new duty: decision 1 still says what must be a module, and the last
two say what else may be one, on evidence.

## Amendment, 2027-01-01: a block written for any width

Approved by the founder on this date (Q47, PR #319). A product in a block written for any
width stays a module when the width in use falls under 8 bits (the correlators' taps,
`ltf_corr` and `ltf_corr1`, 6 bits since 2027-01-01); no failed path is asked for.

## Consequences

- More small instances in the RTL and a file list that names the library modules for
  every gate and every probe configuration.
- The attribute is an instruction to yosys. Another tool ignores it, so the rule costs
  nothing on the FPGA and proves nothing there either.
- ASIC portability (non-negotiable 7) is unchanged: the modules are plain SystemVerilog.
- The rule is from one flow, one PDK and the typical corner. If a later flow maps
  operators to the clock, the instances stay harmless and the rule can be withdrawn.

## Open

- The widths in decision 1 are a judgement from the six cases above (the narrowest add
  that failed was 18 bits, the narrowest product 37 × 8), not a measurement of where the
  mapper starts to lose. The founder's approval is asked for them.
- Whether the rule ends the chase is not shown until the data path is under it and the
  probe has run over several seeds.
- A comparison (`<`) has not yet been seen to fail; it is in the rule by analogy with the
  subtraction it is.
