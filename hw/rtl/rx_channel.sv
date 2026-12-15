// The channel block of one chain (ADR 0010, decisions 1 and 6.2; R0-09's data path): today's
// ports over rx_channel_n with NCH = NTX = 1 (ADR 0013 decision 3: one transceiver of one chain
// is the same path to the bit and to the cycle). Function, timing and protocol: rx_channel_n.sv.
// Golden model: radio_phy::rx_ofdm_fixed::{channel_from_bins, tracker_constants, soft_scale}.
// Gate G3: make -C hw rx_channel. Architecture and widths: docs/gates/rx_channel.md (G0),
// tests/g0_rx_channel.rs.

`default_nettype none

module rx_channel
    import rx_channel_pkg::*;
#(
    parameter int NUM_W = 48,
    parameter int DEN_W = 24,
    parameter int Q_W   = 28,
    parameter int QB_W  = $clog2(Q_W + 1)
) (
    input  wire                         clk,
    input  wire                         rst_n,
    input  wire                         drop,
    input  wire                         bin_valid,
    input  wire                         bin_t2,
    input  wire        [5:0]            bin_idx,
    input  wire signed [W_BITS-1:0]     bin_re,
    input  wire signed [W_BITS-1:0]     bin_im,
    output logic                        chan_valid,
    output logic       [4:0]            shift,
    output logic       [GSUM_BITS-1:0]  gsum,
    output logic       [4:0]            gsum_n,
    output logic                        q_valid,
    output logic       [2:0]            q_job,
    output logic       [Q_W-1:0]        q_value,
    input  wire                         scale_req,
    input  wire        [1:0]            scale_mod,
    output logic                        div_start,
    output logic       [NUM_W-1:0]      div_num,
    output logic       [DEN_W-1:0]      div_den,
    output logic       [QB_W-1:0]       div_qbits,
    input  wire                         div_done,
    input  wire        [Q_W-1:0]        div_quot,
    input  wire                         hs_re,
    input  wire        [5:0]            hs_raddr,
    output logic signed [HS_BITS-1:0]   hs_rdata_re,
    output logic signed [HS_BITS-1:0]   hs_rdata_im,
    input  wire                         g_re,
    input  wire        [5:0]            g_raddr,
    output logic       [U_BITS-2:0]     g_rdata
);
    logic [0:0][3:0][U_BITS-2:0] pilot_g;
    logic pilot_unused;
    assign pilot_unused = &{1'b0, pilot_g};

    rx_channel_n #(.NCH(1), .NTX(1), .NUM_W(NUM_W), .DEN_W(DEN_W), .Q_W(Q_W), .QB_W(QB_W)) u_n (
        .clk, .rst_n, .drop, .bin_valid, .bin_t2, .bin_idx,
        .bin_re(bin_re), .bin_im(bin_im), .xcvr(3'd0), .pilot_g,
        .chan_valid, .shift, .gsum, .gsum_n, .q_valid, .q_job, .q_value, .scale_req, .scale_mod,
        .div_start, .div_num, .div_den, .div_qbits, .div_done, .div_quot,
        .hs_re, .hs_raddr, .hs_rdata_re, .hs_rdata_im, .g_re, .g_raddr, .g_rdata
    );
endmodule

`default_nettype wire
