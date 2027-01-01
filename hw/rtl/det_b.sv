// Detector B of the receiver front (R0-08c, Q22: the founder, 2026-12-20): the STF matched
// filter for the TDMA slot's search. m(n) = Σ_{i<16} conj(q_i)·x(n−15+i), q the STF's period
// in 3 bits a component (b_tap_re/b_tap_im of the package, DETECTOR_B_TAPS, ‖q‖² =
// B_TAP_ENERGY); num(n) = Σ_{p<MATCHED_PERIODS} |m(n−16p)|²; E(n) the energy of the 64 samples
// ending at n (those before the first taken as 0), detector A's S(n); fire when
// 2^THETA_B_BITS·num ≥ theta_b·B_TAP_ENERGY·E, exact, on a full window (n ≥ 63) with E > 0.
// `theta_b` (THETA_B_BITS bits, θ_B = theta_b/2^THETA_B_BITS ≤ 1) is a register the MAC
// writes (reset value THETA_B_NUM at the top); it is registered here and applies to every
// sample in stage 5 from the second clock on, so it is changed between packets with the
// search off. `search_en` comes with each sample: an event is `fire` with it set (the run is
// 1, rx_front::MATCHED_RUN). Golden model: radio_phy::rx_front_fixed::detector_b_trace_fixed.
// Gate G3: make -C hw det_b.
//
// The taps are constants: each conj(q_i)·x is a product by a constant (shifts and at most one
// add, exempt under ADR 0011), and the sixteen of a component are two sums of eight
// (lib/sum_alone.sv), added in stage 2. No multiplier but the one of m's two squares.
//
// The samples and the energy are detector A's (Q25: one history, one energy sum): w_re/w_im[k]
// = x(n−k), combinational with in_valid, and s_sum = S(n) = E(n), registered by det_a in its
// stage 2, the cycle m is in here. Both blocks take the same in_valid and the same reset.
//
// Widths at D = DET_BITS (components in [−2^(D−1), 2^(D−1)), −2^(D−1) included): a tap term
// is at most 3·2^(D−1) in magnitude (D + 2 bits signed, |q_re| + |q_im| ≤ 3 a tap); the taps' L1 norm is 20 a half and 40 in all, so a
// half-sum is below 2^(D+4) and m below 2^(D+5) a component (M_W = D + 6 signed); |m|² <
// 2·1600·2^(2D−2) < 2^(2D+10), num < 2^(2D+12); E < 2^(2D+5) with components in
// ±(2^(D−1) − 1), det_a's contract (E_W = 2D + 5 unsigned); B_TAP_ENERGY·E < 2^(2D+12). Both
// sides of the compare fit CMP_W = 2D + 13 + THETA_B_BITS bits.
//
// Stream: one sample per in_valid, two clocks apart or more (det_a asks for 7), never stalls.
// Pipeline: the tap terms and their half-sums (stage 1), m, with E beside it in det_a (2), the
// squares of m by one multiplier in two clocks and B_TAP_ENERGY·E (3), |m|² into a history of 48
// samples and num (4), the compare (5). Counted from the edge that takes the sample: m_valid 1
// edge after it, s_valid (num, E) 4, out_valid (fire, event) 5, with det_a's. The history of |m|² has no reset: a
// saturating sample counter decides what of it is used, as in the model.

