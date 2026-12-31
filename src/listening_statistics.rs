//! Recent listening is a rolling, local breakdown of the same measured
//! playback credited by Wrapped. No song titles or event logs are persisted.
use super::*;
use time::Date;

const DAYS: i32 = 30;

impl Listening {
    pub(crate) fn record(&mut self, date: Date, id: usize, seconds: u64, play: bool) {
        self.add(date.year(), date.month() as u8, id, seconds, play);
        let rows = self
            .0
            .get_mut(&date.year())
            .unwrap()
            .days
            .entry(date.to_julian_day())
            .or_default();
        let new_day = rows.is_empty();
        rows.entry(id).or_default().merge(Total {
            seconds,
            plays: u64::from(play),
        });
        if new_day {
            self.trim_days();
        }
    }

    // Limit the whole rolling window, including December and January together.
    pub(super) fn trim_days(&mut self) {
        let latest = self
            .0
            .values()
            .filter_map(|year| year.days.last_key_value().map(|(&day, _)| day))
            .max();
        if let Some(end) = latest {
            let start = end.saturating_sub(DAYS - 1);
            for year in self.0.values_mut() {
                year.days.retain(|&day, _| day >= start);
            }
        }
    }

    fn snapshot(&self, tracks: &[Track], period: Period, today: Date) -> Snapshot {
        let mut daily = Vec::new();
        let report = if period == Period::All {
            self.report(tracks, None)
        } else {
            let count = if period == Period::Week {
                7
            } else {
                DAYS as usize
            };
            let end = today.to_julian_day();
            let first = end - count as i32 + 1;
            daily.resize(count, 0u64);
            let groups = self
                .0
                .values()
                .flat_map(|year| year.days.range(first..=end))
                .map(|(&day, group)| {
                    let value = &mut daily[(day - first) as usize];
                    for (&id, t) in group {
                        if id < tracks.len() {
                            *value = value.saturating_add(t.seconds);
                        }
                    }
                    group
                });
            Self::summarize(tracks, groups)
        };
        Snapshot {
            today,
            report,
            daily,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Period {
    #[default]
    Week,
    Month,
    All,
}

struct Snapshot {
    today: Date,
    report: Report,
    daily: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Statistics {
    period: Period,
    cached: Option<Box<Snapshot>>,
    check_at: Option<Instant>,
}

impl State {
    pub(crate) fn release_statistics(&mut self) {
        self.stats.cached = None;
        self.stats.check_at = None;
    }
}

fn short_date(date: Date) -> String {
    format!("{} {}", date.day(), MONTHS[date.month() as usize - 1])
}

fn daily_chart(ui: &mut Ui, snapshot: &Snapshot, accent: Color32) {
    let days = &snapshot.daily;
    let peak = days.iter().copied().max().unwrap_or(0).max(1);
    let (bounds, _) = ui.allocate_exact_size(vec2(ui.available_width(), 114.), Sense::hover());
    if bounds.width() < 18. || !ui.is_rect_visible(bounds) {
        return;
    }
    let width = bounds.width() / days.len() as f32;
    let baseline = bounds.bottom() - 25.;
    let skip = (46. / width.max(1.)).ceil() as usize;
    for (i, &seconds) in days.iter().enumerate() {
        let remaining = days.len() - i - 1;
        let date = snapshot
            .today
            .saturating_sub(time::Duration::days(remaining as i64));
        let x = bounds.left() + (i as f32 + 0.5) * width;
        let area = Rect::from_center_size(pos2(x, bounds.center().y), vec2(width, bounds.height()));
        let response = ui.interact(area, ui.id().with(("statistics-day", i)), Sense::hover());
        let color = if seconds == 0 {
            ui.visuals().text_color().gamma_multiply(0.18)
        } else if response.hovered() || seconds == peak {
            accent
        } else {
            accent.gamma_multiply(0.57)
        };
        let numbered = days.len() == 7 && width >= 58.;
        let max_height = if numbered { 68. } else { 82. };
        let height =
            (seconds as f32 / peak as f32 * max_height).max(if seconds > 0 { 5. } else { 2. });
        let bar = Rect::from_center_size(
            pos2(x, baseline - height / 2.),
            vec2((width * 0.64).min(46.), height),
        );
        let p = ui.painter();
        p.rect_filled(bar, 5., color);
        if numbered && seconds > 0 {
            let label = if seconds < 60 {
                format!("{seconds} dtk")
            } else {
                format!("{} mnt", seconds / 60)
            };
            p.text(
                bar.center_top() - vec2(0., 3.),
                Align2::CENTER_BOTTOM,
                label,
                FontId::proportional(12.),
                ui.visuals().text_color(),
            );
        }
        if remaining % skip == 0 {
            let label = if days.len() == 7 {
                short_date(date)
            } else {
                date.day().to_string()
            };
            p.text(
                pos2(
                    x.clamp(bounds.left() + 9., bounds.right() - 9.),
                    baseline + 6.,
                ),
                Align2::CENTER_TOP,
                label,
                FontId::proportional(12.),
                ui.visuals().text_color(),
            );
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{} {}  ·  {}",
                short_date(date),
                date.year(),
                duration_label(seconds)
            ));
        }
    }
}

fn summary(ui: &mut Ui, snapshot: &Snapshot, accent: Color32) {
    let report = &snapshot.report;
    let fill = ui
        .visuals()
        .panel_fill
        .lerp_to_gamma(accent, 0.075)
        .gamma_multiply(0.9);
    Frame::new()
        .fill(fill)
        .corner_radius(16)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let measures = [
                ("Waktu dengar", duration_label(report.total.seconds)),
                ("Pemutaran", report.total.plays.to_string()),
                ("Lagu unik", report.track_count.to_string()),
                ("Artis unik", report.artist_count.to_string()),
            ];
            let columns = if ui.available_width() < 665. { 2 } else { 4 };
            for row in measures.chunks(columns) {
                ui.columns(columns, |cols| {
                    for (col, (key, value)) in cols.iter_mut().zip(row) {
                        col.label(RichText::new(*key).size(13.));
                        let metric = RichText::new(value).strong().size(22.).color(accent);
                        col.add(egui::Label::new(metric).truncate())
                            .on_hover_text(value);
                    }
                });
                ui.add_space(5.);
            }
            ui.separator();
            ui.add_space(5.);
            if snapshot.daily.is_empty() {
                ui.label(RichText::new("Waktu dengar per bulan · semua tahun").strong());
                chart(ui, &report.months, accent);
            } else {
                let first = snapshot
                    .today
                    .saturating_sub(time::Duration::days(snapshot.daily.len() as i64 - 1));
                let active = snapshot.daily.iter().filter(|&&s| s > 0).count();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} – {}",
                            short_date(first),
                            short_date(snapshot.today)
                        ))
                        .strong(),
                    );
                    ui.weak(format!("·  {active} hari aktif"));
                });
                daily_chart(ui, snapshot, accent);
            }
        });
}

