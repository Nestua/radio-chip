#!/bin/bash
# cordic_norm_eq.sh <old cordic_iter.sv> <new cordic_iter.sv>   SAT proof (Yosys) that the block
# normalisation of two versions of cordic_iter gives the same x, y and zero for every input: the
# text between the comments "block normalisation" and "the registers", with the condition loaded
# into `zero`, as two combinational modules in a miter. Exit 0 only if proved. Needs docker with
# openroad/orfs. Example: git show <commit>:hw/rtl/cordic_iter.sv > old.sv.
# docs/gates/silicon_probe.md, 2026-12-22.
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: cordic_norm_eq.sh <old.sv> <new.sv>" >&2; exit 2; }
repo=$(cd "$(dirname "$0")/../../.." && pwd); t=$(mktemp -d); trap 'rm -r "$t"' EXIT
cp "$repo/hw/rtl/gen/rx_front_rom_pkg.sv" "$t/pkg.sv"
python3 -I - "$1" "$2" "$t" <<'P'
import re, sys
for name, path in (("old", sys.argv[1]), ("new", sys.argv[2])):
    s = open(path).read()
    body = s[s.index("    // ---- block normalisation"):s.index("    // ---- the registers")]
    zero = re.search(r"^\s*zero\s*<=\s*(.*?);", s, re.M).group(1)
    if zero == "n_zero":                     # since IN_REG: the operands and the condition have names
        zero = re.search(r"wire n_zero = (.*?);", s).group(1)
        body = "    wire logic signed [IN-1:0] n_re = in_re, n_im = in_im;\n" + body
    open(f"{sys.argv[3]}/{name}.sv", "w").write(f"""module norm_{name} import rx_front_rom_pkg::*; (
    input  logic signed [CORDIC_IN_BITS-1:0] in_re, in_im,
    output logic signed [CORDIC_BITS-1:0] x, y, output logic zero);
    localparam int IN = CORDIC_IN_BITS;
    localparam int CW = CORDIC_BITS;
    localparam int T  = CORDIC_BITS - 3;
    localparam int LW = $clog2(IN + 1);
{body}
    assign x = CW'(sh_re);
    assign y = CW'(sh_im);
    assign zero = {zero};
endmodule
""")
P
docker run --rm --cpus 2 -v "$t":/t openroad/orfs:latest bash -lc "source /OpenROAD-flow-scripts/env.sh >/dev/null 2>&1; cd /t
  yosys -p 'read_slang --top norm_old pkg.sv old.sv; read_slang --top norm_new pkg.sv new.sv; proc; opt; miter -equiv -flatten -make_outputs norm_old norm_new m; hierarchy -top m; techmap; opt; sat -verify -prove trigger 0 -set-def-inputs -timeout 600 m'" > "$t/log" 2>&1 || true
grep -q "no model found: SUCCESS" "$t/log" && echo "cordic_norm_eq: proved equal for every input" ||
    { tail -5 "$t/log" >&2; echo "cordic_norm_eq: NOT proved" >&2; exit 1; }
