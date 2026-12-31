//! Optional desktop policies. Visual cadence must never delay transport deadlines.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    gaming: bool,
    pub(super) adaptive: bool,
    adaptive_fps_v2: bool,
    pub(super) monitor: bool,
    extra_games: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gaming: false,
            adaptive: false,
            adaptive_fps_v2: true,
            monitor: false,
            extra_games: String::new(),
        }
    }
}

// Only adjust requests for sustained motion. Input, one-shot animations
// and transport events still wake egui independently.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Activity {
    #[default]
    Off,
    Interactive,
    Idle,
    Background,
}

const BACKGROUND: Duration = Duration::from_millis(200);
const IDLE: Duration = Duration::from_nanos(1_000_000_000 / 15);
const IDLE_AFTER: f64 = 1.25;

#[derive(Default)]
pub(super) struct State {
    pub(super) gaming: bool,
    last_probe: Option<Instant>,
    cost: f32,
    slow: bool,
    visual_floor: Duration,
    activity: Activity,
    last_input: Option<f64>,
    monitor: Monitor,
}

#[derive(Default)]
struct Monitor {
    last: Option<Instant>,
    frames: u32,
    fps: Option<f32>,
    times: Option<(u64, u64)>,
    cpu: Option<f32>,
    memory: Option<usize>,
    total_working_set: Option<usize>,
}

fn cpu_percent(previous: (u64, u64), current: (u64, u64)) -> Option<f32> {
    let used = current.0.checked_sub(previous.0)?;
    let total = current.1.checked_sub(previous.1)?;
    (total > 0).then(|| (100. * used as f32 / total as f32).min(100.))
}

impl Monitor {
    fn sample(&mut self, now: Instant) {
        let elapsed = self.last.map(|last| now.saturating_duration_since(last));
        if elapsed.is_some_and(|d| d < Duration::from_secs(1)) {
            return;
        }
        self.fps = elapsed.map(|d| self.frames as f32 / d.as_secs_f32());
        self.frames = 0;
        self.last = Some(now);
        #[cfg(windows)]
        {
            let times = agadev_metrics::cpu_times();
            self.cpu = self.times.zip(times).and_then(|(a, b)| cpu_percent(a, b));
            self.times = times;
            let memory = agadev_metrics::memory_bytes();
            self.memory = memory.private_working_set;
            self.total_working_set = memory.working_set;
        }
    }

    fn ram_detail(&self) -> String {
        let total = self.total_working_set.map_or_else(
            || "--".into(),
            |bytes| format!("{:.1}", bytes as f64 / 1048576.),
        );
        format!("RAM utama: private working set proses ini, seperti kolom Memory Task Manager.\nTotal working set: {total} MB, termasuk memori bersama.\nPembaruan sekitar 1 detik. MB memakai 1.048.576 byte. Angka dapat sedikit berbeda karena waktu pengambilan sampel.")
    }

    fn line(&self) -> String {
        let cpu = self.cpu.map_or_else(|| "--".into(), |p| format!("{p:.1}%"));
        let ram = self
            .memory
            .map_or_else(|| "--".into(), |n| format!("{:.1}", n as f64 / 1048576.));
        let fps = self.fps.map_or_else(|| "--".into(), |v| format!("{v:.0}"));
        format!("CPU {cpu}  \u{b7}  {ram} MB  \u{b7}  {fps} FPS")
    }
}

impl State {
    pub(super) fn count_frame(&mut self) {
        self.monitor.frames = self.monitor.frames.saturating_add(1);
    }
    pub(super) fn frame_cost(&mut self, seconds: Option<f32>) {
        if let Some(s) = seconds.filter(|x| x.is_finite()) {
            // A short smoothing window and two thresholds avoid oscillation.
            self.cost += 0.18 * (s.clamp(0., 0.08) - self.cost);
            self.slow = self.cost > if self.slow { 0.009 } else { 0.015 };
        }
    }

    fn cadence(&self, adaptive: bool, focused: bool) -> Duration {
        if self.activity == Activity::Background {
            BACKGROUND
        } else if self.gaming {
            Duration::from_millis(160)
        } else if !adaptive {
            Duration::ZERO
        } else if !focused {
            Duration::from_millis(125)
        } else if self.slow {
            Duration::from_millis(50)
        } else {
            Duration::ZERO
        }
    }

