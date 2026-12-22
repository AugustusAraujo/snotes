//! Caneta (stylus): decide a ferramenta efetiva a partir da entrada bruta da caneta
//! (`platform_input::StylusState`) e das preferências do app (`UiPrefs`).
//!
//! Regras (só com a caneta em alcance):
//! - ponta de borracha → [`Tool::Eraser`] (se `stylus_eraser`);
//! - botão 1 / botão 2 pressionados → ação configurada (`OverrideAction`);
//! - senão → a ferramenta selecionada na barra.
//!
//! A troca é temporária: o editor aplica a ferramenta efetiva por cima da selecionada
//! e volta à selecionada quando a caneta sai de alcance ou o botão é solto.

use crate::editor::Tool;
use crate::platform_input::{StylusState, StylusTool};
use crate::ui_prefs::{OverrideAction, UiPrefs};

/// Override ativo, para destaque/indicador na interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Override {
    /// A ponta de borracha da caneta está em alcance.
    Eraser,
    /// Um botão da caneta está com "Seleção" configurada.
    Select,
}

impl Override {
    pub fn label(self) -> &'static str {
        match self {
            Override::Eraser => "Borracha da caneta",
            Override::Select => "Seleção (botão)",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Override::Eraser => Tool::Eraser.icon(),
            Override::Select => Tool::Select.icon(),
        }
    }
}

fn action_tool(action: OverrideAction) -> Option<Tool> {
    match action {
        OverrideAction::Eraser => Some(Tool::Eraser),
        OverrideAction::Select => Some(Tool::Select),
        OverrideAction::None => None,
    }
}

/// Ferramenta que o editor deve usar neste frame, considerando a caneta.
pub fn effective_tool(selected: Tool, stylus: &StylusState, prefs: &UiPrefs) -> Tool {
    active_override(selected, stylus, prefs).map_or(selected, |o| match o {
        Override::Eraser => Tool::Eraser,
        Override::Select => Tool::Select,
    })
}

/// Override em vigor (ou `None` para usar a ferramenta selecionada). Prioridade:
/// ponta de borracha > botão 1 > botão 2. Só com caneta em alcance.
pub fn active_override(selected: Tool, stylus: &StylusState, prefs: &UiPrefs) -> Option<Override> {
    if stylus.tool == StylusTool::None {
        return None;
    }
    let eraser = if stylus.tool == StylusTool::Eraser && prefs.stylus_eraser {
        Some(Tool::Eraser)
    } else {
        None
    };
    let button_action = if stylus.button(1) {
        Some(prefs.stylus_button1)
    } else if stylus.button(2) {
        Some(prefs.stylus_button2)
    } else {
        None
    };
    let by_button = button_action.and_then(action_tool);
    let tool = eraser.or(by_button)?;
    match tool {
        Tool::Eraser if selected != Tool::Eraser => Some(Override::Eraser),
        Tool::Select if selected != Tool::Select => Some(Override::Select),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stylus(tool: StylusTool, buttons: u8) -> StylusState {
        StylusState {
            tool,
            buttons,
            in_range: tool != StylusTool::None,
            ..StylusState::empty()
        }
    }

    #[test]
    fn without_stylus_keeps_selected_tool() {
        let prefs = UiPrefs::default();
        for t in Tool::ALL {
            assert_eq!(effective_tool(t, &StylusState::empty(), &prefs), t);
        }
        // Botão sem caneta em alcance não faz sentido, mas também não altera.
        let s = StylusState {
            buttons: 0b11,
            ..StylusState::empty()
        };
        assert_eq!(effective_tool(Tool::Pen, &s, &prefs), Tool::Pen);
    }

    #[test]
    fn eraser_tip_and_buttons() {
        let prefs = UiPrefs::default();
        let eraser = stylus(StylusTool::Eraser, 0);
        assert_eq!(effective_tool(Tool::Pen, &eraser, &prefs), Tool::Eraser);
        assert_eq!(
            active_override(Tool::Pen, &eraser, &prefs),
            Some(Override::Eraser)
        );

        let pen = stylus(StylusTool::Pen, 0);
        assert_eq!(effective_tool(Tool::Pen, &pen, &prefs), Tool::Pen);
        assert_eq!(active_override(Tool::Pen, &pen, &prefs), None);

        // Padrões: botão 1 = borracha, botão 2 = seleção.
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 1), &prefs),
            Tool::Eraser
        );
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 2), &prefs),
            Tool::Select
        );
        // Botão 3 não está configurado.
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 4), &prefs),
            Tool::Pen
        );
        // Botão 1 tem prioridade sobre o 2.
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 3), &prefs),
            Tool::Eraser
        );
        // Já está na borracha: sem override para indicar.
        assert_eq!(active_override(Tool::Eraser, &eraser, &prefs), None);
        assert_eq!(effective_tool(Tool::Eraser, &eraser, &prefs), Tool::Eraser);
    }

    #[test]
    fn prefs_change_actions() {
        let mut prefs = UiPrefs {
            stylus_eraser: false,
            stylus_button1: OverrideAction::Select,
            stylus_button2: OverrideAction::None,
        };
        let eraser = stylus(StylusTool::Eraser, 0);
        assert_eq!(
            effective_tool(Tool::Pen, &eraser, &prefs),
            Tool::Pen,
            "borracha desligada"
        );
        prefs.stylus_eraser = true;
        assert_eq!(effective_tool(Tool::Pen, &eraser, &prefs), Tool::Eraser);

        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 1), &prefs),
            Tool::Select
        );
        assert_eq!(
            active_override(Tool::Pen, &stylus(StylusTool::Pen, 1), &prefs),
            Some(Override::Select)
        );
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Pen, 2), &prefs),
            Tool::Pen
        );
        // Botão com "Nada" não atrapalha a ponta de borracha.
        assert_eq!(
            effective_tool(Tool::Pen, &stylus(StylusTool::Eraser, 2), &prefs),
            Tool::Eraser
        );
    }
}
