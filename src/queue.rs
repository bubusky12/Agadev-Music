//! Playback, prefetch and crossfade all use one order:
//! [played ...] [current] [manual requests ...] [autoplay ...].
//! Requests are counted by occurrence, so explicitly adding a song twice works.
use super::*;

// Promote one automatic entry per request while retaining intentional repeats.
// Starting a shuffled list makes even songs before the selection eligible.
fn insert_requests(
    order: &mut Vec<usize>,
    selected: usize,
    requests: &[usize],
    shuffle: bool,
) -> usize {
    if requests.is_empty() {
        return selected;
    }
    let mut counts = std::collections::HashMap::new();
    for &id in requests {
        *counts.entry(id).or_insert(0usize) += 1;
    }
    let mut index = 0;
    let mut cursor = selected;
    order.retain(|id| {
        let i = index;
        index += 1;
        if i > selected || (shuffle && i < selected) {
            if let Some(n) = counts.get_mut(id).filter(|n| **n > 0) {
                *n -= 1;
                if i < selected {
                    cursor -= 1;
                }
                return false;
            }
        }
        true
    });
    order.splice(cursor + 1..cursor + 1, requests.iter().copied());
    cursor
}

impl App {
    pub(super) fn upcoming_start(&self) -> usize {
        self.current
            .map_or(0, |_| (self.cursor + 1).min(self.queue.len()))
    }

    pub(super) fn manual_end(&self) -> usize {
        (self.upcoming_start() + self.manual_count).min(self.queue.len())
    }

    // Capture this before play_id changes current, especially on first play.
    pub(super) fn pending_requests(&self) -> Vec<usize> {
        self.queue[self.upcoming_start()..self.manual_end()].to_vec()
    }

    pub(super) fn enqueue(&mut self, id: usize) {
        self.queue_request(id, false);
    }

    pub(super) fn enqueue_next(&mut self, id: usize) {
        self.queue_request(id, true);
    }

    fn queue_request(&mut self, id: usize, first: bool) {
        if id >= self.library.tracks.len() {
            return;
        }
        let end = self.manual_end();
        if let Some(offset) = self.queue[end..].iter().position(|&v| v == id) {
            self.queue.remove(end + offset);
        }
        let at = if first { self.upcoming_start() } else { end };
        self.queue.insert(at, id);
        self.manual_count += 1;
        self.show_queue = true;
        self.queue_tab = QueueTab::Current;
        self.status = if first {
            "Playing next."
        } else {
            "Added to queue."
        }
        .into();
        self.queue_edited();
    }

    fn queue_edited(&mut self) {
        if self.upcoming_start() < self.queue.len() {
            self.autoplay = None;
        }
        // A pre-edit shuffle snapshot must not resurrect removed tracks.
        self.before_shuffle = None;
        self.refresh_prefetch();
        self.save_session();
    }

    pub(super) fn remove_queued(&mut self, index: usize) {
        if index >= self.queue.len() || (self.current.is_some() && index == self.cursor) {
            return;
        }
        if (self.upcoming_start()..self.manual_end()).contains(&index) {
            self.manual_count -= 1;
        }
        let upcoming = index >= self.upcoming_start();
        self.queue.remove(index);
        if index < self.cursor {
            self.cursor -= 1;
        }
        if upcoming && self.upcoming_start() == self.queue.len() {
            self.dismiss_autoplay();
        }
        self.queue_edited();
    }

    pub(super) fn clear_upcoming(&mut self) {
        if self.upcoming_start() < self.queue.len() {
            let previous = self.current_queue();
            self.remember_queue(previous);
        }
        self.queue.truncate(self.upcoming_start());
        if self.queue.capacity() > 1024 && self.queue.len() < self.queue.capacity() / 2 {
            self.queue.shrink_to_fit();
        }
        self.manual_count = 0;
        self.dismiss_autoplay();
        self.queue_edited();
    }

    pub(super) fn move_queued(&mut self, from: usize, to: usize) {
        if from == to || from.max(to) >= self.queue.len() {
            return;
        }
        if self.current.is_some() && (from.min(to)..=from.max(to)).contains(&self.cursor) {
            return;
        }
        let end = self.manual_end();
        if from < end && to >= end {
            self.manual_count -= 1;
        } else if from >= end && to < end {
            self.manual_count += 1;
        }
        let id = self.queue.remove(from);
        self.queue.insert(to, id);
        self.queue_edited();
    }

    pub(super) fn play_list(&mut self, ids: Vec<usize>, selected: usize) -> bool {
        self.start_list(ids, selected, self.shuffle)
    }

