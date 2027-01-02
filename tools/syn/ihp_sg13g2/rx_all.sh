#!/bin/bash
# The receiver whole (rx_all.sv beside this file: rx_front, rx_handoff and rx_data) through
# the open flow at 160 MHz (docs/gates/silicon_probe.md, 2026-11-30). As run, on the build
# server, with rx_all.sv, rx_all_macros*.tcl and rx_handoff_data_io.tcl beside this file.
#
#   rx_all.sh <tag> <src> [seed]   runs asic-<tag>_rx_all from the tree <src> (hw/rtl under it)
#
# The set-up is that of a run of rx_handoff with rx_data, $PROBE_ROOT/asic-$MACROS_FROM
# (default HL1; tools/syn/ihp_sg13g2/rx_handoff_data.mk was its config.mk, and names more
# files since): its macros' views, constraint and settings (the memory wrappers are those beside this file), with the front's
# sources and the files that config lacks added (a file it names is not added again), the
# top replaced
# and its macros placed by hand (MACROS_TCL below). rx_search's ring is four macros of 64
# words in two banks (ram_1w1r.sv beside this file).
#
# The hold margin asked of the repair is 0.3 ns (the founder, 2026-12-02), whatever the
# set-up taken has: 0.2 left the deinterleaver macro's pins 0.02 ns short in one seed of
# the whole and the 512-word history macro's short before (silicon_probe.md, 2026-11-30 and
# 12-02). HOLD_SLACK_MARGIN=<ns> in the environment gives another.
#
# CAP_MARGIN=<percent> (25 unless given): how far under the capacitance limit the repair of the
# nets aims. It works on estimates, and the extracted wires are up to 27 % heavier: without it
# the whole ended with 33 nets over their limit, with it with 3 (silicon_probe.md, 2027-01-02).
#
# Rows are cut 20.5 um to either side of every macro, so that the 40 um between two macros
# of a row holds none. The grid serves the rails of such a gap by a stripe in it, and where
# a stripe of the regular pitch only grazes the gap's edge no via is made and none is added:
# d1 and d2 ended at the final report's check of the grid for ten ground rails so, which
# 1 um of die decides (silicon_probe.md, 2026-12-02; pdn_check.sh beside this file).
#
# OUT_CLOCK_LATENCY=<ns> (2.0 unless given; empty for the port's ideal edge): the outputs
# are required against a clock that arrives
# that much after the port's edge, in place of the edge itself. Whatever takes the outputs
# is on the same tree, and with the ideal edge the launching flip-flop's clock network delay
# (2.0 to 2.5 ns here) is counted against the output: rx_age failed by 0.03 to 0.49 ns in
# three runs for that alone, and the repair worked on it (silicon_probe.md, 2026-11-30 and
# 12-01). 2.0 is the tree's earliest leaf in w1. Before the clock tree is built the outputs
# are that much easier than they will be.
#
# IN_CLOCK_LATENCY=<ns> (2.0 unless given; empty for the ideal edge): the same for the
# inputs, which are then launched by a
# clock that arrives that much after the port's edge. With the ideal edge the inputs change
# 2 ns before the clock reaches the flip-flops and the memory they go to, and the hold
# repair delays them: seven to nine delay cells an input, 3.1 to 3.8 ns, and dc_block's
# accumulator behind them missed setup in two runs (h3, i2; silicon_probe.md, 2026-12-03).
# With 2.0 the input paths read have none to two, 0.8 ns (k1 to m2; 2026-12-04). Before the
# clock tree is built the inputs are that much harder than they will be.
#
# CORE_CLOCK_LATENCY=<ns> (empty unless given): the arrival assumed for the registers' own
# clock until the clock tree is built (the flow's set_propagated_clock then drops it: checked
# on mk5's database). With it equal to the two above, inputs and outputs are as hard in
# placement as the flow thinks they will be. Do not take the number from the report after the
# clock tree: its wires are estimates, and the same tree arrives after 3.9 to 5.2 ns there,
# 2.2 to 2.8 after global routing (mk5; silicon_probe.md, 2026-12-22).
#
# DECIDE_CHANNEL=<um> (with MACROS_TCL=rx_all_macros.tcl only; 240 unless given; empty for
# back to back): rx_decide's two history
# macros with their pins facing each other across a channel that wide (the lower MX, the
# upper R0) in place of back to back 20 um apart (rx_all_macros.tcl, the placement of
# every run before 2026-12-06). Back to back the block's four multipliers lay on both
# sides of the pair in three runs and its products failed by 0.25 to 0.89 ns; across
# 240 um they were in the channel in both seeds run and the products closed
# (silicon_probe.md, 2026-12-06 and 12-07).
#
# SETUP_SLACK_MARGIN=<ns> (0.3 unless given; empty for the flow's zero): the setup margin
# the flow's repair is asked for at the floorplan (where it changed nothing), after the
# clock tree and after global routing. Those
# repairs work against estimates of the wires, and the final report differed from the
# last one by 0.3 ns down and 0.6 ns up at single endpoints: with zero jb1 and jb2 ended
# at -0.03 and +0.07 ns, with 0.3 on the same placements (and 16 threads for 8) kb1 and kb2 at +0.25 and
# +0.10 ns, for 0.02 mm2 of cells and 13 to 26 min more of repair (silicon_probe.md,
# 2026-12-07).
set -euo pipefail
# Both defaults are those of kb1, kb2. To repeat a run before them (with
# MACROS_TCL=rx_all_macros.tcl): DECIDE_CHANNEL= and SETUP_SLACK_MARGIN= (both empty), or
# DECIDE_CHANNEL=160, =240 for ja, jb.
SETUP_SLACK_MARGIN=${SETUP_SLACK_MARGIN-0.3}
# The founder, 2026-12-05: 2.0 is the default of both, as every run of the whole started
# since 2026-12-03 12:52 UTC was given. An assumption about what is beyond the ports, not a
# measurement. To repeat an earlier run: IN_CLOCK_LATENCY= (empty), and for w1 to w3 also
# OUT_CLOCK_LATENCY=.
OUT_CLOCK_LATENCY=${OUT_CLOCK_LATENCY-2.0}; IN_CLOCK_LATENCY=${IN_CLOCK_LATENCY-2.0}
# Only rx_all_macros_edge2.tcl places every macro of today's RTL: the others have no place for detector A's
# memories, and macros_placed.tcl then stops the flow; they repeat runs of trees from before those.
# MACROS_TCL=<file beside this one> (rx_all_macros_edge2.tcl unless given): the placement
# of the macros. The default has every macro on the top or the bottom edge of the
# core and the three history macros side by side: ec1 to ec4 closed with it in four seeds,
# +0.27 to +0.34 ns, where the placement before (rx_all_macros.tcl with the channel) failed
# in four of four, in the two read on nets with pins on both sides of a history macro
# (silicon_probe.md, 2026-12-08). DECIDE_CHANNEL is applied to rx_all_macros.tcl alone (it
# edits its lines) and is refused with another file: MACROS_TCL=rx_all_macros.tcl repeats
# nb1 to nb4 and, with the settings above, the runs before them.
MACROS_TCL=${MACROS_TCL:-rx_all_macros_edge2.tcl}
# HARD="<module>:<tag> ..." (none unless given): blocks hardened as macros (R0-08d, Q30: the
# founder, 2026-12-21). Each <module> is taken from the views hard/block.sh made in
# asic-<tag>_<module>/views (its LEF, Liberty and GDS), is a blackbox in synthesis, gets a
# grid over it (hard/top_pdn.tcl) and is placed by hard/place.tcl after MACROS_TCL's macros.
# HARD_PLACE: row (default, across the middle) or column (on the right edge); HARD_GAP=<um> (80
# unless given): the space between the blocks.
# CTS_ARGS (HARD only): the clock tree's options. The default is that of mk4 on; mh7 and mk1 had it without
# -sink_clustering_levels 1, mh5 also without -clustering_exponent 2; mh1 to mh4 had the flow's
# own: CTS_ARGS="".
# SHORT_TREE=1 (HARD only; for a netlist with clock gates, as co5): the clock tree step does not wait for
# the blocks' inner delay (-no_insertion_delay, added to CTS_ARGS) and first clones every gate with
# more than CTS_SPLIT_GATES (64 unless given) flip-flops (clock_tree/split_gates.tcl): R0-19.
# CTS_SPLIT_FOR="<gate> <n> ..." sets the groups of single gates (16 for the data path's own unless given; empty,
# as in the layouts up to co30, turns it off).
# After the step it takes out the buffers in front of the gates that drive one other buffer, where the joined
# wire stays under CTS_JOIN_SINGLE um (1000 unless given); CTS_HOLD_EXTRA="<clock pin> <ns> ..." asks more hold
# margin at a hardened block's inputs (0.2 ns at the symbol block unless given). Empty turns either off.
# The tree is built from CTS_BUF, sg13g2_buf_8 unless given (as co11); CTS_BUF="" leaves the choice to the
# flow, which takes sg13g2_buf_16 everywhere (co5 to co10).
HARD=${HARD:-}
CTS_ARGS=${CTS_ARGS--sink_clustering_enable -repair_clock_nets -macro_clustering_size 2 -macro_clustering_max_diameter 500 -clustering_exponent 2 -sink_clustering_levels 1}
case ${SHORT_TREE:-0} in
    0) ;;
    1) [ -n "$HARD" ] || { echo "rx_all: SHORT_TREE needs HARD" >&2; exit 1; }
       CTS_ARGS="$CTS_ARGS -no_insertion_delay"
       CTS_BUF=${CTS_BUF-sg13g2_buf_8}
       [ -z "$CTS_BUF" ] || CTS_ARGS="$CTS_ARGS -buf_list $CTS_BUF -root_buf $CTS_BUF" ;;
    *) echo "rx_all: SHORT_TREE is 0 or 1" >&2; exit 1 ;;
