// G3 gate for detector B (hw/rtl/det_b.sv, Q22) on detector A's samples and
// energy (tb/det_b_chain.sv): replays hw/vectors/det_b.txt, 13-bit samples
// given directly, and requires m, Σ|m|² (num), E, fire and event of every sample to match
// radio_phy::rx_front_fixed::detector_b_trace_fixed bit for bit.
//
// Each `reset` segment starts from reset, with the threshold register `theta_b` the
// segment's (written during its reset); `search_en` comes with each sample, garbage while
// idle. Samples are fed with an idle cycle after every 5th and two after every 13th. m must
// come (m_valid) kMLatency clock edges after the edge that takes its sample, num and E
// (s_valid) kSLatency after it, fire/event (out_valid) kDLatency after it. Each segment ends
// with three junk samples still in the pipeline at the next reset: none may come out.
// Exit code 0 = gate passed.

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

#include "Vdet_b_chain.h"
#include "verilated.h"

namespace {

constexpr int R = 8;  // clocks from a sample to the next, at the fewest (det_a)

constexpr int kYBits = 13;
constexpr int kMBits = 19;  // M_W = DET_BITS + 6 at DET_BITS = 13 (the vectors' header)
constexpr long kMLatency = 1;
constexpr long kSLatency = 3;
constexpr long kDLatency = 4;

struct Sample {
    long long yr, yi, search, mr, mi, num, e, fire, event;
    long cycle = 0;
};

struct Segment {
    std::string label;
    long theta = 0;
    std::vector<Sample> s;
};

long long sext(uint64_t v, int bits) {
    const uint64_t m = 1ull << (bits - 1);
    v &= (1ull << bits) - 1;
    return static_cast<long long>((v ^ m) - m);
}

struct Gate {
    Vdet_b_chain dut;
    long cycle = 0, ms = 0, ss = 0, ds = 0, mismatches = 0;
    std::deque<Sample> want_m, want_s, want_d;
    const std::string* label = nullptr;
    bool junk = false;

    void fail(const char* what, long idx, long long rtl_a, long long rtl_b, long long gold_a,
              long long gold_b) {
        if (mismatches < 12)
            std::fprintf(stderr, "%s %s %ld: rtl=(%lld,%lld) golden=(%lld,%lld)\n",
                         label->c_str(), what, idx, rtl_a, rtl_b, gold_a, gold_b);
        ++mismatches;
    }

    void tick() {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
        ++cycle;
        if (junk) {
            return;
        }
        if (dut.m_valid) {
            if (want_m.empty()) {
                fail("unexpected m", ms, 0, 0, 0, 0);
            } else {
                const Sample w = want_m.front();
                want_m.pop_front();
                const long long re = sext(dut.m_re, kMBits), im = sext(dut.m_im, kMBits);
                if (cycle - w.cycle != kMLatency) fail("m latency", ms, cycle - w.cycle, 0, kMLatency, 0);
                if (re != w.mr || im != w.mi) fail("m", ms, re, im, w.mr, w.mi);
                ++ms;
            }
        }
        if (dut.s_valid) {
            if (want_s.empty()) {
                fail("unexpected num/E", ss, 0, 0, 0, 0);
            } else {
                const Sample w = want_s.front();
                want_s.pop_front();
                const long long num = static_cast<long long>(dut.num);
                const long long e = static_cast<long long>(dut.e);
                if (cycle - w.cycle != kSLatency) fail("num latency", ss, cycle - w.cycle, 0, kSLatency, 0);
                if (num != w.num || e != w.e) fail("num/E", ss, num, e, w.num, w.e);
                ++ss;
            }
        }
        if (dut.out_valid) {
            if (want_d.empty()) {
                fail("unexpected fire/event", ds, 0, 0, 0, 0);
            } else {
                const Sample w = want_d.front();
                want_d.pop_front();
                if (cycle - w.cycle != kDLatency) fail("fire latency", ds, cycle - w.cycle, 0, kDLatency, 0);
                if (dut.fire != w.fire || dut.event_o != w.event)
                    fail("fire/event", ds, dut.fire, dut.event_o, w.fire, w.event);
                ++ds;
            }
        }
    }

    int junk_age = 0;

