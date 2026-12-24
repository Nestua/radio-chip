"""e022 item 6: two and four receive antennas combined, on e021's and item 3's waveforms.

Every antenna hears the same frame through its own draw of the channel (the TDL's fading and
the phase of its line of sight; the mean power is the same) with its own noise of the same N0,
and has its own genie LMMSE channel estimate. Per resource element the receiver combines
    x = sum(conj(h_k) y_k / v_k) / g,   g = sum(|h_k|^2 / v_k),   v_k = N0 + e_k
with e_k the variance of antenna k's estimate: the maximum-ratio combiner with the estimate's
error counted as noise. 1/g is the noise left for the demapper. With one antenna that is what
the harness's own LMMSE equaliser gives (`--check` compares them).

Es/N0 is per antenna: the mean received energy at ONE antenna over its N0. So in AWGN with a
known channel N antennas gain 10 log10 N (`--check` measures it).

NOT in it, and all of it takes from the gain: antennas that fade together (too close, or a
line of sight that dominates), antennas with unequal gain or in the airframe's shadow.

Everything else is e021's, imported from it, as in e022_he20.py.

Run:  .venv/bin/python -I experiments/e022_rx.py --check
      .venv/bin/python -I experiments/e022_rx.py [--profile quick|reference]
          [--only he10-ma] [--channels D100-600] [--antennas 2]
"""
import argparse
import json
import math
import pathlib
import sys
import time

import numpy as np
import sionna
import torch

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import e021_wifi_waveforms as e021                                    # noqa: E402
import e022_he20                                                      # noqa: E402
from harness.chain import OfdmLink, count_errors, symbol_average_ofdm_channel  # noqa: E402
from harness.sweep import (RESULTS_DIR, default_device, reference_esno, snr_at_fer,  # noqa: E402
                           snr_grid, sweep_kwargs, write_result)
from harness.waveform import MCS_TABLE                                # noqa: E402

NAME = "e022_rx"
WAVEFORMS = {**e021.WAVEFORMS, **e022_he20.WAVEFORMS}


class CombiningLink(OfdmLink):
    """OfdmLink with `antennas` receive antennas, combined per resource element."""

    def __init__(self, *args, antennas: int = 1, **kw):
        super().__init__(*args, **kw)
        self.antennas = antennas
        self.data = torch.nonzero(~self.rg.pilot_pattern.mask[0, 0].reshape(-1).bool()).reshape(-1).to(self.device)

    def estimate(self, y_f, h_t, no):
        if self.estimator_kind != "perfect":
            return self.estimator(y_f, no)
        if h_t is None:
            h = torch.ones([y_f.shape[0], 1, 1, 1, 1, self.num.num_ofdm_symbols, self.num.num_effective_subcarriers],
                           dtype=y_f.dtype, device=self.device)
        else:
            h = self.remove_nulled(symbol_average_ofdm_channel(h_t, self.rg, self.l_min))
        return h, torch.zeros(h.shape, dtype=no.dtype, device=self.device)

    def run(self, batch: int, esno_db: float) -> dict:
        no = torch.tensor(10 ** (-esno_db / 10), device=self.device)
        p = self.plan
        b = self.source([batch, p.num_codewords, p.k])
        x_t = self.transmit(b)
        u, g = 0.0, 0.0
        for _ in range(self.antennas):
            y, h_t = self.propagate(x_t, no)
            y_f = self.demodulator(y)
            h, err = self.estimate(y_f, h_t, no)
            y_d = self.remove_nulled(y_f).reshape(batch, -1)[:, self.data]
            h_d = h.reshape(batch, -1)[:, self.data]
            v = no + err.reshape(batch, -1)[:, self.data]
            u = u + h_d.conj() * y_d / v
            g = g + h_d.abs() ** 2 / v
        llr = self.demapper((u / g).reshape(batch, 1, 1, -1), (1 / g).reshape(batch, 1, 1, -1))
        llr = llr.reshape(batch, -1)[:, self.inv_perm][:, : p.num_codewords * p.n].reshape(batch, p.num_codewords, p.n)
        return count_errors(b, self.decoder(llr))


def channel_args(cname):
    return dict(e021.CHANNELS[cname], carrier_hz=5.8e9) if cname != "awgn" else e021.CHANNELS[cname]


