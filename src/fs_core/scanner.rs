use crate::model::{EntryKind, FileAttributes, FileEntry, SortColumn, SortDirection};
use chrono::{DateTime, Utc};
use std::cmp::Ordering;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

/// Windows natural numeric string comparison (`file2` < `file10`), case-insensitive.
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

            let num_a = &a[start_a..i];
            let num_b = &b[start_b..j];
            let trim_a = num_a.trim_start_matches('0');
            let trim_b = num_b.trim_start_matches('0');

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
    entries.sort_by(|a, b| {
        if folders_first {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                _ => {}
            }
        }

        let primary = match column {
            SortColumn::Name => natural_cmp(&a.name, &b.name),
            SortColumn::Size => a.size.cmp(&b.size),
            SortColumn::Modified => a.modified.cmp(&b.modified),
            SortColumn::Type => a
                .is_dir()
                .cmp(&b.is_dir())
                .reverse()
                .then_with(|| natural_cmp(&a.extension, &b.extension)),
            SortColumn::Extension => natural_cmp(&a.extension, &b.extension),
        };

        let directed = match direction {
            SortDirection::Ascending => primary,
            SortDirection::Descending => primary.reverse(),
        };

        directed.then_with(|| natural_cmp(&a.name, &b.name))
    });
}

/// Scans a single directory non-recursively into `FileEntry` records.
pub fn scan_directory(
    path: &Path,
    show_hidden: bool,
    cancel: &AtomicBool,
) -> Result<Vec<FileEntry>, String> {
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Scan cancelled".to_string());
    }

    let read_dir = std::fs::read_dir(path)
        .map_err(|e| format!("Failed to read directory {}: {e}", path.display()))?;

    let mut entries = Vec::with_capacity(128);

    for item in read_dir {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err("Scan cancelled".to_string());
        }

        let Ok(dir_entry) = item else {
            continue;
        };

        let name = dir_entry.file_name().to_string_lossy().into_owned();
        let entry_path = dir_entry.path();

        let file_type = dir_entry.file_type().ok();
        let meta = match dir_entry.metadata() {
            Ok(m) => m,
            Err(_) => match std::fs::symlink_metadata(&entry_path) {
                Ok(m) => m,
                Err(_) => continue,
            },
        };

        let raw_attrs = meta.file_attributes();
        let attributes = FileAttributes::from_bits_truncate(raw_attrs);

        let is_hidden_or_sys = attributes.contains(FileAttributes::HIDDEN)
            || attributes.contains(FileAttributes::SYSTEM)
            || name.starts_with('.');

        if !show_hidden && is_hidden_or_sys {
            continue;
        }

        let is_symlink = file_type.is_some_and(|ft| ft.is_symlink())
            || attributes.contains(FileAttributes::REPARSE_POINT);
        let is_dir = file_type.map_or_else(|| meta.is_dir(), |ft| ft.is_dir());

        let kind = match (is_dir, is_symlink) {
            (true, false) => EntryKind::Directory,
            (true, true) => EntryKind::SymlinkDir,
            (false, true) => EntryKind::SymlinkFile,
            (false, false) => EntryKind::File,
        };

        let size = if kind.is_dir() { 0 } else { meta.len() };
        let modified = meta.modified().ok().map(DateTime::<Utc>::from);
        let created = meta.created().ok().map(DateTime::<Utc>::from);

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
    }

    if cancel.load(AtomicOrdering::Relaxed) {
        return Err("Scan cancelled".to_string());
    }

    sort_entries(
        &mut entries,
        SortColumn::Name,
        SortDirection::Ascending,
        true,
    );

    Ok(entries)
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
}
