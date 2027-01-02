// Detector A of the receiver front with its run counter: lag-16 autocorrelation over
// AUTOCORR_LEN products, C = Σ x(k)·conj(x(k+16)), P1 = Σ|x(k)|², P2 = Σ|x(k+16)|², fire when
// 2^THETA_SHIFT·|C|² ≥ theta·P1·P2 (exact, no normalisation); the energy rise (R0-08c)
// when S(n)·2^(RHO_SHIFT+1) ≥ RHO_NUM·(S(n−80) + S(n−144)), S(n) the power of the last 64
// samples (the samples before the first 0); an event when DET_RUN consecutive samples fire
// with the rise met or waived (RISE_WAIVER samples after an event), the counter restarting
// after each event, on a sample that does not count and on `clear` (the top level's
// acquisition, which also ends the waiver). Q18 (the founder, 2026-12-20): the threshold
// `theta` (θ² = theta/2^THETA_SHIFT, THETA_BITS bits) is an input, a register the MAC writes
// (reset value THETA_NUM at the top); it is registered here once and applies to every sample
// in stage 4 from the second clock on, so it is changed between packets (with the search
// off). `search_en` comes with each sample (in_valid) and travels with it: a sample taken
// with it low does not count for the run (no event), as one that does not fire; C, P, fire,
// rise and the waiver go on. Golden model: radio_phy::rx_front_fixed::DetFixed
// and the run counter of detector_trace_fixed / RxFrontFixed::push step 1. Gates G3:
// make -C hw det (behind the DC blocker), det_y (alone, the sums at full scale, the rise over
// its range), det_ge (the threshold over any operands); `clear` in make -C hw latch.
//
// What leaves the windows is not computed again: x(n−64)·conj(x(n−48)) is the product sample
// n−48 brought in, |x(n−16)|², |x(n−48)|² and |x(n−64)|² are the powers of those samples. The products and
// the powers of the last 64 samples are kept in a memory, so
// the samples themselves are kept for one lag only. |x(n−16)|² alone comes from
// 16 words of registers (e16), read with sample n at the input: sample m's word is written the
// clock after m is taken, when the read is at m+1's place or a later one.
//
// The rise's sums: S(n) = S(n−1) + |x(n)|² − |x(n−64)|², the two terms P2 adds and P1
// subtracts (stage 1); the reference window y(n−207) … y(n−80) is S(n−80) + S(n−144), the S
// of earlier samples kept in the same memory, each taken as 0 before its sample exists (a
// saturating count, so the memory needs no reset). With components in ±(2^(D−1) − 1) — what
// dc_block gives, which never reaches −2^(D−1) — S < 64·2^(2D−1) = 2^(2D+5): P_W bits; a
// driver of det_a alone must keep that (−4096 in both components for 64 samples is 2^31).
//
// One memory (lib/ram_1w1r.sv, 512 words of P_W bits, one macro) holds all three windows: a
// sample comes once in 8 clocks at the fewest (ADR 0008), and in them the block writes
// four words, sample n's, and reads six, sample n+1's, all of samples n−47 or older. Clock 1 is
// the one after the edge that takes sample n (stage 1), a word read in clock k is in its register
// from clock k + 2 on, and there until sample n+1 is past the stage that uses it. So the block
// itself needs 7 clocks a sample; a sample sooner stops the simulation.
//   clock    1      2      3      4      5     6
//   write    C re   C im   |x|²   S                      of n
//   read     C re   C im   |x|²   |x|²   S     S         of n−47, n−47, n−47, n−63, n−79, n−143
//   words    0–63 C re, 64–127 C im, 128–191 |x|², 256–511 S, by the sample's number
//
// The model adds a sample's terms from n = 16 on (x(k) exists) and subtracts the oldest from
// n = 64 on (k ≥ AUTOCORR_LEN), and may fire from n = 63 on (a full window) when P1, P2 > 0; a
// saturating sample counter reproduces exactly that, so the history needs no reset.
//
// Widths at D = DET_BITS: products < 2^(2D−1) per component, sums of 48 < 2^(2D+5): C needs
// 2D + 6 bits signed, P 2D + 5 unsigned; |C|² < 2^(4D+11), shifted by THETA_SHIFT; theta·P1·P2
// < 2^(THETA_BITS + 4D + 10). Both sides fit CMP_W = 4D + 11 + THETA_SHIFT + 1 bits.
//
// Stream: one sample per in_valid, 7 clocks or more after the last, never stalls. Pipeline: products, sums, the squares
// and P1·P2 (two clocks), compare, count: fire/event_o registered 6 edges after the edge that takes
// the sample. The threshold's sum, its product by the constant and the comparison are one
// sum of operands in stage 4 (lib/sumge_alone.sv): theta·P1·P2 is P1·P2 shifted to each
// bit of theta, gated by the bit (Q18; before, to each set bit of a constant), and each square of C is three half-width products of stage 3
// (c = hi·2^H + lo: hi², lo² and hi·lo), summed there too, since a full-width square a
// cycle was the front's least margin (silicon_probe.md, 2026-11-30). P1·P2 is likewise two
// products of stage 3, P1 by each half of P2 (2026-12-07). Stage 3 takes two clocks (v2, v3)
// on one set of multipliers: the real part's three products and P1 by P2's lower half, then the
// imaginary part's and the upper half (2026-12-31).
// `clear` is taken with the sample in the second clock of stage 3, and only there (v3, three
// cycles after the one the sample is at the input): the top level asserts it on that cycle of
// sample n, and the counter is reset after the counting of that sample in stage 5, to express the model's count reset at
// apply_pending of sample n (step 1 first). Neither the fifth stage (Q15) nor the
// second clock of stage 3 moved this cycle.
//
// Detector B (det_b, Q25) takes the samples and the energy from here, having no history of its
// own: w_re/w_im[k] = x(n−k) for k < STF_PERIOD, combinational with the sample at the input
// (w[0] is it), and s_sum = S(n), registered with c_valid.
//
// The products are made once a sample: x(n) appears at the input with in_valid, so x(n−16) is
// put into a register of its own at the edge that brings x(n) (in_next, a cycle ahead of
// in_valid). Read straight from the history it would change a cycle after x(n), at the shift,
// and the four products of the pair would switch twice.
//
// c_valid/c_re/c_im expose C(n) of the sample in stage 2 (exact, C_W bits) for the provisional
// latch (rx_latch): C is updated at the edge that registers v2, so c_valid = v2 holds it.

