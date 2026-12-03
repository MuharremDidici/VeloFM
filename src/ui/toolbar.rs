use crate::model::{tr, ActiveTool, Language, ThemeKind, UiDensity, ViewMode};
use crate::ui::icons::{
    icon_button, paint_command_icon, paint_copy_icon, paint_folder_icon, paint_folder_plus_icon,
    paint_linux_icon, paint_nav_icon, paint_network_icon, paint_palette_icon, paint_paste_icon,
    paint_preview_icon, paint_rename_icon, paint_server_icon, paint_settings_icon,
    paint_split_icon, paint_this_pc_icon, paint_trash_icon, paint_view_icon, NavIconKind,
    ViewIconKind,
};
use crate::ui::pane::resolve_drop_is_copy;
use crate::ui::theme::ThemePalette;
use crate::ui::{
    shared_state, DragPathsPayload, NetworkHubTab, PaneState, UiAction, UiContextSnapshot,
    VirtualView,
};
use egui::{
    Align, Color32, CornerRadius, DragAndDrop, Frame, Id, Key, Layout, Margin,
    PopupCloseBehavior, Pos2, Rect, RichText, Sense, Stroke, TextEdit, Vec2,
};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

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

    let (focus_addr, focus_filter, autocomplete_pool, mut autocomplete_selected) = {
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
        let pool = if active_pane.address_editing || fa {
            Some(Arc::clone(&guard.autocomplete_paths))
        } else {
            None
        };
        (fa, ff, pool, guard.autocomplete_selected)
    };

    let addr_id = Id::new(("velofm_addr_input", pane_id));
    let select_all_id = Id::new(("velofm_addr_select_all", pane_id));

    if focus_addr {
        active_pane.address_editing = true;
        active_pane.address_input = active_pane.current_tab().path.display().to_string();
        autocomplete_selected = None;
        ui.ctx().data_mut(|d| d.insert_temp(select_all_id, true));
    }

    let can_back = !active_pane.current_tab().back_history.is_empty();
    let can_forward = !active_pane.current_tab().forward_history.is_empty();
    let can_up = active_pane.current_tab().path.parent().is_some();
    let has_selection = !active_pane.current_tab().selected.is_empty();

    let btn_h = (snap.density.toolbar_height() - 10.0).max(24.0);
    let icon_sz = Vec2::splat(btn_h);

    ui.horizontal_centered(|ui| {
        let spacing_x = match snap.density {
            UiDensity::Compact => 3.0,
            UiDensity::Default => 4.0,
            UiDensity::Comfortable => 6.0,
        };
        ui.spacing_mut().item_spacing.x = spacing_x;

        // 1. Navigation buttons (crisp Painter glyphs)
        if icon_button(ui, icon_sz, can_back, false, p, |painter, r, col| {
            paint_nav_icon(painter, r, NavIconKind::Back, col);
        })
        .on_hover_text(format!("{} (Alt+Left)", tr(lang, "nav.back")))
        .clicked()
        {
            actions.push(UiAction::NavigateBack(pane_id));
        }

        if icon_button(ui, icon_sz, can_forward, false, p, |painter, r, col| {
            paint_nav_icon(painter, r, NavIconKind::Forward, col);
        })
        .on_hover_text(format!("{} (Alt+Right)", tr(lang, "nav.forward")))
        .clicked()
        {
            actions.push(UiAction::NavigateForward(pane_id));
        }

        if icon_button(ui, icon_sz, can_up, false, p, |painter, r, col| {
            paint_nav_icon(painter, r, NavIconKind::Up, col);
        })
        .on_hover_text(format!("{} (Alt+Up)", tr(lang, "nav.up")))
        .clicked()
        {
            actions.push(UiAction::NavigateUp(pane_id));
        }

        if icon_button(ui, icon_sz, true, false, p, |painter, r, col| {
            paint_nav_icon(painter, r, NavIconKind::Refresh, col);
        })
        .on_hover_text(format!("{} (F5 / Ctrl+R)", tr(lang, "nav.refresh")))
        .clicked()
        {
            actions.push(UiAction::RefreshPane(pane_id));
        }

        ui.separator();

        // Compute right-cluster width dynamically from measured labels & responsive breakpoints.
        let avail_after_nav = ui.available_width();
        let show_quick_ops = avail_after_nav >= 940.0;
        let compact_toggles = avail_after_nav < 720.0;
        let filter_w = if avail_after_nav < 640.0 {
            100.0
        } else if avail_after_nav < 820.0 {
            125.0
        } else {
            150.0
        };

        let dual_label = tr(lang, "action.dual_pane");
        let prev_label = tr(lang, "action.preview");
        let dual_w = if compact_toggles {
            btn_h
        } else {
            measure_text_width(ui, dual_label) + btn_h + 14.0
        };
        let prev_w = if compact_toggles {
            btn_h
        } else {
            measure_text_width(ui, prev_label) + btn_h + 14.0
        };
        let lang_w = measure_text_width(ui, "EN") + 16.0;
        let view_group_w = btn_h * 3.0 + 6.0;
        let quick_ops_w = if show_quick_ops {
            (btn_h + spacing_x) * 5.0 + 10.0
        } else {
            0.0
        };
        let right_fixed_w = (filter_w + 16.0)
            + quick_ops_w
            + view_group_w
            + dual_w
            + prev_w
            + (btn_h * 4.0) // network, palette, theme, settings
            + lang_w
            + spacing_x * 11.0
            + 16.0;

        let bar_w = (avail_after_nav - right_fixed_w).clamp(150.0, 900.0);

        // 2. Breadcrumb / Editable Address Bar
        let addr_frame = Frame::new()
            .fill(p.bg_primary)
            .stroke(if active_pane.address_editing {
                Stroke::new(1.5_f32, p.accent)
            } else {
                p.control_stroke()
            })
            .corner_radius(CornerRadius::same(p.input_radius()))
            .inner_margin(Margin::symmetric(8, 2));

        let addr_resp = addr_frame.show(ui, |ui| {
            ui.set_width(bar_w);
            ui.set_height(btn_h - 4.0);

            if active_pane.address_editing {
                let mut output = TextEdit::singleline(&mut active_pane.address_input)
                    .id(addr_id)
                    .frame(false)
                    .desired_width((bar_w - 14.0).max(60.0))
                    .font(egui::TextStyle::Monospace)
                    .hint_text(tr(lang, "nav.address_placeholder"))
                    .show(ui);

                let select_all_pending = ui
                    .ctx()
                    .data_mut(|d| d.remove_temp::<bool>(select_all_id))
                    .unwrap_or(false);
                if focus_addr || select_all_pending {
                    output.response.request_focus();
                    let len = active_pane.address_input.chars().count();
                    output.state.cursor.set_char_range(Some(
                        egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(len),
                        ),
                    ));
                    output.state.clone().store(ui.ctx(), output.response.id);
                }

                // Autocomplete matches (built only while editing)
                let query = active_pane.address_input.trim().to_ascii_lowercase();
                let mut matches: Vec<PathBuf> = Vec::new();
                if output.response.has_focus() && !query.is_empty() {
                    for entry in active_pane.current_tab().entries.iter() {
                        if entry.is_dir() {
                            let s = entry.path.to_string_lossy().to_ascii_lowercase();
                            if s.starts_with(&query) || s.contains(&query) {
                                matches.push(entry.path.clone());
                            }
                        }
                    }
                    if let Some(pool) = autocomplete_pool.as_ref() {
                        for cand in pool.iter() {
                            if matches.len() >= 8 {
                                break;
                            }
                            let s = cand.to_string_lossy().to_ascii_lowercase();
                            if (s.starts_with(&query) || s.contains(&query))
                                && !matches.contains(cand)
                            {
                                matches.push(cand.clone());
                            }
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
                }

                if matches.is_empty() {
                    autocomplete_selected = None;
                } else if let Some(sel) = autocomplete_selected {
                    if sel >= matches.len() {
                        autocomplete_selected = Some(matches.len() - 1);
                    }
                }

                let (down_pressed, up_pressed, tab_pressed, enter_pressed, esc_pressed) =
                    ui.input_mut(|i| {
                        let down = !matches.is_empty() && i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
                        let up = !matches.is_empty() && i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
                        let tab = !matches.is_empty() && i.consume_key(egui::Modifiers::NONE, Key::Tab);
                        let enter = i.key_pressed(Key::Enter);
                        let esc = i.key_pressed(Key::Escape);
                        (down, up, tab, enter, esc)
                    });

                if down_pressed && !matches.is_empty() {
                    autocomplete_selected = Some(match autocomplete_selected {
                        Some(idx) => (idx + 1) % matches.len(),
                        None => 0,
                    });
                } else if up_pressed && !matches.is_empty() {
                    autocomplete_selected = Some(match autocomplete_selected {
                        Some(0) | None => matches.len() - 1,
                        Some(idx) => idx - 1,
                    });
                } else if tab_pressed && !matches.is_empty() {
                    let chosen = &matches[autocomplete_selected.unwrap_or(0)];
                    active_pane.address_input = chosen.display().to_string();
                    let len = active_pane.address_input.chars().count();
                    output.state.cursor.set_char_range(Some(
                        egui::text::CCursorRange::one(egui::text::CCursor::new(len)),
                    ));
                    output.state.clone().store(ui.ctx(), output.response.id);
                    autocomplete_selected = None;
                }

                if enter_pressed && output.response.has_focus() {
                    let target = if let Some(sel) = autocomplete_selected {
                        matches.get(sel).cloned().unwrap_or_else(|| {
                            PathBuf::from(active_pane.address_input.trim())
                        })
                    } else {
                        PathBuf::from(active_pane.address_input.trim())
                    };
                    active_pane.address_editing = false;
                    autocomplete_selected = None;
                    if !target.as_os_str().is_empty() {
                        actions.push(UiAction::Navigate {
                            pane_id,
                            path: target,
                        });
                    }
                } else if esc_pressed {
                    active_pane.address_editing = false;
                    autocomplete_selected = None;
                }

                if output.response.has_focus() && !matches.is_empty() {
                    let popup_pos = output.response.rect.left_bottom() + egui::vec2(0.0, 4.0);
                    egui::Area::new(Id::new(("addr_autocomplete", pane_id)))
                        .order(egui::Order::Foreground)
                        .fixed_pos(popup_pos)
                        .show(ui.ctx(), |ui| {
                            Frame::popup(ui.style())
                                .fill(p.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border_strong))
                                .show(ui, |ui| {
                                    ui.set_min_width(bar_w.max(280.0));
                                    for (idx, m) in matches.into_iter().enumerate() {
                                        let is_sel = autocomplete_selected == Some(idx);
                                        let label = m.display().to_string();
                                        let resp = ui.selectable_label(
                                            is_sel,
                                            RichText::new(label).monospace().color(p.text_primary),
                                        );
                                        if resp.clicked() {
                                            active_pane.address_input = m.display().to_string();
                                            active_pane.address_editing = false;
                                            autocomplete_selected = None;
                                            actions.push(UiAction::Navigate {
                                                pane_id,
                                                path: m,
                                            });
                                        }
                                    }
                                });
                        });
                }

                shared_state(ui.ctx()).lock().unwrap().autocomplete_selected = autocomplete_selected;
            } else {
                let is_this_pc = active_pane.current_tab().virtual_view == Some(VirtualView::ThisPc);
                let current_path = active_pane.current_tab().path.clone();
                let segments = path_breadcrumbs(&current_path);

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    // Leading vector origin badge (This PC / WSL / UNC Server / Local Drive)
                    let (badge_rect, _) = ui.allocate_exact_size(
                        Vec2::splat((btn_h - 8.0).max(14.0)),
                        Sense::hover(),
                    );
                    let path_lc = current_path.to_string_lossy().to_ascii_lowercase();
                    if is_this_pc {
                        paint_this_pc_icon(ui.painter(), badge_rect, p.accent);
                    } else if path_lc.starts_with(r"\\wsl") {
                        paint_linux_icon(ui.painter(), badge_rect, p.warning);
                    } else if crate::model::is_unc_path(&current_path) {
                        paint_server_icon(ui.painter(), badge_rect, p.info, p);
                    } else {
                        paint_folder_icon(ui.painter(), badge_rect, p.accent, p.border);
                    }

                    egui::ScrollArea::horizontal()
                        .id_salt(("breadcrumb_scroll", pane_id))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_width((bar_w - 48.0).max(60.0))
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if is_this_pc {
                                    let pc_resp = breadcrumb_segment_pill(
                                        ui,
                                        tr(lang, "nav.this_pc"),
                                        true,
                                        btn_h - 6.0,
                                        p,
                                    );
                                    if pc_resp.clicked() {
                                        actions.push(UiAction::OpenThisPc(pane_id));
                                    }
                                    return;
                                }
                                let count = segments.len();
                                for (idx, (label, seg_path)) in segments.into_iter().enumerate() {
                                    let is_last = idx + 1 == count;
                                    let seg_resp = breadcrumb_segment_pill(
                                        ui,
                                        &label,
                                        is_last,
                                        btn_h - 6.0,
                                        p,
                                    );
                                    if seg_resp.clicked() {
                                        actions.push(UiAction::Navigate {
                                            pane_id,
                                            path: seg_path.clone(),
                                        });
                                    }
                                    if seg_resp.middle_clicked() {
                                        actions.push(UiAction::OpenInNewTab {
                                            pane_id,
                                            path: seg_path.clone(),
                                        });
                                    }
                                    seg_resp.context_menu(|ui| {
                                        if ui.button(tr(lang, "breadcrumb.copy_path")).clicked() {
                                            actions.push(UiAction::CopyPathText(vec![
                                                seg_path.clone(),
                                            ]));
                                            ui.close_menu();
                                        }
                                        if ui.button(tr(lang, "breadcrumb.open_new_tab")).clicked() {
                                            actions.push(UiAction::OpenInNewTab {
                                                pane_id,
                                                path: seg_path.clone(),
                                            });
                                            ui.close_menu();
                                        }
                                        if snap.dual_pane
                                            && ui
                                                .button(tr(lang, "breadcrumb.open_other_pane"))
                                                .clicked()
                                        {
                                            actions.push(UiAction::Navigate {
                                                pane_id: 1 - pane_id,
                                                path: seg_path.clone(),
                                            });
                                            ui.close_menu();
                                        }
                                        if ui.button(tr(lang, "breadcrumb.open_terminal")).clicked()
                                        {
                                            actions.push(UiAction::OpenExternalTerminal(
                                                seg_path.clone(),
                                            ));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button(tr(lang, "breadcrumb.edit_path")).clicked() {
                                            active_pane.address_editing = true;
                                            active_pane.address_input =
                                                current_path.display().to_string();
                                            ui.ctx()
                                                .data_mut(|d| d.insert_temp(select_all_id, true));
                                            ui.close_menu();
                                        }
                                    });

                                    // Drop target onto breadcrumb segment
                                    if let Some(payload) =
                                        DragAndDrop::payload::<DragPathsPayload>(ui.ctx())
                                    {
                                        let self_drop = payload
                                            .paths
                                            .iter()
                                            .all(|s| s == &seg_path || s.parent() == Some(seg_path.as_path()));
                                        if !self_drop && seg_resp.hovered() {
                                            ui.painter().rect_stroke(
                                                seg_resp.rect,
                                                CornerRadius::same(4),
                                                Stroke::new(1.5_f32, p.accent_hover),
                                                egui::StrokeKind::Inside,
                                            );
                                            if ui.input(|i| i.pointer.any_released()) {
                                                let is_copy = resolve_drop_is_copy(
                                                    ui.ctx(),
                                                    snap.config.drag_drop_policy,
                                                    &payload.paths,
                                                    &seg_path,
                                                );
                                                if is_copy {
                                                    actions.push(UiAction::CopyItems {
                                                        pane_id,
                                                        sources: payload.paths.clone(),
                                                        dest_dir: seg_path.clone(),
                                                    });
                                                } else {
                                                    actions.push(UiAction::MoveItems {
                                                        pane_id,
                                                        sources: payload.paths.clone(),
                                                        dest_dir: seg_path.clone(),
                                                    });
                                                }
                                            }
                                        }
                                    }

                                    // Clickable sibling-folder chevron between segments
                                    if !is_last {
                                        let chev_id = Id::new(("breadcrumb_chev_popup", pane_id, idx));
                                        let chev_resp = icon_button(
                                            ui,
                                            Vec2::new(14.0, (btn_h - 8.0).max(16.0)),
                                            true,
                                            ui.memory(|m| m.is_popup_open(chev_id)),
                                            p,
                                            |painter, r, col| {
                                                paint_nav_icon(
                                                    painter,
                                                    r,
                                                    NavIconKind::ChevronRight,
                                                    col,
                                                );
                                            },
                                        )
                                        .on_hover_text(tr(lang, "breadcrumb.siblings"));

                                        if chev_resp.clicked() {
                                            ui.memory_mut(|m| m.toggle_popup(chev_id));
                                            actions.push(UiAction::RequestSiblingDirs {
                                                pane_id,
                                                parent: seg_path.clone(),
                                            });
                                        }

                                        let seg_for_popup = seg_path.clone();
                                        egui::popup_below_widget(
                                            ui,
                                            chev_id,
                                            &chev_resp,
                                            PopupCloseBehavior::CloseOnClickOutside,
                                            |ui| {
                                                ui.set_min_width(180.0);
                                                ui.set_max_height(260.0);
                                                ui.label(
                                                    RichText::new(tr(lang, "breadcrumb.siblings"))
                                                        .small()
                                                        .strong()
                                                        .color(p.text_muted),
                                                );
                                                ui.separator();
                                                let siblings = {
                                                    let shared = shared_state(ui.ctx());
                                                    let g = shared.lock().unwrap();
                                                    g.sibling_dirs.get(&seg_for_popup).cloned()
                                                };
                                                match siblings {
                                                    None => {
                                                        ui.label(
                                                            RichText::new("...")
                                                                .small()
                                                                .color(p.text_muted),
                                                        );
                                                    }
                                                    Some(list) if list.is_empty() => {
                                                        ui.label(
                                                            RichText::new(tr(
                                                                lang,
                                                                "status.empty_dir",
                                                            ))
                                                            .small()
                                                            .color(p.text_muted),
                                                        );
                                                    }
                                                    Some(list) => {
                                                        egui::ScrollArea::vertical()
                                                            .max_height(210.0)
                                                            .show(ui, |ui| {
                                                                for sib in list {
                                                                    let name = sib
                                                                        .file_name()
                                                                        .map(|n| {
                                                                            n.to_string_lossy()
                                                                                .into_owned()
                                                                        })
                                                                        .unwrap_or_else(|| {
                                                                            sib.display()
                                                                                .to_string()
                                                                        });
                                                                    let is_cur =
                                                                        current_path.starts_with(&sib);
                                                                    let row_resp = ui.horizontal(|ui| {
                                                                        let (ir, _) = ui.allocate_exact_size(
                                                                            Vec2::splat(13.0),
                                                                            Sense::hover(),
                                                                        );
                                                                        paint_folder_icon(
                                                                            ui.painter(),
                                                                            ir,
                                                                            if is_cur {
                                                                                p.accent
                                                                            } else {
                                                                                p.text_secondary
                                                                            },
                                                                            p.border,
                                                                        );
                                                                        ui.selectable_label(
                                                                            is_cur,
                                                                            RichText::new(name)
                                                                                .color(p.text_primary),
                                                                        )
                                                                    });
                                                                    if row_resp.inner.clicked() {
                                                                        actions.push(
                                                                            UiAction::NavigateSiblingFolder {
                                                                                pane_id,
                                                                                path: sib,
                                                                            },
                                                                        );
                                                                        ui.memory_mut(|m| {
                                                                            m.close_popup()
                                                                        });
                                                                    }
                                                                }
                                                            });
                                                    }
                                                }
                                            },
                                        );
                                    }
                                }
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let edit_resp = icon_button(
                            ui,
                            Vec2::splat((btn_h - 6.0).max(18.0)),
                            true,
                            false,
                            p,
                            |painter, r, col| {
                                paint_nav_icon(painter, r, NavIconKind::Edit, col);
                            },
                        )
                        .on_hover_text(tr(lang, "breadcrumb.edit_path"));
                        if edit_resp.clicked() {
                            active_pane.address_editing = true;
                            active_pane.address_input = current_path.display().to_string();
                            ui.ctx().data_mut(|d| d.insert_temp(select_all_id, true));
                        }
                    });
                });
            }
        });

        // Double-clicking empty area in breadcrumb frame switches to edit mode with select-all
        if !active_pane.address_editing
            && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary))
            && ui.rect_contains_pointer(addr_resp.response.rect)
            && !actions.iter().any(|a| matches!(a, UiAction::Navigate { .. }))
        {
            active_pane.address_editing = true;
            active_pane.address_input = active_pane.current_tab().path.display().to_string();
            ui.ctx().data_mut(|d| d.insert_temp(select_all_id, true));
        }

        // 3. Instant fuzzy filter box
        let filter_id = Id::new(("velofm_filter_input", pane_id));
        let filter_frame = Frame::new()
            .fill(p.bg_primary)
            .stroke(p.control_stroke())
            .corner_radius(CornerRadius::same(p.input_radius()))
            .inner_margin(Margin::symmetric(8, 2));
        filter_frame.show(ui, |ui| {
            ui.set_height(btn_h - 4.0);
            ui.horizontal_centered(|ui| {
                let mut filter_val = active_pane.current_tab().filter_text.clone();
                let resp = ui.add(
                    TextEdit::singleline(&mut filter_val)
                        .id(filter_id)
                        .frame(false)
                        .desired_width(filter_w)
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
                    && icon_button(
                        ui,
                        Vec2::splat((btn_h - 8.0).max(16.0)),
                        true,
                        false,
                        p,
                        |painter, r, col| {
                            paint_nav_icon(painter, r, NavIconKind::Close, col);
                        },
                    )
                    .on_hover_text(tr(lang, "action.clear_filter"))
                    .clicked()
                {
                    actions.push(UiAction::SetFilter {
                        pane_id,
                        text: String::new(),
                    });
                }
            });
        });

        // 4. Quick primary actions (when toolbar width permits)
        if show_quick_ops {
            ui.separator();
            if icon_button(ui, icon_sz, true, false, p, |painter, r, col| {
                paint_folder_plus_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (Ctrl+Shift+N)", tr(lang, "action.new_folder")))
            .clicked()
            {
                actions.push(UiAction::RequestNewFolder(pane_id));
            }

            if icon_button(ui, icon_sz, has_selection, false, p, |painter, r, col| {
                paint_copy_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (Ctrl+C)", tr(lang, "action.copy")))
            .clicked()
            {
                actions.push(UiAction::CopySelected(pane_id));
            }

            if icon_button(ui, icon_sz, true, false, p, |painter, r, col| {
                paint_paste_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (Ctrl+V)", tr(lang, "action.paste")))
            .clicked()
            {
                actions.push(UiAction::PasteInto(pane_id));
            }

            if icon_button(ui, icon_sz, has_selection, false, p, |painter, r, col| {
                paint_rename_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (F2)", tr(lang, "action.rename")))
            .clicked()
            {
                let tab = active_pane.current_tab();
                let target = tab
                    .cursor_index
                    .and_then(|ci| tab.filtered_indices.get(ci))
                    .and_then(|&ei| tab.entries.get(ei))
                    .map(|e| e.path.clone())
                    .or_else(|| tab.selected.iter().next().cloned());
                if let Some(path) = target {
                    actions.push(UiAction::RequestRename(path));
                }
            }

            if icon_button(ui, icon_sz, has_selection, false, p, |painter, r, col| {
                paint_trash_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (Del)", tr(lang, "action.delete")))
            .clicked()
            {
                let paths: Vec<PathBuf> =
                    active_pane.current_tab().selected.iter().cloned().collect();
                if !paths.is_empty() {
                    actions.push(UiAction::RequestDelete {
                        paths,
                        permanent: snap.config.default_delete_permanent,
                    });
                }
            }
        }

        // 5. Right-aligned controls
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Command Palette button (crisp vector prompt glyph, no Mac `⌘`)
            if icon_button(ui, icon_sz, true, false, p, |painter, r, col| {
                paint_command_icon(painter, r, col);
            })
            .on_hover_text(format!(
                "{} (Ctrl+P / Ctrl+Shift+P)",
                tr(lang, "action.command_palette")
            ))
            .clicked()
            {
                actions.push(UiAction::OpenTool(ActiveTool::Palette));
            }

            // Language quick toggle (EN / TR)
            let lang_label = match lang {
                Language::En => "EN",
                Language::Tr => "TR",
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lang_label).strong().color(p.text_primary))
                        .fill(p.bg_elevated)
                        .stroke(p.control_stroke())
                        .corner_radius(CornerRadius::same(p.btn_radius()))
                        .min_size(Vec2::new(30.0, btn_h)),
                )
                .on_hover_text(tr(lang, "lang.label"))
                .clicked()
            {
                let next = match lang {
                    Language::En => Language::Tr,
                    Language::Tr => Language::En,
                };
                actions.push(UiAction::SetLanguage(next));
            }

            // Network & Remote Connections Hub button (`Ctrl+Shift+K`)
            if icon_button(ui, icon_sz, true, false, p, |painter, r, col| {
                paint_network_icon(painter, r, col);
            })
            .on_hover_text(format!("{} (Ctrl+Shift+K)", tr(lang, "net.hub_title")))
            .clicked()
            {
                actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
            }

            // Theme & Density quick menu (vector palette icon with dual-color swatches for 12 themes)
            let theme_popup_id = Id::new(("velofm_theme_menu", pane_id));
            let theme_open = ui.memory(|m| m.is_popup_open(theme_popup_id));
            let theme_btn = icon_button(ui, icon_sz, true, theme_open, p, |painter, r, col| {
                paint_palette_icon(painter, r, col);
            })
            .on_hover_text(tr(lang, "theme.label"));
            if theme_btn.clicked() {
                ui.memory_mut(|m| m.toggle_popup(theme_popup_id));
            }
            egui::popup_below_widget(
                ui,
                theme_popup_id,
                &theme_btn,
                PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    ui.set_min_width(210.0);
                    ui.set_max_height(460.0);
                    egui::ScrollArea::vertical()
                        .max_height(460.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr(lang, "style.label"))
                                    .small()
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                for style in crate::model::UiStyle::ALL {
                                    let active_s = snap.config.ui_style == style;
                                    let var = if active_s {
                                        crate::ui::widgets::ButtonVariant::SubtleAccent
                                    } else {
                                        crate::ui::widgets::ButtonVariant::Secondary
                                    };
                                    if crate::ui::widgets::modern_button_small(
                                        ui,
                                        tr(lang, style.i18n_key()),
                                        var,
                                        true,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::SetUiStyle(style));
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            for (group_key, group_slice) in [
                                ("theme.group.dark", ThemeKind::DARK_THEMES.as_slice()),
                                ("theme.group.light", ThemeKind::LIGHT_THEMES.as_slice()),
                                ("theme.group.a11y", &[ThemeKind::HighContrast][..]),
                            ] {
                                ui.label(
                                    RichText::new(tr(lang, group_key))
                                        .small()
                                        .strong()
                                        .color(p.text_muted),
                                );
                                for &t in group_slice {
                                    let tp = ThemePalette::from_theme(t);
                                    let selected = snap.theme == t;
                                    let row_clicked = ui
                                        .horizontal(|ui| {
                                            let (sw_r, _) = ui.allocate_exact_size(
                                                Vec2::new(18.0, 12.0),
                                                Sense::hover(),
                                            );
                                            let left_r = Rect::from_min_size(
                                                sw_r.min,
                                                Vec2::new(9.0, 12.0),
                                            );
                                            let right_r = Rect::from_min_size(
                                                Pos2::new(sw_r.min.x + 9.0, sw_r.min.y),
                                                Vec2::new(9.0, 12.0),
                                            );
                                            ui.painter().rect_filled(
                                                left_r,
                                                CornerRadius {
                                                    nw: 3,
                                                    sw: 3,
                                                    ne: 0,
                                                    se: 0,
                                                },
                                                tp.bg_primary,
                                            );
                                            ui.painter().rect_filled(
                                                right_r,
                                                CornerRadius {
                                                    nw: 0,
                                                    sw: 0,
                                                    ne: 3,
                                                    se: 3,
                                                },
                                                tp.accent,
                                            );
                                            ui.painter().rect_stroke(
                                                sw_r,
                                                CornerRadius::same(3),
                                                Stroke::new(1.0_f32, p.border),
                                                egui::StrokeKind::Inside,
                                            );
                                            ui.selectable_label(selected, tr(lang, t.i18n_key()))
                                                .clicked()
                                        })
                                        .inner;
                                    if row_clicked {
                                        actions.push(UiAction::SetTheme(t));
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                }
                                ui.add_space(4.0);
                            }
                            ui.separator();
                            ui.label(
                                RichText::new(tr(lang, "density.label"))
                                    .small()
                                    .strong()
                                    .color(p.text_muted),
                            );
                            for d in UiDensity::ALL {
                                let selected = snap.density == d;
                                if ui.selectable_label(selected, tr(lang, d.i18n_key())).clicked() {
                                    actions.push(UiAction::SetDensity(d));
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                        });
                },
            );

            // Power Tools & Settings menu (vector gear icon)
            let tools_popup_id = Id::new(("velofm_tools_menu", pane_id));
            let tools_open = ui.memory(|m| m.is_popup_open(tools_popup_id));
            let tools_btn = icon_button(ui, icon_sz, true, tools_open, p, |painter, r, col| {
                paint_settings_icon(painter, r, col);
            })
            .on_hover_text(tr(lang, "action.settings"));
            if tools_btn.clicked() {
                ui.memory_mut(|m| m.toggle_popup(tools_popup_id));
            }
            egui::popup_below_widget(
                ui,
                tools_popup_id,
                &tools_btn,
                PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    ui.set_min_width(235.0);
                    if ui.button(format!("{} (Ctrl+Shift+F)", tr(lang, "tool.search"))).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::Search));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(tr(lang, "tool.treemap")).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::Treemap));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+M)", tr(lang, "tool.batch_rename"))).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::BatchRename));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(tr(lang, "tool.duplicates")).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::Duplicates));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(tr(lang, "tool.archive")).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::Archive));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+D)", tr(lang, "tool.dir_diff"))).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+G)", tr(lang, "tool.quick_jump"))).clicked() {
                        actions.push(UiAction::OpenTool(ActiveTool::QuickJump));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+Shift+K)", tr(lang, "net.hub_title"))).clicked() {
                        actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Alt+Home)", tr(lang, "nav.this_pc"))).clicked() {
                        actions.push(UiAction::OpenThisPc(pane_id));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+B)", tr(lang, "tool.shelf"))).clicked() {
                        actions.push(UiAction::ShelfToggle);
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui
                        .button(format!("{} (Alt+Shift+S)", tr(lang, "tool.folder_sizes")))
                        .clicked()
                    {
                        actions.push(UiAction::ComputeFolderSizes(pane_id));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    ui.separator();
                    if ui.button(tr(lang, "action.new_folder")).clicked() {
                        actions.push(UiAction::RequestNewFolder(pane_id));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(tr(lang, "action.new_file")).clicked() {
                        actions.push(UiAction::RequestNewFile(pane_id));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    let mut show_hidden = snap.show_hidden;
                    if ui.checkbox(&mut show_hidden, tr(lang, "action.hidden_files")).clicked() {
                        actions.push(UiAction::ToggleHidden);
                        ui.memory_mut(|m| m.close_popup());
                    }
                    let mut show_ext = snap.show_extensions;
                    if ui.checkbox(&mut show_ext, tr(lang, "action.extensions")).clicked() {
                        actions.push(UiAction::ToggleExtensions);
                        ui.memory_mut(|m| m.close_popup());
                    }
                    ui.separator();
                    if ui.button(format!("{} (Ctrl+`)", tr(lang, "action.open_terminal"))).clicked() {
                        actions.push(UiAction::ToggleTerminal);
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (Ctrl+,)", tr(lang, "action.settings"))).clicked() {
                        actions.push(UiAction::OpenModal(crate::ui::ActiveModal::Settings));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui.button(format!("{} (F1)", tr(lang, "action.shortcuts"))).clicked() {
                        actions.push(UiAction::OpenModal(crate::ui::ActiveModal::Shortcuts));
                        ui.memory_mut(|m| m.close_popup());
                    }
                },
            );

            // Preview toggle pill
            if compact_toggles {
                if icon_button(ui, icon_sz, true, snap.show_preview, p, |painter, r, col| {
                    paint_preview_icon(painter, r, col);
                })
                .on_hover_text(format!("{} (Alt+P)", tr(lang, "action.preview")))
                .clicked()
                {
                    actions.push(UiAction::TogglePreview);
                }
            } else if toggle_icon_pill(
                ui,
                prev_label,
                snap.show_preview,
                btn_h,
                p,
                paint_preview_icon,
            )
            .on_hover_text(format!("{} (Alt+P)", tr(lang, "action.preview")))
            .clicked()
            {
                actions.push(UiAction::TogglePreview);
            }

            // Dual-Pane toggle pill
            if compact_toggles {
                if icon_button(ui, icon_sz, true, snap.dual_pane, p, |painter, r, col| {
                    paint_split_icon(painter, r, col);
                })
                .on_hover_text(format!("{} (F3 / Ctrl+\\)", tr(lang, "action.dual_pane")))
                .clicked()
                {
                    actions.push(UiAction::ToggleDualPane);
                }
            } else if toggle_icon_pill(
                ui,
                dual_label,
                snap.dual_pane,
                btn_h,
                p,
                paint_split_icon,
            )
            .on_hover_text(format!("{} (F3 / Ctrl+\\)", tr(lang, "action.dual_pane")))
            .clicked()
            {
                actions.push(UiAction::ToggleDualPane);
            }

            // Segmented [Details | Grid | Compact] pill group
            let vm = active_pane.current_tab().view_mode;
            Frame::new()
                .fill(p.bg_elevated)
                .stroke(p.control_stroke())
                .corner_radius(CornerRadius::same(p.btn_radius()))
                .inner_margin(Margin::same(1))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        // Note: right-to-left layout reverses horizontal order unless nested inside horizontal,
                        // and inside Frame::show we are normal left-to-right!
                        for (mode, kind, key_key, shortcut) in [
                            (ViewMode::Details, ViewIconKind::Details, "view.details", "Ctrl+1"),
                            (ViewMode::Grid, ViewIconKind::Grid, "view.grid", "Ctrl+2"),
                            (ViewMode::CompactList, ViewIconKind::Compact, "view.compact", "Ctrl+3"),
                        ] {
                            let selected = vm == mode;
                            let seg_sz = Vec2::new(btn_h, (btn_h - 2.0).max(20.0));
                            let (rect, resp) = ui.allocate_exact_size(seg_sz, Sense::click());
                            if selected {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(4),
                                    p.bg_selected,
                                );
                                let indicator = Rect::from_min_max(
                                    Pos2::new(rect.left() + 4.0, rect.bottom() - 2.0),
                                    Pos2::new(rect.right() - 4.0, rect.bottom()),
                                );
                                ui.painter().rect_filled(
                                    indicator,
                                    CornerRadius::ZERO,
                                    p.accent,
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(4), p.bg_hover);
                            }
                            let icon_col = if selected || resp.hovered() {
                                p.text_primary
                            } else {
                                p.text_secondary
                            };
                            let icon_r = Rect::from_center_size(
                                rect.center(),
                                Vec2::splat((seg_sz.y * 0.62).max(12.0)),
                            );
                            paint_view_icon(ui.painter(), icon_r, kind, icon_col);
                            if resp
                                .on_hover_text(format!("{} ({})", tr(lang, key_key), shortcut))
                                .clicked()
                            {
                                actions.push(UiAction::SetViewMode { pane_id, mode });
                            }
                        }
                    });
                });
        });
    });

    let bar_rect = ui.max_rect();
    ui.painter().line_segment(
        [
            Pos2::new(bar_rect.left() - 8.0, bar_rect.bottom() + 2.0),
            Pos2::new(bar_rect.right() + 8.0, bar_rect.bottom() + 2.0),
        ],
        Stroke::new(1.0_f32, p.border_subtle),
    );

    actions
}

