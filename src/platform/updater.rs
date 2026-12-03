use crate::model::{UpdateCheckOutcome, UpdateReleaseInfo};
use crate::platform::default_handler;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::ffi::{c_void, OsStr};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use zip::ZipArchive;

pub const GITHUB_OWNER: &str = "MuharremDidici";
pub const GITHUB_REPO: &str = "VeloFM";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const DEFAULT_MIN_EXE_BYTES: u64 = 512 * 1024;
const DOWNLOAD_CHUNK_SIZE: usize = 64 * 1024;
const MAX_TEXT_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const WINHTTP_RETRY_DELAYS_MS: [u64; 2] = [250, 600];
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Result of downloading, verifying, and staging an update executable.
#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub release: UpdateReleaseInfo,
    pub staged_exe: PathBuf,
    pub verified_sha256: Option<String>,
}

/// Pre-release identifier per SemVer 2.0.0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreReleaseId {
    Numeric(u64),
    Alpha(String),
}

impl Ord for PreReleaseId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::Alpha(_)) => Ordering::Less,
            (Self::Alpha(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::Alpha(a), Self::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreReleaseId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PreReleaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Numeric(n) => write!(f, "{n}"),
            Self::Alpha(s) => f.write_str(s),
        }
    }
}

/// Parsed Semantic Version (`major.minor.patch[-pre]`) with SemVer 2.0.0 ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreReleaseId>,
}

impl SemVer {
    /// Parses a version string with optional leading `v`/`V`, pre-release, and `+build` metadata.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let no_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = no_v.split('+').next().unwrap_or(no_v);

        let (core, pre_str) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };

        let mut core_parts = core.split('.');
        let major_s = core_parts
            .next()
            .ok_or_else(|| format!("Invalid SemVer '{raw}': missing major"))?;
        let minor_s = core_parts
            .next()
            .ok_or_else(|| format!("Invalid SemVer '{raw}': missing minor"))?;
        let patch_s = core_parts
            .next()
            .ok_or_else(|| format!("Invalid SemVer '{raw}': missing patch"))?;
        if core_parts.next().is_some() {
            return Err(format!("Invalid SemVer '{raw}': too many version segments"));
        }

        let parse_core = |s: &str| -> Result<u64, String> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("Invalid SemVer '{raw}': non-numeric core segment '{s}'"));
            }
            s.parse::<u64>()
                .map_err(|_| format!("Invalid SemVer '{raw}': numeric overflow in '{s}'"))
        };

        let major = parse_core(major_s)?;
        let minor = parse_core(minor_s)?;
        let patch = parse_core(patch_s)?;

        let mut pre = Vec::new();
        if let Some(p) = pre_str {
            if p.is_empty() {
                return Err(format!("Invalid SemVer '{raw}': empty pre-release suffix"));
            }
            for seg in p.split('.') {
                if seg.is_empty() {
                    return Err(format!("Invalid SemVer '{raw}': empty pre-release identifier"));
                }
                if seg.bytes().all(|b| b.is_ascii_digit()) {
                    let n = seg.parse::<u64>().map_err(|_| {
                        format!("Invalid SemVer '{raw}': numeric overflow in pre-release '{seg}'")
                    })?;
                    pre.push(PreReleaseId::Numeric(n));
                } else {
                    pre.push(PreReleaseId::Alpha(seg.to_string()));
                }
            }
        }

        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let ord = a.cmp(b);
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            f.write_str("-")?;
            for (idx, id) in self.pre.iter().enumerate() {
                if idx > 0 {
                    f.write_str(".")?;
                }
                write!(f, "{id}")?;
            }
        }
        Ok(())
    }
}

// ============================================================================
// URL Parsing & Native WinHTTP Client
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    is_https: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_http_url(raw: &str) -> Result<ParsedUrl, String> {
    let url = raw.trim().split('#').next().unwrap_or(raw.trim());
    let (is_https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Unsupported URL scheme: {raw}"));
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(format!("URL is missing host: {raw}"));
    }

    let default_port = if is_https { 443 } else { 80 };
    let (host, port) = if authority.starts_with('[') {
        if let Some(end_bracket) = authority.find(']') {
            let h = &authority[1..end_bracket];
            let after = &authority[end_bracket + 1..];
            let p = if let Some(port_s) = after.strip_prefix(':') {
                port_s
                    .parse::<u16>()
                    .map_err(|_| format!("Invalid port in URL: {raw}"))?
            } else {
                default_port
            };
            (h.to_string(), p)
        } else {
            return Err(format!("Malformed IPv6 host in URL: {raw}"));
        }
    } else if let Some((h, port_s)) = authority.rsplit_once(':') {
        let p = port_s
            .parse::<u16>()
            .map_err(|_| format!("Invalid port in URL: {raw}"))?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() {
        return Err(format!("Empty host in URL: {raw}"));
    }

    Ok(ParsedUrl {
        is_https,
        host,
        port,
        path_and_query: path_and_query.to_string(),
    })
}

fn to_wide_null(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid WinHTTP HINTERNET handle owned by this wrapper.
            unsafe {
                windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct WinHttpResponse {
    // Field order ensures request closes before connection, connection before session.
    h_request: WinHttpHandle,
    _h_connect: WinHttpHandle,
    _h_session: WinHttpHandle,
    content_length: Option<u64>,
}

fn format_winhttp_error(action: &str, code: u32) -> String {
    use windows_sys::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
        ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_REDIRECT_FAILED,
        ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
    };
    let detail = match code {
        ERROR_WINHTTP_NAME_NOT_RESOLVED => "DNS lookup failed (check internet connection)",
        ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_CONNECTION_ERROR => {
            "Could not connect to GitHub servers"
        }
        ERROR_WINHTTP_TIMEOUT => "Network request timed out",
        ERROR_WINHTTP_SECURE_FAILURE => "TLS/SSL certificate validation failed",
        ERROR_WINHTTP_REDIRECT_FAILED => "HTTP redirect failed",
        _ => "WinHTTP network error",
    };
    format!("{action}: {detail} (error {code})")
}

fn is_transient_winhttp_error(code: u32) -> bool {
    use windows_sys::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
        ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_TIMEOUT,
    };
    matches!(
        code,
        ERROR_WINHTTP_TIMEOUT
            | ERROR_WINHTTP_CANNOT_CONNECT
            | ERROR_WINHTTP_CONNECTION_ERROR
            | ERROR_WINHTTP_NAME_NOT_RESOLVED
    )
}

#[derive(Debug)]
struct WinHttpCallError {
    message: String,
    transient: bool,
}

impl WinHttpCallError {
    fn fatal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            transient: false,
        }
    }

    fn from_winhttp(action: &str, code: u32) -> Self {
        Self {
            message: format_winhttp_error(action, code),
            transient: is_transient_winhttp_error(code),
        }
    }
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(AtomicOrdering::Relaxed))
}

