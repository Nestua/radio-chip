//! The MAC's golden model (R0-18 onwards). First: [`access`], the TDMA profile's channel
//! access checked against ETSI's rules for frame-based equipment; then [`sched`], the scheduler
//! whose every timeline that checker passes. Definitions and evidence: `docs/gates/mac_access.md`
//! and `docs/gates/mac_sched.md`.

pub mod access;
pub mod sched;
