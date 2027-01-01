//! Fixed-size catalog cells in the existing page and shelf scroll areas.
use super::*;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Weak},
};

// Keep the original index in every widget id, even for duplicate song ids.
// Reserve the entire content once so the scrollbar and the next shelf stay put.
pub(crate) fn vertical(
    ui: &mut Ui,
    len: usize,
    height: f32,
    mut draw: impl FnMut(&mut Ui, usize, egui::Id, Rect),
) {
    if len == 0 {
        return;
    }
    let gap = ui.spacing().item_spacing.y;
    let step = height + gap;
    let (list, area) = ui.allocate_space(vec2(ui.available_width(), step * len as f32 - gap));
    if !ui.is_rect_visible(area) {
        return;
    }
    let clip = ui.clip_rect().intersect(area);
    let first = ((clip.top() - area.top()) / step).floor() as usize;
    let end = ((clip.bottom() - area.top()) / step).ceil() as usize;
    for i in first..end.min(len) {
        let r = Rect::from_min_size(
            area.min + vec2(0., i as f32 * step),
            vec2(area.width(), height),
        );
        if ui.is_rect_visible(r) {
            draw(ui, i, list.with(i), r);
        }
    }
}

pub(super) fn strip(
    ui: &mut Ui,
    len: usize,
    size: Vec2,
    gap: Vec2,
    rows: usize,
    mut draw: impl FnMut(&mut Ui, usize, egui::Id, Rect),
) {
    if len == 0 {
        return;
    }
    let columns = len.div_ceil(rows);
    let step = size + gap;
    let (list, area) = ui.allocate_space(vec2(
        columns as f32 * step.x - gap.x,
        rows.min(len) as f32 * step.y - gap.y,
    ));
    if !ui.is_rect_visible(area) {
        return;
    }
    let clip = ui.clip_rect().intersect(area);
    let first = ((clip.left() - area.left()) / step.x).floor() as usize;
    let end = ((clip.right() - area.left()) / step.x).ceil() as usize;
    for column in first..end.min(columns) {
        for i in column * rows..((column + 1) * rows).min(len) {
            let r = Rect::from_min_size(
                area.min + vec2(column as f32 * step.x, (i % rows) as f32 * step.y),
                size,
            );
            if ui.is_rect_visible(r) {
                draw(ui, i, list.with(i), r);
            }
        }
    }
}

pub(super) fn shelf_name(item: &Item) -> &str {
    if item.shelf.is_empty() {
        item.kind.label()
    } else {
        &item.shelf
    }
}

struct Counts {
    checked: Instant,
    tracks: usize,
    matched: usize,
    first_song: Option<usize>,
}

struct LibraryGroups {
    tab: usize,
    tracks: usize,
    groups: Arc<[(String, Vec<usize>)]>,
    active: Vec<usize>,
}

/// CollapsingHeader uses a single Button line plus padding. Leave expanded,
/// animating and multiline groups in egui's normal layout. Only skip runs
/// of closed headers, reserving their space and auto ids in one operation.
fn headers(ui: &mut Ui, len: usize, active: &[usize], mut draw: impl FnMut(&mut Ui, usize)) {
    let spacing = ui.spacing();
    let gap = spacing.item_spacing.y;
    let height = (ui.text_style_height(&egui::TextStyle::Button) + 2. * spacing.button_padding.y)
        .max(spacing.interact_size.y);
    let step = height + gap;
    let clip = ui.clip_rect();
    let all = ui.memory(|m| m.everything_is_visible());
    let mut i = 0;
    let mut forced = active.iter().copied().peekable();
    while i < len {
        let y = ui.cursor().top();
        let next = forced.peek().copied().unwrap_or(len);
        let skip = if all || next == i {
            0
        } else if y > clip.bottom() + step {
            next - i
        } else {
            (((clip.top() - y) / step).floor() as usize)
                .saturating_sub(1)
                .min(next - i)
        };
        if skip > 0 {
            ui.allocate_space(vec2(0., skip as f32 * step - gap));
            ui.skip_ahead_auto_ids(skip - 1);
            i += skip;
        } else {
            if next == i {
                forced.next();
            }
            draw(ui, i);
            i += 1;
        }
    }
}

struct ListOrder {
    page: Page,
    tracks: usize,
    all: Arc<[usize]>,
    filtered: Option<(String, Arc<[usize]>)>,
}

