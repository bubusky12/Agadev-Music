//! Build the playback order once, so the queue, prefetch and Next agree.
use super::*;
use rand::{seq::SliceRandom, Rng};
use std::collections::{BinaryHeap, HashMap, HashSet};

const MAX_RECENT: usize = 10;

#[derive(PartialEq, Eq, Hash)]
enum Song {
    Metadata(String, String),
    Track(usize),
}

fn known_artist(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty()
        && !name.eq_ignore_ascii_case("Unknown Artist")
        && !name.eq_ignore_ascii_case("YouTube Music"))
    .then_some(name)
}

fn artist(library: &Library, id: usize) -> Option<&str> {
    known_artist(library.queue_meta(id)?.1)
}

fn song(library: &Library, id: usize) -> Song {
    let Some((title, by)) = library.queue_meta(id) else {
        return Song::Track(id);
    };
    if let Some(by) = known_artist(by) {
        let title = title.trim();
        if !title.is_empty() && !title.eq_ignore_ascii_case("Unknown Title") {
            return Song::Metadata(by.to_lowercase(), title.to_lowercase());
        }
    }
    Song::Track(id)
}

pub(super) fn arrange(library: &Library, ids: &mut [usize], previous: Option<usize>) {
    if ids.len() < 2 {
        return;
    }
    let mut rng = rand::rng();
    ids.shuffle(&mut rng);
    if !library.smart_shuffle {
        return;
    }

    // Treat copies as a group for spacing only. Every queue entry survives.
    let mut groups = HashMap::new();
    let mut copies: Vec<Vec<usize>> = Vec::new();
    for &id in ids.iter() {
        let group = *groups.entry(song(library, id)).or_insert_with(|| {
            copies.push(Vec::new());
            copies.len() - 1
        });
        copies[group].push(id);
    }
    if copies.len() == 1 {
        return;
    }
    let mut last = previous.and_then(|id| groups.get(&song(library, id)).copied());
    let mut last_artist = previous.and_then(|id| artist(library, id));
    // Shrink the history window for short playlists to leave room for variety.
    let window = copies.len().div_ceil(3).min(MAX_RECENT);
    let recent: HashSet<usize> = library
        .history
        .iter()
        .take(MAX_RECENT)
        .filter_map(|&id| groups.get(&song(library, id)).copied())
        .take(window)
        .collect();
    drop(groups);

    // Most numerous groups come first so that duplicates can be interleaved.
    // Inspect a bounded number of alternatives, even for single-artist albums.
    let mut heap = BinaryHeap::new();
    for (group, entries) in copies.iter().enumerate() {
        heap.push((
            entries.len(),
            !recent.contains(&group),
            rng.random::<u32>(),
            group,
        ));
    }
    let mut options = Vec::with_capacity(MAX_RECENT + 2);
    let len = ids.len();
    for (index, out) in ids.iter_mut().enumerate() {
        let remaining = len - index;
        let mut best = 0;
        let mut best_score = None;
        while options.len() < MAX_RECENT + 2 {
            let Some(entry @ (count, fresh, _, group)) = heap.pop() else {
                break;
            };
            let by = artist(library, *copies[group].last().unwrap());
            let different_artist = !by
                .zip(last_artist)
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            // Delaying a strict majority would force adjacent repeats later.
            let urgent = count > remaining / 2;
            let other = Some(group) != last;
            let score = (other, urgent, fresh, different_artist, count);
            if best_score.is_none_or(|old| score > old) {
                best = options.len();
                best_score = Some(score);
            }
            options.push(entry);
            if other && (urgent || (fresh && different_artist)) {
                break;
            }
        }
        let (_, _, _, group) = options.swap_remove(best);
        heap.extend(options.drain(..));
        let entries = &mut copies[group];
        *out = entries.pop().unwrap();
        if !entries.is_empty() {
            heap.push((entries.len(), false, rng.random::<u32>(), group));
        }
        last = Some(group);
        last_artist = artist(library, *out);
    }
}

impl App {
    pub(super) fn shuffle_upcoming(&mut self) {
        let start = self.manual_end();
        let previous = start.checked_sub(1).map(|i| self.queue[i]);
        arrange(&self.library, &mut self.queue[start..], previous);
    }

