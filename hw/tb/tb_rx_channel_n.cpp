// G3 gate for the channel block over NCH chains (hw/rtl/rx_channel_n.sv with its slices
// hw/rtl/rx_chan_slice.sv and hw/rtl/div_serial.sv, harness hw/tb/channel_chain_n.sv, built for
// NCH = 2, 4, 8): replays the lines of hw/vectors/rx_channel_n.txt with N = NCH and requires,
// for every packet, the model's (radio_phy::rx_ofdm_fixed::link_from_bins,
// link_tracker_constants, soft_scale; ADR 0013 decision 4):
//   - shift, Σg and its bit length with chan_valid, exactly CHAN edges after the edge that took
//     T2's last used bin (as one chain: the slices add no edge);
//   - each transceiver's four pilot gains (pilot_g) from chan_valid;
//   - BPSK's scale, the two coefficients and the variance, each exactly at its edge; over T > 1
//     transceivers the constants of link_float's form (R0-17 gate 3b), quotients 1 to 3 then
//     6T edges later than at T = 1;
//   - the scale of every modulation on request, REQ_EXTRA + its quotient bits edges after it;
//   - each chain's Hs and g of the 52 used bins read back through the stores' ports.
// Two passes over the packets: (1) the bins back to back in fft64's order (bit-reversed), T2
// right behind T1; (2) random gaps and random orders within each window, a drop in T1, T2 or
// the second pass one packet in five (random bins during it) and the packet replayed. The
// unused bins carry the vectors' values (the block must ignore them). Registers start from
// random values. Every wait is bounded. Exit code 0 = passed.

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <sstream>
#include <string>
#include <type_traits>
#include <vector>

#include "Vchannel_chain_n.h"
#include "verilated.h"

#ifndef NCH
#error "NCH must be defined"
#endif

