//! Testes de rasterização e exportação (PNG/PDF/TXT).

use std::path::PathBuf;
use std::time::Instant;

use notes_core::export::{
    build_pdf, document_pdf, export_document_pdf, export_page_png, export_text,
};
use notes_core::model::{BgStyle, Element, PageLayout};
use notes_core::model::{
    Document, ElemKind, ImageBlock, InkPoint, PageBackground, PenKind, Stroke, StrokeGroup,
    TextBlock,
};
use notes_core::raster::{self, RgbaImage};

fn tmp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "sn-b-{}-{}-{}",
        std::process::id(),
        tag,
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample_doc() -> Document {
    let mut d = Document::default();
    let page = &mut d.pages[0];
    page.background = PageBackground {
        style: BgStyle::Lined,
        color: 0xFF_FF_FF,
    };

    let mut g = StrokeGroup::default();
    let mut s = Stroke::new(PenKind::Ballpoint, 0x00_00_00, 6.0, 1.0);
    for i in 0..40 {
        s.points.push(InkPoint::with_pressure(
            40.0 + i as f32 * 6.0,
            100.0 + (i as f32 * 0.3).sin() * 20.0,
            0.5,
        ));
    }
    g.strokes.push(s);
    let mut hl = Stroke::new(PenKind::Highlighter, 0xFF_FF_00, 14.0, 0.35);
    for i in 0..10 {
        hl.points.push(InkPoint::new(40.0 + i as f32 * 20.0, 200.0));
    }
    g.strokes.push(hl);
    page.elements.push(Element::new(ElemKind::Ink(g)));

    let mut t = TextBlock::new(40.0, 260.0, 300.0);
    t.text = "Hello\nWorld".to_string();
    t.font_size = 20.0;
    page.elements.push(Element::new(ElemKind::Text(t)));

    page.elements.push(Element::new(ElemKind::Image(ImageBlock {
        x: 40.0,
        y: 340.0,
        width: 160.0,
        height: 120.0,
        path: "media/fake.png".to_string(),
    })));
    d
}

fn pixel(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.pixel(x as i32, y as i32).unwrap()
}

#[test]
fn new_and_blend_pixel() {
    let mut img = RgbaImage::new(4, 3, [10, 20, 30, 255]);
    assert_eq!((img.width, img.height), (4, 3));
    assert_eq!(img.data.len(), 4 * 3 * 4);
    assert_eq!(pixel(&img, 3, 2), [10, 20, 30, 255]);

    img.blend_pixel(1, 1, [200, 0, 0], 0.5);
    let p = pixel(&img, 1, 1);
    assert_eq!(p, [105, 10, 15, 255]);

    img.blend_pixel(2, 1, [0, 0, 255], 1.0);
    assert_eq!(pixel(&img, 2, 1), [0, 0, 255, 255]);

    // Alpha 0 não muda nada; fora dos limites é ignorado.
    img.blend_pixel(3, 0, [255, 255, 255], 0.0);
    assert_eq!(pixel(&img, 3, 0), [10, 20, 30, 255]);
    img.blend_pixel(-1, 0, [255, 255, 255], 1.0);
    img.blend_pixel(0, 3, [255, 255, 255], 1.0);
    assert_eq!(pixel(&img, 0, 0), [10, 20, 30, 255]);
    assert_eq!(pixel(&img, 0, 2), [10, 20, 30, 255]);
}

