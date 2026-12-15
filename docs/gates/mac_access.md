# Gate journal — the TDMA MAC's channel access (R0-18)

The block: the timing rules the TDMA profile's MAC keeps so that the equipment is frame-based
equipment (FBE) under the two harmonised standards ADR 0009 (decisions 7, 8) names. **A risk
point** (CLAUDE.md, non-negotiable 9: CE/RED): this journal records the clauses as read, and
the model that checks a schedule against them; what a test lab accepts is a separate reading.

## 2026-12-15 · G0 · R0-18: the clauses, the model's interface, the G1 plan

**Sources, as read** (the published PDFs from etsi.org, text extracted with `pdftotext`):
- **ETSI EN 301 893 V2.2.1 (2024-11)**, 5 GHz WAS/RLAN, clause 4.2.7.3.1 (FBE), 4.2.7.3.3 (SCS).
- **ETSI EN 300 328 V2.2.2 (2019-07)**, 2.4 GHz wideband, clause 4.3.2.6.3.2.2 (FBE),
  4.3.2.6.4 (SCS), 4.3.2.5.3 (MU of non-adaptive equipment).

**5 GHz, EN 301 893 §4.2.7.3.1** (the drone is the initiating device, ADR 0009 decision 8):
| Rule | Clause | Value |
|---|---|---|
| Fixed Frame Period (FFP) | .5 1) | 1 ms to 10 ms; transmissions start only at the beginning of an FFP; the FFP changes at most once every 200 ms |
| CCA | .5 2) | one observation slot of not less than 9 µs, immediately before the FFP's first transmission; occupied → no transmission in that FFP (SCS still allowed) |
| Gaps inside a COT | .5 2) | up to 18 µs without a new CCA; a longer gap needs a CCA in the slot immediately before the next transmission; gaps count in the COT |
| Channel Occupancy Time (COT) | .5 4) | ≤ 95 % of the FFP, followed by an idle period until the next FFP of at least 5 % of the COT, minimum 100 µs |
| Grant to a responding device | .5 3), .6 | within the current COT; the responder transmits without CCA if it starts ≤ 18 µs after the initiator's last transmission, otherwise after one CCA slot within the 27 µs before; its own gaps ≤ 18 µs; it ends with the COT |
| Energy detection threshold | .4 | −75 dBm/MHz for P_max ≤ 18 dBm; −80 + (23 − P_max) dBm/MHz between; −80 dBm/MHz for P_max ≥ 23 dBm; at the antenna connector, an absolute level |
| Response after a correct reception | .5 5) | management and control signalling without CCA, the sequence ≤ the maximum COT |
| SCS (§4.2.7.3.3.3) | — | in any 50 ms: at most 50 SCS transmissions, total under 2 500 µs |

**2.4 GHz, EN 300 328 §4.3.2.6.3.2.2** (the ground end's uplink, ADR 0009 decision 7):
| Rule | Clause item | Value |
|---|---|---|
| CCA | 1) | energy detect over an observation time of not less than 18 µs; clear → may transmit immediately |
| Occupied | 2) | no transmission on the channel during the next Frame Period (or non-adaptive mode, or SCS) |
| COT | 3) | 1 ms to 10 ms, then an idle period of at least 5 % of the COT used in that Frame Period (no 100 µs minimum here) |
| Response after a correct reception | 4) | management and control frames without CCA, the sequence ≤ the maximum COT |
| Threshold | 5) | TL ≤ −70 dBm/MHz for 20 dBm e.i.r.p., relaxed to −70 + 10·log10(100 mW / P_out) below it; corrected for the receive antenna's gain, not for beamforming gain |
| Unwanted CW during the test | 6), Table 10 | −35 dBm at 2 395 or 2 488,5 MHz |
| SCS (§4.3.2.6.4.2) | — | TxOn / (TxOn + TxOff) ≤ 10 % in any 50 ms |
| Non-adaptive instead (§4.3.2.5.3) | — | Medium Utilization ≤ 10 % |

