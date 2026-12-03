pub mod command_palette;
pub mod file_views;
pub mod icons;
pub mod modals;
pub mod pane;
pub mod power_panels;
pub mod preview_panel;
pub mod setup_wizard;
pub mod sidebar;
pub mod status_bar;
pub mod terminal_drawer;
pub mod theme;
pub mod toolbar;
pub mod widgets;

use crate::model::{
    ActiveTool, AggregateProperties, AppConfig, ArchiveEntry, AutoFolderSizeMode, BackspaceAction,
    BatchRenamePreview, BatchRenameRule, ClickMode, ConflictAction, ConflictPolicy, DateFormat,
    DetailsColumn, DirDiffItem, DiskNode, DragDropPolicy, DuplicateGroup, FileAttributes,
    FileEntry, FileHashes, GroupBy, Language, NetworkHost, NetworkShare, NetworkTestResult,
    PreviewData, RecycleItem, RemoteEntry, RemoteProtocol, SavedNetworkLocation, SearchHit,
    SearchQuery, SettingsSection, ShortcutCategory, SortColumn, SortDirection, StartupMode,
    SystemIntegrationStatus, TabSnapshot, TagColor, TerminalApp, ThemeKind, TransferConflict,
    TransferJob, TreemapRect, UiDensity, UiStyle, UpdateState, ViewMode, WslDistro,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_CLOSED_TABS: usize = 32;
const MAX_TREE_CHILDREN_CACHED: usize = 256;

/// Snapshot of a closed tab preserving navigation history and view settings for `Ctrl+Shift+T`.
#[derive(Debug, Clone)]
pub struct ClosedTabSnapshot {
    pub pane_id: usize,
    pub tab_idx: usize,
    pub snapshot: TabSnapshot,
    pub back_history: Vec<PathBuf>,
    pub forward_history: Vec<PathBuf>,
    pub filter_text: String,
}

/// Persisted/runtime column widths for the Details table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetailsColumnWidths {
    pub size: f32,
    pub kind: f32,
    pub modified: f32,
    pub attributes: f32,
    pub git: f32,
    pub tag: f32,
}

impl Default for DetailsColumnWidths {
    fn default() -> Self {
        Self {
            size: 86.0,
            kind: 84.0,
            modified: 126.0,
            attributes: 62.0,
            git: 36.0,
            tag: 56.0,
        }
    }
}

/// Virtual non-filesystem view displayed inside a tab (e.g., This PC Dashboard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VirtualView {
    ThisPc,
}

/// Active tab inside the Network & Remote Connections Hub modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NetworkHubTab {
    #[default]
    Connect,
    Saved,
    Discover,
}

