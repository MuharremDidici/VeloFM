use crate::fs_core::watcher::paths_equal_ci;
use crate::model::{
    ConflictAction, FileHashes, RecycleItem, TransferJob, TransferKind, TransferState, UndoAction,
    WorkerEvent,
};
use crate::platform::windows_api;
use crate::tools::archive::{self, ExtractOptions, ExtractOverwritePolicy};
use crossbeam_channel::Sender;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const STREAM_BUF_SIZE: usize = 512 * 1024;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(80);
const MAX_COPY_ORIGIN_CACHE: usize = 64;

type CopyOriginEntry = (Vec<PathBuf>, Vec<(PathBuf, PathBuf)>);
static COPY_ORIGIN_CACHE: OnceLock<Mutex<VecDeque<CopyOriginEntry>>> = OnceLock::new();

pub(crate) fn remember_copy_origins(created_paths: &[PathBuf], pairs: Vec<(PathBuf, PathBuf)>) {
    if created_paths.is_empty() || pairs.is_empty() {
        return;
    }
    let cache = COPY_ORIGIN_CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    let mut guard = cache.lock().unwrap();
    guard.retain(|(paths, _)| paths != created_paths);
    if guard.len() >= MAX_COPY_ORIGIN_CACHE {
        guard.pop_front();
    }
    guard.push_back((created_paths.to_vec(), pairs));
}

fn lookup_copy_origins(created_paths: &[PathBuf]) -> Option<Vec<(PathBuf, PathBuf)>> {
    let cache = COPY_ORIGIN_CACHE.get()?;
    let guard = cache.lock().unwrap();
    guard
        .iter()
        .rev()
        .find(|(paths, _)| paths == created_paths)
        .map(|(_, pairs)| pairs.clone())
}

const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn emit_event(tx: &Sender<WorkerEvent>, ctx: &egui::Context, ev: WorkerEvent) {
    let _ = tx.send(ev);
    ctx.request_repaint();
}

/// Validates a single Windows filename (no separators, illegal chars, or reserved device names).
pub fn validate_single_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim().is_empty() {
        return Err("Name cannot be empty".to_string());
    }
    if name == "." || name == ".." {
        return Err("Invalid filename '.' or '..'".to_string());
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Windows filenames cannot end with a space or period".to_string());
    }
    for ch in name.chars() {
        if (ch as u32) < 0x20 || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        {
            return Err(format!("Filename contains invalid character '{ch}'"));
        }
    }
    let stem = name.split('.').next().unwrap_or(name);
    if RESERVED_WINDOWS_NAMES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return Err(format!("'{name}' is a reserved Windows device name"));
    }
    Ok(())
}

/// Creates a new folder under `parent` and returns `(created_path, UndoAction)`.
pub fn create_folder(parent: &Path, name: &str) -> Result<(PathBuf, UndoAction), String> {
    validate_single_name(name)?;
    let target = parent.join(name);
    if target.exists() {
        return Err(format!("'{}' already exists", target.display()));
    }
    fs::create_dir(&target).map_err(|e| format!("Failed to create folder: {e}"))?;
    Ok((target.clone(), UndoAction::CreateFolder { path: target }))
}

/// Creates a new empty file under `parent` and returns `(created_path, UndoAction)`.
pub fn create_file(parent: &Path, name: &str) -> Result<(PathBuf, UndoAction), String> {
    validate_single_name(name)?;
    let target = parent.join(name);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| format!("Failed to create file: {e}"))?;
    Ok((target.clone(), UndoAction::CreateFile { path: target }))
}

/// Renames a single file or folder in place and returns `(new_path, UndoAction)`.
pub fn rename_item(from: &Path, new_name: &str) -> Result<(PathBuf, UndoAction), String> {
    validate_single_name(new_name)?;
    let parent = from
        .parent()
        .ok_or_else(|| format!("Path has no parent directory: {}", from.display()))?;
    let to = parent.join(new_name);
    if from == to {
        return Ok((
            to.clone(),
            UndoAction::Rename {
                from: from.to_path_buf(),
                to,
            },
        ));
    }
    if to.exists() && !paths_equal_ci(from, &to) {
        return Err(format!("Destination '{}' already exists", to.display()));
    }
    fs::rename(from, &to).map_err(|e| format!("Failed to rename '{}': {e}", from.display()))?;
    Ok((
        to.clone(),
        UndoAction::Rename {
            from: from.to_path_buf(),
            to,
        },
    ))
}

