//! A network failure must never be interpreted as the end of the queue item.
use super::*;
use diagnostics::{Event, Failure};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const RETRY_DELAYS: [u64; 5] = [2, 4, 8, 30, 60];
const MAX_ATTEMPTS: u8 = RETRY_DELAYS.len() as u8 + 1;
const OLD_BUFFER_LIMIT: Duration = Duration::from_secs(4);
const FRESH_LIMIT: Duration = Duration::from_secs(25);
const RETRY_GUARD: Duration = Duration::from_secs(2);
type Buffer = Arc<remote::Shared>;
type Prepared = Result<(Buffer, mp4::Mp4), Failure>;

pub(super) struct Connection {
    id: usize,
    video: String,
    pub(super) fault: Arc<AtomicBool>,
    attempts: u8,
    last_break: f32,
    retry: Option<Retry>,
    monitor: diagnostics::Monitor,
}

impl Connection {
    pub fn new(id: usize, video: String, source: &mp4::Mp4) -> Self {
        Self::with_fault(id, video, source.interrupted.clone())
    }
    pub(super) fn with_fault(id: usize, video: String, fault: Arc<AtomicBool>) -> Self {
        Self {
            id,
            video,
            fault,
            attempts: 0,
            last_break: 0.,
            retry: None,
            monitor: Default::default(),
        }
    }
    pub(super) fn interrupt(&mut self, at: f32) {
        // A corrupt stream that repeatedly stops at the same packet must
        // eventually wait for user input. A later outage gets a fresh budget.
        if (at - self.last_break).abs() >= 3. {
            self.attempts = 0;
        }
        self.last_break = at;
        self.retry = Some(Retry {
            at,
            seeking: false,
            interrupted: false,
            denied: false,
            fresh: false,
            next_alternate: false,
            sequential: false,
            dismissed: false,
            phase: Phase::Wait(Instant::now()),
        });
    }
    pub(super) fn seek_to(&mut self, at: f32, playing: bool) {
        self.interrupt(at.max(0.));
        self.attempts = 0;
        if let Some(retry) = &mut self.retry {
            retry.seeking = true;
            if !playing {
                retry.phase = Phase::Paused;
            }
        }
    }
}

struct Retry {
    at: f32,
    seeking: bool,
    // Seeking, restoring a session and leaving video use the same worker.
    // Only a real interruption or a failed attempt counts as recovery.
    interrupted: bool,
    denied: bool,
    fresh: bool,
    next_alternate: bool,
    // Once an absolute seek fails, reopen from byte zero and advance silently.
    sequential: bool,
    dismissed: bool,
    phase: Phase,
}
enum Phase {
    Wait(Instant),
    Loading(Worker),
    Paused,
}
struct Worker {
    rx: mpsc::Receiver<Prepared>,
    cancel: Arc<AtomicBool>,
    started: Instant,
    limit: Duration,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[cfg(test)]
fn prepare(shared: Buffer, at: f32) -> Prepared {
    let source = remote::prepare_playback(&shared, at, Some(Default::default()))
        .map_err(|_| Failure::Prepare)?;
    Ok((shared, source))
}

impl Worker {
    fn start(
        at: f32,
        existing: Option<Buffer>,
        seeking: bool,
        sequential: bool,
        ctx: egui::Context,
        reopen: impl FnOnce(&AtomicBool) -> Result<Buffer, Failure> + Send + 'static,
    ) -> Self {
        // A cold seek can index many DASH fragments. During an outage
        // give the previous downloader only a short chance to catch up.
        let limit = if seeking || at > 600. && existing.is_none() {
            Duration::from_secs(60)
        } else if existing.is_some() {
            OLD_BUFFER_LIMIT
        } else {
            FRESH_LIMIT
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            // A read timeout may resolve while the original downloader is
            // still retrying ranges. Otherwise request a fresh media URL.
            let shared = match existing {
                Some(b) => Ok(b),
                None => reopen(&stop),
            };
            if stop.load(Ordering::Acquire) {
                return;
            }
            let result = shared.and_then(|b| {
                let source =
                    remote::prepare_stream(&b, at, Some(stop), sequential).map_err(|_| {
                        if b.denied() {
                            Failure::Transfer(remote::RangeError::Http(403))
                        } else if let Some(issue) = b
                            .snapshot()
                            .filter(|s| s.failed || s.retrying)
                            .and_then(|s| s.last_failure)
                        {
                            Failure::Transfer(issue)
                        } else if sequential {
                            Failure::Sequential
                        } else {
                            Failure::Prepare
                        }
                    })?;
                Ok((b, source))
            });
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
        Self {
            rx,
            cancel,
            started: Instant::now(),
            limit,
        }
    }
}

impl App {
    fn retry(&self) -> Option<&Retry> {
        self.connection.as_ref()?.retry.as_ref()
    }
    pub(super) fn retry_position(&self) -> Option<f32> {
        self.retry().map(|r| r.at)
    }
    pub(super) fn retry_active(&self) -> Option<bool> {
        self.retry().map(|r| !matches!(r.phase, Phase::Paused))
    }
    pub(super) fn reconnecting(&self) -> bool {
        self.retry().is_some()
    }
    pub(super) fn stream_snapshot(&self) -> Option<remote::Snapshot> {
        let c = self.connection.as_ref()?;
        self.buffers.get(&c.video)?.snapshot()
    }
    pub(super) fn retry_status(&self) -> Option<&'static str> {
        let r = self.retry()?;
        Some(match r.phase {
            Phase::Paused if r.denied => "Dijeda (HTTP 403)",
            Phase::Paused => "Dijeda",
            _ if !r.interrupted => "Memuat posisi",
            Phase::Wait(_) => "Menunggu percobaan ulang",
            Phase::Loading(_) => "Menyambung kembali",
        })
    }

