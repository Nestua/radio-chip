//! The receiver's data path as a stream (ADR 0010, decision 6.1b): the hand-off's beats in,
//! SIGNAL's verdict, the frame's start, its octets and its end out — the decoder of
//! [`crate::rx_ofdm_fixed::decode_ppdu_fixed`] taken apart so that each sample is seen once,
//! in order, and only the current symbol's FFT window is held.
//!
//! The arithmetic is the whole-buffer decoder's own (`channel_with`, `symbol_with`,
//! `signal_checked`, the scrambler seed's search), and the Viterbi decoder is
//! [`WindowedViterbi`], the streaming form of `decode_windowed`. One symbol after another
//! (decision 2): symbol i + 1's window is placed when symbol i's tracker step has ended, by
//! the tracker's shift, so 15, 16 or 17 samples pass between two windows.
//!
//! What the whole-buffer decoder leaves open, settled here (ADR 0010, Context 3; the journal
//! `docs/gates/rx_ofdm.md`, 2026-11-23):
//! - **a scrambler seed of zero** (the first seven SERVICE bits all zero) is known before the
//!   first octet: no octet is handed on, the end is [`RxDataEnd::Seed`], given where the last
//!   octet would have been (the frame is read to its end, as the RTL's reader cannot know
//!   earlier that it is over: `docs/gates/rx_data.md`, G0);
//! - **a window that needs samples past the stream's end** (the end mark comes first): the
//!   end is [`RxDataEnd::Truncated`], after whatever octets were already out;
//! - **the number of data symbols** for the verdict is [`SignalVerdict::of`]'s;
//! - **a mark that aborts the packet** after some octets: the end is
//!   [`RxDataEnd::Aborted`] with the mark's kind; the frame check is the MAC's (decision 5);
//! - **a new packet's first beat while the last one is still being decoded**: the last one
//!   is finished first and the new stream waits in the hand-off's history. In this model
//!   nothing takes time, so a frame is finished at the beat that completes its last window;
//!   that the wait fits the history is the schedule's (decision 6.1c). A first beat that
//!   comes without a mark before it ends the packet in flight as aborted by an acquisition;
//! - **the frame's end at the antenna**: given with the start, in samples from the stream's
//!   first one (one past the last data symbol's last sample, by the rate and length, not by
//!   the tracker); the top level adds the stream's place.
//!
//! **Over N chains** (R0-17 gate 4, ADR 0013, `docs/gates/rx_data.md` 2026-12-16): one stream
//! for the link, N samples a beat in lockstep ([`LinkBeat`], [`RxDataFixed::new_link`]), the
//! chains' map to their transceivers held. The arithmetic is then
//! [`crate::rx_ofdm_fixed::estimate_link_fixed`] and
//! [`crate::rx_ofdm_fixed::symbol_soft_link`], as [`crate::rx_ofdm_fixed::decode_ppdu_link`]
//! decodes; with one chain it is the single-chain path's, to the bit.

use crate::convolutional::CodeRate;
use crate::modulation::Modulation;
use crate::ppdu::data_symbols;
use crate::rx_front_fixed::{
    HandoffBeat, HandoffConfig, HandoffEnd, HandoffStart, SignalVerdict, IQ,
};
use crate::rx_octets::RxOctets;
use crate::rx_ofdm::{
    signal_checked, symbol_start, RxOfdmConfig, RxOfdmError, Signal, SignalCheck,
};
use crate::rx_ofdm_fixed::{
    channel_with, estimate_link_fixed, link_tracker_constants, symbol_soft_link, symbol_with,
    tables, tracker_constants, FixedChannel, FixedLink, FixedOfdmConfig, FixedTracking, Tables,
};
use crate::viterbi::WindowedViterbi;

/// Samples of an FFT window.
const FFT_SIZE: usize = 64;
/// The two long training symbols' windows, from the stream's first sample.
const LTF_LEN: usize = 2 * FFT_SIZE;

/// How a frame's decoding ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxDataEnd {
    /// Every octet of the PSDU has been handed on (right or wrong: the MAC checks).
    Decoded,
    /// SIGNAL did not decode (parity, rate or length); no start was given.
    Signal(RxOfdmError),
    /// The first seven SERVICE bits were all zero: no scrambler seed; no octet was given. It
    /// comes where the last octet would have.
    Seed,
    /// The stream's end mark came before the frame's last window.
    Truncated,
    /// An abort mark (or a first beat with no mark before it) ended the packet.
    Aborted(HandoffEnd),
}

