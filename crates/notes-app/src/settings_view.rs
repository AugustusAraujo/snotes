//! Janela "Configurações": aparência, estilo de nota, caneta, biblioteca, segurança,
//! sync e sobre. Edita uma cópia das preferências e salva ao alterar/fechar.

use eframe::egui;
use notes_core::model::PageLayout;
use notes_core::settings::{ScrollDirection, SortOrder, Theme, ViewMode};
use notes_core::store::Store;

use crate::dialogs::{DialogResult, PasswordDialog, PasswordMode, PasswordResult};
use crate::platform_input;
use crate::ui_prefs::{OverrideAction, UiPrefs};

/// Estado da janela de configurações (inclui o diálogo de senha, que fica por cima).
#[derive(Default)]
pub struct SettingsView {
    pub open: bool,
    password: Option<PasswordDialog>,
}

impl SettingsView {
    /// Desenha a janela; aplica e salva as preferências alteradas. `toast` recebe erros.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        store: &mut Store,
        prefs: &mut UiPrefs,
        toast: &mut dyn FnMut(String),
    ) {
        if self.open {
            self.show_window(ctx, store, prefs, toast);
        }
        if let Some(d) = &mut self.password {
            match d.show(ctx, store) {
                DialogResult::Confirmed(PasswordResult::Set(pw)) => {
                    self.password = None;
                    if let Err(e) = store.set_password(&pw) {
                        toast(format!("Falha ao salvar a senha: {e}"));
                    }
                }
                DialogResult::Confirmed(PasswordResult::Removed) => {
                    self.password = None;
                    store.settings_mut().password_hash = None;
                    if let Err(e) = store.save_settings() {
                        toast(format!("Falha ao remover a senha: {e}"));
                    }
                }
                DialogResult::Confirmed(PasswordResult::Unlocked(_)) | DialogResult::Cancelled => {
                    self.password = None;
                }
                DialogResult::Open => {}
            }
        }
    }

    fn show_window(
        &mut self,
        ctx: &egui::Context,
        store: &mut Store,
        prefs: &mut UiPrefs,
        toast: &mut dyn FnMut(String),
    ) {
        let mut s = store.settings().clone();
        let mut dirty = false;
        let mut p = prefs.clone();
        let mut ask_password: Option<PasswordMode> = None;
        let mut close = false;
        let mut open = self.open;

        egui::Window::new("Configurações")
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .default_height(560.0)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // -- Aparência --------------------------------------------------------
                        ui.collapsing("Aparência", |ui| {
                            ui.label("Tema");
                            ui.horizontal(|ui| {
                                dirty |= ui.radio_value(&mut s.theme, Theme::Light, "Claro").changed();
                                dirty |= ui.radio_value(&mut s.theme, Theme::Dark, "Escuro").changed();
                                dirty |= ui.radio_value(&mut s.theme, Theme::System, "Sistema").changed();
                            });
                        });

                        // -- Estilo de nota ---------------------------------------------------
                        ui.collapsing("Estilo de nota", |ui| {
                            ui.label("Layout padrão de novas notas");
                            for layout in [
                                PageLayout::a4_portrait(),
                                PageLayout::a4_landscape(),
                                PageLayout::long(),
                                PageLayout::infinite(),
                            ] {
                                dirty |= ui.radio_value(&mut s.preferred_layout, layout, layout.label()).changed();
                            }
                            ui.add_space(4.0);
                            ui.label("Fundo padrão");
                            ui.horizontal(|ui| {
                                for style in notes_core::model::BgStyle::ALL {
                                    dirty |= ui.radio_value(&mut s.preferred_background.style, style, style.label()).changed();
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Cor");
                                let mut rgb = {
                                    let (r, g, b) = notes_core::model::rgb(s.preferred_background.color);
                                    [r, g, b]
                                };
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    s.preferred_background.color = notes_core::model::pack_rgb(rgb[0], rgb[1], rgb[2]);
                                    dirty = true;
                                }
                            });
                            ui.add_space(4.0);
                            ui.label("Direção de rolagem");
                            dirty |= ui.radio_value(&mut s.scroll_direction, ScrollDirection::Vertical, "Vertical").changed();
                            dirty |= ui.radio_value(&mut s.scroll_direction, ScrollDirection::Horizontal, "Horizontal").changed();
                            dirty |= ui.radio_value(&mut s.scroll_direction, ScrollDirection::TwoPages, "Duas páginas").changed();
                            ui.label(
                                egui::RichText::new("\"Duas páginas\" fica só guardado como preferência nesta versão.")
                                    .weak()
                                    .small(),
                            );
                        });

                        // -- Caneta -----------------------------------------------------------
                        ui.collapsing("Caneta", |ui| {
                            dirty |= ui.checkbox(&mut s.spen_only, "Somente S Pen (ignora o dedo e o mouse)").changed();
                            dirty |= ui.checkbox(&mut s.finger_drawing, "Desenhar com o dedo").changed();
                            dirty |= ui.checkbox(&mut s.hide_toolbar_while_writing, "Ocultar barra ao escrever").changed();
                            ui.add_space(4.0);
                            ui.label("Canetas favoritas");
                            if s.favorite_pens.is_empty() {
                                ui.label(egui::RichText::new("Nenhuma. Use \"Salvar caneta\" no editor.").weak().small());
                            }
                            let mut remove: Option<String> = None;
                            let mut move_up: Option<usize> = None;
                            for (i, p) in s.favorite_pens.clone().iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let (r, g, b) = notes_core::model::rgb(p.color);
                                    let c = ui.cursor().left_center();
                                    ui.painter().circle_filled(c + egui::vec2(5.0, 0.0), 5.0, egui::Color32::from_rgb(r, g, b));
                                    ui.add_space(12.0);
                                    ui.label(format!(
                                        "{} · {} · {:.1} pt · {:.0}%",
                                        p.name,
                                        p.pen.label(),
                                        p.width,
                                        p.opacity * 100.0
                                    ));
                                    if i > 0 && ui.small_button("▲").on_hover_text("Mover para cima").clicked() {
                                        move_up = Some(i);
                                    }
                                    if ui.small_button("x").on_hover_text("Remover").clicked() {
                                        remove = Some(p.name.clone());
                                    }
                                });
                            }
                            if let Some(i) = move_up {
                                s.favorite_pens.swap(i, i - 1);
                                dirty = true;
                            }
                            if let Some(name) = remove {
                                s.remove_favorite_pen(&name);
                                dirty = true;
                            }

                            // -- Caneta física (ponta e botões) ------------------------------
                            ui.separator();
                            ui.label(egui::RichText::new("Ponta e botões da caneta").strong());
                            ui.checkbox(&mut p.stylus_eraser, "A ponta de borracha da caneta apaga");
                            for (label, action) in [
                                ("Botão 1", &mut p.stylus_button1),
                                ("Botão 2", &mut p.stylus_button2),
                            ] {
                                ui.horizontal(|ui| {
                                    ui.label(label);
                                    for a in OverrideAction::ALL {
                                        ui.selectable_value(action, a, a.label());
                                    }
                                });
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "Enquanto a ponta ou o botão está em uso, a ferramenta da barra fica                                      em segundo plano. Backend: {}.",
                                    backend_label()
                                ))
                                .weak()
                                .small(),
                            );
                        });

                        // -- Biblioteca -------------------------------------------------------
                        ui.collapsing("Biblioteca", |ui| {
                            ui.label("Ordenar por");
                            for o in SortOrder::ALL {
                                dirty |= ui.radio_value(&mut s.sort_order, o, o.label()).changed();
                            }
                            ui.label("Ver por");
                            ui.horizontal(|ui| {
                                for v in ViewMode::ALL {
                                    dirty |= ui.radio_value(&mut s.view_mode, v, v.label()).changed();
                                }
                            });
                            dirty |= ui.checkbox(&mut s.search_in_content, "Buscar também no conteúdo das notas").changed();
                        });

                        // -- Segurança --------------------------------------------------------
                        ui.collapsing("Segurança", |ui| {
                            if store.has_password() {
                                ui.label("Uma senha está definida para bloquear notas.");
                                ui.horizontal(|ui| {
                                    if ui.button("Alterar senha").clicked() {
                                        ask_password = Some(PasswordMode::Set);
                                    }
                                    if ui.button("Remover senha").clicked() {
                                        ask_password = Some(PasswordMode::Remove);
                                    }
                                });
                            } else {
                                ui.label("Nenhuma senha definida. Sem senha, não é possível bloquear notas.");
                                if ui.button("Definir senha").clicked() {
                                    ask_password = Some(PasswordMode::Set);
                                }
                            }
                        });

                        // -- Sync -------------------------------------------------------------
                        ui.collapsing("Sync", |ui| {
                            ui.label("Sync desativado (fora desta versão)");
                        });

                        // -- Sobre ------------------------------------------------------------
                        ui.collapsing("Sobre", |ui| {
                            ui.label(format!("Samsung Notes (remake) · versão {}", env!("CARGO_PKG_VERSION")));
                            ui.label("Remake em Rust com egui; sem afiliação com Samsung.");
                            ui.label(egui::RichText::new(format!("Dados em: {}", store.root.display())).weak().small());
                        });
                        ui.add_space(8.0);
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Fechar").clicked() {
                        close = true;
                    }
                });
            });

        // Aplica e persistência: ao alterar ou ao fechar.
        let changed = dirty && s != *store.settings();
        if changed {
            let theme = s.theme;
            *store.settings_mut() = s;
            crate::theme::apply_theme(ctx, theme);
        }
        if changed || !open || close {
            if let Err(e) = store.save_settings() {
                toast(format!("Falha ao salvar configurações: {e}"));
            }
        }
        if let Some(mode) = ask_password {
            self.password = Some(PasswordDialog::new(mode));
        }
        self.open = open && !close;

        // Preferências de caneta (arquivo próprio do app, fora do notes-core).
        if p != *prefs {
            *prefs = p;
            if let Err(e) = prefs.save(&store.root) {
                toast(format!("Falha ao salvar preferências de caneta: {e}"));
            }
        }
    }
}

/// Nome do backend de entrada de caneta em uso nesta plataforma/build.
fn backend_label() -> &'static str {
    if platform_input::backend_available() {
        "ativo"
    } else {
        "indisponível (mouse/touch sem distinção de ponta)"
    }
}
