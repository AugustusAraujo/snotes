//! Diálogos modais (`egui::Window` com "Cancelar"/"OK").
//!
//! Todos seguem o mesmo contrato: [`Dialog::show`] devolve [`DialogResult`], que é
//! `Open` enquanto o usuário ainda está preenchendo, `Confirmed` ao pressionar OK ou
//! Enter e `Cancelled` ao pressionar Esc, fechar a janela ou clicar em "Cancelar".

use eframe::egui::{self, Align2};
use notes_core::model::{Id, PageBackground};
use notes_core::store::Store;

use crate::theme;

/// Resultado de um frame de diálogo.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogResult<T> {
    /// Continua aberto.
    Open,
    /// Confirmado (OK ou Enter).
    Confirmed(T),
    /// Cancelado (Esc, fechar ou "Cancelar").
    Cancelled,
}

pub trait Dialog {
    type Out;

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<Self::Out>;
}

/// Janela centralizada padrão dos diálogos.
fn window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(380.0)
}

/// Enter pressionado neste frame com nenhum campo com foco (ou logo após um
/// `TextEdit` de linha única perder o foco por causa do Enter).
fn enter_pressed(ui: &egui::Ui, field: &egui::Response) -> bool {
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    if !enter {
        return false;
    }
    let nothing_focused = ui.memory(|m| m.focused().is_none());
    field.lost_focus() || nothing_focused
}

/// Pede foco para `field` se nada mais estiver com foco (primeiro frame).
fn focus_initial(ctx: &egui::Context, ui: &egui::Ui, field: &egui::Response) {
    if ui.memory(|m| m.focused().is_none()) {
        ctx.memory_mut(|m| m.request_focus(field.id));
    }
}

/// Botões "OK" / "Cancelar" alinhados à direita. Devolve `(ok, cancelar)`.
fn ok_cancel(ui: &mut egui::Ui, ok_label: &str, ok_enabled: bool) -> (bool, bool) {
    ui.add_space(8.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let ok = ui
            .add_enabled(ok_enabled, egui::Button::new(ok_label))
            .clicked();
        let cancel = ui.button("Cancelar").clicked();
        (ok, cancel)
    })
    .inner
}

/// Combina os sinais do frame em um [`DialogResult`].
fn finish<T>(open: &mut bool, confirmed: Option<T>, cancelled: bool) -> DialogResult<T> {
    if let Some(v) = confirmed {
        *open = false;
        DialogResult::Confirmed(v)
    } else if cancelled || !*open {
        *open = false;
        DialogResult::Cancelled
    } else {
        DialogResult::Open
    }
}

// ---------------------------------------------------------------------------
// Pasta
// ---------------------------------------------------------------------------

/// Resultado do diálogo de pasta: `id == None` cria, senão renomea e recolore.
#[derive(Debug, Clone)]
pub struct FolderResult {
    pub id: Option<Id>,
    pub parent: Option<Id>,
    pub name: String,
    pub color: u32,
}

#[derive(Debug, Clone)]
pub struct FolderDialog {
    pub open: bool,
    pub title: &'static str,
    /// Pasta sendo renomeada (None = nova).
    pub id: Option<Id>,
    pub parent: Option<Id>,
    pub name: String,
    pub color: u32,
}

impl FolderDialog {
    pub fn new_folder(parent: Option<Id>) -> Self {
        Self {
            open: true,
            title: "Nova pasta",
            id: None,
            parent,
            name: String::new(),
            color: theme::FOLDER_COLORS[6],
        }
    }

    pub fn rename(id: Id, parent: Option<Id>, name: &str, color: u32) -> Self {
        Self {
            open: true,
            title: "Renomear pasta",
            id: Some(id),
            parent,
            name: name.to_string(),
            color,
        }
    }

    fn result(&self) -> FolderResult {
        FolderResult {
            id: self.id,
            parent: self.parent,
            name: self.name.trim().to_string(),
            color: self.color,
        }
    }
}

