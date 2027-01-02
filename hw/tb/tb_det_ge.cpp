// Gate for the threshold of hw/rtl/det_a.sv over the whole range of its operands:
// 2^THETA_SHIFT·(c_re² + c_im²) ≥ theta·P1·P2, as stages 3 and 4 make it (each square as
// three half-width products with an offset, P1·P2 gated by each bit of the register theta
// (Q18), summed in lib/sumge_alone.sv), against exact
// 128-bit arithmetic. The registers of stage 2 (c_re, c_im, p1, p2, and the multipliers' first
// operands cx, px) are written from here and the comparison's output read two clocks on, with
// no sample going in: stage 2's valid is written with them.
// Why it exists: det's vectors come through a 12-bit ADC and keep |C| under 2^29, so the upper
// bits of each half and the equality are in no vector; three mutants of the recombination
// passed every other gate (docs/gates/rx_front.md, 2026-11-30, the review).
// Here: any C of 32 bits, signed, with the corners of the halves (hi = −2^15, −1, 0; lo = 0,
// all ones); P1, P2 of 31 bits; thresholds within ±2 of each C's own; constructed exact
// equalities and their neighbours; theta any THETA_BITS-bit value, its corners (0, 1, the
// largest, each bit alone, 0x155, 0x2aa) often. The gate fails also if it made no equality
// or no C of 2^30 or more. The model's counterpart is radio_phy's detector (its threshold); the chain
// with samples is make -C hw det.
// Exit code 0 = gate passed.

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <random>

#include "Vdet_a.h"
#include "Vdet_a___024root.h"
#include "verilated.h"

namespace {

using u128 = unsigned __int128;
using i128 = __int128;

// rx_front_rom_pkg's constants (hw/rtl/gen); a change there fails this gate until it follows.
constexpr int THETA_BITS = 10;
constexpr int THETA_SHIFT = 10;
constexpr uint32_t P_MAX = 0x7fffffffu;  // P_W = 31 bits
constexpr int PL = 16;                   // det_a's lower half of P2

std::mt19937_64 rng(0x5063e002);
Vdet_a* dut;
long cases = 0, wrong = 0, trues = 0, equal = 0, high = 0;
uint64_t theta = 185;  // the register's value for the next check

// A value of the threshold register: any, or a corner.
uint64_t pick_theta() {
    static const uint64_t c[] = {0, 1, 1023, 1022, 0x155, 0x2aa, 185, 72, 512, 511};
    switch (rng() % 4) {
    case 0: return c[rng() % (sizeof c / sizeof *c)];
    case 1: return 1ull << (rng() % THETA_BITS);
    default: return rng() % (1ull << THETA_BITS);
    }
}

void tick() {
    dut->clk = 0;
    dut->eval();
    dut->clk = 1;
    dut->eval();
}

u128 lhs_of(int32_t cr, int32_t ci) {
    return (static_cast<u128>(static_cast<i128>(cr) * cr) +
            static_cast<u128>(static_cast<i128>(ci) * ci))
           << THETA_SHIFT;
}

void check(int32_t cr, int32_t ci, uint32_t p1, uint32_t p2) {
    p1 &= P_MAX;
    p2 &= P_MAX;
    auto* r = dut->rootp;
    r->det_a__DOT__c_re = static_cast<uint32_t>(cr);
    r->det_a__DOT__c_im = static_cast<uint32_t>(ci);
    r->det_a__DOT__p1 = p1;
    r->det_a__DOT__p2 = p2;
    // The operands of stage 3's first clock, which stage 1 loads together with c_re and p2 (that
    // loading is det's to check); the second clock's, c_im and p2's upper half, det_a loads here.
    r->det_a__DOT__cx = static_cast<uint32_t>(cr);
    r->det_a__DOT__px = p2 & ((1u << PL) - 1);
    r->det_a__DOT__v2 = 1;  // stage 3 takes stage 2's registers with their valid only
    dut->theta = static_cast<uint32_t>(theta);
    tick();
    tick();
    if (static_cast<int32_t>(r->det_a__DOT__c_re) != cr ||
        static_cast<int32_t>(r->det_a__DOT__c_im) != ci || r->det_a__DOT__p1 != p1 ||
        r->det_a__DOT__p2 != p2) {
        std::printf("det_ge: a written register did not hold\n");
        std::exit(2);
    }
    const u128 lhs = lhs_of(cr, ci);
    const u128 rhs = static_cast<u128>(theta) * p1 * p2;
    const bool want = lhs >= rhs;
    const bool got = r->det_a__DOT__ge4;
    cases++;
    trues += want;
    equal += lhs == rhs;
    high += std::llabs(static_cast<long long>(cr)) >= (1LL << 30) ||
            std::llabs(static_cast<long long>(ci)) >= (1LL << 30);
    if (want != got) {
        if (wrong < 10)
            std::printf("MISMATCH theta=%llu c_re=%d c_im=%d p1=%u p2=%u want=%d got=%d\n",
                        static_cast<unsigned long long>(theta), cr, ci, p1, p2, want, got);
        wrong++;
    }
}

int32_t corner() {
    static const uint32_t c[] = {
        0x00000000, 0x00000001, 0xffffffff, 0x0000ffff, 0x00010000, 0xffff0000, 0x0001ffff,
        0x80000000, 0x80000001, 0x8000ffff, 0x7fffffff, 0x7ffffffe, 0x7fff0000, 0x00008000,
        0xffff8000, 0x40000000, 0x4000ffff, 0x3fffffff, 0xc0000000, 0xc000ffff, 0xbfffffff,
    };
    return static_cast<int32_t>(c[rng() % (sizeof c / sizeof *c)]);
}

// A value of C: a corner, a random magnitude of 1 to 32 bits with either sign, or one of
// those with the lower half all zeros or all ones.
int32_t value() {
    const int kind = rng() % 4;
    if (kind == 0) return corner();
    const int w = 1 + rng() % 32;
    uint32_t v = static_cast<uint32_t>(rng());
    if (w < 32) v &= (1u << w) - 1;
    if (w < 32 && (rng() & 1)) v = 0u - v;
    if (kind == 1) v = (v & 0xffff0000u) | ((rng() & 1) ? 0xffffu : 0u);
    return static_cast<int32_t>(v);
}

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    dut = new Vdet_a;
    dut->rst_n = 0;
    dut->in_valid = 0;
    dut->in_next = 0;
    dut->in_re = 0;
    dut->in_im = 0;
    dut->clear = 0;
    dut->search_en = 1;
    dut->theta = 185;
    tick();
    tick();
    dut->rst_n = 1;
    tick();

