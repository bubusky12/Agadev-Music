// A catalog entry plays the user's own matching file first, otherwise it streams.
use super::*;
use egui::{Button, ScrollArea, TextEdit};
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
};

pub struct Picker {
    item: Item,
    search: String,
    error: String,
    choices: Vec<usize>,
    indexed: Option<usize>,
}

impl Picker {
    fn update_choices(&mut self, app: &App, changed: bool) {
        let tracks = &app.library.tracks;
        if !changed && self.indexed == Some(tracks.len()) {
            return;
        }
        let mut matches = app.library_index.matcher(tracks, &self.search);
        let target = normalized(&self.item.title);
        let mut preferred = Vec::new();
        let mut other = Vec::new();
        for (i, t) in tracks.iter().enumerate() {
            if stream::id_ref(&t.path).is_none() && matches(i) {
                if normalized(&t.title).contains(&target) {
                    preferred.push(i);
                } else {
                    other.push(i);
                }
            }
        }
        preferred.extend(other);
        self.choices = preferred;
        self.indexed = Some(tracks.len());
    }
}

pub(super) fn normalized(s: &str) -> String {
    s.split(|ch: char| !ch.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
// Emit exactly the spellings accepted for a local file, both when indexing
// and when verifying a hash hit. Untagged files only match the split title.
fn local_names(t: &Track, mut visit: impl FnMut(&str, &str)) {
    let artist = normalized(&t.artist);
    if !artist.is_empty() && artist != "unknown artist" {
        let title = normalized(&t.title);
        visit(&artist, &title);
        visit(&artist, &format!("{artist} {title}"));
    } else if let Some((a, b)) = t.title.split_once(" - ") {
        let a = normalized(a);
        if !a.is_empty() {
            visit(&a, &normalized(b));
        }
    }
}

fn name_key(artist: &str, title: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    (artist, title).hash(&mut hash);
    hash.finish()
}

// Store only hash/track pairs. An all-stream library allocates no entries.
#[derive(Default)]
struct Entries {
    scanned: usize,
    names: Vec<(u64, usize)>,
}

#[derive(Default)]
pub(super) struct LocalIndex(RefCell<Entries>);

impl LocalIndex {
    pub(super) fn invalidate(&mut self) {
        *self.0.get_mut() = Entries::default();
    }

    fn find(&self, tracks: &[Track], item: &Item) -> Option<usize> {
        let mut entries = self.0.borrow_mut();
        if entries.scanned > tracks.len() {
            *entries = Entries::default();
        }
        // Catalog playback can append many streamed tracks in one pass.
        // Scan just the tail and leave the sorted local names alone.
        let before = entries.names.len();
        for (id, track) in tracks.iter().enumerate().skip(entries.scanned) {
            if stream::id_ref(&track.path).is_none() {
                local_names(track, |by, title| {
                    entries.names.push((name_key(by, title), id));
                });
            }
        }
        entries.scanned = tracks.len();
        if entries.names.len() != before {
            entries.names.sort_unstable();
            entries.names.dedup();
        }
        if entries.names.is_empty() {
            return None;
        }
        let title = normalized(&item.title);
        if title.is_empty() {
            return None;
        }
        let artist = normalized(artist_of(item));
        let key = name_key(&artist, &title);
        let start = entries.names.partition_point(|&(k, _)| k < key);
        let mut found = None;
        for &(k, id) in &entries.names[start..] {
            if k != key {
                break;
            }
            // Hashes only narrow the candidates. Recheck text and file
            // availability so a collision or unplugged drive can't win.
            let track = &tracks[id];
            let mut matches = false;
            local_names(track, |a, t| matches |= a == artist && t == title);
            if !matches || !track.path.is_file() {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(id);
        }
        found
    }
}

pub(super) fn artist_of(t: &Item) -> &str {
    let mut byline = t.subtitle.split('•').map(str::trim);
    let first = byline.next().unwrap_or_default();
    if matches!(first, "Song" | "Video") {
        byline.next().unwrap_or_default()
    } else {
        first
    }
}
impl App {
    pub(super) fn local_match(&self, t: &Item) -> Option<usize> {
        if !t.song() {
            return None;
        }
        if let Some(&id) = self.library.links.get(&t.id) {
            return self.library.tracks.get(id)?.path.is_file().then_some(id);
        }
        self.local_index.find(&self.library.tracks, t)
    }
    pub(super) fn choose_source(&mut self, t: &Item, error: String) {
        self.picker = Some(Picker {
            item: t.clone(),
            search: String::new(),
            error,
            choices: Vec::new(),
            indexed: None,
        });
    }
    // Resolve only this song. Starting a catalog track would replace the queue
    // with the entire shelf and interrupt playback.
    pub(super) fn catalog_track(&mut self, item: &Item) -> Option<usize> {
        self.local_match(item)
            .or_else(|| self.online_track(item, artist_of(item)))
    }
    pub(super) fn play_catalog(&mut self, t: &Item) {
        if !t.song() {
            return;
        }
        let mut error = String::new();
        if let Some(id) = self.catalog_track(t) {
            if self.start_catalog_track(t, id) {
                return;
            }
            error = self.status.clone();
        } else if self.library.links.contains_key(&t.id) {
            error = "File sebelumnya tidak ditemukan. Pilih ulang file audio.".into();
        }
        self.choose_source(t, error);
    }
    fn start_catalog_track(&mut self, item: &Item, id: usize) -> bool {
        self.replace_list(id, self.shuffle, |app| app.catalog_order(item, id))
    }
    fn file_for_item(&mut self, path: PathBuf) -> Result<usize, String> {
        let t = Track::read(path)?;
        if let Some(i) = self.library.tracks.iter().position(|s| s.path == t.path) {
            return Ok(i);
        }
        let i = self.library.tracks.len();
        self.library.tracks.push(t);
        Ok(i)
    }
    fn link_and_start(&mut self, item: &Item, id: usize) -> Result<(), String> {
        if !self.start_catalog_track(item, id) {
            return Err(self.status.clone());
        }
        self.library.links.insert(item.id.clone(), id);
        if !self.saving {
            self.status = "Tautan tersimpan hanya selama sesi ini.".into()
        }
        self.save();
        Ok(())
    }
    pub(super) fn picker_ui(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        let mut close = false;
        let mut selected = None;
        let old_len = self.library.tracks.len();
        let result=egui::Modal::new(egui::Id::new("pick-user-audio"))
            .frame(Frame::new().corner_radius(16).inner_margin(Margin::same(22)).fill(ctx.style().visuals.panel_fill))
            .show(ctx,|ui|{
                ui.set_width(445.);
                ui.horizontal(|ui|{
                    ui.heading("Putar di Agadev Music");
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.button("Tutup").clicked(){close=true}
                    });
                });
                ui.add_space(3.);
                ui.label(RichText::new(&picker.item.title).strong().size(19.));
                ui.weak(&picker.item.subtitle);
                ui.separator();
                ui.label("Pilih file audio milikmu untuk memutarnya di Agadev Music. File yang berhasil diputar akan ditautkan ke lagu ini.");
                if !picker.error.is_empty(){ui.colored_label(ui.visuals().error_fg_color,&picker.error);}
                if ui.add_sized([ui.available_width(),37.],Button::new(RichText::new("Pilih file dan putar").strong().color(Color32::BLACK)).fill(self.accent())).clicked(){
                    if let Some(path)=rfd::FileDialog::new().add_filter("Audio",&["mp3","flac","wav","ogg","m4a","aac","mp4","aiff","alac"]).pick_file(){
                        match self.file_for_item(path){Ok(i)=>selected=Some(i),Err(e)=>picker.error=e}
                    }
                }
                if !self.library.tracks.is_empty(){
                    ui.add_space(5.);
                    ui.label("Atau pilih dari koleksi");
                    let changed = ui.add(TextEdit::singleline(&mut picker.search).hint_text("Cari judul, artis, atau album").desired_width(f32::INFINITY)).changed();
                    picker.update_choices(self, changed);
                    if picker.choices.is_empty(){ui.weak("Tidak ada file yang cocok.");}
                    ScrollArea::vertical().id_salt("choose-file-list").max_height(150.).show_rows(ui,29.,picker.choices.len(),|ui,range|{
                        for &i in &picker.choices[range] {
                            let t=&self.library.tracks[i];
                            if ui.add_sized([ui.available_width(),29.],Button::new(format!("{}  ·  {}",t.title,t.artist)).truncate()).on_hover_text(t.path.display().to_string()).clicked(){selected=Some(i)}
                        }
                    });
                }
                if self.library.links.contains_key(&picker.item.id)&&ui.small_button("Lepas tautan file").clicked(){
                    self.library.links.remove(&picker.item.id);self.save();close=true;
                }
                ui.separator();
                if let Some(url)=picker.item.url(){
                    if !self.library.offline && ui.link("Buka YouTube Music di browser").clicked(){
                        ctx.open_url(egui::OpenUrl::new_tab(url));close=true
                    }
                }
            });
        if let Some(id) = selected {
            match self.link_and_start(&picker.item, id) {
                Ok(()) => close = true,
                Err(e) => {
                    picker.error = e;
                    self.library.tracks.truncate(old_len);
                    self.local_index.invalidate();
                    self.library_index = Default::default();
                }
            }
        }
        if !close && !result.should_close() {
            self.picker = Some(picker)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Item {
        Item {
            id: "abcdefghijk".into(),
            kind: Kind::Song,
            title: "Track A".into(),
            subtitle: "Singer • Album".into(),
            image: String::new(),
            shelf: String::new(),
        }
    }
    fn local(title: &str, artist: &str) -> Track {
        Track {
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            title: title.into(),
            artist: artist.into(),
            seconds: 0.,
            album: String::new(),
        }
    }
    fn app() -> App {
        let mut a = App::from_library(Library::default(), false, String::new());
        a.first = false;
        a
    }
    #[test]
    fn enqueue_keeps_current_waiting_shuffle_and_history() {
        let mut a = app();
        a.library.tracks.push(local("Other", "Singer"));
        a.current = Some(0);
        a.waiting = Some(0);
        a.queue = vec![0, 0];
        a.cursor = 1;
        a.shuffle = true;
        a.before_shuffle = Some(a.queue.clone());
        let mut video = row();
        video.kind = Kind::Video;
        let id = a.catalog_track(&video).unwrap();
        a.enqueue(id);
        assert_eq!((a.current, a.waiting, a.cursor), (Some(0), Some(0), 1));
        assert!(a.shuffle && a.before_shuffle.is_none());
        assert_eq!(a.queue, [0, 0, 1]);
        assert!(a.library.video_kinds[&video.id]);
        assert_eq!(a.library.tracks[1].artist, "Singer");
        assert!(a.library.history.is_empty() && a.downloads.is_empty() && a.audio.is_none());
        a.toggle_shuffle();
        assert_eq!(a.queue, [0, 0, 1]);
    }
    #[test]
    fn queue_prefers_linked_file_and_preserves_idle_queue() {
        let mut a = app();
        a.library.tracks.push(local("Linked", "Someone else"));
        a.library.links.insert(row().id, 0);
        let id = a.catalog_track(&row()).unwrap();
        a.enqueue(id);
        a.library.offline = true;
        let id = a.catalog_track(&row()).unwrap();
        a.enqueue(id);
        a.library.links.clear();
        assert!(a.catalog_track(&row()).is_none());
        a.library.offline = false;
        assert!(a
            .catalog_track(&Item {
                kind: Kind::Album,
                ..row()
            })
            .is_none());
        assert_eq!(a.library.tracks.len(), 1);
        assert_eq!(a.queue, [0, 0]);
        assert!(a.current.is_none() && a.picker.is_none());
        let restored = App::from_library(a.library, false, String::new());
        assert_eq!(restored.queue, [0, 0]);
        assert!(restored.current.is_none());
    }
    #[test]
    fn catalog_without_audio_does_not_launch_browser() {
        let mut a = app();
        a.library.offline = true;
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            a.play_catalog(&row());
            a.picker_ui(ctx);
        });
        assert!(a.picker.is_some());
        assert!(!output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
        assert!(a.audio.is_none());
    }
    #[test]
    fn match_untagged_and_ambiguous() {
        let mut a = app();
        a.library
            .tracks
            .push(local("Singer - Track A", "Unknown artist"));
        assert_eq!(a.local_match(&row()), Some(0));
        let mut album_match = row();
        album_match.subtitle = "Different Singer • Singer".into();
        assert_eq!(a.local_match(&album_match), None);
        a.library.tracks.push(local("TRACK A", "Singer"));
        assert_eq!(a.local_match(&row()), None);
        a.library.tracks[0].path = "not-an-existing-file.wav".into();
        assert_eq!(a.local_match(&row()), Some(1));
        a.library.links.insert(row().id, 1);
        assert_eq!(a.local_match(&row()), Some(1));
    }
    #[test]
    fn local_index_skips_streams_and_tracks_append_and_rollback() {
        let mut a = app();
        let mut streamed = local("Track A", "Singer");
        streamed.path = stream::path_for(&row().id).unwrap();
        a.library.tracks.extend(vec![streamed; 256]);
        assert_eq!(a.local_match(&row()), None);
        assert_eq!(a.local_index.0.borrow().scanned, 256);
        assert_eq!(a.local_index.0.borrow().names.capacity(), 0);
        a.library.tracks.push(local("Track A", "Singer"));
        assert_eq!(a.local_match(&row()), Some(256));
        a.library.tracks.truncate(1);
        assert_eq!(a.local_match(&row()), None);
        a.library.tracks.push(local("Different", "Singer"));
        assert_eq!(a.local_match(&row()), None);
        // A failed picker may roll back and immediately reuse a track ID.
        a.library.tracks.truncate(1);
        a.local_index.invalidate();
        a.library.tracks.push(local("Track A", "Singer"));
        assert_eq!(a.local_match(&row()), Some(1));
    }
    #[test]
    fn local_index_handles_prefixed_names_and_verifies_candidates() {
        let mut a = app();
        let mut prefixed = row();
        prefixed.title = "Singer — TRACK a!".into();
        prefixed.subtitle = "Song • SINGER • Album".into();
        a.library.tracks.push(local("Track A", "Singer"));
        a.library
            .tracks
            .push(local("Singer - Track A", "Unknown artist"));
        assert_eq!(a.local_match(&prefixed), Some(0));
        assert_eq!(a.local_match(&row()), None);
        // Simulate a hash collision with the untagged track.
        {
            let mut entries = a.local_index.0.borrow_mut();
            entries
                .names
                .push((name_key("singer", "singer track a"), 1));
            entries.names.sort_unstable();
        }
        assert_eq!(a.local_match(&prefixed), Some(0));
        a.library.tracks[0].path = "not-an-existing-file.wav".into();
        assert_eq!(a.local_match(&prefixed), None);
        assert_eq!(a.local_match(&row()), Some(1));
    }
    #[test]
    fn previous_library_and_persistent_link() {
        let mut l: Library = serde_json::from_str(r#"{"tracks":[],"volume":0.5}"#).unwrap();
        assert!(l.links.is_empty());
        l.tracks.push(local("x", "y"));
        l.links.insert(row().id, 0);
        let mut a = app();
        a.library = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        assert_eq!(a.local_match(&row()), Some(0));
        a.library.tracks[0].path = "not-an-existing-file.wav".into();
        a.library.tracks.push(local("Track A", "Singer"));
        assert_eq!(a.local_match(&row()), None);
        a.library.offline = true;
        a.play_catalog(&row());
        assert!(!a.picker.as_ref().unwrap().error.is_empty());
    }
}

#[cfg(test)]
#[test]
fn streamed_songs_stay_out_of_the_library_until_played() {
    let mut app = App::from_library(Library::default(), false, String::new());
    let item = Item {
        id: "abcdefghijk".into(),
        kind: Kind::Song,
        title: "Track A".into(),
        subtitle: "Song • Singer • 3:00".into(),
        image: String::new(),
        shelf: String::new(),
    };
    let id = app.online_track(&item, artist_of(&item)).unwrap();
    assert_eq!(app.online_track(&item, "Singer"), Some(id));
    assert_eq!(app.library.tracks[id].artist, "Singer");
    assert!(app.visible_tracks().is_empty());
    assert_eq!(app.local_match(&item), None);
    app.library.record(id);
    assert_eq!(app.visible_tracks(), vec![id]);
}

#[cfg(test)]
#[test]
#[ignore = "Requires an authorized local test clip and a configured audio output"]
fn local_playback_round_trip() {
    let path =
        PathBuf::from(std::env::var_os("NOCTURNE_TEST_CLIP").expect("Set NOCTURNE_TEST_CLIP"));
    let mut app = App::from_library(Library::default(), false, String::new());
    app.first = false;
    let item = Item {
        id: "testlocal01".into(),
        title: "Catalog test".into(),
        kind: Kind::Song,
        subtitle: "Test Artist".into(),
        image: String::new(),
        shelf: String::new(),
    };
    app.results = vec![item.clone()].into();
    let id = app.file_for_item(path).unwrap();
    app.library.tracks[id].title = item.title.clone();
    app.library.tracks[id].artist = item.subtitle.clone();
    app.library.offline = false;
    assert_eq!(app.local_match(&item), Some(id));
    app.play_catalog(&item);
    assert_eq!(app.current, Some(id), "{}", app.status);
    assert_eq!(app.queue, vec![id]);
    assert!(app.library.links.is_empty());
    assert!(app.picker.is_none());
    assert!(app.audio.as_ref().unwrap().loaded());
    app.link_and_start(&item, id).unwrap();
    assert_eq!(app.current, Some(id));
    assert_eq!(app.queue, vec![id]);
    assert_eq!(app.library.history, vec![id]);
    assert!(app.audio.as_ref().unwrap().loaded());
    app.audio.as_mut().unwrap().stop();
    app.library = serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
    app.current = None;
    app.play_catalog(&item);
    assert_eq!(app.current, Some(id));
    assert!(app.picker.is_none());
    assert!(app.audio.as_ref().unwrap().loaded());
}
