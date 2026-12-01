pub mod command_palette;
pub mod file_views;
pub mod icons;
pub mod modals;
pub mod pane;
pub mod power_panels;
pub mod preview_panel;
pub mod sidebar;
pub mod status_bar;
pub mod terminal_drawer;
pub mod theme;
pub mod toolbar;

use crate::model::{
    ActiveTool, ArchiveEntry, BatchRenamePreview, BatchRenameRule, ConflictAction, DirDiffItem,
    DiskNode, DuplicateGroup, FileAttributes, FileEntry, FileHashes, Language, PreviewData,
    RecycleItem, SearchHit, SearchQuery, SortColumn, SortDirection, TagColor, ThemeKind,
    TransferConflict, TransferJob, UiDensity, ViewMode,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// State of an individual browser tab inside a pane.
#[derive(Debug, Clone)]
pub struct TabState {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub entries: Vec<FileEntry>,
    pub filtered_indices: Vec<usize>,
    pub selected: HashSet<PathBuf>,
    pub anchor_index: Option<usize>,
    pub cursor_index: Option<usize>,
    pub filter_text: String,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub view_mode: ViewMode,
    pub back_history: Vec<PathBuf>,
    pub forward_history: Vec<PathBuf>,
    pub git_branch: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
}

impl TabState {
    pub fn new(id: u64, path: PathBuf, view_mode: ViewMode) -> Self {
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            id,
            path,
            title,
            entries: Vec::new(),
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            anchor_index: None,
            cursor_index: None,
            filter_text: String::new(),
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            view_mode,
            back_history: Vec::new(),
            forward_history: Vec::new(),
            git_branch: None,
            loading: false,
            error: None,
        }
    }
}

/// State of a file explorer pane (Left = 0, Right = 1).
#[derive(Debug, Clone)]
pub struct PaneState {
    pub id: usize,
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub address_editing: bool,
    pub address_input: String,
}

impl PaneState {
    pub fn new(id: usize, initial_path: PathBuf, view_mode: ViewMode) -> Self {
        let addr = initial_path.display().to_string();
        Self {
            id,
            tabs: vec![TabState::new(1, initial_path, view_mode)],
            active_tab: 0,
            address_editing: false,
            address_input: addr,
        }
    }

    pub fn current_tab(&self) -> &TabState {
        &self.tabs[self.active_tab.min(self.tabs.len().saturating_sub(1))]
    }

    pub fn current_tab_mut(&mut self) -> &mut TabState {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[idx]
    }
}

/// Shared UI state for power-tool overlays and modals.
#[derive(Debug, Default)]
pub struct PowerToolState {
    pub active_tool: Option<ActiveTool>,
    // Command palette
    pub palette_query: String,
    pub palette_selected: usize,
    // Deep search
    pub search_query: Option<SearchQuery>,
    pub search_hits: Vec<SearchHit>,
    pub search_running: bool,
    pub search_job_id: Option<u64>,
    // Treemap
    pub treemap_root: Option<DiskNode>,
    pub treemap_focus_path: Option<PathBuf>,
    pub treemap_scanning: bool,
    pub treemap_job_id: Option<u64>,
    // Batch rename
    pub rename_rules: BatchRenameRule,
    pub rename_previews: Vec<BatchRenamePreview>,
    // Duplicates
    pub dup_roots: Vec<PathBuf>,
    pub dup_min_size_kb: u64,
    pub dup_groups: Vec<DuplicateGroup>,
    pub dup_selected: HashSet<PathBuf>,
    pub dup_scanning: bool,
    pub dup_stage: u8,
    pub dup_progress: (usize, usize),
    pub dup_job_id: Option<u64>,
    // Archive
    pub archive_path: Option<PathBuf>,
    pub archive_entries: Vec<ArchiveEntry>,
    pub archive_extract_dest: PathBuf,
    // Dir diff
    pub diff_items: Vec<DirDiffItem>,
    pub diff_recursive: bool,
    pub diff_verify_hash: bool,
    pub diff_running: bool,
}

