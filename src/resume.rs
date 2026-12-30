// Continue where the user left off: the song, the position in it and the queue.
// Nothing plays on its own at start-up; pressing play carries on.
use super::*;
#[path = "session_store.rs"]
mod store;
pub(crate) use store::recover;
use store::{Checkpoint, Writer};

/// How far the song may move before the position is saved again.
const SAVE_EVERY: f32 = 5.0;

#[derive(Default)]
pub struct Resume {
    /// Restored position, waiting for the user to press play.
    pending: Option<(usize, f32)>,
    exact_position: bool,
    was_playing: bool,
    path: Option<PathBuf>,
    writer: Option<Writer>,
    in_frame: bool,
    needs_write: bool,
    #[cfg(test)]
    full_writes: usize,
}

impl Resume {
    pub(super) fn new(saving: bool) -> Self {
        Self {
            path: saving.then(Library::location).flatten(),
            ..Default::default()
        }
    }

    pub(super) fn finish_writes(&mut self) {
        self.writer.take();
    }

    fn submit(&mut self, next: Checkpoint, repaint: Option<&egui::Context>) -> bool {
        if self.writer.is_none() {
            let Some(path) = self.path.clone() else {
                return false;
            };
            self.writer = Writer::start(path, repaint.cloned()).ok();
        }
        self.writer.as_ref().is_some_and(|w| w.submit(next))
    }

    /// The position to show while the real one is not available yet.
    pub fn position_for(&self, current: Option<usize>) -> Option<f32> {
        let (id, at) = self.pending?;
        (Some(id) == current).then_some(at)
    }
    /// Seeking before the song is loaded just moves where it will start.
    pub fn move_to(&mut self, current: Option<usize>, at: f32) -> bool {
        match &mut self.pending {
            Some((id, position)) if Some(*id) == current => {
                *position = at.max(0.0);
                true
            }
            _ => false,
        }
    }
}

impl Session {
    pub(super) fn validate(&mut self, library: &Library) {
        let count = library.tracks.len();
        let valid = |id: usize| id < count || library.queued_songs.contains_key(&id);
        let upcoming = if self.current.is_some() {
            self.cursor.saturating_add(1)
        } else {
            0
        };
        let valid_manual = self
            .queue
            .iter()
            .skip(upcoming)
            .take(self.manual_count)
            .filter(|&&id| valid(id))
            .count();
        let cursor = self
            .queue
            .iter()
            .take(self.cursor)
            .filter(|&&id| valid(id))
            .count();
        self.queue.retain(|&id| valid(id));
        if let Some(original) = &mut self.before_shuffle {
            original.retain(|&id| valid(id));
            if original.len() != self.queue.len() {
                self.before_shuffle = None;
            }
        }
        self.current = self.current.filter(|&i| i < count);
        self.cursor = self
            .current
            .and_then(|c| {
                // The same song can be queued twice; prefer the saved place.
                (self.queue.get(cursor) == Some(&c))
                    .then_some(cursor)
                    .or_else(|| self.queue.iter().position(|&i| i == c))
            })
            .unwrap_or(0);
        let start = if self.current.is_some() {
            self.cursor + 1
        } else {
            0
        };
        self.manual_count = valid_manual.min(self.queue.len().saturating_sub(start));
        if self.current.is_none() || !self.position.is_finite() || self.position < 0. {
            self.position = 0.;
        }
    }
}

impl App {
    pub(super) fn restore_session(&mut self) {
        self.library.validate_queued_songs();
        self.library.validate_queue_history();
        if let Some(mut session) = self.library.session.clone() {
            session.validate(&self.library);
            self.use_session(session, false);
        }
        self.prune_queued_songs();
    }

    pub(super) fn use_session(&mut self, session: Session, exact: bool) {
        self.queue = session.queue;
        self.before_shuffle = session.before_shuffle;
        self.shuffle = session.shuffle;
        self.repeat = session.repeat;
        self.current = session.current;
        self.cursor = session.cursor;
        self.manual_count = session.manual_count;
        self.resume.exact_position = exact;
        self.resume.pending = self
            .current
            .filter(|_| exact || session.position > 0.0)
            .map(|i| (i, session.position));
        self.wrapped.begin(self.current, session.listening_progress);
    }

