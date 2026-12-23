# Gate journal: IQ capture files

Block: reading, writing, checking and replaying IQ captures for the SDR and field stages (R0-13;
gates G5 and G6 will rest on it). Code: `crates/radio-capture` (no dependencies),
`crates/radio-tools/src/bin/rcap.rs`.

## 2026-11-19 · G0 · format and interface

- **Format: SigMF v1.2.** A recording is `<name>.sigmf-meta` (JSON) and `<name>.sigmf-data`
  (raw interleaved I, Q). It is the open format for IQ recordings, read by GNU Radio, inspectrum
  and the SDR vendors' tools, and its metadata has a place for what a field capture must carry:
  sample rate, centre frequency, time, hardware, a checksum, annotations.
  - Implementing the format is not copying code (ADR 0005): the reader and writer here are
    written from the specification's field names; the specification's text and examples are
    not in the repo.
  - Rejected: a format of our own (nothing else would read it), and bare `.cs16` files (no
    metadata, so a capture cannot say what it is).
- **Sample formats:** `ci16_le` (the SDRs' native format and our 12-bit ADC in 16 bits),
  `cf32_le`, `ci8`, `cu8`. Others are refused by name.
- **Typed fields:** `core:datatype`, `core:sample_rate` (required here: a receiver cannot use
  a recording without it), `core:version`, `core:sha512`, `core:description`, `core:hw`,
  `core:author`; per capture segment `core:sample_start`, `core:frequency`, `core:datetime`;
  per annotation `core:sample_start`, `core:sample_count`, `core:label`, `core:comment`.
  Every other field, at every level, is kept as read and written back.
- **Refused by name**, because reading on would give wrong samples: `core:num_channels`
  other than 1, `core:dataset` (a dataset under another name), `core:trailing_bytes` and
  `core:header_bytes` other than 0, `core:metadata_only`. Also refused: a member name twice
  at the top level or in `global`, and a metadata file whose name does not end in
  `.sigmf-meta` (the dataset's name is derived from it and must never be the same file).
- **Writing** refuses what could not be read back: a sample rate or frequency that is not
  finite, a dataset that is not whole samples. The dataset is written before the metadata.
- **Checksum:** SHA-512 of the dataset (FIPS 180-4), lower-case hexadecimal in `core:sha512`.
  Written always; checked on reading whenever present. A dataset that is not whole samples is
  refused. The streaming reader checks both when it reaches the end.
- **JSON:** RFC 8259, strict (no trailing commas, no bare control characters, no lone
  surrogates, nothing after the value), at most 64 arrays and objects inside one another.
  Objects keep their member order and numbers keep their text; whether a number is an integer
  is decided on its digits (`9007199254740993.0` is one, `0.99999999999999999999` is not).
- **`rcap`:** `info`, `verify`, `synth` (a simulated capture with an annotation per frame),
  `replay` (the fixed-point front over a `ci16_le` capture, optionally dropping low bits: 4
  for an SDR's 16-bit samples into the model's 12-bit ADC).
- No dependency was added: SHA-512 and the JSON reader are about 500 lines, each with an
  outside reference. The workspace still has none.

## 2026-11-19 · G1

**References we did not write** (`tools/ref/capture_python.py`: CPython's standard library as
a black box, Python 3.9.6; fixtures in `crates/radio-capture/tests/fixtures/`)
| # | Reference | Test (`radio-capture/tests/g1_capture.rs`) |
|---|---|---|
| 1 | FIPS 180-4's printed examples: "abc", the 896-bit message, the empty message | `sha512_fips_examples` |
| 2 | `hashlib.sha512` on 328 messages: every length to 299, around the block boundaries to 5 blocks, 1000, 4096, 65 536 and 1 000 003 bytes; each also fed in uneven pieces | `sha512_matches_hashlib` |
| 3 | `json.dumps`: 23 values with every escape, control characters, Cyrillic, an astral character, U+2028, integers beyond 2⁵³, exponents, nesting; each written with `\u` escapes and raw | `json_reads_what_python_writes` |
| 4 | A SigMF recording written by Python (two segments, an annotation, foreign fields, a 600-sample ramp, `hashlib`'s checksum) | `reads_the_recording_python_wrote` |
| 5 | Python's verdict on a recording we wrote: `json.load` reads it, the three top-level keys, the fields, `hashlib` agrees with our checksum, the first samples, the description's characters | `python_reads_the_recording_we_write` |

- Reference 5 holds for today's code because the test first checks that the committed
  `rs.sigmf-*` are byte for byte what the code writes, and that the verdict names that file's
  hash. Regenerate with `UPDATE_FIXTURES=1 cargo test -p radio-capture`, then
  `python3 -I tools/ref/capture_python.py check crates/radio-capture/tests/fixtures`.

**Properties**
- `round_trip_keeps_everything`: four formats, 0 to 4097 samples, awkward strings, foreign
  fields at three levels, a `sample_start` of 2⁶⁴ − 1: read back equal, and written again byte
  for byte the same. The sample values of each format at their extremes.
- `json_refuses_what_is_not_json`: 30 malformed texts; nesting 64 accepted, 65 and 100 000
  refused (no stack overflow), for arrays and for objects.
- `json_reads_what_python_writes` also holds what Python never writes: `\/`, hexadecimal
  escapes in capitals, and 21 numbers at the edges of "is an integer".
- `damage_is_reported`: one flipped bit of the dataset (both readers; the streaming reader
  repeats its error), a dataset one byte short, no dataset, seven kinds of wrong metadata,
  the five unsupported fields and two duplicates, five wrong file names, three recordings
  that must not be written, capture segments out of order.

**Replay of a known capture** (`radio-tools/tests/g1_capture_replay.rs`): `rcap synth` writes
six frames at 12 dB SNR; the fixed-point front finds six acquisitions, the same through the
file in 1009-sample pieces as from the samples, each within one sample of where the
simulator put the frame; `rcap replay` lists them; `rcap verify` refuses the file after one
flipped bit.

**Mutations** (each fails the tests named)
| Mutation | Fails |
|---|---|
| one bit of K[79]; σ0's shift; length in bytes | FIPS examples, hashlib, both recordings |
| padding boundary 112 → 111 | hashlib (not the FIPS examples) |
| surrogate pair offset; `\b`; control characters unescaped on writing | Python's JSON |
| leading zeros; text after the value; no depth limit; raw control characters accepted | refusals |
| checksum not compared; length not checked | damage |
| `cu8` offset; unknown fields dropped | round trip |
| 16-bit samples big endian on writing | Python's verdict |
| capture order not checked | damage (after a test was added for it) |

"Maj as an OR of the three ANDs" is equivalent (the majority function either way).

**Evidence:** `cargo test -p radio-capture -p radio-tools` — 8 + 1 tests pass; this entry's pull
request is the commit. The code was written before its tests in this block (the references
came first, as fixtures); that the tests can fail is shown by the mutations, not by a failing
first run.

**Pre-PR review (fresh agent, code only), 2026-11-19:** no defect in SHA-512 or in the JSON
reader and writer.
- Its own runs: 4800 random and edge messages against hashlib (single, in pieces, cloned);
  450 000 mutated JSON texts against Python's `json`, the only disagreement being lone
  surrogates, which Python accepts and we refuse on purpose; every text we write read back
  by Python.
- Fixed after the review:
  - third-party recordings with several channels, header or trailing bytes, a named dataset
    or no dataset were read as if they had none of these: now refused by name;
  - `rcap replay` with a shift of 32 or more used shift mod 32, and arguments that were not
    numbers silently became defaults: now refused;
  - `Recording::write` could write files its own reader refuses (a NaN rate as `null`, half a
    sample) and, given a name ending in `.sigmf-data`, overwrite the dataset with the
    metadata: now refused before anything is written;
  - "is an integer" went through a double (`9007199254740993.0` read as 2⁵³);
  - the nesting limit was 65, and the test did not pin it;
  - `Reader::next_chunk` could overflow on an absurd request and forgot an error on the next
    call;
  - duplicate member names were handled three different ways;
  - the escapes Python never writes (`\/`, capital hexadecimal) had no test: two mutations
    survived there;
  - Python's verdict now lists the member names of `global`, the capture and the annotation,
    so a misspelt name we write is caught by Python and not only by the byte comparison.
- Noted, not changed: most of `json_reads_what_python_writes` compares our reading of the
  escaped form with our reading of the raw form of the same value; the content itself is
  pinned by the spot checks and by reference 4. Writing is not atomic (no temporary file);
  the checksum catches a torn pair.

**Open questions**
1. Closed 2026-11-19 (entry below): validation by the SigMF project's own library.
2. Time: `core:datetime` is kept as text. A field capture needs the time base (GPS, NTP, the
   SDR's clock) defined before it means anything; that is R1's.
3. Recording from an SDR is not here: R1 chooses the SDR and its driver. This block is what
   every recorder will write and every analysis will read.
4. Closed 2026-12-23 (last entry): `rcap decode`. `rcap replay` runs the front only.
5. Captures live outside git (`/captures/`); a journal entry names a capture by its
   `core:sha512`.

## 2026-11-19 · G1 · the SigMF project's own library as a reference

The founder allowed the install. `tools/ref/capture_sigmf.py` runs `sigmf` 1.11.1 from PyPI
(LGPL-3.0; installed in a throw-away virtual environment and run as a black box, nothing
read or copied, ADR 0005) with numpy 2.0.2 on Python 3.9.6. The fixtures are committed, so CI
needs neither.

| Reference | Test (`radio-capture/tests/g1_capture.rs`) |
|---|---|
| A recording written by the library (`sg.sigmf-*`: two segments, an annotation with frequency edges, a 400-sample ramp, its checksum) | `reads_the_recording_the_sigmf_library_wrote` |
| The library's verdict on the recording we write (`sg_verdict.txt` on the committed `rs.sigmf-*`): valid against the project's JSON schema, checksum verified on load, 500 samples, the first four read back, rate, frequency, annotation | `the_sigmf_library_accepts_the_recording_we_write` |

- Both tests passed on the first run: the writer and reader of #34 needed no change.
- "Valid" is shown to mean something inside the verdict: the same metadata is refused by the
  library with `core:datatype` missing or unknown (`ci17_le`), the sample rate or the
  frequency as text, `core:sample_start` missing or negative (six lines, all `True`).
- The library writes `core:num_channels: 1` and `core:offset: 0` on its own. Our reader keeps
  both among the other fields (one channel and no offset are what it assumes; other values
  are refused, #34).
- Regenerate: `UPDATE_FIXTURES=1 cargo test -p radio-capture`, then both `check` commands
  (`capture_python.py`, `capture_sigmf.py`).

**Mutations of the writer** (fixtures regenerated, both verdicts rerun, then everything restored)
| Mutation | CPython verdict (reference 5) | `sigmf` library |
|---|---|---|
| `core:sample_count` written as text `"320"` | passes: it prints the same | refuses (the library fails on it), the verdict is not produced and the test fails |
| datatype written as `ci16` (no byte order) | fails (`ci16` ≠ `ci16_le`) | **accepts** |
| `core:version` written as `1.2` | fails | **accepts** (the library overwrites the version on load) |

The two references cover different mistakes: the library knows the types of the fields, the
CPython verdict the exact texts. Neither replaces the other. The library is lenient where
the specification is not (a multi-byte datatype without `_le`/`_be`): its "valid" is weaker
than the specification's.

**Evidence:** `cargo test -p radio-capture` — 10 tests pass; this entry's pull request.

## 2026-12-23 · R0-13 · `rcap decode`: a recording's frames read to their check sequence (open question 4)

`rcap replay` listed where frames begin. `rcap decode <file> [shift]` runs the whole fixed-point receiver (`RxHandoffFixed`,
`RxDataFixed`) over a capture and prints for every frame its place, CFO, level, SNR, rate and length, whether its FCS holds and, if so, type and
addresses; then the counts. Recording a link and reading it later needs no real time from the model (R1).

**New:** `radio-mac/src/frame.rs`, the CRC-32 of the FCS and the header's fields. `rcap synth` now writes data frames with a header
and an FCS, at any of the eight rates.

| Reference | Test |
|---|---|
| Annex I.1's PSDU ends with its own FCS, as the standard prints it; each of its 800 bits flipped is seen | `g1_frame.rs` |
| `zlib.crc32` of CPython, 15 messages (`tools/ref/crc32_python.py`) | `g1_frame.rs` |
| The header by hand from §9.2.4.1 and Table 9-1: 12 frame types, retry, protected, short frames | `g1_frame.rs` |
| Known captures (`synth`, our simulator): 8 frames at each of 8 rates, 12 to 30 dB: place, CFO (five standard deviations), level (0.5 dB), SNR (2 dB), rate, length, FCS, addresses; a burst over a frame and a frame cut by the end have a bad FCS; 16-bit samples with a shift of 4; noise gives none | `g1_capture_replay.rs` |

- **Mutants:** 17, 16 refused. The one that lives never gives SIGNAL's verdict back to the front: that verdict ends the stream early and frees the
  gain, and a recording has no gain to hold. `rxper stream` and `rxagc` test it.
- **The SNR** compares the two long training symbols; an ADC's DC offset counts as signal.
- **Not shown:** a frame of a commercial radio. The captures here are our own simulator's, so this is not G5.

## 2026-12-23 · R0-13 · `rcap tx`: numbered test frames for a radio to send, and their loss at the other end

The other half of a recorded link for R1. `rcap tx <file> [frames] [rate] [octets] [gap µs]` writes numbered test frames as a `ci16_le` capture at
20 Msample/s, mean level −14 dBFS (no value reached a rail in 200 frames of 1500 octets at 6 and at 54 Mb/s). `rcap decode` prints each one's
number and, at the end, the loss between the first number that came and the last. Frames lost before the first or after the last
are not in that figure: the recording does not say whether they were sent while it ran.

- **The command writes a file and sends nothing.** Band, power and place are for whoever connects a radio.
- **Test** (`g1_capture_replay.rs`, our transmitter to our receiver, so not G1): 9 frames of 200 octets at 24 Mb/s; the level, the gap and the length worked by
  hand; received with frame 3 missing, 5 twice, 6 damaged and the last cut off: "6 of 8 came".
- **Mutants:** 9, 8 refused. The one that lives lets `tx` ask for more than 4095 octets: the transmitter refuses them itself.

## 2026-12-23 · R0-13 · `rcap decode` on several threads

`decode` now runs `radio_tools::pipeline::RxPipeline` (`docs/gates/rx_ofdm.md`, same date) on all the computer's cores. Its output on three captures
(5 frames at 6 and at 54 Mb/s, 200 test frames of 1500 octets) is byte for byte that of main (af055ac). A frame's level and SNR are measured when it is
declared, so they do not depend on how fast the threads are. New in the test: frames each 3 dB weaker than the one before, whose levels must come out in
that order. A packet that the end of the capture leaves unread now has a line of its own; it was only counted before.

## 2026-12-23 · R0-13 · `rcap listen`: the receiver on samples as they come

`rcap listen <rate Hz> [carrier Hz] [shift]` is `decode` over raw `ci16_le` samples from standard input, for a radio's program to pipe into.
`radio_tools::intake` reads and scales them on a thread of its own, with room for a second of samples. Nothing is dropped there: when the room is
full the input waits, a warning goes to standard error and the last line says how often. A radio's own program loses samples then.

- **Test** (`g1_capture_replay.rs`): on `synth`'s capture through a pipe, in pieces that cut the samples, `listen` prints what `decode` prints, with
  two carriers, with two bits dropped, and with the input ending inside a sample. `intake`'s own tests make it fall behind and keep up.
- **Mutants:** 17, all refused by the final tests. Two lived at first: the carrier ignored and the samples beyond the ADC not counted.
- **A minute at the pace of a radio,** 20 Msample/s from `rcap tx`'s frames repeated without noise (1500 octets, 100 µs apart), on the ten-core M5 laptop, one run each:

| Rate | Whole frames that came | Furthest behind | Input had to wait |
|---|---|---|---|
| 54 Mb/s | 174 346 of 174 346 | 414 ms | never |
| 6 Mb/s | 28 244 of 28 244 | 63 ms | never |

  The first version, which scaled sample by sample on the receiver's thread, took 61.9 s for the minute at 54 Mb/s. Without a pace the 2.17 s of
  54 Mb/s frames now take 1.77 s (24.5 Msample/s; 1.92 to 2.18 s before). **The margin at 54 Mb/s is small:** a laptop that is hot or has other work can fall behind.
- **In exact silence the front sometimes declares a packet:** 23 times in that minute at 54 Mb/s, each within zeros after a frame, level −∞; SIGNAL refuses
  each and no frame was lost by it. A radio's samples always have noise; not looked into.
- **Not shown:** a radio. No sample here came from one.

## 2026-12-23 · R0-13 · Samples from a real radio: 130 of 130 frames of 802.11a, 6 to 48 Mb/s

**The first samples here that neither our model nor a simulation made.** The recordings are OpenOFDM's (`github.com/jhshi/openofdm`, Apache-2.0,
commit ea638eb, `testing_inputs/`): a commercial access point (TP-LINK WDR3500) sending into a USRP N210, 20 Msample/s, `ci16_le`. They are downloaded to
`target/ext/openofdm-rec` with the founder's yes and are not in the repository. No code of OpenOFDM was used.

**Over a cable** (`testing_inputs/conducted/dot11a_*.dat`), `rcap listen 20000000 0 4` on a28ed8d:

| Data rate of the file | Samples | Frames with a good FCS | Bad FCS, no SIGNAL, unfinished | Bursts not read |
|---|---|---|---|---|
| 6 Mb/s | 52 000 | 20 | 0 | 0 |
| 9 Mb/s | 36 000 | 18 | 0 | 0 |
| 12 Mb/s | 32 000 | 20 | 0 | 0 |
| 18 Mb/s | 23 040 | 18 | 0 | 0 |
| 24 Mb/s | 21 440 | 19 | 0 | 0 |
| 36 Mb/s | 17 280 | 18 | 0 | 0 |
| 48 Mb/s | 14 960 | 17 | 0 | 0 |
| **Together** | | **130** | **0** | **0** |

- **The reference is outside:** the FCS was computed by the access point. The rate in each file's name and the two addresses in it are those `rcap` prints.
- **None was missed:** `tools/ref/recording_cover.py` finds no burst outside the frames read. With one frame taken out of `rcap`'s output it reports that place.
- Carrier offset −34.5 to −37.5 kHz, SNR 33 to 36.5 dB. The files hold data, acknowledgements and probe responses, with the pauses cut short.

**Over the air** (`testing_inputs/radiated/dot11n_*.dat`, shift 2): 61 frames of 802.11a format read with a good FCS (block acks, acks and data) in the four files.
The rest is 802.11n (HT), which this receiver does not decode:
- **An HT packet restarts the receiver inside itself.** Its legacy SIGNAL is read, then the search takes the HT preamble's own training fields for a new
  packet, with a T1 464 samples after the first, and drops the one it was on (28 acquisitions end `Aborted(Acquisition)`, some of them false starts). What follows is noise to it. Counted
  the same day by bursts of strong signal: 77 in the four files, of which 58 hold an 802.11a frame, all read, and 19 are HT packets. So the restart lost no 802.11a frame here.
- **Open:** a receiver beside 802.11n traffic should stay on such a packet for the length its legacy SIGNAL gives. For the HT profile's receiver, and for channel access before it.

**Not shown:** 54 Mb/s (no such file), weak signals and fading (these are at 33 dB and more), and how many of the frames over the air were missed.

## 2026-12-23 · R1-01 · `rcap stats`: what a block of samples says about the radio

`rcap stats <rate Hz> [shift] < samples` for steps 2 and 5 of `docs/r1-bringup.md` and for R1-03: level without the DC offset, DC offset (whole, first and last tenth), low bits never used,
samples at the rails of 12 bits, gain and angle between the I and Q branches with the image they make, the spread of the level over windows of 320 samples, and jumps of 6 dB or more.

- **G1** (`crates/radio-tools/tests/g1_stats.rs`, 9 tests, written before the code): blocks built with known figures. The image is measured a second way, by the power a tone leaves at the
  opposite frequency: within 0.05 dB for four pairs of gain and angle.
- **What noise alone would show** is printed beside the image, 10·log(2n) dB for n samples. The first version said 4n, from memory; a simulation gave an image of 0.47/n of the signal and corrected it.
- **Mutants:** 15; 14 refused. Two of those lived at first (the offset left in the covariance, jumps downward missed) and the tests were completed. The one that lives, full scale 2047 for 2048, moves the level by 0.004 dB.
- **On a real recording** (OpenOFDM's 6 Mb/s one, `shift` 4): −13.0 dBFS, offset (−3, 13) of 32 768, no sample at the rails, 1.7° and 0.1 dB between the branches: an image 36 dB down.
- **Limits.** The image is right only for a signal whose own I and Q are alike and independent. A short block of the same few symbols is not quite that, so **the 36 dB are not that radio's figure**; measure it on noise or a tone.
  A jump inside a window can show as two smaller ones. Not run on a board yet.

## 2026-12-23 · R1-02 · The prediction for the cable, written down before a board has been measured

`rcap cable <snr> [frames] [rate] [ppm]` writes what a board at the other end of a cable would give for `rcap tx`'s frames: white noise over the whole 20 MHz and one oscillator that is
`ppm` fast for carrier and samples. `tools/sdr/predict.sh` puts it through `rcap listen`, the program that will read the board. 1000 frames of 1000 octets a point, 10 ppm at 5.18 GHz, 0.5 dB steps
(`reports/r1_cable_prediction.txt`, rcap of 4a384fe):

| Rate, Mb/s | 6 | 9 | 12 | 18 | 24 | 36 | 48 | 54 |
|---|---|---|---|---|---|---|---|---|
| **SNR at 10 % loss, dB** | **3.6** | **4.5** | **6.7** | **8.7** | **11.4** | **14.5** | **18.6** | **19.9** |
| `rxper`'s of the float receiver, 4-bit soft values (`rx_ofdm.md`) | 3.5 | 4.4 | 6.8 | 8.7 | 11.6 | 14.6 | 18.9 | 19.9 |

- **How sure:** 1000 frames at 10 % loss leave ±1 % of loss, about 0.1 dB. Both rows are our own simulator: they agree with each other, not with anything outside.
- **The SNR column of `rcap listen` can be used on the board:** its mean is within 0.2 dB of the true one at every point here.
- **What a board adds** and this leaves out: phase noise, I/Q mismatch, DC offset, the sender's own distortion, noise that is not white over the 20 MHz. So the measured points should come out at these figures or
  higher. **A measured point more than 0.3 dB lower** means a mistake in the measurement or in the simulator, not a good radio.
- **Tests** (`crates/radio-tools/tests/cable.rs`, 4): the SNR as the level of the frames over the gaps, the offset, the sample clock, fresh noise at each point. **Mutants:** 9, 8 refused, two of them only after the tests were
  completed; the one that lives sets every frame's starting phase to 0, which the receiver does not notice.

## 2026-12-23 · R1-04 · `rcap` names the packets it cannot read: 802.11n, ac and ax

Beside an ordinary network most packets are not 802.11a. `rcap listen` and `decode` printed an 802.11n packet as "not read to its end" and its inside as one or two acquisitions more, "SIGNAL did not decode": at the
boards that would look like a fault. `radio_tools::format` now reads the format from the two symbols after L-SIG, as the standard means receivers to tell them apart (IEEE 802.11-2024 §19.3.9.4.3, §21.3.8.3.3,
§27.3.11.6, Equation (27-11)). Such a packet has one line, with its format and the time its L-SIG claims; acquisitions inside that time are counted, not listed. A frame with a good FCS is always listed.

- **G1, built packets** (`crates/radio-tools/tests/g1_format.rs`, 4 tests, written first): seven kinds from the clauses, 50 each at 8, 15 and 30 dB with an echo, ±200 kHz and 1 kHz of error in the known offset: all told apart.
- **Outside reference,** the OpenOFDM recordings: 29 packets are named 802.11n. The strong ones are 5, 5, 5 and 4 in the four files, **the 19 counted before from bursts of power**; the other ten are a weaker station's.
  The 61 good frames there and the 130 of the seven 802.11a files are the same lines as before, and none of those files shows another format.
- **802.11ac and ax have been told only on built packets.** The recordings hold none; step 6 of `docs/r1-bringup.md` will.
- **Mutants:** 17, all refused by the final tests; five lived at first and showed missing tests. The recordings showed a fault that the first tests did not: a false start inside a packet was itself named 802.11n, of 5 040 µs.
- The golden receiver is unchanged: it still restarts inside such packets.
