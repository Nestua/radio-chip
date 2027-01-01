#!/bin/bash
# A block of the receiver hardened as a macro for the whole (R0-08d, Q30: the founder,
# 2026-12-21, "harden the big blocks as macros"). On the build server, with block_pdn.tcl
# beside this file and probe_run.sh under $PROBE_ROOT/tools.
#
#   block.sh start    <tag> <src> <module>   the block alone through the flow at 160 MHz:
#                                            asic-<tag>_<module>, from the tree <src>
#   block.sh abstract <tag> <module>         after it ended: its LEF and Liberty views
#                                            (ORFS generate_abstract) and its GDS, copied to
#                                            asic-<tag>_<module>/views for rx_all.sh's HARD
#
# The block is closed as the blocks alone were (constraint: inputs and outputs at 0.2 of the
# period, as rx_all's own), with two changes for the whole above it: the
# signals route up to Metal4 only and the supply is a Metal4/Metal5 ring and stripes with its
# pins there (block_pdn.tcl), so the whole's grid and wires pass over it on the top metals.
#
# IO_IN, IO_OUT (default 0.2): the share of the period left outside the block on its inputs and
# on its outputs. OUT_LOAD (pF, none unless given): a load on every output, so that the block
# sizes its output drivers for the wires of the whole. mt1 at 0.2/0.2 and no load left the
# whole 0.67 ns short at CTS: an output of the tracker (cr_im) reached its pin 1.78 ns after
# the clock with a 0.41 ns slew and then crossed 4 ns of the whole's logic.
# OUT_TIGHT ("<port pattern>:<share> ...", none unless given): a larger share than IO_OUT for some
# outputs. cr_* of the tracker and of the symbol block cross a multiplexer and the CORDIC's
# input stage (4 ns) in the whole; mh7, whose tracker had 0.5, failed there.
# CTS_BUF (default sg13g2_buf_8, as mt6, mv5 and msa): the clock tree's buffer; CTS_BUF="" leaves the
# choice to the flow, which takes sg13g2_buf_16 (as the blocks before them).
# UTIL (default 55): the core's utilisation in percent, the cells after synthesis over the core; the
# placement's density is set 0.13 above it. The blocks of the whole up to co50 had 40 (density 0.60), and
# more than half of their place was empty (silicon_probe.md, 2027-01-01).
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; D=$(cd "$(dirname "$0")" && pwd)
die() { echo "block: $*" >&2; exit 1; }
files() {  # the block's sources, as the runs of each alone named them
    local p=/repo/hw/rtl
    case $1 in
    rx_track_n)
        echo "$p/gen/rx_front_rom_pkg.sv $p/gen/fft64_rom_pkg.sv $p/gen/rx_channel_pkg.sv" \
             "$p/gen/rx_symbol_pkg.sv $p/gen/rx_track_pkg.sv $p/round_sat.sv $p/lib/add_alone.sv" \
             "$p/lib/mul_alone.sv $p/lib/smul_alone.sv $p/lib/absmul_alone.sv $p/lib/sumge_alone.sv" \
             "$p/lib/sum_alone.sv $p/lib/abssub_alone.sv $p/cordic_iter.sv $p/cordic_share.sv" \
             "$p/div_serial.sv $p/div_share.sv $p/rx_track_n.sv" ;;
    viterbi)
        echo "$p/viterbi.sv" ;;
    rx_symbol_n)
        echo "$p/gen/rx_front_rom_pkg.sv $p/gen/fft64_rom_pkg.sv $p/gen/rx_channel_pkg.sv" \
             "$p/gen/rx_symbol_pkg.sv $p/gen/rx_track_pkg.sv $p/round_sat.sv /work/ram_1w1r_ihp.sv" \
             "$p/lib/mul_alone.sv $p/lib/smul_alone.sv $p/lib/absmul_alone.sv $p/lib/addround_alone.sv" \
             "$p/lib/shclip_alone.sv $p/lib/sum_alone.sv $p/lib/abssub_alone.sv $p/nco_table.sv" \
             "$p/rx_sym_slice.sv $p/rx_symbol_n.sv" ;;
    *) die "no source list for $1" ;;
    esac
}
srams() {  # the SRAM macros inside the block, from the set-up of the whole (MACROS_FROM)
    case $1 in rx_symbol_n) echo "RM_IHPSG13_2P_64x32_c2 RM_IHPSG13_2P_64x22_c2_bm_bist" ;; esac
}
case ${1:-} in
start)
    [ $# -eq 4 ] || die "start <tag> <src> <module>"
    tag=$2; src=$(realpath "$3"); m=$4; name=${tag}_$m
    util=${UTIL:-55}
    [[ $util =~ ^[0-9]+$ ]] && [ "$util" -ge 20 ] && [ "$util" -le 80 ] || die "UTIL: a whole number, 20 to 80"
    srcs=$(files "$m")   # here, not in the heredoc, where a failure would not stop the script
    tp=$R/asic-tpl_$name; rm -rf "$tp"; mkdir -p "$tp/$m"
    cp "$D/block_pdn.tcl" "$tp/$m/pdn.tcl"
    cat > "$tp/$m/config.mk" <<EOT
export DESIGN_NAME = $m
export DESIGN_NICKNAME = $m
export PLATFORM = ihp-sg13g2
export SYNTH_HDL_FRONTEND = slang
export VERILOG_FILES = $srcs
export SDC_FILE = /work/$m/constraint.sdc
export CORE_UTILIZATION = $util
export PLACE_DENSITY ?= 0.$((util + 13))
export TNS_END_PERCENT = 100
export SYNTH_MEMORY_MAX_BITS = 16384
export HOLD_SLACK_MARGIN = 0.3
export MAX_ROUTING_LAYER = Metal4
export PDN_TCL = /work/$m/pdn.tcl
EOT
    cat > "$tp/$m/constraint.sdc" <<EOT
current_design $m
set clk_period 6.25
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * ${IO_IN:-0.2}] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * ${IO_OUT:-0.2}] -clock clk [all_outputs]
EOT
    b=${CTS_BUF-sg13g2_buf_8}
    [ -z "$b" ] || echo "export CTS_ARGS = -sink_clustering_enable -repair_clock_nets -buf_list $b -root_buf $b" >> "$tp/$m/config.mk"
    if [ -n "$(srams "$m")" ]; then
        from=$R/asic-${MACROS_FROM:-HL1}; lef=""; gds=""; typ=""; slow=""; fast=""
        mkdir -p "$tp/macros"; cp "$from/ram_1w1r_ihp.sv" "$tp/"
        for c in $(srams "$m"); do
            cp "$from/macros/$c".gds "$from/macros/$c".lef "$from/macros/$c"_{typ,slow,fast}_*.lib "$tp/macros/"
            lef="$lef /work/macros/$c.lef"; gds="$gds /work/macros/$c.gds"
            typ="$typ /work/macros/${c}_typ_1p20V_25C.lib"; slow="$slow /work/macros/${c}_slow_1p08V_125C.lib"
            fast="$fast /work/macros/${c}_fast_1p32V_m55C.lib"
        done
        { echo "export ADDITIONAL_LEFS =$lef"; echo "export ADDITIONAL_GDS =$gds"
          echo "export ADDITIONAL_TYP_LIBS =$typ"; echo "export ADDITIONAL_SLOW_LIBS =$slow"
          echo "export ADDITIONAL_FAST_LIBS =$fast"; } >> "$tp/$m/config.mk"
        # The SRAMs' supply straps come in pieces of 21 um: a 40 um pitch misses some (ms1).
        sed -i '/-layer {Metal5}/s/-pitch {40.0} -offset {10.0}/-pitch {20.0} -offset {5.0}/' "$tp/$m/pdn.tcl"
        grep -q 'pitch {20.0}' "$tp/$m/pdn.tcl" || die "the Metal5 pitch was not changed"
        cat "$D/block_pdn_sram.tcl" >> "$tp/$m/pdn.tcl"
    fi
    for o in ${OUT_TIGHT:-}; do
        echo "set_output_delay [expr \$clk_period * ${o##*:}] -clock clk [get_ports {${o%:*}}]" >> "$tp/$m/constraint.sdc"
    done
    [ -z "${OUT_LOAD:-}" ] || echo "set_load $OUT_LOAD [all_outputs]" >> "$tp/$m/constraint.sdc"
    PROBE_CORES=${PROBE_CORES:-8} "$R/tools/probe_run.sh" start "$name" "tpl_$name" "$src"
    rm -rf "$tp" ;;