fn sleep_with_cancel(delay_ms: u64, cancel: Option<&AtomicBool>) -> bool {
    let mut remaining = delay_ms;
    while remaining > 0 {
        if is_cancelled(cancel) {
            return false;
        }
        let step = remaining.min(50);
        std::thread::sleep(std::time::Duration::from_millis(step));
        remaining -= step;
    }
    !is_cancelled(cancel)
}

fn retry_winhttp_op_with_delays<T>(
    cancel: Option<&AtomicBool>,
    delays_ms: &[u64],
    mut op: impl FnMut() -> Result<T, WinHttpCallError>,
) -> Result<T, String> {
    let mut attempt = 0usize;
    loop {
        if is_cancelled(cancel) {
            return Err("Update download cancelled".to_string());
        }
        match op() {
            Ok(value) => return Ok(value),
            Err(err) => {
                if !err.transient || attempt >= delays_ms.len() {
                    return Err(err.message);
                }
                let delay_ms = delays_ms[attempt];
                attempt += 1;
                if !sleep_with_cancel(delay_ms, cancel) {
                    return Err("Update download cancelled".to_string());
                }
            }
        }
    }
}

fn open_winhttp_get(
    url: &str,
    accept: &str,
    cancel: Option<&AtomicBool>,
) -> Result<WinHttpResponse, String> {
    retry_winhttp_op_with_delays(cancel, &WINHTTP_RETRY_DELAYS_MS, || {
        open_winhttp_get_once(url, accept)
    })
}

fn open_winhttp_get_once(url: &str, accept: &str) -> Result<WinHttpResponse, WinHttpCallError> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
        WINHTTP_DECOMPRESSION_FLAG_DEFLATE, WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_DECOMPRESSION, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE,
    };

    let parsed = parse_http_url(url).map_err(WinHttpCallError::fatal)?;
    let user_agent_w = to_wide_null(format!("VeloFM/{CURRENT_VERSION}"));

    // SAFETY: Null-terminated UTF-16 user-agent string; proxy pointers are null.
    let mut session_ptr = unsafe {
        WinHttpOpen(
            user_agent_w.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    };
    if session_ptr.is_null() {
        // Fallback for environments where AUTOMATIC_PROXY is unavailable.
        // SAFETY: Same valid parameters with DEFAULT_PROXY.
        session_ptr = unsafe {
            WinHttpOpen(
                user_agent_w.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        };
    }
    if session_ptr.is_null() {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp("WinHttpOpen failed", err));
    }
    let h_session = WinHttpHandle(session_ptr);

    // 20s resolve/connect/send, 45s receive timeouts (allows Windows dual-stack IPv6->IPv4 fallback).
    unsafe {
        let _ = WinHttpSetTimeouts(h_session.0, 20_000, 20_000, 20_000, 45_000);
        let decomp = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        let _ = WinHttpSetOption(
            h_session.0,
            WINHTTP_OPTION_DECOMPRESSION,
            (&decomp as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let host_w = to_wide_null(&parsed.host);
    // SAFETY: `h_session` is open; `host_w` is null-terminated UTF-16.
    let connect_ptr = unsafe { WinHttpConnect(h_session.0, host_w.as_ptr(), parsed.port, 0) };
    if connect_ptr.is_null() {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp("WinHttpConnect failed", err));
    }
    let h_connect = WinHttpHandle(connect_ptr);

    let verb_w = to_wide_null("GET");
    let path_w = to_wide_null(&parsed.path_and_query);
    let flags = if parsed.is_https { WINHTTP_FLAG_SECURE } else { 0 };
    // SAFETY: Valid `h_connect` and null-terminated strings; optional pointers are null.
    let req_ptr = unsafe {
        WinHttpOpenRequest(
            h_connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        )
    };
    if req_ptr.is_null() {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp(
            "WinHttpOpenRequest failed",
            err,
        ));
    }
    let h_request = WinHttpHandle(req_ptr);

    let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    unsafe {
        let _ = WinHttpSetOption(
            h_request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&redirect_policy as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let headers = if accept.trim().is_empty() {
        String::new()
    } else if accept.contains("github") {
        format!("Accept: {accept}\r\nX-GitHub-Api-Version: 2022-11-28\r\n")
    } else {
        format!("Accept: {accept}\r\n")
    };
    let headers_w = (!headers.is_empty()).then(|| to_wide_null(&headers));

    // SAFETY: Valid `h_request`; optional headers buffer is null-terminated UTF-16 with `-1` auto-length.
    let sent = unsafe {
        WinHttpSendRequest(
            h_request.0,
            headers_w.as_ref().map_or(null(), |v| v.as_ptr()),
            if headers_w.is_some() { u32::MAX } else { 0 },
            null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp(
            "HTTP request send failed",
            err,
        ));
    }

    // SAFETY: `h_request` sent successfully.
    let recv_ok = unsafe { WinHttpReceiveResponse(h_request.0, null_mut()) };
    if recv_ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp("HTTP response failed", err));
    }

    let mut status_code: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let status_ok = unsafe {
        WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            null_mut(),
        )
    };
    if status_ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(WinHttpCallError::from_winhttp(
            "Failed to read HTTP status",
            err,
        ));
    }

    match status_code {
        200..=299 => {}
        403 | 429 => {
            return Err(WinHttpCallError::fatal(format!(
                "GitHub rate limit exceeded (HTTP {status_code}). Please wait a few minutes and try again."
            )));
        }
        404 => {
            return Err(WinHttpCallError::fatal(
                "No published GitHub release found yet (HTTP 404).",
            ));
        }
        code => {
            return Err(WinHttpCallError::fatal(format!(
                "GitHub returned unexpected HTTP status {code}."
            )));
        }
    }

    let mut content_len: u64 = 0;
    let mut len_size = std::mem::size_of::<u64>() as u32;
    let has_len = unsafe {
        WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
            null(),
            (&mut content_len as *mut u64).cast(),
            &mut len_size,
            null_mut(),
        )
    };

    Ok(WinHttpResponse {
        h_request,
        _h_connect: h_connect,
        _h_session: h_session,
        content_length: (has_len != 0 && content_len > 0).then_some(content_len),
    })
}

