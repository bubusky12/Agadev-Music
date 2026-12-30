//! GitHub Releases supplies metadata and the SHA-256 of the Windows executable.
use eframe::egui;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows;

#[derive(Default)]
pub(super) struct State {
    receiver: Option<mpsc::Receiver<Result<Status, String>>>,
    last_check: Option<Instant>,
    status: Status,
}

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    NoRelease,
    NeedsAccess,
    Incomplete(String),
    Available(Release),
    Installing,
    Restarting {
        _until_exit: std::process::ChildStdin,
    },
    Error(String),
}

#[derive(Clone)]
struct Release {
    tag: String,
    id: u64,
    size: u64,
    sha256: [u8; 32],
    authenticated: bool,
}

impl State {
    fn start(
        &mut self,
        status: Status,
        ctx: &egui::Context,
        work: impl FnOnce() -> Result<Status, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.receiver = Some(rx);
        self.status = status;
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        self.status = match receiver.try_recv() {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => Status::Error(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Status::Error("Proses update terhenti.".into())
            }
        };
        self.receiver = None;
        if matches!(self.status, Status::Restarting { .. }) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, offline: bool, auto: bool) {
        let ready = SUPPORTED
            && !offline
            && self.receiver.is_none()
            && !matches!(self.status, Status::Restarting { .. });
        let message = if !SUPPORTED {
            "Update otomatis tersedia untuk paket Windows x64.".to_owned()
        } else if offline {
            "Mode offline aktif.".to_owned()
        } else {
            match &self.status {
                Status::Idle => "Periksa rilis Agadev Music di GitHub.".into(),
                Status::Checking => "Memeriksa rilis di GitHub…".into(),
                Status::Current => "Versi terbaru sudah terpasang.".into(),
                Status::NoRelease => "Belum ada rilis yang bisa diakses.".into(),
                Status::NeedsAccess => "Repo privat. Masuk lewat Git Credential Manager dengan akun yang punya akses, lalu periksa lagi.".into(),
                Status::Incomplete(tag) => format!("{tag} belum punya paket Windows x64 yang dapat diverifikasi."),
                Status::Available(release) => format!("Versi {} tersedia. Aplikasi akan dibuka ulang setelah update.", release.tag),
                Status::Installing => "Mengunduh dan memverifikasi update…".into(),
                Status::Restarting { .. } => "Menyiapkan mulai ulang…".into(),
                Status::Error(error) => error.clone(),
            }
        };
        let available = matches!(self.status, Status::Available(_));
        let (install, check) = ui
            .horizontal_wrapped(|ui| {
                ui.label(format!("Agadev Music v{VERSION}"));
                let install = ui
                    .add_enabled(ready && available, egui::Button::new("Update"))
                    .clicked();
                let check = ui
                    .add_enabled(ready, egui::Button::new("Periksa update"))
                    .clicked();
                (install, check)
            })
            .inner;
        ui.weak(message);
        if install {
            if let Status::Available(release) = &self.status {
                let release = release.clone();
                self.start(Status::Installing, ctx, move || install_release(release));
            }
        } else if ready
            && (check
                || auto
                    && self
                        .last_check
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(1800)))
        {
            self.last_check = Some(Instant::now());
            self.start(Status::Checking, ctx, check_release);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
use windows::{check_release, install_release};

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn check_release() -> Result<Status, String> {
    Ok(Status::NoRelease)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install_release(_: Release) -> Result<Status, String> {
    Err("Paket update Windows x64 diperlukan.".into())
}

pub(super) fn run_helper() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    return windows::run_helper();
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    false
}
