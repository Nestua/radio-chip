# Gate journal: `rx_data` (the data path's top level)

Block: the top level of R0-09's data path behind `rx_handoff`, ADR 0010 decision 6.2 (last
item: "the top level behind `rx_handoff`, a cycle at a time against the schedule model") with
decision 5's interfaces. Models: `radio_phy::rx_data_fixed::RxDataFixed` for *what* comes out
(gated in `g2_rx_data_stream`), `radio_phy::rx_data::RxDataSchedule` for *when* (gate
`g2_rx_data_schedule`). RTL: `hw/rtl/rx_data.sv` (PR C, 2026-11-25). Gate: `make -C hw rx_data` (vectors
`rvec rx_data`, bench `hw/tb/tb_rx_data.cpp`).

## 2026-11-24 · G0 · the interfaces, the wiring, the reader, and the schedule restated from the RTL

### The founder's decisions (2026-11-24, each asked on its own; the recommendation taken in each)

1. **Three PRs, in order**: (A) this G0 and the schedule model restated from the RTL as
   built; (B) the descrambler and the octets as a block of their own with its G3; (C)
   `rx_data.sv` with its G3 at the pins against the restated schedule.
2. **The time mark of ADR 0010 decision 5 is an age**: `rx_end` carries the number of ADC
   samples since the frame's last sample was at the ADC's pins (never negative: the frame is
   decoded after its last sample). The MAC stamps `rx_end` with its own clock and subtracts;
   no free-running counter is exposed and no time base is shared. The data path does not know
   the antenna's time: `rx_handoff` gains a free-running sample count and the count of the
   stream's first sample with its first beat (a small change to it, with its gate, in PR C).
   The hold's fall is not a time mark: for a short frame the verdict comes after the frame's
   end at the antenna, and the hold falls then.
3. **T1 → T2 → SIGNAL chained** in `fft64` (`in_next` on T1's and T2's 64th sample): SIGNAL's
   window does not wait for T2's flush. While the reader is behind the antenna (the SIFS case)
   the verdict and the last octet come 48 clocks earlier; at the antenna's pace (8 clocks a
   sample) T2's last bin comes with SIGNAL's sample 62, and the channel is ready before
   SIGNAL's last bin, so SIGNAL does not wait for it either way. The data windows are flushed (each one's
   place waits for the last θ).

### What the top level holds besides the blocks

- **The reader**: `out_ready` to the hand-off is a register (ADR 0010 decision 2); a window's
  samples go to `fft64` through one register (its `in_ready` is for a registered valid; the
  skid of one is never used: the reader waits for the flush itself). Rules in
  `radio_phy::rx_data`'s text ("The reader"): samples before a window's old place less one are
  taken freely; from there on the reader waits for the last θ (+ 2: the ready is registered),
  for the verdict from data symbol 2 on (it learns the number of symbols there), and for the
  window's first sample also for the FFT's flush (65 cycles after the last flushed window's
  64th sample) and for `rx_symbol`'s slot (`bins_ok`, 43 after the first soft value of the
  symbol two before). After the frame's last window, or a failed SIGNAL, the tail is taken and
  dropped. After a mark nothing is taken until the packet's last event is out.
- **The routing of the bins**: T1's and T2's to `rx_channel` (`bin_t2`), the symbols' to
  `rx_symbol`, by a count of windows.
- **The packet's start**, registered from the first beat: `rx_track`'s `start` with the CFO
  word and the fs/fc register (an input written by the MAC when it tunes; 0: none), SIGNAL's
  block to `rx_deint` (rate 1/2, 24 steps), the tag kept for the verdict.
- **The shared units**: `cordic_share` (a = `rx_symbol`, b = `rx_track`) before `cordic_iter`;
  `div_share` (a = `rx_channel`, b = `rx_track`) before `div_serial`.
- **The quotients**: `rx_channel`'s `q_valid` to `rx_track` as they pass, and job 0 (BPSK) and
  4 + m (modulation m) to `rx_symbol`'s `scale_valid`.
- **At the verdict** (`rx_signal`'s `sig_valid`, wired directly): to `rx_handoff` with the
  tag; when it decoded, the data block to `rx_deint` (`sig_steps`, `sig_code`), the data's
  modulation to `rx_symbol` (`mod_valid`), and the data's scale request to `rx_channel` unless
  the data is BPSK (its scale is already in: `rx_symbol` keeps one per modulation); `rx_start`
  to the MAC.
- **The drop**, to every block with the packet's last event (its `rx_end`).
- **The MAC's side** (ADR 0010 decision 5): `rx_start` with rate and length; the octets with a
  valid, a last, and on the first the seed and SERVICE (no ready: a bit a clock at most);
  `rx_end` with a status (decoded; SIGNAL failed and which check; a seed of zero; the stream
  ended before the frame; aborted by a mark and its kind) and the age. The octets themselves
  are PR B's block.

### Which allowance became which latency

The schedule model's `DataTiming` held allowances for blocks not yet built. Restated from the
blocks' headers, each checked by the block's own bench (the model's text lists every rule;
counts here are cycle to cycle, as the old allowances were):

| Old allowance | Was | Now | From |
|---|---|---|---|
| `fft`, `fft_read`, `window_stores` | 96, 64, 2 stores | a streaming transform: bin j of a flushed window 14 + j after its 64th sample (77 for the last), of a chained one 14 after the next window's sample j − 1; the next window 65 after a flush; no store | `fft64.md` (75 edges) |
| `channel` | 110 | 63 + 1 after T2's last bin | `rx_channel.md` |
| divisions | the quotient bits + 2, from the channel | `rx_channel`'s own: 21, 37, 53, 67 after chan_valid; a request 3 + q; the tracker's 27 | `rx_channel.md`, `rx_track.md` |
| `product` (pilots, pair products) | 3, the pair products on the products unit | pil_valid 9 + 1 after the last of its triggers (10 + 1 since 2026-11-25, the reads registered: see the last sections); the pair products are the tracker's | `rx_symbol.md`, `rx_track.md` |
| `cordic` | 18 | 18 a take, the angle 17 + 1 after | `cordic_iter` |
| `fit_in`, `after_fit` | 5, 2 | the tracker's timeline (T, λ, G₀, G₁; the division asked on G₁ + 10, θ 5 + 1 after its done): θ 87 after the pilots with every unit free (superseded 2026-11-25 by the pipelined multiplier: G₁ + 13, 6 + 1, θ 92; see the last section) | `rx_track.md` |
| `rotator` + 1 (φ asked) | 4 + 1 | 10 + 1 after the last of: the products written, θ, the last soft pass read | `rx_symbol.md` |
| `demap` | 9 | the first soft value 8 + 1 after the last of: φ, the scale, the data's modulation | `rx_symbol.md` |
| `soft_products`, `soft_symbols` | 6 a clock, 2 | a subcarrier a clock; `rx_deint`'s two banks | `rx_symbol.md`, `rx_deint.md` |
| (steps from L + 1) | 1 | 2 + 1 after the last soft value | `rx_deint.md` |
| `viterbi_out` | 3 | 4 + 1; the flush from the edge after the last regular bit | `viterbi.md` |
| `signal_check` | 30 | 29 + 1 | `rx_signal.md` |
| `octet` | 1 | 1 (PR B: `rx_octets.sv`, the octet on the edge that takes its last bit) | `rx_octets.md` |

### Changes to the models

- **A seed of zero** (ADR 0010 Context 3, rule 1, settled in `RxDataFixed`, 2026-11-23): still
  no octet and the end `Seed`, but the end now comes **where the last octet would have been**,
  the frame read to its last window. The RTL's reader learns of a zero seed only from the
  decoder's seventh bit, hundreds of clocks after the model's window that decided it, and
  would have to be modelled taking windows the model had already given up; reading the frame
  to its end makes both the same, and costs nothing that matters (the MAC drops such a frame).
  `g2_rx_data_stream` no longer pads the stream of such a frame.
- `RxDataFixed::measures`: whether the frame's tracker constants are usable (the tracker's
  timeline differs when it measures nothing).
- `RxDataSchedule::violations`: the blocks' contracts the schedule would break — the CORDIC's
  requests out of the order the schedule assumes, the data scale still waiting at a second fit,
  pilots before `rx_track`'s one register is free, a soft pass into `rx_deint`'s full slot
  (`rx_symbol` has no hold: the margin is a symbol's work), the Viterbi decoder's contract
  between SIGNAL and the data, a first beat with no mark before it. None on any run of the
  gate. Some are a block's own contract (the slot, the pilot register, the decoder's), the
  others the schedule's assumptions (the CORDIC's order, the data's scale after the
  quotients); PR C's RTL is to assert those it can see.

### Evidence

