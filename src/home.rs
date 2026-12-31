//! One wallpaper texture for the whole window, including the Settings preview.
use super::*;
use egui::{pos2, vec2, ColorImage, Rect, TextureHandle, Ui};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[path = "wallpaper_pixels.rs"]
mod pixels;

// Resizing the window or dragging the queue divider should not decode a
// new PNG on every frame. Continue drawing the previous texture meanwhile.
const RESIZE_DELAY: f64 = 0.24;

pub(super) const SIDE: f32 = 0.80;
pub(super) const TOP: f32 = 0.75;
pub(super) const PLAYER: f32 = 0.90;

pub(super) fn panel(fill: Color32, immersive: bool, opacity: f32) -> Color32 {
    if immersive {
        fill.gamma_multiply(opacity)
    } else {
        fill
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Mode {
    #[default]
    Default,
    Color,
    Image,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Scope {
    Home,
    Pages,
    #[default]
    Immersive,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    mode: Mode,
    scope: Scope,
    color: [u8; 3],
    // For display only. Never use a saved file name as a path.
    name: Option<String>,
    shade: u8,
    animated: bool,
    speed: u8,
    intensity: u8,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            mode: Mode::Default,
            scope: Scope::default(),
            color: [37, 39, 59],
            name: None,
            shade: 58,
            animated: false,
            speed: 100,
            intensity: 60,
        }
    }
}

/// Separate persistent settings and disk cache, sharing the adaptive decoder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassTheme {
    dynamic_album: bool,
    backdrop: Theme,
    transparency: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    v2: Option<interface::liquid_v2::Finish>,
}

impl Default for GlassTheme {
    fn default() -> Self {
        Self {
            dynamic_album: false,
            backdrop: Theme::default(),
            transparency: 32,
            v2: None,
        }
    }
}

impl GlassTheme {
    pub(super) fn settings_tint(&self) -> Color32 {
        if self.backdrop.mode == Mode::Default && !self.backdrop.animated && !self.dynamic_album {
            return Color32::TRANSPARENT;
        }
        // Keep controls usable even over a white wallpaper at zero darkness.
        interface::liquid::BASE.gamma_multiply(1. - f32::from(self.transparency.min(48)) / 100.)
    }

    // Old profiles have a single slider. Keep its value until either
    // version is edited, then persist their settings independently.
    pub(crate) fn finish(&self) -> interface::liquid_v2::Finish {
        self.v2
            .unwrap_or_else(|| interface::liquid_v2::Finish::legacy(self.transparency))
    }

    pub(super) fn panel(&self, fill: Color32) -> Color32 {
        fill.gamma_multiply(1. - f32::from(self.transparency.min(90)) / 100.)
    }
}

// Only three colors from the existing player thumbnail are retained.
// A missing cover fades back to the stored theme, including custom images.
#[derive(Default)]
struct AlbumTint {
    from: [Color32; 3],
    target: [Color32; 3],
    current: [Color32; 3],
    started: f64,
}
impl AlbumTint {
    fn step(&mut self, colors: Option<[Color32; 3]>, now: f64, animate: bool) -> bool {
        let next = colors
            .map(|c| c.map(|v| v.gamma_multiply(0.58)))
            .unwrap_or([Color32::TRANSPARENT; 3]);
        if next != self.target {
            self.from = self.current;
            self.target = next;
            self.started = now;
        }
        if self.current == next {
            return false;
        }
        let t = if animate {
            ((now - self.started) / 0.65).clamp(0., 1.) as f32
        } else {
            1.
        };
        let t = t * t * (3. - 2. * t);
        self.current = std::array::from_fn(|i| {
            let a = self.from[i].to_array();
            let b = next[i].to_array();
            let channel = |k: usize| ((1. - t) * a[k] as f32 + t * b[k] as f32).round() as u8;
            Color32::from_rgba_premultiplied(channel(0), channel(1), channel(2), channel(3))
        });
        t < 1.
    }

