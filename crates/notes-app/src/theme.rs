//! Cores e estilo no espírito do One UI: cantos arredondados, barra lateral clara,
//! azul de realce. Cuida de aplicar o tema claro/escuro/sistema ao `egui::Context`.

use eframe::egui::{self, Color32, CornerRadius};

use notes_core::model::{mix, rgb};
use notes_core::settings::Theme;

/// Azul de realce (botões primários, seleção, links).
pub const ACCENT: u32 = 0x3E_7B_FA;
/// Azul de realce em tema escuro.
pub const ACCENT_DARK: u32 = 0x6F_9B_FF;

/// Cores oferecidas para pastas (12).
pub const FOLDER_COLORS: [u32; 12] = [
    0xF4_6B_45, 0xF2_A3_3B, 0xF6_D3_4B, 0x8B_C3_4A, 0x3E_9B_6E, 0x2F_A8_A0, 0x3E_7B_FA, 0x6A_5A_D8,
    0xA5_5C_D6, 0xE0_5C_8E, 0x8A_6B_4F, 0x6B_72_80,
];

/// Paleta de 24 cores de caneta.
pub const PEN_COLORS: [u32; 24] = [
    0x00_00_00, 0x40_40_40, 0x80_80_80, 0xC8_C8_C8, 0xFF_FF_FF, 0x7A_4A_1F, 0xB0_7A_3C, 0xE8_C7_9A,
    0xFF_00_00, 0xE5_5A_3C, 0xF2_8C_28, 0xF6_D3_4B, 0xFF_E9_A8, 0x8B_C3_4A, 0x2E_9E_4F, 0x0B_8F_6B,
    0x2F_A8_A0, 0x3E_7B_FA, 0x1F_3F_9A, 0x6A_5A_D8, 0xA5_5C_D6, 0xE0_5C_8E, 0xD9_3B_3B, 0xFF_6F_91,
];

/// Converte `0xRRGGBB` em `Color32`.
pub fn color32(c: u32) -> Color32 {
    let (r, g, b) = rgb(c);
    Color32::from_rgb(r, g, b)
}

/// Converte `0xRRGGBB` + alfa (0..1) em `Color32` (não pré-multiplicado).
pub fn color32_alpha(c: u32, alpha: f32) -> Color32 {
    let (r, g, b) = rgb(c);
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Cor de realce conforme o tema efetivo.
pub fn accent(theme: egui::Theme) -> Color32 {
    match theme {
        egui::Theme::Dark => color32(ACCENT_DARK),
        _ => color32(ACCENT),
    }
}

/// Cor de traço/cantor para pastas.
pub fn folder_color(c: u32) -> Color32 {
    color32(c)
}

/// Tema efetivo a partir da preferência e do tema do sistema.
pub fn effective_theme(pref: Theme, system: Option<egui::Theme>) -> egui::Theme {
    match pref {
        Theme::Light => egui::Theme::Light,
        Theme::Dark => egui::Theme::Dark,
        Theme::System => system.unwrap_or(egui::Theme::Light),
    }
}

/// Cor das linhas/grade/pontos do papel: ~12% mais escura (ou mais clara em fundos escuros).
pub fn pattern_color(bg: u32) -> Color32 {
    let target = if notes_core::model::luminance(bg) < 0.5 {
        0xFF_FF_FF
    } else {
        0x00_00_00
    };
    color32(mix(bg, target, 0.12))
}

/// Cor da mesa (fundo atrás da página) conforme o tema efetivo.
pub fn desk_color(dark: bool) -> Color32 {
    if dark {
        color32(0x11_12_14)
    } else {
        color32(0xF7_F5_F2)
    }
}

/// Aplica a preferência de tema e o estilo do app (chamar quando a preferência muda).
pub fn apply_theme(ctx: &egui::Context, pref: Theme) {
    ctx.set_theme(match pref {
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::System => egui::ThemePreference::System,
    });
    let effective = effective_theme(pref, ctx.system_theme());
    let (window, panel, desk, faint, stroke_color, text, accent) = match effective {
        egui::Theme::Dark => (
            color32(0x1B_1D_21),
            color32(0x1B_1D_21),
            color32(0x11_12_14),
            color32(0x26_28_2D),
            color32(0x2C_2F_35),
            color32(0xE6_E6_E6),
            color32(ACCENT_DARK),
        ),
        _ => (
            color32(0xFF_FF_FF),
            color32(0xFF_FF_FF),
            color32(0xF7_F5_F2),
            color32(0xEF_ED_F0),
            color32(0xE3_E0_DB),
            color32(0x1A_1A_1A),
            color32(ACCENT),
        ),
    };
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.window_fill = window;
        v.panel_fill = panel;
        v.extreme_bg_color = desk;
        v.faint_bg_color = faint;
        v.window_stroke = egui::Stroke::new(1.0_f32, stroke_color);
        v.override_text_color = Some(text);
        v.hyperlink_color = accent;
        v.selection.bg_fill = color32_alpha(
            if effective == egui::Theme::Dark {
                ACCENT_DARK
            } else {
                ACCENT
            },
            0.35_f32,
        );
        v.window_corner_radius = CornerRadius::same(8);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(6);
        v.widgets.inactive.corner_radius = CornerRadius::same(6);
        v.widgets.active.corner_radius = CornerRadius::same(6);
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.interact_size = egui::vec2(28.0, 28.0);
    });
}
