use crate::model::{tr, ActiveTool, Language, ThemeKind, UiDensity, ViewMode};
use crate::ui::{shared_state, PaneState, UiAction, UiContextSnapshot};
use egui::{Align, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, RichText, Stroke, TextEdit, Vec2};
use std::path::{Component, Path, PathBuf};

/// Renders the top navigation, breadcrumb/address bar, and action toolbar.
pub fn render_toolbar(
    ui: &mut egui::Ui,
    active_pane: &mut PaneState,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;
    let pane_id = active_pane.id;

    let (focus_addr, focus_filter, autocomplete_pool) = {
        let shared = shared_state(ui.ctx());
        let mut guard = shared.lock().unwrap();
        let fa = if guard.focus_address_pane == Some(pane_id) {
            guard.focus_address_pane = None;
            true
        } else {
            false
        };
        let ff = if guard.focus_filter_pane == Some(pane_id) {
            guard.focus_filter_pane = None;
            true
        } else {
            false
        };
        (fa, ff, guard.autocomplete_paths.clone())
    };

    if focus_addr {
        active_pane.address_editing = true;
        active_pane.address_input = active_pane.current_tab().path.display().to_string();
    }

    let can_back = !active_pane.current_tab().back_history.is_empty();
    let can_forward = !active_pane.current_tab().forward_history.is_empty();
    let can_up = active_pane.current_tab().path.parent().is_some();

    let btn_h = (snap.density.toolbar_height() - 10.0).max(22.0);

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = match snap.density {
            UiDensity::Compact => 3.0,
            UiDensity::Default => 4.0,
            UiDensity::Comfortable => 6.0,
        };

        // 1. Navigation buttons
        if ui
            .add_enabled(can_back, egui::Button::new("◀").min_size(Vec2::new(btn_h, btn_h)))
            .on_hover_text(format!("{} (Alt+Left)", tr(lang, "nav.back")))
            .clicked()
        {
            actions.push(UiAction::NavigateBack(pane_id));
        }
        if ui
            .add_enabled(can_forward, egui::Button::new("▶").min_size(Vec2::new(btn_h, btn_h)))
            .on_hover_text(format!("{} (Alt+Right)", tr(lang, "nav.forward")))
            .clicked()
        {
            actions.push(UiAction::NavigateForward(pane_id));
        }
        if ui
            .add_enabled(can_up, egui::Button::new("▲").min_size(Vec2::new(btn_h, btn_h)))
            .on_hover_text(format!("{} (Alt+Up)", tr(lang, "nav.up")))
            .clicked()
        {
            actions.push(UiAction::NavigateUp(pane_id));
        }
        if ui
            .add(egui::Button::new("↻").min_size(Vec2::new(btn_h, btn_h)))
            .on_hover_text(format!("{} (F5 / Ctrl+R)", tr(lang, "nav.refresh")))
            .clicked()
        {
            actions.push(UiAction::RefreshPane(pane_id));
        }

        ui.separator();

        // Reserve space on the right for filter + controls, giving the breadcrumb bar flexible remaining width.
        let right_controls_width = match snap.density {
            UiDensity::Compact => 540.0,
            UiDensity::Default => 580.0,
            UiDensity::Comfortable => 640.0,
        };
        let bar_w = (ui.available_width() - right_controls_width).clamp(160.0, 900.0);

        // 2. Breadcrumb / Editable Address Bar
        let addr_id = Id::new(("velofm_addr_input", pane_id));
        let addr_frame = Frame::new()
            .fill(p.bg_primary)
            .stroke(Stroke::new(
                1.0_f32,
                if active_pane.address_editing {
                    p.accent
                } else {
                    p.border
                },
            ))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(6, 2));

        let addr_resp = addr_frame.show(ui, |ui| {
            ui.set_width(bar_w);
            ui.set_height(btn_h - 4.0);

            if active_pane.address_editing {
                let te = TextEdit::singleline(&mut active_pane.address_input)
                    .id(addr_id)
                    .frame(false)
                    .desired_width(bar_w - 28.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text(tr(lang, "nav.address_placeholder"));
                let resp = ui.add(te);
                if focus_addr {
                    resp.request_focus();
                }

                let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));

                if enter_pressed && resp.has_focus() {
                    let target = PathBuf::from(active_pane.address_input.trim());
                    active_pane.address_editing = false;
                    if !target.as_os_str().is_empty() {
                        actions.push(UiAction::Navigate {
                            pane_id,
                            path: target,
                        });
                    }
                } else if esc_pressed {
                    active_pane.address_editing = false;
                }

                // Autocomplete dropdown
                let query = active_pane.address_input.trim().to_ascii_lowercase();
                if resp.has_focus() && !query.is_empty() {
                    let mut matches: Vec<PathBuf> = Vec::new();
                    for entry in &active_pane.current_tab().entries {
                        if entry.is_dir() {
                            let s = entry.path.to_string_lossy().to_ascii_lowercase();
                            if s.starts_with(&query) || s.contains(&query) {
                                matches.push(entry.path.clone());
                            }
                        }
                    }
                    for cand in &autocomplete_pool {
                        if matches.len() >= 8 {
                            break;
                        }
                        let s = cand.to_string_lossy().to_ascii_lowercase();
                        if (s.starts_with(&query) || s.contains(&query)) && !matches.contains(cand) {
                            matches.push(cand.clone());
                        }
                    }
                    for hist in &active_pane.current_tab().back_history {
                        if matches.len() >= 8 {
                            break;
                        }
                        let s = hist.to_string_lossy().to_ascii_lowercase();
                        if (s.starts_with(&query) || s.contains(&query)) && !matches.contains(hist) {
                            matches.push(hist.clone());
                        }
                    }
                    matches.truncate(7);

                    if !matches.is_empty() {
                        let popup_pos = resp.rect.left_bottom() + egui::vec2(0.0, 4.0);
                        egui::Area::new(Id::new(("addr_autocomplete", pane_id)))
                            .order(egui::Order::Foreground)
                            .fixed_pos(popup_pos)
                            .show(ui.ctx(), |ui| {
                                Frame::popup(ui.style())
                                    .fill(p.bg_elevated)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .show(ui, |ui| {
                                        ui.set_min_width(bar_w.max(280.0));
                                        for m in matches {
                                            let label = m.display().to_string();
                                            if ui
                                                .selectable_label(
                                                    false,
                                                    RichText::new(label).monospace().color(p.text_primary),
                                                )
                                                .clicked()
                                            {
                                                active_pane.address_input = m.display().to_string();
                                                active_pane.address_editing = false;
                                                actions.push(UiAction::Navigate {
                                                    pane_id,
                                                    path: m,
                                                });
                                            }
                                        }
                                    });
                            });
                    }
                }
            } else {
                let current_path = active_pane.current_tab().path.clone();
                let segments = path_breadcrumbs(&current_path);

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // Scrollable breadcrumb strip if path is deep
                    egui::ScrollArea::horizontal()
                        .id_salt(("breadcrumb_scroll", pane_id))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_width((bar_w - 30.0).max(60.0))
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let count = segments.len();
                                for (idx, (label, seg_path)) in segments.into_iter().enumerate() {
                                    let is_last = idx + 1 == count;
                                    let txt = RichText::new(label).color(if is_last {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    });
                                    let seg_btn = egui::Button::new(txt)
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(3));
                                    if ui.add(seg_btn).clicked() {
                                        actions.push(UiAction::Navigate {
                                            pane_id,
                                            path: seg_path,
                                        });
                                    }
                                    if !is_last {
                                        ui.label(RichText::new("›").color(p.text_muted));
                                    }
                                }
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let edit_btn = egui::Button::new(RichText::new("✎").color(p.text_muted))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE);
                        if ui
                            .add(edit_btn)
                            .on_hover_text("Ctrl+L / Alt+D")
                            .clicked()
                        {
                            active_pane.address_editing = true;
                            active_pane.address_input = current_path.display().to_string();
                            ui.ctx().memory_mut(|m| m.request_focus(addr_id));
                        }
                    });
                });
            }
        });

        // Double-clicking empty area in breadcrumb frame switches to edit mode without occluding segment buttons
        if !active_pane.address_editing
            && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary))
            && ui.rect_contains_pointer(addr_resp.response.rect)
            && !actions.iter().any(|a| matches!(a, UiAction::Navigate { .. }))
        {
            active_pane.address_editing = true;
            active_pane.address_input = active_pane.current_tab().path.display().to_string();
            ui.ctx().memory_mut(|m| m.request_focus(addr_id));
        }

        // 3. Instant fuzzy filter box
        let filter_id = Id::new(("velofm_filter_input", pane_id));
        let filter_frame = Frame::new()
            .fill(p.bg_primary)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(6, 2));
        filter_frame.show(ui, |ui| {
            ui.set_height(btn_h - 4.0);
            ui.horizontal_centered(|ui| {
                let mut filter_val = active_pane.current_tab().filter_text.clone();
                let resp = ui.add(
                    TextEdit::singleline(&mut filter_val)
                        .id(filter_id)
                        .frame(false)
                        .desired_width(155.0)
                        .hint_text(tr(lang, "nav.filter_placeholder")),
                );
                if focus_filter {
                    resp.request_focus();
                }
                if resp.changed() {
                    actions.push(UiAction::SetFilter {
                        pane_id,
                        text: filter_val.clone(),
                    });
                }
                if !filter_val.is_empty()
                    && ui
                        .add(
                            egui::Button::new(RichText::new("×").color(p.text_muted))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                {
                    actions.push(UiAction::SetFilter {
                        pane_id,
                        text: String::new(),
                    });
                }
            });
        });

        // 4. Right-aligned controls
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Command Palette button
            if ui
                .button(RichText::new("⌘").color(p.accent))
                .on_hover_text(format!("{} (Ctrl+P / Ctrl+K)", tr(lang, "action.command_palette")))
                .clicked()
            {
                actions.push(UiAction::OpenTool(ActiveTool::Palette));
            }

            // Language quick toggle (TR / EN)
            let lang_label = match lang {
                Language::En => "EN",
                Language::Tr => "TR",
            };
            if ui
                .button(RichText::new(lang_label).strong().color(p.text_primary))
                .on_hover_text(tr(lang, "lang.label"))
                .clicked()
            {
                let next = match lang {
                    Language::En => Language::Tr,
                    Language::Tr => Language::En,
                };
                actions.push(UiAction::SetLanguage(next));
            }

            // Theme & Density quick menu
            ui.menu_button(RichText::new("◐").color(p.text_primary), |ui| {
                ui.label(RichText::new(tr(lang, "theme.label")).strong().color(p.text_secondary));
                for t in ThemeKind::ALL {
                    let selected = snap.theme == t;
                    if ui.selectable_label(selected, tr(lang, t.i18n_key())).clicked() {
                        actions.push(UiAction::SetTheme(t));
                        ui.close_menu();
                    }
                }
                ui.separator();
                ui.label(RichText::new(tr(lang, "density.label")).strong().color(p.text_secondary));
                for d in UiDensity::ALL {
                    let selected = snap.density == d;
                    if ui.selectable_label(selected, tr(lang, d.i18n_key())).clicked() {
                        actions.push(UiAction::SetDensity(d));
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text(tr(lang, "theme.label"));

            // Power Tools & Quick Actions menu
            ui.menu_button(RichText::new("⚙").color(p.text_primary), |ui| {
                if ui.button(format!("🔍 {}", tr(lang, "tool.search"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::Search));
                    ui.close_menu();
                }
                if ui.button(format!("▦ {}", tr(lang, "tool.treemap"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::Treemap));
                    ui.close_menu();
                }
                if ui.button(format!("✎ {}", tr(lang, "tool.batch_rename"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::BatchRename));
                    ui.close_menu();
                }
                if ui.button(format!("⧉ {}", tr(lang, "tool.duplicates"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::Duplicates));
                    ui.close_menu();
                }
                if ui.button(format!("📦 {}", tr(lang, "tool.archive"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::Archive));
                    ui.close_menu();
                }
                if ui.button(format!("⇄ {}", tr(lang, "tool.dir_diff"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
                    ui.close_menu();
                }
                if ui.button(format!("⚡ {} (Ctrl+G)", tr(lang, "tool.quick_jump"))).clicked() {
                    actions.push(UiAction::OpenTool(ActiveTool::QuickJump));
                    ui.close_menu();
                }
                if ui.button(format!("📌 {} (Ctrl+B)", tr(lang, "tool.shelf"))).clicked() {
                    actions.push(UiAction::ShelfToggle);
                    ui.close_menu();
                }
                if ui.button(format!("📊 {} (Alt+Shift+S)", tr(lang, "tool.folder_sizes"))).clicked() {
                    actions.push(UiAction::ComputeFolderSizes(pane_id));
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(tr(lang, "action.new_folder")).clicked() {
                    actions.push(UiAction::RequestNewFolder(pane_id));
                    ui.close_menu();
                }
                if ui.button(tr(lang, "action.new_file")).clicked() {
                    actions.push(UiAction::RequestNewFile(pane_id));
                    ui.close_menu();
                }
                if ui.checkbox(&mut { snap.show_hidden }, tr(lang, "action.hidden_files")).clicked() {
                    actions.push(UiAction::ToggleHidden);
                    ui.close_menu();
                }
                if ui.checkbox(&mut { snap.show_extensions }, tr(lang, "action.extensions")).clicked() {
                    actions.push(UiAction::ToggleExtensions);
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(tr(lang, "action.open_terminal")).clicked() {
                    actions.push(UiAction::ToggleTerminal);
                    ui.close_menu();
                }
                if ui.button(tr(lang, "action.settings")).clicked() {
                    actions.push(UiAction::OpenModal(crate::ui::ActiveModal::Settings));
                    ui.close_menu();
                }
                if ui.button(tr(lang, "action.shortcuts")).clicked() {
                    actions.push(UiAction::OpenModal(crate::ui::ActiveModal::Shortcuts));
                    ui.close_menu();
                }
            });

            // Preview toggle
            let prev_btn = toggle_pill_button(
                tr(lang, "action.preview"),
                snap.show_preview,
                p,
            );
            if ui
                .add(prev_btn)
                .on_hover_text("Alt+P")
                .clicked()
            {
                actions.push(UiAction::TogglePreview);
            }

            // Dual-Pane toggle
            let dual_btn = toggle_pill_button(
                tr(lang, "action.dual_pane"),
                snap.dual_pane,
                p,
            );
            if ui
                .add(dual_btn)
                .on_hover_text("F3 / Ctrl+\\")
                .clicked()
            {
                actions.push(UiAction::ToggleDualPane);
            }

            // View Mode Switcher
            let vm = active_pane.current_tab().view_mode;
            for (mode, icon_str, key_key, shortcut) in [
                (ViewMode::CompactList, "▤", "view.compact", "Ctrl+3"),
                (ViewMode::Grid, "⊞", "view.grid", "Ctrl+2"),
                (ViewMode::Details, "☰", "view.details", "Ctrl+1"),
            ] {
                let selected = vm == mode;
                let btn = toggle_pill_button(icon_str, selected, p);
                if ui
                    .add(btn)
                    .on_hover_text(format!("{} ({})", tr(lang, key_key), shortcut))
                    .clicked()
                {
                    actions.push(UiAction::SetViewMode { pane_id, mode });
                }
            }
        });
    });

    actions
}

fn toggle_pill_button<'a>(
    label: &'a str,
    active: bool,
    p: &crate::ui::theme::ThemePalette,
) -> egui::Button<'a> {
    let text = if active {
        RichText::new(label).strong().color(p.accent)
    } else {
        RichText::new(label).color(p.text_secondary)
    };
    egui::Button::new(text)
        .fill(if active { p.bg_selected } else { p.bg_elevated })
        .stroke(Stroke::new(1.0_f32, if active { p.accent } else { p.border }))
        .corner_radius(CornerRadius::same(5))
}

fn path_breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut result = Vec::new();
    let mut acc = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
            }
            Component::RootDir => {
                acc.push(comp.as_os_str());
                let label = acc.display().to_string();
                result.push((label, acc.clone()));
            }
            Component::Normal(part) => {
                acc.push(part);
                result.push((part.to_string_lossy().into_owned(), acc.clone()));
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }
    if result.is_empty() {
        result.push((path.display().to_string(), path.to_path_buf()));
    }
    result
}
