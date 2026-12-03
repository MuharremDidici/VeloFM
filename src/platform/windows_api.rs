use crate::model::{DriveInfo, DriveKind, FileAttributes, RecycleItem};
use std::ffi::{c_void, OsStr, OsString};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, ERROR_ALREADY_EXISTS, HANDLE, HGLOBAL, HINSTANCE, HWND,
    POINT,
};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetFileAttributesW, GetLogicalDrives,
    GetVolumeInformationW, SetFileAttributesW, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows_sys::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows_sys::Win32::UI::Shell::{
    DragQueryFileW, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, SHEmptyRecycleBinW,
    SHGetKnownFolderPath, ShellExecuteW, DROPFILES, HDROP, SEE_MASK_INVOKEIDLIST,
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
};

const DWMWA_USE_IMMUTABLE_DARK_MODE_V2: u32 = 20;
const DWMWA_USE_IMMUTABLE_DARK_MODE_V1: u32 = 19;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_TEXT_COLOR: u32 = 36;
const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const DRIVES_CACHE_TTL: Duration = Duration::from_secs(2);
const DRIVE_PROBE_TIMEOUT: Duration = Duration::from_millis(1200);
const MEMORY_CACHE_TTL: Duration = Duration::from_millis(1200);

#[link(name = "kernel32")]
extern "system" {
    fn SetThreadErrorMode(dw_new_mode: u32, lp_old_mode: *mut u32) -> i32;
    fn CreateMutexW(
        lp_mutex_attributes: *const c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> HANDLE;
    fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
}

struct ThreadErrorModeGuard {
    previous: u32,
    active: bool,
}

impl ThreadErrorModeGuard {
    fn fail_critical_errors() -> Self {
        let mut previous = 0u32;
        // SAFETY: Valid pointer to stack `u32`; restores previous mode on drop.
        let ok = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut previous) };
        Self {
            previous,
            active: ok != 0,
        }
    }
}

impl Drop for ThreadErrorModeGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: Restores the thread error mode saved in `fail_critical_errors`.
            unsafe {
                let mut ignored = 0u32;
                SetThreadErrorMode(self.previous, &mut ignored);
            }
        }
    }
}

type DrivesCacheState = Option<(Instant, Vec<DriveInfo>)>;
static DRIVES_CACHE: OnceLock<Mutex<DrivesCacheState>> = OnceLock::new();

struct MemoryCache {
    sys: sysinfo::System,
    last_refresh: Option<Instant>,
    last_mb: Option<f64>,
}

static MEMORY_CACHE: OnceLock<Mutex<MemoryCache>> = OnceLock::new();

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(pv: *const c_void);
}

#[repr(C)]
struct ShellExecuteInfoW {
    cb_size: u32,
    f_mask: u32,
    hwnd: HWND,
    lp_verb: *const u16,
    lp_file: *const u16,
    lp_parameters: *const u16,
    lp_directory: *const u16,
    n_show: i32,
    h_inst_app: HINSTANCE,
    lp_id_list: *mut c_void,
    lp_class: *const u16,
    hkey_class: *mut c_void,
    dw_hot_key: u32,
    h_icon_or_monitor: *mut c_void,
    h_process: HANDLE,
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteExW(pexecinfo: *mut ShellExecuteInfoW) -> i32;
    fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn GetActiveWindow() -> HWND;
    fn EnumWindows(lp_enum_func: extern "system" fn(HWND, isize) -> i32, l_param: isize) -> i32;
    fn GetWindowThreadProcessId(h_wnd: HWND, lpdw_process_id: *mut u32) -> u32;
    fn IsWindowVisible(h_wnd: HWND) -> i32;
    fn LoadImageW(
        h_inst: HINSTANCE,
        name: *const u16,
        r#type: u32,
        cx: i32,
        cy: i32,
        fu_load: u32,
    ) -> HANDLE;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn SendMessageW(h_wnd: HWND, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn SetClassLongPtrW(h_wnd: HWND, n_index: i32, dw_new_long: isize) -> usize;
}

struct FindOwnWindowState {
    pid: u32,
    found: HWND,
}

extern "system" fn enum_own_window_cb(hwnd: HWND, lparam: isize) -> i32 {
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let state = &mut *(lparam as *mut FindOwnWindowState);
        let mut win_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, &mut win_pid);
        if win_pid == state.pid {
            state.found = hwnd;
            return 0;
        }
    }
    1
}

/// Encodes a Rust `OsStr` into a null-terminated UTF-16 buffer for Win32 `*W` APIs.
fn to_wide_null(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Decodes a null-terminated UTF-16 slice into a Rust `String`.
fn from_wide_slice(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .into_owned()
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, String> {
        // SAFETY: Passing NULL associates the open clipboard with the current task.
        let ok = unsafe { OpenClipboard(null_mut()) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!("OpenClipboard failed (Win32 error {err})"));
        }
        Ok(Self)
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Only constructed after a successful OpenClipboard.
        unsafe {
            CloseClipboard();
        }
    }
}