abstract)
    [ $# -eq 3 ] || die "abstract <tag> <module>"
    m=$3; d=$R/asic-$2_$m; [ -f "$d/DONE" ] && [ "$(cat "$d/DONE")" = 0 ] || die "$d has not ended well"
    # Views of an earlier try do not outlive a failure of this one.
    [ ! -d "$d/views" ] || rm -r "$d/views"
    # do-: the views of the routed result as it is; without it make routed a gated netlist's block again
    # (SYNTH_NETLIST_FILES, mv3).
    docker run --rm -v "$(cat "$d/SOURCE")":/repo:ro -v "$d":/work openroad/orfs:latest bash -lc \
        "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd /OpenROAD-flow-scripts/flow; \
         make DESIGN_CONFIG=/work/$m/config.mk WORK_HOME=/work/$m/run do-generate_abstract" \
        > "$d/abstract.log" 2>&1 || die "generate_abstract failed, see $d/abstract.log"
    res=$d/$m/run/results/ihp-sg13g2/$m/base
    # No views of a block with a supply pin that the grid does not reach.
    printf 'read_db /r/6_final.odb\nforeach n {VDD VSS} { check_power_grid -net $n }\nputs "GRID OK"\nexit\n' > "$d/grid.tcl"
    docker run --rm -v "$res":/r:ro -v "$d/grid.tcl":/grid.tcl:ro openroad/orfs:latest \
        /OpenROAD-flow-scripts/tools/install/OpenROAD/bin/openroad -exit /grid.tcl > "$d/grid.log" 2>&1 || true
    grep -q "GRID OK" "$d/grid.log" && ! grep -q "PSM-0038\|PSM-0039\|PSM-0069" "$d/grid.log" ||
        die "the power grid does not reach every supply pin, see $d/grid.log"
    mkdir -p "$d/views"
    cp "$res/$m.lef" "$res/6_final.gds" "$d/views/"
    for c in typ slow fast; do [ -f "$res/${m}_$c.lib" ] && cp "$res/${m}_$c.lib" "$d/views/"; done
    [ -f "$res/$m.lib" ] && cp "$res/$m.lib" "$d/views/"
    ls -la "$d/views" ;;
*) die "start | abstract (see the header)" ;;
esac
