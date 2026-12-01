use crate::model::{DiskNode, TreemapRect};
use rayon::prelude::*;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Recursively aggregates disk usage into a hierarchical `DiskNode` tree.
/// Symlinks and Windows NTFS junctions are never traversed to prevent cycles.
pub fn scan_disk_tree(root: &Path, cancel: &AtomicBool) -> Result<DiskNode, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Disk usage scan cancelled".to_string());
    }
    if !root.exists() {
        return Err(format!("Path does not exist: {}", root.display()));
    }

    let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| root.display().to_string());

    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(DiskNode {
            name,
            path: root.to_path_buf(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            file_count: usize::from(!meta.is_dir()),
            is_dir: false,
            children: Vec::new(),
        });
    }

    scan_dir_recursive(root, name, cancel)
}

fn scan_dir_recursive(dir: &Path, name: String, cancel: &AtomicBool) -> Result<DiskNode, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Disk usage scan cancelled".to_string());
    }

    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => {
            return Ok(DiskNode {
                name,
                path: dir.to_path_buf(),
                size: 0,
                file_count: 0,
                is_dir: true,
                children: Vec::new(),
            });
        }
    };

    let raw_entries: Vec<fs::DirEntry> = entries.flatten().collect();
    let child_results: Vec<Result<Option<DiskNode>, String>> = raw_entries
        .into_par_iter()
        .map(|entry| {
            if cancel.load(Ordering::Relaxed) {
                return Err("Disk usage scan cancelled".to_string());
            }
            let Ok(ft) = entry.file_type() else {
                return Ok(None);
            };
            let child_name = entry.file_name().to_string_lossy().into_owned();
            let child_path = entry.path();

            // Never follow symlinks/junctions to prevent cycles.
            if ft.is_symlink() {
                return Ok(None);
            }

            if ft.is_dir() {
                let node = scan_dir_recursive(&child_path, child_name, cancel)?;
                Ok(Some(node))
            } else {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                Ok(Some(DiskNode {
                    name: child_name,
                    path: child_path,
                    size,
                    file_count: 1,
                    is_dir: false,
                    children: Vec::new(),
                }))
            }
        })
        .collect();

    let mut children = Vec::with_capacity(child_results.len());
    let mut total_size = 0u64;
    let mut total_files = 0usize;

    for res in child_results {
        if let Some(child) = res? {
            total_size = total_size.saturating_add(child.size);
            total_files = total_files.saturating_add(child.file_count);
            children.push(child);
        }
    }

    children.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));

    Ok(DiskNode {
        name,
        path: dir.to_path_buf(),
        size: total_size,
        file_count: total_files,
        is_dir: true,
        children,
    })
}

fn category_color(node: &DiskNode) -> [u8; 3] {
    if node.is_dir {
        return [88, 166, 255]; // Folder blue
    }
    let ext = node
        .path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "java" | "cs"
        | "toml" | "json" | "yaml" | "yml" => [63, 185, 80], // Code green
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tiff" => {
            [188, 140, 255] // Media purple
        }
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "mp3" | "wav" | "flac" | "ogg" => {
            [251, 143, 68] // AV orange
        }
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" => [227, 179, 65], // Archive gold
        "pdf" | "doc" | "docx" | "txt" | "md" | "csv" | "xlsx" => [121, 192, 255], // Docs cyan
        "exe" | "dll" | "sys" | "msi" | "bin" | "iso" => [248, 81, 73], // Binary red
        _ => [139, 148, 158], // Other slate
    }
}

#[derive(Clone, Copy)]
struct RectF64 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl RectF64 {
    fn short_side(&self) -> f64 {
        self.w.min(self.h)
    }
}

