// Fit line-timed lyrics to the recording that is actually playing: estimate where someone
// is probably singing and find the time shift that matches the lyric lines best.
// This is signal processing, not speech recognition, so it only shifts when it is sure.
use super::*;
use rodio::Source;
use std::collections::VecDeque;

const SIZE: usize = 2048;
const HOP: usize = 1024;

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (s, c) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for start in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for a in start..start + len / 2 {
                let b = a + len / 2;
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                re[a] += tr;
                im[a] += ti;
                (wr, wi) = (wr * c - wi * s, wr * s + wi * c);
            }
        }
        len <<= 1;
    }
}

// The median uses four neighbours on either side. At the ends of the
// recording we use only the neighbours that actually exist.
const RADIUS: usize = 4;
fn median_level(spectra: &VecDeque<Vec<f32>>) -> f32 {
    let mut total = 0.0;
    for bin in 0..spectra[0].len() {
        let mut v = [0.0f32; 2 * RADIUS + 1];
        for (value, frame) in v.iter_mut().zip(spectra) {
            *value = frame[bin];
        }
        v[..spectra.len()].sort_by(f32::total_cmp);
        total += v[spectra.len() / 2];
    }
    (total + 1e-9).log10()
}

/// "Probably singing" from 0 to 1, one value per hop, and the hop length in seconds.
/// Singing is usually mixed in the centre, holds its pitch, and sits in the mid range.
fn activity(samples: impl Iterator<Item = f32>, channels: usize, rate: u32) -> (Vec<f32>, f32) {
    let low = (200 * SIZE / rate as usize).max(1);
    let high = (4000 * SIZE / rate as usize).min(SIZE / 2 - 1);
    let window: Vec<f32> = (0..SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())
        .collect();
    let (mut mid, mut side) = (Vec::new(), Vec::new());
    let mut spectra = VecDeque::with_capacity(2 * RADIUS + 1);
    let mut level = Vec::new();
    let mut frames = 0;
    let (mut re, mut im) = (vec![0.; SIZE], vec![0.; SIZE]);
    let mut frame = vec![0.0; channels];
    let mut filled = 0;
    // At most 20 minutes.
    for (n, sample) in samples.take(rate as usize * channels * 1200).enumerate() {
        frame[n % channels] = sample;
        filled += 1;
        if filled < channels {
            continue;
        }
        filled = 0;
        let (l, r) = (frame[0], frame[channels.min(2) - 1]);
        mid.push((l + r) * 0.5);
        side.push((l - r) * 0.5);
        if mid.len() == SIZE {
            for i in 0..SIZE {
                re[i] = mid[i] * window[i];
                im[i] = side[i] * window[i];
            }
            // Two real signals in one transform, then separated again.
            fft(&mut re, &mut im);
            spectra.push_back(
                (low..=high)
                    .map(|k| {
                        let j = SIZE - k;
                        let m = (re[k] + re[j]).powi(2) + (im[k] - im[j]).powi(2);
                        let s = (im[k] + im[j]).powi(2) + (re[j] - re[k]).powi(2);
                        (m - 2.0 * s).max(0.0) * 0.25
                    })
                    .collect(),
            );
            frames += 1;
            if frames > RADIUS {
                level.push(median_level(&spectra));
                if level.len() > RADIUS {
                    spectra.pop_front();
                }
            }
            mid.drain(..HOP);
            side.drain(..HOP);
        }
    }
    let hop = HOP as f32 / rate as f32;
    while level.len() < frames {
        level.push(median_level(&spectra));
        if level.len() > RADIUS {
            spectra.pop_front();
        }
    }
    let mut sorted = level.clone();
    sorted.sort_by(f32::total_cmp);
    if frames > 0 {
        let (floor, top) = (sorted[frames * 15 / 100], sorted[frames * 85 / 100]);
        for v in &mut level {
            *v = ((*v - floor) / (top - floor).max(0.3)).clamp(0.0, 1.0);
        }
    }
    (level, hop)
}