`default_nettype none

module det_b
    import rx_front_rom_pkg::*;
(
    input  wire logic                       clk,
    input  wire logic                       rst_n,     // synchronous, active low
    input  wire logic                       in_valid,
    input  wire logic [STF_PERIOD-1:0][DET_BITS-1:0] w_re, // det_a's x(n), x(n−1) … x(n−15)
    input  wire logic [STF_PERIOD-1:0][DET_BITS-1:0] w_im,
    input  wire logic [2*DET_BITS+4:0]      s_sum,     // det_a's S(n), with m_valid
    input  wire logic                       search_en, // with the sample (in_valid)
    input  wire logic [THETA_B_BITS-1:0]    theta_b,   // θ_B = theta_b/2^THETA_B_BITS, quasi-static
    output logic                            m_valid,
    output logic signed [DET_BITS+5:0]      m_re,      // M_W = D + 6
    output logic signed [DET_BITS+5:0]      m_im,
    output logic                            s_valid,
    output logic [2*DET_BITS+11:0]          num,       // NUM_W = 2D + 12
    output logic [2*DET_BITS+4:0]           e,         // E_W = 2D + 5
    output logic                            out_valid,
    output logic                            fire,
    output logic                            event_o
);
    localparam int D      = DET_BITS;
    localparam int LAG    = STF_PERIOD;                // 16: the taps and the periods' spacing
    localparam int WIN    = LAG * MATCHED_PERIODS;     // 64: E's window
    localparam int TW     = D + 2;                     // a tap term
    localparam int HW     = D + 5;                     // a half-sum of eight
    localparam int M_W    = D + 6;
    localparam int SQ_W   = 2 * D + 9;                 // a square of m
    localparam int M2_W   = 2 * D + 10;
    localparam int NUM_W  = 2 * D + 12;
    localparam int E_W    = 2 * D + 5;
    localparam int K_W    = 2 * D + 12;                // B_TAP_ENERGY·E
    localparam int CMP_W  = 2 * D + 13 + THETA_B_BITS;
    if (MATCHED_PERIODS != 4 || LAG != 16 || B_TAP_ENERGY >= 128) begin : g_shape
        $error("det_b: built for four periods of 16 and ‖q‖² below 128");
    end
    // The widths below assume |q_re| + |q_im| ≤ 3 a tap and an L1 norm of at most 20 a half
    // (40 in all: SQ_W, M2_W, NUM_W and K_W rest on it).
    function automatic int tap_l1(input int lo, input int hi);
        int s = 0;
        for (int k = lo; k < hi; k++) begin
            s += (b_tap_re(k) < 0 ? -b_tap_re(k) : b_tap_re(k))
               + (b_tap_im(k) < 0 ? -b_tap_im(k) : b_tap_im(k));
        end
        return s;
    endfunction
    for (genvar k = 0; k < LAG; k++) begin : g_tap_size
        if (tap_l1(k, k + 1) > 3) begin : g_bad
            $error("det_b: a tap of more than 3 in |re| + |im| overflows TW");
        end
    end
    if (tap_l1(0, LAG / 2) > 20 || tap_l1(LAG / 2, LAG) > 20) begin : g_half_size
        $error("det_b: a half of the taps above 20 in L1 overflows the widths");
    end

    // ---- the sample counter (saturating at 63: a full window)
    logic [$clog2(WIN)-1:0] n;
    always_ff @(posedge clk) begin
        if (!rst_n)                             n <= '0;
        else if (in_valid && int'(n) < WIN - 1) n <= n + 1'b1;
    end

    // ---- stage 1: conj(q_i)·x(n−15+i) and the two half-sums a component
    // Tap i takes x(n−15+i) = w[15 − i].
    logic [LAG-1:0][HW-1:0] t_re, t_im;               // the terms, sign-extended to HW
    for (genvar i = 0; i < LAG; i++) begin : g_tap
        localparam int QR = b_tap_re(i);
        localparam int QI = b_tap_im(i);
        logic signed [TW-1:0] tr, ti;
        logic signed [D-1:0]  xr, xi;
        assign xr = signed'(w_re[LAG-1-i]);
        assign xi = signed'(w_im[LAG-1-i]);
        // Products by constants of 2 bits (and one add where both parts of q are set):
        // conj(q)·w = (QR·w_re + QI·w_im) + j(QR·w_im − QI·w_re).
        assign tr = TW'(QR) * TW'(xr) + TW'(QI) * TW'(xi);
        assign ti = TW'(QR) * TW'(xi) - TW'(QI) * TW'(xr);
        assign t_re[i] = HW'(tr);
        assign t_im[i] = HW'(ti);
    end
    logic [HW-1:0] lo_re_n, hi_re_n, lo_im_n, hi_im_n;
    sum_alone #(.W(HW), .NA(LAG/2), .NB(0)) u_lo_re (.a(t_re[LAG/2-1:0]),   .b('0), .y(lo_re_n));
    sum_alone #(.W(HW), .NA(LAG/2), .NB(0)) u_hi_re (.a(t_re[LAG-1:LAG/2]), .b('0), .y(hi_re_n));
    sum_alone #(.W(HW), .NA(LAG/2), .NB(0)) u_lo_im (.a(t_im[LAG/2-1:0]),   .b('0), .y(lo_im_n));
    sum_alone #(.W(HW), .NA(LAG/2), .NB(0)) u_hi_im (.a(t_im[LAG-1:LAG/2]), .b('0), .y(hi_im_n));

    logic [HW-1:0]   lo_re1, hi_re1, lo_im1, hi_im1;
    logic            mok1, full1, en1, v1;
    // A sample every 8 clocks at the fewest: each stage's data are taken with its valid only,
    // so that the synthesis can stop their clock in the other seven (ADR 0004).
    always_ff @(posedge clk) begin
        if (in_valid) begin
            lo_re1 <= lo_re_n;
            hi_re1 <= hi_re_n;
            lo_im1 <= lo_im_n;
            hi_im1 <= hi_im_n;
            mok1   <= int'(n) >= LAG - 1;                 // m exists from sample 15
            full1  <= int'(n) >= WIN - 1;                 // a full window
            en1    <= search_en;
        end
        if (!rst_n) v1 <= 1'b0;
        else        v1 <= in_valid;
    end

    // ---- stage 2: m (E of the same sample is det_a's s_sum, registered at the same edge)
    logic [M_W-1:0] m_re_n, m_im_n;
    sum_alone #(.W(M_W), .NA(2), .NB(0)) u_m_re
        (.a({M_W'(signed'(lo_re1)), M_W'(signed'(hi_re1))}), .b('0), .y(m_re_n));
    sum_alone #(.W(M_W), .NA(2), .NB(0)) u_m_im
        (.a({M_W'(signed'(lo_im1)), M_W'(signed'(hi_im1))}), .b('0), .y(m_im_n));
    logic full2, en2, v2;
    always_ff @(posedge clk) begin
        if (v1) begin
            m_re <= mok1 ? signed'(m_re_n) : '0;
            m_im <= mok1 ? signed'(m_im_n) : '0;
            full2 <= full1;
            en2   <= en1;
        end
        if (!rst_n) v2 <= 1'b0;
        else        v2 <= v1;
    end
    assign m_valid = v2;

    // ---- stage 3: the squares of m, the real part's first, B_TAP_ENERGY·E
    logic                    v2i;                      // the imaginary part's clock
    logic signed [M_W-1:0]   m_sq;
    logic signed [2*M_W-1:0] sq_n;
    assign m_sq = v2i ? m_im : m_re;
    smul_alone #(.AW(M_W), .BW(M_W)) u_sq (.a(m_sq), .b(m_sq), .y(sq_n));
    logic [SQ_W-1:0] sq_re3, sq_im3;
    logic [K_W-1:0]  ke3;
    logic [E_W-1:0]  e3;
    logic            nz3, full3, en3, v3;
    always_ff @(posedge clk) begin
        if (v2) begin
            sq_re3 <= SQ_W'(sq_n);
            ke3    <= K_W'(s_sum) * K_W'(B_TAP_ENERGY);      // a product by a constant (ADR 0011)
            e3     <= s_sum;
            nz3    <= s_sum != '0;
            full3  <= full2;
            en3    <= en2;
        end
        if (v2i) sq_im3 <= SQ_W'(sq_n);
        if (!rst_n) {v2i, v3} <= '0;
        else        {v2i, v3} <= {v2, v2i};
    end
    logic unused_sq;                                   // the squares' upper bits, always 0
    assign unused_sq = &{1'b0, sq_n[2*M_W-1:SQ_W]};
`ifndef SYNTHESIS
    always_ff @(posedge clk)
        if (rst_n && v2 && v2i) $error("det_b: samples too close for one multiplier");
