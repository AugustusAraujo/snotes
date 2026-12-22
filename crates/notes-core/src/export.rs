//! Exportação de notas: PNG por página e PDF do documento.
//!
//! O PDF é gerado à mão (sem dependências): cada página vira uma imagem PNG
//! embutida num objeto XObject desenhado numa página do tamanho do layout.

use std::path::Path;

use crate::model::Document;
use crate::store::Result;

/// Escala padrão de exportação (pixels por ponto).
pub const EXPORT_SCALE: f32 = 2.0;

/// Exporta uma página como PNG. Devolve o tamanho em bytes gravados.
pub fn export_page_png(doc: &Document, page_index: usize, scale: f32, out: &Path) -> Result<usize> {
    let _ = (doc, page_index, scale, out);
    todo!("export_page_png")
}

/// Exporta o documento inteiro como PDF (uma página por página da nota).
pub fn export_document_pdf(doc: &Document, scale: f32, out: &Path, title: &str) -> Result<usize> {
    let _ = (doc, scale, out, title);
    todo!("export_document_pdf")
}

/// Exporta o texto do documento como `.txt`.
pub fn export_text(doc: &Document, out: &Path) -> Result<usize> {
    let _ = (doc, out);
    todo!("export_text")
}

/// Monta o PDF em memória a partir das páginas já renderizadas.
/// `pages`: (largura_pt, altura_pt, bytes_png).
pub fn build_pdf(pages: &[(f32, f32, Vec<u8>)], title: &str) -> Vec<u8> {
    let _ = (pages, title);
    todo!("build_pdf")
}
