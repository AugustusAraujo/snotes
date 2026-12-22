//! Editor da nota: barra superior, barra de ferramentas vertical, painel de caneta,
//! canvas central (pintura e entrada em `ink_canvas`), texto, imagens, áudio,
//! desfazer/refazer, zoom, rolagem, páginas, exportação e salvamento automático.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, TouchId, Vec2};
use notes_core::export;
use notes_core::model::{
    AudioBlock, Document, ElemKind, Id, ImageBlock, NoteMeta, PageLayout, PenGroup, PenKind,
    PenPreset, Stroke, StrokeGroup, TextBlock,
};
use notes_core::model::{Element, Page};
use notes_core::settings::{AppSettings, ScrollDirection};
use notes_core::store::{Store, StoreError};
use notes_core::undo::History;

use crate::dialogs::{
    ConfirmDialog, Dialog, DialogResult, ExportDialog, ExportKind, PageTemplateDialog,
    PenNameDialog, TagsDialog,
};
use crate::ink_canvas::{self, InputEnv, Transform};
use crate::media::MediaCache;
use crate::platform_input::{self, StylusState};
use crate::stylus::{self, Override};
use crate::theme;
use crate::ui_prefs::UiPrefs;

/// Ferramenta ativa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Pen,
    Eraser,
    Text,
    Select,
    Image,
    Audio,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Pen,
        Tool::Eraser,
        Tool::Text,
        Tool::Select,
        Tool::Image,
        Tool::Audio,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Pen => "Caneta",
            Tool::Eraser => "Borracha",
            Tool::Text => "Texto",
            Tool::Select => "Seleção",
            Tool::Image => "Imagem",
            Tool::Audio => "Áudio",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Pen => "✎",
            Tool::Eraser => "⌫",
            Tool::Text => "T",
            Tool::Select => "▣",
            Tool::Image => "▰",
            Tool::Audio => "♪",
        }
    }
}

/// Seleção atual (ids + retângulo de laço).
#[derive(Debug, Default, Clone)]
pub struct Selection {
    pub ids: Vec<Id>,
    pub rect: Option<Rect>,
}

/// Estado de salvamento mostrado na barra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    /// Há alterações não salvas (o salvamento automático está para acontecer).
    Pending,
    Error(String),
}

/// Pedido do editor para o app.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorMessage {
    Toast(String),
    /// O editor pediu para fechar (o app deve salvar o que falta antes).
    Close,
}

/// Arquivo de mídia a inserir (vindo de um caminho digitado).
#[derive(Debug, Clone, PartialEq)]
pub enum MediaKind {
    Image(PathBuf),
    Audio(PathBuf),
}

/// Classifica um arquivo pela extensão como imagem ou áudio.
pub fn classify_media(path: &Path) -> Option<MediaKind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())?;
    const IMG: [&str; 7] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "tif"];
    const AUDIO: [&str; 6] = ["mp3", "wav", "m4a", "ogg", "flac", "aac"];
    if IMG.contains(&ext.as_str()) {
        Some(MediaKind::Image(path.to_path_buf()))
    } else if AUDIO.contains(&ext.as_str()) {
        Some(MediaKind::Audio(path.to_path_buf()))
    } else {
        None
    }
}

pub struct Editor {
    pub note_id: Id,
    pub doc: Document,
    pub history: History,
    pub page: usize,
    /// Ferramenta selecionada na barra (persistente).
    pub tool: Tool,
    /// Ferramenta em uso neste frame: `tool` com o override da caneta (ponta de
    /// borracha, botões) aplicado. Não é persistente.
    pub active_tool: Tool,
    /// Override da caneta em vigor neste frame (para o indicador na barra).
    pub stylus_override: Option<Override>,
    /// Leitura bruta da caneta neste frame (ver `platform_input`).
    pub stylus: StylusState,
    pub pen: PenPreset,
    pub pen_group: PenGroup,
    pub zoom: f32,
    pub scroll: Vec2,
    pub transform: Option<Transform>,
    pub canvas: Option<Rect>,
    pub dirty: bool,
    pub last_edit: Option<Instant>,
    pub save_state: SaveState,
    pub title: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub locked: bool,

    // Entrada (ver `ink_canvas::handle_input`).
    pub pending: Option<Stroke>,
    pub pending_touch: Option<TouchId>,
    pub mouse_drawing: bool,
    pub eraser_pos: Option<Pos2>,
    pub eraser_touch: Option<TouchId>,
    pub eraser_mouse: bool,
    pub eraser_active: bool,

    // Seleção.
    pub selection: Selection,
    pub select_start: Option<Pos2>,
    pub select_moving: bool,
    pub select_moved: bool,
    pub select_last: Pos2,

    // Texto.
    pub editing_text: Option<usize>,
    pub text_draft: String,
    pub text_new: bool,
    pub text_focus_requested: bool,
    pub text_size: f32,
    pub text_color: u32,

    // Mídia.
    pub media_path: String,
    pub media_insert: Option<MediaKind>,

    // Diálogos internos.
    pub export_dialog: Option<ExportDialog>,
    pub template_dialog: Option<PageTemplateDialog>,
    pub pen_name_dialog: Option<PenNameDialog>,
    pub tags_dialog: Option<TagsDialog>,
    pub confirm_trash: Option<ConfirmDialog>,

    pub messages: Vec<EditorMessage>,

    /// Tamanhos medidos dos painéis (para reservar o mesmo espaço quando ocultos
    /// durante a escrita, evitando que o canvas "pule" no meio de um traço).
    pub top_bar_height: f32,
    pub side_width: f32,
}

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const AUTOSAVE_MS: u128 = 800;

impl Editor {
    pub fn new(note: &NoteMeta, doc: Document, settings: &AppSettings) -> Self {
        let pen = settings.last_pen.clone();
        let pen_group = pen.pen.group();
        let history = History::new(doc.clone());
        Self {
            history,
            note_id: note.id,
            doc,
            page: 0,
            tool: Tool::Pen,
            active_tool: Tool::Pen,
            stylus_override: None,
            stylus: StylusState::empty(),
            pen,
            pen_group,
            zoom: 1.0,
            scroll: Vec2::ZERO,
            transform: None,
            canvas: None,
            dirty: false,
            last_edit: None,
            save_state: SaveState::Saved,
            title: note.title.clone(),
            tags: note.tags.clone(),
            pinned: note.pinned,
            locked: note.locked,
            pending: None,
            pending_touch: None,
            mouse_drawing: false,
            eraser_pos: None,
            eraser_touch: None,
            eraser_mouse: false,
            eraser_active: false,
            selection: Selection::default(),
            select_start: None,
            select_moving: false,
            select_moved: false,
            select_last: Pos2::ZERO,
            editing_text: None,
            text_draft: String::new(),
            text_new: false,
            text_focus_requested: false,
            text_size: 18.0,
            text_color: 0x00_00_00,
            media_path: String::new(),
            media_insert: None,
            export_dialog: None,
            template_dialog: None,
            pen_name_dialog: None,
            tags_dialog: None,
            confirm_trash: None,
            messages: Vec::new(),
            top_bar_height: 96.0,
            side_width: 56.0 + 250.0,
        }
    }

