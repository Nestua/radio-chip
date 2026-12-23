# sram_power.py <cells.v> <activity.saif> <Liberty view>...   the power of the foundry's two-port
# SRAMs in W, one line a memory: the Liberty's energy of an access times the recorded rate of accesses.
# OpenSTA's figure for them is several times too low, because it multiplies the probabilities of
# enable pins that are one signal (docs/gates/rx_front.md, 2026-12-22). MEN and WEN high: a write, MEN and REN: a read.
import re, sys
src, saif, libs = sys.argv[1], sys.argv[2], sys.argv[3:]
E = {}
for f in libs:
    s = open(f).read(); cell = re.search(r"^\s*cell\s*\(\s*\"?(\w+)", s, re.M)[1]
    p = s[s.index("internal_power", re.search(r"pin\s*\(\s*\"?A_CLK", s).start()):]
    e = {re.sub(r"\s", "", w): float(v) for w, v in re.findall(r"when\s*:\s*\"([^\"]*)\"[^{}]*\{[^{}]*?values\s*\(\s*\"?([\d.]+)", p)}
    E[cell] = (e["A_MEN&A_WEN&!A_REN"], e["A_MEN&!A_WEN&A_REN"])   # pJ
kind = {n.replace("\\", ""): c for c, n in re.findall(r"^\s*(RM_IHPSG13_2P_\w+) (\S+)", open(src).read(), re.M)}
assert all(c in E for c in kind.values()), "an SRAM without a Liberty view"
inst, last, dur, on = [], "", 0, {}
for l in open(saif):
    if l.startswith("(DURATION"): dur = int(re.search(r"\d+", l)[0])
    elif l.startswith("(INSTANCE "): inst = (inst if last.startswith("(INSTANCE ") else []) + [l[10:].strip()]
    elif (m := re.match(r"\(([AB])_(WEN|REN|CLK) \(T0 \d+\) \(T1 (\d+)\) \(TX 0\) \(TC (\d+)\)", l)):
        on.setdefault("/".join(inst).replace("\\", ""), {})[m[1] + m[2]] = (int(m[3]), int(m[4]))
    last = l
total = 0
for n, c in sorted(kind.items()):
    d = on[n]; w = 0
    for p in "AB":
        clk = d[p + "CLK"][1] / 2 / dur * 1e12   # clock edges a second
        w += clk * 1e-12 * (E[c][0] * d[p + "WEN"][0] + E[c][1] * d[p + "REN"][0]) / dur
    print(f"{n} {c} {w:.2e}"); total += w
print(f"SRAMs {total:.2e}")
