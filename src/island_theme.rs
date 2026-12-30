//! Dynamic Island colours are independent of the main window's theme.
use super::*;
use egui::{pos2, vec2, Rect, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Preset {
    #[default]
    Ocean,
    Berry,
    Linen,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Theme {
    enabled: bool,
    preset: Preset,
    // Keep the user's colour pair when trying a preset.
    background: [u8; 3],
    accent: [u8; 3],
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: Preset::Ocean,
            background: [10, 11, 14],
            accent: [155, 169, 255],
        }
    }
}

pub(super) struct Palette {
    pub(super) background: Color32,
    pub(super) accent: Color32,
    pub(super) foreground: Color32,
    pub(super) muted: Color32,
}

impl Theme {
    pub(super) fn palette(&self, cover: Color32) -> Palette {
        let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
        if !self.enabled {
            return Palette {
                background: rgb([10, 11, 14]),
                accent: cover,
                foreground: Color32::WHITE,
                muted: Color32::from_white_alpha(130),
            };
        }
        let (background, accent) = match self.preset {
            Preset::Ocean => (rgb([10, 35, 49]), rgb([106, 231, 218])),
            Preset::Berry => (rgb([49, 23, 53]), rgb([255, 165, 207])),
            Preset::Linen => (rgb([250, 240, 220]), rgb([166, 65, 27])),
            Preset::Custom => (rgb(self.background), rgb(self.accent)),
        };
        // Pick whichever of black and white has the greater contrast ratio.
        let linear = egui::Rgba::from(background);
        let luma = 0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b();
        let foreground = if luma > 0.179 {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        Palette {
            background,
            accent,
            foreground,
            muted: background.lerp_to_gamma(foreground, 0.7),
        }
    }
}

// A colour picker reports changes throughout a drag. Commit on release, even
// if the pointer does not move on that last frame.
fn commit(ctx: &egui::Context, changed: bool) -> bool {
    let id = egui::Id::new("island-theme-pending");
    if ctx.input(|i| i.pointer.any_down()) {
        if changed {
            ctx.data_mut(|d| d.insert_temp(id, true));
        }
        return false;
    }
    ctx.data_mut(|d| d.remove_temp::<bool>(id)).unwrap_or(false) || changed
}

impl App {
    pub(super) fn island_theme_settings(&mut self, ui: &mut Ui, controls_changed: bool) -> bool {
        let theme = &mut self.library.island_theme;
        let before = *theme;
        ui.checkbox(&mut theme.enabled, "Gunakan tema khusus");
        if !theme.enabled {
            ui.weak("Otomatis mengikuti warna sampul lagu.");
            return commit(ui.ctx(), controls_changed || before != *theme);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Tema");
            for (preset, label) in [
                (Preset::Ocean, "Laut"),
                (Preset::Berry, "Beri"),
                (Preset::Linen, "Krem"),
                (Preset::Custom, "Kustom"),
            ] {
                ui.selectable_value(&mut theme.preset, preset, label);
            }
            if ui.small_button("Pulihkan bawaan").clicked() {
                *theme = Theme::default();
            }
        });
        if theme.enabled && theme.preset == Preset::Custom {
            ui.horizontal_wrapped(|ui| {
                for (label, rgb) in [
                    ("Latar", &mut theme.background),
                    ("Aksen", &mut theme.accent),
                ] {
                    ui.label(label);
                    ui.color_edit_button_srgb(rgb);
                    let [r, g, b] = *rgb;
                    ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
                }
            });
        }
        let changed = before != *theme;
        self.island_theme_preview(ui);
        commit(ui.ctx(), changed || controls_changed)
    }

