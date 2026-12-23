# front_stim.py <packets|noise|off|tone|toneidle> <stimulus>   for esim.cpp: the receiver front at 20 MS/s, a
# sample every 8 clocks, inputs as in hw/tb/tb_front.cpp. packets: the first 1 700 samples of the
# golden vectors' long_stream (hw/vectors/front.txt, W = 12): two packets, with noise around them;
# the acquisitions are expected in their cycles, bit for bit, and in no other. noise: Gaussian,
# 100 LSB a rail, no acquisition expected; off: the clock runs, no samples come.
# tone: the noise with a CW tone 10 dB over it, 0.9 MHz, which keeps the search on from power-on
# (rx_front.md, 2026-12-23); toneidle: the same samples with detector A's search disabled, as the
# front would idle under them.
import math, os, random, sys
mode, stim = sys.argv[1:3]
WARM, LAT = 100, 3
theta, theta_b, x, q = 185, 410, [], {}
if mode == "packets":
    on = False
    for l in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../../hw/vectors/front.txt")):
        f = l.split()
        if f[:3] == ["reset", "long_stream", "12"]: on = True; theta, theta_b = map(int, f[3:]); continue
        if not on or f[0] == "#": continue
        if f[0] == "Q": q[len(x) - 1] = list(map(int, f[1:])); continue
        if len(x) == 1700: break
        x.append(list(map(int, f)))
    assert len(x) == 1700 and len(q) == 2
else:
    r = random.Random(1); a = 447 if mode.startswith("tone") else 0; sa = int(mode != "toneidle")
    x = [[max(-2048, min(2047, round(r.gauss(0, 100) + a * math.cos(2 * math.pi * (0.045 * n - c / 4))))) for c in (0, 1)] + [sa, 1] for n in range(1200)]
b = lambda v, n: [v >> i & 1 for i in range(n)]
names = lambda p, n: [f"{p}[{i}]" for i in range(n)]
rows = [[0, 0, 0, 0] + [0] * 24] * 20; due = {}
for k, (re, im, s, sb) in enumerate(x):
    if k in q: due[len(rows) + LAT + 1] = q[k]
    if mode == "off" and k >= WARM: rows += [rows[-1]] * 8; continue
    rows += [[1, 1, s, sb] + b(re, 12) + b(im, 12)] + [[1, 0, 1 - s, 1 - sb] + b(0x7ff, 12) + b(0x800, 12)] * 7
with open(stim, "w") as f:
    w = [("acq_fft", 9), ("acq_t1", 9), ("acq_cfo", 22), ("acq_coarse", 22), ("acq_fine", 22)]
    if not q: f.write("quiet\n")
    f.write(f"warm {20 + 8 * WARM}\nin " + " ".join(["rst_n", "in_valid", "search_en", "search_b_en"] + names("in_re", 12) + names("in_im", 12) + names("theta", 10) + names("theta_b", 10)) + "\n")
    f.write("out acq_valid " + " ".join(" ".join(names(*p)) for p in w) + "\n")
    t = " " + " ".join(map(str, b(theta, 10) + b(theta_b, 10)))
    for k, v in enumerate(rows):
        e = [1] + [y for d, (_, n) in zip(due[k], w) for y in b(d, n)] if k in due else ["-" if k < 9 else 0] + ["-"] * 84
        f.write(" ".join(map(str, v)) + t + " " + " ".join(map(str, e)) + "\n")
