//! Session-only navigation shortcuts. The local library contains local playlists only.
use super::*;
use egui::{pos2, vec2, Rect, Ui};
use playlist_folders::{Row, Rows};

struct Shortcut {
    route: Request,
    cover: String,
}

#[derive(Default)]
pub(super) struct Lists {
    entries: Vec<Shortcut>,
    rows: Rows,
    attempted: bool,
    loading: Option<mpsc::Receiver<metadata_cache::Reply>>,
    failed: bool,
}

impl Lists {
    // Both the rail and Library render the same virtual list. Switching
    // account or going offline never leaves a remote row in the local view.
    pub(super) fn prepare(&mut self, library: &Library, signed_in: bool) -> (usize, usize) {
        let remote = if signed_in && !library.offline {
            self.entries.len()
        } else {
            0
        };
        let entries = &self.entries[..remote];
        let count = self.rows.prepare(
            &library.playlist_folders,
            library.playlists.len(),
            entries.iter().map(|entry| match &entry.route {
                Request::Browse(id, _) => id.as_str(),
                _ => "",
            }),
        );
        (count, remote)
    }

    pub(super) fn row(&self, index: usize) -> Row {
        self.rows.row(index)
    }

    pub(super) fn route(&self, index: usize) -> Option<&Request> {
        self.entries.get(index).map(|e| &e.route)
    }

    pub(super) fn browse_id(&self, index: usize) -> Option<&str> {
        match self.route(index)? {
            Request::Browse(id, _) => Some(id),
            _ => None,
        }
    }

    pub(super) fn replace(&mut self, rows: &[Item]) {
        self.rows = Rows::default();
        let mut seen = std::collections::HashSet::new();
        self.entries = rows
            .iter()
            .filter(|t| t.kind == Kind::Playlist && !t.id.is_empty() && seen.insert(t.id.as_str()))
            .map(|t| Shortcut {
                route: Request::Browse(t.id.clone(), t.title.clone()),
                cover: t.image.clone(),
            })
            .collect();
        self.attempted = true;
        self.failed = false;
        self.loading = None;
    }
}

fn selected(selected: Option<&Request>, item: &Request) -> bool {
    match (selected, item) {
        (Some(Request::Browse(a, _)), Request::Browse(b, _)) => a == b,
        (Some(Request::Likes), Request::Browse(id, _)) => id == "VLLM",
        _ => false,
    }
}

// Draw both views from the existing catalog texture. No separate image
// download or decoded bitmap is needed for the background.
fn playlist_art(
    ui: &Ui,
    r: Rect,
    name: &str,
    texture: Option<&egui::TextureHandle>,
    accent: Color32,
) {
    let thumb = Rect::from_center_size(r.left_center() + vec2(18., 0.), Vec2::splat(28.));
    let p = ui.painter();
    if let Some(texture) = texture {
        let fraction = (r.height() / r.width().max(1.)).min(1.);
        egui::Image::new(texture)
            .uv(Rect::from_center_size(pos2(0.5, 0.5), vec2(1., fraction)))
            .corner_radius(7)
            .tint(Color32::from_white_alpha(48))
            .paint_at(ui, r);
        egui::Image::new(texture)
            .corner_radius(5)
            .paint_at(ui, thumb);
    } else {
        interface::fallback(ui, thumb, name, accent);
    }
    let c = thumb.right_bottom() - vec2(3., 3.);
    let badge = Rect::from_center_size(c, vec2(12., 9.));
    p.rect_filled(badge.expand(1.), 3., Color32::from_black_alpha(160));
    p.rect_filled(badge, 3., Color32::from_rgb(224, 45, 65));
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(-1.5, -2.5), c + vec2(2.5, 0.), c + vec2(-1.5, 2.5)],
        Color32::WHITE,
        Stroke::NONE,
    ));
}

