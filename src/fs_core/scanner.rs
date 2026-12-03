use crate::model::{EntryKind, FileAttributes, FileEntry, SortColumn, SortDirection};
use chrono::{DateTime, Utc};
use std::cmp::Ordering;
use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
};

const IO_REPARSE_TAG_CLOUD_MASK: u32 = 0xFFFF_0000;
const IO_REPARSE_TAG_CLOUD: u32 = 0x9000_0000;

/// Options controlling directory scanning, attribute filtering, and optional sorting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanOptions {
    pub show_hidden: bool,
    pub show_system: bool,
    pub natural_sort: bool,
    pub sort: Option<(SortColumn, SortDirection, bool)>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            show_system: false,
            natural_sort: true,
            sort: Some((SortColumn::Name, SortDirection::Ascending, true)),
        }
    }
}

#[inline]
fn trim_leading_zero_bytes(bytes: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b'0' {
        i += 1;
    }
    &bytes[i..]
}

/// Zero-allocation case-insensitive string comparison with ASCII fast-path.
pub fn cmp_ignore_case(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;

    while i < ab.len() && j < bb.len() {
        let ca = ab[i];
        let cb = bb[j];
        if ca.is_ascii() && cb.is_ascii() {
            let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        } else {
            let ch_a = a[i..].chars().next().unwrap();
            let ch_b = b[j..].chars().next().unwrap();
            let ord = ch_a.to_lowercase().cmp(ch_b.to_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            i += ch_a.len_utf8();
            j += ch_b.len_utf8();
        }
    }

    ab.len().cmp(&bb.len())
}

/// Windows natural numeric string comparison (`file2` < `file10`), case-insensitive.
/// Uses an ASCII byte fast-path to avoid `char::to_lowercase()` iterators in the common case.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;
    let mut first_case_diff: Option<Ordering> = None;

    while i < ab.len() && j < bb.len() {
        let ca = ab[i];
        let cb = bb[j];

        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let start_a = i;
            let start_b = j;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }

            let num_a = &ab[start_a..i];
            let num_b = &bb[start_b..j];
            let trim_a = trim_leading_zero_bytes(num_a);
            let trim_b = trim_leading_zero_bytes(num_b);

            let mag_cmp = trim_a.len().cmp(&trim_b.len()).then_with(|| trim_a.cmp(trim_b));
            if mag_cmp != Ordering::Equal {
                return mag_cmp;
            }
            // Tie-break on leading-zero count (fewer leading zeros first) for strict total order.
            let len_cmp = num_a.len().cmp(&num_b.len());
            if len_cmp != Ordering::Equal {
                return len_cmp;
            }
            continue;
        }

        if ca.is_ascii() && cb.is_ascii() {
            i += 1;
            j += 1;
            let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            if first_case_diff.is_none() && ca != cb {
                first_case_diff = Some(ca.cmp(&cb));
            }
            continue;
        }

        // Handle UTF-8 chars cleanly for Turkish and general Unicode filenames.
        let ch_a = a[i..].chars().next().unwrap();
        let ch_b = b[j..].chars().next().unwrap();
        i += ch_a.len_utf8();
        j += ch_b.len_utf8();

        let ord = ch_a.to_lowercase().cmp(ch_b.to_lowercase());
        if ord != Ordering::Equal {
            return ord;
        }
        if first_case_diff.is_none() && ch_a != ch_b {
            first_case_diff = Some(ch_a.cmp(&ch_b));
        }
    }

    ab.len()
        .cmp(&bb.len())
        .then_with(|| first_case_diff.unwrap_or(Ordering::Equal))
}

/// Sorts `entries` in-place according to column, direction, and folders-first preference.
pub fn sort_entries(
    entries: &mut [FileEntry],
    column: SortColumn,
    direction: SortDirection,
    folders_first: bool,
) {
    sort_entries_with_mode(entries, column, direction, folders_first, true);
}

/// Sorts `entries` in-place with configurable natural vs lexicographic name ordering.
pub fn sort_entries_with_mode(
    entries: &mut [FileEntry],
    column: SortColumn,
    direction: SortDirection,
    folders_first: bool,
    natural: bool,
) {
    let cmp_name = |a: &str, b: &str| {
        if natural {
            natural_cmp(a, b)
        } else {
            cmp_ignore_case(a, b)
        }
    };
    entries.sort_unstable_by(|a, b| {
        if folders_first {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                _ => {}
            }
        }

        let primary = match column {
            SortColumn::Name => cmp_name(&a.name, &b.name),
            SortColumn::Size => a.size.cmp(&b.size),
            SortColumn::Modified => a.modified.cmp(&b.modified),
            SortColumn::Type => a
                .is_dir()
                .cmp(&b.is_dir())
                .reverse()
                .then_with(|| cmp_ignore_case(&a.extension, &b.extension)),
            SortColumn::Extension => cmp_ignore_case(&a.extension, &b.extension),
        };

        let directed = match direction {
            SortDirection::Ascending => primary,
            SortDirection::Descending => primary.reverse(),
        };

        directed.then_with(|| cmp_name(&a.name, &b.name))
    });
}

struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE && !self.0.is_null() {
            // SAFETY: Valid search handle returned by `FindFirstFileExW`.
            unsafe {
                FindClose(self.0);
            }
        }
    }
}

#[inline]
fn filetime_to_utc(low: u32, high: u32) -> Option<DateTime<Utc>> {
    let ticks = ((high as u64) << 32) | (low as u64);
    const EPOCH_DIFF_TICKS: u64 = 116_444_736_000_000_000;
    if ticks < EPOCH_DIFF_TICKS {
        return None;
    }
    let unix_ticks = ticks - EPOCH_DIFF_TICKS;
    let secs = (unix_ticks / 10_000_000) as i64;
    let nanos = ((unix_ticks % 10_000_000) * 100) as u32;
    DateTime::from_timestamp(secs, nanos)
}

fn build_search_pattern_w(dir: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if !matches!(wide.last().copied(), Some(0x005C | 0x002F)) {
        wide.push(b'\\' as u16);
    }
    wide.push(b'*' as u16);
    wide.push(0);
    wide
}

#[inline]
fn is_dot_or_dotdot(name_w: &[u16]) -> bool {
    matches!(name_w, [0x002E] | [0x002E, 0x002E])
}

fn for_each_find_entry(
    path: &Path,
    cancel: &AtomicBool,
    mut visit: impl FnMut(&WIN32_FIND_DATAW, &[u16]),
) -> Result<(), String> {
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Scan cancelled".to_string());
    }

    let pattern_w = build_search_pattern_w(path);
    let mut find_data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    // SAFETY: `pattern_w` is null-terminated UTF-16 and `find_data` is writable stack storage.
    let handle = unsafe {
        FindFirstFileExW(
            pattern_w.as_ptr(),
            FindExInfoBasic,
            (&mut find_data as *mut WIN32_FIND_DATAW).cast::<c_void>(),
            FindExSearchNameMatch,
            null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        let code = unsafe { GetLastError() };
        if code == ERROR_FILE_NOT_FOUND && path.is_dir() {
            return Ok(());
        }
        let err = std::io::Error::from_raw_os_error(code as i32);
        return Err(format!("Failed to read directory {}: {err}", path.display()));
    }
    let _guard = FindHandle(handle);

    loop {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err("Scan cancelled".to_string());
        }

        let name_len = find_data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(find_data.cFileName.len());
        let name_w = &find_data.cFileName[..name_len];

        if !is_dot_or_dotdot(name_w) {
            visit(&find_data, name_w);
        }

        // SAFETY: `handle` is open and `find_data` is valid stack storage.
        let ok = unsafe { FindNextFileW(handle, &mut find_data) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            if code == ERROR_NO_MORE_FILES {
                break;
            }
            let err = std::io::Error::from_raw_os_error(code as i32);
            return Err(format!("Failed to read directory {}: {err}", path.display()));
        }
    }

    Ok(())
}

/// Scans a single directory non-recursively into `FileEntry` records using default options
/// (sorted by Name ascending, folders first, separating hidden/system via `show_hidden`).
pub fn scan_directory(
    path: &Path,
    show_hidden: bool,
    cancel: &AtomicBool,
) -> Result<Vec<FileEntry>, String> {
    scan_directory_with_options(
        path,
        ScanOptions {
            show_hidden,
            show_system: show_hidden,
            natural_sort: true,
            sort: Some((SortColumn::Name, SortDirection::Ascending, true)),
        },
        cancel,
    )
}

