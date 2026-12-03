use crate::model::{
    NetworkHost, NetworkShare, NetworkTestResult, RemoteProtocol, WslDistro,
};
use std::ffi::{OsStr, OsString};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE, NO_ERROR,
};
use windows_sys::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows_sys::Win32::NetworkManagement::WNet::{
    WNetAddConnection2W, WNetCancelConnection2W, WNetCloseEnum, WNetConnectionDialog,
    WNetEnumResourceW, WNetGetConnectionW, WNetOpenEnumW, CONNECT_UPDATE_PROFILE, NETRESOURCEW,
    RESOURCETYPE_DISK, RESOURCEUSAGE_CONNECTABLE, RESOURCEUSAGE_CONTAINER, RESOURCE_GLOBALNET,
};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};

const RESOURCEDISPLAYTYPE_SERVER: u32 = 2;
const RESOURCEDISPLAYTYPE_SHARE: u32 = 3;
const STYPE_DISKTREE: u32 = 0;
const STYPE_MASK: u32 = 0x0000_00FF;
const MAX_PREFERRED_LENGTH: u32 = u32::MAX;

#[repr(C)]
struct SHARE_INFO_1 {
    shi1_netname: *mut u16,
    shi1_type: u32,
    shi1_remark: *mut u16,
}

#[link(name = "netapi32")]
extern "system" {
    fn NetShareEnum(
        servername: *const u16,
        level: u32,
        bufptr: *mut *mut u8,
        prefmaxlen: u32,
        entriesread: *mut u32,
        totalentries: *mut u32,
        resume_handle: *mut u32,
    ) -> u32;
}

fn to_wide_null(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    OsString::from_wide(slice).to_string_lossy().into_owned()
}

struct WNetEnumGuard(HANDLE);

impl Drop for WNetEnumGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid handle opened by `WNetOpenEnumW`.
            unsafe {
                let _ = WNetCloseEnum(self.0);
            }
        }
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid HKEY opened by `RegOpenKeyExW`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// Converts a user-provided host/share/URL into a Windows UNC target suitable for SMB or WebDAV.
pub fn normalize_remote_target(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    remote_path: &str,
) -> String {
    let raw_host = host.trim();
    let raw_path = remote_path.trim().trim_start_matches(['\\', '/']);

    match protocol {
        RemoteProtocol::Smb => {
            if raw_host.starts_with(r"\\") {
                if raw_path.is_empty() {
                    raw_host.trim_end_matches(['\\', '/']).to_string()
                } else {
                    format!(
                        "{}\\{}",
                        raw_host.trim_end_matches(['\\', '/']),
                        raw_path.replace('/', "\\")
                    )
                }
            } else if raw_host.starts_with("//") {
                let clean = raw_host.trim_start_matches('/').replace('/', "\\");
                if raw_path.is_empty() {
                    format!("\\\\{clean}")
                } else {
                    format!("\\\\{clean}\\{}", raw_path.replace('/', "\\"))
                }
            } else {
                let clean_host = raw_host.trim_matches(['\\', '/']);
                if raw_path.is_empty() {
                    format!("\\\\{clean_host}")
                } else {
                    format!("\\\\{clean_host}\\{}", raw_path.replace('/', "\\"))
                }
            }
        }
        RemoteProtocol::WebDav => {
            if raw_host.starts_with(r"\\") {
                return if raw_path.is_empty() {
                    raw_host.to_string()
                } else {
                    format!(
                        "{}\\{}",
                        raw_host.trim_end_matches(['\\', '/']),
                        raw_path.replace('/', "\\")
                    )
                };
            }
            let (is_ssl, remainder) = if let Some(r) = raw_host.strip_prefix("https://") {
                (true, r)
            } else if let Some(r) = raw_host.strip_prefix("http://") {
                (false, r)
            } else {
                (port == 443, raw_host)
            };
            let (host_port, inline_path) = match remainder.split_once('/') {
                Some((hp, p)) => (hp, p.trim_matches('/')),
                None => (remainder, ""),
            };
            let (hostname, explicit_port) = match host_port.rsplit_once(':') {
                Some((h, p_str)) if p_str.parse::<u16>().is_ok() => {
                    (h, p_str.parse::<u16>().ok())
                }
                _ => (host_port, if port > 0 { Some(port) } else { None }),
            };

            let mut unc = String::from(r"\\");
            unc.push_str(hostname);
            if is_ssl {
                unc.push_str("@SSL");
                if let Some(p) = explicit_port.filter(|&p| p != 443) {
                    unc.push('@');
                    unc.push_str(&p.to_string());
                }
            } else if let Some(p) = explicit_port.filter(|&p| p != 80) {
                unc.push('@');
                unc.push_str(&p.to_string());
            }
            unc.push_str(r"\DavWWWRoot");
            let combined_sub = match (inline_path.is_empty(), raw_path.is_empty()) {
                (true, true) => String::new(),
                (false, true) => inline_path.replace('/', "\\"),
                (true, false) => raw_path.replace('/', "\\"),
                (false, false) => format!(
                    "{}\\{}",
                    inline_path.replace('/', "\\"),
                    raw_path.replace('/', "\\")
                ),
            };
            if !combined_sub.is_empty() {
                unc.push('\\');
                unc.push_str(&combined_sub);
            }
            unc
        }
        RemoteProtocol::Ftp | RemoteProtocol::Sftp => {
            let clean_host = raw_host
                .trim_start_matches("ftp://")
                .trim_start_matches("sftp://")
                .trim_end_matches('/');
            let eff_port = if port == 0 {
                protocol.default_port()
            } else {
                port
            };
            let path_part = if raw_path.is_empty() {
                String::new()
            } else {
                format!("/{raw_path}")
            };
            format!(
                "{}://{clean_host}:{eff_port}{path_part}",
                protocol.badge().to_ascii_lowercase()
            )
        }
    }
}

