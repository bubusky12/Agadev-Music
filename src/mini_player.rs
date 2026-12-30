//! The compact window shares the normal player's transport and audio state.
use super::*;
use egui::{ViewportCommand, WindowLevel};
use serde::{Deserialize, Serialize};

pub(super) const SLIDER: f32 = 68.;
// Reserve both gaps and the mute button when adding the slider.
const VOLUME_WIDTH: f32 = SLIDER + 6. + 30. + 6.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Size {
    Compact,
    #[default]
    Standard,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    size: Size,
    cover: bool,
    artist: bool,
    volume: bool,
    tinted: bool,
    always_on_top: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::Standard,
            cover: true,
            artist: true,
            volume: false,
            tinted: false,
            always_on_top: false,
        }
    }
}

struct Row {
    cover: Option<Rect>,
    info: Rect,
    transport: Rect,
    controls: Rect,
}

#[derive(Clone, Copy, Default)]
struct Desktop {
    size: Option<Vec2>,
    origin: Option<egui::Pos2>,
    maximized: bool,
}

impl Options {
    fn extra_width(self) -> f32 {
        if self.volume {
            VOLUME_WIDTH
        } else {
            0.
        }
    }

    fn dimensions(self) -> (Vec2, Vec2) {
        let (min, size) = match self.size {
            Size::Compact => (vec2(360., 64.), vec2(420., 68.)),
            Size::Standard => (vec2(490., 82.), vec2(580., 90.)),
            Size::Wide => (vec2(560., 92.), vec2(700., 104.)),
        };
        let extra = vec2(self.extra_width(), 0.);
        (min + extra, size + extra)
    }

    fn row(self, area: Rect) -> Row {
        let y = area.center().y + 4.;
        let side = match self.size {
            Size::Compact => 38.,
            Size::Standard => 48.,
            Size::Wide => 64.,
        };
        let left = area.left() + 14.;
        let cover = self
            .cover
            .then(|| Rect::from_center_size(pos2(left + side * 0.5, y), Vec2::splat(side)));
        let controls = Rect::from_min_max(
            pos2(area.right() - 42. - self.extra_width(), y - 22.),
            pos2(area.right() - 12., y + 22.),
        );
        let transport = Rect::from_center_size(pos2(controls.left() - 71., y), vec2(110., 44.));
        let x = cover.map_or(left, |r| r.right() + 12.);
        let info = Rect::from_min_max(
            pos2(x, y - 21.),
            pos2((transport.left() - 12.).max(x), y + 21.),
        );
        Row {
            cover,
            info,
            transport,
            controls,
        }
    }
}

impl App {
    pub(crate) fn switch_mini(&mut self, ctx: &egui::Context) {
        if self.island.is_some() {
            return;
        }
        self.set_cinema(ctx, false);
        self.mini = !self.mini;
        self.volume_slider = None;
        let id = egui::Id::new("before-mini-player");
        let (min, size, restore) = if self.mini {
            let previous = ctx.input(|i| {
                let v = i.viewport();
                Desktop {
                    size: v.inner_rect.map(|r| r.size()),
                    origin: v.outer_rect.map(|r| r.min),
                    maximized: v.maximized == Some(true),
                }
            });
            ctx.data_mut(|data| data.insert_temp(id, previous));
            let (min, size) = self.library.mini_player.dimensions();
            (min, size, Desktop::default())
        } else {
            let previous = ctx
                .data_mut(|data| data.remove_temp::<Desktop>(id))
                .unwrap_or_default();
            let min = vec2(1040., 640.);
            (
                min,
                previous.size.unwrap_or(vec2(1280., 800.)).max(min),
                previous,
            )
        };
        let level = if self.mini && self.library.mini_player.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        // The compact player has no desktop header of its own.
        ctx.send_viewport_cmd(ViewportCommand::Decorations(self.mini));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        // A player dragged to the bottom-right could leave most of the
        // desktop player offscreen if we only restored its size.
        if let Some(origin) = restore.origin {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
        }
        if restore.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        ctx.request_repaint();
    }

