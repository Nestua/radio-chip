// One chain's part of the channel block (ADR 0013 decision 1): its store of
// Hs_i(k) = L(k)·(T1_i(k) + T2_i(k)) and |Hs_i(k)|² at full width, four stages behind the
// store's port, in lockstep with the link's controller (rx_channel_n), which holds the tags
// (valid, pass, index) and drives the store's ports for every chain alike.
// Golden model: radio_phy::rx_ofdm_fixed::link_from_bins (each chain's hs and its square).
// Gate G3: make -C hw rx_channel (one chain), make -C hw rx_channel_n (2, 4, 8 chains).
//
// Stage 0: T1's bin as L·bin written at its index (t1_wr); T2's bin read with its word.
// Stage 1: the store's word (T1's L·bin in the first pass, Hs in the second) plus L·T2 in the
// first pass, 0 in the second: Hs, written back in the first pass by the controller's st_we.
// Stages 2, 3: the two squares (smul_alone), their sum: full, |Hs|², below 2^33 (G0).

`default_nettype none

module rx_chan_slice
    import rx_channel_pkg::*;
(
    input  wire                         clk,
    input  wire                         neg,      // L(k) = −1 at the bin's index
    input  wire signed [W_BITS-1:0]     bin_re,
    input  wire signed [W_BITS-1:0]     bin_im,
    input  wire                         t1_wr,    // T1's bin written this edge
    input  wire                         t2_in,    // T2's bin read this edge
    input  wire                         s0_v,     // a word is read this edge (either pass)
    input  wire                         s1_v,     // the controller's valids of the stages after
    input  wire                         s2_v,
    input  wire                         s3_v,
    input  wire                         st_we,
    input  wire        [5:0]            st_waddr,
    input  wire                         st_rd,
    input  wire        [5:0]            st_raddr,
    output logic signed [HS_BITS-1:0]   hs_re,    // the store's read port
    output logic signed [HS_BITS-1:0]   hs_im,
    output logic       [FULL_BITS-1:0]  full      // |Hs|² of the word read four edges before
);
    wire signed [HS_BITS-1:0] x_re = HS_BITS'(bin_re);
    wire signed [HS_BITS-1:0] x_im = HS_BITS'(bin_im);
    wire signed [HS_BITS-1:0] lx_re = neg ? -x_re : x_re;  // L(k)·bin, exact in W + 2 bits
    wire signed [HS_BITS-1:0] lx_im = neg ? -x_im : x_im;

    logic signed [HS_BITS-1:0] s1_add_re, s1_add_im;
    logic [2*HS_BITS-1:0] st_rdata;
    wire signed [HS_BITS-1:0] st_re = st_rdata[2*HS_BITS-1:HS_BITS];
    wire signed [HS_BITS-1:0] st_im = st_rdata[HS_BITS-1:0];
    // Hs(k) in the first pass (the word + L·T2, no overflow: G0), the word in the second.
    // The adds sit behind the store's read (a macro's read is about half the clock at 160 MHz
    // on 130 nm), so each is a module the synthesis tool maps by itself (lib/add_alone.sv).
    wire signed [HS_BITS-1:0] hs1_re, hs1_im;
    add_alone #(.W(HS_BITS)) u_add_re (.a(st_re), .b(s1_add_re), .y(hs1_re));
    add_alone #(.W(HS_BITS)) u_add_im (.a(st_im), .b(s1_add_im), .y(hs1_im));

    wire [2*HS_BITS-1:0] st_wdata = t1_wr ? {lx_re, lx_im} : {hs1_re, hs1_im};
    ram_1w1r #(.W(2 * HS_BITS), .DEPTH(64)) u_hs (
        .clk, .we(st_we), .waddr(st_waddr), .wdata(st_wdata),
        .re(st_rd), .raddr(st_raddr), .rdata(st_rdata)
    );
    assign hs_re = st_re;
    assign hs_im = st_im;

    logic signed [HS_BITS-1:0] s2_re, s2_im;
    // The two squares of |Hs|², each a module the synthesis tool maps by itself
    // (lib/smul_alone.sv, ADR 0011): exact in 2·HS_BITS bits.
    wire signed [2*HS_BITS-1:0] sq_re_w, sq_im_w;
    smul_alone #(.AW(HS_BITS), .BW(HS_BITS)) u_sq_re (.a(s2_re), .b(s2_re), .y(sq_re_w));
    smul_alone #(.AW(HS_BITS), .BW(HS_BITS)) u_sq_im (.a(s2_im), .b(s2_im), .y(sq_im_w));
    logic sq_unused;   // a square's two top bits are zero (G0: ≤ 2^32)
    assign sq_unused = &{1'b0, sq_re_w[2*HS_BITS-1:FULL_BITS], sq_im_w[2*HS_BITS-1:FULL_BITS]};
    logic [FULL_BITS-1:0] s3_pr, s3_pi;

    // Data only, each stage's taken with its tag's valid (s0_v to s3_v, the controller's), so
    // that the synthesis can stop their clock (ADR 0004).
    always_ff @(posedge clk) begin
        if (s0_v) begin
            s1_add_re <= t2_in ? lx_re : '0;
            s1_add_im <= t2_in ? lx_im : '0;
        end
        if (s1_v) begin
            s2_re <= hs1_re;
            s2_im <= hs1_im;
        end
        if (s2_v) begin
            s3_pr <= FULL_BITS'(sq_re_w);   // ≤ 2^32 (G0)
            s3_pi <= FULL_BITS'(sq_im_w);
        end
        if (s3_v) begin
            full  <= s3_pr + s3_pi;
        end
    end
endmodule

`default_nettype wire
