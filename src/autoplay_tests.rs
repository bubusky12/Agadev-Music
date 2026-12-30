use super::*;

fn demo() -> App {
    let mut library = Library {
        offline: true,
        discord: false,
        ..Default::default()
    };
    for (file, title, artist) in [
        ("long-dash", "First", "Band A"),
        ("tone-plain", "Second", "band a"),
        ("tone-dash", "Third", "Band B"),
    ] {
        library.tracks.push(Track {
            title: title.into(),
            artist: artist.into(),
            album: "Local library".into(),
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/{file}.m4a")),
            seconds: if file == "long-dash" { 30. } else { 3. },
        });
    }
    let mut app = App::from_library(library, false, String::new());
    app.first = false;
    app.muted = true;
    app.current = Some(0);
    app.queue = vec![0];
    app
}

fn online_row(n: usize, title: &str) -> Item {
    Item {
        title: title.into(),
        id: format!("{n:011}"),
        kind: Kind::Song,
        subtitle: "Demo".into(),
        image: String::new(),
        shelf: String::new(),
    }
}

fn pending(app: &mut App) -> mpsc::Sender<Vec<Item>> {
    let (tx, rx) = mpsc::channel();
    app.autoplay = Some(Plan::new(0, &app.library, Choice::Loading(rx)));
    tx
}

#[test]
fn setting_defaults_on_and_survives_restart_but_a_preview_is_not_queued() {
    let mut app = demo();
    assert!(
        serde_json::from_str::<Library>("{}")
            .unwrap()
            .smart_autoplay
    );
    app.autoplay = Some(Plan::new(0, &app.library, Choice::Ready(1)));
    assert_eq!(app.upcoming_id(), Some(1));
    app.save_session();
    assert_eq!(app.library.session.as_ref().unwrap().queue, [0]);
    app.library.smart_autoplay = false;
    assert_eq!(app.upcoming_id(), None);
    let lib = serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
    let restored = App::from_library(lib, false, String::new());
    assert!(!restored.library.smart_autoplay);
    assert_eq!(restored.queue, [0]);
    assert!(restored.autoplay.is_none() && !restored.playing());
}

#[test]
fn collection_avoids_unrelated_missing_and_recent_tracks() {
    let mut app = demo();
    assert!(matches!(app.recommend(0, &[]), Choice::Ready(1)));
    app.library.history = vec![0, 1];
    assert!(matches!(app.recommend(0, &[]), Choice::Empty));
    app.library.tracks[0].album = "Demo".into();
    app.library.tracks[2].album = "Demo".into();
    assert!(matches!(app.recommend(0, &[]), Choice::Ready(2)));
    app.library.tracks[2].album.clear();
    app.library.playlists.push(Playlist {
        name: "Shared".into(),
        tracks: vec![0, 2],
    });
    assert!(matches!(app.recommend(0, &[]), Choice::Ready(2)));
    app.library.tracks[2].path = "missing-autoplay-fixture.wav".into();
    assert!(matches!(app.recommend(0, &[]), Choice::Empty));
    app.library.history.clear();
    app.library.tracks[1].path = stream::path_for("testtrack01").unwrap();
    app.library.offline = false;
    assert!(matches!(app.recommend(0, &[]), Choice::Empty));
}

#[test]
fn candidates_skip_failed_recent_and_alternate_uploads_and_resolve_one_only() {
    let mut app = demo();
    app.library.offline = false;
    app.library.history = vec![0, 2];
    app.library.tracks[0].path = stream::path_for("00000000001").unwrap();
    app.failed.insert("00000000004".into());
    let rows = [
        online_row(1, "Different title, same ID"),
        online_row(2, "First!"),
        online_row(3, "Third"),
        online_row(4, "Known failure"),
        online_row(5, "New"),
        online_row(6, "Unused"),
    ];
    assert!(matches!(app.recommend(0, &rows), Choice::Ready(3)));
    assert_eq!(app.library.tracks.len(), 4);
    assert_eq!(app.library.tracks[3].title, "New");
    assert_eq!(app.queue, [0]);
    assert_eq!(app.library.history, [0, 2]);
    assert!(app.pending.is_none() && app.downloads.is_empty());
}

#[test]
fn stale_workers_and_explicit_queue_edits_cannot_restart_playback() {
    let ctx = egui::Context::default();
    for change in 0..6 {
        let mut app = demo();
        app.library.offline = false;
        let tx = pending(&mut app);
        tx.send(vec![online_row(9, "Late result")]).unwrap();
        match change {
            0 => app.library.offline = true,
            1 => app.library.smart_autoplay = false,
            2 => app.clear_upcoming(),
            3 => app.enqueue_next(2),
            4 => app.library.region = "US".into(),
            _ => {
                app.current = Some(2);
                app.queue = vec![2];
            }
        }
        app.poll_autoplay(&ctx);
        assert_eq!(app.library.tracks.len(), 3);
        assert!(app.autoplay_pick().is_none() && app.audio.is_none());
        if change == 3 {
            assert_eq!(app.upcoming_id(), Some(2));
            assert_eq!(app.manual_count, 1);
        }
    }
}

