use crate::fs_core::scanner::natural_cmp;
use crate::fs_core::{spawn_worker_runtime, WorkerHandle};
use crate::model::{
    load_config, save_config, tr, ActiveTool, AppConfig, CliOptions, ConflictAction, DriveInfo,
    FileEntry, PreviewData, SortColumn, SortDirection, TabSnapshot, TagColor, TransferJob,
    TransferKind, TransferState, UndoAction, WorkerEvent, WorkerRequest, WorkspaceSnapshot,
};
use crate::platform::windows_api;
use crate::tools::{batch_rename, search};
use crate::ui::theme::{apply_theme, install_system_fonts, ThemePalette};
use crate::ui::{
    command_palette, modals, pane, power_panels, preview_panel, shared_state, sidebar, status_bar,
    terminal_drawer, toolbar, ActiveModal, InlineCreateState, InlineRenameState, PaneState,
    PowerToolState, TabState, TerminalDrawerState, UiAction, UiContextSnapshot,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Key, Modifiers, ViewportCommand};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Root `eframe::App` state for VeloFM.
pub struct VeloApp {
    pub config: AppConfig,
    pub palette: ThemePalette,
    pub workers: WorkerHandle,
    pub left_pane: PaneState,
    pub right_pane: PaneState,
    pub active_pane: usize,
    pub drives: Vec<DriveInfo>,
    pub known_folders: Vec<(String, PathBuf)>,
    pub transfers: Vec<TransferJob>,
    pub undo_stack: Vec<UndoAction>,
    pub redo_stack: Vec<UndoAction>,
    pub preview: Option<PreviewData>,
    pub tools: PowerToolState,
    pub modal: Option<ActiveModal>,
    pub terminal: TerminalDrawerState,
    pub status_message: Option<String>,
    // Runtime tracking
    next_id: u64,
    latest_preview_req: u64,
    scan_started: [Option<Instant>; 2],
    closed_tabs: Vec<PathBuf>,
    dwm_applied_once: bool,
    tree_tx: Sender<(PathBuf, Vec<PathBuf>)>,
    tree_rx: Receiver<(PathBuf, Vec<PathBuf>)>,
    // Automated screenshot QA state
    screenshot_path: Option<PathBuf>,
    screenshot_frames_left: u8,
    screenshot_requested: bool,
    pending_select_file: Option<PathBuf>,
}

impl VeloApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: CliOptions) -> Self {
        configure_fonts(&cc.egui_ctx);

        let mut config = load_config();
        if let Some(lang) = cli.lang {
            config.language = lang;
        }
        if let Some(theme) = cli.theme {
            config.theme = theme;
        }
        if cli.dual_pane {
            config.dual_pane = true;
        }
        if cli.preview {
            config.show_preview = true;
        }

        let palette = apply_theme(&cc.egui_ctx, config.theme, config.density);
        let workers = spawn_worker_runtime(cc.egui_ctx.clone());
        let (tree_tx, tree_rx) = unbounded();

