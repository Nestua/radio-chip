// The data path over NCH chains on NTX transceivers (R0-17 gate 4, ADR 0013): one FFT a chain,
// rx_channel_n, rx_symbol_n, rx_track_n; the reader, the CORDIC and divider, the back half and the
// MAC's events as one chain's. A beat carries every chain's sample (in_re[c], in_im[c]); chain c
// is on transceiver xcvr[c] (held through a packet; T = max + 1). With NCH = NTX = 1 this is
// rx_data, to the bit and to the cycle (ADR 0013 decision 3; rx_data is its wrapper). Golden
// models: radio_phy::rx_data_fixed::RxDataFixed::new_link, radio_phy::rx_data::RxDataSchedule::
// new_link. Gate G3: make -C hw rx_data_n (NCH 2, 4, 8). G0: docs/gates/rx_data.md 2026-12-15.
//
// What follows is rx_data's own header (R0-09, ADR 0010 decisions 1, 2, 5 and 6.2): the
// reader of the hand-off's stream, the FFT, the channel and quotients, the symbol block, the
// tracker with the shared CORDIC and divider, the deinterleaver, the Viterbi decoder, SIGNAL's
// verdict and the octets, and the MAC's events. G0: docs/gates/rx_data.md. Golden models:
// radio_phy::rx_data_fixed::RxDataFixed for what comes out, radio_phy::rx_data::RxDataSchedule
// for the cycle of every beat taken and every event. Gate G3: make -C hw rx_data, at these pins
// a cycle at a time.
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
// windows complete have been decoded (their last trellis step + 10 cycles), and never before the
// verdict when SIGNAL's window was complete. The drop to every block is the end itself.
//
// The age (the founder, 2026-11-25; docs/gates/rx_data.md): rx_age is age, a register
// of rx_handoff: the samples written before this cycle less the frame's end in that count,
// taken on the verdict's edge, modulo 2^16, with rx_age_valid on the decoded and
// the seed-zero ends only (status 0 and 1). rx_age means nothing without rx_age_valid. Golden
// model: radio_phy::rx_data::rx_end_age.

