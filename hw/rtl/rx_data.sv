// The data path's top level behind rx_handoff (R0-09, ADR 0010 decisions 1, 2, 5 and 6.2): the
// reader of the hand-off's stream, the FFT, the channel and quotients, the symbol block, the
// tracker with the shared CORDIC and divider, the deinterleaver, the Viterbi decoder, SIGNAL's
// verdict and the octets, and the MAC's events. G0: docs/gates/rx_data.md. Golden models:
// radio_phy::rx_data_fixed::RxDataFixed for what comes out, radio_phy::rx_data::RxDataSchedule
// for the cycle of every beat taken and every event. Gate G3: make -C hw rx_data, at these pins
// a cycle at a time. Since R0-17 a wrapper: rx_data_n with NCH = NTX = 1 (its body is this
// block's former body; what follows describes it).
//
// In: the hand-off's stream (in_valid/in_ready; in_end with in_kind: a mark; in_first with
// in_cfo and in_tag on a stream's first sample); ratio, the MAC's fs/fc register (0: none).
// Out: the verdict for the hand-off (sig_valid with sig_tag, sig_fail, sig_symbols,
// sig_patient: rx_handoff takes them on the next edge); for the MAC rx_start (rate, length),
// the octets (rx_octets' outputs) and rx_end with a status. An event "in cycle c" is a register
// output seen in cycle c (rx_start and SIGNAL's failure are rx_signal's sig_valid; the octets
// and their ends rx_octets'; the ends by a mark this block's own register, or, for a frame cut
// before any data window and after SIGNAL's, rx_signal's sig_valid itself: the end in
// rx_start's cycle).
//
// The reader (radio_phy::rx_data's "The reader"; in_ready is a register): in_ready for cycle c
// is computed on edge c − 1 from the state after that edge. Windows: T1 at beats 0 … 63, T2 at
// 64 … 127, SIGNAL at 144, data symbol k at 144 + 80·k + σ, σ the tracker's moves so far
// (move_early −1, move_late +1, with each θ, θ0's included). A window's samples go to fft64 through one register;
// T1 and T2 with in_next on their 64th. SIGNAL's window is at 144 (θ0's move acts from data
// symbol 1 on, as in the model). Data symbol k's window: beats before its old place less one
// (σ without θ of symbol k − 1) are taken freely; from there on, only from θ of symbol k − 1
// seen (+ 1: the registered ready), for k ≥ 2 also the verdict seen; its first sample also
// waits for the FFT's flush (65 cycles after the last flushed window's 64th sample) and for
// rx_symbol's bins_ok. From the frame's last window on, or after a failed SIGNAL, with the
// verdict seen: the tail is taken and dropped. After a mark: nothing until the packet's end is
// out.
//
// rx_end status: 0 decoded, 1 seed zero (rx_octets), 2 SIGNAL failed (rx_end_info: rx_signal's
// sig_why), 3 truncated (a mark of kind 0 or 1 before the frame's end), 4 aborted (rx_end_info
// the mark's kind, 2 or 3). An end by a mark comes in the cycle after the mark, or once the data
// windows complete have been decoded (their last trellis step + 7 cycles), and never before the
// verdict when SIGNAL's window was complete. The drop to every block is the end itself.
//
// The age (the founder, 2026-11-25; docs/gates/rx_data.md): rx_age = adc_count − end_stamp
// modulo 2^16, both from rx_handoff (the samples written before this cycle, and the frame's
// end in that count, taken when the verdict was applied), with rx_age_valid on the decoded and
// the seed-zero ends only (status 0 and 1). rx_age means nothing without rx_age_valid. Golden
// model: radio_phy::rx_data::rx_end_age.

`default_nettype none

module rx_data
    import rx_front_rom_pkg::*;
    import rx_channel_pkg::*;
    import rx_symbol_pkg::*;
    import rx_track_pkg::*;
    import fft64_rom_pkg::*;
(
    input  wire                              clk,
    input  wire                              rst_n,       // synchronous, active low
    input  wire        [15:0]                ratio,       // fs/fc (rx_track), the MAC's register
    // the hand-off's stream
    input  wire                              in_valid,
    output logic                             in_ready,
    input  wire                              in_end,
    input  wire        [1:0]                 in_kind,
    input  wire                              in_first,
    input  wire signed [Y_BITS-1:0]          in_re,
    input  wire signed [Y_BITS-1:0]          in_im,
    input  wire signed [NCO_PHASE_BITS-1:0]  in_cfo,
    input  wire        [7:0]                 in_tag,
    // the age's count and the frame's end in it, from rx_handoff
    input  wire        [15:0]                adc_count,
    input  wire        [15:0]                end_stamp,
    // the verdict, to rx_handoff
    output logic                             sig_valid,
    output logic       [7:0]                 sig_tag,
    output logic                             sig_fail,
    output logic       [10:0]                sig_symbols,
    output logic                             sig_patient,
    // the MAC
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

    // ADR 0013 decision 3: one chain on one transceiver is rx_data_n's path to the bit and to
    // the cycle.
    rx_data_n #(.NCH(1), .NTX(1)) u_n (
        .clk, .rst_n, .ratio,
        .in_valid, .in_ready, .in_end, .in_kind, .in_first, .in_re, .in_im, .xcvr(3'd0),
        .in_cfo, .in_tag, .adc_count, .end_stamp,
        .sig_valid, .sig_tag, .sig_fail, .sig_symbols, .sig_patient,
        .rx_start, .rx_rate, .rx_length,
        .oct_valid, .oct_data, .oct_first, .oct_last, .oct_seed, .oct_service,
        .rx_end, .rx_end_status, .rx_end_info, .rx_age_valid, .rx_age
    );
endmodule

`default_nettype wire
