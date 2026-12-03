use crate::model::{
    format_bytes, tr, tr_fmt, ActiveTool, ClickMode, DateFormat, DragDropPolicy, FileAttributes,
    FileEntry, Language, SortColumn, SortDirection, TagColor, ViewMode,
};
use crate::ui::icons::{
    paint_cloud_icon, paint_cut_badge, paint_disconnect_icon, paint_drive_icon,
    paint_entry_icon_ex, paint_folder_icon, paint_git_pill, paint_known_folder_icon,
    paint_linux_icon, paint_network_icon, paint_server_icon, paint_symlink_arrow, paint_tag_dot,
    paint_this_pc_icon, KnownFolderKind,
};
use crate::ui::{
    shared_state, DragPathsPayload, InlineRenameState, NetworkHubTab, TabState, UiAction,
    UiContextSnapshot, VirtualView,
};
use chrono::{DateTime, Local, Utc};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{
    Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, DragAndDrop, EventFilter,
    FontId, Id, Key, Layout, Margin, Modifiers, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    TextEdit, TextureHandle, TextureOptions, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

const THUMB_MAX_PENDING: usize = 6;
const THUMB_FAILED_CAP: usize = 512;
const THUMB_UNC_MAX_BYTES: u64 = 2 * 1024 * 1024;

struct DecodedThumb {
    generation: u64,
    path: PathBuf,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

struct ThumbnailCache {
    generation: u64,
    access_tick: u64,
    textures: HashMap<PathBuf, (TextureHandle, u64)>,
    pending: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    failed_order: VecDeque<PathBuf>,
    tx: Sender<DecodedThumb>,
    rx: Receiver<DecodedThumb>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            generation: 0,
            access_tick: 0,
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            failed_order: VecDeque::new(),
            tx,
            rx,
        }
    }
}

impl ThumbnailCache {
    fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.access_tick = 0;
        self.textures.clear();
        self.pending.clear();
        self.failed.clear();
        self.failed_order.clear();
    }

    fn record_failed(&mut self, path: PathBuf) {
        if self.failed.insert(path.clone()) {
            self.failed_order.push_back(path);
            while self.failed_order.len() > THUMB_FAILED_CAP {
                if let Some(old) = self.failed_order.pop_front() {
                    self.failed.remove(&old);
                }
            }
        }
    }

    fn evict_to_capacity(&mut self, capacity: usize) {
        let cap = capacity.clamp(16, 2048);
        while self.textures.len() > cap {
            if let Some(oldest_key) = self
                .textures
                .iter()
                .min_by_key(|(_, (_, tick))| *tick)
                .map(|(k, _)| k.clone())
            {
                self.textures.remove(&oldest_key);
            } else {
                break;
            }
        }
    }

    fn drain(&mut self, ctx: &egui::Context, capacity: usize) {
        while let Ok(item) = self.rx.try_recv() {
            if item.generation != self.generation {
                continue;
            }
            self.pending.remove(&item.path);
            if item.rgba.is_empty() || item.width == 0 || item.height == 0 {
                self.record_failed(item.path);
                continue;
            }
            let img = ColorImage::from_rgba_unmultiplied([item.width, item.height], &item.rgba);
            let tex = ctx.load_texture(
                format!("thumb:{}", item.path.display()),
                img,
                TextureOptions::LINEAR,
            );
            self.access_tick = self.access_tick.wrapping_add(1);
            self.textures.insert(item.path, (tex, self.access_tick));
        }
        self.evict_to_capacity(capacity);
    }

    fn get_or_request(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        file_size: u64,
        max_file_mb: u64,
    ) -> Option<TextureHandle> {
        if let Some((tex, tick)) = self.textures.get_mut(path) {
            self.access_tick = self.access_tick.wrapping_add(1);
            *tick = self.access_tick;
            return Some(tex.clone());
        }
        let max_bytes = max_file_mb.saturating_mul(1024 * 1024);
        if max_bytes > 0 && file_size > max_bytes {
            return None;
        }
        if crate::model::is_unc_path(path) && file_size > THUMB_UNC_MAX_BYTES {
            return None;
        }
        if !self.pending.contains(path)
            && !self.failed.contains(path)
            && self.pending.len() < THUMB_MAX_PENDING
        {
            let path_buf = path.to_path_buf();
            self.pending.insert(path_buf.clone());
            let tx = self.tx.clone();
            let ctx_clone = ctx.clone();
            let generation = self.generation;
            crate::fs_core::spawn_io(move || {
                let decoded_img = image::ImageReader::open(&path_buf)
                    .ok()
                    .and_then(|r| r.with_guessed_format().ok())
                    .and_then(|r| r.decode().ok());
                let decoded = match decoded_img {
                    Some(img) => {
                        let thumb = img.thumbnail(96, 96).to_rgba8();
                        let w = thumb.width() as usize;
                        let h = thumb.height() as usize;
                        DecodedThumb {
                            generation,
                            path: path_buf,
                            width: w,
                            height: h,
                            rgba: thumb.into_raw(),
                        }
                    }
                    None => DecodedThumb {
                        generation,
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

/// Analytical grid/table layout descriptor for O(1) off-screen rubber-band marquee intersection.
#[derive(Clone, Copy)]
struct MarqueeLayout {
    origin: Pos2,
    viewport: Rect,
    cols: usize,
    total: usize,
    cell_w: f32,
    cell_h: f32,
    col_stride: f32,
    row_stride: f32,
}

impl MarqueeLayout {
    fn intersecting_indices(&self, screen_rect: Rect) -> Vec<usize> {
        if self.total == 0 || self.cols == 0 || self.cell_w <= 0.0 || self.cell_h <= 0.0 {
            return Vec::new();
        }
        let rel_min_x = screen_rect.min.x - self.origin.x;
        let rel_max_x = screen_rect.max.x - self.origin.x;
        let rel_min_y = screen_rect.min.y - self.origin.y;
        let rel_max_y = screen_rect.max.y - self.origin.y;

        if rel_max_x < 0.0 || rel_max_y < 0.0 {
            return Vec::new();
        }

        let num_rows = self.total.div_ceil(self.cols);
        let max_row_idx = num_rows.saturating_sub(1) as isize;
        let max_col_idx = self.cols.saturating_sub(1) as isize;

        let mut r_start = ((rel_min_y - self.cell_h) / self.row_stride).ceil() as isize;
        let mut r_end = (rel_max_y / self.row_stride).floor() as isize;
        r_start = r_start.clamp(0, max_row_idx);
        r_end = r_end.clamp(-1, max_row_idx);
        if r_end < r_start {
            return Vec::new();
        }

        let mut c_start = ((rel_min_x - self.cell_w) / self.col_stride).ceil() as isize;
        let mut c_end = (rel_max_x / self.col_stride).floor() as isize;
        c_start = c_start.clamp(0, max_col_idx);
        c_end = c_end.clamp(-1, max_col_idx);
        if c_end < c_start {
            return Vec::new();
        }

        let mut out = Vec::new();
        for r in (r_start as usize)..=(r_end as usize) {
            let row_top = r as f32 * self.row_stride;
            if row_top > rel_max_y || row_top + self.cell_h < rel_min_y {
                continue;
            }
            for c in (c_start as usize)..=(c_end as usize) {
                let col_left = c as f32 * self.col_stride;
                if col_left > rel_max_x || col_left + self.cell_w < rel_min_x {
                    continue;
                }
                let idx = r * self.cols + c;
                if idx < self.total {
                    out.push(idx);
                }
            }
        }
        out
    }
}

/// Extracts a normalized Windows volume root key (e.g., `"C:"` or `"\\\\server\\share"`).
fn volume_root_key(path: &Path) -> Option<String> {
    match path.components().next()? {
        Component::Prefix(prefix) => Some(prefix.as_os_str().to_string_lossy().to_ascii_uppercase()),
        Component::RootDir => Some("/".to_string()),
        _ => None,
    }
}

/// Resolves whether dragging `sources` into `dest_dir` copies (`true`) or moves (`false`),
/// honoring `Ctrl` (Copy) / `Shift` (Move) overrides and `DragDropPolicy`.
pub fn resolve_drag_is_copy(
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
            let src_root = sources.first().and_then(|p| volume_root_key(p));
            let dst_root = volume_root_key(dest_dir);
            match (src_root, dst_root) {
                (Some(a), Some(b)) => a != b,
                _ => false,
            }
        }
    }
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

    // Clear hovered drop target from previous frame
    let drop_target_id = Id::new("velofm_hovered_drop_dir");
    ui.ctx().data_mut(|d| d.remove_temp::<PathBuf>(drop_target_id));

    if tab.virtual_view == Some(VirtualView::ThisPc) {
        render_this_pc_dashboard(ui, pane_id, snap, &mut actions);
        return actions;
    }

    if tab.filtered_indices.is_empty() {
        render_empty_or_loading_state(ui, pane_id, tab, snap, &mut actions);
        return actions;
    }

    // Subtle animated loading shimmer bar at top edge when refreshing non-empty directory
    if tab.loading {
        let top_rect = ui.available_rect_before_wrap();
        let bar_rect = Rect::from_min_size(top_rect.min, Vec2::new(top_rect.width(), 2.5));
        paint_loading_shimmer(ui, bar_rect, p);
        ui.add_space(3.0);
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
        let galley = painter.layout_no_wrap(
            format!("🔎 {q}"),
            FontId::proportional(12.5),
            p.text_primary,
        );
        let pill = Rect::from_min_size(pos, galley.size() + Vec2::new(14.0, 6.0));
        painter.rect_filled(pill, CornerRadius::same(6), p.bg_elevated);
        painter.rect_stroke(
            pill,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, p.accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(pos + Vec2::new(7.0, 3.0), galley, p.text_primary);
    }

    // Paint localized floating drag badge while dragging files
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let dest_for_tooltip = ui
                .ctx()
                .data(|d| d.get_temp::<PathBuf>(drop_target_id))
                .unwrap_or_else(|| tab.path.clone());
            let is_copy = resolve_drag_is_copy(
                ui.ctx(),
                snap.config.drag_drop_policy,
                &payload.paths,
                &dest_for_tooltip,
            );
            let count_str = payload.paths.len().to_string();
            let text = tr_fmt(
                lang,
                if is_copy {
                    "dnd.copy_items"
                } else {
                    "dnd.move_items"
                },
                &[("count", &count_str)],
            );
            let badge_pos = pos + Vec2::new(14.0, 14.0);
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

fn paint_loading_shimmer(ui: &egui::Ui, rect: Rect, p: &crate::ui::theme::ThemePalette) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), p.bg_elevated);
    let t = ui.input(|i| i.time) as f32;
    let phase = (t * 1.4).fract();
    let seg_w = (rect.width() * 0.28).clamp(48.0, 160.0);
    let x_start = rect.left() + (rect.width() + seg_w) * phase - seg_w;
    let seg = Rect::from_min_max(
        Pos2::new(x_start.max(rect.left()), rect.top()),
        Pos2::new((x_start + seg_w).min(rect.right()), rect.bottom()),
    );
    if seg.width() > 1.0 {
        ui.painter()
            .rect_filled(seg, CornerRadius::same(2), p.accent);
    }
    ui.ctx().request_repaint();
}

fn render_empty_or_loading_state(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let lang = snap.lang;
    let empty_rect = ui.available_rect_before_wrap();
    let bg_resp = ui.allocate_rect(empty_rect, Sense::click());
    if bg_resp.clicked() && !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
        actions.push(UiAction::ClearSelection(pane_id));
    }

    let card_w = (empty_rect.width() - 32.0).clamp(220.0, 380.0);
    let card_h = if tab.loading { 112.0 } else { 156.0 };
    let card_rect = Rect::from_center_size(empty_rect.center(), Vec2::new(card_w, card_h));

    ui.painter()
        .rect_filled(card_rect, CornerRadius::same(10), p.bg_secondary);
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, p.border),
        egui::StrokeKind::Inside,
    );

    let inner = card_rect.shrink(16.0);
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if tab.loading {
                ui.spinner();
                ui.label(
                    RichText::new(tr(lang, "view.loading"))
                        .strong()
                        .color(p.text_primary),
                );
                let (bar_r, _) =
                    ui.allocate_exact_size(Vec2::new((card_w - 48.0).max(120.0), 4.0), Sense::hover());
                paint_loading_shimmer(ui, bar_r, p);
            } else {
                let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                paint_folder_icon(ui.painter(), icon_r, p.accent, p.border);
                ui.label(
                    RichText::new(tr(lang, "status.empty_dir"))
                        .strong()
                        .size(snap.density.font_size() + 1.0)
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(tr(lang, "view.empty_hint"))
                        .small()
                        .color(p.text_muted),
                );
                if ui
                    .button(RichText::new(tr(lang, "action.new_folder")).color(p.accent))
                    .clicked()
                {
                    actions.push(UiAction::RequestNewFolder(pane_id));
                }
            }
        },
    );

    background_context_menu(&bg_resp, pane_id, &tab.path, tab.view_mode, snap, actions);
}

