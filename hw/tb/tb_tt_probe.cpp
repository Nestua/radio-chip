// G3 gate for the silicon probe's Tiny Tapeout harness (hw/asic/tt/tt_probe.sv, R0-14 (a)): the
// scrambler's and the convolutional encoder's golden vectors (hw/vectors/scrambler.txt,
// conv_encoder.txt) driven through the tile's pins only, as R0-14 (c) will drive a returned
// chip. Every output bit must match, out_valid must be low wherever no bit is due, and the
// latency is two cycles from the pins to the pins.
// Exit code 0 = gate passed; anything else = failed.
#include <cstdio>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

#include "Vtt_probe.h"
#include "verilated.h"
#ifdef TT_RING_SIM
#include "Vtt_probe___024root.h"
#endif

namespace {

struct Step {
    uint8_t ui = 0, uio = 0;
    bool due = false;        // an output bit is due for this step
    int b1 = 0, b2 = -1;     // uo_out[1], and uo_out[2] (-1: not checked)
    std::string where;
    int want = -1;           // if ≥ 0: the whole of uo_out, exactly (the CORDIC's views)
};

constexpr uint8_t VALID = 1u << 2, BIT = 1u << 3, CTL = 1u << 4;
// The CORDIC (select 2): its two 35-bit inputs shifted in a byte at a time, its angle read a
// byte at a time through the views on ui_in[6:5].
constexpr uint8_t SEL_CORDIC = 2, VIEW_LO = 1u << 5, VIEW_HI = 2u << 5;
constexpr int CORDIC_IN = 35, CORDIC_BYTES = 9, CORDIC_WAIT = 20;
// round_sat (select 4: ui_in[7] with ui_in[1:0] = 0): a 12-bit input shifted in as two bytes,
// its eight results (round_sat.txt's sets) read as 16-bit words, a byte at a time, through the
// views {ui_in[6:5], ui_in[3:2]} = 2·set + byte.
constexpr uint8_t SEL_ROUND = 1u << 7;
constexpr int ROUND_SETS = 8;
uint8_t round_view(int set, int byte) {
    const int v = 2 * set + byte;
    return static_cast<uint8_t>(((v >> 2) << 5) | ((v & 3) << 2));
}

void tick(Vtt_probe& dut) {
    dut.clk = 0;
    dut.eval();
    dut.clk = 1;
    dut.eval();
}

bool read_lines(const char* path, std::vector<std::vector<std::string>>& out, size_t n) {
    std::ifstream in(path);
    if (!in) {
        std::cerr << "cannot open " << path << "\n";
        return false;
    }
    std::string line;
    while (std::getline(in, line)) {
        if (line.empty() || line[0] == '#') continue;
        std::istringstream f(line);
        std::vector<std::string> v(n);
        for (auto& x : v) {
            if (!(f >> x)) {
                std::cerr << "malformed vector line: " << line << "\n";
                return false;
            }
        }
        out.push_back(v);
    }
    return true;
}

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    if (argc < 3) {
        std::cerr << "usage: sim_tt_probe <scrambler.txt> <conv_encoder.txt> <cordic.txt> "
                     "<round_sat.txt>\n";
        return 2;
    }
    std::vector<std::vector<std::string>> scr, conv, cor, rnd;
    if (argc < 5 || !read_lines(argv[1], scr, 3) || !read_lines(argv[2], conv, 3) ||
        !read_lines(argv[3], cor, 3) || !read_lines(argv[4], rnd, 1 + ROUND_SETS))
        return 2;

