//! In-memory indexes only. Library positions are stable, including after a
//! cache-directory change. The link picker explicitly invalidates on rollback.
use super::*;
use std::{
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
};

#[derive(Default)]
pub(super) struct Index {
    streams: RefCell<Streams>,
    stream_expiry: Cell<Option<Instant>>,
    search: RefCell<Search>,
}

// Video IDs are 11 ASCII bytes. Store them inline rather than cloning paths.
#[derive(Default)]
pub(super) struct Streams {
    first: HashMap<[u8; 11], usize>,
    duplicates: Vec<(usize, usize)>,
    online: Vec<bool>,
}

impl Streams {
    pub(super) fn find(&self, video: &str) -> Option<usize> {
        self.first.get(video.as_bytes()).copied()
    }

    pub(super) fn visible(&self, library: &Library) -> Vec<usize> {
        if self.first.is_empty() {
            return (0..self.online.len()).collect();
        }
        // Save/favorite/playlist changes do not change the streaming index.
        // Recompute visibility without re-parsing any paths.
        let mut hidden = self.online.clone();
        for &i in library
            .history
            .iter()
            .chain(&library.favorites)
            .chain(library.playlists.iter().flat_map(|p| &p.tracks))
        {
            if let Some(hide) = hidden.get_mut(i) {
                *hide = false;
            }
        }
        hidden
            .into_iter()
            .enumerate()
            .filter_map(|(i, hide)| (!hide).then_some(i))
            .collect()
    }
}

// Cache only the rows actually examined by search. A single buffer avoids a
// String allocation per resident song. Beyond either limit use direct matching.
const MAX_ROWS: usize = 32_768;
const MAX_TEXT: usize = 512 * 1024;
const SEARCH_IDLE: Duration = Duration::from_secs(20);
const STREAM_IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Search {
    ranges: Vec<(u32, u32)>,
    text: String,
    expires: Option<Instant>,
    count: usize,
}

impl Search {
    fn matches(&mut self, id: usize, track: &Track, lower: &str) -> bool {
        if let Some(&(start, end)) = self.ranges.get(id).filter(|r| r.1 != 0) {
            return self.text[start as usize..end as usize].contains(lower);
        }
        let row = track.search_text();
        let start = self.text.len();
        if id < MAX_ROWS && start + row.len() <= MAX_TEXT {
            if id >= self.ranges.len() {
                if id >= self.ranges.capacity() && self.ranges.capacity() > MAX_ROWS / 2 {
                    self.ranges.reserve_exact(MAX_ROWS - self.ranges.len());
                }
                self.ranges.resize(id + 1, (0, 0));
            }
            if start + row.len() > self.text.capacity() && self.text.capacity() > MAX_TEXT / 2 {
                self.text.reserve_exact(MAX_TEXT - start);
            }
            self.text.push_str(&row);
            self.ranges[id] = (start as u32, self.text.len() as u32);
        }
        row.contains(lower)
    }
}

