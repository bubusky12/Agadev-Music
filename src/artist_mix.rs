//! Mix existing library tracks by their full artist credit. Splitting on
//! punctuation would also split band names and change the library's grouping.
use crate::for_you_rank::{artist_key, distinct_playable};
use crate::{stream, Library};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

pub(crate) const MAX_ARTISTS: usize = 5;
pub(crate) const LIMIT: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Artist {
    pub key: String,
    pub name: String,
}

// List the cache at most once offline. Leave file existence checks to
// distinct_playable so opening the picker never probes every library path.
fn cached_videos() -> HashSet<String> {
    let Some(entries) = stream::store_dir().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let video = name.to_str()?.strip_suffix(".m4a")?;
            stream::video_id(video).then(|| video.to_owned())
        })
        .collect()
}

fn candidates(lib: &Library) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut cached = None;
    lib.tracks
        .iter()
        .enumerate()
        .filter_map(move |(id, track)| {
            if track.title.trim().is_empty() {
                return None;
            }
            if lib.offline {
                if let Some(video) = stream::id_ref(&track.path) {
                    if !cached.get_or_insert_with(cached_videos).contains(video) {
                        return None;
                    }
                }
            }
            Some((id, artist_key(&track.artist)?))
        })
}

pub(crate) fn artists(lib: &Library) -> Vec<Artist> {
    #[derive(Default, PartialEq, Eq, PartialOrd, Ord)]
    struct Rank {
        favorites: usize,
        plays: u64,
        recency: usize,
    }

    let favorites: HashSet<_> = lib.favorites.iter().copied().collect();
    let recent: HashMap<_, _> = lib
        .history
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &id)| (id, i + 1))
        .collect();
    let mut groups = HashMap::new();
    for (id, key) in candidates(lib) {
        let (_, rank) = groups
            .entry(key)
            .or_insert_with(|| (lib.tracks[id].artist.trim(), Rank::default()));
        rank.favorites += usize::from(favorites.contains(&id));
        rank.plays = rank.plays.saturating_add(lib.listening.play_count(id));
        rank.recency = rank.recency.max(recent.get(&id).copied().unwrap_or(0));
    }
    let mut ranked: Vec<_> = groups
        .into_iter()
        .map(|(key, (name, rank))| (Reverse(rank), key, name))
        .collect();
    ranked.sort_unstable();
    ranked
        .into_iter()
        .map(|(_, key, name)| Artist {
            key,
            name: name.into(),
        })
        .collect()
}

