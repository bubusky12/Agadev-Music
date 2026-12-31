// Direct streaming: a song is fetched into memory in ranges while it plays.
// Nothing is written to disk, and the fetch stops once nobody is listening.
use super::*;
use std::{
    io::{Read, Seek, SeekFrom},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock, Weak,
    },
};
use symphonia::core::io::MediaSource;

// Keep the MP4 header available for replay and reopening a decoder.
const FIRST: u64 = 64 * 1024;
// Publish bytes while a range is still in flight. At 128 kbps a 1 MiB
// request previously had to finish before even one more second could play.
const CHUNK: u64 = 384 * 1024;
const BLOCK: u64 = 32 * 1024;
const LIMIT: u64 = 200 * 1024 * 1024;
const MAX_AHEAD: usize = 1536 * 1024;
const LOW_RESERVE_SECONDS: usize = 12;

// Keep only typed observations. Request URLs and response bodies can contain
// credentials and must never reach the diagnostics panel or clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RangeError {
    Timeout,
    Connect,
    Http(u16),
    Invalid,
    Changed,
    Truncated,
    Buffer,
}

impl std::fmt::Display for RangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str("Waktu permintaan audio habis"),
            Self::Connect => f.write_str("Koneksi ke server audio gagal"),
            Self::Http(code) => write!(f, "Respons server audio HTTP {code}"),
            Self::Invalid => f.write_str("Rentang data audio tidak valid"),
            Self::Changed => f.write_str("Data audio berubah"),
            Self::Truncated => f.write_str("Potongan audio terputus sebelum lengkap"),
            Self::Buffer => f.write_str("Buffer tidak tersedia"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SessionRefresh {
    #[default]
    Idle,
    Pending,
    Resumed,
    Failed,
}

#[derive(Clone, Copy, Default)]
struct TransferStats {
    elapsed: Option<Duration>,
    failed_requests: u32,
    last_failure: Option<RangeError>,
    retrying: bool,
    read_timeout: bool,
    refresh: SessionRefresh,
}

#[derive(Clone, Copy)]
pub(super) struct Snapshot {
    pub ahead: Option<f32>,
    pub target: Option<f32>,
    pub elapsed: Option<Duration>,
    pub failed_requests: u32,
    pub last_failure: Option<RangeError>,
    pub retrying: bool,
    pub read_timeout: bool,
    pub failed: bool,
    pub refresh: SessionRefresh,
}

struct BufferTarget {
    level: usize,
    fast_refills: u8,
}

impl BufferTarget {
    const SECONDS: [usize; 4] = [20, 35, 60, 90];

    fn bytes(&self, rate: usize) -> usize {
        (Self::SECONDS[self.level] * rate).min(MAX_AHEAD)
    }

    fn refill(&mut self, bytes: usize, rate: usize, elapsed: Duration, failed: bool) {
        let media_seconds = bytes as f32 / rate as f32;
        let seconds = elapsed.as_secs_f32();
        if failed || seconds >= 2. && seconds > media_seconds * 0.8 {
            self.level = (self.level + 1).min(Self::SECONDS.len() - 1);
            self.fast_refills = 0;
        } else if bytes >= BLOCK as usize && seconds <= (media_seconds * 0.4).max(0.5) {
            self.fast_refills += 1;
            // Require several healthy ranges before giving back reserve.
            if self.fast_refills >= 4 {
                self.level = self.level.saturating_sub(1);
                self.fast_refills = 0;
            }
        } else {
            self.fast_refills = 0;
        }
    }
}
impl Default for BufferTarget {
    fn default() -> Self {
        Self {
            level: 1,
            fast_refills: 0,
        }
    }
}

// Same track and client as the original open. Only the range producer may
// resolve a new address. Analysis and replay may read the verified result.
pub(super) type Renewal = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Clone)]
struct Endpoint {
    client: reqwest::blocking::Client,
    url: String,
    renew: Option<Renewal>,
    replacement: OnceLock<String>,
    preview: usize,
    behind: usize,
    rate: usize,
}

impl Endpoint {
    fn address(&self) -> &str {
        self.replacement.get().unwrap_or(&self.url)
    }

    fn new(
        client: reqwest::blocking::Client,
        url: &str,
        total: u64,
        seconds: f32,
        renew: Option<Renewal>,
    ) -> Self {
        // Estimate bytes per second only to size the cache. All byte offsets
        // and seek targets still come from the original MP4 stream.
        let rate = if seconds.is_finite() && seconds > 0. {
            (total as f32 / seconds).round() as usize
        } else {
            16_000
        }
        .clamp(4096, 24 * 1024);
        Self {
            client,
            url: url.to_owned(),
            renew,
            replacement: OnceLock::new(),
            preview: (12 * rate).clamp(FIRST as usize, 256 * 1024),
            behind: (15 * rate).max(96 * 1024),
            rate,
        }
    }
}

