// Both views light the entire line at its timestamp. Only the position is animated.
use super::*;
use egui::{pos2, vec2, FontFamily, Mesh, Painter, Pos2, Rect, Ui};
use std::cell::OnceCell;
use std::sync::{Arc, Weak};

const GAP: f32 = 24.0;

/// The raw lines are immutable between replacements. Check text only when
/// new lyrics arrive, never on a playback tick. A timing-only correction
/// keeps the display cache, while the next lookup uses the new timestamps.
#[derive(Default)]
pub(super) struct Lines {
    raw: Vec<Lyric>,
    revision: u64,
    timed: bool,
    cleaned: OnceCell<Vec<OnceCell<Box<str>>>>,
}

impl std::ops::Deref for Lines {
    type Target = [Lyric];

    fn deref(&self) -> &[Lyric] {
        &self.raw
    }
}

impl Lines {
    pub(super) fn replace(&mut self, lines: Vec<Lyric>) {
        if self.raw.len() != lines.len()
            || self.raw.iter().zip(&lines).any(|(a, b)| a.text != b.text)
        {
            self.revision = self.revision.wrapping_add(1);
            self.cleaned.take();
        }
        self.timed = lines.iter().any(|line| line.seconds.is_some());
        self.raw = lines;
    }

    pub(super) fn timed(&self) -> bool {
        self.timed
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn text(&self, index: usize) -> &str {
        let raw = &self.raw[index].text;
        if !raw.contains('<') {
            return if raw.trim().is_empty() { "♪" } else { raw };
        }
        // Plain lyrics borrow their original strings. With Enhanced LRC,
        // the island only strips markers for lines it actually displays.
        let cache = self
            .cleaned
            .get_or_init(|| vec![OnceCell::new(); self.len()]);
        cache[index].get_or_init(|| {
            let text: String = model::words(raw, 0.).iter().map(|p| p.1).collect();
            if text.trim().is_empty() {
                "♪".into()
            } else {
                text.into_boxed_str()
            }
        })
    }
}

// Keep layout only for the visible rows. A weak atlas reference lets the
// renderer rebuild fonts or change DPI without retaining the old texture.
type LayoutRow = (Arc<egui::Galley>, Option<Arc<egui::Galley>>);

#[derive(Default)]
struct Measurements {
    revision: u64,
    options: romanized::Options,
    width: f32,
    atlas: Weak<egui::epaint::mutex::Mutex<egui::epaint::TextureAtlas>>,
    rows: Vec<(f32, f32)>,
    first: usize,
    visible: Vec<LayoutRow>,
}

#[derive(Default)]
pub struct Scroll {
    measurements: Measurements,
    key: Option<usize>,
    from: f32,
    target: f32,
    started: f64,
    duration: f64,
    manual: f32,
    touched: f64,
}

/// Zero velocity at each end. The wall clock keeps the motion independent of FPS.
pub(super) fn ease(elapsed: f64, duration: f64) -> f32 {
    if duration <= 0. {
        return 1.;
    }
    let t = (elapsed / duration).clamp(0., 1.) as f32;
    t * t * (3. - 2. * t)
}

impl Scroll {
    pub(super) fn release_layout(&mut self) {
        self.measurements.visible.clear();
    }

    fn position(&self, now: f64) -> f32 {
        egui::lerp(
            self.from..=self.target,
            ease(now - self.started, self.duration),
        )
    }

