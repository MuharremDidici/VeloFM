use crate::model::{tr, DragDropPolicy};
use crate::ui::file_views::render_file_view;
use crate::ui::icons::{
    icon_button, paint_branch_icon, paint_folder_icon, paint_nav_icon, paint_tag_dot, NavIconKind,
};
use crate::ui::theme::with_alpha;
use crate::ui::widgets::{modern_button_small, modern_text_edit, ButtonVariant};
use crate::ui::{shared_state, DragPathsPayload, PaneState, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, DragAndDrop, Frame, Id, Key, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, Vec2,
};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy)]
struct DragTabPayload {
    pane_id: usize,
    tab_idx: usize,
}

/// Returns `true` when `a` and `b` reside on the same Windows drive/UNC root or POSIX root.
pub fn paths_share_volume(a: &Path, b: &Path) -> bool {
    let prefix_of = |p: &Path| -> Option<String> {
        for comp in p.components() {
            if let Component::Prefix(pre) = comp {
                return Some(pre.as_os_str().to_string_lossy().to_ascii_lowercase());
            }
        }
        None
    };
    match (prefix_of(a), prefix_of(b)) {
        (Some(pa), Some(pb)) => pa == pb,
        (None, None) => true,
        _ => false,
    }
}

/// Resolves whether an internal drag-and-drop operation should Copy (`true`) or Move (`false`),
/// honoring `Ctrl` (force Copy), `Shift` (force Move), and `DragDropPolicy`.
pub fn resolve_drop_is_copy(
    ctx: &egui::Context,
    policy: DragDropPolicy,
    sources: &[PathBuf],
    dest_dir: &Path,
) -> bool {
    let (ctrl, shift) = ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
    if ctrl {
        return true;
    }
    if shift {
        return false;
    }
    match policy {
        DragDropPolicy::AlwaysCopy => true,
        DragDropPolicy::AlwaysMove => false,
        DragDropPolicy::AutoVolume => {
            if let Some(first) = sources.first() {
                !paths_share_volume(first, dest_dir)
            } else {
                false
            }
        }
    }
}

