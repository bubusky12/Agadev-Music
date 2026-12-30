//! Desktop V2 surfaces. The wallpaper is softened on the image worker.
//! Reflections are lightweight meshes, independent of the render backend.
use super::*;

pub(super) const PLAYER_HEIGHT: f32 = 90.;
pub(super) const RADIUS: u8 = 17;
const WHITE: Color32 = Color32::from_rgb(246, 249, 255);

pub(crate) fn style(ui: &mut Ui) {
    liquid::style(ui);
    let s = ui.style_mut();
    s.text_styles
        .insert(egui::TextStyle::Heading, liquid::bold(25.));
    s.visuals.widgets.noninteractive.bg_stroke = divider();
    s.visuals.widgets.inactive.weak_bg_fill = WHITE.gamma_multiply_u8(24);
    s.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    s.visuals.widgets.inactive.corner_radius = 10.into();
}

fn divider() -> Stroke {
    Stroke::new(1_f32, WHITE.gamma_multiply_u8(43))
}

// A broad reflection below the upper bevel and a faint light return at
// the foot. Follow the circular ends even on the short filter capsules.
pub(crate) fn surface(rect: Rect, radius: u8, fill: Color32) -> egui::Shape {
    let radius = radius.min((rect.width().min(rect.height()) * 0.5) as u8);
    let r = radius as f32;
    let h = rect.height();
    let shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 13,
        spread: 0,
        color: Color32::from_black_alpha(37),
    };
    let mut mesh = egui::Mesh::default();
    let mut strip = |d: f32, left: u8, right: u8| {
        let dy = (r - d.min(h - d)).max(0.);
        let inset = r - (r * r - dy * dy).max(0.).sqrt();
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(
            pos2(rect.left() + inset, rect.top() + d),
            WHITE.gamma_multiply_u8(left),
        );
        mesh.colored_vertex(
            pos2(rect.right() - inset, rect.top() + d),
            WHITE.gamma_multiply_u8(right),
        );
        if i >= 2 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i, i - 1, i + 1);
        }
    };
    strip(0., 114, 34);
    strip(1.1, 44, 12);
    strip(r * 0.35, 24, 5);
    strip(r, 15, 2);
    strip((h * 0.5).min(66.), 2, 1);
    strip(h - r, 1, 7);
    strip(h - r * 0.25, 3, 13);
    strip(h - 1., 4, 22);
    strip(h, 10, 58);
    egui::Shape::Vec(vec![
        shadow.as_shape(rect, radius).into(),
        egui::Shape::rect_filled(rect, radius, fill),
        mesh.into(),
        egui::Shape::rect_stroke(
            rect,
            radius,
            Stroke::new(1_f32, WHITE.gamma_multiply_u8(62)),
            egui::StrokeKind::Inside,
        ),
    ])
}

pub(super) fn selected(rect: Rect) -> egui::Shape {
    surface(
        rect,
        12,
        Color32::from_rgb(135, 204, 199).gamma_multiply_u8(80),
    )
}

pub(super) fn filter(ui: &mut Ui, tag: &str, theme: &home::GlassTheme) -> bool {
    let text = ui
        .painter()
        .layout_no_wrap(tag.to_owned(), FontId::proportional(14.5), WHITE);
    let padding = if ui.max_rect().width() < 825. {
        21.
    } else {
        32.
    };
    let (rect, res) = ui.allocate_exact_size(vec2(text.size().x + padding, 30.), Sense::click());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tag));
    let paint = ui.painter();
    if ui.is_rect_visible(rect) {
        let fill = if res.hovered() {
            Color32::from_rgb(85, 115, 120)
        } else {
            Color32::from_rgb(47, 56, 72)
        };
        paint.add(surface(rect, 15, theme.v2_panel(fill)));
        paint.galley(rect.center() - text.size() * 0.5, text, WHITE);
    }
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn row(ui: &Ui, rect: Rect, first: bool, last: bool, current: bool) {
    let radius = egui::CornerRadius {
        nw: if first { RADIUS } else { 0 },
        ne: if first { RADIUS } else { 0 },
        sw: if last { RADIUS } else { 0 },
        se: if last { RADIUS } else { 0 },
    };
    let p = ui.painter();
    if current || ui.rect_contains_pointer(rect) {
        let color = if current {
            liquid::MINT.gamma_multiply_u8(47)
        } else {
            WHITE.gamma_multiply_u8(17)
        };
        p.rect_filled(rect, radius, color);
    }
    if !last {
        p.hline(rect.shrink(11.).x_range(), rect.bottom(), divider());
    }
}

impl App {
    pub(super) fn album_shelf(&mut self, ui: &mut Ui, ids: &[usize]) {
        let width = ui.available_width();
        let n = ((width + 18.) / 182.).floor().clamp(2., 8.);
        let gap = (width * 0.024).clamp(14., 30.);
        let side = ((width - (n - 1.) * gap) / n).floor().clamp(96., 205.);
        ScrollArea::horizontal()
            .id_salt("glass-v2-artists")
            .show(ui, |ui| {
                virtual_lists::strip(
                    ui,
                    ids.len(),
                    vec2(side, side + 48.),
                    vec2(gap, 0.),
                    1,
                    |ui, i, slot, rect| {
                        let id = ids[i];
                        let Some(t) = self.library.tracks.get(id) else {
                            return;
                        };
                        let key = stream::cover(&t.path);
                        let title_text = t.title.clone();
                        let artist = t.artist.clone();
                        let response = ui
                            .interact(rect, slot.with(id), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{}\n{}\nKlik kanan untuk opsi lagu",
                                t.title, t.artist
                            ));
                        let art = Rect::from_min_size(rect.min, Vec2::splat(side));
                        let p = ui.painter();
                        let shadow = egui::epaint::Shadow {
                            offset: [0, 4],
                            blur: 12,
                            spread: 0,
                            color: Color32::from_black_alpha(77),
                        };
                        p.add(shadow.as_shape(art, 12));
                        self.rounded_art(ui, art, Some(key), &title_text, 12);
                        if response.hovered() {
                            p.rect_filled(art, 12., Color32::from_black_alpha(80));
                            let play = Rect::from_center_size(art.center(), Vec2::splat(42.));
                            p.circle_filled(play.center(), 21., WHITE);
                            icon(ui, play, "Play", liquid::BASE);
                        }
                        p.rect_stroke(
                            art,
                            12.,
                            Stroke::new(1_f32, WHITE.gamma_multiply_u8(54)),
                            egui::StrokeKind::Inside,
                        );
                        let title =
                            Rect::from_min_size(art.left_bottom() + vec2(0., 7.), vec2(side, 19.));
                        font_line(ui, title, &title_text, liquid::bold(15.), WHITE);
                        line(
                            ui,
                            title.translate(vec2(0., 21.)),
                            &artist,
                            13.5,
                            Color32::from_gray(211),
                        );
                        self.song_menu(&response, SongRow::Library(id));
                        if response.clicked() {
                            self.play_list(ids.to_vec(), id);
                        }
                    },
                );
            });
    }
}