    fn paint(&self, p: &egui::Painter, r: Rect) {
        let [a, b, c] = self.current;
        if a.a() == 0 {
            return;
        }
        let mut mesh = egui::Mesh::default();
        for (pos, tint) in [
            (r.left_top(), a),
            (r.right_top(), b),
            (r.right_bottom(), c),
            (r.left_bottom(), b),
        ] {
            mesh.colored_vertex(pos, tint);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
    }
}

struct Load {
    frosted: bool,
    name: Option<String>,
    result: mpsc::Receiver<Result<(ColorImage, [usize; 2]), String>>,
}

#[derive(Default)]
pub struct Background {
    album: AlbumTint,
    texture: Option<TextureHandle>,
    frosted: bool,
    master: Option<[usize; 2]>,
    viewport: [usize; 2],
    pending_size: Option<([usize; 2], f64)>,
    loading: Option<Load>,
    error: Option<String>,
    dirty: bool,
    phase: f32,
}

fn cache_path(glass: bool) -> Option<PathBuf> {
    let file = if glass {
        "liquid-background.png"
    } else {
        "home-background.png"
    };
    Library::location().map(|path| path.with_file_name(file))
}

// Scale to cover, not to fit. The short axis must have enough pixels after
// the centred crop. Never invent detail by upscaling a small original.
fn target_size(source: [usize; 2], viewport: [usize; 2]) -> [usize; 2] {
    let [w, h] = source;
    let [x, y] = viewport;
    if x == 0 || y == 0 || x >= w || y >= h {
        return source;
    }
    let target = if x * h >= y * w {
        [x, (x * h).div_ceil(w)]
    } else {
        [(y * w).div_ceil(h), y]
    };
    // Avoid a second filter for a near-native image, e.g. 810 -> 800.
    if target[0] * 100 >= w * 97 {
        source
    } else {
        target
    }
}

fn physical_size(points: Vec2, scale: f32) -> [usize; 2] {
    let pixels = |n: f32| (n * scale).ceil().max(1.) as usize;
    [pixels(points.x), pixels(points.y)]
}

// Decode away from the playback/UI thread. Store only the resized pixels, without
// the original path, EXIF location data or the original high-resolution file.
fn read_image(path: &Path, cache: Option<&Path>) -> Result<ColorImage, String> {
    let (mut img, orientation) = art::open_local_picture(path)?;
    use image::metadata::Orientation::*;
    let (w, h) = match orientation {
        Some(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (960, 1440),
        _ => (1440, 960),
    };
    if img.width() > w || img.height() > h {
        img = img.thumbnail(w, h);
    }
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    let rgba = img.into_rgba8();
    if let Some(to) = cache {
        let parent = to.parent().ok_or("Folder aplikasi tidak tersedia.")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temp = to.with_extension("png.tmp");
        rgba.save_with_format(&temp, image::ImageFormat::Png)
            .map_err(|e| format!("Gagal menyimpan gambar. {e}"))?;
        fs::rename(&temp, to).map_err(|e| format!("Gagal mengganti gambar. {e}"))?;
    }
    Ok(art::into_color_image(rgba))
}

impl App {
    // Called after the sidebar, player and resizable queue have been laid out.
    // The Settings preview shares the texture, even in Full immersive mode.
    pub(super) fn size_background(&mut self, ctx: &egui::Context, content: Vec2) {
        if self.island.is_some() || self.mini || ctx.input(|i| i.viewport().minimized == Some(true))
        {
            return;
        }
        let glass = self.liquid();
        let area = if glass {
            ctx.screen_rect().size()
        } else if self.themed_page() {
            match self.library.home.scope {
                Scope::Immersive => ctx.screen_rect().size(),
                _ => content,
            }
        } else if self.page == Page::Settings {
            // Home only: the preview is at most 268 points across.
            vec2(268., 148.)
        } else {
            return;
        };
        let frosted = self.liquid_v2() && self.saving;
        let (theme, bg) = if glass {
            (
                &self.library.glass_theme.backdrop,
                &mut self.glass_background,
            )
        } else {
            (&self.library.home, &mut self.background)
        };
        // A soft wallpaper only needs a fraction of the physical pixels.
        // The saved master stays sharp for V1 and for future resizes.
        bg.viewport = if frosted {
            physical_size(area, (420. / area.x.max(1.)).min(0.25))
        } else {
            physical_size(area, ctx.pixels_per_point())
        };
        if !self.saving || theme.mode != Mode::Image || bg.error.is_some() {
            bg.pending_size = None;
            return;
        }
        if bg.loading.is_some() {
            return;
        }
        if bg.texture.is_some() && bg.frosted != frosted {
            self.load_background(ctx, None);
            return;
        }
        if let (Some(texture), Some(master)) = (&bg.texture, bg.master) {
            let current = texture.size();
            let target = target_size(master, bg.viewport);
            if current == target
                || (current[0] >= target[0]
                    && current[1] >= target[1]
                    && current[0] * 100 <= target[0] * 104)
            {
                bg.pending_size = None;
                return;
            }
            // Upgrade a small Settings preview immediately on returning Home.
            if target[0] < current[0] * 2 {
                let now = ctx.input(|i| i.time);
                let (wanted, deadline) =
                    bg.pending_size.get_or_insert((target, now + RESIZE_DELAY));
                if *wanted != target {
                    *wanted = target;
                    *deadline = now + RESIZE_DELAY;
                }
                if now < *deadline {
                    rendering::after(ctx, Duration::from_secs_f64(*deadline - now));
                    return;
                }
            }
        } else if bg.texture.is_some() {
            return;
        }
        self.load_background(ctx, None);
    }

    fn load_background(&mut self, ctx: &egui::Context, source: Option<PathBuf>) {
        let glass = self.liquid();
        let frosted = self.liquid_v2() && self.saving;
        let bg = if glass {
            &mut self.glass_background
        } else {
            &mut self.background
        };
        let Some(cache) = cache_path(glass) else {
            bg.error = Some("Folder aplikasi tidak tersedia.".into());
            return;
        };
        let name = source
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned());
        let save = self.saving && source.is_some();
        // Read-only recovery mode cannot depend on a saved full-size copy.
        let viewport = if self.saving {
            bg.viewport
        } else {
            [usize::MAX; 2]
        };
        bg.pending_size = None;
        let (tx, result) = mpsc::channel();
        bg.loading = Some(Load {
            frosted,
            name,
            result,
        });
        bg.error = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut image = match source {
                Some(path) => read_image(&path, save.then_some(cache.as_path()))
                    .map(|image| pixels::fit(image, viewport)),
                None => pixels::read_cached(&cache, viewport),
            };
            if frosted {
                if let Ok((pixels, _)) = &mut image {
                    soften(pixels);
                }
            }
            let _ = tx.send(image);
            ctx.request_repaint();
        });
    }

    pub(super) fn update_background(&mut self, ctx: &egui::Context) {
        let desktop = self.island.is_none()
            && !self.mini
            && !ctx.input(|i| i.viewport().minimized == Some(true));
        let glass = self.library.liquid_glass;
        if desktop && glass && self.library.glass_theme.dynamic_album {
            let colors = self
                .current
                .and_then(|id| self.library.tracks.get(id))
                .and_then(|t| self.art.colors(&stream::cover(&t.path)));
            let (now, focused) = ctx.input(|i| (i.time, i.focused));
            if self.glass_background.album.step(colors, now, focused) {
                rendering::visual_after(ctx, rendering::MOTION);
            }
        } else if !self.library.glass_theme.dynamic_album {
            self.glass_background.album = Default::default();
        }
        let show_home = desktop && !glass && (self.page == Page::Settings || self.themed_page());
        let retain = self
            .island
            .as_ref()
            .is_some_and(|i| i.retaining_desktop(ctx));
        let mut save = false;
        // Drain imports for their original theme, even when switched in flight.
        // Only the visible theme needs a texture in normal (writable) mode.
        for (visible, theme, bg, key) in [
            (
                show_home,
                &mut self.library.home,
                &mut self.background,
                "home-background",
            ),
            (
                desktop && glass,
                &mut self.library.glass_theme.backdrop,
                &mut self.glass_background,
                "liquid-background",
            ),
        ] {
            if !visible {
                bg.pending_size = None;
            }
            if visible && theme.animated {
                // Integrate speed instead of multiplying the absolute time so
                // dragging the slider or restoring a hidden window never jumps.
                let elapsed = ctx.input(|i| {
                    if i.focused {
                        i.unstable_dt.clamp(0., 0.15)
                    } else {
                        0.
                    }
                });
                let turns = elapsed * f32::from(theme.speed.clamp(50, 150)) / 2400.;
                bg.phase = (bg.phase + turns * std::f32::consts::TAU) % std::f32::consts::TAU;
            }
            // A pending import may take several frames. Its previous wallpaper
            // can already be released if it can be restored from the file cache.
            if !visible
                && self.saving
                && (bg.loading.is_some() || !retain)
                && bg.texture.take().is_some()
            {
                bg.error = None;
            }
            if let Some(load) = &bg.loading {
                let result = match load.result.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Empty) => continue,
                    Err(mpsc::TryRecvError::Disconnected) => Err("Gagal membaca gambar.".into()),
                };
                match result {
                    Ok((image, source)) => {
                        if let Some(name) = &load.name {
                            theme.name = Some(name.clone());
                            theme.mode = Mode::Image;
                            bg.dirty = true;
                        }
                        // A resize can finish after the target changed. Keep the
                        // current texture until the new target has settled.
                        let stale = load.name.is_none()
                            && bg.texture.is_some()
                            && target_size(source, bg.viewport) != image.size;
                        if (visible || !self.saving) && !stale && theme.mode == Mode::Image {
                            bg.master = Some(source);
                            bg.frosted = load.frosted;
                            bg.texture =
                                Some(ctx.load_texture(key, image, egui::TextureOptions::LINEAR));
                        }
                    }
                    Err(e)
                        if load.name.is_some()
                            && self.saving
                            && bg.texture.is_none()
                            && theme.mode == Mode::Image =>
                    {
                        // The old image was released while the new import was in
                        // flight. The cached file is still valid on Restore.
                        self.status = e;
                        bg.error = None;
                    }
                    Err(e) => bg.error = Some(e),
                }
                bg.loading = None;
            }
            let image = theme.mode == Mode::Image;
            if !image && self.saving && bg.texture.take().is_some() {
                bg.error = None;
            }
            if bg.dirty && !ctx.input(|i| i.pointer.any_down()) {
                bg.dirty = false;
                save = true;
            }
        }
        if save {
            self.save();
        }
    }
}