#[derive(Default)]
struct State {
    // Absolute byte offsets. Only the header and one moving span are retained.
    chunks: Vec<(usize, Box<[u8]>)>,
    // First byte past the moving span, even after its beginning is evicted.
    len: usize,
    header: usize,
    cursor: usize,
    generation: u64,
    active: bool,
    failed: bool,
    target: BufferTarget,
    refilling: bool,
    stats: TransferStats,
}
impl State {
    fn append(&mut self, data: Vec<u8>) {
        let start = self.len;
        self.len += data.len();
        self.chunks.push((start, data.into_boxed_slice()));
    }
    fn at(&self, pos: usize) -> Option<&[u8]> {
        let i = self
            .chunks
            .partition_point(|(start, _)| *start <= pos)
            .checked_sub(1)?;
        let (start, bytes) = &self.chunks[i];
        bytes.get(pos - start..).filter(|part| !part.is_empty())
    }
    fn request(&self, endpoint: &Endpoint, total: usize) -> usize {
        let ahead = self.target.bytes(endpoint.rate);
        let target = if self.active {
            self.cursor + ahead
        } else {
            endpoint.preview
        }
        .min(total);
        let missing = target.saturating_sub(self.len);
        // Start replenishing before reserve drops below the active target
        // minus six seconds. Once started, refill to the target.
        let refill_gap = (6 * endpoint.rate).max(BLOCK as usize).min(ahead / 3);
        if self.active && !self.refilling && target < total && missing < refill_gap {
            0
        } else {
            missing
        }
    }

    fn low_reserve(&self, endpoint: &Endpoint) -> bool {
        // A prefetched range can remain in flight when the user presses Play.
        // Use the same deadline when the preview holds little audio.
        self.len.saturating_sub(self.cursor) <= LOW_RESERVE_SECONDS * endpoint.rate
    }

    fn trim_behind(&mut self, behind: usize) {
        let cutoff = self.cursor.saturating_sub(behind);
        // Chunk zero is the permanently retained MP4 header.
        if let Some(tail) = self.chunks.get(1..) {
            let outdated = tail.partition_point(|(start, bytes)| *start + bytes.len() <= cutoff);
            if outdated > 0 {
                self.chunks.drain(1..1 + outdated);
            }
        }
    }
}
pub struct Shared {
    state: Mutex<State>,
    arrived: Condvar,
    total: u64,
    endpoint: Option<Endpoint>,
}
impl Shared {
    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let s = self.state.try_lock().ok()?;
        let stats = s.stats;
        // After a backward seek the MP4 header and the retained span may
        // be separated by a gap. Only the contiguous part is playable.
        let end = if s.cursor <= s.header && s.chunks.get(1).is_some_and(|(i, _)| *i > s.header) {
            s.header
        } else {
            s.len
        };
        let rate = self.endpoint.as_ref().map(|e| e.rate);
        Some(Snapshot {
            ahead: rate.map(|r| end.saturating_sub(s.cursor) as f32 / r as f32),
            target: rate.map(|r| s.target.bytes(r) as f32 / r as f32),
            elapsed: stats.elapsed,
            failed_requests: stats.failed_requests,
            last_failure: stats.last_failure,
            retrying: stats.retrying,
            read_timeout: stats.read_timeout,
            failed: s.failed,
            refresh: stats.refresh,
        })
    }

    fn window(first: Vec<u8>, total: u64, endpoint: Endpoint) -> Arc<Self> {
        let mut state = State::default();
        state.append(first);
        state.header = state.len;
        if endpoint.replacement.get().is_some() {
            state.stats.refresh = if state.len as u64 == total {
                SessionRefresh::Resumed
            } else {
                SessionRefresh::Pending
            };
            state.stats.failed_requests = 1;
            state.stats.last_failure = Some(RangeError::Http(403));
        }
        let shared = Arc::new(Self {
            state: Mutex::new(state),
            arrived: Condvar::new(),
            total,
            endpoint: Some(endpoint),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::spawn(move || fill_window(weak));
        shared
    }
    // Two consecutive copies of one track can overlap during a crossfade.
    // Keep the outgoing tail alive and start refilling the new copy at once.
    pub fn replay_window(self: &Arc<Self>) -> Arc<Self> {
        let (Some(endpoint), Ok(state)) = (&self.endpoint, self.state.lock()) else {
            return self.clone();
        };
        if state.at(state.header).is_some() || state.len == state.header {
            return self.clone();
        }
        let first = state.chunks[0].1.to_vec();
        drop(state);
        Self::window(first, self.total, endpoint.clone())
    }
    pub fn promote(&self) {
        if let Ok(mut state) = self.state.lock() {
            if !state.active {
                state.active = true;
                self.arrived.notify_all();
            }
        }
    }
    #[cfg(test)]
    fn resident_bytes(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .chunks
            .iter()
            .map(|(_, b)| b.len())
            .sum()
    }
    // A synchronous sink seek must stay in the hot window. A fresh decoder
    // prepares more distant seeks on a worker, including after a rewind.
    pub fn can_seek(&self, pos: f32, duration: f32) -> bool {
        let Ok(state) = self.state.lock() else {
            return false;
        };
        let start = state
            .chunks
            .iter()
            .find(|(i, _)| *i >= state.header)
            .map_or(state.header, |(i, _)| *i);
        if start == state.header && state.len as u64 == self.total {
            return true;
        }
        if duration <= 0. || !duration.is_finite() {
            return false;
        }
        let estimate = ((pos / duration).clamp(0., 1.) * self.total as f32) as usize;
        let margin = (self.total as usize / 50).min(FIRST as usize);
        (start == state.header || estimate >= start + margin)
            && (state.len as u64 == self.total || estimate + margin < state.len)
    }
    // Unlike the best-effort diagnostics snapshot, this decision must not
    // lose a terminal denial just because a reader briefly holds the lock.
    pub(super) fn denied(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|s| s.failed && s.stats.last_failure == Some(RangeError::Http(403)))
    }
    pub fn failed(&self) -> bool {
        self.state.lock().map_or(true, |s| s.failed)
    }
    // The live span reached EOF. Earlier bytes may already have been evicted.
    pub fn complete(&self) -> bool {
        self.state.lock().is_ok_and(|s| s.len as u64 == self.total)
    }
}
pub fn reader(shared: &Arc<Shared>) -> Reader {
    shared.promote();
    Reader {
        shared: shared.clone(),
        pos: 0,
        seekable: Arc::new(AtomicBool::new(true)),
        live: Default::default(),
        analysis: None,
        cancel: None,
    }
}
fn analysis_reader(shared: &Arc<Shared>) -> Reader {
    Reader {
        shared: shared.clone(),
        pos: 0,
        seekable: Arc::new(AtomicBool::new(true)),
        live: Default::default(),
        analysis: Some(Scratch::default()),
        cancel: None,
    }
}
/// Open a decoder that starts as soon as the beginning has arrived.
/// Told the source is seekable, the MP4 reader would first walk the whole file, which
/// means waiting for the entire song. So it only learns that after opening.
pub fn decoder(shared: &Arc<Shared>) -> Result<mp4::Mp4, String> {
    // Opening a prefetch to validate its first packet must not promote it.
    open_decoder(analysis_reader(shared))
}

