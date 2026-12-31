use super::*;
use crate::art::Key;
use egui::{pos2, vec2, Button, Rect, ScrollArea, TextEdit, Ui};

#[path = "daily_card.rs"]
mod daily_card;
#[path = "discovery.rs"]
pub(super) mod discovery;
#[path = "liquid.rs"]
pub(super) mod liquid;
#[path = "liquid_v2.rs"]
pub(super) mod liquid_v2;
#[path = "live_search.rs"]
pub(super) mod live_search;
#[path = "mini_player.rs"]
pub(super) mod mini_player;
#[path = "now_playing_v2.rs"]
mod now_playing_v2;
#[path = "smart_playlists.rs"]
pub(super) mod smart_playlists;
#[path = "virtual_lists.rs"]
pub(super) mod virtual_lists;
#[path = "window_controls.rs"]
pub(super) mod window_controls;
pub(super) use virtual_lists::ListCache;

pub(super) const BRAND_ICON: &str = "agadev-brand-icon";

/// Only the rows shown on Home. Invalidate when the library changes.
pub(super) struct HomeRows {
    count: usize,
    mix: Vec<usize>,
    local: Vec<usize>,
}

#[derive(Clone, Copy)]
enum SongRow<'a> {
    Catalog(&'a Item),
    Library(usize),
}

enum SongAction {
    Next,
    Queue,
    Favorite,
    Playlist(usize),
    CreatePlaylist(String),
}

pub(super) fn icon(ui: &Ui, r: Rect, what: &str, color: Color32) {
    let p = ui.painter();
    let c = r.center();
    let q = |x: f32, y: f32| c + vec2(x, y);
    let pen = Stroke::new(1.65_f32, color);
    let path = |a: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            a.iter().map(|&(x, y)| q(x, y)).collect(),
            pen,
        ))
    };
    let tri = |a: &[(f32, f32)]| {
        p.add(egui::Shape::convex_polygon(
            a.iter().map(|&(x, y)| q(x, y)).collect(),
            color,
            Stroke::NONE,
        ))
    };
    match what {
        "Import folder" => {
            path(&[
                (-8., 6.),
                (-8., -6.),
                (-2., -6.),
                (0., -3.),
                (8., -3.),
                (8., 6.),
                (-8., 6.),
            ]);
        }
        "Import audio" => {
            path(&[(-4., 5.), (-4., -5.), (6., -7.), (6., 3.)]);
            p.circle_filled(q(-6., 5.), 2.5, color);
            p.circle_filled(q(4., 3.), 2.5, color);
        }
        "YouTube playlists" => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(18., 13.)),
                3.,
                pen,
                egui::StrokeKind::Inside,
            );
            tri(&[(-2., -3.), (3., 0.), (-2., 3.)]);
        }
        "Liked videos" => {
            path(&[
                (-5., -1.),
                (-2., -3.),
                (0., -8.),
                (2., -8.),
                (3., -6.),
                (2., -2.),
                (7., -2.),
                (8., 0.),
                (6., 6.),
                (4., 7.),
                (-5., 7.),
                (-5., -1.),
                (-8., -1.),
                (-8., 7.),
                (-5., 7.),
            ]);
        }
        "Home" => {
            path(&[
                (-8., -1.),
                (0., -8.),
                (8., -1.),
                (8., 7.),
                (2., 7.),
                (2., 2.),
                (-2., 2.),
                (-2., 7.),
                (-8., 7.),
                (-8., -1.),
            ]);
        }
        "Explore" => {
            p.circle_stroke(c, 8., pen);
            tri(&[(-4., 4.), (-1., -1.), (4., -4.), (1., 1.)]);
        }
        "Library" => {
            for i in [-7., -3., 1., 6.] {
                path(&[(i, -7.), (i + if i == 6. { 3. } else { 0. }, 7.)]);
            }
        }
        "Account" => {
            p.circle_stroke(q(0., -4.), 3.5, pen);
            path(&[
                (-7., 7.),
                (-6., 3.),
                (-3., 1.),
                (3., 1.),
                (6., 3.),
                (7., 7.),
            ]);
        }
        "Settings" => {
            p.circle_stroke(c, 5.7, pen);
            p.circle_filled(c, 2., color);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + v * 6., c + v * 8.6], pen);
            }
        }
        "Sound" => {
            for (i, y) in [-3., 4., -1.].into_iter().enumerate() {
                let x = (i as f32 - 1.) * 6.;
                path(&[(x, -8.), (x, 8.)]);
                p.circle_filled(q(x, y), 2.4, color);
            }
        }
        "Search" => {
            p.circle_stroke(q(-2., -2.), 5.5, pen);
            path(&[(2., 2.), (7., 7.)]);
        }
        "Menu" | "Queue" => {
            for y in [-5., 0., 5.] {
                path(&[(-7., y), (7., y)]);
            }
        }
        "More" => {
            for y in [-5., 0., 5.] {
                p.circle_filled(q(0., y), 1.35, color);
            }
        }
        "Back" | "Forward" => {
            let x = if what == "Back" { -3. } else { 3. };
            path(&[(-x, -6.), (x, 0.), (-x, 6.)]);
        }
        "Previous" | "Next" => {
            let x = if what == "Next" { 6. } else { -6. };
            tri(&[(-x, -7.), (x - 0.25 * x, 0.), (-x, 7.)]);
            path(&[(x, -7.), (x, 7.)]);
        }
        "Play" => {
            tri(&[(-4., -8.), (8., 0.), (-4., 8.)]);
        }
        "Pause" => {
            for x in [-3.5, 3.5] {
                p.rect_filled(Rect::from_center_size(q(x, 0.), vec2(4., 14.)), 1., color);
            }
        }
        "Repeat" | "Repeat one" => {
            path(&[(-8., 0.), (-8., -3.), (-6., -5.), (7., -5.), (4., -8.)]);
            path(&[(8., 0.), (8., 3.), (6., 5.), (-7., 5.), (-4., 8.)]);
            if what == "Repeat one" {
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    "1",
                    FontId::proportional(9.),
                    color,
                );
            }
        }
        "Shuffle" | "Smart Shuffle" => {
            path(&[(-8., -5.), (-5., -5.), (4., 5.), (8., 5.), (5., 2.)]);
            path(&[(-8., 5.), (-5., 5.), (4., -5.), (8., -5.), (5., -8.)]);
            if what == "Smart Shuffle" {
                path(&[
                    (-2., -11.),
                    (-1., -8.),
                    (1., -7.),
                    (-1., -6.),
                    (-2., -4.),
                    (-3., -6.),
                    (-5., -7.),
                    (-3., -8.),
                    (-2., -11.),
                ]);
            }
        }
        "Dynamic Island" => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(19., 9.)),
                5.,
                Stroke::new(1.6_f32, color),
                egui::StrokeKind::Middle,
            );
            p.circle_filled(c + vec2(4., 0.), 2., color);
        }
        "Lyrics" => {
            for (n, width) in [16., 11., 14.].into_iter().enumerate() {
                let y = c.y - 5. + n as f32 * 5.;
                p.line_segment(
                    [pos2(c.x - 8., y), pos2(c.x - 8. + width, y)],
                    Stroke::new(1.8_f32, color),
                );
            }
        }
        "Mini player" | "Restore" => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(17., 13.)),
                2.,
                pen,
                egui::StrokeKind::Inside,
            );
            p.rect_filled(Rect::from_center_size(q(3., 2.), vec2(7., 5.)), 1., color);
        }
        "Volume" | "Muted" => {
            path(&[
                (-8., -3.),
                (-5., -3.),
                (0., -7.),
                (0., 7.),
                (-5., 3.),
                (-8., 3.),
                (-8., -3.),
            ]);
            if what == "Volume" {
                path(&[(4., -5.), (7., -2.), (7., 2.), (4., 5.)]);
            } else {
                path(&[(4., -3.), (9., 3.)]);
                path(&[(4., 3.), (9., -3.)]);
            }
        }
        "Now playing" => {
            path(&[(-7., 4.), (0., -3.), (7., 4.)]);
        }
        "Favorites" => {
            path(&[
                (0., 7.),
                (-7., 0.),
                (-8., -4.),
                (-6., -7.),
                (-3., -7.),
                (0., -4.),
                (3., -7.),
                (6., -7.),
                (8., -4.),
                (7., 0.),
                (0., 7.),
            ]);
        }
        "History" => {
            p.circle_stroke(c, 8., pen);
            path(&[(0., -5.), (0., 0.), (4., 2.)]);
        }
        "Refresh" => {
            path(&[
                (7., 2.),
                (5., 6.),
                (0., 7.),
                (-5., 5.),
                (-7., 0.),
                (-5., -5.),
                (1., -7.),
                (6., -4.),
                (7., -1.),
                (2., -1.),
            ]);
        }
        _ => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                what,
                FontId::proportional(18.),
                color,
            );
        }
    }
}
pub(super) fn tool(ui: &mut Ui, name: &str, on: bool, accent: Color32) -> bool {
    let play = matches!(name, "Play" | "Pause");
    let (r, response) =
        ui.allocate_exact_size(Vec2::splat(if play { 38. } else { 30. }), Sense::click());
    let mut color = if on {
        accent
    } else {
        ui.visuals().text_color()
    };
    if play {
        ui.painter().circle_filled(r.center(), 18., color);
        color = ui.visuals().extreme_bg_color;
    } else if response.hovered() {
        ui.painter()
            .rect_filled(r, 8., ui.visuals().widgets.hovered.bg_fill);
    }
    icon(ui, r, name, color);
    response
        .on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
pub(super) fn line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    font_line(ui, rect, text, FontId::proportional(size), color)
}
fn font_line(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.replace(['\n', '\r'], " "), font, color);
    job.wrap.max_width = rect.width().max(2.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(rect.min, galley, color);
}
fn glass_card(ui: &Ui, active: Option<Color32>) -> Frame {
    let base = ui.visuals().panel_fill;
    let (fill, border) = match active {
        Some(accent) => (
            base.lerp_to_gamma(accent, 0.24).gamma_multiply(0.86),
            accent.gamma_multiply(0.55),
        ),
        None => (
            base.gamma_multiply(0.59),
            ui.visuals().text_color().gamma_multiply(0.12),
        ),
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1_f32, border))
        .corner_radius(9)
}

