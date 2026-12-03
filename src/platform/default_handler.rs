use crate::model::{config_dir, load_config, save_config, Language};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::UI::Shell::{
    SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_IDLIST, SHCNF_PATHW,
};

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
pub const UNINSTALL_REG_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\VeloFM";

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

fn reg_write_dword(subkey: &str, value_name: &str, data: u32) -> Result<(), String> {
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

    let name_w = to_wide_null(value_name);
    let bytes = data.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_DWORD,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW({subkey}\\{value_name}) failed with code {status}"));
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

fn notify_shell_item_updated(path: &Path) {
    let path_w = to_wide_null(&path.display().to_string());
    // SAFETY: Valid null-terminated UTF-16 path passed with SHCNF_PATHW | SHCNF_FLUSH.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM as i32,
            SHCNF_PATHW | SHCNF_FLUSH,
            path_w.as_ptr().cast(),
            null(),
        );
    }
}

/// Companion `.ico` path stored alongside the installed `velofm.exe`.
pub fn installed_icon_path_for(exe_path: &Path) -> PathBuf {
    exe_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("velofm.ico")
}

/// Writes the embedded `velofm.ico` file alongside `exe_path` so Start Menu / Explorer bypass stale EXE icon caches.
pub fn write_brand_icon_beside(exe_path: &Path) -> Option<PathBuf> {
    let ico_path = installed_icon_path_for(exe_path);
    if let Some(parent) = ico_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::write(&ico_path, crate::ui::widgets::VELOFM_BRAND_ICON_ICO).is_ok() {
        notify_shell_item_updated(&ico_path);
        Some(ico_path)
    } else if ico_path.exists() {
        Some(ico_path)
    } else {
        None
    }
}

/// Default per-user installation directory (`%LOCALAPPDATA%\VeloFM`).
pub fn default_install_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
        .join("VeloFM")
}

/// Stable per-user executable location so Cargo builds never collide with running default handler.
pub fn installed_exe_path() -> PathBuf {
    default_install_dir().join("velofm.exe")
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

/// Per-user Desktop shortcut path.
pub fn desktop_shortcut_path() -> PathBuf {
    dirs::desktop_dir()
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
                .join("Desktop")
        })
        .join("VeloFM.lnk")
}

/// Formats a Windows shell command string for `HKCU\...\command`.
pub fn format_shell_command(exe_path: &Path, arg_placeholder: &str) -> String {
    format!("\"{}\" \"{}\"", exe_path.display(), arg_placeholder)
}

/// Terminates any OTHER running `velofm.exe` instances so binary replacement never hits file locks.
pub fn stop_other_velofm_processes() {
    let my_pid = std::process::id();
    let filter = format!("PID ne {my_pid}");
    let _ = Command::new("taskkill.exe")
        .args(["/IM", "velofm.exe", "/F", "/FI", &filter])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(180));
}

/// Removes stale persisted eframe window state (`app.ron`) if it contains a crushed tiny height (`y < 400`).
pub fn heal_crushed_eframe_window_state() {
    let ron_path = config_dir().join("data").join("app.ron");
    if let Ok(raw) = fs::read_to_string(&ron_path) {
        if let Some(pos) = raw.find("inner_size_points:Some((") {
            let tail = &raw[pos..];
            if let Some(end) = tail.find("))") {
                let snippet = &tail[..end];
                if let Some(y_pos) = snippet.find("y:") {
                    let after_y = snippet[y_pos + 2..].trim();
                    if let Ok(h) = after_y.parse::<f32>() {
                        if h < 420.0 {
                            let _ = fs::remove_file(&ron_path);
                        }
                    }
                }
            }
        }
    }
}