`default_nettype none

module det_a
    import rx_front_rom_pkg::*;
(
    input  wire logic                     clk,
    input  wire logic                     rst_n,     // synchronous, active low
    input  wire logic                     in_next,   // in_valid of the next cycle
    input  wire logic                     in_valid,
    input  wire logic signed [Y_BITS-1:0] in_re,
    input  wire logic signed [Y_BITS-1:0] in_im,
    input  wire logic                     clear,
    input  wire logic                     search_en, // with the sample (in_valid)
    input  wire logic [THETA_BITS-1:0]    theta,     // θ² = theta/2^THETA_SHIFT, quasi-static
    output logic                          c_valid,
    output logic signed [2*DET_BITS+5:0]  c_re,      // C_W = 2D + 6
    output logic signed [2*DET_BITS+5:0]  c_im,
    output logic [STF_PERIOD-1:0][DET_BITS-1:0] w_re, // x(n), x(n−1) … x(n−15), for det_b
    output logic [STF_PERIOD-1:0][DET_BITS-1:0] w_im,
    output logic [2*DET_BITS+4:0]         s_sum,     // S(n), with c_valid (P_W = 2D + 5)
    output logic                          out_valid,
    output logic                          fire,
    output logic                          rise,
    output logic                          event_o
);
    localparam int D     = DET_BITS;
    localparam int LAG   = STF_PERIOD;
    localparam int LEN   = AUTOCORR_LEN;
    localparam int DEPTH = LEN + LAG;              // the samples the windows span: 64
    localparam int DA    = $clog2(DEPTH);
    localparam int PR_W  = 2 * D + 1;              // one complex product component
    localparam int E_W   = 2 * D;                  // |x|², at most 2^(2D−1)
    localparam int C_W   = 2 * D + 6;
    localparam int P_W   = 2 * D + 5;
    localparam int CMP_W = 4 * D + 12 + THETA_SHIFT;
    localparam int RW    = $clog2(DET_RUN + 1);
    localparam int SPAN  = RISE_SHORT + RISE_GAP + RISE_LONG;
    localparam int RA    = 8;                      // the S window's address bits: 256 ≥ SPAN − RISE_SHORT + 1
    localparam int MA    = RA + 1;                 // the memory's: S in its upper half
    localparam int WV_W  = $clog2(RISE_WAIVER);
    if (RISE_SHORT != DEPTH || RISE_LONG != 2 * RISE_SHORT || (1 << RA) <= SPAN - RISE_SHORT
        || RHO_NUM <= 0 || (1 << DA) != DEPTH) begin : g_rise_shape
        $error("det_a: the rise's windows are built for 64 + 16 + 128 and a positive RHO_NUM");
    end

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
    logic signed [D-1:0] h_re [0:LAG-1];           // x(n−1) … x(n−16)
    logic signed [D-1:0] h_im [0:LAG-1];
    logic [$clog2(DEPTH+1)-1:0] n;                 // saturates at DEPTH
    always_ff @(posedge clk) begin
        if (in_valid) begin
            h_re[0] <= x_re;
            h_im[0] <= x_im;
            for (int i = 1; i < LAG; i++) begin
                h_re[i] <= h_re[i-1];
                h_im[i] <= h_im[i-1];
            end
        end
        if (!rst_n)                          n <= '0;
        else if (in_valid && int'(n) < DEPTH) n <= n + 1'b1;
    end
    // The rise's sample index (wrapping, the memory's address) and count (saturating).
    logic [RA-1:0]                    ni;
    logic [$clog2(SPAN+1)-1:0]        nr;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            ni <= '0;
            nr <= '0;
        end else if (in_valid) begin
            ni <= ni + 1'b1;
            if (int'(nr) < SPAN) nr <= nr + 1'b1;
        end
    end

    // x(k) = x(n−16)
    assign w_re[0] = x_re;
    assign w_im[0] = x_im;
    for (genvar i = 1; i < LAG; i++) begin : g_w
        assign w_re[i] = h_re[i-1];
        assign w_im[i] = h_im[i-1];
    end

    logic signed [D-1:0] k_re, k_im;
    always_ff @(posedge clk) begin
        if (in_next) begin                         // at a shift the history is one sample behind
            // in_valid ? h[LAG-2] : h[LAG-1], as gates: written as a choice, the synthesis shares it
            // with the last history word's own hold and leaves that word without a clock gate
            k_re <= (h_re[LAG-2] & {D{in_valid}}) | (h_re[LAG-1] & {D{!in_valid}});
            k_im <= (h_im[LAG-2] & {D{in_valid}}) | (h_im[LAG-1] & {D{!in_valid}});
        end
    end
`ifndef SYNTHESIS
    logic next_q;
    always_ff @(posedge clk) begin
        next_q <= in_next;
        if (rst_n && in_valid && !next_q) $error("det_a: a sample without in_next before it");
        if (rst_n && in_valid && |slot) $error("det_a: a sample too soon after the last");
    end
