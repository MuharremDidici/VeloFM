use crate::model::DriveInfo;
use std::path::{Path, PathBuf};

/// Sets Windows 11 DWM immersive dark mode on the top-level window titlebar.
pub fn set_dark_titlebar(_hwnd: isize, _dark: bool) {}

/// Enumerates logical drives with labels, filesystem names, and capacity info.
pub fn enumerate_drives() -> Vec<DriveInfo> {
    Vec::new()
}

/// Resolves Windows Known Folders (Desktop, Downloads, Documents, Pictures, Music, Videos).
/// Returns `(i18n_key, PathBuf)` pairs.
pub fn known_folders() -> Vec<(String, PathBuf)> {
    Vec::new()
}

/// Copies or cuts file paths into the native Windows `CF_HDROP` clipboard with `Preferred DropEffect`.
pub fn clipboard_set_files(_paths: &[PathBuf], _is_cut: bool) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Reads file paths and cut/copy drop effect from the native Windows `CF_HDROP` clipboard.
pub fn clipboard_get_files() -> Result<(Vec<PathBuf>, bool), String> {
    Ok((Vec::new(), false))
}

/// Opens a file or folder with the default Windows shell association (`ShellExecuteW`).
pub fn shell_open(_path: &Path) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Shows the Windows "Open With" dialog for a file.
pub fn shell_open_with(_path: &Path) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Launches an executable or item elevated as Administrator (`runas`).
pub fn shell_run_as_admin(_path: &Path) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Opens the native Windows file/folder Properties dialog.
pub fn shell_properties(_path: &Path) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Moves the specified paths to the Windows Recycle Bin.
pub fn move_to_recycle_bin(_paths: &[PathBuf]) -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Empties the Windows Recycle Bin.
pub fn empty_recycle_bin() -> Result<(), String> {
    Err("Not yet implemented".to_string())
}

/// Executes a PowerShell command in `cwd` and returns combined stdout/stderr.
pub fn run_powershell_command(_cwd: &Path, _command: &str) -> Result<String, String> {
    Ok(String::new())
}