    fn snapshot(&mut self) {
        let mut saved = self.library.session.take().unwrap_or_default();
        self.write_session(&mut saved);
        self.library.session = Some(saved);
    }

    pub(super) fn write_session(&self, s: &mut Session) {
        // Next and Previous generally change only the song and cursor. Keep
        // both order allocations unless the queue was substantially reduced.
        fn update_order(saved: &mut Vec<usize>, live: &[usize]) {
            if saved.capacity() > 1024 && live.len() < saved.capacity() / 2 {
                *saved = live.to_vec();
            } else if saved.as_slice() != live {
                saved.clear();
                saved.extend_from_slice(live);
            }
        }
        update_order(&mut s.queue, &self.queue);
        match &self.before_shuffle {
            Some(q) => update_order(s.before_shuffle.get_or_insert_with(Vec::new), q),
            None => s.before_shuffle = None,
        }
        s.generation = 0;
        s.listening_progress = self.wrapped.progress(self.current);
        s.manual_count = self.manual_count;
        s.cursor = self.cursor;
        s.current = self.current;
        s.position = self.position();
        s.shuffle = self.shuffle;
        s.repeat = self.repeat;
    }

    /// Called right after a song was loaded.
    pub(super) fn apply_resume(&mut self, id: usize) {
        let progress = self.wrapped.progress(Some(id));
        self.wrapped.begin(Some(id), Default::default());
        let Some((wanted, at)) = self.resume.pending.take() else {
            return;
        };
        let length = self.duration();
        // An explicit history restore also honors the first and last seconds.
        let exact = std::mem::take(&mut self.resume.exact_position);
        if wanted != id
            || at <= 0.
            || (length > 0. && at >= length)
            || (!exact && (at < 2. || (length > 0. && at > length - 4.)))
        {
            return;
        }
        // The stream's moving window may never reach this timestamp while
        // paused. Use the same background preparation as a manual jump.
        self.wrapped.begin(Some(id), progress);
        self.seek(at);
    }

    // play_id records history before its caller installs the new queue. Wait
    // until both are final, then commit once without a timer or a second copy
    // of the full library. Direct saves and shutdown remain synchronous.
    pub(super) fn with_session_saves(&mut self, update: impl FnOnce(&mut Self)) {
        self.resume.in_frame = true;
        update(self);
        self.poll_session();
        self.resume.in_frame = false;
        self.flush_library_save();
    }

    pub(super) fn request_library_save(&mut self) {
        if self.saving {
            self.resume.needs_write = true;
            if !self.resume.in_frame {
                self.flush_library_save();
            }
        }
    }

    fn flush_library_save(&mut self) {
        if self.saving && std::mem::take(&mut self.resume.needs_write) {
            if let Err(e) = self.save_library() {
                self.status = format!("Could not save library: {e}");
                if let Some(ctx) = &self.repaint {
                    ctx.request_repaint();
                }
            }
        }
    }

    // A full save invalidates even checkpoints still being written. Refresh
    // playback fields only when the saved song is the one we are hearing.
    fn save_library(&mut self) -> Result<(), String> {
        let path = self
            .resume
            .path
            .as_deref()
            .ok_or("Missing data directory")?;
        let position = self.position();
        if let Some(s) = &mut self.library.session {
            if s.current == self.current
                && (self.waiting.is_none() || self.resume.position_for(self.current).is_some())
            {
                s.position = position;
                s.listening_progress = self.wrapped.progress(self.current);
            }
            s.generation = rand::random::<u64>().max(1);
        }
        let result = self.library.save_to(path);
        #[cfg(test)]
        if result.is_ok() {
            self.resume.full_writes += 1;
        }
        if result.is_err() {
            // No valid base for another checkpoint until a full save succeeds.
            if let Some(s) = &mut self.library.session {
                s.generation = 0;
            }
        }
        result
    }

