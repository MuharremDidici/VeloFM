# VeloFM — Implementation Plan & Worker Contracts

## 1. Disjoint Phase 2 Worker Ownership Map

To guarantee **zero file conflicts** during parallel implementation, every file is exclusively owned by one Phase 2 worker:

| Worker | Owned Files | Core Responsibilities |
|---|---|---|
| **`win-shell`** | `src/platform/mod.rs`, `src/platform/windows_api.rs`, `src/fs_core/mod.rs`, `src/fs_core/scanner.rs`, `src/fs_core/watcher.rs`, `src/fs_core/operations.rs`, `src/fs_core/git_status.rs` | Win32 FFI (`CF_HDROP`, `DropEffect`, `ShellExecuteW`, DWM dark titlebar, Known Folders, Drives), async directory scanner, `notify` file watcher, smart transfer queue + conflict resolution + undo/redo execution, non-blocking git status |
| **`power-tools`** | `src/tools/mod.rs`, `src/tools/search.rs`, `src/tools/preview.rs`, `src/tools/disk_usage.rs`, `src/tools/batch_rename.rs`, `src/tools/duplicates.rs`, `src/tools/archive.rs`, `src/tools/dir_diff.rs` | Parallel search & content grep, syntax/image/hex preview loader, parallel disk usage & squarified treemap layout, batch rename regex/template/collision engine, 3-stage BLAKE3 duplicate finder, zip-slip-safe ZIP manager, dual-pane dir diff & sync |
| **`ui-core`** | `src/ui/mod.rs`, `src/ui/theme.rs`, `src/ui/icons.rs`, `src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/pane.rs`, `src/ui/file_views.rs`, `src/ui/status_bar.rs`, `src/app.rs`, `src/main.rs` | 5 theme palettes + 3 density scales, vector/badge icon system, navigation/breadcrumb/action toolbar, sidebar (known folders/drives/tags/workspaces), tab strip + pane controller, virtualized Details/Grid/Compact views, status bar, `VeloApp` event loop + font loader + `--screenshot` CLI runner |
| **`ui-modals`** | `src/ui/preview_panel.rs`, `src/ui/command_palette.rs`, `src/ui/power_panels.rs`, `src/ui/modals.rs`, `src/ui/terminal_drawer.rs` | Right preview pane & Quick Look modal, 40+ action Command Palette, interactive Treemap/Batch Rename/Deep Search/Duplicate/Dir Diff/Archive panels, Properties/Hash/Conflict/Settings/Confirm/Shortcuts modals, Quick PowerShell drawer |

**Read-Only Shared Contract (`src/model/*`)**: Phase 1 defines `src/model/{mod,entry,config,i18n,events}.rs`. Phase 2 workers treat `src/model/*` as read-only unless coordinated via `@coordinator`.

---

## 2. Exact Public API Contracts Across Module Boundaries

### 2.1 `src/platform/windows_api.rs`
- `pub fn set_dark_titlebar(hwnd: isize, dark: bool)`
- `pub fn enumerate_drives() -> Vec<DriveInfo>`
- `pub fn known_folders() -> Vec<(String, PathBuf)>`
- `pub fn clipboard_set_files(paths: &[PathBuf], is_cut: bool) -> Result<(), String>`
- `pub fn clipboard_get_files() -> Result<(Vec<PathBuf>, bool), String>`
- `pub fn shell_open(path: &Path) -> Result<(), String>`
- `pub fn shell_open_with(path: &Path) -> Result<(), String>`
- `pub fn shell_run_as_admin(path: &Path) -> Result<(), String>`
- `pub fn shell_properties(path: &Path) -> Result<(), String>`
- `pub fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String>`
- `pub fn empty_recycle_bin() -> Result<(), String>`
- `pub fn run_powershell_command(cwd: &Path, command: &str) -> Result<String, String>`

### 2.2 `src/fs_core/`
- `fs_core::spawn_worker_runtime(ctx: egui::Context) -> WorkerHandle` (`WorkerHandle { pub tx: Sender<WorkerRequest>, pub rx: Receiver<WorkerEvent> }`)
- `scanner::scan_directory(path: &Path, show_hidden: bool, cancel: &AtomicBool) -> Result<Vec<FileEntry>, String>`
- `watcher::DirectoryWatcher`: `watch(&mut self, pane_id: usize, path: &Path)`
- `operations::execute_transfer(...)`, `operations::undo_action(...)`, `operations::redo_action(...)`, `operations::compute_file_hashes(path: &Path) -> Result<FileHashes, String>`
- `git_status::inspect_git_repo(dir: &Path) -> Option<(String, HashMap<PathBuf, GitFileStatus>)>`

