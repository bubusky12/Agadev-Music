//! Session-only diagnostics. Neither the event payloads nor the clipboard
//! formatter accept arbitrary error text, file names, media URLs or headers.
use super::*;
use remote::{RangeError, SessionRefresh, Snapshot};
use std::{
    collections::VecDeque,
    fmt::{self, Write},
};

const LIMIT: usize = 50;

#[derive(Default)]
pub(super) struct Monitor {
    checked: Option<Instant>,
    seen: u32,
    pending: bool,
    refresh: SessionRefresh,
}

impl Monitor {
    pub fn due(&mut self) -> bool {
        if self
            .checked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return false;
        }
        self.checked = Some(Instant::now());
        true
    }

    pub fn observe(&mut self, s: Snapshot) -> Option<Event> {
        let count = s.failed_requests.saturating_sub(self.seen);
        self.seen = s.failed_requests;
        let pending = std::mem::replace(&mut self.pending, s.retrying && !s.failed);
        let previous = std::mem::replace(&mut self.refresh, s.refresh);
        if previous != s.refresh && s.refresh != SessionRefresh::Idle {
            return Some(Event::Refresh(s.refresh));
        }
        if count > 0 {
            Some(Event::Transfer {
                count,
                last: s.last_failure?,
                recovered: !s.retrying && !s.failed,
            })
        } else if pending && !s.retrying && !s.failed {
            Some(Event::Refilled)
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub(super) enum Failure {
    Open,
    Prepare,
    Sequential,
    Transfer(RangeError),
    Timeout,
    Worker,
    Output,
}

pub(super) enum Event {
    StartupFailed,
    Denied,
    Refresh(SessionRefresh),
    CacheFallback,
    CacheReady,
    CacheFailed,
    VideoFailed,
    Transfer {
        count: u32,
        last: RangeError,
        recovered: bool,
    },
    Refilled,
    Interrupted {
        reason: &'static str,
        error: Option<RangeError>,
        ahead: Option<f32>,
    },
    RetryFailed {
        attempt: u8,
        cause: Failure,
        delay: Option<u64>,
    },
    Sequential,
    Restored(u8),
    Offline,
    Exhausted,
    Output {
        disconnected: bool,
        reopened: bool,
    },
}

impl Event {
    pub fn interruption(s: Option<Snapshot>, starved: bool, fault: bool) -> Self {
        let reason = if s.is_some_and(|s| s.read_timeout) {
            "Batas waktu menunggu data audio terlewati"
        } else if s.is_some_and(|s| s.failed) {
            "Pengisian buffer gagal"
        } else if starved {
            "Dekoder berhenti memasok audio"
        } else if fault {
            "Gagal membaca atau mendekode audio"
        } else {
            "Audio berakhir sebelum data lengkap"
        };
        Self::Interrupted {
            reason,
            error: s
                .filter(|s| s.retrying || s.failed)
                .and_then(|s| s.last_failure),
            ahead: s.and_then(|s| s.ahead),
        }
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied => f.write_str("Akses audio ditolak (HTTP 403). Percobaan otomatis dihentikan. Tekan Play untuk mencoba lagi."),
            Self::Refresh(state) => write!(f, "HTTP 403 · {}", refresh_label(*state)),
            Self::StartupFailed => f.write_str("Gagal memulai streaming"),
            Self::CacheFallback => f.write_str("Streaming gagal, mencoba unduh ke cache"),
            Self::CacheReady => f.write_str("Pemutaran dimulai dari cache"),
            Self::CacheFailed => f.write_str("Gagal mengunduh ke cache"),
            Self::VideoFailed => f.write_str("Video tidak tersedia, beralih ke audio"),
            Self::Transfer {
                count,
                last,
                recovered,
            } => {
                write!(f, "{count} permintaan gagal · terakhir {last}")?;
                if *recovered {
                    f.write_str(" · data kembali masuk")?;
                }
                Ok(())
            }
            Self::Refilled => f.write_str("Data audio kembali masuk"),
            Self::Interrupted {
                reason,
                error,
                ahead,
            } => {
                write!(f, "Terputus · {reason}")?;
                if let Some(e) = error {
                    write!(f, " · {e}")?;
                }
                if let Some(n) = ahead {
                    write!(f, " · buffer ~{n:.1} dtk")?;
                }
                Ok(())
            }
            Self::RetryFailed {
                attempt,
                cause,
                delay,
            } => {
                write!(f, "Percobaan {attempt} · ")?;
                match cause {
                    Failure::Open => f.write_str("Gagal membuka sumber audio"),
                    Failure::Prepare => f.write_str("Gagal memuat audio di posisi ini"),
                    Failure::Sequential => {
                        f.write_str("Pembacaan berurutan gagal mencapai posisi terakhir")
                    }
                    Failure::Transfer(issue) => write!(f, "Gagal memuat potongan audio ({issue})"),
                    Failure::Timeout => f.write_str("Waktu penyambungan habis"),
                    Failure::Worker => f.write_str("Proses penyambungan berhenti"),
                    Failure::Output => f.write_str("Output audio tidak siap"),
                }?;
                match delay {
                    Some(0) => f.write_str(" · coba lagi sekarang"),
                    Some(n) => write!(f, " · coba lagi dalam {n} dtk"),
                    None => f.write_str(" · batas percobaan tercapai"),
                }
            }
            Self::Sequential => {
                f.write_str("Membuka ulang dan membaca berurutan sampai posisi terakhir")
            }
            Self::Restored(n) => write!(f, "Streaming tersambung kembali · percobaan {n}"),
            Self::Offline => f.write_str("Penyambungan dijeda karena mode offline"),
            Self::Exhausted => f.write_str("Batas percobaan penyambungan tercapai"),
            Self::Output {
                disconnected,
                reopened,
            } => {
                f.write_str(if *disconnected {
                    "Perangkat audio terputus"
                } else {
                    "Output audio macet"
                })?;
                f.write_str(if *reopened {
                    " · berhasil dibuka kembali"
                } else {
                    " · gagal dibuka kembali"
                })
            }
        }
    }
}

fn refresh_label(state: SessionRefresh) -> &'static str {
    match state {
        SessionRefresh::Idle => "",
        SessionRefresh::Pending => "Memperbarui sesi streaming…",
        SessionRefresh::Resumed => "Sesi diperbarui, data audio kembali masuk",
        SessionRefresh::Failed => "Pembaruan sesi belum memulihkan audio",
    }
}

