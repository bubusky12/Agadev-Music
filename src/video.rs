//! A child WebView only exists while a classified YouTube video is visible.
//! Rodio stays loaded but paused while the embedded player owns the clock.
use super::*;
use serde::Deserialize;

#[derive(Default)]
pub(super) struct State {
    slot: Option<(usize, String, egui::Rect)>,
    player: Option<Player>,
    failed: Option<usize>,
    // Explicit choice for the current track. A new track always starts in Audio.
    requested: Option<usize>,
    lookup: Option<(String, mpsc::Receiver<Option<bool>>)>,
}

struct Player {
    track: usize,
    #[cfg(windows)]
    view: wry::WebView,
    bounds: [i32; 4],
    events: mpsc::Receiver<Event>,
    head: Option<(f32, bool)>,
    last: Instant,
    serial: u32,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum Event {
    Ready,
    Cinema {
        active: bool,
    },
    Motion,
    ToggleCinema,
    Progress {
        serial: u32,
        at: f32,
        playing: bool,
        volume: u8,
        muted: bool,
    },
    Ended {
        serial: u32,
    },
    Error,
}

impl Player {
    fn command(&mut self, command: serde_json::Value) {
        self.serial = self.serial.wrapping_add(1);
        #[cfg(windows)]
        if self
            .view
            .evaluate_script(&format!("control({}, {})", self.serial, command))
            .is_err()
        {
            self.last = Instant::now() - Duration::from_secs(30);
        }
    }
}

impl State {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn playhead(&self) -> Option<(f32, bool)> {
        self.player.as_ref()?.head
    }
    pub fn started(&self) -> bool {
        self.playhead().is_some()
    }
    pub fn cinema_mode(&self, enabled: bool) {
        #[cfg(windows)]
        if let Some(p) = self.player.as_ref() {
            // Resizing does not issue a playback command or change its serial.
            let _ = p.view.evaluate_script(&format!("cinemaMode({enabled})"));
            if !enabled {
                let _ = p.view.focus_parent();
            }
        }
    }
    pub fn toggle(&mut self) -> bool {
        let Some(p) = &mut self.player else {
            return false;
        };
        let Some((at, playing)) = p.head else {
            return false;
        };
        p.head = Some((at, !playing));
        p.command(serde_json::json!({"play": !playing}));
        true
    }
    pub fn seek(&mut self, at: f32) -> bool {
        let Some(p) = &mut self.player else {
            return false;
        };
        let Some((_, playing)) = p.head else {
            return false;
        };
        let at = at.max(0.);
        p.head = Some((at, playing));
        p.command(serde_json::json!({"seek": at, "play": playing}));
        true
    }
    pub fn volume(&mut self, muted: bool, volume: f32) {
        if let Some(p) = self.player.as_mut().filter(|p| p.head.is_some()) {
            p.command(serde_json::json!({"volume": (volume * 100.).round(), "muted": muted}));
        }
    }
    pub fn reserve(&mut self, track: usize, id: String, rect: egui::Rect, clip: egui::Rect) {
        // Native children are not clipped by egui scroll areas.
        if clip.expand(1.).contains_rect(rect) {
            self.slot = Some((track, id, rect));
        }
    }
}

impl App {
    pub(super) fn video_candidate(&mut self, track: usize, ctx: &egui::Context) -> Option<String> {
        if self.video.requested != Some(track)
            || !cfg!(windows)
            || self.library.offline
            || self.waiting.is_some()
            || self.reconnecting()
            || self.video.failed == Some(track)
            || self.resume.position_for(self.current).is_some()
            || !self
                .audio
                .as_ref()
                .is_some_and(|a| a.loaded() && !a.ended())
        {
            return None;
        }
        self.video_source(track, ctx)
    }

