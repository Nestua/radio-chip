# Gate journal: PPDU builder

Block: complete 802.11a/g PPDU — short and long training fields, SIGNAL, DATA (SERVICE, PSDU,
tail, pad; scrambling, coding, puncturing, interleaving, mapping, OFDM) (IEEE 802.11-2020
§17.3.2–17.3.5). Model: `crates/radio-phy/src/ppdu.rs`. Composes R0-01…R0-05 and R0-11.

## 2026-11-17 · G0 · first commit
- Frame: STF 160 + LTF 160 + SIGNAL 80 + N_SYM · 80 samples, no transition window.
- STF: S_k = √(13/6)·s·(1+j) on k = ±4…±24 (step 4), 64-point IFFT, repeated (period 16) over
  160 samples. LTF: L_(−26..26) ±1, GI2 = last 32 samples, then the symbol twice.
- SIGNAL: RATE R1…R4 (R1 first), reserved 0, LENGTH 12 bits LSB first, even parity over bits
  0…16, 6 tail zeros; BPSK rate 1/2, not scrambled, pilot polarity p_0.
- DATA: SERVICE 16 zeros + PSDU (octets LSB first) + 6 tail + pad zeros to N_SYM·N_DBPS,
  N_SYM = ⌈(16 + 8·LENGTH + 6)/N_DBPS⌉; scrambled with the given seed, then the tail reset to 0;
  coded and punctured continuously; interleaved and mapped per symbol; symbol k uses p_(k+1).
- RATE bits: 6 = 1101, 9 = 1111, 12 = 0101, 18 = 0111, 24 = 1001, 36 = 1011, 48 = 0001,
  54 = 0011 (transmission order). **Correction during this gate:** the first draft took a table
  from OpenOFDM's hardware-LUT generator (`gen_deinter_lut.py`), which lists the same bits
  mirrored; the full decode read our 6 Mb/s frames as 36 Mb/s and the reverse, and failed every
  rate whose bits are not palindromes. The receiver's own table (`decode.py`) and the decode now
  agree with the values above.

## 2026-11-17 · G1 · first commit
Commands: `cargo test -p radio-phy --test g1_ppdu --test g1_ppdu_openofdm_decode`
References:
1. OpenOFDM receiver tables (Apache-2.0, commit ea638eb), printed unmodified
   (`tools/ref/preamble_openofdm.py` → `tests/fixtures/preamble_openofdm.txt`): the long-
   training samples and one short-training period in the 3-decimal format of the standard's
   annex, and LTS_REF. Least-squares fit of our fixed-point fields to them: **scale 0.9998
   (STF) and 0.9997 (LTF), residual 0.59 % and 0.43 %** — same shape and same absolute level, no
   correction factor (sample 0 of the LTF is excluded: the annex shows it windowed). LTS_REF
   equals our L_k on all 52 subcarriers.
2. Structural rules: SIGNAL layout and parity for every rate and edge lengths; N_SYM; DATA
   stream = scrambled SERVICE+PSDU with the tail reset; frame length and field order.
