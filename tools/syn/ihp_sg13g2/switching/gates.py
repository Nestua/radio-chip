# gates.py <netlist.v> <delays.sdf> <top> <gates.txt>   a routed netlist whose cells are modules
# (power.sh writes it) and OpenSTA's SDF as one flat list for esim.cpp: each cell with its truth
# table, taken from its Liberty function, and the longest delay of each arc and wire in ps.
# docs/gates/viterbi.md, 2026-12-22.
import re,sys
v,sdf,top,out=sys.argv[1:5]; src=open(v).read()
mods={}
for m in re.finditer(r"^module (\S+?)\s*\((.*?)\);(.*?)^endmodule",src,re.S|re.M): mods[m[1]]=(m[2],m[3])
cell={}
for n,(ports,body) in mods.items():
    if n==top: continue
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
for m in re.finditer(r"^  (sg13g2_\w+) (\\\S+|\w+)\s*\((.*?)\n?  \);",body,re.S|re.M):
    con=dict((p,x.strip()) for p,x in re.findall(r"\.(\w+)\((.*?)\)(?:,|\s*$)",m[3].strip(),re.S))
    insts.append((m[1],m[2].lstrip("\\"),con))
r=lambda x: alias.get(x,x)
idx={n:i for i,(_,n,_) in enumerate(insts)}; wire={}; iop={}
un=lambda s:s.replace("\\","")
num=lambda s:round(1000*float(s))
cur=None
for l in open(sdf):
    m=re.search(r"\(INTERCONNECT (\S+) (\S+)/(\w+) \((\S*?)::(\S*?)\) \((\S*?)::(\S*?)\)",l)
    if m: wire[un(m[2]),m[3]]=(num(m[5]),num(m[7])); continue
    m=re.search(r"\(INSTANCE (\S+)\)",l)
    if m: cur=un(m[1]); continue
    m=re.search(r"\(IOPATH (\w+) (\w+) \((\S+?)::(\S+?)\) \((\S+?)::(\S+?)\)\)",l)
    if m:
        k=(cur,m[1],m[2]); d=(num(m[4]),num(m[6])); o=iop.get(k,(0,0)); iop[k]=(max(d[0],o[0]),max(d[1],o[1]))
miss=0
with open(out,"w") as f:
    L=[]
    for c,n,con in insts:
        k,ins,outs,tts=cell[c]
        if not ins and not outs: continue   # filler
        if not outs:
            L.append(f"L {n} {len(ins)} "+" ".join(f"{p} {net(r(con[p]))}" for p in ins)); continue
        s=f"{k} {n} {len(ins)} "+" ".join(f"{p} {net(r(con[p]))} {wire.get((n,p),(0,0))[0]} {wire.get((n,p),(0,0))[1]}" for p in ins)
        assert len(outs)==1,c
        o=outs[0]; s+=f" {o} {net(r(con[o])) if con.get(o) else net('nc_'+n)} {tts[0] if tts else 0}"
        for p in ins:
            d=iop.get((n,p,o))
            if d is None and not(k=='F' and p!='CLK'): miss+=1
            d=d or (0,0); s+=f" {d[0]} {d[1]}"
        L.append(s)
    ports=[]
    for way,rng,name in re.findall(r"^  (input|output) (\[\d+:0\] )?(\w+);",body,re.M):
        ports+=[(way,name)] if not rng else [(way,f"{name}[{i}]") for i in range(int(rng[1:-4])+1)]
    for way,name in ports: f.write(f"P {way} {name} {net(r(name))}\n")
    f.write(f"N {len(nets)}\n"+"\n".join(L)+"\n")
if miss: sys.exit(f"{miss} arcs without a delay")
print(len(insts),"cells",len(nets),"nets")
