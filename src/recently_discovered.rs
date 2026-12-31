//! Infer first credited plays from the existing rolling listening totals.
use crate::for_you_rank::{distinct_playable, identity};
use crate::Library;
use std::{cmp::Reverse, collections::HashMap};
use time::Date;

const DAYS: i32 = 30;

pub(crate) fn recent_discoveries(lib: &Library, today: Date) -> Vec<usize> {
    let end = today.to_julian_day();
    let mut dated = HashMap::new();
    for year in lib.listening.0.values() {
        for (&day, rows) in year.days.range(end - DAYS + 1..=end) {
            for (&id, row) in rows {
                if row.plays > 0 && id < lib.tracks.len() {
                    let (first, count) = dated.entry(id).or_insert((day, 0u64));
                    *first = (*first).min(day);
                    *count = count.saturating_add(row.plays);
                }
            }
        }
    }

    // A difference means at least one play cannot be dated in this window,
    // including plays from versions that only saved annual totals.
    dated.retain(|&id, (_, count)| *count == lib.listening.play_count(id));
    if dated.is_empty() {
        return Vec::new();
    }

    // Index only contenders. Look for earlier copies even if their files
    // disappeared, and defer availability checks until after ranking.
    let mut paths = HashMap::new();
    let mut songs = HashMap::new();
    for (&id, &(day, _)) in &dated {
        let t = &lib.tracks[id];
        let first = paths.entry(&t.path).or_insert(day);
        *first = (*first).min(day);
        if let Some(key) = identity(&t.title, &t.artist) {
            let first = songs.entry(key).or_insert(day);
            *first = (*first).min(day);
        }
    }
    for year in lib.listening.0.values() {
        for (&id, row) in &year.tracks {
            if row.plays == 0 || dated.contains_key(&id) {
                continue;
            }
            if let Some(t) = lib.tracks.get(id) {
                paths.remove(&t.path);
                if let Some(key) = identity(&t.title, &t.artist) {
                    songs.remove(&key);
                }
            }
        }
    }

    let mut ranked: Vec<_> = dated
        .into_keys()
        .filter_map(|id| {
            let t = &lib.tracks[id];
            let mut first = *paths.get(&t.path)?;
            if let Some(key) = identity(&t.title, &t.artist) {
                first = first.min(*songs.get(&key)?);
            }
            Some((Reverse(first), id))
        })
        .collect();
    // The saved data has day precision. A stable ID breaks same-day ties
    // without a replay moving an earlier discovery to the front.
    ranked.sort_unstable();
    let mut playable = distinct_playable(lib);
    ranked
        .into_iter()
        .map(|(_, id)| id)
        .filter(|&id| {
            let path = &lib.tracks[id].path;
            if paths.contains_key(path) && playable(id) {
                paths.remove(path);
                return true;
            }
            false
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{stream, Track};
    use time::Duration;

    fn library(titles: &[&str]) -> Library {
        let mut lib = Library::default();
        for (id, title) in titles.iter().enumerate() {
            lib.tracks.push(Track {
                path: stream::path_for(&format!("new{id:08}")).unwrap(),
                title: (*title).into(),
                artist: "North".into(),
                album: String::new(),
                seconds: 180.,
            });
        }
        lib
    }

    #[test]
    fn ranks_first_credited_day_across_new_year_and_keeps_ties_stable() {
        let today = Date::from_ordinal_date(2027, 2).unwrap();
        let mut lib = library(&["First", "Second", "Third", "Fourth", "Skipped", "Liked"]);
        lib.history = vec![4, 0, 2, 1];
        lib.favorites = vec![5];
        lib.listening
            .record(today - Duration::days(29), 0, 30, true);
        lib.listening
            .record(today - Duration::days(5), 1, 10, false);
        lib.listening.record(today - Duration::days(2), 3, 30, true);
        for id in [2, 1, 0, 0, 99] {
            lib.listening.record(today, id, 30, true);
        }
        lib.listening.record(today, 4, 9, false);
        assert_eq!(recent_discoveries(&lib, today), [1, 2, 3, 0]);
        assert_eq!(
            recent_discoveries(&lib, today.next_day().unwrap()),
            [1, 2, 3]
        );
        assert!(recent_discoveries(&lib, today + Duration::days(30)).is_empty());
    }

    #[test]
    fn replay_cannot_reintroduce_legacy_or_expired_tracks() {
        let today = Date::from_ordinal_date(2027, 80).unwrap();
        let mut lib = library(&["Old", "Expired", "Legacy", "Future", "New"]);
        lib.listening.add(2026, 1, 0, 30, true);
        lib.listening
            .record(today - Duration::days(30), 1, 30, true);
        lib.listening.add(2027, 1, 2, 30, true);
        for id in [0, 1, 2, 4] {
            lib.listening.record(today, id, 30, true);
        }
        lib.listening.record(today.next_day().unwrap(), 3, 30, true);
        assert_eq!(recent_discoveries(&lib, today), [4]);
    }

    #[test]
    fn earlier_copies_count_even_if_unavailable_and_offline_uses_playable_copy() {
        let today = Date::from_ordinal_date(2027, 80).unwrap();
        let mut lib = library(&[
            "Old song",
            "OLD-SONG!",
            "Renamed",
            "New",
            "NEW!",
            "Other",
            "Missing",
        ]);
        lib.tracks[2].path = lib.tracks[0].path.clone();
        lib.tracks[4].path = "tests/tone-plain.m4a".into();
        lib.tracks[6].path = "tests/missing-discovery.wav".into();
        lib.listening.add(2026, 1, 0, 30, true);
        lib.listening.record(today - Duration::days(2), 3, 30, true);
        lib.listening.record(today - Duration::days(1), 5, 30, true);
        for id in [1, 2, 4, 6] {
            lib.listening.record(today, id, 30, true);
        }
        assert_eq!(recent_discoveries(&lib, today), [5, 3]);
        lib.offline = true;
        assert_eq!(recent_discoveries(&lib, today), [4]);
    }
}
