use crate::fs_core::scanner::{cmp_ignore_case, natural_cmp};
use crate::fs_core::{
    set_default_conflict_policy, set_git_status_enabled, set_show_system_files,
    set_skip_git_on_network, set_watcher_debounce_ms, set_watcher_enabled, set_worker_language,
    spawn_duplicate_items, spawn_worker_runtime, WorkerHandle,
};
use crate::model::{
    config_dir, load_config, save_config, tr, tr_fmt, ActiveTool, AggregateProperties, AppConfig,
    AutoFolderSizeMode, BackspaceAction, CliOptions, FileEntry, Language, PaneSnapshot,
    PreviewContent, PreviewData, RemoteProtocol, SavedNetworkLocation, SortColumn, SortDirection,
    StartupMode, TagColor, TerminalApp, TransferJob, TransferKind, TransferState, UndoAction,
    UpdateCheckOutcome, UpdateState, ViewMode, WorkerEvent, WorkerRequest, WorkspaceSnapshot,
};
use crate::platform::updater::{self, StagedUpdate};
use crate::platform::{network, remote_fs, windows_api};
use crate::tools::{batch_rename, search};
use crate::ui::theme::{
    apply_theme_from_config, canvas_frame, install_system_fonts, panel_frame, sidebar_frame,
    status_bar_frame, toolbar_frame, ThemePalette,
};
use crate::ui::{
    command_palette, modals, pane, power_panels, preview_panel, shared_state, sidebar, status_bar,
    terminal_drawer, toolbar, ActiveModal, InlineCreateState, InlineRenameState, NetworkHubTab,
    PaneState, PowerToolState, TabState, TerminalDrawerState, ToastItem, ToastKind, UiAction,
    UiContextSnapshot, VirtualView,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Key, Pos2, Rect, Sense, UiBuilder, Vec2, ViewportCommand};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_TRANSFERS_HISTORY: usize = 50;
const MAX_RECENT_PATHS: usize = 40;
const MAX_BACK_HISTORY: usize = 100;
const MAX_SIBLING_CACHE: usize = 64;
const MAX_PREVIEW_CACHE: usize = 24;

type PreviewCacheKey = (PathBuf, u64, Option<i64>, String, bool);

/// Root `eframe::App` state for VeloFM.
pub struct VeloApp {
    pub config: AppConfig,
    pub palette: ThemePalette,
    pub workers: WorkerHandle,
    pub left_pane: PaneState,
    pub right_pane: PaneState,
    pub active_pane: usize,
    pub drives: Vec<DriveInfoAlias>,
    pub known_folders: Vec<(String, PathBuf)>,
    pub transfers: Vec<TransferJob>,
    pub undo_stack: Vec<UndoAction>,
    pub redo_stack: Vec<UndoAction>,
    pub preview: Option<PreviewData>,
    preview_cache: Vec<(PreviewCacheKey, PreviewData)>,
    pub tools: PowerToolState,
    pub modal: Option<ActiveModal>,
    pub terminal: TerminalDrawerState,
    pub status_message: Option<String>,
    // Runtime tracking
    next_id: u64,
    latest_preview_req: u64,
    last_batch_collision_req: u64,
    last_prop_multi_req: u64,
    scan_started: [Option<Instant>; 2],
    last_scan_dispatched: [Option<Instant>; 2],
    dwm_apply_frames: u8,
    viewport_size_healed: bool,
    dual_pane_ratio: f32,
    config_dirty_since: Option<Instant>,
    last_viewport_size: Option<(f32, f32)>,
    async_ev_tx: Sender<WorkerEvent>,
    async_ev_rx: Receiver<WorkerEvent>,
    kbd_context_menu: Option<(usize, Pos2, Vec<PathBuf>)>,
    // Automated screenshot QA state
    ephemeral_session: bool,
    screenshot_path: Option<PathBuf>,
    screenshot_started_at: Instant,
    screenshot_frames_left: u8,
    screenshot_requested: bool,
    pending_select_file: Option<PathBuf>,
}

type DriveInfoAlias = crate::model::DriveInfo;

impl VeloApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: CliOptions) -> Self {
        configure_fonts(&cc.egui_ctx);
        crate::tools::preview::warm_syntax_assets();

        let mut config = load_config();
        let is_screenshot = cli.screenshot.is_some();
        let has_cli_dir = cli.dir.is_some() || cli.select_file.is_some() || cli.open_this_pc;
        if let Some(lang) = cli.lang {
            config.language = lang;
        }
        if let Some(theme) = cli.theme {
            config.theme = theme;
        }
        if let Some(style) = cli.style {
            config.ui_style = style;
        }
        if is_screenshot {
            config.dual_pane = cli.dual_pane;
            config.show_preview = cli.preview;
        } else {
            if cli.dual_pane {
                config.dual_pane = true;
            }
            if cli.preview {
                config.show_preview = true;
            }
        }
        let cli_view_mode = parse_cli_view_mode();
        if let Some(vm) = cli_view_mode {
            config.default_view_mode = vm;
        }

        sync_worker_config(&config);

        let palette = apply_theme_from_config(&cc.egui_ctx, &config);
        let workers = spawn_worker_runtime(cc.egui_ctx.clone());
        let (async_ev_tx, async_ev_rx) = unbounded();

        let fallback_dir = dirs::home_dir()
            .filter(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from("C:\\"));
        let start_dir = if let Some(dir) = cli.dir.filter(|p| p.exists()) {
            normalize_win_path(&dir)
        } else {
            match config.startup_mode {
                StartupMode::CustomPath
                    if !config.startup_path.as_os_str().is_empty()
                        && config.startup_path.exists() =>
                {
                    config.startup_path.clone()
                }
                _ => fallback_dir.clone(),
            }
        };

        let default_vm = cli_view_mode.unwrap_or(config.default_view_mode);
        let mut left_pane = PaneState::new(0, start_dir.clone(), default_vm);
        let mut right_pane = PaneState::new(1, start_dir.clone(), default_vm);
        let mut active_pane = 0usize;

        for pane in [&mut left_pane, &mut right_pane] {
            let t = pane.current_tab_mut();
            t.sort_column = config.default_sort_col;
            t.sort_direction = config.default_sort_dir;
        }

        let mut next_id = 10u64;
        let alloc_startup_id = |counter: &mut u64| -> u64 {
            let id = *counter;
            *counter += 1;
            id
        };

        if !has_cli_dir {
            let restore_snap = match config.startup_mode {
                StartupMode::LastSession if config.restore_tabs_on_startup => {
                    config.last_session.clone()
                }
                StartupMode::Workspace => config
                    .workspaces
                    .iter()
                    .find(|w| w.name == config.startup_workspace)
                    .cloned(),
                _ => None,
            };
            if let Some(ws) = restore_snap {
                if !cli.dual_pane {
                    config.dual_pane = ws.dual_pane;
                }
                if !cli.preview {
                    config.show_preview = ws.show_preview;
                }
                active_pane = ws.active_pane.min(1);
                restore_pane_from_snapshot(&mut left_pane, &ws.left_pane, &mut next_id);
                restore_pane_from_snapshot(&mut right_pane, &ws.right_pane, &mut next_id);
                if let Some(vm) = cli_view_mode {
                    left_pane.current_tab_mut().view_mode = vm;
                    right_pane.current_tab_mut().view_mode = vm;
                }
            }
        }
        let _ = alloc_startup_id(&mut next_id);

        if cli.open_this_pc {
            left_pane.current_tab_mut().virtual_view = Some(VirtualView::ThisPc);
            left_pane.current_tab_mut().loading = false;
            left_pane.address_input = tr(config.language, "nav.this_pc").to_string();
        }

        let active_dir = if active_pane == 0 {
            left_pane.current_tab().path.clone()
        } else {
            right_pane.current_tab().path.clone()
        };