#[test]
fn fill_circle_and_segment() {
    let mut img = RgbaImage::new(32, 32, [255, 255, 255, 255]);
    img.fill_circle(16.0, 16.0, 5.3, [0, 0, 0], 1.0);
    assert_eq!(pixel(&img, 16, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&img, 18, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&img, 0, 0), [255, 255, 255, 255]);
    assert_eq!(pixel(&img, 31, 31), [255, 255, 255, 255]);
    assert_eq!(pixel(&img, 22, 16), [255, 255, 255, 255]);
    // Borda suavizada: um pixel de transição.
    let edge = pixel(&img, 21, 16);
    assert!(
        edge[0] > 0 && edge[0] < 255,
        "borda deve ser intermediária: {edge:?}"
    );

    let mut img = RgbaImage::new(64, 16, [255, 255, 255, 255]);
    img.fill_segment(8.0, 8.0, 55.0, 8.0, 3.0, 3.0, [255, 0, 0], 1.0);
    assert_eq!(pixel(&img, 30, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&img, 30, 6), [255, 0, 0, 255]);
    assert_eq!(pixel(&img, 30, 3), [255, 255, 255, 255]);
    // Pontas redondas.
    assert_eq!(pixel(&img, 6, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&img, 3, 8), [255, 255, 255, 255]);
    // Alpha parcial mistura.
    img.fill_segment(8.0, 8.0, 8.0, 8.0, 3.0, 3.0, [0, 0, 255], 0.5);
    assert_eq!(pixel(&img, 8, 8), [128, 0, 128, 255]);
}

#[test]
fn draw_text_draws_glyph_pixels() {
    let mut img = RgbaImage::new(100, 40, [255, 255, 255, 255]);
    raster::RgbaImage::draw_text(&mut img, 2.0, 2.0, "Hello\nWorld", 7.0, [0, 0, 0]);
    assert_eq!(
        pixel(&img, 2, 2),
        [0, 0, 0, 255],
        "H: primeira coluna acesa"
    );
    assert_eq!(pixel(&img, 2, 8), [0, 0, 0, 255]);
    assert_eq!(pixel(&img, 2, 15), [0, 0, 0, 255], "W na segunda linha");
    // Entre as linhas (linha 1 do bloco) há pixels em branco.
    let mut dark = 0;
    for y in 0..40 {
        for x in 0..100 {
            if pixel(&img, x, y)[0] == 0 {
                dark += 1;
            }
        }
    }
    assert!(dark > 50, "esperado pixels pretos, obtido {dark}");
    // Tamanho maior => mais pixels.
    let mut big = RgbaImage::new(100, 40, [255, 255, 255, 255]);
    big.draw_text(2.0, 2.0, "Hello", 14.0, [0, 0, 0]);
    let mut dark_big = 0;
    for p in big.data.chunks(4) {
        if p[0] == 0 {
            dark_big += 1;
        }
    }
    assert!(dark_big > dark / 2);
}

#[test]
fn background_helpers() {
    let white = PageBackground {
        style: BgStyle::Blank,
        color: 0xFF_FF_FF,
    };
    let dark = PageBackground {
        style: BgStyle::Grid,
        color: 0x10_20_30,
    };
    assert_eq!(raster::background_color(&white), [255, 255, 255]);
    assert_eq!(raster::background_color(&dark), [0x10, 0x20, 0x30]);
    assert!(!raster::is_dark([255, 255, 255]));
    assert!(raster::is_dark([10, 10, 10]));
    assert!(raster::is_dark(raster::background_color(&dark)));
    // Padrão ~12% mais escuro em fundo claro, mais claro em fundo escuro.
    let pc = raster::pattern_color(&white);
    assert_eq!(pc, [224, 224, 224]);
    let pd = raster::pattern_color(&dark);
    assert!(pd[0] > 0x10 && pd[1] > 0x20 && pd[2] > 0x30);

    // Pauta: linha a cada GRID_SPACING pt.
    let mut img = RgbaImage::new(112, 112, [255, 255, 255, 255]);
    raster::paint_background(
        &mut img,
        &PageLayout::Fixed {
            width: 56.0,
            height: 56.0,
        },
        &PageBackground {
            style: BgStyle::Lined,
            color: 0xFF_FF_FF,
        },
        2.0,
    );
    assert_eq!(
        pixel(&img, 50, 56),
        [224, 224, 224, 255],
        "linha em y = 28pt * 2"
    );
    assert_eq!(pixel(&img, 50, 40), [255, 255, 255, 255]);
    // Grade: linha vertical também.
    raster::paint_background(
        &mut img,
        &PageLayout::Fixed {
            width: 56.0,
            height: 56.0,
        },
        &PageBackground {
            style: BgStyle::Grid,
            color: 0xFF_FF_FF,
        },
        2.0,
    );
    assert_eq!(pixel(&img, 56, 40), [224, 224, 224, 255]);
    // Pontos.
    raster::paint_background(
        &mut img,
        &PageLayout::Fixed {
            width: 56.0,
            height: 56.0,
        },
        &PageBackground {
            style: BgStyle::Dotted,
            color: 0xFF_FF_FF,
        },
        2.0,
    );
    assert_eq!(pixel(&img, 56, 56), [224, 224, 224, 255]);
    assert_eq!(pixel(&img, 70, 56), [255, 255, 255, 255]);
    // Fundo base é pintado.
    raster::paint_background(
        &mut img,
        &PageLayout::Fixed {
            width: 56.0,
            height: 56.0,
        },
        &PageBackground {
            style: BgStyle::Blank,
            color: 0xFF_FF_00,
        },
        2.0,
    );
    assert_eq!(pixel(&img, 5, 5), [255, 255, 0, 255]);
}

