//! Samsung Notes (Rust) — lib + ponto de entrada.
//!
//! - `lib.rs` (este arquivo): módulos do app, raiz de dados (`data_root`) e entry points.
//! - `main.rs`: binário de desktop (`samsung-notes`), só chama [`run`].
//! - `app.rs`: estado global, rotas, diálogos, `eframe::App`.
//! - `library_view.rs`: painel lateral (pastas, busca, lixeira) e lista de notas.
//! - `editor.rs`: composer (barra de ferramentas, páginas, texto, imagens).
//! - `ink_canvas.rs`: entrada da caneta (egui Touch com pressão, mouse como reserva) e pintura.
//! - `dialogs.rs`: novas pastas, confirmações, senha, exportar.
//! - `settings_view.rs`: janela de configurações.
//!
//! No Android a `cdylib` é carregada pelo `NativeActivity` e o entry point é
//! [`android_main`], que recebe a pasta privada do app e a registra como raiz de dados.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::OnceLock;

pub mod app;
pub mod dialogs;
pub mod editor;
pub mod ink_canvas;
pub mod library_view;
pub mod media;
pub mod settings_view;
pub mod theme;

pub use app::NotesApp;

/// Entrada de mesa digitalizadora (octotablet) — só com a feature `octotablet`.
/// Ainda não é chamada pelo app (ver `stylus.rs`), por isso o `allow`.
#[cfg(feature = "octotablet")]
#[allow(dead_code)]
pub mod stylus;

static DATA_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Define a pasta de dados usada por [`NotesApp::new`] no lugar de `Store::default_root()`.
///
/// No Android é chamada por [`android_main`] com `internal_data_path()` (pasta privada do app,
/// `/data/user/0/<pacote>/files`). Só a primeira chamada tem efeito.
pub fn set_data_root(path: PathBuf) {
    let _ = DATA_ROOT.set(path);
}

/// Raiz de dados fixada por [`set_data_root`], se houver.
pub fn data_root() -> Option<PathBuf> {
    DATA_ROOT.get().cloned()
}

/// Pasta para exportações quando o sistema não tem um diretório de Documentos
/// (Android: `dirs::document_dir()` é `None`). Fica em `<data_root>/export`.
pub fn export_dir() -> Option<PathBuf> {
    DATA_ROOT.get().map(|root| root.join("export"))
}

/// Janela padrão do app. No Android a janela já ocupa a tela inteira e não há
/// tamanho mínimo (o tamanho é o do dispositivo).
fn native_options() -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default().with_title("Samsung Notes");
    if cfg!(target_os = "android") {
        viewport = viewport.with_resizable(false);
    } else {
        viewport = viewport
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]);
    }
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

/// Roda o app nas plataformas desktop (Windows, Linux, macOS).
pub fn run() -> eframe::Result<()> {
    eframe::run_native(
        "Samsung Notes",
        native_options(),
        Box::new(|cc| Ok(Box::new(NotesApp::new(cc)))),
    )
}

/// Entry point Android (`NativeActivity`). O `android-activity` chama esta função
/// com o handle do app; o `winit` recebe o mesmo handle pelo `EventLoopBuilder`.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    if let Some(path) = app.internal_data_path() {
        set_data_root(path);
    }

    let mut options = native_options();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_android_app(app);
    }));

    eframe::run_native(
        "Samsung Notes",
        options,
        Box::new(|cc| Ok(Box::new(NotesApp::new(cc)))),
    )
    .expect("eframe::run_native no Android");
}
