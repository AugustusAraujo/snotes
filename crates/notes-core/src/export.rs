//! Exportação de notas: PNG por página e PDF do documento.
//!
//! O PDF é gerado à mão (sem dependências): cada página vira uma imagem PNG
//! renderizada, decodificada para RGB e embutida como XObject (`/DeviceRGB`,
//! stream sem compressão) desenhada numa página do tamanho do layout.

use std::path::Path;

use crate::model::{Document, Page};
use crate::raster;
use crate::store::{Result, StoreError};

/// Escala padrão de exportação (pixels por ponto).
pub const EXPORT_SCALE: f32 = 2.0;

/// Cabeçalho do PDF gerado (a segunda linha é um comentário binário, como manda a norma).
const PDF_HEADER: &[u8] = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n";

/// Exporta uma página como PNG. Devolve o tamanho em bytes gravados.
/// Cria o diretório pai se necessário.
pub fn export_page_png(doc: &Document, page_index: usize, scale: f32, out: &Path) -> Result<usize> {
    let img = raster::render_page(doc, page_index, scale)
        .ok_or_else(|| StoreError::Corrupt(format!("página {page_index} não existe")))?;
    let bytes = img
        .to_png()
        .map_err(|e| StoreError::Corrupt(format!("falha ao codificar PNG: {e}")))?;
    write_file(out, &bytes)
}

/// Exporta o documento inteiro como PDF (uma página por página da nota).
pub fn export_document_pdf(doc: &Document, scale: f32, out: &Path, title: &str) -> Result<usize> {
    let bytes = document_pdf(doc, scale, title)?;
    write_file(out, &bytes)
}

/// Monta em memória o PDF do documento (uma página por página da nota).
pub fn document_pdf(doc: &Document, scale: f32, title: &str) -> Result<Vec<u8>> {
    let mut pages = Vec::with_capacity(doc.pages.len());
    for page in &doc.pages {
        pages.push(page_pdf_image(page, scale)?);
    }
    Ok(build_pdf(&pages, title))
}

/// Renderiza uma página e devolve `(largura_pt, altura_pt, png)` para [`build_pdf`].
pub fn page_pdf_image(page: &Page, scale: f32) -> Result<(f32, f32, Vec<u8>)> {
    let img = raster::render_page_only(page, scale, None);
    let png = img
        .to_png()
        .map_err(|e| StoreError::Corrupt(format!("falha ao codificar PNG: {e}")))?;
    let (w, h) = raster::page_point_size(page);
    Ok((w, h, png))
}

/// Exporta o texto do documento como `.txt` (UTF-8).
pub fn export_text(doc: &Document, out: &Path) -> Result<usize> {
    let text = doc.plain_text();
    write_file(out, text.as_bytes())
}

fn write_file(out: &Path, bytes: &[u8]) -> Result<usize> {
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(out, bytes)?;
    Ok(bytes.len())
}

/// Escapa uma string para literal PDF entre parênteses.
pub fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for &b in s.as_bytes() {
        match b {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            // Bytes não ASCII (UTF-8) em octal, para manter o arquivo válido.
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out
}

/// Formata um número com no máximo 3 decimais, sem `.0` desnecessário.
fn num(v: f32) -> String {
    let v = (v * 1000.0).round() / 1000.0;
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Objeto PDF sendo montado: número e bytes de `obj ... endobj`.
struct PdfObj {
    num: usize,
    body: Vec<u8>,
}

/// Monta o PDF em memória a partir das páginas já renderizadas.
/// `pages`: (largura_pt, altura_pt, bytes_png).
pub fn build_pdf(pages: &[(f32, f32, Vec<u8>)], title: &str) -> Vec<u8> {
    let mut objs: Vec<PdfObj> = Vec::with_capacity(3 + pages.len() * 3);

    // Decodifica os PNGs para RGB (sem alfa).
    let images: Vec<(u32, u32, Vec<u8>)> = pages
        .iter()
        .map(|(_, _, png)| match image::load_from_memory(png) {
            Ok(img) => {
                let rgb = img.to_rgb8();
                let (w, h) = (rgb.width(), rgb.height());
                (w, h, rgb.into_raw())
            }
            Err(_) => (0, 0, Vec::new()),
        })
        .collect();

    // Layout dos objetos: 1 catálogo, 2 páginas, depois por página i (base 3):
    // página, conteúdo e imagem; por último o /Info.
    let n = pages.len();
    let info_num = 3 + 3 * n;
    let mut kids = String::new();
    for i in 0..n {
        if i > 0 {
            kids.push(' ');
        }
        kids.push_str(&format!("{} 0 R", 3 + 3 * i));
    }
    objs.push(PdfObj {
        num: 1,
        body: b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
    });
    objs.push(PdfObj {
        num: 2,
        body: format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids, n).into_bytes(),
    });
    for (i, (w, h, _)) in pages.iter().enumerate() {
        let (w, h) = (w.max(1.0), h.max(1.0));
        let page_num = 3 + 3 * i;
        let content_num = page_num + 1;
        let image_num = page_num + 2;
        objs.push(PdfObj {
            num: page_num,
            body: format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                num(w),
                num(h),
                image_num,
                content_num
            )
            .into_bytes(),
        });
        let content = format!("q {} 0 0 {} 0 0 cm /Im0 Do Q", num(w), num(h));
        objs.push(PdfObj {
            num: content_num,
            body: format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            )
            .into_bytes(),
        });
        let (iw, ih, data) = &images[i];
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
            iw,
            ih,
            data.len()
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        objs.push(PdfObj {
            num: image_num,
            body,
        });
    }
    objs.push(PdfObj {
        num: info_num,
        body: format!(
            "<< /Title ({}) /Producer (notes-core) >>",
            pdf_escape(title)
        )
        .into_bytes(),
    });

    let mut out = Vec::with_capacity(4096 + images.iter().map(|i| i.2.len()).sum::<usize>());
    out.extend_from_slice(PDF_HEADER);
    let mut offsets = vec![0usize; info_num + 1];
    for obj in &objs {
        offsets[obj.num] = out.len();
        out.extend_from_slice(format!("{} 0 obj\n", obj.num).as_bytes());
        out.extend_from_slice(&obj.body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", info_num + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets[1..=info_num] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            info_num + 1,
            info_num,
            xref
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_pdf_string() {
        assert_eq!(pdf_escape("a(b)c\\d"), "a\\(b\\)c\\\\d");
        assert_eq!(pdf_escape("ção"), "\\303\\247\\303\\243o");
    }

    #[test]
    fn pdf_structure() {
        let img = raster::RgbaImage::new(4, 3, [255, 0, 0, 255]);
        let png = img.to_png().unwrap();
        let pdf = build_pdf(&[(10.0, 7.5, png), (5.0, 5.0, Vec::new())], "Títle");
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.windows(11).any(|w| w == b"/Type /Page"));
        // Imagem invália (vazia) não quebra a montagem.
        assert!(pdf.windows(8).any(|w| w == b"/Count 2"));
    }
}
