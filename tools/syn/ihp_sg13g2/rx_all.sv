// rx_front, rx_handoff and rx_data joined at their ports, for the silicon probe only
// (docs/gates/silicon_probe.md): the receiver from the ADC's samples to the MAC's octets as
// one placed design, so that the acquisition's strobe, window address and CFO word, the
// hand-off's stream and the verdict back are wires between placed blocks instead of pins with
// an assumed delay. The front and the hand-off as hw/tb/handoff_chain.sv wires them (the same
// stream and reset to both); the hand-off and the data path as rx_handoff_data.sv beside this
// file. Not RTL of the chip, not simulated by the gates, and no decision about the receiver's
// top level, which has its own G0 to come. Every connection is by the modules' own port
// names and widths; nothing is between them but the reset's flip-flop: a chip gives its blocks a
// reset registered on their clock, and without it the pin's delay counts against a path through
// every block (since 2026-12-22, mk7 on; to repeat a run before it take this file of a1f90d2). The
// front's acq_t1, acq_coarse and acq_fine (for the gates and the block above) end here.

`default_nettype none

module rx_all
    import rx_front_rom_pkg::*;
(
    input  wire                              clk,
    input  wire                              rst_n,       // two cycles at least (rx_data_n)
    input  wire        [15:0]                ratio,
    // from the ADC
    input  wire                              in_valid,
    input  wire signed [Y_BITS-2:0]          in_re,
    input  wire signed [Y_BITS-2:0]          in_im,
    // detector A's search, with each sample, and its θ² register (Q18, from the MAC)
    input  wire                              search_en,
    input  wire        [THETA_BITS-1:0]      theta,
    input  wire                              search_b_en,
    input  wire        [THETA_B_BITS-1:0]    theta_b,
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
    localparam int POS_W = $clog2(HISTORY);
    localparam int P     = NCO_PHASE_BITS;

    logic                     acq_valid;
    logic [POS_W-1:0]         acq_fft, acq_t1;
    logic signed [P-1:0]      acq_cfo, acq_coarse, acq_fine;
    logic                     s_valid, s_ready, s_end, s_first;
    logic [1:0]               s_kind;
    logic signed [Y_BITS-1:0] s_re, s_im;
    logic signed [P-1:0]      s_cfo;
    logic [7:0]               s_tag;
    logic                     sig_valid, sig_fail, sig_patient;
    logic [7:0]               sig_tag;
    logic [10:0]              sig_symbols;
    logic [15:0]              age;

    // One register of the reset for each part: a single one drove 525 pins over the whole core, and the
    // nets behind it were co57's slowest after global routing (silicon_probe.md, 2027-01-01). As the
    // library's cells: the synthesis merges three registers of the same input into one, `keep` on the
    // signals or not (gd31). All three fall and rise in the same cycle.
    wire rst_f, rst_h, rst_d;
    (* keep *) sg13g2_dfrbpq_1 u_rst_f (.CLK(clk), .RESET_B(1'b1), .D(rst_n), .Q(rst_f));
    (* keep *) sg13g2_dfrbpq_1 u_rst_h (.CLK(clk), .RESET_B(1'b1), .D(rst_n), .Q(rst_h));
    (* keep *) sg13g2_dfrbpq_1 u_rst_d (.CLK(clk), .RESET_B(1'b1), .D(rst_n), .Q(rst_d));

    rx_front u_front (
        .clk, .rst_n(rst_f), .in_valid, .in_re, .in_im, .search_en, .theta, .search_b_en, .theta_b,
        .acq_valid, .acq_fft, .acq_t1, .acq_cfo, .acq_coarse, .acq_fine
    );

    rx_handoff u_ho (
        .clk, .rst_n(rst_h), .in_valid, .in_re, .in_im, .acq_valid, .acq_fft, .acq_cfo,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .out_ready(s_ready), .out_valid(s_valid), .out_end(s_end), .out_kind(s_kind),
        .out_first(s_first), .out_re(s_re), .out_im(s_im), .out_cfo(s_cfo), .out_tag(s_tag),
        .hold, .age
    );

    rx_data u_data (
        .clk, .rst_n(rst_d), .ratio,
        .in_valid(s_valid), .in_ready(s_ready), .in_end(s_end), .in_kind(s_kind),
        .in_first(s_first), .in_re(s_re), .in_im(s_im), .in_cfo(s_cfo), .in_tag(s_tag),
        .age,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .rx_start, .rx_rate, .rx_length, .oct_valid, .oct_data, .oct_first, .oct_last,
        .oct_seed, .oct_service, .rx_end, .rx_end_status, .rx_end_info, .rx_age_valid, .rx_age
    );

    logic unused;
    assign unused = &{1'b0, acq_t1, acq_coarse, acq_fine};
endmodule

`default_nettype wire