namespace {

constexpr int N = 64;
constexpr long CHAN = 63;
constexpr long Q_AT[4] = {21, 37, 53, 67};
constexpr int SCALE_Q[4] = {18, 18, 19, 20};
constexpr long REQ_EXTRA = 3;
constexpr long WAIT = 400;
constexpr int W_BITS = 16, HS_BITS = 18, GW = 15;

struct Packet {
    int n = 0, t = 0;
    int map[8]{};
    int t1[8][N][2]{}, t2[8][N][2]{};
    long shift = 0, nb = 0, gsum = 0, q[4]{}, outer = 0, inner = 0, var = 0;
    long hs[8][N][2]{}, g[N]{}, pg[8][4]{};
};

bool used(int b) { return (b >= 1 && b <= 26) || (b >= 38 && b <= 63); }

int rev6(int x) {
    int r = 0;
    for (int b = 0; b < 6; ++b) r |= ((x >> b) & 1) << (5 - b);
    return r;
}

bool parse(const std::string& path, std::vector<Packet>& out) {
    std::ifstream f(path);
    if (!f) return false;
    std::string line;
    while (std::getline(f, line)) {
        if (line.empty() || line[0] == '#') continue;
        for (char& c : line)
            if (c == ',') c = ' ';
        std::istringstream s(line);
        Packet p;
        s >> p.n >> p.t;
        if (p.n != NCH) continue;
        for (int i = 0; i < p.n; ++i) s >> p.map[i];
        for (int i = 0; i < p.n; ++i) {
            for (auto& v : p.t1[i]) s >> v[0] >> v[1];
            for (auto& v : p.t2[i]) s >> v[0] >> v[1];
        }
        s >> p.shift >> p.nb >> p.gsum >> p.q[0] >> p.q[1] >> p.q[2] >> p.q[3] >> p.outer >>
            p.inner >> p.var;
        for (int i = 0; i < p.n; ++i)
            for (auto& v : p.hs[i]) s >> v[0] >> v[1];
        for (auto& v : p.g) s >> v;
        for (int t = 0; t < p.t; ++t)
            for (auto& v : p.pg[t]) s >> v;
        if (!s) return false;
        out.push_back(p);
    }
    return !out.empty();
}

long sext(long v, int bits) {
    const long m = 1L << (bits - 1);
    v &= (1L << bits) - 1;
    return (v ^ m) - m;
}

// Bit access on a port: an integer up to 64 bits, a word array (VlWide) above.
template <class T, typename std::enable_if<std::is_integral<T>::value, int>::type = 0>
void put(T& port, int lsb, int w, uint64_t x) {
    const uint64_t m = (w == 64 ? ~0ULL : ((1ULL << w) - 1)) << lsb;
    port = static_cast<T>((static_cast<uint64_t>(port) & ~m) | ((x << lsb) & m));
}

template <std::size_t W>
void put(VlWide<W>& port, int lsb, int w, uint64_t x) {
    for (int b = 0; b < w; ++b) {
        const int k = lsb + b;
        uint32_t word = port[k / 32];
        word = (word & ~(1u << (k % 32))) | (static_cast<uint32_t>((x >> b) & 1) << (k % 32));
        port[k / 32] = word;
    }
}

template <class T, typename std::enable_if<std::is_integral<T>::value, int>::type = 0>
uint64_t get(const T& port, int lsb, int w) {
    return (static_cast<uint64_t>(port) >> lsb) & (w == 64 ? ~0ULL : ((1ULL << w) - 1));
}

template <std::size_t W>
uint64_t get(const VlWide<W>& port, int lsb, int w) {
    uint64_t x = 0;
    for (int b = 0; b < w; ++b) {
        const int k = lsb + b;
        x |= static_cast<uint64_t>((port[k / 32] >> (k % 32)) & 1) << b;
    }
    return x;
}

struct Gate {
    Vchannel_chain_n dut;
    std::vector<Packet> pk;
    long edge = 0, mismatches = 0, packets = 0, quotients = 0, requests = 0, drops = 0,
         words = 0, pilots = 0;
    unsigned lcg = 0xC4A8;
    bool chan = false, q = false;
    int qjob = 0;
    long qval = 0;

    unsigned rnd() {
        lcg = lcg * 1103515245u + 12345u;
        return (lcg >> 16) & 0x7fff;
    }

    void fail(const std::string& what) {
        if (mismatches < 20) std::fprintf(stderr, "edge %ld: %s\n", edge, what.c_str());
        ++mismatches;
    }

    void idle_inputs() {
        dut.bin_valid = 0;
        dut.scale_req = 0;
        dut.hs_re = 0;
        dut.g_re = 0;
        dut.drop = 0;
    }

    void tick() {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
        ++edge;
        chan = dut.chan_valid;
        q = dut.q_valid;
        qjob = dut.q_job;
        qval = static_cast<long>(dut.q_value);
    }

    void bin(const Packet& p, bool t2, int b) {
        dut.bin_valid = 1;
        dut.bin_t2 = t2;
        dut.bin_idx = b;
        for (int i = 0; i < NCH; ++i) {
            const int* v = t2 ? p.t2[i][b] : p.t1[i][b];
            put(dut.bin_re, i * W_BITS, W_BITS, static_cast<uint64_t>(v[0]));
            put(dut.bin_im, i * W_BITS, W_BITS, static_cast<uint64_t>(v[1]));
        }
    }

    void random_bins() {
        dut.bin_t2 = rnd() % 2;
        dut.bin_idx = rnd() % 64;
        for (int i = 0; i < NCH; ++i) {
            put(dut.bin_re, i * W_BITS, W_BITS, rnd() * 3u);
            put(dut.bin_im, i * W_BITS, W_BITS, rnd() * 5u);
        }
    }