fn paint_cut_overlay(painter: &egui::Painter, rect: Rect, p: &crate::ui::theme::ThemePalette) {
    painter.rect_filled(
        rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(p.bg_primary.r(), p.bg_primary.g(), p.bg_primary.b(), 128),
    );
    paint_cut_badge(painter, rect, p);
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
    let header_h = 26.0_f32;
    let total_rows = tab.filtered_indices.len();
    let entries = Arc::clone(&tab.entries);
    let cols_cfg = snap.config.visible_columns;

    let (mut inline_rename, cut_paths) = {
        let shared = shared_state(ui.ctx());
        let guard = shared.lock().unwrap();
        (
            guard
                .inline_rename
                .as_ref()
                .filter(|r| r.pane_id == pane_id)
                .cloned(),
            Arc::clone(&guard.cut_paths),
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

    let avail_rect = ui.available_rect_before_wrap();
    let body_rect = Rect::from_min_max(
        Pos2::new(avail_rect.left(), (avail_rect.top() + header_h).min(avail_rect.bottom())),
        avail_rect.max,
    );
    tab.last_viewport_rows = (body_rect.height() / row_h).floor().max(1.0) as usize;

    // Register background click / marquee / context-menu interaction BEFORE TableBuilder
    // so item rows sit on top in hit-testing while empty areas (or margins) hit bg_resp.
    let bg_resp = ui.interact(
        body_rect,
        Id::new(("velofm_marquee_bg_details", pane_id, tab.id)),
        Sense::click_and_drag(),
    );

    let show_size = cols_cfg.size;
    let show_kind = cols_cfg.kind;
    let show_modified = cols_cfg.modified;
    let show_attrs = cols_cfg.attributes;
    let show_git = cols_cfg.git;
    let show_tag = cols_cfg.tag;

    let table_layer_id = ui.layer_id();
    let mut table = TableBuilder::new(ui)
        .id_salt(("velofm_details_table", pane_id, tab.id))
        .striped(true)
        .resizable(true)
        .drag_to_scroll(false)
        .cell_layout(Layout::left_to_right(Align::Center))
        .sense(Sense::click_and_drag())
        .column(Column::remainder().at_least(110.0)); // Name
    if show_size {
        table = table.column(Column::initial(92.0).at_least(68.0)); // Size
    }
    if show_kind {
        table = table.column(Column::initial(88.0).at_least(58.0)); // Type
    }
    if show_modified {
        table = table.column(Column::initial(126.0).at_least(92.0)); // Modified
    }
    if show_attrs {
        table = table.column(Column::initial(64.0).at_least(48.0)); // Attributes
    }
    if show_git {
        table = table.column(Column::initial(42.0).at_least(34.0)); // Git
    }
    if show_tag {
        table = table.column(Column::initial(60.0).at_least(52.0)); // Tag
    }
    // Reserve scrollbar gutter so rightmost header labels never clip
    table = table.column(Column::exact(12.0));

    if let Some(row_idx) = scroll_target {
        table = table.scroll_to_row(row_idx, None);
    }

    let mut first_visible_row: Option<(usize, f32)> = None;
    let mut header_rect_bottom = body_rect.top();

    let table_resp = table
        .header(header_h, |mut header| {
            header.col(|ui| {
                header_rect_bottom = ui.max_rect().bottom();
                sort_header_button(ui, tr(lang, "col.name"), SortColumn::Name, tab, pane_id, p, actions);
            });
            if show_size {
                header.col(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        sort_header_button(
                            ui,
                            tr(lang, "col.size"),
                            SortColumn::Size,
                            tab,
                            pane_id,
                            p,
                            actions,
                        );
                    });
                });
            }
            if show_kind {
                header.col(|ui| {
                    sort_header_button(ui, tr(lang, "col.type"), SortColumn::Type, tab, pane_id, p, actions);
                });
            }
            if show_modified {
                header.col(|ui| {
                    sort_header_button(
                        ui,
                        tr(lang, "col.modified"),
                        SortColumn::Modified,
                        tab,
                        pane_id,
                        p,
                        actions,
                    );
                });
            }
            if show_attrs {
                header.col(|ui| {
                    uniform_header_button(ui, tr(lang, "props.attributes"), p);
                });
            }
            if show_git {
                header.col(|ui| {
                    uniform_header_button(ui, tr(lang, "col.git"), p);
                });
            }
            if show_tag {
                header.col(|ui| {
                    uniform_header_button(ui, tr(lang, "col.tag"), p);
                });
            }
            // Scrollbar gutter header
            header.col(|_ui| {});
        })
        .body(|body| {
            // Add +1 trailing empty spacer row so background context menu & marquee
            // remain reachable below the last item even when rows fill the viewport.
            body.rows(row_h, total_rows + 1, |mut row| {
                let vis_idx = row.index();
                if vis_idx >= total_rows {
                    row.col(|_ui| {});
                    if show_size {
                        row.col(|_ui| {});
                    }
                    if show_kind {
                        row.col(|_ui| {});
                    }
                    if show_modified {
                        row.col(|_ui| {});
                    }
                    if show_attrs {
                        row.col(|_ui| {});
                    }
                    if show_git {
                        row.col(|_ui| {});
                    }
                    if show_tag {
                        row.col(|_ui| {});
                    }
                    row.col(|_ui| {});

                    let spacer_resp = row.response();
                    if spacer_resp.clicked()
                        && !spacer_resp.ctx.input(|i| i.modifiers.ctrl || i.modifiers.shift)
                    {
                        actions.push(UiAction::ClearSelection(pane_id));
                    }
                    background_context_menu(
                        &spacer_resp,
                        pane_id,
                        &tab.path,
                        tab.view_mode,
                        snap,
                        actions,
                    );
                    return;
                }

                let entry_idx = tab.filtered_indices[vis_idx];
                let entry = &entries[entry_idx];
                let is_selected = tab.selected.contains(&entry.path);
                let is_cursor = tab.cursor_index == Some(vis_idx);
                let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                let is_renaming = inline_rename.as_ref().is_some_and(|r| r.path == entry.path);
                let is_cut = cut_paths.contains(&entry.path);
                let folder_sz = if entry.is_dir() {
                    tab.folder_sizes.get(&entry.path).copied()
                } else {
                    None
                };

                row.set_selected(is_selected);

                // Col 0: Icon + Name (or inline rename TextEdit)
                let mut name_hovered = false;
                row.col(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let icon_sz = (row_h - 8.0).clamp(14.0, 22.0);
                    let (icon_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(icon_sz), Sense::hover());
                    paint_entry_icon_ex(
                        ui.painter(),
                        icon_rect,
                        entry,
                        p,
                        is_cut,
                        snap.config.show_folder_icons_color,
                    );
                    if entry.kind.is_symlink() {
                        paint_symlink_arrow(ui.painter(), icon_rect, p);
                    }
                    if entry.attributes.is_cloud_only() {
                        let c_rect = Rect::from_min_size(
                            Pos2::new(icon_rect.right() - 8.0, icon_rect.top() - 1.0),
                            Vec2::splat(9.0),
                        );
                        paint_cloud_icon(ui.painter(), c_rect, p.info);
                    }

                    if is_renaming {
                        if let Some(ref mut ren) = inline_rename {
                            let (commit, cancel, tab_next) = render_inline_rename_input(
                                ui,
                                pane_id,
                                entry,
                                &entries,
                                ren,
                                ui.available_width().max(110.0),
                                snap,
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
                                if let Some(reverse) = tab_next {
                                    actions.push(UiAction::RenameInlineNext { pane_id, reverse });
                                }
                                rename_done = true;
                            } else if cancel {
                                rename_done = true;
                            } else if let Some(reverse) = tab_next {
                                actions.push(UiAction::RenameInlineNext { pane_id, reverse });
                                rename_done = true;
                            }
                        }
                    } else {
                        let display_name = format_display_name(entry, snap.config.show_extensions);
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
                        let mut rich = RichText::new(display_name).color(name_color);
                        if snap.config.click_mode == ClickMode::SingleClick
                            && ui.rect_contains_pointer(ui.max_rect())
                        {
                            rich = rich.underline();
                            name_hovered = true;
                        }
                        ui.add(egui::Label::new(rich).truncate().selectable(false));
                    }
                });

                // Col 1: Size (right-aligned tabular monospace + clean inline size bar)
                if show_size {
                    row.col(|ui| {
                        let effective_sz = if entry.is_dir() {
                            folder_sz
                        } else {
                            Some(entry.size)
                        };
                        if let Some(sz) = effective_sz {
                            if snap.config.show_inline_size_bars && tab.max_item_size > 0 && sz > 0
                            {
                                let frac = (sz as f32 / tab.max_item_size as f32).clamp(0.0, 1.0);
                                if frac >= 0.03 {
                                    let cell_r = ui.available_rect_before_wrap().shrink2(Vec2::new(1.0, 2.0));
                                    let bar_w = cell_r.width() * frac;
                                    let bar_r = Rect::from_min_max(
                                        Pos2::new(cell_r.right() - bar_w, cell_r.top()),
                                        cell_r.max,
                                    );
                                    ui.painter().rect_filled(
                                        bar_r,
                                        CornerRadius::same(3),
                                        Color32::from_rgba_unmultiplied(
                                            p.accent.r(),
                                            p.accent.g(),
                                            p.accent.b(),
                                            26,
                                        ),
                                    );
                                }
                            }
                            let col = if entry.is_dir() { p.info } else { p.text_secondary };
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_bytes(sz))
                                        .small()
                                        .monospace()
                                        .color(col),
                                );
                            });
                        } else {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new("--").small().monospace().color(p.text_muted));
                            });
                        }
                    });
                }

                // Col 2: Type
                if show_kind {
                    row.col(|ui| {
                        let kind_txt = entry_type_label(entry, lang);
                        ui.add(
                            egui::Label::new(
                                RichText::new(kind_txt).small().color(p.text_secondary),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    });
                }

                // Col 3: Modified
                if show_modified {
                    row.col(|ui| {
                        let date_str = format_modified(entry, snap.config.date_format, lang);
                        ui.label(
                            RichText::new(date_str)
                                .small()
                                .monospace()
                                .color(p.text_secondary),
                        );
                    });
                }

                // Col 4: Attributes
                if show_attrs {
                    row.col(|ui| {
                        let attrs = format_attributes(entry);
                        ui.label(RichText::new(attrs).small().monospace().color(p.text_muted));
                    });
                }

                // Col 5: Git
                if show_git {
                    row.col(|ui| {
                        if let Some(status) = entry.git_status {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(22.0, 16.0), Sense::hover());
                            paint_git_pill(ui.painter(), rect, status, p);
                        }
                    });
                }

                // Col 6: Tag
                if show_tag {
                    row.col(|ui| {
                        if let Some(t) = tag {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(18.0, 16.0), Sense::hover());
                            paint_tag_dot(ui.painter(), rect.center(), 4.5, t, p.border);
                        }
                    });
                }

                // Col 7: Scrollbar gutter
                row.col(|_ui| {});

                let row_resp = row.response();
                let row_painter = row_resp
                    .ctx
                    .layer_painter(table_layer_id)
                    .with_clip_rect(body_rect);
                if first_visible_row.is_none() {
                    first_visible_row = Some((vis_idx, row_resp.rect.top()));
                }
                let row_radius = CornerRadius::same(p.btn_radius().min(7));
                if is_selected {
                    row_painter.rect_stroke(
                        row_resp.rect.shrink2(Vec2::new(2.0, 1.0)),
                        row_radius,
                        Stroke::new(1.0_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                } else if is_cursor {
                    row_painter.rect_stroke(
                        row_resp.rect.shrink2(Vec2::new(2.0, 1.0)),
                        row_radius,
                        Stroke::new(1.0_f32, p.accent_hover),
                        egui::StrokeKind::Inside,
                    );
                }
                if name_hovered
                    || (snap.config.click_mode == ClickMode::SingleClick && row_resp.hovered())
                {
                    row_resp.ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                handle_item_interactions(
                    &row_painter,
                    &row_resp,
                    pane_id,
                    vis_idx,
                    entry,
                    tab,
                    snap,
                    actions,
                );
                if row_resp.hovered() {
                    row_resp.on_hover_ui(|ui| render_item_tooltip(ui, entry, folder_sz, snap));
                }
            });
        });

    // Subtle 1px header divider line
    ui.painter().line_segment(
        [
            Pos2::new(avail_rect.left(), header_rect_bottom),
            Pos2::new(avail_rect.right(), header_rect_bottom),
        ],
        Stroke::new(1.0_f32, p.border),
    );

    if rename_updated || rename_done {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        if rename_done {
            g.inline_rename = None;
        } else {
            g.inline_rename = inline_rename;
        }
    }

    let _ = table_resp;

    let origin_y = first_visible_row
        .map(|(vis_idx, top)| top - vis_idx as f32 * row_h)
        .unwrap_or(body_rect.top());
    let layout = MarqueeLayout {
        origin: Pos2::new(body_rect.left(), origin_y),
        viewport: body_rect,
        cols: 1,
        total: total_rows,
        cell_w: body_rect.width(),
        cell_h: row_h,
        col_stride: body_rect.width(),
        row_stride: row_h,
    };
    handle_marquee_selection(ui, pane_id, &bg_resp, &layout, &entries, tab, snap, actions);
}

