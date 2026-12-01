use crate::model::{format_bytes, tr, FileEntry, Language, SortColumn, SortDirection, TagColor, ViewMode};
use crate::ui::icons::{paint_entry_icon, paint_git_pill, paint_tag_dot};
use crate::ui::{shared_state, DragPathsPayload, InlineRenameState, TabState, UiAction, UiContextSnapshot};
use chrono::{DateTime, Local};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{
    Align, Align2, Color32, ColorImage, CornerRadius, DragAndDrop, FontId, Id, Key, Layout, Pos2,
    Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, TextureHandle, TextureOptions, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const THUMB_CAPACITY: usize = 240;
const THUMB_MAX_PENDING: usize = 32;

struct DecodedThumb {
    path: PathBuf,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

struct ThumbnailCache {
    textures: HashMap<PathBuf, TextureHandle>,
    lru: VecDeque<PathBuf>,
    pending: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    tx: Sender<DecodedThumb>,
    rx: Receiver<DecodedThumb>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            textures: HashMap::new(),
            lru: VecDeque::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            tx,
            rx,
        }
    }
}

impl ThumbnailCache {
    fn drain(&mut self, ctx: &egui::Context) {
        while let Ok(item) = self.rx.try_recv() {
            self.pending.remove(&item.path);
            if item.rgba.is_empty() || item.width == 0 || item.height == 0 {
                self.failed.insert(item.path);
                continue;
            }
            let img = ColorImage::from_rgba_unmultiplied([item.width, item.height], &item.rgba);
            let tex = ctx.load_texture(
                format!("thumb:{}", item.path.display()),
                img,
                TextureOptions::LINEAR,
            );
            if self.textures.insert(item.path.clone(), tex).is_none() {
                self.lru.push_back(item.path);
            }
            while self.lru.len() > THUMB_CAPACITY {
                if let Some(old) = self.lru.pop_front() {
                    self.textures.remove(&old);
                }
            }
        }
    }

    fn get_or_request(&mut self, ctx: &egui::Context, path: &Path) -> Option<&TextureHandle> {
        if self.textures.contains_key(path) {
            return self.textures.get(path);
        }
        if !self.pending.contains(path)
            && !self.failed.contains(path)
            && self.pending.len() < THUMB_MAX_PENDING
        {
            let path_buf = path.to_path_buf();
            self.pending.insert(path_buf.clone());
            let tx = self.tx.clone();
            let ctx_clone = ctx.clone();
            rayon::spawn(move || {
                let decoded = match image::open(&path_buf) {
                    Ok(img) => {
                        let thumb = img.thumbnail(96, 96).to_rgba8();
                        let w = thumb.width() as usize;
                        let h = thumb.height() as usize;
                        DecodedThumb {
                            path: path_buf,
                            width: w,
                            height: h,
                            rgba: thumb.into_raw(),
                        }
                    }
                    Err(_) => DecodedThumb {
                        path: path_buf,
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                    },
                };
                let _ = tx.send(decoded);
                ctx_clone.request_repaint();
            });
        }
        None
    }
}

fn thumb_cache(ctx: &egui::Context) -> Arc<Mutex<ThumbnailCache>> {
    let id = Id::new("velofm_thumb_cache");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(ThumbnailCache::default())))
            .clone()
    })
}

/// Renders virtualized Details, Grid, or CompactList file views for a tab.
pub fn render_file_view(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;

    if tab.filtered_indices.is_empty() {
        let empty_rect = ui.available_rect_before_wrap();
        let bg_resp = ui.allocate_rect(empty_rect, Sense::click());
        ui.painter().text(
            empty_rect.center(),
            Align2::CENTER_CENTER,
            if tab.loading {
                tr(lang, "preview.loading")
            } else {
                tr(lang, "status.empty_dir")
            },
            FontId::proportional(snap.density.font_size()),
            p.text_muted,
        );
        background_context_menu(&bg_resp, pane_id, &tab.path, tab.view_mode, snap, &mut actions);
        return actions;
    }

    match tab.view_mode {
        ViewMode::Details => {
            render_details_table(ui, pane_id, tab, snap, &mut actions);
        }
        ViewMode::Grid => {
            render_grid_view(ui, pane_id, tab, snap, &mut actions);
        }
        ViewMode::CompactList => {
            render_compact_list(ui, pane_id, tab, snap, &mut actions);
        }
    }

    // Floating Type-Ahead jump badge
    let typeahead_txt = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        if g.typeahead_pane == Some(pane_id)
            && !g.typeahead_query.is_empty()
            && g.typeahead_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(900))
        {
            Some(g.typeahead_query.clone())
        } else {
            None
        }
    };
    if let Some(q) = typeahead_txt {
        let pos = ui.max_rect().left_bottom() + Vec2::new(12.0, -32.0);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::new(("typeahead_pill", pane_id)),
        ));
        let galley = painter.layout_no_wrap(format!("🔎 {q}"), FontId::proportional(12.5), p.text_primary);
        let pill = Rect::from_min_size(pos, galley.size() + Vec2::new(14.0, 6.0));
        painter.rect_filled(pill, CornerRadius::same(6), p.bg_elevated);
        painter.rect_stroke(pill, CornerRadius::same(6), Stroke::new(1.0_f32, p.accent), egui::StrokeKind::Inside);
        painter.galley(pos + Vec2::new(7.0, 3.0), galley, p.text_primary);
    }

    // Paint floating drag badge while dragging files
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let badge_pos = pos + Vec2::new(14.0, 14.0);
            let is_copy = ui.input(|i| i.modifiers.ctrl);
            let op_label = if is_copy { "Copy" } else { "Move" };
            let text = format!("{} {} item(s)", op_label, payload.paths.len());
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("drag_pill"),
            ));
            let galley = painter.layout_no_wrap(text, FontId::proportional(12.5), p.text_primary);
            let pill_rect = Rect::from_min_size(badge_pos, galley.size() + Vec2::new(14.0, 8.0));
            painter.rect_filled(pill_rect, CornerRadius::same(6), p.bg_elevated);
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(6),
                Stroke::new(1.2_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            painter.galley(badge_pos + Vec2::new(7.0, 4.0), galley, p.text_primary);
        }
    }

    actions
}

