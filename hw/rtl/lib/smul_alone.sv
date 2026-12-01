// A signed product that the synthesis tool maps by itself: a · b in a module of its own,
// kept as a module through synthesis (the attribute below), as lib/mul_alone.sv is for an
// unsigned one. Measured through the open flow (yosys with ABC, IHP SG13G2;
// docs/gates/silicon_probe.md, 2026-11-28): dc_estimate's four products S·d* closed 160 MHz
// with rx_handoff alone and missed it by more than a nanosecond after placement inside the
// flattened rx_handoff with rx_data.
// No function of its own: y = a · b, exact, AW + BW bits. A tool that does not know the
// attribute ignores it.
// Golden model: none of its own (the callers' models). Gate: the callers' gates
// (make -C hw dc_estimate; make -C hw rx_symbol).

`default_nettype none

(* keep_hierarchy *)
module smul_alone #(
    parameter int AW = 16,
    parameter int BW = 16
) (
    input  wire logic signed [AW-1:0]    a,
    input  wire logic signed [BW-1:0]    b,
    output wire logic signed [AW+BW-1:0] y
);
    assign y = (AW+BW)'(a) * (AW+BW)'(b);
endmodule

`default_nettype wire