/// State of an individual browser tab inside a pane.
#[derive(Debug, Clone)]
pub struct TabState {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub virtual_view: Option<VirtualView>,
    pub entries: Arc<Vec<FileEntry>>,
    pub entries_generation: u64,
    pub filtered_indices: Vec<usize>,
    pub selected: HashSet<PathBuf>,
    pub anchor_index: Option<usize>,
    pub cursor_index: Option<usize>,
    pub filter_text: String,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub group_by: GroupBy,
    pub collapsed_groups: HashSet<String>,
    pub view_mode: ViewMode,
    pub back_history: Vec<PathBuf>,
    pub forward_history: Vec<PathBuf>,
    pub git_branch: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    // Cached O(1) stats & view/layout helpers
    pub dir_count: usize,
    pub file_count: usize,
    pub selected_bytes: u64,
    pub max_item_size: u64,
    pub folder_sizes: HashMap<PathBuf, u64>,
    pub scroll_to_cursor: bool,
    pub last_grid_cols: usize,
    pub last_viewport_rows: usize,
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
            virtual_view: None,
            entries: Arc::new(Vec::new()),
            entries_generation: 0,
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            anchor_index: None,
            cursor_index: None,
            filter_text: String::new(),
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            group_by: GroupBy::None,
            collapsed_groups: HashSet::new(),
            view_mode,
            back_history: Vec::new(),
            forward_history: Vec::new(),
            git_branch: None,
            loading: false,
            error: None,
            dir_count: 0,
            file_count: 0,
            selected_bytes: 0,
            max_item_size: 0,
            folder_sizes: HashMap::new(),
            scroll_to_cursor: false,
            last_grid_cols: 1,
            last_viewport_rows: 12,
        }
    }

    /// Replaces the tab's entry vector, bumps `entries_generation`, and refreshes cached counts.
    pub fn set_entries(&mut self, entries: Vec<FileEntry>) {
        self.entries = Arc::new(entries);
        self.entries_generation = self.entries_generation.wrapping_add(1);
        self.recompute_cached_stats();
    }

    /// Returns mutable access to the underlying entry vector, cloning only if shared.
    pub fn entries_mut(&mut self) -> &mut Vec<FileEntry> {
        self.entries_generation = self.entries_generation.wrapping_add(1);
        Arc::make_mut(&mut self.entries)
    }

    pub fn bump_generation(&mut self) {
        self.entries_generation = self.entries_generation.wrapping_add(1);
    }

    /// Exports a serializable `TabSnapshot` for workspace/session persistence.
    pub fn to_snapshot(&self) -> TabSnapshot {
        TabSnapshot {
            path: self.path.clone(),
            title: self.title.clone(),
            sort_column: self.sort_column,
            sort_direction: self.sort_direction,
            view_mode: self.view_mode,
        }
    }

    /// Creates a `TabState` initialized from a `TabSnapshot`.
    pub fn from_snapshot(id: u64, snap: &TabSnapshot) -> Self {
        let mut tab = Self::new(id, snap.path.clone(), snap.view_mode);
        if !snap.title.is_empty() {
            tab.title = snap.title.clone();
        }
        tab.sort_column = snap.sort_column;
        tab.sort_direction = snap.sort_direction;
        tab
    }

    /// Captures a `ClosedTabSnapshot` including back/forward navigation stacks.
    pub fn to_closed_snapshot(&self, pane_id: usize, tab_idx: usize) -> ClosedTabSnapshot {
        ClosedTabSnapshot {
            pane_id,
            tab_idx,
            snapshot: self.to_snapshot(),
            back_history: self.back_history.clone(),
            forward_history: self.forward_history.clone(),
            filter_text: self.filter_text.clone(),
        }
    }

    /// Restores a `TabState` from a `ClosedTabSnapshot`.
    pub fn from_closed_snapshot(id: u64, closed: &ClosedTabSnapshot) -> Self {
        let mut tab = Self::from_snapshot(id, &closed.snapshot);
        tab.back_history = closed.back_history.clone();
        tab.forward_history = closed.forward_history.clone();
        tab.filter_text = closed.filter_text.clone();
        tab
    }

    pub fn recompute_cached_stats(&mut self) {
        let mut dirs = 0usize;
        let mut files = 0usize;
        let mut max_sz = 0u64;
        for e in self.entries.iter() {
            if e.is_dir() {
                dirs += 1;
                if let Some(&sz) = self.folder_sizes.get(&e.path) {
                    max_sz = max_sz.max(sz);
                }
            } else {
                files += 1;
                max_sz = max_sz.max(e.size);
            }
        }
        self.dir_count = dirs;
        self.file_count = files;
        self.max_item_size = max_sz;
        self.recompute_selected_bytes();
    }

    pub fn recompute_selected_bytes(&mut self) {
        if self.selected.is_empty() {
            self.selected_bytes = 0;
            return;
        }
        self.selected_bytes = self
            .entries
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .map(|e| {
                if e.is_dir() {
                    self.folder_sizes.get(&e.path).copied().unwrap_or(0)
                } else {
                    e.size
                }
            })
            .sum();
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
    pub treemap_cached_key: Option<(PathBuf, i32, i32)>,
    pub treemap_cached_rects: Vec<TreemapRect>,
    // Batch rename
    pub rename_rules: BatchRenameRule,
    pub rename_previews: Vec<BatchRenamePreview>,
    pub rename_external_collisions: HashSet<PathBuf>,
    // Duplicates
    pub dup_roots: Vec<PathBuf>,
    pub dup_roots_text: String,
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
    pub archive_filter: String,
    pub archive_selected: HashSet<String>,
    pub archive_overwrite_policy: ConflictPolicy,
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
        entry: Box<FileEntry>,
        hashes: Option<Box<FileHashes>>,
        computing_hashes: bool,
        dir_stats: Option<(u64, usize, usize)>,
        computing_dir_size: bool,
        symlink_target: Option<PathBuf>,
        verify_hash_input: String,
        rename_input: String,
        attributes_error: Option<String>,
    },
    PropertiesMulti(AggregateProperties),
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
    CreateArchive {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        filename: String,
    },
    SaveWorkspace {
        name: String,
    },
    TransferConflict {
        conflict: TransferConflict,
        apply_to_all: bool,
    },
    UndoHistory,
    Settings,
    ConfirmResetSettings,
    Shortcuts,
    UpdateDialog,
    NetworkHub,
    RemoteBrowser,
}

