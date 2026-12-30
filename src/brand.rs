use crate::{art, interface::BRAND_ICON, model};
use eframe::egui::{self, ColorImage, IconData, TextureHandle};
use image::{ImageEncoder, ImageReader, RgbaImage};
use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, OnceLock},
};

const SIZE: u32 = 128;
const CACHE_NAME: &str = "custom-app-logo.png";

#[derive(Default)]
pub(super) struct State {
    path: Option<PathBuf>,
    custom: Option<Arc<IconData>>,
    has_saved_logo: bool,
    loading: Option<mpsc::Receiver<Result<Arc<IconData>, String>>>,
    error: Option<String>,
}

fn to_icon(rgba: RgbaImage) -> Arc<IconData> {
    let (width, height) = rgba.dimensions();
    Arc::new(IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn builtin() -> Arc<IconData> {
    static ICON: OnceLock<Arc<IconData>> = OnceLock::new();
    ICON.get_or_init(|| {
        to_icon(
            image::load_from_memory(include_bytes!("../assets/app-icon.png"))
                .expect("embedded app icon")
                .into_rgba8(),
        )
    })
    .clone()
}

fn load_cached(path: &Path) -> Result<Arc<IconData>, String> {
    let invalid = "Logo tersimpan tidak bisa dibaca. Pilih gambar lain atau pulihkan logo bawaan.";
    let file = File::open(path).map_err(|_| invalid)?;
    if file.metadata().map_err(|_| invalid)?.len() > 128 * 1024 {
        return Err(invalid.into());
    }
    let mut reader = ImageReader::with_format(BufReader::new(file), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SIZE);
    limits.max_image_height = Some(SIZE);
    limits.max_alloc = Some(1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| invalid)?.into_rgba8();
    if image.dimensions() != (SIZE, SIZE) {
        return Err(invalid.into());
    }
    Ok(to_icon(image))
}

fn import(source: &Path, path: &Path) -> Result<Arc<IconData>, String> {
    let (mut image, orientation) = art::open_local_picture(source)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let image = image
        .resize(SIZE, SIZE, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let x = (SIZE - image.width()) / 2;
    let y = (SIZE - image.height()) / 2;
    let mut square = RgbaImage::new(SIZE, SIZE);
    image::imageops::replace(&mut square, &image, i64::from(x), i64::from(y));

    let parent = path.parent().ok_or("Folder aplikasi tidak tersedia.")?;
    fs::create_dir_all(parent).map_err(|e| format!("Gagal menyiapkan folder logo. {e}"))?;
    model::write_replacement(path, |file| {
        image::codecs::png::PngEncoder::new(&mut *file)
            .write_image(square.as_raw(), SIZE, SIZE, image::ExtendedColorType::Rgba8)
            .map_err(io::Error::other)?;
        file.sync_all()
    })
    .map_err(|e| format!("Gagal menyimpan logo. {e}"))?;
    Ok(to_icon(square))
}

impl State {
    pub(super) fn load() -> Self {
        let path = model::Library::location().map(|path| path.with_file_name(CACHE_NAME));
        Self::with_path(path)
    }

    fn with_path(path: Option<PathBuf>) -> Self {
        let has_saved_logo = path.as_ref().is_some_and(|p| p.is_file());
        let (custom, error) = match path
            .as_ref()
            .filter(|_| has_saved_logo)
            .map(|p| load_cached(p))
        {
            Some(Ok(icon)) => (Some(icon), None),
            Some(Err(error)) => (None, Some(error)),
            None => (None, None),
        };
        Self {
            path,
            custom,
            has_saved_logo,
            error,
            loading: None,
        }
    }

    pub(super) fn icon(&self) -> Arc<IconData> {
        self.custom.clone().unwrap_or_else(builtin)
    }

    pub(super) fn texture(&self, ctx: &egui::Context) -> TextureHandle {
        let id = egui::Id::new(BRAND_ICON);
        let photo = ctx.data_mut(|data| data.get_temp::<TextureHandle>(id));
        photo.unwrap_or_else(|| {
            let icon = self.icon();
            let image = ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            let photo = ctx.load_texture(BRAND_ICON, image, egui::TextureOptions::LINEAR);
            ctx.data_mut(|data| data.insert_temp(id, photo.clone()));
            photo
        })
    }

    fn set(&mut self, icon: Option<Arc<IconData>>, ctx: &egui::Context) {
        self.has_saved_logo = icon.is_some();
        self.custom = icon;
        self.error = None;
        ctx.data_mut(|data| data.remove::<TextureHandle>(egui::Id::new(BRAND_ICON)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(self.icon())));
        ctx.request_repaint();
    }

    fn restore(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.path else { return };
        match fs::remove_file(path) {
            Ok(()) => self.set(None, ctx),
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.set(None, ctx),
            Err(e) => self.error = Some(format!("Gagal memulihkan logo bawaan. {e}")),
        }
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let Some(loading) = &self.loading else { return };
        let result = match loading.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Pemuatan logo terhenti.".into()),
        };
        self.loading = None;
        match result {
            Ok(icon) => self.set(Some(icon), ctx),
            Err(error) => self.error = Some(error),
        }
    }

    pub(super) fn ui(&mut self, ui: &mut egui::Ui) {
        let busy = self.loading.is_some();
        let enabled = self.path.is_some() && !busy;
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            let texture = self.texture(&ctx);
            ui.image((texture.id(), egui::Vec2::splat(42.)));
            ui.label(egui::RichText::new("Logo aplikasi").strong());
            if ui
                .add_enabled(enabled, egui::Button::new("Ganti logo"))
                .clicked()
            {
                if let (Some(path), Some(source)) = (
                    self.path.clone(),
                    rfd::FileDialog::new()
                        .set_title("Pilih logo aplikasi")
                        .add_filter("Gambar", &["png", "jpg", "jpeg", "webp"])
                        .pick_file(),
                ) {
                    let (tx, rx) = mpsc::channel();
                    self.loading = Some(rx);
                    self.error = None;
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(import(&source, &path));
                        ctx.request_repaint();
                    });
                }
            }
            if ui
                .add_enabled(
                    enabled && self.has_saved_logo,
                    egui::Button::new("Pulihkan bawaan"),
                )
                .clicked()
            {
                self.restore(&ctx);
            }
        });
        if busy {
            ui.weak("Menyiapkan logo…");
        }
        if let Some(error) = &self.error {
            ui.label(error);
        }
    }
}

