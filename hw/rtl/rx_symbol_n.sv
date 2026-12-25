// The symbol block over NCH chains on NTX transceivers (ADR 0013, decisions 1 to 4; R0-17):
// rx_symbol's block (whose header has the function, the protocol and the latencies for one
// chain) split into a slice per chain (rx_sym_slice.sv: its two slots and Z_i·Hs_i* at full
// width) and this back half. Architecture: docs/gates/rx_symbol.md, G0 2026-12-15.
// Golden model: radio_phy::rx_ofdm_fixed::{link_symbol_pilots, link_symbol_from_bins} (one
// chain: symbol_pilots, symbol_from_bins). Gate G3: make -C hw rx_symbol (one chain, through
// rx_symbol.sv), make -C hw rx_symbol_n (2, 4, 8 chains).
//
// What changes over N chains, T = 1 + the largest xcvr (every transceiver below it has a chain;
// asserted on chan_valid), T ≤ NTX ≤ 6 (real time, G0):
//   bins: every chain's bin in the same clock, bin_re[c], bin_im[c], one index;
//   products: each transceiver's u_t = Σ_{c: xcvr[c] = t} Z_c·Hs_c* (masked sum_alone), its
//             shift and U bits, written in place into the slot of its leader (its first chain);
//             the other chains' slots are free after the products pass;
//   pilots:   pil_valid in T beats, one a clock, pil_t = 0 .. T − 1 (transceiver 0's at
//             rx_symbol's edge);
//   rotation: each transceiver's pilots from its leader, rotated by −c·θ and summed (4·T reads);
//             then T requests to the CORDIC in turn, phi_valid with phi_tx and φ_t for each;
//             the soft pass reads a subcarrier's T leaders' words one a clock, rotates each by
//             −(φ_t + c·θ) and sums them wide (U + 3 bits), saturated to U before the demapper:
//             soft_valid one a T clocks.
// A symbol's products start only while pil_ready (rx_track_n holds no pilot set); its pilots'
// latency counts from that edge too. θ for a data symbol may come only after the last of its
// pilot beats. xcvr is held through a
// packet. With NCH = NTX = 1 this is rx_symbol to the bit and to the cycle (ADR 0013
// decision 3; rx_symbol.sv is that wrapper).

