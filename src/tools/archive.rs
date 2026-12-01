use crate::model::ArchiveEntry;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn is_symlink_mode(unix_mode: Option<u32>) -> bool {
    matches!(unix_mode, Some(m) if (m & 0o170000) == 0o120000)
}

/// Validates an archive entry path against zip-slip, drive-prefix, symlink, and null-byte attacks.
fn validate_entry_path(
    raw_name: &str,
    enclosed: Option<&Path>,
    unix_mode: Option<u32>,
    canon_dest: &Path,
) -> Result<PathBuf, String> {
    if is_symlink_mode(unix_mode) {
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

    let target = canon_dest.join(rel);
    if !target.starts_with(canon_dest) {
        return Err(format!(
            "Unsafe archive path escaped destination (zip-slip protection): {raw_name}"
        ));
    }

    Ok(target)
}

fn entry_matches_selection(name: &str, selected: &[String]) -> bool {
    let norm_name = name.trim_end_matches('/');
    selected.iter().any(|sel| {
        let norm_sel = sel.trim_end_matches('/');
        norm_name == norm_sel || norm_name.starts_with(&format!("{norm_sel}/"))
    })
}

/// Lists entries in a ZIP archive without extracting.
pub fn list_zip_entries(archive_path: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open archive '{}': {e}", archive_path.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("Invalid ZIP archive '{}': {e}", archive_path.display()))?;

    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        entries.push(ArchiveEntry {
            name: entry.name().to_string(),
            is_dir: entry.is_dir(),
            compressed_size: entry.compressed_size(),
            uncompressed_size: entry.size(),
        });
    }
    Ok(entries)
}

/// Extracts all or selected entries from a ZIP archive with strict zip-slip protection.
pub fn extract_zip(
    archive_path: &Path,
    dest_dir: &Path,
    selected: Option<&[String]>,
) -> Result<usize, String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create destination '{}': {e}", dest_dir.display()))?;
    let canon_dest = fs::canonicalize(dest_dir)
        .map_err(|e| format!("Failed to canonicalize destination: {e}"))?;

    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open archive '{}': {e}", archive_path.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("Invalid ZIP archive '{}': {e}", archive_path.display()))?;

    // Pre-validate every entry (or selected entries) before writing anything to disk.
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name().to_string();
        if let Some(sel) = selected {
            if !entry_matches_selection(&raw_name, sel) {
                continue;
            }
        }
        validate_entry_path(
            &raw_name,
            entry.enclosed_name().as_deref(),
            entry.unix_mode(),
            &canon_dest,
        )?;
    }

    let mut extracted_count = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name().to_string();

        if let Some(sel) = selected {
            if !entry_matches_selection(&raw_name, sel) {
                continue;
            }
        }

        let target = validate_entry_path(
            &raw_name,
            entry.enclosed_name().as_deref(),
            entry.unix_mode(),
            &canon_dest,
        )?;

        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            let canon_created = fs::canonicalize(&target).map_err(|e| e.to_string())?;
            if !canon_created.starts_with(&canon_dest) {
                return Err("Unsafe archive directory escaped destination".to_string());
            }
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                let canon_parent = fs::canonicalize(parent).map_err(|e| e.to_string())?;
                if !canon_parent.starts_with(&canon_dest) {
                    return Err("Unsafe archive parent escaped destination".to_string());
                }
            }
            let mut out_file = File::create(&target)
                .map_err(|e| format!("Failed to create '{}': {e}", target.display()))?;
            io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed to extract '{raw_name}': {e}"))?;
            extracted_count += 1;
        }
    }

    Ok(extracted_count)
}

