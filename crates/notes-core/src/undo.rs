//! Histórico de desfazer/refazer baseado em instantâneos do documento.
//!
//! Modelo: `undo` guarda os estados *anteriores* ao atual; `last` é o estado
//! mais recente entregue em [`History::push`] (o "atual" do lado da GUI).
//! `new(initial)` coloca o estado inicial na base do undo, então logo depois de
//! criar já é possível voltar a ele.
//!
//! Como [`Document`] não é `Eq`, a comparação de estados idênticos é feita pela
//! serialização JSON (estável para o mesmo conteúdo).

use crate::model::Document;

/// Histórico de um documento. Mantém até `capacity` instantâneos.
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
    capacity: usize,
    /// Último estado entregue em `push` (estado atual do lado do chamador).
    last: Option<Document>,
    /// Marca de texto de `undo.last()` para evitar resserializar a cada push.
    last_key: Option<String>,
}

fn key(d: &Document) -> String {
    serde_json::to_string(d).unwrap_or_default()
}

impl History {
    pub const DEFAULT_CAPACITY: usize = 100;

    pub fn new(initial: Document) -> Self {
        let undo = vec![initial];
        let last_key = undo.last().map(key);
        Self {
            undo,
            redo: Vec::new(),
            capacity: Self::DEFAULT_CAPACITY,
            last: None,
            last_key,
        }
    }

    /// Chamado após cada edição concluída (traço terminado, texto confirmado, ...).
    ///
    /// O estado anterior a `state` vai para a pilha de undo. Estados idênticos ao
    /// topo do undo ou ao último estado enviado são ignorados.
    pub fn push(&mut self, state: Document) {
        let k = key(&state);
        if self.last_key.as_deref() == Some(k.as_str()) {
            // Nada mudou em relação ao último estado enviado.
            return;
        }
        if self.last.is_none() && self.undo.last().is_some_and(|top| key(top) == k) {
            // Logo após `new`: igual ao estado inicial (topo do undo), nada a empilhar.
            return;
        }
        if let Some(prev) = self.last.take() {
            self.undo.push(prev);
            let overflow = self.capacity.max(1);
            while self.undo.len() > overflow {
                self.undo.remove(0);
            }
        }
        self.last = Some(state);
        self.last_key = Some(k);
        self.redo.clear();
    }

    /// Devolve o estado anterior e guarda o atual para refazer. None se nada a desfazer.
    pub fn undo(&mut self, current: &Document) -> Option<Document> {
        let prev = self.undo.pop()?;
        // Se o chamador ainda está no estado anterior ao `last` (edge raro), guarda o `last`.
        if let Some(l) = self.last.take() {
            if key(&l) != key(current) {
                self.redo.push(l);
            }
        }
        self.redo.push(current.clone());
        self.last = Some(prev.clone());
        self.last_key = Some(key(&prev));
        Some(prev)
    }

    /// Devolve o próximo estado. None se nada a refazer.
    pub fn redo(&mut self, current: &Document) -> Option<Document> {
        let mut next = self.redo.pop()?;
        // Estados duplicados (ver `undo`) não devem aparecer duas vezes.
        while key(&next) == key(current) {
            match self.redo.pop() {
                Some(n) => next = n,
                None => {
                    self.last = Some(current.clone());
                    self.last_key = Some(key(current));
                    return None;
                }
            }
        }
        self.undo.push(current.clone());
        let overflow = self.capacity.max(1);
        while self.undo.len() > overflow {
            self.undo.remove(0);
        }
        self.last = Some(next.clone());
        self.last_key = Some(key(&next));
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Limpa o redo (por exemplo, ao gravar) — não obrigatório.
    pub fn clear_redo(&mut self) {
        self.redo.clear();
    }

    /// Capacidade máxima de instantâneos.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Ajusta a capacidade, descartando os instantâneos mais antigos se preciso.
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(1);
        while self.undo.len() > self.capacity {
            self.undo.remove(0);
        }
    }

    /// Número de instantâneos guardados (excluindo o estado atual).
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// True se não há nada a desfazer.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }
}