    fn follow(&mut self, id: usize, now: f64, target: f32, height: f32, remaining: f32) -> f32 {
        let y = self.position(now);
        if self.key != Some(id) || (target - y).abs() > height * 0.7 {
            // A seek or track change should not scroll through unrelated lines.
            *self = Self {
                key: Some(id),
                from: target,
                target,
                ..Default::default()
            };
        } else if (target - self.target).abs() > 0.1 {
            self.from = y;
            self.target = target;
            self.started = now;
            self.duration = (f64::from(remaining) * 0.65).clamp(0.06, 0.36);
        }
        self.position(now)
    }
}

/// A soft round light that fades to nothing at its edge.
pub fn glow(painter: &Painter, center: Pos2, radius: egui::Vec2, color: Color32, alpha: u8) {
    const N: u32 = 48;
    let tint = |a: u8| Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, tint(alpha));
    for (size, a) in [(0.5, alpha / 2), (1.0, 0)] {
        for i in 0..N {
            let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            mesh.colored_vertex(center + vec2(c * radius.x, s * radius.y) * size, tint(a));
        }
    }
    for i in 0..N {
        let j = (i + 1) % N;
        mesh.add_triangle(0, 1 + i, 1 + j);
        mesh.add_triangle(1 + i, 1 + N + i, 1 + N + j);
        mesh.add_triangle(1 + i, 1 + N + j, 1 + j);
    }
    painter.add(mesh);
}

impl App {
    pub(super) fn active_lyric(&self, pos: f32) -> Option<usize> {
        self.lyrics
            .partition_point(|line| line.seconds.is_some_and(|t| t <= pos))
            .checked_sub(1)
    }