`default_nettype none

module rx_symbol_n
    import rx_channel_pkg::*;
    import rx_front_rom_pkg::*;
    import rx_symbol_pkg::*;
#(
    parameter int NCH = 1,                               // chains, 1 to 8
    parameter int NTX = 1                                // transceivers, 1 to min(NCH, 6)
) (
    input  wire                              clk,
    input  wire                              rst_n,
    input  wire                              drop,
    // bins from the chains' fft64s, in lockstep
    input  wire                              bin_valid,
    input  wire        [5:0]                 bin_idx,
    input  wire signed [NCH-1:0][W_BITS-1:0] bin_re,
    input  wire signed [NCH-1:0][W_BITS-1:0] bin_im,
    output logic                             bins_ok,
    input  wire        [NCH-1:0][2:0]        xcvr,       // chain c's transceiver, held
    // the channel
    input  wire                              chan_valid,
    input  wire        [4:0]                 chan_shift,
    input  wire        [4:0]                 chan_n,
    output logic                             hs_re,
    output logic       [5:0]                 hs_raddr,
    input  wire signed [NCH-1:0][HS_BITS-1:0] hs_rdata_re,
    input  wire signed [NCH-1:0][HS_BITS-1:0] hs_rdata_im,
    output logic                             g_re,
    output logic       [5:0]                 g_raddr,
    input  wire        [U_BITS-2:0]          g_rdata,
    // the soft scales, the data's modulation
    input  wire                              scale_valid,
    input  wire        [1:0]                 scale_mod,
    input  wire        [SQ_BITS-1:0]         scale_q,
    input  wire                              mod_valid,
    input  wire        [1:0]                 data_mod,
    // the tracker
    output logic                             pil_valid,
    output logic       [2:0]                 pil_t,
    input  wire                              pil_ready,  // the tracker holds no set
    output logic signed [PILOT_BITS-1:0]     pil_re [4],
    output logic signed [PILOT_BITS-1:0]     pil_im [4],
    input  wire                              theta_valid,
    input  wire signed [NCO_PHASE_BITS:0]    theta,
    // the CORDIC
    output logic                             cr_valid,
    output logic signed [CORDIC_IN_BITS-1:0] cr_re,
    output logic signed [CORDIC_IN_BITS-1:0] cr_im,
    input  wire                              cr_take,
    input  wire                              ca_valid,
    input  wire signed [ANGLE_BITS-1:0]      ca_angle,
    // out
    output logic                             phi_valid,
    output logic       [2:0]                 phi_tx,
    output logic signed [NCO_PHASE_BITS-1:0] phi,
    output logic                             soft_valid,
    output logic       [5:0]                 soft_j,
    output logic       [1:0]                 soft_mod,
    output logic                             soft_last,
    output logic signed [SOFT_BITS-1:0]      soft_v [6]
);
    if (NCH < 1 || NCH > 8 || NTX < 1 || NTX > NCH || NTX > 6) begin : g_bad
        $error("rx_symbol_n: 1 <= NTX <= min(NCH, 6), NCH <= 8");
    end
    localparam int P  = NCO_PHASE_BITS;
    localparam int L  = NCO_LUT_BITS;
    localparam int Q  = NCO_AMP_BITS;
    localparam int A  = ANGLE_BITS;
    localparam int U  = U_BITS;
    localparam int W  = W_BITS;
    localparam int ZH = W + HS_BITS + 1;            // Z·Hs* summed: 35
    localparam int FW = ZH + $clog2(NCH);           // Σ over a transceiver's chains
    localparam int AW = U + 3;                      // Σ_t of rotated words (T ≤ 6 < 8)
    localparam int PB = PILOT_BITS;                 // 17
    localparam int RW = PB + Q;                     // a·e^(jφ) summed: 28
    localparam int GW = U - 1;                      // a gain: 15
    localparam int TW = GW + KAPPA_BITS;                // g·κ: 24
    localparam int TH = TW - KAPPA_FRAC + 1;            // a threshold, signed: 15
    localparam int MW = U + 1;                      // a demapper value: 17
    localparam int MG = U + SQ_BITS;                // |m|·q: 36
    localparam int SW = U + 2;                      // the pilots' sum: 18
    localparam logic [P-1:0] HALF = P'(1) << (P - L - 1);

    // ---- polarity, subcarrier tables ------------------------------------------------------
    function automatic logic [5:0] seq_bin(input logic [5:0] k);   // the products' order
        seq_bin = '0;
        for (int i = 0; i < 4; i++)  if (int'(k) == i)     seq_bin = 6'(PILOT_BIN[i]);
        for (int i = 0; i < 48; i++) if (int'(k) == i + 4) seq_bin = 6'(DATA_BIN[i]);
    endfunction
    function automatic logic [5:0] data_bin(input logic [5:0] j);
        data_bin = '0;
        for (int i = 0; i < 48; i++) if (int'(j) == i) data_bin = 6'(DATA_BIN[i]);
    endfunction
    function automatic logic signed [5:0] data_c(input logic [5:0] j);
        data_c = '0;
        for (int i = 0; i < 48; i++) if (int'(j) == i) data_c = 6'(DATA_C[i]);
    endfunction
    function automatic logic signed [5:0] pilot_c(input logic [1:0] k);
        pilot_c = '0;
        for (int i = 0; i < 4; i++) if (int'(k) == i) pilot_c = 6'(PILOT_C[i]);
    endfunction
    // The demapper's constants of a modulation (0 where it has no such fold).
    function automatic logic [KAPPA_BITS-1:0] k_hi(input logic [1:0] m);
        k_hi = '0;
        for (int i = 0; i < 4; i++) if (int'(m) == i) k_hi = KAPPA_BITS'(K_HI[i]);
    endfunction
    function automatic logic [KAPPA_BITS-1:0] k_lo(input logic [1:0] m);
        k_lo = '0;
        for (int i = 0; i < 4; i++) if (int'(m) == i) k_lo = KAPPA_BITS'(K_LO[i]);
    endfunction

    // ---- packet state -------------------------------------------------------------------
    logic             chan_ok;
    logic [4:0]       shift_r, n_r;
    logic [3:0]       q_ok;
    logic [SQ_BITS-1:0] q_val [4];
    logic             mod_ok;
    logic [1:0]       dmod;
    logic             th_full;
    logic             pb_run;              // pilot beats left after transceiver 0's
    logic [2:0]       pb_t;
    logic signed [PB-1:0] pil_buf_re [NTX][4], pil_buf_im [NTX][4];
    logic [P-1:0]     th_buf;

    // ---- slots --------------------------------------------------------------------------
    typedef enum logic [1:0] {S_EMPTY, S_FILL, S_FULL, S_PROD} slot_t;
    slot_t      st [2];
    logic       sl_neg [2];      // the slot's polarity p_n = −1
    logic       sl_sig [2];      // the slot holds SIGNAL
    logic       wsel, psel, rsel;
    logic [5:0] fill_cnt;
    logic [6:0] wpol;            // the next symbol's polarity index, modulo 127
    logic       wfirst;          // the next symbol is SIGNAL

    assign bins_ok = st[wsel] == S_EMPTY || st[wsel] == S_FILL;
    wire bin_wr  = bin_valid && L_USED[bin_idx] && bins_ok;
    wire bin_end = bin_wr && fill_cnt == 6'd51;

    // ---- the products engine ------------------------------------------------------------
    logic       p_run, p_wait;   // issuing; waiting for the last write
    logic [5:0] p_cnt;
    // pil_ready: the tracker's sets are free, so this symbol's beats (10 edges on) overwrite
    // nothing a step still reads (docs/gates/rx_track.md, 2026-12-16).
    wire        p_start = !p_run && !p_wait && st[psel] == S_FULL && chan_ok && pil_ready;
    wire        p_issue = p_run;
    wire [5:0]  p_addr  = seq_bin(p_cnt);

    // ---- the rotation engine ------------------------------------------------------------
    typedef enum logic [2:0] {R_IDLE, R_PIL, R_SUM, R_CORD, R_SCALE, R_SOFT} rstate_t;
    rstate_t    rs;
    logic [5:0] r_cnt;
    logic       cur_neg, cur_sig;
    logic [P-1:0] th_cur;
    logic [1:0] cur_mod;
    logic [SQ_BITS-1:0] cur_q;
    logic [4:0] cur_down;
    logic [4:0] pil_seen;        // pilots summed, 4 a transceiver
    logic signed [SW-1:0] sum_re [NTX], sum_im [NTX];
    logic [2:0] r_t;             // the issue's transceiver
    logic [2:0] ct;              // the next answer's transceiver
    logic [2:0] cq;              // the request's transceiver
    logic [P-1:0] phi_t [NTX];   // each transceiver's φ
    // ---- the link's map: each transceiver's leader (its first chain), T − 1 ------------
    logic [2:0]     lead [NTX];
    logic [NCH-1:0] is_lead;
    logic [2:0]     n_tx_m1;
    always_comb begin
        for (int t = 0; t < NTX; t++) lead[t] = '0;
        for (int c = NCH - 1; c >= 0; c--) begin
            for (int t = 0; t < NTX; t++) if (int'(xcvr[c]) == t) lead[t] = 3'(c);
        end
        is_lead = '0;
        n_tx_m1 = '0;
        for (int c = 0; c < NCH; c++) begin
            for (int t = 0; t < NTX; t++) begin
                if (int'(xcvr[c]) == t && int'(lead[t]) == c) is_lead[c] = 1'b1;
            end
            if (xcvr[c] > n_tx_m1) n_tx_m1 = xcvr[c];
        end
    end
    logic [2:0] r_lead;          // the issue's leader
    always_comb begin
        r_lead = '0;
        for (int t = 0; t < NTX; t++) if (int'(r_t) == t) r_lead = lead[t];
    end
    wire r_tlast = r_t == n_tx_m1;
    wire        r_go    = rs == R_IDLE && st[rsel] == S_PROD && (th_full || theta_valid);
    wire        r_pil   = rs == R_PIL;
    wire        r_soft  = rs == R_SOFT;
    wire        r_issue = r_pil || r_soft;
    wire [5:0]  r_addr  = r_pil ? 6'(PILOT_BIN[0]) : data_bin(r_cnt);
    // the pilot's bin by its index (r_addr's for the pilots)
    logic [5:0] pil_addr;
    always_comb begin
        pil_addr = '0;
        for (int i = 0; i < 4; i++) if (int'(r_cnt[1:0]) == i) pil_addr = 6'(PILOT_BIN[i]);
    end
    wire [5:0]  r_raddr = r_pil ? pil_addr : r_addr;
    wire [1:0]  sym_mod = cur_sig ? 2'd0 : dmod;
    wire        scale_in = (cur_sig || mod_ok) && q_ok[sym_mod];

    // ---- the slices: each chain's slots and its product Z_i·Hs_i* ----------------------
    logic                 p4_v, p4_last;
    logic                 p4_slot;
    logic [5:0]           p4_addr;
    logic signed [U-1:0]  p4_re [NTX], p4_im [NTX];
    logic [2*W-1:0]       rd [NCH][2];
    logic signed [ZH-1:0] prod_re [NCH], prod_im [NCH];
    logic                 p1_slot;
    logic                 p1_v, pq_v, p2_v, p3_v;

    for (genvar c = 0; c < NCH; c++) begin : g_slice
        // u_t goes to its leader's slot; the rotation reads only the leader it works on.
        logic signed [U-1:0] w_re, w_im;
        always_comb begin
            w_re = '0;
            w_im = '0;
            for (int t = 0; t < NTX; t++) begin
                if (int'(xcvr[c]) == t) begin
                    w_re = p4_re[t];
                    w_im = p4_im[t];
                end
            end
        end
        rx_sym_slice u_slice (
            .clk, .rst_n, .drop,
            .bin_we(bin_wr), .bin_slot(wsel), .bin_idx,
            .bin_re(bin_re[c]), .bin_im(bin_im[c]),
            .p_re(p_issue), .p_slot(psel), .p_addr, .p1_slot,
            .p1_v, .pq_v, .p2_v,
            .hs_re(hs_rdata_re[c]), .hs_im(hs_rdata_im[c]),
            .u_we(p4_v && is_lead[c]), .u_sel(p4_slot), .u_addr(p4_addr),
            .u_wre(w_re), .u_wim(w_im),
            .r_re(r_issue && int'(r_lead) == c), .r_slot(rsel), .r_addr(r_raddr),
            .rd(rd[c]), .prod_re(prod_re[c]), .prod_im(prod_im[c])
        );
    end

    assign hs_re    = p_issue;
    assign hs_raddr = p_addr;
    assign g_re     = r_soft;
    assign g_raddr  = r_addr;

    // ---- the products pipeline ----------------------------------------------------------
    // The data are the slices' (pq, p2, then prod at p3's edge); here the tags.
    logic [5:0]           p1_k, p1_addr;
    logic                 pq_slot;
    logic [5:0]           pq_k, pq_addr;
    logic                 p2_slot;
    logic [5:0]           p2_k, p2_addr;
    logic                 p3_slot;
    logic [5:0]           p3_k, p3_addr;
    logic [5:0]           p4_k;

    // v / 2^s half to even (s ≤ 19), saturated to U bits.
    function automatic logic signed [U-1:0] narrow_u(input logic signed [FW-1:0] v,
                                                     input logic [4:0] s);
        logic signed [FW-1:0] fl;
        logic [FW-1:0]        mask;
        logic                 half, sticky, up;
        logic signed [FW:0]   r;
        fl     = v >>> s;
        mask   = (FW'(1) << s) - FW'(1);
        half   = s != 0 && v[6'(s) - 6'd1];
        sticky = s > 1 && ((v & (mask >> 1)) != '0);
        up     = half && (sticky || fl[0]);
        r      = (FW+1)'(fl) + (FW+1)'(up);
        if (r > (FW+1)'((1 << (U - 1)) - 1))   narrow_u = U'((1 << (U - 1)) - 1);
        else if (r < -(FW+1)'(1 << (U - 1)))   narrow_u = U'(-(1 << (U - 1)));
        else                                   narrow_u = r[U-1:0];
    endfunction

    // Each transceiver's u_t: its chains' products summed (masked, sum_alone: one tree, ADR
    // 0011), then the shift and U bits. One chain: the sum is the product.
    for (genvar t = 0; t < NTX; t++) begin : g_tsum
        logic [NCH-1:0][FW-1:0] own_re, own_im;
        logic [FW-1:0]          ts_re, ts_im;
        for (genvar c = 0; c < NCH; c++) begin : g_own
            assign own_re[c] = int'(xcvr[c]) == t ? FW'(prod_re[c]) : '0;
            assign own_im[c] = int'(xcvr[c]) == t ? FW'(prod_im[c]) : '0;
        end
        sum_alone #(.W(FW), .NA(NCH), .NB(0)) u_sre (.a(own_re), .b('0), .y(ts_re));
        sum_alone #(.W(FW), .NA(NCH), .NB(0)) u_sim (.a(own_im), .b('0), .y(ts_im));
        always_ff @(posedge clk) if (p3_v) begin
            p4_re[t] <= narrow_u(signed'(ts_re), shift_r);
            p4_im[t] <= narrow_u(signed'(ts_im), shift_r);
        end
    end

    // A stage is written only when it takes a word, so that the synthesis can stop its clock
    // (ADR 0004); the same in the rotation's pipeline below.
    always_ff @(posedge clk) begin
        if (p_issue) begin p1_k <= p_cnt; p1_addr <= p_addr;  p1_slot <= psel;    end
        if (p1_v)    begin pq_k <= p1_k;  pq_addr <= p1_addr; pq_slot <= p1_slot; end
        if (pq_v)    begin p2_k <= pq_k;  p2_addr <= pq_addr; p2_slot <= pq_slot; end
        if (p2_v)    begin p3_k <= p2_k;  p3_addr <= p2_addr; p3_slot <= p2_slot; end
        if (p3_v) begin
            p4_k <= p3_k;
            p4_addr <= p3_addr;
            p4_slot <= p3_slot;
            p4_last <= p3_k == 6'd51;
        end
    end

    // ---- the rotation pipeline ----------------------------------------------------------
    // issue → r1 (the store's word, g, the phase) → r2 (a, the table) → r3 (products) →
    // r4 (v, thresholds; the pilots summed) → r5 (demapper) → r6 (|m|·q) → r7 (out).
    logic                 r1_v, r1_pil, r1_neg, r1_slot;
    logic                 r1_first, r1_last, r2_first, r2_last, r3_first, r3_last;
    logic [2:0]           r1_t, r2_t, r3_t, r4_t, r1_lead;
    logic [5:0]           r1_j;
    logic [L-1:0]         r1_tab;
    logic                 r2_v, r2_pil;
    logic [5:0]           r2_j;
    logic signed [PB-1:0] r2_are, r2_aim;
    logic signed [Q-1:0]  r2_cr, r2_ci;
    logic [GW-1:0]        r2_g;
    logic                 r3_v, r3_pil;
    logic [5:0]           r3_j;
    logic signed [RW-1:0] r3_rr, r3_ii, r3_ri, r3_ir;
    logic [TW-1:0]        r3_thi, r3_tlo;
    logic                 r4_v, r4_pil;
    logic [5:0]           r4_j;
    logic signed [U-1:0]  r4_re, r4_im;
    logic signed [TH-1:0] r4_thi, r4_tlo;
    logic                 r5_v;
    logic [5:0]           r5_j;
    logic signed [MW-1:0] r5_m [6];
    logic                 r6_v;
    logic [5:0]           r6_j;
    logic [MG-1:0]        r6_mag [6];
    logic [5:0]           r6_neg;
    // |m|·q, each a module the synthesis tool maps by itself (lib/absmul_alone.sv): one
    // endpoint of these was the open flow's last short of 160 MHz inside the flattened design.
    // |m| ≤ 2^(U−1) (G0), so MG bits hold the product.
    wire [MG-1:0]         r6_mag_w [6];
    for (genvar gi = 0; gi < 6; gi++) begin : g_absmul
        absmul_alone #(.MW(MW), .QW(SQ_BITS), .YW(MG)) u_am (
            .m(r5_m[gi]), .q(cur_q), .y(r6_mag_w[gi])
        );
    end

    // The issue's phase: −c·θ for a pilot, −(φ + c·θ) for a data subcarrier, + half a step.
    wire signed [5:0] r_c   = r_pil ? pilot_c(r_cnt[1:0]) : data_c(r_cnt);
    // c·θ modulo 2^P (θ's low P bits, read as signed: the same low P bits of the product)
    // and the three-term sum, each a module the synthesis tool maps by itself
    // (lib/smul_alone.sv, lib/sum_alone.sv; ADR 0011): with the coefficient's table in front
    // they were a path of 57 pins in the receiver whole (silicon_probe.md, 2026-12-01).
    wire signed [P+5:0] r_cth;
    smul_alone #(.AW(6), .BW(P)) u_r_cth (.a(r_c), .b(signed'(th_cur)), .y(r_cth));
    logic [P-1:0]     r_phi;
    always_comb begin
        r_phi = '0;
        for (int t = 0; t < NTX; t++) if (!r_pil && int'(r_t) == t) r_phi = phi_t[t];
    end
    wire [P-1:0]      r_ph;
    sum_alone #(.W(P), .NA(1), .NB(2)) u_r_ph (.a(HALF), .b({r_phi, r_cth[P-1:0]}), .y(r_ph));
    // the pilot's sign: the polarity times the base sign
    wire              r_neg = r_pil && (cur_neg ^ PILOT_BASE_NEG[r_cnt[1:0]]);

    // the leader's word
    logic [2*W-1:0] r1_word;
    always_comb begin
        r1_word = '0;
        for (int c = 0; c < NCH; c++) if (int'(r1_lead) == c) r1_word = rd[c][r1_slot];
    end
    wire signed [U-1:0] u_re = r1_word[2*W-1:W];
    wire signed [U-1:0] u_im = r1_word[W-1:0];
    wire [L-1:0] tab = r1_tab;
    // The table in a module kept through synthesis, so that r1_tab stays in front of it
    // (nco_table.sv has the measurement).
    wire signed [Q-1:0] tc, ts;
    nco_table u_tab (.r(tab[L-3:0]), .c(tc), .s(ts));

    // The rotation's four products and the two thresholds g·κ, each a module the synthesis
    // tool maps by itself (lib/smul_alone.sv, lib/mul_alone.sv, ADR 0011): exact in PB + Q
    // and in GW + KAPPA_BITS bits.
    wire signed [RW-1:0] r3_rr_w, r3_ii_w, r3_ri_w, r3_ir_w;
    smul_alone #(.AW(PB), .BW(Q)) u_r3_rr (.a(r2_are), .b(r2_cr), .y(r3_rr_w));
    smul_alone #(.AW(PB), .BW(Q)) u_r3_ii (.a(r2_aim), .b(r2_ci), .y(r3_ii_w));
    smul_alone #(.AW(PB), .BW(Q)) u_r3_ri (.a(r2_are), .b(r2_ci), .y(r3_ri_w));
    smul_alone #(.AW(PB), .BW(Q)) u_r3_ir (.a(r2_aim), .b(r2_cr), .y(r3_ir_w));
    wire [TW-1:0] r3_thi_w, r3_tlo_w;
    mul_alone #(.AW(GW), .BW(KAPPA_BITS)) u_r3_thi (.a(r2_g), .b(k_hi(cur_mod)), .y(r3_thi_w));
    mul_alone #(.AW(GW), .BW(KAPPA_BITS)) u_r3_tlo (.a(r2_g), .b(k_lo(cur_mod)), .y(r3_tlo_w));
    // The rotation's sums and their narrowing, each a module the synthesis tool maps by
    // itself (lib/addround_alone.sv): rr − ii and ri + ir, rounded and saturated to U bits.
    logic signed [U-1:0] v_re, v_im;
    addround_alone #(.W(RW), .SHIFT(Q - 1), .OUT_W(U), .SUB(1'b1)) u_rv_re (
        .a(r3_rr), .b(r3_ii), .y(v_re)
    );
    addround_alone #(.W(RW), .SHIFT(Q - 1), .OUT_W(U), .SUB(1'b0)) u_rv_im (
        .a(r3_ri), .b(r3_ir), .y(v_im)
    );
    // Σ_t of the rotated words, wide, saturated to U bits (one transceiver: the word itself).
    logic signed [U-1:0] vs_re, vs_im;
    if (NTX == 1) begin : g_one
        assign vs_re = v_re;
        assign vs_im = v_im;
        logic unused_t;
        assign unused_t = ^{r3_first, r3_t, r4_t};
    end else begin : g_acc
        logic signed [AW-1:0] acc_re, acc_im;
        logic [AW-1:0]        nx_re, nx_im;
        sum_alone #(.W(AW), .NA(2), .NB(0)) u_are (
            .a({r3_first ? '0 : acc_re, AW'(v_re)}), .b('0), .y(nx_re));
        sum_alone #(.W(AW), .NA(2), .NB(0)) u_aim (
            .a({r3_first ? '0 : acc_im, AW'(v_im)}), .b('0), .y(nx_im));
        function automatic logic signed [U-1:0] sat_u(input logic signed [AW-1:0] v);
            if (v > AW'((1 << (U - 1)) - 1))  sat_u = U'((1 << (U - 1)) - 1);
            else if (v < -AW'(1 << (U - 1)))  sat_u = U'(-(1 << (U - 1)));
            else                              sat_u = v[U-1:0];
        endfunction
        assign vs_re = sat_u(signed'(nx_re));
        assign vs_im = sat_u(signed'(nx_im));
        always_ff @(posedge clk) if (r3_v) begin
            acc_re <= signed'(nx_re);
            acc_im <= signed'(nx_im);
        end
    end
    logic signed [TH-1:0] thi, tlo;
    round_sat #(.IN_W(TW + 1), .SHIFT(KAPPA_FRAC), .OUT_W(TH)) u_thi (.in({1'b0, r3_thi}), .out(thi));
    round_sat #(.IN_W(TW + 1), .SHIFT(KAPPA_FRAC), .OUT_W(TH)) u_tlo (.in({1'b0, r3_tlo}), .out(tlo));

    // The demapper of one axis: −v, |v| − t_hi, ||v| − t_hi| − t_lo.
    logic signed [MW-1:0] m0_re, m1_re, m2_re, m0_im, m1_im, m2_im;
    // The two folds of an axis, each a module the synthesis tool maps by itself
    // (lib/abssub_alone.sv, ADR 0011): in the block's body the four carry chains of an axis
    // were the receiver's least path in one seed (silicon_probe.md, 2026-12-01).
    assign m0_re = -MW'(r4_re);
    assign m0_im = -MW'(r4_im);
    abssub_alone #(.W(MW)) u_m1_re (.a(MW'(r4_re)), .b(MW'(r4_thi)), .y(m1_re));
    abssub_alone #(.W(MW)) u_m1_im (.a(MW'(r4_im)), .b(MW'(r4_thi)), .y(m1_im));
    abssub_alone #(.W(MW)) u_m2_re (.a(m1_re), .b(MW'(r4_tlo)), .y(m2_re));
    abssub_alone #(.W(MW)) u_m2_im (.a(m1_im), .b(MW'(r4_tlo)), .y(m2_im));

    // The scale and the clip: (|m|·q + 2^(down−1)) >> down, at most SOFT_MAX.
    // Each of the six in a module of its own (lib/shclip_alone.sv, ADR 0011), its sign with it.
    logic signed [SOFT_BITS-1:0] r7_w [6];
    if (SOFT_MAX != (1 << (SOFT_BITS - 1)) - 1) begin : g_soft_max
        $error("shclip_alone clips at 2^(SOFT_BITS-1) - 1, the package's SOFT_MAX is another");
    end
    for (genvar gi = 0; gi < 6; gi++) begin : g_clip
        shclip_alone #(.W(MG), .OUT_W(SOFT_BITS)) u_c (
            .mag(r6_mag[gi]), .down(cur_down), .neg(r6_neg[gi]), .y(r7_w[gi]));
    end

    always_ff @(posedge clk) begin
        // r1
        if (r_issue) begin
            r1_tab <= r_ph[P-1 -: L];
            r1_j   <= r_cnt;
            r1_pil <= r_pil;
            r1_neg <= r_neg;
            r1_slot <= rsel;
            r1_t    <= r_t;
            r1_lead <= r_lead;
            r1_first <= r_pil || r_t == '0;
            r1_last  <= r_pil || r_tlast;
        end
        // r2
        if (r1_v) begin
            r2_are <= r1_pil && r1_neg ? -PB'(u_re) : PB'(u_re);
            r2_aim <= r1_pil && r1_neg ? -PB'(u_im) : PB'(u_im);
            unique case (tab[L-1 -: 2])
                2'd0: begin r2_cr <= tc;  r2_ci <= ts;  end
                2'd1: begin r2_cr <= -ts; r2_ci <= tc;  end
                2'd2: begin r2_cr <= -tc; r2_ci <= -ts; end
                default: begin r2_cr <= ts; r2_ci <= -tc; end
            endcase
            r2_g   <= g_rdata;
            r2_j   <= r1_j;
            r2_pil <= r1_pil;
            r2_t   <= r1_t;
            r2_first <= r1_first;
            r2_last  <= r1_last;
        end
        // r3
        if (r2_v) begin
            r3_rr  <= r3_rr_w;
            r3_ii  <= r3_ii_w;
            r3_ri  <= r3_ri_w;
            r3_ir  <= r3_ir_w;
            r3_thi <= r3_thi_w;
            r3_tlo <= r3_tlo_w;
            r3_j   <= r2_j;
            r3_pil <= r2_pil;
            r3_t   <= r2_t;
            r3_first <= r2_first;
            r3_last  <= r2_last;
        end
        // r4
        if (r3_v && r3_last) begin
            r4_re  <= vs_re;
            r4_im  <= vs_im;
            r4_t   <= r3_t;
            r4_thi <= thi;
            r4_tlo <= tlo;
            r4_j   <= r3_j;
            r4_pil <= r3_pil;
        end
        // r5: the lanes in on-air order
        if (r4_v && !r4_pil) begin
            for (int i = 0; i < 6; i++) r5_m[i] <= '0;
            unique case (cur_mod)
                2'd0: r5_m[0] <= m0_re;
                2'd1: begin r5_m[0] <= m0_re; r5_m[1] <= m0_im; end
                2'd2: begin
                    r5_m[0] <= m0_re; r5_m[1] <= m1_re; r5_m[2] <= m0_im; r5_m[3] <= m1_im;
                end
                default: begin
                    r5_m[0] <= m0_re; r5_m[1] <= m1_re; r5_m[2] <= m2_re;
                    r5_m[3] <= m0_im; r5_m[4] <= m1_im; r5_m[5] <= m2_im;
                end
            endcase
            r5_j <= r4_j;
        end
        // r6
        if (r5_v) begin
            for (int i = 0; i < 6; i++) begin
                r6_mag[i] <= r6_mag_w[i];
                r6_neg[i] <= r5_m[i][MW-1];
            end
            r6_j <= r5_j;
        end
        // r7
        if (r6_v) begin
            for (int i = 0; i < 6; i++) soft_v[i] <= r7_w[i];
            soft_j    <= r6_j;
            soft_last <= r6_j == 6'd47;
            soft_mod  <= cur_mod;
        end
    end

    // ---- control --------------------------------------------------------------------------
    wire th_take = r_go;
    always_ff @(posedge clk) begin
        if (!rst_n || drop) begin
            chan_ok   <= 1'b0;
            q_ok      <= '0;
            mod_ok    <= 1'b0;
            th_full   <= 1'b0;
            st[0]     <= S_EMPTY;
            st[1]     <= S_EMPTY;
            wsel      <= 1'b0;
            psel      <= 1'b0;
            rsel      <= 1'b0;
            fill_cnt  <= '0;
            wpol      <= '0;
            wfirst    <= 1'b1;
            p_run     <= 1'b0;
            p_wait    <= 1'b0;
            rs        <= R_IDLE;
            p1_v      <= 1'b0;
            pq_v      <= 1'b0;
            p2_v      <= 1'b0;
            p3_v      <= 1'b0;
            p4_v      <= 1'b0;
            r1_v      <= 1'b0;
            r2_v      <= 1'b0;
            r3_v      <= 1'b0;
            r4_v      <= 1'b0;
            r5_v      <= 1'b0;
            r6_v      <= 1'b0;
            soft_valid <= 1'b0;
            pil_valid <= 1'b0;
            pb_run    <= 1'b0;
            phi_valid <= 1'b0;
            cr_valid  <= 1'b0;
        end else begin
            // the packet's inputs
            if (chan_valid) begin
                chan_ok <= 1'b1;
                shift_r <= chan_shift;
                n_r     <= chan_n;
            end
            if (scale_valid) begin
                q_ok[scale_mod]  <= 1'b1;
                q_val[scale_mod] <= scale_q;
            end
            if (mod_valid) begin
                mod_ok <= 1'b1;
                dmod   <= data_mod;
            end
            if (theta_valid) th_buf <= P'(theta);
            th_full <= theta_valid ? !th_take || th_full : th_full && !th_take;

            // bins
            if (bin_wr) begin
                if (fill_cnt == '0) begin
                    sl_neg[wsel] <= POLARITY_NEG[wpol];
                    sl_sig[wsel] <= wfirst;
                end
                st[wsel] <= bin_end ? S_FULL : S_FILL;
                fill_cnt <= bin_end ? '0 : fill_cnt + 6'd1;
                if (bin_end) begin
                    wsel   <= !wsel;
                    wpol   <= wpol == 7'd126 ? '0 : wpol + 7'd1;
                    wfirst <= 1'b0;
                end
            end

            // the products engine
            if (p_start) begin
                p_run <= 1'b1;
                p_cnt <= '0;
            end else if (p_run) begin
                p_cnt <= p_cnt + 6'd1;
                if (p_cnt == 6'd51) begin
                    p_run  <= 1'b0;
                    p_wait <= 1'b1;
                end
            end
            p1_v <= p_issue;
            pq_v <= p1_v;
            p2_v <= pq_v;
            p3_v <= p2_v;
            p4_v <= p3_v;
            // T beats: transceiver 0's with the fourth pilot, then one a clock.
            pil_valid <= p4_v && p4_k == 6'd3 || pb_run;
            if (p4_v && p4_k == 6'd3) begin
                pil_t  <= '0;
                pb_run <= n_tx_m1 != '0;
                pb_t   <= 3'd1;
            end else if (pb_run) begin
                pil_t <= pb_t;
                for (int t = 1; t < NTX; t++) begin
                    if (int'(pb_t) == t) begin
                        pil_re <= pil_buf_re[t];
                        pil_im <= pil_buf_im[t];
                    end
                end
                pb_run <= pb_t != n_tx_m1;
                pb_t   <= pb_t + 3'd1;
            end
            if (p4_v && p4_k < 6'd4) begin
                for (int t = 0; t < NTX; t++) begin
                    pil_buf_re[t][p4_k[1:0]] <= sl_neg[p4_slot] ^ PILOT_BASE_NEG[p4_k[1:0]]
                                                ? -PB'(p4_re[t]) : PB'(p4_re[t]);
                    pil_buf_im[t][p4_k[1:0]] <= sl_neg[p4_slot] ^ PILOT_BASE_NEG[p4_k[1:0]]
                                                ? -PB'(p4_im[t]) : PB'(p4_im[t]);
                end
                pil_re[p4_k[1:0]] <= sl_neg[p4_slot] ^ PILOT_BASE_NEG[p4_k[1:0]]
                                     ? -PB'(p4_re[0]) : PB'(p4_re[0]);
                pil_im[p4_k[1:0]] <= sl_neg[p4_slot] ^ PILOT_BASE_NEG[p4_k[1:0]]
                                     ? -PB'(p4_im[0]) : PB'(p4_im[0]);
            end
            if (p4_v && p4_last) begin
                st[p4_slot] <= S_PROD;
                p_wait      <= 1'b0;
                psel        <= !psel;
            end

            // the rotation engine
            r1_v <= r_issue;
            r2_v <= r1_v;
            r3_v <= r2_v;
            r4_v <= r3_v && r3_last;
            r5_v <= r4_v && !r4_pil;
            r6_v <= r5_v;
            soft_valid <= r6_v;
            phi_valid  <= 1'b0;
            if (r4_v && r4_pil) begin
                for (int t = 0; t < NTX; t++) begin
                    if (int'(r4_t) == t) begin
                        sum_re[t] <= sum_re[t] + SW'(r4_re);
                        sum_im[t] <= sum_im[t] + SW'(r4_im);
                    end
                end
                pil_seen <= pil_seen + 5'd1;
            end
            unique case (rs)
                R_IDLE: if (r_go) begin
                    th_cur   <= th_full ? th_buf : P'(theta);
                    cur_neg  <= sl_neg[rsel];
                    cur_sig  <= sl_sig[rsel];
                    r_cnt    <= '0;
                    r_t      <= '0;
                    for (int t = 0; t < NTX; t++) begin
                        sum_re[t] <= '0;
                        sum_im[t] <= '0;
                    end
                    pil_seen <= '0;
                    rs       <= R_PIL;
                end
                // each transceiver's four pilots from its leader, in turn
                R_PIL: begin
                    r_cnt <= r_cnt == 6'd3 ? '0 : r_cnt + 6'd1;
                    if (r_cnt == 6'd3) begin
                        r_t <= r_tlast ? '0 : r_t + 3'd1;
                        if (r_tlast) rs <= R_SUM;
                    end
                end
                R_SUM: if (pil_seen == {n_tx_m1, 2'b11} + 5'd1) begin
                    cr_valid <= 1'b1;
                    cr_re    <= CORDIC_IN_BITS'(sum_re[0]);
                    cr_im    <= CORDIC_IN_BITS'(sum_im[0]);
                    ct       <= '0;
                    cq       <= '0;
                    rs       <= R_CORD;
                end
                // The T requests back to back: the next is raised on the edge that takes the
                // last (its operands are its own pilot sums), so the CORDIC takes it in the
                // last one's answer cycle and, with the symbol block's priority in
                // cordic_share, no tracker request comes between them (gate 4,
                // docs/gates/rx_data.md 2026-12-16). The angles come back in order.
                R_CORD: begin
                    if (cr_valid && cr_take) begin
                        if (cq == n_tx_m1) begin
                            cr_valid <= 1'b0;
                        end else begin
                            for (int t = 1; t < NTX; t++) begin
                                if (int'(cq) + 1 == t) begin
                                    cr_re <= CORDIC_IN_BITS'(sum_re[t]);
                                    cr_im <= CORDIC_IN_BITS'(sum_im[t]);
                                end
                            end
                            cq <= cq + 3'd1;
                        end
                    end
                    if (ca_valid) begin
                        for (int t = 0; t < NTX; t++) begin
                            if (int'(ct) == t) phi_t[t] <= P'(ca_angle) << (P - A);
                        end
                        phi       <= P'(ca_angle) << (P - A);
                        phi_tx    <= ct;
                        phi_valid <= 1'b1;
                        if (ct == n_tx_m1) rs <= R_SCALE;
                        else               ct <= ct + 3'd1;
                    end
                end
                R_SCALE: if (scale_in) begin
                    cur_mod  <= sym_mod;
                    cur_q    <= q_val[sym_mod];
                    cur_down <= n_r + 5'(S_FRAC);
                    r_cnt    <= '0;
                    r_t      <= '0;
                    rs       <= R_SOFT;
                end
                // a subcarrier's T words in turn, then the next subcarrier
                R_SOFT: begin
                    r_t <= r_tlast ? '0 : r_t + 3'd1;
                    if (r_tlast) r_cnt <= r_cnt + 6'd1;
                    if (r_tlast && r_cnt == 6'd47) begin
                        st[rsel] <= S_EMPTY;
                        rsel     <= !rsel;
                        rs       <= R_IDLE;
                    end
                end
                default: rs <= R_IDLE;
            endcase
        end
    end

    // θ's sign bit and the phase below the table's address do not matter (modulo 2^P; the
    // table takes the top L bits).
    logic unused;
    assign unused = ^{theta[P], r_ph[P-L-1:0], r_cth[P+5:P]};

`ifndef SYNTHESIS
    // θs and pilots of the packet so far, for the order check.
    int th_seen, pil_seen_n;
    always_ff @(posedge clk) begin
        if (!rst_n || drop) begin
            th_seen    <= 0;
            pil_seen_n <= 0;
        end else begin
            if (theta_valid) th_seen <= th_seen + 1;
            if (pil_valid && pil_t == n_tx_m1) pil_seen_n <= pil_seen_n + 1;
        end
    end
    always_ff @(posedge clk) begin
        if (rst_n && !drop) begin
            if (bin_valid && L_USED[bin_idx] && !bins_ok) begin
                $error("rx_symbol_n: a bin for a slot that is not empty");
                $stop;
            end
            if (theta_valid && th_full && !th_take) begin
                $error("rx_symbol_n: theta while one waits");
                $stop;
            end
            if (theta_valid && th_seen != 0
                && th_seen >= pil_seen_n + int'(pil_valid && pil_t == n_tx_m1)) begin
                $error("rx_symbol_n: a data symbol's theta before its pilots");
                $stop;
            end
            if (chan_valid && (chan_shift > 5'(19 + $clog2(NCH)) || chan_n == 5'd0 || chan_n > 5'd21)) begin
                $error("rx_symbol_n: a shift or n outside the channel's formats");
                $stop;
            end
            if (chan_valid) begin
                for (int t = 0; t <= int'(n_tx_m1); t++) begin
                    if (t >= NTX || !(|(is_lead & NCH'(1) << lead[t]))
                        || int'(xcvr[lead[t]]) != t) begin
                        $error("rx_symbol_n: transceiver %0d has no chain, or is beyond NTX", t);
                        $stop;
                    end
                end
            end
            if (chan_valid && chan_ok) begin
                $error("rx_symbol_n: a second chan_valid in a packet");
                $stop;
            end
        end
    end
`endif
endmodule

`default_nettype wire
