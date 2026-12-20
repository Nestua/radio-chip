# ADR 0014 — Ring oscillators in the Tiny Tapeout probe: a second clock domain, PDK cells, outside `hw/rtl/`

Status: **accepted** (the founder, 2026-12-20: as proposed; proposed by Claude 2026-12-19) · amends ADR 0004 for `hw/asic/tt/` only (one clock domain per
block; no PDK cells in RTL). Nothing in `hw/rtl/` changes. Submission to a shuttle (R0-14 (b))
is not decided here: it is a risk point of its own.

## In plain words

R0-14 asks for ring oscillators on the probe chip, so that the returned silicon tells us how
fast IHP's cells really are against the PDK's timing models. A ring oscillator is a loop of
inverters that runs as fast as the cells allow. That is a second clock, and it needs the
PDK's own inverter cells, or synthesis removes the loop. Both break rules of ADR 0004.

Proposed: allow both, only inside the probe's harness directory. Keep the ring's domain as
small as possible: the ring and a divider. Exactly one signal crosses into the harness's
clock, through a synchroniser. Everything that counts and reports stays in the harness's
single clock domain, and is gated like every other block.

- **Cost:** a few hundred cells next to the harness; one rule bent in one directory.
- **Gain:** the only silicon measurement of cell speed the probe can give (R0-14 (c)).
- **Reversible:** delete `hw/asic/tt/ring_*.sv`; the harness works without them.

## Context

- R0-14 (a): "G3-passed small blocks … and ring oscillators through the open flow". Its
  reference column: "cell speed from the ring oscillators against the PDK's timing models".
- ADR 0004: "one clock domain per block unless an ADR says otherwise", and no vendor (here,
  PDK) primitives in `hw/rtl/`.
- The harness (`hw/asic/tt/tt_probe.sv`) already lives outside `hw/rtl/`. It has one clock
  (`clk`, the shuttle's, a few to a few tens of MHz) and blocks 5 to 7 free on its select.

## Decision

1. **Where.** The rings and their dividers are in `hw/asic/tt/` only.
   - They instance the PDK's standard cells by name (an inverter, and a NAND for the enable),
     with the flow's keep attributes, so that synthesis keeps the loop.
   - `hw/rtl/` gains nothing; no block of the radio may use them.

2. **Two rings, of two lengths.** They are rings of N₁ and N₂ inverting stages, N₂ > N₁, each
   closed by its enable NAND.
   - The difference of their periods, T₂ − T₁ = 2·(N₂ − N₁)·t_stage, cancels what both share:
     the enable gate, the tap's load and the divider's first stage.
   - The lengths are odd counts set from the flow's timing of the cells. The ring's frequency
     after the divider must stay below a quarter of the slowest harness clock planned, at the
     fast corner.

3. **The domains.**
   - Each ring drives a ripple divider of D toggle flip-flops in its own domain (reset by the
     harness's `rst_n` synchronised into it, or held while the ring is off).
   - The divider's last stage is the only crossing. A two-flip-flop synchroniser takes it into
     `clk`.
   - The enable, the window, the edge counter and the read-out are all in `clk`.

4. **One ring on at a time, none by default.** The enable is a harness register, cleared by
   reset. Selecting one ring stops the other, which saves power and keeps the two from pulling
   each other.

5. **The measurement.**
   - A start opens a window of 2^W `clk` cycles. The harness counts rising edges of the
     synchronised divider output in it.
   - It reports the count through the byte views, as the CORDIC's angle is reported, with
     `busy` and `done`.
   - The frequency is count · 2^D / (2^W · T_clk). The accuracy is ±1 count, so W is chosen
     for a count of a few thousand at the typical corner.

6. **Gates.**
   - **G3 in simulation** covers everything in `clk`: the window, the counter, the synchroniser
     and the read-out. The testbench drives the divider's output as an input of the
     measurement module, at known frequencies and phases, and checks the count to ±1 and the
     protocol exactly. A ring cannot be simulated cycle-true in Verilator; it is not.
   - **In the flow:** the netlist keeps N₁ + N₂ inverters in two loops. The loops are excluded
     from timing (a false path on the crossing). The flow's estimate of the rings' frequencies
     at the three corners is recorded.
   - **On silicon (R0-14 (c)):** counts at a known clock, compared with that estimate.

## Consequences

- The harness carries a second, tiny clock domain. Lint waivers for the loop are limited to
  `ring_*.sv`, and named.
- A silicon result is a measured cell speed per corner of the chips returned, the first number
  of R5's flow not taken from a model.
- If the flow cannot keep the loop or time the rest, the rings are dropped, as the Viterbi was
  (`silicon_probe.md`, 2026-12-19). The harness ships without them.
