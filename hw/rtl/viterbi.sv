// Soft-decision Viterbi decoder for the 802.11 K = 7, (133, 171)₈ code (IEEE 802.11-2024
// §17.3.5.6), one trellis step a clock, survivors by register exchange over the last 16 steps
// and in blocks of 16 steps before them (ADR 0010, decision 4, amended 2026-12-26).
// Golden model: radio_phy::viterbi::decode_windowed with window TRACEBACK_DEPTH = 96 and
// Termination::ZeroAfter(steps). Gate G3: make -C hw viterbi. G0: docs/gates/viterbi.md
// (2026-11-23, the RTL's G0).
//
// Input: one depunctured pair (A, B) a step, 8-bit soft values in ±127 (0 an erasure, −128
// never given), positive = "0 more likely". in_first on a block's first step, in_last on its
// last (the end of the tail: the data path does not feed the pad). Never stalls; idle cycles
// between steps are allowed anywhere.
//
// Output, a bit an edge at most, in order:
// - the bit of step t − 95, decided by the best state after step t (ties: the lowest state),
//   LAT = 7 edges after the edge that took step t, for 95 ≤ t < steps − 1;
// - at the last step, the n = min(96, steps) bits not yet decided, from state 0's path (the
//   encoder's state after the tail), one an edge from LAT + E edges after the edge that took
//   the last step; out_last on the final one. E = 0 for n = 96; else, with 96 − n = 16 q + m
//   and m in 1 … 16, E = 1 + q + m (13 for the 24 steps of a SIGNAL field).
// Contract: a block's first step comes no earlier than n + 2 + E edges after the edge that took
// the previous block's last step. (The data path's blocks are hundreds of clocks apart.) Of a block
// cut short, a new in_first without its in_last, the last bits may be wrong if the new block is
// shorter than 16 steps; the data path ignores a dropped block's bits.
//
// Arithmetic (G0):
// - path metrics are 13-bit and compared modulo 2^13: the spread of the 64 metrics is at most
//   24·127 = 3048 after six steps and two candidates of one state differ by at most
//   3048 + 2·254 = 3556 < 4096, so the sign of the 13-bit difference is the sign of the true one;
// - no valid flags and no 14th bit: during a block's first six steps every reachable state's
//   predecessor with dropped bit 1 is unreachable (the encoder starts in state 0), so the
//   survivor bit is forced to 0 there, as the model's choice always is. Nothing is cleared at a
//   block's start: through six forced steps every state's metric descends from state 0's, so
//   whatever state 0 held before is an offset common to all 64, which no comparison modulo
//   2^13 sees (a mutation run confirmed that clearing them changes nothing). Unreachable
//   states' registers hold garbage that no output reads;
// - branch metric: Σ s·(1 − 2c) over (A, B). The two branches into a state come from
//   predecessors that differ in the oldest bit, a tap of both generators, so their outputs are
//   complements and their metrics opposite;
// - survivors. Step t writes slot t mod 16 of a word a state: its survivor bit, the dropped bit
//   of the chosen predecessor, that is the input bit of step t − 6; the slots before it are
//   copied from that predecessor, those after it are not touched. After slot 15, at a boundary
//   b, the 64 words go to store 0 and the stores move on by one, store k holding the words of
//   boundary b − 16 k: only the newest word is rewritten at every step, a store once in 16.
//   Slot i of the word of boundary b is input bit b − 21 + i, so slots 0 … 5 are the state the
//   path had at boundary b − 16: the word to go on with, one store further;
// - a decision at step t = b + r, r in 1 … 16: the best state's state at b (its word's slots
//   0 … 5; where r < 6 the newer ones are bits of the state itself), then through the stores to
//   input bit t − 95: slot r − 10 four stores on for r ≥ 10, slot r + 6 five on for r ≤ 9. Two
//   stores a clock. Where the stores move while a decision is on its way (`shift`), what it
//   needs next stands one store further: it skips one look-up (at most one move in 7 clocks);
// - the flush: steps without an input, in which state 0 descends from itself, decided from state
//   0: input bit t − 95 at the last step and 95 more. A short block first moves whole blocks of
//   16 such steps on at once (`s1_skip`);
// - the best state: a tree of 63 compare-selects over the registered metrics, the lower index
//   kept on a tie, carrying each candidate's state at b instead of its index, in three
//   registered stages of two levels (64 → 16 → 4 → 1).

