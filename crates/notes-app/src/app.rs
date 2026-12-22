//! Estado e tela principal. Estrutura:
//! - `app.rs` (este arquivo): estado global, rotas, diálogos, `eframe::App`.
//! - `library_view.rs`: painel lateral (pastas, busca, lixeira) e lista de notas.
//! - `editor.rs`: composer (barra de ferramentas, páginas, texto, imagens).
//! - `ink_canvas.rs`: entrada da caneta (egui Touch com pressão, mouse como reserva) e pintura.
//! - `dialogs.rs`: novas pastas, confirmações, senha, exportar.
//! - `settings_view.rs`: janela de configurações.

use eframe::egui;

pub struct NotesApp;

impl NotesApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let _ = cc;
        Self
    }
}

impl eframe::App for NotesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Samsung Notes (Rust)");
        });
    }
}
