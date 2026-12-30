use super::*;
use std::sync::{atomic::AtomicBool, Barrier};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "agadev-cover-test-{}-{:016x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const URL: &str = "https://example.invalid/cover.jpg";
const ORIGINAL: &[u8] = b"synthetic original";
fn fetch() -> Option<(Vec<u8>, u64)> {
    Some((ORIGINAL.to_vec(), 3600))
}
fn decode(data: &[u8]) -> Option<()> {
    (data == ORIGINAL).then_some(())
}

#[test]
fn concurrent_views_and_restart_reuse_one_original() {
    let tmp = Scratch::new();
    let store = Store::new(&tmp.0);
    let calls = AtomicU64::new(0);
    let counted = || {
        calls.fetch_add(1, Ordering::Relaxed);
        fetch()
    };
    let barrier = Barrier::new(8);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                barrier.wait();
                assert_eq!(store.image(URL, || false, counted, decode), Some(()));
            });
        }
    });
    assert_eq!(store.image(URL, || false, counted, decode), Some(()));
    drop(store);
    let reopened = Store::new(&tmp.0);
    assert_eq!(reopened.image(URL, || false, counted, decode), Some(()));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        reopened.inspect(false).unwrap(),
        Usage {
            files: 1,
            bytes: HEADER + ORIGINAL.len() as u64
        }
    );
    println!("Eight concurrent cover views, a revisit and a restart used one simulated download.");
}

#[test]
fn expired_and_corrupt_files_are_replaced_after_a_valid_download() {
    let tmp = Scratch::new();
    let store = Store::new(&tmp.0);
    store.image(URL, || false, fetch, decode).unwrap();
    let path = fs::read_dir(&store.dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let good = fs::read(&path).unwrap();
    let mut expired = good.clone();
    expired[8..16].copy_from_slice(&now().saturating_sub(1).to_le_bytes());
    let mut corrupt = good.clone();
    corrupt[HEADER as usize] ^= 1;
    for bad in [vec![0], expired, corrupt] {
        fs::write(&path, bad).unwrap();
        let mut fetched = false;
        store
            .image(
                URL,
                || false,
                || {
                    fetched = true;
                    fetch()
                },
                decode,
            )
            .unwrap();
        assert!(fetched);
        store
            .image(URL, || false, || panic!("replacement not cached"), decode)
            .unwrap();
    }
}

#[test]
fn failed_cancelled_and_uncacheable_fetches_leave_no_file() {
    let tmp = Scratch::new();
    let store = Store::new(&tmp.0);
    assert_eq!(store.image(URL, || false, || None, decode), None);
    assert_eq!(
        store.image(URL, || false, || Some((vec![0], WEEK)), decode),
        None
    );
    assert_eq!(
        store.image(URL, || true, || panic!("cancelled before download"), decode),
        None
    );
    let stop = AtomicBool::new(false);
    let cancelled = store.image(
        URL,
        || stop.load(Ordering::Relaxed),
        || {
            stop.store(true, Ordering::Relaxed);
            fetch()
        },
        decode,
    );
    assert_eq!(cancelled, None);
    assert_eq!(
        store.image(URL, || false, || Some((ORIGINAL.to_vec(), 0)), decode),
        Some(())
    );
    assert_eq!(store.inspect(false).unwrap(), Usage::default());
}

#[test]
fn clearing_during_a_fetch_blocks_late_writes_and_preserves_unrelated_files() {
    let tmp = Scratch::new();
    let store = Store::new(&tmp.0);
    store.image(URL, || false, fetch, decode).unwrap();
    let unrelated = [
        tmp.0.join("test.lrc"),
        store.dir.join("custom.cover"),
        store.dir.join(format!("{}.lrc", "a".repeat(64))),
    ];
    for path in &unrelated {
        fs::write(path, b"untouched").unwrap();
    }
    let _ = store.image(
        "pending",
        || false,
        || {
            assert_eq!(store.inspect(true).unwrap(), Usage::default());
            fetch()
        },
        decode,
    );
    assert_eq!(store.inspect(false).unwrap(), Usage::default());
    for path in unrelated {
        assert_eq!(fs::read(path).unwrap(), b"untouched");
    }
    store.image(URL, || false, fetch, decode).unwrap();
    assert_eq!(store.inspect(false).unwrap().files, 1);
}

#[test]
fn storage_budget_evicts_old_entries_and_disk_failure_preserves_display() {
    let tmp = Scratch::new();
    let mut store = Store::new(&tmp.0);
    let per_file = HEADER + ORIGINAL.len() as u64;
    store.limit = per_file * 3;
    for url in ["one", "two", "three", "four"] {
        store.image(url, || false, fetch, decode).unwrap();
    }
    let usage = store.inspect(false).unwrap();
    assert!(usage.files <= 3 && usage.bytes <= store.limit);
    store
        .image("four", || false, || panic!("latest entry missing"), decode)
        .unwrap();
    let blocked = tmp.0.join("ordinary-file");
    fs::write(&blocked, b"do not overwrite").unwrap();
    let unwritable = Store::new(&blocked);
    assert_eq!(unwritable.image(URL, || false, fetch, decode), Some(()));
    assert_eq!(fs::read(&blocked).unwrap(), b"do not overwrite");
}

#[test]
fn respect_server_freshness_and_privacy_headers() {
    let mut headers = HeaderMap::new();
    headers.insert(CACHE_CONTROL, "public, max-age=9999999".parse().unwrap());
    assert_eq!(lifetime(&headers), WEEK);
    headers.append(CACHE_CONTROL, "Max-Age=\"90\"".parse().unwrap());
    headers.insert(AGE, "40".parse().unwrap());
    assert_eq!(lifetime(&headers), 50);
    for (key, value) in [
        ("cache-control", "private"),
        ("cache-control", "no-store"),
        ("cache-control", "NO-CACHE"),
        ("cache-control", "max-age=invalid"),
        ("cache-control", "public, max-age=40"),
        ("set-cookie", "test=1"),
        ("vary", "Accept, Cookie"),
        ("vary", "Authorization"),
        ("vary", "*"),
    ] {
        let mut restricted = headers.clone();
        restricted.append(key, value.parse().unwrap());
        assert_eq!(lifetime(&restricted), 0, "{key} {value}");
    }
}
