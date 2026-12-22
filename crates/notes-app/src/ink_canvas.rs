//! Tinta: transformação tela↔página (pura, testável), suavização de traço, borracha,
//! seleção, processamento da entrada do canvas (egui `Touch` com pressão, mouse como
//! reserva) e pintura da página.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Event, Pos2, Rect, TouchId, TouchPhase, Vec2};
use egui::Stroke as EStroke;

use notes_core::model::{Bounds, ElemKind, Id, InkPoint, Page, Stroke};
use notes_core::raster::GRID_SPACING;
use notes_core::settings::AppSettings;

use crate::editor::{Editor, Tool};
use crate::media::MediaCache;
use crate::theme;

/// Distância mínima (em pontos de página) entre pontos consecutivos de um traço.
pub const MIN_POINT_DIST: f32 = 0.5;

/// Transformação afim entre coordenadas de página (pontos) e de tela (pixels):
/// `tela = origem + (página - rolagem) * zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub origin: Pos2,
    pub zoom: f32,
    pub scroll: Vec2,
}

impl Transform {
    pub fn to_screen(self, p: Pos2) -> Pos2 {
        self.origin + (p.to_vec2() - self.scroll) * self.zoom
    }

    pub fn to_page(self, s: Pos2) -> Pos2 {
        ((s - self.origin) / self.zoom + self.scroll).to_pos2()
    }