`endif

    // ---- stage 4: |m|² into the history, num
    logic [M2_W-1:0]  m2_n;
    logic [NUM_W-1:0] num_n;
    // |m|² of the 48 samples before: three banks of 16 words. At address `at` they hold the
    // samples 16, 32 and 48 before this one, in an order that turns with `bank`; num is their
    // sum, so the order does not matter. The new word takes the oldest's place: one word's clock
    // runs a sample, where a shift register runs all 48.
    localparam int BANKS = MATCHED_PERIODS - 1;
    logic [M2_W-1:0]          dl [0:BANKS-1][0:LAG-1];
    logic [$clog2(LAG)-1:0]   at;
    logic [$clog2(BANKS)-1:0] bank;                    // the bank with the oldest word
    sum_alone #(.W(M2_W), .NA(2), .NB(0)) u_m2
        (.a({M2_W'(sq_re3), M2_W'(sq_im3)}), .b('0), .y(m2_n));
    sum_alone #(.W(NUM_W), .NA(2 + MATCHED_PERIODS - 1), .NB(0)) u_num
        (.a({NUM_W'(sq_re3), NUM_W'(sq_im3), NUM_W'(dl[0][at]), NUM_W'(dl[1][at]),
             NUM_W'(dl[2][at])}), .b('0), .y(num_n));
    logic [K_W-1:0]          ke4;
    logic                    ok4, en4, v4;
    logic [THETA_B_BITS-1:0] th4;                      // theta_b, registered once
    always_ff @(posedge clk) begin
        if (v3) begin
            dl[bank][at] <= m2_n;
            num <= full3 ? num_n : '0;
            e   <= e3;
            ke4 <= ke3;
            ok4 <= full3 && nz3;
            en4 <= en3;
            th4 <= theta_b;
        end
        if (!rst_n) begin
            at   <= '0;
            bank <= '0;
        end else if (v3) begin
            at <= at + 1'b1;                           // LAG = 16: wraps
            if (int'(at) == LAG - 1) bank <= int'(bank) == BANKS - 1 ? '0 : bank + 1'b1;
        end
        if (!rst_n) v4 <= 1'b0;
        else        v4 <= v3;
    end
    assign s_valid = v4;

    // ---- stage 5: 2^THETA_B_BITS·num ≥ theta_b·B_TAP_ENERGY·E, one sum of operands
    // (lib/sumge_alone.sv): B_TAP_ENERGY·E shifted to each bit of theta_b, gated by the bit.
    logic [THETA_B_BITS-1:0][CMP_W-1:0] rhs;
    for (genvar k = 0; k < THETA_B_BITS; k++) begin : g_th
        assign rhs[k] = th4[k] ? CMP_W'(ke4) << k : '0;
    end
    logic ge;
    sumge_alone #(.W(CMP_W), .NA(1), .NB(THETA_B_BITS)) u_ge
        (.a(CMP_W'(num) << THETA_B_BITS), .b(rhs), .y(ge));
    always_ff @(posedge clk) begin
        fire    <= ok4 && ge;
        event_o <= ok4 && ge && en4;
        if (!rst_n) out_valid <= 1'b0;
        else        out_valid <= v4;
    end
endmodule

`default_nettype wire
