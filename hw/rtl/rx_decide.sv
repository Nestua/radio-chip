// The acquisition decision of the receiver front (ADR 0006, decision 1; ADR 0008, decision
// 4). Golden model: radio_phy::rx_front_fixed::RxFrontFixed::decide for every value
// (SampleTrace::t1 and sums, the FixedAcquisition of push), radio_phy::rx_decision for every
// cycle (its module text is this block's schedule). Gate G3: make -C hw decide (the chain of
// hw/tb/decide_chain.sv, the loop closed).
//
// A decision starts with rx_search's acc_valid (cycle 0 below; w = W) and reads two memories
// that go on being written: the search's energy ring and the history kept here (y(n) at
// address n mod HISTORY, written in the cycle y_valid shows it; with y, the carries of its
// narrowing to EST_BITS, so that a read has no carry chain behind the memory's output). A
// word read is registered once more behind the memory and used from that register, two
// cycles after its address: the macro's output is too late in its cycle for logic after it
// (silicon_probe.md, 2026-12-01).
//   0 … w        the grid: the ring at imax … imax + w, oldest first. T1 is the last position
//                whose energy keeps 7/8 of the maximum's; compared in
//                parts, the parts registered (a macro's word comes late), T1 in w + 3.
//   c = w + 4    the final coarse sum: Σ v(T1 − 160 + i)·conj(v(T1 − 144 + i)), i < COARSE_LEN,
//                v the history narrowed to EST_BITS (half to even), a product a cycle, both
//                read ports; the sum registered and the CORDIC asked in c + 100.
//   f = c + 96   the fine sum on the same multiplier, port b alone: v(T1 − 28 + i) in
//                f + 2i, v(T1 + 36 + i) in the next, i < FINE_LEN; the CORDIC asked in f + 180.
//   g + 20       (g: the cycle the coarse request is granted) the rotation: y(T1 + m),
//                m = 0 … 126 + w, on port a through a second NCO (phase 0 at m = 0, the step
//                the coarse angle's) into ltf_corr1, one sample a cycle; after each sample
//                that ends a correlated window (m = 63 … 62 + w, 127 … 126 + w) three cycles
//                of wait. The first symbol's w correlations give |c1|² to the confirmation and
//                wait for the second's, each of which gives |c2|² to it and, a clock behind on
//                the same two multipliers, |c1 + c2|² to the coherence; the
//                first 128 rotated samples give the energy (the squares registered, summed
//                a cycle on: long before the rules read it; the probe res_energy shows the
//                sum a cycle later while it grows, the same with the result).
//   the rules    energy > 0, 2·confirmation ≥ E_L·energy, 2·coherence ≥ E_L·energy.
//   the CFO      coarse = −(coarse angle << 2); the fine angle is the lag-64 step itself;
//                residual = the low 16 bits of (−fine angle − coarse), signed; the word
//                handed on is coarse + residual (no coarse weight: ADR 0007).
//   res_valid    the result registered: 8·w + 272 cycles after acc_valid when the CORDIC is
//                free at both requests and w ≥ 5 (below, w + 302: the fine sum's branch is the
//                longer one), one more for each cycle a latch makes the coarse request wait.
// No decision is made (res_valid at once, no sums) when T1 is less than 160 samples into the
// stream: acc_lapped = 0 and T1 < 160 (the model's checked_sub).
//
// The result is given at sample n + L of the detector's timeline, n = acc_n: dec_valid in
// cycle Y(n + L) + 3 (the cycle det_a takes its clear), `acquired` with it when the rules
// held, acq_t1 (T1 modulo HISTORY; the FFT window starts GI_LEN − W before it) and the three
// phase words. CHECK_TIMING = 1 stops simulation when the result is not registered by then.
//
// The CORDIC is the front's, behind cordic_arb (requester b; its requests 2·FINE_LEN − 1
// clocks apart or more, where the arbiter's contract asks 18: checked below): cq_req with cq_re/cq_im is
// held until cq_grant; the coarse angle comes back before the fine request is made.
// A rejected candidate runs its whole schedule (the fine sum is made beside the rotation).
// After a reset in the middle of a decision nothing of it is delivered (dec_valid hangs on
// state that is reset); the probe res_valid is not part of that promise.

