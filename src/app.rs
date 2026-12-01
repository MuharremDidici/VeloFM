use crate::fs_core::{spawn_worker_runtime, WorkerHandle};
use crate::model::{
    load_config, tr, ActiveTool, AppConfig, CliOptions, DriveInfo, PreviewData, TransferJob,
    UndoAction, WorkerEvent, WorkerRequest,
};
use crate::ui::theme::{apply_theme, ThemePalette};
use crate::ui::{
    command_palette, modals, pane, power_panels, preview_panel, sidebar, status_bar,
    terminal_drawer, toolbar, ActiveModal, PaneState, PowerToolState, TerminalDrawerState,
    UiAction, UiContextSnapshot,
};
use egui::{FontData, FontDefinitions, FontFamily, ViewportCommand};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
    // Automated screenshot QA state
    screenshot_path: Option<PathBuf>,
    screenshot_frames_left: u8,
    screenshot_requested: bool,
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

        let start_dir = cli
            .dir
            .filter(|p| p.exists())
            .or_else(|| dirs::home_dir())
            .unwrap_or_else(|| PathBuf::from("C:\\"));

        let left_pane = PaneState::new(0, start_dir.clone(), config.default_view_mode);
        let right_pane = PaneState::new(1, start_dir.clone(), config.default_view_mode);

        let mut tools = PowerToolState::default();
        let mut modal = None;
        if let Some(tool) = cli.open_tool {
            match tool {
                ActiveTool::Settings => modal = Some(ActiveModal::Settings),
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
            screenshot_path: cli.screenshot,
            screenshot_frames_left: 12,
            screenshot_requested: false,
        }
    }

    fn drain_worker_events(&mut self) {
        while let Ok(ev) = self.workers.rx.try_recv() {
            match ev {
                WorkerEvent::DrivesLoaded {
                    drives,
                    known_folders,
                } => {
                    self.drives = drives;
                    self.known_folders = known_folders;
                }
                WorkerEvent::DirLoaded {
                    pane_id,
                    tab_id,
                    path,
                    entries,
                    git_branch,
                } => {
                    let pane = if pane_id == 0 {
                        &mut self.left_pane
                    } else {
                        &mut self.right_pane
                    };
                    if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.path = path;
                        tab.filtered_indices = (0..entries.len()).collect();
                        tab.entries = entries;
                        tab.git_branch = git_branch;
                        tab.loading = false;
                        tab.error = None;
                    }
                }
                WorkerEvent::PreviewLoaded { data, .. } => {
                    self.preview = Some(data);
                }
                WorkerEvent::TransferConflict { conflict } => {
                    self.modal = Some(ActiveModal::TransferConflict {
                        conflict,
                        apply_to_all: false,
                    });
                }
                WorkerEvent::Error { context, message } => {
                    self.status_message = Some(format!("{context}: {message}"));
                }
                _ => {}
            }
        }
    }

    fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::SetTheme(theme) => {
                    self.config.theme = theme;
                    self.palette = apply_theme(ctx, self.config.theme, self.config.density);
                }
                UiAction::SetDensity(density) => {
                    self.config.density = density;
                    self.palette = apply_theme(ctx, self.config.theme, self.config.density);
                }
                UiAction::SetLanguage(lang) => {
                    self.config.language = lang;
                }
                UiAction::ToggleDualPane => {
                    self.config.dual_pane = !self.config.dual_pane;
                }
                UiAction::TogglePreview => {
                    self.config.show_preview = !self.config.show_preview;
                }
                UiAction::OpenTool(tool) => {
                    self.tools.active_tool = Some(tool);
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
                UiAction::ToggleTerminal => {
                    self.terminal.open = !self.terminal.open;
                }
                _ => {}
            }
        }
    }

    fn handle_screenshot_qa(&mut self, ctx: &egui::Context) {
        let Some(output_path) = self.screenshot_path.clone() else {
            return;
        };

        // Check if screenshot arrived in this frame's raw events.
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
        self.drain_worker_events();
        self.handle_screenshot_qa(ctx);

        let mut actions = Vec::new();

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

        egui::TopBottomPanel::bottom("velofm_status_bar").show(ctx, |ui| {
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
            let cwd = if self.active_pane == 0 {
                self.left_pane.current_tab().path.clone()
            } else {
                self.right_pane.current_tab().path.clone()
            };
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

        egui::SidePanel::left("velofm_sidebar")
            .resizable(true)
            .default_width(210.0)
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

        if self.config.show_preview {
            egui::SidePanel::right("velofm_preview")
                .resizable(true)
                .default_width(320.0)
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
            if let Some(msg) = &self.status_message {
                ui.label(msg);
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
}

/// Loads Windows system fonts (`segoeui.ttf`, `consola.ttf`, `seguisym.ttf`) for full Turkish & symbol coverage.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoeui".to_owned());
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "consola".to_owned());
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts
            .font_data
            .insert("seguisym".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.push("seguisym".to_owned());
        }
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.push("seguisym".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn save_screenshot_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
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