/// The shift in seconds to add to every line, or None if the audio gives no clear answer.
fn best_shift(activity: &[f32], hop: f32, spans: &[(f32, f32)]) -> Option<f32> {
    let mut sum = vec![0.0f64];
    for &v in activity {
        sum.push(sum.last().unwrap() + f64::from(v));
    }
    let n = activity.len();
    let score = |shift: f32| {
        let (mut inside, mut count) = (0.0, 0usize);
        for &(a, b) in spans {
            let from = (((a + shift) / hop).max(0.0) as usize).min(n);
            let to = (((b + shift) / hop).max(0.0) as usize).clamp(from, n);
            inside += sum[to] - sum[from];
            count += to - from;
        }
        // Most of the lyrics must still fall inside the song after shifting.
        let wanted: f32 = spans.iter().map(|&(a, b)| (b - a) / hop).sum();
        if count < n / 10 || count >= n || (count as f32) < wanted * 0.85 {
            return f32::MIN;
        }
        (inside / count as f64 - (sum[n] - inside) / (n - count) as f64) as f32
    };
    // Prefer small shifts when two fit about equally (choruses repeat).
    let weighted = |d: f32| score(d) - d.abs() * 0.002;
    let best = (-150..=450)
        .map(|i| i as f32 * 0.1)
        .max_by(|a, b| weighted(*a).total_cmp(&weighted(*b)))?;
    let (at_best, unshifted) = (score(best), score(0.0).max(-1.0));
    (at_best >= 0.15 && (best.abs() < 0.4 || at_best - unshifted >= 0.07)).then_some(best)
}

/// Integral of likely vocal activity. Only needed while fitting line starts.
/// Time zero in the FFT is the centre of the first window, not its left edge.
struct Voice {
    sum: Vec<f32>,
    hop: f32,
}

impl Voice {
    fn new(level: &[f32], hop: f32) -> Self {
        let mut sum = Vec::with_capacity(level.len() + 1);
        sum.push(0.);
        for &v in level {
            let weight = ((v - 0.16) / 0.58).clamp(0., 1.);
            sum.push(sum.last().unwrap() + weight);
        }
        Self { sum, hop }
    }

    fn at(&self, t: f32) -> f32 {
        let x = (t / self.hop - 0.5).clamp(0., (self.sum.len() - 1) as f32);
        let i = x as usize;
        let a = self.sum[i];
        let b = self.sum.get(i + 1).copied().unwrap_or(a);
        (a + (b - a) * x.fract()) * self.hop
    }

    fn rise(&self, t: f32) -> f32 {
        let w = 0.18;
        (self.at(t + w) + self.at(t - w) - 2. * self.at(t)) / w
    }

    // Prefer nearby sustained attacks. A syllable or drum hit inside an
    // already active phrase should not move the beginning of a line.
    fn attack(&self, start: f32, radius: f32) -> Option<f32> {
        let steps = (radius / self.hop).floor() as i32;
        let score = |d: f32| self.rise(start + d) - d.abs() * 0.32;
        let delta = (-steps..=steps)
            .map(|i| i as f32 * self.hop)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
        let at = start + delta;
        let before = (self.at(at) - self.at(at - 0.24)) / 0.24;
        let after = (self.at(at + 0.24) - self.at(at)) / 0.24;
        (at >= 0. && before < 0.34 && after > 0.58 && score(delta) > 0.40).then_some(delta)
    }

    // A shift shared by multiple independent line starts is stronger evidence
    // than the loudest peak in one line. Avoid moving already aligned songs.
    fn consensus(&self, starts: &[f32], centre: f32) -> Option<f32> {
        let offsets: Vec<_> = starts
            .iter()
            .filter_map(|&t| self.attack(t + centre, 1.25))
            .collect();
        let mut group = Vec::new();
        for &delta in &offsets {
            let neighbours: Vec<_> = offsets
                .iter()
                .copied()
                .filter(|&d| (d - delta).abs() <= 0.15)
                .collect();
            if neighbours.len() > group.len() {
                group = neighbours;
            }
        }
        if group.len() < 3 || group.len() * 2 <= offsets.len() || group.len() * 5 < starts.len() {
            return None;
        }
        group.sort_by(f32::total_cmp);
        Some(centre + group[group.len() / 2])
    }
}

pub struct Fit {
    pub lines: Vec<Lyric>,
    pub shift: Option<f32>,
}

pub fn has_word_times(lines: &[Lyric]) -> bool {
    lines.iter().any(|line| {
        let text = model::line_end(&line.text).0;
        text.contains('<') && model::words(text, -1.).iter().any(|(t, _)| *t >= 0.)
    })
}

