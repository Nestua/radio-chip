// Test wrapper for gate G3 `det` (make -C hw det): the receiver's step 1, DC blocker into
// detector A, as the top level will wire them. Not synthesised on its own.

`default_nettype none

module det_chain
    import rx_front_rom_pkg::*;
(
    input  wire logic                     clk,
    input  wire logic                     rst_n,
    input  wire logic                     in_valid,
    input  wire logic signed [Y_BITS-2:0] in_re,      // 12-bit ADC
    input  wire logic signed [Y_BITS-2:0] in_im,
    output logic                          y_valid,
    output logic signed [Y_BITS-1:0]      y_re,
    output logic signed [Y_BITS-1:0]      y_im,
    output logic                          d_valid,
    output logic                          fire,
    output logic                          rise,
    output logic                          event_o
);
    /* verilator lint_off PINCONNECTEMPTY */
    dc_block u_dc (
        .clk, .rst_n, .in_valid, .in_re, .in_im,
        .out_valid(y_valid), .out_re(y_re), .out_im(y_im),
        .out_h_re(), .out_h_im()                // the decision's copy (gates: front, rx_top)
    );
    det_a u_det (
        .clk, .rst_n, .in_next(in_valid), .in_valid(y_valid), .in_re(y_re), .in_im(y_im), .clear(1'b0),
        .search_en(1'b1), .theta(THETA_BITS'(THETA_NUM)),
        .c_valid(), .c_re(), .c_im(),           // the latch's (gate: make -C hw latch)
        .w_re(), .w_im(), .s_sum(),             // det_b's (gate: make -C hw det_b)
        .out_valid(d_valid), .fire, .rise, .event_o
    );
    /* verilator lint_on PINCONNECTEMPTY */
endmodule

`default_nettype wire
