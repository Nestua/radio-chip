// esim <gates.txt> <stimulus> <out.saif> <warm-up cycles> <sent bits> <valid port> <bit port>
// <most missing>
// Event-driven simulation of a routed netlist with its delays (gates.py), for the switching
// activity, glitches included. A gate is inertial: a pulse shorter than its delay is swallowed;
// any longer one counts as a full swing. Flip-flops sample at their own clock pin, behind the
// clock tree. Setup and hold are not checked (STA's job).
// The stimulus: a line of input port names, then a line of 0/1 a cycle, applied 1.25 ns after
// the edge. The activity counts from the warm-up on. The bits seen on <bit port> while <valid
// port> is high must be the sent ones, all but the
// last <most missing> of them (still inside the block at the end), or the exit code is 1.
// <out.saif>.cnt: cell, toggles between settled values (what a zero-delay simulation sees), all.
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <map>
#include <queue>
#include <sstream>
#include <string>
#include <vector>
using namespace std; typedef long long ll; const ll T = 6250, IN = 1250; // ps
struct Gate { char k; string name; vector<string> pn; vector<int> in, wr, wf, dr, df; string on; int out; unsigned long long tt; unsigned st = 0; int pend = -1; ll serial = 0; };
struct Ev { ll t, seq; int kind, a, b, v; ll ser; bool operator<(const Ev& o) const { return t != o.t ? t > o.t : seq > o.seq; } };
int main(int c, char** v) {
    if (c != 9) { cerr << "see the header\n"; return 2; }
    ifstream f(v[1]); string w; map<string,int> port; vector<Gate> g; int N = 0; string line;
    while (getline(f, line)) { istringstream s(line); s >> w;
        if (w == "P") { string way, n; int x; s >> way >> n >> x; port[n] = x; continue; } if (w == "N") { s >> N; continue; }
        Gate q; q.k = w[0]; int n; s >> q.name >> n; q.in.resize(n); q.wr.resize(n); q.wf.resize(n); q.pn.resize(n); q.dr.assign(n, 0); q.df.assign(n, 0);
        for (int i = 0; i < n; ++i) { s >> q.pn[i] >> q.in[i]; if (q.k != 'L') s >> q.wr[i] >> q.wf[i]; }
        if (q.k == 'L') { q.out = -1; } else { s >> q.on >> q.out >> q.tt; for (int i = 0; i < n; ++i) s >> q.dr[i] >> q.df[i]; }
        g.push_back(q); }
    vector<vector<pair<int,int>>> fo(N); for (size_t i = 0; i < g.size(); ++i) if (g[i].k != 'L') for (size_t j = 0; j < g[i].in.size(); ++j) fo[g[i].in[j]].push_back({(int)i, (int)j});
    vector<char> val(N, 0), last(N, 0); vector<ll> tc(N, 0), t1(N, 0), since(N, 0), sc(N, 0); val[1] = 1;
    // settle from all-zero nets: iterate the gates to a fixed point
    for (auto& q : g) if (q.k == 'G' && q.in.empty()) val[q.out] = q.tt & 1;
    for (bool ch = true; ch;) { ch = false; for (auto& q : g) if (q.k == 'G') { unsigned s = 0; for (size_t j = 0; j < q.in.size(); ++j) s |= val[q.in[j]] << j; int o = q.tt >> s & 1; if (o != val[q.out]) { val[q.out] = o; ch = true; } } }
    for (auto& q : g) for (size_t j = 0; j < q.in.size(); ++j) q.st |= val[q.in[j]] << j;
    priority_queue<Ev> Q; ll seq = 0; ll now = 0; ll t0 = -1; ll evs = 0;
    auto setnet = [&](int n, int x) { if (val[n] == x) return; val[n] = x; ++evs; if (t0 >= 0) { ++tc[n]; if (!x) t1[n] += now - since[n]; else since[n] = now; }
        for (auto [i, j] : fo[n]) Q.push({now + (x ? g[i].wr[j] : g[i].wf[j]), seq++, 0, i, j, x, 0}); };
    auto pin = [&](int i, int j, int x) { Gate& q = g[i]; if ((int)(q.st >> j & 1) == x) return; q.st ^= 1u << j; int o; 
        if (q.k == 'F') { const string& p = q.pn[j]; unsigned d = 0, r = 0; for (size_t k = 0; k < q.pn.size(); ++k) { if (q.pn[k] == "D") d = q.st >> k & 1; if (q.pn[k] == "RESET_B") r = q.st >> k & 1; }
            if (p == "RESET_B" && !x) o = 0; else if (p == "CLK" && x && r) o = d; else return; }
        else o = q.tt >> q.st & 1;
        int cur = q.pend >= 0 ? q.pend : val[q.out]; if (o == cur) return;
        ++q.serial; if (o == val[q.out]) { q.pend = -1; return; }   // the pulse is shorter than the gate: swallowed
        q.pend = o; Q.push({now + (o ? q.dr[j] : q.df[j]), seq++, 1, i, 0, o, q.serial}); };
    auto run = [&](ll until) { while (!Q.empty() && Q.top().t < until) { Ev e = Q.top(); Q.pop(); now = e.t; if (e.kind == 0) pin(e.a, e.b, e.v); else if (g[e.a].serial == e.ser && g[e.a].pend >= 0) { int o = g[e.a].pend; g[e.a].pend = -1; setnet(g[e.a].out, o); } } now = until; };
    auto net = [&](const string& n) { auto i = port.find(n); if (i == port.end()) { cerr << "no port " << n << "\n"; exit(2); } return i->second; };
    ifstream st(v[2]); ll warm = atoll(v[4]), cyc = 0, late = 0; string obits; vector<int> in; const int CLK = net("clk"), VAL = net(v[6]), BIT = net(v[7]);
    getline(st, line); { istringstream s(line); while (s >> w) in.push_back(net(w)); }
    while (getline(st, line)) { istringstream s(line); ll base = cyc * T; run(base + IN);
        for (int n : in) { int x; if (!(s >> x)) { cerr << "short stimulus line\n"; return 2; } setnet(n, x); }
        run(base + T / 2); setnet(CLK, 0); run(base + T); if (!Q.empty()) ++late;
        if (t0 >= 0) for (int n = 0; n < N; ++n) sc[n] += val[n] != last[n];
        for (int n = 0; n < N; ++n) last[n] = val[n];
        if (val[VAL]) obits += char('0' + val[BIT]);
        if (cyc == warm) { t0 = now; for (int n = 0; n < N; ++n) since[n] = now; }
        setnet(CLK, 1); ++cyc; }
    if (t0 < 0 || now == t0) { cerr << "nothing after the warm-up\n"; return 2; }
    ll dur = now - t0; for (int n = 0; n < N; ++n) if (val[n]) t1[n] += now - since[n];
    ofstream o(v[3]); o << "(SAIFILE\n(SAIFVERSION \"2.0\")\n(DIRECTION \"backward\")\n(DIVIDER / )\n(TIMESCALE 1ps)\n(DURATION " << dur << ")\n(INSTANCE dut\n";
    auto pr = [&](const string& p, int n) { o << "(" << p << " (T0 " << dur - t1[n] << ") (T1 " << t1[n] << ") (TX 0) (TC " << tc[n] << "))\n"; };
    for (auto& q : g) { o << "(INSTANCE " << q.name << "\n(NET\n"; for (size_t j = 0; j < q.in.size(); ++j) pr(q.pn[j], q.in[j]); if (q.out >= 0) pr(q.on, q.out); o << ")\n)\n"; }
    o << ")\n)\n"; ofstream z(string(v[3]) + ".cnt"); for (auto& q : g) if (q.out >= 0) z << q.name << " " << sc[q.out] << " " << tc[q.out] << "\n";
    ll a = 0, b = 0; for (auto& q : g) if (q.k == 'G' && q.out >= 0) { a += sc[q.out]; b += tc[q.out]; }
    printf("%lld cycles, %lld events, unsettled at an edge %lld; gate toggles settled %lld all %lld\n", cyc, evs, late, a, b); 
    string sent; ifstream(v[5]) >> sent; size_t bad = obits.empty() || obits.size() > sent.size() || obits.size() + atoll(v[8]) < sent.size();
    for (size_t i = 0; i < min(obits.size(), sent.size()); ++i) bad += obits[i] != sent[i];
    printf("%zu bits out, %zu wrong\n", obits.size(), bad); return bad != 0; }
