//! Liquid Glass V2 uses a fixed stage and an independently scrolling lyrics pane.
//! Keep native video bounds stable while lyrics or their controls change.
use super::*;

const INK: Color32 = Color32::from_rgb(249, 251, 255);
const SECONDARY: Color32 = Color32::from_rgb(210, 217, 230);
const GLASS: Color32 = Color32::from_rgb(21, 27, 43);

pub(super) fn back_button(ui: &mut Ui, finish: liquid_v2::Finish) -> bool {
    let (rect, button) = ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
    let fill = if button.hovered() { 96 } else { 38 };
    let p = ui.painter();
    p.add(finish.surface(rect, 17, INK.gamma_multiply_u8(fill)));
    let c = rect.center();
    p.add(egui::Shape::line(
        vec![c + vec2(-6., -2.), c + vec2(0., 4.), c + vec2(6., -2.)],
        Stroke::new(1.8_f32, INK),
    ));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Back"));
    ui.add_space(4.);
    ui.label(
        RichText::new("Now Playing")
            .font(liquid::bold(17.))
            .color(INK),
    );
    button
        .on_hover_text("Kembali")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

struct Stage {
    media: Rect,
    lyrics: Rect,
}

fn stage(area: Rect, video: bool) -> Stage {
    let w = area.width();
    let gap = (w * 0.038).clamp(22., 76.);
    let column = if video {
        (w * 0.53).max(356. + gap).min(w - 220.)
    } else {
        w * 0.447
    };
    let room = (area.height() - 140.).max(90.);
    let width = (column - gap)
        .min(if video {
            (room * 16. / 9.).min(900.)
        } else {
            room.min(560.)
        })
        .floor();
    let height = if video { width * 9. / 16. } else { width };
    let center = pos2(
        area.left() + column * 0.5 - gap * 0.12,
        area.center().y - 50.,
    );
    let media = Rect::from_center_size(center, vec2(width, height));
    let lyrics = Rect::from_min_max(pos2(area.left() + column, area.top()), area.max);
    Stage { media, lyrics }
}

impl App {
    pub(super) fn now_playing_v2(&mut self, ui: &mut Ui) {
        let Some(id) = self.current.filter(|&i| i < self.library.tracks.len()) else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Pilih lagu dari Home, Search, atau Library.").size(19.));
            });
            return;
        };
        let mut area = ui.available_rect_before_wrap();
        area.min.y += 12.;
        area.max.y -= 5.;
        if area.width() < 420. || area.height() < 250. {
            ScrollArea::vertical()
                .id_salt("compact-playing")
                .show(ui, |ui| self.now_playing(ui));
            return;
        }
        // Keep long lines readable even on ultrawide displays.
        area = Rect::from_center_size(area.center(), area.size().min(vec2(1700., 1000.)));
        let has_video = self.video_source(id, ui.ctx()).is_some();
        let selector_top = area.top();
        if has_video {
            area.min.y += 38.;
            let controls = Rect::from_min_size(
                pos2(area.left() + 2., selector_top),
                vec2(area.width() * 0.44, 32.),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
                self.video_mode_switch(ui, id);
            });
        }
        let video = self.video_candidate(id, ui.ctx());
        let Stage { media, mut lyrics } = stage(area, video.is_some());
        lyrics.min.y = selector_top;
        self.v2_media(ui, id, media, video);

        let p = ui.painter();
        p.rect_filled(lyrics, 22., Color32::from_black_alpha(70));
        p.add(self.library.glass_theme.finish().panel(lyrics, 22, GLASS));
        let pad = (lyrics.width() * 0.055).clamp(14., 40.);
        let inner = lyrics.shrink2(vec2(pad, (pad * 0.78).min(26.)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_clip_rect(inner.intersect(ui.clip_rect()));
            self.lyrics_view(ui, id);
        });
    }

    fn v2_media(&mut self, ui: &mut Ui, id: usize, rect: Rect, video: Option<String>) {
        let is_video = video.is_some();
        let p = ui.painter();
        let frame = rect.expand(5.);
        let shadow = egui::epaint::Shadow {
            offset: [0, 12],
            blur: 34,
            spread: 1,
            color: Color32::from_black_alpha(95),
        };
        // WebView2 paints square corners, unlike a rounded album texture.
        let radius = if is_video { 9 } else { 21 };
        p.add(shadow.as_shape(frame, radius));
        p.add(
            self.library
                .glass_theme
                .finish()
                .surface(frame, radius, INK.gamma_multiply_u8(25)),
        );
        if let Some(video) = video {
            self.video.reserve(id, video, rect, ui.clip_rect());
            p.rect_filled(rect, 0., Color32::BLACK);
            if !self.video.started() {
                self.now_playing_art(
                    ui,
                    id,
                    Rect::from_center_size(rect.center(), Vec2::splat(rect.height())),
                    0,
                );
            }
        } else {
            self.now_playing_art(ui, id, rect, 16);
            let resp = ui.interact(rect, ui.id().with(("now-cover", id)), Sense::click());
            self.song_menu(&resp, SongRow::Library(id));
        }
        let track = &self.library.tracks[id];
        let head = rect.left_bottom() + vec2(0., 20.);
        let details = if is_video { "YouTube" } else { &track.album };
        let width = rect.width();
        let size = (width * 0.068).clamp(21., 30.);
        let mut job = egui::text::LayoutJob::simple_singleline(
            track.title.replace(['\n', '\r'], " "),
            liquid::bold(size),
            INK,
        );
        job.wrap.max_width = (width - 49.).max(50.);
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        let title = p.layout_job(job);
        let byline = head + vec2(0., title.size().y + 5.);
        p.galley(head, title, INK);
        let info = match (
            track.artist.is_empty(),
            details.is_empty() || details == track.artist,
        ) {
            (false, false) => format!("{}  ·  {details}", track.artist),
            (true, _) => details.to_owned(),
            _ => track.artist.clone(),
        };
        line(
            ui,
            Rect::from_min_size(byline, vec2(width, 23.)),
            &info,
            17.,
            SECONDARY,
        );
        ui.interact(
            Rect::from_min_max(head, byline + vec2(width - 43., 22.)),
            ui.id().with("track-info"),
            Sense::hover(),
        )
        .on_hover_text_at_pointer(format!("{}\n{info}", track.title));
        let like = head + vec2(width - 16., size * 0.65);
        p.circle_filled(like, 17., INK.gamma_multiply_u8(24));
        liquid::like(self, ui, like, id);
    }

    pub(super) fn v2_lyrics(&mut self, ui: &mut Ui, id: usize, mut offset: f32) {
        if self.sync.is_some() {
            ScrollArea::vertical()
                .id_salt("sync-v2")
                .show(ui, |ui| self.sync_view(ui));
            return;
        }
        let key = ui.id().with("lyrics-controls");
        let mut expanded = ui.data(|m| m.get_temp::<bool>(key)).unwrap_or(false);
        let empty = self.lyrics.is_empty();
        ui.horizontal(|ui| {
            let (symbol, _) = ui.allocate_exact_size(vec2(20., 32.), Sense::hover());
            icon(ui, symbol, "Lyrics", self.desktop_accent());
            ui.label(RichText::new("Lyrics").font(liquid::bold(21.)).color(INK));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if empty {
                    if !self.library.offline && ui.button("Cari ulang").clicked() {
                        self.reload_lyrics();
                    }
                } else if lyric_toggle(ui, expanded, self.library.glass_theme.finish()) {
                    expanded = !expanded;
                    ui.data_mut(|m| m.insert_temp(key, expanded));
                }
            });
        });
        ui.add_space(10.);
        let top = ui.cursor().top();
        ui.painter().hline(
            ui.max_rect().x_range(),
            top,
            Stroke::new(1_f32, INK.gamma_multiply_u8(35)),
        );
        ui.add_space(14.);
        if self.lyrics.is_empty() {
            self.v2_missing_lyrics(ui);
            return;
        }
        if expanded {
            ScrollArea::vertical()
                .id_salt("lyric-settings-v2")
                .max_height(ui.available_height() * 0.53)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| self.lyric_controls(ui, id, &mut offset));
                    self.lyric_options(ui);
                    if !self.lyrics_online.source.is_empty() {
                        ui.weak(&self.lyrics_online.source);
                    }
                });
            ui.add_space(12.);
        } else {
            self.prepare_readings(ui.ctx());
        }
        if ui.available_height() > 1. && !self.lyrics.is_empty() {
            self.lyrics_body(ui, id, offset);
        }
    }

    fn v2_missing_lyrics(&mut self, ui: &mut Ui) {
        if self.lyrics_online.loading() || self.waiting.is_some() {
            ui.horizontal(|ui| {
                rendering::spinner(ui);
                ui.label(if self.lyrics_online.loading() {
                    "Mencari lirik…"
                } else {
                    "Memuat lagu…"
                });
            });
            return;
        }
        ScrollArea::vertical()
            .id_salt("missing-lyrics-v2")
            .show(ui, |ui| {
                ui.add_space(10.);
                ui.label(RichText::new("Lirik tidak ditemukan.").font(liquid::bold(19.)));
                ui.label(
                    RichText::new("Kamu bisa menaruh file .lrc atau .txt di samping file lagu.")
                        .color(SECONDARY),
                );
                let start = self.upcoming_start();
                let end = (start + 3).min(self.queue.len());
                if start == end || self.show_queue {
                    return;
                }
                ui.add_space(32.);
                ui.label(RichText::new("Up next").font(liquid::bold(18.)));
                ui.add_space(5.);
                for index in start..end {
                    let id = self.queue[index];
                    let Some((name, artist)) = self.library.queue_meta(id) else {
                        continue;
                    };
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 57.), Sense::click());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let p = ui.painter();
                    if response.hovered() {
                        p.rect_filled(row, 10., INK.gamma_multiply_u8(16));
                    }
                    let art =
                        Rect::from_center_size(row.left_center() + vec2(26., 0.), Vec2::splat(42.));
                    let label = Rect::from_min_size(
                        art.right_top() + vec2(12., 1.),
                        vec2((row.width() - 96.).max(10.), 20.),
                    );
                    font_line(ui, label, name, liquid::bold(15.), INK);
                    line(ui, label.translate(vec2(0., 21.)), artist, 14., SECONDARY);
                    icon(
                        ui,
                        Rect::from_center_size(
                            row.right_center() - vec2(18., 0.),
                            Vec2::splat(22.),
                        ),
                        "Play",
                        self.desktop_accent(),
                    );
                    let name = name.to_owned();
                    self.rounded_art(ui, art, self.library.queue_cover(id), &name, 7);
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(name)
                        .clicked()
                    {
                        self.play_queue(index);
                        break;
                    }
                }
            });
    }
}

