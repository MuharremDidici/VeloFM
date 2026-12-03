use crate::model::{load_config, Language};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WIN_EXPLORER_CLSID_SUBKEY: &str =
    r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const WIN_EXPLORER_CMD_SUBKEY: &str =
    r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command";
const FOLDER_OPEN_SUBKEY: &str = r"Software\Classes\Folder\shell\open";
const FOLDER_CMD_SUBKEY: &str = r"Software\Classes\Folder\shell\open\command";
const DIRECTORY_OPEN_SUBKEY: &str = r"Software\Classes\Directory\shell\open";
const DIRECTORY_CMD_SUBKEY: &str = r"Software\Classes\Directory\shell\open\command";

const CTX_DIR_SUBKEY: &str = r"Software\Classes\Directory\shell\VeloFM";
const CTX_BG_SUBKEY: &str = r"Software\Classes\Directory\Background\shell\VeloFM";
const CTX_DRIVE_SUBKEY: &str = r"Software\Classes\Drive\shell\VeloFM";

/// Current installation and Windows shell integration status for VeloFM.
#[derive(Debug, Clone)]
pub struct DefaultHandlerStatus {
    pub is_default_explorer: bool,
    pub has_context_menu: bool,
    pub installed_exe: PathBuf,
    pub is_installed_binary_present: bool,
    pub has_start_menu_shortcut: bool,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

struct HkeyGuard(HKEY);

impl Drop for HkeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid open HKEY owned by this guard.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

fn reg_write_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let subkey_w = to_wide_null(subkey);
    let mut hkey: HKEY = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({subkey}) failed with code {status}"));
    }
    let _guard = HkeyGuard(hkey);

    let name_w = value_name.map(to_wide_null);
    let data_w = to_wide_null(data);
    let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ref().map_or(null(), |v| v.as_ptr()),
            0,
            REG_SZ,
            data_w.as_ptr().cast::<u8>(),
            byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW({subkey}) failed with code {status}"));
    }
    Ok(())
}

fn reg_read_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
    let subkey_w = to_wide_null(subkey);
    let mut hkey: HKEY = null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let _guard = HkeyGuard(hkey);

    let name_w = value_name.map(to_wide_null);
    let mut byte_len: u32 = 0;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ref().map_or(null(), |v| v.as_ptr()),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS || byte_len == 0 {
        return None;
    }

    let u16_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; u16_len];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ref().map_or(null(), |v| v.as_ptr()),
            null_mut(),
            null_mut(),
            buf.as_mut_ptr().cast::<u8>(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn reg_delete_tree(subkey: &str) -> Result<(), String> {
    let subkey_w = to_wide_null(subkey);
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr()) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("RegDeleteTreeW({subkey}) failed with code {status}"))
    }
}

fn notify_shell_assoc_changed() {
    // SAFETY: Notifies Windows Explorer & Desktop of HKCU file/folder association updates.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null());
    }
}

/// Stable per-user executable location so Cargo builds never collide with running default handler.
pub fn installed_exe_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
        .join("VeloFM")
        .join("velofm.exe")
}

/// Per-user Start Menu shortcut path.
pub fn start_menu_shortcut_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("VeloFM.lnk")
}

/// Formats a Windows shell command string for `HKCU\...\command`.
pub fn format_shell_command(exe_path: &Path, arg_placeholder: &str) -> String {
    format!("\"{}\" \"{}\"", exe_path.display(), arg_placeholder)
}

/// Installs the current running `velofm.exe` to `%LOCALAPPDATA%\VeloFM\velofm.exe`.
pub fn install_binary() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let dest = installed_exe_path();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }

    let same_file = match (fs::canonicalize(&current), fs::canonicalize(&dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same_file {
        return Ok(dest);
    }

    let tmp = dest.with_extension("exe.tmp");
    fs::copy(&current, &tmp)
        .map_err(|e| format!("Failed to stage binary to {}: {e}", tmp.display()))?;
    if dest.exists() {
        if let Err(e) = fs::remove_file(&dest) {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "Cannot replace {} (close running installed VeloFM first): {e}",
                dest.display()
            ));
        }
    }
    fs::rename(&tmp, &dest)
        .map_err(|e| format!("Failed to move binary into {}: {e}", dest.display()))?;
    Ok(dest)
}