fn read_winhttp_text(resp: WinHttpResponse) -> Result<String, WinHttpCallError> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::WinHttpReadData;

    let mut out = Vec::with_capacity(
        resp.content_length
            .unwrap_or(16 * 1024)
            .min(MAX_TEXT_RESPONSE_BYTES as u64) as usize,
    );
    let mut chunk = vec![0u8; DOWNLOAD_CHUNK_SIZE];

    loop {
        let mut bytes_read: u32 = 0;
        // SAFETY: `resp.h_request` is active; `chunk` has writable capacity `DOWNLOAD_CHUNK_SIZE`.
        let ok = unsafe {
            WinHttpReadData(
                resp.h_request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut bytes_read,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(WinHttpCallError::from_winhttp(
                "Failed reading HTTP response",
                err,
            ));
        }
        if bytes_read == 0 {
            break;
        }
        let next_len = out.len().saturating_add(bytes_read as usize);
        if next_len > MAX_TEXT_RESPONSE_BYTES {
            return Err(WinHttpCallError::fatal(
                "Response exceeded maximum allowed text size",
            ));
        }
        out.extend_from_slice(&chunk[..bytes_read as usize]);
    }

    String::from_utf8(out)
        .map_err(|e| WinHttpCallError::fatal(format!("Invalid UTF-8 in HTTP response: {e}")))
}

/// Fetches a UTF-8 text response over HTTPS/HTTP via native WinHTTP, retrying transient errors.
pub fn http_get_text(url: &str, accept: &str) -> Result<String, String> {
    retry_winhttp_op_with_delays(None, &WINHTTP_RETRY_DELAYS_MS, || {
        let resp = open_winhttp_get_once(url, accept)?;
        read_winhttp_text(resp)
    })
}

/// Streams a remote file to `dest_path` in 64 KiB chunks with live progress and immediate cancellation.
pub fn http_download_file(
    url: &str,
    dest_path: &Path,
    expected_size: Option<u64>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::WinHttpReadData;

    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Update download cancelled".to_string());
    }

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create download folder {}: {e}", parent.display()))?;
    }

    let resp = open_winhttp_get(url, "application/octet-stream", Some(cancel))?;
    let total_size = resp.content_length.or(expected_size);

    let file = File::create(dest_path)
        .map_err(|e| format!("Failed to create {}: {e}", dest_path.display()))?;
    let mut writer = BufWriter::with_capacity(DOWNLOAD_CHUNK_SIZE, file);
    let mut chunk = vec![0u8; DOWNLOAD_CHUNK_SIZE];
    let mut downloaded: u64 = 0;

    on_progress(0, total_size);

    loop {
        if cancel.load(AtomicOrdering::Relaxed) {
            drop(writer);
            let _ = fs::remove_file(dest_path);
            return Err("Update download cancelled".to_string());
        }

        let mut bytes_read: u32 = 0;
        // SAFETY: `resp.h_request` is active; `chunk` has writable capacity `DOWNLOAD_CHUNK_SIZE`.
        let ok = unsafe {
            WinHttpReadData(
                resp.h_request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut bytes_read,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            drop(writer);
            let _ = fs::remove_file(dest_path);
            return Err(format_winhttp_error("Download interrupted", err));
        }
        if bytes_read == 0 {
            break;
        }
        if cancel.load(AtomicOrdering::Relaxed) {
            drop(writer);
            let _ = fs::remove_file(dest_path);
            return Err("Update download cancelled".to_string());
        }

        if let Err(e) = writer.write_all(&chunk[..bytes_read as usize]) {
            drop(writer);
            let _ = fs::remove_file(dest_path);
            return Err(format!("Failed writing update file: {e}"));
        }
        downloaded = downloaded.saturating_add(bytes_read as u64);
        on_progress(downloaded, total_size);
    }

    if let Err(e) = writer.flush() {
        drop(writer);
        let _ = fs::remove_file(dest_path);
        return Err(format!("Failed flushing update file: {e}"));
    }

    Ok(downloaded)
}

// ============================================================================
// GitHub Release Metadata, Asset Priority & Checksum Resolution
// ============================================================================

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: Option<u64>,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

/// Normalizes an optional GitHub asset digest such as `"sha256:abcdef..."` into 64 lowercase hex chars.
pub fn normalize_sha256_digest(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed)
        .trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// Parses a `SHA256SUMS.txt` file (`<hex>  <asset_name>`) and returns the matching lowercase hash.
pub fn parse_sha256sums(content: &str, asset_name: &str) -> Option<String> {
    let target_lower = asset_name.trim().to_ascii_lowercase();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash_part, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Some(hex) = normalize_sha256_digest(hash_part) else {
            continue;
        };
        let file_part = rest
            .trim_start()
            .trim_start_matches('*')
            .trim()
            .trim_matches('"');
        let file_lower = file_part.to_ascii_lowercase();
        let file_base = Path::new(file_part)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if file_lower == target_lower || file_base == target_lower {
            return Some(hex);
        }
    }
    None
}

fn select_preferred_asset(assets: &[GhAsset]) -> Option<(&GhAsset, bool)> {
    let is_exe = |a: &&GhAsset| a.name.to_ascii_lowercase().ends_with(".exe");
    let is_zip = |a: &&GhAsset| a.name.to_ascii_lowercase().ends_with(".zip");

    // Priority 1: standalone velofm binary .exe (excluding Setup installer), then any .exe
    if let Some(a) = assets.iter().filter(is_exe).find(|a| {
        let l = a.name.to_ascii_lowercase();
        !l.contains("setup") && l.contains("velofm") && l.contains("windows") && l.contains("x64")
    }) {
        return Some((a, false));
    }
    if let Some(a) = assets.iter().filter(is_exe).find(|a| {
        let l = a.name.to_ascii_lowercase();
        !l.contains("setup")
    }) {
        return Some((a, false));
    }
    if let Some(a) = assets.iter().find(is_exe) {
        return Some((a, false));
    }

    // Priority 2: .zip matching windows + x64, then any .zip
    if let Some(a) = assets.iter().filter(is_zip).find(|a| {
        let l = a.name.to_ascii_lowercase();
        l.contains("windows") && l.contains("x64")
    }) {
        return Some((a, true));
    }
    if let Some(a) = assets.iter().find(is_zip) {
        return Some((a, true));
    }

    None
}

