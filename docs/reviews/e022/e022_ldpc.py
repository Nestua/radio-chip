"""e022 item 5, the 5G side: the frame error rate of e021's 5G NR LDPC frames on BPSK/AWGN,
beside 802.11n's LDPC at the same frame sizes (radio-chip `ldpcframe`, Rust).

Each case is e021's plan for one waveform and rate (harness.waveform.plan_codewords): K
information bits in num_codewords codewords of (k, n), a frame wrong if any codeword is.
Decoded by LDPC5GDecoder as e021's OfdmLink builds it (20 iterations, Sionna's default
check rule, hard decisions). SNR is Es/N0 of a BPSK symbol (one coded bit), dB, as in
`ldpcframe`.

The anchor: 802.11n's (1944, 1/2) code, its H from radio-chip (`ldpcframe checks`), the
all-zero codeword (BP is symmetric), Sionna's LDPCBPDecoder with 20 iterations: against
`ldpcframe anchor` (radio-chip's sum-product decoder, flooding, 20 iterations) it shows
whether the two decoders are the same decoder, which the comparison needs.

Run:  .venv/bin/python -I experiments/e022_ldpc.py --case anchor --h h1944.json
      .venv/bin/python -I experiments/e022_ldpc.py --case n10-p3:qpsk-1/2
"""
import argparse
import json
import pathlib
import sys

import numpy as np
import scipy.sparse as sp
import sionna
import torch
from sionna.phy.channel import AWGN
from sionna.phy.fec.ldpc import LDPC5GDecoder, LDPC5GEncoder, LDPCBPDecoder
from sionna.phy.mapping import BinarySource, Demapper, Mapper

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import e021_wifi_waveforms as e021                                    # noqa: E402
from harness.waveform import MCS_TABLE, plan_codewords               # noqa: E402

ITER = 20


def bpsk(device):
    return Mapper("pam", 1, device=device), Demapper("app", "pam", 1, device=device), AWGN(device=device)


def sweep(run_batch, grid, max_frames, min_errors, batch):
    for snr in grid:
        f = e = 0
        while f < max_frames and e < min_errors:
            e += run_batch(batch, float(snr))
            f += batch
        print(f"  Es/N0 {snr:6.2f} dB  FER {e / f:.4f}  errors {e:5d}  frames {f:7d}", flush=True)
        if e * 1000 < f * 3:
            break


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--case", required=True)
    ap.add_argument("--h", default="h1944.json")
    ap.add_argument("--grid", default="-3,3,0.25")
    ap.add_argument("--max-frames", type=int, default=5000)
    ap.add_argument("--min-errors", type=int, default=100)
    args = ap.parse_args()
    dev = "cpu"
    torch.manual_seed(1)
    sionna.phy.config.seed = 1
    a, b, s = (float(x) for x in args.grid.split(","))
    grid = np.arange(a, b + s / 2, s)
    mapper, demapper, awgn = bpsk(dev)

    if args.case == "anchor":
        h = json.loads(pathlib.Path(args.h).read_text())
        rows = [r for r in h["checks"]]
        pcm = sp.csr_matrix((np.ones(sum(len(r) for r in rows)),
                             (np.repeat(np.arange(len(rows)), [len(r) for r in rows]),
                              np.concatenate(rows))), shape=(len(rows), h["n"]))
        dec = LDPCBPDecoder(pcm, num_iter=ITER, hard_out=True, device=dev)
        n = h["n"]
        print(f"# anchor: 802.11n (1944, 1/2) from radio-chip, all-zero codeword, LDPCBPDecoder {ITER} it")

        def run(batch, snr):
            c = torch.zeros(batch, n, device=dev)
            no = torch.tensor(10 ** (-snr / 10), device=dev)
            llr = demapper(awgn(mapper(c), no), no)
            return int((dec(llr) != 0).any(dim=-1).sum())
        sweep(run, grid, 20000, 200, 500)
        return

    wname, mname = args.case.split(":")
    num, _ = e021.WAVEFORMS[wname]
    mcs = next(m for m in MCS_TABLE if m.name == mname)
    plan = plan_codewords(num, mcs)
    enc = LDPC5GEncoder(plan.k, plan.n, device=dev)
    dec = LDPC5GDecoder(enc, num_iter=ITER, hard_out=True, device=dev)
    src = BinarySource(device=dev)
    print(f"# 5G NR: {wname} {mname}: K {plan.num_codewords * plan.k} in {plan.num_codewords} x ({plan.k}, {plan.n}), "
          f"C {num.num_data_res * mcs.bits_per_symbol}; LDPC5GDecoder {ITER} it")

    def run(batch, snr):
        bits = src([batch, plan.num_codewords, plan.k])
        no = torch.tensor(10 ** (-snr / 10), device=dev)
        c = enc(bits)
        llr = demapper(awgn(mapper(c.reshape(batch, -1)), no), no).reshape(c.shape)
        return int((dec(llr) != bits).any(dim=-1).any(dim=-1).sum())
    sweep(run, grid, args.max_frames, args.min_errors, 100)


if __name__ == "__main__":
    main()
