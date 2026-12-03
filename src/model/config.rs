use crate::model::entry::{
    SavedNetworkLocation, SortColumn, SortDirection, TagColor, ViewMode,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Built-in application visual themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    #[default]
    ObsidianDark,
    CatppuccinMocha,
    Nord,
    TokyoNight,
    Dracula,
    GruvboxDark,
    RosePine,
    MidnightEmerald,
    FluentLight,
    CatppuccinLatte,
    SolarizedLight,
    HighContrast,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 12] = [
        ThemeKind::ObsidianDark,
        ThemeKind::CatppuccinMocha,
        ThemeKind::Nord,
        ThemeKind::TokyoNight,
        ThemeKind::Dracula,
        ThemeKind::GruvboxDark,
        ThemeKind::RosePine,
        ThemeKind::MidnightEmerald,
        ThemeKind::FluentLight,
        ThemeKind::CatppuccinLatte,
        ThemeKind::SolarizedLight,
        ThemeKind::HighContrast,
    ];

    pub const DARK_THEMES: [ThemeKind; 8] = [
        ThemeKind::ObsidianDark,
        ThemeKind::CatppuccinMocha,
        ThemeKind::Nord,
        ThemeKind::TokyoNight,
        ThemeKind::Dracula,
        ThemeKind::GruvboxDark,
        ThemeKind::RosePine,
        ThemeKind::MidnightEmerald,
    ];

    pub const LIGHT_THEMES: [ThemeKind; 3] = [
        ThemeKind::FluentLight,
        ThemeKind::CatppuccinLatte,
        ThemeKind::SolarizedLight,
    ];

    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" | "obsidian" | "obsidian-dark" => Some(Self::ObsidianDark),
            "light" | "fluent" | "fluent-light" => Some(Self::FluentLight),
            "mocha" | "catppuccin" | "catppuccin-mocha" => Some(Self::CatppuccinMocha),
            "nord" => Some(Self::Nord),
            "tokyo" | "tokyo-night" | "tokyonight" => Some(Self::TokyoNight),
            "dracula" => Some(Self::Dracula),
            "gruvbox" | "gruvbox-dark" => Some(Self::GruvboxDark),
            "rose" | "rose-pine" | "rosepine" => Some(Self::RosePine),
            "emerald" | "midnight" | "midnight-emerald" => Some(Self::MidnightEmerald),
            "latte" | "catppuccin-latte" => Some(Self::CatppuccinLatte),
            "solarized" | "solarized-light" => Some(Self::SolarizedLight),
            "hc" | "high-contrast" | "high_contrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::FluentLight | Self::CatppuccinLatte | Self::SolarizedLight
        )
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::ObsidianDark => "theme.dark",
            Self::CatppuccinMocha => "theme.mocha",
            Self::Nord => "theme.nord",
            Self::TokyoNight => "theme.tokyo_night",
            Self::Dracula => "theme.dracula",
            Self::GruvboxDark => "theme.gruvbox",
            Self::RosePine => "theme.rose_pine",
            Self::MidnightEmerald => "theme.midnight_emerald",
            Self::FluentLight => "theme.light",
            Self::CatppuccinLatte => "theme.latte",
            Self::SolarizedLight => "theme.solarized_light",
            Self::HighContrast => "theme.hc",
        }
    }
}

/// Architectural visual design style governing geometry, surfaces, and tab/island layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiStyle {
    #[default]
    ModernFluent,
    ArcSpatial,
    LinearMinimal,
    BentoCards,
}

impl UiStyle {
    pub const ALL: [UiStyle; 4] = [
        UiStyle::ModernFluent,
        UiStyle::ArcSpatial,
        UiStyle::LinearMinimal,
        UiStyle::BentoCards,
    ];

    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fluent" | "modern" | "modern-fluent" | "win11" => Some(Self::ModernFluent),
            "arc" | "spatial" | "glass" | "arc-spatial" => Some(Self::ArcSpatial),
            "linear" | "minimal" | "linear-minimal" => Some(Self::LinearMinimal),
            "bento" | "cards" | "bento-cards" => Some(Self::BentoCards),
            _ => None,
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::ModernFluent => "style.fluent",
            Self::ArcSpatial => "style.arc",
            Self::LinearMinimal => "style.linear",
            Self::BentoCards => "style.bento",
        }
    }

    pub fn desc_key(self) -> &'static str {
        match self {
            Self::ModernFluent => "style.fluent.desc",
            Self::ArcSpatial => "style.arc.desc",
            Self::LinearMinimal => "style.linear.desc",
            Self::BentoCards => "style.bento.desc",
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
            Self::Compact => [96.0, 108.0],
            Self::Default => [116.0, 128.0],
            Self::Comfortable => [138.0, 150.0],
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

/// Behavior when launching VeloFM without an explicit CLI `--dir` path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StartupMode {
    #[default]
    LastSession,
    Home,
    CustomPath,
    Workspace,
}

