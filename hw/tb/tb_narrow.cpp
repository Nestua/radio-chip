// Gate for hw/rtl/narrow_wr.sv and narrow_rd.sv (a narrowing kept with its memory word):
// every value y of IN_W bits, the value read back through the stored carries against
// round_sat on the same y and against the rounding written out here (floor, half to even,
// saturate), so that the saturation corner and every carry pattern are in the gate, which
// the callers' vectors do not promise. Also counts the words with each group's carry set:
// a build in which a group never carries has not tested it. The modules have no clock.
// usage: sim_narrow IN_W OUT_W G. Exit code 0 = gate passed.

#include <cstdint>
#include <cstdio>
#include <cstdlib>

#include "Vnarrow_bank.h"
#include "verilated.h"

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    if (argc < 4) {
        std::fprintf(stderr, "usage: %s IN_W OUT_W G\n", argv[0]);
        return 2;
    }
    const int in_w = std::atoi(argv[1]), out_w = std::atoi(argv[2]), g = std::atoi(argv[3]);
    const int shift = in_w - out_w, groups = out_w / g;
    const long lo = -(1L << (in_w - 1)), hi = (1L << (in_w - 1)) - 1;
    const long vmax = (1L << (out_w - 1)) - 1, vmin = -(1L << (out_w - 1));
    Vnarrow_bank dut;
    long cases = 0, wrong = 0, saturated = 0;
    long carried[32] = {0};

    for (long y = lo; y <= hi; y++) {
        // The rounding, written out: floor, then up above a half, or at a half onto the even.
        const long q = y >> shift;  // arithmetic shift: floor
        const long rem = y - q * (1L << shift), half = 1L << (shift - 1);
        long want = q + ((rem > half || (rem == half && (q & 1))) ? 1 : 0);
        if (want > vmax) { want = vmax; saturated++; }
        if (want < vmin) want = vmin;

        dut.y = static_cast<uint32_t>(y) & ((1u << in_w) - 1);
        dut.eval();
        const auto sext = [&](uint32_t v) {
            return static_cast<long>(v) - ((v >> (out_w - 1)) & 1 ? (1L << out_w) : 0);
        };
        const long v = sext(dut.v), v_ref = sext(dut.v_ref);
        for (int k = 0; k < groups; k++) carried[k] += (dut.c >> k) & 1;
        cases++;
        if (v != want || v_ref != want) {
            if (wrong < 5)
                std::printf("mismatch at y = %ld: through the carries %ld, round_sat %ld, want %ld\n",
                            y, v, v_ref, want);
            wrong++;
        }
    }
    dut.final();
    bool every_group = true;
    std::printf("narrow G3 (IN_W = %d, OUT_W = %d, G = %d): %ld values, %ld saturated, carries set a group:",
                in_w, out_w, g, cases, saturated);
    for (int k = 0; k < groups; k++) {
        std::printf(" %ld", carried[k]);
        every_group = every_group && carried[k] > 0;
    }
    std::printf(", %ld mismatches\n", wrong);
    return wrong == 0 && every_group && saturated > 0 ? 0 : 1;
}
