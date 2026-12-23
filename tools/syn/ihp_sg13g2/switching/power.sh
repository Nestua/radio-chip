#!/bin/bash
# power.sh <results directory> <top> <stimulus script> <mode>...
# On the build server: the power of a routed block (typical corner, extracted wires) from the
# switching of its own netlist with its own delays, one table a mode of the stimulus script
# (<script> <mode> <file>, format in esim.cpp). <results directory> holds 6_final.{odb,sdc,spef};
# MACROS=<directory> has the Liberty views of the block's SRAMs. HARD="<module>=<results directory> ..."
# names hardened blocks inside it, with their views <module>_typ.lib in HARD_LIBS=<directory>: they run
# in the same simulation from their own netlists and delays (join.py), and their power is reported
# after the rest's, each from its own database (its inputs' clock ideal, its outputs' load as in its own constraint). Needs docker with openroad/orfs,
# g++ and python3. Prints the flow's default activity first, as a control. Work files stay in
# ./power-<top>. At least one mode must expect an output. docs/gates/viterbi.md and rx_front.md, 2026-12-22.
set -euo pipefail
[ $# -ge 4 ] || { echo "usage: power.sh <results directory> <top> <stimulus script> <mode>..." >&2; exit 1; }
r=$(cd "$1" && pwd); top=$2; stim=$(cd "$(dirname "$3")" && pwd)/$(basename "$3"); here=$(cd "$(dirname "$0")" && pwd); shift 3
m=; [ -z "${MACROS:-}" ] || m=$(cd "$MACROS" && pwd)
for e in odb sdc spef; do [ -s "$r/6_final.$e" ] || { echo "no 6_final.$e in $r" >&2; exit 1; }; done
hard=(); [ -z "${HARD:-}" ] || read -r -a hard <<< "$HARD"
hl=; if [ ${#hard[@]} -gt 0 ]; then hl=$(cd "${HARD_LIBS:?}" && pwd); fi
vol=(); names=(); for b in ${hard[@]+"${hard[@]}"}; do n=${b%%=*}; d=$(cd "${b#*=}" && pwd)
  for e in odb sdc spef; do [ -s "$d/6_final.$e" ] || { echo "no 6_final.$e in $d" >&2; exit 1; }; done
  [ -s "$hl/${n}_typ.lib" ] || { echo "no ${n}_typ.lib in $hl" >&2; exit 1; }
  vol+=(-v "$d:/b/$n:ro"); names+=("$n"); done
mkdir "power-$top" || exit 1; w=$PWD/power-$top; cd "$w"
libs=()
if [ -n "$m" ]; then for f in "$m"/*_typ_1p20V_25C.lib; do [ -s "$f" ] || { echo "no Liberty views in $m" >&2; exit 1; }; libs+=("/m/$(basename "$f")"); done; fi
m=${m:-$w}
lib=/OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib
hl=${hl:-$w}
load() {   # <database directory in the container> <Liberty files...>
  local d=$1 f; shift; for f in "$@"; do echo "read_liberty $f"; done
  printf 'read_db %s/6_final.odb\nread_sdc %s/6_final.sdc\nread_spef %s/6_final.spef\n' "$d" "$d" "$d"; }
or() { docker run --rm -v "$w":/t -v "$r":/r:ro -v "$m":/m:ro -v "$hl":/h:ro ${vol[@]+"${vol[@]}"} openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; set -e; $1"; }
# The clock gate's Liberty entry has no function Yosys reads; esim.cpp has its behaviour.
echo 'module sg13g2_lgcp_1(input CLK, input GATE, output GCLK); endmodule' > clock_gate.v
tlibs=("$lib" ${libs[@]+"${libs[@]}"}); for n in ${names[@]+"${names[@]}"}; do tlibs+=("/h/${n}_typ.lib"); done
dump() {   # <module> <prefix of its files> <database directory> <Liberty files...>
  local n=$1 q=$2 f; shift 2
  { load "$@"; printf 'write_verilog /t/%sfinal.v\nwrite_sdf /t/%sdelays.sdf\nexit\n' "$q" "$q"; } > "${q}dump.tcl"
  { echo "read_liberty -ignore_miss_func $lib"; for f in "${@:3}"; do echo "read_liberty -lib $f"; done
    echo 'read_verilog /t/clock_gate.v'
    printf 'read_verilog /t/%sfinal.v\nhierarchy -check -top %s\nwrite_verilog -noattr /t/%scells.v\n' "$q" "$n" "$q"; } > "${q}cells.ys"
  or "openroad -no_init -exit /t/${q}dump.tcl && yosys -q -s /t/${q}cells.ys" > "${q}dump.log" 2>&1 || { tail -5 "${q}dump.log" >&2; exit 1; }; }
p=(); dump "$top" "" /r "${tlibs[@]}" & p+=($!)
for n in ${names[@]+"${names[@]}"}; do dump "$n" "$n." "/b/$n" "$lib" ${libs[@]+"${libs[@]}"} & p+=($!); done
for k in "${p[@]}"; do wait "$k" || exit 1; done
if [ ${#names[@]} = 0 ]; then python3 -I "$here/gates.py" cells.v delays.sdf "$top" gates.txt
else
  python3 -I "$here/gates.py" cells.v delays.sdf "$top" whole.txt "$(IFS=,; echo "${names[*]}")"; j=()
  for n in "${names[@]}"; do python3 -I "$here/gates.py" "$n.cells.v" "$n.delays.sdf" "$n" "$n.txt"; j+=("$n=$n.txt"); done
  python3 -I "$here/join.py" whole.txt gates.txt "${j[@]}"
fi
g++ -O2 -std=c++17 -o esim "$here/esim.cpp"
p=()
for k in "$@"; do ( python3 -I "$stim" "$k" "$k.stim" && ./esim gates.txt "$k.stim" "$k.saif" > "$k.log" 2>&1 ) & p+=($!); done
bad=0; for k in "${p[@]}"; do wait "$k" || bad=1; done
for k in "$@"; do sed "s/^/$k: /" "$k.log"; done
# A netlist that never answers passes the modes that expect nothing.
grep -hE "checked \([1-9][0-9]* ones\)" "${@/%/.log}" > /dev/null || { echo "power.sh: no mode expects an output" >&2; exit 1; }
[ $bad = 0 ] || { echo "power.sh: a simulation failed or gave wrong outputs" >&2; exit 1; }
power() {   # <what> <prefix of its files> <suffix of its activity files> <database directory> <Liberty files...>
  local what=$1 q=$2 x=$3 k; shift 3
  { load "$@"; echo "puts \"== $what the flow's default activity\""; echo report_power
    for k in "${modes[@]}"; do echo "read_saif -scope dut /t/$k.saif$x"; echo "puts \"== $what$k\""; echo report_activity_annotation; echo report_power; done
    echo exit; } > "${q}power.tcl"
  or "openroad -no_init -exit /t/${q}power.tcl" > "${q}power.log" 2>&1 || { tail -5 "${q}power.log" >&2; exit 1; }; }
modes=("$@"); logs=(power.log); p=(); power "" "" "" /r "${tlibs[@]}" & p+=($!)
for n in ${names[@]+"${names[@]}"}; do logs+=("$n.power.log"); power "$n: " "$n." ".$n" "/b/$n" "$lib" ${libs[@]+"${libs[@]}"} & p+=($!); done
for k in "${p[@]}"; do wait "$k" || exit 1; done
grep -E "^==|^saif|^unannotated|^Group|^Sequential|^Combinational|^Clock|^Macro|^Total" -h "${logs[@]}"
# The SRAMs again, by their accesses: OpenSTA's Macro line above is several times too low for them.
if [ "$m" != "$w" ]; then for k in "$@"; do for n in "" ${names[@]+"${names[@]}"}; do
  grep -q "RM_IHPSG13_2P" "${n:+$n.}cells.v" || continue
  echo "== ${n:+$n: }$k: $(python3 -I "$here/sram_power.py" "${n:+$n.}cells.v" "$k.saif${n:+.$n}" "$m"/*_typ_1p20V_25C.lib | tail -1)"; done; done; fi
# A netlist whose names do not match gets its activity from assumptions, not from the simulation.
# The design's own ports are the pins it may leave.
for f in "${logs[@]}"; do g=${f%power.log}txt; [ "$f" != power.log ] || g=gates.txt
  awk -v want=$# -v ports="$(grep -c '^P ' "$g")" '/^saif/ {++n} /^unannotated/ && $2 > ports {bad = 1} END {exit bad || n != want}' "$f" ||
  { echo "power.sh: pins without a recorded activity in $f" >&2; exit 1; }; done