    // -- helpers de documento ---------------------------------------------------

    pub fn page(&self) -> &Page {
        &self.doc.pages[self.page_index()]
    }

    fn page_mut(&mut self) -> &mut Page {
        let i = self.page_index();
        &mut self.doc.pages[i]
    }

    fn page_index(&self) -> usize {
        self.page.min(self.doc.pages.len().saturating_sub(1))
    }

    /// Marca o documento como alterado (para o salvamento automático).
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        self.save_state = SaveState::Pending;
    }

    /// Confirma uma edição concluída no histórico e marca como sujo.
    pub fn commit(&mut self) {
        let doc = self.doc.clone();
        self.history.push(doc);
        self.mark_dirty();
    }

    // -- traços (chamados por `ink_canvas`) ---------------------------------------

    pub fn begin_stroke(&mut self, pos: Pos2, pressure: f32, zoom: f32) {
        let mut s = Stroke::new(
            self.pen.pen,
            self.pen.color,
            self.pen.width,
            self.pen.opacity,
        );
        ink_canvas::push_point(&mut s, pos.x, pos.y, pressure, zoom);
        self.pending = Some(s);
    }

    pub fn add_point(&mut self, pos: Pos2, pressure: f32, zoom: f32) {
        if let Some(s) = &mut self.pending {
            ink_canvas::push_point(s, pos.x, pos.y, pressure, zoom);
        }
    }

    /// Insere o traço em curso na página e registra no histórico.
    pub fn finish_stroke(&mut self, page: usize) {
        let Some(s) = self.pending.take() else { return };
        if s.points.is_empty() || self.doc.pages.is_empty() {
            return;
        }
        let page = page.min(self.doc.pages.len() - 1);
        let elements = &mut self.doc.pages[page].elements;
        match elements.last_mut() {
            Some(Element {
                kind: ElemKind::Ink(g),
                ..
            }) => g.strokes.push(s),
            _ => {
                let mut g = StrokeGroup::default();
                g.strokes.push(s);
                elements.push(Element::new(ElemKind::Ink(g)));
            }
        }
        self.commit();
    }

    /// Raio da borracha na tela (pixels): `eraser_size` (pontos) vezes o zoom.
    pub fn eraser_radius_screen(&self, eraser_size: f32) -> f32 {
        self.transform.map_or(1.0, |t| t.zoom) * eraser_size * 0.5
    }

    /// Lê a caneta deste frame e calcula a ferramenta efetiva por cima da selecionada.
    /// Não altera `self.tool`: ao levantar a caneta ou soltar o botão, volta ao selecionado.
    fn update_stylus_override(&mut self, ctx: &egui::Context, prefs: &UiPrefs) {
        self.stylus = platform_input::current();
        self.stylus_override = stylus::active_override(self.tool, &self.stylus, prefs);
        self.active_tool = stylus::effective_tool(self.tool, &self.stylus, prefs);
        if self.stylus.in_range {
            // Mantém o frame bombeando o estado da caneta (Wayland) enquanto ela está
            // em alcance, inclusive em hover.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    // -- desfazer / refazer ----------------------------------------------------------

    pub fn undo(&mut self) {
        if self.commit_text_if_editing() {
            return;
        }
        if let Some(prev) = self.history.undo(&self.doc) {
            self.doc = prev;
            self.after_restore();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(&self.doc) {
            self.doc = next;
            self.after_restore();
        }
    }

    fn after_restore(&mut self) {
        if self.page >= self.doc.pages.len() {
            self.page = self.doc.pages.len().saturating_sub(1);
        }
        self.scroll = Vec2::ZERO;
        self.selection = Selection::default();
        self.editing_text = None;
        self.pending = None;
        self.mark_dirty();
    }

    /// Confirma a edição de texto em curso, se houver. Devolve true se havia edição.
    fn commit_text_if_editing(&mut self) -> bool {
        if self.editing_text.is_none() {
            return false;
        }
        let draft = std::mem::take(&mut self.text_draft);
        self.apply_text_draft(draft);
        true
    }

    fn apply_text_draft(&mut self, draft: String) {
        let Some(index) = self.editing_text.take() else {
            return;
        };
        let page = self.page_index();
        if let Some(p) = self.doc.pages.get_mut(page) {
            let remove = self.text_new && draft.trim().is_empty();
            if remove {
                if index < p.elements.len() {
                    p.elements.remove(index);
                }
            } else if let Some(Element {
                kind: ElemKind::Text(b),
                ..
            }) = p.elements.get_mut(index)
            {
                b.text = draft;
            }
        }
        self.text_new = false;
        self.commit();
    }

    // -- páginas --------------------------------------------------------------------

    pub fn add_page(&mut self, layout: PageLayout, background: notes_core::model::PageBackground) {
        self.commit_text_if_editing();
        self.doc.add_page(layout, background);
        self.page = self.doc.pages.len() - 1;
        self.scroll = Vec2::ZERO;
        self.selection = Selection::default();
        self.commit();
    }

    pub fn goto_page(&mut self, page: usize) {
        if page < self.doc.pages.len() && page != self.page {
            self.commit_text_if_editing();
            self.page = page;
            self.scroll = Vec2::ZERO;
            self.selection = Selection::default();
        }
    }

    pub fn set_page_layout(&mut self, layout: PageLayout) {
        self.page_mut().layout = layout;
        self.scroll = Vec2::ZERO;
        self.commit();
    }

    /// Aplica o modelo de fundo a esta página ou a todas.
    pub fn apply_template(&mut self, bg: notes_core::model::PageBackground, all: bool) {
        if all {
            for p in &mut self.doc.pages {
                p.background = bg;
            }
        } else {
            self.page_mut().background = bg;
        }
        self.commit();
    }

    // -- texto ----------------------------------------------------------------------

    /// Cria um bloco de texto vazio em `pos` (coordenadas de página) e começa a editá-lo.
    pub fn create_text_at(&mut self, pos: Pos2) {
        if self.doc.pages.is_empty() {
            return;
        }
        let page = self.page_index();
        let page_w = self.doc.pages[page].layout.width();
        let width = (page_w - 80.0).clamp(120.0, 600.0);
        let x = pos.x.clamp(20.0, (page_w - width - 20.0).max(20.0));
        let mut b = TextBlock::new(x, pos.y.max(10.0), width);
        b.font_size = self.text_size;
        b.color = self.text_color;
        let index = self.doc.pages[page].elements.len();
        self.doc.pages[page]
            .elements
            .push(Element::new(ElemKind::Text(b)));
        self.editing_text = Some(index);
        self.text_draft = String::new();
        self.text_new = true;
        self.text_focus_requested = true;
    }

    fn start_editing(&mut self, index: usize) {
        if let Some(Element {
            kind: ElemKind::Text(b),
            ..
        }) = self
            .doc
            .pages
            .get(self.page_index())
            .and_then(|p| p.elements.get(index))
        {
            self.text_draft = b.text.clone();
            self.editing_text = Some(index);
            self.text_new = false;
            self.text_focus_requested = true;
        }
    }

    fn text_block_at(&self, p: Pos2) -> Option<usize> {
        self.page().elements.iter().position(|e| {
            matches!(e.kind, ElemKind::Text(_)) && e.bounds().is_some_and(|b| b.contains(p.x, p.y))
        })
    }

    // -- mídia ----------------------------------------------------------------------

    /// Insere uma imagem (caminho absoluto) na posição de página dada.
    pub fn insert_image(
        &mut self,
        store: &mut Store,
        media: &mut MediaCache,
        src: &Path,
        pos: Pos2,
    ) -> Result<(), String> {
        let rel = store
            .store_media(self.note_id, src)
            .map_err(|e| e.to_string())?;
        let (w, h) = media
            .dimensions(src)
            .ok_or_else(|| "Não foi possível ler as dimensões da imagem.".to_string())?;
        let page = self.page_index();
        let (page_w, page_h) = {
            let p = &self.doc.pages[page];
            (p.layout.width(), p.effective_height())
        };
        let max_w = page_w - 80.0;
        let max_h = page_h * 0.6;
        let k = (max_w / w as f32).min(max_h / h as f32).min(1.0);
        let (bw, bh) = (w as f32 * k, h as f32 * k);
        let block = ImageBlock {
            x: pos.x.clamp(20.0, (page_w - bw - 20.0).max(20.0)),
            y: pos.y.max(20.0),
            width: bw,
            height: bh,
            path: rel,
        };
        self.doc.pages[page]
            .elements
            .push(Element::new(ElemKind::Image(block)));
        self.commit();
        Ok(())
    }

    /// Anexa um arquivo de áudio na posição de página dada.
    pub fn insert_audio(&mut self, store: &mut Store, src: &Path, pos: Pos2) -> Result<(), String> {
        let rel = store
            .store_media(self.note_id, src)
            .map_err(|e| e.to_string())?;
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Áudio")
            .to_string();
        let block = AudioBlock {
            x: pos.x.max(20.0),
            y: pos.y.max(20.0),
            path: rel,
            duration_secs: None,
            name,
        };
        let page = self.page_index();
        self.doc.pages[page]
            .elements
            .push(Element::new(ElemKind::Audio(block)));
        self.commit();
        Ok(())
    }

    fn insert_media(
        &mut self,
        store: &mut Store,
        media: &mut MediaCache,
        kind: MediaKind,
        pos: Pos2,
    ) {
        let res = match &kind {
            MediaKind::Image(p) => self.insert_image(store, media, p, pos),
            MediaKind::Audio(p) => self.insert_audio(store, p, pos),
        };
        match res {
            Ok(()) => self.media_path.clear(),
            Err(e) => self.messages.push(EditorMessage::Toast(e)),
        }
    }

    fn handle_dropped(
        &mut self,
        store: &mut Store,
        media: &mut MediaCache,
        files: Vec<egui::DroppedFile>,
        pos: Pos2,
    ) {
        for f in files {
            let Some(path) = f.path else { continue };
            match classify_media(&path) {
                Some(kind) => self.insert_media(store, media, kind, pos),
                None => self.messages.push(EditorMessage::Toast(format!(
                    "Tipo de arquivo não suportado: {}",
                    path.display()
                ))),
            }
        }
    }

    // -- salvamento ---------------------------------------------------------------------

    /// Salva o documento agora (se estiver sujo ou `force`). Devolve true se salvou.
    pub fn save_now(&mut self, store: &mut Store, force: bool) -> bool {
        if !self.dirty && !force {
            return false;
        }
        match store.save_document(self.note_id, &self.doc) {
            Ok(()) => {
                self.dirty = false;
                self.save_state = SaveState::Saved;
                true
            }
            Err(e) => {
                let msg = format!("Falha ao salvar: {e}");
                self.save_state = SaveState::Error(msg.clone());
                self.messages.push(EditorMessage::Toast(msg));
                false
            }
        }
    }

    fn autosave(&mut self, store: &mut Store) {
        let due = self.dirty
            && self
                .last_edit
                .is_none_or(|t| t.elapsed().as_millis() >= AUTOSAVE_MS);
        if due {
            self.save_now(store, false);
        }
    }

    /// Chamado ao sair do editor: confirma texto e salva o que estiver pendente.
    pub fn flush(&mut self, store: &mut Store) {
        self.commit_text_if_editing();
        self.save_now(store, false);
    }

    // -- interface -------------------------------------------------------------------------

    /// Desenha o editor inteiro (painéis + canvas). Mensagens ficam em `self.messages`.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        store: &mut Store,
        media: &mut MediaCache,
        prefs: &UiPrefs,
    ) {
        self.messages.clear();
        self.update_stylus_override(ctx, prefs);
        let writing = self.pending.is_some() || self.eraser_active;
        let hide = store.settings().hide_toolbar_while_writing && writing;
        if hide {
            // Mesmo espaço, sem controles: o canvas não se move durante o traço.
            let h = self.top_bar_height;
            egui::TopBottomPanel::top("editor_top")
                .frame(egui::Frame::NONE)
                .exact_height(h)
                .show(ctx, |_ui| {});
            let w = self.side_width;
            egui::SidePanel::left("editor_side")
                .frame(egui::Frame::NONE)
                .exact_width(w)
                .show(ctx, |_ui| {});
        } else {
            self.show_top_bar(ctx, store);
            self.show_tool_bar(ctx);
            self.show_side_panel(ctx, store);
        }
        self.show_canvas(ctx, store, media);
        self.show_text_area(ctx);
        self.show_zoom_controls(ctx);
        self.show_dialogs(ctx, store);
        self.handle_keys(ctx, store);

        self.autosave(store);
        if self.dirty || self.editing_text.is_some() || !self.messages.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context, store: &mut Store) {
        let no_focus = ctx.memory(|m| m.focused().is_none());
        if no_focus {
            let ctrl = egui::Modifiers::COMMAND;
            if ctx.input_mut(|i| i.consume_key(ctrl.plus(egui::Modifiers::SHIFT), egui::Key::Z))
                || ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::Y))
            {
                self.redo();
            } else if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::Z)) {
                self.undo();
            } else if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::S)) {
                self.save_now(store, false);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace))
            {
                if self.active_tool == Tool::Select && !self.selection.ids.is_empty() {
                    let ids = std::mem::take(&mut self.selection.ids);
                    if ink_canvas::delete_elements(self.page_mut(), &ids) {
                        self.selection.rect = None;
                        self.commit();
                    }
                }
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.selection = Selection::default();
            } else if ctx.input(|i| i.key_pressed(egui::Key::PageUp)) {
                self.goto_page(self.page.saturating_sub(1));
            } else if ctx.input(|i| i.key_pressed(egui::Key::PageDown)) {
                self.goto_page(self.page + 1);
            }
        }
    }

    // -- barra superior ----------------------------------------------------------------------

    fn show_top_bar(&mut self, ctx: &egui::Context, store: &mut Store) {
        let top = egui::TopBottomPanel::top("editor_top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("‹ Voltar").clicked() {
                    self.messages.push(EditorMessage::Close);
                }
                ui.separator();
                let title_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.title)
                        .hint_text("Sem título")
                        .desired_width(260.0)
                        .font(egui::FontId::proportional(18.0)),
                );
                if title_resp.lost_focus() {
                    let t = self.title.clone();
                    if store.set_title(self.note_id, &t).is_err() {
                        self.messages
                            .push(EditorMessage::Toast("Falha ao salvar o título.".into()));
                    }
                }
                ui.separator();
                let tags = self.tags.clone();
                for tag in &tags {
                    if ui
                        .selectable_label(false, format!("# {tag}"))
                        .on_hover_text("Editar tags")
                        .clicked()
                    {
                        self.tags_dialog = Some(TagsDialog::new(self.note_id, tags.clone()));
                        break;
                    }
                }
                if ui.small_button("＋ tag").clicked() {
                    self.tags_dialog = Some(TagsDialog::new(self.note_id, self.tags.clone()));
                }
                ui.separator();
                if ui
                    .selectable_label(self.pinned, "Fixar")
                    .on_hover_text("Fixar nos favoritos")
                    .clicked()
                {
                    match store.set_pinned(self.note_id, !self.pinned) {
                        Ok(()) => self.pinned = !self.pinned,
                        Err(e) => self.messages.push(EditorMessage::Toast(e.to_string())),
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.more_menu(ui, store);
                    ui.separator();
                    if let Some(o) = self.stylus_override {
                        ui.label(
                            egui::RichText::new(format!("{}  {}", o.icon(), o.label()))
                                .strong()
                                .color(theme::accent(ctx.theme())),
                        )
                        .on_hover_text("Ponta ou botão da caneta em uso; solte para voltar à ferramenta selecionada.");
                        ui.separator();
                    }
                    match &self.save_state {
                        SaveState::Saved => {
                            ui.label(egui::RichText::new("Salvo").weak());
                        }
                        SaveState::Pending => {
                            ui.spinner();
                            ui.label("Salvando…");
                        }
                        SaveState::Error(e) => {
                            ui.colored_label(Color32::from_rgb(0xC8, 0x3A, 0x3A), "Erro ao salvar")
                                .on_hover_text(e.clone());
                        }
                    }
                    if self.locked {
                        ui.label("🔒");
                    }
                });
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let n = self.doc.pages.len();
                ui.label(format!("Página {}/{}", self.page + 1, n));
                if ui.small_button("◀").clicked() {
                    self.goto_page(self.page.saturating_sub(1));
                }
                if ui.small_button("▶").clicked() {
                    self.goto_page(self.page + 1);
                }
                let (layout, preferred_bg) = {
                    let s = store.settings();
                    (self.page().layout, s.preferred_background)
                };
                if ui.button("＋ Página").clicked() {
                    self.add_page(layout, preferred_bg);
                }
                if ui.button("Modelo de página").clicked() {
                    self.template_dialog = Some(PageTemplateDialog::new(self.page().background));
                }
                ui.separator();
                if ui
                    .add_enabled(self.history.can_undo(), egui::Button::new("Desfazer"))
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(self.history.can_redo(), egui::Button::new("Refazer"))
                    .clicked()
                {
                    self.redo();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let page = self.page();
                    let text = format!(
                        "{} · {} · {}",
                        page.layout.label(),
                        page.background.style.label(),
                        if self.locked {
                            "Bloqueada"
                        } else {
                            "Desbloqueada"
                        }
                    );
                    ui.label(egui::RichText::new(text).weak());
                });
            });
            ui.add_space(2.0);
        });
        self.top_bar_height = top.response.rect.height();
    }

    fn more_menu(&mut self, ui: &mut egui::Ui, store: &mut Store) {
        ui.menu_button("Mais", |ui| {
            let mut export_kind: Option<ExportKind> = None;
            if ui.button("Exportar PNG (página atual)").clicked() {
                export_kind = Some(ExportKind::PngPage(self.page));
            }
            if ui.button("Exportar PDF").clicked() {
                export_kind = Some(ExportKind::Pdf);
            }
            if ui.button("Exportar TXT").clicked() {
                export_kind = Some(ExportKind::Txt);
            }
            if let Some(kind) = export_kind {
                let mut d = ExportDialog::new(&self.title, self.page, self.doc.pages.len());
                d.kind = kind;
                d.path = d.suggested_path();
                self.export_dialog = Some(d);
                ui.close();
            }
            ui.separator();
            if self.locked {
                if ui.button("Desbloquear nota").clicked() {
                    match store.set_locked(self.note_id, false) {
                        Ok(()) => self.locked = false,
                        Err(e) => self.messages.push(EditorMessage::Toast(e.to_string())),
                    }
                    ui.close();
                }
            } else if ui.button("Bloquear nota").clicked() {
                match store.set_locked(self.note_id, true) {
                    Ok(()) => self.locked = true,
                    Err(StoreError::NoPassword) => {
                        self.messages.push(EditorMessage::Toast(
                            "Defina uma senha nas Configurações antes de bloquear.".into(),
                        ));
                    }
                    Err(e) => self.messages.push(EditorMessage::Toast(e.to_string())),
                }
                ui.close();
            }
            ui.menu_button("Propriedades da página", |ui| {
                let current = self.page().layout;
                for layout in [
                    PageLayout::a4_portrait(),
                    PageLayout::a4_landscape(),
                    PageLayout::long(),
                    PageLayout::infinite(),
                ] {
                    let label = if layout == current {
                        format!("✓ {}", layout.label())
                    } else {
                        layout.label().to_string()
                    };
                    if ui.button(label).clicked() {
                        self.set_page_layout(layout);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Mover para a lixeira").clicked() {
                self.confirm_trash = Some(ConfirmDialog::new(
                    "Mover para a lixeira",
                    "Esta nota vai para a lixeira. Você pode restaurá-la em até 30 dias.",
                    "Mover",
                ));
                ui.close();
            }
        });
    }

    // -- barra de ferramentas ----------------------------------------------------------------

    fn show_tool_bar(&mut self, ctx: &egui::Context) {
        let mut tool = self.tool;
        // Destaca a ferramenta em uso (selecionada ou override da caneta).
        let active = self.active_tool;
        let (mut zoom_out, mut zoom_in, mut fit) = (false, false, false);
        egui::SidePanel::left("editor_tools")
            .resizable(false)
            .exact_width(56.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    let accent = theme::accent(ctx.theme());
                    for t in Tool::ALL {
                        let sel = active == t;
                        let btn = ui.add_sized(
                            [44.0, 44.0],
                            egui::Button::new(egui::RichText::new(t.icon()).size(18.0))
                                .fill(if sel { accent } else { Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE),
                        );
                        if btn.on_hover_text(t.label()).clicked() {
                            tool = t;
                        }
                    }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    fit = ui
                        .small_button("Ajustar")
                        .on_hover_text("Ajustar à tela")
                        .clicked();
                    zoom_in = ui
                        .small_button("+")
                        .on_hover_text("Aumentar zoom")
                        .clicked();
                    zoom_out = ui
                        .small_button("−")
                        .on_hover_text("Diminuir zoom")
                        .clicked();
                });
            });
        if tool != self.tool {
            self.switch_tool(tool);
        }
        if zoom_in {
            self.zoom = (self.zoom * 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        if zoom_out {
            self.zoom = (self.zoom / 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        if fit {
            self.zoom = self.fit_zoom_value();
        }
    }

    fn switch_tool(&mut self, tool: Tool) {
        if self.tool == Tool::Select && tool != Tool::Select {
            self.selection = Selection::default();
        }
        if self.tool == Tool::Text && tool != Tool::Text {
            self.commit_text_if_editing();
        }
        self.tool = tool;
        self.pending = None;
        self.mouse_drawing = false;
        self.eraser_mouse = false;
        self.eraser_touch = None;
    }

    fn fit_zoom_value(&self) -> f32 {
        match (self.canvas, self.page_size()) {
            (Some(c), Some(size)) => ink_canvas::fit_zoom(c, size, 40.0),
            _ => 1.0,
        }
    }

    fn page_size(&self) -> Option<Vec2> {
        let p = self.doc.pages.get(self.page_index())?;
        Some(egui::vec2(p.layout.width(), p.effective_height()))
    }

    // -- painel lateral (caneta/borracha/texto/seleção/imagem/áudio) -------------------------

    fn show_side_panel(&mut self, ctx: &egui::Context, store: &mut Store) {
        let width = if self.tool == Tool::Pen { 250.0 } else { 220.0 };
        let tool = self.tool;
        let side = egui::SidePanel::left("editor_side")
            .resizable(true)
            .default_width(width)
            .width_range(180.0..=320.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match tool {
                        Tool::Pen => self.pen_panel(ui, store),
                        Tool::Eraser => self.eraser_panel(ui, store),
                        Tool::Text => self.text_panel(ui),
                        Tool::Select => self.select_panel(ui),
                        Tool::Image | Tool::Audio => self.media_panel(ui, tool),
                    });
            });
        // Largura total dos painéis laterais (ferramentas + painel da ferramenta).
        self.side_width = side.response.rect.width() + 56.0 + 1.0;
    }

    fn pen_panel(&mut self, ui: &mut egui::Ui, store: &mut Store) {
        ui.heading("Caneta");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let mut group = self.pen_group;
            for g in [
                PenGroup::Pen,
                PenGroup::Brush,
                PenGroup::Marker,
                PenGroup::Other,
            ] {
                if ui.selectable_label(group == g, g.label()).clicked() {
                    group = g;
                }
            }
            self.pen_group = group;
        });
        ui.separator();
        let group = self.pen_group;
        let mut chosen: Option<PenKind> = None;
        for kind in PenKind::ALL {
            if kind.group() != group {
                continue;
            }
            if ui
                .selectable_label(self.pen.pen == kind, kind.label())
                .clicked()
            {
                chosen = Some(kind);
            }
        }
        if let Some(kind) = chosen {
            // Ao trocar o tipo, adota espessura/opacidade padrão, mantendo a cor.
            self.pen.pen = kind;
            self.pen.width = kind.default_width();
            self.pen.opacity = kind.default_opacity();
            self.persist_pen(store);
        }
        ui.separator();
        ui.label("Cor");
        let before = self.pen.clone();
        let recents = store.settings().recent_colors.clone();
        color_palette(ui, &mut self.pen.color, &recents);
        ui.add_space(4.0);
        ui.label("Espessura");
        ui.add(egui::Slider::new(&mut self.pen.width, 0.5..=40.0).text("pt"));
        ui.label("Opacidade");
        ui.add(egui::Slider::new(&mut self.pen.opacity, 0.05..=1.0).text("x"));
        if before != self.pen {
            self.persist_pen(store);
        }
        ui.separator();
        if ui.button("Salvar caneta").clicked() {
            self.pen_name_dialog = Some(PenNameDialog::new(&self.pen.name));
        }
        let favorites = store.settings().favorite_pens.clone();
        if !favorites.is_empty() {
            ui.add_space(4.0);
            ui.label("Favoritas");
            let mut apply: Option<usize> = None;
            let mut remove: Option<String> = None;
            for (i, p) in favorites.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, g, b) = notes_core::model::rgb(p.color);
                    let c = ui.cursor().left_center();
                    ui.painter().circle_filled(
                        c + egui::vec2(5.0, 0.0),
                        5.0,
                        Color32::from_rgb(r, g, b),
                    );
                    ui.add_space(12.0);
                    let active = self.pen.pen == p.pen
                        && self.pen.color == p.color
                        && (self.pen.width - p.width).abs() < 1e-3;
                    if ui.selectable_label(active, &p.name).clicked() {
                        apply = Some(i);
                    }
                    if ui.small_button("x").on_hover_text("Remover").clicked() {
                        remove = Some(p.name.clone());
                    }
                });
            }
            if let Some(i) = apply {
                if let Some(p) = favorites.get(i) {
                    self.pen = p.clone();
                    self.pen_group = p.pen.group();
                    self.persist_pen(store);
                }
            }
            if let Some(name) = remove {
                store.settings_mut().remove_favorite_pen(&name);
                self.save_settings(store);
            }
        }
        ui.separator();
        let mut finger = store.settings().finger_drawing;
        let mut spen_only = store.settings().spen_only;
        let cf = ui.checkbox(&mut finger, "Desenhar com o dedo").changed();
        let cs = ui.checkbox(&mut spen_only, "Somente S Pen").changed();
        if cf || cs {
            let s = store.settings_mut();
            s.finger_drawing = finger;
            s.spen_only = spen_only;
            self.save_settings(store);
        }
    }

    fn persist_pen(&mut self, store: &mut Store) {
        let preset = self.pen.clone();
        let color = preset.color;
        let s = store.settings_mut();
        s.last_pen = preset;
        s.push_recent_color(color);
        self.save_settings(store);
    }

    fn save_settings(&mut self, store: &mut Store) {
        if let Err(e) = store.save_settings() {
            self.messages.push(EditorMessage::Toast(format!(
                "Falha ao salvar configurações: {e}"
            )));
        }
    }

    fn eraser_panel(&mut self, ui: &mut egui::Ui, store: &mut Store) {
        ui.heading("Borracha");
        ui.add_space(4.0);
        let mut stroke_mode = store.settings().eraser_stroke_mode;
        let mut size = store.settings().eraser_size;
        let m1 = ui
            .radio_value(&mut stroke_mode, true, "Apagar traço inteiro")
            .changed();
        let m2 = ui
            .radio_value(&mut stroke_mode, false, "Apagar por parte")
            .changed();
        ui.add_space(6.0);
        let slider = ui.add(egui::Slider::new(&mut size, 4.0..=120.0).text("px"));
        {
            let s = store.settings_mut();
            s.eraser_stroke_mode = stroke_mode;
            s.eraser_size = size;
        }
        if m1 || m2 || (slider.changed() && !slider.dragged()) || slider.drag_stopped() {
            self.save_settings(store);
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Passe a borracha sobre o traço para apagar.")
                .weak()
                .small(),
        );
    }

    fn text_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Texto");
        ui.add_space(4.0);
        ui.label("Clique na página para criar uma caixa de texto.");
        ui.add_space(6.0);
        ui.label("Tamanho da letra");
        ui.add(egui::Slider::new(&mut self.text_size, 10.0..=72.0).text("pt"));
        ui.label("Cor");
        let mut rgb = {
            let (r, g, b) = notes_core::model::rgb(self.text_color);
            [r, g, b]
        };
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            self.text_color = notes_core::model::pack_rgb(rgb[0], rgb[1], rgb[2]);
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Esc ou Ctrl+Enter confirma; clicar fora também.")
                .weak()
                .small(),
        );
    }

    fn select_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Seleção");
        ui.add_space(4.0);
        ui.label("Arraste na página para selecionar. Arraste a seleção para mover. Delete apaga.");
        let n = self.selection.ids.len();
        ui.label(if n == 0 {
            "Nada selecionado.".to_string()
        } else {
            format!("{n} elemento(s) selecionado(s).")
        });
        ui.add_space(4.0);
        let mut delete = false;
        let mut clear = false;
        ui.add_enabled_ui(n > 0, |ui| {
            delete = ui.button("Apagar selecionados").clicked();
            clear = ui.button("Desmarcar").clicked();
        });
        if delete {
            let ids = std::mem::take(&mut self.selection.ids);
            if ink_canvas::delete_elements(self.page_mut(), &ids) {
                self.selection.rect = None;
                self.commit();
            }
        }
        if clear {
            self.selection = Selection::default();
        }
    }

    fn media_panel(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let is_image = tool == Tool::Image;
        ui.heading(if is_image { "Imagem" } else { "Áudio" });
        ui.add_space(4.0);
        if is_image {
            ui.label("Arraste um arquivo de imagem para a página, ou indique um caminho:");
        } else {
            ui.label("Anexe um arquivo de áudio arrastando-o para a página ou pelo caminho:");
        }
        let hint = if is_image {
            "/caminho/da/imagem.png"
        } else {
            "/caminho/do/audio.mp3"
        };
        ui.add(
            egui::TextEdit::singleline(&mut self.media_path)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        let valid = !self.media_path.trim().is_empty();
        let label = if is_image {
            "Inserir imagem"
        } else {
            "Anexar áudio"
        };
        if ui.add_enabled(valid, egui::Button::new(label)).clicked() {
            let path = PathBuf::from(self.media_path.trim());
            self.media_insert = Some(if is_image {
                MediaKind::Image(path)
            } else {
                MediaKind::Audio(path)
            });
        }
        if !is_image {
            ui.separator();
            ui.label("Áudios nesta página");
            let names: Vec<String> = self
                .page()
                .elements
                .iter()
                .filter_map(|e| match &e.kind {
                    ElemKind::Audio(a) => Some(a.name.clone()),
                    _ => None,
                })
                .collect();
            if names.is_empty() {
                ui.label(egui::RichText::new("Nenhum áudio.").weak());
            }
            for n in names {
                ui.horizontal(|ui| {
                    ui.label("♪");
                    ui.add(egui::Label::new(&n).truncate());
                    ui.add_enabled(false, egui::Button::new("▶ Tocar"))
                        .on_hover_text("Reprodução em breve");
                });
            }
        }
    }

    // -- canvas ------------------------------------------------------------------------------

    fn show_canvas(&mut self, ctx: &egui::Context, store: &mut Store, media: &mut MediaCache) {
        // Variáveis preenchidas dentro do painel e aplicadas depois (evita empréstimos cruzados).
        let mut dropped: Vec<egui::DroppedFile> = Vec::new();
        let mut dropped_pos = Pos2::ZERO;
        let mut text_click: Option<Pos2> = None;
        let mut pending_insert = self.media_insert.take();

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let canvas = ui.max_rect();
                let dark = ui.visuals().dark_mode;
                ui.painter()
                    .rect_filled(canvas, 0.0, theme::desk_color(dark));

                let Some(page_size) = self.page_size() else {
                    return;
                };
                let page_index = self.page_index();

                // Zoom com Ctrl+scroll (ou pinça), mantendo o ponto sob o cursor fixo.
                let zoom_delta = ctx.input(|i| i.zoom_delta());
                if zoom_delta != 1.0 && self.transform.is_some() {
                    let anchor = ctx
                        .input(|i| i.pointer.hover_pos())
                        .unwrap_or(canvas.center());
                    let new_zoom = (self.zoom * zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
                    if let Some(t) = self.transform {
                        let (t2, s2) = ink_canvas::zoom_at(canvas, page_size, t, new_zoom, anchor);
                        self.zoom = t2.zoom;
                        self.scroll = s2;
                    }
                }
                // Rolagem pela direção preferida.
                let delta = ctx.input(|i| i.smooth_scroll_delta);
                if delta != Vec2::ZERO {
                    self.scroll += match store.settings().scroll_direction {
                        ScrollDirection::Horizontal => Vec2::new(delta.x + delta.y, 0.0),
                        _ => delta,
                    };
                }
                let (t, scroll) =
                    ink_canvas::layout_page(canvas, page_size, self.zoom, self.scroll);
                self.transform = Some(t);
                self.scroll = scroll;
                self.canvas = Some(canvas);

                let response = ui.interact(
                    canvas,
                    ui.id().with("ink_canvas"),
                    egui::Sense::click_and_drag(),
                );
                ink_canvas::handle_input(
                    ctx,
                    &response,
                    &InputEnv {
                        canvas,
                        settings: store.settings(),
                    },
                    self,
                );

                // Ferramenta texto: clique cria ou edita um bloco.
                if self.active_tool == Tool::Text
                    && response.clicked()
                    && self.editing_text.is_none()
                {
                    let pos = ctx
                        .input(|i| i.pointer.interact_pos())
                        .unwrap_or(canvas.center());
                    text_click = Some(t.to_page(pos));
                }

                // Arquivos arrastados.
                dropped = ctx.input(|i| i.raw.dropped_files.clone());
                if !dropped.is_empty() {
                    dropped_pos = t.to_page(
                        ctx.input(|i| i.pointer.interact_pos())
                            .or_else(|| ctx.input(|i| i.pointer.hover_pos()))
                            .unwrap_or(canvas.center()),
                    );
                }
                if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                    ui.painter().rect_filled(
                        canvas.shrink(40.0),
                        12.0,
                        Color32::from_black_alpha(40),
                    );
                    ui.painter().text(
                        canvas.center(),
                        egui::Align2::CENTER_CENTER,
                        "Solte para inserir na página",
                        egui::FontId::proportional(16.0),
                        Color32::WHITE,
                    );
                }

                ui.set_clip_rect(canvas);
                let painter = ui.painter().clone();
                let note_id = self.note_id;
                let resolve = |rel: &str| store.resolve_media(note_id, rel);
                ink_canvas::paint_page(ctx, &painter, self, store.settings(), media, &resolve);

                // Dica em páginas infinitas.
                let p = &self.doc.pages[page_index];
                if p.layout.is_infinite() {
                    let bottom = t.to_screen(egui::pos2(0.0, p.effective_height()));
                    let pos = egui::pos2(canvas.center().x, bottom.y + 14.0);
                    if pos.y < canvas.bottom() - 10.0 {
                        painter.text(
                            pos,
                            egui::Align2::CENTER_CENTER,
                            "Rolagem infinita",
                            egui::FontId::proportional(12.0),
                            ui.visuals().weak_text_color(),
                        );
                    }
                }
            });

        if let Some(p) = text_click {
            if let Some(idx) = self.text_block_at(p) {
                self.start_editing(idx);
            } else {
                self.create_text_at(p);
            }
        }
        if !dropped.is_empty() {
            self.handle_dropped(store, media, dropped, dropped_pos);
        }
        if let Some(kind) = pending_insert.take() {
            let pos = egui::pos2(40.0, 40.0);
            self.insert_media(store, media, kind, pos);
        }
    }

    fn show_text_area(&mut self, ctx: &egui::Context) {
        let Some(index) = self.editing_text else {
            return;
        };
        let Some(t) = self.transform else { return };
        let Some(Element {
            id: element_id,
            kind: ElemKind::Text(b),
            ..
        }) = self
            .doc
            .pages
            .get(self.page_index())
            .and_then(|p| p.elements.get(index))
        else {
            self.editing_text = None;
            return;
        };
        let (x, y, width, font_size) = (b.x, b.y, b.width, b.font_size);
        let pos = t.to_screen(egui::pos2(x, y)) - egui::vec2(4.0, 4.0);
        let accent = theme::accent(ctx.theme());
        let mut commit = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::new(("text_edit", element_id)))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0_f32, accent))
                    .inner_margin(4.0)
                    .show(ui, |ui| {
                        let te = ui.add(
                            egui::TextEdit::multiline(&mut self.text_draft)
                                .desired_width(width * t.zoom)
                                .font(egui::FontId::proportional(font_size * t.zoom))
                                .frame(false),
                        );
                        if self.text_focus_requested {
                            self.text_focus_requested = false;
                            ctx.memory_mut(|m| m.request_focus(te.id));
                        }
                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let ctrl_enter = ui.input(|i| {
                            i.key_pressed(egui::Key::Enter)
                                && (i.modifiers.ctrl || i.modifiers.command)
                        });
                        if te.has_focus() && (esc || ctrl_enter) {
                            if esc {
                                cancel = true;
                            } else {
                                commit = true;
                            }
                        } else if te.lost_focus() && !self.text_focus_requested {
                            commit = true;
                        }
                    });
            });
        if commit {
            let draft = std::mem::take(&mut self.text_draft);
            self.apply_text_draft(draft);
        }
        if cancel {
            if self.text_new {
                // Bloco recém-criado e vazio: remove.
                let draft = std::mem::take(&mut self.text_draft);
                self.apply_text_draft(draft);
            } else {
                self.editing_text = None;
                self.text_draft.clear();
            }
        }
    }

    // -- controles de zoom ----------------------------------------------------------------------

    fn show_zoom_controls(&mut self, ctx: &egui::Context) {
        let (mut zoom_out, mut zoom_in, mut fit) = (false, false, false);
        let pct = format!("{:.0}%", self.zoom * 100.0);
        egui::Area::new(egui::Id::new("zoom_controls"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -12.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_max_width(220.0);
                    ui.horizontal(|ui| {
                        zoom_out = ui
                            .small_button("−")
                            .on_hover_text("Diminuir zoom")
                            .clicked();
                        ui.label(pct);
                        zoom_in = ui
                            .small_button("+")
                            .on_hover_text("Aumentar zoom")
                            .clicked();
                        fit = ui
                            .small_button("Ajustar")
                            .on_hover_text("Ajustar à tela")
                            .clicked();
                    });
                });
            });
        if zoom_in {
            self.zoom = (self.zoom * 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        if zoom_out {
            self.zoom = (self.zoom / 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        if fit {
            self.zoom = self.fit_zoom_value();
        }
    }

    // -- diálogos ------------------------------------------------------------------------------

    fn show_dialogs(&mut self, ctx: &egui::Context, store: &mut Store) {
        if let Some(d) = &mut self.export_dialog {
            match d.show(ctx) {
                DialogResult::Confirmed((path, kind)) => {
                    self.export_dialog = None;
                    self.run_export(path, kind);
                }
                DialogResult::Cancelled => self.export_dialog = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.template_dialog {
            match d.show(ctx) {
                DialogResult::Confirmed((bg, all)) => {
                    self.template_dialog = None;
                    self.apply_template(bg, all);
                }
                DialogResult::Cancelled => self.template_dialog = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.pen_name_dialog {
            match d.show(ctx) {
                DialogResult::Confirmed(name) => {
                    self.pen_name_dialog = None;
                    self.pen.name = name;
                    let preset = self.pen.clone();
                    let s = store.settings_mut();
                    s.add_favorite_pen(preset.clone());
                    s.last_pen = preset;
                    self.save_settings(store);
                }
                DialogResult::Cancelled => self.pen_name_dialog = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.tags_dialog {
            match d.show(ctx) {
                DialogResult::Confirmed(tags) => {
                    self.tags_dialog = None;
                    match store.set_tags(self.note_id, tags.clone()) {
                        Ok(()) => self.tags = tags,
                        Err(e) => self.messages.push(EditorMessage::Toast(e.to_string())),
                    }
                }
                DialogResult::Cancelled => self.tags_dialog = None,
                DialogResult::Open => {}
            }
        }
        if let Some(d) = &mut self.confirm_trash {
            match d.show(ctx) {
                DialogResult::Confirmed(()) => {
                    self.confirm_trash = None;
                    if self.dirty {
                        self.save_now(store, false);
                    }
                    match store.trash_note(self.note_id) {
                        Ok(()) => {
                            self.dirty = false;
                            self.messages.push(EditorMessage::Close);
                        }
                        Err(e) => self.messages.push(EditorMessage::Toast(e.to_string())),
                    }
                }
                DialogResult::Cancelled => self.confirm_trash = None,
                DialogResult::Open => {}
            }
        }
    }

    fn run_export(&mut self, path: PathBuf, kind: ExportKind) {
        let title = self.title.clone();
        let result = match kind {
            ExportKind::PngPage(p) => {
                export::export_page_png(&self.doc, p, export::EXPORT_SCALE, &path)
            }
            ExportKind::Pdf => {
                export::export_document_pdf(&self.doc, export::EXPORT_SCALE, &path, &title)
            }
            ExportKind::Txt => export::export_text(&self.doc, &path),
        };
        match result {
            Ok(n) => self.messages.push(EditorMessage::Toast(format!(
                "Exportado: {} ({n} bytes)",
                path.display()
            ))),
            Err(e) => self
                .messages
                .push(EditorMessage::Toast(format!("Falha ao exportar: {e}"))),
        }
    }
}

/// Paleta de 24 cores + seletor personalizado + recentes. Devolve true se mudou.
fn color_palette(ui: &mut egui::Ui, color: &mut u32, recents: &[u32]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for c in theme::PEN_COLORS {
            if swatch(ui, c, *color == c, 18.0).clicked() {
                *color = c;
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Personalizada");
        let mut rgb = {
            let (r, g, b) = notes_core::model::rgb(*color);
            [r, g, b]
        };
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            *color = notes_core::model::pack_rgb(rgb[0], rgb[1], rgb[2]);
            changed = true;
        }
    });
    if !recents.is_empty() {
        ui.label("Recentes");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for c in recents {
                if swatch(ui, *c, *color == *c, 14.0).clicked() {
                    *color = *c;
                    changed = true;
                }
            }
        });
    }
    changed
}

/// Quadradinho de cor.
fn swatch(ui: &mut egui::Ui, c: u32, selected: bool, size: f32) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let accent = theme::accent(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ui.add(
        egui::Button::new("")
            .fill(theme::color32(c))
            .stroke(egui::Stroke::new(
                2.0_f32,
                if selected {
                    accent
                } else {
                    Color32::TRANSPARENT
                },
            ))
            .min_size(egui::vec2(size, size)),
    )
    .on_hover_text(format!("#{:06X}", c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_labels_and_icons() {
        assert_eq!(Tool::ALL.len(), 6);
        assert_eq!(Tool::Pen.label(), "Caneta");
        assert_eq!(Tool::Audio.label(), "Áudio");
        assert!(Tool::ALL.iter().all(|t| !t.icon().is_empty()));
    }

    #[test]
    fn classify_by_extension() {
        assert_eq!(
            classify_media(Path::new("/x/a.PNG")),
            Some(MediaKind::Image("/x/a.PNG".into()))
        );
        assert_eq!(
            classify_media(Path::new("/x/b.mp3")),
            Some(MediaKind::Audio("/x/b.mp3".into()))
        );
        assert_eq!(classify_media(Path::new("/x/c.txt")), None);
        assert_eq!(classify_media(Path::new("/x/sem_ext")), None);
    }

    fn sample_note() -> NoteMeta {
        NoteMeta {
            id: Id::new(),
            title: String::new(),
            folder_id: None,
            created: 0,
            modified: 0,
            pinned: false,
            tags: Vec::new(),
            locked: false,
            trashed: None,
            cover: None,
        }
    }

    fn editor() -> Editor {
        Editor::new(&sample_note(), Document::default(), &AppSettings::default())
    }

    #[test]
    fn stroke_lifecycle_commits_history() {
        let mut ed = editor();
        ed.begin_stroke(egui::pos2(10.0, 10.0), 0.5, 1.0);
        ed.add_point(egui::pos2(30.0, 10.0), 0.5, 1.0);
        assert!(ed.pending.is_some());
        ed.finish_stroke(0);
        assert!(ed.pending.is_none());
        assert!(ed.dirty);
        assert_eq!(ed.page().elements.len(), 1);
        assert!(ed.history.can_undo());
        // Segundo traço entra no mesmo grupo.
        ed.begin_stroke(egui::pos2(10.0, 50.0), 0.5, 1.0);
        ed.finish_stroke(0);
        assert_eq!(ed.page().elements.len(), 1);
        assert!(matches!(ed.page().elements[0].kind, ElemKind::Ink(ref g) if g.strokes.len() == 2));
        ed.undo();
        assert_eq!(ed.page().elements.len(), 1);
        ed.undo();
        assert!(ed.page().elements.is_empty());
        ed.redo();
        assert_eq!(ed.page().elements.len(), 1);
    }

    #[test]
    fn pages_and_template() {
        let mut ed = editor();
        assert_eq!(ed.doc.pages.len(), 1);
        ed.add_page(
            PageLayout::a4_landscape(),
            notes_core::model::PageBackground::default(),
        );
        assert_eq!(ed.page, 1);
        assert_eq!(ed.doc.pages.len(), 2);
        let bg = notes_core::model::PageBackground {
            style: notes_core::model::BgStyle::Grid,
            color: 0xFF_FF_FF,
        };
        ed.apply_template(bg, true);
        assert!(ed.doc.pages.iter().all(|p| p.background == bg));
        ed.goto_page(0);
        assert_eq!(ed.page, 0);
        ed.goto_page(9);
        assert_eq!(ed.page, 0);
    }

    #[test]
    fn text_block_creation_is_clamped() {
        let mut ed = editor();
        ed.create_text_at(egui::pos2(5000.0, -50.0));
        assert_eq!(ed.editing_text, Some(0));
        assert!(ed.text_new);
        let ElemKind::Text(b) = &ed.page().elements[0].kind else {
            panic!("esperava texto")
        };
        assert!(b.x >= 20.0 && b.x + b.width <= 595.0 - 20.0 + 0.01);
        assert!(b.y >= 10.0);
        // Texto vazio e novo: o bloco é removido ao confirmar.
        ed.text_draft.clear();
        let draft = std::mem::take(&mut ed.text_draft);
        ed.apply_text_draft(draft);
        assert!(ed.page().elements.is_empty());
        // Texto com conteúdo permanece.
        ed.create_text_at(egui::pos2(40.0, 40.0));
        ed.text_draft = "olá".into();
        let draft = std::mem::take(&mut ed.text_draft);
        ed.apply_text_draft(draft);
        let ElemKind::Text(b) = &ed.page().elements[0].kind else {
            panic!("esperava texto")
        };
        assert_eq!(b.text, "olá");
    }
}
