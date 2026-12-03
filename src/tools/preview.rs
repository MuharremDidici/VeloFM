use crate::model::{PreviewContent, PreviewData, PreviewStyledLine};
use crate::tools::archive::list_zip_entries;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();
static WARM_STARTED: AtomicBool = AtomicBool::new(false);

const MAX_PREVIEW_LINES: usize = 2000;
const MAX_HEX_BYTES: usize = 4096;
const MAX_IMAGE_DIM: u32 = 1280;
const DEFAULT_MAX_BYTES: usize = 256 * 1024;
const DEFAULT_SYNTAX_THEME: &str = "base16-ocean.dark";

/// Configurable options for `load_preview_with_options`.
#[derive(Debug, Clone)]
pub struct PreviewOptions {
    pub max_bytes: usize,
    pub hex_fallback: bool,
    pub syntax_theme: String,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            hex_fallback: true,
            syntax_theme: DEFAULT_SYNTAX_THEME.to_string(),
        }
    }
}

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(ThemeSet::load_defaults)
}

/// Starts warming `syntect` syntax and theme sets on a background thread without blocking
/// startup or the UI thread. Safe to call multiple times.
pub fn warm_syntax_assets() {
    if WARM_STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    if is_syntax_assets_ready() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("velofm-syntect-warm".to_string())
        .spawn(|| {
            let _ = syntax_set();
            let _ = theme_set();
        });
}

/// Returns `true` if `syntect` syntax and theme assets are already initialized.
pub fn is_syntax_assets_ready() -> bool {
    SYNTAX_SET.get().is_some() && THEME_SET.get().is_some()
}

/// Lists built-in `syntect` theme names (initializes `THEME_SET` if not yet loaded).
pub fn available_syntax_themes() -> Vec<String> {
    let mut names: Vec<String> = theme_set().themes.keys().cloned().collect();
    names.sort();
    names
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" | "tif"
    )
}

fn is_known_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "toml"
            | "md"
            | "markdown"
            | "txt"
            | "json"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "py"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cc"
            | "go"
            | "java"
            | "cs"
            | "ps1"
            | "psm1"
            | "sh"
            | "bash"
            | "zsh"
            | "bat"
            | "cmd"
            | "ini"
            | "cfg"
            | "conf"
            | "log"
            | "csv"
            | "tsv"
            | "sql"
            | "lock"
            | "gitignore"
            | "env"
            | "svg"
    )
}

fn load_directory_summary(path: &Path) -> PreviewContent {
    let entries = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(e) => return PreviewContent::Error(e.to_string()),
    };

    let mut item_count = 0usize;
    let mut dir_count = 0usize;
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;

    for entry in entries.flatten().take(50_000) {
        item_count += 1;
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => dir_count += 1,
            Ok(_) => {
                file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    total_bytes = total_bytes.saturating_add(meta.len());
                }
            }
            Err(_) => {}
        }
    }

    PreviewContent::DirectorySummary {
        item_count,
        dir_count,
        file_count,
        total_bytes,
    }
}

fn load_image_preview(path: &Path) -> PreviewContent {
    let reader = match ImageReader::open(path) {
        Ok(r) => r,
        Err(e) => return PreviewContent::Error(format!("Failed to open image: {e}")),
    };
    let reader = match reader.with_guessed_format() {
        Ok(r) => r,
        Err(e) => return PreviewContent::Error(format!("Unknown image format: {e}")),
    };
    let mut decoder = match reader.into_decoder() {
        Ok(d) => d,
        Err(e) => return PreviewContent::Error(format!("Failed to decode image: {e}")),
    };
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = match DynamicImage::from_decoder(decoder) {
        Ok(i) => i,
        Err(e) => return PreviewContent::Error(format!("Failed to decode image: {e}")),
    };
    img.apply_orientation(orientation);
    let orig_width = img.width() as usize;
    let orig_height = img.height() as usize;

    let bounded = if img.width() > MAX_IMAGE_DIM || img.height() > MAX_IMAGE_DIM {
        img.thumbnail(MAX_IMAGE_DIM, MAX_IMAGE_DIM)
    } else {
        img
    };

    let rgba = bounded.to_rgba8();
    PreviewContent::Image {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        orig_width,
        orig_height,
        rgba: rgba.into_raw(),
    }
}

/// Trims up to 3 trailing bytes if `buf` was cut mid-UTF-8 codepoint.
fn decode_utf8_prefix(buf: &[u8], was_truncated: bool) -> Option<&str> {
    if !was_truncated {
        return std::str::from_utf8(buf).ok();
    }
    let min_len = buf.len().saturating_sub(3);
    for end in (min_len..=buf.len()).rev() {
        if let Ok(s) = std::str::from_utf8(&buf[..end]) {
            return Some(s);
        }
    }
    None
}