    /// Retângulo de página → retângulo de tela.
    pub fn rect_to_screen(&self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Rect {
        Rect::from_min_max(
            self.to_screen(egui::pos2(min_x, min_y)),
            self.to_screen(egui::pos2(max_x, max_y)),
        )
    }
}

/// Cria a transformação a partir da origem da página, zoom e rolagem.
pub fn canvas_transform(page_origin: Pos2, zoom: f32, scroll: Vec2) -> Transform {
    Transform {
        origin: page_origin,
        zoom: zoom.max(0.01),
        scroll,
    }
}

/// Posiciona a página dentro do canvas: centralizada quando cabe, senão deslocada
/// pela rolagem. Devolve a transformação e a rolagem já limitada aos limites da página.
pub fn layout_page(canvas: Rect, page_size: Vec2, zoom: f32, scroll: Vec2) -> (Transform, Vec2) {
    let zoom = zoom.max(0.01);
    let scroll = clamp_scroll(scroll, page_size, canvas.size(), zoom);
    let screen_size = page_size * zoom;
    let origin = egui::pos2(
        if screen_size.x <= canvas.width() {
            canvas.left() + (canvas.width() - screen_size.x) / 2.0
        } else {
            canvas.left() - scroll.x
        },
        if screen_size.y <= canvas.height() {
            canvas.top() + (canvas.height() - screen_size.y) / 2.0
        } else {
            canvas.top() - scroll.y
        },
    );
    (canvas_transform(origin, zoom, scroll), scroll)
}

/// Limita a rolagem para a página nunca escapar do canvas (0 quando a página cabe).
pub fn clamp_scroll(scroll: Vec2, page_size: Vec2, canvas_size: Vec2, zoom: f32) -> Vec2 {
    let max = (page_size * zoom - canvas_size).max(Vec2::ZERO);
    Vec2::new(scroll.x.clamp(0.0, max.x), scroll.y.clamp(0.0, max.y))
}

/// Zoom mantendo o ponto de página sob `anchor` (posição de tela) fixo.
/// Devolve a nova transformação e a nova rolagem (já limitada). Só preserva o ponto
/// quando a página é maior que o canvas (senão ela é centralizada e a rolagem é 0).
pub fn zoom_at(
    canvas: Rect,
    page_size: Vec2,
    current: Transform,
    new_zoom: f32,
    anchor: Pos2,
) -> (Transform, Vec2) {
    let new_zoom = new_zoom.max(0.01);
    let page_point = current.to_page(anchor);
    // Com `origin = left - scroll` (página maior que o canvas), `to_page` vira
    // `(s - left) / z + scroll * (1 + 1 / z)`; isolando `scroll` a partir do ponto de
    // página que deve ficar sob `anchor`: `scroll = (page - (s - left) / z) / (1 + 1 / z)`.
    let solve =
        |page: f32, left: f32, s: f32| (page - (s - left) / new_zoom) / (1.0 + 1.0 / new_zoom);
    let new_scroll = Vec2::new(
        solve(page_point.x, canvas.left(), anchor.x),
        solve(page_point.y, canvas.top(), anchor.y),
    );
    layout_page(canvas, page_size, new_zoom, new_scroll)
}

/// Zoom que faz a página caber inteira no canvas (com margem).
pub fn fit_zoom(canvas: Rect, page_size: Vec2, margin: f32) -> f32 {
    let avail = (canvas.size() - Vec2::splat(margin * 2.0)).max(Vec2::splat(1.0));
    (avail.x / page_size.x.max(1.0))
        .min(avail.y / page_size.y.max(1.0))
        .clamp(0.25, 4.0)
}

/// Suavização: só adiciona o ponto se estiver longe do anterior (> 0,5 pt / zoom).
/// O primeiro ponto é sempre adicionado.
pub fn should_add_point(points: &[InkPoint], x: f32, y: f32, zoom: f32) -> bool {
    match points.last() {
        None => true,
        Some(last) => {
            let min = MIN_POINT_DIST / zoom.max(0.01);
            ((last.x - x).powi(2) + (last.y - y).powi(2)).sqrt() > min
        }
    }
}

/// Adiciona um ponto com suavização. Devolve true se o ponto foi adicionado.
pub fn push_point(stroke: &mut Stroke, x: f32, y: f32, pressure: f32, zoom: f32) -> bool {
    if !should_add_point(&stroke.points, x, y, zoom) {
        return false;
    }
    stroke.points.push(InkPoint::with_pressure(x, y, pressure));
    true
}

/// Borracha em (x, y) da página com raio `r` (pontos). Devolve true se algo mudou.
/// `stroke_mode` = apagar o traço inteiro; senão apaga por parte (`erase_circle`).
pub fn erase_at(page: &mut Page, x: f32, y: f32, r: f32, stroke_mode: bool) -> bool {
    let mut changed = false;
    for el in &mut page.elements {
        let ElemKind::Ink(group) = &mut el.kind else {
            continue;
        };
        if stroke_mode {
            let before = group.strokes.len();
            group.strokes.retain(|s| !s.hits_circle(x, y, r));
            changed |= group.strokes.len() != before;
        } else {
            let mut rebuilt: Vec<Stroke> = Vec::with_capacity(group.strokes.len());
            for s in &group.strokes {
                let parts = s.erase_circle(x, y, r);
                if parts.len() == 1 && &parts[0] == s {
                    rebuilt.push(s.clone());
                } else {
                    changed = true;
                    rebuilt.extend(parts.into_iter().filter(|p| !p.is_empty()));
                }
            }
            group.strokes = rebuilt;
        }
    }
    page.elements.retain(|e| match &e.kind {
        ElemKind::Ink(g) => !g.strokes.is_empty(),
        _ => true,
    });
    changed
}

/// Elementos cujos limites intersectam o retângulo (coordenadas de página).
pub fn select_in_rect(page: &Page, rect: Rect) -> Vec<Id> {
    let b = Bounds {
        min_x: rect.left(),
        min_y: rect.top(),
        max_x: rect.right(),
        max_y: rect.bottom(),
    };
    page.elements
        .iter()
        .filter(|e| match e.bounds() {
            Some(x) => {
                x.min_x <= b.max_x && x.max_x >= b.min_x && x.min_y <= b.max_y && x.max_y >= b.min_y
            }
            None => false,
        })
        .map(|e| e.id)
        .collect()
}

/// Move os elementos selecionados por `delta` (pontos). Devolve true se algo moveu.
pub fn move_elements(page: &mut Page, ids: &[Id], delta: Vec2) -> bool {
    let mut moved = false;
    for el in &mut page.elements {
        if !ids.contains(&el.id) {
            continue;
        }
        match &mut el.kind {
            ElemKind::Ink(g) => {
                for s in &mut g.strokes {
                    for p in &mut s.points {
                        p.x += delta.x;
                        p.y += delta.y;
                    }
                }
            }
            ElemKind::Text(t) => {
                t.x += delta.x;
                t.y += delta.y;
            }
            ElemKind::Image(i) => {
                i.x += delta.x;
                i.y += delta.y;
            }
            ElemKind::Audio(a) => {
                a.x += delta.x;
                a.y += delta.y;
            }
        }
        moved = true;
    }
    moved
}

/// Apaga os elementos com os ids dados. Devolve true se algo foi removido.
pub fn delete_elements(page: &mut Page, ids: &[Id]) -> bool {
    let before = page.elements.len();
    page.elements.retain(|e| !ids.contains(&e.id));
    page.elements.len() != before
}

// ---------------------------------------------------------------------------
// Entrada
// ---------------------------------------------------------------------------

/// Dados de entrada do canvas em um frame.
pub struct InputEnv<'a> {
    /// Área do canvas na tela.
    pub canvas: Rect,
    pub settings: &'a AppSettings,
}

