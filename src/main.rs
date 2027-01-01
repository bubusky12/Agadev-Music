#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod align;
mod art;
mod artist_mix;
mod audio;
mod autoplay;
mod brand;
mod catalog;
mod cinema;
mod cover_store;
mod daily_mix;
mod devices;
mod diagnostics;
mod discord;
mod eq;
mod fonts;
mod for_you;
mod for_you_rank;
mod gapless;
mod home;
mod home_layout;
mod interface;
mod island;
mod island_theme;
mod keybinds;
mod lazy_queue;
mod library_index;
mod link;
mod login_window;
mod lyric_view;
mod lyrics;
mod media;
mod metadata_cache;
mod model;
mod mp4;
mod music;
mod network;
mod normalization;
mod pcm;
mod performance;
mod playlist_folders;
mod playlist_sidebar;
mod queue;
mod queue_history;
mod queue_panel;
mod reconnect;
mod remote;
mod rendering;
mod resume;
mod romanized;
mod shuffle;
mod stream;
mod tap_sync;
mod transitions;
mod updater;
mod video;
mod web;
mod wrapped;

use audio::Audio;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2,
};
use model::{clock, Library, Lyric, Playlist, Session, Track};
use music::{Item, Kind, Request};
use queue_history::Tab as QueueTab;
use std::time::Instant;
use std::{path::PathBuf, sync::mpsc, time::Duration};