fn resolve_release_outcome(
    rel: GhRelease,
    current_version: &str,
    fetch_sums: &impl Fn(&str) -> Result<String, String>,
) -> Result<UpdateCheckOutcome, String> {
    let current = SemVer::parse(current_version)?;
    let latest = SemVer::parse(&rel.tag_name)?;
    if latest <= current {
        return Ok(UpdateCheckOutcome::UpToDate {
            current_version: current.to_string(),
            latest_version: latest.to_string(),
        });
    }

    let (asset, is_zip) = select_preferred_asset(&rel.assets).ok_or_else(|| {
        format!(
            "Release {} does not contain a Windows .exe or .zip asset.",
            rel.tag_name
        )
    })?;

    let mut expected_sha256 = asset
        .digest
        .as_deref()
        .and_then(normalize_sha256_digest);

    if expected_sha256.is_none() {
        if let Some(sums_asset) = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        {
            if let Ok(sums_text) = fetch_sums(&sums_asset.browser_download_url) {
                expected_sha256 = parse_sha256sums(&sums_text, &asset.name);
            }
        }
    }

    let display_name = rel
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&rel.tag_name)
        .to_string();

    Ok(UpdateCheckOutcome::UpdateAvailable(UpdateReleaseInfo {
        tag_name: rel.tag_name,
        version: latest.to_string(),
        name: display_name,
        body: rel.body.unwrap_or_default(),
        published_at: rel.published_at.unwrap_or_default(),
        html_url: rel.html_url.unwrap_or_else(|| {
            format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases")
        }),
        prerelease: rel.prerelease,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        is_zip,
        expected_sha256,
    }))
}

/// Parses a GitHub `/releases/latest` JSON payload against `current_version`.
pub fn parse_latest_release_json(
    json: &str,
    current_version: &str,
    fetch_sums: impl Fn(&str) -> Result<String, String>,
) -> Result<UpdateCheckOutcome, String> {
    let rel: GhRelease =
        serde_json::from_str(json).map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;
    if rel.draft {
        return Ok(UpdateCheckOutcome::UpToDate {
            current_version: SemVer::parse(current_version)?.to_string(),
            latest_version: SemVer::parse(current_version)?.to_string(),
        });
    }
    resolve_release_outcome(rel, current_version, &fetch_sums)
}

/// Parses a GitHub `/releases` array JSON payload and picks the highest SemVer non-draft release.
pub fn parse_releases_list_json(
    json: &str,
    current_version: &str,
    include_prereleases: bool,
    fetch_sums: impl Fn(&str) -> Result<String, String>,
) -> Result<UpdateCheckOutcome, String> {
    let releases: Vec<GhRelease> =
        serde_json::from_str(json).map_err(|e| format!("Invalid GitHub releases JSON: {e}"))?;

    let mut best: Option<(SemVer, GhRelease)> = None;
    for rel in releases {
        if rel.draft || (!include_prereleases && rel.prerelease) {
            continue;
        }
        let Ok(ver) = SemVer::parse(&rel.tag_name) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b_ver, _)| ver > *b_ver) {
            best = Some((ver, rel));
        }
    }

    match best {
        Some((_, rel)) => resolve_release_outcome(rel, current_version, &fetch_sums),
        None => {
            let cur = SemVer::parse(current_version)?.to_string();
            Ok(UpdateCheckOutcome::UpToDate {
                current_version: cur.clone(),
                latest_version: cur,
            })
        }
    }
}

/// Queries GitHub Releases for `MuharremDidici/VeloFM` and checks if a newer version exists.
pub fn check_for_update(include_prereleases: bool) -> Result<UpdateCheckOutcome, String> {
    let api_url = if include_prereleases {
        format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases?per_page=10")
    } else {
        format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest")
    };
    let json = http_get_text(&api_url, "application/vnd.github+json")?;
    let fetch_sums = |sums_url: &str| http_get_text(sums_url, "text/plain");
    if include_prereleases {
        parse_releases_list_json(&json, CURRENT_VERSION, true, fetch_sums)
    } else {
        parse_latest_release_json(&json, CURRENT_VERSION, fetch_sums)
    }
}

// ============================================================================
// Staging, SHA-256 Verification, Safe ZIP Extraction & PE Validation
// ============================================================================

/// Returns `%LOCALAPPDATA%\VeloFM\updates`.
pub fn updates_staging_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("VeloFM")
        .join("updates")
}

fn sanitize_tag_for_filename(tag: &str) -> String {
    let cleaned: String = tag
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "update".to_string()
    } else {
        cleaned
    }
}

/// Computes lowercase SHA-256 hex digest of a file using streaming 64 KiB reads.
pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let file =
        File::open(path).map_err(|e| format!("Failed to open {} for SHA-256: {e}", path.display()))?;
    let mut reader = BufReader::with_capacity(DOWNLOAD_CHUNK_SIZE, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; DOWNLOAD_CHUNK_SIZE];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading {} for SHA-256: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn validate_zip_entry_safety(
    raw_name: &str,
    enclosed: Option<&Path>,
    unix_mode: Option<u32>,
) -> Result<PathBuf, String> {
    if matches!(unix_mode, Some(m) if (m & 0o170000) == 0o120000) {
        return Err(format!(
            "Unsafe symlink entry blocked (zip-slip protection): {raw_name}"
        ));
    }
    if raw_name.contains('\0')
        || raw_name.starts_with('/')
        || raw_name.starts_with('\\')
        || raw_name.contains(':')
    {
        return Err(format!(
            "Unsafe archive path blocked (zip-slip protection): {raw_name}"
        ));
    }
    for segment in raw_name.split(['/', '\\']) {
        if segment == ".." {
            return Err(format!(
                "Unsafe archive path traversal blocked (zip-slip protection): {raw_name}"
            ));
        }
    }
    let rel = enclosed.ok_or_else(|| {
        format!("Unsafe archive path blocked (zip-slip protection): {raw_name}")
    })?;
    for comp in rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!(
                "Unsafe archive path component blocked (zip-slip protection): {raw_name}"
            ));
        }
    }
    Ok(rel.to_path_buf())
}