    pub(super) fn start_list(&mut self, ids: Vec<usize>, selected: usize, shuffle: bool) -> bool {
        let Some(position) = ids.iter().position(|&id| id == selected) else {
            return false;
        };
        self.replace_list(selected, shuffle, |_| (ids, position))
    }

    // Catalog and local lists share the same transition. Capture the playhead
    // before play_id replaces it, and commit history only on success.
    pub(super) fn replace_list(
        &mut self,
        selected: usize,
        shuffle: bool,
        order: impl FnOnce(&mut Self) -> (Vec<usize>, usize),
    ) -> bool {
        if self.resume_interrupted(selected) {
            return true;
        }
        let previous = self.current_queue();
        let pending = self.pending_requests();
        if !self.play_id(selected) {
            return false;
        }
        let (ids, position) = order(self);
        self.install_order(ids, position, pending, shuffle);
        if previous.queue != self.queue
            || previous.manual_count != self.manual_count
            || previous.shuffle != self.shuffle
        {
            self.remember_queue(previous);
        }
        self.prune_queued_songs();
        true
    }

    pub(super) fn install_order(
        &mut self,
        mut ids: Vec<usize>,
        position: usize,
        mut pending: Vec<usize>,
        shuffle: bool,
    ) {
        let selected = ids[position];
        if let Some(i) = pending.iter().position(|&id| id == selected) {
            pending.remove(i);
        }
        self.shuffle = shuffle;
        self.manual_count = pending.len();
        let position = insert_requests(&mut ids, position, &pending, shuffle);
        self.before_shuffle = shuffle.then(|| ids.clone());
        if shuffle {
            // Move current + requests together. Both orders contain the same
            // occurrences even if a requested song precedes the selected one.
            let block = 1 + pending.len();
            ids[..position + block].rotate_right(block);
            self.cursor = 0;
        } else {
            self.cursor = position;
        }
        self.queue = ids;
        if shuffle {
            self.shuffle_upcoming();
        }
        self.refresh_prefetch();
    }

    pub(super) fn play_queue(&mut self, position: usize) {
        let Some(&id) = self.queue.get(position) else {
            return;
        };
        let Some(id) = self.resolve_queued(id) else {
            return;
        };
        let start = self.upcoming_start();
        let end = self.manual_end();
        if self.resume_interrupted(id) || !self.play_id(id) {
            return;
        }
        self.cursor = position;
        if position == start && start < end {
            self.manual_count -= 1;
        } else if start < end && position + 1 != start {
            // Clicking a later request plays just that one, leaving the others
            // first in line. A jump to a different song carries all requests.
            if position >= end {
                self.queue[start..=position].rotate_left(self.manual_count);
                self.cursor -= self.manual_count;
            } else if position >= start {
                self.queue[start..=position].rotate_right(1);
                self.cursor = start;
                self.manual_count -= 1;
            } else {
                self.queue[position + 1..end].rotate_right(self.manual_count);
            }
            self.before_shuffle = None;
        }
        self.refresh_prefetch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut lib = Library {
            offline: true,
            discord: false,
            ..Default::default()
        };
        for i in 0..8 {
            lib.tracks.push(Track {
                path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tone-plain.m4a"),
                title: format!("Track {i}"),
                artist: format!("Artist {i}"),
                album: String::new(),
                seconds: 3.,
            });
        }
        let mut app = App::from_library(lib, false, String::new());
        app.muted = true;
        app
    }

    fn pending(a: &App) -> &[usize] {
        &a.queue[a.upcoming_start()..a.manual_end()]
    }

    #[test]
    fn shuffled_context_promotes_requests_from_either_side_of_selection() {
        let mut ids = vec![1, 2, 3, 4, 5];
        let pos = insert_requests(&mut ids, 2, &[1, 4], true);
        assert_eq!(pos, 1);
        assert_eq!(ids, [2, 3, 1, 4, 5]);
        let mut playlist = vec![1, 2, 3, 4, 4, 5];
        let pos = insert_requests(&mut playlist, 2, &[1, 4], false);
        assert_eq!(pos, 2);
        assert_eq!(playlist, [1, 2, 3, 1, 4, 4, 5]);
    }