    pub(super) fn retry_available(&self) -> bool {
        !self.library.offline
            && self.retry().is_some_and(|r| {
                !r.seeking
                    && match &r.phase {
                        Phase::Loading(w) => w.started.elapsed() >= RETRY_GUARD,
                        Phase::Wait(until) => *until > Instant::now(),
                        Phase::Paused => false,
                    }
            })
    }
    pub(super) fn retry_now(&mut self) {
        if let Some(id) = self.current {
            self.resume_interrupted(id);
        }
    }

    pub(super) fn retry_notice(&self) -> Option<String> {
        let retry = self.retry().filter(|r| !r.dismissed)?;
        // A normal seek or session resume can also use the recovery worker.
        // An actual failure clears seeking and surfaces the recovery controls.
        if retry.seeking && !self.library.offline && !matches!(retry.phase, Phase::Paused) {
            return None;
        }
        let at = clock(retry.at);
        Some(if self.library.offline {
            format!("Tertahan di {at}. Matikan mode offline untuk melanjutkan.")
        } else if retry.denied {
            format!(
                "Akses audio ditolak (HTTP 403). Dijeda di {at}. Tekan Play untuk mencoba lagi."
            )
        } else if matches!(retry.phase, Phase::Paused) {
            format!("Dijeda di {at}. Tekan Play untuk melanjutkan.")
        } else {
            format!("Menyambung kembali dari {at}…")
        })
    }

    pub(super) fn dismiss_retry(&mut self) {
        if let Some(r) = self.connection.as_mut().and_then(|c| c.retry.as_mut()) {
            r.dismissed = true;
        }
    }

    // Catch an interrupted EOF even when a media key beats the next UI poll.
    fn capture_interruption(&mut self, starved: bool) {
        let Some(c) = &self.connection else { return };
        if self.current != Some(c.id)
            || c.retry.is_some()
            || self.waiting.is_some()
            || self.video.playhead().is_some()
        {
            return;
        }
        if !starved && !(self.audio.as_ref().is_some_and(Audio::ended) && self.interrupted_stream())
        {
            return;
        }
        let at = self.position();
        let snapshot = self.stream_snapshot();
        self.diagnostics.record(
            c.id,
            at,
            Event::interruption(snapshot, starved, c.fault.load(Ordering::Acquire)),
        );
        if let Some(audio) = &mut self.audio {
            audio.stop();
        }
        let c = self.connection.as_mut().unwrap();
        c.interrupt(at);
        let retry = c.retry.as_mut().unwrap();
        retry.interrupted = true;
        if self.buffers.get(&c.video).is_some_and(|b| b.denied()) {
            retry.denied = true;
            retry.phase = Phase::Paused;
            self.diagnostics.record(c.id, at, Event::Denied);
        }
        if starved {
            self.buffers.remove(&c.video);
        }
    }

