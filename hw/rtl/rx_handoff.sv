// The hand-off of one chain: rx_handoff_n with NCH = 1, its ports as they were (R0-17; the
// G0 of 2026-12-18 in docs/gates/rx_front.md). Everything about it is rx_handoff_n.sv's text.
// Golden model: radio_phy::rx_front_fixed::RxHandoffFixed (push) and
// radio_phy::rx_handoff::run_handoff. Gate G3: make -C hw handoff.

`default_nettype none

module rx_handoff
    import rx_front_rom_pkg::*;
#(
    parameter int W            = SEARCH_W,
    localparam int POS_W       = $clog2(HISTORY),
    localparam int P           = NCO_PHASE_BITS,
    localparam int X_W         = Y_BITS - 1,
    localparam int CNT_W       = 16
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,
    input  wire logic                     in_valid,
    input  wire logic signed [X_W-1:0]    in_re,
    input  wire logic signed [X_W-1:0]    in_im,
    input  wire logic                     acq_valid,
    input  wire logic [POS_W-1:0]         acq_fft,
    input  wire logic signed [P-1:0]      acq_cfo,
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
    output logic signed [Y_BITS-1:0]      out_re,
    output logic signed [Y_BITS-1:0]      out_im,
    output logic signed [P-1:0]           out_cfo,
    output logic [7:0]                    out_tag,
    output logic                          hold,
    output logic [CNT_W-1:0]              adc_count,
    output logic [CNT_W-1:0]              end_stamp
);
    rx_handoff_n #(.NCH(1), .W(W)) u_n (
        .clk, .rst_n, .in_valid, .in_re, .in_im, .acq_valid, .acq_fft, .acq_cfo, .sig_valid,
        .sig_tag, .sig_fail, .sig_symbols, .sig_patient, .out_ready, .out_valid, .out_end,
        .out_kind, .out_first, .out_re, .out_im, .out_cfo, .out_tag, .hold, .adc_count,
        .end_stamp
    );
endmodule

`default_nettype wire