#[test]
fn render_page_dimensions_and_background() {
    let doc = Document::new(
        PageLayout::Fixed {
            width: 100.0,
            height: 50.0,
        },
        PageBackground {
            style: BgStyle::Blank,
            color: 0x11_22_33,
        },
    );
    assert!(raster::render_page(&doc, 1, 2.0).is_none());
    let img = raster::render_page(&doc, 0, 2.0).unwrap();
    assert_eq!((img.width, img.height), (200, 100));
    assert_eq!(pixel(&img, 0, 0), [0x11, 0x22, 0x33, 255]);
    assert_eq!(pixel(&img, 199, 99), [0x11, 0x22, 0x33, 255]);
    assert_eq!(img.data.len(), 200 * 100 * 4);

    let img = raster::render_page(&doc, 0, 1.5).unwrap();
    assert_eq!((img.width, img.height), (150, 75));

    // Página infinita: altura mínima A4.
    let mut inf = Document::new(
        PageLayout::Infinite { width: 100.0 },
        PageBackground::default(),
    );
    let img = raster::render_page(&inf, 0, 1.0).unwrap();
    assert_eq!((img.width, img.height), (100, 842));
    inf.pages[0]
        .elements
        .push(Element::new(ElemKind::Image(ImageBlock {
            x: 0.0,
            y: 1500.0,
            width: 10.0,
            height: 10.0,
            path: "x.png".into(),
        })));
    let img = raster::render_page(&inf, 0, 1.0).unwrap();
    assert_eq!(img.height, 1590);
}

#[test]
fn stroke_leaves_black_pixel_on_white() {
    let mut doc = Document::new(
        PageLayout::Fixed {
            width: 100.0,
            height: 100.0,
        },
        PageBackground {
            style: BgStyle::Blank,
            color: 0xFF_FF_FF,
        },
    );
    let mut g = StrokeGroup::default();
    let mut s = Stroke::new(PenKind::Ballpoint, 0x00_00_00, 4.0, 1.0);
    s.points.push(InkPoint::new(10.0, 50.0));
    s.points.push(InkPoint::new(90.0, 50.0));
    g.strokes.push(s);
    doc.pages[0].elements.push(Element::new(ElemKind::Ink(g)));

    let img = raster::render_page(&doc, 0, 2.0).unwrap();
    for x in [20, 60, 100, 140, 178] {
        assert_eq!(pixel(&img, x, 100), [0, 0, 0, 255], "x={x}");
    }
    assert_eq!(pixel(&img, 100, 80), [255, 255, 255, 255]);
    assert_eq!(pixel(&img, 100, 120), [255, 255, 255, 255]);

    // Ponto isolão (um só ponto) também é pintado.
    let mut g = StrokeGroup::default();
    let mut s = Stroke::new(PenKind::Ballpoint, 0xFF_00_00, 4.0, 1.0);
    s.points.push(InkPoint::new(50.0, 20.0));
    g.strokes.push(s);
    doc.pages[0].elements.push(Element::new(ElemKind::Ink(g)));
    let img = raster::render_page(&doc, 0, 2.0).unwrap();
    assert_eq!(pixel(&img, 100, 40), [255, 0, 0, 255]);
}

