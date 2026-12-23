# gates.py <netlist.v> <delays.sdf> <top> <gates.txt> [<module>,...]   a routed netlist whose cells are modules
# (power.sh writes it) and OpenSTA's SDF as one flat list for esim.cpp: each cell with its truth
# table, taken from its Liberty function, and the longest delay of each arc and wire in ps. The
# foundry's two-port SRAMs (RM_IHPSG13_2P_*) become M lines; esim.cpp knows what they do.
# The modules named last are hardened blocks inside it: their instances become B lines, their pins
# with the wires' delays, for join.py.
# docs/gates/viterbi.md, 2026-12-22.
import re,sys
v,sdf,top,out=sys.argv[1:5]; hard=[x for x in "".join(sys.argv[5:6]).split(",") if x]; src=open(v).read()
mods={}
for m in re.finditer(r"^module (\S+?)\s*\((.*?)\);(.*?)^endmodule",src,re.S|re.M): mods[m[1]]=(m[2],m[3])
cell={"sg13g2_lgcp_1":("C",["CLK","GATE"],["GCLK"],None)}   # clock gate: no function in Yosys's output
for n,(ports,body) in mods.items():
    if n==top or n in cell: continue
    ins=re.findall(r"^  input (\w+);",body,re.M); outs=re.findall(r"^  output (\w+);",body,re.M)
    if "always" in body:
        assert n.startswith("sg13g2_dfrbpq"),n; cell[n]=("F",ins,outs,None); continue
    asg=dict(re.findall(r"^  assign (\w+) = (.*?);",body,re.M))
    def val(x,env):
        if x in env: return env[x]
        e=re.sub(r"1'h([01])",r"\1",asg[x]); e=re.sub(r"[A-Za-z_]\w*",lambda m:str(val(m[0],env)),e)
        env[x]=eval(e.replace("~","-1-"))&1; return env[x]
    tts=[]
    for o in outs:
        t=0
        for k in range(1<<len(ins)): t|=val(o,{p:k>>i&1 for i,p in enumerate(ins)})<<k
        tts.append(t)
    cell[n]=("G",ins,outs,tts)
nets={}
def net(x): return nets.setdefault(x.strip(),len(nets))
net("1'h0"); net("1'h1")
body=mods[top][1]; insts=[]; alias={}
for a,b in re.findall(r"^  assign (.*?) = (.*?);",body,re.M): alias[a.strip()]=b.strip()
for m in re.finditer(r"^  ((?:sg13g2|RM_IHPSG13_2P)_\w+"+"".join("|"+h for h in hard)+r") (\\\S+|\w+)\s*\((.*?)\n?  \);",body,re.S|re.M):
    con=dict((p,x.strip()) for p,x in re.findall(r"\.(\w+)\((.*?)\)(?:,|\s*$)",m[3].strip(),re.S))
    insts.append((m[1],m[2].lstrip("\\"),con))
r=lambda x: alias.get(x,x)
idx={n:i for i,(_,n,_) in enumerate(insts)}; wire={}; iop={}
un=lambda s:s.replace("\\","")
num=lambda s:round(1000*float(s))
cur=None
# One delay where SDF could have two is both the rise's and the fall's; OpenSTA writes that when they are equal.
for l in open(sdf):
    m=re.search(r"\(INTERCONNECT (\S+) (\S+)/(\S+) \((\S*?)::(\S*?)\)(?: \((\S*?)::(\S*?)\))?",l)
    if m: wire[un(m[2]),un(m[3])]=(num(m[5]),num(m[7] or m[5])); continue
    m=re.search(r"\(INTERCONNECT (\S+) ([^/\s]+) \((\S*?)::(\S*?)\)(?: \((\S*?)::(\S*?)\))?",l)   # to a port of the design
    if m: wire["",un(m[2])]=(num(m[4]),num(m[6] or m[4])); continue
    m=re.search(r"\(INSTANCE (\S+)\)",l)
    if m: cur=un(m[1]); continue
    m=re.search(r"\(IOPATH (\S+) (\S+) \((\S+?)::(\S+?)\)(?: \((\S+?)::(\S+?)\))?\)",l)
    if m:
        k=(cur,un(m[1]),un(m[2])); d=(num(m[4]),num(m[6] or m[4])); o=iop.get(k,(0,0)); iop[k]=(max(d[0],o[0]),max(d[1],o[1]))
miss=0
with open(out,"w") as f:
    L=[]
    for c,n,con in insts:
        if c.startswith("RM_") or c in hard:
            pins=[]
            for p,x in con.items():
                if x.startswith("{"):
                    b=[y.strip() for y in x.strip("{} ").split(",")]; pins+=[(f"{p}[{len(b)-1-i}]",y) for i,y in enumerate(b)]
                else: pins.append((p,x))
            if c in hard:
                pins=[(p,x) for p,x in pins if x]
                L.append(f"B {n} {c} {len(pins)}"+"".join(" %s %d %d %d"%((p,net(r(x)))+wire.get((n,p),(0,0))) for p,x in pins)); continue
            mi=[x for x in pins if "DOUT" not in x[0]]; mo=[x for x in pins if "DOUT" in x[0]]
            s=f"M {n} {len(mi)}"
            for p,x in mi: w=wire.get((n,p),(0,0)); s+=f" {p} {net(r(x))} {w[0]} {w[1]}"
            s+=f" {len(mo)}"
            for p,x in mo:
                a=iop.get((n,p[0]+"_CLK",p)); miss+=a is None; a=a or (0,0); s+=f" {p} {net(r(x))} {a[0]} {a[1]}"
            L.append(s); continue
        k,ins,outs,tts=cell[c]
        if not ins and not outs: continue   # filler
        if not outs:
            L.append(f"L {n} {len(ins)} "+" ".join(f"{p} {net(r(con[p]))}" for p in ins)); continue
        s=f"{k} {n} {len(ins)} "+" ".join(f"{p} {net(r(con[p]))} {wire.get((n,p),(0,0))[0]} {wire.get((n,p),(0,0))[1]}" for p in ins)
        assert len(outs)==1,c
        o=outs[0]; s+=f" {o} {net(r(con[o])) if con.get(o) else net('nc_'+n)} {tts[0] if tts else 0}"
        for p in ins:
            d=iop.get((n,p,o))
            if d is None and not(k in 'FC' and p!='CLK'): miss+=1
            d=d or (0,0); s+=f" {d[0]} {d[1]}"
        L.append(s)
    ports=[]
    for way,rng,name in re.findall(r"^  (input|output) (\[\d+:0\] )?(\w+);",body,re.M):
        ports+=[(way,name)] if not rng else [(way,f"{name}[{i}]") for i in range(int(rng[1:-4])+1)]
    for way,name in ports: f.write(f"P {way} {name} {net(r(name))} %d %d\n"%wire.get(("",name),(0,0)))
    f.write(f"N {len(nets)}\n"+"\n".join(L)+"\n")
if miss: sys.exit(f"{miss} arcs without a delay")
print(len(insts),"cells",len(nets),"nets")
