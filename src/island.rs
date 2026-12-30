// "Dynamic Island" mode: the window becomes a small floating pill that stays on top,
// with the song, playback buttons and, if wanted, the line being sung.
use super::*;
use egui::{pos2, vec2, FontFamily, Rect, Ui, ViewportCommand, WindowLevel};
use std::sync::{Arc, Weak};

const WIDTH: f32 = 520.0;
const PLAIN: f32 = 60.0;
const WITH_LYRICS: f32 = 112.0;
const SMALL: egui::Vec2 = vec2(264.0, 44.0);
/// How long the pill stays open after the mouse has left.
const LINGER: f64 = 0.7;
// Between interactions only the small equalizer and progress line move.
const COMPACT_INTERVAL: Duration = Duration::from_millis(50);
const EXPANDED_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 24);
// Avoid reloading an entire page of artwork for a quick switch and back.
const DESKTOP_GRACE: f64 = 1.;

/// Resize the still-frameless canvas first. eframe's GL backend applies window
/// commands *after* presenting each frame, so decorations can follow the first
/// desktop paint without exposing a resized copy of the old transparent pill.
pub(super) struct Restore {
    size: Vec2,
    maximized: bool,
    retries: u8,
    pub(super) drawn: bool,
}

struct LineLayout {
    atlas: Weak<egui::epaint::mutex::Mutex<egui::epaint::TextureAtlas>>,
    width: f32,
    galley: Arc<egui::Galley>,
}

pub struct Island {
    maximized: bool,
    /// Window to go back to, in unscaled points.
    size: egui::Vec2,
    position: Option<egui::Pos2>,
    /// The app's zoom before the pill's own scale was applied.
    zoom: f32,
    /// Top centre of the pill in unscaled points; it grows and shrinks around this.
    anchor: egui::Pos2,
    dragged: bool,
    hovered: bool,
    close_at: f64,
    pub(super) playback_interval: Duration,
    /// Size and zoom last asked of the window.
    applied: (egui::Vec2, f32),
    lyric: Option<(usize, usize, f64)>,
    line_layout: Option<LineLayout>,
    initialized: bool,
    pub(super) trim_atlas: bool,
    release_desktop_at: f64,
    font_track: Option<usize>,
}

impl Island {
    pub(super) fn retaining_desktop(&self, ctx: &egui::Context) -> bool {
        let left = ctx.input(|i| self.release_desktop_at - i.time);
        if left <= 0. || ctx.input(|i| i.viewport().minimized == Some(true)) {
            return false;
        }
        // Paused playback has no periodic wake-up.
        rendering::after(ctx, Duration::from_secs_f64(left));
        true
    }

    // Only reset before egui starts a new frame. The click that opened the
    // island can still have the entire Home page in its list of shapes.
    pub(super) fn prepare_fonts(
        &mut self,
        ctx: &egui::Context,
        track: Option<usize>,
        fonts: &mut fonts::Fallbacks,
    ) {
        if !self.initialized {
            fonts.release_unused(ctx);
            self.initialized = true;
        } else if self.font_track != track && fonts.needs_trim() {
            // Bound the accumulated glyphs across a long multilingual queue.
            fonts.release_unused(ctx);
        }
        self.font_track = track;
    }
}

/// The pill's size. A small pill opens fully while it is hovered.
fn target_size(small: bool, open: bool, lyrics: bool) -> egui::Vec2 {
    if small && !open {
        SMALL
    } else {
        vec2(WIDTH, if lyrics { WITH_LYRICS } else { PLAIN })
    }
}

