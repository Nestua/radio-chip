# join.py <whole.txt> <gates.txt> <block>=<block.txt> ...   one flat list for esim.cpp out of
# gates.py's lists of a routed design and of the hardened blocks inside it, each with its own
# delays. <block> is the module's name (one instance each). The block's cells are named <block>|<cell>;
# between a pin of the whole and the block's own net stands a cell join|..., without delay but for the
# wire's to it. The block's pins are recorded in the whole's activity too (an L line). docs/gates/silicon_probe.md, 2026-12-23.
import sys
top,out=sys.argv[1:3]; blocks=dict(a.split("=") for a in sys.argv[3:])
P,L,B,N=[],[],{},0
for l in open(top):
    k=l.split(" ",2)[0]
    if k=="P": P.append(l)
    elif k=="N": N=int(l.split()[1])
    elif k=="B":
        f=l.split(); assert f[2] not in B,f[2]; L.append(f"L {f[1]} {f[3]} "+" ".join(f"{f[i]} {f[i+1]}" for i in range(4,len(f),4))+"\n"); B[f[2]]={f[i]:tuple(map(int,f[i+1:i+4])) for i in range(4,len(f),4)}
    else: L.append(l)
assert set(B)==set(blocks),(set(B),set(blocks))
for b,path in blocks.items():
    base=N-2; mv=lambda x,base=base: int(x) if int(x)<2 else int(x)+base; left=dict(B[b]); joined=0
    for l in open(path):
        f=l.split(); k=f[0]
        if k=="N": N+=int(f[1])-2; continue
        if k=="P":
            pin=left.pop(f[2],None); inner=mv(f[3])
            if pin is None: assert f[1]=="output",f"{b}: input {f[2]} is not connected"; continue
            joined+=1; a,y,w=(pin[0],inner,pin[1:]) if f[1]=="input" else (inner,pin[0],(int(f[4]),int(f[5])))
            L.append(f"G join|{b}.{f[2]} 1 A {a} {w[0]} {w[1]} Y {y} 2 0 0\n"); continue
        f[1]=b+"|"+f[1]; n=int(f[2]); i=3; step=2 if k=="L" else 4
        for _ in range(n): f[i+1]=str(mv(f[i+1])); i+=step
        if k=="M":
            m=int(f[i]); i+=1
            for _ in range(m): f[i+1]=str(mv(f[i+1])); i+=4
        elif k!="L": f[i+1]=str(mv(f[i+1]))
        L.append(" ".join(f)+"\n")
    assert not left,f"{b}: the whole connects pins the block has not: {sorted(left)[:5]}"
    print(b,joined,"pins")
with open(out,"w") as f: f.writelines(P); f.write(f"N {N}\n"); f.writelines(L)