fn summary(ui: &Ui, rect: Rect, name: &str, by: &str) {
    line(
        ui,
        rect.translate(vec2(0., 2.)),
        name,
        15.,
        ui.visuals().text_color(),
    );
    line(
        ui,
        rect.translate(vec2(0., 22.)),
        by,
        12.5,
        ui.visuals().weak_text_color(),
    );
}
fn song_strip(
    ui: &mut Ui,
    salt: impl std::hash::Hash,
    len: usize,
    liquid: bool,
    draw: impl FnMut(&mut Ui, usize, egui::Id, Rect),
) {
    let width = ui.available_width();
    let n = if liquid {
        ((width / 234.) as usize).clamp(1, 3)
    } else {
        ((width / 235.) as usize).clamp(1, 4)
    };
    let cell = (width - (n - 1) as f32 * 14.) / n as f32;
    ScrollArea::horizontal().id_salt(salt).show(ui, |ui| {
        let (height, gap, rows) = if liquid { (57., 7., 3) } else { (47., 4., 4) };
        virtual_lists::strip(ui, len, vec2(cell, height), vec2(14., gap), rows, draw);
    });
}
pub(super) fn fallback(ui: &Ui, r: Rect, title: &str, accent: Color32) {
    let seed = title
        .bytes()
        .fold(1u32, |h, b| h.wrapping_mul(37).wrapping_add(b as u32));
    let p = ui.painter_at(r);
    let size = r.width();
    let tint = ACCENTS[seed as usize % 5];
    p.rect_filled(r, 7., Color32::from_rgb(40, 43, 52));
    p.rect_filled(r, 7., tint.gamma_multiply(0.24));
    for i in 0..6 {
        p.circle_stroke(
            r.center(),
            size * (0.13 + 0.042 * i as f32),
            Stroke::new((size * 0.012).max(0.6), tint.gamma_multiply(0.5)),
        );
    }
    p.circle_filled(r.center(), size * 0.09, accent);
}
impl App {
    fn volume_controls(&mut self, ui: &mut Ui, accent: Color32) {
        ui.spacing_mut().slider_width = if self.mini { mini_player::SLIDER } else { 86. };
        let slider = ui.add(
            egui::Slider::new(&mut self.library.volume, 0.0..=1.0)
                .show_value(false)
                .step_by(0.01)
                .trailing_fill(true),
        );
        let changed = slider.changed();
        let save = slider.drag_stopped() || (changed && !slider.dragged());
        self.volume_slider = Some(slider.id);
        let label = format!("Volume {:.0}%", self.library.volume * 100.);
        if self.volume_keys_until.is_some() && !slider.dragged() {
            slider.show_tooltip_text(label);
        } else {
            slider.on_hover_text(label);
        }
        if changed {
            self.muted = false;
        }
        let toggle = tool(
            ui,
            if self.muted { "Muted" } else { "Volume" },
            false,
            accent,
        );
        if toggle {
            self.muted = !self.muted;
        }
        if changed || toggle {
            self.apply_volume();
        }
        if save {
            self.save();
        }
    }

    pub(super) fn art(&mut self, ui: &Ui, r: Rect, key: Option<Key>, text: &str) {
        self.rounded_art(ui, r, key, text, 6)
    }

