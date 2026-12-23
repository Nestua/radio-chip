//! G1 gate of [`radio_mac::frame`]: the frame check sequence and the header's fields.
//!
//! References we did not write:
//! 1. IEEE 802.11-2024 Annex I.1: the worked example's PSDU (Table I-1) ends with its FCS, as
//!    printed by the standard (the octets are in `radio-phy`'s fixture).
//! 2. CPython's `zlib.crc32` (`tools/ref/crc32_python.py`), a black box.
//!
//! The header's fields are worked by hand from §9.2.4.1 (Figure 9-3, Table 9-1) and §9.3.1.

#![allow(clippy::unwrap_used)]

use radio_mac::frame::{check, crc32, fcs, Header};

fn octets(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_standards_example_ends_with_its_fcs() {
    let text = include_str!("../../radio-phy/tests/fixtures/annex_i1_hashes.txt");
    let psdu = text.lines().find_map(|l| l.strip_prefix("psdu ")).unwrap();
    let psdu = octets(psdu);
    assert_eq!(psdu.len(), 100);
    assert_eq!(fcs(&psdu[..96]), psdu[96..]);
    assert_eq!(check(&psdu), Some(&psdu[..96]));
    // Every single wrong bit is seen, in the body and in the FCS.
    for bit in 0..800 {
        let mut bad = psdu.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(check(&bad), None, "bit {bit}");
    }
}

#[test]
fn crc32_is_zlibs() {
    let mut n = 0;
    for line in include_str!("fixtures/crc32_python.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let (m, want) = line.split_once(' ').unwrap();
        let m = octets(m.trim_start_matches('-'));
        assert_eq!(format!("{:08x}", crc32(&m)), want, "{} octets", m.len());
        n += 1;
    }
    assert_eq!(n, 15);
}

#[test]
fn the_header_worked_by_hand() {
    let ra = [2, 0, 0, 0, 0, 1];
    let ta = [2, 0, 0, 0, 0, 2];
    let frame = |fc: [u8; 2], len: usize| {
        let mut f = vec![fc[0], fc[1], 0x2c, 0x01];
        f.extend(ra);
        f.extend(ta);
        f.resize(len, 0);
        f
    };
    // First octet: version in B0–1, type in B2–3, subtype in B4–7 (Table 9-1).
    for (octet, name, has_ta) in [
        (0x80, "beacon", true),
        (0x40, "probe request", true),
        (0x50, "probe response", true),
        (0xb4, "RTS", true),
        (0xc4, "CTS", false),
        (0xd4, "ack", false),
        (0x84, "block ack request", true),
        (0x94, "block ack", true),
        (0x08, "data", true),
        (0x48, "null", true),
        (0x88, "QoS data", true),
        (0xc8, "QoS null", true),
    ] {
        let h = Header::parse(&frame([octet, 0], 24)).unwrap();
        assert_eq!(h.name(), name, "{octet:#x}");
        assert_eq!(h.ra, ra);
        assert_eq!(h.ta, has_ta.then_some(ta), "{name}");
        assert_eq!(h.duration, 0x012c);
        assert!(!h.retry && !h.protected);
    }
    // Second octet: To DS, From DS, More Fragments, Retry (B11), Power Management, More Data,
    // Protected Frame (B14), +HTC.
    let h = Header::parse(&frame([0x88, 0x08], 24)).unwrap();
    assert!(h.retry && !h.protected);
    let h = Header::parse(&frame([0x88, 0x40], 24)).unwrap();
    assert!(!h.retry && h.protected);
    // An acknowledgement is ten octets; one less has no receiver address, and a data frame of
    // ten has no transmitter's.
    assert!(Header::parse(&frame([0xd4, 0], 16)[..10]).is_some());
    assert!(Header::parse(&frame([0xd4, 0], 16)[..9]).is_none());
    assert!(Header::parse(&frame([0x08, 0], 16)[..15]).is_none());
    // A protocol version other than 0, and the reserved type 3 as such.
    assert!(Header::parse(&frame([0x81, 0], 24)).is_none());
    assert_eq!(
        Header::parse(&frame([0x0c, 0], 24)).unwrap().name(),
        "extension"
    );
}