    void run(const Segment& seg) {
        label = &seg.label;
        want_m.clear();
        want_s.clear();
        want_d.clear();
        dut.rst_n = 0;
        dut.in_valid = 0;
        dut.theta_b = static_cast<uint32_t>(seg.theta);
        dut.in_next = 0;  // in_valid of the next cycle (det_a)
        tick();
        dut.in_next = !seg.s.empty();
        tick();
        dut.rst_n = 1;
        for (size_t n = 0; n < seg.s.size(); ++n) {
            Sample x = seg.s[n];
            x.cycle = cycle + 1;
            const int idle = R - 1 + (n % 5 == 4 ? 1 : 0) + (n % 13 == 12 ? 2 : 0);
            const bool more = n + 1 < seg.s.size();
            dut.in_next = more && idle == 0;
            dut.in_valid = 1;
            dut.in_re = static_cast<uint32_t>(x.yr) & ((1u << kYBits) - 1);
            dut.in_im = static_cast<uint32_t>(x.yi) & ((1u << kYBits) - 1);
            dut.search_en = static_cast<uint8_t>(x.search);
            want_m.push_back(x);
            want_s.push_back(x);
            want_d.push_back(x);
            tick();
            dut.in_valid = 0;
            dut.in_re = 0xfff;  // garbage while idle
            dut.in_im = 0x1000;
            dut.search_en = static_cast<uint8_t>(!x.search);
            for (int i = 0; i < idle; ++i) {
                dut.in_next = more && i == idle - 1;
                tick();
            }
        }
        dut.in_valid = 0;
        for (int i = 0; i < 32; ++i) {
            dut.in_next = i == 31;  // the junk below
            tick();
        }
        if (!want_m.empty() || !want_s.empty() || !want_d.empty()) {
            std::fprintf(stderr, "%s: %zu m, %zu num/E and %zu fire outputs missing\n",
                         seg.label.c_str(), want_m.size(), want_s.size(), want_d.size());
            ++mismatches;
        }
        junk = true;
        dut.in_valid = 1;
        dut.in_next = 0;
        dut.in_re = 0xfff;
        dut.in_im = 0x1000;
        tick();
        dut.in_valid = 0;
        for (int i = 0; i < junk_age; ++i) tick();  // the reset meets it in another stage each time
        junk_age = (junk_age + 1) % 4;
        dut.rst_n = 0;
        tick();
        junk = false;
    }
};

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    if (argc < 2) {
        std::cerr << "usage: sim_det_b <vectors.txt>\n";
        return 2;
    }
    std::ifstream in(argv[1]);
    if (!in) {
        std::cerr << "cannot open " << argv[1] << "\n";
        return 2;
    }
    std::vector<Segment> segments;
    std::string line;
    while (std::getline(in, line)) {
        if (line.empty() || line[0] == '#') continue;
        std::istringstream f(line);
        std::string a;
        if (!(f >> a)) continue;
        if (a == "reset") {
            segments.push_back({});
            if (!(f >> segments.back().label >> segments.back().theta)) {
                std::cerr << "malformed reset line: " << line << "\n";
                return 2;
            }
            continue;
        }
        Sample x{};
        x.yr = std::stoll(a);
        if (segments.empty() ||
            !(f >> x.yi >> x.search >> x.mr >> x.mi >> x.num >> x.e >> x.fire >> x.event)) {
            std::cerr << "malformed vector line: " << line << "\n";
            return 2;
        }
        segments.back().s.push_back(x);
    }
    Gate g;
    long samples = 0, fires = 0, events = 0, quiet = 0;
    for (const auto& s : segments) {
        samples += static_cast<long>(s.s.size());
        for (const auto& x : s.s) {
            fires += x.fire;
            events += x.event;
            quiet += !x.fire;
        }
        g.run(s);
    }
    std::printf("det_b G3: %zu segments, %ld samples (%ld fire, %ld do not, %ld events), %ld m, "
                "%ld num/E and %ld fire/event outputs, %ld mismatches\n",
                segments.size(), samples, fires, quiet, events, g.ms, g.ss, g.ds, g.mismatches);
    if (g.ms == 0 || fires == 0 || quiet == 0 || events == 0) {
        std::cerr << "no outputs compared — refusing to pass an empty gate\n";
        return 1;
    }
    return g.mismatches == 0 && g.ms == samples && g.ss == samples && g.ds == samples ? 0 : 1;
}
