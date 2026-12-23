//! Samples as they come from a radio's program: read on a thread of their own, so a pause of the
//! receiver does not stop the reading, and with a count of how far the receiver fell behind.

use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TrySendError};
use std::sync::Arc;

/// Samples in a block; the last one may be shorter.
pub const BLOCK: usize = 4096;
/// Bytes of a `ci16_le` sample.
const SAMPLE: usize = 4;

/// Blocks of `ci16_le` samples from a byte stream, with a queue of bounded length between the
/// thread that reads and whoever takes them. Nothing is dropped here: when the queue is full the
/// stream is not read, and [`Intake::held`] counts it. A radio cannot wait, so its program loses
/// samples then, unless it has room of its own.
pub struct Intake<T> {
    blocks: Receiver<Result<T, String>>,
    queued: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
    held: Arc<AtomicUsize>,
    odd_bytes: Arc<AtomicUsize>,
}

impl<T: Send + 'static> Intake<T> {
    /// Reads `stream` with room for `depth` blocks, each put through `convert` on the reading
    /// thread. `None` if the thread does not start.
    pub fn new(
        mut stream: impl Read + Send + 'static,
        depth: usize,
        convert: impl Fn(&[(i16, i16)]) -> T + Send + 'static,
    ) -> Option<Self> {
        let (tx, blocks) = sync_channel(depth.max(1));
        let count = || Arc::new(AtomicUsize::new(0));
        let (queued, most, held, odd_bytes) = (count(), count(), count(), count());
        let (q, m, h, odd) = (
            queued.clone(),
            most.clone(),
            held.clone(),
            odd_bytes.clone(),
        );
        std::thread::Builder::new()
            .name("intake".into())
            .spawn(move || loop {
                let block = read_block(&mut stream);
                let last = !matches!(&block, Ok(b) if b.len() == BLOCK * SAMPLE);
                let block = block.map(|bytes| {
                    let (whole, rest) = bytes.as_chunks::<SAMPLE>();
                    odd.store(rest.len(), Ordering::SeqCst);
                    let samples: Vec<_> = whole
                        .iter()
                        .map(|&[a, b, c, d]| {
                            (i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d]))
                        })
                        .collect();
                    convert(&samples)
                });
                let now = q.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(now, Ordering::SeqCst);
                let gone = match tx.try_send(block) {
                    Ok(()) => false,
                    Err(TrySendError::Full(block)) => {
                        h.fetch_add(1, Ordering::SeqCst);
                        tx.send(block).is_err()
                    }
                    Err(TrySendError::Disconnected(_)) => true,
                };
                if last || gone {
                    return;
                }
            })
            .ok()?;
        Some(Self {
            blocks,
            queued,
            most,
            held,
            odd_bytes,
        })
    }

    /// The next block, waiting for it; `None` at the end of the stream.
    pub fn next_block(&mut self) -> Option<Result<T, String>> {
        let block = self.blocks.recv().ok()?;
        self.queued.fetch_sub(1, Ordering::SeqCst);
        Some(block)
    }

    /// The most samples that waited at once (whole blocks, the one being handed over included).
    pub fn most_waiting(&self) -> usize {
        self.most.load(Ordering::SeqCst) * BLOCK
    }

    /// How many blocks found the queue full, so that the stream had to wait.
    pub fn held(&self) -> usize {
        self.held.load(Ordering::SeqCst)
    }

    /// Bytes after the last whole sample, once the stream has ended: it was cut inside one.
    pub fn odd_bytes(&self) -> usize {
        self.odd_bytes.load(Ordering::SeqCst)
    }
}

/// A full block, or what is left at the end of the stream.
fn read_block(stream: &mut impl Read) -> Result<Vec<u8>, String> {
    let mut block = vec![0u8; BLOCK * SAMPLE];
    let mut got = 0;
    while got < block.len() {
        match stream.read(&mut block[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("read samples: {e}")),
        }
    }
    block.truncate(got);
    Ok(block)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::{Duration, Instant};

    fn bytes(samples: usize) -> (Vec<u8>, Vec<(i16, i16)>) {
        let s: Vec<(i16, i16)> = (0..samples)
            .map(|k| ((k * 7919) as u16 as i16, (k * 104_729 + 5) as u16 as i16))
            .collect();
        let b = s
            .iter()
            .flat_map(|(i, q)| [i.to_le_bytes(), q.to_le_bytes()].concat())
            .collect();
        (b, s)
    }

    fn drain(rx: &mut Intake<Vec<(i16, i16)>>) -> Vec<(i16, i16)> {
        std::iter::from_fn(|| rx.next_block())
            .flat_map(|b| b.unwrap())
            .collect()
    }

    /// Gives odd-sized pieces, and one block's worth only when told to.
    struct Paced(Vec<u8>, usize, Receiver<()>);
    impl Read for Paced {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_multiple_of(BLOCK * SAMPLE) {
                let _ = self.2.recv();
            }
            let left = BLOCK * SAMPLE - self.1 % (BLOCK * SAMPLE);
            let n = 1013.min(left).min(buf.len()).min(self.0.len() - self.1);
            buf[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
            self.1 += n;
            Ok(n)
        }
    }

    #[test]
    fn a_receiver_that_keeps_up_holds_nothing() {
        let (b, s) = bytes(5 * BLOCK + 100);
        let (go, wait) = channel();
        let mut rx = Intake::new(Paced(b, 0, wait), 2, <[_]>::to_vec).unwrap();
        let mut got = Vec::new();
        for _ in 0..6 {
            go.send(()).unwrap();
            got.extend(rx.next_block().unwrap().unwrap());
        }
        assert!(rx.next_block().is_none());
        assert_eq!(got, s);
        assert_eq!((rx.held(), rx.most_waiting()), (0, BLOCK));
    }

    #[test]
    fn a_receiver_that_falls_behind_is_counted_and_loses_nothing() {
        let (b, s) = bytes(6 * BLOCK);
        let mut rx = Intake::new(std::io::Cursor::new(b), 3, <[_]>::to_vec).unwrap();
        let start = Instant::now();
        while rx.held() == 0 && start.elapsed() < Duration::from_secs(20) {
            std::thread::yield_now();
        }
        // Three blocks wait and the fourth has no room.
        assert_eq!((rx.held(), rx.most_waiting()), (1, 4 * BLOCK));
        assert_eq!(drain(&mut rx), s);
        assert_eq!(rx.odd_bytes(), 0);
    }

    #[test]
    fn a_cut_sample_and_a_failed_read_are_told() {
        let (mut b, s) = bytes(BLOCK + 9);
        b.extend([1, 2, 3]);
        let mut rx = Intake::new(std::io::Cursor::new(b), 9, <[_]>::to_vec).unwrap();
        assert_eq!(drain(&mut rx), s);
        assert_eq!(rx.odd_bytes(), 3);

        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("gone"))
            }
        }
        let mut rx = Intake::new(Broken, 2, <[_]>::to_vec).unwrap();
        assert_eq!(rx.next_block(), Some(Err("read samples: gone".into())));
        assert_eq!(rx.next_block(), None);
    }
}
