// R0-14 (b): the submission's top for a Tiny Tapeout shuttle: the shuttle's name and ports around
// the harness (tt_probe.sv), nothing else. The shuttle takes a top whose name starts with
// tt_um_. Gate: make -C hw tt_probe (the harness's vectors, through this module's pins).
// Assembled into a submission tree by tools/tt_submission.sh.

`default_nettype none

module tt_um_nestua_radio_probe (
    input  wire [7:0] ui_in,
    output wire [7:0] uo_out,
    input  wire [7:0] uio_in,
    output wire [7:0] uio_out,
    output wire [7:0] uio_oe,    // 1 = output; all inputs here
    input  wire       ena,       // high while the design is selected; low stops the rings
    input  wire       clk,
    input  wire       rst_n
);
    tt_probe u_probe (.clk, .rst_n, .ena, .ui_in, .uo_out, .uio_in, .uio_out, .uio_oe);
endmodule

`default_nettype wire
