//! The decoder owns the file/network reader. WASAPI only consumes ready f32
//! blocks, never waits for a read or seek and never advances the media clock
//! for filler silence. Each sink (including a fading one) has its own pool.
use crossbeam_channel::{bounded, select_biased, Receiver, Sender, TryRecvError};
use rodio::Source;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

#[cfg(test)]
#[path = "pcm_tests.rs"]
mod tests;

const BLOCKS: usize = 64;
const MAX_SAMPLES: usize = 256 * 1024;
type Decoder = Box<dyn Source<Item = f32> + Send>;

// Publishing the seek generation and position together prevents an old
// callback from overwriting the position after a seek, even while paused.
fn stamp(epoch: u32, pos: Duration) -> u64 {
    (u64::from(epoch) << 32) | pos.as_millis().min(u32::MAX as u128) as u64
}

struct Seek {
    to: Duration,
    reply: Sender<Result<(), String>>,
}

pub(crate) struct Control {
    clock: Arc<AtomicU64>,
    commands: Sender<Seek>,
    // Count missing blocks, not silent samples in the music. The UI uses
    // this to distinguish a starved decoder from a stopped device callback.
    pub(crate) underruns: Arc<AtomicU64>,
}

impl Control {
    pub fn position(&self) -> f32 {
        (self.clock.load(Ordering::Acquire) as u32) as f32 / 1000.
    }

    // Only the caller waits for the result, never the device callback. As
    // before, cold stream seeks are handled by reconnect's separate worker.
    pub fn seek(&self, to: Duration) -> Result<(), String> {
        let (reply, rx) = bounded(1);
        self.commands
            .send(Seek { to, reply })
            .map_err(|_| "Decoder stopped")?;
        rx.recv().map_err(|_| "Decoder stopped")?
    }
}

struct Block {
    samples: Vec<f32>,
    end: u64,
}

pub(crate) struct Buffered {
    ready: Receiver<Block>,
    recycle: Sender<Vec<f32>>,
    current: Option<Block>,
    at: usize,
    silence: usize,
    clock: Arc<AtomicU64>,
    epoch: u32,
    rate: u32,
    channels: u16,
    duration: Option<Duration>,
    underruns: Arc<AtomicU64>,
}

#[cfg(test)]
pub(crate) fn start(source: Decoder) -> Result<(Control, Buffered), String> {
    start_with_level(source, Default::default())
}

