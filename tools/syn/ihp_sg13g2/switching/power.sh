#!/bin/bash
# power.sh <results directory> <top> <stimulus script> <mode>...
# On the build server: the power of a routed block (typical corner, extracted wires) from the
# switching of its own netlist with its own delays, one table a mode of the stimulus script
# (<script> <mode> <file>, format in esim.cpp). <results directory> holds 6_final.{odb,sdc,spef};
# MACROS=<directory> has the Liberty views of the block's SRAMs. Needs docker with openroad/orfs,
# g++ and python3. Prints the flow's default activity first, as a control. Work files stay in
# ./power-<top>. At least one mode must expect an output. docs/gates/viterbi.md and rx_front.md, 2026-12-22.
set -euo pipefail
[ $# -ge 4 ] || { echo "usage: power.sh <results directory> <top> <stimulus script> <mode>..." >&2; exit 1; }
r=$(cd "$1" && pwd); top=$2; stim=$(cd "$(dirname "$3")" && pwd)/$(basename "$3"); here=$(cd "$(dirname "$0")" && pwd); shift 3
m=; [ -z "${MACROS:-}" ] || m=$(cd "$MACROS" && pwd)
for e in odb sdc spef; do [ -s "$r/6_final.$e" ] || { echo "no 6_final.$e in $r" >&2; exit 1; }; done
mkdir "power-$top" || exit 1; w=$PWD/power-$top; cd "$w"
libs=()
if [ -n "$m" ]; then for f in "$m"/*_typ_1p20V_25C.lib; do [ -s "$f" ] || { echo "no Liberty views in $m" >&2; exit 1; }; libs+=("/m/$(basename "$f")"); done; fi
m=${m:-$w}
lib=/OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib
load=$(for f in $lib ${libs[@]+"${libs[@]}"}; do echo "read_liberty $f"; done
  printf 'read_db /r/6_final.odb\nread_sdc /r/6_final.sdc\nread_spef /r/6_final.spef')
or() { docker run --rm -v "$w":/t -v "$r":/r:ro -v "$m":/m:ro openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; set -e; $1"; }
printf '%s\nwrite_verilog /t/final.v\nwrite_sdf /t/delays.sdf\nexit\n' "$load" > dump.tcl
# The clock gate's Liberty entry has no function Yosys reads; esim.cpp has its behaviour.
echo 'module sg13g2_lgcp_1(input CLK, input GATE, output GCLK); endmodule' > clock_gate.v
{ echo "read_liberty -ignore_miss_func $lib"; for f in ${libs[@]+"${libs[@]}"}; do echo "read_liberty -lib $f"; done
  echo 'read_verilog /t/clock_gate.v'
  printf 'read_verilog /t/final.v\nhierarchy -check -top %s\nwrite_verilog -noattr /t/cells.v\n' "$top"; } > cells.ys
or "openroad -no_init -exit /t/dump.tcl && yosys -q -s /t/cells.ys" > dump.log 2>&1 || { tail -5 dump.log >&2; exit 1; }
python3 -I "$here/gates.py" cells.v delays.sdf "$top" gates.txt
g++ -O2 -std=c++17 -o esim "$here/esim.cpp"
p=()
for k in "$@"; do ( python3 -I "$stim" "$k" "$k.stim" && ./esim gates.txt "$k.stim" "$k.saif" > "$k.log" 2>&1 ) & p+=($!); done
bad=0; for k in "${p[@]}"; do wait "$k" || bad=1; done
for k in "$@"; do sed "s/^/$k: /" "$k.log"; done
# A netlist that never answers passes the modes that expect nothing.
grep -hE "checked \([1-9][0-9]* ones\)" "${@/%/.log}" > /dev/null || { echo "power.sh: no mode expects an output" >&2; exit 1; }
[ $bad = 0 ] || { echo "power.sh: a simulation failed or gave wrong outputs" >&2; exit 1; }
{ echo "$load"; echo 'puts "== the flow'"'"'s default activity"'; echo report_power
  for k in "$@"; do echo "read_saif -scope dut /t/$k.saif"; echo "puts \"== $k\""; echo report_activity_annotation; echo report_power; done
  echo exit; } > power.tcl
or "openroad -no_init -exit /t/power.tcl" > power.log 2>&1 || { tail -5 power.log >&2; exit 1; }
grep -E "^==|^saif|^unannotated|^Group|^Sequential|^Combinational|^Clock|^Macro|^Total" power.log
# A netlist whose names do not match gets its activity from assumptions, not from the simulation.
awk -v want=$# '/^saif/ {s = $2; ++n} /^unannotated/ && $2 > s / 1000 {bad = 1} END {exit bad || n != want}' power.log ||
  { echo "power.sh: pins without a recorded activity" >&2; exit 1; }