    fn rounded_art(&mut self, ui: &Ui, r: Rect, key: Option<Key>, text: &str, radius: u8) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let allowed = !self.library.offline;
        if let Some(t) = key
            .filter(|k| !matches!(k,Key::Remote(s) | Key::Private(s) if s.is_empty()||!allowed))
            .and_then(|k| self.art.get(k, ui.ctx(), r.width().max(r.height())))
        {
            egui::Image::new(&t).corner_radius(radius).paint_at(ui, r);
        } else {
            fallback(ui, r, text, self.desktop_accent())
        }
    }
    fn navigation(&mut self, ui: &mut Ui, title: &str, p: Page) {
        let height = if ui.ctx().screen_rect().height() < 750. {
            30.
        } else {
            39.
        };
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let selected = self.page == p;
        if selected && self.liquid_v2() {
            let highlight = self.transitions.highlight(ui.ctx(), p, r);
            ui.painter()
                .add(self.library.glass_theme.finish().selected(highlight));
        } else if selected && self.liquid() {
            ui.painter().add(liquid::control_surface(r, true));
        } else if selected || response.hovered() {
            ui.painter().rect_filled(
                r,
                8.,
                if selected {
                    ui.visuals().widgets.hovered.bg_fill
                } else {
                    ui.visuals().faint_bg_color
                },
            );
        }
        let fg = if selected {
            ui.visuals().text_color()
        } else {
            ui.visuals().text_color().gamma_multiply(0.8)
        };
        icon(
            ui,
            Rect::from_center_size(r.left_center() + vec2(21., 0.), Vec2::splat(22.)),
            title,
            fg,
        );
        if !self.library.compact {
            ui.painter().text(
                r.left_center() + vec2(44., 0.),
                Align2::LEFT_CENTER,
                title,
                if self.liquid() && selected {
                    liquid::bold(15.)
                } else {
                    FontId::proportional(15.)
                },
                fg,
            );
        }
        if response.on_hover_text(title).clicked() {
            match p {
                Page::Home if !self.library.offline => self.go(ui.ctx(), Request::Home),
                Page::Explore => self.go(ui.ctx(), Request::Explore),
                _ => self.open_page(p),
            }
        }
    }
    pub(super) fn sidebar(&mut self, ctx: &egui::Context, immersive: bool, signed_in: bool) {
        let compact = self.library.compact;
        let glass = self.liquid();
        let v2 = self.liquid_v2();
        egui::SidePanel::left("library-rail")
            .exact_width(if v2 {
                if compact {
                    84.
                } else {
                    246.
                }
            } else if compact {
                66.
            } else if glass {
                liquid::RAIL
            } else {
                207.
            })
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(if v2 {
                        Color32::TRANSPARENT
                    } else if glass {
                        self.library.glass_theme.panel(liquid::SIDE)
                    } else {
                        home::panel(ctx.style().visuals.panel_fill, immersive, home::SIDE)
                    })
                    .inner_margin(if v2 {
                        Margin {
                            left: 24,
                            right: 12,
                            top: 24,
                            bottom: 16,
                        }
                    } else {
                        Margin::symmetric(12, 12)
                    }),
            )
            .show(ctx, |ui| {
                if v2 {
                    liquid_v2::style(ui, self.desktop_accent());
                    let area = ui.max_rect().expand(12.);
                    ui.painter().add(self.library.glass_theme.finish().panel(
                        area,
                        21,
                        Color32::from_rgb(28, 39, 57),
                    ));
                } else if glass {
                    liquid::style(ui);
                    liquid::sidebar_surface(ui, ui.max_rect().expand(12.));
                }
                ui.spacing_mut().item_spacing = vec2(6., 4.);
                window_controls::drag_area(
                    ui,
                    Rect::from_min_size(ui.min_rect().min, vec2(ui.available_width(), 31.)),
                );
                ui.horizontal(|ui| {
                    if (!glass || compact) && tool(ui, "Menu", false, self.desktop_accent()) {
                        self.library.compact = !compact;
                        self.save()
                    }
                    if !compact {
                        if glass {
                            ui.add_space(5.);
                        }
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::splat(if glass { 31. } else { 25. }),
                            Sense::hover(),
                        );
                        let photo = self.brand.texture(ui.ctx());
                        ui.painter().image(
                            photo.id(),
                            r,
                            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        if glass {
                            ui.label(RichText::new("Agadev Music").font(liquid::bold(16.)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if tool(ui, "Menu", false, self.desktop_accent()) {
                                    self.library.compact = true;
                                    self.save()
                                }
                            });
                        } else {
                            ui.label(RichText::new("Agadev Music").size(18.).strong());
                        }
                    }
                });
                let short = ctx.screen_rect().height() < 750.;
                ui.add_space(if short { 4. } else { 18. });
                self.navigation(ui, "Home", Page::Home);
                self.navigation(ui, "Explore", Page::Explore);
                self.navigation(ui, "Library", Page::Library);
                self.navigation(ui, "Favorites", Page::Favorites);
                self.navigation(ui, "History", Page::History);
                ui.add_space(if short { 0. } else { 8. });
                ui.separator();
                ui.add_space(if short { 0. } else { 6. });
                if !compact {
                    if signed_in {
                        if liquid::rail_button(ui, "YouTube playlists", glass) {
                            self.show_youtube_lists(ctx)
                        }
                        if liquid::rail_button(ui, "Liked videos", glass) {
                            self.go(ctx, Request::Likes)
                        }
                    } else if self.web_login.is_some() {
                        ui.label("Menunggu login…");
                    } else if ui.button("Sign in with Google").clicked() {
                        self.web_sign_in(ctx)
                    }
                    if glass && !short {
                        ui.add_space(5.);
                        ui.separator();
                    }
                    ui.add_space(if short { 3. } else { 14. });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Playlists").size(16.).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            ui.spacing_mut().button_padding.x = 6.;
                            if ui
                                .small_button("+")
                                .on_hover_text("Create playlist")
                                .clicked()
                            {
                                ui.memory_mut(|m| m.request_focus(egui::Id::new("newlist")));
                            }
                            self.folder_button(ui);
                            if ui
                                .small_button("Smart")
                                .on_hover_text("Smart Playlists")
                                .clicked()
                            {
                                self.open_page(Page::Library);
                                self.tab = 4;
                            }
                        });
                    });
                    if !glass
                        || !self.playlist_name.is_empty()
                        || ui.memory(|m| m.has_focus(egui::Id::new("newlist")))
                    {
                        let r = ui.add(
                            TextEdit::singleline(&mut self.playlist_name)
                                .id(egui::Id::new("newlist"))
                                .hint_text("Name + Enter")
                                .desired_width(ui.available_width()),
                        );
                        if r.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && !self.playlist_name.trim().is_empty()
                        {
                            let i = self.library.playlists.len();
                            self.library.playlists.push(Playlist {
                                name: self.playlist_name.trim().chars().take(64).collect(),
                                tracks: vec![],
                            });
                            self.playlist_name.clear();
                            self.save();
                            self.open_page(Page::Playlist(i))
                        }
                    }
                    if let Some(req) = self.playlist_rows(ui, signed_in) {
                        self.go(ctx, req);
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    self.navigation(ui, "Settings", Page::Settings);
                    self.navigation(ui, "Sound", Page::Sound);
                    if !compact {
                        if glass {
                            if liquid::rail_button(ui, "Import audio", true) {
                                self.pick_files()
                            }
                            if self.folder_scan.is_some() {
                                ui.weak("Scanning folder...");
                            } else if liquid::rail_button(ui, "Import folder", true) {
                                self.pick_folder(ctx)
                            }
                            ui.separator();
                        } else {
                            if ui.button("+  Import audio").clicked() {
                                self.pick_files()
                            }
                            let scanning = self.folder_scan.is_some();
                            if ui
                                .add_enabled(
                                    !scanning,
                                    Button::new(if scanning {
                                        "Scanning folder..."
                                    } else {
                                        "+  Import folder"
                                    }),
                                )
                                .clicked()
                            {
                                self.pick_folder(ctx)
                            }
                        }
                    }
                });
            });
    }
    fn bar(&mut self, ctx: &egui::Context, immersive: bool) {
        let glass = self.liquid();
        let v2 = self.liquid_v2();
        egui::TopBottomPanel::top("search")
            .exact_height(if v2 { 70. } else { 60. })
            .frame(
                Frame::new()
                    .inner_margin(Margin::symmetric(19, 11))
                    .fill(if v2 {
                        Color32::TRANSPARENT
                    } else if glass {
                        self.library.glass_theme.panel(liquid::BASE)
                    } else {
                        home::panel(ctx.style().visuals.extreme_bg_color, immersive, home::TOP)
                    }),
            )
            .show(ctx, |ui| {
                if v2 {
                    liquid_v2::style(ui, self.desktop_accent());
                } else if glass {
                    liquid::style(ui);
                    liquid::daylight(ui, ui.max_rect().expand2(vec2(19., 11.)));
                }
                ui.horizontal_centered(|ui| {
                    let accent = self.desktop_accent();
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.add_enabled_ui(!self.back.is_empty(), |ui| {
                        if tool(ui, "Back", false, accent) {
                            self.travel(ctx, true)
                        }
                    });
                    ui.add_enabled_ui(!self.forward.is_empty(), |ui| {
                        if tool(ui, "Forward", false, accent) {
                            self.travel(ctx, false)
                        }
                    });
                    if tool(ui, "Refresh", false, accent) {
                        if let Some(r) = self.route.clone() {
                            self.refresh_catalog(ctx, r)
                        } else {
                            self.open_page(Page::Home);
                            self.refresh_catalog(ctx, Request::Home)
                        }
                    }
                    ui.add_space(8.);
                    // Leave space for the account, status and a draggable gap.
                    let reserve = if self.library.performance.monitor {
                        302. + if self.library.offline { 50. } else { 0. }
                    } else {
                        170.
                    };
                    let width = (ui.available_width() - window_controls::WIDTH - reserve).clamp(
                        150.,
                        if v2 {
                            650.
                        } else if glass {
                            590.
                        } else {
                            480.
                        },
                    );
                    self.search_bar(ui, width, immersive);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        window_controls::buttons(ui, glass && !v2);
                        ui.add_space(10.);
                        if tool(ui, "Account", web::active(), accent) {
                            self.open_page(Page::Settings)
                        }
                        self.monitor_header(ui);
                        let drag = ui.available_rect_before_wrap();
                        if self.pending.is_some() {
                            rendering::spinner(ui);
                        }
                        if self.library.offline {
                            ui.weak("Offline");
                        }
                        window_controls::drag_area(ui, drag);
                    });
                });
            });
    }
    fn transport(&mut self, ui: &mut Ui) {
        let acc = self.desktop_accent();
        let shuffle = if self.library.smart_shuffle {
            "Smart Shuffle"
        } else {
            "Shuffle"
        };
        if !self.mini && tool(ui, shuffle, self.shuffle, acc) {
            self.toggle_shuffle()
        }
        if tool(ui, "Previous", false, acc) {
            self.previous()
        }
        if tool(
            ui,
            if self.playing() { "Pause" } else { "Play" },
            false,
            acc,
        ) {
            self.toggle_play()
        }
        if tool(ui, "Next", false, acc) {
            self.next(false)
        }
        if !self.mini
            && tool(
                ui,
                if self.repeat == Repeat::One {
                    "Repeat one"
                } else {
                    "Repeat"
                },
                self.repeat != Repeat::Off,
                acc,
            )
        {
            self.repeat = self.repeat.advance()
        }
    }
    fn player_actions(&mut self, ui: &mut Ui, ctx: &egui::Context, acc: Color32) {
        if tool(ui, "Mini player", false, acc) {
            self.switch_mini(ctx);
            return;
        }
        if tool(ui, "Dynamic Island", false, acc) {
            self.enter_island(ctx)
        }
        if tool(ui, "Now playing", self.page == Page::NowPlaying, acc) {
            if self.page == Page::NowPlaying {
                self.travel(ctx, true)
            } else {
                self.open_page(Page::NowPlaying)
            }
        }
        if tool(ui, "Queue", self.show_queue, acc) {
            self.queue_tab = QueueTab::Current;
            self.show_queue = !self.show_queue
        }
        if tool(ui, "Sound", self.page == Page::Sound, acc) {
            self.open_page(Page::Sound)
        }
        self.volume_controls(ui, acc);
    }
    fn track_options(&mut self, ui: &mut Ui, id: usize, playlist: Option<usize>) {
        if let Some(idx) = playlist {
            if let Some(at) = self.library.playlists[idx]
                .tracks
                .iter()
                .position(|x| *x == id)
            {
                if at > 0 && ui.button("Move up").clicked() {
                    self.library.playlists[idx].tracks.swap(at, at - 1);
                    self.save();
                    ui.close_menu();
                }
                if at + 1 < self.library.playlists[idx].tracks.len()
                    && ui.button("Move down").clicked()
                {
                    self.library.playlists[idx].tracks.swap(at, at + 1);
                    self.save();
                    ui.close_menu();
                }
            }
        }

        if ui.button("Play Next").clicked() {
            self.enqueue_next(id);
            ui.close_menu();
        }
        if ui.button("Add to queue").clicked() {
            self.enqueue(id);
            ui.close_menu();
        }
        let names: Vec<_> = self
            .library
            .playlists
            .iter()
            .map(|p| p.name.clone())
            .collect();
        for (i, name) in names.iter().enumerate() {
            if ui.button(format!("Add to {name}")).clicked() {
                if !self.library.playlists[i].tracks.contains(&id) {
                    self.library.playlists[i].tracks.push(id);
                    self.save();
                }
                ui.close_menu();
            }
        }
        if let Some(p) = playlist {
            if ui.button("Remove from playlist").clicked() {
                self.library.playlists[p].tracks.retain(|i| *i != id);
                self.save();
                ui.close_menu();
            }
        }
    }
    fn player(&mut self, ctx: &egui::Context, immersive: bool) {
        let glass = self.liquid();
        let v2 = self.liquid_v2();
        let bg = if glass {
            Color32::TRANSPARENT
        } else {
            self.player_background(self.mini)
        };
        egui::TopBottomPanel::bottom("player")
            .exact_height(if self.mini {
                ctx.screen_rect().height()
            } else if v2 {
                liquid_v2::PLAYER_HEIGHT
            } else {
                76.
            })
            .frame(Frame::new().fill(home::panel(bg, immersive, home::PLAYER)))
            .show(ctx, |ui| {
                if v2 {
                    liquid_v2::style(ui, self.desktop_accent());
                    let area = ui.max_rect();
                    let surface =
                        Rect::from_min_max(area.min + vec2(9., 4.), area.max - vec2(9., 9.));
                    ui.painter().add(self.library.glass_theme.finish().panel(
                        surface,
                        22,
                        Color32::from_rgb(22, 30, 45),
                    ));
                } else if glass {
                    liquid::style(ui);
                }
                let acc = self.desktop_accent();
                let w = ui.available_width();
                let (r, response) = ui.allocate_exact_size(vec2(w, 9.), Sense::click_and_drag());
                let bar =
                    Rect::from_center_size(r.center(), vec2(if v2 { w - 62. } else { w }, 3.));
                let rail = if v2 {
                    Color32::WHITE.gamma_multiply_u8(49)
                } else {
                    ui.visuals().faint_bg_color
                };
                ui.painter().rect_filled(bar, 1., rail);
                let dur = self.duration();
                let pos = self.position();
                if dur > 0. {
                    let x = bar.left() + bar.width() * (pos / dur).clamp(0., 1.);
                    ui.painter().rect_filled(
                        Rect::from_min_max(bar.min, pos2(x, bar.bottom())),
                        1.,
                        acc,
                    );
                    if response.hovered() || response.dragged() {
                        ui.painter().circle_filled(pos2(x, r.center().y), 4., acc);
                    }
                    if response.clicked() || response.dragged() {
                        if let Some(p) = response.interact_pointer_pos() {
                            self.seek(
                                ((p.x - bar.left()) / bar.width().max(1.)).clamp(0., 1.) * dur,
                            )
                        }
                    }
                }
                ui.spacing_mut().item_spacing.x = 6.;
                if self.mini {
                    self.mini_row(ui, false);
                    return;
                }
                let base = ui.min_rect().top() + if v2 { 43. } else { 40. };
                let (title, subtitle, art_key) = self
                    .current
                    .and_then(|id| self.library.tracks.get(id))
                    .map_or_else(
                        || ("Nothing playing".into(), "Choose a song".into(), None),
                        |t| {
                            (
                                t.title.clone(),
                                t.artist.clone(),
                                Some(stream::cover(&t.path)),
                            )
                        },
                    );
                if glass && !v2 {
                    let cover_color = art_key
                        .as_ref()
                        .and_then(|key| self.art.colors(key))
                        .map(|palette| palette[0]);
                    liquid::player_surface(
                        ui,
                        ui.max_rect(),
                        cover_color,
                        &self.library.glass_theme,
                    );
                }
                let inset = if v2 { 10. } else { 0. };
                let art = Rect::from_center_size(pos2(41. + inset, base), vec2(48., 48.));
                self.art(ui, art, art_key, "Agadev Music");
                let control_center = w / 2.;
                let info = Rect::from_min_max(
                    pos2(77. + inset, base - 21.),
                    pos2(control_center - 165., base + 21.),
                );
                summary(ui, info, &title, &subtitle);
                if ui
                    .interact(
                        Rect::from_min_max(art.min, info.max),
                        ui.id().with("expand"),
                        Sense::click(),
                    )
                    .clicked()
                {
                    self.open_page(Page::NowPlaying)
                }
                if let Some(id) = self.current {
                    let heart =
                        Rect::from_center_size(pos2(info.right() + 21., base), Vec2::splat(28.));
                    icon(
                        ui,
                        heart,
                        "Favorites",
                        if self.library.favorites.contains(&id) {
                            acc
                        } else {
                            ui.visuals().text_color()
                        },
                    );
                    if ui
                        .interact(heart, ui.id().with("like"), Sense::click())
                        .clicked()
                    {
                        self.library.toggle_favorite(id);
                        self.save()
                    }
                }
                let buttons = Rect::from_center_size(pos2(control_center, base), vec2(182., 44.));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(buttons)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| self.transport(ui),
                );
                let right = Rect::from_min_max(
                    pos2(buttons.right() + 6., base - 22.),
                    pos2(w - 12. - inset, base + 22.),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(right)
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        self.player_actions(ui, ctx, acc);
                        ui.label(
                            RichText::new(format!("{} / {}", clock(pos), clock(dur))).size(12.),
                        );
                    },
                );
            });
    }
    fn open_item(&mut self, ctx: &egui::Context, t: &Item) {
        if t.song() {
            self.play_catalog(t);
        } else {
            self.go(ctx, Request::Browse(t.id.clone(), t.title.clone()))
        }
    }
    fn song_menu(&mut self, response: &egui::Response, song: SongRow<'_>) {
        response.context_menu(|ui| {
            // Opening a menu or copying a link must never import a catalog track.
            let (known, link) = match song {
                SongRow::Catalog(item) => {
                    let known = self.local_match(item).or_else(|| {
                        self.library_index
                            .streams(&self.library.tracks)
                            .find(&item.id)
                    });
                    (known, item.url())
                }
                SongRow::Library(id) => {
                    let link = stream::id_ref(&self.library.tracks[id].path)
                        .map(|video| format!("https://music.youtube.com/watch?v={video}"));
                    (Some(id), link)
                }
            };
            let liked = known.is_some_and(|id| self.library.favorites.contains(&id));
            let mut action = None;
            ui.set_min_width(176.);
            if ui.button("Play Next").clicked() {
                action = Some(SongAction::Next);
            }
            if ui.button("Add to queue").clicked() {
                action = Some(SongAction::Queue);
            }
            ui.separator();
            if ui
                .button(if liked {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                })
                .clicked()
            {
                action = Some(SongAction::Favorite);
            }
            ui.menu_button("Add to playlist", |ui| {
                ui.set_width(200.);
                let draft = response.id.with("new-playlist");
                let mut name = ui.data(|d| d.get_temp::<String>(draft)).unwrap_or_default();
                let edit = ui.add(
                    TextEdit::singleline(&mut name)
                        .hint_text("New playlist")
                        .desired_width(200.)
                        .char_limit(64),
                );
                if edit.changed() {
                    ui.data_mut(|d| d.insert_temp(draft, name.clone()));
                }
                let create = ui.add_enabled(!name.trim().is_empty(), Button::new("Create and add"));
                if !name.trim().is_empty()
                    && (create.clicked()
                        || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                {
                    action = Some(SongAction::CreatePlaylist(name.trim().to_owned()));
                    ui.data_mut(|d| d.remove::<String>(draft));
                }
                if !self.library.playlists.is_empty() {
                    ui.separator();
                    ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        for (i, playlist) in self.library.playlists.iter().enumerate() {
                            let contains = known.is_some_and(|id| playlist.tracks.contains(&id));
                            let label = Button::new(&playlist.name).truncate();
                            if ui
                                .add_enabled(!contains, label)
                                .on_hover_text(&playlist.name)
                                .on_disabled_hover_text("Lagu sudah ada di playlist ini.")
                                .clicked()
                            {
                                action = Some(SongAction::Playlist(i));
                            }
                        }
                    });
                }
            });
            if let Some(link) = link {
                ui.separator();
                if ui
                    .button("Share")
                    .on_hover_text("Salin tautan YouTube Music")
                    .clicked()
                {
                    ui.ctx().copy_text(link);
                    self.status = "Tautan YouTube Music disalin.".into();
                    ui.close_menu();
                }
            }
            if let Some(action) = action {
                ui.close_menu();
                let id = match song {
                    SongRow::Catalog(item) => self.catalog_track(item),
                    SongRow::Library(id) => Some(id),
                };
                let Some(id) = id else {
                    self.status = "Lagu tidak tersedia.".into();
                    return;
                };
                match action {
                    SongAction::Next => self.enqueue_next(id),
                    SongAction::Queue => self.enqueue(id),
                    SongAction::Favorite => {
                        self.library.toggle_favorite(id);
                        self.status = if liked {
                            "Dihapus dari Favorites."
                        } else {
                            "Ditambahkan ke Favorites."
                        }
                        .into();
                        self.save();
                    }
                    SongAction::Playlist(i) => {
                        let playlist = &mut self.library.playlists[i];
                        playlist.tracks.push(id);
                        self.status = format!("Ditambahkan ke {}.", playlist.name);
                        self.save();
                    }
                    SongAction::CreatePlaylist(name) => {
                        self.status = format!("Ditambahkan ke {name}.");
                        self.library.playlists.push(Playlist {
                            name,
                            tracks: vec![id],
                        });
                        self.save();
                    }
                }
            }
        });
    }
    fn catalog_action(&mut self, response: egui::Response, t: &Item) {
        if t.song() {
            self.song_menu(&response, SongRow::Catalog(t));
        }
        if response.clicked() {
            self.open_item(&response.ctx, t);
        }
    }
    fn song_tile(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        image: Key,
        title: &str,
        subtitle: &str,
        action: &str,
    ) {
        let r = response.rect;
        if self.liquid() {
            self.liquid_tile(ui, response, image, title, subtitle, action);
            return;
        }
        if self.custom_page() {
            let card = glass_card(ui, response.hovered().then(|| self.desktop_accent()));
            ui.painter().rect(
                r,
                card.corner_radius,
                card.fill,
                card.stroke,
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(r, 6., ui.visuals().faint_bg_color);
        }
        let thumb = Rect::from_min_size(r.min + vec2(3., 3.), Vec2::splat(41.));
        self.art(ui, thumb, Some(image), title);
        let info = Rect::from_min_max(r.min + vec2(55., 2.), r.max - vec2(34., 0.));
        summary(ui, info, title, subtitle);
        let button = Rect::from_center_size(r.right_center() - vec2(15., 0.), Vec2::splat(28.));
        icon(
            ui,
            button,
            action,
            if action == "Play" {
                self.desktop_accent()
            } else {
                ui.visuals().weak_text_color()
            },
        );
    }
    fn catalog_row(&mut self, ui: &mut Ui, t: &Item, public: bool, slot: egui::Id, r: Rect) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let response = ui.interact(r, slot.with(&t.id), Sense::click());
        let local = self.local_match(t).is_some();
        let playable = local || (t.song() && !self.library.offline);
        let action = if playable {
            "Play"
        } else if t.song() {
            "+"
        } else {
            "Forward"
        };
        self.song_tile(
            ui,
            &response,
            Key::catalog(&t.image, public),
            &t.title,
            &t.subtitle,
            action,
        );
        let response = response
            .on_hover_text(if local {
                "Putar file lokal · Klik kanan untuk opsi lagu"
            } else if playable {
                "Putar · Klik kanan untuk opsi lagu"
            } else if t.song() {
                "Pilih file audio"
            } else {
                "Show collection"
            })
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        self.catalog_action(response, t);
    }
    fn strips(&mut self, ui: &mut Ui, items: &std::sync::Arc<[Item]>, public: bool) {
        let groups = self.list_cache.shelves(items);
        for (i, rows) in groups.iter().enumerate() {
            let first = &items[rows[0]];
            let title = virtual_lists::shelf_name(first);
            ui.add_space(9.);
            // The heading removes unsupported glyphs before egui can draw them.
            self.fonts.observe(title);
            let name = title
                .chars()
                .filter(|c| ui.fonts(|f| f.has_glyph(&FontId::proportional(23.), *c)))
                .collect::<String>();
            if self.liquid() {
                ui.heading(name.trim());
            } else {
                ui.label(RichText::new(name.trim()).strong().size(23.));
            }
            ui.add_space(3.);
            let width = ui.available_width();
            if first.song() {
                song_strip(
                    ui,
                    ("quick", i),
                    rows.len(),
                    self.liquid(),
                    |ui, index, slot, r| self.catalog_row(ui, &items[rows[index]], public, slot, r),
                );
            } else {
                ScrollArea::horizontal()
                    .id_salt(("strip", i))
                    .show(ui, |ui| {
                        let size = (width / 6.4).clamp(133., 180.);
                        virtual_lists::strip(
                            ui,
                            rows.len(),
                            vec2(size, size + 50.),
                            vec2(15., 0.),
                            1,
                            |ui, index, slot, r| {
                                let t = &items[rows[index]];
                                let response = ui.interact(r, slot.with(&t.id), Sense::click());
                                let inset = if self.custom_page() {
                                    let card = glass_card(
                                        ui,
                                        response.hovered().then(|| self.desktop_accent()),
                                    );
                                    ui.painter().rect(
                                        r,
                                        card.corner_radius,
                                        card.fill,
                                        card.stroke,
                                        egui::StrokeKind::Inside,
                                    );
                                    5.
                                } else {
                                    0.
                                };
                                let art = Rect::from_min_size(
                                    r.min + Vec2::splat(inset),
                                    Vec2::splat(size - 2. * inset),
                                );
                                self.art(ui, art, Some(Key::catalog(&t.image, public)), &t.title);
                                if response.hovered() {
                                    ui.painter().rect_stroke(
                                        art,
                                        6.,
                                        Stroke::new(2_f32, self.desktop_accent()),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                summary(
                                    ui,
                                    Rect::from_min_max(
                                        art.left_bottom() + vec2(0., 5.),
                                        r.max - vec2(inset, 0.),
                                    ),
                                    &t.title,
                                    &t.subtitle,
                                );
                                let response = response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(&t.title);
                                self.catalog_action(response, t);
                            },
                        );
                    });
            }
        }
    }
    fn personal_shelf(&mut self, ui: &mut Ui, heading: &str, ids: &[usize], counts: bool) {
        if ids.is_empty() {
            return;
        }
        ui.add_space(9.);
        if self.liquid() {
            ui.heading(heading);
        } else {
            ui.label(RichText::new(heading).strong().size(23.));
        }
        ui.add_space(3.);
        song_strip(
            ui,
            ("personal", heading),
            ids.len(),
            self.liquid(),
            |ui, i, slot, r| {
                let id = ids[i];
                let Some(track) = self.library.tracks.get(id) else {
                    return;
                };
                let response = ui.interact(r, slot.with(id), Sense::click());
                let plays = self.library.listening.play_count(id);
                let by = if counts && plays > 0 {
                    format!("{} · {plays}× diputar", track.artist)
                } else {
                    track.artist.clone()
                };
                let title = track.title.clone();
                let key = stream::cover(&track.path);
                self.song_tile(ui, &response, key, &title, &by, "Play");
                let response = response
                    .on_hover_text(format!("{title}\n{by}\nKlik kanan untuk opsi lagu"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                self.song_menu(&response, SongRow::Library(id));
                if response.clicked() {
                    self.play_list(ids.to_vec(), id);
                }
            },
        );
    }

    fn for_you_page(&mut self, ui: &mut Ui) {
        self.refresh_daily_mix(ui.ctx());
        if self.daily_card(ui) {
            return;
        }
        let Some(mix) = &self.for_you else { return };
        let picks = mix.picks.clone();
        let failed = mix.failed;
        if picks.replay.is_empty() && picks.artists.is_empty() {
            ui.add_space(12.);
            ui.heading("Temukan musik untukmu");
            ui.label(if self.library.offline {
                "Putar lagu yang tersimpan di perangkatmu untuk mendapat rekomendasi saat offline."
            } else {
                "Putar beberapa lagu atau tambahkan lagu ke Favorites untuk mulai melihat rekomendasi."
            });
            ui.horizontal(|ui| {
                if ui.button("Buka Library").clicked() {
                    self.open_page(Page::Library);
                }
                if !self.library.offline && ui.button("Lihat Charts").clicked() {
                    self.go(ui.ctx(), Request::Charts);
                }
            });
            return;
        }
        let plays = picks
            .replay
            .first()
            .map_or(0, |&id| self.library.listening.play_count(id));
        let heading = if plays > 1 {
            "Sering kamu putar"
        } else if plays == 0 && self.library.history.is_empty() {
            "Dari favoritmu"
        } else {
            "Putar lagi"
        };
        self.personal_shelf(ui, heading, &picks.replay, true);
        self.personal_shelf(
            ui,
            "Lainnya dari artis yang kamu suka",
            &picks.artists,
            false,
        );
        let rows = self.results.clone();
        self.strips(ui, &rows, false);
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                rendering::spinner(ui);
                ui.weak("Mencari lagu yang mirip…");
            });
        } else if failed || (!picks.seeds.is_empty() && rows.is_empty()) {
            ui.horizontal_wrapped(|ui| {
                ui.weak(if failed {
                    "Sebagian rekomendasi online belum bisa dimuat."
                } else {
                    "Belum ada lagu serupa lainnya."
                });
                if ui.small_button("Coba lagi").clicked() {
                    self.refresh_catalog(ui.ctx(), Request::ForYou);
                }
            });
        }
    }

    fn home_rows(&mut self) -> &HomeRows {
        let count = self.library.tracks.len();
        if self
            .home_rows
            .as_ref()
            .is_none_or(|rows| rows.count != count)
        {
            let visible = self.visible_tracks();
            let mut mix = self.library.suggestions();
            mix.retain(|id| visible.binary_search(id).is_ok());
            self.home_rows = Some(HomeRows {
                count,
                mix,
                local: visible.iter().take(20).copied().collect(),
            });
        }
        self.home_rows.as_ref().unwrap()
    }

    fn online(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let route = self.route.clone();
        let rows = self.results.clone();
        match self.page {
            Page::Home => {
                ui.horizontal_wrapped(|ui| {
                    if self.liquid_v2() {
                        ui.spacing_mut().item_spacing.x =
                            ((ui.available_width() - 730.) / 8.).clamp(8., 22.);
                    } else if self.liquid() {
                        ui.spacing_mut().item_spacing.x =
                            ((ui.available_width() - 480.) / 8.).clamp(18., 56.);
                        ui.spacing_mut().button_padding.x = 6.;
                    }
                    for tag in [
                        "Relax",
                        "Energize",
                        "Workout",
                        "Focus",
                        "Commute",
                        "Feel good",
                        "Romance",
                        "Sleep",
                        "Party",
                    ] {
                        let clicked = if self.liquid_v2() {
                            liquid_v2::filter(ui, tag, &self.library.glass_theme)
                        } else {
                            ui.add(Button::new(tag).frame(!self.liquid())).clicked()
                        };
                        if clicked {
                            self.query = tag.to_string();
                            self.go(
                                &ctx,
                                Request::Search(format!("{tag} music"), Some(Kind::Playlist)),
                            )
                        }
                    }
                });
                if !self.library.history.is_empty() {
                    ui.add_space(8.);
                    ui.heading("Listen again");
                    let ids = self.library.history.iter().take(4).copied().collect();
                    self.track_rows(ui, ids, None);
                }
                let mix = self.home_rows().mix.clone();
                if self.liquid_v2() && !mix.is_empty() {
                    ui.add_space(12.);
                    ui.heading("More from your artists");
                    ui.add_space(4.);
                    self.album_shelf(ui, &mix);
                } else if self.liquid() {
                    self.personal_shelf(ui, "More from your artists", &mix, false);
                } else if !mix.is_empty() {
                    ui.heading("More from your artists");
                    self.track_rows(ui, mix, None);
                }
                if self.library.offline
                    || (!self.status.is_empty() && rows.is_empty() && self.pending.is_none())
                {
                    ui.heading("Local library");
                    let local = self.home_rows().local.clone();
                    if local.is_empty() {
                        if ui.button("Import local audio").clicked() {
                            self.pick_files()
                        }
                    } else {
                        self.track_rows(ui, local, None);
                    }
                    if !self.library.offline && ui.button("Retry YouTube Music").clicked() {
                        self.refresh_catalog(&ctx, Request::Home)
                    }
                    return;
                }
            }
            Page::Explore => {
                ui.horizontal_wrapped(|ui| {
                    for req in [
                        Request::Explore,
                        Request::Releases,
                        Request::Charts,
                        Request::ForYou,
                        Request::RecentlyDiscovered,
                        Request::ArtistMix,
                    ] {
                        if ui
                            .selectable_label(route.as_ref() == Some(&req), req.name())
                            .clicked()
                            && route.as_ref() != Some(&req)
                        {
                            self.go(&ctx, req)
                        }
                    }
                });
                match self.route {
                    Some(Request::ForYou) => return self.for_you_page(ui),
                    Some(Request::RecentlyDiscovered) => return self.discoveries_page(ui),
                    Some(Request::ArtistMix) => return self.artist_mix_page(ui),
                    _ if self.route != route => return,
                    _ => {}
                }
            }
            _ => {
                if let Some(r) = &route {
                    ui.label(RichText::new(r.name()).size(25.).strong());
                    if let Request::Search(q, k) = r {
                        ui.horizontal_wrapped(|ui| {
                            for kind in [
                                None,
                                Some(Kind::Song),
                                Some(Kind::Album),
                                Some(Kind::Artist),
                                Some(Kind::Playlist),
                                Some(Kind::Video),
                            ] {
                                if ui
                                    .selectable_label(*k == kind, kind.map_or("All", Kind::label))
                                    .clicked()
                                {
                                    self.go(&ctx, Request::Search(q.clone(), kind))
                                }
                            }
                            if !self.api_key.is_empty() && ui.button("Data API").clicked() {
                                self.go(&ctx, Request::Google(q.clone()))
                            }
                        });
                        if k.is_none() {
                            let found = self.local_preview(q);
                            if !found.is_empty() {
                                ui.heading("On this computer");
                                self.track_rows(ui, found, None);
                            }
                        }
                    }
                    if matches!(r, Request::Likes | Request::Browse(..)) {
                        let (count, first) = self.catalog_counts(&rows);
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!(
                                "{} results · {} matched local files",
                                rows.len(),
                                count
                            ));
                            if !self.library.offline {
                                if let Some(first) = first {
                                    if ui.button("Play all").clicked() {
                                        self.play_catalog(&rows[first]);
                                    }
                                }
                            }
                            if count > 0 {
                                let play = ui.button("Play matches").clicked();
                                let save = ui.button("Save local playlist").clicked();
                                if play || save {
                                    let matched: Vec<_> =
                                        rows.iter().filter_map(|t| self.local_match(t)).collect();
                                    if matched.is_empty() {
                                        self.list_cache = Default::default();
                                        return;
                                    }
                                    if play {
                                        let start = matched[0];
                                        self.play_list(matched, start);
                                        return;
                                    }
                                    self.library.playlists.push(Playlist {
                                        name: r.name(),
                                        tracks: matched,
                                    });
                                    self.save();
                                    self.status = "Saved matched files as a local playlist.".into();
                                }
                            }
                            if r.private() && ui.button("Refresh from Google").clicked() {
                                self.refresh_catalog(&ctx, r.clone())
                            }
                        });
                    }
                }
            }
        }
        if self.pending.is_some() {
            ui.add_space(18.);
            ui.horizontal(|ui| {
                rendering::spinner(ui);
                ui.label("Loading YouTube Music…");
            });
            return;
        }
        if rows.is_empty() {
            if self.status.is_empty() {
                ui.weak("No results. Try a different search.");
            }
            return;
        }
        let public = route
            .as_ref()
            .is_some_and(crate::metadata_cache::public_route);
        if self.page != Page::Catalog
            || matches!(route, Some(Request::Search(_, None) | Request::MyLists))
        {
            self.strips(ui, &rows, public)
        } else {
            virtual_lists::vertical(ui, rows.len(), 47., |ui, index, slot, r| {
                self.catalog_row(ui, &rows[index], public, slot, r)
            });
        }
    }
    fn sound(&mut self, ui: &mut Ui) {
        self.output_selector(ui);
        ui.separator();
        ui.heading("Equalizer");
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (label, values) in [
                ("Flat", [0.; 10]),
                ("Bass boost", [6., 5., 3., 1., 0., 0., 0., 0., 0., 0.]),
                ("Vocal", [-3., -2., 0., 1., 3., 4., 3., 1., 0., -1.]),
                ("Bright", [-2., -1., 0., 0., 0., 1., 2., 3., 4., 4.]),
            ] {
                if ui.button(label).clicked() {
                    self.library.gains = values;
                    changed = true
                }
            }
        });
        ui.add_space(12.);
        ui.horizontal(|ui| {
            let w = (ui.available_width() / 10. - 6.).clamp(33., 62.);
            ui.spacing_mut().item_spacing.x = 4.;
            for i in 0..10 {
                ui.allocate_ui_with_layout(vec2(w, 205.), Layout::top_down(Align::Center), |ui| {
                    ui.spacing_mut().slider_width = 137.;
                    ui.label(format!("{:+.0}", self.library.gains[i]));
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.library.gains[i], -12.0..=12.0)
                                .step_by(1.)
                                .vertical()
                                .show_value(false),
                        )
                        .changed();
                    let f = eq::HZ[i];
                    ui.label(if f >= 1000. {
                        format!("{}k", f / 1000.)
                    } else {
                        format!("{f}")
                    });
                });
            }
        });
        ui.separator();
        ui.heading("Playback");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.library.crossfade, 0.0..=12.)
                    .step_by(0.5)
                    .suffix(" s")
                    .text("Crossfade"),
            )
            .changed();
        changed |= ui
            .checkbox(&mut self.library.gapless, "Gapless Playback")
            .changed();
        if self.library.crossfade > 0. && self.library.gapless {
            ui.weak("Crossfade aktif. Atur ke 0 detik untuk memakai Gapless Playback.");
        } else {
            ui.weak(
                "Sambung lagu tanpa jeda jika audio berikutnya sudah siap dan formatnya cocok.",
            );
        }
        changed |= ui
            .checkbox(&mut self.library.normalize_volume, "Volume Normalization")
            .changed();
        ui.weak(
            "Seimbangkan volume antar lagu secara otomatis. Volume utama dan EQ tetap bisa diatur.",
        );
        if changed {
            if let Some(a) = &self.audio {
                a.set_normalization(self.library.normalize_volume);
                a.eq.set(self.library.gains)
            }
            self.save()
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Sleep timer");
            for m in [15, 30, 45, 60] {
                if ui.button(format!("{m} min")).clicked() {
                    self.sleep = Some(Instant::now() + Duration::from_secs(m * 60))
                }
            }
            if let Some(until) = self.sleep {
                if ui
                    .button(format!(
                        "Cancel ({})",
                        clock(
                            until
                                .saturating_duration_since(Instant::now())
                                .as_secs_f32()
                        )
                    ))
                    .clicked()
                {
                    self.sleep = None
                }
            }
        });
        if self.current.is_some() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Set A").clicked() {
                    self.a = Some(self.position());
                    self.b = None
                }
                if ui
                    .add_enabled(
                        self.a.is_some_and(|a| self.position() > a + 0.25),
                        Button::new("Set B"),
                    )
                    .clicked()
                {
                    self.b = Some(self.position())
                }
                if let Some(a) = self.a {
                    ui.label(format!(
                        "{} - {}",
                        clock(a),
                        self.b.map_or("…".into(), clock)
                    ));
                    if ui.button("Clear loop").clicked() {
                        self.a = None;
                        self.b = None
                    }
                }
            });
        }
    }
    fn heading(&self, ui: &mut egui::Ui, title: &str, subtitle: &str) {
        ui.label(RichText::new(title).size(30.0).strong());
        ui.label(RichText::new(subtitle).weak().size(14.0));
        ui.add_space(12.0);
    }
    fn list_page(&mut self, ui: &mut egui::Ui, title: &str, source: Page, playlist: Option<usize>) {
        let ids = self.list_order(source);
        self.heading(
            ui,
            title,
            &format!("{} tracks in this collection", ids.len()),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Play all").clicked() {
                if let Some(id) = ids.first() {
                    self.play_list(ids.to_vec(), *id);
                }
            }
            let label = if self.library.smart_shuffle {
                "Smart Shuffle"
            } else {
                "Shuffle play"
            };
            if ui
                .add_enabled(!ids.is_empty(), Button::new(label))
                .clicked()
            {
                self.shuffle_play(&ids);
            }
            if ui.button("Import").clicked() {
                self.pick_files();
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter title, artist or album")
                    .desired_width(220.0),
            );
        });
        if let Some(p) = playlist {
            if ui
                .button("Delete playlist only")
                .on_hover_text("Does not delete audio files")
                .clicked()
            {
                if p < self.library.playlists.len() {
                    self.library.playlist_folders.remove_local(p);
                    self.library.playlists.remove(p);
                    self.back.clear();
                    self.forward.clear();
                    self.page = Page::Library;
                    self.save();
                    self.open_page(Page::Library);
                    return;
                }
            }
        }
        let visible = self.filtered_order(source, ids);
        self.track_slice(ui, &visible, playlist);
    }
    fn track_rows(&mut self, ui: &mut egui::Ui, ids: Vec<usize>, playlist: Option<usize>) {
        self.track_slice(ui, &ids, playlist);
    }
    fn track_slice(&mut self, ui: &mut egui::Ui, ids: &[usize], playlist: Option<usize>) {
        if ids.is_empty() {
            ui.label(RichText::new("No matching local tracks.").weak());
            return;
        }
        // Reserve the full scroll extent. Only visible rows and one neighbour
        // on each side need labels, artwork and menus. Keep all ids for Play.
        let glass = self.custom_page();
        let v2 = self.liquid_v2();
        let height = if v2 {
            56.
        } else if self.liquid() {
            55.
        } else if glass {
            60.
        } else {
            58.
        };
        let spacing = if v2 { 0. } else { ui.spacing().item_spacing.y };
        let stride = height + spacing;
        let (list, area) = ui.allocate_space(vec2(
            ui.available_width(),
            stride * ids.len() as f32 - spacing,
        ));
        let clip = ui.clip_rect();
        let first = (((clip.top() - area.top()) / stride).floor() as usize).saturating_sub(1);
        let last = (((clip.bottom() - area.top()) / stride).ceil() as usize)
            .saturating_add(1)
            .min(ids.len());
        if first >= last {
            return;
        }
        if v2 {
            ui.painter().add(self.library.glass_theme.finish().panel(
                area,
                liquid_v2::RADIUS,
                Color32::from_rgb(26, 32, 42),
            ));
        }
        let mut rows = ui.new_child(egui::UiBuilder::new().id_salt(list).max_rect(area));
        rows.skip_ahead_auto_ids(first);
        for (index, &id) in ids.iter().enumerate().take(last).skip(first) {
            let bounds = Rect::from_min_size(
                area.min + vec2(0., stride * index as f32),
                vec2(area.width(), height),
            );
            let ui =
                &mut rows.new_child(egui::UiBuilder::new().id_salt((index, id)).max_rect(bounds));
            let Some(t) = self.library.tracks.get(id).cloned() else {
                continue;
            };
            let selected = self.current == Some(id);
            if self.liquid() {
                let bounds = if v2 {
                    liquid_v2::row(ui, bounds, index == 0, index + 1 == ids.len(), selected);
                    bounds.shrink2(vec2(14., 0.))
                } else {
                    bounds
                };
                self.liquid_track(ui, bounds, id, ids, playlist, &t);
                continue;
            }
            let card = if glass {
                glass_card(ui, selected.then(|| self.desktop_accent()))
            } else {
                let fill = if selected {
                    self.desktop_accent().gamma_multiply(0.18)
                } else {
                    ui.visuals().faint_bg_color.gamma_multiply(0.55)
                };
                Frame::new().fill(fill).corner_radius(8)
            };
            card.inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(42.), Sense::hover());
                    self.art(ui, r, Some(stream::cover(&t.path)), &t.title);
                    let text_width = (ui.available_width() - 200.0).max(110.0);
                    let details = ui.allocate_ui_with_layout(
                        [text_width, 42.0].into(),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let title = ui.add(
                                egui::Label::new(RichText::new(&t.title).strong())
                                    .truncate()
                                    .sense(Sense::hover()),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}  ·  {}", t.artist, t.album))
                                        .weak()
                                        .size(12.0),
                                )
                                .truncate(),
                            );
                            title.rect
                        },
                    );
                    let duration = ui.label(RichText::new(clock(t.seconds)).weak().size(12.0));
                    let row = ui.interact(
                        r.union(duration.rect),
                        details.response.id.with(id),
                        Sense::click(),
                    );
                    self.song_menu(&row, SongRow::Library(id));
                    if row.clicked()
                        && row
                            .interact_pointer_pos()
                            .is_none_or(|p| details.inner.contains(p))
                    {
                        self.play_list(ids.to_vec(), id);
                    }
                    if ui.small_button("Play").clicked() {
                        self.play_list(ids.to_vec(), id);
                    }
                    if ui
                        .small_button(if self.library.favorites.contains(&id) {
                            "Liked"
                        } else {
                            "Like"
                        })
                        .clicked()
                    {
                        self.library.toggle_favorite(id);
                        self.save();
                    }
                    ui.menu_button("More", |ui| self.track_options(ui, id, playlist));
                });
            });
        }
    }
    fn now_playing_art(&mut self, ui: &Ui, id: usize, r: Rect, radius: u8) {
        let Some(track) = self.library.tracks.get(id) else {
            return;
        };
        // A sharp cover for this page; the small one stands in while it loads.
        let small = stream::cover(&track.path);
        let online = stream::id_of(&track.path).filter(|_| !self.library.offline);
        let large = online
            .map(|v| {
                let saved = self.library.covers.get(&v).map(String::as_str);
                art::Key::Large(art::large_urls(&v, saved))
            })
            .or_else(|| match &small {
                Key::File(path) => Some(Key::LargeFile(path.clone())),
                _ => None,
            });
        // Keep using the player's thumbnail until the full-size
        // artwork arrives. A running video needs neither request.
        let texture = large
            .and_then(|key| self.art.get(key, ui.ctx(), r.width()))
            .or_else(|| {
                if self.library.offline && matches!(small, Key::Remote(_)) {
                    return None;
                }
                self.art.get(small, ui.ctx(), r.width())
            });
        if let Some(t) = texture {
            egui::Image::new(&t).corner_radius(radius).paint_at(ui, r);
        } else {
            fallback(ui, r, &track.title, self.desktop_accent());
        }
    }

    fn now_playing(&mut self, ui: &mut egui::Ui) {
        ui.add_space(26.);
        let Some(id) = self.current else {
            ui.label("Play a song from Home, Search or your library to begin.");
            return;
        };
        let has_video = self.video_source(id, ui.ctx()).is_some();
        let Some(track) = self.library.tracks.get(id) else {
            return;
        };
        let title = track.title.clone();
        let artist = track.artist.clone();
        let album = if has_video {
            "YouTube".to_owned()
        } else {
            track.album.clone()
        };
        ui.columns(2, |cols| {
            let left = &mut cols[0];
            if has_video {
                self.video_mode_switch(left, id);
                left.add_space(8.);
            }
            let video = self.video_candidate(id, left.ctx());
            let width = left.available_width().min(900.);
            let slot = video.filter(|_| width >= 356.).map(|video| {
                let (r, _) =
                    left.allocate_exact_size(vec2(width, width * 9. / 16.), Sense::hover());
                self.video.reserve(id, video, r, left.clip_rect());
                r
            });
            let cover = if let Some(r) = slot {
                left.painter().rect_filled(r, 6., Color32::BLACK);
                (!self.video.started())
                    .then(|| Rect::from_center_size(r.center(), Vec2::splat(r.height())))
            } else {
                let size = width.clamp(100., 325.);
                let (r, _) = left.allocate_exact_size(Vec2::splat(size), Sense::hover());
                Some(r)
            };
            if let Some(r) = cover.filter(|r| left.is_rect_visible(*r)) {
                self.now_playing_art(left, id, r, 6);
            }
            cols[0].add_space(8.0);
            cols[0].label(RichText::new(&title).size(25.0).strong());
            cols[0].label(RichText::new(&artist).size(17.0).weak());
            cols[0].label(&album);
            self.lyrics_view(&mut cols[1], id);
        });
    }
    fn lyric_controls(&mut self, ui: &mut Ui, id: usize, offset: &mut f32) {
        let v2 = self.liquid_v2();
        let action = |ui: &mut Ui, label: &str| {
            if v2 {
                ui.button(label)
            } else {
                ui.small_button(label)
            }
            .clicked()
        };
        if !self.library.offline && action(ui, "Cari ulang") {
            self.reload_lyrics();
        }
        if !self.lyrics.is_empty() && action(ui, "Sinkronkan manual") {
            self.start_sync(id);
        }
        if self.lyrics.timed()
            && ui
                .add(
                    egui::DragValue::new(&mut *offset)
                        .range(-30.0..=30.0)
                        .speed(0.1)
                        .prefix("Offset ")
                        .suffix(" s"),
                )
                .changed()
        {
            self.lyrics_online.cancel();
            self.library.offsets.insert(id, *offset);
            self.save();
        }
    }
    fn lyrics_view(&mut self, ui: &mut Ui, id: usize) {
        let mut offset = *self.library.offsets.get(&id).unwrap_or(&0.);
        if self.sync.as_ref().is_some_and(|s| s.id != id) {
            self.save_sync();
        }
        if self.liquid_v2() {
            self.v2_lyrics(ui, id, offset);
            return;
        }
        if self.sync.is_some() {
            self.sync_view(ui);
            return;
        }
        ui.horizontal(|ui| {
            ui.heading("Lyrics");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.lyric_controls(ui, id, &mut offset);
            });
        });
        ui.label(RichText::new(&self.lyrics_online.source).small().weak());
        if !self.lyrics.is_empty() {
            self.lyric_options(ui);
        }
        ui.add_space(8.);
        if self.lyrics.is_empty() {
            ui.label(if self.lyrics_online.loading() {
                "Mencari lirik…"
            } else if self.waiting.is_some() {
                "Memuat lagu…"
            } else {
                "Lirik tidak ditemukan. Kamu bisa menaruh file .lrc atau .txt di samping file lagu."
            });
            return;
        }
        self.lyrics_body(ui, id, offset);
    }
    fn lyrics_body(&mut self, ui: &mut Ui, id: usize, offset: f32) {
        if self.lyrics.timed() {
            let pos = self.position() - offset;
            self.schedule_lyric_cue(ui.ctx(), pos);
            if let Some(line) = self.karaoke(ui, id, pos) {
                self.seek((line + offset).max(0.));
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt(("lyrics", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for i in 0..self.lyrics.len() {
                    let (text, reading) = self.lyric_text(i, false);
                    ui.add(egui::Label::new(RichText::new(text).size(21.)).wrap());
                    if let Some(latin) = reading {
                        ui.add(egui::Label::new(RichText::new(latin).size(16.).weak()).wrap());
                        ui.add_space(6.);
                    }
                }
            });
    }
    /// Slowly drifting light in the colours of the cover.
    fn ambience(&mut self, ui: &Ui, r: Rect) {
        let colors = self
            .current
            .and_then(|i| self.library.tracks.get(i))
            .and_then(|t| self.art.colors(&stream::cover(&t.path)))
            .unwrap_or([self.desktop_accent(); 3]);
        let t = ui.input(|i| i.time) as f32;
        let painter = ui.painter().with_clip_rect(r);
        let spots = [(0.18, 0.3, 0.11), (0.72, 0.2, 0.08), (0.55, 0.85, 0.14)];
        for (n, ((x, y, speed), color)) in spots.into_iter().zip(colors).enumerate() {
            let phase = t * speed * 2.0 + n as f32 * 2.1;
            let center = r.min
                + vec2(
                    r.width() * (x + 0.12 * phase.sin()),
                    r.height() * (y + 0.14 * (phase * 0.8).cos()),
                );
            let pulse = 1.0 + 0.08 * (t * 0.9 + n as f32).sin();
            let radius = Vec2::splat(r.width() * 0.42 * pulse);
            lyric_view::glow(&painter, center, radius, color.gamma_multiply(0.8), 52);
        }
    }
    fn settings(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.heading("Settings");
        ui.add_space(8.);
        self.interface_selector(ui);
        if self.liquid_v2()
            && ui
                .checkbox(
                    &mut self.library.animated_transitions,
                    "Animated Transitions",
                )
                .on_hover_text("Animasi singkat saat pindah halaman, tab Library, dan antrean.")
                .changed()
        {
            self.transitions = Default::default();
            self.request_library_save();
        }
        if self.liquid() {
            ui.add_space(8.);
            self.glass_settings(ui);
        }
        ui.separator();
        ui.add_space(8.);
        self.updater.ui(ui, ctx, self.library.offline, self.saving);
        ui.separator();
        ui.add_space(8.);
        self.brand.ui(ui);
        ui.separator();
        ui.add_space(8.);
        self.output_selector(ui);
        ui.separator();
        ui.add_space(8.);
        self.performance_settings(ui);
        ui.separator();
        ui.add_space(8.);
        self.streaming_diagnostics(ui);
        if !self.library.liquid_glass {
            ui.separator();
            ui.add_space(8.);
            self.home_settings(ui);
        }
        ui.add_space(12.);
        ui.separator();
        self.mini_player_settings(ui);
        ui.add_space(12.);
        ui.separator();
        self.romanized_settings(ui);
        ui.add_space(12.);
        ui.separator();
        self.keybind_settings(ui);
        ui.add_space(12.);
        ui.separator();
        ui.add_space(8.);
        if ui
            .checkbox(&mut self.library.smart_shuffle, "Smart Shuffle")
            .changed()
        {
            if self.shuffle {
                self.shuffle_upcoming();
            }
            self.save_session();
        }
        ui.weak("Beri jarak pada lagu yang baru diputar dan lagu dari artis yang sama. Matikan untuk menggunakan acak biasa.");
        ui.add_space(8.);
        self.autoplay_switch(ui);
        ui.weak("Lanjutkan dengan lagu serupa saat antrean habis. Lagu YouTube memakai rekomendasi YouTube Music. Untuk file lokal atau mode offline, pilihan diambil dari koleksimu.");
        ui.add_space(8.);
        ui.separator();
        ui.add_space(8.);
        ui.label(RichText::new("YouTube Music").strong().size(18.));
        if ui
            .checkbox(&mut self.library.offline, "Offline mode")
            .changed()
        {
            if self.library.offline {
                self.clear_online_session()
            }
            self.save()
        }
        ui.label("Online mode loads the YouTube Music catalog and plays songs directly (needs yt-dlp, see setup-youtube.bat). Your own matching files take priority. Right-click a song and choose Add to queue.");
        ui.horizontal(|ui| {
            ui.label("Region");
            let edit = ui.add(
                TextEdit::singleline(&mut self.library.region)
                    .char_limit(2)
                    .desired_width(55.),
            );
            if edit.lost_focus() {
                self.library.region = self.library.region.to_uppercase();
                self.save()
            }
        });
        ui.add_space(12.);
        ui.label(RichText::new("Pemutaran lagu online").strong().size(18.));
        if ui
            .checkbox(
                &mut self.library.stream,
                "Streaming langsung (audio tidak disimpan)",
            )
            .changed()
        {
            self.save()
        }
        ui.label("Aktif: lagu diputar dari memori sambil dimuat dan tidak bisa diputar offline. Mati: lagu diunduh ke cache dulu, lalu bisa diputar ulang tanpa internet.");
        if !self.last_playback.is_empty() {
            ui.label(RichText::new(format!("Lagu terakhir: {}", self.last_playback)).strong());
        }
        let folder = stream::store_dir().map(|d| d.display().to_string());
        ui.label(format!(
            "Folder cache: {}",
            folder.unwrap_or_else(|| "tidak tersedia".into())
        ));
        ui.horizontal(|ui| {
            if ui.button("Ganti folder…").clicked() {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.set_cache_dir(Some(folder));
                }
            }
            if self.library.cache_dir.is_some() && ui.button("Pakai bawaan").clicked() {
                self.set_cache_dir(None);
            }
        });
        ui.add_space(12.);
        self.network_settings(ui);
        ui.add_space(12.);
        ui.label(RichText::new("Dynamic Island").strong().size(18.));
        let mut changed = ui
            .checkbox(
                &mut self.library.island_small,
                "Kecil saat tidak disorot mouse",
            )
            .changed();
        changed |= ui
            .checkbox(&mut self.library.island_lyrics, "Tampilkan lirik")
            .changed();
        let mut size = self.library.island_scale * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut size, 80.0..=140.0)
                    .text("Ukuran")
                    .suffix("%"),
            )
            .changed()
        {
            self.library.island_scale = size / 100.0;
            changed = true;
        }
        let mut solid = self.library.island_opacity * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut solid, 30.0..=100.0)
                    .text("Kepekatan latar")
                    .suffix("%"),
            )
            .changed()
        {
            self.library.island_opacity = solid / 100.0;
            changed = true;
        }
        if self.island_theme_settings(ui, changed) {
            self.save()
        }
        if ui.button("Buka Dynamic Island").clicked() {
            self.enter_island(ctx)
        }
        ui.add_space(12.);
        self.discord_settings(ui);
        ui.add_space(12.);
        ui.label(RichText::new("Google account").strong().size(18.));
        ui.label("Sign in with Google memuat semua playlist di library YouTube Music-mu. Halaman login Google dibuka di jendela terpisah; sesinya disimpan browser Edge WebView2 di komputer ini sampai kamu Sign out. Ini cara tidak resmi, seperti pemutar pihak ketiga lain.");
        if web::active() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Playlist saya").clicked() {
                    self.show_youtube_lists(ctx)
                }
                if ui.button("Lagu disukai").clicked() {
                    self.go(ctx, Request::Likes)
                }
                if ui.button("Sign out").clicked() {
                    self.web_sign_out()
                }
            });
        } else if self.web_login.is_some() {
            ui.label("Menunggu login di jendela Google…");
        } else if ui
            .add_enabled(!self.library.offline, Button::new("Sign in with Google"))
            .clicked()
        {
            self.web_sign_in(ctx)
        }
        ui.collapsing("Optional YouTube Data API key", |ui| {
            ui.label("For official public video search. Not needed for the default catalog.");
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.api_key)
                        .password(true)
                        .desired_width(265.),
                );
                if ui.button("Clear").clicked() {
                    self.api_key.clear()
                }
                if !self.api_key.is_empty() && ui.button("Music charts").clicked() {
                    self.go(ctx, Request::Google(String::new()))
                }
            });
        });
        ui.add_space(12.);
        if !self.library.liquid_glass {
            ui.label(RichText::new("Appearance").strong().size(18.));
            if ui
                .checkbox(&mut self.library.light, "Light theme")
                .changed()
            {
                self.theme(ctx);
                self.save()
            }
            ui.horizontal(|ui| {
                ui.label("Accent");
                for (i, color) in ACCENTS.iter().enumerate() {
                    if ui
                        .add_sized(
                            [35., 28.],
                            Button::new(
                                RichText::new(if self.library.accent == i { "✓" } else { "" })
                                    .color(Color32::BLACK),
                            )
                            .fill(*color),
                        )
                        .clicked()
                    {
                        self.library.accent = i;
                        self.save();
                        self.theme(ctx)
                    }
                }
            });
        }
        ui.add_space(14.);
        if let Some(p) = Library::location() {
            ui.weak(format!("Local storage   {}", p.display()));
        }
        if !self.saving {
            ui.label(
                "Your library could not be read. Saving is disabled to preserve the original file.",
            );
        }
        ui.weak(concat!(
            "Agadev Music ",
            env!("CARGO_PKG_VERSION"),
            "  ·  Independent Rust client"
        ));
    }
    fn library(&mut self, ui: &mut Ui, signed_in: bool) {
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [
                "Songs",
                "Albums",
                "Artists",
                "Playlists",
                "Smart Playlists",
                "Aga Dev Wrapped",
                "Listening Statistics",
            ]
            .iter()
            .enumerate()
            {
                if ui.selectable_label(self.tab == i, *name).clicked() {
                    self.tab = i;
                    self.filter.clear()
                }
            }
        });
        self.transitions.page(ui, Page::Library, self.tab);
        if self.tab == 0 {
            self.list_page(ui, "Library", Page::Library, None)
        } else if self.tab == 4 {
            self.smart_playlists_view(ui)
        } else if self.tab == 5 {
            self.wrapped_view(ui)
        } else if self.tab == 6 {
            self.listening_statistics(ui)
        } else if self.tab == 3 {
            ui.horizontal(|ui| {
                ui.heading("Playlists");
                self.folder_button(ui);
            });
            self.library_folder_rows(ui, signed_in);
        } else {
            self.library_groups(ui);
        }
    }
    pub(super) fn interface(&mut self, ctx: &egui::Context) {
        self.list_cache
            .release_unused(&self.results, self.page, self.tab);
        let immersive = self.paint_window(ctx);
        let was_mini = self.mini;
        self.player(ctx, immersive);
        if was_mini || self.mini {
            return;
        }
        self.begin_transitions(ctx);
        let signed_in = self.page != Page::NowPlaying && web::active();
        if self.page != Page::NowPlaying {
            self.sidebar(ctx, immersive, signed_in);
            self.bar(ctx, immersive);
        }
        self.queue_panel(ctx, immersive);
        let base = if self.liquid() {
            liquid::BASE
        } else {
            ctx.style().visuals.extreme_bg_color
        };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(if immersive {
                        Color32::TRANSPARENT
                    } else {
                        base
                    })
                    .inner_margin(Margin::symmetric(24, 12)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect().expand2(vec2(24., 12.));
                self.size_background(ctx, r.size());
                if self.liquid_v2() {
                    liquid_v2::style(ui, self.desktop_accent());
                    if matches!(self.page, Page::Settings | Page::Sound) {
                        ui.painter().add(
                            self.library
                                .glass_theme
                                .finish()
                                .settings_panel(ui.max_rect().expand(10.)),
                        );
                    }
                } else if self.liquid() {
                    liquid::style(ui);
                    if self.page != Page::NowPlaying {
                        liquid::daylight(ui, r);
                    }
                    if matches!(self.page, Page::Settings | Page::Sound) {
                        let tint = self.library.glass_theme.settings_tint();
                        if tint != Color32::TRANSPARENT {
                            ui.painter()
                                .rect_filled(ui.max_rect().expand(9.), 12., tint);
                        }
                    }
                } else if self.custom_page() {
                    self.paint_content(ui, r, immersive);
                    if matches!(self.page, Page::Settings | Page::Sound) {
                        ui.painter().rect_filled(
                            ui.max_rect().expand(9.),
                            12.,
                            ui.visuals().panel_fill.gamma_multiply(0.75),
                        );
                    }
                } else {
                    home::gradient(ui, r);
                }
                if self.page == Page::NowPlaying && (!self.library.light || self.liquid()) {
                    self.ambience(ui, r);
                }
                if self.page == Page::NowPlaying {
                    ui.horizontal(|ui| {
                        let close = if self.liquid_v2() {
                            now_playing_v2::back_button(ui, self.library.glass_theme.finish())
                        } else {
                            ui.button("Close").clicked()
                        };
                        if close {
                            if self.back.is_empty() {
                                self.open_page(Page::Library)
                            } else {
                                self.travel(ctx, true)
                            }
                        }
                        if self.video.started() {
                            let key = self.library.keybinds.key(keybinds::Action::Cinema);
                            let label = if key.is_empty() {
                                "Cinema Mode".to_owned()
                            } else {
                                format!("Cinema Mode    {key}")
                            };
                            if ui
                                .button(label)
                                .on_hover_text("Tonton layar penuh • Esc untuk keluar")
                                .clicked()
                            {
                                self.set_cinema(ctx, true);
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !self.show_queue {
                                window_controls::buttons(ui, self.liquid());
                            }
                            window_controls::drag_area(ui, ui.available_rect_before_wrap());
                        });
                    });
                }
                if let Some(text) = self.retry_notice() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(text);
                        if self.retry_available() && ui.small_button("Coba lagi").clicked() {
                            self.retry_now();
                        }
                        if self.retry_active() == Some(false)
                            && !self.library.offline
                            && ui.small_button("Lanjutkan").clicked()
                        {
                            self.toggle_play();
                        }
                        if ui.small_button("Dismiss").clicked() {
                            self.dismiss_retry();
                        }
                    });
                }
                if !self.status.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&self.status);
                        if ui.small_button("Dismiss").clicked() {
                            self.status.clear()
                        }
                    });
                }
                if self.page != Page::Library {
                    self.transitions.page(ui, self.page, 0);
                }
                // The glass layout stays fixed. Only the lyrics pane scrolls,
                // so a native video never moves under the player or header.
                if self.page == Page::NowPlaying && self.liquid_v2() {
                    self.now_playing_v2(ui);
                    return;
                }
                ScrollArea::vertical()
                    .id_salt((
                        "page",
                        std::mem::discriminant(&self.page),
                        self.route.as_ref().map(Request::name),
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Home | Page::Catalog | Page::Explore => self.online(ui),
                        Page::Sound => self.sound(ui),
                        Page::Library => self.library(ui, signed_in),
                        Page::History => {
                            if ui.button("Aga Dev Wrapped").clicked() {
                                self.open_page(Page::Library);
                                self.tab = 5;
                            }
                            self.list_page(ui, "History", Page::History, None)
                        }
                        Page::Favorites => self.list_page(ui, "Favorites", Page::Favorites, None),
                        Page::Playlist(i) => {
                            if let Some(name) =
                                self.library.playlists.get(i).map(|p| p.name.clone())
                            {
                                self.list_page(ui, &name, Page::Playlist(i), Some(i))
                            }
                        }
                        Page::Settings => self.settings(ui, ctx),
                        Page::NowPlaying => self.now_playing(ui),
                    });
            });
        self.folder_dialog(ctx);
        if !self.mini && self.island.is_none() && self.cinema.is_none() {
            window_controls::window_edges(ctx);
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use egui::{Event, PointerButton};

    #[test]
    fn long_lists_preserve_extent_and_render_the_correct_scrolled_rows() {
        let mut lib = Library::default();
        lib.offline = true;
        lib.tracks = (0..1500)
            .map(|i| Track {
                path: stream::path_for("example0001").unwrap(),
                title: format!("Title {i}"),
                artist: "Artist".into(),
                album: "Album".into(),
                seconds: 90.,
            })
            .collect();
        let mut app = App::from_library(lib, false, String::new());
        app.page = Page::Library;
        let ctx = egui::Context::default();
        app.theme(&ctx);
        for (glass, liquid, step) in [(false, false, 67.), (true, false, 69.), (true, true, 64.)] {
            app.library.liquid_glass = liquid;
            app.library.home =
                serde_json::from_str(if glass { r#"{"mode":"Color"}"# } else { "{}" }).unwrap();
            for first in [0, 753, 1496] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 280.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let rect = ui.max_rect().translate(vec2(0., -(first as f32) * step));
                            let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                            app.track_rows(&mut rows, (0..1500).collect(), None);
                            assert!((rows.min_rect().height() - (1500. * step - 9.)).abs() < 1.);
                        });
                    },
                );
                let titles: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text().starts_with("Title ") => {
                            Some(t.galley.text())
                        }
                        _ => None,
                    })
                    .collect();
                assert!(titles.len() <= 7);
                assert!(
                    titles.contains(&format!("Title {first}").as_str()),
                    "{titles:?}"
                );
                if first == 1496 {
                    assert!(titles.contains(&"Title 1499"));
                }
            }
        }
    }

    #[test]
    fn home_rows_refresh_after_history_favorites_and_imports() {
        let mut app = App::from_library(Library::default(), false, String::new());
        assert!(app.home_rows().local.is_empty());
        for i in 0..30 {
            app.library.tracks.push(Track {
                path: format!("track-{i}.wav").into(),
                title: format!("Title {i}"),
                artist: "Artist".into(),
                album: String::new(),
                seconds: 90.,
            });
        }
        assert_eq!(app.home_rows().local.len(), 20);
        assert!(app.home_rows().mix.is_empty());
        app.library.record(0);
        app.save();
        assert_eq!(app.home_rows().mix, (1..9).collect::<Vec<_>>());
        app.library.toggle_favorite(1);
        app.save();
        assert_eq!(app.home_rows().mix, (2..10).collect::<Vec<_>>());
    }

    #[test]
    fn right_click_song_actions_keep_playback_untouched() {
        for (local, action) in [
            (false, "Add to queue"),
            (true, "Add to queue"),
            (false, "Play Next"),
            (true, "Play Next"),
            (false, "Add to favorites"),
            (false, "Add to playlist"),
            (false, "Share"),
        ] {
            let ctx = egui::Context::default();
            let mut app = App::from_library(Library::default(), false, String::new());
            let song = Item {
                id: "testqueue01".into(),
                title: "QueueTest".into(),
                subtitle: "Song • Artist".into(),
                shelf: "Trending".into(),
                image: String::new(),
                kind: Kind::Song,
            };
            if local {
                app.library.tracks.push(Track {
                    path: "example.wav".into(),
                    title: song.title.clone(),
                    artist: "Artist".into(),
                    album: String::new(),
                    seconds: 120.,
                });
            }
            app.library.playlists.push(Playlist {
                name: "Road trip".into(),
                tracks: vec![],
            });
            let songs: std::sync::Arc<[Item]> = std::sync::Arc::from([song.clone()]);
            let other = Item {
                id: "testqueue02".into(),
                title: "Other".into(),
                ..song.clone()
            };
            let copied = std::cell::RefCell::new(Vec::new());
            let draw = |a: &mut App, events| {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 600.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if local {
                                a.track_rows(ui, vec![0], None);
                            } else if action == "Share" {
                                let dy = (47. + ui.spacing().item_spacing.y) * 800.;
                                let area = ui.max_rect().translate(vec2(0., -dy));
                                let mut list = ui.new_child(egui::UiBuilder::new().max_rect(area));
                                virtual_lists::vertical(&mut list, 1000, 47., |ui, i, slot, r| {
                                    let target = if i == 802 { &song } else { &other };
                                    a.catalog_row(ui, target, true, slot, r);
                                });
                            } else {
                                a.strips(ui, &songs, true);
                            }
                        });
                    },
                );
                for command in output.platform_output.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        copied.borrow_mut().push(text);
                    }
                }
                output
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(t) => Some((
                            t.galley.text().to_owned(),
                            t.visual_bounding_rect().center(),
                        )),
                        _ => None,
                    })
                    .collect::<std::collections::HashMap<_, _>>()
            };
            let click = |a: &mut App, pos, button| {
                let event = |pressed| Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                };
                draw(a, vec![Event::PointerMoved(pos), event(true)]);
                draw(a, vec![event(false)]);
            };
            draw(&mut app, vec![]);
            let at = draw(&mut app, vec![])["QueueTest"];
            click(&mut app, at, PointerButton::Secondary);
            assert!(app.picker.is_none() && app.queue.is_empty());
            let menu = draw(&mut app, vec![]);
            assert_eq!(menu.contains_key("Share"), !local);
            assert_eq!(app.library.tracks.len(), if local { 1 } else { 0 });
            let target = if action == "Add to playlist" {
                draw(&mut app, vec![Event::PointerMoved(menu[action])]);
                draw(&mut app, vec![])["Road trip"]
            } else {
                menu[action]
            };
            click(&mut app, target, PointerButton::Primary);
            assert!(app.current.is_none() && app.audio.is_none() && app.waiting.is_none());
            assert!(app.picker.is_none() && app.library.history.is_empty());
            match action {
                "Add to favorites" => assert_eq!(app.library.favorites, [0]),
                "Add to playlist" => assert_eq!(app.library.playlists[0].tracks, [0]),
                "Share" => {
                    assert!(app.library.tracks.is_empty());
                    assert_eq!(copied.into_inner(), [song.url().unwrap()]);
                }
                _ => {
                    assert_eq!(app.queue, [0]);
                    assert!(app.show_queue);
                }
            }
        }
    }
}
