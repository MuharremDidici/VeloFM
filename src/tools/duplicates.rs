use crate::model::DuplicateGroup;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use walkdir::WalkDir;

const PARTIAL_CHUNK_BYTES: usize = 4096;
const FULL_HASH_BUF_BYTES: usize = 64 * 1024;

fn compute_partial_hash(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    let mut buf = [0u8; PARTIAL_CHUNK_BYTES];
    let head_len = PARTIAL_CHUNK_BYTES.min(size as usize);
    if head_len > 0 {
        file.read_exact(&mut buf[..head_len]).ok()?;
        hasher.update(&buf[..head_len]);
    }

    if size > PARTIAL_CHUNK_BYTES as u64 {
        let tail_start = size.saturating_sub(PARTIAL_CHUNK_BYTES as u64);
        file.seek(SeekFrom::Start(tail_start)).ok()?;
        let tail_len = (size - tail_start) as usize;
        file.read_exact(&mut buf[..tail_len]).ok()?;
        hasher.update(&buf[..tail_len]);
    }

    Some(*hasher.finalize().as_bytes())
}

fn compute_full_blake3(path: &Path, cancel: &AtomicBool) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; FULL_HASH_BUF_BYTES];

    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    Some(hasher.finalize().to_hex().to_string())
}

/// Executes the 3-stage BLAKE3 duplicate detection pipeline:
/// 1) Group by exact file size (`>= min_size`)
/// 2) Partial 4 KiB head + 4 KiB tail `blake3` hash
/// 3) Parallel full-file `blake3` hash via `rayon`
pub fn find_duplicates(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &AtomicBool,
    on_progress: impl Fn(u8, usize, usize) + Sync + Send,
) -> Result<Vec<DuplicateGroup>, String> {
    if roots.is_empty() {
        return Ok(Vec::new());
    }

    // Deduplicate roots up front so Stage 1 never needs per-file `fs::canonicalize` syscalls.
    let mut unique_roots: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        let canon = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if !unique_roots
            .iter()
            .any(|(existing_c, _)| canon.starts_with(existing_c))
        {
            unique_roots.retain(|(existing_c, _)| !existing_c.starts_with(&canon));
            unique_roots.push((canon, root.clone()));
        }
    }
    let multi_root = unique_roots.len() > 1;

    // Stage 1: Collect files >= min_size and group by exact byte length.
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut scanned_files = 0usize;

    for (_, root) in unique_roots {
        if cancel.load(Ordering::Relaxed) {
            return Err("Duplicate scan cancelled".to_string());
        }

        for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Duplicate scan cancelled".to_string());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            #[cfg(windows)]
            {
                use crate::model::FileAttributes;
                use std::os::windows::fs::MetadataExt;
                if FileAttributes::from_bits_truncate(meta.file_attributes()).is_cloud_only() {
                    continue;
                }
            }
            let size = meta.len();
            if size < min_size {
                continue;
            }

            let path = entry.path().to_path_buf();
            if multi_root && !seen_paths.insert(path.clone()) {
                continue;
            }

            scanned_files += 1;
            if scanned_files & 63 == 0 {
                on_progress(1, scanned_files, scanned_files);
            }
            by_size.entry(size).or_default().push(path);
        }
    }
    on_progress(1, scanned_files, scanned_files);

    let stage2_candidates: Vec<(u64, PathBuf)> = by_size
        .into_iter()
        .filter(|(_, paths)| paths.len() >= 2)
        .flat_map(|(size, paths)| paths.into_iter().map(move |p| (size, p)))
        .collect();

    if stage2_candidates.is_empty() {
        return Ok(Vec::new());
    }

    // Stage 2: Partial head+tail BLAKE3 hashing in parallel.
    let stage2_total = stage2_candidates.len();
    let stage2_done = AtomicUsize::new(0);
    on_progress(2, 0, stage2_total);

    let partial_results: Vec<Option<(u64, [u8; 32], PathBuf)>> = stage2_candidates
        .into_par_iter()
        .map(|(size, path)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let res = compute_partial_hash(&path, size).map(|hash| (size, hash, path));
            let done = stage2_done.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 15 == 0 || done == stage2_total {
                on_progress(2, done, stage2_total);
            }
            res
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return Err("Duplicate scan cancelled".to_string());
    }

    let mut by_partial: HashMap<(u64, [u8; 32]), Vec<PathBuf>> = HashMap::new();
    for item in partial_results.into_iter().flatten() {
        by_partial
            .entry((item.0, item.1))
            .or_default()
            .push(item.2);
    }

    let stage3_candidates: Vec<(u64, PathBuf)> = by_partial
        .into_iter()
        .filter(|(_, paths)| paths.len() >= 2)
        .flat_map(|((size, _), paths)| paths.into_iter().map(move |p| (size, p)))
        .collect();

    if stage3_candidates.is_empty() {
        return Ok(Vec::new());
    }

    // Stage 3: Full-file streaming BLAKE3 hashing in parallel.
    let stage3_total = stage3_candidates.len();
    let stage3_done = AtomicUsize::new(0);
    on_progress(3, 0, stage3_total);

    let full_results: Vec<Option<(u64, String, PathBuf)>> = stage3_candidates
        .into_par_iter()
        .map(|(size, path)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let res = compute_full_blake3(&path, cancel).map(|hex| (size, hex, path));
            let done = stage3_done.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 7 == 0 || done == stage3_total {
                on_progress(3, done, stage3_total);
            }
            res
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return Err("Duplicate scan cancelled".to_string());
    }

    let mut by_full: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    for item in full_results.into_iter().flatten() {
        by_full.entry((item.0, item.1)).or_default().push(item.2);
    }

    let mut groups: Vec<DuplicateGroup> = by_full
        .into_iter()
        .filter(|(_, paths)| paths.len() >= 2)
        .map(|((file_size, blake3_hex), mut paths)| {
            paths.sort();
            DuplicateGroup {
                blake3_hex,
                file_size,
                paths,
            }
        })
        .collect();

    groups.sort_unstable_by(|a, b| {
        let wasted_a = a.file_size.saturating_mul((a.paths.len() - 1) as u64);
        let wasted_b = b.file_size.saturating_mul((b.paths.len() - 1) as u64);
        wasted_b
            .cmp(&wasted_a)
            .then_with(|| b.file_size.cmp(&a.file_size))
            .then_with(|| a.blake3_hex.cmp(&b.blake3_hex))
    });

    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_dup_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn three_stage_duplicate_detection_handles_partial_collision_and_min_size() {
        let dir = temp_dir("3stage");

        // Same first 4K + last 4K, but different middle byte -> caught at Stage 3!
        let mut middle_diff_a = vec![b'A'; 16 * 1024];
        let mut middle_diff_b = vec![b'A'; 16 * 1024];
        middle_diff_b[8192] = b'B';
        fs::write(dir.join("near_a.bin"), &middle_diff_a).unwrap();
        fs::write(dir.join("near_b.bin"), &middle_diff_b).unwrap();

        // True duplicates >= min_size
        middle_diff_a[5000] = b'Z';
        fs::write(dir.join("dup_1.bin"), &middle_diff_a).unwrap();
        fs::write(dir.join("dup_2.bin"), &middle_diff_a).unwrap();

        // Below min_size (should be ignored)
        fs::write(dir.join("tiny_1.txt"), b"hi").unwrap();
        fs::write(dir.join("tiny_2.txt"), b"hi").unwrap();

        let stages = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let groups = find_duplicates(std::slice::from_ref(&dir), 1024, &cancel, |stage, _, _| {
            stages.lock().unwrap().push(stage);
        })
        .unwrap();

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].file_size, 16 * 1024);
        assert_eq!(groups[0].paths.len(), 2);
        let names: Vec<String> = groups[0]
            .paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["dup_1.bin", "dup_2.bin"]);

        let recorded = stages.into_inner().unwrap();
        assert!(recorded.contains(&1));
        assert!(recorded.contains(&2));
        assert!(recorded.contains(&3));

        let _ = fs::remove_dir_all(&dir);
    }
}
