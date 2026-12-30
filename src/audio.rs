use crate::devices::Output;
use rodio::{queue::SourcesQueueOutput, Decoder, Sink, Source};
use std::{
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use symphonia as _;

#[cfg(windows)]
mod scheduling {
    use audio_thread_priority::{
        demote_current_thread_from_real_time, promote_current_thread_to_real_time, RtPriorityHandle,
    };

    // MMCSS "Audio" applies only to the device thread. Keep one registration
    // through song changes and simultaneous sinks, never move it with Feed.
    struct Registration(Option<RtPriorityHandle>);
    impl Drop for Registration {
        fn drop(&mut self) {
            if let Some(handle) = self.0.take() {
                let _ = demote_current_thread_from_real_time(handle);
            }
        }
    }
    thread_local! {
        static TASK: std::cell::OnceCell<Registration> = const { std::cell::OnceCell::new() };
    }

    pub(super) fn on_output_thread(rate: u32) -> bool {
        // rodio may prime its resampler on the caller before WASAPI takes over.
        if std::thread::current().name() != Some("cpal_wasapi_out") {
            return false;
        }
        TASK.with(|slot| {
            slot.get_or_init(|| {
                let task = promote_current_thread_to_real_time(0, rate).ok();
                #[cfg(test)]
                if task.is_some() {
                    REGISTERED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                Registration(task)
            });
        });
        // A machine without the MMCSS service can still play normally.
        true
    }

    #[cfg(test)]
    pub(crate) static REGISTERED: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);
}

// Only files on disk enter this backend: the user's own, or the streaming cache.
pub(crate) fn open(path: &Path) -> Result<Box<dyn Source<Item = f32> + Send>, String> {
    let fail = |e: std::io::Error| format!("Cannot open audio: {e}");
    let mut file = File::open(path).map_err(fail)?;
    // MP4 containers are recognised by content, not by file extension.
    let mut head = [0; 8];
    let mp4 = file.read_exact(&mut head).is_ok() && &head[4..] == b"ftyp";
    file.rewind().map_err(fail)?;
    Ok(if mp4 {
        Box::new(crate::mp4::Mp4::open(file)?)
    } else {
        Box::new(
            Decoder::new(BufReader::new(file))
                .map_err(|e| format!("Cannot decode audio: {e}"))?
                .convert_samples::<f32>(),
        )
    })
}
// Sink::try_new hands the decoder queue permanently to one output stream.
// Keep the controls and return that same queue when WASAPI drops its mixer.
// No lock or extra copy is needed in the sample loop.
type Queue = SourcesQueueOutput<f32>;
type Parked = Arc<Mutex<Option<Queue>>>;
struct Feed {
    queue: Option<Queue>,
    parked: Parked,
    #[cfg(windows)]
    initialized: bool,
}
impl Drop for Feed {
    fn drop(&mut self) {
        *self.parked.lock().unwrap() = self.queue.take();
    }
}
impl Iterator for Feed {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        #[cfg(windows)]
        if !self.initialized {
            self.initialized = scheduling::on_output_thread(self.sample_rate());
        }
        self.queue.as_mut().unwrap().next()
    }
}
impl Source for Feed {
    fn current_frame_len(&self) -> Option<usize> {
        self.queue.as_ref().unwrap().current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.queue.as_ref().unwrap().channels()
    }
    fn sample_rate(&self) -> u32 {
        self.queue.as_ref().unwrap().sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
struct RoutedSink {
    sink: Sink,
    parked: Parked,
    pcm: crate::pcm::Control,
    slot: crate::gapless::Slot,
    progress: Option<Progress>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stall {
    Decoder,
    Output,
}

struct Progress {
    at: f32,
    since: Instant,
    underruns: u64,
    next_output_check: Instant,
}

impl Progress {
    fn observe(slot: &mut Option<Self>, now: Instant, at: f32, underruns: u64) -> Option<Stall> {
        const STALL: Duration = Duration::from_secs(4);
        if slot.as_ref().is_none_or(|p| p.at != at) {
            *slot = Some(Self {
                at,
                since: now,
                underruns,
                next_output_check: now,
            });
            return None;
        }
        let p = slot.as_mut()?;
        if now.saturating_duration_since(p.since) < STALL {
            return None;
        }
        p.since = now;
        if p.underruns != underruns {
            p.underruns = underruns;
            return Some(Stall::Decoder);
        }
        if now < p.next_output_check {
            return None;
        }
        // Avoid a device-open loop if the driver remains unresponsive.
        p.next_output_check = now + Duration::from_secs(20);
        Some(Stall::Output)
    }
}
impl std::ops::Deref for RoutedSink {
    type Target = Sink;
    fn deref(&self) -> &Sink {
        &self.sink
    }
}
impl RoutedSink {
    fn new(
        output: &Output,
        pcm: crate::pcm::Control,
        slot: crate::gapless::Slot,
    ) -> Result<Self, String> {
        let (sink, queue) = Sink::new_idle();
        let routed = Self {
            sink,
            pcm,
            slot,
            progress: None,
            parked: Arc::new(Mutex::new(Some(queue))),
        };
        routed.attach(output)?;
        Ok(routed)
    }
    fn attach(&self, output: &Output) -> Result<(), String> {
        let queue = self
            .parked
            .lock()
            .unwrap()
            .take()
            .ok_or("Output lama masih aktif.")?;
        output
            .handle
            .play_raw(Feed {
                queue: Some(queue),
                parked: self.parked.clone(),
                #[cfg(windows)]
                initialized: false,
            })
            .map_err(|e| format!("Tidak bisa meneruskan audio. {e}"))
    }
    fn disconnected(&self) -> bool {
        Arc::strong_count(&self.parked) == 1
    }
}
pub struct Audio {
    pub output: Output,
    sink: Option<RoutedSink>,
    pub eq: crate::eq::Knobs,
    pub(super) normalize: Arc<std::sync::atomic::AtomicBool>,
    pub fade: f32,
    outgoing: Option<(RoutedSink, f32)>,
    level: f32,
    pub duration: f32,
    // A decoder prepared off-thread already starts partway through the song.
    offset: f32,
}
impl Audio {
    pub fn init(output: Output) -> Self {
        Self {
            output,
            sink: None,
            duration: 0.0,
            offset: 0.,
            eq: Default::default(),
            normalize: Default::default(),
            outgoing: None,
            fade: 0.,
            level: 1.,
        }
    }
    pub fn disconnected(&self) -> bool {
        self.sink.as_ref().is_some_and(RoutedSink::disconnected)
    }
    pub(super) fn set_normalization(&self, enabled: bool) {
        self.normalize
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
    }
    pub(super) fn slot(&mut self) -> Option<&mut crate::gapless::Slot> {
        self.sink.as_mut().map(|s| &mut s.slot)
    }
    pub(super) fn take_transition(&mut self) -> Option<crate::gapless::Transition> {
        let s = self.sink.as_mut()?;
        let (transition, pcm, duration) = s.slot.finished()?;
        s.pcm = pcm;
        s.progress = None;
        self.duration = duration;
        self.offset = 0.;
        Some(transition)
    }
    pub fn switch_output(&mut self, output: Output) -> Result<(), String> {
        // Opening the new device has already succeeded. Dropping the old
        // stream joins its WASAPI thread before we reattach either queue.
        self.output = output;
        if let Some(sink) = &self.sink {
            sink.attach(&self.output)?;
        }
        if let Some((old, _)) = &self.outgoing {
            old.attach(&self.output)?;
        }
        Ok(())
    }
    pub fn load(&mut self, file: &Path, fallback_duration: f32, volume: f32) -> Result<(), String> {
        self.load_source(open(file)?, fallback_duration, volume)
    }
    pub fn load_source(
        &mut self,
        source: Box<dyn Source<Item = f32> + Send>,
        fallback_duration: f32,
        volume: f32,
    ) -> Result<(), String> {
        let duration = source
            .total_duration()
            .map(|d| d.as_secs_f32())
            .unwrap_or(fallback_duration);
        let (control, source) = crate::pcm::start_with_level(source, self.normalize.clone())?;
        let (slot, chain) =
            crate::gapless::pair(crate::eq::Equalizer::new(source, self.eq.clone()));
        let sink = RoutedSink::new(&self.output, control, slot)?;
        sink.pause();
        sink.append(chain);
        sink.set_volume(volume);
        self.level = volume;
        self.outgoing = None;
        if let Some(mut old) = self.sink.take() {
            old.slot.cancel();
            if self.fade > 0.0 && !old.empty() && !old.is_paused() {
                sink.set_volume(0.0);
                self.outgoing = Some((old, self.fade));
            } else {
                old.stop()
            }
        }
        self.fade = 0.0;
        self.duration = duration;
        self.offset = 0.;
        sink.play();
        self.sink = Some(sink);
        Ok(())
    }
    pub fn crossfading(&self) -> bool {
        self.outgoing.is_some()
    }
    pub fn tick(&mut self) {
        if let Some((old, span)) = &self.outgoing {
            let f = (self.position() / span).clamp(0., 1.);
            old.set_volume(self.level * (1. - f));
            if let Some(s) = &self.sink {
                s.set_volume(self.level * f)
            }
            if f >= 1. || old.empty() {
                self.outgoing = None;
                if let Some(s) = &self.sink {
                    s.set_volume(self.level)
                }
            }
        }
    }
    pub fn toggle(&self) {
        if let Some((old, _)) = &self.outgoing {
            if self.playing() {
                old.pause()
            } else {
                old.play()
            }
        }
        if let Some(s) = &self.sink {
            if s.is_paused() {
                s.play()
            } else {
                s.pause()
            }
        }
    }
    pub fn playing(&self) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty())
    }
    pub(super) fn stall(&mut self, now: Instant) -> Option<Stall> {
        let sink = self.sink.as_mut()?;
        if sink.is_paused() || sink.empty() || sink.disconnected() {
            sink.progress = None;
            return None;
        }
        Progress::observe(
            &mut sink.progress,
            now,
            sink.pcm.position(),
            sink.pcm
                .underruns
                .load(std::sync::atomic::Ordering::Relaxed),
        )
    }
    pub fn loaded(&self) -> bool {
        self.sink.is_some()
    }
    pub fn ended(&self) -> bool {
        self.sink.as_ref().is_some_and(|s| s.empty())
    }
    pub fn position(&self) -> f32 {
        self.sink
            .as_ref()
            .map(|s| self.offset + s.pcm.position())
            .unwrap_or(0.0)
    }
    pub fn resume_source(
        &mut self,
        source: crate::mp4::Mp4,
        at: f32,
        volume: f32,
    ) -> Result<(), String> {
        self.load_source(Box::new(source), self.duration, volume)?;
        self.offset = at;
        Ok(())
    }
    pub fn seek(&mut self, seconds: f32) -> Result<(), String> {
        if let Some(slot) = self.slot() {
            slot.cancel();
        }
        if self.disconnected() {
            return Err("Sambungkan perangkat audio atau pilih output lain di Sound.".into());
        }
        self.sink
            .as_ref()
            .ok_or("No track loaded")?
            .pcm
            .seek(Duration::from_secs_f32(seconds.max(0.0)))?;
        self.offset = 0.;
        if let Some(sink) = &mut self.sink {
            sink.progress = None;
        }
        Ok(())
    }
    pub fn volume(&mut self, volume: f32) {
        self.level = volume;
        if self.outgoing.is_some() {
            // Apply the new volume to both tracks without interrupting the fade.
            self.tick();
        } else if let Some(s) = &self.sink {
            s.set_volume(volume);
        }
    }
    pub fn stop(&mut self) {
        self.outgoing = None;
        if let Some(s) = self.sink.take() {
            s.stop();
        }
    }
}

#[cfg(test)]
#[test]
fn frozen_clock_distinguishes_starvation_from_output_and_limits_reopens() {
    let start = Instant::now();
    let mut slot = None;
    let mut tick =
        |t, at, missing| Progress::observe(&mut slot, start + Duration::from_secs(t), at, missing);
    assert_eq!(tick(0, 12., 0), None);
    assert_eq!(tick(3, 12., 10), None);
    assert_eq!(tick(4, 13., 10), None);
    assert_eq!(tick(8, 13., 42), Some(Stall::Decoder));
    assert_eq!(tick(12, 13., 42), Some(Stall::Output));
    assert_eq!(tick(16, 13., 42), None);
    assert_eq!(tick(32, 13., 42), Some(Stall::Output));
    assert_eq!(tick(40, 14., 42), None);
}

#[cfg(all(windows, test))]
#[test]
#[ignore = "requires a Windows audio output for a muted synthetic signal"]
fn wasapi_thread_registers_with_mmcss() {
    struct Delayed(usize);
    impl Iterator for Delayed {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if self.0 == 96000 {
                std::thread::sleep(Duration::from_millis(350));
            }
            self.0 += 1;
            (self.0 <= 192000).then_some(0.)
        }
    }
    impl Source for Delayed {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            2
        }
        fn sample_rate(&self) -> u32 {
            48000
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs(2))
        }
    }
    use std::sync::atomic::Ordering;
    let mut app = crate::App::from_library(crate::Library::default(), false, String::new());
    let audio = app.ensure_audio().unwrap();
    audio.load_source(Box::new(Delayed(0)), 2., 0.).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while audio.position() < 0.2 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(audio.position() >= 0.2);
    let underruns = &audio.sink.as_ref().unwrap().pcm.underruns;
    let before = underruns.load(Ordering::Relaxed);
    while audio.position() < 1.6 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(audio.position() >= 1.6);
    let gaps = underruns.load(Ordering::Relaxed) - before;
    println!("48 kHz stereo, 350 ms decoder stall, empty PCM reads after warm-up: {gaps}");
    assert_eq!(gaps, 0);
    let count = scheduling::REGISTERED.load(Ordering::Relaxed);
    println!("WASAPI / MMCSS Audio registrations: {count}");
    assert!(count > 0);
    audio.stop();
}
