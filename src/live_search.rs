//! Search previews never replace the open catalog, queue, or navigation state.
use super::*;
use std::sync::Arc;

const DEBOUNCE: Duration = Duration::from_millis(280);
const LIMIT: usize = 6;
const HISTORY_LIMIT: usize = 20;

#[derive(Default)]
pub(crate) struct State {
    panel: Option<Panel>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl State {
    pub(crate) fn close(&mut self) {
        self.panel = None;
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Row {
    Phrase(String),
    Local(usize),
    Online(Item),
}

enum Stage {
    Waiting(Instant),
    Loading(mpsc::Receiver<(Vec<String>, Vec<Item>)>),
    Done,
}

struct Panel {
    query: String,
    region: String,
    offline: bool,
    stage: Stage,
    // Replacing the panel drops the receiver and prevents a second lookup
    // for an outdated query, including typing A -> B -> A.
    active: Arc<()>,
    rows: Vec<Row>,
    selected: Option<usize>,
    menu: bool,
    reset_scroll: bool,
}

fn previewable(q: &str) -> bool {
    !q.is_empty()
        && !q.contains("://")
        && !q.contains('\\')
        && !q.starts_with('/')
        && !q.chars().any(char::is_control)
        && ![
            "www.",
            "youtube.com/",
            "youtu.be/",
            "music.youtube.com/",
            "m.youtube.com/",
        ]
        .iter()
        .any(|s| q.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)))
}

impl Panel {
    fn new(app: &App, query: &str) -> Self {
        if query.is_empty() {
            // History is local. An empty field must never start autocomplete.
            return Self {
                query: String::new(),
                region: app.library.region.clone(),
                offline: app.library.offline,
                stage: Stage::Done,
                active: Arc::new(()),
                rows: app
                    .library
                    .search_history
                    .iter()
                    .take(HISTORY_LIMIT)
                    .cloned()
                    .map(Row::Phrase)
                    .collect(),
                selected: None,
                menu: false,
                reset_scroll: true,
            };
        }
        let mut matches = app.library_index.matcher(&app.library.tracks, query);
        let offline = app.library.offline;
        let mut rows = vec![Row::Phrase(query.to_owned())];
        for id in app.visible_tracks() {
            let track = &app.library.tracks[id];
            if !matches(id) {
                continue;
            }
            if offline
                && stream::id_ref(&track.path).is_some()
                && !stream::real(&track.path).is_file()
            {
                continue;
            }
            rows.push(Row::Local(id));
            if rows.len() > LIMIT {
                break;
            }
        }
        Self {
            query: query.into(),
            region: app.library.region.clone(),
            offline,
            stage: if offline {
                Stage::Done
            } else {
                Stage::Waiting(Instant::now() + DEBOUNCE)
            },
            active: Arc::new(()),
            rows,
            selected: None,
            menu: false,
            reset_scroll: true,
        }
    }

    fn update(&mut self, app: &App, phrases: Vec<String>, songs: Vec<Item>) {
        let mut rows: Vec<Row> = phrases.into_iter().take(LIMIT).map(Row::Phrase).collect();
        if rows.is_empty() {
            rows.push(Row::Phrase(self.query.clone()));
        }
        let start = rows.len();
        let mut local = self
            .rows
            .iter()
            .filter(|r| matches!(r, Row::Local(_)))
            .cloned();
        // Leave room for public results even when local history has many hits.
        rows.extend(
            local
                .by_ref()
                .take(if songs.is_empty() { LIMIT } else { 2 }),
        );
        for song in songs {
            if rows.len() >= start + LIMIT {
                break;
            }
            let duplicate = rows[start..].iter().any(|r| match r {
                Row::Local(id) => {
                    stream::id_ref(&app.library.tracks[*id].path) == Some(song.id.as_str())
                        || app.library.links.get(&song.id) == Some(id)
                }
                Row::Online(other) => other.id == song.id,
                Row::Phrase(_) => false,
            });
            if !duplicate
                && song.song()
                && stream::video_id(&song.id)
                && !song.title.trim().is_empty()
            {
                rows.push(Row::Online(song));
            }
        }
        let space = start + LIMIT - rows.len();
        rows.extend(local.take(space));
        if let Some(selected) = self.selected.map(|index| &self.rows[index]) {
            self.selected = rows.iter().position(|r| r == selected).or_else(|| {
                // A keyboard selection must keep pointing to the same action
                // while autocomplete replaces the initial local results.
                rows.insert(0, selected.clone());
                Some(0)
            });
        }
        self.rows = rows;
    }