/// Computes worst aspect ratio in a row according to Bruls, Huizing, and van Wijk (2000).
fn worst_ratio(row_areas: &[f64], side: f64) -> f64 {
    if row_areas.is_empty() || side <= 0.0 {
        return f64::INFINITY;
    }
    let sum: f64 = row_areas.iter().sum();
    if sum <= 0.0 {
        return f64::INFINITY;
    }
    let mut max_a = 0.0_f64;
    let mut min_a = f64::INFINITY;
    for &a in row_areas {
        if a > max_a {
            max_a = a;
        }
        if a < min_a {
            min_a = a;
        }
    }
    if min_a <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max_a / sum2).max(sum2 / (s2 * min_a))
}

fn layout_row(
    row: &[(&DiskNode, f64)],
    bounds: &mut RectF64,
    max_w: f64,
    max_h: f64,
    out: &mut Vec<TreemapRect>,
) {
    let row_sum: f64 = row.iter().map(|(_, a)| *a).sum();
    if row_sum <= 0.0 || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return;
    }

    // Lay along the shorter edge of `bounds` to maintain square-like cells.
    if bounds.w >= bounds.h {
        let strip_w = (row_sum / bounds.h).min(bounds.w);
        let mut cur_y = bounds.y;
        let rem_h = bounds.h;
        for (idx, (node, area)) in row.iter().enumerate() {
            let cell_h = if idx + 1 == row.len() {
                (bounds.y + rem_h - cur_y).max(0.0)
            } else if strip_w > 0.0 {
                (*area / strip_w).min((bounds.y + rem_h - cur_y).max(0.0))
            } else {
                0.0
            };
            push_clamped_rect(out, node, bounds.x, cur_y, strip_w, cell_h, max_w, max_h);
            cur_y += cell_h;
        }
        bounds.x += strip_w;
        bounds.w = (bounds.w - strip_w).max(0.0);
    } else {
        let strip_h = (row_sum / bounds.w).min(bounds.h);
        let mut cur_x = bounds.x;
        let rem_w = bounds.w;
        for (idx, (node, area)) in row.iter().enumerate() {
            let cell_w = if idx + 1 == row.len() {
                (bounds.x + rem_w - cur_x).max(0.0)
            } else if strip_h > 0.0 {
                (*area / strip_h).min((bounds.x + rem_w - cur_x).max(0.0))
            } else {
                0.0
            };
            push_clamped_rect(out, node, cur_x, bounds.y, cell_w, strip_h, max_w, max_h);
            cur_x += cell_w;
        }
        bounds.y += strip_h;
        bounds.h = (bounds.h - strip_h).max(0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_clamped_rect(
    out: &mut Vec<TreemapRect>,
    node: &DiskNode,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    max_w: f64,
    max_h: f64,
) {
    let cx = x.clamp(0.0, max_w);
    let cy = y.clamp(0.0, max_h);
    let cw = w.max(0.0).min(max_w - cx);
    let ch = h.max(0.0).min(max_h - cy);
    if cw <= 0.0 || ch <= 0.0 {
        return;
    }
    out.push(TreemapRect {
        name: node.name.clone(),
        path: node.path.clone(),
        size: node.size,
        is_dir: node.is_dir,
        x: cx as f32,
        y: cy as f32,
        w: cw as f32,
        h: ch as f32,
        color: category_color(node),
    });
}

/// Computes a Bruls-Huizing-van Wijk squarified treemap layout for `node.children`
/// inside `[0, width] x [0, height]`.
pub fn compute_squarified_treemap(node: &DiskNode, width: f32, height: f32) -> Vec<TreemapRect> {
    if width <= 0.0 || height <= 0.0 || node.children.is_empty() {
        return Vec::new();
    }

    let mut non_empty: Vec<&DiskNode> = node.children.iter().filter(|c| c.size > 0).collect();
    if non_empty.is_empty() {
        return Vec::new();
    }
    non_empty.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));

    let total_size: u128 = non_empty.iter().map(|c| c.size as u128).sum();
    if total_size == 0 {
        return Vec::new();
    }

    let max_w = width as f64;
    let max_h = height as f64;
    let total_area = max_w * max_h;

    let items: Vec<(&DiskNode, f64)> = non_empty
        .into_iter()
        .map(|child| {
            let area = (child.size as f64 / total_size as f64) * total_area;
            (child, area)
        })
        .collect();

    let mut bounds = RectF64 {
        x: 0.0,
        y: 0.0,
        w: max_w,
        h: max_h,
    };
    let mut out = Vec::with_capacity(items.len());
    let mut row: Vec<(&DiskNode, f64)> = Vec::new();
    let mut row_areas: Vec<f64> = Vec::new();

    for (child, area) in items {
        if row.is_empty() {
            row.push((child, area));
            row_areas.push(area);
            continue;
        }

        let side = bounds.short_side();
        let current_worst = worst_ratio(&row_areas, side);
        row_areas.push(area);
        let next_worst = worst_ratio(&row_areas, side);

        if next_worst <= current_worst {
            row.push((child, area));
        } else {
            row_areas.pop();
            layout_row(&row, &mut bounds, max_w, max_h, &mut out);
            row.clear();
            row_areas.clear();
            row.push((child, area));
            row_areas.push(area);
        }
    }

    if !row.is_empty() {
        layout_row(&row, &mut bounds, max_w, max_h, &mut out);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_disk_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_disk_tree_aggregates_sizes_and_counts() {
        let dir = temp_dir("agg");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("a.bin"), vec![1u8; 100]).unwrap();
        fs::write(sub.join("b.bin"), vec![2u8; 250]).unwrap();
        fs::write(sub.join("c.rs"), vec![3u8; 50]).unwrap();

        let cancel = AtomicBool::new(false);
        let tree = scan_disk_tree(&dir, &cancel).unwrap();
        assert_eq!(tree.size, 400);
        assert_eq!(tree.file_count, 3);
        assert_eq!(tree.children.len(), 2);
        assert_eq!(tree.children[0].name, "sub");
        assert_eq!(tree.children[0].size, 300);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn squarified_treemap_rects_are_within_bounds_and_non_overlapping() {
        let node = DiskNode {
            name: "root".into(),
            path: PathBuf::from("root"),
            size: 1000,
            file_count: 6,
            is_dir: true,
            children: vec![600, 200, 100, 50, 30, 20]
                .into_iter()
                .enumerate()
                .map(|(i, sz)| DiskNode {
                    name: format!("item_{i}.rs"),
                    path: PathBuf::from(format!("root/item_{i}.rs")),
                    size: sz,
                    file_count: 1,
                    is_dir: false,
                    children: Vec::new(),
                })
                .collect(),
        };

        let width = 800.0;
        let height = 500.0;
        let rects = compute_squarified_treemap(&node, width, height);
        assert_eq!(rects.len(), 6);

        let eps = 0.05;
        let mut total_rect_area = 0.0_f64;
        for (i, r) in rects.iter().enumerate() {
            assert!(r.x >= -eps && r.y >= -eps);
            assert!(r.w > 0.0 && r.h > 0.0);
            assert!(r.x + r.w <= width + eps, "rect {i} exceeds width: {:?}", r);
            assert!(r.y + r.h <= height + eps, "rect {i} exceeds height: {:?}", r);
            total_rect_area += (r.w as f64) * (r.h as f64);

            for (j, other) in rects.iter().enumerate() {
                if i >= j {
                    continue;
                }
                let overlap_x = r.x < other.x + other.w - eps && other.x < r.x + r.w - eps;
                let overlap_y = r.y < other.y + other.h - eps && other.y < r.y + r.h - eps;
                assert!(
                    !(overlap_x && overlap_y),
                    "rects {i} and {j} overlap: {r:?} vs {other:?}"
                );
            }
        }

        let expected_area = (width * height) as f64;
        assert!((total_rect_area - expected_area).abs() < 5.0);
    }
}
