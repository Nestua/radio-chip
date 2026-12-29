// A small store of words in flip-flops: one write port, every word at the output (the caller reads as
// many as it needs, in the same clock; for a read a clock later there are ram_1w1r and ram_1w2r).
//
//   we:  q[waddr] <= wdata, on the rising edge of clk. No reset: a word is undefined until written.
//
// Why a clock gate by hand (ADR 0004, amended 2026-12-22, item 2): from the enables alone the synthesis
// gives each word a gate of its own, and the clock then runs to all of those gates all the time, for one
// word written in many clocks. This gate stands before them and opens for a write.
// we must come from a register, or settle early in the clock (lib/clock_gate.sv). DEPTH need not be a
// power of two; a write at or beyond DEPTH is illegal.
//
// Gate: the tests of the blocks that hold one (det_a, det_b, rx_hand_slice, rx_handoff_n).

`default_nettype none

module word_store #(
    parameter int W     = 16,
    parameter int DEPTH = 16,
    parameter int AW    = $clog2(DEPTH)
) (
    input  wire logic          clk,
    input  wire logic          we,
    input  wire logic [AW-1:0] waddr,
    input  wire logic [W-1:0]  wdata,
    output logic [DEPTH-1:0][W-1:0] q
);
    logic gclk;
    clock_gate u_we (.clk, .en(we), .gclk);
    logic [W-1:0] mem [0:DEPTH-1];   // unpacked: read as a memory, each word gets its own enable
    always_ff @(posedge gclk) if (we) mem[waddr] <= wdata;
    for (genvar i = 0; i < DEPTH; i++) begin : g_q
        assign q[i] = mem[i];
    end
endmodule

`default_nettype wire