impl StartupMode {
    pub const ALL: [StartupMode; 4] = [
        StartupMode::LastSession,
        StartupMode::Home,
        StartupMode::CustomPath,
        StartupMode::Workspace,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::LastSession => "settings.startup.last_session",
            Self::Home => "settings.startup.home",
            Self::CustomPath => "settings.startup.custom_path",
            Self::Workspace => "settings.startup.workspace",
        }
    }
}

/// Mouse click activation behavior in file views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClickMode {
    #[default]
    DoubleClick,
    SingleClick,
}

impl ClickMode {
    pub const ALL: [ClickMode; 2] = [ClickMode::DoubleClick, ClickMode::SingleClick];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::DoubleClick => "settings.click.double",
            Self::SingleClick => "settings.click.single",
        }
    }
}

/// Action triggered by pressing `Backspace` in a file pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BackspaceAction {
    #[default]
    HistoryBack,
    NavigateUp,
}

impl BackspaceAction {
    pub const ALL: [BackspaceAction; 2] = [BackspaceAction::HistoryBack, BackspaceAction::NavigateUp];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::HistoryBack => "settings.backspace.history_back",
            Self::NavigateUp => "settings.backspace.navigate_up",
        }
    }
}

/// Timestamp formatting style in Details view and Properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DateFormat {
    #[default]
    Iso24h,
    Relative,
    LocalShort,
}

impl DateFormat {
    pub const ALL: [DateFormat; 3] = [
        DateFormat::Iso24h,
        DateFormat::Relative,
        DateFormat::LocalShort,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Iso24h => "settings.date.iso24h",
            Self::Relative => "settings.date.relative",
            Self::LocalShort => "settings.date.local_short",
        }
    }
}

/// Toggleable optional columns in the Details table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetailsColumn {
    Size,
    Kind,
    Modified,
    Attributes,
    Git,
    Tag,
}

impl DetailsColumn {
    pub const ALL: [DetailsColumn; 6] = [
        DetailsColumn::Size,
        DetailsColumn::Kind,
        DetailsColumn::Modified,
        DetailsColumn::Attributes,
        DetailsColumn::Git,
        DetailsColumn::Tag,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Size => "col.size",
            Self::Kind => "col.type",
            Self::Modified => "col.modified",
            Self::Attributes => "props.attributes",
            Self::Git => "col.git",
            Self::Tag => "col.tag",
        }
    }
}

/// Visibility flags for Details table columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailsColumns {
    pub size: bool,
    pub kind: bool,
    pub modified: bool,
    pub attributes: bool,
    pub git: bool,
    pub tag: bool,
}

impl Default for DetailsColumns {
    fn default() -> Self {
        Self {
            size: true,
            kind: true,
            modified: true,
            attributes: true,
            git: true,
            tag: true,
        }
    }
}

impl DetailsColumns {
    pub fn is_visible(self, col: DetailsColumn) -> bool {
        match col {
            DetailsColumn::Size => self.size,
            DetailsColumn::Kind => self.kind,
            DetailsColumn::Modified => self.modified,
            DetailsColumn::Attributes => self.attributes,
            DetailsColumn::Git => self.git,
            DetailsColumn::Tag => self.tag,
        }
    }

    pub fn set_visible(&mut self, col: DetailsColumn, visible: bool) {
        match col {
            DetailsColumn::Size => self.size = visible,
            DetailsColumn::Kind => self.kind = visible,
            DetailsColumn::Modified => self.modified = visible,
            DetailsColumn::Attributes => self.attributes = visible,
            DetailsColumn::Git => self.git = visible,
            DetailsColumn::Tag => self.tag = visible,
        }
    }

    pub fn toggle(&mut self, col: DetailsColumn) {
        let next = !self.is_visible(col);
        self.set_visible(col, next);
    }
}

/// Default file conflict resolution strategy for transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ConflictPolicy {
    #[default]
    Ask,
    OverwriteIfNewer,
    Skip,
    RenameAuto,
}

impl ConflictPolicy {
    pub const ALL: [ConflictPolicy; 4] = [
        ConflictPolicy::Ask,
        ConflictPolicy::OverwriteIfNewer,
        ConflictPolicy::Skip,
        ConflictPolicy::RenameAuto,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Ask => "settings.conflict.ask",
            Self::OverwriteIfNewer => "settings.conflict.overwrite_newer",
            Self::Skip => "settings.conflict.skip",
            Self::RenameAuto => "settings.conflict.rename_auto",
        }
    }
}

/// Default drag-and-drop transfer operation policy when no modifier key is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DragDropPolicy {
    #[default]
    AutoVolume,
    AlwaysCopy,
    AlwaysMove,
}

impl DragDropPolicy {
    pub const ALL: [DragDropPolicy; 3] = [
        DragDropPolicy::AutoVolume,
        DragDropPolicy::AlwaysCopy,
        DragDropPolicy::AlwaysMove,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::AutoVolume => "settings.dnd.auto_volume",
            Self::AlwaysCopy => "settings.dnd.always_copy",
            Self::AlwaysMove => "settings.dnd.always_move",
        }
    }
}

