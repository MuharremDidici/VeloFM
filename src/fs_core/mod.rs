pub mod git_status;
pub mod operations;
pub mod scanner;
pub mod watcher;

use crate::model::{
    tr, AppConfig, BatchRenamePreview, ConflictAction, ConflictPolicy, Language, SortColumn,
    SortDirection, SystemIntegrationStatus, TransferConflict, TransferKind, UndoAction, WorkerEvent,
    WorkerRequest,
};
use crate::platform::{default_handler, windows_api};
use crate::tools::{archive, batch_rename, dir_diff, disk_usage, duplicates, preview, search};
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

static IO_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
static WORKER_LANG: AtomicU8 = AtomicU8::new(0); // 0 = En, 1 = Tr
static WATCHER_ENABLED: AtomicBool = AtomicBool::new(true);
static WATCHER_DEBOUNCE_MS: AtomicU64 = AtomicU64::new(120);
static SHOW_SYSTEM_FILES: AtomicBool = AtomicBool::new(false);
static DEFAULT_CONFLICT_POLICY: AtomicU8 = AtomicU8::new(0); // 0=Ask,1=OverwriteIfNewer,2=Skip,3=RenameAuto

fn io_pool() -> &'static rayon::ThreadPool {
    IO_POOL.get_or_init(|| {
        let threads = thread::available_parallelism()
            .map(|n| n.get().clamp(4, 8))
            .unwrap_or(4);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|idx| format!("velofm-io-{idx}"))
            .build()
            .expect("failed to build VeloFM I/O thread pool")
    })
}

/// Runs a short-lived I/O, scan, preview, or shell task on the bounded VeloFM I/O pool
/// instead of spawning an unbounded OS thread.
pub fn spawn_io<F: FnOnce() + Send + 'static>(task: F) {
    io_pool().spawn(task);
}

/// Sets the active language used for worker status and error messages.
pub fn set_worker_language(lang: Language) {
    let code = match lang {
        Language::En => 0,
        Language::Tr => 1,
    };
    WORKER_LANG.store(code, Ordering::Relaxed);
}

/// Returns the active language used for worker messages.
pub fn worker_language() -> Language {
    match WORKER_LANG.load(Ordering::Relaxed) {
        1 => Language::Tr,
        _ => Language::En,
    }
}

/// Enables or disables background Git status inspection.
pub fn set_git_status_enabled(enabled: bool) {
    git_status::set_git_status_enabled(enabled);
}

/// Controls whether background Git status checks are skipped on UNC network paths.
pub fn set_skip_git_on_network(skip: bool) {
    git_status::set_skip_git_on_network(skip);
}

/// Enables or disables directory watcher auto-refresh.
pub fn set_watcher_enabled(enabled: bool) {
    WATCHER_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Sets directory watcher debounce interval in milliseconds.
pub fn set_watcher_debounce_ms(ms: u64) {
    WATCHER_DEBOUNCE_MS.store(ms.clamp(30, 5000), Ordering::Relaxed);
}

/// Controls whether Windows `SYSTEM` files are included when `show_hidden` is enabled/disabled.
pub fn set_show_system_files(show_system: bool) {
    SHOW_SYSTEM_FILES.store(show_system, Ordering::Relaxed);
}

/// Sets the default file conflict resolution policy used by background transfers.
pub fn set_default_conflict_policy(policy: ConflictPolicy) {
    let code = match policy {
        ConflictPolicy::Ask => 0,
        ConflictPolicy::OverwriteIfNewer => 1,
        ConflictPolicy::Skip => 2,
        ConflictPolicy::RenameAuto => 3,
    };
    DEFAULT_CONFLICT_POLICY.store(code, Ordering::Relaxed);
}

fn default_conflict_policy() -> ConflictPolicy {
    match DEFAULT_CONFLICT_POLICY.load(Ordering::Relaxed) {
        1 => ConflictPolicy::OverwriteIfNewer,
        2 => ConflictPolicy::Skip,
        3 => ConflictPolicy::RenameAuto,
        _ => ConflictPolicy::Ask,
    }
}

/// Structured filesystem error with localized rendering (`en` / `tr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    AccessDenied(String),
    NotFound(String),
    ZipSlip(String),
    Cancelled,
    Other(String),
}

impl FsError {
    pub fn classify(raw: &str) -> Self {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("zip-slip") || lower.contains("escaped destination") {
            Self::ZipSlip(raw.to_string())
        } else if lower.contains("cancelled") || lower.contains("canceled") {
            Self::Cancelled
        } else if lower.contains("access is denied")
            || lower.contains("permission denied")
            || lower.contains("os error 5")
        {
            Self::AccessDenied(raw.to_string())
        } else if lower.contains("cannot find the path")
            || lower.contains("cannot find the file")
            || lower.contains("does not exist")
            || lower.contains("not found")
            || lower.contains("os error 2")
            || lower.contains("os error 3")
        {
            Self::NotFound(raw.to_string())
        } else {
            Self::Other(raw.to_string())
        }
    }

    pub fn to_localized(&self, lang: Language) -> String {
        match self {
            Self::AccessDenied(detail) => format!("{}: {detail}", tr(lang, "err.access_denied")),
            Self::NotFound(detail) => format!("{}: {detail}", tr(lang, "err.not_found")),
            Self::ZipSlip(detail) => format!("{}: {detail}", tr(lang, "err.zip_slip")),
            Self::Cancelled => match lang {
                Language::En => "Operation cancelled".to_string(),
                Language::Tr => "İşlem iptal edildi".to_string(),
            },
            Self::Other(detail) => detail.clone(),
        }
    }
}

fn localize_error(raw: String) -> String {
    FsError::classify(&raw).to_localized(worker_language())
}

fn msg_created_folder(path: &Path) -> String {
    match worker_language() {
        Language::En => format!("Created folder {}", path.display()),
        Language::Tr => format!("Klasör oluşturuldu: {}", path.display()),
    }
}

fn msg_created_file(path: &Path) -> String {
    match worker_language() {
        Language::En => format!("Created file {}", path.display()),
        Language::Tr => format!("Dosya oluşturuldu: {}", path.display()),
    }
}

