//! Local Explore pages. Only the selected artists and their short preview
//! survive navigation. The playback queue is changed exclusively by Play.
use super::*;
use crate::artist_mix::{self, Artist, MAX_ARTISTS};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct State {
    recent: Option<Recent>,
    picker: Option<Picker>,
    selected: Vec<Artist>,
    mix: Option<Arc<[usize]>>,
}

struct Recent {
    date: time::Date,
    check_at: Instant,
    ids: Arc<[usize]>,
}

impl State {
    pub(crate) fn leave(&mut self) {
        self.recent = None;
        self.picker = None;
    }

    pub(crate) fn new_play(&mut self) {
        self.recent = None;
    }

    pub(super) fn discoveries(&mut self, lib: &Library, ctx: &egui::Context) -> Arc<[usize]> {
        let now = Instant::now();
        if self.recent.as_ref().is_none_or(|view| now >= view.check_at) {
            let local = wrapped::local_date();
            let elapsed = (local.time() - time::Time::MIDNIGHT).unsigned_abs();
            let check_at =
                now + (Duration::from_secs(86400) - elapsed).min(Duration::from_secs(60));
            let date = local.date();
            if let Some(view) = self.recent.as_mut().filter(|v| v.date == date) {
                view.check_at = check_at;
            } else {
                self.recent = Some(Recent {
                    date,
                    check_at,
                    ids: wrapped::recent_discoveries(lib, date).into(),
                });
            }
        }
        let view = self.recent.as_ref().unwrap();
        rendering::after(ctx, view.check_at.saturating_duration_since(now));
        view.ids.clone()
    }

    pub(crate) fn reopen_mix(&mut self, lib: &Library) {
        // A file may have been removed or the user may have gone offline.
        if let Some(ids) = &self.mix {
            let mut playable = for_you_rank::distinct_playable(lib);
            if ids.is_empty() || !ids.iter().copied().all(&mut playable) {
                self.generate(lib);
            }
        }
    }

    fn generate(&mut self, lib: &Library) {
        let keys: Vec<_> = self.selected.iter().map(|a| a.key.clone()).collect();
        let mut ids = artist_mix::generate(lib, &keys, rand::random());
        if ids.len() > 1 && self.mix.as_deref() == Some(ids.as_slice()) {
            // Small pools can draw the exact same order twice.
            ids.reverse();
        }
        self.mix = Some(ids.into());
        self.picker = None;
    }
}

struct Picker {
    artists: Vec<Artist>,
    track_count: usize,
    query: String,
    matches: Vec<usize>,
    page: usize,
}

impl Picker {
    fn new(lib: &Library) -> Self {
        let artists = artist_mix::artists(lib);
        Self {
            matches: (0..artists.len()).collect(),
            artists,
            track_count: lib.tracks.len(),
            query: String::new(),
            page: 0,
        }
    }

    fn filter(&mut self) {
        let key = link::normalized(&self.query);
        self.page = 0;
        self.matches.clear();
        self.matches.extend(
            self.artists
                .iter()
                .enumerate()
                .filter_map(|(i, a)| a.key.contains(&key).then_some(i)),
        );
    }

    fn show(&mut self, ui: &mut Ui, selected: &mut Vec<Artist>) {
        const PER_PAGE: usize = 6;
        ui.horizontal_wrapped(|ui| {
            let search = TextEdit::singleline(&mut self.query)
                .id_salt("artist-mix-query")
                .desired_width(240.)
                .hint_text("Cari artis di koleksimu");
            if ui.add(search).changed() {
                self.filter();
            }
            if !self.query.is_empty() && ui.small_button("Hapus pencarian").clicked() {
                self.query.clear();
                self.filter();
            }
            let pages = self.matches.len().div_ceil(PER_PAGE);
            if pages > 1 {
                if ui
                    .add_enabled(self.page > 0, Button::new("‹"))
                    .on_hover_text("Sebelumnya")
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("{} / {pages}", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, Button::new("›"))
                    .on_hover_text("Berikutnya")
                    .clicked()
                {
                    self.page += 1;
                }
            }
        });
        if self.matches.is_empty() {
            ui.weak("Tidak ada artis yang cocok. Coba nama lain.");
        }
        let columns = if ui.available_width() < 490. { 2 } else { 3 };
        let first = self.page * PER_PAGE;
        for row in self.matches[first..self.matches.len().min(first + PER_PAGE)].chunks(columns) {
            ui.columns(columns, |cells| {
                for (cell, &i) in cells.iter_mut().zip(row) {
                    let artist = &self.artists[i];
                    let at = selected.iter().position(|a| a.key == artist.key);
                    let enabled = at.is_some() || selected.len() < MAX_ARTISTS;
                    let button = Button::new(&artist.name)
                        .selected(at.is_some())
                        .truncate()
                        .min_size(vec2(cell.available_width(), 32.));
                    if cell
                        .add_enabled(enabled, button)
                        .on_hover_text(&artist.name)
                        .clicked()
                    {
                        if let Some(index) = at {
                            selected.remove(index);
                        } else {
                            selected.push(artist.clone());
                        }
                    }
                }
            });
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} / {MAX_ARTISTS} artis", selected.len()));
            let mut remove = None;
            for (i, artist) in selected.iter().enumerate() {
                let name = artist.name.chars().take(22).collect::<String>();
                let ellipsis = if name.len() < artist.name.len() {
                    "…"
                } else {
                    ""
                };
                if ui
                    .small_button(format!("{name}{ellipsis}  ×"))
                    .on_hover_text(format!("Hapus {}", artist.name))
                    .clicked()
                {
                    remove = Some(i);
                }
            }
            if let Some(index) = remove {
                selected.remove(index);
            }
        });
    }
}