impl Dialog for FolderDialog {
    type Out = FolderResult;

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<FolderResult> {
        let mut ok = false;
        let mut cancelled = false;
        window(self.title).open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label("Nome");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Nome da pasta")
                    .desired_width(f32::INFINITY),
            );
            focus_initial(ctx, ui, &field);
            ui.add_space(6.0);
            ui.label("Cor");
            color_swatch_grid(ui, &theme::FOLDER_COLORS, &mut self.color);
            let valid = !self.name.trim().is_empty();
            let (o, c) = ok_cancel(ui, "OK", valid);
            ok = o || (valid && enter_pressed(ui, &field));
            cancelled = c;
        });
        let confirmed = ok.then(|| self.result());
        finish(&mut self.open, confirmed, cancelled)
    }
}

/// Grade de cores (quadradinhos). Usada por pastas e por outros diálogos.
pub fn color_swatch_grid(ui: &mut egui::Ui, colors: &[u32], selected: &mut u32) {
    let dark = ui.visuals().dark_mode;
    let accent = theme::accent(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let transparent = egui::Color32::TRANSPARENT;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for c in colors {
            let is_sel = *c == *selected;
            let stroke = egui::Stroke::new(2.0_f32, if is_sel { accent } else { transparent });
            let btn = ui.add(
                egui::Button::new("")
                    .fill(theme::color32(*c))
                    .stroke(stroke)
                    .min_size(egui::vec2(22.0, 22.0)),
            );
            if btn.clicked() {
                *selected = *c;
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Mover
// ---------------------------------------------------------------------------

/// Mover notas ou pasta para outra pasta. `None` = "Sem pasta" (raiz).
#[derive(Debug, Clone)]
pub struct MoveDialog {
    pub open: bool,
    pub title: &'static str,
    pub notes: Vec<Id>,
    /// Pasta sendo movida (None quando são notas).
    pub folder: Option<Id>,
    /// Pastas que não podem ser destino (a própria e as subpastas).
    pub excluded: Vec<Id>,
    pub selected: Option<Id>,
}

impl MoveDialog {
    pub fn for_notes(notes: Vec<Id>) -> Self {
        let title = if notes.len() == 1 {
            "Mover nota"
        } else {
            "Mover notas"
        };
        Self {
            open: true,
            title,
            notes,
            folder: None,
            excluded: Vec::new(),
            selected: None,
        }
    }

    pub fn for_folder(id: Id, subtree: Vec<Id>) -> Self {
        Self {
            open: true,
            title: "Mover pasta",
            notes: Vec::new(),
            folder: Some(id),
            excluded: subtree,
            selected: None,
        }
    }
}

impl MoveDialog {
    /// Precisa do `Store` para listar as pastas. Devolve o destino (`None` = sem pasta).
    pub fn show(&mut self, ctx: &egui::Context, store: &Store) -> DialogResult<Option<Id>> {
        let folders: Vec<(Id, Option<Id>, String, u32)> = store
            .library()
            .folders
            .iter()
            .map(|f| (f.id, f.parent, f.name.clone(), f.color))
            .collect();
        let mut confirmed: Option<Option<Id>> = None;
        let mut cancelled = false;
        window(self.title).open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.set_min_height(120.0);
            let excluded = self.excluded.clone();
            let mut selected = self.selected;
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if ui
                        .selectable_label(selected.is_none(), "Sem pasta")
                        .clicked()
                    {
                        selected = None;
                    }
                    for (id, parent, name, color) in &folders {
                        if excluded.contains(id) {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.add_space((folder_depth(store, *parent) * 14) as f32);
                            let c = ui.cursor().left_center() + egui::vec2(5.0, 0.0);
                            ui.painter().rect_filled(
                                egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                                2.0,
                                theme::folder_color(*color),
                            );
                            ui.add_space(12.0);
                            if ui.selectable_label(selected == Some(*id), name).clicked() {
                                selected = Some(*id);
                            }
                        });
                    }
                });
            self.selected = selected;
            let (ok, cancel) = ok_cancel(ui, "OK", true);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter))
                && ui.memory(|m| m.focused().is_none());
            if ok || enter {
                confirmed = Some(self.selected);
            }
            cancelled = cancel;
        });
        finish(&mut self.open, confirmed, cancelled)
    }
}