/// Safely extracts the entry ending in `velofm.exe` from `zip_path` into `dest_exe_path`,
/// rejecting any zip-slip or path-traversal archive entries.
pub fn extract_velofm_exe_from_zip(zip_path: &Path, dest_exe_path: &Path) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed to open update archive {}: {e}", zip_path.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("Invalid update ZIP archive {}: {e}", zip_path.display()))?;

    let mut target_index: Option<usize> = None;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name().to_string();
        let rel = validate_zip_entry_safety(&raw_name, entry.enclosed_name().as_deref(), entry.unix_mode())?;
        if !entry.is_dir() {
            let is_velofm_exe = rel
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("velofm.exe"))
                || raw_name.to_ascii_lowercase().ends_with("velofm.exe");
            if is_velofm_exe && target_index.is_none() {
                target_index = Some(i);
            }
        }
    }

    let idx = target_index
        .ok_or_else(|| "Update ZIP archive does not contain velofm.exe".to_string())?;
    let mut entry = archive
        .by_index(idx)
        .map_err(|e| format!("Failed opening velofm.exe in ZIP archive: {e}"))?;

    if let Some(parent) = dest_exe_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create staging directory: {e}"))?;
    }
    if dest_exe_path.exists() {
        let _ = fs::remove_file(dest_exe_path);
    }

    let mut out = BufWriter::with_capacity(
        DOWNLOAD_CHUNK_SIZE,
        File::create(dest_exe_path)
            .map_err(|e| format!("Failed to create staged executable: {e}"))?,
    );
    if let Err(e) = std::io::copy(&mut entry, &mut out) {
        drop(out);
        let _ = fs::remove_file(dest_exe_path);
        return Err(format!("Failed extracting velofm.exe from ZIP: {e}"));
    }
    if let Err(e) = out.flush() {
        drop(out);
        let _ = fs::remove_file(dest_exe_path);
        return Err(format!("Failed flushing extracted executable: {e}"));
    }
    Ok(())
}

/// Validates that `exe_path` starts with the PE `b"MZ"` magic bytes and meets `min_bytes`.
pub fn validate_pe_executable(exe_path: &Path, min_bytes: u64) -> Result<(), String> {
    let meta = fs::metadata(exe_path)
        .map_err(|e| format!("Staged binary metadata check failed: {e}"))?;
    if meta.len() < min_bytes {
        return Err(format!(
            "Downloaded binary is too small ({} bytes, expected >= {min_bytes} bytes)",
            meta.len()
        ));
    }
    let mut file = File::open(exe_path)
        .map_err(|e| format!("Failed to open staged binary for PE check: {e}"))?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)
        .map_err(|e| format!("Failed reading PE header: {e}"))?;
    if &magic != b"MZ" {
        return Err("Downloaded file is not a valid Windows PE executable (missing MZ header)".to_string());
    }
    Ok(())
}

/// Verifies `part_path` SHA-256, extracts (if ZIP) or moves it to `staged_exe_path`, and validates PE header/size.
/// Returns `Ok(Some(actual_sha256))` when `expected_sha256` was provided and matched, or `Ok(None)` when no expected hash was published.
pub fn stage_downloaded_file(
    part_path: &Path,
    staged_exe_path: &Path,
    is_zip: bool,
    expected_sha256: Option<&str>,
    min_pe_bytes: u64,
) -> Result<Option<String>, String> {
    let actual_sha256 = compute_file_sha256(part_path)?;
    if let Some(expected) = expected_sha256.and_then(normalize_sha256_digest) {
        if !actual_sha256.eq_ignore_ascii_case(&expected) {
            let _ = fs::remove_file(part_path);
            return Err(format!(
                "SHA-256 verification failed (expected {expected}, got {actual_sha256})"
            ));
        }
    }

    if let Some(parent) = staged_exe_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create staging directory: {e}"))?;
    }
    if staged_exe_path.exists() {
        let _ = fs::remove_file(staged_exe_path);
    }

    if is_zip {
        if let Err(e) = extract_velofm_exe_from_zip(part_path, staged_exe_path) {
            let _ = fs::remove_file(part_path);
            return Err(e);
        }
        let _ = fs::remove_file(part_path);
    } else if let Err(rename_err) = fs::rename(part_path, staged_exe_path) {
        if let Err(copy_err) = fs::copy(part_path, staged_exe_path) {
            let _ = fs::remove_file(part_path);
            return Err(format!(
                "Failed staging downloaded binary ({rename_err}; copy failed: {copy_err})"
            ));
        }
        let _ = fs::remove_file(part_path);
    }

    if let Err(e) = validate_pe_executable(staged_exe_path, min_pe_bytes) {
        let _ = fs::remove_file(staged_exe_path);
        return Err(e);
    }

    let verified = expected_sha256
        .and_then(normalize_sha256_digest)
        .map(|_| actual_sha256);
    Ok(verified)
}

/// Downloads, verifies SHA-256, extracts (if ZIP), and stages an update in `%LOCALAPPDATA%\VeloFM\updates\`.
pub fn download_and_stage_update(
    release: &UpdateReleaseInfo,
    cancel: &AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
    on_verifying: impl FnOnce(),
) -> Result<StagedUpdate, String> {
    let dir = updates_staging_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create updates directory {}: {e}", dir.display()))?;

    let safe_tag = sanitize_tag_for_filename(&release.tag_name);
    let part_path = dir.join(format!("velofm-{safe_tag}.download.part"));
    let staged_exe = dir.join(format!("velofm-{safe_tag}.exe.staged"));

    let _ = fs::remove_file(&part_path);
    http_download_file(
        &release.download_url,
        &part_path,
        release.asset_size,
        cancel,
        on_progress,
    )?;

    on_verifying();
    let verified_sha256 = stage_downloaded_file(
        &part_path,
        &staged_exe,
        release.is_zip,
        release.expected_sha256.as_deref(),
        DEFAULT_MIN_EXE_BYTES,
    )?;

    Ok(StagedUpdate {
        release: release.clone(),
        staged_exe,
        verified_sha256,
    })
}

