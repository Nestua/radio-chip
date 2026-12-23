//! G1 for the PPDU durations of `he_timing` (`docs/gates/ppdu.md`, 2026-12-20, R0-18).
//!
//! References, none of them the transmit-side code under test:
//! - IEEE 802.11ax-2021 Table 27-79 (HE-MCSs for a 242-tone RU, NSS = 1): N_CBPS, N_DBPS and
//!   the data rates printed at each guard interval.
//! - The standard's receive side, §27.3.13: Equations (27-119), (27-120) and (27-122) recover
//!   N_SYM, T_PE and N_MA from L-SIG's LENGTH, the PE Disambiguity bit and the midamble
//!   periodicity alone. A receiver built from them here must land on the transmitter's
//!   numbers for every length, MCS, guard, HE-LTF size, padding and midamble period.
//! - §19.3.11.7.5 d)'s condition and §27.3.12.5.2's Equations (27-68) to (27-72), written
//!   out again here in floating point as the text prints them (0.1, 1.2, 0.3), separately
//!   from the integer form in the library.
//! - Non-HT timing: 802.11ax-2021 Table 27-12 (L-STF 8 µs, L-LTF 8 µs, L-SIG 4 µs, 4 µs
//!   symbols) and 802.11bd-2022 Table 32-6 (16, 16, 8 µs and 8 µs symbols at 10 MHz), with
//!   L-SIG's LENGTH equations (27-11) and (32-8) as the inverse a legacy receiver uses.
#![allow(clippy::unwrap_used)]

use radio_phy::he_timing::{
    gi_ltf_signalled, he_mcs, he_su_time, nonht_txtime_ns, Clock, HeGi, HeLtf, HeSuParams,
    Midamble, NominalPadding,
};
use radio_phy::ldpc::LdpcRate;
use radio_phy::ppdu::{data_symbols, Rate};

const GIS: [HeGi; 3] = [HeGi::Gi0_8, HeGi::Gi1_6, HeGi::Gi3_2];
const LTFS: [HeLtf; 3] = [HeLtf::X1, HeLtf::X2, HeLtf::X4];
const PADS: [NominalPadding; 3] = [
    NominalPadding::Us0,
    NominalPadding::Us8,
    NominalPadding::Us16,
];
const MIDS: [Midamble; 3] = [Midamble::None, Midamble::Every10, Midamble::Every20];

fn gi_ns(g: HeGi) -> u64 {
    match g {
        HeGi::Gi0_8 => 800,
        HeGi::Gi1_6 => 1600,
        HeGi::Gi3_2 => 3200,
    }
}

fn ltf_ns(l: HeLtf) -> u64 {
    match l {
        HeLtf::X1 => 3200,
        HeLtf::X2 => 6400,
        HeLtf::X4 => 12800,
    }
}

/// Table 27-79, DCM 0: (N_BPSCS, R, N_CBPS, N_DBPS, Mb/s × 10 at 0.8, 1.6, 3.2 µs GI).
const TABLE_27_79: [(usize, LdpcRate, usize, usize, [u32; 3]); 12] = [
    (1, LdpcRate::R1_2, 234, 117, [86, 81, 73]),
    (2, LdpcRate::R1_2, 468, 234, [172, 163, 146]),
    (2, LdpcRate::R3_4, 468, 351, [258, 244, 219]),
    (4, LdpcRate::R1_2, 936, 468, [344, 325, 293]),
    (4, LdpcRate::R3_4, 936, 702, [516, 488, 439]),
    (6, LdpcRate::R2_3, 1404, 936, [688, 650, 585]),
    (6, LdpcRate::R3_4, 1404, 1053, [774, 731, 658]),
    (6, LdpcRate::R5_6, 1404, 1170, [860, 813, 731]),
    (8, LdpcRate::R3_4, 1872, 1404, [1032, 975, 878]),
    (8, LdpcRate::R5_6, 1872, 1560, [1147, 1083, 975]),
    (10, LdpcRate::R3_4, 2340, 1755, [1290, 1219, 1097]),
    (10, LdpcRate::R5_6, 2340, 1950, [1434, 1354, 1219]),
];