/// Profundidade de uma pasta na árvore (0 = raiz).
pub fn folder_depth(store: &Store, mut parent: Option<Id>) -> usize {
    let mut depth = 0;
    while let Some(p) = parent {
        depth += 1;
        match store.folder(p) {
            Some(f) => parent = f.parent,
            None => break,
        }
        if depth > 64 {
            break;
        }
    }
    depth
}

// ---------------------------------------------------------------------------
// Confirmar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ConfirmDialog {
    pub open: bool,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

impl ConfirmDialog {
    pub fn new(
        title: impl Into<String>,
        message: impl Into<String>,
        confirm_label: impl Into<String>,
    ) -> Self {
        Self {
            open: true,
            title: title.into(),
            message: message.into(),
            confirm_label: confirm_label.into(),
        }
    }
}

impl Dialog for ConfirmDialog {
    type Out = ();

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<()> {
        let mut confirmed = false;
        let mut cancelled = false;
        let (title, message, label) = (
            self.title.clone(),
            self.message.clone(),
            self.confirm_label.clone(),
        );
        window(&title).open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(&message);
            let (ok, cancel) = ok_cancel(ui, &label, true);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter))
                && ui.memory(|m| m.focused().is_none());
            confirmed = ok || enter;
            cancelled = cancel;
        });
        finish(&mut self.open, confirmed.then_some(()), cancelled)
    }
}

// ---------------------------------------------------------------------------
// Senha
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum PasswordMode {
    /// Definir (ou trocar) a senha do app.
    Set,
    /// Conferir a senha para desbloquear uma nota.
    Unlock(Id),
    /// Conferir a senha antes de removê-la.
    Remove,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PasswordResult {
    Set(String),
    Unlocked(Id),
    Removed,
}

#[derive(Debug, Clone)]
pub struct PasswordDialog {
    pub open: bool,
    pub mode: PasswordMode,
    pub password: String,
    pub confirm: String,
    pub error: Option<String>,
}

impl PasswordDialog {
    pub fn new(mode: PasswordMode) -> Self {
        Self {
            open: true,
            mode,
            password: String::new(),
            confirm: String::new(),
            error: None,
        }
    }
}

impl PasswordDialog {
    pub fn show(&mut self, ctx: &egui::Context, store: &Store) -> DialogResult<PasswordResult> {
        let title = match self.mode {
            PasswordMode::Set => "Definir senha",
            PasswordMode::Unlock(_) => "Nota bloqueada",
            PasswordMode::Remove => "Remover senha",
        };
        let needs_confirm = self.mode == PasswordMode::Set;
        let mut confirmed: Option<PasswordResult> = None;
        let mut cancelled = false;
        window(title).open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            match self.mode {
                PasswordMode::Set => {
                    ui.label("Escolha uma senha para proteger as notas bloqueadas.")
                }
                PasswordMode::Unlock(_) => ui.label("Digite a senha do app para abrir esta nota."),
                PasswordMode::Remove => ui.label("Digite a senha atual para removê-la."),
            };
            ui.add_space(6.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .hint_text("Senha")
                    .desired_width(f32::INFINITY),
            );
            focus_initial(ctx, ui, &field);
            if needs_confirm {
                ui.add(
                    egui::TextEdit::singleline(&mut self.confirm)
                        .password(true)
                        .hint_text("Confirmar senha")
                        .desired_width(f32::INFINITY),
                );
            }
            if let Some(err) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(0xC8, 0x3A, 0x3A), err);
            }
            ui.horizontal(|ui| {
                let ok = ui.button("OK").clicked();
                if ui.button("Cancelar").clicked() {
                    cancelled = true;
                }
                if ok || enter_pressed(ui, &field) {
                    match validate(&self.mode, &self.password, &self.confirm, store) {
                        Ok(r) => confirmed = Some(r),
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
        finish(&mut self.open, confirmed, cancelled)
    }
}

/// Valida as senhas digitadas. `Err` traz a mensagem a mostrar.
fn validate(
    mode: &PasswordMode,
    password: &str,
    confirm: &str,
    store: &Store,
) -> Result<PasswordResult, String> {
    let check = |ok: bool, good: PasswordResult| {
        if ok {
            Ok(good)
        } else {
            Err("Senha incorreta.".to_string())
        }
    };
    match mode {
        PasswordMode::Set => {
            if password.chars().count() < 4 {
                return Err("A senha precisa ter pelo menos 4 caracteres.".into());
            }
            if password != confirm {
                return Err("As senhas não coincidem.".into());
            }
            Ok(PasswordResult::Set(password.to_string()))
        }
        PasswordMode::Unlock(id) => store
            .check_password(password)
            .map_err(|e| e.to_string())
            .and_then(|ok| check(ok, PasswordResult::Unlocked(*id))),
        PasswordMode::Remove => store
            .check_password(password)
            .map_err(|e| e.to_string())
            .and_then(|ok| check(ok, PasswordResult::Removed)),
    }
}

// ---------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TagsDialog {
    pub open: bool,
    pub note: Id,
    pub tags: Vec<String>,
    pub input: String,
}

impl TagsDialog {
    pub fn new(note: Id, tags: Vec<String>) -> Self {
        Self {
            open: true,
            note,
            tags,
            input: String::new(),
        }
    }
}

/// Adiciona `input` a `tags` (sem duplicar, ignorando maiúsculas). Devolve true se adicionou.
pub fn add_tag(tags: &mut Vec<String>, input: &str) -> bool {
    let t = input.trim().to_string();
    if t.is_empty() || tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
        return false;
    }
    tags.push(t);
    true
}

impl Dialog for TagsDialog {
    type Out = Vec<String>;

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<Vec<String>> {
        let mut confirmed = false;
        let mut cancelled = false;
        window("Tags").open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label("Tags da nota");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.input)
                    .hint_text("Nova tag (Enter para adicionar)")
                    .desired_width(f32::INFINITY),
            );
            focus_initial(ctx, ui, &field);
            let enter_in_field = field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let add = ui.button("Adicionar").clicked() || enter_in_field;
            if add {
                add_tag(&mut self.tags, &self.input);
                self.input.clear();
                ctx.memory_mut(|m| m.request_focus(field.id));
            }
            ui.add_space(6.0);
            if self.tags.is_empty() {
                ui.label("Nenhuma tag.");
            }
            let mut remove: Option<usize> = None;
            let tags = self.tags.clone();
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, t) in tags.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(t);
                            if ui.small_button("x").on_hover_text("Remover").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            if let Some(i) = remove {
                if i < self.tags.len() {
                    self.tags.remove(i);
                }
            }
            let (ok, cancel) = ok_cancel(ui, "OK", true);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter))
                && ui.memory(|m| m.focused().is_none());
            confirmed = ok || enter;
            cancelled = cancel;
        });
        let confirmed = confirmed.then(|| self.tags.clone());
        finish(&mut self.open, confirmed, cancelled)
    }
}

