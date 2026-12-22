//! Histórico de desfazer/refazer baseado em instantâneos do documento.

use crate::model::Document;

/// Histórico de um documento. Mantém até `capacity` instantâneos.
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
    capacity: usize,
}

impl History {
    pub const DEFAULT_CAPACITY: usize = 100;

    pub fn new(initial: Document) -> Self {
        let _ = initial;
        todo!("History::new")
    }

    /// Chamado após cada edição concluída (traço terminado, texto confirmado, ...).
    pub fn push(&mut self, state: Document) {
        let _ = state;
        todo!("History::push")
    }

    /// Devolve o estado anterior e guarda o atual para refazer. None se nada a desfazer.
    pub fn undo(&mut self, current: &Document) -> Option<Document> {
        let _ = current;
        todo!("History::undo")
    }

    /// Devolve o próximo estado. None se nada a refazer.
    pub fn redo(&mut self, current: &Document) -> Option<Document> {
        let _ = current;
        todo!("History::redo")
    }

    pub fn can_undo(&self) -> bool {
        todo!("History::can_undo")
    }

    pub fn can_redo(&self) -> bool {
        todo!("History::can_redo")
    }

    /// Limpa o redo (por exemplo, ao gravar) — não obrigatório.
    pub fn clear_redo(&mut self) {
        todo!("History::clear_redo")
    }
}
