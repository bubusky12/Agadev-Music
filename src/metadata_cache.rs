//! Short-lived public catalog pages. Search text and results stay in this process.
use crate::music::{self, Item, Request};
use std::{
    collections::VecDeque,
    mem::size_of,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const MAX_ENTRIES: usize = 12;
const MAX_BYTES: usize = 512 * 1024;
// Cache hits and the active page share the same immutable row allocation.
pub(super) type Reply = Result<Arc<[Item]>, String>;
type Slot = Arc<OnceLock<Reply>>;

#[derive(Clone, PartialEq, Eq)]
struct Key {
    region: [u8; 2],
    request: Request,
}

pub(super) fn public_route(req: &Request) -> bool {
    match req {
        Request::Home | Request::Explore | Request::Charts | Request::Releases => true,
        Request::Search(q, _) => q.len() <= 512,
        Request::Browse(id, _) => {
            music::valid(id) && (id.starts_with("UC") || id.starts_with("MPRE"))
        }
        _ => false,
    }
}

impl Key {
    fn public(req: &Request, region: &str, api_key: &str) -> Option<Self> {
        if !api_key.is_empty() || !public_route(req) || req.private() || crate::web::handles(req) {
            return None;
        }
        let mut region: [u8; 2] = region.trim().as_bytes().try_into().ok()?;
        region.make_ascii_uppercase();
        if !region.iter().all(u8::is_ascii_uppercase) {
            return None;
        }
        let request = match req {
            // The title is a display label. A playlist ID can belong to a
            // signed-in session even if its route is just named Browse.
            Request::Browse(id, _) => Request::Browse(id.clone(), String::new()),
            _ => req.clone(),
        };
        Some(Self { region, request })
    }

    fn ttl(&self) -> Duration {
        match self.request {
            Request::Search(..) | Request::Browse(..) => Duration::from_secs(120),
            _ => Duration::from_secs(300),
        }
    }
}

struct Entry {
    key: Key,
    slot: Slot,
    bytes: usize,
    expires: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Cache(Mutex<VecDeque<Entry>>, AtomicBool);

fn trim(entries: &mut VecDeque<Entry>) {
    let now = Instant::now();
    entries.retain(|e| e.expires.is_none_or(|end| end > now) && e.bytes <= MAX_BYTES);
    let mut bytes: usize = entries.iter().map(|e| e.bytes).sum();
    while entries.len() > MAX_ENTRIES || bytes > MAX_BYTES {
        bytes -= entries.pop_front().unwrap().bytes;
    }
}

impl Cache {
    fn slot(&self, key: Key, refresh: bool) -> Slot {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        trim(&mut entries);
        if let Some(i) = entries.iter().position(|e| e.key == key) {
            let entry = entries.remove(i).unwrap();
            if !refresh {
                let slot = entry.slot.clone();
                entries.push_back(entry);
                return slot;
            }
        }
        let slot = Arc::new(OnceLock::new());
        let bytes = size_of::<Entry>()
            + size_of::<OnceLock<Reply>>()
            + 2 * size_of::<usize>()
            + match &key.request {
                Request::Search(s, _) | Request::Browse(s, _) => s.capacity(),
                _ => 0,
            };
        entries.push_back(Entry {
            key,
            slot: slot.clone(),
            bytes,
            expires: None,
        });
        trim(&mut entries);
        slot
    }

    fn get(&self, key: Key, refresh: bool, load: impl FnOnce() -> Reply) -> Reply {
        let slot = self.slot(key, refresh);
        // Only callers of this exact route share the wait. An explicit refresh
        // replaces the slot and starts immediately, even if a request is slow.
        let reply = slot.get_or_init(|| {
            let result = load();
            let bytes = result
                .as_ref()
                .ok()
                .filter(|rows| !rows.is_empty())
                .map(|rows| {
                    2 * size_of::<usize>()
                        + rows.len() * size_of::<Item>()
                        + rows
                            .iter()
                            .map(|r| {
                                r.id.capacity()
                                    + r.title.capacity()
                                    + r.subtitle.capacity()
                                    + r.image.capacity()
                                    + r.shelf.capacity()
                            })
                            .sum::<usize>()
                });
            let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
            // A response finishing after Clear, eviction or F5 must not refill
            // the cache or replace the newer version of the same route.
            if let Some(entry) = entries.iter_mut().find(|e| Arc::ptr_eq(&e.slot, &slot)) {
                entry.bytes += bytes.unwrap_or(MAX_BYTES);
                entry.expires = Some(Instant::now() + entry.key.ttl());
                trim(&mut entries);
                self.1.store(true, Ordering::Release);
            }
            result
        });
        reply.clone()
    }

    // A request might be registering a result. The UI can defer this pass.
    pub(super) fn prune_expired(&self) -> Option<Instant> {
        if let Ok(mut entries) = self.0.try_lock() {
            self.1.store(false, Ordering::Relaxed);
            trim(&mut entries);
            entries.iter().filter_map(|entry| entry.expires).min()
        } else {
            Some(Instant::now() + Duration::from_secs(1))
        }
    }

    pub(super) fn changed(&self) -> bool {
        self.1.load(Ordering::Acquire)
    }

    pub(super) fn usage(&self) -> (usize, usize) {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        trim(&mut entries);
        let ready = entries.iter().filter(|e| e.slot.get().is_some());
        (ready.clone().count(), ready.map(|e| e.bytes).sum())
    }

    #[cfg(test)]
    fn clear(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = VecDeque::new();
    }

    pub(super) fn fetch(&self, req: &Request, region: &str, key: String, refresh: bool) -> Reply {
        let public = Key::public(req, region, &key);
        let load = || music::fetch(req, region, key).map(Arc::from);
        match public {
            Some(route) => self.get(route, refresh, load),
            None => load(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::Kind;

    fn key(req: Request) -> Key {
        Key::public(&req, "ID", "").unwrap()
    }

    fn rows(title: &str) -> Reply {
        Ok(Arc::new([Item {
            title: title.into(),
            kind: Kind::Song,
            id: "test".into(),
            subtitle: String::new(),
            shelf: String::new(),
            image: String::new(),
        }]))
    }

    #[test]
    fn only_anonymous_catalog_routes_are_eligible() {
        for req in [
            Request::MyLists,
            Request::Likes,
            Request::Google("query".into()),
            Request::Browse("VLabc".into(), String::new()),
            Request::Browse("FEmusic_library".into(), String::new()),
        ] {
            assert!(Key::public(&req, "ID", "").is_none());
        }
        assert!(Key::public(&Request::Home, "ID", "api").is_none());
        assert!(Key::public(&Request::Home, " id ", "") == Some(key(Request::Home)));
        assert!(Key::public(&Request::Home, "US", "") != Some(key(Request::Home)));
        assert!(
            key(Request::Search("x".into(), None))
                != key(Request::Search("x".into(), Some(Kind::Song)))
        );
        assert!(
            key(Request::Browse("UCabc".into(), "a".into()))
                == key(Request::Browse("UCabc".into(), "b".into()))
        );
    }

    #[test]
    fn concurrent_searches_do_one_fetch_and_f5_bypasses_it() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Barrier,
        };
        let c = Cache::default();
        let query = key(Request::Search("local test".into(), Some(Kind::Song)));
        let count = AtomicUsize::new(0);
        let load = || {
            count.fetch_add(1, Ordering::Relaxed);
            rows("ok")
        };
        let start = Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    assert_eq!(c.get(query.clone(), false, load), rows("ok"));
                });
            }
        });
        assert_eq!(count.load(Ordering::Relaxed), 1);
        c.get(query, true, load).unwrap();
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn repeat_hit_expiry_and_refresh_are_isolated_from_slow_results() {
        let c = Cache::default();
        let home = key(Request::Home);
        let first = c.slot(home.clone(), false);
        assert!(Arc::ptr_eq(&first, &c.slot(home.clone(), false)));
        let old = c.get(home.clone(), false, || {
            assert_eq!(c.get(home.clone(), true, || rows("fresh")), rows("fresh"));
            rows("old")
        });
        assert_eq!(old, rows("old"));
        assert_eq!(
            c.get(home.clone(), false, || panic!("unexpected fetch")),
            rows("fresh")
        );
        c.0.lock().unwrap()[0].expires = Some(Instant::now());
        assert_eq!(
            c.get(home, false, || {
                c.clear();
                rows("late")
            }),
            rows("late")
        );
        assert_eq!(c.usage(), (0, 0));
    }

    #[test]
    fn active_page_shares_rows_and_survives_idle_cleanup() {
        let c = Cache::default();
        let home = key(Request::Home);
        let page = c.get(home.clone(), false, || rows("home")).unwrap();
        let hit = c.get(home, false, || panic!("cache miss")).unwrap();
        assert!(Arc::ptr_eq(&page, &hit));
        drop(hit);
        let charts = c
            .get(key(Request::Charts), false, || rows("charts"))
            .unwrap();
        let expired = Arc::downgrade(&charts);
        drop(charts);
        let pending = c.slot(key(Request::Explore), false);
        {
            let mut entries = c.0.lock().unwrap();
            entries[0].expires = Some(Instant::now());
            entries[1].expires = Some(Instant::now());
            c.prune_expired();
            assert_eq!(entries.len(), 3);
        }
        c.prune_expired();
        assert!(expired.upgrade().is_none());
        assert_eq!(Arc::strong_count(&page), 1);
        assert_eq!(page[0].title, "home");
        assert!(Arc::ptr_eq(&pending, &c.slot(key(Request::Explore), false)));
    }

    #[test]
    fn limits_and_uncacheable_responses() {
        let c = Cache::default();
        for i in 0..20 {
            c.get(key(Request::Search(i.to_string(), None)), false, || {
                rows("ok")
            })
            .unwrap();
        }
        assert_eq!(c.usage().0, MAX_ENTRIES);
        c.clear();
        for reply in [
            Ok(Arc::default()),
            Err("network".into()),
            rows(&"x".repeat(MAX_BYTES)),
        ] {
            assert_eq!(c.get(key(Request::Home), false, || reply.clone()), reply);
            assert_eq!(c.usage(), (0, 0));
        }
        for req in [Request::Home, Request::Charts] {
            c.get(key(req), false, || rows(&"x".repeat(MAX_BYTES / 2)))
                .unwrap();
        }
        let (count, bytes) = c.usage();
        assert!(count == 1 && bytes <= MAX_BYTES);
    }
}
