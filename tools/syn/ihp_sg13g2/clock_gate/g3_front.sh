#!/bin/bash
# g3_front.sh <gated_sim.v>   the front's G3 gate (hw/tb/tb_front.cpp on hw/vectors/front.txt) on a
# synthesised netlist of rx_front (synth.sh), at 8, 11 and 16 clocks a sample; then on the same
# netlist with its clock gates held open, which must fail: a pass there would mean the gate does
# not look at them. Needs Verilator. docs/gates/rx_front.md, 2026-12-22.
set -euo pipefail
[ $# -eq 1 ] && [ -s "$1" ] || { echo "usage: g3_front.sh <gated_sim.v>" >&2; exit 1; }
hw=$(cd "$(dirname "$0")/../../../../hw" && pwd); t=$(mktemp -d); trap 'rm -r "$t"' EXIT
cp "$1" "$t/gated.v"
sed 's/^  assign GCLK = .*;$/  assign GCLK = CLK;/' "$t/gated.v" > "$t/open.v"
! cmp -s "$t/gated.v" "$t/open.v" || { echo "g3_front.sh: no clock gate model in $1" >&2; exit 1; }
for n in gated open; do
  verilator --cc --exe --build -j 4 -Wno-fatal -Wno-lint --top-module rx_front --Mdir "$t/$n" "$t/$n.v" "$hw/tb/tb_front.cpp" -o sim > "$t/$n.log" 2>&1 &
  p+=($!)
done
for k in "${p[@]}"; do wait "$k" || { tail -5 "$t"/*.log >&2; exit 1; }; done
for r in 8 11 16; do "$t/gated/sim" "$hw/vectors/front.txt" $r 4 12 +verilator+rand+reset+2; done
if "$t/open/sim" "$hw/vectors/front.txt" 8 4 12 +verilator+rand+reset+2 > "$t/open.out" 2>&1; then
  echo "g3_front.sh: passes with the clock gates held open" >&2; exit 1
fi
echo "with the clock gates held open: refused, as it must be"
