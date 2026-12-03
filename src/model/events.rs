use crate::model::config::{AppConfig, ConflictPolicy, Language, SettingsSection, ThemeKind, UiStyle};
use crate::model::entry::{
    DiffStatus, DriveInfo, DuplicateEntry, FileAttributes, FileEntry, GitFileStatus, NetworkHost,
    NetworkShare, NetworkTestResult, RemoteEntry, RemoteProtocol, SortColumn, SortDirection,
    SystemIntegrationStatus, WslDistro,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Identifier for an explorer pane (`0` = left, `1` = right).
pub type PaneId = usize;

/// Monotonic identifier for a browser tab.
pub type TabId = u64;

/// Power-user tool panels launchable via UI or `--open-tool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActiveTool {
    Treemap,
    BatchRename,
    Search,
    Duplicates,
    Palette,
    Settings,
    DirDiff,
    Archive,
    QuickJump,
    Network,
}

impl ActiveTool {
    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "treemap" => Some(Self::Treemap),
            "batch-rename" | "batch_rename" | "rename" => Some(Self::BatchRename),
            "search" | "grep" => Some(Self::Search),
            "duplicates" | "dups" => Some(Self::Duplicates),
            "palette" | "command-palette" => Some(Self::Palette),
            "settings" | "prefs" => Some(Self::Settings),
            "diff" | "dir-diff" => Some(Self::DirDiff),
            "archive" | "zip" => Some(Self::Archive),
            "quick-jump" | "jump" => Some(Self::QuickJump),
            "network" | "remote" => Some(Self::Network),
            _ => None,
        }
    }
}

/// Parsed CLI options for startup and automated visual QA.
#[derive(Debug, Clone, Default)]
pub struct CliOptions {
    pub dir: Option<PathBuf>,
    pub select_file: Option<PathBuf>,
    pub open_recycle_bin: bool,
    pub open_this_pc: bool,
    pub open_terminal: bool,
    pub explorer_fallback_args: Vec<String>,
    pub lang: Option<Language>,
    pub theme: Option<ThemeKind>,
    pub style: Option<UiStyle>,
    pub dual_pane: bool,
    pub preview: bool,
    pub open_tool: Option<ActiveTool>,
    pub open_updater: bool,
    pub open_settings_section: Option<SettingsSection>,
    pub open_properties: Option<PathBuf>,
    pub run_setup: bool,
    pub run_uninstall_app: bool,
    pub setup_step: Option<u8>,
    pub screenshot: Option<PathBuf>,
    pub install_default: bool,
    pub uninstall_default: bool,
    pub install_context_menu: bool,
    pub uninstall_context_menu: bool,
    pub status_default: bool,
    pub show_version: bool,
    pub check_update: bool,
    pub updated_from: Option<String>,
    pub wait_pid: Option<u32>,
}

fn clean_windows_path_arg(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    // Win32 `"%1"` on a drive root like `C:\` can escape the closing quote into `C:\"`,
    // which after `trim_matches('"')` becomes `C:\` (already valid) or `C:` if quote was stripped.
    if trimmed.len() == 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed.to_string()
    }
}

fn is_this_pc_shell_target(lower: &str) -> bool {
    lower.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}") || lower == "shell:mycomputerfolder"
}

fn is_this_pc_or_home_shell_target(lower: &str) -> bool {
    is_this_pc_shell_target(lower)
        || lower.contains("{679f85cb-0220-4080-b29b-5540cc05aab6}")
        || lower.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
}

fn is_recycle_bin_shell_target(lower: &str) -> bool {
    lower.contains("{645ff040-5081-101b-9f08-00aa002f954e}") || lower == "shell:recyclebinfolder"
}

impl CliOptions {
    pub fn parse_args() -> Self {
        Self::parse_from(std::env::args().skip(1))
    }