struct GlobalLockGuard {
    handle: HGLOBAL,
    ptr: *mut c_void,
}

impl GlobalLockGuard {
    fn lock(handle: HGLOBAL) -> Result<Self, String> {
        if handle.is_null() {
            return Err("Null HGLOBAL handle".to_string());
        }
        // SAFETY: `handle` is a valid non-null HGLOBAL returned by GlobalAlloc or GetClipboardData.
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            let err = unsafe { GetLastError() };
            return Err(format!("GlobalLock failed (Win32 error {err})"));
        }
        Ok(Self { handle, ptr })
    }

    fn as_ptr(&self) -> *const c_void {
        self.ptr
    }

    fn as_mut_ptr(&mut self) -> *mut c_void {
        self.ptr
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: Matches the successful GlobalLock in `lock()`.
        unsafe {
            GlobalUnlock(self.handle);
        }
    }
}

/// Allocates a moveable global memory block and initializes it via `writer`.
/// Transfers ownership to the caller (for `SetClipboardData`); frees on failure.
unsafe fn alloc_hglobal(size: usize, writer: impl FnOnce(*mut u8)) -> Result<HGLOBAL, String> {
    let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size);
    if hmem.is_null() {
        let err = GetLastError();
        return Err(format!("GlobalAlloc({size}) failed (Win32 error {err})"));
    }
    match GlobalLockGuard::lock(hmem) {
        Ok(mut guard) => {
            writer(guard.as_mut_ptr() as *mut u8);
            Ok(hmem)
        }
        Err(e) => {
            GlobalFree(hmem);
            Err(e)
        }
    }
}

/// Sets Windows 11 DWM immersive dark mode on the top-level window titlebar.
pub fn set_dark_titlebar(hwnd: isize, dark: bool) {
    apply_window_chrome_impl(hwnd, dark, None);
}

static ICON_APPLIED_HWNDS: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();

/// Sets an explicit Windows AppUserModelID so Taskbar & Start Menu group VeloFM cleanly.
pub fn set_process_app_user_model_id(app_id: &str) {
    let wide = to_wide_null(app_id);
    // SAFETY: Valid null-terminated UTF-16 string pointer.
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

/// Applies the embedded PE resource icon (`ID 1`) to both `ICON_BIG` (Taskbar/Alt-Tab) and
/// `ICON_SMALL` (Titlebar) as well as window class icon pointers (`GCLP_HICON` / `GCLP_HICONSM`).
fn apply_window_icons(target: HWND) {
    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x8000;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const GCLP_HICON: i32 = -14;
    const GCLP_HICONSM: i32 = -34;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;

    let hwnd_key = target as isize;
    let applied = ICON_APPLIED_HWNDS.get_or_init(|| Mutex::new(Vec::new()));
    if applied.lock().unwrap().contains(&hwnd_key) {
        return;
    }

    // SAFETY: `target` is a valid non-null HWND from Win32 and `LoadImageW` loads shared PE icon ID 1.
    unsafe {
        let hinst = GetModuleHandleW(null());
        if hinst.is_null() {
            return;
        }
        let big_w = GetSystemMetrics(SM_CXICON).max(32);
        let big_h = GetSystemMetrics(SM_CYICON).max(32);
        let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
        let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);

        // MAKEINTRESOURCEW(1): Win32 integer resource ID 1 encoded in low 16 bits of pointer.
        let icon_res_id = std::ptr::without_provenance::<u16>(1);
        let hicon_big = LoadImageW(hinst, icon_res_id, IMAGE_ICON, big_w, big_h, LR_SHARED);
        let hicon_small = LoadImageW(hinst, icon_res_id, IMAGE_ICON, sm_w, sm_h, LR_SHARED);

        let mut any_applied = false;
        if !hicon_big.is_null() {
            SendMessageW(target, WM_SETICON, ICON_BIG, hicon_big as isize);
            SetClassLongPtrW(target, GCLP_HICON, hicon_big as isize);
            any_applied = true;
        }
        if !hicon_small.is_null() {
            SendMessageW(target, WM_SETICON, ICON_SMALL, hicon_small as isize);
            SetClassLongPtrW(target, GCLP_HICONSM, hicon_small as isize);
            any_applied = true;
        }
        if any_applied {
            applied.lock().unwrap().push(hwnd_key);
        }
    }
}