// ============================================================================
// Atomic NTFS Self-Swap, Fallback Script, PID Wait & Cleanup
// ============================================================================

fn old_backup_path(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Atomically replaces `target_exe` with `staged_exe` by renaming `target_exe -> target_exe.old`,
/// copying `staged_exe -> target_exe`, and immediately rolling back `target_exe.old -> target_exe` on failure.
pub fn swap_binary_with_rollback(target_exe: &Path, staged_exe: &Path) -> Result<(), String> {
    if !staged_exe.exists() {
        return Err(format!(
            "Staged executable not found at {}",
            staged_exe.display()
        ));
    }

    let old_exe = old_backup_path(target_exe);
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    fs::rename(target_exe, &old_exe).map_err(|e| {
        format!(
            "Failed renaming running executable {} -> {}: {e}",
            target_exe.display(),
            old_exe.display()
        )
    })?;

    if let Err(copy_err) = fs::copy(staged_exe, target_exe) {
        let _ = fs::rename(&old_exe, target_exe);
        return Err(format!(
            "Failed copying staged update into {} (rolled back): {copy_err}",
            target_exe.display()
        ));
    }

    Ok(())
}

fn escape_ps_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

fn launch_fallback_powershell_updater(
    current_exe: &Path,
    staged_exe: &Path,
    installed_exe: Option<&Path>,
    active_dir: Option<&Path>,
    pid: u32,
) -> Result<(), String> {
    let script_path = std::env::temp_dir().join("velofm-apply-update.ps1");
    let current_esc = escape_ps_single_quoted(&current_exe.display().to_string());
    let staged_esc = escape_ps_single_quoted(&staged_exe.display().to_string());
    let from_ver_esc = escape_ps_single_quoted(CURRENT_VERSION);

    let extra_installed = match installed_exe {
        Some(p) => format!(
            "try {{ Copy-Item -LiteralPath '{staged_esc}' -Destination '{}' -Force -ErrorAction SilentlyContinue }} catch {{}}",
            escape_ps_single_quoted(&p.display().to_string())
        ),
        None => String::new(),
    };

    let launch_args = match active_dir {
        Some(dir) => format!(
            "@('--updated-from', '{from_ver_esc}', '--dir', '{}')",
            escape_ps_single_quoted(&dir.display().to_string())
        ),
        None => format!("@('--updated-from', '{from_ver_esc}')"),
    };

    let script = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\r\n\
         try {{\r\n\
             $proc = [System.Diagnostics.Process]::GetProcessById({pid})\r\n\
             if ($proc) {{ $null = $proc.WaitForExit(15000) }}\r\n\
         }} catch {{}}\r\n\
         $replaced = $false\r\n\
         for ($i = 0; $i -lt 15; $i++) {{\r\n\
             try {{\r\n\
                 Copy-Item -LiteralPath '{staged_esc}' -Destination '{current_esc}' -Force -ErrorAction Stop\r\n\
                 $replaced = $true\r\n\
                 break\r\n\
             }} catch {{\r\n\
                 Start-Sleep -Milliseconds 300\r\n\
             }}\r\n\
         }}\r\n\
         {extra_installed}\r\n\
         if ($replaced) {{\r\n\
             Start-Process -FilePath '{current_esc}' -ArgumentList {launch_args}\r\n\
         }}\r\n\
         Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n"
    );

    fs::write(&script_path, script)
        .map_err(|e| format!("Failed writing fallback updater script: {e}"))?;

    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(|e| format!("Failed launching fallback PowerShell updater: {e}"))?;

    Ok(())
}

/// Replaces the running executable (and any separate installed copy) with the staged update,
/// then launches the updated executable detached so the current process can exit cleanly.
pub fn apply_staged_update_and_relaunch(
    staged: &StagedUpdate,
    active_dir: Option<&Path>,
) -> Result<(), String> {
    if !staged.staged_exe.exists() {
        return Err("Staged update executable is missing; please download again.".to_string());
    }

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Failed locating current executable: {e}"))?;
    let installed_exe = default_handler::installed_exe_path();
    let distinct_installed = if installed_exe.exists() {
        let same = match (fs::canonicalize(&current_exe), fs::canonicalize(&installed_exe)) {
            (Ok(a), Ok(b)) => a == b,
            _ => current_exe == installed_exe,
        };
        if same { None } else { Some(installed_exe) }
    } else {
        None
    };

    let pid = std::process::id();

    match swap_binary_with_rollback(&current_exe, &staged.staged_exe) {
        Ok(()) => {
            if let Some(inst) = &distinct_installed {
                let _ = swap_binary_with_rollback(inst, &staged.staged_exe);
            }

            let mut cmd = Command::new(&current_exe);
            cmd.arg("--updated-from")
                .arg(CURRENT_VERSION)
                .arg("--wait-pid")
                .arg(pid.to_string());
            if let Some(dir) = active_dir {
                cmd.arg("--dir").arg(dir);
            }
            cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
            cmd.spawn()
                .map_err(|e| format!("Failed relaunching updated VeloFM: {e}"))?;
            Ok(())
        }
        Err(_primary_err) => launch_fallback_powershell_updater(
            &current_exe,
            &staged.staged_exe,
            distinct_installed.as_deref(),
            active_dir,
            pid,
        ),
    }
}

/// Waits up to `timeout_ms` for process `pid` to exit before continuing startup.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };

        if pid == 0 || pid == std::process::id() {
            return;
        }
        // SAFETY: `OpenProcess(PROCESS_SYNCHRONIZE)` requests wait-only access and is closed immediately after.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !handle.is_null() {
                let _ = WaitForSingleObject(handle, timeout_ms);
                let _ = CloseHandle(handle);
            }
        }
    }
}

