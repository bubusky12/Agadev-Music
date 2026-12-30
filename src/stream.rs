// Both the in-memory stream and the optional file cache feed the native player.
use super::*;
use remote::OpenError;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock, RwLock,
    },
    time::SystemTime,
};

const CACHE_LIMIT: u64 = 1_000_000_000;
const TIMEOUT: Duration = Duration::from_secs(180);
// Allow another range to arrive before the incoming track starts to play.
const PREFETCH_LEAD: f32 = 6.;

fn promote_next(duration: f32, position: f32, crossfade: f32) -> bool {
    // Match the transport's fade limit for short songs. Unknown durations
    // stay at the preview size until remote::playback opens the track.
    duration.is_finite()
        && duration > 0.
        && duration - position <= PREFETCH_LEAD + crossfade.min(duration / 2.)
}

pub const MISSING: &str = "yt-dlp belum ada. Jalankan setup-youtube.bat, atau taruh yt-dlp.exe dan deno.exe di folder yang sama dengan agadev-music.exe.";

pub fn cache_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| Some(Library::location()?.parent()?.join("stream-cache")))
        .as_deref()
}
static CUSTOM: RwLock<Option<PathBuf>> = RwLock::new(None);
/// Choose another folder for cached audio. A subfolder is used, so that trimming the
/// cache can never touch the user's own files.
pub fn set_store(folder: Option<&Path>) {
    if let Ok(mut custom) = CUSTOM.write() {
        *custom = folder.map(|f| f.join("agadev-cache"));
    }
}
/// The folder cached audio and lyrics are really kept in.
pub fn store_dir() -> Option<PathBuf> {
    CUSTOM
        .read()
        .ok()
        .and_then(|c| c.clone())
        .or_else(|| cache_dir().map(Path::to_path_buf))
}
/// Where the file for a library entry is. Online entries keep one fixed identity in
/// the library, whichever cache folder is chosen.
pub fn real(path: &Path) -> PathBuf {
    match (id_ref(path), store_dir()) {
        (Some(id), Some(dir)) => dir.join(format!("{id}.m4a")),
        _ => path.to_path_buf(),
    }
}
pub fn video_id(s: &str) -> bool {
    s.len() == 11 && music::valid(s)
}
pub fn path_for(id: &str) -> Option<PathBuf> {
    video_id(id).then(|| cache_dir().map(|d| d.join(format!("{id}.m4a"))))?
}
/// The video ID, if this library entry is a streamed song rather than the user's own file.
pub fn id_of(path: &Path) -> Option<String> {
    id_ref(path).map(str::to_owned)
}
pub fn id_ref(path: &Path) -> Option<&str> {
    if path.parent() != cache_dir() || path.extension()? != "m4a" {
        return None;
    }
    let id = path.file_stem()?.to_str()?;
    video_id(id).then_some(id)
}
/// Cover art key for any library entry.
pub fn cover(path: &Path) -> art::Key {
    match id_ref(path) {
        Some(id) => video_cover(id),
        None => art::Key::File(path.to_path_buf()),
    }
}

