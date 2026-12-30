use super::*;
use egui::{vec2, Rect, Ui};
use std::ops::Range;

enum Action {
    Play(usize),
    PlayRecommendation,
    Move(usize, usize),
    Remove(usize),
    Clear,
    Restore(usize),
    ClearHistory,
    SaveFavorite(Option<usize>, String),
    RestoreFavorite(usize),
    RemoveFavorite(usize),
}

fn section(ui: &mut Ui, title: &str, count: usize) {
    ui.add_space(5.);
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.weak(count.to_string());
    });
}

// Draw with strokes rather than font-dependent symbol glyphs.
fn row_button(
    ui: &Ui,
    key: egui::Id,
    center: egui::Pos2,
    edit: Action,
    action: &mut Option<Action>,
) {
    let (label, direction) = match edit {
        Action::Move(from, to) if to < from => ("Move up", 2.),
        Action::Move(..) => ("Move down", -2.),
        Action::Remove(_) => ("Remove", 0.),
        Action::Clear => ("Berhenti setelah lagu ini", 0.),
        _ => return,
    };
    let rect = Rect::from_center_size(center, vec2(24., 22.));
    let response = ui
        .interact(rect, key.with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    let color = if response.hovered() {
        ui.painter()
            .rect_filled(rect, 6., ui.visuals().widgets.hovered.bg_fill);
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    for x in [-4., 4.] {
        let segment = if direction == 0. {
            let d = vec2(x, 4.);
            [center - d, center + d]
        } else {
            [center + vec2(x, direction), center - vec2(0., direction)]
        };
        ui.painter()
            .line_segment(segment, Stroke::new(1.5_f32, color));
    }
    if response.clicked() {
        *action = Some(edit);
    }
}

impl App {
    pub(super) fn queue_panel(&mut self, ctx: &egui::Context, immersive: bool) {
        if !self.show_queue {
            self.transitions.hide_queue();
            return;
        }
        let start = self.upcoming_start();
        let end = self.manual_end();
        let len = self.queue.len();
        let mut action = None;
        egui::SidePanel::right("queue")
            .frame(if self.liquid_v2() {
                Frame::new().inner_margin(egui::Margin {
                    left: 12,
                    right: 24,
                    top: 16,
                    bottom: 16,
                })
            } else {
                Frame::side_top_panel(&ctx.style()).fill(if self.liquid() {
                    self.library.glass_theme.panel(interface::liquid::SIDE)
                } else {
                    home::panel(ctx.style().visuals.panel_fill, immersive, home::SIDE)
                })
            })
            .default_width(280.)
            .width_range(225.0..=360.0)
            .show(ctx, |ui| {
                if self.liquid_v2() {
                    interface::liquid_v2::style(ui);
                    ui.painter().add(interface::liquid_v2::surface(
                        ui.max_rect().expand(11.),
                        17,
                        self.library.glass_theme.v2_panel(interface::liquid::SIDE),
                    ));
                } else if self.liquid() {
                    interface::liquid::style(ui);
                }
                ui.spacing_mut().item_spacing.y = 4.;
                if self.page == Page::NowPlaying {
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            interface::window_controls::buttons(ui, self.liquid());
                            interface::window_controls::drag_area(
                                ui,
                                ui.available_rect_before_wrap(),
                            );
                        });
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Smart Queue").size(21.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("×").on_hover_text("Close").clicked() {
                            self.show_queue = false;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    for (tab, text) in [
                        (QueueTab::Current, "Sekarang"),
                        (QueueTab::History, "Riwayat Antrean"),
                        (QueueTab::Favorites, "Favorit"),
                    ] {
                        ui.selectable_value(
                            &mut self.queue_tab,
                            tab,
                            RichText::new(text).size(13.),
                        );
                    }
                });
                self.transitions.queue(ui, self.queue_tab);
                if self.queue_tab != QueueTab::Current {
                    self.history_rows(ui, &mut action);
                    return;
                }
                if len > 0 {
                    self.favorite_queue_menu(ui, None, &mut action);
                }
                self.autoplay_switch(ui);
                if start < len {
                    ui.horizontal(|ui| {
                        ui.weak(format!("{} upcoming", len - start));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.menu_button(RichText::new("Clear queue").size(13.), |ui| {
                                ui.label("Hapus semua lagu berikutnya dari antrean?");
                                ui.horizontal(|ui| {
                                    if ui.button("Batal").clicked() {
                                        ui.close_menu();
                                    }
                                    if ui.button("Hapus").clicked() {
                                        action = Some(Action::Clear);
                                        ui.close_menu();
                                    }
                                });
                            });
                        });
                    });
                }
                ui.separator();
                if start > 0 {
                    ui.strong("Now Playing");
                    self.queue_rows(ui, start - 1..start, &mut action);
                }
                egui::ScrollArea::vertical()
                    .id_salt("queue_scroll")
                    .show(ui, |ui| {
                        if start > 1 {
                            egui::CollapsingHeader::new(format!("Played earlier ({})", start - 1))
                                .id_salt("queue_past")
                                .show(ui, |ui| self.queue_rows(ui, 0..start - 1, &mut action));
                        }
                        section(ui, "Next in Queue", end - start);
                        if start == end {
                            ui.label(
                                RichText::new("Klik kanan lagu lalu pilih Add to queue.")
                                    .weak()
                                    .size(13.),
                            );
                        } else {
                            self.queue_rows(ui, start..end, &mut action);
                        }
                        if end < len {
                            ui.separator();
                            section(ui, "From this list", len - end);
                            self.queue_rows(ui, end..len, &mut action);
                        } else if start == len {
                            if let Some(id) = self.autoplay_pick() {
                                ui.separator();
                                section(ui, "Rekomendasi", 1);
                                let (_, row) = ui.allocate_space(vec2(ui.available_width(), 47.));
                                self.queue_row(ui, row, id, None, &mut action);
                            } else if let Some(hint) = self.autoplay_hint() {
                                ui.separator();
                                ui.weak(hint);
                            }
                        }
                    });
            });
        // Apply edits after all sections have drawn from the same queue.
        match action {
            Some(Action::Play(i)) => self.play_queue(i),
            Some(Action::PlayRecommendation) => self.next(false),
            Some(Action::Move(from, to)) => self.move_queued(from, to),
            Some(Action::Remove(i)) => self.remove_queued(i),
            Some(Action::Clear) => self.clear_upcoming(),
            Some(Action::Restore(i)) => self.restore_queue(i),
            Some(Action::ClearHistory) => self.clear_queue_history(),
            Some(Action::SaveFavorite(source, name)) => self.save_favorite_queue(source, &name),
            Some(Action::RestoreFavorite(i)) => self.restore_favorite_queue(i),
            Some(Action::RemoveFavorite(i)) => self.remove_favorite_queue(i),
            None => {}
        }
    }

    fn favorite_queue_menu(&self, ui: &mut Ui, source: Option<usize>, action: &mut Option<Action>) {
        let label = if source.is_some() {
            "Simpan"
        } else {
            "Simpan Versi Favorit"
        };
        ui.menu_button(label, |ui| {
            ui.set_width(204.);
            if source.is_some() {
                ui.strong("Simpan Versi Favorit");
            }
            let key = ui.id().with(("queue_name", source));
            let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
            let edit = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .hint_text("Nama antrean")
                    .desired_width(f32::INFINITY)
                    .char_limit(queue_history::MAX_NAME),
            );
            if edit.changed() {
                ui.data_mut(|d| d.insert_temp(key, name.clone()));
            }
            let taken = self.library.queue_name_taken(&name);
            if taken {
                ui.weak("Nama ini sudah dipakai. Pilih nama lain.");
            }
            let valid = !name.trim().is_empty() && !taken;
            let save = ui.add_enabled(valid, egui::Button::new("Simpan favorit"));
            if valid
                && (save.clicked()
                    || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
            {
                *action = Some(Action::SaveFavorite(source, name));
                ui.data_mut(|d| d.remove::<String>(key));
                ui.close_menu();
            }
        });
    }

    fn history_rows(&self, ui: &mut Ui, action: &mut Option<Action>) {
        ui.separator();
        let favorites = self.queue_tab == QueueTab::Favorites;
        let len = if favorites {
            self.library.favorite_queues.len()
        } else {
            self.library.queue_history.len()
        };
        if len == 0 && favorites {
            ui.weak("Pilih Simpan Versi Favorit di tab Sekarang atau Simpan di Riwayat Antrean.");
            return;
        }
        if len == 0 {
            ui.weak("Antrean sebelumnya akan muncul di sini saat kamu mengganti daftar atau mengosongkan antrean.");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt(("queue_history", favorites))
            .show(ui, |ui| {
                for i in 0..len {
                    let entry = if favorites {
                        let saved = &self.library.favorite_queues[i];
                        ui.add(
                            egui::Label::new(
                                RichText::new(&saved.name)
                                    .strong()
                                    .color(self.desktop_accent()),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&saved.name);
                        &saved.entry
                    } else {
                        &self.library.queue_history[i]
                    };
                    let s = &entry.session;
                    let Some(&id) = s.queue.get(s.cursor) else {
                        continue;
                    };
                    let Some((title, artist)) = self.library.queue_meta(id) else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        ui.weak(format!("{} lagu", s.queue.len()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.weak(&entry.saved_at);
                        });
                    });
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                    ui.add(egui::Label::new(RichText::new(artist).weak().size(13.)).truncate());
                    ui.horizontal(|ui| {
                        if s.current.is_some() {
                            ui.colored_label(
                                self.desktop_accent(),
                                format!(
                                    "{}  ·  {}/{}",
                                    clock(s.position),
                                    s.cursor + 1,
                                    s.queue.len()
                                ),
                            );
                        } else {
                            ui.weak("Belum diputar");
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Pulihkan").clicked() {
                            *action = Some(if favorites {
                                Action::RestoreFavorite(i)
                            } else {
                                Action::Restore(i)
                            });
                        }
                        if favorites {
                            ui.menu_button("Hapus", |ui| {
                                ui.label("Hapus versi favorit ini?");
                                ui.horizontal(|ui| {
                                    if ui.button("Batal").clicked() {
                                        ui.close_menu();
                                    }
                                    if ui.button("Ya, hapus").clicked() {
                                        *action = Some(Action::RemoveFavorite(i));
                                        ui.close_menu();
                                    }
                                });
                            });
                        } else {
                            self.favorite_queue_menu(ui, Some(i), action);
                        }
                    });
                    ui.separator();
                }
                if favorites {
                    return;
                }
                ui.menu_button("Hapus riwayat", |ui| {
                    ui.label("Hapus riwayat antrean? Versi favorit tetap tersimpan.");
                    ui.horizontal(|ui| {
                        if ui.button("Batal").clicked() {
                            ui.close_menu();
                        }
                        if ui.button("Hapus").clicked() {
                            *action = Some(Action::ClearHistory);
                            ui.close_menu();
                        }
                    });
                });
            });
    }

    fn queue_rows(&mut self, ui: &mut Ui, range: Range<usize>, action: &mut Option<Action>) {
        // Reserve the whole section, but only render rows that intersect the viewport.
        const HEIGHT: f32 = 49.;
        let (_, area) = ui.allocate_space(vec2(ui.available_width(), HEIGHT * range.len() as f32));
        let clip = ui.clip_rect();
        let first = ((clip.top() - area.top()) / HEIGHT).floor() as usize;
        let last = ((clip.bottom() - area.top()) / HEIGHT).ceil() as usize;
        for offset in first..last.min(range.len()) {
            let i = range.start + offset;
            let row = Rect::from_min_size(
                area.min + vec2(0., HEIGHT * offset as f32),
                vec2(area.width(), HEIGHT - 2.),
            );
            self.queue_row(ui, row, self.queue[i], Some(i), action);
        }
    }

    // A recommendation is a preview. It has no queue position to edit or restore.
    fn queue_row(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        id: usize,
        index: Option<usize>,
        action: &mut Option<Action>,
    ) {
        let Some((title, artist)) = self.library.queue_meta(id) else {
            return;
        };
        let active = self.current == Some(id) && index == Some(self.cursor);
        let key = ui.id().with(("queue_row", index, id));
        let mut target = row;
        if !active {
            target.max.x -= if index.is_some() { 54. } else { 30. };
        }
        let play = ui
            .interact(target, key, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.strong(title);
                ui.weak(artist);
            });
        if play.clicked() {
            *action = Some(index.map_or(Action::PlayRecommendation, Action::Play));
        }
        if active {
            ui.painter()
                .rect_filled(row, 8., self.desktop_accent().gamma_multiply(0.2));
            ui.painter().rect_filled(
                Rect::from_center_size(row.left_center() + vec2(2., 0.), vec2(3., 25.)),
                2.,
                self.desktop_accent(),
            );
        } else if play.hovered() {
            ui.painter()
                .rect_filled(row, 8., ui.visuals().faint_bg_color);
        }
        let art = Rect::from_center_size(row.left_center() + vec2(26., 0.), Vec2::splat(36.));
        let text = Rect::from_min_max(art.min + vec2(44., 0.), target.max - vec2(4., 0.));
        interface::line(ui, text, title, 14., ui.visuals().text_color());
        interface::line(
            ui,
            text.translate(vec2(0., 19.)),
            artist,
            12.,
            ui.visuals().weak_text_color(),
        );
        let cover = self.library.queue_cover(id);
        let title = title.to_owned();
        self.art(ui, art, cover, &title);
        if active {
            return;
        }
        let middle = row.right_center() - vec2(15., 0.);
        let Some(i) = index else {
            row_button(ui, key, middle, Action::Clear, action);
            return;
        };
        // Upcoming rows can cross the manual/list boundary. History
        // can be rearranged separately but never across the current song.
        let start = self.upcoming_start();
        let group = if i < start {
            0..start - 1
        } else {
            start..self.queue.len()
        };
        if i > group.start {
            row_button(
                ui,
                key,
                middle - vec2(25., 11.),
                Action::Move(i, i - 1),
                action,
            );
        }
        if i + 1 < group.end {
            row_button(
                ui,
                key,
                middle - vec2(25., -11.),
                Action::Move(i, i + 1),
                action,
            );
        }
        row_button(ui, key, middle, Action::Remove(i), action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_history_can_restore_from_the_panel_before_play() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.offline = true;
        app.library.tracks.push(Track {
            path: "fixture.wav".into(),
            title: "Contoh lagu".into(),
            artist: "Artis".into(),
            album: String::new(),
            seconds: 120.,
        });
        app.enqueue(0);
        app.clear_upcoming();
        let ctx = egui::Context::default();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.queue_panel(ctx, false),
            )
        };
        let click = |app: &mut App, label: &str| {
            let frame = draw(app, vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()));
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {label}"));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)]);
        };
        click(&mut app, "Riwayat Antrean");
        assert_eq!(app.queue_tab, QueueTab::History);
        click(&mut app, "Pulihkan");
        assert_eq!(app.queue, [0]);
        assert_eq!(app.pending_requests(), [0]);
        assert!(app.show_queue && app.queue_tab == QueueTab::Current && !app.playing());
        app.save_favorite_queue(None, "Malam");
        app.clear_upcoming();
        app.clear_queue_history();
        click(&mut app, "Sekarang");
        click(&mut app, "Favorit");
        assert_eq!(app.queue_tab, QueueTab::Favorites);
        click(&mut app, "Pulihkan");
        assert_eq!(app.pending_requests(), [0]);
        assert_eq!(app.library.favorite_queues[0].name, "Malam");
    }

    #[test]
    fn recommendation_has_play_and_dismiss_targets_without_a_queue_index() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.offline = true;
        app.library.tracks.push(Track {
            path: "preview.wav".into(),
            title: "Preview".into(),
            artist: "Artist".into(),
            album: String::new(),
            seconds: 120.,
        });
        let ctx = egui::Context::default();
        let row = Rect::from_min_size(egui::pos2(20., 20.), vec2(280., 47.));
        let mut draw = |events| {
            let mut action = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.queue_row(ui, row, 0, None, &mut action);
                    });
                },
            );
            action
        };
        assert!(draw(vec![]).is_none());
        let mut click = |pos| {
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), event(true)]);
            draw(vec![event(false)])
        };
        assert!(matches!(
            click(row.center()),
            Some(Action::PlayRecommendation)
        ));
        assert!(matches!(
            click(row.right_center() - vec2(15., 0.)),
            Some(Action::Clear)
        ));
        assert!(app.queue.is_empty());
    }

    #[test]
    fn panel_groups_pending_songs_and_skips_hidden_rows() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.offline = true;
        for title in [
            "Previous",
            "Current",
            "Selected",
            "Following",
            "Later",
            "Last",
        ] {
            app.library.tracks.push(Track {
                path: format!("{title}.wav").into(),
                title: title.into(),
                artist: "Artist".into(),
                album: String::new(),
                seconds: 120.,
            });
        }
        app.queue = vec![0, 1, 2, 3];
        app.queue.resize(5000, 4);
        app.queue.push(5);
        app.current = Some(1);
        app.cursor = 1;
        app.manual_count = 1;
        app.show_queue = true;
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 640.))),
                ..Default::default()
            },
            |ctx| app.queue_panel(ctx, true),
        );
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        for label in [
            "Now Playing",
            "Current",
            "Played earlier (1)",
            "Next in Queue",
            "Selected",
            "From this list",
            "Following",
        ] {
            assert!(labels.contains(&label), "{label} missing in {labels:?}");
        }
        assert!(!labels.contains(&"Previous") && !labels.contains(&"Last"));
        assert!(labels.iter().filter(|s| **s == "Later").count() < 20);
    }
}