/// Deletes `paths` either permanently or into the Windows Recycle Bin.
pub fn delete_items(paths: &[PathBuf], permanent: bool) -> Result<Option<UndoAction>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    if permanent {
        for p in paths {
            remove_path_recursive(p)?;
        }
        Ok(None)
    } else {
        windows_api::move_to_recycle_bin(paths)?;
        let items = paths
            .iter()
            .cloned()
            .map(|original_path| RecycleItem { original_path })
            .collect();
        Ok(Some(UndoAction::Trashed { items }))
    }
}

fn remove_path_recursive(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot inspect '{}': {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        if meta.is_dir() {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
    .map_err(|e| format!("Failed to remove '{}': {e}", path.display()))
}

/// Generates a non-colliding path such as `file (2).txt`, `file (3).txt`, etc.
pub fn unique_auto_name(dest: &Path) -> PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new(""));
    let is_dir = dest.is_dir();
    let file_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".to_string());

    let (stem, ext) = if is_dir {
        (file_name.as_str(), "")
    } else {
        match file_name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s, e),
            _ => (file_name.as_str(), ""),
        }
    };

    for idx in 2usize..100_000 {
        let candidate_name = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}_copy"))
}

fn count_tree_totals(paths: &[PathBuf]) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut items = 0usize;
    let mut stack: Vec<PathBuf> = paths.to_vec();

    while let Some(p) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            items += 1;
            continue;
        }
        if meta.is_dir() {
            items += 1;
            if let Ok(rd) = fs::read_dir(&p) {
                for entry in rd.flatten() {
                    stack.push(entry.path());
                }
            }
        } else {
            items += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }

    (bytes, items)
}

fn is_same_or_descendant(parent: &Path, candidate: &Path) -> bool {
    let p_norm = parent.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let c_norm = candidate
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    if c_norm == p_norm {
        return true;
    }
    let prefix = format!("{p_norm}\\");
    c_norm.starts_with(&prefix)
}

fn wait_if_paused_or_cancelled(
    job: &mut TransferJob,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Transfer cancelled".to_string());
    }
    if paused.load(Ordering::Relaxed) {
        job.state = TransferState::Paused;
        job.bytes_per_sec = 0.0;
        job.eta_seconds = None;
        emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });

        while paused.load(Ordering::Relaxed) {
            if cancel.load(Ordering::Relaxed) {
                return Err("Transfer cancelled".to_string());
            }
            thread::sleep(Duration::from_millis(50));
        }

        job.state = TransferState::Running;
        emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
    }
    Ok(())
}

fn update_speed_and_maybe_emit(
    job: &mut TransferJob,
    started_at: Instant,
    last_emit: &mut Instant,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
    force: bool,
) {
    let now = Instant::now();
    if !force && now.duration_since(*last_emit) < PROGRESS_EMIT_INTERVAL {
        return;
    }
    let elapsed = now.duration_since(started_at).as_secs_f64().max(0.001);
    job.bytes_per_sec = job.bytes_done as f64 / elapsed;
    job.eta_seconds = if job.bytes_total > 0 && job.bytes_done >= job.bytes_total {
        Some(0)
    } else if job.bytes_per_sec > 1.0 && job.bytes_total > job.bytes_done {
        Some(((job.bytes_total - job.bytes_done) as f64 / job.bytes_per_sec).ceil() as u64)
    } else {
        None
    };
    *last_emit = now;
    emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
}

#[allow(clippy::too_many_arguments)]
fn stream_copy_file(
    src: &Path,
    dest: &Path,
    buf: &mut [u8],
    job: &mut TransferJob,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
    started_at: Instant,
    last_emit: &mut Instant,
) -> Result<(), String> {
    if paths_equal_ci(src, dest) {
        return Err("Cannot overwrite a file with itself".to_string());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;
    }

    let mut reader =
        File::open(src).map_err(|e| format!("Failed to open '{}': {e}", src.display()))?;
    let mut writer = File::create(dest)
        .map_err(|e| format!("Failed to create '{}': {e}", dest.display()))?;

    loop {
        if let Err(e) = wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx) {
            drop(writer);
            let _ = fs::remove_file(dest);
            return Err(e);
        }

        let n = reader
            .read(buf)
            .map_err(|e| format!("Read error on '{}': {e}", src.display()))?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Write error on '{}': {e}", dest.display()))?;

        job.bytes_done = job.bytes_done.saturating_add(n as u64);
        update_speed_and_maybe_emit(job, started_at, last_emit, tx, ctx, false);
    }

    writer
        .flush()
        .map_err(|e| format!("Flush error on '{}': {e}", dest.display()))?;
    if let Ok(meta) = fs::metadata(src) {
        if let Ok(mtime) = meta.modified() {
            let _ = writer.set_modified(mtime);
        }
    }
    Ok(())
}