/// Scans a single directory non-recursively with explicit hidden/system visibility and optional sorting.
/// Passing `sort: None` avoids duplicate sorting when the caller sorts immediately afterwards.
pub fn scan_directory_with_options(
    path: &Path,
    options: ScanOptions,
    cancel: &AtomicBool,
) -> Result<Vec<FileEntry>, String> {
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Scan cancelled".to_string());
    }

    // Handle UNC server roots (`\\server` or `\\192.168.1.10`) by enumerating SMB shares via NetShareEnum.
    if let Some(server) = crate::model::unc_server_root(path) {
        let shares = crate::platform::network::enumerate_server_shares(&server)?;
        let mut entries: Vec<FileEntry> = shares
            .into_iter()
            .filter_map(|sh| {
                let is_hidden = sh.is_admin_share || sh.name.starts_with('.');
                if !options.show_hidden && is_hidden {
                    return None;
                }
                let attrs = if is_hidden {
                    FileAttributes::DIRECTORY | FileAttributes::HIDDEN
                } else {
                    FileAttributes::DIRECTORY
                };
                Some(FileEntry {
                    name: sh.name,
                    path: PathBuf::from(sh.unc_path),
                    kind: EntryKind::Directory,
                    size: 0,
                    modified: None,
                    created: None,
                    extension: String::new(),
                    attributes: attrs,
                    git_status: None,
                    tag: None,
                })
            })
            .collect();
        if let Some((col, dir, folders_first)) = options.sort {
            sort_entries_with_mode(&mut entries, col, dir, folders_first, options.natural_sort);
        }
        return Ok(entries);
    }

    let mut entries = Vec::with_capacity(128);

    for_each_find_entry(path, cancel, |find_data, name_w| {
        let raw_attrs = find_data.dwFileAttributes;
        let attributes = FileAttributes::from_bits_truncate(raw_attrs);
        let starts_with_dot = name_w.first().copied() == Some(b'.' as u16);

        let is_hidden = attributes.contains(FileAttributes::HIDDEN) || starts_with_dot;
        let is_system = attributes.contains(FileAttributes::SYSTEM);

        let visible = if is_system {
            options.show_system
        } else if is_hidden {
            options.show_hidden
        } else {
            true
        };
        if !visible {
            return;
        }

        let os_name = OsString::from_wide(name_w);
        let name = os_name.to_string_lossy().into_owned();
        let entry_path = path.join(OsStr::new(&os_name));

        let is_dir = (raw_attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
        let is_reparse = attributes.contains(FileAttributes::REPARSE_POINT);

        let kind = match (is_dir, is_reparse) {
            (true, false) => EntryKind::Directory,
            (true, true) => EntryKind::SymlinkDir,
            (false, true) => EntryKind::SymlinkFile,
            (false, false) => EntryKind::File,
        };

        let is_cloud_reparse = is_reparse
            && ((find_data.dwReserved0 & IO_REPARSE_TAG_CLOUD_MASK) == IO_REPARSE_TAG_CLOUD
                || attributes.is_cloud_only());

        let mut size = if kind.is_dir() {
            0
        } else {
            ((find_data.nFileSizeHigh as u64) << 32) | (find_data.nFileSizeLow as u64)
        };
        let mut modified = filetime_to_utc(
            find_data.ftLastWriteTime.dwLowDateTime,
            find_data.ftLastWriteTime.dwHighDateTime,
        );
        let mut created = filetime_to_utc(
            find_data.ftCreationTime.dwLowDateTime,
            find_data.ftCreationTime.dwHighDateTime,
        );

        // Only resolve target metadata for non-cloud file symlinks (rare); regular files and
        // directories already have full metadata in `WIN32_FIND_DATAW` with zero extra syscalls.
        if is_reparse && !is_dir && !is_cloud_reparse && size == 0 {
            if let Ok(meta) = std::fs::metadata(&entry_path) {
                size = meta.len();
                if let Ok(m) = meta.modified() {
                    modified = Some(DateTime::<Utc>::from(m));
                }
                if let Ok(c) = meta.created() {
                    created = Some(DateTime::<Utc>::from(c));
                }
            }
        }

        let extension = if kind.is_dir() {
            String::new()
        } else {
            Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string()
        };

        entries.push(FileEntry {
            name,
            path: entry_path,
            kind,
            size,
            modified,
            created,
            extension,
            attributes,
            git_status: None,
            tag: None,
        });
    })?;

    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Scan cancelled".to_string());
    }

    if let Some((col, dir, folders_first)) = options.sort {
        sort_entries_with_mode(&mut entries, col, dir, folders_first, options.natural_sort);
    }

    Ok(entries)
}

