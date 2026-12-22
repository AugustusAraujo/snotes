//! Ponto de extensão para sincronização (fora do escopo desta fase).
//!
//! O app só chama estes métodos; nenhum provedor de nuvem existe ainda.
//! Quando o sync voltar, basta implementar `SyncProvider` e registrar com
//! `Store::register_sync`. O `Store` nunca depende de um provedor específico.

use std::path::Path;

use crate::model::Id;

/// Erro devolvido por um provedor de sincronização.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("sem conexão")]
    Offline,
    #[error("não autenticado")]
    NotSignedIn,
    #[error("conflito de versões para a nota {0}")]
    Conflict(Id),
    #[error("{0}")]
    Other(String),
}

/// Evento local que um provedor pode querer enviar.
#[derive(Debug, Clone, PartialEq)]
pub enum LocalChange {
    NoteSaved(Id),
    NoteDeleted(Id),
    FolderChanged,
    SettingsChanged,
}

/// Provedor de sincronização (interface vazia, pronta para o futuro).
pub trait SyncProvider {
    fn name(&self) -> &str;

    /// Chamado após cada alteração local persistida.
    fn on_local_change(&mut self, change: &LocalChange, note_path: Option<&Path>);

    /// Força um envio/recebimento ("Sincronizar agora").
    fn sync_now(&mut self) -> Result<(), SyncError>;

    /// Estado curto para a interface ("Sincronizado", "Pendente", ...).
    fn status(&self) -> String {
        "Sync desativado".to_string()
    }
}

/// Provedor padrão: não faz nada (sync removido nesta fase).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSync;

impl SyncProvider for NoSync {
    fn name(&self) -> &str {
        "none"
    }

    fn on_local_change(&mut self, _change: &LocalChange, _note_path: Option<&Path>) {}

    fn sync_now(&mut self) -> Result<(), SyncError> {
        Ok(())
    }
}

/// Fila simples de alterações locais, para quando um provedor real existir.
#[derive(Debug, Default)]
pub struct ChangeQueue {
    pub pending: Vec<LocalChange>,
}

impl ChangeQueue {
    pub fn push(&mut self, change: LocalChange) {
        self.pending.push(change);
    }

    pub fn drain(&mut self) -> Vec<LocalChange> {
        std::mem::take(&mut self.pending)
    }
}