/// Executes a background transfer job (copy, move, delete, extract) with conflict callback support.
pub fn execute_transfer(
    job: &mut TransferJob,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
    mut resolve_conflict: impl FnMut(&Path, &Path) -> ConflictAction,
) -> Result<Option<UndoAction>, String> {
    let started_at = Instant::now();
    let mut last_emit = Instant::now();

    match job.kind {
        TransferKind::Extract => {
            job.state = TransferState::Running;
            let mut total_bytes = 0u64;
            let mut total_items = 0usize;
            for src in &job.sources {
                if let Ok((bytes, items)) = archive::total_uncompressed_bytes(src, None) {
                    total_bytes = total_bytes.saturating_add(bytes);
                    total_items = total_items.saturating_add(items);
                }
            }
            job.bytes_total = total_bytes;
            job.items_total = total_items.max(job.sources.len());
            job.bytes_done = 0;
            job.items_done = 0;
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });

            let dest_dir = job.destination.clone();
            let mut any_extracted_files = 0usize;
            for src in job.sources.clone() {
                wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx)?;
                job.current_item = src
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();

                let opts = ExtractOptions {
                    selected: None,
                    overwrite: ExtractOverwritePolicy::Overwrite,
                    cancel: Some(cancel),
                };
                let extracted = archive::extract_zip_with_options(
                    &src,
                    &dest_dir,
                    &opts,
                    |entry_name, delta| {
                        job.current_item = entry_name.to_string();
                        job.bytes_done = job.bytes_done.saturating_add(delta);
                        let now = Instant::now();
                        if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL {
                            let elapsed = now.duration_since(started_at).as_secs_f64().max(0.001);
                            job.bytes_per_sec = job.bytes_done as f64 / elapsed;
                            job.eta_seconds = if job.bytes_total > 0 && job.bytes_done >= job.bytes_total {
                                Some(0)
                            } else if job.bytes_per_sec > 1.0 && job.bytes_total > job.bytes_done {
                                Some(((job.bytes_total - job.bytes_done) as f64 / job.bytes_per_sec).ceil() as u64)
                            } else {
                                None
                            };
                            last_emit = now;
                            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
                        }
                    },
                )?;
                any_extracted_files = any_extracted_files.saturating_add(extracted);
                job.items_done = any_extracted_files.min(job.items_total);
                update_speed_and_maybe_emit(job, started_at, &mut last_emit, tx, ctx, true);
            }
            job.items_done = job.items_total;
            job.bytes_done = job.bytes_done.max(job.bytes_total);
            job.state = TransferState::Completed;
            job.eta_seconds = Some(0);
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
            return Ok(None);
        }
        TransferKind::Delete => {
            job.state = TransferState::Running;
            let (total_bytes, total_items) = count_tree_totals(&job.sources);
            job.bytes_total = total_bytes;
            job.items_total = total_items.max(job.sources.len());
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
            wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx)?;
            let undo = delete_items(&job.sources, false)?;
            job.items_done = job.items_total;
            job.bytes_done = job.bytes_total;
            job.state = TransferState::Completed;
            job.eta_seconds = Some(0);
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
            return Ok(undo);
        }
        TransferKind::Copy | TransferKind::Move => {}
    }

    let is_move = job.kind == TransferKind::Move;
    let mut created_paths: Vec<PathBuf> = Vec::new();
    let mut copy_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut move_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut remaining_sources: Vec<PathBuf> = Vec::new();

    job.bytes_done = 0;
    job.items_done = 0;
    job.state = TransferState::Running;

    // Fast-path O(1) same-volume Move before walking directory trees for byte totals.
    if is_move {
        for src in job.sources.clone() {
            wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx)?;
            let Some(file_name) = src.file_name() else {
                continue;
            };
            let target = job.destination.join(file_name);
            if paths_equal_ci(&src, &target) {
                job.items_done += 1;
                continue;
            }
            if is_same_or_descendant(&src, &job.destination) {
                job.state = TransferState::Failed;
                emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
                return Err(format!(
                    "Cannot copy or move '{}' into itself",
                    src.display()
                ));
            }
            if !target.exists() {
                job.current_item = file_name.to_string_lossy().into_owned();
                if fs::rename(&src, &target).is_ok() {
                    job.items_done += 1;
                    move_pairs.push((src, target));
                    continue;
                }
            }
            remaining_sources.push(src);
        }
        if remaining_sources.is_empty() {
            job.items_total = job.items_done;
            job.state = TransferState::Completed;
            job.eta_seconds = Some(0);
            update_speed_and_maybe_emit(job, started_at, &mut last_emit, tx, ctx, true);
            return Ok(if move_pairs.is_empty() {
                None
            } else {
                Some(UndoAction::Move { pairs: move_pairs })
            });
        }
    } else {
        remaining_sources = job.sources.clone();
    }

    let source_totals: Vec<(u64, usize)> = remaining_sources
        .iter()
        .map(|s| count_tree_totals(std::slice::from_ref(s)))
        .collect();
    let total_bytes: u64 = source_totals
        .iter()
        .fold(0u64, |acc, &(b, _)| acc.saturating_add(b));
    let total_items: usize = source_totals
        .iter()
        .fold(job.items_done, |acc, &(_, i)| acc.saturating_add(i));

    job.bytes_total = total_bytes;
    job.items_total = total_items;
    emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });

    let mut copy_buf = vec![0u8; STREAM_BUF_SIZE];

    for (src_idx, src) in remaining_sources.into_iter().enumerate() {
        wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx)?;

        let Some(file_name) = src.file_name() else {
            continue;
        };
        let mut target = job.destination.join(file_name);

        if paths_equal_ci(&src, &target) {
            if is_move {
                job.items_done += 1;
                continue;
            } else {
                target = unique_auto_name(&target);
            }
        }

        if is_same_or_descendant(&src, &job.destination) {
            job.state = TransferState::Failed;
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
            return Err(format!(
                "Cannot copy or move '{}' into itself",
                src.display()
            ));
        }

        if is_move && !target.exists() {
            job.current_item = file_name.to_string_lossy().into_owned();
            if fs::rename(&src, &target).is_ok() {
                let (item_bytes, item_count) = source_totals[src_idx];
                job.bytes_done = job.bytes_done.saturating_add(item_bytes);
                job.items_done += item_count.max(1);
                move_pairs.push((src, target));
                update_speed_and_maybe_emit(job, started_at, &mut last_emit, tx, ctx, true);
                continue;
            }
        }

        if !src.is_dir() && target.exists() {
            job.state = TransferState::WaitingConflict;
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
            let action = resolve_conflict(&src, &target);
            job.state = TransferState::Running;
            emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });

            match action {
                ConflictAction::Skip => {
                    job.items_done += 1;
                    update_speed_and_maybe_emit(job, started_at, &mut last_emit, tx, ctx, true);
                    continue;
                }
                ConflictAction::RenameAuto => {
                    target = unique_auto_name(&target);
                }
                ConflictAction::Overwrite => {}
                ConflictAction::Cancel => {
                    job.state = TransferState::Cancelled;
                    emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
                    return Err("Transfer cancelled".to_string());
                }
            }
        }

        transfer_entry_recursive(
            &src,
            &target,
            is_move,
            &mut copy_buf,
            job,
            cancel,
            paused,
            tx,
            ctx,
            started_at,
            &mut last_emit,
            &mut resolve_conflict,
        )?;

        if is_move {
            move_pairs.push((src, target));
        } else {
            copy_pairs.push((src, target.clone()));
            created_paths.push(target);
        }
    }

    job.state = TransferState::Completed;
    job.eta_seconds = Some(0);
    update_speed_and_maybe_emit(job, started_at, &mut last_emit, tx, ctx, true);

    let undo = if is_move {
        if move_pairs.is_empty() {
            None
        } else {
            Some(UndoAction::Move { pairs: move_pairs })
        }
    } else if created_paths.is_empty() {
        None
    } else {
        remember_copy_origins(&created_paths, copy_pairs);
        Some(UndoAction::Copy { created_paths })
    };

    Ok(undo)
}