        let raw_start_dir = cli
            .dir
            .filter(|p| p.exists())
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("C:\\"));
        let start_dir = normalize_win_path(&raw_start_dir);

        let left_pane = PaneState::new(0, start_dir.clone(), config.default_view_mode);
        let right_pane = PaneState::new(1, start_dir.clone(), config.default_view_mode);

        let mut tools = PowerToolState {
            dup_min_size_kb: 1,
            dup_roots: vec![start_dir.clone()],
            archive_extract_dest: start_dir.clone(),
            diff_recursive: true,
            ..Default::default()
        };
        let mut modal = None;
        let mut next_id = 10u64;
        if cli.open_recycle_bin {
            modal = Some(ActiveModal::RecycleBin {
                items: Vec::new(),
                selected: HashSet::new(),
                filter: String::new(),
                loading: true,
            });
            let _ = workers.tx.send(WorkerRequest::ListRecycleBin);
        } else if let Some(tool) = cli.open_tool {
            match tool {
                ActiveTool::Settings => modal = Some(ActiveModal::Settings),
                ActiveTool::Treemap => {
                    tools.active_tool = Some(ActiveTool::Treemap);
                    let job_id = next_id;
                    next_id += 1;
                    tools.treemap_scanning = true;
                    tools.treemap_job_id = Some(job_id);
                    let _ = workers.tx.send(WorkerRequest::ScanDiskUsage {
                        job_id,
                        root: start_dir.clone(),
                    });
                }
                ActiveTool::DirDiff => {
                    tools.active_tool = Some(ActiveTool::DirDiff);
                    let job_id = next_id;
                    next_id += 1;
                    tools.diff_running = true;
                    let _ = workers.tx.send(WorkerRequest::CompareDirs {
                        job_id,
                        left: left_pane.current_tab().path.clone(),
                        right: right_pane.current_tab().path.clone(),
                        recursive: tools.diff_recursive,
                        verify_hash: tools.diff_verify_hash,
                    });
                }
                other => tools.active_tool = Some(other),
            }
        }

        // Kick off initial async directory scan and drive enumeration.
        let _ = workers.tx.send(WorkerRequest::RefreshDrives);
        let _ = workers.tx.send(WorkerRequest::ScanDir {
            pane_id: 0,
            tab_id: left_pane.current_tab().id,
            path: start_dir.clone(),
            show_hidden: config.show_hidden,
        });
        if config.dual_pane {
            let _ = workers.tx.send(WorkerRequest::ScanDir {
                pane_id: 1,
                tab_id: right_pane.current_tab().id,
                path: start_dir,
                show_hidden: config.show_hidden,
            });
        }

        let now = Instant::now();
        Self {
            config,
            palette,
            workers,
            left_pane,
            right_pane,
            active_pane: 0,
            drives: Vec::new(),
            known_folders: Vec::new(),
            transfers: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preview: None,
            tools,
            modal,
            terminal: TerminalDrawerState {
                height: 180.0,
                ..Default::default()
            },
            status_message: None,
            next_id,
            latest_preview_req: 0,
            scan_started: [Some(now), None],
            closed_tabs: Vec::new(),
            dwm_applied_once: false,
            tree_tx,
            tree_rx,
            screenshot_path: cli.screenshot,
            screenshot_frames_left: 12,
            screenshot_requested: false,
            pending_select_file: cli.select_file,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn step_quick_look_selection(&mut self, delta: isize) -> Option<PathBuf> {
        let current = match &self.modal {
            Some(ActiveModal::QuickLook(p)) => Some(p.clone()),
            _ => None,
        };
        let tab = self.active_pane_mut().current_tab_mut();
        if tab.filtered_indices.is_empty() {
            return None;
        }
        let len = tab.filtered_indices.len();
        let cur_vis = current
            .and_then(|p| {
                tab.filtered_indices
                    .iter()
                    .position(|&idx| tab.entries[idx].path == p)
            })
            .or(tab.cursor_index)
            .unwrap_or(0);
        let next_vis = if delta >= 0 {
            (cur_vis + delta as usize) % len
        } else {
            (cur_vis + len - ((-delta) as usize % len)) % len
        };
        let next_path = tab.entries[tab.filtered_indices[next_vis]].path.clone();
        tab.selected.clear();
        tab.selected.insert(next_path.clone());
        tab.cursor_index = Some(next_vis);
        tab.anchor_index = Some(next_vis);
        Some(next_path)
    }

    fn pane_mut(&mut self, pane_id: usize) -> &mut PaneState {
        if pane_id == 0 {
            &mut self.left_pane
        } else {
            &mut self.right_pane
        }
    }

    fn pane_ref(&self, pane_id: usize) -> &PaneState {
        if pane_id == 0 {
            &self.left_pane
        } else {
            &self.right_pane
        }
    }

    fn active_pane_mut(&mut self) -> &mut PaneState {
        self.pane_mut(self.active_pane)
    }

    fn active_pane_ref(&self) -> &PaneState {
        self.pane_ref(self.active_pane)
    }

    fn trigger_scan(&mut self, pane_id: usize) {
        let show_hidden = self.config.show_hidden;
        let tab = self.pane_mut(pane_id).current_tab_mut();
        tab.loading = true;
        tab.error = None;
        let tab_id = tab.id;
        let path = tab.path.clone();
        if pane_id < 2 {
            self.scan_started[pane_id] = Some(Instant::now());
        }
        let _ = self.workers.tx.send(WorkerRequest::ScanDir {
            pane_id,
            tab_id,
            path,
            show_hidden,
        });
    }

    fn navigate_pane(&mut self, pane_id: usize, target: PathBuf, record_history: bool) {
        let prev_path = self.pane_ref(pane_id).current_tab().path.clone();
        if prev_path == target {
            self.trigger_scan(pane_id);
            return;
        }
        {
            let pane = self.pane_mut(pane_id);
            let tab = pane.current_tab_mut();
            if record_history {
                tab.back_history.push(prev_path);
                tab.forward_history.clear();
            }
            tab.path = target.clone();
            tab.title = dir_title(&target);
            tab.selected.clear();
            tab.anchor_index = None;
            tab.cursor_index = None;
            pane.address_input = target.display().to_string();
        }
        if !self.config.recent_paths.contains(&target) {
            self.config.recent_paths.push(target.clone());
            if self.config.recent_paths.len() > 24 {
                self.config.recent_paths.remove(0);
            }
        }
        self.trigger_scan(pane_id);
    }

    fn request_preview_for(&mut self, path: PathBuf) {
        let req_id = self.alloc_id();
        self.latest_preview_req = req_id;
        let _ = self.workers.tx.send(WorkerRequest::LoadPreview {
            request_id: req_id,
            path,
            max_bytes: 512 * 1024,
        });
    }

    fn drain_worker_events(&mut self, ctx: &egui::Context) {
        // Drain lazy directory tree children
        while let Ok((parent, dirs)) = self.tree_rx.try_recv() {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            g.tree_loading.remove(&parent);
            g.tree_children.insert(parent, dirs);
        }

        let active_tag_filter = {
            let shared = shared_state(ctx);
            let g = shared.lock().unwrap();
            g.active_tag_filter
        };

        while let Ok(ev) = self.workers.rx.try_recv() {
            match ev {
                WorkerEvent::DrivesLoaded {
                    drives,
                    known_folders,
                } => {
                    self.drives = drives;
                    self.known_folders = known_folders;
                    let mut pool: Vec<PathBuf> = self.drives.iter().map(|d| d.path.clone()).collect();
                    pool.extend(self.known_folders.iter().map(|(_, p)| p.clone()));
                    pool.extend(self.config.recent_paths.iter().cloned());
                    let shared = shared_state(ctx);
                    shared.lock().unwrap().autocomplete_paths = pool;
                }
                WorkerEvent::DirLoaded {
                    pane_id,
                    tab_id,
                    path,
                    mut entries,
                    git_branch,
                } => {
                    if pane_id < 2 {
                        if let Some(started) = self.scan_started[pane_id].take() {
                            let ms = started.elapsed().as_secs_f32() * 1000.0;
                            let shared = shared_state(ctx);
                            shared.lock().unwrap().scan_latency_ms[pane_id] = Some(ms);
                        }
                    }

                    for e in &mut entries {
                        if let Some(tag) = self.config.tags.get(&e.path) {
                            e.tag = Some(*tag);
                        }
                    }

                    let folders_first = self.config.folders_first;
                    let is_active_pane = pane_id == self.active_pane;
                    let mut first_preview_candidate: Option<PathBuf> = None;
                    let mut selected_initial: Option<PathBuf> = None;
                    let pending_sel = self.pending_select_file.clone();

                    {
                        let pane = self.pane_mut(pane_id);
                        if !pane.address_editing && pane.current_tab().id == tab_id {
                            pane.address_input = path.display().to_string();
                        }
                        if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.path = path.clone();
                            tab.title = dir_title(&path);
                            tab.entries = entries;
                            tab.git_branch = git_branch;
                            tab.loading = false;
                            tab.error = None;
                            sort_and_filter_tab(tab, folders_first, active_tag_filter);
                            if let Some(ref target_sel) = pending_sel {
                                if let Some(vis_pos) = tab
                                    .filtered_indices
                                    .iter()
                                    .position(|&idx| tab.entries[idx].path == *target_sel)
                                {
                                    tab.selected.clear();
                                    tab.selected.insert(target_sel.clone());
                                    tab.anchor_index = Some(vis_pos);
                                    tab.cursor_index = Some(vis_pos);
                                    selected_initial = Some(target_sel.clone());
                                }
                            }
                            if let Some(&first_idx) = tab.filtered_indices.first() {
                                first_preview_candidate = Some(tab.entries[first_idx].path.clone());
                            }
                        }
                    }

                    if selected_initial.is_some() {
                        self.pending_select_file = None;
                        if is_active_pane && self.config.show_preview {
                            if let Some(sel) = selected_initial {
                                self.request_preview_for(sel);
                            }
                        }
                    } else if is_active_pane && self.config.show_preview && self.preview.is_none() {
                        if let Some(p) = first_preview_candidate {
                            self.request_preview_for(p);
                        }
                    }

                    if is_active_pane && self.tools.active_tool == Some(ActiveTool::BatchRename) {
                        let tab = self.active_pane_ref().current_tab();
                        let targets = selected_or_all_entries(tab);
                        self.tools.rename_previews = batch_rename::preview_batch_rename(
                            &targets,
                            std::slice::from_ref(&self.tools.rename_rules),
                        );
                    }
                }
                WorkerEvent::GitStatusUpdated {
                    pane_id,
                    path,
                    branch,
                    statuses,
                } => {
                    let pane = self.pane_mut(pane_id);
                    for tab in &mut pane.tabs {
                        if tab.path == path {
                            tab.git_branch = branch.clone();
                            for entry in &mut tab.entries {
                                if let Some(st) = statuses.get(&entry.path) {
                                    entry.git_status = Some(*st);
                                }
                            }
                        }
                    }
                }
                WorkerEvent::DirChanged { pane_id, path } => {
                    if self.pane_ref(pane_id).current_tab().path == path {
                        self.trigger_scan(pane_id);
                    }
                }
                WorkerEvent::PreviewLoaded { request_id, data } => {
                    if request_id == self.latest_preview_req || self.preview.is_none() {
                        self.preview = Some(data);
                    }
                }
                WorkerEvent::TransferProgress { job } => {
                    if let Some(existing) = self.transfers.iter_mut().find(|j| j.id == job.id) {
                        *existing = job;
                    } else {
                        self.transfers.push(job);
                    }
                }
                WorkerEvent::TransferConflict { conflict } => {
                    self.modal = Some(ActiveModal::TransferConflict {
                        conflict,
                        apply_to_all: false,
                    });
                }
                WorkerEvent::TransferFinished {
                    job_id,
                    undo_action,
                    error,
                } => {
                    if let Some(existing) = self.transfers.iter_mut().find(|j| j.id == job_id) {
                        existing.state = if error.is_some() {
                            TransferState::Failed
                        } else {
                            TransferState::Completed
                        };
                    }
                    if let Some(undo) = undo_action {
                        self.undo_stack.push(undo);
                        self.redo_stack.clear();
                    }
                    if let Some(err) = error {
                        self.status_message = Some(err);
                    }
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                }
                WorkerEvent::OperationComplete {
                    pane_id,
                    message,
                    undo_action,
                } => {
                    self.status_message = Some(message);
                    if let Some(undo) = undo_action {
                        self.undo_stack.push(undo);
                        self.redo_stack.clear();
                    }
                    self.trigger_scan(pane_id);
                    if self.config.dual_pane {
                        let other = 1 - pane_id;
                        self.trigger_scan(other);
                    }
                }
                WorkerEvent::UndoComplete {
                    pane_id,
                    message,
                    redo_action,
                } => {
                    self.status_message = Some(message);
                    if let Some(redo) = redo_action {
                        self.redo_stack.push(redo);
                    }
                    self.trigger_scan(pane_id);
                    if self.config.dual_pane {
                        self.trigger_scan(1 - pane_id);
                    }
                }
                WorkerEvent::RedoComplete {
                    pane_id,
                    message,
                    undo_action,
                } => {
                    self.status_message = Some(message);
                    if let Some(undo) = undo_action {
                        self.undo_stack.push(undo);
                    }
                    self.trigger_scan(pane_id);
                    if self.config.dual_pane {
                        self.trigger_scan(1 - pane_id);
                    }
                }
                WorkerEvent::DirSizeComputed {
                    path,
                    total_bytes,
                    file_count,
                    dir_count,
                    ..
                } => {
                    if let Some(ActiveModal::Properties {
                        entry,
                        dir_stats,
                        computing_dir_size,
                        ..
                    }) = &mut self.modal
                    {
                        if entry.path == path {
                            *dir_stats = Some((total_bytes, file_count, dir_count));
                            *computing_dir_size = false;
                        }
                    }
                }
                WorkerEvent::RecycleBinLoaded { items } => {
                    if let Some(ActiveModal::RecycleBin {
                        items: slot,
                        loading,
                        ..
                    }) = &mut self.modal
                    {
                        *slot = items;
                        *loading = false;
                    }
                }
                WorkerEvent::SearchHit { job_id, hit } => {
                    if self.tools.search_job_id == Some(job_id) {
                        self.tools.search_hits.push(hit);
                    }
                }
                WorkerEvent::SearchFinished { job_id, total_hits } => {
                    if self.tools.search_job_id == Some(job_id) {
                        self.tools.search_running = false;
                        self.status_message = Some(format!("Search finished: {total_hits} hit(s)"));
                    }
                }
                WorkerEvent::DiskUsageFinished { job_id, root } => {
                    if self.tools.treemap_job_id == Some(job_id) {
                        self.tools.treemap_focus_path = Some(root.path.clone());
                        self.tools.treemap_root = Some(root);
                        self.tools.treemap_scanning = false;
                    }
                }
                WorkerEvent::DuplicatesProgress {
                    job_id,
                    stage,
                    processed,
                    total,
                } => {
                    if self.tools.dup_job_id == Some(job_id) {
                        self.tools.dup_stage = stage;
                        self.tools.dup_progress = (processed, total);
                    }
                }
                WorkerEvent::DuplicatesFinished { job_id, groups } => {
                    if self.tools.dup_job_id == Some(job_id) {
                        self.tools.dup_groups = groups;
                        self.tools.dup_scanning = false;
                    }
                }
                WorkerEvent::ArchiveListed {
                    archive_path,
                    entries,
                    ..
                } => {
                    self.tools.archive_path = Some(archive_path);
                    self.tools.archive_entries = entries;
                }
                WorkerEvent::ArchiveFinished { message, .. } => {
                    self.status_message = Some(message);
                    self.trigger_scan(self.active_pane);
                }
                WorkerEvent::DirDiffFinished { items, .. } => {
                    self.tools.diff_items = items;
                    self.tools.diff_running = false;
                }
                WorkerEvent::HashesComputed { hashes, .. } => {
                    if let Some(ActiveModal::Properties {
                        entry,
                        hashes: slot,
                        computing_hashes,
                        ..
                    }) = &mut self.modal
                    {
                        if entry.path == hashes.path {
                            *slot = Some(hashes);
                            *computing_hashes = false;
                        }
                    }
                }
                WorkerEvent::TerminalOutput {
                    command,
                    output,
                    is_error,
                    ..
                } => {
                    self.terminal.log.push((command, output, is_error));
                    self.terminal.running = false;
                }
                WorkerEvent::Error { context, message } => {
                    self.status_message = Some(format!("{context}: {message}"));
                    if context == "ScanDir" {
                        for p in [&mut self.left_pane, &mut self.right_pane] {
                            let tab = p.current_tab_mut();
                            if tab.loading {
                                tab.loading = false;
                                tab.error = Some(message.clone());
                            }
                        }
                    } else if context == "Search" {
                        self.tools.search_running = false;
                    } else if context == "DiskUsage" {
                        self.tools.treemap_scanning = false;
                    } else if context == "Duplicates" {
                        self.tools.dup_scanning = false;
                    } else if context == "CompareDirs" {
                        self.tools.diff_running = false;
                    }
                }
            }
        }
    }

    fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        let active_tag_filter = {
            let shared = shared_state(ctx);
            let g = shared.lock().unwrap();
            g.active_tag_filter
        };

        for action in actions {
            match action {
                UiAction::Navigate { pane_id, path } => {
                    self.active_pane = pane_id;
                    self.navigate_pane(pane_id, path, true);
                }
                UiAction::NavigateBack(pane_id) => {
                    let prev = self.pane_mut(pane_id).current_tab_mut().back_history.pop();
                    if let Some(path) = prev {
                        let curr = self.pane_ref(pane_id).current_tab().path.clone();
                        self.pane_mut(pane_id)
                            .current_tab_mut()
                            .forward_history
                            .push(curr);
                        self.navigate_pane(pane_id, path, false);
                    }
                }
                UiAction::NavigateForward(pane_id) => {
                    let next = self
                        .pane_mut(pane_id)
                        .current_tab_mut()
                        .forward_history
                        .pop();
                    if let Some(path) = next {
                        let curr = self.pane_ref(pane_id).current_tab().path.clone();
                        self.pane_mut(pane_id)
                            .current_tab_mut()
                            .back_history
                            .push(curr);
                        self.navigate_pane(pane_id, path, false);
                    }
                }
                UiAction::NavigateUp(pane_id) => {
                    if let Some(parent) = self.pane_ref(pane_id).current_tab().path.parent() {
                        self.navigate_pane(pane_id, parent.to_path_buf(), true);
                    }
                }
                UiAction::RefreshPane(pane_id) => {
                    self.trigger_scan(pane_id);
                    let _ = self.workers.tx.send(WorkerRequest::RefreshDrives);
                }
                UiAction::FocusPane(pane_id) => {
                    self.active_pane = pane_id;
                }
                UiAction::NewTab(pane_id) => {
                    let id = self.alloc_id();
                    let vm = self.config.default_view_mode;
                    let cur_path = self.pane_ref(pane_id).current_tab().path.clone();
                    let pane = self.pane_mut(pane_id);
                    pane.tabs.push(TabState::new(id, cur_path, vm));
                    pane.active_tab = pane.tabs.len() - 1;
                    self.trigger_scan(pane_id);
                }
                UiAction::CloseTab { pane_id, tab_idx } => {
                    let removed_path = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 && tab_idx < pane.tabs.len() {
                            let removed = pane.tabs.remove(tab_idx);
                            if pane.active_tab >= pane.tabs.len() {
                                pane.active_tab = pane.tabs.len() - 1;
                            }
                            let addr = pane.current_tab().path.display().to_string();
                            pane.address_input = addr;
                            Some(removed.path)
                        } else {
                            None
                        }
                    };
                    if let Some(p) = removed_path {
                        self.closed_tabs.push(p);
                    }
                }
                UiAction::CloseActiveTab(pane_id) => {
                    let active_idx = self.pane_ref(pane_id).active_tab;
                    let removed_path = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 && active_idx < pane.tabs.len() {
                            let removed = pane.tabs.remove(active_idx);
                            if pane.active_tab >= pane.tabs.len() {
                                pane.active_tab = pane.tabs.len() - 1;
                            }
                            let addr = pane.current_tab().path.display().to_string();
                            pane.address_input = addr;
                            Some(removed.path)
                        } else {
                            None
                        }
                    };
                    if let Some(p) = removed_path {
                        self.closed_tabs.push(p);
                    }
                }
                UiAction::SelectTab { pane_id, tab_idx } => {
                    let pane = self.pane_mut(pane_id);
                    if tab_idx < pane.tabs.len() {
                        pane.active_tab = tab_idx;
                        let addr = pane.current_tab().path.display().to_string();
                        pane.address_input = addr;
                    }
                }
                UiAction::NextTab(pane_id) => {
                    let pane = self.pane_mut(pane_id);
                    if pane.tabs.len() > 1 {
                        pane.active_tab = (pane.active_tab + 1) % pane.tabs.len();
                        pane.address_input = pane.current_tab().path.display().to_string();
                    }
                }
                UiAction::PrevTab(pane_id) => {
                    let pane = self.pane_mut(pane_id);
                    if pane.tabs.len() > 1 {
                        pane.active_tab = if pane.active_tab == 0 {
                            pane.tabs.len() - 1
                        } else {
                            pane.active_tab - 1
                        };
                        pane.address_input = pane.current_tab().path.display().to_string();
                    }
                }
                UiAction::ReopenClosedTab(pane_id) => {
                    if let Some(path) = self.closed_tabs.pop() {
                        let id = self.alloc_id();
                        let vm = self.config.default_view_mode;
                        let pane = self.pane_mut(pane_id);
                        pane.tabs.push(TabState::new(id, path, vm));
                        pane.active_tab = pane.tabs.len() - 1;
                        self.trigger_scan(pane_id);
                    }
                }
                UiAction::SetFilter { pane_id, text } => {
                    let folders_first = self.config.folders_first;
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.filter_text = text;
                    sort_and_filter_tab(tab, folders_first, active_tag_filter);
                }
                UiAction::SetSort { pane_id, col } => {
                    let folders_first = self.config.folders_first;
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    if tab.sort_column == col {
                        tab.sort_direction = tab.sort_direction.toggle();
                    } else {
                        tab.sort_column = col;
                        tab.sort_direction = SortDirection::Ascending;
                    }
                    sort_and_filter_tab(tab, folders_first, active_tag_filter);
                }
                UiAction::SetViewMode { pane_id, mode } => {
                    self.pane_mut(pane_id).current_tab_mut().view_mode = mode;
                    self.config.default_view_mode = mode;
                }
                UiAction::SelectEntry {
                    pane_id,
                    path,
                    ctrl,
                    shift,
                } => {
                    let preview_enabled = self.config.show_preview
                        || matches!(self.modal, Some(ActiveModal::QuickLook(_)));
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    let clicked_vis_idx = tab
                        .filtered_indices
                        .iter()
                        .position(|&idx| tab.entries[idx].path == path);

                    if shift {
                        if let (Some(anchor), Some(curr)) = (tab.anchor_index, clicked_vis_idx) {
                            let (lo, hi) = if anchor <= curr {
                                (anchor, curr)
                            } else {
                                (curr, anchor)
                            };
                            if !ctrl {
                                tab.selected.clear();
                            }
                            for &ei in &tab.filtered_indices[lo..=hi] {
                                tab.selected.insert(tab.entries[ei].path.clone());
                            }
                            tab.cursor_index = Some(curr);
                        } else {
                            tab.selected.insert(path.clone());
                            tab.anchor_index = clicked_vis_idx;
                            tab.cursor_index = clicked_vis_idx;
                        }
                    } else if ctrl {
                        if !tab.selected.remove(&path) {
                            tab.selected.insert(path.clone());
                        }
                        tab.anchor_index = clicked_vis_idx;
                        tab.cursor_index = clicked_vis_idx;
                    } else {
                        tab.selected.clear();
                        tab.selected.insert(path.clone());
                        tab.anchor_index = clicked_vis_idx;
                        tab.cursor_index = clicked_vis_idx;
                    }

                    if preview_enabled {
                        self.request_preview_for(path);
                    }
                }
                UiAction::SelectAll(pane_id) => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.selected.clear();
                    for &idx in &tab.filtered_indices {
                        tab.selected.insert(tab.entries[idx].path.clone());
                    }
                }
                UiAction::ClearSelection(pane_id) => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.selected.clear();
                    tab.anchor_index = None;
                    tab.cursor_index = None;
                }
                UiAction::OpenEntry { pane_id, path } => {
                    if path.is_dir() {
                        self.navigate_pane(pane_id, path, true);
                    } else if let Err(e) = windows_api::shell_open(&path) {
                        self.status_message = Some(e);
                    }
                }
                UiAction::OpenWith(path) => {
                    if let Err(e) = windows_api::shell_open_with(&path) {
                        self.status_message = Some(e);
                    }
                }
                UiAction::RunAsAdmin(path) => {
                    if let Err(e) = windows_api::shell_run_as_admin(&path) {
                        self.status_message = Some(e);
                    }
                }
                UiAction::OpenInTerminal(dir) => {
                    self.terminal.open = true;
                    let cmd = format!("Set-Location -LiteralPath '{}'", dir.display());
                    let req_id = self.alloc_id();
                    self.terminal.running = true;
                    let _ = self.workers.tx.send(WorkerRequest::RunTerminalCommand {
                        request_id: req_id,
                        cwd: dir,
                        command: cmd,
                    });
                }
                UiAction::OpenInVsCode(path) => {
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "code", &path.display().to_string()])
                        .spawn();
                }
                UiAction::RevealInExplorer(path) => {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{}", path.display()))
                        .spawn();
                }
                UiAction::OpenRecycleBin => {
                    self.modal = Some(ActiveModal::RecycleBin {
                        items: Vec::new(),
                        selected: HashSet::new(),
                        filter: String::new(),
                        loading: true,
                    });
                    let _ = self.workers.tx.send(WorkerRequest::ListRecycleBin);
                }
                UiAction::RefreshRecycleBin => {
                    if let Some(ActiveModal::RecycleBin { loading, .. }) = &mut self.modal {
                        *loading = true;
                    }
                    let _ = self.workers.tx.send(WorkerRequest::ListRecycleBin);
                }
                UiAction::RestoreRecycleItems(paths) => {
                    if !paths.is_empty() {
                        if let Some(ActiveModal::RecycleBin { loading, .. }) = &mut self.modal {
                            *loading = true;
                        }
                        let _ = self.workers.tx.send(WorkerRequest::RestoreRecycleItems {
                            pane_id: self.active_pane,
                            paths,
                        });
                    }
                }
                UiAction::EmptyRecycleBin => {
                    if let Err(e) = windows_api::empty_recycle_bin() {
                        self.status_message = Some(e);
                    } else {
                        self.status_message = Some("Recycle Bin emptied".to_string());
                        if let Some(ActiveModal::RecycleBin {
                            items,
                            selected,
                            loading,
                            ..
                        }) = &mut self.modal
                        {
                            items.clear();
                            selected.clear();
                            *loading = false;
                        }
                    }
                }
                UiAction::CopySelected(pane_id) => {
                    let paths = selected_paths_for(self.pane_ref(pane_id));
                    if !paths.is_empty() {
                        match windows_api::clipboard_set_files(&paths, false) {
                            Ok(()) => {
                                self.status_message = Some(format!("Copied {} item(s)", paths.len()));
                            }
                            Err(e) => self.status_message = Some(e),
                        }
                    }
                }
                UiAction::CutSelected(pane_id) => {
                    let paths = selected_paths_for(self.pane_ref(pane_id));
                    if !paths.is_empty() {
                        match windows_api::clipboard_set_files(&paths, true) {
                            Ok(()) => {
                                self.status_message = Some(format!("Cut {} item(s)", paths.len()));
                            }
                            Err(e) => self.status_message = Some(e),
                        }
                    }
                }
                UiAction::PasteInto(pane_id) => {
                    let dest = self.pane_ref(pane_id).current_tab().path.clone();
                    match windows_api::clipboard_get_files() {
                        Ok((sources, is_cut)) if !sources.is_empty() => {
                            let kind = if is_cut {
                                TransferKind::Move
                            } else {
                                TransferKind::Copy
                            };
                            self.enqueue_transfer(kind, sources, dest);
                        }
                        Ok(_) => {}
                        Err(e) => self.status_message = Some(e),
                    }
                }
                UiAction::CopyPathText(paths) => {
                    let joined = paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        self.status_message = Some("Path copied to clipboard".to_string());
                    }
                }
                UiAction::CopyToOtherPane => {
                    if self.config.dual_pane {
                        let src_pane = self.active_pane;
                        let dst_pane = 1 - src_pane;
                        let sources = selected_paths_for(self.pane_ref(src_pane));
                        let dest = self.pane_ref(dst_pane).current_tab().path.clone();
                        if !sources.is_empty() {
                            self.enqueue_transfer(TransferKind::Copy, sources, dest);
                        }
                    }
                }
                UiAction::MoveToOtherPane => {
                    if self.config.dual_pane {
                        let src_pane = self.active_pane;
                        let dst_pane = 1 - src_pane;
                        let sources = selected_paths_for(self.pane_ref(src_pane));
                        let dest = self.pane_ref(dst_pane).current_tab().path.clone();
                        if !sources.is_empty() {
                            self.enqueue_transfer(TransferKind::Move, sources, dest);
                        }
                    }
                }
                UiAction::MoveItems {
                    sources, dest_dir, ..
                } => {
                    if !sources.is_empty() {
                        self.enqueue_transfer(TransferKind::Move, sources, dest_dir);
                    }
                }
                UiAction::CopyItems {
                    sources, dest_dir, ..
                } => {
                    if !sources.is_empty() {
                        self.enqueue_transfer(TransferKind::Copy, sources, dest_dir);
                    }
                }
                UiAction::RequestNewFolder(pane_id) => {
                    let parent = self.pane_ref(pane_id).current_tab().path.clone();
                    let shared = shared_state(ctx);
                    shared.lock().unwrap().inline_create = Some(InlineCreateState {
                        pane_id,
                        parent,
                        is_dir: true,
                        text: "New Folder".to_string(),
                        focus_pending: true,
                    });
                }
                UiAction::RequestNewFile(pane_id) => {
                    let parent = self.pane_ref(pane_id).current_tab().path.clone();
                    let shared = shared_state(ctx);
                    shared.lock().unwrap().inline_create = Some(InlineCreateState {
                        pane_id,
                        parent,
                        is_dir: false,
                        text: "new_file.txt".to_string(),
                        focus_pending: true,
                    });
                }
                UiAction::RequestRename(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let shared = shared_state(ctx);
                    shared.lock().unwrap().inline_rename = Some(InlineRenameState {
                        pane_id: self.active_pane,
                        path,
                        text: name,
                        select_stem_pending: true,
                    });
                }
                UiAction::RequestDelete { paths, permanent } => {
                    if !paths.is_empty() {
                        if self.config.confirm_delete || permanent {
                            self.modal = Some(ActiveModal::ConfirmDelete { paths, permanent });
                        } else {
                            let _ = self.workers.tx.send(WorkerRequest::DeleteItems {
                                pane_id: self.active_pane,
                                paths,
                                permanent: false,
                            });
                        }
                    }
                }
                UiAction::ConfirmDelete { paths, permanent } => {
                    self.modal = None;
                    if !paths.is_empty() {
                        let _ = self.workers.tx.send(WorkerRequest::DeleteItems {
                            pane_id: self.active_pane,
                            paths,
                            permanent,
                        });
                    }
                }
                UiAction::CreateFolder { parent, name } => {
                    self.modal = None;
                    let _ = self.workers.tx.send(WorkerRequest::CreateFolder {
                        pane_id: self.active_pane,
                        parent,
                        name,
                    });
                }
                UiAction::CreateFile { parent, name } => {
                    self.modal = None;
                    let _ = self.workers.tx.send(WorkerRequest::CreateFile {
                        pane_id: self.active_pane,
                        parent,
                        name,
                    });
                }
                UiAction::RenameItem { from, new_name } => {
                    self.modal = None;
                    let _ = self.workers.tx.send(WorkerRequest::RenameItem {
                        pane_id: self.active_pane,
                        from,
                        new_name,
                    });
                }
                UiAction::Undo => {
                    if let Some(act) = self.undo_stack.pop() {
                        let _ = self.workers.tx.send(WorkerRequest::Undo {
                            pane_id: self.active_pane,
                            action: act,
                        });
                    }
                }
                UiAction::Redo => {
                    if let Some(act) = self.redo_stack.pop() {
                        let _ = self.workers.tx.send(WorkerRequest::Redo {
                            pane_id: self.active_pane,
                            action: act,
                        });
                    }
                }
                UiAction::ShowProperties(path) => {
                    if let Some(entry) = self.find_entry(&path) {
                        let is_dir = entry.is_dir();
                        self.modal = Some(ActiveModal::Properties {
                            entry,
                            hashes: None,
                            computing_hashes: false,
                            dir_stats: None,
                            computing_dir_size: is_dir,
                        });
                        if is_dir {
                            let request_id = self.alloc_id();
                            let _ = self.workers.tx.send(WorkerRequest::ComputeDirSize {
                                request_id,
                                path,
                            });
                        }
                    }
                }
                UiAction::ComputeHashes(path) => {
                    let req_id = self.alloc_id();
                    if let Some(ActiveModal::Properties {
                        computing_hashes, ..
                    }) = &mut self.modal
                    {
                        *computing_hashes = true;
                    }
                    let _ = self.workers.tx.send(WorkerRequest::ComputeHashes {
                        request_id: req_id,
                        path,
                    });
                }
                UiAction::ComputeDirSize(path) => {
                    let request_id = self.alloc_id();
                    if let Some(ActiveModal::Properties {
                        computing_dir_size, ..
                    }) = &mut self.modal
                    {
                        *computing_dir_size = true;
                    }
                    let _ = self.workers.tx.send(WorkerRequest::ComputeDirSize {
                        request_id,
                        path,
                    });
                }
                UiAction::SetFileAttributes { path, attributes } => {
                    let _ = self.workers.tx.send(WorkerRequest::SetFileAttributes {
                        pane_id: self.active_pane,
                        path,
                        attributes,
                    });
                }
                UiAction::OpenNativeProperties(path) => {
                    if let Err(e) = windows_api::shell_properties(&path) {
                        self.status_message = Some(e);
                    }
                }
                UiAction::RequestPreview(path) => {
                    if self.config.show_preview
                        || matches!(self.modal, Some(ActiveModal::QuickLook(_)))
                    {
                        self.request_preview_for(path);
                    }
                }
                UiAction::ToggleQuickLook(opt_path) => {
                    if matches!(self.modal, Some(ActiveModal::QuickLook(_))) {
                        self.modal = None;
                    } else {
                        let target = opt_path.or_else(|| {
                            self.active_pane_ref()
                                .current_tab()
                                .selected
                                .iter()
                                .next()
                                .cloned()
                        });
                        if let Some(path) = target {
                            self.request_preview_for(path.clone());
                            self.modal = Some(ActiveModal::QuickLook(path));
                        }
                    }
                }
                UiAction::QuickLookNext => {
                    if let Some(next_path) = self.step_quick_look_selection(1) {
                        self.request_preview_for(next_path.clone());
                        self.modal = Some(ActiveModal::QuickLook(next_path));
                    }
                }
                UiAction::QuickLookPrev => {
                    if let Some(prev_path) = self.step_quick_look_selection(-1) {
                        self.request_preview_for(prev_path.clone());
                        self.modal = Some(ActiveModal::QuickLook(prev_path));
                    }
                }
                UiAction::ToggleDualPane => {
                    self.config.dual_pane = !self.config.dual_pane;
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    } else {
                        self.active_pane = 0;
                    }
                }
                UiAction::TogglePreview => {
                    self.config.show_preview = !self.config.show_preview;
                    if self.config.show_preview {
                        if let Some(sel) = self
                            .active_pane_ref()
                            .current_tab()
                            .selected
                            .iter()
                            .next()
                            .cloned()
                        {
                            self.request_preview_for(sel);
                        }
                    }
                }
                UiAction::ToggleHidden => {
                    self.config.show_hidden = !self.config.show_hidden;
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                }
                UiAction::ToggleExtensions => {
                    self.config.show_extensions = !self.config.show_extensions;
                }
                UiAction::ToggleFoldersFirst => {
                    self.config.folders_first = !self.config.folders_first;
                    let ff = self.config.folders_first;
                    for p in [&mut self.left_pane, &mut self.right_pane] {
                        for tab in &mut p.tabs {
                            sort_and_filter_tab(tab, ff, active_tag_filter);
                        }
                    }
                }
                UiAction::SetTag { path, tag } => {
                    match tag {
                        Some(t) => {
                            self.config.tags.insert(path.clone(), t);
                        }
                        None => {
                            self.config.tags.remove(&path);
                        }
                    }
                    for p in [&mut self.left_pane, &mut self.right_pane] {
                        for tab in &mut p.tabs {
                            for e in &mut tab.entries {
                                if e.path == path {
                                    e.tag = tag;
                                }
                            }
                        }
                    }
                    let _ = save_config(&self.config);
                }
                UiAction::FilterByTag(tag) => {
                    {
                        let shared = shared_state(ctx);
                        shared.lock().unwrap().active_tag_filter = tag;
                    }
                    let ff = self.config.folders_first;
                    let pane = self.active_pane_mut();
                    sort_and_filter_tab(pane.current_tab_mut(), ff, tag);
                }
                UiAction::PinFolder(path) => {
                    if !self.config.pinned.iter().any(|p| p.path == path) {
                        let label = dir_title(&path);
                        self.config
                            .pinned
                            .push(crate::model::PinnedItem { label, path });
                        let _ = save_config(&self.config);
                    }
                }
                UiAction::UnpinFolder(path) => {
                    self.config.pinned.retain(|p| p.path != path);
                    let _ = save_config(&self.config);
                }
                UiAction::RequestSaveWorkspace => {
                    self.modal = Some(ActiveModal::SaveWorkspace {
                        name: format!("Workspace {}", self.config.workspaces.len() + 1),
                    });
                }
                UiAction::SaveWorkspace(name) => {
                    self.modal = None;
                    let trimmed = name.trim().to_string();
                    if !trimmed.is_empty() {
                        let snap = WorkspaceSnapshot {
                            name: trimmed.clone(),
                            dual_pane: self.config.dual_pane,
                            show_preview: self.config.show_preview,
                            active_pane: self.active_pane,
                            left_pane: pane_to_snapshot(&self.left_pane),
                            right_pane: pane_to_snapshot(&self.right_pane),
                        };
                        self.config.workspaces.retain(|w| w.name != trimmed);
                        self.config.workspaces.push(snap);
                        let _ = save_config(&self.config);
                    }
                }
                UiAction::LoadWorkspace(name) => {
                    if let Some(ws) = self
                        .config
                        .workspaces
                        .iter()
                        .find(|w| w.name == name)
                        .cloned()
                    {
                        self.config.dual_pane = ws.dual_pane;
                        self.config.show_preview = ws.show_preview;
                        self.active_pane = ws.active_pane.min(1);
                        self.restore_pane_snapshot(0, &ws.left_pane);
                        self.restore_pane_snapshot(1, &ws.right_pane);
                        self.trigger_scan(0);
                        if self.config.dual_pane {
                            self.trigger_scan(1);
                        }
                    }
                }
                UiAction::DeleteWorkspace(name) => {
                    self.config.workspaces.retain(|w| w.name != name);
                    let _ = save_config(&self.config);
                }
                UiAction::SetTheme(theme) => {
                    self.config.theme = theme;
                    self.palette = apply_theme(ctx, self.config.theme, self.config.density);
                    windows_api::set_dark_titlebar(0, theme.is_dark());
                    let _ = save_config(&self.config);
                }
                UiAction::SetDensity(density) => {
                    self.config.density = density;
                    self.palette = apply_theme(ctx, self.config.theme, self.config.density);
                    let _ = save_config(&self.config);
                }
                UiAction::SetLanguage(lang) => {
                    self.config.language = lang;
                    let _ = save_config(&self.config);
                }
                UiAction::SetConfirmDelete(val) => {
                    self.config.confirm_delete = val;
                    let _ = save_config(&self.config);
                }
                UiAction::OpenTool(tool) => {
                    match tool {
                        ActiveTool::Settings => {
                            self.modal = Some(ActiveModal::Settings);
                        }
                        ActiveTool::Treemap => {
                            self.tools.active_tool = Some(ActiveTool::Treemap);
                            if self.tools.treemap_root.is_none() && !self.tools.treemap_scanning {
                                let root = self.active_pane_ref().current_tab().path.clone();
                                let job_id = self.alloc_id();
                                self.tools.treemap_scanning = true;
                                self.tools.treemap_job_id = Some(job_id);
                                let _ = self
                                    .workers
                                    .tx
                                    .send(WorkerRequest::ScanDiskUsage { job_id, root });
                            }
                        }
                        ActiveTool::BatchRename => {
                            self.tools.active_tool = Some(ActiveTool::BatchRename);
                            let targets =
                                selected_or_all_entries(self.active_pane_ref().current_tab());
                            self.tools.rename_previews = batch_rename::preview_batch_rename(
                                &targets,
                                std::slice::from_ref(&self.tools.rename_rules),
                            );
                        }
                        ActiveTool::DirDiff => {
                            self.tools.active_tool = Some(ActiveTool::DirDiff);
                            let job_id = self.alloc_id();
                            self.tools.diff_running = true;
                            let _ = self.workers.tx.send(WorkerRequest::CompareDirs {
                                job_id,
                                left: self.left_pane.current_tab().path.clone(),
                                right: self.right_pane.current_tab().path.clone(),
                                recursive: self.tools.diff_recursive,
                                verify_hash: self.tools.diff_verify_hash,
                            });
                        }
                        ActiveTool::Search => {
                            self.tools.active_tool = Some(ActiveTool::Search);
                            if self.tools.search_query.is_none() {
                                self.tools.search_query = Some(crate::model::SearchQuery {
                                    root: self.active_pane_ref().current_tab().path.clone(),
                                    name_pattern: String::new(),
                                    content_pattern: None,
                                    use_regex: false,
                                    case_sensitive: false,
                                    respect_gitignore: true,
                                    max_results: 1000,
                                });
                            }
                        }
                        ActiveTool::Duplicates => {
                            self.tools.active_tool = Some(ActiveTool::Duplicates);
                            if self.tools.dup_roots.is_empty() {
                                self.tools
                                    .dup_roots
                                    .push(self.active_pane_ref().current_tab().path.clone());
                            }
                        }
                        other => {
                            self.tools.active_tool = Some(other);
                            if other == ActiveTool::Palette {
                                self.tools.palette_query.clear();
                                self.tools.palette_selected = 0;
                            }
                        }
                    }
                }
                UiAction::CloseTool => {
                    self.tools.active_tool = None;
                }
                UiAction::OpenModal(m) => {
                    self.modal = Some(m);
                }
                UiAction::CloseModal => {
                    self.modal = None;
                }
                UiAction::StartSearch(query) => {
                    if let Some(old) = self.tools.search_job_id.take() {
                        let _ = self.workers.tx.send(WorkerRequest::CancelJob { job_id: old });
                    }
                    let job_id = self.alloc_id();
                    self.tools.search_query = Some(query.clone());
                    self.tools.search_hits.clear();
                    self.tools.search_running = true;
                    self.tools.search_job_id = Some(job_id);
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::RunSearch { job_id, query });
                }
                UiAction::StopJob(job_id) => {
                    let _ = self.workers.tx.send(WorkerRequest::CancelJob { job_id });
                    if self.tools.search_job_id == Some(job_id) {
                        self.tools.search_running = false;
                    }
                    if self.tools.treemap_job_id == Some(job_id) {
                        self.tools.treemap_scanning = false;
                    }
                    if self.tools.dup_job_id == Some(job_id) {
                        self.tools.dup_scanning = false;
                    }
                }
                UiAction::StartTreemapScan(root) => {
                    if let Some(old) = self.tools.treemap_job_id.take() {
                        let _ = self.workers.tx.send(WorkerRequest::CancelJob { job_id: old });
                    }
                    let job_id = self.alloc_id();
                    self.tools.treemap_scanning = true;
                    self.tools.treemap_job_id = Some(job_id);
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::ScanDiskUsage { job_id, root });
                }
                UiAction::DrillTreemap(path) => {
                    self.tools.treemap_focus_path = Some(path);
                }
                UiAction::UpdateBatchRenameRule(rule) => {
                    self.tools.rename_rules = rule;
                    let targets = selected_or_all_entries(self.active_pane_ref().current_tab());
                    self.tools.rename_previews = batch_rename::preview_batch_rename(
                        &targets,
                        std::slice::from_ref(&self.tools.rename_rules),
                    );
                }
                UiAction::ApplyBatchRename(previews) => {
                    let _ = self.workers.tx.send(WorkerRequest::ApplyBatchRename {
                        pane_id: self.active_pane,
                        previews,
                    });
                }
                UiAction::StartDuplicateScan { roots, min_size_kb } => {
                    if let Some(old) = self.tools.dup_job_id.take() {
                        let _ = self.workers.tx.send(WorkerRequest::CancelJob { job_id: old });
                    }
                    let job_id = self.alloc_id();
                    self.tools.dup_roots = roots.clone();
                    self.tools.dup_min_size_kb = min_size_kb;
                    self.tools.dup_groups.clear();
                    self.tools.dup_selected.clear();
                    self.tools.dup_scanning = true;
                    self.tools.dup_stage = 1;
                    self.tools.dup_progress = (0, 0);
                    self.tools.dup_job_id = Some(job_id);
                    let _ = self.workers.tx.send(WorkerRequest::FindDuplicates {
                        job_id,
                        roots,
                        min_size: min_size_kb * 1024,
                    });
                }
                UiAction::ToggleDuplicateSelect(path) => {
                    if !self.tools.dup_selected.remove(&path) {
                        self.tools.dup_selected.insert(path);
                    }
                }
                UiAction::DuplicateSelectKeepOldest => {
                    self.tools.dup_selected.clear();
                    for grp in &self.tools.dup_groups {
                        let mut with_time: Vec<(PathBuf, std::time::SystemTime)> = grp
                            .paths
                            .iter()
                            .map(|p| {
                                let t = std::fs::metadata(p)
                                    .and_then(|m| m.modified())
                                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                                (p.clone(), t)
                            })
                            .collect();
                        with_time.sort_by_key(|(_, t)| *t);
                        for (p, _) in with_time.into_iter().skip(1) {
                            self.tools.dup_selected.insert(p);
                        }
                    }
                }
                UiAction::DuplicateSelectKeepNewest => {
                    self.tools.dup_selected.clear();
                    for grp in &self.tools.dup_groups {
                        let mut with_time: Vec<(PathBuf, std::time::SystemTime)> = grp
                            .paths
                            .iter()
                            .map(|p| {
                                let t = std::fs::metadata(p)
                                    .and_then(|m| m.modified())
                                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                                (p.clone(), t)
                            })
                            .collect();
                        with_time.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
                        for (p, _) in with_time.into_iter().skip(1) {
                            self.tools.dup_selected.insert(p);
                        }
                    }
                }
                UiAction::TrashSelectedDuplicates => {
                    let paths: Vec<PathBuf> = self.tools.dup_selected.drain().collect();
                    if !paths.is_empty() {
                        let _ = self.workers.tx.send(WorkerRequest::DeleteItems {
                            pane_id: self.active_pane,
                            paths,
                            permanent: false,
                        });
                    }
                }
                UiAction::OpenArchive(path) => {
                    let job_id = self.alloc_id();
                    self.tools.active_tool = Some(ActiveTool::Archive);
                    self.tools.archive_path = Some(path.clone());
                    self.tools.archive_extract_dest = path
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| self.active_pane_ref().current_tab().path.clone());
                    let _ = self.workers.tx.send(WorkerRequest::ListArchive {
                        job_id,
                        archive_path: path,
                    });
                }
                UiAction::ExtractArchive {
                    archive,
                    dest,
                    selected,
                } => {
                    let job_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::ExtractArchive {
                        job_id,
                        archive_path: archive,
                        dest_dir: dest,
                        selected,
                    });
                }
                UiAction::CreateArchive { sources, dest_zip } => {
                    let job_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::CreateArchive {
                        job_id,
                        sources,
                        dest_zip,
                    });
                }
                UiAction::StartDirDiff {
                    recursive,
                    verify_hash,
                } => {
                    let job_id = self.alloc_id();
                    self.tools.diff_recursive = recursive;
                    self.tools.diff_verify_hash = verify_hash;
                    self.tools.diff_running = true;
                    let _ = self.workers.tx.send(WorkerRequest::CompareDirs {
                        job_id,
                        left: self.left_pane.current_tab().path.clone(),
                        right: self.right_pane.current_tab().path.clone(),
                        recursive,
                        verify_hash,
                    });
                }
                UiAction::SyncDiffItems {
                    left_to_right,
                    items,
                } => {
                    let left_root = self.left_pane.current_tab().path.clone();
                    let right_root = self.right_pane.current_tab().path.clone();
                    let sources: Vec<PathBuf> = items
                        .into_iter()
                        .filter_map(|rel| {
                            let src = if left_to_right {
                                left_root.join(&rel)
                            } else {
                                right_root.join(&rel)
                            };
                            src.exists().then_some(src)
                        })
                        .collect();
                    let dest = if left_to_right { right_root } else { left_root };
                    if !sources.is_empty() {
                        self.enqueue_transfer(TransferKind::Copy, sources, dest);
                    }
                }
                UiAction::PauseTransfer(job_id) => {
                    let _ = self.workers.tx.send(WorkerRequest::PauseTransfer { job_id });
                }
                UiAction::ResumeTransfer(job_id) => {
                    let _ = self.workers.tx.send(WorkerRequest::ResumeTransfer { job_id });
                }
                UiAction::CancelTransfer(job_id) => {
                    let _ = self.workers.tx.send(WorkerRequest::CancelTransfer { job_id });
                }
                UiAction::ResolveConflict {
                    conflict_id,
                    action: conflict_action,
                    apply_to_all,
                } => {
                    if let ConflictAction::Cancel = conflict_action {
                        self.modal = None;
                    } else {
                        self.modal = None;
                    }
                    let _ = self.workers.tx.send(WorkerRequest::ResolveConflict {
                        conflict_id,
                        action: conflict_action,
                        apply_to_all,
                    });
                }
                UiAction::ToggleTerminal => {
                    self.terminal.open = !self.terminal.open;
                }
                UiAction::RunTerminalCommand(command) => {
                    let trimmed = command.trim().to_string();
                    if !trimmed.is_empty() {
                        let req_id = self.alloc_id();
                        let cwd = self.active_pane_ref().current_tab().path.clone();
                        self.terminal.history.push(trimmed.clone());
                        self.terminal.running = true;
                        let _ = self.workers.tx.send(WorkerRequest::RunTerminalCommand {
                            request_id: req_id,
                            cwd,
                            command: trimmed,
                        });
                    }
                }
                UiAction::ClearTerminal => {
                    self.terminal.log.clear();
                }
                UiAction::LoadTreeChildren(path) => {
                    let tx = self.tree_tx.clone();
                    let ctx_c = ctx.clone();
                    let show_hidden = self.config.show_hidden;
                    std::thread::spawn(move || {
                        let cancel = AtomicBool::new(false);
                        let dirs = match crate::fs_core::scanner::scan_directory(&path, show_hidden, &cancel) {
                            Ok(entries) => entries
                                .into_iter()
                                .filter(|e| e.is_dir())
                                .map(|e| e.path)
                                .collect(),
                            Err(_) => Vec::new(),
                        };
                        let _ = tx.send((path, dirs));
                        ctx_c.request_repaint();
                    });
                }
                UiAction::InstallDefaultFileManager => {
                    match crate::platform::default_handler::install_default_file_manager() {
                        Ok(st) => {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("velofm_sys_status_cache"), st)
                            });
                            self.status_message = Some(match self.config.language {
                                crate::model::Language::Tr => {
                                    "VeloFM varsayılan Windows dosya gezgini olarak ayarlandı."
                                        .to_string()
                                }
                                crate::model::Language::En => {
                                    "VeloFM set as default Windows File Manager.".to_string()
                                }
                            });
                        }
                        Err(e) => self.status_message = Some(e),
                    }
                }
                UiAction::UninstallDefaultFileManager => {
                    match crate::platform::default_handler::uninstall_default_file_manager() {
                        Ok(st) => {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("velofm_sys_status_cache"), st)
                            });
                            self.status_message = Some(match self.config.language {
                                crate::model::Language::Tr => {
                                    "Windows varsayılan Dosya Gezgini geri yüklendi.".to_string()
                                }
                                crate::model::Language::En => {
                                    "Restored Windows default File Explorer.".to_string()
                                }
                            });
                        }
                        Err(e) => self.status_message = Some(e),
                    }
                }
                UiAction::ToggleContextMenu(enable) => {
                    let res = if enable {
                        let exe = crate::platform::default_handler::install_binary()
                            .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());
                        crate::platform::default_handler::install_context_menu(&exe)
                    } else {
                        crate::platform::default_handler::uninstall_context_menu()
                    };
                    match res {
                        Ok(()) => {
                            let st = crate::platform::default_handler::query_status();
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("velofm_sys_status_cache"), st)
                            });
                            self.status_message = Some(match (self.config.language, enable) {
                                (crate::model::Language::Tr, true) => {
                                    "Sağ tık 'VeloFM ile Aç' menüsü eklendi.".to_string()
                                }
                                (crate::model::Language::Tr, false) => {
                                    "Sağ tık 'VeloFM ile Aç' menüsü kaldırıldı.".to_string()
                                }
                                (crate::model::Language::En, true) => {
                                    "Added 'Open in VeloFM' Explorer context menu.".to_string()
                                }
                                (crate::model::Language::En, false) => {
                                    "Removed 'Open in VeloFM' Explorer context menu.".to_string()
                                }
                            });
                        }
                        Err(e) => self.status_message = Some(e),
                    }
                }
                UiAction::CreateStartMenuShortcut => {
                    let exe = crate::platform::default_handler::install_binary()
                        .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());
                    match crate::platform::default_handler::create_start_menu_shortcut(&exe) {
                        Ok(_) => {
                            let st = crate::platform::default_handler::query_status();
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("velofm_sys_status_cache"), st)
                            });
                            self.status_message = Some(match self.config.language {
                                crate::model::Language::Tr => {
                                    "Başlat Menüsü kısayolu oluşturuldu.".to_string()
                                }
                                crate::model::Language::En => {
                                    "Start Menu shortcut created.".to_string()
                                }
                            });
                        }
                        Err(e) => self.status_message = Some(e),
                    }
                }
            }
        }
    }

    fn enqueue_transfer(&mut self, kind: TransferKind, sources: Vec<PathBuf>, destination: PathBuf) {
        let id = self.alloc_id();
        let job = TransferJob {
            id,
            kind,
            sources,
            destination,
            state: TransferState::Queued,
            bytes_done: 0,
            bytes_total: 0,
            items_done: 0,
            items_total: 0,
            current_item: String::new(),
            bytes_per_sec: 0.0,
            eta_seconds: None,
        };
        self.transfers.push(job.clone());
        let _ = self.workers.tx.send(WorkerRequest::StartTransfer { job });
    }

    fn find_entry(&self, path: &Path) -> Option<FileEntry> {
        for pane in [&self.left_pane, &self.right_pane] {
            for tab in &pane.tabs {
                if let Some(found) = tab.entries.iter().find(|e| e.path == path) {
                    return Some(found.clone());
                }
            }
        }
        if path.exists() {
            let meta = std::fs::metadata(path).ok();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let is_dir = path.is_dir();
            return Some(FileEntry {
                name,
                path: path.to_path_buf(),
                kind: if is_dir {
                    crate::model::EntryKind::Directory
                } else {
                    crate::model::EntryKind::File
                },
                size: meta.as_ref().map_or(0, |m| m.len()),
                modified: meta.as_ref().and_then(|m| m.modified().ok()).map(Into::into),
                created: meta.as_ref().and_then(|m| m.created().ok()).map(Into::into),
                extension: path
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                attributes: Default::default(),
                git_status: None,
                tag: self.config.tags.get(path).copied(),
            });
        }
        None
    }

    fn restore_pane_snapshot(&mut self, pane_id: usize, snap: &crate::model::PaneSnapshot) {
        if snap.tabs.is_empty() {
            return;
        }
        let mut tabs = Vec::new();
        for ts in &snap.tabs {
            let id = self.alloc_id();
            let mut t = TabState::new(id, ts.path.clone(), ts.view_mode);
            t.title = ts.title.clone();
            t.sort_column = ts.sort_column;
            t.sort_direction = ts.sort_direction;
            tabs.push(t);
        }
        let pane = self.pane_mut(pane_id);
        pane.tabs = tabs;
        pane.active_tab = snap.active_tab.min(pane.tabs.len().saturating_sub(1));
        pane.address_input = pane.current_tab().path.display().to_string();
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let text_focused = ctx.wants_keyboard_input();
        let pane_id = self.active_pane;

        // Collect flags inside `ctx.input` without calling `ctx.data_mut` / `shared_state(ctx)`,
        // which would try to upgrade egui's internal ContextImpl RwLock and deadlock on this thread.
        let mut focus_address = false;
        let mut focus_filter = false;
        let mut escape_pressed = false;

        ctx.input(|i| {
            let m = i.modifiers;

            // Global shortcuts that work regardless of text focus
            if m.ctrl && m.shift && i.key_pressed(Key::P)
                || (m.ctrl && !m.shift && !m.alt && (i.key_pressed(Key::P) || i.key_pressed(Key::K)))
            {
                if self.tools.active_tool == Some(ActiveTool::Palette) {
                    actions.push(UiAction::CloseTool);
                } else {
                    actions.push(UiAction::OpenTool(ActiveTool::Palette));
                }
                return;
            }
            if (m.ctrl && i.key_pressed(Key::L)) || (m.alt && i.key_pressed(Key::D)) {
                focus_address = true;
                return;
            }
            if m.ctrl && m.shift && i.key_pressed(Key::F) {
                actions.push(UiAction::OpenTool(ActiveTool::Search));
                return;
            }
            if m.ctrl && !m.shift && i.key_pressed(Key::F) {
                focus_filter = true;
                return;
            }
            if m.ctrl && i.key_pressed(Key::Backtick) {
                actions.push(UiAction::ToggleTerminal);
                return;
            }
            if i.key_pressed(Key::F1) {
                actions.push(UiAction::OpenModal(ActiveModal::Shortcuts));
                return;
            }
            if i.key_pressed(Key::F3) || (m.ctrl && i.key_pressed(Key::Backslash)) {
                actions.push(UiAction::ToggleDualPane);
                return;
            }
            if m.alt && i.key_pressed(Key::P) {
                actions.push(UiAction::TogglePreview);
                return;
            }
            if m.ctrl && i.key_pressed(Key::Comma) {
                actions.push(UiAction::OpenModal(ActiveModal::Settings));
                return;
            }

            if i.key_pressed(Key::Escape) {
                escape_pressed = true;
                return;
            }

            if text_focused || self.modal.is_some() || self.tools.active_tool == Some(ActiveTool::Palette) {
                return;
            }

            // Tab management
            if m.ctrl && m.shift && i.key_pressed(Key::T) {
                actions.push(UiAction::ReopenClosedTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::T) {
                actions.push(UiAction::NewTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::W) {
                let idx = self.pane_ref(pane_id).active_tab;
                actions.push(UiAction::CloseTab {
                    pane_id,
                    tab_idx: idx,
                });
            } else if m.ctrl && m.shift && i.key_pressed(Key::Tab) {
                actions.push(UiAction::PrevTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::Tab) {
                actions.push(UiAction::NextTab(pane_id));
            }

            // Dual-pane focus switch
            if !m.ctrl && (i.key_pressed(Key::Tab) || (i.key_pressed(Key::F6) && !m.shift)) && self.config.dual_pane {
                actions.push(UiAction::FocusPane(1 - pane_id));
            }

            // Navigation
            if (m.alt && i.key_pressed(Key::ArrowLeft)) || (!m.ctrl && !m.alt && i.key_pressed(Key::Backspace)) {
                actions.push(UiAction::NavigateBack(pane_id));
            } else if m.alt && i.key_pressed(Key::ArrowRight) {
                actions.push(UiAction::NavigateForward(pane_id));
            } else if m.alt && i.key_pressed(Key::ArrowUp) {
                actions.push(UiAction::NavigateUp(pane_id));
            } else if m.ctrl && i.key_pressed(Key::R) {
                actions.push(UiAction::RefreshPane(pane_id));
            } else if i.key_pressed(Key::F5) {
                if self.config.dual_pane && !self.pane_ref(pane_id).current_tab().selected.is_empty() {
                    actions.push(UiAction::CopyToOtherPane);
                } else {
                    actions.push(UiAction::RefreshPane(pane_id));
                }
            } else if m.shift && i.key_pressed(Key::F6) {
                actions.push(UiAction::MoveToOtherPane);
            }

            // Views & hidden
            if m.ctrl && i.key_pressed(Key::Num1) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: crate::model::ViewMode::Details,
                });
            } else if m.ctrl && i.key_pressed(Key::Num2) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: crate::model::ViewMode::Grid,
                });
            } else if m.ctrl && i.key_pressed(Key::Num3) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: crate::model::ViewMode::CompactList,
                });
            } else if m.ctrl && i.key_pressed(Key::H) {
                actions.push(UiAction::ToggleHidden);
            }

            // Tools
            if m.ctrl && i.key_pressed(Key::M) {
                actions.push(UiAction::OpenTool(ActiveTool::BatchRename));
            } else if m.ctrl && i.key_pressed(Key::D) {
                actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
            }

            // Selection & File ops
            if m.ctrl && i.key_pressed(Key::A) {
                actions.push(UiAction::SelectAll(pane_id));
            } else if m.ctrl && m.shift && i.key_pressed(Key::C) {
                let paths = selected_paths_for(self.pane_ref(pane_id));
                actions.push(UiAction::CopyPathText(paths));
            } else if m.ctrl && i.key_pressed(Key::C) {
                actions.push(UiAction::CopySelected(pane_id));
            } else if m.ctrl && i.key_pressed(Key::X) {
                actions.push(UiAction::CutSelected(pane_id));
            } else if m.ctrl && i.key_pressed(Key::V) {
                actions.push(UiAction::PasteInto(pane_id));
            } else if m.ctrl && i.key_pressed(Key::Z) {
                actions.push(UiAction::Undo);
            } else if m.ctrl && i.key_pressed(Key::Y) {
                actions.push(UiAction::Redo);
            } else if m.ctrl && m.shift && i.key_pressed(Key::N) {
                actions.push(UiAction::RequestNewFolder(pane_id));
            } else if m.ctrl && m.alt && i.key_pressed(Key::N) {
                actions.push(UiAction::RequestNewFile(pane_id));
            } else if i.key_pressed(Key::F2) {
                if let Some(first) = self
                    .pane_ref(pane_id)
                    .current_tab()
                    .selected
                    .iter()
                    .next()
                    .cloned()
                {
                    actions.push(UiAction::RequestRename(first));
                }
            } else if i.key_pressed(Key::Space) {
                actions.push(UiAction::ToggleQuickLook(None));
            } else if m.alt && i.key_pressed(Key::Enter) {
                if let Some(first) = self
                    .pane_ref(pane_id)
                    .current_tab()
                    .selected
                    .iter()
                    .next()
                    .cloned()
                {
                    actions.push(UiAction::ShowProperties(first));
                }
            } else if i.key_pressed(Key::Enter) {
                if let Some(first) = self
                    .pane_ref(pane_id)
                    .current_tab()
                    .selected
                    .iter()
                    .next()
                    .cloned()
                {
                    actions.push(UiAction::OpenEntry {
                        pane_id,
                        path: first,
                    });
                }
            } else if i.key_pressed(Key::Delete) {
                let paths = selected_paths_for(self.pane_ref(pane_id));
                if !paths.is_empty() {
                    actions.push(UiAction::RequestDelete {
                        paths,
                        permanent: m.shift,
                    });
                }
            }

            // Up/Down keyboard cursor navigation
            if m == Modifiers::NONE
                && (i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp))
            {
                let tab = self.pane_ref(pane_id).current_tab();
                if !tab.filtered_indices.is_empty() {
                    let len = tab.filtered_indices.len();
                    let next_idx = match tab.cursor_index {
                        Some(cur) if i.key_pressed(Key::ArrowDown) => (cur + 1).min(len - 1),
                        Some(cur) => cur.saturating_sub(1),
                        None => 0,
                    };
                    let target = tab.entries[tab.filtered_indices[next_idx]].path.clone();
                    actions.push(UiAction::SelectEntry {
                        pane_id,
                        path: target,
                        ctrl: false,
                        shift: false,
                    });
                }
            }
        });

        // Apply `shared_state` mutations outside `ctx.input(...)` so `ctx.data_mut` never deadlocks.
        if focus_address {
            shared_state(ctx).lock().unwrap().focus_address_pane = Some(pane_id);
        }
        if focus_filter {
            shared_state(ctx).lock().unwrap().focus_filter_pane = Some(pane_id);
        }
        if escape_pressed {
            if self.modal.is_some() {
                actions.push(UiAction::CloseModal);
            } else if self.tools.active_tool.is_some() {
                actions.push(UiAction::CloseTool);
            } else {
                let mut cleared_inline = false;
                {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    if g.inline_rename.is_some() {
                        g.inline_rename = None;
                        cleared_inline = true;
                    } else if g.inline_create.is_some() {
                        g.inline_create = None;
                        cleared_inline = true;
                    }
                }
                if !cleared_inline {
                    if !self.pane_ref(pane_id).current_tab().filter_text.is_empty() {
                        actions.push(UiAction::SetFilter {
                            pane_id,
                            text: String::new(),
                        });
                    } else if !self.pane_ref(pane_id).current_tab().selected.is_empty() {
                        actions.push(UiAction::ClearSelection(pane_id));
                    }
                }
            }
        }
    }

    fn handle_screenshot_qa(&mut self, ctx: &egui::Context) {
        let Some(output_path) = self.screenshot_path.clone() else {
            return;
        };

        let captured = ctx.input(|i| {
            i.events.iter().find_map(|ev| {
                if let egui::Event::Screenshot { image, .. } = ev {
                    Some(Arc::clone(image))
                } else {
                    None
                }
            })
        });

        if let Some(color_img) = captured {
            if let Err(err) = save_screenshot_png(&output_path, &color_img) {
                eprintln!("Screenshot save error: {err}");
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        if !self.screenshot_requested {
            if self.screenshot_frames_left > 0 {
                self.screenshot_frames_left -= 1;
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                ctx.request_repaint();
            }
        }
    }
}

impl eframe::App for VeloApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.dwm_applied_once {
            self.dwm_applied_once = true;
            windows_api::set_dark_titlebar(0, self.config.theme.is_dark());
        }

        self.drain_worker_events(ctx);
        self.handle_screenshot_qa(ctx);

        let mut actions = Vec::new();
        self.handle_global_shortcuts(ctx, &mut actions);

        let snap = UiContextSnapshot {
            lang: self.config.language,
            theme: self.config.theme,
            density: self.config.density,
            palette: &self.palette,
            dual_pane: self.config.dual_pane,
            show_preview: self.config.show_preview,
            show_hidden: self.config.show_hidden,
            show_extensions: self.config.show_extensions,
            active_pane: self.active_pane,
            transfers: &self.transfers,
            preview: self.preview.as_ref(),
            tags: &self.config.tags,
        };

        egui::TopBottomPanel::top("velofm_toolbar")
            .exact_height(self.config.density.toolbar_height())
            .show(ctx, |ui| {
                let pane_ref = if self.active_pane == 0 {
                    &mut self.left_pane
                } else {
                    &mut self.right_pane
                };
                actions.extend(toolbar::render_toolbar(ui, pane_ref, &snap));
            });

        egui::TopBottomPanel::bottom("velofm_status_bar")
            .exact_height(28.0)
            .show(ctx, |ui| {
                let pane_ref = if self.active_pane == 0 {
                    &self.left_pane
                } else {
                    &self.right_pane
                };
                actions.extend(status_bar::render_status_bar(
                    ui,
                    pane_ref,
                    &self.drives,
                    &snap,
                ));
            });

        if self.terminal.open {
            let cwd = self.active_pane_ref().current_tab().path.clone();
            egui::TopBottomPanel::bottom("velofm_terminal_drawer")
                .resizable(true)
                .default_height(self.terminal.height)
                .show(ctx, |ui| {
                    actions.extend(terminal_drawer::render_terminal_drawer(
                        ui,
                        &cwd,
                        &mut self.terminal,
                        &snap,
                    ));
                });
        }

        let sidebar_collapsed = {
            let shared = shared_state(ctx);
            let g = shared.lock().unwrap();
            g.sidebar_collapsed
        };
        let sidebar_panel = egui::SidePanel::left("velofm_sidebar");
        if sidebar_collapsed {
            sidebar_panel
                .resizable(false)
                .exact_width(38.0)
                .show(ctx, |ui| {
                    actions.extend(sidebar::render_sidebar(
                        ui,
                        &self.known_folders,
                        &self.drives,
                        &self.config.pinned,
                        &self.config.workspaces,
                        &snap,
                    ));
                });
        } else {
            sidebar_panel
                .resizable(true)
                .default_width(215.0)
                .min_width(170.0)
                .max_width(340.0)
                .show(ctx, |ui| {
                    actions.extend(sidebar::render_sidebar(
                        ui,
                        &self.known_folders,
                        &self.drives,
                        &self.config.pinned,
                        &self.config.workspaces,
                        &snap,
                    ));
                });
        }

        if self.config.show_preview {
            egui::SidePanel::right("velofm_preview")
                .resizable(true)
                .default_width(330.0)
                .min_width(240.0)
                .show(ctx, |ui| {
                    actions.extend(preview_panel::render_preview_panel(
                        ui,
                        self.preview.as_ref(),
                        &snap,
                    ));
                });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.config.dual_pane {
                ui.columns(2, |cols| {
                    actions.extend(pane::render_pane(
                        &mut cols[0],
                        &mut self.left_pane,
                        self.active_pane == 0,
                        &snap,
                    ));
                    actions.extend(pane::render_pane(
                        &mut cols[1],
                        &mut self.right_pane,
                        self.active_pane == 1,
                        &snap,
                    ));
                });
            } else {
                actions.extend(pane::render_pane(
                    ui,
                    &mut self.left_pane,
                    true,
                    &snap,
                ));
            }
            if let Some(msg) = self.status_message.clone() {
                let p = snap.palette;
                egui::Area::new(egui::Id::new("velofm_toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(p.bg_elevated)
                            .stroke(egui::Stroke::new(1.0_f32, p.accent))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(msg).small().color(p.text_primary));
                                    if ui.small_button("×").clicked() {
                                        self.status_message = None;
                                    }
                                });
                            });
                    });
            }
            let _ = tr(self.config.language, "app.title");
        });

        if self.tools.active_tool == Some(ActiveTool::Palette) {
            if let Some(act) =
                command_palette::render_command_palette(ctx, &mut self.tools, &snap)
            {
                actions.push(act);
            }
        } else if self.tools.active_tool.is_some() {
            actions.extend(power_panels::render_active_tool_panel(
                ctx,
                &mut self.tools,
                &self.left_pane,
                &self.right_pane,
                &snap,
            ));
        }

        if let Some(ActiveModal::QuickLook(_)) = &self.modal {
            actions.extend(preview_panel::render_quick_look_modal(
                ctx,
                self.preview.as_ref(),
                &snap,
            ));
        }
        actions.extend(modals::render_modals(
            ctx,
            &mut self.modal,
            &self.config,
            &snap,
        ));

        self.handle_actions(ctx, actions);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = save_config(&self.config);
    }
}

