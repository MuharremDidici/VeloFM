use bitflags::bitflags;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Type of filesystem entry displayed in a file pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntryKind {
    File,
    Directory,
    SymlinkFile,
    SymlinkDir,
}

impl EntryKind {
    pub fn is_dir(self) -> bool {
        matches!(self, Self::Directory | Self::SymlinkDir)
    }

    pub fn is_symlink(self) -> bool {
        matches!(self, Self::SymlinkFile | Self::SymlinkDir)
    }
}

bitflags! {
    /// Windows/POSIX file attribute flags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
    pub struct FileAttributes: u32 {
        const READONLY              = 0x0000_0001;
        const HIDDEN                = 0x0000_0002;
        const SYSTEM                = 0x0000_0004;
        const DIRECTORY             = 0x0000_0010;
        const ARCHIVE               = 0x0000_0020;
        const REPARSE_POINT         = 0x0000_0400;
        const COMPRESSED            = 0x0000_0800;
        const OFFLINE               = 0x0000_1000;
        const ENCRYPTED             = 0x0000_4000;
        const RECALL_ON_OPEN        = 0x0004_0000;
        const RECALL_ON_DATA_ACCESS = 0x0040_0000;
    }
}

impl FileAttributes {
    /// Returns `true` for Windows OneDrive / cloud-only placeholder files whose
    /// contents reside in the cloud and would trigger an automatic download if read.
    pub fn is_cloud_only(self) -> bool {
        self.intersects(Self::OFFLINE | Self::RECALL_ON_OPEN | Self::RECALL_ON_DATA_ACCESS)
    }
}

/// Git working tree status for a file or directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GitFileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    Conflicted,
    Ignored,
    Clean,
}

impl GitFileStatus {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "?",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Conflicted => "!",
            Self::Ignored => "I",
            Self::Clean => "",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Modified => "git.modified",
            Self::Added => "git.added",
            Self::Untracked => "git.untracked",
            Self::Deleted => "git.deleted",
            Self::Renamed => "git.renamed",
            Self::Conflicted => "git.conflicted",
            Self::Ignored => "git.ignored",
            Self::Clean => "git.clean",
        }
    }
}

/// Color tags assignable to files and directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TagColor {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Gray,
}

impl TagColor {
    pub const ALL: [TagColor; 7] = [
        TagColor::Red,
        TagColor::Orange,
        TagColor::Yellow,
        TagColor::Green,
        TagColor::Blue,
        TagColor::Purple,
        TagColor::Gray,
    ];

    pub fn hex(self) -> &'static str {
        match self {
            Self::Red => "#F85149",
            Self::Orange => "#FB8F44",
            Self::Yellow => "#E3B341",
            Self::Green => "#3FB950",
            Self::Blue => "#58A6FF",
            Self::Purple => "#BC8CFF",
            Self::Gray => "#8B949E",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Red => [248, 81, 73],
            Self::Orange => [251, 143, 68],
            Self::Yellow => [227, 179, 65],
            Self::Green => [63, 185, 80],
            Self::Blue => [88, 166, 255],
            Self::Purple => [188, 140, 255],
            Self::Gray => [139, 148, 158],
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Red => "tag.red",
            Self::Orange => "tag.orange",
            Self::Yellow => "tag.yellow",
            Self::Green => "tag.green",
            Self::Blue => "tag.blue",
            Self::Purple => "tag.purple",
            Self::Gray => "tag.gray",
        }
    }
}

/// Core metadata record for a single file or directory in a pane.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    pub extension: String,
    pub attributes: FileAttributes,
    pub git_status: Option<GitFileStatus>,
    pub tag: Option<TagColor>,
}

impl FileEntry {
    pub fn is_dir(&self) -> bool {
        self.kind.is_dir()
    }

    pub fn is_hidden(&self) -> bool {
        self.attributes.contains(FileAttributes::HIDDEN) || self.name.starts_with('.')
    }

    pub fn is_system(&self) -> bool {
        self.attributes.contains(FileAttributes::SYSTEM)
    }

    pub fn is_hidden_only(&self) -> bool {
        self.is_hidden() && !self.is_system()
    }

    pub fn should_display(&self, show_hidden: bool, show_system: bool) -> bool {
        if self.is_system() {
            show_system
        } else if self.is_hidden() {
            show_hidden
        } else {
            true
        }
    }

