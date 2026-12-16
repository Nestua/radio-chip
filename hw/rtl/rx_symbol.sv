// The symbol block (ADR 0010, decisions 1 and 6.2; R0-09's data path): per OFDM symbol, the
// products u = Z·Hs* after the packet's shift, the pilots for the tracker, the common phase φ
// from the pilots rotated by the tracker's slope θ, and the soft pass — each data subcarrier
// rotated by −(φ + c·θ), demapped with thresholds scaled by its gain, scaled by the packet's
// quotient, clipped. Golden model: radio_phy::rx_ofdm_fixed::{symbol_pilots,
// symbol_from_bins} (symbol_soft_fixed after its FFT and its tracker step). Gate G3:
// make -C hw rx_symbol. Architecture and widths: docs/gates/rx_symbol.md (G0),
// tests/g0_rx_symbol.rs.
//
// Two slots (the founder's choice, 2026-11-24): two 64-word stores, a symbol's bins written to
// its slot as they come, then the products pass rewrites them in place as u, and the soft pass
// reads them; symbols alternate between the slots. Three engines work in symbol order:
//   bins:     a symbol's 52 used bins into the slot that is empty (the others ignored);
//   products: once a slot is full and the channel is in: 52 reads of Z and Hs (the pilots
//             first), four real products, the shift (half to even), saturation to U bits,
//             written back; pil_valid with the four pilots, their signs removed (U + 1 bits);
//   rotation: once a slot's products are in and its θ has come: the pilots read again, rotated
//             by −c·θ, summed, sent to the CORDIC; φ = angle·2^(P − A) (phi_valid); with the
//             symbol's soft scale in (SIGNAL: BPSK's; data: the data modulation's), the soft
//             pass, a subcarrier a clock from −26 to 26, soft_valid with its N_BPSC values in
//             on-air order (lanes 0 .. N_BPSC − 1, the I axis's first); the slot is empty after
//             its 48th read.
// The phase is kept in P bits: θ's bits above P do not matter (G0).
//
// In: bins with their index from fft64, at most one a clock, a symbol's 52 used bins before the
// next symbol's, each while bins_ok (the slot it goes to is empty or filling; simulation stops
// otherwise: the top level holds the next window until then). The packet's symbols are
// numbered from 0 (SIGNAL, polarity index 0) on the first bin after drop or reset; data symbol
// k is symbol k + 1. chan_valid once a packet with the shift and n = bit length of Σg; the
// channel block's stores answer hs_*/g_* a clock after the read (rx_channel's ports).
// scale_valid with a modulation's q (any order, any time from chan_valid on); mod_valid with the
// data's modulation; theta_valid with the next symbol's θ, in symbol order: SIGNAL's at any
// time, a data symbol's only after its pil_valid (one may wait; a second while one waits, or a
// θ ahead of its pilots, stops simulation). chan_shift ≤ 19 and 1 ≤ chan_n ≤ 21 (asserted).
// The CORDIC: cr_valid with the pilots' sum held until cr_take; the angle comes back with
// ca_valid (the shared iterative CORDIC, hw/rtl/cordic_iter.sv). ca_valid carries no tag: the
// top level's arbiter routes to this block only the answer to its own request.
// Out: no ready. drop (and rst_n): back to a packet's start, both slots empty; the stores'
// contents left. The top level drops at every packet's end.
//
// Latencies, in clock edges after the edge that takes the last of the triggers (tb_rx_symbol
// checks every one):
//   pil_valid  10 after: the symbol's 52nd used bin, chan_valid, the previous symbol's last
//               product written (48 edges after its pil_valid). (9 before the slot's and Hs's
//               reads were registered before the products, 2026-11-25.)
//   cr_valid   10 after: the symbol's last product written, the edge before θ's (θ is used
//               in the cycle it comes), the previous soft pass's last read (41 edges after
//               its first soft_valid);
//   phi_valid   1 after ca_valid (18 after the edge that took the request, cordic_iter's 17);
//   soft_valid  8 after: phi_valid, the scale's edge, the data modulation's (data symbols);
//               then one a clock, 48 of them.

`default_nettype none

module rx_symbol
    import rx_channel_pkg::*;
    import rx_front_rom_pkg::*;
    import rx_symbol_pkg::*;
(
    input  wire                              clk,
    input  wire                              rst_n,
    input  wire                              drop,
    // bins from fft64
    input  wire                              bin_valid,
    input  wire        [5:0]                 bin_idx,
    input  wire signed [W_BITS-1:0]          bin_re,
    input  wire signed [W_BITS-1:0]          bin_im,
    output logic                             bins_ok,
    // the channel
    input  wire                              chan_valid,
    input  wire        [4:0]                 chan_shift,
    input  wire        [4:0]                 chan_n,
    output logic                             hs_re,
    output logic       [5:0]                 hs_raddr,
    input  wire signed [HS_BITS-1:0]         hs_rdata_re,
    input  wire signed [HS_BITS-1:0]         hs_rdata_im,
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
    output logic signed [NCO_PHASE_BITS-1:0] phi,
    output logic                             soft_valid,
    output logic       [5:0]                 soft_j,
    output logic       [1:0]                 soft_mod,
    output logic                             soft_last,
    output logic signed [SOFT_BITS-1:0]      soft_v [6]
);
    logic [2:0] pil_t, phi_tx;   // always 0 with one transceiver
    logic       unused_t;
    assign unused_t = ^{pil_t, phi_tx};

    rx_symbol_n #(.NCH(1), .NTX(1)) u_n (
        .clk, .rst_n, .drop,
        .bin_valid, .bin_idx, .bin_re, .bin_im, .bins_ok, .xcvr('0),
        .chan_valid, .chan_shift, .chan_n,
        .hs_re, .hs_raddr, .hs_rdata_re, .hs_rdata_im,
        .g_re, .g_raddr, .g_rdata,
        .scale_valid, .scale_mod, .scale_q, .mod_valid, .data_mod,
        .pil_valid, .pil_t, .pil_ready(1'b1), .pil_re, .pil_im, .theta_valid, .theta,
        .cr_valid, .cr_re, .cr_im, .cr_take, .ca_valid, .ca_angle,
        .phi_valid, .phi_tx, .phi, .soft_valid, .soft_j, .soft_mod, .soft_last, .soft_v
    );
endmodule

`default_nettype wire
