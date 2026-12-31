// The DC offset of a packet from the sums of its two long training symbols (ADR 0008,
// decision 1). Golden model: radio_phy::rx_handoff::dc_offset_of_sums, which is
// radio_phy::rx_front_fixed::ltf_dc_offset_fixed in the form computed here. Gate G3:
// make -C hw dc_estimate.
//
// With e the rotator's table at 64 CFO words and half an address, A its amplitude and
// d = A − e: S = A·Σ₂ − e·Σ₁, the offset is S·d* / (64·|d|²) rounded half to even and
// saturated to the ADC's 12 bits; zero when 256·|d|² < A² (the CFO turns the field too
// little in 64 samples to tell the offset from the signal).
//
// In: first for a cycle with Σ₁ (18 bits a component), which stays for the 5 cycles behind it,
// and with the CFO word; start for a cycle with Σ₂, PREP = 9 cycles after first's or later. Out:
// done for a cycle, 17 cycles after start's, with the offset, which then stays. The hand-off has
// Σ₁ 64 cycles before Σ₂, so what needs Σ₁ alone is done in between and costs no time.
//
// The arithmetic is three complex products X·K, made one after the other by the same four
// multipliers (each product of a component of X, 31 bits in two halves, by one of K's), a job of
// four cycles j, j + 1 …:
//   j          X's real part to op, its imaginary part to op_b, K to k
//   j + 1      op's products by k registered; op_b to op, k turned by a quarter (K·i)
//   j + 2      the first products taken as acc, the second ones registered
//   j + 3      the second added: acc = X·K from j + 4 on
//   first + 1  d*·d: its real part is |d|², kept as d2
//   first + 5  Σ₁·e
//   start      S·d*, with S = A·Σ₂ − Σ₁·e made in this cycle from acc
// In cycles after start:
//   + 4        the two magnitudes in two restoring dividers side by side: the upper bits
//              against the divisor (a quotient of 2^11 or more: a rail of the ADC's range
//              whatever the rest, and what keeps the remainder below the divisor), the
//              remainder register of the divisor's 28 bits
//   + 15       11 quotient bits each, a bit a cycle
//   + 16       the offset, registered: half to even from the remainder, the sign, the range
// A first before done abandons the estimate in flight; the next start is behind the next first.