/// At most one result set and one local preview. App::save invalidates these
/// when links, local metadata, favorites, history or playlists change.
#[derive(Default)]
pub(crate) struct ListCache {
    source: Option<Weak<[Item]>>,
    shelves: Option<Arc<[Vec<usize>]>>,
    pub(super) home_shelves: Option<Arc<[Vec<usize>]>>,
    counts: Option<Counts>,
    preview: Option<(String, usize, Vec<usize>)>,
    library: Option<LibraryGroups>,
    order: Option<ListOrder>,
}

impl ListCache {
    pub(super) fn release_unused(&mut self, items: &Arc<[Item]>, page: Page, tab: usize) {
        if page != Page::Library || !matches!(tab, 1 | 2) {
            self.library = None;
        }
        if self
            .order
            .as_ref()
            .is_some_and(|order| order.page != page || (page == Page::Library && tab != 0))
        {
            self.order = None;
        }
        if page != Page::Catalog {
            self.preview = None;
        }
        self.release_catalog(items);
    }

    fn release_catalog(&mut self, items: &Arc<[Item]>) {
        if self
            .source
            .as_ref()
            .is_some_and(|last| !last.ptr_eq(&Arc::downgrade(items)))
        {
            self.source = None;
            self.shelves = None;
            self.home_shelves = None;
            self.counts = None;
        }
    }

    fn select(&mut self, items: &Arc<[Item]>) {
        self.release_catalog(items);
        self.source.get_or_insert_with(|| Arc::downgrade(items));
    }

    pub(super) fn shelves(&mut self, items: &Arc<[Item]>) -> Arc<[Vec<usize>]> {
        self.select(items);
        self.shelves
            .get_or_insert_with(|| {
                let mut slots = HashMap::new();
                let mut groups = Vec::<Vec<usize>>::new();
                for (i, item) in items.iter().enumerate() {
                    let slot = *slots.entry(shelf_name(item)).or_insert_with(|| {
                        groups.push(Vec::new());
                        groups.len() - 1
                    });
                    groups[slot].push(i);
                }
                groups.into()
            })
            .clone()
    }
}

impl App {
    pub(super) fn list_order(&mut self, page: Page) -> Arc<[usize]> {
        let tracks = self.library.tracks.len();
        if let Some(order) = &self.list_cache.order {
            if order.page == page && order.tracks == tracks {
                return order.all.clone();
            }
        }
        let all: Arc<[usize]> = match page {
            Page::Library => self.visible_tracks().into(),
            Page::History => self.library.history.as_slice().into(),
            Page::Favorites => self.library.favorites.as_slice().into(),
            Page::Playlist(i) => self.library.playlists[i].tracks.as_slice().into(),
            _ => unreachable!("not a local list"),
        };
        self.list_cache.order = Some(ListOrder {
            page,
            tracks,
            all: all.clone(),
            filtered: None,
        });
        all
    }

    pub(super) fn filtered_order(&mut self, page: Page, ids: Arc<[usize]>) -> Arc<[usize]> {
        let order = self
            .list_cache
            .order
            .as_mut()
            .filter(|o| o.page == page && Arc::ptr_eq(&o.all, &ids));
        if self.filter.is_empty() {
            if let Some(o) = order {
                o.filtered = None;
            }
            return ids;
        }
        if let Some((query, filtered)) = order.as_ref().and_then(|o| o.filtered.as_ref()) {
            if *query == self.filter {
                return filtered.clone();
            }
        }
        let mut matches = self
            .library_index
            .matcher(&self.library.tracks, &self.filter);
        let filtered: Arc<[usize]> = ids.iter().copied().filter(|&i| matches(i)).collect();
        // Import/play buttons above the filter can invalidate the snapshot.
        if let Some(o) = order {
            o.filtered = Some((self.filter.clone(), filtered.clone()));
        }
        filtered
    }

    pub(super) fn local_preview(&mut self, query: &str) -> Vec<usize> {
        let n = self.library.tracks.len();
        if let Some((old, count, ids)) = &self.list_cache.preview {
            if old == query && *count == n {
                return ids.clone();
            }
        }
        let mut matches = self.library_index.matcher(&self.library.tracks, query);
        let ids: Vec<_> = self
            .visible_tracks()
            .into_iter()
            .filter(|&i| matches(i))
            .take(5)
            .collect();
        self.list_cache.preview = Some((query.to_owned(), n, ids.clone()));
        ids
    }

