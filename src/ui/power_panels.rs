use crate::model::{
    format_bytes, tr, ActiveTool, BatchRenameRule, CaseTransform, ConflictPolicy, DiffStatus,
    DiskNode, FileEntry, Language, SearchHit, SearchQuery,
};
use crate::tools::batch_rename::preview_batch_rename_fast;
use crate::tools::disk_usage::compute_squarified_treemap_cached;
use crate::ui::icons::{
    paint_copy_icon, paint_diff_icon, paint_drive_icon, paint_folder_icon, paint_pin_icon,
    paint_rename_icon, paint_search_icon, paint_treemap_icon,
};
use crate::ui::theme::with_alpha;
use crate::ui::widgets::{
    full_width_card, modal_hero_header, modern_button_small, modern_text_edit, ButtonVariant,
};
use crate::ui::{shared_state, DragPathsPayload, PaneState, PowerToolState, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, DragAndDrop, FontId, Id, Key, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn contrast_fg(bg: Color32) -> Color32 {
    let lum = 0.2126 * (bg.r() as f32 / 255.0)
        + 0.7152 * (bg.g() as f32 / 255.0)
        + 0.0722 * (bg.b() as f32 / 255.0);
    if lum > 0.45 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

#[derive(Clone, Default)]
struct SearchUiFilters {
    ext_filter: String,
    min_size_kb: u64,
    content_text: String,
    root_text: String,
}

#[derive(Clone)]
struct DiffUiFilters {
    show_same: bool,
    show_left_only: bool,
    show_right_only: bool,
    show_newer_left: bool,
    show_newer_right: bool,
    show_different: bool,
    selected: HashSet<String>,
}

impl Default for DiffUiFilters {
    fn default() -> Self {
        Self {
            show_same: false,
            show_left_only: true,
            show_right_only: true,
            show_newer_left: true,
            show_newer_right: true,
            show_different: true,
            selected: HashSet::new(),
        }
    }
}

#[derive(Clone, Default)]
struct ArchiveUiState {
    last_synced_archive: Option<PathBuf>,
    create_zip_open: bool,
    create_zip_dest: String,
    open_archive_input: String,
}

#[derive(Clone, Default)]
struct BatchRenameSyncState {
    pane_id: usize,
    entries_generation: u64,
    selected_count: usize,
}

/// Renders the active power-user overlay or panel (Treemap, Batch Rename, Deep Search, Duplicates, Archive, Dir Diff).
pub fn render_active_tool_panel(
    ctx: &egui::Context,
    tools: &mut PowerToolState,
    left_pane: &PaneState,
    right_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let Some(tool) = tools.active_tool else {
        return actions;
    };

    if matches!(tool, ActiveTool::Palette | ActiveTool::Settings) {
        return actions;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        actions.push(UiAction::CloseTool);
        return actions;
    }

    let lang = snap.lang;
    let palette = snap.palette;
    let active_pane = if snap.active_pane == 0 {
        left_pane
    } else {
        right_pane
    };

    let title = match tool {
        ActiveTool::Search => tr(lang, "search.title"),
        ActiveTool::Treemap => tr(lang, "treemap.title"),
        ActiveTool::BatchRename => tr(lang, "rename.title"),
        ActiveTool::Duplicates => tr(lang, "dup.title"),
        ActiveTool::DirDiff => tr(lang, "diff.title"),
        ActiveTool::Archive => tr(lang, "archive.title"),
        ActiveTool::QuickJump => tr(lang, "tool.quick_jump"),
        ActiveTool::Palette | ActiveTool::Settings | ActiveTool::Network => "",
    };

    let screen = ctx.screen_rect();
    let win_size = if tool == ActiveTool::QuickJump {
        Vec2::new(
            (screen.width() * 0.56).clamp(480.0, 720.0),
            (screen.height() * 0.62).clamp(360.0, 560.0),
        )
    } else {
        Vec2::new(
            (screen.width() * 0.86).clamp(640.0, 1240.0),
            (screen.height() * 0.82).clamp(460.0, 860.0),
        )
    };

    // Dimmed click-to-close backdrop
    let bd_resp = egui::Area::new(Id::new("velofm_tool_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(132));
            resp
        });
    if bd_resp.inner.clicked() {
        actions.push(UiAction::CloseTool);
        return actions;
    }

    let subtitle_str = active_pane.current_tab().path.display().to_string();
    let mut open = true;
    egui::Window::new(title)
        .id(Id::new("velofm_power_tool_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .fixed_size(win_size)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(palette.bg_elevated)
                .stroke(Stroke::new(1.2_f32, palette.border_strong))
                .corner_radius(CornerRadius::same(palette.card_radius().min(12)))
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            let mut close_now = false;
            modal_hero_header(
                ui,
                title,
                Some(subtitle_str.as_str()),
                |painter, r, col| match tool {
                    ActiveTool::Search => paint_search_icon(painter, r, col),
                    ActiveTool::Treemap => paint_treemap_icon(painter, r, col),
                    ActiveTool::BatchRename => paint_rename_icon(painter, r, col),
                    ActiveTool::Duplicates => paint_copy_icon(painter, r, col),
                    ActiveTool::DirDiff => paint_diff_icon(painter, r, col),
                    ActiveTool::QuickJump => paint_pin_icon(painter, r, col),
                    _ => paint_folder_icon(painter, r, col, palette.border),
                },
                |_| {},
                palette,
                &mut close_now,
            );
            if close_now {
                open = false;
            }
            ui.add_space(6.0);
            match tool {
                ActiveTool::Search => {
                    render_search_panel(ui, tools, active_pane, snap, &mut actions);
                }
                ActiveTool::Treemap => {
                    render_treemap_panel(ui, tools, active_pane, snap, &mut actions);
                }
                ActiveTool::BatchRename => {
                    render_batch_rename_panel(ui, tools, active_pane, snap, &mut actions);
                }
                ActiveTool::Duplicates => {
                    render_duplicates_panel(ui, tools, active_pane, snap, &mut actions);
                }
                ActiveTool::DirDiff => {
                    render_dir_diff_panel(ui, tools, left_pane, right_pane, snap, &mut actions);
                }
                ActiveTool::Archive => {
                    render_archive_panel(ui, tools, active_pane, snap, &mut actions);
                }
                ActiveTool::QuickJump => {
                    render_quick_jump_panel(ui, active_pane, snap, &mut actions);
                }
                ActiveTool::Palette | ActiveTool::Settings | ActiveTool::Network => {}
            }
        });

    if !open {
        actions.push(UiAction::CloseTool);
    }

    actions
}

// ============================================================================
// 1. Deep Search & Content Grep
// ============================================================================

fn render_search_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let current_dir = active_pane.current_tab().path.clone();

    let query = tools.search_query.get_or_insert_with(|| SearchQuery {
        root: current_dir.clone(),
        name_pattern: String::new(),
        content_pattern: None,
        use_regex: false,
        case_sensitive: false,
        respect_gitignore: true,
        max_results: 500,
    });

    let filter_id = Id::new("velofm_search_ui_filters");
    let mut ui_filters = ui
        .ctx()
        .data(|d| d.get_temp::<SearchUiFilters>(filter_id))
        .unwrap_or_else(|| SearchUiFilters {
            root_text: query.root.display().to_string(),
            content_text: query.content_pattern.clone().unwrap_or_default(),
            ..Default::default()
        });
    if ui_filters.root_text.is_empty() {
        ui_filters.root_text = query.root.display().to_string();
    }

    full_width_card(ui, None, palette, |ui| {
        let mut enter_trigger = false;
        ui.columns(2, |cols| {
            cols[0].horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "search.root")).color(palette.text_secondary));
                let w = (ui.available_width() - 6.0).max(120.0);
                if modern_text_edit(
                    ui,
                    &mut ui_filters.root_text,
                    "C:\\...",
                    w,
                    false,
                    palette,
                )
                .changed()
                {
                    query.root = PathBuf::from(ui_filters.root_text.trim());
                }
            });
            cols[0].add_space(6.0);
            cols[0].horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "search.name_pattern")).color(palette.text_secondary));
                let w = (ui.available_width() - 6.0).max(120.0);
                let name_resp = modern_text_edit(
                    ui,
                    &mut query.name_pattern,
                    "*.rs / Cargo*",
                    w,
                    false,
                    palette,
                );
                if name_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    enter_trigger = true;
                }
            });
            cols[0].add_space(6.0);
            cols[0].horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "search.content_pattern")).color(palette.text_secondary));
                let w = (ui.available_width() - 6.0).max(120.0);
                let content_resp = modern_text_edit(
                    ui,
                    &mut ui_filters.content_text,
                    "TODO|FIXME / fn main",
                    w,
                    false,
                    palette,
                );
                if content_resp.changed() {
                    let trimmed = ui_filters.content_text.trim();
                    query.content_pattern = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    };
                }
                if content_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    enter_trigger = true;
                }
            });

            let ext_lbl = match lang {
                Language::En => "Extensions (e.g. rs,toml)",
                Language::Tr => "Uzantılar (ör. rs,toml)",
            };
            cols[1].horizontal(|ui| {
                ui.label(RichText::new(ext_lbl).color(palette.text_secondary));
                let w = (ui.available_width() - 4.0).max(100.0);
                modern_text_edit(
                    ui,
                    &mut ui_filters.ext_filter,
                    "rs, toml, md",
                    w,
                    false,
                    palette,
                );
            });
            cols[1].add_space(6.0);
            cols[1].horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "dup.min_size")).color(palette.text_secondary));
                ui.add(egui::DragValue::new(&mut ui_filters.min_size_kb).range(0..=1_000_000));
                ui.add_space(12.0);
                let max_hits_lbl = match lang {
                    Language::En => "Max Hits",
                    Language::Tr => "Maks. Sonuç",
                };
                ui.label(RichText::new(max_hits_lbl).color(palette.text_secondary));
                ui.add(egui::DragValue::new(&mut query.max_results).range(50..=10_000));
            });
            cols[1].add_space(8.0);
            cols[1].horizontal_wrapped(|ui| {
                ui.checkbox(&mut query.use_regex, tr(lang, "search.regex"));
                let case_lbl = match lang {
                    Language::En => "Case Sensitive",
                    Language::Tr => "Büyük/Küçük Harf",
                };
                ui.checkbox(&mut query.case_sensitive, case_lbl);
                ui.checkbox(
                    &mut query.respect_gitignore,
                    tr(lang, "search.respect_gitignore"),
                );
            });
        });

        if enter_trigger && !tools.search_running {
            tools.search_hits.clear();
            actions.push(UiAction::StartSearch(query.clone()));
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if tools.search_running {
                    if modern_button_small(
                        ui,
                        tr(lang, "search.stop"),
                        ButtonVariant::Danger,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        if let Some(job_id) = tools.search_job_id {
                            actions.push(UiAction::StopJob(job_id));
                        }
                    }
                    ui.spinner();
                } else if modern_button_small(
                    ui,
                    tr(lang, "search.start"),
                    ButtonVariant::Primary,
                    true,
                    palette,
                )
                .clicked()
                {
                    tools.search_hits.clear();
                    actions.push(UiAction::StartSearch(query.clone()));
                }
            });
        });
    });

    ui.ctx().data_mut(|d| d.insert_temp(filter_id, ui_filters.clone()));

    let ext_list: Vec<String> = ui_filters
        .ext_filter
        .split(',')
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let min_bytes = ui_filters.min_size_kb * 1024;

    let visible_hits: Vec<&SearchHit> = tools
        .search_hits
        .iter()
        .filter(|h| {
            if h.size < min_bytes {
                return false;
            }
            if !ext_list.is_empty() {
                let ext = h
                    .path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !ext_list.iter().any(|wanted| wanted == &ext) {
                    return false;
                }
            }
            true
        })
        .collect();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{} {}", visible_hits.len(), tr(lang, "search.hits")))
                .strong()
                .color(palette.text_secondary),
        );
        let hint_lbl = match lang {
            Language::En => "(Double-click a result to jump to folder)",
            Language::Tr => "(Klasöre gitmek için sonuca çift tıklayın)",
        };
        ui.label(RichText::new(hint_lbl).small().color(palette.text_muted));
    });
    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt("velofm_search_results_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("velofm_search_results_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new(tr(lang, "col.name")).strong());
                            ui.label(RichText::new(tr(lang, "col.size")).strong());
                            ui.label(RichText::new(tr(lang, "props.location")).strong());
                            let line_lbl = match lang {
                                Language::En => "Line / Snippet",
                                Language::Tr => "Satır / Önizleme",
                            };
                            ui.label(RichText::new(line_lbl).strong());
                            ui.end_row();

                            for hit in visible_hits.iter().take(500) {
                                let resp = ui
                                    .horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        if hit.is_dir {
                                            let (icon_r, _) = ui.allocate_exact_size(
                                                Vec2::splat(14.0),
                                                Sense::hover(),
                                            );
                                            paint_folder_icon(
                                                ui.painter(),
                                                icon_r,
                                                palette.accent,
                                                palette.border,
                                            );
                                        }
                                        ui.selectable_label(
                                            false,
                                            RichText::new(&hit.name).color(if hit.is_dir {
                                                palette.accent
                                            } else {
                                                palette.text_primary
                                            }),
                                        )
                                    })
                                    .inner;
                                if resp.double_clicked() {
                                    let target_dir = if hit.is_dir {
                                        hit.path.clone()
                                    } else {
                                        hit.path
                                            .parent()
                                            .map(|p| p.to_path_buf())
                                            .unwrap_or_else(|| hit.path.clone())
                                    };
                                    actions.push(UiAction::Navigate {
                                        pane_id: snap.active_pane,
                                        path: target_dir,
                                    });
                                    if !hit.is_dir {
                                        actions.push(UiAction::SelectEntry {
                                            pane_id: snap.active_pane,
                                            path: hit.path.clone(),
                                            ctrl: false,
                                            shift: false,
                                        });
                                    }
                                    actions.push(UiAction::CloseTool);
                                }

                                ui.label(
                                    RichText::new(if hit.is_dir {
                                        "--".to_string()
                                    } else {
                                        format_bytes(hit.size)
                                    })
                                    .small()
                                    .color(palette.text_secondary),
                                );

                                let parent_str = hit
                                    .path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default();
                                ui.label(
                                    RichText::new(parent_str)
                                        .small()
                                        .color(palette.text_muted),
                                );

                                let snippet = match (hit.line_number, &hit.line_snippet) {
                                    (Some(ln), Some(snip)) => format!("L{ln}: {}", snip.trim()),
                                    (Some(ln), None) => format!("L{ln}"),
                                    _ => String::new(),
                                };
                                ui.label(
                                    RichText::new(snippet)
                                        .small()
                                        .monospace()
                                        .color(palette.info),
                                );
                                ui.end_row();
                            }
                        });
                });
        });
}

