use crate::model::config::{Language, ThemeKind};
use crate::model::entry::{DiffStatus, DriveInfo, FileAttributes, FileEntry, GitFileStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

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
            _ => None,
        }
    }
}

/// Parsed CLI options for startup and automated visual QA.
#[derive(Debug, Clone, Default)]
pub struct CliOptions {
    pub dir: Option<PathBuf>,
    pub lang: Option<Language>,
    pub theme: Option<ThemeKind>,
    pub dual_pane: bool,
    pub preview: bool,
    pub open_tool: Option<ActiveTool>,
    pub screenshot: Option<PathBuf>,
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
        let mut opts = Self::default();
        let mut iter = args.into_iter().map(Into::into);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--dir" => {
                    if let Some(val) = iter.next() {
                        opts.dir = Some(PathBuf::from(val));
                    }
                }
                "--lang" => {
                    if let Some(val) = iter.next() {
                        opts.lang = Language::from_cli_str(&val);
                    }
                }
                "--theme" => {
                    if let Some(val) = iter.next() {
                        opts.theme = ThemeKind::from_cli_str(&val);
                    }
                }
                "--dual-pane" => opts.dual_pane = true,
                "--preview" => opts.preview = true,
                "--open-tool" => {
                    if let Some(val) = iter.next() {
                        opts.open_tool = ActiveTool::from_cli_str(&val);
                    }
                }
                "--screenshot" => {
                    if let Some(val) = iter.next() {
                        opts.screenshot = Some(PathBuf::from(val));
                    }
                }
                _ => {
                    if !arg.starts_with('-') && opts.dir.is_none() {
                        let candidate = PathBuf::from(&arg);
                        if candidate.exists() {
                            opts.dir = Some(candidate);
                        }
                    }
                }
            }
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
    pub paths: Vec<PathBuf>,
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
        pane_id: usize,
        tab_id: u64,
        path: PathBuf,
        show_hidden: bool,
    },
    WatchDir {
        pane_id: usize,
        path: PathBuf,
    },
    RefreshDrives,
    LoadPreview {
        request_id: u64,
        path: PathBuf,
        max_bytes: usize,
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
        pane_id: usize,
        parent: PathBuf,
        name: String,
    },
    CreateFile {
        pane_id: usize,
        parent: PathBuf,
        name: String,
    },
    RenameItem {
        pane_id: usize,
        from: PathBuf,
        new_name: String,
    },
    ApplyBatchRename {
        pane_id: usize,
        previews: Vec<BatchRenamePreview>,
    },
    DeleteItems {
        pane_id: usize,
        paths: Vec<PathBuf>,
        permanent: bool,
    },
    Undo {
        pane_id: usize,
        action: UndoAction,
    },
    Redo {
        pane_id: usize,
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
        pane_id: usize,
        path: PathBuf,
        attributes: FileAttributes,
    },
    ComputeDirSize {
        request_id: u64,
        path: PathBuf,
    },
    ListRecycleBin,
    RestoreRecycleItems {
        pane_id: usize,
        paths: Vec<PathBuf>,
    },
    RunTerminalCommand {
        request_id: u64,
        cwd: PathBuf,
        command: String,
    },
    CancelJob {
        job_id: u64,
    },
}

/// Events emitted by background worker actors back to the UI thread.
#[derive(Debug, Clone)]
pub enum WorkerEvent {
    DirLoaded {
        pane_id: usize,
        tab_id: u64,
        path: PathBuf,
        entries: Vec<FileEntry>,
        git_branch: Option<String>,
    },
    GitStatusUpdated {
        pane_id: usize,
        path: PathBuf,
        branch: Option<String>,
        statuses: HashMap<PathBuf, GitFileStatus>,
    },
    DirChanged {
        pane_id: usize,
        path: PathBuf,
    },
    DrivesLoaded {
        drives: Vec<DriveInfo>,
        known_folders: Vec<(String, PathBuf)>,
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
        pane_id: usize,
        message: String,
        undo_action: Option<UndoAction>,
    },
    UndoComplete {
        pane_id: usize,
        message: String,
        redo_action: Option<UndoAction>,
    },
    RedoComplete {
        pane_id: usize,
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
    Error {
        context: String,
        message: String,
    },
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
}
