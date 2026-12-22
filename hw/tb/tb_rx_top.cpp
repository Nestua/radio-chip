// G3 gate for the receiver whole (hw/rtl/rx_top.sv: rx_front, rx_handoff and rx_data joined;
// docs/gates/rx_front.md, 2026-12-15): replays hw/vectors/rx_top.txt (rvec rx_top, from the
// closed loop of radio_phy::rx_handoff::run_handoff with radio_phy::rx_data::RxDataSchedule as
// its reader) at the block's pins a cycle at a time. Each run: reset, then sample n at the pins
// in cycle X(n) = X(n − 1) + 8 + idle(n), X(−1) = 0, idle(n) one more clock when n is a
// multiple of 5 and two more when of 13 (rvec's tb_idle, as the hand-off's bench); idle
// cycles carry garbage. Every rx_start, octet and rx_end must be out in its cycle with its
// fields, rx_age_valid exactly with the ends that carry an age and rx_age its value, and no
// other cycle may show one, to the run's last cycle; hold in every cycle as the H lines give it. Exit code 0 = gate passed.
//
// Over a link (R0-17, gate 3 of the G0 of 2026-12-18): built with -DNCH=k on rx_top_n.sv, it
// replays hw/vectors/rx_top_n.txt (rvec rx_top_n, from run_handoff_link with
// RxDataSchedule::new_link): the runs whose X line names k chains, every chain's sample at the
// pins in sample n's cycle (garbage on all while idle), xcvr set to the X line's map before
// the run's reset. The checks are the same.

#ifndef NCH
#define NCH 1
#endif

#include <cstdint>
#include <cstdio>
#include <fstream>
#include <iostream>
#include <map>
#include <sstream>
#include <string>
#include <vector>

#if NCH > 1
#include "Vrx_top_n.h"
using Dut = Vrx_top_n;
#else
#include "Vrx_top.h"
using Dut = Vrx_top;
#endif
#include "verilated.h"

