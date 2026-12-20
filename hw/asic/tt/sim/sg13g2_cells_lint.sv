// Behavioural stand-ins of the two IHP SG13G2 standard cells that ring_osc.sv instances, for
// lint only (their port names as in the PDK's liberty; the flow uses the PDK's own cells).
// Written here from the cells' function; nothing copied.

`default_nettype none

module sg13g2_inv_1 (input wire A, output wire Y);
    assign Y = ~A;
endmodule

module sg13g2_nand2_1 (input wire A, input wire B, output wire Y);
    assign Y = ~(A & B);
endmodule

`default_nettype wire