/// Active modal dialog kind.
#[derive(Debug, Clone)]
pub enum ActiveModal {
    QuickLook(PathBuf),
    Properties {
        entry: FileEntry,
        hashes: Option<FileHashes>,
        computing_hashes: bool,
        dir_stats: Option<(u64, usize, usize)>,
        computing_dir_size: bool,
    },
    RecycleBin {
        items: Vec<RecycleItem>,
        selected: HashSet<PathBuf>,
        filter: String,
        loading: bool,
    },
    ConfirmDelete {
        paths: Vec<PathBuf>,
        permanent: bool,
    },
    NewFolder {
        parent: PathBuf,
        name: String,
    },
    NewFile {
        parent: PathBuf,
        name: String,
    },
    RenameSingle {
        from: PathBuf,
        new_name: String,
    },
    SaveWorkspace {
        name: String,
    },
    TransferConflict {
        conflict: TransferConflict,
        apply_to_all: bool,
    },
    Settings,
    Shortcuts,
}

/// State of the collapsible Quick PowerShell drawer.
#[derive(Debug, Default)]
pub struct TerminalDrawerState {
    pub open: bool,
    pub height: f32,
    pub input: String,
    pub history: Vec<String>,
    pub log: Vec<(String, String, bool)>,
    pub running: bool,
}

/// High-level actions emitted by UI widgets and dispatched by `VeloApp`.
#[derive(Debug, Clone)]
pub enum UiAction {
    // Navigation & Tabs
    Navigate { pane_id: usize, path: PathBuf },
    NavigateBack(usize),
    NavigateForward(usize),
    NavigateUp(usize),
    RefreshPane(usize),
    FocusPane(usize),
    NewTab(usize),
    CloseTab { pane_id: usize, tab_idx: usize },
    CloseActiveTab(usize),
    SelectTab { pane_id: usize, tab_idx: usize },
    SetFilter { pane_id: usize, text: String },
    SetSort { pane_id: usize, col: SortColumn },
    SetViewMode { pane_id: usize, mode: ViewMode },

    // Selection & File Operations
    SelectEntry { pane_id: usize, path: PathBuf, ctrl: bool, shift: bool },
    SelectAll(usize),
    ClearSelection(usize),
    OpenEntry { pane_id: usize, path: PathBuf },
    OpenWith(PathBuf),
    RunAsAdmin(PathBuf),
    CopySelected(usize),
    CutSelected(usize),
    PasteInto(usize),
    CopyPathText(Vec<PathBuf>),
    CopyToOtherPane,
    MoveToOtherPane,
    RequestNewFolder(usize),
    RequestNewFile(usize),
    RequestRename(PathBuf),
    RequestDelete { paths: Vec<PathBuf>, permanent: bool },
    ConfirmDelete { paths: Vec<PathBuf>, permanent: bool },
    CreateFolder { parent: PathBuf, name: String },
    CreateFile { parent: PathBuf, name: String },
    RenameItem { from: PathBuf, new_name: String },
    Undo,
    Redo,

    // Properties, Preview, Tags, Workspaces
    ShowProperties(PathBuf),
    ComputeHashes(PathBuf),
    ComputeDirSize(PathBuf),
    SetFileAttributes { path: PathBuf, attributes: FileAttributes },
    OpenNativeProperties(PathBuf),
    ToggleQuickLook(Option<PathBuf>),
    QuickLookNext,
    QuickLookPrev,
    ToggleDualPane,
    TogglePreview,
    ToggleHidden,
    ToggleExtensions,
    ToggleFoldersFirst,
    SetTag { path: PathBuf, tag: Option<TagColor> },
    FilterByTag(Option<TagColor>),
    PinFolder(PathBuf),
    UnpinFolder(PathBuf),
    RequestSaveWorkspace,
    SaveWorkspace(String),
    LoadWorkspace(String),

    // Appearance & Config
    SetTheme(ThemeKind),
    SetDensity(UiDensity),
    SetLanguage(Language),
    SetConfirmDelete(bool),

    // Tools & Modals
    OpenTool(ActiveTool),
    CloseTool,
    OpenModal(ActiveModal),
    CloseModal,

    // Search
    StartSearch(SearchQuery),
    StopJob(u64),

    // Treemap
    StartTreemapScan(PathBuf),
    DrillTreemap(PathBuf),

    // Batch Rename
    UpdateBatchRenameRule(BatchRenameRule),
    ApplyBatchRename(Vec<BatchRenamePreview>),

    // Duplicates
    StartDuplicateScan { roots: Vec<PathBuf>, min_size_kb: u64 },
    ToggleDuplicateSelect(PathBuf),
    DuplicateSelectKeepOldest,
    DuplicateSelectKeepNewest,
    TrashSelectedDuplicates,

