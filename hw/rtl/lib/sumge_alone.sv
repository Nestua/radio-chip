// A comparison of two sums that the synthesis tool maps by itself: y = Σ a[i] ≥ Σ b[j] + KB, in a
// module of its own, kept as a module through synthesis (the attribute below; ADR 0011). All
// the operands go into one sum, Σ a − Σ b, and y is its sign: one tree of adders and one
// carry chain, instead of a sum, a product by a constant and a comparison one after another.
// Measured through the open flow (yosys with ABC, IHP SG13G2; docs/gates/silicon_probe.md,
// 2026-11-29 and 30): det_a's threshold, |C|²·2^16 ≥ THETA_NUM·P1·P2, with the products, the
// sum and the product by the constant in one cycle and the comparison in the next, missed
// 160 MHz by 1.40 ns in the first of the two; with the products alone in that cycle and this
// module in the next (eight operands of 80 bits) det_a closes by 0.36 to 0.55 ns over
// three placement seeds; with the squares' parts summed here too (ten operands and the
// constant KB), by 0.49 to 0.54 ns. With P1·P2 in two parts (sixteen operands) this
// module's paths were +0.42 and +0.54 ns in two seeds of det_a alone, with it in four
// (twenty-two) +0.23 and +0.43 ns (2026-12-07).
// No function of its own: unsigned operands of W bits, the sums exact (G more bits than W,
// for the larger count of operands, and a sign). A constant operand is not free: the tool
// does not carry a caller's constants through a kept module's ports (with nine zero
// operands of fifteen this module was 0.10 mm² in det_a), so the caller passes only
// the operands it has. A constant the caller does need on b's side is the parameter KB,
// which the tool folds into the sum inside the module.
// Golden model: none of its own (the caller's). Gate: make -C hw sumge (exact sums, with
// equalities and their neighbours), and the caller's (make -C hw det, det_ge).

`default_nettype none

(* keep_hierarchy *)
module sumge_alone #(
    parameter int W  = 80,
    parameter int NA = 2,
    parameter int NB = 2,
    parameter logic [W-1:0] KB = '0
) (
    input  wire logic [NA-1:0][W-1:0] a,
    input  wire logic [NB-1:0][W-1:0] b,
    output wire logic                 y
);
    localparam int G = $clog2((NA > NB + 1 ? NA : NB + 1) + 1);   // KB as one more of b
    localparam int X = W + G + 1;
    logic [X-1:0] d;
    always_comb begin
        d = -X'(KB);
        for (int i = 0; i < NA; i++) d = d + X'(a[i]);
        for (int j = 0; j < NB; j++) d = d - X'(b[j]);
    end
    assign y = !d[X-1];
endmodule

`default_nettype wire
