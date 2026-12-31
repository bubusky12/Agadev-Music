//! Compact local statistics. Only media time that actually advanced can count.
//! The ordinary history is deduplicated and cannot be used to infer past plays.
use super::*;
use egui::{pos2, vec2, Rect, Ui};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeMap};

#[path = "listening_statistics.rs"]
mod listening_statistics;
#[path = "recently_discovered.rs"]
mod recently_discovered;
pub(crate) use recently_discovered::recent_discoveries;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Total {
    seconds: u64,
    plays: u64,
}

impl Total {
    fn merge(&mut self, other: Self) {
        self.seconds = self.seconds.saturating_add(other.seconds);
        self.plays = self.plays.saturating_add(other.plays);
    }
    fn rank(&self) -> Reverse<(u64, u64)> {
        Reverse((self.plays, self.seconds))
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Year {
    tracks: BTreeMap<usize, Total>,
    months: [u64; 12],
    // A legacy year has no day-level history. Never spread its totals
    // across estimated dates or count dated entries a second time.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    days: BTreeMap<i32, BTreeMap<usize, Total>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Listening(BTreeMap<i32, Year>);

impl Listening {
    // A checkpoint needs just this song's absolute totals and the month
    // counters. Reapplying it after a second crash cannot double count plays.
    pub(crate) fn for_track(&self, id: usize) -> Self {
        let mut result = Self::default();
        for (&year, y) in &self.0 {
            if let Some(&total) = y.tracks.get(&id) {
                result.0.insert(
                    year,
                    Year {
                        tracks: BTreeMap::from([(id, total)]),
                        months: y.months,
                        days: y
                            .days
                            .iter()
                            .filter_map(|(&day, rows)| {
                                Some((day, BTreeMap::from([(id, *rows.get(&id)?)])))
                            })
                            .collect(),
                    },
                );
            }
        }
        result
    }

    pub(crate) fn restore_track(&mut self, id: usize, saved: Self) {
        for (year, y) in saved.0 {
            if let Some(&total) = y.tracks.get(&id) {
                let current = self.0.entry(year).or_default();
                current.tracks.insert(id, total);
                current.months = y.months;
                for (day, rows) in y.days {
                    if let Some(&row) = rows.get(&id) {
                        current.days.entry(day).or_default().insert(id, row);
                    }
                }
            }
        }
        self.trim_days();
    }

    pub(crate) fn play_count(&self, id: usize) -> u64 {
        self.0
            .values()
            .filter_map(|y| y.tracks.get(&id))
            .fold(0u64, |sum, t| sum.saturating_add(t.plays))
    }

    pub(crate) fn add(&mut self, year: i32, month: u8, id: usize, seconds: u64, play: bool) {
        let y = self.0.entry(year).or_default();
        let m = &mut y.months[usize::from(month.clamp(1, 12) - 1)];
        *m = m.saturating_add(seconds);
        y.tracks.entry(id).or_default().merge(Total {
            seconds,
            plays: u64::from(play),
        });
    }

    fn report(&self, tracks: &[Track], selected: Option<i32>) -> Report {
        let years = self
            .0
            .iter()
            .filter(|(year, _)| selected.is_none_or(|s| s == **year));
        let mut report = Self::summarize(tracks, years.clone().map(|(_, data)| &data.tracks));
        for (_, data) in years {
            for (dst, &value) in report.months.iter_mut().zip(&data.months) {
                *dst = dst.saturating_add(value);
            }
        }
        report
    }

    fn summarize<'a>(
        tracks: &[Track],
        groups: impl IntoIterator<Item = &'a BTreeMap<usize, Total>>,
    ) -> Report {
        let mut report = Report::default();
        let mut songs = BTreeMap::<usize, Total>::new();
        let mut artists = BTreeMap::<String, (&str, Total)>::new();
        for group in groups {
            for (&id, &t) in group {
                let Some(track) = tracks.get(id) else {
                    continue;
                };
                songs.entry(id).or_default().merge(t);
                report.total.merge(t);
                let artist = track.artist.trim();
                if !artist.is_empty() && !artist.eq_ignore_ascii_case("Unknown artist") {
                    artists
                        .entry(artist.to_lowercase())
                        .or_insert((artist, Total::default()))
                        .1
                        .merge(t);
                }
            }
        }
        report.artist_count = artists.len();
        report.track_count = songs.len();
        report.songs = top_five(songs);
        report.artists = top_five(artists.into_values())
            .into_iter()
            .map(|(artist, total)| (artist.to_owned(), total))
            .collect();
        report
    }
}

// Both maps arrive in key order. Insert after equal ranks to preserve the
// original tie break without sorting or retaining a library-sized result.
fn top_five<K>(entries: impl IntoIterator<Item = (K, Total)>) -> Vec<(K, Total)> {
    const LIMIT: usize = 5;
    let mut best: Vec<(K, Total)> = Vec::with_capacity(LIMIT);
    for (key, total) in entries {
        if total.plays == 0 {
            continue;
        }
        let at = best.partition_point(|(_, earlier)| earlier.rank() <= total.rank());
        if at < LIMIT {
            if best.len() == LIMIT {
                best.pop();
            }
            best.insert(at, (key, total));
        }
    }
    best
}

#[derive(Default)]
struct Report {
    total: Total,
    artist_count: usize,
    track_count: usize,
    months: [u64; 12],
    songs: Vec<(usize, Total)>,
    artists: Vec<(String, Total)>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Progress {
    seconds: u64,
    counted: bool,
}

impl Progress {
    pub(super) fn needs_save(self, old: Self) -> bool {
        self.counted != old.counted || self.seconds.abs_diff(old.seconds) >= 5
    }
}

#[derive(Default)]
pub(crate) struct State {
    id: Option<usize>,
    progress: Progress,
    fraction: f64,
    anchor: Option<(Instant, f32)>,
    selected: Option<i32>,
    report: Option<Report>,
    stats: listening_statistics::Statistics,
}

impl State {
    pub(super) fn release_report(&mut self) {
        self.report = None;
    }

    pub(super) fn progress(&self, id: Option<usize>) -> Progress {
        if self.id == id {
            self.progress
        } else {
            Progress::default()
        }
    }

    pub(super) fn begin(&mut self, id: Option<usize>, progress: Progress) {
        self.id = id;
        self.progress = progress;
        self.fraction = 0.;
        self.discontinuity();
    }

    pub(super) fn discontinuity(&mut self) {
        self.anchor = None;
    }

    // WebView progress arrives in batches. Keep the anchor until time moves.
    // Large jumps from an external seek and long sleeps earn no credit.
    fn sample(&mut self, now: Instant, position: f32, duration: f32) -> Option<(u64, bool)> {
        if !position.is_finite() {
            self.discontinuity();
            return None;
        }
        let Some((last, previous)) = self.anchor else {
            self.anchor = Some((now, position));
            return None;
        };
        let advanced = f64::from(position) - f64::from(previous);
        let elapsed = now.saturating_duration_since(last).as_secs_f64();
        if advanced == 0. && elapsed < 5. {
            return None;
        }
        self.anchor = Some((now, position));
        if advanced <= 0. || advanced > elapsed + 0.5 || elapsed > 5. {
            return None;
        }
        self.fraction += advanced;
        let seconds = self.fraction.floor() as u64;
        if seconds == 0 {
            return None;
        }
        self.fraction -= seconds as f64;
        self.progress.seconds = self.progress.seconds.saturating_add(seconds);
        // For short clips give credit halfway, never just for opening a track.
        let threshold = if duration > 0. {
            (duration / 2.).ceil().clamp(1., 30.) as u64
        } else {
            30
        };
        let play = !self.progress.counted && self.progress.seconds >= threshold;
        self.progress.counted |= play;
        Some((seconds, play))
    }
}

pub(super) fn local_date() -> time::OffsetDateTime {
    time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
}

fn duration_label(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} dtk"),
        60..3600 => format!("{} mnt {} dtk", seconds / 60, seconds % 60),
        _ => format!("{} jam {} mnt", seconds / 3600, (seconds / 60) % 60),
    }
}

pub(super) const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];

