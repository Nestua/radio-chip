#!/bin/bash
# Continues a run from its finished placement under a new name with settings changed for the
# clock tree and after: recut.sh <from> <name> VAR=value ...
set -euo pipefail
R=/data/radio-chip; from=$1; name=$2; shift 2
s=$R/asic-$from; d=$R/asic-$name; [ -e "$d" ] && { echo "$d exists"; exit 1; }
top=$(basename "$(dirname "$(ls $s/*/config.mk)")")
b=run/results/ihp-sg13g2/$top/base
[ -s "$s/$top/$b/3_place.odb" ] || { echo "$from has no placement"; exit 1; }
mkdir -p "$d"
(cd "$s" && tar cf - --exclude="./$top/run/*/ihp-sg13g2/$top/base/[456]*" --exclude="./$top/flow.log" --exclude=./DONE --exclude="./paths_*" .) | (cd "$d" && tar xpf -)
c=$d/$top/config.mk
for v in "$@"; do sed -i "/^export ${v%%=*} *?*=/d" "$c"; echo "export ${v%%=*} = ${v#*=}" >> "$c"; done
touch -r "$s/$top/config.mk" "$c"
src=$(cat "$s/SOURCE"); echo "$name from $from's placement: $*" > "$d/RECUT"
run="source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd /OpenROAD-flow-scripts/flow; make DESIGN_CONFIG=/work/$top/config.mk WORK_HOME=/work/$top/run NUM_CORES=${PROBE_CORES:-8}"
if [ "${DRY:-0}" = 1 ]; then docker run --rm -v "$src":/repo:ro -v "$d":/work openroad/orfs:latest bash -lc "$run -n 2>&1" | grep -oE "(yosys|synth|floorplan|global_place[a-z_]*|detail_place|resize|cts|global_route|detail_route|fillcell|final_report|density_fill)\.(tcl|sh)|[0-9]_[0-9]_[a-z_]+" | uniq | head -30
else docker run -d --rm --name "probe-$name" -v "$src":/repo:ro -v "$d":/work openroad/orfs:latest bash -lc "$run > /work/$top/flow.log 2>&1; echo \$? > /work/DONE" >/dev/null; echo "started $name"; fi