/// State of the collapsible Quick PowerShell drawer.
#[derive(Debug)]
pub struct TerminalDrawerState {
    pub open: bool,
    pub expanded: bool,
    pub height: f32,
    pub input: String,
    pub history: Vec<String>,
    pub log: Vec<(String, String, bool)>,
    pub running: bool,
    pub focus_input: bool,
}

impl Default for TerminalDrawerState {
    fn default() -> Self {
        Self {
            open: false,
            expanded: false,
            height: 280.0,
            input: String::new(),
            history: Vec::new(),
            log: Vec::new(),
            running: false,
            focus_input: false,
        }
    }
}

/// High-level actions emitted by UI widgets and dispatched by `VeloApp`.
#[derive(Debug, Clone)]
pub enum UiAction {
    // Navigation & Tabs
    Navigate { pane_id: usize, path: PathBuf },
    NavigateSiblingFolder { pane_id: usize, path: PathBuf },
    RequestSiblingDirs { pane_id: usize, parent: PathBuf },
    NavigateBack(usize),
    NavigateForward(usize),
    NavigateUp(usize),
    RefreshPane(usize),
    FocusPane(usize),
    FocusBreadcrumbEdit(usize),
    NewTab(usize),
    DuplicateTab { pane_id: usize, tab_idx: usize },
    CloseTab { pane_id: usize, tab_idx: usize },
    CloseActiveTab(usize),
    CloseOtherTabs { pane_id: usize, keep_idx: usize },
    CloseTabsToRight { pane_id: usize, from_idx: usize },
    OpenTabInOtherPane { pane_id: usize, tab_idx: usize },
    SelectTab { pane_id: usize, tab_idx: usize },
    ReorderTab { pane_id: usize, from_idx: usize, to_idx: usize },
    SetFilter { pane_id: usize, text: String },
    SetSort { pane_id: usize, col: SortColumn },
    SetGroupBy { pane_id: usize, group_by: GroupBy },
    ToggleGroupCollapsed { pane_id: usize, group_key: String },
    SetViewMode { pane_id: usize, mode: ViewMode },

    // Selection & File Operations
    SelectEntry { pane_id: usize, path: PathBuf, ctrl: bool, shift: bool },
    SelectAll(usize),
    ClearSelection(usize),
    OpenEntry { pane_id: usize, path: PathBuf },
    OpenSelected(usize),
    OpenWith(PathBuf),
    OpenSelectedWith(usize),
    RunAsAdmin(PathBuf),
    CopySelected(usize),
    CutSelected(usize),
    PasteInto(usize),
    PasteIntoDir { pane_id: usize, dest_dir: PathBuf },
    CopyPathText(Vec<PathBuf>),
    CopyToOtherPane,
    MoveToOtherPane,
    DuplicateItems { pane_id: usize, paths: Vec<PathBuf> },
    RequestNewFolder(usize),
    RequestNewFile(usize),
    RequestRename(PathBuf),
    RenameInlineNext { pane_id: usize, reverse: bool },
    RequestDelete { paths: Vec<PathBuf>, permanent: bool },
    ConfirmDelete { paths: Vec<PathBuf>, permanent: bool },
    CreateFolder { parent: PathBuf, name: String },
    CreateFile { parent: PathBuf, name: String },
    RenameItem { from: PathBuf, new_name: String },
    Undo,
    Redo,

    // Properties, Preview, Tags, Workspaces
    ShowProperties(PathBuf),
    ShowMultiProperties(Vec<PathBuf>),
    ComputeHashes(PathBuf),
    ComputeDirSize(PathBuf),
    ComputeSingleFolderSize { pane_id: usize, path: PathBuf },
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

