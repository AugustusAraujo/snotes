//! Ponto de entrada do app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod editor;
mod ink_canvas;
mod library_view;
mod media;
mod settings_view;
mod theme;

/// Entrada de mesa digitalizadora (octotablet) — só com a feature `octotablet`.
/// Ainda não é chamada pelo app (ver `stylus.rs`), por isso o `allow`.
#[cfg(feature = "octotablet")]
#[allow(dead_code)]
mod stylus;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Samsung Notes")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Samsung Notes",
        options,
        Box::new(|cc| Ok(Box::new(app::NotesApp::new(cc)))),
    )
}