pub(crate) fn generate(lib: &Library, keys: &[String], seed: u64) -> Vec<usize> {
    let mut slots = HashMap::new();
    for key in keys {
        let next = slots.len();
        if next == MAX_ARTISTS {
            break;
        }
        slots.entry(key.as_str()).or_insert(next);
    }
    if slots.is_empty() {
        return Vec::new();
    }
    let mut pools = vec![Vec::new(); slots.len()];
    for (id, key) in candidates(lib) {
        if let Some(&slot) = slots.get(key.as_str()) {
            pools[slot].push(id);
        }
    }
    let mut rng = StdRng::seed_from_u64(seed);
    pools.shuffle(&mut rng);
    for pool in &mut pools {
        pool.shuffle(&mut rng);
    }

    // A rejected duplicate or missing copy never costs an artist their turn.
    let mut accept = distinct_playable(lib);
    let mut pools: Vec<_> = pools.into_iter().map(Vec::into_iter).collect();
    let mut ids = Vec::with_capacity(LIMIT);
    loop {
        let before = ids.len();
        for pool in &mut pools {
            if let Some(id) = pool.find(|&id| accept(id)) {
                ids.push(id);
                if ids.len() == LIMIT {
                    return ids;
                }
            }
        }
        if ids.len() == before {
            return ids;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;

    fn add(lib: &mut Library, artist: &str) {
        let id = lib.tracks.len();
        lib.tracks.push(Track {
            path: stream::path_for(&format!("amix{id:07}")).unwrap(),
            title: format!("Track {id}"),
            artist: artist.into(),
            album: String::new(),
            seconds: 120.,
        });
    }

    #[test]
    fn ranks_personal_artists_then_sorts_the_rest_and_preserves_full_credits() {
        let mut lib = Library::default();
        for name in [
            "Blue",
            "Zulu",
            "  Red & Gold ",
            "RED-GOLD",
            "Red",
            "Amber",
            "Green",
            "Unknown artist",
            "YouTube Music",
            "Various Artists",
            "  ",
            "Aster",
        ] {
            add(&mut lib, name);
        }
        lib.favorites = vec![1, 99];
        lib.history = vec![6, 4, 100];
        lib.listening.add(2025, 3, 2, 80, true);
        lib.listening.add(2026, 8, 3, 80, true);
        lib.listening.add(2026, 7, 0, 80, true);
        let names = artists(&lib);
        assert_eq!(
            names.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            [
                "Zulu",
                "Red & Gold",
                "Blue",
                "Green",
                "Red",
                "Amber",
                "Aster"
            ]
        );
        assert_eq!(names[1].key, "red gold");
        assert_eq!(generate(&lib, &["red".into()], 0), [4]);
        let mut joint = generate(&lib, std::slice::from_ref(&names[1].key), 0);
        joint.sort_unstable();
        assert_eq!(joint, [2, 3]);
    }

    #[test]
    fn seeded_rounds_are_balanced_bounded_and_ignore_duplicate_selections() {
        let mut lib = Library::default();
        for _ in 0..20 {
            for artist in ["A", "B", "C", "D", "E", "F"] {
                add(&mut lib, artist);
            }
        }
        let keys = ["a", "b", "b", "c", "d", "e", "f"].map(str::to_owned);
        let ids = generate(&lib, &keys, 31);
        assert_eq!(ids.len(), 30);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 30);
        for round in ids.chunks_exact(5) {
            let mut artists: Vec<_> = round.iter().map(|id| id % 6).collect();
            artists.sort_unstable();
            assert_eq!(artists, [0, 1, 2, 3, 4]);
        }
        assert_eq!(generate(&lib, &keys, 31), ids);
        assert_ne!(generate(&lib, &keys, 32), ids);
        assert!(generate(&lib, &[], 0).is_empty());
        assert!(generate(&lib, &["gone".into()], 0).is_empty());
    }

    #[test]
    fn skips_duplicate_songs_and_videos_and_fills_from_remaining_artists() {
        let mut lib = Library::default();
        for name in ["A", "A", "A", "B", "B", "B", "B", "C"] {
            add(&mut lib, name);
        }
        lib.tracks[1].title = "TRACK-0".into();
        lib.tracks[2].path = lib.tracks[0].path.clone();
        lib.tracks[2].title = "TRACK-0".into();
        lib.tracks[6].path = lib.tracks[5].path.clone();
        let ids = generate(&lib, &["a".into(), "b".into()], 7);
        assert_eq!(ids.len(), 4);
        assert_ne!(lib.tracks[ids[0]].artist, lib.tracks[ids[1]].artist);
        assert!(ids[2..].iter().all(|&id| lib.tracks[id].artist == "B"));
        assert!(ids.contains(&3) && ids.contains(&4));
        assert_ne!(ids.contains(&5), ids.contains(&6));
    }

    #[test]
    fn online_only_artist_disappears_offline_and_missing_file_cannot_hide_a_copy() {
        let mut lib = Library::default();
        for name in ["Local", "Local", "Remote"] {
            add(&mut lib, name);
        }
        lib.tracks[0].path = "tests/missing-artist-mix.m4a".into();
        lib.tracks[1].path = "tests/tone-plain.m4a".into();
        lib.tracks[1].title = lib.tracks[0].title.clone();
        let keys = ["local".into(), "remote".into()];
        assert_eq!(artists(&lib).len(), 2);
        let mut online = generate(&lib, &keys, 5);
        online.sort_unstable();
        assert_eq!(online, [1, 2]);
        lib.offline = true;
        assert_eq!(artists(&lib).len(), 1);
        assert_eq!(generate(&lib, &keys, 5), [1]);
    }
}
