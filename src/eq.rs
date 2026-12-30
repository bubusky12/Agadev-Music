// Ten constant-Q peaking filters, each with independent channel history.
use rodio::Source;
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::Duration,
};
pub const HZ: [f32; 10] = [
    31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
#[derive(Clone, Default)]
pub struct Knobs(Arc<[AtomicU32; 10]>);
impl Knobs {
    pub fn set(&self, gains: [f32; 10]) {
        for (b, g) in self.0.iter().zip(gains) {
            b.store(g.clamp(-12., 12.).to_bits(), Ordering::Relaxed)
        }
    }
    fn get(&self) -> [f32; 10] {
        std::array::from_fn(|i| f32::from_bits(self.0[i].load(Ordering::Relaxed)))
    }
}
#[derive(Clone, Copy, Default)]
struct Filter {
    b0: f32,
    b1: f32,
    b2: f32,
    a2: f32,
    active: bool,
}
impl Filter {
    fn new(hz: f32, db: f32, rate: u32) -> Self {
        if db.abs() < 0.01 || hz >= 0.48 * rate as f32 {
            return Self::default();
        }
        let w = std::f32::consts::TAU * hz / rate as f32;
        let a = 10f32.powf(db / 40.0);
        let alpha = w.sin() / 2.8;
        let scale = 1.0 / (1.0 + alpha / a);
        Self {
            b0: (1.0 + alpha * a) * scale,
            b1: -2.0 * w.cos() * scale,
            b2: (1.0 - alpha * a) * scale,
            a2: (1.0 - alpha / a) * scale,
            active: true,
        }
    }
    fn apply(&self, x: f32, z: &mut [f32; 2]) -> f32 {
        if !self.active {
            return x;
        }
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * (x - y) + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        y
    }
}
pub struct Equalizer {
    source: crate::pcm::Buffered,
    epoch: u32,
    active: bool,
    settings: Knobs,
    coeff: [Filter; 10],
    last: [f32; 10],
    history: Vec<[[f32; 2]; 10]>,
    count: usize,
    rate: u32,
}
impl Equalizer {
    pub fn new(source: crate::pcm::Buffered, settings: Knobs) -> Self {
        let channels = source.channels().max(1) as usize;
        Self {
            source,
            epoch: 0,
            active: false,
            settings,
            coeff: Default::default(),
            last: [f32::NAN; 10],
            history: vec![[[0.; 2]; 10]; channels],
            count: 0,
            rate: 0,
        }
    }
}
impl Iterator for Equalizer {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let mut x = self.source.next()?;
        if self.epoch != self.source.epoch() {
            self.epoch = self.source.epoch();
            self.history.fill([[0.; 2]; 10]);
            self.count = 0;
        }
        if self.count % 1024 == 0 {
            let new = self.settings.get();
            if new != self.last || self.rate != self.source.sample_rate() {
                self.rate = self.source.sample_rate();
                self.last = new;
                self.coeff = std::array::from_fn(|i| Filter::new(HZ[i], new[i], self.rate));
                self.active = self.coeff.iter().any(|f| f.active);
                self.history.fill([[0.; 2]; 10]);
            }
        }
        let count = self.count;
        self.count = self.count.wrapping_add(1);
        if self.active {
            let ch = count % self.history.len();
            for (f, z) in self.coeff.iter().zip(&mut self.history[ch]) {
                x = f.apply(x, z)
            }
        }
        Some(x.clamp(-1., 1.))
    }
}
impl Source for Equalizer {
    fn current_frame_len(&self) -> Option<usize> {
        self.source.current_frame_len()
    }
    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }
    fn channels(&self) -> u16 {
        self.source.channels()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
}
#[test]
fn flat_and_boost() {
    let mut z = [0.; 2];
    assert_eq!(Filter::new(1000., 0., 44100).apply(0.2, &mut z), 0.2);
    assert!(Filter::new(1000., 6., 44100).apply(0.2, &mut z) > 0.2);
}
