// R0-14 (a): the silicon probe's Tiny Tapeout harness (BACKLOG R0-14; docs/gates/silicon_probe.md).
// G3-passed small blocks behind the shuttle's pins, so that R0-14 (c) can replay the same rvec
// vectors through the pins of a returned chip at a low clock. Gate: make -C hw tt_probe (the
// scrambler's and the encoder's vectors through the pins, tb/tb_tt_probe.cpp).
//
// The ports are the shuttle's tile interface (8 inputs, 8 outputs, 8 bidirectional pins with
// their enables, ena, clk, rst_n); the submission's top, named by the shuttle's rule, is a
// wrapper added with R0-14 (b).
//
// Pins:
//   {ui_in[7], ui_in[1:0]}  block: 0 scrambler, 1 convolutional encoder, 2 CORDIC,
//               4 round_sat, 5 ring oscillators, 3, 6 and 7 none (outputs low)
//   Scrambler and encoder, a bit a cycle:
//     ui_in[2]    in_valid        ui_in[3]  in_bit
//     ui_in[4]    the scrambler's load, the encoder's clear
//     uio_in[6:0] the scrambler's seed (the bidirectional pins are inputs: uio_oe = 0)
//     uo_out[0]   out_valid       uo_out[1] out_bit (scrambler) or out_a (encoder)
//     uo_out[2]   out_b (encoder)
//   CORDIC (cordic_iter), a byte at a time:
//     ui_in[4]    shift uio_in[7:0] into the input word {re, im} (9 bytes, the most
//                 significant first; 2 × 35 bits in the low 70)
//     ui_in[2]    start (taken while the CORDIC is idle; clears done)
//     ui_in[6:5]  the view on uo_out: 0 status {busy, done} in bits 1:0, 1 the angle's low
//                 byte, 2 its high byte, 3 zero
//   round_sat, eight sets (round_sat.txt's: shift and width 1/12, 1/10, 4/9, 4/8, 4/6, 8/4,
//   11/2, 11/1) on one 12-bit input:
//     ui_in[4]    shift uio_in[7:0] into the input (2 bytes, the 12 bits in the low end)
//     {ui_in[6:5], ui_in[3:2]}  the view: 2·set + byte of the set's result, registered and
//                 sign-extended to 16 bits (byte 0 the low)
//   Ring oscillators (ADR 0014; ring_osc.sv, ring_meter.sv), N = 51 and 101, each ÷ 2^10:
//     ui_in[4]    load the rings' enable from uio_in[1:0]: 01 the short ring, 10 the long one,
//                 00 or 11 none (one ring at a time; none after reset); taken only while no
//                 count runs, so that one window counts one ring
//     ui_in[2]    start a count over 2^16 clk cycles (taken while idle; clears done)
//     ui_in[6:5]  the view on uo_out: 0 status {enable[1:0], busy, done} in bits 3:0, 1 the
//                 count's low byte, 2 its high byte, 3 zero
//     The frequency of the ring is count · 2^10 / (2^16 · T_clk).
// The pins are registered once before the blocks: the latency is 2 cycles, input to output.
// The Viterbi, once planned for select 5, does not fit the tile (silicon_probe.md 2026-12-19).