    // 1. Values of C against thresholds at and beside their own, and against random ones.
    for (int n = 0; n < 400000; n++) {
        theta = pick_theta();
        const int32_t cr = value(), ci = value();
        uint32_t p1 = 1 + static_cast<uint32_t>(rng() % P_MAX);
        if (rng() % 3 == 0) p1 = 1u << (rng() % 31);
        if (rng() % 7 == 0) p1 = P_MAX;
        const u128 q = theta == 0 ? ~u128{0} : lhs_of(cr, ci) / (static_cast<u128>(theta) * p1);
        if (q > P_MAX) {  // the threshold is beyond p2's range
            check(cr, ci, p1, static_cast<uint32_t>(rng()));
            check(cr, ci, p1, P_MAX);
        } else {
            for (int d = -2; d <= 2; d++) {
                const i128 p2 = static_cast<i128>(q) + d;
                if (p2 >= 0 && p2 <= P_MAX) check(cr, ci, p1, static_cast<uint32_t>(p2));
            }
        }
        check(cr, ci, static_cast<uint32_t>(rng()), static_cast<uint32_t>(rng()));
    }
    // 2. Exact equalities: theta = 2^t·K with K odd, so C = K·(u + jv),
    //    P1 = 2^(10 − t)·K and P2 = u² + v² give 2^10·|C|² = theta·P1·P2; with P2 ± 1,
    //    and P1, P2 exchanged.
    for (int n = 0; n < 150000; n++) {
        do theta = pick_theta(); while (theta == 0);
        int t = 0;
        while (((theta >> t) & 1) == 0) t++;
        const int32_t K = static_cast<int32_t>(theta >> t);
        const uint32_t pe = (1u << (THETA_SHIFT - t)) * static_cast<uint32_t>(K);
        const int bits = 1 + rng() % 15;
        int32_t u = static_cast<int32_t>(rng() & ((1u << bits) - 1));
        int32_t v = static_cast<int32_t>(rng() & ((1u << bits) - 1));
        if (rng() & 1) u = -u;
        if (rng() & 1) v = -v;
        const int64_t s = static_cast<int64_t>(u) * u + static_cast<int64_t>(v) * v;
        if (s == 0 || s > P_MAX) continue;
        for (int d = -1; d <= 1; d++) {
            const int64_t p2 = s + d;
            if (p2 < 0 || p2 > P_MAX) continue;
            check(K * u, K * v, pe, static_cast<uint32_t>(p2));
            check(K * u, K * v, static_cast<uint32_t>(p2), pe);
        }
    }
    std::printf("det_ge G3: %ld cases (%ld true, %ld exact equalities, %ld with |C| of 2^30 or "
                "more), %ld mismatches\n",
                cases, trues, equal, high, wrong);
    if (equal == 0 || high == 0 || trues == 0 || trues == cases) {
        std::printf("det_ge: the cases do not cover what the gate is for\n");
        return 1;
    }
    delete dut;
    return wrong != 0;
}
