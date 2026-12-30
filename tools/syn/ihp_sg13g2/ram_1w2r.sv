// ram_1w2r for the open ASIC flow on IHP SG13G2, beside ram_1w1r.sv (its header has the sizes and what
// is a macro). Two copies of the memory, as hw/rtl/lib/ram_1w2r.sv, where a copy is a macro; one set
// of flip-flops with two read ports where it is flip-flops. The synthesis made that of the two copies
// by itself, but does not merge them behind two clock gates.

`default_nettype none

module ram_1w2r #(
    parameter int W     = 16,
    parameter int DEPTH = 64,
    parameter int AW    = $clog2(DEPTH),
    parameter bit CHECK_COLLISION = 1'b1
) (
    input  wire logic          clk,
    input  wire logic          we,
    input  wire logic [AW-1:0] waddr,
    input  wire logic [W-1:0]  wdata,
    input  wire logic          re_a,
    input  wire logic [AW-1:0] raddr_a,
    output logic [W-1:0]       rdata_a,
    input  wire logic          re_b,
    input  wire logic [AW-1:0] raddr_b,
    output logic [W-1:0]       rdata_b
);
`ifdef RAM_MID_FLOPS
    localparam bit MID_FLOPS = 1'b1;
`else
    localparam bit MID_FLOPS = 1'b0;
`endif
    // ram_1w1r.sv's condition for flip-flops
    if (DEPTH > 512 || W > 64 || (DEPTH > 64 && W > 32)
        || (MID_FLOPS && DEPTH > 64 && DEPTH < 512)) begin : g_flops
        logic         wclk;
        logic [W-1:0] mem [0:DEPTH-1];
        clock_gate u_we (.clk, .en(we), .gclk(wclk));
        always_ff @(posedge clk) begin
            if (re_a) rdata_a <= mem[raddr_a];
            if (re_b) rdata_b <= mem[raddr_b];
        end
        always_ff @(posedge wclk) if (we) mem[waddr] <= wdata;
    end else begin : g_two
        ram_1w1r #(.W(W), .DEPTH(DEPTH), .AW(AW), .CHECK_COLLISION(CHECK_COLLISION)) u_a (
            .clk, .we, .waddr, .wdata, .re(re_a), .raddr(raddr_a), .rdata(rdata_a)
        );
        ram_1w1r #(.W(W), .DEPTH(DEPTH), .AW(AW), .CHECK_COLLISION(CHECK_COLLISION)) u_b (
            .clk, .we, .waddr, .wdata, .re(re_b), .raddr(raddr_b), .rdata(rdata_b)
        );
    end
endmodule

`default_nettype wire
