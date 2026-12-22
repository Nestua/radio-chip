## How it works

Four small digital blocks of an open 802.11-compatible radio, and two ring oscillators, sit
behind the tile's pins. `{SEL2, SEL1, SEL0}` chooses one; a block that is not chosen takes no
input. Inputs are registered once: a bit or a view follows its input by two clock cycles, and a
rounding result follows its last byte by three.

| Select | Block | What it is |
|---|---|---|
| 0 | Scrambler | the 7-bit scrambler of IEEE 802.11 OFDM, one bit a cycle |
| 1 | Convolutional encoder | rate 1/2, constraint length 7, one bit in and two out a cycle |
| 2 | CORDIC | the angle of a complex number (two 35-bit components), one iteration at a time |
| 4 | Rounding | eight shift-and-saturate settings applied to one 12-bit number |
| 5 | Ring oscillators | rings of 51 and 101 stages, each divided by 1024, and a counter |

Selects 3, 6 and 7 are empty: the outputs stay low.

The two rings measure how fast the process's cells are. They differ only in length, so the
difference of their periods is the delay of 100 inverter transitions, free of the parts both
rings share. Only one ring runs at a time, and none runs after reset or while the design is not
selected.

## How to test

Hold `rst_n` low for a few cycles, with a clock of at least 2.1 MHz (10 MHz is assumed below).

**Scrambler (select 0).** Put a non-zero 7-bit seed on `DATA_IN[6:0]` and pulse `LOAD_SHIFT`.
Then give a bit on `BIT_IN` with `VALID_START` high, one a cycle. `OUT0` is valid and `OUT1` the
scrambled bit. With zeros in, the output is the 127-bit scrambling sequence.

**Encoder (select 1).** Pulse `LOAD_SHIFT` to clear it, then give bits as above. `OUT0` is
valid, `OUT1` and `OUT2` the two coded bits.

**CORDIC (select 2).** Shift in nine bytes, most significant first, on `DATA_IN` with
`LOAD_SHIFT` high: the low 70 bits are {re, im}. Pulse `VALID_START`. With `VIEW` 0, `OUT0`
is done and `OUT1` busy. `VIEW` 1 and 2 show the angle's low and high byte.

**Rounding (select 4).** Shift in two bytes with `LOAD_SHIFT`; the low 12 bits are the number.
`{VIEW1, VIEW0, BIT_IN, VALID_START}` picks the setting (upper three bits) and the byte of its
result (lowest bit, 0 = low byte).

**Rings (select 5).** Put 1 (51 stages) or 2 (101 stages) on `DATA_IN[1:0]` and pulse
`LOAD_SHIFT`. Pulse `VALID_START`; the counter runs for 65 536 clock cycles. With `VIEW` 0,
`OUT0` is done and `OUT1` busy. `VIEW` 1 and 2 show the count's low and high byte. The ring's
frequency is count × 1024 / (65 536 × clock period).

## External hardware

None: the demo board's microcontroller drives the pins.