pub(crate) fn start_with_level(
    source: Decoder,
    normalize: Arc<AtomicBool>,
) -> Result<(Control, Buffered), String> {
    let rate = source.sample_rate();
    let channels = source.channels();
    let duration = source.total_duration();
    if rate == 0 || channels == 0 {
        return Err("Invalid audio format".into());
    }
    let width = usize::from(channels);
    // 640 ms at common rates. Cap the pool for high-rate/multichannel files.
    let frames = (rate as usize / 100)
        .min(MAX_SAMPLES / BLOCKS / width)
        .max(1);
    let samples = frames * width;
    let clock = Arc::new(AtomicU64::new(0));
    let (commands, seeks) = bounded::<Seek>(1);
    let (recycle, free) = bounded(BLOCKS);
    let (out, ready) = bounded::<Block>(BLOCKS);
    // A seek can arrive with the sink paused and every block full. Reclaim
    // queued samples on the worker, leaving the device its current block.
    let queued = ready.clone();
    let reclaim = recycle.clone();
    for _ in 0..BLOCKS {
        recycle.try_send(Vec::with_capacity(samples)).unwrap();
    }
    let control = Control {
        commands,
        clock: clock.clone(),
        underruns: Default::default(),
    };
    let buffered = Buffered {
        ready,
        recycle,
        current: None,
        at: 0,
        silence: 0,
        clock: clock.clone(),
        epoch: 0,
        rate,
        channels,
        duration,
        underruns: control.underruns.clone(),
    };
    std::thread::Builder::new().name("agadev-pcm".into()).spawn(move || {
        // A local decoder may change format at a frame boundary. Keep those
        // conversions on this worker. The MP4 decoder already has fixed format.
        let mut source: Decoder = if source.current_frame_len().is_some() {
            Box::new(rodio::source::UniformSourceIterator::<_, f32>::new(source, channels, rate))
        } else {
            source
        };
        let mut epoch = 0u32;
        let mut origin = Duration::ZERO;
        let mut decoded = 0u64;
        let mut ended = false;
        let mut tail = false;
        let mut level = crate::normalization::Level::new(channels, rate);
        let never = crossbeam_channel::never();
        loop {
            // A full pool or end marker must not prevent seeking while paused.
            let available = if ended { &never } else { &free };
            select_biased! {
                recv(seeks) -> request => {
                    let Ok(request) = request else { break };
                    let result = source.try_seek(request.to).map_err(|e| format!("Seeking unavailable: {e}"));
                    if result.is_ok() {
                        epoch = epoch.wrapping_add(1);
                        origin = request.to;
                        decoded = 0;
                        ended = false;
                        tail = false;
                        clock.store(stamp(epoch, origin), Ordering::Release);
                        while let Ok(old) = queued.try_recv() {
                            let _ = reclaim.try_send(old.samples);
                        }
                    }
                    let _ = request.reply.send(result);
                }
                recv(available) -> block => {
                    let Ok(mut data) = block else { break };
                    data.clear();
                    if !tail {
                        data.extend(source.by_ref().take(samples));
                        level.process(&mut data, normalize.load(Ordering::Relaxed));
                        tail = data.len() < samples;
                    }
                    decoded += data.len() as u64;
                    let pos = origin + Duration::from_secs_f64(decoded as f64 / f64::from(rate) / f64::from(channels));
                    // A short final block still contains audio. Only an empty
                    // block ends playback, after every preceding sample.
                    ended = data.is_empty();
                    if out.send(Block { samples: data, end: stamp(epoch, pos) }).is_err() {
                        break;
                    }
                }
            }
        }
    }).map_err(|e| format!("Cannot start audio decoder: {e}"))?;
    Ok((control, buffered))
}

impl Buffered {
    pub(crate) fn primed(&self) -> bool {
        self.ready.len() >= 2
    }

    pub(crate) fn epoch(&self) -> u32 {
        self.epoch
    }

    fn recycle_block(&mut self) {
        if let Some(block) = self.current.take() {
            let _ = self.recycle.try_send(block.samples);
        }
        self.at = 0;
    }

    fn refill(&mut self) -> Option<f32> {
        self.recycle_block();
        loop {
            let block = match self.ready.try_recv() {
                Ok(block) => block,
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {
                    self.underruns.fetch_add(1, Ordering::Relaxed);
                    // Retry after 1 ms of whole frames, without busy polling
                    // once per sample or misaligning left/right channels.
                    self.silence =
                        (self.rate as usize / 1000).max(1) * usize::from(self.channels) - 1;
                    return Some(0.);
                }
            };
            self.epoch = (self.clock.load(Ordering::Acquire) >> 32) as u32;
            if (block.end >> 32) as u32 != self.epoch {
                let _ = self.recycle.try_send(block.samples);
                continue;
            }
            let first = *block.samples.first()?;
            self.current = Some(block);
            self.at = 1;
            return Some(first);
        }
    }
}

impl Iterator for Buffered {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.silence != 0 {
            self.silence -= 1;
            return Some(0.);
        }
        if let Some(block) = &self.current {
            let clock = self.clock.load(Ordering::Relaxed);
            let same = clock >> 32 == block.end >> 32;
            if self.at < block.samples.len() && (same || self.at % usize::from(self.channels) != 0)
            {
                let sample = block.samples[self.at];
                self.at += 1;
                return Some(sample);
            }
            if same {
                let _ = self.clock.compare_exchange(
                    clock,
                    block.end,
                    Ordering::Release,
                    Ordering::Relaxed,
                );
            }
        }
        self.refill()
    }
}

impl Source for Buffered {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
}