    // Explicit Play on the same row skips backoff. Don't start duplicate
    // requests on double-click or abandon a routine seek in progress.
    pub(super) fn resume_interrupted(&mut self, id: usize) -> bool {
        if self.current != Some(id) {
            return false;
        }
        self.capture_interruption(false);
        if self.retry_active() == Some(false) || self.retry_available() {
            self.restart_retry();
        }
        self.reconnecting()
    }

    fn restart_retry(&mut self) {
        let Some(c) = &mut self.connection else {
            return;
        };
        let Some(r) = &mut c.retry else { return };
        if self.library.offline {
            r.dismissed = false;
            return;
        }
        // Skip the delay without forgetting the failed strategy. Cancelling
        // an in-flight request does not count as another failed attempt.
        if matches!(r.phase, Phase::Loading(_)) {
            c.attempts = c.attempts.saturating_sub(1);
        }
        if c.attempts >= MAX_ATTEMPTS || r.denied {
            c.attempts = 0;
        }
        r.denied = false;
        r.fresh = !r.seeking;
        if r.fresh {
            r.sequential = r.at > 0.;
            r.next_alternate = false;
        }
        r.phase = Phase::Wait(Instant::now());
    }

    pub(super) fn interrupted_stream(&self) -> bool {
        let Some(c) = &self.connection else {
            return false;
        };
        c.fault.load(Ordering::Acquire) || self.buffers.get(&c.video).is_some_and(|b| !b.complete())
    }

    pub(super) fn toggle_reconnect(&mut self) -> bool {
        let Some(c) = self.connection.as_mut() else {
            return false;
        };
        let Some(r) = &mut c.retry else {
            return false;
        };
        if matches!(r.phase, Phase::Paused) {
            self.restart_retry();
        } else {
            r.phase = Phase::Paused;
        }
        true
    }

    pub(super) fn seek_retry(&mut self, pos: f32) -> bool {
        let Some(c) = self.connection.as_mut() else {
            return false;
        };
        let Some(r) = &mut c.retry else {
            return false;
        };
        r.at = pos.max(0.);
        r.seeking = true;
        r.sequential = false;
        r.next_alternate = false;
        c.attempts = 0;
        if !matches!(r.phase, Phase::Paused) {
            r.phase = Phase::Wait(Instant::now());
        }
        true
    }

    pub(super) fn poll_reconnect(&mut self, ctx: &egui::Context) {
        self.poll_reconnect_with(ctx, stream::reopen);
    }

