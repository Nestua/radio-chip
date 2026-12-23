#!/bin/bash
# ir_drop.sh <run> [platform]   on the build server: the worst static drop on VDD of a kept run
# (asic-<run>-keep) with the tech LEF's resistances. With `platform`, ORFS's own values, which is
# the figure in the flow's 6_report.log. The platform's setRC.tcl gives Metal1 ten times the
# LEF's sheet resistance and the vias a tenth, so that figure is not the grid's.
# SAIF=<file> takes the activity from a recorded simulation (switching/power.sh leaves <mode>.saif):
# the default activity puts milliwatts into single adders that hardly move (2026-12-23).
# The supply pins are the top two metals' whole stripes, ideal along their length: the figure is the
# drop below them, without the way from the pads. VDD only, static.
# 6 to 15 minutes, 2 cores. docs/gates/silicon_probe.md, 2026-12-22.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: ir_drop.sh <run> [platform]" >&2; exit 1; }
R=${ROOT:-/data/radio-chip}; k=$R/asic-$1-keep; m=$R/asic-$1/macros
odb=$(find "$k" -name 6_final.odb | head -1)
[ -n "$odb" ] || { echo "no final database in $k" >&2; exit 1; }
[ -d "$m" ] || { echo "no macro libraries in $m" >&2; exit 1; }
[ -s "$(dirname "$odb")/6_final.spef" ] || { echo "no spef beside $odb" >&2; exit 1; }
t=$(mktemp -d /tmp/ir_XXXXXX); trap 'rm -r "$t"' EXIT
saif=${SAIF:-}
if [ -n "$saif" ]; then [ -s "$saif" ] || { echo "no activity file $saif" >&2; exit 1; }; cp "$saif" "$t/a.saif"; fi
cat > "$t/ir.tcl" <<'T'
read_liberty /P/lib/sg13g2_stdcell_typ_1p20V_25C.lib
foreach l [glob -nocomplain /M/*typ*.lib] { read_liberty $l }
read_db /O/6_final.odb
read_sdc /O/6_final.sdc
read_spef /O/6_final.spef
set tech [ord::get_db_tech]
if {$::env(LEF)} {
    # sg13g2_tech.lef: ohm per square for metals, ohm per cut for vias
    foreach {l r} {Metal1 0.135 Metal2 0.103 Metal3 0.103 Metal4 0.103 Metal5 0.103
                   TopMetal1 0.021 TopMetal2 0.0145
                   Via1 20 Via2 20 Via3 20 Via4 20 TopVia1 4.0 TopVia2 2.2} {
        [$tech findLayer $l] setResistance $r
    }
}
foreach l {Metal1 Via1 TopVia1} { puts "used $l [[$tech findLayer $l] getResistance]" }
if {[file exists /t/a.saif]} { read_saif -scope dut /t/a.saif; puts "used recorded activity"; report_activity_annotation }
set_pdnsim_net_voltage -net VDD -voltage 1.2
analyze_power_grid -net VDD
exit
T
lef=1; [ "${2:-}" = platform ] && lef=0
docker run --rm --cpus 2 -e LEF=$lef -v "$(dirname "$odb")":/O:ro -v "$m":/M:ro -v "$t":/t:ro \
    openroad/orfs:latest bash -c 'ln -s /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2 /P
    /OpenROAD-flow-scripts/tools/install/OpenROAD/bin/openroad -exit /t/ir.tcl' 2>&1 |
    grep -E '^used|^saif|^unannotated|Total power|IR drop|Percentage|ERROR|rror:' | tee "$t/out"
if [ -n "$saif" ]; then
    # a file of another run leaves its pins on the default activity
    awk '/^saif/ {a = $2} /^unannotated/ {u = $2; seen = 1} END {exit !(seen && a > 0 && u <= a / 100)}' "$t/out" ||
        { echo "the activity file does not cover this run's pins: the figures are not its" >&2; exit 1; }
fi
