//! PPDU durations for the TDMA scheduler (R0-18): the HE SU PPDU of the TDMA profile
//! (ADR 0009 decision 3: 802.11ax single-user, LDPC, one stream on a 242-tone RU, at 20 MHz
//! or at half clock in 10 MHz) and the non-HT PPDU (the 802.11a fallback).
//!
//! IEEE 802.11ax-2021 §27.4.3 Equation (27-136), §27.3.12.5.2 for N_SYM with LDPC,
//! §27.3.13 for the packet extension, Equation (27-11) for L-SIG's LENGTH. Durations are in
//! ns, integers: every duration of the format is a whole number of ns. G1:
//! `tests/g1_he_timing.rs`, journal `docs/gates/ppdu.md`.
//!
//! Half clock is ours, not a mode of the standard (ADR 0009): every duration of the format
//! doubles, the packet extension and L-SIG's 4 µs unit included (as 802.11bd's Equation
//! (32-8) does at 10 MHz), so that a receiver of §27.3.13 at half clock recovers the PPDU.
//! The signal extension is a time of the 2.4 GHz rules and does not scale.

use crate::ldpc::{self, LdpcRate};
use crate::ppdu::{data_symbols, Rate, MAX_PSDU_LEN};

/// The sample clock: the standard's 20 MHz, or half of it (the 10 MHz mode, ADR 0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    /// 20 MHz.
    Full,
    /// 10 MHz: every duration doubles.
    Half,
}

impl Clock {
    fn k(self) -> u64 {
        match self {
            Clock::Full => 1,
            Clock::Half => 2,
        }
    }
}

/// The Data field's guard interval (802.11ax-2021 Table 27-12: T_GI1,Data, T_GI2,Data,
/// T_GI4,Data).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeGi {
    /// 0.8 µs.
    Gi0_8,
    /// 1.6 µs.
    Gi1_6,
    /// 3.2 µs.
    Gi3_2,
}

impl HeGi {
    fn ns(self) -> u64 {
        match self {
            HeGi::Gi0_8 => 800,
            HeGi::Gi1_6 => 1_600,
            HeGi::Gi3_2 => 3_200,
        }
    }
}

/// The HE-LTF symbol without its guard (Table 27-12: T_HE-LTF-1X, -2X, -4X).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeLtf {
    /// 3.2 µs.
    X1,
    /// 6.4 µs.
    X2,
    /// 12.8 µs.
    X4,
}

impl HeLtf {
    fn ns(self) -> u64 {
        match self {
            HeLtf::X1 => 3_200,
            HeLtf::X2 => 6_400,
            HeLtf::X4 => 12_800,
        }
    }
}

/// TXVECTOR NOMINAL_PACKET_PADDING (§27.3.13, Table 27-46's columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NominalPadding {
    /// 0 µs.
    Us0,
    /// 8 µs.
    Us8,
    /// 16 µs.
    Us16,
}

/// Midambles (TXVECTOR DOPPLER = 1) and their periodicity M_MA in data symbols (§27.3.11.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Midamble {
    /// DOPPLER = 0.
    None,
    /// A midamble after every 10 data symbols.
    Every10,
    /// A midamble after every 20 data symbols.
    Every20,
}

impl Midamble {
    fn period(self) -> u64 {
        match self {
            Midamble::None => 0,
            Midamble::Every10 => 10,
            Midamble::Every20 => 20,
        }
    }
}

/// One HE-MCS on a 242-tone RU, one stream, DCM 0 (802.11ax-2021 Table 27-79; N_SD,short
/// from Table 27-33).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeMcs {
    /// Coded bits per subcarrier (N_BPSCS).
    pub n_bpscs: usize,
    /// Coding rate.
    pub rate: LdpcRate,
    /// Coded bits per symbol (N_CBPS = 234·N_BPSCS).
    pub n_cbps: usize,
    /// Data bits per symbol (N_DBPS).
    pub n_dbps: usize,
    /// Coded bits per symbol segment (N_CBPS,short = 60·N_BPSCS).
    pub n_cbps_short: usize,
    /// Data bits per symbol segment (N_DBPS,short).
    pub n_dbps_short: usize,
}

/// The HE-MCS `mcs` (0 to 11), or `None`.
pub fn he_mcs(mcs: u8) -> Option<HeMcs> {
    let (n_bpscs, rate) = match mcs {
        0 => (1, LdpcRate::R1_2),
        1 => (2, LdpcRate::R1_2),
        2 => (2, LdpcRate::R3_4),
        3 => (4, LdpcRate::R1_2),
        4 => (4, LdpcRate::R3_4),
        5 => (6, LdpcRate::R2_3),
        6 => (6, LdpcRate::R3_4),
        7 => (6, LdpcRate::R5_6),
        8 => (8, LdpcRate::R3_4),
        9 => (8, LdpcRate::R5_6),
        10 => (10, LdpcRate::R3_4),
        11 => (10, LdpcRate::R5_6),
        _ => return None,
    };
    let (num, den) = rate.fraction();
    let n_cbps = 234 * n_bpscs;
    let n_cbps_short = 60 * n_bpscs;
    Some(HeMcs {
        n_bpscs,
        rate,
        n_cbps,
        n_dbps: n_cbps * num / den,
        n_cbps_short,
        n_dbps_short: n_cbps_short * num / den,
    })
}

