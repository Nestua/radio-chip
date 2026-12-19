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

namespace {

struct Step {
    uint8_t ui = 0, uio = 0;
    bool due = false;        // an output bit is due for this step
    int b1 = 0, b2 = -1;     // uo_out[1], and uo_out[2] (-1: not checked)
    std::string where;
};

constexpr uint8_t VALID = 1u << 2, BIT = 1u << 3, CTL = 1u << 4;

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
        std::cerr << "usage: sim_tt_probe <scrambler.txt> <conv_encoder.txt>\n";
        return 2;
    }
    std::vector<std::vector<std::string>> scr, conv;
    if (!read_lines(argv[1], scr, 3) || !read_lines(argv[2], conv, 3)) return 2;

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
    // A select of no block: the outputs stay low whatever the other pins do.
    for (int i = 0; i < 8; ++i) {
        steps.push_back({static_cast<uint8_t>(2 | VALID | BIT | CTL), 0x7f, false, 0, -1,
                         "no block"});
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
        bool bad = valid != (s.due ? 1 : 0) || rest != 0;
        if (s.due) bad = bad || b1 != s.b1 || b2 != (s.b2 < 0 ? 0 : s.b2);
        if (s.where == "no block") bad = bad || dut.uo_out != 0;
        if (bad) {
            if (mismatches < 10) {
                std::fprintf(stderr, "%s: uo_out=%02x want valid=%d b1=%d b2=%d\n",
                             s.where.c_str(), dut.uo_out, s.due, s.b1, s.b2);
            }
            ++mismatches;
        }
        ++checked;
    }
    std::printf("tt_probe G3: %zu scrambler + %zu encoder vectors, %ld bits, %ld steps, "
                "%ld mismatches\n",
                scr.size(), conv.size(), bits, checked, mismatches);
    if (bits == 0) {
        std::cerr << "no vectors read — refusing to pass an empty gate\n";
        return 1;
    }
    return mismatches == 0 ? 0 : 1;
}
