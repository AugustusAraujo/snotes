//! Renderização software de páginas (sem GPU), usada para exportar PNG/PDF
//! e para miniaturas. Saída em RGBA8 não pré-multiplicado; bytes `r,g,b,a` por pixel.
//!
//! Medidas: coordenadas do modelo em pontos; `scale` é pixels por ponto.
//! Pixels são amostrados no centro (`x + 0.5`), com 1 px de suavização nas bordas.

use std::path::Path;

use crate::model::{
    self, segment_distance, BgStyle, Document, ElemKind, Page, PageBackground, PageLayout, Stroke,
    TextAlign, TextBlock,
};

/// Imagem RGBA8 (linha a linha, de cima para baixo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes.
    pub data: Vec<u8>,
}

/// Suavização das bordas em pixels.
const AA: f32 = 1.0;

/// True para valores finos e positivos (rejeita NaN, infinito e <= 0).
fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, fill: [u8; 4]) -> Self {
        let n = (width as usize).saturating_mul(height as usize);
        let mut data = Vec::with_capacity(n * 4);
        if fill[3] == 255 && fill[0] == fill[1] && fill[1] == fill[2] {
            data.resize(n * 4, fill[0]);
        } else {
            data.extend(std::iter::repeat_n(fill, n).flatten());
        }
        Self {
            width,
            height,
            data,
        }
    }

    /// Preenche a imagem inteira com uma cor opaca.
    pub fn clear(&mut self, rgb: [u8; 3]) {
        let n = (self.width as usize).saturating_mul(self.height as usize);
        self.data.clear();
        self.data
            .extend(std::iter::repeat_n([rgb[0], rgb[1], rgb[2], 255], n).flatten());
    }

    /// Cor RGBA do pixel (x, y), se estiver dentro dos limites.
    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Some([
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ])
    }

    /// Pixels por pixel (x, y); ignora fora dos limites.
    ///
    /// Source-over com fundo opaco: `out = src * a + dst * (1 - a)`.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let d = &mut self.data[i..i + 4];
        if a >= 1.0 {
            d[0] = color[0];
            d[1] = color[1];
            d[2] = color[2];
        } else {
            for c in 0..3 {
                d[c] = (color[c] as f32 * a + d[c] as f32 * (1.0 - a))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
        d[3] = 255;
    }

    /// Pinta um disco com borda suavizada (anti-alias simples por cobertura).
    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3], alpha: f32) {
        circle_coverage(cx, cy, r, |x, y, cov| {
            self.blend_pixel(x, y, color, alpha * cov)
        });
    }

    /// Pinta um segmento espesso com pontas redondas.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_segment(
        &mut self,
        ax: f32,
        ay: f32,
        bx: f32,
        by: f32,
        ra: f32,
        rb: f32,
        color: [u8; 3],
        alpha: f32,
    ) {
        segment_coverage(ax, ay, bx, by, ra, rb, |x, y, cov| {
            self.blend_pixel(x, y, color, alpha * cov)
        });
    }

    /// Pinta um retângulo alinhado aos eixos com borda suavizada.
    pub fn fill_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 3], alpha: f32) {
        rect_coverage(x0, y0, x1, y1, |x, y, cov| {
            self.blend_pixel(x, y, color, alpha * cov)
        });
    }

    /// Texto simples 5x7 (somente ASCII imprimível + espaços); serve para exportar texto.
    ///
    /// `size` é a altura do glifo em pixels (cada pixel do glifo mede `size / 7`);
    /// (x, y) é o canto superior esquerdo da primeira linha. Quebra de linha por `\n`.
    pub fn draw_text(&mut self, x: f32, y: f32, text: &str, size: f32, color: [u8; 3]) {
        let mut cy = y;
        for line in text.split('\n') {
            let mut cx = x;
            for ch in line.chars() {
                self.draw_glyph(cx, cy, ch, size, color, false, false);
                cx += char_advance(size);
            }
            cy += size;
        }
    }

    /// Um glifo 5x7 em (x, y). Caracteres fora de ASCII imprimível viram uma caixa vazia.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_glyph(
        &mut self,
        x: f32,
        y: f32,
        ch: char,
        size: f32,
        color: [u8; 3],
        bold: bool,
        italic: bool,
    ) {
        let glyph = glyph_rows(ch);
        let p = size / 7.0;
        if p <= 0.0 {
            return;
        }
        // Máximo de deslocamento horizontal (negrito/itálico) para não sair da célula.
        let skew = if italic { -p * 0.25 } else { 0.0 };
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) == 0 {
                    continue;
                }
                let gx = x + col as f32 * p + skew * (6 - row) as f32;
                let gy = y + row as f32 * p;
                rect_coverage(gx, gy, gx + p, gy + p, |px, py, cov| {
                    self.blend_pixel(px, py, color, cov)
                });
                if bold {
                    // Segunda passada deslocada de 1 px (negrito sintético).
                    rect_coverage(gx + 1.0, gy, gx + p + 1.0, gy + p, |px, py, cov| {
                        self.blend_pixel(px, py, color, cov)
                    });
                }
            }
        }
    }

    /// Largura de uma linha de texto (sem contar a última coluna de espaçamento).
    pub fn text_size(&self, text: &str, size: f32) -> (f32, f32) {
        text_size(text, size)
    }

    /// Codifica em PNG.
    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut buf = Vec::with_capacity(self.data.len() / 2 + 1024);
        {
            let mut enc = png::Encoder::new(&mut buf, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header()?;
            writer.write_image_data(&self.data)?;
        }
        Ok(buf)
    }
}

