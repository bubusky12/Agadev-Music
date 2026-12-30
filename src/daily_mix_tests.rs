use super::resolve;
use crate::{for_you_rank, stream, Library, Track};
use std::collections::HashSet;

const DAY: i32 = 2_461_402;

fn library(n: usize) -> Library {
    let mut lib = Library::default();
    for id in 0..n {
        lib.tracks.push(Track {
            path: stream::path_for(&format!("daily{id:06}")).unwrap(),
            title: format!("Track {id}"),
            artist: format!("Group {}", id % 3),
            album: String::new(),
            seconds: 150.,
        });
    }
    lib
}

fn mix(lib: &mut Library, day: i32) -> (Vec<usize>, bool) {
    let picks = for_you_rank::picks(lib);
    resolve(lib, &picks, day)
}

#[test]
fn uses_personal_signals_and_related_artists_without_duplicate_recordings() {
    let mut lib = library(7);
    lib.tracks[4].title = "TRACK-0".into();
    lib.tracks[4].artist = "GROUP 0".into();
    lib.tracks[5].path = lib.tracks[1].path.clone();
    lib.tracks[6].artist = "Unrelated".into();
    assert!(mix(&mut lib, DAY).0.is_empty());

    lib.listening.add(2026, 12, 0, 90, true);
    lib.history = vec![1];
    lib.favorites = vec![2];
    let (mut ids, _) = mix(&mut lib, DAY);
    ids.sort_unstable();
    // 3 is a different track by the artist of 0.
    assert_eq!(ids, [0, 1, 2, 3]);
}

#[test]
fn next_day_rotates_a_bounded_mix_even_with_unchanged_listening() {
    let mut lib = library(64);
    lib.history = (0..64).collect();
    let (today, changed) = mix(&mut lib, DAY);
    assert!(changed);
    assert_eq!(today.len(), 20);
    assert_eq!(today.iter().collect::<HashSet<_>>().len(), today.len());
    assert_eq!(mix(&mut lib, DAY), (today.clone(), false));
    let (tomorrow, changed) = mix(&mut lib, DAY + 1);
    assert!(changed);
    assert_ne!(today, tomorrow);
    assert_eq!(mix(&mut lib, DAY + 1), (tomorrow, false));
}

#[test]
fn today_survives_a_restart_and_new_listens_without_another_write() {
    let legacy: Library = serde_json::from_str("{}").unwrap();
    assert!(legacy.daily_mix.is_none());
    let mut lib = library(40);
    lib.history = (0..40).collect();
    let (today, _) = mix(&mut lib, DAY);
    assert!(lib.daily_mix.is_some());
    let mut reopened: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
    reopened.history.reverse();
    reopened.favorites.push(35);
    reopened.listening.add(2026, 12, 39, 90, true);
    assert_eq!(mix(&mut reopened, DAY), (today, false));
}

#[test]
fn offline_hides_uncached_streams_without_destroying_the_online_order() {
    let mut lib = library(8);
    lib.tracks[0].path = "tests/tone-plain.m4a".into();
    lib.tracks[1].path = "tests/missing-daily-mix.m4a".into();
    lib.history = (0..8).collect();
    let (online, _) = mix(&mut lib, DAY);
    assert!(online.len() > 1 && online.contains(&0) && !online.contains(&1));
    lib.offline = true;
    assert_eq!(mix(&mut lib, DAY).0, [0]);
    lib.offline = false;
    assert_eq!(mix(&mut lib, DAY).0, online);
    lib.tracks.truncate(2);
    assert_eq!(mix(&mut lib, DAY).0, [0]);
}

#[test]
fn midnight_refreshes_the_open_view_without_replacing_the_playing_queue() {
    let mut lib = library(2);
    lib.tracks[0].path = "tests/tone-plain.m4a".into();
    lib.tracks[1].path = "tests/tone-dash.m4a".into();
    lib.history = vec![0, 1];
    lib.offline = true;
    lib.discord = false;
    let mut app = crate::App::from_library(lib, false, String::new());
    let ctx = crate::egui::Context::default();
    app.go(&ctx, crate::Request::ForYou);
    let date = time::Date::from_calendar_date(2026, time::Month::December, 31).unwrap();
    let now = std::time::Instant::now();
    app.daily_for_date(date, now);
    let view = |app: &crate::App| {
        app.for_you
            .as_ref()
            .unwrap()
            .daily
            .as_ref()
            .unwrap()
            .ids
            .clone()
    };
    let original = view(&app);
    app.queue = original.to_vec();
    app.current = Some(app.queue[0]);
    app.daily_for_date(date, now);
    assert!(std::sync::Arc::ptr_eq(&view(&app), &original));
    app.daily_for_date(date.next_day().unwrap(), now);
    assert_ne!(view(&app), original);
    assert_eq!(app.queue, &*original);
    assert_eq!(app.current, Some(original[0]));
    assert!(app.pending.is_none() && app.library.playlists.is_empty());
}
