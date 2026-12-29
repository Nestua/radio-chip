#!/bin/bash
# The receiver front's blocks without memories, each alone through the open flow at
# 160 MHz (docs/gates/silicon_probe.md, 2026-11-29, the entry of the four blocks), as
# blocks.sh beside it does for the data path's. As run, on the build server.
#   front_blocks.sh <tag> <src>     runs asic-<tag>_<block> from the tree <src> (hw/rtl
#                                   under it), with probe_run.sh
set -euo pipefail
R=/data/radio-chip; TAG=$1; SRC=$(realpath "$2")
common="/repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/round_sat.sv /repo/hw/rtl/lib/smul_alone.sv /repo/hw/rtl/lib/mul_alone.sv /repo/hw/rtl/lib/sumge_alone.sv /repo/hw/rtl/lib/sum_alone.sv /repo/hw/rtl/lib/add_alone.sv"
mk() {
    local top=$1; shift
    local t=$R/asic-T${TAG}_$top
    rm -rf "$t"; mkdir -p "$t/$top"
    local files="$common"
    for f in "$@"; do files="$files /repo/hw/rtl/$f"; done
    cat > "$t/$top/config.mk" <<EOC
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
    cat > "$t/$top/constraint.sdc" <<EOC
current_design $top
set clk_period 6.25
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
    PROBE_CORES=4 "$R/tools/probe_run.sh" start "${TAG}_$top" "T${TAG}_$top" "$SRC"
}
mk nco       nco_table.sv nco.sv
mk det_a     ../../tools/syn/ihp_sg13g2/clock_gate.sv lib/word_store.sv det_a.sv
mk ltf_corr  ../../tools/syn/ihp_sg13g2/clock_gate.sv ltf_corr.sv
mk ltf_corr1 ltf_corr1.sv
date +%H:%M