    fn island_theme_preview(&self, ui: &mut Ui) {
        let width = ui.available_width().min(520.);
        let (pill, _) = ui.allocate_exact_size(vec2(width, 60.), Sense::hover());
        if !ui.is_rect_visible(pill) || width < 160. {
            return;
        }
        // Only read an existing palette. Scrolling through Settings must not
        // start an artwork download or animate a second set of controls.
        let song = self.current.and_then(|id| self.library.tracks.get(id));
        let cover = song
            .and_then(|s| self.art.colors(&stream::cover(&s.path)))
            .map_or_else(|| self.accent(), |c| c[1]);
        let colors = self.library.island_theme.palette(cover);
        let opacity = self.library.island_opacity.clamp(0.3, 1.);
        let p = ui.painter();
        p.rect_filled(pill, 30., colors.background.gamma_multiply(opacity));
        let y = pill.center().y;
        let play = pos2(pill.right() - 32., y);
        lyric_view::glow(
            p,
            play - vec2(48., 0.),
            vec2(74., 27.),
            colors.accent,
            (70. * opacity) as u8,
        );
        let disc = pos2(pill.left() + 32., y);
        p.circle_filled(disc, 19., colors.accent);
        p.circle_stroke(
            disc,
            12.,
            Stroke::new(1_f32, colors.background.gamma_multiply(0.35)),
        );
        p.circle_filled(disc, 5., colors.background);
        p.circle_filled(play, 18., colors.foreground);
        for dx in [-4., 4.] {
            p.rect_filled(
                Rect::from_center_size(play + vec2(dx, 0.), vec2(4., 14.)),
                1.,
                colors.background,
            );
        }
        let mut right = play.x - 30.;
        if width >= 240. {
            for h in [8., 18., 12., 6.] {
                p.rect_filled(
                    Rect::from_center_size(pos2(right, y), vec2(3., h)),
                    2.,
                    colors.accent,
                );
                right -= 6.;
            }
            right -= 6.;
        }
        let (title, artist) = song.map_or(("Judul lagu", "Nama artis"), |s| {
            (s.title.as_str(), s.artist.as_str())
        });
        let row = Rect::from_min_max(pos2(disc.x + 31., y - 19.), pos2(right, y));
        interface::line(ui, row, title, 15., colors.foreground);
        interface::line(ui, row.translate(vec2(0., 22.)), artist, 12., colors.muted);
        p.rect_filled(
            Rect::from_min_size(pos2(disc.x, pill.bottom() - 4.), vec2(width * 0.36, 2.)),
            1.,
            colors.accent,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_libraries_follow_the_cover_and_presets_keep_custom_colours() {
        let mut library: Library = serde_json::from_str("{}").unwrap();
        let theme = &mut library.island_theme;
        assert_eq!(*theme, Theme::default());
        let original = theme.palette(Color32::RED);
        assert_eq!(original.background, Color32::from_rgb(10, 11, 14));
        assert_eq!(original.accent, Color32::RED);
        assert_eq!(original.foreground, Color32::WHITE);
        theme.enabled = true;
        theme.background = [245, 246, 247];
        theme.accent = [36, 40, 115];
        for preset in [Preset::Ocean, Preset::Berry, Preset::Linen, Preset::Custom] {
            theme.preset = preset;
            let p = theme.palette(Color32::RED);
            assert_eq!(p.accent, theme.palette(Color32::BLUE).accent);
            assert_ne!(p.muted, p.foreground);
            assert_eq!(
                p.foreground == Color32::BLACK,
                matches!(preset, Preset::Linen | Preset::Custom)
            );
        }
        let saved: Library =
            serde_json::from_slice(&serde_json::to_vec(&library).unwrap()).unwrap();
        assert_eq!(saved.island_theme, library.island_theme);
        let p = saved.island_theme.palette(Color32::RED);
        assert_eq!(p.background, Color32::from_rgb(245, 246, 247));
        assert_eq!(p.accent, Color32::from_rgb(36, 40, 115));
        library.island_theme.enabled = false;
        assert_eq!(
            library.island_theme.palette(Color32::GREEN).accent,
            Color32::GREEN
        );
        library.island_theme.enabled = true;
        assert_eq!(
            library.island_theme.palette(Color32::GREEN).accent,
            p.accent
        );
    }

    #[test]
    fn settings_toggle_preset_preview_and_reset() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        let draw = |app: &mut App, events| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(850., 400.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.island_theme_settings(ui, false);
                    });
                },
            );
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_string(),
                        t.visual_bounding_rect().center(),
                    )),
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>()
        };
        let click = |app: &mut App, label: &str| {
            let pos = draw(app, vec![])[label];
            let event = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            draw(app, vec![egui::Event::PointerMoved(pos), event(true)]);
            draw(app, vec![event(false)]);
            draw(app, vec![])
        };
        assert!(!draw(&mut app, vec![]).contains_key("Kustom"));
        let labels = click(&mut app, "Gunakan tema khusus");
        assert!(labels.contains_key("Judul lagu"));
        click(&mut app, "Krem");
        assert_eq!(app.library.island_theme.preset, Preset::Linen);
        let labels = click(&mut app, "Kustom");
        assert!(labels.contains_key("Aksen") && labels.contains_key("Latar"));
        click(&mut app, "Gunakan tema khusus");
        assert!(!app.library.island_theme.enabled);
        click(&mut app, "Gunakan tema khusus");
        assert_eq!(app.library.island_theme.preset, Preset::Custom);
        click(&mut app, "Pulihkan bawaan");
        assert_eq!(app.library.island_theme, Theme::default());
    }

    #[test]
    fn dragging_commits_once_on_release() {
        let ctx = egui::Context::default();
        let frame = |pressed, changed| {
            let mut input = egui::RawInput::default();
            if let Some(pressed) = pressed {
                input.events.push(egui::Event::PointerButton {
                    pos: pos2(10., 10.),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                });
            }
            let mut save = false;
            let _ = ctx.run(input, |ctx| save |= commit(ctx, changed));
            save
        };
        assert!(!frame(Some(true), true));
        assert!(!frame(None, true));
        assert!(frame(Some(false), false));
        assert!(!frame(None, false));
        assert!(frame(None, true));
    }
}
