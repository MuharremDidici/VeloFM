use crate::model::{AppConfig, GitFileStatus, TagColor, ThemeKind, UiDensity, UiStyle};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Shadow,
    Stroke, TextStyle, Visuals,
};
use std::sync::Arc;

/// Semantic color palette & architectural geometry tokens for all 12 themes x 4 UI styles.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub style: UiStyle,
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
        Self::from_theme_styled(theme, UiStyle::ModernFluent)
    }

    pub fn from_theme_styled(theme: ThemeKind, style: UiStyle) -> Self {
        let mut palette = match theme {
            ThemeKind::ObsidianDark => Self {
                style: UiStyle::ModernFluent,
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
            ThemeKind::CatppuccinMocha => Self {
                style: UiStyle::ModernFluent,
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
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x2E, 0x34, 0x40),
                bg_secondary: Color32::from_rgb(0x27, 0x2C, 0x36),
                bg_elevated: Color32::from_rgb(0x3B, 0x42, 0x52),
                bg_recessed: Color32::from_rgb(0x22, 0x27, 0x30),
                bg_hover: Color32::from_rgb(0x43, 0x4C, 0x5E),
                bg_selected: Color32::from_rgb(0x4C, 0x56, 0x6A),
                border: Color32::from_rgb(0x4A, 0x54, 0x68),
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
            ThemeKind::TokyoNight => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x1A, 0x1B, 0x26),
                bg_secondary: Color32::from_rgb(0x16, 0x16, 0x1E),
                bg_elevated: Color32::from_rgb(0x24, 0x28, 0x3B),
                bg_recessed: Color32::from_rgb(0x11, 0x12, 0x1A),
                bg_hover: Color32::from_rgb(0x29, 0x2E, 0x42),
                bg_selected: Color32::from_rgb(0x2D, 0x3F, 0x76),
                border: Color32::from_rgb(0x36, 0x3D, 0x59),
                border_strong: Color32::from_rgb(0x50, 0x5A, 0x80),
                border_subtle: Color32::from_rgb(0x23, 0x26, 0x37),
                text_primary: Color32::from_rgb(0xC0, 0xCA, 0xF5),
                text_secondary: Color32::from_rgb(0xA9, 0xB1, 0xD6),
                text_muted: Color32::from_rgb(0x8C, 0x95, 0xBA),
                accent: Color32::from_rgb(0x7A, 0xA2, 0xF7),
                accent_hover: Color32::from_rgb(0x89, 0xB4, 0xFA),
                accent_fg: Color32::from_rgb(0x11, 0x12, 0x1A),
                success: Color32::from_rgb(0x9E, 0xCE, 0x6A),
                warning: Color32::from_rgb(0xE0, 0xAF, 0x68),
                error: Color32::from_rgb(0xF7, 0x76, 0x8E),
                error_fg: Color32::from_rgb(0x11, 0x12, 0x1A),
                info: Color32::from_rgb(0x7D, 0xCF, 0xFF),
            },
            ThemeKind::Dracula => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x28, 0x2A, 0x36),
                bg_secondary: Color32::from_rgb(0x21, 0x22, 0x2C),
                bg_elevated: Color32::from_rgb(0x34, 0x37, 0x46),
                bg_recessed: Color32::from_rgb(0x19, 0x1A, 0x21),
                bg_hover: Color32::from_rgb(0x3D, 0x41, 0x54),
                bg_selected: Color32::from_rgb(0x44, 0x47, 0x5A),
                border: Color32::from_rgb(0x4A, 0x4E, 0x64),
                border_strong: Color32::from_rgb(0x62, 0x72, 0xA4),
                border_subtle: Color32::from_rgb(0x2F, 0x31, 0x40),
                text_primary: Color32::from_rgb(0xF8, 0xF8, 0xF2),
                text_secondary: Color32::from_rgb(0xC6, 0xCB, 0xE0),
                text_muted: Color32::from_rgb(0xA0, 0xA6, 0xC4),
                accent: Color32::from_rgb(0xBD, 0x93, 0xF9),
                accent_hover: Color32::from_rgb(0xD2, 0xB1, 0xFC),
                accent_fg: Color32::from_rgb(0x19, 0x1A, 0x21),
                success: Color32::from_rgb(0x50, 0xFA, 0x7B),
                warning: Color32::from_rgb(0xF1, 0xFA, 0x8C),
                error: Color32::from_rgb(0xFF, 0x55, 0x55),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x8B, 0xE9, 0xFD),
            },
            ThemeKind::GruvboxDark => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x1D, 0x20, 0x21),
                bg_secondary: Color32::from_rgb(0x28, 0x28, 0x28),
                bg_elevated: Color32::from_rgb(0x32, 0x30, 0x2F),
                bg_recessed: Color32::from_rgb(0x14, 0x16, 0x17),
                bg_hover: Color32::from_rgb(0x3C, 0x38, 0x36),
                bg_selected: Color32::from_rgb(0x50, 0x49, 0x45),
                border: Color32::from_rgb(0x50, 0x49, 0x45),
                border_strong: Color32::from_rgb(0x66, 0x5C, 0x54),
                border_subtle: Color32::from_rgb(0x3A, 0x35, 0x32),
                text_primary: Color32::from_rgb(0xEB, 0xDB, 0xB2),
                text_secondary: Color32::from_rgb(0xD5, 0xC4, 0xA1),
                text_muted: Color32::from_rgb(0xB4, 0xA6, 0x93),
                accent: Color32::from_rgb(0xFE, 0x80, 0x19),
                accent_hover: Color32::from_rgb(0xFA, 0xBD, 0x2F),
                accent_fg: Color32::from_rgb(0x14, 0x16, 0x17),
                success: Color32::from_rgb(0xB8, 0xBB, 0x26),
                warning: Color32::from_rgb(0xFA, 0xBD, 0x2F),
                error: Color32::from_rgb(0xFB, 0x49, 0x34),
                error_fg: Color32::from_rgb(0x14, 0x16, 0x17),
                info: Color32::from_rgb(0x83, 0xA5, 0x98),
            },
            ThemeKind::RosePine => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x19, 0x17, 0x24),
                bg_secondary: Color32::from_rgb(0x1F, 0x1D, 0x2E),
                bg_elevated: Color32::from_rgb(0x26, 0x23, 0x3A),
                bg_recessed: Color32::from_rgb(0x12, 0x10, 0x1B),
                bg_hover: Color32::from_rgb(0x2E, 0x2A, 0x45),
                bg_selected: Color32::from_rgb(0x39, 0x35, 0x52),
                border: Color32::from_rgb(0x40, 0x3D, 0x52),
                border_strong: Color32::from_rgb(0x5A, 0x56, 0x72),
                border_subtle: Color32::from_rgb(0x2A, 0x27, 0x3F),
                text_primary: Color32::from_rgb(0xE0, 0xDE, 0xF4),
                text_secondary: Color32::from_rgb(0xB8, 0xB4, 0xD0),
                text_muted: Color32::from_rgb(0x9B, 0x96, 0xB6),
                accent: Color32::from_rgb(0xC4, 0xA7, 0xE7),
                accent_hover: Color32::from_rgb(0xEB, 0xBC, 0xBA),
                accent_fg: Color32::from_rgb(0x12, 0x10, 0x1B),
                success: Color32::from_rgb(0x9C, 0xCF, 0xD8),
                warning: Color32::from_rgb(0xF6, 0xC1, 0x77),
                error: Color32::from_rgb(0xEB, 0x6F, 0x92),
                error_fg: Color32::from_rgb(0x12, 0x10, 0x1B),
                info: Color32::from_rgb(0x7C, 0xC4, 0xD4),
            },
            ThemeKind::MidnightEmerald => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0x0B, 0x12, 0x11),
                bg_secondary: Color32::from_rgb(0x10, 0x1A, 0x18),
                bg_elevated: Color32::from_rgb(0x17, 0x26, 0x23),
                bg_recessed: Color32::from_rgb(0x07, 0x0D, 0x0C),
                bg_hover: Color32::from_rgb(0x1F, 0x33, 0x2F),
                bg_selected: Color32::from_rgb(0x19, 0x45, 0x3D),
                border: Color32::from_rgb(0x27, 0x3D, 0x38),
                border_strong: Color32::from_rgb(0x3D, 0x5C, 0x55),
                border_subtle: Color32::from_rgb(0x1C, 0x2C, 0x28),
                text_primary: Color32::from_rgb(0xE6, 0xF4, 0xF1),
                text_secondary: Color32::from_rgb(0xA6, 0xC8, 0xC0),
                text_muted: Color32::from_rgb(0x82, 0xA6, 0x9E),
                accent: Color32::from_rgb(0x2D, 0xD4, 0xBF),
                accent_hover: Color32::from_rgb(0x5E, 0xEA, 0xD4),
                accent_fg: Color32::from_rgb(0x07, 0x0D, 0x0C),
                success: Color32::from_rgb(0x34, 0xD3, 0x99),
                warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
                error: Color32::from_rgb(0xF8, 0x71, 0x71),
                error_fg: Color32::from_rgb(0x07, 0x0D, 0x0C),
                info: Color32::from_rgb(0x38, 0xBD, 0xF8),
            },
            ThemeKind::FluentLight => Self {
                style: UiStyle::ModernFluent,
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
            ThemeKind::CatppuccinLatte => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0xEF, 0xF1, 0xF5),
                bg_secondary: Color32::from_rgb(0xE6, 0xE9, 0xEF),
                bg_elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_recessed: Color32::from_rgb(0xDC, 0xE0, 0xE8),
                bg_hover: Color32::from_rgb(0xDC, 0xE0, 0xE8),
                bg_selected: Color32::from_rgb(0xCC, 0xD5, 0xF0),
                border: Color32::from_rgb(0xBC, 0xC0, 0xCC),
                border_strong: Color32::from_rgb(0x8C, 0x8F, 0xA1),
                border_subtle: Color32::from_rgb(0xD5, 0xD9, 0xE2),
                text_primary: Color32::from_rgb(0x2A, 0x2C, 0x3E),
                text_secondary: Color32::from_rgb(0x43, 0x46, 0x5E),
                text_muted: Color32::from_rgb(0x4D, 0x51, 0x6B),
                accent: Color32::from_rgb(0x1E, 0x66, 0xF5),
                accent_hover: Color32::from_rgb(0x3B, 0x7B, 0xFA),
                accent_fg: Color32::WHITE,
                success: Color32::from_rgb(0x40, 0xA0, 0x2B),
                warning: Color32::from_rgb(0xDF, 0x8E, 0x1D),
                error: Color32::from_rgb(0xD2, 0x0F, 0x39),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x04, 0xA5, 0xE5),
            },
            ThemeKind::SolarizedLight => Self {
                style: UiStyle::ModernFluent,
                bg_primary: Color32::from_rgb(0xFD, 0xF6, 0xE3),
                bg_secondary: Color32::from_rgb(0xEE, 0xE8, 0xD5),
                bg_elevated: Color32::from_rgb(0xFF, 0xFD, 0xF5),
                bg_recessed: Color32::from_rgb(0xE5, 0xDE, 0xC9),
                bg_hover: Color32::from_rgb(0xE3, 0xDC, 0xC6),
                bg_selected: Color32::from_rgb(0xD3, 0xE2, 0xEC),
                border: Color32::from_rgb(0xCB, 0xC2, 0xAC),
                border_strong: Color32::from_rgb(0x93, 0xA1, 0xA1),
                border_subtle: Color32::from_rgb(0xE4, 0xDD, 0xC8),
                text_primary: Color32::from_rgb(0x07, 0x36, 0x42),
                text_secondary: Color32::from_rgb(0x3B, 0x53, 0x59),
                text_muted: Color32::from_rgb(0x46, 0x5F, 0x66),
                accent: Color32::from_rgb(0x1E, 0x78, 0xB8),
                accent_hover: Color32::from_rgb(0x26, 0x8B, 0xD2),
                accent_fg: Color32::WHITE,
                success: Color32::from_rgb(0x2F, 0x7A, 0x19),
                warning: Color32::from_rgb(0xB5, 0x89, 0x00),
                error: Color32::from_rgb(0xDC, 0x32, 0x2F),
                error_fg: Color32::WHITE,
                info: Color32::from_rgb(0x2A, 0xA1, 0x98),
            },
            ThemeKind::HighContrast => Self {
                style: UiStyle::ModernFluent,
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
        };
        palette.style = style;
        palette
    }

    pub fn btn_radius(&self) -> u8 {
        match self.style {
            UiStyle::ModernFluent => 7,
            UiStyle::ArcSpatial => 11,
            UiStyle::LinearMinimal => 3,
            UiStyle::BentoCards => 9,
        }
    }

    pub fn input_radius(&self) -> u8 {
        match self.style {
            UiStyle::ModernFluent => 7,
            UiStyle::ArcSpatial => 11,
            UiStyle::LinearMinimal => 3,
            UiStyle::BentoCards => 8,
        }
    }

    pub fn card_radius(&self) -> u8 {
        match self.style {
            UiStyle::ModernFluent => 10,
            UiStyle::ArcSpatial => 16,
            UiStyle::LinearMinimal => 4,
            UiStyle::BentoCards => 12,
        }
    }

    pub fn modal_radius(&self) -> u8 {
        match self.style {
            UiStyle::ModernFluent => 12,
            UiStyle::ArcSpatial => 18,
            UiStyle::LinearMinimal => 6,
            UiStyle::BentoCards => 14,
        }
    }

    pub fn pill_radius(&self) -> u8 {
        match self.style {
            UiStyle::ModernFluent => 8,
            UiStyle::ArcSpatial => 15,
            UiStyle::LinearMinimal => 3,
            UiStyle::BentoCards => 10,
        }
    }

    pub fn floating_islands(&self) -> bool {
        matches!(self.style, UiStyle::ArcSpatial | UiStyle::BentoCards)
    }

    pub fn floating_tabs(&self) -> bool {
        matches!(self.style, UiStyle::ArcSpatial | UiStyle::BentoCards)
    }

    pub fn card_stroke(&self) -> Stroke {
        if self.border == Color32::WHITE {
            return Stroke::new(1.0_f32, Color32::WHITE);
        }
        match self.style {
            UiStyle::ModernFluent => Stroke::new(1.0_f32, with_alpha(self.border, 125)),
            UiStyle::ArcSpatial => Stroke::new(1.0_f32, with_alpha(self.accent, 52)),
            UiStyle::LinearMinimal => Stroke::new(1.0_f32, self.border),
            UiStyle::BentoCards => Stroke::new(1.1_f32, self.border_strong),
        }
    }

    pub fn control_stroke(&self) -> Stroke {
        if self.border == Color32::WHITE {
            Stroke::new(1.0_f32, Color32::WHITE)
        } else if self.style == UiStyle::LinearMinimal {
            Stroke::new(1.0_f32, with_alpha(self.border, 165))
        } else {
            Stroke::new(1.0_f32, with_alpha(self.border, 105))
        }
    }

    /// Returns a subtle translucent tint derived from `accent` for active pills and badges.
    pub fn accent_subtle(&self) -> Color32 {
        with_alpha(self.accent, 28)
    }

    /// Returns a subtle zebra-stripe row tint with minimal luminance shift.
    pub fn bg_zebra(&self) -> Color32 {
        with_alpha(self.bg_secondary, 150)
    }

    /// Builds a palette for `theme`, optionally overriding the accent color and deriving
    /// contrast-safe hover and foreground ink tokens.
    pub fn from_theme_with_accent(theme: ThemeKind, custom_accent: Option<[u8; 3]>) -> Self {
        Self::from_theme_with_options(theme, UiStyle::ModernFluent, custom_accent)
    }

    /// Builds a palette with explicit `theme`, architectural `style`, and optional custom accent.
    pub fn from_theme_with_options(
        theme: ThemeKind,
        style: UiStyle,
        custom_accent: Option<[u8; 3]>,
    ) -> Self {
        let mut p = Self::from_theme_styled(theme, style);
        if let Some([r, g, b]) = custom_accent {
            let accent = Color32::from_rgb(r, g, b);
            p.accent = accent;
            p.accent_hover = derive_hover_accent(accent, theme.is_dark());
            p.accent_fg = contrast_fg(accent);
        }
        p
    }

    /// Builds a palette directly from `AppConfig` (`theme`, `ui_style`, and `custom_accent`).
    pub fn from_config(config: &AppConfig) -> Self {
        Self::from_theme_with_options(config.theme, config.ui_style, config.custom_accent)
    }

    pub fn tag_color(tag: TagColor) -> Color32 {
        let [r, g, b] = tag.rgb();
        Color32::from_rgb(r, g, b)
    }

    /// Semantic badge color for a `GitFileStatus`.
    pub fn git_color(&self, status: GitFileStatus) -> Color32 {
        let is_light = self.bg_primary.r() > 128;
        if is_light {
            match status {
                GitFileStatus::Modified => Color32::from_rgb(0x9A, 0x67, 0x00),
                GitFileStatus::Added => Color32::from_rgb(0x11, 0x73, 0x26),
                GitFileStatus::Untracked => Color32::from_rgb(0x05, 0x50, 0xAE),
                GitFileStatus::Deleted => Color32::from_rgb(0xB6, 0x23, 0x24),
                GitFileStatus::Conflicted => Color32::from_rgb(0xA4, 0x0E, 0x26),
                GitFileStatus::Renamed => Color32::from_rgb(0x66, 0x39, 0xBA),
                GitFileStatus::Ignored => self.text_muted,
                GitFileStatus::Clean => self.success,
            }
        } else {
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
}

/// Applies explicit alpha transparency to an opaque `Color32`.
pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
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
    if palette.floating_islands() {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(palette.card_stroke())
            .corner_radius(CornerRadius::same(palette.card_radius()))
            .outer_margin(Margin {
                left: 6,
                right: 6,
                top: 4,
                bottom: 4,
            })
            .inner_margin(Margin::symmetric(10, 8))
    } else {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(8, 6))
    }
}

