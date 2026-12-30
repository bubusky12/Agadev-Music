//! Animate only the new content. No captured frames, duplicated widgets,
//! delayed clicks or changes to the coordinates of native video and lyrics.
use super::*;
use egui::{Rect, Ui};

const SECONDS: f64 = 0.18;

struct Motion<T> {
    last: Option<T>,
    started: Option<f64>,
}

impl<T> Default for Motion<T> {
    fn default() -> Self {
        Self {
            last: None,
            started: None,
        }
    }
}

impl<T: PartialEq> Motion<T> {
    // Remaining displacement. First draw (also after losing focus) is stable.
    fn remaining(&mut self, key: T, now: f64) -> f32 {
        if self.last.as_ref() != Some(&key) {
            self.started = self.last.replace(key).map(|_| now);
        }
        let Some(start) = self.started else { return 0. };
        let t = (now - start) / SECONDS;
        if !(0.0..1.0).contains(&t) {
            self.started = None;
            return 0.;
        }
        (1. - t as f32).powi(3)
    }

    fn step(&mut self, ctx: &egui::Context, key: T, now: f64) -> f32 {
        let remaining = self.remaining(key, now);
        if remaining > 0. {
            rendering::visual_after(ctx, rendering::ANIMATION);
        }
        remaining
    }
}

#[derive(Default)]
pub(super) struct State {
    time: Option<f64>,
    route: u64,
    page: Motion<(Page, usize, u64)>,
    nav: Motion<Page>,
    queue: Motion<Option<QueueTab>>,
}

impl App {
    pub(super) fn begin_transitions(&mut self, ctx: &egui::Context) {
        if self.liquid_v2()
            && self.library.animated_transitions
            && !self.performance.gaming
            && self.cinema.is_none()
            && ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
        {
            self.transitions.time = Some(ctx.input(|i| i.time));
        } else {
            self.transitions = State::default();
        }
    }
}

impl State {
    pub(super) fn route_changed(&mut self) {
        self.route = self.route.wrapping_add(1);
    }

    pub(super) fn page(&mut self, ui: &mut Ui, page: Page, tab: usize) {
        if let Some(now) = self.time {
            let revision = if matches!(page, Page::Home | Page::Explore | Page::Catalog) {
                self.route
            } else {
                0
            };
            let left = self.page.step(ui.ctx(), (page, tab, revision), now);
            if left > 0. {
                ui.multiply_opacity(1. - 0.46 * left);
            }
        }
    }

    pub(super) fn highlight(&mut self, ctx: &egui::Context, page: Page, rect: Rect) -> Rect {
        let Some(now) = self.time else { return rect };
        let left = self.nav.step(ctx, page, now);
        let mut highlight = rect;
        highlight.max.x -= rect.width().min(160.) * 0.13 * left;
        highlight
    }

    pub(super) fn hide_queue(&mut self) {
        if self.time.is_some() {
            self.queue.last = Some(None);
            self.queue.started = None;
        }
    }

    pub(super) fn queue(&mut self, ui: &mut Ui, tab: QueueTab) {
        if let Some(now) = self.time {
            let left = self.queue.step(ui.ctx(), Some(tab), now);
            if left > 0. {
                ui.multiply_opacity(1. - 0.46 * left);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::liquid::GlassVersion;

    #[test]
    fn motion_stops_and_rapid_switches_always_show_the_latest_page() {
        let mut m = Motion::default();
        assert_eq!(m.remaining(Page::Home, 0.), 0.);
        assert_eq!(m.remaining(Page::Library, 1.), 1.);
        assert!((m.remaining(Page::Library, 1.09) - 0.125).abs() < 0.001);
        assert_eq!(m.remaining(Page::Favorites, 1.1), 1.);
        assert_eq!(m.remaining(Page::Favorites, 1.3), 0.);
        assert!(m.started.is_none());
        assert_eq!(m.remaining(Page::Favorites, 5.), 0.);
    }

    #[test]
    fn v2_only_respects_saved_preference_focus_minimize_and_gaming() {
        let ctx = egui::Context::default();
        let mut lib: Library = serde_json::from_str("{}").unwrap();
        assert!(lib.animated_transitions);
        lib.offline = true;
        let mut a = App::from_library(lib, false, String::new());
        let draw = |a: &mut App, focused: bool, minimized: bool| {
            let mut input = egui::RawInput {
                focused,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .minimized = Some(minimized);
            let _ = ctx.run(input, |ctx| a.begin_transitions(ctx));
            a.transitions.time.is_some()
        };
        assert!(!draw(&mut a, true, false));
        a.library.liquid_glass = true;
        a.library.glass_version = GlassVersion::V1;
        assert!(!draw(&mut a, true, false));
        a.library.glass_version = GlassVersion::V2;
        assert!(draw(&mut a, true, false));
        assert!(!draw(&mut a, false, false));
        assert!(!draw(&mut a, true, true));
        a.performance.gaming = true;
        assert!(!draw(&mut a, true, false));
        a.performance.gaming = false;
        a.mini = true;
        assert!(!draw(&mut a, true, false));
        a.mini = false;
        a.library.animated_transitions = false;
        assert!(!draw(&mut a, true, false));
        let saved: Library =
            serde_json::from_slice(&serde_json::to_vec(&a.library).unwrap()).unwrap();
        assert!(!saved.animated_transitions);
    }

    #[test]
    fn content_and_queue_fade_independently_without_moving_hit_targets() {
        let mut state = State::default();
        let ctx = egui::Context::default();
        let mut frame = |now, tab, queue| {
            state.time = Some(now);
            let mut opacity = (0., 0.);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.scope(|ui| {
                        let rect = ui.max_rect();
                        state.page(ui, Page::Library, tab);
                        opacity.0 = ui.opacity();
                        assert_eq!(rect, ui.max_rect());
                    });
                    if let Some(q) = queue {
                        state.queue(ui, q);
                        opacity.1 = ui.opacity();
                    } else {
                        state.hide_queue();
                    }
                });
            });
            opacity
        };
        assert_eq!(frame(0., 0, None).0, 1.);
        let opened = frame(0.1, 0, Some(QueueTab::Current));
        assert_eq!(opened.0, 1.);
        assert!(opened.1 < 1.);
        let changed = frame(0.4, 6, Some(QueueTab::Current));
        assert!(changed.0 < 1. && changed.1 == 1.);
        let history = frame(0.7, 6, Some(QueueTab::History));
        assert!(history.0 == 1. && history.1 < 1.);
        assert_eq!(frame(1., 6, Some(QueueTab::History)), (1., 1.));
    }
}