/// Automatic background folder-size calculation policy on directory load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AutoFolderSizeMode {
    #[default]
    Off,
    VisibleSmallOnly,
    Always,
}

impl AutoFolderSizeMode {
    pub const ALL: [AutoFolderSizeMode; 3] = [
        AutoFolderSizeMode::Off,
        AutoFolderSizeMode::VisibleSmallOnly,
        AutoFolderSizeMode::Always,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Off => "settings.folder_sizes.off",
            Self::VisibleSmallOnly => "settings.folder_sizes.visible_small",
            Self::Always => "settings.folder_sizes.always",
        }
    }
}

/// External terminal launcher target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TerminalApp {
    #[default]
    AutoWt,
    PowerShell7,
    WindowsPowerShell,
    Cmd,
    Custom,
}

impl TerminalApp {
    pub const ALL: [TerminalApp; 5] = [
        TerminalApp::AutoWt,
        TerminalApp::PowerShell7,
        TerminalApp::WindowsPowerShell,
        TerminalApp::Cmd,
        TerminalApp::Custom,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::AutoWt => "settings.terminal.auto_wt",
            Self::PowerShell7 => "settings.terminal.pwsh",
            Self::WindowsPowerShell => "settings.terminal.powershell",
            Self::Cmd => "settings.terminal.cmd",
            Self::Custom => "settings.terminal.custom",
        }
    }
}

/// Settings Studio navigation rail categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Appearance,
    Browsing,
    FileOps,
    Performance,
    PreviewTerminal,
    Shortcuts,
    System,
    About,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 9] = [
        SettingsSection::General,
        SettingsSection::Appearance,
        SettingsSection::Browsing,
        SettingsSection::FileOps,
        SettingsSection::Performance,
        SettingsSection::PreviewTerminal,
        SettingsSection::Shortcuts,
        SettingsSection::System,
        SettingsSection::About,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::General => "settings.sec.general",
            Self::Appearance => "settings.sec.appearance",
            Self::Browsing => "settings.sec.browsing",
            Self::FileOps => "settings.sec.file_ops",
            Self::Performance => "settings.sec.performance",
            Self::PreviewTerminal => "settings.sec.preview_terminal",
            Self::Shortcuts => "settings.sec.shortcuts",
            Self::System => "settings.sec.system",
            Self::About => "settings.sec.about",
        }
    }

    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "appearance" | "theme" | "style" => Some(Self::Appearance),
            "browsing" | "views" => Some(Self::Browsing),
            "fileops" | "file-ops" | "safety" => Some(Self::FileOps),
            "performance" | "cache" => Some(Self::Performance),
            "preview" | "terminal" => Some(Self::PreviewTerminal),
            "shortcuts" => Some(Self::Shortcuts),
            "system" => Some(Self::System),
            "about" => Some(Self::About),
            _ => None,
        }
    }
}

/// Unified shortcut grouping shared between Settings -> Shortcuts and Command Palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutCategory {
    Global,
    Navigation,
    Selection,
    FileOps,
    TabsPanes,
    Tools,
    Terminal,
}

impl ShortcutCategory {
    pub const ALL: [ShortcutCategory; 7] = [
        ShortcutCategory::Global,
        ShortcutCategory::Navigation,
        ShortcutCategory::Selection,
        ShortcutCategory::FileOps,
        ShortcutCategory::TabsPanes,
        ShortcutCategory::Tools,
        ShortcutCategory::Terminal,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Global => "shortcut.cat.global",
            Self::Navigation => "shortcut.cat.navigation",
            Self::Selection => "shortcut.cat.selection",
            Self::FileOps => "shortcut.cat.file_ops",
            Self::TabsPanes => "shortcut.cat.tabs_panes",
            Self::Tools => "shortcut.cat.tools",
            Self::Terminal => "shortcut.cat.terminal",
        }
    }
}

/// Canonical keyboard shortcut definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutDef {
    pub id: &'static str,
    pub category: ShortcutCategory,
    pub keys: &'static str,
    pub description_key: &'static str,
}