#[test]
fn translucent_stroke_is_uniform() {
    let mut doc = Document::new(
        PageLayout::Fixed {
            width: 100.0,
            height: 100.0,
        },
        PageBackground {
            style: BgStyle::Blank,
            color: 0xFF_FF_FF,
        },
    );
    let mut g = StrokeGroup::default();
    let mut s = Stroke::new(PenKind::Highlighter, 0x00_00_FF, 6.0, 0.5);
    // Zigue-zague com muitos pontos sobrepostos.
    for i in 0..30 {
        let x = 10.0 + i as f32 * 2.5;
        s.points
            .push(InkPoint::new(x, 50.0 + if i % 2 == 0 { 0.0 } else { 1.0 }));
    }
    g.strokes.push(s);
    doc.pages[0].elements.push(Element::new(ElemKind::Ink(g)));
    let img = raster::render_page(&doc, 0, 2.0).unwrap();
    // Amostra ao longo do traço: todas as amostras devem ter a mesma cor (sem escurecer nas juntas).
    let mut colors = std::collections::HashSet::new();
    for i in 0..30 {
        let x = (10.0 + i as f32 * 2.5) * 2.0;
        colors.insert(pixel(&img, x as u32, 100)[0]);
    }
    assert_eq!(
        colors.len(),
        1,
        "cores diferentes ao longo do traço: {colors:?}"
    );
    let c = colors.into_iter().next().unwrap();
    assert!((120..=135).contains(&c), "esperado ~128, obtido {c}");
}

#[test]
fn text_image_and_audio_are_drawn() {
    let mut doc = Document::new(
        PageLayout::Fixed {
            width: 300.0,
            height: 300.0,
        },
        PageBackground {
            style: BgStyle::Blank,
            color: 0xFF_FF_FF,
        },
    );
    let mut t = TextBlock::new(10.0, 10.0, 200.0);
    t.text = "Hello\nWorld".to_string();
    t.font_size = 14.0;
    t.background = Some(0xFF_FF_00);
    doc.pages[0].elements.push(Element::new(ElemKind::Text(t)));
    doc.pages[0]
        .elements
        .push(Element::new(ElemKind::Image(ImageBlock {
            x: 10.0,
            y: 100.0,
            width: 100.0,
            height: 80.0,
            path: "media/foto.png".to_string(),
        })));

    let img = raster::render_page(&doc, 0, 1.0).unwrap();
    assert_eq!(pixel(&img, 205, 10), [255, 255, 0, 255], "fundo do texto");
    let mut dark = 0;
    for y in 10..50 {
        for x in 10..210 {
            if pixel(&img, x, y)[0] == 0 {
                dark += 1;
            }
        }
    }
    assert!(dark > 20);
    // Moldura da imagem: borda cinza e interior claro.
    assert_eq!(pixel(&img, 50, 100)[..3], raster::FRAME_BORDER);
    assert_eq!(pixel(&img, 104, 140)[..3], raster::FRAME_FILL);
    // Áudio.
    doc.pages[0].elements.push(Element::new(ElemKind::Audio(
        notes_core::model::AudioBlock {
            x: 10.0,
            y: 200.0,
            path: "media/a.mp3".into(),
            duration_secs: Some(65.0),
            name: "Gravacao".into(),
        },
    )));
    let img = raster::render_page(&doc, 0, 1.0).unwrap();
    assert_eq!(pixel(&img, 10, 200)[..3], raster::FRAME_BORDER);
    assert_eq!(
        pixel(&img, 24, 224)[..3],
        raster::AUDIO_ACCENT,
        "círculo do ícone"
    );
    assert_eq!(pixel(&img, 210, 205)[..3], raster::FRAME_FILL);
    assert_eq!(raster::format_duration(65.0), "1:05");
}

