# ADR 0004 — RTL is ASIC-portable from the first line

Status: accepted · 2026-11-16 · **amended** 2026-12-22: the synthesis inserts the clock gates
(Q33, the founder; the amendment below)

## Decision

`hw/rtl/` contains only synthesisable SystemVerilog that a standard-cell flow can take unchanged:

- no vendor primitives, no vendor IP (FFT, FIR, NCO/DDS, FIFOs are written here);
- memories and clock gating only through wrappers in `hw/rtl/lib/`, with FPGA and ASIC
  implementations behind them;
- one clock domain per block unless an ADR says otherwise; synchronous active-low reset;
- AXI and other SoC buses only at the boundary of the core, never inside DSP blocks;
- FPGA-specific code (clocking, I/O, transceiver interfaces) only in `hw/fpga/`.

Blocks get ASIC probes in OpenROAD (ASAP7, then the IHP open PDK) during R2, recorded in their
gate journals, so that architecture decisions account for area, timing and power.

## Consequences

The FPGA build may be less efficient than vendor-IP designs. That is the price of reaching silicon
without a rewrite.

## Amendment, 2026-12-22: the synthesis inserts the clock gates (Q33)

**In plain words.** Most of the chip's power goes into the clock of registers that are not
changing. A clock gate stops it. The founder decided that the synthesis tool puts the gates
in, from the enables the RTL already has.

**Decision** (the founder, 2026-12-22: option (a) of Q33).
1. In the ASIC flow the synthesis (Yosys `clockgate`) gives groups of flip-flops with a common
   enable the library's clock gate. The RTL says when a register loads (`if (en) q <= d;`) and
   nothing about its clock.
2. A clock gate written by hand still goes only through a wrapper in `hw/rtl/lib/`, and needs a
   reason why an enable does not do.
3. The FPGA build has no inserted gates: its flip-flops have enables of their own.
4. **A gated netlist is tested before its results count:** the block's own G3 testbench runs on
   it with 0 mismatches, and the same test with the gates held open must fail
   (`tools/syn/ihp_sg13g2/clock_gate/g3.sh`).
5. A gated layout meets hold at the typical, fast and slow corners before it is used outside a
   probe.

**Evidence** (`docs/gates/rx_front.md`, `viterbi.md`, `silicon_probe.md`, 2026-12-22; probe runs,
recorded switching, typical corner, 160 MHz):
- the receiver's front 0.61 → 0.21 W with packets, about 0.26 W of it the gates and the rest a
  smaller clock tree;
- the Viterbi decoder at 54 Mb/s 0.160 → 0.075 W;
- the synthesised whole receiver 14.47 → 13.38 mm²: the enables' multiplexers go;
- the gated netlists of the front, the decoder, the tracker and the whole pass their tests.

**Price.** What is laid out is no longer what G3 compared, so the netlist is tested again after
every synthesis (point 4). The hold margin is thinner: the first gated front missed by 0.06 ns at
the slow corner.

**Not chosen.** Gates by hand in the RTL: visible there, but every block would change and pass G3
again. No gating: about three times the front's power.

**Reversible.** It is a step of the synthesis script; without it the RTL is unchanged.
