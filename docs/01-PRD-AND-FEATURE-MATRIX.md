# VeloFM — Product Requirements Document & Feature Matrix

## 1. Vision & Product Goals

**VeloFM** is a native, ultra-fast Windows File Explorer replacement written in pure Rust (`eframe` / `egui` + `windows-sys`) targeting modern Windows 11 workflows while eliminating Electron/WinUI bloat.

### Core Design Pillars
1. **Zero-Waste Performance**: 0% idle CPU (strict event-driven repainting), < 50 MB baseline RSS memory, 100,000+ virtualized rows rendered smoothly at 60+ FPS.
2. **Complete Windows 11 Explorer Parity**: Native clipboard (`CF_HDROP` + `Preferred DropEffect`), Recycle Bin, `ShellExecuteW` file associations, drive enumeration, breadcrumb address bar, multi-tab browsing, context menus, and DWM dark titlebar.
3. **Power-User Built-in Arsenal**: 17 integrated tools (Dual-Pane, Command Palette, Parallel Deep Search & Content Grep, Instant Preview/Quick Look, Squarified Disk Treemap, Batch Rename Studio, Undo/Redo Stack, ZIP Archive Manager, 3-Stage BLAKE3 Duplicate Finder, Async Git Status, Color Tags & Workspaces, Smart Transfer Queue, Directory Diff & Sync, Quick PowerShell Drawer, Hash Inspector, 5 Themes + 3 Densities, Full TR/EN Localization).
4. **Pure-Rust / MinGW-GNU Friendly**: Compiles cleanly on `x86_64-pc-windows-gnu` without MSVC `cl.exe` or C/C++ build headaches.

---

## 2. Performance Budgets & Targets

| Metric | Target | Enforcement Mechanism |
|---|---|---|
| Idle CPU usage | **0.0%** | Never call `ctx.request_repaint()` unconditionally in `update()`. Workers wake UI via `egui::Context::request_repaint()` only when emitting `WorkerEvent`. |
| Baseline RSS RAM | **< 50 MB** | Compact `FileEntry` structs, virtualized table rendering, bounded preview buffers (max 1 MB text / thumbnail resize). |
| Directory scan (10k files) | **< 25 ms** | Background FS thread with `std::fs::read_dir` + Win32 metadata batching; zero UI blocking. |
| Table scrolling (100k+ rows) | **60+ FPS** | `egui_extras::TableBuilder` / `ScrollArea::show_rows` virtualizes visible rows only. |
| Instant fuzzy filter (50k items) | **< 15 ms** | `nucleo-matcher` incremental scoring on cached `Vec<FileEntry>`. |
| Preview latency (text/image) | **< 20 ms** | Async worker read + `syntect` (`default-fancy` pure Rust) + `image` decode capped to viewport size. |
| Startup to first frame | **< 250 ms** | Lazy known-folder/drive scan after first frame; system fonts loaded once at startup. |

---

## 3. Windows 11 File Explorer Parity Matrix

| Feature Area | Windows 11 Explorer Capability | VeloFM Implementation | Status Target |
|---|---|---|---|
| Navigation | Back / Forward / Up / History | Per-tab `HistoryStack` (`Alt+Left/Right/Up`, mouse back/fwd) | P0 |
| Address Bar | Breadcrumb segments + editable path | Interactive clickable breadcrumbs; `Ctrl+L` / `Alt+D` switches to raw path input with autocomplete | P0 |
| Multi-Tab | Tab strip, reorder, duplicate, close | Unlimited tabs per pane; `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+Shift+T` reopen closed | P0 |
| Sidebar | Quick Access / Known Folders / Drives | Desktop, Downloads, Documents, Pictures, Music, Videos, User Home + Pinned + Drives with free/total bar + Tag filters | P0 |
| Views | Details, Grid/Icons, Compact List | `ViewMode::Details` (sortable resizable columns), `Grid` (scalable thumbnails/icons), `CompactList` | P0 |
| Sorting | Name, Size, Date Modified, Type, Ext | Multi-column ascending/descending with folders-first toggle | P0 |
| File Ops | Copy, Cut, Paste, Delete, Rename, New | Native Win32 `CF_HDROP` + `Preferred DropEffect` clipboard, `trash` Recycle Bin, `Shift+Del` permanent, inline `F2` rename, `Ctrl+Shift+N` folder | P0 |
| Selection | Click, Shift-range, Ctrl-toggle, `Ctrl+A` | Full range/multi-selection, rubber-band/keyboard cursor, invert selection, select by pattern | P0 |
| Properties | File size, timestamps, attributes, perms | Rich Properties modal + ReadOnly/Hidden/Archive toggles + live CRC32/SHA-256/BLAKE3 checksums | P0 |
| Shell Launch | Open, Open With, Run as Admin, Explorer | `ShellExecuteW` (`open`, `runas`, `properties`, `openas`) | P0 |
| View Options | Show hidden/system, show extensions | Instant toggles in toolbar, command palette, and settings | P0 |
| Titlebar | Native dark/light titlebar | `DwmSetWindowAttribute(DWMWA_USE_IMMUTABLE_DARK_MODE)` synced with active theme | P0 |