    /// Check for changes every frame. Only structural changes need the queue.
    pub(super) fn poll_session(&mut self) {
        if self.saving && self.resume.writer.as_ref().is_some_and(Writer::failed) {
            self.save();
        }
        let Some(current) = self.current else {
            return;
        };
        // While another song is still loading there is no position worth saving.
        if self.waiting.is_some() && self.resume.position_for(self.current).is_none() {
            return;
        }
        let playing = self.playing();
        let paused = std::mem::replace(&mut self.resume.was_playing, playing) && !playing;
        // Compare live slices first. A large queue need not be cloned every frame.
        let structural = self.library.session.as_ref().is_none_or(|old| {
            old.current != self.current
                || old.cursor != self.cursor
                || old.manual_count != self.manual_count
                || old.shuffle != self.shuffle
                || old.repeat != self.repeat
                || old.queue != self.queue
                || old.before_shuffle != self.before_shuffle
        });
        if structural {
            self.save_session();
            return;
        }
        // A pending full save includes the exact position and listening
        // progress. A parallel checkpoint would target the old generation.
        if self.resume.needs_write {
            return;
        }
        let position = self.position();
        let progress = self.wrapped.progress(self.current);
        let old = self.library.session.as_mut().unwrap();
        if !paused
            && !progress.needs_save(old.listening_progress)
            && (old.position - position).abs() < SAVE_EVERY
        {
            return;
        }
        old.position = position;
        old.listening_progress = progress;
        if self.saving {
            // Legacy files get their first generation on the next full write.
            if old.generation == 0
                || !self.resume.submit(
                    Checkpoint::new(old, current, &self.library.listening),
                    self.repaint.as_ref(),
                )
            {
                self.save();
            }
        }
    }

