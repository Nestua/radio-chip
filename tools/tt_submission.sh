#!/bin/bash
# R0-14 (b): assembles the Tiny Tapeout submission tree from this repository, on top of a clean
# checkout of the shuttle's template. It submits nothing and pushes nothing: a submission needs
# the founder's go for a named shuttle and its cost (Q29, CLAUDE.md non-negotiable 9).
#
#   tools/tt_submission.sh --check                       the package alone (what CI can run)
#   tools/tt_submission.sh <template> <out> [pdk]        the tree, in the new directory <out>
#
#   <template>  a checkout of github.com/TinyTapeout/ttihp-verilog-template (Apache-2.0),
#               at the shuttle's version; read, not changed, and not kept in this repository
#   [pdk]       ihp-sg13cmos5l (default: TTIHP27a's) or ihp-sg13g2; sets the rings' cell names
#
# Ours: info.yaml, docs/info.md, src/*.sv. From the template: the shuttle's configuration (two
# keys added, USE_SLANG and VERILOG_DEFINES) and its workflows. Left out: the template's cocotb
# test, its FPGA build and its netlist job, which runs that test. The gate for the shuttle's
# netlist is ours: ring_check.py, gl_file.sh, make -C hw tt_probe_gl (silicon_probe.md
# 2026-12-22).
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
pkg=$repo/hw/asic/tt/submission
# The top first: the shuttle's port check reads the first file alone, with plain Yosys, which
# does not parse the package imports of the others.
src=(asic/tt/tt_um_nestua_radio_probe.sv
     rtl/gen/rx_front_rom_pkg.sv rtl/round_sat.sv rtl/scrambler.sv rtl/conv_encoder.sv
     rtl/cordic_iter.sv asic/tt/ring_osc.sv asic/tt/ring_meter.sv asic/tt/tt_probe.sv)

check() {  # info.yaml against the sources and the shuttle's rules
    python3 -I - "$pkg/info.yaml" "$pkg/docs/info.md" "$repo/hw" "${src[@]}" <<'P'
import os, re, sys
info, doc, hw, *src = sys.argv[1:]
text = open(info).read()
bad = []
def field(k):
    m = re.search(r'^  %s:\s*"([^"]*)"' % k, text, re.M)
    return m.group(1) if m else None
for k in ("title", "author", "description", "language"):
    if not field(k): bad.append(f"{k} is missing or empty")
top = field("top_module") or ""
if not top.startswith("tt_um_"): bad.append("top_module must start with tt_um_")
if not re.search(r'^yaml_version: 6$', text, re.M): bad.append("yaml_version is not 6")
if not re.search(r'^  clock_hz:\s*\d+$', text, re.M): bad.append("clock_hz is not an integer")
if field("tiles") not in ("1x1","1x2","2x1","2x2","3x1","3x2","3x4","4x1","4x2","4x4","5x4",
                          "6x1","6x2","6x4","8x1","8x2","8x4"): bad.append("tiles is not a size")
listed = re.findall(r'^    - "([^"]+)"$', text, re.M)
if listed != [os.path.basename(s) for s in src]:
    bad.append(f"source_files {listed} are not the script's")
pins = re.findall(r'^  (ui|uo|uio)\[(\d)\]: "([^"]+)"$', text, re.M)
if [(a, int(b)) for a, b, _ in pins] != [(a, i) for a in ("ui","uo","uio") for i in range(8)]:
    bad.append("the pinout is not the 24 named pins")
tops = [s for s in src if re.search(r'^\s*module\s+%s\b' % re.escape(top), open(f"{hw}/{s}").read(), re.M)]
if tops != src[:1]: bad.append(f"the top must be in the first source and only there, not in {tops}")
d = open(doc).read()
for h in ("## How it works", "## How to test"):
    if h not in d: bad.append(f"info.md has no '{h}'")
if "Explain how" in d: bad.append("info.md still has the template's text")
for b in bad: print("tt_submission:", b, file=sys.stderr)
sys.exit(bool(bad))
P
    echo "tt_submission: package ok"
}

check
[ "${1:-}" = --check ] && exit 0
[ $# -ge 2 ] || { sed -n 2,12p "$0"; exit 2; }
template=$1; out=$2; pdk=${3:-ihp-sg13cmos5l}
case $pdk in ihp-sg13cmos5l) def=TT_SG13CMOS5L ;; ihp-sg13g2) def= ;;
    *) echo "tt_submission: unknown pdk $pdk" >&2; exit 2 ;; esac
[ -f "$template/src/config.json" ] && [ -f "$template/.github/workflows/gds.yaml" ] ||
    { echo "tt_submission: $template is not the template" >&2; exit 2; }
[ ! -e "$out" ] || { echo "tt_submission: $out exists" >&2; exit 2; }
mkdir -p "$out/src" "$out/docs" "$out/.github/workflows"
cp "$template/LICENSE" "$out/"
cp "$pkg/info.yaml" "$out/"; cp "$pkg/docs/info.md" "$out/docs/"
for f in "${src[@]}"; do cp "$repo/hw/$f" "$out/src/"; done
python3 -I - "$template" "$out" "$pdk" "$def" <<'P'
import re, sys
template, out, pdk, define = sys.argv[1:]
s = open(f"{template}/src/config.json").read()
if "USE_SLANG" in s or "VERILOG_DEFINES" in s: sys.exit("tt_submission: the template sets our keys")
i = s.rindex("}")
s = s[:i].rstrip() + ',\n\n  "//": "Ours: SystemVerilog packages need the slang frontend; the rings\' cell names",\n' \
    + '  "USE_SLANG": true' + (f',\n  "VERILOG_DEFINES": ["{define}"]' if define else '') + "\n}\n"
open(f"{out}/src/config.json", "w").write(s)
w = open(f"{template}/.github/workflows/gds.yaml").read()
w, n = re.subn(r'^(\s+pdk:\s*)\S.*$', r'\g<1>' + pdk, w, flags=re.M)
if n != 1: sys.exit(f"tt_submission: {n} pdk lines in gds.yaml")
w, n = re.subn(r'^  gl_test:\n(?:    .*\n|\n)*', '', w, flags=re.M)
if n != 1: sys.exit(f"tt_submission: {n} gl_test jobs in gds.yaml")
open(f"{out}/.github/workflows/gds.yaml", "w").write(w)
w = open(f"{template}/.github/workflows/docs.yaml").read()
w, n = re.subn(r'^(\s+pdk:\s*)\S.*$', r'\g<1>' + pdk, w, flags=re.M)
if n != 1: sys.exit(f"tt_submission: {n} pdk lines in docs.yaml")
open(f"{out}/.github/workflows/docs.yaml", "w").write(w)
P
{ echo "# Nestua radio probe"; echo; echo "Generated by tools/tt_submission.sh from commit $(git -C "$repo" rev-parse HEAD)$(git -C "$repo" diff --quiet HEAD || echo ' (with local changes)'), for $pdk."; echo "Change the sources there, not here."; } > "$out/README.md"
echo "tt_submission: $out ($pdk)"
