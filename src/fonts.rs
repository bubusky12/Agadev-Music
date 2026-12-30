mod subset;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, OnceLock},
};
use ttf_parser::{cmap, RawFace, Tag};

pub const LYRIC: &str = "lyric";

// Preserve the original fallback order, including Japanese shapes for shared Han.
const SYSTEM: &[(&str, &[&str])] = &[
    ("japanese", &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]),
    ("chinese", &["msyh.ttc", "simsun.ttc"]),
    ("korean", &["malgun.ttf", "gulim.ttc"]),
    ("thai", &["LeelawUI.ttf", "tahoma.ttf"]),
    ("noto", &["opentype/noto/NotoSansCJK-Regular.ttc"]),
];

struct SystemFont {
    name: &'static str,
    path: PathBuf,
    cmap: Vec<u8>,
    tables: Vec<ttf_parser::TableRecord>,
    // egui 0.31 copies owned font data for each scale. Share one immutable copy.
    bytes: OnceLock<Option<Vec<u8>>>,
}

impl SystemFont {
    // Read just the directory and character map, without loading the outlines.
    fn open(name: &'static str, path: PathBuf) -> Option<Self> {
        let mut file = File::open(&path).ok()?;
        let mut header = Vec::new();
        (&mut file).take(16 * 1024).read_to_end(&mut header).ok()?;
        // Some collections put their first face directory further into the file.
        if RawFace::parse(&header, 0).is_err() {
            file.read_to_end(&mut header).ok()?;
        }
        let tables = RawFace::parse(&header, 0)
            .ok()?
            .table_records
            .into_iter()
            .collect::<Vec<_>>();
        let record = tables.iter().find(|t| t.tag == Tag::from_bytes(b"cmap"))?;
        file.seek(SeekFrom::Start(record.offset.into())).ok()?;
        let mut cmap = Vec::new();
        file.take(record.length.into())
            .read_to_end(&mut cmap)
            .ok()?;
        cmap::Table::parse(&cmap)?;
        Some(Self {
            name,
            path,
            cmap,
            tables,
            bytes: OnceLock::new(),
        })
    }

    fn glyph(&self, c: char) -> Option<u16> {
        cmap::Table::parse(&self.cmap)?
            .subtables
            .into_iter()
            .filter(|t| t.is_unicode())
            .find_map(|t| t.glyph_index(c as u32))
            .map(|id| id.0)
    }

    fn load(&'static self) -> Option<&'static [u8]> {
        self.bytes
            .get_or_init(|| {
                let bytes = std::fs::read(&self.path).ok()?;
                ttf_parser::Face::parse(&bytes, 0).ok()?;
                Some(bytes)
            })
            .as_deref()
    }
}

fn system_fonts() -> &'static [SystemFont] {
    static FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let dir = if cfg!(windows) {
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts")
        } else {
            "/usr/share/fonts".into()
        };
        SYSTEM
            .iter()
            .filter_map(|(name, files)| {
                files
                    .iter()
                    .find_map(|f| SystemFont::open(name, dir.join(f)))
            })
            .collect()
    })
}

#[derive(Default)]
pub struct Fallbacks {
    active: HashMap<&'static str, Arc<FontData>>,
    subsets: HashMap<&'static str, subset::Subset>,
    checked: HashSet<char>,
    pending: Vec<char>,
    layers: Vec<egui::LayerId>,
}

impl Fallbacks {
    pub fn needs_trim(&self) -> bool {
        self.checked.len() > 512
    }

    pub fn release_unused(&mut self, ctx: &egui::Context) {
        let had_subsets = !self.active.is_empty();
        // Clear the lookup history together with the subsets. Text that
        // reappears in the island or after Restore will request its glyphs.
        *self = Self::default();
        if had_subsets {
            self.install(ctx);
        }
    }