    /// Save the exact position when the window closes.
    pub(super) fn save_session(&mut self) {
        // A queue can be built before pressing Play for the first time.
        if self.current.is_some() || !self.queue.is_empty() || self.library.session.is_some() {
            self.snapshot();
            self.prune_queued_songs();
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library() -> Library {
        let mut library = Library::default();
        for n in 0..3 {
            library.add(Track {
                path: format!("/none/{n}.mp3").into(),
                title: n.to_string(),
                artist: String::new(),
                album: String::new(),
                seconds: 180.0,
            });
        }
        library
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir()
            .join(format!("agadev-session-{}", rand::random::<u64>()))
            .join("library.json")
    }

    fn disk_app(mut lib: Library, path: &std::path::Path) -> App {
        lib.offline = true;
        lib.discord = false;
        let mut app = App::from_library(lib, false, String::new());
        app.muted = true;
        app.saving = true;
        app.resume.path = Some(path.to_owned());
        app
    }

    #[test]
    #[ignore = "requires audio output for muted synthetic clips"]
    fn playback_commits_history_and_final_cursor_once_per_transition() {
        let path = scratch();
        let mut lib = library();
        for track in &mut lib.tracks {
            track.path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
            track.seconds = 30.;
        }
        let mut app = disk_app(lib, &path);
        app.with_session_saves(|app| {
            assert!(app.start_list(vec![2, 1, 0], 1, false), "{}", app.status);
            assert!(!path.exists());
        });
        assert_eq!(app.resume.full_writes, 1);
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.history, [1]);
        assert_eq!(saved.session.unwrap().cursor, 1);
        let order = app.library.session.as_ref().unwrap().queue.as_ptr();
        app.with_session_saves(|app| app.next(false));
        assert_eq!(app.resume.full_writes, 2);
        assert_eq!(order, app.library.session.as_ref().unwrap().queue.as_ptr());
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.history, [0, 1]);
        let session = saved.session.unwrap();
        assert_eq!((session.current, session.cursor), (Some(0), 2));
        assert_eq!(session.queue, [2, 1, 0]);
        app.with_session_saves(|app| app.play_queue(2));
        assert_eq!(app.resume.full_writes, 3);
        app.with_session_saves(|_| {});
        assert_eq!(app.resume.full_writes, 3);
        app.audio.as_mut().unwrap().stop();
        app.resume.finish_writes();
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn edits_before_first_play_and_while_loading_keep_a_valid_session() {
        let path = scratch();
        let mut app = disk_app(library(), &path);
        app.with_session_saves(|app| {
            app.library.volume = 0.4;
            app.save();
            app.enqueue(0);
            app.enqueue(1);
        });
        assert_eq!(app.resume.full_writes, 1);
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.volume, 0.4);
        let session = saved.session.unwrap();
        assert_eq!(session.queue, [0, 1]);
        assert_eq!(session.manual_count, 2);
        assert!(session.current.is_none());
        app.current = Some(0);
        app.manual_count = 1;
        app.resume.pending = Some((0, 45.));
        app.save_session();
        app.with_session_saves(|app| {
            app.current = Some(1);
            app.waiting = Some(1);
            app.cursor = 1;
            app.library.toggle_favorite(2);
            app.save();
        });
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.favorites, [2]);
        let session = saved.session.unwrap();
        assert_eq!(
            (session.current, session.cursor, session.position),
            (Some(0), 0, 45.)
        );
        assert_eq!(app.resume.full_writes, 3);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn full_save_covers_pause_and_invalidates_an_older_checkpoint() {
        let path = scratch();
        let mut app = disk_app(library(), &path);
        app.current = Some(0);
        app.queue = vec![0, 1, 2];
        app.before_shuffle = Some(vec![0, 2, 1]);
        app.shuffle = true;
        app.resume.pending = Some((0, 12.));
        app.save_session();
        app.seek(22.);
        app.with_session_saves(|_| {});
        app.resume.finish_writes();
        assert_eq!(
            Library::load_from(&path).unwrap().session.unwrap().position,
            22.
        );
        app.resume.was_playing = true;
        app.with_session_saves(|app| {
            app.seek(24.25);
            app.library.listening.add(2026, 12, 0, 30, true);
            app.library.offsets.insert(0, 0.4);
            app.save();
            app.save();
        });
        assert_eq!(app.resume.full_writes, 2);
        assert!(app.resume.writer.is_none());
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.listening.play_count(0), 1);
        assert_eq!(saved.offsets[&0], 0.4);
        let session = saved.session.unwrap();
        assert_eq!(session.position, 24.25);
        assert_eq!(session.before_shuffle, app.before_shuffle);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn position_writes_are_small_and_latest_wins_without_rewriting_the_queue() {
        let path = scratch();
        let mut lib = library();
        for i in 3..3500 {
            lib.tracks.push(Track {
                path: format!("/none/{i}.mp3").into(),
                title: format!("Test song {i}"),
                ..lib.tracks[0].clone()
            });
        }
        lib.session = Some(Session {
            current: Some(0),
            position: 10.,
            queue: (0..3500).collect(),
            manual_count: 2,
            ..Default::default()
        });
        let mut app = App::from_library(lib, false, String::new());
        app.saving = true;
        app.resume.path = Some(path.clone());
        app.seek(15.);
        app.poll_session(); // Migrate a legacy library on the first change.
        let original = std::fs::read(&path).unwrap();
        let queue = app.library.session.as_ref().unwrap().queue.as_ptr();
        app.library.listening.add(2026, 12, 0, 30, true);
        for i in 4..=30 {
            app.seek(5. * i as f32);
            app.poll_session();
        }
        app.seek(151.5);
        app.resume.was_playing = true;
        app.poll_session(); // Pause saves even if fewer than five seconds passed.
        app.resume.finish_writes();
        assert_eq!(queue, app.library.session.as_ref().unwrap().queue.as_ptr());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let small = std::fs::read(path.with_file_name("progress.json")).unwrap();
        println!(
            "3500 tracks: library {} bytes, progress {} bytes",
            original.len(),
            small.len()
        );
        assert!(small.len() < 1024 && small.len() * 100 < original.len());
        let recovered = Library::load_from(&path).unwrap();
        assert_eq!(recovered.listening.play_count(0), 1);
        let mut restored = App::from_library(recovered, false, String::new());
        assert_eq!(restored.position(), 151.5);
        assert_eq!(restored.manual_count, 2);
        assert_eq!(restored.queue, app.queue);
        restored.saving = true;
        restored.resume.path = Some(path.clone());
        restored.seek(19.);
        restored.queue.swap(1, 2);
        restored.poll_session(); // Structural save supersedes the old checkpoint.
        let saved = Library::load_from(&path).unwrap();
        assert_eq!(saved.listening.play_count(0), 1);
        let session = saved.session.unwrap();
        assert_eq!(session.position, 19.);
        assert_eq!(session.queue, restored.queue);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn failed_background_write_falls_back_to_current_full_save() {
        let mut lib = library();
        lib.session = Some(Session {
            current: Some(1),
            position: 15.,
            queue: vec![1],
            ..Default::default()
        });
        let path = scratch();
        let mut app = App::from_library(lib, false, String::new());
        app.saving = true;
        app.resume.path = Some(path.clone());
        app.save_session();
        // A directory in place of the checkpoint prevents its atomic rename.
        std::fs::create_dir(path.with_file_name("progress.json")).unwrap();
        app.seek(33.);
        app.poll_session();
        let started = Instant::now();
        while Library::load_from(&path).unwrap().session.unwrap().position != 33. {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
            app.poll_session();
        }
        app.resume.finish_writes();
        assert!(app.status.is_empty());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn invalid_checkpoints_do_not_override_the_full_save() {
        let path = scratch();
        let mut lib = library();
        lib.session = Some(Session {
            generation: 39,
            current: Some(1),
            position: 22.,
            ..Default::default()
        });
        lib.save_to(&path).unwrap();
        for (id, at, generation) in [(1, -1., 39), (0, 77., 39), (1, 18., 38)] {
            let mut session = lib.session.clone().unwrap();
            session.generation = generation;
            session.position = at;
            let data = Checkpoint::new(&session, id, &lib.listening);
            std::fs::write(
                path.with_file_name("progress.json"),
                serde_json::to_vec(&data).unwrap(),
            )
            .unwrap();
            assert_eq!(
                Library::load_from(&path).unwrap().session.unwrap().position,
                22.
            );
        }
        for data in [b"{".to_vec(), vec![b' '; 70000]] {
            std::fs::write(path.with_file_name("progress.json"), data).unwrap();
            assert_eq!(
                Library::load_from(&path).unwrap().session.unwrap().position,
                22.
            );
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn comes_back_to_the_same_song_and_place() {
        let mut app = App::from_library(library(), false, String::new());
        app.queue = vec![2, 0, 1];
        app.cursor = 1;
        app.current = Some(0);
        app.repeat = Repeat::All;
        app.snapshot();
        app.library.session.as_mut().unwrap().position = 75.0;
        // Saved to disk and read back.
        let text = serde_json::to_string(&app.library).unwrap();
        let again = serde_json::from_str(&text).unwrap();
        let mut app = App::from_library(again, false, String::new());
        assert_eq!((app.current, app.cursor), (Some(0), 1));
        assert_eq!(app.queue, vec![2, 0, 1]);
        assert!(app.repeat == Repeat::All && !app.playing());
        assert_eq!((app.position(), app.duration()), (75.0, 180.0));
        app.seek(20.0);
        assert_eq!(app.position(), 20.0);
    }
    #[test]
    fn ignores_songs_that_are_gone() {
        let mut library = library();
        library.session = Some(Session {
            queue: vec![9, 1],
            current: Some(9),
            position: 30.0,
            ..Default::default()
        });
        let app = App::from_library(library, false, String::new());
        assert_eq!((app.current, app.queue.clone()), (None, vec![1]));
        assert_eq!(app.position(), 0.0);
    }
}