    pub fn parse_from<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let raw_args: Vec<String> = args.into_iter().map(Into::into).collect();
        let mut opts = Self::default();
        let mut i = 0usize;
        while i < raw_args.len() {
            let arg = &raw_args[i];
            let lower = arg.to_ascii_lowercase();
            match arg.as_str() {
                "--dir" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.dir = Some(PathBuf::from(clean_windows_path_arg(val)));
                        i += 1;
                    }
                }
                "--lang" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.lang = Language::from_cli_str(val);
                        i += 1;
                    }
                }
                "--theme" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.theme = ThemeKind::from_cli_str(val);
                        i += 1;
                    }
                }
                "--style" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.style = UiStyle::from_cli_str(val);
                        i += 1;
                    }
                }
                "--dual-pane" => opts.dual_pane = true,
                "--preview" => opts.preview = true,
                "--open-tool" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.open_tool = ActiveTool::from_cli_str(val);
                        i += 1;
                    }
                }
                "--open-updater" => opts.open_updater = true,
                "--setup" => opts.run_setup = true,
                "--uninstall-app" => opts.run_uninstall_app = true,
                "--setup-step" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        if let Ok(step) = val.trim().parse::<u8>() {
                            opts.setup_step = Some(step.clamp(1, 4));
                        }
                        i += 1;
                    }
                }
                "--settings-section" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.open_settings_section = SettingsSection::from_cli_str(val);
                        i += 1;
                    }
                }
                "--properties" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.open_properties = Some(PathBuf::from(clean_windows_path_arg(val)));
                        i += 1;
                    }
                }
                "--screenshot" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        opts.screenshot = Some(PathBuf::from(val));
                        i += 1;
                    }
                }
                "--open-recycle-bin" => opts.open_recycle_bin = true,
                "--open-this-pc" => opts.open_this_pc = true,
                "--terminal" => opts.open_terminal = true,
                "--install-default" => opts.install_default = true,
                "--uninstall-default" => opts.uninstall_default = true,
                "--install-context-menu" => opts.install_context_menu = true,
                "--uninstall-context-menu" => opts.uninstall_context_menu = true,
                "--status-default" => opts.status_default = true,
                "--version" | "-V" => opts.show_version = true,
                "--check-update" => opts.check_update = true,
                "--updated-from" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        let trimmed = val.trim();
                        if !trimmed.is_empty() {
                            opts.updated_from = Some(trimmed.to_string());
                        }
                        i += 1;
                    }
                }
                "--wait-pid" => {
                    if let Some(val) = raw_args.get(i + 1) {
                        if let Ok(pid) = val.trim().parse::<u32>() {
                            opts.wait_pid = Some(pid);
                        }
                        i += 1;
                    }
                }
                _ if lower.starts_with("/select,") || lower == "/select" => {
                    let target_raw = if lower == "/select" {
                        i += 1;
                        raw_args.get(i).map(String::as_str).unwrap_or("")
                    } else {
                        &arg["/select,".len()..]
                    };
                    let cleaned = clean_windows_path_arg(target_raw);
                    if !cleaned.is_empty() {
                        let p = PathBuf::from(&cleaned);
                        if let Some(parent) = p.parent() {
                            if !parent.as_os_str().is_empty() {
                                opts.dir = Some(parent.to_path_buf());
                            }
                        }
                        if opts.dir.is_none() && p.is_dir() {
                            opts.dir = Some(p.clone());
                        }
                        opts.select_file = Some(p);
                    }
                }
                _ if lower.starts_with("::") || lower.starts_with("shell:") => {
                    if is_recycle_bin_shell_target(&lower) {
                        opts.open_recycle_bin = true;
                    } else if is_this_pc_shell_target(&lower) {
                        opts.open_this_pc = true;
                    } else if is_this_pc_or_home_shell_target(&lower) {
                        // Open VeloFM natively (home/first drive)
                    } else {
                        // Control Panel, Network, Printers, etc. -> delegate safely to explorer.exe
                        opts.explorer_fallback_args = raw_args;
                        break;
                    }
                }
                _ if lower.starts_with("/root,") || lower == "/n" || lower == "/e" => {
                    opts.explorer_fallback_args = raw_args;
                    break;
                }
                _ => {
                    if !arg.starts_with('-') && !arg.starts_with('/') && opts.dir.is_none() {
                        let cleaned = clean_windows_path_arg(arg);
                        let candidate = PathBuf::from(&cleaned);
                        if candidate.is_dir() {
                            opts.dir = Some(candidate);
                        } else if candidate.exists() {
                            if let Some(parent) = candidate.parent() {
                                if !parent.as_os_str().is_empty() {
                                    opts.dir = Some(parent.to_path_buf());
                                }
                            }
                            opts.select_file = Some(candidate);
                        }
                    }
                }
            }
            i += 1;
        }
        opts
    }
}