pub fn analysis_decoder(shared: &Arc<Shared>, cancel: Arc<AtomicBool>) -> Result<mp4::Mp4, String> {
    let mut source = analysis_reader(shared);
    source.cancel = Some(cancel);
    open_decoder(source)
}

/// Only live playback has a short read deadline. Probing, restoring the
/// previous timestamp and analysing lyrics all run with the longer deadline.
pub fn playback(shared: &Arc<Shared>, at: f32) -> Result<mp4::Mp4, String> {
    prepare_playback(shared, at, None)
}

pub fn prepare_playback(
    shared: &Arc<Shared>,
    at: f32,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<mp4::Mp4, String> {
    prepare_stream(shared, at, cancel, false)
}

pub(super) fn prepare_stream(
    shared: &Arc<Shared>,
    at: f32,
    cancel: Option<Arc<AtomicBool>>,
    sequential: bool,
) -> Result<mp4::Mp4, String> {
    let mut source = reader(shared);
    source.cancel = cancel.clone();
    let live = source.live.clone();
    let mut opened = open_decoder(source)?;
    if sequential {
        opened.advance_from_start(at, cancel.as_deref().ok_or("Pemulihan tanpa kontrol")?)?;
    } else {
        opened.prepare_at(at)?;
    }
    if let Some(stop) = cancel.as_deref() {
        if !shared.complete()
            && !opened.prime_ahead(stop)?
            && (!shared.complete() || opened.interrupted.load(Ordering::Acquire))
        {
            return Err("Data setelah titik putus belum tersedia.".into());
        }
    }
    if let Ok(mut state) = shared.state.lock() {
        state.stats.read_timeout = false;
    }
    live.store(true, Ordering::Relaxed);
    Ok(opened)
}

fn open_decoder(source: Reader) -> Result<mp4::Mp4, String> {
    let seekable = source.seekable.clone();
    seekable.store(false, Ordering::Relaxed);
    let opened = mp4::Mp4::open(source)?;
    seekable.store(true, Ordering::Relaxed);
    Ok(opened)
}

// The lyric analyser can run several minutes ahead of the playhead. Reuse
// resident bytes, then read one private range at a time without advancing
// playback or displacing its window. A failed analysis never fails playback.
#[derive(Default)]
struct Scratch {
    start: usize,
    bytes: Vec<u8>,
}
impl Scratch {
    fn at(&self, pos: usize) -> Option<&[u8]> {
        self.bytes
            .get(pos.checked_sub(self.start)?..)
            .filter(|b| !b.is_empty())
    }
    fn fetch(&mut self, endpoint: &Endpoint, pos: usize, total: u64) -> Result<(), RangeError> {
        let from = pos as u64;
        let to = (from + CHUNK / 2).min(total) - 1;
        let (mut response, len, actual) =
            range_with_timeout(&endpoint.client, endpoint.address(), from, to, 8)?;
        if actual != total {
            return Err(RangeError::Changed);
        }
        self.bytes.clear();
        self.bytes.resize(len as usize, 0);
        if response.read_exact(&mut self.bytes).is_err() {
            self.bytes.clear();
            return Err(RangeError::Truncated);
        }
        self.start = pos;
        Ok(())
    }
}

pub struct Reader {
    shared: Arc<Shared>,
    pos: u64,
    seekable: Arc<AtomicBool>,
    live: Arc<AtomicBool>,
    analysis: Option<Scratch>,
    cancel: Option<Arc<AtomicBool>>,
}

fn copy_bytes(out: &mut [u8], bytes: &[u8]) -> usize {
    let n = out.len().min(bytes.len());
    out[..n].copy_from_slice(&bytes[..n]);
    n
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        use std::io::{Error, ErrorKind};
        if out.is_empty() || self.pos >= self.shared.total {
            return Ok(0);
        }
        let from = self.pos as usize;
        let lost = || Error::other("stream stopped");
        let shared = &self.shared;
        let timeout = if self.live.load(Ordering::Relaxed) {
            1
        } else {
            20
        };
        let started = Instant::now();
        let deadline = started + Duration::from_secs(timeout);
        let mut state = shared.state.lock().map_err(|_| lost())?;
        loop {
            if !self.live.load(Ordering::Relaxed)
                && self
                    .cancel
                    .as_ref()
                    .is_some_and(|c| c.load(Ordering::Acquire))
            {
                return Err(lost());
            }
            if let Some(available) = state.at(from) {
                let n = copy_bytes(out, available);
                self.pos += n as u64;
                if self.analysis.is_none() {
                    state.cursor = self.pos as usize;
                    if let Some(endpoint) = &shared.endpoint {
                        state.trim_behind(endpoint.behind);
                        if state.request(endpoint, shared.total as usize) > 0 {
                            shared.arrived.notify_all();
                        }
                    }
                }
                return Ok(n);
            }
            if let Some(endpoint) = &shared.endpoint {
                if self.analysis.is_some()
                    && from == state.len
                    && state.request(endpoint, shared.total as usize) > 0
                    && !state.failed
                    && started.elapsed() < Duration::from_secs(1)
                {
                    // Give the normal fetch a chance to finish the same block.
                    // Never hold the playback mutex during network I/O.
                    (state, _) = shared
                        .arrived
                        .wait_timeout(state, Duration::from_millis(100))
                        .map_err(|_| lost())?;
                    continue;
                }
                if let Some(scratch) = &mut self.analysis {
                    drop(state);
                    if scratch.at(from).is_none() {
                        for attempt in 0..3 {
                            if self
                                .cancel
                                .as_ref()
                                .is_some_and(|c| c.load(Ordering::Acquire))
                            {
                                return Err(lost());
                            }
                            match scratch.fetch(endpoint, from, shared.total) {
                                Ok(()) => break,
                                Err(RangeError::Http(403)) => return Err(lost()),
                                Err(_) if attempt == 2 => return Err(lost()),
                                Err(_) => {}
                            }
                            std::thread::sleep(Duration::from_millis(250));
                        }
                    }
                    let n = copy_bytes(out, scratch.at(from).ok_or_else(lost)?);
                    self.pos += n as u64;
                    return Ok(n);
                }
                if from != state.len {
                    // A seek into a gap invalidates any HTTP response in flight.
                    let header = state.header;
                    state.chunks.retain(|(i, _)| *i < header);
                    state.len = from;
                    state.generation += 1;
                    state.stats.retrying = false;
                }
                state.cursor = from;
                shared.arrived.notify_all();
            }
            if state.failed {
                return Err(lost());
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                if self.live.load(Ordering::Relaxed) {
                    state.stats.read_timeout = true;
                }
                return Err(Error::new(ErrorKind::TimedOut, "stream too slow"));
            };
            // A cancelled seek/reconnect must release its buffer promptly
            // even when the downloader is still waiting on the network.
            let wait = if self.cancel.is_some() && !self.live.load(Ordering::Relaxed) {
                left.min(Duration::from_millis(150))
            } else {
                left
            };
            (state, _) = shared
                .arrived
                .wait_timeout(state, wait)
                .map_err(|_| lost())?;
        }
    }
}
impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.shared.total.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
impl MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        self.seekable.load(Ordering::Relaxed)
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.shared.total)
    }
}