struct Entry {
    id: usize,
    at: f32,
    time: (u8, u8, u8),
    event: Event,
}

impl Entry {
    fn stamp(&self) -> String {
        let (h, m, s) = self.time;
        format!("{h:02}:{m:02}:{s:02}  ·  {}", clock(self.at))
    }
}

#[derive(Default)]
pub(super) struct Log {
    entries: VecDeque<Entry>,
    copied: Option<Instant>,
}

impl Log {
    pub fn record(&mut self, id: usize, at: f32, event: Event) {
        if self.entries.len() == LIMIT {
            self.entries.pop_back();
        }
        self.entries.push_front(Entry {
            id,
            at,
            event,
            time: wrapped::local_date().to_hms(),
        });
    }
}

impl App {
    fn stream_status(&self) -> String {
        if self.waiting.is_some() {
            return "Memuat audio online…".into();
        }
        let Some(id) = self.current else {
            return "Belum ada lagu".into();
        };
        let source = if self.video.playhead().is_some() {
            "Video YouTube"
        } else if self.connection.is_some() {
            "Streaming langsung"
        } else if !self.audio.as_ref().is_some_and(Audio::loaded) {
            return "Tidak ada pemutaran aktif".into();
        } else if self.library.queue_video(id).is_some() {
            "File cache"
        } else {
            "File lokal"
        };
        let state =
            self.retry_status()
                .unwrap_or_else(|| if self.playing() { "Diputar" } else { "Dijeda" });
        format!("{source}  ·  {state}  ·  {}", clock(self.position()))
    }

    fn buffer_status(&self) -> Option<String> {
        if self.video.playhead().is_some() {
            return None;
        }
        let s = self.stream_snapshot()?;
        let mut text = format!(
            "Buffer ~{:.1} dtk  ·  target {:.0} dtk",
            s.ahead?, s.target?
        );
        if let Some(d) = s.elapsed {
            let _ = write!(text, "  ·  permintaan terakhir {} ms", d.as_millis());
        }
        let _ = write!(text, "  ·  {} gagal", s.failed_requests);
        if s.refresh != SessionRefresh::Idle {
            let _ = write!(text, "  ·  {}", refresh_label(s.refresh));
        }
        Some(text)
    }

    pub(super) fn streaming_report(&self) -> String {
        let mut report = format!(
            "Agadev Music {} · {} · Streaming Diagnostics\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.stream_status()
        );
        if let Some(stats) = self.buffer_status() {
            let _ = writeln!(report, "{stats}");
        }
        // Number songs only within this copy so switches are visible without
        // exposing library indices or stable track identifiers.
        let mut songs = Vec::new();
        report.push_str("Lagu · jam · posisi · kejadian (terlama ke terbaru)\n");
        for entry in self.diagnostics.entries.iter().rev() {
            let n = songs
                .iter()
                .position(|id| *id == entry.id)
                .unwrap_or_else(|| {
                    songs.push(entry.id);
                    songs.len() - 1
                })
                + 1;
            let _ = writeln!(report, "#{n}  ·  {}  ·  {}", entry.stamp(), entry.event);
        }
        report
    }

