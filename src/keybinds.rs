//! Application shortcuts, separate from Windows media keys.
use super::*;
use egui::{Event, Key, Modifiers, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) enum Action {
    Play,
    Previous,
    Next,
    Louder,
    Quieter,
    LouderOne,
    QuieterOne,
    Mute,
    Mini,
    Cinema,
    Island,
    Restore,
    Search,
    Import,
    Refresh,
    Tap,
    Undo,
}
use Action::*;

const ACTIONS: &[(Action, &str, &str)] = &[
    (Play, "Putar / jeda", "Space"),
    (Previous, "Lagu sebelumnya", "Ctrl+Left"),
    (Next, "Lagu berikutnya", "Ctrl+Right"),
    (Louder, "Naikkan volume", "Ctrl+Up"),
    (Quieter, "Turunkan volume", "Ctrl+Down"),
    (QuieterOne, "Turunkan volume 1%", "Left"),
    (LouderOne, "Naikkan volume 1%", "Right"),
    (Mute, "Bisukan / aktifkan suara", "Ctrl+Shift+M"),
    (Mini, "Mini player", "Ctrl+M"),
    (Cinema, "Cinema Mode", "F11"),
    (Island, "Dynamic Island", "Ctrl+I"),
    (Restore, "Keluar dari Island", "Escape"),
    (Search, "Fokus pencarian", "Ctrl+K"),
    (Import, "Impor audio", "Ctrl+O"),
    (Refresh, "Muat ulang", "F5"),
    (Tap, "Tandai kata lirik", "Enter"),
    (Undo, "Ulangi kata lirik", "Backspace"),
];

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bindings(BTreeMap<Action, String>);

pub(super) struct Recording {
    action: Action,
    error: Option<String>,
}

fn chord(key: Key, mods: Modifiers) -> String {
    let mut name = String::new();
    if mods.ctrl || mods.command {
        name.push_str("Ctrl+");
    }
    if mods.alt {
        name.push_str("Alt+");
    }
    if mods.shift {
        name.push_str("Shift+");
    }
    name.push_str(key.name());
    name
}

fn spec(action: Action) -> &'static (Action, &'static str, &'static str) {
    ACTIONS
        .iter()
        .find(|s| s.0 == action)
        .expect("missing shortcut")
}

impl Bindings {
    pub(super) fn key(&self, action: Action) -> &str {
        if let Some(custom) = self.0.get(&action) {
            return custom;
        }
        let default = spec(action).2;
        // Existing profiles may already use Left or Right for another action.
        if matches!(action, LouderOne | QuieterOne) && self.0.values().any(|key| key == default) {
            return "";
        }
        default
    }

    fn assigned(&self, name: &str) -> Option<Action> {
        if name.is_empty() {
            return None;
        }
        ACTIONS
            .iter()
            .find(|&&(action, _, _)| self.key(action) == name)
            .map(|s| s.0)
    }

    fn assign(&mut self, action: Action, name: String) -> Result<(), String> {
        if let Some(other) = self.assigned(&name).filter(|&a| a != action) {
            return Err(format!(
                "{name} sudah dipakai untuk {}. Pilih kombinasi lain.",
                spec(other).1
            ));
        }
        if name == spec(action).2 {
            self.0.remove(&action);
        } else {
            self.0.insert(action, name);
        }
        Ok(())
    }
}

impl App {
    // Update audio immediately, but only write the library once after a held key.
    pub(super) fn poll_volume_keys(&mut self, ctx: &egui::Context) {
        if let Some(until) = self.volume_keys_until {
            if let Some(delay) = until.checked_duration_since(Instant::now()) {
                rendering::after(ctx, delay);
            } else {
                self.volume_keys_until = None;
                self.save();
            }
        }
    }

    pub(super) fn apply_volume(&mut self) {
        self.video.volume(self.muted, self.library.volume);
        if let Some(audio) = &mut self.audio {
            audio.volume(if self.muted { 0. } else { self.library.volume });
        }
    }

