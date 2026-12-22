//! Preferências do app e de exibição da biblioteca (persistidas em `settings.json`).

use serde::{Deserialize, Serialize};

use crate::model::{BgStyle, Id, PageBackground, PageLayout, PenKind, PenPreset};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    GridLarge,
    GridSmall,
    List,
    SimpleList,
}

impl ViewMode {
    pub const ALL: [ViewMode; 4] = [
        ViewMode::GridLarge,
        ViewMode::GridSmall,
        ViewMode::List,
        ViewMode::SimpleList,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ViewMode::GridLarge => "Grade grande",
            ViewMode::GridSmall => "Grade pequena",
            ViewMode::List => "Lista",
            ViewMode::SimpleList => "Lista simples",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    FavoritesModifiedDesc,
    ModifiedDesc,
    ModifiedAsc,
    CreatedDesc,
    CreatedAsc,
}

impl SortOrder {
    pub const ALL: [SortOrder; 5] = [
        SortOrder::FavoritesModifiedDesc,
        SortOrder::ModifiedDesc,
        SortOrder::ModifiedAsc,
        SortOrder::CreatedDesc,
        SortOrder::CreatedAsc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortOrder::FavoritesModifiedDesc => "Favoritos primeiro, depois modificadas",
            SortOrder::ModifiedDesc => "Data de modificação (recentes primeiro)",
            SortOrder::ModifiedAsc => "Data de modificação (antigas primeiro)",
            SortOrder::CreatedDesc => "Data de criação (recentes primeiro)",
            SortOrder::CreatedAsc => "Data de criação (antigas primeiro)",
        }
    }
}

/// Direção de rolagem do editor.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    #[default]
    Vertical,
    Horizontal,
    TwoPages,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    pub version: u32,
    pub theme: Theme,
    pub view_mode: ViewMode,
    pub sort_order: SortOrder,
    /// Buscar também no texto das notas (mais lento).
    pub search_in_content: bool,
    /// Estilo padrão de novas notas.
    pub preferred_layout: PageLayout,
    pub preferred_background: PageBackground,
    pub scroll_direction: ScrollDirection,
    /// Ignora o mouse/dedo para desenhar: só caneta (S Pen) escreve.
    pub spen_only: bool,
    /// Permitir desenhar com o dedo/mouse (alternável na barra do editor).
    pub finger_drawing: bool,
    /// Ocultar controles do editor enquanto a caneta está escrevendo.
    pub hide_toolbar_while_writing: bool,
    /// Mostrar links como pré-visualização (reservado).
    pub show_links: bool,
    /// Modo de borracha: true = apagar o traço inteiro, false = apagar por parte.
    pub eraser_stroke_mode: bool,
    pub eraser_size: f32,
    /// Última caneta usada.
    pub last_pen: PenPreset,
    pub recent_colors: Vec<u32>,
    pub favorite_pens: Vec<PenPreset>,
    /// Id da última pasta usada (para "nova nota").
    pub last_folder: Option<Id>,
    /// Idioma da interface (pt-BR por padrão; inglês disponível).
    pub language: String,
    /// Hash SHA-256 (hex) da senha do app, se definida.
    #[serde(default)]
    pub password_hash: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: 1,
            theme: Theme::System,
            view_mode: ViewMode::GridLarge,
            sort_order: SortOrder::default(),
            search_in_content: true,
            preferred_layout: PageLayout::default(),
            preferred_background: PageBackground::default(),
            scroll_direction: ScrollDirection::default(),
            spen_only: false,
            finger_drawing: true,
            hide_toolbar_while_writing: false,
            show_links: true,
            eraser_stroke_mode: false,
            eraser_size: 24.0,
            last_pen: PenPreset::from_pen(PenKind::Ballpoint),
            recent_colors: Vec::new(),
            favorite_pens: Vec::new(),
            last_folder: None,
            language: "pt-BR".to_string(),
            password_hash: None,
        }
    }
}

impl AppSettings {
    pub const MAX_RECENT_COLORS: usize = 12;
    pub const MAX_FAVORITE_PENS: usize = 20;

    /// Registra uma cor usada (mais recente primeiro, sem duplicar).
    pub fn push_recent_color(&mut self, color: u32) {
        self.recent_colors.retain(|c| *c != color);
        self.recent_colors.insert(0, color);
        self.recent_colors.truncate(Self::MAX_RECENT_COLORS);
    }

    /// Salva a caneta atual como favorita. Devolve false se o limite foi atingido.
    pub fn add_favorite_pen(&mut self, preset: PenPreset) -> bool {
        if self.favorite_pens.iter().any(|p| p.name == preset.name) {
            self.favorite_pens.retain(|p| p.name != preset.name);
        }
        if self.favorite_pens.len() >= Self::MAX_FAVORITE_PENS && !self.favorite_pens.is_empty() {
            self.favorite_pens.pop();
        }
        self.favorite_pens.insert(0, preset);
        true
    }

    pub fn remove_favorite_pen(&mut self, name: &str) {
        self.favorite_pens.retain(|p| p.name != name);
    }

    /// Fundos padrão oferecidos na troca de modelo de página.
    pub fn background_presets() -> Vec<PageBackground> {
        let styles = BgStyle::ALL;
        let colors = [0xFF_FD_F7_u32, 0xFF_FF_FF, 0xF2_E8_D5, 0xDC_E8_D8, 0xDCE8F0];
        let mut v = Vec::new();
        for s in styles {
            for c in colors {
                v.push(PageBackground { style: s, color: c });
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_defaults_roundtrip() {
        let s = AppSettings::default();
        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn recent_colors_dedup_and_limit() {
        let mut s = AppSettings::default();
        for i in 0..20 {
            s.push_recent_color(i);
        }
        s.push_recent_color(5);
        assert_eq!(s.recent_colors.len(), AppSettings::MAX_RECENT_COLORS);
        assert_eq!(s.recent_colors[0], 5);
    }
}
