use crate::model::{AppConfig, GitFileStatus, TagColor, ThemeKind, UiDensity};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Shadow,
    Stroke, TextStyle, Visuals,
};
use std::sync::Arc;

/// Semantic color palette for all 5 VeloFM themes.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_primary: Color32,
    pub bg_secondary: Color32,
    pub bg_elevated: Color32,
    pub bg_recessed: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_fg: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub error_fg: Color32,
    pub info: Color32,
}

impl ThemePalette {
    pub fn from_theme(theme: ThemeKind) -> Self {
        match theme {
            ThemeKind::ObsidianDark => Self {
                bg_primary: Color32::from_rgb(0x0F, 0x11, 0x17),
                bg_secondary: Color32::from_rgb(0x16, 0x19, 0x22),
                bg_elevated: Color32::from_rgb(0x1E, 0x22, 0x2E),
                bg_recessed: Color32::from_rgb(0x12, 0x15, 0x1D),
                bg_hover: Color32::from_rgb(0x25, 0x2A, 0x38),
                bg_selected: Color32::from_rgb(0x23, 0x38, 0x59),
                border: Color32::from_rgb(0x2C, 0x32, 0x42),
                border_strong: Color32::from_rgb(0x43, 0x4C, 0x64),
                border_subtle: Color32::from_rgb(0x22, 0x27, 0x36),
                text_primary: Color32::from_rgb(0xE6, 0xEA, 0xF2),
                text_secondary: Color32::from_rgb(0xA4, 0xAE, 0xC2),
                text_muted: Color32::from_rgb(0x84, 0x90, 0xA8),
                accent: Color32::from_rgb(0x4C, 0x8D, 0xFF),
                accent_hover: Color32::from_rgb(0x6B, 0xA1, 0xFF),
                accent_fg: Color32::WHITE,
                success: Color32::from_rgb(0x3F, 0xB9, 0x50),
                warning: Color32::from_rgb(0xD2, 0x99, 0x22),
                error: Color32::from_rgb(0xF8, 0x51, 0x49),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x58, 0xA6, 0xFF),
            },
            ThemeKind::FluentLight => Self {
                bg_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_secondary: Color32::from_rgb(0xF3, 0xF4, 0xF6),
                bg_elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_recessed: Color32::from_rgb(0xE5, 0xE7, 0xEB),
                bg_hover: Color32::from_rgb(0xE9, 0xEC, 0xF2),
                bg_selected: Color32::from_rgb(0xD6, 0xE6, 0xFF),
                border: Color32::from_rgb(0xD8, 0xDC, 0xE3),
                border_strong: Color32::from_rgb(0x9C, 0xA6, 0xB8),
                border_subtle: Color32::from_rgb(0xE6, 0xE9, 0xEF),
                text_primary: Color32::from_rgb(0x18, 0x1B, 0x22),
                text_secondary: Color32::from_rgb(0x4B, 0x55, 0x65),
                text_muted: Color32::from_rgb(0x5F, 0x69, 0x7B),
                accent: Color32::from_rgb(0x00, 0x67, 0xC0),
                accent_hover: Color32::from_rgb(0x19, 0x75, 0xC5),
                accent_fg: Color32::WHITE,
                success: Color32::from_rgb(0x10, 0x7C, 0x10),
                warning: Color32::from_rgb(0xB8, 0x6E, 0x00),
                error: Color32::from_rgb(0xC4, 0x2B, 0x1C),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x00, 0x78, 0xD4),
            },
            ThemeKind::CatppuccinMocha => Self {
                bg_primary: Color32::from_rgb(0x1E, 0x1E, 0x2E),
                bg_secondary: Color32::from_rgb(0x18, 0x18, 0x25),
                bg_elevated: Color32::from_rgb(0x31, 0x32, 0x44),
                bg_recessed: Color32::from_rgb(0x11, 0x11, 0x1B),
                bg_hover: Color32::from_rgb(0x3B, 0x3E, 0x52),
                bg_selected: Color32::from_rgb(0x3B, 0x42, 0x61),
                border: Color32::from_rgb(0x45, 0x47, 0x5A),
                border_strong: Color32::from_rgb(0x62, 0x66, 0x80),
                border_subtle: Color32::from_rgb(0x2E, 0x30, 0x42),
                text_primary: Color32::from_rgb(0xCD, 0xD6, 0xF4),
                text_secondary: Color32::from_rgb(0xB0, 0xB7, 0xD2),
                text_muted: Color32::from_rgb(0x98, 0x9E, 0xB8),
                accent: Color32::from_rgb(0xCB, 0xA6, 0xF7),
                accent_hover: Color32::from_rgb(0xB4, 0xBE, 0xFE),
                accent_fg: Color32::from_rgb(0x11, 0x11, 0x1B),
                success: Color32::from_rgb(0xA6, 0xE3, 0xA1),
                warning: Color32::from_rgb(0xF9, 0xE2, 0xAF),
                error: Color32::from_rgb(0xF3, 0x8B, 0xA8),
                error_fg: Color32::from_rgb(0x11, 0x11, 0x1B),
                info: Color32::from_rgb(0x89, 0xB4, 0xFA),
            },
            ThemeKind::Nord => Self {
                bg_primary: Color32::from_rgb(0x2E, 0x34, 0x40),
                bg_secondary: Color32::from_rgb(0x27, 0x2C, 0x36),
                bg_elevated: Color32::from_rgb(0x3B, 0x42, 0x52),
                bg_recessed: Color32::from_rgb(0x22, 0x27, 0x30),
                bg_hover: Color32::from_rgb(0x43, 0x4C, 0x5E),
                bg_selected: Color32::from_rgb(0x4C, 0x56, 0x6A),
                border: Color32::from_rgb(0x43, 0x4C, 0x5E),
                border_strong: Color32::from_rgb(0x61, 0x6B, 0x80),
                border_subtle: Color32::from_rgb(0x36, 0x3D, 0x4C),
                text_primary: Color32::from_rgb(0xEC, 0xEF, 0xF4),
                text_secondary: Color32::from_rgb(0xD8, 0xDE, 0xE9),
                text_muted: Color32::from_rgb(0xA5, 0xB0, 0xC4),
                accent: Color32::from_rgb(0x88, 0xC0, 0xD0),
                accent_hover: Color32::from_rgb(0x8F, 0xBC, 0xBB),
                accent_fg: Color32::from_rgb(0x1D, 0x22, 0x2B),
                success: Color32::from_rgb(0xA3, 0xBE, 0x8C),
                warning: Color32::from_rgb(0xEB, 0xCB, 0x8B),
                error: Color32::from_rgb(0xBF, 0x61, 0x6A),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x81, 0xA1, 0xC1),
            },
            ThemeKind::HighContrast => Self {
                bg_primary: Color32::from_rgb(0x00, 0x00, 0x00),
                bg_secondary: Color32::from_rgb(0x0A, 0x0A, 0x0A),
                bg_elevated: Color32::from_rgb(0x12, 0x12, 0x12),
                bg_recessed: Color32::from_rgb(0x05, 0x05, 0x05),
                bg_hover: Color32::from_rgb(0x1F, 0x1F, 0x1F),
                bg_selected: Color32::from_rgb(0x00, 0x3B, 0x73),
                border: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                border_strong: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                border_subtle: Color32::from_rgb(0x4A, 0x4A, 0x4A),
                text_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                text_secondary: Color32::from_rgb(0xE0, 0xE0, 0xE0),
                text_muted: Color32::from_rgb(0xB4, 0xB4, 0xB4),
                accent: Color32::from_rgb(0xFF, 0xFF, 0x00),
                accent_hover: Color32::from_rgb(0xFF, 0xE0, 0x33),
                accent_fg: Color32::BLACK,
                success: Color32::from_rgb(0x00, 0xFF, 0x7F),
                warning: Color32::from_rgb(0xFF, 0xD7, 0x00),
                error: Color32::from_rgb(0xFF, 0x4D, 0x4D),
                error_fg: Color32::BLACK,
                info: Color32::from_rgb(0x1A, 0xEB, 0xFF),
            },
        }
    }

    /// Builds a palette for `theme`, optionally overriding the accent color and deriving
    /// contrast-safe hover and foreground ink tokens.
    pub fn from_theme_with_accent(theme: ThemeKind, custom_accent: Option<[u8; 3]>) -> Self {
        let mut p = Self::from_theme(theme);
        if let Some([r, g, b]) = custom_accent {
            let accent = Color32::from_rgb(r, g, b);
            p.accent = accent;
            p.accent_hover = derive_hover_accent(accent, theme.is_dark());
            p.accent_fg = contrast_fg(accent);
        }
        p
    }

    /// Builds a palette directly from `AppConfig` (`theme` + `custom_accent`).
    pub fn from_config(config: &AppConfig) -> Self {
        Self::from_theme_with_accent(config.theme, config.custom_accent)
    }

    pub fn tag_color(tag: TagColor) -> Color32 {
        let [r, g, b] = tag.rgb();
        Color32::from_rgb(r, g, b)
    }

    /// Semantic badge color for a `GitFileStatus`.
    pub fn git_color(&self, status: GitFileStatus) -> Color32 {
        match status {
            GitFileStatus::Modified => Color32::from_rgb(0xD2, 0x99, 0x22),
            GitFileStatus::Added => Color32::from_rgb(0x3F, 0xB9, 0x50),
            GitFileStatus::Untracked => Color32::from_rgb(0x58, 0xA6, 0xFF),
            GitFileStatus::Deleted => Color32::from_rgb(0xF8, 0x51, 0x49),
            GitFileStatus::Conflicted => Color32::from_rgb(0xFF, 0x4D, 0x4D),
            GitFileStatus::Renamed => Color32::from_rgb(0xBC, 0x8C, 0xFF),
            GitFileStatus::Ignored => self.text_muted,
            GitFileStatus::Clean => self.success,
        }
    }
}

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(c: Color32) -> f32 {
    fn channel(v: u8) -> f32 {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between two opaque colors.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks whichever foreground (`#FFFFFF` or `#11111B`) maximizes contrast against `bg`.
pub fn contrast_fg(bg: Color32) -> Color32 {
    let dark_ink = Color32::from_rgb(0x11, 0x11, 0x1B);
    if contrast_ratio(bg, Color32::WHITE) >= contrast_ratio(bg, dark_ink) {
        Color32::WHITE
    } else {
        dark_ink
    }
}

fn derive_hover_accent(c: Color32, is_dark: bool) -> Color32 {
    let shift = |v: u8, delta: i16| -> u8 { (v as i16 + delta).clamp(0, 255) as u8 };
    let delta = if is_dark { 24 } else { -20 };
    Color32::from_rgb(
        shift(c.r(), delta),
        shift(c.g(), delta),
        shift(c.b(), delta),
    )
}

/// Chrome panel frame (`bg_secondary` surface) for sidebars, preview panels, and drawers.
pub fn panel_frame(palette: &ThemePalette) -> Frame {
    Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(8, 6))
}

/// Top toolbar frame (`bg_secondary` chrome surface with compact vertical padding).
pub fn toolbar_frame(palette: &ThemePalette, density: UiDensity) -> Frame {
    let v_pad = match density {
        UiDensity::Compact => 2,
        UiDensity::Default => 3,
        UiDensity::Comfortable => 4,
    };
    Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(8, v_pad))
}

