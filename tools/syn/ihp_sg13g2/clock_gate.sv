// hw/rtl/lib/clock_gate.sv for the open flow's IHP SG13G2: the library's clock gate.

`default_nettype none

module clock_gate (
    input  wire logic clk,
    input  wire logic en,
    output wire logic gclk
);
    (* keep *) sg13g2_lgcp_1 u_g (.CLK(clk), .GATE(en), .GCLK(gclk));
endmodule

`default_nettype wire