// ---------------------------------------------------------------------------
// Exportar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// PNG de uma página (índice).
    PngPage(usize),
    Pdf,
    Txt,
}

impl ExportKind {
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::PngPage(_) => "PNG (página atual)",
            ExportKind::Pdf => "PDF (todas as páginas)",
            ExportKind::Txt => "TXT (texto)",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::PngPage(_) => "png",
            ExportKind::Pdf => "pdf",
            ExportKind::Txt => "txt",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportDialog {
    pub open: bool,
    /// Título da nota (base do nome de arquivo sugerido).
    pub note_title: String,
    pub path: String,
    pub kind: ExportKind,
    pub kinds: Vec<ExportKind>,
    /// Índice da página atual e total de páginas (para os rótulos).
    pub page: usize,
    pub total: usize,
}

impl ExportDialog {
    /// `page` é o índice da página atual; `total` o número de páginas.
    pub fn new(note_title: &str, page: usize, total: usize) -> Self {
        let mut d = Self {
            open: true,
            note_title: note_title.trim().to_string(),
            path: String::new(),
            kind: ExportKind::Pdf,
            kinds: vec![ExportKind::PngPage(page), ExportKind::Pdf, ExportKind::Txt],
            page,
            total,
        };
        d.path = d.suggested_path();
        d
    }

    fn file_stem(&self) -> String {
        let name: String = self
            .note_title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = name.trim().replace(' ', "_");
        if name.is_empty() {
            "nota".to_string()
        } else {
            name
        }
    }