    fn poll(
        &mut self,
        app: &App,
        ctx: &egui::Context,
        workers: &mut Vec<std::thread::JoinHandle<()>>,
    ) {
        if self.menu || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        // Button releases target the row drawn on press. Applying a network
        // reply now could shift that row and play a different song.
        if ctx.input(|i| i.pointer.any_released()) {
            ctx.request_repaint();
            return;
        }
        if let Stage::Waiting(at) = self.stage {
            let delay = at.saturating_duration_since(Instant::now());
            if !delay.is_zero() {
                rendering::after(ctx, delay);
                return;
            }
            workers.retain(|w| !w.is_finished());
            if workers.len() >= 2 {
                rendering::after(ctx, Duration::from_millis(80));
                return;
            }
            let query = self.query.clone();
            let region = self.region.clone();
            let active = Arc::downgrade(&self.active);
            let cache = app
                .library
                .network_cache
                .then(|| app.network.metadata.clone());
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            workers.push(std::thread::spawn(move || {
                if active.strong_count() == 0 {
                    return;
                }
                let (phrases, mut songs) =
                    music::suggestions::fetch(&query, &region).unwrap_or_default();
                if active.strong_count() == 0 {
                    return;
                }
                if songs.is_empty() {
                    if !phrases.is_empty() {
                        if tx.send((phrases.clone(), vec![])).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    let req = Request::Search(query, None);
                    let reply = match cache {
                        Some(cache) => cache.fetch(&req, &region, String::new(), false),
                        None => music::fetch(&req, &region, String::new()).map(Arc::from),
                    };
                    songs = reply
                        .unwrap_or_default()
                        .iter()
                        .filter(|item| item.song())
                        .take(LIMIT)
                        .cloned()
                        .collect();
                }
                if tx.send((phrases, songs)).is_ok() {
                    ctx.request_repaint();
                }
            }));
            self.stage = Stage::Loading(rx);
        }
        while let Stage::Loading(rx) = &self.stage {
            match rx.try_recv() {
                Ok((phrases, songs)) => self.update(app, phrases, songs),
                Err(mpsc::TryRecvError::Empty) => {
                    rendering::after(ctx, Duration::from_secs(1));
                    break;
                }
                Err(_) => self.stage = Stage::Done,
            }
        }
    }

    fn navigate(&mut self, ctx: &egui::Context) -> bool {
        let n = self.rows.len();
        if n == 0 {
            return false;
        }
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                self.selected = Some(self.selected.map_or(0, |s| (s + 1) % n));
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                self.selected = Some((self.selected.unwrap_or(0) + n - 1) % n);
            } else {
                return false;
            }
            true
        })
    }
}

fn corners(top: u8, bottom: u8) -> egui::CornerRadius {
    egui::CornerRadius {
        nw: top,
        ne: top,
        sw: bottom,
        se: bottom,
    }
}

impl App {
    fn submit_query(&mut self, ctx: &egui::Context, q: String) {
        let q: String = q.trim().chars().take(200).collect();
        if q.is_empty() {
            return;
        }
        if previewable(&q) && self.library.search_history.first() != Some(&q) {
            let key = q.to_lowercase();
            let history = &mut self.library.search_history;
            history.retain(|previous| previous.to_lowercase() != key);
            history.insert(0, q.clone());
            history.truncate(HISTORY_LIMIT);
            self.request_library_save();
        }
        self.query = q.clone();
        if self.library.offline {
            self.open_page(Page::Library);
            self.filter = q;
        } else if let Some(req) = music::parse_link(&q) {
            self.go(ctx, req);
        } else {
            self.go(ctx, Request::Search(q, None));
        }
    }

