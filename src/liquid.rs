//! Desktop-only styling. Panel-local visuals leave the mini player, island
//! and saved Default appearance independent of this layout.
use super::*;

#[cfg(test)]
#[path = "liquid_tests.rs"]
mod tests;

// Existing libraries only stored the enable flag. Keep their original
// appearance until the user explicitly opts in to the new design.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum GlassVersion {
    #[default]
    V1,
    V2,
}

pub(crate) const BASE: Color32 = Color32::from_rgb(13, 14, 17);
pub(crate) const SIDE: Color32 = Color32::from_rgb(28, 30, 33);
pub(super) const MINT: Color32 = Color32::from_rgb(145, 231, 196);
pub(super) const RAIL: f32 = 228.;
const INK: Color32 = Color32::from_rgb(246, 246, 248);
const MUTED: Color32 = Color32::from_rgb(195, 196, 201);
const CONTROL: Color32 = Color32::from_rgb(42, 45, 49);
const HOVER: Color32 = Color32::from_rgb(60, 64, 69);

pub(super) fn rule() -> Stroke {
    Stroke::new(1_f32, Color32::from_rgb(57, 59, 63))
}

// Paint the same pool of light through the header and content clips.
pub(super) fn daylight(ui: &Ui, area: Rect) {
    let painter = ui.painter().with_clip_rect(area);
    let origin = pos2(area.left() + 42., ui.ctx().screen_rect().top() + 69.);
    lyric_view::glow(
        &painter,
        origin,
        vec2(343., 243.),
        Color32::from_rgb(75, 96, 112),
        18,
    );
}

pub(super) fn sidebar_surface(ui: &Ui, area: Rect) {
    let painter = ui.painter().with_clip_rect(area);
    lyric_view::glow(
        &painter,
        area.min + vec2(area.width() * 0.72, 145.),
        vec2(205., 350.),
        Color32::from_rgb(84, 103, 118),
        23,
    );
    lyric_view::glow(
        &painter,
        area.left_center() + vec2(12., 25.),
        vec2(192., 302.),
        Color32::from_rgb(96, 99, 99),
        12,
    );
    painter.vline(area.right() - 0.5, area.y_range(), rule());
}

// A few horizontal strips follow the rounded corners. Their opacity falls
// off rapidly at the top lip, leaving the middle clear for text and icons.
fn reflection(rect: Rect, radius: f32, strength: u8) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    let stops = [
        (0., 1.),
        (1., 0.35),
        (3., 0.22),
        (6., 0.14),
        (radius, 0.09),
        (rect.height() * 0.64, 0.),
    ];
    for (index, (depth, intensity)) in stops.into_iter().enumerate() {
        let inset = radius - (radius * radius - (radius - depth).max(0.).powi(2)).sqrt();
        let y = rect.top() + depth;
        let alpha = (strength as f32 * intensity) as u8;
        mesh.colored_vertex(
            pos2(rect.left() + inset, y),
            Color32::WHITE.gamma_multiply_u8(alpha),
        );
        mesh.colored_vertex(
            pos2(rect.right() - inset, y),
            Color32::WHITE.gamma_multiply_u8(alpha / 2),
        );
        if index > 0 {
            let i = (index * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i, i - 1, i + 1);
        }
    }
    mesh.into()
}

pub(super) fn control_surface(rect: Rect, selected: bool) -> egui::Shape {
    let shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(68),
    };
    let tint = if selected {
        Color32::from_rgba_unmultiplied(65, 70, 74, 151)
    } else {
        Color32::from_rgba_unmultiplied(42, 45, 49, 154)
    };
    egui::Shape::Vec(vec![
        shadow.as_shape(rect, 10).into(),
        egui::Shape::rect_filled(rect, 10, tint),
        reflection(rect, 10., 85),
        egui::Shape::rect_stroke(
            rect,
            10,
            Stroke::new(1_f32, Color32::WHITE.gamma_multiply_u8(24)),
            egui::StrokeKind::Inside,
        ),
    ])
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(fonts::LYRIC.into()))
}