#[allow(clippy::too_many_arguments)]
fn transfer_entry_recursive(
    src: &Path,
    dest: &Path,
    is_move: bool,
    copy_buf: &mut [u8],
    job: &mut TransferJob,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
    started_at: Instant,
    last_emit: &mut Instant,
    resolve_conflict: &mut impl FnMut(&Path, &Path) -> ConflictAction,
) -> Result<(), String> {
    wait_if_paused_or_cancelled(job, cancel, paused, tx, ctx)?;

    let meta = fs::symlink_metadata(src)
        .map_err(|e| format!("Cannot inspect '{}': {e}", src.display()))?;
    job.current_item = src
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| src.display().to_string());

    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create dir '{}': {e}", dest.display()))?;
        job.items_done += 1;
        update_speed_and_maybe_emit(job, started_at, last_emit, tx, ctx, false);

        let entries: Vec<PathBuf> = fs::read_dir(src)
            .map_err(|e| format!("Failed to read dir '{}': {e}", src.display()))?
            .flatten()
            .map(|e| e.path())
            .collect();

        for child_src in entries {
            let Some(child_name) = child_src.file_name() else {
                continue;
            };
            let mut child_dest = dest.join(child_name);

            if !child_src.is_dir() && child_dest.exists() {
                job.state = TransferState::WaitingConflict;
                emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
                let action = resolve_conflict(&child_src, &child_dest);
                job.state = TransferState::Running;
                emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });

                match action {
                    ConflictAction::Skip => {
                        job.items_done += 1;
                        continue;
                    }
                    ConflictAction::RenameAuto => {
                        child_dest = unique_auto_name(&child_dest);
                    }
                    ConflictAction::Overwrite => {}
                    ConflictAction::Cancel => {
                        job.state = TransferState::Cancelled;
                        emit_event(tx, ctx, WorkerEvent::TransferProgress { job: job.clone() });
                        return Err("Transfer cancelled".to_string());
                    }
                }
            }

            transfer_entry_recursive(
                &child_src,
                &child_dest,
                is_move,
                copy_buf,
                job,
                cancel,
                paused,
                tx,
                ctx,
                started_at,
                last_emit,
                resolve_conflict,
            )?;
        }

        if is_move {
            // Remove directory only if emptied (if files were skipped, leave remaining intact).
            let _ = fs::remove_dir(src);
        }
        return Ok(());
    }

    // Single file (or symlink fallback copy)
    if is_move && !dest.exists() && fs::rename(src, dest).is_ok() {
        job.bytes_done = job.bytes_done.saturating_add(meta.len());
        job.items_done += 1;
        update_speed_and_maybe_emit(job, started_at, last_emit, tx, ctx, false);
        return Ok(());
    }

    stream_copy_file(
        src,
        dest,
        copy_buf,
        job,
        cancel,
        paused,
        tx,
        ctx,
        started_at,
        last_emit,
    )?;

    if is_move {
        fs::remove_file(src)
            .map_err(|e| format!("Failed to remove source '{}': {e}", src.display()))?;
    }
    job.items_done += 1;
    update_speed_and_maybe_emit(job, started_at, last_emit, tx, ctx, false);
    Ok(())
}

