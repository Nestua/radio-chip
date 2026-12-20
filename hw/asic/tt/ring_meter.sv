// R0-14 (a), ADR 0014 decision 5: counts the rising edges of a ring oscillator's divided output
// in a window of 2^W cycles of the harness's clock. Everything here is in `clk`; `tick` comes
// from the ring's own domain and is the only crossing (decision 3), through two flip-flops.
// Gate: make -C hw ring_meter (tb/tb_ring_meter.cpp: known frequencies and phases, the count
// to ±1, the protocol exactly). No golden-model counterpart: a measurement circuit of the probe.
//
// start  taken while idle (busy low): clears done and the count, opens the window.
// busy   high for the 2^W cycles of the window.
// done   high from the window's end until the next start; count then holds the result.
// The result is the rising edges of `tick` sampled in (start − 2, start + 2^W − 2] cycles (the
// synchroniser's latency); for a periodic tick that is within ±1 of the edges it makes in any
// 2^W cycles. An edge is counted at most every 2 cycles, so the count (W bits) never exceeds
// 2^(W−1) and cannot overflow; above clk/2 it aliases. ADR 0014 keeps the tick below clk/4 for
// accuracy and settling margin, not for the width.

`default_nettype none

module ring_meter #(
    parameter int W = 14  // the window, 2^W cycles
) (
    input  wire          clk,
    input  wire          rst_n,  // synchronous, active low
    input  wire          tick,   // asynchronous to clk: the divider's last stage
    input  wire          start,
    output logic         busy,
    output logic         done,
    output logic [W-1:0] count
);
    // The synchroniser (s1, s2; tick → s1 is unconstrained in the flow because the rings have no
    // clock there, which is what a false path would ask), and one more stage for the edge.
    logic s1, s2, s3;
    always_ff @(posedge clk) begin
        if (!rst_n) {s1, s2, s3} <= '0;
        else        {s1, s2, s3} <= {tick, s1, s2};
    end
    wire rise = s2 && !s3;

    logic [W-1:0] win;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            busy  <= 1'b0;
            done  <= 1'b0;
            count <= '0;
            win   <= '0;
        end else if (!busy) begin
            if (start) begin
                busy  <= 1'b1;
                done  <= 1'b0;
                count <= '0;
                win   <= '0;
            end
        end else begin
            count <= count + W'(rise);
            win   <= win + 1'b1;
            if (&win) begin
                busy <= 1'b0;
                done <= 1'b1;
            end
        end
    end
endmodule

`default_nettype wire
