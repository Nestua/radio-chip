// Detector A of the receiver front with its run counter: lag-16 autocorrelation over
// AUTOCORR_LEN products, C = Σ x(k)·conj(x(k+16)), P1 = Σ|x(k)|², P2 = Σ|x(k+16)|², fire when
// 2^THETA_SHIFT·|C|² ≥ THETA_NUM·P1·P2 (exact, no normalisation); an event when DET_RUN
// consecutive samples fire, the counter restarting after each event, on a non-firing sample and
// on `clear` (the top level's acquisition). Golden model: radio_phy::rx_front_fixed::DetFixed
// and the run counter of detector_trace_fixed / RxFrontFixed::push step 1. Gate G3:
// make -C hw det.
//
// The model adds a sample's terms from n = 16 on (x(k) exists) and subtracts the oldest from
// n = 64 on (k ≥ AUTOCORR_LEN), and may fire from n = 63 on (a full window) when P1, P2 > 0; a
// saturating sample counter reproduces exactly that, so the history needs no reset.
//
// Widths at D = DET_BITS: products < 2^(2D−1) per component, sums of 48 < 2^(2D+5): C needs
// 2D + 6 bits signed, P 2D + 5 unsigned; |C|² < 2^(4D+11), shifted by THETA_SHIFT; THETA_NUM·P1·P2
// < 2^(15 + 4D + 10). Both sides fit CMP_W = 4D + 11 + THETA_SHIFT + 1 bits.
//
// Stream: one sample per in_valid, never stalls. Pipeline: products, sums, the squares
// and P1·P2, compare and count: fire/event_o registered 4 edges after the edge that takes
// the sample. The threshold's sum, its product by the constant and the comparison are one
// sum of operands in stage 4 (lib/sumge_alone.sv): THETA_NUM·P1·P2 is P1·P2 shifted to each
// set bit of THETA_NUM.
// `clear` resets the counter after the counting of the sample in stage 4, and only on a cycle
// that stage holds a valid sample (v3): the top level asserts it on the cycle sample n is in
// stage 4 to express the model's count reset at apply_pending of sample n (step 1 first).
//
// c_valid/c_re/c_im expose C(n) of the sample in stage 2 (exact, C_W bits) for the provisional
// latch (rx_latch): C is updated at the edge that registers v2, so c_valid = v2 holds it.

