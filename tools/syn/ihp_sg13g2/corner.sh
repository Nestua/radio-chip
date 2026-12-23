#!/bin/bash
# corner.sh <run> <typ|slow|fast> [top]   on the build server: re-time the kept final database of
# a run (asic-<run>_<top>-keep, top rx_all unless given) with one corner's Liberty, the standard cells' and
# the macros' (taken from asic-HL1, as rx_all.sh does), and the run's own SPEF, which the
# flow extracted with its single RC set: only the cells change corner, not the wires. Prints
# the worst paths between flip-flops (twelve), from an input, to an output, the worst hold
# path, the worst hold path between flip-flops (an input's delay is the constraint's and does not
# slow down with the clock tree), then "@@ tns .. wns .. hold_wns ..". Minutes, two cores. As run for
# docs/gates/silicon_probe.md, 2026-12-14. typ reproduces the flow's final report (ec1).
[ $# -eq 2 ] || [ $# -eq 3 ] || { echo "usage: corner.sh <run> <typ|slow|fast> [top]" >&2; exit 1; }
r=$1; c=$2; k=/data/radio-chip/asic-${r}_${3:-rx_all}-keep; m=/data/radio-chip/asic-HL1/macros
[ -f "$k/results/6_final.odb" ] || { echo "no keep copy with a final database: $k" >&2; exit 1; }
# The macros have no -40 C Liberty for the fast corner; -55 C is the nearest they ship.
case $c in typ) s=typ_1p20V_25C;; slow) s=slow_1p08V_125C;; fast) s=fast_1p32V_m40C; ms=fast_1p32V_m55C;;
  *) echo "corner must be typ, slow or fast" >&2; exit 1;; esac
ms=${ms:-$s}; t=$(mktemp --suffix=.tcl "/tmp/corner_${r}_$c.XXXXXX"); trap 'rm -f "$t"' EXIT
{ echo "read_liberty /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_$s.lib"
for f in "$m"/*_"$ms".lib; do echo "read_liberty /m/$(basename "$f")"; done
cat <<'EOT'
read_db /work/results/6_final.odb
read_sdc /work/results/6_final.sdc
source /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/setRC.tcl
read_spef /work/results/6_final.spef
set ins [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
puts "@@ reg2reg"; report_checks -path_delay max -from [all_registers -clock_pins] -to [all_registers -data_pins] -format full -digits 2 -group_path_count 12 -unique_paths_to_endpoint
puts "@@ in2reg";  report_checks -path_delay max -from $ins -to [all_registers -data_pins] -format full -digits 2
puts "@@ reg2out"; report_checks -path_delay max -from [all_registers -clock_pins] -to [all_outputs] -format full -digits 2
puts "@@ hold";    report_checks -path_delay min -format full -digits 2
puts "@@ hold reg2reg"; report_checks -path_delay min -from [all_registers -clock_pins] -to [all_registers -data_pins] -format full -digits 2
puts "@@ tns [sta::format_time [sta::total_negative_slack_cmd max] 2] wns [sta::format_time [sta::worst_slack_cmd max] 2] hold_wns [sta::format_time [sta::worst_slack_cmd min] 2]"
exit
EOT
} > "$t"
docker run --rm --cpus 2 -v "$k":/work:ro -v "$m":/m:ro -v "$t":/t.tcl:ro openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /t.tcl" 2>&1