    pub(super) fn player_background(&self, mini: bool) -> Color32 {
        let base = if self.library.light {
            Color32::WHITE
        } else {
            Color32::from_rgb(12, 13, 17)
        };
        if mini && self.library.mini_player.tinted {
            base.lerp_to_gamma(self.accent(), 0.18)
        } else {
            base
        }
    }

    pub(super) fn mini_player_settings(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Mini Player").strong().size(18.));
        let opts = &mut self.library.mini_player;
        let old = *opts;
        ui.horizontal_wrapped(|ui| {
            ui.label("Ukuran");
            ui.selectable_value(&mut opts.size, Size::Compact, "Kecil");
            ui.selectable_value(&mut opts.size, Size::Standard, "Standar");
            ui.selectable_value(&mut opts.size, Size::Wide, "Lebar");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut opts.cover, "Sampul");
            ui.checkbox(&mut opts.artist, "Nama artis");
            ui.checkbox(&mut opts.volume, "Kontrol volume");
            ui.checkbox(&mut opts.tinted, "Latar warna aksen");
            ui.checkbox(&mut opts.always_on_top, "Selalu di atas");
        });
        let (min, size) = opts.dimensions();
        if *opts != old {
            self.save();
        }
        if ui.available_width() >= min.x {
            let dimensions = vec2(size.x.min(ui.available_width()), size.y);
            let (area, _) = ui.allocate_exact_size(dimensions, Sense::hover());
            if ui.is_rect_visible(area) {
                let mut preview = ui.new_child(egui::UiBuilder::new().max_rect(area));
                // The full player uses the app theme even over a custom wallpaper.
                *preview.visuals_mut() = ui.ctx().style().visuals.clone();
                preview
                    .painter()
                    .rect_filled(area, 8., self.player_background(true));
                let rail = area.shrink2(vec2(8., 5.));
                preview.painter().line_segment(
                    [rail.min, rail.right_top()],
                    Stroke::new(3_f32, preview.visuals().faint_bg_color),
                );
                preview.painter().line_segment(
                    [rail.min, pos2(rail.left() + rail.width() * 0.4, rail.top())],
                    Stroke::new(3_f32, self.accent()),
                );
                self.mini_row(&mut preview, true);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Buka Mini Player").clicked() {
                self.switch_mini(ui.ctx());
            }
            if ui.button("Pulihkan bawaan").clicked() {
                self.library.mini_player = Options::default();
                self.save();
            }
        });
    }

    pub(super) fn mini_row(&mut self, ui: &mut Ui, preview: bool) {
        let opts = self.library.mini_player;
        let row = opts.row(ui.max_rect());
        let accent = self.accent();
        let fg = ui.visuals().text_color();
        let track = self.current.and_then(|id| self.library.tracks.get(id));
        let (title, artist) = match track {
            Some(t) => (t.title.as_str(), t.artist.as_str()),
            None if preview => ("Judul lagu", "Nama artis"),
            None => ("Nothing playing", "Choose a song"),
        };
        if opts.artist {
            summary(ui, row.info, title, artist);
        } else {
            line(ui, row.info.translate(vec2(0., 12.)), title, 15., fg);
        }
        if let Some(r) = row.cover {
            if preview {
                fallback(ui, r, title, accent);
            } else {
                let key = track.map(|t| stream::cover(&t.path));
                self.art(ui, r, key, "Agadev Music");
            }
        }
        if preview {
            // A purely visual preview avoids a second slider stealing key focus.
            let center = row.transport.center();
            for (name, x) in [("Previous", -40.), ("Next", 40.)] {
                icon(ui, row.transport.translate(vec2(x, 0.)), name, fg);
            }
            ui.painter().circle_filled(center, 18., fg);
            icon(ui, row.transport, "Play", ui.visuals().extreme_bg_color);
            icon(
                ui,
                Rect::from_center_size(
                    row.controls.right_center() - vec2(15., 0.),
                    Vec2::splat(30.),
                ),
                "Restore",
                fg,
            );
            if opts.volume {
                let start = row.controls.left_center();
                icon(
                    ui,
                    Rect::from_center_size(start + vec2(15., 0.), Vec2::splat(30.)),
                    "Volume",
                    fg,
                );
                let a = start + vec2(42., 0.);
                let b = a + vec2(SLIDER - 12., 0.);
                ui.painter()
                    .line_segment([a, b], Stroke::new(5_f32, ui.visuals().faint_bg_color));
                ui.painter()
                    .circle_filled(a.lerp(b, self.library.volume), 7., accent);
            }
            return;
        }
        let expand = row.cover.map_or(row.info, |r| row.info.union(r));
        if ui
            .interact(expand, ui.id().with("expand"), Sense::click())
            .on_hover_text("Now playing")
            .clicked()
        {
            self.switch_mini(ui.ctx());
            self.open_page(Page::NowPlaying);
            return;
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(row.transport)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| self.transport(ui),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(row.controls)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                if tool(ui, "Restore", false, accent) {
                    self.switch_mini(ui.ctx());
                } else if opts.volume {
                    self.volume_controls(ui, accent);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_libraries_keep_the_standard_player_and_preferences_round_trip() {
        let mut library: Library = serde_json::from_str("{}").unwrap();
        assert_eq!(library.mini_player, Options::default());
        assert_eq!(
            library.mini_player.dimensions(),
            (vec2(490., 82.), vec2(580., 90.))
        );
        library.mini_player = Options {
            size: Size::Compact,
            cover: false,
            artist: false,
            volume: true,
            always_on_top: true,
            tinted: true,
        };
        let saved: Library =
            serde_json::from_slice(&serde_json::to_vec(&library).unwrap()).unwrap();
        assert_eq!(saved.mini_player, library.mini_player);
    }

    #[test]
    fn all_presets_at_minimum_size_leave_room_for_track_and_controls() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(
            Library {
                offline: true,
                discord: false,
                ..Default::default()
            },
            false,
            String::new(),
        );
        app.mini = true;
        app.theme(&ctx);
        for size in [Size::Compact, Size::Standard, Size::Wide] {
            for cover in [false, true] {
                for volume in [false, true] {
                    let opts = Options {
                        size,
                        cover,
                        volume,
                        artist: cover,
                        ..Default::default()
                    };
                    app.library.mini_player = opts;
                    app.volume_slider = None;
                    let area = Rect::from_min_size(egui::Pos2::ZERO, opts.dimensions().0);
                    let row = opts.row(area);
                    assert_eq!(row.cover.is_some(), cover);
                    assert!(row.info.width() > 100.);
                    assert!(row.info.right() < row.transport.left());
                    assert!(row.transport.right() < row.controls.left());
                    assert!(area.contains_rect(row.controls));
                    let frame = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(area),
                            ..Default::default()
                        },
                        |ctx| app.interface(ctx),
                    );
                    let subtitle = frame.shapes.iter().any(|s| {
                        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Choose a song")
                    });
                    assert_eq!(subtitle, opts.artist);
                    assert_eq!(app.volume_slider.is_some(), volume);
                    if let Some(id) = app.volume_slider {
                        let rect = ctx.read_response(id).unwrap().rect;
                        assert!(
                            row.controls.expand(1.).contains_rect(rect),
                            "{rect:?} outside {:?}",
                            row.controls
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn window_level_and_size_restore_without_affecting_island() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.mini_player.always_on_top = true;
        let size = vec2(1110., 720.);
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        let origin = pos2(129., 76.);
        viewport.inner_rect = Some(Rect::from_min_size(origin + vec2(0., 28.), size));
        viewport.outer_rect = Some(Rect::from_min_size(origin, size + vec2(0., 28.)));
        let opened = ctx.run(input, |ctx| app.switch_mini(ctx));
        let commands = &opened.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop)));
        assert!(commands.contains(&ViewportCommand::Decorations(true)));
        assert!(commands.contains(&ViewportCommand::InnerSize(vec2(580., 90.))));
        let restored = ctx.run(egui::RawInput::default(), |ctx| app.switch_mini(ctx));
        let commands = &restored.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&ViewportCommand::WindowLevel(WindowLevel::Normal)));
        assert!(commands.contains(&ViewportCommand::Decorations(false)));
        assert!(commands.contains(&ViewportCommand::InnerSize(size)));
        assert!(commands.contains(&ViewportCommand::OuterPosition(origin)));
        app.enter_island(&ctx);
        app.switch_mini(&ctx);
        assert!(app.island.is_some() && !app.mini);
    }
}