`default_nettype none

module viterbi (
    input  wire              clk,
    input  wire              rst_n,     // synchronous, active low
    input  wire              in_valid,
    input  wire              in_first,
    input  wire              in_last,
    input  wire signed [7:0] in_a,
    input  wire signed [7:0] in_b,
    output logic             out_valid,
    output logic             out_bit,
    output logic             out_last
);
    localparam int S = 64;          // states
    localparam int D = 96;          // traceback window
    localparam int B = 16;          // steps a word
    localparam int K = 6;           // stores of words before the newest
    localparam int M = 13;          // metric bits

    // Outputs (A, B) of the branch from p0 = {s[4:0], 0} into state s; the input bit is s[5].
    function automatic logic [1:0] code_of(input logic [5:0] s);
        logic [6:0] w;
        w = {s, 1'b0};
        return {^(w & 7'o133), ^(w & 7'o171)};
    endfunction

    // ---- input stage: the two branch-metric magnitudes, the step's index (saturating at 95) ----
    logic                s1_valid, s1_last;
    logic signed [8:0]   bm_pp, bm_pm;     // A + B, A − B
    logic [6:0]          s1_idx, idx_next;

    always_comb begin
        if (in_first) idx_next = 7'd0;
        else if (s1_idx == 7'(D - 1)) idx_next = s1_idx;
        else idx_next = s1_idx + 7'd1;
    end

    // The flush's steps, issued after a last step into the same stage. A short block (fewer than
    // 96 steps) waits an edge (the last step may move the stores), skips fl_q blocks of 16
    // steps, then steps until bit 0 is due and on to its last bit.
    logic       s1_virt, s1_skip, s1_due, s1_end;
    logic [3:0] s1_sl;                     // the step's slot
    logic       fl_busy, fl_wait;
    logic [2:0] fl_q;
    logic [6:0] fl_cnt, fl_n;
    wire  [6:0] rest     = 7'(D - 1) - idx_next;       // steps to go until bit 0 is due
    wire  [2:0] rest_q   = rest == '0 ? 3'd0 : 3'((rest - 7'd1) >> 4);
    wire        do_skip  = fl_busy && !fl_wait && fl_q != '0;
    wire        do_virt  = fl_busy && !fl_wait && fl_q == '0;

    always_ff @(posedge clk) begin
        // The index needs no reset: a block's first step carries in_first, which ignores it.
        if (!rst_n) begin
            s1_valid <= 1'b0;
            s1_virt  <= 1'b0;
            s1_skip  <= 1'b0;
            fl_busy  <= 1'b0;
        end else begin
            s1_valid <= in_valid;
            s1_virt  <= do_virt;
            s1_skip  <= do_skip;
            if (in_valid) begin
                s1_last <= in_last;
                s1_idx  <= idx_next;
                s1_sl   <= in_first ? 4'd0 : s1_sl + 4'd1;
                s1_due  <= idx_next == 7'(D - 1);
                s1_end  <= 1'b0;
                bm_pp   <= 9'(in_a) + 9'(in_b);
                bm_pm   <= 9'(in_a) - 9'(in_b);
                if (in_last) begin
                    fl_busy <= 1'b1;
                    fl_wait <= rest != '0;
                    fl_q    <= rest_q;
                    fl_cnt  <= 7'(D - 1) - {rest_q, 4'd0};
                    fl_n    <= idx_next + 7'd1;
                end
            end else begin
                fl_wait <= 1'b0;
                if (do_skip) fl_q <= fl_q - 3'd1;
                if (do_virt) begin
                    s1_sl  <= s1_sl + 4'd1;
                    s1_due <= fl_cnt <= fl_n;
                    s1_end <= fl_cnt == 7'd1;
                    fl_cnt <= fl_cnt - 7'd1;
                    if (fl_cnt == 7'd1) fl_busy <= 1'b0;
                end
            end
        end
    end

    // ---- add-compare-select and register exchange ----
    logic [M-1:0] metric [S];
    logic [B-1:0] word   [S];
    wire  [B-1:0] upto   = ~(16'hfffe << s1_sl);        // slots 0 … s1_sl
    wire          forced = s1_idx < 7'd6;

    for (genvar s = 0; s < S; s++) begin : g_acs
        localparam logic [1:0] C = code_of(6'(s));
        localparam int P0 = (s << 1) & (S - 1);
        localparam int P1 = P0 | 1;
        logic signed [8:0] bm;
        logic [M-1:0]      m0, m1, diff;
        logic              d;
        always_comb begin
            case (C)
                2'b00:   bm = bm_pp;
                2'b01:   bm = bm_pm;
                2'b10:   bm = -bm_pm;
                default: bm = -bm_pp;
            endcase
            m0   = metric[P0] + M'(bm);
            m1   = metric[P1] - M'(bm);
            diff = m1 - m0;
            // Ties keep the predecessor whose dropped bit is 0.
            d    = !forced && !diff[M-1] && diff != '0;
        end
        // State 0's metric is reset only so that a four-valued simulation after power-up is not
        // X for ever (every metric descends from it); the logic does not need it (G0 item 1).
        always_ff @(posedge clk) begin
            if (s == 0 && !rst_n) begin
                metric[s] <= '0;
            end else if (s1_valid) begin
                metric[s] <= d ? m1 : m0;
            end
        end
        // An enable a slot, common to the 64 states: the synthesis gates their clock (ADR 0004).
        for (genvar i = 0; i < B; i++) begin : g_slot
            always_ff @(posedge clk) begin
                if (s1_valid && upto[i])
                    word[s][i] <= s1_sl == 4'(i) ? d : d ? word[P1][i] : word[P0][i];
                else if (s == 0 && (s1_skip || (s1_virt && s1_sl == 4'(i))))
                    word[s][i] <= 1'b0;
            end
        end
    end

    // A step was taken at the last edge: whether its decision is due, from which state (acs_zero:
    // state 0, from a block's last step on), its slot, and whether it filled the words.
    logic       acs_tag, acs_zero, acs_end, full;
    logic [3:0] acs_sl;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            acs_tag <= 1'b0;
            full    <= 1'b0;
        end else begin
            acs_tag <= (s1_valid || s1_virt) && s1_due;
            full    <= (s1_valid || s1_virt) && s1_sl == 4'(B - 1);
            if (s1_valid || s1_virt) begin
                acs_zero <= s1_virt || s1_last;
                acs_end  <= s1_end;
                acs_sl   <= s1_sl;
            end
        end
    end

    // ---- the stores ----
    // A skipped block completes state 0's word with zeros: the slots from s1_sl + 1 on.
    wire              shift = full || s1_skip;
    logic [B-1:0]     store [K][S];
    logic [B-1:0]     kept;
    assign kept = full ? word[0] : s1_sl == 4'(B - 1) ? '0 : word[0] & upto;
    always_ff @(posedge clk) begin
        if (shift) for (int s = 0; s < S; s++) begin
            store[0][s] <= s == 0 ? kept : word[s];
            for (int k = 1; k < K; k++) store[k][s] <= store[k-1][s];
        end
    end

    // Each state's state at the last boundary, after the step of slot acs_sl.
    logic [5:0] anc [S];
    always_comb for (int s = 0; s < S; s++) begin
        logic [5:0] st;
        st = 6'(s);
        for (int i = 0; i < 6; i++)
            anc[s][i] = 4'(i) <= acs_sl ? word[s][i] : st[3'(i - int'(acs_sl) - 1)];
    end

    // ---- best state: three stages of two compare-select levels ----
    // A candidate is (metric, state at the last boundary); the right (higher) one wins only when
    // strictly better, modulo 2^M.
    function automatic logic right_wins(input logic [M-1:0] l, input logic [M-1:0] r);
        logic [M-1:0] dd;
        dd = r - l;
        return !dd[M-1] && dd != '0;
    endfunction

    logic [M-1:0] ma [16];
    logic [5:0]   ba [16];
    logic [M-1:0] mb [4];
    logic [5:0]   bb [4];
    logic         va, vb;

    // Each stage is written only for a decision on its way: at rest, and while a block's first
    // 95 steps fill the window, the registers hold and their clock can stand still.
    always_ff @(posedge clk) begin
        if (acs_tag) for (int k = 0; k < 16; k++) begin
            logic [M-1:0] lm, rm;
            logic [5:0]   lb, rb;
            lm = right_wins(metric[4*k], metric[4*k+1]) ? metric[4*k+1] : metric[4*k];
            lb = right_wins(metric[4*k], metric[4*k+1]) ? anc[4*k+1] : anc[4*k];
            rm = right_wins(metric[4*k+2], metric[4*k+3]) ? metric[4*k+3] : metric[4*k+2];
            rb = right_wins(metric[4*k+2], metric[4*k+3]) ? anc[4*k+3] : anc[4*k+2];
            ma[k] <= right_wins(lm, rm) ? rm : lm;
            ba[k] <= right_wins(lm, rm) ? rb : lb;
        end
        if (va) for (int k = 0; k < 4; k++) begin
            logic [M-1:0] lm, rm;
            logic [5:0]   lb, rb;
            lm = right_wins(ma[4*k], ma[4*k+1]) ? ma[4*k+1] : ma[4*k];
            lb = right_wins(ma[4*k], ma[4*k+1]) ? ba[4*k+1] : ba[4*k];
            rm = right_wins(ma[4*k+2], ma[4*k+3]) ? ma[4*k+3] : ma[4*k+2];
            rb = right_wins(ma[4*k+2], ma[4*k+3]) ? ba[4*k+3] : ba[4*k+2];
            mb[k] <= right_wins(lm, rm) ? rm : lm;
            bb[k] <= right_wins(lm, rm) ? rb : lb;
        end
    end

    logic [5:0] best;
    always_comb begin
        logic [M-1:0] lm, rm;
        logic [5:0]   lb, rb;
        lm = right_wins(mb[0], mb[1]) ? mb[1] : mb[0];
        lb = right_wins(mb[0], mb[1]) ? bb[1] : bb[0];
        rm = right_wins(mb[2], mb[3]) ? mb[3] : mb[2];
        rb = right_wins(mb[2], mb[3]) ? bb[3] : bb[2];
        best = right_wins(lm, rm) ? rb : lb;
    end

    // ---- the way back through the stores: two of them a clock ----
    // Tags of the decisions on their way: state 0's own state at the boundary beside the tree,
    // the slot, the end of the block, whether the stores have moved since the decision's step
    // (off_*), and whether they moved at the edge that wrote the stage (new_*).
    logic [5:0] za, zb, x0, x2, x4;
    logic       ka, kb;                    // take state 0
    logic [3:0] la, lb0, l0, l2, l4;
    logic       ea, eb, e0, e2, e4;
    logic       v0, v2, v4;
    logic       off_a, off_b, off_0, off_2, off_4, new_2, new_4;

    logic [5:0] a1, a2, b1, b2, c1;
    logic [6:0] w4;
    logic [B-1:0] w5;
    logic       bit_c;
    always_comb begin
        a1    = off_0 ? x0 : store[0][x0][5:0];
        a2    = store[1][a1][5:0];
        b1    = new_2 ? x2 : store[2][x2][5:0];
        b2    = store[3][b1][5:0];
        w4    = store[4][x4][6:0];
        c1    = new_4 ? x4 : w4[5:0];
        w5    = store[5][c1];
        // l4 = r − 1
        bit_c = !off_4 && l4 >= 4'd9 ? w4[3'(l4 - 4'd9)] : w5[off_4 ? l4 - 4'd9 : l4 + 4'd7];
    end

    always_ff @(posedge clk) begin
        if (!rst_n) begin
            {va, vb, v0, v2, v4} <= '0;
            out_valid            <= 1'b0;
            out_last             <= 1'b0;
        end else begin
            va        <= acs_tag;
            vb        <= va;
            v0        <= vb;
            v2        <= v0;
            v4        <= v2;
            out_valid <= v4;
            out_last  <= v4 && e4;
        end
        if (acs_tag) begin
            za <= anc[0];  ka <= acs_zero;  la <= acs_sl;  ea <= acs_end;  off_a <= shift;
        end
        if (va) begin
            zb <= za;  kb <= ka;  lb0 <= la;  eb <= ea;  off_b <= off_a || shift;
        end
        if (vb) begin
            x0 <= kb ? zb : best;  l0 <= lb0;  e0 <= eb;  off_0 <= off_b || shift;
        end
        if (v0) begin
            x2 <= a2;  l2 <= l0;  e2 <= e0;  off_2 <= off_0 || shift;  new_2 <= shift;
        end
        if (v2) begin
            x4 <= b2;  l4 <= l2;  e4 <= e2;  off_4 <= off_2 || shift;  new_4 <= shift;
        end
        if (v4) out_bit <= bit_c;
    end

`ifndef SYNTHESIS
    always_ff @(posedge clk) begin
        if (rst_n && in_valid && fl_busy) begin
            $error("viterbi: a step before the last block's flush is through (the header's contract)");
            $stop;
        end
    end
`endif
endmodule

`default_nettype wire