fn render_details_table(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let lang = snap.lang;
    let row_h = snap.density.row_height();
    let total_rows = tab.filtered_indices.len();

    let (mut inline_rename, cut_paths) = {
        let shared = shared_state(ui.ctx());
        let guard = shared.lock().unwrap();
        (
            guard
                .inline_rename
                .as_ref()
                .filter(|r| r.pane_id == pane_id)
                .cloned(),
            guard.cut_paths.clone(),
        )
    };
    let mut rename_updated = false;
    let mut rename_done = false;
    let scroll_target = if tab.scroll_to_cursor {
        tab.scroll_to_cursor = false;
        tab.cursor_index.filter(|&i| i < total_rows)
    } else {
        None
    };

    let avail_w = ui.available_width();
    let show_attrs = avail_w >= 560.0;
    let show_type = avail_w >= 460.0;

    let mut table = TableBuilder::new(ui)
        .id_salt(("velofm_details_table", pane_id, tab.id))
        .striped(true)
        .resizable(true)
        .cell_layout(Layout::left_to_right(Align::Center))
        .sense(Sense::click_and_drag())
        .column(Column::remainder().at_least(100.0)) // Name
        .column(Column::initial(78.0).at_least(56.0)); // Size
    if show_type {
        table = table.column(Column::initial(78.0).at_least(54.0)); // Type
    }
    table = table.column(Column::initial(114.0).at_least(86.0)); // Modified
    if show_attrs {
        table = table.column(Column::initial(56.0).at_least(44.0)); // Attributes
    }
    table = table
        .column(Column::initial(30.0).at_least(26.0)) // Git
        .column(Column::initial(38.0).at_least(32.0)); // Tag
    if let Some(row_idx) = scroll_target {
        table = table.scroll_to_row(row_idx, None);
    }

    let table_resp = table
        .header(row_h.max(24.0), |mut header| {
            header.col(|ui| {
                sort_header_button(ui, tr(lang, "col.name"), SortColumn::Name, tab, pane_id, p, actions);
            });
            header.col(|ui| {
                sort_header_button(ui, tr(lang, "col.size"), SortColumn::Size, tab, pane_id, p, actions);
            });
            if show_type {
                header.col(|ui| {
                    sort_header_button(ui, tr(lang, "col.type"), SortColumn::Type, tab, pane_id, p, actions);
                });
            }
            header.col(|ui| {
                sort_header_button(ui, tr(lang, "col.modified"), SortColumn::Modified, tab, pane_id, p, actions);
            });
            if show_attrs {
                header.col(|ui| {
                    ui.label(RichText::new(tr(lang, "props.attributes")).small().strong().color(p.text_secondary));
                });
            }
            header.col(|ui| {
                ui.label(RichText::new(tr(lang, "col.git")).small().strong().color(p.text_secondary));
            });
            header.col(|ui| {
                let tag_lbl = match lang {
                    Language::En => "Tag",
                    Language::Tr => "Etiket",
                };
                ui.label(RichText::new(tag_lbl).small().strong().color(p.text_secondary));
            });
        })
        .body(|body| {
            body.rows(row_h, total_rows, |mut row| {
                let vis_idx = row.index();
                let entry_idx = tab.filtered_indices[vis_idx];
                let entry = tab.entries[entry_idx].clone();
                let is_selected = tab.selected.contains(&entry.path);
                let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                let is_renaming = inline_rename
                    .as_ref()
                    .is_some_and(|r| r.path == entry.path);

                row.set_selected(is_selected);

                // Col 0: Icon + Name (or inline rename TextEdit)
                row.col(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let icon_sz = (row_h - 8.0).clamp(14.0, 22.0);
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(icon_sz), Sense::hover());
                    paint_entry_icon(ui.painter(), icon_rect, &entry, p);

                    if is_renaming {
                        if let Some(ref mut ren) = inline_rename {
                            let (commit, cancel) = render_inline_rename_input(
                                ui,
                                pane_id,
                                &entry,
                                ren,
                                ui.available_width().max(100.0),
                            );
                            rename_updated = true;
                            if commit {
                                let trimmed = ren.text.trim().to_string();
                                if !trimmed.is_empty() && trimmed != entry.name {
                                    actions.push(UiAction::RenameItem {
                                        from: entry.path.clone(),
                                        new_name: trimmed,
                                    });
                                }
                                rename_done = true;
                            } else if cancel {
                                rename_done = true;
                            }
                        }
                    } else {
                        let display_name = format_display_name(&entry, snap.show_extensions);
                        let is_cut = cut_paths.contains(&entry.path);
                        let base_color = if entry.is_hidden() {
                            p.text_secondary
                        } else {
                            p.text_primary
                        };
                        let name_color = if is_cut {
                            Color32::from_rgba_unmultiplied(
                                base_color.r(),
                                base_color.g(),
                                base_color.b(),
                                128,
                            )
                        } else {
                            base_color
                        };
                        let label_txt = if is_cut {
                            format!("✂ {display_name}")
                        } else {
                            display_name
                        };
                        ui.add(
                            egui::Label::new(RichText::new(label_txt).color(name_color))
                                .truncate()
                                .selectable(false),
                        );
                    }
                });

                // Col 1: Size (with proportional inline bar + computed folder sizes)
                row.col(|ui| {
                    let effective_sz = if entry.is_dir() {
                        tab.folder_sizes.get(&entry.path).copied()
                    } else {
                        Some(entry.size)
                    };
                    if let Some(sz) = effective_sz {
                        if tab.max_item_size > 0 && sz > 0 {
                            let frac = (sz as f32 / tab.max_item_size as f32).clamp(0.04, 1.0);
                            let cell_r = ui.available_rect_before_wrap();
                            let bar_r = Rect::from_min_max(
                                Pos2::new(cell_r.left(), cell_r.bottom() - 3.0),
                                Pos2::new(cell_r.left() + cell_r.width() * frac, cell_r.bottom()),
                            );
                            ui.painter().rect_filled(
                                bar_r,
                                CornerRadius::same(1),
                                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 90),
                            );
                        }
                        let col = if entry.is_dir() { p.info } else { p.text_secondary };
                        ui.label(RichText::new(format_bytes(sz)).small().color(col));
                    } else {
                        ui.label(RichText::new("--").small().color(p.text_muted));
                    }
                });

                // Col 2: Type
                if show_type {
                    row.col(|ui| {
                        let kind_txt = entry_type_label(&entry, lang);
                        ui.add(
                            egui::Label::new(RichText::new(kind_txt).small().color(p.text_secondary))
                                .truncate()
                                .selectable(false),
                        );
                    });
                }

                // Col 3: Modified
                row.col(|ui| {
                    let date_str = format_modified(&entry);
                    ui.label(RichText::new(date_str).small().monospace().color(p.text_secondary));
                });

                // Col 4: Attributes
                if show_attrs {
                    row.col(|ui| {
                        let attrs = format_attributes(&entry);
                        ui.label(RichText::new(attrs).small().monospace().color(p.text_muted));
                    });
                }

                // Col 5: Git
                row.col(|ui| {
                    if let Some(status) = entry.git_status {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(20.0, 16.0), Sense::hover());
                        paint_git_pill(ui.painter(), rect, status, p);
                    }
                });

                // Col 6: Tag
                row.col(|ui| {
                    if let Some(t) = tag {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
                        paint_tag_dot(ui.painter(), rect.center(), 4.5, t, p.border);
                    }
                });

                let row_resp = row.response();
                handle_item_interactions(&row_resp, pane_id, vis_idx, &entry, tab, snap, actions);
            });
        });

    if rename_updated || rename_done {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        if rename_done {
            g.inline_rename = None;
        } else {
            g.inline_rename = inline_rename;
        }
    }

    // Background click / context menu below table rows
    let rem = ui.available_rect_before_wrap();
    if rem.height() > 12.0 {
        let bg_resp = ui.allocate_rect(rem, Sense::click());
        if bg_resp.clicked() && !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
            actions.push(UiAction::ClearSelection(pane_id));
        }
        background_context_menu(&bg_resp, pane_id, &tab.path, tab.view_mode, snap, actions);
    } else {
        let _ = table_resp;
    }
}

