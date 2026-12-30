//! Cinema mode gives the existing child player the whole client area.
use super::*;

const HIDE_AFTER: f64 = 2.5;
const BAR_HEIGHT: f32 = 54.;

pub(super) struct Cinema {
    last_motion: f64,
    was_fullscreen: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_only_and_island_cannot_enter_cinema() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.page = Page::NowPlaying;
        app.set_cinema(&ctx, true);
        assert!(app.cinema.is_none());
        app.enter_island(&ctx);
        app.set_cinema(&ctx, true);
        assert!(!app.cinema_ui(&ctx));
        assert!(app.island.is_some());
    }
}

impl App {
    pub(super) fn set_cinema(&mut self, ctx: &egui::Context, enabled: bool) {
        if enabled == self.cinema.is_some() {
            return;
        }
        if enabled {
            if self.page != Page::NowPlaying
                || !self.video.started()
                || self.mini
                || self.island.is_some()
                || self.picker.is_some()
                || self.library.offline
            {
                return;
            }
            let (now, was_fullscreen) =
                ctx.input(|i| (i.time, i.viewport().fullscreen == Some(true)));
            self.cinema = Some(Cinema {
                last_motion: now,
                was_fullscreen,
            });
            if !was_fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        } else if let Some(old) = self.cinema.take() {
            if !old.was_fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        self.video.cinema_mode(enabled);
        ctx.request_repaint();
    }

    pub(super) fn cinema_motion(&mut self, ctx: &egui::Context) {
        if let Some(mode) = &mut self.cinema {
            mode.last_motion = ctx.input(|i| i.time);
        }
    }

    pub(super) fn cinema_ui(&mut self, ctx: &egui::Context) -> bool {
        if self.cinema.is_none() {
            return false;
        }
        let track = self.current.filter(|_| {
            self.video.started()
                && self.page == Page::NowPlaying
                && self.island.is_none()
                && !self.mini
                && self.picker.is_none()
                && !ctx.input(|i| i.viewport().minimized.unwrap_or(false))
        });
        let Some((track, id)) =
            track.and_then(|track| self.video_candidate(track, ctx).map(|id| (track, id)))
        else {
            self.set_cinema(ctx, false);
            return false;
        };
        let mode = self.cinema.as_mut().unwrap();
        let now = ctx.input(|i| {
            if i.pointer.delta() != Vec2::ZERO
                || i.pointer.any_down()
                || i.events
                    .iter()
                    .any(|ev| matches!(ev, egui::Event::Key { pressed: true, .. }))
            {
                mode.last_motion = i.time;
            }
            i.time
        });
        let remaining = HIDE_AFTER - (now - mode.last_motion);
        let show = remaining > 0.;
        if show {
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
        }
        let amount = ctx.animate_bool_with_time(egui::Id::new("cinema_bar"), show, 0.16);
        let screen = ctx.screen_rect();
        let top = (BAR_HEIGHT * amount).round();
        let mut video_rect = screen;
        video_rect.min.y += top;
        self.video.reserve(track, id, video_rect, screen);

        // WebView2 renders above egui. Slide the bar into its own strip
        // instead of covering any part of the embedded player's controls.
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                if top <= 0. {
                    return;
                }
                let bar = egui::Rect::from_min_size(
                    screen.min + egui::vec2(0., top - BAR_HEIGHT),
                    egui::vec2(screen.width(), BAR_HEIGHT),
                );
                ui.painter()
                    .rect_filled(bar, 0., Color32::from_rgb(16, 17, 23));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(bar.shrink2(egui::vec2(16., 0.)))
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_clip_rect(bar.intersect(screen));
                        *ui.visuals_mut() = egui::Visuals::dark();
                        let accent = self.accent();
                        if interface::tool(ui, "Previous", false, accent) {
                            self.previous();
                        }
                        let play = if self.playing() { "Pause" } else { "Play" };
                        if interface::tool(ui, play, true, accent) {
                            self.toggle_play();
                        }
                        if interface::tool(ui, "Next", false, accent) {
                            self.next(false);
                        }
                        ui.add_space(12.);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_sized([154., 32.], egui::Button::new("Exit Cinema    Esc"))
                                .clicked()
                            {
                                self.set_cinema(ctx, false);
                            }
                            if let Some(t) = self.library.tracks.get(track) {
                                ui.add_space(10.);
                                ui.add_sized(
                                    ui.available_size(),
                                    egui::Label::new(
                                        RichText::new(format!("{}   ·   {}", t.title, t.artist))
                                            .size(16.)
                                            .color(Color32::WHITE),
                                    )
                                    .halign(Align::Min)
                                    .truncate(),
                                );
                            }
                        });
                    },
                );
            });
        true
    }
}
