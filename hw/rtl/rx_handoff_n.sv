// The hand-off over NCH chains, chain 0 the master (R0-17, Q12; the G0 of 2026-12-18 in
// docs/gates/rx_front.md): this module is the control, rx_hand_slice.sv a chain's history,
// offset and samples; out_re/out_im carry a sample per chain, everything else is chain 0's.
// With NCH = 1 it is rx_handoff (its wrapper) as it was, to the bit and the cycle.
//
// The hand-off of the receiver front (ADR 0008, decisions 1 to 3): the second history, the
// DC offset of a packet from its two long training symbols, the replay of the ADC's samples
// from T1's FFT window on (offset out, CFO word turned out, 13 bits), the stream's marks and
// the hold on the gain control. Golden model: radio_phy::rx_front_fixed::RxHandoffFixed for
// every value, radio_phy::rx_handoff::run_handoff for every cycle (its module text is this
// block's schedule). Gate G3: make -C hw handoff (hw/tb/handoff_chain.sv: behind rx_front).
//
// In: the front's own stream (in_valid, 12-bit I and Q; a sample in R clocks, R at least 8)
// and reset, so that this block's history holds sample n at address n mod HISTORY as
// rx_front's acq_fft assumes; the front's acq_valid with acq_fft and acq_cfo, which comes
// four cycles after the cycle of the sample it is applied at.
//
// The tick. Everything the model does at sample n is done in one cycle, seven after the
// sample's (memory 1, its register 1, rotator 4, buffer 1: the last cycle before sample n
// itself can be at the stream's pins), in the model's order: the verdict kept since the last tick; the hold
// down at the frame's last sample; a declaration (the open stream closed with its mark, what
// was read ahead dropped, the new packet opened, the hold up); the rail flags and the
// give_up (2 of the last 4 ADC samples on a rail, 24 of 32 once the verdict said patient);
// the overrun (the reader HISTORY samples behind). A beat taken in the tick's own cycle is
// counted before the tick compares the reader's position. hold is a register: it shows the
// tick's result from the next cycle.
//
// The verdict: sig_valid for a cycle with the tag of the stream's first beat, sig_fail or
// the number of data symbols (above MAX_SYMBOLS is MAX_SYMBOLS), and the patient bit. The
// first strobe since the last tick that carries the open packet's tag is kept and applied
// at the next tick, if that packet is still open then and has no verdict; a strobe in a
// tick's own cycle waits for the next one (and is compared with the tag as that tick
// leaves it).
//
// The offset, in cycles after the tick t of a declaration (rx_handoff.rs has the table):
// the 128 samples of the two long symbols addressed in t + 1 … t + 128, their two sums
// registered in t + 131, and dc_estimate.sv's 17 cycles from there: the offset registered
// in t + 148. The replay's first address goes out in that cycle.
//
// The history's word goes to a register and to nothing else (rq_word): the 512-word macro
// gives it most of a cycle after the clock, and an add behind it in the same cycle was this
// block's least path and the receiver's (ADR 0008, the note of 2026-12-01).
//
// The replay: one address a cycle while the words on their way and the beats in the buffer
// are fewer than BUF (a registered count), each word less the offset through a rotator of
// nco.sv's stages whose phase is zero at the window's first sample and steps back by the
// CFO word, narrowed to 13 bits (half to even, saturating).
//
// Out: a stream with valid and ready. By precedence: the mark in its register (out_end with
// out_kind: 1 stopped, 2 acquisition, 3 overrun; 0 a packet read to its end, which is not
// in the register but follows the last sample taken); the buffer's oldest sample, from
// START_DELAY ticks after the declaration's on. out_first marks the first sample of T1's
// window; out_cfo and out_tag belong to it and mean nothing on other beats. out_valid does
// not wait for out_ready. A beat that is not taken may be replaced at a tick: a sample by
// the mark of its stream's end, and the pins go quiet until the next stream's first cycle.
//
// The age (the founder, 2026-11-25; docs/gates/rx_data.md): in cycle c, the ADC samples written
// before c less the frame's end in the same count, modulo 2^16. One register: a sample adds 1,
// and a verdict strobe that is kept with a length (the tag of the packet declared last) loads
// it on its own edge with the samples written since the frame's end. T1's first window sample
// is 1 + wr_off samples back, fixed for the packet, and the frame's end is SIGNAL_END + BACKOFF
// + 80 per data symbol after it (the model's packet_end; the vectors' S lines carry it as a
// stamp in the count since reset). rx_data gives it out as rx_age, with no logic behind it.
//
// After a reset nothing of a packet is left: no beat, no hold, the tag 0, the age
// 0 (until the first stamp it counts the samples since the reset).

