use super::*;

impl App {
    fn daily_art(&mut self, ui: &mut Ui, ids: &[usize]) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(84.), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let count = if ids.len() >= 4 { 4 } else { 1 };
        for (i, &id) in ids.iter().take(count).enumerate() {
            let Some(t) = self.library.tracks.get(id) else {
                continue;
            };
            let area = if count == 1 {
                rect
            } else {
                let offset = vec2((i % 2) as f32, (i / 2) as f32) * 43.;
                Rect::from_min_size(rect.min + offset, Vec2::splat(41.))
            };
            let key = stream::cover(&t.path);
            let title = t.title.clone();
            self.art(ui, area, Some(key), &title);
        }
    }

    /// Returns true while looking at the full mix instead of the other shelves.
    pub(super) fn daily_card(&mut self, ui: &mut Ui) -> bool {
        let Some(view) = self
            .for_you
            .as_ref()
            .and_then(|m| m.daily.as_ref())
            .filter(|view| !view.ids.is_empty())
        else {
            return false;
        };
        let ids = view.ids.clone();
        let mut expanded = view.expanded;
        let date = view.date.clone();
        let artists = view.artists.clone();
        let accent = self.accent();
        ui.add_space(9.);
        glass_card(ui, Some(accent))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui.available_width() >= 365. {
                        self.daily_art(ui, &ids);
                        ui.add_space(3.);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 5.;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Daily Mix").strong().size(24.))
                                .on_hover_text(
                                    "Diperbarui setiap hari berdasarkan lagu yang kamu dengarkan.",
                                );
                            ui.label(format!("{date}  ·  {} lagu", ids.len()));
                        });
                        ui.add(egui::Label::new(RichText::new(artists).weak()).truncate());
                        ui.horizontal_wrapped(|ui| {
                            let play = Button::new(
                                RichText::new("Putar mix")
                                    .strong()
                                    .color(Color32::from_rgb(22, 24, 30)),
                            )
                            .fill(accent);
                            if ui.add(play).clicked() {
                                self.start_list(ids.to_vec(), ids[0], false);
                            }
                            if ui
                                .button(if expanded {
                                    "Tutup daftar"
                                } else {
                                    "Lihat daftar"
                                })
                                .clicked()
                            {
                                expanded = !expanded;
                                if let Some(view) =
                                    self.for_you.as_mut().and_then(|m| m.daily.as_mut())
                                {
                                    view.expanded = expanded;
                                }
                            }
                            if expanded {
                                self.save_daily_button(ui, &date, &ids);
                            }
                        });
                    });
                });
            });
        if expanded {
            self.track_slice(ui, &ids, None);
        }
        expanded
    }

    fn save_daily_button(&mut self, ui: &mut Ui, date: &str, ids: &[usize]) {
        let base = format!("Daily Mix · {date}");
        let mut name = base.clone();
        let mut suffix = 2;
        while let Some(existing) = self.library.playlists.iter().find(|p| p.name == name) {
            if existing.tracks == ids {
                ui.weak("Tersimpan di Playlists");
                return;
            }
            name = format!("{base} ({suffix})");
            suffix += 1;
        }
        if ui
            .button("Simpan playlist")
            .on_hover_text("Simpan urutan hari ini di Playlists")
            .clicked()
        {
            self.library.playlists.push(Playlist {
                name,
                tracks: ids.to_vec(),
            });
            self.save();
        }
    }
}
