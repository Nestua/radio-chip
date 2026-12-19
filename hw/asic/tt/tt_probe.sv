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
//   ui_in[1:0]  block: 0 scrambler, 1 convolutional encoder, 2 and 3 none (outputs low)
//   ui_in[2]    in_valid        ui_in[3]  in_bit
//   ui_in[4]    the scrambler's load, the encoder's clear
//   uio_in[6:0] the scrambler's seed (the bidirectional pins are inputs: uio_oe = 0)
//   uo_out[0]   out_valid       uo_out[1] out_bit (scrambler) or out_a (encoder)
//   uo_out[2]   out_b (encoder)
// The pins are registered once before the blocks: the latency is 2 cycles, input to output.
// The other pins are reserved for the blocks R0-14 lists next (CORDIC, round_sat, Viterbi).

`default_nettype none

module tt_probe (
    input  wire       clk,
    input  wire       rst_n,     // synchronous, active low
    input  wire       ena,       // high while the tile is selected; the blocks ignore it
    input  wire [7:0] ui_in,
    output logic [7:0] uo_out,
    input  wire [7:0] uio_in,
    output logic [7:0] uio_out,
    output logic [7:0] uio_oe
);
    localparam logic [1:0] SEL_SCRAMBLER = 2'd0;
    localparam logic [1:0] SEL_CONV      = 2'd1;

    // One register on every pin: the pins are driven from outside the clock's domain.
    logic [7:0] ui_q;
    logic [6:0] seed_q;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            ui_q   <= '0;
            seed_q <= '0;
        end else begin
            ui_q   <= ui_in;
            seed_q <= uio_in[6:0];
        end
    end

    wire [1:0] sel   = ui_q[1:0];
    wire       valid = ui_q[2];
    wire       bit_i = ui_q[3];
    wire       ctl   = ui_q[4];

    logic s_valid, s_bit;
    scrambler u_scr (
        .clk, .rst_n,
        .load    (ctl && sel == SEL_SCRAMBLER),
        .seed    (seed_q),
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

    // Both blocks' outputs are registered inside them; the selector is the only logic after.
    // It follows the selection that went in with the outputs' inputs, a cycle before: a change
    // of block on the pins never shows one block's last output as the other's.
    logic [1:0] sel_d;
    always_ff @(posedge clk) begin
        if (!rst_n) sel_d <= SEL_SCRAMBLER;
        else        sel_d <= sel;
    end

    always_comb begin
        uo_out = '0;
        unique case (sel_d)
            SEL_SCRAMBLER: uo_out[1:0] = {s_bit, s_valid};
            SEL_CONV:      uo_out[2:0] = {c_b, c_a, c_valid};
            default:       uo_out = '0;
        endcase
    end

    assign uio_out = '0;
    assign uio_oe  = '0;

    logic unused;
    assign unused = &{1'b0, ena, ui_q[7:5], uio_in[7]};
endmodule

`default_nettype wire