/// Installs `source_exe` into `dest_dir\velofm.exe`, closing other `velofm.exe` processes first.
pub fn install_binary_from_to(source_exe: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    if !source_exe.exists() {
        return Err(format!(
            "Installer source executable not found: {}",
            source_exe.display()
        ));
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create {}: {e}", dest_dir.display()))?;
    let dest = dest_dir.join("velofm.exe");

    let same_file = match (fs::canonicalize(source_exe), fs::canonicalize(&dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same_file {
        let _ = write_brand_icon_beside(&dest);
        notify_shell_item_updated(&dest);
        heal_crushed_eframe_window_state();
        return Ok(dest);
    }

    stop_other_velofm_processes();

    let tmp = dest.with_extension("exe.tmp");
    fs::copy(source_exe, &tmp)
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
    let _ = write_brand_icon_beside(&dest);
    notify_shell_item_updated(&dest);
    heal_crushed_eframe_window_state();
    Ok(dest)
}

/// Installs the current running `velofm.exe` to `%LOCALAPPDATA%\VeloFM\velofm.exe`.
pub fn install_binary() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let dest_dir = default_install_dir();
    install_binary_from_to(&current, &dest_dir)
}

/// Creates a `.lnk` Windows shortcut at `lnk` pointing to `exe_path`.
pub fn create_shortcut_at(lnk: &Path, exe_path: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = lnk.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create shortcut folder {}: {e}", parent.display()))?;
    }
    let ico_path = write_brand_icon_beside(exe_path)
        .filter(|p| p.exists())
        .unwrap_or_else(|| exe_path.to_path_buf());
    let lnk_esc = lnk.display().to_string().replace('\'', "''");
    let exe_esc = exe_path.display().to_string().replace('\'', "''");
    let ico_esc = ico_path.display().to_string().replace('\'', "''");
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
         $sc.IconLocation = '{ico_esc},0'; \
         $sc.Description = 'VeloFM - Ultra-Fast Native Windows File Explorer'; \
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
    notify_shell_item_updated(lnk);
    notify_shell_assoc_changed();
    Ok(lnk.to_path_buf())
}

/// Creates a Start Menu shortcut (`VeloFM.lnk`) pointing to `exe_path`.
pub fn create_start_menu_shortcut(exe_path: &Path) -> Result<PathBuf, String> {
    create_shortcut_at(&start_menu_shortcut_path(), exe_path)
}

/// Creates a Desktop shortcut (`VeloFM.lnk`) pointing to `exe_path`.
pub fn create_desktop_shortcut(exe_path: &Path) -> Result<PathBuf, String> {
    create_shortcut_at(&desktop_shortcut_path(), exe_path)
}

pub fn remove_start_menu_shortcut() {
    let p = start_menu_shortcut_path();
    if p.exists() {
        let _ = fs::remove_file(p);
    }
}

pub fn remove_desktop_shortcut() {
    let p = desktop_shortcut_path();
    if p.exists() {
        let _ = fs::remove_file(p);
    }
}

/// Registers VeloFM in Windows Installed Apps / Programs & Features (`HKCU\...\Uninstall\VeloFM`).
pub fn register_windows_uninstall_entry(exe_path: &Path, version: &str) -> Result<(), String> {
    let ver = version.trim().trim_start_matches(['v', 'V']);
    let install_loc = exe_path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let exe_str = exe_path.display().to_string();
    let icon_val = write_brand_icon_beside(exe_path)
        .filter(|p| p.exists())
        .map(|p| format!("{},0", p.display()))
        .unwrap_or_else(|| format!("{exe_str},0"));
    let uninstall_cmd = format!("\"{exe_str}\" --uninstall-app");
    let modify_cmd = format!("\"{exe_str}\" --setup");
    let size_kb = fs::metadata(exe_path)
        .map(|m| ((m.len() / 1024).max(1)) as u32)
        .unwrap_or(14_000);

    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("DisplayName"), "VeloFM")?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("DisplayVersion"), ver)?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("Publisher"), "VeloFM")?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("InstallLocation"), &install_loc)?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("DisplayIcon"), &icon_val)?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("UninstallString"), &uninstall_cmd)?;
    reg_write_sz(UNINSTALL_REG_SUBKEY, Some("ModifyPath"), &modify_cmd)?;
    reg_write_sz(
        UNINSTALL_REG_SUBKEY,
        Some("URLInfoAbout"),
        "https://github.com/MuharremDidici/VeloFM",
    )?;
    reg_write_dword(UNINSTALL_REG_SUBKEY, "EstimatedSize", size_kb)?;
    reg_write_dword(UNINSTALL_REG_SUBKEY, "NoModify", 0)?;
    reg_write_dword(UNINSTALL_REG_SUBKEY, "NoRepair", 0)?;
    Ok(())
}