    pub(super) fn streaming_diagnostics(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Streaming Diagnostics").strong().size(18.))
            .show(ui, |ui| {
                ui.label(self.stream_status());
                if let Some(stats) = self.buffer_status() { ui.weak(stats); }
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("Riwayat sesi  ·  {}/{LIMIT}", self.diagnostics.entries.len()));
                    if ui.button("Salin laporan").clicked() {
                        ui.ctx().copy_text(self.streaming_report());
                        self.diagnostics.copied = Some(Instant::now());
                        ui.ctx().request_repaint_after(Duration::from_secs(2));
                    }
                    if ui.add_enabled(!self.diagnostics.entries.is_empty(), egui::Button::new("Bersihkan")).clicked() {
                        self.diagnostics = Log::default();
                    }
                    if self.diagnostics.copied.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                        ui.weak("Tersalin");
                    }
                });
                ui.weak("Riwayat hilang saat aplikasi ditutup. Laporan tidak menyertakan judul, tautan, atau data login.");
                if self.diagnostics.entries.is_empty() {
                    ui.label("Belum ada gangguan yang tercatat.");
                    return;
                }
                egui::ScrollArea::vertical().id_salt("stream-events").max_height(220.)
                    .auto_shrink([false,true]).show(ui, |ui| {
                        for item in &self.diagnostics.entries {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.weak(item.stamp());
                                if let Some(track) = self.library.tracks.get(item.id) {
                                    ui.add(egui::Label::new(RichText::new(&track.title).strong()).truncate());
                                }
                            });
                            ui.label(item.event.to_string());
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_failures_are_grouped_and_recovery_is_logged_once() {
        let mut monitor = Monitor::default();
        let mut s = Snapshot {
            ahead: Some(12.),
            target: Some(35.),
            elapsed: Some(Duration::from_millis(400)),
            failed_requests: 2,
            last_failure: Some(RangeError::Http(503)),
            retrying: true,
            read_timeout: false,
            failed: false,
            refresh: SessionRefresh::Idle,
        };
        assert!(monitor.due() && !monitor.due());
        let first = monitor.observe(s).unwrap().to_string();
        assert!(first.contains("2 permintaan gagal") && first.contains("HTTP 503"));
        assert!(monitor.observe(s).is_none());
        s.retrying = false;
        assert!(matches!(monitor.observe(s), Some(Event::Refilled)));
        assert!(monitor.observe(s).is_none());
        s.failed_requests += 1;
        assert!(matches!(
            monitor.observe(s),
            Some(Event::Transfer {
                count: 1,
                recovered: true,
                ..
            })
        ));
        // A stale HTTP failure must not be blamed for a later decoder stall.
        assert!(!Event::interruption(Some(s), true, false)
            .to_string()
            .contains("503"));

        s.failed_requests += 1;
        s.last_failure = Some(RangeError::Http(403));
        s.retrying = true;
        s.refresh = SessionRefresh::Pending;
        assert!(monitor
            .observe(s)
            .unwrap()
            .to_string()
            .contains("Memperbarui sesi"));
        assert!(monitor.observe(s).is_none());
        s.retrying = false;
        s.refresh = SessionRefresh::Resumed;
        assert!(monitor
            .observe(s)
            .unwrap()
            .to_string()
            .contains("data audio kembali"));
        assert!(monitor.observe(s).is_none());
    }

    #[test]
    fn bounded_private_report_and_clear() {
        let mut app = App::from_library(Library::default(), false, String::new());
        app.current = Some(0);
        app.library.tracks.push(Track {
            path: PathBuf::from("private-location.m4a"),
            title: "Private song".into(),
            artist: "Private artist".into(),
            album: String::new(),
            seconds: 120.,
        });
        app.last_playback = "https://example.org/?token=private".into();
        app.status = "Cookie private".into();
        for n in 0..LIMIT + 2 {
            app.diagnostics.record(0, n as f32, Event::StartupFailed);
        }
        let log = &app.diagnostics.entries;
        assert_eq!(log.len(), LIMIT);
        assert_eq!(log.back().unwrap().at, 2.);
        let report = app.streaming_report();
        assert_eq!(report.matches("Gagal memulai streaming").count(), LIMIT);
        assert!(report.find("0:02  ·").unwrap() < report.find("0:51  ·").unwrap());
        assert!(!report.to_lowercase().contains("private"));
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |a: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(650., 500.),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| a.streaming_diagnostics(ui));
            })
        };
        let click = |a: &mut App, label: &str| {
            let frame = draw(a, vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            let event = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            draw(a, vec![egui::Event::PointerMoved(pos), event(true)]);
            draw(a, vec![event(false)])
        };
        click(&mut app, "Streaming Diagnostics");
        let visible = draw(&mut app, vec![]);
        assert!(visible.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Private song")
        ));
        let output = click(&mut app, "Salin laporan");
        assert!(output
            .platform_output
            .commands
            .iter()
            .any(|cmd| { matches!(cmd, egui::OutputCommand::CopyText(text) if text == &report) }));
        click(&mut app, "Bersihkan");
        assert!(!app.streaming_report().contains("Gagal memulai streaming"));
        assert_eq!(app.current, Some(0));
    }
}