/// Loads Windows system fonts (`segoeui.ttf`, `consola.ttf`, `seguisym.ttf`) for full Turkish & symbol coverage.
pub fn configure_fonts(ctx: &egui::Context) {
    install_system_fonts(ctx);
}

fn dir_title(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

fn normalize_win_path(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(canon) => {
            let s = canon.to_string_lossy();
            if let Some(stripped) = s.strip_prefix(r"\\?\") {
                PathBuf::from(stripped)
            } else {
                canon
            }
        }
        Err(_) => path.to_path_buf(),
    }
}

fn selected_paths_for(pane: &PaneState) -> Vec<PathBuf> {
    let tab = pane.current_tab();
    tab.entries
        .iter()
        .filter(|e| tab.selected.contains(&e.path))
        .map(|e| e.path.clone())
        .collect()
}

fn selected_or_all_entries(tab: &TabState) -> Vec<FileEntry> {
    if !tab.selected.is_empty() {
        tab.entries
            .iter()
            .filter(|e| tab.selected.contains(&e.path))
            .cloned()
            .collect()
    } else {
        tab.filtered_indices
            .iter()
            .map(|&idx| tab.entries[idx].clone())
            .collect()
    }
}

fn pane_to_snapshot(pane: &PaneState) -> crate::model::PaneSnapshot {
    crate::model::PaneSnapshot {
        tabs: pane
            .tabs
            .iter()
            .map(|t| TabSnapshot {
                path: t.path.clone(),
                title: t.title.clone(),
                sort_column: t.sort_column,
                sort_direction: t.sort_direction,
                view_mode: t.view_mode,
            })
            .collect(),
        active_tab: pane.active_tab,
    }
}