`cargo test --release -p radio-phy --test g2_rx_data_schedule` (6 tests, green):
- **The table of ADR 0010 worked by hand** (24 octets at 54 Mb/s, one data symbol, a beat a
  cycle; the module's text has it row by row): every window, division, symbol event and MAC
  event in the edge the rules give. The verdict is seen in cycle **482** after the first beat
  (was 509 on the allowances), the last octet and the end in **905** (was 922).
- **240 clocks a symbol** at every rate on frames of 1500 octets (was 245): from one θ to the
  next, the sample before the window (θ + 2) and the window (1 + 63), the transform's last bin
  (77), the pilots (9), the step's start (2), the step with its division (86). Each data
  window's first sample waits for the last θ and the flush; BPSK's data asks no second scale.
- **With the front** (`run_handoff` with this reader, every rate, 1, 24 and 300 octets, ±40
  ppm): every event the model's on the beats taken, every strobe the hand-off saw the verdict
  in its cycle, no overrun, no violation. The verdict at most **7.31 µs** after SIGNAL's end at
  the ADC's pins (was 7.2 to 7.35), the last octet **1.74 to 5.95 µs** after the frame's (the
  one-symbol frame at 54 Mb/s was 6.06): ADR 0010's 6.9 to 7.5 and 5.6 to 6.2 hold.
- A train of frames behind a long one, a stronger frame inside the data, a stream cut after a
  window: decoded, aborted in order, the end after the octets of the windows taken.

The hand table is the only check of the rules' *values* here; the rules' *source* is the
blocks' benches, and the cycle-for-cycle check is PR C's gate at the RTL's pins. A model gate:
no reference from outside the project.

**The gate's mutants** (`rx_data.rs` at b194186, each against `cargo test --release -p
radio-phy --test g2_rx_data_schedule`, a script that copies the file back and touches it):
34 mutants: every latency constant moved by one or more, T2 flushed instead of chained, the
divider's order forced each way, the reader's θ + 1, `free_below` at the window's start, the
verdict's wait for data symbol 2 removed, the end by a mark at the last octet, the tail one
cycle early, `rx_deint`'s "previous step" removed, BPSK's data asking a second scale. The first
run killed 27; two of the survivors showed the gate too loose and two assertions were added
(the tail's first waiting beat taken in cycle 483, the end by a mark exactly 7 after the last
step of the windows taken, after their last octet): **29 of 34 killed**. The five left are
rules that never act at these latencies, each by a margin the rules themselves give:
- `rx_symbol`'s slot (41 → 60): a window's first sample waits for θ of the symbol before,
  about 240 clocks after θ of the one before that, whose first soft value is about 37 after
  its θ: the slot is free some 160 clocks before it is asked for;
- λ (C = T + 14 → 30): G₀ = max(C + 7, the outer angle + 2) and the outer angle is taken no
  earlier than T + 7, so T + 14 wins only above T + 19; on SIGNAL the variance's quotient is
  what C waits for (the table);
- the divider's order between the data's scale and the first fit (fit first forced): either
  way the data's soft pass waits for φ, 29 clocks after θ, while the scale is taken at most 18
  after θ; `div_share`'s priority is gated by its own bench;
- the verdict before data symbol 2's window (removed): θ of data symbol 1 comes 28
  clocks after the verdict in the table's case (its window waits for SIGNAL's flush, 65 + 63 + 77 + 9 + 2 + 86 after SIGNAL's last sample against the verdict's 274).
  **Corrected 2026-11-25** (PR C's review): only for a frame that measures its timing; one
  that does not has θ on G₁ + 3, before the verdict, and data window 2 then waits for the
  verdict itself. The schedule's gate has no such frame; `make -C hw rx_data` does
  (`no-measure-*`), and there the rule binds;
- `rx_deint`'s "previous step" (removed): two symbols' first steps are at least 240 clocks
  apart, a symbol at most 216 steps.
PR C's RTL is to keep every one of these rules; the margins are restated if a block's
latency changes.

### Review (independent, 2026-11-24)

A fresh agent checked every rule against the blocks' RTL and benches (the conventions of each
bench converted), re-derived the hand table and the 240 clocks a symbol independently, and
found no wrong latency rule. Taken:
- **an abort mark after SIGNAL's window and before its verdict** made the end wait for the
  verdict (the model's events keep their order), which the text did not say: the rule is now
  written (`rx_data.rs`, "An end by a mark": the verdict and `rx_start` come as without the
  mark, the end in `rx_start`'s cycle at the earliest; events of one cycle in the model's
  order) and gated (`a_mark_after_signals_window_waits_for_the_verdict`);
- **the seed-zero end's position was not gated** (its mutant "one octet early" passed both
  gates; no frame of the schedule's gate has a zero seed, and `build_ppdu` cannot make one):
  a unit test feeds the bits (`rx_data_fixed::tests`), the Seed end on the bit Decoded would
  come on; the mutant fails it. Noted: a zero-seed frame cut short now ends Truncated (or
  Aborted), not Seed;
- the data's scale asked during the quotients would be served 2 edges later by
  `rx_channel` than the model says: unreachable (the verdict is ~130 clocks after the
  variance), now a violation;
- `cordic_share.sv`'s header said SIGNAL's phase comes before its pair angles: false in this
  schedule (taken 302, 320, then 352); comment corrected;
- the drop after a failed SIGNAL must also clear the top level's register in front of the
  FFT (a sample taken in V + 1 would otherwise enter after the drop): in the model's text;
- the journal's claims: the mutants' command and commit, "the RTL stops its simulation"
  (no RTL yet), the channel's time at the antenna's pace — corrected;
- the symbols' list filtered by tag (two packets may share one): by the packet's first entry.

### Open, for PR B and PR C

- ~~The octet's latency and the seed and SERVICE with the first octet: PR B.~~ Done
  2026-11-24 (`docs/gates/rx_octets.md`): 1 edge, as the allowance; no schedule value
  changed.
- The age on `rx_end`: `rx_handoff`'s free-running count and the stream's first sample's
  count, the model's side (the schedule knows only clocks: the count comes from
  `run_handoff`), PR C.
- The reader's registered ready into `rx_handoff`'s tick (ADR 0010 decision 2's untimed path)
  goes through timing with the front and the data path together.

## 2026-11-25 · G3 · `hw/rtl/rx_data.sv` at its pins, a cycle at a time against the schedule

PR C of the three (the founder's decision 1 above). Not merged: left for the founder with
the PRs stacked on it.

### What was built

`hw/rtl/rx_data.sv` wires every block of the data path as "What the top level holds" says:
`fft64` behind the reader's register (T1 and T2 with `in_next`), the bins routed by a count of
output windows (T1, T2 to `rx_channel`, the symbols to `rx_symbol`), `rx_track` started from the
first beat (CFO word, the MAC's `ratio`), `cordic_share` (a `rx_symbol`, b `rx_track`) before
`cordic_iter`, `div_share` (a `rx_channel`, b `rx_track`) before `div_serial`, the quotients to
`rx_track` and the scales (job 0, 4 + m) to `rx_symbol`, `rx_deint` with SIGNAL's block from the
first beat and the data's at the verdict, `viterbi` → `rx_signal` and `rx_octets` (PR B). The
verdict goes straight out to `rx_handoff` (`sig_*`, the stream's tag), `rx_start` is
`rx_signal`'s `sig_valid` when it decoded, the octets are `rx_octets`', and `rx_end` merges the
four ends (decoded or seed zero from `rx_octets`, SIGNAL failed from `rx_signal`, truncated or
aborted by a mark from this level). The drop to every block is `rx_end` itself; it also
clears the register in front of the FFT.

The reader's `in_ready` is a register computed from the state after each edge (the model's "a
beat that waits for an output registered on E is taken in E + 2"). Its rules are the model's,
each from a signal the RTL sees: θ by counting `theta_valid` (θ0 the first), σ by
`move_early`/`move_late`, the verdict by `sig_valid`, the FFT's flush by a counter of 64 from
a flushed window's 64th sample, the slot by `rx_symbol`'s `bins_ok`, the frame's last window by
a count of data windows against `sig_symbols` (0 when SIGNAL failed: the same rule drains the
tail). The end by a mark: at once before SIGNAL's window is complete; otherwise with the
verdict (in `rx_start`'s own cycle when no data window is complete, from `sig_valid` itself),
when the frame is not over (complete data windows < symbols), and once the trellis steps of
the complete windows (each a full N_DBPS) have been counted and 5 more edges have passed: the
model's last step + 7. After a mark `in_ready` stays low until the packet's end is out.

Not here: the age on `rx_end` (the founder's decision 2): it needs `rx_handoff`'s sample
count, next PR.

### The gate

`make -C hw rx_data`: vectors `rvec rx_data` (`crates/radio-tools/src/rx_data_vec.rs`), bench
`hw/tb/tb_rx_data.cpp`. The streams are the front's own (`RxHandoffFixed` on frames through
AWGN at 30 dB, some with a clock offset), the cycles `RxDataSchedule`'s with the beats offered a
beat a cycle or at a pace (8 clocks a sample: the antenna's; 5 for one case); the bench resets
the block per run, offers beat i from max(its pace, the cycle after beat i − 1), and requires
every beat taken in the model's cycle, every verdict strobe, start, octet (data, first, last,
seed, SERVICE) and end (status, info) in its cycle, and nothing in any other.

55 runs: ADR 0010's table; every rate at 1 and 100 octets a beat a cycle and at 24 octets at
the antenna's pace; 1500 octets at 6 Mb/s with ±40 ppm, at 54 Mb/s −40 and 24 Mb/s +40; no
ratio written; a CFO word forged under HaLow's fs/fc ratio (θ0 moves the windows: SIGNAL's
stays; at ±2^20 over 100 symbols the shift runs to tens of samples; windows moved early 450
times, late 450); frames that do not measure their timing (θ of data symbol 1 before the
verdict: a search over SNR near 1 dB, the generator requires it); marks cutting a frame in
T2, in SIGNAL's window, after data window 1 and before the verdict (a beat a cycle and every
2 clocks), after SIGNAL's window before the verdict, inside the data, and between the last
window and the frame's end (before and after the verdict), of each kind, each followed by a
frame that decodes; SIGNAL failed on noise (one run takes a beat in the drop's own cycle; the
generator requires it), and noise that passed SIGNAL (truncated by its mark); data window 1
complete in the verdict's own cycle and a mark after it (a search of two paces and a gap,
required); two frames back to back. Not at this level: the seed-zero end (status 1; no frame
`build_ppdu` makes has one: `rx_octets`' own gate has it).

```
make -C hw rx_data
rx_data G3: 55 runs, 565949 cycles, 185633 beats, 9900 events, 0 mismatches
```

First run: 414 mismatches (the reader not ready in its first cycle after reset). The HaLow
runs found a rule the RTL had wrong: θ0's move had been applied to SIGNAL's own window; the
model places SIGNAL at 144 and moves from data symbol 1 on (its text said so: σ₀ = 0). Fixed.
`make -C hw lint` clean. The RTL stops its simulation on a first beat with no mark before it
and on a sample into the FFT's skid (the schedule's violations it can see; the blocks' own
assertions stop it on the rest: `rx_deint`'s full slot, `rx_channel`'s, `rx_symbol`'s).

### Review (independent, 2026-11-25)

The reviewer reproduced the gate and the vectors (byte-identical), swept marks and paces with
its own generator (about 2000 runs) and found:
- **a deadlock** (fixed): a mark taken after data window 1 and before the verdict (one beat
  a cycle, beats 288 … 302 of a 6 Mb/s frame; paces of 1 to 3 clocks) left the verdict
  unrecorded (it was taken only while the packet was open), so the end by the mark never
  came and `in_ready` stayed low until a reset. The verdict is now taken while a mark waits
  too. The gate's cuts had been at 100, 180, 218, 414 and 688; two runs now cut at 295 and 290;
  both failed on the old RTL (215 mismatches each);
- **σ wrapped at ±8** (fixed): it was 4 bits, the model's shift has no bound but the frame's:
  θ0's move and one a data symbol at most, |σ| ≤ 1 + 1366, so σ is 12 bits (G0, below). A
  6 Mb/s frame of 4095 octets at +70 ppm reaches +8; HaLow's ratio with a forged word ±2^20
  reaches ±45. Both forged runs are now in the gate and failed on the old RTL;
- **a false argument** in this journal (G0, the schedule's survivors, and the first version
  of this entry): "θ of data symbol 1 comes after the verdict" holds only for a frame that
  measures its timing; one that does not has θ on G₁ + 3, before the verdict, and data
  window 2 then waits for the verdict itself. The RTL had it right; the gate did not reach
  it. The runs that do not measure now make the mutant fail;
- the `ifndef SYNTHESIS` comment named a check this level does not make: corrected. Everything
  else held: the wiring against the blocks' headers, the anchor argument below, θ never in a
  window's last cycle, no vacuous pass.

**G0, added**: σ's bound. A move is ±1 with each θ, θ0's and one a data symbol: |σ| ≤ 1 +
1366 < 2^11. 12 bits signed.

**Mutants** (each in a private copy of `hw/`; script in the session's scratchpad): 44 on the
RTL as committed — every reader rule moved by one (free beats, θ, the verdict, the flush 63 and
65, the slot, the frame's last window, the symbol's 80 and SIGNAL's 144 and σ on SIGNAL, σ's
sign, each move, σ at 4 bits), the routing (`bin_t2`, the bins' window count, `in_next` on T1
and on SIGNAL), each end rule (the 5 edges ±1, the end with `rx_start`, the verdict only while
open, the status of the kinds, the ready after a mark at once and a cycle late, the expected
steps at the verdict, per window and before the verdict's own update), the drop's reach (the
FFT's register, all ends), the first beat's tag and the start's edge: **38 of 44 fail**. Four
of them only after the vectors grew (the expected steps before the verdict's update, the
verdict wait, the verdict only while open, σ at 4 bits). The six that pass:
- two rules the schedule's own gate cannot bind either (G0, "The gate's mutants"): the slot
  (free ~160 clocks before it is asked for), BPSK's second scale (done before the fit needs
  the divider);
- four that cannot act: the free beats with θ's move of the same cycle (θ never comes in a
  window's last cycle) or with θ0's (θ0 is ~140 beats early); the end by a mark before
  SIGNAL's window waiting for the steps (none exist yet); the end by a mark after the frame's
  last window (the count of its steps reaches N_DBPS·symbols, never the anchor 16 + 8·L + 6,
  which is ≡ 6 mod 8 while every N_DBPS but 36 is a multiple of 8, and 36·k mod 8 is 0 or 4).
One more was a dead branch, removed (`start` of SIGNAL in the ready rule).

### Open

- The age on `rx_end`: decided 2026-11-25 (below); being built.
- `rx_data` through the open ASIC flow (area and timing of the whole data path against ADR
  0010's 1.5 to 2.0 mm²).

## 2026-11-25 · G0 (a proposal, waiting for the founder) · the age on `rx_end`

The founder's decision 2 of 2026-11-24 (above): `rx_end` carries an **age**, the ADC samples
since the frame's last sample was at the ADC's pins; the MAC stamps `rx_end` with its own clock
and subtracts. `rx_handoff` gains a free-running sample count and the count of the stream's
first sample with its first beat. PR C left it out; this entry is its G0. No RTL is written
until the questions below are answered, one at a time, each with a recommendation.

### What is fixed already

- **The frame's end**, in the stream's samples: `RxDataEvent::Start`'s `frame_end` =
  `symbol_start(0, symbols) + 64` = 144 + 80·symbols + 64, one past the last data symbol's
  FFT window, counted from T1's first window sample; known at the verdict. That stream starts
  BACKOFF samples inside T1's cyclic prefix, so this is BACKOFF samples (up to 16) earlier than
  the frame's true last sample at the pins: the age must add BACKOFF, as `rx_handoff`'s own
  frame end already does (`sig_hend` = `SIGNAL_END` + BACKOFF + 80·symbols,
  `rx_handoff.sv:237`). (The doc comment of `rx_data_fixed.rs:93`, "at the antenna", has the
  same slip and is corrected with the model's change.) (Whether "the frame's last
  sample" should be that, or the window's end moved by the tracker's σ, is part of
  question 3's precision: σ is a few samples at most.)
- **Where the count comes from**: `rx_handoff` writes ADC sample n at history address
  n mod 512 (`HISTORY`), and the front's `acq_fft` is the history address of T1's first
  sample. A free-running count c of ADC samples written gives that sample's full count as
  c − ((c − `acq_fft`) mod 512) at the declaration's tick, carried with the first beat
  (`out_first_n`).
- **The age at `rx_end`**: (the count as `rx_end` is seen) − (`out_first_n` + `frame_end`).
  In `rx_data.sv`: an adder at the verdict (the frame's end in samples), a subtractor at the
  end; `rx_handoff`'s count is an input.
- **Its range for a decoded frame**: the reader is at most a history behind the pins (512
  samples: further is an overrun, a mark), and `g2_rx_data_schedule` asserts the end within
  7 µs (140 samples) of the frame's end at the ADC's pins (it prints 1.74 to 5.95 µs, measured
  from the pins, not from the reader's read): the age < 512 + 140 < 2^10. Counted modulo 2^N,
  an unsigned age is exact for any N ≥ 10; the signed age of question 1(b) needs N ≥ 11.
- **What `rx_handoff` keeps already** (the review, 2026-11-25): `wr_cnt`, samples written
  modulo 512 (`rx_handoff.sv:103`); `wr_off`, a 17-bit count of samples written since T1's
  window (`:156`); `hend`, one past the frame's last sample (`:159`, `:237`). So an
  alternative to the plan below is the age as `wr_off − hend` inside `rx_handoff`, with no new
  `HandoffStart::at` and no `out_first_n`. The catch: `wr_off` belongs to the open packet and
  restarts when a new acquisition replaces it (an abort does), so it would have to be latched
  for `rx_end` or `rx_end` read before the restart. The free-running count of the plan below
  could simply be `wr_cnt` widened. Both bear on questions 2 and 4.

### The questions for the founder

1. **Which ends carry an age.** (a) *Recommended:* only the decoded end and the seed-zero end
   (the frame's end is known and is in the past; these are the ones the MAC times an ACK or
   a CCA busy period by); every other end gives `rx_age_valid` = 0. (b) Every end after
   `rx_start` (truncated and aborted too): the frame's end is known from SIGNAL but may lie
   in the future (an abort mid-frame), so the age would be signed, or clamped at 0.
   (c) Every end, the ends without SIGNAL timed from the stream's last sample taken.
2. **The width.** *Recommended:* a 16-bit count in `rx_handoff` and a 16-bit age (the bound
   above needs 10 unsigned, 11 signed; 16 leaves room for a larger history or a slower reader without a change of
   interface), wrapping, no saturation needed.
3. **"Now"**: *recommended:* the count of ADC samples written before `rx_end`'s cycle (a
   register in `rx_handoff`, read by `rx_data` combinationally in that cycle); the MAC's
   stamp is of the same cycle. The alternative, the count at the end's register edge, is a
   cycle's difference (1/8 of a sample) and needs a second register.
4. **The model's side.** `HandoffStart` gains the first sample's ADC index (`at`); the
   schedule (`RxDataSchedule`) gets the ADC count per cycle from `run_handoff` (it knows when
   each sample was written) and gives the age with each end; `g2_rx_data_schedule` checks it
   against the frame's end at the antenna directly (`train`'s starts); `rvec rx_data` carries
   the count and the first sample's count in its beats. `rx_handoff`'s gates (`handoff`,
   `handoff_forced`) gain the count and `out_first_n`.

### What changes where (once answered)

| Where | What |
|---|---|
| `radio_phy::rx_front_fixed` | `HandoffStart::at` (9 places build it) |
| `radio_phy::rx_handoff` | `run_handoff` gives the count per cycle |
| `radio_phy::rx_data` | the age with every end that carries one |
| `hw/rtl/rx_handoff.sv` | the count (N bits; `W` is the back-off parameter), `out_first_n` |
| `hw/rtl/rx_data.sv` | `in_first_n`, `adc_count` in; `rx_age`, `rx_age_valid` out |
| gates | `handoff`, `handoff_forced`, `rx_data`, `g2_rx_data_schedule`, `g2_rx_handoff`, `g2_rx_handoff_schedule`, `g2_rx_data_stream` rerun; `hw/vectors/handoff.txt` and `rx_data.txt` regenerated |

## 2026-11-25 · G0 (decided) · the age on `rx_end`: the founder's answers

The founder answered the four questions above on 2026-11-25, each with the recommendation, and
on question 2 chose the stamp in `rx_handoff` that the review had opened up over the plan's
`out_first_n`.

1. **Which ends.** Only the decoded end (status 0) and the seed-zero end (status 1) carry an
   age; every other end gives `rx_age_valid` = 0.
2. **Where, and how wide.** `rx_handoff` keeps a free-running 16-bit count of the ADC samples
   written (`adc_count`) and a 16-bit **stamp** of the frame's end in that count
   (`end_stamp`). `rx_data` gives `rx_age` = `adc_count` − `end_stamp`, modulo 2^16.
3. **"Now".** The count of samples written before `rx_end`'s cycle: `adc_count` as a
   register's output in that cycle, read combinationally. No second register.
4. **The model.** The frame's nominal end, from SIGNAL, without the tracker's σ.
   `run_handoff` gives the count and the stamp; the age is a function of the end, the count
   and the stamp; `g2_rx_data_schedule` holds the age of every decoded frame to the frame's
   true end at the antenna (`train`'s starts), within the timing estimate and the drift.

**The stamp, as built.** The frame's end is known from the verdict on, and at the verdict it
may already be in the past: a one-symbol frame ends 80 samples after SIGNAL, the verdict comes
about 7 µs (140 samples) after SIGNAL. So the stamp is not taken when the frame's last sample
is written. It is taken on the edge of the verdict strobe that `rx_handoff` keeps with a length
(`accept && !sig_fail`: the tag of the packet declared last):

    end_stamp ← (adc_count − 1 − wr_off) + sig_hend        (mod 2^16)

(`age0` for `wr_off` in a declaration's own cycle.) `adc_count − 1 − wr_off` is the count of
T1's first window sample of the packet declared last: both registers step on `in_valid` and
`wr_off` counts the newest sample from that one, so their difference is fixed for the packet.
`sig_hend` is `SIGNAL_END` + BACKOFF + 80·symbols, the model's `packet_end`, so BACKOFF is in
(the slip the review found in the proposal). In the model the stamp is `packet_end` of the
packet declared last, in ADC samples, mod 2^16, a register's output from the cycle after the
strobe; the count in cycle c is the number of samples n with X(n) < c. A frame's last sample
just written gives an age of 0.

A first version took the stamp at the tick that applies the verdict. The independent review
(below) showed that with the ADC paused after a frame no tick comes, while `rx_data` decodes
the frame from the history and ends it: the age was the previous frame's (800 samples off in
the review's case). The strobe always comes before its own frame's end, so the stamp is now
fresh by construction.

**Why a later packet cannot move the stamp first.** The stamp changes only on a verdict
strobe, and strobes come from `rx_data`, which takes nothing after a mark until the present
packet's end is out (ADR 0010, Context 3 rule 5): the next packet's strobe comes after the
present packet's `rx_end`. The gates check both halves: the age of every decoded frame against
its true end, in trains and with the ADC paused.

The plan's `HandoffStart::at`, `out_first_n` and the adder of `frame_end` in `rx_data` are
dropped.

| Where | What |
|---|---|
| `radio_phy::rx_handoff` | `HandoffRun`: the count per cycle, the stamps |
| `radio_phy::rx_data` | the age of an end from the count and the stamp; the ages of a closed-loop run |
| `hw/rtl/rx_handoff.sv` | `adc_count`, `end_stamp` out (the stamp on the kept strobe) |
| `hw/rtl/rx_data.sv` | `adc_count`, `end_stamp` in; `rx_age`, `rx_age_valid` out |
| gates | `g2_rx_data_schedule` (the age against the truth), `handoff` and `handoff_forced` (the stamp and the count), `rx_data` (the age at the pins); vectors regenerated |

## 2026-11-25 · G3 · the age on `rx_end` (`rx_handoff`'s count and stamp, `rx_data`'s age)

**What was built** (per the decided G0 above):
- `hw/rtl/rx_handoff.sv`: `adc_count` (16 bits, a step per `in_valid`) and `end_stamp`,
  registered on the edge of a verdict strobe kept with a length:
  `adc_count − 1 − wr_off + sig_hend`, mod 2^16 (`age0` for `wr_off` in a declaration's
  cycle). Both reset to 0.
- `hw/rtl/rx_data.sv`: `adc_count` and `end_stamp` in; `rx_age = adc_count − end_stamp` and
  `rx_age_valid = rx_end && rx_end_status ≤ 1`, combinational in `rx_end`'s cycle.
- The model: `HandoffRun::{written, stamps, count_before, stamp_at}` (`rx_handoff.rs`),
  `rx_end_age` and `rx_end_ages` (`rx_data.rs`); `ppdu::build_ppdu_bits`, a PPDU from DATA
  bits as sent, for a frame with a seed of 0 (`build_ppdu` refuses one).

**Gates** (branch `r0-09-age-rtl`; the commit of this entry):

| Gate | Command | Result |
|---|---|---|
| The age against the frame's true end (model, closed loop) | `cargo test -p radio-phy --test g2_rx_data_schedule` | every rate × 1, 24, 300, 1500 octets × −40, 0, +40 ppm: error 0 samples on all 96; a train of 10 frames at the shortest gap: 0 on each; the ADC paused 3000 clocks 1, 6, 20, 60, 120 samples after a frame: 0 on both frames; a seed of 0 at 6 and 54 Mb/s: the seed-zero end with its age, exact; every other end without one |
| Which ends, the wrap | `cargo test -p radio-phy --lib rx_data` | the decoded and seed-zero ends only; 5 − 65 530 = 11 |
| `rx_handoff`'s count and stamp | `make -C hw handoff` | 0 mismatches in every configuration (R 8, 11, 16; W 4, 8, 12, 16); at R = 8, W = 12: 186 stamps compared in 4 979 005 cycles, the count past 2^16 in 6 plays (segment `count_wraps`: a stamp of 4164 after the wrap) |
| The forced declarations | `make -C hw handoff_forced` | 240 cases, 0 differ |
| `rx_data`'s age at its pins | `make -C hw rx_data` | 57 runs, 570 085 cycles, 58 ages (2 seed-zero, 18 whose subtraction wraps), 0 mismatches |
| Lint | `make -C hw lint` | clean |

**The tolerance is 0.** At 30 dB the acquisition finds T1's window exactly on every run, so
the nominal end from SIGNAL is the transmitter's last sample and any difference is a defect.
The sample clock's drift (up to 1.6 samples over a 1500-octet frame at 6 Mb/s and 40 ppm) is
not in the age, by decision 4, and not in the gate's truth (the transmitter's samples).

**Mutants** (each in a private copy; the gate named must fail):

| Mutant | Gate | Result |
|---|---|---|
| model: stamp one sample early (`hold_end − 1`) | `g2_rx_data_schedule` | dies |
| model: the count includes the end's own cycle (`w <= clock`) | `g2_rx_data_schedule` | dies |
| model: stamp registered a cycle later | `g2_rx_data_schedule` | **survives**: rx_end is hundreds of cycles after the stamp; the cycle is bound by `make -C hw handoff` (S lines, every cycle) |
| model: the stamp at the tick that applies the verdict (the first version) | `g2_rx_data_schedule` (the ADC paused) | dies: 800 samples off |
| model: a truncated end carries an age / the seed end none / saturating subtraction | `--lib` unit test, and the seed-zero closed loop | die |
| RTL `rx_handoff`: stamp without the − 1 | `handoff` | dies (4 979 005) |
| RTL: the stamp from `slot_hend` instead of `sig_hend` | `handoff` | dies |
| RTL: the stamp on a failed verdict too | `handoff` | dies (41 826) |
| RTL: `wr_off` for `age0` in a declaration's cycle | `handoff` | **survives**: a strobe with the new packet's tag in its own declaration's cycle; no reader can send one (the tag comes with the stream's first beat, 20 ticks later at the earliest); kept so that the block does what the model does |
| RTL: the count steps every cycle | `handoff` | dies |
| RTL: the stamp not reset | `handoff` | dies (84) |
| RTL `rx_data`: valid on status 0 only / on ≤ 2 / without `rx_end` | `rx_data` | die (2 / 4 / 570 011) |
| RTL: `end_stamp − adc_count` / one less | `rx_data` | die (58 / 58) |
| RTL: the stamp ignored (`rx_age = adc_count`) | `rx_data` | dies at lint (`end_stamp` unused, `-Wall`) |

(One more mutant, `wr_off[C_W-2:0]` for `CNT_W'(wr_off)`, is the same 16 bits: equivalent,
not counted.)

