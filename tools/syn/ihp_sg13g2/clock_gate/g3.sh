#!/bin/bash
# g3.sh <test> <gated_sim.v> [<gated_sim.v> ...]
# A block's own G3 gate (the testbench and vectors of hw/) on synthesised netlists with clock gates
# (synth.sh), without delays. <test>:
#   front     rx_front, at 8, 11 and 16 clocks a sample
#   viterbi   viterbi
#   rx_track  rx_track_n for one transmitter, between the CORDIC and the divider of the RTL
#   rx_top    the probe's rx_all (it has rx_top's ports) and its hardened blocks, one netlist each
# Then once more for every netlist with that netlist's clock gates held open: the testbench must
# count mismatches, or an assertion of the RTL around the netlist stop it, or it does not depend on them. It shows that some gate of the netlist is seen,
# not that each is. Needs Verilator. docs/gates/silicon_probe.md, 2026-12-22.
set -euo pipefail
[ $# -ge 2 ] || { echo "usage: g3.sh front|viterbi|rx_track|rx_top <gated_sim.v> ..." >&2; exit 1; }
test=$1; shift; here=$(cd "$(dirname "$0")" && pwd); hw=$(cd "$here/../../../../hw" && pwd)
t=$(mktemp -d); trap 'rm -r "$t"' EXIT
case $test in
  front)    top=rx_front; tb=tb_front.cpp; runs=("8 4 12" "11 4 12" "16 4 12") ;;
  viterbi)  top=viterbi; tb=tb_viterbi.cpp; runs=("") ;;
  rx_track) top=track_chain; tb=tb_rx_track.cpp; runs=("") ;;
  rx_top)   top=rx_top; tb=tb_rx_top.cpp; runs=("") ;;
  *) echo "g3.sh: no test $test" >&2; exit 1 ;;
esac
# One file: the behavioural models, then each module once. Yosys repeats the standard cells in
# every netlist; any other repeat must be the same text, or one of the two would go untested.
python3 -I - "$t/gated.v" "$here/cells_sim.v" "$@" <<'P'
import re, sys
def modules(f):
    return [(m[1], m[0]) for m in re.finditer(r"^module (\\\S+|\w+).*?^endmodule$", open(f).read(), re.S | re.M)]
def text(body): return re.sub(r"dump_module\$\d+", "", body)
models = dict(modules(sys.argv[2])); gate = models.pop("sg13g2_lgcp_1")
seen, out = {}, list(models.values())
for k, f in enumerate(sys.argv[3:]):
    n = 0
    for name, body in modules(f):
        if name in models or name == "sg13g2_lgcp_1": continue
        if name in seen:
            if text(body) != seen[name]: sys.exit(f"g3.sh: {f} has another {name} than a netlist before it")
            continue
        seen[name] = text(body); body, c = re.subn(r"^  sg13g2_lgcp_1 ", f"  lgcp_{k} ", body, flags=re.M)
        n += c; out.append(body)
    if not n: sys.exit(f"g3.sh: no clock gate in {f}")
    print(f"{f}: {n} clock gates")
    g = gate.replace("module sg13g2_lgcp_1", f"module lgcp_{k}")
    h = g.replace("assign GCLK = CLK & q;", f'reg open; initial open = $test$plusargs("open_{k}_");\n  assign GCLK = CLK & (q | open);')
    if h == g: sys.exit("g3.sh: the clock gate's model has changed")
    out.append(h)
open(sys.argv[1], "w").write("\n".join(out).replace("module rx_all(", "module rx_top(", 1) + "\n")
P
src=("$t/gated.v")
if [ "$test" = rx_track ]; then
  # The netlist has no parameters, and slang lays the four pilots out with the first on top.
  sed -E -e 's/rx_track_n #\(.*\) (u_[a-z_]+) \(/rx_track_n \1 (/' \
    -e 's/ \.pil_re, \.pil_im,/ .pil_re({pil_re[0], pil_re[1], pil_re[2], pil_re[3]}), .pil_im({pil_im[0], pil_im[1], pil_im[2], pil_im[3]}),/' \
    "$hw/rtl/rx_track.sv" > "$t/rx_track.sv"
  for f in $(make -s -n -C "$hw" rx_track | tr -s ' \\' '\n\n' | grep '\.sv$' | grep -vE '/rx_track(_n)?\.sv$' | awk '!a[$0]++'); do src+=("$hw/$f"); done
  src+=("$t/rx_track.sv")
fi
verilator --cc --exe --build -j 6 -Wno-fatal -Wno-lint --top-module $top --Mdir "$t/o" "${src[@]}" "$hw/tb/$tb" -o sim > "$t/build.log" 2>&1 ||
  { grep -m5 "%Error" "$t/build.log" >&2; exit 1; }
vec=$hw/vectors/${test}.txt; p=(); i=0
for r in "${runs[@]}"; do "$t/o/sim" "$vec" $r +verilator+rand+reset+2 > "$t/run$i.out" 2>&1 & p+=($!); i=$((i+1)); done
q=(); for k in $(seq 0 $(($#-1))); do "$t/o/sim" "$vec" ${runs[0]} +open_${k}_ +verilator+rand+reset+2 > "$t/open$k.out" 2>&1 & q+=($!); done
bad=0; i=0
for j in "${p[@]}"; do wait $j || bad=1; tail -n 1 "$t/run$i.out"; i=$((i+1)); done
k=0
for j in "${q[@]}"; do
  if wait $j; then echo "g3.sh: passes with the clock gates of netlist $k held open" >&2; bad=1
  elif m=$(grep -oE '\b[1-9][0-9]* mismatches' "$t/open$k.out"); then echo "netlist $k, its clock gates held open: $m, refused"
  elif m=$(grep -oE 'hw/rtl/[a-z_/]+\.sv:[0-9]+: Verilog \$stop' "$t/open$k.out"); then echo "netlist $k, its clock gates held open: an assertion of the RTL around it, $m, refused"
  else echo "g3.sh: netlist $k with its gates held open stopped without a mismatch:" >&2; tail -n 2 "$t/open$k.out" >&2; bad=1; fi
  k=$((k+1))
done
exit $bad
