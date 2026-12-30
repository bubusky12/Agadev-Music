//! Generate readings from display text only. The input lyrics, time codes,
//! manual sync editor and disk cache always keep the original text.
use super::*;
use egui::Ui;
use mecab_rs::{Dictionary, NodeKind, Tagger};
use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Mode {
    #[default]
    Original,
    Latin,
    Both,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
enum Han {
    #[default]
    Auto,
    Japanese,
    Mandarin,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Options {
    mode: Mode,
    han: Han,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key(Option<usize>, u64, Han);

#[derive(Default)]
struct Readings {
    lines: Vec<Option<String>>,
    missing_dictionary: bool,
}

#[derive(Default)]
pub(crate) struct State {
    key: Option<Key>,
    result: Readings,
    pending: Option<(Key, mpsc::Receiver<Readings>)>,
}

fn kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー' | 'ｦ'..='ﾟ' | '゙' | '゚')
}
fn han(c: char) -> bool {
    matches!(c,'㐀'..='䶿' | '一'..='鿿' | '豈'..='﫿' | '々')
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Script {
    Korean,
    Japanese,
    Mandarin,
    Other,
}

fn script(c: char, japanese: bool) -> Script {
    if ('가'..='힣').contains(&c) {
        Script::Korean
    } else if kana(c) || (japanese && han(c)) {
        Script::Japanese
    } else if han(c) {
        Script::Mandarin
    } else {
        Script::Other
    }
}

// IPADIC's last field contains pronunciation, including particle readings.
// Keep unrecognized words visible instead of dropping characters.
fn japanese_word(text: &str, tagger: Option<&mut Tagger<&Dictionary>>) -> String {
    let Some(nodes) = tagger.and_then(|t| t.parse(text).ok()) else {
        return yomikata_core::kana_to_romaji(text);
    };
    let mut out = String::new();
    for node in nodes {
        if matches!(node.kind(), NodeKind::Bos | NodeKind::Eos) {
            continue;
        }
        let feature = node.feature().to_string();
        let pronunciation = feature
            .split(',')
            .nth(8)
            .filter(|v| !v.is_empty() && *v != "*")
            .unwrap_or(node.surface());
        if !out.is_empty() && !feature.starts_with("助動詞,") && !feature.starts_with("名詞,接尾,")
        {
            out.push(' ');
        }
        out.push_str(&yomikata_core::kana_to_romaji(pronunciation));
    }
    if out.is_empty() {
        text.to_owned()
    } else {
        out
    }
}

fn convert(
    text: &str,
    japanese: bool,
    mut tagger: Option<&mut Tagger<&Dictionary>>,
) -> Option<String> {
    if text.len() > 8192 || text.is_ascii() {
        return None;
    }
    let mut out = String::new();
    let mut iter = text.char_indices().peekable();
    let mut previous = Script::Other;
    while let Some((start, c)) = iter.next() {
        let kind = script(c, japanese);
        while iter
            .peek()
            .is_some_and(|&(_, c)| script(c, japanese) == kind)
        {
            iter.next();
        }
        let end = iter.peek().map_or(text.len(), |&(i, _)| i);
        let part = &text[start..end];
        if (previous != Script::Other || kind != Script::Other)
            && out.ends_with(char::is_alphanumeric)
            && c.is_alphanumeric()
        {
            out.push(' ');
        }
        match kind {
            Script::Korean => match stdkit_hangul::romanize(part) {
                Ok(latin) => out.push_str(&latin),
                Err(_) => out.push_str(part),
            },
            Script::Mandarin => {
                for (i, c) in part.chars().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    match c.to_pinyin() {
                        Some(py) => out.push_str(py.plain()),
                        None => out.push(c),
                    }
                }
            }
            Script::Japanese => out.push_str(&japanese_word(part, tagger.as_deref_mut())),
            Script::Other => out.push_str(part),
        }
        previous = kind;
    }
    (!out.trim().is_empty() && out != text).then_some(out)
}

fn generate(text: Vec<String>, preference: Han, cache: Option<PathBuf>) -> Readings {
    // Decide for the full song, so a Japanese line consisting only of kanji
    // doesn't unexpectedly become pinyin. Allow an override for mixed scripts.
    let japanese = match preference {
        Han::Auto => text.iter().any(|line| line.chars().any(kana)),
        Han::Japanese => true,
        Han::Mandarin => false,
    };
    let needs_dict = japanese && text.iter().any(|line| line.chars().any(han));
    let dict = if needs_dict {
        cache.and_then(|d| mecab_rs::bundled::IPADIC.open_in(&d).ok())
    } else {
        None
    };
    let mut tagger = dict.as_ref().map(Tagger::new);
    let lines = text
        .iter()
        .map(|s| convert(s, japanese, tagger.as_mut()))
        .collect();
    Readings {
        lines,
        missing_dictionary: needs_dict && dict.is_none(),
    }
}

impl App {
    pub(super) fn prepare_readings(&mut self, ctx: &egui::Context) {
        let prefs = self.library.romanized;
        if prefs.mode == Mode::Original || self.lyrics.is_empty() {
            self.romanized = State::default();
            return;
        }
        // Refetches and manual edits may change lines under the very same ID.
        let key = Key(self.current, self.lyrics.revision(), prefs.han);
        let state = &mut self.romanized;
        if state.key == Some(key) {
            return;
        }
        state.result = Readings::default();
        state.key = None;
        if let Some((requested, rx)) = &state.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    rendering::after(ctx, Duration::from_millis(350));
                    return;
                }
                result if *requested == key => {
                    state.result = result.unwrap_or_default();
                    state.key = Some(key);
                    state.pending = None;
                    self.lyric_scroll = Default::default();
                    return;
                }
                _ => state.pending = None,
            }
        }
        if !self
            .lyrics
            .iter()
            .any(|l| l.text.chars().any(|c| script(c, false) != Script::Other))
        {
            state.key = Some(key);
            return;
        }
        let text = (0..self.lyrics.len())
            .map(|i| self.lyrics.text(i).to_owned())
            .collect();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        // The dictionary ships in the EXE. Only this worker opens it, then
        // releases it when the current song's readings are ready.
        let cache = directories::ProjectDirs::from("org", "Nocturne", "NocturneRS")
            .map(|p| p.cache_dir().join("pronunciation"));
        if std::thread::Builder::new()
            .name("lyric-readings".into())
            .spawn(move || {
                let _ = tx.send(generate(text, prefs.han, cache));
                context.request_repaint();
            })
            .is_ok()
        {
            state.pending = Some((key, rx));
            rendering::after(ctx, Duration::from_millis(350));
        } else {
            state.key = Some(key);
        }
    }

    /// The Island has room for just one row. Prefer Latin in both enabled modes.
    pub(super) fn lyric_text(&self, i: usize, single: bool) -> (&str, Option<&str>) {
        let reading = self
            .romanized
            .result
            .lines
            .get(i)
            .and_then(Option::as_deref);
        if self.library.romanized.mode != Mode::Original {
            if let Some(text) = reading {
                if single || self.library.romanized.mode == Mode::Latin {
                    return (text, None);
                }
                return (self.lyrics.text(i), Some(text));
            }
        }
        (self.lyrics.text(i), None)
    }

    pub(super) fn reading_controls(&mut self, ui: &mut Ui) {
        let opts = &mut self.library.romanized;
        let old = *opts;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut opts.mode, Mode::Original, "Asli");
            ui.selectable_value(&mut opts.mode, Mode::Latin, "Latin");
            ui.selectable_value(&mut opts.mode, Mode::Both, "Asli + Latin");
            if opts.mode != Mode::Original {
                egui::ComboBox::from_id_salt("han-reading")
                    .width(115.)
                    .selected_text(match opts.han {
                        Han::Auto => "Otomatis",
                        Han::Mandarin => "Mandarin",
                        Han::Japanese => "Jepang",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut opts.han, Han::Auto, "Otomatis");
                        ui.selectable_value(&mut opts.han, Han::Japanese, "Jepang");
                        ui.selectable_value(&mut opts.han, Han::Mandarin, "Mandarin");
                    })
                    .response
                    .on_hover_text(
                        "Cara membaca karakter Han. Hangul tetap dibaca dalam bahasa Korea.",
                    );
            }
        });
        if old != *opts {
            self.lyric_scroll = Default::default();
            self.romanized.key = None;
            self.romanized.result = Readings::default();
            self.save();
        }
    }

    pub(super) fn romanized_settings(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Romanized Lyrics").size(18.).strong());
        self.reading_controls(ui);
        ui.weak("Cara baca Latin untuk Jepang, Korea, dan Mandarin diproses di perangkat ini. Jika bacaan kanji keliru, pilih bahasanya. Dynamic Island menampilkan satu baris Latin saat aktif.");
    }

    pub(super) fn lyric_options(&mut self, ui: &mut Ui) {
        self.reading_controls(ui);
        self.prepare_readings(ui.ctx());
        if self.romanized.pending.is_some() {
            ui.weak("Menyiapkan cara baca…");
        } else if self.romanized.result.missing_dictionary {
            ui.weak("Kamus Jepang tidak tersedia. Kanji tetap ditampilkan dalam tulisan asli.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_pinyin_kana_and_mixed_punctuation() {
        assert_eq!(
            convert("안녕하세요!", false, None).as_deref(),
            Some("annyeonghaseyo!")
        );
        assert_eq!(
            convert("hi你好，OK", false, None).as_deref(),
            Some("hi ni hao，OK")
        );
        assert_eq!(convert("ちょっと", true, None).as_deref(), Some("chotto"));
        assert_eq!(convert("Café, pukul 10. ♪", false, None), None);
        let result = generate(vec!["コーヒー".into(), "東京".into()], Han::Auto, None);
        assert!(result.missing_dictionary);
        assert!(result.lines[1].is_none());
        let result = generate(vec!["コーヒー".into(), "你好".into()], Han::Mandarin, None);
        assert_eq!(result.lines[1].as_deref(), Some("ni hao"));
    }

    #[test]
    fn bundled_japanese_dictionary_reads_kanji_and_keeps_other_words() {
        let cache = std::env::temp_dir().join(format!(
            "agadev-reading-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let readings = generate(
            vec!["猫です".into(), "猫".into(), "ABC 猫!".into()],
            Han::Auto,
            Some(cache.clone()),
        );
        std::fs::remove_dir_all(cache).unwrap();
        assert!(!readings.missing_dictionary);
        assert_eq!(readings.lines[0].as_deref(), Some("nekodesu"));
        assert_eq!(readings.lines[1].as_deref(), Some("neko"));
        assert_eq!(readings.lines[2].as_deref(), Some("ABC neko!"));
    }

    #[test]
    fn dual_mode_preserves_cues_and_ignores_stale_worker_after_refetch() {
        let mut app = App::from_library(serde_json::from_str("{}").unwrap(), false, String::new());
        assert_eq!(app.library.romanized.mode, Mode::Original);
        app.current = Some(0);
        app.lyrics.replace(model::parse_lyrics("[00:01.00]你好"));
        let ctx = egui::Context::default();
        app.theme(&ctx);
        app.prepare_readings(&ctx);
        assert!(app.romanized.pending.is_none());
        app.library.romanized.mode = Mode::Both;
        app.prepare_readings(&ctx);
        assert!(app.romanized.pending.is_some());
        app.lyrics.replace(model::parse_lyrics(
            "[00:01.00]<00:01.00>한<00:02.00>국\n[00:03.00]abc",
        ));
        let original = app.lyrics.to_vec();
        let start = Instant::now();
        loop {
            app.prepare_readings(&ctx);
            if app.romanized.pending.is_none() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.lyric_text(0, false), ("한국", Some("hanguk")));
        assert_eq!(app.lyric_text(1, false), ("abc", None));
        assert_eq!(app.lyric_text(0, true), ("hanguk", None));
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.karaoke(ui, 0, 1.);
            });
        });
        for label in ["한국", "hanguk"] {
            assert!(output.shapes.iter().any(|s|matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==label && t.override_text_color==Some(Color32::WHITE))));
        }
        app.library.romanized.mode = Mode::Latin;
        assert_eq!(app.lyric_text(0, false), ("hanguk", None));
        assert_eq!(app.active_lyric(2.9), Some(0));
        assert_eq!(app.active_lyric(3.), Some(1));
        assert_eq!(&*app.lyrics, original.as_slice());
        let lib: Library =
            serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
        assert_eq!(lib.romanized.mode, Mode::Latin);
    }
}
