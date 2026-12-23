//! The fixed-point receiver over several threads, for a recording or a radio on a PC (stage R1
//! of `ROADMAP.md`). The decisions are the golden model's own, bit for bit: this module only
//! says which thread runs which part of it (`docs/gates/rx_ofdm.md`, 2026-12-23).
//!
//! The caller's thread runs the front (`RxHandoffFixed`) and each packet up to SIGNAL's verdict,
//! which the front waits for. From there on nothing of a packet reaches another one or the
//! front: the data path as it stands, with the rest of the packet's beats, goes to a worker,
//! and the packets come back in the order they were declared in.

use radio_phy::rx_data_fixed::{RxDataEvent, RxDataFixed};
use radio_phy::rx_front::RxConfig;
use radio_phy::rx_front_fixed::{
    FixedAcquisition, FixedRxConfig, HandoffBeat, HandoffConfig, RxHandoffFixed, SignalVerdict,
};
use radio_phy::rx_ofdm::RxOfdmConfig;
use radio_phy::rx_ofdm_fixed::FixedOfdmConfig;
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Samples from the beat that completes SIGNAL's window to the verdict reaching the front
/// (ADR 0008, decision 3 allows 75).
pub const VERDICT_LATENCY: usize = 50;

/// One declared packet and all the data path said of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RxPacket {
    /// The acquisition that declared it.
    pub acquired: FixedAcquisition,
    /// The data path's events, in order; none for a packet replaced before its first beat.
    /// Without an end among them the samples ran out first.
    pub events: Vec<RxDataEvent>,
}

/// The rest of a packet after SIGNAL.
struct Job {
    number: usize,
    packet: RxPacket,
    data: RxDataFixed,
    beats: Vec<HandoffBeat>,
}

impl Job {
    fn run(mut self) -> (usize, RxPacket) {
        for beat in self.beats {
            self.packet.events.extend(self.data.push(beat));
        }
        (self.number, self.packet)
    }
}

/// The receiver; see the module's documentation.
pub struct RxPipeline {
    front: RxHandoffFixed,
    /// A data path in the idle state, to begin every packet with.
    idle: RxDataFixed,
    /// The packet declared last, until its first beat.
    declared: Option<FixedAcquisition>,
    /// The packet being read; `split` once SIGNAL has decoded: its beats are only kept.
    reading: Option<Job>,
    split: bool,
    due: Option<(usize, u8, Option<SignalVerdict>)>,
    n: usize,
    beats: Vec<HandoffBeat>,
    numbered: usize,
    /// Packets done, by their number, and the number to give out next.
    done: BTreeMap<usize, RxPacket>,
    next: usize,
    jobs: Option<SyncSender<Job>>,
    results: Receiver<(usize, RxPacket)>,
    workers: Vec<JoinHandle<()>>,
}