    /// Caminho sugerido em `dirs::document_dir()` com a extensão do formato atual.
    /// Sem Documents (Android), usa `<data_root>/export/`.
    pub fn suggested_path(&self) -> String {
        let dir = dirs::document_dir()
            .or_else(crate::export_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        dir.join(format!("{}.{}", self.file_stem(), self.kind.extension()))
            .display()
            .to_string()
    }
}

impl Dialog for ExportDialog {
    type Out = (std::path::PathBuf, ExportKind);

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<(std::path::PathBuf, ExportKind)> {
        let kinds = self.kinds.clone();
        let mut confirmed: Option<(std::path::PathBuf, ExportKind)> = None;
        let mut cancelled = false;
        let mut kind_changed = false;
        window("Exportar").open(&mut self.open).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label("Formato");
            for k in kinds {
                let label = match k {
                    ExportKind::PngPage(_) => {
                        format!("PNG (página atual, {} de {})", self.page + 1, self.total)
                    }
                    other => other.label().to_string(),
                };
                if ui.radio_value(&mut self.kind, k, label).changed() {
                    kind_changed = true;
                }
            }
            ui.add_space(6.0);
            ui.label("Salvar em");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .hint_text("Caminho do arquivo")
                    .desired_width(f32::INFINITY),
            );
            focus_initial(ctx, ui, &field);
            let valid = !self.path.trim().is_empty();
            let (ok, cancel) = ok_cancel(ui, "Exportar", valid);
            if (ok || enter_pressed(ui, &field)) && valid {
                confirmed = Some((std::path::PathBuf::from(self.path.trim()), self.kind));
            }
            cancelled = cancel;
        });
        if kind_changed {
            self.path = self.suggested_path();
        }
        finish(&mut self.open, confirmed, cancelled)
    }
}

// ---------------------------------------------------------------------------
// Modelo de página
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PageTemplateDialog {
    pub open: bool,
    pub selected: PageBackground,
    pub apply_all: bool,
}

impl PageTemplateDialog {
    pub fn new(current: PageBackground) -> Self {
        Self {
            open: true,
            selected: current,
            apply_all: false,
        }
    }
}

impl Dialog for PageTemplateDialog {
    type Out = (PageBackground, bool);

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<(PageBackground, bool)> {
        let presets = notes_core::settings::AppSettings::background_presets();
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new("Modelo de página")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(480.0)
            .open(&mut self.open)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for row in presets.chunks(5) {
                            ui.horizontal(|ui| {
                                for p in row {
                                    template_swatch(ui, *p, &mut self.selected);
                                }
                            });
                        }
                    });
                ui.add_space(6.0);
                ui.checkbox(&mut self.apply_all, "Aplicar a todas as páginas");
                let (ok, cancel) = ok_cancel(ui, "Aplicar", true);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && ui.memory(|m| m.focused().is_none());
                confirmed = ok || enter;
                cancelled = cancel;
            });
        let confirmed = confirmed.then_some((self.selected, self.apply_all));
        finish(&mut self.open, confirmed, cancelled)
    }
}