fn sort_and_filter_tab(tab: &mut TabState, folders_first: bool, tag_filter: Option<TagColor>) {
    let col = tab.sort_column;
    let dir = tab.sort_direction;

    tab.entries.sort_by(|a, b| {
        if folders_first {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => return std::cmp::Ordering::Less,
                (false, true) => return std::cmp::Ordering::Greater,
                _ => {}
            }
        }
        let ord = match col {
            SortColumn::Name => natural_cmp(&a.name, &b.name),
            SortColumn::Size => a.size.cmp(&b.size),
            SortColumn::Modified => a.modified.cmp(&b.modified),
            SortColumn::Type | SortColumn::Extension => a
                .extension
                .to_lowercase()
                .cmp(&b.extension.to_lowercase())
                .then_with(|| natural_cmp(&a.name, &b.name)),
        };
        match dir {
            SortDirection::Ascending => ord,
            SortDirection::Descending => ord.reverse(),
        }
    });

    let filter = tab.filter_text.trim();
    if filter.is_empty() {
        tab.filtered_indices = tab
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| tag_filter.is_none_or(|tf| e.tag == Some(tf)))
            .map(|(idx, _)| idx)
            .collect();
    } else {
        let mut indices = search::fuzzy_filter_entries(&tab.entries, filter);
        if let Some(tf) = tag_filter {
            indices.retain(|&idx| tab.entries[idx].tag == Some(tf));
        }
        tab.filtered_indices = indices;
    }
}