fn fit(
    level: &[f32],
    hop: f32,
    mut lines: Vec<Lyric>,
    allow_intro: bool,
    previous: f32,
    lock_lines: bool,
) -> Fit {
    let voice = Voice::new(level, hop);
    let mut spans = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(start) = line.seconds else { continue };
        let (text, stop) = model::line_end(&line.text);
        if !text.chars().any(char::is_alphanumeric) {
            continue;
        }
        let longest = start + text.chars().count() as f32 * 0.2 + 1.5;
        let end = lines
            .get(i + 1)
            .and_then(|n| n.seconds)
            .unwrap_or(longest)
            .min(stop.unwrap_or(longest))
            .min(longest);
        if end > start {
            spans.push((start - previous, end - previous));
        }
    }
    let starts: Vec<_> = spans.iter().map(|s| s.0).collect();
    let mut shift = None;
    if !lock_lines && !has_word_times(&lines) && !starts.is_empty() && starts.len() <= 2000 {
        // For a different recording, require agreement between the phrase
        // overlap and several onsets before accepting a large introductory gap.
        shift = voice.consensus(&starts, 0.);
        if shift.is_none() && starts.len() >= 6 {
            if let Some(coarse) = best_shift(level, hop, &spans) {
                // Exact-video timestamps rarely differ by more than a few
                // seconds. A different intro is plausible for an album LRC.
                if allow_intro || coarse.abs() <= 3. {
                    shift = voice
                        .consensus(&starts, coarse)
                        .filter(|d| (*d - coarse).abs() <= 0.55);
                }
            }
        }
        let delta = shift.map_or(0., |d| d - previous);
        let delta = if delta.abs() < 0.07 { 0. } else { delta };
        let original: Vec<_> = lines
            .iter()
            .map(|l| l.seconds.unwrap_or_default())
            .collect();
        for (i, line) in lines.iter_mut().enumerate() {
            let start = original[i] + delta;
            let (text, _) = model::line_end(&line.text);
            let mut correction = 0.;
            if text.chars().any(char::is_alphanumeric) {
                let left = if i == 0 {
                    2.
                } else {
                    original[i] - original[i - 1]
                };
                let right = original.get(i + 1).map_or(2., |t| t - original[i]);
                let radius = (0.35 * left.min(right)).clamp(0., 0.48);
                if let Some(local) = voice.attack(start, radius) {
                    if local.abs() > 0.07 && voice.rise(start + local) > voice.rise(start) + 0.32 {
                        correction = local;
                    }
                }
            }
            line.seconds = Some((start + correction).max(0.));
        }
        for i in 0..lines.len() {
            let (text, end) = model::line_end(&lines[i].text);
            if let Some(end) = end {
                // YouTube's trailing tag is often just the next line start.
                // Resolve those boundaries after all starts have been adjusted.
                let new_end = if original.get(i + 1).is_some_and(|t| (t - end).abs() < 0.03) {
                    lines[i + 1].seconds.unwrap_or(end)
                } else {
                    end + delta
                };
                if (new_end - end).abs() >= 0.005 {
                    lines[i].text = format!("{text}<{}>", model::stamp(new_end));
                }
            }
        }
    }
    Fit { lines, shift }
}

