use crate::model::ArchiveEntry;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Conflict handling policy when extracting files into an existing destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractOverwritePolicy {
    #[default]
    Overwrite,
    Skip,
    RenameAuto,
}

/// Options for archive extraction.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExtractOptions<'a> {
    pub selected: Option<&'a [String]>,
    pub overwrite: ExtractOverwritePolicy,
    pub cancel: Option<&'a AtomicBool>,
}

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
        norm_name == norm_sel
            || (norm_name.len() > norm_sel.len()
                && norm_name.starts_with(norm_sel)
                && norm_name.as_bytes()[norm_sel.len()] == b'/')
    })
}

fn ensure_verified_dir(
    dir: &Path,
    canon_dest: &Path,
    verified_dirs: &mut HashSet<PathBuf>,
) -> Result<(), String> {
    if verified_dirs.contains(dir) {
        return Ok(());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let canon = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    if !canon.starts_with(canon_dest) {
        return Err("Unsafe archive directory escaped destination".to_string());
    }
    verified_dirs.insert(dir.to_path_buf());
    Ok(())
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

/// Returns `(total_uncompressed_bytes, matching_file_count)` for a ZIP archive.
pub fn total_uncompressed_bytes(
    archive_path: &Path,
    selected: Option<&[String]>,
) -> Result<(u64, usize), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open archive '{}': {e}", archive_path.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("Invalid ZIP archive '{}': {e}", archive_path.display()))?;

    let mut total_bytes = 0u64;
    let mut file_count = 0usize;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        if let Some(sel) = selected {
            if !entry_matches_selection(entry.name(), sel) {
                continue;
            }
        }
        if !entry.is_dir() {
            total_bytes = total_bytes.saturating_add(entry.size());
            file_count += 1;
        }
    }
    Ok((total_bytes, file_count))
}

/// Extracts all or selected entries from a ZIP archive with strict zip-slip protection.
pub fn extract_zip(
    archive_path: &Path,
    dest_dir: &Path,
    selected: Option<&[String]>,
) -> Result<usize, String> {
    extract_zip_with_options(
        archive_path,
        dest_dir,
        &ExtractOptions {
            selected,
            overwrite: ExtractOverwritePolicy::Overwrite,
            cancel: None,
        },
        |_, _| {},
    )
}

/// Extracts all or selected entries from a ZIP archive with overwrite policy, cancellation,
/// cached canonical parent directory verification, and streaming byte progress callback
/// `on_progress(entry_name, bytes_chunk_delta)`.
pub fn extract_zip_with_options(
    archive_path: &Path,
    dest_dir: &Path,
    options: &ExtractOptions<'_>,
    mut on_progress: impl FnMut(&str, u64),
) -> Result<usize, String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create destination '{}': {e}", dest_dir.display()))?;
    let canon_dest = fs::canonicalize(dest_dir)
        .map_err(|e| format!("Failed to canonicalize destination: {e}"))?;

    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open archive '{}': {e}", archive_path.display()))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("Invalid ZIP archive '{}': {e}", archive_path.display()))?;

    // Pre-validate every matching entry before writing anything to disk, caching validated targets.
    let mut targets: Vec<(usize, PathBuf, bool)> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        if options.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("Extraction cancelled".to_string());
        }
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name();
        if let Some(sel) = options.selected {
            if !entry_matches_selection(raw_name, sel) {
                continue;
            }
        }
        let target = validate_entry_path(
            raw_name,
            entry.enclosed_name().as_deref(),
            entry.unix_mode(),
            &canon_dest,
        )?;
        targets.push((i, target, entry.is_dir()));
    }

    let mut verified_dirs: HashSet<PathBuf> = HashSet::with_capacity(targets.len().min(64) + 1);
    verified_dirs.insert(canon_dest.clone());

    let mut extracted_count = 0usize;
    let mut buf = vec![0u8; 64 * 1024];

    for (i, target, is_dir) in targets {
        if options.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("Extraction cancelled".to_string());
        }

        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name().to_string();

        if is_dir {
            ensure_verified_dir(&target, &canon_dest, &mut verified_dirs)?;
            continue;
        }

        if let Some(parent) = target.parent() {
            ensure_verified_dir(parent, &canon_dest, &mut verified_dirs)?;
        }

        let final_target = if target.exists() {
            match options.overwrite {
                ExtractOverwritePolicy::Overwrite => target,
                ExtractOverwritePolicy::Skip => continue,
                ExtractOverwritePolicy::RenameAuto => {
                    crate::fs_core::operations::unique_auto_name(&target)
                }
            }
        } else {
            target
        };

        let mut out_file = BufWriter::new(
            File::create(&final_target)
                .map_err(|e| format!("Failed to create '{}': {e}", final_target.display()))?,
        );

        loop {
            if options.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                drop(out_file);
                let _ = fs::remove_file(&final_target);
                return Err("Extraction cancelled".to_string());
            }
            let n = entry
                .read(&mut buf)
                .map_err(|e| format!("Failed to extract '{raw_name}': {e}"))?;
            if n == 0 {
                break;
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|e| format!("Failed to write '{}': {e}", final_target.display()))?;
            on_progress(&raw_name, n as u64);
        }
        out_file
            .flush()
            .map_err(|e| format!("Failed to flush '{}': {e}", final_target.display()))?;
        extracted_count += 1;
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
    create_zip_with_progress(sources, dest_zip, None, |_, _| {})
}

