//! Folders organize shortcuts only. Playlist contents and the online catalog
//! remain authoritative, including when signed out or refreshing a session.
use super::*;
use egui::{pos2, vec2, Rect, Response, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
struct Folder {
    name: String,
    collapsed: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Folders {
    groups: Vec<Folder>,
    local: BTreeMap<usize, usize>,
    youtube: BTreeMap<String, usize>,
    #[serde(skip)]
    revision: u64,
}

enum Target {
    Local(usize),
    YouTube(String),
}

impl Folders {
    pub(crate) fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    // Playlist indices are the same ones used by Page::Playlist. Removing
    // a playlist shifts all subsequent indices, even with duplicate names.
    pub(super) fn remove_local(&mut self, index: usize) {
        self.local.remove(&index);
        for (id, group) in self.local.split_off(&index) {
            self.local.insert(id - 1, group);
        }
        self.revision += 1;
    }

    fn remove_folder(&mut self, index: usize) {
        self.groups.remove(index);
        let shift = |group: &mut usize| {
            if *group == index {
                return false;
            }
            if *group > index {
                *group -= 1;
            }
            true
        };
        self.local.retain(|_, group| shift(group));
        self.youtube.retain(|_, group| shift(group));
        self.revision += 1;
    }

    fn assign(&mut self, item: Target, to: Option<usize>) {
        match (item, to) {
            (Target::Local(id), Some(group)) => {
                self.local.insert(id, group);
            }
            (Target::Local(id), None) => {
                self.local.remove(&id);
            }
            (Target::YouTube(id), Some(group)) => {
                self.youtube.insert(id, group);
            }
            (Target::YouTube(id), None) => {
                self.youtube.remove(&id);
            }
        }
        self.revision += 1;
    }

    fn name_available(&self, name: &str, except: Option<usize>) -> bool {
        let name = name.trim().to_lowercase();
        !name.is_empty()
            && !self
                .groups
                .iter()
                .enumerate()
                .any(|(index, group)| Some(index) != except && group.name.to_lowercase() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    Folder(usize, usize),
    Playlist(usize, Option<usize>),
}

/// Materialize indices only on membership or catalog changes. Keep the
/// original zero-allocation path when there are no folders.
#[derive(Default)]
pub(super) struct Rows {
    key: Option<(u64, usize, usize)>,
    rows: Vec<Row>,
}

impl Rows {
    pub(super) fn prepare<'a>(
        &mut self,
        folders: &Folders,
        local: usize,
        online: impl ExactSizeIterator<Item = &'a str>,
    ) -> usize {
        if folders.is_empty() {
            if self.key.is_some() {
                *self = Self::default();
            }
            return local + online.len();
        }
        let key = (folders.revision, local, online.len());
        if self.key != Some(key) {
            let root = folders.groups.len();
            let mut buckets = vec![Vec::new(); root + 1];
            let local_groups = (0..local).map(|i| folders.local.get(&i));
            let online_groups = online.map(|id| folders.youtube.get(id));
            for (i, group) in local_groups.chain(online_groups).enumerate() {
                buckets[group.copied().unwrap_or(root).min(root)].push(i);
            }
            self.rows.clear();
            for (i, members) in buckets.into_iter().enumerate() {
                if let Some(folder) = folders.groups.get(i) {
                    self.rows.push(Row::Folder(i, members.len()));
                    if folder.collapsed {
                        continue;
                    }
                }
                let parent = (i != root).then_some(i);
                self.rows
                    .extend(members.into_iter().map(|id| Row::Playlist(id, parent)));
            }
            self.key = Some(key);
        }
        self.rows.len()
    }

    pub(super) fn row(&self, i: usize) -> Row {
        self.rows.get(i).copied().unwrap_or(Row::Playlist(i, None))
    }
}

#[derive(Default)]
pub(super) struct State {
    dialog: Option<Dialog>,
}

enum Edit {
    Create(Option<Target>),
    Rename(usize),
    Delete(usize),
}
struct Dialog {
    edit: Edit,
    name: String,
    focus: bool,
}

impl App {
    fn edit_folder(&mut self, edit: Edit) {
        let name = match edit {
            Edit::Create(_) => String::new(),
            Edit::Rename(i) | Edit::Delete(i) => {
                self.library.playlist_folders.groups[i].name.clone()
            }
        };
        self.playlist_folders_ui.dialog = Some(Dialog {
            edit,
            name,
            focus: true,
        });
    }

    pub(super) fn folder_button(&mut self, ui: &mut Ui) {
        let (r, response) = ui.allocate_exact_size(vec2(22., 20.), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Folder baru")
        });
        if response.hovered() {
            ui.painter()
                .rect_filled(r, 6., ui.visuals().widgets.hovered.bg_fill);
        }
        interface::icon(ui, r, "Import folder", self.desktop_accent());
        if response
            .on_hover_text("Buat folder playlist")
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.edit_folder(Edit::Create(None));
        }
    }

    pub(super) fn folder_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.playlist_folders_ui.dialog.take() else {
            return;
        };
        let (title, action) = match dialog.edit {
            Edit::Create(_) => ("Folder playlist baru", "Buat"),
            Edit::Rename(_) => ("Ganti nama folder", "Simpan"),
            Edit::Delete(_) => ("Hapus folder?", "Hapus folder"),
        };
        let mut cancel = false;
        let mut submit = false;
        let mut modal = egui::Modal::new(egui::Id::new("playlist-folder-edit"));
        if self.liquid() {
            modal = modal.frame(
                Frame::popup(&ctx.style())
                    .corner_radius(16)
                    .inner_margin(Margin::same(20))
                    .fill(interface::liquid::SIDE),
            );
        }
        let modal = modal.show(ctx, |ui| {
            if self.liquid_v2() {
                interface::liquid_v2::style(ui, self.desktop_accent());
            } else if self.liquid() {
                interface::liquid::style(ui);
            }
            ui.set_width(340.);
            ui.heading(title);
            ui.add_space(5.);
            let mut valid = true;
            if matches!(dialog.edit, Edit::Delete(_)) {
                ui.label(&dialog.name);
                ui.weak("Semua playlist di dalamnya tetap tersedia di luar folder.");
            } else {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut dialog.name)
                        .desired_width(f32::INFINITY)
                        .char_limit(64)
                        .hint_text("Nama folder"),
                );
                if dialog.focus {
                    input.request_focus();
                    dialog.focus = false;
                }
                let except = if let Edit::Rename(i) = dialog.edit {
                    Some(i)
                } else {
                    None
                };
                valid = self
                    .library
                    .playlist_folders
                    .name_available(&dialog.name, except);
                if !valid && !dialog.name.trim().is_empty() {
                    ui.weak("Nama folder sudah dipakai.");
                }
                submit =
                    valid && input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            ui.add_space(6.);
            ui.horizontal(|ui| {
                submit |= ui.add_enabled(valid, egui::Button::new(action)).clicked();
                cancel = ui.button("Batal").clicked();
            });
        });
        if cancel || modal.should_close() {
            return;
        }
        if !submit {
            self.playlist_folders_ui.dialog = Some(dialog);
            return;
        }
        let folders = &mut self.library.playlist_folders;
        let name = dialog.name.trim().to_owned();
        match dialog.edit {
            Edit::Rename(i) => folders.groups[i].name = name,
            Edit::Delete(i) => folders.remove_folder(i),
            Edit::Create(target) => {
                let index = folders.groups.len();
                folders.groups.push(Folder {
                    name,
                    collapsed: false,
                });
                folders.revision += 1;
                if let Some(item) = target {
                    folders.assign(item, Some(index));
                }
            }
        }
        self.request_library_save();
        ctx.request_repaint();
    }

    pub(super) fn folder_row(&mut self, ui: &Ui, r: Rect, index: usize, count: usize) {
        let folder = &self.library.playlist_folders.groups[index];
        let resp = ui.interact(r, ui.id().with(("playlist-folder", index)), Sense::click());
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, 7., ui.visuals().widgets.hovered.bg_fill);
        }
        let c = r.left_center() + vec2(11., 0.);
        let v = if folder.collapsed {
            vec2(2., 0.)
        } else {
            vec2(0., 2.)
        };
        let u = vec2(-v.y, v.x) * 2.;
        p.add(egui::Shape::line(
            vec![c - v - u, c + v, c - v + u],
            Stroke::new(1.5_f32, ui.visuals().text_color()),
        ));
        interface::icon(
            ui,
            Rect::from_center_size(r.left_center() + vec2(32., 0.), Vec2::splat(20.)),
            "Import folder",
            self.desktop_accent(),
        );
        let n = p.text(
            r.right_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(13.),
            ui.visuals().weak_text_color(),
        );
        let label = Rect::from_min_max(
            r.left_center() + vec2(49., -9.),
            pos2(n.left() - 7., r.bottom()),
        );
        interface::line(ui, label, &folder.name, 15., ui.visuals().text_color());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{} · Klik kanan untuk mengelola", folder.name));
        if resp.clicked() {
            let folders = &mut self.library.playlist_folders;
            folders.groups[index].collapsed = !folders.groups[index].collapsed;
            folders.revision += 1;
            self.request_library_save();
        }
        resp.context_menu(|ui| {
            if ui.button("Ganti nama").clicked() {
                self.edit_folder(Edit::Rename(index));
                ui.close_menu();
            }
            if ui.button("Hapus folder").clicked() {
                self.edit_folder(Edit::Delete(index));
                ui.close_menu();
            }
        });
    }

    pub(super) fn playlist_folder_menu(
        &mut self,
        resp: &Response,
        index: usize,
        parent: Option<usize>,
    ) {
        resp.context_menu(|ui| {
            let target = if index < self.library.playlists.len() {
                Target::Local(index)
            } else {
                let Some(id) = self
                    .youtube_lists
                    .browse_id(index - self.library.playlists.len())
                else {
                    return;
                };
                Target::YouTube(id.to_owned())
            };
            ui.set_width(210.);
            ui.weak("Pindahkan ke folder");
            let mut change = None;
            let groups = &self.library.playlist_folders.groups;
            if !groups.is_empty() {
                egui::ScrollArea::vertical().max_height(240.).show_rows(
                    ui,
                    29.,
                    groups.len(),
                    |ui, range| {
                        for i in range {
                            let item = egui::Button::new(&groups[i].name)
                                .truncate()
                                .selected(parent == Some(i));
                            if ui
                                .add_sized([ui.available_width(), 29.], item)
                                .on_hover_text(&groups[i].name)
                                .clicked()
                            {
                                change = Some(Some(i));
                            }
                        }
                    },
                );
            }
            if parent.is_some() && ui.button("Keluarkan dari folder").clicked() {
                change = Some(None);
            }
            if ui.button("Folder baru…").clicked() {
                self.edit_folder(Edit::Create(Some(target)));
                ui.close_menu();
            } else if let Some(to) = change {
                self.library.playlist_folders.assign(target, to);
                self.request_library_save();
                ui.close_menu();
            }
        });
    }

    pub(super) fn library_folder_rows(&mut self, ui: &mut Ui, signed_in: bool) {
        let local = self.library.playlists.len();
        let (count, _) = self.youtube_lists.prepare(&self.library, signed_in);
        if count == 0 {
            ui.weak("Create a playlist in the sidebar, then use More on a song to add it.");
        }
        interface::virtual_lists::vertical(ui, count, 37., |ui, i, _, r| {
            let (index, parent) = match self.youtube_lists.row(i) {
                Row::Folder(folder, n) => {
                    self.folder_row(ui, r, folder, n);
                    return;
                }
                Row::Playlist(index, parent) => (index, parent),
            };
            let (title, detail, key) = if let Some(list) = self.library.playlists.get(index) {
                (
                    list.name.clone(),
                    format!("{} lagu", list.tracks.len()),
                    ui.id().with(("library-playlist", index)),
                )
            } else if let Some(Request::Browse(id, title)) = self.youtube_lists.route(index - local)
            {
                (
                    title.clone(),
                    "YouTube".to_owned(),
                    ui.id().with(("library-online", id)),
                )
            } else {
                return;
            };
            let response = ui.interact(r, key, Sense::click());
            if response.hovered() {
                ui.painter()
                    .rect_filled(r, 7., ui.visuals().widgets.hovered.bg_fill);
            }
            let x = if parent.is_some() { 49. } else { 12. };
            let thumb =
                Rect::from_center_size(r.left_center() + vec2(x + 15., 0.), Vec2::splat(30.));
            self.art(ui, thumb, self.playlist_cover(index), &title);
            let detail_rect = ui.painter().text(
                r.right_center() - vec2(8., 0.),
                Align2::RIGHT_CENTER,
                detail,
                FontId::proportional(14.),
                ui.visuals().text_color().gamma_multiply(0.8),
            );
            interface::line(
                ui,
                Rect::from_min_max(
                    r.left_center() + vec2(x + 41., -9.),
                    pos2(detail_rect.left() - 12., r.bottom()),
                ),
                &title,
                16.,
                ui.visuals().text_color(),
            );
            let response = response
                .on_hover_text(format!("{title}\nKlik kanan untuk memilih folder"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            self.playlist_folder_menu(&response, index, parent);
            if response.clicked() {
                if index < local {
                    self.open_page(Page::Playlist(index));
                } else if let Some(route) = self.youtube_lists.route(index - local).cloned() {
                    self.go(ui.ctx(), route);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Folders {
        let mut f = Folders::default();
        f.groups.push(Folder {
            name: "Road".into(),
            collapsed: false,
        });
        f.groups.push(Folder {
            name: "Work".into(),
            collapsed: true,
        });
        f.assign(Target::Local(1), Some(0));
        f.assign(Target::Local(2), Some(1));
        f.assign(Target::YouTube("VLabc".into()), Some(0));
        f
    }

    #[test]
    fn legacy_and_persistent_folders_keep_membership_and_visibility() {
        let mut lib: Library = serde_json::from_str("{}").unwrap();
        assert!(lib.playlist_folders.is_empty());
        lib.playlist_folders = example();
        let saved = serde_json::to_vec(&lib).unwrap();
        let loaded: Library = serde_json::from_slice(&saved).unwrap();
        let f = loaded.playlist_folders;
        assert!(!f.name_available(" ROAD ", None));
        assert!(!f.name_available("  ", None));
        assert!(f.name_available("road", Some(0)));
        let mut rows = Rows::default();
        assert_eq!(rows.prepare(&f, 3, ["VLdef", "VLabc"].into_iter()), 6);
        assert_eq!(
            rows.rows,
            [
                Row::Folder(0, 2),
                Row::Playlist(1, Some(0)),
                Row::Playlist(4, Some(0)),
                Row::Folder(1, 1),
                Row::Playlist(0, None),
                Row::Playlist(3, None)
            ]
        );
        // Offline or logged out hides online shortcuts without losing them.
        assert_eq!(rows.prepare(&f, 3, std::iter::empty()), 4);
        assert_eq!(rows.row(0), Row::Folder(0, 1));
        rows.prepare(&f, 3, ["VLabc", "VLdef"].into_iter());
        assert_eq!(rows.row(2), Row::Playlist(3, Some(0)));
    }

    #[test]
    fn deleting_a_playlist_or_folder_never_reassigns_its_neighbors() {
        let mut f = example();
        f.remove_local(0);
        assert_eq!(f.local, BTreeMap::from([(0, 0), (1, 1)]));
        f.remove_local(0);
        assert_eq!(f.local, BTreeMap::from([(0, 1)]));
        f.assign(Target::YouTube("VLdef".into()), Some(1));
        f.remove_folder(0);
        assert_eq!(f.local, BTreeMap::from([(0, 0)]));
        assert_eq!(f.youtube, BTreeMap::from([("VLdef".to_owned(), 0)]));
        f.assign(Target::YouTube("VLdef".into()), None);
        assert!(f.youtube.is_empty());
        f.remove_folder(0);
        let mut rows = Rows::default();
        assert_eq!(rows.prepare(&f, 10000, std::iter::empty()), 10000);
        assert!(rows.rows.is_empty());
        assert_eq!(rows.row(9999), Row::Playlist(9999, None));
    }

    #[test]
    fn library_and_sidebar_share_folders_without_copying_online_playlists() {
        let mut lib = Library::default();
        lib.playlist_folders = example();
        for title in ["A", "B"] {
            lib.playlists.push(Playlist {
                name: title.into(),
                tracks: vec![],
            });
        }
        let mut app = App::from_library(lib, false, String::new());
        app.youtube_lists.replace(&[Item {
            id: "VLabc".into(),
            title: "A".into(),
            kind: Kind::Playlist,
            subtitle: String::new(),
            image: String::new(),
            shelf: String::new(),
        }]);
        let ctx = egui::Context::default();
        let visible = |app: &mut App, signed_in: bool| {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.library_folder_rows(ui, signed_in);
                });
            });
            frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "YouTube"))
        };
        assert!(visible(&mut app, true));
        assert_eq!(app.youtube_lists.row(0), Row::Folder(0, 2));
        assert!(!visible(&mut app, false));
        assert_eq!(app.youtube_lists.row(0), Row::Folder(0, 1));
        app.library.offline = true;
        assert!(!visible(&mut app, true));
        app.library.offline = false;
        assert!(visible(&mut app, true));
        assert_eq!(app.library.playlists.len(), 2);
    }

    #[test]
    fn sidebar_folder_click_collapses_and_catalog_refresh_preserves_identity() {
        let mut lib = Library::default();
        lib.playlist_folders = example();
        let mut app = App::from_library(lib, false, String::new());
        let ctx = egui::Context::default();
        let item = |id: &str, title: &str| Item {
            id: id.into(),
            title: title.into(),
            kind: Kind::Playlist,
            subtitle: String::new(),
            image: String::new(),
            shelf: String::new(),
        };
        let abc = item("VLabc", "A");
        let def = item("VLdef", "B");
        app.youtube_lists.replace(&[abc.clone(), def.clone()]);
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(450., 600.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.playlist_rows(ui, true));
                },
            )
        };
        let find = |frame: &egui::FullOutput, name: &str| {
            frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let frame = draw(&mut app, vec![]);
        let pos = find(&frame, "Road").unwrap();
        assert!(find(&frame, "A").is_some());
        let button = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
        draw(&mut app, vec![button(false)]);
        let frame = draw(&mut app, vec![]);
        assert!(find(&frame, "A").is_none());
        assert!(find(&frame, "B").is_some());
        app.youtube_lists.replace(&[def, abc]);
        let frame = draw(&mut app, vec![]);
        assert!(find(&frame, "A").is_none());
        assert!(find(&frame, "B").is_some());
    }
}