esac
case ${HARD_PLACE:-row} in row|column) ;; *) echo "rx_all: HARD_PLACE is row or column" >&2; exit 1 ;; esac
if [ "$MACROS_TCL" = rx_all_macros.tcl ]; then
    DECIDE_CHANNEL=${DECIDE_CHANNEL-240}
elif [ -n "${DECIDE_CHANNEL:-}" ]; then
    echo "rx_all: DECIDE_CHANNEL is for MACROS_TCL=rx_all_macros.tcl" >&2; exit 1
else
    DECIDE_CHANNEL=
fi
R=${PROBE_ROOT:-/data/radio-chip}; TAG=$1; SRC=$(realpath "$2"); SEED=${3:-1}
D=$(cd "$(dirname "$0")" && pwd); M=$R/asic-${MACROS_FROM:-HL1}
t=$R/asic-T${TAG}_rx_all
rm -rf "$t"; mkdir -p "$t/rx_all"
cp -r "$M/macros" "$t/"
# The memory wrappers beside this file; RAM_MID_FLOPS=1: memories of 65 to 511 words in flip-flops.
for f in ram_1w1r ram_1w2r; do
    { [ "${RAM_MID_FLOPS:-}" != 1 ] || echo '`define RAM_MID_FLOPS'; cat "$D/$f.sv"; } > "$t/${f}_ihp.sv"
