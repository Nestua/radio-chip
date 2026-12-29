#!/bin/bash
# age_eq.sh <old rx_handoff_n.sv> <new rx_handoff_n.sv>   SAT proof (Yosys) on the hand-off's own
# RTL that the new one's register `age` stays equal to the old one's adc_count - end_stamp. The
# old file's sample counter, and its stamp's load with its condition, are copied as text into the
# new module as two more registers beside its own signals; then, from ANY state in which the
# equality holds, it holds after one more clock, for every input (the chains' slices and
# the memories are left out: their outputs are free). At a reset all three are 0. Exit 0 only if proved. Needs docker
# with openroad/orfs. Old file: git show 8040c44:hw/rtl/rx_handoff_n.sv > old.sv.
# docs/gates/rx_front.md, 2026-12-22.
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: age_eq.sh <old.sv> <new.sv>" >&2; exit 2; }
repo=$(cd "$(dirname "$0")/../../.." && pwd); t=$(mktemp -d); trap 'rm -r "$t"' EXIT
cp "$repo"/hw/rtl/gen/rx_front_rom_pkg.sv "$repo"/hw/rtl/lib/*.sv "$repo"/hw/rtl/round_sat.sv \
   "$repo"/hw/rtl/dc_estimate.sv "$repo"/hw/rtl/rx_hand_slice.sv "$repo"/hw/rtl/nco_table.sv "$t/"
python3 -I - "$1" "$2" "$t" <<'P'
import re, sys
old, new = open(sys.argv[1]).read(), open(sys.argv[2]).read()
def one(pat, s):
    m = re.findall(pat, s, re.M | re.S)
    if len(m) != 1: sys.exit(f"age_eq: {len(m)} matches for {pat}")
    return m[0]
count = one(r"    always_ff @\(posedge clk\) begin\n\s+if \(!rst_n\)\s+adc_count <= .*?\n    end\n", old)
load = one(r"(            if \([^\n]*\)\n(?:\s+//[^\n]*\n)*\s+end_stamp <= [^;]*;\n)", old)
one(r"^\s+end_stamp <= '0;$", old)
new, n = re.subn(r"(output logic \[CNT_W-1:0\]\s+age)\n", r"\1,\n    output logic bad\n", new)
if n != 1: sys.exit("age_eq: no age port")
ghost = ("    logic [CNT_W-1:0] adc_count, end_stamp;\n" + count +
         "    always_ff @(posedge clk) begin\n        if (!rst_n) end_stamp <= '0;\n        else begin\n" +
         load + "        end\n    end\n    assign bad = age != CNT_W'(adc_count - end_stamp);\n")
new, n = re.subn(r"\nendmodule", lambda m: "\n" + ghost + "endmodule", new)
if n != 1: sys.exit("age_eq: endmodule")
open(f"{sys.argv[3]}/dut.sv", "w").write(new)
P
files="rx_front_rom_pkg.sv $(cd "$t"; ls *.sv | grep -v -e pkg.sv -e dut.sv | tr '\n' ' ')"
docker run --rm --cpus 2 -v "$t":/t openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd /t
  yosys -p 'read_slang --top rx_handoff_n $files dut.sv; delete t:rx_hand_slice* t:word_store*; proc; delete t:\$mem*; opt_clean; dffunmap; select -assert-count 1 w:bad; sat -verify -seq 2 -set-at 1 bad 0 -prove bad 0 -prove-skip 1 -show age,adc_count,end_stamp,declare,in_valid -timeout 600 rx_handoff_n'" > "$t/log" 2>&1 || true
[ -n "${LOG:-}" ] && cp "$t/log" "$LOG"
grep -q "no model found: SUCCESS" "$t/log" && echo "age_eq: proved for every state and input" ||
    { grep -E "ERROR|proof finished" "$t/log" | head -3 >&2; echo "age_eq: NOT proved" >&2; exit 1; }