/// Analysis runs on a separate decoder. Stop processing on song change.
pub fn analyze(
    source: Box<dyn Source<Item = f32> + Send>,
    lines: Vec<Lyric>,
    allow_intro: bool,
    previous: f32,
    lock_lines: bool,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Option<Fit> {
    let (channels, rate) = (usize::from(source.channels()), source.sample_rate());
    if channels == 0 || !(8000..=384000).contains(&rate) || has_word_times(&lines) {
        return None;
    }
    let stopped = || cancelled.load(std::sync::atomic::Ordering::Relaxed);
    let mut samples = 0usize;
    let input = source.take_while(|_| {
        samples += 1;
        samples % 4096 != 0 || !stopped()
    });
    let (level, hop) = activity(input, channels, rate);
    if stopped() || level.is_empty() {
        return None;
    }
    Some(fit(&level, hop, lines, allow_intro, previous, lock_lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrases(delay: f32) -> (Vec<f32>, Vec<Lyric>) {
        let mut levels = vec![0.; 4500];
        let mut lines = vec![];
        for start in [3, 8, 12, 19, 25, 30, 34] {
            levels[start * 100..start * 100 + 200].fill(1.);
            lines.push(Lyric {
                seconds: Some(start as f32 + delay),
                text: "test".into(),
            });
        }
        (levels, lines)
    }

    #[test]
    fn corrects_early_and_late_without_changing_good_timing() {
        for delay in [-0.8, 0., 0.65] {
            let (level, lines) = phrases(delay);
            let result = fit(&level, 0.01, lines.clone(), false, 0., false);
            assert!((result.shift.unwrap() + delay).abs() < 0.03);
            for (original, line) in lines.iter().zip(result.lines) {
                assert!((original.seconds.unwrap() - delay - line.seconds.unwrap()).abs() < 0.03);
                if delay == 0. {
                    assert_eq!(original, &line);
                }
            }
        }
    }

    #[test]
    fn adjusts_individual_lines_and_contiguous_end_tags() {
        let (level, mut lines) = phrases(0.);
        lines[0].text = "test<00:08.30>".into();
        lines[1].seconds = Some(8.30);
        lines[2].seconds = Some(11.75);
        let result = fit(&level, 0.01, lines, false, 0., false);
        assert!((result.lines[1].seconds.unwrap() - 8.).abs() < 0.03);
        assert!((model::line_end(&result.lines[0].text).1.unwrap() - 8.).abs() < 0.03);
        assert!((result.lines[2].seconds.unwrap() - 12.).abs() < 0.03);
        assert!(result.lines.windows(2).all(|w| w[0].seconds < w[1].seconds));
    }

    #[test]
    fn rejects_weak_evidence_and_respects_manual_edits() {
        let (level, mut lines) = phrases(0.4);
        for value in [0., 0.5, 1.] {
            let result = fit(&vec![value; 4500], 0.01, lines.clone(), true, 0., false);
            assert_eq!(result.shift, None);
            assert_eq!(result.lines, lines);
        }
        assert_eq!(
            fit(&level, 0.01, lines.clone(), false, 0., true).lines,
            lines
        );
        lines[0].text = "<00:00.00>tap".into();
        assert!(has_word_times(&lines));
        assert_eq!(
            fit(&level, 0.01, lines.clone(), false, 0., false).lines,
            lines
        );
    }

    #[test]
    fn stale_cache_shift_is_not_added_twice() {
        let (level, lines) = phrases(19.1);
        let result = fit(&level, 0.01, lines, true, 19.1, false);
        assert!((result.lines[0].seconds.unwrap() - 3.).abs() < 0.03);
        let again = fit(&level, 0.01, result.lines.clone(), true, 0., false);
        assert_eq!(result.lines, again.lines);
    }
    #[test]
    fn fft_finds_a_tone() {
        let mut re: Vec<f32> = (0..64)
            .map(|i| (std::f32::consts::TAU * 5.0 * i as f32 / 64.0).cos())
            .collect();
        let mut im = vec![0.0; 64];
        fft(&mut re, &mut im);
        assert!((re[5] - 32.0).abs() < 0.01 && re[9].abs() < 0.01);
    }
    #[test]
    fn finds_a_late_vocal_entry() {
        let rate = 22_050u32;
        let phrases = [
            (8.0, 11.0),
            (12.0, 14.0),
            (17.0, 21.0),
            (22.0, 23.5),
            (27.0, 31.0),
        ];
        let mut seed = 1u32;
        let samples = (0..rate * 36).flat_map(|i| {
            let t = i as f32 / rate as f32;
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let noise = ((seed >> 16) as f32 / 32768.0 - 1.0) * 0.05;
            // Wide accompaniment all the time, a centred "voice" during phrases.
            let backing = (t * 330.0 * std::f32::consts::TAU).sin() * 0.3;
            let voice = if phrases.iter().any(|&(a, b)| t >= a && t < b) {
                (t * 660.0 * std::f32::consts::TAU).sin() * 0.4
            } else {
                0.0
            };
            [voice + backing + noise, voice - backing - noise]
        });
        let (activity, hop) = activity(samples, 2, rate);
        // Exercise the entire FFT -> line start calculation in both directions.
        for delay in [-0.45, 0., 0.70] {
            let lines = phrases
                .iter()
                .map(|&(t, _)| Lyric {
                    seconds: Some(t + delay),
                    text: "test".into(),
                })
                .collect();
            let result = fit(&activity, hop, lines, false, 0., false);
            for (line, &(t, _)) in result.lines.iter().zip(&phrases) {
                assert!(
                    (line.seconds.unwrap() - t).abs() < 0.12,
                    "delay {delay}, {line:?} vs {t}"
                );
            }
        }
        // Lyric times written for a version whose singing starts 5 s earlier.
        let early: Vec<_> = phrases.iter().map(|&(a, b)| (a - 5.0, b - 5.0)).collect();
        let shift = best_shift(&activity, hop, &early).unwrap();
        assert!((shift - 5.0).abs() < 0.4, "{shift}");
        // Silence gives no answer.
        assert_eq!(best_shift(&vec![0.0; activity.len()], hop, &early), None);
    }
}