/// Removes the Windows Uninstall registry entry for VeloFM.
pub fn unregister_windows_uninstall_entry() -> Result<(), String> {
    reg_delete_tree(UNINSTALL_REG_SUBKEY)
}

/// Parses `"VeloFM 0.3.1"` or `"0.3.1"` into `"0.3.1"`.
pub fn parse_version_from_cli_output(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let token = trimmed.split_whitespace().last()?.trim_start_matches(['v', 'V']);
    if token.chars().next()?.is_ascii_digit() && token.contains('.') {
        Some(token.to_string())
    } else {
        None
    }
}

/// Detects the installed VeloFM version in `install_dir` safely without executing unknown binaries
/// (first checking the HKCU Uninstall registry entry, then inspecting the PE file's embedded version marker).
pub fn detect_installed_version(install_dir: &Path) -> Option<String> {
    let exe = install_dir.join("velofm.exe");
    if !exe.exists() {
        return None;
    }
    if let Some(reg_loc) = reg_read_sz(UNINSTALL_REG_SUBKEY, Some("InstallLocation")) {
        if reg_loc.eq_ignore_ascii_case(&install_dir.display().to_string()) {
            if let Some(v) = reg_read_sz(UNINSTALL_REG_SUBKEY, Some("DisplayVersion")) {
                let clean = v.trim().trim_start_matches(['v', 'V']);
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    if let Ok(bytes) = fs::read(&exe) {
        let needle = b"VELOFM_BIN_VER=";
        if let Some(pos) = bytes.windows(needle.len()).position(|w| w == needle) {
            let start = pos + needle.len();
            let end = bytes[start..]
                .iter()
                .position(|&b| b == 0 || b == b'\n' || b == b'\r')
                .unwrap_or(0)
                .min(32);
            if end > 0 {
                if let Ok(ver) = std::str::from_utf8(&bytes[start..start + end]) {
                    let clean = ver.trim().trim_start_matches(['v', 'V']);
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                }
            }
        }
        let v02_flag = b"--check-update";
        if bytes.windows(v02_flag.len()).any(|w| w == v02_flag) {
            return Some("0.2.0".to_string());
        }
    }
    Some("0.1.0".to_string())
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
    let icon_val = write_brand_icon_beside(exe_path)
        .filter(|p| p.exists())
        .map(|p| format!("{},0", p.display()))
        .unwrap_or_else(|| format!("{},0", exe_path.display()));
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

/// Registers VeloFM (`exe_path`) as default per-user Windows File Manager (`Win+E`, folders, drives).
pub fn register_default_file_manager_exe(exe_path: &Path) -> Result<(), String> {
    reg_write_sz(WIN_EXPLORER_CMD_SUBKEY, None, &format_shell_command(exe_path, "%V"))?;
    reg_write_sz(WIN_EXPLORER_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    reg_write_sz(FOLDER_CMD_SUBKEY, None, &format_shell_command(exe_path, "%1"))?;
    reg_write_sz(FOLDER_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    reg_write_sz(DIRECTORY_CMD_SUBKEY, None, &format_shell_command(exe_path, "%1"))?;
    reg_write_sz(DIRECTORY_CMD_SUBKEY, Some("DelegateExecute"), "")?;

    notify_shell_assoc_changed();
    Ok(())
}

/// Installs VeloFM as default Windows File Manager with an explicit context-menu `Language`.
/// Safe to invoke from background worker threads.
pub fn install_default_file_manager_for_lang(lang: Language) -> Result<DefaultHandlerStatus, String> {
    let exe = install_binary()?;
    let _ = create_start_menu_shortcut(&exe);
    register_default_file_manager_exe(&exe)?;
    install_context_menu_for_lang(&exe, lang)?;
    let _ = register_windows_uninstall_entry(&exe, env!("CARGO_PKG_VERSION"));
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
    let reg_exe = reg_read_sz(UNINSTALL_REG_SUBKEY, Some("InstallLocation"))
        .map(|d| PathBuf::from(d).join("velofm.exe"))
        .filter(|p| p.exists());
    let installed_exe = reg_exe.unwrap_or_else(installed_exe_path);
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

/// Explicit, user-consented installation options executed by the Setup Wizard.
#[derive(Debug, Clone)]
pub struct SetupInstallPlan {
    pub install_dir: PathBuf,
    pub source_exe: PathBuf,
    pub version: String,
    pub lang: Language,
    pub create_start_menu: bool,
    pub create_desktop_shortcut: bool,
    pub register_uninstall_entry: bool,
    pub install_context_menu: bool,
    pub set_default_explorer: bool,
    pub enable_auto_update: bool,
}

impl Default for SetupInstallPlan {
    fn default() -> Self {
        Self {
            install_dir: default_install_dir(),
            source_exe: std::env::current_exe().unwrap_or_default(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            lang: load_config().language,
            create_start_menu: true,
            create_desktop_shortcut: true,
            register_uninstall_entry: true,
            install_context_menu: true,
            // Explicit opt-in only! Never hijack Win+E without deliberate user consent.
            set_default_explorer: false,
            enable_auto_update: true,
        }
    }
}

/// Executes an explicit `SetupInstallPlan` step-by-step, reporting `(0.0..=1.0, message)`.
pub fn execute_setup_install(
    plan: &SetupInstallPlan,
    mut on_progress: impl FnMut(f32, String),
) -> Result<PathBuf, String> {
    let is_tr = plan.lang == Language::Tr;
    on_progress(
        0.10,
        if is_tr {
            format!("Kurulum klasörü hazırlanıyor: {}", plan.install_dir.display())
        } else {
            format!("Preparing install directory: {}", plan.install_dir.display())
        },
    );
    let installed_exe = install_binary_from_to(&plan.source_exe, &plan.install_dir)?;
    on_progress(
        0.38,
        if is_tr {
            format!("Uygulama kopyalandı: {}", installed_exe.display())
        } else {
            format!("Installed executable: {}", installed_exe.display())
        },
    );

    if plan.register_uninstall_entry {
        register_windows_uninstall_entry(&installed_exe, &plan.version)?;
        on_progress(
            0.52,
            if is_tr {
                "Windows Yüklü Uygulamalar / Program Kaldır kaydı oluşturuldu".into()
            } else {
                "Registered Windows Apps & Features entry".into()
            },
        );
    }

    if plan.create_start_menu {
        create_start_menu_shortcut(&installed_exe)?;
        on_progress(
            0.66,
            if is_tr {
                "Başlat Menüsü kısayolu oluşturuldu".into()
            } else {
                "Created Start Menu shortcut".into()
            },
        );
    }

    if plan.create_desktop_shortcut {
        create_desktop_shortcut(&installed_exe)?;
        on_progress(
            0.78,
            if is_tr {
                "Masaüstü kısayolu oluşturuldu".into()
            } else {
                "Created Desktop shortcut".into()
            },
        );
    }

    if plan.install_context_menu {
        install_context_menu_for_lang(&installed_exe, plan.lang)?;
        on_progress(
            0.88,
            if is_tr {
                "Windows sağ tık menüsü ('VeloFM ile Aç') kaydedildi".into()
            } else {
                "Registered Explorer right-click menu ('Open in VeloFM')".into()
            },
        );
    }

    if plan.set_default_explorer {
        register_default_file_manager_exe(&installed_exe)?;
        on_progress(
            0.94,
            if is_tr {
                "Varsayılan Windows Dosya Gezgini (Win+E) ayarlandı".into()
            } else {
                "Set as default Windows File Manager (Win+E)".into()
            },
        );
    }

    let mut cfg = load_config();
    cfg.language = plan.lang;
    cfg.auto_check_updates = plan.enable_auto_update;
    let _ = save_config(&cfg);

    on_progress(
        1.0,
        if is_tr {
            format!("Kurulum başarıyla tamamlandı (v{}).", plan.version)
        } else {
            format!("Installation completed successfully (v{}).", plan.version)
        },
    );
    Ok(installed_exe)
}

/// Uninstalls VeloFM cleanly, restoring Explorer defaults and optionally deleting `%APPDATA%\velofm`.
pub fn execute_uninstall(
    install_dir: &Path,
    remove_user_config: bool,
    lang: Language,
    mut on_progress: impl FnMut(f32, String),
) -> Result<(), String> {
    let is_tr = lang == Language::Tr;
    on_progress(
        0.15,
        if is_tr {
            "Windows Dosya Gezgini varsayılanları geri yükleniyor...".into()
        } else {
            "Restoring Windows Explorer defaults...".into()
        },
    );
    let _ = uninstall_default_file_manager();
    let _ = uninstall_context_menu();

    on_progress(
        0.40,
        if is_tr {
            "Başlat Menüsü ve Masaüstü kısayolları kaldırılıyor...".into()
        } else {
            "Removing Start Menu and Desktop shortcuts...".into()
        },
    );
    remove_start_menu_shortcut();
    remove_desktop_shortcut();

    on_progress(
        0.60,
        if is_tr {
            "Windows Program Kaldır kaydı siliniyor...".into()
        } else {
            "Removing Windows Uninstall registry entry...".into()
        },
    );
    let _ = unregister_windows_uninstall_entry();

    stop_other_velofm_processes();

    on_progress(
        0.80,
        if is_tr {
            "Uygulama dosyaları kaldırılıyor...".into()
        } else {
            "Removing application files...".into()
        },
    );
    let target_exe = install_dir.join("velofm.exe");
    let target_ico = install_dir.join("velofm.ico");
    let running_from_target = std::env::current_exe()
        .ok()
        .and_then(|c| fs::canonicalize(c).ok())
        .zip(fs::canonicalize(&target_exe).ok())
        .is_some_and(|(a, b)| a == b);

    if running_from_target {
        let exe_str = target_exe.display().to_string().replace('"', "");
        let ico_str = target_ico.display().to_string().replace('"', "");
        let dir_str = install_dir.display().to_string().replace('"', "");
        let cmd_line = format!(
            "ping 127.0.0.1 -n 3 >NUL & del /F /Q \"{exe_str}\" & del /F /Q \"{ico_str}\" & rmdir \"{dir_str}\""
        );
        let _ = Command::new("cmd.exe")
            .args(["/C", &cmd_line])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    } else {
        if target_exe.exists() {
            let _ = fs::remove_file(&target_exe);
        }
        if target_ico.exists() {
            let _ = fs::remove_file(&target_ico);
        }
        let _ = fs::remove_dir(install_dir);
    }

    if remove_user_config {
        let _ = fs::remove_dir_all(config_dir());
    }

    on_progress(
        1.0,
        if is_tr {
            "VeloFM başarıyla kaldırıldı.".into()
        } else {
            "VeloFM uninstalled cleanly.".into()
        },
    );
    Ok(())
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
        let d_lnk = desktop_shortcut_path();
        assert!(d_lnk.ends_with("VeloFM.lnk"));
    }

    #[test]
    fn context_menu_label_is_localized() {
        assert_eq!(context_menu_label(Language::En), "Open in VeloFM");
        assert_eq!(context_menu_label(Language::Tr), "VeloFM ile Aç");
    }

    #[test]
    fn setup_install_plan_defaults_do_not_hijack_explorer() {
        let plan = SetupInstallPlan::default();
        assert!(!plan.set_default_explorer);
        assert!(plan.register_uninstall_entry);
        assert!(plan.create_start_menu);
        assert!(plan.create_desktop_shortcut);
        assert!(plan.install_context_menu);
        assert!(plan.enable_auto_update);
        assert!(plan.install_dir.ends_with("VeloFM"));
    }

    #[test]
    fn parse_version_from_cli_output_handles_formats() {
        assert_eq!(
            parse_version_from_cli_output("VeloFM 0.3.1\r\n"),
            Some("0.3.1".to_string())
        );
        assert_eq!(
            parse_version_from_cli_output("v0.2.0"),
            Some("0.2.0".to_string())
        );
        assert_eq!(parse_version_from_cli_output("no version here"), None);
    }
}