`default_nettype none

module rx_data_n
    import rx_front_rom_pkg::*;
    import rx_channel_pkg::*;
    import rx_symbol_pkg::*;
    import rx_track_pkg::*;
    import fft64_rom_pkg::*;
#(
    parameter int NCH = 1,                                // chains, 1 to 8
    parameter int NTX = 1                                 // transceivers, 1 to min(NCH, 6)
)
(
    input  wire                              clk,
    input  wire                              rst_n,       // synchronous, active low, two cycles at least
    input  wire        [15:0]                ratio,       // fs/fc (rx_track), the MAC's register
    // the hand-off's stream
    input  wire                              in_valid,
    output logic                             in_ready,
    input  wire                              in_end,
    input  wire        [1:0]                 in_kind,
    input  wire                              in_first,
    input  wire signed [NCH-1:0][Y_BITS-1:0] in_re,       // chain c's sample
    input  wire signed [NCH-1:0][Y_BITS-1:0] in_im,
    input  wire        [NCH-1:0][2:0]        xcvr,        // chain c's transceiver, held
    input  wire signed [NCO_PHASE_BITS-1:0]  in_cfo,
    input  wire        [7:0]                 in_tag,
    // the age, a register of rx_handoff
    input  wire        [15:0]                age,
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
    localparam int N_W   = 18;   // beats of a packet: 144 + 80·1366 + 64 < 2^17
    localparam int K_W   = 11;   // windows, symbols (≤ 1366)
    localparam int ST_W  = 16;   // trellis steps (≤ 16 + 8·4095 + 6)

    // ------------------------------------------------------------------ the blocks' wires
    logic drop;

    logic                         fft_in_valid, fft_in_next;
    logic [NCH-1:0]               fft_in_ready, fft_ov;
    logic [NCH-1:0][5:0]          fft_ob;
    logic signed [NCH-1:0][Y_BITS-1:0]     fft_in_re, fft_in_im;
    logic                         fft_out_valid;
    logic [5:0]                   fft_out_bin;
    logic signed [NCH-1:0][FFT_W_BITS-1:0] fft_out_re, fft_out_im;

    logic                         chan_valid;
    logic [4:0]                   chan_shift, chan_n;
    logic [GSUM_BITS-1:0]         chan_gsum;
    logic                         q_valid;
    logic [2:0]                   q_job;
    logic [27:0]                  q_value;
    logic                         ch_div_start, ch_div_done;
    logic [47:0]                  ch_div_num;
    logic [23:0]                  ch_div_den;
    logic [4:0]                   ch_div_qbits;
    logic [27:0]                  quot;
    logic                         hs_re, g_re;
    logic [5:0]                   hs_raddr, g_raddr;
    logic signed [NCH-1:0][HS_BITS-1:0] hs_rdata_re, hs_rdata_im;
    logic [NTX-1:0][3:0][U_BITS-2:0] pilot_g;
    logic [U_BITS-2:0]            g_rdata;

    logic                              bins_ok;
    logic                              pil_valid, pil_ready;
    logic [2:0]                        pil_t, phi_tx, ntx_m1;
    logic signed [PILOT_BITS-1:0]      pil_re [4];
    logic signed [PILOT_BITS-1:0]      pil_im [4];
    logic                              theta_valid, move_early, move_late;
    logic signed [NCO_PHASE_BITS:0]    theta;
    logic signed [FIT_QBITS:0]         fit_delta;
    logic                              sy_cr_valid, sy_cr_take, sy_ca_valid;
    logic signed [CORDIC_IN_BITS-1:0]  sy_cr_re, sy_cr_im;
    logic                              phi_valid;
    logic signed [NCO_PHASE_BITS-1:0]  phi;
    logic                              soft_valid, soft_last;
    logic [5:0]                        soft_j;
    logic [1:0]                        soft_mod;
    logic signed [SOFT_BITS-1:0]       soft_v [6];

    logic                              tr_cr_valid, tr_cr_take, tr_ca_valid;
    logic signed [CORDIC_IN_BITS-1:0]  tr_cr_re, tr_cr_im, c_re, c_im;
    logic                              c_valid, c_busy, c_out;
    logic signed [ANGLE_BITS-1:0]      angle;
    logic                              tr_dv_req, tr_dv_gnt, tr_dv_done;
    logic [FIT_NUM_BITS-1:0]           tr_dv_num, d_num;
    logic [FIT_DEN_BITS-1:0]           tr_dv_den, d_den;
    logic [4:0]                        d_qbits;
    logic                              d_start, d_busy, d_done;

    logic                              slot_ok, v_valid, v_first, v_last;
    logic signed [SOFT_BITS-1:0]       v_a, v_b;
    logic                              dec_valid, dec_bit, dec_last;

    logic                              s_valid, s_fail, s_patient;
    logic [1:0]                        s_why, s_code, s_mod;
    logic [5:0]                        s_agree, s_disagree;
    logic [2:0]                        s_rate;
    logic [11:0]                       s_length;
    logic [10:0]                       s_symbols;
    logic [15:0]                       s_steps;

    logic                              o_end_valid, o_end_seed;

    // ------------------------------------------------------------------ packet state
    logic            open_q;        // a first beat taken, no mark yet
    logic            mark_q;        // a mark taken, the packet's end not yet out
    logic [1:0]      kind_q;        // the mark's kind
    logic            ended_q;       // the packet's end has been out
    logic [7:0]      tag_q;
    logic signed [NCO_PHASE_BITS-1:0] cfo_q;
    logic            start_q;       // rx_track's start and SIGNAL's block, from the first beat
    logic [N_W-1:0]  n_q;           // beats of the packet taken
    logic [K_W:0]    idx_q;         // the window being filled: 0 T1, 1 T2, 2 SIGNAL, 2 + k data k
    logic [N_W-1:0]  base_q;        // its nominal first beat (σ not added)
    logic [N_W-1:0]  free_q;        // data windows: beats below are taken freely
    logic signed [11:0] sigma_q;    // the tracker's moves: at most 1 + 1366 (θ0 and a data symbol's)
    logic [K_W:0]    thetas_q;      // θs seen (θ0 the first)
    logic [6:0]      fft_cnt_q;     // the FFT's flush: 0 when a flushed window may start
    logic            drain_q;       // the tail is taken and dropped
    logic            vseen_q, vok_q;
    logic [K_W-1:0]  symbols_q;     // the frame's data symbols
    logic [7:0]      ndbps_q;
    logic [K_W-1:0]  wd_q;          // data windows complete
    logic [ST_W-1:0] exp_q;         // trellis steps of the data windows complete (real ones)
    logic [ST_W-1:0] got_q;         // data trellis steps seen
    logic            sigblk_q;      // SIGNAL's 24 steps are past
    logic [3:0]      since_q;       // edges since the last data step, saturating
    logic            mend_q;        // the end by a mark, registered
    logic            ready_q;
    logic            fft_v_q, fft_next_q;
    logic signed [NCH-1:0][Y_BITS-1:0] fft_re_q, fft_im_q;
    logic [K_W:0]    ow_q;          // FFT output windows (0 T1, 1 T2, then symbols)
    logic [5:0]      ob_q;          // bins of the current output window

    // ------------------------------------------------------------------ the clock
    // Everything here runs on gclk, which stands still between packets: with no beat offered, no
    // packet open or waiting for its end, for QUIET cycles (longer than what a dropped packet leaves
    // in the pipelines, the decoder's flush of 106 cycles; a margin, no output is known to need it). An enable a register does not do: it leaves
    // the buffers before the synthesis's own gates running (ADR 0004, item 2). A beat starts the clock in
    // its own cycle, so no cycle of the stream or of an event changes. A reset starts it through
    // awake_q, set at the reset's first edge, so rst_n lasts two cycles at least (checked below): taken
    // straight into the gate, the net that resets the whole receiver had to reach it within a cycle.
    localparam int QUIET = 255;
    logic [7:0] quiet_q;            // on clk: cycles left before the clock stops
    logic       awake_q;            // quiet_q != 0
    logic       gclk;
    wire        busy = in_valid || open_q && !ended_q || mark_q;
    always_ff @(posedge clk) begin
        if (!rst_n || busy) begin
            quiet_q <= 8'(QUIET);
            awake_q <= 1'b1;
        end else if (awake_q) begin
            quiet_q <= quiet_q - 8'd1;
            awake_q <= quiet_q != 8'd1;
        end
    end
    clock_gate u_clk (.clk, .en(in_valid || awake_q), .gclk);

    // ------------------------------------------------------------------ the take
    wire take   = in_valid && ready_q;
    wire t_mark = take && in_end;
    wire t_samp = take && !in_end;
    wire t_new  = t_samp && in_first;

    function automatic logic [7:0] ndbps_of(input logic [2:0] r);
        case (r)
            3'd0: return 8'd24;
            3'd1: return 8'd36;
            3'd2: return 8'd48;
            3'd3: return 8'd72;
            3'd4: return 8'd96;
            3'd5: return 8'd144;
            3'd6: return 8'd192;
            default: return 8'd216;
        endcase
    endfunction

    // ------------------------------------------------------------------ the ends
    wire sig_ok    = s_valid && !s_fail;
    // idx_q > 2, SIGNAL's window complete, and idx_q = 3, no data window behind it, registers
    // of their own: the comparisons stood at the head of rx_end, which goes on to every block as
    // `drop` in the same cycle, and that path failed in the receiver whole
    // (silicon_probe.md, 2026-12-31).
    logic sig_done, sig_last;
    // A mark taken before this cycle, SIGNAL complete, no data window: the end with rx_start.
    wire end_at_v  = sig_ok && mark_q && !ended_q && sig_last;
    assign rx_end  = s_valid && s_fail || o_end_valid || mend_q || end_at_v;
    assign drop    = rx_end;
    always_comb begin
        rx_end_status = 3'd0;
        rx_end_info   = 2'd0;
        if (s_valid && s_fail) begin
            rx_end_status = 3'd2;
            rx_end_info   = s_why;
        end else if (o_end_valid) begin
            rx_end_status = o_end_seed ? 3'd1 : 3'd0;
        end else if (mend_q || end_at_v) begin
            rx_end_status = kind_q[1] ? 3'd4 : 3'd3;
            rx_end_info   = kind_q[1] ? kind_q : 2'd0;
        end
    end
    assign rx_age_valid = rx_end && rx_end_status <= 3'd1;
    assign rx_age       = age;

    // ------------------------------------------------------------------ next state
    logic            open_d, mark_d, ended_d, drain_d, vseen_d, vok_d, sigblk_d, mend_d, ready_d;
    logic [1:0]      kind_d;
    logic [N_W-1:0]  n_d, base_d, free_d;
    logic [K_W:0]    idx_d, thetas_d;
    logic signed [11:0] sigma_d;
    logic [6:0]      fft_cnt_d;
    logic [K_W-1:0]  symbols_d, wd_d;
    logic [7:0]      ndbps_d;
    logic [ST_W-1:0] exp_d, got_d;
    logic [3:0]      since_d;
    logic            win_last, fft_v_d, fft_next_d, dstep;
    logic [N_W-1:0]  start_cur, base_w, free_w;
    logic [K_W:0]    idx_w;
    logic [K_W-1:0]  wd_w;
    logic [6:0]      fft_cnt_s, fft_cnt_w;
    logic            drain_0, drain_1, ready_0, ready_1;
    logic [ST_W-1:0] exp_v, exp_w;

    // The ready from the state after the edge: the window, its base, its free beats, the FFT's
    // flush and the tail as given, the rest as it is. It reads the next state of the block below,
    // so it is called there after the last assignment to any of it.
    function automatic logic ready_of(input logic [K_W:0] idx, input logic [N_W-1:0] base,
                                      input logic [N_W-1:0] free, input logic [6:0] fft_cnt,
                                      input logic drain);
        logic [N_W-1:0] start;
        start = base + N_W'(signed'(sigma_d));         // read only for data windows
        if (mark_d)
            return ended_d;
        else if (!open_d || drain)
            return 1'b1;
        else if (idx < (K_W+1)'(3))
            return 1'b1;
        else if (n_d < free)
            return 1'b1;
        else if (thetas_d < idx - (K_W+1)'(2) || (idx >= (K_W+1)'(4) && !vseen_d))
            return 1'b0;
        else
            return n_d != start || (fft_cnt == '0 && bins_ok);
    endfunction

    // The end by a mark's condition on the decoded steps, for a count of steps expected. It
    // reads the block below's got_d and since_d, so it is called there after them.
    function automatic logic mend_of(input logic [ST_W-1:0] exp);
        if (exp == '0)
            return !(s_valid && mark_q);
        else
            return got_d == exp && since_d >= 4'd8;
    endfunction

    always_comb begin
        open_d    = open_q;
        mark_d    = mark_q;
        kind_d    = kind_q;
        ended_d   = ended_q || rx_end;
        drain_d   = drain_q;
        vseen_d   = vseen_q;
        vok_d     = vok_q;
        symbols_d = symbols_q;
        ndbps_d   = ndbps_q;
        n_d       = n_q;
        idx_d     = idx_q;
        base_d    = base_q;
        free_d    = free_q;
        sigma_d   = sigma_q;
        thetas_d  = thetas_q;
        wd_d      = wd_q;
        exp_d     = exp_q;
        got_d     = got_q;
        sigblk_d  = sigblk_q;
        fft_cnt_s = fft_cnt_q == '0 ? '0 : fft_cnt_q - 7'd1;
        fft_cnt_d = fft_cnt_s;
        fft_v_d   = 1'b0;
        fft_next_d = 1'b0;
        win_last  = 1'b0;

        // The tracker's θ and its move.
        if (open_q && theta_valid) begin
            thetas_d = thetas_q + 1'b1;
            if (move_early) sigma_d = sigma_q - 12'sd1;
            else if (move_late) sigma_d = sigma_q + 12'sd1;
        end

        // The window being filled starts at its base, + σ for the data symbols: SIGNAL's θ0
        // moves the windows from data symbol 1 on (SIGNAL's own is at 144).
        start_cur = idx_q < (K_W+1)'(3) ? base_q : base_q + N_W'(signed'(sigma_q));

        // A sample of the open packet.
        if (t_samp && open_q && !in_first) begin
            n_d = n_q + 1'b1;
            if (!drain_q && n_q >= start_cur && n_q < start_cur + N_W'(64)) begin
                fft_v_d = 1'b1;
                if (n_q == start_cur + N_W'(63)) begin
                    win_last   = 1'b1;
                    fft_next_d = idx_q < (K_W+1)'(2);
                end
            end
        end

        // The verdict (also after a mark: the end by the mark waits for it).
        if ((open_q || mark_q) && s_valid) begin
            vseen_d   = 1'b1;
            vok_d     = !s_fail;
            symbols_d = s_symbols;
            ndbps_d   = ndbps_of(s_rate);
            // An end by a mark needs fewer complete windows than symbols: each is full.
            if (!s_fail && wd_q != '0) exp_d = ST_W'(ndbps_of(s_rate));
        end

        // The steps expected: after the verdict, and after a data window complete as well
        // (after the verdict's own update: a window may complete in its cycle).
        exp_v = exp_d;
        exp_w = idx_q >= (K_W+1)'(3) && vseen_d && vok_d ? exp_v + ST_W'(ndbps_d) : exp_v;

        // The state after a window complete, formed whether or not one is (win_last comes at
        // the end of a sum and a comparison, and the ready below is formed for both cases
        // beside it).
        idx_w     = idx_q + 1'b1;
        fft_cnt_w = idx_q >= (K_W+1)'(2) ? 7'd64 : fft_cnt_s;
        base_w    = idx_q >= (K_W+1)'(2) ? base_q + N_W'(80)
                  : idx_q == '0 ? N_W'(64) : N_W'(144);
        // The next data window's free beats: its nominal place with σ before the last θ's
        // move, less one (data symbol 1: θ0's move not counted; later, σ as it is now: θ of
        // the window just complete is still to come).
        free_w    = idx_q == (K_W+1)'(2) ? N_W'(144 + 80 - 1)
                  : base_q + N_W'(80) + N_W'(signed'(sigma_q)) - N_W'(1);
        wd_w      = idx_q >= (K_W+1)'(3) ? wd_q + 1'b1 : wd_q;

        // A window complete.
        if (win_last) begin
            idx_d     = idx_w;
            fft_cnt_d = fft_cnt_w;
            base_d    = base_w;
            free_d    = free_w;
            exp_d     = exp_w;
            if (idx_q >= (K_W+1)'(3)) wd_d = wd_w;
        end

        // The trellis steps of the data block.
        dstep = v_valid && sigblk_q;
        if (dstep) got_d = got_q + 1'b1;
        if (v_valid && v_last && !sigblk_q) sigblk_d = 1'b1;
        since_d = dstep ? 4'd0 : (since_q == 4'd15 ? 4'd15 : since_q + 4'd1);

        // The tail: the frame's last window, or a failed SIGNAL (0 symbols), once the verdict
        // is seen. For a window complete and for none, and the one that holds.
        drain_0 = drain_q || (open_q && vseen_d && wd_q >= symbols_d);
        drain_1 = drain_q || (open_q && vseen_d && wd_w >= symbols_d);
        drain_d = win_last ? drain_1 : drain_0;

        // A mark.
        if (t_mark) begin
            open_d = 1'b0;
            if (open_q) begin
                mark_d = 1'b1;
                kind_d = in_kind;
            end
        end

        // A first beat: a new packet.
        if (t_new) begin
            open_d    = 1'b1;
            mark_d    = 1'b0;
            ended_d   = 1'b0;
            drain_d   = 1'b0;
            vseen_d   = 1'b0;
            vok_d     = 1'b0;
            n_d       = N_W'(1);
            idx_d     = '0;
            base_d    = '0;
            free_d    = '0;
            sigma_d   = '0;
            thetas_d  = '0;
            wd_d      = '0;
            exp_d     = '0;
            got_d     = '0;
            sigblk_d  = 1'b0;
            fft_cnt_d = '0;
            fft_v_d   = 1'b1;        // T1's first sample
        end

        // The end by a mark, registered: before SIGNAL's window is complete, at once; after it,
        // with the verdict seen (not in its own cycle when the mark came earlier: end_at_v),
        // when the frame is not over and the complete windows' steps are decoded.
        // From the steps expected after the verdict, not after a window complete: a window
        // completes on a sample taken from an open packet, and a mark is either this cycle's
        // beat (then no sample is taken) or registered (then no packet is open: a mark
        // closes it and a first beat clears the mark), so there is no window complete in a
        // cycle with mark_d. With the steps after win_last here, a sum and a comparison
        // followed win_last's own: the receiver's least path between flip-flops in three
        // runs of four (silicon_probe.md, 2026-12-03). In a first beat's cycle the mark is
        // cleared and there is no such end, whatever the steps expected.
        mend_d = 1'b0;
        if (mark_d && !ended_d && !rx_end) begin
            if (!sig_done)
                mend_d = 1'b1;
            else if (vseen_d && vok_d && wd_q < symbols_d)
                mend_d = mend_of(exp_v);
        end

        // The registered ready: for no window complete in this cycle and for one (never a first
        // beat's cycle), and the one that holds. A first beat's window is T1, where the ready
        // is 1 whatever the rest of the old state. With one ready from the state after
        // win_last, a sum and a comparison followed win_last's own: the receiver's least path
        // in two runs (silicon_probe.md, 2026-12-02).
        ready_0 = ready_of(t_new ? '0 : idx_q, base_q, free_q,
                           fft_cnt_s, drain_0);
        ready_1 = ready_of(idx_w, base_w, free_w, fft_cnt_w, drain_1);
        ready_d = win_last ? ready_1 : ready_0;
    end

    always_ff @(posedge gclk) begin
        if (!rst_n) begin
            open_q   <= 1'b0;
            mark_q   <= 1'b0;
            ended_q  <= 1'b1;
            ready_q  <= 1'b1;   // idle: no packet, a beat is taken at once
            mend_q   <= 1'b0;
            start_q  <= 1'b0;
            fft_v_q  <= 1'b0;
            fft_next_q <= 1'b0;
            drain_q  <= 1'b0;
            vseen_q  <= 1'b0;
            vok_q    <= 1'b0;
            ow_q     <= '0;
            ob_q     <= '0;
        end else begin
            open_q    <= open_d;
            mark_q    <= mark_d && !(ended_d || mend_d);
            kind_q    <= kind_d;
            ended_q   <= ended_d || mend_d;
            drain_q   <= drain_d;
            vseen_q   <= vseen_d;
            vok_q     <= vok_d;
            idx_q     <= idx_d;
            if (t_new) begin
                sig_done <= 1'b0;
                sig_last <= 1'b0;
            end else if (win_last) begin
                sig_done <= idx_q >= (K_W+1)'(2);
                sig_last <= idx_q == (K_W+1)'(2);
            end
            base_q    <= base_d;
            free_q    <= free_d;
            wd_q      <= wd_d;
            sigblk_q  <= sigblk_d;
            since_q   <= since_d;
            fft_cnt_q <= fft_cnt_d;
            mend_q    <= mend_d;
            ready_q   <= ready_d;
            start_q   <= t_new;
            if (t_new) begin
                tag_q <= in_tag;
                cfo_q <= in_cfo;
            end
            fft_v_q    <= fft_v_d && !drop;
            fft_next_q <= fft_next_d;
            if (drop) begin
                ow_q <= '0;
                ob_q <= '0;
            end else if (fft_out_valid) begin
                ob_q <= ob_q + 6'd1;
                if (ob_q == 6'd63) ow_q <= ow_q + 1'b1;
            end
        end
    end

    // The packet's wide registers, each under an enable of its own and outside the block above:
    // under its reset the synthesis finds no enable but the reset, and their clock runs all the
    // packet (ADR 0004; docs/gates/rx_data.md, 2026-12-29). An enable covers every cycle in which
    // the next state differs, and is formed from the beat and the strobes alone, not from
    // win_last, which comes late (a window completes only on a sample taken). The samples are
    // read under fft_v_q only.
    always_ff @(posedge gclk) begin
        if (t_samp) begin
            n_q      <= n_d;
            fft_re_q <= in_re;
            fft_im_q <= in_im;
        end
        if (s_valid) begin
            symbols_q <= symbols_d;
            ndbps_q   <= ndbps_d;
        end
        if (theta_valid || t_new) begin
            sigma_q  <= sigma_d;
            thetas_q <= thetas_d;
        end
        if (s_valid || t_samp) exp_q <= exp_d;
        if (v_valid || t_new)  got_q <= got_d;
    end

    assign in_ready = ready_q;

    // ------------------------------------------------------------------ the blocks
    assign fft_in_valid = fft_v_q;
    assign fft_in_next  = fft_next_q;
    assign fft_in_re    = fft_re_q;
    assign fft_in_im    = fft_im_q;

    // One FFT a chain, all in step (the same valid and next): chain 0's valid and bin index
    // stand for all.
    for (genvar c = 0; c < NCH; c++) begin : g_fft
        fft64 u_fft (
            .clk(gclk), .rst_n, .drop,
            .in_valid(fft_in_valid), .in_next(fft_in_next),
            .in_re(fft_in_re[c]), .in_im(fft_in_im[c]), .in_ready(fft_in_ready[c]),
            .out_valid(fft_ov[c]), .out_bin(fft_ob[c]),
            .out_re(fft_out_re[c]), .out_im(fft_out_im[c])
        );
    end
    assign fft_out_valid = fft_ov[0];
    assign fft_out_bin   = fft_ob[0];

    // T − 1: the largest transceiver index (the map is held through a packet).
    always_comb begin
        ntx_m1 = '0;
        for (int c = 0; c < NCH; c++) begin
            if (xcvr[c] > ntx_m1) ntx_m1 = xcvr[c];
        end
    end

    wire to_chan = fft_out_valid && ow_q < (K_W+1)'(2);
    wire to_sym  = fft_out_valid && ow_q >= (K_W+1)'(2);

    rx_channel_n #(.NCH(NCH), .NTX(NTX)) u_chan (
        .clk(gclk), .rst_n, .drop,
        .bin_valid(to_chan), .bin_t2(ow_q == (K_W+1)'(1)), .bin_idx(fft_out_bin),
        .bin_re(fft_out_re), .bin_im(fft_out_im), .xcvr, .pilot_g,
        .chan_valid, .shift(chan_shift), .gsum(chan_gsum), .gsum_n(chan_n),
        .q_valid, .q_job, .q_value,
        .scale_req(sig_ok && s_mod != 2'd0), .scale_mod(s_mod),
        .div_start(ch_div_start), .div_num(ch_div_num), .div_den(ch_div_den),
        .div_qbits(ch_div_qbits), .div_done(ch_div_done), .div_quot(quot),
        .hs_re, .hs_raddr, .hs_rdata_re, .hs_rdata_im,
        .g_re, .g_raddr, .g_rdata
    );

    wire scale_valid = q_valid && (q_job == 3'd0 || q_job[2]);

    rx_symbol_n #(.NCH(NCH), .NTX(NTX)) u_sym (
        .clk(gclk), .rst_n, .drop,
        .bin_valid(to_sym), .bin_idx(fft_out_bin), .bin_re(fft_out_re), .bin_im(fft_out_im),
        .bins_ok, .xcvr,
        .chan_valid, .chan_shift, .chan_n,
        .hs_re, .hs_raddr, .hs_rdata_re, .hs_rdata_im,
        .g_re, .g_raddr, .g_rdata,
        .scale_valid, .scale_mod(q_job[2] ? q_job[1:0] : 2'd0), .scale_q(q_value[SQ_BITS-1:0]),
        .mod_valid(sig_ok), .data_mod(s_mod),
        .pil_valid, .pil_t, .pil_ready, .pil_re, .pil_im, .theta_valid, .theta,
        .cr_valid(sy_cr_valid), .cr_re(sy_cr_re), .cr_im(sy_cr_im), .cr_take(sy_cr_take),
        .ca_valid(sy_ca_valid), .ca_angle(angle),
        .phi_valid, .phi_tx, .phi, .soft_valid, .soft_j, .soft_mod, .soft_last, .soft_v
    );

    rx_track_n #(.NTX(NTX)) u_track (
        .clk(gclk), .rst_n, .drop, .start(start_q), .cfo_word(cfo_q), .ratio,
        .q_valid, .q_job, .q_value, .pil_valid, .pil_t, .ntx_m1, .pil_ready, .pil_re, .pil_im,
        .theta_valid, .theta, .move_early, .move_late, .fit_delta,
        .cr_valid(tr_cr_valid), .cr_re(tr_cr_re), .cr_im(tr_cr_im), .cr_take(tr_cr_take),
        .ca_valid(tr_ca_valid), .ca_angle(angle),
        .dv_req(tr_dv_req), .dv_num(tr_dv_num), .dv_den(tr_dv_den), .dv_gnt(tr_dv_gnt),
        .dv_done(tr_dv_done), .dv_quot(quot)
    );

    cordic_share u_cshare (
        .clk(gclk), .rst_n, .drop,
        .a_valid(sy_cr_valid), .a_re(sy_cr_re), .a_im(sy_cr_im), .a_take(sy_cr_take),
        .out_a(sy_ca_valid),
        .b_valid(tr_cr_valid), .b_re(tr_cr_re), .b_im(tr_cr_im), .b_take(tr_cr_take),
        .out_b(tr_ca_valid),
        .c_valid, .c_re, .c_im, .c_busy, .c_out_valid(c_out)
    );

    // Its requesters are across the chip (rx_symbol_n is a hardened block): the operands go into a
    // register first (silicon_probe.md, 2026-12-24).
    cordic_iter #(.IN_REG(1'b1)) u_cordic (
        .clk(gclk), .rst_n, .drop,
        .in_valid(c_valid), .in_re(c_re), .in_im(c_im),
        .busy(c_busy), .out_valid(c_out), .out_angle(angle)
    );

    div_share #(
        .A_NUM_W(48), .A_DEN_W(24), .B_NUM_W(FIT_NUM_BITS), .B_DEN_W(FIT_DEN_BITS),
        .NUM_W(FIT_NUM_BITS), .DEN_W(FIT_DEN_BITS), .QB_W(5)
    ) u_dshare (
        .clk(gclk), .rst_n, .drop,
        .a_start(ch_div_start), .a_num(ch_div_num), .a_den(ch_div_den), .a_qbits(ch_div_qbits),
        .a_done(ch_div_done),
        .b_req(tr_dv_req), .b_num(tr_dv_num), .b_den(tr_dv_den), .b_qbits(5'(FIT_QBITS)),
        .b_gnt(tr_dv_gnt), .b_done(tr_dv_done),
        .d_start, .d_num, .d_den, .d_qbits, .d_busy, .d_done
    );

    div_serial #(.NUM_W(FIT_NUM_BITS), .DEN_W(FIT_DEN_BITS), .Q_W(28)) u_div (
        .clk(gclk), .rst_n, .drop,
        .start(d_start), .num(d_num), .den(d_den), .qbits(d_qbits),
        .busy(d_busy), .done(d_done), .quot
    );

    rx_deint u_deint (
        .clk(gclk), .rst_n, .drop,
        .blk_valid(start_q || sig_ok),
        .blk_rate(start_q ? 2'd0 : s_code),
        .blk_steps(start_q ? 16'd24 : s_steps),
        .soft_valid, .soft_j, .soft_mod, .soft_last, .soft_v,
        .slot_ok, .v_valid, .v_first, .v_last, .v_a, .v_b
    );

    viterbi u_vit (
        .clk(gclk), .rst_n, .in_valid(v_valid), .in_first(v_first), .in_last(v_last),
        .in_a(v_a), .in_b(v_b), .out_valid(dec_valid), .out_bit(dec_bit), .out_last(dec_last)
    );

    rx_signal u_sig (
        .clk(gclk), .rst_n, .drop, .v_valid, .v_first, .v_last, .v_a, .v_b,
        .dec_valid, .dec_bit, .dec_last,
        .sig_valid(s_valid), .sig_fail(s_fail), .sig_why(s_why), .sig_agree(s_agree),
        .sig_disagree(s_disagree), .sig_rate(s_rate), .sig_length(s_length),
        .sig_symbols(s_symbols), .sig_patient(s_patient), .sig_steps(s_steps),
        .sig_code(s_code), .sig_mod(s_mod)
    );

    rx_octets u_oct (
        .clk(gclk), .rst_n, .start(sig_ok), .length(s_length), .drop,
        .in_valid(dec_valid), .in_bit(dec_bit),
        .oct_valid, .oct_data, .oct_first, .oct_last, .oct_seed, .oct_service,
        .end_valid(o_end_valid), .end_seed(o_end_seed)
    );

    // ------------------------------------------------------------------ the outputs
    assign sig_valid   = s_valid;
    assign sig_tag     = tag_q;
    assign sig_fail    = s_fail;
    assign sig_symbols = s_symbols;
    assign sig_patient = s_patient;
    assign rx_start    = sig_ok;
    assign rx_rate     = s_rate;
    assign rx_length   = s_length;

    // Read for the checks below and for lint: what no output carries.
    wire unused = &{1'b0, chan_gsum, fit_delta, phi_valid, phi_tx, phi, dec_last, s_agree,
                    s_disagree, fft_in_ready, fft_ov, fft_ob, pilot_g, slot_ok};

`ifndef SYNTHESIS
    // The reset's length, two cycles at least. The edges seen are kept as 32-bit marks, which the
    // random state of a power-up does not hold by chance.
    localparam logic [31:0] LOW_ONCE = 32'h6c6f7731, LOW_TWICE = 32'h6c6f7732;
    logic [31:0] rst_seen;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            rst_seen <= rst_seen == LOW_ONCE || rst_seen == LOW_TWICE ? LOW_TWICE : LOW_ONCE;
        end else begin
            rst_seen <= '0;
            if (rst_seen == LOW_ONCE) begin
                $display("rx_data: a reset of one cycle");
                $stop;
            end
        end
    end

    // The contracts the schedule assumes and this level can see (radio_phy::rx_data's
    // violations): a stream's first beat only with no packet open; a flushed window's sample
    // never into the FFT's skid. (A soft pass into a full slot stops rx_deint itself.)
    always_ff @(posedge gclk) begin
        if (rst_n) begin
            if (t_new && open_q) begin
                $display("rx_data: a first beat with no mark before it");
                $stop;
            end
            if (open_q && (sig_done != (idx_q > (K_W+1)'(2)) ||
                           sig_last != (sig_done && wd_q == '0))) begin
                $display("rx_data: SIGNAL's flags do not follow the windows' count");
                $stop;
            end
            if (fft_v_q && !fft_in_ready[0]) begin
                $display("rx_data: a sample into the FFT's skid");
                $stop;
            end
        end
    end
`endif
endmodule

`default_nettype wire