/// Kind of background filesystem transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferKind {
    Copy,
    Move,
    Delete,
    Extract,
}

impl TransferKind {
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Copy => "transfer.kind.copy",
            Self::Move => "transfer.kind.move",
            Self::Delete => "transfer.kind.delete",
            Self::Extract => "transfer.kind.extract",
        }
    }
}

/// Lifecycle state of a transfer job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferState {
    Queued,
    Running,
    Paused,
    WaitingConflict,
    Completed,
    Cancelled,
    Failed,
}

impl TransferState {
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Queued => "transfer.state.queued",
            Self::Running => "transfer.state.running",
            Self::Paused => "transfer.state.paused",
            Self::WaitingConflict => "transfer.state.waiting_conflict",
            Self::Completed => "transfer.state.completed",
            Self::Cancelled => "transfer.state.cancelled",
            Self::Failed => "transfer.state.failed",
        }
    }
}

/// Background file transfer job tracked in the transfer queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferJob {
    pub id: u64,
    pub kind: TransferKind,
    pub sources: Vec<PathBuf>,
    pub destination: PathBuf,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub items_done: usize,
    pub items_total: usize,
    pub current_item: String,
    pub bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
}

/// Interactive resolution choices when a transfer destination exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictAction {
    Overwrite,
    Skip,
    RenameAuto,
    Cancel,
}

/// Details sent to the UI when a transfer encounters an existing destination file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferConflict {
    pub conflict_id: u64,
    pub job_id: u64,
    pub source_path: PathBuf,
    pub dest_path: PathBuf,
    pub source_size: u64,
    pub dest_size: u64,
    pub source_modified: Option<DateTime<Utc>>,
    pub dest_modified: Option<DateTime<Utc>>,
}

/// Parameters for parallel recursive filename & content search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub root: PathBuf,
    pub name_pattern: String,
    pub content_pattern: Option<String>,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub respect_gitignore: bool,
    pub max_results: usize,
}

/// Single search result hit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub line_number: Option<usize>,
    pub line_snippet: Option<String>,
}

/// Loaded preview payload for Preview Pane and Quick Look.
#[derive(Debug, Clone)]
pub struct PreviewData {
    pub path: PathBuf,
    pub file_size: u64,
    pub content: PreviewContent,
}

/// Variant payloads produced by the async preview loader.
#[derive(Debug, Clone)]
pub enum PreviewContent {
    Empty,
    SyntaxText {
        language: String,
        lines: Vec<PreviewStyledLine>,
        total_lines: usize,
        truncated: bool,
    },
    Image {
        width: usize,
        height: usize,
        orig_width: usize,
        orig_height: usize,
        rgba: Vec<u8>,
    },
    HexDump {
        rows: Vec<String>,
        truncated: bool,
    },
    ArchiveSummary {
        entries: Vec<ArchiveEntry>,
    },
    DirectorySummary {
        item_count: usize,
        dir_count: usize,
        file_count: usize,
        total_bytes: u64,
    },
    Error(String),
}

/// Syntax-highlighted line segments (`(rgb, text)`).
#[derive(Debug, Clone)]
pub struct PreviewStyledLine {
    pub segments: Vec<([u8; 3], String)>,
}

/// Hierarchical node built by the parallel disk usage scanner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub file_count: usize,
    pub is_dir: bool,
    pub children: Vec<DiskNode>,
}

/// Computed rectangle in a squarified treemap layout.
#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: [u8; 3],
}

/// Case transformation rule for Batch Rename Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CaseTransform {
    #[default]
    None,
    Lowercase,
    Uppercase,
    TitleCase,
    SnakeCase,
    KebabCase,
}

/// Declarative batch rename rules applied in sequence.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BatchRenameRule {
    pub find: String,
    pub replace: String,
    pub use_regex: bool,
    pub template: String,
    pub counter_start: usize,
    pub counter_step: usize,
    pub case_transform: CaseTransform,
    pub prefix: String,
    pub suffix: String,
    pub trim_whitespace: bool,
}

/// Single row in the Batch Rename live preview table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRenamePreview {
    pub original_path: PathBuf,
    pub original_name: String,
    pub new_name: String,
    pub new_path: PathBuf,
    pub has_collision: bool,
    pub is_invalid: bool,
    pub changed: bool,
}