/// Applies theme-synchronized Windows 11 DWM titlebar caption, text, and border colors
/// alongside dark/light immersive mode. Gracefully no-ops on Windows 10 for unsupported attributes.
pub fn apply_window_chrome(
    hwnd: isize,
    dark: bool,
    caption_rgb: [u8; 3],
    text_rgb: [u8; 3],
    border_rgb: [u8; 3],
) {
    apply_window_chrome_impl(hwnd, dark, Some((caption_rgb, text_rgb, border_rgb)));
}

#[inline]
fn rgb_to_colorref(rgb: [u8; 3]) -> u32 {
    ((rgb[2] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[0] as u32)
}

fn apply_window_chrome_impl(
    hwnd: isize,
    dark: bool,
    colors: Option<([u8; 3], [u8; 3], [u8; 3])>,
) {
    // SAFETY: GetActiveWindow and DwmSetWindowAttribute are safe when given a valid or zero HWND.
    unsafe {
        let target: HWND = if hwnd != 0 {
            hwnd as HWND
        } else {
            let active = GetActiveWindow();
            if !active.is_null() {
                active
            } else {
                let mut state = FindOwnWindowState {
                    pid: std::process::id(),
                    found: null_mut(),
                };
                EnumWindows(
                    enum_own_window_cb,
                    (&mut state as *mut FindOwnWindowState) as isize,
                );
                state.found
            }
        };
        if target.is_null() {
            return;
        }
        apply_window_icons(target);
        let use_dark: i32 = i32::from(dark);
        let hr = DwmSetWindowAttribute(
            target,
            DWMWA_USE_IMMUTABLE_DARK_MODE_V2,
            (&use_dark as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        if hr < 0 {
            let _ = DwmSetWindowAttribute(
                target,
                DWMWA_USE_IMMUTABLE_DARK_MODE_V1,
                (&use_dark as *const i32).cast(),
                size_of::<i32>() as u32,
            );
        }
        if let Some((cap, txt, brd)) = colors {
            let cap_ref = rgb_to_colorref(cap);
            let txt_ref = rgb_to_colorref(txt);
            let brd_ref = rgb_to_colorref(brd);
            let _ = DwmSetWindowAttribute(
                target,
                DWMWA_CAPTION_COLOR,
                (&cap_ref as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                target,
                DWMWA_TEXT_COLOR,
                (&txt_ref as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                target,
                DWMWA_BORDER_COLOR,
                (&brd_ref as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

/// Invalidates the cached drive list so the next `enumerate_drives()` probes live volumes.
pub fn invalidate_drives_cache() {
    if let Some(cache) = DRIVES_CACHE.get() {
        *cache.lock().unwrap() = None;
    }
}

fn probe_single_drive(root_str: &str) -> (String, String, u64, u64) {
    let _err_guard = ThreadErrorModeGuard::fail_critical_errors();
    let root_wide = to_wide_null(root_str);

    let mut volume_name = [0u16; 261];
    let mut fs_name = [0u16; 64];
    // SAFETY: Win32 volume/drive query functions write into bounded stack buffers.
    let vol_ok = unsafe {
        GetVolumeInformationW(
            root_wide.as_ptr(),
            volume_name.as_mut_ptr(),
            volume_name.len() as u32,
            null_mut(),
            null_mut(),
            null_mut(),
            fs_name.as_mut_ptr(),
            fs_name.len() as u32,
        )
    };

    let (label, file_system) = if vol_ok != 0 {
        (from_wide_slice(&volume_name), from_wide_slice(&fs_name))
    } else {
        (String::new(), String::new())
    };

    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let space_ok = unsafe {
        GetDiskFreeSpaceExW(
            root_wide.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            null_mut(),
        )
    };
    if space_ok == 0 {
        free_avail = 0;
        total_bytes = 0;
    }

    (label, file_system, total_bytes, free_avail)
}

/// Enumerates logical drives with labels, filesystem names, and capacity info.
/// Uses a short 2s cache, skips blocking optical probes on `DRIVE_CDROM`, suppresses Win32
/// critical error popups (`SEM_FAILCRITICALERRORS`), and probes drives in parallel with a timeout.
pub fn enumerate_drives() -> Vec<DriveInfo> {
    let cache = DRIVES_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap();
        if let Some((ts, ref cached)) = *guard {
            if ts.elapsed() < DRIVES_CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let drives = enumerate_drives_uncached();
    *cache.lock().unwrap() = Some((Instant::now(), drives.clone()));
    drives
}

/// Probes logical drives in parallel without reading from the short-lived drive cache.
pub fn enumerate_drives_uncached() -> Vec<DriveInfo> {
    let _err_guard = ThreadErrorModeGuard::fail_critical_errors();
    // SAFETY: `GetLogicalDrives` takes no pointers and returns a bitmask of drive letters.
    let mask = unsafe { GetLogicalDrives() };
    let mut slots: Vec<DriveInfo> = Vec::new();
    let mut probe_targets: Vec<(usize, String, DriveKind)> = Vec::new();

    for bit in 0..26u8 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let drive_char = (b'A' + bit) as char;
        let letter = format!("{drive_char}:");
        let root_str = format!("{drive_char}:\\");
        let root_wide = to_wide_null(&root_str);

        let raw_type = unsafe { GetDriveTypeW(root_wide.as_ptr()) };
        let kind = match raw_type {
            DRIVE_FIXED => DriveKind::Fixed,
            DRIVE_REMOVABLE => DriveKind::Removable,
            DRIVE_REMOTE => DriveKind::Network,
            DRIVE_CDROM => DriveKind::CdRom,
            DRIVE_RAMDISK => DriveKind::RamDisk,
            _ => DriveKind::Unknown,
        };

        let slot_idx = slots.len();
        slots.push(DriveInfo {
            letter,
            path: PathBuf::from(&root_str),
            label: String::new(),
            kind,
            file_system: String::new(),
            total_bytes: 0,
            free_bytes: 0,
            remote_target: None,
        });

        // Skip `GetVolumeInformationW` / `GetDiskFreeSpaceExW` on optical drives to prevent stalls.
        if kind != DriveKind::CdRom {
            probe_targets.push((slot_idx, root_str, kind));
        }
    }

    if probe_targets.is_empty() {
        return slots;
    }

    let (tx, rx) = crossbeam_channel::bounded::<(usize, String, String, u64, u64, Option<String>)>(
        probe_targets.len(),
    );
    let expected = probe_targets.len();
    for (idx, root_str, kind) in probe_targets {
        let tx_c = tx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("velofm-drive-probe-{idx}"))
            .spawn(move || {
                let (label, file_system, total_bytes, free_bytes) = probe_single_drive(&root_str);
                let remote_target = if kind == DriveKind::Network {
                    crate::platform::network::get_network_drive_remote_name(&root_str)
                } else {
                    None
                };
                let _ = tx_c.send((
                    idx,
                    label,
                    file_system,
                    total_bytes,
                    free_bytes,
                    remote_target,
                ));
            });
    }
    drop(tx);

    let deadline = Instant::now() + DRIVE_PROBE_TIMEOUT;
    let mut received = 0usize;
    while received < expected {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            break;
        }
        match rx.recv_timeout(rem) {
            Ok((idx, label, file_system, total_bytes, free_bytes, remote_target)) => {
                if let Some(slot) = slots.get_mut(idx) {
                    slot.label = label;
                    slot.file_system = file_system;
                    slot.total_bytes = total_bytes;
                    slot.free_bytes = free_bytes;
                    slot.remote_target = remote_target;
                }
                received += 1;
            }
            Err(_) => break,
        }
    }

    slots
}

fn resolve_known_folder(folder_id: &GUID) -> Option<PathBuf> {
    let mut raw_ptr: *mut u16 = null_mut();
    // SAFETY: SHGetKnownFolderPath allocates a PWSTR freed via CoTaskMemFree.
    let hr = unsafe { SHGetKnownFolderPath(folder_id, 0, null_mut(), &mut raw_ptr) };
    if hr < 0 || raw_ptr.is_null() {
        return None;
    }
    let path = unsafe {
        let mut len = 0usize;
        while *raw_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw_ptr, len);
        let os = OsString::from_wide(slice);
        CoTaskMemFree(raw_ptr.cast());
        PathBuf::from(os)
    };
    Some(path)
}

/// Resolves Windows Known Folders (Desktop, Downloads, Documents, Pictures, Music, Videos, Home).
/// Returns `(i18n_key, PathBuf)` pairs.
pub fn known_folders() -> Vec<(String, PathBuf)> {
    type KnownFolderSpec = (&'static str, &'static GUID, fn() -> Option<PathBuf>);
    let specs: [KnownFolderSpec; 7] = [
        ("folder.desktop", &FOLDERID_Desktop, dirs::desktop_dir),
        ("folder.downloads", &FOLDERID_Downloads, dirs::download_dir),
        ("folder.documents", &FOLDERID_Documents, dirs::document_dir),
        ("folder.pictures", &FOLDERID_Pictures, dirs::picture_dir),
        ("folder.music", &FOLDERID_Music, dirs::audio_dir),
        ("folder.videos", &FOLDERID_Videos, dirs::video_dir),
        ("folder.home", &FOLDERID_Profile, dirs::home_dir),
    ];

    let mut out = Vec::with_capacity(specs.len());
    for (key, guid, fallback) in specs {
        if let Some(path) = resolve_known_folder(guid).or_else(fallback) {
            if path.exists() {
                out.push((key.to_string(), path));
            }
        }
    }
    out
}

/// Copies or cuts file paths into the native Windows `CF_HDROP` clipboard with `Preferred DropEffect`.
pub fn clipboard_set_files(paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
    if paths.is_empty() {
        return Err("No file paths provided to copy to clipboard".to_string());
    }

    let mut wide_list: Vec<u16> = Vec::new();
    for path in paths {
        wide_list.extend(path.as_os_str().encode_wide());
        wide_list.push(0);
    }
    wide_list.push(0); // double null terminator

    let header_size = size_of::<DROPFILES>();
    let total_bytes = header_size + wide_list.len() * size_of::<u16>();

    // SAFETY: All Win32 clipboard & HGLOBAL operations follow ownership rules:
    // once SetClipboardData succeeds, the system owns the HGLOBAL; otherwise GlobalFree runs.
    unsafe {
        let hdrop_mem = alloc_hglobal(total_bytes, |dst| {
            let header = DROPFILES {
                pFiles: header_size as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: 0,
                fWide: 1,
            };
            copy_nonoverlapping((&header as *const DROPFILES).cast::<u8>(), dst, header_size);
            copy_nonoverlapping(
                wide_list.as_ptr().cast::<u8>(),
                dst.add(header_size),
                wide_list.len() * size_of::<u16>(),
            );
        })?;

        let drop_effect: u32 = if is_cut {
            DROPEFFECT_MOVE
        } else {
            DROPEFFECT_COPY
        };
        let effect_mem = match alloc_hglobal(size_of::<u32>(), |dst| {
            copy_nonoverlapping(
                (&drop_effect as *const u32).cast::<u8>(),
                dst,
                size_of::<u32>(),
            );
        }) {
            Ok(mem) => mem,
            Err(e) => {
                GlobalFree(hdrop_mem);
                return Err(e);
            }
        };

        let _clip = match ClipboardGuard::open() {
            Ok(c) => c,
            Err(e) => {
                GlobalFree(hdrop_mem);
                GlobalFree(effect_mem);
                return Err(e);
            }
        };

        if EmptyClipboard() == 0 {
            let err = GetLastError();
            GlobalFree(hdrop_mem);
            GlobalFree(effect_mem);
            return Err(format!("EmptyClipboard failed (Win32 error {err})"));
        }

        if SetClipboardData(CF_HDROP as u32, hdrop_mem).is_null() {
            let err = GetLastError();
            GlobalFree(hdrop_mem);
            GlobalFree(effect_mem);
            return Err(format!("SetClipboardData(CF_HDROP) failed (Win32 error {err})"));
        }

        let fmt_name = to_wide_null("Preferred DropEffect");
        let drop_effect_fmt = RegisterClipboardFormatW(fmt_name.as_ptr());
        if drop_effect_fmt == 0 || SetClipboardData(drop_effect_fmt, effect_mem).is_null() {
            GlobalFree(effect_mem);
        }
    }

    Ok(())
}

/// Reads file paths and cut/copy drop effect from the native Windows `CF_HDROP` clipboard.
pub fn clipboard_get_files() -> Result<(Vec<PathBuf>, bool), String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP as u32) == 0 {
            return Ok((Vec::new(), false));
        }

        let _clip = ClipboardGuard::open()?;
        let handle = GetClipboardData(CF_HDROP as u32);
        if handle.is_null() {
            return Ok((Vec::new(), false));
        }

        let hdrop = handle as HDROP;
        let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
        let mut paths = Vec::with_capacity(count as usize);

        for idx in 0..count {
            let len = DragQueryFileW(hdrop, idx, null_mut(), 0);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let copied = DragQueryFileW(hdrop, idx, buf.as_mut_ptr(), len + 1);
            if copied > 0 {
                let os = OsString::from_wide(&buf[..copied as usize]);
                paths.push(PathBuf::from(os));
            }
        }

        let mut is_cut = false;
        let fmt_name = to_wide_null("Preferred DropEffect");
        let drop_effect_fmt = RegisterClipboardFormatW(fmt_name.as_ptr());
        if drop_effect_fmt != 0 && IsClipboardFormatAvailable(drop_effect_fmt) != 0 {
            let effect_handle = GetClipboardData(drop_effect_fmt);
            if !effect_handle.is_null() {
                if let Ok(guard) = GlobalLockGuard::lock(effect_handle as HGLOBAL) {
                    let val = *(guard.as_ptr().cast::<u32>());
                    is_cut = (val & DROPEFFECT_MOVE) != 0;
                }
            }
        }

        Ok((paths, is_cut))
    }
}

fn shell_execute_ex(verb: Option<&str>, path: &Path, f_mask: u32) -> Result<(), String> {
    let verb_w = verb.map(to_wide_null);
    let file_w = to_wide_null(path.as_os_str());
    let mut info = ShellExecuteInfoW {
        cb_size: size_of::<ShellExecuteInfoW>() as u32,
        f_mask,
        hwnd: null_mut(),
        lp_verb: verb_w.as_ref().map_or(null(), |v| v.as_ptr()),
        lp_file: file_w.as_ptr(),
        lp_parameters: null(),
        lp_directory: null(),
        n_show: SW_SHOWNORMAL,
        h_inst_app: null_mut(),
        lp_id_list: null_mut(),
        lp_class: null(),
        hkey_class: null_mut(),
        dw_hot_key: 0,
        h_icon_or_monitor: null_mut(),
        h_process: null_mut(),
    };

    // SAFETY: All pointers in `info` point to stack-pinned UTF-16 vectors valid for the call.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!(
            "ShellExecuteExW({:?}, {}) failed (Win32 error {err})",
            verb,
            path.display()
        ));
    }
    Ok(())
}

fn shell_execute_simple(verb: &str, path: &Path, params: Option<&str>) -> Result<(), String> {
    let verb_w = to_wide_null(verb);
    let file_w = to_wide_null(path.as_os_str());
    let params_w = params.map(to_wide_null);
    // SAFETY: Null-terminated UTF-16 strings remain live across ShellExecuteW.
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_w.as_ref().map_or(null(), |p| p.as_ptr()),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err(format!(
            "ShellExecuteW({verb}, {}) failed (code {})",
            path.display(),
            res as isize
        ));
    }
    Ok(())
}