#[test]
fn paint_page_content_with_media_dir_draws_image() {
    let dir = tmp_dir("media");
    std::fs::create_dir_all(dir.join("media")).unwrap();
    // Imagem 4x4 vermelha em PNG.
    let src = RgbaImage::new(4, 4, [255, 0, 0, 255]);
    std::fs::write(dir.join("media").join("foto.png"), src.to_png().unwrap()).unwrap();

    let mut page = notes_core::model::Page::new(
        PageLayout::Fixed {
            width: 100.0,
            height: 100.0,
        },
        PageBackground::default(),
    );
    page.elements.push(Element::new(ElemKind::Image(ImageBlock {
        x: 10.0,
        y: 10.0,
        width: 50.0,
        height: 50.0,
        path: "media/foto.png".to_string(),
    })));
    let mut img = RgbaImage::new(100, 100, [255, 255, 255, 255]);
    raster::paint_page_content_with_media(&mut img, &page, 1.0, 0.0, 0.0, Some(&dir));
    assert_eq!(pixel(&img, 30, 30), [255, 0, 0, 255]);
    assert_eq!(pixel(&img, 30, 80), [255, 255, 255, 255]);

    // Sem o diretório: só a moldura.
    let mut img = RgbaImage::new(100, 100, [255, 255, 255, 255]);
    raster::paint_page_content(&mut img, &page, 1.0, 0.0, 0.0);
    assert_eq!(pixel(&img, 20, 14)[..3], raster::FRAME_FILL);

    // Com offset/scale.
    let mut img = RgbaImage::new(400, 400, [255, 255, 255, 255]);
    raster::paint_page_content_with_media(&mut img, &page, 2.0, 100.0, 50.0, Some(&dir));
    assert_eq!(pixel(&img, 160, 110), [255, 0, 0, 255]);
    assert_eq!(pixel(&img, 120, 70)[..3], raster::FRAME_BORDER);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn png_roundtrip() {
    let mut img = RgbaImage::new(7, 5, [1, 2, 3, 255]);
    img.blend_pixel(3, 2, [250, 100, 50], 1.0);
    let png = img.to_png().unwrap();
    assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47]);
    let dec = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(dec.width(), 7);
    assert_eq!(dec.height(), 5);
    assert_eq!(dec.get_pixel(3, 2).0, [250, 100, 50, 255]);
    assert_eq!(dec.get_pixel(0, 0).0, [1, 2, 3, 255]);
}

#[test]
fn renders_a4_with_many_points_quickly_in_release() {
    let mut doc = Document::default();
    let mut g = StrokeGroup::default();
    for k in 0..3 {
        let mut s = Stroke::new(PenKind::Fountain, 0x00_00_00, 4.0, 1.0);
        for i in 0..1000 {
            let x = 20.0 + i as f32 * 0.55;
            let y = 100.0 + k as f32 * 200.0 + (i as f32 * 0.05).sin() * 40.0;
            s.points.push(InkPoint::with_pressure(
                x,
                y,
                0.3 + 0.4 * (i as f32 * 0.01).sin(),
            ));
        }
        g.strokes.push(s);
    }
    doc.pages[0].elements.push(Element::new(ElemKind::Ink(g)));
    let t0 = Instant::now();
    let img = raster::render_page(&doc, 0, 2.0).unwrap();
    let dt = t0.elapsed();
    assert_eq!((img.width, img.height), (1190, 1684));
    let png = img.to_png().unwrap();
    let dec = image::load_from_memory(&png).unwrap();
    assert_eq!((dec.width(), dec.height()), (1190, 1684));
    if cfg!(debug_assertions) {
        eprintln!("debug: render A4 2x com 3000 pontos em {dt:?}");
    } else {
        assert!(dt.as_secs_f32() < 2.0, "render demorou {dt:?}");
    }
}