fn format_hex_dump(bytes: &[u8], truncated: bool) -> PreviewContent {
    let slice = &bytes[..bytes.len().min(MAX_HEX_BYTES)];
    let mut rows = Vec::with_capacity(slice.len().div_ceil(16));

    for (chunk_idx, chunk) in slice.chunks(16).enumerate() {
        let offset = chunk_idx * 16;
        let mut hex_left = String::with_capacity(24);
        let mut hex_right = String::with_capacity(24);
        let mut ascii = String::with_capacity(16);

        for i in 0..16 {
            let target = if i < 8 { &mut hex_left } else { &mut hex_right };
            if i == 1 || i == 2 || i == 3 || i == 4 || i == 5 || i == 6 || i == 7
                || i == 9 || i == 10 || i == 11 || i == 12 || i == 13 || i == 14 || i == 15
            {
                target.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                target.push_str(&format!("{b:02X}"));
                let ch = if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                };
                ascii.push(ch);
            } else {
                target.push_str("  ");
            }
        }

        rows.push(format!("{offset:08X} | {hex_left}  {hex_right} | {ascii}"));
    }

    PreviewContent::HexDump {
        rows,
        truncated: truncated || bytes.len() > MAX_HEX_BYTES,
    }
}

fn highlight_text(
    path: &Path,
    ext: &str,
    text: &str,
    truncated_bytes: bool,
    theme_name: &str,
) -> PreviewContent {
    let ss = syntax_set();
    let ts = theme_set();

    let syntax = if !ext.is_empty() {
        ss.find_syntax_by_extension(ext)
    } else {
        None
    }
    .or_else(|| {
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| ss.find_syntax_by_extension(n))
    })
    .or_else(|| ss.find_syntax_by_first_line(text))
    .unwrap_or_else(|| ss.find_syntax_plain_text());

    let theme = ts
        .themes
        .get(theme_name)
        .or_else(|| ts.themes.get(DEFAULT_SYNTAX_THEME))
        .or_else(|| ts.themes.values().next())
        .expect("syntect ships default themes");

    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut lines = Vec::with_capacity(64);
    let mut total_lines = 0usize;
    let mut line_truncated = false;

    for raw_line in LinesWithEndings::from(text) {
        total_lines += 1;
        if lines.len() >= MAX_PREVIEW_LINES {
            line_truncated = true;
            continue;
        }
        let segments = match highlighter.highlight_line(raw_line, ss) {
            Ok(ranges) => ranges
                .into_iter()
                .filter_map(|(style, part)| {
                    let clean = part.trim_end_matches(['\r', '\n']);
                    if clean.is_empty() {
                        None
                    } else {
                        Some((
                            [style.foreground.r, style.foreground.g, style.foreground.b],
                            clean.to_string(),
                        ))
                    }
                })
                .collect(),
            Err(_) => {
                let clean = raw_line.trim_end_matches(['\r', '\n']);
                if clean.is_empty() {
                    Vec::new()
                } else {
                    vec![([220, 220, 220], clean.to_string())]
                }
            }
        };
        lines.push(PreviewStyledLine { segments });
    }

    PreviewContent::SyntaxText {
        language: syntax.name.clone(),
        lines,
        total_lines,
        truncated: truncated_bytes || line_truncated,
    }
}

/// Loads syntax-highlighted text, decoded image, archive TOC, directory summary, or hex preview.
pub fn load_preview(path: &Path, max_bytes: usize) -> PreviewData {
    let opts = PreviewOptions {
        max_bytes: if max_bytes == 0 {
            DEFAULT_MAX_BYTES
        } else {
            max_bytes
        },
        ..Default::default()
    };
    load_preview_with_options(path, &opts)
}

