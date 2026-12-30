// MP4/M4A decoder. rodio 0.20's own decoder panics on these files because it does not
// tell Symphonia the file length, which the MP4 reader needs in order to seek.
use rodio::{source::SeekError, Source};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{Decoder, CODEC_TYPE_NULL},
    errors::Error,
    formats::{FormatReader, SeekMode, SeekTo},
    io::{MediaSource, MediaSourceStream},
    probe::Hint,
    units::Time,
};

pub struct Mp4 {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    buffer: Vec<f32>,
    at: usize,
    // Samples handed out since the last frame boundary, to keep channels aligned on seek.
    phase: usize,
    channels: u16,
    rate: u32,
    duration: Option<Duration>,
    // Only the actual playback decoder reports to the queue. The lyric
    // analyser may independently run out of buffered data.
    pub interrupted: Arc<AtomicBool>,
}

impl Mp4 {
    pub fn open(source: impl MediaSource + 'static) -> Result<Self, String> {
        let bad = |e: Error| format!("Cannot decode audio: {e}");
        // The source must be seekable and report its length (a file or a stream buffer).
        let stream = MediaSourceStream::new(Box::new(source), Default::default());
        let format = symphonia::default::get_probe()
            .format(
                Hint::new().with_extension("m4a"),
                stream,
                &Default::default(),
                &Default::default(),
            )
            .map_err(bad)?
            .format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or("Cannot decode audio: no supported audio stream")?;
        let params = &track.codec_params;
        let duration = params
            .time_base
            .zip(params.n_frames)
            .map(|(base, frames)| {
                let t = base.calc_time(frames);
                Duration::from_secs_f64(t.seconds as f64 + t.frac)
            })
            .filter(|d| !d.is_zero());
        let decoder = symphonia::default::get_codecs()
            .make(params, &Default::default())
            .map_err(bad)?;
        let track = track.id;
        let mut s = Self {
            format,
            decoder,
            track,
            buffer: vec![],
            at: 0,
            phase: 0,
            channels: 0,
            rate: 0,
            duration,
            interrupted: Default::default(),
        };
        // Decode the first packet to learn the real channel count and sample rate.
        if !s.fill() {
            return Err("Cannot decode audio: the file has no audio data".into());
        }
        Ok(s)
    }
    fn fill(&mut self) -> bool {
        // Release the one-time recovery probe as soon as the PCM worker
        // consumes it. Ordinary AAC packets reuse the small allocation.
        if self.buffer.capacity() > 16 * 1024 {
            self.buffer = Vec::new();
        }
        let mut errors = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                // Symphonia uses UnexpectedEof for a normal end of stream.
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return false
                }
                Err(_) => break,
            };
            if packet.track_id() != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(audio) => {
                    let spec = *audio.spec();
                    let mut samples = SampleBuffer::<f32>::new(audio.capacity() as u64, spec);
                    samples.copy_interleaved_ref(audio);
                    if samples.samples().is_empty() {
                        continue;
                    }
                    self.channels = spec.channels.count() as u16;
                    self.rate = spec.rate;
                    self.buffer.clear();
                    self.buffer.extend_from_slice(samples.samples());
                    self.at = 0;
                    return true;
                }
                Err(Error::DecodeError(_)) if errors < 3 => errors += 1,
                Err(_) => break,
            }
        }
        self.interrupted.store(true, Ordering::Release);
        false
    }

    /// A fresh decoder can reach a position without trusting the MP4 seek
    /// index. Discard whole decoded packets on the recovery worker; never
    /// feed the intro to the output or retain a song-sized PCM allocation.
    pub(super) fn advance_from_start(&mut self, at: f32, stop: &AtomicBool) -> Result<(), String> {
        if !at.is_finite() || at < 0. {
            return Err("Posisi tidak valid.".into());
        }
        let frames = (f64::from(at) * f64::from(self.rate)).round() as u64;
        let mut remaining = frames.saturating_mul(u64::from(self.channels));
        loop {
            if stop.load(Ordering::Acquire) {
                return Err("Pemulihan dibatalkan.".into());
            }
            if self.at == self.buffer.len() && !self.fill() {
                return Err("Audio berakhir sebelum posisi terakhir.".into());
            }
            let n = (self.buffer.len() - self.at) as u64;
            if remaining < n {
                self.at += remaining as usize;
                return Ok(());
            }
            remaining -= n;
            self.at = self.buffer.len();
        }
    }

    /// Keep the verified samples *and* the unused tail of the last packet.
    /// Seeking back after probing can fail even when these samples decoded.
    pub(super) fn prime_ahead(&mut self, stop: &AtomicBool) -> Result<bool, String> {
        let wanted = (2 * self.rate as usize * self.channels as usize).min(256 * 1024);
        let mut ready = Vec::with_capacity(wanted + self.buffer.len());
        loop {
            if stop.load(Ordering::Acquire) {
                return Err("Pemulihan dibatalkan.".into());
            }
            ready.extend_from_slice(&self.buffer[self.at..]);
            if ready.len() >= wanted || !self.fill() {
                break;
            }
        }
        let enough = ready.len() >= wanted;
        self.buffer = ready;
        self.at = 0;
        Ok(enough)
    }

    /// Prime a replacement decoder on a worker before handing it to the sink.
    /// An absolute seek may have to fetch more DASH fragments.
    pub fn prepare_at(&mut self, at: f32) -> Result<(), String> {
        if at > 0. {
            self.try_seek(Duration::from_secs_f32(at))
                .map_err(|e| e.to_string())?;
        }
        if self.at >= self.buffer.len() && !self.fill() {
            return Err("Data audio di posisi terakhir belum tersedia.".into());
        }
        Ok(())
    }
}

