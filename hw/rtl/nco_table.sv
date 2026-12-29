// The quarter-wave table of the rotators, read in a module of its own that is kept as a
// module through synthesis (the attribute below): the register in front of the table then
// stays in front of it. Why: the open flow's synthesis (yosys; docs/gates/silicon_probe.md,
// 2026-12-01) takes a table behind a register for a memory with a registered read and moves
// the register behind the table, so the table's logic joins the cycle before it. In
// rx_symbol that cycle already holds c·θ and two subtractions, and the path from the
// counter to the moved register missed 160 MHz by 0.39 ns in the receiver whole.
// No function of its own: (c, s) = (nco_cos(r), nco_sin(r)) of rx_front_rom_pkg, r below
// 2^(L−2); the caller folds by the quadrant. A tool that does not know the attribute
// ignores it.
// Golden model: none of its own (the callers'; the table is radio_phy::nco's). Gate: the
// callers' gates (make -C hw rx_symbol nco handoff handoff_n).

`default_nettype none

(* keep_hierarchy *)
module nco_table
    import rx_front_rom_pkg::*;
(
    input  wire logic        [NCO_LUT_BITS-3:0] r,
    output wire logic signed [NCO_AMP_BITS-1:0] c,
    output wire logic signed [NCO_AMP_BITS-1:0] s
);
    assign c = nco_cos(int'(r));
    assign s = nco_sin(int'(r));
endmodule

`default_nettype wire