// ============================================================================
// 2. Disk Usage Squarified Treemap
// ============================================================================

fn render_treemap_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let active_dir = active_pane.current_tab().path.clone();

    ui.horizontal_wrapped(|ui| {
        if tools.treemap_scanning {
            ui.spinner();
            ui.label(RichText::new(tr(lang, "treemap.scanning")).color(palette.info));
            if let Some(job_id) = tools.treemap_job_id {
                if modern_button_small(
                    ui,
                    tr(lang, "modal.cancel"),
                    ButtonVariant::Danger,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::StopJob(job_id));
                }
            }
        } else if modern_button_small(
            ui,
            tr(lang, "treemap.scan"),
            ButtonVariant::Primary,
            true,
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::StartTreemapScan(active_dir.clone()));
        }

        ui.separator();

        if let Some(root) = &tools.treemap_root {
            let focus_path = tools
                .treemap_focus_path
                .clone()
                .unwrap_or_else(|| root.path.clone());

            let crumbs = build_treemap_breadcrumbs(root, &focus_path);
            if crumbs.len() > 1
                && modern_button_small(
                    ui,
                    tr(lang, "treemap.up"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
            {
                let parent = crumbs[crumbs.len() - 2].clone();
                tools.treemap_focus_path = Some(parent.clone());
                actions.push(UiAction::DrillTreemap(parent));
            }

            for (idx, crumb_path) in crumbs.iter().enumerate() {
                if idx > 0 {
                    ui.label(RichText::new("›").color(palette.text_muted));
                }
                let label = crumb_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| crumb_path.display().to_string());
                let is_last = idx + 1 == crumbs.len();
                if ui
                    .selectable_label(
                        is_last,
                        RichText::new(label).color(if is_last {
                            palette.accent
                        } else {
                            palette.text_primary
                        }),
                    )
                    .clicked()
                {
                    tools.treemap_focus_path = Some(crumb_path.clone());
                    actions.push(UiAction::DrillTreemap(crumb_path.clone()));
                }
            }
        } else if !tools.treemap_scanning {
            ui.label(
                RichText::new(format!("{}: {}", tr(lang, "props.location"), active_dir.display()))
                    .color(palette.text_secondary),
            );
        }
    });

    ui.add_space(6.0);

    let Some(root) = &tools.treemap_root else {
        ui.centered_and_justified(|ui| {
            let hint = match lang {
                Language::En => "Click 'Scan Folder' to analyze disk usage.",
                Language::Tr => "Disk kullanımını analiz etmek için 'Klasörü Tara'ya tıklayın.",
            };
            ui.label(RichText::new(hint).color(palette.text_muted));
        });
        return;
    };

    let focus_path = tools
        .treemap_focus_path
        .as_deref()
        .unwrap_or(root.path.as_path());
    let focused_node = find_disk_node(root, focus_path).unwrap_or(root);
    let total_size = focused_node.size.max(1);

    let mut pending_drill: Option<PathBuf> = None;

    let avail = ui.available_size();
    let sidebar_w = (avail.x * 0.28).clamp(220.0, 300.0);
    let canvas_w = (avail.x - sidebar_w - 14.0).max(260.0);
    let canvas_h = (avail.y - 36.0).max(220.0);

    let mut hovered_info: Option<(String, u64, f64)> = None;

    ui.horizontal_top(|ui| {
        // Canvas with 1px outer border
        let (canvas_rect, _) =
            ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::hover());
        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, 6.0, palette.bg_primary);
        painter.rect_stroke(
            canvas_rect,
            6.0,
            Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );

        let rects = compute_squarified_treemap_cached(focused_node, canvas_w - 2.0, canvas_h - 2.0);
        if rects.is_empty() && !focused_node.children.is_empty() {
            let empty_lbl = match lang {
                Language::En => "No layout rectangles computed",
                Language::Tr => "Düzen dikdörtgenleri yok",
            };
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                empty_lbl,
                egui::FontId::proportional(snap.density.font_size()),
                palette.text_muted,
            );
        }

        for (idx, r) in rects.iter().enumerate() {
            if r.w < 2.0 || r.h < 2.0 {
                continue;
            }
            let screen_r = Rect::from_min_size(
                Pos2::new(canvas_rect.min.x + 1.0 + r.x, canvas_rect.min.y + 1.0 + r.y),
                Vec2::new(r.w, r.h),
            )
            .shrink(1.0);
            if screen_r.width() <= 0.0 || screen_r.height() <= 0.0 {
                continue;
            }

            let resp = ui.interact(
                screen_r,
                Id::new(("velofm_treemap_rect", idx, &r.path)),
                Sense::click(),
            );

            let base_col = Color32::from_rgb(r.color[0], r.color[1], r.color[2]);
            let fill = if resp.hovered() {
                base_col.gamma_multiply(1.15)
            } else {
                base_col.gamma_multiply(0.86)
            };
            let stroke_col = if resp.hovered() {
                palette.accent
            } else {
                palette.bg_primary
            };

            painter.rect_filled(screen_r, 3.0, fill);

            // Render depth-2 shaded sub-rects inside large directories (using LRU cached layout)
            let mut drew_subrects = false;
            if r.is_dir && screen_r.width() > 48.0 && screen_r.height() > 44.0 {
                if let Some(child_node) = focused_node.children.iter().find(|c| c.path == r.path) {
                    if !child_node.children.is_empty() {
                        let header_h = 16.0;
                        let sub_area = Rect::from_min_max(
                            Pos2::new(screen_r.left() + 3.0, screen_r.top() + header_h + 2.0),
                            Pos2::new(screen_r.right() - 3.0, screen_r.bottom() - 3.0),
                        );
                        if sub_area.width() > 16.0 && sub_area.height() > 16.0 {
                            let sub_rects = compute_squarified_treemap_cached(
                                child_node,
                                sub_area.width(),
                                sub_area.height(),
                            );
                            for (sub_idx, sr) in sub_rects.iter().enumerate() {
                                if sr.w < 3.0 || sr.h < 3.0 {
                                    continue;
                                }
                                let sr_rect = Rect::from_min_size(
                                    Pos2::new(sub_area.min.x + sr.x, sub_area.min.y + sr.y),
                                    Vec2::new(sr.w, sr.h),
                                )
                                .shrink(0.5);
                                if sr_rect.width() <= 0.0 || sr_rect.height() <= 0.0 {
                                    continue;
                                }
                                let sr_resp = ui.interact(
                                    sr_rect,
                                    Id::new(("velofm_treemap_sub", idx, sub_idx, &sr.path)),
                                    Sense::click(),
                                );
                                let sub_base =
                                    Color32::from_rgb(sr.color[0], sr.color[1], sr.color[2]);
                                let sub_fill = sub_base.gamma_multiply(if sr_resp.hovered() {
                                    0.95
                                } else if resp.hovered() {
                                    0.78
                                } else {
                                    0.64
                                });
                                painter.rect_filled(sr_rect, 2.0, sub_fill);
                                painter.rect_stroke(
                                    sr_rect,
                                    2.0,
                                    Stroke::new(
                                        if sr_resp.hovered() { 1.4_f32 } else { 0.7_f32 },
                                        if sr_resp.hovered() {
                                            palette.accent
                                        } else {
                                            Color32::from_rgba_unmultiplied(
                                                palette.bg_primary.r(),
                                                palette.bg_primary.g(),
                                                palette.bg_primary.b(),
                                                150,
                                            )
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if sr_rect.width() > 46.0 && sr_rect.height() > 16.0 {
                                    let sub_painter = ui.painter_at(sr_rect);
                                    let fg = contrast_fg(sub_fill);
                                    let mut job = egui::text::LayoutJob::single_section(
                                        sr.name.clone(),
                                        egui::TextFormat {
                                            font_id: FontId::proportional(10.0),
                                            color: fg,
                                            ..Default::default()
                                        },
                                    );
                                    job.wrap = egui::text::TextWrapping {
                                        max_width: (sr_rect.width() - 6.0).max(8.0),
                                        max_rows: 1,
                                        break_anywhere: true,
                                        overflow_character: Some('…'),
                                    };
                                    let g = sub_painter.layout_job(job);
                                    sub_painter.galley(sr_rect.min + Vec2::new(3.0, 2.0), g, fg);
                                }
                                let sr_pct = sr.size as f64 / total_size as f64 * 100.0;
                                if sr_resp.hovered() {
                                    hovered_info = Some((sr.path.display().to_string(), sr.size, sr_pct));
                                }
                                if sr_resp.clicked() && sr.is_dir {
                                    pending_drill = Some(sr.path.clone());
                                }
                                drew_subrects = true;
                            }
                        }
                    }
                }
            }

            painter.rect_stroke(
                screen_r,
                3.0,
                Stroke::new(if resp.hovered() { 2.0_f32 } else { 1.0_f32 }, stroke_col),
                egui::StrokeKind::Inside,
            );

            // Clipped proportional label
            if screen_r.width() > 54.0 && screen_r.height() > 26.0 {
                let pct = r.size as f64 / total_size as f64 * 100.0;
                let text = if !drew_subrects && screen_r.height() > 42.0 {
                    format!("{}\n{} ({pct:.1}%)", r.name, format_bytes(r.size))
                } else {
                    format!("{} ({pct:.0}%)", r.name)
                };
                let tile_painter = ui.painter_at(screen_r);
                let fg = contrast_fg(fill);
                let mut job = egui::text::LayoutJob::single_section(
                    text,
                    egui::TextFormat {
                        font_id: FontId::proportional(11.5),
                        color: fg,
                        ..Default::default()
                    },
                );
                job.wrap = egui::text::TextWrapping {
                    max_width: (screen_r.width() - 10.0).max(12.0),
                    max_rows: if drew_subrects { 1 } else { 2 },
                    break_anywhere: true,
                    overflow_character: Some('…'),
                };
                let g = tile_painter.layout_job(job);
                tile_painter.galley(screen_r.min + Vec2::new(5.0, 3.0), g, fg);
            }

            let pct = r.size as f64 / total_size as f64 * 100.0;
            if resp.hovered() {
                hovered_info = Some((r.path.display().to_string(), r.size, pct));
            }
            resp.clone().on_hover_ui(|ui| {
                ui.label(RichText::new(&r.name).strong());
                ui.label(
                    RichText::new(r.path.display().to_string())
                        .small()
                        .monospace()
                        .color(palette.text_muted),
                );
                ui.label(format!("{} ({pct:.2}%)", format_bytes(r.size)));
            });

            if resp.clicked() && r.is_dir {
                pending_drill = Some(r.path.clone());
            }

            resp.context_menu(|ui| {
                if r.is_dir {
                    let drill_lbl = match lang {
                        Language::En => "Drill Down",
                        Language::Tr => "İçine Gir",
                    };
                    if ui.button(drill_lbl).clicked() {
                        pending_drill = Some(r.path.clone());
                        ui.close_menu();
                    }
                }
                if ui.button(tr(lang, "action.open")).clicked() {
                    actions.push(UiAction::OpenEntry {
                        pane_id: snap.active_pane,
                        path: r.path.clone(),
                    });
                    ui.close_menu();
                }
                let reveal_lbl = match lang {
                    Language::En => "Show in Explorer Pane",
                    Language::Tr => "Dosya Panelinde Göster",
                };
                if ui.button(reveal_lbl).clicked() {
                    let target = if r.is_dir {
                        r.path.clone()
                    } else {
                        r.path
                            .parent()
                            .map(|p| p.to_path_buf())
                            .unwrap_or_else(|| r.path.clone())
                    };
                    actions.push(UiAction::Navigate {
                        pane_id: snap.active_pane,
                        path: target,
                    });
                    actions.push(UiAction::CloseTool);
                    ui.close_menu();
                }
                if ui.button(tr(lang, "action.copy_path")).clicked() {
                    ui.ctx().copy_text(r.path.display().to_string());
                    actions.push(UiAction::CopyPathText(vec![r.path.clone()]));
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(RichText::new(tr(lang, "action.delete")).color(palette.error))
                    .clicked()
                {
                    actions.push(UiAction::RequestDelete {
                        paths: vec![r.path.clone()],
                        permanent: false,
                    });
                    ui.close_menu();
                }
            });
        }

        ui.add_space(6.0);

        // Right sidebar: Largest items list (no per-frame sort when already sorted by scan_disk_tree)
        let inner_sidebar_w = (sidebar_w - 18.0).max(160.0);
        egui::Frame::new()
            .fill(palette.bg_secondary)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(inner_sidebar_w);
                    ui.set_max_width(inner_sidebar_w);
                    ui.set_height((canvas_h - 16.0).max(160.0));
                    let largest_lbl = match lang {
                        Language::En => "Largest Items",
                        Language::Tr => "En Büyük Öğeler",
                    };
                    ui.label(
                        RichText::new(format!("{largest_lbl} ({})", format_bytes(focused_node.size)))
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.separator();

                    let already_sorted = focused_node
                        .children
                        .windows(2)
                        .all(|w| w[0].size >= w[1].size);
                    let fallback_sorted: Vec<&DiskNode> = if already_sorted {
                        Vec::new()
                    } else {
                        let mut v: Vec<&DiskNode> = focused_node.children.iter().collect();
                        v.sort_unstable_by(|a, b| {
                            b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name))
                        });
                        v
                    };

                    ScrollArea::vertical()
                        .id_salt("velofm_treemap_largest_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((inner_sidebar_w - 12.0).max(120.0));
                            let iter_children: Box<dyn Iterator<Item = &DiskNode>> =
                                if already_sorted {
                                    Box::new(focused_node.children.iter().take(60))
                                } else {
                                    Box::new(fallback_sorted.into_iter().take(60))
                                };
                            for child in iter_children {
                                let frac =
                                    (child.size as f32 / total_size as f32).clamp(0.0, 1.0);
                                let pct = frac * 100.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if child.is_dir {
                                        let (icon_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(14.0),
                                            Sense::hover(),
                                        );
                                        paint_folder_icon(
                                            ui.painter(),
                                            icon_r,
                                            palette.accent,
                                            palette.border,
                                        );
                                    }
                                    let resp = ui.add(
                                        egui::Button::new(
                                            RichText::new(&child.name).color(if child.is_dir {
                                                palette.accent
                                            } else {
                                                palette.text_primary
                                            }),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .wrap_mode(egui::TextWrapMode::Truncate),
                                    );
                                    if resp.clicked() {
                                        if child.is_dir {
                                            pending_drill = Some(child.path.clone());
                                        } else {
                                            actions.push(UiAction::OpenEntry {
                                                pane_id: snap.active_pane,
                                                path: child.path.clone(),
                                            });
                                        }
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button(tr(lang, "action.open")).clicked() {
                                            actions.push(UiAction::OpenEntry {
                                                pane_id: snap.active_pane,
                                                path: child.path.clone(),
                                            });
                                            ui.close_menu();
                                        }
                                        if ui.button(tr(lang, "action.reveal_explorer")).clicked() {
                                            actions.push(UiAction::RevealInExplorer(child.path.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button(tr(lang, "action.copy_path")).clicked() {
                                            actions.push(UiAction::CopyPathText(vec![child.path.clone()]));
                                            ui.close_menu();
                                        }
                                    });
                                });
                                ui.horizontal(|ui| {
                                    let bar_w = (inner_sidebar_w - 110.0).max(56.0);
                                    let (bar_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(bar_w, 6.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(3),
                                        palette.bg_primary,
                                    );
                                    ui.painter().rect_stroke(
                                        bar_rect,
                                        CornerRadius::same(3),
                                        Stroke::new(0.8_f32, palette.border),
                                        egui::StrokeKind::Inside,
                                    );
                                    if frac > 0.0 {
                                        let fill_w = (bar_w * frac).max(3.0).min(bar_w);
                                        let fill_rect = Rect::from_min_size(
                                            bar_rect.min,
                                            Vec2::new(fill_w, bar_rect.height()),
                                        );
                                        ui.painter().rect_filled(
                                            fill_rect,
                                            CornerRadius::same(3),
                                            palette.accent,
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({pct:.1}%)",
                                            format_bytes(child.size)
                                        ))
                                        .small()
                                        .color(palette.text_secondary),
                                    );
                                });
                                ui.add_space(3.0);
                            }
                        });
                });
            });
    });

    if let Some(drill) = pending_drill {
        tools.treemap_focus_path = Some(drill.clone());
        actions.push(UiAction::DrillTreemap(drill));
    }

    // Bottom hover bar
    ui.add_space(4.0);
    if let Some((path, size, pct)) = hovered_info {
        ui.label(
            RichText::new(format!("{path}  |  {}  |  {pct:.2}%", format_bytes(size)))
                .small()
                .monospace()
                .color(palette.text_secondary),
        );
    } else {
        ui.label(
            RichText::new(format!(
                "{} — {} {} ({})",
                focused_node.path.display(),
                focused_node.file_count,
                tr(lang, "kind.file"),
                format_bytes(focused_node.size)
            ))
            .small()
            .color(palette.text_muted),
        );
    }
}

