"""e022 item 2: every waveform of e021 with a receiver that is not told the line of
sight's Doppler shift, without and with common phase tracking.

e021's genie LMMSE takes Sionna's TDL time covariance, whose line-of-sight term
P_LoS * exp(j nu dt (u - v) cos a_LoS) gives the estimator the exact frequency of the
specular path's rotation (0.7 f_D): a genie frequency tracker. A product receiver does
not have it. Here the prior's LoS term is made static (a_LoS = pi/2: cos = 0), the
diffuse part's J0 statistics (the Doppler spread) are kept, and two receivers run:

  blind        the static-LoS prior, no tracking
  blind-track  the same, with common phase error correction before the estimate
               (harness OfdmLink.derotate): "symbol" (each symbol's phase from its own
               pilots, 802.11 style) where the waveform has continual pilot tones,
               "linear" (one phase ramp per frame fitted to the block pilots) where it
               has none (n10)

Everything else is e021's (waveforms, code, frames, channels at 5.8 GHz, the stop rule),
imported from it. Fading channels with a line of sight only (TDL-D): on TDL-C the
prior has no LoS term and blind is e021's receiver.

Run:  .venv/bin/python -I experiments/e022_track.py [--profile quick|reference]
          [--only n10-p2,a20] [--channels D100-600] [--rx blind,blind-track]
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
from harness.chain import GenieLmmseEstimator, OfdmLink               # noqa: E402
from harness.sweep import (RESULTS_DIR, default_device, reference_esno, snr_at_fer,  # noqa: E402
                           snr_grid, sweep_kwargs, write_result)
from harness.waveform import MCS_TABLE                                # noqa: E402
from sionna.phy.ofdm import tdl_freq_cov_mat, tdl_time_cov_mat        # noqa: E402

NAME = "e022_track"
CHANNELS = {k: v for k, v in e021.CHANNELS.items() if k in ("D100-600", "D100-2000")}
RECEIVERS = ("blind", "blind-track")
SPEED_OF_LIGHT = 299_792_458.0


def priors(link: OfdmLink, num, kw: dict, los_angle: float):
    """The estimator's covariances as OfdmLink builds them, with the LoS angle given."""
    speed = kw["doppler_hz"] * SPEED_OF_LIGHT / kw["carrier_hz"]
    cov_t = tdl_time_cov_mat(kw["tdl_model"], speed, kw["carrier_hz"], num.symbol_duration_s,
                             num.num_ofdm_symbols, los_angle_of_arrival=los_angle, device=link.device)
    cov_f = tdl_freq_cov_mat(kw["tdl_model"], num.subcarrier_spacing_hz, num.fft_size,
                             kw["delay_spread_s"], device=link.device)
    eff = torch.as_tensor(link.rg.effective_subcarrier_ind, device=cov_f.device)
    return cov_t, cov_f[eff][:, eff]


def make_link(num, mcs, kw: dict, rx: str, dev: str) -> OfdmLink:
    track = None
    if rx == "blind-track":
        track = "symbol" if num.continual_pilot_subcarriers else "linear"
    link = OfdmLink(num, mcs, device=dev, estimator="lmmse", compile=False, phase_track=track, **kw)
    # Check of the rebuild: with the default angle it must give OfdmLink's own filter.
    cov_t, cov_f = priors(link, num, kw, float(np.arccos(0.7)))
    ref = GenieLmmseEstimator(link.rg, cov_t, cov_f, dev)
    w_ref, w_own = ref.filters(0.1)[0], link.estimator.filters(0.1)[0]
    assert torch.allclose(w_ref, w_own, atol=1e-5), "the prior's rebuild differs from OfdmLink's"
    # The blind prior: the line of sight static.
    cov_t, cov_f = priors(link, num, kw, math.pi / 2)
    link.estimator = GenieLmmseEstimator(link.rg, cov_t, cov_f, dev)
    if track:
        link.block_estimator = GenieLmmseEstimator(link.rg, cov_t, cov_f, dev,
                                                   use_symbols=num.pilot_ofdm_symbols)
    link.e022_track = track
    return link


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--profile", choices=("quick", "reference"), default="quick")
    ap.add_argument("--only", default=",".join(e021.WAVEFORMS))
    ap.add_argument("--channels", default=",".join(CHANNELS))
    ap.add_argument("--rx", default=",".join(RECEIVERS))
    args = ap.parse_args()
    dev = default_device()
    mcs_list = [m for m in MCS_TABLE if m.name in e021.MCS_NAMES]
    t0 = time.time()
    results = {}
    for rx in args.rx.split(","):
        for wname in args.only.split(","):
            num, pre = e021.WAVEFORMS[wname]
            for cname in args.channels.split(","):
                key = f"{rx}|{wname}|{cname}"
                results[key] = {"receiver": rx, "waveform": wname, "channel": cname, "numerology": num.as_dict(),
                                "preamble_s": pre, "cn0_offset_db": e021.cn0_offset_db(num), "curves": {}}
                for mcs in mcs_list:
                    rate = e021.net_rate_bps(num, mcs, pre)
                    kw = dict(CHANNELS[cname], carrier_hz=5.8e9)
                    link = make_link(num, mcs, kw, rx, dev)
                    results[key]["phase_track"] = link.e022_track
                    print(f"{key} {mcs.name} track={link.e022_track} net {rate / 1e6:.2f} Mbit/s", flush=True)
                    sionna.phy.config.seed = 1
                    start = reference_esno(mcs.name) - 1.5
                    pts = e021.sweep_to(link, snr_grid(start, e021.SPAN_DB, args.profile), sweep_kwargs(args.profile))
                    c = {"points": pts, "esno_db_at_fer10": snr_at_fer(pts, 0.10),
                         "esno_db_at_fer1": snr_at_fer(pts, 0.01)}
                    s1 = c["esno_db_at_fer1"]
                    c.update(net_rate_bps=rate,
                             cn0_dbhz_at_fer1=None if s1 is None else s1 + e021.cn0_offset_db(num))
                    results[key]["curves"][mcs.name] = c
    tag = "" if args.profile == "reference" else ".quick"
    part = "." + "+".join(args.rx.split(",")) + "." + args.only.replace(",", "+") + "." + \
        args.channels.replace(",", "+")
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
