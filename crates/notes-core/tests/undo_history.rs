//! Testes do histórico de undo (instantâneos de `Document`).

use notes_core::model::{
    Document, ElemKind, InkPoint, PageBackground, PageLayout, Stroke, StrokeGroup, TextBlock,
};
use notes_core::model::{Element, PenKind};
use notes_core::undo::History;

fn doc_with_text(text: &str) -> Document {
    let mut d = Document::default();
    if !text.is_empty() {
        let mut t = TextBlock::new(10.0, 10.0, 300.0);
        t.text = text.to_string();
        d.pages[0].elements.push(Element::new(ElemKind::Text(t)));
    }
    d
}

fn doc_with_stroke(n: usize) -> Document {
    let mut d = Document::default();
    let mut g = StrokeGroup::default();
    let mut s = Stroke::new(PenKind::Ballpoint, 0x00_00_00, 3.0, 1.0);
    for i in 0..n {
        s.points.push(InkPoint::new(10.0 + i as f32 * 5.0, 20.0));
    }
    g.strokes.push(s);
    d.pages[0].elements.push(Element::new(ElemKind::Ink(g)));
    d
}

fn first_text(d: &Document) -> String {
    match &d.pages[0].elements[0].kind {
        ElemKind::Text(t) => t.text.clone(),
        _ => String::new(),
    }
}

#[test]
fn initial_state_is_the_base() {
    let d0 = doc_with_text("um");
    let h = History::new(d0.clone());
    assert!(h.can_undo(), "o estado inicial deve poder ser restaurado");
    assert!(!h.can_redo());
    assert!(!h.is_empty());

    // Push do mesmo estado logo após `new` não empilha.
    let mut h = History::new(d0.clone());
    h.push(d0.clone());
    assert_eq!(h.len(), 1);

    let prev = h.undo(&d0).expect("deve devolver o estado inicial");
    assert_eq!(first_text(&prev), "um");
    assert!(h.can_redo());
    assert!(!h.can_undo());
}

#[test]
fn push_undo_redo_round_trip() {
    let d0 = doc_with_text("zero");
    let d1 = doc_with_text("um");
    let d2 = doc_with_text("dois");

    let mut h = History::new(d0.clone());
    h.push(d1.clone());
    assert!(h.can_undo());
    assert!(!h.can_redo());

    h.push(d2.clone());
    assert_eq!(h.len(), 2);

    // Undo duas vezes: dois -> um -> zero.
    let cur = h.undo(&d2).unwrap();
    assert_eq!(first_text(&cur), "um");
    assert!(h.can_undo() && h.can_redo());
    let cur = h.undo(&cur).unwrap();
    assert_eq!(first_text(&cur), "zero");
    assert!(!h.can_undo());
    assert!(h.can_redo());
    assert!(h.undo(&cur).is_none(), "nada mais a desfazer");

    // Redo: zero -> um -> dois.
    let cur = h.redo(&cur).unwrap();
    assert_eq!(first_text(&cur), "um");
    assert!(h.can_undo() && h.can_redo());
    let cur = h.redo(&cur).unwrap();
    assert_eq!(first_text(&cur), "dois");
    assert!(!h.can_redo());
    assert!(h.redo(&cur).is_none(), "nada mais a refazer");
    assert_eq!(h.len(), 2);
}

#[test]
fn edit_after_undo_clears_redo() {
    let d0 = doc_with_stroke(1);
    let d1 = doc_with_stroke(2);
    let d2 = doc_with_stroke(3);

    let mut h = History::new(d0.clone());
    h.push(d1.clone());
    h.push(d2.clone());
    let cur = h.undo(&d2).unwrap(); // volta a d1
    assert!(h.can_redo());
    h.clear_redo();
    assert!(!h.can_redo());

    h.push(d1.clone()); // idêntico ao atual: ignorado, redo continua vazio
    assert!(!h.can_redo());
    h.push(doc_with_stroke(10));
    assert!(!h.can_redo(), "nova edição descarta o redo");
    assert_eq!(h.len(), 2);
    let back = h.undo(&doc_with_stroke(10)).unwrap();
    assert_eq!(
        back.pages[0].elements[0].kind,
        cur.pages[0].elements[0].kind
    );
}

#[test]
fn identical_push_is_ignored() {
    let d0 = doc_with_text("a");
    let d1 = doc_with_text("b");
    let mut h = History::new(d0.clone());
    h.push(d1.clone());
    let len = h.len();
    h.push(d1.clone());
    h.push(d1.clone());
    assert_eq!(h.len(), len, "estado idêntico ao último não empilha");
    // Note: um documento recém-criado com o mesmo texto tem outros ids de elemento,
    // logo é uma edição de verdade (ids fazem parte do conteúdo).
    h.push(doc_with_text("b"));
    assert_eq!(h.len(), len + 1);
    h.push(d0.clone());
    assert_eq!(h.len(), len + 2);
    h.push(d0);
    assert_eq!(h.len(), len + 2);
}

#[test]
fn capacity_drops_oldest() {
    let mut h = History::new(doc_with_stroke(0));
    h.set_capacity(3);
    for n in 1..=10 {
        h.push(doc_with_stroke(n));
    }
    assert_eq!(h.len(), 3);
    assert_eq!(h.capacity(), 3);
    let mut cur = doc_with_stroke(10);
    let mut undone = 0;
    while let Some(prev) = h.undo(&cur) {
        cur = prev;
        undone += 1;
    }
    assert_eq!(undone, 3, "só os 3 instantâneos mais recentes");
    match &cur.pages[0].elements[0].kind {
        ElemKind::Ink(g) => assert_eq!(g.strokes[0].points.len(), 7),
        _ => panic!("esperado traço"),
    }
}

#[test]
fn default_capacity_is_100() {
    assert_eq!(History::DEFAULT_CAPACITY, 100);
    let mut h = History::new(doc_with_stroke(0));
    assert_eq!(h.capacity(), History::DEFAULT_CAPACITY);
    for n in 1..=150 {
        h.push(doc_with_stroke(n));
    }
    assert_eq!(h.len(), 100);
}

#[test]
fn other_page_fields_count_as_changes() {
    let mut d = Document::new(PageLayout::a4_landscape(), PageBackground::default());
    let mut h = History::new(d.clone());
    d.scroll_vertical = false;
    h.push(d.clone());
    assert_eq!(h.len(), 1);
    let prev = h.undo(&d).unwrap();
    assert!(prev.scroll_vertical);
}