`default_nettype none

module rx_handoff_n
    import rx_front_rom_pkg::*;
#(
    parameter int NCH          = 1,             // chains, 1 to 8 (chain 0 the master, Q12)
    parameter int W            = SEARCH_W,      // GI − B, 1 … GI_LEN: the back-off is GI_LEN − W
    localparam int POS_W       = $clog2(HISTORY),
    localparam int P           = NCO_PHASE_BITS,
    localparam int L           = NCO_LUT_BITS,
    localparam int Q           = NCO_AMP_BITS,
    localparam int X_W         = Y_BITS - 1,    // the ADC's 12 bits
    localparam int CNT_W       = 16             // the age's count (rx_handoff.rs: COUNT_BITS)
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,     // synchronous, active low
    input  wire logic                     in_valid,
    input  wire logic signed [NCH-1:0][X_W-1:0] in_re,   // chain c's ADC sample
    input  wire logic signed [NCH-1:0][X_W-1:0] in_im,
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
    output logic signed [NCH-1:0][Y_BITS-1:0] out_re,    // chain c's beat
    output logic signed [NCH-1:0][Y_BITS-1:0] out_im,
    output logic signed [P-1:0]           out_cfo,
    output logic [7:0]                    out_tag,
    output logic                          hold,
    output logic [CNT_W-1:0]              age
);
    // The model's constants (rx_front_fixed.rs: HandoffConfig::default, HANDOFF_TAIL,
    // MAX_DATA_SYMBOLS; IEEE 802.11-2020 §17.3.5.4 for the longest PPDU).
    localparam int START_DELAY = 20;
    localparam int TAIL        = 8;
    localparam int MAX_SYMBOLS = 1366;
    localparam int SIGNAL_END  = 2 * LTF_SYMBOL_LEN + GI_LEN + LTF_SYMBOL_LEN;   // 208
    localparam int BACKOFF     = GI_LEN - W;
    localparam int CLIP_COUNT  = 2;       // of the last 4
    localparam int PAT_COUNT   = 24;      // of the last 32
    localparam int BUF         = 8;       // beats in the buffer and on their way
    localparam int EST_LEN     = 148;     // cycles from a declaration's tick to the offset
    localparam int C_W         = 17;      // sample counts from T1's window (see wr_off)
    localparam int WATCHDOG    = SIGNAL_END + 80 * MAX_SYMBOLS + BACKOFF;

    localparam logic [1:0] K_PACKET = 2'd0, K_STOPPED = 2'd1, K_ACQ = 2'd2, K_OVERRUN = 2'd3;

    // ---------------------------------------------------------------- the second history
    logic [POS_W-1:0]   wr_cnt;        // samples written, modulo HISTORY
    logic               rd_en;
    logic [POS_W-1:0]   rd_ptr;
    always_ff @(posedge clk) begin
        if (!rst_n)        wr_cnt <= '0;
        else if (in_valid) wr_cnt <= wr_cnt + 1'b1;
    end
    // The history itself, a chain's, is in its slice (rx_hand_slice.sv): written at wr_cnt,
    // read at rd_ptr, the same addresses in every chain.

    // ---------------------------------------------------------------- the tick's inputs
    logic [6:0] tk_sr;
    logic       tick;
    logic       rail_q;                 // the newest sample sits on a rail
    logic                 acq_p;        // an acquisition waits for its sample's tick
    logic [POS_W-1:0]     acq_fft_q;
    logic signed [P-1:0]  acq_cfo_q;
    assign tick = tk_sr[6];
    function automatic logic on_rail(input logic signed [X_W-1:0] v);
        return v == {1'b1, {(X_W-1){1'b0}}} || v == {1'b0, {(X_W-1){1'b1}}};
    endfunction
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            tk_sr <= '0;
            acq_p <= 1'b0;
        end else begin
            tk_sr <= {tk_sr[5:0], in_valid};
            if (acq_valid) acq_p <= 1'b1;
            else if (tick) acq_p <= 1'b0;
        end
        // The rail check is chain 0's (Q16, the default taken 2026-12-18).
        if (in_valid) rail_q <= on_rail(in_re[0]) || on_rail(in_im[0]);
        if (acq_valid) begin
            acq_fft_q <= acq_fft;
            acq_cfo_q <= acq_cfo;
        end
    end

    // ---------------------------------------------------------------- the packet's state
    logic                 open, vd, hold_q, patient, mark_v, kept, slot_v, slot_fail, slot_pat;
    logic [1:0]           mark_k;
    logic [7:0]           tag;
    logic [31:0]          rails;
    logic [5:0]           c32;          // rail flags set among the last 32
    logic [C_W-1:0]       slot_hend;
    logic [POS_W-1:0]     fft_q;
    logic signed [P-1:0]  cfo_q;
    // The newest sample written, counted from the window. It matters while the reader is
    // short of the stream's end, and then it is at most HISTORY past the reader (the
    // overrun): below WATCHDOG + TAIL + HISTORY = 110 008 + BACKOFF, inside C_W bits. Past
    // that it may wrap: nothing compares it once the last sample is taken.
    logic [C_W-1:0]       wr_off;
    logic                 declared;     // a packet declared since reset (the stamp needs one)
    logic [C_W-1:0]       tkn;          // samples the reader has taken
    logic [C_W-1:0]       ft;           // samples read from the history
    logic [C_W-1:0]       hend;         // the hold's end: the frame's last sample and one
    logic [C_W-1:0]       lastr;        // the stream's last sample and one
    logic [4:0]           start_cnt;    // ticks until the stream may hand on
    logic                 dc_v;

    // ---------------------------------------------------------------- the pins
    logic [3:0]  fcnt;
    logic [2:0]  wp, rp;
    logic        fifo [0:7];            // the first flags; each slice holds its samples
    logic        gate_open, pkt_end, s_avail, xfer, x_mark, x_end, x_smp;
    assign gate_open = open && start_cnt == '0;
    assign pkt_end   = gate_open && tkn >= lastr;
    assign s_avail   = gate_open && !pkt_end && fcnt != '0;
    assign out_valid = mark_v || pkt_end || s_avail;
    assign out_end   = mark_v || pkt_end;
    assign out_kind  = mark_v ? mark_k : K_PACKET;
    assign out_first = !out_end && fifo[rp];
    assign out_cfo   = cfo_q;
    assign out_tag   = tag;
    assign hold      = hold_q;
    assign xfer      = out_valid && out_ready;
    assign x_mark    = xfer && mark_v;
    assign x_end     = xfer && !mark_v && pkt_end;
    assign x_smp     = xfer && !mark_v && !pkt_end;

    // ---------------------------------------------------------------- the tick
    logic                open_e, mark_e, ap, stop, len, open1, pat1, hold1, hold2, mark1_v;
    logic [1:0]          mark1_k;
    logic [C_W-1:0]      tkn_n, hend1, lastr1, age0;
    logic [POS_W-1:0]    age0_w;
    logic [31:0]         rails_n;
    logic [5:0]          c32_n;
    logic [2:0]          c4_n;
    logic                pat_now, give_up, overrun, declare, flush;
    logic                tkn_last;      // tkn_n ≥ lastr1: the stream's last sample is taken
    logic                wr_past;       // wr_off ≥ tkn_n + HISTORY: the reader's next word is overwritten
    assign open_e   = open && !x_end;
    assign mark_e   = mark_v && !x_mark;
    assign tkn_n    = tkn + C_W'(x_smp);
    assign ap       = slot_v && open_e && !vd;
    assign stop     = ap && slot_fail;
    assign len      = ap && !slot_fail;
    assign open1    = open_e && !stop;
    assign hend1    = len ? slot_hend : hend;
    assign lastr1   = hend1 + C_W'(TAIL);
    assign pat1     = len ? slot_pat : patient;
    assign hold1    = hold_q && !stop;
    assign mark1_v  = mark_e || stop;
    assign mark1_k  = mark_e ? mark_k : K_STOPPED;
    assign hold2    = hold1 && !(open1 && wr_off >= hend1);
    assign declare  = tick && acq_p;
    assign pat_now  = acq_p ? (pat1 && hold2) : pat1;
    assign rails_n  = {rails[30:0], rail_q};
    assign c32_n    = c32 + 6'(rail_q) - 6'(rails[31]);
    assign c4_n     = 3'(rails_n[0]) + 3'(rails_n[1]) + 3'(rails_n[2]) + 3'(rails_n[3]);
    assign give_up  = pat_now ? c32_n >= 6'(PAT_COUNT) : c4_n >= 3'(CLIP_COUNT);
    // (At a declaration the new packet's registers win whatever this says.)
    // The two sums compared, each a module of its own (lib/sumge_alone.sv, ADR 0011): left in this
    // body, the layout's repair put more than fifty buffers in series into them in one
    // placement of the whole (co68, -5.5 ns; docs/gates/silicon_probe.md, 2027-01-02). No sum
    // here passes C_W bits (wr_off's bound above), so the exact sums compare as these did.
    sumge_alone #(.W(C_W), .NA(2), .NB(1), .KB(C_W'(TAIL))) u_tkn_last
        (.a({tkn, C_W'(x_smp)}), .b(hend1), .y(tkn_last));
    sumge_alone #(.W(C_W), .NA(1), .NB(2), .KB(C_W'(HISTORY))) u_wr_past
        (.a(wr_off), .b({tkn, C_W'(x_smp)}), .y(wr_past));
    assign overrun  = open1 && !tkn_last && wr_past;
    // The window's first sample is at most 285 samples old (rx_front.sv): the newest
    // sample written is wr_cnt − 1.
    assign age0_w   = wr_cnt - POS_W'(1) - acq_fft_q;
    assign age0     = C_W'(age0_w);
    // What was read ahead for a stream that is closed stays where it is, unseen (the pins
    // show the buffer of an open stream only), until the next declaration drops it.
    assign flush    = declare;

    // ---------------------------------------------------------------- the verdict's strobe
    logic            accept;
    logic [7:0]      tag_cmp;
    logic [10:0]     sym_c;
    logic [C_W-1:0]  sig_hend;
    assign tag_cmp  = declare ? tag + 8'd1 : tag;
    assign accept   = sig_valid && (tick || !kept) && sig_tag == tag_cmp;
    assign sym_c    = sig_symbols > 11'(MAX_SYMBOLS) ? 11'(MAX_SYMBOLS) : sig_symbols;
    // 80 data-symbol samples: 64 + 16.
    assign sig_hend = C_W'(SIGNAL_END + BACKOFF) + {sym_c, 6'b0} + C_W'({sym_c, 4'b0});

    // ---------------------------------------------------------------- the read port
    logic [7:0]  ec;                    // cycles since the declaration's tick, to EST_LEN
    logic        est_rd, fetch, est_run, est_end;
    logic [3:0]  occ;                   // words on their way and beats in the buffer
    logic [P-1:0] phase;
    assign est_rd = open && !dc_v && ec >= 8'd1 && ec <= 8'(2 * LTF_SYMBOL_LEN);
    assign fetch  = open && dc_v && occ < 4'(BUF) && ft < lastr && ft <= wr_off;
    assign rd_en  = est_rd || fetch;

    always_ff @(posedge clk) begin
        if (!rst_n) begin
            // What a packet's state means hangs on open, and a declaration loads the rest
            // (the verdict's flag and slot, the patience, the counts, the offset's valid, the
            // credits): none of that needs a reset.
            open      <= 1'b0;
            hold_q    <= 1'b0;
            mark_v    <= 1'b0;
            tag       <= '0;
            rails     <= '0;
            c32       <= '0;
            age       <= '0;
            declared  <= 1'b0;
        end else begin
            if (declare) declared <= 1'b1;
            // Between ticks only the taking of beats moves the packet's state.
            if (x_mark) mark_v <= 1'b0;
            if (x_end)  open   <= 1'b0;
            occ <= occ + 4'(fetch) - 4'(x_smp);
            // The estimate's clock: the offset is registered in EST_LEN, the replay reads
            // from the window's first sample again.
            if (est_end) dc_v <= 1'b1;
            if (accept && !sig_fail && (declared || declare))
                // On the strobe's own edge, from the packet declared last (the one whose tag it
                // carries): its window began 1 + wr_off samples back, or, in a declaration's
                // cycle, 1 + age0; this cycle's sample is one more. Not at the tick that applies
                // the verdict: a paused ADC gives no tick (the review of 2026-11-25).
                age <= CNT_W'(in_valid) + CNT_W'(1) + CNT_W'(declare ? age0 : wr_off) - CNT_W'(sig_hend);
            else if (in_valid)
                age <= age + 1'b1;
            if (accept) begin
                slot_v    <= 1'b1;
                slot_fail <= sig_fail;
                slot_pat  <= sig_patient;
                slot_hend <= sig_hend;
                kept      <= 1'b1;
            end
            if (tick) begin
                slot_v  <= accept;
                kept    <= accept;
                rails   <= rails_n;
                c32     <= c32_n;
                open    <= open1 && !overrun;
                hend    <= hend1;
                lastr   <= lastr1;
                patient <= pat_now;
                vd      <= vd || len;
                hold_q  <= hold2 && !give_up && !overrun;
                mark_v  <= mark1_v || overrun;
                mark_k  <= mark1_v ? mark1_k : K_OVERRUN;
                if (start_cnt != '0) start_cnt <= start_cnt - 1'b1;
                if (acq_p) begin
                    // The declaration: the open stream's mark (a packet's if its last
                    // sample was taken), then the new packet.
                    mark_v    <= mark1_v || open1;
                    mark_k    <= mark1_v ? mark1_k : tkn_last ? K_PACKET : K_ACQ;
                    open      <= 1'b1;
                    vd        <= 1'b0;
                    hold_q    <= !give_up;
                    tag       <= tag + 8'd1;
                    fft_q     <= acq_fft_q;
                    cfo_q     <= acq_cfo_q;
                    // (The last sample follows the hold's end at the next tick, long
                    // before the stream may hand on.)
                    hend      <= C_W'(WATCHDOG);
                    start_cnt <= 5'(START_DELAY);
                    dc_v      <= 1'b0;
                end
            end
            if (flush) occ <= '0;
        end
    end

    // The packet's counters, loaded by its declaration. Each is taken under an enable of its
    // own, outside the block above: under its reset the synthesis finds no enable but the reset,
    // and their clock never stops (ADR 0004; docs/gates/rx_front.md, 2026-12-29).
    assign est_run = open && !dc_v;
    assign est_end = est_run && ec == 8'(EST_LEN - 1);
    always_ff @(posedge clk) begin
        if (x_smp || declare)    tkn    <= declare ? '0 : tkn_n;
        if (in_valid || declare) wr_off <= declare ? age0 : wr_off + 1'b1;
        if (fetch || declare) begin
            ft    <= declare ? '0 : ft + 1'b1;
            phase <= declare ? '0 : phase - P'(cfo_q);
        end
        if (est_run || declare)  ec     <= declare ? 8'd1 : ec + 1'b1;
        if (rd_en || est_end || declare)
            rd_ptr <= declare ? acq_fft_q : est_end ? fft_q : rd_ptr + 1'b1;
    end

    // ---------------------------------------------------------------- the offset
    // The two sums, in each slice: the word of the address of cycle t + k is there in
    // t + k + 2, with w_v and w_second.
    logic m_v, m_second, w_v, w_second;
    always_ff @(posedge clk) begin
        // (Not a word of an estimate that a declaration abandons while it is on its way:
        // it would arrive after the sums are cleared.)
        m_v      <= est_rd && !declare;
        m_second <= ec > 8'(LTF_SYMBOL_LEN);
        w_v      <= m_v && !declare;
        w_second <= m_second;
    end

    // The offset from the sums (dc_estimate.sv): started when both are registered, in
    // t + 131; registered 17 cycles later, in EST_LEN.
    // Each slice's dc_estimate: its 17 cycles are fixed, so the control keeps none of it.
    // It begins with the first sum, registered a symbol before the second, in t + 67.
    logic est_first, est_start;
    assign est_first = open && !dc_v && ec == 8'(LTF_SYMBOL_LEN + 3);
    assign est_start = open && !dc_v && ec == 8'(2 * LTF_SYMBOL_LEN + 3);

    // ---------------------------------------------------------------- the replay's rotator
    // nco.sv's four stages with the phase given per sample and 13 bits out: here the flags,
    // the phase and the table (c2, s2 for every chain); the samples, their products and the
    // narrowing in each slice. The word's flags and phase wait a cycle with it (vm, fm, phm)
    // while it is in the slices' rq_word.
    logic                     vm, v0, v1, v2, v3, v4, fm, f0, f1, f2, f3, f4;
    logic [P-1:0]             phm, ph0;
    logic [1:0]               q1;
    logic [L-3:0]             r1;
    logic signed [Q-1:0]      c2, s2, tc, ts;
    nco_table u_tab (.r(r1), .c(tc), .s(ts));
    always_ff @(posedge clk) begin
        if (!rst_n || flush) begin
            {vm, v0, v1, v2, v3, v4} <= '0;
        end else begin
            {vm, v0, v1, v2, v3, v4} <= {fetch, vm, v0, v1, v2, v3};
        end
        fm    <= ft == '0;
        if (fetch) begin
            phm   <= phase;
        end
        f0    <= fm;
        if (vm) begin
            ph0   <= phm;
        end
        // stage 1: the table address of its phase
        f1    <= f0;
        if (v0) begin
            q1    <= ph0[P-1 -: 2];
            r1    <= ph0[P-3 -: L-2];
        end
        // stage 2: the quarter-wave table, folded by quadrant
        f2    <= f1;
        if (v1) begin
            unique case (q1)
                2'd0: begin c2 <= tc;  s2 <= ts;  end
                2'd1: begin c2 <= -ts; s2 <= tc;  end
                2'd2: begin c2 <= -tc; s2 <= -ts; end
                default: begin c2 <= ts; s2 <= -tc; end
            endcase
        end
        // stage 3: the product; stage 4: narrowed (in the slices)
        f3    <= f2;
        f4    <= f3;
    end

    // ---------------------------------------------------------------- the slices
    for (genvar c = 0; c < NCH; c++) begin : g_slice
        rx_hand_slice u_slice (
            .clk, .in_valid, .wr_cnt, .in_re(in_re[c]), .in_im(in_im[c]), .rd_en, .rd_ptr,
            .declare, .w_v, .w_second, .est_first, .est_start, .cfo(cfo_q), .rst_n, .c2, .s2,
            .v0, .v1, .v2, .v3, .v4, .wp, .rp, .out_re(out_re[c]), .out_im(out_im[c])
        );
    end

    // ---------------------------------------------------------------- the buffer
    always_ff @(posedge clk) begin
        if (!rst_n || flush) begin
            wp   <= '0;
            rp   <= '0;
            fcnt <= '0;
        end else begin
            if (v4) wp <= wp + 1'b1;
            if (x_smp) rp <= rp + 1'b1;
            fcnt <= fcnt + 4'(v4) - 4'(x_smp);
        end
        if (v4) fifo[wp] <= f4;
    end

`ifndef SYNTHESIS
    always_ff @(posedge clk) begin
        if (rst_n && tick && in_valid)
            $error("rx_handoff: a sample in the cycle of the tick before it (R below 8)");
        if (rst_n && v4 && fcnt == 4'd8)
            $error("rx_handoff: a word for a full buffer");
    end
`endif

    // Bits that only feed a comparison or a table address elsewhere.
    logic unused;
    assign unused = &{1'b0, ph0[P-L-1:0]};
endmodule

`default_nettype wire
