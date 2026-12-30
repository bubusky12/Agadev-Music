//! Previous orders share the library's track and lazy catalog IDs. History
//! never holds an audio buffer, a download job, or a copy of the catalog.
use super::*;

const LIMIT: usize = 5;
pub(super) const MAX_NAME: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    Current,
    History,
    Favorites,
}

/// User-named snapshots are independent of the automatically rotated list.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Favorite {
    pub(super) name: String,
    pub(super) entry: Entry,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Entry {
    pub(super) session: Session,
    pub(super) saved_at: String,
}

impl Entry {
    fn new(session: Session) -> Self {
        let now = wrapped::local_date();
        let saved_at = format!(
            "{:02}/{:02}  {:02}:{:02}",
            now.day(),
            u8::from(now.month()),
            now.hour(),
            now.minute()
        );
        Self { session, saved_at }
    }

    fn validate(&mut self, library: &Library) -> bool {
        let s = &mut self.session;
        s.validate(library);
        !s.queue.is_empty()
            && s.current
                .is_none_or(|id| s.queue.get(s.cursor) == Some(&id))
    }
}

impl Library {
    pub(super) fn validate_queue_history(&mut self) {
        let mut history = std::mem::take(&mut self.queue_history);
        history.retain_mut(|entry| entry.validate(self));
        history.truncate(LIMIT);
        self.queue_history = history;
        let mut favorites = std::mem::take(&mut self.favorite_queues);
        favorites.retain_mut(|f| f.entry.validate(self));
        self.favorite_queues = favorites;
    }

    pub(super) fn queue_name_taken(&self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        self.favorite_queues
            .iter()
            .any(|f| f.name.to_lowercase() == key)
    }
}

impl App {
    pub(super) fn current_queue(&self) -> Session {
        let mut session = Session::default();
        self.write_session(&mut session);
        session
    }

    pub(super) fn remember_queue(&mut self, session: Session) {
        if session.queue.is_empty() {
            return;
        }
        let history = &mut self.library.queue_history;
        // Revisit a list several times and keep its most recent stopping point.
        history.retain(|entry| {
            let old = &entry.session;
            old.queue != session.queue
                || old.manual_count != session.manual_count
                || old.before_shuffle != session.before_shuffle
                || old.shuffle != session.shuffle
                || old.repeat != session.repeat
        });
        history.truncate(LIMIT - 1);
        history.insert(0, Entry::new(session));
    }

    /// None snapshots the live queue. Saving from history leaves it in place.
    pub(super) fn save_favorite_queue(&mut self, source: Option<usize>, name: &str) {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME || self.library.queue_name_taken(name)
        {
            return;
        }
        let session = match source {
            Some(index) => {
                let Some(entry) = self.library.queue_history.get(index) else {
                    return;
                };
                entry.session.clone()
            }
            None => self.current_queue(),
        };
        if session.queue.is_empty() {
            return;
        }
        self.library.favorite_queues.insert(
            0,
            Favorite {
                name: name.to_owned(),
                entry: Entry::new(session),
            },
        );
        self.queue_tab = Tab::Favorites;
        self.save();
    }

    pub(super) fn remove_favorite_queue(&mut self, index: usize) {
        if index < self.library.favorite_queues.len() {
            self.library.favorite_queues.remove(index);
            self.prune_queued_songs();
            self.save();
        }
    }

    pub(super) fn restore_favorite_queue(&mut self, index: usize) {
        if let Some(favorite) = self.library.favorite_queues.get(index) {
            // Edits and playback after restoring must leave the saved version intact.
            self.activate_queue(favorite.entry.session.clone());
        }
    }

    pub(super) fn restore_queue(&mut self, index: usize) {
        if index >= self.library.queue_history.len() {
            return;
        }
        let entry = self.library.queue_history.remove(index);
        self.activate_queue(entry.session);
    }

    fn activate_queue(&mut self, session: Session) {
        let play = self.playing() || self.waiting.is_some();
        self.remember_queue(self.current_queue());

        // A late download, reconnect or video handoff belongs to the old order.
        self.video.reset();
        self.connection = None;
        self.waiting = None;
        self.autoplay = None;
        self.a = None;
        self.b = None;
        self.failed_fade = false;
        if let Some(audio) = &mut self.audio {
            audio.stop();
            audio.duration = 0.;
        }
        self.lyrics_online = Default::default();
        self.lyrics.replace(Vec::new());
        self.lyric_index = None;
        self.use_session(session, true);
        self.queue_tab = Tab::Current;
        self.refresh_prefetch();
        if let Some(id) = self.current {
            if play {
                self.play_id(id);
            } else {
                let path = stream::real(&self.library.tracks[id].path);
                self.lyrics.replace(model::local_lyrics(&path));
            }
        }
        self.save_session();
    }

    pub(super) fn clear_queue_history(&mut self) {
        self.library.queue_history.clear();
        self.prune_queued_songs();
        self.save();
    }
}
