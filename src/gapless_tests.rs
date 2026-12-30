use super::*;
use rodio::buffer::SamplesBuffer;

fn tone(value: f32, frames: usize) -> (pcm::Control, eq::Equalizer) {
    let source = SamplesBuffer::new(2, 1000, vec![value; frames * 2]);
    let (control, buffered) = pcm::start(Box::new(source)).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while !buffered.primed() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
    (control, eq::Equalizer::new(buffered, Default::default()))
}

fn queued() -> (pcm::Control, Slot, Chain, Arc<AtomicBool>) {
    let (old, source) = tone(0.125, 9);
    let (mut slot, chain) = pair(source);
    let fault = Arc::new(AtomicBool::new(false));
    let target = Target {
        id: 11,
        destination: Destination::Queue(1),
    };
    let (control, source) = tone(-0.25, 7);
    slot.target = Some(target);
    assert!(slot
        .send
        .try_send(Box::new(Part {
            source,
            control,
            duration: 0.007,
            transition: Transition {
                target,
                stream: None
            },
            previous_fault: Some(fault.clone()),
        }))
        .is_ok());
    (old, slot, chain, fault)
}

#[test]
fn every_stereo_sample_is_contiguous_without_polling_the_ui() {
    let (old, mut slot, mut chain, _) = queued();
    assert_eq!(chain.by_ref().take(18).collect::<Vec<_>>(), [0.125; 18]);
    assert!(slot.finished().is_none());
    assert_eq!(chain.next(), Some(-0.25));
    assert_eq!(old.position(), 0.009);
    let (transition, next, duration) = slot.finished().unwrap();
    assert_eq!(duration, 0.007);
    assert_eq!(transition.target.id, 11);
    assert_eq!(chain.collect::<Vec<_>>(), [-0.25; 13]);
    assert_eq!(next.position(), 0.007);
    assert!(slot.finished().is_none());
}

#[test]
fn cancellation_and_late_stream_errors_never_play_the_prepared_track() {
    for failed in [true, false] {
        let (_old, mut slot, chain, fault) = queued();
        if failed {
            fault.store(true, Ordering::Release);
        } else {
            slot.cancel();
        }
        assert_eq!(chain.collect::<Vec<_>>(), [0.125; 18]);
        assert!(slot.finished().is_none());
    }
}

#[test]
fn old_settings_and_user_choices_round_trip() {
    let mut library: Library = serde_json::from_str("{}").unwrap();
    assert!(library.gapless && library.normalize_volume);
    library.gapless = false;
    library.normalize_volume = false;
    let loaded: Library = serde_json::from_slice(&serde_json::to_vec(&library).unwrap()).unwrap();
    assert!(!loaded.gapless && !loaded.normalize_volume);
}

#[test]
#[ignore = "requires a muted audio output for local synthetic clips"]
fn local_to_buffered_stream_preserves_queue_clock_and_recovery() {
    let mut lib = Library {
        offline: true,
        discord: false,
        ..Default::default()
    };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a");
    let video = "gaplesstest";
    for (id, path) in [path, stream::path_for(video).unwrap()]
        .into_iter()
        .enumerate()
    {
        lib.tracks.push(Track {
            path,
            title: format!("Tone {id}"),
            artist: "Test".into(),
            album: String::new(),
            seconds: 30.,
        });
    }
    let mut app = App::from_library(lib, false, String::new());
    app.muted = true;
    assert!(app.play_list(vec![0], 0));
    app.enqueue_next(1);
    let bytes = include_bytes!("../tests/long-dash.m4a");
    app.buffers
        .insert(video.to_owned(), remote::fixture(bytes, bytes.len()));
    app.seek(28.);
    assert_eq!(app.eligible_target().unwrap().id, 1);
    app.library.crossfade = 2.;
    assert!(app.eligible_target().is_none());
    app.library.crossfade = 0.;
    app.b = Some(29.);
    assert!(app.eligible_target().is_none());
    app.b = None;
    app.sleep = Some(Instant::now());
    assert!(app.eligible_target().is_none());
    app.sleep = None;
    app.repeat = Repeat::One;
    assert_eq!(
        app.eligible_target().unwrap().destination,
        Destination::Again
    );
    app.repeat = Repeat::Off;
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        app.manage_gapless();
        if !app
            .audio
            .as_mut()
            .unwrap()
            .slot()
            .unwrap()
            .retract
            .is_empty()
        {
            break;
        }
        assert!(Instant::now() < deadline, "new decoder never armed");
        std::thread::sleep(Duration::from_millis(4));
    }
    // Leave the UI idle through the boundary. The new decoder must run now,
    // not wait for another poll of the window.
    std::thread::sleep(Duration::from_millis(2350));
    assert_eq!(app.current, Some(0));
    app.finish_gapless();
    assert_eq!((app.current, app.cursor, app.manual_count), (Some(1), 1, 0));
    assert!(
        app.position() > 0. && app.position() < 3.,
        "{}",
        app.position()
    );
    assert!(app.playing() && app.connection.is_some() && !app.interrupted_stream());
    assert!(app.library.queue_history.is_empty());
    app.seek(4.);
    assert!(app.position() >= 4.);
    app.audio.as_mut().unwrap().stop();
}
