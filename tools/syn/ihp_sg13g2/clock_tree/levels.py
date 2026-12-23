# levels.py <final.v> <cells.txt> <clock net>: the clock's cells before the clock gates, by level and by what they
# drive, with their power. final.v is power.sh's netlist, cells.txt OpenSTA's `report_power -instances` of every cell.
# docs/gates/silicon_probe.md, 2026-12-23.
import re,collections,sys
S=open(sys.argv[1]).read(); P={}
for l in open(sys.argv[2]):
    f=l.split()
    if len(f)<5: continue
    try: P[f[4].replace("\\","")]=float(f[3])
    except ValueError: pass
b=S[S.rindex("module rx_all"):]; drv={}; load=collections.defaultdict(list); typ={}
for m in re.finditer(r"^\s*((?:sg13g2|RM_IHPSG13|rx_|viterbi)\w*) (\\\S+|\w+)\s*\((.*?)\);",b,re.S|re.M):
    t,n=m[1],m[2].replace("\\",""); 
    if re.search("decap|fill",t): continue
    typ[n]=t
    for p,x in re.findall(r"\.(\w+)\s*\((.*?)\)(?=,|\s*$)",m[3].strip(),re.S):
        x=x.strip().replace("\\","")
        if p in("X","GCLK"): drv[n]=x
        elif p=="A" or p.endswith("CLK") or p=="clk": load[x].append(n)
isb=lambda n: typ[n].startswith("sg13g2_buf")
kind=lambda n: "buf" if isb(n) else "gate" if "lgcp" in typ[n] else "ff" if "dfr" in typ[n] else typ[n][:11]
lvl=collections.Counter(); lp=collections.Counter(); ends=collections.defaultdict(collections.Counter); down={}
sys.setrecursionlimit(10000)
def walk(net,d,nd):
    c=collections.Counter()
    for n in set(load[net]):
        if isb(n) and n in drv:
            lvl[d]+=1; lp[d]+=P.get(n,0); k=walk(drv[n],d+1,nd+n.startswith("delaybuf")); down[n]=k; c+=k
        else: k=kind(n); c[k]+=1; ends[k][d,nd]+=1
    return c
walk(sys.argv[3],0,0)
for d in sorted(lvl): print("level",d,lvl[d],"%.2f mW"%(lp[d]*1e3))
for k,v in ends.items(): print(k,"(buffers above, of them delay): count",sorted(v.items(),key=lambda x:-x[1])[:14])
D=collections.Counter(); DP=collections.Counter()
for n,k in down.items():
    if n.startswith("delaybuf"): q="+".join(sorted(k)); D[q]+=1; DP[q]+=P.get(n,0)
for q in D: print("delay buffers above",q,D[q],"%.2f mW"%(DP[q]*1e3))
q=collections.Counter(); qp=collections.Counter()
for n,k in down.items(): a=re.sub(r"\d+","N",n)[:26]; q[a,typ[n]]+=1; qp[a,typ[n]]+=P.get(n,0)
for a in sorted(q,key=lambda a:-qp[a])[:14]: print(a,q[a],"%.2f mW"%(qp[a]*1e3))