    fn choose_preview(&mut self, ctx: &egui::Context, row: Row) {
        match row {
            Row::Phrase(q) => self.submit_query(ctx, q),
            Row::Local(id) => {
                self.play_list(vec![id], id);
            }
            Row::Online(item) => {
                // play_catalog would enqueue the page *behind* this popup.
                if let Some(id) = self.catalog_track(&item) {
                    self.play_list(vec![id], id);
                } else {
                    self.choose_source(&item, String::new());
                }
            }
        }
    }

    pub(super) fn search_bar(&mut self, ui: &mut Ui, width: f32, immersive: bool) {
        let ctx = ui.ctx().clone();
        let field = egui::Id::new("catalog_search_input");
        let focused = ctx.memory(|m| m.has_focus(field));
        let open = self.search.panel.is_some();
        let moved = focused && self.search.panel.as_mut().is_some_and(|p| p.navigate(&ctx));
        let popup = ui.visuals().extreme_bg_color;
        let border = ui.visuals().text_color().gamma_multiply(0.16);
        // Reserve the background before laying out the editable text so the
        // glass follows the real field bounds and stays behind the caret.
        let glass = (self.liquid() && !open).then(|| ui.painter().add(egui::Shape::Noop));
        let bar = Frame::new()
            .fill(if open {
                popup
            } else if glass.is_some() {
                Color32::TRANSPARENT
            } else {
                home::panel(ui.visuals().faint_bg_color, immersive, home::TOP)
            })
            .stroke(Stroke::new(
                1_f32,
                if open { border } else { Color32::TRANSPARENT },
            ))
            .corner_radius(if open {
                corners(10, 0)
            } else if glass.is_some() {
                corners(10, 10)
            } else {
                corners(18, 18)
            })
            .inner_margin(Margin::symmetric(9, if self.liquid_v2() { 5 } else { 2 }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let submit = tool(ui, "Search", false, self.desktop_accent());
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(field)
                            .frame(false)
                            .desired_width(width - 99.)
                            .hint_text(if self.library.performance.monitor && width < 405. {
                                "Search"
                            } else {
                                "Search songs, albums, artists, playlists"
                            }),
                    );
                    let (rect, clear) = ui.allocate_exact_size(Vec2::splat(30.), Sense::click());
                    if !self.query.is_empty() {
                        if clear.hovered() {
                            ui.painter().circle_filled(
                                rect.center(),
                                13.,
                                ui.visuals().widgets.hovered.bg_fill,
                            );
                        }
                        for x in [-4.5, 4.5] {
                            let d = vec2(x, 4.5);
                            ui.painter().line_segment(
                                [rect.center() - d, rect.center() + d],
                                Stroke::new(1.5_f32, ui.visuals().text_color()),
                            );
                        }
                        clear
                            .clone()
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Hapus pencarian");
                    }
                    (edit, submit, clear.clicked())
                })
                .inner
            });
        if let Some(index) = glass {
            let surface = if self.liquid_v2() {
                self.library.glass_theme.finish().panel(
                    bar.response.rect,
                    21,
                    Color32::from_rgb(44, 52, 68),
                )
            } else {
                liquid::control_surface(bar.response.rect, false)
            };
            ui.painter().set(index, surface);
        }
        let (edit, submit, clear) = bar.inner;
        let request_focus = std::mem::take(&mut self.focus_search);
        if clear {
            self.query.clear();
            self.search.close();
            edit.request_focus();
        }
        if request_focus || (submit && self.query.trim().is_empty()) {
            edit.request_focus();
        }
        let q = self.query.trim();
        let enter = edit.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if enter && q.is_empty() {
            if let Some(row) = self
                .search
                .panel
                .as_ref()
                .filter(|panel| panel.query.is_empty())
                .and_then(|panel| panel.selected.map(|index| panel.rows[index].clone()))
            {
                self.search.close();
                self.choose_preview(&ctx, row);
                return;
            }
        }
        if (submit || enter) && !q.is_empty() {
            let selected = self
                .search
                .panel
                .as_ref()
                .filter(|p| enter && q == p.query)
                .and_then(|p| p.selected.map(|i| p.rows[i].clone()));
            let row = selected.unwrap_or_else(|| Row::Phrase(q.chars().take(200).collect()));
            self.search.close();
            edit.surrender_focus();
            self.choose_preview(&ctx, row);
            return;
        }
        if (q.is_empty() && self.library.search_history.is_empty())
            || (!q.is_empty() && !previewable(q))
            || ctx.input(|i| {
                !i.focused || i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Tab)
            })
        {
            self.search.close();
            return;
        }
        let q = q.chars().take(200).collect::<String>();
        if self.search.panel.as_ref().is_some_and(|p| {
            p.query != q || p.region != self.library.region || p.offline != self.library.offline
        }) {
            self.search.close();
        }
        if self.search.panel.is_none()
            && (edit.has_focus() || request_focus || edit.clicked() || clear)
        {
            self.search.panel = Some(Panel::new(self, &q));
            ctx.request_repaint();
        }
        let Some(mut panel) = self.search.panel.take() else {
            return;
        };
        if edit.changed() {
            panel.selected = None;
        }
        let mut workers = std::mem::take(&mut self.search.workers);
        panel.poll(self, &ctx, &mut workers);
        self.search.workers = workers;
        let field_rect = bar.response.rect;
        let top = field_rect.left_bottom() - vec2(0., 1.);
        let height = (ctx.available_rect().bottom() - top.y - 18.).clamp(96., 600.);
        let frame = Frame::popup(ui.style())
            .fill(popup)
            .stroke(Stroke::new(1_f32, border))
            .corner_radius(corners(0, 10))
            .inner_margin(Margin::symmetric(5, 5));
        let mut action = None;
        let mut remove = None;
        let mut clear_history = false;
        let history = panel.query.is_empty();
        let was_menu = panel.menu;
        panel.menu = false;
        let overlay = egui::Area::new(field.with("preview"))
            .order(egui::Order::Foreground)
            .fixed_pos(top)
            .constrain(false)
            .default_width(field_rect.width())
            .fade_in(false)
            .show(&ctx, |ui| {
                if self.liquid_v2() {
                    liquid_v2::style(ui, self.desktop_accent());
                } else if self.liquid() {
                    liquid::style(ui);
                }
                frame.show(ui, |ui| {
                    ui.set_width(field_rect.width() - frame.total_margin().sum().x);
                    ui.set_max_height(height);
                    ui.spacing_mut().item_spacing.y = 0.;
                    if history {
                        ui.horizontal(|ui| {
                            ui.add_space(8.);
                            let title = if ui.available_width() < 235. {
                                "Riwayat"
                            } else {
                                "Riwayat pencarian"
                            };
                            ui.label(RichText::new(title).strong().size(14.));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                clear_history = ui.small_button("Hapus semua").clicked();
                            });
                        });
                        ui.add_space(5.);
                    }
                    let mut scroll = ScrollArea::vertical()
                        .max_height(ui.available_height().min(height))
                        .auto_shrink([false, true]);
                    if std::mem::take(&mut panel.reset_scroll) {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    scroll.show(ui, |ui| {
                        for (index, row) in panel.rows.iter().enumerate() {
                            let selected = panel.selected == Some(index);
                            let response = if history {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.;
                                    let width = (ui.available_width() - 36.).max(1.);
                                    let response = self.preview_row(ui, row, selected, width, true);
                                    let delete = ui
                                        .add_sized(
                                            vec2(36., 41.),
                                            egui::Button::new("×").frame(false),
                                        )
                                        .on_hover_text("Hapus dari riwayat");
                                    if delete.clicked() {
                                        remove = Some(index);
                                    }
                                    response
                                })
                                .inner
                            } else {
                                self.preview_row(ui, row, selected, ui.available_width(), false)
                            };
                            if moved && selected {
                                response.scroll_to_me(None);
                            }
                            panel.menu |= response.context_menu_opened();
                            if response.clicked() {
                                action = Some(row.clone());
                            }
                        }
                        if !matches!(panel.stage, Stage::Done) {
                            ui.add_space(3.);
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 2.),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                r,
                                1.,
                                self.desktop_accent().gamma_multiply(0.6),
                            );
                        }
                    });
                })
            });
        if clear_history || remove.is_some() {
            if let Some(index) = remove {
                self.library.search_history.remove(index);
            } else {
                self.library.search_history.clear();
            }
            self.request_library_save();
            edit.request_focus();
            ctx.request_repaint();
            return;
        }
        if let Some(row) = action {
            edit.surrender_focus();
            self.choose_preview(&ctx, row);
            ctx.request_repaint();
            return;
        }
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    !field_rect.contains(pos) && !overlay.response.rect.contains(pos)
                })
        });
        if (outside && !panel.menu && !was_menu) || (was_menu && !panel.menu && !edit.has_focus()) {
            edit.surrender_focus();
            ctx.request_repaint();
        } else {
            self.search.panel = Some(panel);
        }
    }

    fn preview_row(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        selected: bool,
        width: f32,
        history: bool,
    ) -> egui::Response {
        let phrase = matches!(row, Row::Phrase(_));
        let (slot, r) = ui.allocate_space(vec2(width, if phrase { 41. } else { 53. }));
        let response = ui
            .interact(r, slot, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if !ui.is_rect_visible(r) {
            return response;
        }
        if selected || response.hovered() {
            let fill = if selected {
                ui.visuals()
                    .extreme_bg_color
                    .lerp_to_gamma(self.desktop_accent(), 0.23)
            } else {
                ui.visuals().faint_bg_color
            };
            ui.painter().rect_filled(r, 6., fill);
        }
        let weak = ui.visuals().weak_text_color();
        let text = ui.visuals().text_color();
        let thumb = Rect::from_center_size(r.left_center() + vec2(24., 0.), Vec2::splat(38.));
        let info = Rect::from_min_max(r.min + vec2(53., 5.), r.max - vec2(10., 0.));
        match row {
            Row::Phrase(q) => {
                icon(
                    ui,
                    thumb.translate(vec2(-4., 0.)),
                    if history { "History" } else { "Search" },
                    weak,
                );
                let rect = Rect::from_min_max(r.min + vec2(49., 11.), r.max - vec2(8., 0.));
                line(ui, rect, q, 15., text);
            }
            Row::Online(item) => {
                self.art(
                    ui,
                    thumb,
                    Some(Key::Remote(item.image.clone())),
                    &item.title,
                );
                let kind = if item.kind == Kind::Video {
                    "Video"
                } else {
                    "Lagu"
                };
                let by = item
                    .subtitle
                    .strip_prefix("Song • ")
                    .or_else(|| item.subtitle.strip_prefix("Video • "))
                    .unwrap_or(&item.subtitle);
                let detail = if by.is_empty() {
                    kind.into()
                } else {
                    format!("{kind} · {by}")
                };
                summary(ui, info, &item.title, &detail);
                self.song_menu(&response, SongRow::Catalog(item));
            }
            Row::Local(id) => {
                let t = &self.library.tracks[*id];
                let detail = format!(
                    "{} · {}",
                    if stream::id_ref(&t.path).is_some() {
                        "Koleksi"
                    } else {
                        "Lokal"
                    },
                    t.artist
                );
                summary(ui, info, &t.title, &detail);
                let (cover, title) = (stream::cover(&t.path), t.title.clone());
                self.art(ui, thumb, Some(cover), &title);
                self.song_menu(&response, SongRow::Library(*id));
            }
        }
        response
    }
}

#[cfg(test)]
#[path = "live_search_tests.rs"]
mod tests;
