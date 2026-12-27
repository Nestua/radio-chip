// CORDIC vectoring, iterative: the angle of re + j·im in units of 2π/2^ANGLE_BITS, in
// [−2^(A−1), 2^(A−1)), 0 for a zero input, one micro-rotation a clock on one set of
// registers. The arithmetic is that of the pipelined block the front had until ADR 0012
// (hw/rtl/cordic.sv, removed). The data path's own CORDIC (ADR 0010, decision 1: three
// angles a symbol, the tracker's two and the common phase) and, two of them behind
// cordic_arb, the front's (ADR 0012). Golden model:
// radio_phy::rx_front_fixed::cordic_angle. Gate G3: make -C hw cordic_iter (the CORDIC's
// vectors, hw/vectors/cordic.txt).
//
// Datapath, exactly the pipelined block's: the block normalisation into the edge that takes the
// input (IN_REG = 1: into the next one), then CORDIC_ITERS edges of micro-rotations (shift i by
// a counter, atan(i) from the package's table), the half turn within the first.
//
// Protocol: in_valid only while busy is low (simulation stops otherwise); out_valid for one
// cycle CORDIC_ITERS + 1 clock edges after the edge that took the input (17, as the pipelined
// block's). busy is already low in out_valid's cycle: the next input can be taken on that
// cycle's edge, an angle every 18 clocks back to back. drop (and rst_n): back to idle, nothing
// comes out.