/// Formats Win32 WNet error codes into clear diagnostic messages.
pub fn format_wnet_error(code: u32) -> String {
    match code {
        5 => "Access denied (Win32 error 5)".to_string(),
        53 => "Network path not found (Win32 error 53)".to_string(),
        67 => "Network name cannot be found (Win32 error 67)".to_string(),
        85 => "Drive letter is already in use (Win32 error 85)".to_string(),
        86 | 1326 => "Incorrect username or password (Win32 error 1326)".to_string(),
        1200 => "Invalid drive letter or device name (Win32 error 1200)".to_string(),
        1219 => "Multiple connections to the same server with different credentials are not allowed by Windows (Win32 error 1219)".to_string(),
        1222 => "Network is not present or not started (Win32 error 1222)".to_string(),
        1231 => "Network location cannot be reached (Win32 error 1231)".to_string(),
        2250 => "Network connection does not exist (Win32 error 2250)".to_string(),
        other => {
            let io_err = std::io::Error::from_raw_os_error(other as i32);
            format!("{io_err} (Win32 error {other})")
        }
    }
}

/// Normalizes a drive letter string like `"Z"` or `"z:\\"` to `"Z:"`.
pub fn normalize_drive_letter(raw: &str) -> Option<String> {
    let first = raw.trim().chars().next()?.to_ascii_uppercase();
    if first.is_ascii_alphabetic() {
        Some(format!("{first}:"))
    } else {
        None
    }
}

/// Maps a Windows network drive (`Z:`) or authenticates a letterless UNC path (`\\server\share`)
/// via `WNetAddConnection2W`.
pub fn map_network_drive(
    letter: Option<&str>,
    remote_path: &str,
    username: Option<&str>,
    password: Option<&str>,
    persistent: bool,
) -> Result<String, String> {
    let remote_trimmed = remote_path.trim();
    if remote_trimmed.is_empty() {
        return Err("Remote UNC path cannot be empty".to_string());
    }

    let local_norm = letter.and_then(normalize_drive_letter);
    let local_wide = local_norm.as_deref().map(to_wide_null);
    let remote_wide = to_wide_null(remote_trimmed);

    let user_clean = username.map(str::trim).filter(|s| !s.is_empty());
    let pass_clean = password.filter(|s| !s.is_empty());
    let user_wide = user_clean.map(to_wide_null);
    let pass_wide = pass_clean.map(to_wide_null);

    let mut nr: NETRESOURCEW = unsafe { std::mem::zeroed() };
    nr.dwType = RESOURCETYPE_DISK;
    nr.lpLocalName = local_wide
        .as_ref()
        .map_or(null_mut(), |v| v.as_ptr() as *mut u16);
    nr.lpRemoteName = remote_wide.as_ptr() as *mut u16;

    let flags = if persistent && local_norm.is_some() {
        CONNECT_UPDATE_PROFILE
    } else {
        0
    };

    // SAFETY: All wide pointers point to stack-pinned null-terminated UTF-16 vectors for the duration of the call.
    let err = unsafe {
        WNetAddConnection2W(
            &nr,
            pass_wide.as_ref().map_or(null(), |v| v.as_ptr()),
            user_wide.as_ref().map_or(null(), |v| v.as_ptr()),
            flags,
        )
    };

    if err != NO_ERROR {
        return Err(format_wnet_error(err));
    }

    Ok(local_norm
        .map(|l| format!("{l}\\"))
        .unwrap_or_else(|| remote_trimmed.to_string()))
}

