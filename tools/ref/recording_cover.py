# recording_cover.py <ci16 file, 20 Msample/s> <rcap listen's output>: every burst above a level, 20 dB below the
# file's strong samples, must belong to a frame rcap read with a good FCS; lists the bursts left over. The FCS
# says that a frame is right, this says that none was missed. docs/gates/capture.md, 2026-12-23.
import struct,sys,re,math
f,log=sys.argv[1:]; b=open(f,'rb').read(); v=struct.unpack('<%dh'%(len(b)//2),b); n=len(v)//2
p=[v[2*k]**2+v[2*k+1]**2 for k in range(n)]
thr=sorted(p)[int(n*.7)]*.01
cov=bytearray(n); fr=0
for l in open(log):
    m=re.match(r'\s+(\d+)\s+-?\d+\s+\S+\s+\S+\s+(\d+) Mb/s\s+(\d+) octets\s+FCS good',l)
    if not m: continue
    fr+=1; t,r,o=map(int,m.groups()); a=t-192; e=t+128+80+80*math.ceil((22+8*o)/(4*r))
    for k in range(max(a-24,0),min(e+24,n)): cov[k]=1
left=[]; on=None; s=sum(p[:16])
for k in range(16,n):
    s+=p[k]-p[k-16]; h=s/16>thr and not cov[k]
    if h and on is None: on=k
    if not h and on is not None:
        if k-on>32: left.append((on,k-on))
        on=None
if on is not None and n-on>32: left.append((on,n-on))
print(f.split('/')[-1][:18],'frames',fr,'uncovered bursts',left)