    fn poll_reconnect_with(
        &mut self,
        ctx: &egui::Context,
        reopen: impl FnOnce(&str, &AtomicBool, bool) -> Result<Buffer, Failure> + Send + 'static,
    ) {
        let stall = self.audio.as_mut().and_then(|a| a.stall(Instant::now()));
        if stall == Some(audio::Stall::Output) {
            self.reopen_stalled_output();
        }
        let Some(c) = &mut self.connection else {
            return;
        };
        if self.current != Some(c.id) || self.waiting.is_some() {
            self.connection = None;
            return;
        }
        if c.retry.is_none() {
            if self.video.playhead().is_none() && c.monitor.due() {
                if let Some(event) = self
                    .buffers
                    .get(&c.video)
                    .and_then(|b| b.snapshot())
                    .and_then(|s| c.monitor.observe(s))
                {
                    let id = c.id;
                    self.diagnostics.record(id, self.position(), event);
                }
            }
            self.capture_interruption(stall == Some(audio::Stall::Decoder));
        }

        let c = self.connection.as_mut().unwrap();
        let Some(retry) = &mut c.retry else { return };
        if matches!(retry.phase, Phase::Paused) {
            return;
        }
        if self.library.offline
            || c.attempts >= MAX_ATTEMPTS && matches!(retry.phase, Phase::Wait(_))
        {
            self.diagnostics.record(
                c.id,
                retry.at,
                if self.library.offline {
                    Event::Offline
                } else {
                    Event::Exhausted
                },
            );
            retry.phase = Phase::Paused;
            return;
        }
        let result = match &retry.phase {
            Phase::Paused => return,
            Phase::Wait(until) => {
                if let Some(delay) = until.checked_duration_since(Instant::now()) {
                    ctx.request_repaint_after(delay);
                    return;
                }
                let existing = self
                    .buffers
                    .remove(&c.video)
                    .filter(|b| !retry.fresh && c.attempts == 0 && !b.failed());
                // The first fresh request should follow the same path as
                // selecting the song anew, even after a stale buffer timed out.
                let alternate = retry.next_alternate;
                if existing.is_none() {
                    retry.fresh = true;
                    retry.next_alternate = !alternate;
                }
                c.attempts += 1;
                if retry.sequential {
                    self.diagnostics.record(c.id, retry.at, Event::Sequential);
                }
                let video = c.video.clone();
                retry.phase = Phase::Loading(Worker::start(
                    retry.at,
                    existing,
                    retry.seeking,
                    retry.sequential,
                    ctx.clone(),
                    move |stop| reopen(&video, stop, alternate),
                ));
                return;
            }
            Phase::Loading(worker) => match worker.rx.try_recv() {
                Ok(res) => res,
                Err(mpsc::TryRecvError::Empty) if worker.started.elapsed() < worker.limit => return,
                Err(mpsc::TryRecvError::Empty) => Err(Failure::Timeout),
                Err(mpsc::TryRecvError::Disconnected) => Err(Failure::Worker),
            },
        };
        // Do not call play_id here: doing so would reset the lyric
        // state, A/B markers and history, or briefly play the intro again.
        let restored = result.and_then(|(shared, source)| {
            // A fresh intro alone is not proof of recovery. The refill can
            // already have failed while the decoder was priming this position.
            if shared.denied() {
                return Err(Failure::Transfer(remote::RangeError::Http(403)));
            }
            let audio = self.audio.as_mut().ok_or(Failure::Output)?;
            let fault = source.interrupted.clone();
            audio
                .resume_source(
                    source,
                    retry.at,
                    if self.muted { 0. } else { self.library.volume },
                )
                .map_err(|_| Failure::Output)?;
            c.fault = fault;
            if retry.fresh {
                c.monitor = Default::default();
            }
            self.buffers.insert(c.video.clone(), shared);
            Ok(())
        });
        match restored {
            Ok(()) => {
                if retry.interrupted {
                    self.diagnostics
                        .record(c.id, retry.at, Event::Restored(c.attempts));
                }
                self.last_playback = format!("Streaming dilanjutkan dari {}.", clock(retry.at));
                c.retry = None;
            }
            Err(cause) => {
                retry.seeking = false;
                retry.interrupted = true;
                if matches!(cause, Failure::Transfer(remote::RangeError::Http(403))) {
                    retry.denied = true;
                    retry.phase = Phase::Paused;
                    self.diagnostics.record(c.id, retry.at, Event::Denied);
                    ctx.request_repaint();
                    return;
                }
                // One immediate retry through the ordinary song opener, with
                // a new window and no absolute seek. Further failures back off.
                let change_method = !retry.sequential
                    && retry.at > 0.
                    && matches!(
                        cause,
                        Failure::Prepare | Failure::Transfer(_) | Failure::Timeout
                    );
                if change_method {
                    retry.sequential = true;
                    retry.next_alternate = false;
                }
                let immediate = !retry.fresh || (change_method && c.attempts == 1);
                let delay = RETRY_DELAYS.get(c.attempts.saturating_sub(1) as usize);
                self.diagnostics.record(
                    c.id,
                    retry.at,
                    Event::RetryFailed {
                        attempt: c.attempts,
                        cause,
                        delay: delay.map(|&d| if immediate { 0 } else { d }),
                    },
                );
                retry.phase = match delay {
                    Some(_) if immediate => Phase::Wait(Instant::now()),
                    Some(&secs) => Phase::Wait(Instant::now() + Duration::from_secs(secs)),
                    None => Phase::Paused,
                };
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;
    const CLIP: &[u8] = include_bytes!("../tests/long-dash.m4a");

    fn broken() -> Buffer {
        remote::fixture(&CLIP[..CLIP.len() * 2 / 5], CLIP.len())
    }
    fn setup() -> App {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.first = false;
        app.muted = true;
        let source = remote::decoder(&broken()).unwrap();
        app.connection = Some(Connection::new(0, "testlocal01".into(), &source));
        app.library.tracks.push(Track {
            path: stream::path_for("testlocal01").unwrap(),
            title: "Tone".into(),
            artist: String::new(),
            album: String::new(),
            seconds: 30.,
        });
        app.current = Some(0);
        app.queue = vec![0, 1];
        app
    }

    #[test]
    fn seek_progress_is_quiet_but_an_interruption_is_visible() {
        let mut app = setup();
        app.connection.as_mut().unwrap().seek_to(12., true);
        assert!(app.retry_notice().is_none());
        app.library.offline = true;
        assert!(app.retry_notice().unwrap().contains("offline"));
        app.library.offline = false;
        app.connection.as_mut().unwrap().interrupt(13.);
        assert!(app.retry_notice().unwrap().contains("0:13"));
        app.toggle_reconnect();
        assert!(app.retry_notice().unwrap().contains("Play"));
    }

    #[test]
    fn decoder_reports_interruption_and_prepares_remaining_audio() {
        let source = remote::decoder(&broken()).unwrap();
        let fault = source.interrupted.clone();
        let rate = source.sample_rate() as usize * source.channels() as usize;
        let played = source.count();
        assert!(fault.load(Ordering::Acquire));
        let at = played as f32 / rate as f32;
        assert!(at > 5. && at < 20., "{at}");
        let (_, rest) = prepare(remote::fixture(CLIP, CLIP.len()), at).unwrap();
        let ended = rest.interrupted.clone();
        let seconds = (rest.count() + played) as f32 / rate as f32;
        assert!((seconds - 30.).abs() < 0.15, "{seconds}");
        assert!(!ended.load(Ordering::Acquire));
    }

    #[test]
    fn same_song_play_after_an_outage_keeps_queue_position_and_dismissal() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(24.25);
        c.attempts = MAX_ATTEMPTS;
        app.poll(&ctx);
        assert!(app.retry_notice().unwrap().contains("0:24"));
        app.dismiss_retry();
        assert!(app.play_list(vec![0], 0));
        assert_eq!(app.queue, vec![0, 1]);
        assert_eq!(app.position(), 24.25);
        assert_eq!(app.retry_active(), Some(true));
        assert!(app.waiting.is_none());
        assert!(app.downloads.is_empty());
        let (tx, rx) = mpsc::channel();
        let c = app.connection.as_mut().unwrap();
        c.attempts = 1;
        c.retry.as_mut().unwrap().phase = Phase::Loading(Worker {
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            started: Instant::now(),
            limit: FRESH_LIMIT,
        });
        tx.send(Err(Failure::Open)).unwrap();
        app.poll_reconnect(&ctx);
        app.play_queue(0);
        assert!(app.retry_notice().is_none());
        assert!(app.status.is_empty());
        assert_eq!(app.position(), 24.25);
        assert!(app.playing());
        app.toggle_play();
        assert!(!app.playing());
    }

    #[test]
    fn replaying_the_same_truncated_intro_is_not_recovery() {
        use rodio::Source;
        let cut = remote::fixture(&CLIP[..CLIP.len() * 83 / 100], CLIP.len());
        assert!(remote::playback(&cut, 24.).is_ok());
        assert!(prepare(cut, 24.).is_err());
        let (_, rest) = prepare(remote::fixture(CLIP, CLIP.len()), 24.).unwrap();
        let rate = rest.sample_rate() as f32 * rest.channels() as f32;
        let remaining = rest.count() as f32 / rate;
        assert!((remaining - 6.).abs() < 0.15, "{remaining}");
    }

    #[test]
    fn forbidden_reopen_pauses_without_alternate_or_queue_change() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let at = 65.375;
        app.library.tracks[0].seconds = 193.;
        app.connection.as_mut().unwrap().interrupt(at);
        let (tx, rx) = mpsc::channel();
        app.poll_reconnect_with(&ctx, move |_, _, alternate| {
            tx.send(alternate).unwrap();
            Err(Failure::Transfer(remote::RangeError::Http(403)))
        });
        assert!(!rx.recv_timeout(Duration::from_secs(4)).unwrap());
        let until = Instant::now() + Duration::from_secs(4);
        while app.retry_active() == Some(true) {
            app.poll_reconnect_with(&ctx, |_, _, _| panic!("unexpected automatic retry"));
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.retry_active(), Some(false));
        assert_eq!(app.position(), at);
        assert!(app.retry_notice().unwrap().contains("HTTP 403"));
        let report = app.streaming_report();
        assert!(report.contains("HTTP 403") && !report.contains("tersambung kembali"));
        app.save_session();
        assert_eq!(app.library.session.as_ref().unwrap().position, at);
        app.toggle_play();
        assert_eq!(app.retry_active(), Some(true));
        assert!(app.retry().unwrap().fresh && app.retry().unwrap().sequential);
        assert_eq!(app.position(), at);
        assert_eq!(app.queue, vec![0, 1]);
        assert_eq!(app.current, Some(0));
    }

    #[test]
    fn terminal_refill_denial_waits_for_explicit_play_on_same_song() {
        use crate::remote::window_tests::Server;
        use std::io::Read;
        let mut app = setup();
        let server = Server::until(CLIP.to_vec(), 65536);
        let buffer = server.open(30.);
        let mut input = remote::reader(&buffer);
        assert!(input.read_to_end(&mut Vec::new()).is_err());
        assert!(buffer.denied());
        app.buffers.insert("testlocal01".into(), buffer);
        app.capture_interruption(true);
        assert_eq!(app.retry_active(), Some(false));
        assert!(app.streaming_report().contains("HTTP 403"));
        assert!(app.resume_interrupted(0));
        assert_eq!(app.retry_active(), Some(true));
        assert_eq!(app.queue, vec![0, 1]);
    }

    #[test]
    fn exhausted_retries_keep_position_for_manual_play_and_session() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(11.5);
        c.attempts = MAX_ATTEMPTS;
        app.poll(&ctx);
        assert!(!app.playing());
        assert_eq!(app.retry_active(), Some(false));
        assert_eq!(app.position(), 11.5);
        assert_eq!(app.cursor, 0);
        assert_eq!(app.current, Some(0));
        app.save_session();
        assert_eq!(app.library.session.as_ref().unwrap().position, 11.5);
        app.toggle_play();
        assert!(app.playing());
        assert_eq!(app.connection.as_ref().unwrap().attempts, 0);
        app.toggle_play();
        app.seek(9.);
        assert_eq!(app.position(), 9.);
        assert!(!app.playing());
    }