#[test]
fn repeat_loops_waits_and_manual_requests_take_precedence() {
    let mut app = demo();
    app.autoplay = Some(Plan::new(0, &app.library, Choice::Ready(1)));
    for repeat in [Repeat::One, Repeat::All] {
        app.repeat = repeat;
        assert_eq!(app.upcoming_id(), None);
    }
    app.repeat = Repeat::Off;
    app.b = Some(10.);
    assert_eq!(app.upcoming_id(), None);
    app.b = None;
    app.waiting = Some(0);
    assert_eq!(app.upcoming_id(), None);
    app.waiting = None;
    app.enqueue(2);
    assert_eq!(app.upcoming_id(), Some(2));
    app.remove_queued(1);
    app.next(true);
    assert_eq!(app.current, Some(0));
    assert!(app.audio.is_none() && app.autoplay_pick().is_none());
}

#[test]
fn pending_radio_on_eof_uses_local_fallback_and_drops_late_results() {
    let mut app = demo();
    let tx = pending(&mut app);
    app.finish_recommendation(0, false);
    assert!(app.autoplay_pick().is_none());
    app.finish_recommendation(0, true);
    assert_eq!(app.autoplay_pick(), Some(1));
    assert!(tx.send(vec![]).is_err());
}

#[test]
fn no_result_does_not_retry_every_frame_or_overwrite_status() {
    let mut app = demo();
    app.library.history = vec![0, 1, 2];
    app.status = "unchanged".into();
    let tx = pending(&mut app);
    tx.send(Vec::new()).unwrap();
    for _ in 0..3 {
        app.poll_autoplay(&egui::Context::default());
        app.next(true);
    }
    assert!(matches!(app.autoplay.unwrap().choice, Choice::Empty));
    assert!(app.downloads.is_empty() && app.audio.is_none());
    assert_eq!(app.status, "unchanged");
}

#[test]
#[ignore = "requires audio output for muted synthetic clips"]
fn natural_eof_commits_once_and_preserves_shuffle_history() {
    let mut app = demo();
    let ctx = egui::Context::default();
    assert!(app.start_list(vec![0], 0, true));
    app.poll(&ctx);
    assert_eq!(app.autoplay_pick(), Some(1));
    assert_eq!(app.queue, [0]);
    app.seek(29.4);
    let until = Instant::now() + Duration::from_secs(6);
    while app.current == Some(0) {
        app.poll(&ctx);
        assert!(Instant::now() < until, "{}", app.status);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((app.cursor, app.current, app.manual_count), (1, Some(1), 0));
    assert_eq!(app.queue, [0, 1]);
    assert_eq!(app.library.history, [1, 0]);
    app.toggle_shuffle();
    assert_eq!(app.queue, [0, 1]);
    assert_eq!(app.cursor, 1);
    app.poll(&ctx);
    assert_eq!(app.autoplay_pick(), None);
    app.audio.as_mut().unwrap().stop();
}

#[test]
#[ignore = "requires audio output for muted synthetic clips"]
fn crossfade_uses_the_preview_and_sleep_never_starts_it() {
    let ctx = egui::Context::default();
    for sleep in [true, false] {
        let mut app = demo();
        app.library.crossfade = 3.;
        assert!(app.play_list(vec![0], 0));
        app.poll(&ctx);
        assert_eq!(app.autoplay_pick(), Some(1));
        assert!(
            (app.duration() - 30.).abs() < 0.2,
            "clip duration {}",
            app.duration()
        );
        app.seek(28.);
        if sleep {
            app.sleep = Some(Instant::now());
        }
        app.poll(&ctx);
        if sleep {
            assert!(!app.playing());
            assert_eq!(app.queue, [0]);
        } else {
            assert_eq!(
                app.current,
                Some(1),
                "position {} / {}, {}",
                app.position(),
                app.duration(),
                app.status
            );
            assert_eq!(app.queue, [0, 1]);
            assert!(app.audio.as_ref().unwrap().crossfading());
        }
        app.audio.as_mut().unwrap().stop();
    }
}

#[test]
#[ignore = "requires audio output for a muted synthetic clip"]
fn timer_firing_exactly_at_eof_prevents_native_and_video_advances() {
    let mut app = demo();
    let ctx = egui::Context::default();
    assert!(app.play_list(vec![0], 0));
    app.poll(&ctx);
    assert_eq!(app.autoplay_pick(), Some(1));
    app.seek(29.6);
    let deadline = Instant::now() + Duration::from_secs(6);
    while !app.audio.as_ref().unwrap().ended() {
        assert!(Instant::now() < deadline, "{}", app.status);
        std::thread::sleep(Duration::from_millis(15));
    }
    app.sleep = Some(Instant::now());
    // The video player dispatches next before the native poll runs.
    app.next(true);
    assert_eq!(app.queue, [0]);
    app.poll(&ctx);
    app.poll(&ctx);
    assert!(app.sleep.is_none() && !app.playing());
    assert_eq!((app.current, app.queue.as_slice()), (Some(0), &[0][..]));
    assert!(!app.audio.as_ref().unwrap().loaded());
}