fn render_grid_view(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let [tile_w, tile_h] = snap.density.grid_tile_size();
    let gap = 8.0;
    let avail_w = ui.available_width().max(tile_w + gap);
    let cols = ((avail_w / (tile_w + gap)).floor() as usize).max(1);
    tab.last_grid_cols = cols;
    let total = tab.filtered_indices.len();
    let num_rows = total.div_ceil(cols);

    let cache_arc = thumb_cache(ui.ctx());
    {
        cache_arc.lock().unwrap().drain(ui.ctx());
    }

    let (mut inline_rename, cut_paths) = {
        let shared = shared_state(ui.ctx());
        let guard = shared.lock().unwrap();
        (
            guard
                .inline_rename
                .as_ref()
                .filter(|r| r.pane_id == pane_id)
                .cloned(),
            guard.cut_paths.clone(),
        )
    };
    let mut rename_updated = false;
    let mut rename_done = false;
    let scroll_cursor = if tab.scroll_to_cursor {
        tab.scroll_to_cursor = false;
        tab.cursor_index
    } else {
        None
    };
    let mut item_rects: Vec<(usize, PathBuf, Rect)> = Vec::new();

    // Register background interaction BEFORE ScrollArea items so files/folders sit on top in hit-testing.
    let avail_rect = ui.available_rect_before_wrap();
    let bg_rect = Rect::from_min_max(
        avail_rect.min,
        Pos2::new((avail_rect.max.x - 14.0).max(avail_rect.min.x), avail_rect.max.y),
    );
    let bg_resp = ui.interact(
        bg_rect,
        Id::new(("velofm_marquee_bg_grid", pane_id, tab.id)),
        Sense::click_and_drag(),
    );

    let scroll_resp = ScrollArea::vertical()
        .id_salt(("velofm_grid_scroll", pane_id, tab.id))
        .auto_shrink([false, false])
        .show_rows(ui, tile_h + gap, num_rows, |ui, row_range| {
            let mut cache = cache_arc.lock().unwrap();
            for row_idx in row_range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let start = row_idx * cols;
                    let end = (start + cols).min(total);
                    for vis_idx in start..end {
                        let entry_idx = tab.filtered_indices[vis_idx];
                        let entry = tab.entries[entry_idx].clone();
                        let is_selected = tab.selected.contains(&entry.path);
                        let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                        let is_renaming = inline_rename
                            .as_ref()
                            .is_some_and(|r| r.path == entry.path);

                        let (tile_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click_and_drag());
                        if scroll_cursor == Some(vis_idx) {
                            resp.scroll_to_me(None);
                        }
                        item_rects.push((vis_idx, entry.path.clone(), tile_rect));

                        let is_cursor = tab.cursor_index == Some(vis_idx);
                        let is_cut = cut_paths.contains(&entry.path);
                        let bg = if is_selected {
                            p.bg_selected
                        } else if resp.hovered() {
                            p.bg_hover
                        } else {
                            p.bg_secondary
                        };
                        let stroke = if is_selected {
                            Stroke::new(1.5_f32, p.accent)
                        } else if is_cursor {
                            Stroke::new(1.2_f32, p.accent_hover)
                        } else {
                            Stroke::new(1.0_f32, p.border)
                        };
                        ui.painter().rect_filled(tile_rect, CornerRadius::same(6), bg);
                        ui.painter().rect_stroke(
                            tile_rect,
                            CornerRadius::same(6),
                            stroke,
                            egui::StrokeKind::Inside,
                        );

                        // Icon or thumbnail area
                        let thumb_box = Rect::from_min_size(
                            Pos2::new(tile_rect.left() + 12.0, tile_rect.top() + 8.0),
                            Vec2::new(tile_w - 24.0, tile_h - 40.0),
                        );

                        if is_image_ext(&entry.extension)
                            && !entry.is_dir()
                            && !entry.attributes.is_cloud_only()
                        {
                            if let Some(tex) = cache.get_or_request(ui.ctx(), &entry.path) {
                                let tex_size = tex.size_vec2();
                                let scale = (thumb_box.width() / tex_size.x.max(1.0))
                                    .min(thumb_box.height() / tex_size.y.max(1.0))
                                    .min(1.0);
                                let draw_size = tex_size * scale;
                                let img_rect = Rect::from_center_size(thumb_box.center(), draw_size);
                                egui::Image::new(tex)
                                    .corner_radius(CornerRadius::same(4))
                                    .paint_at(ui, img_rect);
                            } else {
                                let icon_rect = Rect::from_center_size(
                                    thumb_box.center(),
                                    Vec2::splat(thumb_box.height().min(46.0)),
                                );
                                paint_entry_icon(ui.painter(), icon_rect, &entry, p);
                            }
                        } else {
                            let icon_rect = Rect::from_center_size(
                                thumb_box.center(),
                                Vec2::splat(thumb_box.height().min(48.0)),
                            );
                            paint_entry_icon(ui.painter(), icon_rect, &entry, p);
                        }

                        // Git badge & tag dot overlays
                        if let Some(status) = entry.git_status {
                            let badge_rect = Rect::from_min_size(
                                Pos2::new(tile_rect.right() - 22.0, tile_rect.top() + 5.0),
                                Vec2::new(17.0, 15.0),
                            );
                            paint_git_pill(ui.painter(), badge_rect, status, p);
                        }
                        if let Some(t) = tag {
                            paint_tag_dot(
                                ui.painter(),
                                Pos2::new(tile_rect.left() + 10.0, tile_rect.top() + 10.0),
                                4.5,
                                t,
                                p.border,
                            );
                        }

                        // Filename / inline rename
                        let label_rect = Rect::from_min_max(
                            Pos2::new(tile_rect.left() + 4.0, tile_rect.bottom() - 28.0),
                            Pos2::new(tile_rect.right() - 4.0, tile_rect.bottom() - 4.0),
                        );
                        if is_renaming {
                            if let Some(ref mut ren) = inline_rename {
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(label_rect), |ui| {
                                    let (commit, cancel) = render_inline_rename_input(
                                        ui,
                                        pane_id,
                                        &entry,
                                        ren,
                                        label_rect.width(),
                                    );
                                    rename_updated = true;
                                    if commit {
                                        let trimmed = ren.text.trim().to_string();
                                        if !trimmed.is_empty() && trimmed != entry.name {
                                            actions.push(UiAction::RenameItem {
                                                from: entry.path.clone(),
                                                new_name: trimmed,
                                            });
                                        }
                                        rename_done = true;
                                    } else if cancel {
                                        rename_done = true;
                                    }
                                });
                            }
                        } else {
                            let disp = format_display_name(&entry, snap.show_extensions);
                            let truncated = truncate_chars(&disp, 14);
                            let text_col = if is_cut {
                                Color32::from_rgba_unmultiplied(
                                    p.text_primary.r(),
                                    p.text_primary.g(),
                                    p.text_primary.b(),
                                    128,
                                )
                            } else {
                                p.text_primary
                            };
                            ui.painter().text(
                                label_rect.center(),
                                Align2::CENTER_CENTER,
                                truncated,
                                FontId::proportional((snap.density.font_size() - 1.0).max(11.0)),
                                text_col,
                            );
                        }

                        handle_item_interactions(&resp, pane_id, vis_idx, &entry, tab, snap, actions);
                        resp.on_hover_text(item_tooltip_text(&entry, tab, snap.lang));
                    }
                });
                ui.add_space(gap);
            }
        });

    if rename_updated || rename_done {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        if rename_done {
            g.inline_rename = None;
        } else {
            g.inline_rename = inline_rename;
        }
    }

    let _ = scroll_resp.inner_rect;
    handle_marquee_selection(ui, pane_id, &bg_resp, &item_rects, tab, snap, actions);
}

