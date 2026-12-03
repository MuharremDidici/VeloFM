use crate::model::{
    load_config, tr, tr_fmt, CliOptions, Language, UpdateCheckOutcome, UpdateReleaseInfo,
};
use crate::platform::default_handler::{
    default_install_dir, detect_installed_version, execute_setup_install, execute_uninstall,
    query_status, SetupInstallPlan,
};
use crate::platform::updater::{check_for_update, download_and_stage_update, CURRENT_VERSION};
use crate::platform::windows_api;
use crate::ui::icons::{
    paint_folder_icon, paint_settings_icon, paint_trash_icon, paint_update_icon,
};
use crate::ui::theme::{apply_theme_with_style, install_system_fonts, ThemePalette};
use crate::ui::widgets::{
    full_width_card, modal_footer_bar, modern_button, modern_button_small, modern_text_edit,
    toggle_switch_only, ButtonVariant,
};
use crossbeam_channel::{unbounded, Receiver};
use egui::{
    Align, Color32, CornerRadius, IconData, Id, Margin, Pos2, RichText, ScrollArea, Stroke, Vec2,
    ViewportBuilder, ViewportCommand,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardMode {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardStep {
    Welcome,
    Options,
    Progress,
    Finish,
}

impl WizardStep {
    fn index(self) -> usize {
        match self {
            Self::Welcome => 0,
            Self::Options => 1,
            Self::Progress => 2,
            Self::Finish => 3,
        }
    }
}

#[derive(Debug, Clone)]
enum OnlineVersionStatus {
    Checking,
    UpToDate(String),
    NewerAvailable(UpdateReleaseInfo),
    Downloading { pct: f32 },
    ReadyToUse { version: String, exe_path: PathBuf },
    Error(String),
}

enum WizardWorkerMsg {
    OnlineCheckDone(Result<UpdateCheckOutcome, String>),
    DownloadProgress(f32),
    DownloadDone(Result<(String, PathBuf), String>),
    InstallProgress(f32, String),
    InstallDone(Result<PathBuf, String>),
    UninstallDone(Result<(), String>),
}

pub struct SetupWizardApp {
    mode: WizardMode,
    step: WizardStep,
    lang: Language,
    is_dark: bool,
    palette: ThemePalette,
    dwm_frames: u8,
    plan: SetupInstallPlan,
    install_dir_input: String,
    installed_version: Option<String>,
    online_status: OnlineVersionStatus,
    consent_accepted: bool,
    remove_user_config_on_uninstall: bool,
    launch_after_finish: bool,
    progress: f32,
    logs: Vec<String>,
    worker_error: Option<String>,
    finished_exe: Option<PathBuf>,
    rx: Option<Receiver<WizardWorkerMsg>>,
    cancel_dl: Arc<AtomicBool>,
    screenshot_path: Option<PathBuf>,
    screenshot_frames_left: u8,
    screenshot_requested: bool,
}

impl SetupWizardApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: CliOptions, mode: WizardMode) -> Self {
        install_system_fonts(&cc.egui_ctx);
        let cfg = load_config();
        let lang = cli.lang.unwrap_or(cfg.language);
        let theme = cli.theme.unwrap_or(cfg.theme);
        let style = cli.style.unwrap_or(cfg.ui_style);
        let is_dark = theme.is_dark();
        let palette = apply_theme_with_style(
            &cc.egui_ctx,
            theme,
            style,
            cfg.density,
            cfg.custom_accent,
            cfg.font_scale,
        );

        let mut plan = SetupInstallPlan {
            lang,
            enable_auto_update: cfg.auto_check_updates,
            ..SetupInstallPlan::default()
        };
        let status = query_status();
        if let Some(parent) = status.installed_exe.parent() {
            if status.is_installed_binary_present {
                plan.install_dir = parent.to_path_buf();
            }
        }
        if status.is_default_explorer {
            plan.set_default_explorer = true;
        }
        let install_dir_input = plan.install_dir.display().to_string();
        let installed_version = detect_installed_version(&plan.install_dir);

        let initial_step = match cli.setup_step {
            Some(2) => WizardStep::Options,
            Some(3) => WizardStep::Progress,
            Some(4) => WizardStep::Finish,
            _ => WizardStep::Welcome,
        };

        let is_qa = cli.screenshot.is_some();
        let mut app = Self {
            mode,
            step: initial_step,
            lang,
            is_dark,
            palette,
            dwm_frames: 0,
            plan,
            install_dir_input,
            installed_version,
            online_status: if is_qa {
                OnlineVersionStatus::UpToDate(CURRENT_VERSION.to_string())
            } else {
                OnlineVersionStatus::Checking
            },
            consent_accepted: false,
            remove_user_config_on_uninstall: false,
            launch_after_finish: true,
            progress: 0.0,
            logs: Vec::new(),
            worker_error: None,
            finished_exe: None,
            rx: None,
            cancel_dl: Arc::new(AtomicBool::new(false)),
            screenshot_path: cli.screenshot,
            screenshot_frames_left: 8,
            screenshot_requested: false,
        };

        if mode == WizardMode::Install && !is_qa {
            app.spawn_online_version_check(cc.egui_ctx.clone());
        }
        app
    }

    pub fn new_for_tests(mode: WizardMode, lang: Language) -> Self {
        let cfg = load_config();
        let is_dark = cfg.theme.is_dark();
        let palette = ThemePalette::from_theme_with_options(cfg.theme, cfg.ui_style, None);
        let plan = SetupInstallPlan {
            lang,
            ..SetupInstallPlan::default()
        };
        let install_dir_input = plan.install_dir.display().to_string();
        Self {
            mode,
            step: WizardStep::Welcome,
            lang,
            is_dark,
            palette,
            dwm_frames: 3,
            plan,
            install_dir_input,
            installed_version: None,
            online_status: OnlineVersionStatus::UpToDate(CURRENT_VERSION.to_string()),
            consent_accepted: false,
            remove_user_config_on_uninstall: false,
            launch_after_finish: true,
            progress: 0.0,
            logs: Vec::new(),
            worker_error: None,
            finished_exe: None,
            rx: None,
            cancel_dl: Arc::new(AtomicBool::new(false)),
            screenshot_path: None,
            screenshot_frames_left: 0,
            screenshot_requested: false,
        }
    }

    fn apply_dwm(&self) {
        let p = self.palette;
        windows_api::apply_window_chrome(
            0,
            self.is_dark,
            [p.bg_secondary.r(), p.bg_secondary.g(), p.bg_secondary.b()],
            [p.text_primary.r(), p.text_primary.g(), p.text_primary.b()],
            [p.border.r(), p.border.g(), p.border.b()],
        );
    }

    fn spawn_online_version_check(&mut self, ctx: egui::Context) {
        self.online_status = OnlineVersionStatus::Checking;
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = check_for_update(false);
            let _ = tx.send(WizardWorkerMsg::OnlineCheckDone(res));
            ctx.request_repaint();
        });
    }

    fn spawn_online_download(&mut self, ctx: egui::Context, rel: UpdateReleaseInfo) {
        self.online_status = OnlineVersionStatus::Downloading { pct: 0.0 };
        self.cancel_dl = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.cancel_dl);
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx.clone();
            let res = download_and_stage_update(
                &rel,
                &cancel,
                |done, total| {
                    let pct = total
                        .filter(|&t| t > 0)
                        .map(|t| (done as f32 / t as f32).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let _ = tx_prog.send(WizardWorkerMsg::DownloadProgress(pct));
                    ctx_prog.request_repaint();
                },
                || {},
            );
            match res {
                Ok(staged) => {
                    let _ = tx.send(WizardWorkerMsg::DownloadDone(Ok((
                        staged.release.version,
                        staged.staged_exe,
                    ))));
                }
                Err(e) => {
                    let _ = tx.send(WizardWorkerMsg::DownloadDone(Err(e)));
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_install(&mut self, ctx: egui::Context) {
        self.plan.install_dir = PathBuf::from(self.install_dir_input.trim());
        self.plan.lang = self.lang;
        self.step = WizardStep::Progress;
        self.progress = 0.02;
        self.logs.clear();
        self.worker_error = None;

        let plan = self.plan.clone();
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx.clone();
            let res = execute_setup_install(&plan, |p, msg| {
                let _ = tx_prog.send(WizardWorkerMsg::InstallProgress(p, msg));
                ctx_prog.request_repaint();
            });
            let _ = tx.send(WizardWorkerMsg::InstallDone(res));
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: egui::Context) {
        let install_dir = PathBuf::from(self.install_dir_input.trim());
        let remove_cfg = self.remove_user_config_on_uninstall;
        let lang = self.lang;
        self.step = WizardStep::Progress;
        self.progress = 0.05;
        self.logs.clear();
        self.worker_error = None;

        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let ctx_prog = ctx.clone();
            let res = execute_uninstall(&install_dir, remove_cfg, lang, |p, msg| {
                let _ = tx_prog.send(WizardWorkerMsg::InstallProgress(p, msg));
                ctx_prog.request_repaint();
            });
            let _ = tx.send(WizardWorkerMsg::UninstallDone(res));
            ctx.request_repaint();
        });
    }

    fn poll_worker(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        let mut clear_rx = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                WizardWorkerMsg::OnlineCheckDone(res) => {
                    clear_rx = true;
                    self.online_status = match res {
                        Ok(UpdateCheckOutcome::UpToDate { latest_version, .. }) => {
                            OnlineVersionStatus::UpToDate(latest_version)
                        }
                        Ok(UpdateCheckOutcome::UpdateAvailable(rel)) => {
                            OnlineVersionStatus::NewerAvailable(rel)
                        }
                        Err(e) => OnlineVersionStatus::Error(e),
                    };
                }
                WizardWorkerMsg::DownloadProgress(pct) => {
                    self.online_status = OnlineVersionStatus::Downloading { pct };
                }
                WizardWorkerMsg::DownloadDone(res) => {
                    clear_rx = true;
                    match res {
                        Ok((ver, path)) => {
                            self.plan.source_exe = path.clone();
                            self.plan.version = ver.clone();
                            self.online_status = OnlineVersionStatus::ReadyToUse {
                                version: ver,
                                exe_path: path,
                            };
                        }
                        Err(e) => {
                            self.online_status = OnlineVersionStatus::Error(e);
                        }
                    }
                }
                WizardWorkerMsg::InstallProgress(p, line) => {
                    self.progress = p.clamp(0.0, 1.0);
                    self.logs.push(line);
                }
                WizardWorkerMsg::InstallDone(res) => {
                    clear_rx = true;
                    match res {
                        Ok(exe) => {
                            self.progress = 1.0;
                            self.finished_exe = Some(exe);
                            self.installed_version = Some(self.plan.version.clone());
                            self.step = WizardStep::Finish;
                        }
                        Err(e) => {
                            self.worker_error = Some(e);
                        }
                    }
                }
                WizardWorkerMsg::UninstallDone(res) => {
                    clear_rx = true;
                    match res {
                        Ok(()) => {
                            self.progress = 1.0;
                            self.step = WizardStep::Finish;
                        }
                        Err(e) => {
                            self.worker_error = Some(e);
                        }
                    }
                }
            }
        }
        if clear_rx {
            self.rx = None;
        }
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        self.poll_worker();
        let p = self.palette;
        let lang = self.lang;

        egui::TopBottomPanel::bottom("velofm_setup_footer")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                self.render_footer(ctx, ui);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg_primary).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                // Hero Top Banner
                egui::Frame::new()
                    .fill(p.bg_secondary)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (badge_r, _) =
                                ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::hover());
                            ui.painter().rect_filled(
                                badge_r,
                                CornerRadius::same(10),
                                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 32),
                            );
                            ui.painter().rect_stroke(
                                badge_r,
                                CornerRadius::same(10),
                                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 90)),
                                egui::StrokeKind::Inside,
                            );
                            match self.mode {
                                WizardMode::Install => {
                                    if let Some(tex) = crate::ui::widgets::brand_icon_texture(ctx) {
                                        ui.painter().image(
                                            tex.id(),
                                            badge_r.expand(2.0),
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::Pos2::new(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        let ir = badge_r.shrink(8.0);
                                        paint_folder_icon(ui.painter(), ir, p.accent, p.border);
                                    }
                                }
                                WizardMode::Uninstall => {
                                    let ir = badge_r.shrink(8.0);
                                    paint_trash_icon(ui.painter(), ir, p.error);
                                }
                            }
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                let title_key = if self.mode == WizardMode::Install {
                                    "setup.title"
                                } else {
                                    "setup.uninstall_title"
                                };
                                let sub_key = if self.mode == WizardMode::Install {
                                    "setup.subtitle"
                                } else {
                                    "setup.uninstall_subtitle"
                                };
                                ui.label(
                                    RichText::new(tr(lang, title_key))
                                        .size(16.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(tr(lang, sub_key))
                                        .small()
                                        .color(p.text_secondary),
                                );
                            });

                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                let lang_lbl = match self.lang {
                                    Language::Tr => "TR / EN",
                                    Language::En => "EN / TR",
                                };
                                if modern_button_small(ui, lang_lbl, ButtonVariant::Secondary, true, &p)
                                    .clicked()
                                {
                                    self.lang = match self.lang {
                                        Language::Tr => Language::En,
                                        Language::En => Language::Tr,
                                    };
                                    self.plan.lang = self.lang;
                                }
                            });
                        });

                        if self.mode == WizardMode::Install {
                            ui.add_space(12.0);
                            let steps = [
                                (WizardStep::Welcome, tr(lang, "setup.step.welcome")),
                                (WizardStep::Options, tr(lang, "setup.step.options")),
                                (WizardStep::Progress, tr(lang, "setup.step.progress")),
                                (WizardStep::Finish, tr(lang, "setup.step.finish")),
                            ];
                            let cur_idx = self.step.index();
                            ui.columns(4, |cols| {
                                for (idx, (_st, label)) in steps.into_iter().enumerate() {
                                    let col_ui = &mut cols[idx];
                                    let active = idx == cur_idx;
                                    let done = idx < cur_idx;
                                    let fill = if active {
                                        Color32::from_rgba_unmultiplied(
                                            p.accent.r(),
                                            p.accent.g(),
                                            p.accent.b(),
                                            30,
                                        )
                                    } else if done {
                                        Color32::from_rgba_unmultiplied(
                                            p.success.r(),
                                            p.success.g(),
                                            p.success.b(),
                                            24,
                                        )
                                    } else {
                                        p.bg_elevated
                                    };
                                    let border_col = if active {
                                        p.accent
                                    } else if done {
                                        p.success
                                    } else {
                                        p.border
                                    };
                                    let txt_col = if active {
                                        p.accent
                                    } else if done {
                                        p.success
                                    } else {
                                        p.text_secondary
                                    };
                                    egui::Frame::new()
                                        .fill(fill)
                                        .stroke(Stroke::new(1.0_f32, border_col))
                                        .corner_radius(CornerRadius::same(p.pill_radius()))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(col_ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.with_layout(
                                                egui::Layout::top_down(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(label)
                                                            .small()
                                                            .strong()
                                                            .color(txt_col),
                                                    );
                                                },
                                            );
                                        });
                                }
                            });
                        }
                    });

                let hdr_sep_y = ui.cursor().top();
                ui.painter().line_segment(
                    [
                        Pos2::new(ui.max_rect().left(), hdr_sep_y),
                        Pos2::new(ui.max_rect().right(), hdr_sep_y),
                    ],
                    Stroke::new(1.0_f32, p.border_subtle),
                );

                let body_scroll_h = (ui.available_height() - 24.0).max(160.0);

                egui::Frame::new()
                    .inner_margin(Margin::symmetric(20, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("velofm_setup_body_scroll")
                            .max_height(body_scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.mode {
                                    WizardMode::Install => self.render_install_body(ctx, ui),
                                    WizardMode::Uninstall => self.render_uninstall_body(ctx, ui),
                                }
                            });
                    });
            });
    }

    fn render_install_body(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        let lang = self.lang;

        match self.step {
            WizardStep::Welcome => {
                // 3 Version Status Cards
                ui.columns(3, |cols| {
                    render_version_tile(
                        &mut cols[0],
                        tr(lang, "setup.package_version"),
                        &format!("v{}", self.plan.version),
                        tr(lang, "update.sha256_available"),
                        p.accent,
                        &p,
                    );
                    let (inst_val, inst_sub, inst_col) = match &self.installed_version {
                        Some(v) if v == &self.plan.version => (
                            format!("v{v}"),
                            tr(lang, "setup.up_to_date").to_string(),
                            p.success,
                        ),
                        Some(v) => (
                            format!("v{v}"),
                            tr(lang, "setup.upgrade_available").to_string(),
                            p.warning,
                        ),
                        None => (
                            "—".to_string(),
                            tr(lang, "setup.not_installed").to_string(),
                            p.text_muted,
                        ),
                    };
                    render_version_tile(
                        &mut cols[1],
                        tr(lang, "setup.installed_version"),
                        &inst_val,
                        &inst_sub,
                        inst_col,
                        &p,
                    );
                    let (gh_val, gh_sub, gh_col) = match &self.online_status {
                        OnlineVersionStatus::Checking => (
                            "...".to_string(),
                            tr(lang, "setup.checking_online").to_string(),
                            p.accent,
                        ),
                        OnlineVersionStatus::UpToDate(v) => (
                            format!("v{v}"),
                            tr(lang, "setup.up_to_date").to_string(),
                            p.success,
                        ),
                        OnlineVersionStatus::NewerAvailable(rel) => (
                            format!("v{}", rel.version),
                            tr(lang, "setup.upgrade_available").to_string(),
                            p.warning,
                        ),
                        OnlineVersionStatus::Downloading { pct } => (
                            format!("{:.0}%", pct * 100.0),
                            tr(lang, "setup.downloading_online").to_string(),
                            p.accent,
                        ),
                        OnlineVersionStatus::ReadyToUse { version, .. } => (
                            format!("v{version}"),
                            tr(lang, "update.sha256_verified").to_string(),
                            p.success,
                        ),
                        OnlineVersionStatus::Error(err) => (
                            "!".to_string(),
                            err.chars().take(48).collect::<String>(),
                            p.error,
                        ),
                    };
                    render_version_tile(
                        &mut cols[2],
                        tr(lang, "setup.latest_version"),
                        &gh_val,
                        &gh_sub,
                        gh_col,
                        &p,
                    );
                });

                ui.add_space(12.0);

                // Online Update Check / Download Box
                full_width_card(ui, Some(tr(lang, "update.modal_title")), &p, |ui| {
                    let mut trigger_check = false;
                    let mut trigger_dl: Option<UpdateReleaseInfo> = None;

                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                        paint_update_icon(ui.painter(), ir, p.accent);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr_fmt(
                                lang,
                                "update.pill_check_tooltip",
                                &[("version", &self.plan.version)],
                            ))
                            .color(p.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let busy = matches!(
                                self.online_status,
                                OnlineVersionStatus::Checking
                                    | OnlineVersionStatus::Downloading { .. }
                            );
                            if modern_button_small(
                                ui,
                                tr(lang, "setup.check_online_btn"),
                                ButtonVariant::Secondary,
                                !busy,
                                &p,
                            )
                            .clicked()
                            {
                                trigger_check = true;
                            }
                        });
                    });

                    match &self.online_status {
                        OnlineVersionStatus::NewerAvailable(rel) => {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(tr_fmt(
                                    lang,
                                    "setup.newer_banner",
                                    &[("version", &rel.version)],
                                ))
                                .color(p.warning),
                            );
                            ui.add_space(6.0);
                            if modern_button(
                                ui,
                                &tr_fmt(
                                    lang,
                                    "setup.download_newer_btn",
                                    &[("version", &rel.version)],
                                ),
                                ButtonVariant::Primary,
                                true,
                                &p,
                            )
                            .clicked()
                            {
                                trigger_dl = Some(rel.clone());
                            }
                        }
                        OnlineVersionStatus::Downloading { pct } => {
                            ui.add_space(8.0);
                            ui.add(egui::ProgressBar::new(*pct).show_percentage());
                        }
                        OnlineVersionStatus::ReadyToUse { version, exe_path } => {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "v{version} ({}) — {}",
                                    tr(lang, "update.sha256_verified"),
                                    exe_path.display()
                                ))
                                .small()
                                .strong()
                                .color(p.success),
                            );
                        }
                        OnlineVersionStatus::Error(err) => {
                            ui.add_space(6.0);
                            ui.label(RichText::new(err).small().color(p.error));
                        }
                        _ => {}
                    }

                    if trigger_check {
                        self.spawn_online_version_check(ctx.clone());
                    }
                    if let Some(rel) = trigger_dl {
                        self.spawn_online_download(ctx.clone(), rel);
                    }
                });

                ui.add_space(12.0);
                full_width_card(ui, Some(tr(lang, "setup.install_dir")), &p, |ui| {
                    let preview_exe = PathBuf::from(self.install_dir_input.trim()).join("velofm.exe");
                    ui.label(
                        RichText::new(preview_exe.display().to_string())
                            .monospace()
                            .color(p.text_primary),
                    );
                });
            }
            WizardStep::Options => {
                // Install folder selector
                full_width_card(ui, Some(tr(lang, "setup.install_dir")), &p, |ui| {
                    let btn_w = 104.0;
                    let edit_w = (ui.available_width() - btn_w - 10.0).max(200.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        modern_text_edit(
                            ui,
                            &mut self.install_dir_input,
                            &default_install_dir().display().to_string(),
                            edit_w,
                            false,
                            &p,
                        );
                        if modern_button_small(
                            ui,
                            tr(lang, "setup.reset_dir"),
                            ButtonVariant::Secondary,
                            true,
                            &p,
                        )
                        .clicked()
                        {
                            self.install_dir_input = default_install_dir().display().to_string();
                        }
                    });
                });

                ui.add_space(8.0);

                // Explicit Consent Toggles
                full_width_card(ui, Some(tr(lang, "setup.consents_title")), &p, |ui| {
                    consent_row(
                        ui,
                        Id::new("setup_opt_uninstall_reg"),
                        tr(lang, "setup.opt_uninstall_reg"),
                        Some(tr(lang, "setup.opt_uninstall_reg_desc")),
                        &mut self.plan.register_uninstall_entry,
                        &p,
                    );
                    consent_row(
                        ui,
                        Id::new("setup_opt_start_menu"),
                        tr(lang, "setup.opt_start_menu"),
                        None,
                        &mut self.plan.create_start_menu,
                        &p,
                    );
                    consent_row(
                        ui,
                        Id::new("setup_opt_desktop"),
                        tr(lang, "setup.opt_desktop"),
                        None,
                        &mut self.plan.create_desktop_shortcut,
                        &p,
                    );
                    consent_row(
                        ui,
                        Id::new("setup_opt_ctx_menu"),
                        tr(lang, "setup.opt_context_menu"),
                        None,
                        &mut self.plan.install_context_menu,
                        &p,
                    );
                    consent_row(
                        ui,
                        Id::new("setup_opt_default_explorer"),
                        tr(lang, "setup.opt_default_explorer"),
                        Some(tr(lang, "setup.opt_default_explorer_desc")),
                        &mut self.plan.set_default_explorer,
                        &p,
                    );
                    consent_row(
                        ui,
                        Id::new("setup_opt_auto_update"),
                        tr(lang, "setup.opt_auto_update"),
                        None,
                        &mut self.plan.enable_auto_update,
                        &p,
                    );
                });

                ui.add_space(8.0);

                // Dynamic Consent Confirmation Summary
                full_width_card(ui, Some(tr(lang, "setup.summary_title")), &p, |ui| {
                    let target = PathBuf::from(self.install_dir_input.trim()).join("velofm.exe");
                    ui.label(
                        RichText::new(format!("• {} (v{})", target.display(), self.plan.version))
                            .small()
                            .monospace()
                            .color(p.text_secondary),
                    );
                    let mut flags = Vec::new();
                    if self.plan.register_uninstall_entry {
                        flags.push(tr(lang, "setup.flag.registry"));
                    }
                    if self.plan.create_start_menu {
                        flags.push(tr(lang, "setup.flag.start_menu"));
                    }
                    if self.plan.create_desktop_shortcut {
                        flags.push(tr(lang, "setup.flag.desktop"));
                    }
                    if self.plan.install_context_menu {
                        flags.push(tr(lang, "setup.flag.context_menu"));
                    }
                    if self.plan.set_default_explorer {
                        flags.push(tr(lang, "setup.flag.default_explorer"));
                    }
                    if !flags.is_empty() {
                        ui.label(
                            RichText::new(format!("• {}", flags.join(" • ")))
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.push_id("setup_consent_confirm_sw", |ui| {
                            toggle_switch_only(ui, &mut self.consent_accepted, &p);
                        });
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr(lang, "setup.consent_confirm"))
                                    .strong()
                                    .color(if self.consent_accepted {
                                        p.success
                                    } else {
                                        p.text_primary
                                    }),
                            )
                            .wrap(),
                        );
                    });
                    if !self.consent_accepted {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(tr(lang, "setup.consent_required"))
                                .small()
                                .color(p.warning),
                        );
                    }
                });
            }
            WizardStep::Progress => {
                full_width_card(ui, Some(tr(lang, "setup.installing")), &p, |ui| {
                    ui.add(egui::ProgressBar::new(self.progress).show_percentage());
                    ui.add_space(10.0);
                    for line in &self.logs {
                        ui.label(
                            RichText::new(format!("✓ {line}"))
                                .small()
                                .monospace()
                                .color(p.text_secondary),
                        );
                    }
                    if let Some(err) = &self.worker_error {
                        ui.add_space(8.0);
                        ui.label(RichText::new(err).color(p.error));
                    }
                });
            }
            WizardStep::Finish => {
                let exe_str = self
                    .finished_exe
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| {
                        PathBuf::from(self.install_dir_input.trim())
                            .join("velofm.exe")
                            .display()
                            .to_string()
                    });
                full_width_card(
                    ui,
                    Some(&tr_fmt(
                        lang,
                        "setup.complete_title",
                        &[("version", &self.plan.version)],
                    )),
                    &p,
                    |ui| {
                        ui.label(
                            RichText::new(tr_fmt(
                                lang,
                                "setup.complete_desc",
                                &[("path", &exe_str)],
                            ))
                            .monospace()
                            .color(p.text_secondary),
                        );
                        ui.add_space(10.0);
                        for line in &self.logs {
                            ui.label(
                                RichText::new(format!("✓ {line}"))
                                    .small()
                                    .color(p.success),
                            );
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.push_id("setup_launch_after_sw", |ui| {
                                toggle_switch_only(ui, &mut self.launch_after_finish, &p);
                            });
                            ui.add_space(6.0);
                            ui.label(RichText::new(tr(lang, "setup.launch_after")).strong());
                        });
                    },
                );
            }
        }
    }

    fn render_uninstall_body(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        let lang = self.lang;
        match self.step {
            WizardStep::Welcome | WizardStep::Options => {
                full_width_card(ui, Some(tr(lang, "setup.uninstall_title")), &p, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "setup.uninstall_subtitle")).color(p.text_secondary),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("• {}", self.install_dir_input))
                            .small()
                            .monospace()
                            .color(p.text_muted),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.push_id("uninstall_rm_cfg", |ui| {
                            toggle_switch_only(
                                ui,
                                &mut self.remove_user_config_on_uninstall,
                                &p,
                            );
                        });
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(tr(lang, "setup.uninstall_remove_cfg")).wrap());
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.push_id("uninstall_confirm_sw", |ui| {
                            toggle_switch_only(ui, &mut self.consent_accepted, &p);
                        });
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr(lang, "setup.uninstall_confirm"))
                                    .strong()
                                    .color(if self.consent_accepted {
                                        p.error
                                    } else {
                                        p.text_primary
                                    }),
                            )
                            .wrap(),
                        );
                    });
                });
            }
            WizardStep::Progress => {
                full_width_card(ui, Some(tr(lang, "setup.uninstall_title")), &p, |ui| {
                    ui.add(egui::ProgressBar::new(self.progress).show_percentage());
                    ui.add_space(8.0);
                    for line in &self.logs {
                        ui.label(RichText::new(format!("✓ {line}")).small().color(p.text_secondary));
                    }
                    if let Some(err) = &self.worker_error {
                        ui.label(RichText::new(err).color(p.error));
                    }
                });
            }
            WizardStep::Finish => {
                full_width_card(ui, Some(tr(lang, "setup.uninstall_done")), &p, |ui| {
                    for line in &self.logs {
                        ui.label(RichText::new(format!("✓ {line}")).small().color(p.success));
                    }
                });
            }
        }
    }

    fn render_footer(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        let lang = self.lang;
        let mode = self.mode;
        let step = self.step;
        let consent = self.consent_accepted;
        let dir_valid = !self.install_dir_input.trim().is_empty();
        let has_err = self.worker_error.is_some();

        let mut act_back = false;
        let mut act_next = false;
        let mut act_install = false;
        let mut act_uninstall = false;
        let mut act_finish = false;
        let mut act_close = false;

        modal_footer_bar(
            ui,
            &p,
            |ui| {
                if mode == WizardMode::Install && step == WizardStep::Options {
                    if modern_button(ui, tr(lang, "setup.back"), ButtonVariant::Secondary, true, &p)
                        .clicked()
                    {
                        act_back = true;
                    }
                } else {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    paint_settings_icon(ui.painter(), ir, p.text_muted);
                    ui.label(
                        RichText::new(format!("VeloFM v{}", CURRENT_VERSION))
                            .small()
                            .color(p.text_muted),
                    );
                }
            },
            |ui| match mode {
                WizardMode::Install => match step {
                    WizardStep::Welcome => {
                        if modern_button(ui, tr(lang, "setup.next"), ButtonVariant::Primary, true, &p)
                            .clicked()
                        {
                            act_next = true;
                        }
                        if modern_button(ui, tr(lang, "modal.cancel"), ButtonVariant::Ghost, true, &p)
                            .clicked()
                        {
                            act_close = true;
                        }
                    }
                    WizardStep::Options => {
                        let ready = consent && dir_valid;
                        if modern_button(
                            ui,
                            tr(lang, "setup.install_now"),
                            ButtonVariant::Primary,
                            ready,
                            &p,
                        )
                        .clicked()
                        {
                            act_install = true;
                        }
                        if modern_button(ui, tr(lang, "modal.cancel"), ButtonVariant::Ghost, true, &p)
                            .clicked()
                        {
                            act_close = true;
                        }
                    }
                    WizardStep::Progress => {
                        if has_err
                            && modern_button(
                                ui,
                                tr(lang, "modal.close"),
                                ButtonVariant::Secondary,
                                true,
                                &p,
                            )
                            .clicked()
                        {
                            act_close = true;
                        }
                    }
                    WizardStep::Finish => {
                        if modern_button(
                            ui,
                            tr(lang, "setup.finish"),
                            ButtonVariant::Primary,
                            true,
                            &p,
                        )
                        .clicked()
                        {
                            act_finish = true;
                        }
                    }
                },
                WizardMode::Uninstall => match step {
                    WizardStep::Welcome | WizardStep::Options => {
                        if modern_button(
                            ui,
                            tr(lang, "setup.uninstall_btn"),
                            ButtonVariant::Danger,
                            consent && dir_valid,
                            &p,
                        )
                        .clicked()
                        {
                            act_uninstall = true;
                        }
                        if modern_button(ui, tr(lang, "modal.cancel"), ButtonVariant::Ghost, true, &p)
                            .clicked()
                        {
                            act_close = true;
                        }
                    }
                    WizardStep::Progress => {
                        if self.worker_error.is_some()
                            && modern_button(ui, tr(lang, "action.close"), ButtonVariant::Secondary, true, &p)
                                .clicked()
                        {
                            act_close = true;
                        }
                    }
                    WizardStep::Finish => {
                        if modern_button(
                            ui,
                            tr(lang, "setup.finish"),
                            ButtonVariant::Primary,
                            true,
                            &p,
                        )
                        .clicked()
                        {
                            act_close = true;
                        }
                    }
                },
            },
        );

        if act_back {
            self.step = WizardStep::Welcome;
        }
        if act_next {
            self.step = WizardStep::Options;
        }
        if act_install {
            self.start_install(ctx.clone());
        }
        if act_uninstall {
            self.start_uninstall(ctx.clone());
        }
        if act_finish {
            if self.launch_after_finish {
                let exe = self
                    .finished_exe
                    .clone()
                    .unwrap_or_else(|| PathBuf::from(self.install_dir_input.trim()).join("velofm.exe"));
                let _ = std::process::Command::new(exe).spawn();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if act_close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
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
            if let Some(parent) = output_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = image::save_buffer(
                &output_path,
                color_img.as_raw(),
                color_img.width() as u32,
                color_img.height() as u32,
                image::ColorType::Rgba8,
            );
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
        } else {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl eframe::App for SetupWizardApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.dwm_frames < 3 {
            self.dwm_frames += 1;
            self.apply_dwm();
        }
        self.render_ui(ctx);
        self.handle_screenshot(ctx);
    }
}

fn render_version_tile(
    ui: &mut egui::Ui,
    title: &str,
    big_value: &str,
    subtitle: &str,
    accent_col: Color32,
    p: &ThemePalette,
) {
    egui::Frame::new()
        .fill(p.bg_secondary)
        .stroke(p.card_stroke())
        .corner_radius(CornerRadius::same(p.card_radius()))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(78.0);
            ui.label(RichText::new(title).small().color(p.text_muted));
            ui.add_space(4.0);
            ui.label(RichText::new(big_value).size(18.0).strong().color(accent_col));
            ui.add_space(2.0);
            ui.label(RichText::new(subtitle).small().color(p.text_secondary));
        });
}

