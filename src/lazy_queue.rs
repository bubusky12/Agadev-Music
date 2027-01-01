//! Catalog rows are short-lived. Keep just enough information to display, shuffle
//! and restore the unplayed part of the queue after leaving the catalog page.
use super::*;
use std::collections::{HashMap, HashSet};

#[cfg(test)]
#[path = "lazy_queue_tests.rs"]
mod tests;

// Keep queue-only handles in a separate range, outside normal library indices.
// They must exist in queued_songs. Current, history, playlists and lyrics always
// use real library indices. An older player filters unknown queue IDs on load.
const FIRST_QUEUED: usize = 1 << 31;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Song {
    id: Box<str>,
    title: Box<str>,
    artist: Box<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover: Option<Box<str>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    video: bool,
    #[serde(default, skip_serializing_if = "unknown_duration")]
    pub(super) seconds: f32,
}

fn unknown_duration(seconds: &f32) -> bool {
    *seconds <= 0.
}

fn artist(name: &str) -> &str {
    if name.is_empty() {
        "YouTube Music"
    } else {
        name
    }
}

fn catalog_cover(url: &str) -> Option<&str> {
    (url.contains("googleusercontent.com") || url.contains("ggpht.com")).then_some(url)
}

impl Library {
    pub(super) fn queue_meta(&self, id: usize) -> Option<(&str, &str)> {
        if let Some(t) = self.tracks.get(id) {
            return Some((&t.title, &t.artist));
        }
        let song = self.queued_songs.get(&id)?;
        Some((&song.title, &song.artist))
    }

    pub(super) fn queue_video(&self, id: usize) -> Option<&str> {
        if let Some(t) = self.tracks.get(id) {
            return stream::id_ref(&t.path);
        }
        Some(&self.queued_songs.get(&id)?.id)
    }

    pub(super) fn queue_cover(&self, id: usize) -> Option<art::Key> {
        if let Some(t) = self.tracks.get(id) {
            return Some(stream::cover(&t.path));
        }
        Some(stream::video_cover(self.queue_video(id)?))
    }

    fn remember_catalog(&mut self, video_id: &str, video: bool, cover: Option<&str>) {
        // A sparse listing must not undo an earlier positive video match.
        self.video_kinds
            .entry(video_id.into())
            .and_modify(|v| *v |= video)
            .or_insert(video);
        if let Some(url) = cover {
            self.covers.insert(video_id.into(), url.into());
        }
    }

    pub(super) fn validate_queued_songs(&mut self) {
        self.queued_songs.retain(|&id, s| {
            id >= FIRST_QUEUED && id >= self.tracks.len() && stream::video_id(&s.id)
        });
    }
}

impl App {
    /// Look up only the streams on this page. Local links and matching files still win.
    /// Reuse queue IDs for requests carried over from the previous list.
    pub(super) fn catalog_order(&mut self, item: &Item, selected: usize) -> (Vec<usize>, usize) {
        // A new queue from a customized Home follows the visible shelves.
        // Other pages and already playing queues retain their original order.
        let ordered =
            if self.route == Some(Request::Home) && !self.library.home_layout.shelves.is_empty() {
                let rows = self.results.clone();
                Some(self.home_groups(&rows))
            } else {
                None
            };
        let rows = &self.results;
        let entries: Box<dyn Iterator<Item = &Item>> = match &ordered {
            Some(groups) => Box::new(groups.iter().flatten().map(|&i| &rows[i])),
            None => Box::new(rows.iter()),
        };
        // Bound the temporary index by this page even for a large old library.
        let mut known: HashMap<&str, Option<usize>> = HashMap::new();
        if !self.library.offline && stream::cache_dir().is_some() {
            let streams = self.library_index.streams(&self.library.tracks);
            for row in self.results.iter() {
                if row.id != item.id && row.song() && stream::video_id(&row.id) {
                    known.insert(&row.id, streams.find(&row.id));
                }
            }
        }
        if !known.is_empty() {
            for (&id, s) in &self.library.queued_songs {
                if let Some(slot) = known.get_mut(s.id.as_ref()) {
                    slot.get_or_insert(id);
                }
            }
        }
        let mut next = FIRST_QUEUED.max(self.library.tracks.len());
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        let mut online = Vec::new();
        for row in entries {
            let id = if row.id == item.id {
                selected
            } else if let Some(local) = self.local_match(row) {
                local
            } else if let Some(slot) = known.get_mut(row.id.as_str()).filter(|_| row.song()) {
                let id = *slot.get_or_insert_with(|| {
                    while self.library.queued_songs.contains_key(&next) {
                        next += 1;
                    }
                    let free = next;
                    next += 1;
                    free
                });
                online.push((id, row));
                id
            } else {
                continue;
            };
            if seen.insert(id) {
                ids.push(id);
            }
        }
        for (id, row) in online {
            let video = row.kind == Kind::Video;
            let cover = catalog_cover(&row.image);
            if id < self.library.tracks.len() {
                self.library.remember_catalog(&row.id, video, cover);
                continue;
            }
            let song = self.library.queued_songs.entry(id).or_insert_with(|| Song {
                id: row.id.as_str().into(),
                title: row.title.as_str().into(),
                artist: artist(link::artist_of(row)).into(),
                cover: None,
                video: false,
                seconds: 0.,
            });
            song.video |= video;
            if let Some(url) = cover {
                song.cover = Some(url.into());
            }
        }
        let position = ids.iter().position(|&i| i == selected).unwrap_or_else(|| {
            ids.insert(0, selected);
            0
        });
        (ids, position)
    }

