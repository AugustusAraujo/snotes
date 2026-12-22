//! Entrada de mesa digitalizadora via `octotablet` (feature `octotablet`).
//!
//! Converte os eventos de caneta da mesa (Wayland `zwp_tablet_v2` ou Windows Ink) em
//! amostras puras ([`StylusSample`]), independentes de GUI, prontas para alimentar o
//! `ink_canvas` com pressão, inclinação e detecção da ponta da borracha.
//!
//! Ligação com o eframe: `octotablet::Builder::build_shared` precisa do identificador
//! de janela (`raw-window-handle`); `eframe::Frame` não o expõe de forma estável nesta
//! versão, então a ponte fica preparada (`pump`) mas ainda não é chamada pelo app.

use octotablet::events::{Event, ToolEvent};
use octotablet::tool::Type;
use octotablet::Manager;

/// Fase de uma amostra (espelha `egui::TouchPhase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StylusPhase {
    Down,
    Move,
    Up,
    Out,
}

/// Uma leitura da caneta em um instante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StylusSample {
    pub phase: StylusPhase,
    /// Posição no framebuffer, em pixels físicos.
    pub pos: [f32; 2],
    /// Pressão 0..1, se o dispositivo informa.
    pub pressure: Option<f32>,
    /// Inclinação (x, y) em graus, se houver.
    pub tilt: Option<[f32; 2]>,
    /// True quando a ponta ativa é a da borracha.
    pub eraser: bool,
}

/// Pressão considerada "neutra" quando o dispositivo não informa (mesma do egui).
pub const NEUTRAL_PRESSURE: f32 = 0.5;

impl StylusSample {
    /// Pressão normalizada 0..1 (neutra quando ausente).
    pub fn pressure_or_neutral(&self) -> f32 {
        self.pressure
            .map_or(NEUTRAL_PRESSURE, |p| p.clamp(0.0, 1.0))
    }

    /// Inclinação em módulo (graus).
    pub fn tilt_magnitude(&self) -> f32 {
        self.tilt.map_or(0.0, |[x, y]| (x * x + y * y).sqrt())
    }
}

/// Se a ferramenta é uma borracha (ponta traseira da S Pen ou caneta de apagar).
pub fn is_eraser(tool_type: Option<Type>) -> bool {
    matches!(tool_type, Some(Type::Eraser))
}

/// Converte um evento de ferramenta em amostra (ou `None` para eventos sem pose útil).
pub fn sample_from_event(tool_type: Option<Type>, event: &ToolEvent<'_>) -> Option<StylusSample> {
    let eraser = is_eraser(tool_type);
    let (phase, pose) = match event {
        ToolEvent::Down => (StylusPhase::Down, None),
        ToolEvent::Up => (StylusPhase::Up, None),
        ToolEvent::Out => (StylusPhase::Out, None),
        ToolEvent::Pose(pose) => (StylusPhase::Move, Some(*pose)),
        ToolEvent::Added
        | ToolEvent::Removed
        | ToolEvent::In { .. }
        | ToolEvent::Button { .. }
        | ToolEvent::Frame(_) => return None,
    };
    let (pos, pressure, tilt) = match pose {
        Some(p) => (p.position, p.pressure.get(), p.tilt),
        None => ([f32::NAN, f32::NAN], None, None),
    };
    Some(StylusSample {
        phase,
        pos,
        pressure,
        tilt,
        eraser,
    })
}

/// Lê todos os eventos pendentes da mesa e devolve as amostras de caneta deste quadro.
/// Erros de bomba (dispatch do Wayland) são devolvidos como `Err`.
pub fn pump(manager: &mut Manager) -> Result<Vec<StylusSample>, octotablet::PumpError> {
    let events = manager.pump()?;
    let mut out = Vec::new();
    for ev in events {
        if let Event::Tool { tool, event } = ev {
            if let Some(s) = sample_from_event(tool.tool_type, &event) {
                out.push(s);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eraser_detection() {
        assert!(is_eraser(Some(Type::Eraser)));
        assert!(!is_eraser(Some(Type::Pen)));
        assert!(!is_eraser(None));
    }

    #[test]
    fn lifecycle_events_have_no_position() {
        let s = sample_from_event(Some(Type::Pen), &ToolEvent::Down).expect("amostra");
        assert_eq!(s.phase, StylusPhase::Down);
        assert!(s.pos[0].is_nan());
        assert_eq!(s.pressure_or_neutral(), NEUTRAL_PRESSURE);
        assert_eq!(s.tilt_magnitude(), 0.0);
        assert!(!s.eraser);
        assert!(sample_from_event(None, &ToolEvent::Added).is_none());
        assert!(sample_from_event(None, &ToolEvent::Frame(None)).is_none());
    }
}
