"""e022 item 3: 802.11ax HE SU at its own 20 MHz clock, with the 1.6 and 3.2 us guard
intervals, beside e021's waveforms.

e021 had the HE numerology only at half clock (he10: 10 MHz, 39 kHz tones, 3.2 us of
guard in samples of 100 ns). At 20 MHz the tones are 78.125 kHz apart, a symbol is
12.8 us plus the guard: 1.6 us (CP 32) or 3.2 us (CP 64). The same 242-tone RU with its
8 continual pilots, one HE-LTF at the start, and the same 36 us of preamble e021 charged
he10 at 20 MHz (L-STF .. HE-STF). Frames of about 400 us as e021's: 28 symbols at
1.6 us, 25 at 3.2 us. A midamble variant of each (802.11ax's Doppler mode, periodicity
10: HE-LTFs at symbols 0, 11, 22).

Everything else is e021's, imported from it: the 5G LDPC code, the genie LMMSE receiver
(so the cells compare with e021's table directly), the channels at 5.8 GHz, the stop rule.

Run:  .venv/bin/python -I experiments/e022_he20.py [--profile quick|reference]
          [--only he20-gi16] [--channels D100-600]
"""
import argparse
import dataclasses
import json
import pathlib
import sys
import time

import sionna
import torch

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import e021_wifi_waveforms as e021                                    # noqa: E402
from harness.chain import OfdmLink                                    # noqa: E402
from harness.sweep import (RESULTS_DIR, default_device, reference_esno, snr_at_fer,  # noqa: E402
                           snr_grid, sweep_kwargs, write_result)
from harness.waveform import MCS_TABLE                                # noqa: E402

NAME = "e022_he20"
HE20 = dataclasses.replace(e021.HE10, name="he20-gi16", bandwidth_hz=20e6, cp_len=32, num_ofdm_symbols=28)
HE20_GI32 = dataclasses.replace(HE20, name="he20-gi32", cp_len=64, num_ofdm_symbols=25)
WAVEFORMS = {
    "he20-gi16": (HE20, 36e-6),
    "he20-gi16-ma": (dataclasses.replace(HE20, name="he20-gi16-ma", pilot_ofdm_symbols=(0, 11, 22)), 36e-6),
    "he20-gi32": (HE20_GI32, 36e-6),
    "he20-gi32-ma": (dataclasses.replace(HE20_GI32, name="he20-gi32-ma", pilot_ofdm_symbols=(0, 11, 22)), 36e-6),
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--profile", choices=("quick", "reference"), default="quick")
    ap.add_argument("--only", default=",".join(WAVEFORMS))
    ap.add_argument("--channels", default=",".join(e021.CHANNELS))
    args = ap.parse_args()
    dev = default_device()
    mcs_list = [m for m in MCS_TABLE if m.name in e021.MCS_NAMES]
    t0 = time.time()
    results = {}
    for wname in args.only.split(","):
        num, pre = WAVEFORMS[wname]
        assert num.num_effective_subcarriers == 242, wname
        for cname in args.channels.split(","):
            key = f"{wname}|{cname}"
            results[key] = {"waveform": wname, "channel": cname, "numerology": num.as_dict(), "preamble_s": pre,
                            "cn0_offset_db": e021.cn0_offset_db(num), "curves": {}}
            for mcs in mcs_list:
                rate = e021.net_rate_bps(num, mcs, pre)
                print(f"{key} {mcs.name}  frame {num.frame_duration_s * 1e6:.1f} us  net {rate / 1e6:.2f} Mbit/s",
                      flush=True)
                kw = dict(e021.CHANNELS[cname], carrier_hz=5.8e9) if cname != "awgn" else e021.CHANNELS[cname]
                link = OfdmLink(num, mcs, device=dev, estimator="lmmse", compile=False, **kw)
                sionna.phy.config.seed = 1
                start = reference_esno(mcs.name) - 1.5
                pts = e021.sweep_to(link, snr_grid(start, e021.SPAN_DB, args.profile), sweep_kwargs(args.profile))
                c = {"points": pts, "esno_db_at_fer10": snr_at_fer(pts, 0.10), "esno_db_at_fer1": snr_at_fer(pts, 0.01)}
                s1 = c["esno_db_at_fer1"]
                c.update(net_rate_bps=rate, cn0_dbhz_at_fer1=None if s1 is None else s1 + e021.cn0_offset_db(num))
                results[key]["curves"][mcs.name] = c
    tag = "" if args.profile == "reference" else ".quick"
    part = "." + args.only.replace(",", "+") + "." + args.channels.replace(",", "+")
    out = write_result(f"{NAME}{tag}{part}", {"profile": args.profile, "device": dev,
                                              "threads": torch.get_num_threads(),
                                              "seconds": round(time.time() - t0), "configs": results})
    print(f"\nwrote {out}")
    e021.summary(results)


if __name__ == "__main__":
    if "--summary" in sys.argv:
        merged = {}
        for f in sorted(RESULTS_DIR.glob(f"{NAME}.*.json")):
            if ".quick." not in f.name:
                merged.update(json.loads(f.read_text())["configs"])
        e021.summary(merged)
    else:
        main()