// Two separable passes on the downsampled display image, once per load.
// Use premultiplied channels, including alpha, so transparent edges stay clean.
fn soften(image: &mut ColorImage) {
    let [width, height] = image.size;
    let mut scratch = image.pixels.clone();
    for (stride, len) in [(1, width), (width, height)] {
        for (i, out) in scratch.iter_mut().enumerate() {
            let at = (i / stride) % len;
            let base = i - at * stride;
            let mut sum = [0u16; 4];
            for (k, weight) in [1u16, 4, 6, 4, 1].into_iter().enumerate() {
                let j = (at + k).saturating_sub(2).min(len - 1);
                let px = image.pixels[base + j * stride];
                for (channel, v) in sum.iter_mut().zip(px.to_array()) {
                    *channel += weight * u16::from(v);
                }
            }
            let [r, g, b, a] = sum.map(|v| ((v + 8) / 16) as u8);
            *out = Color32::from_rgba_premultiplied(r, g, b, a);
        }
        std::mem::swap(&mut image.pixels, &mut scratch);
    }
}

pub(super) fn gradient(ui: &Ui, r: Rect) {
    paint_gradient(ui.painter(), r, ui.visuals());
}

fn paint_gradient(painter: &egui::Painter, r: Rect, visuals: &egui::Visuals) {
    let base = visuals.extreme_bg_color;
    let tint = if visuals.dark_mode {
        Color32::from_rgb(49, 53, 68)
    } else {
        Color32::from_rgb(228, 234, 247)
    };
    let mut mesh = egui::Mesh::default();
    for (p, c) in [
        (r.left_top(), tint),
        (r.right_top(), base),
        (r.right_bottom(), base),
        (r.left_bottom(), base),
    ] {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

fn crop(size: Vec2, area: Vec2) -> Rect {
    let ratio = (area.x / area.y.max(1.)) / (size.x / size.y);
    Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.), (1. / ratio).min(1.)))
}

fn bright(rgb: [u8; 3]) -> bool {
    let [r, g, b] = rgb.map(|v| egui::ecolor::linear_f32_from_gamma_u8(v));
    0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179
}

impl App {
    fn themed_page(&self) -> bool {
        self.page != Page::NowPlaying
            && (self.page == Page::Home || self.library.home.scope != Scope::Home)
    }

    pub(super) fn custom_page(&self) -> bool {
        !self.liquid()
            && self.themed_page()
            && !self.mini
            && self.island.is_none()
            && self.has_backdrop()
    }

    fn has_backdrop(&self) -> bool {
        self.library.home.animated || self.custom_base()
    }

    fn custom_base(&self) -> bool {
        match self.library.home.mode {
            Mode::Color => true,
            Mode::Image => self.background.texture.is_some(),
            Mode::Default => false,
        }
    }

    fn paint_backdrop(&self, painter: &egui::Painter, area: Rect, visuals: &egui::Visuals) {
        let glass = self.liquid();
        let (theme, background) = if glass {
            (&self.library.glass_theme.backdrop, &self.glass_background)
        } else {
            (&self.library.home, &self.background)
        };
        let base = if glass {
            // With the initial 58% darkness this matches the original glass base.
            Color32::from_rgb(31, 33, 40)
        } else {
            visuals.extreme_bg_color
        };
        match (theme.mode, background.texture.as_ref()) {
            (Mode::Color, _) => {
                let [r, g, b] = theme.color;
                painter.rect_filled(area, 0., Color32::from_rgb(r, g, b));
            }
            (Mode::Image, Some(texture)) => {
                painter.rect_filled(area, 0., base);
                painter.image(
                    texture.id(),
                    area,
                    crop(
                        background
                            .master
                            .map_or_else(|| texture.size_vec2(), |[w, h]| vec2(w as f32, h as f32)),
                        area.size(),
                    ),
                    Color32::WHITE,
                );
            }
            _ if self.liquid_v2() => {
                // Muted dusk colors underneath the panes even with no wallpaper.
                painter.rect_filled(area, 0., Color32::from_rgb(28, 42, 77));
                let p = painter.with_clip_rect(area);
                for (x, y, w, h, tint, strength) in [
                    (0.08, 0.16, 0.71, 0.9, [53, 114, 173], 226),
                    (0.86, 0.24, 0.66, 0.67, [245, 163, 91], 211),
                    (0.18, 0.76, 0.64, 0.57, [148, 91, 98], 167),
                    (0.58, 1.03, 0.64, 0.55, [66, 114, 174], 155),
                ] {
                    let [r, g, b] = tint;
                    lyric_view::glow(
                        &p,
                        area.min + area.size() * vec2(x, y),
                        area.size() * vec2(w, h),
                        Color32::from_rgb(r, g, b),
                        strength,
                    );
                }
            }
            _ if glass => {
                painter.rect_filled(area, 0., base);
            }
            _ => paint_gradient(painter, area, visuals),
        }
        if glass && self.library.glass_theme.dynamic_album {
            background.album.paint(painter, area);
        }
        if theme.animated && painter.is_visible() && painter.clip_rect().intersects(area) {
            self.paint_aurora(painter, area, visuals, theme, background.phase);
        }
        if self.liquid_v2()
            && theme.shade < 40
            && (theme.mode == Mode::Image || theme.mode == Mode::Color && bright(theme.color))
        {
            // Retain text contrast on bright, low-shade custom backgrounds.
            painter.rect_filled(
                area,
                0.,
                Color32::from_black_alpha(((40 - theme.shade) as f32 * 2.55) as u8),
            );
        }
        if glass && theme.shade > 0 {
            painter.rect_filled(
                area,
                0.,
                Color32::from_black_alpha((f32::from(theme.shade.min(90)) * 2.55).round() as u8),
            );
        }
    }