/// Creates a Start Menu shortcut (`VeloFM.lnk`) pointing to `exe_path`.
pub fn create_start_menu_shortcut(exe_path: &Path) -> Result<PathBuf, String> {
    let lnk = start_menu_shortcut_path();
    if let Some(parent) = lnk.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create Start Menu folder: {e}"))?;
    }
    let lnk_esc = lnk.display().to_string().replace('\'', "''");
    let exe_esc = exe_path.display().to_string().replace('\'', "''");
    let work_esc = exe_path
        .parent()
        .unwrap_or_else(|| Path::new("C:\\"))
        .display()
        .to_string()
        .replace('\'', "''");

    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $sc = $ws.CreateShortcut('{lnk_esc}'); \
         $sc.TargetPath = '{exe_esc}'; \
         $sc.WorkingDirectory = '{work_esc}'; \
         $sc.IconLocation = '{exe_esc},0'; \
         $sc.Description = 'VeloFM - Ultra-Fast Rust File Explorer'; \
         $sc.Save()"
    );

    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to launch PowerShell for shortcut: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Shortcut creation failed: {}", stderr.trim()));
    }
    Ok(lnk)
}

/// Returns the localized Windows Explorer context menu label for VeloFM.
pub fn context_menu_label(lang: Language) -> &'static str {
    match lang {
        Language::En => "Open in VeloFM",
        Language::Tr => "VeloFM ile Aç",
    }
}

/// Registers the localized VeloFM entry in Windows Explorer context menus (`HKCU`).
/// Safe to invoke from background worker threads.
pub fn install_context_menu(exe_path: &Path) -> Result<(), String> {
    install_context_menu_for_lang(exe_path, load_config().language)
}

/// Registers the Explorer context menu entry using an explicit UI `Language`.
/// Safe to invoke from background worker threads.
pub fn install_context_menu_for_lang(exe_path: &Path, lang: Language) -> Result<(), String> {
    let label = context_menu_label(lang);
    let icon_val = format!("{},0", exe_path.display());
    for (base, placeholder) in [
        (CTX_DIR_SUBKEY, "%1"),
        (CTX_BG_SUBKEY, "%V"),
        (CTX_DRIVE_SUBKEY, "%1"),
    ] {
        reg_write_sz(base, None, label)?;
        reg_write_sz(base, Some("Icon"), &icon_val)?;
        let cmd_sub = format!(r"{base}\command");
        reg_write_sz(&cmd_sub, None, &format_shell_command(exe_path, placeholder))?;
    }
    notify_shell_assoc_changed();
    Ok(())
}

/// Removes VeloFM entries from Windows Explorer context menus (`HKCU`).
pub fn uninstall_context_menu() -> Result<(), String> {
    reg_delete_tree(CTX_DIR_SUBKEY)?;
    reg_delete_tree(CTX_BG_SUBKEY)?;
    reg_delete_tree(CTX_DRIVE_SUBKEY)?;
    notify_shell_assoc_changed();
    Ok(())
}

/// Installs VeloFM binary, Start Menu shortcut, localized context menu, and sets VeloFM as
/// the per-user (`HKCU`) default Windows File Manager (`Win+E`, folders, drives).
/// Safe to invoke from background worker threads.
pub fn install_default_file_manager() -> Result<DefaultHandlerStatus, String> {
    install_default_file_manager_for_lang(load_config().language)
}

