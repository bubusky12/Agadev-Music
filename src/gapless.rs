//! One prepared track per active sink. Only the audio thread decides when
//! the last sample has played. Library, lyrics and network work stay off it.
use super::*;
use crossbeam_channel::{bounded, Receiver, Sender};
use rodio::Source;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[cfg(test)]
#[path = "gapless_tests.rs"]
mod tests;

const LEAD: f32 = 3.;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Destination {
    Queue(usize),
    Again,
    Recommendation,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Target {
    id: usize,
    destination: Destination,
}

struct Stream {
    data: Arc<remote::Shared>,
    fault: Arc<AtomicBool>,
}

pub(super) struct Transition {
    target: Target,
    stream: Option<Stream>,
}

struct Part {
    source: eq::Equalizer,
    control: pcm::Control,
    duration: f32,
    transition: Transition,
    previous_fault: Option<Arc<AtomicBool>>,
}

pub(super) struct Chain {
    source: eq::Equalizer,
    next: Receiver<Box<Part>>,
    done: Sender<Box<Part>>,
}

impl Iterator for Chain {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(x) = self.source.next() {
            return Some(x);
        }
        let mut part = self.next.try_recv().ok()?;
        if part
            .previous_fault
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Acquire))
        {
            return None;
        }
        // Return the exhausted source to the UI for disposal. No disk,
        // decoder construction, blocking receive or fade at the boundary.
        std::mem::swap(&mut self.source, &mut part.source);
        let _ = self.done.try_send(part);
        self.source.next()
    }
}