    #[test]
    fn play_replaces_stale_worker_but_does_not_duplicate_fresh_request() {
        let mut app = setup();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(74.75);
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        c.retry.as_mut().unwrap().phase = Phase::Loading(Worker {
            rx,
            cancel: cancel.clone(),
            started: Instant::now(),
            limit: FRESH_LIMIT,
        });
        app.play_queue(0);
        assert!(!app.retry_available());
        assert!(!cancel.load(Ordering::Acquire));
        if let Phase::Loading(w) = &mut app
            .connection
            .as_mut()
            .unwrap()
            .retry
            .as_mut()
            .unwrap()
            .phase
        {
            w.started -= RETRY_GUARD;
        }
        assert!(app.retry_available());
        app.play_queue(0);
        assert!(cancel.load(Ordering::Acquire));
        assert!(tx.send(Err(Failure::Open)).is_err());
        assert!(app.retry().unwrap().fresh);
        assert_eq!(app.position(), 74.75);
        assert_eq!(app.queue, vec![0, 1]);
        assert_eq!(app.current, Some(0));
    }

    #[test]
    fn stalled_attempt_times_out_and_play_bypasses_backoff() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(19.5);
        c.attempts = 5;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let r = c.retry.as_mut().unwrap();
        r.fresh = true;
        r.phase = Phase::Loading(Worker {
            rx,
            cancel: cancel.clone(),
            started: Instant::now() - FRESH_LIMIT,
            limit: FRESH_LIMIT,
        });
        app.poll_reconnect(&ctx);
        assert!(cancel.load(Ordering::Acquire));
        assert!(tx.send(Err(Failure::Open)).is_err());
        let report = app.streaming_report();
        assert!(report.contains("Percobaan 5 · Waktu penyambungan habis"));
        assert!(report.contains("coba lagi dalam 60 dtk"));
        assert!(app.retry_available());
        assert!(
            matches!(app.retry().unwrap().phase, Phase::Wait(t) if t > Instant::now() + Duration::from_secs(55))
        );
        app.media_command(media::Command::Play);
        assert!(matches!(app.retry().unwrap().phase, Phase::Wait(t) if t <= Instant::now()));
        assert_eq!(app.position(), 19.5);
        app.toggle_play();
        assert_eq!(app.retry_active(), Some(false));
        app.library.offline = true;
        app.retry_now();
        app.poll_reconnect(&ctx);
        assert!(!app.playing());
        assert_eq!(app.position(), 19.5);
    }