### Review (independent, 2026-11-25)

- **Found:** the stamp at the tick that applies the verdict was stale when the ADC pauses
  after a frame (no tick, the frame ended from the history): the previous frame's age, with
  `rx_age_valid`. Reproduced in the model (a 3000-clock pause 6 to 60 samples after a frame:
  806 against a true 6). Fixed: the stamp on the strobe's edge; gate
  `a_pause_of_the_adc_after_a_frame_does_not_take_the_last_frames_stamp` (failed with 800,
  passes).
- **Found, low:** the `rx_data` bench's stamps are made up and the generator takes the latest
  whatever its cycle; harmless (every early end has status 3 or 4), and the two blocks' order
  is now held in the model's closed loop. The first packet after a reset: its strobe now
  always stamps before its end.
- **Confirmed sound:** a verdict and a declaration in one tick, overrun and watchdog ends,
  `wr_off`'s 17 bits to 16, close declarations, resets in flight; no later packet can stamp
  first (rule 5, a stronger reason than the first G0 gave); overlapping frames at 0 to 15 dB
  gave no decoded end without its stamp; the gate numbers reproduce.

- **Recheck of the fix (same reviewer):** the pause swept from 150 samples before to 120 after
  the frame's end, four frames, 200 and 3000 clocks: every age exact, no stale stamp. Two low
  findings: a strobe with tag 0 after a reset and before any declaration stamped from
  `wr_off`, which has no reset, where the model stamped from sample 0 (fixed: no stamp in
  either before the first declaration since reset); and the negative age below (open).

