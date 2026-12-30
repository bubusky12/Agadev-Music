//! A page-sized snapshot. Queue-only handles are never listening signals.
use crate::{link, stream, Library};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 12;

#[derive(Default)]
pub(crate) struct Picks {
    pub replay: Vec<usize>,
    pub artists: Vec<usize>,
    pub seeds: Vec<usize>,
}

pub(super) fn artist_key(artist: &str) -> Option<String> {
    let key = link::normalized(artist);
    match key.as_str() {
        "" | "unknown" | "unknown artist" | "various artists" | "youtube" | "youtube music"
        | "local library" => None,
        _ => Some(key),
    }
}

pub(crate) fn identity(title: &str, artist: &str) -> Option<(String, String)> {
    let artist = artist_key(artist)?;
    let title = link::normalized(title);
    (!title.is_empty() && title != "unknown title").then_some((title, artist))
}

pub(crate) fn picks(lib: &Library) -> Picks {
    let recent: HashMap<_, _> = lib
        .history
        .iter()
        .copied()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let liked: HashSet<_> = lib.favorites.iter().copied().collect();
    let mut ranked = Vec::new();
    for id in 0..lib.tracks.len() {
        let plays = lib.listening.play_count(id);
        let position = recent.get(&id).copied().unwrap_or(usize::MAX);
        let favorite = liked.contains(&id);
        if plays > 0 || position != usize::MAX || favorite {
            ranked.push((Reverse(plays), position, !favorite, id));
        }
    }
    ranked.sort_unstable();

    let mut accept = distinct_playable(lib);
    let replay = ranked
        .into_iter()
        .map(|(_, _, _, id)| id)
        .filter(|&id| accept(id))
        .take(LIMIT)
        .collect();
    let mut out = Picks {
        replay,
        ..Default::default()
    };
    let preferred: HashSet<_> = out
        .replay
        .iter()
        .chain(&lib.favorites)
        .filter_map(|&id| artist_key(&lib.tracks.get(id)?.artist))
        .collect();
    if !preferred.is_empty() {
        out.artists = lib
            .tracks
            .iter()
            .enumerate()
            .rev()
            .filter(|(id, t)| {
                !out.replay.contains(id)
                    && artist_key(&t.artist).is_some_and(|key| preferred.contains(&key))
                    && accept(*id)
            })
            .map(|(id, _)| id)
            .take(LIMIT)
            .collect();
    }

    if !lib.offline {
        let mut online = out
            .replay
            .iter()
            .copied()
            .filter(|&id| stream::id_ref(&lib.tracks[id].path).is_some());
        if let Some(first) = online.next() {
            out.seeds.push(first);
            let artist = artist_key(&lib.tracks[first].artist);
            let fallback = online.clone().next();
            let different = online.find(|&id| {
                artist_key(&lib.tracks[id].artist).is_some_and(|other| Some(other) != artist)
            });
            out.seeds.extend(different.or(fallback));
        }
    }
    out
}

// Check files only for contenders. A missing copy must not hide a playable
// duplicate further down the list. Daily Mix also gets IDs from older saves.
pub(super) fn distinct_playable(lib: &Library) -> impl FnMut(usize) -> bool + '_ {
    let mut videos = HashSet::<&str>::new();
    let mut songs = HashSet::new();
    let mut accepted = HashSet::new();
    move |id: usize| {
        let Some(track) = lib.tracks.get(id) else {
            return false;
        };
        let video = stream::id_ref(&track.path);
        if accepted.contains(&id)
            || track.title.trim().is_empty()
            || video.is_some_and(|v| videos.contains(v))
        {
            return false;
        }
        let key = identity(&track.title, &track.artist);
        if key.as_ref().is_some_and(|k| songs.contains(k)) {
            return false;
        }
        let available = match video {
            Some(_) => !lib.offline || stream::real(&track.path).is_file(),
            None => track.path.is_file(),
        };
        if !available {
            return false;
        }
        accepted.insert(id);
        videos.extend(video);
        songs.extend(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;

    fn add(lib: &mut Library, title: &str, artist: &str, plays: u64) {
        let id = lib.tracks.len();
        lib.tracks.push(Track {
            path: stream::path_for(&format!("mix{id:08}")).unwrap(),
            title: title.into(),
            artist: artist.into(),
            album: "YouTube Music".into(),
            seconds: 180.,
        });
        for _ in 0..plays {
            lib.listening.add(2026, 1, id, 90, true);
        }
    }

    #[test]
    fn counts_across_years_win_over_recency_and_radio_varies_artists() {
        let mut lib = Library::default();
        add(&mut lib, "First", "Group A", 2);
        add(&mut lib, "Second", "GROUP A", 2);
        add(&mut lib, "Third", "Group B", 1);
        add(&mut lib, "Fourth", "Group C", 1);
        lib.listening.add(2025, 12, 0, 90, true);
        lib.history = vec![2, 1];
        lib.favorites = vec![3];
        let p = picks(&lib);
        assert_eq!(p.replay, [0, 1, 2, 3]);
        assert_eq!(p.seeds, [0, 2]);
    }

    #[test]
    fn history_and_likes_help_new_listeners_without_duplicate_or_unrelated_songs() {
        let mut lib = Library::default();
        add(&mut lib, "New day", "The Trio", 0);
        add(&mut lib, "Favorite", "YouTube Music", 0);
        add(&mut lib, "NEW-DAY!", "the trio", 0);
        add(&mut lib, "Next day", "THE TRIO", 0);
        add(&mut lib, "Other", "YouTube Music", 0);
        add(&mut lib, "Renamed", "The Trio", 0);
        lib.tracks[5].path = lib.tracks[0].path.clone();
        assert!(picks(&lib).replay.is_empty());
        lib.history = vec![99, 0];
        lib.favorites = vec![1, 99];
        let p = picks(&lib);
        assert_eq!(p.replay, [0, 1]);
        assert_eq!(p.artists, [3]);
        assert_eq!(p.seeds, [0, 1]);
    }

    #[test]
    fn missing_files_do_not_hide_available_local_copies_or_generate_radio_seeds() {
        let mut lib = Library::default();
        add(&mut lib, "A song", "Group", 3);
        add(&mut lib, "A song", "Group", 1);
        lib.tracks[0].path = "tests/missing-for-you.m4a".into();
        lib.tracks[1].path = "tests/tone-plain.m4a".into();
        for offline in [true, false] {
            lib.offline = offline;
            let p = picks(&lib);
            assert_eq!(p.replay, [1]);
            assert!(p.seeds.is_empty());
        }
    }

    #[test]
    fn both_shelves_are_bounded_and_disjoint_even_for_a_single_artist() {
        let mut lib = Library::default();
        for i in 0..50 {
            add(&mut lib, &format!("Track {i}"), "Group", 1);
        }
        let p = picks(&lib);
        assert_eq!(p.replay.len(), LIMIT);
        assert_eq!(p.artists.len(), LIMIT);
        assert!(p.artists.iter().all(|id| !p.replay.contains(id)));
        assert_eq!(p.seeds, [0, 1]);
    }
}
