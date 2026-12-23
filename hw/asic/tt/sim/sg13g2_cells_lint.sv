// Behavioural stand-ins of the two IHP standard cells that ring_osc.sv instances (SG13G2's
// names, or SG13CMOS5L's with TT_SG13CMOS5L defined), for lint only (their port names as in the PDK's liberty; the flow uses the PDK's own cells).
// Written here from the cells' function; nothing copied.

`default_nettype none

`ifdef TT_SG13CMOS5L
module sg13cmos5l_inv_1 (input wire A, output wire Y);
    assign Y = ~A;
endmodule

module sg13cmos5l_nand2_1 (input wire A, input wire B, output wire Y);
    assign Y = ~(A & B);
endmodule
`else
module sg13g2_inv_1 (input wire A, output wire Y);
    assign Y = ~A;
endmodule

module sg13g2_nand2_1 (input wire A, input wire B, output wire Y);
    assign Y = ~(A & B);
endmodule
`endif

`default_nettype wire