type TouchEvent = (TouchId, TouchPhase, Pos2, Option<f32>);

/// Processa a entrada de caneta/borracha/seleção. Devolve `true` se o documento
/// mudou neste frame (a edição concluída já é confirmada no histórico).
///
/// Usa `ed.active_tool` (ferramenta selecionada, já com o override da caneta aplicado
/// pelo editor); `ed.tool` (persistente) não é alterado aqui.
pub fn handle_input(
    ctx: &egui::Context,
    response: &egui::Response,
    env: &InputEnv<'_>,
    ed: &mut Editor,
) -> bool {
    let page = ed.page;
    let Some(t) = ed.transform else { return false };
    let mut changed = false;

    let events: Vec<Event> = ctx.input(|i| i.events.clone());
    let touches: Vec<TouchEvent> = events
        .iter()
        .filter_map(|e| match e {
            Event::Touch {
                id,
                phase,
                pos,
                force,
                ..
            } => Some((*id, *phase, *pos, *force)),
            _ => None,
        })
        .collect();
    let had_touch = !touches.is_empty();
    let pointer_down = ctx.input(|i| i.pointer.primary_down());
    let interact_pos = ctx.input(|i| i.pointer.interact_pos());
    let press_origin = ctx.input(|i| i.pointer.press_origin());
    let primary_drag = response.dragged_by(egui::PointerButton::Primary);
    let in_canvas = |p: Pos2| env.canvas.contains(p);

    // A ferramenta efetiva pode mudar no meio de um gesto (caneta virada, botão solto):
    // encerra a interação da ferramenta que saiu para nada ficar "preso".
    changed |= finish_interrupted(ed, page);

    match ed.active_tool {
        Tool::Pen => {
            // Mouse só desenha se for permitido e não houver caneta em contato.
            let allow_mouse =
                env.settings.finger_drawing && !env.settings.spen_only && !ed.stylus.pen_contact();
            if had_touch || ed.pending_touch.is_some() {
                for (id, phase, pos, force) in &touches {
                    if *phase == TouchPhase::Start {
                        if in_canvas(*pos) && ed.pending.is_none() {
                            // "Somente S Pen": um toque que o backend identifica como
                            // dedo/palma não desenha.
                            let finger = env.settings.spen_only && ed.stylus.finger_touch();
                            if !finger {
                                ed.begin_stroke(
                                    t.to_page(*pos),
                                    force
                                        .or(ed.stylus.pressure)
                                        .unwrap_or(InkPoint::NEUTRAL_PRESSURE),
                                    t.zoom,
                                );
                                ed.pending_touch = Some(*id);
                            }
                        }
                    } else if ed.pending_touch == Some(*id) {
                        match phase {
                            TouchPhase::Move => ed.add_point(
                                t.to_page(*pos),
                                force.unwrap_or(InkPoint::NEUTRAL_PRESSURE),
                                t.zoom,
                            ),
                            TouchPhase::End | TouchPhase::Cancel => {
                                ed.finish_stroke(page);
                                ed.pending_touch = None;
                                changed = true;
                            }
                            TouchPhase::Start => {}
                        }
                    }
                }
            } else if allow_mouse {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(pos) = interact_pos {
                        ed.begin_stroke(t.to_page(pos), InkPoint::NEUTRAL_PRESSURE, t.zoom);
                        ed.mouse_drawing = true;
                    }
                } else if ed.mouse_drawing && primary_drag {
                    if let Some(pos) = interact_pos {
                        ed.add_point(t.to_page(pos), InkPoint::NEUTRAL_PRESSURE, t.zoom);
                    }
                }
                if ed.mouse_drawing && !pointer_down {
                    ed.finish_stroke(page);
                    ed.mouse_drawing = false;
                    changed = true;
                }
            }
        }
        Tool::Eraser => {
            ed.eraser_pos = ctx.pointer_hover_pos().filter(|p| in_canvas(*p));
            let r = env.settings.eraser_size * 0.5;
            let stroke_mode = env.settings.eraser_stroke_mode;
            let apply = |ed: &mut Editor, p: Pos2| {
                if erase_at(&mut ed.doc.pages[ed.page], p.x, p.y, r, stroke_mode) {
                    ed.eraser_active = true;
                }
            };
            if had_touch || ed.eraser_touch.is_some() {
                for (id, phase, pos, _) in &touches {
                    match phase {
                        TouchPhase::Start => {
                            if in_canvas(*pos) && ed.eraser_touch.is_none() {
                                ed.eraser_touch = Some(*id);
                                apply(ed, t.to_page(*pos));
                            }
                        }
                        TouchPhase::Move => {
                            if ed.eraser_touch == Some(*id) {
                                apply(ed, t.to_page(*pos));
                            }
                        }
                        TouchPhase::End | TouchPhase::Cancel => {
                            if ed.eraser_touch == Some(*id) {
                                ed.eraser_touch = None;
                                changed |= finish_erase(ed);
                            }
                        }
                    }
                }
            } else {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    ed.eraser_mouse = true;
                }
                if ed.eraser_mouse && primary_drag {
                    if let Some(pos) = interact_pos {
                        apply(ed, t.to_page(pos));
                    }
                }
                if ed.eraser_mouse && !pointer_down {
                    ed.eraser_mouse = false;
                    changed |= finish_erase(ed);
                }
            }
        }
        Tool::Select => {
            if response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(origin) = press_origin {
                    let p = t.to_page(origin);
                    if ed.selection.rect.is_some_and(|r| r.contains(p))
                        && !ed.selection.ids.is_empty()
                    {
                        ed.select_moving = true;
                        ed.select_last = p;
                    } else {
                        ed.select_moving = false;
                        ed.select_start = Some(p);
                        ed.selection.ids.clear();
                        ed.selection.rect = None;
                    }
                }
            }
            if primary_drag {
                if let Some(cur) = interact_pos {
                    let p = t.to_page(cur);
                    if ed.select_moving {
                        let delta = p - ed.select_last;
                        if delta != Vec2::ZERO {
                            let ids = ed.selection.ids.clone();
                            move_elements(&mut ed.doc.pages[page], &ids, delta);
                            ed.selection.rect = ed.selection.rect.map(|r| r.translate(delta));
                            ed.select_moved = true;
                        }
                        ed.select_last = p;
                    } else if let Some(start) = ed.select_start {
                        ed.selection.rect = Some(Rect::from_two_pos(start, p));
                    }
                }
            }
            if !pointer_down && (ed.select_moving || ed.select_start.is_some()) {
                changed |= finish_select(ed, page);
            }
        }
        Tool::Text | Tool::Image | Tool::Audio => {}
    }
    changed
}

