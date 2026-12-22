# Gate journal: the TDMA MAC's scheduler (R0-18, `crates/radio-mac`)

The scheduler decides, frame by frame, when each end of a TDMA link checks the channel and
transmits. Its timelines are what `radio_mac::access` checks (`docs/gates/mac_access.md`).
This journal holds its G0 and, after the founder's review, its gates.

## 2026-12-16 · G0 · R0-18: the scheduler's timelines, its interface, the G1 plan (for the founder's review)

This is a risk point (non-negotiable 9: it shapes what a CE lab will test), so the scheduler
is not written before the founder approves this G0. The choices marked **(Q14)** are the founder's.
**Approved by the founder 2026-12-17, as recommended (entry at the end).**

**Where it comes from.**
- ADR 0009 decisions 7 and 8: video down at 5.2 GHz and 2.4 GHz together, command up at
  2.4 GHz. At 5.2 GHz the drone is the initiating device of frame-based equipment.
- The checker's G0 (`mac_access.md` 2026-12-15): the rules of EN 301 893 V2.2.1 §4.2.7.3 and
  EN 300 328 V2.2.2 §4.3.2.6 as read, and the consequences for the timing.
- The scheduler adds no rule of its own. Every timeline it makes has to pass the checker.

**What it schedules.** One link: the drone and one ground end, on three channels.
| Channel | Who transmits | Access |
|---|---|---|
| 5.2 GHz video | the drone (initiator) | FBE, EN 301 893: an FFP of P, a CCA of one 9 µs slot at the end of the previous idle period, the video PPDUs back to back (gaps ≤ 16 µs, under the 18 µs limit) up to the COT, then the idle |
| 2.4 GHz video | the drone (initiator) | FBE, EN 300 328: a frame period of P, an 18 µs CCA, a declared COT (≤ 10 ms), then an idle of ≥ 5 % of the COT used |
| 2.4 GHz command (another channel) | the ground | **(Q14 b)** SCS within 10 % duty, or FBE with an 18 µs CCA |

The ground never transmits at 5.2 GHz (ADR 0009, note 1). A video frame's
acknowledgement, if any, goes up on the command channel.

**The choices for the founder (Q14).**
- **a. The frame period P at 5.2 GHz:** 1 to 10 ms, the same for every frame, changed at
  most once every 200 ms.
  - Recommendation: **5 ms**. A busy CCA costs one whole period of video, so 5 ms halves
    the worst gap that 10 ms gives. It costs nothing in airtime: the 95 % rule binds at
    every P down to 2 ms, so 5 % is lost either way.
  - Below 2 ms the 100 µs idle floor starts to cost more than 5 %.
  - P is a parameter (ADR 0009 decision 9), so the choice is a default, not the design.
- **b. The ground's command uplink at 2.4 GHz.**
  - Recommendation: **SCS** (EN 300 328 §4.3.2.6.4.2), at most 10 % duty in any 50 ms,
    no CCA. A command PPDU of ≈ 200 µs every 5 ms is 4 %. The drone's controls then never
    wait behind a busy channel.
  - Alternative: FBE with an 18 µs CCA, which allows more than 10 % but loses whole
    periods to a busy channel.
  - Telemetry that needs more than 10 % duty would go down on the video channels.
- **c. The two video channels:** one frame period for both, or each its own.
  - Recommendation: **the same P, aligned**. The video encoder sees one cadence, and a
    period lost on one band is likely kept on the other.
  - The 2.4 GHz period then also declares its COT at 95 % of P. EN 300 328 needs the idle
    ≥ 5 % of the COT used, so this passes.

**The model** (`crates/radio-mac`, `sched`, after approval):
- **Input:**
  - the parameters: P, the declared COTs, the command's length and period;
  - the CCA outcome at each frame period's check (clear or busy), one sequence per channel.
    In the gates these are given or random; on the chip they are the energy detector's.
  - the video queue's length in bytes, and the PPDU length per MCS (from `radio-phy`'s
    frame timing).
- **Output:**
  - per channel, the `Timeline` that `radio_mac::access` checks (frames, CCAs and
    transmissions, in ns);
  - per frame period, the video bytes sent and the time they were sent.
- Pure and deterministic, with no radio; integer nanoseconds as the checker's.

