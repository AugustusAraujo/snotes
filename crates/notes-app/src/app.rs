//! Estado e tela principal. Estrutura:
//! - `app.rs` (este arquivo): estado global, rotas, diálogos, `eframe::App`.
//! - `library_view.rs`: painel lateral (pastas, busca, lixeira) e lista de notas.
//! - `editor.rs`: composer (barra de ferramentas, páginas, texto, imagens).
//! - `ink_canvas.rs`: entrada da caneta (egui Touch com pressão, mouse como reserva) e pintura.
//! - `dialogs.rs`: novas pastas, confirmações, senha, exportar.
//! - `settings_view.rs`: janela de configurações.

use std::time::{Duration, Instant};

use eframe::egui;
use notes_core::model::{Document, Id};
use notes_core::settings::Theme;
use notes_core::store::Store;

use crate::dialogs::{
    ConfirmDialog, ExportDialog, FolderDialog, MoveDialog, PasswordDialog, TagsDialog,
};
use crate::editor::{Editor, EditorMessage};
use crate::library_view::{DocCache, Route};
use crate::media::MediaCache;
use crate::platform_input;
use crate::settings_view::SettingsView;
use crate::theme;
use crate::ui_prefs::UiPrefs;

/// Ação executada após uma confirmação.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfirmAction {
    DeleteFolder(Id),
    EmptyTrash,
    DeleteNoteForever(Id),
}

/// Diálogos abertos na biblioteca.
#[derive(Default)]
pub struct Dialogs {
    pub folder: Option<FolderDialog>,
    pub mv: Option<MoveDialog>,
    pub confirm: Option<ConfirmDialog>,
    pub confirm_action: Option<ConfirmAction>,
    pub password: Option<PasswordDialog>,
    pub tags: Option<TagsDialog>,
    pub export: Option<ExportDialog>,
    /// Documento a exportar (id, documento).
    pub export_doc: Option<(Id, Document)>,
}

/// Estado do app quando a biblioteca foi aberta com sucesso.
pub struct AppCore {
    pub store: Store,
    pub route: Route,
    pub query: String,
    pub applied_query: String,
    pub selected: Option<Id>,
    pub open_note: Option<Editor>,
    pub dialogs: Dialogs,
    pub settings: SettingsView,
    /// Preferências de UI do app (caneta), fora do `notes-core`.
    pub prefs: UiPrefs,
    pub doc_cache: DocCache,
    pub media: MediaCache,
    pub toast: Option<(String, Instant)>,
    pub applied_theme: Option<Theme>,
    pub system_theme: Option<egui::Theme>,
}

impl AppCore {
    pub fn open(root: std::path::PathBuf) -> Result<Self, String> {
        let prefs = UiPrefs::load(&root);
        let store = Store::open(root).map_err(|e| e.to_string())?;
        let applied_theme = Some(store.settings().theme);
        Ok(Self {
            store,
            route: Route::All,
            query: String::new(),
            applied_query: String::new(),
            selected: None,
            open_note: None,
            dialogs: Dialogs::default(),
            settings: SettingsView::default(),
            prefs,
            doc_cache: DocCache::new(),
            media: MediaCache::new(),
            toast: None,
            applied_theme,
            system_theme: None,
        })
    }