/// Top toolbar frame (`bg_secondary` chrome surface with comfortable vertical breathing room).
pub fn toolbar_frame(palette: &ThemePalette, density: UiDensity) -> Frame {
    let v_pad = match density {
        UiDensity::Compact => 3,
        UiDensity::Default => 4,
        UiDensity::Comfortable => 6,
    };
    if palette.floating_islands() {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(palette.card_stroke())
            .corner_radius(CornerRadius::same(palette.card_radius().min(12)))
            .outer_margin(Margin {
                left: 6,
                right: 6,
                top: 6,
                bottom: 2,
            })
            .inner_margin(Margin::symmetric(10, v_pad))
    } else {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(8, v_pad))
    }
}

/// Bottom status bar frame (`bg_secondary` chrome surface).
pub fn status_bar_frame(palette: &ThemePalette) -> Frame {
    if palette.floating_islands() {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(palette.card_stroke())
            .corner_radius(CornerRadius::same(palette.pill_radius()))
            .outer_margin(Margin {
                left: 6,
                right: 6,
                top: 2,
                bottom: 6,
            })
            .inner_margin(Margin::symmetric(10, 3))
    } else {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(8, 2))
    }
}

/// Left navigation sidebar frame (`bg_secondary` chrome surface).
pub fn sidebar_frame(palette: &ThemePalette) -> Frame {
    if palette.style == UiStyle::ArcSpatial {
        Frame::new()
            .fill(Color32::from_rgb(
                ((palette.bg_secondary.r() as u16 * 15 + palette.accent.r() as u16) / 16) as u8,
                ((palette.bg_secondary.g() as u16 * 15 + palette.accent.g() as u16) / 16) as u8,
                ((palette.bg_secondary.b() as u16 * 15 + palette.accent.b() as u16) / 16) as u8,
            ))
            .stroke(palette.card_stroke())
            .corner_radius(CornerRadius::same(palette.card_radius()))
            .outer_margin(Margin {
                left: 8,
                right: 4,
                top: 4,
                bottom: 4,
            })
            .inner_margin(Margin::symmetric(10, 10))
    } else if palette.floating_islands() {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(palette.card_stroke())
            .corner_radius(CornerRadius::same(palette.card_radius()))
            .outer_margin(Margin {
                left: 6,
                right: 2,
                top: 4,
                bottom: 4,
            })
            .inner_margin(Margin::symmetric(10, 10))
    } else {
        Frame::new()
            .fill(palette.bg_secondary)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(8, 8))
    }
}

