#!/bin/bash
# Continues a run from its finished placement under a new name with settings changed for the
# clock tree and after: recut.sh <from> <name> VAR=value ...
# IO_LATENCY=<ns> in front: the arrival assumed for clk_in and clk_out (rx_all.sh's
# IN_CLOCK_LATENCY and OUT_CLOCK_LATENCY), in place of the first run's.
# DRY=1 in front: lists the steps that would run and removes the copy again.
set -euo pipefail
R=/data/radio-chip; from=$1; name=$2; shift 2
s=$R/asic-$from; d=$R/asic-$name; [ -e "$d" ] && { echo "$d exists"; exit 1; }
top=$(basename "$(dirname "$(ls $s/*/config.mk)")")
b=run/results/ihp-sg13g2/$top/base
[ -s "$s/$top/$b/3_place.odb" ] || { echo "$from has no placement"; exit 1; }
mkdir -p "$d"; trap 'rm -r "$d"' EXIT   # until the run has started
(cd "$s" && tar cf - --exclude="./$top/run/*/ihp-sg13g2/$top/base/[456]*" --exclude="./$top/flow.log" --exclude=./DONE --exclude="./paths_*" .) | (cd "$d" && tar xpf -)
c=$d/$top/config.mk
for v in "$@"; do sed -i "/^export ${v%%=*} *?*=/d" "$c"; echo "export ${v%%=*} = ${v#*=}" >> "$c"; done
touch -r "$s/$top/config.mk" "$c"
if [ -n "${IO_LATENCY:-}" ]; then
  for f in "$d/$top/constraint.sdc" "$d/$top/$b/3_place.sdc"; do
    [ "$(grep -cE '^set_clock_latency [0-9.]+ \[get_clocks \{?clk_(in|out)\}?\]' "$f")" = 2 ] || { echo "$f: not two io clock latencies"; exit 1; }
    sed -i -E "s/^set_clock_latency [0-9.]+ (\[get_clocks \{?clk_(in|out)\}?\])/set_clock_latency $IO_LATENCY \1/" "$f"
    touch -r "$s/${f#"$d"/}" "$f"
  done
fi
src=$(cat "$s/SOURCE"); echo "$name from $from's placement: ${IO_LATENCY:+IO_LATENCY=$IO_LATENCY }$*" > "$d/RECUT"
run="source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd /OpenROAD-flow-scripts/flow; make DESIGN_CONFIG=/work/$top/config.mk WORK_HOME=/work/$top/run NUM_CORES=${PROBE_CORES:-8}"
if [ "${DRY:-0}" = 1 ]; then docker run --rm -v "$src":/repo:ro -v "$d":/work openroad/orfs:latest bash -lc "$run -n 2>&1" | grep -oE "(yosys|synth|floorplan|global_place[a-z_]*|detail_place|resize|cts|global_route|detail_route|fillcell|final_report|density_fill)\.(tcl|sh)|[0-9]_[0-9]_[a-z_]+" | uniq | sed -n 1,30p || true
else docker run -d --rm --name "probe-$name" -v "$src":/repo:ro -v "$d":/work openroad/orfs:latest bash -lc "$run > /work/$top/flow.log 2>&1; echo \$? > /work/DONE" >/dev/null; trap - EXIT; echo "started $name"; fi