/// Disconnects a mapped network drive (`"Z:"`) or UNC session via `WNetCancelConnection2W`.
pub fn disconnect_network_drive(name: &str, force: bool) -> Result<(), String> {
    let target = normalize_drive_letter(name).unwrap_or_else(|| name.trim().to_string());
    if target.is_empty() {
        return Err("Target drive or UNC path cannot be empty".to_string());
    }
    let wide = to_wide_null(&target);
    let flags = CONNECT_UPDATE_PROFILE;
    // SAFETY: `wide` is null-terminated UTF-16.
    let err = unsafe { WNetCancelConnection2W(wide.as_ptr(), flags, i32::from(force)) };
    if err != NO_ERROR {
        return Err(format_wnet_error(err));
    }
    Ok(())
}

/// Queries the remote UNC path backing a mapped network drive letter (e.g. `"Z:"` -> `\\nas\media`).
pub fn get_network_drive_remote_name(letter: &str) -> Option<String> {
    let norm = normalize_drive_letter(letter)?;
    let local_w = to_wide_null(&norm);
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `local_w` is null-terminated UTF-16 and `buf` has capacity `len`.
    let err = unsafe { WNetGetConnectionW(local_w.as_ptr(), buf.as_mut_ptr(), &mut len) };
    if err == ERROR_MORE_DATA && len > 0 {
        buf.resize(len as usize, 0);
        let err2 = unsafe { WNetGetConnectionW(local_w.as_ptr(), buf.as_mut_ptr(), &mut len) };
        if err2 != NO_ERROR {
            return None;
        }
    } else if err != NO_ERROR {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .into_owned();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Returns unused Windows drive letters from `Z:` down to `D:` (matching Windows Explorer order).
pub fn available_drive_letters() -> Vec<String> {
    // SAFETY: `GetLogicalDrives` takes no pointers and returns a 26-bit mask.
    let mask = unsafe { GetLogicalDrives() };
    available_drive_letters_from_mask(mask)
}

pub fn available_drive_letters_from_mask(mask: u32) -> Vec<String> {
    let mut out = Vec::new();
    for bit in (3..26u8).rev() {
        if (mask & (1u32 << bit)) == 0 {
            let ch = (b'A' + bit) as char;
            out.push(format!("{ch}:"));
        }
    }
    out
}

/// Opens the native Windows "Map Network Drive" wizard dialog (`WNetConnectionDialog`).
pub fn open_windows_map_drive_dialog() -> Result<(), String> {
    // SAFETY: Passing NULL HWND displays the modal dialog centered on screen.
    let err = unsafe { WNetConnectionDialog(null_mut(), RESOURCETYPE_DISK) };
    if err != NO_ERROR {
        return Err(format_wnet_error(err));
    }
    Ok(())
}

/// Enumerates visible SMB disk shares on `server` (e.g. `"192.168.1.10"` or `"\\nas"`)
/// via `NetShareEnum` (level 1).
pub fn enumerate_server_shares(server: &str) -> Result<Vec<NetworkShare>, String> {
    let clean_server = server.trim().trim_matches(['\\', '/']);
    if clean_server.is_empty() {
        return Err("Server name cannot be empty".to_string());
    }
    let unc_server = format!("\\\\{clean_server}");
    let server_w = to_wide_null(&unc_server);

    let mut buf_ptr: *mut u8 = null_mut();
    let mut entries_read: u32 = 0;
    let mut total_entries: u32 = 0;
    let mut resume_handle: u32 = 0;

    // SAFETY: `server_w` is null-terminated UTF-16; `NetShareEnum` allocates `buf_ptr` which is
    // freed below with `NetApiBufferFree`.
    let status = unsafe {
        NetShareEnum(
            server_w.as_ptr(),
            1,
            &mut buf_ptr,
            MAX_PREFERRED_LENGTH,
            &mut entries_read,
            &mut total_entries,
            &mut resume_handle,
        )
    };

    if status != NO_ERROR && status != ERROR_MORE_DATA {
        if !buf_ptr.is_null() {
            unsafe {
                let _ = NetApiBufferFree(buf_ptr.cast());
            }
        }
        return Err(format_wnet_error(status));
    }

    let mut shares = Vec::new();
    if !buf_ptr.is_null() && entries_read > 0 {
        unsafe {
            let slice =
                std::slice::from_raw_parts(buf_ptr.cast::<SHARE_INFO_1>(), entries_read as usize);
            for info in slice {
                if (info.shi1_type & STYPE_MASK) != STYPE_DISKTREE {
                    continue;
                }
                let name = ptr_to_string(info.shi1_netname);
                if name.is_empty() {
                    continue;
                }
                let remark = ptr_to_string(info.shi1_remark);
                let is_admin_share = name.ends_with('$');
                shares.push(NetworkShare {
                    unc_path: format!("{unc_server}\\{name}"),
                    name,
                    remark,
                    is_admin_share,
                });
            }
            let _ = NetApiBufferFree(buf_ptr.cast());
        }
    }

    shares.sort_by(|a, b| {
        a.is_admin_share
            .cmp(&b.is_admin_share)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(shares)
}

fn enum_wnet_recursive(
    parent: Option<&NETRESOURCEW>,
    depth: usize,
    deadline: Instant,
    out: &mut Vec<NetworkHost>,
) {
    if depth > 3 || Instant::now() >= deadline || out.len() >= 128 {
        return;
    }
    let mut henum: HANDLE = null_mut();
    let ptr = parent.map_or(null(), |p| p as *const NETRESOURCEW);
    let err = unsafe {
        WNetOpenEnumW(
            RESOURCE_GLOBALNET,
            RESOURCETYPE_DISK,
            0,
            ptr,
            &mut henum,
        )
    };
    if err != NO_ERROR || henum.is_null() {
        return;
    }
    let _guard = WNetEnumGuard(henum);

    let mut buf = vec![0u8; 16 * 1024];
    loop {
        if Instant::now() >= deadline || out.len() >= 128 {
            break;
        }
        let mut count: u32 = u32::MAX;
        let mut buf_size: u32 = buf.len() as u32;
        let res = unsafe {
            WNetEnumResourceW(henum, &mut count, buf.as_mut_ptr().cast(), &mut buf_size)
        };
        if res == ERROR_MORE_DATA && buf_size as usize > buf.len() {
            buf.resize(buf_size as usize, 0);
            continue;
        }
        if res == ERROR_NO_MORE_ITEMS || res != NO_ERROR || count == 0 {
            break;
        }
        let items = unsafe {
            std::slice::from_raw_parts(buf.as_ptr().cast::<NETRESOURCEW>(), count as usize)
        };
        for item in items {
            if Instant::now() >= deadline || out.len() >= 128 {
                break;
            }
            let remote = unsafe { ptr_to_string(item.lpRemoteName) };
            let comment = unsafe { ptr_to_string(item.lpComment) };
            if item.dwDisplayType == RESOURCEDISPLAYTYPE_SERVER && !remote.is_empty() {
                let name = remote.trim_start_matches('\\').to_string();
                if !out.iter().any(|h| h.unc_root.eq_ignore_ascii_case(&remote)) {
                    out.push(NetworkHost {
                        name,
                        unc_root: remote,
                        comment,
                    });
                }
            } else if item.dwDisplayType == RESOURCEDISPLAYTYPE_SHARE && !remote.is_empty() {
                if let Some((srv, _)) = crate::model::parse_unc_parts(std::path::Path::new(&remote))
                {
                    let root = format!("\\\\{srv}");
                    if !out.iter().any(|h| h.unc_root.eq_ignore_ascii_case(&root)) {
                        out.push(NetworkHost {
                            name: srv,
                            unc_root: root,
                            comment,
                        });
                    }
                }
            } else if (item.dwUsage & RESOURCEUSAGE_CONTAINER) != 0
                || (item.dwUsage & RESOURCEUSAGE_CONNECTABLE) == 0
            {
                enum_wnet_recursive(Some(item), depth + 1, deadline, out);
            }
        }
    }
}

/// Discovers LAN SMB hosts/servers via `WNetOpenEnumW` with a strict bounded timeout so UI never stalls.
pub fn discover_lan_hosts(timeout: Duration) -> Result<Vec<NetworkHost>, String> {
    let bounded = timeout.clamp(Duration::from_millis(500), Duration::from_secs(8));
    let (tx, rx) = crossbeam_channel::bounded(1);

    std::thread::Builder::new()
        .name("velofm-lan-discover".to_string())
        .spawn(move || {
            let deadline = Instant::now() + bounded;
            let mut hosts = Vec::new();
            enum_wnet_recursive(None, 0, deadline, &mut hosts);

            // Always include the local machine if it exposes SMB shares or as a quick loopback entry.
            if let Ok(comp) = std::env::var("COMPUTERNAME") {
                let root = format!("\\\\{comp}");
                if !hosts.iter().any(|h| h.unc_root.eq_ignore_ascii_case(&root)) {
                    hosts.insert(
                        0,
                        NetworkHost {
                            name: comp,
                            unc_root: root,
                            comment: "Local Computer".to_string(),
                        },
                    );
                }
            }
            let _ = tx.send(hosts);
        })
        .map_err(|e| format!("Failed to spawn LAN discovery thread: {e}"))?;

    match rx.recv_timeout(bounded + Duration::from_millis(300)) {
        Ok(hosts) => Ok(hosts),
        Err(_) => Ok(Vec::new()),
    }
}

/// Enumerates installed WSL distributions from `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`
/// with zero child-process spawning.
pub fn enumerate_wsl_distros() -> Vec<WslDistro> {
    let base_subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Lxss");
    let mut base_key: HKEY = null_mut();
    // SAFETY: Reads per-user HKCU Lxss registry key.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            base_subkey.as_ptr(),
            0,
            KEY_READ,
            &mut base_key,
        )
    };
    if status != ERROR_SUCCESS || base_key.is_null() {
        return Vec::new();
    }
    let _base_guard = RegKeyGuard(base_key);

    let default_guid = reg_query_sz(base_key, "DefaultDistribution").unwrap_or_default();
    let mut distros = Vec::new();
    let mut idx = 0u32;

    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                base_key,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if res != ERROR_SUCCESS {
            break;
        }
        idx += 1;
        let subkey_name = OsString::from_wide(&name_buf[..name_len as usize])
            .to_string_lossy()
            .into_owned();
        let sub_w = to_wide_null(&subkey_name);
        let mut child_key: HKEY = null_mut();
        let open_res = unsafe { RegOpenKeyExW(base_key, sub_w.as_ptr(), 0, KEY_READ, &mut child_key) };
        if open_res != ERROR_SUCCESS || child_key.is_null() {
            continue;
        }
        let _child_guard = RegKeyGuard(child_key);
        if let Some(distro_name) = reg_query_sz(child_key, "DistributionName") {
            let trimmed = distro_name.trim();
            if !trimmed.is_empty() {
                let localhost_unc = PathBuf::from(format!(r"\\wsl.localhost\{trimmed}"));
                let legacy_unc = PathBuf::from(format!(r"\\wsl$\{trimmed}"));
                let unc_path = if localhost_unc.exists() || !legacy_unc.exists() {
                    localhost_unc
                } else {
                    legacy_unc
                };
                distros.push(WslDistro {
                    name: trimmed.to_string(),
                    unc_path,
                    is_default: !default_guid.is_empty()
                        && subkey_name.eq_ignore_ascii_case(&default_guid),
                });
            }
        }
    }

    distros.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    distros
}

fn reg_query_sz(hkey: HKEY, value_name: &str) -> Option<String> {
    let val_w = to_wide_null(value_name);
    let mut byte_len: u32 = 0;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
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
    let status2 = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            null_mut(),
            buf.as_mut_ptr().cast::<u8>(),
            &mut byte_len,
        )
    };
    if status2 != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Tests TCP reachability + RTT latency (and SMB share availability when applicable).