**Differences from ADR 0009's wording, recorded here, not changed there.** ADR 0009 says
"a check of at least 18 µs" for 2.4 GHz and "at most 95 % occupied" for 5 GHz: both as read.
The 5 GHz gap limit inside a COT is 18 µs in V2.2.1 (not the 16 µs of 802.11's SIFS), and
the 5 GHz idle period has a 100 µs floor that the 2.4 GHz one does not. The two SCS limits
differ in kind: a count and a total at 5 GHz, a duty cycle at 2.4 GHz.

**Consequences for the TDMA profile's timing** (numbers for the design, not a lab's reading):
- At a 10 ms FFP the drone may occupy at most 9.5 ms (the 95 % rule binds: the idle left,
  500 µs, exceeds 5 % of 9.5 ms, 475 µs). At a 2 ms FFP: COT ≤ 1.9 ms, and the 100 µs floor
  binds (5 % of 1.9 ms is 95 µs); the 95 % rule leaves exactly 100 µs.
- The ground's replies inside the drone's COT (a grant, ≤ 18 µs turnaround without CCA) carry
  the uplink at 5.2 GHz only if the ground may transmit there (ADR 0009, note 1); at 2.4 GHz
  the ground is its own initiating device with an 18 µs CCA.
- An occupied channel costs the whole FFP: up to 10 ms of video (ADR 0009 decision 8).
- The receiver needs an energy detector calibrated in dBm/MHz at the antenna connector:
  −75 dBm/MHz is −62 dBm in 20 MHz, −65 dBm in 10 MHz.