    // Appearance & Settings Studio
    SetTheme(ThemeKind),
    SetUiStyle(UiStyle),
    SetCustomAccent(Option<[u8; 3]>),
    SetDensity(UiDensity),
    SetFontScale(f32),
    SetShowFolderIconsColor(bool),
    SetShowInlineSizeBars(bool),
    SetShowStatusLatency(bool),
    SetCompactTabTitles(bool),
    SetLanguage(Language),
    SetStartupMode(StartupMode),
    SetStartupPath(PathBuf),
    SetStartupWorkspace(String),
    SetRestoreTabsOnStartup(bool),
    SetRememberWindowSize(bool),
    SetSingleInstance(bool),
    SetDefaultViewMode(ViewMode),
    SetClickMode(ClickMode),
    SetBackspaceAction(BackspaceAction),
    SetDefaultSort { col: SortColumn, dir: SortDirection },
    SetNaturalSort(bool),
    SetShowSystemFiles(bool),
    SetDateFormat(DateFormat),
    ToggleColumn(DetailsColumn),
    SetOpenArchivesInternally(bool),
    SetConfirmDelete(bool),
    SetConfirmPermanentDelete(bool),
    SetDefaultDeletePermanent(bool),
    SetDefaultConflictPolicy(ConflictPolicy),
    SetDragDropPolicy(DragDropPolicy),
    SetUndoHistoryLimit(usize),
    SetCalcDirSizeOnProperties(bool),
    SetEnableThumbnails(bool),
    SetThumbnailMaxFileMb(u64),
    SetThumbnailCacheCapacity(usize),
    SetAutoFolderSizes(AutoFolderSizeMode),
    SetEnableDirWatcher(bool),
    SetWatcherDebounceMs(u64),
    SetEnableGitStatus(bool),
    SetSkipGitOnNetwork(bool),
    SetSkipCloudPlaceholders(bool),
    SetPreviewMaxKb(usize),
    SetPreviewMarkdownRendered(bool),
    SetPreviewHexFallback(bool),
    SetSyntaxTheme(String),
    SetExternalTerminal(TerminalApp),
    SetCustomTerminalCommand(String),
    SetExternalEditor(String),
    SetTerminalDefaultHeight(f32),
    SaveConfigAsync,
    ExportConfig(Option<PathBuf>),
    ImportConfig(Option<PathBuf>),
    ResetConfigSection(SettingsSection),
    ResetConfig,
    ClearThumbnailCache,
    ClearRecentPaths,
    OpenConfigFolder,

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
    CreateArchivePrompt { sources: Vec<PathBuf>, dest_dir: PathBuf },
    ExtractArchiveHere(PathBuf),
    ExtractArchiveToSubdir(PathBuf),
    ExtractArchive { archive: PathBuf, dest: PathBuf, selected: Option<Vec<String>> },
    CreateArchive { sources: Vec<PathBuf>, dest_zip: PathBuf },

    // Dir Diff
    StartDirDiff { recursive: bool, verify_hash: bool },
    SyncDiffItems { left_to_right: bool, items: Vec<String> },

    // Transfer & Conflict
    PauseTransfer(u64),
    ResumeTransfer(u64),
    CancelTransfer(u64),
    ClearCompletedTransfers,
    OpenTransferDestination(PathBuf),
    ResolveConflict { conflict_id: u64, action: ConflictAction, apply_to_all: bool },

    // Terminal Drawer
    ToggleTerminal,
    RunTerminalCommand(String),
    ClearTerminal,
    OpenExternalTerminal(PathBuf),
    OpenExternalEditor(PathBuf),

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
    QuerySystemIntegrationStatus,
    InstallDefaultFileManager,
    UninstallDefaultFileManager,
    ToggleContextMenu(bool),
    CreateStartMenuShortcut,

    // Full Keyboard Navigation, Selection, Shelf & Folder Sizes
    MoveCursor { pane_id: usize, delta: isize, shift: bool, ctrl: bool },
    MoveCursorEdge { pane_id: usize, to_end: bool, shift: bool, ctrl: bool },
    ToggleCursorSelection(usize),
    InvertSelection(usize),
    OpenInNewTab { pane_id: usize, path: PathBuf },
    ComputeFolderSizes(usize),
    ShelfToggle,
    ShelfAdd(Vec<PathBuf>),
    ShelfRemove(PathBuf),
    ShelfClear,
    ShelfCopyAllHere(usize),
    ShelfMoveAllHere(usize),
    ShelfZipHere(usize),
    ExternalFilesDropped { pane_id: usize, paths: Vec<PathBuf>, copy: bool },
    CopyFileNames(Vec<PathBuf>),
    CopyRelativePaths(Vec<PathBuf>),
    OpenExternalTerminalAt(PathBuf),

