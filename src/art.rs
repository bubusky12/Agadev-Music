use crate::cover_store::{self, Store, IMAGE_LIMIT};
use eframe::egui::{self, ColorImage, TextureHandle};
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader};
use lofty::prelude::TaggedFileExt;
use std::{
    cell::Cell,
    collections::HashMap,
    fs::File,
    io::{BufReader, Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use url::Url;

/// Decode a user-selected image with bounds on compressed and decoded size.
pub(super) fn open_local_picture(
    path: &Path,
) -> Result<(DynamicImage, Option<Orientation>), String> {
    let file = File::open(path).map_err(|_| "Gambar tidak bisa dibuka. Pilih gambar lagi.")?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > 32 * 1024 * 1024 {
        return Err("Pilih file gambar berukuran maksimal 32 MB.".into());
    }
    let invalid = "Gambar tidak bisa dibaca. Gunakan JPG, PNG, atau WebP.";
    let mut reader = ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|_| invalid)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| invalid)?;
    if decoder.total_bytes() > 64 * 1024 * 1024 {
        return Err("Resolusi gambar terlalu besar. Coba gambar yang lebih kecil.".into());
    }
    let orientation = decoder.orientation().ok();
    let image = DynamicImage::from_decoder(decoder).map_err(|_| invalid)?;
    if image.width() == 0 || image.height() == 0 {
        return Err(invalid.into());
    }
    Ok((image, orientation))
}

#[derive(Hash, PartialEq, Eq, Clone)]
pub enum Key {
    File(PathBuf),
    LargeFile(PathBuf),
    Remote(String),
    /// Thumbnails from signed-in or ambiguous sources never go to disk.
    Private(String),
    /// A big cover: the first address that works, best first.
    Large(Vec<String>),
}
impl Key {
    pub fn catalog(url: &str, public: bool) -> Self {
        if public {
            Self::Remote(url.into())
        } else {
            Self::Private(url.into())
        }
    }
}
/// Cover sizes in pixels: list thumbnails, and the big one on the lyrics page.
const SMALL: u32 = 240;
const LARGE: u32 = 640;
const MAX_ENTRIES: usize = 48;
const MAX_BYTES: usize = 7 * 1024 * 1024;
// Keep the decoder pool and HTTP connections warm through short pauses in scrolling.
const WORKER_IDLE: Duration = Duration::from_secs(10);
// Scrolling back soon should reuse the old textures, even if the workers slept.
const OFFSCREEN_GRACE: Duration = Duration::from_secs(10);

// Small buckets avoid re-decoding on every single point of a resize.
// Keep the dedicated Now Playing artwork at full resolution.
fn target_side(key: &Key, points: f32, pixels_per_point: f32) -> u32 {
    if matches!(key, Key::Large(_) | Key::LargeFile(_)) {
        return LARGE;
    }
    let pixels = (points * pixels_per_point).ceil() as u32;
    [48, 64, 96, 128, 160, 192]
        .into_iter()
        .find(|&side| pixels <= side)
        .unwrap_or(SMALL)
}

/// Public catalog artwork, safe to share without query parameters or credentials.
pub fn catalog_cover(saved: &str) -> Option<String> {
    if !allowed(saved) {
        return None;
    }
    let mut url = Url::parse(saved).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    let raw = url.as_str();
    let picture = match raw.rsplit_once("=w") {
        Some((base, _)) => format!("{base}=w{LARGE}-h{LARGE}-l90-rj"),
        None => raw.to_owned(),
    };
    (picture.len() <= 512).then_some(picture)
}

