use super::*;
use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
    Device, OutputStream, OutputStreamHandle,
};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    name: String,
    index: usize,
}

impl Choice {
    fn label(&self) -> String {
        if self.index == 0 {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.index + 1)
        }
    }
}

fn outputs() -> Result<Vec<(Choice, Device)>, String> {
    let devices = cpal::default_host()
        .output_devices()
        .map_err(|e| format!("Daftar perangkat tidak tersedia. {e}"))?;
    let mut counts = std::collections::HashMap::new();
    Ok(devices
        .filter_map(|device| {
            let name = device.name().ok()?;
            let count = counts.entry(name.clone()).or_insert(0);
            let choice = Choice {
                name,
                index: *count,
            };
            *count += 1;
            Some((choice, device))
        })
        .collect())
}

pub struct Output {
    _stream: OutputStream,
    pub handle: OutputStreamHandle,
    device: Device,
    choice: Option<Choice>,
    name: String,
}

impl Output {
    fn open(choice: Option<&Choice>) -> Result<Self, String> {
        let device = match choice {
            Some(selected) => outputs()?
                .into_iter()
                .find(|(key, _)| key == selected)
                .map(|(_, device)| device)
                .ok_or_else(|| format!("{} tidak terhubung.", selected.label()))?,
            None => cpal::default_host()
                .default_output_device()
                .ok_or("Perangkat audio default tidak tersedia.")?,
        };
        Self::connect(device, choice.cloned())
    }

    fn connect(device: Device, choice: Option<Choice>) -> Result<Self, String> {
        let name = device.name().unwrap_or_else(|_| "Output audio".into());
        let (stream, handle) = OutputStream::try_from_device(&device)
            .map_err(|e| format!("Gagal membuka {name}. {e}"))?;
        Ok(Self {
            _stream: stream,
            handle,
            device,
            choice,
            name,
        })
    }