### 2.3 `src/tools/`
- `search::run_search(query: &SearchQuery, cancel: &AtomicBool, on_hit: impl Fn(SearchHit)) -> Result<usize, String>`
- `preview::load_preview(path: &Path, max_bytes: usize) -> PreviewData`
- `disk_usage::scan_disk_tree(root: &Path, cancel: &AtomicBool) -> Result<DiskNode, String>`
- `disk_usage::compute_squarified_treemap(node: &DiskNode, width: f32, height: f32) -> Vec<TreemapRect>`
- `batch_rename::preview_batch_rename(entries: &[FileEntry], rules: &[BatchRenameRule]) -> Vec<BatchRenamePreview>`
- `batch_rename::apply_batch_rename(previews: &[BatchRenamePreview]) -> Result<UndoAction, String>`
- `duplicates::find_duplicates(roots: &[PathBuf], min_size: u64, cancel: &AtomicBool, on_progress: impl Fn(u8, usize, usize)) -> Result<Vec<DuplicateGroup>, String>`
- `archive::list_zip_entries(archive_path: &Path) -> Result<Vec<ArchiveEntry>, String>`
- `archive::extract_zip(archive_path: &Path, dest_dir: &Path, selected: Option<&[String]>) -> Result<usize, String>`
- `archive::create_zip(sources: &[PathBuf], dest_zip: &Path) -> Result<usize, String>`
- `dir_diff::compare_directories(left: &Path, right: &Path, recursive: bool, verify_hash: bool, cancel: &AtomicBool) -> Result<Vec<DirDiffItem>, String>`

### 2.4 `src/ui/` & `src/app.rs`
- `theme::apply_theme(ctx: &egui::Context, theme: ThemeKind, density: UiDensity) -> ThemePalette`
- `icons::entry_badge(entry: &FileEntry) -> (&'static str, egui::Color32)`
- `toolbar::render_toolbar(...) -> Vec<UiAction>`
- `sidebar::render_sidebar(...) -> Vec<UiAction>`
- `pane::render_pane(...) -> Vec<UiAction>`
- `file_views::render_file_view(...) -> Vec<UiAction>`
- `status_bar::render_status_bar(...) -> Vec<UiAction>`
- `preview_panel::render_preview_panel(...)` & `preview_panel::render_quick_look_modal(...)`
- `command_palette::render_command_palette(...) -> Option<UiAction>`
- `power_panels::render_active_tool_panel(...) -> Vec<UiAction>`
- `modals::render_modals(...) -> Vec<UiAction>`
- `terminal_drawer::render_terminal_drawer(...) -> Vec<UiAction>`

---

## 3. Unit & Integration Test Matrix

| Area | Test Coverage | Crate / Target |
|---|---|---|
| `model` | Config TOML round-trip, workspace serialization, i18n key parity (every key returns non-empty TR & EN), CLI parser | `src/model/` unit tests |
| `fs_core::scanner` | Hidden file filtering, folders-first sorting, cancellation flag | `src/fs_core/scanner.rs` |
| `fs_core::operations` | Copy/Move/Rename/NewFolder/Undo/Redo on `tempdir`, conflict detection | `src/fs_core/operations.rs` |
| `tools::archive` | Zip create -> list -> extract round-trip + **zip-slip `../../evil` rejection** | `src/tools/archive.rs` |
| `tools::batch_rename` | Regex capture groups, counter template, case transforms, collision & invalid char detection | `src/tools/batch_rename.rs` |
| `tools::duplicates` | 3-stage BLAKE3 detection (same size diff content vs true duplicates vs below min_size) | `src/tools/duplicates.rs` |
| `tools::disk_usage` | Tree aggregation + squarified treemap non-overlapping bounds invariant | `src/tools/disk_usage.rs` |
| `tools::dir_diff` | LeftOnly, RightOnly, Same, NewerLeft, Different classification | `src/tools/dir_diff.rs` |
| `tools::search` | Glob filename match + content grep line number match | `src/tools/search.rs` |

---

## 4. Benchmark Targets

- `bench_scan_10k`: Scan directory with 10,000 synthetic files in `< 25 ms`.
- `bench_fuzzy_filter_50k`: Score 50,000 `FileEntry` names with `nucleo-matcher` in `< 15 ms`.
- `bench_duplicates_1k`: 3-stage BLAKE3 scan over 1,000 files in `< 50 ms`.

---

## 5. Visual & Automated QA Checklist

Run automated headless/windowed screenshot verification via CLI:
1. `velofm --dir . --theme dark --lang en --preview --screenshot qa_dark_preview.png`
2. `velofm --dir . --theme light --lang tr --dual-pane --screenshot qa_light_tr_dual.png`
3. `velofm --dir . --theme mocha --open-tool treemap --screenshot qa_mocha_treemap.png`
4. `velofm --dir . --theme nord --open-tool batch-rename --screenshot qa_nord_rename.png`
5. `velofm --dir . --theme hc --open-tool palette --screenshot qa_hc_palette.png`

Verify in every screenshot:
- Crisp Turkish glyphs (`ğüşiöçĞÜŞİÖÇ`) with zero tofu (`□`) boxes.
- Zero overlapping text or clipped controls across all 3 density modes.
- High readability and contrast across all 5 themes.
- Clean exit code `0` after screenshot capture.
