// The channel and the per-packet quotients (ADR 0010, decisions 1 and 6.2; R0-09's data path):
// Hs(k) = L(k)·(T1(k) + T2(k)) kept for the packet, the gains g(k) = |Hs(k)|² after the packet's
// shift, Σg, then on one serial divider the soft scale for BPSK, the timing tracker's two
// coefficients and its variance, and later, on request, the data's soft scale.
// Over NCH chains (ADR 0013, decisions 1 to 4): each chain's store and |Hs_i|² in its slice
// (rx_chan_slice.sv), in lockstep; here the tags, the sum g = Σ_i |Hs_i|² (sum_alone), the
// link's one shift from the largest sum, g's store, Σg, each transceiver's pilot gains
// (pilot_g, from chan_valid until the next packet's second pass), and the quotients. The
// quotients take g at the pilots, which is the link's tracker for one transceiver; for T > 1
// transceivers in use (the largest xcvr + 1, at run time) the tracker's constants come from
// each transceiver's pilot gains in 16-bit mantissas with a shift per factor (R0-17 gate 3b,
// docs/gates/rx_channel.md 2026-12-16; link_float), on the same multiplier, and the outer
// quotient waits for them. xcvr is held through a packet.
// Golden model: radio_phy::rx_ofdm_fixed::{link_from_bins, link_tracker_constants, soft_scale}
// (one chain: channel_from_bins, tracker_constants).
// Gate G3: make -C hw rx_channel (one chain), make -C hw rx_channel_n (2, 4, 8 chains). Architecture and widths: docs/gates/rx_channel.md (G0),
// tests/g0_rx_channel.rs.
//
// The bin store accumulates (the founder's choice, 2026-11-24): T1's bins are written as
// L(k)·T1(k); as T2's bin k comes, word k is read and Hs(k) = word + L(k)·T2(k) written back,
// and its |Hs|² goes into the running largest (the first pass, at the bins' pace). Then the
// shift; a second pass reads the 52 words again, squares, rounds half to even, saturates to
// 2^15 − 1, writes g(k), sums Σg and keeps the pilots' four gains. One multiplier, six times,
// makes the tracker's products (pipelined, the founder's choice of 2026-11-25: operands, then the
// two halves' products, then their sum, read three edges after the issue; the single-cycle
// product was a worst path through the open flow, docs/gates/silicon_probe.md); the divisions
// in a fixed order: BPSK's scale, outer, inner, variance (12 bits, saturating), then a data
// scale per request.
//
// Bins: bin_valid with bin_t2 (0: T1's window, 1: T2's), the index, the value, at most one a
// clock, in any order within a window; the unused bins are ignored. All of T1's bins come
// before T2's; a packet's first T1 bin starts it (in IDLE or READY), its 52nd used T2 bin ends
// the first pass. A bin at any other time is a protocol error (simulation stops).
//
// Out: chan_valid for one cycle with shift, gsum, gsum_n (held until the next packet), then
// q_valid for one cycle per quotient: q_job 0 BPSK's scale, 1 outer, 2 inner, 3 variance,
// 4 + m the scale of modulation m (0 BPSK … 3 64-QAM) after a scale_req (taken from
// chan_valid on, one outstanding until its q_valid; served after the variance; simulation
// stops on a second one, one at another time, or one on the edge of the next packet's first
// bin, which it would carry into that packet). Latencies (G0): chan_valid 63 edges after the
// edge that took the last used T2 bin; the quotients 21, 37, 53, 67 edges after chan_valid; a
// request 3 + q edges after it when the divider is free.
//
// No ready on the bins: a packet's 128 bins are taken at any pace up to one a clock, and the
// next packet's come only after this one has ended (ADR 0010, Context 3 rule 5), by when the
// block is in READY.
//
// The stores: hs_* and g_* read ports for the products and the demapper, on the 52 used bins
// (the other words are never written: undefined, where the model has 0). Hs answers from
// chan_valid until the edge that takes the next packet's first bin (the block reads it itself
// before); g from chan_valid until the next packet's second pass.
// drop (and rst_n): back to IDLE, the stores left as they are. The divider is outside (the
// data path shares it, ADR 0010); it must take the same drop.