`default_nettype none

module det_a
    import rx_front_rom_pkg::*;
(
    input  wire logic                     clk,
    input  wire logic                     rst_n,     // synchronous, active low
    input  wire logic                     in_valid,
    input  wire logic signed [Y_BITS-1:0] in_re,
    input  wire logic signed [Y_BITS-1:0] in_im,
    input  wire logic                     clear,
    output logic                          c_valid,
    output logic signed [2*DET_BITS+5:0]  c_re,      // C_W = 2D + 6
    output logic signed [2*DET_BITS+5:0]  c_im,
    output logic                          out_valid,
    output logic                          fire,
    output logic                          event_o
);
    localparam int D     = DET_BITS;
    localparam int LAG   = STF_PERIOD;
    localparam int LEN   = AUTOCORR_LEN;
    localparam int DEPTH = LEN + LAG;              // x(n−1) … x(n−64)
    localparam int PR_W  = 2 * D + 1;              // one complex product component
    localparam int C_W   = 2 * D + 6;
    localparam int P_W   = 2 * D + 5;
    localparam int CMP_W = 4 * D + 12 + THETA_SHIFT;
    localparam int RW    = $clog2(DET_RUN + 1);

    // ---- D-bit samples (the model's narrow(y, Y_BITS, D))
    logic signed [D-1:0] x_re, x_im;
    if (D == Y_BITS) begin : g_full
        assign x_re = in_re;
        assign x_im = in_im;
    end else begin : g_narrow
        round_sat #(.IN_W(Y_BITS), .SHIFT(Y_BITS - D), .OUT_W(D)) u_re (.in(in_re), .out(x_re));
        round_sat #(.IN_W(Y_BITS), .SHIFT(Y_BITS - D), .OUT_W(D)) u_im (.in(in_im), .out(x_im));
    end

    // ---- history and sample counter
    logic signed [D-1:0] h_re [0:DEPTH-1];
    logic signed [D-1:0] h_im [0:DEPTH-1];
    logic [$clog2(DEPTH+1)-1:0] n;                 // saturates at DEPTH
    always_ff @(posedge clk) begin
        if (in_valid) begin
            h_re[0] <= x_re;
            h_im[0] <= x_im;
            for (int i = 1; i < DEPTH; i++) begin
                h_re[i] <= h_re[i-1];
                h_im[i] <= h_im[i-1];
            end
        end
        if (!rst_n)                          n <= '0;
        else if (in_valid && int'(n) < DEPTH) n <= n + 1'b1;
    end

    // x(k) = x(n−16), x(old) = x(n−64), x(old+16) = x(n−48)
    logic signed [D-1:0] k_re, k_im, o_re, o_im, q_re, q_im;
    assign k_re = h_re[LAG-1];
    assign k_im = h_im[LAG-1];
    assign o_re = h_re[DEPTH-1];
    assign o_im = h_im[DEPTH-1];
    assign q_re = h_re[DEPTH-LAG-1];
    assign q_im = h_im[DEPTH-LAG-1];

    // Each product in a module of its own (lib/smul_alone.sv, ADR 0011): D x D signed, exact
    // in 2D bits, sign-extended where they are summed.
    logic signed [2*D-1:0] m_kr_xr, m_ki_xi, m_ki_xr, m_kr_xi, m_or_qr, m_oi_qi, m_oi_qr, m_or_qi,
                           m_kr_kr, m_ki_ki, m_xr_xr, m_xi_xi, m_or_or, m_oi_oi, m_qr_qr, m_qi_qi;
    smul_alone #(.AW(D), .BW(D)) u_m_kr_xr (.a(k_re), .b(x_re), .y(m_kr_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_ki_xi (.a(k_im), .b(x_im), .y(m_ki_xi));
    smul_alone #(.AW(D), .BW(D)) u_m_ki_xr (.a(k_im), .b(x_re), .y(m_ki_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_kr_xi (.a(k_re), .b(x_im), .y(m_kr_xi));
    smul_alone #(.AW(D), .BW(D)) u_m_or_qr (.a(o_re), .b(q_re), .y(m_or_qr));
    smul_alone #(.AW(D), .BW(D)) u_m_oi_qi (.a(o_im), .b(q_im), .y(m_oi_qi));
    smul_alone #(.AW(D), .BW(D)) u_m_oi_qr (.a(o_im), .b(q_re), .y(m_oi_qr));
    smul_alone #(.AW(D), .BW(D)) u_m_or_qi (.a(o_re), .b(q_im), .y(m_or_qi));
    smul_alone #(.AW(D), .BW(D)) u_m_kr_kr (.a(k_re), .b(k_re), .y(m_kr_kr));
    smul_alone #(.AW(D), .BW(D)) u_m_ki_ki (.a(k_im), .b(k_im), .y(m_ki_ki));
    smul_alone #(.AW(D), .BW(D)) u_m_xr_xr (.a(x_re), .b(x_re), .y(m_xr_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_xi_xi (.a(x_im), .b(x_im), .y(m_xi_xi));
    smul_alone #(.AW(D), .BW(D)) u_m_or_or (.a(o_re), .b(o_re), .y(m_or_or));
    smul_alone #(.AW(D), .BW(D)) u_m_oi_oi (.a(o_im), .b(o_im), .y(m_oi_oi));
    smul_alone #(.AW(D), .BW(D)) u_m_qr_qr (.a(q_re), .b(q_re), .y(m_qr_qr));
    smul_alone #(.AW(D), .BW(D)) u_m_qi_qi (.a(q_im), .b(q_im), .y(m_qi_qi));

    // ---- stage 1: products, add/subtract/full-window flags
    logic signed [PR_W:0]  a_re1, a_im1, s_re1, s_im1;   // x(k)·conj(x(n)), x(old)·conj(x(old+16))
    logic [PR_W-1:0]       ak1, an1, so1, sq1;          // |x(k)|², |x(n)|², |x(old)|², |x(old+16)|²
    logic                  add1, sub1, full1, v1;
    always_ff @(posedge clk) begin
        a_re1 <= (PR_W+1)'(m_kr_xr) + (PR_W+1)'(m_ki_xi);
        a_im1 <= (PR_W+1)'(m_ki_xr) - (PR_W+1)'(m_kr_xi);
        s_re1 <= (PR_W+1)'(m_or_qr) + (PR_W+1)'(m_oi_qi);
        s_im1 <= (PR_W+1)'(m_oi_qr) - (PR_W+1)'(m_or_qi);
        ak1   <= PR_W'(m_kr_kr) + PR_W'(m_ki_ki);
        an1   <= PR_W'(m_xr_xr) + PR_W'(m_xi_xi);
        so1   <= PR_W'(m_or_or) + PR_W'(m_oi_oi);
        sq1   <= PR_W'(m_qr_qr) + PR_W'(m_qi_qi);
        add1  <= int'(n) >= LAG;
        sub1  <= int'(n) >= DEPTH;
        full1 <= int'(n) >= DEPTH - 1;
        if (!rst_n) v1 <= 1'b0;
        else        v1 <= in_valid;
    end

    // ---- stage 2: running sums
    logic [P_W-1:0]        p1, p2;
    logic                  full2, v2;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            c_re <= '0;
            c_im <= '0;
            p1   <= '0;
            p2   <= '0;
        end else if (v1 && add1) begin
            c_re <= c_re + C_W'(a_re1) - (sub1 ? C_W'(s_re1) : '0);
            c_im <= c_im + C_W'(a_im1) - (sub1 ? C_W'(s_im1) : '0);
            p1   <= p1 + P_W'(ak1) - (sub1 ? P_W'(so1) : '0);
            p2   <= p2 + P_W'(an1) - (sub1 ? P_W'(sq1) : '0);
        end
        full2 <= full1;
        if (!rst_n) v2 <= 1'b0;
        else        v2 <= v1;
    end
    assign c_valid = v2;

    // ---- stage 3: the squares and P1·P2
    logic             ok3, v3;
    // Natural widths: squares 2·C_W signed (never negative), P1·P2 2·P_W unsigned; extended
    // to CMP_W only for the shifts and the compare of stage 4.
    localparam int SQ_W = 2 * C_W;
    localparam int PP_W = 2 * P_W;
    // Each in a module of its own (lib/smul_alone.sv, mul_alone.sv; ADR 0011), exact.
    logic signed [SQ_W-1:0] sq_re, sq_im;
    logic [PP_W-1:0]        pp;
    smul_alone #(.AW(C_W), .BW(C_W)) u_sq_re (.a(c_re), .b(c_re), .y(sq_re));
    smul_alone #(.AW(C_W), .BW(C_W)) u_sq_im (.a(c_im), .b(c_im), .y(sq_im));
    mul_alone  #(.AW(P_W), .BW(P_W)) u_pp    (.a(p1), .b(p2), .y(pp));
    logic [SQ_W-1:0]        sq_re3, sq_im3;
    logic [PP_W-1:0]        pp3;
    always_ff @(posedge clk) begin
        sq_re3 <= unsigned'(sq_re);
        sq_im3 <= unsigned'(sq_im);
        pp3    <= pp;
        ok3  <= full2 && p1 != '0 && p2 != '0;
        if (!rst_n) v3 <= 1'b0;
        else        v3 <= v2;
    end

    // ---- stage 4: compare and run counter
    logic          f4;
    logic [RW-1:0] count;
    // 2^THETA_SHIFT·(sq_re + sq_im) ≥ THETA_NUM·P1·P2, the right side as one operand a set
    // bit of THETA_NUM: only those are operands (a zero operand is not free behind a kept
    // module's ports; silicon_probe.md, 2026-11-30).
    localparam int TN_W = $clog2(THETA_NUM + 1);
    localparam int TN_N = $countones(THETA_NUM);
    if (THETA_NUM <= 0 || PP_W + TN_W > CMP_W || SQ_W + THETA_SHIFT > CMP_W) begin : g_th_width
        $error("det_a: the threshold's operands do not fit CMP_W");
    end
    // The position of the k-th set bit of THETA_NUM, from bit 0.
    function automatic int th_bit(input int k);
        int seen = 0;
        th_bit = 0;
        for (int i = 0; i < TN_W; i++) begin
            if (((THETA_NUM >> i) & 1) != 0) begin
                if (seen == k) th_bit = i;
                seen++;
            end
        end
    endfunction
    // The shifts must add up to the constant (elaboration stops otherwise).
    function automatic int th_sum();
        th_sum = 0;
        for (int k = 0; k < TN_N; k++) th_sum += 1 << th_bit(k);
    endfunction
    if (th_sum() != THETA_NUM) begin : g_th_sum
        $error("det_a: the threshold's shifts do not add up to THETA_NUM");
    end
    logic [1:0][CMP_W-1:0]      th_a;
    logic [TN_N-1:0][CMP_W-1:0] th_b;
    logic                       ge4;
    assign th_a[0] = CMP_W'(sq_re3) << THETA_SHIFT;
    assign th_a[1] = CMP_W'(sq_im3) << THETA_SHIFT;
    for (genvar gk = 0; gk < TN_N; gk++) begin : g_th
        assign th_b[gk] = CMP_W'(pp3) << th_bit(gk);
    end
    sumge_alone #(.W(CMP_W), .NA(2), .NB(TN_N)) u_ge (.a(th_a), .b(th_b), .y(ge4));
    assign f4 = ok3 && ge4;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            count   <= '0;
            fire    <= 1'b0;
            event_o <= 1'b0;
        end else if (v3) begin
            fire    <= f4;
            event_o <= f4 && int'(count) + 1 >= DET_RUN;
            if (clear || !f4 || int'(count) + 1 >= DET_RUN) count <= '0;
            else                                          count <= count + 1'b1;
        end
        if (!rst_n) out_valid <= 1'b0;
        else        out_valid <= v3;
    end
endmodule

`default_nettype wire