/// Creates a DEFLATE-compressed ZIP archive atomically via a temporary file, supporting
/// cancellation and progress callbacks `on_progress(entry_name, bytes_delta)`.
pub fn create_zip_with_progress(
    sources: &[PathBuf],
    dest_zip: &Path,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(&str, u64),
) -> Result<usize, String> {
    if let Some(parent) = dest_zip.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }

    let tmp_zip = dest_zip.with_extension(format!("zip.tmp.{}", std::process::id()));
    let file = File::create(&tmp_zip)
        .map_err(|e| format!("Failed to create ZIP '{}': {e}", dest_zip.display()))?;
    let canon_dest_zip = fs::canonicalize(dest_zip).ok();
    let canon_tmp_zip = fs::canonicalize(&tmp_zip).ok();
    let mut writer = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut written_files = 0usize;
    let mut added_dirs: HashSet<String> = HashSet::new();
    let mut buf = vec![0u8; 64 * 1024];

    let write_res: Result<(), String> = (|| {
        for src in sources {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err("Archive creation cancelled".to_string());
            }
            if !src.exists() {
                return Err(format!("Source path does not exist: {}", src.display()));
            }

            let base_parent = src.parent().unwrap_or_else(|| Path::new(""));
            if src.is_file() {
                if src == dest_zip || *src == tmp_zip {
                    continue;
                }
                if canon_dest_zip.is_some()
                    && dest_zip.file_name() == src.file_name()
                    && fs::canonicalize(src).ok() == canon_dest_zip
                {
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
                copy_with_cancel(&mut input, &mut writer, &mut buf, cancel, |n| {
                    on_progress(&zip_name, n);
                })?;
                written_files += 1;
                continue;
            }

            let dest_inside_src = canon_dest_zip
                .as_ref()
                .zip(fs::canonicalize(src).ok())
                .is_some_and(|(d, s)| d.starts_with(&s));
            let tmp_inside_src = canon_tmp_zip
                .as_ref()
                .zip(fs::canonicalize(src).ok())
                .is_some_and(|(t, s)| t.starts_with(&s));

            for entry in WalkDir::new(src).follow_links(false).into_iter().flatten() {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    return Err("Archive creation cancelled".to_string());
                }
                let path = entry.path();
                if path == dest_zip || path == tmp_zip {
                    continue;
                }
                if (dest_inside_src || tmp_inside_src)
                    && matches!(fs::canonicalize(path).ok(), Some(ref c) if Some(c) == canon_dest_zip.as_ref() || Some(c) == canon_tmp_zip.as_ref())
                {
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
                    copy_with_cancel(&mut input, &mut writer, &mut buf, cancel, |n| {
                        on_progress(&zip_name, n);
                    })?;
                    written_files += 1;
                }
            }
        }
        Ok(())
    })();

    if let Err(e) = write_res {
        drop(writer);
        let _ = fs::remove_file(&tmp_zip);
        return Err(e);
    }

    if let Err(e) = writer.finish() {
        let _ = fs::remove_file(&tmp_zip);
        return Err(e.to_string());
    }

    if dest_zip.exists() {
        fs::remove_file(dest_zip)
            .map_err(|e| format!("Failed to replace '{}': {e}", dest_zip.display()))?;
    }
    fs::rename(&tmp_zip, dest_zip)
        .map_err(|e| format!("Failed to finalize '{}': {e}", dest_zip.display()))?;

    Ok(written_files)
}

fn copy_with_cancel(
    reader: &mut impl Read,
    writer: &mut impl Write,
    buf: &mut [u8],
    cancel: Option<&AtomicBool>,
    mut on_chunk: impl FnMut(u64),
) -> Result<(), String> {
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("Archive creation cancelled".to_string());
        }
        let n = reader.read(buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        on_chunk(n as u64);
    }
    Ok(())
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

    #[test]
    fn extract_overwrite_policies_skip_and_rename_auto() {
        let dir = temp_dir("policy");
        let src_file = dir.join("note.txt");
        fs::write(&src_file, b"from-zip").unwrap();
        let zip_path = dir.join("one.zip");
        create_zip(std::slice::from_ref(&src_file), &zip_path).unwrap();

        let out_dir = dir.join("out");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("note.txt"), b"existing").unwrap();

        let skip_opts = ExtractOptions {
            selected: None,
            overwrite: ExtractOverwritePolicy::Skip,
            cancel: None,
        };
        let skipped = extract_zip_with_options(&zip_path, &out_dir, &skip_opts, |_, _| {}).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(fs::read(out_dir.join("note.txt")).unwrap(), b"existing");

        let rename_opts = ExtractOptions {
            selected: None,
            overwrite: ExtractOverwritePolicy::RenameAuto,
            cancel: None,
        };
        let renamed =
            extract_zip_with_options(&zip_path, &out_dir, &rename_opts, |_, _| {}).unwrap();
        assert_eq!(renamed, 1);
        assert_eq!(fs::read(out_dir.join("note.txt")).unwrap(), b"existing");
        assert_eq!(fs::read(out_dir.join("note (2).txt")).unwrap(), b"from-zip");

        let _ = fs::remove_dir_all(&dir);
    }
}