    pub(super) fn karaoke(&mut self, ui: &mut Ui, id: usize, pos: f32) -> Option<f32> {
        let (view, hover) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let painter = ui.painter().with_clip_rect(view);
        let size = (view.width() / 18.0).clamp(24.0, 36.0);
        let font = FontId::new(size, FontFamily::Name(fonts::LYRIC.into()));
        let light = ui.visuals().strong_text_color();
        let light = if ui.visuals().dark_mode {
            Color32::WHITE
        } else {
            light
        };
        let width = (view.width() - 28.).max(1.);
        let mut scroll = std::mem::take(&mut self.lyric_scroll);
        let mut metrics = std::mem::take(&mut scroll.measurements);
        let layout = |i| {
            let (original, latin) = self.lyric_text(i, false);
            let main = painter.layout(original.to_owned(), font.clone(), light, width);
            let reading = latin.map(|text| {
                painter.layout(
                    text.to_owned(),
                    FontId::proportional(size * 0.65),
                    light,
                    width,
                )
            });
            (main, reading)
        };
        let atlas = ui.fonts(|f| Arc::downgrade(&f.texture_atlas()));
        if metrics.width != width
            || metrics.revision != self.lyrics.revision()
            || metrics.options != self.library.romanized
            || metrics.rows.len() != self.lyrics.len()
            || !metrics.atlas.ptr_eq(&atlas)
        {
            metrics.atlas = atlas;
            metrics.width = width;
            metrics.revision = self.lyrics.revision();
            metrics.options = self.library.romanized;
            metrics.visible.clear();
            metrics.rows.clear();
            let mut y = 0.;
            for i in 0..self.lyrics.len() {
                let (main, reading) = layout(i);
                let height = main.size().y + reading.as_ref().map_or(0., |r| r.size().y + 4.);
                metrics.rows.push((y, height));
                y += height + GAP;
            }
        }
        let active = self.active_lyric(pos);
        let focus = active.unwrap_or(0);
        let target = metrics.rows[focus].0 + metrics.rows[focus].1 / 2. - view.height() * 0.36;
        let remaining = self
            .lyrics
            .get(focus + 1)
            .and_then(|l| l.seconds)
            .map_or(1., |t| t - pos);
        let (now, dt, wheel) =
            ui.input(|i| (i.time, i.stable_dt.min(0.1), i.smooth_scroll_delta.y));
        let y = scroll.follow(id, now, target, view.height(), remaining);
        if hover.hovered() && wheel != 0.0 {
            scroll.manual -= wheel;
            scroll.touched = now;
        }
        let browsing = now - scroll.touched < 3.0 && scroll.manual != 0.0;
        if !browsing {
            scroll.manual *= (-dt * 9.).exp();
            if scroll.manual.abs() < 0.5 {
                scroll.manual = 0.;
            }
        }
        let offset = y + scroll.manual;
        if now < scroll.started + scroll.duration || (!browsing && scroll.manual != 0.) {
            rendering::visual_after(ui.ctx(), rendering::ANIMATION);
        } else if browsing {
            // A paused page need only wake when the manual scroll hold ends.
            rendering::after(
                ui.ctx(),
                Duration::from_secs_f64((scroll.touched + 3.0 - now).max(0.)),
            );
        }

        let mut clicked = None;
        let first = metrics
            .rows
            .partition_point(|(top, height)| top + height < offset);
        if metrics.first != first {
            metrics.first = first;
            metrics.visible.clear();
        }
        let mut shown = 0;
        for (i, &(top, height)) in metrics.rows.iter().enumerate().skip(first) {
            if top > offset + view.height() {
                break;
            }
            let at = pos2(view.left() + 6.0, view.top() + top - offset);
            let area = Rect::from_min_size(at, vec2(view.width() - 12.0, height));
            if shown == metrics.visible.len() {
                metrics.visible.push(layout(i));
            }
            let (galley, reading) = metrics.visible[shown].clone();
            shown += 1;
            // Fade out towards the top and bottom edges.
            let edge = ((area.center().y - view.top()).min(view.bottom() - area.center().y) / 80.0)
                .clamp(0.0, 1.0);
            let response = ui.interact(
                area.intersect(view),
                ui.id().with(("line", i)),
                Sense::click(),
            );
            if response.clicked() {
                clicked = self.lyrics[i].seconds;
            }
            let color = if active == Some(i) {
                light
            } else if response.hovered() {
                light.gamma_multiply(0.75)
            } else {
                let distance = i.abs_diff(focus) as f32;
                let alpha = if browsing {
                    0.58
                } else {
                    (0.49 - 0.06 * distance).max(0.2)
                };
                light.gamma_multiply(alpha * edge)
            };
            let second_y = galley.size().y + 4.;
            painter.galley_with_override_text_color(at, galley, color);
            if let Some(latin) = reading {
                painter.galley_with_override_text_color(at + vec2(0., second_y), latin, color);
            }
        }
        metrics.visible.truncate(shown);
        // Count-in dots for a long introduction.
        if let (None, Some(first)) = (active, self.lyrics.first().and_then(|l| l.seconds)) {
            if first > 3.0 {
                for n in 0..3 {
                    let lit = (pos / first * 3.0 - n as f32).clamp(0.0, 1.0);
                    let c = pos2(
                        view.left() + 16.0 + n as f32 * 26.0,
                        view.top() - offset - 28.0,
                    );
                    painter.circle_filled(
                        c,
                        6.0 + lit * 2.0,
                        light.gamma_multiply(0.2 + 0.8 * lit),
                    );
                }
            }
        }
        scroll.measurements = metrics;
        self.lyric_scroll = scroll;
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_line_is_selected_at_start_even_with_word_markers() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.lyrics.replace(model::parse_lyrics(
            "[00:02.00]<00:02.00>satu <00:03.50>dua<00:04.00>\n[00:04.00]next",
        ));
        assert_eq!(app.active_lyric(1.99), None);
        assert_eq!(app.active_lyric(2.), Some(0));
        assert_eq!(app.lyrics.text(0), "satu dua");
        assert_eq!(app.active_lyric(3.99), Some(0));
        assert_eq!(app.active_lyric(4.), Some(1));
        assert_eq!(app.active_lyric(2.1), Some(0));
    }

    #[test]
    fn timing_updates_reuse_clean_text_and_refetch_discards_stale_lines() {
        let mut lines = Lines::default();
        lines.replace(model::parse_lyrics("plain line"));
        assert!(!lines.timed());
        assert!(std::ptr::eq(lines.text(0), lines[0].text.as_str()));
        assert!(lines.cleaned.get().is_none());
        lines.replace(model::parse_lyrics(
            "[00:01.00]<00:01.00>one <00:02.00>two\n[00:05.00]<00:05.00>",
        ));
        let rev = lines.revision();
        assert!(lines.timed());
        assert_eq!(lines.text(0), "one two");
        let stored = lines.text(0).as_ptr();
        assert!(lines.cleaned.get().unwrap()[1].get().is_none());
        let mut retimed = lines.to_vec();
        retimed[0].seconds = Some(1.2);
        lines.replace(retimed);
        assert_eq!(lines.revision(), rev);
        assert_eq!(lines.text(0).as_ptr(), stored);
        assert_eq!(lines[0].seconds, Some(1.2));
        assert_eq!(lines.text(1), "♪");
        lines.replace(model::parse_lyrics(
            "[00:01.00]<00:01.00>new\n[00:05.00]next",
        ));
        assert_ne!(lines.revision(), rev);
        assert!(lines.cleaned.get().is_none());
        assert_eq!(lines.text(0), "new");
        lines.replace(Vec::new());
        assert!(!lines.timed() && lines.cleaned.get().is_none());
    }