/// Loads preview content with configurable max byte limit, hex fallback toggle, and syntax theme.
pub fn load_preview_with_options(path: &Path, options: &PreviewOptions) -> PreviewData {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            return PreviewData {
                path: path.to_path_buf(),
                file_size: 0,
                content: PreviewContent::Error(e.to_string()),
            };
        }
    };

    if meta.is_dir() {
        return PreviewData {
            path: path.to_path_buf(),
            file_size: 0,
            content: load_directory_summary(path),
        };
    }

    let file_size = meta.len();

    #[cfg(windows)]
    {
        use crate::model::FileAttributes;
        use std::os::windows::fs::MetadataExt;
        if FileAttributes::from_bits_truncate(meta.file_attributes()).is_cloud_only() {
            return PreviewData {
                path: path.to_path_buf(),
                file_size,
                content: PreviewContent::Error("__CLOUD_ONLY__".to_string()),
            };
        }
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if is_image_ext(&ext) {
        return PreviewData {
            path: path.to_path_buf(),
            file_size,
            content: load_image_preview(path),
        };
    }

    if ext == "zip" {
        let content = match list_zip_entries(path) {
            Ok(entries) => PreviewContent::ArchiveSummary { entries },
            Err(e) => PreviewContent::Error(e),
        };
        return PreviewData {
            path: path.to_path_buf(),
            file_size,
            content,
        };
    }

    let limit = if options.max_bytes == 0 {
        DEFAULT_MAX_BYTES
    } else {
        options.max_bytes
    };

    let content = {
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(e) => {
                return PreviewData {
                    path: path.to_path_buf(),
                    file_size,
                    content: PreviewContent::Error(e.to_string()),
                };
            }
        };

        let mut buf = Vec::with_capacity((file_size as usize).min(limit + 1));
        if let Err(e) = (&mut file).take((limit + 1) as u64).read_to_end(&mut buf) {
            return PreviewData {
                path: path.to_path_buf(),
                file_size,
                content: PreviewContent::Error(e.to_string()),
            };
        }

        let truncated = buf.len() > limit || file_size > limit as u64;
        if buf.len() > limit {
            buf.truncate(limit);
        }

        let sniff_len = buf.len().min(8192);
        let has_nul = buf[..sniff_len].contains(&0);

        if !has_nul {
            if let Some(text) = decode_utf8_prefix(&buf, truncated) {
                highlight_text(path, &ext, text, truncated, &options.syntax_theme)
            } else if is_known_text_ext(&ext) {
                let lossy = String::from_utf8_lossy(&buf);
                highlight_text(path, &ext, &lossy, truncated, &options.syntax_theme)
            } else if options.hex_fallback {
                format_hex_dump(&buf, file_size > MAX_HEX_BYTES as u64)
            } else {
                PreviewContent::Empty
            }
        } else if options.hex_fallback {
            format_hex_dump(&buf, file_size > MAX_HEX_BYTES as u64)
        } else {
            PreviewContent::Empty
        }
    };

    PreviewData {
        path: path.to_path_buf(),
        file_size,
        content,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_preview_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn preview_syntax_text_for_rust_and_markdown() {
        let dir = temp_dir("syntax");
        let rs_path = dir.join("sample.rs");
        fs::write(&rs_path, "fn main() {\n    let x = 42;\n}\n").unwrap();
        let rs_prev = load_preview(&rs_path, 64 * 1024);
        match rs_prev.content {
            PreviewContent::SyntaxText {
                language,
                lines,
                total_lines,
                truncated,
            } => {
                assert!(language.contains("Rust"), "got {language}");
                assert_eq!(total_lines, 3);
                assert_eq!(lines.len(), 3);
                assert!(!truncated);
                assert!(!lines[0].segments.is_empty());
            }
            other => panic!("unexpected preview: {other:?}"),
        }

        let md_path = dir.join("README.md");
        fs::write(&md_path, "# Title\n\n- item 1\n").unwrap();
        let md_prev = load_preview(&md_path, 64 * 1024);
        match md_prev.content {
            PreviewContent::SyntaxText { language, .. } => {
                assert!(language.contains("Markdown"), "got {language}");
            }
            other => panic!("unexpected preview: {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_binary_hex_dump_and_directory_summary() {
        let dir = temp_dir("hex_dir");
        let bin_path = dir.join("data.bin");
        fs::write(&bin_path, b"\x00\x01\x4D\x5AHello").unwrap();

        let bin_prev = load_preview(&bin_path, 64 * 1024);
        match bin_prev.content {
            PreviewContent::HexDump { rows, truncated } => {
                assert_eq!(rows.len(), 1);
                assert!(!truncated);
                assert!(rows[0].starts_with("00000000 | 00 01 4D 5A"));
                assert!(rows[0].ends_with("| ..MZHello"));
            }
            other => panic!("unexpected preview: {other:?}"),
        }

        let dir_prev = load_preview(&dir, 64 * 1024);
        match dir_prev.content {
            PreviewContent::DirectorySummary {
                item_count,
                file_count,
                ..
            } => {
                assert_eq!(item_count, 1);
                assert_eq!(file_count, 1);
            }
            other => panic!("unexpected preview: {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_image_decodes_rgba() {
        let dir = temp_dir("img");
        let img_path = dir.join("tiny.png");
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(4, 3, Rgba([10, 20, 30, 255]));
        img.save(&img_path).unwrap();

        let prev = load_preview(&img_path, 64 * 1024);
        match prev.content {
            PreviewContent::Image {
                width,
                height,
                orig_width,
                orig_height,
                rgba,
            } => {
                assert_eq!(width, 4);
                assert_eq!(height, 3);
                assert_eq!(orig_width, 4);
                assert_eq!(orig_height, 3);
                assert_eq!(rgba.len(), 4 * 3 * 4);
            }
            other => panic!("unexpected preview: {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