        let mut tools = PowerToolState {
            dup_min_size_kb: 1,
            dup_roots: vec![active_dir.clone()],
            dup_roots_text: active_dir.display().to_string(),
            archive_extract_dest: active_dir.clone(),
            diff_recursive: true,
            ..Default::default()
        };
        let mut modal = None;
        if let Some(sec) = cli.open_settings_section {
            shared_state(&cc.egui_ctx).lock().unwrap().settings_section = sec;
        }
        if let Some(prop_path) = cli.open_properties.as_ref().filter(|p| p.exists()) {
            let norm = normalize_win_path(prop_path);
            if let Some(entry) = entry_from_path_for_properties(&norm) {
                let is_dir = entry.is_dir();
                let calc_dir = is_dir && config.calculate_dir_size_on_properties;
                let symlink_target = if entry.kind.is_symlink() {
                    std::fs::read_link(&norm).ok()
                } else {
                    None
                };
                let rename_input = entry.name.clone();
                modal = Some(ActiveModal::Properties {
                    entry: Box::new(entry),
                    hashes: None,
                    computing_hashes: false,
                    dir_stats: None,
                    computing_dir_size: calc_dir,
                    symlink_target,
                    verify_hash_input: String::new(),
                    rename_input,
                    attributes_error: None,
                });
                if calc_dir {
                    let request_id = alloc_startup_id(&mut next_id);
                    let _ = workers.tx.send(WorkerRequest::ComputeDirSize {
                        request_id,
                        path: norm,
                    });
                }
            }
        } else if cli.open_updater {
            modal = Some(ActiveModal::UpdateDialog);
        } else if cli.open_recycle_bin {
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
                        root: active_dir.clone(),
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
                ActiveTool::Search => {
                    tools.active_tool = Some(ActiveTool::Search);
                    tools.search_query = Some(crate::model::SearchQuery {
                        root: active_dir.clone(),
                        name_pattern: String::new(),
                        content_pattern: None,
                        use_regex: false,
                        case_sensitive: false,
                        respect_gitignore: true,
                        max_results: 1000,
                    });
                }
                ActiveTool::Network => {
                    shared_state(&cc.egui_ctx)
                        .lock()
                        .unwrap()
                        .network_hub
                        .available_letters = network::available_drive_letters();
                    modal = Some(ActiveModal::NetworkHub);
                }
                other => tools.active_tool = Some(other),
            }
        }

        // Kick off initial async drive enumeration & directory scans.
        let _ = workers.tx.send(WorkerRequest::RefreshDrives);
        if left_pane.current_tab().virtual_view != Some(VirtualView::ThisPc) {
            send_scan_request(&workers.tx, 0, left_pane.current_tab_mut(), &config);
        }
        let now = Instant::now();
        let right_started = if config.dual_pane {
            send_scan_request(&workers.tx, 1, right_pane.current_tab_mut(), &config);
            Some(now)
        } else {
            None
        };

        let terminal = TerminalDrawerState {
            open: cli.open_terminal,
            height: config.terminal_default_height,
            ..Default::default()
        };

        let updated_from = cli.updated_from.clone();

        let initial_known_folders = windows_api::known_folders();
        {
            let shared = shared_state(&cc.egui_ctx);
            let mut g = shared.lock().unwrap();
            g.known_folders_snapshot = initial_known_folders.clone();
        }

        let app = Self {
            config,
            palette,
            workers,
            left_pane,
            right_pane,
            active_pane,
            drives: Vec::new(),
            known_folders: initial_known_folders,
            transfers: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preview: None,
            preview_cache: Vec::new(),
            tools,
            modal,
            terminal,
            status_message: None,
            next_id,
            latest_preview_req: 0,
            last_batch_collision_req: 0,
            last_prop_multi_req: 0,
            scan_started: [Some(now), right_started],
            last_scan_dispatched: [Some(now), right_started],
            dwm_apply_frames: 0,
            viewport_size_healed: false,
            dual_pane_ratio: 0.5,
            config_dirty_since: None,
            last_viewport_size: None,
            async_ev_tx,
            async_ev_rx,
            kbd_context_menu: None,
            ephemeral_session: is_screenshot,
            screenshot_path: cli.screenshot,
            screenshot_started_at: Instant::now(),
            screenshot_frames_left: 6,
            screenshot_requested: false,
            pending_select_file: cli.select_file.as_deref().map(normalize_win_path),
        };
        app.sync_quick_jump_state(&cc.egui_ctx);

        if let Some(from_ver) = updated_from {
            app.push_toast(
                &cc.egui_ctx,
                tr_fmt(
                    app.config.language,
                    "update.welcome_toast",
                    &[("from", &from_ver), ("to", env!("CARGO_PKG_VERSION"))],
                ),
                ToastKind::Success,
            );
        }

        let now_unix = chrono::Utc::now().timestamp();
        if app.config.auto_check_updates
            && !is_screenshot
            && now_unix.saturating_sub(app.config.last_update_check_unix) >= 6 * 3600
        {
            shared_state(&cc.egui_ctx).lock().unwrap().update_state = UpdateState::Checking;
            let _ = app.workers.tx.send(WorkerRequest::CheckForUpdates {
                include_prereleases: app.config.update_include_prereleases,
                manual: false,
            });
        }

        app
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn mark_config_dirty(&mut self) {
        if self.ephemeral_session {
            return;
        }
        self.config_dirty_since = Some(Instant::now());
    }

    fn flush_config_async(&mut self) {
        self.config_dirty_since = None;
        if self.ephemeral_session {
            return;
        }
        let _ = self.workers.tx.send(WorkerRequest::SaveConfigAsync {
            config: Box::new(self.config.clone()),
        });
    }

    fn apply_dwm_chrome(&self) {
        windows_api::apply_window_chrome(
            0,
            self.config.theme.is_dark(),
            [
                self.palette.bg_secondary.r(),
                self.palette.bg_secondary.g(),
                self.palette.bg_secondary.b(),
            ],
            [
                self.palette.text_primary.r(),
                self.palette.text_primary.g(),
                self.palette.text_primary.b(),
            ],
            [
                self.palette.border.r(),
                self.palette.border.g(),
                self.palette.border.b(),
            ],
        );
    }

    fn reapply_theme_and_worker_config(&mut self, ctx: &egui::Context) {
        sync_worker_config(&self.config);
        self.palette = apply_theme_from_config(ctx, &self.config);
        self.apply_dwm_chrome();
    }

    fn push_undo(&mut self, action: UndoAction) {
        self.undo_stack.push(action);
        let limit = self.config.undo_history_limit.clamp(10, 500);
        if self.undo_stack.len() > limit {
            let excess = self.undo_stack.len() - limit;
            self.undo_stack.drain(0..excess);
        }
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
        tab.scroll_to_cursor = true;
        tab.recompute_selected_bytes();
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
        let cfg = &self.config;
        let tab = if pane_id == 0 {
            self.left_pane.current_tab_mut()
        } else {
            self.right_pane.current_tab_mut()
        };
        send_scan_request(&self.workers.tx, pane_id, tab, cfg);
        let now = Instant::now();
        if pane_id < 2 {
            self.scan_started[pane_id] = Some(now);
            self.last_scan_dispatched[pane_id] = Some(now);
        }
    }

    fn sync_pane_watch(&self, pane_id: usize) {
        let path = self.pane_ref(pane_id).current_tab().path.clone();
        let _ = self
            .workers
            .tx
            .send(WorkerRequest::WatchDir { pane_id, path });
    }

    fn navigate_pane(&mut self, pane_id: usize, target: PathBuf, record_history: bool) {
        let (prev_path, was_virtual) = {
            let tab = self.pane_mut(pane_id).current_tab_mut();
            let p = tab.path.clone();
            let v = tab.virtual_view.take().is_some();
            (p, v)
        };
        if prev_path == target && !was_virtual {
            self.trigger_scan(pane_id);
            return;
        }
        {
            let pane = self.pane_mut(pane_id);
            let tab = pane.current_tab_mut();
            tab.virtual_view = None;
            if record_history && prev_path != target {
                tab.back_history.push(prev_path);
                if tab.back_history.len() > MAX_BACK_HISTORY {
                    let excess = tab.back_history.len() - MAX_BACK_HISTORY;
                    tab.back_history.drain(0..excess);
                }
                tab.forward_history.clear();
            }
            tab.path = target.clone();
            tab.title = dir_title(&target);
            tab.selected.clear();
            tab.selected_bytes = 0;
            tab.anchor_index = None;
            tab.cursor_index = None;
            tab.folder_sizes.clear();
            pane.address_input = target.display().to_string();
        }
        self.config.recent_paths.retain(|p| p != &target);
        self.config.recent_paths.insert(0, target);
        if self.config.recent_paths.len() > MAX_RECENT_PATHS {
            self.config.recent_paths.truncate(MAX_RECENT_PATHS);
        }
        self.mark_config_dirty();
        self.trigger_scan(pane_id);
    }

    fn sync_quick_jump_state(&self, ctx: &egui::Context) {
        let mut pool: Vec<PathBuf> = self.drives.iter().map(|d| d.path.clone()).collect();
        pool.extend(self.known_folders.iter().map(|(_, p)| p.clone()));
        pool.extend(self.config.recent_paths.iter().cloned());

        let lang = self.config.language;
        let shared = shared_state(ctx);
        let mut g = shared.lock().unwrap();
        g.set_autocomplete_paths(pool);
        g.quick_jump_recent = self.config.recent_paths.clone();
        g.quick_jump_pinned = self
            .config
            .pinned
            .iter()
            .map(|p| (p.label.clone(), p.path.clone()))
            .collect();
        g.quick_jump_known = self
            .known_folders
            .iter()
            .map(|(k, p)| (tr(lang, k).to_string(), p.clone()))
            .collect();
        g.quick_jump_drives = self
            .drives
            .iter()
            .map(|d| {
                let lbl = if d.label.trim().is_empty() {
                    tr(lang, "sidebar.local_disk")
                } else {
                    d.label.as_str()
                };
                (format!("{lbl} ({})", d.letter), d.path.clone())
            })
            .collect();
    }

    fn push_toast(&self, ctx: &egui::Context, message: impl Into<String>, kind: ToastKind) {
        let msg = message.into();
        let shared = shared_state(ctx);
        let mut g = shared.lock().unwrap();
        g.toasts.push(ToastItem {
            message: msg,
            kind,
            created_at: Instant::now(),
        });
        if g.toasts.len() > 4 {
            let excess = g.toasts.len() - 4;
            g.toasts.drain(0..excess);
        }
    }

    fn effective_syntax_theme(&self) -> String {
        if self.config.syntax_theme == "base16-ocean.dark" && !self.config.theme.is_dark() {
            "InspiredGitHub".to_string()
        } else {
            self.config.syntax_theme.clone()
        }
    }

    fn preview_cache_key_for(&self, path: &Path) -> Option<PreviewCacheKey> {
        let entry = self.find_cached_entry(path)?;
        Some((
            path.to_path_buf(),
            entry.size,
            entry.modified.map(|dt| dt.timestamp_millis()),
            self.effective_syntax_theme(),
            self.config.preview_hex_fallback,
        ))
    }

    fn request_preview_for(&mut self, path: PathBuf) {
        if self.config.skip_cloud_placeholders {
            if let Some(entry) = self.find_cached_entry(&path) {
                if entry.attributes.is_cloud_only() {
                    self.preview = Some(PreviewData {
                        path,
                        file_size: entry.size,
                        content: PreviewContent::Empty,
                    });
                    return;
                }
            }
        }
        if let Some(key) = self.preview_cache_key_for(&path) {
            if let Some(pos) = self.preview_cache.iter().position(|(k, _)| *k == key) {
                let item = self.preview_cache.remove(pos);
                let data = item.1.clone();
                self.preview_cache.push(item);
                self.preview = Some(data);
                return;
            }
        }
        let req_id = self.alloc_id();
        self.latest_preview_req = req_id;
        let max_bytes = self.config.preview_max_kb.clamp(64, 4096) * 1024;
        let _ = self.workers.tx.send(WorkerRequest::LoadPreviewConfigured {
            request_id: req_id,
            path,
            max_bytes,
            syntax_theme: self.effective_syntax_theme(),
            hex_fallback: self.config.preview_hex_fallback,
        });
    }

    fn find_cached_entry(&self, path: &Path) -> Option<FileEntry> {
        for pane in [&self.left_pane, &self.right_pane] {
            for tab in &pane.tabs {
                if let Some(found) = tab.entries.iter().find(|e| e.path == path) {
                    return Some(found.clone());
                }
            }
        }
        None
    }

    fn dispatch_batch_rename_preview(&mut self) {
        let targets = selected_or_all_entries(self.active_pane_ref().current_tab());
        self.tools.rename_previews = batch_rename::preview_batch_rename_fast(
            &targets,
            std::slice::from_ref(&self.tools.rename_rules),
        );
        self.tools.rename_external_collisions.clear();
        let check_paths: Vec<PathBuf> = self
            .tools
            .rename_previews
            .iter()
            .filter(|p| p.changed && !p.is_invalid)
            .map(|p| p.new_path.clone())
            .collect();
        if !check_paths.is_empty() {
            let req_id = self.alloc_id();
            self.last_batch_collision_req = req_id;
            let _ = self
                .workers
                .tx
                .send(WorkerRequest::CheckBatchRenameCollisions {
                    request_id: req_id,
                    paths: check_paths,
                });
        }
    }

    fn open_single_or_archive(&mut self, pane_id: usize, path: PathBuf) {
        let cached = self.find_cached_entry(&path);
        let is_dir = cached.as_ref().map_or_else(|| path.is_dir(), |e| e.is_dir());
        if is_dir {
            self.navigate_pane(pane_id, path, true);
            return;
        }
        let is_zip = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if self.config.open_archives_internally && is_zip {
            self.open_archive_in_tool(path);
            return;
        }
        if let Err(e) = windows_api::shell_open(&path) {
            self.status_message = Some(e);
        }
    }

    fn open_archive_in_tool(&mut self, path: PathBuf) {
        let job_id = self.alloc_id();
        self.tools.active_tool = Some(ActiveTool::Archive);
        self.tools.archive_path = Some(path.clone());
        self.tools.archive_filter.clear();
        self.tools.archive_selected.clear();
        self.tools.archive_overwrite_policy = self.config.default_conflict_policy;
        self.tools.archive_extract_dest = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.active_pane_ref().current_tab().path.clone());
        let _ = self.workers.tx.send(WorkerRequest::ListArchive {
            job_id,
            archive_path: path,
        });
    }

    fn paste_clipboard_into(&mut self, ctx: &egui::Context, dest: PathBuf) {
        match windows_api::clipboard_get_files() {
            Ok((sources, is_cut)) if !sources.is_empty() => {
                let kind = if is_cut {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    g.clear_cut_paths();
                    g.clipboard_count = 0;
                    g.clipboard_is_cut = false;
                    TransferKind::Move
                } else {
                    TransferKind::Copy
                };
                self.enqueue_transfer(kind, sources, dest);
            }
            Ok(_) => {}
            Err(e) => self.push_toast(ctx, e, ToastKind::Error),
        }
    }

    fn maybe_pop_next_conflict(&mut self, ctx: &egui::Context) {
        if self.modal.is_none() {
            if let Some(next) = shared_state(ctx).lock().unwrap().pop_conflict() {
                self.modal = Some(ActiveModal::TransferConflict {
                    conflict: next,
                    apply_to_all: false,
                });
            }
        }
    }

    fn drain_worker_events(&mut self, ctx: &egui::Context) {
        let active_tag_filter = shared_state(ctx).lock().unwrap().active_tag_filter;

        let mut incoming: Vec<WorkerEvent> = Vec::new();
        while let Ok(ev) = self.workers.rx.try_recv() {
            incoming.push(ev);
        }
        while let Ok(ev) = self.async_ev_rx.try_recv() {
            incoming.push(ev);
        }

        for ev in incoming {
            self.handle_worker_event(ctx, ev, active_tag_filter);
        }
    }

    fn handle_worker_event(
        &mut self,
        ctx: &egui::Context,
        ev: WorkerEvent,
        active_tag_filter: Option<TagColor>,
    ) {
        let lang = self.config.language;
        match ev {
            WorkerEvent::DrivesLoaded {
                drives,
                known_folders,
            } => {
                self.drives = drives.clone();
                self.known_folders = known_folders.clone();
                {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    g.drives_snapshot = drives;
                    g.known_folders_snapshot = known_folders;
                    g.network_hub.available_letters = network::available_drive_letters();
                }
                self.sync_quick_jump_state(ctx);
            }
            WorkerEvent::TreeChildrenLoaded { parent, children } => {
                shared_state(ctx)
                    .lock()
                    .unwrap()
                    .set_tree_children(parent, children);
            }
            WorkerEvent::SiblingDirsLoaded {
                pane_id,
                tab_id,
                parent,
                siblings,
            } => {
                if self.pane_ref(pane_id).current_tab().id == tab_id {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    if g.sibling_dirs.len() >= MAX_SIBLING_CACHE && !g.sibling_dirs.contains_key(&parent) {
                        if let Some(old_k) = g.sibling_dirs.keys().next().cloned() {
                            g.sibling_dirs.remove(&old_k);
                        }
                    }
                    g.sibling_dirs.insert(parent, siblings);
                }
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
                        shared_state(ctx).lock().unwrap().scan_latency_ms[pane_id] = Some(ms);
                    }
                }

                for e in &mut entries {
                    if let Some(tag) = self.config.tags.get(&e.path) {
                        e.tag = Some(*tag);
                    }
                }

                let folders_first = self.config.folders_first;
                let natural_sort = self.config.natural_sort;
                let auto_folder_mode = self.config.auto_folder_sizes;
                let is_active_pane = pane_id == self.active_pane;
                let mut first_preview_candidate: Option<PathBuf> = None;
                let mut selected_initial: Option<PathBuf> = None;
                let pending_sel = self.pending_select_file.clone();
                let mut auto_dirs_to_compute: Vec<PathBuf> = Vec::new();

                {
                    let pane = self.pane_mut(pane_id);
                    if !pane.address_editing && pane.current_tab().id == tab_id {
                        pane.address_input = path.display().to_string();
                    }
                    if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.path = path.clone();
                        tab.title = dir_title(&path);
                        let worker_already_sorted =
                            tab.sort_column != SortColumn::Size || tab.folder_sizes.is_empty();
                        tab.set_entries(entries);
                        tab.git_branch = git_branch;
                        tab.loading = false;
                        tab.error = None;
                        if worker_already_sorted {
                            filter_tab_only(tab, active_tag_filter);
                        } else {
                            sort_and_filter_tab(tab, folders_first, natural_sort, active_tag_filter);
                        }
                        if let Some(ref target_sel) = pending_sel {
                            if let Some(vis_pos) = tab.filtered_indices.iter().position(|&idx| {
                                crate::fs_core::watcher::paths_equal_ci(
                                    &tab.entries[idx].path,
                                    target_sel,
                                )
                            }) {
                                let matched_path = tab.entries[tab.filtered_indices[vis_pos]].path.clone();
                                tab.selected.clear();
                                tab.selected.insert(matched_path.clone());
                                tab.anchor_index = Some(vis_pos);
                                tab.cursor_index = Some(vis_pos);
                                tab.scroll_to_cursor = true;
                                tab.recompute_selected_bytes();
                                selected_initial = Some(matched_path);
                            }
                        }
                        if let Some(&first_idx) = tab.filtered_indices.first() {
                            first_preview_candidate = Some(tab.entries[first_idx].path.clone());
                        }
                        if auto_folder_mode != AutoFolderSizeMode::Off {
                            let limit = if auto_folder_mode == AutoFolderSizeMode::VisibleSmallOnly {
                                tab.last_viewport_rows.max(24)
                            } else {
                                usize::MAX
                            };
                            auto_dirs_to_compute = tab
                                .filtered_indices
                                .iter()
                                .filter_map(|&idx| {
                                    let e = &tab.entries[idx];
                                    (e.is_dir() && !tab.folder_sizes.contains_key(&e.path))
                                        .then(|| e.path.clone())
                                })
                                .take(limit)
                                .collect();
                        }
                    }
                }

                if !auto_dirs_to_compute.is_empty() {
                    let _ = self.workers.tx.send(WorkerRequest::ComputeFolderSizes {
                        pane_id,
                        tab_id,
                        dirs: auto_dirs_to_compute,
                    });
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
                    self.dispatch_batch_rename_preview();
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
                        let has_updates = tab
                            .entries
                            .iter()
                            .any(|e| statuses.contains_key(&e.path) || e.git_status.is_some());
                        if has_updates {
                            for entry in tab.entries_mut() {
                                entry.git_status = statuses.get(&entry.path).copied();
                            }
                        }
                    }
                }
            }
            WorkerEvent::DirChanged { pane_id, path } => {
                let recently_dispatched = pane_id < 2
                    && self.last_scan_dispatched[pane_id]
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(180));
                if !recently_dispatched && self.pane_ref(pane_id).current_tab().path == path {
                    self.trigger_scan(pane_id);
                }
            }
            WorkerEvent::PreviewLoaded { request_id, data } => {
                if let Some(key) = self.preview_cache_key_for(&data.path) {
                    if let Some(pos) = self.preview_cache.iter().position(|(k, _)| *k == key) {
                        self.preview_cache.remove(pos);
                    }
                    self.preview_cache.push((key, data.clone()));
                    if self.preview_cache.len() > MAX_PREVIEW_CACHE {
                        self.preview_cache.remove(0);
                    }
                }
                if request_id == self.latest_preview_req || self.preview.is_none() {
                    self.preview = Some(data);
                }
            }
            WorkerEvent::TransferProgress { job } => {
                if let Some(existing) = self.transfers.iter_mut().find(|j| j.id == job.id) {
                    *existing = job;
                } else {
                    self.transfers.push(job);
                    self.prune_completed_transfers(ctx);
                }
            }
            WorkerEvent::TransferConflict { conflict } => {
                if self.modal.is_none() {
                    self.modal = Some(ActiveModal::TransferConflict {
                        conflict,
                        apply_to_all: false,
                    });
                } else {
                    shared_state(ctx).lock().unwrap().enqueue_conflict(conflict);
                }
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
                    self.push_undo(undo);
                    self.redo_stack.clear();
                }
                if let Some(err) = error {
                    shared_state(ctx)
                        .lock()
                        .unwrap()
                        .transfer_errors
                        .insert(job_id, err.clone());
                    self.push_toast(ctx, err, ToastKind::Error);
                }
                self.prune_completed_transfers(ctx);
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
                self.push_toast(ctx, message, ToastKind::Success);
                if let Some(undo) = undo_action {
                    self.push_undo(undo);
                    self.redo_stack.clear();
                }
                self.trigger_scan(pane_id);
                if self.config.dual_pane {
                    self.trigger_scan(1 - pane_id);
                }
            }
            WorkerEvent::UndoComplete {
                pane_id,
                message,
                redo_action,
            } => {
                self.push_toast(ctx, message, ToastKind::Info);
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
                self.push_toast(ctx, message, ToastKind::Info);
                if let Some(undo) = undo_action {
                    self.push_undo(undo);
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
            WorkerEvent::MultiDirSizeComputed {
                request_id,
                total_bytes,
                file_count,
                dir_count,
            } => {
                if request_id == self.last_prop_multi_req {
                    if let Some(ActiveModal::PropertiesMulti(agg)) = &mut self.modal {
                        agg.total_bytes = total_bytes;
                        agg.file_count = file_count;
                        agg.dir_count = dir_count;
                        agg.computing_size = false;
                    }
                }
            }
            WorkerEvent::FolderSizeUpdated {
                pane_id,
                tab_id,
                path,
                total_bytes,
            } => {
                let folders_first = self.config.folders_first;
                let natural_sort = self.config.natural_sort;
                let pane = self.pane_mut(pane_id);
                if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.folder_sizes.insert(path, total_bytes);
                    if tab.sort_column == SortColumn::Size {
                        sort_and_filter_tab(tab, folders_first, natural_sort, active_tag_filter);
                    } else {
                        tab.recompute_cached_stats();
                    }
                }
            }
            WorkerEvent::BatchRenameCollisionsChecked {
                request_id,
                external_collisions,
            } => {
                if request_id == self.last_batch_collision_req {
                    self.tools.rename_external_collisions =
                        external_collisions.into_iter().collect();
                }
            }
            WorkerEvent::AttributesUpdated {
                pane_id,
                path,
                attributes,
                error,
            } => {
                if let Some(ActiveModal::Properties {
                    entry,
                    attributes_error,
                    ..
                }) = &mut self.modal
                {
                    if entry.path == path {
                        entry.attributes = attributes;
                        *attributes_error = error;
                    }
                }
                let pane = self.pane_mut(pane_id);
                for tab in &mut pane.tabs {
                    if tab.entries.iter().any(|e| e.path == path) {
                        for e in tab.entries_mut() {
                            if e.path == path {
                                e.attributes = attributes;
                            }
                        }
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
                    self.push_toast(
                        ctx,
                        format!("{}: {total_hits}", tr(lang, "search.hits")),
                        ToastKind::Info,
                    );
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
                self.push_toast(ctx, message, ToastKind::Success);
                self.trigger_scan(self.active_pane);
                if self.config.dual_pane {
                    self.trigger_scan(1 - self.active_pane);
                }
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
                        *slot = Some(Box::new(hashes));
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
                if self.terminal.log.len() > 200 {
                    let excess = self.terminal.log.len() - 200;
                    self.terminal.log.drain(..excess);
                }
                self.terminal.running = false;
                if self.terminal.open {
                    self.terminal.focus_input = true;
                }
            }
            WorkerEvent::ConfigSaved { result } => {
                if let Err(err) = result {
                    self.push_toast(ctx, err, ToastKind::Error);
                }
            }
            WorkerEvent::ConfigExported { path, result } => match result {
                Ok(()) => {
                    let p_str = path.display().to_string();
                    self.push_toast(
                        ctx,
                        tr_fmt(lang, "toast.config_exported", &[("path", &p_str)]),
                        ToastKind::Success,
                    );
                }
                Err(err) => self.push_toast(ctx, err, ToastKind::Error),
            },
            WorkerEvent::ConfigImported { path, result } => match result {
                Ok(new_cfg) => {
                    self.config = (*new_cfg).sanitized();
                    self.terminal.height = self.config.terminal_default_height;
                    self.reapply_theme_and_worker_config(ctx);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.flush_config_async();
                    let p_str = path.display().to_string();
                    self.push_toast(
                        ctx,
                        tr_fmt(self.config.language, "toast.config_imported", &[("path", &p_str)]),
                        ToastKind::Success,
                    );
                }
                Err(err) => self.push_toast(ctx, err, ToastKind::Error),
            },
            WorkerEvent::SystemIntegrationStatusLoaded { status } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                g.system_status = Some(status);
                g.system_status_loading = false;
            }
            WorkerEvent::SystemIntegrationActionFinished {
                message,
                status,
                is_error,
            } => {
                {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    g.system_status = Some(status);
                    g.system_status_loading = false;
                }
                self.push_toast(
                    ctx,
                    message,
                    if is_error {
                        ToastKind::Error
                    } else {
                        ToastKind::Success
                    },
                );
            }
            WorkerEvent::UpdateCheckFinished {
                result,
                manual,
                checked_at_unix,
            } => {
                self.config.last_update_check_unix = checked_at_unix;
                self.mark_config_dirty();
                match result {
                    Ok(UpdateCheckOutcome::UpToDate {
                        current_version, ..
                    }) => {
                        shared_state(ctx).lock().unwrap().update_state =
                            UpdateState::UpToDate { checked_at_unix };
                        if manual {
                            self.push_toast(
                                ctx,
                                tr_fmt(
                                    lang,
                                    "update.up_to_date_ver",
                                    &[("version", &current_version)],
                                ),
                                ToastKind::Success,
                            );
                        }
                    }
                    Ok(UpdateCheckOutcome::UpdateAvailable(release)) => {
                        let is_skipped = !manual
                            && !self.config.skipped_update_version.is_empty()
                            && self
                                .config
                                .skipped_update_version
                                .eq_ignore_ascii_case(&release.version);
                        if is_skipped {
                            shared_state(ctx).lock().unwrap().update_state =
                                UpdateState::UpToDate { checked_at_unix };
                        } else if self.config.auto_download_updates {
                            shared_state(ctx).lock().unwrap().update_state =
                                UpdateState::Downloading {
                                    release: release.clone(),
                                    downloaded_bytes: 0,
                                    total_bytes: release.asset_size,
                                };
                            let _ = self
                                .workers
                                .tx
                                .send(WorkerRequest::DownloadUpdate { release });
                        } else {
                            shared_state(ctx).lock().unwrap().update_state =
                                UpdateState::Available(release.clone());
                            if manual {
                                self.modal = Some(ActiveModal::UpdateDialog);
                            } else {
                                self.push_toast(
                                    ctx,
                                    tr_fmt(
                                        lang,
                                        "update.available_toast",
                                        &[("version", &release.version)],
                                    ),
                                    ToastKind::Info,
                                );
                            }
                        }
                    }
                    Err(err) => {
                        shared_state(ctx).lock().unwrap().update_state =
                            UpdateState::Error(err.clone());
                        if manual {
                            self.push_toast(ctx, err, ToastKind::Error);
                        }
                    }
                }
            }
            WorkerEvent::UpdateDownloadProgress {
                downloaded_bytes,
                total_bytes,
            } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                if let UpdateState::Downloading {
                    downloaded_bytes: d,
                    total_bytes: t,
                    ..
                } = &mut g.update_state
                {
                    *d = downloaded_bytes;
                    if total_bytes.is_some() {
                        *t = total_bytes;
                    }
                }
            }
            WorkerEvent::UpdateVerifying => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                if let UpdateState::Downloading { release, .. } = &g.update_state {
                    g.update_state = UpdateState::Verifying {
                        release: release.clone(),
                    };
                }
            }
            WorkerEvent::UpdateReadyToInstall {
                release,
                staged_exe,
                verified_sha256,
            } => {
                shared_state(ctx).lock().unwrap().update_state = UpdateState::ReadyToInstall {
                    release: release.clone(),
                    staged_exe,
                    verified_sha256,
                };
                self.push_toast(
                    ctx,
                    tr_fmt(lang, "update.ready_toast", &[("version", &release.version)]),
                    ToastKind::Success,
                );
            }
            WorkerEvent::UpdateFailed { message, cancelled } => {
                if cancelled {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    let next_state = match &g.update_state {
                        UpdateState::Downloading { release, .. }
                        | UpdateState::Verifying { release } => {
                            UpdateState::Available(release.clone())
                        }
                        _ => UpdateState::Idle,
                    };
                    g.update_state = next_state;
                    drop(g);
                    self.push_toast(ctx, tr(lang, "update.cancelled_toast"), ToastKind::Info);
                } else {
                    shared_state(ctx).lock().unwrap().update_state =
                        UpdateState::Error(message.clone());
                    self.push_toast(ctx, message, ToastKind::Error);
                }
            }
            WorkerEvent::WslDistrosLoaded { distros } => {
                shared_state(ctx).lock().unwrap().wsl_distros = distros;
            }
            WorkerEvent::NetworkDriveMapped {
                request_id: _,
                mapped_path,
                open_after_connect,
            } => {
                {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    g.network_hub.connecting = false;
                    g.network_hub.available_letters = network::available_drive_letters();
                    if let Err(err) = &mapped_path {
                        g.network_hub.status_error = Some(err.clone());
                    } else {
                        g.network_hub.status_error = None;
                    }
                }
                match mapped_path {
                    Ok(target) => {
                        let _ = self.workers.tx.send(WorkerRequest::RefreshDrives);
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "net.connected_toast", &[("target", &target)]),
                            ToastKind::Success,
                        );
                        if open_after_connect {
                            let nav_path = PathBuf::from(&target);
                            self.navigate_pane(self.active_pane, nav_path, true);
                            if matches!(self.modal, Some(ActiveModal::NetworkHub)) {
                                self.modal = None;
                            }
                        }
                    }
                    Err(err) => {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
            }
            WorkerEvent::NetworkDriveDisconnected { target, result } => {
                let _ = self.workers.tx.send(WorkerRequest::RefreshDrives);
                match result {
                    Ok(()) => {
                        shared_state(ctx).lock().unwrap().network_hub.available_letters =
                            network::available_drive_letters();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "net.disconnected_toast", &[("target", &target)]),
                            ToastKind::Success,
                        );
                    }
                    Err(err) => {
                        shared_state(ctx).lock().unwrap().network_hub.status_error =
                            Some(err.clone());
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
            }
            WorkerEvent::LanHostsDiscovered { request_id: _, hosts } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                g.network_hub.lan_scanning = false;
                match hosts {
                    Ok(list) => {
                        g.network_hub.lan_hosts = list;
                        g.network_hub.status_error = None;
                    }
                    Err(err) => {
                        g.network_hub.status_error = Some(err);
                    }
                }
            }
            WorkerEvent::ServerSharesListed {
                request_id: _,
                server,
                shares,
            } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                g.network_hub.shares_loading = None;
                match shares {
                    Ok(list) => {
                        g.network_hub.host_shares.insert(server, list);
                        g.network_hub.status_error = None;
                    }
                    Err(err) => {
                        g.network_hub.status_error = Some(err);
                    }
                }
            }
            WorkerEvent::NetworkTestCompleted { request_id: _, result } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                g.network_hub.testing = false;
                g.network_hub.test_result = Some(result);
            }
            WorkerEvent::RemoteDirListed {
                request_id: _,
                remote_dir,
                entries,
            } => {
                let shared = shared_state(ctx);
                let mut g = shared.lock().unwrap();
                g.remote_browser.loading = false;
                match entries {
                    Ok(list) => {
                        g.remote_browser.current_dir = remote_dir.clone();
                        g.remote_browser.path_input = remote_dir;
                        g.remote_browser.entries = list;
                        g.remote_browser.selected = None;
                        g.remote_browser.error = None;
                    }
                    Err(err) => {
                        g.remote_browser.error = Some(err);
                    }
                }
            }
            WorkerEvent::RemoteOpFinished {
                request_id: _,
                message,
            } => {
                match message {
                    Ok(msg) => {
                        self.push_toast(ctx, msg, ToastKind::Success);
                        self.trigger_scan(self.active_pane);
                        let rb = shared_state(ctx).lock().unwrap().remote_browser.clone();
                        if matches!(self.modal, Some(ActiveModal::RemoteBrowser)) {
                            shared_state(ctx).lock().unwrap().remote_browser.loading = true;
                            let id = self.alloc_id();
                            let _ = self.workers.tx.send(WorkerRequest::RemoteListDir {
                                request_id: id,
                                protocol: rb.protocol,
                                host: rb.host,
                                port: rb.port,
                                username: rb.username,
                                password: rb.password,
                                remote_dir: rb.current_dir,
                            });
                        }
                    }
                    Err(err) => {
                        shared_state(ctx).lock().unwrap().remote_browser.loading = false;
                        shared_state(ctx).lock().unwrap().remote_browser.error = Some(err.clone());
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
            }
            WorkerEvent::Error {
                pane_id,
                tab_id,
                context,
                message,
            } => {
                self.push_toast(ctx, format!("{context}: {message}"), ToastKind::Error);
                match context.as_str() {
                    "ScanDir" => {
                        if let Some(pid) = pane_id {
                            let pane = self.pane_mut(pid);
                            if let Some(tid) = tab_id {
                                if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tid) {
                                    tab.loading = false;
                                    tab.error = Some(message);
                                }
                            } else {
                                let tab = pane.current_tab_mut();
                                tab.loading = false;
                                tab.error = Some(message);
                            }
                        } else {
                            for p in [&mut self.left_pane, &mut self.right_pane] {
                                for tab in &mut p.tabs {
                                    if tab.loading {
                                        tab.loading = false;
                                        tab.error = Some(message.clone());
                                    }
                                }
                            }
                        }
                    }
                    "Search" => self.tools.search_running = false,
                    "DiskUsage" => self.tools.treemap_scanning = false,
                    "Duplicates" => self.tools.dup_scanning = false,
                    "CompareDirs" => self.tools.diff_running = false,
                    "ListRecycleBin" | "RestoreRecycleItems" => {
                        if let Some(ActiveModal::RecycleBin { loading, .. }) = &mut self.modal {
                            *loading = false;
                        }
                    }
                    "ComputeHashes" => {
                        if let Some(ActiveModal::Properties {
                            computing_hashes, ..
                        }) = &mut self.modal
                        {
                            *computing_hashes = false;
                        }
                    }
                    "ComputeDirSize" => {
                        if let Some(ActiveModal::Properties {
                            computing_dir_size, ..
                        }) = &mut self.modal
                        {
                            *computing_dir_size = false;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn prune_completed_transfers(&mut self, ctx: &egui::Context) {
        if self.transfers.len() <= MAX_TRANSFERS_HISTORY {
            return;
        }
        let mut excess = self.transfers.len() - MAX_TRANSFERS_HISTORY;
        let mut removed_ids = Vec::new();
        self.transfers.retain(|job| {
            if excess > 0
                && matches!(
                    job.state,
                    TransferState::Completed | TransferState::Cancelled | TransferState::Failed
                )
            {
                excess -= 1;
                removed_ids.push(job.id);
                false
            } else {
                true
            }
        });
        if !removed_ids.is_empty() {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            for id in removed_ids {
                g.transfer_errors.remove(&id);
            }
        }
    }

    fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        let active_tag_filter = shared_state(ctx).lock().unwrap().active_tag_filter;

        for action in actions {
            let lang = self.config.language;
            match action {
                UiAction::Navigate { pane_id, path }
                | UiAction::NavigateSiblingFolder { pane_id, path } => {
                    self.active_pane = pane_id;
                    let resolved = expand_address_input(&path.to_string_lossy());
                    self.navigate_pane(pane_id, resolved, true);
                }
                UiAction::RequestSiblingDirs { pane_id, parent } => {
                    let tab_id = self.pane_ref(pane_id).current_tab().id;
                    let _ = self.workers.tx.send(WorkerRequest::ListSiblingDirs {
                        pane_id,
                        tab_id,
                        parent,
                    });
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
                    self.pane_mut(pane_id).current_tab_mut().folder_sizes.clear();
                    self.trigger_scan(pane_id);
                    let _ = self.workers.tx.send(WorkerRequest::RefreshDrives);
                }
                UiAction::FocusPane(pane_id) => {
                    self.active_pane = pane_id.min(1);
                }
                UiAction::FocusBreadcrumbEdit(pane_id) => {
                    self.active_pane = pane_id.min(1);
                    shared_state(ctx).lock().unwrap().focus_address_pane = Some(pane_id);
                }
                UiAction::NewTab(pane_id) => {
                    let id = self.alloc_id();
                    let vm = self.config.default_view_mode;
                    let sort_col = self.config.default_sort_col;
                    let sort_dir = self.config.default_sort_dir;
                    let cur_path = self.pane_ref(pane_id).current_tab().path.clone();
                    let pane = self.pane_mut(pane_id);
                    let mut tab = TabState::new(id, cur_path, vm);
                    tab.sort_column = sort_col;
                    tab.sort_direction = sort_dir;
                    pane.tabs.push(tab);
                    pane.active_tab = pane.tabs.len() - 1;
                    pane.address_input = pane.current_tab().path.display().to_string();
                    self.trigger_scan(pane_id);
                }
                UiAction::DuplicateTab { pane_id, tab_idx } => {
                    let id = self.alloc_id();
                    let pane = self.pane_mut(pane_id);
                    if let Some(src) = pane.tabs.get(tab_idx).cloned() {
                        let mut dup = TabState::from_snapshot(id, &src.to_snapshot());
                        dup.back_history = src.back_history;
                        dup.forward_history = src.forward_history;
                        dup.filter_text = src.filter_text;
                        let insert_at = (tab_idx + 1).min(pane.tabs.len());
                        pane.tabs.insert(insert_at, dup);
                        pane.active_tab = insert_at;
                        pane.address_input = pane.current_tab().path.display().to_string();
                        self.trigger_scan(pane_id);
                    }
                }
                UiAction::CloseTab { pane_id, tab_idx } => {
                    let closed_snap = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 && tab_idx < pane.tabs.len() {
                            let removed = pane.tabs.remove(tab_idx);
                            if tab_idx < pane.active_tab {
                                pane.active_tab -= 1;
                            } else if pane.active_tab >= pane.tabs.len() {
                                pane.active_tab = pane.tabs.len() - 1;
                            }
                            pane.address_input = pane.current_tab().path.display().to_string();
                            Some(removed.to_closed_snapshot(pane_id, tab_idx))
                        } else {
                            None
                        }
                    };
                    if let Some(snap) = closed_snap {
                        shared_state(ctx).lock().unwrap().push_closed_tab(snap);
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::CloseActiveTab(pane_id) => {
                    let active_idx = self.pane_ref(pane_id).active_tab;
                    let closed_snap = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 && active_idx < pane.tabs.len() {
                            let removed = pane.tabs.remove(active_idx);
                            if pane.active_tab >= pane.tabs.len() {
                                pane.active_tab = pane.tabs.len() - 1;
                            }
                            pane.address_input = pane.current_tab().path.display().to_string();
                            Some(removed.to_closed_snapshot(pane_id, active_idx))
                        } else {
                            None
                        }
                    };
                    if let Some(snap) = closed_snap {
                        shared_state(ctx).lock().unwrap().push_closed_tab(snap);
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::CloseOtherTabs { pane_id, keep_idx } => {
                    let closed = {
                        let pane = self.pane_mut(pane_id);
                        if keep_idx < pane.tabs.len() && pane.tabs.len() > 1 {
                            let kept = pane.tabs[keep_idx].clone();
                            let mut snaps = Vec::new();
                            for (idx, t) in pane.tabs.drain(..).enumerate() {
                                if idx != keep_idx {
                                    snaps.push(t.to_closed_snapshot(pane_id, idx));
                                }
                            }
                            pane.tabs.push(kept);
                            pane.active_tab = 0;
                            pane.address_input = pane.current_tab().path.display().to_string();
                            snaps
                        } else {
                            Vec::new()
                        }
                    };
                    if !closed.is_empty() {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        for s in closed {
                            g.push_closed_tab(s);
                        }
                        drop(g);
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::CloseTabsToRight { pane_id, from_idx } => {
                    let closed = {
                        let pane = self.pane_mut(pane_id);
                        if from_idx + 1 < pane.tabs.len() {
                            let mut snaps = Vec::new();
                            let drained: Vec<_> = pane.tabs.drain((from_idx + 1)..).collect();
                            for (offset, t) in drained.into_iter().enumerate() {
                                snaps.push(t.to_closed_snapshot(pane_id, from_idx + 1 + offset));
                            }
                            if pane.active_tab >= pane.tabs.len() {
                                pane.active_tab = pane.tabs.len() - 1;
                            }
                            pane.address_input = pane.current_tab().path.display().to_string();
                            snaps
                        } else {
                            Vec::new()
                        }
                    };
                    if !closed.is_empty() {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        for s in closed {
                            g.push_closed_tab(s);
                        }
                        drop(g);
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::OpenTabInOtherPane { pane_id, tab_idx } => {
                    let snap = self.pane_ref(pane_id).tabs.get(tab_idx).map(|t| t.to_snapshot());
                    if let Some(ts) = snap {
                        self.config.dual_pane = true;
                        let target_pane = 1 - pane_id;
                        let id = self.alloc_id();
                        let tab = TabState::from_snapshot(id, &ts);
                        let pane = self.pane_mut(target_pane);
                        pane.tabs.push(tab);
                        pane.active_tab = pane.tabs.len() - 1;
                        pane.address_input = pane.current_tab().path.display().to_string();
                        self.active_pane = target_pane;
                        self.trigger_scan(target_pane);
                    }
                }
                UiAction::SelectTab { pane_id, tab_idx } => {
                    let changed = {
                        let pane = self.pane_mut(pane_id);
                        if tab_idx < pane.tabs.len() {
                            pane.active_tab = tab_idx;
                            pane.address_input = pane.current_tab().path.display().to_string();
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::NextTab(pane_id) => {
                    let changed = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 {
                            pane.active_tab = (pane.active_tab + 1) % pane.tabs.len();
                            pane.address_input = pane.current_tab().path.display().to_string();
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::PrevTab(pane_id) => {
                    let changed = {
                        let pane = self.pane_mut(pane_id);
                        if pane.tabs.len() > 1 {
                            pane.active_tab = if pane.active_tab == 0 {
                                pane.tabs.len() - 1
                            } else {
                                pane.active_tab - 1
                            };
                            pane.address_input = pane.current_tab().path.display().to_string();
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        self.sync_pane_watch(pane_id);
                    }
                }
                UiAction::ReopenClosedTab(pane_id) => {
                    let closed = shared_state(ctx).lock().unwrap().pop_closed_tab(pane_id);
                    if let Some(snap) = closed {
                        let id = self.alloc_id();
                        let tab = TabState::from_closed_snapshot(id, &snap);
                        let pane = self.pane_mut(pane_id);
                        let insert_at = snap.tab_idx.min(pane.tabs.len());
                        pane.tabs.insert(insert_at, tab);
                        pane.active_tab = insert_at;
                        pane.address_input = pane.current_tab().path.display().to_string();
                        self.trigger_scan(pane_id);
                    }
                }
                UiAction::ReorderTab {
                    pane_id,
                    from_idx,
                    to_idx,
                } => {
                    let pane = self.pane_mut(pane_id);
                    let len = pane.tabs.len();
                    if from_idx < len && to_idx < len && from_idx != to_idx {
                        let tab = pane.tabs.remove(from_idx);
                        pane.tabs.insert(to_idx, tab);
                        if pane.active_tab == from_idx {
                            pane.active_tab = to_idx;
                        } else if from_idx < pane.active_tab && pane.active_tab <= to_idx {
                            pane.active_tab -= 1;
                        } else if to_idx <= pane.active_tab && pane.active_tab < from_idx {
                            pane.active_tab += 1;
                        }
                    }
                }
                UiAction::SetFilter { pane_id, text } => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.filter_text = text;
                    filter_tab_only(tab, active_tag_filter);
                }
                UiAction::SetSort { pane_id, col } => {
                    let folders_first = self.config.folders_first;
                    let natural_sort = self.config.natural_sort;
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    if tab.sort_column == col {
                        tab.sort_direction = tab.sort_direction.toggle();
                    } else {
                        tab.sort_column = col;
                        tab.sort_direction = SortDirection::Ascending;
                    }
                    sort_and_filter_tab(tab, folders_first, natural_sort, active_tag_filter);
                }
                UiAction::SetGroupBy { pane_id, group_by } => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.group_by = group_by;
                    tab.collapsed_groups.clear();
                }
                UiAction::ToggleGroupCollapsed { pane_id, group_key } => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    if !tab.collapsed_groups.remove(&group_key) {
                        tab.collapsed_groups.insert(group_key);
                    }
                }
                UiAction::SetViewMode { pane_id, mode } => {
                    self.pane_mut(pane_id).current_tab_mut().view_mode = mode;
                    self.config.default_view_mode = mode;
                    self.mark_config_dirty();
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

                    tab.recompute_selected_bytes();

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
                    if tab.cursor_index.is_none() && !tab.filtered_indices.is_empty() {
                        tab.cursor_index = Some(0);
                        tab.anchor_index = Some(0);
                    }
                    tab.recompute_selected_bytes();
                }
                UiAction::ClearSelection(pane_id) => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    tab.selected.clear();
                    tab.selected_bytes = 0;
                    tab.anchor_index = None;
                    tab.cursor_index = None;
                }
                UiAction::OpenEntry { pane_id, path } => {
                    self.open_single_or_archive(pane_id, path);
                }
                UiAction::OpenSelected(pane_id) => {
                    let targets = selected_paths_ordered(self.pane_ref(pane_id));
                    if targets.len() == 1 {
                        self.open_single_or_archive(pane_id, targets[0].clone());
                    } else if !targets.is_empty() {
                        for p in targets {
                            if let Err(e) = windows_api::shell_open(&p) {
                                self.push_toast(ctx, e, ToastKind::Error);
                            }
                        }
                    } else if let Some(p) = primary_target_path(self.pane_ref(pane_id).current_tab()) {
                        self.open_single_or_archive(pane_id, p);
                    }
                }
                UiAction::OpenWith(path) => {
                    if let Err(e) = windows_api::shell_open_with(&path) {
                        self.push_toast(ctx, e, ToastKind::Error);
                    }
                }
                UiAction::OpenSelectedWith(pane_id) => {
                    if let Some(p) = primary_target_path(self.pane_ref(pane_id).current_tab()) {
                        if let Err(e) = windows_api::shell_open_with(&p) {
                            self.push_toast(ctx, e, ToastKind::Error);
                        }
                    }
                }
                UiAction::RunAsAdmin(path) => {
                    if let Err(e) = windows_api::shell_run_as_admin(&path) {
                        self.push_toast(ctx, e, ToastKind::Error);
                    }
                }
                UiAction::OpenInTerminal(dir) => {
                    self.terminal.open = true;
                    self.terminal.focus_input = true;
                    let active_cwd = self.active_pane_ref().current_tab().path.clone();
                    let is_dir = self
                        .find_cached_entry(&dir)
                        .map_or_else(|| dir.is_dir(), |e| e.is_dir());
                    if is_dir && dir != active_cwd {
                        let resolved = normalize_win_path(&dir);
                        self.navigate_pane(self.active_pane, resolved, true);
                    }
                }
                UiAction::OpenExternalTerminal(dir) => {
                    if let Err(err) = launch_external_terminal(&self.config, &dir) {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
                UiAction::OpenExternalTerminalAt(path) => {
                    let dir = if path.is_dir() {
                        path
                    } else {
                        path.parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| self.active_pane_ref().current_tab().path.clone())
                    };
                    if let Err(err) = launch_external_terminal(&self.config, &dir) {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
                UiAction::OpenExternalEditor(path) | UiAction::OpenInVsCode(path) => {
                    if let Err(err) = launch_external_editor(&self.config, &path) {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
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
                        self.push_toast(ctx, e, ToastKind::Error);
                    } else {
                        self.push_toast(
                            ctx,
                            tr(lang, "sidebar.empty_recycle_bin"),
                            ToastKind::Success,
                        );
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
                                {
                                    let shared = shared_state(ctx);
                                    let mut g = shared.lock().unwrap();
                                    g.clear_cut_paths();
                                    g.clipboard_count = paths.len();
                                    g.clipboard_is_cut = false;
                                }
                                let count_s = paths.len().to_string();
                                self.push_toast(
                                    ctx,
                                    tr_fmt(lang, "toast.copied_items", &[("count", &count_s)]),
                                    ToastKind::Info,
                                );
                            }
                            Err(e) => self.push_toast(ctx, e, ToastKind::Error),
                        }
                    }
                }
                UiAction::CutSelected(pane_id) => {
                    let paths = selected_paths_for(self.pane_ref(pane_id));
                    if !paths.is_empty() {
                        match windows_api::clipboard_set_files(&paths, true) {
                            Ok(()) => {
                                let count_s = paths.len().to_string();
                                {
                                    let shared = shared_state(ctx);
                                    let mut g = shared.lock().unwrap();
                                    g.clipboard_count = paths.len();
                                    g.clipboard_is_cut = true;
                                    g.set_cut_paths(paths);
                                }
                                self.push_toast(
                                    ctx,
                                    tr_fmt(lang, "toast.cut_items", &[("count", &count_s)]),
                                    ToastKind::Warning,
                                );
                            }
                            Err(e) => self.push_toast(ctx, e, ToastKind::Error),
                        }
                    }
                }
                UiAction::PasteInto(pane_id) => {
                    let dest = self.pane_ref(pane_id).current_tab().path.clone();
                    self.paste_clipboard_into(ctx, dest);
                }
                UiAction::PasteIntoDir { dest_dir, .. } => {
                    self.paste_clipboard_into(ctx, dest_dir);
                }
                UiAction::CopyPathText(paths) => {
                    let count = paths.len();
                    let joined = paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        let count_s = count.to_string();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.copied_paths", &[("count", &count_s)]),
                            ToastKind::Success,
                        );
                    }
                }
                UiAction::CopyFileNames(paths) => {
                    let count = paths.len();
                    let joined = paths
                        .iter()
                        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        let count_s = count.to_string();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.copied_names", &[("count", &count_s)]),
                            ToastKind::Success,
                        );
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
                UiAction::DuplicateItems { pane_id, paths } => {
                    if !paths.is_empty() {
                        spawn_duplicate_items(
                            pane_id,
                            paths,
                            self.async_ev_tx.clone(),
                            ctx.clone(),
                        );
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
                    shared_state(ctx).lock().unwrap().inline_create = Some(InlineCreateState {
                        pane_id,
                        parent,
                        is_dir: true,
                        text: tr(lang, "action.new_folder").to_string(),
                        focus_pending: true,
                    });
                }
                UiAction::RequestNewFile(pane_id) => {
                    let parent = self.pane_ref(pane_id).current_tab().path.clone();
                    let default_name = match lang {
                        Language::En => "new_file.txt",
                        Language::Tr => "yeni_dosya.txt",
                    };
                    shared_state(ctx).lock().unwrap().inline_create = Some(InlineCreateState {
                        pane_id,
                        parent,
                        is_dir: false,
                        text: default_name.to_string(),
                        focus_pending: true,
                    });
                }
                UiAction::RequestRename(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    shared_state(ctx).lock().unwrap().inline_rename =
                        Some(InlineRenameState::new(self.active_pane, path, name));
                }
                UiAction::RenameInlineNext { pane_id, reverse } => {
                    let current_path = shared_state(ctx)
                        .lock()
                        .unwrap()
                        .inline_rename
                        .as_ref()
                        .map(|r| r.path.clone());
                    let next_info = {
                        let tab = self.pane_mut(pane_id).current_tab_mut();
                        if tab.filtered_indices.is_empty() {
                            None
                        } else {
                            let len = tab.filtered_indices.len();
                            let cur_vis = current_path
                                .as_ref()
                                .and_then(|cp| {
                                    tab.filtered_indices
                                        .iter()
                                        .position(|&ei| tab.entries[ei].path == *cp)
                                })
                                .or(tab.cursor_index)
                                .unwrap_or(0);
                            let next_vis = if reverse {
                                (cur_vis + len - 1) % len
                            } else {
                                (cur_vis + 1) % len
                            };
                            let entry = &tab.entries[tab.filtered_indices[next_vis]];
                            let next_path = entry.path.clone();
                            let next_name = entry.name.clone();
                            tab.selected.clear();
                            tab.selected.insert(next_path.clone());
                            tab.cursor_index = Some(next_vis);
                            tab.anchor_index = Some(next_vis);
                            tab.scroll_to_cursor = true;
                            tab.recompute_selected_bytes();
                            Some((next_path, next_name))
                        }
                    };
                    if let Some((next_path, next_name)) = next_info {
                        shared_state(ctx).lock().unwrap().inline_rename =
                            Some(InlineRenameState::new(pane_id, next_path, next_name));
                    } else {
                        shared_state(ctx).lock().unwrap().inline_rename = None;
                    }
                }
                UiAction::RequestDelete { paths, permanent } => {
                    if !paths.is_empty() {
                        let effective_perm = permanent || self.config.default_delete_permanent;
                        let needs_confirm = if effective_perm {
                            self.config.confirm_permanent_delete
                        } else {
                            self.config.confirm_delete
                        };
                        if needs_confirm {
                            self.modal = Some(ActiveModal::ConfirmDelete {
                                paths,
                                permanent: effective_perm,
                            });
                        } else {
                            let _ = self.workers.tx.send(WorkerRequest::DeleteItems {
                                pane_id: self.active_pane,
                                paths,
                                permanent: effective_perm,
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
                    self.maybe_pop_next_conflict(ctx);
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
                    if matches!(self.modal, Some(ActiveModal::RenameSingle { .. })) {
                        self.modal = None;
                    } else if let Some(ActiveModal::Properties {
                        entry,
                        rename_input,
                        ..
                    }) = &mut self.modal
                    {
                        if entry.path == from {
                            if let Some(parent) = from.parent() {
                                entry.path = parent.join(&new_name);
                            }
                            entry.name = new_name.clone();
                            *rename_input = new_name.clone();
                        }
                    }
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
                    } else {
                        self.push_toast(ctx, tr(lang, "undo.none_left"), ToastKind::Info);
                    }
                }
                UiAction::Redo => {
                    if let Some(act) = self.redo_stack.pop() {
                        let _ = self.workers.tx.send(WorkerRequest::Redo {
                            pane_id: self.active_pane,
                            action: act,
                        });
                    } else {
                        self.push_toast(ctx, tr(lang, "redo.none_left"), ToastKind::Info);
                    }
                }
                UiAction::ShowProperties(path) => {
                    if let Some(entry) = self.find_entry(&path) {
                        let is_dir = entry.is_dir();
                        let calc_dir = is_dir && self.config.calculate_dir_size_on_properties;
                        let symlink_target = if entry.kind.is_symlink() {
                            std::fs::read_link(&path).ok()
                        } else {
                            None
                        };
                        let rename_input = entry.name.clone();
                        self.modal = Some(ActiveModal::Properties {
                            entry: Box::new(entry),
                            hashes: None,
                            computing_hashes: false,
                            dir_stats: None,
                            computing_dir_size: calc_dir,
                            symlink_target,
                            verify_hash_input: String::new(),
                            rename_input,
                            attributes_error: None,
                        });
                        if calc_dir {
                            let request_id = self.alloc_id();
                            let _ = self.workers.tx.send(WorkerRequest::ComputeDirSize {
                                request_id,
                                path,
                            });
                        }
                    }
                }
                UiAction::ShowMultiProperties(paths) => {
                    if !paths.is_empty() {
                        let mut file_count = 0usize;
                        let mut dir_count = 0usize;
                        let mut known_bytes = 0u64;
                        let mut has_dirs = false;
                        for p in &paths {
                            if let Some(e) = self.find_cached_entry(p) {
                                if e.is_dir() {
                                    dir_count += 1;
                                    has_dirs = true;
                                    if let Some(&sz) = self
                                        .active_pane_ref()
                                        .current_tab()
                                        .folder_sizes
                                        .get(&e.path)
                                    {
                                        known_bytes = known_bytes.saturating_add(sz);
                                    }
                                } else {
                                    file_count += 1;
                                    known_bytes = known_bytes.saturating_add(e.size);
                                }
                            } else {
                                has_dirs = true;
                            }
                        }
                        let compute = has_dirs && self.config.calculate_dir_size_on_properties;
                        let agg = AggregateProperties {
                            total_count: paths.len(),
                            file_count,
                            dir_count,
                            total_bytes: known_bytes,
                            computing_size: compute,
                            paths: paths.clone(),
                        };
                        self.modal = Some(ActiveModal::PropertiesMulti(agg));
                        if compute || file_count + dir_count < paths.len() {
                            let request_id = self.alloc_id();
                            self.last_prop_multi_req = request_id;
                            let _ = self.workers.tx.send(WorkerRequest::ComputeMultiDirSizes {
                                request_id,
                                paths,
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
                UiAction::ComputeSingleFolderSize { pane_id, path } => {
                    let tab_id = self.pane_ref(pane_id).current_tab().id;
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::ComputeSingleFolderSize {
                            pane_id,
                            tab_id,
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
                        self.push_toast(ctx, e, ToastKind::Error);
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
                        self.maybe_pop_next_conflict(ctx);
                    } else {
                        let target = opt_path.or_else(|| {
                            primary_target_path(self.active_pane_ref().current_tab())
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
                    self.mark_config_dirty();
                }
                UiAction::TogglePreview => {
                    self.config.show_preview = !self.config.show_preview;
                    if self.config.show_preview {
                        if let Some(sel) =
                            primary_target_path(self.active_pane_ref().current_tab())
                        {
                            self.request_preview_for(sel);
                        }
                    }
                    self.mark_config_dirty();
                }
                UiAction::ToggleHidden => {
                    self.config.show_hidden = !self.config.show_hidden;
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.mark_config_dirty();
                }
                UiAction::ToggleExtensions => {
                    self.config.show_extensions = !self.config.show_extensions;
                    self.mark_config_dirty();
                }
                UiAction::ToggleFoldersFirst => {
                    self.config.folders_first = !self.config.folders_first;
                    let ff = self.config.folders_first;
                    let ns = self.config.natural_sort;
                    for p in [&mut self.left_pane, &mut self.right_pane] {
                        for tab in &mut p.tabs {
                            sort_and_filter_tab(tab, ff, ns, active_tag_filter);
                        }
                    }
                    self.mark_config_dirty();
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
                            if tab.entries.iter().any(|e| e.path == path) {
                                for e in tab.entries_mut() {
                                    if e.path == path {
                                        e.tag = tag;
                                    }
                                }
                            }
                        }
                    }
                    self.mark_config_dirty();
                }
                UiAction::FilterByTag(tag) => {
                    shared_state(ctx).lock().unwrap().active_tag_filter = tag;
                    let ff = self.config.folders_first;
                    let ns = self.config.natural_sort;
                    let pane = self.active_pane_mut();
                    sort_and_filter_tab(pane.current_tab_mut(), ff, ns, tag);
                }
                UiAction::PinFolder(path) => {
                    if !self.config.pinned.iter().any(|p| p.path == path) {
                        let label = dir_title(&path);
                        self.config
                            .pinned
                            .push(crate::model::PinnedItem {
                                label: label.clone(),
                                path,
                            });
                        self.mark_config_dirty();
                        self.sync_quick_jump_state(ctx);
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.pinned", &[("name", &label)]),
                            ToastKind::Success,
                        );
                    }
                }
                UiAction::UnpinFolder(path) => {
                    let label = dir_title(&path);
                    let prev_len = self.config.pinned.len();
                    self.config.pinned.retain(|p| p.path != path);
                    if self.config.pinned.len() != prev_len {
                        self.mark_config_dirty();
                        self.sync_quick_jump_state(ctx);
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.unpinned", &[("name", &label)]),
                            ToastKind::Info,
                        );
                    }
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
                        self.mark_config_dirty();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.workspace_saved", &[("name", &trimmed)]),
                            ToastKind::Success,
                        );
                    }
                    self.maybe_pop_next_conflict(ctx);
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
                    let prev_len = self.config.workspaces.len();
                    self.config.workspaces.retain(|w| w.name != name);
                    if self.config.workspaces.len() != prev_len {
                        self.mark_config_dirty();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.workspace_deleted", &[("name", &name)]),
                            ToastKind::Info,
                        );
                    }
                }

                // === Appearance & Settings Studio ===
                UiAction::SetTheme(theme) => {
                    self.config.theme = theme;
                    self.reapply_theme_and_worker_config(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetUiStyle(style) => {
                    self.config.ui_style = style;
                    self.reapply_theme_and_worker_config(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetCustomAccent(accent) => {
                    self.config.custom_accent = accent;
                    self.reapply_theme_and_worker_config(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetDensity(density) => {
                    self.config.density = density;
                    self.reapply_theme_and_worker_config(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetFontScale(scale) => {
                    self.config.font_scale = scale.clamp(0.85, 1.35);
                    self.reapply_theme_and_worker_config(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetShowFolderIconsColor(v) => {
                    self.config.show_folder_icons_color = v;
                    self.mark_config_dirty();
                }
                UiAction::SetShowInlineSizeBars(v) => {
                    self.config.show_inline_size_bars = v;
                    self.mark_config_dirty();
                }
                UiAction::SetShowStatusLatency(v) => {
                    self.config.show_status_latency = v;
                    self.mark_config_dirty();
                }
                UiAction::SetCompactTabTitles(v) => {
                    self.config.compact_tab_titles = v;
                    self.mark_config_dirty();
                }
                UiAction::SetLanguage(new_lang) => {
                    self.config.language = new_lang;
                    set_worker_language(new_lang);
                    self.sync_quick_jump_state(ctx);
                    self.mark_config_dirty();
                }
                UiAction::SetStartupMode(mode) => {
                    self.config.startup_mode = mode;
                    self.mark_config_dirty();
                }
                UiAction::SetStartupPath(path) => {
                    self.config.startup_path = path;
                    self.mark_config_dirty();
                }
                UiAction::SetStartupWorkspace(name) => {
                    self.config.startup_workspace = name;
                    self.mark_config_dirty();
                }
                UiAction::SetRestoreTabsOnStartup(v) => {
                    self.config.restore_tabs_on_startup = v;
                    self.mark_config_dirty();
                }
                UiAction::SetRememberWindowSize(v) => {
                    self.config.remember_window_size = v;
                    self.mark_config_dirty();
                }
                UiAction::SetSingleInstance(v) => {
                    self.config.single_instance = v;
                    self.mark_config_dirty();
                }
                UiAction::SetDefaultViewMode(mode) => {
                    self.config.default_view_mode = mode;
                    self.active_pane_mut().current_tab_mut().view_mode = mode;
                    self.mark_config_dirty();
                }
                UiAction::SetClickMode(mode) => {
                    self.config.click_mode = mode;
                    self.mark_config_dirty();
                }
                UiAction::SetBackspaceAction(act) => {
                    self.config.backspace_action = act;
                    self.mark_config_dirty();
                }
                UiAction::SetDefaultSort { col, dir } => {
                    self.config.default_sort_col = col;
                    self.config.default_sort_dir = dir;
                    let ff = self.config.folders_first;
                    let ns = self.config.natural_sort;
                    for p in [&mut self.left_pane, &mut self.right_pane] {
                        let t = p.current_tab_mut();
                        t.sort_column = col;
                        t.sort_direction = dir;
                        sort_and_filter_tab(t, ff, ns, active_tag_filter);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetNaturalSort(v) => {
                    self.config.natural_sort = v;
                    let ff = self.config.folders_first;
                    for p in [&mut self.left_pane, &mut self.right_pane] {
                        for tab in &mut p.tabs {
                            sort_and_filter_tab(tab, ff, v, active_tag_filter);
                        }
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetShowSystemFiles(v) => {
                    self.config.show_system_files = v;
                    set_show_system_files(v);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetDateFormat(fmt) => {
                    self.config.date_format = fmt;
                    self.mark_config_dirty();
                }
                UiAction::ToggleColumn(col) => {
                    self.config.visible_columns.toggle(col);
                    self.mark_config_dirty();
                }
                UiAction::SetOpenArchivesInternally(v) => {
                    self.config.open_archives_internally = v;
                    self.mark_config_dirty();
                }
                UiAction::SetConfirmDelete(v) => {
                    self.config.confirm_delete = v;
                    self.mark_config_dirty();
                }
                UiAction::SetConfirmPermanentDelete(v) => {
                    self.config.confirm_permanent_delete = v;
                    self.mark_config_dirty();
                }
                UiAction::SetDefaultDeletePermanent(v) => {
                    self.config.default_delete_permanent = v;
                    self.mark_config_dirty();
                }
                UiAction::SetDefaultConflictPolicy(policy) => {
                    self.config.default_conflict_policy = policy;
                    set_default_conflict_policy(policy);
                    self.mark_config_dirty();
                }
                UiAction::SetDragDropPolicy(policy) => {
                    self.config.drag_drop_policy = policy;
                    self.mark_config_dirty();
                }
                UiAction::SetUndoHistoryLimit(limit) => {
                    self.config.undo_history_limit = limit.clamp(10, 500);
                    let lim = self.config.undo_history_limit;
                    if self.undo_stack.len() > lim {
                        let excess = self.undo_stack.len() - lim;
                        self.undo_stack.drain(0..excess);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetCalcDirSizeOnProperties(v) => {
                    self.config.calculate_dir_size_on_properties = v;
                    self.mark_config_dirty();
                }
                UiAction::SetEnableThumbnails(v) => {
                    self.config.enable_thumbnails = v;
                    self.mark_config_dirty();
                }
                UiAction::SetThumbnailMaxFileMb(v) => {
                    self.config.thumbnail_max_file_mb = v.clamp(1, 512);
                    self.mark_config_dirty();
                }
                UiAction::SetThumbnailCacheCapacity(v) => {
                    self.config.thumbnail_cache_capacity = v.clamp(16, 2048);
                    self.mark_config_dirty();
                }
                UiAction::SetAutoFolderSizes(mode) => {
                    self.config.auto_folder_sizes = mode;
                    if mode != AutoFolderSizeMode::Off {
                        let pane_id = self.active_pane;
                        let tab = self.pane_ref(pane_id).current_tab();
                        let tab_id = tab.id;
                        let limit = if mode == AutoFolderSizeMode::VisibleSmallOnly {
                            tab.last_viewport_rows.max(24)
                        } else {
                            usize::MAX
                        };
                        let dirs: Vec<PathBuf> = tab
                            .filtered_indices
                            .iter()
                            .filter_map(|&idx| {
                                let e = &tab.entries[idx];
                                (e.is_dir() && !tab.folder_sizes.contains_key(&e.path))
                                    .then(|| e.path.clone())
                            })
                            .take(limit)
                            .collect();
                        if !dirs.is_empty() {
                            let _ = self.workers.tx.send(WorkerRequest::ComputeFolderSizes {
                                pane_id,
                                tab_id,
                                dirs,
                            });
                        }
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetEnableDirWatcher(v) => {
                    self.config.enable_dir_watcher = v;
                    set_watcher_enabled(v);
                    let p0 = self.left_pane.current_tab().path.clone();
                    let _ = self.workers.tx.send(WorkerRequest::WatchDir {
                        pane_id: 0,
                        path: p0,
                    });
                    if self.config.dual_pane {
                        let p1 = self.right_pane.current_tab().path.clone();
                        let _ = self.workers.tx.send(WorkerRequest::WatchDir {
                            pane_id: 1,
                            path: p1,
                        });
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetWatcherDebounceMs(ms) => {
                    self.config.watcher_debounce_ms = ms.clamp(50, 1000);
                    set_watcher_debounce_ms(self.config.watcher_debounce_ms);
                    self.mark_config_dirty();
                }
                UiAction::SetEnableGitStatus(v) => {
                    self.config.enable_git_status = v;
                    set_git_status_enabled(v);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetSkipGitOnNetwork(v) => {
                    self.config.skip_git_on_network = v;
                    set_skip_git_on_network(v);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetSkipCloudPlaceholders(v) => {
                    self.config.skip_cloud_placeholders = v;
                    self.mark_config_dirty();
                }
                UiAction::SetPreviewMaxKb(kb) => {
                    self.config.preview_max_kb = kb.clamp(64, 4096);
                    if let Some(prev) = self.preview.as_ref().map(|p| p.path.clone()) {
                        self.request_preview_for(prev);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetPreviewMarkdownRendered(v) => {
                    self.config.preview_markdown_rendered = v;
                    self.mark_config_dirty();
                }
                UiAction::SetPreviewHexFallback(v) => {
                    self.config.preview_hex_fallback = v;
                    if let Some(prev) = self.preview.as_ref().map(|p| p.path.clone()) {
                        self.request_preview_for(prev);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetSyntaxTheme(theme_name) => {
                    self.config.syntax_theme = theme_name;
                    if let Some(prev) = self.preview.as_ref().map(|p| p.path.clone()) {
                        self.request_preview_for(prev);
                    }
                    self.mark_config_dirty();
                }
                UiAction::SetExternalTerminal(term) => {
                    self.config.external_terminal = term;
                    self.mark_config_dirty();
                }
                UiAction::SetCustomTerminalCommand(cmd) => {
                    self.config.custom_terminal_command = cmd;
                    self.mark_config_dirty();
                }
                UiAction::SetExternalEditor(ed) => {
                    self.config.external_editor = ed;
                    self.mark_config_dirty();
                }
                UiAction::SetTerminalDefaultHeight(h) => {
                    self.config.terminal_default_height = h.clamp(120.0, 720.0);
                    self.terminal.height = self.config.terminal_default_height;
                    self.mark_config_dirty();
                }
                UiAction::SaveConfigAsync => {
                    self.flush_config_async();
                }
                UiAction::ExportConfig(opt_path) => {
                    let path = opt_path
                        .unwrap_or_else(|| config_dir().join("velofm-config-export.toml"));
                    let _ = self.workers.tx.send(WorkerRequest::ExportConfig {
                        path,
                        config: Box::new(self.config.clone()),
                    });
                }
                UiAction::ImportConfig(opt_path) => {
                    let path = opt_path
                        .unwrap_or_else(|| config_dir().join("velofm-config-export.toml"));
                    let _ = self.workers.tx.send(WorkerRequest::ImportConfig { path });
                }
                UiAction::ResetConfigSection(sec) => {
                    self.config.reset_section(sec);
                    self.terminal.height = self.config.terminal_default_height;
                    self.reapply_theme_and_worker_config(ctx);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.flush_config_async();
                    self.push_toast(ctx, tr(self.config.language, "toast.config_reset"), ToastKind::Info);
                }
                UiAction::ResetConfig => {
                    self.config.reset_all_preferences();
                    self.terminal.height = self.config.terminal_default_height;
                    self.modal = Some(ActiveModal::Settings);
                    self.reapply_theme_and_worker_config(ctx);
                    self.trigger_scan(0);
                    if self.config.dual_pane {
                        self.trigger_scan(1);
                    }
                    self.flush_config_async();
                    self.push_toast(ctx, tr(self.config.language, "toast.config_reset"), ToastKind::Info);
                }
                UiAction::ClearThumbnailCache => {
                    shared_state(ctx)
                        .lock()
                        .unwrap()
                        .clear_thumbnail_cache_requested = true;
                    self.push_toast(ctx, tr(lang, "toast.cache_cleared"), ToastKind::Success);
                }
                UiAction::ClearRecentPaths => {
                    self.config.recent_paths.clear();
                    self.sync_quick_jump_state(ctx);
                    self.mark_config_dirty();
                    self.push_toast(ctx, tr(lang, "toast.recent_cleared"), ToastKind::Info);
                }
                UiAction::OpenConfigFolder => {
                    let dir = config_dir();
                    if let Err(e) = windows_api::shell_open(&dir) {
                        self.push_toast(ctx, e, ToastKind::Error);
                    }
                }

                // === Tools & Modals ===
                UiAction::OpenTool(tool) => match tool {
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
                        self.dispatch_batch_rename_preview();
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
                        let cur_dir = self.active_pane_ref().current_tab().path.clone();
                        match &mut self.tools.search_query {
                            None => {
                                self.tools.search_query = Some(crate::model::SearchQuery {
                                    root: cur_dir,
                                    name_pattern: String::new(),
                                    content_pattern: None,
                                    use_regex: false,
                                    case_sensitive: false,
                                    respect_gitignore: true,
                                    max_results: 1000,
                                });
                            }
                            Some(q) if !self.tools.search_running && self.tools.search_hits.is_empty() => {
                                q.root = cur_dir;
                            }
                            _ => {}
                        }
                    }
                    ActiveTool::Duplicates => {
                        self.tools.active_tool = Some(ActiveTool::Duplicates);
                        if self.tools.dup_roots.is_empty() {
                            self.tools
                                .dup_roots
                                .push(self.active_pane_ref().current_tab().path.clone());
                        }
                        if self.tools.dup_roots_text.trim().is_empty() {
                            self.tools.dup_roots_text = self
                                .tools
                                .dup_roots
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join("; ");
                        }
                    }
                    other => {
                        if other == ActiveTool::QuickJump {
                            self.sync_quick_jump_state(ctx);
                        }
                        self.tools.active_tool = Some(other);
                        if other == ActiveTool::Palette {
                            self.tools.palette_query.clear();
                            self.tools.palette_selected = 0;
                        }
                    }
                },
                UiAction::CloseTool => {
                    self.tools.active_tool = None;
                }
                UiAction::OpenModal(m) => {
                    self.modal = Some(m);
                }
                UiAction::CloseModal => {
                    self.modal = None;
                    self.maybe_pop_next_conflict(ctx);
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
                    self.tools.treemap_cached_key = None;
                    self.tools.treemap_cached_rects.clear();
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::ScanDiskUsage { job_id, root });
                }
                UiAction::DrillTreemap(path) => {
                    self.tools.treemap_focus_path = Some(path);
                    self.tools.treemap_cached_key = None;
                }
                UiAction::UpdateBatchRenameRule(rule) => {
                    self.tools.rename_rules = rule;
                    self.dispatch_batch_rename_preview();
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
                        let mut with_time: Vec<(&PathBuf, i64)> = grp
                            .entries
                            .iter()
                            .map(|e| (&e.path, e.modified.map_or(0, |dt| dt.timestamp_nanos_opt().unwrap_or(0))))
                            .collect();
                        with_time.sort_by_key(|(_, t)| *t);
                        for (p, _) in with_time.into_iter().skip(1) {
                            self.tools.dup_selected.insert(p.clone());
                        }
                    }
                }
                UiAction::DuplicateSelectKeepNewest => {
                    self.tools.dup_selected.clear();
                    for grp in &self.tools.dup_groups {
                        let mut with_time: Vec<(&PathBuf, i64)> = grp
                            .entries
                            .iter()
                            .map(|e| (&e.path, e.modified.map_or(0, |dt| dt.timestamp_nanos_opt().unwrap_or(0))))
                            .collect();
                        with_time.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
                        for (p, _) in with_time.into_iter().skip(1) {
                            self.tools.dup_selected.insert(p.clone());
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
                    self.open_archive_in_tool(path);
                }
                UiAction::CreateArchivePrompt { sources, dest_dir } => {
                    if !sources.is_empty() {
                        let default_stem = if sources.len() == 1 {
                            sources[0]
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "archive".to_string())
                        } else {
                            dest_dir
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "archive".to_string())
                        };
                        self.modal = Some(ActiveModal::CreateArchive {
                            sources,
                            dest_dir,
                            filename: format!("{default_stem}.zip"),
                        });
                    }
                }
                UiAction::ExtractArchiveHere(path) => {
                    let dest_dir = path
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| self.active_pane_ref().current_tab().path.clone());
                    let job_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::ExtractArchiveWithPolicy {
                        job_id,
                        archive_path: path,
                        dest_dir,
                        selected: None,
                        conflict_policy: self.config.default_conflict_policy,
                    });
                }
                UiAction::ExtractArchiveToSubdir(path) => {
                    let parent = path
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| self.active_pane_ref().current_tab().path.clone());
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "extracted".to_string());
                    let dest_dir = parent.join(stem);
                    let job_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::ExtractArchiveWithPolicy {
                        job_id,
                        archive_path: path,
                        dest_dir,
                        selected: None,
                        conflict_policy: self.config.default_conflict_policy,
                    });
                }
                UiAction::ExtractArchive {
                    archive,
                    dest,
                    selected,
                } => {
                    let job_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::ExtractArchiveWithPolicy {
                        job_id,
                        archive_path: archive,
                        dest_dir: dest,
                        selected,
                        conflict_policy: self.tools.archive_overwrite_policy,
                    });
                }
                UiAction::CreateArchive { sources, dest_zip } => {
                    if matches!(self.modal, Some(ActiveModal::CreateArchive { .. })) {
                        self.modal = None;
                    }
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
                        .map(|rel| {
                            if left_to_right {
                                left_root.join(rel)
                            } else {
                                right_root.join(rel)
                            }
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
                UiAction::ClearCompletedTransfers => {
                    let mut cleared_ids = Vec::new();
                    self.transfers.retain(|j| {
                        let done = matches!(
                            j.state,
                            TransferState::Completed | TransferState::Cancelled | TransferState::Failed
                        );
                        if done {
                            cleared_ids.push(j.id);
                        }
                        !done
                    });
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    for id in cleared_ids {
                        g.transfer_errors.remove(&id);
                    }
                }
                UiAction::OpenTransferDestination(dest) => {
                    let target = if dest.is_dir() {
                        dest
                    } else {
                        dest.parent().map(Path::to_path_buf).unwrap_or(dest)
                    };
                    self.navigate_pane(self.active_pane, target, true);
                    shared_state(ctx).lock().unwrap().show_transfer_popup = false;
                }
                UiAction::ResolveConflict {
                    conflict_id,
                    action: conflict_action,
                    apply_to_all,
                } => {
                    self.modal = None;
                    let _ = self.workers.tx.send(WorkerRequest::ResolveConflict {
                        conflict_id,
                        action: conflict_action,
                        apply_to_all,
                    });
                    self.maybe_pop_next_conflict(ctx);
                }
                UiAction::ToggleTerminal => {
                    self.terminal.open = !self.terminal.open;
                    if self.terminal.open {
                        self.terminal.focus_input = true;
                    }
                }
                UiAction::RunTerminalCommand(command) => {
                    let trimmed = command.trim().to_string();
                    if !trimmed.is_empty() {
                        if self.terminal.history.last().map(|s| s.as_str())
                            != Some(trimmed.as_str())
                        {
                            self.terminal.history.push(trimmed.clone());
                        }
                        if handle_builtin_terminal_command(self, &trimmed) {
                            self.terminal.focus_input = true;
                        } else {
                            let req_id = self.alloc_id();
                            let cwd = self.active_pane_ref().current_tab().path.clone();
                            self.terminal.running = true;
                            let _ = self.workers.tx.send(WorkerRequest::RunTerminalCommand {
                                request_id: req_id,
                                cwd,
                                command: trimmed,
                            });
                        }
                    }
                }
                UiAction::ClearTerminal => {
                    self.terminal.log.clear();
                }
                UiAction::LoadTreeChildren(path) => {
                    let _ = self.workers.tx.send(WorkerRequest::LoadTreeChildren {
                        parent: path,
                        show_hidden: self.config.show_hidden,
                        show_system: self.config.show_system_files,
                    });
                }
                UiAction::QuerySystemIntegrationStatus => {
                    shared_state(ctx).lock().unwrap().system_status_loading = true;
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::QuerySystemIntegrationStatus);
                }
                UiAction::InstallDefaultFileManager => {
                    shared_state(ctx).lock().unwrap().system_status_loading = true;
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::InstallDefaultFileManager);
                }
                UiAction::UninstallDefaultFileManager => {
                    shared_state(ctx).lock().unwrap().system_status_loading = true;
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::UninstallDefaultFileManager);
                }
                UiAction::ToggleContextMenu(enabled) => {
                    shared_state(ctx).lock().unwrap().system_status_loading = true;
                    let _ = self.workers.tx.send(WorkerRequest::ToggleContextMenu {
                        enabled,
                        menu_label: tr(lang, "context.open_with_velofm").to_string(),
                    });
                }
                UiAction::CreateStartMenuShortcut => {
                    shared_state(ctx).lock().unwrap().system_status_loading = true;
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::CreateStartMenuShortcut);
                }
                UiAction::MoveCursor {
                    pane_id,
                    delta,
                    shift,
                    ctrl,
                } => {
                    let preview_enabled = self.config.show_preview
                        || matches!(self.modal, Some(ActiveModal::QuickLook(_)));
                    let preview_target = {
                        let tab = self.pane_mut(pane_id).current_tab_mut();
                        if tab.filtered_indices.is_empty() {
                            None
                        } else {
                            let len = tab.filtered_indices.len();
                            let next = match tab.cursor_index {
                                None => {
                                    if delta < 0 {
                                        len - 1
                                    } else {
                                        0
                                    }
                                }
                                Some(cur) => (cur as isize + delta).clamp(0, (len - 1) as isize) as usize,
                            };
                            apply_cursor_move(tab, next, shift, ctrl)
                        }
                    };
                    if preview_enabled {
                        if let Some(p) = preview_target {
                            self.request_preview_for(p);
                        }
                    }
                }
                UiAction::MoveCursorEdge {
                    pane_id,
                    to_end,
                    shift,
                    ctrl,
                } => {
                    let preview_enabled = self.config.show_preview
                        || matches!(self.modal, Some(ActiveModal::QuickLook(_)));
                    let preview_target = {
                        let tab = self.pane_mut(pane_id).current_tab_mut();
                        if tab.filtered_indices.is_empty() {
                            None
                        } else {
                            let next = if to_end {
                                tab.filtered_indices.len() - 1
                            } else {
                                0
                            };
                            apply_cursor_move(tab, next, shift, ctrl)
                        }
                    };
                    if preview_enabled {
                        if let Some(p) = preview_target {
                            self.request_preview_for(p);
                        }
                    }
                }
                UiAction::ToggleCursorSelection(pane_id) => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    if let Some(cur) = tab.cursor_index {
                        if let Some(&ei) = tab.filtered_indices.get(cur) {
                            let path = tab.entries[ei].path.clone();
                            if !tab.selected.remove(&path) {
                                tab.selected.insert(path);
                            }
                            tab.anchor_index = Some(cur);
                            tab.recompute_selected_bytes();
                        }
                    }
                }
                UiAction::InvertSelection(pane_id) => {
                    let tab = self.pane_mut(pane_id).current_tab_mut();
                    let prev = std::mem::take(&mut tab.selected);
                    for &ei in &tab.filtered_indices {
                        let p = &tab.entries[ei].path;
                        if !prev.contains(p) {
                            tab.selected.insert(p.clone());
                        }
                    }
                    tab.recompute_selected_bytes();
                }
                UiAction::OpenInNewTab { pane_id, path } => {
                    let is_dir = self
                        .find_cached_entry(&path)
                        .map_or_else(|| path.is_dir(), |e| e.is_dir());
                    if is_dir {
                        let id = self.alloc_id();
                        let vm = self.config.default_view_mode;
                        let sort_col = self.config.default_sort_col;
                        let sort_dir = self.config.default_sort_dir;
                        let pane = self.pane_mut(pane_id);
                        let mut tab = TabState::new(id, path, vm);
                        tab.sort_column = sort_col;
                        tab.sort_direction = sort_dir;
                        pane.tabs.push(tab);
                        pane.active_tab = pane.tabs.len() - 1;
                        pane.address_input = pane.current_tab().path.display().to_string();
                        self.active_pane = pane_id;
                        self.trigger_scan(pane_id);
                    }
                }
                UiAction::ComputeFolderSizes(pane_id) => {
                    let tab = self.pane_ref(pane_id).current_tab();
                    let tab_id = tab.id;
                    let dirs: Vec<PathBuf> = tab
                        .entries
                        .iter()
                        .filter(|e| e.is_dir())
                        .map(|e| e.path.clone())
                        .collect();
                    if !dirs.is_empty() {
                        let count_s = dirs.len().to_string();
                        let _ = self.workers.tx.send(WorkerRequest::ComputeFolderSizes {
                            pane_id,
                            tab_id,
                            dirs,
                        });
                        self.push_toast(
                            ctx,
                            format!("{} ({count_s})", tr(lang, "tool.folder_sizes")),
                            ToastKind::Info,
                        );
                    }
                }
                UiAction::ShelfToggle => {
                    let shared = shared_state(ctx);
                    let mut g = shared.lock().unwrap();
                    g.shelf_open = !g.shelf_open;
                }
                UiAction::ShelfAdd(paths) => {
                    if !paths.is_empty() {
                        let added_count = {
                            let shared = shared_state(ctx);
                            let mut g = shared.lock().unwrap();
                            let mut added = 0usize;
                            for p in paths {
                                if !g.shelf_items.contains(&p) {
                                    g.shelf_items.push(p);
                                    added += 1;
                                }
                            }
                            g.shelf_open = true;
                            added
                        };
                        if added_count > 0 {
                            self.push_toast(
                                ctx,
                                format!("{} (+{added_count})", tr(lang, "tool.shelf")),
                                ToastKind::Success,
                            );
                        }
                    }
                }
                UiAction::ShelfRemove(path) => {
                    shared_state(ctx)
                        .lock()
                        .unwrap()
                        .shelf_items
                        .retain(|p| p != &path);
                }
                UiAction::ShelfClear => {
                    shared_state(ctx).lock().unwrap().shelf_items.clear();
                }
                UiAction::ShelfCopyAllHere(pane_id) => {
                    let sources = shared_state(ctx).lock().unwrap().shelf_items.clone();
                    let dest = self.pane_ref(pane_id).current_tab().path.clone();
                    if !sources.is_empty() {
                        self.enqueue_transfer(TransferKind::Copy, sources, dest);
                    }
                }
                UiAction::ShelfMoveAllHere(pane_id) => {
                    let sources = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        std::mem::take(&mut g.shelf_items)
                    };
                    let dest = self.pane_ref(pane_id).current_tab().path.clone();
                    if !sources.is_empty() {
                        self.enqueue_transfer(TransferKind::Move, sources, dest);
                    }
                }
                UiAction::ShelfZipHere(pane_id) => {
                    let sources = shared_state(ctx).lock().unwrap().shelf_items.clone();
                    let dest_dir = self.pane_ref(pane_id).current_tab().path.clone();
                    if !sources.is_empty() {
                        let filename = if sources.len() == 1 {
                            format!(
                                "{}.zip",
                                sources[0]
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("archive")
                            )
                        } else {
                            "shelf_archive.zip".to_string()
                        };
                        self.modal = Some(ActiveModal::CreateArchive {
                            sources,
                            dest_dir,
                            filename,
                        });
                    }
                }
                UiAction::ExternalFilesDropped {
                    pane_id,
                    paths,
                    copy,
                } => {
                    let dest = self.pane_ref(pane_id).current_tab().path.clone();
                    let filtered: Vec<PathBuf> = paths
                        .into_iter()
                        .filter(|p| p.parent() != Some(dest.as_path()))
                        .collect();
                    if !filtered.is_empty() {
                        let kind = if copy {
                            TransferKind::Copy
                        } else {
                            TransferKind::Move
                        };
                        self.enqueue_transfer(kind, filtered, dest);
                    }
                }
                UiAction::CheckForUpdates { manual } => {
                    let busy = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        if matches!(
                            g.update_state,
                            UpdateState::Checking
                                | UpdateState::Downloading { .. }
                                | UpdateState::Verifying { .. }
                        ) {
                            true
                        } else {
                            g.update_state = UpdateState::Checking;
                            false
                        }
                    };
                    if !busy {
                        let _ = self.workers.tx.send(WorkerRequest::CheckForUpdates {
                            include_prereleases: self.config.update_include_prereleases,
                            manual,
                        });
                    }
                }
                UiAction::DownloadUpdate => {
                    let release_opt = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        if let UpdateState::Available(release) = &g.update_state {
                            let rel = release.clone();
                            g.update_state = UpdateState::Downloading {
                                release: rel.clone(),
                                downloaded_bytes: 0,
                                total_bytes: rel.asset_size,
                            };
                            Some(rel)
                        } else {
                            None
                        }
                    };
                    if let Some(release) = release_opt {
                        let _ = self
                            .workers
                            .tx
                            .send(WorkerRequest::DownloadUpdate { release });
                    }
                }
                UiAction::CancelUpdateDownload => {
                    let _ = self.workers.tx.send(WorkerRequest::CancelUpdateDownload);
                }
                UiAction::InstallAndRestartUpdate => {
                    let staged_opt = {
                        let shared = shared_state(ctx);
                        let g = shared.lock().unwrap();
                        if let UpdateState::ReadyToInstall {
                            release,
                            staged_exe,
                            verified_sha256,
                        } = &g.update_state
                        {
                            Some(StagedUpdate {
                                release: release.clone(),
                                staged_exe: staged_exe.clone(),
                                verified_sha256: verified_sha256.clone(),
                            })
                        } else {
                            None
                        }
                    };
                    if let Some(staged) = staged_opt {
                        self.persist_session_and_config();
                        let active_dir = self.active_pane_ref().current_tab().path.clone();
                        match updater::apply_staged_update_and_relaunch(&staged, Some(&active_dir)) {
                            Ok(()) => {
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                            Err(err) => {
                                shared_state(ctx).lock().unwrap().update_state =
                                    UpdateState::Error(err.clone());
                                self.push_toast(ctx, err, ToastKind::Error);
                            }
                        }
                    }
                }
                UiAction::SkipUpdateVersion(ver) => {
                    self.config.skipped_update_version = ver;
                    self.mark_config_dirty();
                    shared_state(ctx).lock().unwrap().update_state = UpdateState::Idle;
                    if matches!(self.modal, Some(ActiveModal::UpdateDialog)) {
                        self.modal = None;
                    }
                }
                UiAction::OpenUpdateModal => {
                    self.modal = Some(ActiveModal::UpdateDialog);
                }
                UiAction::LaunchSetupWizard => {
                    match std::env::current_exe() {
                        Ok(exe) => {
                            let mut cmd = std::process::Command::new(exe);
                            cmd.arg("--setup");
                            if let Err(e) = cmd.spawn() {
                                self.push_toast(
                                    ctx,
                                    format!("Setup failed to launch: {e}"),
                                    ToastKind::Error,
                                );
                            }
                        }
                        Err(e) => {
                            self.push_toast(
                                ctx,
                                format!("current_exe failed: {e}"),
                                ToastKind::Error,
                            );
                        }
                    }
                }
                UiAction::SetAutoCheckUpdates(v) => {
                    self.config.auto_check_updates = v;
                    self.mark_config_dirty();
                }
                UiAction::SetAutoDownloadUpdates(v) => {
                    self.config.auto_download_updates = v;
                    self.mark_config_dirty();
                }
                UiAction::SetUpdateIncludePrereleases(v) => {
                    self.config.update_include_prereleases = v;
                    self.mark_config_dirty();
                }
                UiAction::OpenThisPc(pane_id) => {
                    self.active_pane = pane_id.min(1);
                    let pane = self.pane_mut(pane_id);
                    pane.current_tab_mut().virtual_view = Some(VirtualView::ThisPc);
                    pane.address_input = tr(lang, "nav.this_pc").to_string();
                    if self.drives.is_empty() {
                        let _ = self.workers.tx.send(WorkerRequest::RefreshDrives);
                    }
                }
                UiAction::CreateTemplateFile { pane_id, extension } => {
                    let ext_clean = extension.trim().trim_start_matches('.');
                    let base = match ext_clean.to_ascii_lowercase().as_str() {
                        "txt" => "New Text Document",
                        "md" => "New Document",
                        "json" => "New Data",
                        "rs" => "new_module",
                        "py" => "new_script",
                        _ => "New File",
                    };
                    let pane = self.pane_ref(pane_id);
                    let parent = pane.current_tab().path.clone();
                    let existing: HashSet<String> = pane
                        .current_tab()
                        .entries
                        .iter()
                        .map(|e| e.name.to_ascii_lowercase())
                        .collect();
                    let candidate = format!("{base}.{ext_clean}");
                    let name = if !existing.contains(&candidate.to_ascii_lowercase()) {
                        candidate
                    } else {
                        let mut idx = 2usize;
                        loop {
                            let try_name = format!("{base} ({idx}).{ext_clean}");
                            if !existing.contains(&try_name.to_ascii_lowercase()) {
                                break try_name;
                            }
                            idx += 1;
                        }
                    };
                    let _ = self.workers.tx.send(WorkerRequest::CreateFile {
                        pane_id,
                        parent,
                        name,
                    });
                }
                UiAction::CopyQuotedPaths(paths) => {
                    let count = paths.len();
                    let joined = paths
                        .iter()
                        .map(|p| format!("\"{}\"", p.display()))
                        .collect::<Vec<_>>()
                        .join("\r\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        let count_s = count.to_string();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.copied_paths", &[("count", &count_s)]),
                            ToastKind::Success,
                        );
                    }
                }
                UiAction::CopyWslPaths(paths) => {
                    let count = paths.len();
                    let joined = paths
                        .iter()
                        .map(|p| windows_to_wsl_path(p))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        let count_s = count.to_string();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.copied_paths", &[("count", &count_s)]),
                            ToastKind::Success,
                        );
                    }
                }
                UiAction::CopyRelativePaths(paths) => {
                    let base = self.active_pane_ref().current_tab().path.clone();
                    let count = paths.len();
                    let joined = paths
                        .iter()
                        .map(|p| {
                            p.strip_prefix(&base)
                                .unwrap_or(p.as_path())
                                .display()
                                .to_string()
                        })
                        .collect::<Vec<_>>()
                        .join("\r\n");
                    if !joined.is_empty() {
                        ctx.copy_text(joined);
                        let count_s = count.to_string();
                        self.push_toast(
                            ctx,
                            tr_fmt(lang, "toast.copied_paths", &[("count", &count_s)]),
                            ToastKind::Success,
                        );
                    }
                }
                UiAction::OpenNetworkHub(tab) => {
                    let mut should_scan_lan = false;
                    {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.network_hub.active_tab = tab;
                        g.network_hub.available_letters = network::available_drive_letters();
                        g.network_hub.status_error = None;
                        if tab == NetworkHubTab::Discover
                            && g.network_hub.lan_hosts.is_empty()
                            && !g.network_hub.lan_scanning
                        {
                            g.network_hub.lan_scanning = true;
                            should_scan_lan = true;
                        }
                    }
                    self.modal = Some(ActiveModal::NetworkHub);
                    if should_scan_lan {
                        let req_id = self.alloc_id();
                        let _ = self
                            .workers
                            .tx
                            .send(WorkerRequest::DiscoverLanHosts { request_id: req_id });
                    }
                }
                UiAction::OpenRemoteBrowser(loc) => {
                    let remote_dir = if loc.remote_path.trim().is_empty() {
                        "/".to_string()
                    } else {
                        loc.remote_path.trim().to_string()
                    };
                    let password = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        let pwd = g.remote_browser.password.clone();
                        g.remote_browser.protocol = loc.protocol;
                        g.remote_browser.name = loc.name.clone();
                        g.remote_browser.host = loc.host.clone();
                        g.remote_browser.port = if loc.port == 0 {
                            loc.protocol.default_port()
                        } else {
                            loc.port
                        };
                        g.remote_browser.username = loc.username.clone();
                        g.remote_browser.password = pwd.clone();
                        g.remote_browser.current_dir = remote_dir.clone();
                        g.remote_browser.path_input = remote_dir.clone();
                        g.remote_browser.entries.clear();
                        g.remote_browser.selected = None;
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        pwd
                    };
                    self.modal = Some(ActiveModal::RemoteBrowser);
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteListDir {
                        request_id: req_id,
                        protocol: loc.protocol,
                        host: loc.host,
                        port: if loc.port == 0 {
                            loc.protocol.default_port()
                        } else {
                            loc.port
                        },
                        username: loc.username,
                        password,
                        remote_dir,
                    });
                }
                UiAction::ConnectNetworkLocation(loc) => {
                    if matches!(loc.protocol, RemoteProtocol::Smb | RemoteProtocol::WebDav) {
                        let target = if let Some(letter) = &loc.drive_letter {
                            let l = letter.trim().trim_end_matches(':');
                            format!("{l}:\\")
                        } else {
                            network::normalize_remote_target(
                                loc.protocol,
                                &loc.host,
                                loc.port,
                                &loc.remote_path,
                            )
                        };
                        self.navigate_pane(self.active_pane, PathBuf::from(target), true);
                        if matches!(self.modal, Some(ActiveModal::NetworkHub)) {
                            self.modal = None;
                        }
                    } else {
                        let rb_action = UiAction::OpenRemoteBrowser(loc);
                        self.handle_actions(ctx, vec![rb_action]);
                    }
                }
                UiAction::MapNetworkDrive {
                    drive_letter,
                    remote_path,
                    username,
                    password,
                    persistent,
                    open_after_connect,
                    save_bookmark,
                } => {
                    if let Some(bm) = save_bookmark {
                        self.upsert_saved_network_location(bm);
                    }
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::MapNetworkDrive {
                        request_id: req_id,
                        drive_letter,
                        remote_path,
                        username,
                        password,
                        persistent,
                        open_after_connect,
                    });
                }
                UiAction::DisconnectNetworkDrive { target, force } => {
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::DisconnectNetworkDrive { target, force });
                }
                UiAction::SaveNetworkLocation(loc) => {
                    self.upsert_saved_network_location(loc);
                }
                UiAction::RemoveSavedNetworkLocation(id) => {
                    self.config.saved_network_locations.retain(|l| l.id != id);
                    self.mark_config_dirty();
                }
                UiAction::DiscoverLanHosts => {
                    let req_id = self.alloc_id();
                    let _ = self
                        .workers
                        .tx
                        .send(WorkerRequest::DiscoverLanHosts { request_id: req_id });
                }
                UiAction::EnumerateServerShares(server) => {
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::EnumerateServerShares {
                        request_id: req_id,
                        server,
                    });
                }
                UiAction::TestNetworkConnection {
                    protocol,
                    host,
                    port,
                    remote_path,
                } => {
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::TestNetworkConnection {
                        request_id: req_id,
                        protocol,
                        host,
                        port,
                        remote_path,
                    });
                }
                UiAction::OpenWindowsMapDriveDialog => {
                    if let Err(err) = network::open_windows_map_drive_dialog() {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
                UiAction::RemoteNavigate(remote_dir) => {
                    let rb = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        g.remote_browser.path_input = remote_dir.clone();
                        g.remote_browser.clone()
                    };
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteListDir {
                        request_id: req_id,
                        protocol: rb.protocol,
                        host: rb.host,
                        port: rb.port,
                        username: rb.username,
                        password: rb.password,
                        remote_dir,
                    });
                }
                UiAction::RemoteRefresh => {
                    let rb = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        g.remote_browser.clone()
                    };
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteListDir {
                        request_id: req_id,
                        protocol: rb.protocol,
                        host: rb.host,
                        port: rb.port,
                        username: rb.username,
                        password: rb.password,
                        remote_dir: rb.current_dir,
                    });
                }
                UiAction::RemoteDownload { remote_file, name } => {
                    let dest_dir = self.active_pane_ref().current_tab().path.clone();
                    let local_dest = dest_dir.join(name);
                    let rb = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        g.remote_browser.clone()
                    };
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteDownload {
                        request_id: req_id,
                        protocol: rb.protocol,
                        host: rb.host,
                        port: rb.port,
                        username: rb.username,
                        password: rb.password,
                        remote_file,
                        local_dest,
                    });
                }
                UiAction::RemoteUploadSelected(pane_id) => {
                    let selected_file = {
                        let tab = self.pane_ref(pane_id).current_tab();
                        primary_target_path(tab)
                            .filter(|p| p.is_file())
                            .or_else(|| tab.selected.iter().find(|p| p.is_file()).cloned())
                    };
                    if let Some(local_file) = selected_file {
                        let rb = {
                            let shared = shared_state(ctx);
                            let mut g = shared.lock().unwrap();
                            g.remote_browser.loading = true;
                            g.remote_browser.error = None;
                            g.remote_browser.clone()
                        };
                        let name = local_file
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "upload.bin".to_string());
                        let remote_dest =
                            remote_fs::join_remote_path(&rb.current_dir, &name);
                        let req_id = self.alloc_id();
                        let _ = self.workers.tx.send(WorkerRequest::RemoteUpload {
                            request_id: req_id,
                            protocol: rb.protocol,
                            host: rb.host,
                            port: rb.port,
                            username: rb.username,
                            password: rb.password,
                            local_file,
                            remote_dest,
                        });
                    } else {
                        self.push_toast(
                            ctx,
                            tr(lang, "err.not_found"),
                            ToastKind::Warning,
                        );
                    }
                }
                UiAction::RemoteMkdir(name) => {
                    let rb = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        g.remote_browser.clone()
                    };
                    let remote_path = remote_fs::join_remote_path(&rb.current_dir, &name);
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteMkdir {
                        request_id: req_id,
                        protocol: rb.protocol,
                        host: rb.host,
                        port: rb.port,
                        username: rb.username,
                        password: rb.password,
                        remote_path,
                    });
                }
                UiAction::RemoteDelete {
                    remote_path,
                    is_dir,
                } => {
                    let rb = {
                        let shared = shared_state(ctx);
                        let mut g = shared.lock().unwrap();
                        g.remote_browser.loading = true;
                        g.remote_browser.error = None;
                        g.remote_browser.clone()
                    };
                    let req_id = self.alloc_id();
                    let _ = self.workers.tx.send(WorkerRequest::RemoteDelete {
                        request_id: req_id,
                        protocol: rb.protocol,
                        host: rb.host,
                        port: rb.port,
                        username: rb.username,
                        password: rb.password,
                        remote_path,
                        is_dir,
                    });
                }
                UiAction::OpenSshTerminal {
                    host,
                    port,
                    username,
                } => {
                    if let Err(err) = remote_fs::open_ssh_terminal(&host, port, &username) {
                        self.push_toast(ctx, err, ToastKind::Error);
                    }
                }
            }
        }
    }

    fn upsert_saved_network_location(&mut self, loc: SavedNetworkLocation) {
        if let Some(existing) = self
            .config
            .saved_network_locations
            .iter_mut()
            .find(|l| l.id == loc.id || (l.protocol == loc.protocol && l.host == loc.host && l.remote_path == loc.remote_path))
        {
            *existing = loc;
        } else {
            self.config.saved_network_locations.push(loc);
        }
        self.mark_config_dirty();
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
        if let Some(found) = self.find_cached_entry(path) {
            return Some(found);
        }
        if path.exists() {
            let meta = std::fs::metadata(path).ok();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let is_dir = meta.as_ref().map_or_else(|| path.is_dir(), |m| m.is_dir());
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

    fn restore_pane_snapshot(&mut self, pane_id: usize, snap: &PaneSnapshot) {
        if snap.tabs.is_empty() {
            return;
        }
        let mut tabs = Vec::new();
        for ts in &snap.tabs {
            let id = self.alloc_id();
            tabs.push(TabState::from_snapshot(id, ts));
        }
        let pane = self.pane_mut(pane_id);
        pane.tabs = tabs;
        pane.active_tab = snap.active_tab.min(pane.tabs.len().saturating_sub(1));
        pane.address_input = pane.current_tab().path.display().to_string();
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>) {
        let text_focused = ctx.wants_keyboard_input();
        let pane_id = self.active_pane;

        // Collect flags inside `ctx.input_mut` without calling `ctx.data_mut` / `shared_state(ctx)`,
        // which would try to upgrade egui's internal ContextImpl RwLock and deadlock on this thread.
        let mut focus_address = false;
        let mut focus_filter = false;
        let mut escape_pressed = false;
        let mut typeahead_chars = String::new();
        let mut open_quick_jump = false;
        let mut open_kbd_context_menu: Option<(Pos2, Vec<PathBuf>)> = None;

        let tab_snapshot_info = {
            let pane = self.pane_ref(pane_id);
            let tab = pane.current_tab();
            let is_2d = !matches!(tab.view_mode, ViewMode::Details);
            let cols = tab.last_grid_cols.max(1);
            let page_rows = tab.last_viewport_rows.max(1);
            let primary = primary_target_path(tab);
            let selected_ordered = selected_paths_for(pane);
            let selected_count = tab.selected.len();
            let has_selection_or_cursor = primary.is_some() || selected_count > 0;
            (is_2d, cols, page_rows, primary, selected_ordered, selected_count, has_selection_or_cursor)
        };
        let (is_2d, cols, page_rows, primary_target, selected_ordered, selected_count, has_target) =
            tab_snapshot_info;

        let can_pane_shortcut =
            !text_focused && self.modal.is_none() && self.tools.active_tool != Some(ActiveTool::Palette);
        let can_file_pane_nav = can_pane_shortcut && self.tools.active_tool.is_none();

        ctx.input_mut(|i| {
            let m = i.modifiers;

            // Mouse thumb navigation buttons (Windows Explorer Back/Forward)
            if i.pointer.button_clicked(egui::PointerButton::Extra1) {
                actions.push(UiAction::NavigateBack(pane_id));
            } else if i.pointer.button_clicked(egui::PointerButton::Extra2) {
                actions.push(UiAction::NavigateForward(pane_id));
            }

            // Global shortcuts that work regardless of text focus
            if (m.ctrl && m.shift && i.key_pressed(Key::P))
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
            if m.ctrl && !m.shift && i.key_pressed(Key::G) {
                open_quick_jump = true;
                return;
            }
            if m.ctrl && m.shift && i.key_pressed(Key::K) {
                actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
                return;
            }
            if m.alt && !m.ctrl && !m.shift && i.key_pressed(Key::Home) {
                actions.push(UiAction::OpenThisPc(pane_id));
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

            if !can_pane_shortcut {
                return;
            }

            // On Windows, egui-winit translates Shift+Delete into Event::Cut, Ctrl+X into Event::Cut,
            // Ctrl+C / Ctrl+Shift+C into Event::Copy, and Ctrl+V into Event::Paste without emitting
            // Key::Delete/X/C/V. Handle those semantic clipboard/cut events explicitly!
            let mut handled_semantic_clip = false;
            for ev in &i.events {
                match ev {
                    egui::Event::Cut => {
                        handled_semantic_clip = true;
                        if m.shift && !m.ctrl {
                            if !selected_ordered.is_empty() {
                                actions.push(UiAction::RequestDelete {
                                    paths: selected_ordered.clone(),
                                    permanent: true,
                                });
                            }
                        } else {
                            actions.push(UiAction::CutSelected(pane_id));
                        }
                    }
                    egui::Event::Copy => {
                        handled_semantic_clip = true;
                        if m.shift {
                            actions.push(UiAction::CopyPathText(selected_ordered.clone()));
                        } else {
                            actions.push(UiAction::CopySelected(pane_id));
                        }
                    }
                    egui::Event::Paste(_) => {
                        handled_semantic_clip = true;
                        actions.push(UiAction::PasteInto(pane_id));
                    }
                    egui::Event::Text(txt) if !m.ctrl && !m.alt && can_file_pane_nav => {
                        for ch in txt.chars() {
                            if !ch.is_control() && ch != ' ' {
                                typeahead_chars.push(ch);
                            }
                        }
                    }
                    _ => {}
                }
            }

            // Tab management
            if m.ctrl && m.shift && i.key_pressed(Key::T) {
                actions.push(UiAction::ReopenClosedTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::T) {
                actions.push(UiAction::NewTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::W) {
                actions.push(UiAction::CloseActiveTab(pane_id));
            } else if m.ctrl && m.shift && i.key_pressed(Key::Tab) {
                i.consume_key(m, Key::Tab);
                actions.push(UiAction::PrevTab(pane_id));
            } else if m.ctrl && i.key_pressed(Key::Tab) {
                i.consume_key(m, Key::Tab);
                actions.push(UiAction::NextTab(pane_id));
            }

            // Dual-pane focus switch without egui focus traversal stealing Tab
            if !m.ctrl
                && can_file_pane_nav
                && (i.consume_key(m, Key::Tab) || (i.key_pressed(Key::F6) && !m.shift))
                && self.config.dual_pane
            {
                actions.push(UiAction::FocusPane(1 - pane_id));
            }

            // Navigation
            if m.alt && i.key_pressed(Key::ArrowLeft) {
                actions.push(UiAction::NavigateBack(pane_id));
            } else if !m.ctrl && !m.alt && i.key_pressed(Key::Backspace) {
                match self.config.backspace_action {
                    BackspaceAction::HistoryBack => actions.push(UiAction::NavigateBack(pane_id)),
                    BackspaceAction::NavigateUp => actions.push(UiAction::NavigateUp(pane_id)),
                }
            } else if m.alt && i.key_pressed(Key::ArrowRight) {
                actions.push(UiAction::NavigateForward(pane_id));
            } else if m.alt && i.key_pressed(Key::ArrowUp) {
                actions.push(UiAction::NavigateUp(pane_id));
            } else if m.ctrl && i.key_pressed(Key::R) {
                actions.push(UiAction::RefreshPane(pane_id));
            } else if i.key_pressed(Key::F5) {
                if self.config.dual_pane && selected_count > 0 {
                    actions.push(UiAction::CopyToOtherPane);
                } else {
                    actions.push(UiAction::RefreshPane(pane_id));
                }
            } else if m.shift && i.key_pressed(Key::F6) {
                actions.push(UiAction::MoveToOtherPane);
            }

            // Views, hidden & folder sizes
            if m.ctrl && i.key_pressed(Key::Num1) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: ViewMode::Details,
                });
            } else if m.ctrl && i.key_pressed(Key::Num2) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: ViewMode::Grid,
                });
            } else if m.ctrl && i.key_pressed(Key::Num3) {
                actions.push(UiAction::SetViewMode {
                    pane_id,
                    mode: ViewMode::CompactList,
                });
            } else if m.ctrl && i.key_pressed(Key::H) {
                actions.push(UiAction::ToggleHidden);
            } else if m.alt && m.shift && i.key_pressed(Key::S) {
                actions.push(UiAction::ComputeFolderSizes(pane_id));
            }

            // Tools & File Shelf
            if m.ctrl && i.key_pressed(Key::M) {
                actions.push(UiAction::OpenTool(ActiveTool::BatchRename));
            } else if m.ctrl && i.key_pressed(Key::D) {
                actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
            } else if m.ctrl && m.shift && i.key_pressed(Key::B) {
                actions.push(UiAction::ShelfAdd(selected_ordered.clone()));
            } else if m.ctrl && !m.shift && i.key_pressed(Key::B) {
                actions.push(UiAction::ShelfToggle);
            }

            // Shift+F10 Context Menu
            if m.shift && i.key_pressed(Key::F10) && can_file_pane_nav {
                let pos = i
                    .pointer
                    .hover_pos()
                    .unwrap_or_else(|| i.screen_rect().center());
                let paths = if !selected_ordered.is_empty() {
                    selected_ordered.clone()
                } else {
                    primary_target.clone().into_iter().collect()
                };
                open_kbd_context_menu = Some((pos, paths));
            }

            // Selection & File ops
            if m.ctrl && i.key_pressed(Key::A) {
                actions.push(UiAction::SelectAll(pane_id));
            } else if m.ctrl && i.key_pressed(Key::I) {
                actions.push(UiAction::InvertSelection(pane_id));
            } else if m.ctrl && i.consume_key(m, Key::Space) {
                actions.push(UiAction::ToggleCursorSelection(pane_id));
            } else if !handled_semantic_clip && m.ctrl && m.shift && i.key_pressed(Key::C) {
                actions.push(UiAction::CopyPathText(selected_ordered.clone()));
            } else if !handled_semantic_clip && m.ctrl && i.key_pressed(Key::C) {
                actions.push(UiAction::CopySelected(pane_id));
            } else if !handled_semantic_clip && m.ctrl && i.key_pressed(Key::X) {
                actions.push(UiAction::CutSelected(pane_id));
            } else if !handled_semantic_clip && m.ctrl && i.key_pressed(Key::V) {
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
                if let Some(target) = primary_target.clone() {
                    actions.push(UiAction::RequestRename(target));
                }
            } else if can_file_pane_nav && !m.ctrl && !m.alt && !m.shift && i.consume_key(m, Key::Space) {
                actions.push(UiAction::ToggleQuickLook(primary_target.clone()));
            } else if m.alt && i.key_pressed(Key::Enter) {
                if selected_count > 1 {
                    actions.push(UiAction::ShowMultiProperties(selected_ordered.clone()));
                } else if let Some(target) = primary_target.clone() {
                    actions.push(UiAction::ShowProperties(target));
                }
            } else if m.ctrl && i.key_pressed(Key::Enter) {
                if let Some(target) = primary_target.clone() {
                    actions.push(UiAction::OpenInNewTab {
                        pane_id,
                        path: target,
                    });
                }
            } else if i.key_pressed(Key::Enter) && has_target && can_file_pane_nav {
                if selected_count > 1 {
                    actions.push(UiAction::OpenSelected(pane_id));
                } else if let Some(target) = primary_target.clone() {
                    actions.push(UiAction::OpenEntry {
                        pane_id,
                        path: target,
                    });
                }
            } else if !handled_semantic_clip && i.key_pressed(Key::Delete) {
                let paths = if !selected_ordered.is_empty() {
                    selected_ordered.clone()
                } else {
                    primary_target.clone().into_iter().collect()
                };
                if !paths.is_empty() {
                    actions.push(UiAction::RequestDelete {
                        paths,
                        permanent: m.shift,
                    });
                }
            }

            // Full 1D & 2D Keyboard Cursor Navigation + Shift/Ctrl Multi-Selection
            if !m.alt && can_file_pane_nav {
                let row_stride = if is_2d { cols as isize } else { 1 };
                let page_delta = row_stride * (page_rows as isize);

                if i.key_pressed(Key::ArrowDown) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: row_stride,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if i.key_pressed(Key::ArrowUp) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: -row_stride,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if is_2d && i.key_pressed(Key::ArrowRight) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: 1,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if is_2d && i.key_pressed(Key::ArrowLeft) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: -1,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if i.key_pressed(Key::PageDown) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: page_delta,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if i.key_pressed(Key::PageUp) {
                    actions.push(UiAction::MoveCursor {
                        pane_id,
                        delta: -page_delta,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if i.key_pressed(Key::Home) {
                    actions.push(UiAction::MoveCursorEdge {
                        pane_id,
                        to_end: false,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                } else if i.key_pressed(Key::End) {
                    actions.push(UiAction::MoveCursorEdge {
                        pane_id,
                        to_end: true,
                        shift: m.shift,
                        ctrl: m.ctrl,
                    });
                }
            }
        });

        // Apply `shared_state` mutations outside `ctx.input_mut(...)` so `ctx.data_mut` never deadlocks.
        if let Some((pos, paths)) = open_kbd_context_menu {
            self.kbd_context_menu = Some((pane_id, pos, paths));
        }
        if open_quick_jump {
            self.sync_quick_jump_state(ctx);
            actions.push(UiAction::OpenTool(ActiveTool::QuickJump));
        }
        if !typeahead_chars.is_empty() {
            self.handle_typeahead(ctx, pane_id, &typeahead_chars);
        }
        if focus_address {
            shared_state(ctx).lock().unwrap().focus_address_pane = Some(pane_id);
        }
        if focus_filter {
            shared_state(ctx).lock().unwrap().focus_filter_pane = Some(pane_id);
        }
        if escape_pressed {
            if self.kbd_context_menu.take().is_some() {
                return;
            }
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
                    } else if self.terminal.open {
                        if !self.terminal.input.is_empty() {
                            self.terminal.input.clear();
                        } else {
                            actions.push(UiAction::ToggleTerminal);
                        }
                    } else if !self.pane_ref(pane_id).current_tab().selected.is_empty() {
                        actions.push(UiAction::ClearSelection(pane_id));
                    }
                }
            }
        }
    }

    fn handle_typeahead(&mut self, ctx: &egui::Context, pane_id: usize, typed: &str) {
        let now = Instant::now();
        let typed_lower = typed.to_lowercase();
        let (query, match_index) = {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            let expired = g
                .typeahead_at
                .is_none_or(|t| now.duration_since(t) > Duration::from_millis(900));
            if expired || g.typeahead_pane != Some(pane_id) {
                g.typeahead_query = typed_lower;
                g.typeahead_match_index = 0;
            } else if typed_lower.chars().count() == 1 && g.typeahead_query == typed_lower {
                // Repeated single key: cycle matches unless a 2-char prefix exists.
                let extended = format!("{}{}", g.typeahead_query, typed_lower);
                let tab = self.pane_ref(pane_id).current_tab();
                let has_extended = tab
                    .filtered_indices
                    .iter()
                    .any(|&ei| tab.entries[ei].name.to_lowercase().starts_with(&extended));
                if has_extended {
                    g.typeahead_query = extended;
                    g.typeahead_match_index = 0;
                } else {
                    g.typeahead_match_index = g.typeahead_match_index.wrapping_add(1);
                }
            } else {
                g.typeahead_query.push_str(&typed_lower);
                g.typeahead_match_index = 0;
            }
            g.typeahead_pane = Some(pane_id);
            g.typeahead_at = Some(now);
            (g.typeahead_query.clone(), g.typeahead_match_index)
        };
        ctx.request_repaint_after(Duration::from_millis(900));

        let tab = self.pane_mut(pane_id).current_tab_mut();
        let query_ascii = query.is_ascii();
        let query_bytes = query.as_bytes();
        let mut prefix_matches: Vec<(usize, usize)> = tab
            .filtered_indices
            .iter()
            .enumerate()
            .filter(|(_, &ei)| {
                let name = &tab.entries[ei].name;
                if query_ascii && name.is_ascii() {
                    name.as_bytes()
                        .get(..query_bytes.len())
                        .is_some_and(|p| p.eq_ignore_ascii_case(query_bytes))
                } else {
                    name.to_lowercase().starts_with(&query)
                }
            })
            .map(|(vis, &ei)| (vis, ei))
            .collect();
        if prefix_matches.is_empty() {
            prefix_matches = tab
                .filtered_indices
                .iter()
                .enumerate()
                .filter(|(_, &ei)| {
                    let name = &tab.entries[ei].name;
                    if query_ascii && name.is_ascii() {
                        name.as_bytes()
                            .windows(query_bytes.len().max(1))
                            .any(|w| w.eq_ignore_ascii_case(query_bytes))
                    } else {
                        name.to_lowercase().contains(&query)
                    }
                })
                .map(|(vis, &ei)| (vis, ei))
                .collect();
        }
        if !prefix_matches.is_empty() {
            let (vis_idx, ei) = prefix_matches[match_index % prefix_matches.len()];
            let target = tab.entries[ei].path.clone();
            tab.selected.clear();
            tab.selected.insert(target.clone());
            tab.anchor_index = Some(vis_idx);
            tab.cursor_index = Some(vis_idx);
            tab.scroll_to_cursor = true;
            tab.recompute_selected_bytes();
            if self.config.show_preview {
                self.request_preview_for(target);
            }
        }
    }

    fn render_keyboard_context_menu(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Vec<UiAction>,
    ) {
        let Some((pane_id, pos, paths)) = self.kbd_context_menu.clone() else {
            return;
        };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.kbd_context_menu = None;
            return;
        }
        let lang = self.config.language;
        let p = &self.palette;
        let mut close_menu = false;
        let screen = ctx.screen_rect();
        let clamped_pos = egui::pos2(
            pos.x.clamp(
                screen.left() + 8.0,
                (screen.right() - 240.0).max(screen.left() + 8.0),
            ),
            pos.y.clamp(
                screen.top() + 8.0,
                (screen.bottom() - 360.0).max(screen.top() + 8.0),
            ),
        );
        let cwd = if pane_id == 0 {
            self.left_pane.current_tab().path.clone()
        } else {
            self.right_pane.current_tab().path.clone()
        };

        let resp = egui::Area::new(egui::Id::new("velofm_kbd_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(clamped_pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(p.bg_elevated)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(egui::CornerRadius::same(p.btn_radius().min(8)))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(210.0);
                        if !paths.is_empty() {
                            if ui.button(tr(lang, "action.open")).clicked() {
                                if paths.len() == 1 {
                                    actions.push(UiAction::OpenEntry {
                                        pane_id,
                                        path: paths[0].clone(),
                                    });
                                } else {
                                    actions.push(UiAction::OpenSelected(pane_id));
                                }
                                close_menu = true;
                            }
                            if paths.len() == 1 && ui.button(tr(lang, "action.rename")).clicked() {
                                actions.push(UiAction::RequestRename(paths[0].clone()));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.reveal_explorer")).clicked() {
                                actions.push(UiAction::RevealInExplorer(paths[0].clone()));
                                close_menu = true;
                            }
                            let term_dir = if paths.len() == 1 && paths[0].is_dir() {
                                paths[0].clone()
                            } else {
                                paths[0].parent().unwrap_or(&cwd).to_path_buf()
                            };
                            if ui.button(tr(lang, "action.open_ext_terminal")).clicked() {
                                actions.push(UiAction::OpenExternalTerminalAt(term_dir));
                                close_menu = true;
                            }
                            ui.separator();
                            if ui.button(tr(lang, "action.cut")).clicked() {
                                actions.push(UiAction::CutSelected(pane_id));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.copy")).clicked() {
                                actions.push(UiAction::CopySelected(pane_id));
                                close_menu = true;
                            }
                            if paths.len() == 1 && paths[0].is_dir() {
                                if ui.button(tr(lang, "action.paste_into_folder")).clicked() {
                                    actions.push(UiAction::PasteIntoDir {
                                        pane_id,
                                        dest_dir: paths[0].clone(),
                                    });
                                    close_menu = true;
                                }
                            } else if ui.button(tr(lang, "action.paste")).clicked() {
                                actions.push(UiAction::PasteInto(pane_id));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.duplicate_items")).clicked() {
                                actions.push(UiAction::DuplicateItems {
                                    pane_id,
                                    paths: paths.clone(),
                                });
                                close_menu = true;
                            }
                            ui.menu_button(tr(lang, "action.copy_path"), |ui| {
                                if ui.button(tr(lang, "action.copy_path")).clicked() {
                                    actions.push(UiAction::CopyPathText(paths.clone()));
                                    close_menu = true;
                                    ui.close_menu();
                                }
                                if ui.button(tr(lang, "action.copy_quoted_path")).clicked() {
                                    actions.push(UiAction::CopyQuotedPaths(paths.clone()));
                                    close_menu = true;
                                    ui.close_menu();
                                }
                                if ui.button(tr(lang, "action.copy_relative_path")).clicked() {
                                    actions.push(UiAction::CopyRelativePaths(paths.clone()));
                                    close_menu = true;
                                    ui.close_menu();
                                }
                                if ui.button(tr(lang, "action.copy_wsl_path")).clicked() {
                                    actions.push(UiAction::CopyWslPaths(paths.clone()));
                                    close_menu = true;
                                    ui.close_menu();
                                }
                                if ui.button(tr(lang, "action.copy_name")).clicked() {
                                    actions.push(UiAction::CopyFileNames(paths.clone()));
                                    close_menu = true;
                                    ui.close_menu();
                                }
                            });
                            if ui.button(tr(lang, "action.add_to_shelf")).clicked() {
                                actions.push(UiAction::ShelfAdd(paths.clone()));
                                close_menu = true;
                            }
                            if self.config.dual_pane {
                                if ui.button(tr(lang, "action.copy_to_other")).clicked() {
                                    actions.push(UiAction::CopyToOtherPane);
                                    close_menu = true;
                                }
                                if ui.button(tr(lang, "action.move_to_other")).clicked() {
                                    actions.push(UiAction::MoveToOtherPane);
                                    close_menu = true;
                                }
                            }
                            ui.separator();
                            if ui.button(tr(lang, "action.delete")).clicked() {
                                actions.push(UiAction::RequestDelete {
                                    paths: paths.clone(),
                                    permanent: false,
                                });
                                close_menu = true;
                            }
                            if ui
                                .button(
                                    egui::RichText::new(tr(lang, "action.delete_perm"))
                                        .color(p.error),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::RequestDelete {
                                    paths: paths.clone(),
                                    permanent: true,
                                });
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.properties")).clicked() {
                                if paths.len() > 1 {
                                    actions.push(UiAction::ShowMultiProperties(paths.clone()));
                                } else {
                                    actions.push(UiAction::ShowProperties(paths[0].clone()));
                                }
                                close_menu = true;
                            }
                        } else {
                            if ui.button(tr(lang, "action.paste")).clicked() {
                                actions.push(UiAction::PasteInto(pane_id));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.new_folder")).clicked() {
                                actions.push(UiAction::RequestNewFolder(pane_id));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.new_file")).clicked() {
                                actions.push(UiAction::RequestNewFile(pane_id));
                                close_menu = true;
                            }
                            ui.separator();
                            if ui.button(tr(lang, "action.open_terminal")).clicked() {
                                actions.push(UiAction::OpenInTerminal(cwd.clone()));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.open_ext_terminal")).clicked() {
                                actions.push(UiAction::OpenExternalTerminalAt(cwd.clone()));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "nav.refresh")).clicked() {
                                actions.push(UiAction::RefreshPane(pane_id));
                                close_menu = true;
                            }
                            if ui.button(tr(lang, "action.properties")).clicked() {
                                actions.push(UiAction::ShowProperties(cwd));
                                close_menu = true;
                            }
                        }
                    });
            });

        if close_menu || resp.response.clicked_elsewhere() {
            self.kbd_context_menu = None;
        }
    }

    fn render_toasts(&self, ctx: &egui::Context) {
        let now = Instant::now();
        let (has_any, mut toasts_local, min_rem) = {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            if g.toasts.is_empty() {
                (false, Vec::new(), None)
            } else {
                g.toasts
                    .retain(|t| now.duration_since(t.created_at) < Duration::from_millis(3200));
                let rem = g
                    .toasts
                    .iter()
                    .map(|t| {
                        Duration::from_millis(3200)
                            .saturating_sub(now.duration_since(t.created_at))
                    })
                    .min();
                let taken = std::mem::take(&mut g.toasts);
                ( !taken.is_empty(), taken, rem )
            }
        };
        if !has_any {
            return;
        }

        let p = &self.palette;
        let mut dismissed_idx: Option<usize> = None;
        egui::Area::new(egui::Id::new("velofm_toast_stack"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for (idx, t) in toasts_local.iter().enumerate() {
                        let border_col = match t.kind {
                            ToastKind::Info => p.accent,
                            ToastKind::Success => p.success,
                            ToastKind::Warning => p.warning,
                            ToastKind::Error => p.error,
                        };
                        egui::Frame::popup(ui.style())
                            .fill(p.bg_elevated)
                            .stroke(egui::Stroke::new(1.0_f32, border_col))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&t.message)
                                            .small()
                                            .color(p.text_primary),
                                    );
                                    if ui.small_button("×").clicked() {
                                        dismissed_idx = Some(idx);
                                    }
                                });
                            });
                    }
                });
            });

        if let Some(idx) = dismissed_idx {
            if idx < toasts_local.len() {
                toasts_local.remove(idx);
            }
        }
        if !toasts_local.is_empty() {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            toasts_local.append(&mut g.toasts);
            g.toasts = toasts_local;
        }
        if let Some(rem) = min_rem {
            ctx.request_repaint_after(rem.max(Duration::from_millis(16)));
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
            let drives_ready = !self.drives.is_empty();
            let dir_ready = !self.left_pane.current_tab().loading;
            let preview_ready = !self.config.show_preview
                || self.left_pane.current_tab().cursor_index.is_none()
                || self.preview.is_some();
            let timed_out = self.screenshot_started_at.elapsed() >= Duration::from_millis(2500);
            let ready = (drives_ready && dir_ready && preview_ready) || timed_out;

            if !ready || self.screenshot_frames_left > 0 {
                if ready && self.screenshot_frames_left > 0 {
                    self.screenshot_frames_left -= 1;
                }
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                ctx.request_repaint();
            }
        }
    }
    fn persist_session_and_config(&mut self) {
        if self.ephemeral_session {
            return;
        }
        if self.config.remember_window_size {
            if let Some((w, h)) = self.last_viewport_size {
                self.config.window_width = w;
                self.config.window_height = h;
            }
        }
        if self.config.restore_tabs_on_startup {
            self.config.last_session = Some(WorkspaceSnapshot {
                name: "__last_session__".to_string(),
                dual_pane: self.config.dual_pane,
                show_preview: self.config.show_preview,
                active_pane: self.active_pane,
                left_pane: pane_to_snapshot(&self.left_pane),
                right_pane: pane_to_snapshot(&self.right_pane),
            });
        }
        let _ = save_config(&self.config);
    }
}

