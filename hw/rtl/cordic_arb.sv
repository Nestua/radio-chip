// The receiver front's CORDIC with its arbiter (ADR 0006: the provisional latch before the
// decision engine; the schedule of radio_phy::rx_decision). Since ADR 0012 an iterative unit
// a requester (hw/rtl/cordic_iter.sv, one micro-rotation a clock), in place of one pipelined
// block shared. Golden model of the angles: radio_phy::rx_front_fixed::cordic_angle.
// Gate G3: make -C hw cordic_arb.
//
// Two requesters:
//   a  the latch (rx_latch): a_req is a one-cycle pulse with its input and is always taken.
//   b  the decision engine: holds b_req and its input until the cycle b_grant is 1, which is
//      every cycle a does not ask (b_grant = b_req and not a_req, combinational). A decision
//      that meets a latch asks again in the next cycle: one cycle lost. The rule is kept
//      though the units are not shared (ADR 0012, decision 3): it keeps the schedule's cycles
//      where they were, and it keeps a's and b's angles out of one cycle, which the single
//      `angle` port relies on (the two are never taken in one cycle, and both are seen the
//      same number of edges later).
// Each side's input is registered (the arbiter's stage) and goes through its own unit.
// a_valid or b_valid marks `angle` CORDIC_ITERS + 2 = 18 clock edges after the edge that
// takes the request (cycle to cycle, g + 19: rx_decision's ARB + CORDIC); outside those
// cycles `angle` means nothing.
//
// Contract (ADR 0012, decision 2): the requests taken from one requester are 18 clocks
// apart at least, the time a unit takes. The latch's are DET_RUN samples apart, 32 clocks at
// the front's R ≥ 8 (the check below); the decision's are 176 cycles apart by its schedule.
// A request to a unit at work is dropped (simulation stops in cordic_iter; hardware has no
// guard): the latch's results would then be one behind until a reset. Both requesters share
// this reset: a request in a reset cycle is dropped, whatever b_grant shows in it, and
// nothing in flight comes out.

`default_nettype none

module cordic_arb
    import rx_front_rom_pkg::*;
(
    input  wire logic                             clk,
    input  wire logic                             rst_n,     // synchronous, active low
    input  wire logic                             a_req,
    input  wire logic signed [CORDIC_IN_BITS-1:0] a_re,
    input  wire logic signed [CORDIC_IN_BITS-1:0] a_im,
    input  wire logic                             b_req,
    input  wire logic signed [CORDIC_IN_BITS-1:0] b_re,
    input  wire logic signed [CORDIC_IN_BITS-1:0] b_im,
    output logic                                  b_grant,
    output logic                                  a_valid,
    output logic                                  b_valid,
    output logic signed [ANGLE_BITS-1:0]          angle
);
    // The front takes a sample in 8 clocks at the fewest (rx_front.sv; ADR 0008, decision 4).
    if (DET_RUN * 8 < CORDIC_ITERS + 2) begin : g_bad_run
        $error("cordic_arb: latches DET_RUN samples apart come faster than a unit works");
    end

    assign b_grant = b_req && !a_req;

    // ---- the arbiter's stage: a register a requester
    logic                             av, bv;
    logic signed [CORDIC_IN_BITS-1:0] ar, ai, br, bi;
    always_ff @(posedge clk) begin
        if (!rst_n) begin
            av <= 1'b0;
            bv <= 1'b0;
        end else begin
            av <= a_req;
            bv <= b_req && !a_req;
        end
        // Taken with the request only, so that the synthesis can stop their clock (ADR 0004).
        if (a_req) begin
            ar <= a_re;
            ai <= a_im;
        end
        if (b_req) begin
            br <= b_re;
            bi <= b_im;
        end
    end

    // ---- a unit each
    logic                         a_busy, b_busy;
    logic signed [ANGLE_BITS-1:0] a_angle, b_angle;
    cordic_iter u_a (
        .clk, .rst_n, .drop(1'b0), .in_valid(av), .in_re(ar), .in_im(ai),
        .busy(a_busy), .out_valid(a_valid), .out_angle(a_angle)
    );
    cordic_iter u_b (
        .clk, .rst_n, .drop(1'b0), .in_valid(bv), .in_re(br), .in_im(bi),
        .busy(b_busy), .out_valid(b_valid), .out_angle(b_angle)
    );
    logic unused;
    assign unused = &{1'b0, a_busy, b_busy};

    assign angle = a_valid ? a_angle : b_angle;
endmodule

`default_nettype wire
