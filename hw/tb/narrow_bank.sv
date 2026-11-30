// Testbench wrapper for the gate `narrow`: narrow_wr into narrow_rd, as a memory word carries
// them, beside round_sat on the same value. No clock.

`default_nettype none

module narrow_bank #(
    parameter int IN_W  = 13,
    parameter int OUT_W = 12,
    parameter int G     = 4,
    localparam int N    = OUT_W / G
) (
    input  wire logic signed [IN_W-1:0] y,
    output logic [N-1:0]                c,
    output logic signed [OUT_W-1:0]     v,       // through the carries
    output logic signed [OUT_W-1:0]     v_ref    // round_sat
);
    narrow_wr #(.IN_W(IN_W), .OUT_W(OUT_W), .G(G)) u_wr (.y, .c);
    narrow_rd #(.IN_W(IN_W), .OUT_W(OUT_W), .G(G)) u_rd (.y(unsigned'(y)), .c, .v);
    round_sat #(.IN_W(IN_W), .SHIFT(IN_W - OUT_W), .OUT_W(OUT_W)) u_ref (.in(y), .out(v_ref));
endmodule

`default_nettype wire
