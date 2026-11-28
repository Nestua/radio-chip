// rx_handoff and rx_data joined at their ports, for the silicon probe only
// (docs/gates/silicon_probe.md, 2026-11-28): the hand-off's stream into the data path, the
// verdict back, and the age's count and stamp (adc_count, end_stamp) as wires between two
// placed blocks instead of pins with an assumed delay. Not RTL of the chip, not simulated by
// the gates, and no decision about the block above rx_data: that block (with rx_front) has
// its own G0 to come. Every connection is by the two modules' own port names and widths
// (rx_handoff.sv out_* / rx_data.sv in_*); nothing is between them.

`default_nettype none

module rx_handoff_data
    import rx_front_rom_pkg::*;
(
    input  wire                              clk,
    input  wire                              rst_n,
    input  wire        [15:0]                ratio,
    // from rx_front and the ADC
    input  wire                              in_valid,
    input  wire signed [Y_BITS-2:0]          in_re,
    input  wire signed [Y_BITS-2:0]          in_im,
    input  wire                              acq_valid,
    input  wire        [$clog2(HISTORY)-1:0] acq_fft,
    input  wire signed [NCO_PHASE_BITS-1:0]  acq_cfo,
    output logic                             hold,
    // to the MAC
    output logic                             rx_start,
    output logic       [2:0]                 rx_rate,
    output logic       [11:0]                rx_length,
    output logic                             oct_valid,
    output logic       [7:0]                 oct_data,
    output logic                             oct_first,
    output logic                             oct_last,
    output logic       [6:0]                 oct_seed,
    output logic       [15:0]                oct_service,
    output logic                             rx_end,
    output logic       [2:0]                 rx_end_status,
    output logic       [1:0]                 rx_end_info,
    output logic                             rx_age_valid,
    output logic       [15:0]                rx_age
);
    logic                             s_valid, s_ready, s_end, s_first;
    logic [1:0]                       s_kind;
    logic signed [Y_BITS-1:0]         s_re, s_im;
    logic signed [NCO_PHASE_BITS-1:0] s_cfo;
    logic [7:0]                       s_tag;
    logic                             sig_valid, sig_fail, sig_patient;
    logic [7:0]                       sig_tag;
    logic [10:0]                      sig_symbols;
    logic [15:0]                      adc_count, end_stamp;

    rx_handoff u_ho (
        .clk, .rst_n, .in_valid, .in_re, .in_im, .acq_valid, .acq_fft, .acq_cfo,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .out_ready(s_ready), .out_valid(s_valid), .out_end(s_end), .out_kind(s_kind),
        .out_first(s_first), .out_re(s_re), .out_im(s_im), .out_cfo(s_cfo), .out_tag(s_tag),
        .hold, .adc_count, .end_stamp
    );

    rx_data u_data (
        .clk, .rst_n, .ratio,
        .in_valid(s_valid), .in_ready(s_ready), .in_end(s_end), .in_kind(s_kind),
        .in_first(s_first), .in_re(s_re), .in_im(s_im), .in_cfo(s_cfo), .in_tag(s_tag),
        .adc_count, .end_stamp,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .rx_start, .rx_rate, .rx_length, .oct_valid, .oct_data, .oct_first, .oct_last,
        .oct_seed, .oct_service, .rx_end, .rx_end_status, .rx_end_info, .rx_age_valid, .rx_age
    );
endmodule

`default_nettype wire