3. **OpenOFDM decodes our whole frames**: `rvec ppdu-frames` (3 frames per rate: 1, tens and
   hundreds of octets, random PSDUs and seeds) → int16 IQ file → `Decoder.decode_next` run
   unmodified (`tools/ref/ppdu_decode_openofdm.py`, `python:2.7-slim`, numpy 1.16.6, its bundled
   CommPy for Viterbi; matplotlib and wltrace's dot11 parser stubbed) →
   `tests/fixtures/ppdu_decode_openofdm.txt`. Run natively on the build server (x86; 4.5 min
   for 24 frames — the pure-Python Viterbi is slow under emulation on the Mac). The test rebuilds
   every frame bit-exactly (FNV-1a hash) and checks the verdict: **SIGNAL rate, length and parity
   correct on 24/24; PSDU octet-exact on 23/24, at all eight rates** — including 2/3 and 3/4
   puncturing, which closes R0-02's open question about the patterns.
Result: 7/7 pass. Test-first: the six structural/preamble tests failed against the stub.

Known receiver limitation (the 24th frame): 9 Mb/s, 1 octet, only 6 pad bits after the tail.
OpenOFDM's Viterbi appends zeros and traces back from the end as if the encoder ended in the
zero state; our pad bits are scrambled, as §17.3.5.4 requires. Experiment on the build server
(scratch program, not committed): the same 1-octet PSDU at 9 Mb/s with eight seeds decoded on
4 and failed on 4, depending only on the pad values; 2–5 octet frames (10–34 pad bits) all
decoded. The gate therefore exempts at most one frame that both has < 12 pad bits at a
punctured rate and mismatches, and still requires its SIGNAL to decode.

Mutation check (each restored with `cp`):
| Mutation | g1_ppdu | decode |
|---|---|---|
| L_−26 sign flipped | 2 fail | fails |
| STF without √(13/6) | 1 fails | fails |
| STF bin +4 sign flipped | 1 fails | fails |
| SIGNAL parity odd | 1 fails | fails |
| Tail not reset after scrambling | 1 fails | fails |
| GI2 from the first half | 1 fails | fails |
| RATE bits mirrored (the real bug) | passes | fails |
| DATA polarity starts at p_0 | passes | fails |

## 2026-11-17 · G1 · the standard's worked example
Command: `cargo test -p radio-phy --test g1_annex_i1 -- --ignored`
Reference: IEEE Std 802.11-2024 Annex I.1 "Example 1—BCC encoding" (36 Mb/s, 100-octet PSDU,
"Ode to Joy"), from the user's personal copy via IEEE GET (ieeexplore 10979691). The PDF and the
extracted numbers stay in gitignored `target/ext/` (founder's decision 2026-11-17: commit the test
and the extractor, not the numbers). Extraction: `python3 -I tools/ref/annex_i1_extract.py
<pdf> target/ext/annex_i1.fixture` (`pdftotext -layout`, poppler). Table I-1 cross-checked
against the PSDU the test takes from I-13: 100/100 octets.
Result: 4/4 tests pass.
- SIGNAL: I-7 bits, I-8 coded, I-9 interleaved — bit-exact; I-10/I-11 within ±0.0005.
- DATA: I-13 (clear), I-14 (scrambling sequence = our seed 0x5D), I-15 (scrambled), I-16 (coded,
  rate 3/4), I-17/I-18 (permutations), I-19 (interleaved) — bit-exact; I-20 within ±0.0005.
- Whole PPDU, I-22…I-30, samples 0…880 (STF, LTF, SIGNAL, 6 DATA symbols): the annex applies the
  informative ½-weight window and overlaps one sample at each field boundary, so the test
  compares ½·(x[b] + x[b−64]) at b = 0, 160, 320, 400, …, 880 and plain samples elsewhere.
  Worst |ours − annex|: **0.00050 at W = 24** (the print rounding itself) and **0.00132 at the
  transmit W = 13**, over all 881 samples.
Mutation check (each restored with `cp`): 3/4 puncturing pattern changed → data and frame tests
fail; PILOT_BASE reordered → SIGNAL, DATA and frame fail; STF bin −24 sign flipped → frame fails
at sample 0; SIGNAL parity inverted → SIGNAL and frame fail.
This closes the transmit half of the R0 exit gate ("encodes the standard's worked example frame
bit-exactly"); the decode-back half waits for R0-07…R0-10.

## 2026-11-19 · G1 · R0-06b: Annex I.1 in CI, by hashes

Until today the strongest reference of the transmitter ran only where a licensed copy of the
standard was at hand (`g1_annex_i1`, `#[ignore]`d in CI). Decided by the founder on
2026-11-19 (ADR 0005, addendum): the repository holds the SHA-512 of each table, not the
tables; and, asked separately, the example's input (the 100-octet PSDU of Table I-1), without
which nothing downstream of the SIGNAL field can be computed.

- `tools/ref/annex_i1_hash.py` (CPython hashlib, run on the local fixture of
  `annex_i1_extract.py`) → `crates/radio-phy/tests/fixtures/annex_i1_hashes.txt`: the PSDU
  and 21 hashes, each over a canonical text of one table (bit tables by index, octet tables
  in transmission order, the composition of the two interleaver permutations I-17 and I-18,
  frequency-domain tables with X for an empty pilot, the nine tables of time samples; values
  with three decimals, −0.000 written 0.000).
- `tests/g1_annex_i1_hashes.rs` (runs in CI): the model computes each table from the PSDU,
  writes the same text and must reach the same hash. Hashing is `radio-capture`'s SHA-512
  (itself held to hashlib, `docs/gates/capture.md`), a dev-dependency inside the workspace.

| Test | Tables |
|---|---|
| `signal_field` | I-7, I-8, I-9 (bits), I-10, I-11 (subcarriers without and with pilots) |
| `data_bits_and_scrambler` | I-13, I-15, I-16 (864, 864, 1152 bits), I-14 (exactly one of the 127 seeds gives the sequence: 0x5D), I-17 ∘ I-18, I-19, I-20 |
| `whole_ppdu_is_the_printed_waveform` | I-22 … I-30: all 881 samples, 1762 numbers, equal to the print in every third decimal |
| `printed_waveform_decodes` | the receive half: that waveform (its hashes checked again inside this test), rounded to the printed digits, through `decode_ppdu` at five window positions gives the PSDU, 36 Mb/s, length 100, seed 0x5D |

**What the hash of the waveform rests on**
- It holds the 24-bit transmitter (`IfftConfig::with_word_bits(24)`): measured before
  writing the gate, the number of printed values the model does not round to is 303 of
  1762 at W = 13, 65 at W = 16, 3 at W = 20 and 0 at W = 24. The 13-bit transmitter of the
  design is still held to the print within its tolerance by the local gate only.
- The transmitter is integer arithmetic, so the text is the same on every machine. 12 of
  the 1762 values sit exactly on a rounding boundary of the print (dyadic values); the
  nearest other one is 2.4·10⁻⁷ from a boundary, about two LSB of the 24-bit word (both
  asserted by the test; the 12 round to the even digit, as the annex's print does). A change
  of the IFFT's rounding can therefore break a hash while the print still holds: the hash
  says "different", the local gate (`cargo test -p radio-phy --test g1_annex_i1 --
  --ignored`) says where and by how much. A false alarm is possible; a missed difference in
  a printed digit is not.
- Not hashed (the local gate does not use them either): I-2 … I-6 and I-12 (the preamble and
  SIGNAL in pieces: the time samples of I-4, I-6 and I-12 are those of I-22, I-23 and I-24
  but for the window ends; I-2, I-3 and I-5 are their frequency-domain values) and I-21.
  I-17 and I-18 are held as their composition only. So: 21 hashes for 22 of the 30 tables.
- A hash of a short table is not secrecy: I-7's 24 bits can be found by search. The tables
  are kept out because they are the document's text, and the model reproduces them anyway.

**Mutations** (each fails the tests named; `cp` + `touch` to restore)
| Mutation | Fails |
|---|---|
| encoder generator 171 → 175 (octal) | `signal_field`, `data_bits_and_scrambler`, waveform |
| scrambler x⁷ ⊕ x⁴ → x⁷ ⊕ x³ | `data_bits_and_scrambler`, waveform, decode |
| interleaver, second permutation off by one | `data_bits_and_scrambler`, waveform |
| sign of one pilot | `signal_field`, `data_bits_and_scrambler`, waveform |
| 16-QAM normalisation 1/√10 → 1/√9 | `data_bits_and_scrambler`, waveform |

**Pre-PR review (fresh agent), 2026-11-19:** the hashes come from the annex's fixture alone
(regenerated byte for byte, and rehashed from the raw strings with separate code); every
table of the local gate is covered. Corrected after it: the decode test now checks the
waveform's hashes itself (alone it had been a loop-back, as four of the five mutations
above showed: only the sibling test failed), the boundary figures are asserted, the list of
what is not hashed, the PSDU's provenance in the fixture header.

**Evidence** (commit 251fb6f and its review fix on `r0-06b-annex-hashes`):
`cargo test -p radio-phy --test g1_annex_i1_hashes` — 4 pass; the local
`g1_annex_i1 -- --ignored` — 5 pass on the same tree; `scripts/check.sh` green; this entry's
pull request.

## Open questions
1. Annex worked example: done (entry above, commit the test + extractor, numbers stay local).
   Keep in mind: the free public draft IEEE 802.11-99/107 (April 1999) is **not usable as a
   reference** — it predates the final 802.11a text (different short training sequence, LENGTH
   before RATE in SIGNAL). Only the published annex counts.
2. ~~Decode the exempt frame with our own Viterbi~~ — done in R0-10 (`g1_viterbi`): it decodes
   with the termination after the tail, and forcing state 0 at the frame end reproduces
   OpenOFDM's 0x28 exactly.

## 2026-12-20 · R0-18 · PPDU durations for the scheduler (`he_timing`), G0 and G1

**What and why.** The TDMA scheduler (`radio_mac::sched`, `docs/gates/mac_sched.md`) took a
400 µs PPDU from its test. It now has the duration of the TDMA profile's PPDU per MCS. ADR 0009
decision 3 makes that PPDU 802.11ax HE SU, LDPC, one stream on a 242-tone RU, at 20 MHz or at
half clock in 10 MHz. The non-HT PPDU is the fallback (decision 10).

**G0, what is modelled** (`crates/radio-phy/src/he_timing.rs`, from 802.11ax-2021 and
802.11bd-2022 as downloaded 2026-12-20; durations in integer ns):
- TXTIME, Equation (27-136): 20 µs of legacy fields, T_HE-PREAMBLE of an HE SU PPDU (27-121),
  N_SYM·T_SYM, N_MA·N_HE-LTF·T_HE-LTF-SYM, T_PE and the signal extension. Field durations
  are from Table 27-12, and N_HE-LTF = 1 for one stream (Table 27-15).
- N_SYM with LDPC (§27.3.12.5.2): pre-FEC padding (27-60) to (27-64), N_pld and N_avbits
  (27-68), (27-69). Then §19.3.11.7.5 b) to d) and the LDPC Extra Symbol Segment, (27-70)
  to (27-72). Steps b) to d) are now shared with `LdpcPlan`: `ldpc::codewords`,
  `shorten_puncture` and `extra_symbol_needed` are the old body of `LdpcPlan::new`, moved
  without change. The 802.11n LDPC gates pass unchanged.