    // Feeds one window's 64 bins; `gaps` random idle clocks between them and a random order.
    // Returns false if a drop was made at `drop_at` (a bin count) in this window.
    bool window(const Packet& p, bool t2, bool gaps, int drop_at) {
        int order[N];
        for (int i = 0; i < N; ++i) order[i] = rev6(i);
        if (gaps)
            for (int i = N - 1; i > 0; --i) std::swap(order[i], order[rnd() % (i + 1)]);
        for (int i = 0; i < N; ++i) {
            if (i == drop_at) {
                idle_inputs();
                dut.drop = 1;
                random_bins();
                dut.bin_valid = rnd() & 1;
                tick();
                idle_inputs();
                ++drops;
                return false;
            }
            bin(p, t2, order[i]);
            tick();
            idle_inputs();
            if (gaps)
                for (unsigned k = rnd() % 4; k > 0; --k) tick();
        }
        return true;
    }

    // One packet, from its first bin to its stores read back.
    void packet(const Packet& p, bool gaps) {
        for (int i = 0; i < NCH; ++i) put(dut.xcvr, i * 3, 3, static_cast<uint64_t>(p.map[i]));
        // A drop one packet in five in pass 2: in T1, in T2, or in the second pass.
        if (gaps && rnd() % 5 == 0) {
            const unsigned where = rnd() % 3;
            if (where == 0) {
                window(p, false, true, static_cast<int>(rnd() % N));
            } else {
                window(p, false, true, -1);
                if (where == 1) {
                    window(p, true, true, static_cast<int>(rnd() % N));
                } else {
                    window(p, true, true, -1);
                    for (unsigned k = rnd() % 60; k > 0; --k) tick();
                    dut.drop = 1;
                    tick();
                    idle_inputs();
                    ++drops;
                }
            }
            for (unsigned k = rnd() % 5; k > 0; --k) tick();
        }
        window(p, false, gaps, -1);
        window(p, true, gaps, -1);
        // chan_valid's exact edge is pass 1's (exact_timing); here the outputs.
        long seen = -1;
        for (long k = 0; k < WAIT && seen < 0; ++k) {
            tick();
            if (chan) seen = edge;
        }
        if (seen < 0) {
            fail("no chan_valid");
            return;
        }
        check_chan(p);
        // The quotients 0 to 3, each at its edge after chan_valid.
        long qs[4] = {-1, -1, -1, -1}, qv[4] = {};
        for (long k = 0; k < WAIT; ++k) {
            tick();
            if (q && qjob < 4) {
                qs[qjob] = edge - seen;
                qv[qjob] = qval;
            }
            if (qs[3] >= 0) break;
        }
        const long want[4] = {p.q[0], p.outer, p.inner, p.var};
        for (int j = 0; j < 4; ++j) {
            // Over T > 1 the constants take six clocks a transceiver (phase A) and the outer
            // quotient waits for them: quotients 1 to 3 come 6T edges later than at T = 1.
            const long at = Q_AT[j] + (j > 0 && p.t > 1 ? 6L * p.t : 0L);
            if (qs[j] != at) fail("quotient " + std::to_string(j) + " at " + std::to_string(qs[j]));
            if (qv[j] != want[j])
                fail("quotient " + std::to_string(j) + " " + std::to_string(qv[j]) + " want " +
                     std::to_string(want[j]));
            ++quotients;
        }
        // Every modulation's scale on request.
        for (int m = 0; m < 4; ++m) {
            dut.scale_req = 1;
            dut.scale_mod = m;
            tick();
            idle_inputs();
            const long at = edge;
            long got = -1;
            for (long k = 0; k < WAIT && got < 0; ++k) {
                tick();
                if (q) {
                    got = edge - at;
                    if (qjob != 4 + m) fail("request job " + std::to_string(qjob));
                    if (qval != p.q[m])
                        fail("scale " + std::to_string(m) + " " + std::to_string(qval) + " want " +
                             std::to_string(p.q[m]));
                }
            }
            if (got != REQ_EXTRA + SCALE_Q[m]) fail("request at " + std::to_string(got));
            ++requests;
        }
        // The stores, every used bin.
        for (int b = 0; b < N; ++b) {
            if (!used(b)) continue;
            dut.hs_re = 1;
            dut.hs_raddr = b;
            dut.g_re = 1;
            dut.g_raddr = b;
            tick();
            idle_inputs();
            dut.eval();
            for (int i = 0; i < NCH; ++i) {
                const long re = sext(static_cast<long>(get(dut.hs_rdata_re, i * HS_BITS, HS_BITS)), HS_BITS);
                const long im = sext(static_cast<long>(get(dut.hs_rdata_im, i * HS_BITS, HS_BITS)), HS_BITS);
                if (re != p.hs[i][b][0] || im != p.hs[i][b][1])
                    fail("chain " + std::to_string(i) + " Hs bin " + std::to_string(b));
            }
            if (static_cast<long>(dut.g_rdata) != p.g[b]) fail("g bin " + std::to_string(b));
            ++words;
        }
        ++packets;
    }