fn find_disk_node<'a>(node: &'a DiskNode, target: &Path) -> Option<&'a DiskNode> {
    if node.path == target {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_disk_node(child, target) {
            return Some(found);
        }
    }
    None
}

fn build_treemap_breadcrumbs(root: &DiskNode, target: &Path) -> Vec<PathBuf> {
    fn dfs(node: &DiskNode, target: &Path, trail: &mut Vec<PathBuf>) -> bool {
        trail.push(node.path.clone());
        if node.path == target {
            return true;
        }
        for child in &node.children {
            if child.is_dir && dfs(child, target, trail) {
                return true;
            }
        }
        trail.pop();
        false
    }
    let mut trail = Vec::new();
    if dfs(root, target, &mut trail) {
        trail
    } else {
        vec![root.path.clone()]
    }
}

// ============================================================================
// 3. Batch Rename Studio
// ============================================================================

fn render_batch_rename_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    if tools.rename_rules.counter_step == 0 {
        tools.rename_rules.counter_step = 1;
        if tools.rename_rules.counter_start == 0 {
            tools.rename_rules.counter_start = 1;
        }
    }

    let tab = active_pane.current_tab();
    let entries_arc = Arc::clone(&tab.entries);
    let target_entries: Cow<'_, [FileEntry]> = if !tab.selected.is_empty() {
        Cow::Owned(
            entries_arc
                .iter()
                .filter(|e| tab.selected.contains(&e.path))
                .cloned()
                .collect(),
        )
    } else {
        Cow::Borrowed(entries_arc.as_slice())
    };

    let mut rules_changed = false;

    full_width_card(ui, None, palette, |ui| {
        let panel_w = ui.available_width();
        let input_w = ((panel_w * 0.5) - 170.0).clamp(150.0, 340.0);
        ui.columns(2, |cols| {
            egui::Grid::new("velofm_rename_rules_left")
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(&mut cols[0], |ui| {
                    ui.label(tr(lang, "rename.find"));
                    if modern_text_edit(ui, &mut tools.rename_rules.find, "", input_w, false, palette).changed() {
                        rules_changed = true;
                    }
                    ui.end_row();

                    ui.label(tr(lang, "rename.template"));
                    if modern_text_edit(
                        ui,
                        &mut tools.rename_rules.template,
                        "{name}_{counter:03}.{ext}",
                        input_w,
                        false,
                        palette,
                    )
                    .changed()
                    {
                        rules_changed = true;
                    }
                    ui.end_row();

                    let prefix_lbl = match lang {
                        Language::En => "Prefix",
                        Language::Tr => "Ön Ek",
                    };
                    ui.label(prefix_lbl);
                    if modern_text_edit(ui, &mut tools.rename_rules.prefix, "", input_w, false, palette).changed() {
                        rules_changed = true;
                    }
                    ui.end_row();
                });

            egui::Grid::new("velofm_rename_rules_right")
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(&mut cols[1], |ui| {
                    ui.label(tr(lang, "rename.replace"));
                    if modern_text_edit(ui, &mut tools.rename_rules.replace, "", input_w, false, palette).changed() {
                        rules_changed = true;
                    }
                    ui.end_row();

                    ui.label(tr(lang, "rename.case"));
                    egui::ComboBox::from_id_salt("velofm_rename_case_combo")
                        .width(input_w)
                        .selected_text(case_label(lang, tools.rename_rules.case_transform))
                        .show_ui(ui, |ui| {
                            for ct in [
                                CaseTransform::None,
                                CaseTransform::Lowercase,
                                CaseTransform::Uppercase,
                                CaseTransform::TitleCase,
                                CaseTransform::SnakeCase,
                                CaseTransform::KebabCase,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut tools.rename_rules.case_transform,
                                        ct,
                                        case_label(lang, ct),
                                    )
                                    .changed()
                                {
                                    rules_changed = true;
                                }
                            }
                        });
                    ui.end_row();

                    let suffix_lbl = match lang {
                        Language::En => "Suffix",
                        Language::Tr => "Son Ek",
                    };
                    ui.label(suffix_lbl);
                    if modern_text_edit(ui, &mut tools.rename_rules.suffix, "", input_w, false, palette).changed() {
                        rules_changed = true;
                    }
                    ui.end_row();
                });
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let tok_lbl = match lang {
                Language::En => "Tokens:",
                Language::Tr => "Şablon:",
            };
            ui.label(RichText::new(tok_lbl).small().color(palette.text_muted));
            for token in ["{name}", "{ext}", "{counter:03}", "{date}"] {
                if modern_button_small(ui, token, ButtonVariant::Ghost, true, palette).clicked() {
                    tools.rename_rules.template.push_str(token);
                    rules_changed = true;
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut tools.rename_rules.use_regex, tr(lang, "rename.regex"))
                .changed()
            {
                rules_changed = true;
            }
            let trim_lbl = match lang {
                Language::En => "Trim Whitespace",
                Language::Tr => "Boşlukları Kırp",
            };
            if ui
                .checkbox(&mut tools.rename_rules.trim_whitespace, trim_lbl)
                .changed()
            {
                rules_changed = true;
            }
            ui.separator();
            let counter_lbl = match lang {
                Language::En => "Counter Start",
                Language::Tr => "Sayaç Başlangıcı",
            };
            ui.label(counter_lbl);
            if ui
                .add(egui::DragValue::new(&mut tools.rename_rules.counter_start).range(0..=99999))
                .changed()
            {
                rules_changed = true;
            }
            let step_lbl = match lang {
                Language::En => "Step",
                Language::Tr => "Adım",
            };
            ui.label(step_lbl);
            if ui
                .add(egui::DragValue::new(&mut tools.rename_rules.counter_step).range(1..=1000))
                .changed()
            {
                rules_changed = true;
            }

            let reset_lbl = match lang {
                Language::En => "Reset",
                Language::Tr => "Sıfırla",
            };
            if modern_button_small(ui, reset_lbl, ButtonVariant::Secondary, true, palette).clicked() {
                tools.rename_rules = BatchRenameRule {
                    counter_start: 1,
                    counter_step: 1,
                    ..Default::default()
                    };
                    rules_changed = true;
                }
            });
        });

    let sync_id = Id::new("velofm_batch_rename_sync");
    let prev_sync = ui.ctx().data(|d| d.get_temp::<BatchRenameSyncState>(sync_id));
    let cur_sync = BatchRenameSyncState {
        pane_id: active_pane.id,
        entries_generation: tab.entries_generation,
        selected_count: tab.selected.len(),
    };
    let entries_changed = prev_sync.as_ref().is_none_or(|p| {
        p.pane_id != cur_sync.pane_id
            || p.entries_generation != cur_sync.entries_generation
            || p.selected_count != cur_sync.selected_count
    });

    if rules_changed || entries_changed || tools.rename_previews.len() != target_entries.len() {
        tools.rename_previews =
            preview_batch_rename_fast(&target_entries, std::slice::from_ref(&tools.rename_rules));
        tools.rename_external_collisions.clear();
        ui.ctx().data_mut(|d| d.insert_temp(sync_id, cur_sync));
        actions.push(UiAction::UpdateBatchRenameRule(tools.rename_rules.clone()));
    }

    let changed_count = tools.rename_previews.iter().filter(|p| p.changed).count();
    let conflict_count = tools
        .rename_previews
        .iter()
        .filter(|p| {
            p.is_invalid
                || p.has_collision
                || (p.changed && tools.rename_external_collisions.contains(&p.new_path))
        })
        .count();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let mod_lbl = match lang {
            Language::En => "modified",
            Language::Tr => "değişecek",
        };
        ui.label(
            RichText::new(format!(
                "{} {} • {} {mod_lbl}",
                tools.rename_previews.len(),
                tr(lang, "status.items"),
                changed_count,
            ))
            .color(palette.text_secondary),
        );
        if conflict_count > 0 {
            let issue_lbl = match lang {
                Language::En => "issues",
                Language::Tr => "sorun",
            };
            ui.label(
                RichText::new(format!("⚠ {conflict_count} {issue_lbl}"))
                    .strong()
                    .color(palette.error),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let can_apply = changed_count > 0 && conflict_count == 0;
            if ui
                .add_enabled(
                    can_apply,
                    egui::Button::new(
                        RichText::new(tr(lang, "rename.apply"))
                            .strong()
                            .color(if can_apply {
                                palette.accent
                            } else {
                                palette.text_muted
                            }),
                    ),
                )
                .clicked()
            {
                let to_apply = tools
                    .rename_previews
                    .iter()
                    .filter(|p| {
                        p.changed
                            && !p.has_collision
                            && !p.is_invalid
                            && !tools.rename_external_collisions.contains(&p.new_path)
                    })
                    .cloned()
                    .collect();
                actions.push(UiAction::ApplyBatchRename(to_apply));
            }
            if ui.button(tr(lang, "action.undo")).clicked() {
                actions.push(UiAction::Undo);
            }
        });
    });

    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            let table_w = ui.available_width().max(320.0);
            let name_col_w = (table_w * 0.42).max(160.0);
            let status_col_w = (table_w * 0.14).max(70.0);
            ScrollArea::both()
                .id_salt("velofm_batch_rename_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(table_w - 8.0);
                    egui::Grid::new("velofm_batch_rename_diff_grid")
                        .num_columns(3)
                        .striped(true)
                        .min_col_width(status_col_w)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            ui.add_sized(
                                [name_col_w, 20.0],
                                egui::Label::new(
                                    RichText::new(tr(lang, "rename.original")).strong(),
                                ),
                            );
                            ui.add_sized(
                                [name_col_w, 20.0],
                                egui::Label::new(
                                    RichText::new(tr(lang, "rename.new_name")).strong(),
                                ),
                            );
                            ui.label(RichText::new(tr(lang, "rename.status")).strong());
                            ui.end_row();

                            for row in &tools.rename_previews {
                                let has_collision = row.has_collision
                                    || (row.changed
                                        && tools.rename_external_collisions.contains(&row.new_path));

                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&row.original_name)
                                            .color(palette.text_secondary),
                                    )
                                    .truncate(),
                                );

                                let new_col = if has_collision || row.is_invalid {
                                    palette.error
                                } else if row.changed {
                                    palette.success
                                } else {
                                    palette.text_muted
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(&row.new_name).color(new_col))
                                        .truncate(),
                                );

                                let (status_txt, status_col) = if row.is_invalid {
                                    (tr(lang, "rename.invalid"), palette.error)
                                } else if has_collision {
                                    (tr(lang, "rename.collision"), palette.error)
                                } else if row.changed {
                                    (tr(lang, "rename.ok"), palette.success)
                                } else {
                                    ("--", palette.text_muted)
                                };
                                ui.label(RichText::new(status_txt).small().color(status_col));
                                ui.end_row();
                            }
                        });
                });
        });
}

