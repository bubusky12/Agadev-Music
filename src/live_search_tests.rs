use super::*;
use egui::{Event, Key as K, Modifiers, PointerButton};

fn app() -> App {
    let mut library = Library {
        offline: true,
        discord: false,
        ..Default::default()
    };
    for title in ["Indahnya Pagi", "Indahnya Malam", "Berbeda"] {
        library.tracks.push(Track {
            path: PathBuf::from(format!("{title}.wav")),
            title: title.into(),
            artist: "Band Uji".into(),
            album: "Lokal".into(),
            seconds: 120.,
        });
    }
    let mut app = App::from_library(library, false, String::new());
    app.first = false;
    app
}

fn song(i: usize) -> Item {
    Item {
        id: format!("{i:011}"),
        title: format!("Track {i}"),
        subtitle: "Song • Band".into(),
        kind: Kind::Song,
        image: String::new(),
        shelf: String::new(),
    }
}

type Labels = std::collections::HashMap<String, egui::Pos2>;
fn draw(a: &mut App, ctx: &egui::Context, events: Vec<Event>) -> Labels {
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
            events,
            ..Default::default()
        },
        |ctx| a.bar(ctx, false),
    );
    output
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_string(),
                text.visual_bounding_rect().center(),
            )),
            _ => None,
        })
        .collect()
}

fn type_query(a: &mut App, ctx: &egui::Context) -> Labels {
    a.focus_search = true;
    draw(a, ctx, vec![]);
    draw(a, ctx, vec![Event::Text("indah".into())]);
    draw(a, ctx, vec![])
}

fn key(k: K) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn click(a: &mut App, ctx: &egui::Context, pos: egui::Pos2, button: PointerButton) {
    let event = |pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    draw(a, ctx, vec![Event::PointerMoved(pos), event(true)]);
    draw(a, ctx, vec![event(false)]);
}

#[test]
fn typing_shows_live_matches_and_enter_keeps_full_search() {
    let ctx = egui::Context::default();
    let mut a = app();
    a.route = Some(Request::Explore);
    a.results = [song(1)].into();
    let labels = type_query(&mut a, &ctx);
    assert!(
        labels.contains_key("Indahnya Pagi") && labels.contains_key("Indahnya Malam"),
        "{labels:?}"
    );
    assert!(!labels.contains_key("Berbeda"));
    assert!(a.search.workers.is_empty() && a.pending.is_none());
    assert_eq!(a.route, Some(Request::Explore));
    assert_eq!(&*a.results, &[song(1)]);
    draw(&mut a, &ctx, vec![key(K::Enter)]);
    assert!(a.page == Page::Library && a.search.panel.is_none());
    assert_eq!(a.filter, "indah");
}

#[test]
fn escape_outside_click_and_clear_close_without_playing() {
    for action in 0..3 {
        let ctx = egui::Context::default();
        let mut a = app();
        let _ = type_query(&mut a, &ctx);
        assert!(a.search.panel.is_some());
        match action {
            0 => {
                draw(&mut a, &ctx, vec![key(K::Escape)]);
            }
            1 => click(&mut a, &ctx, pos2(36., 480.), PointerButton::Primary),
            _ => {
                let field = ctx
                    .read_response(egui::Id::new("catalog_search_input"))
                    .unwrap();
                click(
                    &mut a,
                    &ctx,
                    field.rect.right_center() + vec2(18., 0.),
                    PointerButton::Primary,
                );
                assert!(a.query.is_empty());
            }
        }
        draw(&mut a, &ctx, vec![]);
        assert!(a.search.panel.is_none(), "action {action}");
        assert!(a.queue.is_empty() && a.current.is_none() && a.page == Page::Home);
    }
}

#[test]
fn suggestion_click_and_keyboard_selection_open_the_selected_query() {
    for keyboard in [true, false] {
        let ctx = egui::Context::default();
        let mut a = app();
        type_query(&mut a, &ctx);
        let mut panel = a.search.panel.take().unwrap();
        panel.update(&a, vec!["indah pagi".into(), "indah malam".into()], vec![]);
        a.search.panel = Some(panel);
        draw(&mut a, &ctx, vec![]);
        let labels = draw(&mut a, &ctx, vec![]);
        if keyboard {
            draw(&mut a, &ctx, vec![key(K::ArrowDown)]);
            draw(&mut a, &ctx, vec![key(K::ArrowDown)]);
            assert_eq!(a.search.panel.as_ref().unwrap().selected, Some(1));
            draw(&mut a, &ctx, vec![key(K::Enter)]);
        } else {
            click(&mut a, &ctx, labels["indah malam"], PointerButton::Primary);
        }
        assert_eq!(a.filter, "indah malam", "keyboard {keyboard}");
        assert!(a.search.panel.is_none() && a.page == Page::Library);
    }
}