/// Opens a file or folder with the default Windows shell association (`ShellExecuteW`).
pub fn shell_open(path: &Path) -> Result<(), String> {
    shell_execute_simple("open", path, None)
}

/// Shows the Windows "Open With" dialog for a file.
pub fn shell_open_with(path: &Path) -> Result<(), String> {
    if shell_execute_ex(Some("openas"), path, SEE_MASK_INVOKEIDLIST).is_ok() {
        return Ok(());
    }
    let arg = format!("shell32.dll,OpenAs_RunDLL {}", path.display());
    shell_execute_simple("open", Path::new("rundll32.exe"), Some(&arg))
}

/// Launches an executable or item elevated as Administrator (`runas`).
pub fn shell_run_as_admin(path: &Path) -> Result<(), String> {
    shell_execute_simple("runas", path, None)
}

/// Opens the native Windows file/folder Properties dialog.
pub fn shell_properties(path: &Path) -> Result<(), String> {
    shell_execute_ex(Some("properties"), path, SEE_MASK_INVOKEIDLIST)
}

/// Moves the specified paths to the Windows Recycle Bin.
pub fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    trash::delete_all(paths).map_err(|e| format!("Failed to move items to Recycle Bin: {e}"))
}

/// Empties the Windows Recycle Bin.
pub fn empty_recycle_bin() -> Result<(), String> {
    if matches!(trash::os_limited::is_empty(), Ok(true)) {
        return Ok(());
    }
    // SAFETY: NULL root empties Recycle Bin across all drives without confirmation/progress UI.
    let hr = unsafe {
        SHEmptyRecycleBinW(
            null_mut(),
            null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    };
    if hr < 0 {
        return Err(format!("SHEmptyRecycleBinW failed (HRESULT {:#010x})", hr as u32));
    }
    Ok(())
}

/// Lists items currently in the Windows Recycle Bin.
pub fn list_recycle_bin() -> Result<Vec<RecycleItem>, String> {
    let items = trash::os_limited::list()
        .map_err(|e| format!("Failed to list Recycle Bin: {e}"))?;
    Ok(items
        .into_iter()
        .map(|item| RecycleItem {
            original_path: item.original_path(),
        })
        .collect())
}

/// Restores items matching `original_paths` from the Windows Recycle Bin.
pub fn restore_recycle_items(original_paths: &[PathBuf]) -> Result<usize, String> {
    if original_paths.is_empty() {
        return Ok(0);
    }
    let mut bin_items = trash::os_limited::list()
        .map_err(|e| format!("Failed to list Recycle Bin: {e}"))?;
    // Prefer the most recently deleted item if multiple share the same original path.
    bin_items.sort_by_key(|item| std::cmp::Reverse(item.time_deleted));

    let mut to_restore = Vec::new();
    let mut remaining_targets: Vec<&PathBuf> = original_paths.iter().collect();

    for item in bin_items {
        let orig = item.original_path();
        if let Some(pos) = remaining_targets.iter().position(|p| *p == &orig) {
            to_restore.push(item);
            remaining_targets.remove(pos);
            if remaining_targets.is_empty() {
                break;
            }
        }
    }

    let count = to_restore.len();
    if count == 0 {
        return Err("Matching item(s) no longer found in Recycle Bin".to_string());
    }
    trash::os_limited::restore_all(to_restore)
        .map_err(|e| format!("Failed to restore item(s) from Recycle Bin: {e}"))?;
    Ok(count)
}

/// Reads Windows file attributes (`READONLY`, `HIDDEN`, `SYSTEM`, `ARCHIVE`, etc.).
pub fn get_file_attributes(path: &Path) -> Result<FileAttributes, String> {
    let wide = to_wide_null(path.as_os_str());
    // SAFETY: `wide` is null-terminated UTF-16.
    let raw = unsafe { GetFileAttributesW(wide.as_ptr()) };
    if raw == INVALID_FILE_ATTRIBUTES {
        let err = unsafe { GetLastError() };
        return Err(format!(
            "GetFileAttributesW({}) failed (Win32 error {err})",
            path.display()
        ));
    }
    Ok(FileAttributes::from_bits_truncate(raw))
}

/// Returns `true` if `path` is a Windows cloud-only placeholder (OneDrive Files On-Demand)
/// so background thumbnails, previews, and scanners avoid triggering implicit downloads.
pub fn is_cloud_placeholder(path: &Path) -> bool {
    get_file_attributes(path)
        .map(FileAttributes::is_cloud_only)
        .unwrap_or(false)
}

/// Sets exact Windows file attributes (`HIDDEN`, `READONLY`, `SYSTEM`, `ARCHIVE`).
pub fn set_file_attributes(path: &Path, attrs: FileAttributes) -> Result<(), String> {
    let mutable_mask = FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_ARCHIVE;
    let raw = attrs.bits() & mutable_mask;
    let wide = to_wide_null(path.as_os_str());
    // SAFETY: `wide` is null-terminated UTF-16.
    let ok = unsafe { SetFileAttributesW(wide.as_ptr(), raw) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!(
            "SetFileAttributesW({}) failed (Win32 error {err})",
            path.display()
        ));
    }
    Ok(())
}