fn save_screenshot_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let width = img.width() as u32;
    let height = img.height() as u32;
    let raw: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| [c.r(), c.g(), c.b(), c.a()])
        .collect();
    image::save_buffer(path, &raw, width, height, image::ColorType::Rgba8)
        .map_err(|e| e.to_string())
}

#[allow(dead_code)]
fn _unused_map_guard(_m: &HashMap<PathBuf, TagColor>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ThemeKind, ViewMode};

    fn make_test_app() -> VeloApp {
        let config = AppConfig::default();
        let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
        let (tx, _rx) = unbounded();
        let (_ev_tx, rx) = unbounded();
        let (tree_tx, tree_rx) = unbounded();
        let path = PathBuf::from("C:\\");
        VeloApp {
            config,
            palette,
            workers: WorkerHandle { tx, rx },
            left_pane: PaneState::new(0, path.clone(), ViewMode::Details),
            right_pane: PaneState::new(1, path, ViewMode::Details),
            active_pane: 0,
            drives: Vec::new(),
            known_folders: Vec::new(),
            transfers: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preview: None,
            tools: PowerToolState::default(),
            modal: None,
            terminal: TerminalDrawerState::default(),
            status_message: None,
            next_id: 1,
            latest_preview_req: 0,
            scan_started: [None, None],
            closed_tabs: Vec::new(),
            dwm_applied_once: true,
            tree_tx,
            tree_rx,
            screenshot_path: None,
            screenshot_frames_left: 0,
            screenshot_requested: false,
            pending_select_file: None,
        }
    }

    #[test]
    fn shortcuts_ctrl_f_ctrl_l_escape_never_deadlock() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();

        // 1. Ctrl+F focuses filter box without deadlocking on ContextImpl RwLock
        let ctrl_mod = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let raw_ctrl_f = egui::RawInput {
            modifiers: ctrl_mod,
            events: vec![egui::Event::Key {
                key: Key::F,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: ctrl_mod,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_ctrl_f, |ctx| {
            let mut actions = Vec::new();
            app.handle_global_shortcuts(ctx, &mut actions);
        });
        assert_eq!(shared_state(&ctx).lock().unwrap().focus_filter_pane, Some(0));

        // 2. Ctrl+L focuses address bar without deadlocking
        let raw_ctrl_l = egui::RawInput {
            modifiers: ctrl_mod,
            events: vec![egui::Event::Key {
                key: Key::L,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: ctrl_mod,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_ctrl_l, |ctx| {
            let mut actions = Vec::new();
            app.handle_global_shortcuts(ctx, &mut actions);
        });
        assert_eq!(shared_state(&ctx).lock().unwrap().focus_address_pane, Some(0));

        // 3. Escape clears inline_rename without deadlocking
        shared_state(&ctx).lock().unwrap().inline_rename = Some(InlineRenameState {
            pane_id: 0,
            path: PathBuf::from("C:\\test.txt"),
            text: "test.txt".to_string(),
            select_stem_pending: false,
        });
        let raw_esc = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw_esc, |ctx| {
            let mut actions = Vec::new();
            app.handle_global_shortcuts(ctx, &mut actions);
        });
        assert!(shared_state(&ctx).lock().unwrap().inline_rename.is_none());
    }
}
