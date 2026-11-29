// A sum or difference and its narrowing that the synthesis tool maps by themselves:
// round_sat(a + b) or round_sat(a − b) in a module of its own, kept as a module through
// synthesis (the attribute below), as lib/add_alone.sv is for a plain add. Two carry chains
// in one cycle (the sum, then the rounding's increment) and the saturation behind them.
// Measured through the open flow (yosys with ABC, IHP SG13G2; docs/gates/silicon_probe.md,
// 2026-11-29): rx_symbol's rotation, r3 → r4, inside the flattened rx_handoff with rx_data
// was about 30 cells and 6.2 ns with no repair buffer on it, and missed 160 MHz in two
// placement seeds of five.
// No function of its own: y = round_sat(a ± b) with the sum modulo 2^W, as the caller had
// it. A tool that does not know the attribute ignores it.
// Golden model: none of its own (the callers' models; round_sat's is in its header).
// Gate: the callers' gates (make -C hw rx_symbol).

`default_nettype none

(* keep_hierarchy *)
module addround_alone #(
    parameter int W     = 28,
    parameter int SHIFT = 8,
    parameter int OUT_W = 20,
    parameter bit SUB   = 1'b0
) (
    input  wire logic signed [W-1:0]     a,
    input  wire logic signed [W-1:0]     b,
    output wire logic signed [OUT_W-1:0] y
);
    logic signed [W-1:0] s;
    assign s = SUB ? a - b : a + b;
    round_sat #(.IN_W(W), .SHIFT(SHIFT), .OUT_W(OUT_W)) u_rs (.in(s), .out(y));
endmodule

`default_nettype wire