### Open

- **A negative age wraps** (the recheck): with the ADC paused within the frame's last few
  samples (inside BACKOFF), `rx_data` can end the frame before its nominal end is written;
  `rx_age_valid` with `rx_age` = 65 533 for −3, which the MAC cannot tell from about 3.3 ms.
  A real ADC does not pause mid-frame; the founder's decision 2 says wrapping, no saturation.
  For the founder: keep, or saturate a "negative" age (above, say, 2^15) to 0.
- The RTL benches pause the ADC for 1 or 2 clocks only (`tb_idle`); the long pause is held
  in the model's closed loop, and `handoff` binds the RTL's stamp to the model's cycle by
  cycle.
- The age leaves out the tracker's σ and the sample clock's drift (decision 4). If the MAC's
  SIFS timing needs better than the ±18 samples of the standard's ±900 ns, σ can be added
  in `rx_data` later without changing the interface.

## 2026-11-25 · the schedule restated for the pipelined tracker

The founder's choice of 2026-11-25 (`rx_track.md`, `rx_channel.md`) pipelined two products:
- `rx_track`'s multiplier now reads a product three edges after issue. Its constants in
  `radio_phy::rx_data` move: θ0 7 / 4, the requests T + 7 / T + 11, λ T + 15, G0 C + 9,
  SIGNAL's end G1 + 13 / + 3, the fit G1 + 13, θ 6 after the fit's done / G1 + 4.