    #[test]
    #[ignore = "local HTTP server and muted audio output"]
    fn stuck_stream_reopens_at_multiple_positions_without_replacing_queue() {
        use crate::remote::window_tests::{long_tone, Server};
        let server = Arc::new(Server::new(long_tone()));
        let ctx = egui::Context::default();
        let mut app = setup();
        app.library.tracks[0].seconds = 501.55;
        app.ensure_audio().unwrap().duration = 501.55;
        app.a = Some(3.);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for (n, at) in [9.25, 64., 152.75, 341.5].into_iter().enumerate() {
            // Stand in for a stalled downloader that has not yet reported failure.
            app.audio.as_mut().unwrap().stop();
            let c = app.connection.as_mut().unwrap();
            c.interrupt(at);
            let (tx, rx) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let r = c.retry.as_mut().unwrap();
            c.attempts = 1;
            r.phase = Phase::Loading(Worker {
                rx,
                cancel: cancel.clone(),
                started: Instant::now() - OLD_BUFFER_LIMIT,
                limit: OLD_BUFFER_LIMIT,
            });
            if n == 1 {
                app.retry_now();
            } else if n == 2 {
                app.toggle_play();
                app.toggle_play();
            } else {
                app.poll_reconnect(&ctx);
            }
            assert!(cancel.load(Ordering::Acquire));
            assert!(tx.send(Err(Failure::Open)).is_err());
            assert_eq!(app.position(), at);
            let until = Instant::now() + Duration::from_secs(10);
            while app.reconnecting() {
                assert!(Instant::now() < until, "stuck at {at}");
                let server = server.clone();
                let calls = calls.clone();
                app.poll_reconnect_with(&ctx, move |video, _, alternate| {
                    assert_eq!(video, "testlocal01");
                    assert!(!alternate);
                    calls.fetch_add(1, Ordering::Relaxed);
                    Ok(server.open(501.55))
                });
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(200));
            let after = app.position();
            println!("Local reconnect {at:.3}s -> {after:.3}s");
            assert!(app.playing() && after > at && after < at + 1.);
            assert_eq!(calls.load(Ordering::Relaxed), n + 1);
            assert_eq!(app.a, Some(3.));
            assert_eq!(app.queue, vec![0, 1]);
            assert_eq!((app.current, app.cursor), (Some(0), 0));
        }
        app.audio.as_mut().unwrap().stop();
    }

