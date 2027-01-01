//! Edit a temporary layout. Only a confirmed change affects the Home page.
use super::*;
use crate::home_layout::{HomeLayout, Section};
use std::sync::Arc;

#[path = "home_reorder.rs"]
mod home_reorder;

impl Section {
    fn name(self) -> &'static str {
        match self {
            Self::Moods => "Kategori suasana",
            Self::ListenAgain => "Listen again",
            Self::Artists => "More from your artists",
            Self::Online => "YouTube Music",
            Self::Local => "Local library",
            Self::Favorites => "Favorites",
            Self::Discoveries => "Recently Discovered",
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    titles: Vec<String>,
    editor: Option<Editor>,
}

struct Editor {
    layout: HomeLayout,
    online_tab: bool,
    // Only persist titles when the editor actually changes the online list.
    original: HomeLayout,
    reset: bool,
}

impl State {
    pub(crate) fn editing(&self) -> bool {
        self.editor.is_some()
    }
}

impl App {
    pub(super) fn edit_home(&mut self) {
        self.search.close();
        let mut layout = self.library.home_layout.clone();
        layout.merge_shelves(&self.home_custom.titles);
        self.home_custom.editor = Some(Editor {
            original: layout.clone(),
            layout,
            online_tab: false,
            reset: false,
        });
    }