fn case_label(lang: Language, ct: CaseTransform) -> &'static str {
    match ct {
        CaseTransform::None => match lang {
            Language::En => "Unchanged",
            Language::Tr => "Değişmez",
        },
        CaseTransform::Lowercase => match lang {
            Language::En => "lowercase",
            Language::Tr => "küçük harf",
        },
        CaseTransform::Uppercase => match lang {
            Language::En => "UPPERCASE",
            Language::Tr => "BÜYÜK HARF",
        },
        CaseTransform::TitleCase => match lang {
            Language::En => "Title Case",
            Language::Tr => "Başlık Düzeni",
        },
        CaseTransform::SnakeCase => "snake_case",
        CaseTransform::KebabCase => "kebab-case",
    }
}

// ============================================================================
// 4. Duplicate Finder
// ============================================================================

fn render_duplicates_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let active_dir = active_pane.current_tab().path.clone();

    if tools.dup_roots.is_empty() {
        tools.dup_roots.push(active_dir);
    }

    if tools.dup_roots_text.trim().is_empty() && !tools.dup_roots.is_empty() {
        tools.dup_roots_text = tools
            .dup_roots
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
    }

    full_width_card(ui, None, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(lang, "search.root"));
            if modern_text_edit(
                ui,
                &mut tools.dup_roots_text,
                "C:\\FolderA; D:\\FolderB",
                320.0,
                false,
                palette,
            )
            .changed()
            {
                tools.dup_roots = tools
                    .dup_roots_text
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .collect();
            }

            ui.label(tr(lang, "dup.min_size"));
            ui.add(egui::DragValue::new(&mut tools.dup_min_size_kb).range(0..=1_000_000));

            if tools.dup_scanning {
                ui.spinner();
                let (done, total) = tools.dup_progress;
                let stage_lbl = match lang {
                    Language::En => "Stage",
                    Language::Tr => "Aşama",
                };
                ui.label(
                    RichText::new(format!("{stage_lbl} {}/3 ({done}/{total})", tools.dup_stage))
                        .color(palette.info),
                );
                if let Some(job_id) = tools.dup_job_id {
                    if modern_button_small(
                        ui,
                        tr(lang, "modal.cancel"),
                        ButtonVariant::Danger,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::StopJob(job_id));
                    }
                }
            } else if modern_button_small(
                ui,
                tr(lang, "dup.scan"),
                ButtonVariant::Primary,
                true,
                palette,
            )
            .clicked()
            {
                tools.dup_roots = tools
                    .dup_roots_text
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .collect();
                actions.push(UiAction::StartDuplicateScan {
                    roots: tools.dup_roots.clone(),
                    min_size_kb: tools.dup_min_size_kb,
                });
            }
        });

        if !tools.dup_groups.is_empty() {
            ui.add_space(6.0);
            let total_wasted: u64 = tools
                .dup_groups
                .iter()
                .map(|g| g.file_size * g.entries.len().saturating_sub(1) as u64)
                .sum();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "dup.wasted"),
                        format_bytes(total_wasted)
                    ))
                    .strong()
                    .color(palette.warning),
                );
                ui.separator();
                let keep_first_lbl = match lang {
                    Language::En => "Keep First / Select Rest",
                    Language::Tr => "İlkini Koru / Diğerlerini Seç",
                };
                if modern_button_small(ui, keep_first_lbl, ButtonVariant::Secondary, true, palette).clicked() {
                    tools.dup_selected.clear();
                    for g in &tools.dup_groups {
                        for entry in g.entries.iter().skip(1) {
                            tools.dup_selected.insert(entry.path.clone());
                        }
                    }
                }
                if modern_button_small(
                    ui,
                    tr(lang, "dup.keep_oldest"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::DuplicateSelectKeepOldest);
                }
                if modern_button_small(
                    ui,
                    tr(lang, "dup.keep_newest"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::DuplicateSelectKeepNewest);
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let sel_count = tools.dup_selected.len();
                        if ui
                            .add_enabled(
                                sel_count > 0,
                                egui::Button::new(
                                    RichText::new(format!(
                                        "{} ({sel_count})",
                                        tr(lang, "dup.trash_selected")
                                    ))
                                    .color(if sel_count > 0 {
                                        palette.error
                                    } else {
                                        palette.text_muted
                                    }),
                                ),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::TrashSelectedDuplicates);
                        }
                    });
                });
            }
        });

    ui.add_space(6.0);

    if tools.dup_groups.is_empty() {
        ui.centered_and_justified(|ui| {
            let empty_lbl = match lang {
                Language::En => "No duplicate groups yet. Click 'Find Duplicates' to scan.",
                Language::Tr => "Henüz yinelenen dosya grubu yok. Taramak için 'Yinelenenleri Bul'a tıklayın.",
            };
            ui.label(RichText::new(empty_lbl).color(palette.text_muted));
        });
        return;
    }

    ScrollArea::vertical()
        .id_salt("velofm_duplicates_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (idx, group) in tools.dup_groups.iter().enumerate() {
                let wasted = group.file_size * group.entries.len().saturating_sub(1) as u64;
                let short_hash = &group.blake3_hex[..group.blake3_hex.len().min(12)];
                let header = format!(
                    "#{} — {} × {} ({}: {})  [BLAKE3: {}]",
                    idx + 1,
                    group.entries.len(),
                    format_bytes(group.file_size),
                    tr(lang, "dup.wasted"),
                    format_bytes(wasted),
                    short_hash
                );
                egui::CollapsingHeader::new(
                    RichText::new(header).strong().color(palette.text_primary),
                )
                .id_salt(("velofm_dup_group", idx, &group.blake3_hex))
                .default_open(idx < 10)
                .show(ui, |ui| {
                    for entry in &group.entries {
                        let p = &entry.path;
                        let mut checked = tools.dup_selected.contains(p);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    tools.dup_selected.insert(p.clone());
                                } else {
                                    tools.dup_selected.remove(p);
                                }
                                actions.push(UiAction::ToggleDuplicateSelect(p.clone()));
                            }
                            ui.label(
                                RichText::new(p.display().to_string())
                                    .monospace()
                                    .small()
                                    .color(if checked {
                                        palette.error
                                    } else {
                                        palette.text_primary
                                    }),
                            );
                        });
                    }
                });
            }
        });
}