/// Single source of truth for all VeloFM keyboard shortcuts.
pub const SHORTCUT_REGISTRY: &[ShortcutDef] = &[
    // Global
    ShortcutDef {
        id: "command_palette",
        category: ShortcutCategory::Global,
        keys: "Ctrl+P / Ctrl+Shift+P",
        description_key: "action.command_palette",
    },
    ShortcutDef {
        id: "focus_filter",
        category: ShortcutCategory::Global,
        keys: "Ctrl+F",
        description_key: "shortcut.focus_filter",
    },
    ShortcutDef {
        id: "deep_search",
        category: ShortcutCategory::Global,
        keys: "Ctrl+Shift+F",
        description_key: "tool.search",
    },
    ShortcutDef {
        id: "settings",
        category: ShortcutCategory::Global,
        keys: "Ctrl+,",
        description_key: "action.settings",
    },
    ShortcutDef {
        id: "shortcuts",
        category: ShortcutCategory::Global,
        keys: "F1",
        description_key: "action.shortcuts",
    },
    // Navigation
    ShortcutDef {
        id: "nav_back",
        category: ShortcutCategory::Navigation,
        keys: "Alt+Left / Backspace",
        description_key: "nav.back",
    },
    ShortcutDef {
        id: "nav_forward",
        category: ShortcutCategory::Navigation,
        keys: "Alt+Right",
        description_key: "nav.forward",
    },
    ShortcutDef {
        id: "nav_up",
        category: ShortcutCategory::Navigation,
        keys: "Alt+Up",
        description_key: "nav.up",
    },
    ShortcutDef {
        id: "edit_path",
        category: ShortcutCategory::Navigation,
        keys: "Ctrl+L / Alt+D",
        description_key: "shortcut.edit_path",
    },
    ShortcutDef {
        id: "refresh",
        category: ShortcutCategory::Navigation,
        keys: "Ctrl+R",
        description_key: "nav.refresh",
    },
    ShortcutDef {
        id: "quick_jump",
        category: ShortcutCategory::Navigation,
        keys: "Ctrl+G",
        description_key: "tool.quick_jump",
    },
    ShortcutDef {
        id: "this_pc",
        category: ShortcutCategory::Navigation,
        keys: "Alt+Home",
        description_key: "nav.this_pc",
    },
    ShortcutDef {
        id: "open_selected",
        category: ShortcutCategory::Navigation,
        keys: "Enter",
        description_key: "action.open",
    },
    ShortcutDef {
        id: "open_new_tab",
        category: ShortcutCategory::Navigation,
        keys: "Ctrl+Enter",
        description_key: "action.open_new_tab",
    },
    // Selection
    ShortcutDef {
        id: "move_cursor",
        category: ShortcutCategory::Selection,
        keys: "Arrow Keys",
        description_key: "shortcut.move_cursor",
    },
    ShortcutDef {
        id: "cursor_edge",
        category: ShortcutCategory::Selection,
        keys: "Home / End",
        description_key: "shortcut.cursor_edge",
    },
    ShortcutDef {
        id: "page_nav",
        category: ShortcutCategory::Selection,
        keys: "PageUp / PageDown",
        description_key: "shortcut.page_nav",
    },
    ShortcutDef {
        id: "toggle_cursor_sel",
        category: ShortcutCategory::Selection,
        keys: "Ctrl+Space",
        description_key: "shortcut.toggle_cursor_sel",
    },
    ShortcutDef {
        id: "select_all",
        category: ShortcutCategory::Selection,
        keys: "Ctrl+A",
        description_key: "action.select_all",
    },
    ShortcutDef {
        id: "invert_selection",
        category: ShortcutCategory::Selection,
        keys: "Ctrl+I",
        description_key: "action.invert_selection",
    },
    ShortcutDef {
        id: "clear_or_close",
        category: ShortcutCategory::Selection,
        keys: "Esc",
        description_key: "shortcut.clear_or_close",
    },
    // File Ops
    ShortcutDef {
        id: "clipboard_ops",
        category: ShortcutCategory::FileOps,
        keys: "Ctrl+C / Ctrl+X / Ctrl+V",
        description_key: "shortcut.clipboard_ops",
    },
    ShortcutDef {
        id: "copy_path",
        category: ShortcutCategory::FileOps,
        keys: "Ctrl+Shift+C",
        description_key: "action.copy_path",
    },
    ShortcutDef {
        id: "pane_transfer",
        category: ShortcutCategory::FileOps,
        keys: "F5 / Shift+F6",
        description_key: "shortcut.pane_transfer",
    },
    ShortcutDef {
        id: "rename",
        category: ShortcutCategory::FileOps,
        keys: "F2",
        description_key: "action.rename",
    },
    ShortcutDef {
        id: "delete_ops",
        category: ShortcutCategory::FileOps,
        keys: "Delete / Shift+Delete",
        description_key: "shortcut.delete_ops",
    },
    ShortcutDef {
        id: "new_folder",
        category: ShortcutCategory::FileOps,
        keys: "Ctrl+Shift+N",
        description_key: "action.new_folder",
    },
    ShortcutDef {
        id: "new_file",
        category: ShortcutCategory::FileOps,
        keys: "Ctrl+Alt+N",
        description_key: "action.new_file",
    },
    ShortcutDef {
        id: "undo_redo",
        category: ShortcutCategory::FileOps,
        keys: "Ctrl+Z / Ctrl+Y",
        description_key: "shortcut.undo_redo",
    },
    ShortcutDef {
        id: "properties",
        category: ShortcutCategory::FileOps,
        keys: "Alt+Enter",
        description_key: "action.properties",
    },
    ShortcutDef {
        id: "context_menu",
        category: ShortcutCategory::FileOps,
        keys: "Shift+F10",
        description_key: "shortcut.context_menu",
    },
    // Tabs & Panes
    ShortcutDef {
        id: "new_tab",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+T",
        description_key: "tab.new",
    },
    ShortcutDef {
        id: "close_tab",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+W",
        description_key: "tab.close",
    },
    ShortcutDef {
        id: "reopen_tab",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+Shift+T",
        description_key: "tab.reopen",
    },
    ShortcutDef {
        id: "cycle_tabs",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+Tab / Ctrl+Shift+Tab",
        description_key: "shortcut.cycle_tabs",
    },
    ShortcutDef {
        id: "switch_pane",
        category: ShortcutCategory::TabsPanes,
        keys: "Tab / F6",
        description_key: "shortcut.switch_pane",
    },
    ShortcutDef {
        id: "dual_pane",
        category: ShortcutCategory::TabsPanes,
        keys: "F3 / Ctrl+\\",
        description_key: "action.dual_pane",
    },
    ShortcutDef {
        id: "quick_look",
        category: ShortcutCategory::TabsPanes,
        keys: "Space",
        description_key: "action.quick_look",
    },
    ShortcutDef {
        id: "preview",
        category: ShortcutCategory::TabsPanes,
        keys: "Alt+P",
        description_key: "action.preview",
    },
    ShortcutDef {
        id: "view_modes",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+1 / 2 / 3",
        description_key: "shortcut.view_modes",
    },
    ShortcutDef {
        id: "toggle_hidden",
        category: ShortcutCategory::TabsPanes,
        keys: "Ctrl+H",
        description_key: "action.hidden_files",
    },
    // Tools
    ShortcutDef {
        id: "batch_rename",
        category: ShortcutCategory::Tools,
        keys: "Ctrl+M",
        description_key: "tool.batch_rename",
    },
    ShortcutDef {
        id: "dir_diff",
        category: ShortcutCategory::Tools,
        keys: "Ctrl+D",
        description_key: "tool.dir_diff",
    },
    ShortcutDef {
        id: "toggle_shelf",
        category: ShortcutCategory::Tools,
        keys: "Ctrl+B",
        description_key: "tool.shelf",
    },
    ShortcutDef {
        id: "add_to_shelf",
        category: ShortcutCategory::Tools,
        keys: "Ctrl+Shift+B",
        description_key: "action.add_to_shelf",
    },
    ShortcutDef {
        id: "folder_sizes",
        category: ShortcutCategory::Tools,
        keys: "Alt+Shift+S",
        description_key: "tool.folder_sizes",
    },
    ShortcutDef {
        id: "network_hub",
        category: ShortcutCategory::Tools,
        keys: "Ctrl+Shift+K",
        description_key: "net.hub_title",
    },
    // Terminal
    ShortcutDef {
        id: "toggle_terminal",
        category: ShortcutCategory::Terminal,
        keys: "Ctrl+`",
        description_key: "action.open_terminal",
    },
];