    pub(super) fn home_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.home_custom.editor.take() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let mut frame = Frame::popup(&ctx.style())
            .corner_radius(16)
            .inner_margin(Margin::same(18));
        if self.liquid() {
            frame = frame.fill(liquid::SIDE);
        }
        let modal = egui::Modal::new(egui::Id::new("home-customization"))
            .frame(frame)
            .show(ctx, |ui| {
                if self.liquid_v2() {
                    liquid_v2::style(ui, self.desktop_accent());
                } else if self.liquid() {
                    liquid::style(ui);
                }
                ui.set_width((ctx.screen_rect().width() - 72.).clamp(270., 464.));
                ui.spacing_mut().item_spacing.y = 6.;
                ui.heading("Atur Home");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut editor.online_tab, false, "Bagian Home");
                    ui.selectable_value(&mut editor.online_tab, true, "Kategori YouTube");
                });
                ui.weak("Centang untuk menampilkan. Seret atau gunakan panah untuk mengurutkan.");
                ui.add_space(3.);
                let height = (ctx.screen_rect().height() - 270.).clamp(106., 302.);
                let layout = &mut editor.layout;
                ScrollArea::vertical().id_salt(("home-custom-sections", editor.online_tab))
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if editor.online_tab {
                            if layout.shelves.is_empty() {
                                ui.label("Buka Home saat online agar nama kategori YouTube Music muncul di sini.");
                            } else {
                                home_reorder::rows(ui, "home-shelves", &mut layout.shelves, |row| (row.title.as_str(), &mut row.visible));
                            }
                        } else {
                            home_reorder::rows(ui, "home-sections", &mut layout.rows, |row| (row.section.name(), &mut row.visible));
                        }
                    });
                if editor.online_tab {
                    ui.weak(if layout.visible(Section::Online) {
                        "Kategori baru muncul di akhir daftar saat tersedia."
                    } else {
                        "Aktifkan YouTube Music di Bagian Home untuk menampilkannya."
                    });
                } else {
                    ui.add_enabled_ui(layout.visible(Section::Local), |ui| {
                        ui.checkbox(&mut layout.local_always, "Tampilkan Local library juga saat online")
                            .on_hover_text("Secara bawaan, bagian ini muncul saat offline atau ketika Home gagal dimuat.");
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Reset").on_hover_text("Kembalikan kedua tab ke susunan bawaan").clicked() {
                        *layout = HomeLayout::default();
                        layout.merge_shelves(&self.home_custom.titles);
                        editor.original = layout.clone();
                        editor.reset = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        save = ui.add(Button::new(RichText::new("Simpan").strong()).selected(true)).clicked();
                        cancel = ui.button("Batal").clicked();
                    });
                });
            });
        if cancel || modal.should_close() {
            return;
        }
        if !save {
            self.home_custom.editor = Some(editor);
            return;
        }
        if editor.original.shelves == editor.layout.shelves {
            editor.layout.shelves = if editor.reset {
                Vec::new()
            } else {
                self.library.home_layout.shelves.clone()
            };
        }
        if editor.layout == self.library.home_layout {
            return;
        }
        let was_online = self.library.home_layout.visible(Section::Online);
        let online = editor.layout.visible(Section::Online);
        self.library.home_layout = editor.layout;
        self.home_rows = None;
        self.list_cache.home_shelves = None;
        if self.page == Page::Home && was_online != online && !self.library.offline {
            self.request(ctx, Request::Home);
        }
        self.request_library_save();
        ctx.request_repaint();
    }

    // Reuse the catalog's indices and store only labels between Home visits.
    pub(crate) fn home_groups(&mut self, items: &Arc<[Item]>) -> Arc<[Vec<usize>]> {
        let groups = self.list_cache.shelves(items);
        if let Some(visible) = &self.list_cache.home_shelves {
            return visible.clone();
        }
        let titles: Vec<_> = groups
            .iter()
            .map(|rows| virtual_lists::shelf_name(&items[rows[0]]).to_owned())
            .collect();
        let prefs = &self.library.home_layout;
        let visible = if prefs.shelves.is_empty() && prefs.visible(Section::Online) {
            groups
        } else {
            prefs
                .shelf_order(&titles)
                .into_iter()
                .map(|index| groups[index].clone())
                .collect::<Vec<_>>()
                .into()
        };
        if !titles.is_empty() {
            self.home_custom.titles = titles;
        }
        self.list_cache.home_shelves = Some(visible.clone());
        visible
    }

    pub(super) fn home_page(&mut self, ui: &mut Ui, rows: &Arc<[Item]>) {
        let offline = self.library.offline;
        let failed =
            !offline && rows.is_empty() && self.pending.is_none() && !self.status.is_empty();
        let mut shown = false;
        for index in 0..self.library.home_layout.rows.len() {
            let row = self.library.home_layout.rows[index];
            if !row.visible {
                continue;
            }
            match row.section {
                Section::Moods => {
                    ui.horizontal_wrapped(|ui| {
                        if self.liquid_v2() {
                            ui.spacing_mut().item_spacing.x =
                                ((ui.available_width() - 730.) / 8.).clamp(8., 22.);
                        } else if self.liquid() {
                            ui.spacing_mut().item_spacing.x =
                                ((ui.available_width() - 480.) / 8.).clamp(18., 56.);
                            ui.spacing_mut().button_padding.x = 6.;
                        }
                        for tag in [
                            "Relax",
                            "Energize",
                            "Workout",
                            "Focus",
                            "Commute",
                            "Feel good",
                            "Romance",
                            "Sleep",
                            "Party",
                        ] {
                            let clicked = if self.liquid_v2() {
                                liquid_v2::filter(ui, tag, &self.library.glass_theme)
                            } else {
                                ui.add(Button::new(tag).frame(!self.liquid())).clicked()
                            };
                            if clicked {
                                self.query = tag.to_string();
                                self.go(
                                    ui.ctx(),
                                    Request::Search(format!("{tag} music"), Some(Kind::Playlist)),
                                )
                            }
                        }
                    });
                }
                Section::ListenAgain => {
                    if self.library.history.is_empty() {
                        continue;
                    }
                    ui.add_space(8.);
                    ui.heading(row.section.name());
                    let ids = self.library.history.iter().take(4).copied().collect();
                    self.track_rows(ui, ids, None);
                }
                Section::Artists => {
                    let mix = self.home_rows().mix.clone();
                    if mix.is_empty() {
                        continue;
                    }
                    if self.liquid_v2() {
                        ui.add_space(12.);
                        ui.heading(row.section.name());
                        ui.add_space(4.);
                        self.album_shelf(ui, &mix);
                    } else if self.liquid() {
                        self.personal_shelf(ui, row.section.name(), &mix, false);
                    } else {
                        ui.heading(row.section.name());
                        self.track_rows(ui, mix, None);
                    }
                }
                Section::Favorites => {
                    let ids = self.home_rows().favorites.clone();
                    if ids.is_empty() {
                        continue;
                    }
                    self.personal_shelf(ui, row.section.name(), &ids, false);
                }
                Section::Discoveries => {
                    let ids = self.discovery.discoveries(&self.library, ui.ctx());
                    if ids.is_empty() {
                        continue;
                    }
                    self.personal_shelf(ui, row.section.name(), &ids[..ids.len().min(12)], false);
                }
                Section::Local => {
                    if !offline && !failed && !self.library.home_layout.local_always {
                        continue;
                    }
                    ui.heading(row.section.name());
                    let local = self.home_rows().local.clone();
                    if local.is_empty() {
                        if ui.button("Import local audio").clicked() {
                            self.pick_files()
                        }
                    } else {
                        self.track_rows(ui, local, None);
                    }
                }
                Section::Online => {
                    if offline || failed {
                        continue;
                    }
                    if self.pending.is_some() {
                        ui.add_space(18.);
                        ui.horizontal(|ui| {
                            rendering::spinner(ui);
                            ui.label("Loading YouTube Music…");
                        });
                    } else if !rows.is_empty() {
                        let groups = self.home_groups(rows);
                        if groups.is_empty() {
                            continue;
                        }
                        self.draw_shelves(ui, rows, true, &groups);
                    } else {
                        continue;
                    }
                }
            }
            shown = true;
            if self.page != Page::Home {
                return;
            }
        }
        if failed
            && self.library.home_layout.visible(Section::Online)
            && ui.button("Retry YouTube Music").clicked()
        {
            self.refresh_catalog(ui.ctx(), Request::Home);
        }
        if !shown {
            ui.add_space(18.);
            ui.heading("Home masih kosong");
            ui.weak("Pilih bagian yang ingin kamu lihat di sini.");
            if ui.button("Atur Home").clicked() {
                self.edit_home();
            }
        }
    }
}
