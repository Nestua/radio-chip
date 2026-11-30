// The read side of a narrowing kept with its word (narrow_wr.sv has the scheme):
// v = round_sat(y), IN_W → OUT_W bits, from y and the carries stored beside it. Group g of v
// is group g of y's high OUT_W bits plus carry g, modulo 2^G: G-bit increments side by side.
// Golden model: none of its own (round_sat's). Gate G3: make -C hw narrow.

`default_nettype none

module narrow_rd #(
    parameter int IN_W  = 13,
    parameter int OUT_W = 12,
    parameter int G     = 4,
    localparam int N    = OUT_W / G
) (
    input  wire logic [IN_W-1:0]     y,
    input  wire logic [N-1:0]        c,
    output logic signed [OUT_W-1:0]  v
);
    localparam int SHIFT = IN_W - OUT_W;

    if (SHIFT < 1 || G < 1 || OUT_W % G != 0) begin : g_bad_params
        $error("narrow_rd: OUT_W must be whole groups of G bits, and less than IN_W");
    end

    always_comb begin
        for (int g = 0; g < N; g++)
            v[G*g +: G] = y[SHIFT + G*g +: G] + G'(c[g]);
    end
    if (SHIFT > 0) begin : g_low
        logic unused;
        assign unused = &{1'b0, y[SHIFT-1:0]};
    end
endmodule

`default_nettype wire