    pub fn is_archive(&self) -> bool {
        matches!(
            self.extension.to_ascii_lowercase().as_str(),
            "zip" | "7z" | "rar" | "tar" | "gz"
        )
    }
}

/// Individual duplicate file candidate carrying cached modification timestamp
/// so UI selection ("keep oldest/newest") avoids synchronous `fs::metadata` calls.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateEntry {
    pub path: PathBuf,
    pub modified: Option<DateTime<Utc>>,
}

/// Aggregate properties payload for multi-item Properties modal.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AggregateProperties {
    pub paths: Vec<PathBuf>,
    pub total_count: usize,
    pub file_count: usize,
    pub dir_count: usize,
    pub total_bytes: u64,
    pub computing_size: bool,
}

/// Cached Windows shell & Explorer integration status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SystemIntegrationStatus {
    pub is_default_explorer: bool,
    pub has_context_menu: bool,
    pub has_start_menu_shortcut: bool,
}

/// Windows drive classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    CdRom,
    RamDisk,
    Unknown,
}

/// Logical drive or mount point information displayed in the sidebar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub path: PathBuf,
    pub label: String,
    pub kind: DriveKind,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    #[serde(default)]
    pub remote_target: Option<String>,
}

/// Returns `true` when `path` is a Windows UNC network path (`\\server\share` or `\\server`)
/// and NOT a Win32 extended-length local path (`\\?\C:\...`).
pub fn is_unc_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.starts_with(r"\\?\UNC\") {
        return true;
    }
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return false;
    }
    s.starts_with(r"\\") || s.starts_with("//")
}

/// Parses a UNC path into `(server, optional_share)`.
/// Examples:
/// - `\\nas` -> `Some(("nas", None))`
/// - `\\nas\media\movies` -> `Some(("nas", Some("media")))`
pub fn parse_unc_parts(path: &Path) -> Option<(String, Option<String>)> {
    if !is_unc_path(path) {
        return None;
    }
    let raw = path.to_string_lossy();
    let trimmed = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        rest
    } else {
        raw.trim_start_matches(['\\', '/'])
    };
    let mut parts = trimmed
        .split(['\\', '/'])
        .filter(|seg| !seg.is_empty());
    let server = parts.next()?.to_string();
    let share = parts.next().map(ToString::to_string);
    Some((server, share))
}

/// Returns `Some(server)` if `path` refers to a UNC server root (`\\server` or `\\server\`),
/// or `None` if it already includes a share (`\\server\share`) or is a local path.
pub fn unc_server_root(path: &Path) -> Option<String> {
    match parse_unc_parts(path) {
        Some((server, None)) => Some(server),
        _ => None,
    }
}

/// Supported remote connection protocols in the Network Hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RemoteProtocol {
    #[default]
    Smb,
    WebDav,
    Ftp,
    Sftp,
}

impl RemoteProtocol {
    pub const ALL: [RemoteProtocol; 4] = [
        RemoteProtocol::Smb,
        RemoteProtocol::WebDav,
        RemoteProtocol::Ftp,
        RemoteProtocol::Sftp,
    ];

    pub fn default_port(self) -> u16 {
        match self {
            Self::Smb => 445,
            Self::WebDav => 443,
            Self::Ftp => 21,
            Self::Sftp => 22,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Smb => "SMB",
            Self::WebDav => "DAV",
            Self::Ftp => "FTP",
            Self::Sftp => "SFTP",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Smb => "net.proto.smb",
            Self::WebDav => "net.proto.webdav",
            Self::Ftp => "net.proto.ftp",
            Self::Sftp => "net.proto.sftp",
        }
    }
}

/// User-saved remote or network connection bookmark (passwords are never persisted).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedNetworkLocation {
    pub id: String,
    pub name: String,
    pub protocol: RemoteProtocol,
    pub host: String,
    pub port: u16,
    pub remote_path: String,
    pub username: String,
    pub drive_letter: Option<String>,
    pub reconnect_on_startup: bool,
}

impl Default for SavedNetworkLocation {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            protocol: RemoteProtocol::Smb,
            host: String::new(),
            port: 445,
            remote_path: String::new(),
            username: String::new(),
            drive_letter: None,
            reconnect_on_startup: false,
        }
    }
}

/// SMB share returned by `NetShareEnum` on a network server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkShare {
    pub name: String,
    pub unc_path: String,
    pub remark: String,
    pub is_admin_share: bool,
}

