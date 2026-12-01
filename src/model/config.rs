use crate::model::entry::{SortColumn, SortDirection, TagColor, ViewMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Built-in application visual themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    #[default]
    ObsidianDark,
    FluentLight,
    CatppuccinMocha,
    Nord,
    HighContrast,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 5] = [
        ThemeKind::ObsidianDark,
        ThemeKind::FluentLight,
        ThemeKind::CatppuccinMocha,
        ThemeKind::Nord,
        ThemeKind::HighContrast,
    ];

    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" | "obsidian" | "obsidian-dark" => Some(Self::ObsidianDark),
            "light" | "fluent" | "fluent-light" => Some(Self::FluentLight),
            "mocha" | "catppuccin" | "catppuccin-mocha" => Some(Self::CatppuccinMocha),
            "nord" => Some(Self::Nord),
            "hc" | "high-contrast" | "high_contrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::FluentLight)
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::ObsidianDark => "theme.dark",
            Self::FluentLight => "theme.light",
            Self::CatppuccinMocha => "theme.mocha",
            Self::Nord => "theme.nord",
            Self::HighContrast => "theme.hc",
        }
    }
}

/// UI spacing and typography density scales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiDensity {
    Compact,
    #[default]
    Default,
    Comfortable,
}

impl UiDensity {
    pub const ALL: [UiDensity; 3] = [
        UiDensity::Compact,
        UiDensity::Default,
        UiDensity::Comfortable,
    ];

    pub fn row_height(self) -> f32 {
        match self {
            Self::Compact => 22.0,
            Self::Default => 28.0,
            Self::Comfortable => 36.0,
        }
    }

    pub fn toolbar_height(self) -> f32 {
        match self {
            Self::Compact => 34.0,
            Self::Default => 40.0,
            Self::Comfortable => 46.0,
        }
    }

    pub fn font_size(self) -> f32 {
        match self {
            Self::Compact => 12.5,
            Self::Default => 13.5,
            Self::Comfortable => 15.0,
        }
    }

    pub fn mono_font_size(self) -> f32 {
        match self {
            Self::Compact => 12.0,
            Self::Default => 13.0,
            Self::Comfortable => 14.5,
        }
    }

    pub fn grid_tile_size(self) -> [f32; 2] {
        match self {
            Self::Compact => [88.0, 96.0],
            Self::Default => [106.0, 116.0],
            Self::Comfortable => [130.0, 142.0],
        }
    }

    pub fn spacing(self) -> [f32; 2] {
        match self {
            Self::Compact => [4.0, 2.0],
            Self::Default => [6.0, 4.0],
            Self::Comfortable => [10.0, 6.0],
        }
    }

    pub fn padding(self) -> f32 {
        match self {
            Self::Compact => 4.0,
            Self::Default => 8.0,
            Self::Comfortable => 12.0,
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Compact => "density.compact",
            Self::Default => "density.default",
            Self::Comfortable => "density.comfortable",
        }
    }
}

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    En,
    Tr,
}

impl Language {
    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => Some(Self::En),
            "tr" | "tur" | "turkish" | "türkçe" => Some(Self::Tr),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Tr => "tr",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Tr => "Türkçe",
        }
    }
}

/// Saved state of a single tab.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub path: PathBuf,
    pub title: String,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub view_mode: ViewMode,
}

/// Saved state of a pane's tabs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaneSnapshot {
    pub tabs: Vec<TabSnapshot>,
    pub active_tab: usize,
}

/// Named workspace snapshot restoring dual-pane layout and open tabs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub name: String,
    pub dual_pane: bool,
    pub show_preview: bool,
    pub active_pane: usize,
    pub left_pane: PaneSnapshot,
    pub right_pane: PaneSnapshot,
}

/// User-pinned sidebar shortcut.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedItem {
    pub label: String,
    pub path: PathBuf,
}

/// Persistent user preferences and saved workspaces.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeKind,
    pub density: UiDensity,
    pub language: Language,
    pub dual_pane: bool,
    pub show_preview: bool,
    pub show_hidden: bool,
    pub show_extensions: bool,
    pub folders_first: bool,
    pub confirm_delete: bool,
    pub default_view_mode: ViewMode,
    pub pinned: Vec<PinnedItem>,
    pub tags: HashMap<PathBuf, TagColor>,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub recent_paths: Vec<PathBuf>,
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeKind::ObsidianDark,
            density: UiDensity::Default,
            language: Language::En,
            dual_pane: false,
            show_preview: false,
            show_hidden: false,
            show_extensions: true,
            folders_first: true,
            confirm_delete: true,
            default_view_mode: ViewMode::Details,
            pinned: Vec::new(),
            tags: HashMap::new(),
            workspaces: Vec::new(),
            recent_paths: Vec::new(),
            window_width: 1360.0,
            window_height: 840.0,
        }
    }
}

/// Returns the default configuration file path under `%APPDATA%/velofm/config.toml`.
pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("velofm")
        .join("config.toml")
}

/// Loads configuration from disk, returning `AppConfig::default()` if missing or invalid.
pub fn load_config() -> AppConfig {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(raw) => toml::from_str(&raw).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

/// Persists configuration atomically to disk.
pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_toml() {
        let cfg = AppConfig {
            theme: ThemeKind::CatppuccinMocha,
            language: Language::Tr,
            density: UiDensity::Compact,
            ..Default::default()
        };
        let raw = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: AppConfig = toml::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.theme, ThemeKind::CatppuccinMocha);
        assert_eq!(parsed.language, Language::Tr);
        assert_eq!(parsed.density, UiDensity::Compact);
    }
}