fn move_path_safe(from: &Path, to: &Path) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Cross-volume fallback
    if from.is_dir() {
        copy_dir_simple(from, to)?;
        fs::remove_dir_all(from)
            .map_err(|e| format!("Failed to remove '{}': {e}", from.display()))?;
    } else {
        fs::copy(from, to).map_err(|e| {
            format!(
                "Failed to copy '{}' -> '{}': {e}",
                from.display(),
                to.display()
            )
        })?;
        fs::remove_file(from)
            .map_err(|e| format!("Failed to remove '{}': {e}", from.display()))?;
    }
    Ok(())
}

fn copy_dir_simple(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Failed to create '{}': {e}", dest.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("Failed to read '{}': {e}", src.display()))?;
    for entry in rd.flatten() {
        let p = entry.path();
        let target = dest.join(entry.file_name());
        if p.is_dir() {
            copy_dir_simple(&p, &target)?;
        } else {
            fs::copy(&p, &target)
                .map_err(|e| format!("Failed to copy '{}': {e}", p.display()))?;
        }
    }
    Ok(())
}

/// Reverses a previously recorded `UndoAction`.
pub fn undo_action(action: &UndoAction) -> Result<Option<UndoAction>, String> {
    match action {
        UndoAction::Rename { from, to } => {
            if !to.exists() {
                return Err(format!("Cannot undo rename: '{}' not found", to.display()));
            }
            if from.exists() && !paths_equal_ci(from, to) {
                return Err(format!(
                    "Cannot undo rename: '{}' already exists",
                    from.display()
                ));
            }
            fs::rename(to, from).map_err(|e| format!("Undo rename failed: {e}"))?;
            Ok(Some(action.clone()))
        }
        UndoAction::BatchRename { pairs } => {
            let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
            for (idx, (orig, curr)) in pairs.iter().enumerate() {
                if orig == curr || !curr.exists() {
                    continue;
                }
                let parent = curr.parent().unwrap_or_else(|| Path::new(""));
                let tmp = parent.join(format!(
                    ".velofm_undo_tmp_{}_{idx}",
                    std::process::id()
                ));
                fs::rename(curr, &tmp).map_err(|e| format!("Undo batch rename failed: {e}"))?;
                staged.push((tmp, orig.clone()));
            }
            for (tmp, orig) in staged {
                fs::rename(&tmp, &orig).map_err(|e| format!("Undo batch rename failed: {e}"))?;
            }
            Ok(Some(action.clone()))
        }
        UndoAction::CreateFolder { path } => {
            if path.exists() {
                fs::remove_dir(path)
                    .map_err(|e| format!("Cannot undo folder creation (folder may not be empty): {e}"))?;
            }
            Ok(Some(action.clone()))
        }
        UndoAction::CreateFile { path } => {
            if path.exists() {
                fs::remove_file(path)
                    .map_err(|e| format!("Cannot undo file creation: {e}"))?;
            }
            Ok(Some(action.clone()))
        }
        UndoAction::Move { pairs } => {
            for (orig_src, moved_dest) in pairs.iter().rev() {
                if moved_dest.exists() {
                    move_path_safe(moved_dest, orig_src)?;
                }
            }
            Ok(Some(action.clone()))
        }
        UndoAction::Copy { created_paths } => {
            for p in created_paths {
                if p.exists() {
                    remove_path_recursive(p)?;
                }
            }
            Ok(Some(action.clone()))
        }
        UndoAction::Trashed { items } => {
            let paths: Vec<PathBuf> = items.iter().map(|i| i.original_path.clone()).collect();
            windows_api::restore_recycle_items(&paths)?;
            Ok(Some(action.clone()))
        }
    }
}

