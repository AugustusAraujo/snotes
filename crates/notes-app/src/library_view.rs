//! Biblioteca: painel lateral (busca, rotas, árvore de pastas) e lista de notas
//! (grade grande/pequena, lista, lista simples) com miniaturas e menus de contexto.
//!
//! As funções de tela são métodos de [`AppCore`] (ver `app.rs`) para terem acesso ao
//! estado sem espalhar parâmetros.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Rect};
use notes_core::export;
use notes_core::model::{Document, Folder, Id, Millis, NoteMeta};
use notes_core::settings::{SortOrder, ViewMode};
use notes_core::store::{NoteScope, SearchHit, Store, StoreError};

use crate::app::{AppCore, ConfirmAction};
use crate::dialogs::{
    color_swatch_grid, ConfirmDialog, Dialog, DialogResult, ExportDialog, ExportKind, FolderDialog,
    MoveDialog, PasswordDialog, PasswordMode, PasswordResult, TagsDialog,
};
use crate::theme;

/// Rota ativa da biblioteca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    All,
    Favorites,
    Folder(Id),
    Trash,
}

impl Route {
    /// Escopo de listagem correspondente.
    pub fn scope(&self) -> NoteScope {
        match self {
            Route::All => NoteScope::All,
            Route::Favorites => NoteScope::Favorites,
            Route::Folder(id) => NoteScope::Folder(*id),
            Route::Trash => NoteScope::Trash,
        }
    }