done
cp "$D/clock_gate.sv" "$t/clock_gate_ihp.sv"   # hw/rtl/lib/clock_gate.sv as the library's cell
cp "$D/rx_all.sv" "$t/"; cp "$D/$MACROS_TCL" "$t/rx_all/macros.tcl"
cp "$D/rx_handoff_data_io.tcl" "$t/rx_all/io.tcl"
if [ -n "$DECIDE_CHANNEL" ]; then
    hc=$(awk "BEGIN { printf \"%.1f\", $DECIDE_CHANNEL / 2 }")
    sed -i -e "s|\[expr {\$ym - 10.0 - \$h512}\] R0|[expr {\$ym - $hc - \$h512}] MX|" \
           -e "s|\[expr {\$ym + 10.0}\] MX|[expr {\$ym + $hc}] R0|" "$t/rx_all/macros.tcl"
    grep -c "ym [-+] $hc" "$t/rx_all/macros.tcl" | grep -qx 2 || { echo "rx_all: DECIDE_CHANNEL not applied" >&2; exit 1; }
fi
front=" /work/ram_1w2r_ihp.sv /work/clock_gate_ihp.sv"   # the memory wrappers hold a clock gate too
for f in lib/sumge_alone.sv lib/sum_alone.sv lib/abssub_alone.sv nco_table.sv dc_block.sv det_a.sv det_b.sv cordic_iter.sv \
         cordic_arb.sv nco.sv rx_latch.sv ltf_corr.sv rx_search.sv ltf_corr1.sv narrow_wr.sv \
         narrow_rd.sv rx_decide.sv rx_front.sv \
         rx_chan_slice.sv rx_channel_n.sv rx_sym_slice.sv rx_symbol_n.sv rx_track_n.sv rx_data_n.sv \
         rx_hand_slice.sv rx_handoff_n.sv; do
    grep -q "/repo/hw/rtl/$f" "$M/rx_handoff_data/config.mk" || front="$front /repo/hw/rtl/$f"