impl App {
    pub(super) fn enter_island(&mut self, ctx: &egui::Context) {
        self.set_cinema(ctx, false);
        self.restoring = None;
        let zoom = ctx.zoom_factor();
        let (inner, outer, monitor) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.monitor_size)
        });
        // Where the user last dragged it, otherwise the top centre of the screen.
        let anchor = self.library.island_position.map_or_else(
            || pos2(monitor.map_or(1280.0, |m| m.x * zoom) / 2.0, 8.0),
            |p| pos2(p[0], p[1]),
        );
        // Changing the texture limit rebuilds every glyph and text layout.
        // Keep a small Latin atlas across transitions. On a large desktop atlas
        // or a scale change we already need a reset, so shrink it as before.
        let trim_atlas = (self.library.island_scale - 1.).abs() > 0.001
            || (ctx.cumulative_pass_nr() > 0
                && ctx.fonts(|f| {
                    let [w, h] = f.font_image_size();
                    w * h > 4096 * 32
                }));
        self.island = Some(Island {
            trim_atlas,
            release_desktop_at: ctx.input(|i| i.time) + DESKTOP_GRACE,
            maximized: ctx.input(|i| i.viewport().maximized == Some(true)),
            size: inner.map_or(vec2(1280.0, 800.0), |r| r.size() * zoom),
            position: outer.map(|r| (r.min.to_vec2() * zoom).to_pos2()),
            zoom,
            anchor,
            dragged: false,
            hovered: false,
            close_at: f64::MIN,
            playback_interval: rendering::MOTION,
            applied: (egui::Vec2::ZERO, 0.0),
            lyric: None,
            line_layout: None,
            initialized: false,
            font_track: None,
        });
        self.mini = false;
        for command in [
            ViewportCommand::Maximized(false),
            ViewportCommand::Decorations(false),
            ViewportCommand::Resizable(false),
            ViewportCommand::MinInnerSize(vec2(100.0, 30.0)),
            ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop),
        ] {
            ctx.send_viewport_cmd(command);
        }
        ctx.request_repaint();
    }
    /// Remember where the user dragged the pill.
    fn island_moved(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        let outer = ctx.input(|i| i.viewport().outer_rect);
        if let (Some(island), Some(r)) = (&mut self.island, outer) {
            if std::mem::take(&mut island.dragged) {
                island.anchor = pos2(r.center().x * zoom, r.top() * zoom);
                self.library.island_position = Some([island.anchor.x, island.anchor.y]);
                self.save();
            }
        }
    }
    pub(super) fn leave_island(&mut self, ctx: &egui::Context) {
        self.island_moved(ctx);
        let Some(island) = self.island.take() else {
            return;
        };
        // These commands are read with the pill's zoom still in force.
        let now = ctx.zoom_factor();
        ctx.set_zoom_factor(island.zoom);
        let size = (island.size / island.zoom).max(vec2(1040., 640.));
        self.restoring = Some(Restore {
            size,
            maximized: island.maximized,
            retries: 0,
            drawn: false,
        });
        for command in [
            ViewportCommand::WindowLevel(WindowLevel::Normal),
            ViewportCommand::InnerSize(size * island.zoom / now),
        ] {
            ctx.send_viewport_cmd(command);
        }
        if let Some(p) = island.position {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(
                (p.to_vec2() / now).to_pos2(),
            ));
        }
        ctx.request_repaint();
    }

    pub(super) fn await_desktop_size(&mut self, ctx: &egui::Context) -> bool {
        let Some(restore) = &mut self.restoring else {
            return false;
        };
        // On a scale change egui can report the previous screen rect for one
        // more pass. Never lay out the Library into a 44–112 point viewport.
        if !restore.drawn && ctx.screen_rect().height() < 300. && restore.retries < 3 {
            restore.retries += 1;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(restore.size));
            return true;
        }
        false
    }

    pub(super) fn finish_restore(&mut self, ctx: &egui::Context) {
        let Some(restore) = &mut self.restoring else {
            return;
        };
        if restore.drawn {
            return;
        }
        restore.drawn = true;
        for cmd in [
            ViewportCommand::Decorations(false),
            ViewportCommand::Resizable(true),
            ViewportCommand::MinInnerSize(vec2(1040., 640.)),
            ViewportCommand::InnerSize(restore.size),
        ] {
            ctx.send_viewport_cmd(cmd);
        }
        if restore.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        // Let the first frame swap before synchronous WebView2 construction.
        ctx.request_repaint();
    }

    pub(super) fn island_ui(&mut self, ctx: &egui::Context) {
        let (hovered, down, now) =
            ctx.input(|i| (i.pointer.has_pointer(), i.pointer.any_down(), i.time));
        // A drag is over once the button is seen up again with the pointer back.
        if hovered && !down {
            self.island_moved(ctx);
        }
        let small = self.library.island_small;
        let lyrics = self.library.island_lyrics;
        let scale = self.library.island_scale.clamp(0.7, 1.6);
        let Some(island) = &mut self.island else {
            return;
        };
        let zoom = island.zoom * scale;
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            // Takes effect next frame; the window is sized then.
            ctx.set_zoom_factor(zoom);
            ctx.request_repaint();
            return;
        }
        // Start the grace period on pointer exit. The last hover frame can be
        // minutes old if playback is paused and the cursor hasn't moved.
        if island.hovered && !hovered {
            island.close_at = now + LINGER;
        }
        island.hovered = hovered;
        let open = hovered || now < island.close_at || (down && !island.dragged);
        if small && !hovered && now < island.close_at {
            rendering::after(ctx, Duration::from_secs_f64(island.close_at - now));
        }
        // egui's size animation requests immediate frames while resizing. A
        // steady pill can then use a slower timer until the next input event.
        let target = target_size(small, open, lyrics);
        island.playback_interval = if hovered || down {
            rendering::MOTION
        } else if target == SMALL {
            COMPACT_INTERVAL
        } else {
            EXPANDED_INTERVAL
        };
        let ease = |id, v| ctx.animate_value_with_time(egui::Id::new(id), v, 0.16);
        let size = vec2(
            ease("island-width", target.x).round(),
            ease("island-height", target.y).round(),
        );
        if island.applied != (size, zoom) && !island.dragged {
            island.applied = (size, zoom);
            // Anchor is in unscaled points; commands use zoomed ones.
            let at = island.anchor.to_vec2() / zoom;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                at.x - size.x / 2.0,
                at.y,
            )));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                let pill = ui.max_rect();
                self.island_pill(ui, pill);
            });
    }

    fn island_pill(&mut self, ui: &mut Ui, pill: Rect) {
        let ctx = ui.ctx().clone();
        // Dragging any empty part moves the window.
        if ui
            .interact(pill, ui.id().with("drag"), Sense::click_and_drag())
            .drag_started()
        {
            if let Some(island) = &mut self.island {
                island.dragged = true;
            }
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let track = self.current.and_then(|i| self.library.tracks.get(i));
        let art = track.map(|t| stream::cover(&t.path));
        let cover_color = art
            .as_ref()
            .and_then(|key| self.art.colors(key))
            .map_or(self.accent(), |c| c[1]);
        let colors = self.library.island_theme.palette(cover_color);
        let accent = colors.accent;
        let painter = ui.painter().clone();
        let round = (pill.height() / 2.0).min(30.0);
        let opacity = self.library.island_opacity.clamp(0.3, 1.0);
        let alpha = |full: f32| (full * opacity) as u8;
        painter.rect_filled(pill, round, colors.background.gamma_multiply(opacity));
        // Below this width only the cover, title and equaliser fit.
        let compact = pill.width() < 420.0;
        // A soft glow in the cover's colour, kept inside the rounded shape.
        lyric_view::glow(
            &painter,
            pos2(pill.right() - 170.0, pill.center().y),
            vec2(150.0, pill.height() / 2.0 - 2.0),
            accent,
            alpha(70.0),
        );

        let top = Rect::from_min_size(pill.min, vec2(pill.width(), pill.height().min(PLAIN)));
        let side = (top.height() - 12.0).clamp(20.0, 38.0);
        let cover = Rect::from_center_size(
            pos2(top.left() + 13.0 + side / 2.0, top.center().y),
            Vec2::splat(side),
        );
        let (title, artist) = match track {
            Some(t) => (t.title.as_str(), t.artist.as_str()),
            None => ("AgaDev Music", "Belum ada lagu"),
        };
        match art
            .filter(|k| !self.library.offline || !matches!(k, art::Key::Remote(_)))
            .and_then(|k| self.art.get(k, &ctx, side))
        {
            Some(texture) => egui::Image::new(&texture)
                .corner_radius((side / 2.0) as u8)
                .paint_at(ui, cover),
            None => {
                painter.circle_filled(cover.center(), side / 2.0, accent.gamma_multiply(0.35));
                painter.text(
                    cover.center(),
                    Align2::CENTER_CENTER,
                    "♪",
                    FontId::proportional(side / 2.0),
                    colors.foreground,
                );
            }
        }

        // Buttons, from the right.
        let buttons = Rect::from_min_max(
            pos2(top.right() - 204.0, top.top()),
            pos2(top.right() - 22.0, top.bottom()),
        );
        let text = Rect::from_min_max(
            pos2(cover.right() + 12.0, top.center().y - side / 2.0),
            pos2(
                if compact {
                    top.right() - 48.0
                } else {
                    buttons.left() - 36.0
                },
                top.center().y + side / 2.0,
            ),
        );
        let clipped = painter.with_clip_rect(text);
        clipped.text(
            text.left_top(),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(15.0),
            colors.foreground,
        );
        let retry = self.retry_available();
        let reconnect_label = retry.then(|| format!("Coba lagi · {}", clock(self.position())));
        clipped.text(
            text.left_bottom(),
            Align2::LEFT_BOTTOM,
            reconnect_label.as_deref().unwrap_or(artist),
            FontId::proportional(12.0),
            colors.muted,
        );
        // Reuse the equaliser slot while the stream is waiting. Keep the
        // separate Pause button so the user can suspend automatic retries.
        let time = ui.input(|i| i.time) as f32;
        let playing = self.playing();
        let left = if compact {
            top.right() - 38.0
        } else {
            buttons.left() - 28.0
        };
        if retry {
            let slot = Rect::from_center_size(pos2(left + 10., top.center().y), Vec2::splat(28.));
            let button = ui
                .interact(slot, ui.id().with("retry"), Sense::click())
                .on_hover_text("Coba lagi dari posisi terakhir")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            interface::icon(
                ui,
                slot,
                "Refresh",
                if button.hovered() {
                    colors.foreground
                } else {
                    accent
                },
            );
            if button.clicked() {
                self.retry_now();
            }
        } else {
            for n in 0..4 {
                let level = if playing && !self.reconnecting() {
                    (time * (5.0 + n as f32 * 1.7) + n as f32).sin().abs()
                } else {
                    0.0
                };
                let x = left + n as f32 * 6.0;
                let bar =
                    Rect::from_center_size(pos2(x, top.center().y), vec2(3.0, 4.0 + 14.0 * level));
                painter.rect_filled(bar, 2.0, accent);
            }
        }

        if compact || pill.height() <= PLAIN + 20.0 {
            if let Some(island) = &mut self.island {
                island.line_layout = None;
            }
        }
        if compact {
            return;
        }
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(buttons)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        row.visuals_mut().override_text_color = Some(colors.foreground);
        row.visuals_mut().extreme_bg_color = colors.background;
        row.visuals_mut().widgets.hovered.bg_fill = colors.foreground.gamma_multiply(0.15);
        row.spacing_mut().item_spacing.x = 6.0;
        if interface::tool(&mut row, "Restore", false, accent) {
            self.leave_island(&ctx);
            return;
        }
        let lyrics_on = self.library.island_lyrics;
        if interface::tool(&mut row, "Lyrics", lyrics_on, accent) {
            self.library.island_lyrics = !lyrics_on;
            self.save();
        }
        if interface::tool(&mut row, "Next", false, accent) {
            self.next(false);
        }
        let name = if playing { "Pause" } else { "Play" };
        if interface::tool(&mut row, name, false, colors.foreground) {
            self.toggle_play();
        }
        if interface::tool(&mut row, "Previous", false, accent) {
            self.previous();
        }

        if pill.height() > PLAIN + 20.0 {
            let line = Rect::from_min_max(
                pos2(pill.left() + 24.0, top.bottom()),
                pos2(pill.right() - 24.0, pill.bottom() - 10.0),
            );
            self.island_lyric(ui, line, colors.foreground);
        }
        // Progress along the bottom edge.
        let duration = self.duration();
        if duration > 0.0 {
            let width = pill.width() - 2.0 * round;
            let done = (self.position() / duration).clamp(0.0, 1.0);
            let bar = Rect::from_min_size(
                pos2(pill.left() + round, pill.bottom() - 4.0),
                vec2(width * done, 2.0),
            );
            painter.rect_filled(bar, 1.0, accent);
        }
    }

    fn island_lyric(&mut self, ui: &mut Ui, area: Rect, foreground: Color32) {
        // Keep only the active line. A refetch or a completed Latin reading
        // may replace the text without changing its timestamp or row index.
        let cached = self
            .island
            .as_mut()
            .and_then(|island| island.line_layout.take());
        let offset = self
            .current
            .and_then(|i| self.library.offsets.get(&i))
            .copied()
            .unwrap_or(0.0);
        let pos = self.position() - offset;
        let timed = self.lyrics.timed();
        let active = self.active_lyric(pos);
        // The next visible line can wake playback before the next equalizer
        // frame, including the first line and any manual lyric offset. Never
        // spin if the audio position is quantized or briefly stalled.
        let next = active.map_or(0, |index| index + 1);
        if let (Some(island), Some(cue)) = (
            &mut self.island,
            self.lyrics.get(next).and_then(|line| line.seconds),
        ) {
            if let Ok(wait) = Duration::try_from_secs_f32(cue - pos) {
                island.playback_interval =
                    island.playback_interval.min(wait.max(rendering::ANIMATION));
            }
        }
        let message = if self.lyrics.is_empty() && self.lyrics_online.loading() {
            Some("Mencari lirik…")
        } else if self.lyrics.is_empty() {
            Some("Lirik tidak ada")
        } else if !timed {
            Some("Lirik lagu ini tidak punya waktu")
        } else if active.is_none() {
            Some("♪ ♪ ♪")
        } else {
            None
        };
        let painter = ui.painter().with_clip_rect(area.expand(6.0));
        if let Some(message) = message {
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                message,
                FontId::proportional(15.0),
                foreground.gamma_multiply(120. / 255.),
            );
            return;
        }
        let Some(index) = active else {
            return;
        };
        self.prepare_readings(ui.ctx());
        let (shown, _) = self.lyric_text(index, true);
        let atlas = ui.fonts(|f| Arc::downgrade(&f.texture_atlas()));
        let line = cached
            .filter(|row| {
                row.width == area.width() && row.atlas.ptr_eq(&atlas) && row.galley.text() == shown
            })
            .unwrap_or_else(|| {
                let layout = |size: f32| {
                    let font = FontId::new(size, FontFamily::Name(fonts::LYRIC.into()));
                    painter.layout_no_wrap(shown.to_owned(), font, foreground)
                };
                let mut galley = layout(22.0);
                // Long lines are made smaller so they stay on one row.
                if galley.size().x > area.width() {
                    galley = layout((22.0 * area.width() / galley.size().x).max(11.0));
                }
                LineLayout {
                    atlas,
                    width: area.width(),
                    galley,
                }
            });
        let galley = line.galley.clone();
        let mut at = area.center() - galley.size() / 2.0;
        if let (Some(island), Some(id)) = (&mut self.island, self.current) {
            island.line_layout = Some(line);
            let now = ui.input(|i| i.time);
            if !matches!(island.lyric,Some((track,i,_)) if track==id && i==index) {
                island.lyric = Some((id, index, now));
            }
            if let Some((_, _, start)) = island.lyric {
                let lift = 1. - lyric_view::ease(now - start, 0.24);
                at.y += lift * ((area.height() - galley.size().y) * 0.5).clamp(0., 7.);
                if lift > 0. {
                    rendering::after(ui.ctx(), rendering::ANIMATION);
                }
            }
        }
        painter.galley_with_override_text_color(at, galley, foreground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_cadence_tracks_hover_and_sleeps_when_paused() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.library.island_small = true;
        app.library.island_lyrics = false;
        app.enter_island(&ctx);
        let mut frame = |time, events| {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SMALL)),
                    ..Default::default()
                },
                |ctx| {
                    app.island_ui(ctx);
                    app.schedule_render(ctx, false);
                },
            );
            (
                app.island.as_ref().unwrap().playback_interval,
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        assert_eq!(frame(0., vec![]).0, COMPACT_INTERVAL);
        assert_eq!(
            frame(1., vec![egui::Event::PointerMoved(pos2(20., 20.))]).0,
            rendering::MOTION
        );
        // A long pause with the cursor on the pill still gets a full linger
        // period on exit, without repeated timers to check the cursor.
        assert_eq!(
            frame(60., vec![egui::Event::PointerGone]).0,
            EXPANDED_INTERVAL
        );
        assert_eq!(frame(60.5, vec![]).0, EXPANDED_INTERVAL);
        assert_eq!(frame(60.71, vec![]).0, COMPACT_INTERVAL);
        for t in 61..65 {
            frame(t as f64, vec![]);
        }
        assert_eq!(frame(65., vec![]).1, Duration::MAX);
    }

    #[test]
    fn island_predicts_visible_cues_and_accelerates_only_the_lyric_lift() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.library.island_small = false;
        app.library.island_lyrics = true;
        app.enter_island(&ctx);
        app.current = Some(0);
        app.lyrics
            .replace(model::parse_lyrics("[00:01.00]one\n[00:02.00]two"));
        let mut frame = |time, pos: f32| {
            app.library.offsets.insert(0, -pos);
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(WIDTH, WITH_LYRICS),
                    )),
                    ..Default::default()
                },
                |ctx| app.island_ui(ctx),
            );
            (
                app.island.as_ref().unwrap().playback_interval,
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        assert_eq!(frame(0., 0.).0, EXPANDED_INTERVAL);
        assert_eq!(frame(0.99, 0.99).0, rendering::ANIMATION);
        frame(1., 1.);
        frame(1.05, 1.05);
        assert_eq!(frame(1.1, 1.1).1, rendering::ANIMATION);
        assert_eq!(frame(1.5, 1.5), (EXPANDED_INTERVAL, Duration::MAX));
        let next = frame(1.975, 1.975).0.as_secs_f32();
        assert!((next - 0.025).abs() < 0.0001);
        assert_eq!(frame(2., 2.).0, EXPANDED_INTERVAL);
    }

    #[test]
    fn low_memory_round_trip_preserves_lyrics_queue_and_sidebar() {
        use eframe::App as _;
        let mut library = Library::default();
        library.offline = true;
        library.discord = false;
        library.tracks.push(Track {
            path: "island-test.flac".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            seconds: 180.,
        });
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.preload_font_glyphs = false);
        let mut app = App::from_library(library, false, String::new());
        app.current = Some(0);
        app.queue = vec![0, 0];
        app.manual_count = 1;
        app.query = "saved search".into();
        app.playlist_name = "unfinished".into();
        app.lyrics
            .replace(model::parse_lyrics("[00:00.00]試験 한글 ไทย"));
        app.library.offsets.insert(0, -0.25);
        app.theme(&ctx);
        let brand = || {
            ctx.data(|d| {
                d.get_temp::<egui::TextureHandle>(egui::Id::new(interface::BRAND_ICON))
                    .map(|t| (t.id(), t.size()))
            })
        };
        let run = |app: &mut App, limit: Option<usize>| {
            let size = if app.island.is_some() {
                vec2(WIDTH, WITH_LYRICS)
            } else {
                vec2(1280., 800.)
            };
            let mut input = egui::RawInput {
                max_texture_side: limit,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            app.raw_input_hook(&ctx, &mut input);
            let _ = ctx.run(input, |ctx| app.render(ctx));
        };
        run(&mut app, Some(8192));
        let icon = brand().unwrap();
        assert_eq!(icon.1, [128, 128]);
        // Simulate browsing pages with many font sizes before switching.
        let _ = ctx.run(Default::default(), |ctx| {
            for size in [14., 18., 22., 27., 31., 35., 40., 45.] {
                ctx.fonts(|f| {
                    f.layout_no_wrap(
                        (32u8..127).map(char::from).collect(),
                        FontId::proportional(size),
                        Color32::WHITE,
                    )
                });
            }
        });
        let atlas = || ctx.fonts(|f| f.font_image_size());
        let desktop = atlas();
        assert_eq!(desktop[0], 4096);
        for pass in 0..3 {
            app.enter_island(&ctx);
            run(&mut app, None);
            run(&mut app, None);
            let small = atlas();
            if pass == 0 {
                assert_eq!(small[0], 2048);
            }
            assert!(small[0] * small[1] < desktop[0] * desktop[1]);
            assert_eq!(brand(), Some(icon));
            println!(
                "Glyph atlas (f32 pixels), warm desktop {desktop:?}, island with lyrics {small:?}"
            );
            assert_eq!(app.library.offsets.get(&0), Some(&-0.25));
            assert_eq!(app.lyrics[0].text, "試験 한글 ไทย");
            let lyric = FontId::new(22., FontFamily::Name(fonts::LYRIC.into()));
            #[cfg(windows)]
            assert!(ctx.fonts(|f| f.has_glyph(&lyric, '試')));
            app.leave_island(&ctx);
            run(&mut app, None);
            assert_eq!(atlas()[0], 4096);
            assert_eq!(brand(), Some(icon));
            assert_eq!(app.current, Some(0));
            assert_eq!((app.queue.as_slice(), app.manual_count), (&[0, 0][..], 1));
            assert_eq!(app.query, "saved search");
            assert_eq!(app.playlist_name, "unfinished");
        }
        // A lower native limit must never be raised.
        run(&mut app, Some(2048));
        app.enter_island(&ctx);
        run(&mut app, None);
        app.leave_island(&ctx);
        run(&mut app, None);
        assert_eq!(atlas()[0], 2048);
    }

    #[test]
    fn custom_colours_apply_to_both_sizes_and_the_active_line() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.library.island_theme = serde_json::from_str(
            r#"{"enabled":true,"preset":"Custom","background":[246,235,214],"accent":[110,58,20]}"#,
        )
        .unwrap();
        app.lyrics
            .replace(model::parse_lyrics("[00:00.00]test line"));
        app.enter_island(&ctx);
        for size in [SMALL, vec2(WIDTH, WITH_LYRICS)] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.island_ui(ctx),
            );
            for color in [
                Color32::from_rgb(246, 235, 214),
                Color32::from_rgb(110, 58, 20),
            ] {
                assert!(out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==color)));
            }
            assert_eq!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="test line" && t.override_text_color==Some(Color32::BLACK))),size!=SMALL);
        }
    }

    #[test]
    fn light_island_switch_does_not_rebuild_the_font_atlas() {
        use eframe::App as _;
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.preload_font_glyphs = false);
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        let frame = |app: &mut App| {
            let mut raw = egui::RawInput {
                max_texture_side: Some(8192),
                ..Default::default()
            };
            app.raw_input_hook(&ctx, &mut raw);
            let _ = ctx.run(raw, |ctx| {
                ctx.fonts(|f| {
                    f.layout_no_wrap("Music".into(), FontId::proportional(15.), Color32::WHITE)
                });
            });
            ctx.fonts(|f| f.texture_atlas())
        };
        let first = frame(&mut app);
        app.enter_island(&ctx);
        assert!(std::sync::Arc::ptr_eq(&first, &frame(&mut app)));
        app.leave_island(&ctx);
        assert!(std::sync::Arc::ptr_eq(&first, &frame(&mut app)));
    }

    #[test]
    fn island_reuses_one_layout_until_the_text_or_width_changes() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.enter_island(&ctx);
        app.current = Some(0);
        let frame = |app: &mut App, width| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.island_lyric(
                        ui,
                        Rect::from_min_size(pos2(24., 60.), vec2(width, 42.)),
                        Color32::WHITE,
                    );
                });
            });
            app.island
                .as_ref()
                .unwrap()
                .line_layout
                .as_ref()
                .map(|row| row.galley.clone())
        };
        app.lyrics
            .replace(model::parse_lyrics("[00:00.00]first line"));
        let first = frame(&mut app, 472.).unwrap();
        assert!(Arc::ptr_eq(&first, &frame(&mut app, 472.).unwrap()));
        app.lyrics.replace(model::parse_lyrics(
            "[00:00.00]changed line at the same time",
        ));
        let next = frame(&mut app, 472.).unwrap();
        assert_eq!(next.text(), "changed line at the same time");
        assert!(frame(&mut app, 150.).unwrap().size().x < next.size().x);
        app.lyrics.replace(vec![]);
        assert!(frame(&mut app, 472.).is_none());
    }

    #[test]
    fn island_shows_whole_line_immediately_then_lifts_it() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.enter_island(&ctx);
        app.current = Some(0);
        app.lyrics.replace(model::parse_lyrics(
            "[00:00.00]awal\n[00:01.00]<00:01.00>baris <00:02.00>baru",
        ));
        let mut frame = |time: f64, offset: f32, expected: &str| {
            app.library.offsets.insert(0, offset);
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.island_lyric(
                            ui,
                            Rect::from_min_size(pos2(24., 60.), vec2(472., 42.)),
                            Color32::WHITE,
                        );
                    });
                },
            );
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(texts.len(), 1);
            assert_eq!(texts[0].galley.text(), expected);
            assert_eq!(texts[0].override_text_color, Some(Color32::WHITE));
            texts[0].pos.y
        };
        frame(0., 0., "awal");
        let start = frame(1., -1., "baris baru");
        let middle = frame(1.12, -1., "baris baru");
        let end = frame(1.25, -1., "baris baru");
        assert!(start > middle && middle > end);
        assert_eq!(end, frame(1.5, -1., "baris baru"));
    }

    #[test]
    fn island_title_area_no_longer_changes_volume() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.enter_island(&ctx);
        let original = app.library.volume;
        let frame = |app: &mut App, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(WIDTH, WITH_LYRICS),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| app.island_pill(ui, ui.max_rect()));
                },
            );
        };
        frame(&mut app, vec![]);
        for x in [241., 272.] {
            let pos = pos2(x, 30.);
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            assert!(!app.muted);
            assert_eq!(app.library.volume, original);
        }
    }

    #[test]
    fn restore_click_and_keyboard_present_desktop_before_adding_window_frame() {
        use eframe::App as _;
        let pill = vec2(WIDTH, WITH_LYRICS);
        let desktop = vec2(1240., 710.);
        for (scale, mouse) in [(1., true), (0.8, false), (1.4, true)] {
            let ctx = egui::Context::default();
            let lib = Library {
                offline: true,
                discord: false,
                island_scale: scale,
                island_small: false,
                ..Default::default()
            };
            let mut app = App::from_library(lib, false, String::new());
            app.theme(&ctx);
            let run = |app: &mut App, size: Vec2, events| {
                let rect = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut input = egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    focused: true,
                    ..Default::default()
                };
                let vp = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
                vp.inner_rect = Some(rect);
                vp.outer_rect = Some(rect);
                vp.maximized = Some(size == desktop);
                app.raw_input_hook(&ctx, &mut input);
                ctx.run(input, |ctx| app.render(ctx))
            };
            run(&mut app, desktop, vec![]);
            app.enter_island(&ctx);
            for _ in 0..4 {
                run(&mut app, pill, vec![]);
            }
            let output = if mouse {
                let pos = pos2(WIDTH - 37., 30.);
                let press = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                run(
                    &mut app,
                    pill,
                    vec![egui::Event::PointerMoved(pos), press(true)],
                );
                run(&mut app, pill, vec![press(false)])
            } else {
                run(
                    &mut app,
                    pill,
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                )
            };
            assert!(app.island.is_none() && app.restoring.is_some());
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::InnerSize(..))));
            assert!(!commands.contains(&ViewportCommand::Decorations(true)));
            assert!(!output.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="AgaDev Music")
            ));
            let stale = run(&mut app, pill, vec![]);
            assert!(!stale.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Decorations(true)));
            let full = run(&mut app, desktop, vec![]);
            let commands = &full.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(commands.contains(&ViewportCommand::Decorations(false)));
            assert!(!commands.contains(&ViewportCommand::Decorations(true)));
            assert!(commands.contains(&ViewportCommand::Resizable(true)));
            assert!(commands.contains(&ViewportCommand::InnerSize(desktop)));
            assert!(commands.contains(&ViewportCommand::Maximized(true)));
            assert!(full
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Home")));
            assert!(app.restoring.as_ref().unwrap().drawn);
            run(&mut app, desktop, vec![]);
            assert!(app.restoring.is_none());
        }
    }

    #[test]
    fn small_pill_opens_on_hover() {
        assert_eq!(target_size(true, false, true), SMALL);
        assert_eq!(target_size(true, true, true), vec2(WIDTH, WITH_LYRICS));
        assert_eq!(target_size(false, false, false), vec2(WIDTH, PLAIN));
    }
}