    pub fn install(&self, ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            LYRIC.into(),
            Arc::new(FontData::from_static(include_bytes!(
                "../assets/Inter-ExtraBold.ttf"
            ))),
        );
        let mut lyric = vec![LYRIC.to_string()];
        lyric.extend(fonts.families[&FontFamily::Proportional].clone());
        fonts.families.insert(FontFamily::Name(LYRIC.into()), lyric);
        if !self.active.is_empty() {
            for font in system_fonts() {
                if let Some(data) = self.active.get(font.name) {
                    fonts.font_data.insert(font.name.into(), data.clone());
                    for family in fonts.families.values_mut() {
                        family.push(font.name.into());
                    }
                }
            }
        }
        ctx.set_fonts(fonts);
    }

    pub fn observe(&mut self, text: &str) {
        if !text.is_ascii() {
            for c in text.chars() {
                if !c.is_ascii() && self.checked.insert(c) {
                    self.pending.push(c);
                }
            }
        }
    }

    fn observe_shape(&mut self, shape: &egui::Shape) {
        match shape {
            egui::Shape::Text(t) => self.observe(t.galley.text()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    self.observe_shape(shape);
                }
            }
            _ => {}
        }
    }

    // Inspect text submitted for painting, including popups, lyrics and the island.
    // A large library or unseen search results must not pull every font into RAM.
    pub fn update(&mut self, ctx: &egui::Context) {
        let mut layers = std::mem::take(&mut self.layers);
        layers.clear();
        ctx.memory(|m| layers.extend(m.layer_ids()));
        ctx.graphics(|g| {
            for &layer in &layers {
                if let Some(list) = g.get(layer) {
                    for entry in list.all_entries() {
                        self.observe_shape(&entry.shape);
                    }
                }
            }
        });
        self.layers = layers;
        if self.pending.is_empty() {
            return;
        }
        let id = egui::FontId::proportional(15.);
        let mut changed = HashSet::new();
        for c in self.pending.drain(..) {
            if ctx.fonts(|f| f.has_glyph(&id, c)) {
                continue;
            }
            for font in system_fonts() {
                if let Some(glyph) = font.glyph(c) {
                    self.subsets.entry(font.name).or_default().add(c, glyph);
                    changed.insert(font.name);
                    break;
                }
            }
        }
        if !changed.is_empty() {
            for font in system_fonts().iter().filter(|f| changed.contains(f.name)) {
                let data = self
                    .subsets
                    .get_mut(font.name)
                    .and_then(|s| s.build(font))
                    .or_else(|| font.load().map(FontData::from_static));
                if let Some(data) = data {
                    self.active.insert(font.name, Arc::new(data));
                }
            }
            self.install(ctx);
            ctx.request_discard("new system glyphs");
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drawn_text_loads_fallbacks() {
        let ctx = egui::Context::default();
        let mut fonts = Fallbacks::default();
        fonts.install(&ctx);
        let draw = |text: &str, fonts: &mut Fallbacks| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label(text);
                });
                fonts.update(ctx);
            });
        };
        draw("Musik favorit · Café", &mut fonts);
        assert!(fonts.active.is_empty());
        let sample = "さくらの詩サクラノウタ我们爱音乐한글ไทย";
        draw(sample, &mut fonts);
        draw("明日", &mut fonts);
        fonts.install(&ctx);
        draw("Music", &mut fonts);
        for family in [FontFamily::Proportional, FontFamily::Name(LYRIC.into())] {
            let id = egui::FontId::new(14.0, family);
            for c in sample
                .chars()
                .chain("明日".chars())
                .filter(|&c| system_fonts().iter().any(|f| f.glyph(c).is_some()))
            {
                assert!(ctx.fonts(|f| f.has_glyph(&id, c)), "missing {c}");
            }
        }
    }

    #[test]
    fn windows_subsets_preserve_outlines_and_metrics() {
        for font in system_fonts() {
            let path = font.path.file_name().unwrap().to_string_lossy();
            if !matches!(
                path.as_ref(),
                "YuGothM.ttc" | "msyh.ttc" | "malgun.ttf" | "LeelawUI.ttf"
            ) {
                continue;
            }
            let mut subset = subset::Subset::default();
            let sample = "東京あいうえおカタカナ我们爱音乐한글한국어ไทยé";
            for c in sample.chars() {
                if let Some(id) = font.glyph(c) {
                    subset.add(c, id);
                }
            }
            let data = subset.build(font).unwrap();
            let original = std::fs::read(&font.path).unwrap();
            assert!(data.font.len() < original.len());
            let full = ttf_parser::Face::parse(&original, 0).unwrap();
            let small = ttf_parser::Face::parse(&data.font, 0).unwrap();
            assert_eq!(small.glyph_index('A'), None);
            for c in sample.chars() {
                if let Some(id) = full.glyph_index(c) {
                    assert_eq!(small.glyph_index(c), Some(id), "{path} {c}");
                    assert_eq!(small.glyph_hor_advance(id), full.glyph_hor_advance(id));
                    assert_eq!(
                        small.glyph_bounding_box(id),
                        full.glyph_bounding_box(id),
                        "{path} {c}"
                    );
                }
            }
        }
    }
}