    pub(super) fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.before_shuffle = Some(self.queue.clone());
            self.shuffle_upcoming();
        } else if let Some(original) = self.before_shuffle.take() {
            // For explicitly repeated entries, return to the same occurrence.
            let occurrence = self
                .queue
                .iter()
                .take(self.cursor)
                .filter(|&&id| Some(id) == self.current)
                .count();
            let target = original
                .iter()
                .enumerate()
                .filter(|(_, id)| Some(**id) == self.current)
                .nth(occurrence)
                .map_or(0, |(pos, _)| pos);
            // If a repeated title was moved to the head of a shuffled list,
            // match the occurrence followed by the same remaining requests.
            let block = &self.queue[self.cursor.min(self.queue.len())..self.manual_end()];
            if self.manual_count == 0
                || self.current.is_none()
                || original[target..].starts_with(block)
            {
                self.cursor = target;
                self.queue = original;
            } else if let Some(position) = original.windows(block.len()).position(|s| s == block) {
                self.cursor = position;
                self.queue = original;
            }
        }
        self.refresh_prefetch();
        self.save_session();
    }

    pub(super) fn shuffle_play(&mut self, ids: &[usize]) {
        let mut order = ids.to_vec();
        arrange(&self.library, &mut order, self.current);
        let Some(&first) = order.first() else { return };
        self.start_list(ids.to_vec(), first, true);
    }

    pub(super) fn shuffle_cycle(&mut self) {
        let mut order = self.queue.clone();
        arrange(&self.library, &mut order, self.current);
        let Some(&first) = order.first() else { return };
        let Some(id) = self.resolve_queued(first) else {
            return;
        };
        if self.play_id(id) {
            // This copy predates resolution in the live queue.
            if id != first {
                for entry in &mut order {
                    if *entry == first {
                        *entry = id;
                    }
                }
            }
            self.queue = order;
            self.cursor = 0;
            self.manual_count = 0;
            self.refresh_prefetch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(n: usize) -> Library {
        let mut library = Library {
            offline: true,
            discord: false,
            ..Default::default()
        };
        for i in 0..n {
            library.tracks.push(Track {
                path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a"),
                title: format!("Track {i}"),
                artist: format!("Artist {i}"),
                album: String::new(),
                seconds: 30.,
            });
        }
        library
    }

    #[test]
    fn delays_recent_songs_and_avoids_repeating_artists() {
        let mut lib = collection(10);
        lib.history = vec![0, 1, 2];
        lib.tracks[3].artist = "artist 0".into();
        for _ in 0..40 {
            let mut ids: Vec<_> = (0..9).collect();
            arrange(&lib, &mut ids, Some(0));
            assert!(ids[0] >= 4);
            assert!(ids[..6].iter().all(|&id| id >= 3));
            ids.sort_unstable();
            assert_eq!(ids, (0..9).collect::<Vec<_>>());
        }
    }

    #[test]
    fn repeated_copies_are_spaced_and_never_dropped() {
        let mut lib = collection(6);
        lib.tracks[5].title = " TRACK 0 ".into();
        lib.tracks[5].artist = "artist 0".into();
        for _ in 0..60 {
            let mut ids = [0, 0, 1, 1, 2, 3, 4, 5];
            arrange(&lib, &mut ids, Some(5));
            assert!(!matches!(ids[0], 0 | 5));
            assert!(ids
                .windows(2)
                .all(|pair| song(&lib, pair[0]) != song(&lib, pair[1])));
            ids.sort_unstable();
            assert_eq!(ids, [0, 0, 1, 1, 2, 3, 4, 5]);
        }
        let mut unavoidable = [0, 0, 0, 1];
        arrange(&lib, &mut unavoidable, Some(0));
        assert_eq!(unavoidable, [1, 0, 0, 0]);
    }

    #[test]
    fn sparse_metadata_and_short_lists_are_safe() {
        let mut lib = collection(2);
        lib.tracks[0].artist = "Unknown Artist".into();
        lib.tracks[1].artist = "Unknown Artist".into();
        lib.tracks[1].title = lib.tracks[0].title.clone();
        lib.history = vec![0, 1];
        for mut ids in [vec![], vec![0], vec![0, 0, 0], vec![1, 0]] {
            let expected = ids.clone();
            arrange(&lib, &mut ids, Some(0));
            assert_eq!(ids, expected);
        }
    }

    #[test]
    fn toggling_mid_song_preserves_the_prefix_and_restores_after_relaunch() {
        let mut app = App::from_library(collection(7), false, String::new());
        app.queue = vec![1, 0, 1, 2, 3, 4, 5, 6];
        app.cursor = 2;
        app.current = Some(1);
        let original = app.queue.clone();
        app.toggle_shuffle();
        assert_eq!(app.queue[..3], original[..3]);
        let data = serde_json::to_vec(&app.library).unwrap();
        let mut restored =
            App::from_library(serde_json::from_slice(&data).unwrap(), false, String::new());
        assert!(restored.shuffle);
        assert_eq!(restored.queue, app.queue);
        restored.toggle_shuffle();
        assert_eq!(restored.queue, original);
        assert_eq!((restored.cursor, restored.current), (2, Some(1)));
        assert!(!restored.shuffle);
    }

    #[test]
    fn old_libraries_get_the_new_policy_and_classic_mode_is_saved() {
        let mut lib: Library = serde_json::from_str("{}").unwrap();
        assert!(lib.smart_shuffle);
        lib.smart_shuffle = false;
        let restored: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert!(!restored.smart_shuffle);
    }

    #[test]
    #[ignore = "requires audio output for muted synthetic clip"]
    fn shuffle_play_and_repeat_all_respect_boundaries_and_manual_selection() {
        let mut lib = collection(5);
        lib.history = vec![0, 1];
        let mut app = App::from_library(lib, false, String::new());
        app.muted = true;
        let original = vec![0, 1, 2, 3, 4];
        app.shuffle_play(&original);
        assert!(app.shuffle && app.current.unwrap() >= 2);
        app.repeat = Repeat::All;
        app.play_queue(4);
        let previous = app.current;
        app.next(true);
        assert_ne!(app.current, previous);
        assert_eq!((app.cursor, app.current), (0, Some(app.queue[0])));
        app.toggle_shuffle();
        assert_eq!(app.queue, original);
        app.toggle_shuffle();
        assert!(app.play_list(vec![0, 1, 0, 2], 0));
        assert_eq!(app.current, Some(0));
        assert_eq!(app.queue.len(), 4);
        assert_eq!(app.queue.iter().filter(|&&id| id == 0).count(), 2);
        assert_ne!(app.queue[1], 0);
        app.repeat = Repeat::One;
        app.next(true);
        assert_eq!(app.current, Some(0));
    }
}
