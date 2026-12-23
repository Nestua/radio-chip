# arrival.py <final.v> <delays.sdf>: the clock's arrival at each kind of sink, in ns, from the SDF's rising delays, and
# the delay of each gated subtree after its gate. Both files are power.sh's. docs/gates/silicon_probe.md, 2026-12-23.
import re,collections,sys
S=open(sys.argv[1]).read(); b=S[S.rindex("module rx_all"):]; un=lambda s:s.replace("\\",""); load=collections.defaultdict(list); drv={}; typ={}
for m in re.finditer(r"^\s*((?:sg13g2|RM_IHPSG13|rx_|viterbi)\w*) (\\\S+|\w+)\s*\((.*?)\);",b,re.S|re.M):
    t,n=m[1],un(m[2])
    if re.search("decap|fill",t): continue
    typ[n]=t
    for p,x in re.findall(r"\.(\w+)\s*\((.*?)\)(?=,|\s*$)",m[3].strip(),re.S):
        x=un(x.strip())
        if p in("X","GCLK"): drv[n]=x
        elif p=="A" or p.endswith("CLK") or p=="clk": load[x].append((n,p))
wire={}; arc={}; cur=None
for l in open(sys.argv[2]):
    m=re.search(r"\(INTERCONNECT (\S+) (\S+)/(\S+) \(\S*?::(\S*?)\)",l)
    if m: wire[un(m[2]),m[3]]=float(m[4]); continue
    m=re.search(r"\(INSTANCE (\S+)\)",l)
    if m: cur=un(m[1]); continue
    m=re.search(r"\(IOPATH (?:\(\w+ )?(A|CLK)\)? (X|GCLK) \(\S+?::(\S+?)\)",l)
    if m: arc.setdefault(cur,float(m[3]))
A=collections.defaultdict(list); G={}; st=[("clk",0.0,None,0.0)]; seen=set()
while st:
    net,t,g,tg=st.pop()
    for n,p in load[net]:
        if (n,p) in seen: continue
        seen.add((n,p)); a=t+wire.get((n,p),0.0); k=typ[n]
        if k.startswith("sg13g2_buf") and n in drv: st.append((drv[n],a+arc.get(n,0),g,tg))
        elif "lgcp" in k: A["gate"].append((a,n)); st.append((drv[n],a+arc.get(n,0),n,a))
        else:
            q=("gated " if g else "free ")+("ff" if "dfr" in k else k[:12]); A[q].append((a,n))
            if g: G[g]=max(G.get(g,0),a-tg)
for k,v in sorted(A.items()):
    v.sort(); print(k,len(v),"min %.2f median %.2f max %.2f"%(v[0][0],v[len(v)//2][0],v[-1][0]), v[0][1] if len(v)<6 else "")
if not G: sys.exit()
h=sorted(G.items(),key=lambda x:-x[1]); n=collections.Counter()
print("deepest gated trees after the gate's pin, ns:"); 
for g,d in h[:8]: print("  %.2f %s"%(d,g))
print("quartiles after the gate: "," ".join("%.2f"%h[int(q*(len(h)-1))][1] for q in(.25,.5,.75,1)))
