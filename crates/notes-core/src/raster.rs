//! Renderização software de páginas (sem GPU), usada para exportar PNG/PDF
//! e para miniaturas. Saída em RGBA8 pré-multiplicado não; bytes `r,g,b,a` por pixel.

use crate::model::{BgStyle, Document, Page, PageBackground, PageLayout};

/// Imagem RGBA8 (linha a linha, de cima para baixo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes.
    pub data: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, fill: [u8; 4]) -> Self {
        let _ = (width, height, fill);
        todo!("RgbaImage::new")
    }

    /// Pixels por pixel (x, y); ignora fora dos limites.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
        let _ = (x, y, color, alpha);
        todo!("RgbaImage::blend_pixel")
    }

    /// Pinta um disco com borda suavizada (anti-alias simples por cobertura).
    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3], alpha: f32) {
        let _ = (cx, cy, r, color, alpha);
        todo!("RgbaImage::fill_circle")
    }

    /// Pinta um segmento espesso com pontas redondas.
    pub fn fill_segment(&mut self, ax: f32, ay: f32, bx: f32, by: f32, ra: f32, rb: f32, color: [u8; 3], alpha: f32) {
        let _ = (ax, ay, bx, by, ra, rb, color, alpha);
        todo!("RgbaImage::fill_segment")
    }

    /// Texto simples 5x7 (somente ASCII imprimível + espaços); serve para exportar texto.
    pub fn draw_text(&mut self, x: f32, y: f32, text: &str, size: f32, color: [u8; 3]) {
        let _ = (x, y, text, size, color);
        todo!("RgbaImage::draw_text")
    }

    /// Codifica em PNG.
    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        todo!("RgbaImage::to_png")
    }
}

/// Cor do fundo da página considerando o estilo (linhas/grade são desenhadas por cima).
pub fn background_color(bg: &PageBackground) -> [u8; 3] {
    let _ = bg;
    todo!("background_color")
}

/// Desenha o padrão do fundo (pauta, grade, pontos) na imagem.
pub fn paint_background(img: &mut RgbaImage, layout: &PageLayout, bg: &PageBackground, scale: f32) {
    let _ = (img, layout, bg, scale);
    todo!("paint_background")
}

/// Renderiza uma página inteira (fundo, tinta, texto, molduras de imagem/áudio).
/// `scale` = pixels por ponto (2.0 é bom para exportar).
pub fn render_page(doc: &Document, page_index: usize, scale: f32) -> Option<RgbaImage> {
    let _ = (doc, page_index, scale);
    todo!("render_page")
}

/// Renderiza só o conteúdo (tinta e texto) num retângulo já dado — usado em miniaturas.
pub fn paint_page_content(img: &mut RgbaImage, page: &Page, scale: f32, offset_x: f32, offset_y: f32) {
    let _ = (img, page, scale, offset_x, offset_y);
    todo!("paint_page_content")
}

/// Desenha o padrão de fundo com a API de pintura do egui (para a tela).
/// Esta função vive aqui só como referência das medidas (espaçamento em pontos):
/// pauta a cada 28 pt, grade a cada 28 pt, pontos a cada 28 pt, cor ~12% mais escura que o fundo.
pub const GRID_SPACING: f32 = 28.0;

pub fn is_dark(color: [u8; 3]) -> bool {
    let _ = color;
    todo!("is_dark")
}

pub fn style_label(style: BgStyle) -> &'static str {
    style.label()
}
