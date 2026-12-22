// R0-14 (a), ADR 0014 decisions 1 to 3: one ring oscillator of the silicon probe and its divider.
// N stages: the enable NAND and N − 1 inverters (N odd, so the loop inverts), instanced by the
// PDK's cell names with keep so that synthesis leaves the loop. The tap drives a ripple divider
// of D toggle flip-flops in the ring's own clock; `tick` (the last stage) is the only signal
// that leaves this domain, into ring_meter's synchroniser. The divider has no reset: while the
// ring is off nothing toggles, and the meter counts edges, not states.
// Gate: none in simulation (a ring is not simulated cycle-true); the flow's estimate of its
// frequency at three corners and the count on silicon (docs/gates/silicon_probe.md). Lint uses
// behavioural stand-ins of the two cells (sim/sg13g2_cells_lint.sv); the waivers for the loop
// are limited to this file (lint.vlt).
// The cells are IHP SG13G2's; with TT_SG13CMOS5L defined, SG13CMOS5L's, the same two cells under
// that PDK's names (identical liberty tables at three corners, silicon_probe.md 2026-12-22).

`default_nettype none

`ifdef TT_SG13CMOS5L
`define TT_NAND2 sg13cmos5l_nand2_1
`define TT_INV sg13cmos5l_inv_1
`else
`define TT_NAND2 sg13g2_nand2_1
`define TT_INV sg13g2_inv_1
`endif

module ring_osc #(
    parameter int N = 51,  // stages in the loop, odd
    parameter int D = 10   // divider stages: tick = ring / 2^D
) (
    input  wire  en,       // high: the ring runs
    output logic tick
);
    if (N % 2 == 0 || N < 3) begin : g_bad_n
        $error("ring_osc: N must be odd and at least 3");
    end

    (* keep *) wire [N-1:0] n;

    (* keep *) `TT_NAND2 u_en (.A(en), .B(n[N-1]), .Y(n[0]));
    for (genvar i = 1; i < N; i++) begin : g_inv
        (* keep *) `TT_INV u_inv (.A(n[i-1]), .Y(n[i]));
    end

    // Ripple divider: stage 0 toggles on the tap's rising edge, each next stage on the previous
    // one's falling edge (a count upward).
    logic [D-1:0] q;
    always_ff @(posedge n[N-1]) q[0] <= ~q[0];
    for (genvar i = 1; i < D; i++) begin : g_div
        always_ff @(negedge q[i-1]) q[i] <= ~q[i];
    end
    assign tick = q[D-1];
endmodule

`undef TT_NAND2
`undef TT_INV
`default_nettype wire
