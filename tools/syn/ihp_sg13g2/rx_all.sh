#!/bin/bash
# The receiver whole (rx_all.sv beside this file: rx_front, rx_handoff and rx_data) through
# the open flow at 160 MHz (docs/gates/silicon_probe.md, 2026-11-30). As run, on the build
# server, with rx_all.sv, rx_all_macros.tcl and rx_handoff_data_io.tcl beside this file.
#
#   rx_all.sh <tag> <src> [seed]   runs asic-<tag>_rx_all from the tree <src> (hw/rtl under it)
#
# The set-up is that of a run of rx_handoff with rx_data, $PROBE_ROOT/asic-$MACROS_FROM
# (default HL1; tools/syn/ihp_sg13g2/rx_handoff_data.mk is its config.mk): its macros' views,
# memory wrapper, constraint and settings, with the front's sources added, the top replaced
# and twelve macros placed by hand. rx_latch's line and rx_search's ring stay flip-flops, as
# in front_mem_blocks.sh.
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; TAG=$1; SRC=$(realpath "$2"); SEED=${3:-1}
D=$(cd "$(dirname "$0")" && pwd); M=$R/asic-${MACROS_FROM:-HL1}
t=$R/asic-T${TAG}_rx_all
rm -rf "$t"; mkdir -p "$t/rx_all"
cp -r "$M/macros" "$t/"; cp "$M/ram_1w1r_ihp.sv" "$t/"
cp "$D/rx_all.sv" "$t/"; cp "$D/rx_all_macros.tcl" "$t/rx_all/macros.tcl"
cp "$D/rx_handoff_data_io.tcl" "$t/rx_all/io.tcl"
front=""
for f in lib/sumge_alone.sv lib/sum_alone.sv lib/abssub_alone.sv nco_table.sv lib/ram_1w2r.sv dc_block.sv det_a.sv cordic.sv \
         cordic_arb.sv nco.sv rx_latch.sv ltf_corr.sv rx_search.sv ltf_corr1.sv narrow_wr.sv \
         narrow_rd.sv rx_decide.sv rx_front.sv; do front="$front /repo/hw/rtl/$f"; done
sed -e 's/rx_handoff_data/rx_all/g' -e "s|/work/rx_all.sv|$front /work/rx_all.sv|" \
    -e "s/^export GPL_RANDOM_SEED.*/export GPL_RANDOM_SEED = $SEED/" \
    "$M/rx_handoff_data/config.mk" > "$t/rx_all/config.mk"
sed 's/rx_handoff_data/rx_all/g' "$M/rx_handoff_data/constraint.sdc" > "$t/rx_all/constraint.sdc"
PROBE_CORES=${PROBE_CORES:-8} "$R/tools/probe_run.sh" start "${TAG}_rx_all" "T${TAG}_rx_all" "$SRC"
date +%H:%M