    fn is_default(&self, device: &Device) -> bool {
        #[cfg(windows)]
        {
            use cpal::platform::DeviceInner::Wasapi;
            // CPAL compares Windows endpoint IDs, including identical names.
            matches!((self.device.as_inner(), device.as_inner()), (Wasapi(a), Wasapi(b)) if a == b)
        }
        #[cfg(not(windows))]
        {
            self.device.name().ok() == device.name().ok()
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    choices: Option<Vec<Choice>>,
    checked: Option<Instant>,
    error: Option<String>,
    reported_disconnect: bool,
}

impl App {
    fn route_output(&mut self, output: Output) -> Result<(), String> {
        if let Some(audio) = &mut self.audio {
            audio.switch_output(output)?;
        } else {
            let audio = Audio::init(output);
            audio.set_normalization(self.library.normalize_volume);
            self.audio = Some(audio);
        }
        self.devices.checked = Some(Instant::now());
        self.devices.error = None;
        self.devices.reported_disconnect = false;
        Ok(())
    }

    // A missing saved device must not prevent playback or erase the preference.
    pub(super) fn open_output(&mut self) -> Result<(), String> {
        let preferred = self.library.output_device.as_ref();
        let output = Output::open(preferred).or_else(|error| {
            if preferred.is_some() {
                if let Ok(default) = Output::open(None) {
                    return Ok(default);
                }
            }
            // Preserve rodio's last-resort fallback if Windows can't open its default.
            outputs()?
                .into_iter()
                .find_map(|(key, d)| Output::connect(d, Some(key)).ok())
                .ok_or(error)
        })?;
        self.route_output(output)
    }

    fn select_output(&mut self, choice: Option<Choice>) -> Result<(), String> {
        let output = Output::open(choice.as_ref())?;
        // Validate idle selections but leave the device free until playback.
        // In particular, a USB headset can disappear before the first track.
        if self.audio.is_some() {
            self.route_output(output)?;
        }
        self.devices.error = None;
        self.library.output_device = choice;
        self.save();
        Ok(())
    }

    // Rebind a silent callback to the same endpoint. Device removal and
    // fallback remain the responsibility of the normal output poll.
    pub(super) fn reopen_stalled_output(&mut self) {
        let Some(audio) = &self.audio else { return };
        let output = Output::connect(audio.output.device.clone(), audio.output.choice.clone());
        let result = output.and_then(|out| self.route_output(out));
        self.record_output_issue(false, result.is_ok());
        if let Err(e) = result {
            self.devices.error = Some(e);
        }
    }

    fn record_output_issue(&mut self, disconnected: bool, reopened: bool) {
        if let Some(id) = self
            .current
            .filter(|_| self.connection.is_some() && self.video.playhead().is_none())
        {
            self.diagnostics.record(
                id,
                self.position(),
                diagnostics::Event::Output {
                    disconnected,
                    reopened,
                },
            );
        }
    }

    pub(super) fn poll_output(&mut self, ctx: &egui::Context) {
        let Some(audio) = &self.audio else { return };
        const PERIOD: Duration = Duration::from_secs(3);
        ctx.request_repaint_after(PERIOD);
        if self.devices.checked.is_some_and(|t| t.elapsed() < PERIOD) {
            return;
        }
        self.devices.checked = Some(Instant::now());
        let disconnected = audio.disconnected();
        let result = if disconnected {
            self.devices.choices = None;
            self.open_output()
        } else if self.library.output_device.is_none() {
            let Some(default) = cpal::default_host().default_output_device() else {
                return;
            };
            if audio.output.is_default(&default) {
                return;
            }
            Output::connect(default, None).and_then(|out| self.route_output(out))
        } else {
            return;
        };
        if disconnected && (result.is_ok() || !self.devices.reported_disconnect) {
            self.record_output_issue(true, result.is_ok());
            self.devices.reported_disconnect = result.is_err();
        }
        if let Err(e) = result {
            self.devices.error = Some(e);
        }
    }

    fn refresh_outputs(&mut self) {
        match outputs() {
            Ok(list) => {
                self.devices.choices = Some(list.into_iter().map(|(choice, _)| choice).collect());
                self.devices.error = None;
            }
            Err(e) => {
                self.devices.choices = Some(vec![]);
                self.devices.error = Some(e);
            }
        }
    }

    pub(super) fn output_selector(&mut self, ui: &mut egui::Ui) {
        if self.devices.choices.is_none() {
            self.refresh_outputs();
        }
        ui.label(RichText::new("Output audio").strong().size(18.));
        let default = if cfg!(windows) {
            "Ikuti default Windows"
        } else {
            "Ikuti default sistem"
        };
        let saved = self.library.output_device.as_ref();
        let selected = saved.map(Choice::label).unwrap_or_else(|| default.into());
        let width = (ui.available_width() - 120.).clamp(140., 450.);
        let mut request = None;
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("audio-output")
                .width(width)
                .truncate()
                .selected_text(&selected)
                .show_ui(ui, |ui| {
                    ui.set_max_width(width);
                    if ui.selectable_label(saved.is_none(), default).clicked() {
                        request = Some(None);
                    }
                    for choice in self.devices.choices.iter().flatten() {
                        if ui
                            .selectable_label(saved == Some(choice), choice.label())
                            .clicked()
                        {
                            request = Some(Some(choice.clone()));
                        }
                    }
                })
                .response
                .on_hover_text(&selected);
            refresh = ui
                .button("Segarkan")
                .on_hover_text("Cari perangkat yang baru tersambung")
                .clicked();
        });
        if refresh {
            self.refresh_outputs();
            if self
                .audio
                .as_ref()
                .is_some_and(|a| a.disconnected() || a.output.choice != self.library.output_device)
            {
                request = Some(self.library.output_device.clone());
            }
        }
        if let Some(choice) = request {
            if let Err(e) = self.select_output(choice) {
                self.devices.error = Some(e);
            }
        }
        if let Some(a) = &self.audio {
            if a.disconnected() {
                ui.label("Output terputus. Mencoba menyambung kembali…");
            } else if a.output.choice != self.library.output_device {
                ui.label(format!(
                    "Pilihan tidak tersedia. Sementara memakai {}.",
                    a.output.name
                ));
            } else {
                ui.label(format!("Aktif · {}", a.output.name));
            }
        }
        if let Some(e) = &self.devices.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        ui.weak("Berlaku untuk lagu lokal dan streaming. Video YouTube mengikuti output WebView2.");
        ui.add_space(6.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing() -> Choice {
        Choice {
            name: "Agadev test missing endpoint".into(),
            index: 12345,
        }
    }

    #[test]
    fn choice_round_trips_and_old_libraries_follow_default() {
        let mut lib: Library = serde_json::from_str("{}").unwrap();
        assert_eq!(lib.output_device, None);
        lib.output_device = Some(missing());
        let restored: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert_eq!(restored.output_device, lib.output_device);
        assert!(missing().label().ends_with("(12346)"));
    }

    #[test]
    fn selector_shows_preference_without_opening_stream() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.devices.choices = Some(vec![missing()]);
        let ctx = egui::Context::default();
        for choice in [None, Some(missing())] {
            app.library.output_device = choice.clone();
            let out = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.output_selector(ui));
            });
            let texts: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some(t.galley.text())
                    } else {
                        None
                    }
                })
                .collect();
            assert!(
                texts.contains(&"Output audio") && texts.contains(&"Segarkan"),
                "{texts:?}"
            );
            assert!(
                texts.iter().any(|s| s.starts_with(if choice.is_none() {
                    "Ikuti default"
                } else {
                    "Agadev test"
                })),
                "{texts:?}"
            );
            assert!(app.audio.is_none());
        }
    }

    #[test]
    #[ignore = "requires an audio output for a muted partial stream"]
    fn switching_a_resumed_stream_preserves_offset_and_buffer() {
        let clip = include_bytes!("../tests/long-dash.m4a");
        let shared = remote::fixture(&clip[..clip.len() / 2], clip.len());
        let mut app = App::from_library(Library::default(), false, String::new());
        let choice = outputs().unwrap()[0].0.clone();
        app.select_output(Some(choice.clone())).unwrap();
        assert!(app.audio.is_none());
        let source = remote::playback(&shared, 8.).unwrap();
        let fault = source.interrupted.clone();
        let audio = app.ensure_audio().unwrap();
        assert_eq!(audio.output.choice, Some(choice));
        audio.duration = 30.;
        audio.resume_source(source, 8., 0.).unwrap();
        std::thread::sleep(Duration::from_millis(250));
        let before = app.position();
        assert!(before > 8.);
        app.select_output(None).unwrap();
        std::thread::sleep(Duration::from_millis(250));
        assert!(app.position() > before && app.position() < 12.);
        assert!(!fault.load(std::sync::atomic::Ordering::Acquire));
        assert!(std::sync::Arc::strong_count(&shared) > 1);
        app.audio.as_mut().unwrap().stop();
    }

    #[test]
    #[ignore = "requires an audio output and synthetic test clip"]
    fn live_output_switch_retains_decoder_position_pause_and_crossfade() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.library.output_device = Some(missing());
        let path = PathBuf::from(std::env::var_os("NOCTURNE_TEST_CLIP").unwrap());
        let audio = app.ensure_audio().unwrap();
        assert_ne!(audio.output.choice, Some(missing()));
        audio.load(&path, 30., 0.).unwrap();
        audio.seek(7.).unwrap();
        let available = outputs().unwrap();
        let choice = available
            .iter()
            .find(|(_, d)| !audio.output.is_default(d))
            .unwrap_or(&available[0])
            .0
            .clone();
        println!(
            "{} outputs. Switching from {} to {}",
            available.len(),
            audio.output.name,
            choice.label()
        );
        app.select_output(Some(choice.clone())).unwrap();
        let before = app.position();
        assert!(before >= 7. && before < 10.);
        std::thread::sleep(Duration::from_millis(300));
        assert!(app.position() > before && app.playing());
        let audio = app.audio.as_mut().unwrap();
        audio.toggle();
        std::thread::sleep(Duration::from_millis(100));
        let paused = audio.position();
        assert!(app.select_output(Some(missing())).is_err());
        assert_eq!(app.library.output_device, Some(choice.clone()));
        assert_eq!(
            app.audio.as_ref().unwrap().output.choice,
            Some(choice.clone())
        );
        app.select_output(None).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!app.playing());
        assert!((app.position() - paused).abs() < 0.03);
        let audio = app.audio.as_mut().unwrap();
        audio.toggle();
        audio.fade = 4.;
        audio.load(&path, 30., 0.).unwrap();
        app.select_output(Some(choice)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let audio = app.audio.as_mut().unwrap();
        audio.tick();
        assert!(audio.playing() && audio.position() > 0.);
        audio.seek(12.).unwrap();
        assert!(audio.position() >= 12.);
        audio.stop();
    }
}
