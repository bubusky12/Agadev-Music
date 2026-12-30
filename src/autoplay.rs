//! Plan a single next song without modifying the queue, shuffle snapshot or
//! saved session. Only a successful playback transition commits the choice.
use super::*;
use std::collections::HashSet;

const RECENT: usize = 10;

enum Choice {
    Loading(mpsc::Receiver<Vec<Item>>),
    Ready(usize),
    Empty,
    Dismissed,
}

pub(super) struct Plan {
    seed: usize,
    offline: bool,
    region: String,
    choice: Choice,
}

impl Plan {
    fn new(seed: usize, lib: &Library, choice: Choice) -> Self {
        Self {
            seed,
            offline: lib.offline,
            region: lib.region.clone(),
            choice,
        }
    }
    fn matches(&self, app: &App) -> bool {
        app.current == Some(self.seed)
            && self.offline == app.library.offline
            && self.region == app.library.region
    }
}

// A deferred entry and a library track can share a video even if the title
// changed. Normalized titles also catch alternate uploads and linked files.
struct Played {
    ids: HashSet<usize>,
    titles: HashSet<String>,
    videos: HashSet<[u8; 11]>,
}

impl Played {
    fn new(app: &App) -> Self {
        let ids: HashSet<_> = app
            .queue
            .iter()
            .chain(app.library.history.iter().take(RECENT))
            .copied()
            .chain(app.current)
            .collect();
        let titles = ids
            .iter()
            .filter_map(|&id| app.library.queue_meta(id))
            .map(|(title, _)| link::normalized(title))
            .filter(|s| !s.is_empty())
            .collect();
        // Keep the fixed-length video IDs inline, without per-song allocations.
        let videos = ids
            .iter()
            .filter_map(|&id| app.library.queue_video(id))
            .filter_map(|video| video.as_bytes().try_into().ok())
            .collect();
        Self {
            ids,
            titles,
            videos,
        }
    }
}

fn meaningful(s: &str) -> bool {
    !s.trim().is_empty()
        && ![
            "Unknown artist",
            "Unknown album",
            "YouTube Music",
            "Local library",
        ]
        .iter()
        .any(|v| s.trim().eq_ignore_ascii_case(v))
}

impl App {
    // Never send a local artist, title, file path or playlist to the radio.
    // This is also the fallback when a radio has no suitable next item.
    fn collection_pick(&self, seed: usize, played: &Played) -> Option<usize> {
        let song = self.library.tracks.get(seed)?;
        let artist = meaningful(&song.artist).then(|| song.artist.trim().to_lowercase());
        let album = meaningful(&song.album).then(|| song.album.trim().to_lowercase());
        let together: HashSet<_> = self
            .library
            .playlists
            .iter()
            .filter(|p| p.tracks.contains(&seed))
            .flat_map(|p| p.tracks.iter().copied())
            .collect();
        let mut best = None;
        for (id, track) in self.library.tracks.iter().enumerate() {
            if played.ids.contains(&id) || track.path == song.path {
                continue;
            }
            let same_artist = artist
                .as_ref()
                .is_some_and(|name| *name == track.artist.trim().to_lowercase());
            let same_album = album
                .as_ref()
                .is_some_and(|name| *name == track.album.trim().to_lowercase());
            let same_list = together.contains(&id);
            if !(same_artist || same_album || same_list)
                || played.titles.contains(&link::normalized(&track.title))
            {
                continue;
            }
            let score = (
                same_artist,
                same_album,
                same_list,
                self.library.favorites.contains(&id),
                rand::random::<u32>(),
            );
            if best.as_ref().is_some_and(|(old, _)| *old >= score) {
                continue;
            }
            // An online entry is eligible offline only when its file exists.
            // Local songs stay in the local collection even in online mode.
            let video = stream::id_ref(&track.path);
            if video.is_some_and(|v| {
                played.videos.contains(v.as_bytes()) || stream::id_ref(&song.path).is_none()
            }) {
                continue;
            }
            if video.is_none() || self.library.offline {
                if !stream::real(&track.path).is_file() {
                    continue;
                }
            } else if video.is_some_and(|v| self.failed.contains(v)) {
                continue;
            }
            best = Some((score, id));
        }
        best.map(|(_, id)| id)
    }

    fn recommend(&mut self, seed: usize, rows: &[Item]) -> Choice {
        let played = Played::new(self);
        if !self.library.offline {
            for row in rows {
                if !row.song()
                    || !stream::video_id(&row.id)
                    || self.failed.contains(&row.id)
                    || played.videos.contains(row.id.as_bytes())
                    || played.titles.contains(&link::normalized(&row.title))
                {
                    continue;
                }
                if let Some(id) = self.catalog_track(row).filter(|i| !played.ids.contains(i)) {
                    return Choice::Ready(id);
                }
            }
        }
        self.collection_pick(seed, &played)
            .map_or(Choice::Empty, Choice::Ready)
    }

