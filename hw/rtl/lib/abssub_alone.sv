// |a| − b that the synthesis tool maps by itself: the magnitude of a signed value less
// another, in a module of its own, kept as a module through synthesis (the attribute below;
// ADR 0011), as lib/add_alone.sv is for an add. For a fold of a demapper, |v| − t, where two
// of them follow each other in a cycle. Measured through the open flow (yosys with ABC, IHP
// SG13G2; docs/gates/silicon_probe.md, 2026-12-01): rx_symbol's ||v| − t_hi| − t_lo, four
// carry chains of 17 bits in the block's body, was the receiver's least path in one seed
// (r4_im → r5_m, −0.51 ns, 33 of the timing repair's buffers in series on it).
// No function of its own: y = (a < 0 ? −a : a) − b, modulo 2^W. A tool that does not know
// the attribute ignores it.
// Golden model: none of its own (the callers' models). Gate: the callers' gates
// (make -C hw rx_symbol).

`default_nettype none

(* keep_hierarchy *)
module abssub_alone #(
    parameter int W = 17
) (
    input  wire logic signed [W-1:0] a,
    input  wire logic signed [W-1:0] b,
    output wire logic signed [W-1:0] y
);
    assign y = (a[W-1] ? -a : a) - b;
endmodule

`default_nettype wire
