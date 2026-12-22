#!/bin/bash
# g3_whole.sh <rx_all's gated_sim.v> <its hardened blocks' gated_sim.v> ...
# The one-chain receiver's G3 gate (hw/tb/tb_rx_top.cpp on hw/vectors/rx_top.txt) on synthesised
# netlists: the probe's whole (rx_all has rx_top's ports) with its hardened blocks (synth.sh);
# then with every clock gate held open, which must fail. Needs Verilator.
# docs/gates/silicon_probe.md, 2026-12-22.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: g3_whole.sh <gated_sim.v> ..." >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd); hw=$(cd "$here/../../../../hw" && pwd); t=$(mktemp -d); trap 'rm -r "$t"' EXIT
# One copy of each module (the files repeat the cells), the behavioural models first.
python3 -I - "$t/gated.v" "$here/cells_sim.v" "$@" <<'P'
import re, sys
seen, out = set(), []
for f in sys.argv[2:]:
    for m in re.finditer(r"^module (\\\S+|\w+).*?^endmodule$", open(f).read(), re.S | re.M):
        if m[1] not in seen: seen.add(m[1]); out.append(m[0])
if "rx_all" not in seen: sys.exit("g3_whole.sh: no rx_all in the netlists")
open(sys.argv[1], "w").write("\n".join(out).replace("module rx_all(", "module rx_top(", 1) + "\n")
P
sed 's/^  assign GCLK = .*;$/  assign GCLK = CLK;/' "$t/gated.v" > "$t/open.v"
! cmp -s "$t/gated.v" "$t/open.v" || { echo "g3_whole.sh: no clock gate model" >&2; exit 1; }
p=()
for n in gated open; do
  verilator --cc --exe --build -j 4 -Wno-fatal -Wno-lint --top-module rx_top --Mdir "$t/$n" "$t/$n.v" "$hw/tb/tb_rx_top.cpp" -o sim > "$t/$n.log" 2>&1 &
  p+=($!)
done
for k in "${p[@]}"; do wait "$k" || { grep -hm5 "%Error" "$t"/*.log >&2; exit 1; }; done
"$t/open/sim" "$hw/vectors/rx_top.txt" +verilator+rand+reset+2 > "$t/open.out" 2>&1 & o=$!
"$t/gated/sim" "$hw/vectors/rx_top.txt" +verilator+rand+reset+2
if wait $o; then echo "g3_whole.sh: passes with the clock gates held open" >&2; exit 1; fi
echo "with the clock gates held open: refused, as it must be"