#[test]
fn mcs_table_27_79() {
    for (mcs, &(bpscs, rate, cbps, dbps, rates)) in TABLE_27_79.iter().enumerate() {
        let m = he_mcs(mcs as u8).unwrap();
        assert_eq!(
            (m.n_bpscs, m.rate, m.n_cbps, m.n_dbps),
            (bpscs, rate, cbps, dbps),
            "MCS {mcs}"
        );
        // Table 27-33: N_SD,short = 60 for a 242-tone RU without DCM.
        assert_eq!(m.n_cbps_short, 60 * bpscs, "MCS {mcs}");
        let (num, den) = rate.fraction();
        assert_eq!(m.n_dbps_short * den, m.n_cbps_short * num, "MCS {mcs}");
        for (g, &printed) in GIS.iter().zip(&rates) {
            // Rate = N_DBPS / T_SYM, printed to 0.1 Mb/s: N_DBPS / T_SYM[µs] × 10, rounded.
            let t_sym = 12_800 + gi_ns(*g);
            let tenths = (dbps as u64 * 10_000 * 2 + t_sym) / (2 * t_sym);
            assert_eq!(tenths as u32, printed, "MCS {mcs} GI {g:?}");
        }
    }
    assert!(he_mcs(12).is_none());
}

#[test]
fn gi_and_ltf_pairs_of_table_27_19() {
    // DCM 0, STBC 0: GI+HE-LTF Size 0 to 3.
    let signalled = [
        (HeGi::Gi0_8, HeLtf::X1),
        (HeGi::Gi0_8, HeLtf::X2),
        (HeGi::Gi1_6, HeLtf::X2),
        (HeGi::Gi3_2, HeLtf::X4),
    ];
    for gi in GIS {
        for ltf in LTFS {
            let p = HeSuParams {
                mcs: 0,
                gi,
                ltf,
                padding: NominalPadding::Us0,
                midamble: Midamble::None,
                clock: Clock::Full,
                signal_extension_ns: 0,
            };
            let want = signalled.contains(&(gi, ltf));
            assert_eq!(gi_ltf_signalled(gi, ltf), want, "{gi:?} {ltf:?}");
            assert_eq!(he_su_time(100, &p).is_ok(), want, "{gi:?} {ltf:?}");
        }
    }
}

/// The receiver of §27.3.13, in ns, at a clock factor k (every duration × k; the L-SIG
/// arithmetic in units of 4k µs, as Equation (32-8) does it at 10 MHz).
struct Rx {
    n_sym: u64,
    t_pe: u64,
    n_ma: u64,
}

fn receive(l_length: u64, b_pe: u64, p: &HeSuParams, n_ltf: u64) -> Rx {
    let k = match p.clock {
        Clock::Full => 1,
        Clock::Half => 2,
    };
    let m = 2; // HE SU PPDU, Equation (27-11)
    let t_sym = k * (12_800 + gi_ns(p.gi));
    let t_ltf_sym = k * (ltf_ns(p.ltf) + gi_ns(p.gi));
    // (27-121), HE SU: T_RL-SIG + T_HE-SIG-A + T_HE-STF-NT + N_HE-LTF·T_HE-LTF-SYM.
    let t_pre = k * (4_000 + 8_000 + 4_000) + n_ltf * t_ltf_sym;
    // After L-STF, L-LTF and L-SIG (20 µs): the time L-SIG announces, less the extension.
    let announced = (l_length + m + 3) / 3 * 4_000 * k;
    let m_ma = match p.midamble {
        Midamble::None => 0,
        Midamble::Every10 => 10,
        Midamble::Every20 => 20,
    };
    // (27-122).
    let n_ma = if m_ma == 0 {
        0
    } else {
        let t_ma = m_ma * t_sym + n_ltf * t_ltf_sym;
        let left = announced as i64 - t_pre as i64 - ((b_pe + 2) * t_sym) as i64;
        if left <= 0 {
            0
        } else {
            left as u64 / t_ma
        }
    };
    // (27-119).
    let n_sym = (announced - t_pre - n_ma * n_ltf * t_ltf_sym) / t_sym - b_pe;
    // (27-120), the PE in whole 4 µs (here 4k µs) units.
    let rest = announced - t_pre - n_sym * t_sym - n_ma * n_ltf * t_ltf_sym;
    let unit = 4_000 * k;
    Rx {
        n_sym,
        t_pe: rest / unit * unit,
        n_ma,
    }
}