- T_PE: the nominal value of Table 27-46 from a and NOMINAL_PACKET_PADDING. N_MA comes from
  (27-112) at a midamble period of 10 or 20. PE Disambiguity is from (27-118), and L-SIG's
  LENGTH from (27-11). Refused: L-SIG above 4095, above aPPDUMaxTime (5.484 ms; × 2 at half
  clock, as 802.11bd's 10.968 ms), and a guard and HE-LTF pair HE-SIG-A cannot signal without
  DCM and STBC (Table 27-19: 1x/0.8, 2x/0.8, 2x/1.6, 4x/3.2 µs only).
- MCS 0 to 11 with N_DBPS, N_CBPS and their short forms (Tables 27-79 and 27-33).
- **Half clock is ours** (ADR 0009). Every duration of the format doubles, including T_PE
  and L-SIG's 4 µs unit, as 802.11bd's (32-8) does at 10 MHz; the signal extension does not.
- Non-HT TXTIME: 20 + 4·N_SYM µs (802.11ax Table 27-12). At 10 MHz, 40 + 8·N_SYM
  (802.11bd Table 32-6).
- **Not modelled:** STBC, DCM, more than one stream, other RU sizes, HE MU/TB/ER, BCC.

**G1** (`cargo test -p radio-phy --test g1_he_timing`, 9 tests, pass at commit on branch
`r0-18-ppdu-timing` from edcf5a3):
- Table 27-79: N_CBPS, N_DBPS and the printed data rates at the three guards, for all 12 MCSs.
- **The standard's receiver.** Equations (27-119), (27-120) and (27-122), written in the test,
  take L-SIG's LENGTH, the PE Disambiguity bit and the midamble period, and recover N_SYM,
  T_PE and N_MA. They must equal the transmitter's at every point of the sweep, more than
  100 000 PPDUs: both clocks, signal extension 0 and 6 µs, 12 MCSs, the 4 guard and HE-LTF
  pairs, 3 paddings, 3 midamble settings, and APEP lengths up to L-SIG's limit.
  **What it cannot see:** it recovers whatever N_SYM the transmitter chose, so an error in
  N_SYM or a passes it. Those rest on the next item alone, a second transcription by the
  same author: self-agreement, not an outside reference, until open item 1 is closed.
- §27.3.12.5.2 and §19.3.11.7.5 d) written out again in floating point, as printed (0.1,
  1.2, 0.3), against the integer form, at 12 MCSs × APEP 1 to 6 000. The sweep reaches the
  extra symbol and every a.
