// One chain's part of the hand-off (R0-17; the G0 of 2026-12-18 in docs/gates/rx_front.md:
// chain 0 the master, Q12): the second history of the chain's ADC samples, the packet's DC
// offset from its own two long training symbols, and the replay's samples (offset out,
// turned by the phase the control gives, narrowed to 13 bits) in a buffer of eight. Every
// address, strobe and phase comes from rx_handoff_n's control, so all slices run in lockstep.
// Golden model: radio_phy::rx_front_fixed::RxHandoffFixed::push_link (chain c's samples);
// with one chain it is rx_handoff's datapath as it was. Gate G3: make -C hw handoff (one
// chain) and make -C hw handoff_n.
//
// In cycles, as rx_handoff_n's text: the history's word is in rq_word two cycles after its
// address (rd_en with rd_ptr); the sums take it with w_v (w_second: the second long symbol);
// dc_estimate prepares from est_first, when the first symbol's sum is there, starts with
// est_start and holds its offset from 17 cycles later; the rotator's
// stages 1 to 4 follow the word with the control's v0 … v4, c2 and s2 being stage 2's table
// values; a sample is written to the buffer at wp with v4 and shown at rp.

`default_nettype none

module rx_hand_slice
    import rx_front_rom_pkg::*;
#(
    localparam int POS_W = $clog2(HISTORY),
    localparam int P     = NCO_PHASE_BITS,
    localparam int Q     = NCO_AMP_BITS,
    localparam int X_W   = Y_BITS - 1             // the ADC's 12 bits
) (
    input  wire logic                     clk,
    input  wire logic                     rst_n,
    input  wire logic                     in_valid,
    input  wire logic [POS_W-1:0]         wr_cnt,
    input  wire logic signed [X_W-1:0]    in_re,
    input  wire logic signed [X_W-1:0]    in_im,
    input  wire logic                     rd_en,
    input  wire logic [POS_W-1:0]         rd_ptr,
    input  wire logic                     declare,
    input  wire logic                     w_v,
    input  wire logic                     w_second,
    input  wire logic                     est_first,
    input  wire logic                     est_start,
    input  wire logic signed [P-1:0]      cfo,
    input  wire logic signed [Q-1:0]      c2,
    input  wire logic signed [Q-1:0]      s2,
    input  wire logic                     v0,
    input  wire logic                     v1,
    input  wire logic                     v2,
    input  wire logic                     v3,
    input  wire logic                     v4,
    input  wire logic [2:0]               wp,
    input  wire logic [2:0]               rp,
    output logic signed [Y_BITS-1:0]      out_re,
    output logic signed [Y_BITS-1:0]      out_im
);
    // ---------------------------------------------------------------- the second history
    logic [2*X_W-1:0] rd_word, rq_word;
    ram_1w1r #(.W(2 * X_W), .DEPTH(HISTORY)) u_hist (
        .clk, .we(in_valid), .waddr(wr_cnt), .wdata({in_re, in_im}),
        .re(rd_en), .raddr(rd_ptr), .rdata(rd_word)
    );
    // The word where logic may use it, a cycle after the memory gives it; the register holds
    // between reads, so that the synthesis can stop its clock (ADR 0004).
    logic rd_q;
    always_ff @(posedge clk) begin
        rd_q <= rd_en;
        if (rd_q) rq_word <= rd_word;
    end

    // ---------------------------------------------------------------- the offset
    localparam int S_W = X_W + 6;                     // 18
    logic signed [X_W-1:0]   w_re, w_im;
    logic signed [S_W-1:0]   s1_re, s1_im, s2_re, s2_im;
    wire signed [S_W-1:0]    s1n_re, s1n_im, s2n_re, s2n_im;
    assign w_re = signed'(rq_word[2*X_W-1:X_W]);
    assign w_im = signed'(rq_word[X_W-1:0]);
    always_ff @(posedge clk) begin
        if (declare) begin
            s1_re <= '0;
            s1_im <= '0;
            s2_re <= '0;
            s2_im <= '0;
        end else if (w_v && !w_second) begin
            s1_re <= s1n_re;
            s1_im <= s1n_im;
        end else if (w_v) begin
            s2_re <= s2n_re;
            s2_im <= s2n_im;
        end
    end
    // Each add is a module the synthesis tool maps by itself (lib/add_alone.sv), as
    // rx_channel's are; so is the replay's subtraction below.
    add_alone #(.W(S_W)) u_s1_re (.a(s1_re), .b(S_W'(w_re)), .y(s1n_re));
    add_alone #(.W(S_W)) u_s1_im (.a(s1_im), .b(S_W'(w_im)), .y(s1n_im));
    add_alone #(.W(S_W)) u_s2_re (.a(s2_re), .b(S_W'(w_re)), .y(s2n_re));
    add_alone #(.W(S_W)) u_s2_im (.a(s2_im), .b(S_W'(w_im)), .y(s2n_im));

    // The offset from the sums (dc_estimate.sv): prepared from t + 67 on, when the first is
    // registered, started when both are, in t + 131; registered 17 cycles later, in EST_LEN.
    logic est_done;
    logic signed [X_W-1:0] dc_re, dc_im;
    dc_estimate u_est (
        .clk, .rst_n, .first(est_first), .start(est_start), .cfo, .s1_re, .s1_im, .s2_re, .s2_im,
        .done(est_done), .dc_re, .dc_im
    );

    // ---------------------------------------------------------------- the replay's rotator
    localparam int PW   = Y_BITS + Q;                 // product sum width
    localparam int DROP = Q - 1;                      // Y + Q − 1 down to Y bits
    wire signed [Y_BITS-1:0]  y0_re, y0_im;
    logic signed [Y_BITS-1:0] y1_re, y1_im, y2_re, y2_im, z_re, z_im, n_re, n_im;
    logic signed [PW-1:0]     p3_re, p3_im;
    // The rotator's four products, each a module the synthesis tool maps by itself
    // (lib/smul_alone.sv, ADR 0011): exact in Y_BITS + Q bits.
    wire signed [PW-1:0]      m_rc, m_is, m_rs, m_ic;
    // The word less the offset: two 12-bit values, no saturation.
    // (As an add of the offset's negative, which is ready before the word: the same 13 bits.)
    wire signed [Y_BITS-1:0] ndc_re = -Y_BITS'(dc_re);
    wire signed [Y_BITS-1:0] ndc_im = -Y_BITS'(dc_im);
    add_alone #(.W(Y_BITS)) u_y0_re (.a(Y_BITS'(w_re)), .b(ndc_re), .y(y0_re));
    add_alone #(.W(Y_BITS)) u_y0_im (.a(Y_BITS'(w_im)), .b(ndc_im), .y(y0_im));
    smul_alone #(.AW(Y_BITS), .BW(Q)) u_m_rc (.a(y2_re), .b(c2), .y(m_rc));
    smul_alone #(.AW(Y_BITS), .BW(Q)) u_m_is (.a(y2_im), .b(s2), .y(m_is));
    smul_alone #(.AW(Y_BITS), .BW(Q)) u_m_rs (.a(y2_re), .b(s2), .y(m_rs));
    smul_alone #(.AW(Y_BITS), .BW(Q)) u_m_ic (.a(y2_im), .b(c2), .y(m_ic));
    round_sat #(.IN_W(PW), .SHIFT(DROP), .OUT_W(Y_BITS)) u_rs_re (.in(p3_re), .out(n_re));
    round_sat #(.IN_W(PW), .SHIFT(DROP), .OUT_W(Y_BITS)) u_rs_im (.in(p3_im), .out(n_im));
    always_ff @(posedge clk) begin
        // stage 1: the sample; stage 2: with the table's values; stage 3: the product;
        // stage 4: narrowed. Each moves only with its word, so that the clock gates the
        // synthesis inserts from these enables (ADR 0004) stop them between words.
        if (v0) begin
            y1_re <= y0_re;
            y1_im <= y0_im;
        end
        if (v1) begin
            y2_re <= y1_re;
            y2_im <= y1_im;
        end
        if (v2) begin
            p3_re <= m_rc - m_is;
            p3_im <= m_rs + m_ic;
        end
        if (v3) begin
            z_re <= n_re;
            z_im <= n_im;
        end
    end

    // ---------------------------------------------------------------- the buffer
    logic [2*Y_BITS-1:0] fifo [0:7];
    always_ff @(posedge clk) begin
        if (v4) fifo[wp] <= {z_re, z_im};
    end
    assign out_re = signed'(fifo[rp][2*Y_BITS-1:Y_BITS]);
    assign out_im = signed'(fifo[rp][Y_BITS-1:0]);

    logic unused;
    assign unused = &{1'b0, est_done};
endmodule

`default_nettype wire
