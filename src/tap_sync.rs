// Manual word timing: the user taps Enter as each word is sung. Saved as Enhanced LRC.
use super::*;
use egui::{FontFamily, Ui};

/// Taps are usually a little late.
const REACTION: f32 = 0.08;

pub struct Session {
    pub id: usize,
    lines: Vec<String>,
    original: Vec<Lyric>,
    taps: Vec<Vec<f32>>,
    line: usize,
}

fn words_of(text: &str) -> Vec<String> {
    let plain: String = model::words(text, 0.0).iter().map(|p| p.1).collect();
    plain.split_whitespace().map(str::to_owned).collect()
}
impl Session {
    pub fn new(id: usize, lyrics: &[Lyric]) -> Option<Self> {
        let original: Vec<Lyric> = lyrics.to_vec();
        let lines: Vec<String> = original.iter().map(|l| l.text.clone()).collect();
        let taps = vec![vec![]; lines.len()];
        let mut s = Self {
            id,
            lines,
            original,
            taps,
            line: 0,
        };
        s.skip_empty();
        (s.line < s.lines.len()).then_some(s)
    }
    fn skip_empty(&mut self) {
        while self
            .lines
            .get(self.line)
            .is_some_and(|l| words_of(l).is_empty())
        {
            self.line += 1;
        }
    }
    pub fn tap(&mut self, at: f32) {
        let Some(text) = self.lines.get(self.line) else {
            return;
        };
        self.taps[self.line].push((at - REACTION).max(0.0));
        if self.taps[self.line].len() >= words_of(text).len() {
            self.line += 1;
            self.skip_empty();
        }
    }
    /// Remove the last tap and return its time.
    pub fn undo(&mut self) -> Option<f32> {
        if self.taps.get(self.line).is_none_or(Vec::is_empty) {
            self.line = (0..self.line.min(self.taps.len()))
                .rev()
                .find(|&i| !self.taps[i].is_empty())?;
        }
        self.taps[self.line].pop()
    }
    /// Fully tapped lines get word times; every other line stays as it was.
    pub fn to_lrc(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.original.iter().enumerate() {
            let words = words_of(&line.text);
            let taps = &self.taps[i];
            if !words.is_empty() && taps.len() == words.len() {
                out += &format!("[{}]", model::stamp(taps[0]));
                for (n, (word, t)) in words.iter().zip(taps).enumerate() {
                    let space = if n + 1 < words.len() { " " } else { "" };
                    out += &format!("<{}>{word}{space}", model::stamp(*t));
                }
            } else {
                match line.seconds {
                    Some(t) => out += &format!("[{}]{}", model::stamp(t), line.text),
                    // Untimed and untapped lines cannot be placed in a timed file.
                    None => continue,
                }
            }
            out.push('\n');
        }
        out
    }
    fn tapped(&self) -> usize {
        self.taps.iter().map(Vec::len).sum()
    }
}

impl App {
    pub(super) fn start_sync(&mut self, id: usize) {
        self.sync = Session::new(id, &self.lyrics);
        if self.sync.is_some() {
            self.lyrics_online.cancel();
            self.seek(0.0);
            if !self.playing() {
                self.toggle_play();
            }
        }
    }
    pub(super) fn save_sync(&mut self) {
        let Some(session) = self.sync.take() else {
            return;
        };
        if session.tapped() == 0 {
            return;
        }
        let Some(track) = self.library.tracks.get(session.id) else {
            return;
        };
        let text = session.to_lrc();
        let file = stream::real(&track.path).with_extension("lrc");
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if file.exists() {
            let _ = std::fs::copy(&file, file.with_extension("lrc.bak"));
        }
        match std::fs::write(&file, &text) {
            Ok(()) => self.status = "Sinkronisasi tersimpan.".into(),
            Err(e) => self.status = format!("Tidak bisa menyimpan lirik: {e}"),
        }
        if self.current == Some(session.id) {
            self.lyrics_online.cancel();
            self.lyrics.replace(model::parse_lyrics(&text));
        }
        self.library.offsets.remove(&session.id);
        self.save();
    }
    pub(super) fn sync_key(&mut self, undo: bool) {
        let position = self.position();
        let playing = self.playing();
        let Some(session) = &mut self.sync else {
            return;
        };
        if self.current != Some(session.id) {
            return;
        }
        if undo {
            if let Some(t) = session.undo() {
                self.seek((t - 2.).max(0.));
            }
        } else if playing {
            session.tap(position);
        }
    }
    pub(super) fn sync_view(&mut self, ui: &mut Ui) {
        use crate::keybinds::Action::{Play, Tap, Undo};
        let accent = self.accent();
        let Some(session) = &mut self.sync else {
            return;
        };
        let (mut save, mut cancel) = (false, false);
        let keys = &self.library.keybinds;
        ui.label(format!(
            "Tekan {} tepat saat tiap kata mulai dinyanyikan.",
            keys.key(Tap)
        ));
        let mut hint = format!("{} = ulangi kata terakhir", keys.key(Undo));
        if !keys.key(Play).is_empty() {
            hint.push_str(&format!(" · {} = jeda", keys.key(Play)));
        }
        ui.label(hint);
        ui.horizontal(|ui| {
            save = ui.button("Simpan").clicked();
            cancel = ui.button("Batal").clicked();
        });
        ui.add_space(30.);
        let font = |size| FontId::new(size, FontFamily::Name(fonts::LYRIC.into()));
        if session.line >= session.lines.len() {
            ui.label(RichText::new("Semua baris selesai. Tekan Simpan.").font(font(22.)));
        }
        let first = session.line.saturating_sub(1);
        for i in first..(session.line + 3).min(session.lines.len()) {
            ui.horizontal_wrapped(|ui| {
                let done = session.taps[i].len();
                for (n, word) in words_of(&session.lines[i]).into_iter().enumerate() {
                    let mut text = RichText::new(word).font(font(28.));
                    text = if n < done {
                        text.color(accent)
                    } else if i == session.line && n == done {
                        text.color(ui.visuals().strong_text_color()).underline()
                    } else if i == session.line {
                        text.color(ui.visuals().text_color().gamma_multiply(0.7))
                    } else {
                        text.color(ui.visuals().text_color().gamma_multiply(0.3))
                    };
                    ui.label(text);
                }
            });
            ui.add_space(14.);
        }
        if save {
            self.save_sync();
        } else if cancel {
            self.sync = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taps_become_word_times() {
        let lyrics = model::parse_lyrics("[00:01.00]satu dua\n[00:05.00]tiga empat");
        let mut s = Session::new(0, &lyrics).unwrap();
        s.tap(1.58);
        s.tap(3.08);
        s.tap(5.0);
        assert!(s.undo().is_some());
        let lrc = s.to_lrc();
        assert_eq!(
            lrc,
            "[00:01.50]<00:01.50>satu <00:03.00>dua\n[00:05.00]tiga empat\n"
        );
        let parsed = model::parse_lyrics(&lrc);
        assert_eq!(model::words(&parsed[0].text, 1.5).len(), 2);
    }
}