    pub(crate) fn toast(&mut self, msg: String) {
        self.toast = Some((msg, Instant::now()));
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(3) {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(msg);
                });
            });
    }

    fn run(&mut self, ctx: &egui::Context) {
        // Tema: aplica quando a preferência ou o tema do sistema muda.
        let pref = self.store.settings().theme;
        let system = ctx.system_theme();
        if self.applied_theme != Some(pref) || self.system_theme != system {
            self.applied_theme = Some(pref);
            self.system_theme = system;
            theme::apply_theme(ctx, pref);
        }

        if let Some(ed) = &mut self.open_note {
            let prefs = self.prefs.clone();
            ed.show(ctx, &mut self.store, &mut self.media, &prefs);
            let messages = std::mem::take(&mut ed.messages);
            let mut close = false;
            for m in messages {
                match m {
                    EditorMessage::Toast(t) => self.toast(t),
                    EditorMessage::Close => close = true,
                }
            }
            if close {
                let mut toasts = Vec::new();
                if let Some(ed) = &mut self.open_note {
                    ed.flush(&mut self.store);
                    toasts.extend(ed.messages.drain(..).filter_map(|m| match m {
                        EditorMessage::Toast(t) => Some(t),
                        EditorMessage::Close => None,
                    }));
                }
                for t in toasts {
                    self.toast(t);
                }
                self.open_note = None;
            }
        } else {
            egui::SidePanel::left("library_side")
                .resizable(true)
                .default_width(260.0)
                .width_range(200.0..=360.0)
                .show(ctx, |ui| {
                    ui.add_space(2.0);
                    self.show_library_side(ui);
                });
            self.show_library_main(ctx);
        }

        self.show_dialogs(ctx);
        let mut toast_msg: Option<String> = None;
        {
            let mut sink = |m: String| toast_msg = Some(m);
            let mut prefs = std::mem::take(&mut self.prefs);
            self.settings
                .show(ctx, &mut self.store, &mut prefs, &mut sink);
            self.prefs = prefs;
        }
        if let Some(m) = toast_msg {
            self.toast(m);
        }
        self.show_toast(ctx);
    }

    /// Salvamento pendente ao sair do app.
    fn on_exit(&mut self) {
        if let Some(ed) = &mut self.open_note {
            if ed.dirty {
                let _ = ed.save_now(&mut self.store, false);
            }
        }
    }
}

/// App eframe. Se a biblioteca não abrir, mostra uma tela de erro em vez de entrar em pânico.
pub struct NotesApp {
    core: Option<AppCore>,
    error: Option<String>,
    root_input: String,
}

impl NotesApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self {
            core: None,
            error: None,
            root_input: String::new(),
        };
        // Android: raiz fixada por `set_data_root` (pasta privada do app). Desktop: padrão do Store.
        let root = crate::data_root()
            .map(Ok)
            .unwrap_or_else(Store::default_root);
        match root {
            Ok(root) => {
                app.root_input = root.display().to_string();
                match AppCore::open(root) {
                    Ok(core) => app.core = Some(core),
                    Err(e) => app.error = Some(e),
                }
            }
            Err(e) => {
                app.error = Some(format!("Não foi possível determinar a pasta de dados: {e}"));
            }
        }
        if app.core.is_none() {
            theme::apply_theme(&cc.egui_ctx, Theme::System);
        }
        // Observador de caneta (subclass Win32 / octotablet no Wayland); no-op sem backend.
        platform_input::install(cc);
        app
    }

    fn show_error(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.set_max_width(560.0);
                ui.heading("Não foi possível abrir a biblioteca");
                ui.add_space(8.0);
                if let Some(e) = &self.error {
                    ui.label(e);
                }
                ui.add_space(12.0);
                ui.label("Pasta de dados:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.root_input)
                        .desired_width(f32::INFINITY)
                        .hint_text("/caminho/da/biblioteca"),
                );
                ui.add_space(8.0);
                if ui.button("Tentar de novo").clicked() {
                    let root = std::path::PathBuf::from(self.root_input.trim());
                    if self.root_input.trim().is_empty() {
                        self.error = Some("Informe um caminho para a pasta de dados.".into());
                    } else {
                        match AppCore::open(root) {
                            Ok(core) => {
                                self.core = Some(core);
                                self.error = None;
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
            });
        });
    }
}

impl eframe::App for NotesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(core) = &mut self.core {
            core.run(ctx);
        } else {
            self.show_error(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(core) = &mut self.core {
            core.on_exit();
        }
        // Libera o backend de caneta antes da janela/display serem destruídos.
        platform_input::shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_core_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("sn-app-test-{}", Id::new()));
        let mut core = AppCore::open(dir.clone()).expect("deve criar a biblioteca");
        assert!(dir.join("library.json").is_file());
        assert!(dir.join("settings.json").is_file());
        let (meta, _) = core
            .store
            .create_note(None, Default::default(), Default::default())
            .expect("nota");
        assert_eq!(core.route.title(&core.store), "Todas as notas");
        assert_eq!(core.route.scope(), notes_core::store::NoteScope::All);
        assert!(!meta.id.is_nil());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn open_core_fails_gracefully_on_file() {
        let file = std::env::temp_dir().join(format!("sn-app-test-file-{}", Id::new()));
        std::fs::write(&file, b"x").expect("escrever");
        let err = AppCore::open(file.clone()).err().expect("deve falhar");
        assert!(!err.is_empty());
        let _ = std::fs::remove_file(file);
    }
}