    // File availability can change without a library mutation. Only cache the
    // display count briefly. The two local actions always resolve files afresh.
    pub(super) fn catalog_counts(&mut self, items: &Arc<[Item]>) -> (usize, Option<usize>) {
        self.list_cache.select(items);
        let tracks = self.library.tracks.len();
        if let Some(c) = &self.list_cache.counts {
            if c.tracks == tracks && c.checked.elapsed() < Duration::from_secs(3) {
                return (c.matched, c.first_song);
            }
        }
        let matched = items.iter().filter_map(|t| self.local_match(t)).count();
        let first_song = items.iter().position(Item::song);
        self.list_cache.counts = Some(Counts {
            checked: Instant::now(),
            tracks,
            matched,
            first_song,
        });
        (matched, first_song)
    }

    pub(super) fn library_groups(&mut self, ui: &mut Ui) {
        use std::collections::HashSet;
        let tracks = self.library.tracks.len();
        // A sparse set of active labels survives cache invalidation and tab changes.
        let key = ui.make_persistent_id("active-library-headers");
        if self
            .list_cache
            .library
            .as_ref()
            .is_none_or(|g| g.tab != self.tab || g.tracks != tracks)
        {
            let mut map = BTreeMap::<&str, Vec<usize>>::new();
            for i in self.visible_tracks() {
                let t = &self.library.tracks[i];
                let key = if self.tab == 1 { &t.album } else { &t.artist };
                map.entry(key).or_default().push(i);
            }
            let groups: Arc<[(String, Vec<usize>)]> = map
                .into_iter()
                .map(|(key, ids)| (format!("{}  ·  {} tracks", key, ids.len()), ids))
                .collect();
            let open = ui
                .data_mut(|d| d.get_temp::<HashSet<egui::Id>>(key))
                .unwrap_or_default();
            let active = groups
                .iter()
                .enumerate()
                .filter_map(|(i, (label, _))| {
                    (label.contains('\n') || open.contains(&egui::Id::new(label))).then_some(i)
                })
                .collect();
            self.list_cache.library = Some(LibraryGroups {
                tab: self.tab,
                tracks,
                groups,
                active,
            });
        }
        let cache = self.list_cache.library.as_ref().unwrap();
        let groups = cache.groups.clone();
        let active = cache.active.clone();
        if groups.is_empty() && ui.button("Import audio").clicked() {
            self.pick_files()
        }
        headers(ui, groups.len(), &active, |ui, i| {
            let (title, ids) = &groups[i];
            let result = ui.collapsing(title.as_str(), |ui| {
                if ui.button("Play all").clicked() {
                    self.play_list(ids.clone(), ids[0]);
                }
                self.track_slice(ui, ids, None)
            });
            let needs_layout = result.header_response.clicked() || !result.fully_closed();
            if !title.contains('\n') && active.binary_search(&i).is_ok() != needs_layout {
                ui.data_mut(|data| {
                    let open = data.get_temp_mut_or_default::<HashSet<egui::Id>>(key);
                    if needs_layout {
                        open.insert(egui::Id::new(title));
                    } else {
                        open.remove(&egui::Id::new(title));
                    }
                });
                if let Some(cache) = &mut self.list_cache.library {
                    match cache.active.binary_search(&i) {
                        Ok(pos) => {
                            cache.active.remove(pos);
                        }
                        Err(pos) => cache.active.insert(pos, i),
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(shift: Vec2, f: impl FnOnce(&mut Ui)) {
        let ctx = egui::Context::default();
        let mut f = Some(f);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let viewport = Rect::from_min_size(ui.max_rect().min, vec2(512., 216.));
                let mut content =
                    ui.new_child(egui::UiBuilder::new().max_rect(viewport.translate(-shift)));
                content.set_clip_rect(viewport);
                content.spacing_mut().item_spacing.y = 9.;
                if let Some(f) = f.take() {
                    f(&mut content);
                }
            });
        });
    }

    #[test]
    fn collapsed_headers_skip_offscreen_runs_and_keep_expanded_heights() {
        draw(vec2(0., 390_000.), |ui| {
            ui.spacing_mut().interact_size.y = 30.;
            let mut drawn = Vec::new();
            headers(ui, 20_000, &[12, 17_000], |ui, i| {
                drawn.push(i);
                if i == 12 || i == 17_000 {
                    ui.allocate_space(vec2(40., 108.));
                } else {
                    ui.collapsing(format!("Group {i}"), |_| {});
                }
            });
            assert!(drawn.len() < 14, "{drawn:?}");
            assert_eq!(drawn.first(), Some(&12));
            assert_eq!(drawn.last(), Some(&17_000));
            assert!(drawn.contains(&9998));
            assert_eq!(ui.min_rect().height(), 39. * 20_000. + 156. - 9.);
        });
    }

    #[test]
    fn large_catalog_only_draws_visible_rows_and_ids_follow_rows() {
        let mut same_slot = None;
        for first in [0, 72_000, 72_001, 99_998, 100_025] {
            draw(vec2(0., first as f32 * 56.), |ui| {
                let mut drawn = Vec::new();
                vertical(ui, 100_000, 47., |_, i, slot, _| {
                    drawn.push(i);
                    if i == 72_001 {
                        assert_eq!(*same_slot.get_or_insert(slot), slot);
                    }
                });
                assert_eq!(drawn, (first..(first + 4).min(100_000)).collect::<Vec<_>>());
                assert_eq!(ui.min_rect().height(), 5_600_000. - 9.);
            });
        }
        assert!(same_slot.is_some());
    }

    #[test]
    fn horizontal_shelves_preserve_partial_columns_and_skip_hidden_shelves() {
        for (rows, size, gap) in [
            (4, vec2(242., 47.), vec2(14., 4.)),
            (1, vec2(145., 195.), vec2(15., 0.)),
        ] {
            let step = size.x + gap.x;
            let len = 20_000 * rows + 1;
            draw(vec2(19_999. * step, 0.), |ui| {
                let mut drawn = Vec::new();
                strip(ui, len, size, gap, rows, |_, i, _, _| drawn.push(i));
                assert_eq!(drawn, (19_999 * rows..len).collect::<Vec<_>>());
                assert_eq!(ui.min_rect().width(), 20_001. * step - gap.x);
                assert_eq!(
                    ui.min_rect().height(),
                    rows as f32 * (size.y + gap.y) - gap.y
                );
            });
            draw(vec2(0., 400.), |ui| {
                strip(ui, len, size, gap, rows, |_, _, _, _| {
                    panic!("offscreen cell")
                });
            });
        }
    }

    #[test]
    fn local_orders_preserve_duplicates_and_invalidate_on_edits() {
        let mut app = App::from_library(Library::default(), false, String::new());
        for name in ["One", "Two", "Three"] {
            app.library.tracks.push(Track {
                path: format!("{name}.wav").into(),
                title: name.to_owned(),
                artist: "Artist".into(),
                album: "Album".into(),
                seconds: 90.,
            });
        }
        app.library.playlists.push(Playlist {
            name: "Test".into(),
            tracks: vec![2, 0, 1, 2],
        });
        let page = Page::Playlist(0);
        let order = app.list_order(page);
        assert!(Arc::ptr_eq(&order, &app.list_order(page)));
        assert_eq!(&*order, &[2, 0, 1, 2]);
        app.filter = "three".into();
        let matches = app.filtered_order(page, order.clone());
        assert_eq!(&*matches, &[2, 2]);
        assert!(Arc::ptr_eq(
            &matches,
            &app.filtered_order(page, order.clone())
        ));
        app.filter.clear();
        assert_eq!(&*app.filtered_order(page, order), &[2, 0, 1, 2]);
        assert_eq!(app.local_preview("three"), vec![2]);
        app.library.playlists[0].tracks.swap(0, 1);
        app.library.tracks[2].title = "Four".into();
        app.save();
        assert_eq!(&*app.list_order(page), &[0, 2, 1, 2]);
        assert!(app.local_preview("three").is_empty());
        app.list_cache.release_unused(&app.results, Page::Home, 0);
        assert!(app.list_cache.order.is_none() && app.list_cache.preview.is_none());
    }

    #[test]
    fn catalog_index_handles_new_results_of_same_length_and_duplicate_ids() {
        let song = Item {
            id: "example0001".into(),
            title: "Song".into(),
            subtitle: String::new(),
            image: String::new(),
            kind: Kind::Song,
            shelf: String::new(),
        };
        let album = Item {
            kind: Kind::Album,
            ..song.clone()
        };
        let a: Arc<[Item]> = Arc::from([song.clone(), album.clone(), song.clone()]);
        let b: Arc<[Item]> = Arc::from([album.clone(), album, song]);
        let mut app = App::from_library(Library::default(), false, String::new());
        let index = app.list_cache.shelves(&a);
        assert_eq!(&*index, &[vec![0, 2], vec![1]]);
        assert!(Arc::ptr_eq(&index, &app.list_cache.shelves(&a)));
        assert_eq!(app.catalog_counts(&a), (0, Some(0)));
        assert_eq!(app.catalog_counts(&b), (0, Some(2)));
        assert_eq!(&*app.list_cache.shelves(&b), &[vec![0, 1], vec![2]]);
        assert_eq!(Arc::strong_count(&a), 1);
        assert_eq!(Arc::weak_count(&a), 0);
    }
}