    // Auto-Updater
    CheckForUpdates { manual: bool },
    DownloadUpdate,
    CancelUpdateDownload,
    InstallAndRestartUpdate,
    SkipUpdateVersion(String),
    OpenUpdateModal,
    LaunchSetupWizard,
    SetAutoCheckUpdates(bool),
    SetAutoDownloadUpdates(bool),
    SetUpdateIncludePrereleases(bool),

    // This PC, Templates, Extended Copy & Network / Remote Connections
    OpenThisPc(usize),
    CreateTemplateFile { pane_id: usize, extension: String },
    CopyQuotedPaths(Vec<PathBuf>),
    CopyWslPaths(Vec<PathBuf>),
    OpenNetworkHub(NetworkHubTab),
    OpenRemoteBrowser(SavedNetworkLocation),
    ConnectNetworkLocation(SavedNetworkLocation),
    MapNetworkDrive {
        drive_letter: Option<String>,
        remote_path: String,
        username: Option<String>,
        password: Option<String>,
        persistent: bool,
        open_after_connect: bool,
        save_bookmark: Option<SavedNetworkLocation>,
    },
    DisconnectNetworkDrive { target: String, force: bool },
    SaveNetworkLocation(SavedNetworkLocation),
    RemoveSavedNetworkLocation(String),
    DiscoverLanHosts,
    EnumerateServerShares(String),
    TestNetworkConnection {
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        remote_path: String,
    },
    OpenWindowsMapDriveDialog,
    RemoteNavigate(String),
    RemoteRefresh,
    RemoteDownload { remote_file: String, name: String },
    RemoteUploadSelected(usize),
    RemoteMkdir(String),
    RemoteDelete { remote_path: String, is_dir: bool },
    OpenSshTerminal { host: String, port: u16, username: String },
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
    pub config: &'a AppConfig,
}

/// Inline rename state for `F2` in-place editing with smart stem selection and live validation.
#[derive(Debug, Clone)]
pub struct InlineRenameState {
    pub pane_id: usize,
    pub path: PathBuf,
    pub text: String,
    pub select_stem_pending: bool,
    pub validation_error: Option<&'static str>,
    pub has_collision: bool,
    pub focus_requested: bool,
}

impl InlineRenameState {
    pub fn new(pane_id: usize, path: PathBuf, text: String) -> Self {
        Self {
            pane_id,
            path,
            text,
            select_stem_pending: true,
            validation_error: None,
            has_collision: false,
            focus_requested: true,
        }
    }

    /// Validates `self.text` against Windows filename rules and sibling names in the same folder.
    /// Returns `true` when the name is valid and has no collision.
    pub fn validate(&mut self, entries: &[FileEntry], original_name: &str) -> bool {
        let trimmed = self.text.trim();
        self.has_collision = false;
        self.validation_error = None;

        if trimmed.is_empty() {
            self.validation_error = Some("rename.err.empty");
            return false;
        }
        if self.text.ends_with('.') || self.text.ends_with(' ') {
            self.validation_error = Some("rename.err.trailing_dot_space");
            return false;
        }
        if trimmed
            .chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control())
        {
            self.validation_error = Some("rename.err.invalid_chars");
            return false;
        }
        let stem = trimmed.split('.').next().unwrap_or(trimmed).to_ascii_uppercase();
        if is_windows_reserved_name(&stem) {
            self.validation_error = Some("rename.err.reserved_name");
            return false;
        }

        if !trimmed.eq_ignore_ascii_case(original_name)
            && entries
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(trimmed))
        {
            self.has_collision = true;
            self.validation_error = Some("rename.err.collision");
            return false;
        }

        true
    }
}