/// Conclui a seleção por laço/movimento (soltou o ponteiro ou a ferramenta mudou).
/// Devolve true se o documento mudou.
fn finish_select(ed: &mut Editor, page: usize) -> bool {
    let mut changed = false;
    if ed.select_moving {
        if ed.select_moved {
            ed.mark_dirty();
            ed.history.push(ed.doc.clone());
            changed = true;
        }
    } else if let Some(r) = ed.selection.rect {
        ed.selection.ids = select_in_rect(&ed.doc.pages[page], r);
        if ed.selection.ids.is_empty() {
            ed.selection.rect = None;
        }
    }
    ed.select_moving = false;
    ed.select_moved = false;
    ed.select_start = None;
    changed
}

/// Encerra interações da ferramenta que deixou de ser a efetiva (override da caneta
/// trocado no meio do gesto). Devolve true se o documento mudou.
fn finish_interrupted(ed: &mut Editor, page: usize) -> bool {
    let mut changed = false;
    if ed.active_tool != Tool::Pen && ed.pending.is_some() {
        ed.finish_stroke(page);
        ed.pending_touch = None;
        ed.mouse_drawing = false;
        changed = true;
    }
    if ed.active_tool != Tool::Eraser && (ed.eraser_touch.is_some() || ed.eraser_mouse) {
        ed.eraser_touch = None;
        ed.eraser_mouse = false;
        ed.eraser_pos = None;
        changed |= finish_erase(ed);
    }
    if ed.active_tool != Tool::Select && (ed.select_moving || ed.select_start.is_some()) {
        changed |= finish_select(ed, page);
    }
    changed
}

