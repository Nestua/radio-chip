#!/usr/bin/env python3
"""ring_check.py <netlist.v> <N> [<N> ...]

The silicon probe's rings in a mapped, flat netlist (any flow's, cells of SG13G2 or SG13CMOS5L,
no power pins needed): the combinational loops must be exactly the rings of N stages given, each
of one nand2_1 and N - 1 inv_1 and nothing else, and forcing `ena` low must force every loop's
enable low. It covers what `make -C hw tt_probe_gl` cannot see (the rings are off there).
docs/gates/silicon_probe.md, 2026-12-22. Exit 0 only if all of it holds.
"""
import re
import sys

NAME = r"(?:\\\S+|[A-Za-z_][\w$]*)"
CELL = re.compile(r"^\s*(sg13(?:g2|cmos5l)_\w+)\s+(%s)\s*\((.*?)\)\s*;" % NAME, re.M | re.S)
PIN = re.compile(r"\.(\w+)\s*\(\s*([^()]*?)\s*\)")
OUTS = ("Y", "X", "Q", "Q_N", "GCLK", "L_HI", "L_LO")
SEQ = re.compile(r"_(s?dfr|dl|sdf|lgcp|slgcp)")


def net(text):
    return re.sub(r"\s+", "", text).lstrip("\\")


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    text = open(sys.argv[1]).read()
    want = sorted(int(n) for n in sys.argv[2:])
    alias = {net(a): net(b) for a, b in re.findall(r"^\s*assign\s+(.+?)\s*=\s*([^;{}?&|~^]+);", text, re.M)}

    def root(n):
        seen = set()
        while n in alias and n not in seen:
            seen.add(n)
            n = alias[n]
        return n

    cells, driver = {}, {}
    for kind, inst, pins in CELL.findall(text):
        kind = kind.split("_", 1)[1]
        p = {a: root(net(b)) for a, b in PIN.findall(pins)}
        cells[inst] = (kind, p)
        for o in OUTS:
            if p.get(o):
                driver[p[o]] = inst
    if not cells:
        sys.exit("ring_check: no cells read")
    comb = {i for i, (k, _) in cells.items() if not SEQ.search("_" + k)}

    def fanin(i):
        return [driver[n] for q, n in cells[i][1].items() if q not in OUTS and driver.get(n) in comb]

    # Tarjan's strongly connected components, iterative
    index, low, on, stack, loops, count = {}, {}, set(), [], [], 0
    for start in comb:
        if start in index:
            continue
        work = [(start, iter(fanin(start)))]
        index[start] = low[start] = count
        count += 1
        stack.append(start)
        on.add(start)
        while work:
            v, it = work[-1]
            for w in it:
                if w not in index:
                    index[w] = low[w] = count
                    count += 1
                    stack.append(w)
                    on.add(w)
                    work.append((w, iter(fanin(w))))
                    break
                if w in on:
                    low[v] = min(low[v], index[w])
            else:
                work.pop()
                if work:
                    low[work[-1][0]] = min(low[work[-1][0]], low[v])
                if low[v] == index[v]:
                    comp = []
                    while True:
                        w = stack.pop()
                        on.discard(w)
                        comp.append(w)
                        if w == v:
                            break
                    if len(comp) > 1 or v in fanin(v):
                        loops.append(comp)
    bad = []
    if sorted(len(c) for c in loops) != want:
        bad.append(f"loops of {sorted(len(c) for c in loops)} cells, not {want}")

    # Three-valued evaluation with ena = 0 and every other source unknown (None).
    memo = {}

    def val(n, depth=0):
        if n in ("ena",) or re.fullmatch(r"\d+'[bh]0+", n):
            return 0
        if re.fullmatch(r"1'[bh]1", n):
            return 1
        i = driver.get(n)
        if i not in comb or depth > 200:
            return None
        if n in memo:
            return memo[n]
        memo[n] = None  # a loop reads as unknown
        k, p = cells[i]
        ins = [val(p[q], depth + 1) for q in sorted(p) if q not in OUTS]
        out = next(o for o in OUTS if p.get(o) == n)
        r = None
        if re.match(r"(inv|buf|dlygate|and|nand|or|nor)", k) and not re.search(r"\db_", k):
            if re.match(r"(and|nand)", k):
                r = 0 if 0 in ins else (1 if all(x == 1 for x in ins) else None)
            elif re.match(r"(or|nor)", k):
                r = 1 if 1 in ins else (0 if all(x == 0 for x in ins) else None)
            else:
                r = ins[0]
            if r is not None and re.match(r"(inv|nand|nor)", k):
                r = 1 - r
        elif k.startswith("tie"):
            r = {"L_HI": 1, "L_LO": 0}[out]
        memo[n] = r
        return r

    for comp in loops:
        kinds = sorted(cells[i][0] for i in comp)
        if kinds != ["inv_1"] * (len(comp) - 1) + ["nand2_1"]:
            odd = sorted(set(kinds) - {"inv_1", "nand2_1"}) or "the count of its NANDs"
            bad.append(f"a loop of {len(comp)} cells has {odd}")
            continue
        gate = next(i for i in comp if cells[i][0] == "nand2_1")
        inside = {cells[i][1]["Y"] for i in comp}
        en = [n for q, n in cells[gate][1].items() if q != "Y" and n not in inside]
        if len(en) != 1:
            bad.append(f"{gate}: {len(en)} enables")
        elif re.fullmatch(r"\d+'[bh]\d+", en[0]) or cells.get(driver.get(en[0]), ("",))[0].startswith("tie"):
            bad.append(f"{gate}: its enable is the constant {en[0]}")
        elif val(en[0]) != 0:
            bad.append(f"{gate}: ena low does not force its enable ({en[0]}) low")
    for b in bad:
        print("ring_check:", b, file=sys.stderr)
    if bad:
        sys.exit(1)
    print(f"ring_check: {len(cells)} cells, rings of {want} stages, enables gated by ena")


main()
