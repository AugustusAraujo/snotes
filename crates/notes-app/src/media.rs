//! Cache de texturas de imagens das notas (`media/…` dentro do diretório da nota).
//!
//! Decodifica com a crate `image`, redimensiona para no máximo 2048 px por lado e
//! guarda o `TextureHandle` por caminho.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};

/// Tamanho máximo (pixels) de cada lado de uma textura.
pub const MAX_TEXTURE_SIDE: u32 = 2048;

#[derive(Default)]
pub struct MediaCache {
    map: HashMap<PathBuf, TextureHandle>,
    /// Dimensões originais (pixels) por caminho, para manter a proporção ao inserir.
    sizes: HashMap<PathBuf, (u32, u32)>,
    /// Caminhos que falharam ao decodificar (não tentar de novo toda hora).
    failed: Vec<PathBuf>,
}

impl MediaCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Devolve a textura de `path` (decodificando se necessário). `None` se não for
    /// possível ler a imagem.
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        if let Some(t) = self.map.get(path) {
            return Some(t.clone());
        }
        if self.failed.iter().any(|p| p == path) {
            return None;
        }
        let img = match image::open(path) {
            Ok(i) => i,
            Err(_) => {
                self.failed.push(path.to_path_buf());
                return None;
            }
        };
        let rgba = downscale(img.to_rgba8());
        let (w, h) = rgba.dimensions();
        self.sizes.insert(path.to_path_buf(), (w, h));
        let pixels = rgba.into_raw();
        let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
        let name = format!("media:{}", path.display());
        let handle = ctx.load_texture(name, image, TextureOptions::LINEAR);
        self.map.insert(path.to_path_buf(), handle.clone());
        Some(handle)
    }

    /// Dimensões da imagem em `path` (decodifica o cabeçalho, sem criar textura).
    pub fn dimensions(&mut self, path: &Path) -> Option<(u32, u32)> {
        if let Some(d) = self.sizes.get(path) {
            return Some(*d);
        }
        let d = image::image_dimensions(path).ok()?;
        self.sizes.insert(path.to_path_buf(), d);
        Some(d)
    }

    /// Pinta a textura em `rect` com o painter; devolve false se não há textura.
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        path: &Path,
        rect: Rect,
        tint: Color32,
    ) -> bool {
        match self.get(ctx, path) {
            Some(t) => {
                painter.image(
                    t.id(),
                    rect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    tint,
                );
                true
            }
            None => false,
        }
    }
}

/// Reduz a imagem para no máximo [`MAX_TEXTURE_SIDE`] por lado (média dos pixels).
fn downscale(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    let longest = w.max(h);
    if longest <= MAX_TEXTURE_SIDE {
        return img;
    }
    let k = MAX_TEXTURE_SIDE as f64 / longest as f64;
    let nw = ((w as f64 * k).round() as u32).max(1);
    let nh = ((h as f64 * k).round() as u32).max(1);
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}