impl Iterator for Mp4 {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.at >= self.buffer.len() && !self.fill() {
            return None;
        }
        let sample = self.buffer[self.at];
        self.at += 1;
        self.phase = (self.phase + 1) % self.channels.max(1) as usize;
        Some(sample)
    }
}

impl Source for Mp4 {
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
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let pos = self.duration.map_or(pos, |d| {
            pos.min(d.saturating_sub(Duration::from_millis(100)))
        });
        let phase = self.phase;
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(pos.as_secs(), f64::from(pos.subsec_nanos()) / 1e9),
                    track_id: Some(self.track),
                },
            )
            .map_err(|e| SeekError::Other(Box::new(e)))?;
        self.decoder.reset();
        self.interrupted.store(false, Ordering::Release);
        self.buffer.clear();
        self.at = 0;
        // The reader lands on a packet boundary before the target; skip the remainder.
        let frames = seeked.required_ts.saturating_sub(seeked.actual_ts);
        for _ in 0..frames * u64::from(self.channels) + phase as u64 {
            if self.next().is_none() {
                return Err(SeekError::Other(Box::new(std::io::Error::from(
                    std::io::ErrorKind::UnexpectedEof,
                ))));
            }
        }
        self.phase = phase;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    // Tiny generated tones: a fragmented (DASH, like YouTube) and a regular M4A, 3 s each.
    #[test]
    fn decodes_and_seeks_both_mp4_layouts() {
        for name in ["tone-dash.m4a", "tone-plain.m4a"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join(name);
            let open = || Mp4::open(File::open(&path).unwrap()).unwrap();
            let seconds = |s: Mp4| {
                let per_second = f32::from(s.channels) * s.rate as f32;
                s.count() as f32 / per_second
            };
            assert!((seconds(open()) - 3.0).abs() < 0.2, "{name}");
            let mut s = open();
            for _ in 0..s.rate * 2 * u32::from(s.channels) {
                s.next();
            }
            s.try_seek(Duration::from_secs(1)).unwrap();
            let left = seconds(s);
            assert!((left - 2.0).abs() < 0.2, "{name}: {left}");
        }
    }
}