// ============================================================================
// 5. Dual-Pane Directory Diff & Sync
// ============================================================================

fn render_dir_diff_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    left_pane: &PaneState,
    right_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let left_path = &left_pane.current_tab().path;
    let right_path = &right_pane.current_tab().path;

    let filter_id = Id::new("velofm_diff_ui_filters");
    let mut filters = ui
        .ctx()
        .data(|d| d.get_temp::<DiffUiFilters>(filter_id))
        .unwrap_or_default();

    full_width_card(ui, None, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("L: {}", left_path.display())).monospace().small());
            ui.label(RichText::new("⇄").color(palette.accent));
            ui.label(RichText::new(format!("R: {}", right_path.display())).monospace().small());
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut tools.diff_recursive, tr(lang, "diff.recursive"));
            ui.checkbox(&mut tools.diff_verify_hash, tr(lang, "diff.verify_hash"));
            if tools.diff_running {
                ui.spinner();
            } else if modern_button_small(
                ui,
                tr(lang, "diff.compare"),
                ButtonVariant::Primary,
                true,
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::StartDirDiff {
                    recursive: tools.diff_recursive,
                    verify_hash: tools.diff_verify_hash,
                });
            }

            ui.separator();
            ui.checkbox(&mut filters.show_left_only, tr(lang, "diff.left_only"));
            ui.checkbox(&mut filters.show_right_only, tr(lang, "diff.right_only"));
            ui.checkbox(&mut filters.show_newer_left, tr(lang, "diff.newer_left"));
            ui.checkbox(&mut filters.show_newer_right, tr(lang, "diff.newer_right"));
            ui.checkbox(&mut filters.show_different, tr(lang, "diff.different"));
            ui.checkbox(&mut filters.show_same, tr(lang, "diff.same"));
        });

        if !tools.diff_items.is_empty() {
            let (mut c_lo, mut c_ro, mut c_nl, mut c_nr, mut c_diff, mut c_same) =
                (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
            for item in &tools.diff_items {
                match item.status {
                    DiffStatus::LeftOnly => c_lo += 1,
                    DiffStatus::RightOnly => c_ro += 1,
                    DiffStatus::NewerLeft => c_nl += 1,
                    DiffStatus::NewerRight => c_nr += 1,
                    DiffStatus::Different => c_diff += 1,
                    DiffStatus::Same => c_same += 1,
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (count, label, col) in [
                    (c_lo, tr(lang, "diff.left_only"), palette.info),
                    (c_ro, tr(lang, "diff.right_only"), palette.accent),
                    (c_nl, tr(lang, "diff.newer_left"), palette.success),
                    (c_nr, tr(lang, "diff.newer_right"), palette.warning),
                    (c_diff, tr(lang, "diff.different"), palette.error),
                    (c_same, tr(lang, "diff.same"), palette.text_muted),
                ] {
                    egui::Frame::new()
                        .fill(with_alpha(col, 24))
                        .stroke(Stroke::new(1.0_f32, with_alpha(col, 90)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("{label}: {count}")).small().strong().color(col));
                        });
                }
            });
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let sel: Vec<String> = filters.selected.iter().cloned().collect();
            if modern_button_small(
                ui,
                tr(lang, "diff.sync_lr"),
                ButtonVariant::Primary,
                !sel.is_empty(),
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::SyncDiffItems {
                    left_to_right: true,
                    items: sel.clone(),
                });
            }
            if modern_button_small(
                ui,
                tr(lang, "diff.sync_rl"),
                ButtonVariant::Secondary,
                !sel.is_empty(),
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::SyncDiffItems {
                    left_to_right: false,
                    items: sel,
                });
            }
            if modern_button_small(
                ui,
                tr(lang, "action.select_all"),
                ButtonVariant::Ghost,
                true,
                palette,
            )
            .clicked()
            {
                for item in &tools.diff_items {
                    if item.status != DiffStatus::Same {
                        filters.selected.insert(item.relative_path.clone());
                    }
                }
            }
            if modern_button_small(
                ui,
                tr(lang, "action.clear_selection"),
                ButtonVariant::Ghost,
                true,
                palette,
            )
            .clicked()
            {
                filters.selected.clear();
            }
        });
    });

    ui.add_space(6.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            if tools.diff_items.is_empty() && !tools.diff_running {
                ui.centered_and_justified(|ui| {
                    let hint = match lang {
                        Language::En => "Click 'Compare Folders' to inspect differences between left and right panes.",
                        Language::Tr => "Sol ve sağ panellerdeki farkları görmek için 'Klasörleri Karşılaştır'a tıklayın.",
                    };
                    ui.label(RichText::new(hint).color(palette.text_muted));
                });
                return;
            }
            ScrollArea::both()
                .id_salt("velofm_dir_diff_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("velofm_dir_diff_grid")
                        .num_columns(5)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("");
                            ui.label(RichText::new(tr(lang, "col.name")).strong());
                            ui.label(RichText::new(tr(lang, "rename.status")).strong());
                            let (left_sz_lbl, right_sz_lbl) = match lang {
                                Language::En => ("Left Size", "Right Size"),
                                Language::Tr => ("Sol Boyut", "Sağ Boyut"),
                            };
                            ui.label(RichText::new(left_sz_lbl).strong());
                            ui.label(RichText::new(right_sz_lbl).strong());
                            ui.end_row();

                            for item in &tools.diff_items {
                                let visible = match item.status {
                                    DiffStatus::Same => filters.show_same,
                                    DiffStatus::LeftOnly => filters.show_left_only,
                                    DiffStatus::RightOnly => filters.show_right_only,
                                    DiffStatus::NewerLeft => filters.show_newer_left,
                                    DiffStatus::NewerRight => filters.show_newer_right,
                                    DiffStatus::Different => filters.show_different,
                                };
                                if !visible {
                                    continue;
                                }

                                let mut checked = filters.selected.contains(&item.relative_path);
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        filters.selected.insert(item.relative_path.clone());
                                    } else {
                                        filters.selected.remove(&item.relative_path);
                                    }
                                }

                                let color = match item.status {
                                    DiffStatus::Same => palette.text_muted,
                                    DiffStatus::LeftOnly => palette.info,
                                    DiffStatus::RightOnly => palette.accent,
                                    DiffStatus::NewerLeft => palette.success,
                                    DiffStatus::NewerRight => palette.warning,
                                    DiffStatus::Different => palette.error,
                                };
                                let status_str = tr(lang, item.status.i18n_key());

                                ui.label(
                                    RichText::new(&item.relative_path).color(palette.text_primary),
                                );
                                ui.label(RichText::new(status_str).small().strong().color(color));
                                ui.label(
                                    RichText::new(
                                        item.left_size
                                            .map(format_bytes)
                                            .unwrap_or_else(|| "--".to_string()),
                                    )
                                    .small()
                                    .color(palette.text_secondary),
                                );
                                ui.label(
                                    RichText::new(
                                        item.right_size
                                            .map(format_bytes)
                                            .unwrap_or_else(|| "--".to_string()),
                                    )
                                    .small()
                                    .color(palette.text_secondary),
                                );
                                ui.end_row();
                            }
                        });
                });
        });

    ui.ctx().data_mut(|d| d.insert_temp(filter_id, filters));
}

