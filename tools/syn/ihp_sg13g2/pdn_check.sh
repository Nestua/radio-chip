#!/bin/bash
# pdn_check.sh <run> [cut_rows args]   on the build server: from a run of rx_all's
# 2_2_floorplan_macro.odb (its working directory still there), cut the rows, build the
# platform's grid and check that every supply shape is connected; a minute. As run for
# docs/gates/silicon_probe.md, 2026-12-02 (third entry). The same failure shows in the
# run's own 2_4_floorplan_pdn.log as "PDN-0110 No via inserted between Metal1 and TopMetal1".
cd /data/radio-chip
r=$1; shift; d=/data/radio-chip/asic-$r
{ for l in /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib $(cd $d && ls macros/*_typ_*.lib | sed 's|^|/work/|'); do echo "read_liberty $l"; done
  echo 'read_db /work/rx_all/run/results/ihp-sg13g2/rx_all/base/2_2_floorplan_macro.odb'
  echo "cut_rows $*"
  echo 'puts "rows: [llength [[ord::get_db_block] getRows]]"'
  echo 'source /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/pdn.tcl'
  echo 'pdngen'
  echo 'foreach n {VSS VDD} { puts "@@ $n"; if {[catch {check_power_grid -net $n -error_file /work/pdnchk_$n.rpt} m]} { puts "FAILED $n: $m" } else { puts "OK $n" } }'
  echo exit; } > $d/pdnchk.tcl
docker run --rm -v "$d":/work openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /work/pdnchk.tcl" 2>&1 | grep -v "PDN-0189\|PSM-0039" | tail -14 | cut -c1-200
for n in VSS VDD; do [ -s $d/pdnchk_$n.rpt ] && grep bbox $d/pdnchk_$n.rpt | awk '{print $3,$4,$6,$7}' | tr -d '(),' | awk -v n=$n 'NR==1{a=$1;b=$2;c=$3;d=$4} {if($1<a)a=$1;if($2<b)b=$2;if($3>c)c=$3;if($4>d)d=$4} END{print n, NR, "shapes in", a,b,c,d}'; done; rm -f $d/pdnchk_*.rpt
