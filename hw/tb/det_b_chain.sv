// Test wrapper for gate G3 `det_b` (make -C hw det_b): detector B on detector A's samples and
// energy sum, as rx_front wires them (Q25). Not synthesised on its own.

`default_nettype none

module det_b_chain
    import rx_front_rom_pkg::*;
(
    input  wire logic                       clk,
    input  wire logic                       rst_n,
    input  wire logic                       in_next,
    input  wire logic                       in_valid,
    input  wire logic signed [Y_BITS-1:0]   in_re,
    input  wire logic signed [Y_BITS-1:0]   in_im,
    input  wire logic                       search_en,
    input  wire logic [THETA_B_BITS-1:0]    theta_b,
    output logic                            m_valid,
    output logic signed [DET_BITS+5:0]      m_re,
    output logic signed [DET_BITS+5:0]      m_im,
    output logic                            s_valid,
    output logic [2*DET_BITS+11:0]          num,
    output logic [2*DET_BITS+4:0]           e,
    output logic                            out_valid,
    output logic                            fire,
    output logic                            event_o
);
    logic [STF_PERIOD-1:0][DET_BITS-1:0] w_re, w_im;
    logic [2*DET_BITS+4:0]               s_sum;
    /* verilator lint_off PINCONNECTEMPTY */
    det_a u_det_a (
        .clk, .rst_n, .in_next, .in_valid, .in_re, .in_im, .clear(1'b0), .search_en(1'b0),
        .theta(THETA_BITS'(THETA_NUM)), .c_valid(), .c_re(), .c_im(), .w_re, .w_im, .s_sum,
        .out_valid(), .fire(), .rise(), .event_o()      // A's own (gates: det, det_y)
    );
    /* verilator lint_on PINCONNECTEMPTY */
    det_b u_det_b (
        .clk, .rst_n, .in_valid, .w_re, .w_im, .s_sum, .search_en, .theta_b,
        .m_valid, .m_re, .m_im, .s_valid, .num, .e, .out_valid, .fire, .event_o
    );
endmodule

`default_nettype wire