/// Returns the canonical keyboard shortcut registry slice.
pub fn shortcuts_registry() -> &'static [ShortcutDef] {
    SHORTCUT_REGISTRY
}

/// Looks up the display shortcut string by stable shortcut ID.
pub fn shortcut_for_id(id: &str) -> Option<&'static str> {
    SHORTCUT_REGISTRY
        .iter()
        .find(|def| def.id == id)
        .map(|def| def.keys)
}

/// Saved state of a single tab.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSnapshot {
    pub path: PathBuf,
    pub title: String,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub view_mode: ViewMode,
}

impl Default for TabSnapshot {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            title: String::new(),
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            view_mode: ViewMode::Details,
        }
    }
}

/// Saved state of a pane's tabs.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PaneSnapshot {
    pub tabs: Vec<TabSnapshot>,
    pub active_tab: usize,
}

/// Named workspace snapshot restoring dual-pane layout and open tabs.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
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
    // 1. General & Startup
    pub language: Language,
    pub startup_mode: StartupMode,
    pub startup_path: PathBuf,
    pub startup_workspace: String,
    pub restore_tabs_on_startup: bool,
    pub last_session: Option<WorkspaceSnapshot>,
    pub remember_window_size: bool,
    pub single_instance: bool,

    // 2. Appearance
    pub theme: ThemeKind,
    pub ui_style: UiStyle,
    pub custom_accent: Option<[u8; 3]>,
    pub density: UiDensity,
    pub font_scale: f32,
    pub show_folder_icons_color: bool,
    pub show_inline_size_bars: bool,
    pub show_status_latency: bool,
    pub compact_tab_titles: bool,

    // 3. Browsing & Views
    pub default_view_mode: ViewMode,
    pub click_mode: ClickMode,
    pub backspace_action: BackspaceAction,
    pub default_sort_col: SortColumn,
    pub default_sort_dir: SortDirection,
    pub folders_first: bool,
    pub natural_sort: bool,
    pub show_hidden: bool,
    pub show_system_files: bool,
    pub show_extensions: bool,
    pub date_format: DateFormat,
    pub visible_columns: DetailsColumns,
    pub open_archives_internally: bool,

    // 4. File Ops & Safety
    pub confirm_delete: bool,
    pub confirm_permanent_delete: bool,
    pub default_delete_permanent: bool,
    pub default_conflict_policy: ConflictPolicy,
    pub drag_drop_policy: DragDropPolicy,
    pub undo_history_limit: usize,
    pub calculate_dir_size_on_properties: bool,

    // 5. Performance & Cache
    pub enable_thumbnails: bool,
    pub thumbnail_max_file_mb: u64,
    pub thumbnail_cache_capacity: usize,
    pub auto_folder_sizes: AutoFolderSizeMode,
    pub enable_dir_watcher: bool,
    pub watcher_debounce_ms: u64,
    pub enable_git_status: bool,
    pub skip_git_on_network: bool,
    pub skip_cloud_placeholders: bool,

    // 6. Preview & Terminal
    pub preview_max_kb: usize,
    pub preview_markdown_rendered: bool,
    pub preview_hex_fallback: bool,
    pub syntax_theme: String,
    pub external_terminal: TerminalApp,
    pub custom_terminal_command: String,
    pub external_editor: String,
    pub terminal_default_height: f32,

    // 7. Updates
    pub auto_check_updates: bool,
    pub auto_download_updates: bool,
    pub update_include_prereleases: bool,
    pub skipped_update_version: String,
    pub last_update_check_unix: i64,

    // Session & User Data
    pub dual_pane: bool,
    pub show_preview: bool,
    pub pinned: Vec<PinnedItem>,
    pub tags: HashMap<PathBuf, TagColor>,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub saved_network_locations: Vec<SavedNetworkLocation>,
    pub recent_paths: Vec<PathBuf>,
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            // 1. General & Startup
            language: Language::En,
            startup_mode: StartupMode::LastSession,
            startup_path: PathBuf::new(),
            startup_workspace: String::new(),
            restore_tabs_on_startup: true,
            last_session: None,
            remember_window_size: true,
            single_instance: false,

            // 2. Appearance
            theme: ThemeKind::ObsidianDark,
            ui_style: UiStyle::ModernFluent,
            custom_accent: None,
            density: UiDensity::Default,
            font_scale: 1.0,
            show_folder_icons_color: true,
            show_inline_size_bars: true,
            show_status_latency: true,
            compact_tab_titles: false,

            // 3. Browsing & Views
            default_view_mode: ViewMode::Details,
            click_mode: ClickMode::DoubleClick,
            backspace_action: BackspaceAction::HistoryBack,
            default_sort_col: SortColumn::Name,
            default_sort_dir: SortDirection::Ascending,
            folders_first: true,
            natural_sort: true,
            show_hidden: false,
            show_system_files: false,
            show_extensions: true,
            date_format: DateFormat::Iso24h,
            visible_columns: DetailsColumns::default(),
            open_archives_internally: true,

            // 4. File Ops & Safety
            confirm_delete: true,
            confirm_permanent_delete: true,
            default_delete_permanent: false,
            default_conflict_policy: ConflictPolicy::Ask,
            drag_drop_policy: DragDropPolicy::AutoVolume,
            undo_history_limit: 50,
            calculate_dir_size_on_properties: true,

            // 5. Performance & Cache
            enable_thumbnails: true,
            thumbnail_max_file_mb: 25,
            thumbnail_cache_capacity: 240,
            auto_folder_sizes: AutoFolderSizeMode::Off,
            enable_dir_watcher: true,
            watcher_debounce_ms: 120,
            enable_git_status: true,
            skip_git_on_network: true,
            skip_cloud_placeholders: true,

            // 6. Preview & Terminal
            preview_max_kb: 512,
            preview_markdown_rendered: true,
            preview_hex_fallback: true,
            syntax_theme: "base16-ocean.dark".to_string(),
            external_terminal: TerminalApp::AutoWt,
            custom_terminal_command: String::new(),
            external_editor: "code".to_string(),
            terminal_default_height: 280.0,

            // 7. Updates
            auto_check_updates: true,
            auto_download_updates: false,
            update_include_prereleases: false,
            skipped_update_version: String::new(),
            last_update_check_unix: 0,

            // Session & User Data
            dual_pane: false,
            show_preview: false,
            pinned: Vec::new(),
            tags: HashMap::new(),
            workspaces: Vec::new(),
            saved_network_locations: Vec::new(),
            recent_paths: Vec::new(),
            window_width: 1360.0,
            window_height: 840.0,
        }
    }
}

