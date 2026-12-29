#!/bin/bash
# The receiver front's blocks with memories, each alone, and the front whole, through the open
# flow at 160 MHz (docs/gates/silicon_probe.md, 2026-11-30), as blocks.sh beside it does for
# the data path's. As run, on the build server.
#
#   front_mem_blocks.sh <tag> <src>   runs asic-<tag>_<block> from the tree <src> (hw/rtl
#                                     under it), with probe_run.sh
#   ONLY="rx_search rx_front"         the blocks to run (default: the four of the front;
#                                     det_a and det_b only when named)
#
# The stores go through the probe's wrapper (ram_1w1r.sv beside this file, as ram_1w1r_ihp.sv
# in the run): rx_decide's history (512 × 32, two read ports) is two of the PDK's 512 × 32
# macros; rx_latch's line (73 × 64, two read ports) and rx_search's ring (81 × 44) are
# deeper than the 64-word macros and wider than the 512-word one, and stay flip-flops. The
# macros' views and the wrapper are taken from a run that had them, $PROBE_ROOT/asic-$MACROS_FROM
# (default HL1, its design rx_handoff_data). Macros are placed by the flow. Every port has the
# placeholder of 20 % of the period as external delay; the hold margin is the probe's 0.3 ns
# for runs with macros (the founder, 2026-12-02; 0.2 in the runs journalled before).
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; TAG=$1; SRC=$(realpath "$2")
# The memory wrapper is that set-up's: one from before 2026-12-29 (HL1). A later one holds a clock gate and
# comes with a ram_1w2r of its own (rx_all.sh), which the lists here do not have.
M=$R/asic-${MACROS_FROM:-HL1}; MD=${MACROS_DESIGN:-rx_handoff_data}
common="/repo/hw/rtl/gen/rx_front_rom_pkg.sv /repo/hw/rtl/round_sat.sv /repo/hw/rtl/lib/smul_alone.sv /repo/hw/rtl/lib/mul_alone.sv /repo/hw/rtl/lib/sumge_alone.sv /repo/hw/rtl/lib/sum_alone.sv /repo/hw/rtl/lib/add_alone.sv /work/ram_1w1r_ihp.sv /repo/hw/rtl/lib/ram_1w2r.sv"
mk() {  # top, sources under hw/rtl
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
export HOLD_SLACK_MARGIN = 0.3
EOC
    cp -r "$M/macros" "$t/"; cp "$M/ram_1w1r_ihp.sv" "$t/"
    grep -E '^export ADDITIONAL_' "$M/$MD/config.mk" >> "$t/$top/config.mk"
    cat > "$t/$top/constraint.sdc" <<EOC
current_design $top
set clk_period 6.25
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
    PROBE_CORES=${PROBE_CORES:-6} "$R/tools/probe_run.sh" start "${TAG}_$top" "T${TAG}_$top" "$SRC"
}
want() { case " ${ONLY:-rx_latch rx_search rx_decide rx_front} " in *" $1 "*) return 0 ;; esac; return 1; }
want rx_latch  && mk rx_latch  rx_latch.sv
want rx_search && mk rx_search rx_search.sv
want rx_decide && mk rx_decide nco_table.sv nco.sv ltf_corr1.sv narrow_wr.sv narrow_rd.sv ../../tools/syn/ihp_sg13g2/clock_gate.sv rx_decide.sv
# The detectors alone (ONLY="det_a det_b"): det_a with its S memory, det_b (Q22) none.
want det_a     && mk det_a     ../../tools/syn/ihp_sg13g2/clock_gate.sv lib/word_store.sv det_a.sv
want det_b     && mk det_b     ../../tools/syn/ihp_sg13g2/clock_gate.sv lib/word_store.sv det_b.sv
want rx_front  && mk rx_front  ../../tools/syn/ihp_sg13g2/clock_gate.sv lib/word_store.sv dc_block.sv det_a.sv det_b.sv cordic_iter.sv cordic_arb.sv nco_table.sv nco.sv rx_latch.sv ltf_corr.sv rx_search.sv ltf_corr1.sv narrow_wr.sv narrow_rd.sv rx_decide.sv rx_front.sv
date +%H:%M