/// Avanço horizontal por caractere (5 colunas + 1 de espaçamento), em pixels.
pub fn char_advance(size: f32) -> f32 {
    size * 6.0 / 7.0
}

/// Largura e altura de um bloco de texto multilinha (linhas separadas por `\n`).
pub fn text_size(text: &str, size: f32) -> (f32, f32) {
    let cols = text
        .split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0) as f32;
    let rows = text.split('\n').count().max(1) as f32;
    (cols * char_advance(size), rows * size)
}

// ---------------------------------------------------------------------------
// Cobertura (anti-alias) — funções livres que percorrem só a bounding box.
// ---------------------------------------------------------------------------

/// Caixa de pixels (inclusiva) que pode ser afetada por uma forma.
fn pixel_box(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Option<(i32, i32, i32, i32)> {
    let x0 = (min_x - AA).floor() as i64;
    let y0 = (min_y - AA).floor() as i64;
    let x1 = (max_x + AA).ceil() as i64;
    let y1 = (max_y + AA).ceil() as i64;
    if x1 < x0 || y1 < y0 {
        return None;
    }
    Some((x0 as i32, y0 as i32, x1 as i32, y1 as i32))
}

/// Chama `f(x, y, cobertura 0..1)` para cada pixel coberto pelo disco.
pub fn circle_coverage(cx: f32, cy: f32, r: f32, mut f: impl FnMut(i32, i32, f32)) {
    if !positive(r) {
        return;
    }
    let Some((x0, y0, x1, y1)) = pixel_box(cx - r, cy - r, cx + r, cy + r) else {
        return;
    };
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = (dx * dx + dy * dy).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                f(x, y, cov);
            }
        }
    }
}

/// Chama `f(x, y, cobertura 0..1)` para cada pixel coberto pelo segmento espesso.
/// O raio é interpolado ao longo do segmento; as pontas são redondas.
pub fn segment_coverage(
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    ra: f32,
    rb: f32,
    mut f: impl FnMut(i32, i32, f32),
) {
    if !(ra.is_finite() && rb.is_finite()) || (ra <= 0.0 && rb <= 0.0) {
        return;
    }
    let rmax = ra.max(rb);
    let Some((x0, y0, x1, y1)) = pixel_box(
        ax.min(bx) - rmax,
        ay.min(by) - rmax,
        ax.max(bx) + rmax,
        ay.max(by) + rmax,
    ) else {
        return;
    };
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
            };
            let r = ra + (rb - ra) * t;
            let d = segment_distance(px, py, ax, ay, bx, by);
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                f(x, y, cov);
            }
        }
    }
}