impl eframe::App for VeloApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.dwm_apply_frames < 3 {
            self.dwm_apply_frames += 1;
            self.apply_dwm_chrome();
        }

        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let w = rect.width();
            let h = rect.height();
            if !self.viewport_size_healed {
                self.viewport_size_healed = true;
                if w < 860.0 || h < 560.0 {
                    let target_w = self.config.window_width.clamp(920.0, 3840.0);
                    let target_h = self.config.window_height.clamp(600.0, 2160.0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                        target_w, target_h,
                    )));
                }
            }
            if w >= 860.0 && h >= 560.0 {
                self.last_viewport_size = Some((w, h));
            }
        }

        // Expire stale typeahead badge cleanly without continuous polling.
        {
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            if let Some(t) = g.typeahead_at {
                if t.elapsed() >= Duration::from_millis(900) {
                    g.typeahead_query.clear();
                    g.typeahead_at = None;
                    g.typeahead_pane = None;
                    g.typeahead_match_index = 0;
                }
            }
        }

        if let Some(dirty_at) = self.config_dirty_since {
            if dirty_at.elapsed() >= Duration::from_millis(350) {
                self.flush_config_async();
            } else {
                ctx.request_repaint_after(Duration::from_millis(360) - dirty_at.elapsed());
            }
        }

        self.drain_worker_events(ctx);
        crate::ui::file_views::clear_thumbnail_cache_if_requested(ctx);
        self.handle_screenshot_qa(ctx);

        let mut actions = Vec::new();
        self.handle_global_shortcuts(ctx, &mut actions);
        if let Some(msg) = self.status_message.take() {
            self.push_toast(ctx, msg, ToastKind::Info);
        }

        {
            let active_tab = self.active_pane_ref().current_tab();
            let active_path = active_tab.path.clone();
            let active_virtual = active_tab.virtual_view;
            let shared = shared_state(ctx);
            let mut g = shared.lock().unwrap();
            g.active_pane_path = active_path;
            g.active_pane_virtual = active_virtual;
            if g.drives_snapshot.len() != self.drives.len() {
                g.drives_snapshot = self.drives.clone();
            }
            if g.known_folders_snapshot.len() != self.known_folders.len() {
                g.known_folders_snapshot = self.known_folders.clone();
            }
        }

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
            config: &self.config,
        };

        egui::TopBottomPanel::top("velofm_toolbar")
            .frame(toolbar_frame(&self.palette, self.config.density))
            .exact_height(self.config.density.toolbar_height())
            .show(ctx, |ui| {
                let pane_ref = if self.active_pane == 0 {
                    &mut self.left_pane
                } else {
                    &mut self.right_pane
                };
                actions.extend(toolbar::render_toolbar(ui, pane_ref, &snap));
            });

        {
            shared_state(ctx).lock().unwrap().terminal_open = self.terminal.open;
        }

        egui::TopBottomPanel::bottom("velofm_status_bar")
            .frame(status_bar_frame(&self.palette))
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

        let shelf_open = shared_state(ctx).lock().unwrap().shelf_open;
        if shelf_open {
            egui::TopBottomPanel::bottom("velofm_file_shelf")
                .frame(panel_frame(&self.palette))
                .exact_height(38.0)
                .show(ctx, |ui| {
                    actions.extend(power_panels::render_file_shelf_bar(
                        ui,
                        self.active_pane,
                        &snap,
                    ));
                });
        }

        if self.terminal.open {
            let cwd = self.active_pane_ref().current_tab().path.clone();
            let vh = ctx.screen_rect().height().max(500.0);
            let max_h = (vh * 0.65).max(320.0);
            let (panel_id, default_h, min_h) = if self.terminal.expanded {
                (
                    "velofm_terminal_drawer_expanded",
                    (vh * 0.46).clamp(340.0, max_h),
                    240.0,
                )
            } else {
                (
                    "velofm_terminal_drawer",
                    self.terminal.height.clamp(200.0, max_h),
                    200.0,
                )
            };
            let drawer_frame = egui::Frame::side_top_panel(&ctx.style())
                .fill(self.palette.bg_secondary)
                .inner_margin(egui::Margin::symmetric(10, 8));
            egui::TopBottomPanel::bottom(panel_id)
                .frame(drawer_frame)
                .resizable(true)
                .default_height(default_h)
                .min_height(min_h)
                .max_height(max_h)
                .show(ctx, |ui| {
                    actions.extend(terminal_drawer::render_terminal_drawer(
                        ui,
                        &cwd,
                        &mut self.terminal,
                        &snap,
                    ));
                });
        }

        let sidebar_collapsed = shared_state(ctx).lock().unwrap().sidebar_collapsed;
        let sidebar_panel = egui::SidePanel::left("velofm_sidebar").frame(sidebar_frame(&self.palette));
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
                .frame(panel_frame(&self.palette))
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

        egui::CentralPanel::default()
            .frame(canvas_frame(&self.palette))
            .show(ctx, |ui| {
                let islands = self.palette.floating_islands();
                let pane_island_frame = || {
                    egui::Frame::new()
                        .fill(self.palette.bg_primary)
                        .stroke(self.palette.card_stroke())
                        .corner_radius(egui::CornerRadius::same(self.palette.card_radius()))
                        .inner_margin(egui::Margin::ZERO)
                };
                let mut pane_rects: [Option<Rect>; 2] = [None, None];
                if self.config.dual_pane {
                    let avail = ui.available_rect_before_wrap();
                    let splitter_w = if islands { 8.0_f32 } else { 4.0_f32 };
                    let usable_w = (avail.width() - splitter_w).max(360.0);
                    let min_pane = 180.0_f32.min(usable_w * 0.45);
                    let left_w = (usable_w * self.dual_pane_ratio)
                        .clamp(min_pane, (usable_w - min_pane).max(min_pane));
                    let left_rect =
                        Rect::from_min_size(avail.min, Vec2::new(left_w, avail.height()));
                    let splitter_rect = Rect::from_min_size(
                        Pos2::new(left_rect.max.x, avail.min.y),
                        Vec2::new(splitter_w, avail.height()),
                    );
                    let right_rect = Rect::from_min_max(
                        Pos2::new(splitter_rect.max.x, avail.min.y),
                        avail.max,
                    );
                    pane_rects = [Some(left_rect), Some(right_rect)];

                    ui.scope_builder(UiBuilder::new().max_rect(left_rect), |ui| {
                        ui.set_clip_rect(left_rect);
                        if islands {
                            pane_island_frame().show(ui, |ui| {
                                ui.set_min_size(left_rect.size());
                                actions.extend(pane::render_pane(
                                    ui,
                                    &mut self.left_pane,
                                    self.active_pane == 0,
                                    &snap,
                                ));
                            });
                        } else {
                            actions.extend(pane::render_pane(
                                ui,
                                &mut self.left_pane,
                                self.active_pane == 0,
                                &snap,
                            ));
                        }
                    });

                    let split_resp = ui.interact(
                        splitter_rect.expand2(Vec2::new(2.0, 0.0)),
                        egui::Id::new("velofm_dual_pane_splitter"),
                        Sense::click_and_drag(),
                    );
                    if split_resp.hovered() || split_resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if split_resp.double_clicked() {
                        self.dual_pane_ratio = 0.5;
                    } else if split_resp.dragged() {
                        if let Some(pointer) = split_resp.interact_pointer_pos() {
                            self.dual_pane_ratio =
                                ((pointer.x - avail.left()) / avail.width().max(1.0)).clamp(0.2, 0.8);
                        }
                    }
                    let line_col = if split_resp.hovered() || split_resp.dragged() {
                        snap.palette.accent
                    } else {
                        snap.palette.border
                    };
                    if islands {
                        let grip_h = if split_resp.hovered() || split_resp.dragged() {
                            52.0
                        } else {
                            28.0
                        };
                        let grip_rect = Rect::from_center_size(
                            splitter_rect.center(),
                            Vec2::new(3.0, grip_h),
                        );
                        ui.painter().rect_filled(
                            grip_rect,
                            egui::CornerRadius::same(2),
                            line_col,
                        );
                    } else {
                        let cx = splitter_rect.center().x;
                        ui.painter().line_segment(
                            [
                                Pos2::new(cx, splitter_rect.top()),
                                Pos2::new(cx, splitter_rect.bottom()),
                            ],
                            egui::Stroke::new(
                                if split_resp.hovered() || split_resp.dragged() {
                                    2.0_f32
                                } else {
                                    1.0_f32
                                },
                                line_col,
                            ),
                        );
                    }

                    ui.scope_builder(UiBuilder::new().max_rect(right_rect), |ui| {
                        ui.set_clip_rect(right_rect);
                        if islands {
                            pane_island_frame().show(ui, |ui| {
                                ui.set_min_size(right_rect.size());
                                actions.extend(pane::render_pane(
                                    ui,
                                    &mut self.right_pane,
                                    self.active_pane == 1,
                                    &snap,
                                ));
                            });
                        } else {
                            actions.extend(pane::render_pane(
                                ui,
                                &mut self.right_pane,
                                self.active_pane == 1,
                                &snap,
                            ));
                        }
                    });
                } else {
                    pane_rects[0] = Some(ui.max_rect());
                    if islands {
                        let avail_size = ui.available_size();
                        pane_island_frame().show(ui, |ui| {
                            ui.set_min_size(avail_size);
                            actions.extend(pane::render_pane(
                                ui,
                                &mut self.left_pane,
                                true,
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
                }

                // External OS drag-and-drop overlay & drop capture (hit-tested per pane in dual-pane mode)
                let (hovered_os_files, dropped_os_files, shift_down, pointer_pos) = ctx.input(|i| {
                    (
                        !i.raw.hovered_files.is_empty(),
                        i.raw.dropped_files.clone(),
                        i.modifiers.shift,
                        i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
                    )
                });
                let drop_pane = if self.config.dual_pane {
                    match (pointer_pos, pane_rects[1]) {
                        (Some(pos), Some(r)) if r.contains(pos) => 1,
                        (Some(pos), Some(_)) if pane_rects[0].is_some_and(|l| l.contains(pos)) => 0,
                        _ => self.active_pane,
                    }
                } else {
                    0
                };
                if hovered_os_files {
                    let rect = pane_rects[drop_pane].unwrap_or_else(|| ui.max_rect());
                    ui.painter().rect_filled(
                        rect,
                        6.0,
                        egui::Color32::from_rgba_unmultiplied(
                            snap.palette.accent.r(),
                            snap.palette.accent.g(),
                            snap.palette.accent.b(),
                            32,
                        ),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        6.0,
                        egui::Stroke::new(2.0_f32, snap.palette.accent),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tr(self.config.language, "drop.overlay"),
                        egui::FontId::proportional(16.0),
                        snap.palette.text_primary,
                    );
                }
                if !dropped_os_files.is_empty() {
                    let paths: Vec<PathBuf> = dropped_os_files
                        .into_iter()
                        .filter_map(|df| df.path)
                        .collect();
                    if !paths.is_empty() {
                        actions.push(UiAction::ExternalFilesDropped {
                            pane_id: drop_pane,
                            paths,
                            copy: !shift_down,
                        });
                    }
                }
            });

        self.render_toasts(ctx);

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
        if matches!(self.modal, Some(ActiveModal::UndoHistory)) {
            modals::publish_undo_history(ctx, &self.undo_stack, &self.redo_stack);
        }
        actions.extend(modals::render_modals(
            ctx,
            &mut self.modal,
            &self.config,
            &snap,
        ));
        self.render_keyboard_context_menu(ctx, &mut actions);

        self.handle_actions(ctx, actions);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_session_and_config();
    }
}

fn parse_cli_view_mode() -> Option<ViewMode> {
    let args: Vec<String> = std::env::args().collect();
    for (idx, arg) in args.iter().enumerate() {
        let val = if arg == "--view" {
            args.get(idx + 1).map(String::as_str)
        } else {
            arg.strip_prefix("--view=")
        };
        if let Some(raw) = val {
            return match raw.trim().to_ascii_lowercase().as_str() {
                "details" => Some(ViewMode::Details),
                "grid" => Some(ViewMode::Grid),
                "compact" | "compact-list" | "compact_list" => Some(ViewMode::CompactList),
                _ => None,
            };
        }
    }
    None
}

fn sync_worker_config(config: &AppConfig) {
    set_worker_language(config.language);
    set_watcher_enabled(config.enable_dir_watcher);
    set_watcher_debounce_ms(config.watcher_debounce_ms);
    set_show_system_files(config.show_system_files);
    set_git_status_enabled(config.enable_git_status);
    set_skip_git_on_network(config.skip_git_on_network);
    set_default_conflict_policy(config.default_conflict_policy);
}

fn send_scan_request(
    tx: &Sender<WorkerRequest>,
    pane_id: usize,
    tab: &mut TabState,
    config: &AppConfig,
) {
    tab.loading = true;
    tab.error = None;
    let _ = tx.send(WorkerRequest::ScanDirConfigured {
        pane_id,
        tab_id: tab.id,
        path: tab.path.clone(),
        show_hidden: config.show_hidden,
        show_system: config.show_system_files,
        sort_column: tab.sort_column,
        sort_direction: tab.sort_direction,
        folders_first: config.folders_first,
        natural_sort: config.natural_sort,
        enable_git_status: config.enable_git_status,
    });
}

fn restore_pane_from_snapshot(pane: &mut PaneState, snap: &PaneSnapshot, next_id: &mut u64) {
    if snap.tabs.is_empty() {
        return;
    }
    let mut tabs = Vec::new();
    for ts in &snap.tabs {
        let id = *next_id;
        *next_id += 1;
        tabs.push(TabState::from_snapshot(id, ts));
    }
    pane.tabs = tabs;
    pane.active_tab = snap.active_tab.min(pane.tabs.len().saturating_sub(1));
    pane.address_input = pane.current_tab().path.display().to_string();
}

fn apply_cursor_move(
    tab: &mut TabState,
    next: usize,
    shift: bool,
    ctrl: bool,
) -> Option<PathBuf> {
    let mut preview_target = None;
    if shift {
        let anchor = tab
            .anchor_index
            .unwrap_or_else(|| tab.cursor_index.unwrap_or(0));
        tab.anchor_index = Some(anchor);
        let (lo, hi) = if anchor <= next {
            (anchor, next)
        } else {
            (next, anchor)
        };
        if !ctrl {
            tab.selected.clear();
        }
        for &ei in &tab.filtered_indices[lo..=hi] {
            tab.selected.insert(tab.entries[ei].path.clone());
        }
        tab.cursor_index = Some(next);
    } else if ctrl {
        tab.cursor_index = Some(next);
    } else {
        let path = tab.entries[tab.filtered_indices[next]].path.clone();
        tab.selected.clear();
        tab.selected.insert(path.clone());
        tab.anchor_index = Some(next);
        tab.cursor_index = Some(next);
        preview_target = Some(path);
    }
    tab.scroll_to_cursor = true;
    tab.recompute_selected_bytes();
    preview_target
}

fn primary_target_path(tab: &TabState) -> Option<PathBuf> {
    if let Some(ci) = tab.cursor_index {
        if let Some(&ei) = tab.filtered_indices.get(ci) {
            let cursor_path = &tab.entries[ei].path;
            if tab.selected.is_empty() || tab.selected.contains(cursor_path) {
                return Some(cursor_path.clone());
            }
        }
    }
    if !tab.selected.is_empty() {
        for &ei in &tab.filtered_indices {
            let p = &tab.entries[ei].path;
            if tab.selected.contains(p) {
                return Some(p.clone());
            }
        }
    }
    tab.cursor_index
        .and_then(|ci| tab.filtered_indices.get(ci))
        .map(|&ei| tab.entries[ei].path.clone())
}

fn selected_paths_ordered(pane: &PaneState) -> Vec<PathBuf> {
    let tab = pane.current_tab();
    if tab.selected.is_empty() {
        return Vec::new();
    }
    tab.filtered_indices
        .iter()
        .filter_map(|&ei| {
            let p = &tab.entries[ei].path;
            tab.selected.contains(p).then(|| p.clone())
        })
        .collect()
}

fn launch_external_terminal(config: &AppConfig, dir: &Path) -> Result<(), String> {
    let working_dir = if dir.is_dir() { dir } else { Path::new(".") };
    match config.external_terminal {
        TerminalApp::AutoWt => windows_api::open_external_terminal(working_dir),
        TerminalApp::PowerShell7 => std::process::Command::new("pwsh.exe")
            .args(["-NoExit", "-WorkingDirectory"])
            .arg(working_dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        TerminalApp::WindowsPowerShell => {
            let escaped = working_dir.to_string_lossy().replace('\'', "''");
            std::process::Command::new("powershell.exe")
                .args([
                    "-NoExit",
                    "-Command",
                    &format!("Set-Location -LiteralPath '{escaped}'"),
                ])
                .current_dir(working_dir)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        TerminalApp::Cmd => std::process::Command::new("cmd.exe")
            .args(["/K", "cd", "/D"])
            .arg(working_dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        TerminalApp::Custom => {
            let raw = config.custom_terminal_command.trim();
            if raw.is_empty() {
                return windows_api::open_external_terminal(working_dir);
            }
            let expanded = raw.replace("{dir}", &working_dir.display().to_string());
            std::process::Command::new("cmd.exe")
                .args(["/C", "start", "", &expanded])
                .current_dir(working_dir)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
}

fn launch_external_editor(config: &AppConfig, path: &Path) -> Result<(), String> {
    let editor = config.external_editor.trim();
    let cmd = if editor.is_empty() { "code" } else { editor };
    std::process::Command::new("cmd.exe")
        .args(["/C", cmd])
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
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

fn strip_win_extended_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

fn normalize_win_path(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(canon) => strip_win_extended_prefix(&canon),
        Err(_) => strip_win_extended_prefix(path),
    }
}

/// Expands leading `~` and `%VAR%` environment variables in user-entered paths.
fn expand_address_input(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return PathBuf::new();
    }
    let home_expanded = if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with(r"~\")
    {
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            let tail = trimmed
                .trim_start_matches('~')
                .trim_start_matches(['/', '\\']);
            if tail.is_empty() {
                home.display().to_string()
            } else {
                home.join(tail).display().to_string()
            }
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };

    let mut out = String::with_capacity(home_expanded.len());
    let mut rest = home_expanded.as_str();
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    PathBuf::from(out)
}

fn windows_to_wsl_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some((server, Some(_distro))) = crate::model::parse_unc_parts(path) {
        if server.eq_ignore_ascii_case("wsl.localhost") || server.eq_ignore_ascii_case("wsl$") {
            let trimmed = raw.trim_start_matches(['\\', '/']);
            let mut comps = trimmed.split(['\\', '/']).filter(|s| !s.is_empty());
            let _ = comps.next(); // server
            let _ = comps.next(); // distro
            let tail: Vec<&str> = comps.collect();
            return if tail.is_empty() {
                "/".to_string()
            } else {
                format!("/{}", tail.join("/"))
            };
        }
        let fwd = raw.replace('\\', "/");
        return format!("//{}", fwd.trim_start_matches('/'));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = raw[2..].replace('\\', "/");
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            format!("/mnt/{drive}")
        } else {
            format!("/mnt/{drive}/{rest}")
        }
    } else {
        raw.replace('\\', "/")
    }
}

/// Handles instant built-in shell commands (`clear`/`cls`, `exit`/`quit`, and single `cd`/`sl`/`set-location`)
/// so the Quick PowerShell drawer stays synchronized with the active file pane without spawning a child shell.
fn handle_builtin_terminal_command(app: &mut VeloApp, trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "clear" | "cls") {
        app.terminal.log.clear();
        return true;
    }
    if matches!(lower.as_str(), "exit" | "quit") {
        app.terminal.open = false;
        return true;
    }

    // Only intercept standalone directory-change commands; leave pipelines/chains to PowerShell.
    if trimmed.contains([';', '|', '&']) {
        return false;
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let verb = parts.next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(verb.as_str(), "cd" | "sl" | "set-location") {
        return false;
    }

    let Some(raw_arg) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
        let cwd = app.active_pane_ref().current_tab().path.clone();
        app.terminal
            .log
            .push((trimmed.to_string(), cwd.display().to_string(), false));
        return true;
    };

    let unquoted = raw_arg
        .trim_matches(|c| c == '"' || c == '\'')
        .trim();
    if unquoted.is_empty() {
        return false;
    }

    let cwd = app.active_pane_ref().current_tab().path.clone();
    let candidate = if unquoted == "~" || unquoted.starts_with("~/") || unquoted.starts_with(r"~\") {
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            let tail = unquoted
                .trim_start_matches('~')
                .trim_start_matches(['/', '\\']);
            if tail.is_empty() {
                home
            } else {
                home.join(tail)
            }
        } else {
            cwd.join(unquoted)
        }
    } else {
        let p = PathBuf::from(unquoted);
        if p.is_absolute() {
            p
        } else {
            cwd.join(p)
        }
    };

    if candidate.is_dir() {
        let resolved = normalize_win_path(&candidate);
        app.navigate_pane(app.active_pane, resolved.clone(), true);
        app.terminal.log.push((
            trimmed.to_string(),
            format!("→ {}", resolved.display()),
            false,
        ));
    } else {
        let msg = tr_fmt(
            app.config.language,
            "err.not_found",
            &[("path", &candidate.display().to_string())],
        );
        app.terminal.log.push((trimmed.to_string(), msg, true));
    }
    true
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

fn pane_to_snapshot(pane: &PaneState) -> PaneSnapshot {
    PaneSnapshot {
        tabs: pane.tabs.iter().map(TabState::to_snapshot).collect(),
        active_tab: pane.active_tab,
    }
}

fn filter_tab_only(tab: &mut TabState, tag_filter: Option<TagColor>) {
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
    tab.recompute_cached_stats();
}

fn entry_from_path_for_properties(path: &Path) -> Option<FileEntry> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let is_symlink = meta.file_type().is_symlink();
    let is_dir = if is_symlink {
        std::fs::metadata(path)
            .map(|m| m.is_dir())
            .unwrap_or_else(|_| meta.is_dir())
    } else {
        meta.is_dir()
    };
    let kind = match (is_dir, is_symlink) {
        (true, true) => crate::model::EntryKind::SymlinkDir,
        (true, false) => crate::model::EntryKind::Directory,
        (false, true) => crate::model::EntryKind::SymlinkFile,
        (false, false) => crate::model::EntryKind::File,
    };
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let extension = if is_dir {
        String::new()
    } else {
        path.extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    #[cfg(windows)]
    let attributes = {
        use std::os::windows::fs::MetadataExt;
        crate::model::FileAttributes::from_bits_truncate(meta.file_attributes())
    };
    #[cfg(not(windows))]
    let attributes = crate::model::FileAttributes::empty();
    let modified = meta.modified().ok().map(chrono::DateTime::<chrono::Utc>::from);
    let created = meta.created().ok().map(chrono::DateTime::<chrono::Utc>::from);
    Some(FileEntry {
        name,
        path: path.to_path_buf(),
        kind,
        size: if is_dir { 0 } else { meta.len() },
        modified,
        created,
        extension,
        attributes,
        git_status: None,
        tag: None,
    })
}

fn sort_and_filter_tab(
    tab: &mut TabState,
    folders_first: bool,
    natural_sort: bool,
    tag_filter: Option<TagColor>,
) {
    let col = tab.sort_column;
    let dir = tab.sort_direction;

    let cmp_name = |a: &str, b: &str| {
        if natural_sort {
            natural_cmp(a, b)
        } else {
            cmp_ignore_case(a, b)
        }
    };

    {
        let folder_sizes = &tab.folder_sizes;
        let entries = Arc::make_mut(&mut tab.entries);
        entries.sort_unstable_by(|a, b| {
            if folders_first {
                match (a.is_dir(), b.is_dir()) {
                    (true, false) => return std::cmp::Ordering::Less,
                    (false, true) => return std::cmp::Ordering::Greater,
                    _ => {}
                }
            }
            let primary = match col {
                SortColumn::Name => cmp_name(&a.name, &b.name),
                SortColumn::Size => {
                    let sa = if a.is_dir() {
                        folder_sizes.get(&a.path).copied().unwrap_or(0)
                    } else {
                        a.size
                    };
                    let sb = if b.is_dir() {
                        folder_sizes.get(&b.path).copied().unwrap_or(0)
                    } else {
                        b.size
                    };
                    sa.cmp(&sb)
                }
                SortColumn::Modified => a.modified.cmp(&b.modified),
                SortColumn::Type | SortColumn::Extension => {
                    cmp_ignore_case(&a.extension, &b.extension)
                }
            };
            let ordered = match dir {
                SortDirection::Ascending => primary,
                SortDirection::Descending => primary.reverse(),
            };
            if matches!(col, SortColumn::Name) {
                ordered
            } else {
                ordered.then_with(|| cmp_name(&a.name, &b.name))
            }
        });
    }

    filter_tab_only(tab, tag_filter);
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
    use crate::model::{
        EntryKind, FileAttributes, ThemeKind, TransferConflict, ViewMode,
    };
    use egui::Modifiers;

    fn make_test_app() -> VeloApp {
        let config = AppConfig::default();
        let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
        let (tx, _rx) = unbounded();
        let (_ev_tx, rx) = unbounded();
        let (async_ev_tx, async_ev_rx) = unbounded();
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
            preview_cache: Vec::new(),
            tools: PowerToolState::default(),
            modal: None,
            terminal: TerminalDrawerState::default(),
            status_message: None,
            next_id: 1,
            latest_preview_req: 0,
            last_batch_collision_req: 0,
            last_prop_multi_req: 0,
            scan_started: [None, None],
            last_scan_dispatched: [None, None],
            dwm_apply_frames: 3,
            viewport_size_healed: true,
            dual_pane_ratio: 0.5,
            config_dirty_since: None,
            last_viewport_size: None,
            async_ev_tx,
            async_ev_rx,
            kbd_context_menu: None,
            ephemeral_session: true,
            screenshot_path: None,
            screenshot_started_at: Instant::now(),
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
        shared_state(&ctx).lock().unwrap().inline_rename = Some(InlineRenameState::new(
            0,
            PathBuf::from("C:\\test.txt"),
            "test.txt".to_string(),
        ));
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

    #[test]
    fn shift_delete_semantic_cut_clipboard_and_shift_arrow_selection_work() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();
        let entries: Vec<FileEntry> = (0..4)
            .map(|i| FileEntry {
                name: format!("item_{i}.txt"),
                path: PathBuf::from(format!("C:\\item_{i}.txt")),
                kind: EntryKind::File,
                size: 100 * (i as u64 + 1),
                modified: None,
                created: None,
                extension: "txt".to_string(),
                attributes: FileAttributes::ARCHIVE,
                git_status: None,
                tag: None,
            })
            .collect();
        {
            let tab = app.left_pane.current_tab_mut();
            tab.set_entries(entries);
            tab.filtered_indices = vec![0, 1, 2, 3];
            tab.selected.insert(PathBuf::from("C:\\item_0.txt"));
            tab.anchor_index = Some(0);
            tab.cursor_index = Some(0);
            tab.recompute_cached_stats();
        }
        assert_eq!(app.left_pane.current_tab().file_count, 4);
        assert_eq!(app.left_pane.current_tab().selected_bytes, 100);

        // 1. Shift+Delete emitted as egui::Event::Cut + Modifiers::SHIFT (Windows egui-winit behavior)
        let shift_mod = Modifiers {
            shift: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                modifiers: shift_mod,
                events: vec![egui::Event::Cut],
                ..Default::default()
            },
            |ctx| app.handle_global_shortcuts(ctx, &mut actions),
        );
        assert!(
            matches!(
                actions.first(),
                Some(UiAction::RequestDelete { permanent: true, paths }) if paths.len() == 1
            ),
            "Shift+Delete via Event::Cut must trigger permanent delete, got {actions:?}"
        );

        // 2. Ctrl+X emitted as egui::Event::Cut + Modifiers::CTRL -> CutSelected
        let ctrl_mod = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        actions.clear();
        let _ = ctx.run(
            egui::RawInput {
                modifiers: ctrl_mod,
                events: vec![egui::Event::Cut],
                ..Default::default()
            },
            |ctx| app.handle_global_shortcuts(ctx, &mut actions),
        );
        assert!(matches!(actions.first(), Some(UiAction::CutSelected(0))));

        // 3. Ctrl+C / Ctrl+Shift+C / Ctrl+V via semantic Copy/Paste events
        actions.clear();
        let _ = ctx.run(
            egui::RawInput {
                modifiers: ctrl_mod,
                events: vec![egui::Event::Copy],
                ..Default::default()
            },
            |ctx| app.handle_global_shortcuts(ctx, &mut actions),
        );
        assert!(matches!(actions.first(), Some(UiAction::CopySelected(0))));

        actions.clear();
        let _ = ctx.run(
            egui::RawInput {
                modifiers: Modifiers {
                    ctrl: true,
                    command: true,
                    shift: true,
                    ..Default::default()
                },
                events: vec![egui::Event::Copy],
                ..Default::default()
            },
            |ctx| app.handle_global_shortcuts(ctx, &mut actions),
        );
        assert!(matches!(actions.first(), Some(UiAction::CopyPathText(_))));

        actions.clear();
        let _ = ctx.run(
            egui::RawInput {
                modifiers: ctrl_mod,
                events: vec![egui::Event::Paste(String::new())],
                ..Default::default()
            },
            |ctx| app.handle_global_shortcuts(ctx, &mut actions),
        );
        assert!(matches!(actions.first(), Some(UiAction::PasteInto(0))));

        // 4. Shift+ArrowDown twice extends selection across items 0, 1, 2
        for _ in 0..2 {
            let mut nav_actions = Vec::new();
            let _ = ctx.run(
                egui::RawInput {
                    modifiers: shift_mod,
                    events: vec![egui::Event::Key {
                        key: Key::ArrowDown,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: shift_mod,
                    }],
                    ..Default::default()
                },
                |ctx| app.handle_global_shortcuts(ctx, &mut nav_actions),
            );
            app.handle_actions(&ctx, nav_actions);
        }
        assert_eq!(app.left_pane.current_tab().selected.len(), 3);
        assert_eq!(app.left_pane.current_tab().selected_bytes, 600);
        assert_eq!(app.left_pane.current_tab().cursor_index, Some(2));

        // 5. Invert Selection (Ctrl+I) selects only item_3.txt
        app.handle_actions(&ctx, vec![UiAction::InvertSelection(0)]);
        assert_eq!(app.left_pane.current_tab().selected.len(), 1);
        assert!(app
            .left_pane
            .current_tab()
            .selected
            .contains(&PathBuf::from("C:\\item_3.txt")));

        // 6. Type-Ahead text jumps to matching entry
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Text("item_1".to_string())],
                ..Default::default()
            },
            |ctx| {
                let mut dummy = Vec::new();
                app.handle_global_shortcuts(ctx, &mut dummy);
            },
        );
        assert!(app
            .left_pane
            .current_tab()
            .selected
            .contains(&PathBuf::from("C:\\item_1.txt")));
    }

    #[test]
    fn cursor_first_arrow_down_from_none_lands_on_zero_and_tabs_restore_snapshot() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();
        let entries: Vec<FileEntry> = (0..3)
            .map(|i| FileEntry {
                name: format!("file_{i}.txt"),
                path: PathBuf::from(format!("C:\\file_{i}.txt")),
                kind: EntryKind::File,
                size: 50,
                modified: None,
                created: None,
                extension: "txt".to_string(),
                attributes: FileAttributes::ARCHIVE,
                git_status: None,
                tag: None,
            })
            .collect();
        {
            let tab = app.left_pane.current_tab_mut();
            tab.set_entries(entries);
            tab.filtered_indices = vec![0, 1, 2];
            tab.cursor_index = None;
        }
        app.handle_actions(
            &ctx,
            vec![UiAction::MoveCursor {
                pane_id: 0,
                delta: 1,
                shift: false,
                ctrl: false,
            }],
        );
        assert_eq!(app.left_pane.current_tab().cursor_index, Some(0));
        assert!(app
            .left_pane
            .current_tab()
            .selected
            .contains(&PathBuf::from("C:\\file_0.txt")));

        // Closing a Grid tab and reopening restores view_mode + history via ClosedTabSnapshot
        app.handle_actions(&ctx, vec![UiAction::NewTab(0)]);
        {
            let tab = app.left_pane.current_tab_mut();
            tab.view_mode = ViewMode::Grid;
            tab.back_history.push(PathBuf::from("C:\\Windows"));
        }
        let close_idx = app.left_pane.active_tab;
        app.handle_actions(
            &ctx,
            vec![UiAction::CloseTab {
                pane_id: 0,
                tab_idx: close_idx,
            }],
        );
        assert_eq!(app.left_pane.tabs.len(), 1);
        app.handle_actions(&ctx, vec![UiAction::ReopenClosedTab(0)]);
        assert_eq!(app.left_pane.tabs.len(), 2);
        assert_eq!(app.left_pane.current_tab().view_mode, ViewMode::Grid);
        assert_eq!(
            app.left_pane.current_tab().back_history,
            vec![PathBuf::from("C:\\Windows")]
        );
    }

    #[test]
    fn worker_error_clears_loading_by_pane_tab_and_conflicts_queue_safely() {
        let ctx = egui::Context::default();
        let mut app = make_test_app();
        app.handle_actions(&ctx, vec![UiAction::NewTab(0)]);
        let bg_tab_id = app.left_pane.tabs[0].id;
        app.left_pane.tabs[0].loading = true;
        app.left_pane.tabs[1].loading = false;

        app.handle_worker_event(
            &ctx,
            WorkerEvent::scoped_error(Some(0), Some(bg_tab_id), "ScanDir", "Access denied"),
            None,
        );
        assert!(!app.left_pane.tabs[0].loading);
        assert_eq!(
            app.left_pane.tabs[0].error.as_deref(),
            Some("Access denied")
        );

        // Open Settings modal, then receive a TransferConflict -> queued instead of clobbering Settings
        app.modal = Some(ActiveModal::Settings);
        let conflict = TransferConflict {
            conflict_id: 77,
            job_id: 1,
            source_path: PathBuf::from("C:\\a.txt"),
            dest_path: PathBuf::from("C:\\b.txt"),
            source_size: 10,
            dest_size: 20,
            source_modified: None,
            dest_modified: None,
        };
        app.handle_worker_event(&ctx, WorkerEvent::TransferConflict { conflict }, None);
        assert!(matches!(app.modal, Some(ActiveModal::Settings)));
        assert_eq!(shared_state(&ctx).lock().unwrap().pending_conflicts.len(), 1);

        // Closing Settings pops the queued conflict automatically
        app.handle_actions(&ctx, vec![UiAction::CloseModal]);
        assert!(matches!(
            app.modal,
            Some(ActiveModal::TransferConflict { .. })
        ));
    }

    #[test]
    fn path_helpers_normalize_unc_expand_env_and_convert_wsl() {
        assert_eq!(
            strip_win_extended_prefix(Path::new(r"\\?\UNC\nas\media\video")),
            PathBuf::from(r"\\nas\media\video")
        );
        assert_eq!(
            strip_win_extended_prefix(Path::new(r"\\?\C:\Users\Test")),
            PathBuf::from(r"C:\Users\Test")
        );
        assert_eq!(
            windows_to_wsl_path(Path::new(r"C:\Users\Test\file.rs")),
            "/mnt/c/Users/Test/file.rs"
        );
        assert_eq!(
            windows_to_wsl_path(Path::new(r"\\wsl.localhost\Ubuntu\home\me")),
            "/home/me"
        );
        if let Ok(home) = std::env::var("USERPROFILE") {
            assert_eq!(expand_address_input("~"), PathBuf::from(&home));
            assert_eq!(expand_address_input("%USERPROFILE%"), PathBuf::from(&home));
        }
    }
}