/// Group of identical files discovered by the 3-stage BLAKE3 duplicate finder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub blake3_hex: String,
    pub file_size: u64,
    pub entries: Vec<DuplicateEntry>,
}

impl DuplicateGroup {
    /// Iterates over the file paths in this duplicate group.
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.entries.iter().map(|e| &e.path)
    }
}

/// Record representing a trashed item for undo metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecycleItem {
    pub original_path: PathBuf,
}

/// Reversible filesystem operation stored on the Undo/Redo stack.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum UndoAction {
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    BatchRename {
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    CreateFolder {
        path: PathBuf,
    },
    CreateFile {
        path: PathBuf,
    },
    Move {
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    Copy {
        created_paths: Vec<PathBuf>,
    },
    Trashed {
        items: Vec<RecycleItem>,
    },
}

/// Cryptographic and checksum digests computed for a file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHashes {
    pub path: PathBuf,
    pub crc32: String,
    pub sha256: String,
    pub blake3: String,
}

/// Metadata for a single entry inside a ZIP archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
}

/// Single row in Dual-Pane Directory Diff comparison.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirDiffItem {
    pub relative_path: String,
    pub status: DiffStatus,
    pub is_dir: bool,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub left_modified: Option<DateTime<Utc>>,
    pub right_modified: Option<DateTime<Utc>>,
}