**The model** (`crates/radio-mac`, new, after the founder's review of this G0): a pure
checker, no radio. Input: the band's rule set (as above, with P_max), a timeline of the
equipment's CCA results and transmissions (start, end, kind: data / response / SCS / grant
and the responder's), the FFP schedule; output: every violated rule with its clause and the
time. The TDMA MAC's scheduler, when it is written, is gated by running its timelines through
the checker.

**G1 plan.** The references are the clauses themselves, transcribed into the test (not
imported from the library), and the standards' Figures 5 (EN 301 893) and 2 (EN 300 328) as
timelines. For each numeric rule, two timelines one unit either side of the limit (a COT of
95 % passes and of 95 % + 1 µs fails; an idle of 100 µs passes and 99 µs fails; a gap of 18 µs
passes and 19 µs fails without CCA, passes with one; an FFP of 10 ms passes and 10.001 fails;
two FFP changes 199 ms apart fail; 50 SCS in 50 ms pass, 51 fail; SCS 10 % duty at 2.4 GHz
passes, above fails; the EDT formula at P_max 18, 20.5, 23 dBm). Mutants on every comparison
and constant.

**Open, for the founder and then a lab** (risk point): whether a lab accepts an airborne
initiating device at 5.2 GHz; the 5150–5250 MHz outdoor note (ADR 0009) is outside both
standards (the EU decision's table), so this G0 does not settle it; and whether the ground's
replies inside the drone's COT count as a responding device's or as SCS.

## 2026-12-15 · decision · the founder approves the G0

The founder (2026-12-15) approved the G0 above as the checker's specification: build it in
`crates/radio-mac` with the G1 plan as written. The lab's questions stay open, as listed.

## 2026-12-15 · G1 · the checker (`crates/radio-mac`, `access`)

**What.** `radio_mac::access`: `check_en301893(&Timeline)` and `check_en300328(&Timeline,
declared_cot)` take a timeline (frame periods; CCAs with device, span and result;
transmissions with device, span and kind: occupancy or SCS), in integer nanoseconds, and return
every violated rule with its clause and time. `edt_en301893(P_max)` and `tl_en300328(P_out)` are
the two thresholds. Rules: the schedule's contiguity; FFP 1–10 ms and at most one change per
200 ms; occupancy from the FFP's start (5 GHz) or anywhere after a clear CCA (2.4 GHz); the CCA
of ≥ 9 µs / ≥ 18 µs ending exactly at the occupancy's first transmission; a busy CCA before the
occupancy bars the frame (SCS still allowed); gaps > 18 µs need the initiator's clear slot in the
gap ending at the next transmission; the responder only inside the initiator's COT, within 18 µs
of the previous transmission or after its own clear slot inside the gap and the 27 µs before;
COT ≤ 95 % of the FFP and idle ≥ max(5 % of COT, 100 µs) (5 GHz); COT used ≤ the declared COT,
declared COT 1–10 ms, idle ≥ 5 % of the COT used (2.4 GHz); SCS ≤ 50 and < 2 500 µs per 50 ms
(5 GHz), ≤ 10 % per 50 ms (2.4 GHz).

**Reading choices** (the checker's, to be confirmed by a lab with the rest, risk point):
"immediately before" is read as the slot ending at the transmission's start, to the nanosecond;
the responder's slot must lie inside the gap (after the previous transmission's end) as well as
inside the 27 µs; a busy CCA inside a gap is the gap rule's violation, not the frame's; the SCS
windows start at each SCS transmission (the count and the on-air time in a sliding 50 ms window
both peak at such a window: a window starting inside a transmission loses nothing by moving
back to its start, one starting in a gap nothing by moving on to the next start).

**Not modelled** (listed in the module): responses after a correct reception (EN 301 893
§4.2.7.3.1.5 5), EN 300 328 item 4), non-adaptive mode, several channels at once, the
unwanted-signal test, the threshold's antenna-gain correction.

**G1** (`crates/radio-mac/tests/g1_access.rs`, the clauses transcribed into the test): 29 tests.
Every numeric rule has a timeline on each side of its limit: COT 9.5 ms passes and 9.5 ms + 1 ns
fails in a 10 ms FFP; at a 1 ms FFP a COT of 900 µs passes and 900 µs + 1 ns fails on the 100 µs
idle floor; a 9.6 ms COT in 10 ms breaks both the 95 % and the 5 % idle rule; FFP 1 ms and 10 ms
pass, 1 ms − 1 ns and 10 ms + 1 ns fail; FFP changes 200 ms apart pass, 199 and 196 ms fail; CCA
of 9 µs / 18 µs pass, 1 ns shorter fail, 1 ns early fails; gaps of 18 µs pass, 18 µs + 1 ns fail,
pass with a clear 9 µs slot, fail with a busy or short one; the responder at 18 µs passes, at
18 µs + 1 ns fails, passes after its own slot in the 27 µs, fails with the slot 1 ns earlier,
with the initiator's slot in its place, with a slot overlapping the initiator's transmission,
ahead of the initiator, or in an FFP without a COT; 50 SCS in 45 ms pass and 51 fail, 51 over
51 ms pass; SCS totals of 2 499 µs pass and 2 500 µs fail, with partial overlaps at the window's
end both ways; SCS duty 10 % passes and 10 % + 10 ns fails; declared COT 1 and 10 ms pass, 1 ns
outside fails; the 2.4 GHz idle of 5 % passes and 1 ns less fails, and 50 µs after a 1 ms COT
passes there (no floor); EDT at 10, 18, 20.5, 23, 30 dBm and TL at 20, 10, 0 dBm.
The first 24 tests were run against a stub that found nothing: 21 failed; the 3 that passed
expect no violation (Figures 5 and 2, the 2.4 GHz start after a clear CCA). The 5 added after
the first mutant run (below) were shown to bite by the mutants they were written for.

**Mutants** (`scratchpad/mut_mac.py`, one edit each, `cargo test -p radio-mac`): 48, every
comparison and constant of the checker. 46 fail the gate. The two that pass are equivalent: the
EDT's boundaries (`≤ 18` → `< 18`, `< 23` → `< 24`), where equation (2) is continuous. The first
run left 8 passing; five showed missing tests (a change 199 ms apart, a responder ahead of the
initiator, a responder's slot overlapping the initiator's transmission, the 5 % idle rule above
95 %, the clip at the window's end), now added; one, the windows ending at each SCS
transmission's end, was redundant by the argument above and was removed.

Commit: the PR's head; command: `cargo test -p radio-mac`; result: 29 passed.