/// Only YouTube's media servers are contacted.
fn allowed(url: &reqwest::Url) -> bool {
    #[cfg(test)]
    if url.host_str() == Some("127.0.0.1") {
        return true;
    }
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|h| h.ends_with(".googlevideo.com"))
}

/// Validate the response before allowing any of its bytes into the buffer.
fn range_with_timeout(
    client: &reqwest::blocking::Client,
    url: &str,
    from: u64,
    to: u64,
    seconds: u64,
) -> Result<(reqwest::blocking::Response, u64, u64), RangeError> {
    let response = client
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .header("Range", format!("bytes={from}-{to}"))
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                RangeError::Timeout
            } else {
                RangeError::Connect
            }
        })?;
    if response.status().as_u16() != 206 {
        return Err(RangeError::Http(response.status().as_u16()));
    }
    let (span, total) = response
        .headers()
        .get("Content-Range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit_once('/'))
        .ok_or(RangeError::Invalid)?;
    let total: u64 = total.parse().map_err(|_| RangeError::Invalid)?;
    let (begin, end) = span
        .strip_prefix("bytes ")
        .and_then(|s| s.split_once('-'))
        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
        .ok_or(RangeError::Invalid)?;
    if begin != from || end < begin || end > to || end >= total {
        return Err(RangeError::Invalid);
    }
    Ok((response, end - begin + 1, total))
}