    fn update_activity(&mut self, ctx: &egui::Context, enabled: bool, focused: bool) {
        if !enabled || !focused {
            self.last_input = None;
            self.activity = if enabled {
                Activity::Background
            } else {
                Activity::Off
            };
            return;
        }
        let (now, input) = ctx.input(|i| {
            let input = i.smooth_scroll_delta != Vec2::ZERO
                || i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerButton { .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::Key { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Touch { .. }
                            | egui::Event::Zoom(_)
                            | egui::Event::Paste(_)
                    )
                });
            (i.time, input)
        });
        // Evaluate on an existing frame. Never create an idle timer that
        // would wake a paused player, or count a stationary hover as input.
        let last = self.last_input.get_or_insert(now);
        if input || now < *last {
            *last = now;
        }
        self.activity = if now - *last >= IDLE_AFTER {
            Activity::Idle
        } else {
            Activity::Interactive
        };
    }

    pub(super) fn desktop_interval(&self, regular: Duration) -> Duration {
        let interval = regular.max(self.visual_floor);
        if self.activity == Activity::Idle {
            interval.max(IDLE)
        } else {
            interval
        }
    }

    pub(super) fn fps_v2_active(&self) -> bool {
        self.activity != Activity::Off
    }
}

impl App {
    pub(super) fn update_performance(&mut self, ctx: &egui::Context) {
        let (focused, minimized) = ctx.input(|i| (i.focused, i.viewport().minimized == Some(true)));
        let desktop = self.island.is_none() && !self.mini && self.cinema.is_none();
        let v2 = desktop && !minimized && self.liquid_v2();
        let opts = &self.library.performance;
        let now = Instant::now();
        let p = &mut self.performance;
        if opts.gaming && desktop && !focused && !minimized {
            if p.last_probe
                .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(2))
            {
                #[cfg(windows)]
                {
                    p.gaming = agadev_metrics::foreground_game(&opts.extra_games);
                }
                p.last_probe = Some(now);
            }
            // If the game exits with the player paused, resume deferred covers
            // without waiting for a click. An idle desktop otherwise stays asleep.
            if p.gaming {
                rendering::after(ctx, Duration::from_secs(2));
            }
        } else {
            p.last_probe = None;
            p.gaming = false;
        }
        p.update_activity(ctx, v2 && opts.adaptive_fps_v2, focused);
        let floor = if desktop && !minimized {
            p.cadence(opts.adaptive, focused)
        } else {
            Duration::ZERO
        };
        if floor != p.visual_floor {
            p.visual_floor = floor;
            rendering::set_visual_floor(ctx, floor);
        }
        self.art.defer_covers(p.gaming);
        if opts.monitor && desktop && !minimized && self.page != Page::NowPlaying {
            p.monitor.sample(now);
            rendering::after(ctx, Duration::from_secs(1));
        } else {
            p.monitor = Monitor::default();
        }
    }

    fn monitor_detail(&self) -> String {
        let buffer = if self.video.playhead().is_none() {
            self.stream_snapshot().and_then(|s| s.ahead)
        } else {
            None
        };
        let buffer = buffer.map_or_else(
            || "Buffer streaming tidak tersedia".into(),
            |x| format!("Buffer audio ~{x:.1} dtk"),
        );
        let mode = if self.performance.gaming {
            "Gaming Mode aktif"
        } else if self.performance.activity == Activity::Background {
            "Adaptive FPS V2 · Latar belakang"
        } else if self.performance.activity == Activity::Idle {
            "Adaptive FPS V2 · Diam"
        } else if !self.performance.visual_floor.is_zero() {
            "Rendering hemat"
        } else if self.performance.fps_v2_active() {
            "Adaptive FPS V2 · Interaktif"
        } else {
            "Rendering normal"
        };
        format!("{buffer}  \u{b7}  {mode}")
    }

    pub(super) fn monitor_header(&self, ui: &mut egui::Ui) {
        if self.library.performance.monitor {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(193., 34.), Sense::hover());
            let painter = ui.painter().with_clip_rect(rect);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                self.performance.monitor.line(),
                FontId::proportional(12.),
                ui.visuals().text_color(),
            );
            response.on_hover_ui(|ui| {
                ui.label(self.performance.monitor.ram_detail());
                ui.separator();
                ui.label(self.monitor_detail());
            });
        }
    }

    pub(super) fn performance_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Performa").strong().size(18.));
        let v2 = self.liquid_v2();
        let opts = &mut self.library.performance;
        let mut changed = ui.checkbox(&mut opts.gaming, "Gaming Mode").changed();
        if opts.gaming {
            ui.weak("Saat game aktif di depan, kurangi animasi dan tunda pemuatan sampul. Mendukung layar penuh Direct3D dan sejumlah game termasuk Minecraft.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Game tambahan");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut opts.extra_games)
                        .char_limit(512)
                        .desired_width(240.)
                        .hint_text("game.exe, game2.exe"),
                );
                if response.changed() {
                    self.performance.last_probe = None;
                }
                changed |= response.lost_focus();
            });
        }
        changed |= ui
            .checkbox(&mut opts.adaptive, "Adaptive GPU Rendering")
            .changed();
        ui.weak(
            "Kurangi frekuensi gambar ulang saat aplikasi di latar belakang atau render melambat.",
        );
        if v2 {
            changed |= ui
                .checkbox(&mut opts.adaptive_fps_v2, "Adaptive FPS V2")
                .changed();
            ui.weak("Liquid Glass V2 mengurangi animasi rutin saat layar diam atau jendela di latar belakang. Scroll dan kontrol tetap langsung merespons.");
        }
        changed |= ui
            .checkbox(&mut opts.monitor, "Performance Monitor")
            .changed();
        if opts.monitor {
            ui.label(self.performance.monitor.line())
                .on_hover_text(self.performance.monitor.ram_detail());
            ui.label(self.monitor_detail());
            ui.weak("RAM memakai private working set seperti Task Manager. Arahkan kursor ke angka untuk melihat total working set. FPS antarmuka bisa turun saat layar diam.");
        }
        if changed {
            self.request_library_save();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_and_native_frame_samples_are_rate_limited() {
        assert_eq!(cpu_percent((20, 50), (30, 90)), Some(25.));
        assert_eq!(cpu_percent((20, 50), (30, 50)), None);
        assert_eq!(cpu_percent((20, 50), (10, 60)), None);
        let mut m = Monitor::default();
        let now = Instant::now();
        m.sample(now);
        m.frames = 24;
        m.sample(now + Duration::from_millis(900));
        assert_eq!(m.frames, 24);
        m.sample(now + Duration::from_secs(2));
        assert_eq!(m.fps, Some(12.));
        #[cfg(windows)]
        {
            assert!(m.memory.unwrap() > 0);
            assert!(m.total_working_set.unwrap() >= m.memory.unwrap());
            assert!(m.times.is_some());
        }
    }

    #[test]
    fn monitor_uses_private_ram_and_keeps_total_in_tooltip() {
        let m = Monitor {
            memory: Some(48_549_888),
            total_working_set: Some(113_246_208),
            ..Default::default()
        };
        assert_eq!(m.line(), "CPU --  ·  46.3 MB  ·  -- FPS");
        assert!(!m.line().contains("108.0"));
        assert!(m.ram_detail().contains("Total working set: 108.0 MB"));
        let missing = Monitor::default();
        assert!(missing.line().contains("-- MB"));
        assert!(missing.ram_detail().contains("Total working set: -- MB"));
    }

    #[test]
    fn policies_are_opt_in_and_follow_focus_and_render_cost() {
        let lib: Library = serde_json::from_str("{}").unwrap();
        assert_eq!(lib.performance, Options::default());
        let opts = Options {
            gaming: true,
            adaptive: true,
            adaptive_fps_v2: false,
            monitor: true,
            extra_games: "example.exe".into(),
        };
        let mut a = App::from_library(lib, false, String::new());
        a.library.performance = opts.clone();
        let saved: Library =
            serde_json::from_slice(&serde_json::to_vec(&a.library).unwrap()).unwrap();
        assert_eq!(saved.performance, opts);
        let p = &mut a.performance;
        for _ in 0..12 {
            p.frame_cost(Some(0.032));
        }
        assert_eq!(p.cadence(false, true), Duration::ZERO);
        assert_eq!(p.cadence(true, true), Duration::from_millis(50));
        assert_eq!(p.cadence(true, false), Duration::from_millis(125));
        for _ in 0..24 {
            p.frame_cost(Some(0.002));
        }
        assert_eq!(p.cadence(true, true), Duration::ZERO);
        let ctx = egui::Context::default();
        p.gaming = true;
        p.last_probe = Some(Instant::now());
        let frame = |a: &mut App, focused| {
            let _ = ctx.run(
                egui::RawInput {
                    focused,
                    ..Default::default()
                },
                |ctx| a.update_performance(ctx),
            );
            a.performance.visual_floor
        };
        assert_eq!(frame(&mut a, false), Duration::from_millis(160));
        assert_eq!(frame(&mut a, true), Duration::ZERO);
        assert!(!a.performance.gaming);
        assert!(a.performance.monitor.last.is_some());
        a.mini = true;
        assert_eq!(frame(&mut a, false), Duration::ZERO);
        assert!(a.performance.monitor.last.is_none());
        a.mini = false;
        a.enter_island(&ctx);
        assert_eq!(frame(&mut a, false), Duration::ZERO);
        assert!(a.performance.monitor.last.is_none());
    }

    #[test]
    fn v2_uses_real_input_and_does_not_wake_a_static_screen() {
        let library: Library = serde_json::from_str(
            r#"{"offline":true,"liquid_glass":true,"glass_version":"V2","performance":{"adaptive":true}}"#,
        ).unwrap();
        assert!(library.performance.adaptive_fps_v2);
        let mut app = App::from_library(library, false, String::new());
        let ctx = egui::Context::default();
        let frame = |app: &mut App, t, focused, events| {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(t),
                    focused,
                    events,
                    ..Default::default()
                },
                |ctx| app.update_performance(ctx),
            );
            (
                app.performance.desktop_interval(rendering::MOTION),
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        assert_eq!(frame(&mut app, 0., true, vec![]).0, rendering::MOTION);
        assert_eq!(frame(&mut app, 1., true, vec![]).0, rendering::MOTION);
        assert_eq!(frame(&mut app, 1.25, true, vec![]), (IDLE, Duration::MAX));
        let cursor = egui::Event::PointerMoved(egui::pos2(45., 62.));
        assert_eq!(frame(&mut app, 2., true, vec![cursor]).0, rendering::MOTION);
        assert_eq!(frame(&mut app, 3.26, true, vec![]).0, IDLE);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -2.),
            modifiers: Default::default(),
        };
        assert_eq!(frame(&mut app, 4., true, vec![wheel]).0, rendering::MOTION);
        assert_eq!(frame(&mut app, 6., true, vec![]).0, IDLE);
        assert_eq!(
            frame(&mut app, 7., true, vec![egui::Event::Text("a".into())]).0,
            rendering::MOTION
        );
        assert_eq!(frame(&mut app, 8., false, vec![]).0, BACKGROUND);
        assert_eq!(frame(&mut app, 10., true, vec![]).0, rendering::MOTION);
        app.library.performance.adaptive_fps_v2 = false;
        assert_eq!(
            frame(&mut app, 12., false, vec![]).0,
            Duration::from_millis(125)
        );
        app.library.performance.adaptive_fps_v2 = true;
        app.library.performance.adaptive = false;
        app.mini = true;
        assert_eq!(frame(&mut app, 14., false, vec![]).0, rendering::MOTION);
        app.mini = false;
        app.library.glass_version = crate::interface::liquid::GlassVersion::V1;
        assert_eq!(frame(&mut app, 16., false, vec![]).0, rendering::MOTION);
        app.library.liquid_glass = false;
        assert_eq!(frame(&mut app, 18., false, vec![]).0, rendering::MOTION);
    }

    #[test]
    fn settings_switches_can_be_changed_independently() {
        let mut app = App::from_library(Library::default(), false, String::new());
        let ctx = egui::Context::default();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 450.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.performance_settings(ui));
                },
            )
        };
        let click = |app: &mut App, name: &str| {
            let output = draw(app, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)]);
        };
        click(&mut app, "Performance Monitor");
        click(&mut app, "Gaming Mode");
        click(&mut app, "Adaptive GPU Rendering");
        let opts = &app.library.performance;
        assert!(opts.gaming && opts.adaptive && opts.monitor);
        click(&mut app, "Gaming Mode");
        let opts = &app.library.performance;
        assert!(!opts.gaming && opts.adaptive && opts.monitor);
        let hidden = draw(&mut app, vec![]);
        assert!(!hidden.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "Adaptive FPS V2")));
        app.library.liquid_glass = true;
        app.library.glass_version = crate::interface::liquid::GlassVersion::V2;
        click(&mut app, "Adaptive FPS V2");
        let saved: Library =
            serde_json::from_slice(&serde_json::to_vec(&app.library).unwrap()).unwrap();
        assert!(
            !saved.performance.adaptive_fps_v2
                && saved.performance.adaptive
                && saved.performance.monitor
        );
    }
}
