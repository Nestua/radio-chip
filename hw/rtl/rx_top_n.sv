// The receiver over a link of NCH chains on NTX transceivers (R0-17; G0: docs/gates/rx_front.md,
// 2026-12-18, chain 0 the master, Q12): rx_top with rx_handoff_n and rx_data_n. Chain 0's ADC
// feeds the front (the search, the decision, the acquisition) and, with every other chain's,
// the hand-off: one control, a slice per chain. Golden model:
// radio_phy::rx_handoff::run_handoff_link with radio_phy::rx_data::RxDataSchedule::new_link as
// its reader, whose events and their cycles the gate holds the pins to. Gate G3:
// make -C hw rx_top_n.
//
// The joins are rx_top's. xcvr[c] is chain c's transceiver (rx_data_n's map, held).
//
// In: the ADCs (one in_valid for all, 12-bit in_re/in_im a chain), ratio, xcvr.
// Out: the MAC's events (rx_data_n's), and hold for the gain control (chain 0's).

`default_nettype none

module rx_top_n
    import rx_front_rom_pkg::*;
#(
    parameter int NCH       = 2,          // chains, 1 to 8
    parameter int NTX       = 2,          // transceivers, 1 to min(NCH, 6)
    parameter int D_SAMPLES = 4,
    parameter int W         = SEARCH_W
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,       // synchronous, active low
    input  wire logic [15:0]              ratio,
    input  wire logic                     search_en,   // detector A's search, with each sample (Q18)
    input  wire logic [THETA_BITS-1:0]    theta,       // detector A's θ² = theta/2^THETA_SHIFT (Q18)
    input  wire logic                     search_b_en, // detector B's search, with each sample (Q25)
    input  wire logic [THETA_B_BITS-1:0]  theta_b,     // detector B's θ_B = theta_b/2^THETA_B_BITS (Q25)
    input  wire logic [NCH-1:0][2:0]      xcvr,
    input  wire logic                     in_valid,
    input  wire logic signed [NCH-1:0][Y_BITS-2:0] in_re,   // 12-bit ADC, chain c
    input  wire logic signed [NCH-1:0][Y_BITS-2:0] in_im,
    output logic                          hold,
    output logic                          rx_start,
    output logic [2:0]                    rx_rate,
    output logic [11:0]                   rx_length,
    output logic                          oct_valid,
    output logic [7:0]                    oct_data,
    output logic                          oct_first,
    output logic                          oct_last,
    output logic [6:0]                    oct_seed,
    output logic [15:0]                   oct_service,
    output logic                          rx_end,
    output logic [2:0]                    rx_end_status,
    output logic [1:0]                    rx_end_info,
    output logic                          rx_age_valid,
    output logic [15:0]                   rx_age
);
    localparam int POS_W = $clog2(HISTORY);
    localparam int P     = NCO_PHASE_BITS;

    logic                     acq_valid;
    logic [POS_W-1:0]         acq_fft, acq_t1;
    logic signed [P-1:0]      acq_cfo, acq_coarse, acq_fine;

    logic                     s_valid, s_ready, s_end, s_first;
    logic [1:0]               s_kind;
    logic signed [NCH-1:0][Y_BITS-1:0] s_re, s_im;
    logic signed [P-1:0]      s_cfo;
    logic [7:0]               s_tag;
    logic [15:0]              adc_count, end_stamp;

    logic                     sig_valid, sig_fail, sig_patient;
    logic [7:0]               sig_tag;
    logic [10:0]              sig_symbols;

    rx_front #(.D_SAMPLES(D_SAMPLES), .W(W)) u_front (
        .clk, .rst_n, .in_valid, .in_re(in_re[0]), .in_im(in_im[0]),
        .search_en, .theta, .search_b_en, .theta_b,
        .acq_valid, .acq_fft, .acq_t1, .acq_cfo, .acq_coarse, .acq_fine
    );

    rx_handoff_n #(.NCH(NCH), .W(W)) u_handoff (
        .clk, .rst_n, .in_valid, .in_re, .in_im,
        .acq_valid, .acq_fft, .acq_cfo,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .out_ready(s_ready), .out_valid(s_valid), .out_end(s_end), .out_kind(s_kind),
        .out_first(s_first), .out_re(s_re), .out_im(s_im), .out_cfo(s_cfo), .out_tag(s_tag),
        .hold, .adc_count, .end_stamp
    );

    rx_data_n #(.NCH(NCH), .NTX(NTX)) u_data (
        .clk, .rst_n, .ratio, .xcvr,
        .in_valid(s_valid), .in_ready(s_ready), .in_end(s_end), .in_kind(s_kind),
        .in_first(s_first), .in_re(s_re), .in_im(s_im), .in_cfo(s_cfo), .in_tag(s_tag),
        .adc_count, .end_stamp,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .rx_start, .rx_rate, .rx_length,
        .oct_valid, .oct_data, .oct_first, .oct_last, .oct_seed, .oct_service,
        .rx_end, .rx_end_status, .rx_end_info, .rx_age_valid, .rx_age
    );

    // The acquisition's T1 and its two CFO terms are the front's for its own gates.
    logic unused;
    assign unused = &{1'b0, acq_t1, acq_coarse, acq_fine};
endmodule

`default_nettype wire