#[cfg(test)]
#[test]
fn custom_logo_preserves_aspect_persists_and_restores_default_icon() {
    let folder = std::env::temp_dir().join(format!("agadev-logo-{:016x}", rand::random::<u64>()));
    fs::create_dir(&folder).unwrap();
    let source = folder.join("source.png");
    let path = folder.join(CACHE_NAME);
    let color = image::Rgba([80, 60, 200, 255]);
    RgbaImage::from_pixel(256, 128, color)
        .save(&source)
        .unwrap();
    let selected = import(&source, &path).unwrap();
    assert_eq!(selected.rgba[3], 0);
    assert_eq!(&selected.rgba[(32 * 128 * 4)..(32 * 128 * 4 + 4)], &color.0);
    fs::write(&source, b"invalid image").unwrap();
    assert!(import(&source, &path).is_err());

    let mut state = State::with_path(Some(path.clone()));
    assert_eq!(state.icon().rgba, selected.rgba);
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| state.restore(ctx));
    assert!(!path.exists());
    assert!(Arc::ptr_eq(&state.icon(), &builtin()));
    assert!(output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .iter()
        .any(|c| {
            matches!(c, egui::ViewportCommand::Icon(Some(icon)) if Arc::ptr_eq(icon, &builtin()))
        }));
    fs::remove_file(source).unwrap();
    fs::remove_dir(folder).unwrap();
}