fn render_compact_list(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let row_h = snap.density.row_height();
    let col_w = 220.0;
    let gap = 6.0;
    let avail_w = ui.available_width().max(col_w);
    let cols = ((avail_w / (col_w + gap)).floor() as usize).max(1);
    tab.last_grid_cols = cols;
    let total = tab.filtered_indices.len();
    let num_rows = total.div_ceil(cols);

    let (mut inline_rename, cut_paths) = {
        let shared = shared_state(ui.ctx());
        let guard = shared.lock().unwrap();
        (
            guard
                .inline_rename
                .as_ref()
                .filter(|r| r.pane_id == pane_id)
                .cloned(),
            guard.cut_paths.clone(),
        )
    };
    let mut rename_updated = false;
    let mut rename_done = false;
    let scroll_cursor = if tab.scroll_to_cursor {
        tab.scroll_to_cursor = false;
        tab.cursor_index
    } else {
        None
    };
    let mut item_rects: Vec<(usize, PathBuf, Rect)> = Vec::new();

    // Register background interaction BEFORE ScrollArea items so files/folders sit on top in hit-testing.
    let avail_rect = ui.available_rect_before_wrap();
    let bg_rect = Rect::from_min_max(
        avail_rect.min,
        Pos2::new((avail_rect.max.x - 14.0).max(avail_rect.min.x), avail_rect.max.y),
    );
    let bg_resp = ui.interact(
        bg_rect,
        Id::new(("velofm_marquee_bg_compact", pane_id, tab.id)),
        Sense::click_and_drag(),
    );

    let scroll_resp = ScrollArea::vertical()
        .id_salt(("velofm_compact_scroll", pane_id, tab.id))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, num_rows, |ui, row_range| {
            for row_idx in row_range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let start = row_idx * cols;
                    let end = (start + cols).min(total);
                    for vis_idx in start..end {
                        let entry_idx = tab.filtered_indices[vis_idx];
                        let entry = tab.entries[entry_idx].clone();
                        let is_selected = tab.selected.contains(&entry.path);
                        let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                        let is_renaming = inline_rename
                            .as_ref()
                            .is_some_and(|r| r.path == entry.path);

                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(col_w, row_h), Sense::click_and_drag());
                        if scroll_cursor == Some(vis_idx) {
                            resp.scroll_to_me(None);
                        }
                        item_rects.push((vis_idx, entry.path.clone(), rect));

                        let is_cursor = tab.cursor_index == Some(vis_idx);
                        let is_cut = cut_paths.contains(&entry.path);
                        if is_selected {
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(4),
                                Stroke::new(1.0_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        } else if is_cursor {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(4),
                                Stroke::new(1.0_f32, p.accent_hover),
                                egui::StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
                        }

                        let icon_sz = (row_h - 6.0).clamp(14.0, 20.0);
                        let icon_rect = Rect::from_min_size(
                            Pos2::new(rect.left() + 4.0, rect.center().y - icon_sz * 0.5),
                            Vec2::splat(icon_sz),
                        );
                        paint_entry_icon(ui.painter(), icon_rect, &entry, p);

                        if is_renaming {
                            if let Some(ref mut ren) = inline_rename {
                                let edit_rect = Rect::from_min_max(
                                    Pos2::new(icon_rect.right() + 4.0, rect.top() + 2.0),
                                    Pos2::new(rect.right() - 4.0, rect.bottom() - 2.0),
                                );
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                                    let (commit, cancel) = render_inline_rename_input(
                                        ui,
                                        pane_id,
                                        &entry,
                                        ren,
                                        edit_rect.width(),
                                    );
                                    rename_updated = true;
                                    if commit {
                                        let trimmed = ren.text.trim().to_string();
                                        if !trimmed.is_empty() && trimmed != entry.name {
                                            actions.push(UiAction::RenameItem {
                                                from: entry.path.clone(),
                                                new_name: trimmed,
                                            });
                                        }
                                        rename_done = true;
                                    } else if cancel {
                                        rename_done = true;
                                    }
                                });
                            }
                        } else {
                            let disp = format_display_name(&entry, snap.show_extensions);
                            let text_x = icon_rect.right() + 6.0;
                            let max_chars = 24;
                            let text_col = if is_cut {
                                Color32::from_rgba_unmultiplied(
                                    p.text_primary.r(),
                                    p.text_primary.g(),
                                    p.text_primary.b(),
                                    128,
                                )
                            } else {
                                p.text_primary
                            };
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y),
                                Align2::LEFT_CENTER,
                                truncate_chars(&disp, max_chars),
                                FontId::proportional(snap.density.font_size()),
                                text_col,
                            );
                        }

                        if let Some(status) = entry.git_status {
                            let g_rect = Rect::from_min_size(
                                Pos2::new(rect.right() - 22.0, rect.center().y - 7.0),
                                Vec2::new(16.0, 14.0),
                            );
                            paint_git_pill(ui.painter(), g_rect, status, p);
                        }
                        if let Some(t) = tag {
                            paint_tag_dot(
                                ui.painter(),
                                Pos2::new(rect.right() - 30.0, rect.center().y),
                                3.5,
                                t,
                                p.border,
                            );
                        }

                        handle_item_interactions(&resp, pane_id, vis_idx, &entry, tab, snap, actions);
                        resp.on_hover_text(item_tooltip_text(&entry, tab, snap.lang));
                    }
                });
            }
        });

    if rename_updated || rename_done {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        if rename_done {
            g.inline_rename = None;
        } else {
            g.inline_rename = inline_rename;
        }
    }

    let _ = scroll_resp.inner_rect;
    handle_marquee_selection(ui, pane_id, &bg_resp, &item_rects, tab, snap, actions);
}