impl Source for Chain {
    fn channels(&self) -> u16 {
        self.source.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub(super) struct Slot {
    format: (u16, u32),
    send: Sender<Box<Part>>,
    retract: Receiver<Box<Part>>,
    done: Receiver<Box<Part>>,
    target: Option<Target>,
    preparing: Option<(Receiver<Box<Part>>, Arc<AtomicBool>)>,
}

pub(super) fn pair(source: eq::Equalizer) -> (Slot, Chain) {
    let (send, next) = bounded(1);
    let (done, received) = bounded(1);
    let slot = Slot {
        format: (source.channels(), source.sample_rate()),
        send,
        retract: next.clone(),
        done: received,
        target: None,
        preparing: None,
    };
    (slot, Chain { source, next, done })
}

impl Slot {
    pub(super) fn cancel(&mut self) {
        if let Some((_, cancel)) = self.preparing.take() {
            cancel.store(true, Ordering::Release);
        }
        if self.target.take().is_some() {
            let _ = self.retract.try_recv();
        }
    }

    pub(super) fn finished(&mut self) -> Option<(Transition, pcm::Control, f32)> {
        let part = self.done.try_recv().ok()?;
        self.target = None;
        Some((part.transition, part.control, part.duration))
    }

    fn arm(&mut self) {
        let Some((ready, _)) = &self.preparing else {
            return;
        };
        match ready.try_recv() {
            Ok(part) => {
                self.preparing = None;
                let _ = self.send.try_send(part);
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                // Keep target set to prevent a retry loop on a bad file.
                // Standard EOF handling will still attempt normal playback.
                self.preparing = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.cancel()
    }
}

struct Input {
    path: PathBuf,
    buffer: Option<Arc<remote::Shared>>,
    fallback: f32,
    previous_fault: Option<Arc<AtomicBool>>,
    knobs: eq::Knobs,
    normalize: Arc<AtomicBool>,
}

impl Input {
    fn prepare(
        self,
        target: Target,
        format: (u16, u32),
        cancel: Arc<AtomicBool>,
    ) -> Option<Box<Part>> {
        let mut stream = None;
        let decoder: Box<dyn Source<Item = f32> + Send> = match self.buffer {
            Some(buffer) if !self.path.is_file() => {
                let data = buffer.replay_window();
                let source = remote::prepare_playback(&data, 0., Some(cancel.clone())).ok()?;
                stream = Some(Stream {
                    data,
                    fault: source.interrupted.clone(),
                });
                Box::new(source)
            }
            _ => audio::open(&self.path).ok()?,
        };
        // A different output format needs a new rodio resampler. Let the
        // ordinary transition handle it without converting twice.
        if (decoder.channels(), decoder.sample_rate()) != format || cancel.load(Ordering::Acquire) {
            return None;
        }
        let duration = decoder
            .total_duration()
            .map(|d| d.as_secs_f32())
            .unwrap_or(self.fallback);
        let (control, buffered) = pcm::start_with_level(decoder, self.normalize).ok()?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while !buffered.primed() {
            if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Some(Box::new(Part {
            source: eq::Equalizer::new(buffered, self.knobs),
            transition: Transition { target, stream },
            control,
            duration,
            previous_fault: self.previous_fault,
        }))
    }
}

impl App {
    fn gapless_target(&self) -> Option<Target> {
        let current = self.current?;
        if self.repeat == Repeat::One {
            return Some(Target {
                id: current,
                destination: Destination::Again,
            });
        }
        let index = self.upcoming_start();
        if let Some(&id) = self.queue.get(index) {
            return Some(Target {
                id,
                destination: Destination::Queue(index),
            });
        }
        if self.repeat == Repeat::All && !self.queue.is_empty() {
            return (!(self.shuffle && self.library.smart_shuffle)).then(|| Target {
                id: self.queue[0],
                destination: Destination::Queue(0),
            });
        }
        self.autoplay_pick().map(|id| Target {
            id,
            destination: Destination::Recommendation,
        })
    }

    fn eligible_target(&self) -> Option<Target> {
        if !self.library.gapless
            || self.library.crossfade > 0.
            || self.waiting.is_some()
            || self.b.is_some()
            || self.reconnecting()
            || self.video.playhead().is_some()
            || !self
                .audio
                .as_ref()
                .is_some_and(|a| a.playing() && !a.crossfading())
        {
            return None;
        }
        let left = self.duration() - self.position();
        if self.duration() <= 0.
            || left > LEAD
            || self.sleep.is_some_and(|t| {
                t.saturating_duration_since(Instant::now()).as_secs_f32() <= left.max(0.) + 0.1
            })
            || self.interrupted_stream()
        {
            return None;
        }
        self.gapless_target()
    }

    pub(super) fn manage_gapless(&mut self) {
        let candidate = self.eligible_target();
        let Some(slot) = self.audio.as_mut().and_then(Audio::slot) else {
            return;
        };
        if slot.target != candidate {
            slot.cancel();
        }
        let Some(target) = candidate else { return };
        if slot.target.is_some() {
            slot.arm();
            return;
        }
        if !self.ready(target.id) {
            return;
        }
        let video = self.library.queue_video(target.id);
        let buffer = video.and_then(|v| self.buffers.get(v)).cloned();
        let (path, fallback) = if let Some(t) = self.library.tracks.get(target.id) {
            (stream::real(&t.path), t.seconds)
        } else if let Some(path) = video.and_then(stream::path_for) {
            let seconds = self
                .library
                .queued_songs
                .get(&target.id)
                .map_or(0., |s| s.seconds);
            (stream::real(&path), seconds)
        } else {
            return;
        };
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        let input = Input {
            path,
            fallback,
            buffer,
            previous_fault: self.connection.as_ref().map(|c| c.fault.clone()),
            knobs: audio.eq.clone(),
            normalize: audio.normalize.clone(),
        };
        let Some(slot) = audio.slot() else { return };
        let format = slot.format;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = bounded(1);
        let repaint = self.repaint.clone();
        slot.target = Some(target);
        if std::thread::Builder::new()
            .name("agadev-gapless".into())
            .spawn(move || {
                if let Some(part) = input.prepare(target, format, flag) {
                    if tx.try_send(part).is_ok() {
                        if let Some(ctx) = repaint {
                            ctx.request_repaint();
                        }
                    }
                }
            })
            .is_ok()
        {
            slot.preparing = Some((rx, cancel));
        }
    }

    pub(super) fn finish_gapless(&mut self) {
        let Some(change) = self.audio.as_mut().and_then(Audio::take_transition) else {
            return;
        };
        // A menu action can race the last device callback. Never count or
        // continue playing an entry removed by the user.
        if self.gapless_target() != Some(change.target) {
            if let Some(audio) = &mut self.audio {
                audio.stop();
            }
            self.next(true);
            return;
        }
        let Some(id) = self.resolve_queued(change.target.id) else {
            return;
        };
        match change.target.destination {
            Destination::Again => {}
            Destination::Queue(index) => {
                if index == self.upcoming_start() {
                    self.manual_count = self.manual_count.saturating_sub(1);
                }
                self.cursor = index;
            }
            Destination::Recommendation => {
                self.cursor = self.queue.len();
                self.queue.push(id);
                self.manual_count = 0;
                if let Some(original) = &mut self.before_shuffle {
                    original.push(id);
                }
            }
        }
        self.video.reset();
        let path = &self.library.tracks[id].path;
        let file = stream::real(path);
        let video = stream::id_of(path);
        let connection = change.stream.zip(video.as_ref()).map(|(s, v)| {
            self.buffers.insert(v.clone(), s.data);
            reconnect::Connection::with_fault(id, v.clone(), s.fault)
        });
        self.track_started(id, connection, &file, video.as_deref());
        self.refresh_prefetch();
    }
}