done
sed -e 's/rx_handoff_data/rx_all/g' -e "s|/work/rx_all.sv|$front /work/rx_all.sv|" \
    -e "s/^export GPL_RANDOM_SEED.*/export GPL_RANDOM_SEED = $SEED/" \
    -e "s/^export HOLD_SLACK_MARGIN.*/export HOLD_SLACK_MARGIN = ${HOLD_SLACK_MARGIN:-0.3}/" \
    "$M/rx_handoff_data/config.mk" > "$t/rx_all/config.mk"
echo 'cut_rows -halo_width_x 20.5' > "$t/rx_all/tapcell.tcl"
echo 'export TAPCELL_TCL = /work/rx_all/tapcell.tcl' >> "$t/rx_all/config.mk"
sed -i '/^export CAP_MARGIN/d' "$t/rx_all/config.mk"
echo "export CAP_MARGIN = ${CAP_MARGIN:-25}" >> "$t/rx_all/config.mk"
if [ -n "$SETUP_SLACK_MARGIN" ]; then
    sed -i '/^export SETUP_SLACK_MARGIN/d' "$t/rx_all/config.mk"
    echo "export SETUP_SLACK_MARGIN = $SETUP_SLACK_MARGIN" >> "$t/rx_all/config.mk"
fi
if [ -n "$HARD" ]; then
    cells=""; lefs=""; gds=""; typ=""; slow=""; fast=""
    for h in $HARD; do
        m=${h%%:*}; v=$R/asic-${h#*:}_$m/views
        [ -f "$v/$m.lef" ] || { echo "rx_all: no views of $m in $v" >&2; exit 1; }
        cp "$v/$m.lef" "$t/macros/"; cp "$v/6_final.gds" "$t/macros/$m.gds"
        cells="$cells $m"; lefs="$lefs /work/macros/$m.lef"; gds="$gds /work/macros/$m.gds"
        # The module's source replaced by its header alone: slang's blackbox of the whole body
        # carries the localparams of its generate loops onto the cell (viterbi's P1), which
        # yosys's hierarchy then refuses; a header has none.
        grep -q "/repo/hw/rtl/$m.sv" "$t/rx_all/config.mk" || { echo "rx_all: $m.sv not in the files" >&2; exit 1; }
        # Its parameters become a package's localparams: any parameter the stub declares is put
        # on the cell, which the Liberty view refuses (below).
        python3 -I - "$SRC/hw/rtl/$m.sv" "$m" > "$t/hard_$m.sv" <<'EOP' || { echo "rx_all: no stub of $m" >&2; exit 1; }
import re, sys
src, m = sys.argv[1], sys.argv[2]
text = re.sub(r"//[^\n]*", "", open(src).read())
h = re.search(r"^module\s+" + m + r"\b.*?\);", text, re.S | re.M).group(0)
pk = re.search(r"#\s*\((.*?)\)\s*\(", h, re.S)
lp = []
if pk:
    for d in pk.group(1).split(","):
        d = d.strip()
        assert re.fullmatch(r"parameter\s+int\s+\w+\s*=\s*\w+", d), d
        lp.append("    localparam " + d.split(None, 1)[1] + ";")
    h = h[:pk.start()] + "    import hard_" + m + "_pkg::*;\n(" + h[pk.end():]
print("`default_nettype none")
print("package hard_" + m + "_pkg;"); print("\n".join(lp)); print("endpackage")
print(h); print("endmodule"); print("`default_nettype wire")
EOP
        sed -i "s|/repo/hw/rtl/$m.sv|/work/hard_$m.sv|" "$t/rx_all/config.mk"
        # The Liberty view, read before the sources, is the module the cell binds to, and it
        # has no parameters: an instance that overrides one (rx_data_n's rx_track_n #(.NTX))
        # is refused. The macro was hardened at the module's defaults, so the instantiating
        # file is copied with the override taken out, and only for a whole at those values
        # (NTX = 1, rx_all.sv's default; a wider whole needs a block hardened at its NTX).
        for f in $(grep -l -E "^ *$m +#\(" "$SRC"/hw/rtl/*.sv); do
            b=$(basename "$f")
            # already copied for another block: its override goes from the copy
            if [ -f "$t/hard_in_$b" ]; then mv "$t/hard_in_$b" "$t/in.sv"
            elif grep -q "/repo/hw/rtl/$b" "$t/rx_all/config.mk"; then cp "$f" "$t/in.sv"
            else continue; fi
            grep -q -E "^export (VERILOG_TOP_PARAMS|SYNTH_PARAMS).*NTX" "$t/rx_all/config.mk" &&
                { echo "rx_all: $m hardened at NTX = 1, the whole sets NTX" >&2; exit 1; }
            perl -0pe "s/^( *$m) +#\((?:[^()]|\([^()]*\))*\)/\$1/mg" "$t/in.sv" > "$t/hard_in_$b"; rm "$t/in.sv"
            ! grep -q -E "^ *$m +#\(" "$t/hard_in_$b" || { echo "rx_all: $m's override in $b not removed" >&2; exit 1; }
            sed -i "s|/repo/hw/rtl/$b|/work/hard_in_$b|" "$t/rx_all/config.mk"
        done
        for c in typ slow fast; do
            f=$v/${m}_$c.lib; [ -f "$f" ] || f=$v/${m}_typ.lib  # typical alone unless per-corner views
            cp "$f" "$t/macros/${m}_$c.lib"; eval "$c=\"\$$c /work/macros/${m}_$c.lib\""
        done
    done
    sed -i -e "s|^export ADDITIONAL_LEFS = .*|&$lefs|" -e "s|^export ADDITIONAL_GDS = .*|&$gds|" \
        -e "s|^export ADDITIONAL_TYP_LIBS = .*|&$typ|" -e "s|^export ADDITIONAL_SLOW_LIBS = .*|&$slow|" \
        -e "s|^export ADDITIONAL_FAST_LIBS = .*|&$fast|" "$t/rx_all/config.mk"
    cp "$D/hard/top_pdn.tcl" "$t/rx_all/pdn.tcl"
    [ "${SHORT_TREE:-0}" = 0 ] || cp "$D/clock_tree/split_gates.tcl" "$t/rx_all/"
    cat "$D/hard/place.tcl" >> "$t/rx_all/macros.tcl"
    { echo "export SYNTH_BLACKBOXES =$cells"; echo "export HARD_CELLS =$cells"
      echo "export PDN_TCL = /work/rx_all/pdn.tcl"
      echo "export HARD_PLACE = ${HARD_PLACE:-row}"
      echo "export HARD_GAP = ${HARD_GAP:-80.0}"
      # The macros' clock: by default up to four share a buffer over 3.8 mm and a block's pin
      # gets the clock half a nanosecond late; the exponent keeps the grouping from hanging
      # (silicon_probe.md, 2026-12-22).
      [ -z "$CTS_ARGS" ] || echo "export CTS_ARGS = $CTS_ARGS"
      [ "${SHORT_TREE:-0}" = 0 ] || { echo "export PRE_CTS_TCL = /work/rx_all/split_gates.tcl"
          echo "export CTS_SPLIT_GATES = ${CTS_SPLIT_GATES:-64}"
          echo "export CTS_SPLIT_FOR = ${CTS_SPLIT_FOR-u_data.u_n.u_clk.u_g 16}"
          echo "export CTS_JOIN_SINGLE = ${CTS_JOIN_SINGLE-1000}"
          echo "export CTS_HOLD_EXTRA = ${CTS_HOLD_EXTRA-u_data.u_n.u_sym/clk 0.2}"; }
    } >> "$t/rx_all/config.mk"
fi
cat "$D/macros_placed.tcl" >> "$t/rx_all/macros.tcl"
sed 's/rx_handoff_data/rx_all/g' "$M/rx_handoff_data/constraint.sdc" > "$t/rx_all/constraint.sdc"
if [ -n "$OUT_CLOCK_LATENCY" ]; then
    cat >> "$t/rx_all/constraint.sdc" <<EOT
create_clock -name clk_out -period \$clk_period
set_clock_latency $OUT_CLOCK_LATENCY [get_clocks clk_out]
set_output_delay [expr \$clk_period * 0.2] -clock clk_out [all_outputs]
EOT
fi
if [ -n "$IN_CLOCK_LATENCY" ]; then
    cat >> "$t/rx_all/constraint.sdc" <<EOT
create_clock -name clk_in -period \$clk_period
set_clock_latency $IN_CLOCK_LATENCY [get_clocks clk_in]
set_input_delay [expr \$clk_period * 0.2] -clock clk_in \$non_clock_inputs
EOT
fi
[ -z "${CORE_CLOCK_LATENCY:-}" ] || echo "set_clock_latency $CORE_CLOCK_LATENCY [get_clocks clk]" >> "$t/rx_all/constraint.sdc"
PROBE_CORES=${PROBE_CORES:-8} "$R/tools/probe_run.sh" start "${TAG}_rx_all" "T${TAG}_rx_all" "$SRC"
date +%H:%M