/// Fast directory-only scan returning naturally-sorted child directory paths (used by folder tree).
pub fn scan_subdirs_only(
    path: &Path,
    show_hidden: bool,
    show_system: bool,
    cancel: &AtomicBool,
) -> Result<Vec<PathBuf>, String> {
    let mut dirs: Vec<(String, PathBuf)> = Vec::with_capacity(32);

    for_each_find_entry(path, cancel, |find_data, name_w| {
        let raw_attrs = find_data.dwFileAttributes;
        if (raw_attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return;
        }
        let attributes = FileAttributes::from_bits_truncate(raw_attrs);
        let starts_with_dot = name_w.first().copied() == Some(b'.' as u16);
        let is_hidden = attributes.contains(FileAttributes::HIDDEN) || starts_with_dot;
        let is_system = attributes.contains(FileAttributes::SYSTEM);

        let visible = if is_system {
            show_system
        } else if is_hidden {
            show_hidden
        } else {
            true
        };
        if !visible {
            return;
        }

        let os_name = OsString::from_wide(name_w);
        let name = os_name.to_string_lossy().into_owned();
        let entry_path = path.join(OsStr::new(&os_name));
        dirs.push((name, entry_path));
    })?;

    dirs.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    Ok(dirs.into_iter().map(|(_, p)| p).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::windows_api::update_file_attributes;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_scanner_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn natural_sort_orders_numeric_segments_correctly() {
        let mut names = vec!["file10.txt", "file2.txt", "file1.txt", "file20.txt", "File3.txt"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["file1.txt", "file2.txt", "File3.txt", "file10.txt", "file20.txt"]
        );
    }

    #[test]
    fn scan_directory_sorts_folders_first_and_natural() {
        let dir = make_temp_dir("sort");
        fs::create_dir_all(dir.join("zebra_dir")).unwrap();
        fs::create_dir_all(dir.join("alpha_dir")).unwrap();
        fs::write(dir.join("item10.txt"), b"10").unwrap();
        fs::write(dir.join("item2.txt"), b"2").unwrap();
        fs::write(dir.join("item1.txt"), b"1").unwrap();

        let cancel = AtomicBool::new(false);
        let entries = scan_directory(&dir, true, &cancel).expect("scan");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["alpha_dir", "zebra_dir", "item1.txt", "item2.txt", "item10.txt"]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_directory_filters_hidden_and_dot_files() {
        let dir = make_temp_dir("hidden");
        let visible = dir.join("visible.txt");
        let dotfile = dir.join(".env");
        let win_hidden = dir.join("secret.txt");

        fs::write(&visible, b"ok").unwrap();
        fs::write(&dotfile, b"secret").unwrap();
        fs::write(&win_hidden, b"hidden").unwrap();
        update_file_attributes(&win_hidden, FileAttributes::HIDDEN, FileAttributes::empty())
            .expect("set hidden attr");

        let cancel = AtomicBool::new(false);
        let without_hidden = scan_directory(&dir, false, &cancel).expect("scan no hidden");
        assert_eq!(without_hidden.len(), 1);
        assert_eq!(without_hidden[0].name, "visible.txt");

        let with_hidden = scan_directory(&dir, true, &cancel).expect("scan with hidden");
        assert_eq!(with_hidden.len(), 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_directory_respects_cancel_flag() {
        let dir = make_temp_dir("cancel");
        fs::write(dir.join("a.txt"), b"a").unwrap();

        let cancel = AtomicBool::new(true);
        let res = scan_directory(&dir, true, &cancel);
        assert!(res.is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_separates_hidden_and_system_and_subdirs_only() {
        let dir = make_temp_dir("hidden_sys");
        let sub = dir.join("sub_folder");
        fs::create_dir_all(&sub).unwrap();
        let hidden_file = dir.join("hidden.txt");
        let sys_file = dir.join("sys.txt");
        fs::write(&hidden_file, b"h").unwrap();
        fs::write(&sys_file, b"s").unwrap();
        update_file_attributes(&hidden_file, FileAttributes::HIDDEN, FileAttributes::empty())
            .expect("set hidden");
        update_file_attributes(&sys_file, FileAttributes::SYSTEM, FileAttributes::empty())
            .expect("set system");

        let cancel = AtomicBool::new(false);
        let hidden_only = scan_directory_with_options(
            &dir,
            ScanOptions {
                show_hidden: true,
                show_system: false,
                natural_sort: true,
                sort: None,
            },
            &cancel,
        )
        .unwrap();
        assert!(hidden_only.iter().any(|e| e.name == "hidden.txt"));
        assert!(!hidden_only.iter().any(|e| e.name == "sys.txt"));

        let subdirs = scan_subdirs_only(&dir, false, false, &cancel).unwrap();
        assert_eq!(subdirs, vec![sub]);
        assert_eq!(cmp_ignore_case("RS", "rs"), Ordering::Equal);

        let _ = fs::remove_dir_all(&dir);
    }
}