pub(crate) fn style(ui: &mut Ui) {
    let style = ui.style_mut();
    style
        .text_styles
        .insert(egui::TextStyle::Heading, bold(23.));
    let v = &mut style.visuals;
    if !v.dark_mode {
        *v = egui::Visuals::dark();
    }
    v.panel_fill = SIDE;
    v.window_fill = SIDE;
    v.extreme_bg_color = BASE;
    v.faint_bg_color = CONTROL;
    v.selection.bg_fill = Color32::from_rgb(57, 75, 70);
    v.selection.stroke = Stroke::new(1_f32, MINT);
    v.hyperlink_color = MINT;
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.noninteractive.bg_stroke = rule();
    v.widgets.noninteractive.weak_bg_fill = Color32::from_gray(115);
    for (state, fill) in [
        (&mut v.widgets.inactive, CONTROL),
        (&mut v.widgets.hovered, HOVER),
        (&mut v.widgets.active, HOVER),
        (&mut v.widgets.open, HOVER),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke.color = INK;
        state.corner_radius = 6.into();
    }
}

pub(super) fn rail_button(ui: &mut Ui, title: &str, glass: bool) -> bool {
    if !glass {
        return ui.button(title).clicked();
    }
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(r, 6., CONTROL);
    }
    icon(
        ui,
        Rect::from_center_size(r.left_center() + vec2(21., 0.), Vec2::splat(20.)),
        title,
        INK,
    );
    ui.painter().text(
        r.left_center() + vec2(44., 0.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(15.),
        INK,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn caption(ui: &Ui, area: Rect, title: &str, artist: &str) {
    let r = Rect::from_min_size(area.left_center() - vec2(0., 20.), vec2(area.width(), 20.));
    font_line(ui, r, title, bold(15.), INK);
    line(ui, r.translate(vec2(0., 22.)), artist, 13.5, MUTED);
}

fn playback_indicator(ui: &Ui, center: egui::Pos2, interval: Option<Duration>, accent: Color32) {
    let bounds = Rect::from_center_size(center, vec2(17., 20.));
    if !ui.is_rect_visible(bounds) {
        return;
    }
    let time = if let Some(interval) = interval {
        rendering::after(ui.ctx(), interval);
        Some(ui.input(|i| i.time) as f32)
    } else {
        None
    };
    for (i, resting) in [5., 9., 7., 4.].into_iter().enumerate() {
        let phase = i as f32;
        let height = time.map_or(resting, |t| {
            4. + 13. * (t * (5. + phase * 1.7) + phase).sin().abs()
        });
        let bar = Rect::from_center_size(center + vec2((phase - 1.5) * 4.5, 0.), vec2(2.6, height));
        ui.painter().rect_filled(bar, 1., accent);
    }
}

pub(super) fn player_surface(
    ui: &Ui,
    area: Rect,
    accent: Option<Color32>,
    theme: &home::GlassTheme,
) {
    let surface = Rect::from_min_max(area.min + vec2(4., 9.), area.max - vec2(4., 4.));
    let painter = ui.painter();
    painter.rect_filled(surface, 11., theme.panel(Color32::from_rgb(36, 37, 40)));
    if let Some(color) = accent {
        lyric_view::glow(
            &painter.with_clip_rect(surface.shrink(2.)),
            surface.left_center() + vec2(71., -5.),
            vec2(263., 74.),
            color,
            26,
        );
    }
    painter.add(reflection(surface, 11., 135));
    painter.rect_stroke(
        surface,
        11.,
        Stroke::new(1_f32, Color32::WHITE.gamma_multiply_u8(29)),
        egui::StrokeKind::Inside,
    );
}

pub(super) fn like(app: &mut App, ui: &Ui, at: egui::Pos2, id: usize) {
    let r = Rect::from_center_size(at, Vec2::splat(32.));
    let active = app.library.favorites.contains(&id);
    let resp = ui.interact(r, ui.id().with(("like", id)), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(at, 16., HOVER);
    }
    icon(
        ui,
        r,
        "Favorites",
        if active { app.desktop_accent() } else { INK },
    );
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if active {
            "Remove from favorites"
        } else {
            "Add to favorites"
        })
        .clicked()
    {
        app.library.toggle_favorite(id);
        app.save();
    }
}

impl App {
    pub(crate) fn liquid(&self) -> bool {
        self.library.liquid_glass && !self.mini && self.island.is_none()
    }

    pub(crate) fn liquid_v2(&self) -> bool {
        self.liquid() && self.library.glass_version == GlassVersion::V2
    }

    pub(crate) fn desktop_accent(&self) -> Color32 {
        if self.liquid_v2() {
            self.library.glass_theme.finish().accent()
        } else if self.liquid() {
            MINT
        } else {
            self.accent()
        }
    }

    pub(super) fn interface_selector(&mut self, ui: &mut Ui) {
        let current = self
            .library
            .liquid_glass
            .then_some(self.library.glass_version);
        let mut choice = current;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Tampilan aplikasi").strong().size(18.));
            ui.selectable_value(&mut choice, None, "Default");
            ui.selectable_value(&mut choice, Some(GlassVersion::V1), "Liquid Glass V1");
            ui.selectable_value(&mut choice, Some(GlassVersion::V2), "Liquid Glass V2");
        });
        if choice.is_some() {
            ui.weak(
                "V1 dan V2 memakai latar Liquid Glass yang sama. Latar Default disimpan terpisah.",
            );
        }
        if current != choice {
            self.library.liquid_glass = choice.is_some();
            if let Some(version) = choice {
                self.library.glass_version = version;
            }
            self.save();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn liquid_track(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        id: usize,
        ids: &[usize],
        playlist: Option<usize>,
        t: &Track,
    ) {
        // The shared list reserves one extra row on each side. Custom text
        // painters do not automatically skip those offscreen rows.
        if !ui.is_rect_visible(r) {
            return;
        }
        let center = r.center().y;
        let row = Rect::from_min_max(r.min, r.max - vec2(90., 0.));
        let response = ui
            .interact(row, ui.id().with("play"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hover = response.hovered();
        let v2 = self.liquid_v2();
        if !v2 {
            if hover {
                ui.painter().rect_filled(r, 6., CONTROL);
            }
            ui.painter().hline(r.x_range(), r.bottom() + 4., rule());
        }
        let cover = Rect::from_center_size(
            pos2(r.left() + 28., center),
            Vec2::splat(if v2 { r.height().min(42.) } else { 50. }),
        );
        self.art(ui, cover, Some(stream::cover(&t.path)), &t.title);
        if hover {
            ui.painter()
                .rect_filled(cover, 6., Color32::from_black_alpha(130));
            icon(ui, cover, "Play", INK);
        }
        let duration = ui.painter().text(
            row.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            clock(t.seconds),
            FontId::proportional(14.),
            MUTED,
        );
        if self.current == Some(id) {
            playback_indicator(
                ui,
                pos2(duration.left() - 17., center),
                (self.playing() && !self.reconnecting())
                    .then(|| self.performance.desktop_interval(rendering::MOTION)),
                self.desktop_accent(),
            );
        }
        caption(
            ui,
            Rect::from_min_max(
                pos2(cover.right() + 14., r.top()),
                pos2(duration.left() - 32., r.bottom()),
            ),
            &t.title,
            &t.artist,
        );
        self.song_menu(&response, SongRow::Library(id));
        if response.clicked() {
            self.play_list(ids.to_vec(), id);
        }
        like(self, ui, pos2(r.right() - 65., center), id);
        let menu = Rect::from_center_size(pos2(r.right() - 21., center), vec2(40., 32.));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(menu)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().button_padding = vec2(8., 3.);
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.menu_button(RichText::new("•••").size(13.), |ui| {
                    self.track_options(ui, id, playlist);
                })
                .response
                .on_hover_text("More");
            },
        );
    }

    pub(super) fn liquid_tile(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        image: Key,
        title: &str,
        subtitle: &str,
        action: &str,
    ) {
        let r = response.rect;
        let size = (r.height() - 6.).min(50.);
        let thumb = Rect::from_center_size(
            r.left_center() + vec2(size / 2. + 3., 0.),
            Vec2::splat(size),
        );
        if response.hovered() {
            ui.painter().rect_filled(r, 6., CONTROL);
        }
        self.art(ui, thumb, Some(image), title);
        if response.hovered() {
            ui.painter()
                .rect_filled(thumb, 6., Color32::from_black_alpha(135));
            icon(ui, thumb, action, INK);
        }
        caption(
            ui,
            Rect::from_min_max(pos2(thumb.right() + 13., r.top()), r.max - vec2(7., 0.)),
            title,
            subtitle.split(['•', '·']).next().unwrap_or(subtitle).trim(),
        );
    }
}