fn handle_marquee_selection(
    ui: &mut egui::Ui,
    pane_id: usize,
    bg_resp: &egui::Response,
    item_rects: &[(usize, PathBuf, Rect)],
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;

    if bg_resp.clicked() && !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
        actions.push(UiAction::ClearSelection(pane_id));
    }

    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
    let primary_down = ui.input(|i| i.pointer.primary_down());
    let released = ui.input(|i| i.pointer.primary_released());

    let shared = shared_state(ui.ctx());
    let mut g = shared.lock().unwrap();

    if DragAndDrop::has_any_payload(ui.ctx()) {
        g.marquee_start = None;
        g.marquee_rect = None;
    } else if bg_resp.drag_started() {
        if let Some(pos) = pointer_pos {
            g.marquee_start = Some((pane_id, pos));
            g.marquee_rect = Some((pane_id, Rect::from_two_pos(pos, pos)));
        }
    } else if primary_down {
        if let (Some((pid, start)), Some(curr)) = (g.marquee_start, pointer_pos) {
            if pid == pane_id {
                let mrect = Rect::from_two_pos(start, curr);
                g.marquee_rect = Some((pane_id, mrect));
                if !ui.input(|i| i.modifiers.ctrl) {
                    tab.selected.clear();
                }
                for (vis_idx, path, irect) in item_rects {
                    if mrect.intersects(*irect) {
                        tab.selected.insert(path.clone());
                        tab.cursor_index = Some(*vis_idx);
                    }
                }
                tab.recompute_selected_bytes();
            }
        }
    }

    if released && g.marquee_start.is_some_and(|(pid, _)| pid == pane_id) {
        g.marquee_start = None;
        g.marquee_rect = None;
        if let Some(first) = tab.selected.iter().next().cloned() {
            actions.push(UiAction::RequestPreview(first));
        }
    }

    if let Some((pid, mrect)) = g.marquee_rect {
        if pid == pane_id && mrect.width() > 2.0 && mrect.height() > 2.0 {
            ui.painter().rect_filled(
                mrect,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 40),
            );
            ui.painter().rect_stroke(
                mrect,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
        }
    }
    drop(g);

    background_context_menu(bg_resp, pane_id, &tab.path, tab.view_mode, snap, actions);
}

