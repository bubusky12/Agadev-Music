// Online lyrics: time-synced lines from LRCLIB, else the plain text YouTube Music shows.
use super::*;
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

struct Update {
    lines: Vec<Lyric>,
    source: String,
}

struct Job {
    rx: mpsc::Receiver<Update>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    /// Where the current lyrics and their timing came from.
    pub source: String,
}
/// First line of lyrics files this app saves.
const HEADER: &str = "[re:agadev2 ";

fn source_of(path: &Path) -> String {
    let text =
        std::fs::read_to_string(stream::real(path).with_extension("lrc")).unwrap_or_default();
    text.strip_prefix(HEADER)
        .and_then(|t| t.split_once(']'))
        .map(|t| t.0.to_owned())
        .unwrap_or_default()
}
impl State {
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
    pub fn cancel(&mut self) {
        self.job = None;
    }
}

fn norm(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
/// "Song (Official Video)" -> "Song"
fn base(title: &str) -> &str {
    let cut = title.find(['(', '[']).unwrap_or(title.len());
    match title[..cut].trim() {
        "" => title,
        s => s,
    }
}
fn strip_times(lrc: &str) -> String {
    model::parse_lyrics(lrc)
        .into_iter()
        .map(|l| l.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Choose from LRCLIB results. A wrong song is worse than none, so title and artist
/// must agree, and timing is only kept when the recording has about the same length.
fn pick(rows: &Value, title: &str, artist: &str, seconds: f32) -> Option<(String, bool, f32)> {
    let wanted = norm(base(title));
    let by = norm(artist);
    let known_artist = !matches!(by.as_str(), "" | "youtube music" | "unknown artist");
    let mut synced: Option<(f32, &str)> = None;
    let mut plain: Option<String> = None;
    for row in rows.as_array()? {
        let name = row["trackName"].as_str().unwrap_or_default();
        let singer = norm(row["artistName"].as_str().unwrap_or_default());
        let gap = match row["duration"].as_f64() {
            Some(d) if seconds > 0.0 => (d as f32 - seconds).abs(),
            _ => f32::MAX,
        };
        let artist_ok = if known_artist {
            !singer.is_empty() && (by.contains(&singer) || singer.contains(&by))
        } else {
            gap <= 3.0
        };
        if wanted.is_empty() || norm(base(name)) != wanted || !artist_ok {
            continue;
        }
        let timed = row["syncedLyrics"].as_str().filter(|s| !s.is_empty());
        if let Some(t) = timed {
            // A larger difference (such as a video intro) is fitted to the audio later.
            if gap <= 45.0 && synced.is_none_or(|(best, _)| gap < best) {
                synced = Some((gap, t));
            }
        }
        if plain.is_none() {
            plain = row["plainLyrics"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| timed.map(strip_times));
        }
    }
    synced
        .map(|(gap, t)| (t.to_owned(), true, gap))
        .or_else(|| plain.map(|t| (t, false, 0.0)))
}

fn lrclib(title: &str, artist: &str, seconds: f32) -> Option<(String, bool, f32)> {
    let client = music::client().ok()?;
    let mut query = vec![("track_name", base(title))];
    if !matches!(artist, "YouTube Music" | "Unknown artist") {
        query.push(("artist_name", artist));
    }
    let request = client.get("https://lrclib.net/api/search").query(&query);
    let rows = music::json_response(request).ok()?;
    pick(&rows, title, artist, seconds)
}

/// A large duration mismatch needs audio confirmation before displaying times.
struct Candidate {
    text: String,
    source: String,
    needs_match: bool,
}

fn fetch(title: &str, artist: &str, seconds: f32, path: &Path) -> Option<Candidate> {
    let youtube = stream::id_of(path).and_then(|v| music::lyrics(&v));
    if let Some(y) = youtube.as_ref().filter(|y| y.timed) {
        return Some(Candidate {
            text: y.text.clone(),
            source: "Waktu dari YouTube Music".into(),
            needs_match: false,
        });
    }
    let found = lrclib(title, artist, seconds);
    if let Some((text, true, gap)) = &found {
        return Some(Candidate {
            text: text.clone(),
            source: "Waktu dari LRCLIB".into(),
            needs_match: *gap > 5.,
        });
    }
    let text = youtube.map(|y| y.text).or_else(|| found.map(|t| t.0))?;
    Some(Candidate {
        text,
        source: "Teks tanpa waktu".into(),
        needs_match: false,
    })
}

fn saved_file(path: &Path) -> Option<PathBuf> {
    stream::id_of(path).map(|_| stream::real(path).with_extension("lrc"))
}

fn previous_shift(source: &str) -> f32 {
    source
        .strip_prefix("LRCLIB, digeser ")
        .and_then(|s| s.split_whitespace().next()?.parse::<f32>().ok())
        .filter(|s| s.is_finite() && s.abs() <= 45.)
        .unwrap_or(0.)
}

// Only store newly fetched lyrics. Replaying a cached song never bakes a
// second timing adjustment into the file or replaces manual edits.
fn cache(path: &Path, source: &str, text: &str) {
    let Some(file) = saved_file(path) else { return };
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::File::create_new(file) {
        let _ = write!(f, "{HEADER}{source}]\n{text}");
    }
}

impl App {
    pub(super) fn request_lyrics(&mut self) {
        self.lyrics_online.cancel();
        let Some(id) = self.current else { return };
        let Some(track) = self.library.tracks.get(id) else {
            return;
        };
        let mut source = source_of(&track.path);
        self.lyrics_online.source = source.clone();
        // An older plain-text cache entry can be upgraded in memory without
        // renaming the user's file or clearing their saved manual offset.
        let refresh_plain = !self.library.offline
            && source.is_empty()
            && stream::id_of(&track.path).is_some()
            && self.lyrics.first().is_some_and(|l| l.seconds.is_none());
        let cached = !self.lyrics.is_empty() && !refresh_plain;
        let manual = self.library.offsets.get(&id).is_some_and(|s| *s != 0.);
        if (self.library.offline && !cached)
            || (cached && (self.lyrics[0].seconds.is_none() || align::has_word_times(&self.lyrics)))
        {
            return;
        }
        let (title, artist, path) = (
            track.title.clone(),
            track.artist.clone(),
            track.path.clone(),
        );
        let mut lines = self.lyrics.to_vec();
        let seconds = if self.duration() > 0. {
            self.duration()
        } else {
            track.seconds
        };
        // Do not hold a skipped track's streaming buffer throughout a network lookup.
        let memory = stream::id_of(&path)
            .filter(|_| !stream::real(&path).is_file())
            .and_then(|v| self.buffers.get(&v).map(Arc::downgrade));
        let ctx = self.repaint.clone();
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.lyrics_online.job = Some(Job {
            rx,
            cancelled: cancelled.clone(),
        });
        std::thread::spawn(move || {
            let stopped = || cancelled.load(Ordering::Relaxed);
            let publish = |update| {
                if !stopped() && tx.send(update).is_ok() {
                    if let Some(ctx) = &ctx {
                        ctx.request_repaint();
                    }
                }
            };
            let mut unverified = None;
            if !cached {
                let Some(candidate) = fetch(&title, &artist, seconds, &path) else {
                    publish(Update { lines, source });
                    return;
                };
                if stopped() {
                    return;
                }
                lines = model::parse_lyrics(&candidate.text);
                source = candidate.source;
                if candidate.needs_match {
                    unverified = Some(candidate.text);
                } else {
                    cache(&path, &source, &candidate.text);
                    // Show the original immediately, including while a stream is buffering.
                    publish(Update {
                        lines: lines.clone(),
                        source: source.clone(),
                    });
                }
            }
            if stopped()
                || !lines.iter().any(|l| l.seconds.is_some())
                || align::has_word_times(&lines)
            {
                if let Some(raw) = unverified {
                    publish(Update {
                        lines: model::parse_lyrics(&strip_times(&raw)),
                        source: "Teks tanpa waktu".into(),
                    });
                }
                return;
            }
            let mut interrupted = None;
            let audio = match memory {
                Some(weak) => weak
                    .upgrade()
                    .and_then(|shared| remote::analysis_decoder(&shared, cancelled.clone()).ok())
                    .map(|a| {
                        interrupted = Some(a.interrupted.clone());
                        Box::new(a) as Box<dyn rodio::Source<Item = f32> + Send>
                    }),
                None => audio::open(&stream::real(&path)).ok(),
            };
            let previous = previous_shift(&source);
            let allow_intro = unverified.is_some() || previous != 0.;
            let result = audio
                .and_then(|a| align::analyze(a, lines, allow_intro, previous, manual, &cancelled))
                .filter(|_| !interrupted.is_some_and(|f| f.load(Ordering::Acquire)));
            if stopped() {
                return;
            }
            if let Some(raw) = unverified {
                if result.as_ref().and_then(|r| r.shift).is_none() {
                    let plain = strip_times(&raw);
                    cache(&path, "Teks tanpa waktu", &plain);
                    publish(Update {
                        lines: model::parse_lyrics(&plain),
                        source: "Teks tanpa waktu".into(),
                    });
                    return;
                }
                if let Some(fit) = &result {
                    let text = fit
                        .lines
                        .iter()
                        .filter_map(|l| Some(format!("[{}]{}", model::stamp(l.seconds?), l.text)))
                        .collect::<Vec<_>>()
                        .join("\n");
                    cache(&path, "LRCLIB, waktu dari audio", &text);
                }
            }
            if let Some(fit) = result {
                if source.is_empty() {
                    source = "Lirik lokal".into();
                }
                if previous != 0. && fit.shift.is_some() {
                    source = "Waktu dari LRCLIB".into();
                }
                if let Some(d) = fit.shift.filter(|d| d.abs() >= 0.07) {
                    source += &format!(" · Koreksi {d:+.2} s");
                }
                source += " · Estimasi vokal";
                publish(Update {
                    lines: fit.lines,
                    source,
                });
            }
        });
    }

    pub(super) fn poll_lyrics(&mut self) {
        let Some(job) = &self.lyrics_online.job else {
            return;
        };
        loop {
            match job.rx.try_recv() {
                Ok(update) => {
                    self.lyrics.replace(update.lines);
                    self.lyrics_online.source = update.source;
                    self.lyric_index = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.lyrics_online.job = None;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }
    /// Forget a saved online result and search again.
    pub(super) fn reload_lyrics(&mut self) {
        let Some(track) = self.current.and_then(|i| self.library.tracks.get(i)) else {
            return;
        };
        if let Some(file) = saved_file(&track.path) {
            // Kept as a backup: it may hold the user's manual timing.
            let _ = std::fs::rename(&file, file.with_extension("lrc.bak"));
        }
        self.lyrics
            .replace(model::local_lyrics(&stream::real(&track.path)));
        self.lyric_index = None;
        self.request_lyrics();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn offline_cached_lines_are_analyzed_but_manual_taps_are_untouched() {
        let mut lib = Library::default();
        lib.offline = true;
        lib.tracks.push(Track {
            path: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tone-dash.m4a"),
            title: "Test".into(),
            artist: String::new(),
            album: String::new(),
            seconds: 3.,
        });
        let mut app = App::from_library(lib, false, String::new());
        app.current = Some(0);
        app.lyrics
            .replace(model::parse_lyrics("[00:01.00]test<00:02.00>"));
        app.request_lyrics();
        assert_eq!(app.lyrics.len(), 1);
        let start = Instant::now();
        while app.lyrics_online.loading() {
            app.poll_lyrics();
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.lyrics_online.source.contains("Estimasi vokal"));
        app.lyrics
            .replace(model::parse_lyrics("[00:01.00]<00:01.00>one <00:02.00>two"));
        app.request_lyrics();
        assert!(app.lyrics_online.source.is_empty());
        assert!(!app.lyrics_online.loading());
        assert_eq!(previous_shift("LRCLIB, digeser +19.1 s sesuai audio"), 19.1);
    }

    #[test]
    fn picks_matching_recording_only() {
        let row = |name: &str, by: &str, d: u32, synced: &str| json!({"trackName":name,"artistName":by,"duration":d,"syncedLyrics":synced,"plainLyrics":"plain words"});
        let rows = json!([
            row("My Song", "Other Band", 200, "[00:01.00] other"),
            row("My Song", "The Band", 260, "[00:01.00] long"),
            row("My Song (Live)", "The Band", 201, "[00:01.00] right"),
        ]);
        let found = pick(&rows, "My Song (Official Video)", "The Band", 200.0);
        assert_eq!(found, Some(("[00:01.00] right".into(), true, 1.0)));
        // Different length: keep the words but not the timing.
        let found = pick(&rows, "My Song", "The Band", 100.0);
        assert_eq!(found, Some(("plain words".into(), false, 0.0)));
        assert_eq!(pick(&rows, "Another", "The Band", 200.0), None);
        assert_eq!(pick(&rows, "My Song", "Nobody", 200.0), None);
    }
}