/// Re-applies a previously undone `UndoAction`.
pub fn redo_action(action: &UndoAction) -> Result<Option<UndoAction>, String> {
    match action {
        UndoAction::Rename { from, to } => {
            if !from.exists() {
                return Err(format!("Cannot redo rename: '{}' not found", from.display()));
            }
            if to.exists() && !paths_equal_ci(from, to) {
                return Err(format!(
                    "Cannot redo rename: '{}' already exists",
                    to.display()
                ));
            }
            fs::rename(from, to).map_err(|e| format!("Redo rename failed: {e}"))?;
            Ok(Some(action.clone()))
        }
        UndoAction::BatchRename { pairs } => {
            let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
            for (idx, (orig, target)) in pairs.iter().enumerate() {
                if orig == target || !orig.exists() {
                    continue;
                }
                let parent = orig.parent().unwrap_or_else(|| Path::new(""));
                let tmp = parent.join(format!(
                    ".velofm_redo_tmp_{}_{idx}",
                    std::process::id()
                ));
                fs::rename(orig, &tmp).map_err(|e| format!("Redo batch rename failed: {e}"))?;
                staged.push((tmp, target.clone()));
            }
            for (tmp, target) in staged {
                fs::rename(&tmp, &target).map_err(|e| format!("Redo batch rename failed: {e}"))?;
            }
            Ok(Some(action.clone()))
        }
        UndoAction::CreateFolder { path } => {
            fs::create_dir_all(path).map_err(|e| format!("Redo create folder failed: {e}"))?;
            Ok(Some(action.clone()))
        }
        UndoAction::CreateFile { path } => {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| format!("Redo create file failed: {e}"))?;
            Ok(Some(action.clone()))
        }
        UndoAction::Move { pairs } => {
            for (orig_src, dest) in pairs {
                if orig_src.exists() {
                    move_path_safe(orig_src, dest)?;
                }
            }
            Ok(Some(action.clone()))
        }
        UndoAction::Copy { created_paths } => {
            let Some(pairs) = lookup_copy_origins(created_paths) else {
                return Err(
                    "Redo Copy is not supported because source paths are no longer cached"
                        .to_string(),
                );
            };
            for (src, dest) in pairs {
                if !src.exists() {
                    return Err(format!(
                        "Cannot redo copy: source '{}' no longer exists",
                        src.display()
                    ));
                }
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create parent dir: {e}"))?;
                }
                if src.is_dir() {
                    copy_dir_simple(&src, &dest)?;
                } else {
                    fs::copy(&src, &dest).map_err(|e| {
                        format!(
                            "Redo copy '{}' -> '{}' failed: {e}",
                            src.display(),
                            dest.display()
                        )
                    })?;
                }
            }
            Ok(Some(action.clone()))
        }
        UndoAction::Trashed { items } => {
            let paths: Vec<PathBuf> = items.iter().map(|i| i.original_path.clone()).collect();
            windows_api::move_to_recycle_bin(&paths)?;
            Ok(Some(action.clone()))
        }
    }
}