fn msg_renamed(path: &Path) -> String {
    match worker_language() {
        Language::En => format!("Renamed to {}", path.display()),
        Language::Tr => format!("Yeniden adlandırıldı: {}", path.display()),
    }
}

fn msg_batch_rename() -> String {
    match worker_language() {
        Language::En => "Batch rename completed".to_string(),
        Language::Tr => "Toplu yeniden adlandırma tamamlandı".to_string(),
    }
}

fn msg_deleted(count: usize) -> String {
    match worker_language() {
        Language::En => format!("Deleted {count} item(s)"),
        Language::Tr => format!("{count} öğe silindi"),
    }
}

fn msg_undone() -> String {
    match worker_language() {
        Language::En => "Undid last operation".to_string(),
        Language::Tr => "Son işlem geri alındı".to_string(),
    }
}

fn msg_redone() -> String {
    match worker_language() {
        Language::En => "Redid operation".to_string(),
        Language::Tr => "İşlem yinelendi".to_string(),
    }
}

fn msg_extracted(count: usize, dest: &Path) -> String {
    match worker_language() {
        Language::En => format!("Extracted {count} entries to {}", dest.display()),
        Language::Tr => format!("{count} öğe şuraya çıkarıldı: {}", dest.display()),
    }
}

fn msg_created_zip(dest: &Path, count: usize) -> String {
    match worker_language() {
        Language::En => format!("Created {} ({count} entries)", dest.display()),
        Language::Tr => format!("{} oluşturuldu ({count} öğe)", dest.display()),
    }
}

fn msg_attrs_updated(path: &Path) -> String {
    match worker_language() {
        Language::En => format!("Updated attributes for {}", path.display()),
        Language::Tr => format!("Öznitelikler güncellendi: {}", path.display()),
    }
}

fn msg_restored_recycle(count: usize) -> String {
    match worker_language() {
        Language::En => format!("Restored {count} item(s) from Recycle Bin"),
        Language::Tr => format!("Geri Dönüşüm Kutusundan {count} öğe geri yüklendi"),
    }
}

/// Loads child directory paths for the sidebar tree off the UI thread via the bounded I/O pool.
pub fn load_tree_children_async(
    path: PathBuf,
    show_hidden: bool,
    show_system: bool,
    tx: Sender<(PathBuf, Vec<PathBuf>)>,
    ctx: egui::Context,
) {
    spawn_io(move || {
        let cancel = AtomicBool::new(false);
        let dirs = scanner::scan_subdirs_only(&path, show_hidden, show_system, &cancel)
            .unwrap_or_default();
        let _ = tx.send((path, dirs));
        ctx.request_repaint();
    });
}

/// Computes total byte size for a single directory tree without following symlinks.
pub fn compute_single_folder_size(dir: &Path, cancel: &AtomicBool) -> u64 {
    let mut total = 0u64;
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

/// Runs external filesystem `.exists()` collision checks for batch rename previews off the UI thread.
pub fn check_batch_rename_external_collisions_async(
    mut previews: Vec<BatchRenamePreview>,
    on_done: impl FnOnce(Vec<BatchRenamePreview>) + Send + 'static,
) {
    spawn_io(move || {
        batch_rename::check_external_collisions(&mut previews);
        on_done(previews);
    });
}

fn copy_entry_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            copy_entry_recursive(&child_src, &child_dst)?;
        }
    } else {
        fs::copy(src, dst).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Duplicates `paths` in their parent directory with auto-incremented names off the UI thread.
pub fn spawn_duplicate_items(
    pane_id: usize,
    paths: Vec<PathBuf>,
    tx: Sender<WorkerEvent>,
    ctx: egui::Context,
) {
    spawn_io(move || {
        let mut created_paths = Vec::with_capacity(paths.len());
        let mut pairs = Vec::with_capacity(paths.len());
        for src in &paths {
            let dst = operations::unique_auto_name(src);
            if let Err(err) = copy_entry_recursive(src, &dst) {
                emit(
                    &tx,
                    &ctx,
                    WorkerEvent::scoped_error(Some(pane_id), None, "DuplicateItems", localize_error(err)),
                );
                return;
            }
            pairs.push((src.clone(), dst.clone()));
            created_paths.push(dst);
        }
        operations::remember_copy_origins(&created_paths, pairs);
        let count = created_paths.len();
        let msg = match worker_language() {
            Language::En => format!("Duplicated {count} item(s)"),
            Language::Tr => format!("{count} öğe çoğaltıldı"),
        };
        emit(
            &tx,
            &ctx,
            WorkerEvent::OperationComplete {
                pane_id,
                message: msg,
                undo_action: Some(UndoAction::Copy { created_paths }),
            },
        );
    });
}

fn suppress_watcher_dirs<'a>(
    watcher: &Arc<Mutex<Option<watcher::DirectoryWatcher>>>,
    dirs: impl IntoIterator<Item = &'a Path>,
) {
    let guard = watcher.lock().unwrap();
    if let Some(w) = guard.as_ref() {
        for dir in dirs {
            w.suppress_dir(dir);
        }
    }
}

fn suppress_undo_parents(
    watcher: &Arc<Mutex<Option<watcher::DirectoryWatcher>>>,
    action: &UndoAction,
) {
    let mut parents: HashSet<PathBuf> = HashSet::new();
    match action {
        UndoAction::Rename { from, to } => {
            if let Some(p) = from.parent() {
                parents.insert(p.to_path_buf());
            }
            if let Some(p) = to.parent() {
                parents.insert(p.to_path_buf());
            }
        }
        UndoAction::BatchRename { pairs } | UndoAction::Move { pairs } => {
            for (a, b) in pairs {
                if let Some(p) = a.parent() {
                    parents.insert(p.to_path_buf());
                }
                if let Some(p) = b.parent() {
                    parents.insert(p.to_path_buf());
                }
            }
        }
        UndoAction::CreateFolder { path } | UndoAction::CreateFile { path } => {
            if let Some(p) = path.parent() {
                parents.insert(p.to_path_buf());
            }
        }
        UndoAction::Copy { created_paths } => {
            for path in created_paths {
                if let Some(p) = path.parent() {
                    parents.insert(p.to_path_buf());
                }
            }
        }
        UndoAction::Trashed { items } => {
            for item in items {
                if let Some(p) = item.original_path.parent() {
                    parents.insert(p.to_path_buf());
                }
            }
        }
    }
    suppress_watcher_dirs(watcher, parents.iter().map(PathBuf::as_path));
}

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