    pub(super) fn keybind_settings(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Pintasan keyboard").strong().size(18.));
            if ui
                .add_enabled(
                    !self.library.keybinds.0.is_empty(),
                    egui::Button::new("Pulihkan semua"),
                )
                .clicked()
            {
                self.library.keybinds = Bindings::default();
                self.save();
            }
        });
        ui.weak(
            "Klik tombol pintasan lalu tekan kombinasi baru. Berlaku saat jendela aplikasi aktif.",
        );
        let count = if ui.available_width() >= 680. { 2 } else { 1 };
        ui.columns(count, |cols| {
            for (i, group) in ACTIONS.chunks(ACTIONS.len().div_ceil(count)).enumerate() {
                let col = &mut cols[i];
                egui::Grid::new(("keybinds", i))
                    .spacing([12., 5.])
                    .show(col, |ui| {
                        for &(action, label, _) in group {
                            ui.label(label);
                            let key = self.library.keybinds.key(action);
                            let caption = if key.is_empty() { "Tidak aktif" } else { key };
                            let button = ui.add_sized([142., 28.], egui::Button::new(caption));
                            if button.clicked() {
                                button.surrender_focus();
                                self.recording = Some(Recording {
                                    action,
                                    error: None,
                                });
                                ui.ctx().request_repaint();
                            }
                            ui.end_row();
                        }
                    });
            }
        });
        ui.add_space(8.);
        ui.separator();
    }

    fn record_shortcut(&mut self, ctx: &egui::Context, mut recording: Recording) {
        let action = recording.action;
        let (_, title, default) = *spec(action);
        let mut candidate = None;
        let mut cancel = false;
        // Consume the capture keystroke before normal widgets or playback can act on it.
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } => {
                    if !repeat && candidate.is_none() {
                        if *key == Key::Escape {
                            cancel = true;
                        } else if matches!(key, Key::Tab | Key::Cut | Key::Copy | Key::Paste)
                            || (modifiers.alt && *key == Key::F4)
                            || ((modifiers.ctrl || modifiers.command)
                                && matches!(
                                    key,
                                    Key::C
                                        | Key::X
                                        | Key::V
                                        | Key::Plus
                                        | Key::Equals
                                        | Key::Minus
                                        | Key::Num0
                                ))
                        {
                            recording.error = Some(
                                "Kombinasi ini dipakai sistem atau editor. Pilih tombol lain."
                                    .into(),
                            );
                        } else {
                            candidate = Some(chord(*key, *modifiers));
                        }
                    }
                    false
                }
                Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) => false,
                _ => true,
            })
        });
        if cancel {
            return;
        }
        let modal = egui::Modal::new(egui::Id::new("capture-key")).show(ctx, |ui| {
            ui.set_width(370.);
            ui.heading(title);
            ui.label("Tekan tombol baru, boleh bersama Ctrl, Alt, atau Shift. Esc untuk batal.");
            if let Some(message) = &recording.error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Batal").clicked() {
                    cancel = true;
                }
                if ui.button(format!("Bawaan ({default})")).clicked() {
                    candidate = Some(default.into());
                }
                if !matches!(action, Tap | Undo) && ui.button("Nonaktifkan").clicked() {
                    candidate = Some(String::new());
                }
            });
        });
        if cancel || modal.should_close() {
            return;
        }
        if let Some(name) = candidate {
            match self.library.keybinds.assign(action, name) {
                Ok(()) => {
                    self.save();
                    ctx.request_repaint();
                    return;
                }
                Err(e) => {
                    recording.error = Some(e);
                    ctx.request_repaint();
                }
            }
        }
        self.recording = Some(recording);
    }

    pub(super) fn handle_keybinds(&mut self, ctx: &egui::Context) {
        if self.cinema.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.set_cinema(ctx, false);
            return;
        }
        if let Some(recording) = self.recording.take() {
            self.record_shortcut(ctx, recording);
            return;
        }
        // A slider reached with Tab already interprets horizontal arrows in
        // egui. Route those keys through the same bindings as pointer input.
        let volume_focused = self
            .volume_slider
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        if !ctx.input(|i| i.focused) || (ctx.wants_keyboard_input() && !volume_focused) {
            return;
        }
        let popup = ctx.memory(|m| m.any_popup_open());
        let mut actions = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let Some(action) = self.library.keybinds.assigned(&chord(*key, *modifiers)) else {
                    // The built-in slider also counts modified arrows. Do not
                    // let it bypass a disabled or remapped volume shortcut.
                    return !(volume_focused && matches!(key, Key::ArrowLeft | Key::ArrowRight));
                };
                match action {
                    LouderOne | QuieterOne if popup => return true,
                    Restore if self.island.is_none() => return true,
                    Tap | Undo
                        if self.sync.is_none()
                            || self.page != Page::NowPlaying
                            || self.mini
                            || self.island.is_some() =>
                    {
                        return true
                    }
                    _ => {}
                }
                if !repeat || matches!(action, Louder | Quieter | LouderOne | QuieterOne) {
                    actions.push(action);
                }
                false
            })
        });
        for action in actions {
            match action {
                Play => self.toggle_play(),
                Previous => self.previous(),
                Next => self.next(false),
                Louder | Quieter | LouderOne | QuieterOne => {
                    let delta = match action {
                        Louder => 5.,
                        Quieter => -5.,
                        LouderOne => 1.,
                        _ => -1.,
                    };
                    self.library.volume =
                        ((self.library.volume * 100.).round() + delta).clamp(0., 100.) / 100.;
                    self.muted = false;
                    self.apply_volume();
                    let delay = Duration::from_millis(750);
                    self.volume_keys_until = Some(Instant::now() + delay);
                    rendering::after(ctx, delay);
                }
                Mute => {
                    self.muted = !self.muted;
                    self.apply_volume();
                }
                Cinema => self.set_cinema(ctx, self.cinema.is_none()),
                Mini => {
                    if self.island.is_none() {
                        self.switch_mini(ctx)
                    }
                }
                Island => {
                    if self.island.is_some() {
                        self.leave_island(ctx)
                    } else {
                        self.enter_island(ctx)
                    }
                }
                Restore => self.leave_island(ctx),
                Search => self.focus_search = true,
                Import => self.pick_files(),
                Refresh => {
                    if let Some(r) = self.route.clone() {
                        self.refresh_catalog(ctx, r)
                    }
                }
                Tap | Undo => self.sync_key(action == Undo),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(ctx: &egui::Context, app: &mut App, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            modifiers,
            pressed,
            repeat: false,
            physical_key: Some(key),
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![event(true), event(false)],
                ..Default::default()
            },
            |ctx| app.handle_keybinds(ctx),
        );
    }

    #[test]
    fn old_settings_and_remapped_keys_round_trip_without_conflicts() {
        let mut lib: Library = serde_json::from_str("{}").unwrap();
        for &(action, _, name) in ACTIONS {
            assert_eq!(lib.keybinds.assigned(name), Some(action));
        }
        assert!(lib.keybinds.assign(Play, "Ctrl+I".into()).is_err());
        assert_eq!(lib.keybinds.key(Play), "Space");
        lib.keybinds.assign(Island, "Alt+I".into()).unwrap();
        lib.keybinds.assign(Play, "Ctrl+I".into()).unwrap();
        lib.keybinds.assign(Mute, String::new()).unwrap();
        lib.keybinds.assign(Mini, String::new()).unwrap();
        let restored: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert_eq!(restored.keybinds.assigned("Alt+I"), Some(Island));
        assert_eq!(restored.keybinds.assigned("Ctrl+I"), Some(Play));
        assert_eq!(restored.keybinds.assigned("Space"), None);
        assert_eq!(restored.keybinds.key(Mini), "");
        assert_eq!(restored.keybinds.key(Mute), "");
    }

    #[test]
    fn capture_handles_conflicts_cancel_and_the_new_key_without_triggering_it() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.page = Page::Settings;
        let start = || {
            Some(Recording {
                action: Island,
                error: None,
            })
        };
        app.recording = start();
        input(&ctx, &mut app, Key::M, Modifiers::CTRL);
        assert!(app.recording.as_ref().unwrap().error.is_some());
        assert!(!app.mini);
        input(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.recording.is_none());
        assert_eq!(app.library.keybinds.key(Island), "Ctrl+I");
        app.recording = start();
        input(&ctx, &mut app, Key::D, Modifiers::ALT | Modifiers::SHIFT);
        assert_eq!(app.library.keybinds.key(Island), "Alt+Shift+D");
        assert!(app.island.is_none());
        input(&ctx, &mut app, Key::I, Modifiers::CTRL);
        assert!(app.island.is_none());
        input(&ctx, &mut app, Key::D, Modifiers::SHIFT | Modifiers::ALT);
        assert!(app.island.is_some());
        input(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.island.is_none());
    }

    #[test]
    fn volume_keys_work_in_island_and_ignore_extra_modifiers() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.enter_island(&ctx);
        app.library.volume = 0.98;
        input(&ctx, &mut app, Key::M, Modifiers::CTRL | Modifiers::SHIFT);
        assert!(app.muted && !app.mini);
        input(&ctx, &mut app, Key::ArrowUp, Modifiers::CTRL);
        assert_eq!(app.library.volume, 1.);
        assert!(!app.muted);
        input(
            &ctx,
            &mut app,
            Key::ArrowDown,
            Modifiers::CTRL | Modifiers::SHIFT,
        );
        assert_eq!(app.library.volume, 1.);
        input(&ctx, &mut app, Key::ArrowDown, Modifiers::CTRL);
        assert_eq!(app.library.volume, 0.95);
        assert!(app.island.is_some());
    }

    #[test]
    fn volume_arrows_step_repeat_clamp_and_respect_old_shortcuts() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.volume = 0.03;
        app.muted = true;
        input(&ctx, &mut app, Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(app.library.volume, 0.02);
        assert!(!app.muted);
        input(&ctx, &mut app, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(app.library.volume, 0.03);
        input(&ctx, &mut app, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(app.library.volume, 0.03);
        for (key, start, want) in [
            (Key::ArrowLeft, 0.02, 0.),
            (Key::ArrowRight, 0.98, 1.),
            (Key::ArrowRight, 0.03, 0.07),
        ] {
            app.library.volume = start;
            let _ = ctx.run(
                egui::RawInput {
                    events: (0..=4)
                        .map(|i| Event::Key {
                            key,
                            physical_key: Some(key),
                            modifiers: Modifiers::NONE,
                            pressed: i < 4,
                            repeat: i > 0 && i < 4,
                        })
                        .collect(),
                    ..Default::default()
                },
                |ctx| app.handle_keybinds(ctx),
            );
            assert_eq!(app.library.volume, want);
        }
        assert!(app.volume_keys_until.is_some());
        app.volume_keys_until = Some(Instant::now() - Duration::from_secs(1));
        app.poll_volume_keys(&ctx);
        assert!(app.volume_keys_until.is_none());
        app.library.keybinds = serde_json::from_str(r#"{"Mute":"Left"}"#).unwrap();
        assert_eq!(app.library.keybinds.key(QuieterOne), "");
        input(&ctx, &mut app, Key::ArrowLeft, Modifiers::NONE);
        assert!(app.muted);
        assert_eq!(app.library.volume, 0.07);
        app.library
            .keybinds
            .assign(QuieterOne, "Alt+Down".into())
            .unwrap();
        input(&ctx, &mut app, Key::ArrowDown, Modifiers::ALT);
        assert_eq!(app.library.volume, 0.06);
        assert!(!app.muted);
    }

    #[test]
    fn player_slider_and_search_handle_arrows_independently() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(
            Library {
                offline: true,
                discord: false,
                volume: 0.03,
                ..Default::default()
            },
            false,
            String::new(),
        );
        app.first = false;
        let frame = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.render(ctx),
            )
        };
        let press = |key, modifiers| {
            [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key,
                    pressed,
                    modifiers,
                    physical_key: Some(key),
                    repeat: false,
                })
                .collect()
        };
        frame(&mut app, vec![]);
        let id = app.volume_slider.unwrap();
        let pos = ctx.read_response(id).unwrap().rect.center();
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let initial = (app.library.volume * 100.).round();
        assert!((45.0..=55.0).contains(&initial));
        frame(&mut app, press(Key::ArrowRight, Modifiers::NONE));
        assert_eq!(app.library.volume, (initial + 1.) / 100.);
        let display = frame(&mut app, vec![]);
        let label = format!("Volume {:.0}%", initial + 1.);
        assert!(display
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label)));
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&mut app, vec![]);
        frame(&mut app, press(Key::ArrowLeft, Modifiers::NONE));
        assert_eq!(app.library.volume, initial / 100.);
        frame(&mut app, press(Key::ArrowRight, Modifiers::CTRL));
        assert_eq!(app.library.volume, initial / 100.);
        frame(&mut app, press(Key::ArrowLeft, Modifiers::ALT));
        assert_eq!(app.library.volume, initial / 100.);
        app.focus_search = true;
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::Text("abc".into())]);
        frame(&mut app, press(Key::ArrowLeft, Modifiers::NONE));
        frame(&mut app, vec![Event::Text("d".into())]);
        assert_eq!(app.query, "abdc");
        assert_eq!(app.library.volume, initial / 100.);
    }

    #[test]
    fn typing_in_a_text_field_does_not_invoke_shortcuts() {
        let ctx = egui::Context::default();
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.keybinds.assign(Mute, "A".into()).unwrap();
        let mut text = String::new();
        let mut frame = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.handle_keybinds(ctx);
                    egui::CentralPanel::default()
                        .show(ctx, |ui| ui.text_edit_singleline(&mut text).request_focus());
                },
            );
        };
        frame(vec![]);
        frame(vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("a".into()),
        ]);
        assert_eq!(text, "a");
        assert!(!app.muted);
    }
}