`default_nettype none

module rx_decide
    import rx_front_rom_pkg::*;
#(
    parameter int W            = SEARCH_W,           // GI − B, 1 … GI_LEN
    parameter int L            = DECISION_LATENCY,
    parameter bit CHECK_TIMING = 1'b1,
    localparam int E_W         = 2 * CORR_BITS + 4,                  // the search's energies
    localparam int POS_W       = $clog2(HISTORY),
    localparam int RING        = LTF_SYMBOL_LEN + GI_LEN + 1,
    localparam int RA_W        = $clog2(RING),
    localparam int P           = NCO_PHASE_BITS,
    localparam int S_W         = CORDIC_IN_BITS,                     // the coarse and fine sums
    localparam int C_W         = Z_BITS + TAP_BITS + 7,              // ltf_corr1's output
    localparam int M_W         = 2 * C_W + 8,                        // confirmation, coherence
    localparam int N_W         = 2 * Z_BITS + 7                      // energy of 128 samples
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,     // synchronous, active low
    // the history's write: the DC blocker's output, every sample
    input  wire logic                     y_valid,
    input  wire logic signed [Y_BITS-1:0] y_re,
    input  wire logic signed [Y_BITS-1:0] y_im,
    // the accepted candidate and the energy ring (rx_search)
    input  wire logic                     acc_valid,
    input  wire logic [POS_W-1:0]         acc_n,
    input  wire logic [POS_W-1:0]         acc_imax,
    input  wire logic                     acc_lapped,
    input  wire logic [RA_W-1:0]          acc_ring,
    input  wire logic [E_W-1:0]           acc_emax,
    output logic                          ring_re,
    output logic [RA_W-1:0]               ring_addr,
    input  wire logic [E_W-1:0]           ring_data,
    // the CORDIC (cordic_arb, requester b)
    output logic                          cq_req,
    output logic signed [S_W-1:0]         cq_re,
    output logic signed [S_W-1:0]         cq_im,
    input  wire logic                     cq_grant,
    input  wire logic                     cq_valid,
    input  wire logic signed [ANGLE_BITS-1:0] cq_angle,
    // the result, at sample acc_n + L
    output logic                          dec_valid,
    output logic                          acquired,
    output logic [POS_W-1:0]              acq_t1,
    output logic signed [P-1:0]           acq_cfo,
    output logic signed [P-1:0]           acq_coarse,
    output logic signed [P-1:0]           acq_fine,
    // the result as registered, and the sums it was taken from (the gate's probes)
    output logic                          res_valid,
    output logic                          res_sums,
    output logic signed [S_W-1:0]         res_coarse_re,
    output logic signed [S_W-1:0]         res_coarse_im,
    output logic [M_W-1:0]                res_confirmation,
    output logic [M_W-1:0]                res_coherence,
    output logic [N_W-1:0]                res_energy,
    output logic signed [S_W-1:0]         res_fine_re,
    output logic signed [S_W-1:0]         res_fine_im,
    output logic                          rot_start      // the rotation's first read (probe)
);
    localparam int E      = EST_BITS;
    localparam int A      = ANGLE_BITS;
    localparam int T1_MIN = LTF_SYMBOL_LEN + COARSE_LEN;     // 160: the coarse window's reach
    localparam int ROT    = 2 * LTF_SYMBOL_LEN + W - 1;      // rotated samples: 127 + w
    localparam int FREADS = 2 * FINE_LEN;
    localparam int GW     = $clog2(GI_LEN + 2);
    localparam int MW     = $clog2(ROT + 1);
    localparam int OW     = (W > 1) ? $clog2(W) : 1;      // a first-symbol correlation's index

    if (W < 1 || W > GI_LEN) begin : g_bad_w
        $error("rx_decide: W must be 1 … GI_LEN");
    end
    if (P != A + 6 || STF_PERIOD != 16 || LTF_SYMBOL_LEN != 64) begin : g_bad_step
        $error("rx_decide: the steps are exact shifts only for P = A + 6, lags 16 and 64");
    end
    if (LTF_TAP_ENERGY >= (1 << 20)) begin : g_bad_taps
        $error("rx_decide: the taps' energy does not fit the rule's 20 bits");
    end
    // The fine request follows the coarse grant by FREADS cycles, less the one a latch can
    // hold the grant; cordic_arb's unit takes CORDIC_ITERS + 2 (ADR 0012, decision 2).
    if (FREADS - 1 < CORDIC_ITERS + 2) begin : g_bad_gap
        $error("rx_decide: the fine request would come before the CORDIC is back from the coarse");
    end
    if (T1_MIN + GI_LEN + L + 2 * LTF_SYMBOL_LEN + 4 * GI_LEN >= HISTORY) begin : g_bad_hist
        $error("rx_decide: the history does not reach the coarse window");
    end

    // ---- the history
    // A word is y and, a component, the carries of its narrowing v = round_sat(y) to E bits
    // (narrow_wr.sv, narrow_rd.sv; gate make -C hw narrow): the narrowing is made once, at
    // the write, from the DC blocker's register, and a read is followed by HG-bit increments
    // only. The memory's output is late (the macro's clock to output is 3.95 ns of the 6.25:
    // silicon_probe.md, 2026-11-30), so it goes into a register of its own, rq_a and rq_b,
    // and everything reads those.
    localparam int HG   = 4;                      // bits a carry group
    localparam int HN   = E / HG;                 // groups
    localparam int HV_W = 2 * Y_BITS + 2 * HN;    // {carries re, carries im, y_re, y_im}

    logic [POS_W-1:0]      hw;                    // the sample at the write port
    logic                  re_a, re_b;
    logic [POS_W-1:0]      ad_a, ad_b;
    logic [HV_W-1:0]       rd_a, rd_b;            // the memory's outputs
    logic [HV_W-1:0]       rq_a, rq_b;            // registered
    logic [HN-1:0]         wc_re, wc_im;          // the carries of the sample being written
    narrow_wr #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_wc_re (.y(y_re), .c(wc_re));
    narrow_wr #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_wc_im (.y(y_im), .c(wc_im));
    always_ff @(posedge clk) begin
        if (!rst_n)       hw <= '0;
        else if (y_valid) hw <= hw + 1'b1;
    end

    // ---- the decision's clock (lib/clock_gate.sv, ADR 0004): everything below but the memory
    // stands still outside a decision. `busy` is up from the strobe's edge to dec_valid's, and
    // the result's sample is the last thing a decision waits for, so nothing is on its way
    // when it falls: this rests on the result being registered by its sample (CHECK_TIMING) and on
    // no strobe before `busy` is down (rx_search's are 64 + W samples apart or more; checked). The strobe starts the clock in its own cycle. An enable for each register
    // does not do: the synthesis's gates stand behind the clock tree's buffers.
    logic gclk, busy;
    clock_gate u_clk (.clk, .en(!rst_n || acc_valid || busy), .gclk);
    ram_1w2r #(.W(HV_W), .DEPTH(HISTORY)) u_hist (
        .clk,
        .we(y_valid), .waddr(hw),
        .wdata({wc_re, wc_im, y_re, y_im}),
        .re_a, .raddr_a(ad_a), .rdata_a(rd_a),
        .re_b, .raddr_b(ad_b), .rdata_b(rd_b)
    );

    // ---- the candidate, as registered at the strobe
    logic [POS_W-1:0] imax, due;
    logic             lapped;
    logic [RA_W-1:0]  ring0;
    logic [E_W-1:0]   keep;                       // 7/8 of the maximum

    // ---- the grid
    logic [GW-1:0]    gi;                         // reads issued after the strobe's own
    logic             g_run, gd_v, g_done;
    // word >= keep in eight parts of the bits: a macro's word comes late in its clock, and
    // what the parts say together opens t1x's clock gate, whose clock comes early. So the
    // parts are compared before the register and put together behind it. Four parts left the
    // word's side the receiver's slowest path and 2.6 ns or more behind the register unused
    // (silicon_probe.md, 2027-01-01, co51 and co54).
    localparam int KP = 8;
    localparam int KP_W = (E_W + KP - 1) / KP;
    logic [KP*KP_W-1:0] gd_e, gd_t;
    logic [KP-1:0]    gq_gt, gq_eq;
    logic             gq_v, gq_keep;
    assign gd_e = (KP*KP_W)'(ring_data);
    assign gd_t = (KP*KP_W)'(keep);
    always_comb begin
        gq_keep = 1'b1;
        for (int p = 0; p < KP; p++) gq_keep = gq_gt[p] || (gq_eq[p] && gq_keep);
    end
    logic [GW-1:0]    gq_k;
    logic [GW-1:0]    gd_k;                       // offset of the word on ring_data
    logic [POS_W:0]   t1x;                        // T1; the top bit: 2^POS_W or more
    logic [POS_W-1:0] t1;
    logic             t1_far;
    logic [RA_W:0]    g_sum;
    logic             early;                      // T1 less than 160 samples into the stream
    assign t1      = t1x[POS_W-1:0];
    assign early   = !t1_far && !t1x[POS_W] && int'(t1) < T1_MIN;
    assign ring_re = acc_valid || g_run;
    assign g_sum   = (RA_W+1)'(ring0) + (RA_W+1)'(gi);
    assign ring_addr = acc_valid ? acc_ring
                     : (int'(g_sum) >= RING ? RA_W'(int'(g_sum) - RING) : g_sum[RA_W-1:0]);

    // ---- the reads of the sums and of the rotation
    logic             co_run, fi_run, ro_run;
    logic [6:0]       ci;                         // coarse product
    logic [7:0]       fi;                         // fine read
    logic [MW-1:0]    rm;                         // rotated sample to read
    logic [1:0]       rwait;
    logic             ro_read;

    function automatic logic correlated(input logic [MW-1:0] m);
        // The windows ending at m = 63 … 62 + w and 64 later.
        int k;
        k = int'(m) % LTF_SYMBOL_LEN;
        return int'(m) >= LTF_SYMBOL_LEN - 1 && (k == LTF_SYMBOL_LEN - 1 || k + 1 < W);
    endfunction

    assign ro_read = ro_run && rwait == '0;
    assign rot_start = ro_read && rm == '0;
    assign re_a    = co_run || ro_read;
    assign re_b    = co_run || fi_run;
    always_comb begin
        if (co_run) ad_a = t1 - POS_W'(T1_MIN) + POS_W'(ci);
        else        ad_a = t1 + POS_W'(rm);
        if (co_run)      ad_b = t1 - POS_W'(T1_MIN - STF_PERIOD) + POS_W'(ci);
        else if (!fi[0]) ad_b = t1 - POS_W'(GI2_LEN - FINE_GUARD) + POS_W'(fi[7:1]);
        else             ad_b = t1 + POS_W'(LTF_SYMBOL_LEN - GI2_LEN + FINE_GUARD) + POS_W'(fi[7:1]);
    end

    // ---- the multiplier and the two sums
    logic                  m_co, m_f0, m_f1, m_last;      // what the memory shows
    logic                  d_co, d_f0, d_f1, d_last;      // what rq_a, rq_b show
    logic                  n_v, n_fine, n_last;
    logic                  p_v, p_fine, p_last;
    logic signed [E-1:0]   na_re, na_im, nb_re, nb_im;
    logic signed [E-1:0]   ea_re, ea_im, eb_re, eb_im;
    // The four products of na · conj(nb), each mapped by itself (ADR 0011) and exact in 2E
    // bits, are registered as they are. Their sum and difference are not made in the
    // products' cycle: they are terms of the running sums a cycle on, one tree with the
    // sum so far (lib/sum_alone.sv). A product and a sum of two in one cycle failed in the
    // receiver whole as expressions here and as modules alike (docs/gates/silicon_probe.md,
    // 2026-12-05 and 2026-12-06: fx1, fx2, gx1, gx2).
    logic signed [2*E-1:0]  wn_rr, wn_ii, wn_ir, wn_ri;
    logic signed [2*E-1:0]  pq_rr, pq_ii, pq_ir, pq_ri;
    smul_alone #(.AW(E), .BW(E)) u_n_rr (.a(na_re), .b(nb_re), .y(wn_rr));
    smul_alone #(.AW(E), .BW(E)) u_n_ii (.a(na_im), .b(nb_im), .y(wn_ii));
    smul_alone #(.AW(E), .BW(E)) u_n_ir (.a(na_im), .b(nb_re), .y(wn_ir));
    smul_alone #(.AW(E), .BW(E)) u_n_ri (.a(na_re), .b(nb_im), .y(wn_ri));
    logic signed [S_W-1:0] cc_re, cc_im, cf_re, cf_im;
    // The running sum the product belongs to (the fine one or the coarse) and its next
    // value, modulo 2^S_W as the model's: re += rr + ii, im += ir − ri, each product
    // sign-extended from its 2E bits to S_W.
    logic signed [S_W-1:0] cs_re, cs_im;
    logic [S_W-1:0]        cs_re_n, cs_im_n;
    assign cs_re = p_fine ? cf_re : cc_re;
    assign cs_im = p_fine ? cf_im : cc_im;
    sum_alone #(.W(S_W), .NA(3), .NB(0)) u_cs_re
        (.a({S_W'(cs_re), S_W'(pq_rr), S_W'(pq_ii)}), .b('0), .y(cs_re_n));
    sum_alone #(.W(S_W), .NA(2), .NB(1)) u_cs_im
        (.a({S_W'(cs_im), S_W'(pq_ir)}), .b(S_W'(pq_ri)), .y(cs_im_n));
    logic                  rq_fine, got_coarse, got_fine;

    narrow_rd #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_ea_re (
        .y(rq_a[2*Y_BITS-1:Y_BITS]), .c(rq_a[HV_W-1 -: HN]), .v(ea_re));
    narrow_rd #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_ea_im (
        .y(rq_a[Y_BITS-1:0]), .c(rq_a[2*Y_BITS +: HN]), .v(ea_im));
    narrow_rd #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_eb_re (
        .y(rq_b[2*Y_BITS-1:Y_BITS]), .c(rq_b[HV_W-1 -: HN]), .v(eb_re));
    narrow_rd #(.IN_W(Y_BITS), .OUT_W(E), .G(HG)) u_eb_im (
        .y(rq_b[Y_BITS-1:0]), .c(rq_b[2*Y_BITS +: HN]), .v(eb_im));

    assign cq_re = rq_fine ? cf_re : cc_re;
    assign cq_im = rq_fine ? cf_im : cc_im;

    // ---- the rotation: the second NCO, the one-symbol correlator
    logic signed [P-1:0]      step, coarse, fine_w;
    logic                     ro_mv;                       // a rotation word on rd_a
    logic                     ro_dv;                       // on rq_a
    logic                     z_v, c_v;
    logic signed [Z_BITS-1:0] z_re, z_im;
    logic signed [C_W-1:0]    c_re, c_im;
    logic [MW-1:0]            mz;                          // rotated sample at the NCO's output
    logic [GW:0]              oc;                          // correlation at ltf_corr1's output

    nco u_nco (
        .clk(gclk), .rst_n(rst_n && !acc_valid),
        .in_valid(ro_dv), .in_en(1'b1), .in_re($signed(rq_a[2*Y_BITS-1:Y_BITS])), .in_im($signed(rq_a[Y_BITS-1:0])),
        .in_step(step),
        .out_valid(z_v), .out_re(z_re), .out_im(z_im)
    );
    ltf_corr1 u_corr (
        .clk(gclk), .rst_n,
        .in_valid(z_v), .in_corr(correlated(mz)), .in_re(z_re), .in_im(z_im),
        .out_valid(c_v), .out_re(c_re), .out_im(c_im)
    );

    // ---- the tail: squares, sums, rules
    logic signed [C_W-1:0]  c1_re [W], c1_im [W];
    logic signed [C_W:0]    ts_re, ts_im;                 // c1 + c2
    logic signed [C_W:0]    sq_re, sq_im;                 // the squares' operand
    logic [2*C_W+1:0]       q_re, q_im;
    // One pair of squares for the three terms (a correlation comes once in 4 clocks at the
    // fewest): |c1|² as the first symbol's correlation comes, |c2|² as the second's does and
    // |c1 + c2|² a clock behind it.
    // Each square in a module of its own (lib/smul_alone.sv, ADR 0011), exact.
    logic signed [2*C_W+1:0]    w_re, w_im;
    logic signed [2*Z_BITS-1:0] wz_re, wz_im;
    smul_alone #(.AW(C_W+1), .BW(C_W+1))     u_q_re (.a(sq_re), .b(sq_re), .y(w_re));
    smul_alone #(.AW(C_W+1), .BW(C_W+1))     u_q_im (.a(sq_im), .b(sq_im), .y(w_im));
    smul_alone #(.AW(Z_BITS), .BW(Z_BITS))   u_ez_re (.a(z_re), .b(z_re), .y(wz_re));
    smul_alone #(.AW(Z_BITS), .BW(Z_BITS))   u_ez_im (.a(z_im), .b(z_im), .y(wz_im));
    logic [2*C_W+2:0]       m;
    logic                   t0_two, t0_last;              // c2 is in sq, c1 + c2 goes next
    logic                   t1_v, t2_v, t3_v, t1_s, t2_s, t3_s;     // _s: of c1 + c2
    logic                   t1_last, t2_last, t3_last, t4_last, t5_last;
    logic [M_W-1:0]         conf, coh;
    logic [N_W-1:0]         en;
    // The energy's squares registered alone (a product fills a cycle at 160 MHz:
    // silicon_probe.md, 2026-11-30), both terms of its sum a cycle on (lib/sum_alone.sv, ADR
    // 0011). 128 squares of at most 2^(2·Z_BITS − 2) each, twice: exact in N_W bits.
    logic [2*Z_BITS-1:0]    ez_re, ez_im;
    logic                   ez_v;                         // ez_re, ez_im belong to the energy
    logic [2:0][N_W-1:0]    en_a;
    logic [N_W-1:0]         en_next;
    assign en_a[0] = en;
    assign en_a[1] = N_W'(ez_re);
    assign en_a[2] = N_W'(ez_im);
    sum_alone #(.W(N_W), .NA(3), .NB(0)) u_en (.a(en_a), .b('0), .y(en_next));
    logic [N_W+19:0]        rhs;
    // E_L·energy, the product by the constant, in a module (lib/mul_alone.sv): ADR 0011
    // exempts a product by a constant, and this one was the worst path of the receiver
    // whole in two runs, as 40 cells of logic and behind 39 buffers of the timing repair
    // (docs/gates/silicon_probe.md, 2026-12-04, r1 and r2).
    logic [N_W+19:0]        rhs_n;
    mul_alone #(.AW(N_W), .BW(20)) u_rhs (.a(en), .b(20'(LTF_TAP_ENERGY)), .y(rhs_n));
    logic signed [M_W+3:0]  d_conf, d_coh;                // 2·x − E_L·energy
    logic                   ok_conf, ok_coh, en_pos, tail_rdy, fine_rdy, res_done, res_acq;
    logic signed [15:0]     resid;
    logic                   fa_v;                         // the residual is registered

    // ---- the result's sample: Y(n + L), three registers to det_a's clear
    logic hit, q1, q2;
    assign hit      = y_valid && busy && hw == due;
    assign acquired = dec_valid && res_acq;
    assign acq_t1     = t1;
    assign acq_cfo    = fine_w;
    assign acq_coarse = coarse;
    assign acq_fine   = fine_w;
    assign res_coarse_re    = cc_re;
    assign res_coarse_im    = cc_im;
    assign res_fine_re      = cf_re;
    assign res_fine_im      = cf_im;
    assign res_confirmation = conf;
    assign res_coherence    = coh;
    assign res_energy       = en;

    always_ff @(posedge gclk) begin
        // The registers under `busy` are the decision's own arithmetic, read only from its strobe to
        // dec_valid: they hold outside it, so the clock gates the synthesis inserts
        // (ADR 0004) stop them between decisions.
        // -- the memory's outputs, registered
        if (busy) begin
            rq_a <= rd_a;
            rq_b <= rd_b;
        end
        // -- into the multiplier
        if (d_co) begin
            na_re <= ea_re;
            na_im <= ea_im;
        end else if (d_f0) begin
            na_re <= eb_re;
            na_im <= eb_im;
        end
        if (d_co || d_f1) begin
            nb_re <= eb_re;
            nb_im <= eb_im;
        end
        // v0·conj(v1)
        if (busy) begin
            pq_rr <= wn_rr;
            pq_ii <= wn_ii;
            pq_ir <= wn_ir;
            pq_ri <= wn_ri;
        end
        n_fine <= d_f1;
        p_fine <= n_fine;
        // -- the tail's registers
        if (c_v && int'(oc) < W) begin
            c1_re[oc[OW-1:0]] <= c_re;
            c1_im[oc[OW-1:0]] <= c_im;
        end
        if (c_v && int'(oc) >= W) begin
            ts_re <= (C_W+1)'(c1_re[OW'(int'(oc) - W)]) + (C_W+1)'(c_re);
            ts_im <= (C_W+1)'(c1_im[OW'(int'(oc) - W)]) + (C_W+1)'(c_im);
        end
        if (c_v) begin
            sq_re <= (C_W+1)'(c_re);
            sq_im <= (C_W+1)'(c_im);
        end else if (t0_two) begin
            sq_re <= ts_re;
            sq_im <= ts_im;
        end
        if (busy) begin
            q_re <= unsigned'(w_re);
            q_im <= unsigned'(w_im);
            m    <= (2*C_W+3)'(q_re) + (2*C_W+3)'(q_im);
            ez_re <= unsigned'(wz_re);
            ez_im <= unsigned'(wz_im);
            rhs <= rhs_n;
            // The rules in two stages (the schedule's two): the difference, its sign.
            d_conf  <= $signed({3'b0, conf, 1'b0}) - $signed((M_W+4)'(rhs));
            d_coh   <= $signed({3'b0, coh, 1'b0}) - $signed((M_W+4)'(rhs));
            ok_conf <= !d_conf[M_W+3];
            ok_coh  <= !d_coh[M_W+3];
            en_pos  <= en != '0;
        end

        if (!rst_n) begin
            busy <= 1'b0;
            {g_run, gd_v, gq_v, g_done, co_run, fi_run, ro_run} <= '0;
            {m_co, m_f0, m_f1, m_last, ro_mv} <= '0;
            {d_co, d_f0, d_f1, d_last, n_v, n_last, p_v, p_last, ro_dv} <= '0;
            {t0_two, t0_last, t1_v, t2_v, t3_v, t1_s, t2_s, t3_s} <= '0;
            {t1_last, t2_last, t3_last, t4_last, t5_last, ez_v} <= '0;
            {cq_req, rq_fine, got_coarse, got_fine, fa_v} <= '0;
            {tail_rdy, fine_rdy, res_done, res_valid, res_sums, res_acq} <= '0;
            {q1, q2, dec_valid} <= '0;
        end else begin
            // -- the strobe: a decision begins
            if (acc_valid) begin
                busy   <= 1'b1;
                imax   <= acc_imax;
                lapped <= acc_lapped;
                due    <= acc_n + POS_W'(L);
                ring0  <= acc_ring;
                keep   <= acc_emax - (acc_emax >> 3);
                gi     <= GW'(1);
                g_run  <= 1'b1;
                gd_k   <= '0;
                cc_re  <= '0;
                cc_im  <= '0;
                cf_re  <= '0;
                cf_im  <= '0;
                conf   <= '0;
                coh    <= '0;
                en     <= '0;
                mz     <= '0;
                oc     <= '0;
                {co_run, fi_run, ro_run, cq_req, rq_fine, got_coarse, got_fine, fa_v} <= '0;
                {tail_rdy, fine_rdy, res_done, res_sums, res_acq} <= '0;
            end else if (g_run) begin
                gi <= gi + 1'b1;
                if (int'(gi) == W) g_run <= 1'b0;
            end

            // -- the grid's words: the last that keeps 7/8 of the maximum
            gd_v   <= ring_re;
            gq_v   <= gd_v;
            g_done <= gq_v && int'(gq_k) == W;
            if (gd_v) begin
                gd_k    <= gd_k + 1'b1;
                gq_k    <= gd_k;
                for (int p = 0; p < KP; p++) begin
                    gq_gt[p] <= gd_e[p*KP_W +: KP_W] > gd_t[p*KP_W +: KP_W];
                    gq_eq[p] <= gd_e[p*KP_W +: KP_W] == gd_t[p*KP_W +: KP_W];
                end
            end
            if (gq_v && gq_keep) begin
                t1x    <= (POS_W+1)'(imax) + (POS_W+1)'(gq_k);
                t1_far <= lapped;
            end
            // T1 is registered: the coarse sum's reads, or no decision
            if (g_done) begin
                if (early) begin
                    res_done  <= 1'b1;
                end else begin
                    co_run <= 1'b1;
                    ci     <= '0;
                end
            end
            res_valid <= (g_done && early) || (tail_rdy && fine_rdy && !res_done);

            // -- the reads of the two sums
            if (co_run) begin
                ci <= ci + 1'b1;
                if (int'(ci) == COARSE_LEN - 1) begin
                    co_run <= 1'b0;
                    fi_run <= 1'b1;
                    fi     <= '0;
                end
            end
            if (fi_run) begin
                fi <= fi + 1'b1;
                if (int'(fi) == FREADS - 1) fi_run <= 1'b0;
            end
            m_co   <= co_run;
            m_f0   <= fi_run && !fi[0];
            m_f1   <= fi_run && fi[0];
            m_last <= (co_run && int'(ci) == COARSE_LEN - 1) || (fi_run && int'(fi) == FREADS - 1);
            d_co   <= m_co;
            d_f0   <= m_f0;
            d_f1   <= m_f1;
            d_last <= m_last;
            n_v    <= d_co || d_f1;
            n_last <= d_last;
            p_v    <= n_v;
            p_last <= n_last;
            if (p_v && !acc_valid) begin
                if (p_fine) begin
                    cf_re <= $signed(cs_re_n);
                    cf_im <= $signed(cs_im_n);
                end else begin
                    cc_re <= $signed(cs_re_n);
                    cc_im <= $signed(cs_im_n);
                end
            end

            // -- the CORDIC: the coarse sum, then the fine one
            if (p_v && p_last && !acc_valid) begin
                cq_req  <= 1'b1;
                rq_fine <= p_fine;
            end else if (cq_req && cq_grant) begin
                cq_req <= 1'b0;
            end
            if (cq_valid && busy && !acc_valid) begin
                if (!got_coarse) begin
                    got_coarse <= 1'b1;
                    step       <= P'(cq_angle) <<< 2;
                    coarse     <= -(P'(cq_angle) <<< 2);
                    ro_run     <= 1'b1;
                    rm         <= '0;
                    rwait      <= '0;
                end else if (!got_fine) begin
                    got_fine <= 1'b1;
                    resid    <= 16'(-P'(cq_angle) - coarse);
                    fa_v     <= 1'b1;
                end
            end
            if (fa_v && !acc_valid) begin
                fine_w   <= coarse + P'(resid);
                fine_rdy <= 1'b1;
                fa_v     <= 1'b0;
            end

            // -- the rotation's reads
            if (ro_run && !acc_valid) begin
                if (rwait != '0) begin
                    rwait <= rwait - 1'b1;
                end else begin
                    rm <= rm + 1'b1;
                    if (correlated(rm)) rwait <= 2'd3;
                    if (int'(rm) == ROT - 1) ro_run <= 1'b0;
                end
            end
            ro_mv <= ro_read && !acc_valid;
            ro_dv <= ro_mv && !acc_valid;
            if (z_v && !acc_valid) mz <= mz + 1'b1;
            ez_v <= z_v && int'(mz) < 2 * LTF_SYMBOL_LEN && !acc_valid;
            if (ez_v && !acc_valid) en <= en_next;

            // -- the tail
            if (c_v && !acc_valid) oc <= oc + 1'b1;
            t0_two  <= c_v && int'(oc) >= W && !acc_valid;
            t0_last <= c_v && int'(oc) == 2 * W - 1 && !acc_valid;
            t1_v    <= (c_v || t0_two) && !acc_valid;
            t1_s    <= t0_two;
            t1_last <= t0_last && !acc_valid;
            t2_v    <= t1_v;
            t2_s    <= t1_s;
            t2_last <= t1_last;
            t3_v    <= t2_v;
            t3_s    <= t2_s;
            t3_last <= t2_last;
            t4_last <= t3_last;
            t5_last <= t4_last;
            if (t3_v && !acc_valid) begin
                if (t3_s) coh  <= coh + M_W'(m);
                else      conf <= conf + M_W'(m);
            end
            if (t5_last && !acc_valid) tail_rdy <= 1'b1;
            if (tail_rdy && fine_rdy && !res_done && !acc_valid) begin
                res_done <= 1'b1;
                res_sums <= 1'b1;
                res_acq  <= en_pos && ok_conf && ok_coh;
            end

            // -- the result's sample
            q1        <= hit;
            q2        <= q1;
            dec_valid <= q2;
            if (dec_valid) busy <= 1'b0;
        end
    end

    // ---- simulation checks (procedural $error: not for synthesis, see ram_1w1r)
`ifndef SYNTHESIS
    if (CHECK_TIMING) begin : g_check
        always_ff @(posedge clk) if (rst_n) begin
            if (dec_valid && !res_done)
                $error("rx_decide: the result is not registered at its sample (the schedule does not fit)");
            if (acc_valid && busy)
                $error("rx_decide: an acceptance with a decision in flight");
            if (cq_valid && busy && got_coarse && got_fine)
                $error("rx_decide: an angle nobody asked for");
        end
    end
`endif
endmodule

`default_nettype wire