/// Updates specific file attribute bits (`set` / `clear`) while preserving others.
pub fn update_file_attributes(
    path: &Path,
    set: FileAttributes,
    clear: FileAttributes,
) -> Result<FileAttributes, String> {
    let current = get_file_attributes(path)?;
    let next = (current | set) & !clear;
    set_file_attributes(path, next)?;
    get_file_attributes(path)
}

/// Executes a PowerShell command in `cwd` and returns combined stdout/stderr.
pub fn run_powershell_command(cwd: &Path, command: &str) -> Result<String, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }

    let working_dir = if cwd.is_dir() {
        cwd
    } else {
        Path::new(".")
    };

    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         $OutputEncoding = [System.Text.Encoding]::UTF8; \
         {trimmed}"
    );

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &wrapped,
        ])
        .current_dir(working_dir)
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
        .map_err(|e| format!("Failed to spawn powershell.exe: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim_end().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim_end().to_string();

    let combined = match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout,
        (true, false) => stderr,
        (false, false) => format!("{stdout}\n{stderr}"),
    };

    if output.status.success() {
        Ok(combined)
    } else if combined.is_empty() {
        Err(format!("PowerShell exited with status {}", output.status))
    } else {
        Err(combined)
    }
}

/// Launches an interactive external terminal window (Windows Terminal if installed,
/// falling back to standard `powershell.exe`) opened at `cwd`.
pub fn open_external_terminal(cwd: &Path) -> Result<(), String> {
    let working_dir = if cwd.is_dir() { cwd } else { Path::new(".") };
    if Command::new("wt.exe")
        .args(["-d", &working_dir.to_string_lossy()])
        .spawn()
        .is_ok()
    {
        return Ok(());
    }

    let escaped = working_dir.to_string_lossy().replace('\'', "''");
    Command::new("powershell.exe")
        .args([
            "-NoExit",
            "-Command",
            &format!("Set-Location -LiteralPath '{escaped}'"),
        ])
        .current_dir(working_dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open external PowerShell: {e}"))
}

/// Returns the current VeloFM process resident memory in MiB using `sysinfo`.
/// Cached with a >=1s TTL and reuses one `sysinfo::System` instance so per-frame UI calls are free.
pub fn current_process_memory_mb() -> Option<f64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    let cache = MEMORY_CACHE.get_or_init(|| {
        Mutex::new(MemoryCache {
            sys: System::new(),
            last_refresh: None,
            last_mb: None,
        })
    });

    let mut guard = cache.lock().unwrap();
    if let Some(last) = guard.last_refresh {
        if last.elapsed() < MEMORY_CACHE_TTL {
            return guard.last_mb;
        }
    }

    let pid = Pid::from_u32(std::process::id());
    guard.sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    let mb = guard
        .sys
        .process(pid)
        .map(|proc_info| proc_info.memory() as f64 / (1024.0 * 1024.0));
    guard.last_refresh = Some(Instant::now());
    guard.last_mb = mb;
    mb
}