/// Requests sent from the UI thread to background worker actors.
#[derive(Debug, Clone)]
pub enum WorkerRequest {
    ScanDir {
        pane_id: PaneId,
        tab_id: TabId,
        path: PathBuf,
        show_hidden: bool,
    },
    ScanDirConfigured {
        pane_id: PaneId,
        tab_id: TabId,
        path: PathBuf,
        show_hidden: bool,
        show_system: bool,
        sort_column: SortColumn,
        sort_direction: SortDirection,
        folders_first: bool,
        natural_sort: bool,
        enable_git_status: bool,
    },
    WatchDir {
        pane_id: PaneId,
        path: PathBuf,
    },
    RefreshDrives,
    LoadPreview {
        request_id: u64,
        path: PathBuf,
        max_bytes: usize,
    },
    LoadPreviewConfigured {
        request_id: u64,
        path: PathBuf,
        max_bytes: usize,
        syntax_theme: String,
        hex_fallback: bool,
    },
    StartTransfer {
        job: TransferJob,
    },
    PauseTransfer {
        job_id: u64,
    },
    ResumeTransfer {
        job_id: u64,
    },
    CancelTransfer {
        job_id: u64,
    },
    ResolveConflict {
        conflict_id: u64,
        action: ConflictAction,
        apply_to_all: bool,
    },
    CreateFolder {
        pane_id: PaneId,
        parent: PathBuf,
        name: String,
    },
    CreateFile {
        pane_id: PaneId,
        parent: PathBuf,
        name: String,
    },
    RenameItem {
        pane_id: PaneId,
        from: PathBuf,
        new_name: String,
    },
    ApplyBatchRename {
        pane_id: PaneId,
        previews: Vec<BatchRenamePreview>,
    },
    CheckBatchRenameCollisions {
        request_id: u64,
        paths: Vec<PathBuf>,
    },
    DeleteItems {
        pane_id: PaneId,
        paths: Vec<PathBuf>,
        permanent: bool,
    },
    Undo {
        pane_id: PaneId,
        action: UndoAction,
    },
    Redo {
        pane_id: PaneId,
        action: UndoAction,
    },
    RunSearch {
        job_id: u64,
        query: SearchQuery,
    },
    ScanDiskUsage {
        job_id: u64,
        root: PathBuf,
    },
    FindDuplicates {
        job_id: u64,
        roots: Vec<PathBuf>,
        min_size: u64,
    },
    ListArchive {
        job_id: u64,
        archive_path: PathBuf,
    },
    ExtractArchive {
        job_id: u64,
        archive_path: PathBuf,
        dest_dir: PathBuf,
        selected: Option<Vec<String>>,
    },
    ExtractArchiveWithPolicy {
        job_id: u64,
        archive_path: PathBuf,
        dest_dir: PathBuf,
        selected: Option<Vec<String>>,
        conflict_policy: ConflictPolicy,
    },
    CreateArchive {
        job_id: u64,
        sources: Vec<PathBuf>,
        dest_zip: PathBuf,
    },
    CompareDirs {
        job_id: u64,
        left: PathBuf,
        right: PathBuf,
        recursive: bool,
        verify_hash: bool,
    },
    ComputeHashes {
        request_id: u64,
        path: PathBuf,
    },
    SetFileAttributes {
        pane_id: PaneId,
        path: PathBuf,
        attributes: FileAttributes,
    },
    ComputeDirSize {
        request_id: u64,
        path: PathBuf,
    },
    ComputeMultiDirSizes {
        request_id: u64,
        paths: Vec<PathBuf>,
    },
    ComputeFolderSizes {
        pane_id: PaneId,
        tab_id: TabId,
        dirs: Vec<PathBuf>,
    },
    ComputeSingleFolderSize {
        pane_id: PaneId,
        tab_id: TabId,
        path: PathBuf,
    },
    LoadTreeChildren {
        parent: PathBuf,
        show_hidden: bool,
        show_system: bool,
    },
    ListSiblingDirs {
        pane_id: PaneId,
        tab_id: TabId,
        parent: PathBuf,
    },
    ListRecycleBin,
    RestoreRecycleItems {
        pane_id: PaneId,
        paths: Vec<PathBuf>,
    },
    RunTerminalCommand {
        request_id: u64,
        cwd: PathBuf,
        command: String,
    },
    SaveConfigAsync {
        config: Box<AppConfig>,
    },
    ExportConfig {
        path: PathBuf,
        config: Box<AppConfig>,
    },
    ImportConfig {
        path: PathBuf,
    },
    QuerySystemIntegrationStatus,
    InstallDefaultFileManager,
    UninstallDefaultFileManager,
    ToggleContextMenu {
        enabled: bool,
        menu_label: String,
    },
    CreateStartMenuShortcut,
    CheckForUpdates {
        include_prereleases: bool,
        manual: bool,
    },
    DownloadUpdate {
        release: UpdateReleaseInfo,
    },
    CancelUpdateDownload,
    CancelJob {
        job_id: u64,
    },
    // Network & Remote Connections
    MapNetworkDrive {
        request_id: u64,
        drive_letter: Option<String>,
        remote_path: String,
        username: Option<String>,
        password: Option<String>,
        persistent: bool,
        open_after_connect: bool,
    },
    DisconnectNetworkDrive {
        target: String,
        force: bool,
    },
    DiscoverLanHosts {
        request_id: u64,
    },
    EnumerateServerShares {
        request_id: u64,
        server: String,
    },
    TestNetworkConnection {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        remote_path: String,
    },
    RemoteListDir {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        username: String,
        password: String,
        remote_dir: String,
    },
    RemoteDownload {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        username: String,
        password: String,
        remote_file: String,
        local_dest: PathBuf,
    },
    RemoteUpload {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        username: String,
        password: String,
        local_file: PathBuf,
        remote_dest: String,
    },
    RemoteMkdir {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        username: String,
        password: String,
        remote_path: String,
    },
    RemoteDelete {
        request_id: u64,
        protocol: RemoteProtocol,
        host: String,
        port: u16,
        username: String,
        password: String,
        remote_path: String,
        is_dir: bool,
    },
}

/// Metadata describing an available GitHub release and its selected Windows installer/archive asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub published_at: String,
    pub html_url: String,
    pub prerelease: bool,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: Option<u64>,
    pub is_zip: bool,
    pub expected_sha256: Option<String>,
}

/// Result of checking GitHub Releases against the running VeloFM version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate {
        current_version: String,
        latest_version: String,
    },
    UpdateAvailable(UpdateReleaseInfo),
}

/// Live auto-updater lifecycle state shared between background worker and UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        checked_at_unix: i64,
    },
    Available(UpdateReleaseInfo),
    Downloading {
        release: UpdateReleaseInfo,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Verifying {
        release: UpdateReleaseInfo,
    },
    ReadyToInstall {
        release: UpdateReleaseInfo,
        staged_exe: PathBuf,
        verified_sha256: Option<String>,
    },
    Error(String),
}

/// Alias matching design/audit docs referring to worker requests as `WorkerCommand`.
pub type WorkerCommand = WorkerRequest;

