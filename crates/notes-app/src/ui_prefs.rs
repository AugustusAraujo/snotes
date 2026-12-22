//! Preferências da interface que não pertencem ao `notes-core` (salvas em
//! `<data_root>/ui-prefs.json`). Hoje: comportamento da caneta (ponta de borracha e
//! botões laterais).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// O que um botão da caneta faz enquanto está pressionado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverrideAction {
    /// Apaga com o tamanho de borracha configurado.
    #[default]
    Eraser,
    /// Seleção por laço/movimento.
    Select,
    /// Nada: mantém a ferramenta selecionada.
    None,
}

impl OverrideAction {
    pub const ALL: [OverrideAction; 3] = [
        OverrideAction::Eraser,
        OverrideAction::Select,
        OverrideAction::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OverrideAction::Eraser => "Borracha",
            OverrideAction::Select => "Seleção",
            OverrideAction::None => "Nada",
        }
    }
}

/// Preferências de UI do app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    /// A ponta de borracha da caneta apaga.
    pub stylus_eraser: bool,
    /// Ação do botão 1 da caneta.
    pub stylus_button1: OverrideAction,
    /// Ação do botão 2 da caneta.
    pub stylus_button2: OverrideAction,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            stylus_eraser: true,
            stylus_button1: OverrideAction::Eraser,
            stylus_button2: OverrideAction::Select,
        }
    }
}

impl UiPrefs {
    pub const FILE_NAME: &str = "ui-prefs.json";

    /// Caminho do arquivo dentro da pasta de dados.
    pub fn path_in(root: &Path) -> PathBuf {
        root.join(Self::FILE_NAME)
    }

    /// Carrega; arquivo ausente ou inválido → padrões (não é erro para o usuário).
    pub fn load(root: &Path) -> Self {
        std::fs::read(Self::path_in(root))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let path = Self::path_in(root);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_roundtrip() {
        let p = UiPrefs::default();
        assert!(p.stylus_eraser);
        assert_eq!(p.stylus_button1, OverrideAction::Eraser);
        assert_eq!(p.stylus_button2, OverrideAction::Select);

        let dir = std::env::temp_dir().join(format!("sn-ui-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            UiPrefs::load(&dir),
            UiPrefs::default(),
            "sem arquivo → padrão"
        );
        let mut q = p.clone();
        q.stylus_eraser = false;
        q.stylus_button2 = OverrideAction::None;
        q.save(&dir).expect("salvar");
        assert_eq!(UiPrefs::load(&dir), q);
        std::fs::write(UiPrefs::path_in(&dir), b"{quebrado").unwrap();
        assert_eq!(UiPrefs::load(&dir), UiPrefs::default(), "inválido → padrão");
        // Campos ausentes caem nos padrões.
        std::fs::write(UiPrefs::path_in(&dir), br#"{"stylus_button1":"Select"}"#).unwrap();
        assert_eq!(UiPrefs::load(&dir).stylus_button1, OverrideAction::Select);
        assert!(UiPrefs::load(&dir).stylus_eraser);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
