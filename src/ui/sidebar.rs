use crate::model::{format_bytes, tr, DriveInfo, TagColor, WorkspaceSnapshot};
use crate::ui::icons::{paint_drive_icon, paint_folder_icon, paint_tag_dot};
use crate::ui::{shared_state, DragPathsPayload, UiAction, UiContextSnapshot};
use egui::{Align, Color32, CornerRadius, DragAndDrop, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Renders the left navigation sidebar (Quick Access, Pinned, Drives, Directory Tree, Tags, Workspaces, Recycle Bin).
pub fn render_sidebar(
    ui: &mut egui::Ui,
    known_folders: &[(String, PathBuf)],
    drives: &[DriveInfo],
    pinned: &[crate::model::PinnedItem],
    workspaces: &[WorkspaceSnapshot],
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;
    let pane_id = snap.active_pane;

    let (collapsed, active_tag_filter, expanded, children_map, loading_set) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        (
            g.sidebar_collapsed,
            g.active_tag_filter,
            g.tree_expanded.clone(),
            g.tree_children.clone(),
            g.tree_loading.clone(),
        )
    };

    if collapsed {
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            if ui
                .button("»")
                .on_hover_text(tr(lang, "sidebar.quick_access"))
                .clicked()
            {
                let shared = shared_state(ui.ctx());
                shared.lock().unwrap().sidebar_collapsed = false;
            }
            ui.separator();
            for (key, path) in known_folders.iter().take(6) {
                let short = tr(lang, match key.as_str() {
                    "folder.desktop" => "folder.desktop",
                    "folder.downloads" => "folder.downloads",
                    "folder.documents" => "folder.documents",
                    "folder.pictures" => "folder.pictures",
                    "folder.music" => "folder.music",
                    "folder.videos" => "folder.videos",
                    _ => "folder.home",
                });
                let ch = short.chars().next().unwrap_or('F').to_string();
                if ui.button(ch).on_hover_text(short).clicked() {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: path.clone(),
                    });
                }
            }
            ui.separator();
            for d in drives {
                if ui.button(&d.letter).on_hover_text(d.path.display().to_string()).clicked() {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: d.path.clone(),
                    });
                }
            }
        });
        return actions;
    }

    // Top collapse header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(lang, "sidebar.quick_access"))
                .small()
                .strong()
                .color(p.text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("«").small().color(p.text_muted))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                )
                .clicked()
            {
                let shared = shared_state(ui.ctx());
                shared.lock().unwrap().sidebar_collapsed = true;
            }
        });
    });

    ScrollArea::vertical()
        .id_salt("velofm_sidebar_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. Known Folders
            for (key, path) in known_folders {
                let label = known_folder_label(lang, key);
                if sidebar_folder_row(ui, label, p.accent, p) {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: path.clone(),
                    });
                }
            }

            ui.add_space(6.0);

            // 2. Pinned Folders (supports drop-to-pin)
            section_header(ui, tr(lang, "sidebar.pinned"), p);
            let pinned_drop_zone = ui.vertical(|ui| {
                if pinned.is_empty() {
                    ui.label(
                        RichText::new(tr(lang, "sidebar.empty_pinned"))
                            .small()
                            .color(p.text_muted),
                    );
                } else {
                    for item in pinned {
                        ui.horizontal(|ui| {
                            let avail = (ui.available_width() - 24.0).max(60.0);
                            ui.allocate_ui(Vec2::new(avail, 22.0), |ui| {
                                if sidebar_folder_row(ui, &item.label, p.info, p) {
                                    actions.push(UiAction::Navigate {
                                        pane_id,
                                        path: item.path.clone(),
                                    });
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×").small().color(p.text_muted),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .on_hover_text(tr(lang, "action.unpin"))
                                    .clicked()
                                {
                                    actions.push(UiAction::UnpinFolder(item.path.clone()));
                                }
                            });
                        });
                    }
                }
            });
            if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
                if pinned_drop_zone.response.hovered() {
                    ui.painter().rect_stroke(
                        pinned_drop_zone.response.rect,
                        CornerRadius::same(4),
                        Stroke::new(1.5_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    if ui.input(|i| i.pointer.any_released()) {
                        for path in &payload.paths {
                            if path.is_dir() {
                                actions.push(UiAction::PinFolder(path.clone()));
                            }
                        }
                    }
                }
            }

            ui.add_space(8.0);

            // 3. Drives / This PC
            section_header(ui, tr(lang, "sidebar.drives"), p);
            for drive in drives {
                if drive_row(ui, drive, p) {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: drive.path.clone(),
                    });
                }
            }

            ui.add_space(8.0);

            // 4. Lazy Expandable Directory Tree
            let tree_header = match lang {
                crate::model::Language::En => "DIRECTORY TREE",
                crate::model::Language::Tr => "KLASÖR AĞACI",
            };
            section_header(ui, tree_header, p);
            for drive in drives {
                render_tree_node(
                    ui,
                    &drive.path,
                    &format!("{} ({})", if drive.label.is_empty() { "Drive" } else { &drive.label }, drive.letter),
                    0,
                    pane_id,
                    &expanded,
                    &children_map,
                    &loading_set,
                    p,
                    &mut actions,
                );
            }

            ui.add_space(8.0);

            // 5. Color Tags Filter
            ui.horizontal(|ui| {
                section_header(ui, tr(lang, "sidebar.tags"), p);
                if active_tag_filter.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new(tr(lang, "tag.clear")).small().color(p.accent))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::FilterByTag(None));
                        }
                    });
                }
            });

            for tag in TagColor::ALL {
                let count = snap.tags.values().filter(|&&t| t == tag).count();
                let is_active = active_tag_filter == Some(tag);
                let label = tr(lang, tag.i18n_key());
                if tag_filter_row(ui, tag, label, count, is_active, p) {
                    let next = if is_active { None } else { Some(tag) };
                    actions.push(UiAction::FilterByTag(next));
                }
            }

            ui.add_space(8.0);

            // 6. Saved Workspaces
            ui.horizontal(|ui| {
                section_header(ui, tr(lang, "sidebar.workspaces"), p);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("+").strong().color(p.accent))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .on_hover_text(tr(lang, "sidebar.save_workspace"))
                        .clicked()
                    {
                        actions.push(UiAction::RequestSaveWorkspace);
                    }
                });
            });
            if workspaces.is_empty() {
                ui.label(
                    RichText::new(tr(lang, "sidebar.empty_workspaces"))
                        .small()
                        .color(p.text_muted),
                );
            } else {
                for ws in workspaces {
                    ui.horizontal(|ui| {
                        let avail = (ui.available_width() - 24.0).max(60.0);
                        ui.allocate_ui(Vec2::new(avail, 22.0), |ui| {
                            if ui
                                .selectable_label(false, RichText::new(format!("▤ {}", ws.name)).color(p.text_primary))
                                .clicked()
                            {
                                actions.push(UiAction::LoadWorkspace(ws.name.clone()));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("×").small().color(p.text_muted))
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::DeleteWorkspace(ws.name.clone()));
                            }
                        });
                    });
                }
            }

            ui.add_space(8.0);
            ui.separator();

            // 7. Recycle Bin Shortcut
            let rb_label = match lang {
                crate::model::Language::En => "Recycle Bin",
                crate::model::Language::Tr => "Geri Dönüşüm Kutusu",
            };
            let rb_resp = ui.selectable_label(false, RichText::new(format!("🗑 {rb_label}")).color(p.text_secondary));
            if rb_resp.clicked() {
                actions.push(UiAction::OpenRecycleBin);
            }
            rb_resp.context_menu(|ui| {
                if ui.button(tr(lang, "action.open")).clicked() {
                    actions.push(UiAction::OpenRecycleBin);
                    ui.close_menu();
                }
                let empty_label = match lang {
                    crate::model::Language::En => "Empty Recycle Bin",
                    crate::model::Language::Tr => "Geri Dönüşüm Kutusunu Boşalt",
                };
                if ui.button(RichText::new(empty_label).color(p.error)).clicked() {
                    actions.push(UiAction::EmptyRecycleBin);
                    ui.close_menu();
                }
            });
        });

    actions
}