#[test]
fn export_page_png_writes_file() {
    let doc = sample_doc();
    let dir = tmp_dir("png");
    let out = dir.join("sub").join("page0.png");
    let n = export_page_png(&doc, 0, 2.0, &out).unwrap();
    assert!(n > 1000);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(bytes.len(), n);
    assert_eq!(&bytes[..4], &[0x89, 0x50, 0x4E, 0x47]);
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (1190, 1684));
    assert_eq!(img.to_rgba8().get_pixel(0, 0).0, [255, 255, 255, 255]);

    let err = export_page_png(&doc, 5, 2.0, &out);
    assert!(err.is_err());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn export_text_writes_text() {
    let mut doc = Document::default();
    let mut t = TextBlock::new(0.0, 0.0, 100.0);
    t.text = "Hello\nWorld".to_string();
    doc.pages[0].elements.push(Element::new(ElemKind::Text(t)));
    doc.add_page(PageLayout::default(), PageBackground::default());
    let mut t2 = TextBlock::new(0.0, 0.0, 100.0);
    t2.text = "Segunda página".to_string();
    doc.pages[1].elements.push(Element::new(ElemKind::Text(t2)));

    let dir = tmp_dir("txt");
    let out = dir.join("nota.txt");
    let n = export_text(&doc, &out).unwrap();
    let s = std::fs::read_to_string(&out).unwrap();
    assert_eq!(s, "Hello\nWorld\nSegunda página\n");
    assert_eq!(n, s.len());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn build_pdf_structure() {
    let mut pages = Vec::new();
    for c in [0u8, 255] {
        let img = RgbaImage::new(40, 30, [c, c, c, 255]);
        pages.push((200.0, 150.0, img.to_png().unwrap()));
    }
    let pdf = build_pdf(&pages, "Minha (nota) \\ título");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    let s = String::from_utf8_lossy(&pdf);
    assert!(s.contains("/Type /Page /Parent"));
    assert!(s.contains("/Subtype /Image"));
    assert!(s.contains("/ColorSpace /DeviceRGB"));
    assert!(s.contains("/MediaBox [0 0 200 150]"));
    assert!(s.contains("q 200 0 0 150 0 0 cm /Im0 Do Q"));
    assert!(s.contains("/Count 2"));
    assert!(s.contains("/Title (Minha \\(nota\\) \\\\ t\\303\\255tulo)"));
    assert_eq!(s.matches("/Type /Page /Parent").count(), 2);
    assert_eq!(s.matches("/Subtype /Image").count(), 2);

    // xref: cada offset aponta para "N 0 obj".
    let xref = pdf.windows(5).position(|w| w == b"xref\n").unwrap();
    let table = &pdf[xref + 5..];
    let mut lines = table.split(|b| *b == b'\n').skip(2);
    for i in 1..=9 {
        let line = lines.next().unwrap();
        let off: usize = std::str::from_utf8(&line[..10]).unwrap().parse().unwrap();
        assert!(
            pdf[off..].starts_with(format!("{i} 0 obj").as_bytes()),
            "offset do objeto {i}"
        );
    }
    let sx = pdf.windows(10).position(|w| w == b"startxref\n").unwrap() + 10;
    let end = pdf[sx..].iter().position(|b| *b == b'\n').unwrap() + sx;
    let startxref: usize = std::str::from_utf8(&pdf[sx..end]).unwrap().parse().unwrap();
    assert_eq!(startxref, xref);
    // Comprimento do stream da imagem = 40*30*3.
    assert!(s.contains(
        "/Width 40 /Height 30 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 3600 >>"
    ));
}

#[test]
fn export_document_pdf_two_pages() {
    let mut doc = sample_doc();
    doc.add_page(
        PageLayout::a4_landscape(),
        PageBackground {
            style: BgStyle::Grid,
            color: 0xFA_F0_E0,
        },
    );
    let dir = tmp_dir("pdf");
    let out = dir.join("doc.pdf");
    let n = export_document_pdf(&doc, 1.0, &out, "Nota de teste").unwrap();
    assert!(n > 1000);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(bytes.len(), n);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    let s = String::from_utf8_lossy(&bytes);
    assert!(s.contains("/Count 2"));
    assert!(s.contains("/MediaBox [0 0 595 842]"));
    assert!(s.contains("/MediaBox [0 0 842 595]"));

    let mem = document_pdf(&doc, 1.0, "x").unwrap();
    assert!(mem.starts_with(b"%PDF-1.4"));
    assert!(mem.ends_with(b"%%EOF\n"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn thumbnail_matches_width() {
    let doc = sample_doc();
    let th = raster::render_thumbnail(&doc, 0, 120).unwrap();
    assert_eq!(th.width, 120);
    assert!(raster::render_thumbnail(&doc, 3, 120).is_none());
}
