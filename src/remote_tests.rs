//! Local-only range service. Unlike a one-pass download it accepts reads after
//! EOF, including requests for data evicted from the playback window.
use super::*;
use rodio::Source;
use std::{
    io::{BufRead, BufReader, Cursor, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::atomic::AtomicUsize,
    thread,
};

const PREVIEW: usize = 256 * 1024;
const WINDOW: usize = 1536 * 1024;

pub(crate) struct Server {
    addr: SocketAddr,
    sent: Arc<AtomicUsize>,
    denied: Arc<AtomicUsize>,
    body: Arc<[u8]>,
}

impl Server {
    pub(crate) fn new(data: Vec<u8>) -> Self {
        Self::until(data, usize::MAX)
    }
    pub(crate) fn until(data: Vec<u8>, forbidden_from: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body: Arc<[u8]> = data.into();
        let sent = Arc::new(AtomicUsize::new(0));
        let denied = Arc::new(AtomicUsize::new(0));
        let server = Self {
            addr,
            denied: denied.clone(),
            sent: sent.clone(),
            body: body.clone(),
        };
        thread::spawn(move || {
            for socket in listener.incoming() {
                let Ok(mut stream) = socket else { break };
                let mut range = None;
                for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = value.split_once('-').unwrap();
                        range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                    }
                }
                let Some((start, end)) = range else { break };
                if start >= forbidden_from {
                    denied.fetch_add(1, Ordering::Relaxed);
                    let _ = stream.write_all(
                        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
                let end = end.min(body.len() - 1).min(forbidden_from - 1);
                let bytes = &body[start..=end];
                sent.fetch_add(bytes.len(), Ordering::Relaxed);
                let _ = write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nConnection: close\r\n\r\n", bytes.len(), body.len());
                let _ = stream.write_all(bytes);
            }
        });
        server
    }

    pub(crate) fn open(&self, seconds: f32) -> Arc<Shared> {
        start_for_duration(&format!("http://{}/test", self.addr), "test", seconds).unwrap()
    }

    fn url(&self) -> String {
        format!("http://{}/test", self.addr)
    }

    fn with_renewal(&self, seconds: f32, new_url: String) -> Arc<Shared> {
        start_stream(
            &self.url(),
            "test",
            seconds,
            Some(Arc::new(move || Some(new_url.clone()))),
        )
        .unwrap()
    }

    fn bytes(&self) -> usize {
        self.sent.load(Ordering::Relaxed)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A connection without a Range request ends the listener loop.
        let _ = TcpStream::connect(self.addr);
    }
}

fn data() -> Vec<u8> {
    // Four minutes of deterministic, non-block-aligned input at 128 kbps.
    (0..240 * 16_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

fn check_bytes(input: &mut impl Read, expected: &[u8]) {
    let mut block = [0u8; 16 * 1024];
    for chunk in expected.chunks(block.len()) {
        input.read_exact(&mut block[..chunk.len()]).unwrap();
        assert!(block[..chunk.len()] == *chunk);
    }
}

// Sample after the producer catches up, not just when the test reader
// outruns the network. This exercises a pause with a full window as well.
fn wait_for_refill(shared: &Shared) {
    let endpoint = shared.endpoint.as_ref().unwrap();
    let guard = shared.state.lock().unwrap();
    let (state, timeout) = shared
        .arrived
        .wait_timeout_while(guard, Duration::from_secs(10), |s| {
            !s.failed && s.request(endpoint, shared.total as usize) != 0
        })
        .unwrap();
    assert!(!state.failed && !timeout.timed_out());
}

#[test]
fn session_refresh_recovers_an_initial_denial_without_losing_bytes() {
    let original = Server::until(data(), 0);
    let next = Server::new(data());
    let shared = original.with_renewal(240., next.url());
    check_bytes(&mut reader(&shared), &next.body);
    assert_eq!(original.denied.load(Ordering::Relaxed), 1);
    assert_eq!(next.bytes(), next.body.len());
    let state = shared.state.lock().unwrap();
    assert_eq!(state.stats.refresh, SessionRefresh::Resumed);
    assert_eq!(state.stats.failed_requests, 1);
}

#[test]
fn initial_and_refill_denials_share_one_refresh_budget() {
    let original = Server::until(data(), 0);
    let next = Server::until(data(), FIRST as usize);
    let url = next.url();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let shared = start_stream(
        &original.url(),
        "test",
        240.,
        Some(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            Some(url.clone())
        })),
    )
    .unwrap();
    let mut input = reader(&shared);
    check_bytes(&mut input, &next.body[..FIRST as usize]);
    assert!(input.read(&mut [0]).is_err());
    assert!(shared.denied());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        shared.state.lock().unwrap().stats.refresh,
        SessionRefresh::Failed
    );
    assert_eq!(next.denied.load(Ordering::Relaxed), 1);
}