---

## 4. Power-User Feature Specifications (17 Modules)

### F01 — Dual-Pane Commander Mode & Multi-Tab
- Toggleable split layout (`F3` or `Ctrl+\` or `--dual-pane`) with independent left/right panes, each hosting its own tab bar, navigation history, sort state, and filter.
- Active pane indicator border; `Tab` / `F6` switches active pane focus.
- Cross-pane shortcuts: `F5` copies selected items from active pane to opposite pane; `F6` (when configured) or `Shift+F6` moves them.

### F02 — Command Palette (40+ Actions)
- Triggered via `Ctrl+P` or `Ctrl+Shift+P` (or `--open-tool palette`).
- Fuzzy-matched via `nucleo-matcher` across 40+ registered commands covering navigation, view modes, themes, densities, language switch, file operations, tools, workspaces, and settings.
- Displays command title (localized TR/EN), category badge, and exact keyboard shortcut.

### F03 — Instant Fuzzy Filter + Parallel Deep Search & Content Grep
- **Inline Filter (`Ctrl+F`)**: Zero-latency fuzzy filter over the active directory's entries using `nucleo-matcher`, without touching disk.
- **Deep Search Panel (`Ctrl+Shift+F` or `--open-tool search`)**: Parallel recursive directory walk (`ignore::WalkBuilder` + `walkdir` + `rayon`) supporting:
  - Filename glob / substring / regex patterns
  - Optional **Content Grep** (text or regex search inside non-binary files with line number & matched snippet preview)
  - Size range (`min..max`), extension filter, modified-within days, gitignore respect toggle
  - Cancellable mid-flight via `AtomicBool`.

### F04 — Zero-Latency Preview Pane & Quick Look (`Space`)
- Dockable right-hand Preview Pane (`Alt+P` / `--preview`) and floating Quick Look modal (`Space`).
- Dispatches by file type asynchronously:
  - **Source / Config / Markdown / Logs**: Syntax-highlighted with `syntect` (`default-fancy` pure Rust, no Onigmo C dependency), line numbers, encoding/line count. Capped safely at 512 KB for instant rendering.
  - **Images (`png`, `jpg`, `gif`, `webp`, `bmp`, `ico`, `tiff`)**: Decoded on worker thread via `image` crate into `ColorImage` texture with dimensions & color format metadata.
  - **ZIP Archives**: Instant table of contents (entry paths, compressed/uncompressed sizes, ratios).
  - **Binary / Unknown**: First 4 KB formatted hex + ASCII inspector.
  - **Directories**: Item count, recursive quick summary, creation/modified info.

### F05 — Disk Usage Squarified Treemap
- `--open-tool treemap` or toolbar/command palette.
- Parallel recursive scan builds a `DiskNode` tree with exact byte totals and file counts.
- Renders a **Squarified Treemap** (`TreemapRect` layout) colored by file extension category (Code, Media, Archive, Document, System/Binary, Other).
- Supports hover tooltips (path, size, % of parent), click to drill down into subdirectories, breadcrumb trail up, right-click/button to open in pane or send to Recycle Bin.

### F06 — Batch Rename Studio
- `--open-tool batch-rename` or `Ctrl+M` on selected files.
- Stackable / configurable rename rules (`BatchRenameRule`):
  - Find & Replace (plain text or Regex with capture groups)
  - Template builder (`{name}`, `{ext}`, `{counter:03}`, `{date:YYYY-MM-DD}`, `{parent}`)
  - Case transformations (lowercase, UPPERCASE, Title Case, snake_case, kebab-case)
  - Trim whitespace / prefix / suffix
- Live two-column before/after diff preview (`BatchRenamePreview`) flagging collisions, invalid Windows filename characters (`<>:"/\|?*`), or reserved names (`CON`, `PRN`, `NUL`, etc.).
- Commits as a single atomic **`UndoAction::BatchRename`** entry on the Undo stack.

### F07 — Operation Undo / Redo History
- Global bounded `Vec<UndoAction>` history (`Ctrl+Z` / `Ctrl+Y`) + History viewer popover.
- Supports reversing: single rename, batch rename, create file/folder, move (within same volume or cross-volume), copy (removes created copy), and Recycle Bin deletion (tracks restoration metadata where supported).

### F08 — Built-in ZIP Archive Manager
- Pure-Rust `zip` crate (`deflate` + `time` features only — no C bzip2/zstd).
- Browse `.zip` files as virtual folders or inside the Archive modal.
- Extract all / selected entries to target directory with progress reporting.
- Compress selected files/folders into a `.zip` archive with deflate compression.
- **Strict Security**: Every entry path validated against zip-slip (`enclosed_name()`, no `..`, no drive prefixes, canonicalized target check).

### F09 — 3-Stage BLAKE3 Duplicate Finder
- `--open-tool duplicates` or Command Palette.
- Pipeline:
  1. **Stage 1 (Size Grouping)**: Parallel scan groups files by exact `u64` byte size; unique sizes are immediately discarded.
  2. **Stage 2 (Partial Hash)**: Reads first 4 KB + last 4 KB and computes fast BLAKE3 partial hash; unique partial hashes discarded.
  3. **Stage 3 (Full BLAKE3)**: `rayon` parallel full-file streaming BLAKE3 hash for remaining candidates.
- Results grouped as `Vec<DuplicateGroup>` sorted by wasted space `(count - 1) * size`.
- Quick selection helpers: "Keep oldest", "Keep newest", "Keep shortest path", plus one-click Trash selected duplicates.

### F10 — Non-Blocking Git Status & Branch Integration
- When a pane navigates into a directory inside a Git repository (detected by walking up for `.git`), an async background worker runs lightweight Git inspection (reading `.git/HEAD` and `git status --porcelain=v1 -z` or native index inspection without blocking UI).
- Status bar & pane header display current branch name + dirty indicator.
- File list rows render crisp `GitFileStatus` badges (`M`, `A`, `?`, `D`, `R`, `!`).

### F11 — Color Tags & Saved Workspaces
- **7 Color Tags** (`Red`, `Orange`, `Yellow`, `Green`, `Blue`, `Purple`, `Gray`) persisted in `AppConfig` keyed by canonical path.
- Sidebar displays tag pills for instant one-click filtering across tagged items.
- **Saved Workspaces (`WorkspaceSnapshot`)**: Save and switch named layouts capturing single/dual pane mode, open tabs, active paths, sort order, and preview state.

### F12 — Smart Transfer Queue
- All copy/move/delete/extract operations run in a dedicated background queue (`TransferJob`), never freezing the UI.
- Displays active & queued jobs in a non-intrusive bottom progress drawer/overlay with byte progress bar, MB/s throughput, and ETA.
- Supports Pause / Resume / Cancel per job.
- **Interactive Conflict Modal**: When destination exists, worker pauses that job and emits `WorkerEvent::TransferConflict` with source vs. destination size & timestamp; user chooses `Overwrite`, `Skip`, `RenameAuto`, or `Cancel` with optional "Apply to all conflicts in this job".

### F13 — Dual-Pane Directory Diff & Sync
- Compares Left Pane active directory against Right Pane active directory (flat or recursive).
- Classifies every relative path as `DiffStatus`: `Same`, `LeftOnly`, `RightOnly`, `NewerLeft`, `NewerRight`, `Different`.
- Optional byte-exact BLAKE3 verification toggle.
- Selective one-way mirror (`Left -> Right`, `Right -> Left`) or bidirectional sync of newer files.

### F14 — Collapsible Quick PowerShell Drawer
- Toggleable bottom drawer (`Ctrl+` ` / `Ctrl+Shift+T` terminal button) synced to the active pane's current working directory.
- Command prompt input with command history (`Up`/`Down`), captured UTF-8/OEM output log, quick action chips (`git status`, `dir`, `cargo test`, `Open External wt.exe`), and clear button.

### F15 — 5 Modern Themes + 3 Density Scales + TR/EN i18n
- **5 Built-in Themes**: Obsidian Dark (`dark`), Fluent Light (`light`), Catppuccin Mocha (`mocha`), Nord (`nord`), High Contrast (`hc`).
- **3 Density Scales**: `Compact` (22px rows), `Default` (28px rows), `Comfortable` (36px rows).
- **Complete Localization**: Turkish (`tr`) and English (`en`) covering 100% of labels, tooltips, menus, modals, shortcut descriptions, and error messages, with Turkish character rendering (`ğüşiöçĞÜŞİÖÇ`) guaranteed via `segoeui.ttf`.

### F16 — File Hash & Checksum Inspector
- Integrated into Properties modal and quick command: computes `CRC32`, `SHA-256`, and `BLAKE3` on demand in a background worker (`FileHashes`), with one-click copy and paste-to-verify comparison.

### F17 — Automated CLI & Visual QA Support
- `--dir <path>`: Launch directly in specified directory.
- `--lang <tr|en>`, `--theme <dark|light|mocha|nord|hc>`, `--dual-pane`, `--preview`, `--open-tool <treemap|batch-rename|search|duplicates|palette|settings>`.
- `--screenshot <output.png>`: Waits ~12 frames for async directory scan and layout to settle, issues `ViewportCommand::Screenshot`, captures `egui::Event::Screenshot`, encodes PNG via `image`, and exits cleanly with code 0.
