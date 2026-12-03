use crate::model::{DuplicateEntry, DuplicateGroup};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use walkdir::WalkDir;

const PARTIAL_CHUNK_BYTES: usize = 4096;
const SMALL_FILE_SINGLE_PASS_BYTES: u64 = (PARTIAL_CHUNK_BYTES * 2) as u64; // 8 KiB
const FULL_HASH_BUF_BYTES: usize = 64 * 1024;
const MAX_MODIFIED_CACHE_ENTRIES: usize = 20_000;

static MODIFIED_CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<DateTime<Utc>>>>> = OnceLock::new();

/// Duplicate file record including cached `modified` timestamp captured during Stage 1 scan.
#[derive(Debug, Clone)]
pub struct DuplicateFileInfo {
    pub path: PathBuf,
    pub modified: Option<DateTime<Utc>>,
}

/// Group of identical files discovered by duplicate scan, including cached `modified` timestamps.
#[derive(Debug, Clone)]
pub struct DuplicateGroupWithMeta {
    pub blake3_hex: String,
    pub file_size: u64,
    pub files: Vec<DuplicateFileInfo>,
}

/// Returns the cached `modified` timestamp captured during duplicate scanning, if present.
pub fn cached_modified_time(path: &Path) -> Option<DateTime<Utc>> {
    let cache = MODIFIED_CACHE.get()?;
    cache.lock().unwrap().get(path).copied().flatten()
}

/// Returns cached `modified` timestamp or falls back to `fs::metadata(path)` if not cached.
pub fn modified_time_cached_or_stat(path: &Path) -> Option<DateTime<Utc>> {
    if let Some(cache) = MODIFIED_CACHE.get() {
        if let Some(&entry) = cache.lock().unwrap().get(path) {
            return entry;
        }
    }
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(DateTime::<Utc>::from)
}

fn cache_modified_batch(entries: &[(PathBuf, Option<DateTime<Utc>>)]) {
    if entries.is_empty() {
        return;
    }
    let cache = MODIFIED_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap();
    if guard.len() + entries.len() > MAX_MODIFIED_CACHE_ENTRIES {
        guard.clear();
    }
    for (p, m) in entries {
        guard.insert(p.clone(), *m);
    }
}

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

fn compute_full_blake3_small(path: &Path, size: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; SMALL_FILE_SINGLE_PASS_BYTES as usize];
    let mut total_read = 0usize;
    let target = size as usize;
    while total_read < target {
        let n = file.read(&mut buf[total_read..target]).ok()?;
        if n == 0 {
            break;
        }
        total_read += n;
    }
    Some(blake3::hash(&buf[..total_read]).to_hex().to_string())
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

enum Stage2Hash {
    FullSmall {
        size: u64,
        hex: String,
        path: PathBuf,
        modified: Option<DateTime<Utc>>,
    },
    PartialLarge {
        size: u64,
        hash: [u8; 32],
        path: PathBuf,
        modified: Option<DateTime<Utc>>,
    },
}

/// Executes the 3-stage BLAKE3 duplicate detection pipeline:
/// 1) Group by exact file size (`>= min_size`) while caching `modified` timestamps
/// 2) Files `<= 8 KiB` compute full BLAKE3 in a single read (never re-read in Stage 3);
///    larger files compute a 4 KiB head + 4 KiB tail `blake3` partial hash
/// 3) Parallel full-file `blake3` hash via `rayon` for remaining Stage 2 collisions
pub fn find_duplicates(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &AtomicBool,
    on_progress: impl Fn(u8, usize, usize) + Sync + Send,
) -> Result<Vec<DuplicateGroup>, String> {
    let groups = find_duplicates_with_meta(roots, min_size, cancel, on_progress)?;
    Ok(groups
        .into_iter()
        .map(|g| DuplicateGroup {
            blake3_hex: g.blake3_hex,
            file_size: g.file_size,
            entries: g
                .files
                .into_iter()
                .map(|f| DuplicateEntry {
                    path: f.path,
                    modified: f.modified,
                })
                .collect(),
        })
        .collect())
}