impl RxPipeline {
    /// A receiver at `sample_rate_hz` with the default configurations and the fs/fc register
    /// `ratio` (`rx_ofdm_fixed::clock_ratio`), `workers` threads beside the caller's (0: all in
    /// the caller's). `None` when a thread cannot be started.
    pub fn new(sample_rate_hz: f64, ratio: Option<u16>, workers: usize) -> Option<Self> {
        let pace = HandoffConfig::default();
        let idle = RxDataFixed::new(
            RxOfdmConfig::default(),
            FixedOfdmConfig::default(),
            pace,
            ratio,
        )?;
        // A few packets may wait: beyond that the caller does, rather than fill the memory.
        let (jobs, queue) = sync_channel::<Job>(4 * workers.max(1));
        let queue = Arc::new(Mutex::new(queue));
        let (give, results) = channel();
        let workers = (0..workers)
            .map(|_| {
                let (queue, give) = (Arc::clone(&queue), give.clone());
                std::thread::Builder::new().spawn(move || loop {
                    let job = match queue.lock() {
                        Ok(q) => q.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = job else { return };
                    if give.send(job.run()).is_err() {
                        return;
                    }
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        Some(Self {
            front: RxHandoffFixed::new(
                RxConfig::new(sample_rate_hz),
                FixedRxConfig::default(),
                pace,
            ),
            idle,
            declared: None,
            reading: None,
            split: false,
            due: None,
            n: 0,
            beats: Vec::new(),
            numbered: 0,
            done: BTreeMap::new(),
            next: 0,
            jobs: (!workers.is_empty()).then_some(jobs),
            results,
            workers,
        })
    }

    /// Takes the next samples of the ADC; returns the acquisitions declared at them, whose
    /// packets [`RxPipeline::poll`] gives in the same order when they are done.
    pub fn push(&mut self, samples: &[(i16, i16)]) -> Vec<FixedAcquisition> {
        let mut declared = Vec::new();
        let mut beats = std::mem::take(&mut self.beats);
        for &s in samples {
            let (acquired, _) = self.front.push_into(s, usize::MAX, &mut beats);
            if let Some(a) = acquired {
                declared.push(a);
                // One declared before it that has had no beat never will. (Two declarations
                // are further apart than the hand-off's start delay today.)
                if let Some(old) = self.declared.replace(a) {
                    let job = self.job(old);
                    self.finish_packet(job);
                }
            }
            for beat in beats.drain(..) {
                self.beat(beat);
            }
            if let Some((_, tag, verdict)) = self.due.filter(|d| d.0 == self.n) {
                self.due = None;
                self.front.signal(tag, verdict);
            }
            self.n += 1;
        }
        self.beats = beats;
        declared
    }

    /// The hold on the gain control after the last sample (ADR 0008, decision 2): while it is
    /// up, whoever sets the radio's gain leaves it alone.
    pub fn hold(&self) -> bool {
        self.front.hold()
    }

    fn job(&mut self, acquired: FixedAcquisition) -> Job {
        let number = self.numbered;
        self.numbered += 1;
        Job {
            number,
            packet: RxPacket {
                acquired,
                events: Vec::new(),
            },
            data: self.idle.clone(),
            beats: Vec::new(),
        }
    }

    fn beat(&mut self, beat: HandoffBeat) {
        if matches!(beat, HandoffBeat::Sample { first: Some(_), .. }) {
            // The hand-off ends every packet with a mark. Had it not, the packet's data path
            // would end on this beat, as one that goes on does.
            if let Some(mut old) = self.reading.take() {
                old.beats.push(beat);
                self.finish_packet(old);
            }
            self.reading = self.declared.take().map(|a| self.job(a));
            self.split = false;
        }
        let Some(job) = self.reading.as_mut() else {
            return;
        };
        let last = matches!(beat, HandoffBeat::End(_));
        if self.split {
            job.beats.push(beat);
        } else {
            for e in job.data.push(beat) {
                match e {
                    RxDataEvent::Verdict {
                        packet, verdict, ..
                    } => self.due = Some((self.n + VERDICT_LATENCY, packet, verdict)),
                    RxDataEvent::Start { .. } => self.split = true,
                    _ => {}
                }
                job.packet.events.push(e);
            }
        }
        if last {
            if let Some(job) = self.reading.take() {
                self.finish_packet(job);
            }
        }
    }

    /// The rest of a packet to a worker, or done here when there is none.
    fn finish_packet(&mut self, job: Job) {
        let job = match &self.jobs {
            Some(to) if !job.beats.is_empty() => match to.send(job) {
                Ok(()) => return,
                Err(back) => back.0,
            },
            _ => job,
        };
        let (number, packet) = job.run();
        self.done.insert(number, packet);
    }

    /// The next packet, in the order of their declarations, if it is done.
    pub fn poll(&mut self) -> Option<RxPacket> {
        self.done.extend(self.results.try_iter());
        let p = self.done.remove(&self.next)?;
        self.next += 1;
        Some(p)
    }

    /// The samples are over: every packet not given out yet, the one being read as far as it
    /// came. `None` when a worker was lost.
    pub fn finish(mut self) -> Option<Vec<RxPacket>> {
        if let Some(job) = self.reading.take() {
            self.finish_packet(job);
        }
        if let Some(a) = self.declared.take() {
            let job = self.job(a);
            self.finish_packet(job);
        }
        self.jobs = None;
        for w in self.workers.drain(..) {
            w.join().ok()?;
        }
        let mut out = Vec::new();
        while let Some(p) = self.poll() {
            out.push(p);
        }
        (self.next == self.numbered).then_some(out)
    }
}