fn append_range(
    shared: &Arc<Shared>,
    endpoint: &Endpoint,
    generation: u64,
    from: u64,
    size: u64,
    timeout: u64,
) -> Result<(), RangeError> {
    let to = (from + size).min(shared.total) - 1;
    let (mut response, mut left, total) =
        range_with_timeout(&endpoint.client, endpoint.address(), from, to, timeout)?;
    if total != shared.total {
        return Err(RangeError::Changed);
    }
    while left > 0 && Arc::strong_count(shared) > 1 {
        let n = left.min(BLOCK);
        let mut block = vec![0; n as usize];
        let mut received = 0;
        let mut issue = RangeError::Truncated;
        while received < block.len() {
            match response.read(&mut block[received..]) {
                Ok(0) => break,
                Ok(bytes) => received += bytes,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e)
                    if e.kind() == std::io::ErrorKind::TimedOut
                        || e.get_ref()
                            .and_then(|e| e.downcast_ref::<reqwest::Error>())
                            .is_some_and(reqwest::Error::is_timeout) =>
                {
                    issue = RangeError::Timeout;
                    break;
                }
                Err(_) => break,
            }
        }
        let mut state = shared.state.lock().map_err(|_| RangeError::Buffer)?;
        if state.generation != generation {
            return Ok(());
        }
        if received > 0 {
            // Keep even a partial block when the server truncates the body.
            block.truncate(received);
            state.append(block);
            shared.arrived.notify_all();
        }
        if received < n as usize {
            return Err(issue);
        }
        left -= n;
    }
    Ok(())
}

fn refresh_url(current: &str, renew: Option<&Renewal>) -> Result<String, RangeError> {
    let denied = RangeError::Http(403);
    let url = renew.and_then(|resolve| resolve()).ok_or(denied)?;
    if url == current || !reqwest::Url::parse(&url).is_ok_and(|u| allowed(&u)) {
        return Err(denied);
    }
    Ok(url)
}

// Never mix two encodings in one decoder. Validate the refreshed address
// with the same origin policy, exact length and retained MP4 prefix. Do all
// network work outside the playback mutex while the current reserve drains.
fn renewed_address(shared: &Arc<Shared>, endpoint: &Endpoint) -> Result<String, RangeError> {
    let url = refresh_url(endpoint.address(), endpoint.renew.as_ref())?;
    if Arc::strong_count(shared) == 1 {
        return Err(RangeError::Buffer);
    }
    let (mut response, len, total) = range_with_timeout(&endpoint.client, &url, 0, FIRST - 1, 4)?;
    if total != shared.total {
        return Err(RangeError::Changed);
    }
    let mut header = vec![0; len as usize];
    response
        .read_exact(&mut header)
        .map_err(|_| RangeError::Truncated)?;
    let state = shared.state.lock().map_err(|_| RangeError::Buffer)?;
    if state.chunks[0].1.as_ref() != header.as_slice() {
        return Err(RangeError::Changed);
    }
    Ok(url)
}

