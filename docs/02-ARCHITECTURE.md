# VeloFM — System Architecture

## 1. High-Level Architecture

VeloFM uses a **strictly decoupled UI + Background Actor/Worker** architecture over `crossbeam_channel`. The UI thread (`eframe::App`) owns pure presentation state, immediate-mode rendering, and input dispatch, while **all filesystem I/O, hashing, compression, directory watching, shell invocation, and search run off the UI thread**.

```
+-----------------------------------------------------------------------+
|                         UI Thread (eframe / egui)                     |
|  VeloApp -> Toolbar / Sidebar / Pane(s) / Preview / Modals / Drawer   |
|     |                                                        ^        |
|     | send(WorkerRequest)            try_iter(WorkerEvent)   |        |
|     v                                + ctx.request_repaint() |        |
+-----------------------------------------------------------------------+
      |                                                        |
      v                                                        |
+-----------------------------------------------------------------------+
|                     Worker Coordinator (fs_core + tools)              |
|  +-----------------+  +-------------------+  +---------------------+  |
|  | FS & Git Actor  |  | Transfer Queue    |  | Rayon Compute Pool  |  |
|  | - read_dir      |  | - copy/move/trash |  | - Deep Search/Grep  |  |
|  | - notify watch  |  | - conflict pause  |  | - Disk Treemap      |  |
|  | - git status    |  | - zip extract/pack|  | - BLAKE3 Duplicates |  |
|  | - preview load  |  | - speed/ETA ticks |  | - Dir Diff & Hashes |  |
|  +-----------------+  +-------------------+  +---------------------+  |
+-----------------------------------------------------------------------+
                                |
                                v
+-----------------------------------------------------------------------+
|                    Platform Abstraction (src/platform)                |
|  windows-sys 0.61: CF_HDROP, DropEffect, ShellExecuteW, DWM Dark,     |
|  Known Folders, Drive Enumeration, Recycle Bin (trash + Win32)        |
+-----------------------------------------------------------------------+
```

---

## 2. Module Boundaries

| Module | Path | Responsibility | Allowed Dependencies |
|---|---|---|---|
| `model` | `src/model/` | Pure data structs, enums, config persistence, TR/EN i18n, `WorkerRequest`/`WorkerEvent` protocol | `serde`, `chrono`, `bitflags`, `dirs`, `toml` |
| `platform` | `src/platform/` | Windows FFI (`windows-sys`), clipboard `CF_HDROP`, shell launch, DWM dark mode, drives, known folders, Recycle Bin | `model`, `windows-sys`, `trash`, `sysinfo` |
| `fs_core` | `src/fs_core/` | Directory scanning, `notify` watcher, transfer queue + conflict resolution, undo/redo execution, async git status | `model`, `platform`, `notify`, `crossbeam-channel`, `rayon` |
| `tools` | `src/tools/` | Parallel search & grep, preview + `syntect` + `image`, squarified treemap, batch rename, BLAKE3 duplicates, ZIP manager, dir diff | `model`, `platform`, `rayon`, `ignore`, `walkdir`, `nucleo-matcher`, `syntect`, `image`, `zip`, `blake3`, `sha2`, `crc32fast`, `regex` |
| `ui` | `src/ui/` | Themes, icons, toolbar, sidebar, pane, virtualized file views, status bar, preview panel, command palette, power panels, modals, terminal drawer | `model`, `egui`, `egui_extras`, `nucleo-matcher` |
| `app` | `src/app.rs` | `VeloApp` state machine, event loop draining `WorkerEvent`, spawning worker threads, keyboard shortcut router, `--screenshot` QA harness | All internal modules + `eframe` |

**Dependency Rule**: `ui` NEVER performs blocking `std::fs` calls or calls `windows-sys` directly; all side effects flow through `WorkerRequest` or small safe `platform` queries cached at startup/navigation.

---

## 3. Multi-Threaded Actor & Repaint Protocol

### Zero-Idle-CPU Guarantee
- `VeloApp::update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame)` **MUST NEVER** call `ctx.request_repaint()` unconditionally.
- When `VeloApp` starts, it clones `ctx: egui::Context` into the worker coordinator.
- Every worker helper emits events through a helper:
  ```rust
  fn emit(tx: &Sender<WorkerEvent>, ctx: &egui::Context, ev: WorkerEvent) {
      let _ = tx.send(ev);
      ctx.request_repaint();
  }
  ```
- During `update()`, `VeloApp` drains `self.event_rx.try_iter()` completely before rendering widgets.
- For screenshot QA mode (`--screenshot <path>`), `VeloApp` uses `ctx.request_repaint_after(Duration::from_millis(16))` ONLY while counting down the ~12 settle frames prior to `ViewportCommand::Screenshot`.