- Table 27-46 over both clocks, and (27-136), (27-11) and (27-112) at one point with a
  midamble and the extension. A non-HT PPDU, checked against both tables at every rate.
  Lengths of 3N − 3 octets at the lowest rate come back through (27-11) and (32-8).
- Table 27-19's four pairs; aPPDUMaxTime reached and never passed at both clocks with the
  6 µs extension (at half clock PPDUs over 5.484 ms are accepted); the extension adds
  exactly 6 µs at either clock and leaves L-SIG's LENGTH alone.
- **Hand check.** MCS 7, 1 500 octets, GI 1.6 µs, 2x HE-LTF, 16 µs nominal padding, 20 MHz:
  12 016 bits over N_DBPS 1 170 give 11 symbols with a = 2 and no extra symbol. So
  TXTIME = 20 + 24 + 11 × 14.4 + 8 = 210.4 µs, which the model gives.

**Mutants** (each restored with `cp` + `touch`):
- In `he_timing.rs`, **12 of 12 fail**, and after the pre-PR review 4 more (the maximum
  time dropped, its × 2 dropped, the extension scaled at half clock in one or both places,
  4x/0.8 µs accepted), which had passed the first 7 tests:
  - T_HE-STF-NT 8 µs;
  - PE Disambiguity with > for ≥, and without its rounding term;
  - N_MA without its −1;
  - the extra symbol at a_init = 4 not added;
  - Table 27-46's (8 µs, a = 3) entry as 0;
  - m = 1;
  - N_SD,short 52;
  - non-HT preamble not scaled at half clock;
  - T_PE not scaled;
  - a_init floored;
  - HE-LTF symbol without its guard.