    #[test]
    fn restore_history_preserves_occurrence_position_shuffle_and_requests() {
        let mut app = app();
        app.library.session = Some(Session {
            queue: vec![1, 2, 1, 3, 4],
            current: Some(1),
            cursor: 2,
            manual_count: 1,
            position: 1.25,
            before_shuffle: Some(vec![1, 4, 1, 3, 2]),
            shuffle: true,
            repeat: Repeat::All,
            ..Default::default()
        });
        app.restore_session();
        app.clear_upcoming();
        app.seek(2.);
        app.restore_queue(0);
        assert_eq!(
            (app.cursor, app.current, app.position()),
            (2, Some(1), 1.25)
        );
        assert_eq!(pending(&app), [3]);
        assert_eq!(app.queue, [1, 2, 1, 3, 4]);
        assert!(app.shuffle && !app.playing() && app.repeat == Repeat::All);
        assert_eq!(app.library.queue_history[0].session.position, 2.);
        app.toggle_shuffle();
        assert_eq!(app.queue, [1, 4, 1, 3, 2]);
        assert_eq!(app.cursor, 2);
        assert_eq!(pending(&app), [3]);
    }

    #[test]
    fn named_favorites_are_independent_of_history_and_of_restored_edits() {
        let mut a = app();
        a.save_favorite_queue(None, "Empty");
        a.enqueue(0);
        a.enqueue(0);
        a.save_favorite_queue(None, "  Santai  ");
        a.enqueue(1);
        a.save_favorite_queue(None, "sAntai");
        a.save_favorite_queue(None, " ");
        a.save_favorite_queue(Some(3), "Invalid");
        assert_eq!(a.library.favorite_queues.len(), 1);
        assert_eq!(a.library.favorite_queues[0].name, "Santai");
        assert!(a.library.favorites.is_empty());
        a.clear_upcoming();
        a.save_favorite_queue(Some(0), "Pagi");
        assert_eq!(a.library.queue_history.len(), 1);
        for i in 0..8 {
            a.enqueue(i);
            a.clear_upcoming();
        }
        assert_eq!(a.library.queue_history.len(), 5);
        a.clear_queue_history();
        a.restore_favorite_queue(1);
        assert_eq!(pending(&a), [0, 0]);
        a.remove_queued(1);
        assert_eq!(pending(&a), [0]);
        a.restore_favorite_queue(0);
        assert_eq!(pending(&a), [0, 0, 1]);
        assert_eq!(a.library.queue_history[0].session.queue, [0]);
        a.remove_favorite_queue(0);
        assert_eq!(pending(&a), [0, 0, 1]);
        a.restore_favorite_queue(0);
        assert_eq!(pending(&a), [0, 0]);
        assert_eq!(a.library.favorite_queues.len(), 1);
        assert!(!a.playing());
    }

    #[test]
    fn history_is_bounded_and_survives_failed_play_and_an_empty_queue() {
        let mut app = app();
        for i in 0..8 {
            app.enqueue(i);
            app.clear_upcoming();
        }
        assert_eq!(app.library.queue_history.len(), 5);
        app.enqueue(7);
        app.clear_upcoming();
        assert_eq!(app.library.queue_history[4].session.queue, [3]);
        app.restore_queue(2);
        assert_eq!(app.pending_requests(), [5]);
        assert!(app.current.is_none() && app.audio.is_none());
        assert!(!app.start_list(vec![999], 999, false));
        assert_eq!(app.library.queue_history.len(), 4);
        assert_eq!(app.pending_requests(), [5]);
    }

    #[test]
    #[ignore = "requires audio output for a muted synthetic clip"]
    fn switching_lists_restores_the_live_playhead_without_recording_next() {
        let mut app = app();
        for track in &mut app.library.tracks {
            track.path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
            track.seconds = 30.;
        }
        assert!(app.play_list(vec![0, 1, 2], 0));
        app.next(false);
        assert!(app.library.queue_history.is_empty());
        app.enqueue_next(6);
        app.seek(12.5);
        assert!(app.play_list(vec![4, 3], 4));
        assert_eq!(app.queue, [4, 6, 3]);
        let at = app.library.queue_history[0].session.position;
        assert!((at - 12.5).abs() < 0.5, "saved {at}");
        app.restore_queue(0);
        assert!(app.playing());
        assert_eq!(app.queue, [0, 1, 6, 2]);
        assert_eq!((app.current, app.cursor), (Some(1), 1));
        assert_eq!(pending(&app), [6]);
        assert!((app.position() - at).abs() < 0.5);
        assert_eq!(app.library.queue_history[0].session.queue, [4, 6, 3]);
        app.audio.as_mut().unwrap().stop();
    }
    #[test]
    fn unshuffle_repeated_track_keeps_following_requests_intact() {
        let mut a = app();
        a.current = Some(1);
        a.shuffle = true;
        a.manual_count = 1;
        a.queue = vec![1, 4, 1, 2, 3];
        a.before_shuffle = Some(vec![1, 2, 1, 4, 3]);
        a.toggle_shuffle();
        assert_eq!(a.cursor, 2);
        assert_eq!(pending(&a), [4]);
    }
    #[test]
    fn promote_autoplay_preserve_explicit_repeats_and_restore_priority() {
        let mut a = app();
        a.current = Some(1);
        a.queue = vec![0, 1, 2, 3, 4, 5, 6];
        a.cursor = 1;
        a.enqueue(4);
        a.enqueue(7);
        a.enqueue_next(3);
        a.enqueue(4);
        assert_eq!(a.queue, [0, 1, 3, 4, 7, 4, 2, 5, 6]);
        assert_eq!(pending(&a), [3, 4, 7, 4]);
        let original = a.queue.clone();
        a.toggle_shuffle();
        assert_eq!(pending(&a), [3, 4, 7, 4]);
        let lib = serde_json::from_slice(&serde_json::to_vec(&a.library).unwrap()).unwrap();
        let mut b = App::from_library(lib, false, String::new());
        assert_eq!(pending(&b), [3, 4, 7, 4]);
        b.toggle_shuffle();
        assert_eq!(b.queue, original);
        assert_eq!((b.current, b.cursor), (Some(1), 1));
        assert!(b.audio.is_none());
    }