### Channel & Cancellation Design
- **UI -> Worker**: `crossbeam_channel::unbounded::<WorkerRequest>()`
- **Worker -> UI**: `crossbeam_channel::unbounded::<WorkerEvent>()`
- **Long-running job cancellation**: Each pane scan, search, treemap, duplicate scan, or dir diff carries a monotonic `u64` request ID (`job_id` / `pane_id`) and shares an `Arc<AtomicBool>` cancel flag inside the worker coordinator. Starting a new scan for `pane_id` or issuing `WorkerRequest::CancelJob(job_id)` flips the previous flag so stale results are dropped before touching UI state.
- **Transfer Conflict Synchronization**: When a transfer encounters an existing destination without an "apply to all" policy, the transfer worker creates a `crossbeam_channel::bounded::<ConflictAction>(1)` paired with a `conflict_id: u64`, stores the sender in a `Mutex<HashMap<u64, Sender<ConflictAction>>>`, emits `WorkerEvent::TransferConflict(...)`, and blocks only that transfer thread until the UI sends `WorkerRequest::ResolveConflict { conflict_id, action }`.

---

## 4. Win32 FFI Design (`src/platform/windows_api.rs`)

All unsafe FFI calls are isolated inside `src/platform/windows_api.rs` with safe Rust wrappers, UTF-16 (`encode_utf16` + null terminator) conversion helpers, and explicit RAII guards for Win32 handles (`OpenClipboard` / `CloseClipboard`, `GlobalLock` / `GlobalUnlock`).

1. **Native File Clipboard (`CF_HDROP` + `Preferred DropEffect`)**:
   - **Write**: Allocate `GMEM_MOVEABLE | GMEM_ZEROINIT` global memory containing a `DROPFILES` struct (`pFiles = size_of::<DROPFILES>()`, `fWide = 1`) followed by double-null-terminated UTF-16 paths. Register `"Preferred DropEffect"` via `RegisterClipboardFormatW` and store a 4-byte `DWORD` (`1` = `DROPEFFECT_COPY`, `2` = `DROPEFFECT_MOVE`).
   - **Read**: Open clipboard, check `IsClipboardFormatAvailable(CF_HDROP)`, lock `HDROP`, query `DragQueryFileW(hdrop, 0xFFFFFFFF, ...)` for count and each path, and read `"Preferred DropEffect"` to detect Cut vs. Copy.
2. **Shell Execution (`ShellExecuteW`)**:
   - Verbs: `"open"`, `"runas"`, `"properties"`, `"openas"`. Uses `SW_SHOWNORMAL`.
3. **DWM Dark Titlebar**:
   - On window creation / theme switch, acquire HWND via `winit` / `eframe` raw window handle or `GetActiveWindow` fallback and invoke `DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMUTABLE_DARK_MODE */, &use_dark, 4)`.
4. **Known Folders & Drives**:
   - `SHGetKnownFolderPath` (`Desktop`, `Downloads`, `Documents`, `Pictures`, `Music`, `Videos`) with `CoTaskMemFree`.
   - `GetLogicalDrives` + `GetDriveTypeW` + `GetVolumeInformationW` + `GetDiskFreeSpaceExW` (or `sysinfo::Disks` augmented with Win32 volume labels) for `Vec<DriveInfo>`.
5. **Recycle Bin**:
   - Delete to Recycle Bin via `trash::delete_all(&paths)` (uses `IFileOperation` on Windows).
   - Empty Recycle Bin via `SHEmptyRecycleBinW`.

---

## 5. Security & Path Safety Rules

### 5.1 Zip-Slip & Path Traversal Prevention
Every archive extraction (`src/tools/archive.rs`) MUST enforce:
1. Obtain `entry.enclosed_name()`; reject any entry returning `None` (rejects `..`, root `/`, Windows drive letters `C:\`, null bytes).
2. Canonicalize `dest_root` (creating it if absent).
3. Join `dest_root.join(enclosed)` and normalize parent components; verify `target.starts_with(&canonical_dest_root)` before opening any output file.
4. Reject symlinks inside untrusted archives or avoid creating arbitrary symlinks on extract.

### 5.2 Batch Rename & Directory Diff Path Safety
- Validate every generated filename against Windows illegal characters (`< > : " / \ | ? *` and ASCII `0x00..=0x1F`) and reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`) before applying any rename.
- Reject path separators (`\` or `/`) in single-file or batch-rename target names unless explicitly supported within the same folder boundary.
- Check for intra-batch target collisions and existing filesystem collisions prior to executing renames.

### 5.3 Symlink / Junction Loop Protection
- Directory traversals (`ignore`, `walkdir`) set `follow_links(false)` by default so Windows NTFS junctions (`AppData\Local\Application Data`, `Documents and Settings`) cannot cause infinite recursion.