fn lyric_toggle(ui: &mut Ui, open: bool, finish: liquid_v2::Finish) -> bool {
    let compact = ui.available_width() < 134.;
    let (rect, button) =
        ui.allocate_exact_size(vec2(if compact { 32. } else { 112. }, 32.), Sense::click());
    let p = ui.painter();
    let tint = if open { finish.accent() } else { INK };
    p.add(finish.surface(
        rect,
        16,
        tint.gamma_multiply_u8(if open || button.hovered() { 46 } else { 19 }),
    ));
    icon(
        ui,
        Rect::from_center_size(
            rect.left_center() + vec2(if compact { 16. } else { 21. }, 0.),
            Vec2::splat(20.),
        ),
        "Sound",
        tint,
    );
    if !compact {
        p.text(
            rect.center() + vec2(11., 0.),
            Align2::CENTER_CENTER,
            "Atur lirik",
            FontId::proportional(14.),
            tint,
        );
    }
    button.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, open, "Atur lirik")
    });
    button
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Atur lirik")
        .clicked()
}

#[test]
fn cover_and_native_video_stay_clear_of_lyrics_and_player() {
    for (w, h) in [
        (632., 442.),
        (712., 468.),
        (992., 475.),
        (1232., 627.),
        (1700., 1000.),
    ] {
        let area = Rect::from_min_size(pos2(24., 65.), vec2(w, h));
        for video in [false, true] {
            let Stage { media, lyrics } = stage(area, video);
            assert!(area.contains_rect(media.expand(5.)) && area.contains_rect(lyrics));
            assert!(media.right() + 10. < lyrics.left());
            assert!(media.bottom() + 119. <= area.bottom());
            if video {
                assert!(media.width() >= 356.);
                assert!((media.height() * 16. - media.width() * 9.).abs() < 0.01);
            } else {
                assert_eq!(media.width(), media.height());
                if w > 1200. {
                    assert!(media.width() > 325.);
                }
            }
        }
    }
}