fn render_grid_view(
    ui: &mut egui::Ui,
    pane_id: usize,
    tab: &mut TabState,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let lang = snap.lang;
    let [tile_w, tile_h] = snap.density.grid_tile_size();
    let gap = 8.0;
    let avail_w = ui.available_width().max(tile_w + gap);
    let cols = ((avail_w / (tile_w + gap)).floor() as usize).max(1);
    tab.last_grid_cols = cols;
    let total = tab.filtered_indices.len();
    let num_rows = total.div_ceil(cols);
    let row_stride = tile_h + gap;
    let col_stride = tile_w + gap;
    let entries = Arc::clone(&tab.entries);

    let cache_arc = thumb_cache(ui.ctx());
    {
        let mut cache = cache_arc.lock().unwrap();
        let should_clear = {
            let shared = shared_state(ui.ctx());
            let mut g = shared.lock().unwrap();
            let req = g.clear_thumbnail_cache_requested;
            g.clear_thumbnail_cache_requested = false;
            req
        };
        if should_clear {
            cache.clear();
        }
        cache.drain(ui.ctx(), snap.config.thumbnail_cache_capacity);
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
            Arc::clone(&guard.cut_paths),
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

    // Register background interaction BEFORE ScrollArea items so files/folders sit on top in hit-testing.
    let avail_rect = ui.available_rect_before_wrap();
    tab.last_viewport_rows = (avail_rect.height() / row_stride).floor().max(1.0) as usize;
    let bg_rect = Rect::from_min_max(
        avail_rect.min,
        Pos2::new((avail_rect.max.x - 14.0).max(avail_rect.min.x), avail_rect.max.y),
    );
    let bg_resp = ui.interact(
        bg_rect,
        Id::new(("velofm_marquee_bg_grid", pane_id, tab.id)),
        Sense::click_and_drag(),
    );

    let mut first_cell_origin: Option<Pos2> = None;

    let scroll_resp = ScrollArea::vertical()
        .id_salt(("velofm_grid_scroll", pane_id, tab.id))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show_rows(ui, row_stride, num_rows, |ui, row_range| {
            for row_idx in row_range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let start = row_idx * cols;
                    let end = (start + cols).min(total);
                    for vis_idx in start..end {
                        let col_idx = vis_idx - start;
                        let entry_idx = tab.filtered_indices[vis_idx];
                        let entry = &entries[entry_idx];
                        let is_selected = tab.selected.contains(&entry.path);
                        let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                        let is_renaming =
                            inline_rename.as_ref().is_some_and(|r| r.path == entry.path);
                        let is_cursor = tab.cursor_index == Some(vis_idx);
                        let is_cut = cut_paths.contains(&entry.path);
                        let folder_sz = if entry.is_dir() {
                            tab.folder_sizes.get(&entry.path).copied()
                        } else {
                            None
                        };

                        let (tile_rect, resp) = ui.allocate_exact_size(
                            Vec2::new(tile_w, tile_h),
                            Sense::click_and_drag(),
                        );
                        if first_cell_origin.is_none() {
                            first_cell_origin = Some(Pos2::new(
                                tile_rect.min.x - col_idx as f32 * col_stride,
                                tile_rect.min.y - row_idx as f32 * row_stride,
                            ));
                        }
                        if scroll_cursor == Some(vis_idx) {
                            resp.scroll_to_me(None);
                        }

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
                            p.card_stroke()
                        };
                        let tile_r = CornerRadius::same(p.card_radius().min(10));
                        ui.painter().rect_filled(tile_rect, tile_r, bg);
                        ui.painter().rect_stroke(
                            tile_rect,
                            tile_r,
                            stroke,
                            egui::StrokeKind::Inside,
                        );

                        // Icon or thumbnail area
                        let thumb_box = Rect::from_min_size(
                            Pos2::new(tile_rect.left() + 12.0, tile_rect.top() + 8.0),
                            Vec2::new(tile_w - 24.0, (tile_h - 52.0).max(32.0)),
                        );

                        if snap.config.enable_thumbnails
                            && is_image_ext(&entry.extension)
                            && !entry.is_dir()
                            && !entry.attributes.is_cloud_only()
                        {
                            let maybe_tex = {
                                let mut cache = cache_arc.lock().unwrap();
                                cache.get_or_request(
                                    ui.ctx(),
                                    &entry.path,
                                    entry.size,
                                    snap.config.thumbnail_max_file_mb,
                                )
                            };
                            if let Some(tex) = maybe_tex {
                                let tex_size = tex.size_vec2();
                                let scale = (thumb_box.width() / tex_size.x.max(1.0))
                                    .min(thumb_box.height() / tex_size.y.max(1.0))
                                    .min(1.0);
                                let draw_size = tex_size * scale;
                                let img_rect = Rect::from_center_size(thumb_box.center(), draw_size);
                                egui::Image::new(&tex)
                                    .corner_radius(CornerRadius::same(4))
                                    .paint_at(ui, img_rect);
                                if is_cut {
                                    paint_cut_overlay(ui.painter(), img_rect, p);
                                }
                            } else {
                                let icon_rect = Rect::from_center_size(
                                    thumb_box.center(),
                                    Vec2::splat(thumb_box.height().min(44.0)),
                                );
                                paint_entry_icon_ex(
                                    ui.painter(),
                                    icon_rect,
                                    entry,
                                    p,
                                    is_cut,
                                    snap.config.show_folder_icons_color,
                                );
                            }
                        } else {
                            let icon_rect = Rect::from_center_size(
                                thumb_box.center(),
                                Vec2::splat(thumb_box.height().min(44.0)),
                            );
                            paint_entry_icon_ex(
                                ui.painter(),
                                icon_rect,
                                entry,
                                p,
                                is_cut,
                                snap.config.show_folder_icons_color,
                            );
                        }
                        if entry.kind.is_symlink() {
                            paint_symlink_arrow(
                                ui.painter(),
                                Rect::from_min_size(
                                    Pos2::new(tile_rect.left() + 6.0, tile_rect.bottom() - 56.0),
                                    Vec2::splat(16.0),
                                ),
                                p,
                            );
                        }
                        if entry.attributes.is_cloud_only() {
                            paint_cloud_icon(
                                ui.painter(),
                                Rect::from_min_size(
                                    Pos2::new(tile_rect.right() - 20.0, tile_rect.top() + 22.0),
                                    Vec2::splat(13.0),
                                ),
                                p.info,
                            );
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

                        // 2-line wrapped filename + muted sub-label (or inline rename)
                        let label_rect = Rect::from_min_max(
                            Pos2::new(tile_rect.left() + 5.0, tile_rect.bottom() - 42.0),
                            Pos2::new(tile_rect.right() - 5.0, tile_rect.bottom() - 4.0),
                        );
                        if is_renaming {
                            if let Some(ref mut ren) = inline_rename {
                                ui.allocate_new_ui(
                                    egui::UiBuilder::new().max_rect(label_rect),
                                    |ui| {
                                        let (commit, cancel, tab_next) =
                                            render_inline_rename_input(
                                                ui,
                                                pane_id,
                                                entry,
                                                &entries,
                                                ren,
                                                label_rect.width(),
                                                snap,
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
                                            if let Some(reverse) = tab_next {
                                                actions.push(UiAction::RenameInlineNext {
                                                    pane_id,
                                                    reverse,
                                                });
                                            }
                                            rename_done = true;
                                        } else if cancel {
                                            rename_done = true;
                                        } else if let Some(reverse) = tab_next {
                                            actions.push(UiAction::RenameInlineNext {
                                                pane_id,
                                                reverse,
                                            });
                                            rename_done = true;
                                        }
                                    },
                                );
                            }
                        } else {
                            let disp = format_display_name(entry, snap.config.show_extensions);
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
                            let font_sz = (snap.density.font_size() - 1.5).max(10.5);
                            let name_area = Rect::from_min_max(
                                label_rect.min,
                                Pos2::new(label_rect.right(), label_rect.bottom() - 13.0),
                            );
                            let hovered_single =
                                snap.config.click_mode == ClickMode::SingleClick && resp.hovered();
                            if hovered_single {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            let mut job = egui::text::LayoutJob::single_section(
                                disp,
                                egui::TextFormat {
                                    font_id: FontId::proportional(font_sz),
                                    color: text_col,
                                    underline: if hovered_single {
                                        Stroke::new(1.0_f32, text_col)
                                    } else {
                                        Stroke::NONE
                                    },
                                    ..Default::default()
                                },
                            );
                            job.wrap = egui::text::TextWrapping {
                                max_width: name_area.width(),
                                max_rows: 2,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let galley = ui.painter().layout_job(job);
                            let gx = name_area.center().x - galley.size().x * 0.5;
                            ui.painter()
                                .galley(Pos2::new(gx.max(name_area.left()), name_area.top()), galley, text_col);

                            // Muted sub-label (size or Folder)
                            let sub_text = if entry.is_dir() {
                                folder_sz
                                    .map(format_bytes)
                                    .unwrap_or_else(|| tr(lang, "kind.folder").to_string())
                            } else {
                                format_bytes(entry.size)
                            };
                            ui.painter().text(
                                Pos2::new(label_rect.center().x, label_rect.bottom() - 1.0),
                                Align2::CENTER_BOTTOM,
                                sub_text,
                                FontId::proportional(10.0),
                                p.text_muted,
                            );
                        }

                        handle_item_interactions(
                            ui.painter(),
                            &resp,
                            pane_id,
                            vis_idx,
                            entry,
                            tab,
                            snap,
                            actions,
                        );
                        if resp.hovered() {
                            resp.on_hover_ui(|ui| render_item_tooltip(ui, entry, folder_sz, snap));
                        }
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

    let layout = MarqueeLayout {
        origin: first_cell_origin.unwrap_or(scroll_resp.inner_rect.min),
        viewport: scroll_resp.inner_rect,
        cols,
        total,
        cell_w: tile_w,
        cell_h: tile_h,
        col_stride,
        row_stride,
    };
    handle_marquee_selection(ui, pane_id, &bg_resp, &layout, &entries, tab, snap, actions);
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
    let row_stride = row_h + ui.spacing().item_spacing.y;
    let col_stride = col_w + gap;
    let avail_w = ui.available_width().max(col_w);
    let cols = ((avail_w / col_stride).floor() as usize).max(1);
    tab.last_grid_cols = cols;
    let total = tab.filtered_indices.len();
    let num_rows = total.div_ceil(cols);
    let entries = Arc::clone(&tab.entries);

    let (mut inline_rename, cut_paths) = {
        let shared = shared_state(ui.ctx());
        let guard = shared.lock().unwrap();
        (
            guard
                .inline_rename
                .as_ref()
                .filter(|r| r.pane_id == pane_id)
                .cloned(),
            Arc::clone(&guard.cut_paths),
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

    // Register background interaction BEFORE ScrollArea items so files/folders sit on top in hit-testing.
    let avail_rect = ui.available_rect_before_wrap();
    tab.last_viewport_rows = (avail_rect.height() / row_stride).floor().max(1.0) as usize;
    let bg_rect = Rect::from_min_max(
        avail_rect.min,
        Pos2::new((avail_rect.max.x - 14.0).max(avail_rect.min.x), avail_rect.max.y),
    );
    let bg_resp = ui.interact(
        bg_rect,
        Id::new(("velofm_marquee_bg_compact", pane_id, tab.id)),
        Sense::click_and_drag(),
    );

    let mut first_cell_origin: Option<Pos2> = None;

    let scroll_resp = ScrollArea::vertical()
        .id_salt(("velofm_compact_scroll", pane_id, tab.id))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .show_rows(ui, row_stride, num_rows, |ui, row_range| {
            for row_idx in row_range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let start = row_idx * cols;
                    let end = (start + cols).min(total);
                    for vis_idx in start..end {
                        let col_idx = vis_idx - start;
                        let entry_idx = tab.filtered_indices[vis_idx];
                        let entry = &entries[entry_idx];
                        let is_selected = tab.selected.contains(&entry.path);
                        let tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                        let is_renaming =
                            inline_rename.as_ref().is_some_and(|r| r.path == entry.path);
                        let is_cursor = tab.cursor_index == Some(vis_idx);
                        let is_cut = cut_paths.contains(&entry.path);
                        let folder_sz = if entry.is_dir() {
                            tab.folder_sizes.get(&entry.path).copied()
                        } else {
                            None
                        };

                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(col_w, row_h), Sense::click_and_drag());
                        if first_cell_origin.is_none() {
                            first_cell_origin = Some(Pos2::new(
                                rect.min.x - col_idx as f32 * col_stride,
                                rect.min.y - row_idx as f32 * row_stride,
                            ));
                        }
                        if scroll_cursor == Some(vis_idx) {
                            resp.scroll_to_me(None);
                        }

                        let compact_r = CornerRadius::same(p.btn_radius().min(7));
                        if is_selected {
                            ui.painter()
                                .rect_filled(rect, compact_r, p.bg_selected);
                            ui.painter().rect_stroke(
                                rect,
                                compact_r,
                                Stroke::new(1.0_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        } else if is_cursor {
                            ui.painter().rect_stroke(
                                rect,
                                compact_r,
                                Stroke::new(1.0_f32, p.accent_hover),
                                egui::StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, compact_r, p.bg_hover);
                        }

                        let icon_sz = (row_h - 6.0).clamp(14.0, 20.0);
                        let icon_rect = Rect::from_min_size(
                            Pos2::new(rect.left() + 4.0, rect.center().y - icon_sz * 0.5),
                            Vec2::splat(icon_sz),
                        );
                        paint_entry_icon_ex(
                            ui.painter(),
                            icon_rect,
                            entry,
                            p,
                            is_cut,
                            snap.config.show_folder_icons_color,
                        );

                        if is_renaming {
                            if let Some(ref mut ren) = inline_rename {
                                let edit_rect = Rect::from_min_max(
                                    Pos2::new(icon_rect.right() + 4.0, rect.top() + 2.0),
                                    Pos2::new(rect.right() - 4.0, rect.bottom() - 2.0),
                                );
                                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
                                    let (commit, cancel, tab_next) = render_inline_rename_input(
                                        ui,
                                        pane_id,
                                        entry,
                                        &entries,
                                        ren,
                                        edit_rect.width(),
                                        snap,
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
                                        if let Some(reverse) = tab_next {
                                            actions.push(UiAction::RenameInlineNext {
                                                pane_id,
                                                reverse,
                                            });
                                        }
                                        rename_done = true;
                                    } else if cancel {
                                        rename_done = true;
                                    } else if let Some(reverse) = tab_next {
                                        actions.push(UiAction::RenameInlineNext {
                                            pane_id,
                                            reverse,
                                        });
                                        rename_done = true;
                                    }
                                });
                            }
                        } else {
                            let disp = format_display_name(entry, snap.config.show_extensions);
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
                            let text_rect = ui.painter().text(
                                Pos2::new(text_x, rect.center().y),
                                Align2::LEFT_CENTER,
                                truncate_chars(&disp, max_chars),
                                FontId::proportional(snap.density.font_size()),
                                text_col,
                            );
                            if snap.config.click_mode == ClickMode::SingleClick && resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(text_rect.left(), text_rect.bottom()),
                                        Pos2::new(text_rect.right(), text_rect.bottom()),
                                    ],
                                    Stroke::new(1.0_f32, text_col),
                                );
                            }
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

                        handle_item_interactions(
                            ui.painter(),
                            &resp,
                            pane_id,
                            vis_idx,
                            entry,
                            tab,
                            snap,
                            actions,
                        );
                        if resp.hovered() {
                            resp.on_hover_ui(|ui| render_item_tooltip(ui, entry, folder_sz, snap));
                        }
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

    let layout = MarqueeLayout {
        origin: first_cell_origin.unwrap_or(scroll_resp.inner_rect.min),
        viewport: scroll_resp.inner_rect,
        cols,
        total,
        cell_w: col_w,
        cell_h: row_h,
        col_stride,
        row_stride,
    };
    handle_marquee_selection(ui, pane_id, &bg_resp, &layout, &entries, tab, snap, actions);
}

#[allow(clippy::too_many_arguments)]
fn handle_marquee_selection(
    ui: &mut egui::Ui,
    pane_id: usize,
    bg_resp: &egui::Response,
    layout: &MarqueeLayout,
    entries: &[FileEntry],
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
        g.marquee_initial_selection.clear();
    } else if bg_resp.drag_started() {
        if let Some(pos) = pointer_pos {
            let additive = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            g.marquee_additive = additive;
            g.marquee_initial_selection = if additive {
                tab.selected.clone()
            } else {
                HashSet::new()
            };
            // Store content-relative start so scrolling during drag tracks off-screen items accurately
            let rel_start = Pos2::new(pos.x - layout.origin.x, pos.y - layout.origin.y);
            g.marquee_start = Some((pane_id, rel_start));
            g.marquee_rect = Some((pane_id, Rect::from_two_pos(pos, pos)));
        }
    } else if primary_down {
        if let (Some((pid, rel_start)), Some(curr)) = (g.marquee_start, pointer_pos) {
            if pid == pane_id {
                let start_screen = Pos2::new(
                    layout.origin.x + rel_start.x,
                    layout.origin.y + rel_start.y,
                );
                let mrect = Rect::from_two_pos(start_screen, curr);
                g.marquee_rect = Some((pane_id, mrect));

                let mut next_selected = if g.marquee_additive {
                    g.marquee_initial_selection.clone()
                } else {
                    HashSet::new()
                };

                let hits = layout.intersecting_indices(mrect);
                for vis_idx in hits {
                    if let Some(&entry_idx) = tab.filtered_indices.get(vis_idx) {
                        if let Some(entry) = entries.get(entry_idx) {
                            next_selected.insert(entry.path.clone());
                            tab.cursor_index = Some(vis_idx);
                        }
                    }
                }
                if next_selected != tab.selected {
                    tab.selected = next_selected;
                    tab.recompute_selected_bytes();
                }
            }
        }
    }

    if (!primary_down || released) && g.marquee_start.is_some_and(|(pid, _)| pid == pane_id) {
        g.marquee_start = None;
        g.marquee_rect = None;
        g.marquee_additive = false;
        g.marquee_initial_selection.clear();
        if released {
            if let Some(cursor) = tab.cursor_index {
                if let Some(&entry_idx) = tab.filtered_indices.get(cursor) {
                    if let Some(entry) = entries.get(entry_idx) {
                        actions.push(UiAction::RequestPreview(entry.path.clone()));
                    }
                }
            }
        }
    }

    if let Some((pid, mrect)) = g.marquee_rect {
        if pid == pane_id && mrect.width() > 2.0 && mrect.height() > 2.0 {
            let clipped = mrect.intersect(layout.viewport);
            if clipped.width() > 1.0 && clipped.height() > 1.0 {
                ui.painter().rect_filled(
                    clipped,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 40),
                );
                ui.painter().rect_stroke(
                    clipped,
                    CornerRadius::same(2),
                    Stroke::new(1.0_f32, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    drop(g);

    background_context_menu(bg_resp, pane_id, &tab.path, tab.view_mode, snap, actions);
}

#[allow(clippy::too_many_arguments)]
fn handle_item_interactions(
    painter: &egui::Painter,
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
        if snap.config.click_mode == ClickMode::SingleClick && !ctrl && !shift {
            actions.push(UiAction::OpenEntry {
                pane_id,
                path: entry.path.clone(),
            });
        }
        let _ = vis_idx;
    }

    if resp.double_clicked() && snap.config.click_mode == ClickMode::DoubleClick {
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

    // Drop target onto folder row/tile using ui.painter() (never debug_painter())
    if entry.is_dir() {
        if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(&resp.ctx) {
            let self_drop = payload.paths.iter().any(|src| src == &entry.path);
            if !self_drop && resp.hovered() {
                resp.ctx
                    .data_mut(|d| d.insert_temp(Id::new("velofm_hovered_drop_dir"), entry.path.clone()));
                painter.rect_filled(
                    resp.rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 30),
                );
                painter.rect_stroke(
                    resp.rect,
                    CornerRadius::same(4),
                    Stroke::new(1.8_f32, p.accent_hover),
                    egui::StrokeKind::Inside,
                );
                if resp.ctx.input(|i| i.pointer.any_released()) {
                    let is_copy = resolve_drag_is_copy(
                        &resp.ctx,
                        snap.config.drag_drop_policy,
                        &payload.paths,
                        &entry.path,
                    );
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

    // Rich Item Context Menu
    resp.context_menu(|ui| {
        let selected_paths: Vec<PathBuf> =
            if tab.selected.contains(&entry.path) && !tab.selected.is_empty() {
                tab.selected.iter().cloned().collect()
            } else {
                vec![entry.path.clone()]
            };
        let multi = selected_paths.len() > 1;

        if ui.button(tr(lang, "action.open")).clicked() {
            if multi {
                actions.push(UiAction::OpenSelected(pane_id));
            } else {
                actions.push(UiAction::OpenEntry {
                    pane_id,
                    path: entry.path.clone(),
                });
            }
            ui.close_menu();
        }
        if entry.is_dir()
            && !multi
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
            if multi {
                if ui.button(tr(lang, "action.open_selected_with")).clicked() {
                    actions.push(UiAction::OpenSelectedWith(pane_id));
                    ui.close_menu();
                }
            } else {
                if ui.button(tr(lang, "action.open_with")).clicked() {
                    actions.push(UiAction::OpenWith(entry.path.clone()));
                    ui.close_menu();
                }
                if ui.button(tr(lang, "action.open_admin")).clicked() {
                    actions.push(UiAction::RunAsAdmin(entry.path.clone()));
                    ui.close_menu();
                }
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
        if ui.button(tr(lang, "action.open_editor")).clicked() {
            actions.push(UiAction::OpenExternalEditor(entry.path.clone()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.reveal_explorer")).clicked() {
            actions.push(UiAction::RevealInExplorer(entry.path.clone()));
            ui.close_menu();
        }

        ui.separator();

        if ui
            .button(format!("{} (Ctrl+X)", tr(lang, "action.cut")))
            .clicked()
        {
            actions.push(UiAction::CutSelected(pane_id));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+C)", tr(lang, "action.copy")))
            .clicked()
        {
            actions.push(UiAction::CopySelected(pane_id));
            ui.close_menu();
        }
        if entry.is_dir() && !multi {
            if ui.button(tr(lang, "action.paste_into_folder")).clicked() {
                actions.push(UiAction::PasteIntoDir {
                    pane_id,
                    dest_dir: entry.path.clone(),
                });
                ui.close_menu();
            }
        } else if ui
            .button(format!("{} (Ctrl+V)", tr(lang, "action.paste")))
            .clicked()
        {
            actions.push(UiAction::PasteInto(pane_id));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (F5)", tr(lang, "action.copy_to_other")))
            .clicked()
        {
            actions.push(UiAction::CopyToOtherPane);
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Shift+F6)", tr(lang, "action.move_to_other")))
            .clicked()
        {
            actions.push(UiAction::MoveToOtherPane);
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.duplicate_items")).clicked() {
            actions.push(UiAction::DuplicateItems {
                pane_id,
                paths: selected_paths.clone(),
            });
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+Shift+C)", tr(lang, "action.copy_path")))
            .clicked()
        {
            actions.push(UiAction::CopyPathText(selected_paths.clone()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.copy_quoted_path")).clicked() {
            actions.push(UiAction::CopyQuotedPaths(selected_paths.clone()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.copy_wsl_path")).clicked() {
            actions.push(UiAction::CopyWslPaths(selected_paths.clone()));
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

        if !multi
            && ui
                .button(format!("{} (F2)", tr(lang, "action.rename")))
                .clicked()
        {
            let shared = shared_state(ui.ctx());
            shared.lock().unwrap().inline_rename = Some(InlineRenameState::new(
                pane_id,
                entry.path.clone(),
                entry.name.clone(),
            ));
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Ctrl+M)", tr(lang, "action.batch_rename")))
            .clicked()
        {
            actions.push(UiAction::OpenTool(ActiveTool::BatchRename));
            ui.close_menu();
        }

        // Tag Color submenu
        ui.menu_button(tr(lang, "props.tag"), |ui| {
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
            actions.push(UiAction::CreateArchivePrompt {
                sources: selected_paths.clone(),
                dest_dir: tab.path.clone(),
            });
            ui.close_menu();
        }

        if !multi && entry.extension.eq_ignore_ascii_case("zip") && !entry.is_dir() {
            if ui.button(tr(lang, "archive.extract_here")).clicked() {
                actions.push(UiAction::ExtractArchiveHere(entry.path.clone()));
                ui.close_menu();
            }
            let stem = entry
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "extracted".to_string());
            if ui
                .button(format!("{} ({stem}/)", tr(lang, "archive.extract_subdir")))
                .clicked()
            {
                actions.push(UiAction::ExtractArchiveToSubdir(entry.path.clone()));
                ui.close_menu();
            }
            if ui.button(tr(lang, "tool.archive")).clicked() {
                actions.push(UiAction::OpenArchive(entry.path.clone()));
                ui.close_menu();
            }
        }

        if entry.is_dir() && !multi {
            if ui.button(tr(lang, "action.compute_folder_size")).clicked() {
                actions.push(UiAction::ComputeSingleFolderSize {
                    pane_id,
                    path: entry.path.clone(),
                });
                ui.close_menu();
            }
            if ui.button(tr(lang, "action.pin")).clicked() {
                actions.push(UiAction::PinFolder(entry.path.clone()));
                ui.close_menu();
            }
        }

        ui.separator();

        if ui
            .button(format!("{} (Alt+Enter)", tr(lang, "action.properties")))
            .clicked()
        {
            if multi {
                actions.push(UiAction::ShowMultiProperties(selected_paths.clone()));
            } else {
                actions.push(UiAction::ShowProperties(entry.path.clone()));
            }
            ui.close_menu();
        }
        if ui
            .button(format!("{} (Del)", tr(lang, "action.delete")))
            .clicked()
        {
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
        ui.menu_button(tr(lang, "action.new_template"), |ui| {
            for (label, ext) in [
                ("Text Document (.txt)", "txt"),
                ("Markdown Note (.md)", "md"),
                ("JSON Data (.json)", "json"),
                ("PowerShell Script (.ps1)", "ps1"),
            ] {
                if ui.button(label).clicked() {
                    actions.push(UiAction::CreateTemplateFile {
                        pane_id,
                        extension: ext.to_string(),
                    });
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        ui.menu_button(tr(lang, "settings.default_view"), |ui| {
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
        ui.menu_button(tr(lang, "settings.default_sort_col"), |ui| {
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
        if ui
            .button(format!("{} (Ctrl+R)", tr(lang, "nav.refresh")))
            .clicked()
        {
            actions.push(UiAction::RefreshPane(pane_id));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.properties")).clicked() {
            actions.push(UiAction::ShowProperties(cwd_owned));
            ui.close_menu();
        }
    });
}

fn uniform_header_button(ui: &mut egui::Ui, label: &str, p: &crate::ui::theme::ThemePalette) {
    let text = RichText::new(label).small().strong().color(p.text_secondary);
    let _ = ui.add(
        egui::Button::new(text)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(0.0, 24.0)),
    );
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
                .stroke(Stroke::NONE)
                .min_size(Vec2::new(0.0, 24.0)),
        )
        .clicked()
    {
        actions.push(UiAction::SetSort { pane_id, col });
    }
}

/// Renders inline `F2` rename input with live validation, error tooltip, and `Tab`/`Shift+Tab` cycling.
/// Returns `(commit, cancel, tab_next_reverse)`.
fn render_inline_rename_input(
    ui: &mut egui::Ui,
    pane_id: usize,
    entry: &FileEntry,
    entries: &[FileEntry],
    ren: &mut InlineRenameState,
    width: f32,
    snap: &UiContextSnapshot<'_>,
) -> (bool, bool, Option<bool>) {
    let p = snap.palette;
    let lang = snap.lang;
    let edit_id = Id::new(("velofm_inline_rename", pane_id, &entry.path));

    // Lock Tab so egui focus traversal does not steal Tab/Shift+Tab from inline rename.
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            edit_id,
            EventFilter {
                tab: true,
                ..Default::default()
            },
        );
    });

    let (tab_pressed, shift_held, enter, esc) = ui.input_mut(|i| {
        let shift = i.modifiers.shift;
        let tab = i.consume_key(Modifiers::NONE, Key::Tab)
            || i.consume_key(Modifiers::SHIFT, Key::Tab);
        let enter = i.key_pressed(Key::Enter);
        let esc = i.key_pressed(Key::Escape);
        (tab, shift, enter, esc)
    });

    if ren.select_stem_pending || ren.focus_requested {
        ren.validate(entries, &entry.name);
    }

    let stroke_col = if ren.validation_error.is_some() {
        p.error
    } else {
        p.accent
    };
    let mut output = egui::Frame::new()
        .fill(p.bg_primary)
        .stroke(Stroke::new(1.5_f32, stroke_col))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            TextEdit::singleline(&mut ren.text)
                .id(edit_id)
                .frame(false)
                .desired_width((width - 10.0).max(60.0))
                .show(ui)
        })
        .inner;

    if ren.select_stem_pending || ren.focus_requested {
        output.response.request_focus();
        if ren.select_stem_pending {
            let stem_chars = stem_char_len(&ren.text, entry.is_dir());
            output.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(stem_chars),
            )));
            output.state.store(ui.ctx(), output.response.id);
            ren.select_stem_pending = false;
        }
        ren.focus_requested = false;
    }

    if output.response.changed() {
        ren.validate(entries, &entry.name);
    }

    if let Some(err_key) = ren.validation_error {
        let err_pos = Pos2::new(output.response.rect.left(), output.response.rect.bottom() + 4.0);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::new(("velofm_rename_err_tip", pane_id)),
        ));
        let galley = painter.layout_no_wrap(
            tr(lang, err_key).to_string(),
            FontId::proportional(11.5),
            Color32::WHITE,
        );
        let tip_rect = Rect::from_min_size(err_pos, galley.size() + Vec2::new(12.0, 6.0));
        painter.rect_filled(tip_rect, CornerRadius::same(4), p.error);
        painter.galley(err_pos + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
    }

    let is_valid = ren.validation_error.is_none();
    if tab_pressed {
        if is_valid {
            return (true, false, Some(shift_held));
        }
        return (false, false, Some(shift_held));
    }
    if enter {
        if is_valid {
            return (true, false, None);
        }
        output.response.request_focus();
        return (false, false, None);
    }
    if esc {
        return (false, true, None);
    }
    if output.response.lost_focus() {
        return if is_valid {
            (true, false, None)
        } else {
            (false, true, None)
        };
    }

    (false, false, None)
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

fn format_modified(entry: &FileEntry, date_format: DateFormat, lang: Language) -> String {
    match entry.modified {
        Some(dt) => {
            let local: DateTime<Local> = DateTime::from(dt);
            match date_format {
                DateFormat::Iso24h => local.format("%Y-%m-%d %H:%M").to_string(),
                DateFormat::LocalShort => local.format("%d.%m.%Y %H:%M").to_string(),
                DateFormat::Relative => format_relative_time(dt, local, lang),
            }
        }
        None => "--".to_string(),
    }
}

fn format_relative_time(dt: DateTime<Utc>, local: DateTime<Local>, lang: Language) -> String {
    let secs = Utc::now().signed_duration_since(dt).num_seconds();
    if secs < 0 {
        return local.format("%Y-%m-%d %H:%M").to_string();
    }
    if secs < 60 {
        return match lang {
            Language::En => "just now".to_string(),
            Language::Tr => "az önce".to_string(),
        };
    }
    let mins = secs / 60;
    if mins < 60 {
        return match lang {
            Language::En => format!("{mins}m ago"),
            Language::Tr => format!("{mins} dk önce"),
        };
    }
    let hours = mins / 60;
    if hours < 24 {
        return match lang {
            Language::En => format!("{hours}h ago"),
            Language::Tr => format!("{hours} sa önce"),
        };
    }
    let days = hours / 24;
    if days < 30 {
        return match lang {
            Language::En => format!("{days}d ago"),
            Language::Tr => format!("{days} gün önce"),
        };
    }
    local.format("%Y-%m-%d").to_string()
}

fn format_attributes(entry: &FileEntry) -> String {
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

fn render_item_tooltip(
    ui: &mut egui::Ui,
    entry: &FileEntry,
    folder_size: Option<u64>,
    snap: &UiContextSnapshot<'_>,
) {
    let lang = snap.lang;
    let p = snap.palette;
    let kind = entry_type_label(entry, lang);
    let size_line = if entry.is_dir() {
        folder_size
            .map(format_bytes)
            .unwrap_or_else(|| tr(lang, "kind.folder").to_string())
    } else {
        format_bytes(entry.size)
    };
    let mod_str = format_modified(entry, snap.config.date_format, lang);
    ui.label(RichText::new(&entry.name).strong().color(p.text_primary));
    ui.label(
        RichText::new(format!("{kind} • {size_line} • {mod_str}"))
            .small()
            .color(p.text_secondary),
    );
}

/// Renders the Windows 11++ "This PC / Home" dashboard inside the file pane.
pub fn render_this_pc_dashboard(
    ui: &mut egui::Ui,
    pane_id: usize,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let p = snap.palette;
    let lang = snap.lang;
    let (drives, known_folders, wsl_distros) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        (
            g.drives_snapshot.clone(),
            g.known_folders_snapshot.clone(),
            g.wsl_distros.clone(),
        )
    };

    ScrollArea::vertical()
        .id_salt(("velofm_this_pc_scroll", pane_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    // Hero header banner
                    egui::Frame::new()
                        .fill(p.bg_secondary)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let (icon_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                paint_this_pc_icon(ui.painter(), icon_r, p.accent);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(tr(lang, "nav.this_pc"))
                                            .size(snap.density.font_size() + 4.0)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(tr(lang, "thispc.subtitle"))
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if crate::ui::widgets::modern_button_small(
                                        ui,
                                        tr(lang, "nav.refresh"),
                                        crate::ui::widgets::ButtonVariant::Secondary,
                                        true,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::RefreshPane(pane_id));
                                    }
                                    if crate::ui::widgets::modern_button_small(
                                        ui,
                                        tr(lang, "net.tab.discover"),
                                        crate::ui::widgets::ButtonVariant::Secondary,
                                        true,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::OpenNetworkHub(
                                            NetworkHubTab::Discover,
                                        ));
                                    }
                                    if crate::ui::widgets::modern_button_small(
                                        ui,
                                        &format!("+ {}", tr(lang, "net.tab.connect")),
                                        crate::ui::widgets::ButtonVariant::Primary,
                                        true,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::OpenNetworkHub(
                                            NetworkHubTab::Connect,
                                        ));
                                    }
                                });
                            });
                        });

                    ui.add_space(12.0);

                    // 1. Quick Access Known Folders Grid
                    if !known_folders.is_empty() {
                        ui.label(
                            RichText::new(tr(lang, "sidebar.quick_access"))
                                .small()
                                .strong()
                                .color(p.text_muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                            for (key, path) in &known_folders {
                                let label = tr(lang, match key.as_str() {
                                    "folder.desktop" => "folder.desktop",
                                    "folder.downloads" => "folder.downloads",
                                    "folder.documents" => "folder.documents",
                                    "folder.pictures" => "folder.pictures",
                                    "folder.music" => "folder.music",
                                    "folder.videos" => "folder.videos",
                                    _ => "folder.home",
                                });
                                let kind = KnownFolderKind::from_key(key);
                                let card_w = 152.0_f32;
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(card_w, 46.0),
                                    Sense::click(),
                                );
                                let fill = if resp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_secondary
                                };
                                let stroke_col = if resp.hovered() {
                                    p.accent
                                } else {
                                    p.border
                                };
                                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0_f32, stroke_col),
                                    egui::StrokeKind::Inside,
                                );
                                let ir = Rect::from_min_size(
                                    Pos2::new(rect.left() + 10.0, rect.center().y - 10.0),
                                    Vec2::splat(20.0),
                                );
                                let ic = match kind {
                                    KnownFolderKind::Desktop => p.info,
                                    KnownFolderKind::Downloads => p.success,
                                    KnownFolderKind::Documents => p.accent,
                                    KnownFolderKind::Pictures => Color32::from_rgb(0xBC, 0x8C, 0xFF),
                                    KnownFolderKind::Music => Color32::from_rgb(0xFB, 0x8F, 0x44),
                                    KnownFolderKind::Videos => p.warning,
                                    KnownFolderKind::Home => p.accent,
                                };
                                paint_known_folder_icon(ui.painter(), ir, kind, ic, p);
                                ui.painter().text(
                                    Pos2::new(ir.right() + 8.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    truncate_chars(label, 16),
                                    FontId::proportional(snap.density.font_size()),
                                    p.text_primary,
                                );
                                if resp.clicked() {
                                    actions.push(UiAction::Navigate {
                                        pane_id,
                                        path: path.clone(),
                                    });
                                } else if resp.middle_clicked() {
                                    actions.push(UiAction::OpenInNewTab {
                                        pane_id,
                                        path: path.clone(),
                                    });
                                }
                            }
                        });
                        ui.add_space(14.0);
                    }

                    // 2. Devices and Drives Cards
                    ui.label(
                        RichText::new(tr(lang, "thispc.devices_drives"))
                            .small()
                            .strong()
                            .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(10.0);
                        for drive in &drives {
                            let card_sz = Vec2::new(258.0, 82.0);
                            let (rect, resp) = ui.allocate_exact_size(card_sz, Sense::click());
                            let fill = if resp.hovered() {
                                p.bg_hover
                            } else {
                                p.bg_secondary
                            };
                            let stroke = if resp.hovered() {
                                Stroke::new(1.2_f32, p.accent)
                            } else {
                                p.card_stroke()
                            };
                            let drive_r = CornerRadius::same(p.card_radius());
                            ui.painter().rect_filled(rect, drive_r, fill);
                            ui.painter().rect_stroke(
                                rect,
                                drive_r,
                                stroke,
                                egui::StrokeKind::Inside,
                            );

                            let ir = Rect::from_min_size(
                                Pos2::new(rect.left() + 12.0, rect.top() + 12.0),
                                Vec2::splat(26.0),
                            );
                            paint_drive_icon(ui.painter(), ir, drive.kind, p);

                            let title = if drive.label.is_empty() {
                                format!("{} ({})", tr(lang, "sidebar.local_disk"), drive.letter)
                            } else {
                                format!("{} ({})", drive.label, drive.letter)
                            };
                            ui.painter().text(
                                Pos2::new(ir.right() + 10.0, rect.top() + 18.0),
                                Align2::LEFT_CENTER,
                                truncate_chars(&title, 22),
                                FontId::proportional(snap.density.font_size()),
                                p.text_primary,
                            );

                            if !drive.file_system.is_empty() {
                                ui.painter().text(
                                    Pos2::new(rect.right() - 10.0, rect.top() + 18.0),
                                    Align2::RIGHT_CENTER,
                                    &drive.file_system,
                                    FontId::monospace(10.0),
                                    p.text_muted,
                                );
                            }

                            if let Some(ref unc) = drive.remote_target {
                                ui.painter().text(
                                    Pos2::new(ir.right() + 10.0, rect.top() + 33.0),
                                    Align2::LEFT_CENTER,
                                    truncate_chars(unc, 28),
                                    FontId::monospace(10.5),
                                    p.info,
                                );
                            }

                            if drive.total_bytes > 0 {
                                let bar_rect = Rect::from_min_max(
                                    Pos2::new(ir.right() + 10.0, rect.bottom() - 32.0),
                                    Pos2::new(rect.right() - 12.0, rect.bottom() - 25.0),
                                );
                                ui.painter()
                                    .rect_filled(bar_rect, CornerRadius::same(3), p.bg_recessed);
                                let frac = drive.used_fraction();
                                if frac > 0.0 {
                                    let fill_w = (bar_rect.width() * frac).max(3.0);
                                    let bar_col = if frac > 0.92 {
                                        p.error
                                    } else if frac > 0.80 {
                                        p.warning
                                    } else {
                                        p.accent
                                    };
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            bar_rect.min,
                                            Vec2::new(fill_w, bar_rect.height()),
                                        ),
                                        CornerRadius::same(3),
                                        bar_col,
                                    );
                                }
                                let cap_txt = tr_fmt(
                                    lang,
                                    "sidebar.free_of",
                                    &[
                                        ("free", &format_bytes(drive.free_bytes)),
                                        ("total", &format_bytes(drive.total_bytes)),
                                    ],
                                );
                                ui.painter().text(
                                    Pos2::new(ir.right() + 10.0, rect.bottom() - 14.0),
                                    Align2::LEFT_CENTER,
                                    cap_txt,
                                    FontId::proportional(11.0),
                                    p.text_secondary,
                                );
                            }

                            if resp.clicked() {
                                actions.push(UiAction::Navigate {
                                    pane_id,
                                    path: drive.path.clone(),
                                });
                            } else if resp.middle_clicked() {
                                actions.push(UiAction::OpenInNewTab {
                                    pane_id,
                                    path: drive.path.clone(),
                                });
                            }
                            resp.context_menu(|ui| {
                                if ui.button(tr(lang, "action.open")).clicked() {
                                    actions.push(UiAction::Navigate {
                                        pane_id,
                                        path: drive.path.clone(),
                                    });
                                    ui.close_menu();
                                }
                                if ui.button(tr(lang, "action.open_new_tab")).clicked() {
                                    actions.push(UiAction::OpenInNewTab {
                                        pane_id,
                                        path: drive.path.clone(),
                                    });
                                    ui.close_menu();
                                }
                                if let Some(ref unc) = drive.remote_target {
                                    if ui.button(tr(lang, "net.copy_unc")).clicked() {
                                        ui.ctx().copy_text(unc.clone());
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(
                                            RichText::new(tr(lang, "net.disconnect")).color(p.error),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::DisconnectNetworkDrive {
                                            target: drive.letter.clone(),
                                            force: false,
                                        });
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });

                    ui.add_space(14.0);

                    // 3. Saved Network & Remote Locations
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "thispc.network_locations"))
                                .small()
                                .strong()
                                .color(p.text_muted),
                        );
                        if ui
                            .small_button(format!("+ {}", tr(lang, "net.hub_title")))
                            .clicked()
                        {
                            actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
                        }
                    });
                    ui.add_space(4.0);
                    if snap.config.saved_network_locations.is_empty() {
                        ui.label(
                            RichText::new(tr(lang, "net.empty_saved"))
                                .small()
                                .color(p.text_muted),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                            for loc in &snap.config.saved_network_locations {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(240.0, 52.0),
                                    Sense::click(),
                                );
                                let fill = if resp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_secondary
                                };
                                let stroke_col = if resp.hovered() { p.accent } else { p.border };
                                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0_f32, stroke_col),
                                    egui::StrokeKind::Inside,
                                );
                                let ir = Rect::from_min_size(
                                    Pos2::new(rect.left() + 10.0, rect.center().y - 10.0),
                                    Vec2::splat(20.0),
                                );
                                if matches!(
                                    loc.protocol,
                                    crate::model::RemoteProtocol::Smb
                                        | crate::model::RemoteProtocol::WebDav
                                ) {
                                    paint_server_icon(ui.painter(), ir, p.info, p);
                                } else {
                                    paint_network_icon(ui.painter(), ir, p.accent);
                                }
                                let title = if loc.name.trim().is_empty() {
                                    loc.host.as_str()
                                } else {
                                    loc.name.as_str()
                                };
                                ui.painter().text(
                                    Pos2::new(ir.right() + 8.0, rect.top() + 17.0),
                                    Align2::LEFT_CENTER,
                                    truncate_chars(title, 20),
                                    FontId::proportional(snap.density.font_size()),
                                    p.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.right() - 8.0, rect.top() + 17.0),
                                    Align2::RIGHT_CENTER,
                                    loc.protocol.badge(),
                                    FontId::monospace(10.0),
                                    p.accent,
                                );
                                ui.painter().text(
                                    Pos2::new(ir.right() + 8.0, rect.bottom() - 15.0),
                                    Align2::LEFT_CENTER,
                                    truncate_chars(&loc.host, 28),
                                    FontId::monospace(10.5),
                                    p.text_muted,
                                );
                                if resp.clicked() {
                                    actions.push(UiAction::ConnectNetworkLocation(loc.clone()));
                                }
                                resp.context_menu(|ui| {
                                    if ui.button(tr(lang, "net.connect_open")).clicked() {
                                        actions.push(UiAction::ConnectNetworkLocation(loc.clone()));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(
                                            RichText::new(tr(lang, "sidebar.delete_workspace"))
                                                .color(p.error),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::RemoveSavedNetworkLocation(
                                            loc.id.clone(),
                                        ));
                                        ui.close_menu();
                                    }
                                });
                            }
                        });
                    }

                    // 4. WSL Linux Distributions
                    if !wsl_distros.is_empty() {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(tr(lang, "thispc.wsl_distros"))
                                .small()
                                .strong()
                                .color(p.text_muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                            for distro in &wsl_distros {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(190.0, 44.0),
                                    Sense::click(),
                                );
                                let fill = if resp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_secondary
                                };
                                let stroke_col = if resp.hovered() { p.accent } else { p.border };
                                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0_f32, stroke_col),
                                    egui::StrokeKind::Inside,
                                );
                                let ir = Rect::from_min_size(
                                    Pos2::new(rect.left() + 10.0, rect.center().y - 9.0),
                                    Vec2::splat(18.0),
                                );
                                paint_linux_icon(ui.painter(), ir, p.warning);
                                ui.painter().text(
                                    Pos2::new(ir.right() + 8.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    truncate_chars(&distro.name, 18),
                                    FontId::proportional(snap.density.font_size()),
                                    p.text_primary,
                                );
                                if resp.clicked() {
                                    actions.push(UiAction::Navigate {
                                        pane_id,
                                        path: distro.unc_path.clone(),
                                    });
                                } else if resp.middle_clicked() {
                                    actions.push(UiAction::OpenInNewTab {
                                        pane_id,
                                        path: distro.unc_path.clone(),
                                    });
                                }
                            }
                        });
                    }

                    // 5. Recent Locations Pills
                    if !snap.config.recent_paths.is_empty() {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(tr(lang, "thispc.recent_places"))
                                .small()
                                .strong()
                                .color(p.text_muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                            for rp in snap.config.recent_paths.iter().take(10) {
                                let label = rp
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| rp.display().to_string());
                                let btn = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(truncate_chars(&label, 28))
                                                .small()
                                                .color(p.text_secondary),
                                        )
                                        .fill(p.bg_secondary)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(12)),
                                    )
                                    .on_hover_text(rp.display().to_string());
                                if btn.clicked() {
                                    actions.push(UiAction::Navigate {
                                        pane_id,
                                        path: rp.clone(),
                                    });
                                }
                            }
                        });
                    }
                    let _ = paint_disconnect_icon;
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marquee_layout_intersects_scrolled_details_and_grid_ranges() {
        let details = MarqueeLayout {
            origin: Pos2::new(10.0, -280.0), // Scrolled 10 rows down
            viewport: Rect::from_min_size(Pos2::new(10.0, 0.0), Vec2::new(400.0, 300.0)),
            cols: 1,
            total: 100,
            cell_w: 400.0,
            cell_h: 28.0,
            col_stride: 400.0,
            row_stride: 28.0,
        };
        let drag_rect = Rect::from_min_max(Pos2::new(50.0, 10.0), Pos2::new(150.0, 70.0));
        let hits = details.intersecting_indices(drag_rect);
        // rel_y: [290, 350] => rows 10..=12
        assert_eq!(hits, vec![10, 11, 12]);

        let grid = MarqueeLayout {
            origin: Pos2::new(0.0, 0.0),
            viewport: Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 500.0)),
            cols: 4,
            total: 10,
            cell_w: 116.0,
            cell_h: 128.0,
            col_stride: 124.0,
            row_stride: 136.0,
        };
        // Covers cols 1..=2, rows 0..=1 => indices 1, 2, 5, 6
        let grid_rect = Rect::from_min_max(Pos2::new(130.0, 50.0), Pos2::new(260.0, 180.0));
        assert_eq!(grid.intersecting_indices(grid_rect), vec![1, 2, 5, 6]);
    }

    #[test]
    fn volume_root_key_distinguishes_same_and_cross_drive() {
        let a = Path::new("C:\\Users\\Alice\\a.txt");
        let b = Path::new("c:\\Projects\\b");
        let d = Path::new("D:\\Backup\\c");
        assert_eq!(volume_root_key(a), volume_root_key(b));
        assert_ne!(volume_root_key(a), volume_root_key(d));
    }
}