pub fn test_connection(
    protocol: RemoteProtocol,
    host: &str,
    port: u16,
    remote_path: &str,
) -> NetworkTestResult {
    let raw_host = host.trim();
    if raw_host.is_empty() {
        return NetworkTestResult {
            reachable: false,
            latency_ms: None,
            message: "Host or server address is empty".to_string(),
        };
    }

    let clean_host = extract_tcp_host(protocol, raw_host);
    let eff_port = if port == 0 {
        match protocol {
            RemoteProtocol::WebDav if raw_host.starts_with("http://") => 80,
            _ => protocol.default_port(),
        }
    } else {
        port
    };

    let started = Instant::now();
    let addrs: Vec<SocketAddr> = match (clean_host.as_str(), eff_port).to_socket_addrs() {
        Ok(iter) => iter.collect(),
        Err(e) => {
            return NetworkTestResult {
                reachable: false,
                latency_ms: None,
                message: format!("DNS resolution failed for '{clean_host}': {e}"),
            };
        }
    };
    if addrs.is_empty() {
        return NetworkTestResult {
            reachable: false,
            latency_ms: None,
            message: format!("No network address found for '{clean_host}'"),
        };
    }

    let timeout = Duration::from_millis(2500);
    let mut last_err = String::new();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(_stream) => {
                let rtt = started.elapsed().as_millis() as u64;
                if protocol == RemoteProtocol::Smb {
                    let target = normalize_remote_target(protocol, raw_host, eff_port, remote_path);
                    let p = std::path::Path::new(&target);
                    if p.exists() {
                        return NetworkTestResult {
                            reachable: true,
                            latency_ms: Some(rtt),
                            message: format!("SMB reachable ({rtt} ms) — {target}"),
                        };
                    }
                    return NetworkTestResult {
                        reachable: true,
                        latency_ms: Some(rtt),
                        message: format!(
                            "Port {eff_port} open ({rtt} ms). Connect with credentials if share requires auth."
                        ),
                    };
                }
                return NetworkTestResult {
                    reachable: true,
                    latency_ms: Some(rtt),
                    message: format!("{} reachable on {clean_host}:{eff_port} ({rtt} ms)", protocol.badge()),
                };
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    NetworkTestResult {
        reachable: false,
        latency_ms: None,
        message: format!("Cannot reach {clean_host}:{eff_port} — {last_err}"),
    }
}

fn extract_tcp_host(protocol: RemoteProtocol, raw: &str) -> String {
    let trimmed = raw.trim();
    match protocol {
        RemoteProtocol::Smb => {
            let no_prefix = trimmed.trim_start_matches(['\\', '/']);
            no_prefix
                .split(['\\', '/'])
                .next()
                .unwrap_or(no_prefix)
                .to_string()
        }
        RemoteProtocol::WebDav => {
            let no_scheme = trimmed
                .strip_prefix("https://")
                .or_else(|| trimmed.strip_prefix("http://"))
                .unwrap_or(trimmed)
                .trim_start_matches(['\\', '/']);
            let hp = no_scheme.split(['/', '\\']).next().unwrap_or(no_scheme);
            hp.split([':', '@']).next().unwrap_or(hp).to_string()
        }
        RemoteProtocol::Ftp | RemoteProtocol::Sftp => {
            let no_scheme = trimmed
                .strip_prefix("ftp://")
                .or_else(|| trimmed.strip_prefix("sftp://"))
                .unwrap_or(trimmed);
            let hp = no_scheme.split('/').next().unwrap_or(no_scheme);
            hp.split(':').next().unwrap_or(hp).to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_drive_letters_returns_reverse_order_excluding_used() {
        // Mask has A(0), C(2), Z(25) used
        let mask = (1u32 << 0) | (1u32 << 2) | (1u32 << 25);
        let free = available_drive_letters_from_mask(mask);
        assert!(!free.contains(&"C:".to_string()));
        assert!(!free.contains(&"Z:".to_string()));
        assert_eq!(free.first().map(String::as_str), Some("Y:"));
        assert_eq!(free.last().map(String::as_str), Some("D:"));
    }

    #[test]
    fn normalize_remote_target_formats_smb_and_webdav_correctly() {
        assert_eq!(
            normalize_remote_target(RemoteProtocol::Smb, "192.168.1.50", 445, "Media/Movies"),
            r"\\192.168.1.50\Media\Movies"
        );
        assert_eq!(
            normalize_remote_target(RemoteProtocol::Smb, r"\\nas\backup\", 445, ""),
            r"\\nas\backup"
        );
        assert_eq!(
            normalize_remote_target(
                RemoteProtocol::WebDav,
                "https://cloud.example.com/remote.php/dav",
                443,
                ""
            ),
            r"\\cloud.example.com@SSL\DavWWWRoot\remote.php\dav"
        );
        assert_eq!(
            normalize_remote_target(RemoteProtocol::WebDav, "http://files.local:8080/share", 8080, ""),
            r"\\files.local@8080\DavWWWRoot\share"
        );
    }

    #[test]
    fn normalize_drive_letter_handles_variants() {
        assert_eq!(normalize_drive_letter("z"), Some("Z:".to_string()));
        assert_eq!(normalize_drive_letter("Y:\\"), Some("Y:".to_string()));
        assert_eq!(normalize_drive_letter(""), None);
    }
}