#[test]
fn right_click_queue_from_popup_preserves_current_track() {
    let ctx = egui::Context::default();
    let mut a = app();
    a.current = Some(2);
    a.queue = vec![2];
    let labels = type_query(&mut a, &ctx);
    click(
        &mut a,
        &ctx,
        labels["Indahnya Pagi"],
        PointerButton::Secondary,
    );
    let menu = draw(&mut a, &ctx, vec![]);
    click(&mut a, &ctx, menu["Add to queue"], PointerButton::Primary);
    assert_eq!(a.queue, [2, 0]);
    assert_eq!(a.current, Some(2));
    assert_eq!(a.manual_count, 1);
    assert!(a.audio.is_none());
}

#[test]
fn debounced_queries_ignore_late_replies_and_never_preview_links() {
    let mut a = app();
    a.library.offline = false;
    let ctx = egui::Context::default();
    for q in [
        "",
        "https://youtu.be/abcdefghijk",
        "music.youtube.com/playlist?list=abc",
        r"C:\Music\file.mp3",
        "/home/local",
    ] {
        assert!(!previewable(q), "{q}");
    }
    assert!(previewable("音"));
    let mut old = Panel::new(&a, "old");
    assert!(matches!(old.stage,Stage::Waiting(t) if t>Instant::now()));
    let (tx, rx) = mpsc::channel();
    old.stage = Stage::Loading(rx);
    a.search.panel = Some(old);
    a.search.close();
    let mut current = Panel::new(&a, "new");
    assert!(tx.send((vec!["old".into()], vec![song(0)])).is_err());
    let (tx, rx) = mpsc::channel();
    current.stage = Stage::Loading(rx);
    tx.send((vec!["new phrase".into()], vec![song(1), song(1), song(2)]))
        .unwrap();
    drop(tx);
    current.poll(&a, &ctx, &mut vec![]);
    assert_eq!(current.rows.len(), 3);
    assert!(matches!(&current.rows[0],Row::Phrase(q) if q=="new phrase"));
    assert!(matches!(&current.rows[1],Row::Online(item) if *item==song(1)));
    assert!(matches!(current.stage, Stage::Done));
    assert!(a.results.is_empty() && a.library.tracks.len() == 3);
}

#[test]
fn late_reply_during_click_does_not_replace_the_pressed_song() {
    let ctx = egui::Context::default();
    let mut a = app();
    let labels = type_query(&mut a, &ctx);
    let pos = labels["Indahnya Pagi"];
    let event = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let (tx, rx) = mpsc::channel();
    a.search.panel.as_mut().unwrap().stage = Stage::Loading(rx);
    draw(&mut a, &ctx, vec![Event::PointerMoved(pos), event(true)]);
    tx.send((vec!["new 1".into(), "new 2".into()], vec![song(1)]))
        .unwrap();
    draw(&mut a, &ctx, vec![event(false)]);
    let menu = draw(&mut a, &ctx, vec![]);
    assert!(menu.contains_key("Add to queue"));
    click(&mut a, &ctx, menu["Add to queue"], PointerButton::Primary);
    assert_eq!(a.queue, [0]);
    assert!(a.current.is_none() && a.audio.is_none());
}

#[test]
fn result_panel_expands_after_short_placeholder_and_keeps_selection() {
    let ctx = egui::Context::default();
    let mut a = app();
    a.library.tracks.clear();
    type_query(&mut a, &ctx);
    let mut panel = a.search.panel.take().unwrap();
    panel.update(
        &a,
        (0..6).map(|i| format!("Suggestion {i}")).collect(),
        (0..6).map(song).collect(),
    );
    a.search.panel = Some(panel);
    draw(&mut a, &ctx, vec![]);
    let labels = draw(&mut a, &ctx, vec![]);
    assert!(
        labels.contains_key("Suggestion 0") && labels.contains_key("Track 3"),
        "{labels:?}"
    );
    assert!(labels["Track 3"].y > labels["Suggestion 0"].y + 350.);
    draw(&mut a, &ctx, vec![key(K::ArrowUp)]);
    assert_eq!(a.search.panel.as_ref().unwrap().selected, Some(11));
}

#[test]
#[ignore = "requires audio output for muted synthetic clip"]
fn direct_play_uses_selected_song_and_keeps_manual_priority() {
    let mut a = app();
    a.muted = true;
    a.library.tracks[0].path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
    a.enqueue(2);
    a.results = [song(7), song(8)].into();
    let ctx = egui::Context::default();
    let labels = type_query(&mut a, &ctx);
    click(
        &mut a,
        &ctx,
        labels["Indahnya Pagi"],
        PointerButton::Primary,
    );
    assert_eq!(a.current, Some(0));
    assert_eq!(a.queue, [0, 2]);
    assert!(a.search.panel.is_none() && a.playing());
    assert_eq!(&*a.results, &[song(7), song(8)]);
    a.audio.as_mut().unwrap().stop();
}