- `rx_channel`'s pipelining moves nothing.

**The hand table** (ADR 0010's case, `g2_rx_data_schedule`) was re-derived by hand before the
model was changed, and the gate failed until the model matched:
- SIGNAL's verdict is unchanged (481): it waits for the soft values, not for the step.
- The data symbol: T 423, outer taken 431, inner 449, G1 468, the fit 482 to 508, θ 514;
  the data's scale 509 to 529; φ 524 to 543; the first soft value 551.
- The last octet and the end come at **910** (was 905), so the latency is +5 clocks.

**Cadence.** 245 clocks a symbol at every rate (was 240). The step with its division takes 91
clocks (was 86). That is still 2.6 times real time.

**The RTL**, `make -C hw rx_data` on the regenerated vectors: 57 runs, 0 mismatches. The top
level follows θ by its signals, so it needed no change.

**Review** (independent, 2026-11-25): no defect. The reviewer traced every stall, drop and
path of both FSMs, proved the half-product split exact mod 2^68, recomputed the hand table
from the module's rules (all entries agree), and found the bench checks each edge exactly.
Docs only: the old latencies in the G0 tables and the BACKLOG marked superseded.

## 2026-11-25 · the schedule restated for `rx_symbol`'s registered reads

`rx_symbol`'s pil_valid is now 10 edges after its triggers (`PIL` = 10 in `radio_phy::rx_data`;
`rx_symbol.md`, same date). The hand table of ADR 0010's case was re-derived by hand before
the model was changed:
- SIGNAL's pilots 294, T 296, φ 352 to 371, the first soft value 379, the steps 429 to 452;
- **the verdict is registered on 482** (seen in 483; it was 481);
- the data symbol: pilots 422, G1 469, the fit 483 to 509, θ 515, the scale 510 to 530, φ 525
  to 544, the first soft value 552;
- **the last octet and the end on 910** (seen in 911).

The cadence is **246 clocks a symbol** (the pilots one edge later). At 1dd55ed:
`cargo test -p radio-phy --test g2_rx_data_schedule` 11 of 11; `make -C hw rx_data` on the
regenerated vectors 58 runs, 590 038 cycles, 0 mismatches; `scripts/check.sh` green. The
independent review recomputed every row of the hand table and the cadence: all agree.

## 2026-12-02 · the reader's ready formed for both cases of a window's end, no change of function

**Why.** In the receiver whole from 9c206af (`silicon_probe.md`, 2026-12-02, `a1_rx_all` and
`a2_rx_all`) the one failing endpoint of each run is `in_ready`'s register, from `sigma_q`
or `base_q`: −0.04 and −0.14 ns, 46 and 50 pins. The chain is the window's start
(`base_q + σ`), its comparison with the beat count (`win_last`), the state after the
window (`base_d`, `free_d`, `idx_d`, the flush count), a second sum (`base_d + σ`) and the
comparisons of the ready, one behind the other in a cycle.