def check(dev):
    """One antenna against the harness, frame for frame; N antennas against 10 log10 N."""
    num, _ = WAVEFORMS["he10-ma"]
    mcs = next(m for m in MCS_TABLE if m.name == e021.MCS_NAMES[1])
    ok = True
    for cname, esno in (("awgn", reference_esno(mcs.name) - 0.1), ("D100-600", reference_esno(mcs.name) + 4.0),
                        ("C300-600", reference_esno(mcs.name) + 6.0)):
        got = []
        for link in (OfdmLink(num, mcs, device=dev, estimator="lmmse", compile=False, **channel_args(cname)),
                     CombiningLink(num, mcs, device=dev, estimator="lmmse", compile=False, **channel_args(cname))):
            sionna.phy.config.seed = 1
            torch.manual_seed(1)
            np.random.seed(1)
            got.append(link.run(200, esno))
        # Rounding differs between the two ways to the same numbers: a few bits, no more.
        same = got[0]["frame_errors"] == got[1]["frame_errors"] and 0 < got[0]["frame_errors"]
        ok &= same
        print(f"one antenna, {cname}: harness {got[0]}\n{'':>{17 + len(cname)}}  here {got[1]}  {'same' if same else 'DIFFERENT'}")
    at = {}
    for n in (1, 2, 4):
        link = CombiningLink(num, mcs, device=dev, estimator="perfect", compile=False, antennas=n, channel="awgn")
        sionna.phy.config.seed = 1
        start = reference_esno(mcs.name) - 1.0 - 10 * math.log10(n)
        at[n] = snr_at_fer(e021.sweep_to(link, np.arange(start, start + 4, 0.25), sweep_kwargs("reference"), 0.1), 0.1)
    for n in (2, 4):
        gain, theory = at[1] - at[n], 10 * math.log10(n)
        ok &= abs(gain - theory) < 0.1
        print(f"AWGN, known channel, {n} antennas: gain {gain:.2f} dB at FER 10 %, theory {theory:.2f}")
    print("check", "passed" if ok else "FAILED")
    sys.exit(0 if ok else 1)


def summary(results):
    print("C/N0 per antenna at FER 1 %, dB-Hz; in brackets the gain over one antenna, dB")
    for key in sorted(results, key=lambda k: (k.split("|")[0], k.split("|")[1], results[k]["antennas"])):
        r = results[key]
        cells = []
        for m in e021.MCS_NAMES:
            v = r["curves"].get(m, {}).get("cn0_dbhz_at_fer1")
            one = results.get(f"{r['waveform']}|{r['channel']}|1", {}).get("curves", {}).get(m, {}).get("cn0_dbhz_at_fer1")
            gain = f" ({one - v:+.1f})" if v is not None and one is not None and r["antennas"] > 1 else ""
            cells.append(("n/a" if v is None else f"{v:.1f}") + gain)
        print(f"{r['waveform']:<14}{r['channel']:<11}{r['antennas']}  " + "  ".join(f"{c:<14}" for c in cells))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--profile", choices=("quick", "reference"), default="quick")
    ap.add_argument("--only", default="he10-ma,he20-gi16-ma,a20")
    ap.add_argument("--channels", default=",".join(e021.CHANNELS))
    ap.add_argument("--antennas", default="2,4")
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    dev = default_device()
    if args.check:
        check(dev)
    t0 = time.time()
    results = {}
    for wname in args.only.split(","):
        num, pre = WAVEFORMS[wname]
        for cname in args.channels.split(","):
            for n in map(int, args.antennas.split(",")):
                key = f"{wname}|{cname}|{n}"
                results[key] = {"waveform": wname, "channel": cname, "antennas": n, "numerology": num.as_dict(),
                                "preamble_s": pre, "cn0_offset_db": e021.cn0_offset_db(num), "curves": {}}
                for mcs in (m for m in MCS_TABLE if m.name in e021.MCS_NAMES):
                    print(f"{key} {mcs.name}", flush=True)
                    link = CombiningLink(num, mcs, device=dev, estimator="lmmse", compile=False, antennas=n,
                                         **channel_args(cname))
                    sionna.phy.config.seed = 1
                    start = reference_esno(mcs.name) - 1.5 - 10 * math.log10(n)
                    pts = e021.sweep_to(link, snr_grid(start, e021.SPAN_DB, args.profile), sweep_kwargs(args.profile))
                    s1 = snr_at_fer(pts, 0.01)
                    results[key]["curves"][mcs.name] = {
                        "points": pts, "esno_db_at_fer10": snr_at_fer(pts, 0.10), "esno_db_at_fer1": s1,
                        "net_rate_bps": e021.net_rate_bps(num, mcs, pre),
                        "cn0_dbhz_at_fer1": None if s1 is None else s1 + e021.cn0_offset_db(num)}
    tag = "" if args.profile == "reference" else ".quick"
    part = "." + ".".join(a.replace(",", "+") for a in (args.only, args.channels, args.antennas))
    out = write_result(f"{NAME}{tag}{part}", {"profile": args.profile, "device": dev, "threads": torch.get_num_threads(),
                                              "seconds": round(time.time() - t0), "configs": results})
    print(f"\nwrote {out}")
    summary(results)


if __name__ == "__main__":
    if "--summary" in sys.argv:
        merged = {}
        # One antenna is e021's and item 3's own runs: the same link (`--check`), seeds and grid.
        for f in [*RESULTS_DIR.glob("e021_wifi_waveforms.*.json"), *RESULTS_DIR.glob("e022_he20.*.json")]:
            if ".quick." not in f.name:
                for k, r in json.loads(f.read_text())["configs"].items():
                    merged[f"{k}|1"] = {**r, "antennas": 1}
        for f in sorted(RESULTS_DIR.glob(f"{NAME}.*.json")):
            if ".quick." not in f.name:
                merged.update(json.loads(f.read_text())["configs"])
        done = {k.rsplit("|", 1)[0] for k, r in merged.items() if r["antennas"] > 1}
        summary({k: r for k, r in merged.items() if k.rsplit("|", 1)[0] in done})
    else:
        main()
