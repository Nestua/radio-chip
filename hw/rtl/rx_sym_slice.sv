// One chain's part of the symbol block (ADR 0013 decision 1; docs/gates/rx_symbol.md, G0
// 2026-12-15): its two 64-word slots and the product Z_i·Hs_i* at full width, in lockstep with
// the link's controller (rx_symbol_n), which drives every slice's ports alike except the
// writes of u_t, which go to each transceiver's first chain (its leader) only.
// Golden model: radio_phy::rx_ofdm_fixed::{link_symbol_pilots, link_symbol_from_bins} (each
// chain's part of u_t). Gate G3: make -C hw rx_symbol (one chain), make -C hw rx_symbol_n.
//
// The slots: a symbol's bins written as they come (bin_we), the products' reads (p_re at
// p_addr, slot p_slot), u_t written back in place at the leader (u_we), the rotation's reads
// (r_re at r_addr, slot r_slot); rd_* is each slot's read port. The products: the slot's word
// and Hs registered (pq), the four products (smul_alone), their sums: re, im at full width
// (W + HS_BITS + 1 = 35 bits), two edges after pq.

`default_nettype none

module rx_sym_slice
    import rx_channel_pkg::*;
(
    input  wire                              clk,
    input  wire                              rst_n,
    input  wire                              drop,
    input  wire                              bin_we,
    input  wire                              bin_slot,
    input  wire        [5:0]                 bin_idx,
    input  wire signed [W_BITS-1:0]          bin_re,
    input  wire signed [W_BITS-1:0]          bin_im,
    input  wire                              p_re,
    input  wire                              p_slot,
    input  wire        [5:0]                 p_addr,
    input  wire                              p1_slot,     // the slot read one edge before
    input  wire                              p1_v,        // the controller's tags: a word read,
    input  wire                              pq_v,        // in pq,
    input  wire                              p2_v,        // in p2
    input  wire signed [HS_BITS-1:0]         hs_re,
    input  wire signed [HS_BITS-1:0]         hs_im,
    input  wire                              u_we,
    input  wire                              u_sel,
    input  wire        [5:0]                 u_addr,
    input  wire signed [U_BITS-1:0]          u_wre,
    input  wire signed [U_BITS-1:0]          u_wim,
    input  wire                              r_re,
    input  wire                              r_slot,
    input  wire        [5:0]                 r_addr,
    output logic       [2*W_BITS-1:0]        rd [2],
    output logic signed [W_BITS+HS_BITS:0]   prod_re,
    output logic signed [W_BITS+HS_BITS:0]   prod_im
);
    localparam int W  = W_BITS;
    localparam int ZH = W + HS_BITS + 1;

    for (genvar s = 0; s < 2; s++) begin : g_slot
        wire bw = bin_we && bin_slot == 1'(s);
        wire pw = u_we && u_sel == 1'(s);
        wire pr = p_re && p_slot == 1'(s);
        wire rr = r_re && r_slot == 1'(s);
        ram_1w1r #(.W(2 * W), .DEPTH(64)) u_slot (
            .clk,
            .we(bw || pw),
            .waddr(bw ? bin_idx : u_addr),
            .wdata(bw ? {bin_re, bin_im} : {u_wre, u_wim}),
            .re(pr || rr),
            .raddr(pr ? p_addr : r_addr),
            .rdata(rd[s])
        );
`ifndef SYNTHESIS
        always_ff @(posedge clk) begin
            if (rst_n && !drop && bw && pw) begin
                $error("rx_symbol: slot %0d written by a bin and a product", s);
                $stop;
            end
            if (rst_n && !drop && pr && rr) begin
                $error("rx_symbol: slot %0d read by both engines", s);
                $stop;
            end
        end
`endif
    end

    wire signed [W-1:0] z_re = rd[p1_slot][2*W-1:W];
    wire signed [W-1:0] z_im = rd[p1_slot][W-1:0];
    // pq: the two reads registered before the products (the founder's choice of 2026-11-25:
    // an SRAM macro's read takes 3.22 ns at 130 nm, docs/gates/silicon_probe.md).
    logic signed [W-1:0]       pq_zre, pq_zim;
    logic signed [HS_BITS-1:0] pq_hre, pq_him;
    logic signed [ZH-2:0]      p2_rr, p2_ii, p2_ir, p2_ri;
    // The four products of Z·Hs*, each a module the synthesis tool maps by itself
    // (lib/smul_alone.sv, ADR 0011): exact in W + HS_BITS bits.
    wire signed [ZH-2:0] p2_rr_w, p2_ii_w, p2_ir_w, p2_ri_w;
    smul_alone #(.AW(W), .BW(HS_BITS)) u_p2_rr (.a(pq_zre), .b(pq_hre), .y(p2_rr_w));
    smul_alone #(.AW(W), .BW(HS_BITS)) u_p2_ii (.a(pq_zim), .b(pq_him), .y(p2_ii_w));
    smul_alone #(.AW(W), .BW(HS_BITS)) u_p2_ir (.a(pq_zim), .b(pq_hre), .y(p2_ir_w));
    smul_alone #(.AW(W), .BW(HS_BITS)) u_p2_ri (.a(pq_zre), .b(pq_him), .y(p2_ri_w));

    // Data only: the controller's tags say which of these words mean anything, and only those
    // are written, so that the synthesis can stop the clock of the rest (ADR 0004).
    always_ff @(posedge clk) begin
        if (p1_v) begin
            pq_zre <= z_re;
            pq_zim <= z_im;
            pq_hre <= hs_re;
            pq_him <= hs_im;
        end
        if (pq_v) begin
            p2_rr <= p2_rr_w;
            p2_ii <= p2_ii_w;
            p2_ir <= p2_ir_w;
            p2_ri <= p2_ri_w;
        end
        if (p2_v) begin
            prod_re <= ZH'(p2_rr) + ZH'(p2_ii);
            prod_im <= ZH'(p2_ir) - ZH'(p2_ri);
        end
    end
endmodule

`default_nettype wire
