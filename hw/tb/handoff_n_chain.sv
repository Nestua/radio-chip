// Testbench wrapper for the gate `handoff_n` (R0-17): handoff_chain.sv over NCH chains, chain
// 0's samples to the front and to the hand-off, the others to the hand-off only. Otherwise
// handoff_chain.sv's text: the front's top level and the hand-off behind
// it, as a receiver will wire them. The same stream and reset to both (the hand-off's
// history counts the front's samples), the acquisition's strobe, window address and CFO
// word from the one to the other, and a probe of the offset. Not synthesised on its own: the receiver's top level
// arrives with the decoder.

`default_nettype none

module handoff_n_chain
    import rx_front_rom_pkg::*;
#(
    parameter int NCH       = 2,
    parameter int D_SAMPLES = 4,
    parameter int W         = SEARCH_W,
    localparam int POS_W    = $clog2(HISTORY),
    localparam int P        = NCO_PHASE_BITS
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,
    input  wire logic                     in_valid,
    input  wire logic signed [NCH-1:0][Y_BITS-2:0] in_re,
    input  wire logic signed [NCH-1:0][Y_BITS-2:0] in_im,
    input  wire logic                     sig_valid,
    input  wire logic [7:0]               sig_tag,
    input  wire logic                     sig_fail,
    input  wire logic [10:0]              sig_symbols,
    input  wire logic                     sig_patient,
    input  wire logic                     out_ready,
    output logic                          out_valid,
    output logic                          out_end,
    output logic [1:0]                    out_kind,
    output logic                          out_first,
    output logic signed [NCH-1:0][Y_BITS-1:0] out_re,
    output logic signed [NCH-1:0][Y_BITS-1:0] out_im,
    output logic signed [P-1:0]           out_cfo,
    output logic [7:0]                    out_tag,
    output logic                          hold,
    output logic [15:0]                   adc_count,
    output logic [15:0]                   end_stamp,
    // probe: the offset and whether it is registered
    output logic                          p_dc_v,
    output logic signed [Y_BITS-2:0]      p_dc_re,
    output logic signed [Y_BITS-2:0]      p_dc_im
);
    logic                acq_valid;
    logic [POS_W-1:0]    acq_fft, acq_t1;
    logic signed [P-1:0] acq_cfo, acq_coarse, acq_fine;

    rx_front #(.D_SAMPLES(D_SAMPLES), .W(W)) u_front (
        .clk, .rst_n, .in_valid, .in_re(in_re[0]), .in_im(in_im[0]),
        .search_en(1'b1), .theta(THETA_BITS'(THETA_NUM)),
        .search_b_en(1'b1), .theta_b(THETA_B_BITS'(THETA_B_NUM)),
        .acq_valid, .acq_fft, .acq_t1, .acq_cfo, .acq_coarse, .acq_fine
    );
    rx_handoff_n #(.NCH(NCH), .W(W)) u_handoff (
        .clk, .rst_n, .in_valid, .in_re, .in_im,
        .acq_valid, .acq_fft, .acq_cfo,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .out_ready, .out_valid, .out_end, .out_kind, .out_first, .out_re, .out_im,
        .out_cfo, .out_tag, .hold, .adc_count, .end_stamp
    );

    assign p_dc_v  = u_handoff.dc_v;
    assign p_dc_re = u_handoff.g_slice[0].u_slice.dc_re;
    assign p_dc_im = u_handoff.g_slice[0].u_slice.dc_im;

    logic unused;
    assign unused = &{1'b0, acq_t1, acq_coarse, acq_fine};
endmodule

`default_nettype wire
