// Clock gate: gclk follows clk in the cycles whose rising edge finds en high, and stays low in the
// others. The only way RTL in hw/rtl/ may gate a clock by hand (ADR 0004, amended 2026-12-22, item 2);
// a register's own enable is not a reason for one, the synthesis gates those. This body is the
// behaviour of a library's latch-based gate; an ASIC flow replaces it with the cell (the open flow:
// tools/syn/ihp_sg13g2/clock_gate.sv), an FPGA build with a wire (gclk = clk: what stands behind a
// gate must be right with its clock running, so en may only ever save power).
//
// en is taken by the latch while clk is low: a register's output, or logic after one, that settles
// before the rising edge of clk less the clock's delay from the gate on.
//
// Gate: the tests of the blocks that hold one (rx_data_n, rx_decide, ltf_corr, word_store's).

`default_nettype none

module clock_gate (
    input  wire logic clk,
    input  wire logic en,
    output wire logic gclk
);
    logic q;
    always_latch if (!clk) q = en;
    assign gclk = clk & q;
endmodule

`default_nettype wire