fn chart(ui: &mut Ui, months: &[u64; 12], accent: Color32) {
    let peak = months.iter().copied().max().unwrap_or(0).max(1);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.), Sense::hover());
    let width = rect.width() / 12.;
    for (i, &s) in months.iter().enumerate() {
        let x = rect.left() + (i as f32 + 0.5) * width;
        let y = rect.bottom() - 24.;
        let response = ui.interact(
            Rect::from_center_size(pos2(x, rect.center().y), vec2(width, rect.height())),
            ui.id().with(("month", i)),
            Sense::hover(),
        );
        let color = if s == 0 {
            ui.visuals().weak_text_color().gamma_multiply(0.22)
        } else if response.hovered() || s == peak {
            accent
        } else {
            accent.gamma_multiply(0.55)
        };
        let h = (s as f32 / peak as f32 * 78.).max(3.);
        let bar_width = (width * 0.58).min(48.);
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(x, y - h / 2.), vec2(bar_width, h)),
            5.,
            color,
        );
        ui.painter().text(
            pos2(x, y + 6.),
            Align2::CENTER_TOP,
            MONTHS[i],
            FontId::proportional(12.),
            ui.visuals().text_color(),
        );
        response.on_hover_text(format!("{} · {}", MONTHS[i], duration_label(s)));
    }
}

