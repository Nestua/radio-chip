// Gate for hw/rtl/lib/sumge_alone.sv (y = Σ a ≥ Σ b + KB) at W = 80, NA = 4, NB = 6 and
// KB = 2^65, det_a's shape: against exact 128-bit sums, on the corners (zeros, all ones on
// either side), on random operands at full and at small magnitudes (with Σ a on either side
// of the constant), and on constructed equalities with their two neighbours (Σ a = Σ b + KB
// and that ± 1), which det_a's own vectors do not hold. The module has no clock.
// Exit code 0 = gate passed.

#include <cstdint>
#include <cstdio>
#include <random>

#include "Vsumge_alone.h"
#include "verilated.h"

namespace {

using u128 = unsigned __int128;
constexpr int W = 80, NA = 4, NB = 6;
const u128 KB = static_cast<u128>(1) << 65;  // the Makefile's -GKB
const u128 MASK = (static_cast<u128>(1) << W) - 1;

std::mt19937_64 rng(0x5063e001);

u128 rnd(int bits) {
    u128 v = (static_cast<u128>(rng()) << 64) | rng();
    return bits >= 128 ? v : v & ((static_cast<u128>(1) << bits) - 1);
}

// Operand i of a packed [N-1:0][W-1:0] port, as 32-bit words.
template <typename T> void put(T& port, int i, u128 v) {
    for (int k = 0; k < W; k++) {
        const int bit = i * W + k;
        const uint32_t m = 1u << (bit % 32);
        if ((v >> k) & 1) port[bit / 32] |= m;
        else              port[bit / 32] &= ~m;
    }
}

long cases = 0, wrong = 0, ones = 0;

void check(Vsumge_alone& dut, const u128* a, const u128* b) {
    u128 sa = 0, sb = 0;
    for (int i = 0; i < NA; i++) { put(dut.a, i, a[i]); sa += a[i]; }
    for (int j = 0; j < NB; j++) { put(dut.b, j, b[j]); sb += b[j]; }
    dut.eval();
    const bool want = sa >= sb + KB;
    cases++;
    ones += want;
    if (static_cast<bool>(dut.y) != want) {
        if (wrong < 5) std::printf("mismatch at case %ld: y = %d, want %d\n", cases, dut.y, want);
        wrong++;
    }
}

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    Vsumge_alone dut;
    u128 a[NA], b[NB];

    // Corners: each side all zeros or all ones.
    for (int m = 0; m < 4; m++) {
        for (auto& v : a) v = (m & 1) ? MASK : 0;
        for (auto& v : b) v = (m & 2) ? MASK : 0;
        check(dut, a, b);
    }
    // Random operands, the two sides at magnitudes of their own.
    for (int n = 0; n < 400000; n++) {
        const int wa = 1 + static_cast<int>(rng() % W), wb = 1 + static_cast<int>(rng() % W);
        for (auto& v : a) v = rnd(wa);
        for (auto& v : b) v = rnd(wb);
        check(dut, a, b);
    }
    // Small sums around the constant: Σ b a few bits, Σ a near KB.
    for (int n = 0; n < 100000; n++) {
        for (auto& v : b) v = rnd(1 + static_cast<int>(rng() % 8));
        for (auto& v : a) v = 0;
        a[rng() % NA] = KB - 2048 + rnd(12);
        a[rng() % NA] += rnd(1 + static_cast<int>(rng() % 12));
        check(dut, a, b);
    }
    // Equalities and their neighbours: Σ b below 2^79, Σ a = Σ b + KB + {−1, 0, +1}, shared
    // among the operands of a.
    for (int n = 0; n < 200000; n++) {
        u128 sb = 0;
        const int wb = 2 + static_cast<int>(rng() % (W - 5));
        for (auto& v : b) { v = rnd(wb); sb += v; }
        if (sb == 0) { b[0] = 1; sb = 1; }
        for (int d = -1; d <= 1; d++) {
            u128 rest = sb + KB + static_cast<u128>(d + 1) - 1;
            for (int i = 0; i < NA - 1; i++) {
                a[i] = rnd(127) % (rest + 1);
                if (a[i] > MASK) a[i] = MASK;
                rest -= a[i];
            }
            if (rest > MASK) { a[0] += rest - MASK; rest = MASK; }
            a[NA - 1] = rest;
            check(dut, a, b);
        }
    }
    dut.final();
    std::printf("sumge G3 (W = %d, NA = %d, NB = %d, KB = 2^65): %ld cases (%ld true), %ld mismatches\n",
                W, NA, NB, cases, ones, wrong);
    return wrong == 0 && ones != 0 && ones != cases ? 0 : 1;
}
