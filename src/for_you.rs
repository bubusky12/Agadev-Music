//! An Explore page, independent of playback, the autoplay plan and public catalog cache.
use super::*;
use crate::for_you_rank::{identity, picks, Picks};
use std::{collections::HashSet, sync::Arc};

const PER_SEED: usize = 12;

#[cfg(test)]
#[path = "for_you_tests.rs"]
mod tests;

pub(super) struct Mix {
    pub picks: Arc<Picks>,
    pub daily: Option<daily_mix::View>,
    pub failed: bool,
    next: usize,
}

impl Mix {
    fn new(library: &Library) -> Self {
        Self {
            picks: Arc::new(picks(library)),
            daily: None,
            failed: false,
            next: 0,
        }
    }

    fn seed<'a>(&self, library: &'a Library) -> Option<&'a Track> {
        library.tracks.get(*self.picks.seeds.get(self.next)?)
    }

    // Filter before publishing results. The catalog queue uses every item, even
    // those outside the viewport. A repeated song must not enter it twice.
    fn append(&self, library: &Library, existing: &[Item], rows: &[Item]) -> Arc<[Item]> {
        let Some(seed) = self.seed(library) else {
            return existing.into();
        };
        let mut videos = HashSet::new();
        let mut names = HashSet::new();
        let local = &self.picks;
        for &id in local.replay.iter().chain(&local.artists) {
            if let Some(t) = library.tracks.get(id) {
                videos.extend(stream::id_ref(&t.path));
                names.extend(identity(&t.title, &t.artist));
            }
        }
        for row in existing {
            videos.insert(&row.id);
            names.extend(identity(&row.title, link::artist_of(row)));
        }
        let heading = format!("Mirip dengan {}", seed.title);
        let mut results = existing.to_vec();
        for row in rows {
            if !row.song()
                || !stream::video_id(&row.id)
                || row.title.trim().is_empty()
                || !videos.insert(&row.id)
                || identity(&row.title, link::artist_of(row)).is_some_and(|k| !names.insert(k))
            {
                continue;
            }
            let mut item = row.clone();
            item.shelf.clone_from(&heading);
            results.push(item);
            if results.len() - existing.len() == PER_SEED {
                break;
            }
        }
        results.into()
    }
}

impl App {
    pub(super) fn request_for_you(&mut self, ctx: &egui::Context) {
        self.for_you = Some(Mix::new(&self.library));
        self.next_station(ctx);
    }

    // One request at a time. Leaving the page drops the catalog receiver,
    // so late replies cannot replace another page or start a second request.
    fn next_station(&mut self, ctx: &egui::Context) {
        if self.library.offline {
            return;
        }
        let Some(video) = self
            .for_you
            .as_ref()
            .and_then(|mix| mix.seed(&self.library))
            .and_then(|track| stream::id_of(&track.path))
        else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let region = self.library.region.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let rows = music::radio::related(&video, &region).map(Into::into);
            if tx.send(rows).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn receive_for_you(&mut self, ctx: &egui::Context, reply: metadata_cache::Reply) {
        let Some(mix) = &mut self.for_you else { return };
        if self.library.offline {
            return;
        }
        match reply {
            Ok(rows) => self.results = mix.append(&self.library, &self.results, &rows),
            Err(_) => mix.failed = true,
        }
        mix.next += 1;
        self.next_station(ctx);
    }
}