    // The whole session as pin steps: each block's vectors, an idle step between lines, and
    // two between blocks (the block select changes on the pins with nothing in flight).
    std::vector<Step> steps;
    const auto idle = [&](uint8_t sel, int n) {
        for (int i = 0; i < n; ++i) steps.push_back({sel, 0, false, 0, -1, "idle"});
    };
    long bits = 0;
    for (size_t k = 0; k < scr.size(); ++k) {
        const auto& v = scr[k];
        if (v[1].size() != v[2].size()) return 2;
        const uint8_t seed = static_cast<uint8_t>(std::stoul(v[0], nullptr, 16));
        steps.push_back({CTL, seed, false, 0, -1, "load"});
        for (size_t i = 0; i < v[1].size(); ++i) {
            const uint8_t b = v[1][i] == '1' ? BIT : 0;
            steps.push_back({static_cast<uint8_t>(VALID | b), 0, true, v[2][i] == '1', -1,
                             "scrambler seed " + v[0] + " bit " + std::to_string(i)});
            ++bits;
        }
        idle(0, 1);
    }
    idle(0, 2);
    for (size_t k = 0; k < conv.size(); ++k) {
        const auto& v = conv[k];
        if (v[0].size() != v[1].size() || v[0].size() != v[2].size()) return 2;
        steps.push_back({static_cast<uint8_t>(1 | CTL), 0, false, 0, -1, "clear"});
        for (size_t i = 0; i < v[0].size(); ++i) {
            const uint8_t b = v[0][i] == '1' ? BIT : 0;
            steps.push_back({static_cast<uint8_t>(1 | VALID | b), 0, true, v[1][i] == '1',
                             v[2][i] == '1',
                             "encoder line " + std::to_string(k) + " bit " + std::to_string(i)});
            bits += 2;
        }
        idle(1, 1);
    }
    idle(1, 2);
    // Back to back: the block changes on the pins on the step after a line's last bit, with that
    // bit still in flight (scrambler → encoder → scrambler, no idle step between).
    const auto scr_line = [&](const std::vector<std::string>& v, const std::string& tag) {
        steps.push_back({CTL, static_cast<uint8_t>(std::stoul(v[0], nullptr, 16)), false, 0, -1,
                         "load"});
        for (size_t i = 0; i < v[1].size(); ++i) {
            steps.push_back({static_cast<uint8_t>(VALID | (v[1][i] == '1' ? BIT : 0)), 0, true,
                             v[2][i] == '1', -1, tag + " bit " + std::to_string(i)});
            ++bits;
        }
    };
    const auto& cv = conv[conv.size() > 2 ? 2 : 0];
    scr_line(scr[0], "back to back: scrambler");
    steps.push_back({static_cast<uint8_t>(1 | CTL), 0, false, 0, -1, "clear"});
    for (size_t i = 0; i < cv[0].size(); ++i) {
        steps.push_back({static_cast<uint8_t>(1 | VALID | (cv[0][i] == '1' ? BIT : 0)), 0, true,
                         cv[1][i] == '1', cv[2][i] == '1',
                         "back to back: encoder bit " + std::to_string(i)});
        bits += 2;
    }
    scr_line(scr[scr.size() > 1 ? 1 : 0], "back to back: scrambler again");
    idle(0, 2);
    // The CORDIC: per vector, nine bytes shifted in ({re, im}, 35 bits each, most significant
    // byte first), a start, the status while busy and when done, then the angle's two bytes.
    long angles = 0;
    for (size_t k = 0; k < cor.size(); ++k) {
        const auto& v = cor[k];
        const __int128 re = std::stoll(v[0]), im = std::stoll(v[1]);
        const long angle = std::stol(v[2]);
        const unsigned __int128 mask = (static_cast<unsigned __int128>(1) << CORDIC_IN) - 1;
        const unsigned __int128 word =
            ((static_cast<unsigned __int128>(re) & mask) << CORDIC_IN) |
            (static_cast<unsigned __int128>(im) & mask);
        const std::string tag = "cordic " + v[0] + " " + v[1];
        for (int b = CORDIC_BYTES - 1; b >= 0; --b) {
            steps.push_back({static_cast<uint8_t>(SEL_CORDIC | CTL),
                             static_cast<uint8_t>(word >> (8 * b)), false, 0, -1, "shift"});
        }
        steps.push_back({static_cast<uint8_t>(SEL_CORDIC | VALID), 0, false, 0, -1, "start"});
        for (int w = 0; w < CORDIC_WAIT; ++w) {
            Step s{SEL_CORDIC, 0, false, 0, -1, tag + " wait " + std::to_string(w)};
            if (w == 0) s.want = 0x02;                 // busy, not done
            if (w == CORDIC_WAIT - 1) s.want = 0x01;   // done, not busy
            steps.push_back(s);
        }
        const unsigned a = static_cast<unsigned>(angle) & 0xffffu;
        Step lo{static_cast<uint8_t>(SEL_CORDIC | VIEW_LO), 0, false, 0, -1, tag + " angle lo"};
        lo.want = static_cast<int>(a & 0xffu);
        Step hi{static_cast<uint8_t>(SEL_CORDIC | VIEW_HI), 0, false, 0, -1, tag + " angle hi"};
        hi.want = static_cast<int>(a >> 8);
        steps.push_back(lo);
        steps.push_back(hi);
        bits += 16;
        ++angles;
    }
    // round_sat: per input, two bytes shifted in (the 12 bits in the low end of 16), then
    // each set's result as a 16-bit two's-complement word, low byte then high byte.
    long rounds = 0;
    for (size_t k = 0; k < rnd.size(); ++k) {
        const auto& v = rnd[k];
        const unsigned x = static_cast<unsigned>(std::stol(v[0])) & 0xfffu;
        steps.push_back({static_cast<uint8_t>(SEL_ROUND | CTL), static_cast<uint8_t>(x >> 8),
                         false, 0, -1, "shift"});
        steps.push_back({static_cast<uint8_t>(SEL_ROUND | CTL), static_cast<uint8_t>(x & 0xff),
                         false, 0, -1, "shift"});
        for (int set = 0; set < ROUND_SETS; ++set) {
            const unsigned y = static_cast<unsigned>(std::stol(v[1 + set])) & 0xffffu;
            for (int byte = 0; byte < 2; ++byte) {
                Step r{static_cast<uint8_t>(SEL_ROUND | round_view(set, byte)), 0, false, 0, -1,
                       "round_sat " + v[0] + " set " + std::to_string(set) + " byte " +
                           std::to_string(byte)};
                r.want = static_cast<int>(byte ? y >> 8 : y & 0xffu);
                steps.push_back(r);
            }
            bits += 16;
        }
        ++rounds;
    }
    idle(0, 2);
    // A select of no block: the outputs stay low whatever the other pins do.
    for (uint8_t sel : {uint8_t{3}, uint8_t{SEL_ROUND | 2}, uint8_t{SEL_ROUND | 3}}) {
        for (int i = 0; i < 8; ++i) {
            steps.push_back({static_cast<uint8_t>(sel | VALID | BIT | CTL | VIEW_HI), 0xff,
                             false, 0, -1, "no block"});
        }
    }
    idle(3, 2);