    // Archive
    OpenArchive(PathBuf),
    ExtractArchive { archive: PathBuf, dest: PathBuf, selected: Option<Vec<String>> },
    CreateArchive { sources: Vec<PathBuf>, dest_zip: PathBuf },

    // Dir Diff
    StartDirDiff { recursive: bool, verify_hash: bool },
    SyncDiffItems { left_to_right: bool, items: Vec<String> },

    // Transfer & Conflict
    PauseTransfer(u64),
    ResumeTransfer(u64),
    CancelTransfer(u64),
    ResolveConflict { conflict_id: u64, action: ConflictAction, apply_to_all: bool },

    // Terminal Drawer
    ToggleTerminal,
    RunTerminalCommand(String),
    ClearTerminal,

    // Extended UI-Core actions
    DeleteWorkspace(String),
    OpenInTerminal(PathBuf),
    OpenInVsCode(PathBuf),
    RevealInExplorer(PathBuf),
    OpenRecycleBin,
    RefreshRecycleBin,
    RestoreRecycleItems(Vec<PathBuf>),
    EmptyRecycleBin,
    MoveItems { pane_id: usize, sources: Vec<PathBuf>, dest_dir: PathBuf },
    CopyItems { pane_id: usize, sources: Vec<PathBuf>, dest_dir: PathBuf },
    RequestPreview(PathBuf),
    LoadTreeChildren(PathBuf),
    NextTab(usize),
    PrevTab(usize),
    ReopenClosedTab(usize),

    // Windows Default Explorer & System Integration
    InstallDefaultFileManager,
    UninstallDefaultFileManager,
    ToggleContextMenu(bool),
    CreateStartMenuShortcut,
}

/// Read-only view context passed to UI components.
pub struct UiContextSnapshot<'a> {
    pub lang: Language,
    pub theme: ThemeKind,
    pub density: UiDensity,
    pub palette: &'a theme::ThemePalette,
    pub dual_pane: bool,
    pub show_preview: bool,
    pub show_hidden: bool,
    pub show_extensions: bool,
    pub active_pane: usize,
    pub transfers: &'a [TransferJob],
    pub preview: Option<&'a PreviewData>,
    pub tags: &'a HashMap<PathBuf, TagColor>,
}

/// Inline rename state for `F2` in-place editing with smart stem selection.
#[derive(Debug, Clone)]
pub struct InlineRenameState {
    pub pane_id: usize,
    pub path: PathBuf,
    pub text: String,
    pub select_stem_pending: bool,
}

/// Inline creation state for quick in-pane new folder / new file entry.
#[derive(Debug, Clone)]
pub struct InlineCreateState {
    pub pane_id: usize,
    pub parent: PathBuf,
    pub is_dir: bool,
    pub text: String,
    pub focus_pending: bool,
}

/// Drag-and-drop payload carried when dragging files/folders across views, folders, tabs, or panes.
#[derive(Debug, Clone)]
pub struct DragPathsPayload {
    pub source_pane_id: usize,
    pub paths: Vec<PathBuf>,
}

/// Shared UI runtime metadata stored in `egui` context memory so widget signatures remain stable.
#[derive(Debug, Default)]
pub struct UiSharedState {
    pub focus_address_pane: Option<usize>,
    pub focus_filter_pane: Option<usize>,
    pub active_tag_filter: Option<TagColor>,
    pub scan_latency_ms: [Option<f32>; 2],
    pub tree_expanded: HashSet<PathBuf>,
    pub tree_children: HashMap<PathBuf, Vec<PathBuf>>,
    pub tree_loading: HashSet<PathBuf>,
    pub autocomplete_paths: Vec<PathBuf>,
    pub inline_rename: Option<InlineRenameState>,
    pub inline_create: Option<InlineCreateState>,
    pub sidebar_collapsed: bool,
    pub show_transfer_popup: bool,
    pub marquee_start: Option<(usize, egui::Pos2)>,
    pub marquee_rect: Option<(usize, egui::Rect)>,
}

pub fn shared_state(ctx: &egui::Context) -> Arc<Mutex<UiSharedState>> {
    let id = egui::Id::new("velofm_ui_shared_state");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(UiSharedState::default())))
            .clone()
    })
}
