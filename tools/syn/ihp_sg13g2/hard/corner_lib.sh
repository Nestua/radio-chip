#!/bin/bash
# corner_lib.sh <tag> <module> <typ|slow|fast> <out directory>   on the build server: the Liberty view of a
# hardened block (block.sh, asic-<tag>_<module>) at one corner, <out directory>/<module>_<corner>.lib: its final
# database and wires with that corner's cells and SRAMs, as the flow's generate_abstract writes the typical one
# (typ repeats it). For corner.sh's BLOCK_LIBS. docs/gates/silicon_probe.md, 2026-12-25.
set -euo pipefail
[ $# -eq 4 ] || { echo "usage: corner_lib.sh <tag> <module> <typ|slow|fast> <out directory>" >&2; exit 1; }
root=${PROBE_ROOT:-/data/radio-chip}; m=$2; c=$3; mkdir -p "$4"; o=$(cd "$4" && pwd)
r=$root/asic-$1_$m/$m/run/results/ihp-sg13g2/$m/base; [ -d "$r" ] || r=$root/asic-$1_$m-keep/results
[ -f "$r/6_final.spef" ] || { echo "corner_lib.sh: no final layout of $1_$m" >&2; exit 1; }
case $c in typ) s=typ_1p20V_25C; ms=$s ;; slow) s=slow_1p08V_125C; ms=$s ;; fast) s=fast_1p32V_m40C; ms=fast_1p32V_m55C ;;
  *) echo "corner must be typ, slow or fast" >&2; exit 1 ;; esac
sram=$root/asic-${MACROS_FROM:-HL1}/macros; p=/OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2
{ echo "read_liberty $p/lib/sg13g2_stdcell_$s.lib"
  for f in "$sram"/*_"$ms".lib; do echo "read_liberty /m/$(basename "$f")"; done
  cat <<EOT
read_db /r/6_final.odb
read_sdc /r/6_final.sdc
source $p/setRC.tcl
read_spef /r/6_final.spef
set_propagated_clock [all_clocks]
set_clock_latency -source 0 [all_clocks]
write_timing_model /o/${m}_$c.lib
puts "LIB OK"
exit
EOT
} > "$o/${m}_$c.tcl"
docker run --rm --cpus 2 -v "$r":/r:ro -v "$sram":/m:ro -v "$o":/o openroad/orfs:latest bash -lc \
    "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /o/${m}_$c.tcl" > "$o/${m}_$c.log" 2>&1 || true
grep -q "LIB OK" "$o/${m}_$c.log" && [ -s "$o/${m}_$c.lib" ] || { tail -3 "$o/${m}_$c.log" >&2; exit 1; }