    #[test]
    fn manual_retry_preserves_failure_count_and_switches_method() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(91.);
        c.attempts = 1;
        let r = c.retry.as_mut().unwrap();
        r.fresh = true;
        r.next_alternate = true;
        let (tx, rx) = mpsc::channel();
        r.phase = Phase::Loading(Worker {
            rx,
            cancel: Default::default(),
            started: Instant::now(),
            limit: FRESH_LIMIT,
        });
        tx.send(Err(Failure::Open)).unwrap();
        app.poll_reconnect(&ctx);
        assert!(app.retry_available());
        app.retry_now();
        assert_eq!(app.connection.as_ref().unwrap().attempts, 1);
        let r = app.retry().unwrap();
        assert!(r.fresh && r.sequential && !r.next_alternate);
        assert_eq!(r.at, 91.);
        assert!(matches!(r.phase,Phase::Wait(t) if t<=Instant::now()));
        app.seek(47.);
        assert!(!app.retry().unwrap().sequential);
        assert_eq!(app.position(), 47.);
    }

    #[test]
    #[ignore = "local HTTP server and muted audio output"]
    fn failed_position_recovers_automatically_on_a_clean_stream() {
        use crate::remote::window_tests::{long_tone, Server};
        let data = long_tone();
        let server = Arc::new(Server::new(data.clone()));
        let ctx = egui::Context::default();
        let mut app = setup();
        app.library.tracks[0].seconds = 501.55;
        app.ensure_audio().unwrap().duration = 501.55;
        app.library.history = vec![0, 1];
        app.a = Some(5.);
        for at in [24.25, 91., 164.75] {
            app.audio.as_mut().unwrap().stop();
            app.buffers.clear();
            app.connection.as_mut().unwrap().interrupt(at);
            // The header/first packet works, but the requested position is missing.
            let mut incomplete = Some(remote::fixture(&data[..65_536], data.len()));
            let mut opened = 0;
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.reconnecting() {
                assert!(Instant::now() < deadline, "{}", app.streaming_report());
                assert_eq!(app.position(), at);
                let server = server.clone();
                let first = if matches!(app.retry().unwrap().phase, Phase::Wait(_)) {
                    opened += 1;
                    incomplete.take()
                } else {
                    None
                };
                app.poll_reconnect_with(&ctx, move |video, _, alt| {
                    assert_eq!(video, "testlocal01");
                    assert!(!alt);
                    Ok(first.unwrap_or_else(|| server.open(501.55)))
                });
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(opened, 2);
            std::thread::sleep(Duration::from_millis(220));
            assert!(app.playing() && app.position() > at && app.position() < at + 1.);
            assert_eq!(app.queue, vec![0, 1]);
            assert_eq!(app.library.history, vec![0, 1]);
            assert_eq!((app.current, app.cursor, app.a), (Some(0), 0, Some(5.)));
            let report = app.streaming_report();
            assert!(
                report.contains("membaca berurutan") && report.contains("percobaan 2"),
                "{report}"
            );
            println!("Recovered {at:.2} -> {:.2}", app.position());
        }
        app.audio.as_mut().unwrap().stop();
    }

    #[test]
    fn changed_track_discards_stale_result() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let c = app.connection.as_mut().unwrap();
        c.interrupt(10.);
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        c.retry.as_mut().unwrap().phase = Phase::Loading(Worker {
            rx,
            cancel: cancel.clone(),
            started: Instant::now(),
            limit: FRESH_LIMIT,
        });
        app.current = Some(1);
        app.poll_reconnect(&ctx);
        assert!(cancel.load(Ordering::Acquire));
        assert!(tx.send(Err(Failure::Open)).is_err());
        assert!(app.connection.is_none());
        assert_eq!(app.current, Some(1));
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn interrupted_sink_resumes_without_changing_queue_or_restarting() {
        let mut app = setup();
        let ctx = egui::Context::default();
        let buffer = broken();
        let source = remote::decoder(&buffer).unwrap();
        let id = "testlocal01".to_string();
        app.connection = Some(Connection::new(0, id.clone(), &source));
        app.buffers.insert(id.clone(), buffer);
        let audio = app.ensure_audio().unwrap();
        audio.load_source(Box::new(source), 30., 0.).unwrap();
        audio.seek(8.).unwrap();
        let until = Instant::now() + Duration::from_secs(12);
        while !audio.ended() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        // Simulate loss of connectivity. Do not access a public service in tests.
        app.library.offline = true;
        app.poll(&ctx);
        let at = app.position();
        assert!(at > 8. && at < 18., "{at}");
        assert_eq!(app.retry_active(), Some(false));
        assert_eq!((app.cursor, app.current), (0, Some(0)));
        app.library.offline = false;
        let c = app.connection.as_mut().unwrap();
        c.retry.as_mut().unwrap().phase = Phase::Loading(Worker::start(
            at,
            Some(remote::fixture(CLIP, CLIP.len())),
            false,
            false,
            ctx.clone(),
            |_| panic!("expected to reuse the recovered buffer"),
        ));
        let until = Instant::now() + Duration::from_secs(5);
        while app.reconnecting() {
            assert!(Instant::now() < until);
            app.poll_reconnect(&ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(180));
        assert!(
            app.position() > at && app.position() < at + 1.,
            "{} vs {at}",
            app.position()
        );
        assert_eq!((app.cursor, app.current), (0, Some(0)));
        assert!(app.playing());
        app.seek(1.);
        assert!((app.position() - 1.).abs() < 0.2);
        app.audio.as_mut().unwrap().stop();
    }
}
