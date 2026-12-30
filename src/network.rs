//! The artwork store follows the selected cache directory. The catalog cache
//! belongs to one app session and is never serialized.
use crate::{
    cover_store::{Store, Usage},
    metadata_cache, stream, App,
};
use eframe::egui;
use std::sync::{mpsc, Arc};

#[derive(Default)]
pub(super) struct State {
    pub(super) metadata: Arc<metadata_cache::Cache>,
    next_expiry: Option<std::time::Instant>,
    store: Option<Arc<Store>>,
    pending: Option<mpsc::Receiver<std::io::Result<Usage>>>,
    usage: Option<Usage>,
    error: Option<String>,
}

impl State {
    pub(super) fn cleanup(&mut self, ctx: &egui::Context, now: std::time::Instant) {
        if self.metadata.changed() || self.next_expiry.is_some_and(|t| now >= t) {
            self.next_expiry = self.metadata.prune_expired();
        }
        if let Some(at) = self.next_expiry {
            crate::rendering::after(ctx, at.saturating_duration_since(now));
        }
    }

    fn inspect(&mut self, ctx: &egui::Context, clear: bool) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        std::thread::spawn(move || {
            let _ = tx.send(store.inspect(clear));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(usage)) => self.usage = Some(usage),
            Ok(Err(e)) => self.error = Some(format!("Cache sampul tidak bisa diakses. {e}")),
            Err(_) => self.error = Some("Pemeriksaan cache terhenti.".into()),
        }
        self.pending = None;
    }
}

impl App {
    pub(super) fn configure_network_cache(&mut self) {
        self.network = State::default();
        if self.saving {
            self.network.store = stream::store_dir().map(|dir| Arc::new(Store::new(&dir)));
        }
        self.attach_store();
    }

    fn attach_store(&mut self) {
        self.art.suspend();
        self.art.store = self
            .network
            .store
            .clone()
            .filter(|_| self.library.network_cache);
    }

    pub(super) fn reset_network_memory(&mut self) {
        self.network.metadata = Default::default();
        self.network.next_expiry = None;
        self.art = Default::default();
        self.attach_store();
    }

    fn clear_network_cache(&mut self, ctx: &egui::Context) {
        // Old catalog workers can only finish into the detached cache.
        self.network.metadata = Default::default();
        self.network.next_expiry = None;
        self.art.suspend();
        self.art.retry_missing();
        self.network.inspect(ctx, true);
    }

    pub(super) fn network_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new("Smart Network Cache")
                .strong()
                .size(18.),
        );
        if ui
            .checkbox(
                &mut self.library.network_cache,
                "Gunakan kembali sampul dan hasil katalog publik",
            )
            .changed()
        {
            self.network.metadata = Default::default();
            self.attach_store();
            self.save();
        }
        ui.weak("Sampul disimpan di disk hingga 7 hari. Katalog dan pencarian hanya di RAM selama 2–5 menit.");
        let state = &mut self.network;
        state.poll();
        if state.usage.is_none()
            && state.pending.is_none()
            && state.error.is_none()
            && self.library.network_cache
        {
            state.inspect(ui.ctx(), false);
        }
        let (pages, bytes) = state.metadata.usage();
        ui.label(format!(
            "{pages} halaman katalog  ·  sekitar {} / 512 KiB RAM",
            bytes.div_ceil(1024)
        ));
        if let Some(err) = &state.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        } else if state.pending.is_some() {
            ui.weak("Memeriksa cache sampul…");
        } else if let Some(usage) = state.usage {
            ui.label(format!(
                "{} sampul  ·  {:.2} / 64 MiB di disk",
                usage.files,
                usage.bytes as f64 / 1048576.0
            ));
        } else if state.store.is_none() {
            ui.weak("Cache disk tidak tersedia.");
        }
        let idle = state.pending.is_none();
        let disk = state.store.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(idle && disk, egui::Button::new("Perbarui ukuran")).clicked() {
                self.network.inspect(ui.ctx(), false);
            }
            if ui.add_enabled(idle && (disk || pages > 0), egui::Button::new("Hapus cache jaringan"))
                .on_hover_text("Hapus sampul di folder cache aktif dan katalog di RAM. Audio, playlist, dan lirik tetap ada.")
                .clicked() {
                self.clear_network_cache(ui.ctx());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;

    #[test]
    fn existing_libraries_opt_in_and_the_switch_persists() {
        let mut library: Library = serde_json::from_str("{}").unwrap();
        assert!(library.network_cache);
        library.network_cache = false;
        let restored: Library =
            serde_json::from_slice(&serde_json::to_vec(&library).unwrap()).unwrap();
        assert!(!restored.network_cache);
        let mut app = App::from_library(restored, false, String::new());
        app.network.store = Some(Arc::new(Store::new(std::path::Path::new("unused"))));
        app.attach_store();
        assert!(app.art.store.is_none());
        app.library.network_cache = true;
        app.attach_store();
        let before = app.network.metadata.clone();
        app.reset_network_memory();
        assert!(!Arc::ptr_eq(&before, &app.network.metadata));
        assert!(Arc::ptr_eq(
            app.art.store.as_ref().unwrap(),
            app.network.store.as_ref().unwrap()
        ));
    }
}