    // Three translucent meshes, clipped to the same canvas as the wallpaper.
    // The preview and window share one phase. No extra texture or timer.
    fn paint_aurora(
        &self,
        painter: &egui::Painter,
        area: Rect,
        visuals: &egui::Visuals,
        theme: &Theme,
        phase: f32,
    ) {
        let p = painter.with_clip_rect(area);
        let hue = egui::ecolor::Hsva::from(self.desktop_accent()).h;
        let light = if theme.mode == Mode::Color {
            bright(theme.color)
        } else {
            !self.liquid() && !visuals.dark_mode
        };
        let strength = f32::from(theme.intensity.clamp(10, 100)) / 100.;
        let opacity = if theme.mode == Mode::Image { 140. } else { 98. };
        let radius = vec2(area.width() * 0.66, area.height() * 0.84);
        for (n, shift) in [0., 0.12, -0.12].into_iter().enumerate() {
            let angle = phase + n as f32 * std::f32::consts::TAU / 3.;
            let (x, y) = angle.sin_cos();
            let at = area.center() + vec2(area.width() * 0.40 * x, area.height() * 0.42 * y);
            let tint = egui::ecolor::Hsva::new(
                (hue + shift).rem_euclid(1.),
                if light { 0.72 } else { 0.88 },
                if light { 0.94 } else { 0.74 },
                1.,
            );
            lyric_view::glow(&p, at, radius, tint.into(), (opacity * strength) as u8);
        }
        // An unfocused window keeps its last frame. Off-screen previews never
        // reach this function and thus cannot keep a Home-only theme awake.
        if p.ctx()
            .input(|i| i.focused && i.viewport().minimized != Some(true))
        {
            let hz = 5 + u64::from(theme.speed.clamp(50, 150)) / 10;
            let regular = Duration::from_nanos(1_000_000_000 / hz);
            rendering::after(p.ctx(), self.performance.desktop_interval(regular));
        }
    }

    // Draw once, before the egui panels. Sidebar resizing and opening the
    // queue should reveal the same pixels under each panel without re-cropping.
    pub(super) fn paint_window(&self, ctx: &egui::Context) -> bool {
        if !self.liquid() && (!self.custom_page() || self.library.home.scope != Scope::Immersive) {
            return false;
        }
        self.paint_backdrop(
            &ctx.layer_painter(egui::LayerId::background()),
            ctx.screen_rect(),
            &ctx.style().visuals,
        );
        true
    }

