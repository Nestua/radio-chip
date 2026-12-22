# viterbi_stim.py <burst|third|idle> <stimulus> <sent bits>   for esim.cpp: random bits through the
# standard's encoder (IEEE 802.11-2020 17.3.5.6, 133/171), soft values of amplitude 48 with
# Gaussian noise of 24. burst: a step a cycle; third: one cycle in three (54 Mb/s is 54 steps/us,
# 160 cycles/us); idle: 300 steps, then nothing. The first 320 cycles (burst), 920 (third) and
# 340 (idle) are the warm-up.
import random, sys
mode, stim, sent = sys.argv[1:4]
gap = {"burst": 0, "third": 2, "idle": 0}[mode]
r = random.Random(1); sr = 0; bits = []
row = lambda rst, v, f, a, b: [rst, v, f, 0] + [a >> i & 1 for i in range(8)] + [b >> i & 1 for i in range(8)]
rows = [row(0, 0, 0, 0, 0)] * 20
soft = lambda g: max(-127, min(127, round((-48 if bin(sr & g).count("1") & 1 else 48) + r.gauss(0, 24)))) & 255
for t in range(300 if mode == "idle" else 3000):
    b = r.getrandbits(1); bits.append(b); sr = sr >> 1 | b << 6
    a, c = soft(0o133), soft(0o171)
    rows += [row(1, 1, int(t == 0), a, c)] + [row(1, 0, 0, a, c)] * gap
if mode == "idle": rows += [row(1, 0, 0, a, c)] * 1040
with open(stim, "w") as f:
    f.write(" ".join(["rst_n", "in_valid", "in_first", "in_last"] + [f"in_{x}[{i}]" for x in "ab" for i in range(8)]) + "\n")
    f.writelines(" ".join(map(str, x)) + "\n" for x in rows)
open(sent, "w").write("".join(map(str, bits)) + "\n")