#[test]
fn forbidden_during_refill_renews_before_reserve_runs_out() {
    let boundary = 65 * 16_000;
    let original = Server::until(data(), boundary);
    let next = Server::new(data());
    let shared = original.with_renewal(240., next.url());
    let mut input = reader(&shared);
    let mut pos = 0;
    loop {
        wait_for_refill(&shared);
        if next.bytes() > 0 {
            break;
        }
        assert!(pos < boundary);
        check_bytes(&mut input, &original.body[pos..pos + 16_000]);
        pos += 16_000;
    }
    assert!(pos < boundary, "must still have playable bytes");
    check_bytes(&mut input, &original.body[pos..]);
    assert!(shared.complete() && !shared.failed());
    assert_eq!(original.denied.load(Ordering::Relaxed), 1);
    assert_eq!(original.bytes(), boundary);
    assert_eq!(
        next.bytes(),
        FIRST as usize + original.body.len() - boundary
    );
    assert_eq!(shared.endpoint.as_ref().unwrap().address(), next.url());
    let state = shared.state.lock().unwrap();
    assert_eq!(state.stats.failed_requests, 1);
    assert_eq!(state.stats.refresh, SessionRefresh::Resumed);
    assert!(!state.stats.retrying);
}

#[test]
fn renewed_dash_audio_matches_local_decode_across_403() {
    let bytes = long_tone();
    let boundary = (bytes.len() as f32 * 65. / 501.55) as usize;
    let original = Server::until(bytes.clone(), boundary);
    let next = Server::new(bytes);
    let shared = original.with_renewal(501.55, next.url());
    let mut reference = mp4::Mp4::open(Cursor::new(original.body.clone())).unwrap();
    let mut live = playback(&shared, 0.).unwrap();
    for _ in 0..92 * reference.sample_rate() as usize * reference.channels() as usize {
        assert_eq!(
            live.next().unwrap().to_bits(),
            reference.next().unwrap().to_bits()
        );
    }
    assert_eq!(original.denied.load(Ordering::Relaxed), 1);
    assert!(next.bytes() > FIRST as usize);
    assert!(!live.interrupted.load(Ordering::Acquire));
}

#[test]
fn repeated_forbidden_drains_without_retrying_rejected_addresses() {
    let boundary = 128 * 1024;
    let original = Server::until(data(), boundary);
    let next = Server::until(data(), FIRST as usize);
    let shared = original.with_renewal(240., next.url());
    let mut input = reader(&shared);
    check_bytes(&mut input, &original.body[..boundary]);
    assert!(input.read(&mut [0]).is_err());
    assert!(shared.denied());
    assert_eq!(original.denied.load(Ordering::Relaxed), 1);
    assert_eq!(next.denied.load(Ordering::Relaxed), 1);
    assert_eq!(next.bytes(), FIRST as usize);
    assert_eq!(shared.state.lock().unwrap().stats.failed_requests, 2);
    assert_eq!(
        shared.state.lock().unwrap().stats.refresh,
        SessionRefresh::Failed
    );
}

#[test]
fn rejected_or_unchanged_address_is_never_requested_again() {
    let original = Server::until(data(), FIRST as usize);
    for url in [original.url(), "invalid address".into()] {
        let shared = original.with_renewal(240., url);
        let mut input = reader(&shared);
        check_bytes(&mut input, &original.body[..FIRST as usize]);
        assert!(input.read(&mut [0]).is_err());
        assert!(shared.denied());
    }
    assert_eq!(original.denied.load(Ordering::Relaxed), 2);
    let blocked = Server::until(data(), 0);
    assert!(matches!(
        start_stream(&blocked.url(), "test", 240., None),
        Err(OpenError::Forbidden)
    ));
    assert_eq!(blocked.denied.load(Ordering::Relaxed), 1);
}

#[test]
fn different_header_or_total_never_enters_original_decoder() {
    let original = Server::until(data(), FIRST as usize);
    for different_size in [true, false] {
        let mut changed = data();
        if different_size {
            changed.pop();
        } else {
            changed[123] ^= 1;
        }
        let next = Server::new(changed);
        let shared = original.with_renewal(240., next.url());
        let mut input = reader(&shared);
        check_bytes(&mut input, &original.body[..FIRST as usize]);
        assert!(input.read(&mut [0]).is_err());
        assert!(shared.failed() && !shared.denied());
        assert_eq!(
            shared.state.lock().unwrap().stats.last_failure,
            Some(RangeError::Changed)
        );
        assert_eq!(next.bytes(), FIRST as usize);
        assert_eq!(shared.resident_bytes(), FIRST as usize);
    }
}