/// Best-effort startup cleanup of leftover `.old` binaries, staged update payloads, and fallback scripts.
pub fn cleanup_post_update_artifacts() {
    if let Ok(cur) = std::env::current_exe() {
        let old = old_backup_path(&cur);
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }

    let inst_old = old_backup_path(&default_handler::installed_exe_path());
    if inst_old.exists() {
        let _ = fs::remove_file(inst_old);
    }

    let staging_dir = updates_staging_dir();
    if staging_dir.exists() {
        if let Ok(entries) = fs::read_dir(&staging_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let _ = fs::remove_dir_all(p);
                } else {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }

    let fallback_ps1 = std::env::temp_dir().join("velofm-apply-update.ps1");
    if fallback_ps1.exists() {
        let _ = fs::remove_file(fallback_ps1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_updater_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn semver_parsing_and_ordering() {
        let versions = [
            "0.1.0",
            "v0.2.0-alpha.1",
            "V0.2.0-alpha.2",
            "0.2.0-alpha.10",
            "0.2.0-alpha.beta",
            "0.2.0-beta",
            "0.2.0-rc.1",
            "0.2.0",
            "0.2.1+build.99",
            "1.0.0",
        ];
        let parsed: Vec<SemVer> = versions
            .iter()
            .map(|s| SemVer::parse(s).expect(s))
            .collect();
        for w in parsed.windows(2) {
            assert!(w[0] < w[1], "expected {} < {}", w[0], w[1]);
        }
        assert_eq!(SemVer::parse("v0.2.0").unwrap(), SemVer::parse("0.2.0").unwrap());
        assert!(SemVer::parse("0.2").is_err());
        assert!(SemVer::parse("0.2.0-").is_err());
        assert!(SemVer::parse("v1.a.0").is_err());
    }

    #[test]
    fn parses_real_release_json_with_digest_and_exe_priority() {
        let fixture = r###"{
            "tag_name": "v0.2.0",
            "name": "VeloFM v0.2.0",
            "body": "## What's New\n- Auto-updater",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-12-03T12:00:00Z",
            "html_url": "https://github.com/MuharremDidici/VeloFM/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "SHA256SUMS.txt",
                    "size": 210,
                    "browser_download_url": "https://example.invalid/SHA256SUMS.txt"
                },
                {
                    "name": "VeloFM-Setup-v0.2.0-windows-x64.exe",
                    "size": 4200000,
                    "browser_download_url": "https://example.invalid/VeloFM-Setup-v0.2.0-windows-x64.exe"
                },
                {
                    "name": "VeloFM-v0.2.0-windows-x64.zip",
                    "size": 4500000,
                    "browser_download_url": "https://example.invalid/VeloFM-v0.2.0-windows-x64.zip",
                    "digest": "sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                },
                {
                    "name": "velofm-v0.2.0-windows-x64.exe",
                    "size": 4200000,
                    "browser_download_url": "https://example.invalid/velofm-v0.2.0-windows-x64.exe",
                    "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                }
            ]
        }"###;

        let outcome = parse_latest_release_json(fixture, "0.1.0", |_| {
            panic!("SHA256SUMS.txt should not be fetched when asset.digest is already present");
        })
        .expect("parse release");

        match outcome {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.tag_name, "v0.2.0");
                assert_eq!(info.version, "0.2.0");
                assert_eq!(info.asset_name, "velofm-v0.2.0-windows-x64.exe");
                assert!(!info.is_zip);
                assert_eq!(
                    info.expected_sha256.as_deref(),
                    Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
                );
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
    }

    #[test]
    fn release_json_falls_back_to_zip_and_sha256sums_txt() {
        let fixture = r#"{
            "tag_name": "v0.2.0",
            "name": "VeloFM v0.2.0",
            "body": "Notes",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-12-03T12:00:00Z",
            "html_url": "https://github.com/MuharremDidici/VeloFM/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "VeloFM-v0.2.0-windows-x64.zip",
                    "size": 4500000,
                    "browser_download_url": "https://example.invalid/VeloFM-v0.2.0-windows-x64.zip"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "size": 210,
                    "browser_download_url": "https://example.invalid/SHA256SUMS.txt"
                }
            ]
        }"#;

        let sums_body = "\
            deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef  other-file.exe\n\
            FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210  VeloFM-v0.2.0-windows-x64.zip\n";

        let outcome = parse_latest_release_json(fixture, "0.1.0", |url| {
            assert_eq!(url, "https://example.invalid/SHA256SUMS.txt");
            Ok(sums_body.to_string())
        })
        .expect("parse zip fallback");

        match outcome {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.asset_name, "VeloFM-v0.2.0-windows-x64.zip");
                assert!(info.is_zip);
                assert_eq!(
                    info.expected_sha256.as_deref(),
                    Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
                );
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }

        let up_to_date =
            parse_latest_release_json(fixture, "0.2.0", |_| Ok(String::new())).unwrap();
        assert!(matches!(up_to_date, UpdateCheckOutcome::UpToDate { .. }));
    }

    #[test]
    fn releases_list_picks_highest_non_draft_semver() {
        let list_json = r#"[
            {"tag_name": "v0.3.0-rc.1", "draft": true, "prerelease": true, "assets": []},
            {"tag_name": "v0.2.0", "draft": false, "prerelease": false, "assets": [
                {"name": "velofm.exe", "browser_download_url": "https://example.invalid/v0.2.0.exe"}
            ]},
            {"tag_name": "v0.2.1-beta.2", "draft": false, "prerelease": true, "assets": [
                {"name": "velofm-v0.2.1-beta.2-windows-x64.exe", "browser_download_url": "https://example.invalid/beta2.exe"}
            ]},
            {"tag_name": "v0.2.1-beta.1", "draft": false, "prerelease": true, "assets": []}
        ]"#;

        let out = parse_releases_list_json(list_json, "0.2.0", true, |_| Ok(String::new()))
            .expect("list parse");
        match out {
            UpdateCheckOutcome::UpdateAvailable(info) => {
                assert_eq!(info.tag_name, "v0.2.1-beta.2");
                assert!(info.prerelease);
            }
            other => panic!("expected prerelease update, got {other:?}"),
        }
    }

    #[test]
    fn sha256_verification_accepts_match_and_rejects_mismatch_deleting_part() {
        let dir = make_temp_dir("sha");
        let part = dir.join("velofm.download.part");
        let staged = dir.join("velofm.exe.staged");

        let mut payload = b"MZ".to_vec();
        payload.extend_from_slice(&vec![0x90; 1024]);
        fs::write(&part, &payload).expect("write part");
        let good_hash = compute_file_sha256(&part).expect("hash");

        // Mismatch must fail and delete `.part`
        let bad_hash = "0".repeat(64);
        let err = stage_downloaded_file(&part, &staged, false, Some(&bad_hash), 512)
            .expect_err("mismatch should fail");
        assert!(err.contains("SHA-256 verification failed"));
        assert!(!part.exists(), ".part should be deleted on mismatch");
        assert!(!staged.exists(), "staged exe must not be created on mismatch");

        // Valid hash must succeed and validate MZ header
        fs::write(&part, &payload).expect("rewrite part");
        let verified = stage_downloaded_file(
            &part,
            &staged,
            false,
            Some(&good_hash.to_ascii_uppercase()),
            512,
        )
        .expect("valid stage");
        assert_eq!(verified.as_deref(), Some(good_hash.as_str()));
        assert!(staged.exists());
        assert!(!part.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_extraction_supports_valid_exe_and_rejects_zip_slip() {
        let dir = make_temp_dir("zip");

        // 1. Valid ZIP containing VeloFM/velofm.exe
        let good_zip = dir.join("good.zip.part");
        let staged = dir.join("velofm.exe.staged");
        let mut fake_pe = b"MZ".to_vec();
        fake_pe.extend_from_slice(&[0xAB; 2046]);

        {
            let f = File::create(&good_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            zw.start_file("README.md", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"readme").unwrap();
            zw.start_file("VeloFM/velofm.exe", SimpleFileOptions::default()).unwrap();
            zw.write_all(&fake_pe).unwrap();
            zw.finish().unwrap();
        }
        let zip_hash = compute_file_sha256(&good_zip).unwrap();
        let verified =
            stage_downloaded_file(&good_zip, &staged, true, Some(&zip_hash), 1024).unwrap();
        assert_eq!(verified.as_deref(), Some(zip_hash.as_str()));
        assert_eq!(fs::read(&staged).unwrap(), fake_pe);

        // 2. Zip-slip traversal entry must be rejected
        let evil_zip = dir.join("evil.zip.part");
        let staged_evil = dir.join("evil.exe.staged");
        {
            let f = File::create(&evil_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            zw.start_file("../../velofm.exe", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(&fake_pe).unwrap();
            zw.finish().unwrap();
        }
        let err = stage_downloaded_file(&evil_zip, &staged_evil, true, None, 1024)
            .expect_err("zip-slip must fail");
        assert!(err.contains("zip-slip"));
        assert!(!staged_evil.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_swap_and_rollback_on_temp_files() {
        let dir = make_temp_dir("swap");
        let target = dir.join("velofm.exe");
        let staged = dir.join("velofm.exe.staged");
        let missing_staged = dir.join("does_not_exist.exe.staged");

        fs::write(&target, b"OLD_BINARY").unwrap();
        fs::write(&staged, b"NEW_BINARY").unwrap();

        // Successful swap
        swap_binary_with_rollback(&target, &staged).expect("swap");
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY");
        assert_eq!(fs::read(old_backup_path(&target)).unwrap(), b"OLD_BINARY");

        // Missing staged executable fails cleanly without losing target
        let err = swap_binary_with_rollback(&target, &missing_staged).expect_err("missing staged");
        assert!(err.contains("not found"));
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY");

        // Copy failure after rename (e.g. staged path is a directory) rolls back target.old -> target
        let dir_as_staged = dir.join("not_a_file");
        fs::create_dir_all(&dir_as_staged).unwrap();
        let err = swap_binary_with_rollback(&target, &dir_as_staged).expect_err("copy dir fails");
        assert!(err.contains("rolled back"));
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transient_winhttp_error_classification_and_retry_behavior() {
        use windows_sys::Win32::Networking::WinHttp::{
            ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
            ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
        };

        assert!(is_transient_winhttp_error(ERROR_WINHTTP_TIMEOUT));
        assert!(is_transient_winhttp_error(ERROR_WINHTTP_CANNOT_CONNECT));
        assert!(is_transient_winhttp_error(ERROR_WINHTTP_CONNECTION_ERROR));
        assert!(is_transient_winhttp_error(ERROR_WINHTTP_NAME_NOT_RESOLVED));
        assert!(!is_transient_winhttp_error(ERROR_WINHTTP_SECURE_FAILURE));
        assert!(!is_transient_winhttp_error(0));

        // Succeeds on 3rd attempt after 2 transient errors.
        let mut attempts = 0usize;
        let ok = retry_winhttp_op_with_delays(None, &[1, 1], || {
            attempts += 1;
            if attempts < 3 {
                Err(WinHttpCallError::from_winhttp("send", ERROR_WINHTTP_TIMEOUT))
            } else {
                Ok("ok")
            }
        });
        assert_eq!(ok.unwrap(), "ok");
        assert_eq!(attempts, 3);

        // Non-transient errors do not retry.
        let mut fatal_attempts = 0usize;
        let fatal = retry_winhttp_op_with_delays::<()>(None, &[1, 1], || {
            fatal_attempts += 1;
            Err(WinHttpCallError::from_winhttp(
                "tls",
                ERROR_WINHTTP_SECURE_FAILURE,
            ))
        });
        assert!(fatal.unwrap_err().contains("12175"));
        assert_eq!(fatal_attempts, 1);

        // Exhausting all retries returns the last transient error.
        let mut max_attempts = 0usize;
        let exhausted = retry_winhttp_op_with_delays::<()>(None, &[1, 1], || {
            max_attempts += 1;
            Err(WinHttpCallError::from_winhttp("send", ERROR_WINHTTP_TIMEOUT))
        });
        assert!(exhausted.unwrap_err().contains("12002"));
        assert_eq!(max_attempts, 3);

        // Pre-set cancellation aborts before retrying.
        let cancel = AtomicBool::new(false);
        let mut cancel_attempts = 0usize;
        let cancelled = retry_winhttp_op_with_delays::<()>(Some(&cancel), &[50, 50], || {
            cancel_attempts += 1;
            cancel.store(true, AtomicOrdering::Relaxed);
            Err(WinHttpCallError::from_winhttp("send", ERROR_WINHTTP_TIMEOUT))
        });
        assert_eq!(cancelled.unwrap_err(), "Update download cancelled");
        assert_eq!(cancel_attempts, 1);
    }
}