pub(super) fn video_cover(id: &str) -> art::Key {
    art::Key::Remote(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
}

fn cached(video: &str) -> bool {
    store_dir().is_some_and(|dir| dir.join(format!("{video}.m4a")).is_file())
}

/// Look next to the program first, then in PATH. The working directory is never searched.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .chain(std::env::split_paths(&path).filter(|p| p.is_absolute()))
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Audio that is ready to play, with its duration in seconds (0 if unknown).
pub enum Ready {
    File(f32),
    Memory(Arc<remote::Shared>, f32, &'static str),
}

/// A running fetch. Dropping it cancels the fetch.
pub struct Job {
    rx: mpsc::Receiver<Result<Ready, OpenError>>,
    pub streaming: bool,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn start(id: String, streaming: bool, ctx: Option<egui::Context>) -> Result<Job, String> {
    // Direct streaming can work without yt-dlp; caching cannot.
    let tool = find_tool("yt-dlp");
    if tool.is_none() && !streaming {
        return Err(MISSING.into());
    }
    let dir = store_dir().ok_or("Folder data aplikasi tidak ditemukan.")?;
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    std::thread::spawn(move || {
        let deno = find_tool("deno");
        let result = if streaming {
            // Ask YouTube directly first (fast), then let yt-dlp try (slower).
            memory_stream(&id, tool.as_deref(), deno.as_deref(), &stop)
        } else if let Some(tool) = &tool {
            let done = download(tool, deno.as_deref(), &id, &dir, &stop);
            if done.is_ok() {
                trim(&dir, CACHE_LIMIT, &id);
            }
            done.map(Ready::File).map_err(OpenError::Other)
        } else {
            Err(MISSING.into())
        };
        let _ = tx.send(result);
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    });
    Ok(Job {
        rx,
        streaming,
        cancel,
    })
}

fn command(tool: &Path, deno: Option<&Path>) -> Command {
    let mut cmd = Command::new(tool);
    cmd.args(["--ignore-config", "--no-playlist", "--no-progress"])
        .args(["--socket-timeout", "20", "--retries", "3"])
        // AAC only: the built-in decoder cannot play Opus.
        .args(["-f", "140/bestaudio[ext=m4a][acodec^=mp4a.40.2]/18"]);
    if let Some(deno) = deno {
        let mut runtime = std::ffi::OsString::from("deno:");
        runtime.push(deno);
        cmd.arg("--js-runtimes").arg(runtime);
    }
    cmd
}

/// Run yt-dlp for one song and return what it printed.
fn run(mut cmd: Command, id: &str, cancel: &AtomicBool) -> Result<String, String> {
    cmd.arg("--")
        .arg(format!("https://music.youtube.com/watch?v={id}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("yt-dlp tidak bisa dijalankan: {e}"))?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Relaxed) || started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Pengunduhan dihentikan atau terlalu lama.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(e) => return Err(format!("yt-dlp gagal: {e}")),
        }
    };
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if status.success() {
        return Ok(out);
    }
    let reason = err
        .lines()
        .rev()
        .find(|l| l.starts_with("ERROR"))
        .unwrap_or("Audio tidak tersedia.");
    let reason: String = reason.chars().take(220).collect();
    Err(format!(
        "Gagal memuat lagu. {reason} (Coba jalankan setup-youtube.bat untuk memperbarui.)"
    ))
}

/// Start streaming from an address, checking that it decodes off the window's thread.
fn stream_from(
    url: &str,
    agent: &str,
    seconds: f32,
    how: &'static str,
    renew: Option<remote::Renewal>,
) -> Result<Ready, OpenError> {
    // Probe only the bounded preview. Clicking Next can reuse this same
    // in-flight job and promote the buffer without requesting a second URL.
    let shared = remote::start_stream(url, agent, seconds, renew)?;
    let probe = remote::decoder(&shared);
    if shared.denied() {
        return Err(OpenError::Forbidden);
    }
    probe?;
    Ok(Ready::Memory(shared, seconds, how))
}
fn memory_stream(
    id: &str,
    tool: Option<&Path>,
    deno: Option<&Path>,
    stop: &AtomicBool,
) -> Result<Ready, OpenError> {
    direct_stream(id).or_else(|first| match tool {
        Some(tool) if !matches!(first, OpenError::Forbidden) && !stop.load(Ordering::Relaxed) => {
            open_stream(tool, deno, id, stop)
        }
        _ => Err(first),
    })
}

pub(super) fn reopen(
    id: &str,
    stop: &AtomicBool,
    alternate: bool,
) -> Result<Arc<remote::Shared>, diagnostics::Failure> {
    let tool = find_tool("yt-dlp");
    let deno = find_tool("deno");
    // The direct URL may successfully return the intro on every attempt
    // while consistently failing on the next range.
    let ready = match tool.as_deref() {
        Some(tool) if alternate => open_stream(tool, deno.as_deref(), id, stop).or_else(|error| {
            if matches!(error, OpenError::Forbidden) || stop.load(Ordering::Acquire) {
                Err(error)
            } else {
                direct_stream(id)
            }
        }),
        _ => memory_stream(id, tool.as_deref(), deno.as_deref(), stop),
    };
    match ready.map_err(|error| match error {
        OpenError::Forbidden => diagnostics::Failure::Transfer(remote::RangeError::Http(403)),
        OpenError::Other(_) => diagnostics::Failure::Open,
    })? {
        Ready::Memory(shared, ..) => Ok(shared),
        Ready::File(_) => unreachable!("memory streams do not create files"),
    }
}

fn direct_stream(id: &str) -> Result<Ready, OpenError> {
    let found = music::audio_url(id)?;
    let video = id.to_owned();
    stream_from(
        &found.url,
        found.agent,
        found.seconds,
        "langsung dari YouTube",
        Some(Arc::new(move || {
            music::audio_url(&video).ok().map(|a| a.url)
        })),
    )
}

/// Ask yt-dlp for the audio address only, then start streaming it into memory.
fn open_stream(
    tool: &Path,
    deno: Option<&Path>,
    id: &str,
    cancel: &AtomicBool,
) -> Result<Ready, OpenError> {
    if !video_id(id) {
        return Err("ID lagu tidak valid.".into());
    }
    let mut cmd = command(tool, deno);
    cmd.args([
        "--print",
        "%(urls)s",
        "--print",
        "%(http_headers.User-Agent)s",
    ])
    .args(["--print", "%(duration)s"]);
    let out = run(cmd, id, cancel)?;
    let mut lines = out.lines().map(str::trim);
    let url = lines.next().ok_or("Alamat audio tidak ada.")?;
    let agent = lines.next().unwrap_or("Mozilla/5.0");
    let seconds = lines.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    stream_from(url, agent, seconds, "alamat dari yt-dlp", None)
}

/// Returns the duration in seconds (0 if unknown). The final file appears only on success.
fn download(
    tool: &Path,
    deno: Option<&Path>,
    id: &str,
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<f32, String> {
    if !video_id(id) {
        return Err("ID lagu tidak valid.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Tidak bisa membuat cache: {e}"))?;
    // A unique name, so a cancelled download can never collide with a retry.
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let part = format!("{id}.{nonce}.tmp.m4a");
    let mut cmd = command(tool, deno);
    cmd.args(["--no-mtime", "--max-filesize", "200M"])
        .args(["--no-simulate", "--print", "after_move:%(duration)s"])
        .arg("-P")
        .arg(dir)
        .args(["-o", &part]);
    let part = dir.join(part);
    let out = run(cmd, id, cancel).and_then(|out| {
        if part.is_file() {
            Ok(out)
        } else {
            Err("Gagal memuat lagu. Audio tidak tersedia.".into())
        }
    });
    let out = out.inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    std::fs::rename(&part, dir.join(format!("{id}.m4a")))
        .map_err(|e| format!("Tidak bisa menyimpan audio: {e}"))?;
    Ok(out
        .lines()
        .rev()
        .find_map(|l| l.trim().parse().ok())
        .unwrap_or(0.0))
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Delete the oldest cached songs once the cache is larger than `limit`.
fn trim(dir: &Path, limit: u64, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| {
                (
                    m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    m.len(),
                    e.path(),
                )
            })
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        // Only remove finished songs that this module created.
        if path.extension().is_some_and(|x| x == "m4a")
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| video_id(s) && s != keep)
            && std::fs::remove_file(&path).is_ok()
        {
            total -= size;
        }
    }
}

/// Move saved lyrics (including manual timing) to a new cache folder.
fn move_lyrics(old: &Path, new: &Path) {
    for entry in std::fs::read_dir(old).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let ours = name
            .split_once('.')
            .is_some_and(|(id, ext)| video_id(id) && matches!(ext, "lrc" | "lrc.bak"));
        let target = new.join(name);
        if ours && !target.exists() && std::fs::copy(entry.path(), &target).is_ok() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl App {
    /// Songs the user actually has: their files, plus streamed songs they played or saved.
    pub(super) fn visible_tracks(&self) -> Vec<usize> {
        self.library_index
            .streams(&self.library.tracks)
            .visible(&self.library)
    }
    /// Prefetched queue entries can be ready before they own a library index.
    pub(super) fn ready(&self, id: usize) -> bool {
        let Some(v) = self.library.queue_video(id) else {
            return id < self.library.tracks.len();
        };
        self.buffers.get(v).is_some_and(|b| !b.failed())
            || (!self.downloads.contains_key(v) && cached(v))
    }
    /// Stop the old song and start `id` once its audio has arrived.
    pub(super) fn fetch_then_play(&mut self, id: usize, video: String) -> bool {
        self.buffers.remove(&video);
        if self.library.offline {
            self.status = "Lagu ini belum ada di cache. Matikan mode offline.".into();
            return false;
        }
        if !self.downloads.contains_key(&video) {
            match start(video.clone(), self.library.stream, self.repaint.clone()) {
                Ok(job) => {
                    self.downloads.insert(video.clone(), job);
                }
                Err(e) => {
                    self.diagnostics
                        .record(id, 0., diagnostics::Event::StartupFailed);
                    self.status = e;
                    return false;
                }
            }
        }
        // Cancel downloads for songs the user skipped past.
        self.downloads.retain(|v, _| *v == video);
        self.video.reset();
        self.connection = None;
        self.failed.remove(&video);
        self.autoplay = None;
        if let Some(a) = &mut self.audio {
            a.stop();
            a.duration = 0.0;
        }
        self.current = Some(id);
        self.keep_buffers(Some(&video));
        self.waiting = Some(id);
        self.asked = Instant::now();
        self.fallback.clear();
        self.a = None;
        self.b = None;
        self.lyrics.replace(Vec::new());
        self.lyrics_online.cancel();
        self.lyric_index = None;
        // The player already shows the selected track while it loads.
        self.status.clear();
        true
    }
    pub(super) fn poll_downloads(&mut self) {
        let done: Vec<_> = self
            .downloads
            .iter()
            .filter_map(|(video, job)| match job.rx.try_recv() {
                Ok(result) => Some((video.clone(), result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some((video.clone(), Err("Pengunduhan berhenti.".into())))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            })
            .collect();
        let completed = !done.is_empty();
        for (video, result) in done {
            let streamed = self.downloads.remove(&video).is_some_and(|j| j.streaming);
            let waiting = self.waiting.filter(|&i| {
                self.library
                    .tracks
                    .get(i)
                    .and_then(|t| id_of(&t.path))
                    .as_deref()
                    == Some(video.as_str())
            });
            // A prefetched preview may have failed between probing and
            // this UI poll. Do not feed a denied buffer back to play_id.
            let result = match result {
                Ok(Ready::Memory(ref buffer, ..)) if buffer.denied() => Err(OpenError::Forbidden),
                other => other,
            };
            match result {
                Ok(ready) => {
                    let seconds = match ready {
                        Ready::File(seconds) => seconds,
                        Ready::Memory(shared, seconds, how) => {
                            if waiting.is_some() {
                                self.last_playback = format!(
                                    "Streaming ({how}), siap dalam {:.1} detik.",
                                    self.asked.elapsed().as_secs_f32()
                                );
                            }
                            self.buffers.insert(video.clone(), shared);
                            seconds
                        }
                    };
                    if seconds > 0.0 {
                        let next = self
                            .upcoming_id()
                            .filter(|&i| self.library.queue_video(i) == Some(video.as_str()));
                        if let Some(song) = next.and_then(|i| self.library.queued_songs.get_mut(&i))
                        {
                            song.seconds = seconds;
                        } else {
                            self.library_index.set_seconds(
                                &mut self.library.tracks,
                                &video,
                                seconds,
                            );
                        }
                    }
                    if let Some(i) = waiting {
                        // Keep timing in Settings. Never overwrite an error from
                        // starting playback or saving the library with a success banner.
                        if self.play_id(i) && !self.buffers.contains_key(&video) {
                            if !self.fallback.is_empty() {
                                self.diagnostics
                                    .record(i, 0., diagnostics::Event::CacheReady);
                            }
                            self.last_playback = format!(
                                "{}Diunduh ke cache dalam {:.1} detik.",
                                std::mem::take(&mut self.fallback),
                                self.asked.elapsed().as_secs_f32()
                            );
                        }
                    }
                }
                // A denied media request must not start another job to disk.
                Err(OpenError::Forbidden) => {
                    if let Some(id) = waiting {
                        self.diagnostics.record(id, 0., diagnostics::Event::Denied);
                        self.waiting = None;
                        self.status = OpenError::Forbidden.message();
                    }
                    self.failed.insert(video);
                }
                Err(OpenError::Other(e)) if streamed && waiting.is_some() => {
                    let id = waiting.unwrap();
                    self.diagnostics
                        .record(id, 0., diagnostics::Event::CacheFallback);
                    match start(video.clone(), false, self.repaint.clone()) {
                        Ok(job) => {
                            self.downloads.insert(video, job);
                            self.fallback = format!("Streaming gagal: {e} ");
                        }
                        Err(e) => {
                            self.diagnostics
                                .record(id, 0., diagnostics::Event::CacheFailed);
                            self.waiting = None;
                            self.status = e;
                        }
                    }
                }
                Err(e) => {
                    if let Some(id) = waiting {
                        self.diagnostics
                            .record(id, 0., diagnostics::Event::CacheFailed);
                        self.waiting = None;
                        self.status = e.message();
                    }
                    self.failed.insert(video);
                }
            }
        }
        // A prefetch can finish after a skip or a queue change.
        if completed && !self.buffers.is_empty() {
            let current = self
                .current
                .and_then(|i| self.library.tracks.get(i))
                .and_then(|track| id_of(&track.path));
            self.keep_buffers(current.as_deref());
        }
        self.prefetch();
    }
    /// An edit may replace the next song while its predecessor is still loading.
    /// Keep the current fetch and release any obsolete prefetches.
    pub(super) fn refresh_prefetch(&mut self) {
        let video = |id| self.library.queue_video(id);
        let playing = self.current.and_then(video);
        let next = self.upcoming_id().and_then(video);
        self.downloads
            .retain(|key, _| Some(key.as_str()) == playing || Some(key.as_str()) == next);
        self.buffers
            .retain(|key, _| Some(key.as_str()) == playing || Some(key.as_str()) == next);
    }
    /// Keep streamed audio in memory only for this song and the next one.
    pub(super) fn keep_buffers(&mut self, playing: Option<&str>) {
        let next = self.upcoming_id().and_then(|i| self.library.queue_video(i));
        self.buffers
            .retain(|v, _| Some(v.as_str()) == playing || Some(v.as_str()) == next);
    }
    /// Use another cache folder (None for the default). Saved lyrics move along.
    pub(super) fn set_cache_dir(&mut self, folder: Option<PathBuf>) {
        let Some(old) = store_dir() else {
            return;
        };
        self.downloads.clear();
        self.waiting = None;
        set_store(folder.as_deref());
        self.library.cache_dir = folder;
        self.configure_network_cache();
        let Some(new) = store_dir() else {
            return;
        };
        if old != new {
            if let Err(e) = std::fs::create_dir_all(&new) {
                self.status = format!("Folder tidak bisa dipakai: {e}");
            } else {
                move_lyrics(&old, &new);
                self.status = format!("Cache dipindah. Audio lama masih ada di {}", old.display());
            }
        }
        self.save();
    }
    /// Keep the next stream at preview size until the transition is close.
    fn prefetch(&mut self) {
        if self.library.offline || self.waiting.is_some() || self.reconnecting() {
            return;
        }
        // A suggested song can still be dismissed. Only prepare its audio
        // near the transition. Explicit queue entries keep their usual lead.
        if self.upcoming_start() == self.queue.len()
            && self.duration() - self.position() > 25. + self.library.crossfade
        {
            return;
        }
        let Some(video) = self.upcoming_id().and_then(|i| self.library.queue_video(i)) else {
            return;
        };
        // Consecutive copies of the same song share a buffer. Never cancel
        // the active stream when the user switches on repeat or A–B.
        if self.current.and_then(|i| self.library.queue_video(i)) == Some(video) {
            return;
        }
        if self.library.stream && (self.repeat == Repeat::One || self.b.is_some()) {
            self.buffers.remove(video);
            if self.downloads.get(video).is_some_and(|job| job.streaming) {
                self.downloads.remove(video);
            }
            return;
        }
        if !self.playing() {
            return;
        }
        if let Some(shared) = self.buffers.get(video) {
            if promote_next(self.duration(), self.position(), self.library.crossfade) {
                shared.promote();
            }
            return;
        }
        if self.downloads.contains_key(video) || self.failed.contains(video) || cached(video) {
            return;
        }
        let video = video.to_owned();
        match start(video.clone(), self.library.stream, self.repaint.clone()) {
            Ok(job) => {
                self.downloads.insert(video, job);
            }
            Err(_) => {
                self.failed.insert(video);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Supply the download result directly, without contacting the network.
    fn pending_track(streaming: bool) -> (App, mpsc::Sender<Result<Ready, OpenError>>) {
        let id = "quiettest01";
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.discord = false;
        app.library.stream = streaming;
        app.muted = true;
        app.library.tracks.push(Track {
            path: path_for(id).unwrap(),
            title: "Test tone".into(),
            artist: String::new(),
            album: String::new(),
            seconds: 30.,
        });
        let (tx, rx) = mpsc::channel();
        app.downloads.insert(
            id.into(),
            Job {
                rx,
                streaming,
                cancel: Arc::new(AtomicBool::new(false)),
            },
        );
        assert!(app.fetch_then_play(0, id.into()));
        app.library.offline = true;
        assert!(app.status.is_empty());
        (app, tx)
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn restoring_a_named_queue_during_stream_startup_seeks_after_buffer_arrives() {
        let (mut app, tx) = pending_track(true);
        app.remember_queue(Session {
            queue: vec![0, 0],
            current: Some(0),
            cursor: 1,
            position: 12.5,
            ..Default::default()
        });
        app.save_favorite_queue(Some(0), "Test");
        app.clear_queue_history();
        // Reuse the in-memory job already installed by pending_track.
        app.library.offline = false;
        app.restore_favorite_queue(0);
        app.library.offline = true;
        assert_eq!(app.position(), 12.5);
        let clip = include_bytes!("../tests/long-dash.m4a");
        assert!(tx
            .send(Ok(Ready::Memory(
                remote::fixture(clip, clip.len()),
                30.,
                "test"
            )))
            .is_ok());
        app.poll_downloads();
        assert!(app.playing() && app.waiting.is_none(), "{}", app.status);
        assert_eq!(app.cursor, 1);
        assert!((app.position() - 12.5).abs() < 0.5, "{}", app.position());
        assert_eq!(app.library.favorite_queues[0].entry.session.position, 12.5);
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn stream_timing_stays_in_settings_without_a_banner() {
        let (mut app, tx) = pending_track(true);
        let clip = include_bytes!("../tests/long-dash.m4a");
        assert!(tx
            .send(Ok(Ready::Memory(
                remote::fixture(clip, clip.len()),
                30.,
                "test"
            )))
            .is_ok());
        app.poll_downloads();
        assert!(app.playing() && app.waiting.is_none(), "{}", app.status);
        assert!(app.last_playback.contains("Streaming (test)"));
        assert!(app.status.is_empty() && app.retry_notice().is_none());
    }

    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn lazy_catalog_prefetch_and_next_use_the_same_buffer() {
        let (mut app, first) = pending_track(true);
        let item = |n| Item {
            id: format!("quiettest{n:02}"),
            title: format!("Synthetic clip {n}"),
            subtitle: "Fixture".into(),
            kind: Kind::Song,
            shelf: String::new(),
            image: String::new(),
        };
        app.results = vec![item(1), item(2), item(3)].into();
        app.library.offline = false;
        app.play_catalog(&item(1));
        app.library.offline = true;
        assert_eq!(app.queue.len(), 3);
        let next = app.queue[1];
        let clip = include_bytes!("../tests/long-dash.m4a");
        let ready = || Ready::Memory(remote::fixture(clip, clip.len()), 30., "test");
        assert!(first.send(Ok(ready())).is_ok());
        app.poll_downloads();
        assert!(app.playing(), "{}", app.status);
        let (tx, rx) = mpsc::channel();
        app.downloads.insert(
            item(2).id,
            Job {
                rx,
                streaming: true,
                cancel: Arc::new(AtomicBool::new(false)),
            },
        );
        app.refresh_prefetch();
        assert!(tx.send(Ok(ready())).is_ok());
        app.poll_downloads();
        assert!(app.ready(next));
        assert_eq!(app.library.tracks.len(), 1);
        let preview = app.buffers[&item(2).id].clone();
        app.next(false);
        assert!(app.playing() && app.waiting.is_none(), "{}", app.status);
        assert_eq!((app.cursor, app.current), (1, Some(1)));
        assert_eq!(app.library.tracks.len(), 2);
        assert_eq!(app.library.tracks[1].seconds, 30.);
        assert!(Arc::ptr_eq(&preview, &app.buffers[&item(2).id]));
        assert_eq!(app.library.queue_video(app.queue[2]), Some("quiettest03"));
    }

    #[test]
    fn forbidden_start_never_launches_a_cache_download() {
        let (mut app, tx) = pending_track(true);
        assert!(tx.send(Err(OpenError::Forbidden)).is_ok());
        app.poll_downloads();
        assert!(app.waiting.is_none() && app.downloads.is_empty());
        assert!(app.status.contains("HTTP 403"));
        assert!(app.streaming_report().contains("HTTP 403"));
    }

    #[test]
    fn failed_download_still_reports_the_error() {
        let (mut app, tx) = pending_track(false);
        assert!(tx.send(Err("Audio unavailable".into())).is_ok());
        app.poll_downloads();
        assert!(app.waiting.is_none());
        assert_eq!(app.status, "Audio unavailable");
    }

    #[test]
    fn preview_grows_before_fade_or_end_and_waits_for_unknown_duration() {
        assert!(!promote_next(180., 173.9, 0.));
        assert!(promote_next(180., 174., 0.));
        assert!(!promote_next(180., 161.9, 12.));
        assert!(promote_next(180., 162., 12.));
        assert!(!promote_next(20., 3., 12.));
        assert!(promote_next(20., 4., 12.));
        assert!(!promote_next(0., 40., 12.));
    }

    #[test]
    fn smart_prefetch_releases_only_the_unused_preview() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.stream = true;
        let ids = ["testaudio01", "testaudio02", "testaudio03"];
        for id in ids {
            app.library.tracks.push(Track {
                path: path_for(id).unwrap(),
                title: id.into(),
                artist: String::new(),
                album: String::new(),
                seconds: 180.,
            });
            app.buffers.insert(id.into(), remote::fixture(&[1], 1));
        }
        app.queue = vec![0, 1, 2];
        app.current = Some(0);
        app.refresh_prefetch();
        assert!(app.buffers.contains_key(ids[0]) && app.buffers.contains_key(ids[1]));
        assert!(!app.buffers.contains_key(ids[2]));

        let (_, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        app.downloads.insert(
            ids[1].into(),
            Job {
                rx,
                streaming: true,
                cancel: cancel.clone(),
            },
        );
        app.repeat = Repeat::One;
        app.waiting = Some(1);
        app.prefetch();
        assert!(!cancel.load(Ordering::Relaxed));
        app.waiting = None;
        app.prefetch();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!app.buffers.contains_key(ids[1]));
        assert!(app.buffers.contains_key(ids[0]));

        app.repeat = Repeat::Off;
        app.b = Some(8.);
        app.buffers.insert(ids[1].into(), remote::fixture(&[1], 1));
        app.prefetch();
        assert!(!app.buffers.contains_key(ids[1]));
        app.queue[1] = 0;
        app.prefetch();
        assert!(app.buffers.contains_key(ids[0]));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agadev-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn only_cache_files_are_online_tracks() {
        let p = path_for("abcdefghijk").unwrap();
        assert_eq!(id_of(&p).as_deref(), Some("abcdefghijk"));
        assert_eq!(id_of(Path::new("/music/abcdefghijk.m4a")), None);
        assert!(path_for("../../etc/x").is_none());
        assert!(path_for("short").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn fake_tool_success_and_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("tool");
        let tool = dir.join("fake");
        let script = |body: &str| {
            std::fs::write(&tool, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let stop = AtomicBool::new(false);
        script(
            r#"while [ $# -gt 0 ]; do case "$1" in -P) d="$2";; -o) o="$2";; esac; shift; done; echo x > "$d/$o"; echo 201"#,
        );
        assert_eq!(download(&tool, None, "abcdefghijk", &dir, &stop), Ok(201.0));
        assert!(dir.join("abcdefghijk.m4a").is_file());
        script("echo 'ERROR: Video unavailable' >&2; exit 1");
        let e = download(&tool, None, "bbbbbbbbbbb", &dir, &stop).unwrap_err();
        assert!(e.contains("Video unavailable"), "{e}");
        assert!(!dir.join("bbbbbbbbbbb.m4a").exists());
        script("sleep 30");
        stop.store(true, Ordering::Relaxed);
        assert!(download(&tool, None, "ccccccccccc", &dir, &stop).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn trim_keeps_current_and_foreign_files() {
        let dir = temp("trim");
        for n in ["aaaaaaaaaaa.m4a", "bbbbbbbbbbb.m4a", "notes.txt"] {
            std::fs::write(dir.join(n), [0; 100]).unwrap();
        }
        trim(&dir, 0, "bbbbbbbbbbb");
        assert!(!dir.join("aaaaaaaaaaa.m4a").exists());
        assert!(dir.join("bbbbbbbbbbb.m4a").exists());
        assert!(dir.join("notes.txt").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