/// What the first octet carries besides itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstOctet {
    /// The transmitter's scrambler seed.
    pub seed: u8,
    /// The SERVICE field's 16 bits, descrambled, first transmitted bit in bit 0.
    pub service: u16,
}

/// What the data path gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxDataEvent {
    /// SIGNAL's verdict for the front's hold (`RxHandoffFixed::signal`), with the stream's
    /// tag; `None`: SIGNAL failed.
    Verdict {
        /// The tag of the stream's first beat.
        packet: u8,
        /// The verdict.
        verdict: Option<SignalVerdict>,
        /// SIGNAL's check, what the verdict's patience was taken from (`None`: failed).
        check: Option<SignalCheck>,
    },
    /// `rx_start`: SIGNAL decoded.
    Start {
        /// The SIGNAL field.
        signal: Signal,
        /// The frame's end at the antenna, in samples from the stream's first one.
        frame_end: usize,
    },
    /// One octet of the PSDU, descrambled, in order.
    Octet {
        /// The octet (first received bit in bit 0).
        octet: u8,
        /// On the first octet only.
        first: Option<FirstOctet>,
    },
    /// `rx_end`.
    End(RxDataEnd),
}

/// One beat of a link's stream over N chains: N samples in lockstep, or a mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkBeat {
    /// Each chain's sample, in the chains' order; `first` on the stream's first beat.
    Sample {
        /// The samples, one a chain.
        zs: Vec<IQ>,
        /// The packet's CFO word and tag, on a stream's first beat only.
        first: Option<HandoffStart>,
    },
    /// The end or abort mark.
    End(HandoffEnd),
}

/// The channel a frame is decoded with: one chain's, or the link's.
#[derive(Debug, Clone)]
enum Chan {
    One(Box<FixedChannel>),
    Link(Box<FixedLink>),
}

/// The decoding of one frame after SIGNAL.
#[derive(Debug, Clone)]
struct Frame {
    ch: Chan,
    signal: Signal,
    symbols: usize,
    /// The next data symbol (1-based: 0 is SIGNAL).
    next: usize,
    viterbi: WindowedViterbi,
    /// The descrambler and the octets.
    octets: RxOctets,
}

#[derive(Debug, Clone)]
enum Phase {
    /// No stream: beats are dropped until a first beat.
    Idle,
    /// Before SIGNAL's verdict: the long training field is kept whole for the channel, a
    /// chain's at a time.
    Training { ltf: Vec<Vec<IQ>> },
    /// Data symbols.
    Data(Box<Frame>),
}

/// The streaming data path; see the module's documentation.
#[derive(Debug, Clone)]
pub struct RxDataFixed {
    cfg: RxOfdmConfig,
    fx: FixedOfdmConfig,
    pace: HandoffConfig,
    ratio: Option<u16>,
    t: Tables,
    phase: Phase,
    packet: u8,
    /// Samples of the stream so far.
    n: usize,
    tracking: FixedTracking,
    /// The chains' transceivers (one chain: `[0]`).
    map: Vec<usize>,
    /// The window being filled, a chain's at a time.
    window: Vec<Vec<IQ>>,
}

impl RxDataFixed {
    /// A data path decoding with `cfg` and the widths `fx`, giving verdicts by `pace`, the
    /// tracker started from the first beat's CFO word and the fs/fc register `ratio`
    /// ([`crate::rx_ofdm_fixed::clock_ratio`]; `None`: the tracker's prior alone). `None`
    /// for widths that cannot decode.
    pub fn new(
        cfg: RxOfdmConfig,
        fx: FixedOfdmConfig,
        pace: HandoffConfig,
        ratio: Option<u16>,
    ) -> Option<Self> {
        Some(Self {
            cfg,
            t: tables(&fx)?,
            fx,
            pace,
            ratio,
            phase: Phase::Idle,
            packet: 0,
            n: 0,
            tracking: FixedTracking::unknown(&fx),
            map: vec![0],
            window: vec![Vec::with_capacity(FFT_SIZE)],
        })
    }

    /// [`RxDataFixed::new`] over a link of N chains: chain i on transceiver `transceiver[i]`,
    /// every transceiver 0 … T − 1 with at least one chain. `None` for an empty or gapped map
    /// or widths that cannot decode. Beats come by [`RxDataFixed::push_link`].
    pub fn new_link(
        cfg: RxOfdmConfig,
        fx: FixedOfdmConfig,
        pace: HandoffConfig,
        ratio: Option<u16>,
        transceiver: &[usize],
    ) -> Option<Self> {
        let t = transceiver.iter().max()? + 1;
        if (0..t).any(|x| !transceiver.contains(&x)) {
            return None;
        }
        let mut m = Self::new(cfg, fx, pace, ratio)?;
        m.map = transceiver.to_vec();
        m.window = vec![Vec::with_capacity(FFT_SIZE); transceiver.len()];
        Some(m)
    }

