#!/bin/bash
# rx_data_n's area over N chains (R0-17, ADR 0013's area consequence; docs/gates/
# silicon_probe.md 2026-12-16): one run per N, asic-dn<N>, set up as blocks.sh's macro blocks,
# with a wrapper top per N that fixes NCH and NTX = min(NCH, 6). Read the area after synthesis
# (synth_stat.txt) and after placement (3_4_place_resized.log), then stop the run.
#
#   rx_data_n_area.sh <src> <N> ...     <src> a tree with hw/rtl; as run: src-dn1 (81dbdef), 1 2 8
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; SRC=$(realpath "$1"); shift; M=$R/asic-${MACROS_FROM:-P1}
common="/repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/gen/fft64_rom_pkg.sv /repo/hw/rtl/gen/rx_channel_pkg.sv /repo/hw/rtl/gen/rx_symbol_pkg.sv /repo/hw/rtl/gen/rx_track_pkg.sv /repo/hw/rtl/round_sat.sv"
rtl="lib/add_alone.sv lib/mul_alone.sv lib/smul_alone.sv lib/sum_alone.sv lib/absmul_alone.sv lib/addround_alone.sv lib/shclip_alone.sv lib/abssub_alone.sv fft64.sv div_serial.sv div_share.sv rx_chan_slice.sv rx_channel_n.sv cordic_iter.sv cordic_share.sv nco_table.sv rx_sym_slice.sv rx_symbol_n.sv rx_track_n.sv rx_deint.sv viterbi.sv conv_encoder.sv rx_signal.sv rx_octets.sv rx_data_n.sv"
for n in "$@"; do
  t=$(( n > 6 ? 6 : n )); top=rx_data_n$n; d=$R/asic-T_$top
  rm -rf "$d"; mkdir -p "$d/$top"
  cat > "$d/$top.sv" <<EOV
\`default_nettype none
module $top (input wire clk, input wire rst_n, input wire [15:0] ratio,
  input wire in_valid, output logic in_ready, input wire in_end, input wire [1:0] in_kind,
  input wire in_first, input wire [$n*13-1:0] in_re, input wire [$n*13-1:0] in_im,
  input wire [$n*3-1:0] xcvr, input wire [21:0] in_cfo, input wire [7:0] in_tag,
  input wire [15:0] age,
  output logic sig_valid, output logic [7:0] sig_tag, output logic sig_fail,
  output logic [10:0] sig_symbols, output logic sig_patient, output logic rx_start,
  output logic [2:0] rx_rate, output logic [11:0] rx_length, output logic oct_valid,
  output logic [7:0] oct_data, output logic oct_first, output logic oct_last,
  output logic [6:0] oct_seed, output logic [15:0] oct_service, output logic rx_end,
  output logic [2:0] rx_end_status, output logic [1:0] rx_end_info,
  output logic rx_age_valid, output logic [15:0] rx_age);
  rx_data_n #(.NCH($n), .NTX($t)) u (.*);
endmodule
\`default_nettype wire
EOV
  files="$common /work/ram_1w1r_ihp.sv /work/clock_gate_ihp.sv"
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
  cp -r "$M/macros" "$d/"; cp "$M/ram_1w1r_ihp.sv" "$d/"; cp "$(dirname "$0")/clock_gate.sv" "$d/clock_gate_ihp.sv"
  grep -E '^export ADDITIONAL_' "$M/rx_data/config.mk" >> "$d/$top/config.mk"
  cat > "$d/$top/constraint.sdc" <<EOC
current_design $top
set clk_period 6.25
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
  PROBE_CORES=${PROBE_CORES:-6} "$R/tools/probe_run.sh" start "dn$n" "T_$top" "$SRC"
done