#[test]
fn submitted_searches_are_bounded_local_and_separate_from_listening_history() {
    let ctx = egui::Context::default();
    let mut a = app();
    a.library.history = vec![2];
    for i in 0..25 {
        a.submit_query(&ctx, format!("Test {i}"));
    }
    a.submit_query(&ctx, "  TEST 8  ".into());
    for skipped in [
        "  ",
        "https://youtu.be/abcdefghijk",
        "youtube.com/watch?v=abc",
        r"C:\songs\track.wav",
        "/tmp/song",
    ] {
        a.submit_query(&ctx, skipped.into());
    }
    assert_eq!(a.library.search_history.len(), HISTORY_LIMIT);
    assert_eq!(a.library.search_history[0], "TEST 8");
    assert_eq!(a.library.search_history[1], "Test 24");
    assert!(!a.library.search_history.iter().any(|q| q == "Test 8"));
    let loaded: Library = serde_json::from_slice(&serde_json::to_vec(&a.library).unwrap()).unwrap();
    assert_eq!(loaded.search_history, a.library.search_history);
    assert_eq!(loaded.history, [2]);
    let old: Library = serde_json::from_str(r#"{"history":[2]}"#).unwrap();
    assert!(old.search_history.is_empty());
}

fn open_history(a: &mut App, ctx: &egui::Context) -> Labels {
    a.library.search_history = vec!["Malam".into(), "Pagi".into()];
    a.focus_search = true;
    draw(a, ctx, vec![]);
    draw(a, ctx, vec![]);
    draw(a, ctx, vec![])
}

#[test]
fn history_can_be_searched_again_with_mouse_or_keyboard_and_stays_local_until_submit() {
    for keyboard in [true, false] {
        let mut a = app();
        let ctx = egui::Context::default();
        a.library.offline = false;
        let labels = open_history(&mut a, &ctx);
        assert!(
            labels.contains_key("Malam") && labels.contains_key("Pagi"),
            "{labels:?}"
        );
        assert!(matches!(
            a.search.panel.as_ref().unwrap().stage,
            Stage::Done
        ));
        assert!(a.search.workers.is_empty() && a.pending.is_none());
        a.library.offline = true;
        draw(&mut a, &ctx, vec![]);
        let labels = draw(&mut a, &ctx, vec![]);
        if keyboard {
            draw(&mut a, &ctx, vec![key(K::ArrowUp)]);
            draw(&mut a, &ctx, vec![key(K::Enter)]);
        } else {
            click(&mut a, &ctx, labels["Pagi"], PointerButton::Primary);
        }
        assert_eq!(a.filter, "Pagi");
        assert_eq!(a.library.search_history, ["Pagi", "Malam"]);
        assert!(a.search.panel.is_none());
    }
}

#[test]
fn deleting_one_or_all_searches_does_not_submit_or_erase_playback_history() {
    let mut a = app();
    a.library.history = vec![1];
    let ctx = egui::Context::default();
    let labels = open_history(&mut a, &ctx);
    let pos = pos2(labels["×"].x, labels["Malam"].y);
    click(&mut a, &ctx, pos, PointerButton::Primary);
    assert_eq!(a.library.search_history, ["Pagi"]);
    draw(&mut a, &ctx, vec![]);
    let labels = draw(&mut a, &ctx, vec![]);
    click(&mut a, &ctx, labels["Hapus semua"], PointerButton::Primary);
    draw(&mut a, &ctx, vec![]);
    assert!(a.library.search_history.is_empty() && a.search.panel.is_none());
    assert!(a.query.is_empty() && a.page == Page::Home && a.queue.is_empty());
    assert_eq!(a.library.history, [1]);
}

#[test]
fn editing_replaces_recent_queries_with_autocomplete_without_recording_partial_text() {
    let ctx = egui::Context::default();
    let mut a = app();
    open_history(&mut a, &ctx);
    draw(&mut a, &ctx, vec![Event::Text("indah".into())]);
    let labels = draw(&mut a, &ctx, vec![]);
    assert!(labels.contains_key("Indahnya Pagi") && !labels.contains_key("Riwayat pencarian"));
    assert_eq!(a.library.search_history, ["Malam", "Pagi"]);
    let field = ctx
        .read_response(egui::Id::new("catalog_search_input"))
        .unwrap();
    click(
        &mut a,
        &ctx,
        field.rect.right_center() + vec2(18., 0.),
        PointerButton::Primary,
    );
    draw(&mut a, &ctx, vec![]);
    assert!(draw(&mut a, &ctx, vec![]).contains_key("Riwayat pencarian"));
    draw(&mut a, &ctx, vec![key(K::Escape)]);
    draw(&mut a, &ctx, vec![]);
    assert!(a.search.panel.is_none());
}