    /// Whether a frame is being decoded (a first beat seen, no end given yet).
    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Whether the frame being decoded measures its timing (its tracker constants are usable,
    /// `docs/gates/rx_track.md`); `None` with no frame after SIGNAL.
    pub fn measures(&self) -> Option<bool> {
        match &self.phase {
            Phase::Data(f) => Some(
                match &f.ch {
                    Chan::One(c) => tracker_constants(c, &self.fx),
                    Chan::Link(l) => link_tracker_constants(l, &self.fx),
                }
                .usable(&self.fx),
            ),
            _ => None,
        }
    }

    /// The tracker's shift of the windows, in samples (what the gates count the moves by).
    pub fn shift(&self) -> i64 {
        self.tracking.shift
    }

    /// The next beat of the hand-off's stream; returns what it decided, in order. Over N > 1
    /// chains a beat of one sample is not a beat of the link: it is dropped.
    pub fn push(&mut self, beat: HandoffBeat) -> Vec<RxDataEvent> {
        match beat {
            HandoffBeat::End(mark) => self.mark(mark),
            HandoffBeat::Sample { z, first } => self.samples(&[z], first),
        }
    }

    /// The next beat of a link's stream (N samples, the chains' order); returns what it
    /// decided, in order. A beat of another number of samples is dropped.
    pub fn push_link(&mut self, beat: &LinkBeat) -> Vec<RxDataEvent> {
        match beat {
            LinkBeat::End(mark) => self.mark(*mark),
            LinkBeat::Sample { zs, first } => self.samples(zs, *first),
        }
    }

    /// A mark: the frame in flight ends (truncated or aborted).
    fn mark(&mut self, mark: HandoffEnd) -> Vec<RxDataEvent> {
        let mut out = Vec::new();
        if self.busy() {
            out.push(RxDataEvent::End(match mark {
                HandoffEnd::Packet | HandoffEnd::Stopped => RxDataEnd::Truncated,
                _ => RxDataEnd::Aborted(mark),
            }));
        }
        self.phase = Phase::Idle;
        out
    }

    /// A beat of one sample a chain.
    fn samples(&mut self, zs: &[IQ], first: Option<HandoffStart>) -> Vec<RxDataEvent> {
        let mut out = Vec::new();
        if zs.len() != self.map.len() {
            return out;
        }
        if let Some(f) = first {
            if self.busy() {
                out.push(RxDataEvent::End(RxDataEnd::Aborted(
                    HandoffEnd::Acquisition,
                )));
            }
            self.packet = f.packet;
            self.n = 0;
            self.tracking = match self.ratio {
                Some(r) => FixedTracking::from_cfo_word(f.cfo_phase, r, &self.fx),
                None => FixedTracking::unknown(&self.fx),
            };
            self.window.iter_mut().for_each(Vec::clear);
            self.phase = Phase::Training {
                ltf: vec![Vec::with_capacity(LTF_LEN); zs.len()],
            };
        }
        if self.busy() {
            self.sample(zs, &mut out);
            self.n += 1;
        }
        out
    }

    /// The window of symbol `i` (0 = SIGNAL) starts here, as the tracker has moved it.
    fn window_start(&self, i: usize) -> Option<usize> {
        i64::try_from(symbol_start(0, i))
            .ok()
            .and_then(|s| s.checked_add(self.tracking.shift))
            .and_then(|s| usize::try_from(s).ok())
    }

    fn sample(&mut self, zs: &[IQ], out: &mut Vec<RxDataEvent>) {
        let n = self.n;
        // The symbol whose window is being filled: SIGNAL while training, else the next.
        let i = match &mut self.phase {
            Phase::Idle => return,
            Phase::Training { ltf } => {
                for (l, &z) in ltf.iter_mut().zip(zs) {
                    if l.len() < LTF_LEN {
                        l.push(z);
                    }
                }
                0
            }
            Phase::Data(f) => {
                if f.next > f.symbols {
                    // Past the frame's last window: the stream's tail, dropped.
                    return;
                }
                f.next
            }
        };
        let Some(start) = self.window_start(i) else {
            return;
        };
        if n < start || n >= start + FFT_SIZE {
            return;
        }
        for (w, &z) in self.window.iter_mut().zip(zs) {
            w.push(z);
        }
        if self.window[0].len() < FFT_SIZE {
            return;
        }
        let window = std::mem::replace(
            &mut self.window,
            vec![Vec::with_capacity(FFT_SIZE); zs.len()],
        );
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        self.phase = match phase {
            Phase::Training { ltf } => self.signal(&ltf, &window, out),
            Phase::Data(mut f) => {
                if self.symbol(&mut f, &window, out) {
                    Phase::Data(f)
                } else {
                    Phase::Idle
                }
            }
            Phase::Idle => Phase::Idle,
        };
    }

    /// The channel and SIGNAL: the verdict, and the start or the end.
    fn signal(&mut self, ltf: &[Vec<IQ>], window: &[Vec<IQ>], out: &mut Vec<RxDataEvent>) -> Phase {
        let packet = self.packet;
        let failed = |e: RxOfdmError, out: &mut Vec<RxDataEvent>| {
            out.push(RxDataEvent::Verdict {
                packet,
                verdict: None,
                check: None,
            });
            out.push(RxDataEvent::End(RxDataEnd::Signal(e)));
            Phase::Idle
        };
        let short = RxOfdmError::Truncated {
            needed: LTF_LEN,
            have: ltf.iter().map(Vec::len).min().unwrap_or(0),
        };
        let Some(ch) = self.channel(ltf) else {
            return failed(short, out);
        };
        let Some(soft) = self.soft(window, &ch, 0, Modulation::Bpsk) else {
            return failed(short, out);
        };
        let (signal, check) = match signal_checked(&soft) {
            Ok(s) => s,
            Err(e) => return failed(e, out),
        };
        out.push(RxDataEvent::Verdict {
            packet,
            verdict: Some(SignalVerdict::of(signal, check, &self.pace)),
            check: Some(check),
        });
        let symbols = data_symbols(signal.rate, signal.length);
        out.push(RxDataEvent::Start {
            signal,
            frame_end: symbol_start(0, symbols).saturating_add(FFT_SIZE),
        });
        // §17.3.5.3: the encoder is back in state 0 after SERVICE, the PSDU and the tail.
        let anchor = 16 + 8 * signal.length + 6;
        let depth = match self.fx.traceback {
            0 => usize::MAX,
            d => d,
        };
        let code: CodeRate = signal.rate.code_rate();
        Phase::Data(Box::new(Frame {
            ch,
            signal,
            symbols,
            next: 1,
            viterbi: WindowedViterbi::new(code, depth, anchor),
            octets: RxOctets::new(signal.length),
        }))
    }

    /// The channel from the long training field: one chain's, or the link's.
    fn channel(&self, ltf: &[Vec<IQ>]) -> Option<Chan> {
        match ltf {
            [one] => channel_with(one, &self.fx, &self.t).map(|c| Chan::One(Box::new(c))),
            _ => {
                let l: Vec<&[IQ]> = ltf.iter().map(Vec::as_slice).collect();
                estimate_link_fixed(&l, &self.map, &self.fx).map(|k| Chan::Link(Box::new(k)))
            }
        }
    }

    /// A symbol's soft values (its polarity index `i`), the tracker stepped.
    fn soft(
        &mut self,
        window: &[Vec<IQ>],
        ch: &Chan,
        i: usize,
        modulation: Modulation,
    ) -> Option<Vec<i32>> {
        match (ch, window) {
            (Chan::One(c), [w]) => symbol_with(
                w,
                c,
                i,
                modulation,
                &self.cfg,
                &self.fx,
                &mut self.tracking,
                &self.t,
            )
            .map(|(s, _)| s),
            (Chan::Link(l), _) => {
                let w: Vec<&[IQ]> = window.iter().map(Vec::as_slice).collect();
                symbol_soft_link(
                    &w,
                    l,
                    i,
                    modulation,
                    &self.cfg,
                    &self.fx,
                    &mut self.tracking,
                )
                .map(|(s, _)| s)
            }
            _ => None,
        }
    }

    /// One data symbol; whether the frame goes on.
    fn symbol(&mut self, f: &mut Frame, window: &[Vec<IQ>], out: &mut Vec<RxDataEvent>) -> bool {
        let modulation = f.signal.rate.modulation();
        let soft = self.soft(window, &f.ch, f.next, modulation);
        f.next += 1;
        // A whole symbol is whole puncture periods: the decoder takes it.
        let bits = soft.and_then(|s| f.viterbi.push(&s).ok());
        let Some(bits) = bits else {
            out.push(RxDataEvent::End(RxDataEnd::Truncated));
            return false;
        };
        for b in bits {
            if !f.octets.bit(b, out) {
                return false;
            }
        }
        true
    }
}