`default_nettype none

module cordic_iter
    import rx_front_rom_pkg::*;
#(
    // 1: the taking edge only stores the operands, and the normalisation goes
    // into the next one. The clocks are the same; for a requester far away on the chip.
    parameter bit IN_REG = 1'b0
) (
    input  wire logic                             clk,
    input  wire logic                             rst_n,     // synchronous, active low
    input  wire logic                             drop,
    input  wire logic                             in_valid,
    input  wire logic signed [CORDIC_IN_BITS-1:0] in_re,
    input  wire logic signed [CORDIC_IN_BITS-1:0] in_im,
    output logic                                  busy,
    output logic                                  out_valid,
    output logic signed [ANGLE_BITS-1:0]          out_angle
);
    localparam int IN = CORDIC_IN_BITS;
    localparam int CW = CORDIC_BITS;
    localparam int A  = ANGLE_BITS;
    localparam int N  = CORDIC_ITERS;
    localparam int T  = CORDIC_BITS - 3;
    localparam int LW = $clog2(IN + 1);
    localparam int IW = $clog2(N + 1);

    logic signed [IN-1:0] n_re, n_im;        // the operands normalised
    if (IN_REG) begin : g_reg
        // Taken with the request only, so that the synthesis can stop their clock (ADR 0004).
        always_ff @(posedge clk)
            if (in_valid) begin
                n_re <= in_re;
                n_im <= in_im;
            end
    end else begin : g_direct
        assign n_re = in_re;
        assign n_im = in_im;
    end

    // ---- block normalisation (combinational, into the taking edge; IN_REG: the one after it)
    // len is the bit length of the larger magnitude. The negations |re|, |im| would put a carry
    // chain before the leading-one search, on the path that limits the whole receiver
    // (silicon_probe.md, 2026-12-22), so it is taken from the ones' complement: for a negative
    // v, ~v = |v| − 1 has the length of |v| unless |v| = 2^k, where it is one bit short. There
    // ~v is k ones, `is_short` says so, and the operands move one place further right.
    logic [IN-1:0]  oc_re, oc_im, oc;
    logic [LW-1:0]  len;                     // of the ones' complements
    logic           is_short;
    logic signed [IN-1:0] s1_re, s1_im, sh_re, sh_im;
    assign oc_re = n_re ^ {IN{n_re[IN-1]}};
    assign oc_im = n_im ^ {IN{n_im[IN-1]}};
    assign oc    = oc_re | oc_im;

    always_comb begin
        logic ones_re, ones_im;              // a negative operand's bits below b are all ones
        len      = '0;
        ones_re  = n_re[IN-1];
        ones_im  = n_im[IN-1];
        is_short = ones_re || ones_im;       // len 0: −1
        for (int b = 0; b < IN; b++) begin
            ones_re = ones_re && oc_re[b];
            ones_im = ones_im && oc_im[b];
            if (oc[b]) begin
                len      = LW'(b + 1);
                is_short = ones_re || ones_im;
            end
        end
    end

    always_comb begin
        if (int'(len) > T) begin
            s1_re = n_re >>> (int'(len) - T);
            s1_im = n_im >>> (int'(len) - T);
        end else begin
            s1_re = n_re <<< (T - int'(len));
            s1_im = n_im <<< (T - int'(len));
        end
        sh_re = is_short ? s1_re >>> 1 : s1_re;
        sh_im = is_short ? s1_im >>> 1 : s1_im;
    end

    // ---- the registers
    typedef enum logic [1:0] {IDLE, HALF, ITER} state_t;
    state_t state;
    logic signed [CW-1:0] x, y;
    logic signed [A-1:0]  z;
    logic                 zero;
    logic [IW-1:0]        i;

    logic signed [A-1:0] atan_i;
    always_comb begin
        atan_i = '0;
        for (int k = 0; k < N; k++)
            if (int'(i) == k) atan_i = cordic_atan(k);
    end

    wire n_zero = (n_re == '0) && (n_im == '0);

    // The half turn goes into the first micro-rotation: only there can x be negative (each adds
    // |y >> i| to an x that is not), and there the shift is 0, so that turning the operands and
    // turning the results are the same integers. Turned: x' = −x and y' = −y in the sums below,
    // y_pos of y', and the angle's top bit flipped.
    wire turn  = x[CW-1];
    wire y_pos = turn ? y[CW-1] : !y[CW-1] && (y != '0);
    wire signed [CW-1:0] ys = y >>> i;
    wire signed [CW-1:0] xs = x >>> i;

    // ±p ± q in one carry chain: the complements' first one enters at the free place of the
    // carries saved, the second as the chain's own carry in.
    function automatic logic signed [CW-1:0] pm(input logic signed [CW-1:0] p, q,
                                                input logic neg_p, neg_q);
        logic [CW-1:0] a, b, c;
        logic          low;
        a = p ^ {CW{neg_p}};
        b = q ^ {CW{neg_q}};
        c = {a[CW-2:0] & b[CW-2:0], neg_p};
        {pm, low} = {a ^ b, 1'b1} + {c, neg_q};
        if (low) begin end                    // the place that makes the carry in
    endfunction

    assign busy = state != IDLE;

    always_ff @(posedge clk) begin
        if (!rst_n || drop) begin
            state     <= IDLE;
            out_valid <= 1'b0;
        end else begin
            out_valid <= 1'b0;
            case (state)
                IDLE: if (in_valid) begin
                    if (!IN_REG) begin
                        x    <= CW'(sh_re);    // |sh| ≤ 2^T: the low CW bits are the value
                        y    <= CW'(sh_im);
                        zero <= n_zero;
                    end
                    z     <= '0;
                    state <= HALF;
                end
                HALF: begin
                    if (IN_REG) begin
                        x    <= CW'(sh_re);
                        y    <= CW'(sh_im);
                        zero <= n_zero;
                    end
                    i     <= '0;
                    state <= ITER;
                end
                ITER: begin
                    x <= pm(x, ys, turn, y_pos == turn);
                    y <= pm(y, xs, turn, y_pos != turn);
                    z <= (y_pos ? z + atan_i : z - atan_i) ^ {turn, {(A-1){1'b0}}};
                    i <= i + 1'b1;
                    if (int'(i) == N - 1) begin
                        state     <= IDLE;
                        out_valid <= 1'b1;
                    end
                end
                default: state <= IDLE;
            endcase
        end
    end

    assign out_angle = zero ? '0 : z;

`ifndef SYNTHESIS
    always_ff @(posedge clk) begin
        if (rst_n && !drop && in_valid && busy) begin
            $error("cordic_iter: an input while busy");
            $stop;
        end
    end
`endif

    // The shifted components' top bits are their sign extension (|sh| ≤ 2^T).
    logic unused;
    assign unused = ^{sh_re[IN-1:CW], sh_im[IN-1:CW]};
endmodule

`default_nettype wire