/// Executes the duplicate detection pipeline and returns `DuplicateGroupWithMeta` containing
/// cached `modified` timestamps so UI selection (`keep oldest/newest`) avoids extra `fs::metadata` calls.
pub fn find_duplicates_with_meta(
    roots: &[PathBuf],
    min_size: u64,
    cancel: &AtomicBool,
    on_progress: impl Fn(u8, usize, usize) + Sync + Send,
) -> Result<Vec<DuplicateGroupWithMeta>, String> {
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

    // Stage 1: Collect files >= min_size, capture `modified`, and group by exact byte length.
    type SizeCandidate = (PathBuf, Option<DateTime<Utc>>);
    type FullHashResult = (u64, String, PathBuf, Option<DateTime<Utc>>);
    let mut by_size: HashMap<u64, Vec<SizeCandidate>> = HashMap::new();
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

            let modified = meta.modified().ok().map(DateTime::<Utc>::from);

            scanned_files += 1;
            if scanned_files & 63 == 0 {
                on_progress(1, scanned_files, scanned_files);
            }
            by_size.entry(size).or_default().push((path, modified));
        }
    }
    on_progress(1, scanned_files, scanned_files);

    let stage2_candidates: Vec<(u64, PathBuf, Option<DateTime<Utc>>)> = by_size
        .into_iter()
        .filter(|(_, entries)| entries.len() >= 2)
        .flat_map(|(size, entries)| entries.into_iter().map(move |(p, m)| (size, p, m)))
        .collect();

    if stage2_candidates.is_empty() {
        return Ok(Vec::new());
    }

    // Stage 2: Small files (<= 8 KiB) get full BLAKE3 in one read; larger files get partial hash.
    let stage2_total = stage2_candidates.len();
    let stage2_done = AtomicUsize::new(0);
    on_progress(2, 0, stage2_total);

    let stage2_results: Vec<Option<Stage2Hash>> = stage2_candidates
        .into_par_iter()
        .map(|(size, path, modified)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let res = if size <= SMALL_FILE_SINGLE_PASS_BYTES {
                compute_full_blake3_small(&path, size).map(|hex| Stage2Hash::FullSmall {
                    size,
                    hex,
                    path,
                    modified,
                })
            } else {
                compute_partial_hash(&path, size).map(|hash| Stage2Hash::PartialLarge {
                    size,
                    hash,
                    path,
                    modified,
                })
            };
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

    let mut by_full: HashMap<(u64, String), Vec<DuplicateFileInfo>> = HashMap::new();
    let mut by_partial: HashMap<(u64, [u8; 32]), Vec<SizeCandidate>> = HashMap::new();

    for item in stage2_results.into_iter().flatten() {
        match item {
            Stage2Hash::FullSmall {
                size,
                hex,
                path,
                modified,
            } => {
                by_full
                    .entry((size, hex))
                    .or_default()
                    .push(DuplicateFileInfo { path, modified });
            }
            Stage2Hash::PartialLarge {
                size,
                hash,
                path,
                modified,
            } => {
                by_partial
                    .entry((size, hash))
                    .or_default()
                    .push((path, modified));
            }
        }
    }

    let stage3_candidates: Vec<(u64, PathBuf, Option<DateTime<Utc>>)> = by_partial
        .into_iter()
        .filter(|(_, entries)| entries.len() >= 2)
        .flat_map(|((size, _), entries)| entries.into_iter().map(move |(p, m)| (size, p, m)))
        .collect();

    if !stage3_candidates.is_empty() {
        // Stage 3: Full-file streaming BLAKE3 hashing in parallel for large candidates (> 8 KiB).
        let stage3_total = stage3_candidates.len();
        let stage3_done = AtomicUsize::new(0);
        on_progress(3, 0, stage3_total);

        let full_results: Vec<Option<FullHashResult>> = stage3_candidates
                .into_par_iter()
                .map(|(size, path, modified)| {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let res =
                        compute_full_blake3(&path, cancel).map(|hex| (size, hex, path, modified));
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

        for (size, hex, path, modified) in full_results.into_iter().flatten() {
            by_full
                .entry((size, hex))
                .or_default()
                .push(DuplicateFileInfo { path, modified });
        }
    }

    let mut cache_batch: Vec<(PathBuf, Option<DateTime<Utc>>)> = Vec::new();
    let mut groups: Vec<DuplicateGroupWithMeta> = by_full
        .into_iter()
        .filter(|(_, files)| files.len() >= 2)
        .map(|((file_size, blake3_hex), mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            for f in &files {
                cache_batch.push((f.path.clone(), f.modified));
            }
            DuplicateGroupWithMeta {
                blake3_hex,
                file_size,
                files,
            }
        })
        .collect();

    cache_modified_batch(&cache_batch);

    groups.sort_unstable_by(|a, b| {
        let wasted_a = a.file_size.saturating_mul((a.files.len() - 1) as u64);
        let wasted_b = b.file_size.saturating_mul((b.files.len() - 1) as u64);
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
        assert_eq!(groups[0].entries.len(), 2);
        assert!(groups[0].entries.iter().all(|e| e.modified.is_some()));
        let names: Vec<String> = groups[0]
            .paths()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["dup_1.bin", "dup_2.bin"]);

        let recorded = stages.into_inner().unwrap();
        assert!(recorded.contains(&1));
        assert!(recorded.contains(&2));
        assert!(recorded.contains(&3));

        // Verify cached modified timestamps were captured during Stage 1.
        assert!(cached_modified_time(&dir.join("dup_1.bin")).is_some());
        assert!(cached_modified_time(&dir.join("dup_2.bin")).is_some());

        // Verify <= 8 KiB duplicates finish without Stage 3 re-read.
        let small_dir = temp_dir("small_single_pass");
        fs::write(small_dir.join("s1.bin"), vec![0x5Au8; 6000]).unwrap();
        fs::write(small_dir.join("s2.bin"), vec![0x5Au8; 6000]).unwrap();
        let small_stages = Mutex::new(Vec::new());
        let small_groups = find_duplicates_with_meta(
            std::slice::from_ref(&small_dir),
            1024,
            &cancel,
            |stage, _, _| {
                small_stages.lock().unwrap().push(stage);
            },
        )
        .unwrap();
        assert_eq!(small_groups.len(), 1);
        assert!(small_groups[0].files.iter().all(|f| f.modified.is_some()));
        assert!(!small_stages.into_inner().unwrap().contains(&3));

        let _ = fs::remove_dir_all(&small_dir);
        let _ = fs::remove_dir_all(&dir);
    }
}