/// Events emitted by background worker actors back to the UI thread.
#[derive(Debug, Clone)]
pub enum WorkerEvent {
    DirLoaded {
        pane_id: PaneId,
        tab_id: TabId,
        path: PathBuf,
        entries: Vec<FileEntry>,
        git_branch: Option<String>,
    },
    GitStatusUpdated {
        pane_id: PaneId,
        path: PathBuf,
        branch: Option<String>,
        statuses: HashMap<PathBuf, GitFileStatus>,
    },
    DirChanged {
        pane_id: PaneId,
        path: PathBuf,
    },
    DrivesLoaded {
        drives: Vec<DriveInfo>,
        known_folders: Vec<(String, PathBuf)>,
    },
    TreeChildrenLoaded {
        parent: PathBuf,
        children: Vec<PathBuf>,
    },
    SiblingDirsLoaded {
        pane_id: PaneId,
        tab_id: TabId,
        parent: PathBuf,
        siblings: Vec<PathBuf>,
    },
    PreviewLoaded {
        request_id: u64,
        data: PreviewData,
    },
    TransferProgress {
        job: TransferJob,
    },
    TransferConflict {
        conflict: TransferConflict,
    },
    TransferFinished {
        job_id: u64,
        undo_action: Option<UndoAction>,
        error: Option<String>,
    },
    OperationComplete {
        pane_id: PaneId,
        message: String,
        undo_action: Option<UndoAction>,
    },
    UndoComplete {
        pane_id: PaneId,
        message: String,
        redo_action: Option<UndoAction>,
    },
    RedoComplete {
        pane_id: PaneId,
        message: String,
        undo_action: Option<UndoAction>,
    },
    DirSizeComputed {
        request_id: u64,
        path: PathBuf,
        total_bytes: u64,
        file_count: usize,
        dir_count: usize,
    },
    MultiDirSizeComputed {
        request_id: u64,
        total_bytes: u64,
        file_count: usize,
        dir_count: usize,
    },
    FolderSizeUpdated {
        pane_id: PaneId,
        tab_id: TabId,
        path: PathBuf,
        total_bytes: u64,
    },
    BatchRenameCollisionsChecked {
        request_id: u64,
        external_collisions: Vec<PathBuf>,
    },
    AttributesUpdated {
        pane_id: PaneId,
        path: PathBuf,
        attributes: FileAttributes,
        error: Option<String>,
    },
    RecycleBinLoaded {
        items: Vec<RecycleItem>,
    },
    SearchHit {
        job_id: u64,
        hit: SearchHit,
    },
    SearchFinished {
        job_id: u64,
        total_hits: usize,
    },
    DiskUsageFinished {
        job_id: u64,
        root: DiskNode,
    },
    DuplicatesProgress {
        job_id: u64,
        stage: u8,
        processed: usize,
        total: usize,
    },
    DuplicatesFinished {
        job_id: u64,
        groups: Vec<DuplicateGroup>,
    },
    ArchiveListed {
        job_id: u64,
        archive_path: PathBuf,
        entries: Vec<ArchiveEntry>,
    },
    ArchiveFinished {
        job_id: u64,
        message: String,
    },
    DirDiffFinished {
        job_id: u64,
        items: Vec<DirDiffItem>,
    },
    HashesComputed {
        request_id: u64,
        hashes: FileHashes,
    },
    TerminalOutput {
        request_id: u64,
        command: String,
        output: String,
        is_error: bool,
    },
    ConfigSaved {
        result: Result<(), String>,
    },
    ConfigExported {
        path: PathBuf,
        result: Result<(), String>,
    },
    ConfigImported {
        path: PathBuf,
        result: Result<Box<AppConfig>, String>,
    },
    SystemIntegrationStatusLoaded {
        status: SystemIntegrationStatus,
    },
    SystemIntegrationActionFinished {
        message: String,
        status: SystemIntegrationStatus,
        is_error: bool,
    },
    UpdateCheckFinished {
        result: Result<UpdateCheckOutcome, String>,
        manual: bool,
        checked_at_unix: i64,
    },
    UpdateDownloadProgress {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    UpdateVerifying,
    UpdateReadyToInstall {
        release: UpdateReleaseInfo,
        staged_exe: PathBuf,
        verified_sha256: Option<String>,
    },
    UpdateFailed {
        message: String,
        cancelled: bool,
    },
    // Network & Remote Connections
    WslDistrosLoaded {
        distros: Vec<WslDistro>,
    },
    NetworkDriveMapped {
        request_id: u64,
        mapped_path: Result<String, String>,
        open_after_connect: bool,
    },
    NetworkDriveDisconnected {
        target: String,
        result: Result<(), String>,
    },
    LanHostsDiscovered {
        request_id: u64,
        hosts: Result<Vec<NetworkHost>, String>,
    },
    ServerSharesListed {
        request_id: u64,
        server: String,
        shares: Result<Vec<NetworkShare>, String>,
    },
    NetworkTestCompleted {
        request_id: u64,
        result: NetworkTestResult,
    },
    RemoteDirListed {
        request_id: u64,
        remote_dir: String,
        entries: Result<Vec<RemoteEntry>, String>,
    },
    RemoteOpFinished {
        request_id: u64,
        message: Result<String, String>,
    },
    Error {
        pane_id: Option<PaneId>,
        tab_id: Option<TabId>,
        context: String,
        message: String,
    },
}

impl WorkerEvent {
    /// Constructs an unscoped worker error event.
    pub fn error(context: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Error {
            pane_id: None,
            tab_id: None,
            context: context.into(),
            message: message.into(),
        }
    }

