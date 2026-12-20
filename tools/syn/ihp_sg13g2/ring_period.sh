#!/bin/bash
# ring_period.sh <run> <typ|slow|fast>   on the build server: the flow's estimate of each ring
# oscillator's period in a kept run of ring_flow.sh (asic-<run>-keep), at one corner's Liberty
# with the run's own SPEF (only the cells change corner, as corner.sh). In one period every
# stage switches once each way: the period is the chain's delay from the enable NAND's output
# back to its B input, rising and falling (a propagated clock with the loop opened at the
# NAND: cells and wires), plus the NAND's B -> Y both ways. The tap net's cells are listed. cells_only_ns is the sum of the cells'
# own delays without the wires, a cross-check. Then the divider's first stage is timed at the
# ring's period (setup, hold, pulse width), and the meter's synchroniser flip-flops' places are
# printed ("@@ sync"). Prints per ring "@@ ring <name> stages <n> masters
# {..} ... period_ns <p> mhz <f> stage_ps <t> cells_only_ns <c>". ADR 0014 decision 6; minutes.
[ $# -eq 2 ] || { echo "usage: ring_period.sh <run> <typ|slow|fast>" >&2; exit 1; }
r=$1; c=$2; k=/data/radio-chip/asic-${r}-keep/results
[ -f "$k/6_final.odb" ] || { echo "no keep copy with a final database: $k" >&2; exit 1; }
case $c in typ) s=typ_1p20V_25C;; slow) s=slow_1p08V_125C;; fast) s=fast_1p32V_m40C;;
  *) echo "corner must be typ, slow or fast" >&2; exit 1;; esac
t=$(mktemp --suffix=.tcl "/tmp/ring_${r}_$c.XXXXXX"); trap 'rm -f "$t"' EXIT
{ echo "read_liberty /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_$s.lib"
cat <<'EOT'
read_db /work/6_final.odb
read_sdc /work/6_final.sdc
source /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/setRC.tcl
read_spef /work/6_final.spef
# Each cell's input -> output delay both ways (OpenSTA's report_dcalc: one "Delay =" a
# transition); n is the arcs found, checked by the caller.
proc arcs {inst from to} {
    sta::redirect_string_begin
    report_dcalc -from [get_pins $inst/$from] -to [get_pins $inst/$to] -digits 5
    set txt [sta::redirect_string_end]
    set sum 0.0; set k 0
    foreach line [split $txt "\n"] {
        if {[regexp {^Delay = ([0-9.eE+-]+)} $line -> d]} { set sum [expr {$sum + $d}]; incr k }
    }
    return [list $sum $k]
}
# The clock's latency to the divider's first flip-flop (the loop opened at the NAND's B -> Y
# and a clock defined at its output). Returns {rise->rise fall->fall}.
proc chain_latency {clk} {
    sta::redirect_string_begin
    report_clock_latency -clock $clk -digits 5
    set txt [sta::redirect_string_end]
    set out {}
    foreach line [split $txt "\n"] {
        if {[regexp {^\s*([0-9.]+)\s+([0-9.]+)\s+latency$} $line -> mn mx]} { lappend out $mx }
    }
    return $out
}
set rings {}
foreach nand [get_cells -hierarchical *u_en*] {
    set n [get_full_name $nand]
    set ring [string range $n 0 [expr {[string first u_en $n] - 1}]]
    lassign [arcs $n B Y] pn k
    if {$k != 2} { puts "@@ error $n B->Y arcs $k" }
    set pc $pn
    set masters [list [get_property $nand ref_name]]
    set stages 1
    foreach inv [get_cells -hierarchical "${ring}g_inv*"] {
        lassign [arcs [get_full_name $inv] A Y] d kk
        if {$kk != 2} { puts "@@ error [get_full_name $inv] arcs $kk" }
        set pc [expr {$pc + $d}]; incr stages
        lappend masters [get_property $inv ref_name]
    }
    set_disable_timing $nand -from B -to Y
    create_clock -name c_$ring -period 10 [get_pins $n/Y]
    lappend rings [list $ring $n $stages $pn $pc [lsort -unique $masters]]
}
set_propagated_clock [all_clocks]
foreach r $rings {
    lassign $r ring n stages pn pc m
    # The latency to the divider's flip-flop forces the clock's propagation; the loop itself
    # closes at the NAND's B, so the chain is the clock's arrival there (the falling edge is
    # the clock's, at half its 10 ns period). Anything between the tap and the flip-flop (the
    # flow may buffer it) is outside the loop and shows as to_flop - chain.
    set lat [chain_latency c_$ring]
    if {[llength $lat] != 2} { puts "@@ error $ring latency {$lat}"; continue }
    set cr [get_property [get_pins $n/B] arrival_max_rise]
    set cf [expr {[get_property [get_pins $n/B] arrival_max_fall] - 5.0}]
    set p [expr {$cr + $cf + $pn}]
    puts [format "@@ ring %s stages %d masters {%s} chain_rise %.4f chain_fall %.4f nand %.4f period_ns %.4f mhz %.1f stage_ps %.2f cells_only_ns %.4f to_flop_rise %.4f" \
        $ring $stages $m $cr $cf $pn $p [expr {1000.0 / $p}] \
        [expr {1000.0 * $p / (2.0 * $stages)}] $pc [lindex $lat 0]]
    # Every cell on the tap's net: the loop's last inverter and NAND, and whatever else the
    # flow hung on it.
    set tap [[[ord::get_db_block] findITerm "$n/B"] getNet]
    set sinks {}
    foreach it [$tap getITerms] { lappend sinks "[[$it getInst] getName]:[[[$it getInst] getMaster] getName]/[[$it getMTerm] getName]" }
    puts "@@ tap $ring [$tap getName] {[lsort $sinks]}"
    # The divider's first stage at the ring's own period: its toggle loop and pulse widths.
    create_clock -name c_$ring -period $p [get_pins $n/Y]
}
set_propagated_clock [all_clocks]
# The meter's synchroniser: where its two flip-flops were placed (ADR 0014 decision 3).
set blk [ord::get_db_block]
set dbu [$blk getDefUnits]
set sync {}
foreach inst [$blk getInsts] {
    if {[regexp {^(u_meter|m)\.s([12])\$} [$inst getName] -> _ k]} {
        lassign [$inst getLocation] x y
        dict set sync $k [list [$inst getName] [expr {double($x) / $dbu}] [expr {double($y) / $dbu}]]
    }
}
if {[dict size $sync] == 2} {
    lassign [dict get $sync 1] n1 x1 y1; lassign [dict get $sync 2] n2 x2 y2
    puts [format "@@ sync %s (%.2f, %.2f) %s (%.2f, %.2f) manhattan_um %.2f" $n1 $x1 $y1 $n2 $x2 $y2 \
        [expr {abs($x1 - $x2) + abs($y1 - $y2)}]]
} else { puts "@@ error sync flops found: [dict size $sync]" }
puts "@@ divider at the rings' periods"
report_checks -path_delay max -group_path_count 2 -format end -digits 3
report_checks -path_delay min -group_path_count 2 -format end -digits 3
report_check_types -min_pulse_width -digits 3
exit
EOT
} > "$t"
docker run --rm --cpus 2 -v "$k":/work:ro -v "$t":/t.tcl:ro openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /t.tcl" 2>&1
