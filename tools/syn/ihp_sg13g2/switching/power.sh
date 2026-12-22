#!/bin/bash
# power.sh <run directory> <top> <stim script> <valid port> <bit port> <most missing>
# On the build server: the power of a routed block (typical corner, extracted wires) from the
# switching of its own netlist with its own delays, in the modes burst, third and idle.
# <run directory> holds 6_final.{odb,sdc,spef}; <most missing>: sent bits that may still be inside
# the block at the end. Needs docker with openroad/orfs, g++ and python3. Prints the flow's default
# activity first, as a control. Work files stay in ./power-<top>. docs/gates/viterbi.md, 2026-12-22.
set -euo pipefail
[ $# -eq 6 ] || { echo "usage: power.sh <run directory> <top> <stim script> <valid port> <bit port> <most missing>" >&2; exit 1; }
r=$(cd "$1" && pwd); top=$2; stim=$(cd "$(dirname "$3")" && pwd)/$(basename "$3"); here=$(cd "$(dirname "$0")" && pwd)
for e in odb sdc spef; do [ -s "$r/6_final.$e" ] || { echo "no 6_final.$e in $r" >&2; exit 1; }; done
mkdir "power-$top" || exit 1; w=$PWD/power-$top; cd "$w"
lib=/OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib
load="read_liberty $lib
read_db /r/6_final.odb
read_sdc /r/6_final.sdc
read_spef /r/6_final.spef"
or() { docker run --rm -v "$w":/t -v "$r":/r:ro openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; set -e; $1"; }
printf '%s\nwrite_verilog /t/final.v\nwrite_sdf /t/delays.sdf\nexit\n' "$load" > dump.tcl
printf 'read_liberty -ignore_miss_func %s\nread_verilog /t/final.v\nhierarchy -check -top %s\nwrite_verilog -noattr /t/cells.v\n' "$lib" "$top" > cells.ys
or "openroad -no_init -exit /t/dump.tcl && yosys -q -s /t/cells.ys" > dump.log 2>&1 || { tail -5 dump.log >&2; exit 1; }
python3 -I "$here/gates.py" cells.v delays.sdf "$top" gates.txt
g++ -O2 -std=c++17 -o esim "$here/esim.cpp"
warm() { case $1 in burst) echo 320;; third) echo 920;; idle) echo 340;; esac; }
p=()
for m in burst third idle; do
  ( python3 -I "$stim" $m $m.stim $m.sent; ./esim gates.txt $m.stim $m.saif "$(warm $m)" $m.sent "$4" "$5" "$6" > $m.log ) & p+=($!)
done
bad=0; for k in "${p[@]}"; do wait "$k" || bad=1; done
for m in burst third idle; do sed "s/^/$m: /" $m.log; done
[ $bad = 0 ] || { echo "power.sh: a simulation failed or decoded wrong bits" >&2; exit 1; }
{ echo "$load"; echo 'puts "== the flow'"'"'s default activity"'; echo report_power
  for m in burst third idle; do echo "read_saif -scope dut /t/$m.saif"; echo "puts \"== $m\""; echo report_activity_annotation; echo report_power; done
  echo exit; } > power.tcl
or "openroad -no_init -exit /t/power.tcl" > power.log 2>&1 || { tail -5 power.log >&2; exit 1; }
grep -E "^==|^saif|^unannotated|^Group|^Sequential|^Combinational|^Clock|^Total" power.log
# A netlist whose names do not match gets its activity from assumptions, not from the simulation.
awk '/^saif/ {s = $2; ++n} /^unannotated/ && $2 > s / 1000 {bad = 1} END {exit bad || n != 3}' power.log ||
  { echo "power.sh: pins without a recorded activity" >&2; exit 1; }