/// An HE SU PPDU's parameters beyond its length: LDPC, one stream, no STBC, no DCM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeSuParams {
    /// HE-MCS, 0 to 11.
    pub mcs: u8,
    /// The Data field's guard interval.
    pub gi: HeGi,
    /// The HE-LTF size.
    pub ltf: HeLtf,
    /// NOMINAL_PACKET_PADDING; T_PE is its nominal value (§27.3.13 "should").
    pub padding: NominalPadding,
    /// Midambles.
    pub midamble: Midamble,
    /// 20 MHz or half clock.
    pub clock: Clock,
    /// aSignalExtension in ns: 0 at 5 and 6 GHz, 6 000 at 2.4 GHz (Table 27-54).
    pub signal_extension_ns: u64,
}

/// What an HE SU PPDU of a given APEP_LENGTH takes on the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeSuTime {
    /// Data symbols (N_SYM).
    pub n_sym: u64,
    /// The pre-FEC padding factor a, 1 to 4.
    pub a: u8,
    /// HE-SIG-A's LDPC Extra Symbol Segment.
    pub ldpc_extra: bool,
    /// Midambles (N_MA).
    pub n_ma: u64,
    /// The packet extension, ns.
    pub t_pe_ns: u64,
    /// HE-SIG-A's PE Disambiguity (Equation (27-118)).
    pub pe_disambiguity: bool,
    /// The PPDU's duration, signal extension included (Equation (27-136)), ns.
    pub txtime_ns: u64,
    /// L-SIG's LENGTH (Equation (27-11)).
    pub l_length: u16,
}

/// What `he_su_time` and `nonht_txtime_ns` refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingError {
    /// An HE-MCS outside 0 to 11.
    Mcs,
    /// A guard and HE-LTF pair an HE SU PPDU cannot signal.
    GiLtf,
    /// A length of 0, or above the format's limit.
    Length,
    /// Longer than L-SIG's LENGTH can announce, or than aPPDUMaxTime (5.484 ms, × 2 at half
    /// clock).
    TooLong,
}

impl std::fmt::Display for TimingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TimingError::Mcs => write!(f, "HE-MCS outside 0..=11"),
            TimingError::GiLtf => write!(f, "guard and HE-LTF pair not signalled in HE SU"),
            TimingError::Length => write!(f, "length outside the format's range"),
            TimingError::TooLong => write!(f, "PPDU longer than L-SIG or aPPDUMaxTime allow"),
        }
    }
}

impl std::error::Error for TimingError {}

/// Table 27-12: N_service 16; N_tail 0 with LDPC.
const N_SERVICE: usize = 16;
/// aPPDUMaxTime of an HE PPDU (Table 27-54), ns.
const PPDU_MAX_NS: u64 = 5_484_000;
/// L-STF + L-LTF + L-SIG at 20 MHz (Table 27-12: 8 + 8 + 4 µs), ns.
const T_LEGACY_NS: u64 = 20_000;
/// m of Equation (27-11) for an HE SU PPDU.
const M_SU: u64 = 2;