    #[test]
    fn scroll_eases_at_both_ends_and_retargets_without_a_jump() {
        let mut s = Scroll::default();
        assert_eq!(s.follow(1, 0., 100., 400., 1.), 100.);
        assert_eq!(s.follow(1, 1., 160., 400., 1.), 100.);
        let a = s.position(1.09);
        let b = s.position(1.18);
        let c = s.position(1.27);
        assert!(a - 100. < b - a && 160. - c < c - b);
        assert!((b - 130.).abs() < 0.001);
        assert_eq!(s.follow(1, 1.27, 230., 400., 0.2), c);
        assert_eq!(s.position(1.42), 230.);
        assert_eq!(s.follow(1, 2., 900., 400., 1.), 900.);
        assert_eq!(s.follow(2, 2.1, 940., 400., 1.), 940.);
    }

    #[test]
    fn measurements_follow_refetch_resize_and_seek_without_changing_timestamps() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        app.lyrics.replace(model::parse_lyrics(
            &(0..120)
                .map(|i| format!("[{:02}:{:02}.00]line {i}", i / 60, i % 60))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
        let draw = |app: &mut App, w, pos| {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 400.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.karaoke(ui, 0, pos);
                    });
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // Keep both views at 24 pt to isolate wrapping. On wider panels
        // the font also grows, so a line can actually become taller.
        assert!(draw(&mut app, 200., 0.).contains(&"line 0".to_string()));
        let top = |a: &App| a.lyric_scroll.measurements.rows[1].0;
        let short = top(&app);
        let cached = app.lyric_scroll.measurements.visible[0].0.clone();
        draw(&mut app, 200., 0.1);
        assert!(Arc::ptr_eq(
            &cached,
            &app.lyric_scroll.measurements.visible[0].0
        ));
        let mut fetched = app.lyrics.to_vec();
        fetched[0].text = "long sample ".repeat(14);
        app.lyrics.replace(fetched);
        draw(&mut app, 200., 0.);
        let tall = top(&app);
        assert!(tall > short);
        let narrow = app.lyric_scroll.measurements.width;
        let end = draw(&mut app, 420., 119.);
        assert!(app.lyric_scroll.measurements.width > narrow);
        assert!(top(&app) < tall, "narrow {tall}, wide {}", top(&app));
        assert!(end.contains(&"line 119".to_string()) && end.len() < 12);
        assert!(app.lyric_scroll.measurements.visible.len() < 12);
        app.lyric_scroll.release_layout();
        assert!(app.lyric_scroll.measurements.visible.is_empty());
        assert_eq!(app.lyrics[119].seconds, Some(119.));
    }

    #[test]
    fn active_line_is_painted_once_in_full_at_the_boundary() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        app.lyrics.replace(model::parse_lyrics(
            "[00:00.00]awal\n[00:01.00]<00:01.00>baris <00:02.00>baru",
        ));
        for pos in [0., 1., 1.12, 1.5] {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(pos as f64),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.karaoke(ui, 0, pos);
                    });
                },
            );
            let text: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.override_text_color)),
                    _ => None,
                })
                .collect();
            let active = if pos < 1. { "awal" } else { "baris baru" };
            assert_eq!(text.iter().filter(|t| t.0 == active).count(), 1);
            assert!(text.contains(&(active, Some(Color32::WHITE))));
        }
    }
}