// ============================================================================
// 6. Archive Manager
// ============================================================================

fn render_archive_panel(
    ui: &mut Ui,
    tools: &mut PowerToolState,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let tab = active_pane.current_tab();

    if tools.archive_extract_dest.as_os_str().is_empty() {
        tools.archive_extract_dest = tab.path.clone();
    }

    let state_id = Id::new("velofm_archive_ui_state");
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<ArchiveUiState>(state_id))
        .unwrap_or_else(|| ArchiveUiState {
            last_synced_archive: tools.archive_path.clone(),
            open_archive_input: tools
                .archive_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            create_zip_dest: tab.path.join("archive.zip").display().to_string(),
            create_zip_open: false,
        });

    // Sync open_archive_input whenever tools.archive_path changes externally (e.g. context menu)
    if state.last_synced_archive != tools.archive_path {
        state.last_synced_archive = tools.archive_path.clone();
        state.open_archive_input = tools
            .archive_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        tools.archive_selected.clear();
    }

    let mut dest_str = tools.archive_extract_dest.display().to_string();

    full_width_card(ui, None, palette, |ui| {
            // Row 1: Archive path + browse quick archives + Create ZIP toggle
            ui.horizontal_wrapped(|ui| {
                let archive_lbl = match lang {
                    Language::En => "Archive (.zip):",
                    Language::Tr => "Arşiv (.zip):",
                };
                ui.label(archive_lbl);
                modern_text_edit(
                    ui,
                    &mut state.open_archive_input,
                    "C:\\path\\to\\file.zip",
                    280.0,
                    false,
                    palette,
                );
                if modern_button_small(
                    ui,
                    tr(lang, "action.open"),
                    ButtonVariant::Primary,
                    !state.open_archive_input.trim().is_empty(),
                    palette,
                )
                .clicked()
                {
                    let chosen = PathBuf::from(state.open_archive_input.trim());
                    state.last_synced_archive = Some(chosen.clone());
                    actions.push(UiAction::OpenArchive(chosen));
                }

                // Quick browse dropdown for .zip files in active tab
                let tab_zips: Vec<PathBuf> = tab
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir() && e.extension.eq_ignore_ascii_case("zip"))
                    .take(20)
                    .map(|e| e.path.clone())
                    .collect();
                if !tab_zips.is_empty() {
                    ui.menu_button(tr(lang, "archive.choose_zip"), |ui| {
                        for zp in tab_zips {
                            let label = zp
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| zp.display().to_string());
                            if ui.button(label).clicked() {
                                state.open_archive_input = zp.display().to_string();
                                state.last_synced_archive = Some(zp.clone());
                                actions.push(UiAction::OpenArchive(zp));
                                ui.close_menu();
                            }
                        }
                    });
                }

                if modern_button_small(
                    ui,
                    tr(lang, "archive.create"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    state.create_zip_open = !state.create_zip_open;
                    if state.create_zip_open && state.create_zip_dest.trim().is_empty() {
                        state.create_zip_dest = tab.path.join("archive.zip").display().to_string();
                    }
                }
            });

            if state.create_zip_open {
                ui.add_space(4.0);
                ui.separator();
                let selected_sources: Vec<PathBuf> = tab.selected.iter().cloned().collect();
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(lang, "archive.filename_prompt"));
                    modern_text_edit(
                        ui,
                        &mut state.create_zip_dest,
                        "archive.zip",
                        280.0,
                        false,
                        palette,
                    );
                    ui.label(
                        RichText::new(format!(
                            "({} {})",
                            selected_sources.len(),
                            tr(lang, "status.selected")
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                    if modern_button_small(
                        ui,
                        tr(lang, "modal.create"),
                        ButtonVariant::Primary,
                        !selected_sources.is_empty() && !state.create_zip_dest.trim().is_empty(),
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::CreateArchive {
                            sources: selected_sources,
                            dest_zip: PathBuf::from(state.create_zip_dest.trim()),
                        });
                        state.create_zip_open = false;
                    }
                });
            }

            ui.add_space(4.0);
            // Row 2: Destination + quick folder browse presets + overwrite policy + extract actions
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(lang, "archive.extract_to"));
                if modern_text_edit(ui, &mut dest_str, "", 250.0, false, palette).changed() {
                    tools.archive_extract_dest = PathBuf::from(dest_str.trim());
                }

                // Destination folder browse presets
                ui.menu_button(tr(lang, "archive.choose_dest"), |ui| {
                    if ui.button(tab.path.display().to_string()).clicked() {
                        tools.archive_extract_dest = tab.path.clone();
                        ui.close_menu();
                    }
                    if let Some(archive) = &tools.archive_path {
                        if let Some(parent) = archive.parent() {
                            if ui.button(format!("{} ({})", tr(lang, "archive.extract_here"), parent.display())).clicked() {
                                tools.archive_extract_dest = parent.to_path_buf();
                                ui.close_menu();
                            }
                            let stem = archive
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "extracted".to_string());
                            let sub = parent.join(stem);
                            if ui.button(format!("{} ({})", tr(lang, "archive.extract_subdir"), sub.display())).clicked() {
                                tools.archive_extract_dest = sub;
                                ui.close_menu();
                            }
                        }
                    }
                    let (pinned, known) = {
                        let shared = shared_state(ui.ctx());
                        let g = shared.lock().unwrap();
                        (g.quick_jump_pinned.clone(), g.quick_jump_known.clone())
                    };
                    if !pinned.is_empty() || !known.is_empty() {
                        ui.separator();
                        for (lbl, p) in pinned.into_iter().chain(known).take(10) {
                            let disp = if lbl.starts_with("folder.") {
                                tr(lang, &lbl).to_string()
                            } else {
                                lbl
                            };
                            if ui.button(format!("{disp} ({})", p.display())).clicked() {
                                tools.archive_extract_dest = p;
                                ui.close_menu();
                            }
                        }
                    }
                });

                ui.label(tr(lang, "archive.overwrite_policy"));
                egui::ComboBox::from_id_salt("velofm_archive_overwrite_combo")
                    .selected_text(tr(lang, tools.archive_overwrite_policy.i18n_key()))
                    .show_ui(ui, |ui| {
                        for policy in ConflictPolicy::ALL {
                            ui.selectable_value(
                                &mut tools.archive_overwrite_policy,
                                policy,
                                tr(lang, policy.i18n_key()),
                            );
                        }
                    });

                if let Some(archive) = &tools.archive_path {
                    if ui
                        .button(
                            RichText::new(tr(lang, "archive.extract_all"))
                                .strong()
                                .color(palette.accent),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::ExtractArchive {
                            archive: archive.clone(),
                            dest: tools.archive_extract_dest.clone(),
                            selected: None,
                        });
                    }
                    let sel_count = tools.archive_selected.len();
                    let extract_sel_lbl = match lang {
                        Language::En => "Extract Selected",
                        Language::Tr => "Seçilenleri Çıkar",
                    };
                    if ui
                        .add_enabled(
                            sel_count > 0,
                            egui::Button::new(format!("{extract_sel_lbl} ({sel_count})")),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::ExtractArchive {
                            archive: archive.clone(),
                            dest: tools.archive_extract_dest.clone(),
                            selected: Some(tools.archive_selected.iter().cloned().collect()),
                        });
                    }
                }
            });

            if !tools.archive_entries.is_empty() {
                ui.add_space(4.0);
                // Row 3: Search filter + Select All / Clear Selection
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut tools.archive_filter)
                            .desired_width(240.0)
                            .hint_text(tr(lang, "archive.filter_placeholder")),
                    );
                    if !tools.archive_filter.is_empty() && ui.small_button("×").clicked() {
                        tools.archive_filter.clear();
                    }
                    let filter_lower = tools.archive_filter.trim().to_ascii_lowercase();
                    if ui.small_button(tr(lang, "archive.select_all")).clicked() {
                        for entry in &tools.archive_entries {
                            if filter_lower.is_empty()
                                || entry.name.to_ascii_lowercase().contains(&filter_lower)
                            {
                                tools.archive_selected.insert(entry.name.clone());
                            }
                        }
                    }
                    if ui
                        .small_button(tr(lang, "archive.clear_selection"))
                        .clicked()
                    {
                        tools.archive_selected.clear();
                    }
                });
            }
        });

    ui.add_space(6.0);

    if tools.archive_entries.is_empty() {
        ui.centered_and_justified(|ui| {
            let empty_lbl = match lang {
                Language::En => "Open a .zip archive or select files and click 'Create ZIP'.",
                Language::Tr => "Bir .zip arşivi açın veya dosyaları seçip 'ZIP Oluştur'a tıklayın.",
            };
            ui.label(RichText::new(empty_lbl).color(palette.text_muted));
        });
    } else {
        let filter_lower = tools.archive_filter.trim().to_ascii_lowercase();
        egui::Frame::new()
            .fill(palette.bg_primary)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ScrollArea::both()
                    .id_salt("velofm_archive_entries_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("velofm_archive_entries_grid")
                            .num_columns(5)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("");
                                ui.label(RichText::new(tr(lang, "col.name")).strong());
                                let (uncomp_lbl, comp_lbl, ratio_lbl) = match lang {
                                    Language::En => ("Uncompressed", "Compressed", "Ratio"),
                                    Language::Tr => ("Açık Boyut", "Sıkıştırılmış", "Oran"),
                                };
                                ui.label(RichText::new(uncomp_lbl).strong());
                                ui.label(RichText::new(comp_lbl).strong());
                                ui.label(RichText::new(ratio_lbl).strong());
                                ui.end_row();

                                for entry in &tools.archive_entries {
                                    if !filter_lower.is_empty()
                                        && !entry.name.to_ascii_lowercase().contains(&filter_lower)
                                    {
                                        continue;
                                    }
                                    let mut checked = tools.archive_selected.contains(&entry.name);
                                    if ui.checkbox(&mut checked, "").changed() {
                                        if checked {
                                            tools.archive_selected.insert(entry.name.clone());
                                        } else {
                                            tools.archive_selected.remove(&entry.name);
                                        }
                                    }
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        if entry.is_dir {
                                            let (icon_r, _) = ui.allocate_exact_size(
                                                Vec2::splat(13.0),
                                                Sense::hover(),
                                            );
                                            paint_folder_icon(
                                                ui.painter(),
                                                icon_r,
                                                palette.accent,
                                                palette.border,
                                            );
                                        }
                                        ui.label(
                                            RichText::new(&entry.name).color(if entry.is_dir {
                                                palette.accent
                                            } else {
                                                palette.text_primary
                                            }),
                                        );
                                    });
                                    ui.label(format_bytes(entry.uncompressed_size));
                                    ui.label(format_bytes(entry.compressed_size));
                                    let ratio = if entry.uncompressed_size > 0 {
                                        format!(
                                            "{:.0}%",
                                            100.0
                                                - (entry.compressed_size as f64
                                                    / entry.uncompressed_size as f64
                                                    * 100.0)
                                        )
                                    } else {
                                        "--".to_string()
                                    };
                                    ui.label(RichText::new(ratio).color(palette.text_muted));
                                    ui.end_row();
                                }
                            });
                    });
            });
    }

    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
}