/// Addresses for a sharp cover of an online song. `saved` is the catalog's own picture.
pub fn large_urls(video: &str, saved: Option<&str>) -> Vec<String> {
    let mut urls = Vec::new();
    // Google's image server resizes on request: ...=w60-h60-... -> the size we want.
    if let Some(cover) = saved.and_then(catalog_cover) {
        urls.push(cover);
    }
    for name in ["maxresdefault", "hq720", "mqdefault"] {
        urls.push(format!("https://i.ytimg.com/vi/{video}/{name}.jpg"));
    }
    urls
}
// Each request owns a distinct token. Zero cancels work when the cover
// scrolls away, and larger visible uses can upgrade a pending request.
type Target = Arc<AtomicU32>;
type Done = (Key, Target, Option<(ColorImage, u32)>);
type Task = (Key, egui::Context, Target);
struct Entry {
    texture: Option<TextureHandle>,
    colors: Option<[egui::Color32; 3]>,
    bytes: usize,
    last_used: Cell<u64>,
    expires: Option<Instant>,
    // Largest size already requested. The source image can be smaller.
    limit: u32,
}
struct Workers {
    send: mpsc::SyncSender<Task>,
    recv: mpsc::Receiver<Done>,
    stopped: Arc<AtomicBool>,
    idle_until: Option<Instant>,
}
impl Drop for Workers {
    fn drop(&mut self) {
        // Dropping both channel ends also frees completed bitmaps and wakes
        // blocked workers. An outstanding network read can finish off-thread.
        self.stopped.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub struct Cache {
    pub(super) store: Option<Arc<Store>>,
    workers: Option<Workers>,
    island: bool,
    defer: bool,
    loading: HashMap<Key, (Target, u64)>,
    cache: HashMap<Key, Entry>,
    prune: bool,
    has_offscreen: bool,
    frame: u64,
}
fn allowed(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && matches!(
                u.host_str(),
                Some(
                    "lh3.googleusercontent.com"
                        | "yt3.googleusercontent.com"
                        | "i.ytimg.com"
                        | "i1.ytimg.com"
                        | "yt3.ggpht.com"
                        | "lh3.ggpht.com"
                )
            )
    })
}
// Only anonymous catalog URLs or standard video thumbnails. A saved Google
// image in Large can originate from a private playlist.
fn persistent(key: &Key, url: &str) -> bool {
    !url.contains(['?', '#'])
        && match key {
            Key::Remote(_) => true,
            Key::Large(_) => Url::parse(url).is_ok_and(|u| {
                matches!(u.host_str(), Some("i.ytimg.com" | "i1.ytimg.com"))
                    && (u.path().starts_with("/vi/") || u.path().starts_with("/vi_webp/"))
            }),
            _ => false,
        }
}

type Client = OnceLock<Option<reqwest::blocking::Client>>;
fn download(c: &Client, url: &str) -> Option<(Vec<u8>, u64)> {
    let client = c.get_or_init(|| crate::music::client().ok()).as_ref()?;
    let response = client.get(url).send().ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let ttl = cover_store::lifetime(response.headers());
    let mut data = Vec::new();
    response.take(IMAGE_LIMIT + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= IMAGE_LIMIT).then_some((data, ttl))
}

fn read(
    key: &Key,
    c: &Client,
    store: Option<&Store>,
    target: &AtomicU32,
    stopped: &AtomicBool,
) -> Option<(ColorImage, u32)> {
    let cancelled = || stopped.load(Ordering::Acquire) || target.load(Ordering::Acquire) == 0;
    if cancelled() {
        return None;
    }
    let decode = |bytes: &[u8]| decode_cover(bytes, target, cancelled);
    let remote = |url: &str| {
        if cancelled() || !allowed(url) {
            return None;
        }
        let fetch = || download(c, url);
        match store.filter(|_| persistent(key, url)) {
            Some(store) => store.image(url, cancelled, fetch, decode),
            None => decode(&fetch()?.0),
        }
    };
    match key {
        Key::Remote(url) | Key::Private(url) => remote(url),
        Key::Large(urls) => urls
            .iter()
            .take_while(|_| !cancelled())
            .find_map(|u| remote(u)),
        Key::File(path) | Key::LargeFile(path) => {
            let mut file = lofty::read_from_path(path).ok()?;
            let tag = if file.primary_tag().is_some() {
                file.primary_tag_mut()?
            } else {
                file.first_tag_mut()?
            };
            if tag.pictures().first()?.data().len() > 8_000_000 {
                return None;
            }
            decode(&tag.remove_picture(0).into_data())
        }
    }
}
/// Transfer the decoded RGBA allocation directly to egui. The usual wallpaper
/// used to require another 4–5 MiB of pixels while its texture was prepared.
/// Premultiply with egui's exact conversion for semi-transparent artwork.
pub(super) fn into_color_image(img: image::RgbaImage) -> ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    let count = size[0] * size[1];
    let mut raw = img.into_raw();
    raw.truncate(count * 4);
    let mut pixels = match bytemuck::allocation::try_cast_vec::<u8, egui::Color32>(raw) {
        Ok(pixels) => pixels,
        Err((_, raw)) => return ColorImage::from_rgba_unmultiplied(size, &raw),
    };
    for pixel in &mut pixels {
        if pixel.a() != 255 {
            let [r, g, b, a] = pixel.to_array();
            *pixel = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
        }
    }
    ColorImage { size, pixels }
}