/// Installs VeloFM as default Windows File Manager with an explicit context-menu `Language`.
/// Safe to invoke from background worker threads.
pub fn install_default_file_manager_for_lang(lang: Language) -> Result<DefaultHandlerStatus, String> {
    let exe = install_binary()?;
    let _ = create_start_menu_shortcut(&exe);

    // 1. Win+E / Taskbar / Shell Explorer CLSID override
    reg_write_sz(WIN_EXPLORER_CMD_SUBKEY, None, &format_shell_command(&exe, "%V"))?;
    reg_write_sz(WIN_EXPLORER_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    // 2. Folder shell open override
    reg_write_sz(FOLDER_CMD_SUBKEY, None, &format_shell_command(&exe, "%1"))?;
    reg_write_sz(FOLDER_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    // 3. Directory shell open override
    reg_write_sz(DIRECTORY_CMD_SUBKEY, None, &format_shell_command(&exe, "%1"))?;
    reg_write_sz(DIRECTORY_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    // 4. Right-click context menu (localized)
    install_context_menu_for_lang(&exe, lang)?;

    notify_shell_assoc_changed();
    Ok(query_status())
}

/// Restores Windows default File Explorer cleanly by removing per-user (`HKCU`) overrides.
pub fn uninstall_default_file_manager() -> Result<DefaultHandlerStatus, String> {
    reg_delete_tree(WIN_EXPLORER_CLSID_SUBKEY)?;
    reg_delete_tree(FOLDER_OPEN_SUBKEY)?;
    reg_delete_tree(DIRECTORY_OPEN_SUBKEY)?;
    notify_shell_assoc_changed();
    Ok(query_status())
}

/// Queries live `HKCU` registry and installation status without modifying anything.
pub fn query_status() -> DefaultHandlerStatus {
    let installed_exe = installed_exe_path();
    let is_installed_binary_present = installed_exe.exists();
    let has_start_menu_shortcut = start_menu_shortcut_path().exists();

    let clsid_cmd = reg_read_sz(WIN_EXPLORER_CMD_SUBKEY, None).unwrap_or_default();
    let folder_cmd = reg_read_sz(FOLDER_CMD_SUBKEY, None).unwrap_or_default();
    let is_default_explorer = clsid_cmd.to_ascii_lowercase().contains("velofm.exe")
        && folder_cmd.to_ascii_lowercase().contains("velofm.exe");

    let has_context_menu = reg_read_sz(&format!(r"{CTX_DIR_SUBKEY}\command"), None)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .contains("velofm.exe");

    DefaultHandlerStatus {
        is_default_explorer,
        has_context_menu,
        installed_exe,
        is_installed_binary_present,
        has_start_menu_shortcut,
    }
}

/// Hands Windows virtual shell targets (Control Panel, Network, etc.) straight to `explorer.exe`.
pub fn launch_windows_explorer_fallback(args: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(r"C:\Windows\explorer.exe");
    cmd.args(args);
    cmd.spawn()
        .map_err(|e| format!("Failed to launch Windows Explorer fallback: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_command_formats_cleanly() {
        let exe = Path::new(r"C:\Users\Test\AppData\Local\VeloFM\velofm.exe");
        assert_eq!(
            format_shell_command(exe, "%1"),
            r#""C:\Users\Test\AppData\Local\VeloFM\velofm.exe" "%1""#
        );
        assert_eq!(
            format_shell_command(exe, "%V"),
            r#""C:\Users\Test\AppData\Local\VeloFM\velofm.exe" "%V""#
        );
    }

    #[test]
    fn installed_and_shortcut_paths_are_well_formed() {
        let exe = installed_exe_path();
        assert!(exe.ends_with(Path::new("VeloFM").join("velofm.exe")));
        let lnk = start_menu_shortcut_path();
        assert!(lnk.ends_with("VeloFM.lnk"));
    }

    #[test]
    fn context_menu_label_is_localized() {
        assert_eq!(context_menu_label(Language::En), "Open in VeloFM");
        assert_eq!(context_menu_label(Language::Tr), "VeloFM ile Aç");
    }
}
