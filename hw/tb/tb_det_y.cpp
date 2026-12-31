// G3 gate for detector A alone (hw/rtl/det_a.sv) over the whole range of its sums: replays
// hw/vectors/det_y.txt, blocker outputs given directly, and requires C, fire, rise and event of
// every sample to match radio_phy::rx_front_fixed::detector_a_trace_fixed bit for bit.
// Why beside make -C hw det: through a 12-bit ADC and the DC blocker no vector takes |C|,
// P1 or P2 to 2^30, and a mutant of P1's top bit passed every gate (docs/gates/rx_front.md,
// 2026-12-01).
//
// Each `reset` segment starts from reset. Samples are fed with an idle cycle after every 5th
// and two after every 13th; C must come (c_valid) exactly kCLatency clock edges after the
// edge that takes its sample and fire/event kDLatency edges after it (the 4 of make -C hw
// det less the blocker's one). The threshold register `theta` is the segment's (written
// during its reset); `search_en` comes with each sample, garbage while idle (Q18). Each segment ends with three junk
// samples whose fire/event are still in the pipeline at the next reset: none may come out.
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

#include "Vdet_a.h"
#include "verilated.h"

namespace {

constexpr int R = 8;  // clocks from a sample to the next, at the fewest (det_a)

constexpr int kYBits = 13;
// C is read as 32 bits: C_W = 2·DET_BITS + 6 at DET_BITS = 13 (the vectors' header).
constexpr long kCLatency = 1;
constexpr long kDLatency = 4;

struct Sample {
    long yr, yi, search, cr, ci, fire, rise, event;
    long cycle = 0;
};

struct Segment {
    std::string label;
    long theta = 0;
    std::vector<Sample> s;
};

struct Gate {
    Vdet_a dut;
    long cycle = 0, ys = 0, ds = 0, mismatches = 0;
    std::deque<Sample> want_y, want_d;
    const std::string* label = nullptr;
    bool junk = false;  // C of junk samples comes out before the reset: not compared

    void fail(const char* what, long idx, long rtl_a, long rtl_b, long gold_a, long gold_b) {
        if (mismatches < 12)
            std::fprintf(stderr, "%s %s %ld: rtl=(%ld,%ld) golden=(%ld,%ld)\n", label->c_str(),
                         what, idx, rtl_a, rtl_b, gold_a, gold_b);
        ++mismatches;
    }

    void tick() {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
        ++cycle;
        if (dut.c_valid && !junk) {
            if (want_y.empty()) {
                fail("unexpected C", ys, 0, 0, 0, 0);
            } else {
                const Sample w = want_y.front();
                want_y.pop_front();
                const long re = static_cast<int32_t>(dut.c_re), im = static_cast<int32_t>(dut.c_im);
                if (cycle - w.cycle != kCLatency) fail("C latency", ys, cycle - w.cycle, 0, kCLatency, 0);
                if (re != w.cr || im != w.ci) fail("C", ys, re, im, w.cr, w.ci);
                ++ys;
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
                if (dut.rise != w.rise) fail("rise", ds, dut.rise, 0, w.rise, 0);
                ++ds;
            }
        }
    }

    int junk_age = 0;

    void run(const Segment& seg) {
        label = &seg.label;
        want_y.clear();
        want_d.clear();
        dut.rst_n = 0;
        dut.in_valid = 0;
        dut.clear = 0;
        dut.theta = static_cast<uint32_t>(seg.theta);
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
            want_y.push_back(x);
            want_d.push_back(x);
            tick();
            dut.in_valid = 0;
            dut.in_re = 0xfff;  // garbage while idle
            dut.in_im = 0x1000;
            dut.search_en = static_cast<uint8_t>(!x.search);  // garbage while idle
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
        if (!want_y.empty() || !want_d.empty()) {
            std::fprintf(stderr, "%s: %zu C and %zu fire outputs missing\n", seg.label.c_str(),
                         want_y.size(), want_d.size());
            ++mismatches;
        }
        // Junk in flight when the next segment's reset arrives: it must not come out.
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
        std::cerr << "usage: sim_det_y <vectors.txt>\n";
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
        x.yr = std::stol(a);
        if (segments.empty() || !(f >> x.yi >> x.search >> x.cr >> x.ci >> x.fire >> x.rise >> x.event)) {
            std::cerr << "malformed vector line: " << line << "\n";
            return 2;
        }
        segments.back().s.push_back(x);
    }
    Gate g;
    long samples = 0, fires = 0, events = 0, high = 0;
    for (const auto& s : segments) {
        samples += static_cast<long>(s.s.size());
        for (const auto& x : s.s) {
            fires += x.fire;
            events += x.event;
            high += std::labs(x.cr) >= (1L << 30) || std::labs(x.ci) >= (1L << 30);
        }
        g.run(s);
    }
    std::printf("det_y G3: %zu segments, %ld samples (%ld fires, %ld events, %ld with |C| of "
                "2^30 or more), %ld C and %ld fire/event outputs, %ld mismatches\n",
                segments.size(), samples, fires, events, high, g.ys, g.ds, g.mismatches);
    if (g.ys == 0 || g.ds == 0 || high == 0) {
        std::cerr << "no outputs compared — refusing to pass an empty gate\n";
        return 1;
    }
    return g.mismatches == 0 && g.ys == samples && g.ds == samples ? 0 : 1;
}
