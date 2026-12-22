#!/bin/bash
# gl_file.sh <netlist.v> <top> <liberty> <out.v>   any flow's netlist as one plain-gate file for
# `make -C hw tt_probe_gl GL=<out.v, absolute> GL_TOP=<top>`: the cells get functional models from the
# typical corner's Liberty (Yosys), and the netlist is flattened. gl_netlist.sh does the same
# from a kept ORFS run's database. For a shuttle's LibreLane run: the netlist without power
# pins, and the Liberty of the PDK it used. Needs docker with openroad/orfs.
# docs/gates/silicon_probe.md, 2026-12-22.
set -euo pipefail
[ $# -eq 4 ] || { echo "usage: gl_file.sh <netlist.v> <top> <liberty> <out.v>" >&2; exit 1; }
for f in "$1" "$3"; do [ -s "$f" ] || { echo "gl_file: no $f" >&2; exit 1; }; done
t=$(mktemp -d); trap 'rm -r "$t"' EXIT
cp "$1" "$t/in.v"; cp "$3" "$t/cells.lib"
# No output of an earlier conversion may outlive a failed one: the gate would pass on it.
if [ "$4" -ef "$1" ] || [ "$4" -ef "$3" ]; then echo "gl_file: the output is an input" >&2; exit 1; fi
rm -f "$4"
# hierarchy -check refuses a cell the Liberty does not have (or has without a function).
cat > "$t/y.ys" <<Y
read_liberty -ignore_miss_func /t/cells.lib
read_verilog /t/in.v
hierarchy -check -top $2
flatten
opt_clean -purge
write_verilog -noattr /t/gl.v
Y
docker run --rm --cpus 2 -v "$t":/t openroad/orfs:latest bash -lc \
  "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; yosys -q -s /t/y.ys" 2>&1 | tail -20
[ -s "$t/gl.v" ] || { echo "gl_file: Yosys wrote no netlist" >&2; exit 1; }
cp "$t/gl.v" "$4"; echo "written $4 ($(wc -l < "$4" | tr -d ' ') lines)"