impl Index {
    pub(super) fn streams(&self, tracks: &[Track]) -> Ref<'_, Streams> {
        if !tracks.is_empty() {
            self.stream_expiry.set(Some(Instant::now() + STREAM_IDLE));
        }
        if self.streams.borrow().online.len() == tracks.len() {
            return self.streams.borrow();
        }
        let mut entries = self.streams.borrow_mut();
        if entries.online.len() > tracks.len() {
            *entries = Streams::default();
        }
        for (i, track) in tracks.iter().enumerate().skip(entries.online.len()) {
            let video = stream::id_ref(&track.path);
            entries.online.push(video.is_some());
            if let Some(id) = video {
                let key: [u8; 11] = id.as_bytes().try_into().expect("validated video ID");
                let first = *entries.first.entry(key).or_insert(i);
                if first != i {
                    entries.duplicates.push((first, i));
                }
            }
        }
        drop(entries);
        self.streams.borrow()
    }

    pub(super) fn set_seconds(&self, tracks: &mut [Track], video: &str, seconds: f32) {
        // A background download alone should not rebuild an expired index.
        if self.stream_expiry.get().is_none() {
            if let Some(path) = stream::path_for(video) {
                for t in tracks.iter_mut().filter(|t| t.path == path) {
                    t.seconds = seconds;
                }
            }
            return;
        }
        let streams = self.streams(tracks);
        if let Some(first) = streams.find(video) {
            tracks[first].seconds = seconds;
            for &(original, duplicate) in &streams.duplicates {
                if original == first {
                    tracks[duplicate].seconds = seconds;
                }
            }
        }
    }

    pub(super) fn matcher<'a>(
        &'a self,
        tracks: &'a [Track],
        query: &str,
    ) -> impl FnMut(usize) -> bool + 'a {
        let lower = query.to_lowercase();
        let mut cache = self.search.borrow_mut();
        if tracks.len() < cache.count {
            *cache = Search::default();
        }
        cache.count = tracks.len();
        cache.expires = Some(Instant::now() + SEARCH_IDLE);
        move |i| {
            tracks
                .get(i)
                .is_some_and(|t| lower.is_empty() || cache.matches(i, t, &lower))
        }
    }

    pub(super) fn clear_search(&mut self) {
        *self.search.get_mut() = Search::default();
    }

    pub(super) fn cleanup(&mut self, ctx: &egui::Context, now: Instant, hidden: bool) {
        if let Some(at) = self.stream_expiry.get() {
            if hidden || now >= at {
                *self.streams.get_mut() = Streams::default();
                self.stream_expiry.set(None);
            } else {
                rendering::after(ctx, at - now);
            }
        }
        if let Some(at) = self.search.get_mut().expires {
            if hidden || now >= at {
                self.clear_search();
            } else {
                rendering::after(ctx, at - now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(title: &str) -> Track {
        Track {
            path: "fixture.m4a".into(),
            title: title.into(),
            artist: "Artist".into(),
            album: "Ålbum".into(),
            seconds: 0.,
        }
    }

    fn remote(video: &str) -> Track {
        Track {
            path: stream::path_for(video).unwrap(),
            ..local(video)
        }
    }

    #[test]
    fn first_id_and_duration_survive_duplicate_imports_and_rollback() {
        let index = Index::default();
        let id = "Abcdefghij1";
        let mut tracks = vec![local("local"), remote(id)];
        assert_eq!(index.streams(&tracks).find(id), Some(1));
        assert_eq!(index.streams(&tracks).find("abcdefghij1"), None);
        tracks.extend([remote(id), remote("abcdefghij2")]);
        index.set_seconds(&mut tracks, id, 12.);
        assert_eq!(
            tracks.iter().map(|t| t.seconds).collect::<Vec<_>>(),
            [0., 12., 12., 0.]
        );
        assert_eq!(index.streams(&tracks).find(id), Some(1));
        tracks.truncate(1);
        assert_eq!(index.streams(&tracks).find(id), None);
        tracks.push(remote("abcdefghij3"));
        assert_eq!(index.streams(&tracks).find("abcdefghij3"), Some(1));
    }

    #[test]
    fn idle_index_rebuilds_on_demand_and_background_timing_stays_correct() {
        let mut index = Index::default();
        let mut tracks = vec![remote("example0001"), remote("example0001")];
        let ctx = egui::Context::default();
        assert_eq!(index.streams(&tracks).find("example0001"), Some(0));
        let at = index.stream_expiry.get().unwrap();
        index.cleanup(&ctx, at, false);
        assert_eq!(index.streams.borrow().first.capacity(), 0);
        index.set_seconds(&mut tracks, "example0001", 42.);
        assert!(tracks.iter().all(|t| t.seconds == 42.));
        assert!(index.stream_expiry.get().is_none());
        assert_eq!(index.streams(&tracks).find("example0001"), Some(0));
        index.cleanup(&ctx, Instant::now(), true);
        assert_eq!(index.streams.borrow().online.capacity(), 0);
    }

    #[test]
    fn visibility_follows_edits_without_rebuilding_streams() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.tracks = vec![
            remote("example0001"),
            local("one"),
            remote("example0002"),
            remote("example0003"),
        ];
        assert_eq!(app.visible_tracks(), [1]);
        app.library.record(0);
        app.library.favorites = vec![2];
        app.library.playlists = vec![Playlist {
            name: "p".into(),
            tracks: vec![3, 3],
        }];
        assert_eq!(app.visible_tracks(), [0, 1, 2, 3]);
        app.library.favorites.clear();
        app.library.playlists.clear();
        assert_eq!(app.visible_tracks(), [0, 1]);
    }

    #[test]
    fn search_preserves_unicode_boundaries_and_releases_idle_memory() {
        let mut index = Index::default();
        let tracks = vec![local("トラック İ"), local("two")];
        let ctx = egui::Context::default();
        assert!(index.matcher(&tracks, "İ ARTIST ÅL")(0));
        let bytes = index.search.borrow().text.len();
        assert!(index.matcher(&tracks, "トラック")(0));
        assert_eq!(index.search.borrow().text.len(), bytes);
        assert!(!index.matcher(&tracks, "トラック")(1));
        assert!(!index.matcher(&tracks, "")(222));
        let deadline = index.search.borrow().expires.unwrap();
        index.cleanup(&ctx, deadline - Duration::from_millis(1), false);
        assert!(!index.search.borrow().text.is_empty());
        index.cleanup(&ctx, deadline, false);
        assert_eq!(index.search.borrow().text.capacity(), 0);
        assert!(index.matcher(&tracks, "TWO")(1));
        index.cleanup(&ctx, Instant::now(), true);
        assert_eq!(index.search.borrow().ranges.capacity(), 0);
    }

    #[test]
    fn large_text_falls_back_to_direct_search_with_no_dropped_matches() {
        let index = Index::default();
        let tracks = vec![local(&"X".repeat(MAX_TEXT)), local("smaller")];
        assert!(index.matcher(&tracks, "x ARTIST")(0));
        assert_eq!(index.search.borrow().text.len(), 0);
        assert!(index.matcher(&tracks, "smaller")(1));
        assert!(index.matcher(&tracks, "X")(0));
        assert!(index.search.borrow().text.len() < MAX_TEXT);
    }
}