**G1 plan.**
- **The checker as the reference** (`mac_access.md`'s G1 tied it to the clauses): every
  timeline the scheduler makes, at every P and length allowed, passes `check_en301893` and
  `check_en300328` with no violation, over
  - long runs (≥ 10 000 frame periods) of random CCA outcomes, from 0 to 100 % busy;
  - the edges: P = 1, 2, 5 and 10 ms, a PPDU that just fits the COT, one that just does
    not (it waits for the next period), and a P change 200 ms after the last.
- **Independent arithmetic:**
  - the video airtime per period is ⌊(0.95 P − CCA) / (PPDU + gap)⌋ PPDUs, worked by hand
    for each P and checked;
  - after k busy periods in a row the video gap, from the last COT's end to the next one's start, is (k + 1) · P − COT;
  - the command's duty in any 50 ms window, by hand.
- **Mutants:**
  - the idle shortened by 1 ns;
  - the CCA taken after the first PPDU;
  - a gap of 19 µs;
  - a transmission in a busy period;
  - P changed twice within 200 ms;
  - the command's duty at 10 % + 1 ns.
  - Each must be caught by the checker or the arithmetic.

**Not in this G0.**
- The video encoder's buffer and its rate control (beyond bytes per period).
- Retransmissions, and acknowledgements beyond the command channel.
- Two drones on one dock.
- Interference between the drone's own 2.4 GHz transmitter and the ground's uplink receiver
  (ADR 0009 decision 7: another channel; the filter is the radio's).
- Whether a lab accepts an airborne initiator: `mac_access.md`'s open question, still open.

## 2026-12-17 · decision · the founder approves the G0 as recommended (Q14)

The founder's answer, 2026-12-17: the three choices as recommended above.
- **a.** Frame period P = **5 ms** at 5.2 GHz (a default; P stays a parameter).
- **b.** The ground's command uplink at 2.4 GHz as **SCS**: at most 10 % duty in any 50 ms,
  no CCA.
- **c.** Both video channels on **the same P, aligned**.

The G1 plan above is now the work: the checker in `crates/radio-mac` against EN 301 893's and
EN 300 328's clauses, written before the scheduler.

## 2026-12-18 · G1 · the scheduler, `radio_mac::sched`, through the checker

**What it is.** `video` schedules one video channel (5.2 GHz under EN 301 893, 2.4 GHz under
EN 300 328) from given CCA outcomes and a byte queue: a clear CCA in the last slot of the
previous idle (9 µs at 5 GHz, 18 µs at 2.4 GHz) opens a COT at the period's start, filled with
whole PPDUs back to back up to `capacity`. A busy CCA leaves the period silent. P changes apply
at the first frame start that is also 200 ms or more after the last change. `command`
schedules the ground's command uplink as SCS (Q14 b), with no CCA, and refuses a duty above
10 % in any 50 ms. The scheduler refuses parameters outside the rules: P, the gap (> 18 µs),
the declared COT, an origin before the first CCA, mismatched inputs.

**G1** (`crates/radio-mac/tests/g1_sched.rs`, 9 tests):
- The checker as the reference: 10 000 frame periods per case, for P = 1, 2, 5 and 10 ms, on
  both bands, 0, 10, 50, 90 and 100 % busy, with a full queue and with a random one. Every
  timeline passes `check_en301893` / `check_en300328` with no violation.
- Arithmetic worked by hand in the test: PPDUs per period with 400 µs PPDUs and 16 µs gaps
  (5 GHz: 2, 4, 11 and 22 at P = 1, 2, 5 and 10 ms, the 100 µs idle binding at 1 ms; 2.4 GHz
  at 5 ms: 11). A PPDU that just fits (10 × 460.6 µs + 9 × 16 µs = 4 750 µs) and one 1 ns
  longer (9). The queue's bytes period by period. The video gap after k busy periods,
  (k + 1)·P − COT, for k = 0 to 4. Both channels' frames identical (Q14 c). A P change at the
  first boundary after the request and the second one 200 ms later. The command at 4 %, at
  10 % exactly (passes), and at 10 % + 1 ns (refused).
- The G0's mutants, each made on a timeline the scheduler produced, each caught by the
  checker: the idle 1 ns short (`Occupancy`), the CCA after the first PPDU (`CcaMissing`), a
  19 µs gap (`Gap`), a transmission in a busy period (`CcaBusy`), P changed twice in 100 ms
  (`FrameChange`), the command at 10 % + 1 ns (`ScsDuty`).

**Test the test**: six mutants of `sched.rs`, every one caught:
- the 5 GHz COT limit at 96 %: 3 tests fail;
- the CCA ending 1 ns after the period's start: 3 tests fail;
- the 200 ms change guard at 100 ms: 1 test fails;
- transmitting in busy periods: 3 tests fail;
- the SCS duty bound at 11.1 %: 1 test fails;
- a 19 µs gap: 4 tests fail.

The file was restored with `cp` + `touch`.

**Found on the way.** At P = 1 ms, 95 % of P (Q14 c) would declare a 2.4 GHz COT of 0.95 ms,
under EN 300 328's 1 ms floor. Below P ≈ 1.05 ms the declared COT is therefore 1 ms, and the
5 % idle rule still bounds the COT used to P·100/105. This touches only P = 1 ms, not the 5 ms
default.

**Not yet.** The PPDU lengths from `radio-phy`'s frame timing per MCS. The test gives 400 µs.
Wiring them in is the next step, together with the 2.4 GHz command's acknowledgement of video
frames.

## 2026-12-20 · The PPDU from the PHY's frame timing (`video_he`)

**What.** `sched::video_he` builds a video channel's `Video` from an HE SU PPDU's duration:
- the duration comes from `radio_phy::he_timing` (`docs/gates/ppdu.md`), in place of the 400 µs
  the G1 assumed;
- the declared COT is 95 % of P (Q14 c);
- the video bytes a PPDU carries are given apart from its APEP length (the MAC's overhead).

`radio-mac` now depends on `radio-phy`.

**The signal extension.** 802.11ax-2021 Table 27-54 sets it at 6 µs in the 2.4 GHz band. It is
part of TXTIME, but nothing is sent during it. So in the timeline the checker sees:
- the PPDU on the air is TXTIME less 6 µs;
- the silence after it is the gap plus 6 µs.

With SIFS (16 µs) that silence is 22 µs, over the 18 µs a COT allows without a new CCA, and
`video_he` refuses it (`SchedError::Gap`). A 2.4 GHz video burst of several PPDUs therefore
needs one of:
- no signal extension on the TDMA profile's own PPDUs (TXVECTOR NO_SIG_EXTN);
- a gap of 12 µs at most;
- one PPDU a COT.

This is a question to the founder (Q28). The model takes any of them as parameters.

**G1** (`cargo test -p radio-mac --test g1_sched`, 3 tests added, 12 in all):
- **By hand.** MCS 4 with 1 500 octets is 315.2 µs. At 5 GHz and P = 5 ms, 14 PPDUs fit
  (4 620.8 µs; 15 would take 4 952 µs against a COT of 4 750 µs). At half clock it is 630.4 µs
  and 7 PPDUs. At 2.4 GHz the declared COT is 4.75 ms, again 14 PPDUs; with 1 460 video bytes
  a PPDU, a full period sends 20 440.
- **The signal extension.** At SIFS it is refused. At 12 µs the PPDU on the air is 315.2 µs
  and the gap 18 µs. A PPDU the frame timing refuses is refused here, and so are no video bytes
  or more than the PPDU's APEP length.
- **The checker.** Every MCS (0 to 11), both clocks, both bands, at 200, 1 500 and 4 000
  octets: 2 000 periods at 30 % busy each, no violation, and every clear period is filled to
  capacity.
- **Mutants:**
  - the extension left in the PPDU on the air: fails;
  - the extension left out of the gap: fails;
  - the COT declared at 90 %, and the APEP length taken as the video bytes: both passed the
    first version of the tests; the by-hand checks above were added for them, and both now
    fail.

## 2026-12-21 · decision and G1 · no signal extension in the TDMA profile (Q28)

**The founder, 2026-12-21 (Q28), as recommended:** the TDMA profile sends its own HE PPDUs
without the signal extension (TXVECTOR NO_SIG_EXTN) in both bands; Wi-Fi mode keeps it as
802.11ax-2021 Table 27-54 says (6 µs at 2.4 GHz, none at 5 GHz). The extension is decoding time
for 802.11g/n receivers, and only our own receiver decodes the TDMA profile's PPDUs.

**The model.** `radio_mac::sched::signal_extension_ns(Profile, Band)` gives the value a
profile sends, for `HeSuParams::signal_extension_ns`.

**G1** (`cargo test -p radio-mac --test g1_sched`, 1 test added, 13 in all, on main e2c8790 + this
change):
- Wi-Fi gives Table 27-54's values: 6 µs at 2.4 GHz, 0 at 5 GHz. TDMA gives 0 in both.
- A TDMA video burst at SIFS fits a 2.4 GHz COT: MCS 4, 1 500 octets, the PPDU 315.2 µs on
  the air, the gap 16 µs, 14 PPDUs a 5 ms period (by hand above). 2 000 periods at 30 % busy
  pass the checker with no violation.
- The same burst with Wi-Fi's extension is refused (`SchedError::Gap`, 22 µs).

**Mutants**, each fails the new test:
- the extension in both profiles at 2.4 GHz;
- no extension for Wi-Fi either;
- Wi-Fi's 6 µs in both bands.