/// Miniatura de um fundo de página clicável.
fn template_swatch(ui: &mut egui::Ui, preset: PageBackground, selected: &mut PageBackground) {
    let size = egui::vec2(64.0, 84.0);
    let (resp, painter) = ui.allocate_painter(size, egui::Sense::click());
    let rect = resp.rect.shrink2(egui::vec2(4.0, 2.0));
    let is_sel = *selected == preset;
    let dark = ui.visuals().dark_mode;
    let accent = theme::accent(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
    painter.rect_filled(rect, 4.0, theme::color32(preset.color));
    let stroke = if is_sel {
        egui::Stroke::new(2.0_f32, accent)
    } else {
        egui::Stroke::new(1.0_f32, border)
    };
    painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
    // Padrão.
    let color = theme::pattern_color(preset.color);
    let step = 14.0;
    use notes_core::model::BgStyle;
    let inner = rect.shrink(4.0);
    let thin = egui::Stroke::new(0.8_f32, color);
    match preset.style {
        BgStyle::Blank => {}
        BgStyle::Lined | BgStyle::Grid => {
            let mut y = inner.top() + step;
            while y < inner.bottom() {
                painter.line_segment(
                    [egui::pos2(inner.left(), y), egui::pos2(inner.right(), y)],
                    thin,
                );
                y += step;
            }
            if preset.style == BgStyle::Grid {
                let mut x = inner.left() + step;
                while x < inner.right() {
                    painter.line_segment(
                        [egui::pos2(x, inner.top()), egui::pos2(x, inner.bottom())],
                        thin,
                    );
                    x += step;
                }
            }
        }
        BgStyle::Dotted => {
            let mut y = inner.top() + step;
            while y < inner.bottom() {
                let mut x = inner.left() + step;
                while x < inner.right() {
                    painter.circle_filled(egui::pos2(x, y), 1.0, color);
                    x += step;
                }
                y += step;
            }
        }
    }
    if resp.on_hover_text(preset.style.label()).clicked() {
        *selected = preset;
    }
}

// ---------------------------------------------------------------------------
// Nome da caneta
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PenNameDialog {
    pub open: bool,
    pub name: String,
}

impl PenNameDialog {
    pub fn new(name: &str) -> Self {
        Self {
            open: true,
            name: name.to_string(),
        }
    }
}

impl Dialog for PenNameDialog {
    type Out = String;

    fn show(&mut self, ctx: &egui::Context) -> DialogResult<String> {
        let mut ok = false;
        let mut cancelled = false;
        window("Salvar caneta")
            .open(&mut self.open)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label("Nome da caneta favorita");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text("Ex.: Caneta azul fina")
                        .desired_width(f32::INFINITY),
                );
                focus_initial(ctx, ui, &field);
                let valid = !self.name.trim().is_empty();
                let (o, c) = ok_cancel(ui, "Salvar", valid);
                ok = o || (valid && enter_pressed(ui, &field));
                cancelled = c;
            });
        let confirmed = ok.then(|| self.name.trim().to_string());
        finish(&mut self.open, confirmed, cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_states() {
        let mut open = true;
        assert_eq!(
            finish::<u8>(&mut open, Some(1), false),
            DialogResult::Confirmed(1)
        );
        assert!(!open);
        let mut open = true;
        assert_eq!(finish::<u8>(&mut open, None, true), DialogResult::Cancelled);
        let mut open = true;
        assert_eq!(finish::<u8>(&mut open, None, false), DialogResult::Open);
        assert!(open);
    }

    #[test]
    fn export_kinds_and_suggested_path() {
        assert_eq!(ExportKind::PngPage(0).extension(), "png");
        assert_eq!(ExportKind::Pdf.label(), "PDF (todas as páginas)");
        let d = ExportDialog::new("Minha nota: teste", 0, 2);
        assert!(d.path.ends_with(".pdf"));
        assert!(d.path.contains("Minha_nota__teste") || d.path.contains("Minha_nota"));
    }

    #[test]
    fn password_validation() {
        let dir = std::env::temp_dir().join(format!("sn-dialog-test-{}", Id::new()));
        let store = Store::open(dir.clone()).expect("store");
        let mut d = PasswordDialog::new(PasswordMode::Set);
        d.password = "abc".into();
        d.confirm = "abc".into();
        assert!(validate(&d.mode, &d.password, &d.confirm, &store).is_err());
        d.password = "abcd".into();
        d.confirm = "dcba".into();
        assert!(validate(&d.mode, &d.password, &d.confirm, &store).is_err());
        d.confirm = "abcd".into();
        assert!(matches!(
            validate(&d.mode, &d.password, &d.confirm, &store),
            Ok(PasswordResult::Set(_))
        ));
        // Sem senha definida, não há como conferir.
        let u = PasswordDialog::new(PasswordMode::Remove);
        assert!(validate(&u.mode, "x", "", &store).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tags_dialog_dedups() {
        let mut tags = vec!["a".to_string()];
        assert!(!add_tag(&mut tags, " A "));
        assert_eq!(tags, vec!["a".to_string()]);
        assert!(add_tag(&mut tags, "b"));
        assert_eq!(tags, vec!["a".to_string(), "b".to_string()]);
        assert!(!add_tag(&mut tags, "   "));
    }
}
