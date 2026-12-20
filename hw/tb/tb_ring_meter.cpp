// G3 gate for the ring oscillators' meter (hw/asic/tt/ring_meter.sv, ADR 0014 decision 6): the
// divider's output is driven as an input at known periods and phases, sampled at clk's rising
// edges (all Verilator can show of an asynchronous input: no metastability). The DUT is
// deterministic, so the count is checked exactly: the rising edges of the input in
// (t_start − 2T, t_start + (2^W − 2)·T], the window moved by the synchroniser's two stages. That
// is within ±1 of the edges in any 2^W cycles for a periodic input, the physical claim. The
// protocol (start, busy for exactly 2^W cycles, done, the count held, a start while busy
// ignored) is exact too. A ring cannot be simulated cycle-true in Verilator, so it is not.
// Exit code 0 = gate passed; anything else = failed.
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <vector>

#include "Vring_meter.h"
#include "verilated.h"

namespace {

constexpr int W = 14;                 // the module's default window, 2^W cycles
constexpr int64_t T = 1000;           // clk period, in time units
constexpr int64_t WIN = int64_t{1} << W;

// One case: tick toggles every half-period P/2 from `phase` (P ≤ 0: tick held at `level`).
struct Tick {
    double period = 0;
    double phase = 0;
    int level = 0;
    // The level at time t, and the rising edges in [a, b).
    int at(double t) const {
        if (period <= 0) return level;
        if (t < phase) return 0;
        return static_cast<int>(std::floor((t - phase) / (period / 2))) % 2 == 0 ? 1 : 0;
    }
    // Rising edges at phase + k·period, k ≥ 0, in (a, b]: an edge exactly at a clock edge is
    // sampled high there (at() is 1 from the edge on).
    int64_t rises(double a, double b) const {
        if (period <= 0) return 0;
        auto upto = [&](double t) -> int64_t {  // edges at or before t
            if (t < phase) return 0;
            return static_cast<int64_t>(std::floor((t - phase) / period)) + 1;
        };
        return upto(b) - upto(a);
    }
};

struct Sim {
    Vring_meter dut;
    int64_t now = 0;  // time of the next rising clk edge
    const Tick* tick = nullptr;
    int errors = 0;

    // Advances one clk cycle; tick is sampled at the rising edge.
    void cycle() {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.tick = tick ? tick->at(static_cast<double>(now)) : 0;
        dut.eval();
        now += T;
    }
};

// `frac` places the input's first rising edge 20 cycles before the start, plus frac of a period.
int run_case(Sim& s, Tick tk, double frac, const char* name) {
    s.tick = &tk;
    tk.phase = static_cast<double>(s.now + 12 * T) - 20.0 * T + frac * tk.period;
    s.dut.rst_n = 0;
    s.dut.start = 0;
    for (int i = 0; i < 4; ++i) s.cycle();
    s.dut.rst_n = 1;
    for (int i = 0; i < 7; ++i) s.cycle();
    int bad = 0;
    if (s.dut.busy || s.dut.done || s.dut.count != 0) {
        std::printf("%s: not idle after reset\n", name);
        ++bad;
    }
    // Start: taken at this rising edge.
    s.dut.start = 1;
    const double t_start = static_cast<double>(s.now);
    s.cycle();
    s.dut.start = 0;
    int64_t busy_cycles = 0;
    while (s.dut.busy) {
        ++busy_cycles;
        if (busy_cycles == 100) s.dut.start = 1;  // ignored while busy
        if (busy_cycles == 101) s.dut.start = 0;
        if (s.dut.done) {
            std::printf("%s: done while busy\n", name);
            ++bad;
            break;
        }
        s.cycle();
        if (busy_cycles > 2 * WIN) break;
    }
    if (busy_cycles != WIN) {
        std::printf("%s: busy for %lld cycles, want %lld\n", name, static_cast<long long>(busy_cycles),
                    static_cast<long long>(WIN));
        ++bad;
    }
    if (!s.dut.done) {
        std::printf("%s: done low after the window\n", name);
        ++bad;
    }
    const int64_t got = s.dut.count;
    const int64_t want = tk.rises(t_start - 2.0 * T, t_start + static_cast<double>((WIN - 2) * T));
    if (got != want) {
        std::printf("%s: count %lld, the input made %lld\n", name, static_cast<long long>(got),
                    static_cast<long long>(want));
        ++bad;
    }
    // The result holds while idle.
    for (int i = 0; i < 50; ++i) s.cycle();
    if (!s.dut.done || s.dut.busy || static_cast<int64_t>(s.dut.count) != got) {
        std::printf("%s: result not held\n", name);
        ++bad;
    }
    // A second start clears done and the count, and opens a new window.
    s.dut.start = 1;
    s.cycle();
    s.dut.start = 0;
    if (!s.dut.busy || s.dut.done || s.dut.count != 0) {
        std::printf("%s: second start not taken\n", name);
        ++bad;
    }
    s.cycle();
    std::printf("%-26s P/T %9.4f  count %6lld  edges %6lld  %s\n", name, tk.period / T,
                static_cast<long long>(got), static_cast<long long>(want), bad ? "FAIL" : "ok");
    return bad;
}

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    Sim s;
    s.now = T;
    int bad = 0;
    int cases = 0;
    // Periods from clk/2 (2^(W−1) edges: the count's full width) through clk/4 (the fastest
    // ADR 0014 allows after the divider) to slow, each at several phases; and a tick held low
    // and held high (no edges).
    const double periods[] = {2.0, 2.5, 3.0, 3.9, 4.0, 4.37, 5.5, 7.9, 12.0, 33.3, 257.1, 1000.7};
    const double phases[] = {0.0, 0.13, 0.5, 0.77, 0.999};
    char name[64];
    for (double p : periods) {
        for (double f : phases) {
            Tick tk;
            tk.period = p * T;
            std::snprintf(name, sizeof name, "P %.2f phase %.3f", p, f);
            bad += run_case(s, tk, f, name);
            ++cases;
        }
    }
    for (int level : {0, 1}) {
        Tick tk;
        tk.level = level;
        std::snprintf(name, sizeof name, "held %d", level);
        bad += run_case(s, tk, 0.0, name);
        ++cases;
    }
    std::printf("ring_meter: %d cases, %d failures\n", cases, bad);
    return bad == 0 ? 0 : 1;
}
