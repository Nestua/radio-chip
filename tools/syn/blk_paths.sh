#!/bin/bash
# Runs on the build server (paths under /data/radio-chip, the ORFS docker image).
# blk.sh <run> <top>: final STA of a block run, worst slack by kind of path
n=$1; top=$2; d=/data/radio-chip/asic-$n; res=$top/run/results/ihp-sg13g2/$top/base
{
echo "read_liberty /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/lib/sg13g2_stdcell_typ_1p20V_25C.lib"
for l in $(sed -n "s/^export ADDITIONAL_TYP_LIBS *= *//p" $d/$top/config.mk); do echo "read_liberty $l"; done
cat <<EOT
read_db /work/$res/6_final.odb
read_sdc /work/$res/6_final.sdc
source /OpenROAD-flow-scripts/flow/platforms/ihp-sg13g2/setRC.tcl
read_spef /work/$res/6_final.spef
set ins [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
puts "@@ reg2reg"; report_checks -path_delay max -from [all_registers -clock_pins] -to [all_registers -data_pins] -format full -digits 2
puts "@@ in2reg";  report_checks -path_delay max -from \$ins -to [all_registers -data_pins] -format full -digits 2
puts "@@ reg2out"; report_checks -path_delay max -from [all_registers -clock_pins] -to [all_outputs] -format full -digits 2
puts "@@ in2out";  report_checks -path_delay max -from \$ins -to [all_outputs] -format full -digits 2
puts "@@ hold";    report_checks -path_delay min -format end -digits 2
exit
EOT
} > $d/blk.tcl
docker run --rm -v $d:/work openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; openroad -no_init -exit /work/blk.tcl" > $d/blk.out 2>&1
awk "/^@@/{k=\$2} /^Startpoint:/{sp=\$2} /^Endpoint:/{ep=\$2} /slack \\(/{printf \"%-8s %6s  %s -> %s\n\", k, \$1, sp, ep}" $d/blk.out