/// Process-lifetime guard holding the single-instance named mutex handle.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was returned by `CreateMutexW` and is closed once on drop.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Acquires the per-user single-instance named mutex (`Local\VeloFM_SingleInstance`).
/// If another instance already holds it, restores and focuses the existing `"VeloFM"` window
/// and returns `None` so the caller can exit cleanly.
pub fn try_acquire_single_instance_or_focus() -> Option<SingleInstanceGuard> {
    try_acquire_named_instance_or_focus("Local\\VeloFM_SingleInstance", Some("VeloFM"))
}

/// Acquires the single-instance mutex, retrying briefly without focusing when relaunching after an update.
pub fn try_acquire_single_instance_with_wait(wait_for_release: bool) -> Option<SingleInstanceGuard> {
    if wait_for_release {
        for _ in 0..15 {
            if let Some(guard) =
                try_acquire_named_instance_or_focus("Local\\VeloFM_SingleInstance", None)
            {
                return Some(guard);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    try_acquire_single_instance_or_focus()
}

fn try_acquire_named_instance_or_focus(
    mutex_name: &str,
    focus_window_title: Option<&str>,
) -> Option<SingleInstanceGuard> {
    let wide_name = to_wide_null(mutex_name);
    // SAFETY: `wide_name` is null-terminated UTF-16; null security attributes use process defaults.
    let handle = unsafe { CreateMutexW(null(), 0, wide_name.as_ptr()) };
    if handle.is_null() {
        // Never block startup if the OS refuses to create a named mutex.
        return Some(SingleInstanceGuard { handle: null_mut() });
    }
    // SAFETY: Immediately inspects `GetLastError` after `CreateMutexW`.
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        // SAFETY: Closes duplicate mutex handle before focusing the existing instance window.
        unsafe {
            let _ = CloseHandle(handle);
        }
        if let Some(title) = focus_window_title {
            focus_existing_window_by_title(title);
        }
        return None;
    }
    Some(SingleInstanceGuard { handle })
}

fn focus_existing_window_by_title(window_title: &str) {
    let title = to_wide_null(window_title);
    // SAFETY: `title` is null-terminated UTF-16; Win32 window calls tolerate null/stale HWNDs.
    unsafe {
        let hwnd = FindWindowW(null(), title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_platform_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn enumerate_drives_returns_at_least_system_drive() {
        let drives = enumerate_drives();
        assert!(!drives.is_empty(), "expected at least one logical drive");
        assert!(drives.iter().any(|d| d.path.exists()));
    }

    #[test]
    fn known_folders_resolves_standard_entries() {
        let folders = known_folders();
        assert!(!folders.is_empty(), "expected at least one known folder");
        assert!(folders.iter().all(|(_, p)| p.exists()));
    }

    #[test]
    fn file_attributes_roundtrip_hidden_and_readonly() {
        let dir = make_temp_dir("attrs");
        let file = dir.join("sample.txt");
        fs::write(&file, b"hello").expect("write sample");

        let updated = update_file_attributes(
            &file,
            FileAttributes::HIDDEN | FileAttributes::READONLY,
            FileAttributes::empty(),
        )
        .expect("set attrs");
        assert!(updated.contains(FileAttributes::HIDDEN));
        assert!(updated.contains(FileAttributes::READONLY));

        let cleared = update_file_attributes(
            &file,
            FileAttributes::empty(),
            FileAttributes::HIDDEN | FileAttributes::READONLY,
        )
        .expect("clear attrs");
        assert!(!cleared.contains(FileAttributes::HIDDEN));
        assert!(!cleared.contains(FileAttributes::READONLY));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn powershell_command_runs_in_cwd() {
        let dir = make_temp_dir("ps");
        let out = run_powershell_command(&dir, "Write-Output 'velofm-ok'").expect("ps run");
        assert_eq!(out.trim(), "velofm-ok");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_instance_mutex_blocks_second_acquire_until_dropped() {
        let name = format!("Local\\VeloFM_Test_SingleInstance_{}", std::process::id());
        let first = try_acquire_named_instance_or_focus(&name, None);
        assert!(first.is_some(), "first mutex acquisition should succeed");
        let second = try_acquire_named_instance_or_focus(&name, None);
        assert!(second.is_none(), "second acquisition while first is alive should fail");
        drop(first);
        let third = try_acquire_named_instance_or_focus(&name, None);
        assert!(third.is_some(), "acquisition after drop should succeed");
    }
}