/// Chama `f(x, y, cobertura 0..1)` para cada pixel coberto pelo retângulo.
pub fn rect_coverage(x0: f32, y0: f32, x1: f32, y1: f32, mut f: impl FnMut(i32, i32, f32)) {
    let (x0, x1) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (y0, y1) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let Some((px0, py0, px1, py1)) = pixel_box(x0, y0, x1, y1) else {
        return;
    };
    // Distância do centro do pixel à borda mais próxima, alargada 0,5 px para suavizar.
    let cov = |p: f32, a: f32, b: f32| -> f32 { (p + 0.5 - a).min(b - p - 0.5) + 0.5 };
    for y in py0..=py1 {
        let cy = cov(y as f32, y0, y1);
        if cy <= 0.0 {
            continue;
        }
        for x in px0..=px1 {
            let cx = cov(x as f32, x0, x1);
            if cx > 0.0 {
                f(x, y, (cx * cy).clamp(0.0, 1.0));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Fonte bitmap 5x7 (ASCII 32..=126)
// ---------------------------------------------------------------------------

/// Converte 7 linhas de 5 colunas (`#` = aceso) em bytes (bit 4 = coluna esquerda).
const fn glyph(rows: [&str; 7]) -> [u8; 7] {
    let mut out = [0u8; 7];
    let mut r = 0;
    while r < 7 {
        let b = rows[r].as_bytes();
        let mut c = 0;
        while c < 5 {
            if b[c] == b'#' {
                out[r] |= 0x10 >> c;
            }
            c += 1;
        }
        r += 1;
    }
    out
}

/// Glifos 5x7 para ASCII 32..=126 (índice = código - 32). Cada byte é uma linha,
/// bit 4 = coluna mais à esquerda.
#[rustfmt::skip]
pub static FONT_5X7: [[u8; 7]; 95] = [
    glyph([".....",".....",".....",".....",".....",".....","....."]), // ' '
    glyph(["..#..","..#..","..#..","..#..","..#..",".....","..#.."]), // !
    glyph([".#.#.",".#.#.",".#.#.",".....",".....",".....","....."]), // "
    glyph([".#.#.",".#.#.","#####",".#.#.","#####",".#.#.",".#.#."]), // #
    glyph(["..#..",".####","#.#..",".###.","..#.#.","####.","..#.."]), // $
    glyph(["##..#","##.#.","..#..",".#...","#.##.","..##.","....."]), // %
    glyph([".#...","#.#..","#.#..",".#...","#.#.#","##..#",".#.#."]), // &
    glyph(["..#..","..#..",".#...",".....",".....",".....","....."]), // '
    glyph(["..#..",".#...","#....","#....","#....",".#...","..#.."]), // (
    glyph(["..#..","...#.","....#","....#","....#","...#.","..#.."]), // )
    glyph([".....","..#..","#.#.#",".###.","#.#.#","..#..","....."]), // *
    glyph([".....","..#..","..#..","#####","..#..","..#..","....."]), // +
    glyph([".....",".....",".....",".....","..##.","..#..",".#..."]), // ,
    glyph([".....",".....",".....","#####",".....",".....","....."]), // -
    glyph([".....",".....",".....",".....",".....",".##..",".##.."]), // .
    glyph(["....#","...#.","..#..","..#..",".#...","#....","....."]), // /
    glyph([".###.","#...#","#..##","#.#.#","##..#","#...#",".###."]), // 0
    glyph(["..#..",".##..","..#..","..#..","..#..","..#..",".###."]), // 1
    glyph([".###.","#...#","....#","...#.","..#..",".#...","#####"]), // 2
    glyph(["#####","...#.","..#..","...#.","....#","#...#",".###."]), // 3
    glyph(["...#.","..##.",".#.#.","#..#.","#####","...#.","...#."]), // 4
    glyph(["#####","#....","####.","....#","....#","#...#",".###."]), // 5
    glyph(["..##.",".#...","#....","####.","#...#","#...#",".###."]), // 6
    glyph(["#####","....#","...#.","..#..",".#...",".#...",".#..."]), // 7
    glyph([".###.","#...#","#...#",".###.","#...#","#...#",".###."]), // 8
    glyph([".###.","#...#","#...#",".####","....#","...#.",".##.."]), // 9
    glyph([".....",".##..",".##..",".....",".##..",".##..","....."]), // :
    glyph([".....",".##..",".##..",".....","..##.","..#..",".#..."]), // ;
    glyph(["...#.","..#..",".#...","#....",".#...","..#..","...#."]), // <
    glyph([".....",".....","#####",".....","#####",".....","....."]), // =
    glyph([".#...","..#..","...#.","....#","...#.","..#..",".#..."]), // >
    glyph([".###.","#...#","....#","...#.","..#..",".....","..#.."]), // ?
    glyph([".###.","#...#","#.###","#.#.#","#.###","#....",".###."]), // @
    glyph([".###.","#...#","#...#","#####","#...#","#...#","#...#"]), // A
    glyph(["####.","#...#","#...#","####.","#...#","#...#","####."]), // B
    glyph([".###.","#...#","#....","#....","#....","#...#",".###."]), // C
    glyph(["###..","#..#.","#...#","#...#","#...#","#..#.","###.."]), // D
    glyph(["#####","#....","#....","####.","#....","#....","#####"]), // E
    glyph(["#####","#....","#....","####.","#....","#....","#...."]), // F
    glyph([".###.","#...#","#....","#.###","#...#","#...#",".###."]), // G
    glyph(["#...#","#...#","#...#","#####","#...#","#...#","#...#"]), // H
    glyph([".###.","..#..","..#..","..#..","..#..","..#..",".###."]), // I
    glyph(["..###","...#.","...#.","...#.","...#.","#..#.",".##.."]), // J
    glyph(["#...#","#..#.","#.#..","##...","#.#..","#..#.","#...#"]), // K
    glyph(["#....","#....","#....","#....","#....","#....","#####"]), // L
    glyph(["#...#","##.##","#.#.#","#.#.#","#...#","#...#","#...#"]), // M
    glyph(["#...#","##..#","#.#.#","#..##","#...#","#...#","#...#"]), // N
    glyph([".###.","#...#","#...#","#...#","#...#","#...#",".###."]), // O
    glyph(["####.","#...#","#...#","####.","#....","#....","#...."]), // P
    glyph([".###.","#...#","#...#","#...#","#.#.#","#..#.",".##.#"]), // Q
    glyph(["####.","#...#","#...#","####.","#.#..","#..#.","#...#"]), // R
    glyph([".####","#....","#....",".###.","....#","....#","####."]), // S
    glyph(["#####","..#..","..#..","..#..","..#..","..#..","..#.."]), // T
    glyph(["#...#","#...#","#...#","#...#","#...#","#...#",".###."]), // U
    glyph(["#...#","#...#","#...#","#...#","#...#",".#.#.","..#.."]), // V
    glyph(["#...#","#...#","#...#","#.#.#","#.#.#","##.##","#...#"]), // W
    glyph(["#...#","#...#",".#.#.","..#..",".#.#.","#...#","#...#"]), // X
    glyph(["#...#","#...#","#...#",".#.#.","..#..","..#..","..#.."]), // Y
    glyph(["#####","....#","...#.","..#..",".#...","#....","#####"]), // Z
    glyph([".###.",".#...",".#...",".#...",".#...",".#...",".###."]), // [
    glyph(["#....","#....","...#.","..#..",".#...","...#.","....."]), // backslash
    glyph([".###.","...#.","...#.","...#.","...#.","...#.",".###."]), // ]
    glyph(["..#..",".#.#.","#...#",".....",".....",".....","....."]), // ^
    glyph([".....",".....",".....",".....",".....",".....","#####"]), // _
    glyph([".#...","..#..","...#.",".....",".....",".....","....."]), // `
    glyph([".....",".....",".###.","....#",".####","#...#",".####"]), // a
    glyph(["#....","#....","#....","####.","#...#","#...#","####."]), // b
    glyph([".....",".....",".###.","#....","#....","#...#",".###."]), // c
    glyph(["....#","....#","....#",".####","#...#","#...#",".####"]), // d
    glyph([".....",".....",".###.","#...#","#####","#....",".###."]), // e
    glyph(["..##.",".#...","#....","####.",".#...",".#...",".#..."]), // f
    glyph([".....",".####","#...#","#...#",".####","....#",".###."]), // g
    glyph(["#....","#....","#....","####.","#...#","#...#","#...#"]), // h
    glyph(["..#..",".....",".##..","..#..","..#..","..#..",".###."]), // i
    glyph(["...#.",".....","..##.","...#.","...#.","#..#.",".##.."]), // j
    glyph(["#....","#....","#..#.","#.#..","##...","#.#..","#..#."]), // k
    glyph([".##..","..#..","..#..","..#..","..#..","..#..",".###."]), // l
    glyph([".....",".....","##.#.","#.###","#.#.#","#.#.#","#.#.#"]), // m
    glyph([".....",".....","####.","#...#","#...#","#...#","#...#"]), // n
    glyph([".....",".....",".###.","#...#","#...#","#...#",".###."]), // o
    glyph([".....","####.","#...#","#...#","####.","#....","#...."]), // p
    glyph([".....",".####","#...#","#...#",".####","....#","....#"]), // q
    glyph([".....",".....","#.##.","##...","#....","#....","#...."]), // r
    glyph([".....",".....",".####","#....",".###.","....#","####."]), // s
    glyph([".#...",".#...","####.","#....","#....","#...#",".###."]), // t
    glyph([".....",".....","#...#","#...#","#...#","#...#",".####"]), // u
    glyph([".....",".....","#...#","#...#","#...#",".#.#.","..#.."]), // v
    glyph([".....",".....","#...#","#...#","#.#.#","#.#.#",".#.#."]), // w
    glyph([".....",".....","#...#",".#.#.","..#..",".#.#.","#...#"]), // x
    glyph([".....","#...#","#...#","#...#",".####","....#",".###."]), // y
    glyph([".....",".....","#####","...#.","..#..",".#...","#####"]), // z
    glyph(["...#.","..#..","..#..",".#...","..#..","..#..","...#."]), // {
    glyph(["..#..","..#..","..#..","..#..","..#..","..#..","..#.."]), // |
    glyph([".#...","..#..","..#..","...#.","..#..","..#..",".#..."]), // }
    glyph([".....",".....",".#..#","#.#.#","#..#.",".....","....."]), // ~
];

/// Linhas do glifo de `ch`; caracteres fora da faixa viram uma caixa vazia.
fn glyph_rows(ch: char) -> [u8; 7] {
    let code = ch as u32;
    if (32..=126).contains(&code) {
        FONT_5X7[(code - 32) as usize]
    } else {
        glyph([
            "#####", "#....", "#....", "#....", "#....", "#....", "#####",
        ])
    }
}

// ---------------------------------------------------------------------------
// Fundo
// ---------------------------------------------------------------------------

/// Proporção da mistura (preto/branco) para a cor do padrão do fundo.
pub const PATTERN_MIX: f32 = 0.12;

/// Raio dos pontos do fundo pontilhado, em pontos.
pub const DOT_RADIUS: f32 = 0.8;

/// Cor do fundo da página considerando o estilo (linhas/grade são desenhadas por cima).
pub fn background_color(bg: &PageBackground) -> [u8; 3] {
    let (r, g, b) = model::rgb(bg.color);
    [r, g, b]
}

/// Desenha o padrão do fundo (pauta, grade, pontos) na imagem.
///
/// Também preenche a imagem com a cor base do fundo antes do padrão.
/// `layout` delimita a largura útil do padrão (em pontos); a altura é a da imagem.
pub fn paint_background(img: &mut RgbaImage, layout: &PageLayout, bg: &PageBackground, scale: f32) {
    let base = background_color(bg);
    img.clear(base);
    if bg.style == BgStyle::Blank || !positive(scale) {
        return;
    }
    let pattern = pattern_color(bg);
    let step = GRID_SPACING * scale;
    if step <= 0.0 {
        return;
    }
    let w = img.width as i32;
    let h = img.height as i32;
    let max_x = ((layout.width() * scale).ceil() as i32).clamp(0, w);
    let line_w = (scale).clamp(0.75, 2.0);
    match bg.style {
        BgStyle::Blank => {}
        BgStyle::Lined => {
            let mut y = step;
            while (y + 0.5) < h as f32 {
                rect_coverage(
                    -1.0,
                    y - line_w * 0.5,
                    max_x as f32 + 1.0,
                    y + line_w * 0.5,
                    |x, py, cov| img.blend_pixel(x, py, pattern, cov),
                );
                y += step;
            }
        }
        BgStyle::Grid => {
            let mut y = step;
            while (y + 0.5) < h as f32 {
                rect_coverage(
                    -1.0,
                    y - line_w * 0.5,
                    max_x as f32 + 1.0,
                    y + line_w * 0.5,
                    |x, py, cov| img.blend_pixel(x, py, pattern, cov),
                );
                y += step;
            }
            let mut x = step;
            while (x + 0.5) < max_x as f32 {
                rect_coverage(
                    x - line_w * 0.5,
                    -1.0,
                    x + line_w * 0.5,
                    h as f32 + 1.0,
                    |px, py, cov| img.blend_pixel(px, py, pattern, cov),
                );
                x += step;
            }
        }
        BgStyle::Dotted => {
            let r = DOT_RADIUS * scale;
            let mut y = step;
            while (y + 0.5) < h as f32 {
                let mut x = step;
                while (x + 0.5) < max_x as f32 {
                    img.fill_circle(x, y, r, pattern, 1.0);
                    x += step;
                }
                y += step;
            }
        }
    }
}

/// Cor do padrão (linhas/grade/pontos): fundo misturado ~12% com preto ou branco.
pub fn pattern_color(bg: &PageBackground) -> [u8; 3] {
    let target = if is_dark(background_color(bg)) {
        0xFF_FF_FF
    } else {
        0x00_00_00
    };
    let (r, g, b) = model::rgb(model::mix(bg.color, target, PATTERN_MIX));
    [r, g, b]
}

pub fn is_dark(color: [u8; 3]) -> bool {
    (0.2126 * color[0] as f32 + 0.7152 * color[1] as f32 + 0.0722 * color[2] as f32) / 255.0 < 0.5
}

pub fn style_label(style: BgStyle) -> &'static str {
    style.label()
}

/// Desenha o padrão de fundo com a API de pintura do egui (para a tela).
/// Esta função vive aqui só como referência das medidas (espaçamento em pontos):
/// pauta a cada 28 pt, grade a cada 28 pt, pontos a cada 28 pt, cor ~12% mais escura que o fundo.
pub const GRID_SPACING: f32 = 28.0;

/// Altura mínima (em pontos) das páginas de rolagem infinita ao exportar.
pub const MIN_EXPORT_HEIGHT: f32 = PageLayout::A4_HEIGHT;

// ---------------------------------------------------------------------------
// Página
// ---------------------------------------------------------------------------

/// Renderiza uma página inteira (fundo, tinta, texto, molduras de imagem/áudio).
/// `scale` = pixels por ponto (2.0 é bom para exportar). `None` se a página não existe.
pub fn render_page(doc: &Document, page_index: usize, scale: f32) -> Option<RgbaImage> {
    let page = doc.pages.get(page_index)?;
    Some(render_page_only(page, scale, None))
}

/// O mesmo que [`render_page`], mas resolve mídias (`media/...`) em `media_dir`.
pub fn render_page_with_media(
    doc: &Document,
    page_index: usize,
    scale: f32,
    media_dir: &Path,
) -> Option<RgbaImage> {
    let page = doc.pages.get(page_index)?;
    Some(render_page_only(page, scale, Some(media_dir)))
}

/// Dimensões em pontos de uma página ao exportar (páginas infinitas têm no mínimo A4).
pub fn page_point_size(page: &Page) -> (f32, f32) {
    let h = page.effective_height().max(if page.layout.is_infinite() {
        MIN_EXPORT_HEIGHT
    } else {
        0.0
    });
    (page.layout.width().max(1.0), h.max(1.0))
}

/// Dimensões em pixels de uma página renderizada em `scale`.
pub fn page_pixel_size(page: &Page, scale: f32) -> (u32, u32) {
    let (w, h) = page_point_size(page);
    (
        (w * scale).round().max(1.0) as u32,
        (h * scale).round().max(1.0) as u32,
    )
}

/// Renderiza uma página isolada (fundo + conteúdo), resolvendo mídias em `media_dir` se dado.
pub fn render_page_only(page: &Page, scale: f32, media_dir: Option<&Path>) -> RgbaImage {
    let (w, h) = page_pixel_size(page, scale);
    let mut img = RgbaImage::new(w, h, [255, 255, 255, 255]);
    paint_background(&mut img, &page.layout, &page.background, scale);
    paint_page_content_with_media(&mut img, page, scale, 0.0, 0.0, media_dir);
    img
}

/// Renderiza só o conteúdo (tinta e texto) num retângulo já dado — usado em miniaturas.
/// Imagens aparecem só com a moldura (use [`paint_page_content_with_media`] para decodificar).
pub fn paint_page_content(
    img: &mut RgbaImage,
    page: &Page,
    scale: f32,
    offset_x: f32,
    offset_y: f32,
) {
    paint_page_content_with_media(img, page, scale, offset_x, offset_y, None);
}

/// Como [`paint_page_content`], mas com `media_dir` (diretório da nota) as imagens
/// referenciadas por `path` relativo são decodificadas e desenhadas (nearest neighbor).
pub fn paint_page_content_with_media(
    img: &mut RgbaImage,
    page: &Page,
    scale: f32,
    offset_x: f32,
    offset_y: f32,
    media_dir: Option<&Path>,
) {
    if !positive(scale) {
        return;
    }
    for el in &page.elements {
        match &el.kind {
            ElemKind::Ink(group) => {
                for s in &group.strokes {
                    paint_stroke(img, s, scale, offset_x, offset_y);
                }
            }
            ElemKind::Text(t) => paint_text(img, t, scale, offset_x, offset_y),
            ElemKind::Image(b) => paint_image(img, b, scale, offset_x, offset_y, media_dir),
            ElemKind::Audio(a) => paint_audio(img, a, scale, offset_x, offset_y),
        }
    }
}

/// Pinta um traço.
///
/// - `opacity >= 0.99`: círculos nos pontos + segmentos com o raio de `radius_at`
///   (pressão) — as sobreposições das juntas não importam com tinta opaca.
/// - `opacity < 0.99`: para não escurecer nas juntas (soma de alpha), o traço é
///   rasterizado numa máscara de cobertura (máximo por pixel) com raio único
///   (média dos raios) e depois aplicado uma única vez com a opacidade do traço.
pub fn paint_stroke(img: &mut RgbaImage, s: &Stroke, scale: f32, ox: f32, oy: f32) {
    let n = s.points.len();
    if n == 0 {
        return;
    }
    let (r, g, b) = model::rgb(s.color);
    let color = [r, g, b];
    let alpha = s.opacity.clamp(0.0, 1.0);
    let pts: Vec<(f32, f32, f32)> = s
        .points
        .iter()
        .map(|p| (ox + p.x * scale, oy + p.y * scale, s.radius_at(p) * scale))
        .collect();

    if alpha >= 0.99 {
        if n == 1 {
            img.fill_circle(pts[0].0, pts[0].1, pts[0].2, color, 1.0);
            return;
        }
        for i in 0..n {
            // Ponto: só as pontas precisam de disco (as juntas são cobertas pelos segmentos).
            if i == 0 || i == n - 1 {
                img.fill_circle(pts[i].0, pts[i].1, pts[i].2, color, 1.0);
            }
            if i + 1 < n {
                img.fill_segment(
                    pts[i].0,
                    pts[i].1,
                    pts[i + 1].0,
                    pts[i + 1].1,
                    pts[i].2,
                    pts[i + 1].2,
                    color,
                    1.0,
                );
            }
        }
        return;
    }

    // Translúcido: máscara única.
    let mean_r = pts.iter().map(|p| p.2).sum::<f32>() / n as f32;
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for p in &pts {
        min_x = min_x.min(p.0 - mean_r);
        min_y = min_y.min(p.1 - mean_r);
        max_x = max_x.max(p.0 + mean_r);
        max_y = max_y.max(p.1 + mean_r);
    }
    // Limita a máscara à imagem (com 2 px de folga para o anti-alias).
    min_x = min_x.max(-2.0);
    min_y = min_y.max(-2.0);
    max_x = max_x.min(img.width as f32 + 2.0);
    max_y = max_y.min(img.height as f32 + 2.0);
    let (min_x, min_y) = (min_x.floor(), min_y.floor());
    let mw = (max_x - min_x).ceil().max(0.0) as usize;
    let mh = (max_y - min_y).ceil().max(0.0) as usize;
    if mw == 0 || mh == 0 || mw.saturating_mul(mh) > 64_000_000 {
        // Traço gigante: fallback simples (pode escurecer nas juntas).
        for p in &pts {
            img.fill_circle(p.0, p.1, mean_r, color, alpha);
        }
        return;
    }
    let mut mask = vec![0f32; mw * mh];
    let mut put = |x: i32, y: i32, cov: f32| {
        let lx = x as f32 - min_x;
        let ly = y as f32 - min_y;
        if lx < 0.0 || ly < 0.0 || lx >= mw as f32 || ly >= mh as f32 {
            return;
        }
        let i = ly as usize * mw + lx as usize;
        if cov > mask[i] {
            mask[i] = cov;
        }
    };
    for p in &pts {
        circle_coverage(p.0, p.1, mean_r, &mut put);
    }
    for w in pts.windows(2) {
        segment_coverage(w[0].0, w[0].1, w[1].0, w[1].1, mean_r, mean_r, &mut put);
    }
    for (i, cov) in mask.iter().enumerate() {
        if *cov > 0.0 {
            let x = min_x as i32 + (i % mw) as i32;
            let y = min_y as i32 + (i / mw) as i32;
            img.blend_pixel(x, y, color, alpha * *cov);
        }
    }
}

/// Altura de linha de um bloco de texto em pontos.
pub const LINE_HEIGHT_FACTOR: f32 = 1.4;

/// Número máximo de caracteres por linha para uma largura (pontos) e corpo de fonte.
/// Largura por caractere = `font_size * 6 / 7` (glifo 5x7 + 1 coluna de espaço).
pub fn chars_per_line(width: f32, font_size: f32) -> usize {
    if width <= 0.0 || font_size <= 0.0 {
        return usize::MAX;
    }
    ((width / char_advance(font_size)).floor() as usize).max(1)
}

/// Quebra o texto em linhas que cabem em `width` pontos (quebra por palavra quando possível).
pub fn wrap_text(text: &str, width: f32, font_size: f32) -> Vec<String> {
    let max = chars_per_line(width, font_size);
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.chars().count() <= max {
            out.push(para.to_string());
            continue;
        }
        let mut line = String::new();
        let mut line_len = 0usize;
        for word in para.split(' ') {
            let wlen = word.chars().count();
            if line_len > 0 && line_len + 1 + wlen > max {
                out.push(std::mem::take(&mut line));
                line_len = 0;
            }
            // Palavra maior que a linha: corta brutalmente.
            if wlen > max {
                for ch in word.chars() {
                    if line_len >= max {
                        out.push(std::mem::take(&mut line));
                        line_len = 0;
                    }
                    line.push(ch);
                    line_len += 1;
                }
                continue;
            }
            if line_len > 0 {
                line.push(' ');
                line_len += 1;
            }
            line.push_str(word);
            line_len += wlen;
        }
        out.push(line);
    }
    out
}

/// Linhas já quebradas e altura total (em pontos) de um bloco de texto.
pub fn layout_text(t: &TextBlock) -> (Vec<String>, f32) {
    let lines = wrap_text(&t.text, t.width, t.font_size);
    let total_h = lines.len() as f32 * t.font_size * LINE_HEIGHT_FACTOR;
    (lines, total_h)
}

/// Pinta um bloco de texto: fundo (se houver), depois glifos com alinhamento e altura de linha 1.4.
pub fn paint_text(img: &mut RgbaImage, t: &TextBlock, scale: f32, ox: f32, oy: f32) {
    let (lines, total_h) = layout_text(t);
    let x = ox + t.x * scale;
    let y = oy + t.y * scale;
    let w = t.width * scale;
    if let Some(bg) = t.background {
        let (r, g, b) = model::rgb(bg);
        img.fill_rect(x, y, x + w, y + total_h * scale, [r, g, b], 1.0);
    }
    let (r, g, b) = model::rgb(t.color);
    let color = [r, g, b];
    let size = t.font_size * scale;
    let line_h = size * LINE_HEIGHT_FACTOR;
    for (i, line) in lines.iter().enumerate() {
        let lw = line.chars().count() as f32 * char_advance(size);
        let lx = match t.align {
            TextAlign::Left => x,
            TextAlign::Center => x + (w - lw) / 2.0,
            TextAlign::Right => x + (w - lw).max(0.0),
        };
        let ly = y + i as f32 * line_h;
        let mut cx = lx;
        for ch in line.chars() {
            img.draw_glyph(cx, ly, ch, size, color, t.bold, t.italic);
            cx += char_advance(size);
        }
    }
}

/// Pinta uma caixa de moldura (preenchimento claro + borda cinza).
fn paint_frame(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: [u8; 3],
    border: [u8; 3],
) {
    img.fill_rect(x, y, x + w, y + h, fill, 1.0);
    let b = 1.0;
    img.fill_rect(x, y, x + w, y + b, border, 1.0);
    img.fill_rect(x, y + h - b, x + w, y + h, border, 1.0);
    img.fill_rect(x, y, x + b, y + h, border, 1.0);
    img.fill_rect(x + w - b, y, x + w, y + h, border, 1.0);
}

/// Pinta um "X" de ponta a ponta do retângulo.
fn paint_cross(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, color: [u8; 3], width: f32) {
    let r = width * 0.5;
    img.fill_segment(x + r, y + r, x + w - r, y + h - r, r, r, color, 1.0);
    img.fill_segment(x + w - r, y + r, x + r, y + h - r, r, r, color, 1.0);
}

/// Cores das molduras de mídia.
pub const FRAME_FILL: [u8; 3] = [0xF2, 0xF2, 0xF2];
pub const FRAME_BORDER: [u8; 3] = [0xB0, 0xB0, 0xB0];
pub const FRAME_ICON: [u8; 3] = [0x60, 0x60, 0x60];
pub const AUDIO_ACCENT: [u8; 3] = [0x1F, 0x6F, 0xEB];

/// Tamanho (pontos) do cartão de áudio, igual a `Element::bounds`.
pub const AUDIO_CARD: (f32, f32) = (220.0, 48.0);

/// Pinta uma imagem: moldura; se `media_dir` contém o arquivo, ele é decodificado e
/// desenhado (nearest neighbor); senão, um "X" e o nome do arquivo.
pub fn paint_image(
    img: &mut RgbaImage,
    b: &model::ImageBlock,
    scale: f32,
    ox: f32,
    oy: f32,
    media_dir: Option<&Path>,
) {
    let x = ox + b.x * scale;
    let y = oy + b.y * scale;
    let w = b.width * scale;
    let h = b.height * scale;
    paint_frame(img, x, y, w, h, FRAME_FILL, FRAME_BORDER);
    if w <= 2.0 || h <= 2.0 {
        return;
    }
    let decoded = media_dir.and_then(|dir| {
        let path = resolve_media(dir, &b.path);
        std::fs::read(&path)
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
    });
    if let Some(src) = decoded {
        blit_image(img, &src, x + 1.0, y + 1.0, w - 2.0, h - 2.0);
        return;
    }
    paint_cross(img, x, y, w, h, FRAME_ICON, (2.0 * scale).max(1.0));
    let name = file_name(&b.path);
    let size = (h * 0.2).min(w * 0.3).min(10.0 * scale.max(0.5));
    if size >= 2.0 {
        let tw = name.chars().count() as f32 * char_advance(size);
        img.draw_text(
            x + (w - tw) / 2.0,
            y + (h - size) / 2.0,
            &name,
            size,
            FRAME_ICON,
        );
    }
}

/// Resolve `path` (relativo ao diretório da nota; `..` não é permitido) em caminho absoluto.
pub fn resolve_media(media_dir: &Path, path: &str) -> std::path::PathBuf {
    let rel = Path::new(path);
    let mut out = media_dir.to_path_buf();
    for comp in rel.components() {
        use std::path::Component;
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => {}
        }
    }
    out
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// Copia `src` para o retângulo (x, y, w, h) com nearest neighbor, cortando nos limites da imagem.
pub fn blit_image(img: &mut RgbaImage, src: &image::DynamicImage, x: f32, y: f32, w: f32, h: f32) {
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    if sw <= 0.0 || sh <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let rgba = src.to_rgba8();
    let x0 = x.floor().max(0.0) as i32;
    let y0 = y.floor().max(0.0) as i32;
    let x1 = (x + w).ceil().min(img.width as f32) as i32;
    let y1 = (y + h).ceil().min(img.height as f32) as i32;
    for py in y0..y1 {
        let sy = (((py as f32 + 0.5 - y) / h) * sh)
            .floor()
            .clamp(0.0, sh - 1.0) as u32;
        for px in x0..x1 {
            let sx = (((px as f32 + 0.5 - x) / w) * sw)
                .floor()
                .clamp(0.0, sw - 1.0) as u32;
            let p = rgba.get_pixel(sx, sy);
            let a = p[3] as f32 / 255.0;
            img.blend_pixel(px, py, [p[0], p[1], p[2]], a);
        }
    }
}

/// Pinta um cartão de áudio: moldura, círculo com triângulo de play e o nome.
pub fn paint_audio(img: &mut RgbaImage, a: &model::AudioBlock, scale: f32, ox: f32, oy: f32) {
    let x = ox + a.x * scale;
    let y = oy + a.y * scale;
    let w = AUDIO_CARD.0 * scale;
    let h = AUDIO_CARD.1 * scale;
    paint_frame(img, x, y, w, h, FRAME_FILL, FRAME_BORDER);
    let r = h * 0.3;
    let cx = x + h * 0.5;
    let cy = y + h * 0.5;
    img.fill_circle(cx, cy, r, AUDIO_ACCENT, 1.0);
    // Triângulo de play (aponta para a direita): varredura linha a linha.
    let t = r * 0.5;
    let xl = cx - t * 0.6;
    let mut py = (cy - t).floor();
    while py + 0.5 <= cy + t {
        let u = ((py + 0.5 - cy) / t).abs();
        img.fill_rect(xl, py, cx + t * (1.0 - u), py + 1.0, [255, 255, 255], 1.0);
        py += 1.0;
    }
    let size = h * 0.3;
    let tx = cx + r + h * 0.2;
    let max_w = x + w - tx - h * 0.2;
    let mut name = a.name.clone();
    if name.is_empty() {
        name = file_name(&a.path);
    }
    let mut label = name.clone();
    if let Some(d) = a.duration_secs {
        label = format!("{name}  {}", format_duration(d));
    }
    // Trunca o rótulo com "…" se não couber no cartão.
    let maxc = (max_w / char_advance(size)).floor() as usize;
    if label.chars().count() > maxc {
        let keep = maxc.saturating_sub(1);
        let mut cut: String = label.chars().take(keep).collect();
        cut.push('…');
        label = cut;
    }
    img.draw_text(tx, y + (h - size) / 2.0, &label, size, FRAME_ICON);
}

/// Formata uma duração em segundos como `m:ss` ou `h:mm:ss`.
pub fn format_duration(secs: f32) -> String {
    let s = secs.max(0.0).round() as u64;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Miniatura de uma página com a largura pedida (pixels). `None` se a página não existe.
pub fn render_thumbnail(doc: &Document, page_index: usize, width: u32) -> Option<RgbaImage> {
    let page = doc.pages.get(page_index)?;
    let scale = width as f32 / page.layout.width().max(1.0);
    Some(render_page_only(page, scale, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_shapes() {
        let mut img = RgbaImage::new(16, 16, [255, 255, 255, 255]);
        img.fill_circle(8.0, 8.0, 3.0, [0, 0, 0], 1.0);
        assert_eq!(img.pixel(8, 8), Some([0, 0, 0, 255]));
        assert_eq!(img.pixel(0, 0), Some([255, 255, 255, 255]));
        img.fill_segment(2.0, 12.0, 13.0, 12.0, 1.0, 1.0, [255, 0, 0], 1.0);
        assert_eq!(img.pixel(7, 12), Some([255, 0, 0, 255]));
    }

    #[test]
    fn font_covers_printable_ascii() {
        assert_eq!(FONT_5X7.len(), 95);
        assert_eq!(glyph_rows(' '), [0; 7]);
        assert_ne!(glyph_rows('A'), [0; 7]);
        assert_ne!(glyph_rows('~'), [0; 7]);
    }

    #[test]
    fn wrap_by_width() {
        let lines = wrap_text("hello world again", 6.0 * char_advance(7.0), 7.0);
        assert_eq!(lines, vec!["hello", "world", "again"]);
    }
}
