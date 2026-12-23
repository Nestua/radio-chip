// esim <gates.txt> <stimulus> <out.saif>
// Event-driven simulation of a routed netlist with its delays (gates.py), for the switching
// activity, glitches included. A gate is inertial: a pulse shorter than its delay is swallowed;
// any longer one counts as a full swing. Flip-flops and SRAMs sample at their own clock pin,
// behind the clock tree. Setup and hold are not checked (STA's job). An SRAM starts with zeros,
// keeps its output in a cycle without a read, and is refused in test mode or with a masked bit.
// A wire keeps the order of its edges though its rise and fall delays differ.
// The stimulus, one line each: "warm <cycles>", from when on the activity counts; "in <ports>";
// "out <ports>"; then for every cycle the inputs' values, applied 1.25 ns after the clock's edge
// (the front's set_input_delay; much later and its first flip-flops miss them), and the outputs'
// expected ones just before the next edge (- for any). A wrong output, or no
// expected 1 at all unless the file says "quiet", is exit code 1. "latency <ps>": the inputs come,
// and the outputs are read, that much later against the clock's pin (a deep clock tree); the counts printed as unsettled and
// settled then mean nothing.
// A cell named <block>|<cell> (join.py) goes to <out.saif>.<block>, one of join| to no file.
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
struct Gate { char k; string name; vector<string> pn; vector<int> in, wr, wf, dr, df; vector<ll> at; string on; int out; unsigned long long tt; unsigned st = 0; int pend = -1; ll serial = 0;
    vector<char> lv; vector<string> qn; vector<int> q, qr, qf; int id[2][6], ad[2][16], di[2][64], bm[2][64], aw = 0, w = 0; vector<unsigned long long> mem; };  // SRAMs
