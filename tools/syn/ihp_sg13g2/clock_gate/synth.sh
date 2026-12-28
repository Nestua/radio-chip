#!/bin/bash
# synth.sh <run> <top> <least flip-flops> <out directory>
# On the build server: synthesis of a run's design with a clock gate (sg13g2_lgcp_1) for every group
# of at least <least> flip-flops that share an enable (Yosys `clockgate`, put into the flow's
# synth.tcl before the flip-flops are mapped), those with a synchronous reset over the enable
# included (reset_enable.v). No RTL change. The set-up (config.mk, constraint,
# macros) is that of asic-<run>. Writes to <out directory>:
#   gated.v       the netlist; place and route it with SYNTH_NETLIST_FILES=/work/gated.v
#   gated_sim.v   the same with functional models of the cells, for a block's own G3 gate
#                 (g3.sh), which it must pass before the first is used.
#   free_clock.txt  the flip-flops left on the free clock, by register: compare with the last netlist's.
# Needs docker with openroad/orfs. docs/gates/rx_front.md, 2026-12-22.
set -euo pipefail
[ $# -eq 4 ] || { echo "usage: synth.sh <run> <top> <least flip-flops> <out directory>" >&2; exit 1; }
root=${PROBE_ROOT:-/data/radio-chip}; run=$root/asic-$1; top=$2; least=$3; here=$(cd "$(dirname "$0")" && pwd)
[ -s "$run/$top/config.mk" ] && [ -s "$run/SOURCE" ] || { echo "no set-up in $run" >&2; exit 1; }
# The set-up's copies of sources that hold a hardened block (rx_all.sh: hard_in_<file>, the block's
# parameters taken out) must be SOURCE's files of today: a set-up copied from an older run had an
# old rx_data_n.sv in it (gd4, 2026-12-26).
hc=$(sed -n 's/^export HARD_CELLS *= *//p' "$run/$top/config.mk" | xargs | tr ' ' '|')
plain() { HC=${hc:-none} perl -0pe 's/^( *(?:$ENV{HC})) +#\((?:[^()]|\([^()]*\))*\)/$1/mg' "$1"; }
for f in "$run"/hard_in_*.sv; do [ -e "$f" ] || continue
  cmp -s <(plain "$f") <(plain "$(head -1 "$run/SOURCE")/hw/rtl/${f##*/hard_in_}") ||
    { echo "synth.sh: $f is not a copy of the source's file" >&2; exit 1; }; done
mkdir "$4" || exit 1; o=$(cd "$4" && pwd); flow=/OpenROAD-flow-scripts/flow
for f in "$run"/*; do [ "$f" = "$run/$top" ] || [ ! -e "$f" ] || case $f in *.log|*.out|*.ends|*/DONE) ;; *) cp -r "$f" "$o/";; esac; done
cp "$here/reset_enable.v" "$o/"
mkdir "$o/$top"; cp "$run/$top/config.mk" "$run/$top/constraint.sdc" "$o/$top/"
docker run --rm openroad/orfs:latest cat $flow/scripts/synth.tcl > "$o/synth.tcl"
python3 -I - "$o/synth.tcl" "$least" <<'P'
import sys
p, least = sys.argv[1], int(sys.argv[2]); s = open(p).read()
at = "# dfflibmap only supports one liberty file\n"
if s.count(at) != 1: sys.exit("synth.sh: the flow's synth.tcl has changed")
s = s.replace(at, "log_cmd techmap -map /work/reset_enable.v\nsimplemap\nopt_expr\nopt_merge\n"
              "opt_clean\n"   # clockgate compares the enables by wire name: merged ones share it after this
              f"log_cmd clockgate -pos sg13g2_lgcp_1 GATE:CLK:GCLK -min_net_size {least}\nopt_clean -purge\n" + at)
open(p, "w").write(s)
P
docker run --rm --cpus 2 -v "$(head -1 "$run/SOURCE")":/repo:ro -v "$o":/work -v "$o/synth.tcl":$flow/scripts/synth.tcl:ro openroad/orfs:latest \
  bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd $flow; make DESIGN_CONFIG=/work/$top/config.mk WORK_HOME=/work/$top/run synth" > "$o/synth.log" 2>&1 ||
  { tail -5 "$o/synth.log" >&2; exit 1; }
cp "$o/$top/run/results/ihp-sg13g2/$top/base/1_2_yosys.v" "$o/gated.v"
cp "$here/cells_sim.v" "$o/cells_sim.v"   # ports only for Yosys: it rewrites the latch and the memory wrongly
cat > "$o/sim.ys" <<Y
read_liberty -ignore_miss_func $flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib
read_verilog -sv -lib -overwrite /work/cells_sim.v
read_verilog /work/gated.v
hierarchy -top $top   # no -check: SRAMs and hardened blocks without a model here stay instances
write_verilog -noattr /work/gated_sim.v
Y
docker run --rm --cpus 2 -v "$o":/work openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; yosys -q -s /work/sim.ys" > "$o/sim.log" 2>&1 || { tail -5 "$o/sim.log" >&2; exit 1; }
cat "$here/cells_sim.v" >> "$o/gated_sim.v"
n=$(grep -c "sg13g2_lgcp_1 " "$o/gated.v" || true); [ "$n" -gt 0 ] || { echo "synth.sh: no clock gate in the netlist" >&2; exit 1; }
# The flip-flops no gate stops, by register: a register that is here and was not in the netlist before
# has lost its enable, which G3 cannot see (det_a's last history word, 2026-12-28).
awk '/^ *sg13g2_dfrbpq_[12] /{ n = $2; sub(/^\\/, "", n); sub(/\$_.*/, "", n); gsub(/\[[0-9]+\]$/, "", n); sub(/^_[0-9]+_$/, "(no name)", n) } /\.CLK\(clk\)/ && n != "" { c[n]++ } /\);/{ n = "" }
     END { for (k in c) print c[k], k }' "$o/gated.v" | sort -k2 > "$o/free_clock.txt"
echo "$o/gated.v: $n clock gates, $(grep -c "sg13g2_dfrbpq_[12] " "$o/gated.v") flip-flops, $(awk '{ s += $1 } END { print s + 0 }' "$o/free_clock.txt") of them always clocked (free_clock.txt)"