    void check_chan(const Packet& p) {
        if (static_cast<long>(dut.shift) != p.shift)
            fail("shift " + std::to_string(dut.shift) + " want " + std::to_string(p.shift));
        if (static_cast<long>(dut.gsum) != p.gsum)
            fail("gsum " + std::to_string(dut.gsum) + " want " + std::to_string(p.gsum));
        if (static_cast<long>(dut.gsum_n) != p.nb) fail("gsum_n");
        for (int t = 0; t < p.t; ++t)
            for (int k = 0; k < 4; ++k) {
                const long v = static_cast<long>(get(dut.pilot_g, (t * 4 + k) * GW, GW));
                if (v != p.pg[t][k])
                    fail("transceiver " + std::to_string(t) + " pilot " + std::to_string(k) + " " +
                         std::to_string(v) + " want " + std::to_string(p.pg[t][k]));
                ++pilots;
            }
    }

    // The exact edge of chan_valid, in pass 1 (bins back to back, T2's last used bin known).
    void exact_timing(const Packet& p) {
        for (int i = 0; i < NCH; ++i) put(dut.xcvr, i * 3, 3, static_cast<uint64_t>(p.map[i]));
        long last_used = -1;
        for (int w = 0; w < 2; ++w)
            for (int i = 0; i < N; ++i) {
                bin(p, w == 1, rev6(i));
                tick();
                if (w == 1 && used(rev6(i))) last_used = edge;
            }
        idle_inputs();
        long seen = -1;
        for (long k = 0; k < WAIT && seen < 0; ++k) {
            tick();
            if (chan) seen = edge;
        }
        if (seen - last_used != CHAN)
            fail("chan_valid " + std::to_string(seen - last_used) + " edges after the last bin");
        check_chan(p);
        for (long k = 0; k < WAIT && !(q && qjob == 3); ++k) tick();
        ++packets;
    }

    int run() {
        dut.rst_n = 0;
        idle_inputs();
        for (int k = 0; k < 4; ++k) tick();
        dut.rst_n = 1;
        tick();
        for (const auto& p : pk) exact_timing(p);
        for (const auto& p : pk) packet(p, false);
        for (const auto& p : pk) packet(p, true);
        std::printf(
            "rx_channel_n (NCH %d): %zu packets x 3 passes, %ld quotients, %ld requests, %ld "
            "pilot gains, %ld store words, %ld drops, %ld edges, %ld mismatches\n",
            NCH, pk.size(), quotients, requests, pilots, words, drops, edge, mismatches);
        std::puts(mismatches == 0 ? "PASS" : "FAIL");
        return mismatches == 0 ? 0 : 1;
    }
};

}  // namespace

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    Gate g;
    if (argc < 2 || !parse(argv[1], g.pk)) {
        std::fprintf(stderr, "cannot read vectors\n");
        return 2;
    }
    return g.run();
}