    /// Título mostrado na barra da lista.
    pub fn title(&self, store: &Store) -> String {
        match self {
            Route::All => "Todas as notas".to_string(),
            Route::Favorites => "Favoritos".to_string(),
            Route::Folder(id) => store
                .folder(*id)
                .map(|f| f.name.clone())
                .unwrap_or_else(|| "Pasta".to_string()),
            Route::Trash => "Lixeira".to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Datas relativas (puro, testável)
// ---------------------------------------------------------------------------

const MONTHS: [&str; 12] = [
    "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
];

/// Dias desde a epoch até a data civil (algoritmo de Howard Hinnant).
#[allow(dead_code)] // usado nos testes (ida e volta com `civil_from_days`)
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (m as u64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

/// Data civil (ano, mês 1..12, dia) a partir de dias desde a epoch.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn day_start(millis: Millis) -> i64 {
    (millis / 86_400_000) as i64
}

/// Data relativa em pt-BR: "hoje", "ontem" ou "12 de dez" (com ano se diferente).
pub fn relative_date(millis: Millis, now: Millis) -> String {
    let day = day_start(millis);
    let today = day_start(now);
    if day == today {
        return "hoje".to_string();
    }
    if day + 1 == today {
        return "ontem".to_string();
    }
    let (y, m, d) = civil_from_days(day);
    let (ty, _, _) = civil_from_days(today);
    if y == ty {
        format!("{d} de {}", MONTHS[(m - 1) as usize])
    } else {
        format!("{d} de {} de {y}", MONTHS[(m - 1) as usize])
    }
}

// ---------------------------------------------------------------------------
// Cache de documentos para miniaturas
// ---------------------------------------------------------------------------

/// Documentos carregados para miniaturas/snippets, invalidados pelo `modified`.
#[derive(Default)]
pub struct DocCache {
    map: HashMap<Id, (Millis, Document)>,
}

impl DocCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Devolve o documento da nota (carregando se necessário). `None` se bloqueada,
    /// ausente ou ilegível.
    pub fn get(&mut self, store: &mut Store, note: &NoteMeta) -> Option<&Document> {
        if let Some((m, _)) = self.map.get(&note.id) {
            if *m == note.modified {
                return Some(&self.map.get(&note.id)?.1);
            }
        }
        if note.locked {
            return None;
        }
        match store.load_document(note.id) {
            Ok(doc) => {
                if self.map.len() > 400 {
                    self.map.clear();
                }
                self.map.insert(note.id, (note.modified, doc));
                Some(&self.map.get(&note.id)?.1)
            }
            Err(_) => None,
        }
    }

    pub fn remove(&mut self, id: Id) {
        self.map.remove(&id);
    }
}

// ---------------------------------------------------------------------------
// Cartões
// ---------------------------------------------------------------------------

/// Dados de uma nota para exibição na lista.
#[derive(Debug, Clone)]
pub struct NoteCard {
    pub note: NoteMeta,
    pub kind: notes_core::model::NoteKind,
    pub title: String,
    pub snippet: Option<String>,
    pub date: String,
}

/// Monta os cartões a partir de notas (com trecho opcional da busca).
pub fn build_cards(
    notes: Vec<(NoteMeta, Option<String>)>,
    store: &mut Store,
    cache: &mut DocCache,
    now: Millis,
) -> Vec<NoteCard> {
    notes
        .into_iter()
        .map(|(note, snippet)| {
            let (kind, snippet) = match cache.get(store, &note).map(|d| (d.kind(), d.plain_text()))
            {
                Some((k, text)) => (
                    k,
                    snippet.or_else(|| {
                        let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
                        Some(elide(line, 80))
                    }),
                ),
                None => (notes_core::model::NoteKind::Empty, snippet),
            };
            NoteCard {
                title: notes_core::store::display_title(&note, kind),
                kind,
                snippet,
                date: relative_date(note.modified, now),
                note,
            }
        })
        .collect()
}

/// Corta o texto em `max` caracteres adicionando "…".
pub fn elide(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
    s.push('…');
    s
}

/// Número de colunas de uma grade de cartões de largura `card_w` em `avail`.
pub fn grid_columns(avail: f32, card_w: f32, gap: f32) -> usize {
    ((avail + gap) / (card_w + gap)).floor().max(1.0) as usize
}

impl AppCore {
    // -- painel lateral --------------------------------------------------------------------

    pub(crate) fn show_library_side(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Samsung Notes").strong().size(20.0));
        });
        ui.add_space(6.0);

        // Busca.
        let mut clear = false;
        let entered = ui
            .horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Buscar notas")
                        .desired_width(ui.available_width() - 28.0),
                );
                if ui.small_button("x").on_hover_text("Limpar busca").clicked() {
                    clear = true;
                }
                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            })
            .inner;
        if clear {
            self.query.clear();
            self.applied_query.clear();
        }
        if entered {
            self.applied_query = self.query.clone();
        }
        if self.query.trim().is_empty() {
            self.applied_query.clear();
        }
        ui.add_space(6.0);

        // Rotas fixas.
        let all = self
            .store
            .notes_in(&NoteScope::All, SortOrder::ModifiedDesc)
            .len();
        let fav = self
            .store
            .notes_in(&NoteScope::Favorites, SortOrder::ModifiedDesc)
            .len();
        let trash = self
            .store
            .notes_in(&NoteScope::Trash, SortOrder::ModifiedDesc)
            .len();
        let mut route = self.route;
        let mut clear_search = false;
        for (r, label) in [
            (Route::All, format!("Todas as notas ({all})")),
            (Route::Favorites, format!("Favoritos ({fav})")),
            (Route::Trash, format!("Lixeira ({trash})")),
        ] {
            if ui.selectable_label(route == r, label).clicked() {
                route = r;
                clear_search = true;
            }
        }
        self.route = route;
        if clear_search {
            self.query.clear();
            self.applied_query.clear();
        }
        ui.add_space(6.0);
        ui.separator();

        // Pastas.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Pastas").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("＋ Nova pasta").clicked() {
                    self.dialogs.folder = Some(FolderDialog::new_folder(None));
                }
            });
        });
        self.folder_tree(ui, None, 0);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(4.0);
            ui.separator();
            let status = self.store.sync_status();
            ui.label(egui::RichText::new(status).weak().small());
        });
    }

    fn folder_tree(&mut self, ui: &mut egui::Ui, parent: Option<Id>, depth: usize) {
        let children: Vec<Folder> = self
            .store
            .library()
            .folders
            .iter()
            .filter(|f| f.parent == parent)
            .cloned()
            .collect();
        if children.is_empty() && parent.is_none() {
            ui.label(egui::RichText::new("Nenhuma pasta ainda.").weak().small());
        }
        for f in children {
            let count = self.store.note_count_in_folder(f.id, true);
            let is_route = self.route == Route::Folder(f.id);
            let row = ui.horizontal(|ui| {
                ui.add_space((depth * 14) as f32);
                let (r, g, b) = notes_core::model::rgb(f.color);
                let c = ui.cursor().left_center() + egui::vec2(5.0, 0.0);
                ui.painter().rect_filled(
                    Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                    2.0,
                    Color32::from_rgb(r, g, b),
                );
                ui.add_space(12.0);
                let resp = ui.selectable_label(is_route, &f.name);
                if resp.clicked() {
                    self.route = Route::Folder(f.id);
                    self.query.clear();
                    self.applied_query.clear();
                }
                ui.label(egui::RichText::new(format!("({count})")).weak().small());
            });
            row.response
                .context_menu(|ui| self.folder_context_menu(ui, &f));
            self.folder_tree(ui, Some(f.id), depth + 1);
        }
    }

    fn folder_context_menu(&mut self, ui: &mut egui::Ui, f: &Folder) {
        if ui.button("Renomear").clicked() {
            self.dialogs.folder = Some(FolderDialog::rename(f.id, f.parent, &f.name, f.color));
            ui.close();
        }
        let mut color = f.color;
        let mut picked = false;
        ui.menu_button("Mudar cor", |ui| {
            color_swatch_grid(ui, &theme::FOLDER_COLORS, &mut color);
            if color != f.color {
                picked = true;
            }
        });
        if picked {
            let r = self.store.set_folder_color(f.id, color);
            self.apply_result("pasta".into(), r);
        }
        if ui.button("Mover para...").clicked() {
            let subtree = self.store.folder_subtree(f.id);
            self.dialogs.mv = Some(MoveDialog::for_folder(f.id, subtree));
            ui.close();
        }
        if ui.button("Excluir").clicked() {
            self.confirm(
                ConfirmDialog::new(
                    "Excluir pasta",
                    "A pasta, as subpastas e as notas vão para a lixeira.",
                    "Excluir",
                ),
                ConfirmAction::DeleteFolder(f.id),
            );
            ui.close();
        }
    }

    /// Registra um diálogo de confirmação com a ação correspondente.
    pub(crate) fn confirm(&mut self, dialog: ConfirmDialog, action: ConfirmAction) {
        self.dialogs.confirm = Some(dialog);
        self.dialogs.confirm_action = Some(action);
    }

    /// Cria uma nota nova (na pasta da rota ou na última pasta usada) e abre no editor.
    pub(crate) fn create_note(&mut self) {
        let s = self.store.settings();
        let folder = match self.route {
            Route::Folder(id) if self.store.folder(id).is_some() => Some(id),
            _ => s.last_folder.filter(|id| self.store.folder(*id).is_some()),
        };
        let (layout, bg) = (s.preferred_layout, s.preferred_background);
        match self.store.create_note(folder, layout, bg) {
            Ok((meta, doc)) => {
                let settings = self.store.settings().clone();
                self.doc_cache
                    .map
                    .insert(meta.id, (meta.modified, doc.clone()));
                self.store.settings_mut().last_folder = folder;
                if let Err(e) = self.store.save_settings() {
                    self.toast(format!("Falha ao salvar configurações: {e}"));
                }
                self.selected = Some(meta.id);
                self.open_note = Some(crate::editor::Editor::new(&meta, doc, &settings));
            }
            Err(e) => self.toast(format!("Falha ao criar nota: {e}")),
        }
    }

    /// Abre uma nota no editor (pedindo senha se estiver bloqueada).
    pub(crate) fn open_note_by_id(&mut self, id: Id) {
        self.selected = Some(id);
        match self.store.load_document(id) {
            Ok(doc) => self.open_loaded(id, doc),
            Err(StoreError::Locked(_)) => {
                self.dialogs.password = Some(PasswordDialog::new(PasswordMode::Unlock(id)));
            }
            Err(e) => self.toast(format!("Falha ao abrir a nota: {e}")),
        }
    }

    pub(crate) fn open_loaded(&mut self, id: Id, doc: Document) {
        let Some(note) = self.store.note(id).cloned() else {
            self.toast("Nota não encontrada.".into());
            return;
        };
        let settings = self.store.settings().clone();
        self.open_note = Some(crate::editor::Editor::new(&note, doc, &settings));
    }

    // -- área central ------------------------------------------------------------------------

    pub(crate) fn show_library_main(&mut self, ctx: &egui::Context) {
        let searching = !self.applied_query.trim().is_empty();
        let title = if searching {
            format!("Resultados para “{}”", self.applied_query.trim())
        } else {
            self.route.title(&self.store)
        };
        let in_trash = self.route == Route::Trash && !searching;

        egui::TopBottomPanel::top("library_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).strong().size(18.0));
                ui.separator();
                let before = self.store.settings().sort_order;
                let mut order = before;
                egui::ComboBox::from_label("Ordenar")
                    .selected_text(order.label())
                    .show_ui(ui, |ui| {
                        for o in SortOrder::ALL {
                            ui.selectable_value(&mut order, o, o.label());
                        }
                    });
                if order != before {
                    self.store.settings_mut().sort_order = order;
                    self.save_settings_quiet();
                }
                let before = self.store.settings().view_mode;
                let mut view = before;
                egui::ComboBox::from_label("Ver por")
                    .selected_text(view.label())
                    .show_ui(ui, |ui| {
                        for v in ViewMode::ALL {
                            ui.selectable_value(&mut view, v, v.label());
                        }
                    });
                if view != before {
                    self.store.settings_mut().view_mode = view;
                    self.save_settings_quiet();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Configurações").clicked() {
                        self.settings.open = true;
                    }
                    if in_trash {
                        let n = self
                            .store
                            .notes_in(&NoteScope::Trash, SortOrder::ModifiedDesc)
                            .len();
                        if ui
                            .add_enabled(n > 0, egui::Button::new("Esvaziar lixeira"))
                            .clicked()
                        {
                            self.confirm(
                                ConfirmDialog::new(
                                    "Esvaziar lixeira",
                                    "Todas as notas da lixeira vão ser apagadas para sempre.",
                                    "Esvaziar",
                                ),
                                ConfirmAction::EmptyTrash,
                            );
                        }
                    } else {
                        if ui.button("＋ Nova nota").clicked() {
                            self.create_note();
                        }
                    }
                });
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let cards = self.current_cards();
            if cards.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    let msg = if searching {
                        "Nenhuma nota encontrada."
                    } else if in_trash {
                        "A lixeira está vazia."
                    } else {
                        "Nenhuma nota aqui ainda."
                    };
                    ui.label(egui::RichText::new(msg).weak().size(16.0));
                    if !searching && !in_trash && ui.button("＋ Nova nota").clicked() {
                        self.create_note();
                    }
                });
                return;
            }
            let mode = self.store.settings().view_mode;
            let dark = ui.visuals().dark_mode;
            let mut to_open: Option<Id> = None;
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    match mode {
                        ViewMode::GridLarge | ViewMode::GridSmall => {
                            let (base_w, h, gap) = if mode == ViewMode::GridLarge {
                                (220.0_f32, 200.0_f32, 12.0_f32)
                            } else {
                                (150.0, 140.0, 12.0)
                            };
                            // Cartões que preenchem a largura disponível (múltiplos do tamanho base).
                            let avail = ui.available_width();
                            let cols = grid_columns(avail, base_w, gap);
                            let w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(base_w);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                                for card in &cards {
                                    let visible =
                                        ui.clip_rect().bottom() + h >= ui.next_widget_position().y;
                                    let doc = visible
                                        .then(|| self.doc_cache.get(&mut self.store, &card.note))
                                        .flatten();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(w, h),
                                        egui::Sense::click(),
                                    );
                                    let resp = resp.on_hover_text(card_date_full(&card.note));
                                    let selected = self.selected == Some(card.note.id);
                                    draw_card(ui, rect, card, doc, selected, dark);
                                    if resp.clicked() {
                                        to_open = Some(card.note.id);
                                    }
                                    resp.context_menu(|ui| self.note_context_menu(ui, &card.note));
                                }
                            });
                        }
                        ViewMode::List | ViewMode::SimpleList => {
                            let simple = mode == ViewMode::SimpleList;
                            let mut rows: Vec<(NoteCard, Option<Document>)> =
                                Vec::with_capacity(cards.len());
                            for card in &cards {
                                let y =
                                    ui.next_widget_position().y + (rows.len() as f32 + 0.5) * 60.0;
                                let doc = if simple {
                                    None
                                } else if ui.clip_rect().bottom() + 60.0 >= y {
                                    self.doc_cache.get(&mut self.store, &card.note).cloned()
                                } else {
                                    None
                                };
                                rows.push((card.clone(), doc));
                            }
                            let mut opened: Option<Id> = None;
                            egui::Grid::new("notes_list")
                                .num_columns(if simple { 2 } else { 4 })
                                .striped(true)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for (card, doc) in &rows {
                                        let selected = self.selected == Some(card.note.id);
                                        let title_color = title_color(selected, dark);
                                        if !simple {
                                            let (rect, resp) = ui.allocate_exact_size(
                                                egui::vec2(72.0, 54.0),
                                                egui::Sense::click(),
                                            );
                                            draw_thumbnail(ui, rect, doc.as_ref(), dark);
                                            if resp.clicked() {
                                                opened = Some(card.note.id);
                                            }
                                            resp.on_hover_text(card_date_full(&card.note))
                                                .context_menu(|ui| {
                                                    self.note_context_menu(ui, &card.note)
                                                });
                                        }
                                        let resp = ui.selectable_label(
                                            selected,
                                            egui::RichText::new(&card.title)
                                                .strong()
                                                .color(title_color),
                                        );
                                        if resp.clicked() {
                                            opened = Some(card.note.id);
                                        }
                                        resp.context_menu(|ui| {
                                            self.note_context_menu(ui, &card.note)
                                        });
                                        if !simple {
                                            ui.label(
                                                egui::RichText::new(
                                                    card.snippet.clone().unwrap_or_default(),
                                                )
                                                .weak(),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if card.note.pinned {
                                                    ui.label("📌");
                                                }
                                                if card.note.locked {
                                                    ui.label("🔒");
                                                }
                                                ui.label(
                                                    egui::RichText::new(&card.date).weak().small(),
                                                );
                                            },
                                        );
                                        ui.end_row();
                                    }
                                });
                            to_open = opened;
                        }
                    }
                });
            if let Some(id) = to_open {
                self.open_note_by_id(id);
            }
        });
    }

    /// Cartões da rota atual (ou da busca aplicada).
    fn current_cards(&mut self) -> Vec<NoteCard> {
        let now = notes_core::model::now_millis();
        let q = self.applied_query.clone();
        let pairs: Vec<(NoteMeta, Option<String>)> = if q.trim().is_empty() {
            let order = self.store.settings().sort_order;
            let scope = self.route.scope();
            self.store
                .notes_in(&scope, order)
                .into_iter()
                .map(|n| (n.clone(), None))
                .collect()
        } else {
            let hits: Vec<SearchHit> = self.store.search(&q);
            hits.into_iter().map(|h| (h.note, h.snippet)).collect()
        };
        build_cards(pairs, &mut self.store, &mut self.doc_cache, now)
    }

    fn note_context_menu(&mut self, ui: &mut egui::Ui, note: &NoteMeta) {
        let id = note.id;
        if note.trashed.is_none() {
            if ui
                .button(if note.pinned { "Desafixar" } else { "Fixar" })
                .clicked()
            {
                let r = self.store.set_pinned(id, !note.pinned);
                self.apply_result("nota".into(), r);
                ui.close();
            }
            if ui.button("Mover para...").clicked() {
                self.dialogs.mv = Some(MoveDialog::for_notes(vec![id]));
                ui.close();
            }
        }
        if ui.button("Tags...").clicked() {
            self.dialogs.tags = Some(TagsDialog::new(id, note.tags.clone()));
            ui.close();
        }
        if note.trashed.is_none() {
            if note.locked {
                if ui.button("Desbloquear").clicked() {
                    self.dialogs.password = Some(PasswordDialog::new(PasswordMode::Unlock(id)));
                    ui.close();
                }
            } else if ui.button("Bloquear").clicked() {
                if !self.store.has_password() {
                    self.toast(
                        "Defina uma senha nas Configurações antes de bloquear notas.".into(),
                    );
                } else {
                    let r = self.store.set_locked(id, true);
                    self.apply_result("nota".into(), r);
                }
                ui.close();
            }
            ui.menu_button("Exportar", |ui| {
                let mut kind: Option<ExportKind> = None;
                if ui.button("PNG (página 1)").clicked() {
                    kind = Some(ExportKind::PngPage(0));
                }
                if ui.button("PDF").clicked() {
                    kind = Some(ExportKind::Pdf);
                }
                if ui.button("TXT").clicked() {
                    kind = Some(ExportKind::Txt);
                }
                if let Some(kind) = kind {
                    match self.store.load_document(id) {
                        Ok(doc) => {
                            let mut d = ExportDialog::new(&note.title, 0, doc.pages.len());
                            d.kind = kind;
                            d.path = d.suggested_path();
                            self.dialogs.export = Some(d);
                            self.dialogs.export_doc = Some((id, doc));
                        }
                        Err(StoreError::Locked(_)) => {
                            self.toast("Desbloqueie a nota antes de exportar.".into())
                        }
                        Err(e) => self.toast(format!("Falha ao ler a nota: {e}")),
                    }
                    ui.close();
                }
            });
            if ui.button("Mover para a lixeira").clicked() {
                let r = self.store.trash_note(id);
                self.apply_result("nota".into(), r);
                ui.close();
            }
        } else {
            if ui.button("Restaurar").clicked() {
                let r = self.store.restore_note(id);
                self.apply_result("nota".into(), r);
                ui.close();
            }
            if ui.button("Excluir para sempre").clicked() {
                self.confirm(
                    ConfirmDialog::new(
                        "Excluir para sempre",
                        "Esta nota vai ser apagada definitivamente.",
                        "Excluir",
                    ),
                    ConfirmAction::DeleteNoteForever(id),
                );
                ui.close();
            }
        }
    }

    /// Aplica um `Result` do store, exibindo erro como toast.
    pub(crate) fn apply_result(&mut self, what: String, r: notes_core::store::Result<()>) {
        if let Err(e) = r {
            self.toast(format!("Falha ao salvar {what}: {e}"));
        }
    }

    pub(crate) fn save_settings_quiet(&mut self) {
        if let Err(e) = self.store.save_settings() {
            self.toast(format!("Falha ao salvar configurações: {e}"));
        }
    }

    // -- ações de confirmação --------------------------------------------------------------

    pub(crate) fn run_confirm_action(&mut self, action: &ConfirmAction) {
        match action {
            ConfirmAction::DeleteFolder(id) => {
                let r = self.store.delete_folder(*id);
                self.apply_result("a exclusão da pasta".into(), r);
                if let Route::Folder(f) = self.route {
                    if *id == f || self.store.folder(f).is_none() {
                        self.route = Route::All;
                    }
                }
            }
            ConfirmAction::EmptyTrash => match self.store.empty_trash() {
                Ok(n) => self.toast(format!("{n} nota(s) apagada(s).")),
                Err(e) => self.toast(format!("Falha ao esvaziar a lixeira: {e}")),
            },
            ConfirmAction::DeleteNoteForever(id) => {
                let r = self.store.delete_note_forever(*id);
                self.apply_result("a exclusão".into(), r);
                self.doc_cache.remove(*id);
            }
        }
    }

    // -- diálogos -----------------------------------------------------------------------------

    pub(crate) fn show_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(d) = &mut self.dialogs.folder {
            match d.show(ctx) {
                DialogResult::Confirmed(r) => {
                    self.dialogs.folder = None;
                    let res = match r.id {
                        Some(id) => self
                            .store
                            .rename_folder(id, &r.name)
                            .and_then(|_| self.store.set_folder_color(id, r.color)),
                        None => self
                            .store
                            .create_folder(r.parent, &r.name, r.color)
                            .map(|_| ()),
                    };
                    self.apply_result("a pasta".into(), res);
                }
                DialogResult::Cancelled => self.dialogs.folder = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.dialogs.mv {
            let result = d.show(ctx, &self.store);
            if let DialogResult::Confirmed(target) = result {
                if let Some(dialog) = self.dialogs.mv.take() {
                    let res = if let Some(fid) = dialog.folder {
                        self.store.move_folder(fid, target)
                    } else {
                        let mut last = Ok(());
                        for id in &dialog.notes {
                            last = self.store.move_note(*id, target);
                            if last.is_err() {
                                break;
                            }
                        }
                        last
                    };
                    self.apply_result("a mudança".into(), res);
                }
            } else if result == DialogResult::Cancelled {
                self.dialogs.mv = None;
            }
        }
        if let Some(d) = &mut self.dialogs.password {
            let result = d.show(ctx, &self.store);
            match result {
                DialogResult::Confirmed(PasswordResult::Unlocked(id)) => {
                    self.dialogs.password = None;
                    if self.store.note(id).is_some_and(|n| n.locked) {
                        let r = self.store.set_locked(id, false);
                        self.apply_result("a mudança".into(), r);
                    }
                    match self.store.load_document_unlocked(id) {
                        Ok(doc) => self.open_loaded(id, doc),
                        Err(e) => self.toast(format!("Falha ao abrir a nota: {e}")),
                    }
                }
                DialogResult::Confirmed(PasswordResult::Set(pw)) => {
                    self.dialogs.password = None;
                    let r = self.store.set_password(&pw);
                    self.apply_result("a senha".into(), r);
                }
                DialogResult::Confirmed(PasswordResult::Removed) => {
                    self.dialogs.password = None;
                    self.remove_password();
                }
                DialogResult::Cancelled => self.dialogs.password = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.dialogs.tags {
            match d.show(ctx) {
                DialogResult::Confirmed(tags) => {
                    let id = d.note;
                    self.dialogs.tags = None;
                    let r = self.store.set_tags(id, tags);
                    self.apply_result("as tags".into(), r);
                    if let Some(ed) = &mut self.open_note {
                        if ed.note_id == id {
                            ed.tags = self
                                .store
                                .note(id)
                                .map(|n| n.tags.clone())
                                .unwrap_or_default();
                        }
                    }
                }
                DialogResult::Cancelled => self.dialogs.tags = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.dialogs.export {
            match d.show(ctx) {
                DialogResult::Confirmed((path, kind)) => {
                    self.dialogs.export = None;
                    if let Some((_, doc)) = self.dialogs.export_doc.take() {
                        let title = String::new();
                        let r = match kind {
                            ExportKind::PngPage(p) => {
                                export::export_page_png(&doc, p, export::EXPORT_SCALE, &path)
                            }
                            ExportKind::Pdf => export::export_document_pdf(
                                &doc,
                                export::EXPORT_SCALE,
                                &path,
                                &title,
                            ),
                            ExportKind::Txt => export::export_text(&doc, &path),
                        };
                        match r {
                            Ok(n) => {
                                self.toast(format!("Exportado: {} ({n} bytes)", path.display()))
                            }
                            Err(e) => self.toast(format!("Falha ao exportar: {e}")),
                        }
                    }
                }
                DialogResult::Cancelled => {
                    self.dialogs.export = None;
                    self.dialogs.export_doc = None;
                }
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.dialogs.confirm {
            let result = d.show(ctx);
            if let DialogResult::Confirmed(()) = result {
                self.dialogs.confirm = None;
                if let Some(action) = self.dialogs.confirm_action.take() {
                    self.run_confirm_action(&action);
                }
            } else if result == DialogResult::Cancelled {
                self.dialogs.confirm = None;
                self.dialogs.confirm_action = None;
            }
        }
    }

    /// Remove a senha (após confirmação no diálogo).
    pub(crate) fn remove_password(&mut self) {
        self.store.settings_mut().password_hash = None;
        let r = self.store.save_settings();
        self.apply_result("a senha".into(), r);
    }
}

/// Texto de data completo para o tooltip.
fn card_date_full(note: &NoteMeta) -> String {
    let (y, m, d) = civil_from_days(day_start(note.modified));
    let base = format!("Modificada em {d}/{:02}/{}", m, y);
    match note.trashed {
        Some(t) => {
            let (ty, tm, td) = civil_from_days(day_start(t));
            format!("{base} · na lixeira desde {td}/{tm:02}/{ty}")
        }
        None => base,
    }
}

fn title_color(selected: bool, dark: bool) -> Color32 {
    if selected {
        theme::accent(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        })
    } else {
        Color32::PLACEHOLDER
    }
}

/// Desenha um cartão (miniatura + título + data).
fn draw_card(
    ui: &mut egui::Ui,
    rect: Rect,
    card: &NoteCard,
    doc: Option<&Document>,
    selected: bool,
    dark: bool,
) {
    let painter = ui.painter().clone();
    let fill = if dark {
        Color32::from_gray(0x2A)
    } else {
        Color32::WHITE
    };
    painter.rect_filled(rect, 10.0, fill);
    painter.rect_stroke(
        rect,
        10.0,
        egui::Stroke::new(
            if selected { 2.0_f32 } else { 1.0_f32 },
            if selected {
                theme::accent(if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                })
            } else {
                Color32::from_black_alpha(if dark { 90 } else { 25 })
            },
        ),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(8.0);
    let thumb_h = inner.height() - 40.0;
    let thumb = Rect::from_min_size(inner.min, egui::vec2(inner.width(), thumb_h));
    if card.note.locked {
        painter.rect_filled(
            thumb,
            6.0,
            Color32::from_black_alpha(if dark { 80 } else { 18 }),
        );
        painter.text(
            thumb.center(),
            egui::Align2::CENTER_CENTER,
            "🔒 Bloqueada",
            egui::FontId::proportional(14.0),
            ui.visuals().weak_text_color(),
        );
    } else {
        draw_thumbnail(ui, thumb, doc, dark);
    }
    // Título.
    let title_pos = egui::pos2(inner.left(), thumb.bottom() + 6.0);
    let title = elide(&card.title, 40);
    let galley = painter.layout(
        title,
        egui::FontId::proportional(14.0),
        ui.visuals().text_color(),
        inner.width(),
    );
    painter.galley(title_pos, galley, ui.visuals().text_color());
    // Data e ícones.
    let date_pos = egui::pos2(inner.left(), inner.bottom() - 14.0);
    painter.text(
        date_pos,
        egui::Align2::LEFT_TOP,
        &card.date,
        egui::FontId::proportional(12.0),
        ui.visuals().weak_text_color(),
    );
    let mut x = inner.right();
    let mut icons: Vec<&str> = Vec::new();
    if card.note.pinned {
        icons.push("📌");
    }
    icons.push(kind_icon(card.kind));
    for icon in icons {
        painter.text(
            egui::pos2(x, inner.bottom() - 14.0),
            egui::Align2::RIGHT_TOP,
            icon,
            egui::FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
        x -= 18.0;
    }
}

/// Ícone curto para o tipo da nota.
pub fn kind_icon(kind: notes_core::model::NoteKind) -> &'static str {
    match kind {
        notes_core::model::NoteKind::Handwriting => "✎",
        notes_core::model::NoteKind::Text => "T",
        notes_core::model::NoteKind::Image => "▰",
        notes_core::model::NoteKind::Audio => "♪",
        notes_core::model::NoteKind::Empty => "·",
    }
}

/// Miniatura de um documento: fundo, padrão, traços e texto.
pub fn draw_thumbnail(ui: &mut egui::Ui, rect: Rect, doc: Option<&Document>, dark: bool) {
    let painter = ui.painter().clone();
    let page = doc.and_then(|d| d.pages.first());
    let Some(page) = page else {
        painter.rect_filled(
            rect,
            6.0,
            Color32::from_gray(if dark { 0x22 } else { 0xEE }),
        );
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Vazia",
            egui::FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
        return;
    };
    let bg = page.background.color;
    painter.rect_filled(rect, 6.0, theme::color32(bg));
    let clip = ui.clip_rect();
    ui.set_clip_rect(rect);
    let k = (rect.width() / page.layout.width()).min(rect.height() / page.layout.height());
    let page_w = page.layout.width() * k;
    let page_h = page.layout.height() * k;
    let origin = egui::pos2(rect.left() + (rect.width() - page_w) / 2.0, rect.top());
    // Padrão.
    let step = notes_core::raster::GRID_SPACING * k;
    if step >= 5.0 {
        let color = theme::pattern_color(bg);
        let stroke = egui::Stroke::new(0.6_f32, color);
        match page.background.style {
            notes_core::model::BgStyle::Blank => {}
            notes_core::model::BgStyle::Lined | notes_core::model::BgStyle::Grid => {
                let mut y = origin.y + step;
                while y < origin.y + page_h {
                    painter.line_segment(
                        [egui::pos2(origin.x, y), egui::pos2(origin.x + page_w, y)],
                        stroke,
                    );
                    y += step;
                }
                if page.background.style == notes_core::model::BgStyle::Grid {
                    let mut x = origin.x + step;
                    while x < origin.x + page_w {
                        painter.line_segment(
                            [egui::pos2(x, origin.y), egui::pos2(x, origin.y + page_h)],
                            stroke,
                        );
                        x += step;
                    }
                }
            }
            notes_core::model::BgStyle::Dotted => {
                let mut y = origin.y + step;
                while y < origin.y + page_h {
                    let mut x = origin.x + step;
                    while x < origin.x + page_w {
                        painter.circle_filled(egui::pos2(x, y), 0.7, color);
                        x += step;
                    }
                    y += step;
                }
            }
        }
    }
    let to_screen = |x: f32, y: f32| egui::pos2(origin.x + x * k, origin.y + y * k);
    let mut shapes: Vec<egui::Shape> = Vec::new();
    for el in &page.elements {
        match &el.kind {
            notes_core::model::ElemKind::Ink(g) => {
                for s in &g.strokes {
                    if s.points.len() < 2 {
                        continue;
                    }
                    let step_pts = (s.points.len() / 200).max(1);
                    let pts: Vec<egui::Pos2> = s
                        .points
                        .iter()
                        .step_by(step_pts)
                        .map(|p| to_screen(p.x, p.y))
                        .collect();
                    let w = (s.width * k).max(0.5);
                    let color = if s.opacity < 0.99 {
                        theme::color32_alpha(s.color, s.opacity)
                    } else {
                        theme::color32(s.color)
                    };
                    shapes.push(egui::Shape::line(pts, egui::Stroke::new(w, color)));
                }
            }
            notes_core::model::ElemKind::Text(t) => {
                let font = egui::FontId::proportional((t.font_size * k).max(3.0));
                let galley =
                    painter.layout(t.text.clone(), font, theme::color32(t.color), t.width * k);
                shapes.push(egui::Shape::galley(
                    to_screen(t.x, t.y),
                    galley,
                    theme::color32(t.color),
                ));
            }
            notes_core::model::ElemKind::Image(_) => {
                let b = el.bounds().unwrap_or_default();
                let r =
                    Rect::from_min_max(to_screen(b.min_x, b.min_y), to_screen(b.max_x, b.max_y));
                shapes.push(egui::Shape::rect_filled(
                    r,
                    1.0,
                    Color32::from_gray(if dark { 0x55 } else { 0xCC }),
                ));
            }
            notes_core::model::ElemKind::Audio(_) => {
                let b = el.bounds().unwrap_or_default();
                let r =
                    Rect::from_min_max(to_screen(b.min_x, b.min_y), to_screen(b.max_x, b.max_y));
                shapes.push(egui::Shape::rect_filled(
                    r,
                    2.0,
                    Color32::from_gray(if dark { 0x44 } else { 0xE6 }),
                ));
                let color = ui.visuals().weak_text_color();
                let galley = painter.layout(
                    "♪".to_string(),
                    egui::FontId::proportional(10.0),
                    color,
                    f32::INFINITY,
                );
                shapes.push(egui::Shape::galley(r.center(), galley, color));
            }
        }
    }
    painter.extend(shapes);
    ui.set_clip_rect(clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_roundtrip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(
            civil_from_days(days_from_civil(2026, 12, 22)),
            (2026, 12, 22)
        );
        assert_eq!(
            days_from_civil(2024, 2, 29),
            days_from_civil(2024, 3, 1) - 1
        );
    }

    #[test]
    fn relative_dates_pt_br() {
        let day = 86_400_000;
        let now = days_from_civil(2026, 12, 22) as Millis * day + 15 * 3_600_000;
        assert_eq!(relative_date(now, now), "hoje");
        assert_eq!(relative_date(now - day, now), "ontem");
        assert_eq!(
            relative_date(days_from_civil(2026, 12, 1) as Millis * day, now),
            "1 de dez"
        );
        assert_eq!(
            relative_date(days_from_civil(2025, 1, 15) as Millis * day, now),
            "15 de jan de 2025"
        );
    }

    #[test]
    fn route_scope() {
        let id = Id::new();
        assert_eq!(Route::All.scope(), NoteScope::All);
        assert_eq!(Route::Folder(id).scope(), NoteScope::Folder(id));
        assert_eq!(Route::Trash.scope(), NoteScope::Trash);
    }

    #[test]
    fn helpers() {
        assert_eq!(elide("abc", 5), "abc");
        assert_eq!(elide("abcdefg", 5), "abcd…");
        assert_eq!(grid_columns(1000.0, 220.0, 12.0), 4);
        assert_eq!(grid_columns(100.0, 220.0, 12.0), 1);
    }
}