impl AppConfig {
    /// Clamps numeric fields into safe runtime bounds.
    pub fn sanitized(mut self) -> Self {
        if !self.font_scale.is_finite() {
            self.font_scale = 1.0;
        }
        self.font_scale = self.font_scale.clamp(0.85, 1.35);
        self.undo_history_limit = self.undo_history_limit.clamp(10, 500);
        self.watcher_debounce_ms = self.watcher_debounce_ms.clamp(50, 1000);
        self.thumbnail_max_file_mb = self.thumbnail_max_file_mb.clamp(1, 512);
        self.thumbnail_cache_capacity = self.thumbnail_cache_capacity.clamp(16, 2048);
        self.preview_max_kb = self.preview_max_kb.clamp(64, 4096);
        if !self.terminal_default_height.is_finite() {
            self.terminal_default_height = 280.0;
        }
        self.terminal_default_height = self.terminal_default_height.clamp(120.0, 720.0);
        if !self.window_width.is_finite() || self.window_width < 640.0 {
            self.window_width = 1360.0;
        }
        if !self.window_height.is_finite() || self.window_height < 420.0 {
            self.window_height = 840.0;
        }
        if self.syntax_theme.trim().is_empty() {
            self.syntax_theme = "base16-ocean.dark".to_string();
        }
        if self.external_editor.trim().is_empty() {
            self.external_editor = "code".to_string();
        }
        self
    }

