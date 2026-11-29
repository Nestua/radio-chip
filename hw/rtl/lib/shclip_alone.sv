// A scale by a variable shift, rounded, clipped and signed, that the synthesis tool maps by
// itself: y = ± min((mag + 2^(down−1)) >> down, 2^(OUT_W−1) − 1) in a module of its own, kept as a
// module through synthesis (the attribute below), as lib/addround_alone.sv is for a sum
// and its narrowing (ADR 0011). A carry chain of W + 1 bits, a shifter, a comparison and a
// negation in one cycle.
// Measured through the open flow (yosys with ABC, IHP SG13G2; docs/gates/silicon_probe.md,
// 2026-11-29, run HK1): rx_symbol's soft pass, cur_down → soft_v, inside the
// flattened rx_handoff with rx_data was 44 cells and 6.0 ns with no repair buffer on it,
// 0.09 ns from missing 160 MHz.
// No function of its own: the expression as the caller had it, the sum in W + 1 bits (no
// carry lost). Parameters are widths only (ADR 0011): the clip is the output's largest
// magnitude. down = 0 is outside its use, as it was in the caller: the rounding term is
// then 2^31 and the result is not mag (rx_symbol's down is at least S_FRAC).
// Golden model: none of its own (the caller's). Gate: the caller's (make -C hw rx_symbol).

`default_nettype none

(* keep_hierarchy *)
module shclip_alone #(
    parameter int W     = 36,
    parameter int OUT_W = 8
) (
    input  wire logic [W-1:0]            mag,
    input  wire logic [4:0]              down,
    input  wire logic                    neg,
    output wire logic signed [OUT_W-1:0] y
);
    localparam int MAX = (1 << (OUT_W - 1)) - 1;
    logic [W:0]       r;
    logic [OUT_W-2:0] c;
    assign r = ((W+1)'(mag) + ((W+1)'(1) << (down - 5'd1))) >> down;
    assign c = r > (W+1)'(MAX) ? (OUT_W-1)'(MAX) : r[OUT_W-2:0];
    assign y = neg ? -OUT_W'(c) : OUT_W'(c);
endmodule

`default_nettype wire