    #[test]
    fn edits_respect_playhead_and_manual_boundary() {
        let mut a = app();
        a.current = Some(1);
        a.queue = vec![0, 1, 2, 3, 4, 5];
        a.cursor = 1;
        a.manual_count = 2;
        a.move_queued(4, 3);
        assert_eq!(pending(&a), [2, 4, 3]);
        a.move_queued(4, 5);
        assert_eq!(pending(&a), [2, 4]);
        a.move_queued(1, 2);
        a.remove_queued(1);
        a.remove_queued(0);
        a.remove_queued(2);
        assert_eq!(a.queue, [1, 2, 5, 3]);
        assert_eq!(pending(&a), [2]);
        assert_eq!((a.cursor, a.current), (0, Some(1)));
        a.clear_upcoming();
        assert_eq!(a.queue, [1]);
        assert!(pending(&a).is_empty());
        assert_eq!(a.library.session.unwrap().queue, [1]);
    }

    #[test]
    fn old_sessions_and_invalid_ids_do_not_turn_automatic_songs_into_requests() {
        let mut lib = app().library;
        lib.session = Some(serde_json::from_str(r#"{"queue":[0,1,2],"current":0}"#).unwrap());
        let mut a = App::from_library(lib, false, String::new());
        assert!(pending(&a).is_empty());
        a.library.session = Some(Session {
            current: Some(1),
            cursor: 2,
            queue: vec![1, 99, 1, 99, 2, 3],
            manual_count: 2,
            ..Default::default()
        });
        a.restore_session();
        assert_eq!(a.cursor, 1);
        assert_eq!(pending(&a), [2]);
    }

    #[test]
    #[ignore = "requires audio output for a muted synthetic clip"]
    fn play_next_and_requests_survive_changes_of_context() {
        let mut a = app();
        a.enqueue(4);
        a.enqueue_next(6);
        assert!(a.play_list(vec![1, 2, 3, 4], 2));
        assert_eq!(a.queue, [1, 2, 6, 4, 3]);
        a.repeat = Repeat::One;
        a.next(true);
        assert_eq!(a.current, Some(2));
        assert_eq!(pending(&a), [6, 4]);
        a.next(false);
        assert_eq!(a.current, Some(6));
        assert_eq!(pending(&a), [4]);
        a.enqueue(5);
        assert!(a.play_list(vec![0, 1, 4, 7], 0));
        assert_eq!(a.queue, [0, 4, 5, 1, 7]);
        a.play_queue(3);
        assert_eq!(a.current, Some(1));
        assert_eq!(pending(&a), [4, 5]);
        a.play_queue(3);
        assert_eq!(a.current, Some(5));
        assert_eq!(pending(&a), [4]);
        a.shuffle_play(&[0, 1, 2, 3]);
        assert_eq!(pending(&a), [4]);
        a.toggle_shuffle();
        assert_eq!(pending(&a), [4]);
        assert!(a.play_list(vec![4, 3], 4));
        assert!(pending(&a).is_empty());
        a.repeat = Repeat::All;
        a.next(true);
        assert_eq!(a.current, Some(3));
        a.next(true);
        assert_eq!(a.current, Some(4));
        a.audio.as_mut().unwrap().stop();
    }
}
