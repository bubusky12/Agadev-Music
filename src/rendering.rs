//! Schedule visual work independently of the player's sample clock. Inputs
//! and completed background jobs can always wake egui sooner.
use super::*;

pub(super) const ANIMATION: Duration = Duration::from_nanos(1_000_000_000 / 60);
pub(super) const MOTION: Duration = Duration::from_nanos(1_000_000_000 / 30);
const PROGRESS: Duration = Duration::from_millis(100);
const MINIMIZED: Duration = Duration::from_millis(200);

pub(super) fn after(ctx: &egui::Context, delay: Duration) {
    // egui 0.31 subtracts predicted_dt from the requested delay. Compensate
    // once so 30 Hz doesn't become a continuous redraw on a 60 Hz screen.
    let predicted = ctx.input(|i| Duration::try_from_secs_f32(i.predicted_dt).unwrap_or_default());
    ctx.request_repaint_after(delay.saturating_add(predicted));
}

// Only decorative animations use this floor. Network timeouts, audio,
// session saves and keyboard handling always use their exact deadlines.
pub(super) fn set_visual_floor(ctx: &egui::Context, delay: Duration) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("visual-floor"), delay));
}
pub(super) fn visual_after(ctx: &egui::Context, delay: Duration) {
    let floor = ctx
        .data(|data| data.get_temp::<Duration>(egui::Id::new("visual-floor")))
        .unwrap_or_default();
    after(ctx, delay.max(floor));
}

// The built-in spinner requests a full-rate redraw even during long waits.
pub(super) fn spinner(ui: &mut egui::Ui) {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::ProgressIndicator));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let time = ui.input(|i| i.time) as f32;
    let start = time * std::f32::consts::TAU;
    let arc = 3.4 + 1.4 * (time * 3.).sin();
    let points = (0..=24)
        .map(|n| {
            let angle = start + arc * n as f32 / 24.;
            rect.center() + Vec2::angled(angle) * (side / 2. - 2.)
        })
        .collect();
    ui.painter().add(egui::Shape::line(
        points,
        Stroke::new(3_f32, ui.visuals().strong_text_color()),
    ));
    visual_after(ui.ctx(), MOTION);
}

impl App {
    fn playback_interval(&self, minimized: bool, pos: f32, duration: f32) -> Duration {
        // The two sinks' gains are advanced in Audio::tick, even when hidden.
        // Check imminent transport boundaries before considering the view.
        let left = duration - pos;
        let fade = self.library.crossfade.min(duration / 2.);
        if self.audio.as_ref().is_some_and(Audio::crossfading)
            || self.b.is_some_and(|b| b - pos <= 0.35)
            || (duration > 0. && (-0.5..=0.35).contains(&left))
            || (fade > 0.
                && self.b.is_none()
                && self.repeat != Repeat::One
                && !self.failed_fade
                && (0.0..=0.35).contains(&(left - fade)))
        {
            return ANIMATION;
        }
        if minimized {
            // With no reliable duration, keep checking for a natural EOF.
            return if left > 0. {
                MINIMIZED
            } else {
                Duration::from_millis(50)
            };
        }
        if let Some(island) = &self.island {
            island.playback_interval
        } else {
            let usual = if !self.mini && self.page == Page::NowPlaying {
                MOTION
            } else {
                PROGRESS
            };
            if self.mini
                || left <= 0.
                || !duration.is_finite()
                || (self.performance.fps_v2_active()
                    && self.page == Page::NowPlaying
                    && self.sync.is_some())
            {
                usual
            } else {
                self.performance.desktop_interval(usual)
            }
        }
    }

    // Use the same offset-adjusted position the lyrics view is drawing.
    // A line may start before the next ambient frame. Never spin on a
    // quantized playhead, and don't schedule any lyric ticks while paused.
    pub(super) fn schedule_lyric_cue(&self, ctx: &egui::Context, pos: f32) {
        if !self.performance.fps_v2_active() || !self.playing() || self.reconnecting() {
            return;
        }
        let next = self.active_lyric(pos).map_or(0, |i| i + 1);
        if let Some(cue) = self.lyrics.get(next).and_then(|l| l.seconds) {
            if let Ok(wait) = Duration::try_from_secs_f32(cue - pos) {
                after(ctx, wait.max(ANIMATION));
            }
        }
    }

