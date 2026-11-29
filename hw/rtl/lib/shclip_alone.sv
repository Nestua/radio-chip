// A scale by a variable shift, rounded, clipped and signed, that the synthesis tool maps by
// itself: y = ± min((mag + 2^(down−1)) >> down, MAX) in a module of its own, kept as a
// module through synthesis (the attribute below), as lib/addround_alone.sv is for a sum
// and its narrowing (ADR 0011). A carry chain of W + 1 bits, a shifter, a comparison and a
// negation in one cycle.
// Measured through the open flow (yosys with ABC, IHP SG13G2; docs/gates/silicon_probe.md,
// 2026-11-29, runs HK1 and HK4): rx_symbol's soft pass, cur_down → soft_v, inside the
// flattened rx_handoff with rx_data was 44 cells and 6.0 ns with no repair buffer on it,
// 0.09 ns from missing 160 MHz.
// No function of its own: the expression as the caller had it, the sum in W + 1 bits (no
// carry lost), down = 0 included as it was (the rounding term then shifts out).
// Golden model: none of its own (the caller's). Gate: the caller's (make -C hw rx_symbol).

`default_nettype none

(* keep_hierarchy *)
module shclip_alone #(
    parameter int W     = 36,
    parameter int MAX   = 127,
    parameter int OUT_W = 8
) (
    input  wire logic [W-1:0]            mag,
    input  wire logic [4:0]              down,
    input  wire logic                    neg,
    output wire logic signed [OUT_W-1:0] y
);
    logic [W:0]       r;
    logic [OUT_W-2:0] c;
    assign r = ((W+1)'(mag) + ((W+1)'(1) << (down - 5'd1))) >> down;
    assign c = r > (W+1)'(MAX) ? (OUT_W-1)'(MAX) : r[OUT_W-2:0];
    assign y = neg ? -OUT_W'(c) : OUT_W'(c);
endmodule

`default_nettype wire