const OFFLINE_STATUS: &str = "Offline mode is enabled in Settings.";
const ACCENTS: [Color32; 5] = [
    Color32::from_rgb(110, 224, 190),
    Color32::from_rgb(155, 169, 255),
    Color32::from_rgb(244, 174, 113),
    Color32::from_rgb(241, 147, 177),
    Color32::from_rgb(134, 204, 249),
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Catalog,
    Explore,
    Sound,
    Library,
    Favorites,
    History,
    Playlist(usize),
    NowPlaying,
    Settings,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Repeat {
    #[default]
    Off,
    All,
    One,
}
impl Repeat {
    fn advance(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

struct App {
    performance: performance::State,
    transitions: transitions::State,
    playlist_folders_ui: playlist_folders::State,
    brand: brand::State,
    cinema: Option<cinema::Cinema>,
    video: video::State,
    resume: resume::Resume,
    connection: Option<reconnect::Connection>,
    media: media::Controls,
    island: Option<island::Island>,
    restoring: Option<island::Restore>,
    discord: discord::State,
    web_login: Option<mpsc::Receiver<Result<(), String>>>,
    /// When the waiting song was asked for, and how the last one was started.
    asked: Instant,
    fallback: String,
    last_playback: String,
    diagnostics: diagnostics::Log,
    buffers: std::collections::HashMap<String, std::sync::Arc<remote::Shared>>,
    sync: Option<tap_sync::Session>,
    lyric_scroll: lyric_view::Scroll,
    romanized: romanized::State,
    wrapped: wrapped::State,
    smart_lists: interface::smart_playlists::State,
    lyrics_online: lyrics::State,
    downloads: std::collections::HashMap<String, stream::Job>,
    failed: std::collections::HashSet<String>,
    waiting: Option<usize>,
    repaint: Option<egui::Context>,
    picker: Option<link::Picker>,
    folder_scan: Option<mpsc::Receiver<(Vec<Track>, usize, bool)>>,
    library: Library,
    saving: bool,
    page: Page,
    audio: Option<Audio>,
    devices: devices::State,
    current: Option<usize>,
    queue: Vec<usize>,
    autoplay: Option<autoplay::Plan>,
    manual_count: usize,
    cursor: usize,
    shuffle: bool,
    repeat: Repeat,
    lyrics: lyric_view::Lines,
    lyric_index: Option<usize>,
    show_queue: bool,
    queue_tab: QueueTab,
    filter: String,
    playlist_name: String,
    youtube_lists: playlist_sidebar::Lists,
    status: String,
    api_key: String,
    art: art::Cache,
    network: network::State,
    updater: updater::State,
    art_view: Option<(Page, Option<usize>, bool)>,
    background: home::Background,
    glass_background: home::Background,
    recording: Option<keybinds::Recording>,
    fonts: fonts::Fallbacks,
    desktop_texture_limit: Option<usize>,
    back: Vec<(Page, Option<Request>)>,
    forward: Vec<(Page, Option<Request>)>,
    route: Option<Request>,
    mini: bool,
    sleep: Option<Instant>,
    a: Option<f32>,
    b: Option<f32>,
    before_shuffle: Option<Vec<usize>>,
    tab: usize,
    muted: bool,
    volume_slider: Option<egui::Id>,
    volume_keys_until: Option<Instant>,
    failed_fade: bool,
    focus_search: bool,
    search: interface::live_search::State,
    first: bool,
    query: String,
    // A frame may start playback or navigate while it still holds the old list.
    results: std::sync::Arc<[Item]>,
    local_index: link::LocalIndex,
    library_index: library_index::Index,
    home_rows: Option<interface::HomeRows>,
    home_custom: interface::home_custom::State,
    for_you: Option<for_you::Mix>,
    discovery: interface::discovery::State,
    list_cache: interface::ListCache,
    pending: Option<mpsc::Receiver<metadata_cache::Reply>>,
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>, brand: brand::State) -> Self {
        let (library, saving, status) = match Library::load() {
            Ok(l) => (l, true, String::new()),
            // A damaged library may have sharing disabled. Don't assume consent.
            Err(e) => (
                Library {
                    discord: false,
                    ..Default::default()
                },
                false,
                e,
            ),
        };
        let mut app = Self::from_library(library, saving, status);
        app.brand = brand;
        if std::env::args_os().any(|v| v == "--offline") {
            app.library.offline = true;
        }
        app.theme(&cc.egui_ctx);
        cc.egui_ctx
            .options_mut(|options| options.preload_font_glyphs = false);
        app.media.connect(cc);
        app
    }
    fn from_library(library: Library, saving: bool, status: String) -> Self {
        stream::set_store(library.cache_dir.as_deref());
        let mut app = Self {
            performance: Default::default(),
            transitions: Default::default(),
            playlist_folders_ui: Default::default(),
            brand: Default::default(),
            cinema: None,
            video: Default::default(),
            resume: resume::Resume::new(saving),
            connection: None,
            background: Default::default(),
            glass_background: Default::default(),
            recording: None,
            media: Default::default(),
            island: None,
            restoring: None,
            discord: Default::default(),
            web_login: None,
            asked: Instant::now(),
            fallback: String::new(),
            last_playback: String::new(),
            diagnostics: Default::default(),
            buffers: Default::default(),
            sync: None,
            lyric_scroll: Default::default(),
            romanized: Default::default(),
            wrapped: Default::default(),
            smart_lists: Default::default(),
            lyrics_online: Default::default(),
            downloads: Default::default(),
            failed: Default::default(),
            waiting: None,
            repaint: None,
            picker: None,
            folder_scan: None,
            library,
            saving,
            page: Page::Home,
            audio: None,
            devices: Default::default(),
            current: None,
            queue: vec![],
            autoplay: None,
            manual_count: 0,
            cursor: 0,
            shuffle: false,
            repeat: Repeat::Off,
            lyrics: Default::default(),
            lyric_index: None,
            show_queue: false,
            queue_tab: QueueTab::Current,
            filter: String::new(),
            playlist_name: String::new(),
            youtube_lists: Default::default(),
            status,
            api_key: std::env::var("AGADEV_YOUTUBE_API_KEY")
                .or_else(|_| std::env::var("NOCTURNE_YOUTUBE_API_KEY"))
                .unwrap_or_default(),
            art: Default::default(),
            network: Default::default(),
            updater: Default::default(),
            art_view: None,
            fonts: Default::default(),
            desktop_texture_limit: None,
            back: vec![],
            forward: vec![],
            route: None,
            mini: false,
            sleep: None,
            a: None,
            b: None,
            before_shuffle: None,
            tab: 0,
            muted: false,
            volume_slider: None,
            volume_keys_until: None,
            failed_fade: false,
            focus_search: false,
            search: Default::default(),
            first: true,
            query: String::new(),
            results: Default::default(),
            local_index: Default::default(),
            library_index: Default::default(),
            home_rows: None,
            home_custom: Default::default(),
            for_you: None,
            discovery: Default::default(),
            list_cache: Default::default(),
            pending: None,
        };
        app.configure_network_cache();
        app.restore_session();
        app
    }
    fn accent(&self) -> Color32 {
        ACCENTS[self.library.accent % ACCENTS.len()]
    }
    fn theme(&self, ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style.visuals = if self.library.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let (background, panel, widget, hover, fg) = if self.library.light {
            (
                Color32::from_rgb(244, 247, 245),
                Color32::from_rgb(250, 252, 251),
                Color32::from_rgb(226, 233, 230),
                Color32::from_rgb(211, 225, 218),
                Color32::from_rgb(23, 44, 36),
            )
        } else {
            (
                Color32::from_rgb(22, 24, 30),
                Color32::from_rgb(30, 32, 39),
                Color32::from_rgb(45, 48, 57),
                Color32::from_rgb(62, 65, 76),
                Color32::from_rgb(230, 240, 238),
            )
        };
        style.visuals.panel_fill = panel;
        style.visuals.window_fill = panel;
        style.visuals.extreme_bg_color = background;
        style.visuals.faint_bg_color = widget;
        style.visuals.widgets.inactive.fg_stroke.color = fg;
        style.visuals.widgets.noninteractive.fg_stroke.color = fg;
        style.visuals.widgets.inactive.weak_bg_fill = widget;
        style.visuals.widgets.hovered.weak_bg_fill = hover;
        style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
        style.visuals.widgets.inactive.corner_radius = 8.into();
        style.visuals.widgets.hovered.corner_radius = 8.into();
        style.visuals.widgets.inactive.bg_fill = widget;
        style.visuals.widgets.hovered.bg_fill = hover;
        style.visuals.widgets.active.bg_fill = hover;
        style.visuals.selection.bg_fill = self.accent().gamma_multiply(0.38);
        style.visuals.selection.stroke = Stroke::new(1.0_f32, self.accent());
        style.spacing.item_spacing = Vec2::new(9.0, 9.0);
        style.spacing.button_padding = Vec2::new(11.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, FontId::proportional(24.0));
        ctx.set_style(style);
        self.fonts.install(ctx);
    }
    fn save(&mut self) {
        self.library_index.clear_search();
        self.home_rows = None;
        self.list_cache = Default::default();
        self.smart_lists.invalidate();
        self.request_library_save();
    }
    fn clear_catalog(&mut self) {
        self.route = None;
        self.pending = None;
        self.results = Default::default();
        self.for_you = None;
        self.discovery.leave();
    }
    fn open_page(&mut self, p: Page) {
        self.search.close();
        self.art_view = None;
        if self.page != p || self.route.is_some() {
            if self.back.len() >= 40 {
                self.back.remove(0);
            }
            self.back.push((self.page, self.route.clone()));
            self.forward.clear();
        }
        self.clear_catalog();
        self.page = p;
        self.filter.clear();
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        let mut skipped = 0;
        for path in paths {
            match Track::read(path) {
                Ok(t) => {
                    if self.library.add(t) {
                        added += 1;
                    } else {
                        skipped += 1;
                    }
                }
                Err(_) => skipped += 1,
            }
        }
        self.status = format!(
            "Imported {added} track(s); skipped {skipped} duplicates or unsupported files."
        );
        self.save();
    }
    fn pick_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                "Audio files",
                &[
                    "mp3", "flac", "wav", "ogg", "m4a", "aac", "mp4", "aiff", "alac",
                ],
            )
            .pick_files()
        {
            self.import(paths);
        }
    }
    fn pick_folder(&mut self, ctx: &egui::Context) {
        if self.folder_scan.is_some() {
            return;
        }
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let (tx, rx) = mpsc::channel();
            self.folder_scan = Some(rx);
            self.status = "Scanning selected music folder...".into();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(model::scan_folder(folder));
                ctx.request_repaint();
            });
        }
    }
    fn poll_folder(&mut self) {
        let Some(rx) = &self.folder_scan else {
            return;
        };
        match rx.try_recv() {
            Ok((tracks, mut skipped, limited)) => {
                let mut added = 0;
                let mut known: std::collections::HashSet<PathBuf> =
                    self.library.tracks.iter().map(|t| t.path.clone()).collect();
                for track in tracks {
                    if known.insert(track.path.clone()) {
                        self.library.tracks.push(track);
                        added += 1;
                    } else {
                        skipped += 1;
                    }
                }
                self.folder_scan = None;
                self.status = format!(
                    "Imported {added} tracks; skipped {skipped}{}.",
                    if limited { " (scan limit reached)" } else { "" }
                );
                self.save();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.folder_scan = None;
                self.status = "Folder scan failed.".into();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    fn ensure_audio(&mut self) -> Result<&mut Audio, String> {
        if self.audio.is_none() {
            self.open_output()?;
        }
        Ok(self.audio.as_mut().unwrap())
    }
    fn play_id(&mut self, id: usize) -> bool {
        if self.resume_interrupted(id) {
            return true;
        }
        let Some(track) = self.library.tracks.get(id).cloned() else {
            return false;
        };
        if let Some(video) = stream::id_of(&track.path) {
            if !self.ready(id) {
                return self.fetch_then_play(id, video);
            }
        }
        self.waiting = None;
        self.video.reset();
        let volume = if self.muted { 0. } else { self.library.volume };
        let gains = self.library.gains;
        let file = stream::real(&track.path);
        // A cached file wins; otherwise the song is playing straight from the network.
        if self.library.stream && stream::id_of(&track.path).is_some() && file.is_file() {
            self.last_playback = "Diputar dari file cache yang sudah tersimpan sebelumnya.".into();
        }
        let video = stream::id_of(&track.path);
        let memory = video
            .as_ref()
            .filter(|_| !file.is_file())
            .and_then(|v| self.buffers.get(v))
            .map(remote::Shared::replay_window);
        let mut connection = None;
        let audio = match self.ensure_audio() {
            Ok(audio) => audio,
            Err(e) => {
                // A missing output device does not invalidate a cached track.
                self.status = e;
                return false;
            }
        };
        let loaded = (|| {
            audio.eq.set(gains);
            match &memory {
                Some(shared) => {
                    let source = remote::playback(shared, 0.)?;
                    connection = Some(reconnect::Connection::new(
                        id,
                        video.clone().unwrap(),
                        &source,
                    ));
                    audio.load_source(Box::new(source), track.seconds, volume)
                }
                None => audio.load(&file, track.seconds, volume),
            }
        })();
        match loaded {
            Ok(()) => {
                if let (Some(video), Some(buffer)) = (&video, memory) {
                    self.buffers.insert(video.clone(), buffer);
                }
                self.track_started(id, connection, &file, video.as_deref());
                true
            }
            Err(e) => {
                // A damaged cached song is downloaded again on the next try.
                if memory.is_some() {
                    self.diagnostics
                        .record(id, 0., diagnostics::Event::StartupFailed);
                }
                if let Some(video) = &video {
                    let _ = std::fs::remove_file(&file);
                    self.buffers.remove(video);
                }
                self.status = e;
                false
            }
        }
    }
    fn track_started(
        &mut self,
        id: usize,
        connection: Option<reconnect::Connection>,
        file: &std::path::Path,
        video: Option<&str>,
    ) {
        self.autoplay = None;
        self.current = Some(id);
        self.connection = connection;
        self.apply_resume(id);
        self.a = None;
        self.b = None;
        self.failed_fade = false;
        self.keep_buffers(video);
        self.lyrics.replace(model::local_lyrics(file));
        self.lyric_index = None;
        self.request_lyrics();
        self.library.record(id);
        self.status.clear();
        self.save();
    }
    fn toggle_play(&mut self) {
        if self.video.toggle() {
            return;
        }
        if self.toggle_reconnect() {
            return;
        }
        if let Some(id) = self.current {
            if let Some(a) = &self.audio {
                if !a.ended() && a.loaded() {
                    a.toggle();
                    return;
                }
            }
            self.play_id(id);
        } else if !self.queue.is_empty() {
            self.play_queue(self.cursor.min(self.queue.len() - 1));
        } else {
            let visible = self.visible_tracks();
            if let Some(&first) = visible.first() {
                self.play_list(visible, first);
            }
        }
    }
    fn next(&mut self, automatic: bool) {
        // A video EOF can arrive before poll() handles the sleep deadline.
        if automatic && self.sleep.is_some_and(|until| Instant::now() >= until) {
            return;
        }
        if automatic && self.repeat == Repeat::One {
            if let Some(id) = self.current {
                if !self.play_id(id) {
                    if let Some(a) = &mut self.audio {
                        a.stop();
                    }
                }
                return;
            }
        }
        let old = self.current;
        let next = self.upcoming_start();
        if next < self.queue.len() {
            self.play_queue(next);
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            if self.shuffle && self.library.smart_shuffle {
                self.shuffle_cycle();
            } else {
                self.play_queue(0);
            }
        } else {
            self.play_recommendation(automatic);
        }
        // Guard against repeating a failed transition on every UI frame.
        if automatic && old == self.current && self.audio.as_ref().is_some_and(|a| a.ended()) {
            if let Some(a) = &mut self.audio {
                a.stop();
            }
        }
    }
    fn previous(&mut self) {
        if self.position() > 3.0 {
            self.seek(0.0);
            return;
        }
        if self.cursor > 0 {
            self.play_queue(self.cursor - 1);
        }
    }
    fn playing(&self) -> bool {
        if let Some((_, playing)) = self.video.playhead() {
            return playing;
        }
        if let Some(active) = self.retry_active() {
            return active;
        }
        self.audio.as_ref().is_some_and(|a| a.playing())
    }
    fn position(&self) -> f32 {
        if let Some((at, _)) = self.video.playhead() {
            return at;
        }
        if let Some(at) = self.retry_position() {
            return at;
        }
        if let Some(at) = self.resume.position_for(self.current) {
            return at;
        }
        self.audio.as_ref().map(|a| a.position()).unwrap_or(0.0)
    }
    fn duration(&self) -> f32 {
        if self.resume.position_for(self.current).is_some() {
            let saved = self.current.and_then(|i| self.library.tracks.get(i));
            return saved.map_or(0.0, |t| t.seconds);
        }
        self.audio.as_ref().map(|a| a.duration).unwrap_or(0.0)
    }
    /// A seek outside the resident window must run off the UI thread.
    fn can_seek(&self, pos: f32) -> bool {
        self.current
            .and_then(|i| self.library.tracks.get(i))
            .and_then(|t| stream::id_of(&t.path))
            .and_then(|v| self.buffers.get(&v))
            .is_none_or(|b| b.can_seek(pos, self.duration()))
    }
    fn seek(&mut self, pos: f32) {
        self.wrapped.discontinuity();
        if self.video.seek(pos) {
            return;
        }
        if self.seek_retry(pos) {
            return;
        }
        if self.resume.move_to(self.current, pos) {
            return;
        }
        if !self.can_seek(pos) {
            let playing = self.playing();
            if let Some(c) = &mut self.connection {
                if let Some(audio) = &mut self.audio {
                    audio.stop();
                }
                c.seek_to(pos, playing);
            } else {
                self.status = "Bagian itu masih dimuat.".into();
            }
            return;
        }
        if let Some(a) = &mut self.audio {
            if let Err(e) = a.seek(pos) {
                self.status = e;
            }
        }
    }
    fn go(&mut self, ctx: &egui::Context, req: Request) {
        let p = match req {
            Request::Home => Page::Home,
            Request::Explore
            | Request::Releases
            | Request::Charts
            | Request::ForYou
            | Request::RecentlyDiscovered
            | Request::ArtistMix => Page::Explore,
            _ => Page::Catalog,
        };
        self.open_page(p);
        self.request(ctx, req);
    }
    fn request(&mut self, ctx: &egui::Context, req: Request) {
        self.request_catalog(ctx, req, false);
    }
    fn refresh_catalog(&mut self, ctx: &egui::Context, req: Request) {
        self.art.retry_missing();
        self.request_catalog(ctx, req, true);
    }
    fn request_catalog(&mut self, ctx: &egui::Context, req: Request, refresh: bool) {
        if req == Request::ForYou && self.for_you.is_some() && self.pending.is_some() {
            return;
        }
        // Two different searches can both be on the same Catalog page.
        self.art_view = None;
        if self.route.as_ref() != Some(&req) {
            self.transitions.route_changed();
        }
        self.clear_catalog();
        self.route = Some(req.clone());
        if req == Request::Home
            && !self
                .library
                .home_layout
                .visible(home_layout::Section::Online)
        {
            if self.saving || self.status == OFFLINE_STATUS {
                self.status.clear();
            }
            return;
        }
        if matches!(
            req,
            Request::ForYou | Request::RecentlyDiscovered | Request::ArtistMix
        ) {
            if self.saving || self.status == OFFLINE_STATUS {
                self.status.clear();
            }
            if req == Request::ForYou {
                self.request_for_you(ctx);
            } else if req == Request::ArtistMix {
                self.discovery.reopen_mix(&self.library);
            }
            return;
        }
        if self.library.offline {
            self.status = OFFLINE_STATUS.into();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let region = self.library.region.clone();
        let ctx = ctx.clone();
        let key = if matches!(req, Request::Google(_)) {
            self.api_key.clone()
        } else {
            String::new()
        };
        if self.saving {
            self.status.clear()
        }
        let cache = self
            .library
            .network_cache
            .then(|| self.network.metadata.clone());
        std::thread::spawn(move || {
            let result = match cache {
                Some(cache) => cache.fetch(&req, &region, key, refresh),
                None => music::fetch(&req, &region, key).map(Into::into),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll_catalog(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Catalog request stopped.".into()),
        };
        self.pending = None;
        if self.route == Some(Request::ForYou) {
            self.receive_for_you(ctx, reply);
            return;
        }
        match reply {
            Ok(rows) => {
                if self.route == Some(Request::MyLists) && !self.library.offline {
                    self.youtube_lists.replace(&rows);
                }
                self.results = rows;
            }
            Err(e) => self.status = e,
        }
    }
    fn travel(&mut self, ctx: &egui::Context, back: bool) {
        let prev = (self.page, self.route.clone());
        let dest = if back {
            self.back.pop()
        } else {
            self.forward.pop()
        };
        if let Some((p, r)) = dest {
            if back {
                self.forward.push(prev)
            } else {
                self.back.push(prev)
            }
            self.page = p;
            self.filter.clear();
            self.clear_catalog();
            if let Some(req) = r {
                self.request(ctx, req)
            }
        }
    }
    fn web_sign_in(&mut self, ctx: &egui::Context) {
        if self.library.offline || self.web_login.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.web_login = Some(rx);
        self.status = "Selesaikan login di jendela Google…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(web::sign_in(false));
            ctx.request_repaint();
        });
    }
    fn web_sign_out(&mut self) {
        web::sign_out();
        self.clear_online_session();
        self.status = "Sudah keluar dari akun Google.".into();
    }
    fn clear_online_session(&mut self) {
        self.youtube_lists = Default::default();
        self.clear_catalog();
        self.back
            .retain(|(_, r)| !r.as_ref().is_some_and(Request::private));
        self.forward.clear();
        self.reset_network_memory();
        self.page = Page::Settings;
        self.status.clear();
    }
    fn poll(&mut self, ctx: &egui::Context) {
        self.finish_gapless();
        self.updater.poll(ctx);
        self.brand.poll(ctx);
        self.repaint = Some(ctx.clone());
        self.poll_volume_keys(ctx);
        self.poll_output(ctx);
        if self.first {
            self.first = false;
            if !self.library.offline && self.saving {
                self.request(ctx, Request::Home)
            }
        }
        self.poll_catalog(ctx);
        self.poll_reconnect(ctx);
        if self.sleep.is_some_and(|t| Instant::now() >= t) {
            self.sleep = None;
            self.waiting = None;
            if self.video.playhead().is_some() || self.reconnecting() {
                if self.playing() {
                    self.toggle_play();
                }
            } else if let Some(audio) = &mut self.audio {
                // Never turn a simultaneous EOF into a restart or Next.
                if audio.playing() {
                    audio.toggle();
                }
                if audio.ended() {
                    audio.stop();
                }
            }
            self.status = "Sleep timer finished.".into();
        }
        if let Some(audio) = &mut self.audio {
            audio.tick()
        }
        self.poll_autoplay(ctx);
        self.poll_downloads();
        self.update_discord();
        self.update_media();
        self.poll_listening();
        if let Some(result) = self.web_login.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.web_login = None;
            match result {
                Ok(()) => {
                    self.youtube_lists = Default::default();
                    self.go(ctx, Request::MyLists);
                    self.status = "Login berhasil. Memuat playlist…".into();
                }
                Err(e) => self.status = e,
            }
        }
        self.poll_sidebar_playlists(ctx);
        self.poll_lyrics();
        if self.page != Page::NowPlaying {
            // Scroll back to the current line when the lyrics are opened again.
            self.lyric_index = None;
        }
        if self.reconnecting() {
            return;
        }
        if let (Some(a), Some(b)) = (self.a, self.b) {
            if self.playing() && self.position() >= b {
                self.seek(a);
                return;
            }
        }
        if self.audio.as_ref().is_some_and(Audio::ended) {
            if self.connection.is_some() && self.interrupted_stream() {
                ctx.request_repaint();
                return;
            }
            self.next(true);
            return;
        }
        let left = self.duration() - self.position();
        if !self.failed_fade
            && self.playing()
            && self.b.is_none()
            && self.repeat != Repeat::One
            && left > 0.
            && left <= self.library.crossfade.min(self.duration() / 2.)
            && !self.interrupted_stream()
            && self.upcoming_id().is_some_and(|i| self.ready(i))
        {
            self.failed_fade = true;
            if let Some(a) = &mut self.audio {
                a.fade = left
            }
            if self.upcoming_start() < self.queue.len() {
                self.play_queue(self.upcoming_start());
            } else {
                self.play_recommendation(true);
            }
            if let Some(a) = &mut self.audio {
                a.fade = 0.
            }
        }
    }
    fn render(&mut self, ctx: &egui::Context) {
        // Include transport events and UI actions in the same commit, even
        // when minimization or a window transition ends the frame early.
        self.with_session_saves(|app| {
            app.finish_gapless();
            app.render_contents(ctx);
            app.manage_gapless();
        });
    }

    fn render_contents(&mut self, ctx: &egui::Context) {
        self.update_performance(ctx);
        let was_island = self.island.is_some();
        self.poll_video(ctx);
        self.poll(ctx);
        self.poll_folder();
        if self.picker.is_none() {
            let files: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            if !files.is_empty() {
                self.import(files)
            }
            if !self.home_custom.editing() {
                self.handle_keybinds(ctx);
            }
        }
        let low_memory = self
            .island
            .as_ref()
            .is_some_and(|island| !island.retaining_desktop(ctx));
        self.art.set_island(low_memory);
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        let now = Instant::now();
        let hidden = minimized || self.mini || low_memory;
        self.network.cleanup(ctx, now);
        if hidden || self.page != Page::Home {
            self.home_rows = None;
        }
        if hidden || self.page != Page::Library || self.tab != 4 {
            self.smart_lists.invalidate();
        }
        if hidden || self.page != Page::Library || self.tab != 5 {
            self.wrapped.release_report();
        }
        if hidden || self.page != Page::Library || self.tab != 6 {
            self.wrapped.release_statistics();
        }
        if minimized || self.mini || self.island.is_some() || self.cinema.is_some() {
            self.transitions = Default::default();
        }
        if minimized
            || self.mini
            || self.island.is_some()
            || self.page != Page::NowPlaying
            || self.cinema.is_some()
            || self.sync.is_some()
            || !self.lyrics.timed()
        {
            self.lyric_scroll.release_layout();
        }
        if hidden {
            self.list_cache = Default::default();
            self.local_index.invalidate();
            self.library_index.cleanup(ctx, now, true);
        }
        if minimized || self.mini || self.island.is_some() || self.page == Page::NowPlaying {
            self.search.close();
        }
        if minimized {
            // Transport, hotkeys, timers and reconnection have already run.
            // Preserve the current page and its scroll state for Restore.
            self.set_cinema(ctx, false);
            self.art.minimized();
            self.update_background(ctx);
            self.schedule_render(ctx, true);
            return;
        }
        let hero = self
            .current
            .filter(|_| self.page == Page::NowPlaying && !self.video.started());
        let view = (self.page, hero, self.show_queue);
        if self.art_view != Some(view) {
            self.art.page_changed();
            self.art_view = Some(view);
        }
        if !self.cinema_ui(ctx) {
            self.update_background(ctx);
            if self.island.is_some() {
                self.island_ui(ctx);
                if self.island.is_none() {
                    // Restore was clicked inside the pill. Don't present that
                    // drawing as the first frame of a desktop-sized window.
                    ctx.graphics_mut(|layers| *layers = Default::default());
                    return;
                }
            } else if was_island || self.await_desktop_size(ctx) {
                // Escape/Ctrl+I can also change modes during this pass.
                ctx.request_repaint();
                return;
            } else {
                self.interface(ctx);
                self.picker_ui(ctx);
                self.finish_restore(ctx);
            }
        }
        self.fonts.update(ctx);
        self.art.finish_frame(ctx, self.mini || low_memory);
        if !hidden {
            // Include lookups performed during this frame before the UI sleeps.
            self.library_index.cleanup(ctx, Instant::now(), false);
        }
        self.schedule_render(ctx, false);
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.library.performance.monitor {
            self.performance.count_frame();
        }
        // Runs once per native frame even when egui retries a layout pass.
        if self.restoring.as_ref().is_some_and(|r| r.drawn) {
            self.restoring = None;
        }
        // winit may report the native limit only once. A change rebuilds the
        // glyph atlas and discards old layout caches before painting.
        if let Some(side) = input.max_texture_side {
            self.desktop_texture_limit = Some(side.min(4096));
        }
        let limit = self
            .desktop_texture_limit
            .get_or_insert_with(|| ctx.input(|i| i.max_texture_side.min(4096)));
        input.max_texture_side = Some(if self.island.as_ref().is_some_and(|i| i.trim_atlas) {
            // Also allow the 1440px wallpaper on a keyboard restore frame.
            (*limit).min(2048)
        } else {
            *limit
        });
        if let Some(island) = &mut self.island {
            island.prepare_fonts(ctx, self.current, &mut self.fonts);
        }
    }

    /// See-through around the pill; the normal window paints over everything anyway.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.island.is_some() || self.restoring.is_some() {
            [0.0; 4]
        } else {
            visuals.panel_fill.to_normalized_gamma_f32()
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.poll_listening();
        self.resume.finish_writes();
        self.save_session();
    }
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.library.performance.adaptive {
            self.performance.frame_cost(frame.info().cpu_usage);
        }
        self.render(ctx);
        #[cfg(windows)]
        if self.restoring.is_none() {
            self.place_video(ctx, frame);
        }
        #[cfg(not(windows))]
        let _ = frame;
    }
}
fn main() -> eframe::Result<()> {
    if updater::run_helper() {
        return Ok(());
    }
    if login_window::run_if_requested() {
        return Ok(());
    }
    let brand = brand::State::load();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Agadev Music")
            .with_icon(brand.icon())
            .with_decorations(false)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1040.0, 640.0])
            // Needed for the rounded corners of Dynamic Island mode.
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "Agadev Music",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, brand)))),
    )
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    #[test]
    fn all_pages_render_without_window_or_audio() {
        let ctx = egui::Context::default();
        let mut lib = Library::default();
        lib.tracks.push(Track {
            path: "example.wav".into(),
            title: "Example local file".into(),
            artist: "Local artist".into(),
            album: "Example collection".into(),
            seconds: 150.0,
        });
        lib.favorites.push(0);
        lib.history.push(0);
        lib.playlists.push(Playlist {
            name: "Example playlist".into(),
            tracks: vec![0],
        });
        let mut app = App::from_library(lib, false, String::new());
        app.api_key.clear();
        app.first = false;
        app.current = Some(0);
        app.queue = vec![0];
        app.lyrics
            .replace(model::parse_lyrics("[00:00.00] Example lyric line"));
        app.results = std::sync::Arc::new([Item {
            kind: Kind::Song,
            image: String::new(),
            shelf: String::new(),
            id: "abcdefghijk".into(),
            title: "Sample metadata".into(),
            subtitle: "Example creator".into(),
        }]);
        app.theme(&ctx);
        for (width, height, queue) in [(1280.0, 800.0, true), (1040.0, 640.0, false)] {
            app.show_queue = queue;
            for page in [
                Page::Home,
                Page::Catalog,
                Page::Explore,
                Page::Sound,
                Page::Library,
                Page::Favorites,
                Page::History,
                Page::Playlist(0),
                Page::NowPlaying,
                Page::Settings,
            ] {
                app.open_page(page);
                if page == Page::Catalog {
                    app.route = Some(Request::Search("Demo".into(), None));
                    app.results = std::sync::Arc::new([Item {
                        id: "abcdefghijk".into(),
                        kind: Kind::Song,
                        title: "Example".into(),
                        subtitle: "Artist".into(),
                        shelf: String::new(),
                        image: String::new(),
                    }]);
                }
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.render(ctx),
                );
                assert!(!output.shapes.is_empty());
            }
        }
    }
}