#[test]
fn rgba_upload_reuses_allocation_and_preserves_alpha_and_color() {
    let bytes: Vec<_> = (0..=255u8).flat_map(|a| [254, 37, 0, a]).collect();
    let expected = ColorImage::from_rgba_unmultiplied([16, 16], &bytes);
    let img = image::RgbaImage::from_raw(16, 16, bytes).unwrap();
    let pointer = img.as_raw().as_ptr();
    let actual = into_color_image(img);
    assert_eq!(actual.pixels.as_ptr().cast::<u8>(), pointer);
    assert_eq!(actual.size, expected.size);
    assert_eq!(actual.pixels, expected.pixels);
}

// Shared between normal, island and retiring pools. Only expensive decodes
// queue here, never network I/O, disk reads or waiting to upload a texture.
static LARGE_DECODE: Mutex<()> = Mutex::new(());
const COVER_ALLOC_LIMIT: u64 = 72_000_000;

fn scaled_jpeg(data: &[u8], width: u32, height: u32, target: u32) -> Option<image::DynamicImage> {
    use image::DynamicImage;
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};

    // Keep at least two source pixels per output pixel on the *short* axis
    // before the final square crop and triangle filter. JPEG scale() stops
    // when either axis reaches its request, so pass proportional dimensions.
    let divisor = [8, 4, 2]
        .into_iter()
        .find(|&d| width.min(height) / d >= target.saturating_mul(2))?;
    let mut jpeg = Decoder::new(data);
    jpeg.set_max_decoding_buffer_size(COVER_ALLOC_LIMIT as usize);
    jpeg.read_info().ok()?;
    let info = jpeg.info()?;
    // Progressive scans still need full-size coefficient buffers. Keep
    // these, CMYK and unusual encodings on the existing image decoder.
    if (u32::from(info.width), u32::from(info.height)) != (width, height)
        || info.coding_process != CodingProcess::DctSequential
        || !matches!(info.pixel_format, PixelFormat::RGB24 | PixelFormat::L8)
    {
        return None;
    }
    let (w, h) = jpeg
        .scale(
            width.div_ceil(divisor) as u16,
            height.div_ceil(divisor) as u16,
        )
        .ok()?;
    let pixels = jpeg.decode().ok()?;
    let (w, h) = (u32::from(w), u32::from(h));
    match info.pixel_format {
        PixelFormat::RGB24 => image::RgbImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8),
        PixelFormat::L8 => image::GrayImage::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8),
        _ => None,
    }
}

