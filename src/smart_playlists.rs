//! Persist only the rules. Starting playback takes a snapshot so a new
//! favorite or history entry cannot reorder a queue that's already playing.
use super::*;
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashSet, sync::Arc};

const MAX_SONGS: usize = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Source {
    #[default]
    All,
    Local,
    YouTube,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::All => "Semua sumber",
            Self::Local => "File lokal",
            Self::YouTube => "YouTube",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Order {
    #[default]
    Newest,
    Recent,
    Popular,
    Title,
}

impl Order {
    fn label(self) -> &'static str {
        match self {
            Self::Newest => "Terbaru di Library",
            Self::Recent => "Terakhir diputar",
            Self::Popular => "Sering diputar",
            Self::Title => "Judul A–Z",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Rule {
    name: String,
    source: Source,
    favorites: bool,
    artist: String,
    title: String,
    album: String,
    order: Order,
    limit: usize,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            name: String::new(),
            source: Source::All,
            favorites: false,
            artist: String::new(),
            title: String::new(),
            album: String::new(),
            order: Order::Newest,
            limit: 30,
        }
    }
}

impl Rule {
    fn resolve(&self, app: &App) -> Vec<usize> {
        let lib = &app.library;
        let [artist, title, album] =
            [&self.artist, &self.title, &self.album].map(|s| s.trim().to_lowercase());
        let contains =
            |text: &str, query: &str| query.is_empty() || text.to_lowercase().contains(query);
        let favorites = self
            .favorites
            .then(|| lib.favorites.iter().copied().collect::<HashSet<_>>());
        // History only keeps the latest 100 songs. A counted play also
        // qualifies an earlier stream for a popular mix, while incidental
        // catalog entries with no plays stay out.
        let mut ids = match self.order {
            Order::Recent => lib.history.clone(),
            Order::Popular => (0..lib.tracks.len())
                .filter(|&id| lib.listening.play_count(id) > 0)
                .collect(),
            _ => app.visible_tracks(),
        };
        ids.retain(|&id| {
            let Some(t) = lib.tracks.get(id) else {
                return false;
            };
            let source_matches = match self.source {
                Source::All => true,
                Source::Local => stream::id_ref(&t.path).is_none(),
                Source::YouTube => stream::id_ref(&t.path).is_some(),
            };
            source_matches
                && favorites.as_ref().is_none_or(|set| set.contains(&id))
                && contains(&t.artist, &artist)
                && contains(&t.title, &title)
                && contains(&t.album, &album)
        });
        match self.order {
            Order::Newest => ids.reverse(),
            Order::Recent => {}
            Order::Popular => ids.sort_by_cached_key(|&id| Reverse(lib.listening.play_count(id))),
            Order::Title => ids.sort_by_cached_key(|&id| lib.tracks[id].title.to_lowercase()),
        }
        ids.truncate(self.limit.clamp(1, MAX_SONGS));
        ids
    }

    fn description(&self) -> String {
        let mut labels = vec![
            self.source.label().to_owned(),
            self.order.label().to_owned(),
        ];
        if self.favorites {
            labels.push("Favorit".into());
        }
        for (label, value) in [
            ("Artis", &self.artist),
            ("Judul", &self.title),
            ("Album", &self.album),
        ] {
            if !value.is_empty() {
                labels.push(format!("{label} “{value}”"));
            }
        }
        labels.push(format!("Maks. {} lagu", self.limit.clamp(1, MAX_SONGS)));
        labels.join("  ·  ")
    }

    fn fields(&mut self, ui: &mut Ui, creating: bool) {
        if creating {
            ui.horizontal_wrapped(|ui| {
                ui.weak("Mulai dari");
                for (label, order, favorites) in [
                    ("Favorit terbaru", Order::Newest, true),
                    ("Putar lagi", Order::Recent, false),
                    ("Paling sering diputar", Order::Popular, false),
                ] {
                    if ui.button(label).clicked() {
                        self.name = label.into();
                        self.order = order;
                        self.favorites = favorites;
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Nama");
            ui.add(
                TextEdit::singleline(&mut self.name)
                    .char_limit(64)
                    .desired_width(230.)
                    .hint_text("Nama playlist"),
            );
            ui.checkbox(&mut self.favorites, "Hanya favorit");
        });
        ui.horizontal_wrapped(|ui| {
            for source in [Source::All, Source::Local, Source::YouTube] {
                ui.selectable_value(&mut self.source, source, source.label());
            }
        });
        let width =
            ((ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.).clamp(110., 240.);
        ui.horizontal_wrapped(|ui| {
            for (hint, value) in [
                ("Artis", &mut self.artist),
                ("Judul", &mut self.title),
                ("Album", &mut self.album),
            ] {
                ui.add(
                    TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(width - 10.)
                        .char_limit(100),
                )
                .on_hover_text(format!(
                    "{hint} mengandung teks ini. Kosongkan untuk semua."
                ));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Urutan");
            egui::ComboBox::from_id_salt("smart-order")
                .selected_text(self.order.label())
                .show_ui(ui, |ui| {
                    for order in [Order::Newest, Order::Recent, Order::Popular, Order::Title] {
                        ui.selectable_value(&mut self.order, order, order.label());
                    }
                });
            ui.label("Maks.");
            ui.add(
                egui::DragValue::new(&mut self.limit)
                    .range(1..=MAX_SONGS)
                    .suffix(" lagu"),
            );
        });
        match self.order {
            Order::Popular => {
                ui.weak("Menggunakan jumlah pemutaran yang tercatat di Aga Dev Wrapped.");
            }
            Order::Recent => {
                ui.weak("Hanya lagu di History, hingga 100 lagu terakhir.");
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    selected: usize,
    // None as the target means creating a new rule. Cancel drops the draft.
    draft: Option<(Option<usize>, Rule)>,
    confirm_delete: bool,
    cached: Option<(Rule, Arc<[usize]>)>,
}

impl State {
    pub(crate) fn invalidate(&mut self) {
        self.cached = None;
    }

    fn controls(&mut self, ui: &mut Ui, rules: &mut Vec<Rule>) -> bool {
        if rules.is_empty() {
            self.draft.get_or_insert_with(Default::default);
        }
        if let Some((target, draft)) = &mut self.draft {
            draft.fields(ui, target.is_none());
            let name = draft.name.trim().to_lowercase();
            let duplicate = rules
                .iter()
                .enumerate()
                .any(|(i, r)| Some(i) != *target && r.name.trim().to_lowercase() == name);
            let mut save = false;
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                save = ui
                    .add_enabled(!name.is_empty() && !duplicate, Button::new("Simpan"))
                    .clicked();
                cancel = ui
                    .button(if rules.is_empty() {
                        "Atur ulang"
                    } else {
                        "Batal"
                    })
                    .clicked();
                if duplicate {
                    ui.label("Nama ini sudah dipakai. Pilih nama lain.");
                }
            });
            if save {
                for text in [
                    &mut draft.name,
                    &mut draft.artist,
                    &mut draft.title,
                    &mut draft.album,
                ] {
                    *text = text.trim().to_owned();
                }
                if let Some(index) = *target {
                    rules[index] = draft.clone();
                } else {
                    self.selected = rules.len();
                    rules.push(draft.clone());
                }
            }
            if save || cancel {
                self.draft = None;
            }
            return save;
        }
        if self.confirm_delete {
            ui.label(format!(
                "Hapus “{}”? Lagu dan antrean tetap tersimpan.",
                rules[self.selected].name
            ));
            let mut delete = false;
            ui.horizontal(|ui| {
                delete = ui.button("Ya, hapus").clicked();
                if delete || ui.button("Batal").clicked() {
                    self.confirm_delete = false;
                }
            });
            if delete {
                rules.remove(self.selected);
                self.selected = self.selected.min(rules.len().saturating_sub(1));
            }
            return delete;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ Buat baru").clicked() {
                self.draft = Some(Default::default());
            }
            for (i, rule) in rules.iter().enumerate() {
                ui.selectable_value(&mut self.selected, i, rule.name.as_str());
            }
        });
        let rule = &rules[self.selected];
        ui.horizontal_wrapped(|ui| {
            if ui.button("Ubah aturan").clicked() {
                self.draft = Some((Some(self.selected), rule.clone()));
            }
            self.confirm_delete = ui.button("Hapus").clicked();
        });
        ui.weak(rule.description());
        false
    }
}

impl App {
    fn smart_results(&mut self) -> Arc<[usize]> {
        let state = &self.smart_lists;
        let rule = state
            .draft
            .as_ref()
            .map(|(_, rule)| rule)
            .or_else(|| self.library.smart_playlists.get(state.selected));
        let Some(rule) = rule else {
            return Arc::default();
        };
        if let Some((_, ids)) = state.cached.as_ref().filter(|(key, _)| key == rule) {
            return ids.clone();
        }
        // Keep only the matching IDs. A frame can still draw this snapshot if
        // starting playback or changing favorites invalidates the cached rule.
        let ids: Arc<[usize]> = rule.resolve(self).into();
        self.smart_lists.cached = Some((rule.clone(), ids.clone()));
        ids
    }

    pub(super) fn smart_playlists_view(&mut self, ui: &mut Ui) {
        ui.heading("Smart Playlists");
        ui.weak("Playlist mengikuti perubahan di Library secara otomatis. Semua filter berlaku bersamaan.");
        let changed = glass_card(ui, None)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.smart_lists
                    .controls(ui, &mut self.library.smart_playlists)
            })
            .inner;
        if changed {
            self.save();
        }
        let ids = self.smart_results();
        if ids.is_empty() {
            ui.weak("Belum ada lagu yang cocok. Kamu tetap bisa menyimpan aturan ini.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let title = if self.smart_lists.draft.is_some() {
                "Pratinjau"
            } else {
                "Hasil"
            };
            ui.strong(format!("{title}  ·  {} lagu", ids.len()));
            if ui.button("Putar semua").clicked() {
                self.start_list(ids.to_vec(), ids[0], false);
            }
            if ui
                .button(if self.library.smart_shuffle {
                    "Smart Shuffle"
                } else {
                    "Putar acak"
                })
                .clicked()
            {
                self.shuffle_play(&ids);
            }
        });
        self.track_slice(ui, &ids, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> App {
        let mut lib = Library {
            offline: true,
            discord: false,
            favorites: vec![0, 1, 2],
            history: vec![1, 0],
            ..Default::default()
        };
        for (path, title, artist, album) in [
            ("one.wav".into(), "Élan", "A", "Tour"),
            (
                stream::path_for("00000000001").unwrap(),
                "Élan (Live)",
                "A",
                "Tour",
            ),
            ("two.wav".into(), "Autumn", "B", "Tour"),
            (
                stream::path_for("00000000002").unwrap(),
                "Hidden",
                "A",
                "Tour",
            ),
            ("three.wav".into(), "Élan", "A", "Studio"),
        ] {
            lib.tracks.push(Track {
                path,
                title: title.into(),
                artist: artist.into(),
                album: album.into(),
                seconds: 90.,
            });
        }
        App::from_library(lib, false, String::new())
    }

    #[test]
    fn filters_only_visible_songs_then_sorts_and_limits() {
        let app = sample();
        let mut rule = Rule::default();
        assert_eq!(rule.resolve(&app), [4, 2, 1, 0]);
        rule.order = Order::Title;
        rule.limit = 1;
        assert_eq!(rule.resolve(&app), [2]);
        rule.limit = MAX_SONGS;
        rule.artist = " a ".into();
        rule.album = "tou".into();
        rule.title = "éL".into();
        assert_eq!(rule.resolve(&app), [0, 1]);
        rule.source = Source::YouTube;
        assert_eq!(rule.resolve(&app), [1]);
        rule.source = Source::Local;
        assert_eq!(rule.resolve(&app), [0]);
        rule.source = Source::All;
        rule.order = Order::Recent;
        assert_eq!(rule.resolve(&app), [1, 0]);
        rule.order = Order::Popular;
        assert!(rule.resolve(&app).is_empty());
    }

    #[test]
    fn popular_includes_played_streams_that_aged_out_of_history() {
        let mut app = sample();
        assert!(!app.visible_tracks().contains(&3));
        let rule = Rule {
            order: Order::Popular,
            ..Default::default()
        };
        for id in [0, 3, 3] {
            app.library.listening.add(2026, 1, id, 30, true);
        }
        assert_eq!(rule.resolve(&app), [3, 0]);
        assert_eq!(
            Rule {
                source: Source::YouTube,
                ..rule
            }
            .resolve(&app),
            [3]
        );
    }

    #[test]
    fn existing_library_and_saved_rules_follow_favorites_without_touching_queue() {
        let legacy: Library = serde_json::from_str(r#"{"history":[]}"#).unwrap();
        assert!(legacy.smart_playlists.is_empty());
        let mut app = sample();
        app.library.smart_playlists.push(Rule {
            name: "Starred".into(),
            favorites: true,
            ..Default::default()
        });
        let json = serde_json::to_vec(&app.library).unwrap();
        let restored: Library = serde_json::from_slice(&json).unwrap();
        assert_eq!(restored.smart_playlists, app.library.smart_playlists);
        app.queue = vec![1, 2];
        assert_eq!(&*app.smart_results(), &[2, 1, 0]);
        app.library.toggle_favorite(2);
        app.library.toggle_favorite(4);
        app.save();
        assert_eq!(&*app.smart_results(), &[4, 1, 0]);
        assert_eq!(app.queue, [1, 2]);
    }

    #[test]
    fn smart_preview_reuses_rows_and_releases_only_the_cache() {
        let mut app = sample();
        let draft = Rule {
            name: "Unsaved".into(),
            limit: 2,
            ..Default::default()
        };
        app.smart_lists.draft = Some((None, draft.clone()));
        let rows = app.smart_results();
        assert!(Arc::ptr_eq(&rows, &app.smart_results()));
        let weak = Arc::downgrade(&rows);
        app.smart_lists.invalidate();
        assert_eq!(&*rows, &[4, 2]);
        drop(rows);
        assert!(weak.upgrade().is_none());
        assert_eq!(app.smart_lists.draft, Some((None, draft)));
        assert_eq!(&*app.smart_results(), &[4, 2]);
    }

    #[test]
    fn preset_can_be_saved_edited_and_deleted_only_after_confirmation() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        app.theme(&ctx);
        let frame = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(510., 570.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.smart_playlists_view(ui));
                },
            )
        };
        let click = |app: &mut App, label: &str| {
            let output = frame(app, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing {label}"));
            assert!(pos.x < 510. && pos.y < 570.);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(app, vec![button(false)]);
        };
        click(&mut app, "Putar lagi");
        click(&mut app, "Simpan");
        assert_eq!(app.library.smart_playlists[0].order, Order::Recent);
        click(&mut app, "Ubah aturan");
        click(&mut app, "File lokal");
        click(&mut app, "Batal");
        assert_eq!(app.library.smart_playlists[0].source, Source::All);
        click(&mut app, "Ubah aturan");
        click(&mut app, "YouTube");
        click(&mut app, "Simpan");
        assert_eq!(app.library.smart_playlists[0].source, Source::YouTube);
        click(&mut app, "Hapus");
        assert_eq!(app.library.smart_playlists.len(), 1);
        click(&mut app, "Ya, hapus");
        assert!(app.library.smart_playlists.is_empty());
    }
}