fn section_header(ui: &mut egui::Ui, title: &str, p: &crate::ui::theme::ThemePalette) {
    ui.label(RichText::new(title).small().strong().color(p.text_muted));
}

fn sidebar_folder_row(
    ui: &mut egui::Ui,
    label: &str,
    icon_color: Color32,
    p: &crate::ui::theme::ThemePalette,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    paint_folder_icon(ui.painter(), icon_rect, icon_color, p.border);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        p.text_primary,
    );
    resp.clicked()
}

fn drive_row(
    ui: &mut egui::Ui,
    drive: &DriveInfo,
    p: &crate::ui::theme::ThemePalette,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 38.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
    }

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.top() + 5.0),
        Vec2::splat(16.0),
    );
    paint_drive_icon(ui.painter(), icon_rect, drive.kind, p);

    let title = if drive.label.is_empty() {
        format!("({})", drive.letter)
    } else {
        format!("{} ({})", drive.label, drive.letter)
    };
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.top() + 12.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );

    // Capacity progress bar
    let bar_rect = Rect::from_min_max(
        Pos2::new(icon_rect.right() + 6.0, rect.top() + 23.0),
        Pos2::new(rect.right() - 6.0, rect.top() + 28.0),
    );
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(2), p.bg_elevated);
    let frac = drive.used_fraction();
    if frac > 0.0 {
        let fill_w = (bar_rect.width() * frac).max(2.0);
        let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
        let bar_color = if frac > 0.92 {
            p.error
        } else if frac > 0.80 {
            p.warning
        } else {
            p.accent
        };
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(2), bar_color);
    }

    let cap_text = format!(
        "{} / {}",
        format_bytes(drive.free_bytes),
        format_bytes(drive.total_bytes)
    );
    resp.clone().on_hover_text(cap_text);
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn render_tree_node(
    ui: &mut egui::Ui,
    path: &Path,
    label: &str,
    depth: usize,
    pane_id: usize,
    expanded: &HashSet<PathBuf>,
    children_map: &HashMap<PathBuf, Vec<PathBuf>>,
    loading_set: &HashSet<PathBuf>,
    p: &crate::ui::theme::ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    if depth > 10 {
        return;
    }
    let is_expanded = expanded.contains(path);
    let indent = depth as f32 * 12.0;
    let desired = Vec2::new(ui.available_width(), 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }

    let chevron_rect = Rect::from_min_size(
        Pos2::new(rect.left() + indent + 2.0, rect.top() + 2.0),
        Vec2::splat(16.0),
    );
    let chevron_char = if is_expanded { "▾" } else { "▸" };
    ui.painter().text(
        chevron_rect.center(),
        egui::Align2::CENTER_CENTER,
        chevron_char,
        egui::FontId::proportional(11.0),
        p.text_muted,
    );

    let icon_rect = Rect::from_min_size(
        Pos2::new(chevron_rect.right() + 2.0, rect.center().y - 6.0),
        Vec2::splat(12.0),
    );
    paint_folder_icon(ui.painter(), icon_rect, Color32::from_rgb(0xE8, 0xB3, 0x49), p.border);

    ui.painter().text(
        Pos2::new(icon_rect.right() + 5.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );

    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if pos.x <= chevron_rect.right() + 2.0 {
                let shared = shared_state(ui.ctx());
                let mut g = shared.lock().unwrap();
                if is_expanded {
                    g.tree_expanded.remove(path);
                } else {
                    g.tree_expanded.insert(path.to_path_buf());
                    if !g.tree_children.contains_key(path) && !g.tree_loading.contains(path) {
                        g.tree_loading.insert(path.to_path_buf());
                        actions.push(UiAction::LoadTreeChildren(path.to_path_buf()));
                    }
                }
            } else {
                actions.push(UiAction::Navigate {
                    pane_id,
                    path: path.to_path_buf(),
                });
            }
        }
    }

    if is_expanded {
        if loading_set.contains(path) {
            ui.horizontal(|ui| {
                ui.add_space(indent + 22.0);
                ui.label(RichText::new("...").small().color(p.text_muted));
            });
        } else if let Some(children) = children_map.get(path) {
            for child in children.iter().take(60) {
                let child_name = child
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| child.display().to_string());
                render_tree_node(
                    ui,
                    child,
                    &child_name,
                    depth + 1,
                    pane_id,
                    expanded,
                    children_map,
                    loading_set,
                    p,
                    actions,
                );
            }
        }
    }
}

fn tag_filter_row(
    ui: &mut egui::Ui,
    tag: TagColor,
    label: &str,
    count: usize,
    active: bool,
    p: &crate::ui::theme::ThemePalette,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    paint_tag_dot(
        ui.painter(),
        Pos2::new(rect.left() + 11.0, rect.center().y),
        5.0,
        tag,
        p.border,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 23.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if active { p.text_primary } else { p.text_secondary },
    );
    if count > 0 {
        ui.painter().text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            egui::FontId::proportional(11.5),
            p.text_muted,
        );
    }
    resp.clicked()
}

fn known_folder_label(lang: crate::model::Language, key: &str) -> &'static str {
    match key {
        "folder.desktop" => tr(lang, "folder.desktop"),
        "folder.downloads" => tr(lang, "folder.downloads"),
        "folder.documents" => tr(lang, "folder.documents"),
        "folder.pictures" => tr(lang, "folder.pictures"),
        "folder.music" => tr(lang, "folder.music"),
        "folder.videos" => tr(lang, "folder.videos"),
        "folder.home" => tr(lang, "folder.home"),
        _ => tr(lang, "folder.home"),
    }
}