fn primary(label: &str, accent: Color32) -> Button<'_> {
    let c = egui::Rgba::from(accent);
    let ink = if 0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    Button::new(RichText::new(label).strong().color(ink)).fill(accent)
}

impl App {
    fn discovery_card(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Self, &mut Ui)) {
        ui.add_space(10.);
        let finish = self.liquid_v2().then(|| self.library.glass_theme.finish());
        let frame = if finish.is_some() {
            Frame::new()
        } else {
            glass_card(ui, Some(self.desktop_accent()))
        };
        let panel = finish.map(|_| ui.painter().add(egui::Shape::Noop));
        let card = frame.inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.;
            content(self, ui);
        });
        if let (Some(finish), Some(panel)) = (finish, panel) {
            ui.painter().set(
                panel,
                finish.panel(
                    card.response.rect,
                    liquid_v2::RADIUS,
                    Color32::from_rgb(26, 32, 42),
                ),
            );
        }
        ui.add_space(6.);
    }

    pub(super) fn discoveries_page(&mut self, ui: &mut Ui) {
        let ids = self.discovery.discoveries(&self.library, ui.ctx());
        if ids.is_empty() {
            self.discovery_card(ui, |app, ui| {
                ui.heading("Lagu baru yang kamu dengar");
                ui.label("Lagu pertama kali tercatat setelah kamu dengarkan 30 detik, atau separuh durasi untuk lagu pendek.");
                if app.library.offline {
                    ui.weak("Saat offline, hanya lagu yang tersedia di perangkat ini yang muncul.");
                }
                if ui.button("Buka Library").clicked() {
                    app.open_page(Page::Library);
                }
            });
            return;
        }
        self.collection(ui, &ids, false);
    }

    pub(super) fn artist_mix_page(&mut self, ui: &mut Ui) {
        if let Some(ids) = self.discovery.mix.clone() {
            if !ids.is_empty() {
                self.collection(ui, &ids, true);
                return;
            }
        }
        self.discovery_card(ui, |app, ui| {
            ui.heading("Pilih artis untuk mix kamu");
            let accent = app.desktop_accent();
            let state = &mut app.discovery;
            if state.picker.as_ref().is_none_or(|p| p.track_count != app.library.tracks.len()) {
                state.picker = Some(Picker::new(&app.library));
            }
            let picker = state.picker.as_mut().unwrap();
            if picker.artists.is_empty() {
                ui.label(if app.library.offline {
                    "Belum ada artis dengan lagu yang tersimpan di perangkat ini."
                } else {
                    "Putar lagu di YouTube Music atau impor lagu dengan nama artis untuk membuat mix."
                });
                if ui.button("Buka Library").clicked() {
                    app.open_page(Page::Library);
                }
                return;
            }
            ui.label(format!("Pilih 1–{MAX_ARTISTS} artis. Hingga {} lagu akan diputar bergantian.", artist_mix::LIMIT));
            picker.show(ui, &mut state.selected);
            if state.mix.is_some() {
                ui.weak("Lagu pilihanmu belum tersedia. Coba pilih artis lain atau periksa file lokal.");
            }
            if ui.add_enabled(!state.selected.is_empty(), primary("Buat mix", accent)).clicked() {
                state.generate(&app.library);
            }
        });
    }

    fn collection(&mut self, ui: &mut Ui, ids: &[usize], artist_mix: bool) {
        let (title, subtitle, playlist) = if artist_mix {
            let names = self
                .discovery
                .selected
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let playlist = format!("Artist Mix · {names}");
            ("Artist Mix", names, playlist)
        } else {
            let date = self.discovery.recent.as_ref().unwrap().date;
            let name = format!(
                "Recently Discovered · {} {} {}",
                date.day(),
                wrapped::MONTHS[date.month() as usize - 1],
                date.year()
            );
            (
                "Recently Discovered",
                "Pertama kali kamu dengar dalam 30 hari terakhir".into(),
                name,
            )
        };
        self.discovery_card(ui, |app, ui| {
            ui.horizontal(|ui| {
                if ui.available_width() >= 515. {
                    app.mix_art(ui, ids);
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.heading(title);
                        ui.weak(format!("{} lagu", ids.len()));
                    });
                    ui.add(egui::Label::new(&subtitle).truncate())
                        .on_hover_text(&subtitle);
                    ui.horizontal_wrapped(|ui| {
                        let play = if artist_mix {
                            "Putar mix"
                        } else {
                            "Putar semua"
                        };
                        if ui.add(primary(play, app.desktop_accent())).clicked() {
                            app.start_list(ids.to_vec(), ids[0], false);
                        }
                        if artist_mix {
                            if ui
                                .add_enabled(ids.len() > 1, Button::new("Acak ulang"))
                                .clicked()
                            {
                                app.discovery.generate(&app.library);
                            }
                            if ui.button("Ubah artis").clicked() {
                                app.discovery.mix = None;
                            }
                        }
                        app.save_mix_button(ui, &playlist, ids);
                    });
                });
            });
        });
        self.track_slice(ui, ids, None);
    }
}