impl App {
    pub(crate) fn listening_statistics(&mut self, ui: &mut Ui) {
        ui.add_space(10.);
        let stats = &mut self.wrapped.stats;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Listening Statistics");
            ui.add_space(8.);
            for (range, name) in [
                (Period::Week, "7 hari"),
                (Period::Month, "30 hari"),
                (Period::All, "Semua waktu"),
            ] {
                if ui
                    .selectable_value(&mut stats.period, range, name)
                    .changed()
                {
                    stats.cached = None;
                }
            }
        });
        // While paused, roll over at local midnight without polling every frame.
        let now = Instant::now();
        if stats.cached.is_none() || stats.check_at.is_none_or(|at| now >= at) {
            let local = local_date();
            let today = local.date();
            if stats.cached.as_ref().is_none_or(|s| s.today != today) {
                stats.cached = Some(Box::new(self.library.listening.snapshot(
                    &self.library.tracks,
                    stats.period,
                    today,
                )));
            }
            let elapsed = (local.time() - time::Time::MIDNIGHT).unsigned_abs();
            stats.check_at =
                Some(now + (Duration::from_secs(86400) - elapsed).min(Duration::from_secs(60)));
        }
        if stats.period != Period::All {
            rendering::after(
                ui.ctx(),
                stats.check_at.unwrap().saturating_duration_since(now),
            );
        }
        let snapshot = stats.cached.take().unwrap();
        let report = &snapshot.report;
        let accent = self.desktop_accent();
        ui.add_space(9.);
        summary(ui, &snapshot, accent);
        ui.add_space(8.);
        if !snapshot.daily.is_empty() && report.total.seconds == 0 {
            ui.weak("Statistik harian dimulai sejak v0.27.0. Pilih Semua waktu untuk melihat data Wrapped sebelumnya.");
        }
        if report.total.seconds == 0 {
            ui.label("Belum ada waktu dengar yang tercatat pada periode ini.");
        } else if report.songs.is_empty() {
            ui.label("Peringkat akan muncul setelah pemutaran pertama tercatat.");
        } else {
            ui.add_space(10.);
            if ui.available_width() >= 720. && !report.artists.is_empty() {
                ui.columns(2, |cols| {
                    self.top_tracks(&mut cols[0], report, accent);
                    top_artists(&mut cols[1], report, accent);
                });
            } else {
                self.top_tracks(ui, report, accent);
                if !report.artists.is_empty() {
                    ui.add_space(12.);
                    top_artists(ui, report, accent);
                }
            }
        }
        ui.add_space(10.);
        ui.weak("Satu pemutaran dihitung setelah 30 detik atau separuh durasi untuk lagu di bawah satu menit.");
        self.wrapped.stats.cached = Some(snapshot);
    }

    fn top_tracks(&mut self, ui: &mut Ui, report: &Report, accent: Color32) {
        ui.label(RichText::new("Lagu teratas").size(19.).strong());
        for (index, &(id, total)) in report.songs.iter().enumerate() {
            let Some(track) = self.library.tracks.get(id) else {
                continue;
            };
            let (row, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 53.), Sense::click());
            if !ui.is_rect_visible(row) {
                continue;
            }
            ranking_row(ui, row, index, total, accent, response.hovered());
            let cover = Rect::from_center_size(row.left_center() + vec2(49., 0.), Vec2::splat(38.));
            let label = Rect::from_min_max(row.min + vec2(78., 7.), row.max - vec2(99., 7.));
            interface::line(
                ui,
                label,
                &track.title,
                15.,
                ui.visuals().strong_text_color(),
            );
            interface::line(
                ui,
                label.translate(vec2(0., 20.)),
                &track.artist,
                13.,
                ui.visuals().text_color(),
            );
            let name = track.title.clone();
            self.art(ui, cover, Some(stream::cover(&track.path)), &name);
            if response
                .on_hover_text(name)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.play_list(report.songs.iter().map(|(id, _)| *id).collect(), id);
                break;
            }
        }
    }
}

