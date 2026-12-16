// The timing tracker (ADR 0010, decisions 1 and 6.2; R0-09's data path): per packet the prior
// rate from the front's CFO word, SIGNAL's slope θ and its window move; per symbol the two pilot
// pairs' angles, the measurement, the least-squares fit's sums, its division, the drift, θ and
// the window's move.
// Golden model: radio_phy::rx_ofdm_fixed::FixedTracking::{from_cfo_word, unknown, step,
// move_window}. Gate G3: make -C hw rx_track. Since R0-17 a wrapper: rx_track_n with NTX = 1
// (one pilot set a symbol), the same block to the bit and to the cycle; this header its
// function, protocol and latencies. Architecture and widths: docs/gates/rx_track.md
// (G0), tests/g0_rx_track.rs.
//
// One shared multiplier (the founder's choice, 2026-11-24): MA × MB bits signed, operands
// registered on the edge that issues; the four products of the halves of MA and MB (12 × 22
// bits) on the next edge, their sum on the one after (pipelined, the founder's choice of 2026-11-25: the single-cycle product
// was the data path's worst path through the open flow, docs/gates/silicon_probe.md). A
// sequencer issues at most one product a clock and reads it three edges later. Every product
// of the block goes through it.
//
// Packet: start with the CFO word and the fs/fc register (ratio; 0: none written, the prior
// of an unknown offset). rate0 = word·ratio rounded half to even by RATIO_SHIFT (it always fits
// RATE0_BITS); SIGNAL's θ = rate0·7 rounded by R (δ is 0), out on theta_valid with its move.
// The channel block's quotients are taken from its q_valid as they pass (job 1 the outer
// coefficient, 2 the inner, 3 the variance; the others are ignored).
//
// Symbol: pilots on pil_valid into one register, free once the step has made its pair products
// (8 edges after it starts). One set suffices: SIGNAL's register is free at most 16 edges after
// its pilots (the start's 7 edges, then the step's 9) and the symbol block's pilots are at least
// 48 clocks apart; every later symbol's come only after the last θ, as its window is placed by
// that θ. A
// step: the pair products p3·conj(p0) and p2·conj(p1) (eight products), each pair's CORDIC
// request held until taken (cr_valid/cr_take, the outer one first); the predicted drift, the
// back-correction δ·τ and τ²; then, once the three quotients are in, λ = weight·variance
// rounded by V, the sums (a packet whose variance is 0 or above 3·2^V measures nothing), the
// determinant; then with each angle its coefficient's product, the measurement e, z, Στz, the
// numerator. A data symbol whose packet measures asks the divider for |num|·2^R / det
// (dv_req held until dv_gnt, FIT_QBITS quotient bits, below 2^FIT_QBITS on every frame: G0);
// then the drift with the new δ, θ = drift + the window's moves, out with the move. SIGNAL's
// step only fills the sums (its quotient is 0); a data symbol of a packet that measures
// nothing gives θ from the predicted drift.
//
// Latencies, in edges after the edge that takes (or brings) the trigger; the bench checks every
// one. θ0: 7 after start (4 without a ratio). A step starts on edge T = max(its pilots' edge,
// the last step's end) + 1; its outer request is up on T + 7 (the inner on T + 11). λ is asked on
// C = max(T + 15, the last quotient's edge + 1) and the determinant follows; the angles' products
// go on G0 = max(C + 9, the outer angle's edge + 1) and G1 = max(G0 + 1, the inner's + 1). Then
// without a division: SIGNAL's step ends on G1 + 3 (its packet measures nothing) or G1 + 13; a
// data symbol of a packet that measures nothing has θ on G1 + 4. A data symbol that measures:
// dv_req on G1 + 13, held until dv_gnt; θ on the 6th edge after the one that brings dv_done
// (div_serial: FIT_QBITS + 1 edges after its grant). The end of a data step is its θ's edge.
//
// Outputs: theta_valid for one cycle with theta (P + 1 bits) and move_early (the window a
// sample earlier: θ > 2^(P−7)) or move_late (later: θ < −2^(P−7)). drop (and rst_n): idle,
// nothing out; the CORDIC and the divider take the same drop. A start is legal only while the
// block is idle with no pilots held (the top level drops at every packet's end), never with a
// drop, a quotient or pilots in its cycle (the quotients come after the channel, long after).

`default_nettype none

module rx_track
    import rx_front_rom_pkg::*;
    import rx_channel_pkg::*;
    import rx_symbol_pkg::*;
    import rx_track_pkg::*;
#(
    parameter int Q_W = 28
) (
    input  wire                              clk,
    input  wire                              rst_n,
    input  wire                              drop,
    // the packet's start
    input  wire                              start,
    input  wire signed [NCO_PHASE_BITS-1:0]  cfo_word,
    input  wire        [15:0]                ratio,
    // the channel block's quotients, as they pass
    input  wire                              q_valid,
    input  wire        [2:0]                 q_job,
    input  wire        [Q_W-1:0]             q_value,
    // the symbol block's pilots
    input  wire                              pil_valid,
    input  wire signed [PILOT_BITS-1:0]      pil_re [4],
    input  wire signed [PILOT_BITS-1:0]      pil_im [4],
    // θ and the window's move
    output logic                             theta_valid,
    output logic signed [NCO_PHASE_BITS:0]   theta,
    output logic                             move_early,
    output logic                             move_late,
    // δ after the last step (FIT_QBITS + 1 bits): status, and the bench's check of the fit
    output logic signed [FIT_QBITS:0]        fit_delta,
    // the shared CORDIC
    output logic                             cr_valid,
    output logic signed [CORDIC_IN_BITS-1:0] cr_re,
    output logic signed [CORDIC_IN_BITS-1:0] cr_im,
    input  wire                              cr_take,
    input  wire                              ca_valid,
    input  wire signed [ANGLE_BITS-1:0]      ca_angle,
    // the shared divider
    output logic                             dv_req,
    output logic       [FIT_NUM_BITS-1:0]          dv_num,
    output logic       [FIT_DEN_BITS-1:0]          dv_den,
    input  wire                              dv_gnt,
    input  wire                              dv_done,
    input  wire        [Q_W-1:0]             dv_quot
);
    // One set: the symbol block over one chain does not wait on the tracker (rx_symbol ties
    // its pil_ready to 1; 48 clocks between symbols' pilots are enough at T = 1).
    logic ready_unused;
    logic unused;
    assign unused = ready_unused;

    rx_track_n #(.Q_W(Q_W), .NTX(1)) u_n (
        .clk, .rst_n, .drop,
        .start, .cfo_word, .ratio,
        .q_valid, .q_job, .q_value,
        .pil_valid, .pil_t(3'd0), .ntx_m1(3'd0), .pil_ready(ready_unused), .pil_re, .pil_im,
        .theta_valid, .theta, .move_early, .move_late, .fit_delta,
        .cr_valid, .cr_re, .cr_im, .cr_take, .ca_valid, .ca_angle,
        .dv_req, .dv_num, .dv_den, .dv_gnt, .dv_done, .dv_quot
    );
endmodule

`default_nettype wire