    /// Exports this configuration as formatted TOML to `path`.
    pub fn export_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, body.as_bytes())
    }

    /// Imports and validates an `AppConfig` from a TOML file at `path`.
    pub fn import_from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let parsed: AppConfig = toml::from_str(&raw).map_err(|e| e.to_string())?;
        Ok(parsed.sanitized())
    }

    /// Resets only the preferences belonging to `section` back to defaults,
    /// preserving pinned items, tags, workspaces, and unrelated sections.
    pub fn reset_section(&mut self, section: SettingsSection) {
        let def = Self::default();
        match section {
            SettingsSection::General => {
                self.language = def.language;
                self.startup_mode = def.startup_mode;
                self.startup_path = def.startup_path;
                self.startup_workspace = def.startup_workspace;
                self.restore_tabs_on_startup = def.restore_tabs_on_startup;
                self.remember_window_size = def.remember_window_size;
                self.single_instance = def.single_instance;
            }
            SettingsSection::Appearance => {
                self.theme = def.theme;
                self.ui_style = def.ui_style;
                self.custom_accent = def.custom_accent;
                self.density = def.density;
                self.font_scale = def.font_scale;
                self.show_folder_icons_color = def.show_folder_icons_color;
                self.show_inline_size_bars = def.show_inline_size_bars;
                self.show_status_latency = def.show_status_latency;
                self.compact_tab_titles = def.compact_tab_titles;
            }
            SettingsSection::Browsing => {
                self.default_view_mode = def.default_view_mode;
                self.click_mode = def.click_mode;
                self.backspace_action = def.backspace_action;
                self.default_sort_col = def.default_sort_col;
                self.default_sort_dir = def.default_sort_dir;
                self.folders_first = def.folders_first;
                self.natural_sort = def.natural_sort;
                self.show_hidden = def.show_hidden;
                self.show_system_files = def.show_system_files;
                self.show_extensions = def.show_extensions;
                self.date_format = def.date_format;
                self.visible_columns = def.visible_columns;
                self.open_archives_internally = def.open_archives_internally;
            }
            SettingsSection::FileOps => {
                self.confirm_delete = def.confirm_delete;
                self.confirm_permanent_delete = def.confirm_permanent_delete;
                self.default_delete_permanent = def.default_delete_permanent;
                self.default_conflict_policy = def.default_conflict_policy;
                self.drag_drop_policy = def.drag_drop_policy;
                self.undo_history_limit = def.undo_history_limit;
                self.calculate_dir_size_on_properties = def.calculate_dir_size_on_properties;
            }
            SettingsSection::Performance => {
                self.enable_thumbnails = def.enable_thumbnails;
                self.thumbnail_max_file_mb = def.thumbnail_max_file_mb;
                self.thumbnail_cache_capacity = def.thumbnail_cache_capacity;
                self.auto_folder_sizes = def.auto_folder_sizes;
                self.enable_dir_watcher = def.enable_dir_watcher;
                self.watcher_debounce_ms = def.watcher_debounce_ms;
                self.enable_git_status = def.enable_git_status;
                self.skip_git_on_network = def.skip_git_on_network;
                self.skip_cloud_placeholders = def.skip_cloud_placeholders;
            }
            SettingsSection::PreviewTerminal => {
                self.preview_max_kb = def.preview_max_kb;
                self.preview_markdown_rendered = def.preview_markdown_rendered;
                self.preview_hex_fallback = def.preview_hex_fallback;
                self.syntax_theme = def.syntax_theme;
                self.external_terminal = def.external_terminal;
                self.custom_terminal_command = def.custom_terminal_command;
                self.external_editor = def.external_editor;
                self.terminal_default_height = def.terminal_default_height;
            }
            SettingsSection::Shortcuts | SettingsSection::System | SettingsSection::About => {}
        }
    }

    /// Resets all configurable preference sections to defaults while keeping pinned items, tags, and workspaces.
    pub fn reset_all_preferences(&mut self) {
        let def = Self::default();
        for section in [
            SettingsSection::General,
            SettingsSection::Appearance,
            SettingsSection::Browsing,
            SettingsSection::FileOps,
            SettingsSection::Performance,
            SettingsSection::PreviewTerminal,
        ] {
            self.reset_section(section);
        }
        self.auto_check_updates = def.auto_check_updates;
        self.auto_download_updates = def.auto_download_updates;
        self.update_include_prereleases = def.update_include_prereleases;
        self.skipped_update_version = def.skipped_update_version;
    }
}

