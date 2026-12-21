"""e022 item 4: 802.11bd's NGV PPDU at 10 MHz, with and without midambles, beside e021's
10 MHz waveforms (a10, he10).

The numerology is IEEE 802.11bd-2022's for CBW10 (Table 32-6; §32.3.9.7; §32.3.9.9):
64-point FFT at 10 MHz (156.25 kHz tones), 8 us symbols with the 1.6 us guard (CP 16),
56 tones (-28..28 without DC: NSD 52, NSP 4) with continual pilots at -22, -8, 8, 22.
One NGV-LTF (the 2x format, 8 us) at the start of the grid; the midamble variants repeat it
every M = 16, 8 or 4 data symbols (preamble NGV-LTF, M data symbols, midamble, ...).
Frames of 50 symbols (400 us, as e021's a10). The preamble before the grid is
L-STF, L-LTF, L-SIG, RL-SIG, NGV-SIG, RNGV-SIG and NGV-STF: 16+16+8+8+8+8+8 = 72 us.

Everything else is e021's, imported from it, as in e022_he20.py: the 5G LDPC code (not
802.11's; item 5 measured that apart), the genie LMMSE receiver, the channels at 5.8 GHz,
the stop rule. The pilots' polarity sequence and the midambles' randomisation (32-30, p_n)
are not modelled: neither changes what the genie receiver sees.

Run:  .venv/bin/python -I experiments/e022_bd.py [--profile quick|reference]
          [--only bd10] [--channels D100-600]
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
from harness.waveform import MCS_TABLE, Numerology                    # noqa: E402

NAME = "e022_bd"
SYMBOLS = 50
# Tones -28..28 without DC in a 64-point FFT: 4 guard tones below, 3 above.
BD10 = Numerology(name="bd10", bandwidth_hz=10e6, fft_size=64, cp_len=16, num_guard=(4, 3), dc_null=True,
                  num_ofdm_symbols=SYMBOLS, pilot_ofdm_symbols=(0,),
                  continual_pilot_subcarriers=e021.eff_index((-22, -8, 8, 22), 4, 64))


def midambles(m: int) -> tuple[int, ...]:
    """NGV-LTF positions in the grid: the preamble's at 0, then one after every m data symbols."""
    return tuple(range(0, SYMBOLS, m + 1))


WAVEFORMS = {"bd10": (BD10, 72e-6)}
for _m in (16, 8, 4):
    WAVEFORMS[f"bd10-ma{_m}"] = (dataclasses.replace(BD10, name=f"bd10-ma{_m}", pilot_ofdm_symbols=midambles(_m)),
                                 72e-6)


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
        assert num.num_effective_subcarriers == 56, (wname, num.num_effective_subcarriers)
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