// ============================================================================
// 7. Quick Folder Jump (Ctrl+G) & Staging File Shelf (Ctrl+B)
// ============================================================================

fn render_quick_jump_panel(
    ui: &mut Ui,
    active_pane: &PaneState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let query_id = Id::new("velofm_quick_jump_query");
    let sel_id = Id::new("velofm_quick_jump_sel");
    let input_id = Id::new("velofm_quick_jump_input");

    let mut query = ui
        .ctx()
        .data(|d| d.get_temp::<String>(query_id))
        .unwrap_or_default();
    let mut selected = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(sel_id))
        .unwrap_or(0);

    let (pinned, known, drives, recent) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        (
            g.quick_jump_pinned.clone(),
            g.quick_jump_known.clone(),
            g.quick_jump_drives.clone(),
            g.quick_jump_recent.clone(),
        )
    };

    #[derive(Clone, Copy)]
    enum JumpKind {
        Pinned,
        Known,
        Drive,
        Recent,
    }

    let mut items: Vec<(JumpKind, &'static str, String, PathBuf)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for (lbl, p) in pinned {
        if seen.insert(p.clone()) {
            items.push((JumpKind::Pinned, tr(lang, "sidebar.pinned"), lbl, p));
        }
    }
    for (lbl, p) in known {
        if seen.insert(p.clone()) {
            let disp = if lbl.starts_with("folder.") {
                tr(lang, &lbl).to_string()
            } else {
                lbl
            };
            items.push((JumpKind::Known, tr(lang, "sidebar.quick_access"), disp, p));
        }
    }
    for (lbl, p) in drives {
        if seen.insert(p.clone()) {
            items.push((JumpKind::Drive, tr(lang, "sidebar.drive_fallback"), lbl, p));
        }
    }
    for p in recent {
        if seen.insert(p.clone()) {
            let lbl = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| p.display().to_string());
            let recent_lbl = match lang {
                Language::En => "RECENT",
                Language::Tr => "SON ZİYARET",
            };
            items.push((JumpKind::Recent, recent_lbl, lbl, p));
        }
    }

    let q_lower = query.trim().to_ascii_lowercase();
    let filtered: Vec<&(JumpKind, &'static str, String, PathBuf)> = items
        .iter()
        .filter(|(_, cat, lbl, p)| {
            if q_lower.is_empty() {
                return true;
            }
            lbl.to_ascii_lowercase().contains(&q_lower)
                || cat.to_ascii_lowercase().contains(&q_lower)
                || p.to_string_lossy().to_ascii_lowercase().contains(&q_lower)
        })
        .collect();

    if !filtered.is_empty() {
        selected = selected.min(filtered.len() - 1);
    } else {
        selected = 0;
    }

    let (up, down, enter) = ui.ctx().input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
        )
    });
    if up && !filtered.is_empty() {
        selected = if selected == 0 {
            filtered.len() - 1
        } else {
            selected - 1
        };
    } else if down && !filtered.is_empty() {
        selected = (selected + 1) % filtered.len();
    }

    let hint_txt = match lang {
        Language::En => "Type folder name or path to jump...",
        Language::Tr => "Atlamak için klasör adı veya yol yazın...",
    };
    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::new(1.2_f32, palette.accent))
        .corner_radius(CornerRadius::same(palette.input_radius().max(6)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (sr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_search_icon(ui.painter(), sr, palette.accent);
                let clear_reserve = if query.is_empty() { 4.0 } else { 26.0 };
                let edit = egui::TextEdit::singleline(&mut query)
                    .id(input_id)
                    .frame(false)
                    .desired_width((ui.available_width() - clear_reserve).max(120.0))
                    .hint_text(hint_txt);
                let resp = ui.add(edit);
                resp.request_focus();
                if resp.changed() {
                    selected = 0;
                }
                if !query.is_empty()
                    && modern_button_small(ui, "×", ButtonVariant::Ghost, true, palette).clicked()
                {
                    query.clear();
                    selected = 0;
                }
            });
        });
    ui.add_space(6.0);

    let mut chosen: Option<PathBuf> = None;
    let ctrl_held = ui.ctx().input(|i| i.modifiers.ctrl);

    ScrollArea::vertical()
        .id_salt("velofm_quick_jump_scroll")
        .max_height((ui.available_height() - 34.0).max(160.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if filtered.is_empty() {
                ui.label(
                    RichText::new(tr(lang, "palette.empty")).color(palette.text_muted),
                );
            } else {
                for (idx, (kind, cat, lbl, p)) in filtered.iter().enumerate() {
                    let is_sel = idx == selected;
                    let (cat_col, row_icon_col) = match kind {
                        JumpKind::Pinned => (palette.accent, palette.accent),
                        JumpKind::Known => (palette.info, palette.info),
                        JumpKind::Drive => (palette.success, palette.success),
                        JumpKind::Recent => (palette.warning, palette.text_secondary),
                    };
                    let frame = egui::Frame::new()
                        .fill(if is_sel {
                            palette.bg_selected
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if is_sel {
                            Stroke::new(1.0_f32, with_alpha(palette.accent, 120))
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 5));
                    let r = frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                match kind {
                                    JumpKind::Pinned => paint_pin_icon(ui.painter(), ir, row_icon_col),
                                    JumpKind::Drive => paint_drive_icon(
                                        ui.painter(),
                                        ir,
                                        crate::model::DriveKind::Fixed,
                                        palette,
                                    ),
                                    JumpKind::Known | JumpKind::Recent => paint_folder_icon(
                                        ui.painter(),
                                        ir,
                                        row_icon_col,
                                        palette.border,
                                    ),
                                }
                                egui::Frame::new()
                                    .fill(with_alpha(cat_col, 26))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(6, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(*cat).small().strong().color(cat_col));
                                    });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(lbl).strong().color(palette.text_primary),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(p.display().to_string())
                                                .small()
                                                .monospace()
                                                .color(palette.text_muted),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if is_sel && (up || down) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        chosen = Some(p.clone());
                    }
                }
            }
        });

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let footer = match lang {
            Language::En => "Enter: Open  •  Ctrl+Enter: New Tab  •  ↑↓: Navigate  •  Esc: Close",
            Language::Tr => "Enter: Aç  •  Ctrl+Enter: Yeni Sekme  •  ↑↓: Gezin  •  Esc: Kapat",
        };
        ui.label(RichText::new(footer).small().color(palette.text_muted));
    });

    if enter && !filtered.is_empty() {
        chosen = Some(filtered[selected].3.clone());
    }

    if let Some(target) = chosen {
        if ctrl_held {
            actions.push(UiAction::OpenInNewTab {
                pane_id: active_pane.id,
                path: target,
            });
        } else {
            actions.push(UiAction::Navigate {
                pane_id: active_pane.id,
                path: target,
            });
        }
        query.clear();
        selected = 0;
        actions.push(UiAction::CloseTool);
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(query_id, query);
        d.insert_temp(sel_id, selected);
    });
}