/// Bottom status bar frame (`bg_secondary` chrome surface).
pub fn status_bar_frame(palette: &ThemePalette) -> Frame {
    Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(8, 2))
}

/// Left navigation sidebar frame (`bg_secondary` chrome surface).
pub fn sidebar_frame(palette: &ThemePalette) -> Frame {
    Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(8, 8))
}

/// Primary file-list canvas frame (`bg_primary` with zero outer padding).
pub fn canvas_frame(palette: &ThemePalette) -> Frame {
    Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::ZERO)
}

/// Loads Windows system fonts (`segoeui.ttf`, `consola.ttf`, `seguisym.ttf`) into `egui::FontDefinitions`
/// so Turkish characters (`ğüşiöçĞÜŞİÖÇ`) and Unicode symbols render crisply without tofu boxes.
pub fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoeui".to_owned());
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "consola".to_owned());
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts
            .font_data
            .insert("seguisym".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.push("seguisym".to_owned());
        }
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.push("seguisym".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

/// Applies the selected `ThemeKind` and `UiDensity` to the `egui::Context` and returns the palette.
pub fn apply_theme(ctx: &egui::Context, theme: ThemeKind, density: UiDensity) -> ThemePalette {
    apply_theme_with_options(ctx, theme, density, None, 1.0)
}

/// Applies `AppConfig` theme, custom accent, density, and font scale to `egui::Context`.
pub fn apply_theme_from_config(ctx: &egui::Context, config: &AppConfig) -> ThemePalette {
    apply_theme_with_options(
        ctx,
        config.theme,
        config.density,
        config.custom_accent,
        config.font_scale,
    )
}

/// Applies theme, density, optional custom accent color, and UI font scale factor.
pub fn apply_theme_with_options(
    ctx: &egui::Context,
    theme: ThemeKind,
    density: UiDensity,
    custom_accent: Option<[u8; 3]>,
    font_scale: f32,
) -> ThemePalette {
    let p = ThemePalette::from_theme_with_accent(theme, custom_accent);
    let scale = if font_scale.is_finite() {
        font_scale.clamp(0.85, 1.35)
    } else {
        1.0
    };
    let mut visuals = if theme.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    let border_stroke = Stroke::new(1.0_f32, p.border);
    let is_hc = matches!(theme, ThemeKind::HighContrast);

    visuals.panel_fill = p.bg_primary;
    visuals.window_fill = p.bg_elevated;
    visuals.extreme_bg_color = p.bg_recessed;
    visuals.faint_bg_color = p.bg_secondary;
    visuals.code_bg_color = p.bg_secondary;
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.error;

    visuals.selection.bg_fill = p.bg_selected;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    visuals.widgets.noninteractive.bg_fill = p.bg_secondary;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_secondary;
    visuals.widgets.noninteractive.bg_stroke = if is_hc {
        // Keep subtle table/divider lines in High Contrast so grids do not strobe white.
        Stroke::new(1.0_f32, p.border_subtle)
    } else {
        border_stroke
    };
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_secondary;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = p.bg_selected;
    visuals.widgets.active.weak_bg_fill = p.bg_selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    visuals.widgets.open.bg_fill = p.bg_elevated;
    visuals.widgets.open.weak_bg_fill = p.bg_elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(5);

    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = border_stroke;
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if theme.is_dark() { 140 } else { 40 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if theme.is_dark() { 120 } else { 32 }),
    };
    visuals.striped = true;

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    let [sx, sy] = density.spacing();
    style.spacing.item_spacing = egui::vec2(sx, sy);
    let pad = density.padding() as i8;
    style.spacing.window_margin = Margin::same(pad);
    style.spacing.button_padding = match density {
        UiDensity::Compact => egui::vec2(6.0, 2.0),
        UiDensity::Default => egui::vec2(8.0, 4.0),
        UiDensity::Comfortable => egui::vec2(12.0, 6.0),
    };
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.handle_min_length = 28.0;
    style.spacing.scroll.bar_inner_margin = 2.0;

    let body_size = (density.font_size() * scale).clamp(10.5, 22.0);
    let mono_size = (density.mono_font_size() * scale).clamp(10.0, 21.0);
    let small_size = ((body_size - 2.0).max(10.0)).clamp(10.0, 18.0);
    let heading_size = (body_size + 3.0).clamp(13.0, 26.0);

    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(body_size));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(body_size));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(mono_size));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(small_size));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(heading_size));

    let target_egui_theme = if theme.is_dark() {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(target_egui_theme);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style(style);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_meet_wcag_aa_text_contrast() {
        for theme in ThemeKind::ALL {
            let p = ThemePalette::from_theme(theme);
            for bg in [p.bg_primary, p.bg_secondary, p.bg_elevated] {
                assert!(
                    contrast_ratio(p.text_primary, bg) >= 7.0,
                    "{theme:?} text_primary contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_secondary, bg) >= 4.5,
                    "{theme:?} text_secondary contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_muted, bg) >= 4.5,
                    "{theme:?} text_muted contrast too low: {}",
                    contrast_ratio(p.text_muted, bg)
                );
            }
            assert!(
                contrast_ratio(p.accent_fg, p.accent) >= 3.0,
                "{theme:?} accent_fg contrast too low: {}",
                contrast_ratio(p.accent_fg, p.accent)
            );
            assert_ne!(p.bg_hover, p.border, "{theme:?} bg_hover == border");
        }
    }

    #[test]
    fn custom_accent_updates_hover_and_contrast_fg() {
        let light_accent = ThemePalette::from_theme_with_accent(
            ThemeKind::ObsidianDark,
            Some([250, 220, 60]),
        );
        assert_eq!(light_accent.accent, Color32::from_rgb(250, 220, 60));
        assert!(contrast_ratio(light_accent.accent_fg, light_accent.accent) >= 4.5);

        let dark_accent = ThemePalette::from_theme_with_accent(
            ThemeKind::FluentLight,
            Some([30, 60, 160]),
        );
        assert_eq!(dark_accent.accent_fg, Color32::WHITE);
    }

    #[test]
    fn font_scale_scales_text_styles() {
        let ctx = egui::Context::default();
        let _ = apply_theme_with_options(&ctx, ThemeKind::ObsidianDark, UiDensity::Default, None, 1.2);
        let scaled_body = ctx
            .style()
            .text_styles
            .get(&TextStyle::Body)
            .map(|f| f.size)
            .unwrap_or(0.0);
        assert!((scaled_body - UiDensity::Default.font_size() * 1.2).abs() < 0.01);
    }
}