fn measure_text_width(ui: &egui::Ui, text: &str) -> f32 {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), font_id, Color32::WHITE)
            .size()
            .x
    })
}

fn breadcrumb_segment_pill(
    ui: &mut egui::Ui,
    label: &str,
    is_last: bool,
    height: f32,
    p: &ThemePalette,
) -> egui::Response {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font_id.clone(), p.text_primary)
            .size()
            .x
    });
    let size = Vec2::new(text_w + 10.0, height.max(18.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let color = if is_last || resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font_id,
        color,
    );
    resp
}

fn toggle_icon_pill(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    height: f32,
    p: &ThemePalette,
    paint_icon: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font_id.clone(), p.text_primary)
            .size()
            .x
    });
    let icon_size = 13.0_f32;
    let total_w = 8.0 + icon_size + 5.0 + text_w + 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::click());

    let fill = if active {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    let stroke = if active {
        Stroke::new(1.2_f32, p.accent)
    } else {
        p.control_stroke()
    };
    let pill_r = CornerRadius::same(p.pill_radius().min(9));
    ui.painter().rect_filled(rect, pill_r, fill);
    ui.painter()
        .rect_stroke(rect, pill_r, stroke, egui::StrokeKind::Inside);

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 8.0, rect.center().y - icon_size * 0.5),
        Vec2::splat(icon_size),
    );
    // High-contrast text_primary on bg_selected (never low-contrast accent on bg_selected)
    let text_color = if active || resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    let icon_color = if active { p.accent } else { text_color };
    paint_icon(ui.painter(), icon_rect, icon_color);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 5.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font_id,
        text_color,
    );
    resp
}

fn path_breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    if let Some((server, share_opt)) = crate::model::parse_unc_parts(path) {
        let mut result = Vec::new();
        let server_root = PathBuf::from(format!("\\\\{server}"));
        result.push((format!("\\\\{server}"), server_root.clone()));

        if let Some(share) = share_opt {
            let mut acc = PathBuf::from(format!("\\\\{server}\\{share}\\"));
            result.push((share, acc.clone()));
            let raw = path.to_string_lossy();
            let trimmed = raw
                .strip_prefix(r"\\?\UNC\")
                .unwrap_or(raw.trim_start_matches(['\\', '/']));
            for part in trimmed
                .split(['\\', '/'])
                .filter(|s| !s.is_empty())
                .skip(2)
            {
                acc.push(part);
                result.push((part.to_string(), acc.clone()));
            }
        }
        return result;
    }

    let mut result = Vec::new();
    let mut acc = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
            }
            Component::RootDir => {
                acc.push(comp.as_os_str());
                // Strip redundant trailing `\` on Windows drive root chip (`C:` instead of `C:\`)
                let raw = acc.display().to_string();
                let label = if raw.len() == 3 && raw.ends_with('\\') {
                    raw[..2].to_string()
                } else {
                    raw
                };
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
