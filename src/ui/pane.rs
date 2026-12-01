use crate::model::{tr, Language};
use crate::ui::file_views::render_file_view;
use crate::ui::icons::paint_folder_icon;
use crate::ui::{shared_state, DragPathsPayload, PaneState, UiAction, UiContextSnapshot};
use egui::{Align, Color32, CornerRadius, DragAndDrop, Frame, Id, Key, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, TextEdit, Vec2};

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

    let border_color = if snap.dual_pane && is_active {
        p.accent
    } else {
        p.border
    };
    let border_width = if snap.dual_pane && is_active { 1.5_f32 } else { 1.0_f32 };

    let outer = Frame::new()
        .fill(p.bg_primary)
        .stroke(Stroke::new(border_width, border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(4));

    let frame_resp = ui
        .push_id(("velofm_pane_scope", pane_id), |ui| {
            outer.show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.set_clip_rect(ui.max_rect());

        // 1. Tab Strip
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let tab_count = pane.tabs.len();

            egui::ScrollArea::horizontal()
                .id_salt(("pane_tabs_scroll", pane_id))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_width((ui.available_width() - 140.0).max(80.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        for idx in 0..tab_count {
                            let is_tab_active = idx == pane.active_tab;
                            let tab_title = pane.tabs[idx].title.clone();
                            let tab_path = pane.tabs[idx].path.clone();

                            let tab_fill = if is_tab_active {
                                p.bg_selected
                            } else {
                                p.bg_secondary
                            };
                            let tab_stroke = if is_tab_active {
                                Stroke::new(1.0_f32, p.accent)
                            } else {
                                Stroke::new(1.0_f32, p.border)
                            };

                            let tab_frame = Frame::new()
                                .fill(tab_fill)
                                .stroke(tab_stroke)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(7, 3));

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
                                            paint_folder_icon(
                                                ui.painter(),
                                                icon_rect,
                                                if is_tab_active { p.accent } else { p.text_muted },
                                                p.border,
                                            );
                                            let title_display = if tab_title.chars().count() > 22 {
                                                let s: String = tab_title.chars().take(20).collect();
                                                format!("{s}…")
                                            } else {
                                                tab_title.clone()
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(title_display).small().color(
                                                        if is_tab_active {
                                                            p.text_primary
                                                        } else {
                                                            p.text_secondary
                                                        },
                                                    ),
                                                )
                                                .selectable(false),
                                            );
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if body_resp.clicked() {
                                        select_tab_clicked = true;
                                    }
                                    if body_resp.middle_clicked() && tab_count > 1 {
                                        close_tab_clicked = true;
                                    }
                                    if tab_count > 1
                                        && ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("×").small().color(p.text_muted),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                            )
                                            .clicked()
                                    {
                                        close_tab_clicked = true;
                                    }
                                });
                            });
                            let resp = frame_inner.response;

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
                            resp.clone().on_hover_text(tab_path.display().to_string());

                            // Drop-onto-tab support
                            if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
                                if resp.hovered() {
                                    ui.painter().rect_stroke(
                                        resp.rect,
                                        CornerRadius::same(4),
                                        Stroke::new(1.5_f32, p.accent_hover),
                                        egui::StrokeKind::Inside,
                                    );
                                    if ui.input(|i| i.pointer.any_released()) {
                                        let is_copy = ui.input(|i| i.modifiers.ctrl);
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

                            if is_tab_active {
                                let underline = Rect::from_min_max(
                                    Pos2::new(resp.rect.left() + 4.0, resp.rect.bottom() - 2.0),
                                    Pos2::new(resp.rect.right() - 4.0, resp.rect.bottom()),
                                );
                                ui.painter().rect_filled(underline, CornerRadius::ZERO, p.accent);
                            }
                        }
                    });
                });

            // '+' new tab button
            if ui
                .add(
                    egui::Button::new(RichText::new("+").strong().color(p.text_primary))
                        .fill(p.bg_secondary)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(4)),
                )
                .on_hover_text("Ctrl+T")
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
                            28,
                        ))
                        .stroke(Stroke::new(1.0_f32, p.accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("⎇ {branch}"))
                                    .small()
                                    .strong()
                                    .color(p.accent),
                            );
                        });
                }
            });
        });

        ui.separator();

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
            Frame::new()
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let prompt = if ic.is_dir {
                            tr(lang, "modal.new_folder_prompt")
                        } else {
                            tr(lang, "modal.new_file_prompt")
                        };
                        ui.label(RichText::new(prompt).strong().color(p.accent));
                        let edit_id = Id::new(("velofm_inline_create", pane_id));
                        let resp = ui.add(
                            TextEdit::singleline(&mut ic.text)
                                .id(edit_id)
                                .desired_width(220.0),
                        );
                        if ic.focus_pending {
                            resp.request_focus();
                            ic.focus_pending = false;
                        }
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        let esc = ui.input(|i| i.key_pressed(Key::Escape));
                        if ui.button(tr(lang, "modal.create")).clicked() || (enter && resp.has_focus())
                        {
                            let trimmed = ic.text.trim().to_string();
                            if !trimmed.is_empty() {
                                if ic.is_dir {
                                    actions.push(UiAction::CreateFolder {
                                        parent: ic.parent.clone(),
                                        name: trimmed,
                                    });
                                } else {
                                    actions.push(UiAction::CreateFile {
                                        parent: ic.parent.clone(),
                                        name: trimmed,
                                    });
                                }
                            }
                            close_ic = true;
                        }
                        if ui.button(tr(lang, "modal.cancel")).clicked() || esc {
                            close_ic = true;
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

        // 3. Active filter / tag filter summary pill
        let active_tag_filter = {
            let shared = shared_state(ui.ctx());
            let guard = shared.lock().unwrap();
            guard.active_tag_filter
        };
        let tab_ref = pane.current_tab();
        if !tab_ref.filter_text.is_empty() || active_tag_filter.is_some() {
            ui.horizontal(|ui| {
                if !tab_ref.filter_text.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "Filter: \"{}\" ({}/{})",
                            tab_ref.filter_text,
                            tab_ref.filtered_indices.len(),
                            tab_ref.entries.len()
                        ))
                        .small()
                        .color(p.info),
                    );
                    if ui.small_button("×").clicked() {
                        actions.push(UiAction::SetFilter {
                            pane_id,
                            text: String::new(),
                        });
                    }
                }
                if let Some(tag) = active_tag_filter {
                    ui.label(
                        RichText::new(format!("Tag: {}", tr(lang, tag.i18n_key())))
                            .small()
                            .color(crate::ui::theme::ThemePalette::tag_color(tag)),
                    );
                    if ui.small_button(tr(lang, "tag.clear")).clicked() {
                        actions.push(UiAction::FilterByTag(None));
                    }
                }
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
                        ui.label(RichText::new(err_text).color(p.error));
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

    // Drop onto pane background (e.g. dragging from opposite pane into empty area of this pane)
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        if payload.source_pane_id != pane_id
            && frame_resp.response.hovered()
            && ui.input(|i| i.pointer.any_released())
            && !actions
                .iter()
                .any(|a| matches!(a, UiAction::MoveItems { .. } | UiAction::CopyItems { .. }))
        {
            let dest_dir = pane.current_tab().path.clone();
            let is_copy = ui.input(|i| i.modifiers.ctrl);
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

    let _ = Language::En;
    actions
}