- In the shared LDPC condition, the 0.3 for 0.4 mutant passes this gate but fails
  `g1_ldpc`'s hand-worked plans. The 1.2 for 1.3 mutant passes both, so it is
  **equivalent in every case swept**. 720 000 HE SU cases (12 MCSs, APEP 1 to 60 000) were
  counted: none falls between 1.2 and 1.3, and the 0.3 clause never decides alone.

**Durations** (GI 1.6 µs, 2x HE-LTF, a midamble every 10 symbols, 16 µs nominal padding):

| MCS | 1 500 octets, 20 MHz | 4 000 octets, 20 MHz | 1 500 octets, 10 MHz | 4 000 octets, 10 MHz |
|---|---|---|---|---|
| 0 | 1 619.2 µs | 4 217.6 µs | 3 238.4 µs | 8 435.2 µs |
| 2 | 576.0 | 1 444.8 | 1 152.0 | 2 889.6 |
| 4 | 315.2 | 750.4 | 630.4 | 1 500.8 |
| 7 | 210.4 | 471.2 | 420.8 | 942.4 |

**Open.**
1. No external tool's number yet. The references are the standard's printed tables and its
   own receive-side equations, both transcribed here. A black-box run of a PPDU-duration
   calculator (MATLAB's WLAN toolbox, or ns-3 as a black box) would close it. **2026-12-23: partly closed**, see the end.
2. The 1.2 factor of §19.3.11.7.5 d) decides no case in either sweep (HE SU here, 802.11n in
   `g1_ldpc`). A case where it decides, from a published example, would make it tested. **2026-12-23: closed**, see the end.
3. **Next:** `radio_mac::sched` takes these durations, in place of its test's 400 µs.

## 2026-12-23 · G1 · R0-18: N_SYM against ns-3's known durations

`n_sym_is_the_one_in_ns3s_known_durations` (`g1_he_timing.rs`): the 18 durations of HE SU at 20 MHz that ns-3's own test holds as known (ns-3.44,
`tx-duration-test.cc`; 1536, 76 and 14 octets at HE-MCS 0 and 11 with each guard interval). Only the numbers are taken, no code (ADR 0005). Less ns-3's 44 µs before the data, each
is a whole number of symbols, and that number is `he_su_time`'s N_SYM: **18 of 18**.

**It is a coarse reference.** ns-3 has neither the pre-FEC padding factor nor the LDPC extra symbol segment, and no length lies near a symbol's edge. Alone it refuses 2 of 4 mutants: symbols
rounded down, and a symbol too many with the extra segment; it does not notice the SERVICE field left out or 48 bits too many (the older tests' matter).
Where a and the extra segment decide N_SYM, the standard's receive-side equations remain the only reference.
**Still open:** a number from a tool that has both (MATLAB's WLAN toolbox), or a captured HE frame's own L-SIG LENGTH, which R1's boards can record beside an 802.11ax network.

## 2026-12-23 · G1 · R0-18: the factor 1.2 of the LDPC extra symbol, held from both sides

Open item 2 of 2026-12-20. A search over every length and 802.11n shape finds lengths at the factor itself, where the HE sweep has none. Two are worked by hand from §19.3.11.7.5 in `g1_ldpc.rs`
(`plan_cases_worked_by_hand`):

- MCS 0, 58 octets: N_shrt 168 against 1.2·140 = 168. Not less, so no further symbol.
- MCS 2, 917 octets: 1396 against 1.2·388·3 = 1396.8. Less, so one more.

**Mutants** of the condition: 1.3 for 1.2 (it lived until now), 1.199, "≤" for "<", 0.4 for 0.3, 0.2 for 0.1: all five refused. The rule itself was right and is unchanged.