fn to_sys_status(st: default_handler::DefaultHandlerStatus) -> SystemIntegrationStatus {
    SystemIntegrationStatus {
        is_default_explorer: st.is_default_explorer,
        has_context_menu: st.has_context_menu,
        has_start_menu_shortcut: st.has_start_menu_shortcut,
    }
}

struct ScanJobParams {
    pane_id: usize,
    tab_id: u64,
    path: PathBuf,
    show_hidden: bool,
    show_system: bool,
    sort_column: SortColumn,
    sort_direction: SortDirection,
    folders_first: bool,
    natural_sort: bool,
    enable_git_status: bool,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_scan_dir(
    params: ScanJobParams,
    pane_scan_cancels: &mut HashMap<usize, Arc<AtomicBool>>,
    pane_size_cancels: &mut HashMap<usize, Arc<AtomicBool>>,
    watcher: &Arc<Mutex<Option<watcher::DirectoryWatcher>>>,
    ev_tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
) {
    let pane_id = params.pane_id;
    let tab_id = params.tab_id;
    if let Some(prev) = pane_scan_cancels.insert(pane_id, Arc::new(AtomicBool::new(false))) {
        prev.store(true, Ordering::Relaxed);
    }
    if let Some(prev_sz) = pane_size_cancels.remove(&pane_id) {
        prev_sz.store(true, Ordering::Relaxed);
    }
    let cancel = Arc::clone(pane_scan_cancels.get(&pane_id).unwrap());
    let tx = ev_tx.clone();
    let ctx_c = ctx.clone();

    {
        let mut w_guard = watcher.lock().unwrap();
        if let Some(w) = w_guard.as_mut() {
            if WATCHER_ENABLED.load(Ordering::Relaxed) {
                w.set_debounce_ms(WATCHER_DEBOUNCE_MS.load(Ordering::Relaxed));
                let _ = w.watch(pane_id, &params.path);
            } else {
                w.unwatch_pane(pane_id);
            }
        }
    }

    spawn_io(move || {
        // Sort once inside the worker thread using the tab's natural/lexicographic preference.
        let sort_opt = Some((params.sort_column, params.sort_direction, params.folders_first));
        let opts = scanner::ScanOptions {
            show_hidden: params.show_hidden,
            show_system: params.show_system,
            natural_sort: params.natural_sort,
            sort: sort_opt,
        };
        match scanner::scan_directory_with_options(&params.path, opts, &cancel) {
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
                        path: params.path.clone(),
                        entries,
                        git_branch: None,
                    },
                );
                if params.enable_git_status && !cancel.load(Ordering::Relaxed) {
                    if let Some((branch, statuses)) = git_status::inspect_git_repo(&params.path) {
                        if !cancel.load(Ordering::Relaxed) {
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::GitStatusUpdated {
                                    pane_id,
                                    path: params.path,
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
                        WorkerEvent::scoped_error(
                            Some(pane_id),
                            Some(tab_id),
                            "ScanDir",
                            localize_error(msg),
                        ),
                    );
                }
            }
        }
    });
}

struct ExtractArchiveDispatch {
    job_id: u64,
    archive_path: PathBuf,
    dest_dir: PathBuf,
    selected: Option<Vec<String>>,
    conflict_policy: ConflictPolicy,
}

fn dispatch_extract_archive(
    req: ExtractArchiveDispatch,
    job_cancels: &Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>,
    watcher: &Arc<Mutex<Option<watcher::DirectoryWatcher>>>,
    ev_tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
) {
    let ExtractArchiveDispatch {
        job_id,
        archive_path,
        dest_dir,
        selected,
        conflict_policy,
    } = req;
    let cancel = register_job(job_cancels, job_id);
    let cancels_ref = Arc::clone(job_cancels);
    let watcher_ref = Arc::clone(watcher);
    let tx = ev_tx.clone();
    let ctx_c = ctx.clone();
    let overwrite = match conflict_policy {
        ConflictPolicy::Skip => archive::ExtractOverwritePolicy::Skip,
        ConflictPolicy::RenameAuto => archive::ExtractOverwritePolicy::RenameAuto,
        ConflictPolicy::Ask | ConflictPolicy::OverwriteIfNewer => {
            archive::ExtractOverwritePolicy::Overwrite
        }
    };
    spawn_io(move || {
        let opts = archive::ExtractOptions {
            selected: selected.as_deref(),
            overwrite,
            cancel: Some(&cancel),
        };
        let res = archive::extract_zip_with_options(&archive_path, &dest_dir, &opts, |_, _| {});
        cancels_ref.lock().unwrap().remove(&job_id);
        match res {
            Ok(count) => {
                suppress_watcher_dirs(&watcher_ref, [dest_dir.as_path()]);
                emit(
                    &tx,
                    &ctx_c,
                    WorkerEvent::ArchiveFinished {
                        job_id,
                        message: msg_extracted(count, &dest_dir),
                    },
                );
            }
            Err(message) => emit(
                &tx,
                &ctx_c,
                WorkerEvent::error("ExtractArchive", localize_error(message)),
            ),
        }
    });
}