/// Confirma a passagem da borracha no histórico, se algo foi apagado.
fn finish_erase(ed: &mut Editor) -> bool {
    if ed.eraser_active {
        ed.mark_dirty();
        ed.history.push(ed.doc.clone());
        ed.eraser_active = false;
        true
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// Pintura
// ---------------------------------------------------------------------------

/// Pinta o padrão do papel (pauta, grade, pontos) na tela.
pub fn paint_paper(
    painter: &egui::Painter,
    page_rect: Rect,
    style: notes_core::model::BgStyle,
    bg: u32,
    zoom: f32,
) {
    use notes_core::model::BgStyle;
    if style == BgStyle::Blank {
        return;
    }
    let spacing = GRID_SPACING * zoom;
    if spacing < 6.0 {
        return;
    }
    let color = theme::pattern_color(bg);
    let stroke = EStroke::new((0.8 * zoom).max(0.6), color);
    let left = page_rect.left();
    let top = page_rect.top();
    let right = page_rect.right();
    let bottom = page_rect.bottom();
    if matches!(style, BgStyle::Lined | BgStyle::Grid) {
        let mut y = top + spacing;
        while y < bottom - 1.0 {
            painter.line_segment(
                [egui::pos2(left + 1.0, y), egui::pos2(right - 1.0, y)],
                stroke,
            );
            y += spacing;
        }
    }
    if style == BgStyle::Grid {
        let mut x = left + spacing;
        while x < right - 1.0 {
            painter.line_segment(
                [egui::pos2(x, top + 1.0), egui::pos2(x, bottom - 1.0)],
                stroke,
            );
            x += spacing;
        }
    }
    if style == BgStyle::Dotted {
        let r = (1.2 * zoom).max(0.8);
        let mut y = top + spacing;
        while y < bottom {
            let mut x = left + spacing;
            while x < right {
                painter.circle_filled(egui::pos2(x, y), r, color);
                x += spacing;
            }
            y += spacing;
        }
    }
}

/// Pinta um traço: opaco com círculos+segmentos por pressão; translúcido como linha única.
pub fn paint_stroke(painter: &egui::Painter, s: &Stroke, t: Transform) {
    if s.points.is_empty() {
        return;
    }
    let pts: Vec<Pos2> = s
        .points
        .iter()
        .map(|p| t.to_screen(egui::pos2(p.x, p.y)))
        .collect();
    if s.opacity < 0.99 {
        let avg =
            s.points.iter().map(|p| s.radius_at(p) * 2.0).sum::<f32>() / s.points.len() as f32;
        let color = theme::color32_alpha(s.color, s.opacity);
        if pts.len() == 1 {
            painter.circle_filled(pts[0], avg * 0.5 * t.zoom, color);
        } else {
            painter.add(egui::Shape::line(pts, EStroke::new(avg * t.zoom, color)));
        }
        return;
    }
    let color = theme::color32(s.color);
    for i in 0..pts.len() {
        let r = s.radius_at(&s.points[i]) * t.zoom;
        painter.circle_filled(pts[i], r, color);
        if i + 1 < pts.len() {
            let r2 = s.radius_at(&s.points[i + 1]) * t.zoom;
            painter.line_segment([pts[i], pts[i + 1]], EStroke::new(r + r2, color));
        }
    }
}

/// Pinta a página: sombra, folha, papel, elementos, seleção, traço em curso e cursor da borracha.
pub fn paint_page(
    ctx: &egui::Context,
    painter: &egui::Painter,
    ed: &Editor,
    settings: &AppSettings,
    media: &mut MediaCache,
    resolve_media: &dyn Fn(&str) -> PathBuf,
) {
    let Some(page) = ed.doc.pages.get(ed.page) else {
        return;
    };
    let Some(t) = ed.transform else { return };
    let dark = ctx.style().visuals.dark_mode;
    let page_rect = t.rect_to_screen(0.0, 0.0, page.layout.width(), page.effective_height());

    // Sombra e folha.
    painter.rect_filled(
        page_rect.translate(egui::vec2(3.0, 4.0)),
        2.0,
        Color32::from_black_alpha(if dark { 90 } else { 40 }),
    );
    painter.rect_filled(page_rect, 2.0, theme::color32(page.background.color));
    painter.rect_stroke(
        page_rect,
        2.0,
        EStroke::new(
            1.0_f32,
            Color32::from_black_alpha(if dark { 120 } else { 20 }),
        ),
        egui::StrokeKind::Inside,
    );
    paint_paper(
        painter,
        page_rect,
        page.background.style,
        page.background.color,
        t.zoom,
    );

    let editing = ed.editing_text;
    for (i, el) in page.elements.iter().enumerate() {
        if editing == Some(i) {
            continue;
        }
        match &el.kind {
            ElemKind::Ink(g) => {
                for s in &g.strokes {
                    paint_stroke(painter, s, t);
                }
            }
            ElemKind::Text(b) => {
                let pos = t.to_screen(egui::pos2(b.x, b.y));
                let font = egui::FontId::proportional(b.font_size * t.zoom);
                let color = theme::color32(b.color);
                let galley = painter.layout(b.text.clone(), font, color, b.width * t.zoom);
                if let Some(bg) = b.background {
                    let r = Rect::from_min_size(
                        pos - egui::vec2(2.0, 1.0) * t.zoom,
                        galley.size() + egui::vec2(4.0, 2.0) * t.zoom,
                    );
                    painter.rect_filled(r, 2.0, theme::color32(bg));
                }
                painter.galley(pos, galley, color);
            }
            ElemKind::Image(img) => {
                let r = t.rect_to_screen(img.x, img.y, img.x + img.width, img.y + img.height);
                let path = resolve_media(&img.path);
                if !media.paint(ctx, painter, &path, r, Color32::WHITE) {
                    painter.rect_filled(r, 2.0, Color32::from_gray(if dark { 0x40 } else { 0xE4 }));
                    painter.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        "Imagem indisponível",
                        egui::FontId::proportional(12.0),
                        Color32::from_gray(120),
                    );
                }
                painter.rect_stroke(
                    r,
                    2.0,
                    EStroke::new(
                        1.0_f32,
                        Color32::from_black_alpha(if dark { 120 } else { 30 }),
                    ),
                    egui::StrokeKind::Inside,
                );
            }
            ElemKind::Audio(a) => {
                let r = t.rect_to_screen(a.x, a.y, a.x + 220.0, a.y + 48.0);
                painter.rect_filled(r, 8.0, Color32::from_gray(if dark { 0x2A } else { 0xEE }));
                painter.rect_stroke(
                    r,
                    8.0,
                    EStroke::new(
                        1.0_f32,
                        Color32::from_black_alpha(if dark { 120 } else { 30 }),
                    ),
                    egui::StrokeKind::Inside,
                );
                let k = t.zoom;
                painter.text(
                    r.left_top() + egui::vec2(44.0, 10.0) * k,
                    egui::Align2::LEFT_TOP,
                    &a.name,
                    egui::FontId::proportional(13.0 * k),
                    ctx.style().visuals.text_color(),
                );
                // Ícone "tocar" (triângulo).
                let c = r.left_top() + egui::vec2(20.0, 24.0) * k;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        c + egui::vec2(-5.0, -7.0) * k,
                        c + egui::vec2(8.0, 0.0) * k,
                        c + egui::vec2(-5.0, 7.0) * k,
                    ],
                    theme::accent(ctx.theme()),
                    EStroke::NONE,
                ));
            }
        }
    }

    // Traço em curso.
    if let Some(s) = &ed.pending {
        paint_stroke(painter, s, t);
    }

    // Seleção.
    if matches!(ed.active_tool, Tool::Select) {
        if let Some(r) = ed.selection.rect {
            let sr = t.rect_to_screen(r.left(), r.top(), r.right(), r.bottom());
            painter.rect_filled(sr, 2.0, theme::color32_alpha(theme::ACCENT, 0.12));
            painter.rect_stroke(
                sr,
                2.0,
                EStroke::new(1.5_f32, theme::accent(ctx.theme())),
                egui::StrokeKind::Inside,
            );
        }
        for id in &ed.selection.ids {
            if let Some(el) = page.elements.iter().find(|e| e.id == *id) {
                if let Some(b) = el.bounds() {
                    let br = t.rect_to_screen(b.min_x, b.min_y, b.max_x, b.max_y);
                    painter.rect_stroke(
                        br.expand(2.0),
                        3.0,
                        EStroke::new(1.0_f32, theme::color32_alpha(theme::ACCENT, 0.8)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }
    // Cursor da borracha (selecionada ou pela ponta/botão da caneta).
    if ed.active_tool == Tool::Eraser {
        if let Some(p) = ed.eraser_pos {
            painter.circle_stroke(
                p,
                ed.eraser_radius_screen(settings.eraser_size),
                EStroke::new(1.0_f32, Color32::from_gray(120)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    #[test]
    fn transform_roundtrip() {
        let t = canvas_transform(egui::pos2(10.0, 20.0), 2.0, egui::vec2(5.0, 7.0));
        let p = egui::pos2(100.0, 50.0);
        let s = t.to_screen(p);
        assert_eq!(
            s,
            egui::pos2(10.0 + (100.0 - 5.0) * 2.0, 20.0 + (50.0 - 7.0) * 2.0)
        );
        let back = t.to_page(s);
        assert!((back.x - p.x).abs() < 1e-3 && (back.y - p.y).abs() < 1e-3);
    }

    #[test]
    fn layout_centers_small_page_and_clamps_scroll() {
        let canvas = rect(0.0, 0.0, 1000.0, 800.0);
        let (t, scroll) = layout_page(
            canvas,
            egui::vec2(500.0, 400.0),
            1.0,
            egui::vec2(50.0, 999.0),
        );
        assert_eq!(scroll, Vec2::ZERO);
        assert_eq!(t.origin, egui::pos2(250.0, 200.0));

        let (t2, scroll2) = layout_page(
            canvas,
            egui::vec2(2000.0, 1600.0),
            1.0,
            egui::vec2(-4.0, 5000.0),
        );
        assert_eq!(scroll2, egui::vec2(0.0, 800.0));
        assert_eq!(t2.origin, egui::pos2(0.0, -800.0));
    }

    #[test]
    fn zoom_keeps_anchor_point() {
        let canvas = rect(0.0, 0.0, 800.0, 600.0);
        let size = egui::vec2(1000.0, 1000.0);
        let (t, _) = layout_page(canvas, size, 1.0, egui::vec2(100.0, 100.0));
        let anchor = egui::pos2(400.0, 300.0);
        let before = t.to_page(anchor);
        let (t2, _) = zoom_at(canvas, size, t, 2.0, anchor);
        let after = t2.to_page(anchor);
        assert!((before.x - after.x).abs() < 1e-2 && (before.y - after.y).abs() < 1e-2);
    }

    #[test]
    fn fit_zoom_is_clamped() {
        let canvas = rect(0.0, 0.0, 1000.0, 800.0);
        let z = fit_zoom(canvas, egui::vec2(595.0, 842.0), 40.0);
        assert!((z - 720.0 / 842.0).abs() < 1e-3);
        assert_eq!(fit_zoom(canvas, egui::vec2(10.0, 10.0), 0.0), 4.0);
    }

    #[test]
    fn smoothing_skips_close_points() {
        assert!(should_add_point(&[], 0.0, 0.0, 1.0));
        let pts = vec![InkPoint::new(10.0, 10.0)];
        assert!(!should_add_point(&pts, 10.2, 10.1, 2.0));
        // Em zoom alto, 0,22 pt já é longe o suficiente (> 0,5 pt / 4).
        assert!(should_add_point(&pts, 10.2, 10.1, 4.0));
        // Em zoom baixo vira 1 pt de margem: ainda é "perto".
        assert!(!should_add_point(&pts, 10.2, 10.1, 0.5));
        let mut s = Stroke::new(notes_core::model::PenKind::Ballpoint, 0, 2.0, 1.0);
        assert!(push_point(&mut s, 1.0, 1.0, 0.5, 1.0));
        assert!(!push_point(&mut s, 1.1, 1.0, 0.5, 1.0));
        assert_eq!(s.points.len(), 1);
    }

    fn page_with_line() -> (Page, Id) {
        let mut page = Page::new(Default::default(), Default::default());
        let mut s = Stroke::new(notes_core::model::PenKind::Ballpoint, 0, 2.0, 1.0);
        for i in 0..=100 {
            s.points.push(InkPoint::new(i as f32 * 5.0, 100.0));
        }
        let mut g = notes_core::model::StrokeGroup::default();
        g.strokes.push(s);
        let el = notes_core::model::Element::new(ElemKind::Ink(g));
        let id = el.id;
        page.elements.push(el);
        (page, id)
    }

    #[test]
    fn eraser_stroke_and_partial_modes() {
        let (mut page, id) = page_with_line();
        assert!(!erase_at(&mut page, 10.0, 400.0, 20.0, true));
        assert!(erase_at(&mut page, 250.0, 100.0, 10.0, true));
        assert!(page.elements.iter().all(|e| e.id != id));

        let (mut page, _) = page_with_line();
        assert!(erase_at(&mut page, 250.0, 100.0, 10.0, false));
        let ElemKind::Ink(g) = &page.elements[0].kind else {
            panic!()
        };
        assert_eq!(g.strokes.len(), 2);
    }

    #[test]
    fn selection_move_and_delete() {
        let (mut page, id) = page_with_line();
        let hits = select_in_rect(&page, rect(0.0, 50.0, 300.0, 100.0));
        assert_eq!(hits, vec![id]);
        assert!(select_in_rect(&page, rect(0.0, 300.0, 300.0, 100.0)).is_empty());
        assert!(move_elements(&mut page, &[id], egui::vec2(10.0, 20.0)));
        let ElemKind::Ink(g) = &page.elements[0].kind else {
            panic!()
        };
        assert_eq!(g.strokes[0].points[0].y, 120.0);
        assert!(delete_elements(&mut page, &[id]));
        assert!(page.elements.is_empty());
    }
}