fn top_artists(ui: &mut Ui, report: &Report, accent: Color32) {
    ui.label(RichText::new("Artis teratas").size(19.).strong());
    let peak = report.artists[0].1.plays.max(1);
    for (index, (name, total)) in report.artists.iter().enumerate() {
        let (row, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 53.), Sense::hover());
        if !ui.is_rect_visible(row) {
            continue;
        }
        ranking_row(ui, row, index, *total, accent, response.hovered());
        let label = Rect::from_min_max(row.min + vec2(32., 9.), row.max - vec2(99., 13.));
        interface::line(ui, label, name, 15., ui.visuals().strong_text_color());
        let fill = Rect::from_min_size(
            label.left_bottom() - vec2(0., 6.),
            vec2(label.width().max(1.) * total.plays as f32 / peak as f32, 3.),
        );
        ui.painter().rect_filled(fill, 2., accent);
        response.on_hover_text(name);
    }
}

fn ranking_row(ui: &Ui, row: Rect, index: usize, total: Total, accent: Color32, hovered: bool) {
    let p = ui.painter();
    let panel = ui.visuals().panel_fill;
    p.rect_filled(
        row,
        10.,
        if hovered {
            panel.lerp_to_gamma(accent, 0.18)
        } else {
            panel.gamma_multiply(0.85)
        },
    );
    p.text(
        row.left_center() + vec2(15., 0.),
        Align2::CENTER_CENTER,
        (index + 1).to_string(),
        FontId::proportional(15.),
        accent,
    );
    p.text(
        row.right_center() - vec2(12., 10.),
        Align2::RIGHT_CENTER,
        format!("{} kali", total.plays),
        FontId::proportional(14.),
        ui.visuals().text_color(),
    );
    p.text(
        row.right_center() + vec2(-12., 10.),
        Align2::RIGHT_CENTER,
        duration_label(total.seconds),
        FontId::proportional(12.),
        ui.visuals().text_color(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let mut lib = Library {
            offline: true,
            discord: false,
            ..Default::default()
        };
        for (i, artist) in ["North", "South", "NORTH", "Unknown artist"]
            .into_iter()
            .enumerate()
        {
            lib.tracks.push(Track {
                path: format!("stats-{i}.wav").into(),
                title: format!("Track {i}"),
                artist: artist.into(),
                album: String::new(),
                seconds: 180.,
            });
        }
        lib
    }

    #[test]
    fn old_totals_are_preserved_but_not_assigned_to_days() {
        let lib = library();
        let mut history: Listening = serde_json::from_str(
            r#"{"2026":{"tracks":{"0":{"seconds":91,"plays":2}},"months":[0,0,0,0,0,0,0,0,0,0,0,91]}}"#
        ).unwrap();
        let date = Date::from_ordinal_date(2026, 365).unwrap();
        let recent = history.snapshot(&lib.tracks, Period::Month, date);
        assert_eq!(recent.report.total, Total::default());
        assert_eq!(recent.daily, vec![0; 30]);
        history.record(date, 0, 9, false);
        let after: Listening =
            serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
        let recent = after.snapshot(&lib.tracks, Period::Week, date);
        assert_eq!(
            recent.report.total,
            Total {
                seconds: 9,
                plays: 0
            }
        );
        assert!(recent.report.songs.is_empty());
        let all = after.snapshot(&lib.tracks, Period::All, date);
        assert_eq!(
            all.report.total,
            Total {
                seconds: 100,
                plays: 2
            }
        );
        assert_eq!(all.report.months[11], 100);
        assert_eq!(after.play_count(0), 2);
    }

    #[test]
    fn daily_aggregates_roll_over_without_losing_wrapped_history() {
        let mut lib = library();
        let date = Date::from_ordinal_date(2027, 3).unwrap();
        for days_ago in (0..45).rev() {
            let day = date - time::Duration::days(days_ago);
            lib.listening.record(day, 0, 30, true);
            lib.listening.record(day, 2, 10, false);
        }
        lib.listening.record(date, 1, 85, true);
        lib.listening.record(date, 3, 6, false);
        assert_eq!(
            lib.listening
                .0
                .values()
                .map(|y| y.days.len())
                .sum::<usize>(),
            30
        );
        let week = lib.listening.snapshot(&lib.tracks, Period::Week, date);
        assert_eq!(week.daily, vec![40, 40, 40, 40, 40, 40, 131]);
        assert_eq!(
            week.report.total,
            Total {
                seconds: 371,
                plays: 8
            }
        );
        assert_eq!((week.report.track_count, week.report.artist_count), (4, 2));
        assert_eq!(
            week.report.artists[0].1,
            Total {
                seconds: 280,
                plays: 7
            }
        );
        assert_eq!(
            week.report.songs[0],
            (
                0,
                Total {
                    seconds: 210,
                    plays: 7
                }
            )
        );
        let month = lib.listening.snapshot(&lib.tracks, Period::Month, date);
        assert_eq!(
            month.report.total,
            Total {
                seconds: 1291,
                plays: 31
            }
        );
        let all = lib.listening.snapshot(&lib.tracks, Period::All, date);
        assert_eq!(
            all.report.total,
            Total {
                seconds: 1891,
                plays: 46
            }
        );
        let next =
            lib.listening
                .snapshot(&lib.tracks, Period::Month, date + time::Duration::days(30));
        assert_eq!(next.report.total, Total::default());
        assert_eq!(lib.listening.play_count(0), 45);
    }

    #[test]
    fn checkpoint_restores_only_one_song_per_date_and_is_idempotent() {
        let mut lib = library();
        let date = Date::from_ordinal_date(2027, 1).unwrap();
        let previous = date.previous_day().unwrap();
        lib.listening.record(previous, 0, 15, false);
        lib.listening.record(previous, 1, 45, true);
        let mut restored: Listening =
            serde_json::from_slice(&serde_json::to_vec(&lib.listening).unwrap()).unwrap();
        lib.listening.record(previous, 0, 5, false);
        lib.listening.record(date, 0, 10, true);
        let json = serde_json::to_vec(&lib.listening.for_track(0)).unwrap();
        assert!(json.len() < 1024);
        for _ in 0..2 {
            let saved: Listening = serde_json::from_slice(&json).unwrap();
            assert!(saved.0.values().all(|year| year
                .days
                .values()
                .all(|rows| rows.len() == 1 && rows.contains_key(&0))));
            restored.restore_track(0, saved);
        }
        let week = restored.snapshot(&lib.tracks, Period::Week, date);
        assert_eq!(week.daily, vec![0, 0, 0, 0, 0, 65, 10]);
        assert_eq!(
            week.report.total,
            Total {
                seconds: 75,
                plays: 2
            }
        );
        assert_eq!(restored.play_count(1), 1);
    }

    #[test]
    fn dashboard_fits_compact_layout_and_releases_only_its_cache() {
        let mut app = App::from_library(library(), false, String::new());
        app.first = false;
        app.show_queue = true;
        app.page = Page::Library;
        app.tab = 6;
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let draw = |app: &mut App| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                    ..Default::default()
                },
                |ctx| app.render(ctx),
            )
        };
        draw(&mut app);
        assert!(app
            .wrapped
            .stats
            .cached
            .as_ref()
            .unwrap()
            .report
            .songs
            .is_empty());
        app.library
            .listening
            .record(local_date().date(), 0, 72, true);
        app.wrapped.release_statistics();
        for period in [Period::Week, Period::Month, Period::All] {
            app.wrapped.stats.period = period;
            app.wrapped.release_statistics();
            draw(&mut app);
            let output = draw(&mut app);
            for text in [
                "Waktu dengar",
                "Pemutaran",
                "Lagu unik",
                "Artis unik",
                "7 hari",
                "30 hari",
                "Semua waktu",
            ] {
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text()==text && s.clip_rect.expand(2.).contains_rect(t.visual_bounding_rect())
                )),"Missing or clipped {text}");
            }
            assert_eq!(
                app.wrapped
                    .stats
                    .cached
                    .as_ref()
                    .unwrap()
                    .report
                    .total
                    .seconds,
                72
            );
        }
        app.tab = 0;
        draw(&mut app);
        assert!(app.wrapped.stats.cached.is_none());
        assert_eq!(app.wrapped.stats.period, Period::All);
        assert_eq!(app.library.listening.play_count(0), 1);
    }
}