#[allow(clippy::too_many_arguments)]
fn handle_item_interactions(
    resp: &egui::Response,
    pane_id: usize,
    vis_idx: usize,
    entry: &FileEntry,
    tab: &TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let lang = snap.lang;

    if resp.clicked() {
        let (ctrl, shift) = resp.ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
        actions.push(UiAction::FocusPane(pane_id));
        actions.push(UiAction::SelectEntry {
            pane_id,
            path: entry.path.clone(),
            ctrl,
            shift,
        });
        let _ = vis_idx;
    }

    if resp.double_clicked() {
        actions.push(UiAction::OpenEntry {
            pane_id,
            path: entry.path.clone(),
        });
    }

    if resp.middle_clicked() && entry.is_dir() {
        actions.push(UiAction::OpenInNewTab {
            pane_id,
            path: entry.path.clone(),
        });
    }

    if resp.drag_started() {
        let drag_paths = if tab.selected.contains(&entry.path) && !tab.selected.is_empty() {
            tab.selected.iter().cloned().collect()
        } else {
            vec![entry.path.clone()]
        };
        DragAndDrop::set_payload(
            &resp.ctx,
            DragPathsPayload {
                source_pane_id: pane_id,
                paths: drag_paths,
            },
        );
    }

    // Drop target onto folder row/tile
    if entry.is_dir() {
        if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(&resp.ctx) {
            let self_drop = payload.paths.iter().any(|src| src == &entry.path);
            if !self_drop && resp.hovered() {
                resp.ctx.debug_painter().rect_stroke(
                    resp.rect,
                    CornerRadius::same(4),
                    Stroke::new(1.8_f32, p.accent_hover),
                    egui::StrokeKind::Inside,
                );
                if resp.ctx.input(|i| i.pointer.any_released()) {
                    let is_copy = resp.ctx.input(|i| i.modifiers.ctrl);
                    if is_copy {
                        actions.push(UiAction::CopyItems {
                            pane_id,
                            sources: payload.paths.clone(),
                            dest_dir: entry.path.clone(),
                        });
                    } else {
                        actions.push(UiAction::MoveItems {
                            pane_id,
                            sources: payload.paths.clone(),
                            dest_dir: entry.path.clone(),
                        });
                    }
                }
            }
        }
    }

    // Context menu
    resp.context_menu(|ui| {
        let selected_paths: Vec<PathBuf> =
            if tab.selected.contains(&entry.path) && !tab.selected.is_empty() {
                tab.selected.iter().cloned().collect()
            } else {
                vec![entry.path.clone()]
            };

        if ui.button(tr(lang, "action.open")).clicked() {
            actions.push(UiAction::OpenEntry {
                pane_id,
                path: entry.path.clone(),
            });
            ui.close_menu();
        }
        if entry.is_dir()
            && ui
                .button(format!("{} (Ctrl+Enter)", tr(lang, "action.open_new_tab")))
                .clicked()
        {
            actions.push(UiAction::OpenInNewTab {
                pane_id,
                path: entry.path.clone(),
            });
            ui.close_menu();
        }
        if !entry.is_dir() {
            if ui.button(tr(lang, "action.open_with")).clicked() {
                actions.push(UiAction::OpenWith(entry.path.clone()));
                ui.close_menu();
            }
            if ui.button(tr(lang, "action.open_admin")).clicked() {
                actions.push(UiAction::RunAsAdmin(entry.path.clone()));
                ui.close_menu();
            }
        }
        let term_dir = if entry.is_dir() {
            entry.path.clone()
        } else {
            entry.path.parent().unwrap_or(&tab.path).to_path_buf()
        };
        if ui.button(tr(lang, "action.open_terminal")).clicked() {
            actions.push(UiAction::OpenInTerminal(term_dir));
            ui.close_menu();
        }
        let vscode_lbl = match lang {
            Language::En => "Open in VS Code",
            Language::Tr => "VS Code ile Aç",
        };
        if ui.button(vscode_lbl).clicked() {
            actions.push(UiAction::OpenInVsCode(entry.path.clone()));
            ui.close_menu();
        }
        let explorer_lbl = match lang {
            Language::En => "Reveal in Explorer",
            Language::Tr => "Gezgin'de Göster",
        };
        if ui.button(explorer_lbl).clicked() {
            actions.push(UiAction::RevealInExplorer(entry.path.clone()));
            ui.close_menu();
        }

        ui.separator();

        if ui.button(format!("{} (Ctrl+X)", tr(lang, "action.cut"))).clicked() {
            actions.push(UiAction::CutSelected(pane_id));
            ui.close_menu();
        }
        if ui.button(format!("{} (Ctrl+C)", tr(lang, "action.copy"))).clicked() {
            actions.push(UiAction::CopySelected(pane_id));
            ui.close_menu();
        }
        if ui.button(format!("{} (Ctrl+V)", tr(lang, "action.paste"))).clicked() {
            actions.push(UiAction::PasteInto(pane_id));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+Shift+C)", tr(lang, "action.copy_path")))
            .clicked()
        {
            actions.push(UiAction::CopyPathText(selected_paths.clone()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.copy_name")).clicked() {
            actions.push(UiAction::CopyFileNames(selected_paths.clone()));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+Shift+B)", tr(lang, "action.add_to_shelf")))
            .clicked()
        {
            actions.push(UiAction::ShelfAdd(selected_paths.clone()));
            ui.close_menu();
        }

        ui.separator();

        if ui.button(format!("{} (F2)", tr(lang, "action.rename"))).clicked() {
            let shared = shared_state(ui.ctx());
            shared.lock().unwrap().inline_rename = Some(InlineRenameState {
                pane_id,
                path: entry.path.clone(),
                text: entry.name.clone(),
                select_stem_pending: true,
            });
            ui.close_menu();
        }

        // Tag Color submenu
        let tag_menu_lbl = match lang {
            Language::En => "Color Tag",
            Language::Tr => "Renk Etiketi",
        };
        ui.menu_button(tag_menu_lbl, |ui| {
            for tag in TagColor::ALL {
                let color = crate::ui::theme::ThemePalette::tag_color(tag);
                if ui
                    .button(RichText::new(format!("● {}", tr(lang, tag.i18n_key()))).color(color))
                    .clicked()
                {
                    for path in &selected_paths {
                        actions.push(UiAction::SetTag {
                            path: path.clone(),
                            tag: Some(tag),
                        });
                    }
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button(tr(lang, "tag.clear")).clicked() {
                for path in &selected_paths {
                    actions.push(UiAction::SetTag {
                        path: path.clone(),
                        tag: None,
                    });
                }
                ui.close_menu();
            }
        });

        if ui.button(tr(lang, "tool.compress_zip")).clicked() {
            let zip_name = format!("{}.zip", entry.name);
            let dest_zip = tab.path.join(zip_name);
            actions.push(UiAction::CreateArchive {
                sources: selected_paths.clone(),
                dest_zip,
            });
            ui.close_menu();
        }

        if entry.extension.eq_ignore_ascii_case("zip") && !entry.is_dir() {
            if ui.button(tr(lang, "tool.extract_zip")).clicked() {
                let stem = entry
                    .path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "extracted".to_string());
                actions.push(UiAction::ExtractArchive {
                    archive: entry.path.clone(),
                    dest: tab.path.join(stem),
                    selected: None,
                });
                ui.close_menu();
            }
            if ui.button(tr(lang, "tool.archive")).clicked() {
                actions.push(UiAction::OpenArchive(entry.path.clone()));
                ui.close_menu();
            }
        }

        if entry.is_dir()
            && ui.button(tr(lang, "action.pin")).clicked()
        {
            actions.push(UiAction::PinFolder(entry.path.clone()));
            ui.close_menu();
        }

        ui.separator();

        if ui.button(format!("{} (Alt+Enter)", tr(lang, "action.properties"))).clicked() {
            actions.push(UiAction::ShowProperties(entry.path.clone()));
            ui.close_menu();
        }
        if ui.button(format!("{} (Del)", tr(lang, "action.delete"))).clicked() {
            actions.push(UiAction::RequestDelete {
                paths: selected_paths.clone(),
                permanent: false,
            });
            ui.close_menu();
        }
        if ui
            .button(
                RichText::new(format!("{} (Shift+Del)", tr(lang, "action.delete_perm")))
                    .color(p.error),
            )
            .clicked()
        {
            actions.push(UiAction::RequestDelete {
                paths: selected_paths,
                permanent: true,
            });
            ui.close_menu();
        }
    });
}

fn background_context_menu(
    resp: &egui::Response,
    pane_id: usize,
    cwd: &Path,
    vm: ViewMode,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let lang = snap.lang;
    let cwd_owned = cwd.to_path_buf();
    resp.context_menu(|ui| {
        if ui
            .button(format!("{} (Ctrl+V)", tr(lang, "action.paste")))
            .clicked()
        {
            actions.push(UiAction::PasteInto(pane_id));
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(format!("{} (Ctrl+Shift+N)", tr(lang, "action.new_folder")))
            .clicked()
        {
            actions.push(UiAction::RequestNewFolder(pane_id));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+Alt+N)", tr(lang, "action.new_file")))
            .clicked()
        {
            actions.push(UiAction::RequestNewFile(pane_id));
            ui.close_menu();
        }
        ui.separator();
        let view_lbl = match lang {
            Language::En => "View",
            Language::Tr => "Görünüm",
        };
        ui.menu_button(view_lbl, |ui| {
            for (mode, key) in [
                (ViewMode::Details, "view.details"),
                (ViewMode::Grid, "view.grid"),
                (ViewMode::CompactList, "view.compact"),
            ] {
                if ui.selectable_label(vm == mode, tr(lang, key)).clicked() {
                    actions.push(UiAction::SetViewMode { pane_id, mode });
                    ui.close_menu();
                }
            }
        });
        let sort_lbl = match lang {
            Language::En => "Sort By",
            Language::Tr => "Sırala",
        };
        ui.menu_button(sort_lbl, |ui| {
            for (col, key) in [
                (SortColumn::Name, "col.name"),
                (SortColumn::Size, "col.size"),
                (SortColumn::Modified, "col.modified"),
                (SortColumn::Type, "col.type"),
                (SortColumn::Extension, "col.ext"),
            ] {
                if ui.button(tr(lang, key)).clicked() {
                    actions.push(UiAction::SetSort { pane_id, col });
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui
            .button(format!("{} (Alt+Shift+S)", tr(lang, "tool.folder_sizes")))
            .clicked()
        {
            actions.push(UiAction::ComputeFolderSizes(pane_id));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+I)", tr(lang, "action.invert_selection")))
            .clicked()
        {
            actions.push(UiAction::InvertSelection(pane_id));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.open_terminal")).clicked() {
            actions.push(UiAction::OpenInTerminal(cwd_owned.clone()));
            ui.close_menu();
        }
        if ui.button(format!("{} (F5)", tr(lang, "nav.refresh"))).clicked() {
            actions.push(UiAction::RefreshPane(pane_id));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.properties")).clicked() {
            actions.push(UiAction::ShowProperties(cwd_owned));
            ui.close_menu();
        }
    });
}

fn sort_header_button(
    ui: &mut egui::Ui,
    label: &str,
    col: SortColumn,
    tab: &TabState,
    pane_id: usize,
    p: &crate::ui::theme::ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    let active = tab.sort_column == col;
    let arrow = if active {
        match tab.sort_direction {
            SortDirection::Ascending => " ▲",
            SortDirection::Descending => " ▼",
        }
    } else {
        ""
    };
    let text = RichText::new(format!("{label}{arrow}"))
        .small()
        .strong()
        .color(if active { p.accent } else { p.text_secondary });
    if ui
        .add(
            egui::Button::new(text)
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE),
        )
        .clicked()
    {
        actions.push(UiAction::SetSort { pane_id, col });
    }
}

fn render_inline_rename_input(
    ui: &mut egui::Ui,
    pane_id: usize,
    entry: &FileEntry,
    ren: &mut InlineRenameState,
    width: f32,
) -> (bool, bool) {
    let edit_id = Id::new(("velofm_inline_rename", pane_id, &entry.path));
    let mut output = TextEdit::singleline(&mut ren.text)
        .id(edit_id)
        .desired_width(width)
        .show(ui);

    if ren.select_stem_pending {
        output.response.request_focus();
        let stem_chars = stem_char_len(&ren.text, entry.is_dir());
        output.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(stem_chars),
        )));
        output.state.store(ui.ctx(), output.response.id);
        ren.select_stem_pending = false;
    }

    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    let commit = enter || (output.response.lost_focus() && !esc);
    (commit, esc)
}

fn stem_char_len(name: &str, is_dir: bool) -> usize {
    if is_dir {
        return name.chars().count();
    }
    if let Some(dot) = name.rfind('.') {
        if dot > 0 {
            return name[..dot].chars().count();
        }
    }
    name.chars().count()
}

fn format_display_name(entry: &FileEntry, show_extensions: bool) -> String {
    if entry.is_dir() || show_extensions {
        return entry.name.clone();
    }
    if let Some(dot) = entry.name.rfind('.') {
        if dot > 0 {
            return entry.name[..dot].to_string();
        }
    }
    entry.name.clone()
}

fn entry_type_label(entry: &FileEntry, lang: Language) -> String {
    if entry.is_dir() {
        return tr(lang, "kind.folder").to_string();
    }
    if entry.kind.is_symlink() {
        return tr(lang, "kind.symlink").to_string();
    }
    if entry.extension.is_empty() {
        tr(lang, "kind.file").to_string()
    } else {
        format!("{} {}", entry.extension.to_ascii_uppercase(), tr(lang, "kind.file"))
    }
}

fn format_modified(entry: &FileEntry) -> String {
    match entry.modified {
        Some(dt) => {
            let local: DateTime<Local> = DateTime::from(dt);
            local.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "--".to_string(),
    }
}

fn format_attributes(entry: &FileEntry) -> String {
    use crate::model::FileAttributes;
    let a = entry.attributes;
    let mut s = String::with_capacity(4);
    s.push(if a.contains(FileAttributes::READONLY) { 'R' } else { '-' });
    s.push(if a.contains(FileAttributes::HIDDEN) { 'H' } else { '-' });
    s.push(if a.contains(FileAttributes::SYSTEM) { 'S' } else { '-' });
    s.push(if a.contains(FileAttributes::ARCHIVE) { 'A' } else { '-' });
    s
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" | "tif"
    )
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

fn item_tooltip_text(entry: &FileEntry, tab: &TabState, lang: Language) -> String {
    let kind = entry_type_label(entry, lang);
    let size_line = if entry.is_dir() {
        tab.folder_sizes
            .get(&entry.path)
            .map(|&b| format_bytes(b))
            .unwrap_or_else(|| tr(lang, "kind.folder").to_string())
    } else {
        format_bytes(entry.size)
    };
    let mod_str = format_modified(entry);
    format!("{}\n{} • {} • {}", entry.name, kind, size_line, mod_str)
}