`default_nettype none

module tt_probe
    import rx_front_rom_pkg::*;
(
    input  wire       clk,
    input  wire       rst_n,     // synchronous, active low; also stops the rings at once
    input  wire       ena,       // high while the tile is selected; low stops the rings
    input  wire [7:0] ui_in,
    output logic [7:0] uo_out,
    input  wire [7:0] uio_in,
    output logic [7:0] uio_out,
    output logic [7:0] uio_oe
);
    localparam logic [2:0] SEL_SCRAMBLER = 3'd0;
    localparam logic [2:0] SEL_CONV      = 3'd1;
    localparam logic [2:0] SEL_CORDIC    = 3'd2;
    localparam logic [2:0] SEL_ROUND     = 3'd4;
    localparam logic [2:0] SEL_RING      = 3'd5;
    localparam int         RING_N1       = 51;
    localparam int         RING_N2       = 101;
    localparam int         RING_D        = 10;
    localparam int         RING_W        = 16;
    localparam int         R_IN          = 12;
    localparam int         R_SETS        = 8;
    localparam int         R_SHIFT [R_SETS] = '{1, 1, 4, 4, 4, 8, 11, 11};
    localparam int         R_WIDTH [R_SETS] = '{12, 10, 9, 8, 6, 4, 2, 1};
    localparam int         IN            = CORDIC_IN_BITS;
    localparam int         WORD          = 72;  // nine bytes on the pins

    // One register on every pin: the pins are driven from outside the clock's domain.
    logic [7:0] ui_q;
    logic [7:0] uio_q;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            ui_q  <= '0;
            uio_q <= '0;
        end else begin
            ui_q  <= ui_in;
            uio_q <= uio_in;
        end
    end

    wire [2:0] sel   = {ui_q[7], ui_q[1:0]};
    wire       valid = ui_q[2];
    wire       bit_i = ui_q[3];
    wire       ctl   = ui_q[4];

    logic s_valid, s_bit;
    scrambler u_scr (
        .clk, .rst_n,
        .load    (ctl && sel == SEL_SCRAMBLER),
        .seed    (uio_q[6:0]),
        .in_valid(valid && sel == SEL_SCRAMBLER),
        .in_bit  (bit_i),
        .out_valid(s_valid), .out_bit(s_bit)
    );

    logic c_valid, c_a, c_b;
    conv_encoder u_conv (
        .clk, .rst_n,
        .clear   (ctl && sel == SEL_CONV),
        .in_valid(valid && sel == SEL_CONV),
        .in_bit  (bit_i),
        .out_valid(c_valid), .out_a(c_a), .out_b(c_b)
    );

    // The CORDIC: the input word shifted in a byte at a time, the angle kept until the next start.
    logic [WORD-1:0]       word;
    logic                  c_busy, a_valid, done;
    logic [ANGLE_BITS-1:0] a_out, angle;
    wire                   start = valid && sel == SEL_CORDIC && !c_busy;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            word  <= '0;
            done  <= 1'b0;
            angle <= '0;
        end else begin
            if (ctl && sel == SEL_CORDIC) word <= {word[WORD-9:0], uio_q};
            if (start)        done <= 1'b0;
            else if (a_valid) done <= 1'b1;
            if (a_valid) angle <= a_out;
        end
    end

    cordic_iter u_cordic (
        .clk, .rst_n,
        .drop     (1'b0),
        .in_valid (start),
        .in_re    (word[2*IN-1:IN]),
        .in_im    (word[IN-1:0]),
        .busy     (c_busy),
        .out_valid(a_valid),
        .out_angle(a_out)
    );

    // round_sat: the input shifted in a byte at a time; every set's result registered.
    logic [15:0] rword;
    logic [15:0] rres [R_SETS];
    always_ff @(posedge clk) begin
        if (!rst_n)                        rword <= '0;
        else if (ctl && sel == SEL_ROUND)  rword <= {rword[7:0], uio_q};
    end
    for (genvar k = 0; k < R_SETS; k++) begin : g_round
        logic signed [R_WIDTH[k]-1:0] y;
        round_sat #(.IN_W(R_IN), .SHIFT(R_SHIFT[k]), .OUT_W(R_WIDTH[k])) u_rs (
            .in (rword[R_IN-1:0]),
            .out(y)
        );
        always_ff @(posedge clk) begin
            if (!rst_n) rres[k] <= '0;
            else        rres[k] <= 16'(y);   // sign-extended: y is signed
        end
    end

    // The ring oscillators: the enable a register, at most one ring on; the running ring's
    // divided output is the meter's only input from outside clk (ADR 0014 decisions 3 to 5).
    logic [1:0]        ring_en;
    logic              m_busy, m_done;   // the meter's
    logic [RING_W-1:0] m_count;
    logic              ring1_on, ring2_on;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            ring_en  <= '0;
            ring1_on <= 1'b0;
            ring2_on <= 1'b0;
        end else begin
            if (ctl && sel == SEL_RING && !m_busy) ring_en <= uio_q[1:0];
            ring1_on <= ring_en == 2'b01;
            ring2_on <= ring_en == 2'b10;
        end
    end
    logic t1, t2;
    // The reset pin also stops both rings, whatever the enable registers hold before their
    // first reset edge: no ring runs during reset (and a netlist simulation from random
    // register values converges). A deselected tile (ena low) runs no ring either.
    ring_osc #(.N(RING_N1), .D(RING_D)) u_ring1 (.en(ring1_on && rst_n && ena), .tick(t1));
    ring_osc #(.N(RING_N2), .D(RING_D)) u_ring2 (.en(ring2_on && rst_n && ena), .tick(t2));
    ring_meter #(.W(RING_W)) u_meter (
        .clk, .rst_n,
        .tick (ring2_on ? t2 : t1),
        .start(valid && sel == SEL_RING),
        .busy (m_busy), .done(m_done), .count(m_count)
    );

    // Both blocks' outputs are registered inside them; the selector is the only logic after.
    // It follows the selection that went in with the outputs' inputs, a cycle before: a change
    // of block on the pins never shows one block's last output as the other's.
    logic [2:0] sel_d;
    logic [3:0] view_d;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            sel_d  <= SEL_SCRAMBLER;
            view_d <= '0;
        end else begin
            sel_d  <= sel;
            view_d <= {ui_q[6:5], ui_q[3:2]};
        end
    end

    always_comb begin
        uo_out = '0;
        unique case (sel_d)
            SEL_SCRAMBLER: uo_out[1:0] = {s_bit, s_valid};
            SEL_CONV:      uo_out[2:0] = {c_b, c_a, c_valid};
            SEL_CORDIC:
                unique case (view_d[3:2])
                    2'd0:    uo_out[1:0] = {c_busy, done};
                    2'd1:    uo_out      = angle[7:0];
                    2'd2:    uo_out      = angle[15:8];
                    default: uo_out      = '0;
                endcase
            SEL_ROUND:     uo_out = view_d[0] ? rres[view_d[3:1]][15:8] : rres[view_d[3:1]][7:0];
            SEL_RING:
                unique case (view_d[3:2])
                    2'd0:    uo_out[3:0] = {ring_en, m_busy, m_done};
                    2'd1:    uo_out      = m_count[7:0];
                    2'd2:    uo_out      = m_count[15:8];
                    default: uo_out      = '0;
                endcase
            default:       uo_out = '0;
        endcase
    end

    assign uio_out = '0;
    assign uio_oe  = '0;

    logic unused;
    assign unused = &{1'b0, word[WORD-1:2*IN], rword[15:R_IN]};
endmodule

`default_nettype wire