fn is_windows_reserved_name(upper_stem: &str) -> bool {
    matches!(
        upper_stem,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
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

/// Severity level for floating auto-expiring toast notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Floating auto-expiring notification banner.
#[derive(Debug, Clone)]
pub struct ToastItem {
    pub message: String,
    pub kind: ToastKind,
    pub created_at: Instant,
}

/// Runtime state for the Network & Remote Connections Hub modal.
#[derive(Debug, Clone)]
pub struct NetworkHubState {
    pub active_tab: NetworkHubTab,
    pub protocol: RemoteProtocol,
    pub drive_letter: Option<String>,
    pub host: String,
    pub port_text: String,
    pub remote_path: String,
    pub use_credentials: bool,
    pub username: String,
    pub password: String,
    pub persistent: bool,
    pub save_bookmark: bool,
    pub bookmark_name: String,
    pub available_letters: Vec<String>,
    pub connecting: bool,
    pub testing: bool,
    pub test_result: Option<NetworkTestResult>,
    pub status_error: Option<String>,
    pub lan_scanning: bool,
    pub lan_hosts: Vec<NetworkHost>,
    pub selected_host: Option<String>,
    pub host_shares: HashMap<String, Vec<NetworkShare>>,
    pub shares_loading: Option<String>,
}

impl Default for NetworkHubState {
    fn default() -> Self {
        Self {
            active_tab: NetworkHubTab::Connect,
            protocol: RemoteProtocol::Smb,
            drive_letter: None,
            host: String::new(),
            port_text: "445".to_string(),
            remote_path: String::new(),
            use_credentials: false,
            username: String::new(),
            password: String::new(),
            persistent: true,
            save_bookmark: true,
            bookmark_name: String::new(),
            available_letters: Vec::new(),
            connecting: false,
            testing: false,
            test_result: None,
            status_error: None,
            lan_scanning: false,
            lan_hosts: Vec::new(),
            selected_host: None,
            host_shares: HashMap::new(),
            shares_loading: None,
        }
    }
}

/// Runtime state for the live FTP / SFTP Remote File Browser modal.
#[derive(Debug, Clone)]
pub struct RemoteBrowserState {
    pub protocol: RemoteProtocol,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub current_dir: String,
    pub path_input: String,
    pub entries: Vec<RemoteEntry>,
    pub selected: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub new_folder_name: String,
}

impl Default for RemoteBrowserState {
    fn default() -> Self {
        Self {
            protocol: RemoteProtocol::Ftp,
            name: String::new(),
            host: String::new(),
            port: 21,
            username: String::new(),
            password: String::new(),
            current_dir: "/".to_string(),
            path_input: "/".to_string(),
            entries: Vec::new(),
            selected: None,
            loading: false,
            error: None,
            new_folder_name: String::new(),
        }
    }
}

/// Shared UI runtime metadata stored in `egui` context memory so widget signatures remain stable.
/// Uses `Arc` collections and monotonic generation counters for zero-clone per-frame rendering.
#[derive(Debug)]
pub struct UiSharedState {
    pub focus_address_pane: Option<usize>,
    pub focus_filter_pane: Option<usize>,
    pub active_tag_filter: Option<TagColor>,
    pub active_pane_path: PathBuf,
    pub active_pane_virtual: Option<VirtualView>,
    pub wsl_distros: Vec<WslDistro>,
    pub drives_snapshot: Vec<crate::model::DriveInfo>,
    pub known_folders_snapshot: Vec<(String, PathBuf)>,
    pub network_hub: NetworkHubState,
    pub remote_browser: RemoteBrowserState,
    pub scan_latency_ms: [Option<f32>; 2],
    pub tree_expanded: Arc<HashSet<PathBuf>>,
    pub tree_children: Arc<HashMap<PathBuf, Vec<PathBuf>>>,
    pub tree_loading: Arc<HashSet<PathBuf>>,
    pub tree_generation: u64,
    pub autocomplete_paths: Arc<Vec<PathBuf>>,
    pub autocomplete_selected: Option<usize>,
    pub sibling_dirs: HashMap<PathBuf, Vec<PathBuf>>,
    pub inline_rename: Option<InlineRenameState>,
    pub inline_create: Option<InlineCreateState>,
    pub sidebar_collapsed: bool,
    pub show_transfer_popup: bool,
    pub transfer_errors: HashMap<u64, String>,
    pub pending_conflicts: VecDeque<TransferConflict>,
    pub closed_tab_snapshots: VecDeque<ClosedTabSnapshot>,
    pub column_widths: DetailsColumnWidths,
    pub marquee_start: Option<(usize, egui::Pos2)>,
    pub marquee_rect: Option<(usize, egui::Rect)>,
    pub marquee_additive: bool,
    pub marquee_initial_selection: HashSet<PathBuf>,
    pub cut_paths: Arc<HashSet<PathBuf>>,
    pub cut_paths_generation: u64,
    pub clipboard_count: usize,
    pub clipboard_is_cut: bool,
    pub shelf_items: Vec<PathBuf>,
    pub shelf_open: bool,
    pub terminal_open: bool,
    pub typeahead_query: String,
    pub typeahead_pane: Option<usize>,
    pub typeahead_at: Option<Instant>,
    pub typeahead_match_index: usize,
    pub toasts: Vec<ToastItem>,
    pub quick_jump_recent: Vec<PathBuf>,
    pub quick_jump_pinned: Vec<(String, PathBuf)>,
    pub quick_jump_known: Vec<(String, PathBuf)>,
    pub quick_jump_drives: Vec<(String, PathBuf)>,
    pub settings_section: SettingsSection,
    pub settings_search: String,
    pub shortcuts_search: String,
    pub shortcuts_category: Option<ShortcutCategory>,
    pub system_status: Option<SystemIntegrationStatus>,
    pub system_status_loading: bool,
    pub clear_thumbnail_cache_requested: bool,
    pub grid_zoom: f32,
    pub collapsed_sidebar_sections: HashSet<&'static str>,
    pub update_state: UpdateState,
}

impl Default for UiSharedState {
    fn default() -> Self {
        Self {
            focus_address_pane: None,
            focus_filter_pane: None,
            active_tag_filter: None,
            active_pane_path: PathBuf::new(),
            active_pane_virtual: None,
            wsl_distros: Vec::new(),
            drives_snapshot: Vec::new(),
            known_folders_snapshot: Vec::new(),
            network_hub: NetworkHubState::default(),
            remote_browser: RemoteBrowserState::default(),
            scan_latency_ms: [None, None],
            tree_expanded: Arc::new(HashSet::new()),
            tree_children: Arc::new(HashMap::new()),
            tree_loading: Arc::new(HashSet::new()),
            tree_generation: 0,
            autocomplete_paths: Arc::new(Vec::new()),
            autocomplete_selected: None,
            sibling_dirs: HashMap::new(),
            inline_rename: None,
            inline_create: None,
            sidebar_collapsed: false,
            show_transfer_popup: false,
            transfer_errors: HashMap::new(),
            pending_conflicts: VecDeque::new(),
            closed_tab_snapshots: VecDeque::new(),
            column_widths: DetailsColumnWidths::default(),
            marquee_start: None,
            marquee_rect: None,
            marquee_additive: false,
            marquee_initial_selection: HashSet::new(),
            cut_paths: Arc::new(HashSet::new()),
            cut_paths_generation: 0,
            clipboard_count: 0,
            clipboard_is_cut: false,
            shelf_items: Vec::new(),
            shelf_open: false,
            terminal_open: false,
            typeahead_query: String::new(),
            typeahead_pane: None,
            typeahead_at: None,
            typeahead_match_index: 0,
            toasts: Vec::new(),
            quick_jump_recent: Vec::new(),
            quick_jump_pinned: Vec::new(),
            quick_jump_known: Vec::new(),
            quick_jump_drives: Vec::new(),
            settings_section: SettingsSection::default(),
            settings_search: String::new(),
            shortcuts_search: String::new(),
            shortcuts_category: None,
            system_status: None,
            system_status_loading: false,
            clear_thumbnail_cache_requested: false,
            grid_zoom: 1.0,
            collapsed_sidebar_sections: HashSet::new(),
            update_state: UpdateState::Idle,
        }
    }
}

impl UiSharedState {
    pub fn set_cut_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.cut_paths = Arc::new(paths.into_iter().collect());
        self.cut_paths_generation = self.cut_paths_generation.wrapping_add(1);
    }

    pub fn clear_cut_paths(&mut self) {
        if !self.cut_paths.is_empty() {
            self.cut_paths = Arc::new(HashSet::new());
            self.cut_paths_generation = self.cut_paths_generation.wrapping_add(1);
        }
    }

    pub fn toggle_tree_expanded(&mut self, path: &PathBuf) -> bool {
        let expanded_now = {
            let set = Arc::make_mut(&mut self.tree_expanded);
            if set.contains(path) {
                set.remove(path);
                false
            } else {
                set.insert(path.clone());
                true
            }
        };
        self.tree_generation = self.tree_generation.wrapping_add(1);
        expanded_now
    }

    pub fn mark_tree_loading(&mut self, path: PathBuf) {
        Arc::make_mut(&mut self.tree_loading).insert(path);
        self.tree_generation = self.tree_generation.wrapping_add(1);
    }

    pub fn set_tree_children(&mut self, parent: PathBuf, children: Vec<PathBuf>) {
        Arc::make_mut(&mut self.tree_loading).remove(&parent);
        let map = Arc::make_mut(&mut self.tree_children);
        if map.len() >= MAX_TREE_CHILDREN_CACHED && !map.contains_key(&parent) {
            if let Some(evict_key) = map
                .keys()
                .find(|k| !self.tree_expanded.contains(*k))
                .cloned()
            {
                map.remove(&evict_key);
            }
        }
        map.insert(parent, children);
        self.tree_generation = self.tree_generation.wrapping_add(1);
    }

    pub fn set_autocomplete_paths(&mut self, paths: Vec<PathBuf>) {
        self.autocomplete_paths = Arc::new(paths);
        self.autocomplete_selected = None;
    }

    pub fn push_closed_tab(&mut self, snap: ClosedTabSnapshot) {
        if self.closed_tab_snapshots.len() >= MAX_CLOSED_TABS {
            self.closed_tab_snapshots.pop_front();
        }
        self.closed_tab_snapshots.push_back(snap);
    }

    pub fn pop_closed_tab(&mut self, pane_id: usize) -> Option<ClosedTabSnapshot> {
        if let Some(pos) = self
            .closed_tab_snapshots
            .iter()
            .rposition(|c| c.pane_id == pane_id)
        {
            self.closed_tab_snapshots.remove(pos)
        } else {
            self.closed_tab_snapshots.pop_back()
        }
    }

    pub fn enqueue_conflict(&mut self, conflict: TransferConflict) {
        self.pending_conflicts.push_back(conflict);
    }

    pub fn pop_conflict(&mut self) -> Option<TransferConflict> {
        self.pending_conflicts.pop_front()
    }
}

pub fn shared_state(ctx: &egui::Context) -> Arc<Mutex<UiSharedState>> {
    let id = egui::Id::new("velofm_ui_shared_state");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(UiSharedState::default())))
            .clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_rename_validation_checks_invalid_and_collisions() {
        let entries = vec![FileEntry {
            name: "existing.txt".into(),
            path: PathBuf::from("C:\\existing.txt"),
            kind: crate::model::EntryKind::File,
            size: 10,
            modified: None,
            created: None,
            extension: "txt".into(),
            attributes: FileAttributes::ARCHIVE,
            git_status: None,
            tag: None,
        }];

        let mut ren = InlineRenameState::new(0, PathBuf::from("C:\\test.txt"), "bad:name.txt".into());
        assert!(!ren.validate(&entries, "test.txt"));
        assert_eq!(ren.validation_error, Some("rename.err.invalid_chars"));

        ren.text = "CON.txt".into();
        assert!(!ren.validate(&entries, "test.txt"));
        assert_eq!(ren.validation_error, Some("rename.err.reserved_name"));

        ren.text = "EXISTING.TXT".into();
        assert!(!ren.validate(&entries, "test.txt"));
        assert!(ren.has_collision);
        assert_eq!(ren.validation_error, Some("rename.err.collision"));

        ren.text = "valid_name.txt".into();
        assert!(ren.validate(&entries, "test.txt"));
        assert_eq!(ren.validation_error, None);
    }

    #[test]
    fn closed_tab_and_conflict_queues_roundtrip() {
        let mut shared = UiSharedState::default();
        let tab = TabState::new(7, PathBuf::from("C:\\Projects"), ViewMode::Grid);
        shared.push_closed_tab(tab.to_closed_snapshot(0, 1));
        let popped = shared.pop_closed_tab(0).expect("closed tab");
        assert_eq!(popped.snapshot.path, PathBuf::from("C:\\Projects"));
        assert_eq!(popped.snapshot.view_mode, ViewMode::Grid);
    }
}
