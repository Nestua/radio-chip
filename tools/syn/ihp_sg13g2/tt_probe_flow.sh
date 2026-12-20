#!/bin/bash
# The silicon probe's Tiny Tapeout harness (hw/asic/tt/tt_probe.sv, R0-14 (a)) through the
# open flow: area and timing of the harness with its four blocks and the ring oscillators, no macros, at the period
# given (default 20 ns, 50 MHz: the shuttle's clock is a few to a few tens of MHz). One run,
# asic-<name>; read it with probe_run.sh status / keep and corner.sh's way of re-timing.
# docs/gates/silicon_probe.md, 2026-12-19.
#
#   tt_probe_flow.sh <src> <name> [period_ns]   <src> a tree with hw/rtl and hw/asic
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; SRC=$(realpath "$1"); name=$2; period=${3:-20.0}
top=tt_probe; d=$R/asic-T_${name}
rm -rf "$d"; mkdir -p "$d/$top"
files="/repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/round_sat.sv /repo/hw/rtl/scrambler.sv"
files="$files /repo/hw/rtl/conv_encoder.sv /repo/hw/rtl/cordic_iter.sv"
# The ring oscillators (ADR 0014): the PDK-cell rings, not the simulation model.
files="$files /repo/hw/asic/tt/ring_osc.sv /repo/hw/asic/tt/ring_meter.sv /repo/hw/asic/tt/tt_probe.sv"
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
EOC
cat > "$d/$top/constraint.sdc" <<EOC
current_design $top
set clk_period $period
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
PROBE_CORES=${PROBE_CORES:-6} "$R/tools/probe_run.sh" start "$name" "T_$name" "$SRC"