fn consent_row(
    ui: &mut egui::Ui,
    id: Id,
    title: &str,
    desc: Option<&str>,
    value: &mut bool,
    p: &ThemePalette,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 56.0).max(200.0));
            ui.label(RichText::new(title).strong().color(p.text_primary));
            if let Some(d) = desc {
                ui.label(RichText::new(d).small().color(p.text_muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.push_id(id, |ui| {
                toggle_switch_only(ui, value, p);
            });
        });
    });
    ui.add_space(3.0);
}

/// Launches the native Setup or Uninstall Wizard GUI window.
pub fn run_setup_wizard(cli: CliOptions, mode: WizardMode, icon: Arc<IconData>) -> eframe::Result<()> {
    let lang = cli.lang.unwrap_or_else(|| load_config().language);
    let title = if mode == WizardMode::Install {
        tr(lang, "setup.win_title.install")
    } else {
        tr(lang, "setup.win_title.uninstall")
    };
    let native_options = eframe::NativeOptions {
        persist_window: false,
        viewport: ViewportBuilder::default()
            .with_title(title)
            .with_app_id("velofm-setup")
            .with_icon(icon)
            .with_inner_size([760.0, 680.0])
            .with_min_inner_size([680.0, 560.0])
            .with_resizable(false),
        ..Default::default()
    };

    eframe::run_native(
        title,
        native_options,
        Box::new(move |cc| Ok(Box::new(SetupWizardApp::new(cc, cli, mode)))),
    )
}