    pub(super) fn schedule_render(&self, ctx: &egui::Context, minimized: bool) {
        if let Some(until) = self.sleep {
            let remaining = until.saturating_duration_since(Instant::now());
            after(ctx, remaining.min(Duration::from_secs(1)));
        }
        if self.reconnecting() {
            // Reconnect schedules its exact retry and wakes on completion.
            // A seek can also be initiated by a click after poll_reconnect.
            if self.retry_active() == Some(true) {
                after(ctx, PROGRESS);
            }
            return;
        }
        if self.playing() && self.cinema.is_none() {
            after(
                ctx,
                self.playback_interval(minimized, self.position(), self.duration()),
            );
        } else if self.audio.as_ref().is_some_and(Audio::ended) && self.waiting.is_none() {
            // The sink can finish between poll() and this end-of-frame check.
            ctx.request_repaint();
        }
        // WebView2 supplies its own progress events. Downloads, catalog,
        // sign-in, folder scans and media keys also wake the UI directly.
        // Catch a disconnected worker even if it failed before that callback.
        if self.pending.is_some()
            || self.web_login.is_some()
            || self.folder_scan.is_some()
            || !self.downloads.is_empty()
        {
            after(ctx, Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut lib = Library::default();
        lib.offline = true;
        lib.discord = false;
        let mut app = App::from_library(lib, false, String::new());
        app.first = false;
        app.muted = true;
        app
    }

    #[test]
    fn frame_intervals_respect_transport_boundaries() {
        let mut app = app();
        let ctx = egui::Context::default();
        assert_eq!(app.playback_interval(false, 12., 180.), PROGRESS);
        app.page = Page::NowPlaying;
        assert_eq!(app.playback_interval(false, 12., 180.), MOTION);
        assert_eq!(app.playback_interval(true, 12., 180.), MINIMIZED);
        app.page = Page::Home;
        app.enter_island(&ctx);
        assert_eq!(app.playback_interval(false, 12., 180.), MOTION);
        app.island.as_mut().unwrap().playback_interval = Duration::from_millis(50);
        assert_eq!(
            app.playback_interval(false, 12., 180.),
            Duration::from_millis(50)
        );
        assert_eq!(app.playback_interval(true, 12., 180.), MINIMIZED);
        assert_eq!(app.playback_interval(false, 179.9, 180.), ANIMATION);
        app.b = Some(40.);
        assert_eq!(app.playback_interval(false, 39.9, 180.), ANIMATION);
        app.b = None;
        app.leave_island(&ctx);
        assert_eq!(app.playback_interval(true, 179.9, 180.), ANIMATION);
        app.library.crossfade = 8.;
        assert_eq!(app.playback_interval(true, 171.8, 180.), ANIMATION);
        app.a = Some(1.);
        app.b = Some(40.);
        assert_eq!(app.playback_interval(true, 39.9, 180.), ANIMATION);
        assert!(app.playback_interval(true, 45., 0.) < MINIMIZED);
    }

    #[test]
    fn adaptive_redraw_preserves_audio_deadlines() {
        let mut a = app();
        let ctx = egui::Context::default();
        a.library.performance = serde_json::from_str(r#"{"adaptive":true}"#).unwrap();
        let _ = ctx.run(
            egui::RawInput {
                focused: false,
                ..Default::default()
            },
            |ctx| a.update_performance(ctx),
        );
        assert_eq!(
            a.playback_interval(false, 12., 180.),
            Duration::from_millis(125)
        );
        assert_eq!(a.playback_interval(false, 179.9, 180.), ANIMATION);
        a.library.crossfade = 4.;
        assert_eq!(a.playback_interval(false, 175.9, 180.), ANIMATION);
        a.b = Some(14.);
        assert_eq!(a.playback_interval(false, 13.9, 180.), ANIMATION);
    }

    #[test]
    fn v2_ambient_limits_preserve_transport_and_lyric_motion() {
        let mut app = app();
        app.library.liquid_glass = true;
        app.library.glass_version = crate::interface::liquid::GlassVersion::V2;
        let ctx = egui::Context::default();
        app.page = Page::NowPlaying;
        let frame = |app: &mut App, time, focused| {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    focused,
                    ..Default::default()
                },
                |ctx| {
                    app.update_performance(ctx);
                    visual_after(ctx, ANIMATION);
                },
            );
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        frame(&mut app, 0., true);
        frame(&mut app, 1., true);
        assert_eq!(frame(&mut app, 2., true), ANIMATION);
        assert_eq!(
            app.playback_interval(false, 12., 180.),
            Duration::from_nanos(1_000_000_000 / 15)
        );
        assert_eq!(frame(&mut app, 3., false), Duration::from_millis(200));
        assert_eq!(
            app.playback_interval(false, 12., 180.),
            Duration::from_millis(200)
        );
        assert_eq!(app.playback_interval(false, 12., 0.), MOTION);
        assert_eq!(app.playback_interval(false, 179.9, 180.), ANIMATION);
        app.library.crossfade = 3.;
        assert_eq!(app.playback_interval(false, 176.85, 180.), ANIMATION);
        app.b = Some(40.);
        assert_eq!(app.playback_interval(false, 39.85, 180.), ANIMATION);
        app.b = None;
        app.enter_island(&ctx);
        frame(&mut app, 4., false);
        assert_eq!(app.playback_interval(false, 12., 180.), MOTION);
        assert!(!app.performance.fps_v2_active());
    }

    #[test]
    fn repaint_delay_survives_refresh_rate_changes_and_idle_can_sleep() {
        let app = app();
        let ctx = egui::Context::default();
        for hz in [60., 90., 144.] {
            for interval in [MOTION, ANIMATION, PROGRESS, MINIMIZED] {
                let input = egui::RawInput {
                    predicted_dt: 1. / hz,
                    ..Default::default()
                };
                let mut delay = Duration::ZERO;
                for _ in 0..4 {
                    let output = ctx.run(input.clone(), |ctx| after(ctx, interval));
                    delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                }
                assert_eq!(delay, interval);
            }
        }
        let output = ctx.run(Default::default(), |ctx| app.schedule_render(ctx, false));
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            Duration::MAX
        );
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn v2_home_indicator_and_lyric_deadlines_with_audio() {
        let mut app = app();
        app.library.liquid_glass = true;
        app.library.glass_version = crate::interface::liquid::GlassVersion::V2;
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
        app.library.tracks.push(Track {
            path: path.clone(),
            title: "Test track".into(),
            artist: "Test".into(),
            album: String::new(),
            seconds: 30.,
        });
        app.current = Some(0);
        app.library.history.push(0);
        app.queue = vec![0];
        app.ensure_audio().unwrap().load(&path, 30., 0.).unwrap();
        app.page = Page::Home;
        let frame = |app: &mut App, time, focused| {
            let mut result = Duration::ZERO;
            for n in 0..6 {
                let output = ctx.run(
                    egui::RawInput {
                        time: Some(time + n as f64 / 60.),
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1280., 800.),
                        )),
                        focused,
                        ..Default::default()
                    },
                    |ctx| app.render(ctx),
                );
                result = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            result
        };
        let active = frame(&mut app, 0., true);
        let idle = frame(&mut app, 2., true);
        let background = frame(&mut app, 3., false);
        let focused = frame(&mut app, 4., true);
        eprintln!("V2 Home repaint delays: {active:?}, {idle:?}, {background:?}, {focused:?}");
        assert_eq!(active, MOTION);
        assert_eq!(idle, Duration::from_nanos(1_000_000_000 / 15));
        assert_eq!(background, Duration::from_millis(200));
        assert_eq!(focused, MOTION);
        app.lyrics
            .replace(model::parse_lyrics("[00:02.00]first\n[00:04.00]second"));
        let cue = |app: &App, pos| {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(5.),
                    ..Default::default()
                },
                |ctx| {
                    app.schedule_lyric_cue(ctx, pos);
                    after(ctx, PROGRESS);
                },
            );
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        assert_eq!(cue(&app, 1.96875), Duration::from_micros(31250));
        assert_eq!(cue(&app, 3.999), ANIMATION);
        assert_eq!(cue(&app, 4.), PROGRESS);
        app.audio.as_mut().unwrap().toggle();
        assert_eq!(cue(&app, 1.999), PROGRESS);
        assert!(frame(&mut app, 7., true) >= Duration::from_secs(1));
        app.audio.as_mut().unwrap().stop();
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn minimized_window_keeps_audio_progress_crossfade_and_sleep_timer() {
        let mut app = app();
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
        app.library.tracks.push(Track {
            path: path.clone(),
            title: "Synthetic clip".into(),
            artist: "Test".into(),
            album: String::new(),
            seconds: 30.,
        });
        app.current = Some(0);
        app.queue = vec![0];
        app.ensure_audio().unwrap().load(&path, 30., 0.).unwrap();
        let frame = |app: &mut App, minimized: bool| {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .minimized = Some(minimized);
            ctx.run(input, |ctx| app.render(ctx))
        };
        let before = app.position();
        for _ in 0..4 {
            let output = frame(&mut app, true);
            assert!(!output
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Text(_))));
        }
        let output = frame(&mut app, true);
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            MINIMIZED
        );
        std::thread::sleep(MINIMIZED);
        frame(&mut app, true);
        assert!(app.playing() && app.position() > before);
        let audio = app.audio.as_mut().unwrap();
        audio.fade = 3.;
        audio.load(&path, 30., 0.).unwrap();
        assert_eq!(app.playback_interval(true, 0., 30.), ANIMATION);
        app.sleep = Some(Instant::now());
        frame(&mut app, true);
        assert!(!app.playing() && app.sleep.is_none());
        assert!(frame(&mut app, false)
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::Text(_))));
        assert_eq!((app.current, app.queue.as_slice()), (Some(0), &[0][..]));
        app.audio.as_mut().unwrap().stop();
    }
}