#[test]
fn preview_promotion_and_long_playback_are_bounded() {
    let server = Server::new(data());
    let shared = server.open(240.);
    wait_for_refill(&shared);
    let preview = shared.resident_bytes();
    assert_eq!(preview, 12 * 16_000);
    assert_eq!(server.bytes(), preview);

    shared.promote();
    wait_for_refill(&shared);
    assert!(shared.resident_bytes() > preview);
    let mut input = reader(&shared);
    let mut peak = shared.resident_bytes();
    for chunk in server.body.chunks(32 * 1024) {
        check_bytes(&mut input, chunk);
        wait_for_refill(&shared);
        peak = peak.max(shared.resident_bytes());
        assert!(peak <= WINDOW, "resident compressed bytes: {peak}");
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
    assert!(!shared.failed() && shared.complete());
    assert_eq!(server.bytes(), server.body.len());
    println!(
        "128 kbps / 240 s: full={} B, preview={preview} B, sampled peak={peak} B, wire={} B",
        server.body.len(),
        server.bytes()
    );

    // Re-read evicted bytes, jump forward past the current window and back.
    let before = server.bytes();
    for pos in [524_281, 3_100_027, 1_200_001, 63, 2_321_112] {
        input.seek(SeekFrom::Start(pos as u64)).unwrap();
        check_bytes(&mut input, &server.body[pos..pos + 32_781]);
        assert!(shared.resident_bytes() <= WINDOW);
    }
    assert!(
        server.bytes() > before,
        "an evicted range should be fetched again"
    );
    input.seek(SeekFrom::End(-15)).unwrap();
    check_bytes(&mut input, &server.body[server.body.len() - 15..]);
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
}

#[test]
fn independent_lyrics_can_run_ahead_during_playback() {
    let server = Server::new(data());
    let shared = server.open(240.);
    let mut input = reader(&shared);
    check_bytes(&mut input, &server.body[..90_001]);
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let mut analysis = analysis_reader(&shared);
            check_bytes(&mut analysis, &server.body);
            assert_eq!(analysis.read(&mut [0]).unwrap(), 0);
        });
        check_bytes(&mut input, &server.body[90_001..200_099]);
        worker.join().unwrap();
    });
    assert!(shared.resident_bytes() <= WINDOW);
    check_bytes(&mut input, &server.body[200_099..]);
    assert!(!shared.failed() && shared.complete());
}

#[test]
fn repeated_track_can_crossfade_without_evicting_the_outgoing_tail() {
    let server = Server::new(data());
    let shared = server.open(240.);
    let mut outgoing = reader(&shared);
    let tail = server.body.len() - 120_000;
    check_bytes(&mut outgoing, &server.body[..tail]);
    let incoming = shared.replay_window();
    assert!(!Arc::ptr_eq(&incoming, &shared));
    check_bytes(&mut reader(&incoming), &server.body[..160_000]);
    assert!(shared.state.lock().unwrap().at(tail).is_some());
    check_bytes(&mut outgoing, &server.body[tail..]);
    assert!(shared.complete());
    assert!(shared.resident_bytes() <= WINDOW && incoming.resident_bytes() <= WINDOW);
}

#[test]
fn cancelled_analysis_leaves_the_preview_alone() {
    let server = Server::new(long_tone());
    let shared = server.open(501.55);
    let cancelled = Arc::new(AtomicBool::new(true));
    assert!(analysis_decoder(&shared, cancelled).is_err());
    assert!(!shared.failed() && !shared.state.lock().unwrap().active);
    assert!(server.bytes() <= PREVIEW);
}

// Extend the generated tone in memory. This fixture's first DASH fragment
// contains 216 AAC packets, each lasting 1024 samples at 44.1 kHz. Its data
// offset is relative to moof, so only the sequence number and clock change.
pub(crate) fn long_tone() -> Vec<u8> {
    let fixture = include_bytes!("../tests/long-dash.m4a");
    let mut indices = fixture
        .windows(4)
        .enumerate()
        .filter_map(|(i, name)| (name == b"sidx").then(|| i - 4));
    let intro = indices.next().unwrap();
    let end = indices.next().unwrap();
    let mut file = fixture[..intro].to_vec();
    let mut fragment = fixture[intro..end].to_vec();
    let offset = |tag: &[u8]| fragment.windows(4).position(|s| s == tag).unwrap();
    let pts = offset(b"sidx") + 16;
    let sequence = offset(b"mfhd") + 8;
    let dts = offset(b"tfdt") + 8;
    for i in 0..100u32 {
        let timestamp = (u64::from(i) * 216 * 1024).to_be_bytes();
        fragment[pts..pts + 8].copy_from_slice(&timestamp);
        fragment[sequence..sequence + 4].copy_from_slice(&(i + 1).to_be_bytes());
        fragment[dts..dts + 8].copy_from_slice(&timestamp);
        file.extend_from_slice(&fragment);
    }
    file
}

