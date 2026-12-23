#!/usr/bin/env python3
"""Reference values for the MAC frame check sequence (IEEE 802.11-2020 §9.2.4.8): CPython's
zlib.crc32 run as a black box over fixed messages. The 802.11 FCS is the CRC-32 of IEEE 802.3
(same polynomial, preset to ones, complemented), sent low octet first.

Usage: python3 tools/ref/crc32_python.py > crates/radio-mac/tests/fixtures/crc32_python.txt
Each line: the message in hexadecimal ("-" when empty), its CRC-32 in hexadecimal.
"""
import random
import sys
import zlib

rng = random.Random(0x80211)
messages = [b"", b"\x00", b"\xff", b"\x00" * 32, b"\xff" * 32, b"123456789", bytes(range(256))]
messages += [bytes(rng.randrange(256) for _ in range(n)) for n in (1, 2, 3, 10, 24, 28, 97, 300)]
print(f"# zlib.crc32 of CPython {sys.version.split()[0]} (tools/ref/crc32_python.py)")
for m in messages:
    print(m.hex() or "-", f"{zlib.crc32(m):08x}")