impl App {
    pub(super) fn poll_sidebar_playlists(&mut self, ctx: &egui::Context) {
        if self.library.offline || self.web_login.is_some() {
            return;
        }
        let lists = &mut self.youtube_lists;
        if let Some(rx) = &lists.loading {
            match rx.try_recv() {
                Ok(Ok(rows)) => lists.replace(&rows),
                Err(mpsc::TryRecvError::Empty) => return,
                _ => {
                    lists.loading = None;
                    lists.failed = true;
                }
            }
            return;
        }
        // A fresh login already opens MyLists. A restored web session starts on
        // Home, so obtain its index once without replacing the current page.
        if lists.attempted || self.route == Some(Request::MyLists) {
            return;
        }
        if !web::active() {
            return;
        }
        lists.attempted = true;
        let (tx, rx) = mpsc::channel();
        lists.loading = Some(rx);
        let region = self.library.region.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ =
                tx.send(music::fetch(&Request::MyLists, &region, String::new()).map(Into::into));
            ctx.request_repaint();
        });
    }

    pub(super) fn show_youtube_lists(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.youtube_lists.loading.take() {
            // Reuse the in-flight startup request if the user opens the index.
            self.open_page(Page::Catalog);
            self.route = Some(Request::MyLists);
            self.pending = Some(rx);
            self.youtube_lists.attempted = false;
            if self.saving {
                self.status.clear();
            }
        } else {
            self.go(ctx, Request::MyLists);
        }
    }

    pub(super) fn playlist_cover(&self, index: usize) -> Option<art::Key> {
        if let Some(list) = self.library.playlists.get(index) {
            let track = self.library.tracks.get(*list.tracks.first()?)?;
            Some(stream::cover(&track.path))
        } else {
            let url = &self
                .youtube_lists
                .entries
                .get(index - self.library.playlists.len())?
                .cover;
            (!url.is_empty()).then(|| art::Key::Private(url.clone()))
        }
    }

    pub(super) fn playlist_rows(&mut self, ui: &mut Ui, signed_in: bool) -> Option<Request> {
        let local = self.library.playlists.len();
        let online = signed_in && !self.library.offline;
        let (count, remote) = self.youtube_lists.prepare(&self.library, signed_in);
        let loading = self.youtube_lists.loading.is_some()
            || (self.route == Some(Request::MyLists) && self.pending.is_some());
        let status = online && remote == 0 && (loading || self.youtube_lists.failed);
        let glass = self.liquid();
        let height = if glass || remote > 0 { 34. } else { 30. };
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .id_salt("nav-playlists")
            .min_scrolled_height(height)
            .max_height((ui.available_height() - if glass { 177. } else { 150. }).max(height))
            .auto_shrink([false, true])
            .show_rows(ui, height, count + usize::from(status), |ui, range| {
                for row in range {
                    if row == count {
                        if loading {
                            ui.weak("Memuat playlist…");
                        } else if ui.small_button("Coba lagi · YouTube").clicked() {
                            self.show_youtube_lists(ui.ctx());
                        }
                        continue;
                    }
                    let (i, parent) = match self.youtube_lists.row(row) {
                        Row::Folder(index, n) => {
                            let (_, r) = ui.allocate_space(vec2(ui.available_width(), height));
                            if ui.is_rect_visible(r) {
                                self.folder_row(ui, r, index, n);
                            }
                            continue;
                        }
                        Row::Playlist(i, parent) => (i, parent),
                    };
                    let (name, active) = if i < local {
                        (
                            self.library.playlists[i].name.as_str(),
                            self.page == Page::Playlist(i),
                        )
                    } else {
                        let item = &self.youtube_lists.entries[i - local].route;
                        let name = match item {
                            Request::Browse(_, name) => name.as_str(),
                            _ => continue,
                        };
                        (name, selected(self.route.as_ref(), item))
                    };
                    let (_, mut r) = ui.allocate_space(vec2(ui.available_width(), height));
                    if parent.is_some() {
                        r.min.x += 14.;
                    }
                    let key = if i < local {
                        ui.id().with(("local-playlist", i))
                    } else {
                        ui.id()
                            .with(("youtube-playlist", self.youtube_lists.browse_id(i - local)))
                    };
                    let response = ui.interact(r, key, Sense::click());
                    let painter = ui.painter();
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    if active || response.hovered() {
                        let fill = if active {
                            ui.visuals().widgets.hovered.bg_fill
                        } else {
                            ui.visuals().faint_bg_color
                        };
                        painter.rect_filled(r, 7., fill);
                    } else if !glass && i >= local {
                        painter.rect_filled(r, 7., ui.visuals().panel_fill.gamma_multiply(0.76));
                    }
                    let x = if glass {
                        let key = self.playlist_cover(i);
                        let thumb = Rect::from_center_size(
                            r.left_center() + vec2(21., 0.),
                            Vec2::splat(30.),
                        );
                        if let Some(cover) = key.and_then(|k| self.art.get(k, ui.ctx(), 30.)) {
                            egui::Image::new(&cover)
                                .corner_radius(5)
                                .paint_at(ui, thumb);
                        } else {
                            interface::fallback(ui, thumb, name, self.desktop_accent());
                        }
                        46.
                    } else if i >= local {
                        let url = &self.youtube_lists.entries[i - local].cover;
                        let texture = if url.is_empty() {
                            None
                        } else {
                            // The same square texture spans the row behind the 28pt icon.
                            self.art
                                .get(art::Key::Private(url.clone()), ui.ctx(), r.width())
                        };
                        playlist_art(ui, r, name, texture.as_ref(), self.desktop_accent());
                        if active {
                            painter.rect_stroke(
                                r,
                                7.,
                                Stroke::new(1_f32, self.desktop_accent()),
                                egui::StrokeKind::Inside,
                            );
                        }
                        42.
                    } else {
                        9.
                    };
                    interface::line(
                        ui,
                        Rect::from_min_max(
                            pos2(r.left() + x, r.center().y - 9.),
                            r.max - vec2(6., 0.),
                        ),
                        name,
                        15.,
                        ui.visuals().text_color(),
                    );
                    let origin = if i < local { "Lokal" } else { "YouTube" };
                    let response = response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{origin} · {name}\nKlik kanan untuk memilih folder"
                        ));
                    self.playlist_folder_menu(&response, i, parent);
                    if response.clicked() {
                        if i < local {
                            self.open_page(Page::Playlist(i));
                        } else {
                            clicked = Some(self.youtube_lists.entries[i - local].route.clone());
                        }
                        break;
                    }
                }
            });
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routes(lists: &Lists) -> Vec<Request> {
        lists
            .entries
            .iter()
            .map(|entry| entry.route.clone())
            .collect()
    }

    #[test]
    fn sidebar_tracks_cover_changes_and_keeps_duplicates_out() {
        let mut lists = Lists::default();
        let mut item = playlist("VLPLabc", "Asa");
        item.image = "cover-1".into();
        lists.replace(&[playlist("VLLM", "Liked Music"), item.clone(), item.clone()]);
        assert_eq!(lists.entries.len(), 2);
        assert!(lists.entries[0].cover.is_empty());
        assert_eq!(lists.entries[1].cover, "cover-1");
        item.image = "cover-2".into();
        lists.replace(&[item]);
        assert_eq!(lists.entries[0].cover, "cover-2");
    }

    #[test]
    fn cover_and_row_background_share_one_texture_and_missing_art_uses_vinyl() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "playlist test",
            egui::ColorImage::new([48, 48], Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        let row = Rect::from_min_size(pos2(14., 30.), vec2(180., 34.));
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                playlist_art(ui, row, "Asa", Some(&texture), Color32::WHITE);
                playlist_art(
                    ui,
                    row.translate(vec2(0., 40.)),
                    "Liked Music",
                    None,
                    Color32::WHITE,
                );
            });
        });
        let images: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(rect) if rect.fill_texture_id() == texture.id() => Some(rect),
                _ => None,
            })
            .collect();
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].rect, row);
        assert!(images[0].fill.a() < 64);
        assert_eq!(images[1].rect.size(), Vec2::splat(28.));
        assert_eq!(images[1].fill, Color32::WHITE);
        assert!(out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Circle(c) if c.center.y>row.bottom())));
    }

    fn playlist(id: &str, title: &str) -> Item {
        Item {
            id: id.into(),
            title: title.into(),
            kind: Kind::Playlist,
            subtitle: String::new(),
            image: String::new(),
            shelf: String::new(),
        }
    }

    fn app() -> App {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.first = false;
        app
    }

    #[test]
    fn web_playlists_keep_order_and_deduplicate_by_id() {
        let mut data = Lists::default();
        let mut song = playlist("abcdefghijk", "Song");
        song.kind = Kind::Song;
        let rows = [
            playlist("VLLM", "Liked Music"),
            playlist("VLPLabc", "Asa"),
            song,
            playlist("VLPLabc", "Asa"),
            playlist("VLPLdef", "Asa"),
        ];
        data.replace(&rows);
        assert_eq!(
            routes(&data),
            vec![
                Request::Browse("VLLM".into(), "Liked Music".into()),
                Request::Browse("VLPLabc".into(), "Asa".into()),
                Request::Browse("VLPLdef".into(), "Asa".into())
            ]
        );
        assert!(selected(Some(&Request::Likes), &data.entries[0].route));
        data.replace(&[]);
        assert!(data.entries.is_empty());
    }

    #[test]
    fn restored_session_does_not_overwrite_home_or_local_playlists() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.results = [playlist("VLhome", "Public")].into();
        app.route = Some(Request::Home);
        app.library.playlists.push(Playlist {
            name: "Asa".into(),
            tracks: vec![],
        });
        let before = serde_json::to_string(&app.library).unwrap();
        let (tx, rx) = mpsc::channel();
        app.youtube_lists.loading = Some(rx);
        tx.send(Ok(vec![playlist("VLPLabc", "Asa")].into()))
            .unwrap();
        app.poll_sidebar_playlists(&ctx);
        assert_eq!(app.results[0].title, "Public");
        assert!(app.route == Some(Request::Home));
        assert_eq!(app.youtube_lists.entries.len(), 1);
        app.open_page(Page::Library);
        assert_eq!(app.youtube_lists.entries.len(), 1);
        assert_eq!(serde_json::to_string(&app.library).unwrap(), before);
        app.clear_online_session();
        assert!(app.youtube_lists.entries.is_empty());
        assert_eq!(app.library.playlists[0].name, "Asa");
    }

    #[test]
    fn opening_index_while_loading_shares_the_request_and_refresh_replaces_the_list() {
        let ctx = egui::Context::default();
        let mut app = app();
        let (tx, rx) = mpsc::channel();
        app.youtube_lists.loading = Some(rx);
        app.show_youtube_lists(&ctx);
        assert!(app.youtube_lists.loading.is_none() && app.pending.is_some());
        tx.send(Ok(vec![playlist("VLPLabc", "Asa")].into()))
            .unwrap();
        app.poll(&ctx);
        assert_eq!(app.results[0].title, "Asa");
        assert_eq!(
            app.youtube_lists.entries[0].route,
            Request::Browse("VLPLabc".into(), "Asa".into())
        );
        let (tx, rx) = mpsc::channel();
        app.pending = Some(rx);
        tx.send(Ok(vec![playlist("VLPLxyz", "Baru")].into()))
            .unwrap();
        app.poll(&ctx);
        assert_eq!(
            routes(&app.youtube_lists),
            vec![Request::Browse("VLPLxyz".into(), "Baru".into())]
        );
    }

    #[test]
    fn sidebar_clicks_distinguish_local_and_youtube_with_the_same_name() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.theme(&ctx);
        app.library.playlists.push(Playlist {
            name: "Asa".into(),
            tracks: vec![],
        });
        app.youtube_lists.replace(&[playlist("VLPLabc", "Asa")]);
        let draw = |app: &mut App, events| {
            let mut clicked = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        clicked = app.playlist_rows(ui, true);
                    });
                },
            );
            clicked
        };
        draw(&mut app, vec![]);
        let click = |app: &mut App, y| {
            let pos = pos2(55., y);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)])
        };
        assert_eq!(
            click(&mut app, 61.),
            Some(Request::Browse("VLPLabc".into(), "Asa".into()))
        );
        assert_eq!(click(&mut app, 22.), None);
        assert!(app.page == Page::Playlist(0));
    }

    #[test]
    fn sidebar_rows_fit_between_the_text_field_and_footer() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.theme(&ctx);
        app.youtube_lists
            .replace(&[playlist("VLLM", "Liked Music"), playlist("VLPLabc", "Asa")]);
        for height in [640., 750., 800.] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., height))),
                    ..Default::default()
                },
                |ctx| app.sidebar(ctx, false, true),
            );
            let bounds = |label: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {height}"))
            };
            let (liked, clip) = bounds("Liked Music");
            let (import, _) = bounds("+  Import folder");
            assert!(
                clip.contains_rect(liked) && clip.bottom() <= import.top(),
                "{height} {clip:?} {liked:?} {import:?}"
            );
            if height >= 750. {
                assert!(clip.contains_rect(bounds("Asa").0));
            }
        }
    }
}
