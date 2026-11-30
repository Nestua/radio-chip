// A sum of several operands that the synthesis tool maps by itself: y = Σ a[i] − Σ b[j],
// modulo 2^W, in a module of its own, kept as a module through synthesis (the attribute
// below; ADR 0011): one tree of adders and one carry chain, instead of one add after another.
// For a running sum that takes more than one new term a cycle. Measured through the open flow
// (yosys with ABC, IHP SG13G2; docs/gates/silicon_probe.md, 2026-11-30): rx_search's
// |c|² = re² + im², the two squares and their sum in one cycle, missed 160 MHz by 1.01 ns in
// the front; with the squares alone in that cycle and both of them terms of the energy's
// running sum here, a cycle on, the figures are in that journal.
// No function of its own: operands of W bits, the result modulo 2^W (the caller says why W
// bits hold it). A constant operand is not free behind a kept module's ports
// (lib/sumge_alone.sv), so the caller passes only the operands it has.
// Golden model: none of its own (the caller's). Gate: the caller's (make -C hw search,
// make -C hw search_alone).

`default_nettype none

(* keep_hierarchy *)
module sum_alone #(
    parameter int W  = 44,
    parameter int NA = 3,
    parameter int NB = 1
) (
    input  wire logic [NA-1:0][W-1:0] a,
    input  wire logic [NB-1:0][W-1:0] b,
    output logic [W-1:0]              y
);
    always_comb begin
        y = '0;
        for (int i = 0; i < NA; i++) y = y + a[i];
        for (int j = 0; j < NB; j++) y = y - b[j];
    end
endmodule

`default_nettype wire