#[test]
fn dash_seek_after_eviction_matches_full_decoder() {
    let server = Server::new(long_tone());
    let shared = server.open(501.55);
    drop(decoder(&shared).unwrap());
    assert!(
        server.bytes() <= PREVIEW,
        "probing a preview must not promote it"
    );
    let mut full = mp4::Mp4::open(Cursor::new(server.body.clone())).unwrap();
    let mut streamed = playback(&shared, 0.).unwrap();
    assert_eq!(streamed.sample_rate(), full.sample_rate());
    assert_eq!(streamed.channels(), full.channels());
    for second in [460, 123, 309, 5, 499] {
        let at = Duration::from_secs(second);
        full.try_seek(at).unwrap();
        streamed.try_seek(at).unwrap();
        for _ in 0..8192 {
            assert_eq!(
                streamed.next().unwrap().to_bits(),
                full.next().unwrap().to_bits()
            );
        }
        assert!(!streamed.interrupted.load(Ordering::Acquire));
        assert!(shared.resident_bytes() <= WINDOW);
    }
}

#[test]
#[ignore = "requires an audio output for the muted synthetic clip"]
fn long_stream_session_restores_then_seeks_while_paused() {
    let server = Server::new(long_tone());
    let shared = server.open(501.55);
    let video = "testrange01";
    let mut library = Library::default();
    library.tracks.push(Track {
        path: stream::path_for(video).unwrap(),
        title: "Generated DASH tone".into(),
        artist: "Test".into(),
        album: String::new(),
        seconds: 501.55,
    });
    library.session = Some(Session {
        queue: vec![0],
        current: Some(0),
        position: 340.,
        ..Default::default()
    });
    let mut app = App::from_library(library, false, String::new());
    app.muted = true;
    let source = playback(&shared, 0.).unwrap();
    app.connection = Some(reconnect::Connection::new(0, video.into(), &source));
    app.buffers.insert(video.into(), shared.clone());
    app.ensure_audio()
        .unwrap()
        .load_source(Box::new(source), 501.55, 0.)
        .unwrap();
    app.apply_resume(0);
    let ctx = egui::Context::default();
    let wait = |app: &mut App, target: f32| {
        assert_eq!(app.retry_position(), Some(target));
        let deadline = Instant::now() + Duration::from_secs(12);
        while app.reconnecting() {
            assert!(Instant::now() < deadline, "restore stuck at {target}");
            app.poll_reconnect(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(app.playing() && (app.position() - target).abs() < 1.);
        assert_eq!(app.queue, vec![0]);
        assert!(shared.resident_bytes() <= WINDOW);
    };
    wait(&mut app, 340.);
    app.toggle_play();
    app.seek(12.);
    assert!(!app.playing() && app.position() == 12.);
    app.toggle_play();
    wait(&mut app, 12.);
    assert!(!app.streaming_report().contains("tersambung kembali"));
    assert!(!app.streaming_report().contains("Terputus"));
    app.audio.as_mut().unwrap().stop();
}

#[test]
fn sequential_recovery_keeps_exact_audio_across_the_verified_prefix() {
    let server = Server::new(long_tone());
    let shared = server.open(501.55);
    let at = 91.375f32;
    let mut resumed = prepare_stream(&shared, at, Some(Default::default()), true).unwrap();
    let mut reference = mp4::Mp4::open(Cursor::new(server.body.clone())).unwrap();
    let channels = reference.channels() as usize;
    let rate = reference.sample_rate() as usize;
    let frames = (at as f64 * rate as f64).round() as usize;
    assert!(reference.nth(frames * channels - 1).is_some());
    // Compare more than the two-second probe, including the packet boundary.
    for _ in 0..3 * rate * channels {
        assert_eq!(
            resumed.next().unwrap().to_bits(),
            reference.next().unwrap().to_bits()
        );
    }
    assert!(shared.resident_bytes() <= WINDOW);
    assert!(!resumed.interrupted.load(Ordering::Acquire));
}

#[test]
fn sequential_recovery_rejects_short_and_cancelled_streams() {
    let bytes = include_bytes!("../tests/long-dash.m4a");
    let short = fixture(&bytes[..bytes.len() * 83 / 100], bytes.len());
    assert!(prepare_stream(&short, 24., Some(Default::default()), true).is_err());
    let full = fixture(bytes, bytes.len());
    assert!(prepare_stream(&full, 91., Some(Default::default()), true).is_err());
    assert!(prepare_stream(&full, 12., Some(Arc::new(AtomicBool::new(true))), true).is_err());
}
