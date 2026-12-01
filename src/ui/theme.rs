use crate::model::{TagColor, ThemeKind, UiDensity};
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle, Visuals};

/// Semantic color palette for all 5 VeloFM themes.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_primary: Color32,
    pub bg_secondary: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub info: Color32,
}

impl ThemePalette {
    pub fn from_theme(theme: ThemeKind) -> Self {
        match theme {
            ThemeKind::ObsidianDark => Self {
                bg_primary: Color32::from_rgb(0x0F, 0x11, 0x17),
                bg_secondary: Color32::from_rgb(0x16, 0x19, 0x22),
                bg_elevated: Color32::from_rgb(0x1E, 0x22, 0x2E),
                bg_hover: Color32::from_rgb(0x25, 0x2A, 0x38),
                bg_selected: Color32::from_rgb(0x23, 0x38, 0x59),
                border: Color32::from_rgb(0x2C, 0x32, 0x42),
                text_primary: Color32::from_rgb(0xE6, 0xEA, 0xF2),
                text_secondary: Color32::from_rgb(0x9A, 0xA4, 0xB8),
                text_muted: Color32::from_rgb(0x63, 0x6D, 0x83),
                accent: Color32::from_rgb(0x4C, 0x8D, 0xFF),
                accent_hover: Color32::from_rgb(0x6B, 0xA1, 0xFF),
                success: Color32::from_rgb(0x3F, 0xB9, 0x50),
                warning: Color32::from_rgb(0xD2, 0x99, 0x22),
                error: Color32::from_rgb(0xF8, 0x51, 0x49),
                info: Color32::from_rgb(0x58, 0xA6, 0xFF),
            },
            ThemeKind::FluentLight => Self {
                bg_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_secondary: Color32::from_rgb(0xF3, 0xF4, 0xF6),
                bg_elevated: Color32::from_rgb(0xFA, 0xFA, 0xFB),
                bg_hover: Color32::from_rgb(0xE9, 0xEC, 0xF2),
                bg_selected: Color32::from_rgb(0xD6, 0xE6, 0xFF),
                border: Color32::from_rgb(0xD8, 0xDC, 0xE3),
                text_primary: Color32::from_rgb(0x18, 0x1B, 0x22),
                text_secondary: Color32::from_rgb(0x52, 0x5C, 0x6E),
                text_muted: Color32::from_rgb(0x8A, 0x94, 0xA6),
                accent: Color32::from_rgb(0x00, 0x67, 0xC0),
                accent_hover: Color32::from_rgb(0x19, 0x75, 0xC5),
                success: Color32::from_rgb(0x10, 0x7C, 0x10),
                warning: Color32::from_rgb(0xB8, 0x6E, 0x00),
                error: Color32::from_rgb(0xC4, 0x2B, 0x1C),
                info: Color32::from_rgb(0x00, 0x78, 0xD4),
            },
            ThemeKind::CatppuccinMocha => Self {
                bg_primary: Color32::from_rgb(0x1E, 0x1E, 0x2E),
                bg_secondary: Color32::from_rgb(0x18, 0x18, 0x25),
                bg_elevated: Color32::from_rgb(0x31, 0x32, 0x44),
                bg_hover: Color32::from_rgb(0x45, 0x47, 0x5A),
                bg_selected: Color32::from_rgb(0x3B, 0x42, 0x61),
                border: Color32::from_rgb(0x45, 0x47, 0x5A),
                text_primary: Color32::from_rgb(0xCD, 0xD6, 0xF4),
                text_secondary: Color32::from_rgb(0xA6, 0xAD, 0xC8),
                text_muted: Color32::from_rgb(0x6C, 0x70, 0x86),
                accent: Color32::from_rgb(0xCB, 0xA6, 0xF7),
                accent_hover: Color32::from_rgb(0xB4, 0xBE, 0xFE),
                success: Color32::from_rgb(0xA6, 0xE3, 0xA1),
                warning: Color32::from_rgb(0xF9, 0xE2, 0xAF),
                error: Color32::from_rgb(0xF3, 0x8B, 0xA8),
                info: Color32::from_rgb(0x89, 0xB4, 0xFA),
            },
            ThemeKind::Nord => Self {
                bg_primary: Color32::from_rgb(0x2E, 0x34, 0x40),
                bg_secondary: Color32::from_rgb(0x27, 0x2C, 0x36),
                bg_elevated: Color32::from_rgb(0x3B, 0x42, 0x52),
                bg_hover: Color32::from_rgb(0x43, 0x4C, 0x5E),
                bg_selected: Color32::from_rgb(0x4C, 0x56, 0x6A),
                border: Color32::from_rgb(0x43, 0x4C, 0x5E),
                text_primary: Color32::from_rgb(0xEC, 0xEF, 0xF4),
                text_secondary: Color32::from_rgb(0xD8, 0xDE, 0xE9),
                text_muted: Color32::from_rgb(0x88, 0x92, 0xA4),
                accent: Color32::from_rgb(0x88, 0xC0, 0xD0),
                accent_hover: Color32::from_rgb(0x8F, 0xBC, 0xBB),
                success: Color32::from_rgb(0xA3, 0xBE, 0x8C),
                warning: Color32::from_rgb(0xEB, 0xCB, 0x8B),
                error: Color32::from_rgb(0xBF, 0x61, 0x6A),
                info: Color32::from_rgb(0x81, 0xA1, 0xC1),
            },
            ThemeKind::HighContrast => Self {
                bg_primary: Color32::from_rgb(0x00, 0x00, 0x00),
                bg_secondary: Color32::from_rgb(0x0A, 0x0A, 0x0A),
                bg_elevated: Color32::from_rgb(0x12, 0x12, 0x12),
                bg_hover: Color32::from_rgb(0x1F, 0x1F, 0x1F),
                bg_selected: Color32::from_rgb(0x00, 0x3B, 0x73),
                border: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                text_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                text_secondary: Color32::from_rgb(0xE0, 0xE0, 0xE0),
                text_muted: Color32::from_rgb(0xA8, 0xA8, 0xA8),
                accent: Color32::from_rgb(0xFF, 0xFF, 0x00),
                accent_hover: Color32::from_rgb(0xFF, 0xE0, 0x33),
                success: Color32::from_rgb(0x00, 0xFF, 0x7F),
                warning: Color32::from_rgb(0xFF, 0xD7, 0x00),
                error: Color32::from_rgb(0xFF, 0x4D, 0x4D),
                info: Color32::from_rgb(0x1A, 0xEB, 0xFF),
            },
        }
    }