    /// During a fetch the last successful session can still be saved. Keep its
    /// handles valid until the next structural save replaces that snapshot.
    pub(super) fn prune_queued_songs(&mut self) {
        if self.library.queued_songs.is_empty() {
            return;
        }
        let handles = |&id: &usize| (id >= FIRST_QUEUED).then_some(id);
        let mut used: HashSet<_> = self.queue.iter().filter_map(handles).collect();
        if let Some(session) = self
            .library
            .session
            .as_ref()
            .filter(|s| s.queue != self.queue)
        {
            used.extend(session.queue.iter().filter_map(handles));
        }
        for entry in self
            .library
            .queue_history
            .iter()
            .chain(self.library.favorite_queues.iter().map(|f| &f.entry))
        {
            used.extend(entry.session.queue.iter().filter_map(handles));
        }
        self.library.queued_songs.retain(|id, _| used.contains(id));
    }

    pub(super) fn resolve_queued(&mut self, id: usize) -> Option<usize> {
        if id < self.library.tracks.len() {
            return Some(id);
        }
        let song = self.library.queued_songs.get(&id)?;
        let path = stream::path_for(&song.id)?;
        let song = self.library.queued_songs.remove(&id)?;
        self.library
            .remember_catalog(&song.id, song.video, song.cover.as_deref());
        let real = self.library.tracks.len();
        self.library.tracks.push(Track {
            path,
            title: song.title.into(),
            artist: song.artist.into(),
            album: "YouTube Music".into(),
            seconds: song.seconds,
        });
        let replace = |ids: &mut Vec<usize>| {
            for slot in ids {
                if *slot == id {
                    *slot = real;
                }
            }
        };
        replace(&mut self.queue);
        if let Some(q) = &mut self.before_shuffle {
            replace(q);
        }
        for old in self.library.session.iter_mut().chain(
            self.library
                .queue_history
                .iter_mut()
                .chain(
                    self.library
                        .favorite_queues
                        .iter_mut()
                        .map(|f| &mut f.entry),
                )
                .map(|e| &mut e.session),
        ) {
            replace(&mut old.queue);
            if let Some(q) = &mut old.before_shuffle {
                replace(q);
            }
        }
        Some(real)
    }

    /// A direct click or manual request can refer to a still-deferred song.
    pub(super) fn online_track(&mut self, item: &Item, by: &str) -> Option<usize> {
        if self.library.offline || !item.song() {
            return None;
        }
        if !stream::video_id(&item.id) {
            return None;
        }
        let existing = self
            .library_index
            .streams(&self.library.tracks)
            .find(&item.id);
        let queued = self
            .library
            .queued_songs
            .iter()
            .find_map(|(&id, song)| (song.id.as_ref() == item.id).then_some(id));
        let id = if let Some(id) = queued {
            self.resolve_queued(id)?
        } else if let Some(i) = existing {
            i
        } else {
            self.library.tracks.push(Track {
                path: stream::path_for(&item.id)?,
                title: item.title.clone(),
                artist: artist(by).into(),
                album: "YouTube Music".into(),
                seconds: 0.,
            });
            self.library.tracks.len() - 1
        };
        self.library.remember_catalog(
            &item.id,
            item.kind == Kind::Video,
            catalog_cover(&item.image),
        );
        Some(id)
    }
}