`endif

    // Each product in a module of its own (lib/smul_alone.sv, ADR 0011): D x D signed, exact
    // in 2D bits, sign-extended where they are summed.
    logic signed [2*D-1:0] m_kr_xr, m_ki_xi, m_ki_xr, m_kr_xi,
                           m_xr_xr, m_xi_xi;
    smul_alone #(.AW(D), .BW(D)) u_m_kr_xr (.a(k_re), .b(x_re), .y(m_kr_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_ki_xi (.a(k_im), .b(x_im), .y(m_ki_xi));
    smul_alone #(.AW(D), .BW(D)) u_m_ki_xr (.a(k_im), .b(x_re), .y(m_ki_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_kr_xi (.a(k_re), .b(x_im), .y(m_kr_xi));
    smul_alone #(.AW(D), .BW(D)) u_m_xr_xr (.a(x_re), .b(x_re), .y(m_xr_xr));
    smul_alone #(.AW(D), .BW(D)) u_m_xi_xi (.a(x_im), .b(x_im), .y(m_xi_xi));

    // ---- stage 1: products, add/subtract/full-window flags
    logic signed [2*D-1:0] rr1, ii1, ir1, ri1;     // x(k)·conj(x(n)) = rr1 + ii1 + j·(ir1 − ri1)
    logic signed [2*D-1:0] xr1, xi1;               // |x(n)|² = xr1 + xi1
    logic [PR_W-1:0]       ak1;                    // |x(k)|²
    logic                  add1, sub1, full1, v1;
    logic                  en1, en2, en3;         // search_en with the sample (stages 1–3)
    logic [RA-1:0]         i1;                     // the sample's index
    // The products are registered as they are: dc_block's output, a wire across the front, a
    // product and its pair's sum in one clock were 0.08 to 1.03 ns late behind the clock tree in
    // five of five layouts of the receiver whole (silicon_probe.md, 2026-12-31). Stage 2's sums take both products of a pair; the
    // pair's own sum is made behind the registers, for the memory and e16 alone, in a module
    // (lib/sum_alone.sv, ADR 0011).
    logic [PR_W-1:0] a_re1, a_im1, an1;
    sum_alone #(.W(PR_W), .NA(2), .NB(0)) u_a_re1
        (.a({PR_W'(rr1), PR_W'(ii1)}), .b('0), .y(a_re1));
    sum_alone #(.W(PR_W), .NA(1), .NB(1)) u_a_im1
        (.a(PR_W'(ir1)), .b(PR_W'(ri1)), .y(a_im1));
    sum_alone #(.W(PR_W), .NA(2), .NB(0)) u_an1
        (.a({PR_W'(xr1), PR_W'(xi1)}), .b('0), .y(an1));
    logic [E_W-1:0]    e16 [0:LAG-1];              // |x|² of the last 16, by the number mod 16 (registers)
    // A sample every 8 clocks at the fewest: each stage's data are taken with its valid only,
    // so that the synthesis can stop their clock in the other seven (ADR 0004).
    always_ff @(posedge clk) begin
        if (in_valid) begin
            rr1   <= m_kr_xr;
            ii1   <= m_ki_xi;
            ir1   <= m_ki_xr;
            ri1   <= m_kr_xi;
            xr1   <= m_xr_xr;
            xi1   <= m_xi_xi;
            ak1   <= PR_W'(e16[ni[$clog2(LAG)-1:0]]);  // sample n−16's, its place taken by n's
            add1  <= int'(n) >= LAG;
            sub1  <= int'(n) >= DEPTH;
            full1 <= int'(n) >= DEPTH - 1;
            i1    <= ni;
            en1   <= search_en;
        end
        if (v1) e16[i1[$clog2(LAG)-1:0]] <= an1[E_W-1:0];
        if (!rst_n) v1 <= 1'b0;
        else        v1 <= in_valid;
    end

    // ---- the windows' memory: the schedule is in the header. A product is within ±2^(2D−1),
    // 2D + 1 bits; a power 2D; S P_W.
    logic [6:1]             slot;                   // the header's clocks 1 to 6 (v1, v2 and on)
    logic [6:3]             slot_q;
    logic [7:2]             got;                    // the word read the clock before is out
    assign slot = {slot_q, v2, v1};
    logic                   m_we, m_re;
    logic [MA-1:0]          m_wa, m_ra;
    logic [P_W-1:0]         m_wd, m_rd;
    logic signed [PR_W-1:0] s_re1, s_im1;           // the product of sample n−48
    logic [E_W-1:0]         sq1, so1;               // |x(n−48)|², |x(n−64)|²
    logic [P_W-1:0]         l80, l144;              // S(n−80), S(n−144), 0 before them
    logic [DA-1:0]          n48;                    // sample n+1−48, by the number mod 64
    logic [RA-1:0]          n1;                     // sample n+1
    assign n1  = i1 + 1'b1;
    assign n48 = n1[DA-1:0] - DA'(LEN);
    assign m_we = |slot[4:1];
    assign m_re = |slot;
    always_comb begin
        case (1'b1)
            slot[1]: begin m_wa = {3'b000, i1[DA-1:0]}; m_wd = P_W'(a_re1); end
            slot[2]: begin m_wa = {3'b001, i1[DA-1:0]}; m_wd = P_W'(a_im1); end
            slot[3]: begin m_wa = {3'b010, i1[DA-1:0]}; m_wd = P_W'(an1); end
            default: begin m_wa = {1'b1, i1};           m_wd = s_sum; end
        endcase
        case (1'b1)
            slot[1]: m_ra = {3'b000, n48};
            slot[2]: m_ra = {3'b001, n48};
            slot[3]: m_ra = {3'b010, n48};
            slot[4]: m_ra = {3'b010, n1[DA-1:0]};
            slot[5]: m_ra = {1'b1, n1 - RA'(RISE_SHORT + RISE_GAP)};
            default: m_ra = {1'b1, n1 - RA'(SPAN - RISE_SHORT)};
        endcase
    end
    ram_1w1r #(.W(P_W), .DEPTH(1 << MA)) u_mem (
        .clk, .we(m_we), .waddr(m_wa), .wdata(m_wd), .re(m_re), .raddr(m_ra), .rdata(m_rd)
    );
    always_ff @(posedge clk) begin
        if (got[2]) s_re1 <= signed'(m_rd[PR_W-1:0]);
        if (got[3]) s_im1 <= signed'(m_rd[PR_W-1:0]);
        if (got[4]) sq1   <= m_rd[E_W-1:0];
        if (got[5]) so1   <= m_rd[E_W-1:0];
        // nr counts sample n by now: at least 80 (144) samples stand before n+1
        if (!rst_n)      l80 <= '0;                 // the first sample has none read for it
        else if (got[6]) l80 <= int'(nr) >= RISE_SHORT + RISE_GAP ? m_rd : '0;
        if (!rst_n)      l144 <= '0;
        else if (got[7]) l144 <= int'(nr) >= SPAN - RISE_SHORT ? m_rd : '0;
        if (!rst_n) begin
            slot_q <= '0;
            got    <= '0;
        end else begin
            slot_q <= slot[5:2];
            got    <= slot;
        end
    end

    // ---- stage 2: running sums
    // Each sum, the term entering and the term leaving, in a module of its own
    // (lib/sum_alone.sv; ADR 0011): in the receiver whole the flow's repair put 41 buffers
    // in series into c_re's sum left in the body (silicon_probe.md, 2026-12-01).
    logic [P_W-1:0]        p1, p2;
    logic                  full2, v2;
    logic [C_W-1:0]        c_re_n, c_im_n;
    logic [P_W-1:0]        p1_n, p2_n;
    sum_alone #(.W(C_W), .NA(3), .NB(1)) u_c_re
        (.a({C_W'(rr1), C_W'(ii1), unsigned'(c_re)}), .b(sub1 ? C_W'(s_re1) : '0), .y(c_re_n));
    sum_alone #(.W(C_W), .NA(2), .NB(2)) u_c_im
        (.a({C_W'(ir1), unsigned'(c_im)}), .b({C_W'(ri1), sub1 ? C_W'(s_im1) : C_W'(0)}), .y(c_im_n));
    sum_alone #(.W(P_W), .NA(2), .NB(1)) u_p1
        (.a({P_W'(ak1), p1}), .b(sub1 ? P_W'(so1) : '0), .y(p1_n));
    sum_alone #(.W(P_W), .NA(3), .NB(1)) u_p2
        (.a({P_W'(xr1), P_W'(xi1), p2}), .b(sub1 ? P_W'(sq1) : '0), .y(p2_n));
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            c_re <= '0;
            c_im <= '0;
            p1   <= '0;
            p2   <= '0;
        end else if (v1 && add1) begin
            c_re <= signed'(c_re_n);
            c_im <= signed'(c_im_n);
            p1   <= p1_n;
            p2   <= p2_n;
        end
        if (v1) begin
            full2 <= full1;
            en2   <= en1;
        end
        if (!rst_n) v2 <= 1'b0;
        else        v2 <= v1;
    end
    assign c_valid = v2;

    // ---- the rise's running sum S (from the first sample)
    logic [P_W-1:0]  s_sum_n;
    sum_alone #(.W(P_W), .NA(3), .NB(1)) u_s_sum
        (.a({P_W'(xr1), P_W'(xi1), s_sum}), .b(sub1 ? P_W'(so1) : '0), .y(s_sum_n));
    always_ff @(posedge clk) begin
        if (!rst_n)  s_sum <= '0;
        else if (v1) s_sum <= s_sum_n;
    end

    // ---- stage 3: the squares and P1·P2
    logic             ok3, v3, v3b, clr3;                // v3: the first halves are in, v3b: both
    logic [THETA_BITS-1:0] th3;                    // theta, registered once
    // Natural widths: squares 2·C_W (never negative), P1·P2 2·P_W unsigned (PP_W, the bound
    // of its two parts together); extended to CMP_W only for the shifts and the compare of
    // stage 4.
    // A square is not made whole here: with c = hi·2^H + lo (hi the upper half, signed; lo
    // the lower, unsigned), c² = hi²·2^(2H) + lo² + hi·lo·2^(H+1). hi² and lo² do not overlap
    // and are one word, {hi², lo²}; hi·lo is signed, below 2^(C_W−1) in magnitude, and is
    // kept as hi·lo + 2^(C_W−1) (its sign bit inverted), unsigned, the two offsets being the
    // constant SQ_K of stage 4.
    localparam int SQ_W = 2 * C_W;
    localparam int PP_W = 2 * P_W;
    localparam int H    = C_W / 2;
    if (C_W != 2 * H) begin : g_c_even
        $error("det_a: C_W must be even for the squares' halves");
    end
    // The two components, and the two halves of P2 below, go through one set of multipliers
    // in two clocks (v2, v3): a sample comes once in 7 at the fewest, and c, p1 and p2 hold.
    // Each in a module of its own (lib/smul_alone.sv, mul_alone.sv; ADR 0011), exact.
    // Each clock's operand stands in a register of its own (cx, px), loaded a clock ahead: the
    // choice by v3 before the multipliers was the whole's slowest path at 65 % of its core
    // (silicon_probe.md, 2027-01-02). They hold after the second clock, so the multipliers'
    // inputs change twice a sample and not three times.
    logic [C_W-1:0]         cx;                    // the component of this clock
    logic signed [H-1:0]    ch;
    logic [H-1:0]           cl;
    logic signed [2*H-1:0]  hh;                    // hi², never negative
    logic [2*H-1:0]         ll;                    // lo²
    logic signed [C_W:0]    hl;                    // hi·lo
    // P1·P2 is not made whole either: with P2 = hi·2^PL + lo it is P1·lo + P1·hi·2^PL,
    // two products of P_W bits by half of them, each an operand of stage 4's sum a set bit
    // of THETA_NUM. Whole (31 by 31 bits) it was the block's worst path alone and the
    // whole receiver's in one seed (silicon_probe.md, 2026-12-07).
    localparam int PL = (P_W + 1) / 2;
    localparam int PH = P_W - PL;
    logic [PL-1:0]          px;                    // the half of P2 of this clock
    logic [P_W+PL-1:0]      pp;                    // P1 · that half
    assign ch = cx[C_W-1:H];
    assign cl = cx[H-1:0];
    always_ff @(posedge clk) begin
        if (v1) begin                              // for v2: what c_re and p2 take in this clock
            cx <= add1 ? c_re_n : unsigned'(c_re);
            px <= add1 ? p2_n[PL-1:0] : p2[PL-1:0];
        end else if (v2) begin                     // for v3
            cx <= unsigned'(c_im);
            px <= PL'(p2[P_W-1:PL]);
        end
    end
    smul_alone #(.AW(H), .BW(H))     u_hh (.a(ch), .b(ch), .y(hh));
    mul_alone  #(.AW(H), .BW(H))     u_ll (.a(cl), .b(cl), .y(ll));
    smul_alone #(.AW(H), .BW(H + 1)) u_hl (.a(ch), .b(signed'({1'b0, cl})), .y(hl));
    mul_alone  #(.AW(P_W), .BW(PL))  u_pp (.a(p1), .b(px), .y(pp));
    logic [SQ_W-1:0]        sqd_re3, sqd_im3;      // {hi², lo²}
    logic [C_W-1:0]         sqx_re3, sqx_im3;      // hi·lo + 2^(C_W−1)
    logic [P_W+PL-1:0]      ppl3;
    logic [P_W+PH-1:0]      pph3;
    logic                   unused_hl;             // hi·lo's upper sign bit, a copy; pp's of the short half
    assign unused_hl = &{1'b0, hl[C_W], pp[P_W+PL-1:P_W+PH]};
    always_ff @(posedge clk) begin
        if (v2) begin
            sqd_re3 <= {unsigned'(hh), ll};
            sqx_re3 <= {!hl[C_W-1], hl[C_W-2:0]};
            ppl3    <= pp;
            ok3  <= full2 && p1 != '0 && p2 != '0;
            en3  <= en2;
            th3  <= theta;
        end
        if (v3) begin
            sqd_im3 <= {unsigned'(hh), ll};
            sqx_im3 <= {!hl[C_W-1], hl[C_W-2:0]};
            pph3    <= pp[P_W+PH-1:0];
            clr3    <= clear;
        end
        if (!rst_n) begin
            v3  <= 1'b0;
            v3b <= 1'b0;
        end else begin
            v3  <= v2;
            v3b <= v3;
        end
    end

    // ---- stage 4: compare and run counter
    logic          f4;
    logic [RW-1:0] count;
    // 2^THETA_SHIFT·(sq_re + sq_im) ≥ theta·P1·P2, the right side as two operands (the
    // parts of P1·P2) a bit of theta, each gated by its bit (Q18). The left side is the
    // squares' parts of stage 3, their offsets (2^(C_W−1) each, at the cross term's shift) the
    // constant SQ_K on the right.
    localparam int             XS   = H + 1 + THETA_SHIFT;              // the cross term's shift
    localparam logic [CMP_W-1:0] SQ_K = CMP_W'(1) << (C_W + XS);        // 2 · 2^(C_W−1) · 2^XS
    if (PP_W + THETA_BITS > CMP_W || SQ_W + THETA_SHIFT > CMP_W
        || C_W + XS + 1 > CMP_W) begin : g_th_width
        $error("det_a: the threshold's operands do not fit CMP_W");
    end
    logic [3:0][CMP_W-1:0]            th_a;
    logic [2*THETA_BITS-1:0][CMP_W-1:0] th_b;
    logic                             ge4;
    assign th_a[0] = CMP_W'(sqd_re3) << THETA_SHIFT;
    assign th_a[1] = CMP_W'(sqd_im3) << THETA_SHIFT;
    assign th_a[2] = CMP_W'(sqx_re3) << XS;
    assign th_a[3] = CMP_W'(sqx_im3) << XS;
    for (genvar gk = 0; gk < THETA_BITS; gk++) begin : g_th
        assign th_b[2*gk]   = th3[gk] ? CMP_W'(ppl3) << gk        : '0;
        assign th_b[2*gk+1] = th3[gk] ? CMP_W'(pph3) << (gk + PL) : '0;
    end
    sumge_alone #(.W(CMP_W), .NA(4), .NB(2 * THETA_BITS), .KB(SQ_K)) u_ge (.a(th_a), .b(th_b), .y(ge4));
    assign f4 = ok3 && ge4;

    // The rise: S(n)·2^(RHO_SHIFT+1) ≥ RHO_NUM·(S(n−80) + S(n−144)) (the mean powers, the
    // reference window twice as long), the right side as the two sums shifted to each set
    // bit of RHO_NUM; true on a silent reference (0 ≥ 0). A sum of operands as the
    // threshold's (lib/sumge_alone.sv).
    localparam int RN_W = $clog2(RHO_NUM + 1);
    localparam int RN_N = $countones(RHO_NUM);
    localparam int R_W  = P_W + (RHO_SHIFT + 1 > RN_W ? RHO_SHIFT + 1 : RN_W) + 1;
    function automatic int rho_bit(input int k);
        int seen = 0;
        rho_bit = 0;
        for (int i = 0; i < RN_W; i++) begin
            if (((RHO_NUM >> i) & 1) != 0) begin
                if (seen == k) rho_bit = i;
                seen++;
            end
        end
    endfunction
    function automatic int rho_sum();
        rho_sum = 0;
        for (int k = 0; k < RN_N; k++) rho_sum += 1 << rho_bit(k);
    endfunction
    if (rho_sum() != RHO_NUM) begin : g_rho_sum
        $error("det_a: the rise's shifts do not add up to RHO_NUM");
    end
    logic [0:0][R_W-1:0]          rs_a;
    logic [2*RN_N-1:0][R_W-1:0]   rs_b;
    logic                         r4;
    // s_sum, l80 and l144 are still sample n's here: they are registers of their own, held.
    assign rs_a[0] = R_W'(s_sum) << (RHO_SHIFT + 1);
    for (genvar gk = 0; gk < RN_N; gk++) begin : g_rho
        assign rs_b[2*gk]   = R_W'(l80)  << rho_bit(gk);
        assign rs_b[2*gk+1] = R_W'(l144) << rho_bit(gk);
    end
    sumge_alone #(.W(R_W), .NA(1), .NB(2 * RN_N)) u_rise (.a(rs_a), .b(rs_b), .y(r4));

    // The waiver: samples left after an event (RISE_WAIVER − 1 of them follow it).
    // `wv != 0` and `count + 1 >= DET_RUN` are kept as registers of their own (wv_on, at_run),
    // their next values chosen by the same selects as wv's and count's from terms of the
    // registers alone, so that the threshold's comparison (ge4) meets only the selects: the
    // compare and the OR-reduction were on its path (silicon_probe.md 2026-12-16, fr1: −0.85 ns
    // u_det.sqd_im3 → wv). The same values in every cycle.
    // Stage 5 (Q15, the founder 2026-12-17): the threshold's and the rise's results are
    // registered (f5, r5) with their valid (v4) and `clear` (clr5), and the run, the waiver and
    // the event are made from them a clock later; in the whole receiver the two comparisons
    // and the run behind them did not fit one clock (silicon_probe.md 2026-12-16, ra1–ra3).
    logic f5, r5, v4, clr5, en5;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            v4 <= 1'b0;
        end else begin
            v4 <= v3b;
        end
        if (v3b) begin
            f5   <= f4;
            r5   <= r4;
            clr5 <= clr3;
            en5  <= en3;
        end
    end
    // The waiver: samples left after an event (RISE_WAIVER − 1 of them follow it). `wv != 0`
    // and `count + 1 >= DET_RUN` are registers of their own (wv_on, at_run), chosen by the
    // same selects as wv's and count's (#185).
    logic [WV_W-1:0] wv;
    logic            wv_on, at_run;
    logic            cnt5, ev5;
    assign cnt5 = en5 && f5 && (r5 || wv_on);
    assign ev5  = cnt5 && at_run;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            count   <= '0;
            fire    <= 1'b0;
            rise    <= 1'b0;
            event_o <= 1'b0;
            wv      <= '0;
            wv_on   <= 1'b0;
            at_run  <= DET_RUN <= 1;
        end else if (v4) begin
            fire    <= f5;
            rise    <= r5;
            event_o <= ev5;
            if (clr5 || !cnt5 || ev5) begin
                count  <= '0;
                at_run <= DET_RUN <= 1;
            end else begin
                count  <= count + 1'b1;
                at_run <= int'(count) + 2 >= DET_RUN;
            end
            if (clr5) begin
                wv    <= '0;
                wv_on <= 1'b0;
            end else if (ev5) begin
                wv    <= WV_W'(RISE_WAIVER - 1);
                wv_on <= RISE_WAIVER > 1;
            end else if (wv_on) begin
                wv    <= wv - 1'b1;
                wv_on <= wv > WV_W'(1);
            end
        end
        if (!rst_n) out_valid <= 1'b0;
        else        out_valid <= v4;
    end
endmodule

`default_nettype wire