    Vtt_probe dut;
    dut.ena = 1;
    dut.rst_n = 0;
    dut.ui_in = 0;
    dut.uio_in = 0;
    tick(dut);
    tick(dut);
    dut.rst_n = 1;

    long mismatches = 0, checked = 0;
    // Step j's pins are set before edge j; its outputs are on the pins after edge j + 1.
    for (size_t j = 0; j <= steps.size(); ++j) {
        if (j < steps.size()) {
            dut.ui_in = steps[j].ui;
            dut.uio_in = steps[j].uio;
        } else {
            dut.ui_in = 0;
            dut.uio_in = 0;
        }
        tick(dut);
        if (dut.uio_oe != 0 || dut.uio_out != 0) {
            if (mismatches < 10) std::fprintf(stderr, "bidirectional pins driven\n");
            ++mismatches;
        }
        if (j == 0) continue;
        const Step& s = steps[j - 1];
        const int valid = dut.uo_out & 1, b1 = (dut.uo_out >> 1) & 1, b2 = (dut.uo_out >> 2) & 1;
        const int rest = dut.uo_out >> 3;
        // With no bit due a block's data outputs hold their last value: only out_valid and
        // the reserved pins are checked, except under a select of no block (all low).
        bool bad;
        if (s.want >= 0) {
            bad = dut.uo_out != s.want;
        } else if ((s.ui & 0x83) == SEL_CORDIC || (s.ui & 0x83) == SEL_ROUND) {
            bad = false;  // the CORDIC's status between the checked steps
        } else {
            bad = valid != (s.due ? 1 : 0) || rest != 0;
            if (s.due) bad = bad || b1 != s.b1 || b2 != (s.b2 < 0 ? 0 : s.b2);
            if (s.where == "no block") bad = bad || dut.uo_out != 0;
        }
        if (bad) {
            if (mismatches < 10) {
                std::fprintf(stderr, "%s: uo_out=%02x want valid=%d b1=%d b2=%d uo=%d\n",
                             s.where.c_str(), dut.uo_out, s.due, s.b1, s.b2, s.want);
            }
            ++mismatches;
        }
        ++checked;
    }
    long ring_counts = 0;
    // The ring oscillators (select 5). Their protocol through the pins with both rings off
    // (enables 00 and 11: status, start, busy, done, the views, a count of 0) runs on the RTL
    // and on a routed netlist. With the simulation model of ring_osc (RTL only, TT_RING_SIM)
    // the testbench also drives each ring's divided output, the short ring at a period of 8
    // cycles and the long one at 14, and the count must name the ring the enable chose
    // (2^16 / 8 = 8192 and 2^16 / 14 ≈ 4681 edges, ±1: the meter's exact count is ring_meter's
    // own gate). A netlist's rings are real cells: they cannot oscillate in Verilator.
    {
        long cyc = 0;
        const auto step = [&](uint8_t ui, uint8_t uio) {
#ifdef TT_RING_SIM
            dut.rootp->tt_um_nestua_radio_probe__DOT__u_probe__DOT__u_ring1__DOT__drive = (cyc / 4) & 1;
            dut.rootp->tt_um_nestua_radio_probe__DOT__u_probe__DOT__u_ring2__DOT__drive = (cyc / 7) & 1;
#endif
            dut.ui_in = ui;
            dut.uio_in = uio;
            tick(dut);
            ++cyc;
        };
        constexpr uint8_t SEL_RING = 0x81;  // {ui_in[7], ui_in[1:0]} = 5
        const auto expect = [&](bool ok, const char* what, int en, long got) {
            ++checked;
            if (!ok) {
                if (mismatches < 10)
                    std::fprintf(stderr, "ring enable %d: %s (got %ld)\n", en, what, got);
                ++mismatches;
            }
        };
        // Every other block has run, its control pin high with uio_in at 0xff under the
        // selects of no block: the rings' enable must still be 00, nothing busy or done.
        step(SEL_RING, 0);
        step(SEL_RING, 0);
        expect(dut.uo_out == 0, "status before any ring command", 0, dut.uo_out);
#ifdef TT_RING_SIM
        const int enables[] = {1, 2, 0, 3, 2, 1};
#else
        const int enables[] = {0, 3, 0};
#endif
        for (int en : enables) {
            step(SEL_RING | CTL, static_cast<uint8_t>(en));
            for (int i = 0; i < 4; ++i) step(SEL_RING, 0);
            step(SEL_RING | VALID, 0);
            step(SEL_RING, 0);
            step(SEL_RING, 0);
            expect((dut.uo_out & 0x0f) == ((en << 2) | 2), "status busy", en, dut.uo_out);
            // A load of the enable while the count runs is ignored: one window, one ring.
            step(SEL_RING | CTL, static_cast<uint8_t>(en ^ 3));
            for (long i = 0; i < (1L << 16) + 3; ++i) step(SEL_RING, 0);
            expect(dut.uo_out == ((en << 2) | 1), "status done", en, dut.uo_out);
            step(SEL_RING | VIEW_LO, 0);
            step(SEL_RING | VIEW_LO, 0);
            const long lo = dut.uo_out;
            step(SEL_RING | VIEW_HI, 0);
            step(SEL_RING | VIEW_HI, 0);
            const long count = (static_cast<long>(dut.uo_out) << 8) | lo;
            step(SEL_RING | VIEW_LO | VIEW_HI, 0);
            step(SEL_RING | VIEW_LO | VIEW_HI, 0);
            expect(dut.uo_out == 0, "view 3 not zero", en, dut.uo_out);
            const long want = en == 1 ? 8192 : en == 2 ? 4681 : 0;
            expect(std::labs(count - want) <= (want ? 1 : 0), "count", en, count);
            std::printf("tt_probe ring: enable %d count %ld (want %ld)\n", en, count, want);
            ++ring_counts;
        }
#ifdef TT_RING_SIM
        // A deselected tile (ena low) runs no ring: the short ring enabled, a count of 0.
        step(SEL_RING | CTL, 1);
        for (int i = 0; i < 4; ++i) step(SEL_RING, 0);
        dut.ena = 0;
        step(SEL_RING | VALID, 0);
        for (long i = 0; i < (1L << 16) + 6; ++i) step(SEL_RING, 0);
        step(SEL_RING | VIEW_LO, 0);
        step(SEL_RING | VIEW_LO, 0);
        const long lo0 = dut.uo_out;
        step(SEL_RING | VIEW_HI, 0);
        step(SEL_RING | VIEW_HI, 0);
        expect(((static_cast<long>(dut.uo_out) << 8) | lo0) == 0, "count with ena low", 1,
               (static_cast<long>(dut.uo_out) << 8) | lo0);
        dut.ena = 1;
        step(SEL_RING | CTL, 0);
        ++ring_counts;
#endif
    }
    std::printf("tt_probe G3: %zu scrambler + %zu encoder vectors, %ld CORDIC angles, %ld "
                "round_sat inputs, %ld ring counts, %ld bits, %ld steps, %ld mismatches\n",
                scr.size(), conv.size(), angles, rounds, ring_counts, bits, checked, mismatches);
    if (bits == 0) {
        std::cerr << "no vectors read — refusing to pass an empty gate\n";
        return 1;
    }
    return mismatches == 0 ? 0 : 1;
}