/// Server or NAS host discovered on the LAN via `WNetOpenEnumW`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkHost {
    pub name: String,
    pub unc_root: String,
    pub comment: String,
}

/// Installed Windows Subsystem for Linux distribution exposed via `\\wsl.localhost\<distro>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslDistro {
    pub name: String,
    pub unc_path: PathBuf,
    pub is_default: bool,
}

/// Directory item returned by remote FTP / SFTP sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: String,
}

/// Connectivity probe result shown in the Network Hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkTestResult {
    pub reachable: bool,
    pub latency_ms: Option<u64>,
    pub message: String,
}

impl DriveInfo {
    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            let used = self.total_bytes.saturating_sub(self.free_bytes);
            (used as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        }
    }
}

/// Available file list sort columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortColumn {
    #[default]
    Name,
    Size,
    Modified,
    Type,
    Extension,
}

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// File pane visualization mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ViewMode {
    #[default]
    Details,
    Grid,
    CompactList,
}

/// Grouping criteria for Details and Grid file views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GroupBy {
    #[default]
    None,
    Type,
    DateModified,
    Size,
    Name,
}

impl GroupBy {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Type,
        Self::DateModified,
        Self::Size,
        Self::Name,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::None => "group.none",
            Self::Type => "group.type",
            Self::DateModified => "group.date",
            Self::Size => "group.size",
            Self::Name => "group.name",
        }
    }
}

/// Directory comparison outcome for a relative path in Dual-Pane Diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiffStatus {
    Same,
    LeftOnly,
    RightOnly,
    NewerLeft,
    NewerRight,
    Different,
}

impl DiffStatus {
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Same => "diff.same",
            Self::LeftOnly => "diff.left_only",
            Self::RightOnly => "diff.right_only",
            Self::NewerLeft => "diff.newer_left",
            Self::NewerRight => "diff.newer_right",
            Self::Different => "diff.different",
        }
    }
}

/// Formats byte counts into human-readable units (B, KB, MB, GB, TB).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    format!("{val:.1} {}", UNITS[idx])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_placeholder_flags_detected() {
        assert!(!FileAttributes::ARCHIVE.is_cloud_only());
        assert!(!FileAttributes::HIDDEN.is_cloud_only());
        assert!(FileAttributes::OFFLINE.is_cloud_only());
        assert!(FileAttributes::RECALL_ON_OPEN.is_cloud_only());
        assert!(FileAttributes::RECALL_ON_DATA_ACCESS.is_cloud_only());
        assert!((FileAttributes::ARCHIVE | FileAttributes::RECALL_ON_DATA_ACCESS).is_cloud_only());
    }

    #[test]
    fn visibility_distinguishes_hidden_and_system() {
        let mut entry = FileEntry {
            name: "sys.bin".into(),
            path: PathBuf::from("C:\\sys.bin"),
            kind: EntryKind::File,
            size: 10,
            modified: None,
            created: None,
            extension: "bin".into(),
            attributes: FileAttributes::HIDDEN | FileAttributes::SYSTEM,
            git_status: None,
            tag: None,
        };
        assert!(!entry.should_display(true, false));
        assert!(entry.should_display(false, true));

        entry.attributes = FileAttributes::HIDDEN;
        assert!(!entry.should_display(false, false));
        assert!(entry.should_display(true, false));
    }

    #[test]
    fn unc_path_helpers_parse_servers_shares_and_extended_prefixes() {
        assert!(!is_unc_path(Path::new(r"C:\Users\Gaming")));
        assert!(!is_unc_path(Path::new(r"\\?\C:\Users\Gaming")));
        assert!(!is_unc_path(Path::new(r"\\.\PhysicalDrive0")));

        assert!(is_unc_path(Path::new(r"\\nas")));
        assert!(is_unc_path(Path::new(r"\\nas\media\videos")));
        assert!(is_unc_path(Path::new(r"\\?\UNC\nas\media")));

        assert_eq!(
            parse_unc_parts(Path::new(r"\\nas")),
            Some(("nas".to_string(), None))
        );
        assert_eq!(
            unc_server_root(Path::new(r"\\nas\")),
            Some("nas".to_string())
        );
        assert_eq!(unc_server_root(Path::new(r"\\nas\media")), None);
        assert_eq!(
            parse_unc_parts(Path::new(r"\\?\UNC\fileserver\shared\docs")),
            Some(("fileserver".to_string(), Some("shared".to_string())))
        );
    }
}