**The change** (`hw/rtl/rx_data.sv` only; this entry's commit, on 25c212b). The
state after a window's end (`idx_w`, `base_w`, `free_w`, `fft_cnt_w`, `wd_w`) is formed
whether or not a window ends; the ready is a function `ready_of` of that part of the state,
evaluated for no window's end (`ready_0`, the state as it is; window 0 at a first beat) and
for one (`ready_1`), and `win_last` selects. `drain_d` likewise (`drain_0`, `drain_1`).
`win_last` and the two readies are then side by side, and one selection follows. No
register, port or cycle is changed; every `_d` is the same function of the state as before.

**Gates.** `make -C hw lint` clean; `make -C hw rx_data`: 58 runs, 590 038 cycles, 189 793
beats, 10 011 events, 59 ages, 0 mismatches (the vectors are not regenerated: nothing in
the model changes).

**Mutants** (private copies of `hw/`, one change each, `make -C hw rx_data`): 17, of which 9
fail the gate and 8 pass it and are argued equivalent below. Two (the ready always one of
its two) failed in lint only at first and were made again in a form that lints; the table
has their second result.

| Mutant | Result |
|---|---|
| the ready's selection exchanged | the bench's stop (a sample into the FFT's skid) |
| the ready always `ready_1` | the gate fails (no mismatch count printed) |
| `drain_d` always `drain_1` | 1160 mismatches |
| `ready_0` with the flush count not stepped (`fft_cnt_q`) | 611 mismatches |
| `ready_0` with `drain_q` for `drain_0` | 154 mismatches |
| `ready_1` with the old `free_q` | 616 mismatches |
| the flush 63 for 64 | the bench's stop |
| `free_w` without its less one | 786 mismatches |
| `base_w` + 79 for + 80 | the bench's stop |
| **the ready always `ready_0`** | **passes** |
| `drain_d` always `drain_0` | passes |
| `ready_0` with the old window at a first beat | passes |
| `ready_1` with `drain_0`, with the old base, with the old window, with the flush count as stepped (four) | pass |
| `wd_w` stepped from window 2 (SIGNAL's) | passes |

**What the survivors say: at a window's end the ready is 1 whichever way it is formed.**
On the cycle of a window's 64th sample the beat count after the edge is the window's
start + 64. From the state after the window (`ready_1`): windows 0 to 2 are always ready,
and for a data window the count is under the next window's free beats (start + 79, or 223
against 208 after SIGNAL's). From the state before it (`ready_0`): the count is not the
window's own start, and the θ and the verdict this window waited for have been seen. So
`ready_1` is 1 there and `ready_0` is 1 there, the selection cannot be told from either
input by any packet, and the gate cannot bite it: these are equivalent by the reader's
invariants, not gaps of the vectors. The argument takes the θs counted to be the open
packet's own, one a window complete. Likewise `drain_q` a cycle late is read by nothing
(the next window is 16 beats on, and the ready takes `drain_0` itself); a first beat with
the old window finds 1 beat against free beats of 223 or more once a packet has run
(`idx_q` and `free_q` have no reset value: before the first packet that mutant rests on
the simulator's zeros, and the code as it is does not, taking window 0); SIGNAL's window ends long
before the verdict that `drain` waits for.

It follows that the ready could be `ready_0` alone, with `win_last` out of its cone
altogether. That is not done here: it would rest on the argument above, where the
selection is the old function by construction. It is the next step if the selection is
still the least path.

**Review** (independent, 2026-12-02): no defect. The reviewer read every next-state
signal against the old code and compared the two next-state blocks as combinational
modules over 60 million random states and inputs (2.6 million window ends, 6.7 million
first beats): 0 differences, and two of the mutants above differ there (free state, not
the reader's reachable one). It found no counter-example to the argument above. Taken
from it: the stepped flush count has one name (`fft_cnt_s`), `ready_of`'s place in the
block is stated, and the two assumptions above.

**Not shown.** That the path is gone: no run of the block alone is made (the reader is
the top level of `rx_data`, a run of hours either way); the whole from this tree is
`c1_rx_all` and `c2_rx_all`, `silicon_probe.md`. The equivalence of the eight survivors
is an argument, not a proof (no formal property yet).

## 2026-12-03 · the end by a mark from the steps expected before a window's end, no change of function

**Why.** In three of four runs of the receiver whole (`silicon_probe.md`, 2026-12-03, `g1`,
`g2`, `h4`) the least path between flip-flops is `sigma_q` → `mend_q`, `ended_q`, `mark_q`:
−0.07, −0.31 and −0.08 ns, 43 to 46 pins. The chain is the window's start (`base_q + σ`),
its comparison with the beat count (`win_last`, on a slow cell), the steps expected after
the window (`exp_d + ndbps`), their comparison with the steps decoded, and the end by a
mark.

**The change** (`hw/rtl/rx_data.sv` only). The steps expected are named after the verdict
(`exp_v`) and after a data window complete as well (`exp_w`, formed whether or not one
is); `exp_d` takes `exp_w` at a window's end, as before by a sum behind `win_last`, now by
a selection. The end by a mark (`mend_d`) reads `exp_v` through a function `mend_of`, not
the steps after `win_last`. No register, port or cycle is changed.

**Why `exp_v` is the same there.** `mend_d` is 1 only with `mark_d`. A window completes
only on a sample taken (`t_samp`) from an open packet (`open_q`). `mark_d` is 1 either by
this cycle's beat being a mark (`t_mark`, then no sample is taken) or by `mark_q` without
a first beat; and `mark_q` is never 1 with `open_q` (a mark clears `open_d` where it sets
`mark_d`; only a first beat sets `open_d`, and it clears `mark_d`; reset has both 0). So
in a cycle with `mark_d` there is no `win_last`, and `exp_d` there is `exp_v`. An argument
from the code, not a formal property (the repository has no formal flow yet). The review
compared the reader of main and of this commit cycle by cycle under random stimulus, the
sub-blocks' outputs free (80 million cycles from reset, 50 million from arbitrary states
with that invariant): no difference in any register, next state or output, and no cycle
with `win_last` and `mark_d`; its harness is not in the repository.

**Gates.** `make -C hw lint` clean; `make -C hw rx_data`: 58 runs, 590 038 cycles, 189 793
beats, 10 011 events, 59 ages, 0 mismatches (vectors not regenerated: nothing in the model
changes). `scripts/check.sh` green.

**Mutants** (private copies of `hw/`, one change each, `make -C hw rx_data`): 13 (the
last is the review's). One
(`exp_d` not stepped at a window) failed in lint only at first and was made again in a form
that lints; the table has its second result.

| Mutant | Result |
|---|---|
| `mend_d` from `exp_w` | 2013 mismatches |
| `exp_d` not stepped at a window's end | 487 mismatches |
| `exp_d` stepped without a window's end | 1814 mismatches |
| `exp_w` with the registered `ndbps_q` | 312 mismatches |
| the pause since the last step 4 for 5 | 112 mismatches |
| the steps compared less one | 2013 mismatches |
| `exp_w` stepped from window 2 (SIGNAL's) | passes |
| `exp_w` without `vseen_d` | passes |
| `exp_w` without `vok_d` | passes |
| **`mend_d` from the registered `exp_q`** | **passes** |
| **`exp_v` from `exp_q` (before the verdict's update)** | **passes** |
| no steps expected: the end at once, whatever `s_valid && mark_q` | passes |
| **no steps expected: never the end** | **passes** |

- **Four are equivalent.** The verdict is not seen before SIGNAL's window is complete
  (`rx_signal`'s, taken as given here), so window 2 never ends with `vseen_d`; `vok_d` is
  not 1 without `vseen_d`; after a failed verdict the steps expected are read by nothing
  (`mend_d` needs `vok_d`; one verdict a packet). The first was in the code before
  (`idx_q >= 3`) and passed then too (2026-12-02's `wd_w` from window 2). The fourth:
  where no steps are expected and `s_valid && mark_q`, the verdict is good and no data
  window is complete (else it sets the steps), so `end_at_v` is 1, `rx_end` with it, and
  the end by a mark is held off by `!rx_end` already: `!(s_valid && mark_q)` is 1 wherever
  it is read.
- **Three pass through holes of the vectors that were there before the change.**
  - *The end with no steps expected is in no run* (the review's mutant, that end never
    given: 0 mismatches; of the vectors' ten ends by a mark two are before SIGNAL's window
    and eight with steps expected). The run missing: a mark's beat after a good verdict
    and before data window 1 is complete.
  - *The steps expected in the verdict's own cycle* (`mend_d` from `exp_q`; `exp_v` from
    `exp_q`): they differ from the code only where the verdict sets the steps for a window
    complete before it and a mark's beat is taken in that same cycle. The run missing: a
    mark in the verdict's cycle after data window 1 (a pace search in `rx_data_vec.rs`, as
    `window-at-verdict`'s). The same mutation of the code before this change is not bitten
    either.
  - **Open, in `BACKLOG.md`'s R0-09 line: both runs, before R0-09 is called done.**

**The receiver whole** (`silicon_probe.md`, 2026-12-03, `i1` to `i4`): no path from
`sigma_q` among the forty listed in any of four seeds; two seeds close setup.

**Review.** The independent pre-PR review's findings are in the PR.

## 2026-12-12 · the runs missing from the vectors: a mark with no steps expected, a mark in the verdict's cycle

Open since the entry of 2026-12-03: three mutants of the end by a mark passed through
holes of the vectors. No change of the RTL or of the model; `rvec rx_data` gives three
more runs and requires them.

**Test first.** `rx_data_vec.rs` counts, for every mark of a run, its own packet's good
verdict and data window 1: `mark_no_steps` (the mark taken after the verdict's cycle with
that window not complete), `mark_at_verdict` (the mark taken in the verdict's cycle with
that window complete before it) and `mark_at_verdict_early` (in the verdict's cycle, that
window not complete), and `rvec rx_data` fails when one is 0. With the 58 runs as they
were and the first two counted: `a case not covered: … mark_no_steps: 0,
mark_at_verdict: 0`.

**The runs** (each from the 300-octet frame at 6 Mb/s that the cuts use, followed by the
frame that decodes; each found by a search that fails the generator when it finds none):

- `mark-no-steps-242`: a beat every 8 clocks, the mark after 242 beats (`Overrun`). At
  that pace the verdict comes while data window 1 fills (cycle 1932); the cuts from 231
  to 241 put the mark before it, 242 is the first after (taken in cycle 1936).
- `mark-at-verdict-290-483`: a beat a clock to beat 290 (data window 1's last beat is
  287, taken in cycle 335), then the mark (`Acquisition`) offered and taken in cycle 483,
  the verdict's own. The next frame's beats follow a clock apart.
- `mark-at-verdict-250-483`: the same with the cut at beat 250, data window 1 not
  complete: no steps expected and the verdict in the mark's own cycle (the independent
  review's case; the first draft of this entry had it under "not shown").

The three are the last runs of the file: a run's `adc_count` starts from the number of
runs before it, and the 58 runs before are as they were, line for line (`git diff` of
`hw/vectors/rx_data.txt` removes no line). `make -C hw vectors`, then `make -C hw rx_data`:

```
rvec rx_data: Cover { runs: 61, beats: 193977, ends: [60, 2, 5, 3, 12], octets: 10092, waits: 1725, early: 450, late: 450, drop_takes: 1, window_at_verdict: 1, theta_before_verdict: 14, mark_no_steps: 1, mark_at_verdict: 1, mark_at_verdict_early: 1, ages: 62, age_wraps: 20 }
rx_data G3: 61 runs, 605818 cycles, 193977 beats, 10329 events, 62 ages, 0 mismatches
```

**Mutants** (each on a private copy of `hw/`):

| Mutant of `rx_data.sv` | Before | Now |
|---|---|---|
| no steps expected: never the end (`mend_of` returns 0 for `exp == 0`) | passes (2026-12-03) | 626 mismatches, the first in `mark-no-steps-242`, cycle 1937: `rx_end` 0 for 1 |
| `mend_d` from the registered `exp_q` (`mend_of(exp_q)`) | passes (2026-12-03) | 14 mismatches, the first in `mark-at-verdict-290-483`, cycle 484: `rx_end` 1 for 0 |
| `exp_v` from `exp_q` | passes (2026-12-03) | 14 mismatches, the same run and cycle |
| no steps expected: `!s_valid` for `!(s_valid && mark_q)` | passes (58 runs, 0 mismatches, run today on the vectors of main) | 14 mismatches, the first in `mark-at-verdict-250-483`, cycle 484: `rx_end` 0 for 1 |

The second and third are one difference at the one place where `exp_v` is read with a
mark, so the same run bites both the same way.

**Not shown.** A frame of one data symbol with a mark in the verdict's cycle
(`wd_q < symbols_d` false: `mend_of` is not read); the counters would count such a run,
the searches here use a frame of 101 symbols. The four mutants argued equivalent on
2026-12-03 stay argued.

**Review.** The independent pre-PR review found no error; from it: the runs put last, the
third run and its mutant.

## 2026-12-16 · G0 · R0-17 gate 4: the data path over N chains (`rx_data_n`)

ADR 0013's last gate: the slices and the back half together, on whole packets. The blocks are
in place: `rx_channel_n`, `rx_symbol_n` and `rx_track_n`, each with G3 over N chains, plus the
pilots' ready.

**The interface.**
- One hand-off stream per link, carrying N samples a beat, in lockstep: one `in_valid` /
  `in_ready`, one end mark, one first-beat tag and carrier word.
- The chains' map `xcvr[N]` is held through a packet, and T is the largest entry + 1.
- Which front places the window and sets the carrier offset is not this gate's question.
  It is ADR 0013's open item, now a question to the founder (Q12, recommendation: one master
  chain). Either answer gives the data path this interface, so the benches give the stream
  as the model does.
- N = 1 is `rx_data` itself, unchanged to the bit and to the cycle: `rx_data` becomes the
  wrapper, as `rx_channel`, `rx_symbol` and `rx_track` did.

**The model** comes first, in two parts.
1. `RxDataFixed` over N (the stream model): beats of N samples. Its arithmetic is
   `link_from_bins`, `link_tracker_constants`, `link_symbol_from_bins` and `step_link`; at
   N = 1 these are `channel_with`, `tracker_constants`, `symbol_with` and `step`. Its
   events are the same.
   - G2 with the whole-buffer decoder: on whole packets, the same events and octets as
     `decode_ppdu_link` (`rxlink`'s frames), as `RxDataFixed` has with `decode_ppdu_fixed`
     today.
2. `RxDataSchedule` over N (the cycle model): the blocks' extra clocks over T, as their G3s
   fixed them:
   - the channel: quotients 1 to 3 come 6T edges later at T > 1;
   - the symbol: 71·(T − 1) clocks more per symbol, and SIGNAL's pilots in T beats;
   - the tracker: its requests 8·(T − 1) edges later;
   - the pilots' ready.
   - The real-time check: every data symbol's work fits its 80 samples at the clock ratio, up
     to T = 6 (`rx_symbol_n`'s G0: 570 to 635 of 640 clocks).

**G3** (`make -C hw rx_data_n`, N = 2, 4, 8): `rx_data_n` at its pins against the two models,
a cycle at a time. The streams are `rxlink`'s frames (static TGn D per chain, ±40 ppm, the
window known), with random stalls and the hand-off's marks as in `tb_rx_data.cpp`. `rx_data`
(N = 1) keeps its gate and its output line.

**Mutants**, at least:
- a chain's samples to the wrong slice;
- the map read once per link rather than held;
- the pilots' ready ignored;
- T taken as NTX rather than from the map;
- SIGNAL's verdict waiting on one transceiver only.

**Open.**
- Q12: the front over N chains.
- The probe of 8 chains through the open flow (area; ADR 0013's consequence).

## 2026-12-16 · G2 · gate 4's first model: the stream over N chains (`RxDataFixed::new_link`)

**The model.** `RxDataFixed` takes a link's stream: `LinkBeat`, N samples a beat in lockstep,
with `new_link(…, transceiver)` setting the chains' map.
- The training field and each window are kept a chain's at a time.
- Over N > 1, the channel is `estimate_link_fixed` and each symbol `symbol_soft_link`, as
  `decode_ppdu_link` does.
- With one chain the model keeps `channel_with` and `symbol_with`, so `push` is unchanged.
- A beat with another number of samples is dropped.

**Gate** (`cargo test --release -p radio-phy --test g2_rx_data_link`):
- `one_chain_is_the_one_chain_stream`: `push_link` over `[0]` gives exactly `push`'s events
  (3 rates × 2 SNRs).
- `the_link_stream_decodes_what_the_link_buffer_decodes`: 6 maps (2 on 1, 2 on 2, 4 on 2,
  4 on 3, 8 on 4, 8 on 6) × 3 rates (6, 24, 54 Mb/s) × 5 SNRs (−8 to 25 dB), each chain in its
  own three-tap Rayleigh fading with its transceiver's wandering phase. The stream's end and
  octets are the whole-buffer decoder's in every case: **90 frames**, of which 49 decoded
  right, 11 SIGNAL failed and 5 truncated (a SIGNAL decoded from noise to a frame longer than
  the stream).
  - The first draft of this test took a truncated frame for a SIGNAL failure. The stream
    ends `Truncated`, as ADR 0010's Context 3 settles and `g2_rx_data_stream.rs` already
    compares; the test now maps it that way.
- `g2_rx_data_stream` and `g2_rx_data_schedule` pass unchanged.

**Mutants** (restored with `cp` and a new mtime). Both fail the link test and pass the
one-chain one:
- the chains' windows reversed in the symbol step;
- the link's channel taken from chain 0's training field for every chain.

**Next:** `RxDataSchedule` over N (the cycle model), then `rx_data_n`.

## 2026-12-16 · G2 · gate 4's second model: the cycle model over T (`RxDataSchedule::new_link`)

**The model.** `RxDataSchedule::new_link` and `take_link` take the link's beats. Each block's
latency over T is the one its own G3 fixed; at T = 1 every term is zero.
- `rx_channel_n`: the outer, inner and variance quotients 6T later.
- `rx_symbol_n`:
  - pilots in T beats, and the tracker's step from the last beat;
  - beat 0 waits for `pil_ready`: the trigger is no earlier than the last step's start + 8T
    (from `rx_track_n`'s states: A0 to A7 once per set, `pq_full` cleared in A8);
  - the φ requests 4(T − 1) later, back to back (below);
  - the first soft value T − 1 later, one subcarrier every T clocks, and the slot read until
    the first + 47T − 6.
- `rx_track_n`: the outer and inner requests and λ 8(T − 1) later.

**What the model found: the CORDIC's order at T = 6.** `rx_symbol_n` asked φ_t on
φ_(t−1)'s edge. The CORDIC is free one edge before that, and a tracker request waiting in
that cycle was taken between two of the symbol's angles. At T = 6 the first data symbol's
outer request (edge 476) falls inside SIGNAL's six-angle chain (to edge 480). The model takes
requests in program order, so it flagged "CORDIC requests out of the schedule's order".

**The fix, in the RTL.** φ_t's operands are transceiver t's own pilot sums and do not wait
for φ_(t−1).
- `rx_symbol_n` now raises request t on the edge that takes t − 1's, and holds it until
  taken. The CORDIC takes it in t − 1's answer cycle. `cordic_share` gives the symbol block
  priority, so no tracker request comes between.
- The chain is one clock shorter per extra transceiver.
- Request and answer are counted apart (`cq`, `ct`), and the state R_ANG is gone.
- At T = 1 nothing changes.
- The model takes the same rule.

**Evidence** (`make -C hw rx_symbol rx_symbol_n`):
- `rx_symbol` (one chain): the same line, 326661 edges, 0 mismatches.
- `rx_symbol_n`: 0 mismatches at NCH 2, 4, 8.
- The bench's rule is now "transceiver t's request on the edge that takes t − 1's", and
  takes are counted on their own: a take can come in the previous answer's cycle.
- Mutant: the old RTL, which asked on φ's edge, against the new bench: 135 mismatches.

**The gate** (`cargo test --release -p radio-phy --test g2_rx_data_schedule_link`). Seven maps
from T = 1 to 6, on 1 to 8 chains, 400-octet frames at 6 and 54 Mb/s, a beat offered every
cycle. In every case: no violation, the octets are the frame's, and the end is `Decoded`.
The steady period of a data symbol, θ to θ:

| T | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| clocks | 246 | 255 | 264 | 288 | 358 | 428 |

The budget is 640 clocks: 80 samples at 8 clocks a sample. The period is the same at both
rates.
- `g2_rx_data_schedule` (one chain, ADR 0010's table worked by hand) passes unchanged.
- `make -C hw vectors` changes nothing.
- Mutant: the φ chain with its old gap fails at T = 6 with the CORDIC-order violation.
- The schedule's other T terms are checked against the RTL by `rx_data_n`'s G3, the next
  step.

## 2026-12-16 · G3 · gate 4: `rx_data_n` over 2, 4, 8 chains

**The RTL.** `hw/rtl/rx_data_n.sv` (parameters NCH and NTX) is `rx_data`'s former body with
the per-chain parts widened:
- one `fft64` per chain, all in step, with chain 0's valid and bin index standing for all;
- `rx_channel_n`, `rx_symbol_n` and `rx_track_n` in place of the one-chain blocks;
- the map `xcvr[NCH]` as a port, held through a packet. T − 1 is its largest entry (for
  `rx_track_n`; the other two read T from the map themselves);
- `pil_ready` from the tracker to the symbol block.

The reader, the CORDIC and divider sharing, the back half and the MAC's events are
untouched. `rx_data.sv` is now the wrapper with NCH = NTX = 1, as `rx_channel`, `rx_symbol`
and `rx_track` are.

**The vectors** (`rvec rx_data_n`, `hw/vectors/rx_data_n.txt`, 7.1 MB). The format is
`rvec rx_data`'s, plus an X line (N, T, the map) and N (re, im) pairs per sample. The writer
(`run_split`) is now shared with `rvec rx_data`; `rx_data.txt` and `rx_top.txt` are
byte-identical. For N = 2, 4, 8, the maps of `rx_symbol_n`'s vectors (T from 1 to 6), 63 runs
in all:
- a short frame at a beat a cycle;
- a frame at the antenna's pace (8 clocks a beat) at ±40 ppm, then the next packet aborted
  (Acquisition) mid-data;
- one of: a frame cut short (Stopped), noise (SIGNAL fails, or passes by chance and ends
  truncated), no clock ratio, or a pace that changes mid-frame;
- three long frames (6 Mb/s, 800 octets, ±60 ppm): the windows move both ways.

Each chain has its own two-tap channel at 25 dB, with the carrier offset of the clock's
oscillator removed by the first beat's CFO word, as the hand-off's NCO does. This is not
the G0's TGn D: the gate needs the models' coverage, not the channel's realism.

Coverage: 51 decoded, 4 SIGNAL failed, 8 truncated, 20 aborted; 1388 waits; 330 windows
early and 165 late; 51 ages, 12 of them wrapping. Seed zero is not covered over N: the
octets block is shared and unchanged, and `rx_data`'s gate covers it.

**Evidence** (`make -C hw rx_data_n`, 0 mismatches at every N):

| NCH | runs | cycles | beats | events |
|---|---|---|---|---|
| 2 | 22 | 215442 | 47921 | 2523 |
| 4 | 22 | 221171 | 48321 | 2394 |
| 8 | 19 | 190435 | 43657 | 2079 |

- `make -C hw rx_data`: the same line as on main, 61 runs, 605818 cycles, 0 mismatches.
- Lint is clean at NCH 1, 2, 4, 8.

**Mutants.** Each was restored with `cp` and `touch`, and `cmp` confirmed the restore.

| Mutant | Result |
|---|---|
| RTL: chain samples rotated by one slice (the G0's "wrong slice") | NCH 2: 0 (a swap of two chains is a relabelling, and the combining is symmetric); NCH 4: 14 mismatches |
| RTL: T taken as NTX rather than from the map | NCH 2: 5604 |
| RTL: the soft pass after the first transceiver's phase only | NCH 2: 2158 |
| RTL: `pil_ready` tied high | survives at every N: equivalent here, see below |
| Model: the tracker's 8(T − 1) dropped from the outer request | 191 / 269 / 202 |
| Model: the soft values' T − 1 dropped | 2814 / 5903 / 2932 |
| Model: the channel's 6T dropped | identical vectors: not observable here, see below |

- **`pil_ready` is equivalent inside `rx_data_n`.** Data window k waits for θ of symbol
  k − 1 (+2), and θ comes at least 91 edges after that symbol's step starts. Symbol k's
  pilots therefore come after the tracker's sets are free (step + 8T, at most 48). The
  interlock is kept for the block's own contract, and `rx_symbol_n`'s bench exercises it.
- **The channel's 6T is not observable here.** The quotients arrive hundreds of clocks
  before SIGNAL's step needs them. `rx_channel_n`'s G3 checks their edges.
- **The G0's "map read once per link" was not run.** The bench sets the map before each
  run's reset, so a latch at reset or at a link's first beat would pass. The model fixes
  the map for a schedule's life. A map changed between packets without a reset is not
  specified yet; it stays open, together with Q12.
- **The G0's "SIGNAL's verdict waiting on one transceiver only"** is the soft-pass mutant
  above: SIGNAL is the first symbol through it.

**Open.**
- The 8-chain probe through the open flow (area; ADR 0013's consequence).
- Q12, the front over N chains.
- A map changed between packets.

## 2026-12-27 · G3 · `cordic_iter`: the half turn inside the first micro-rotation

**Why.** The cycle after a request is taken did three things to the operands: the normalisation (a leading one over 35 bits and two shifters), the half turn (two negations, a carry chain each) and the choice of what x and y take. In two layouts of the whole with this source, `co16` (−0.03 ns at 160 MHz) and `co17`
(−0.05, the same netlist with another placement seed), the one path that missed was this one, each time the only endpoint.

**What.** The normalised operands go into x and y as they are. Only in the first micro-rotation can x be negative; there the shift is 0, so the turned vector's sums are ±x ± y of the vector not turned, and the angle's top bit is flipped. No output and no clock moves; ADR 0010 and 0012 stand.

**Evidence.**
- `make -C hw cordic_iter cordic_arb lint`: 0 mismatches over the committed vectors (6 196 cases; 2 951 and 3 038 angles).
- SAT (Yosys): the new first step equals the old half turn and first step for every x, y and table angle, −2^17 left out, which a normalised operand (at most 2^15 in magnitude) never is. The miter was a temporary one.
- Mutants, each refused by `cordic_iter`: no turn (2 127 mismatches), the angle's bit not flipped (2 981), the turned y's sign read the wrong way (2 076), each of the two carries of a double negation left out (345, 4 633).

**Speed,** the block alone (the flow's speed script, placed and repaired at a 3.5 ns clock, no clock tree, wires estimated), worst path between registers: 4.02 → 3.57 ns with `IN_REG = 1` (the data path's), 4.08 → 3.57 with 0 (the front's two). Cells 0.0436 → 0.0411 mm² and 0.0344 → 0.0363.

**In the whole, `co18_rx_all`** (`co16` with this block and nothing else, the same seed; with the decoder of blocks of 16 and the data path's clock gate, both merged after this): **closes with +0.11 ns** at the typical corner. The CORDIC is not among its twelve worst paths. No setup, hold, routing or antenna violations; hold with the
blocks' pins, worst: +0.34 typical, +0.21 fast, +0.41 slow; setup at the slow corner −3.65. Its netlist (`gd6`): `g3.sh rx_top` 0 mismatches. One seed: `co16` and `co17` missed without the change. A layout with this change alone was not made.

## 2026-12-29 · G3 · `rx_data_n`: the wide registers under enables of their own

**Found** beside the hand-off's counters (`rx_front.md`, the same day): behind the second gate opened by the reset alone were 122 flip-flops of the data path's control, clocked through the whole of a packet: `n_q`, `got_q`, `exp_q`, `sigma_q`, `thetas_q`, `symbols_q`, the sample register, and two short counters.

**What.** The wide ones, and `ndbps_q`, are in an `always_ff` of their own. Each enable covers every cycle in which the next state differs, and is formed from the beat and the strobes, not from `win_last`, which comes late. The two short counters (11 flip-flops) stay as they were. No output and no cycle changes.

**Evidence.**
- `make -C hw lint rx_data rx_data_n rx_top rx_top_n`: 0 mismatches (1, 2, 4 and 8 chains).
- Mutants: 11, each refused by `rx_data` (one, as in the hand-off, first stopped by lint only and written another way).
- **Review** (the same reader): no fault. Old and new in lockstep, 24 runs of 4 million cycles with 1, 2, 4 and 8 chains: no difference from the change; the state registers' enables were never low with a next value that differed.
- Gated netlist `gd13` (with the hand-off's change): 422 clock gates; 11 flip-flops left behind the gate opened by the reset. `g3.sh rx_top`: 0 mismatches, refused with the gates held open.