    pub(super) fn paint_content(&self, ui: &mut Ui, area: Rect, behind_panels: bool) {
        if !behind_panels {
            self.paint_backdrop(ui.painter(), area, ui.visuals());
        }
        if !self.custom_base() {
            return;
        }
        let theme = &self.library.home;
        let base = ui.visuals().extreme_bg_color;
        if theme.mode == Mode::Color {
            let light = bright(theme.color);
            if light == ui.visuals().dark_mode {
                *ui.visuals_mut() = if light {
                    egui::Visuals::light()
                } else {
                    egui::Visuals::dark()
                };
            }
        } else {
            ui.painter().rect_filled(
                area,
                0.,
                base.gamma_multiply(theme.shade.min(90) as f32 / 100.),
            );
        }
        let ink = if ui.visuals().dark_mode {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.noninteractive.fg_stroke.color = ink;
        widgets.active.fg_stroke.color = ink;
        // egui mixes weak labels with this color. Keep artists and durations legible.
        widgets.noninteractive.weak_bg_fill = Color32::from_gray(128);
    }

    pub(super) fn home_settings(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Tema & latar").strong().size(18.));
        let width = ui.available_width();
        let preview = |ui: &mut Ui, app: &App| {
            let w = (width * 0.34).clamp(184., 268.).min(width);
            let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.55), Sense::hover());
            let immersive = app.has_backdrop() && app.library.home.scope == Scope::Immersive;
            let bg = ui.ctx().style().visuals.clone();
            let mut sample = ui.new_child(egui::UiBuilder::new().max_rect(r));
            *sample.visuals_mut() = bg.clone();
            let inner = Rect::from_min_max(
                r.min + vec2(w * 0.17, w * 0.06),
                r.max - vec2(0., w * 0.065),
            );
            if immersive {
                app.paint_backdrop(sample.painter(), r, &bg);
            }
            app.paint_content(&mut sample, inner, immersive);
            let p = sample.painter();
            let player = if bg.dark_mode {
                Color32::from_rgb(12, 13, 17)
            } else {
                Color32::WHITE
            };
            p.rect_filled(
                Rect::from_min_max(r.min, inner.left_bottom()),
                0.,
                panel(bg.panel_fill, immersive, SIDE),
            );
            p.rect_filled(
                Rect::from_min_max(pos2(inner.left(), r.top()), inner.right_top()),
                0.,
                panel(bg.extreme_bg_color, immersive, TOP),
            );
            p.rect_filled(
                Rect::from_min_max(pos2(r.left(), inner.bottom()), r.max),
                0.,
                panel(player, immersive, PLAYER),
            );
            let hint = bg.text_color().gamma_multiply(0.32);
            for y in 0..4 {
                p.rect_filled(
                    Rect::from_min_size(
                        r.min + vec2(w * 0.03, w * (0.09 + 0.05 * y as f32)),
                        vec2(w * 0.11, 3.),
                    ),
                    2.,
                    hint,
                );
            }
            p.rect_filled(
                Rect::from_min_size(
                    pos2(inner.left() + 8., r.top() + w * 0.017),
                    vec2(w * 0.35, w * 0.026),
                ),
                4.,
                hint,
            );
            p.rect_filled(
                Rect::from_min_size(pos2(r.left(), inner.bottom()), vec2(w * 0.35, 2.)),
                1.,
                app.accent(),
            );
            p.rect_stroke(
                r,
                0.,
                Stroke::new(1_f32, ui.visuals().text_color().gamma_multiply(0.22)),
                egui::StrokeKind::Inside,
            );
            let ink = sample.visuals().strong_text_color();
            let start = inner.left_top() + vec2(9., 7.);
            p.text(
                start,
                Align2::LEFT_TOP,
                "Home",
                FontId::proportional(18.),
                ink,
            );
            for i in 0..3 {
                let at = start + vec2(i as f32 * 32., 30.);
                p.rect_filled(
                    Rect::from_min_size(at, vec2(26., 9.)),
                    4.,
                    ink.gamma_multiply(0.36),
                );
            }
        };
        if width >= 620. {
            ui.horizontal_top(|ui| {
                preview(ui, self);
                ui.add_space(8.);
                ui.vertical(|ui| self.home_controls(ui));
            });
        } else {
            preview(ui, self);
            self.home_controls(ui);
        }
        if let Some(error) = &self.background.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }

    pub(super) fn glass_settings(&mut self, ui: &mut Ui) {
        ui.push_id("liquid-background-settings", |ui| {
            if self.liquid_v2() {
                let mut finish = self.library.glass_theme.finish();
                if finish.editor(ui) {
                    self.library.glass_theme.v2 = Some(finish);
                    self.glass_background.dirty = true;
                    ui.ctx().request_repaint();
                }
                ui.separator();
                ui.spacing_mut().item_spacing.y = 5.;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Tema & latar Liquid Glass").strong().size(18.));
                ui.add_space(8.);
                let toggle = ui.checkbox(&mut self.library.glass_theme.dynamic_album, "Dynamic Album Theme");
                if toggle.on_hover_text("Padukan warna sampul lagu dengan latar Liquid Glass. Warna kembali ke latar pilihanmu jika sampul tidak tersedia.").changed() {
                    self.glass_background.dirty = true;
                    ui.ctx().request_repaint();
                }
            });
            self.home_controls(ui);
            if let Some(error) = &self.glass_background.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    }

    fn home_controls(&mut self, ui: &mut Ui) {
        let glass = self.liquid();
        let v2 = self.liquid_v2();
        let previous_finish = self.library.glass_theme.finish();
        let (theme, bg, transparency) = if glass {
            let settings = &mut self.library.glass_theme;
            (
                &mut settings.backdrop,
                &mut self.glass_background,
                (!v2).then_some(&mut settings.transparency),
            )
        } else {
            (&mut self.library.home, &mut self.background, None)
        };
        if bg.loading.as_ref().is_some_and(|load| load.name.is_some()) {
            ui.horizontal(|ui| {
                rendering::spinner(ui);
                ui.label("Menyiapkan gambar…");
            });
            return;
        }
        let previous = theme.clone();
        let mut pick = false;
        let shade = |ui: &mut Ui, value: &mut u8| {
            ui.add(
                egui::Slider::new(value, 0..=90)
                    .suffix("%")
                    .text("Kegelapan latar"),
            );
        };
        if v2 {
            shade(ui, &mut theme.shade);
        }
        if !glass {
            ui.horizontal_wrapped(|ui| {
                for (scope, label, hint) in [
                    (Scope::Home, "Home only", "Hanya area konten Home"),
                    (
                        Scope::Pages,
                        "All pages",
                        "Semua halaman kecuali lirik. Panel tetap solid.",
                    ),
                    (
                        Scope::Immersive,
                        "Full immersive",
                        "Termasuk sidebar, pencarian, antrean, dan pemutar",
                    ),
                ] {
                    ui.selectable_value(&mut theme.scope, scope, label)
                        .on_hover_text(hint);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut theme.mode, Mode::Default, "Bawaan");
            ui.selectable_value(&mut theme.mode, Mode::Color, "Warna");
            if ui
                .selectable_label(theme.mode == Mode::Image, "Gambar")
                .clicked()
            {
                if theme.name.is_some() {
                    theme.mode = Mode::Image;
                } else {
                    pick = true;
                }
            }
        });
        match theme.mode {
            Mode::Default => {
                if !glass {
                    ui.weak("Gradasi mengikuti tema aplikasi.");
                }
                if ui.button("Pilih gambar…").clicked() {
                    pick = true;
                }
            }
            Mode::Color => {
                ui.horizontal_wrapped(|ui| {
                    for (name, rgb) in [
                        ("Hitam", [9, 10, 14]),
                        ("Biru malam", [22, 37, 61]),
                        ("Hutan", [21, 53, 49]),
                        ("Ungu", [53, 36, 74]),
                        ("Mawar", [80, 38, 55]),
                        ("Pasir", [240, 226, 206]),
                    ] {
                        let [r, g, b] = rgb;
                        let ink = if bright(rgb) {
                            Color32::BLACK
                        } else {
                            Color32::WHITE
                        };
                        let label = if theme.color == rgb { "✓" } else { "" };
                        let button = egui::Button::new(RichText::new(label).color(ink))
                            .min_size(vec2(32., 28.))
                            .fill(Color32::from_rgb(r, g, b))
                            .stroke(Stroke::new(
                                1_f32,
                                ui.visuals().text_color().gamma_multiply(0.28),
                            ));
                        if ui.add(button).on_hover_text(name).clicked() {
                            theme.color = rgb;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Warna kustom");
                    ui.color_edit_button_srgb(&mut theme.color);
                    let [r, g, b] = theme.color;
                    ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
                });
            }
            Mode::Image => {
                ui.horizontal_wrapped(|ui| {
                    pick = ui.button("Ganti gambar…").clicked();
                    if ui.button("Hapus gambar").clicked() {
                        let result = if self.saving {
                            cache_path(glass).map_or(Ok(()), fs::remove_file)
                        } else {
                            Ok(())
                        };
                        match result {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                bg.error = Some(format!("Gagal menghapus salinan gambar. {e}"));
                            }
                            _ => {
                                theme.name = None;
                                theme.mode = Mode::Default;
                                bg.texture = None;
                            }
                        }
                    }
                });
                if let Some(name) = &theme.name {
                    if !glass {
                        ui.add(
                            egui::Slider::new(&mut theme.shade, 0..=90)
                                .suffix("%")
                                .text("Kepekatan lapisan"),
                        );
                    }
                    ui.add(egui::Label::new(RichText::new(name).small().weak()).truncate());
                }
            }
        }
        let mut changed_v1 = false;
        if let Some(value) = transparency {
            if ui
                .add(
                    egui::Slider::new(value, 0..=90)
                        .suffix("%")
                        .text("Transparansi kaca"),
                )
                .on_hover_text("Sidebar, bilah pencarian, antrean, dan pemutar")
                .changed()
            {
                changed_v1 = true;
                bg.dirty = true;
                ui.ctx().request_repaint();
            }
            shade(ui, &mut theme.shade);
        }
        ui.checkbox(&mut theme.animated, "Animated Background")
            .on_hover_text("Gradasi bergerak mengikuti warna aksen dan cakupan tema.");
        if theme.animated {
            ui.add(
                egui::Slider::new(&mut theme.speed, 50..=150)
                    .suffix("%")
                    .text("Kecepatan"),
            );
            ui.add(
                egui::Slider::new(&mut theme.intensity, 10..=100)
                    .suffix("%")
                    .text("Intensitas"),
            );
        }
        if *theme != previous {
            if theme.mode != Mode::Image {
                // A late read must not resurrect a removed wallpaper.
                bg.loading = None;
                bg.pending_size = None;
            }
            bg.dirty = true;
            bg.error = None;
            ui.ctx().request_repaint();
        }
        if changed_v1 {
            self.library.glass_theme.v2.get_or_insert(previous_finish);
        }
        if pick {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Pilih gambar latar")
                .add_filter("Gambar", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
            {
                self.load_background(ui.ctx(), Some(path));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_tint_crossfades_and_falls_back_without_a_cover() {
        assert!(!GlassTheme::default().dynamic_album);
        let mut tint = AlbumTint::default();
        let red = Some([Color32::RED; 3]);
        let blue = Some([Color32::BLUE; 3]);
        assert!(tint.step(red, 0., true));
        assert!(!tint.step(red, 1., true));
        let warm = tint.current;
        assert!(tint.step(blue, 1., true));
        assert_eq!(warm, tint.current);
        assert!(tint.step(blue, 1.325, true));
        assert!(tint.current[0].r() > 0 && tint.current[0].b() > 0);
        assert!(!tint.step(None, 2., false));
        assert_eq!(tint.current, [Color32::TRANSPARENT; 3]);
    }

    #[test]
    fn glass_settings_round_trip_without_touching_default_or_island() {
        let mut lib: Library = serde_json::from_str(
            r#"{"liquid_glass":true,"home":{"mode":"Image","name":"old.jpg","animated":true}}"#,
        )
        .unwrap();
        assert_eq!(lib.glass_theme, GlassTheme::default());
        assert!(!lib.glass_theme.backdrop.animated);
        assert_ne!(cache_path(true).unwrap(), cache_path(false).unwrap());
        let home = lib.home.clone();
        let island = serde_json::to_value(&lib.island_theme).unwrap();
        lib.glass_theme = GlassTheme {
            dynamic_album: true,
            v2: None,
            transparency: 74,
            backdrop: Theme {
                mode: Mode::Image,
                name: Some("new.png".into()),
                animated: true,
                color: [48, 75, 80],
                shade: 71,
                speed: 82,
                intensity: 56,
                ..Default::default()
            },
        };
        let read: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert_eq!(read.home, home);
        assert_eq!(serde_json::to_value(&read.island_theme).unwrap(), island);
        assert_eq!(read.glass_theme, lib.glass_theme);
        assert!(
            read.glass_theme.panel(Color32::WHITE).a()
                < GlassTheme::default().panel(Color32::WHITE).a()
        );
    }

    #[test]
    fn frosted_wallpaper_uses_display_pixels_only_and_preserves_alpha() {
        let mut pixels = ColorImage::new([9, 9], Color32::TRANSPARENT);
        pixels.pixels[40] = Color32::WHITE;
        soften(&mut pixels);
        let alpha = pixels.pixels[40].a();
        assert!(alpha > 0 && alpha < 255);
        assert_eq!(pixels.pixels[39], pixels.pixels[31]);
        assert_eq!(pixels.pixels[0], Color32::TRANSPARENT);
        assert!(pixels.pixels.iter().all(|p| p.r() == p.a()));
        let mut one = ColorImage::new([1, 1], Color32::BLUE);
        soften(&mut one);
        assert_eq!(one.pixels[0], Color32::BLUE);
    }

    #[test]
    fn glass_import_finishes_on_its_own_theme_after_a_switch() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.liquid_glass = true;
        app.page = Page::Settings;
        let original = app.library.home.clone();
        app.load_background(&ctx, Some("assets/app-icon.png".into()));
        app.library.liquid_glass = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while app.glass_background.loading.is_some() {
            assert!(std::time::Instant::now() < deadline);
            app.update_background(&ctx);
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(app.library.home, original);
        assert_eq!(
            app.library.glass_theme.backdrop.name.as_deref(),
            Some("app-icon.png")
        );
        assert_eq!(app.library.glass_theme.backdrop.mode, Mode::Image);
        assert!(app.background.texture.is_none());
        let id = app.glass_background.texture.as_ref().unwrap().id();
        let frame = |app: &mut App| {
            ctx.run(Default::default(), |ctx| {
                app.paint_window(ctx);
            })
        };
        let count = |out: egui::FullOutput| {
            out.shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.texture_id == id))
                .count()
        };
        assert_eq!(count(frame(&mut app)), 0);
        app.library.liquid_glass = true;
        assert_eq!(count(frame(&mut app)), 1);
        app.library.liquid_glass = false;
        app.saving = true;
        app.update_background(&ctx);
        assert!(app.glass_background.texture.is_none());
    }

    #[test]
    fn glass_motion_only_runs_on_the_focused_desktop() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.liquid_glass = true;
        app.library.glass_theme.backdrop.animated = true;
        let frame = |app: &mut App, focused| {
            let _ = ctx.run(
                egui::RawInput {
                    focused,
                    ..Default::default()
                },
                |ctx| {
                    app.update_background(ctx);
                    app.paint_window(ctx);
                },
            );
            app.glass_background.phase
        };
        let phase = frame(&mut app, true);
        assert!(phase > 0.);
        assert_eq!(frame(&mut app, false), phase);
        app.mini = true;
        assert_eq!(frame(&mut app, true), phase);
        app.mini = false;
        app.library.liquid_glass = false;
        assert_eq!(frame(&mut app, true), phase);
        assert_eq!(app.background.phase, 0.);
    }

    #[test]
    fn resolution_respects_cover_crop_physical_pixels_and_native_limit() {
        let master = [1440, 810];
        assert_eq!(target_size(master, [1040, 640]), [1138, 640]);
        assert_eq!(target_size(master, [1280, 800]), master);
        assert_eq!(target_size(master, [268, 148]), [268, 151]);
        assert_eq!(target_size(master, [1000, 420]), [1000, 563]);
        assert_eq!(target_size([540, 960], [270, 420]), [270, 480]);
        assert_eq!(target_size([120, 100], [1040, 640]), [120, 100]);
        let dense = physical_size(vec2(1040., 640.), 1.5);
        assert_eq!(dense, [1560, 960]);
        assert_eq!(target_size(master, dense), master);
        assert_eq!(physical_size(vec2(200.1, 100.2), 1.25), [251, 126]);
    }

    #[test]
    fn scope_and_resize_keep_one_visible_texture_and_ignore_late_results() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.saving = true;
        app.library.home.mode = Mode::Image;
        app.background.master = Some([1440, 810]);
        let old = ctx.load_texture(
            "cached",
            ColorImage::new([1440, 810], Color32::BLUE),
            egui::TextureOptions::LINEAR,
        );
        let id = old.id();
        app.background.texture = Some(old);
        let frame = |app: &mut App, time, scope, page| {
            app.page = page;
            app.library.home.scope = scope;
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                    ..Default::default()
                },
                |ctx| {
                    app.update_background(ctx);
                    app.size_background(ctx, vec2(800., 500.));
                },
            );
            app.background.viewport
        };
        assert_eq!(
            frame(&mut app, 0., Scope::Immersive, Page::Home),
            [1040, 640]
        );
        let first = app.background.pending_size.unwrap().1;
        assert_eq!(frame(&mut app, 0.1, Scope::Pages, Page::Home), [800, 500]);
        assert!(app.background.pending_size.unwrap().1 > first);
        assert_eq!(
            frame(&mut app, 0.2, Scope::Home, Page::Settings),
            [268, 148]
        );
        assert!(app.background.loading.is_none());
        assert_eq!(app.background.texture.as_ref().unwrap().id(), id);
        // The previous resize finishes after the preview became the only user.
        let (tx, result) = mpsc::channel();
        app.background.loading = Some(Load {
            frosted: false,
            name: None,
            result,
        });
        tx.send(Ok((
            ColorImage::new([1138, 640], Color32::RED),
            [1440, 810],
        )))
        .unwrap();
        frame(&mut app, 0.3, Scope::Home, Page::Settings);
        assert_eq!(app.background.texture.as_ref().unwrap().id(), id);
        assert!(app.background.loading.is_none());
        let (tx, result) = mpsc::channel();
        app.background.loading = Some(Load {
            frosted: false,
            name: None,
            result,
        });
        tx.send(Ok((ColorImage::new([268, 151], Color32::RED), [1440, 810])))
            .unwrap();
        frame(&mut app, 0.4, Scope::Home, Page::Settings);
        assert_eq!(app.background.texture.as_ref().unwrap().size(), [268, 151]);
        assert!(app.background.pending_size.is_none());
        assert!(!app.background.dirty);
    }

    #[test]
    fn old_libraries_keep_the_default_and_custom_settings_round_trip() {
        let previous: Theme =
            serde_json::from_str(r#"{"mode":"Image","name":"cover.jpg","shade":63}"#).unwrap();
        assert_eq!(previous.scope, Scope::Immersive);
        assert_eq!(previous.shade, 63);
        assert!(!previous.animated);
        let mut lib: Library = serde_json::from_str(r#"{"light":true,"accent":3}"#).unwrap();
        assert_eq!(lib.home, Theme::default());
        assert!(!lib.home.animated);
        lib.home = Theme {
            mode: Mode::Image,
            scope: Scope::Pages,
            color: [41, 32, 52],
            name: Some("foto.png".into()),
            shade: 73,
            animated: true,
            speed: 80,
            intensity: 44,
        };
        let saved = serde_json::to_vec(&lib).unwrap();
        let read: Library = serde_json::from_slice(&saved).unwrap();
        assert_eq!(read.home, lib.home);
        assert!(read.light && read.accent == 3);
    }

    #[test]
    fn cover_is_centered_without_stretching() {
        for size in [vec2(320., 160.), vec2(50., 100.), vec2(600., 400.)] {
            let area = vec2(600., 400.);
            let uv = crop(size, area);
            assert_eq!(uv.center(), pos2(0.5, 0.5));
            assert!(uv.width() == 1. || uv.height() == 1.);
            let ratio = uv.width() * size.x / (uv.height() * size.y);
            assert!((ratio - area.x / area.y).abs() < 0.001);
        }
    }

    #[test]
    fn resized_png_survives_a_move_and_bad_replacement() {
        let base = std::env::temp_dir().join(format!("agadev-home-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let input = base.join("foto.png");
        let cached = base.join("salinan.png");
        image::RgbaImage::from_pixel(1920, 1080, image::Rgba([24, 52, 75, 255]))
            .save(&input)
            .unwrap();
        let img = read_image(&input, Some(&cached)).unwrap();
        assert_eq!(img.size, [1440, 810]);
        fs::write(&input, b"invalid image").unwrap();
        assert!(read_image(&input, Some(&cached)).is_err());
        fs::remove_file(input).unwrap();
        let reloaded = read_image(&cached, None).unwrap();
        assert_eq!(reloaded.size, img.size);
        assert_eq!(reloaded.pixels[0], Color32::from_rgb(24, 52, 75));
        fs::remove_file(cached).unwrap();
        fs::remove_dir(base).unwrap();
    }

    #[test]
    fn settings_can_switch_color_and_restore_default() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(780., 400.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.home_settings(ui));
                },
            )
        };
        let click = |app: &mut App, label: &str| {
            let output = frame(app, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() / 2.)
                    }
                    _ => None,
                })
                .unwrap();
            assert!(pos.x < 780. && pos.y < 400.);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(app, vec![button(false)]);
        };
        click(&mut app, "Home only");
        assert_eq!(app.library.home.scope, Scope::Home);
        click(&mut app, "All pages");
        assert_eq!(app.library.home.scope, Scope::Pages);
        click(&mut app, "Full immersive");
        assert_eq!(app.library.home.scope, Scope::Immersive);
        click(&mut app, "Warna");
        assert_eq!(app.library.home.mode, Mode::Color);
        assert!(app.background.dirty);
        click(&mut app, "Bawaan");
        assert_eq!(app.library.home.mode, Mode::Default);
        click(&mut app, "Animated Background");
        assert!(app.library.home.animated);
        click(&mut app, "Animated Background");
        assert!(!app.library.home.animated);
    }

    #[test]
    fn animation_sleeps_when_disabled_unfocused_minimized_or_out_of_scope() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        let frame = |app: &mut App, focused: bool, minimized: bool| {
            let mut input = egui::RawInput {
                focused,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 720.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .minimized = Some(minimized);
            let output = ctx.run(input, |ctx| {
                app.update_background(ctx);
                if !minimized {
                    app.paint_window(ctx);
                }
            });
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..4 {
            frame(&mut app, true, false);
        }
        assert_eq!(frame(&mut app, true, false), Duration::MAX);
        assert_eq!(app.background.phase, 0.);
        app.library.home.animated = true;
        assert_eq!(
            frame(&mut app, true, false),
            Duration::from_nanos(1_000_000_000 / 15)
        );
        let phase = app.background.phase;
        assert!(phase > 0.);
        frame(&mut app, false, false);
        assert_eq!(frame(&mut app, false, false), Duration::MAX);
        assert_eq!(frame(&mut app, false, true), Duration::MAX);
        assert_eq!(app.background.phase, phase);
        frame(&mut app, true, false);
        assert!(app.background.phase > phase);
        app.page = Page::NowPlaying;
        assert_eq!(frame(&mut app, true, false), Duration::MAX);
        app.page = Page::Library;
        app.library.home.scope = Scope::Home;
        assert!(!app.custom_page());
        assert_eq!(frame(&mut app, true, false), Duration::MAX);
        app.page = Page::Home;
        assert!(app.custom_page());
        app.mini = true;
        assert_eq!(frame(&mut app, true, false), Duration::MAX);
        app.enter_island(&ctx);
        assert!(!app.custom_page());
    }

    #[test]
    fn animation_uses_the_existing_canvas_and_clips_the_settings_preview() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.background.texture = Some(ctx.load_texture(
            "test image",
            ColorImage::new([2, 2], Color32::BLUE),
            Default::default(),
        ));
        app.library.home.animated = true;
        app.library.home.scope = Scope::Pages;
        let preview = Rect::from_min_size(pos2(20., 20.), vec2(200., 128.));
        for mode in [Mode::Default, Mode::Color, Mode::Image] {
            app.library.home.mode = mode;
            let output = ctx.run(Default::default(), |ctx| {
                assert!(!app.paint_window(ctx));
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.paint_content(ui, preview, false);
                });
            });
            let lights = output
                .shapes
                .iter()
                .filter(|s| {
                    s.clip_rect == preview
                        && matches!(&s.shape, egui::Shape::Mesh(m) if m.vertices.len() > 4)
                })
                .count();
            assert_eq!(lights, 3);
        }
    }

    #[test]
    fn async_import_commits_only_images_that_decode() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.page = Page::Settings;
        let import = |app: &mut App, path: &str| {
            app.load_background(&ctx, Some(path.into()));
            let start = Instant::now();
            while app.background.loading.is_some() {
                assert!(start.elapsed() < Duration::from_secs(5));
                app.update_background(&ctx);
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        import(&mut app, "assets/app-icon.png");
        assert_eq!(app.library.home.mode, Mode::Image);
        assert_eq!(app.library.home.name.as_deref(), Some("app-icon.png"));
        let old = app.background.texture.as_ref().unwrap().id();
        import(&mut app, "assets/README.txt");
        assert!(app.background.error.is_some());
        assert_eq!(app.background.texture.as_ref().unwrap().id(), old);
        assert_eq!(app.library.home.name.as_deref(), Some("app-icon.png"));
    }

    #[test]
    fn hidden_wallpaper_drops_early_and_never_uploads_a_late_bitmap() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.home.mode = Mode::Image;
        app.background.texture = Some(ctx.load_texture(
            "previous wallpaper",
            ColorImage::new([4, 4], Color32::RED),
            Default::default(),
        ));
        let (tx, result) = mpsc::channel();
        app.background.loading = Some(Load {
            frosted: false,
            name: None,
            result,
        });
        app.enter_island(&ctx);
        app.saving = true;
        app.update_background(&ctx);
        assert!(app.background.texture.is_none());
        tx.send(Ok((
            ColorImage::new([1440, 960], Color32::BLUE),
            [1440, 960],
        )))
        .unwrap();
        let output = ctx.run(Default::default(), |ctx| app.update_background(ctx));
        assert!(app.background.loading.is_none() && app.background.texture.is_none());
        assert!(!output
            .textures_delta
            .set
            .iter()
            .any(|(_, delta)| delta.image.size() == [1440, 960]));
        let (tx, result) = mpsc::channel();
        app.background.loading = Some(Load {
            frosted: false,
            name: Some("invalid.png".into()),
            result,
        });
        tx.send(Err("failed".into())).unwrap();
        app.update_background(&ctx);
        assert!(app.background.error.is_none());
        assert_eq!(app.status, "failed");
        app.saving = false;
    }

    #[test]
    fn home_only_uses_its_image_on_home_and_releases_it_in_island() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        app.library.home.mode = Mode::Image;
        app.library.home.scope = Scope::Home;
        let texture = ctx.load_texture(
            "test",
            ColorImage::new([4, 3], Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        app.background.texture = Some(texture);
        for page in [Page::Home, Page::Library, Page::Settings] {
            app.page = page;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                    ..Default::default()
                },
                |ctx| app.interface(ctx),
            );
            let count = out
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id==id))
                .count();
            assert_eq!(count, usize::from(page != Page::Library));
        }
        app.saving = true;
        app.enter_island(&ctx);
        app.update_background(&ctx);
        assert_eq!(app.background.texture.as_ref().unwrap().id(), id);
        app.leave_island(&ctx);
        app.update_background(&ctx);
        assert_eq!(app.background.texture.as_ref().unwrap().id(), id);
        assert!(app.background.loading.is_none());
        app.enter_island(&ctx);
        let now = ctx.input(|i| i.time);
        let _ = ctx.run(
            egui::RawInput {
                time: Some(now + 1.1),
                ..Default::default()
            },
            |ctx| app.update_background(ctx),
        );
        assert!(app.background.texture.is_none());
    }

    #[test]
    fn wallpaper_uses_one_canvas_and_leaves_the_lyrics_and_mini_player_alone() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        app.library.home.mode = Mode::Image;
        let texture = ctx.load_texture(
            "wallpaper",
            ColorImage::new([16, 9], Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        app.background.texture = Some(texture);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 800.));
        let render = |app: &mut App| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.interface(ctx),
            );
            let images: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh.calc_bounds()),
                    _ => None,
                })
                .collect();
            (images, output)
        };
        for page in [
            Page::Home,
            Page::Explore,
            Page::Library,
            Page::Favorites,
            Page::History,
            Page::Sound,
            Page::Catalog,
        ] {
            app.page = page;
            app.show_queue = page == Page::History;
            app.library.compact = page == Page::Library;
            let (images, out) = render(&mut app);
            assert_eq!(images, vec![screen]);
            for opacity in [SIDE, TOP, PLAYER] {
                assert!(out.shapes.iter().any(|s|matches!(&s.shape,
                    egui::Shape::Rect(r) if (r.fill.a() as f32 - 255.*opacity).abs()<1. && r.rect.width()>60.
                )));
            }
        }
        app.page = Page::Settings;
        let (images, _) = render(&mut app);
        assert_eq!(images.len(), 2); // window plus the preview, same texture
        assert_eq!(images[0], screen);
        app.page = Page::NowPlaying;
        assert!(render(&mut app).0.is_empty());
        app.page = Page::Home;
        app.mini = true;
        assert!(render(&mut app).0.is_empty());
        app.mini = false;
        app.library.home.scope = Scope::Pages;
        app.page = Page::Library;
        let (images, _) = render(&mut app);
        assert_eq!(images.len(), 1);
        assert!(
            images[0].left() > 0. && images[0].top() > 0. && images[0].bottom() < screen.bottom()
        );
        app.library.home.scope = Scope::Home;
        assert!(render(&mut app).0.is_empty());
    }

    #[test]
    fn light_and_dark_colors_use_contrasting_text_locally() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.theme(&ctx);
        app.library.home.mode = Mode::Color;
        for (rgb, ink) in [
            ([240, 226, 206], Color32::BLACK),
            ([22, 37, 61], Color32::WHITE),
        ] {
            app.library.home.color = rgb;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.paint_content(ui, ui.max_rect(), false);
                    assert_eq!(ui.visuals().text_color(), ink);
                });
            });
            assert!(ctx.style().visuals.dark_mode);
        }
    }
}
