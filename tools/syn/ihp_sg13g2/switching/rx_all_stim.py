# rx_all_stim.py <run label|noise|off> <stimulus>   for esim.cpp: the whole receiver (rx_all.sv) at
# 20 MS/s, inputs and expected outputs cycle for cycle as in hw/tb/tb_rx_top.cpp. A label is a run of
# hw/vectors/rx_top.txt; its activity counts from the acquisition (hold up) to rx_end, where the
# stimulus stops. noise: 1 200 samples of Gaussian noise, 100 LSB a rail, no packet expected;
# off: the clock runs, no samples come. The inputs come 2 ns later than the clock's pin says, the
# latency the probe's constraint gives the pins (clk_in, clk_out).
import os, random, sys
mode, stim = sys.argv[1:3]
RST, WARM = 20, 100
x, T, O, E, H, last, ratio, on = [], {}, {}, {}, {}, 0, 3616, False
if mode in ("noise", "off"):
    r = random.Random(1); x = [[max(-2048, min(2047, round(r.gauss(0, 100)))) for _ in "iq"] for _ in range(1200)]
    last = 8 * 1200
else:
    for l in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../../hw/vectors/rx_top.txt")):
        f = l.split()
        if f[0] == "R": on = f[1] == mode; ratio = int(f[2]) if on else ratio; continue
        if not on or f[0] == "#": continue
        if f[0] == "x": x.append([int(f[1]), int(f[2])])
        elif f[0] == "T": T[int(f[1])] = [int(f[2]), int(f[3])]
        elif f[0] == "O": O[int(f[1])] = [int(f[2], 16), int(f[3]), int(f[4], 16), int(f[5], 16)]
        elif f[0] == "E": E[int(f[1])] = list(map(int, f[2:6]))
        elif f[0] == "H": H[int(f[1])] = int(f[2])
    assert x and len(E) == 1 and [E[c][0] for c in E] == [0], f"{mode}: not a run with one good packet"
    last = max(E) + 4
warm = min(c for c in H if H[c]) if H else 8 * WARM
b = lambda v, n: [v >> i & 1 for i in range(n)]
names = lambda p, n: [f"{p}[{i}]" for i in range(n)] if n > 1 else [p]
ins = [("rst_n", 1), ("in_valid", 1), ("in_re", 12), ("in_im", 12), ("search_en", 1), ("search_b_en", 1), ("theta", 10), ("theta_b", 10), ("ratio", 16)]
outs = [("hold", 1), ("rx_start", 1), ("rx_rate", 3), ("rx_length", 12), ("oct_valid", 1), ("oct_data", 8), ("oct_first", 1), ("oct_last", 1), ("oct_seed", 7), ("oct_service", 16), ("rx_end", 1), ("rx_end_status", 3), ("rx_end_info", 2), ("rx_age_valid", 1), ("rx_age", 16)]
no = lambda n: ["-"] * n
with open(stim, "w") as f:
    if not E: f.write("quiet\n")
    f.write(f"latency 2000\nwarm {RST + warm}\nin " + " ".join(n for p in ins for n in names(*p)) + "\nout " + " ".join(n for p in outs for n in names(*p)) + "\n")
    regs = [1, 1] + b(185, 10) + b(410, 10) + b(ratio, 16)
    for _ in range(RST): f.write(" ".join(map(str, [0, 0] + [0] * 24 + regs + no(sum(n for _, n in outs)))) + "\n")
    k, nxt, hold = 0, 8, 0
    for c in range(1, last + 1):
        if k < len(x) and c == nxt and not (mode == "off" and k >= WARM):
            v = [1] + b(x[k][0], 12) + b(x[k][1], 12); k += 1
            nxt = c + 8 + (k % 5 == 0) + 2 * (k % 13 == 0)
        else: v = [0] + b(0x7ff, 12) + b(0x800, 12)
        hold = H.get(c, hold); t, o, e = T.get(c), O.get(c), E.get(c)
        w = [hold, int(t is not None)] + (b(t[0], 3) + b(t[1], 12) if t else no(15)) + [int(o is not None)]
        w += b(o[0], 8) + [o[1], int(e is not None and e[0] == 0)] if o else no(10)
        w += b(o[2], 7) + b(o[3], 16) if o and o[1] else no(23)
        w += [int(e is not None)] + (b(e[0], 3) + b(e[1], 2) + [e[2]] + (b(e[3], 16) if e[2] else no(16)) if e else no(5) + [0] + no(16))
        f.write(" ".join(map(str, [1] + v + regs + w)) + "\n")