/// Spawns the background FS, transfer, search, and compute actor runtime.
/// Never polls in a loop; wakes UI via `ctx.request_repaint()` only when emitting `WorkerEvent`.
pub fn spawn_worker_runtime(ctx: egui::Context) -> WorkerHandle {
    let (req_tx, req_rx) = unbounded::<WorkerRequest>();
    let (ev_tx, ev_rx) = unbounded::<WorkerEvent>();

    thread::Builder::new()
        .name("velofm-worker-coordinator".to_string())
        .spawn(move || {
            let watcher = Arc::new(Mutex::new(
                watcher::DirectoryWatcher::with_debounce_ms(
                    ev_tx.clone(),
                    ctx.clone(),
                    WATCHER_DEBOUNCE_MS.load(Ordering::Relaxed),
                )
                .ok(),
            ));
            let mut pane_scan_cancels: HashMap<usize, Arc<AtomicBool>> = HashMap::new();
            let mut pane_size_cancels: HashMap<usize, Arc<AtomicBool>> = HashMap::new();
            let latest_preview_id = Arc::new(AtomicU64::new(0));
            let job_cancels: Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let transfer_controls: Arc<Mutex<HashMap<u64, TransferControl>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let conflict_waiters: ConflictWaiterMap = Arc::new(Mutex::new(HashMap::new()));
            let next_conflict_id = Arc::new(AtomicU64::new(1));
            let update_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>> = Arc::new(Mutex::new(None));

            while let Ok(req) = req_rx.recv() {
                match req {
                    WorkerRequest::ScanDir {
                        pane_id,
                        tab_id,
                        path,
                        show_hidden,
                    } => {
                        let show_system = SHOW_SYSTEM_FILES.load(Ordering::Relaxed) || show_hidden;
                        dispatch_scan_dir(
                            ScanJobParams {
                                pane_id,
                                tab_id,
                                path,
                                show_hidden,
                                show_system,
                                sort_column: SortColumn::Name,
                                sort_direction: SortDirection::Ascending,
                                folders_first: true,
                                natural_sort: true,
                                enable_git_status: git_status::is_git_status_enabled(),
                            },
                            &mut pane_scan_cancels,
                            &mut pane_size_cancels,
                            &watcher,
                            &ev_tx,
                            &ctx,
                        );
                    }
                    WorkerRequest::ScanDirConfigured {
                        pane_id,
                        tab_id,
                        path,
                        show_hidden,
                        show_system,
                        sort_column,
                        sort_direction,
                        folders_first,
                        natural_sort,
                        enable_git_status,
                    } => {
                        dispatch_scan_dir(
                            ScanJobParams {
                                pane_id,
                                tab_id,
                                path,
                                show_hidden,
                                show_system,
                                sort_column,
                                sort_direction,
                                folders_first,
                                natural_sort,
                                enable_git_status,
                            },
                            &mut pane_scan_cancels,
                            &mut pane_size_cancels,
                            &watcher,
                            &ev_tx,
                            &ctx,
                        );
                    }
                    WorkerRequest::WatchDir { pane_id, path } => {
                        let mut w_guard = watcher.lock().unwrap();
                        if let Some(w) = w_guard.as_mut() {
                            if !WATCHER_ENABLED.load(Ordering::Relaxed) {
                                w.unwatch_pane(pane_id);
                            } else {
                                w.set_debounce_ms(WATCHER_DEBOUNCE_MS.load(Ordering::Relaxed));
                                if let Err(msg) = w.watch(pane_id, &path) {
                                    emit(
                                        &ev_tx,
                                        &ctx,
                                        WorkerEvent::scoped_error(
                                            Some(pane_id),
                                            None,
                                            "WatchDir",
                                            localize_error(msg),
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    WorkerRequest::RefreshDrives => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let known_folders = windows_api::known_folders();
                            let drives = windows_api::enumerate_drives();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::DrivesLoaded {
                                    drives,
                                    known_folders,
                                },
                            );
                        });
                        let tx_wsl = ev_tx.clone();
                        let ctx_wsl = ctx.clone();
                        spawn_io(move || {
                            let wsl_distros = crate::platform::network::enumerate_wsl_distros();
                            emit(
                                &tx_wsl,
                                &ctx_wsl,
                                WorkerEvent::WslDistrosLoaded {
                                    distros: wsl_distros,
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
                        spawn_io(move || {
                            if latest.load(Ordering::Relaxed) != request_id {
                                return;
                            }
                            let data = preview::load_preview(&path, max_bytes);
                            if latest.load(Ordering::Relaxed) == request_id {
                                emit(&tx, &ctx_c, WorkerEvent::PreviewLoaded { request_id, data });
                            }
                        });
                    }
                    WorkerRequest::LoadPreviewConfigured {
                        request_id,
                        path,
                        max_bytes,
                        syntax_theme,
                        hex_fallback,
                    } => {
                        latest_preview_id.store(request_id, Ordering::Relaxed);
                        let latest = Arc::clone(&latest_preview_id);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            if latest.load(Ordering::Relaxed) != request_id {
                                return;
                            }
                            let opts = preview::PreviewOptions {
                                max_bytes: if max_bytes == 0 { 512 * 1024 } else { max_bytes },
                                hex_fallback,
                                syntax_theme,
                            };
                            let data = preview::load_preview_with_options(&path, &opts);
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
                        let watcher_ref = Arc::clone(&watcher);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();

                        let _ = thread::Builder::new()
                            .name(format!("velofm-transfer-{job_id}"))
                            .spawn(move || {
                                let policy = default_conflict_policy();
                                let mut apply_all: Option<ConflictAction> = match policy {
                                    ConflictPolicy::Skip => Some(ConflictAction::Skip),
                                    ConflictPolicy::RenameAuto => Some(ConflictAction::RenameAuto),
                                    ConflictPolicy::Ask | ConflictPolicy::OverwriteIfNewer => None,
                                };
                                let affected_dest = job.destination.clone();
                                let affected_sources = job.sources.clone();
                                let kind = job.kind;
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
                                        let src_meta = fs::metadata(src).ok();
                                        let dst_meta = fs::metadata(dest).ok();
                                        if policy == ConflictPolicy::OverwriteIfNewer {
                                            let src_mod = src_meta.as_ref().and_then(|m| m.modified().ok());
                                            let dst_mod = dst_meta.as_ref().and_then(|m| m.modified().ok());
                                            return match (src_mod, dst_mod) {
                                                (Some(s), Some(d)) if s > d => ConflictAction::Overwrite,
                                                (Some(_), Some(_)) => ConflictAction::Skip,
                                                _ => ConflictAction::Overwrite,
                                            };
                                        }
                                        let conflict_id = conflict_seq.fetch_add(1, Ordering::Relaxed);
                                        let (resp_tx, resp_rx) = bounded::<(ConflictAction, bool)>(1);
                                        waiters_ref.lock().unwrap().insert(conflict_id, resp_tx);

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
                                let mut dirs: Vec<&Path> = vec![affected_dest.as_path()];
                                if matches!(kind, TransferKind::Move | TransferKind::Delete) {
                                    for src in &affected_sources {
                                        if let Some(parent) = src.parent() {
                                            dirs.push(parent);
                                        }
                                    }
                                }
                                suppress_watcher_dirs(&watcher_ref, dirs);
                                git_status::invalidate_git_cache(None);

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
                                                error: Some(localize_error(err)),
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
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match operations::create_folder(&parent, &name) {
                            Ok((created, undo)) => {
                                suppress_watcher_dirs(&watcher_ref, [parent.as_path()]);
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: msg_created_folder(&created),
                                        undo_action: Some(undo),
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "CreateFolder",
                                    localize_error(message),
                                ),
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
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match operations::create_file(&parent, &name) {
                            Ok((created, undo)) => {
                                suppress_watcher_dirs(&watcher_ref, [parent.as_path()]);
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: msg_created_file(&created),
                                        undo_action: Some(undo),
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "CreateFile",
                                    localize_error(message),
                                ),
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
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match operations::rename_item(&from, &new_name) {
                            Ok((to, undo)) => {
                                if let Some(parent) = from.parent() {
                                    suppress_watcher_dirs(&watcher_ref, [parent]);
                                }
                                git_status::invalidate_git_cache(from.parent());
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: msg_renamed(&to),
                                        undo_action: Some(undo),
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "RenameItem",
                                    localize_error(message),
                                ),
                            ),
                        });
                    }
                    WorkerRequest::ApplyBatchRename { pane_id, previews } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match batch_rename::apply_batch_rename(&previews) {
                            Ok(undo) => {
                                suppress_undo_parents(&watcher_ref, &undo);
                                git_status::invalidate_git_cache(None);
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: msg_batch_rename(),
                                        undo_action: Some(undo),
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "BatchRename",
                                    localize_error(message),
                                ),
                            ),
                        });
                    }
                    WorkerRequest::CheckBatchRenameCollisions { request_id, paths } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let external_collisions: Vec<PathBuf> =
                                paths.into_iter().filter(|p| p.exists()).collect();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::BatchRenameCollisionsChecked {
                                    request_id,
                                    external_collisions,
                                },
                            );
                        });
                    }
                    WorkerRequest::DeleteItems {
                        pane_id,
                        paths,
                        permanent,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || {
                            match operations::delete_items(&paths, permanent) {
                                Ok(undo) => {
                                    let parents: HashSet<PathBuf> = paths
                                        .iter()
                                        .filter_map(|p| p.parent().map(Path::to_path_buf))
                                        .collect();
                                    suppress_watcher_dirs(
                                        &watcher_ref,
                                        parents.iter().map(PathBuf::as_path),
                                    );
                                    git_status::invalidate_git_cache(None);
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::OperationComplete {
                                            pane_id,
                                            message: msg_deleted(paths.len()),
                                            undo_action: undo,
                                        },
                                    );
                                }
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::scoped_error(
                                        Some(pane_id),
                                        None,
                                        "DeleteItems",
                                        localize_error(message),
                                    ),
                                ),
                            }
                        });
                    }
                    WorkerRequest::Undo { pane_id, action } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match operations::undo_action(&action) {
                            Ok(redo) => {
                                suppress_undo_parents(&watcher_ref, &action);
                                git_status::invalidate_git_cache(None);
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::UndoComplete {
                                        pane_id,
                                        message: msg_undone(),
                                        redo_action: redo,
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "Undo",
                                    localize_error(message),
                                ),
                            ),
                        });
                    }
                    WorkerRequest::Redo { pane_id, action } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match operations::redo_action(&action) {
                            Ok(undo) => {
                                suppress_undo_parents(&watcher_ref, &action);
                                git_status::invalidate_git_cache(None);
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::RedoComplete {
                                        pane_id,
                                        message: msg_redone(),
                                        undo_action: undo,
                                    },
                                );
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "Redo",
                                    localize_error(message),
                                ),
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
                                        WorkerEvent::error("Search", localize_error(message)),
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
                                            WorkerEvent::error(
                                                "DiskUsage",
                                                localize_error(message),
                                            ),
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
                                            WorkerEvent::error(
                                                "Duplicates",
                                                localize_error(message),
                                            ),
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
                        spawn_io(move || match archive::list_zip_entries(&archive_path) {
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
                                WorkerEvent::error("ListArchive", localize_error(message)),
                            ),
                        });
                    }
                    WorkerRequest::ExtractArchive {
                        job_id,
                        archive_path,
                        dest_dir,
                        selected,
                    } => {
                        dispatch_extract_archive(
                            ExtractArchiveDispatch {
                                job_id,
                                archive_path,
                                dest_dir,
                                selected,
                                conflict_policy: ConflictPolicy::Ask,
                            },
                            &job_cancels,
                            &watcher,
                            &ev_tx,
                            &ctx,
                        );
                    }
                    WorkerRequest::ExtractArchiveWithPolicy {
                        job_id,
                        archive_path,
                        dest_dir,
                        selected,
                        conflict_policy,
                    } => {
                        dispatch_extract_archive(
                            ExtractArchiveDispatch {
                                job_id,
                                archive_path,
                                dest_dir,
                                selected,
                                conflict_policy,
                            },
                            &job_cancels,
                            &watcher,
                            &ev_tx,
                            &ctx,
                        );
                    }
                    WorkerRequest::CreateArchive {
                        job_id,
                        sources,
                        dest_zip,
                    } => {
                        let cancel = register_job(&job_cancels, job_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let watcher_ref = Arc::clone(&watcher);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let res = archive::create_zip_with_progress(
                                &sources,
                                &dest_zip,
                                Some(&cancel),
                                |_, _| {},
                            );
                            cancels_ref.lock().unwrap().remove(&job_id);
                            match res {
                                Ok(count) => {
                                    if let Some(parent) = dest_zip.parent() {
                                        suppress_watcher_dirs(&watcher_ref, [parent]);
                                    }
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::ArchiveFinished {
                                            job_id,
                                            message: msg_created_zip(&dest_zip, count),
                                        },
                                    );
                                }
                                Err(message) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::error("CreateArchive", localize_error(message)),
                                ),
                            }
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
                                            WorkerEvent::error(
                                                "CompareDirs",
                                                localize_error(message),
                                            ),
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
                                WorkerEvent::error("ComputeHashes", localize_error(message)),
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
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || {
                            match windows_api::set_file_attributes(&path, attributes) {
                                Ok(()) => {
                                    if let Some(parent) = path.parent() {
                                        suppress_watcher_dirs(&watcher_ref, [parent]);
                                    }
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::AttributesUpdated {
                                            pane_id,
                                            path: path.clone(),
                                            attributes,
                                            error: None,
                                        },
                                    );
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::OperationComplete {
                                            pane_id,
                                            message: msg_attrs_updated(&path),
                                            undo_action: None,
                                        },
                                    );
                                }
                                Err(message) => {
                                    let localized = localize_error(message);
                                    let actual_attrs = windows_api::get_file_attributes(&path)
                                        .unwrap_or(attributes);
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::AttributesUpdated {
                                            pane_id,
                                            path,
                                            attributes: actual_attrs,
                                            error: Some(localized.clone()),
                                        },
                                    );
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::scoped_error(
                                            Some(pane_id),
                                            None,
                                            "SetFileAttributes",
                                            localized,
                                        ),
                                    );
                                }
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
                                    WorkerEvent::error("ComputeDirSize", localize_error(message)),
                                ),
                            }
                        });
                    }
                    WorkerRequest::ComputeMultiDirSizes { request_id, paths } => {
                        let cancel = register_job(&job_cancels, request_id);
                        let cancels_ref = Arc::clone(&job_cancels);
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        rayon::spawn(move || {
                            let mut total_bytes = 0u64;
                            let mut file_count = 0usize;
                            let mut dir_count = 0usize;
                            for p in paths {
                                if cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                let Ok(meta) = fs::symlink_metadata(&p) else {
                                    continue;
                                };
                                if meta.is_dir() {
                                    dir_count += 1;
                                    for entry in walkdir::WalkDir::new(&p)
                                        .follow_links(false)
                                        .into_iter()
                                        .flatten()
                                    {
                                        if cancel.load(Ordering::Relaxed) {
                                            break;
                                        }
                                        if entry.depth() == 0 {
                                            continue;
                                        }
                                        if entry.file_type().is_dir() {
                                            dir_count += 1;
                                        } else if entry.file_type().is_file() {
                                            file_count += 1;
                                            if let Ok(m) = entry.metadata() {
                                                total_bytes = total_bytes.saturating_add(m.len());
                                            }
                                        }
                                    }
                                } else {
                                    file_count += 1;
                                    total_bytes = total_bytes.saturating_add(meta.len());
                                }
                            }
                            cancels_ref.lock().unwrap().remove(&request_id);
                            if !cancel.load(Ordering::Relaxed) {
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::MultiDirSizeComputed {
                                        request_id,
                                        total_bytes,
                                        file_count,
                                        dir_count,
                                    },
                                );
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
                                let total = compute_single_folder_size(&dir, &cancel);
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
                    WorkerRequest::ComputeSingleFolderSize {
                        pane_id,
                        tab_id,
                        path,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let cancel = AtomicBool::new(false);
                            let total_bytes = compute_single_folder_size(&path, &cancel);
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::FolderSizeUpdated {
                                    pane_id,
                                    tab_id,
                                    path,
                                    total_bytes,
                                },
                            );
                        });
                    }
                    WorkerRequest::LoadTreeChildren {
                        parent,
                        show_hidden,
                        show_system,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let cancel = AtomicBool::new(false);
                            let children =
                                scanner::scan_subdirs_only(&parent, show_hidden, show_system, &cancel)
                                    .unwrap_or_default();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::TreeChildrenLoaded { parent, children },
                            );
                        });
                    }
                    WorkerRequest::ListSiblingDirs {
                        pane_id,
                        tab_id,
                        parent,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let show_sys = SHOW_SYSTEM_FILES.load(Ordering::Relaxed);
                        spawn_io(move || {
                            let cancel = AtomicBool::new(false);
                            let siblings =
                                scanner::scan_subdirs_only(&parent, false, show_sys, &cancel)
                                    .unwrap_or_default();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::SiblingDirsLoaded {
                                    pane_id,
                                    tab_id,
                                    parent,
                                    siblings,
                                },
                            );
                        });
                    }
                    WorkerRequest::ListRecycleBin => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || match windows_api::list_recycle_bin() {
                            Ok(items) => {
                                emit(&tx, &ctx_c, WorkerEvent::RecycleBinLoaded { items });
                            }
                            Err(message) => emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::error("ListRecycleBin", localize_error(message)),
                            ),
                        });
                    }
                    WorkerRequest::RestoreRecycleItems { pane_id, paths } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let watcher_ref = Arc::clone(&watcher);
                        spawn_io(move || match windows_api::restore_recycle_items(&paths) {
                            Ok(count) => {
                                let parents: HashSet<PathBuf> = paths
                                    .iter()
                                    .filter_map(|p| p.parent().map(Path::to_path_buf))
                                    .collect();
                                suppress_watcher_dirs(
                                    &watcher_ref,
                                    parents.iter().map(PathBuf::as_path),
                                );
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::OperationComplete {
                                        pane_id,
                                        message: msg_restored_recycle(count),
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
                                WorkerEvent::scoped_error(
                                    Some(pane_id),
                                    None,
                                    "RestoreRecycleItems",
                                    localize_error(message),
                                ),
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
                        spawn_io(move || {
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
                    WorkerRequest::SaveConfigAsync { config } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result = crate::model::save_config(&config);
                            emit(&tx, &ctx_c, WorkerEvent::ConfigSaved { result });
                        });
                    }
                    WorkerRequest::ExportConfig { path, config } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result = config.export_to_path(&path);
                            emit(&tx, &ctx_c, WorkerEvent::ConfigExported { path, result });
                        });
                    }
                    WorkerRequest::ImportConfig { path } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result = AppConfig::import_from_path(&path).map(Box::new);
                            emit(&tx, &ctx_c, WorkerEvent::ConfigImported { path, result });
                        });
                    }
                    WorkerRequest::QuerySystemIntegrationStatus => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let status = to_sys_status(default_handler::query_status());
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::SystemIntegrationStatusLoaded { status },
                            );
                        });
                    }
                    WorkerRequest::InstallDefaultFileManager => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || match default_handler::install_default_file_manager_for_lang(lang) {
                            Ok(st) => {
                                let msg = match lang {
                                    Language::Tr => {
                                        "VeloFM varsayılan Windows dosya gezgini olarak ayarlandı."
                                    }
                                    Language::En => "VeloFM set as default Windows File Manager.",
                                };
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: msg.to_string(),
                                        status: to_sys_status(st),
                                        is_error: false,
                                    },
                                );
                            }
                            Err(err) => {
                                let st = to_sys_status(default_handler::query_status());
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: err,
                                        status: st,
                                        is_error: true,
                                    },
                                );
                            }
                        });
                    }
                    WorkerRequest::UninstallDefaultFileManager => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || match default_handler::uninstall_default_file_manager() {
                            Ok(st) => {
                                let msg = match lang {
                                    Language::Tr => "Windows varsayılan Dosya Gezgini geri yüklendi.",
                                    Language::En => "Restored Windows default File Explorer.",
                                };
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: msg.to_string(),
                                        status: to_sys_status(st),
                                        is_error: false,
                                    },
                                );
                            }
                            Err(err) => {
                                let st = to_sys_status(default_handler::query_status());
                                emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: err,
                                        status: st,
                                        is_error: true,
                                    },
                                );
                            }
                        });
                    }
                    WorkerRequest::ToggleContextMenu {
                        enabled,
                        menu_label: _,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let res = if enabled {
                                let exe = default_handler::install_binary()
                                    .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());
                                default_handler::install_context_menu_for_lang(&exe, lang)
                            } else {
                                default_handler::uninstall_context_menu()
                            };
                            let st = to_sys_status(default_handler::query_status());
                            match res {
                                Ok(()) => {
                                    let msg = match (lang, enabled) {
                                        (Language::Tr, true) => {
                                            "Sağ tık 'VeloFM ile Aç' menüsü eklendi."
                                        }
                                        (Language::Tr, false) => {
                                            "Sağ tık 'VeloFM ile Aç' menüsü kaldırıldı."
                                        }
                                        (Language::En, true) => {
                                            "Added 'Open in VeloFM' Explorer context menu."
                                        }
                                        (Language::En, false) => {
                                            "Removed 'Open in VeloFM' Explorer context menu."
                                        }
                                    };
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::SystemIntegrationActionFinished {
                                            message: msg.to_string(),
                                            status: st,
                                            is_error: false,
                                        },
                                    );
                                }
                                Err(err) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: err,
                                        status: st,
                                        is_error: true,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::CreateStartMenuShortcut => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let exe = default_handler::install_binary()
                                .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());
                            let res = default_handler::create_start_menu_shortcut(&exe);
                            let st = to_sys_status(default_handler::query_status());
                            match res {
                                Ok(_) => {
                                    let msg = match lang {
                                        Language::Tr => "Başlat Menüsü kısayolu oluşturuldu.",
                                        Language::En => "Start Menu shortcut created.",
                                    };
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::SystemIntegrationActionFinished {
                                            message: msg.to_string(),
                                            status: st,
                                            is_error: false,
                                        },
                                    );
                                }
                                Err(err) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::SystemIntegrationActionFinished {
                                        message: err,
                                        status: st,
                                        is_error: true,
                                    },
                                ),
                            }
                        });
                    }
                    WorkerRequest::CheckForUpdates {
                        include_prereleases,
                        manual,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result = crate::platform::updater::check_for_update(include_prereleases);
                            let checked_at_unix = chrono::Utc::now().timestamp();
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::UpdateCheckFinished {
                                    result,
                                    manual,
                                    checked_at_unix,
                                },
                            );
                        });
                    }
                    WorkerRequest::DownloadUpdate { release } => {
                        let cancel = Arc::new(AtomicBool::new(false));
                        {
                            let mut slot = update_cancel.lock().unwrap();
                            if let Some(prev) = slot.replace(Arc::clone(&cancel)) {
                                prev.store(true, Ordering::Relaxed);
                            }
                        }
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let mut last_emit = std::time::Instant::now();
                            let mut last_bytes = 0u64;
                            let res = crate::platform::updater::download_and_stage_update(
                                &release,
                                &cancel,
                                |downloaded, total| {
                                    let elapsed_ok = last_emit.elapsed().as_millis() >= 80;
                                    let delta_ok = downloaded.saturating_sub(last_bytes) >= 128 * 1024;
                                    let done_ok = total.is_some_and(|t| downloaded >= t);
                                    if downloaded == 0 || elapsed_ok || delta_ok || done_ok {
                                        last_emit = std::time::Instant::now();
                                        last_bytes = downloaded;
                                        emit(
                                            &tx,
                                            &ctx_c,
                                            WorkerEvent::UpdateDownloadProgress {
                                                downloaded_bytes: downloaded,
                                                total_bytes: total,
                                            },
                                        );
                                    }
                                },
                                || {
                                    emit(&tx, &ctx_c, WorkerEvent::UpdateVerifying);
                                },
                            );
                            match res {
                                Ok(staged) => emit(
                                    &tx,
                                    &ctx_c,
                                    WorkerEvent::UpdateReadyToInstall {
                                        release: staged.release,
                                        staged_exe: staged.staged_exe,
                                        verified_sha256: staged.verified_sha256,
                                    },
                                ),
                                Err(message) => {
                                    let cancelled = cancel.load(Ordering::Relaxed);
                                    emit(
                                        &tx,
                                        &ctx_c,
                                        WorkerEvent::UpdateFailed { message, cancelled },
                                    );
                                }
                            }
                        });
                    }
                    WorkerRequest::CancelUpdateDownload => {
                        if let Some(flag) = update_cancel.lock().unwrap().as_ref() {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                    WorkerRequest::CancelJob { job_id } => {
                        if let Some(flag) = job_cancels.lock().unwrap().get(&job_id) {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                    WorkerRequest::MapNetworkDrive {
                        request_id,
                        drive_letter,
                        remote_path,
                        username,
                        password,
                        persistent,
                        open_after_connect,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let mapped_path = crate::platform::network::map_network_drive(
                                drive_letter.as_deref(),
                                &remote_path,
                                username.as_deref(),
                                password.as_deref(),
                                persistent,
                            );
                            if mapped_path.is_ok() {
                                windows_api::invalidate_drives_cache();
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
                            }
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::NetworkDriveMapped {
                                    request_id,
                                    mapped_path,
                                    open_after_connect,
                                },
                            );
                        });
                    }
                    WorkerRequest::DisconnectNetworkDrive { target, force } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result =
                                crate::platform::network::disconnect_network_drive(&target, force);
                            if result.is_ok() {
                                windows_api::invalidate_drives_cache();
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
                            }
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::NetworkDriveDisconnected { target, result },
                            );
                        });
                    }
                    WorkerRequest::DiscoverLanHosts { request_id } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let hosts = crate::platform::network::discover_lan_hosts(
                                std::time::Duration::from_secs(4),
                            );
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::LanHostsDiscovered { request_id, hosts },
                            );
                        });
                    }
                    WorkerRequest::EnumerateServerShares { request_id, server } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let shares = crate::platform::network::enumerate_server_shares(&server);
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::ServerSharesListed {
                                    request_id,
                                    server,
                                    shares,
                                },
                            );
                        });
                    }
                    WorkerRequest::TestNetworkConnection {
                        request_id,
                        protocol,
                        host,
                        port,
                        remote_path,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let result = crate::platform::network::test_connection(
                                protocol,
                                &host,
                                port,
                                &remote_path,
                            );
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::NetworkTestCompleted { request_id, result },
                            );
                        });
                    }
                    WorkerRequest::RemoteListDir {
                        request_id,
                        protocol,
                        host,
                        port,
                        username,
                        password,
                        remote_dir,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        spawn_io(move || {
                            let entries = crate::platform::remote_fs::remote_list(
                                protocol,
                                &host,
                                port,
                                &username,
                                &password,
                                &remote_dir,
                            );
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RemoteDirListed {
                                    request_id,
                                    remote_dir,
                                    entries,
                                },
                            );
                        });
                    }
                    WorkerRequest::RemoteDownload {
                        request_id,
                        protocol,
                        host,
                        port,
                        username,
                        password,
                        remote_file,
                        local_dest,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let res = crate::platform::remote_fs::remote_download(
                                protocol,
                                &host,
                                port,
                                &username,
                                &password,
                                &remote_file,
                                &local_dest,
                            )
                            .map(|bytes| match lang {
                                Language::Tr => format!(
                                    "İndirildi: {} ({})",
                                    local_dest.display(),
                                    crate::model::format_bytes(bytes)
                                ),
                                Language::En => format!(
                                    "Downloaded {} ({})",
                                    local_dest.display(),
                                    crate::model::format_bytes(bytes)
                                ),
                            });
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RemoteOpFinished {
                                    request_id,
                                    message: res,
                                },
                            );
                        });
                    }
                    WorkerRequest::RemoteUpload {
                        request_id,
                        protocol,
                        host,
                        port,
                        username,
                        password,
                        local_file,
                        remote_dest,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let res = crate::platform::remote_fs::remote_upload(
                                protocol,
                                &host,
                                port,
                                &username,
                                &password,
                                &local_file,
                                &remote_dest,
                            )
                            .map(|bytes| match lang {
                                Language::Tr => format!(
                                    "Yüklendi: {remote_dest} ({})",
                                    crate::model::format_bytes(bytes)
                                ),
                                Language::En => format!(
                                    "Uploaded {remote_dest} ({})",
                                    crate::model::format_bytes(bytes)
                                ),
                            });
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RemoteOpFinished {
                                    request_id,
                                    message: res,
                                },
                            );
                        });
                    }
                    WorkerRequest::RemoteMkdir {
                        request_id,
                        protocol,
                        host,
                        port,
                        username,
                        password,
                        remote_path,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let res = crate::platform::remote_fs::remote_mkdir(
                                protocol,
                                &host,
                                port,
                                &username,
                                &password,
                                &remote_path,
                            )
                            .map(|()| match lang {
                                Language::Tr => format!("Uzak klasör oluşturuldu: {remote_path}"),
                                Language::En => format!("Created remote folder: {remote_path}"),
                            });
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RemoteOpFinished {
                                    request_id,
                                    message: res,
                                },
                            );
                        });
                    }
                    WorkerRequest::RemoteDelete {
                        request_id,
                        protocol,
                        host,
                        port,
                        username,
                        password,
                        remote_path,
                        is_dir,
                    } => {
                        let tx = ev_tx.clone();
                        let ctx_c = ctx.clone();
                        let lang = worker_language();
                        spawn_io(move || {
                            let res = crate::platform::remote_fs::remote_delete(
                                protocol,
                                &host,
                                port,
                                &username,
                                &password,
                                &remote_path,
                                is_dir,
                            )
                            .map(|()| match lang {
                                Language::Tr => format!("Uzak öğe silindi: {remote_path}"),
                                Language::En => format!("Deleted remote item: {remote_path}"),
                            });
                            emit(
                                &tx,
                                &ctx_c,
                                WorkerEvent::RemoteOpFinished {
                                    request_id,
                                    message: res,
                                },
                            );
                        });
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
