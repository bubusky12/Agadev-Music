use super::*;
use egui::{Event, PointerButton, Pos2};
use std::collections::HashMap;

fn track(path: PathBuf, name: &str) -> Track {
    Track {
        path,
        title: name.into(),
        artist: "Band Uji".into(),
        album: "Uji".into(),
        seconds: 120.,
    }
}

fn row(i: usize) -> Item {
    Item {
        id: format!("{i:011}"),
        title: format!("Song {i}"),
        subtitle: "Song • Band Uji".into(),
        shelf: "Smart Autoplay".into(),
        image: String::new(),
        kind: Kind::Song,
    }
}

#[test]
fn related_shelves_exclude_known_songs_and_duplicate_recordings_before_queueing() {
    let mut lib = Library::default();
    for i in 0..3 {
        lib.tracks
            .push(track(stream::path_for(&row(i).id).unwrap(), &row(i).title));
    }
    lib.history = vec![0, 1];
    let mut mix = Mix::new(&lib);
    let mut rows = vec![
        row(0),
        row(1),
        row(2),
        Item {
            title: "SONG-0".into(),
            ..row(3)
        },
        Item {
            kind: Kind::Playlist,
            ..row(4)
        },
        Item {
            id: "bad".into(),
            ..row(5)
        },
    ];
    rows.extend((6..30).map(row));
    let first = mix.append(&lib, &[], &rows);
    assert_eq!(first.len(), PER_SEED);
    assert_eq!(first[0].id, row(6).id);
    assert!(first.iter().all(|r| r.shelf == "Mirip dengan Song 0"));
    mix.next += 1;
    let second = mix.append(
        &lib,
        &first,
        &[
            row(6),
            Item {
                title: "Song 7".into(),
                ..row(31)
            },
            row(32),
        ],
    );
    assert_eq!(second.len(), PER_SEED + 1);
    assert_eq!(second.last().unwrap().id, row(32).id);
    assert_eq!(second.last().unwrap().shelf, "Mirip dengan Song 1");
}

#[test]
fn offline_tab_click_refresh_menu_and_navigation_leave_playback_alone() {
    let ctx = egui::Context::default();
    let mut lib = Library {
        offline: true,
        discord: false,
        ..Default::default()
    };
    lib.tracks
        .push(track("tests/tone-plain.m4a".into(), "Lagu Uji"));
    lib.tracks
        .push(track("tests/tone-dash.m4a".into(), "Lagu Lain"));
    lib.history.push(0);
    let mut app = App::from_library(lib, false, String::new());
    app.first = false;
    app.theme(&ctx);
    app.go(&ctx, Request::Explore);
    let draw = |app: &mut App, events| {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1040., 640.),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect::<HashMap<_, _>>()
    };
    let click = |app: &mut App, pos, button| {
        let event = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(app, vec![Event::PointerMoved(pos), event(true)]);
        draw(app, vec![event(false)]);
        draw(app, vec![])
    };
    let tabs = draw(&mut app, vec![]);
    let tab = tabs["Musik Untukmu"];
    assert!(tab.x > tabs["Charts"].x && tabs["Charts"].x > tabs["New releases"].x);
    let labels = click(&mut app, tab, PointerButton::Primary);
    assert!(app.page == Page::Explore && app.route == Some(Request::ForYou));
    assert!(app.status.is_empty() && app.pending.is_none());
    assert!(
        labels.contains_key("Putar lagi") && labels.contains_key("Lagu Lain"),
        "{labels:?}"
    );
    assert!(labels.contains_key("Daily Mix") && labels.contains_key("Putar mix"));
    assert!(app.library.playlists.is_empty());
    let opened = click(&mut app, labels["Lihat daftar"], PointerButton::Primary);
    assert!(opened.contains_key("Lagu Uji") && opened.contains_key("Lagu Lain"));
    assert!(!opened.contains_key("Putar lagi"));
    let saved = click(&mut app, opened["Simpan playlist"], PointerButton::Primary);
    assert!(saved.contains_key("Tersimpan di Playlists"), "{saved:?}");
    assert_eq!(app.library.playlists.len(), 1);
    assert_eq!(app.library.playlists[0].tracks, [0, 1]);
    let closed = click(&mut app, saved["Tutup daftar"], PointerButton::Primary);
    assert!(closed.contains_key("Putar lagi"));
    app.travel(&ctx, true);
    assert!(app.route == Some(Request::Explore) && app.for_you.is_none());
    app.travel(&ctx, false);
    assert_eq!(app.route, Some(Request::ForYou));
    for _ in 0..3 {
        app.library.listening.add(2026, 1, 0, 100, true);
    }
    app.refresh_catalog(&ctx, Request::ForYou);
    let labels = draw(&mut app, vec![]);
    assert!(
        labels.contains_key("Sering kamu putar") && labels.contains_key("Band Uji · 3× diputar"),
        "{labels:?}"
    );
    let menu = click(&mut app, labels["Lagu Uji"], PointerButton::Secondary);
    assert!(menu.contains_key("Add to queue"), "{menu:?}");
    assert!(app.current.is_none() && app.queue.is_empty() && app.pending.is_none());
}

#[test]
fn failed_or_late_station_does_not_clear_local_rows_or_overwrite_another_page() {
    let ctx = egui::Context::default();
    let mut app = App::from_library(Library::default(), false, String::new());
    app.library
        .tracks
        .push(track(stream::path_for(&row(0).id).unwrap(), "Song 0"));
    app.library.history.push(0);
    app.page = Page::Explore;
    app.route = Some(Request::ForYou);
    app.for_you = Some(Mix::new(&app.library));
    let (tx, rx) = mpsc::channel();
    app.pending = Some(rx);
    tx.send(Err("simulated timeout".into())).unwrap();
    app.poll_catalog(&ctx);
    let mix = app.for_you.as_ref().unwrap();
    assert!(mix.failed && mix.picks.replay == [0] && app.status.is_empty());
    let (tx, rx) = mpsc::channel();
    app.pending = Some(rx);
    app.open_page(Page::Library);
    assert!(tx.send(Ok([row(1)].into())).is_err());
    assert!(app.for_you.is_none() && app.results.is_empty() && app.pending.is_none());
    assert!(app.queue.is_empty() && app.library.tracks.len() == 1);
}