    fn autoplay_seed(&self) -> Option<usize> {
        let seed = self.current?;
        (self.library.smart_autoplay
            && self.repeat == Repeat::Off
            && self.b.is_none()
            && self.waiting.is_none()
            && !self.reconnecting()
            && self.queue.get(self.cursor) == Some(&seed)
            && self.upcoming_start() == self.queue.len()
            && self.library.tracks.get(seed).is_some())
        .then_some(seed)
    }

    pub(super) fn autoplay_pick(&self) -> Option<usize> {
        self.autoplay_seed()?;
        let plan = self.autoplay.as_ref().filter(|p| p.matches(self))?;
        match plan.choice {
            Choice::Ready(id) => Some(id),
            _ => None,
        }
    }

    pub(super) fn upcoming_id(&self) -> Option<usize> {
        self.queue
            .get(self.upcoming_start())
            .copied()
            .or_else(|| self.autoplay_pick())
    }

    pub(super) fn dismiss_autoplay(&mut self) {
        self.autoplay = self
            .current
            .map(|id| Plan::new(id, &self.library, Choice::Dismissed));
    }

    pub(super) fn autoplay_switch(&mut self, ui: &mut egui::Ui) {
        if ui
            .checkbox(&mut self.library.smart_autoplay, "Smart Autoplay")
            .on_hover_text("Putar lagu serupa setelah lagu terakhir dalam antrean.")
            .changed()
        {
            self.autoplay = None;
            self.refresh_prefetch();
            self.save();
        }
    }

    pub(super) fn autoplay_hint(&self) -> Option<&'static str> {
        if !self.library.smart_autoplay
            || self.current.is_none()
            || self.upcoming_start() < self.queue.len()
        {
            return None;
        }
        if self.b.is_some() || self.repeat != Repeat::Off {
            return Some("Nonaktif selama pengulangan.");
        }
        match self.autoplay.as_ref().map(|p| &p.choice) {
            Some(Choice::Loading(_)) => Some("Mencari lagu serupa…"),
            Some(Choice::Empty) => Some("Belum ada lagu serupa."),
            Some(Choice::Dismissed) => Some("Berhenti setelah lagu ini."),
            _ => None,
        }
    }

    // Called on the UI thread. A stale worker has no way to start playback,
    // even if it finishes after Clear, a new song, or a switch to offline.
    pub(super) fn poll_autoplay(&mut self, ctx: &egui::Context) {
        if let Some(plan) = &self.autoplay {
            if matches!(plan.choice, Choice::Dismissed) && self.current == Some(plan.seed) {
                return;
            }
            if !plan.matches(self) || self.autoplay_seed().is_none() {
                self.autoplay = None;
                self.refresh_prefetch();
            }
        }
        let Some(seed) = self.autoplay_seed() else {
            return;
        };
        if self.autoplay.is_none() && self.playing() {
            let video =
                stream::id_of(&self.library.tracks[seed].path).filter(|_| !self.library.offline);
            let choice = if let Some(video) = video {
                let region = self.library.region.clone();
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let rows = music::radio::related(&video, &region).unwrap_or_default();
                    if tx.send(rows).is_ok() {
                        ctx.request_repaint();
                    }
                });
                Choice::Loading(rx)
            } else {
                self.recommend(seed, &[])
            };
            self.autoplay = Some(Plan::new(seed, &self.library, choice));
        }
        self.finish_recommendation(seed, false);
    }

    fn finish_recommendation(&mut self, seed: usize, at_end: bool) {
        let Some(plan) = self.autoplay.as_ref().filter(|p| p.matches(self)) else {
            return;
        };
        let Choice::Loading(rx) = &plan.choice else {
            return;
        };
        let rows = match rx.try_recv() {
            Ok(rows) => rows,
            Err(mpsc::TryRecvError::Empty) if !at_end => return,
            Err(_) => vec![],
        };
        let choice = self.recommend(seed, &rows);
        self.autoplay = Some(Plan::new(seed, &self.library, choice));
    }

    pub(super) fn play_recommendation(&mut self, automatic: bool) {
        let Some(seed) = self.autoplay_seed() else {
            return;
        };
        if self.autoplay.is_none()
            || self
                .autoplay
                .as_ref()
                .is_some_and(|p| !p.matches(self) && !matches!(p.choice, Choice::Dismissed))
        {
            let choice = self.recommend(seed, &[]);
            self.autoplay = Some(Plan::new(seed, &self.library, choice));
        }
        self.finish_recommendation(seed, automatic);
        let Some(id) = self.autoplay_pick() else {
            return;
        };
        if !self.play_id(id) {
            self.dismiss_autoplay();
            self.refresh_prefetch();
            return;
        }
        self.cursor = self.queue.len();
        self.queue.push(id);
        self.manual_count = 0;
        if let Some(original) = &mut self.before_shuffle {
            original.push(id);
        }
        self.refresh_prefetch();
    }
}

#[cfg(test)]
#[path = "autoplay_tests.rs"]
mod tests;
