//! Per-track, silence-gated RMS estimate on the decoder worker. This is an
//! online estimate: no whole-file scan, extra network reads or PCM copy.
const TARGET: f32 = 0.12589; // -18 dBFS RMS
const GATE: f32 = 0.00001; // -50 dBFS squared
const HEADROOM: f32 = 0.97;

pub(crate) struct Level {
    energy: f64,
    count: u64,
    peak: f32,
    gain: f32,
    channels: usize,
    rate: f32,
}

impl Level {
    pub(crate) fn new(channels: u16, rate: u32) -> Self {
        Self {
            energy: 0.,
            count: 0,
            peak: 0.,
            gain: 1.,
            channels: channels as usize,
            rate: rate as f32,
        }
    }

    pub(crate) fn process(&mut self, data: &mut [f32], enabled: bool) {
        if data.is_empty() || (!enabled && self.gain == 1.) {
            return;
        }
        let mut target = 1.;
        let mut peak = 0_f32;
        let mut energy = 0.;
        for &x in data.iter() {
            energy += x * x;
            peak = peak.max(x.abs());
        }
        if enabled {
            if energy.is_finite() && energy > GATE * data.len() as f32 {
                self.count += data.len() as u64;
                self.energy += f64::from(energy);
                self.peak = self.peak.max(peak);
            }
            if self.count != 0 {
                let rms = (self.energy / self.count as f64).sqrt() as f32;
                target = (TARGET / rms).clamp(0.125, 2.).min(HEADROOM / self.peak);
                // Don't amplify a quiet intro based on the first few frames.
                if (self.count as f32) < self.rate * self.channels as f32 * 0.4 {
                    target = target.min(1.);
                }
            }
        }
        // Protect a loud transient even when the previous block was boosted.
        // Every channel of a frame gets exactly the same gain.
        if peak > 0. {
            self.gain = self.gain.min((HEADROOM / peak).max(1.));
        }
        let frames = data.len().div_ceil(self.channels);
        let seconds = frames as f32 / self.rate;
        let time = if !enabled {
            0.08
        } else if target < self.gain {
            0.12
        } else {
            0.65
        };
        let end = if (target - self.gain).abs() < 0.0001 {
            target
        } else {
            self.gain + (target - self.gain) * (seconds / time).min(1.)
        };
        let step = (end - self.gain) / frames as f32;
        for (i, frame) in data.chunks_mut(self.channels).enumerate() {
            let gain = self.gain + (i + 1) as f32 * step;
            for sample in frame {
                *sample *= gain;
            }
        }
        self.gain = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_tracks_converge_and_silence_does_not_change_the_gain() {
        for amplitude in [0.08, 0.70] {
            let mut level = Level::new(2, 48000);
            let mut data = [0.; 960];
            for _ in 0..600 {
                data.fill(amplitude);
                level.process(&mut data, true);
            }
            assert!((data[959] - TARGET).abs() < 0.001);
            let prior = level.gain;
            data.fill(0.);
            for _ in 0..200 {
                level.process(&mut data, true);
            }
            assert!(data.iter().all(|x| *x == 0.));
            assert!((level.gain - prior).abs() < 0.002);
        }
    }

    #[test]
    fn gain_is_linked_bounded_and_bypassed_when_disabled() {
        let mut level = Level::new(2, 1000);
        for _ in 0..500 {
            let mut data = [0.01, -0.02].repeat(10);
            level.process(&mut data, true);
            for frame in data.chunks_exact(2) {
                assert_eq!(frame[0] * -2., frame[1]);
                assert!(frame[0] <= 0.020001);
            }
        }
        assert!(level.gain > 1.9);
        let mut loud = [0.99; 20];
        level.process(&mut loud, true);
        assert!(loud.iter().all(|x| *x <= 1.));
        for _ in 0..120 {
            level.process(&mut [0.1; 20], false);
        }
        let mut original = [0.99, -0.234, 0.1, 0.];
        let copy = original;
        level.process(&mut original, false);
        assert_eq!(original, copy);
    }
}
