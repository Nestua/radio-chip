// Simulation model of ring_osc.sv for the harness's G3 (make -C hw tt_probe): a ring cannot be
// simulated cycle-true in Verilator (ADR 0014 decision 6), so the testbench drives the divided
// output itself through `drive`, at the periods it chooses, and the model passes it on while
// the ring is enabled and holds it while it is off, as the real divider does. Same module name
// and ports as ring_osc.sv; never in the flow.

`default_nettype none

module ring_osc #(
    parameter int N = 51,
    parameter int D = 10
) (
    input  wire  en,
    output logic tick
);
    logic drive /*verilator public_flat_rw*/;
    always_latch begin
        if (en) tick = drive;
    end

    logic unused;
    assign unused = &{1'b0, 32'(N), 32'(D)};
endmodule

`default_nettype wire