struct Ev { ll t, seq; int kind, a, b, v; ll ser; bool operator<(const Ev& o) const { return t != o.t ? t > o.t : seq > o.seq; } };
int main(int c, char** v) {
    if (c != 4) { cerr << "see the header\n"; return 2; }
    ifstream f(v[1]); string w; map<string,int> port; vector<Gate> g; int N = 0; string line;
    while (getline(f, line)) { istringstream s(line); s >> w;
        if (w == "P") { string way, n; int x; s >> way >> n >> x; port[n] = x; continue; } if (w == "N") { s >> N; continue; }
        Gate q; q.k = w[0]; int n; s >> q.name >> n; q.in.resize(n); q.wr.resize(n); q.wf.resize(n); q.pn.resize(n); q.at.assign(n, 0); q.dr.assign(n, 0); q.df.assign(n, 0);
        for (int i = 0; i < n; ++i) { s >> q.pn[i] >> q.in[i]; if (q.k != 'L') s >> q.wr[i] >> q.wf[i]; }
        if (q.k == 'M') { int m; s >> m; q.out = -1; q.lv.assign(n, 0); q.qn.resize(m); q.q.resize(m); q.qr.resize(m); q.qf.resize(m);
            for (int i = 0; i < m; ++i) s >> q.qn[i] >> q.q[i] >> q.qr[i] >> q.qf[i];
            auto at = [&](const string& p, bool must) { for (int i = 0; i < n; ++i) if (q.pn[i] == p) return i; if (must) { cerr << q.name << ": no pin " << p << "\n"; exit(2); } return -1; };
            for (int p = 0; p < 2; ++p) { string a = p ? "B_" : "A_"; const char* one[6] = {"CLK", "MEN", "WEN", "REN", "BIST_EN", "BIST_CLK"};
                for (int i = 0; i < 6; ++i) q.id[p][i] = at(a + one[i], i < 4);
                for (q.aw = 0; q.aw < 16 && (q.ad[p][q.aw] = at(a + "ADDR[" + to_string(q.aw) + "]", false)) >= 0; ++q.aw);
                for (q.w = 0; q.w < 64 && (q.di[p][q.w] = at(a + "DIN[" + to_string(q.w) + "]", false)) >= 0; ++q.w) q.bm[p][q.w] = at(a + "BM[" + to_string(q.w) + "]", false); }
            q.mem.assign(1u << q.aw, 0); }
        else if (q.k == 'L') { q.out = -1; } else { s >> q.on >> q.out >> q.tt; for (int i = 0; i < n; ++i) s >> q.dr[i] >> q.df[i]; }
        g.push_back(q); }
    vector<vector<pair<int,int>>> fo(N); for (size_t i = 0; i < g.size(); ++i) if (g[i].k != 'L') for (size_t j = 0; j < g[i].in.size(); ++j) fo[g[i].in[j]].push_back({(int)i, (int)j});
    vector<char> val(N, 0), last(N, 0); vector<ll> tc(N, 0), t1(N, 0), since(N, 0), sc(N, 0); val[1] = 1;
    // settle from all-zero nets: iterate the gates to a fixed point
    for (auto& q : g) if (q.k == 'G' && q.in.empty()) val[q.out] = q.tt & 1;
    for (bool ch = true; ch;) { ch = false; for (auto& q : g) if (q.k == 'G') { unsigned s = 0; for (size_t j = 0; j < q.in.size(); ++j) s |= val[q.in[j]] << j; int o = q.tt >> s & 1; if (o != val[q.out]) { val[q.out] = o; ch = true; } } }
    for (auto& q : g) for (size_t j = 0; j < q.in.size(); ++j) { if (q.k == 'M') q.lv[j] = val[q.in[j]]; else if (q.k != 'L') q.st |= val[q.in[j]] << j; }
    priority_queue<Ev> Q; ll seq = 0; ll now = 0; ll t0 = -1; ll evs = 0;
    auto setnet = [&](int n, int x) { if (val[n] == x) return; val[n] = x; ++evs; if (t0 >= 0) { ++tc[n]; if (!x) t1[n] += now - since[n]; else since[n] = now; }
        for (auto [i, j] : fo[n]) { ll t = max(now + (x ? g[i].wr[j] : g[i].wf[j]), g[i].at[j]); g[i].at[j] = t; Q.push({t, seq++, 0, i, j, x, 0}); } };
    auto sram = [&](Gate& q, int p) { const int* d = q.id[p]; if (!q.lv[d[1]]) return;
        if (d[4] >= 0 && q.lv[d[4]]) { cerr << q.name << ": in test mode\n"; exit(1); }
        unsigned a = 0; for (int i = 0; i < q.aw; ++i) a |= q.lv[q.ad[p][i]] << i;
        if (q.lv[d[3]]) for (size_t i = 0; i < q.q.size(); ++i) if (q.qn[i][0] == "AB"[p]) { int b = stoi(q.qn[i].substr(7)), x = q.mem[a] >> b & 1; Q.push({now + (x ? q.qr[i] : q.qf[i]), seq++, 2, q.q[i], 0, x, 0}); }
        if (q.lv[d[2]]) { q.mem[a] = 0; for (int i = 0; i < q.w; ++i) { if (q.bm[p][i] >= 0 && !q.lv[q.bm[p][i]]) { cerr << q.name << ": a masked write\n"; exit(1); } q.mem[a] |= (unsigned long long)q.lv[q.di[p][i]] << i; } } };
    auto pin = [&](int i, int j, int x) { Gate& q = g[i]; if (q.k == 'M') { if (q.lv[j] == x) return; q.lv[j] = x; if (x) for (int p = 0; p < 2; ++p) if (j == q.id[p][0]) sram(q, p); return; }
        if ((int)(q.st >> j & 1) == x) return; q.st ^= 1u << j; int o; 
        if (q.k == 'F') { const string& p = q.pn[j]; unsigned d = 0, r = 0; for (size_t k = 0; k < q.pn.size(); ++k) { if (q.pn[k] == "D") d = q.st >> k & 1; if (q.pn[k] == "RESET_B") r = q.st >> k & 1; }
            if (p == "RESET_B" && !x) o = 0; else if (p == "CLK" && x && r) o = d; else return; }
        else if (q.k == 'C') { if (q.pn[j] != "CLK") return; o = x && (q.st >> 1 & 1); }   // a clock gate: its latch closes at the clock's rise
        else o = q.tt >> q.st & 1;
        int cur = q.pend >= 0 ? q.pend : val[q.out]; if (o == cur) return;
        ++q.serial; if (o == val[q.out]) { q.pend = -1; return; }   // the pulse is shorter than the gate: swallowed
        q.pend = o; Q.push({now + (o ? q.dr[j] : q.df[j]), seq++, 1, i, 0, o, q.serial}); };
    auto run = [&](ll until) { while (!Q.empty() && Q.top().t < until) { Ev e = Q.top(); Q.pop(); now = e.t; if (e.kind == 0) pin(e.a, e.b, e.v); else if (e.kind == 2) setnet(e.a, e.v); else if (g[e.a].serial == e.ser && g[e.a].pend >= 0) { int o = g[e.a].pend; g[e.a].pend = -1; setnet(g[e.a].out, o); } } now = until; };
    auto net = [&](const string& n) { auto i = port.find(n); if (i == port.end()) { cerr << "no port " << n << "\n"; exit(2); } return i->second; };
    ifstream st(v[2]); ll warm = -1, cyc = 0, late = 0, seen = 0, ones = 0, bad = 0; ll lat = 0; bool quiet = false; vector<int> in, out; const int CLK = net("clk");
    while (out.empty() && getline(st, line)) { istringstream s(line); s >> w; if (w == "warm") s >> warm; else if (w == "quiet") quiet = true; else if (w == "latency") s >> lat;
        else if (w == "in") while (s >> w) in.push_back(net(w)); else if (w == "out") while (s >> w) out.push_back(net(w)); }
    if (lat < 0 || lat + IN >= T) { cerr << "the latency and the input delay must fit in a period\n"; return 2; }
    vector<string> want; auto check = [&](ll c) { for (size_t i = 0; i < want.size(); ++i) { const string& e = want[i]; if (e == "-") continue; ++seen; ones += e == "1"; if ((e == "1") != (bool)val[out[i]] && ++bad < 9) cerr << "cycle " << c << ": output " << i << " is " << (int)val[out[i]] << "\n"; } };
    while (getline(st, line)) { istringstream s(line); ll base = cyc * T; if (lat) { run(base + lat); check(cyc - 1); } run(base + lat + IN);
        for (int n : in) { int x; if (!(s >> x)) { cerr << "short stimulus line\n"; return 2; } setnet(n, x); }
        run(max(base + T / 2, now)); setnet(CLK, 0); run(base + T); if (!Q.empty()) ++late;
        if (t0 >= 0) for (int n = 0; n < N; ++n) sc[n] += val[n] != last[n];
        for (int n = 0; n < N; ++n) last[n] = val[n];
        want.clear(); for (size_t i = 0; i < out.size(); ++i) { if (!(s >> w)) { cerr << "short stimulus line\n"; return 2; } want.push_back(w); }
        if (!lat) check(cyc);
        if (cyc == warm) { t0 = now; for (int n = 0; n < N; ++n) since[n] = now; }
        setnet(CLK, 1); ++cyc; }
    if (lat) { run(cyc * T + lat); check(cyc - 1); }
    if (t0 < 0 || now == t0) { cerr << "nothing after the warm-up\n"; return 2; }
    ll dur = now - t0; for (int n = 0; n < N; ++n) if (val[n]) t1[n] += now - since[n];
    map<string, ofstream> fs; auto file = [&](const string& b) -> ofstream& { auto [i, fresh] = fs.try_emplace(b); if (fresh) { i->second.open(string(v[3]) + (b.empty() ? "" : "." + b)); i->second << "(SAIFILE\n(SAIFVERSION \"2.0\")\n(DIRECTION \"backward\")\n(DIVIDER / )\n(TIMESCALE 1ps)\n(DURATION " << dur << ")\n(INSTANCE dut\n"; } return i->second; };
    auto esc = [](string p) { size_t i = p.find('['); return i == string::npos ? p : p.substr(0, i) + "\\[" + p.substr(i + 1, p.size() - i - 2) + "\\]"; };
    auto pr = [&](ofstream& o, const string& p, int n) { o << "(" << esc(p) << " (T0 " << dur - t1[n] << ") (T1 " << t1[n] << ") (TX 0) (TC " << tc[n] << "))\n"; };
    file(""); for (auto& q : g) { size_t bar = q.name.find('|'); string block = bar == string::npos ? "" : q.name.substr(0, bar), name = q.name.substr(bar + 1); if (block == "join") continue; ofstream& o = file(block); int depth = 1;   // a / in a cell's name is a level of hierarchy to the reader
        o << "(INSTANCE "; for (char ch : name) if (ch == '/') { o << "\n(INSTANCE "; ++depth; } else o << ch;
        o << "\n(NET\n"; for (size_t j = 0; j < q.in.size(); ++j) pr(o, q.pn[j], q.in[j]); if (q.out >= 0) pr(o, q.on, q.out); for (size_t j = 0; j < q.q.size(); ++j) pr(o, q.qn[j], q.q[j]); o << ")\n"; while (depth--) o << ")\n"; }
    for (auto& [b, o] : fs) o << ")\n)\n"; ofstream z(string(v[3]) + ".cnt"); for (auto& q : g) if (q.out >= 0) z << q.name << " " << sc[q.out] << " " << tc[q.out] << "\n";
    ll a = 0, b = 0; for (auto& q : g) if (q.k == 'G' && q.out >= 0) { a += sc[q.out]; b += tc[q.out]; }
    printf("%lld cycles, %lld events, unsettled at an edge %lld; gate toggles settled %lld all %lld\n", cyc, evs, late, a, b); 
    printf("%lld output values checked (%lld ones), %lld wrong\n", seen, ones, bad); return bad || !seen || (!ones && !quiet); }
