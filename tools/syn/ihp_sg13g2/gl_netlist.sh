#!/bin/bash
# gl_netlist.sh <run> <top>   on the build server: the routed netlist of a kept run
# (asic-<run>-keep/results/6_final.odb) written by OpenROAD, its standard cells given
# functional models by Yosys from the typical corner's Liberty, flattened into one
# plain-gate Verilog file: asic-<run>-keep/results/<top>_gl.v. Zero-delay, for replaying the
# RTL's G3 vectors through the netlist (R0-14 (a)); timing is STA's (corner.sh).
# docs/gates/silicon_probe.md, 2026-12-19.
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: gl_netlist.sh <run> <top>" >&2; exit 1; }
k=/data/radio-chip/asic-$1-keep; top=$2
[ -f "$k/results/6_final.odb" ] || { echo "no final database in $k" >&2; exit 1; }
t=$(mktemp -d /tmp/gl_XXXXXX); trap 'rm -r "$t"' EXIT
cat > "$t/w.tcl" <<EOT
read_db /work/results/6_final.odb
write_verilog /t/final.v
exit
EOT
cat > "$t/y.ys" <<EOT
read_liberty -ignore_miss_func /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib
read_verilog /t/final.v
hierarchy -check -top $top
flatten
opt_clean -purge
write_verilog -noattr /t/gl.v
EOT
docker run --rm --cpus 2 -v "$k":/work:ro -v "$t":/t openroad/orfs:latest bash -lc \
  "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /t/w.tcl && yosys -q -s /t/y.ys" 2>&1 | tail -20
cp "$t/gl.v" "$k/results/${top}_gl.v"
echo "written $k/results/${top}_gl.v ($(wc -l < "$k/results/${top}_gl.v") lines)"