/// Primary file-list canvas frame (`bg_primary`, or floating elevated island in Spatial/Bento modes).
pub fn canvas_frame(palette: &ThemePalette) -> Frame {
    if palette.style == UiStyle::BentoCards {
        Frame::new()
            .fill(palette.bg_recessed)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(6, 6))
    } else if palette.floating_islands() {
        Frame::new()
            .fill(palette.bg_recessed)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(4, 4))
    } else {
        Frame::new()
            .fill(palette.bg_primary)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::ZERO)
    }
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

/// Applies `AppConfig` theme, architectural style, custom accent, density, and font scale to `egui::Context`.
pub fn apply_theme_from_config(ctx: &egui::Context, config: &AppConfig) -> ThemePalette {
    apply_theme_with_style(
        ctx,
        config.theme,
        config.ui_style,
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
    apply_theme_with_style(
        ctx,
        theme,
        UiStyle::ModernFluent,
        density,
        custom_accent,
        font_scale,
    )
}

/// Applies theme, architectural `UiStyle`, density, optional custom accent color, and UI font scale factor.
pub fn apply_theme_with_style(
    ctx: &egui::Context,
    theme: ThemeKind,
    ui_style: UiStyle,
    density: UiDensity,
    custom_accent: Option<[u8; 3]>,
    font_scale: f32,
) -> ThemePalette {
    let p = ThemePalette::from_theme_with_options(theme, ui_style, custom_accent);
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

    let border_stroke = Stroke::new(1.0_f32, with_alpha(p.border, 150));
    let is_hc = matches!(theme, ThemeKind::HighContrast);
    let btn_radius = CornerRadius::same(p.btn_radius());

    visuals.panel_fill = if p.floating_islands() {
        p.bg_recessed
    } else {
        p.bg_primary
    };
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
        Stroke::new(1.0_f32, p.border_subtle)
    } else {
        Stroke::new(1.0_f32, with_alpha(p.border, 95))
    };
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = btn_radius;

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = with_alpha(p.bg_hover, 125);
    visuals.widgets.inactive.bg_stroke = if is_hc {
        Stroke::new(1.0_f32, p.border_strong)
    } else {
        p.control_stroke()
    };
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = btn_radius;

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, with_alpha(p.accent, 185));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = btn_radius;

    visuals.widgets.active.bg_fill = p.bg_selected;
    visuals.widgets.active.weak_bg_fill = p.bg_selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = btn_radius;

    visuals.widgets.open.bg_fill = p.bg_elevated;
    visuals.widgets.open.weak_bg_fill = p.bg_elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = btn_radius;

    visuals.window_corner_radius = CornerRadius::same(p.modal_radius());
    visuals.window_stroke = border_stroke;
    visuals.menu_corner_radius = CornerRadius::same(p.card_radius().min(12));
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if theme.is_dark() { 155 } else { 42 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 5],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if theme.is_dark() { 130 } else { 32 }),
    };
    visuals.striped = false;

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    let [sx, sy] = density.spacing();
    style.spacing.item_spacing = egui::vec2(sx, sy);
    let pad = density.padding() as i8;
    style.spacing.window_margin = Margin::same(pad);
    style.spacing.button_padding = match density {
        UiDensity::Compact => egui::vec2(10.0, 4.0),
        UiDensity::Default => egui::vec2(13.0, 6.0),
        UiDensity::Comfortable => egui::vec2(16.0, 8.0),
    };
    style.spacing.interact_size.y = match density {
        UiDensity::Compact => 24.0,
        UiDensity::Default => 28.0,
        UiDensity::Comfortable => 32.0,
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
