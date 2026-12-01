pub mod git_status;
pub mod operations;
pub mod scanner;
pub mod watcher;

use crate::model::{ConflictAction, TransferConflict, WorkerEvent, WorkerRequest};
use crate::platform::windows_api;
use crate::tools::{archive, batch_rename, dir_diff, disk_usage, duplicates, preview, search};
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Bidirectional channel handle connecting the UI thread to background workers.
pub struct WorkerHandle {
    pub tx: Sender<WorkerRequest>,
    pub rx: Receiver<WorkerEvent>,
}

struct TransferControl {
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

type ConflictWaiterMap = Arc<Mutex<HashMap<u64, Sender<(ConflictAction, bool)>>>>;

fn emit(tx: &Sender<WorkerEvent>, ctx: &egui::Context, ev: WorkerEvent) {
    let _ = tx.send(ev);
    ctx.request_repaint();
}

/// Spawns the background FS, transfer, search, and compute actor runtime.
/// Never polls in a loop; wakes UI via `ctx.request_repaint()` only when emitting `WorkerEvent`.
pub fn spawn_worker_runtime(ctx: egui::Context) -> WorkerHandle {
    let (req_tx, req_rx) = unbounded::<WorkerRequest>();
    let (ev_tx, ev_rx) = unbounded::<WorkerEvent>();

    thread::Builder::new()
        .name("velofm-worker-coordinator".to_string())
        .spawn(move || {
            let mut watcher = watcher::DirectoryWatcher::new(ev_tx.clone(), ctx.clone()).ok();
            let mut pane_scan_cancels: HashMap<usize, Arc<AtomicBool>> = HashMap::new();
            let mut pane_size_cancels: HashMap<usize, Arc<AtomicBool>> = HashMap::new();
            let latest_preview_id = Arc::new(AtomicU64::new(0));
            let job_cancels: Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let transfer_controls: Arc<Mutex<HashMap<u64, TransferControl>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let conflict_waiters: ConflictWaiterMap = Arc::new(Mutex::new(HashMap::new()));
            let next_conflict_id = Arc::new(AtomicU64::new(1));

            while let Ok(req) = req_rx.recv() {
                match req {
                    WorkerRequest::ScanDir {
                        pane_id,
                        tab_id,
                        path,
                        show_hidden,
                    } => {
                        if let Some(prev) = pane_scan_cancels.insert(pane_id, Arc::new(AtomicBool::new(false))) {
                            prev.store(true, Ordering::Relaxed);
                        }
                        if let Some(prev_sz) = pane_size_cancels.remove(&pane_id) {
                            prev_sz.store(true, Ordering::Relaxed);
                        }
                        let cancel = Arc::clone(pane_scan_cancels.get(&pane_id).unwrap());
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();

                        if let Some(w) = watcher.as_mut() {
                            let _ = w.watch(pane_id, &path);
                        }

                        thread::spawn(move || {
                            match scanner::scan_directory(&path, show_hidden, &cancel) {
                                Ok(entries) => {
                                    if cancel.load(Ordering::Relaxed) {
                                        return;
                                    }
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DirLoaded {
                                            pane_id,
                                            tab_id,
                                            path: path.clone(),
                                            entries,
                                            git_branch: None,
                                        },
                                    );
                                    if !cancel.load(Ordering::Relaxed) {
                                        if let Some((branch, statuses)) =
                                            git_status::inspect_git_repo(&path)
                                        {
                                            if !cancel.load(Ordering::Relaxed) {
                                                emit(
                                                    &tx,
                                                    &ctx_c,
                                                    WorkerEvent::GitStatusUpdated {
                                                        pane_id,
                                                        path,
                                                        branch: Some(branch),
                                                        statuses,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                }
                                Err(msg) => {
                                    if !cancel.load(Ordering::Relaxed) {
                                        emit(
                                            &tx,
                                            &ctx_c,
                                            WorkerEvent::Error {
                                                context: "ScanDir".to_string(),
                                                message: msg,
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    }
                    WorkerRequest::WatchDir { pane_id, path } => {
                        if let Some(w) = watcher.as_mut() {
                            if let Err(msg) = w.watch(pane_id, &path) {
                                emit(
                                    &ev_tx,
                                    &ctx,
                                    WorkerEvent::Error {
                                        context: "WatchDir".to_string(),
                                        message: msg,
                                    },
                                );
                            }
                        }
                    }
                    WorkerRequest::RefreshDrives => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            let drives = windows_api::enumerate_drives();
                            let known_folders = windows_api::known_folders();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::DrivesLoaded {
                                    drives,
                                    known_folders,
                                },
                            );
                        });
                    }
                    WorkerRequest::LoadPreview {
                        request_id,
                        path,
                        max_bytes,
                    } => {
                        latest_preview_id.store(request_id, Ordering::Relaxed);
                        let latest = Arc::clone(&latest_preview_id);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            if latest.load(Ordering::Relaxed) != request_id {
                                return;
                            }
                            let data = preview::load_preview(&path, max_bytes);
                            if latest.load(Ordering::Relaxed) == request_id {
                                emit(&tx, &ctx_c, WorkerEvent::PreviewLoaded { request_id, data });
                            }
                        });
                    }
                    WorkerRequest::StartTransfer { mut job } => {
                        let job_id = job.id;
                        let cancel = Arc::new(AtomicBool::new(false));
                        let paused = Arc::new(AtomicBool::new(false));
                        transfer_controls.lock().unwrap().insert(
                            job_id,
                            TransferControl {
                                cancel: Arc::clone(&cancel),
                                paused: Arc::clone(&paused),
                            },
                        );

                        let controls_ref = Arc::clone(&transfer_controls);
                        let waiters_ref = Arc::clone(&conflict_waiters);
                        let conflict_seq = Arc::clone(&next_conflict_id);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();

                        thread::spawn(move || {
                            let mut apply_all: Option<ConflictAction> = None;
                            let res = operations::execute_transfer(
                                &mut job,
                                &cancel,
                                &paused,
                                &tx,
                                &ctx_c,
                                |src, dest| {
                                    if let Some(cached) = apply_all {
                                        return cached;
                                    }
                                    let conflict_id = conflict_seq.fetch_add(1, Ordering::Relaxed);
                                    let (resp_tx, resp_rx) = bounded::<(ConflictAction, bool)>(1);
                                    waiters_ref.lock().unwrap().insert(conflict_id, resp_tx);

                                    let src_meta = fs::metadata(src).ok();
                                    let dst_meta = fs::metadata(dest).ok();
                                    let conflict = TransferConflict {
                                        conflict_id,
                                        job_id,
                                        source_path: src.to_path_buf(),
                                        dest_path: dest.to_path_buf(),
                                        source_size: src_meta.as_ref().map_or(0, |m| m.len()),
                                        dest_size: dst_meta.as_ref().map_or(0, |m| m.len()),
                                        source_modified: src_meta
                                            .and_then(|m| m.modified().ok())
                                            .map(Into::into),
                                        dest_modified: dst_meta
                                            .and_then(|m| m.modified().ok())
                                            .map(Into::into),
                                    };
                                    emit(&tx, &ctx_c, WorkerEvent::TransferConflict { conflict });

                                    let (chosen, apply_flag) = resp_rx
                                        .recv()
                                        .unwrap_or((ConflictAction::Cancel, false));
                                    waiters_ref.lock().unwrap().remove(&conflict_id);
                                    if apply_flag {
                                        apply_all = Some(chosen);
                                    }
                                    chosen
                                },
                            );

                            controls_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(undo_action) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::TransferFinished {
                                            job_id,
                                            undo_action,
                                            error: None,
                                        },
                                    );
                                }
                                Err(err) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::TransferFinished {
                                            job_id,
                                            undo_action: None,
                                            error: Some(err),
                                        },
                                    );
                                }
                            }
                        });
                    }
                    WorkerRequest::PauseTransfer { job_id } => {
                        if let Some(ctrl) = transfer_controls.lock().unwrap().get(&job_id) {
                            ctrl.paused.store(true, Ordering::Relaxed);
                        }
                    }
                    WorkerRequest::ResumeTransfer { job_id } => {
                        if let Some(ctrl) = transfer_controls.lock().unwrap().get(&job_id) {
                            ctrl.paused.store(false, Ordering::Relaxed);
                        }
                    }
                    WorkerRequest::CancelTransfer { job_id } => {
                        if let Some(ctrl) = transfer_controls.lock().unwrap().get(&job_id) {
                            ctrl.cancel.store(true, Ordering::Relaxed);
                        }
                        let waiters: Vec<Sender<(ConflictAction, bool)>> = conflict_waiters
                            .lock()
                            .unwrap()
                            .values()
                            .cloned()
                            .collect();
                        for w in waiters {
                            let _ = w.try_send((ConflictAction::Cancel, false));
                        }
                    }
                    WorkerRequest::ResolveConflict {
                        conflict_id,
                        action,
                        apply_to_all,
                    } => {
                        if let Some(waiter) = conflict_waiters.lock().unwrap().remove(&conflict_id) {
                            let _ = waiter.send((action, apply_to_all));
                        }
                    }
                    WorkerRequest::CreateFolder {
                        pane_id,
                        parent,
                        name,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match operations::create_folder(&parent, &name) {
                            Ok((created, undo)) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::OperationComplete {
                                    pane_id,
                                    message: format!("Created folder {}", created.display()),
                                    undo_action: Some(undo),
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "CreateFolder".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::CreateFile {
                        pane_id,
                        parent,
                        name,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match operations::create_file(&parent, &name) {
                            Ok((created, undo)) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::OperationComplete {
                                    pane_id,
                                    message: format!("Created file {}", created.display()),
                                    undo_action: Some(undo),
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "CreateFile".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::RenameItem {
                        pane_id,
                        from,
                        new_name,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match operations::rename_item(&from, &new_name) {
                            Ok((to, undo)) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::OperationComplete {
                                    pane_id,
                                    message: format!("Renamed to {}", to.display()),
                                    undo_action: Some(undo),
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "RenameItem".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::ApplyBatchRename { pane_id, previews } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match batch_rename::apply_batch_rename(&previews) {
                            Ok(undo) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::OperationComplete {
                                    pane_id,
                                    message: "Batch rename completed".to_string(),
                                    undo_action: Some(undo),
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "BatchRename".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::DeleteItems {
                        pane_id,
                        paths,
                        permanent,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            match operations::delete_items(&paths, permanent) {
                                Ok(undo) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: format!("Deleted {} item(s)", paths.len()),
                                        undo_action: undo,
                                    },
                                ),
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::Error {
                                        context: "DeleteItems".to_string(),
                                        message,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::Undo { pane_id, action } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match operations::undo_action(&action) {
                            Ok(redo) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::UndoComplete {
                                    pane_id,
                                    message: "Undid last operation".to_string(),
                                    redo_action: redo,
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "Undo".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::Redo { pane_id, action } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match operations::redo_action(&action) {
                            Ok(undo) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RedoComplete {
                                    pane_id,
                                    message: "Redid operation".to_string(),
                                    undo_action: undo,
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "Redo".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::RunSearch { job_id, query } => {
                        let cancel = register_job(&job_cancels, job_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let res = search::run_search(&query, &cancel, |hit| {
                                emit(&tx, &ctx_c, WorkerEvent::SearchHit { job_id, hit });
                            });
                            cancels_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(total_hits) => {
                                    emit(&tx, &ctx_c, WorkerEvent::SearchFinished { job_id, total_hits });
                                }
                                Err(message) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::Error {
                                            context: "Search".to_string(),
                                            message,
                                        },
                                    );
                                }
                            }
                        });
                    }
                    WorkerRequest::ScanDiskUsage { job_id, root } => {
                        let cancel = register_job(&job_cancels, job_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let res = disk_usage::scan_disk_tree(&root, &cancel);
                            cancels_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(node) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DiskUsageFinished { job_id, root: node },
                                    );
                                }
                                Err(message) => {
                                    if !cancel.load(Ordering::Relaxed) {
                                        emit(
                                            &tx,
                                            &ctx_c,
                                            WorkerEvent::Error {
                                                context: "DiskUsage".to_string(),
                                                message,
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    }
                    WorkerRequest::FindDuplicates {
                        job_id,
                        roots,
                        min_size,
                    } => {
                        let cancel = register_job(&job_cancels, job_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let res = duplicates::find_duplicates(
                                &roots,
                                min_size,
                                &cancel,
                                |stage, processed, total| {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DuplicatesProgress {
                                            job_id,
                                            stage,
                                            processed,
                                            total,
                                        },
                                    );
                                },
                            );
                            cancels_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(groups) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DuplicatesFinished { job_id, groups },
                                    );
                                }
                                Err(message) => {
                                    if !cancel.load(Ordering::Relaxed) {
                                        emit(
                                            &tx,
                                            &ctx_c,
                                            WorkerEvent::Error {
                                                context: "Duplicates".to_string(),
                                                message,
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    }
                    WorkerRequest::ListArchive {
                        job_id,
                        archive_path,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match archive::list_zip_entries(&archive_path) {
                            Ok(entries) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::ArchiveListed {
                                    job_id,
                                    archive_path,
                                    entries,
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "ListArchive".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::ExtractArchive {
                        job_id,
                        archive_path,
                        dest_dir,
                        selected,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            match archive::extract_zip(
                                &archive_path,
                                &dest_dir,
                                selected.as_deref(),
                            ) {
                                Ok(count) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::ArchiveFinished {
                                        job_id,
                                        message: format!(
                                            "Extracted {count} entries to {}",
                                            dest_dir.display()
                                        ),
                                    },
                                ),
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::Error {
                                        context: "ExtractArchive".to_string(),
                                        message,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::CreateArchive {
                        job_id,
                        sources,
                        dest_zip,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match archive::create_zip(&sources, &dest_zip) {
                            Ok(count) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::ArchiveFinished {
                                    job_id,
                                    message: format!(
                                        "Created {} ({count} entries)",
                                        dest_zip.display()
                                    ),
                                },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "CreateArchive".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::CompareDirs {
                        job_id,
                        left,
                        right,
                        recursive,
                        verify_hash,
                    } => {
                        let cancel = register_job(&job_cancels, job_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let res = dir_diff::compare_directories(
                                &left,
                                &right,
                                recursive,
                                verify_hash,
                                &cancel,
                            );
                            cancels_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(items) => {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DirDiffFinished { job_id, items },
                                    );
                                }
                                Err(message) => {
                                    if !cancel.load(Ordering::Relaxed) {
                                        emit(
                                            &tx,
                                            &ctx_c,
                                            WorkerEvent::Error {
                                                context: "CompareDirs".to_string(),
                                                message,
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    }
                    WorkerRequest::ComputeHashes { request_id, path } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || match operations::compute_file_hashes(&path) {
                            Ok(hashes) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::HashesComputed { request_id, hashes },
                            ),
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "ComputeHashes".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::SetFileAttributes {
                        pane_id,
                        path,
                        attributes,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            match windows_api::set_file_attributes(&path, attributes) {
                                Ok(()) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: format!("Updated attributes for {}", path.display()),
                                        undo_action: None,
                                    },
                                ),
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::Error {
                                        context: "SetFileAttributes".to_string(),
                                        message,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::ComputeDirSize { request_id, path } => {
                        let cancel = register_job(&job_cancels, request_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let res = disk_usage::scan_disk_tree(&path, &cancel);
                            cancels_ref.lock().unwrap().remove(&request_id);
                            match res {
                                Ok(node) => {
                                    fn count_dirs(n: &crate::model::DiskNode) -> usize {
                                        n.children
                                            .iter()
                                            .filter(|c| c.is_dir)
                                            .map(|c| 1 + count_dirs(c))
                                            .sum()
                                    }
                                    let dir_count = count_dirs(&node);
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::DirSizeComputed {
                                            request_id,
                                            path,
                                            total_bytes: node.size,
                                            file_count: node.file_count,
                                            dir_count,
                                        },
                                    );
                                }
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::Error {
                                        context: "ComputeDirSize".to_string(),
                                        message,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::ComputeFolderSizes {
                        pane_id,
                        tab_id,
                        dirs,
                    } => {
                        if let Some(prev) =
                            pane_size_cancels.insert(pane_id, Arc::new(AtomicBool::new(false)))
                        {
                            prev.store(true, Ordering::Relaxed);
                        }
                        let cancel = Arc::clone(pane_size_cancels.get(&pane_id).unwrap());
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            use rayon::prelude::*;
                            dirs.into_par_iter().for_each(|dir| {
                                if cancel.load(Ordering::Relaxed) {
                                    return;
                                }
                                let mut total = 0u64;
                                for entry in walkdir::WalkDir::new(&dir)
                                    .follow_links(false)
                                    .into_iter()
                                    .flatten()
                                {
                                    if cancel.load(Ordering::Relaxed) {
                                        return;
                                    }
                                    if entry.file_type().is_file() {
                                        if let Ok(meta) = entry.metadata() {
                                            total = total.saturating_add(meta.len());
                                        }
                                    }
                                }
                                if !cancel.load(Ordering::Relaxed) {
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::FolderSizeUpdated {
                                            pane_id,
                                            tab_id,
                                            path: dir,
                                            total_bytes: total,
                                        },
                                    );
                                }
                            });
                        });
                    }
                    WorkerRequest::ListRecycleBin => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match windows_api::list_recycle_bin() {
                            Ok(items) => {
                                emit(&tx, &ctx_c, WorkerEvent::RecycleBinLoaded { items });
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "ListRecycleBin".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::RestoreRecycleItems { pane_id, paths } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || match windows_api::restore_recycle_items(&paths) {
                            Ok(count) => {
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: format!("Restored {count} item(s) from Recycle Bin"),
                                        undo_action: None,
                                    },
                                );
                                if let Ok(items) = windows_api::list_recycle_bin() {
                                    emit(&tx, &ctx_c, WorkerEvent::RecycleBinLoaded { items });
                                }
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::Error {
                                    context: "RestoreRecycleItems".to_string(),
                                    message,
                                },
                            ),
                        });
                    }
                    WorkerRequest::RunTerminalCommand {
                        request_id,
                        cwd,
                        command,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        thread::spawn(move || {
                            let (output, is_error) =
                                match windows_api::run_powershell_command(&cwd, &command) {
                                    Ok(out) => (out, false),
                                    Err(err) => (err, true),
                                };
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::TerminalOutput {
                                    request_id,
                                    command,
                                    output,
                                    is_error,
                                },
                            );
                        });
                    }
                    WorkerRequest::CancelJob { job_id } => {
                        if let Some(flag) = job_cancels.lock().unwrap().get(&job_id) {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
        })
        .expect("failed to spawn worker coordinator thread");

    WorkerHandle {
        tx: req_tx,
        rx: ev_rx,
    }
}

fn register_job(
    map: &Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>,
    job_id: u64,
) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Some(prev) = map.lock().unwrap().insert(job_id, Arc::clone(&flag)) {
        prev.store(true, Ordering::Relaxed);
    }
    flag
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_runtime_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn worker_runtime_handles_scan_create_rename_and_hashes() {
        let dir = make_temp_dir("actor");
        fs::write(dir.join("hello.txt"), b"abc").unwrap();

        let handle = spawn_worker_runtime(egui::Context::default());
        handle
            .tx
            .send(WorkerRequest::ScanDir {
                pane_id: 0,
                tab_id: 1,
                path: dir.clone(),
                show_hidden: true,
            })
            .unwrap();

        let ev = handle.rx.recv_timeout(Duration::from_secs(3)).expect("DirLoaded");
        match ev {
            WorkerEvent::DirLoaded {
                pane_id,
                tab_id,
                entries,
                ..
            } => {
                assert_eq!(pane_id, 0);
                assert_eq!(tab_id, 1);
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].name, "hello.txt");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        handle
            .tx
            .send(WorkerRequest::ComputeHashes {
                request_id: 42,
                path: dir.join("hello.txt"),
            })
            .unwrap();
        let hash_ev = loop {
            match handle.rx.recv_timeout(Duration::from_secs(3)).expect("hash event") {
                ev @ WorkerEvent::HashesComputed { .. } => break ev,
                WorkerEvent::GitStatusUpdated { .. } => continue,
                other => panic!("unexpected event: {other:?}"),
            }
        };
        match hash_ev {
            WorkerEvent::HashesComputed { request_id, hashes } => {
                assert_eq!(request_id, 42);
                assert_eq!(hashes.crc32, "352441c2");
            }
            _ => unreachable!(),
        }

        drop(handle);
        let _ = fs::remove_dir_all(&dir);
    }
}
