//! Keep frequent position writes off the UI thread. Only the newest unsent
//! checkpoint matters, even when the disk is slower than the player.
use super::*;
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

const LIMIT: u64 = 64 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Checkpoint {
    generation: u64,
    current: usize,
    position: f32,
    progress: wrapped::Progress,
    listening: wrapped::Listening,
}

impl Checkpoint {
    pub(super) fn new(session: &Session, current: usize, listening: &wrapped::Listening) -> Self {
        Self {
            generation: session.generation,
            current,
            position: session.position,
            progress: session.listening_progress,
            listening: listening.for_track(current),
        }
    }

    fn read(path: &Path) -> Option<Self> {
        let file = fs::File::open(path.with_file_name("progress.json")).ok()?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::other("Session checkpoint too large"));
        }
        model::replace_json(&path.with_file_name("progress.json"), &bytes)
    }
}

pub(crate) fn recover(path: &Path, library: &mut Library) {
    let Some(session) = library.session.as_mut().filter(|s| s.generation != 0) else {
        return;
    };
    let Some(saved) = Checkpoint::read(path) else {
        return;
    };
    if saved.generation != session.generation
        || Some(saved.current) != session.current
        || saved.current >= library.tracks.len()
        || !saved.position.is_finite()
        || saved.position < 0.0
    {
        return;
    }
    session.position = saved.position;
    session.listening_progress = saved.progress;
    library
        .listening
        .restore_track(saved.current, saved.listening);
}

#[derive(Default)]
struct Mailbox {
    latest: Option<Checkpoint>,
    failed: bool,
}

pub(super) struct Writer {
    mailbox: Arc<Mutex<Mailbox>>,
    wake: Option<mpsc::SyncSender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Writer {
    pub(super) fn start(path: PathBuf, repaint: Option<egui::Context>) -> io::Result<Self> {
        let mailbox = Arc::new(Mutex::new(Mailbox::default()));
        let pending = mailbox.clone();
        let (wake, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("session-save".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                while rx.recv().is_ok() {
                    let next = pending.lock().unwrap().latest.take();
                    if let Some(next) = next {
                        if next.write(&path).is_err() {
                            pending.lock().unwrap().failed = true;
                            if let Some(ctx) = &repaint {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            mailbox,
            wake: Some(wake),
            worker: Some(worker),
        })
    }

    pub(super) fn submit(&self, next: Checkpoint) -> bool {
        self.mailbox.lock().unwrap().latest = Some(next);
        // A full channel already guarantees a wake-up after the current write.
        !matches!(
            self.wake.as_ref().unwrap().try_send(()),
            Err(mpsc::TrySendError::Disconnected(_))
        )
    }

    pub(super) fn failed(&self) -> bool {
        std::mem::take(&mut self.mailbox.lock().unwrap().failed)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
