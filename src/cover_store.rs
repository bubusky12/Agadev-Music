//! Persistent compressed artwork. Only used on artwork and maintenance workers.
//! A single original serves every display size and survives texture eviction.
use reqwest::header::{HeaderMap, AGE, CACHE_CONTROL, VARY};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub const IMAGE_LIMIT: u64 = 3_000_000;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 1024;
const WEEK: u64 = 7 * 24 * 3600;
const HEADER: u64 = 16;
const MAGIC: &[u8; 8] = b"AGACOV01";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Zero means display only. Do not persist a response that requires
/// revalidation, varies by credentials or has already expired.
pub fn lifetime(headers: &HeaderMap) -> u64 {
    let mut seconds = WEEK;
    let mut has_max_age = false;
    for header in headers.get_all(CACHE_CONTROL) {
        let Ok(value) = header.to_str() else { return 0 };
        for directive in value.split(',') {
            let (key, val) = directive
                .trim()
                .split_once('=')
                .unwrap_or((directive.trim(), ""));
            match key.trim().to_ascii_lowercase().as_str() {
                "no-cache" | "no-store" | "private" => return 0,
                "max-age" => {
                    has_max_age = true;
                    seconds = seconds.min(val.trim().trim_matches('"').parse().unwrap_or(0));
                }
                _ => {}
            }
        }
    }
    if (!has_max_age && headers.contains_key("expires"))
        || headers.contains_key("set-cookie")
        || headers.get_all(VARY).iter().any(|v| {
            v.to_str().unwrap_or("*").split(',').any(|name| {
                matches!(
                    name.trim().to_ascii_lowercase().as_str(),
                    "*" | "authorization" | "cookie"
                )
            })
        })
    {
        return 0;
    }
    let age = headers
        .get(AGE)
        .and_then(|h| h.to_str().ok()?.parse().ok())
        .unwrap_or(0);
    seconds.saturating_sub(age)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub files: usize,
}

// Per-key coordination lets different images download concurrently. Neither
// the shared I/O lock nor the table lock is held across a network request.
pub struct Store {
    dir: PathBuf,
    usage: Mutex<Option<Usage>>,
    generation: AtomicU64,
    gates: Mutex<HashMap<String, Weak<Mutex<()>>>>,
    limit: u64,
}

fn regular_directory(path: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("Folder cache berupa tautan."));
        }
    }
    if !m.is_dir() || m.is_symlink() {
        return Err(io::Error::other("Folder cache tidak valid."));
    }
    Ok(())
}

