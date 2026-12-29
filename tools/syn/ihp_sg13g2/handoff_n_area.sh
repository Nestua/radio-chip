#!/bin/bash
# rx_handoff_n's area over N chains (R0-17, the front over N chains; docs/gates/silicon_probe.md
# 2026-12-18): one run per N, asic-hn<N>, set up as rx_data_n_area.sh's (blocks.sh's macro
# blocks), the macros and their files from HL1 (the hand-off's set-up), with a wrapper top per
# N that fixes NCH. Read the area after synthesis (synth_stat.txt) and after placement
# (3_4_place_resized.log), then stop the run.
#
#   handoff_n_area.sh <src> <N> ...     <src> a tree with hw/rtl; as run: src-hn1 (main), 1 2 8
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; SRC=$(realpath "$1"); shift; M=$R/asic-${MACROS_FROM:-HL1}
common="/repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/round_sat.sv"
rtl="lib/add_alone.sv lib/mul_alone.sv lib/smul_alone.sv lib/absmul_alone.sv lib/sumge_alone.sv lib/sum_alone.sv lib/abssub_alone.sv nco_table.sv ../../tools/syn/ihp_sg13g2/clock_gate.sv lib/word_store.sv dc_estimate.sv rx_hand_slice.sv rx_handoff_n.sv"
for n in "$@"; do
  top=rx_handoff_n$n; d=$R/asic-T_$top
  rm -rf "$d"; mkdir -p "$d/$top"
  cat > "$d/$top.sv" <<EOV
\`default_nettype none
module $top (input wire clk, input wire rst_n, input wire in_valid,
  input wire [$n*12-1:0] in_re, input wire [$n*12-1:0] in_im,
  input wire acq_valid, input wire [8:0] acq_fft, input wire [21:0] acq_cfo,
  input wire sig_valid, input wire [7:0] sig_tag, input wire sig_fail,
  input wire [10:0] sig_symbols, input wire sig_patient, input wire out_ready,
  output logic out_valid, output logic out_end, output logic [1:0] out_kind,
  output logic out_first, output logic [$n*13-1:0] out_re, output logic [$n*13-1:0] out_im,
  output logic [21:0] out_cfo, output logic [7:0] out_tag, output logic hold,
  output logic [15:0] age);
  rx_handoff_n #(.NCH($n)) u (.*);
endmodule
\`default_nettype wire
EOV
  files="$common /work/ram_1w1r_ihp.sv"
  for f in $rtl; do files="$files /repo/hw/rtl/$f"; done
  files="$files /work/$top.sv"
  cat > "$d/$top/config.mk" <<EOC
export DESIGN_NAME = $top
export DESIGN_NICKNAME = $top
export PLATFORM = ihp-sg13g2
export SYNTH_HDL_FRONTEND = slang
export VERILOG_FILES = $files
export SDC_FILE = /work/$top/constraint.sdc
export CORE_UTILIZATION = 40
export PLACE_DENSITY ?= 0.60
export TNS_END_PERCENT = 100
export SYNTH_MEMORY_MAX_BITS = 16384
EOC
  cp -r "$M/macros" "$d/"; cp "$M/ram_1w1r_ihp.sv" "$d/"
  grep -hE '^export ADDITIONAL_' "$M"/*/config.mk >> "$d/$top/config.mk"
  cat > "$d/$top/constraint.sdc" <<EOC
current_design $top
set clk_period 6.25
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
  PROBE_CORES=${PROBE_CORES:-6} "$R/tools/probe_run.sh" start "hn$n" "T_$top" "$SRC"
done