/// Renders a single file explorer pane including its tab strip, filter/inline-create banner, and file view.
pub fn render_pane(
    ui: &mut egui::Ui,
    pane: &mut PaneState,
    is_active: bool,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;
    let pane_id = pane.id;

    let outer = Frame::new()
        .fill(p.bg_primary)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::ZERO);

    let frame_resp = ui
        .push_id(("velofm_pane_scope", pane_id), |ui| {
            outer.show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.set_clip_rect(ui.max_rect());

                // 1. Top Tab Strip Header (top-attached folder tabs OR detached Arc/Bento pill tabs)
                let floating_tabs = p.floating_tabs();
                let header_rect = ui.available_rect_before_wrap();
                let header_rounding = if p.floating_islands() {
                    CornerRadius {
                        nw: p.card_radius(),
                        ne: p.card_radius(),
                        sw: 0,
                        se: 0,
                    }
                } else {
                    CornerRadius::ZERO
                };
                let tab_header_frame = Frame::new()
                    .fill(p.bg_secondary)
                    .stroke(Stroke::NONE)
                    .corner_radius(header_rounding)
                    .inner_margin(Margin {
                        left: 6,
                        top: 4,
                        right: 6,
                        bottom: if floating_tabs { 4 } else { 0 },
                    });

                let header_resp = tab_header_frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let tab_count = pane.tabs.len();
                        let max_title_chars = if snap.config.compact_tab_titles { 13 } else { 22 };
                        let tab_h_pad = if snap.config.compact_tab_titles { 6 } else { 9 };

                        egui::ScrollArea::horizontal()
                            .id_salt(("pane_tabs_scroll", pane_id))
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .max_width((ui.available_width() - 140.0).max(80.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let mut tab_rects: Vec<(usize, Rect)> = Vec::with_capacity(tab_count);
                                    for idx in 0..tab_count {
                                        let is_tab_active = idx == pane.active_tab;
                                        let tab_title = pane.tabs[idx].title.clone();
                                        let tab_path = pane.tabs[idx].path.clone();

                                        let tab_fill = if is_tab_active {
                                            if floating_tabs {
                                                p.bg_elevated
                                            } else {
                                                p.bg_primary
                                            }
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        let tab_stroke = if is_tab_active {
                                            p.control_stroke()
                                        } else {
                                            Stroke::NONE
                                        };
                                        let tab_rounding = if floating_tabs {
                                            CornerRadius::same(p.pill_radius())
                                        } else {
                                            let r = p.btn_radius().min(7);
                                            CornerRadius {
                                                nw: r,
                                                ne: r,
                                                sw: 0,
                                                se: 0,
                                            }
                                        };

                                        let tab_frame = Frame::new()
                                            .fill(tab_fill)
                                            .stroke(tab_stroke)
                                            .corner_radius(tab_rounding)
                                            .inner_margin(Margin::symmetric(tab_h_pad, 4));

                                        let tab_hover_id = Id::new(("velofm_tab_hovered", pane_id, idx));
                                        let was_hovered = ui
                                            .ctx()
                                            .data(|d| d.get_temp::<bool>(tab_hover_id))
                                            .unwrap_or(false);

                                        let mut close_tab_clicked = false;
                                        let mut select_tab_clicked = false;
                                        let frame_inner = tab_frame.show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                let body_resp = ui
                                                    .horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 5.0;
                                                        let (icon_rect, _) = ui.allocate_exact_size(
                                                            Vec2::splat(13.0),
                                                            Sense::hover(),
                                                        );
                                                        let folder_col = if is_tab_active {
                                                            if snap.config.show_folder_icons_color {
                                                                Color32::from_rgb(0xE8, 0xB3, 0x49)
                                                            } else {
                                                                p.accent
                                                            }
                                                        } else {
                                                            p.text_muted
                                                        };
                                                        paint_folder_icon(
                                                            ui.painter(),
                                                            icon_rect,
                                                            folder_col,
                                                            p.border,
                                                        );
                                                        let title_display = if tab_title
                                                            .chars()
                                                            .count()
                                                            > max_title_chars
                                                        {
                                                            let s: String = tab_title
                                                                .chars()
                                                                .take(max_title_chars.saturating_sub(1))
                                                                .collect();
                                                            format!("{s}…")
                                                        } else {
                                                            tab_title.clone()
                                                        };
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(title_display)
                                                                    .small()
                                                                    .color(if is_tab_active {
                                                                        p.text_primary
                                                                    } else {
                                                                        p.text_secondary
                                                                    }),
                                                            )
                                                            .selectable(false),
                                                        );
                                                    })
                                                    .response
                                                    .interact(Sense::click_and_drag());

                                                if tab_count > 1 && body_resp.drag_started() {
                                                    DragAndDrop::set_payload(
                                                        ui.ctx(),
                                                        DragTabPayload {
                                                            pane_id,
                                                            tab_idx: idx,
                                                        },
                                                    );
                                                }
                                                if body_resp.clicked() {
                                                    select_tab_clicked = true;
                                                }
                                                if body_resp.middle_clicked() && tab_count > 1 {
                                                    close_tab_clicked = true;
                                                }

                                                if tab_count > 1 {
                                                    let show_close = is_tab_active || was_hovered;
                                                    if show_close {
                                                        if icon_button(
                                                            ui,
                                                            Vec2::splat(14.0),
                                                            true,
                                                            false,
                                                            p,
                                                            |painter, r, col| {
                                                                paint_nav_icon(
                                                                    painter,
                                                                    r,
                                                                    NavIconKind::Close,
                                                                    col,
                                                                );
                                                            },
                                                        )
                                                        .on_hover_text(tr(lang, "tab.close"))
                                                        .clicked()
                                                        {
                                                            close_tab_clicked = true;
                                                        }
                                                    } else {
                                                        ui.allocate_exact_size(
                                                            Vec2::splat(14.0),
                                                            Sense::hover(),
                                                        );
                                                    }
                                                }
                                            });
                                        });
                                        let resp = frame_inner.response;
                                        let hovered_now =
                                            ui.rect_contains_pointer(resp.rect);
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(tab_hover_id, hovered_now)
                                        });

                                        if !is_tab_active && hovered_now {
                                            ui.painter().rect_filled(
                                                resp.rect,
                                                tab_rounding,
                                                Color32::from_rgba_unmultiplied(
                                                    p.bg_hover.r(),
                                                    p.bg_hover.g(),
                                                    p.bg_hover.b(),
                                                    110,
                                                ),
                                            );
                                        }

                                        // Flat top-attached active tab: single 2px top accent bar + seamless bottom into bg_primary
                                        if is_tab_active && !p.floating_tabs() {
                                            let top_accent = Rect::from_min_max(
                                                Pos2::new(resp.rect.left() + 4.0, resp.rect.top()),
                                                Pos2::new(
                                                    resp.rect.right() - 4.0,
                                                    resp.rect.top() + 2.0,
                                                ),
                                            );
                                            ui.painter().rect_filled(
                                                top_accent,
                                                CornerRadius::ZERO,
                                                p.accent,
                                            );
                                            // Cover the bottom stroke of the tab frame so it merges cleanly into bg_primary
                                            ui.painter().line_segment(
                                                [
                                                    Pos2::new(
                                                        resp.rect.left() + 1.0,
                                                        resp.rect.bottom(),
                                                    ),
                                                    Pos2::new(
                                                        resp.rect.right() - 1.0,
                                                        resp.rect.bottom(),
                                                    ),
                                                ],
                                                Stroke::new(2.0_f32, p.bg_primary),
                                            );
                                        }

                                        if close_tab_clicked {
                                            actions.push(UiAction::CloseTab {
                                                pane_id,
                                                tab_idx: idx,
                                            });
                                        } else if select_tab_clicked {
                                            actions.push(UiAction::FocusPane(pane_id));
                                            actions.push(UiAction::SelectTab {
                                                pane_id,
                                                tab_idx: idx,
                                            });
                                        }
                                        if resp.middle_clicked() && tab_count > 1 && !close_tab_clicked {
                                            actions.push(UiAction::CloseTab {
                                                pane_id,
                                                tab_idx: idx,
                                            });
                                        }

                                        // Full Tab right-click context menu
                                        resp.context_menu(|ui| {
                                            if ui.button(tr(lang, "tab.new")).clicked() {
                                                actions.push(UiAction::FocusPane(pane_id));
                                                actions.push(UiAction::NewTab(pane_id));
                                                ui.close_menu();
                                            }
                                            if ui.button(tr(lang, "tab.duplicate")).clicked() {
                                                actions.push(UiAction::DuplicateTab {
                                                    pane_id,
                                                    tab_idx: idx,
                                                });
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui
                                                .add_enabled(
                                                    tab_count > 1,
                                                    egui::Button::new(tr(lang, "tab.close")),
                                                )
                                                .clicked()
                                            {
                                                actions.push(UiAction::CloseTab {
                                                    pane_id,
                                                    tab_idx: idx,
                                                });
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(
                                                    tab_count > 1,
                                                    egui::Button::new(tr(lang, "tab.close_others")),
                                                )
                                                .clicked()
                                            {
                                                actions.push(UiAction::CloseOtherTabs {
                                                    pane_id,
                                                    keep_idx: idx,
                                                });
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(
                                                    idx + 1 < tab_count,
                                                    egui::Button::new(tr(lang, "tab.close_right")),
                                                )
                                                .clicked()
                                            {
                                                actions.push(UiAction::CloseTabsToRight {
                                                    pane_id,
                                                    from_idx: idx,
                                                });
                                                ui.close_menu();
                                            }
                                            if ui.button(tr(lang, "tab.reopen")).clicked() {
                                                actions.push(UiAction::ReopenClosedTab(pane_id));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui.button(tr(lang, "tab.copy_path")).clicked() {
                                                actions.push(UiAction::CopyPathText(vec![
                                                    tab_path.clone(),
                                                ]));
                                                ui.close_menu();
                                            }
                                            if snap.dual_pane
                                                && ui
                                                    .button(tr(lang, "tab.open_other_pane"))
                                                    .clicked()
                                            {
                                                actions.push(UiAction::OpenTabInOtherPane {
                                                    pane_id,
                                                    tab_idx: idx,
                                                });
                                                ui.close_menu();
                                            }
                                        });

                                        resp.clone().on_hover_text(tab_path.display().to_string());
                                        tab_rects.push((idx, resp.rect));

                                        // Drop-onto-tab support using DragDropPolicy + volume logic
                                        if let Some(payload) =
                                            DragAndDrop::payload::<DragPathsPayload>(ui.ctx())
                                        {
                                            if resp.hovered() {
                                                ui.painter().rect_stroke(
                                                    resp.rect,
                                                    CornerRadius::same(4),
                                                    Stroke::new(1.5_f32, p.accent_hover),
                                                    egui::StrokeKind::Inside,
                                                );
                                                if ui.input(|i| i.pointer.any_released()) {
                                                    let is_copy = resolve_drop_is_copy(
                                                        ui.ctx(),
                                                        snap.config.drag_drop_policy,
                                                        &payload.paths,
                                                        &tab_path,
                                                    );
                                                    if is_copy {
                                                        actions.push(UiAction::CopyItems {
                                                            pane_id,
                                                            sources: payload.paths.clone(),
                                                            dest_dir: tab_path,
                                                        });
                                                    } else {
                                                        actions.push(UiAction::MoveItems {
                                                            pane_id,
                                                            sources: payload.paths.clone(),
                                                            dest_dir: tab_path,
                                                        });
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    // Tab drag-to-reorder insertion indicator & drop commit
                                    if let Some(drag_tab) =
                                        DragAndDrop::payload::<DragTabPayload>(ui.ctx())
                                    {
                                        if drag_tab.pane_id == pane_id && tab_rects.len() > 1 {
                                            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                                                let mut insert_idx = tab_rects.len();
                                                let mut bar_x = tab_rects
                                                    .last()
                                                    .map(|(_, r)| r.right() + 1.0)
                                                    .unwrap_or(pos.x);
                                                let top = tab_rects[0].1.top() + 2.0;
                                                let bottom = tab_rects[0].1.bottom() - 2.0;
                                                for (t_idx, r) in &tab_rects {
                                                    if pos.x < r.center().x {
                                                        insert_idx = *t_idx;
                                                        bar_x = r.left() - 1.0;
                                                        break;
                                                    }
                                                }
                                                ui.painter().line_segment(
                                                    [Pos2::new(bar_x, top), Pos2::new(bar_x, bottom)],
                                                    Stroke::new(2.5_f32, p.accent),
                                                );
                                                if ui.input(|i| i.pointer.any_released()) {
                                                    let to_idx = if insert_idx > drag_tab.tab_idx {
                                                        insert_idx.saturating_sub(1)
                                                    } else {
                                                        insert_idx
                                                    };
                                                    if to_idx != drag_tab.tab_idx
                                                        && to_idx < tab_count
                                                    {
                                                        actions.push(UiAction::ReorderTab {
                                                            pane_id,
                                                            from_idx: drag_tab.tab_idx,
                                                            to_idx,
                                                        });
                                                    }
                                                    DragAndDrop::clear_payload(ui.ctx());
                                                }
                                            }
                                        }
                                    }
                                });
                            });

                        // '+' new tab button
                        if icon_button(
                            ui,
                            Vec2::splat(22.0),
                            true,
                            false,
                            p,
                            |painter, r, col| {
                                paint_nav_icon(painter, r, NavIconKind::Plus, col);
                            },
                        )
                        .on_hover_text(format!("{} (Ctrl+T)", tr(lang, "tab.new")))
                        .clicked()
                        {
                            actions.push(UiAction::FocusPane(pane_id));
                            actions.push(UiAction::NewTab(pane_id));
                        }

                        // Right-aligned Git branch pill & loading badge
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let tab = pane.current_tab();
                            if tab.loading {
                                ui.spinner();
                            }
                            if let Some(branch) = &tab.git_branch {
                                Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied(
                                        p.accent.r(),
                                        p.accent.g(),
                                        p.accent.b(),
                                        26,
                                    ))
                                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let (br_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(11.0),
                                                Sense::hover(),
                                            );
                                            paint_branch_icon(ui.painter(), br_rect, p.accent);
                                            ui.label(
                                                RichText::new(branch)
                                                    .small()
                                                    .strong()
                                                    .color(p.text_primary),
                                            );
                                        });
                                    });
                            }
                        });
                    });
                });

                // Subtle 1px bottom hairline beneath tab strip + 2px top active-pane accent indicator in dual-pane
                let h_rect = header_resp.response.rect;
                ui.painter().line_segment(
                    [
                        Pos2::new(h_rect.left(), h_rect.bottom()),
                        Pos2::new(h_rect.right(), h_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, p.border),
                );
                if snap.dual_pane {
                    let top_col = if is_active { p.accent } else { p.border_subtle };
                    ui.painter().line_segment(
                        [
                            Pos2::new(header_rect.left(), header_rect.top() + 1.0),
                            Pos2::new(header_rect.right(), header_rect.top() + 1.0),
                        ],
                        Stroke::new(if is_active { 2.0_f32 } else { 1.0_f32 }, top_col),
                    );
                }

                // 2. Inline New Folder / New File bar (if active for this pane)
                let inline_create = {
                    let shared = shared_state(ui.ctx());
                    let guard = shared.lock().unwrap();
                    guard
                        .inline_create
                        .as_ref()
                        .filter(|ic| ic.pane_id == pane_id)
                        .cloned()
                };
                if let Some(mut ic) = inline_create {
                    let mut close_ic = false;
                    let trimmed = ic.text.trim();
                    let has_invalid_chars = trimmed
                        .chars()
                        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
                        || matches!(trimmed, "." | "..");
                    let can_commit = !trimmed.is_empty() && !has_invalid_chars;
                    let border_col = if has_invalid_chars { p.error } else { p.accent };
                    Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, border_col))
                        .corner_radius(CornerRadius::same(p.card_radius().min(6)))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let prompt = if ic.is_dir {
                                    tr(lang, "modal.new_folder_prompt")
                                } else {
                                    tr(lang, "modal.new_file_prompt")
                                };
                                ui.label(RichText::new(prompt).strong().color(p.text_primary));
                                let resp = modern_text_edit(
                                    ui,
                                    &mut ic.text,
                                    prompt,
                                    220.0,
                                    false,
                                    p,
                                );
                                if ic.focus_pending {
                                    resp.request_focus();
                                    if !ic.is_dir {
                                        let stem_chars = if let Some(dot) = ic.text.rfind('.') {
                                            if dot > 0 {
                                                ic.text[..dot].chars().count()
                                            } else {
                                                ic.text.chars().count()
                                            }
                                        } else {
                                            ic.text.chars().count()
                                        };
                                        if let Some(mut state) =
                                            egui::TextEdit::load_state(ui.ctx(), resp.id)
                                        {
                                            state.cursor.set_char_range(Some(
                                                egui::text::CCursorRange::two(
                                                    egui::text::CCursor::new(0),
                                                    egui::text::CCursor::new(stem_chars),
                                                ),
                                            ));
                                            state.store(ui.ctx(), resp.id);
                                        }
                                    }
                                    ic.focus_pending = false;
                                }
                                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                                let esc = ui.input(|i| i.key_pressed(Key::Escape));
                                if (modern_button_small(
                                    ui,
                                    tr(lang, "modal.create"),
                                    ButtonVariant::Primary,
                                    can_commit,
                                    p,
                                )
                                .clicked()
                                    || (enter && resp.has_focus()))
                                    && can_commit
                                {
                                    let name = ic.text.trim().to_string();
                                    if ic.is_dir {
                                        actions.push(UiAction::CreateFolder {
                                            parent: ic.parent.clone(),
                                            name,
                                        });
                                    } else {
                                        actions.push(UiAction::CreateFile {
                                            parent: ic.parent.clone(),
                                            name,
                                        });
                                    }
                                    close_ic = true;
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "modal.cancel"),
                                    ButtonVariant::Secondary,
                                    true,
                                    p,
                                )
                                .clicked()
                                    || esc
                                {
                                    close_ic = true;
                                }
                                if has_invalid_chars {
                                    ui.label(
                                        RichText::new(tr(lang, "rename.invalid_char"))
                                            .small()
                                            .color(p.error),
                                    );
                                }
                            });
                        });
                    let shared = shared_state(ui.ctx());
                    let mut g = shared.lock().unwrap();
                    if close_ic {
                        g.inline_create = None;
                    } else {
                        g.inline_create = Some(ic);
                    }
                }

                // 3. Localized active filter / tag filter summary chips
                let active_tag_filter = {
                    let shared = shared_state(ui.ctx());
                    let guard = shared.lock().unwrap();
                    guard.active_tag_filter
                };
                let tab_ref = pane.current_tab();
                if !tab_ref.filter_text.is_empty() || active_tag_filter.is_some() {
                    Frame::new()
                        .fill(p.bg_secondary)
                        .stroke(Stroke::NONE)
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if !tab_ref.filter_text.is_empty() {
                                    Frame::new()
                                        .fill(p.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}: \"{}\" ({}/{})",
                                                        tr(lang, "view.filter_prefix"),
                                                        tab_ref.filter_text,
                                                        tab_ref.filtered_indices.len(),
                                                        tab_ref.entries.len()
                                                    ))
                                                    .small()
                                                    .color(p.text_primary),
                                                );
                                                if icon_button(
                                                    ui,
                                                    Vec2::splat(14.0),
                                                    true,
                                                    false,
                                                    p,
                                                    |painter, r, col| {
                                                        paint_nav_icon(
                                                            painter,
                                                            r,
                                                            NavIconKind::Close,
                                                            col,
                                                        );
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
                                }
                                if let Some(tag) = active_tag_filter {
                                    let tag_col = crate::ui::theme::ThemePalette::tag_color(tag);
                                    Frame::new()
                                        .fill(p.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                let (dot_rect, _) = ui.allocate_exact_size(
                                                    Vec2::splat(10.0),
                                                    Sense::hover(),
                                                );
                                                paint_tag_dot(
                                                    ui.painter(),
                                                    dot_rect.center(),
                                                    4.0,
                                                    tag,
                                                    p.border,
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}: {}",
                                                        tr(lang, "view.tag_prefix"),
                                                        tr(lang, tag.i18n_key())
                                                    ))
                                                    .small()
                                                    .color(p.text_primary),
                                                );
                                                let _ = tag_col;
                                                if icon_button(
                                                    ui,
                                                    Vec2::splat(14.0),
                                                    true,
                                                    false,
                                                    p,
                                                    |painter, r, col| {
                                                        paint_nav_icon(
                                                            painter,
                                                            r,
                                                            NavIconKind::Close,
                                                            col,
                                                        );
                                                    },
                                                )
                                                .on_hover_text(tr(lang, "tag.clear"))
                                                .clicked()
                                                {
                                                    actions.push(UiAction::FilterByTag(None));
                                                }
                                            });
                                        });
                                }
                            });
                        });
                }

                // 4. Error banner if directory load failed
                if let Some(err) = &pane.current_tab().error {
                    let err_text = err.clone();
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(
                            p.error.r(),
                            p.error.g(),
                            p.error.b(),
                            28,
                        ))
                        .stroke(Stroke::new(1.0_f32, p.error))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(err_text).color(p.text_primary));
                                if ui.button(tr(lang, "nav.refresh")).clicked() {
                                    actions.push(UiAction::RefreshPane(pane_id));
                                }
                            });
                        });
                }

                // 5. Virtualized File View
                let tab = pane.current_tab_mut();
                let view_actions = render_file_view(ui, pane_id, tab, snap);
                actions.extend(view_actions);
            })
        })
        .inner;

    // Focus pane on any pointer press inside without registering an occluding click widget on top of children
    if !is_active
        && ui.input(|i| i.pointer.primary_pressed())
        && ui.rect_contains_pointer(frame_resp.response.rect)
    {
        actions.push(UiAction::FocusPane(pane_id));
    }

    // Drop onto pane background (using DragDropPolicy + volume logic)
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        if payload.source_pane_id != pane_id && frame_resp.response.hovered() {
            let drop_r = frame_resp.response.rect;
            ui.painter().rect_filled(
                drop_r,
                CornerRadius::same(p.card_radius()),
                with_alpha(p.accent, 18),
            );
            ui.painter().rect_stroke(
                drop_r,
                CornerRadius::same(p.card_radius()),
                Stroke::new(2.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released())
                && !actions
                    .iter()
                    .any(|a| matches!(a, UiAction::MoveItems { .. } | UiAction::CopyItems { .. }))
            {
                let dest_dir = pane.current_tab().path.clone();
                let is_copy = resolve_drop_is_copy(
                    ui.ctx(),
                    snap.config.drag_drop_policy,
                    &payload.paths,
                    &dest_dir,
                );
                if is_copy {
                    actions.push(UiAction::CopyItems {
                        pane_id,
                        sources: payload.paths.clone(),
                        dest_dir,
                    });
                } else {
                    actions.push(UiAction::MoveItems {
                        pane_id,
                        sources: payload.paths.clone(),
                        dest_dir,
                    });
                }
            }
        }
    }

    actions
}