impl App {
    pub(super) fn poll_listening(&mut self) {
        let Some(id) = self.current else {
            self.wrapped.discontinuity();
            return;
        };
        if self.waiting.is_some()
            || self.reconnecting()
            || !self.playing()
            || id >= self.library.tracks.len()
        {
            self.wrapped.discontinuity();
            return;
        }
        if self.wrapped.id != Some(id) {
            self.wrapped.begin(Some(id), Progress::default());
        }
        let (pos, duration) = (self.position(), self.duration());
        if let Some((seconds, play)) = self.wrapped.sample(Instant::now(), pos, duration) {
            let now = local_date();
            if self.wrapped.selected.is_none_or(|year| year == now.year()) {
                self.wrapped.release_report();
            }
            self.library.listening.record(now.date(), id, seconds, play);
            self.wrapped.release_statistics();
            if play {
                self.smart_lists.invalidate();
                self.discovery.new_play();
            }
            // Reuse the session's periodic save instead of adding disk writes.
        }
    }

    pub(super) fn wrapped_view(&mut self, ui: &mut Ui) {
        ui.add_space(14.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Aga Dev Wrapped").size(28.).strong());
            ui.add_space(8.);
            let mut changed = ui
                .selectable_value(&mut self.wrapped.selected, None, "Semua tahun")
                .changed();
            for &year in self.library.listening.0.keys().rev() {
                changed |= ui
                    .selectable_value(&mut self.wrapped.selected, Some(year), year.to_string())
                    .changed();
            }
            if changed {
                self.wrapped.release_report();
            }
        });
        ui.add_space(6.);
        let accent = self.accent();
        let report = self.wrapped.report.take().unwrap_or_else(|| {
            self.library
                .listening
                .report(&self.library.tracks, self.wrapped.selected)
        });
        let panel = ui.visuals().panel_fill;
        let card = Frame::new()
            .fill(panel.lerp_to_gamma(accent, 0.09))
            .inner_margin(16)
            .corner_radius(14);
        card.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if let Some(&(id, _)) = report.songs.first() {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(86.), Sense::hover());
                    let t = &self.library.tracks[id];
                    let (key, title) = (stream::cover(&t.path), t.title.clone());
                    self.art(ui, r, Some(key), &title);
                    ui.add_space(6.);
                }
                ui.vertical(|ui| {
                    ui.weak("WAKTU DENGAR");
                    ui.label(
                        RichText::new(duration_label(report.total.seconds))
                            .size(32.)
                            .strong(),
                    );
                    ui.label(format!(
                        "{} pemutaran   ·   {} lagu   ·   {} artis",
                        report.total.plays, report.track_count, report.artist_count
                    ));
                });
            });
            if report.total.seconds == 0 {
                ui.add_space(10.);
                ui.label("Putar lagu pertamamu untuk mulai mengisi rangkuman ini.");
            } else {
                ui.add_space(10.);
                chart(ui, &report.months, accent);
                if report.songs.is_empty() {
                    ui.weak(
                        "Lagu dan artis teratas akan muncul setelah pemutaran pertama tercatat.",
                    );
                }
            }
        });
        ui.add_space(10.);
        if let Some(&(first, _)) = report.songs.first() {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Lagu teratas");
                if ui.button("Putar daftar").clicked() {
                    self.play_list(report.songs.iter().map(|(i, _)| *i).collect(), first);
                }
            });
            for (n, &(id, t)) in report.songs.iter().enumerate() {
                let song = self.library.tracks[id].clone();
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
                let fill = if response.hovered() {
                    panel.lerp_to_gamma(accent, 0.18)
                } else {
                    panel.gamma_multiply(0.80)
                };
                ui.painter().rect_filled(r, 8., fill);
                ui.painter().text(
                    r.left_center() + vec2(16., 0.),
                    Align2::CENTER_CENTER,
                    (n + 1).to_string(),
                    FontId::proportional(16.),
                    ui.visuals().text_color(),
                );
                let cover = Rect::from_min_size(r.min + vec2(34., 7.), Vec2::splat(40.));
                self.art(ui, cover, Some(stream::cover(&song.path)), &song.title);
                let text = Rect::from_min_max(r.min + vec2(86., 6.), r.max - vec2(110., 6.));
                interface::line(ui, text, &song.title, 15., ui.visuals().strong_text_color());
                interface::line(
                    ui,
                    text.translate(vec2(0., 21.)),
                    &song.artist,
                    13.,
                    ui.visuals().weak_text_color(),
                );
                ui.painter().text(
                    r.right_center() - vec2(12., 9.),
                    Align2::RIGHT_CENTER,
                    format!("{} kali", t.plays),
                    FontId::proportional(14.),
                    ui.visuals().text_color(),
                );
                ui.painter().text(
                    r.right_center() + vec2(-12., 10.),
                    Align2::RIGHT_CENTER,
                    duration_label(t.seconds),
                    FontId::proportional(12.),
                    ui.visuals().weak_text_color(),
                );
                if response.on_hover_text(&song.title).clicked() {
                    self.play_list(report.songs.iter().map(|(i, _)| *i).collect(), id);
                }
            }
            if !report.artists.is_empty() {
                ui.add_space(10.);
                ui.heading("Artis teratas");
                for (n, (name, t)) in report.artists.iter().enumerate() {
                    let label = format!(
                        "{}    {}   ·   {} kali   ·   {}",
                        n + 1,
                        name,
                        t.plays,
                        duration_label(t.seconds)
                    );
                    ui.add(egui::Label::new(label).truncate())
                        .on_hover_text(name);
                }
            }
        }
        ui.add_space(8.);
        ui.weak("Statistik disimpan di perangkat ini sejak versi ini. Satu pemutaran dihitung setelah 30 detik, atau separuh durasi untuk lagu di bawah satu menit.");
        self.wrapped.report = Some(report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let mut library: Library = serde_json::from_str(r#"{"history":[0,1]}"#).unwrap();
        for (i, name) in ["One", "Two", "one"].into_iter().enumerate() {
            library.tracks.push(Track {
                path: format!("test-{i}.wav").into(),
                title: format!("Title {i}"),
                artist: name.into(),
                album: String::new(),
                seconds: 90.,
            });
        }
        library
    }

    #[test]
    fn checkpoint_keeps_other_songs_and_is_idempotent_across_new_year() {
        let mut saved = Listening::default();
        saved.add(2026, 12, 1, 75, true);
        saved.add(2026, 12, 0, 15, false);
        let mut base = saved.for_track(1);
        saved.add(2027, 1, 0, 20, true);
        for _ in 0..2 {
            base.restore_track(0, saved.for_track(0));
        }
        assert_eq!(base.play_count(0), 1);
        assert_eq!(base.play_count(1), 1);
        assert_eq!(base.0[&2026].months[11], 90);
        assert_eq!(base.0[&2027].months[0], 20);
        assert_eq!(base.0[&2027].tracks[&0].seconds, 20);
    }

    #[test]
    fn year_report_combines_artists_counts_repeat_and_never_invents_old_plays() {
        let mut lib = library();
        assert_eq!(lib.listening.play_count(0), 0);
        assert_eq!(lib.listening.report(&lib.tracks, None).track_count, 0);
        lib.listening.add(2025, 12, 0, 55, true);
        lib.listening.add(2026, 1, 2, 45, true);
        lib.listening.add(2026, 2, 0, 65, true);
        lib.listening.add(2026, 2, 1, 75, true);
        lib.listening.add(2026, 2, 1, 5, false);
        let restored: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert_eq!(restored.listening.play_count(0), 2);
        let all = restored.listening.report(&restored.tracks, None);
        assert_eq!(all.track_count, 3);
        assert_eq!(all.artist_count, 2);
        assert_eq!(
            all.artists[0].1,
            Total {
                plays: 3,
                seconds: 165
            }
        );
        assert_eq!(all.songs[0].0, 0);
        let year = restored.listening.report(&restored.tracks, Some(2026));
        assert_eq!(year.months[0], 45);
        assert_eq!(year.months[1], 145);
        assert_eq!(year.months[11], 0);
        assert_eq!(
            year.total,
            Total {
                seconds: 190,
                plays: 3
            }
        );
        assert_eq!(year.songs[0].0, 1);
    }

    #[test]
    fn large_rankings_stay_bounded_and_preserve_ties_and_progress() {
        let mut lib = Library::default();
        for id in 0..1000 {
            lib.tracks.push(Track {
                path: format!("{id}.wav").into(),
                title: id.to_string(),
                artist: format!("Artist {id:04}"),
                album: String::new(),
                seconds: 90.,
            });
            lib.listening.add(2026, 1, id, 30, id > 0);
        }
        lib.listening.add(2026, 1, 999, 5, true);
        lib.listening.add(2026, 1, 888, 15, false);
        let report = lib.listening.report(&lib.tracks, Some(2026));
        assert_eq!((report.track_count, report.artist_count), (1000, 1000));
        assert!(report.songs.capacity() <= 5 && report.artists.capacity() <= 5);
        assert_eq!(report.songs.len(), 5);
        assert_eq!(report.artists.len(), 5);
        for (rank, id) in [999, 888, 1, 2, 3].into_iter().enumerate() {
            assert_eq!(report.songs[rank].0, id);
            assert_eq!(report.artists[rank].0, lib.tracks[id].artist);
        }
        let mut state = State {
            report: Some(report),
            selected: Some(2026),
            ..Default::default()
        };
        state.begin(Some(1), Progress::default());
        let start = Instant::now();
        state.sample(start, 0., 90.);
        state.release_report();
        assert!(state.report.is_none());
        assert_eq!(state.selected, Some(2026));
        assert_eq!(
            state.sample(start + Duration::from_secs(1), 1., 90.),
            Some((1, false))
        );
        assert_eq!(state.progress(Some(1)).seconds, 1);
    }

    #[test]
    fn measured_progress_rejects_buffering_seeks_and_sleep_and_counts_only_once() {
        let mut s = State::default();
        let now = Instant::now();
        let at = |secs| now + Duration::from_secs(secs);
        assert_eq!(s.sample(now, 0., 240.), None);
        for i in 1..=29 {
            assert_eq!(s.sample(at(i), i as f32, 240.), Some((1, false)));
        }
        assert_eq!(s.sample(at(30), 29., 240.), None);
        assert_eq!(s.sample(at(31), 168., 240.), None);
        assert_eq!(s.sample(at(32), 14., 240.), None);
        assert_eq!(s.sample(at(40), 22., 240.), None);
        s.discontinuity();
        assert_eq!(s.sample(at(41), 190., 240.), None);
        assert_eq!(s.sample(at(42), 191., 240.), Some((1, true)));
        assert_eq!(s.sample(at(43), 192., 240.), Some((1, false)));
        assert_eq!(s.progress.seconds, 31);
        s.begin(Some(0), Progress::default());
        assert_eq!(s.sample(at(44), 0., 6.), None);
        assert_eq!(s.sample(at(47), 3., 6.), Some((3, true)));
    }

    #[test]
    fn resume_preserves_threshold_and_repeat_starts_a_new_play() {
        let mut lib = library();
        lib.session = Some(Session {
            queue: vec![0, 1],
            current: Some(0),
            position: 50.,
            listening_progress: Progress {
                seconds: 42,
                counted: true,
            },
            ..Default::default()
        });
        let mut app = App::from_library(lib, false, String::new());
        app.apply_resume(0);
        assert!(app.wrapped.progress(Some(0)).counted);
        assert!(!app.wrapped.progress(Some(1)).counted);
        app.apply_resume(0);
        assert_eq!(app.wrapped.progress(Some(0)), Progress::default());
    }

    #[test]
    fn progress_is_saved_even_when_a_short_loop_keeps_the_same_position() {
        let mut app = App::from_library(library(), false, String::new());
        app.current = Some(0);
        app.queue = vec![0];
        app.save_session();
        app.wrapped.begin(
            Some(0),
            Progress {
                seconds: 29,
                counted: false,
            },
        );
        app.poll_session();
        assert_eq!(
            app.library
                .session
                .as_ref()
                .unwrap()
                .listening_progress
                .seconds,
            29
        );
        app.wrapped.progress = Progress {
            seconds: 30,
            counted: true,
        };
        app.poll_session();
        assert!(
            app.library
                .session
                .as_ref()
                .unwrap()
                .listening_progress
                .counted
        );
    }

    #[test]
    fn library_tabs_render_empty_and_populated_with_queue_open() {
        let mut app = App::from_library(library(), false, String::new());
        app.first = false;
        app.library.offline = true;
        app.page = Page::Library;
        app.show_queue = true;
        let ctx = egui::Context::default();
        app.theme(&ctx);
        for tab in [4, 5, 5] {
            app.tab = tab;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                    ..Default::default()
                },
                |ctx| app.render(ctx),
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(labels.contains(&"Smart Playlists") && labels.contains(&"Aga Dev Wrapped"));
            if tab == 5 {
                if app.library.listening.play_count(1) == 0 {
                    assert!(labels.iter().any(|s| s.contains("Putar lagu pertamamu")));
                    app.library.listening.add(2026, 12, 1, 30, true);
                    app.wrapped.report = None;
                } else {
                    assert!(labels.contains(&"Lagu teratas"));
                }
            }
        }
    }
}