`default_nettype none

module rx_channel_n
    import rx_channel_pkg::*;
#(
    parameter int NCH   = 1,                     // chains, 1 to 8
    parameter int NTX   = 1,                     // transceivers, 1 to NCH
    parameter int NUM_W = 48,
    parameter int DEN_W = 24,
    parameter int Q_W   = 28,
    parameter int QB_W  = $clog2(Q_W + 1)
) (
    input  wire                         clk,
    input  wire                         rst_n,
    input  wire                         drop,
    // bins from fft64, tagged by the data path's top level
    input  wire                         bin_valid,
    input  wire                         bin_t2,
    input  wire        [5:0]            bin_idx,
    input  wire signed [NCH-1:0][W_BITS-1:0] bin_re,   // chain i's bin, all chains together
    input  wire signed [NCH-1:0][W_BITS-1:0] bin_im,
    input  wire        [NCH-1:0][2:0]   xcvr,             // chain i's transceiver, held
    output logic       [NTX-1:0][3:0][U_BITS-2:0] pilot_g, // each transceiver's pilot gains
    // the channel
    output logic                        chan_valid,
    output logic       [4:0]            shift,
    output logic       [GSUM_BITS-1:0]  gsum,
    output logic       [4:0]            gsum_n,
    // the quotients
    output logic                        q_valid,
    output logic       [2:0]            q_job,
    output logic       [Q_W-1:0]        q_value,
    input  wire                         scale_req,
    input  wire        [1:0]            scale_mod,
    // the shared divider
    output logic                        div_start,
    output logic       [NUM_W-1:0]      div_num,
    output logic       [DEN_W-1:0]      div_den,
    output logic       [QB_W-1:0]       div_qbits,
    input  wire                         div_done,
    input  wire        [Q_W-1:0]        div_quot,
    // the stores
    input  wire                         hs_re,
    input  wire        [5:0]            hs_raddr,
    output logic signed [NCH-1:0][HS_BITS-1:0] hs_rdata_re,
    output logic signed [NCH-1:0][HS_BITS-1:0] hs_rdata_im,
    input  wire                         g_re,
    input  wire        [5:0]            g_raddr,
    output logic       [U_BITS-2:0]     g_rdata
);
    localparam int GW = U_BITS - 1;                 // a gain's bits (non-negative)
    localparam logic [GW-1:0] GMAX = '1;            // 2^15 − 1
    // Σ over the chains of |Hs_i|²: each below 2^(FULL_BITS − 2) + … (G0), the sum of NCH of
    // them in FULL_BITS + ⌈log2 NCH⌉ bits.
    localparam int FW = FULL_BITS + $clog2(NCH);

    typedef enum logic [2:0] {IDLE, LOAD, DRAIN, PASS2, P2DRAIN, QUOT, READY} state_t;
    state_t state;

    function automatic logic [5:0] bitlen64(input logic [63:0] v);
        bitlen64 = '0;
        for (int i = 0; i < 64; i++) if (v[i]) bitlen64 = 6'(i + 1);
    endfunction

    // ---- stage 0: bins in, the store's ports -----------------------------------------------
    wire used   = L_USED[bin_idx];
    wire neg    = L_NEG[bin_idx];
    wire open_t1 = state == IDLE || state == LOAD || state == READY;
    wire t1_wr  = bin_valid && used && !bin_t2 && open_t1;
    wire t2_in  = bin_valid && used && bin_t2 && state == LOAD;


    logic [5:0] ra;                                  // the second pass's address
    logic [5:0] t2cnt;                               // T2's used bins taken
    wire p2_issue = state == PASS2;
    // The store answers outside reads from chan_valid until the edge that takes the next
    // packet's first T1 bin (which writes it).
    wire ext_ok   = (state == QUOT || state == READY) && !t1_wr;

    // stage 1 registers (the tags; each slice keeps its own data)
    logic                      s1_v, s1_p1;
    logic                      s2_v, s3_v;           // stages 2 and 3: their data are the slices'
    logic [5:0]                s1_k;

    wire                  st_we    = t1_wr || (s1_v && s1_p1);
    wire [5:0]            st_waddr = t1_wr ? bin_idx : s1_k;
    wire                  st_rd    = t2_in || p2_issue || (ext_ok && hs_re);
    wire [5:0]            st_raddr = t2_in ? bin_idx : p2_issue ? ra : hs_raddr;

    // The chains' slices (ADR 0013 decision 1): each its store and its |Hs_i|², stage 4.
    wire [NCH-1:0][FULL_BITS-1:0] full;
    for (genvar c = 0; c < NCH; c++) begin : g_slice
        rx_chan_slice u_slice (
            .clk, .neg, .bin_re(bin_re[c]), .bin_im(bin_im[c]), .t1_wr, .t2_in,
            .s0_v(t2_in || p2_issue), .s1_v, .s2_v, .s3_v,
            .st_we, .st_waddr, .st_rd, .st_raddr,
            .hs_re(hs_rdata_re[c]), .hs_im(hs_rdata_im[c]), .full(full[c])
        );
    end

    // ---- stages 2 to 5 (the tags) -----------------------------------------------------------
    logic                      s2_p1;
    logic [5:0]                s2_k;
    logic                      s3_p1;
    logic [5:0]                s3_k;
    logic                      s4_v, s4_p1;
    logic [5:0]                s4_k;
    logic                      s5_v;
    logic [5:0]                s5_k;
    logic [GW-1:0]             s5_floor;
    logic                      s5_up;

    // Stage 4's g before its shift: Σ_i |Hs_i|² (one chain: its own).
    wire [FW-1:0] s4_full;
    if (NCH == 1) begin : g_one
        assign s4_full = full[0];
    end else begin : g_sum
        wire [NCH-1:0][FW-1:0] terms;
        for (genvar c = 0; c < NCH; c++) begin : g_t
            assign terms[c] = FW'(full[c]);
        end
        sum_alone #(.W(FW), .NA(NCH), .NB(0)) u_sum (.a(terms), .b('0), .y(s4_full));
    end

    logic [FW-1:0] largest;

    // Half to even at the shift: floor, the guard bit (the first one dropped), the sticky bits
    // below it. A sum < 2^(15 + shift) (shift from the largest), so floor fits 15 bits.
    function automatic logic [GW:0] round_even(input logic [FW-1:0] v, input logic [4:0] sh);
        logic [GW-1:0] f;
        logic [FW-1:0] bl, hw;
        f  = GW'(v >> sh);
        bl = v & ((FW'(1) << sh) - FW'(1));
        hw = (FW'(1) << sh) >> 1;
        round_even = {f, sh != 0 && (bl > hw || (bl == hw && f[0]))};
    endfunction
    wire [GW:0]          rnd   = round_even(s4_full, shift);
    wire [GW-1:0]        fl    = rnd[GW:1];
    wire                 up    = rnd[0];

    // The floor plus its round-up bit, saturated to 2^15 − 1.
    function automatic logic [GW-1:0] pr_sat(input logic [GW:0] fu);
        logic [GW:0] s;
        s = {1'b0, fu[GW:1]} + (GW + 1)'(fu[0]);
        pr_sat = s[GW] ? GMAX : s[GW-1:0];
    endfunction
    wire [GW-1:0] g_new  = pr_sat({s5_floor, s5_up});
    // The sum behind that rounding is a module (ADR 0011): in the body the flow's repair put 40
    // buffers in series into it (silicon_probe.md, 2026-12-25).
    logic [GSUM_BITS-1:0] gsum_a;
    add_alone #(.W(GSUM_BITS)) u_gsum (.a(gsum), .b(GSUM_BITS'(g_new)), .y(gsum_a));

    ram_1w1r #(.W(GW), .DEPTH(64)) u_g (
        .clk, .we(s5_v), .waddr(s5_k), .wdata(g_new),
        .re(g_re), .raddr(g_raddr), .rdata(g_rdata)
    );

    // g at −21, −7, 7, 21 (declared before its first use: the probe's slang refuses a later one)
    logic [GW-1:0]  pg [4];

    // No reset and no `drop` in their enable: each is written in the second pass before chan_valid,
    // and nothing reads them earlier. With the two in it, the reset's and the drop's way across the chip
    // into these clock gates failed in the receiver whole (silicon_probe.md, 2026-12-31).
    always_ff @(posedge clk)
        if (s5_v)
            for (int p = 0; p < 4; p++) if (int'(s5_k) == PILOT_BIN[p]) pg[p] <= g_new;

    // ---- each transceiver's pilot gains (ADR 0013 decision 2) ------------------------------------
    // One transceiver: g at the pilots. More: Σ_{i∈t} |Hs_i|² at each pilot, rounded at the
    // link's shift and saturated as g is, a stage-5 register a transceiver.
    if (NTX == 1) begin : g_px1
        logic xcvr_unused;
        assign xcvr_unused = &{1'b0, xcvr};
        assign pilot_g[0] = {pg[3], pg[2], pg[1], pg[0]};
    end else begin : g_pxn
        logic [NTX-1:0][GW:0] s5_pr;                  // floor and round-up bit, per transceiver
        logic [NTX-1:0][3:0][GW-1:0] pgt;
        for (genvar t = 0; t < NTX; t++) begin : g_t
            wire [NCH-1:0][FW-1:0] own;
            for (genvar c = 0; c < NCH; c++) begin : g_c
                assign own[c] = int'(xcvr[c]) == t ? FW'(full[c]) : '0;
            end
            wire [FW-1:0] tsum;
            sum_alone #(.W(FW), .NA(NCH), .NB(0)) u_tsum (.a(own), .b('0), .y(tsum));
            always_ff @(posedge clk) begin
                s5_pr[t] <= round_even(tsum, shift);
                if (s5_v) begin
                    for (int p = 0; p < 4; p++)
                        if (int'(s5_k) == PILOT_BIN[p]) pgt[t][p] <= pr_sat(s5_pr[t]);
                end
            end
            assign pilot_g[t] = pgt[t];
        end
    end

    // ---- the quotients' operands -----------------------------------------------------------
    wire  [GW:0]    a_sum = {1'b0, pg[0]} + {1'b0, pg[3]};
    wire  [GW:0]    b_sum = {1'b0, pg[1]} + {1'b0, pg[2]};
    wire  [GW:0]    a_op  = a_sum == '0 ? (GW + 1)'(1) : a_sum;  // a pair with no pilot: 1
    wire  [GW:0]    b_op  = b_sum == '0 ? (GW + 1)'(1) : b_sum;

    logic [3:0]  mstep;
    logic        cr;                                 // the tracker's operands ready
    // Over T > 1 the numerators are 48 bits and the spread 58 (its saturation, gate 3b's G0);
    // one transceiver keeps its widths.
    localparam int NW = NTX > 1 ? 48 : 46;          // N_o, N_i
    localparam int DW = NW + 4;                      // d = 9N_o + N_i
    localparam int SW = NTX > 1 ? 58 : 53;           // the spread
    localparam int XW = SW + 3;                      // 5·(spread >> s)
    logic [29:0] po, pi;
    logic [NW-1:0] no, ni;
    logic [36:0] sa;
    logic [SW-1:0] spread;
    logic [DW-1:0] d;
    logic [5:0]  s;
    logic [15:0] dn, nos, nis;
    logic [SW-1:0] sps;
    logic        dz, ovf;
    logic [NUM_W-1:0] num_o, num_i, num_v;
    logic [DEN_W-1:0] den28, den52;

    // One multiplier, 37 × 16 bits, in three stages: the operands chosen by the step are
    // registered, then the products of mb's two bytes, then their sum (mp: the product of the
    // step three before). The order puts each product three steps ahead of its use.
    logic [36:0] ma, mqa;
    logic [15:0] mb, mqb;
    logic [44:0] mph, mpl;
    logic [52:0] mp;
    // The T > 1 sequence (g_link below) drives the multiplier while it runs.
    logic        multi;                               // T > 1 in this packet
    logic        l_done;
    logic [36:0] l_ma;
    logic [15:0] l_mb;
    logic [NW-1:0] l_no, l_ni;
    logic [SW-1:0] l_sp;
    always_comb begin
        unique case (mstep)
            4'd0:    begin ma = 37'(pg[0]); mb = 16'(pg[3]); end
            4'd1:    begin ma = 37'(pg[1]); mb = 16'(pg[2]); end
            4'd2:    begin ma = 37'(gsum);  mb = 16'(a_op);  end
            4'd4:    begin ma = 37'(po);    mb = 16'(b_op);  end
            4'd5:    begin ma = 37'(pi);    mb = 16'(a_op);  end
            4'd6:    begin ma = sa;         mb = 16'(b_op);  end
            default: begin ma = '0;         mb = '0;         end
        endcase
        if (multi) begin
            ma = l_ma;
            mb = l_mb;
        end
    end
    // Each byte's product is a module the synthesis tool maps by itself (lib/mul_alone.sv):
    // inside the flattened design the open flow left them 8.1 ns deep, alone 3.0 ns.
    wire [44:0] mph_w, mpl_w;
    mul_alone #(.AW(37), .BW(8)) u_mul_h (.a(mqa), .b(mqb[15:8]), .y(mph_w));
    mul_alone #(.AW(37), .BW(8)) u_mul_l (.a(mqa), .b(mqb[7:0]),  .y(mpl_w));
    // Its registers move only while the constants are made (every product is issued and read
    // between QUOT's first clock and cr), so that the synthesis can stop their clock.
    always_ff @(posedge clk) begin
        if (state == QUOT && !cr) begin
            mqa <= ma;
            mqb <= mb;
            mph <= mph_w;
            mpl <= mpl_w;
            mp  <= {mph, 8'b0} + 53'(mpl);
        end
    end

    wire [XW-1:0] x5 = {sps, 2'b00} + XW'(sps);      // 5·(spread >> s)
    wire [23:0] y208 = 24'(dn) * 24'd208;            // 52·dn·2^(12 − 10)

    // ---- the tracker's constants over T > 1 transceivers (R0-17 gate 3b) ----------------------
    // Model: link_constants with link_s_bits 16 and link_float (radio_phy::rx_ofdm_fixed).
    // Phase A, six steps a transceiver t: g₀g₃ (step 0), g₁g₂ (1), g₀g₃·(g₀+g₃) (4),
    // g₁g₂·(g₁+g₂) (5); each product tagged, its tag read with it three edges on: S_o, S_i
    // (33 bits) and D_o, D_i (49 bits) summed. Phase B: each of S_o, S_i, D_o, D_i, Σg to 16
    // bits by its own right shift (D at least 1 before and after), then S_o², S_i², Σg·D_o,
    // S_o²·D_i, S_i²·D_o, Σg·D_o·D_i, then N_o and N_i right-aligned to the larger exponent and
    // the spread shifted by the difference of its own, saturated at 2^58 − 1.
    if (NTX == 1) begin : g_link1
        assign multi  = 1'b0;
        assign l_done = 1'b0;
        assign l_ma   = '0;
        assign l_mb   = '0;
        assign l_no   = '0;
        assign l_ni   = '0;
        assign l_sp   = '0;
    end else begin : g_link
        // T: the largest transceiver index in use, + 1.
        logic [2:0] tmax;
        always_comb begin
            tmax = '0;
            for (int c = 0; c < NCH; c++) if (xcvr[c] > tmax) tmax = xcvr[c];
        end
        assign multi = tmax != '0;

        // A product issued in a clock is mp in the third clock after it (the multiplier's
        // three stages); its tag travels with it and is read from tg2 then.
        typedef enum logic [3:0] {T_NONE, T_PO, T_PI, T_DO, T_DI, T_SO2, T_SI2, T_GD,
                                  T_NO, T_NI, T_SP} tag_t;
        tag_t        tag, tg0, tg1, tg2;
        logic        pa, pb;                             // phase A, phase B
        logic [2:0]  lt;                                 // phase A's transceiver
        logic [2:0]  lu;                                 // its step, 0 … 5
        logic [3:0]  lb;                                 // phase B's step, 0 … 14
        logic [29:0] lpo, lpi;
        logic [32:0] so, si;                             // Σ_t g₀g₃, Σ_t g₁g₂
        logic [48:0] dso, dsi;                           // Σ_t g₀g₃(g₀+g₃), Σ_t g₁g₂(g₁+g₂)
        logic [15:0] mso, msi, mdo, mdi, mg;             // the mantissas
        logic [5:0]  ao, ai, bo, bi, cg;                 // their shifts
        logic [31:0] xo, xi, xg;
        logic [47:0] rno, rni, rsp;

        function automatic logic [5:0] cut16(input logic [63:0] v);
            logic [5:0] n;
            n = bitlen64(v);
            cut16 = n > 6'd16 ? n - 6'd16 : 6'd0;
        endfunction

        wire [GW-1:0] g0 = pilot_g[lt][0];
        wire [GW-1:0] g1 = pilot_g[lt][1];
        wire [GW-1:0] g2 = pilot_g[lt][2];
        wire [GW-1:0] g3 = pilot_g[lt][3];
        wire [GW:0]   ga = {1'b0, g0} + {1'b0, g3};
        wire [GW:0]   gb = {1'b0, g1} + {1'b0, g2};
        // A pair no transceiver hears at both ends: D counts as 1 (the model's d.max(1)).
        wire [48:0]   dso1 = dso == '0 ? 49'd1 : dso;
        wire [48:0]   dsi1 = dsi == '0 ? 49'd1 : dsi;
        wire [5:0]    bo_w = cut16(64'(dso1));
        wire [5:0]    bi_w = cut16(64'(dsi1));
        wire [5:0]    ao_w = cut16(64'(so));
        wire [5:0]    ai_w = cut16(64'(si));
        wire [5:0]    cg_w = cut16(64'(gsum));

        always_comb begin
            l_ma = '0;
            l_mb = '0;
            tag  = T_NONE;
            // pa is set in P2DRAIN's last clocks: nothing is issued before QUOT.
            if (pa && state == QUOT) begin
                unique case (lu)
                    3'd0: begin l_ma = 37'(g0);  l_mb = 16'(g3); tag = T_PO; end
                    3'd1: begin l_ma = 37'(g1);  l_mb = 16'(g2); tag = T_PI; end
                    3'd4: begin l_ma = 37'(lpo); l_mb = 16'(ga); tag = T_DO; end
                    3'd5: begin l_ma = 37'(lpi); l_mb = 16'(gb); tag = T_DI; end
                    default: ;
                endcase
            end else if (pb) begin
                unique case (lb)
                    4'd4:  begin l_ma = 37'(mso); l_mb = mso; tag = T_SO2; end
                    4'd5:  begin l_ma = 37'(msi); l_mb = msi; tag = T_SI2; end
                    4'd6:  begin l_ma = 37'(mg);  l_mb = mdo; tag = T_GD;  end
                    4'd8:  begin l_ma = 37'(xo);  l_mb = mdi; tag = T_NO;  end
                    4'd9:  begin l_ma = 37'(xi);  l_mb = mdo; tag = T_NI;  end
                    4'd10: begin l_ma = 37'(xg);  l_mb = mdi; tag = T_SP;  end
                    default: ;
                endcase
            end
        end

        // The alignment: N_o, N_i to the larger exponent, the spread by the difference of its
        // own, saturated at 2^58 − 1 (link_constants' LINK_SPREAD_MAX).
        wire [7:0] eo  = {1'b0, ao, 1'b0} + 8'(bi);
        wire [7:0] ei  = {1'b0, ai, 1'b0} + 8'(bo);
        wire [7:0] top = eo > ei ? eo : ei;
        wire signed [9:0] es = $signed(10'(cg) + 10'(bo) + 10'(bi)) - $signed(10'(top));
        wire [9:0] es_up = 10'(es);
        wire [9:0] es_dn = 10'(-es);
        wire [9:0] sp_n  = 10'(bitlen64(64'(rsp)));
        logic [SW-1:0] sp_al;
        always_comb begin
            if (es >= 0) sp_al = sp_n + es_up > 10'd58 ? '1 : SW'(rsp) << es_up;
            else         sp_al = SW'(rsp >> es_dn);
        end

        always_ff @(posedge clk) begin
            tg0 <= tag;
            tg1 <= tg0;
            tg2 <= tg1;
            if (!rst_n || drop || state != QUOT || !multi || cr) begin
                pa     <= state == P2DRAIN && multi;
                pb     <= 1'b0;
                lt     <= '0;
                lu     <= '0;
                lb     <= '0;
                l_done <= 1'b0;
                so     <= '0;
                si     <= '0;
                dso    <= '0;
                dsi    <= '0;
            end else begin
                unique case (tg2)
                    T_PO:  begin lpo <= mp[29:0]; so <= so + 33'(mp[29:0]); end
                    T_PI:  begin lpi <= mp[29:0]; si <= si + 33'(mp[29:0]); end
                    T_DO:  dso <= dso + 49'(mp[45:0]);
                    T_DI:  dsi <= dsi + 49'(mp[45:0]);
                    T_SO2: xo  <= mp[31:0];
                    T_SI2: xi  <= mp[31:0];
                    T_GD:  xg  <= mp[31:0];
                    T_NO:  rno <= mp[47:0];
                    T_NI:  rni <= mp[47:0];
                    T_SP:  rsp <= mp[47:0];
                    default: ;
                endcase
                if (pa) begin
                    lu <= lu == 3'd5 ? 3'd0 : lu + 3'd1;
                    if (lu == 3'd5) begin
                        lt <= lt + 3'd1;
                        if (lt == tmax) begin
                            pa <= 1'b0;
                            pb <= 1'b1;
                        end
                    end
                end
                if (pb && !l_done) begin
                    lb <= lb + 4'd1;
                    // Step 3: the last D was read at the end of step 2.
                    if (lb == 4'd3) begin
                        {ao, ai, bo, bi, cg} <= {ao_w, ai_w, bo_w, bi_w, cg_w};
                        mso <= 16'(so >> ao_w);
                        msi <= 16'(si >> ai_w);
                        mdo <= 16'(dso1 >> bo_w);
                        mdi <= 16'(dsi1 >> bi_w);
                        mg  <= 16'(gsum >> cg_w);
                    end
                    if (lb == 4'd14) begin
                        l_no   <= NW'(rno >> (top - eo));
                        l_ni   <= NW'(rni >> (top - ei));
                        l_sp   <= sp_al;
                        l_done <= 1'b1;
                    end
                end
            end
        end
    end

    // ---- the divider's jobs ----------------------------------------------------------------
    logic       waiting;
    logic [2:0] cur_job;
    logic [2:0] next_job;                            // 0 … 3, then 4: the requests
    logic       pend;
    logic [1:0] pmod;

    // The next job is asked on the edge that brings the last one's quotient (the divider is
    // free then): a division every qbits + 2 clocks.
    wire       freed = waiting && div_done;
    wire [2:0] nj    = freed && !cur_job[2] ? cur_job + 3'd1 : next_job;
    wire job_ok = (!waiting || freed) &&
                  ((state == QUOT && !nj[2] && (nj == 3'd0 || cr)) || (state == READY && pend));

    always_ff @(posedge clk) begin
        chan_valid <= 1'b0;
        q_valid    <= 1'b0;
        div_start  <= 1'b0;
        if (!rst_n || drop) begin
            state   <= IDLE;
            s1_v    <= 1'b0;
            s2_v    <= 1'b0;
            s3_v    <= 1'b0;
            s4_v    <= 1'b0;
            s5_v    <= 1'b0;
            waiting <= 1'b0;
            pend    <= 1'b0;
            cr      <= 1'b0;
        end else begin
            // stage 0 → 1
            s1_v      <= t2_in || p2_issue;
            s1_p1     <= t2_in;
            s1_k      <= t2_in ? bin_idx : ra;
            // 1 → 2 → 3 → 4 → 5
            s2_v  <= s1_v;
            s2_p1 <= s1_p1;
            s2_k  <= s1_k;
            s3_v  <= s2_v;
            s3_p1 <= s2_p1;
            s3_k  <= s2_k;
            s4_v    <= s3_v;
            s4_p1   <= s3_p1;
            s4_k    <= s3_k;
            s5_v     <= s4_v && !s4_p1;
            s5_k     <= s4_k;
            s5_floor <= fl;
            s5_up    <= up;
            if (s4_v && s4_p1 && s4_full > largest) largest <= s4_full;
            if (s5_v) begin
                gsum <= gsum_a;
            end

            unique case (state)
                IDLE, READY: if (t1_wr) begin
                    state   <= LOAD;
                    largest <= '0;
                    t2cnt   <= '0;
                    pend    <= 1'b0;
                    cr      <= 1'b0;
                end
                LOAD: if (t2_in) begin
                    // The first pass ends on T2's 52nd used bin.
                    t2cnt <= t2cnt + 6'd1;
                    if (t2cnt == 6'd51) state <= DRAIN;
                end
                DRAIN: if (!s1_v && !s2_v && !s3_v && !s4_v) begin
                    shift <= bitlen64(64'(largest)) > 6'(U_BITS - 1)
                             ? 5'(bitlen64(64'(largest)) - 6'(U_BITS - 1)) : 5'd0;
                    state <= PASS2;
                    ra    <= 6'd1;
                    gsum  <= '0;
                end
                PASS2: begin
                    ra <= ra == 6'd26 ? 6'd38 : ra + 6'd1;
                    if (ra == 6'd63) state <= P2DRAIN;
                end
                P2DRAIN: if (!s1_v && !s2_v && !s3_v && !s4_v && !s5_v) begin
                    gsum_n     <= 5'(bitlen64(64'(gsum)));
                    chan_valid <= 1'b1;
                    state      <= QUOT;
                    mstep      <= 4'd0;
                    next_job   <= 3'd0;
                end
                default: ;
            endcase

            // The tracker's products and shifts, one step a clock from QUOT's first.
            // Over T > 1, g_link makes N_o, N_i and the spread; the steps from 10 on are shared.
            if (state == QUOT && !cr && multi && mstep < 4'd10) begin
                if (l_done) begin
                    no     <= l_no;
                    ni     <= l_ni;
                    spread <= l_sp;
                    mstep  <= 4'd10;
                end
            end else if (state == QUOT && !cr) begin
                mstep <= mstep + 4'd1;
                unique case (mstep)
                    4'd3: po <= mp[29:0];
                    4'd4: pi <= mp[29:0];
                    4'd5: sa <= mp[36:0];
                    4'd7: no <= NW'(mp[45:0]);
                    4'd8: ni <= NW'(mp[45:0]);
                    4'd9: spread <= SW'(mp);
                    4'd10: d <= DW'({no, 3'b000}) + DW'(no) + DW'(ni);
                    4'd11: s <= bitlen64(64'(d)) > 6'(M_BITS) ? bitlen64(64'(d)) - 6'(M_BITS) : 6'd0;
                    4'd12: begin
                        dn  <= 16'(d >> s);
                        nos <= 16'(no >> s);
                        nis <= 16'(ni >> s);
                        sps <= spread >> s;
                        dz  <= d == '0;
                    end
                    4'd13: begin
                        // (3·no' << (K + 1)) + 14·dn over 28·dn: the coefficient rounded half up.
                        num_o <= (NUM_W'(nos) * NUM_W'(3) << (K_FRAC + 1)) + NUM_W'(dn) * NUM_W'(14);
                        num_i <= (NUM_W'(nis) << (K_FRAC + 1)) + NUM_W'(dn) * NUM_W'(14);
                        den28 <= DEN_W'(dn) * DEN_W'(28);
                        den52 <= DEN_W'(dn) * DEN_W'(52);
                        ovf   <= x5 >= XW'(y208);
                        num_v <= NUM_W'(x5) << V_FRAC;
                        cr    <= 1'b1;
                    end
                    default: ;
                endcase
            end

            // Requests for a data scale.
            if (scale_req && (state == QUOT || state == READY)) begin
                pend <= 1'b1;
                pmod <= scale_mod;
            end

            // A division done: the quotient, with the cases the model replaces.
            if (div_done && waiting) begin
                waiting <= 1'b0;
                q_valid <= 1'b1;
                q_job   <= cur_job;
                if (cur_job == 3'd0 || cur_job[2]) q_value <= gsum == '0 ? '0 : div_quot;
                else if (dz) q_value <= '0;
                else if (cur_job == 3'd3) q_value <= ovf ? Q_W'((1 << VAR_Q) - 1) : div_quot;
                else q_value <= div_quot;
                if (!cur_job[2]) begin
                    next_job <= cur_job + 3'd1;
                    if (cur_job == 3'd3) state <= READY;
                end
            end

            // A division asked.
            if (job_ok) begin
                waiting   <= 1'b1;
                div_start <= 1'b1;
                if (state == READY) begin
                    cur_job   <= 3'd4 + 3'(pmod);
                    div_num   <= NUM_W'(SCALE_A[pmod]) << gsum_n;
                    div_den   <= DEN_W'(gsum);
                    div_qbits <= QB_W'(SCALE_Q[pmod]);
                    pend      <= 1'b0;
                end else begin
                    cur_job <= nj;
                    unique case (nj)
                        3'd0: begin
                            div_num   <= NUM_W'(SCALE_A[0]) << gsum_n;
                            div_den   <= DEN_W'(gsum);
                            div_qbits <= QB_W'(SCALE_Q[0]);
                        end
                        3'd1: begin
                            div_num   <= num_o;
                            div_den   <= den28;
                            div_qbits <= QB_W'(COEF_Q);
                        end
                        3'd2: begin
                            div_num   <= num_i;
                            div_den   <= den28;
                            div_qbits <= QB_W'(COEF_Q);
                        end
                        default: begin
                            div_num   <= ovf ? '0 : num_v;
                            div_den   <= den52;
                            div_qbits <= QB_W'(VAR_Q);
                        end
                    endcase
                end
            end
        end
    end

`ifndef SYNTHESIS
    always_ff @(posedge clk)
        if (rst_n && !drop && bin_valid && used) begin
            if (!bin_t2 && !open_t1) $error("rx_channel_n: T1 bin %0d in state %0d", bin_idx, state);
            if (bin_t2 && state != LOAD) $error("rx_channel_n: T2 bin %0d in state %0d", bin_idx, state);
            if (t1_wr && s1_v && s1_p1) $error("rx_channel_n: T1 bin while T2's write is pending");
        end
    // One data-scale request outstanding, and only while the packet's channel exists.
    always_ff @(posedge clk)
        if (rst_n && !drop && scale_req) begin
            if (state != QUOT && state != READY) $error("rx_channel_n: scale_req in state %0d", state);
            if (t1_wr) $error("rx_channel_n: scale_req on the next packet's first bin");
            if (pend) $error("rx_channel_n: scale_req while one is pending");
            if (waiting && cur_job[2]) $error("rx_channel_n: scale_req while a data scale is divided");
        end
`endif
endmodule

`default_nettype wire