    pub fn tag_color(tag: TagColor) -> Color32 {
        let [r, g, b] = tag.rgb();
        Color32::from_rgb(r, g, b)
    }
}

/// Applies the selected `ThemeKind` and `UiDensity` to the `egui::Context` and returns the palette.
pub fn apply_theme(ctx: &egui::Context, theme: ThemeKind, density: UiDensity) -> ThemePalette {
    let p = ThemePalette::from_theme(theme);
    let mut visuals = if theme.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg_primary;
    visuals.window_fill = p.bg_elevated;
    visuals.extreme_bg_color = p.bg_secondary;
    visuals.faint_bg_color = p.bg_secondary;
    visuals.selection.bg_fill = p.bg_selected;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.noninteractive.bg_fill = p.bg_secondary;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.bg_fill = p.bg_selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.window_corner_radius = CornerRadius::same(8);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    let [sx, sy] = density.spacing();
    style.spacing.item_spacing = egui::vec2(sx, sy);
    let pad = density.padding() as i8;
    style.spacing.window_margin = egui::Margin::same(pad);
    style.text_styles.insert(
        TextStyle::Body,
        FontId::proportional(density.font_size()),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::proportional(density.font_size()),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::monospace(density.mono_font_size()),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::proportional((density.font_size() - 2.0).max(10.5)),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::proportional(density.font_size() + 3.0),
    );
    ctx.set_style(style);
    p
}