    /// Constructs a pane/tab-scoped worker error event so non-active tabs can clear loading state.
    pub fn scoped_error(
        pane_id: Option<PaneId>,
        tab_id: Option<TabId>,
        context: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::Error {
            pane_id,
            tab_id,
            context: context.into(),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_options_parses_all_flags() {
        let opts = CliOptions::parse_from([
            "--dir",
            "C:\\Windows",
            "--lang",
            "tr",
            "--theme",
            "mocha",
            "--dual-pane",
            "--preview",
            "--open-tool",
            "treemap",
            "--screenshot",
            "out.png",
        ]);
        assert_eq!(opts.dir, Some(PathBuf::from("C:\\Windows")));
        assert_eq!(opts.lang, Some(Language::Tr));
        assert_eq!(opts.theme, Some(ThemeKind::CatppuccinMocha));
        assert!(opts.dual_pane);
        assert!(opts.preview);
        assert_eq!(opts.open_tool, Some(ActiveTool::Treemap));
        assert_eq!(opts.screenshot, Some(PathBuf::from("out.png")));
    }

    #[test]
    fn cli_options_parses_windows_shell_and_select_args() {
        let sel = CliOptions::parse_from(["/select,\"C:\\Windows\\notepad.exe\""]);
        assert_eq!(sel.dir, Some(PathBuf::from("C:\\Windows")));
        assert_eq!(sel.select_file, Some(PathBuf::from("C:\\Windows\\notepad.exe")));
        assert!(sel.explorer_fallback_args.is_empty());

        let ctrl = CliOptions::parse_from(["::{26EE0668-A00A-44D7-9371-BEB064C98683}"]);
        assert_eq!(
            ctrl.explorer_fallback_args,
            vec!["::{26EE0668-A00A-44D7-9371-BEB064C98683}"]
        );

        let this_pc = CliOptions::parse_from(["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"]);
        assert!(this_pc.explorer_fallback_args.is_empty());
        assert!(!this_pc.open_recycle_bin);

        let recycle = CliOptions::parse_from(["::{645FF040-5081-101B-9F08-00AA002F954E}"]);
        assert!(recycle.open_recycle_bin);
        assert!(recycle.explorer_fallback_args.is_empty());

        let inst = CliOptions::parse_from(["--install-default"]);
        assert!(inst.install_default);

        let drive_fix = CliOptions::parse_from(["C:\""]);
        assert_eq!(drive_fix.dir, Some(PathBuf::from("C:\\")));

        let ver = CliOptions::parse_from(["-V"]);
        assert!(ver.show_version);
        let ver_long = CliOptions::parse_from(["--version", "--check-update"]);
        assert!(ver_long.show_version);
        assert!(ver_long.check_update);

        let relaunch = CliOptions::parse_from([
            "--updated-from",
            "0.1.0",
            "--wait-pid",
            "4242",
            "--dir",
            "D:\\Work",
        ]);
        assert_eq!(relaunch.updated_from.as_deref(), Some("0.1.0"));
        assert_eq!(relaunch.wait_pid, Some(4242));
        assert_eq!(relaunch.dir, Some(PathBuf::from("D:\\Work")));
    }
}