fn fill_window(weak: Weak<Shared>) {
    let mut errors = 0;
    let mut size = CHUNK;
    while let Some(shared) = weak.upgrade() {
        let Some(endpoint) = &shared.endpoint else {
            return;
        };
        let Ok(mut state) = shared.state.lock() else {
            return;
        };
        // The window can move even after reaching EOF (rewind, repeat, A/B).
        // Periodically release the last Arc when a preview or song is dropped.
        let missing = loop {
            if Arc::strong_count(&shared) == 1 {
                return;
            }
            let missing = state.request(endpoint, shared.total as usize);
            if missing > 0 {
                state.refilling = true;
                break missing;
            }
            state.refilling = false;
            let Ok((next, _)) = shared
                .arrived
                .wait_timeout(state, Duration::from_millis(400))
            else {
                return;
            };
            state = next;
        };
        let generation = state.generation;
        let have = state.len;
        let low_reserve = state.low_reserve(endpoint);
        let timeout = if low_reserve { 4 } else { 8 };
        let size_limit = if low_reserve { 128 * 1024 } else { CHUNK };
        let bytes = size.min(size_limit).min(missing as u64);
        drop(state);
        let started = Instant::now();
        let result = append_range(&shared, endpoint, generation, have as u64, bytes, timeout);
        let Ok(mut state) = shared.state.lock() else {
            return;
        };
        if state.generation != generation {
            errors = 0;
            size = CHUNK;
            continue;
        }
        let progress = state.len - have;
        let elapsed = started.elapsed();
        state.stats.elapsed = Some(elapsed);
        state.stats.retrying = result.is_err();
        if let Err(issue) = result {
            state.stats.failed_requests = state.stats.failed_requests.saturating_add(1);
            state.stats.last_failure = Some(issue);
        }
        if state.active {
            state
                .target
                .refill(progress, endpoint.rate, elapsed, result.is_err());
        }
        if result.is_ok() {
            if state.stats.refresh == SessionRefresh::Pending {
                // A valid header alone doesn't prove that the missing range works.
                state.stats.refresh = SessionRefresh::Resumed;
            }
            errors = 0;
            size = CHUNK;
            // A lower target can make an observer's refill wait complete.
            shared.arrived.notify_all();
            continue;
        }
        if result == Err(RangeError::Http(403)) {
            // Smaller ranges cannot fix an access denial. Try one fresh
            // address, not another request to the rejected one. No bytes
            // from the verification GET are ever published to the decoder.
            if endpoint.replacement.get().is_none()
                && endpoint.renew.is_some()
                && Arc::strong_count(&shared) > 1
            {
                state.stats.refresh = SessionRefresh::Pending;
                drop(state);
                let renewed = renewed_address(&shared, endpoint);
                let Ok(current) = shared.state.lock() else {
                    return;
                };
                state = current;
                match renewed {
                    Ok(url) => {
                        // A concurrent seek may have changed state.len. The next
                        // loop recalculates the range from the current cursor.
                        let _ = endpoint.replacement.set(url);
                        size = CHUNK;
                        errors = 0;
                        continue;
                    }
                    Err(issue) => {
                        state.stats.last_failure = Some(issue);
                    }
                }
            }
            // Buffered audio is still valid. Readers drain it before the
            // player pauses or reopens a changed representation separately.
            if state.stats.refresh == SessionRefresh::Pending {
                state.stats.refresh = SessionRefresh::Failed;
            }
            state.stats.retrying = false;
            state.failed = true;
            shared.arrived.notify_all();
            return;
        }
        // Keep the playhead and decoder running on the available bytes.
        // Reissue only the missing tail, with less data per request.
        size = (bytes / 2).max(BLOCK);
        if progress > 0 {
            errors = 0;
            continue;
        }
        errors += 1;
        if errors >= 4 {
            if state.stats.refresh == SessionRefresh::Pending {
                state.stats.refresh = SessionRefresh::Failed;
            }
            state.failed = true;
            shared.arrived.notify_all();
            return;
        }
        let delay = if state.low_reserve(endpoint) {
            200
        } else {
            700
        };
        let delay = Duration::from_millis(delay * errors);
        let _wait = shared
            .arrived
            .wait_timeout_while(state, delay, |s| s.generation == generation);
    }
}

#[derive(Debug)]
pub(super) enum OpenError {
    Forbidden,
    Other(String),
}
impl From<String> for OpenError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
impl From<&str> for OpenError {
    fn from(message: &str) -> Self {
        Self::Other(message.into())
    }
}
impl OpenError {
    pub(super) fn message(self) -> String {
        match self {
            Self::Forbidden => RangeError::Http(403).to_string(),
            Self::Other(message) => message,
        }
    }
}

#[cfg(test)]
fn start_for_duration(url: &str, agent: &str, seconds: f32) -> Result<Arc<Shared>, String> {
    start_stream(url, agent, seconds, None).map_err(OpenError::message)
}

#[cfg(test)]
fn start(url: &str, agent: &str) -> Result<Arc<Shared>, String> {
    let shared = start_for_duration(url, agent, 0.)?;
    shared.promote();
    Ok(shared)
}