/// The duration of an HE SU PPDU carrying `apep_length` octets (§27.4.3).
pub fn he_su_time(apep_length: usize, p: &HeSuParams) -> Result<HeSuTime, TimingError> {
    let m = he_mcs(p.mcs).ok_or(TimingError::Mcs)?;
    // Far above what L-SIG can announce at any MCS; keeps the products small.
    if apep_length == 0 || apep_length > 1 << 20 {
        return Err(TimingError::Length);
    }
    if !gi_ltf_signalled(p.gi, p.ltf) {
        return Err(TimingError::GiLtf);
    }
    let (n_sym, a, ldpc_extra) = ldpc_symbols(apep_length, &m);
    let k = p.clock.k();
    let t_sym = k * (12_800 + p.gi.ns()); // T_SYM = T_DFT,HE + T_GI,Data
    let t_ltf_sym = k * (p.ltf.ns() + p.gi.ns()); // T_HE-LTF-SYM
                                                  // Table 27-15: one HE-LTF symbol for one space-time stream.
    let n_ltf = 1;
    // (27-121), HE SU: T_RL-SIG + T_HE-SIG-A + T_HE-STF-NT + N_HE-LTF·T_HE-LTF-SYM.
    let t_pre = k * (4_000 + 8_000 + 4_000) + n_ltf * t_ltf_sym;
    // (27-112).
    let n_ma = match p.midamble.period() {
        0 => 0,
        period => (n_sym - 1).div_ceil(period).saturating_sub(1),
    };
    // Table 27-46, the nominal T_PE.
    let pe_us = match (p.padding, a) {
        (NominalPadding::Us0, _) => 0,
        (NominalPadding::Us8, 3) => 4,
        (NominalPadding::Us8, 4) => 8,
        (NominalPadding::Us8, _) => 0,
        (NominalPadding::Us16, a) => 4 * u64::from(a),
    };
    let t_pe = k * 1_000 * pe_us;
    // (27-136).
    let txtime = k * T_LEGACY_NS
        + t_pre
        + n_sym * t_sym
        + n_ma * n_ltf * t_ltf_sym
        + t_pe
        + p.signal_extension_ns;
    // (27-11) and (27-118), in units of 4k µs after the legacy fields.
    let unit = k * 4_000;
    let after = txtime - p.signal_extension_ns - k * T_LEGACY_NS;
    let l_length = after.div_ceil(unit) * 3 - 3 - M_SU;
    if l_length > 4095 || txtime > k * PPDU_MAX_NS {
        return Err(TimingError::TooLong);
    }
    let rounding = (unit - after % unit) % unit; // 4·(⌈x/4⌉ − x/4)
    Ok(HeSuTime {
        n_sym,
        a,
        ldpc_extra,
        n_ma,
        t_pe_ns: t_pe,
        pe_disambiguity: t_pe + rounding >= t_sym,
        txtime_ns: txtime,
        // Checked ≤ 4095 just above.
        l_length: l_length as u16,
    })
}

/// The guard and HE-LTF pairs HE-SIG-A's GI+HE-LTF Size subfield signals in an HE SU PPDU
/// without DCM and STBC (802.11ax-2021 Table 27-19): 1x and 0.8 µs, 2x and 0.8, 2x and 1.6,
/// 4x and 3.2. (4x with 0.8 µs needs DCM and STBC both applied.)
pub fn gi_ltf_signalled(gi: HeGi, ltf: HeLtf) -> bool {
    matches!(
        (ltf, gi),
        (HeLtf::X1, HeGi::Gi0_8)
            | (HeLtf::X2, HeGi::Gi0_8)
            | (HeLtf::X2, HeGi::Gi1_6)
            | (HeLtf::X4, HeGi::Gi3_2)
    )
}

/// N_SYM, a and the LDPC extra symbol of an HE SU PPDU without STBC (§27.3.12.5.2 with
/// §27.3.12.2's pre-FEC padding).
fn ldpc_symbols(apep_length: usize, m: &HeMcs) -> (u64, u8, bool) {
    let bits = 8 * apep_length + N_SERVICE;
    let n_excess = bits % m.n_dbps; // (27-60)
    let a_init = match n_excess {
        0 => 4,
        e => e.div_ceil(m.n_dbps_short).min(4), // (27-61)
    };
    let n_sym_init = bits.div_ceil(m.n_dbps); // (27-64)
    let (dbps_last, cbps_last) = if a_init == 4 {
        (m.n_dbps, m.n_cbps)
    } else {
        (a_init * m.n_dbps_short, a_init * m.n_cbps_short) // (27-62)
    };
    let n_pld = (n_sym_init - 1) * m.n_dbps + dbps_last; // (27-68)
    let n_avbits = (n_sym_init - 1) * m.n_cbps + cbps_last; // (27-69)
    let (n_cw, length) = ldpc::codewords(n_pld, n_avbits, m.rate);
    let (n_shrt, n_punc) = ldpc::shorten_puncture(n_pld, n_avbits, n_cw, length, m.rate);
    let n_sym_init = n_sym_init as u64;
    // a_init ≤ 4, so the casts below are exact.
    if !ldpc::extra_symbol_needed(n_cw, length, n_shrt, n_punc, m.rate) {
        (n_sym_init, a_init as u8, false) // (27-72)
    } else if a_init == 4 {
        (n_sym_init + 1, 1, true) // (27-71)
    } else {
        (n_sym_init, a_init as u8 + 1, true)
    }
}

/// The duration of a non-HT PPDU of `length` octets at `rate`, ns: T_PREAMBLE + T_SIGNAL +
/// N_SYM·T_SYM (802.11ax-2021 Table 27-12 at 20 MHz: 16 + 4 + 4·N_SYM µs; 802.11bd-2022
/// Table 32-6 at 10 MHz: 32 + 8 + 8·N_SYM µs).
pub fn nonht_txtime_ns(rate: Rate, length: usize, clock: Clock) -> Result<u64, TimingError> {
    if !(1..=MAX_PSDU_LEN).contains(&length) {
        return Err(TimingError::Length);
    }
    let n_sym = data_symbols(rate, length) as u64;
    Ok(clock.k() * (T_LEGACY_NS + 4_000 * n_sym))
}
