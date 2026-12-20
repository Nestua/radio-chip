#!/bin/bash
# The ring oscillators alone through the open flow (ADR 0014 decision 6, "in the flow"; R0-14
# (a)): two rings of N1 and N2 stages (hw/asic/tt/ring_osc.sv) with their dividers and the
# meter (ring_meter.sv) behind registered enables, at the period given (default 20 ns). One run,
# asic-<name>; keep it (probe_run.sh keep) and read the rings' frequencies at three corners with
# ring_period.sh. The top is written here: it is the block-alone run, not the harness.
# docs/gates/silicon_probe.md, 2026-12-20.
#
#   ring_flow.sh <src> <name> [N1] [N2] [D] [period_ns]   <src> a tree with hw/asic/tt
set -euo pipefail
R=${PROBE_ROOT:-/data/radio-chip}; SRC=$(realpath "$1"); name=$2
n1=${3:-51}; n2=${4:-101}; dv=${5:-10}; period=${6:-20.0}
top=ring_alone; d=$R/asic-T_${name}
rm -rf "$d"; mkdir -p "$d/$top"
cat > "$d/$top/ring_alone.sv" <<EOV
\`default_nettype none
module ring_alone (
    input  wire        clk, rst_n, en1, en2, start,
    output logic       busy, done,
    output logic [13:0] count
);
    logic e1, e2;
    always_ff @(posedge clk) begin
        if (!rst_n) {e1, e2} <= '0;
        else        {e1, e2} <= {en1 && !en2, en2 && !en1};
    end
    logic t1, t2;
    ring_osc #(.N($n1), .D($dv)) r1 (.en(e1), .tick(t1));
    ring_osc #(.N($n2), .D($dv)) r2 (.en(e2), .tick(t2));
    ring_meter #(.W(14)) m (.clk, .rst_n, .tick(e2 ? t2 : t1), .start, .busy, .done, .count);
endmodule
\`default_nettype wire
EOV
files="/repo/hw/asic/tt/ring_osc.sv /repo/hw/asic/tt/ring_meter.sv /work/$top/ring_alone.sv"
cat > "$d/$top/config.mk" <<EOC
export DESIGN_NAME = $top
export DESIGN_NICKNAME = $top
export PLATFORM = ihp-sg13g2
export SYNTH_HDL_FRONTEND = slang
export VERILOG_FILES = $files
export SDC_FILE = /work/$top/constraint.sdc
export CORE_UTILIZATION = 30
export PLACE_DENSITY ?= 0.50
export TNS_END_PERCENT = 100
EOC
# The rings' domain has no clock here, so the crossing into the meter is unconstrained, as ADR
# 0014's false path asks; ring_period.sh times the divider at the rings' own periods.
cat > "$d/$top/constraint.sdc" <<EOC
current_design $top
set clk_period $period
create_clock -name clk -period \$clk_period [get_ports clk]
set non_clock_inputs [lsearch -inline -all -not -exact [all_inputs] [get_ports clk]]
set_input_delay  [expr \$clk_period * 0.2] -clock clk \$non_clock_inputs
set_output_delay [expr \$clk_period * 0.2] -clock clk [all_outputs]
EOC
PROBE_CORES=${PROBE_CORES:-4} "$R/tools/probe_run.sh" start "$name" "T_$name" "$SRC"
