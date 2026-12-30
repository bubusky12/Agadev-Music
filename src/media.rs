// Windows media controls: the keyboard and headset media keys, and the song shown in the
// volume flyout. Other systems compile the same code without a system connection.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(f32),
}

/// What Windows was last told.
#[derive(Clone, PartialEq)]
struct Shown {
    track: usize,
    title: String,
    seconds: i64,
    playing: bool,
    /// Where the song started on the clock, to notice seeking.
    start: i64,
}

#[derive(Default)]
pub struct Controls {
    system: Option<system::System>,
    shown: Option<Shown>,
}

impl Controls {
    /// Connect to Windows. Without it the app simply has no media keys.
    pub fn connect(&mut self, cc: &eframe::CreationContext<'_>) {
        self.system = system::System::new(cc);
    }
}

impl App {
    pub(super) fn media_command(&mut self, command: Command) {
        match command {
            Command::Play if self.reconnecting() => self.retry_now(),
            Command::Play if !self.playing() => self.toggle_play(),
            Command::Pause if self.playing() => self.toggle_play(),
            Command::Toggle => self.toggle_play(),
            Command::Next => self.next(false),
            Command::Previous => self.previous(),
            Command::Seek(seconds) => self.seek(seconds.max(0.0)),
            Command::Play | Command::Pause => {}
        }
    }

    /// Act on pressed media keys and keep the Windows panel up to date.
    pub(super) fn update_media(&mut self) {
        let Some(system) = &self.media.system else {
            return;
        };
        for command in system.pressed() {
            self.media_command(command);
        }
        let Some(index) = self.current else {
            return;
        };
        let Some(track) = self.library.tracks.get(index) else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let playing = self.playing();
        let position = self.position();
        let seconds = self.duration() as i64;
        let start = now - position as i64;
        let old = self.media.shown.as_ref();
        let new_song =
            old.is_none_or(|o| (o.track, &o.title, o.seconds) != (index, &track.title, seconds));
        let moved =
            old.is_none_or(|o| o.playing != playing || (playing && (o.start - start).abs() > 2));
        if !new_song && !moved {
            return;
        }
        if let Some(system) = &mut self.media.system {
            if new_song {
                let cover = stream::id_ref(&track.path)
                    .filter(|_| !self.library.offline)
                    .map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
                system.song(
                    &track.title,
                    &track.artist,
                    &track.album,
                    cover.as_deref(),
                    seconds,
                );
            }
            system.state(playing, position);
        }
        self.media.shown = Some(Shown {
            track: index,
            title: track.title.clone(),
            seconds,
            playing,
            start,
        });
    }
}

#[cfg(windows)]
mod system {
    use super::Command;
    use eframe::egui;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
        PlatformConfig,
    };
    use std::{sync::mpsc, time::Duration};

    pub struct System {
        controls: MediaControls,
        events: mpsc::Receiver<Command>,
    }
    fn translate(event: MediaControlEvent) -> Option<Command> {
        match event {
            MediaControlEvent::Play => Some(Command::Play),
            MediaControlEvent::Pause | MediaControlEvent::Stop => Some(Command::Pause),
            MediaControlEvent::Toggle => Some(Command::Toggle),
            MediaControlEvent::Next => Some(Command::Next),
            MediaControlEvent::Previous => Some(Command::Previous),
            MediaControlEvent::SetPosition(MediaPosition(at)) => {
                Some(Command::Seek(at.as_secs_f32()))
            }
            _ => None,
        }
    }
    impl System {
        pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
            let RawWindowHandle::Win32(window) = cc.window_handle().ok()?.as_raw() else {
                return None;
            };
            let mut controls = MediaControls::new(PlatformConfig {
                dbus_name: "agadev_music",
                display_name: "AgaDev Music",
                hwnd: Some(window.hwnd.get() as *mut std::ffi::c_void),
            })
            .ok()?;
            let (tx, events) = mpsc::channel();
            let ctx: egui::Context = cc.egui_ctx.clone();
            controls
                .attach(move |event| {
                    if let Some(command) = translate(event) {
                        let _ = tx.send(command);
                        ctx.request_repaint();
                    }
                })
                .ok()?;
            Some(Self { controls, events })
        }
        pub fn pressed(&self) -> Vec<Command> {
            self.events.try_iter().collect()
        }
        pub fn song(
            &mut self,
            title: &str,
            artist: &str,
            album: &str,
            cover: Option<&str>,
            seconds: i64,
        ) {
            let _ = self.controls.set_metadata(MediaMetadata {
                title: Some(title),
                artist: Some(artist),
                album: Some(album),
                cover_url: cover,
                duration: (seconds > 0).then(|| Duration::from_secs(seconds as u64)),
            });
        }
        pub fn state(&mut self, playing: bool, position: f32) {
            let progress = Some(MediaPosition(Duration::from_secs_f32(position.max(0.0))));
            let _ = self.controls.set_playback(if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            });
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Command;

    pub struct System;
    impl System {
        pub fn new(_: &eframe::CreationContext<'_>) -> Option<Self> {
            None
        }
        pub fn pressed(&self) -> Vec<Command> {
            Vec::new()
        }
        pub fn song(&mut self, _: &str, _: &str, _: &str, _: Option<&str>, _: i64) {}
        pub fn state(&mut self, _: bool, _: f32) {}
    }
}