/// Renders the collapsible cross-folder Staging File Shelf bar above the status bar.
/// Supports dropping files onto the shelf to stage them, and dragging chips out to panes/folders.
pub fn render_file_shelf_bar(
    ui: &mut Ui,
    active_pane_id: usize,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = snap.palette;
    let lang = snap.lang;
    let items = {
        let shared = shared_state(ui.ctx());
        let list = shared.lock().unwrap().shelf_items.clone();
        list
    };

    let bar_rect = ui.available_rect_before_wrap();

    // Drop-to-add onto File Shelf
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        if payload.source_pane_id != usize::MAX && ui.rect_contains_pointer(bar_rect) {
            ui.painter().rect_filled(
                bar_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(
                    palette.accent.r(),
                    palette.accent.g(),
                    palette.accent.b(),
                    28,
                ),
            );
            ui.painter().rect_stroke(
                bar_rect,
                CornerRadius::same(4),
                Stroke::new(1.5_f32, palette.accent),
                egui::StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                actions.push(UiAction::ShelfAdd(payload.paths.clone()));
            }
        }
    }

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let header_lbl = RichText::new(format!("{} ({}):", tr(lang, "tool.shelf"), items.len()))
            .small()
            .strong()
            .color(palette.accent);
        let header_resp = ui.add(egui::Label::new(header_lbl).sense(Sense::click_and_drag()));
        if header_resp.drag_started() && !items.is_empty() {
            DragAndDrop::set_payload(
                ui.ctx(),
                DragPathsPayload {
                    source_pane_id: usize::MAX,
                    paths: items.clone(),
                },
            );
        }

        if items.is_empty() {
            ui.label(
                RichText::new(tr(lang, "shelf.empty"))
                    .small()
                    .color(palette.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("×").clicked() {
                    actions.push(UiAction::ShelfToggle);
                }
            });
        } else {
            ScrollArea::horizontal()
                .id_salt("velofm_shelf_scroll")
                .max_width((ui.available_width() - 340.0).max(120.0))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for p in &items {
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| p.display().to_string());
                            let chip_frame = egui::Frame::new()
                                .fill(palette.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(6, 2));
                            let inner = chip_frame.show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let lbl_resp = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(&name)
                                                    .small()
                                                    .color(palette.text_primary),
                                            )
                                            .selectable(false)
                                            .sense(Sense::click_and_drag()),
                                        )
                                        .on_hover_text(p.display().to_string());
                                    if lbl_resp.drag_started() {
                                        DragAndDrop::set_payload(
                                            ui.ctx(),
                                            DragPathsPayload {
                                                source_pane_id: usize::MAX,
                                                paths: vec![p.clone()],
                                            },
                                        );
                                    }
                                    if ui.small_button("×").clicked() {
                                        actions.push(UiAction::ShelfRemove(p.clone()));
                                    }
                                });
                            });
                            let chip_resp = inner.response.interact(Sense::drag());
                            if chip_resp.drag_started() {
                                DragAndDrop::set_payload(
                                    ui.ctx(),
                                    DragPathsPayload {
                                        source_pane_id: usize::MAX,
                                        paths: vec![p.clone()],
                                    },
                                );
                            }
                        }
                    });
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if modern_button_small(ui, "×", ButtonVariant::Ghost, true, palette).clicked() {
                    actions.push(UiAction::ShelfToggle);
                }
                if modern_button_small(
                    ui,
                    tr(lang, "shelf.clear"),
                    ButtonVariant::Ghost,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::ShelfClear);
                }
                if modern_button_small(
                    ui,
                    tr(lang, "shelf.zip_here"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::ShelfZipHere(active_pane_id));
                }
                if modern_button_small(
                    ui,
                    tr(lang, "shelf.move_here"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::ShelfMoveAllHere(active_pane_id));
                }
                if modern_button_small(
                    ui,
                    tr(lang, "shelf.copy_here"),
                    ButtonVariant::Primary,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::ShelfCopyAllHere(active_pane_id));
                }
            });
        }
    });

    actions
}