fn decode_cover(
    data: &[u8],
    target: &AtomicU32,
    cancelled: impl Fn() -> bool,
) -> Option<(ColorImage, u32)> {
    use image::ImageDecoder;

    if cancelled() {
        return None;
    }
    let mut r = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4500);
    limits.max_image_height = Some(4500);
    limits.max_alloc = Some(COVER_ALLOC_LIMIT);
    r.limits(limits.clone());
    let jpeg = r.format() == Some(image::ImageFormat::Jpeg);
    let mut decoder = r.into_decoder().ok()?;
    // Preserve ImageReader::decode's allocation check on the full original,
    // even if the scaled path would return a much smaller raster.
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    let (width, height) = decoder.dimensions();
    let heavy = width * height >= 768 * 1024 || decoder.total_bytes() >= 2 * 1024 * 1024;
    let _permit = heavy.then(|| LARGE_DECODE.lock().unwrap_or_else(|e| e.into_inner()));
    let requested = target.load(Ordering::Acquire);
    if requested == 0 || cancelled() {
        return None;
    }
    // The scaled JPEG decoder can spawn temporary component workers.
    // Leave common small thumbnails on the fast, single-decoder path.
    let scaled = if jpeg && heavy {
        scaled_jpeg(data, width, height, requested)
    } else {
        None
    };
    let (img, size_limit) = match scaled {
        // An upgrade can arrive during decoding. Report the actual request
        // so the cache never mistakes a scaled thumbnail for the original.
        Some(img) => {
            drop(decoder);
            (img, requested)
        }
        None => (
            image::DynamicImage::from_decoder(decoder).ok()?,
            target.load(Ordering::Acquire),
        ),
    };
    let size = img.width().min(img.height()).min(size_limit);
    if size == 0 || cancelled() {
        return None;
    }
    let img = if img.width() == size && img.height() == size {
        img
    } else {
        img.resize_to_fill(size, size, image::imageops::FilterType::Triangle)
    }
    .into_rgba8();
    let image = into_color_image(img);
    Some((image, size_limit))
}
impl Workers {
    fn new(island: bool, store: Option<Arc<Store>>) -> Self {
        let (send, rx) = mpsc::sync_channel::<Task>(if island { 1 } else { 32 });
        // A stalled UI must not accumulate a queue of decoded RGBA images.
        let (tx, recv) = mpsc::sync_channel(2);
        let rx = Arc::new(Mutex::new(rx));
        let client = Arc::new(OnceLock::new());
        // Local tags may contain multi-megapixel scans. Decode one at a time
        // while keeping remote thumbnail requests concurrent.
        let local = Arc::new(Mutex::new(()));
        let stopped = Arc::new(AtomicBool::new(false));
        for _ in 0..if island { 1 } else { 4 } {
            let rx = rx.clone();
            let tx = tx.clone();
            let client = client.clone();
            let store = store.clone();
            let local = local.clone();
            let stopped = stopped.clone();
            std::thread::spawn(move || loop {
                let Ok((key, ctx, target)) = rx.lock().unwrap().recv() else {
                    break;
                };
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                if target.load(Ordering::Acquire) == 0 {
                    continue;
                }
                let image = match key {
                    Key::Remote(_) | Key::Private(_) | Key::Large(_) => {
                        read(&key, &client, store.as_deref(), &target, &stopped)
                    }
                    _ => {
                        let _guard = local.lock().unwrap_or_else(|e| e.into_inner());
                        read(&key, &client, None, &target, &stopped)
                    }
                };
                if target.load(Ordering::Acquire) == 0 {
                    continue;
                }
                if tx.send((key, target, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self {
            send,
            recv,
            stopped,
            idle_until: None,
        }
    }
}
/// Vivid average colours of the top, middle and bottom of a cover.
fn palette(img: &ColorImage) -> [egui::Color32; 3] {
    let third = (img.pixels.len() / 3).max(1);
    let mut out = [egui::Color32::GRAY; 3];
    for (slot, part) in out.iter_mut().zip(img.pixels.chunks(third)) {
        let mut sum = [0.0f32; 4];
        for p in part {
            let rgb = [p.r(), p.g(), p.b()].map(f32::from);
            let spread = rgb.iter().fold(0.0f32, |a, &b| a.max(b))
                - rgb.iter().fold(255.0f32, |a, &b| a.min(b));
            let weight = spread + 8.0;
            for i in 0..3 {
                sum[i] += rgb[i] * weight;
            }
            sum[3] += weight;
        }
        let [r, g, b] = [0, 1, 2].map(|i| (sum[i] / sum[3].max(1.0)) as u8);
        *slot = egui::Color32::from_rgb(r, g, b);
    }
    out
}
impl Cache {
    pub(super) fn retry_missing(&mut self) {
        self.cache.retain(|_, entry| entry.texture.is_some());
    }
    // Wait for the first frame of the next page so the player cover and
    // artwork shared between both pages stay available.
    pub fn page_changed(&mut self) {
        self.prune = true;
    }

    pub(super) fn defer_covers(&mut self, defer: bool) {
        if defer && !self.defer {
            self.suspend();
        }
        self.defer = defer;
    }

    pub fn suspend(&mut self) {
        if self.workers.is_some() {
            self.workers = None;
            self.loading = HashMap::new();
        }
    }

    pub(super) fn minimized(&mut self) {
        self.suspend();
        // No finish_frame while minimized. Preserve the last painted view
        // for Restore, releasing older scroll positions just once.
        if std::mem::take(&mut self.has_offscreen) {
            let painted = self.frame.saturating_sub(1);
            self.cache.retain(|_, e| e.last_used.get() >= painted);
        }
    }

    pub fn set_island(&mut self, island: bool) {
        if self.island == island {
            return;
        }
        self.island = island;
        // No queued result from the previous view should replace new artwork.
        self.suspend();
        if !island {
            // Keep the current image across Restore. Larger uses will
            // upgrade it in place. Give failed covers another chance.
            self.retry_missing();
        }
    }

    pub fn colors(&self, key: &Key) -> Option<[egui::Color32; 3]> {
        let entry = self.cache.get(key)?;
        let colors = entry.colors?;
        // A palette can still be visible behind a video or in a preview.
        entry.last_used.set(self.frame);
        Some(colors)
    }

    pub fn get(
        &mut self,
        key: Key,
        ctx: &egui::Context,
        side_points: f32,
    ) -> Option<TextureHandle> {
        let limit = target_side(&key, side_points, ctx.pixels_per_point());
        let previous = if let Some(entry) = self.cache.get(&key) {
            entry.last_used.set(self.frame);
            if limit <= entry.limit {
                return entry.texture.clone();
            }
            entry.texture.clone()
        } else {
            None
        };
        if self.defer {
            return previous;
        }
        if let Some((target, frame)) = self.loading.get_mut(&key) {
            *frame = self.frame;
            target.fetch_max(limit, Ordering::AcqRel);
        } else {
            let workers = self
                .workers
                .get_or_insert_with(|| Workers::new(self.island, self.store.clone()));
            // Only new work extends the lifetime. Repainting an already
            // cached cover must allow the pool to sleep during playback.
            workers.idle_until = None;
            let target = Arc::new(AtomicU32::new(limit));
            if workers
                .send
                .try_send((key.clone(), ctx.clone(), target.clone()))
                .is_ok()
            {
                self.loading.insert(key, (target, self.frame));
            } else {
                // A full queue can consist entirely of cancelled tasks,
                // which intentionally won't wake a sleeping UI on completion.
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        previous
    }

    pub fn finish_frame(&mut self, ctx: &egui::Context, compact: bool) {
        self.loading.retain(|_, (target, frame)| {
            if *frame == self.frame {
                true
            } else {
                target.store(0, Ordering::Release);
                false
            }
        });
        while let Some((key, target, result)) =
            self.workers.as_ref().and_then(|w| w.recv.try_recv().ok())
        {
            // A quick scroll away and back can leave an earlier result
            // queued for the same key. Only consume this request's result.
            if !self
                .loading
                .get(&key)
                .is_some_and(|(t, _)| Arc::ptr_eq(t, &target))
            {
                continue;
            }
            self.loading.remove(&key);
            let (img, limit) = match result {
                Some((img, requested)) => {
                    let limit = if img.width() < requested as usize {
                        // We have all the pixels in this original already.
                        LARGE
                    } else {
                        requested
                    };
                    (Some(img), limit)
                }
                None => (None, target.load(Ordering::Acquire)),
            };
            if let Some(entry) = self.cache.get_mut(&key) {
                entry.limit = entry.limit.max(limit);
                if img.as_ref().is_none_or(|i| {
                    entry
                        .texture
                        .as_ref()
                        .is_some_and(|t| t.size()[0] >= i.width())
                }) {
                    continue;
                }
            }
            let options = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            let colors = self.colors(&key).or_else(|| img.as_ref().map(palette));
            // RGBA plus approximately one third for smaller mip levels.
            let bytes = img.as_ref().map_or(0, |i| i.pixels.len() * 4 * 4 / 3);
            let texture = img.map(|i| ctx.load_texture("cover", i, options));
            self.cache.insert(
                key,
                Entry {
                    texture,
                    colors,
                    bytes,
                    last_used: Cell::new(self.frame),
                    expires: None,
                    limit,
                },
            );
            ctx.request_repaint();
        }
        let now = Instant::now();
        self.retire_idle(ctx, now);
        let prune = std::mem::take(&mut self.prune);
        self.trim(ctx, compact || prune, now);
        self.frame += 1;
    }

    fn retire_idle(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(workers) = &mut self.workers else {
            return;
        };
        if !self.loading.is_empty() {
            return;
        }
        if !self.island {
            let deadline = *workers.idle_until.get_or_insert(now + WORKER_IDLE);
            if now < deadline {
                // Re-arm the same deadline on intervening frames. A paused
                // application can sleep until this one wake-up.
                crate::rendering::after(ctx, deadline - now);
                return;
            }
        }
        // The island releases its single worker immediately. In every view
        // retain textures and colours and let get() restart the pool on demand.
        self.suspend();
    }

    fn trim(&mut self, ctx: &egui::Context, compact: bool, now: Instant) {
        self.has_offscreen = false;
        if compact {
            self.cache.retain(|_, e| {
                e.expires = None;
                e.last_used.get() == self.frame
            });
            if self.island && self.cache.capacity() > 8 {
                self.cache.shrink_to_fit();
            }
            return;
        }
        // Do not evict visible covers, even on very large displays. Otherwise
        // the same covers would be requested again on every repaint.
        let mut bytes = 0;
        let mut next: Option<Instant> = None;
        self.cache.retain(|_, e| {
            if e.last_used.get() == self.frame {
                e.expires = None;
            } else {
                let deadline = *e.expires.get_or_insert(now + OFFSCREEN_GRACE);
                if deadline <= now {
                    return false;
                }
                next = Some(next.map_or(deadline, |old| old.min(deadline)));
            }
            bytes += e.bytes;
            true
        });
        let before = self.cache.len();
        while self.cache.len() > MAX_ENTRIES || bytes > MAX_BYTES {
            let Some(oldest) = self
                .cache
                .iter()
                .filter(|(_, e)| e.last_used.get() != self.frame)
                .min_by_key(|(_, e)| e.last_used.get())
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(entry) = self.cache.remove(&oldest) {
                bytes -= entry.bytes;
            }
        }
        if before != self.cache.len() {
            // A size-based eviction may have removed the next deadline.
            next = self.cache.values().filter_map(|e| e.expires).min();
        }
        if let Some(deadline) = next {
            self.has_offscreen = true;
            crate::rendering::after(ctx, deadline - now);
        }
    }
}

#[cfg(test)]
#[path = "art_tests.rs"]
mod tests;

#[test]
fn game_defers_missing_covers_without_caching_failure() {
    let ctx = egui::Context::default();
    let key = Key::File("deferred-cover".into());
    let mut cache = Cache::default();
    cache.defer_covers(true);
    assert!(cache.get(key.clone(), &ctx, 48.).is_none());
    assert!(cache.loading.is_empty() && cache.workers.is_none() && cache.cache.is_empty());
    cache.defer_covers(false);
    cache.get(key.clone(), &ctx, 48.);
    assert!(cache.loading.contains_key(&key));
    cache.defer_covers(true);
    assert!(cache.loading.is_empty() && cache.workers.is_none());
}

#[test]
fn island_releases_queued_images_and_reuses_only_current_art() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let current = Key::File("current".into());
    let unused = Key::File("unused".into());
    // Inject two completed thumbnails without a network or disk dependency.
    let (send, _rx) = mpsc::sync_channel(2);
    let (tx, recv) = mpsc::sync_channel(2);
    let stopped = Arc::new(AtomicBool::new(false));
    cache.workers = Some(Workers {
        send,
        recv,
        stopped: stopped.clone(),
        idle_until: None,
    });
    for key in [&current, &unused] {
        let target = Arc::new(AtomicU32::new(SMALL));
        cache
            .loading
            .insert(key.clone(), (target.clone(), cache.frame));
        assert!(tx
            .send((
                key.clone(),
                target,
                Some((ColorImage::new([240, 240], egui::Color32::RED), SMALL))
            ))
            .is_ok());
    }
    cache.finish_frame(&ctx, false);
    let id = cache.get(current.clone(), &ctx, 48.).unwrap().id();
    let target = Arc::new(AtomicU32::new(LARGE));
    cache
        .loading
        .insert(unused.clone(), (target.clone(), cache.frame));
    assert!(tx
        .send((
            unused.clone(),
            target.clone(),
            Some((ColorImage::new([640, 640], egui::Color32::BLUE), LARGE))
        ))
        .is_ok());
    cache.set_island(true);
    assert!(stopped.load(Ordering::Acquire) && cache.loading.is_empty());
    assert!(tx.send((unused.clone(), target, None)).is_err());
    assert_eq!(cache.get(current.clone(), &ctx, 38.).unwrap().id(), id);
    cache.finish_frame(&ctx, true);
    assert_eq!(cache.cache.len(), 1);
    assert!(cache.workers.is_none());
    assert!(cache.colors(&unused).is_none());
    cache.set_island(false);
    assert_eq!(cache.get(current, &ctx, 48.).unwrap().id(), id);
}

#[test]
fn island_loader_sleeps_after_a_local_request_and_restore_uses_desktop_size() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    cache.set_island(true);
    let key = Key::File("missing-island-cover.mp3".into());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !cache.cache.contains_key(&key) {
        cache.get(key.clone(), &ctx, 38.);
        cache.finish_frame(&ctx, true);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(cache.workers.is_none() && cache.loading.is_empty());
    cache.set_island(false);
    assert!(!cache.cache.contains_key(&key));
    let (send, rx) = mpsc::sync_channel(1);
    let (_tx, recv) = mpsc::sync_channel(1);
    cache.workers = Some(Workers {
        send,
        recv,
        stopped: Default::default(),
        idle_until: None,
    });
    cache.get(key, &ctx, 220.);
    assert_eq!(rx.try_recv().unwrap().2.load(Ordering::Acquire), SMALL);
}

#[test]
fn eviction_respects_visibility_and_compact_mode() {
    let mut cache = Cache::default();
    let ctx = egui::Context::default();
    let now = Instant::now();
    cache.frame = 5;
    let key = |i: u64| Key::File(i.to_string().into());
    for i in 1..=5 {
        cache.cache.insert(
            key(i),
            Entry {
                texture: None,
                colors: None,
                bytes: MAX_BYTES / 3,
                last_used: Cell::new(i),
                expires: None,
                limit: SMALL,
            },
        );
    }
    cache.trim(&ctx, false, now);
    assert_eq!(cache.cache.len(), 3);
    assert!(cache.cache.contains_key(&key(3)));
    cache.trim(&ctx, true, now);
    assert_eq!(cache.cache.len(), 1);
    assert!(cache.cache.contains_key(&key(5)));
    cache.frame += 1;
    cache.trim(&ctx, true, now);
    assert!(cache.cache.is_empty());
}
#[test]
fn large_cover_addresses() {
    let saved = "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj";
    let urls = large_urls("abcdefghijk", Some(saved));
    assert_eq!(
        urls[0],
        "https://lh3.googleusercontent.com/abc=w640-h640-l90-rj"
    );
    assert!(urls.iter().all(|u| allowed(u)));
    assert!(large_urls("abcdefghijk", None)[0].ends_with("maxresdefault.jpg"));
}
#[test]
fn reject_non_image_origins() {
    assert!(allowed("https://i.ytimg.com/img"));
    assert!(!allowed("https://i.ytimg.com.example.org/img"));
    assert!(!allowed("http://localhost/"));
}