namespace {
// Chain c's field of `bits` bits in a packed port: an integer or a VlWide.
template <typename T>
void put_chain(T& w, int c, int bits, uint64_t v) {
    const int b = c * bits;
    const T m = static_cast<T>(((1ull << bits) - 1) << b);
    w = static_cast<T>((w & ~m) | ((static_cast<T>(v) << b) & m));
}
template <std::size_t N>
void put_chain(VlWide<N>& w, int c, int bits, uint64_t v) {
    for (int i = 0; i < bits; ++i) {
        const int bit = c * bits + i;
        const uint32_t m = 1u << (bit % 32);
        if ((v >> i) & 1) w[bit / 32] |= m;
        else w[bit / 32] &= ~m;
    }
}

constexpr int kXBits = 12;
constexpr long kR = 8;

struct Start { unsigned rate, length; };
struct Octet { unsigned data, first, seed, service; };
struct End { unsigned status, info, age_valid, age; };
struct Run {
    std::string label;
    unsigned ratio = 0;
    long last = 0;
    int chains = 1;
    std::vector<int> map;
    std::vector<std::vector<std::pair<int, int>>> x;   // per sample, chain 0 first
    std::map<long, Start> starts;
    std::map<long, Octet> octets;
    std::map<long, End> ends;
    std::map<long, int> holds;
};
}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    if (argc < 2) {
        std::cerr << "usage: sim_rx_top <vectors.txt> [run label]\n";
        return 2;
    }
    std::ifstream in(argv[1]);
    if (!in) {
        std::cerr << "cannot open " << argv[1] << "\n";
        return 2;
    }
    const std::string only = argc > 2 && argv[2][0] != '+' ? argv[2] : "";
    std::vector<Run> runs;
    std::string line;
    while (std::getline(in, line)) {
        if (line.empty() || line[0] == '#') continue;
        std::istringstream ss(line);
        std::string t;
        ss >> t;
        if (t == "R") {
            runs.emplace_back();
            ss >> runs.back().label >> runs.back().ratio;
            continue;
        }
        if (runs.empty()) continue;
        Run& r = runs.back();
        long c;
        if (t == "X") {
            int tx = 0;
            ss >> r.chains >> tx;
            r.map.assign(static_cast<size_t>(r.chains), 0);
            for (auto& m : r.map) ss >> m;
        } else if (t == "x") {
            std::vector<std::pair<int, int>> v(static_cast<size_t>(r.chains));
            for (auto& q : v) ss >> q.first >> q.second;
            r.x.push_back(v);
        } else if (t == "T") {
            Start s{};
            ss >> c >> s.rate >> s.length;
            r.starts[c] = s;
        } else if (t == "O") {
            Octet o{};
            ss >> c >> std::hex >> o.data >> std::dec >> o.first >> std::hex >> o.seed >> o.service;
            r.octets[c] = o;
        } else if (t == "E") {
            End e{};
            ss >> c >> e.status >> e.info >> e.age_valid >> e.age;
            r.ends[c] = e;
        } else if (t == "H") {
            int h;
            ss >> c >> h;
            r.holds[c] = h;
        } else if (t == "Z") {
            ss >> r.last;
        }
    }

    Dut dut;
    long hold_cycles = 0, ran = 0, mismatches = 0, events = 0, ages = 0, samples = 0, total_cycles = 0;
    for (const Run& r : runs) {
        if (!only.empty() && r.label != only) continue;
        if (r.chains != NCH) continue;
        ++ran;
        long run_bad = 0;
        auto bad = [&](long c, const char* what, long long rtl, long long gold) {
            if (run_bad < 12)
                std::fprintf(stderr, "%s %s, cycle %ld: rtl=%lld golden=%lld\n", r.label.c_str(), what, c, rtl,
                             gold);
            ++run_bad;
        };
        dut.rst_n = 0;
        dut.in_valid = 0;
        dut.ratio = r.ratio;
        // The detectors' registers and search enables (A's, Q18; B's, Q25) at their reset
        // values and on: the closed-loop model runs with them so; the front's gate exercises
        // them.
        dut.theta = 185;
        dut.search_en = 1;
        dut.theta_b = 410;
        dut.search_b_en = 1;
#if NCH > 1
        for (int k = 0; k < NCH; ++k) put_chain(dut.xcvr, k, 3, static_cast<uint64_t>(r.map[k]));
#endif
        for (int i = 0; i < 3; ++i) {
            dut.clk = 0;
            dut.eval();
            dut.clk = 1;
            dut.eval();
        }
        dut.rst_n = 1;
        size_t next = 0;
        long x_next = kR;  // X(0) = R
        int hold = 0;
        for (long c = 1; c <= r.last; ++c) {
            dut.clk = 0;
            if (next < r.x.size() && c == x_next) {
                dut.in_valid = 1;
                for (int k = 0; k < NCH; ++k) {
                    put_chain(dut.in_re, k, kXBits, static_cast<uint64_t>(r.x[next][k].first));
                    put_chain(dut.in_im, k, kXBits, static_cast<uint64_t>(r.x[next][k].second));
                }
                ++next;
                ++samples;
                long idle = 0;
                if (next % 5 == 0) idle += 1;
                if (next % 13 == 0) idle += 2;
                x_next = c + kR + idle;
            } else {
                dut.in_valid = 0;
                for (int k = 0; k < NCH; ++k) {   // garbage while idle
                    put_chain(dut.in_re, k, kXBits, 0x7ff);
                    put_chain(dut.in_im, k, kXBits, 0x800);
                }
            }
            dut.eval();

            const auto hl = r.holds.find(c);
            if (hl != r.holds.end()) hold = hl->second;
            if (dut.hold != hold) bad(c, "hold", dut.hold, hold);
            hold_cycles += hold;

            auto s = r.starts.find(c);
            if (s == r.starts.end()) {
                if (dut.rx_start) bad(c, "rx_start", 1, 0);
            } else {
                ++events;
                if (!dut.rx_start) bad(c, "rx_start", 0, 1);
                if (dut.rx_rate != s->second.rate) bad(c, "rx_rate", dut.rx_rate, s->second.rate);
                if (dut.rx_length != s->second.length) bad(c, "rx_length", dut.rx_length, s->second.length);
            }
            auto o = r.octets.find(c);
            auto e = r.ends.find(c);
            if (o == r.octets.end()) {
                if (dut.oct_valid) bad(c, "oct_valid", 1, 0);
            } else {
                ++events;
                if (!dut.oct_valid) bad(c, "oct_valid", 0, 1);
                if (dut.oct_data != o->second.data) bad(c, "oct_data", dut.oct_data, o->second.data);
                if (dut.oct_first != o->second.first) bad(c, "oct_first", dut.oct_first, o->second.first);
                const unsigned last = e != r.ends.end() && e->second.status == 0;
                if (dut.oct_last != last) bad(c, "oct_last", dut.oct_last, last);
                if (o->second.first) {
                    if (dut.oct_seed != o->second.seed) bad(c, "oct_seed", dut.oct_seed, o->second.seed);
                    if (dut.oct_service != o->second.service)
                        bad(c, "oct_service", dut.oct_service, o->second.service);
                }
            }
            const unsigned age_valid = e != r.ends.end() && e->second.age_valid;
            if (dut.rx_age_valid != age_valid) bad(c, "rx_age_valid", dut.rx_age_valid, age_valid);
            if (age_valid) {
                ++ages;
                if (dut.rx_age != e->second.age) bad(c, "rx_age", dut.rx_age, e->second.age);
            }
            if (e == r.ends.end()) {
                if (dut.rx_end) bad(c, "rx_end", 1, 0);
            } else {
                ++events;
                if (!dut.rx_end) bad(c, "rx_end", 0, 1);
                if (dut.rx_end_status != e->second.status)
                    bad(c, "rx_end_status", dut.rx_end_status, e->second.status);
                if (dut.rx_end_info != e->second.info) bad(c, "rx_end_info", dut.rx_end_info, e->second.info);
            }

            dut.clk = 1;
            dut.eval();
            ++total_cycles;
        }
        if (next != r.x.size()) bad(r.last, "samples left", (long)(r.x.size() - next), 0);
        mismatches += run_bad;
    }
    dut.final();

    std::printf("rx_top G3 (%d chains): %ld runs, %ld samples, %ld cycles, %ld held, %ld events, %ld ages, %ld mismatches\n",
                NCH, ran, samples, total_cycles, hold_cycles, events, ages, mismatches);
    if (ran == 0 || events == 0 || hold_cycles == 0 || (only.empty() && ages == 0)) {
        std::cerr << "nothing checked — refusing to pass an empty gate\n";
        return 1;
    }
    return mismatches == 0 ? 0 : 1;
}