#[test]
fn the_standards_receiver_recovers_every_ppdu() {
    let mut checked = 0usize;
    for clock in [Clock::Full, Clock::Half] {
        for se in [0, 6_000] {
            for mcs in 0..12u8 {
                for gi in GIS {
                    for ltf in LTFS {
                        if !gi_ltf_signalled(gi, ltf) {
                            continue;
                        }
                        for padding in PADS {
                            for midamble in MIDS {
                                let p = HeSuParams {
                                    mcs,
                                    gi,
                                    ltf,
                                    padding,
                                    midamble,
                                    clock,
                                    signal_extension_ns: se,
                                };
                                let mut apep = 1usize;
                                while apep <= 12_000 {
                                    let Ok(t) = he_su_time(apep, &p) else {
                                        break; // past L-SIG's 4095 or the PPDU's maximum
                                    };
                                    let rx = receive(
                                        u64::from(t.l_length),
                                        u64::from(t.pe_disambiguity),
                                        &p,
                                        1,
                                    );
                                    assert_eq!(
                                        (rx.n_sym, rx.t_pe, rx.n_ma),
                                        (t.n_sym, t.t_pe_ns, t.n_ma),
                                        "APEP {apep}, {p:?}, {t:?}"
                                    );
                                    checked += 1;
                                    apep += 1 + apep / 7;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 100_000, "{checked}");
}

/// §27.3.12.5.2 as printed, in floating point: N_SYM, a and the LDPC extra symbol for an
/// HE SU PPDU without STBC.
fn n_sym_as_printed(apep: usize, mcs: u8) -> (u64, u8, bool) {
    let m = he_mcs(mcs).unwrap();
    let (num, den) = m.rate.fraction();
    let r = num as f64 / den as f64;
    let bits = 8 * apep + 16; // N_tail = 0 with LDPC, N_service = 16 (Table 27-12)
    let n_excess = bits % m.n_dbps; // (27-60)
    let a_init = if n_excess == 0 {
        4
    } else {
        (n_excess.div_ceil(m.n_dbps_short)).min(4) // (27-61)
    };
    let n_sym_init = bits.div_ceil(m.n_dbps); // (27-64)
    let (dbps_last, cbps_last) = if a_init == 4 {
        (m.n_dbps, m.n_cbps)
    } else {
        (a_init * m.n_dbps_short, a_init * m.n_cbps_short) // (27-62)
    };
    let n_pld = ((n_sym_init - 1) * m.n_dbps + dbps_last) as f64; // (27-68)
    let n_avbits = ((n_sym_init - 1) * m.n_cbps + cbps_last) as f64; // (27-69)
                                                                     // §19.3.11.7.5 b), Table 19-16.
    let (n_cw, l) = if n_avbits <= 648.0 {
        (
            1.0,
            if n_avbits >= n_pld + 912.0 * (1.0 - r) {
                1296.0
            } else {
                648.0
            },
        )
    } else if n_avbits <= 1296.0 {
        (
            1.0,
            if n_avbits >= n_pld + 1464.0 * (1.0 - r) {
                1944.0
            } else {
                1296.0
            },
        )
    } else if n_avbits <= 1944.0 {
        (1.0, 1944.0)
    } else if n_avbits <= 2592.0 {
        (
            2.0,
            if n_avbits >= n_pld + 2916.0 * (1.0 - r) {
                1944.0
            } else {
                1296.0
            },
        )
    } else {
        ((n_pld / (1944.0 * r)).ceil(), 1944.0)
    };
    let n_shrt = (n_cw * l * r - n_pld).max(0.0); // (19-37)
    let n_punc = (n_cw * l - n_avbits - n_shrt).max(0.0); // (19-38)
    let parity = n_cw * l * (1.0 - r);
    let extra =
        (n_punc > 0.1 * parity && n_shrt < 1.2 * n_punc * r / (1.0 - r)) || n_punc > 0.3 * parity;
    if !extra {
        (n_sym_init as u64, a_init as u8, false) // (27-72)
    } else if a_init == 4 {
        (n_sym_init as u64 + 1, 1, true) // (27-71)
    } else {
        (n_sym_init as u64, a_init as u8 + 1, true)
    }
}

#[test]
fn ldpc_symbols_as_printed() {
    let mut extras = 0;
    let mut a_seen = [false; 5];
    for mcs in 0..12u8 {
        let p = HeSuParams {
            mcs,
            gi: HeGi::Gi0_8,
            ltf: HeLtf::X2,
            padding: NominalPadding::Us16,
            midamble: Midamble::None,
            clock: Clock::Full,
            signal_extension_ns: 0,
        };
        for apep in 1..=6_000 {
            let Ok(t) = he_su_time(apep, &p) else { break };
            let want = n_sym_as_printed(apep, mcs);
            assert_eq!((t.n_sym, t.a, t.ldpc_extra), want, "MCS {mcs} APEP {apep}");
            extras += usize::from(t.ldpc_extra);
            a_seen[usize::from(t.a)] = true;
        }
    }
    // The sweep reaches every branch: the extra symbol taken, and every a.
    assert!(extras > 100, "{extras}");
    assert_eq!(a_seen, [false, true, true, true, true]);
}

#[test]
fn packet_extension_table_27_46() {
    // Rows a = 1..4; columns nominal padding 0, 8, 16 µs.
    let table = [[0, 0, 4], [0, 0, 8], [0, 4, 12], [0, 8, 16]];
    for clock in [Clock::Full, Clock::Half] {
        let k = if matches!(clock, Clock::Half) { 2 } else { 1 };
        for (c, padding) in PADS.iter().enumerate() {
            for apep in 1..=3_000 {
                let p = HeSuParams {
                    mcs: 4,
                    gi: HeGi::Gi1_6,
                    ltf: HeLtf::X2,
                    padding: *padding,
                    midamble: Midamble::None,
                    clock,
                    signal_extension_ns: 0,
                };
                let t = he_su_time(apep, &p).unwrap();
                assert_eq!(
                    t.t_pe_ns,
                    k * 1_000 * table[usize::from(t.a) - 1][c],
                    "{t:?}"
                );
            }
        }
    }
}

#[test]
fn txtime_equation_27_136() {
    // The sum itself, against the fields' durations of Table 27-12, at one point a midamble
    // and the extension are present: 20 + T_HE-PREAMBLE + N_SYM·T_SYM + N_MA·N_LTF·T_LTF-SYM
    // + T_PE + SignalExtension.
    let p = HeSuParams {
        mcs: 3,
        gi: HeGi::Gi1_6,
        ltf: HeLtf::X2,
        padding: NominalPadding::Us8,
        midamble: Midamble::Every10,
        clock: Clock::Full,
        signal_extension_ns: 6_000,
    };
    let t = he_su_time(1_500, &p).unwrap();
    let t_sym = 14_400;
    let t_ltf_sym = 8_000;
    assert!(t.n_ma > 0);
    let want = 20_000
        + (4_000 + 8_000 + 4_000 + t_ltf_sym)
        + t.n_sym * t_sym
        + t.n_ma * t_ltf_sym
        + t.t_pe_ns
        + 6_000;
    assert_eq!(t.txtime_ns, want);
    // (27-11): LENGTH = ⌈(TXTIME − SE − 20)/4⌉·3 − 3 − m, m = 2.
    let l = (want - 6_000 - 20_000).div_ceil(4_000) * 3 - 5;
    assert_eq!(u64::from(t.l_length), l);
    // (27-112): N_MA = max(0, ⌈(N_SYM − 1)/M_MA⌉ − 1).
    assert_eq!(t.n_ma, (t.n_sym - 1).div_ceil(10) - 1);
}

#[test]
fn nonht_timing_tables_and_lsig() {
    for rate in [
        Rate::R6,
        Rate::R9,
        Rate::R12,
        Rate::R18,
        Rate::R24,
        Rate::R36,
        Rate::R48,
        Rate::R54,
    ] {
        for length in [1usize, 14, 100, 1500, 4095] {
            let n = data_symbols(rate, length) as u64;
            // 802.11ax Table 27-12: 8 + 8 + 4 µs, then 4 µs symbols.
            assert_eq!(
                nonht_txtime_ns(rate, length, Clock::Full).unwrap(),
                20_000 + 4_000 * n
            );
            // 802.11bd Table 32-6 at 10 MHz: 16 + 16 + 8 µs, then 8 µs symbols.
            assert_eq!(
                nonht_txtime_ns(rate, length, Clock::Half).unwrap(),
                40_000 + 8_000 * n
            );
        }
    }
    // A legacy receiver reads the duration back from LENGTH at the lowest rate: (27-11) with
    // m = 0 at 20 MHz and (32-8) at 10 MHz (3 Mb/s, R6 at half clock) take TXTIME to 3·N − 3,
    // which must be a LENGTH of exactly that duration.
    for n in 2..=1366u64 {
        let l = (3 * n - 3) as usize;
        let full = nonht_txtime_ns(Rate::R6, l, Clock::Full).unwrap();
        assert_eq!((full - 20_000).div_ceil(4_000) * 3 - 3, l as u64);
        let half = nonht_txtime_ns(Rate::R6, l, Clock::Half).unwrap();
        assert_eq!((half - 40_000).div_ceil(8_000) * 3 - 3, l as u64);
    }
    assert!(nonht_txtime_ns(Rate::R6, 0, Clock::Full).is_err());
    assert!(nonht_txtime_ns(Rate::R6, 4096, Clock::Full).is_err());
}

#[test]
fn ppdu_max_time_and_signal_extension() {
    // aPPDUMaxTime 5.484 ms (Table 27-54), × 2 at half clock. With the 6 µs extension L-SIG
    // can announce up to about 5.493 ms, so the maximum is what binds; at half clock both
    // double, and a PPDU over 5.484 ms is still accepted.
    let mut over_full_max_at_half = false;
    for clock in [Clock::Full, Clock::Half] {
        let k = if matches!(clock, Clock::Half) { 2 } else { 1 };
        for mcs in [0u8, 1, 4] {
            let p = HeSuParams {
                mcs,
                gi: HeGi::Gi3_2,
                ltf: HeLtf::X4,
                padding: NominalPadding::Us16,
                midamble: Midamble::Every20,
                clock,
                signal_extension_ns: 6_000,
            };
            let mut longest = 0;
            for apep in 1..=40_000 {
                if let Ok(t) = he_su_time(apep, &p) {
                    assert!(t.txtime_ns <= k * 5_484_000, "{p:?} {t:?}");
                    longest = longest.max(t.txtime_ns);
                }
            }
            // Within one data symbol plus midamble and PE of the maximum: the limit was reached.
            assert!(longest + k * 50_000 > k * 5_484_000, "{p:?} {longest}");
            over_full_max_at_half |= k == 2 && longest > 5_484_000;
        }
    }
    assert!(over_full_max_at_half);
    // The signal extension is a time of the 2.4 GHz rules: 6 µs at either clock, outside
    // L-SIG's LENGTH.
    for clock in [Clock::Full, Clock::Half] {
        let p = HeSuParams {
            mcs: 5,
            gi: HeGi::Gi0_8,
            ltf: HeLtf::X2,
            padding: NominalPadding::Us8,
            midamble: Midamble::None,
            clock,
            signal_extension_ns: 0,
        };
        let without = he_su_time(1_000, &p).unwrap();
        let with = he_su_time(
            1_000,
            &HeSuParams {
                signal_extension_ns: 6_000,
                ..p
            },
        )
        .unwrap();
        assert_eq!(with.txtime_ns, without.txtime_ns + 6_000, "{clock:?}");
        assert_eq!(with.l_length, without.l_length, "{clock:?}");
    }
}

#[test]
fn refusals() {
    let p = HeSuParams {
        mcs: 12,
        gi: HeGi::Gi0_8,
        ltf: HeLtf::X2,
        padding: NominalPadding::Us0,
        midamble: Midamble::None,
        clock: Clock::Full,
        signal_extension_ns: 0,
    };
    assert!(he_su_time(100, &p).is_err());
    let p = HeSuParams { mcs: 0, ..p };
    assert!(he_su_time(0, &p).is_err());
    // L-SIG's LENGTH stops at 4095: about 5.46 ms (aPPDUMaxTime 5.484 ms).
    assert!(he_su_time(6_000, &p).is_err());
    let t = he_su_time(5_000, &p).unwrap();
    assert!(t.l_length <= 4095 && t.txtime_ns <= 5_484_000, "{t:?}");
}

/// N_SYM from a table we did not write: the "known" durations of ns-3's test of its Wi-Fi model
/// (ns-3.44, src/wifi/test/tx-duration-test.cc, HE SU at 20 MHz and 5 GHz; the numbers only, no
/// code). Each duration less ns-3's 44 µs before the data is a whole number of symbols. ns-3
/// models neither the LDPC extra symbol segment nor the pre-FEC padding factor.
#[test]
fn n_sym_is_the_one_in_ns3s_known_durations() {
    // Octets, HE-MCS, duration in ns with a guard of 0.8, 1.6 and 3.2 µs.
    const KNOWN: [(usize, u8, [u64; 3]); 6] = [
        (1536, 0, [1_485_600, 1_570_400, 1_740_000]),
        (76, 0, [125_600, 130_400, 140_000]),
        (14, 0, [71_200, 72_800, 76_000]),
        (1536, 11, [139_200, 144_800, 156_000]),
        (76, 11, [57_600, 58_400, 60_000]),
        (14, 11, [57_600, 58_400, 60_000]),
    ];
    let forms = [
        (HeGi::Gi0_8, HeLtf::X2, 13_600),
        (HeGi::Gi1_6, HeLtf::X2, 14_400),
        (HeGi::Gi3_2, HeLtf::X4, 16_000),
    ];
    for (octets, mcs, durations) in KNOWN {
        for ((gi, ltf, t_sym), known) in forms.into_iter().zip(durations) {
            assert_eq!((known - 44_000) % t_sym, 0);
            let p = HeSuParams {
                mcs,
                gi,
                ltf,
                clock: Clock::Full,
                padding: NominalPadding::Us0,
                midamble: Midamble::None,
                signal_extension_ns: 0,
            };
            let got = he_su_time(octets, &p).unwrap();
            assert_eq!(
                got.n_sym,
                (known - 44_000) / t_sym,
                "{octets} octets, HE-MCS {mcs}, {gi:?}: a {}, extra {}",
                got.a,
                got.ldpc_extra
            );
        }
    }
}
