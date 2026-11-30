// The write side of a narrowing kept with its word: for a value y that a memory stores and a
// reader wants as v = round_sat(y) (IN_W → OUT_W bits, half to even, saturating), the carries
// of v = q + up, q = y without its SHIFT low bits and up 0 or 1 (never past the maximum:
// there round_sat saturates and up is 0). Carry g is up with every bit of q below group g
// set, G bits a group, so that the reader (narrow_rd.sv) adds carry g to group g of q and
// nothing ripples between groups: no carry chain longer than G bits behind the memory's
// output, which is late (a macro's clock to output is 3.95 ns of 6.25 here:
// docs/gates/silicon_probe.md, 2026-11-30). The narrowing itself is round_sat's, made once.
// Golden model: none of its own (round_sat's, radio_phy::fixed). Gate G3: make -C hw narrow
// (every y, with narrow_rd, against round_sat and against the rounding written out in the
// testbench).

`default_nettype none

module narrow_wr #(
    parameter int IN_W  = 13,
    parameter int OUT_W = 12,
    parameter int G     = 4,                  // bits a carry group
    localparam int N    = OUT_W / G           // groups
) (
    input  wire logic signed [IN_W-1:0] y,
    output logic [N-1:0]                c
);
    localparam int SHIFT = IN_W - OUT_W;

    if (SHIFT < 1 || G < 1 || OUT_W % G != 0) begin : g_bad_params
        $error("narrow_wr: OUT_W must be whole groups of G bits, and less than IN_W");
    end

    logic signed [OUT_W-1:0] v;
    logic [OUT_W-1:0]        q;
    logic                    up;
    round_sat #(.IN_W(IN_W), .SHIFT(SHIFT), .OUT_W(OUT_W)) u_v (.in(y), .out(v));
    assign q  = y[IN_W-1:SHIFT];
    assign up = unsigned'(v) != q;
    always_comb begin
        for (int g = 0; g < N; g++) begin
            c[g] = up;
            for (int k = 0; k < G * g; k++) if (!q[k]) c[g] = 1'b0;
        end
    end
endmodule

`default_nettype wire