fn owned(path: &Path) -> bool {
    path.extension().is_some_and(|s| s == "cover")
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl Store {
    pub fn new(parent: &Path) -> Self {
        Self {
            dir: parent.join("network-v1"),
            usage: Mutex::new(None),
            generation: AtomicU64::new(0),
            gates: Default::default(),
            limit: MAX_BYTES,
        }
    }

    /// Rescan on first write, when approaching the limit, or on manual
    /// maintenance. Evict oldest originals in batches to avoid scans per hit.
    fn scan(&self, reserve: u64, clear: bool) -> io::Result<Usage> {
        match regular_directory(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Usage::default()),
            other => other?,
        }
        let mut files = Vec::new();
        let mut usage = Usage::default();
        let time = now();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if !owned(&path) || !entry.file_type()?.is_file() {
                continue;
            }
            let m = entry.metadata()?;
            let modified = m
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let expired = time.saturating_sub(modified) >= WEEK || modified > time;
            if clear || expired || m.len() > IMAGE_LIMIT + HEADER {
                fs::remove_file(&path)?;
                continue;
            }
            usage.bytes += m.len();
            usage.files += 1;
            files.push((modified, m.len(), path));
        }
        if usage.bytes + reserve > self.limit || usage.files + usize::from(reserve > 0) > MAX_FILES
        {
            files.sort_unstable();
            for (_, size, path) in files {
                if usage.bytes + reserve <= self.limit * 9 / 10 && usage.files < MAX_FILES * 9 / 10
                {
                    break;
                }
                fs::remove_file(path)?;
                usage.bytes -= size;
                usage.files -= 1;
            }
        }
        Ok(usage)
    }

    pub fn inspect(&self, clear: bool) -> io::Result<Usage> {
        let mut usage = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        if clear {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        *usage = None;
        let result = self.scan(0, clear)?;
        *usage = Some(result);
        Ok(result)
    }

    fn load(&self, path: &Path) -> Option<Vec<u8>> {
        regular_directory(&self.dir).ok()?;
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || !(HEADER + 1..=IMAGE_LIMIT + HEADER).contains(&meta.len()) {
            return None;
        }
        let mut file = File::open(path).ok()?;
        let mut header = [0u8; HEADER as usize];
        file.read_exact(&mut header).ok()?;
        let expiry = u64::from_le_bytes(header[8..].try_into().ok()?);
        let time = now();
        if &header[..8] != MAGIC || expiry <= time || expiry > time + WEEK {
            return None;
        }
        let mut bytes = Vec::with_capacity((meta.len() - HEADER) as usize);
        file.take(IMAGE_LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == meta.len() - HEADER).then_some(bytes)
    }

    fn store(&self, path: &Path, data: &[u8], ttl: u64, generation: u64) -> io::Result<()> {
        let size = data.len() as u64 + HEADER;
        if ttl == 0 || data.is_empty() || size > self.limit || size > IMAGE_LIMIT + HEADER {
            return Ok(());
        }
        let mut usage = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        if generation != self.generation.load(Ordering::Acquire) {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        regular_directory(&self.dir)?;
        if usage.is_none_or(|u| u.bytes + size > self.limit || u.files >= MAX_FILES) {
            *usage = Some(self.scan(size, false)?);
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            file.write_all(MAGIC)?;
            file.write_all(&(now() + ttl.min(WEEK)).to_le_bytes())?;
            file.write_all(data)?;
            file.flush()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(temp);
            return Err(e);
        }
        if let Some(u) = usage.as_mut() {
            u.bytes += size;
            u.files += 1;
        }
        Ok(())
    }

    pub fn image<T>(
        &self,
        url: &str,
        cancelled: impl Fn() -> bool,
        fetch: impl FnOnce() -> Option<(Vec<u8>, u64)>,
        decode: impl Fn(&[u8]) -> Option<T>,
    ) -> Option<T> {
        let generation = self.generation.load(Ordering::Acquire);
        let digest = format!("{:x}", Sha256::digest(url.as_bytes()));
        let path = self.dir.join(format!("{digest}.cover"));
        let gate = {
            let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
            gates.retain(|_, weak| weak.strong_count() > 0);
            let gate = gates
                .get(&digest)
                .and_then(Weak::upgrade)
                .unwrap_or_default();
            gates.insert(digest, Arc::downgrade(&gate));
            gate
        };
        let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
        if cancelled() {
            return None;
        }
        if let Some(bytes) = self.load(&path) {
            if let Some(image) = decode(&bytes) {
                return Some(image);
            }
        }
        if cancelled() {
            return None;
        }
        // Unusable entries should never poison the memory cache or keep
        // replacing a good image after a restart.
        if let Ok(meta) = fs::symlink_metadata(&path) {
            let mut usage = self.usage.lock().unwrap_or_else(|e| e.into_inner());
            if meta.is_file()
                && regular_directory(&self.dir).is_ok()
                && fs::remove_file(&path).is_ok()
            {
                if let Some(u) = usage.as_mut() {
                    u.bytes = u.bytes.saturating_sub(meta.len());
                    u.files = u.files.saturating_sub(1);
                }
            }
        }
        let (bytes, ttl) = fetch()?;
        if cancelled() {
            return None;
        }
        let image = decode(&bytes)?;
        if !cancelled() {
            // Disk full, permission errors, etc. must never hide a valid cover.
            let _ = self.store(&path, &bytes, ttl, generation);
        }
        Some(image)
    }
}

#[cfg(test)]
#[path = "cover_store_tests.rs"]
mod tests;