/// Returns the VeloFM configuration directory (`%APPDATA%/velofm`).
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("velofm")
}

/// Returns the default configuration file path under `%APPDATA%/velofm/config.toml`.
pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// Loads configuration from disk, returning `AppConfig::default()` if missing or invalid.
pub fn load_config() -> AppConfig {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(raw) => toml::from_str::<AppConfig>(&raw)
            .unwrap_or_default()
            .sanitized(),
        Err(_) => AppConfig::default(),
    }
}

/// Persists configuration atomically to disk.
pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    cfg.export_to_path(&path)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    if std::fs::write(&tmp_path, bytes).is_ok() {
        if std::fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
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
            custom_accent: Some([120, 200, 255]),
            font_scale: 1.15,
            click_mode: ClickMode::SingleClick,
            default_conflict_policy: ConflictPolicy::RenameAuto,
            external_terminal: TerminalApp::PowerShell7,
            ..Default::default()
        };
        let raw = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: AppConfig = toml::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.theme, ThemeKind::CatppuccinMocha);
        assert_eq!(parsed.language, Language::Tr);
        assert_eq!(parsed.density, UiDensity::Compact);
        assert_eq!(parsed.custom_accent, Some([120, 200, 255]));
        assert_eq!(parsed.click_mode, ClickMode::SingleClick);
        assert_eq!(parsed.default_conflict_policy, ConflictPolicy::RenameAuto);
        assert_eq!(parsed.external_terminal, TerminalApp::PowerShell7);
    }

    #[test]
    fn legacy_partial_toml_deserializes_with_defaults() {
        let legacy = r#"
theme = "Nord"
density = "Comfortable"
language = "Tr"
dual_pane = true
show_preview = true
show_hidden = true
show_extensions = false
folders_first = false
confirm_delete = false
default_view_mode = "Grid"
window_width = 1440.0
window_height = 900.0
"#;
        let parsed = toml::from_str::<AppConfig>(legacy)
            .expect("legacy parse")
            .sanitized();
        assert_eq!(parsed.theme, ThemeKind::Nord);
        assert_eq!(parsed.language, Language::Tr);
        assert!(parsed.dual_pane);
        assert!(parsed.restore_tabs_on_startup);
        assert_eq!(parsed.font_scale, 1.0);
        assert_eq!(parsed.undo_history_limit, 50);
        assert_eq!(parsed.watcher_debounce_ms, 120);
        assert!(parsed.visible_columns.tag);
    }

    #[test]
    fn reset_section_preserves_user_data_and_other_sections() {
        let mut cfg = AppConfig {
            theme: ThemeKind::Nord,
            font_scale: 1.25,
            show_hidden: true,
            ..Default::default()
        };
        cfg.pinned.push(PinnedItem {
            label: "Docs".into(),
            path: PathBuf::from("C:\\Docs"),
        });

        cfg.reset_section(SettingsSection::Appearance);
        assert_eq!(cfg.theme, ThemeKind::ObsidianDark);
        assert_eq!(cfg.font_scale, 1.0);
        assert!(cfg.show_hidden);
        assert_eq!(cfg.pinned.len(), 1);
    }

    #[test]
    fn shortcut_registry_has_unique_ids_and_keys() {
        let mut ids = std::collections::HashSet::new();
        for def in shortcuts_registry() {
            assert!(ids.insert(def.id), "duplicate shortcut id: {}", def.id);
            assert!(!def.keys.is_empty());
            assert!(!def.description_key.is_empty());
        }
        assert!(shortcuts_registry().len() >= 35);
    }

    #[test]
    fn ui_style_parses_cli_and_roundtrips_toml() {
        assert_eq!(UiStyle::from_cli_str("fluent"), Some(UiStyle::ModernFluent));
        assert_eq!(UiStyle::from_cli_str("arc"), Some(UiStyle::ArcSpatial));
        assert_eq!(UiStyle::from_cli_str("linear"), Some(UiStyle::LinearMinimal));
        assert_eq!(UiStyle::from_cli_str("bento"), Some(UiStyle::BentoCards));
        assert_eq!(UiStyle::from_cli_str("unknown"), None);

        let mut cfg = AppConfig {
            ui_style: UiStyle::ArcSpatial,
            ..Default::default()
        };
        let raw = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: AppConfig = toml::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.ui_style, UiStyle::ArcSpatial);

        cfg.reset_section(SettingsSection::Appearance);
        assert_eq!(cfg.ui_style, UiStyle::ModernFluent);
    }
}