    pub(super) fn video_source(&mut self, track: usize, ctx: &egui::Context) -> Option<String> {
        if !cfg!(windows) || self.library.offline {
            return None;
        }
        let id = stream::id_ref(&self.library.tracks.get(track)?.path)?;
        if let Some(&video) = self.library.video_kinds.get(id) {
            return video.then(|| id.to_owned());
        }
        // Older libraries only have a YouTube ID. Ask for metadata once and
        // keep the cover unless the exact item is positively identified.
        if self.video.lookup.as_ref().is_none_or(|(key, _)| key != id) {
            let (tx, rx) = mpsc::channel();
            self.video.lookup = Some((id.to_owned(), rx));
            let id = id.to_owned();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(music::legacy_video_type(&id));
                ctx.request_repaint();
            });
        }
        None
    }

    pub(super) fn set_video_mode(&mut self, track: usize, enabled: bool) {
        if self.current != Some(track) {
            return;
        }
        if enabled {
            self.video.failed = None;
            self.video.requested = Some(track);
        } else {
            self.video.requested = None;
            self.return_to_audio(false);
        }
    }

    pub(super) fn video_mode_switch(&mut self, ui: &mut egui::Ui, track: usize) {
        let selected = self.video.requested == Some(track);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!selected, "Audio")
                .on_hover_text("Putar audio dengan sampul lagu")
                .clicked()
            {
                self.set_video_mode(track, false);
                ui.ctx().request_repaint();
            }
            if ui
                .selectable_label(selected, "Video")
                .on_hover_text("Tampilkan video YouTube. Pemutaran mengikuti posisi lagu.")
                .clicked()
            {
                self.set_video_mode(track, true);
                ui.ctx().request_repaint();
            }
        });
    }

    // Drop the WebView before restarting the native sink. Seeking an unloaded
    // range goes through the existing off-thread reconnect path.
    fn return_to_audio(&mut self, failed: bool) {
        let Some(player) = self.video.player.take() else {
            return;
        };
        let track = player.track;
        let head = player.head;
        drop(player);
        if self.current != Some(track) || self.waiting.is_some() {
            return;
        }
        if failed {
            self.video.requested = None;
            self.diagnostics.record(
                track,
                head.map_or_else(|| self.position(), |(at, _)| at),
                diagnostics::Event::VideoFailed,
            );
            self.video.failed = Some(track);
            self.status = "Video tidak tersedia di pemutar ini. Menggunakan audio.".into();
        }
        let Some((at, playing)) = head else { return };
        let can_seek = self.can_seek(at);
        if let Some(audio) = &mut self.audio {
            if (!can_seek || audio.seek(at).is_err()) && self.connection.is_some() {
                audio.stop();
                if let Some(c) = &mut self.connection {
                    c.interrupt(at);
                }
                if !playing {
                    self.toggle_reconnect();
                }
                return;
            }
            if audio.playing() != playing {
                audio.toggle();
            }
        }
    }

    pub(super) fn poll_video(&mut self, ctx: &egui::Context) {
        self.video.slot = None;
        if let Some((id, rx)) = &self.video.lookup {
            if let Ok(Some(is_video)) = rx.try_recv() {
                self.library.video_kinds.insert(id.clone(), is_video);
                self.video.lookup = None;
                self.save();
            }
        }
        if self.page != Page::NowPlaying
            || self.mini
            || self.island.is_some()
            || self.library.offline
            || self.video.requested != self.current
        {
            self.return_to_audio(false);
            self.video.failed = None;
            return;
        }
        while let Some(p) = &mut self.video.player {
            let event = match p.events.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) if p.last.elapsed() < Duration::from_secs(20) => {
                    ctx.request_repaint_after(Duration::from_secs(1));
                    break;
                }
                Err(_) => Event::Error,
            };
            match event {
                Event::Cinema { active } => self.set_cinema(ctx, active),
                Event::Motion => self.cinema_motion(ctx),
                Event::ToggleCinema
                    if self.library.keybinds.key(keybinds::Action::Cinema) == "F11" =>
                {
                    self.set_cinema(ctx, self.cinema.is_none());
                }
                Event::Ready if p.head.is_none() => {
                    let Some(audio) = self.audio.as_ref().filter(|a| a.playing()) else {
                        self.video.player = None;
                        break;
                    };
                    audio.toggle();
                    let at = audio.position();
                    p.head = Some((at, true));
                    p.last = Instant::now();
                    p.command(serde_json::json!({"start":at, "volume":(self.library.volume*100.).round(), "muted":self.muted}));
                    #[cfg(windows)]
                    if p.view.set_visible(true).is_err() {
                        self.return_to_audio(true);
                        break;
                    }
                }
                Event::Progress {
                    serial,
                    at,
                    playing,
                    volume,
                    muted,
                } if p.head.is_some()
                    && serial == p.serial
                    && (0.0..=604800.).contains(&at)
                    && volume <= 100 =>
                {
                    p.last = Instant::now();
                    p.head = Some((at, playing));
                    if self.muted != muted || (self.library.volume * 100.).round() as u8 != volume {
                        self.muted = muted;
                        self.library.volume = f32::from(volume) / 100.;
                        if let Some(audio) = &mut self.audio {
                            audio.volume(if muted { 0. } else { self.library.volume });
                        }
                    }
                }
                Event::Ended { serial } if p.head.is_some() && serial == p.serial => {
                    self.video.reset();
                    if let Some(audio) = &mut self.audio {
                        audio.stop();
                    }
                    self.next(true);
                    break;
                }
                Event::Error => {
                    self.return_to_audio(true);
                    break;
                }
                _ => {}
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn place_video(
        &mut self,
        ctx: &egui::Context,
        frame: &impl raw_window_handle::HasWindowHandle,
    ) {
        let Some((track, id, r)) = self.video.slot.take().filter(|(track, _, _)| {
            self.current == Some(*track)
                && self.video.requested == Some(*track)
                && self.page == Page::NowPlaying
                && !self.mini
                && self.island.is_none()
                && self.picker.is_none()
                && !self.library.offline
                && ctx.input(|i| !i.viewport().minimized.unwrap_or(false))
        }) else {
            self.return_to_audio(false);
            return;
        };
        let scale = ctx.pixels_per_point();
        let bounds = [r.left(), r.top(), r.width(), r.height()].map(|v| (v * scale).round() as i32);
        if let Some(p) = &mut self.video.player {
            if p.bounds != bounds {
                p.bounds = bounds;
                if p.view.set_bounds(windows::rect(bounds)).is_err() {
                    self.return_to_audio(true);
                }
            }
        } else if self.playing() {
            match windows::open(frame, track, &id, bounds, ctx) {
                Ok(p) => {
                    self.video.player = Some(p);
                    ctx.request_repaint_after(Duration::from_secs(1));
                }
                Err(_) => {
                    self.video.failed = Some(track);
                    self.video.requested = None;
                    self.status = "Pemutar video tidak dapat dibuka. Menggunakan audio.".into();
                }
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows};
    const PAGE: &str = "https://agadev.music.desktop/";

    pub(super) fn rect([x, y, w, h]: [i32; 4]) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(x, y).into(),
            size: wry::dpi::PhysicalSize::new(w as u32, h as u32).into(),
        }
    }

    pub(super) fn open(
        parent: &impl raw_window_handle::HasWindowHandle,
        track: usize,
        id: &str,
        bounds: [i32; 4],
        ctx: &egui::Context,
    ) -> Result<Player, String> {
        if !stream::video_id(id) {
            return Err("Invalid video ID".into());
        }
        let dir = Library::location()
            .and_then(|p| p.parent().map(|d| d.join("video-webview")))
            .ok_or("Missing application data directory")?;
        let mut profile = WebContext::new(Some(dir));
        let html = include_str!("video.html").replace("@VIDEO@", id);
        #[cfg(test)]
        let html = format!(
            "{}<script>{}</script></html>",
            html.split_once("<script src=").unwrap().0,
            include_str!("../tests/video_mock.js")
        );
        let (tx, events) = mpsc::sync_channel(16);
        let repaint = ctx.clone();
        let view = WebViewBuilder::new_with_web_context(&mut profile)
            .with_https_scheme(true)
            .with_initialization_script_for_main_only(include_str!("video_input.js"), false)
            .with_custom_protocol("agadev".into(), move |_, _| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .header("Cache-Control", "no-store")
                    .header("Referrer-Policy", "strict-origin-when-cross-origin")
                    .body(std::borrow::Cow::Owned(html.as_bytes().to_vec()))
                    .unwrap()
            })
            .with_navigation_handler(|url| url == PAGE)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |req| {
                if req.uri().to_string() == PAGE && req.body().len() < 512 {
                    if let Ok(ev) = serde_json::from_str(req.body()) {
                        let _ = tx.try_send(ev);
                        repaint.request_repaint();
                    }
                }
            })
            .with_bounds(rect(bounds))
            .with_focused(false)
            .with_visible(false)
            .with_autoplay(true)
            .with_background_color((0, 0, 0, 255))
            .with_devtools(false)
            .with_url("agadev://music.desktop/")
            .build_as_child(parent)
            .map_err(|e| e.to_string())?;
        Ok(Player {
            track,
            view,
            bounds,
            events,
            head: None,
            last: Instant::now(),
            serial: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_default_and_explicit_mode_switch_keep_track_and_queue() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.current = Some(0);
        app.queue = vec![0, 1];
        assert!(app.video.requested.is_none());
        let ctx = egui::Context::default();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.video_mode_switch(ui, 0));
                },
            )
        };
        let click = |app: &mut App, label: &str| {
            let out = draw(app, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                draw(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut app, "Video");
        assert_eq!(app.video.requested, Some(0));
        click(&mut app, "Audio");
        assert_eq!(app.video.requested, None);
        assert_eq!(app.current, Some(0));
        assert_eq!(app.queue, [0, 1]);
        app.set_video_mode(0, true);
        app.video.reset();
        assert_eq!(app.video.requested, None);
        app.current = Some(1);
        app.set_video_mode(0, true);
        assert_eq!(app.video.requested, None);
    }

    #[cfg(windows)]
    #[test]
    fn audio_items_do_not_offer_video_and_known_video_does_not_autostart() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        for (id, video) in [("testvideo01", true), ("testaudio01", false)] {
            app.library.tracks.push(Track {
                path: stream::path_for(id).unwrap(),
                title: id.into(),
                artist: String::new(),
                album: String::new(),
                seconds: 30.,
            });
            app.library.video_kinds.insert(id.into(), video);
        }
        assert!(app.video_source(1, &ctx).is_none());
        assert_eq!(app.video_source(0, &ctx).as_deref(), Some("testvideo01"));
        assert!(app.video_candidate(0, &ctx).is_none());
        assert!(app.video.player.is_none());
        app.library.offline = true;
        assert!(app.video_source(0, &ctx).is_none());
    }

    #[test]
    fn video_classification_survives_reopening_library() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let mut row = Item {
            id: "testvideo01".into(),
            title: "Video".into(),
            subtitle: String::new(),
            kind: Kind::Video,
            image: String::new(),
            shelf: String::new(),
        };
        let track = app.online_track(&row, "artist").unwrap();
        row.kind = Kind::Song;
        assert_eq!(app.online_track(&row, "artist"), Some(track));
        row.id = "testaudio01".into();
        app.online_track(&row, "artist").unwrap();
        let library: Library =
            serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
        assert!(library.video_kinds["testvideo01"]);
        assert!(!library.video_kinds["testaudio01"]);
        assert_eq!(library.tracks.len(), 2);
    }

    #[cfg(windows)]
    fn check_cinema(
        app: &mut App,
        ctx: &egui::Context,
        parent: &impl raw_window_handle::HasWindowHandle,
    ) {
        let serial = app.video.player.as_ref().unwrap().serial;
        let head = app.video.playhead();
        let frame = |app: &mut App, time: f64, key: Option<egui::Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(move |pressed| egui::Event::Key {
                        key,
                        pressed,
                        physical_key: Some(key),
                        modifiers: Default::default(),
                        repeat: false,
                    })
                })
                .collect();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1280., 720.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.handle_keybinds(ctx);
                    if !app.cinema_ui(ctx) {
                        let r = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480., 270.));
                        app.video.reserve(0, "testvideo01".into(), r, r);
                    }
                    app.place_video(ctx, parent);
                },
            );
            let p = app.video.player.as_ref().unwrap();
            assert_eq!(p.serial, serial);
            assert_eq!(app.video.playhead(), head);
            let command = out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .find_map(|c| {
                    if let egui::ViewportCommand::Fullscreen(full) = c {
                        Some(*full)
                    } else {
                        None
                    }
                });
            (p.bounds, command)
        };
        let (bounds, command) = frame(app, 1., Some(egui::Key::F11));
        assert_eq!(command, Some(true));
        assert!(bounds[1] > 0);
        for i in 0..15 {
            frame(app, 4. + i as f64 * 0.04, None);
        }
        assert_eq!(frame(app, 5., None).0, [0, 0, 1280, 720]);
        app.cinema_motion(ctx);
        for i in 0..15 {
            frame(app, 5.1 + i as f64 * 0.04, None);
        }
        assert!(frame(app, 6., None).0[1] > 0);
        assert_eq!(
            frame(app, 6.1, Some(egui::Key::Escape)),
            ([0, 0, 480, 270], Some(false))
        );
        assert!(app.cinema.is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real WebView2 with offline JS player and muted synthetic audio"]
    fn child_player_handoff_and_fallback() {
        use tao::{
            event_loop::{ControlFlow, EventLoopBuilder},
            platform::{run_return::EventLoopExtRunReturn, windows::EventLoopBuilderExtWindows},
            window::WindowBuilder,
        };
        let mut events = EventLoopBuilder::new().with_any_thread(true).build();
        let parent = WindowBuilder::new()
            .with_visible(false)
            .build(&events)
            .unwrap();
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.discord = false;
        app.muted = true;
        app.page = Page::NowPlaying;
        app.current = Some(0);
        let id = "testvideo01";
        app.library.tracks.push(Track {
            path: stream::path_for(id).unwrap(),
            title: "Test".into(),
            artist: String::new(),
            album: String::new(),
            seconds: 30.,
        });
        app.library.video_kinds.insert(id.into(), true);
        let audio = app.ensure_audio().unwrap();
        audio
            .load(
                &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a"),
                30.,
                0.,
            )
            .unwrap();
        audio.seek(3.).unwrap();
        assert!(app.video_candidate(0, &ctx).is_none());
        assert_eq!(app.video_source(0, &ctx).as_deref(), Some(id));
        app.set_video_mode(0, true);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480., 270.));
        let mut stage = 0;
        let deadline = Instant::now() + Duration::from_secs(18);
        events.run_return(|_, _, flow| {
            *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(30));
            app.poll_video(&ctx);
            if let Some(video) = app.video_candidate(0, &ctx) {
                app.video.reserve(0, video, rect, rect);
            }
            app.place_video(&ctx, &parent);
            match stage {
                0 if app.video.started() => {
                    assert!(!app.audio.as_ref().unwrap().playing());
                    assert!(app.position() >= 2.9 && app.playing());
                    app.seek(14.);
                    app.toggle_play();
                    stage = 1;
                }
                1 if (app.position() - 14.25).abs() < 0.01 && !app.playing() => {
                    check_cinema(&mut app, &ctx, &parent);
                    app.set_video_mode(0, false);
                    stage = 2;
                }
                2 if !app.video.started() => {
                    assert!(!app.playing());
                    assert!((app.position() - 14.25).abs() < 0.15);
                    app.toggle_play();
                    app.set_video_mode(0, true);
                    stage = 3;
                }
                3 if app.video.started() => {
                    app.video
                        .player
                        .as_ref()
                        .unwrap()
                        .view
                        .evaluate_script("dispatchEvent(new KeyboardEvent('keydown',{key:'F11'}))")
                        .unwrap();
                    stage = 6;
                }
                6 if app.cinema.is_some() => {
                    app.video
                        .player
                        .as_ref()
                        .unwrap()
                        .view
                        .evaluate_script(
                            "dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))",
                        )
                        .unwrap();
                    stage = 7;
                }
                7 if app.cinema.is_none() => {
                    app.video
                        .player
                        .as_ref()
                        .unwrap()
                        .view
                        .evaluate_script("fail()")
                        .unwrap();
                    stage = 4;
                }
                4 if app.video.failed.is_some() => {
                    stage = 5;
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            }
            if Instant::now() > deadline {
                *flow = ControlFlow::Exit;
            }
        });
        assert_eq!(stage, 5, "{}", app.status);
        assert!(app.audio.as_ref().unwrap().playing() && app.video.player.is_none());
        assert!(app.position() >= 14.);
        assert_eq!(app.current, Some(0));
    }
}
