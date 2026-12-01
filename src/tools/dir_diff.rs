use crate::model::{DiffStatus, DirDiffItem};
use chrono::{DateTime, Utc};
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;

const MTIME_TOLERANCE_MS: i64 = 1000;

#[derive(Clone)]
struct SideMeta {
    full_path: PathBuf,
    is_dir: bool,
    size: u64,
    modified: Option<DateTime<Utc>>,
}

fn normalize_rel(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn collect_side(
    root: &Path,
    recursive: bool,
    cancel: &AtomicBool,
) -> Result<HashMap<String, SideMeta>, String> {
    if !root.exists() {
        return Err(format!("Directory does not exist: {}", root.display()));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: {}", root.display()));
    }

    let max_depth = if recursive { usize::MAX } else { 1 };
    let mut map = HashMap::new();

    for entry in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            return Err("Directory comparison cancelled".to_string());
        }
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = normalize_rel(rel);
        if rel_str.is_empty() {
            continue;
        }

        let is_dir = entry.file_type().is_dir();
        let meta = fs::symlink_metadata(path).ok();
        let size = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from);

        map.insert(
            rel_str,
            SideMeta {
                full_path: path.to_path_buf(),
                is_dir,
                size,
                modified,
            },
        );
    }

    Ok(map)
}

fn hash_file_blake3(path: &Path, cancel: &AtomicBool) -> Result<[u8; 32], String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Directory comparison cancelled".to_string());
        }
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn classify_diff_by_mtime(
    left_mod: Option<DateTime<Utc>>,
    right_mod: Option<DateTime<Utc>>,
) -> DiffStatus {
    match (left_mod, right_mod) {
        (Some(l), Some(r)) => {
            let delta_ms = (l - r).num_milliseconds();
            if delta_ms > MTIME_TOLERANCE_MS {
                DiffStatus::NewerLeft
            } else if delta_ms < -MTIME_TOLERANCE_MS {
                DiffStatus::NewerRight
            } else {
                DiffStatus::Different
            }
        }
        _ => DiffStatus::Different,
    }
}

/// Compares `left` and `right` directories and classifies differences.
pub fn compare_directories(
    left: &Path,
    right: &Path,
    recursive: bool,
    verify_hash: bool,
    cancel: &AtomicBool,
) -> Result<Vec<DirDiffItem>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Directory comparison cancelled".to_string());
    }

    let left_map = collect_side(left, recursive, cancel)?;
    let right_map = collect_side(right, recursive, cancel)?;

    let mut all_keys: BTreeSet<String> = BTreeSet::new();
    all_keys.extend(left_map.keys().cloned());
    all_keys.extend(right_map.keys().cloned());

    let mut items = Vec::with_capacity(all_keys.len());

    for rel in all_keys {
        if cancel.load(Ordering::Relaxed) {
            return Err("Directory comparison cancelled".to_string());
        }

        match (left_map.get(&rel), right_map.get(&rel)) {
            (Some(l), None) => items.push(DirDiffItem {
                relative_path: rel,
                status: DiffStatus::LeftOnly,
                is_dir: l.is_dir,
                left_size: (!l.is_dir).then_some(l.size),
                right_size: None,
                left_modified: l.modified,
                right_modified: None,
            }),
            (None, Some(r)) => items.push(DirDiffItem {
                relative_path: rel,
                status: DiffStatus::RightOnly,
                is_dir: r.is_dir,
                left_size: None,
                right_size: (!r.is_dir).then_some(r.size),
                left_modified: None,
                right_modified: r.modified,
            }),
            (Some(l), Some(r)) => {
                let status = if l.is_dir && r.is_dir {
                    DiffStatus::Same
                } else if l.is_dir != r.is_dir {
                    DiffStatus::Different
                } else if l.size != r.size {
                    classify_diff_by_mtime(l.modified, r.modified)
                } else if verify_hash {
                    let h_left = hash_file_blake3(&l.full_path, cancel)?;
                    let h_right = hash_file_blake3(&r.full_path, cancel)?;
                    if h_left == h_right {
                        DiffStatus::Same
                    } else {
                        classify_diff_by_mtime(l.modified, r.modified)
                    }
                } else {
                    match (l.modified, r.modified) {
                        (Some(lm), Some(rm)) => {
                            let delta_ms = (lm - rm).num_milliseconds();
                            if delta_ms.abs() <= MTIME_TOLERANCE_MS {
                                DiffStatus::Same
                            } else if delta_ms > MTIME_TOLERANCE_MS {
                                DiffStatus::NewerLeft
                            } else {
                                DiffStatus::NewerRight
                            }
                        }
                        _ => DiffStatus::Same,
                    }
                };

                items.push(DirDiffItem {
                    relative_path: rel,
                    status,
                    is_dir: l.is_dir && r.is_dir,
                    left_size: (!l.is_dir).then_some(l.size),
                    right_size: (!r.is_dir).then_some(r.size),
                    left_modified: l.modified,
                    right_modified: r.modified,
                });
            }
            (None, None) => {}
        }
    }

    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_diff_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dir_diff_classifies_all_statuses() {
        let root = temp_dir("statuses");
        let left = root.join("left");
        let right = root.join("right");
        fs::create_dir_all(left.join("nested")).unwrap();
        fs::create_dir_all(right.join("nested")).unwrap();

        let now = SystemTime::now();
        let older = now - Duration::from_secs(120);

        // Same
        fs::write(left.join("same.txt"), b"identical").unwrap();
        fs::write(right.join("same.txt"), b"identical").unwrap();

        // LeftOnly & RightOnly
        fs::write(left.join("only_l.txt"), b"L").unwrap();
        fs::write(right.join("only_r.txt"), b"R").unwrap();

        // NewerLeft
        fs::write(left.join("newer_l.txt"), b"new_left").unwrap();
        File::options()
            .write(true)
            .open(left.join("newer_l.txt"))
            .unwrap()
            .set_modified(now)
            .unwrap();
        fs::write(right.join("newer_l.txt"), b"old").unwrap();
        File::options()
            .write(true)
            .open(right.join("newer_l.txt"))
            .unwrap()
            .set_modified(older)
            .unwrap();

        // Different (same timestamp, same size, different content -> detected with verify_hash)
        fs::write(left.join("nested/diff.txt"), b"AAAA").unwrap();
        File::options()
            .write(true)
            .open(left.join("nested/diff.txt"))
            .unwrap()
            .set_modified(now)
            .unwrap();
        fs::write(right.join("nested/diff.txt"), b"BBBB").unwrap();
        File::options()
            .write(true)
            .open(right.join("nested/diff.txt"))
            .unwrap()
            .set_modified(now)
            .unwrap();

        let cancel = AtomicBool::new(false);
        let items = compare_directories(&left, &right, true, true, &cancel).unwrap();

        let by_rel: HashMap<String, DiffStatus> = items
            .into_iter()
            .map(|item| (item.relative_path, item.status))
            .collect();

        assert_eq!(by_rel.get("same.txt"), Some(&DiffStatus::Same));
        assert_eq!(by_rel.get("only_l.txt"), Some(&DiffStatus::LeftOnly));
        assert_eq!(by_rel.get("only_r.txt"), Some(&DiffStatus::RightOnly));
        assert_eq!(by_rel.get("newer_l.txt"), Some(&DiffStatus::NewerLeft));
        assert_eq!(by_rel.get("nested/diff.txt"), Some(&DiffStatus::Different));

        let _ = fs::remove_dir_all(&root);
    }
}