fn path_to_zip_name(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Creates a DEFLATE-compressed ZIP archive from `sources` (recursive for directories).
pub fn create_zip(sources: &[PathBuf], dest_zip: &Path) -> Result<usize, String> {
    if let Some(parent) = dest_zip.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }

    let file = File::create(dest_zip)
        .map_err(|e| format!("Failed to create ZIP '{}': {e}", dest_zip.display()))?;
    let canon_dest_zip = fs::canonicalize(dest_zip).ok();
    let mut writer = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut written_files = 0usize;
    let mut added_dirs: HashSet<String> = HashSet::new();

    for src in sources {
        if !src.exists() {
            return Err(format!("Source path does not exist: {}", src.display()));
        }

        let base_parent = src.parent().unwrap_or_else(|| Path::new(""));
        if src.is_file() {
            if canon_dest_zip.as_ref() == fs::canonicalize(src).ok().as_ref() {
                continue;
            }
            let zip_name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or_else(|| "Invalid source filename".to_string())?;
            writer
                .start_file(&zip_name, options)
                .map_err(|e| e.to_string())?;
            let mut input = File::open(src).map_err(|e| e.to_string())?;
            io::copy(&mut input, &mut writer).map_err(|e| e.to_string())?;
            written_files += 1;
            continue;
        }

        for entry in WalkDir::new(src).follow_links(false).into_iter().flatten() {
            let path = entry.path();
            if canon_dest_zip.is_some() && fs::canonicalize(path).ok() == canon_dest_zip {
                continue;
            }
            let rel = path.strip_prefix(base_parent).unwrap_or(path);
            let mut zip_name = path_to_zip_name(rel);
            if zip_name.is_empty() {
                continue;
            }

            if entry.file_type().is_dir() {
                if !zip_name.ends_with('/') {
                    zip_name.push('/');
                }
                if added_dirs.insert(zip_name.clone()) {
                    writer
                        .add_directory(&zip_name, options)
                        .map_err(|e| e.to_string())?;
                }
            } else if entry.file_type().is_file() {
                writer
                    .start_file(&zip_name, options)
                    .map_err(|e| e.to_string())?;
                let mut input = File::open(path).map_err(|e| e.to_string())?;
                io::copy(&mut input, &mut writer).map_err(|e| e.to_string())?;
                written_files += 1;
            }
        }
    }

    writer.finish().map_err(|e| e.to_string())?;
    Ok(written_files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_zip_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn zip_create_list_and_extract_roundtrip() {
        let dir = temp_dir("roundtrip");
        let src_dir = dir.join("payload");
        let nested = src_dir.join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::write(src_dir.join("root.txt"), b"hello velofm").unwrap();
        fs::write(nested.join("inner.txt"), b"nested content").unwrap();

        let zip_path = dir.join("bundle.zip");
        let created = create_zip(std::slice::from_ref(&src_dir), &zip_path).unwrap();
        assert_eq!(created, 2);

        let entries = list_zip_entries(&zip_path).unwrap();
        assert!(entries.iter().any(|e| e.name == "payload/root.txt"));
        assert!(entries.iter().any(|e| e.name == "payload/sub/inner.txt"));

        let out_dir = dir.join("extracted");
        let extracted = extract_zip(&zip_path, &out_dir, None).unwrap();
        assert_eq!(extracted, 2);
        assert_eq!(
            fs::read(out_dir.join("payload/root.txt")).unwrap(),
            b"hello velofm"
        );
        assert_eq!(
            fs::read(out_dir.join("payload/sub/inner.txt")).unwrap(),
            b"nested content"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_slip_traversal_is_rejected() {
        let dir = temp_dir("zip_slip");
        let evil_zip = dir.join("evil.zip");

        {
            let file = File::create(&evil_zip).unwrap();
            let mut writer = ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            writer.start_file("../../evil.txt", options).unwrap();
            writer.write_all(b"pwned").unwrap();
            writer.finish().unwrap();
        }

        let extract_dir = dir.join("safe_dest");
        let res = extract_zip(&evil_zip, &extract_dir, None);
        assert!(res.is_err());
        assert!(!dir.join("evil.txt").exists());
        assert!(!dir.parent().unwrap().join("evil.txt").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
