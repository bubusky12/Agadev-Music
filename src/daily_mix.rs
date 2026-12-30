//! A new order each local day, using only the library. Playing from it copies
//! the IDs into the normal queue, which is independent of tomorrow's list.
use super::*;
use crate::for_you_rank::{distinct_playable, Picks};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use std::sync::Arc;

#[cfg(test)]
#[path = "daily_mix_tests.rs"]
mod tests;

const LIMIT: usize = 20;

// Switching offline must not replace the day's online selection. Keep just
// one date and at most two small lists of existing library indices.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Saved {
    day: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    online: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    offline: Vec<usize>,
}

pub(super) struct View {
    pub ids: Arc<[usize]>,
    pub date: String,
    pub artists: String,
    pub expanded: bool,
    day: i32,
    check_at: Instant,
}

fn artist_preview(lib: &Library, ids: &[usize]) -> String {
    let mut seen = std::collections::HashSet::new();
    let artists = ids
        .iter()
        .filter_map(|&id| {
            let artist = lib.tracks.get(id)?.artist.trim();
            seen.insert(for_you_rank::artist_key(artist)?)
                .then_some(artist)
        })
        .take(4)
        .collect::<Vec<_>>();
    match artists.len() {
        0 => "Pilihan lagu hari ini".into(),
        4 => format!("{} dan lainnya", artists[..3].join(", ")),
        _ => artists.join(", "),
    }
}

fn selection(lib: &Library, picks: &Picks, day: i32) -> Vec<usize> {
    let mut rng = StdRng::seed_from_u64(day as u64);
    let mut replay = picks.replay.clone();
    if !replay.is_empty() {
        // Rotate the opener among the top tracks even in a very small library.
        let first = day.rem_euclid(replay.len().min(4) as i32) as usize;
        replay.swap(0, first);
        replay[1..].shuffle(&mut rng);
    }
    let mut pools = [
        replay,
        picks.artists.clone(),
        lib.favorites.clone(),
        lib.history.clone(),
    ];
    for pool in &mut pools[1..] {
        pool.shuffle(&mut rng);
    }
    let mut pools = pools.map(Vec::into_iter);
    let mut accept = distinct_playable(lib);
    let mut ids = Vec::with_capacity(LIMIT);
    while ids.len() < LIMIT {
        let before = ids.len();
        // Two familiar tracks per round, with artist, favorite and history
        // picks in between. Empty pools give their slots to the others.
        for source in [0, 1, 2, 0, 3] {
            if let Some(id) = pools[source].find(|&id| accept(id)) {
                ids.push(id);
                if ids.len() == LIMIT {
                    break;
                }
            }
        }
        if ids.len() == before {
            break;
        }
    }
    for i in 1..ids.len() {
        let last = &lib.tracks[ids[i - 1]].artist;
        if let Some(next) =
            (i..ids.len()).find(|&j| !last.eq_ignore_ascii_case(&lib.tracks[ids[j]].artist))
        {
            ids.swap(i, next);
        }
    }
    ids
}

fn resolve(lib: &mut Library, picks: &Picks, day: i32) -> (Vec<usize>, bool) {
    if let Some(saved) = lib.daily_mix.as_ref().filter(|s| s.day == day) {
        let order = if lib.offline {
            &saved.offline
        } else {
            &saved.online
        };
        let mut accept = distinct_playable(lib);
        let available: Vec<_> = order
            .iter()
            .copied()
            .filter(|&id| accept(id))
            .take(LIMIT)
            .collect();
        if !available.is_empty() {
            return (available, false);
        }
    }
    let ids = selection(lib, picks, day);
    if ids.is_empty() {
        return (ids, false);
    }
    let saved = lib.daily_mix.get_or_insert_with(Saved::default);
    if saved.day != day {
        *saved = Saved {
            day,
            ..Default::default()
        };
    }
    if lib.offline {
        saved.offline.clone_from(&ids);
    } else {
        saved.online.clone_from(&ids);
    }
    (ids, true)
}

impl App {
    // Only the visible Musik Untukmu page needs a wake-up. Recheck the wall
    // clock occasionally to handle sleep and time-zone changes.
    pub(super) fn refresh_daily_mix(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let check = self
            .for_you
            .as_ref()
            .and_then(|m| m.daily.as_ref())
            .map(|v| v.check_at);
        if let Some(check) = check.filter(|&at| at > now) {
            rendering::after(ctx, check - now);
            return;
        }
        let local = wrapped::local_date();
        let elapsed = (local.time() - time::Time::MIDNIGHT).unsigned_abs();
        let delay = (Duration::from_secs(86400) - elapsed).min(Duration::from_secs(60));
        self.daily_for_date(local.date(), now + delay);
        rendering::after(ctx, delay);
    }

    fn daily_for_date(&mut self, date: time::Date, check_at: Instant) {
        let Some(mix) = &mut self.for_you else { return };
        let day = date.to_julian_day();
        if let Some(view) = mix.daily.as_mut().filter(|v| v.day == day) {
            view.check_at = check_at;
            return;
        }
        // Reuse the ranking on entry. At midnight take a fresh reading without
        // restarting radio requests or replacing an active playback queue.
        let picks = if mix.daily.is_some() {
            Arc::new(for_you_rank::picks(&self.library))
        } else {
            mix.picks.clone()
        };
        let (ids, changed) = resolve(&mut self.library, &picks, day);
        mix.daily = Some(View {
            artists: artist_preview(&self.library, &ids),
            ids: ids.into(),
            date: format!(
                "{} {} {}",
                date.day(),
                wrapped::MONTHS[date.month() as usize - 1],
                date.year()
            ),
            expanded: false,
            day,
            check_at,
        });
        if changed {
            self.request_library_save();
        }
    }
}