`default_nettype none

module dc_estimate
    import rx_front_rom_pkg::*;
#(
    localparam int P   = NCO_PHASE_BITS,
    localparam int L   = NCO_LUT_BITS,
    localparam int Q   = NCO_AMP_BITS,
    localparam int X_W = Y_BITS - 1,                  // the ADC's 12 bits
    localparam int S_W = X_W + 6                      // a sum of 64 samples
) (
    input  wire logic                  clk,
    input  wire logic                  rst_n,         // synchronous, active low
    input  wire logic                  first,
    input  wire logic                  start,
    input  wire logic signed [P-1:0]   cfo,
    input  wire logic signed [S_W-1:0] s1_re,
    input  wire logic signed [S_W-1:0] s1_im,
    input  wire logic signed [S_W-1:0] s2_re,
    input  wire logic signed [S_W-1:0] s2_im,
    output logic                       done,
    output logic signed [X_W-1:0]      dc_re,
    output logic signed [X_W-1:0]      dc_im
);
    localparam int STEPS = X_W - 1;                   // the dividers' quotient bits: 11
    localparam int AMP   = (1 << (Q - 1)) - 1;        // A: 1023
    localparam int SS_W  = S_W + Q + 2;               // 31
    localparam int N_W   = SS_W + Q + 3;              // 45
    localparam int DEN_W = 2 * Q + 6;                 // 28

    localparam int PREP  = 9;                         // cycles from first to start at least

    // The estimate's clock: 1 in the cycle after start, 0 when idle; before it the preparation's,
    // 1 in the cycle after first.
    logic [4:0] cnt;
    logic [3:0] pc;
    logic       load, step, finish;
    assign load   = cnt == 5'd4;
    assign step   = cnt >= 5'd5 && cnt < 5'(5 + STEPS);
    assign finish = cnt == 5'(5 + STEPS);
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            cnt  <= '0;
            pc   <= '0;
            done <= 1'b0;
        end else begin
            done <= finish && !start && !first;
            if (first)          cnt <= '0;
            else if (start)     cnt <= 5'd1;
            else if (finish)    cnt <= '0;
            else if (cnt != '0) cnt <= cnt + 1'b1;
            if (first)                    pc <= 4'd1;
            else if (pc == 4'(PREP - 1))  pc <= '0;
            else if (pc != '0)            pc <= pc + 1'b1;
        end
    end

    // e from the CFO word, with first; d = A − e; 64·|d|² and the skipped division's test.
    logic [P-1:0]        e_ph;
    logic signed [Q-1:0] e_tc, e_ts, e_re, e_im;
    logic signed [Q+1:0] d_re;                        // |d| < 2^Q
    logic [2*Q+1:0]      d2;
    logic                skip;
    assign e_ph = {cfo[P-7:0], 6'b0} + (P'(1) << (P - L - 1));
    assign e_tc = nco_cos(int'(e_ph[P-3 -: L-2]));
    assign e_ts = nco_sin(int'(e_ph[P-3 -: L-2]));
    assign d_re = (Q+2)'(AMP) - (Q+2)'(e_re);
    always_ff @(posedge clk) if (first) begin
        unique case (e_ph[P-1 -: 2])
            2'd0: begin e_re <= e_tc;  e_im <= e_ts;  end
            2'd1: begin e_re <= -e_ts; e_im <= e_tc;  end
            2'd2: begin e_re <= -e_tc; e_im <= -e_ts; end
            default: begin e_re <= e_ts; e_im <= -e_tc; end
        endcase
    end

    // The jobs' cycles: jd, je, start are their first ones, j1 … j3 those behind them.
    logic jd, je, j0, j1, j2, j3;
    assign jd = pc == 4'd1;
    assign je = pc == 4'd5;
    assign j0 = jd || je || start;
    always_ff @(posedge clk) begin
        if (!rst_n) {j1, j2, j3} <= '0;
        else        {j1, j2, j3} <= {j0, j1, j2};
    end

    // S = A·Σ₂ − Σ₁·e with A = 2^(Q−1) − 1: Σ₂ shifted, less Σ₂, less the preparation's sum.
    // Every sum and product here is a module the synthesis tool maps by itself (lib/sum_alone.sv,
    // lib/smul_alone.sv, ADR 0011).
    localparam int H2   = (SS_W + 1) / 2;             // op's low half: 16 bits
    localparam int ML_W = H2 + 1 + Q + 2;             // a low half by k
    localparam int MH_W = SS_W - H2 + Q + 2;          // a high half by k
    logic signed [N_W-1:0]  acc_re, acc_im;
    logic [SS_W-1:0]        ss_re_n, ss_im_n;
    sum_alone #(.W(SS_W), .NA(1), .NB(2)) u_ss_re
        (.a(SS_W'(s2_re) << (Q - 1)), .b({SS_W'(s2_re), acc_re[SS_W-1:0]}), .y(ss_re_n));
    sum_alone #(.W(SS_W), .NA(1), .NB(2)) u_ss_im
        (.a(SS_W'(s2_im) << (Q - 1)), .b({SS_W'(s2_im), acc_im[SS_W-1:0]}), .y(ss_im_n));

    // The operands: X and K of a job. d* = (A − e_re) + i·e_im, and d = d_re − i·e_im.
    logic signed [SS_W-1:0] op, op_b;
    logic signed [Q+1:0]    k_re, k_im;
    always_ff @(posedge clk) begin
        if (j0) begin
            op   <= jd ? SS_W'(d_re)         : je ? SS_W'(s1_re) : signed'(ss_re_n);
            op_b <= jd ? -SS_W'(e_im)        : je ? SS_W'(s1_im) : signed'(ss_im_n);
            k_re <= je ? (Q+2)'(e_re) : d_re;
            k_im <= (Q+2)'(e_im);
        end else if (j1) begin
            op   <= op_b;
            k_re <= -k_im;
            k_im <= k_re;
        end
    end

    // The four multipliers and the sums behind them.
    wire signed [H2:0]        opl = {1'b0, op[H2-1:0]};
    wire signed [SS_W-H2-1:0] oph = op[SS_W-1:H2];
    wire signed [ML_W-1:0]    p_re_lw, p_im_lw;
    wire signed [MH_W-1:0]    p_re_hw, p_im_hw;
    logic signed [ML_W-1:0]   p_re_l, p_im_l;
    logic signed [MH_W-1:0]   p_re_h, p_im_h;
    smul_alone #(.AW(H2 + 1), .BW(Q + 2))    u_p_re_l (.a(opl), .b(k_re), .y(p_re_lw));
    smul_alone #(.AW(SS_W - H2), .BW(Q + 2)) u_p_re_h (.a(oph), .b(k_re), .y(p_re_hw));
    smul_alone #(.AW(H2 + 1), .BW(Q + 2))    u_p_im_l (.a(opl), .b(k_im), .y(p_im_lw));
    smul_alone #(.AW(SS_W - H2), .BW(Q + 2)) u_p_im_h (.a(oph), .b(k_im), .y(p_im_hw));
    logic [N_W-1:0] acc_re_n, acc_im_n;
    sum_alone #(.W(N_W), .NA(3), .NB(0)) u_acc_re
        (.a({acc_re & {N_W{!j2}}, N_W'(p_re_h) << H2, N_W'(p_re_l)}), .b('0), .y(acc_re_n));
    sum_alone #(.W(N_W), .NA(3), .NB(0)) u_acc_im
        (.a({acc_im & {N_W{!j2}}, N_W'(p_im_h) << H2, N_W'(p_im_l)}), .b('0), .y(acc_im_n));
    always_ff @(posedge clk) begin
        if (j1 || j2) begin
            p_re_l <= p_re_lw;  p_re_h <= p_re_hw;
            p_im_l <= p_im_lw;  p_im_h <= p_im_hw;
        end
        if (j2 || j3) begin
            acc_re <= signed'(acc_re_n);
            acc_im <= signed'(acc_im_n);
        end
        if (je)   d2   <= acc_re[2*Q+1:0];            // |d|² < 2^(2Q)
        if (load) skip <= {d2, 8'b0} < (2*Q+10)'(AMP * AMP);
    end

    logic [DEN_W-1:0] den;
    assign den = {d2[2*Q-1:0], 6'b0};

    logic signed [X_W-1:0] q_re, q_im;
    for (genvar g = 0; g < 2; g++) begin : g_div
        logic signed [N_W-1:0] num;
        logic [N_W-1:0]        mag;
        logic                  neg, sat, ge, up;
        logic [DEN_W-1:0]      rem;
        logic [DEN_W:0]        r2;
        logic [STEPS-1:0]      lo, quo;
        logic [STEPS:0]        qr;
        logic signed [X_W-1:0] val;
        assign num = g == 0 ? acc_re : acc_im;
        assign mag = num[N_W-1] ? N_W'(-num) : N_W'(num);
        assign r2  = {rem, lo[STEPS-1]};
        assign ge  = r2 >= {1'b0, den};
        always_ff @(posedge clk) begin
            if (load) begin
                neg <= num[N_W-1];
                sat <= mag[N_W-1:STEPS] >= (N_W-STEPS)'(den);
                rem <= mag[STEPS +: DEN_W];
                lo  <= mag[STEPS-1:0];
                quo <= '0;
            end else if (step) begin
                rem <= ge ? DEN_W'(r2 - {1'b0, den}) : r2[DEN_W-1:0];
                lo  <= {lo[STEPS-2:0], 1'b0};
                quo <= {quo[STEPS-2:0], ge};
            end
        end
        // Half to even from the remainder; the sign; the ADC's range.
        assign up  = {rem, 1'b0} > {1'b0, den} || ({rem, 1'b0} == {1'b0, den} && quo[0]);
        assign qr  = {1'b0, quo} + (STEPS+1)'(up);
        always_comb begin
            if (sat || qr[STEPS]) val = neg ? {1'b1, {(X_W-1){1'b0}}} : {1'b0, {(X_W-1){1'b1}}};
            else                  val = neg ? -X_W'(qr) : X_W'(qr);
        end
        if (g == 0) begin : g_re
            assign q_re = val;
        end else begin : g_im
            assign q_im = val;
        end
    end
    always_ff @(posedge clk) begin
        if (finish && !start && !first) begin
            dc_re <= skip ? '0 : q_re;
            dc_im <= skip ? '0 : q_im;
        end
    end

`ifndef SYNTHESIS
    // The contract: start PREP cycles after first or later, and one start for a first (behind
    // it acc no longer holds Σ₁·e).
    logic prepared;
    always_ff @(posedge clk) begin
        if (!rst_n || first || start)    prepared <= 1'b0;
        else if (pc == 4'(PREP - 1))     prepared <= 1'b1;
        if (rst_n && start && (first || !prepared))
            $error("dc_estimate: start without a first %0d cycles before it", PREP);
    end
`endif

    // Bits that only feed a table address or a comparison elsewhere.
    logic unused;
    assign unused = &{1'b0, e_ph[P-L-1:0], d2[2*Q+1:2*Q], cfo[P-1:P-6]};
endmodule

`default_nettype wire
