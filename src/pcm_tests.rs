use super::*;
use rodio::buffer::SamplesBuffer;
use std::time::Instant;

fn wait_ready(source: &Buffered, n: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while source.ready.len() < n {
        assert!(
            Instant::now() < deadline,
            "only {} blocks ready",
            source.ready.len()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

struct Stalled {
    at: usize,
    stalled: Sender<()>,
    resume: Receiver<()>,
}

impl Iterator for Stalled {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.at == BLOCKS * 20 {
            self.stalled.send(()).unwrap();
            self.resume.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        self.at += 1;
        (self.at <= 1400).then_some(self.at as f32)
    }
}

impl Source for Stalled {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn sample_rate(&self) -> u32 {
        1000
    }
    fn channels(&self) -> u16 {
        2
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[test]
fn stalled_decoder_has_a_reserve_then_freezes_the_clock_without_skipping() {
    let (stalled, status) = bounded(1);
    let (resume, signal) = bounded(1);
    let (control, mut source) = start(Box::new(Stalled {
        at: 0,
        stalled,
        resume: signal,
    }))
    .unwrap();
    wait_ready(&source, BLOCKS);
    assert_eq!(control.position(), 0.);
    for i in 1..=22 {
        assert_eq!(source.next(), Some(i as f32));
    }
    status.recv_timeout(Duration::from_secs(5)).unwrap();
    // The producer cannot make progress until we release it. Consume all
    // 629 ms still queued, then force an underrun longer than the reserve.
    for i in 23..=1280 {
        assert_eq!(source.next(), Some(i as f32));
    }
    for _ in 0..2000 {
        assert_eq!(source.next(), Some(0.));
    }
    assert_eq!(control.position(), 0.640);
    resume.send(()).unwrap();
    wait_ready(&source, 7);
    for i in 1281..=1400 {
        assert_eq!(source.next(), Some(i as f32));
    }
    assert_eq!(source.next(), None);
    assert_eq!(control.position(), 0.700);
}

#[test]
fn seek_flushes_a_paused_full_pool_and_discards_old_samples_and_end_marker() {
    let data = (0..6000).map(|i| i as f32).collect::<Vec<_>>();
    let (control, mut source) = start(Box::new(SamplesBuffer::new(2, 1000, data))).unwrap();
    wait_ready(&source, BLOCKS);
    assert_eq!(source.next(), Some(0.));
    assert_eq!(source.next(), Some(1.));
    control.seek(Duration::from_millis(2950)).unwrap();
    wait_ready(&source, 6);
    control.seek(Duration::from_millis(1000)).unwrap();
    // The consumer still holds the partially played pre-seek block.
    wait_ready(&source, BLOCKS - 1);
    assert_eq!(control.position(), 1.);
    for i in 2000..2060 {
        assert_eq!(source.next(), Some(i as f32));
    }
    assert_eq!(source.epoch(), 2);
    assert!((1.019..=1.031).contains(&control.position()));
}

#[test]
fn exact_pcm_through_flat_eq_including_partial_tail_and_source_metadata() {
    let samples = (0..2031)
        .map(|i| (i as f32 - 1024.) / 1024.)
        .collect::<Vec<_>>();
    let raw = SamplesBuffer::new(1, 44100, samples.clone());
    let duration = raw.total_duration();
    let (control, source) = start(Box::new(raw)).unwrap();
    wait_ready(&source, 6);
    let eq = crate::eq::Equalizer::new(source, Default::default());
    assert_eq!(eq.channels(), 1);
    assert_eq!(eq.sample_rate(), 44100);
    assert_eq!(eq.total_duration(), duration);
    assert_eq!(eq.collect::<Vec<_>>(), samples);
    assert_eq!(control.position(), 0.046);
}

#[test]
fn stop_releases_a_decoder_even_when_the_pool_is_full() {
    let (stalled, receiver) = bounded(1);
    let (_resume, signal) = bounded(1);
    let (control, source) = start(Box::new(Stalled {
        at: 0,
        stalled,
        resume: signal,
    }))
    .unwrap();
    wait_ready(&source, BLOCKS);
    drop(control);
    drop(source);
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(3)),
        Err(crossbeam_channel::RecvTimeoutError::Disconnected)
    );
}
