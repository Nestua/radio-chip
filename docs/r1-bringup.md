# R1 bring-up: two AntSDR E200, first by cable

For whoever stands next to the boards (about 2026-12-30). **Nothing here has been run on a board yet.** What the vendor's pages do not say is
marked *check*. Tool: `tools/sdr/e200.sh` (its commands were tested only against stand-ins, `tools/sdr/test_e200.sh`).

## What is there

| Part | Count | Use |
|---|---|---|
| MicroPhase AntSDR E200 with AD9361 (70 MHz to 6 GHz) | 2 | A sends, B receives |
| Attenuator VAT-30W2+, 30 dB, 2 W, to 6 GHz | 4 | always in the cable |
| SMA cables 8 inch; U.FL to SMA pigtails | 4; 6 | the cable; the ports that are not SMA |
| Antennas, 2.4 and 5.15 to 5.83 GHz | 4 | only from step 6 on |

Also needed, and there: two microSD cards, gigabit Ethernet for each board, power, an ordinary Wi-Fi device.

## Rules

1. **Never a transmitter into a receiver without an attenuator.** The board sends up to 10 dBm; the AD9361's inputs take 2.5 dBm peak at most (data sheet, absolute maximum ratings).
   With one 30 dB pad and `send … 30` the receiver gets about −50 dBm.
2. **No antenna on a board that sends** until the channel, the power and the place are agreed. A sending port always has the cable or a 50 Ω load on it.
3. Cable first, then power. `e200.sh <ip> mute` before a cable is touched.

## Known, and not known

- **Firmware:** the vendor says the board leaves the factory with the Pluto-like libiio firmware in its flash (switch under the network port on QSPI). So no card is needed to begin. The
  UHD firmware starts from a microSD card only and needs the vendor's own fork of UHD 4.1 (GPL: run as a program, never copied from, ADR 0005).
- **Both boards come with the address 192.168.1.10.** Connect one at a time and change one.
- **20 Msample/s without gaps is 640 Mbit/s, and it is doubtful that the factory firmware sustains it:** one user reports about 10 Msample/s over the network; the vendor gives no figure. So there are two
  ways to work, and step 3 decides:
  - *blocks:* 20 Msample/s, whole inside one buffer of the board (`record`), gaps between buffers;
  - *live at 10 Msample/s:* the same waveform at half the clock, a 10 MHz channel (the standard has it). `rcap listen` takes it unchanged, and the laptop has twice the time.
- **Reference oscillator:** 40 MHz with an input for 10 MHz/PPS; its ppm is not published. Step 4 measures the difference of the two boards. ROADMAP R3 asks for ≤ ±2 ppm.
- *Check:* the power connector (one source says the USB-C port feeds the board), and which of the four RF ports are SMA (two are, two are U.FL).

## Steps

Before: `cargo build --release -p radio-tools`, libiio's programs on the computer (`iio_info`, `iio_attr`, `iio_readdev`, `iio_writedev`), the computer on 192.168.1.x. Keep every
file and output of these steps outside git, in `captures/`.

1. **Each board alone.** `ping 192.168.1.10`, then `tools/sdr/e200.sh 192.168.1.10 info`. Write down firmware and serial. Give board B the address 192.168.1.11
   (the vendor's page "set the iio firmware ip"). *Good:* both answer at the same time.
2. **Receive only, a 50 Ω load or nothing on the port.** `setup 20000000 5180000000 40`, `record 1000000 noise.ci16`. Then `rcap stats 20000000 < noise.ci16`.
   *To learn:* the noise level, the DC offset, whether samples are 12 bits (no bit unused: shift 0; `low bits unused: 4`: shift 4 from here on). Again at gains 0, 20 and 60: level and offset per gain (R1-03).
3. **What the network carries.** `iio_readdev` of 60 s to `/dev/null` at 20, 15 and 10 Msample/s, timed. *Good:* 60 s take 60 s. Slower means gaps: use blocks, or 10 Msample/s live. The timing alone
   does not prove that nothing is lost; the frame numbers of step 5 do.
4. **The cable: A's TX, 30 dB pad, B's RX.**
   `rcap tx test.sigmf-meta 20 6 1000 200`, then on A `setup 20000000 5180000000` and `WIRED=yes … send test.sigmf-data 30`; on B `setup 20000000 5180000000 40` and
   `record 1000000 link.ci16`; `rcap listen 20000000 5180000000 0 < link.ci16`. *Good:* every whole frame of the block with a good FCS. The CFO column over 5 180 MHz is the two oscillators' difference in ppm.
5. **The link's numbers.** All eight rates; then more attenuation (`send … 40`, `50`, … and a second pad) until frames fail: the level and SNR where each rate loses 10 %. That is the first comparison of the model's
   sensitivity with a real radio. **The prediction to hold it against:** 10 % of 1000-octet frames lost at 3.6, 4.5, 6.7, 8.7, 11.4, 14.5, 18.6 and 19.9 dB for 6 to 54 Mb/s (`docs/gates/capture.md`); a real
   radio should need the same or more. Then `live` at 10 Msample/s for ten minutes, with the loss from the frame numbers.
6. **Listening to real Wi-Fi, still sending nothing.** An antenna on B only, `setup` on an ordinary network's channel, `record`, `rcap listen`. *Good:* its beacons (6 Mb/s) with a good FCS.
   Packets of 802.11n, ac and ax are named and not read; that is no fault. Keep a block with some 802.11ax in it: its L-SIG is an outside check of our HE durations (R0-18).
   Afterwards the other way round, an ordinary Wi-Fi card hearing our frames, first by cable.
7. **On the air:** not before the founder has agreed channel, power and place.

## What to bring back

- One `record` file per step as `ci16`, with rate, carrier, gain and attenuation written down.
- With `setup … slow_attack` and `fast_attack`: blocks that begin before a frame, for the AGC's steps (ADR 0007, R0-07e) and the DC offset after a gain change (ADR 0008). `rcap stats` lists the level's jumps.
- The boards' temperature by hand after ten minutes, and the CFO at the start and then.

## Sources

[Getting started](https://antsdr-doc-en.readthedocs.io/en/latest/device_and_usage_manual/E200_Getting_Started_Guide.html),
[unpacking](https://antsdr-doc-en.readthedocs.io/en/latest/app_notes/device_unpacking_examination.html),
[changing the address](https://antsdr-doc-en.readthedocs.io/en/latest/app_notes/set_the_iio_firmware_ip.html),
[ports, tuning range and power](https://www.cnx-software.com/2023/07/03/antsdr-e200-gigabit-ethernet-connected-sdr-with-xilinx-zynq-soc-fpga-supports-70-mhz-6-ghz-range/),
[the 10 Msample/s report](https://forums.radioreference.com/threads/substituting-a-microphase-antsdr-e200-for-an-analog-devices-pluto.492331/latest) (read through a search result only),
[iio_readdev](https://wiki.analog.com/resources/tools-software/linux-software/libiio/iio_readdev), [iio_writedev](https://wiki.analog.com/resources/tools-software/linux-software/libiio/iio_writedev).
The driver's attribute names in `e200.sh` are from memory of the Linux driver: step 1's `info` shows whether they are right.