/// Computes CRC32, SHA-256, and BLAKE3 checksums for a single file in a single streaming pass.
pub fn compute_file_hashes(path: &Path) -> Result<FileHashes, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open '{}': {e}", path.display()))?;

    let mut crc = crc32fast::Hasher::new();
    let mut sha = Sha256::new();
    let mut blake = blake3::Hasher::new();

    let mut buf = vec![0u8; STREAM_BUF_SIZE];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        crc.update(chunk);
        sha.update(chunk);
        blake.update(chunk);
    }

    let crc32 = format!("{:08x}", crc.finalize());
    let sha256_bytes = sha.finalize();
    let mut sha256 = String::with_capacity(64);
    for byte in sha256_bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut sha256, "{byte:02x}");
    }
    let blake3 = blake.finalize().to_hex().to_string();

    Ok(FileHashes {
        path: path.to_path_buf(),
        crc32,
        sha256,
        blake3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::unbounded;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_ops_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn validates_illegal_and_reserved_windows_names() {
        assert!(validate_single_name("report_2026.pdf").is_ok());
        assert!(validate_single_name("").is_err());
        assert!(validate_single_name("..").is_err());
        assert!(validate_single_name("bad:name.txt").is_err());
        assert!(validate_single_name("a/b").is_err());
        assert!(validate_single_name("CON").is_err());
        assert!(validate_single_name("nul.txt").is_err());
        assert!(validate_single_name("trailing.").is_err());
    }

    #[test]
    fn create_rename_undo_redo_roundtrip() {
        let dir = make_temp_dir("crud");
        let (folder, undo_folder) = create_folder(&dir, "docs").expect("create folder");
        assert!(folder.is_dir());

        let (file, undo_file) = create_file(&folder, "notes.txt").expect("create file");
        assert!(file.is_file());

        let (renamed, undo_rename) = rename_item(&file, "readme.txt").expect("rename");
        assert!(!file.exists());
        assert!(renamed.is_file());

        // Undo rename
        let redo_ren = undo_action(&undo_rename).expect("undo rename").unwrap();
        assert!(file.is_file());
        assert!(!renamed.exists());

        // Redo rename
        let _ = redo_action(&redo_ren).expect("redo rename").unwrap();
        assert!(renamed.is_file());

        // Undo file back to clean state
        fs::remove_file(&renamed).unwrap();
        let redo_fol = undo_action(&undo_folder).expect("undo folder").unwrap();
        assert!(!folder.exists());
        let _ = redo_action(&redo_fol).expect("redo folder").unwrap();
        assert!(folder.is_dir());

        // Undo file create directly
        let (f2, _) = create_file(&folder, "temp.txt").unwrap();
        let _ = f2;
        let _ = undo_file;

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_move_and_conflict_resolution_work() {
        let dir = make_temp_dir("transfer");
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let src_file = src_dir.join("data.bin");
        fs::write(&src_file, b"new-content-12345").unwrap();
        let existing_dst = dst_dir.join("data.bin");
        fs::write(&existing_dst, b"old").unwrap();

        let (tx, _rx) = unbounded();
        let ctx = egui::Context::default();
        let cancel = AtomicBool::new(false);
        let paused = AtomicBool::new(false);

        // Copy with RenameAuto conflict resolution
        let mut copy_job = TransferJob {
            id: 1,
            kind: TransferKind::Copy,
            sources: vec![src_file.clone()],
            destination: dst_dir.clone(),
            state: TransferState::Queued,
            bytes_done: 0,
            bytes_total: 0,
            items_done: 0,
            items_total: 0,
            current_item: String::new(),
            bytes_per_sec: 0.0,
            eta_seconds: None,
        };
        let undo_copy = execute_transfer(&mut copy_job, &cancel, &paused, &tx, &ctx, |_, _| {
            ConflictAction::RenameAuto
        })
        .expect("copy transfer")
        .expect("undo copy");

        assert_eq!(copy_job.state, TransferState::Completed);
        assert_eq!(fs::read(&existing_dst).unwrap(), b"old");
        let auto_renamed = dst_dir.join("data (2).bin");
        assert_eq!(fs::read(&auto_renamed).unwrap(), b"new-content-12345");

        // Undo copy deletes the created copy while leaving original untouched
        let redo_cp = undo_action(&undo_copy).expect("undo copy").unwrap();
        assert!(!auto_renamed.exists());
        assert!(src_file.exists());

        // Redo copy restores the copied file using the cached origin pair
        redo_action(&redo_cp).expect("redo copy");
        assert_eq!(fs::read(&auto_renamed).unwrap(), b"new-content-12345");

        // Move with Overwrite conflict resolution, then Undo + Redo Move
        let mut move_job = TransferJob {
            id: 2,
            kind: TransferKind::Move,
            sources: vec![src_file.clone()],
            destination: dst_dir.clone(),
            state: TransferState::Queued,
            bytes_done: 0,
            bytes_total: 0,
            items_done: 0,
            items_total: 0,
            current_item: String::new(),
            bytes_per_sec: 0.0,
            eta_seconds: None,
        };
        let undo_move = execute_transfer(&mut move_job, &cancel, &paused, &tx, &ctx, |_, _| {
            ConflictAction::Overwrite
        })
        .expect("move transfer")
        .expect("undo move");

        assert!(!src_file.exists());
        assert_eq!(fs::read(&existing_dst).unwrap(), b"new-content-12345");

        let redo_mv = undo_action(&undo_move).expect("undo move").unwrap();
        assert!(src_file.exists());
        assert!(!existing_dst.exists());

        redo_action(&redo_mv).expect("redo move");
        assert!(!src_file.exists());
        assert!(existing_dst.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compute_file_hashes_matches_known_vectors() {
        let dir = make_temp_dir("hashes");
        let file = dir.join("abc.txt");
        fs::write(&file, b"abc").unwrap();

        let h = compute_file_hashes(&file).expect("hashes");
        assert_eq!(h.crc32, "352441c2");
        assert_eq!(
            h.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            h.blake3,
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn case_only_rename_and_undo_redo_succeeds() {
        let dir = make_temp_dir("case_rename");
        let lower = dir.join("readme.md");
        fs::write(&lower, b"hello case").unwrap();

        let (upper, undo) = rename_item(&lower, "Readme.md").expect("case-only rename");
        assert_eq!(
            upper.file_name().unwrap().to_string_lossy(),
            "Readme.md"
        );
        assert_eq!(fs::read(&upper).unwrap(), b"hello case");

        let redo = undo_action(&undo).expect("undo case rename").unwrap();
        let entries_after_undo: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(entries_after_undo, vec!["readme.md".to_string()]);

        redo_action(&redo).expect("redo case rename");
        let entries_after_redo: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(entries_after_redo, vec!["Readme.md".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_directory_copy_auto_renames_without_data_loss() {
        let dir = make_temp_dir("same_dir_copy");
        let src_file = dir.join("report.txt");
        fs::write(&src_file, b"important-data-preserved").unwrap();

        let (tx, _rx) = unbounded();
        let ctx = egui::Context::default();
        let cancel = AtomicBool::new(false);
        let paused = AtomicBool::new(false);

        let mut copy_job = TransferJob {
            id: 99,
            kind: TransferKind::Copy,
            sources: vec![src_file.clone()],
            destination: dir.clone(),
            state: TransferState::Queued,
            bytes_done: 0,
            bytes_total: 0,
            items_done: 0,
            items_total: 0,
            current_item: String::new(),
            bytes_per_sec: 0.0,
            eta_seconds: None,
        };
        execute_transfer(&mut copy_job, &cancel, &paused, &tx, &ctx, |_, _| {
            ConflictAction::Overwrite
        })
        .expect("same-dir copy should succeed");

        assert_eq!(copy_job.state, TransferState::Completed);
        assert_eq!(fs::read(&src_file).unwrap(), b"important-data-preserved");
        let copy_dst = dir.join("report (2).txt");
        assert_eq!(fs::read(&copy_dst).unwrap(), b"important-data-preserved");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_undo_redo_succeeds_via_remember_copy_origins() {
        let dir = make_temp_dir("dup_undo_redo");
        let src = dir.join("note.txt");
        let dup = dir.join("note (2).txt");
        fs::write(&src, b"dup-payload").unwrap();
        fs::copy(&src, &dup).unwrap();

        let created = vec![dup.clone()];
        remember_copy_origins(&created, vec![(src.clone(), dup.clone())]);

        let undo = UndoAction::Copy {
            created_paths: created,
        };
        let redo = undo_action(&undo)
            .expect("undo duplicate")
            .expect("redo action produced");
        assert!(!dup.exists());
        assert!(src.exists());

        redo_action(&redo).expect("redo duplicate must succeed");
        assert!(dup.is_file());
        assert_eq!(fs::read(&dup).unwrap(), b"dup-payload");

        let _ = fs::remove_dir_all(&dir);
    }
}