/// Fetch the header and warm a bounded preview until playback promotes it.
pub(super) fn start_stream(
    url: &str,
    agent: &str,
    seconds: f32,
    renew: Option<Renewal>,
) -> Result<Arc<Shared>, OpenError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "Alamat audio tidak valid.")?;
    if !allowed(&parsed) {
        return Err("Alamat audio ditolak.".into());
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent(agent)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 4 && allowed(a.url()) {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .map_err(|_| "Tidak bisa menyiapkan koneksi.")?;
    // A stale session can also reject byte zero when opening or resuming.
    // Share the single refresh budget with fill_window, including on replay.
    let mut replacement = None;
    let (mut response, len, total) = match range_with_timeout(&client, url, 0, FIRST - 1, 30) {
        Ok(header) => header,
        Err(RangeError::Http(403)) => {
            let fresh = refresh_url(url, renew.as_ref()).map_err(|_| OpenError::Forbidden)?;
            let header =
                range_with_timeout(&client, &fresh, 0, FIRST - 1, 8).map_err(
                    |error| match error {
                        RangeError::Http(403) => OpenError::Forbidden,
                        other => OpenError::Other(other.to_string()),
                    },
                )?;
            replacement = Some(fresh);
            header
        }
        Err(other) => return Err(OpenError::Other(other.to_string())),
    };
    if total == 0 || total > LIMIT {
        return Err("Ukuran audio tidak wajar.".into());
    }
    let mut first = vec![0; len as usize];
    response
        .read_exact(&mut first)
        .map_err(|_| "Potongan audio tidak lengkap.")?;
    let endpoint = Endpoint::new(client, url, total, seconds, renew);
    if let Some(fresh) = replacement {
        let _ = endpoint.replacement.set(fresh);
    }
    Ok(Shared::window(first, total, endpoint))
}

#[cfg(test)]
pub(super) fn fixture(data: &[u8], total: usize) -> Arc<Shared> {
    let mut state = State::default();
    state.append(data.to_vec());
    state.failed = data.len() < total;
    Arc::new(Shared {
        state: Mutex::new(state),
        arrived: Condvar::new(),
        total: total as u64,
        endpoint: None,
    })
}

#[cfg(test)]
#[path = "remote_tests.rs"]
pub(super) mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;
    use std::io::{BufRead, BufReader, Write};

    /// A tiny local server that answers range requests for one file.
    fn serve_ranges(
        body: Vec<u8>,
        mut cut: Option<mpsc::Sender<(usize, usize)>>,
        hang: bool,
    ) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut stalled = None;
            for (index, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let mut range = (0, 0);
                while let Some(Ok(line)) = lines.next() {
                    if line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = v.split_once('-').unwrap();
                        range = (a.parse().unwrap(), b.parse::<usize>().unwrap());
                    }
                }
                let to = range.1.min(body.len() - 1);
                let part = &body[range.0..=to];
                let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n", part.len(), range.0, to, body.len());
                let _ = stream.write_all(head.as_bytes());
                if let Some(tx) = &cut {
                    if index == 1 {
                        let _ = stream.write_all(&part[..BLOCK as usize + 17]);
                        if hang {
                            // Leave the connection open without further data.
                            // Only accepting another range releases it.
                            stalled = Some(stream);
                        }
                        continue;
                    }
                    if index == 2 {
                        drop(stalled.take());
                        tx.send(range).unwrap();
                        cut = None;
                    }
                }
                let _ = stream.write_all(part);
                if to + 1 == body.len() {
                    break;
                }
            }
        });
        url
    }
    #[test]
    fn truncated_http_body_keeps_blocks_and_retries_a_smaller_range() {
        let big: Vec<u8> = (0..1_200_000u32).map(|i| (i % 251) as u8).collect();
        let (tx, rx) = mpsc::channel();
        let shared = start(&serve_ranges(big.clone(), Some(tx), false), "test").unwrap();
        let (from, to) = rx.recv_timeout(Duration::from_secs(6)).unwrap();
        assert_eq!(from as u64, FIRST + BLOCK + 17);
        assert!((to - from + 1) as u64 <= CHUNK / 2);
        let mut all = Vec::new();
        reader(&shared).read_to_end(&mut all).unwrap();
        assert!(all == big);
        assert!(shared.complete() && !shared.failed());
        let stats = shared.state.lock().unwrap().stats;
        assert_eq!(stats.failed_requests, 1);
        assert_eq!(stats.last_failure, Some(RangeError::Truncated));
        assert!(!stats.retrying && stats.elapsed.is_some());
    }

    #[test]
    fn slow_and_failed_ranges_grow_reserve_then_fast_refills_shrink_it() {
        let mut target = BufferTarget::default();
        let rate = 16_000;
        assert_eq!(target.bytes(rate), 560_000);
        target.refill(64_000, rate, Duration::from_secs(4), false);
        assert_eq!(target.bytes(rate), 960_000);
        target.refill(0, rate, Duration::from_secs(4), true);
        assert_eq!(target.bytes(rate), 1_440_000);
        assert_eq!(target.bytes(24 * 1024), MAX_AHEAD);
        for expected in [960_000, 560_000, 320_000] {
            for _ in 0..4 {
                target.refill(128_000, rate, Duration::from_millis(400), false);
            }
            assert_eq!(target.bytes(rate), expected);
        }
    }

    #[test]
    fn hung_range_recovers_before_a_live_reader_runs_out() {
        let data: Vec<u8> = (0..1_200_000u32).map(|i| (i % 251) as u8).collect();
        let (tx, rx) = mpsc::channel();
        let shared = start(&serve_ranges(data.clone(), Some(tx), true), "test").unwrap();
        let mut input = reader(&shared);
        input.live.store(true, Ordering::Relaxed);
        let started = Instant::now();
        let mut second = [0; 16_000];
        for (n, expected) in data.chunks_exact(second.len()).take(8).enumerate() {
            let scheduled = started + Duration::from_secs(n as u64);
            std::thread::sleep(scheduled.saturating_duration_since(Instant::now()));
            input.read_exact(&mut second).unwrap();
            assert_eq!(&second, expected);
            assert!(scheduled.elapsed() < Duration::from_millis(950));
            if n == 5 {
                let (from, to) = rx
                    .try_recv()
                    .expect("early refill should already be underway");
                assert_eq!(from as u64, FIRST + BLOCK + 17);
                assert!(to - from < 128 * 1024);
            }
        }
        assert!(!shared.failed());
        let stats = shared.state.lock().unwrap().stats;
        assert_eq!(stats.failed_requests, 1);
        assert_eq!(stats.last_failure, Some(RangeError::Timeout));
        assert!(!stats.retrying && !stats.read_timeout);
        println!("128 kbps, 8 s of live reads across a hung HTTP range, exact bytes retained");
    }

    #[test]
    fn streams_in_ranges_and_decodes() {
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let server = window_tests::Server::new(big.clone());
        let shared = server.open(0.);
        let mut all = Vec::new();
        reader(&shared).read_to_end(&mut all).unwrap();
        assert_eq!(all, big);
        assert!(shared.complete());
        let mut input = reader(&shared);
        for boundary in [FIRST + CHUNK, FIRST] {
            let pos = boundary - 7;
            input.seek(SeekFrom::Start(pos)).unwrap();
            let mut bytes = [0; 16];
            input.read_exact(&mut bytes).unwrap();
            assert_eq!(bytes, big[pos as usize..pos as usize + 16]);
        }

        let tone = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tone-dash.m4a"),
        )
        .unwrap();
        let server = window_tests::Server::new(tone);
        let shared = server.open(3.);
        let audio = decoder(&shared).unwrap();
        let flag = audio.interrupted.clone();
        assert!(audio.count() > 200_000);
        assert!(!flag.load(Ordering::Acquire));
    }
    #[test]
    fn starts_before_the_whole_song_arrived_and_still_seeks() {
        // Only the first 40% of a 30 s fragmented file ever "arrives".
        let file = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/long-dash.m4a"),
        )
        .unwrap();
        let split = file.len() * 2 / 5;
        let mut state = State::default();
        state.append(file[..split].to_vec());
        state.failed = true;
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            arrived: Condvar::new(),
            total: file.len() as u64,
            endpoint: None,
        });
        let mut audio = decoder(&shared).expect("opens from the beginning alone");
        let per_second = audio.sample_rate() as usize * usize::from(audio.channels());
        assert!(audio.by_ref().take(per_second * 5).count() == per_second * 5);
        // Back, then forward again within what has arrived.
        for t in [1, 8, 2] {
            audio.try_seek(Duration::from_secs(t)).unwrap();
            assert!(audio.by_ref().take(per_second).count() == per_second);
        }
        // With everything there, the rest of the song plays to the end.
        shared.state.lock().unwrap().append(file[split..].to_vec());
        audio.try_seek(Duration::from_secs(20)).unwrap();
        let left = audio.count() / per_second;
        assert!((9..=10).contains(&left), "{left}");
    }
    #[test]
    #[ignore = "requires an audio output for the muted synthetic clip"]
    fn stalled_playback_auto_recovers_then_advances_only_at_real_eof() {
        let clip = include_bytes!("../tests/long-dash.m4a");
        let split = clip.len() * 2 / 5;
        let shared = fixture(&clip[..split], clip.len());
        shared.state.lock().unwrap().failed = false;
        let source = playback(&shared, 8.).unwrap();
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        let id = "testlocal02".to_owned();
        app.first = false;
        app.muted = true;
        app.current = Some(0);
        app.queue = vec![0, 1];
        let tone = Track {
            path: stream::path_for(&id).unwrap(),
            title: "Interrupted tone".into(),
            artist: "Test".into(),
            album: String::new(),
            seconds: 30.,
        };
        app.library.tracks.push(tone.clone());
        app.library.tracks.push(Track {
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tone-plain.m4a"),
            title: "Next tone".into(),
            seconds: 3.,
            ..tone
        });
        app.connection = Some(reconnect::Connection::new(0, id.clone(), &source));
        app.buffers.insert(id, shared.clone());
        let audio = app.ensure_audio().unwrap();
        audio.duration = 30.;
        audio.resume_source(source, 8., 0.).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !app.reconnecting() {
            app.poll(&ctx);
            assert_eq!((app.cursor, app.current), (0, Some(0)));
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(25));
        }
        let at = app.position();
        assert!(at > 8. && at < 18., "interrupted at {at}");
        assert_eq!(app.retry_active(), Some(true));
        // Simulate the next HTTP range arriving after a read timed out.
        shared.state.lock().unwrap().append(clip[split..].to_vec());
        shared.arrived.notify_all();
        while app.reconnecting() {
            assert!(Instant::now() < deadline);
            app.poll(&ctx);
            std::thread::sleep(Duration::from_millis(25));
        }
        std::thread::sleep(Duration::from_millis(180));
        let resumed = app.position();
        assert!(resumed > at && resumed < at + 1., "{at} -> {resumed}");
        let report = app.streaming_report();
        assert!(
            report.contains("Batas waktu menunggu data audio"),
            "{report}"
        );
        assert!(report.contains("Streaming tersambung kembali"), "{report}");
        assert!(!report.contains("Interrupted tone") && !report.contains("testlocal02"));
        println!("{report}");
        assert_eq!((app.cursor, app.current), (0, Some(0)));
        println!("Resumed at {resumed:.3}s after interruption at {at:.3}s");
        app.library.offline = true;
        app.seek(29.3);
        while app.current == Some(0) {
            assert!(Instant::now() < deadline, "{}", app.status);
            app.poll(&ctx);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!((app.cursor, app.current), (1, Some(1)));
        assert!(!app.reconnecting());
        app.audio.as_mut().unwrap().stop();
    }
    #[test]
    fn rejects_other_servers() {
        assert!(start("https://example.com/a", "x").is_err());
        assert!(start("http://r1.googlevideo.com/a", "x").is_err());
    }
}
