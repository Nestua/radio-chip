// Behaviour of the cells whose Liberty views have no function Yosys reads, for simulating a
// synthesised netlist without delays (synth.sh). Written from the foundry's Liberty views.
// The clock gate: its latch is open while the clock is low.
module sg13g2_lgcp_1(input CLK, input GATE, output GCLK);
  reg q;
  always_latch if (!CLK) q = GATE;
  assign GCLK = CLK & q;
endmodule
// The two-port SRAMs as hw/rtl/lib/ram_1w1r.sv uses them (tools/syn/ihp_sg13g2/ram_1w1r.sv): port A
// writes, port B reads, no test mode.
module RM_IHPSG13_2P_512x32_c2_bm_bist(
  input A_CLK, input A_MEN, input A_WEN, input A_REN, input [8:0] A_ADDR, input [31:0] A_DIN, input A_DLY,
  output [31:0] A_DOUT, input [31:0] A_BM, input A_BIST_CLK, input A_BIST_EN, input A_BIST_MEN, input A_BIST_WEN,
  input A_BIST_REN, input [8:0] A_BIST_ADDR, input [31:0] A_BIST_DIN, input [31:0] A_BIST_BM,
  input B_CLK, input B_MEN, input B_WEN, input B_REN, input [8:0] B_ADDR, input [31:0] B_DIN, input B_DLY,
  output reg [31:0] B_DOUT, input [31:0] B_BM, input B_BIST_CLK, input B_BIST_EN, input B_BIST_MEN, input B_BIST_WEN,
  input B_BIST_REN, input [8:0] B_BIST_ADDR, input [31:0] B_BIST_DIN, input [31:0] B_BIST_BM);
  reg [31:0] mem [0:511];
  assign A_DOUT = 32'b0;
  always @(posedge A_CLK) if (A_MEN && A_WEN) mem[A_ADDR] <= (A_DIN & A_BM) | (mem[A_ADDR] & ~A_BM);
  always @(posedge B_CLK) if (B_MEN && B_REN) B_DOUT <= mem[B_ADDR];
endmodule
module RM_IHPSG13_2P_64x32_c2(
  input A_CLK, input A_MEN, input A_WEN, input A_REN, input [5:0] A_ADDR, input [31:0] A_DIN, input A_DLY,
  output [31:0] A_DOUT,
  input B_CLK, input B_MEN, input B_WEN, input B_REN, input [5:0] B_ADDR, input [31:0] B_DIN, input B_DLY,
  output reg [31:0] B_DOUT);
  reg [31:0] mem [0:63];
  assign A_DOUT = 32'b0;
  always @(posedge A_CLK) if (A_MEN && A_WEN) mem[A_ADDR] <= A_DIN;
  always @(posedge B_CLK) if (B_MEN && B_REN) B_DOUT <= mem[B_ADDR];
endmodule
module RM_IHPSG13_2P_64x22_c2_bm_bist(
  input A_CLK, input A_MEN, input A_WEN, input A_REN, input [5:0] A_ADDR, input [21:0] A_DIN, input A_DLY,
  output [21:0] A_DOUT, input [21:0] A_BM, input A_BIST_CLK, input A_BIST_EN, input A_BIST_MEN, input A_BIST_WEN,
  input A_BIST_REN, input [5:0] A_BIST_ADDR, input [21:0] A_BIST_DIN, input [21:0] A_BIST_BM,
  input B_CLK, input B_MEN, input B_WEN, input B_REN, input [5:0] B_ADDR, input [21:0] B_DIN, input B_DLY,
  output reg [21:0] B_DOUT, input [21:0] B_BM, input B_BIST_CLK, input B_BIST_EN, input B_BIST_MEN, input B_BIST_WEN,
  input B_BIST_REN, input [5:0] B_BIST_ADDR, input [21:0] B_BIST_DIN, input [21:0] B_BIST_BM);
  reg [21:0] mem [0:63];
  assign A_DOUT = 22'b0;
  always @(posedge A_CLK) if (A_MEN && A_WEN) mem[A_ADDR] <= (A_DIN & A_BM) | (mem[A_ADDR] & ~A_BM);
  always @(posedge B_CLK) if (B_MEN && B_REN) B_DOUT <= mem[B_ADDR];
endmodule
