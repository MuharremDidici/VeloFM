# VeloFM

**VeloFM** is an ultra-fast, native Windows File Explorer built in pure Rust (`eframe` / `egui` + `windows-sys`), designed for zero idle CPU, sub-50 MB memory footprint, virtualized 100k+ row browsing, and built-in power-user tools.

## Key Features
- **Windows 11 Parity**: Multi-tab browsing, breadcrumb address bar, native `CF_HDROP` clipboard, Recycle Bin, `ShellExecuteW` integration, DWM Dark Titlebar, known folders & drive bars.
- **Dual-Pane Commander Mode**: Side-by-side panes with independent tab strips, `F5`/`Shift+F6` copy/move, and Directory Diff & Sync.
- **Power Tools**:
  - **Command Palette** (`Ctrl+P`) with 40+ fuzzy-searchable actions
  - **Instant Fuzzy Filter** (`Ctrl+F`) & **Parallel Deep Search / Content Grep** (`Ctrl+Shift+F`)
  - **Zero-Latency Preview Pane & Quick Look** (`Space`) with pure-Rust `syntect` syntax highlighting, image decode, ZIP listing, and hex dump
  - **Disk Usage Squarified Treemap** with interactive drill-down
  - **Batch Rename Studio** (Regex, Templates, Case transforms, collision detection, atomic Undo)
  - **3-Stage BLAKE3 Duplicate Finder** (Size -> Partial Hash -> Full BLAKE3)
  - **Built-in ZIP Archive Manager** with strict zip-slip protection
  - **Non-blocking Git Status & Branch Integration**
  - **Smart Transfer Queue** with throughput/ETA and interactive conflict resolution
  - **Color Tags & Saved Workspaces**
  - **Collapsible Quick PowerShell Drawer** (`Ctrl+\``)
  - **5 Themes** (Obsidian Dark, Fluent Light, Catppuccin Mocha, Nord, High Contrast), **3 Density Scales**, and **Full TR / EN Localization**.

## Building (x86_64-pc-windows-gnu)

```bash
cargo check
cargo build --release
```

## CLI Flags & Automated Visual QA

```bash
velofm --dir C:\Projects --theme mocha --lang tr --dual-pane --preview
velofm --dir . --theme dark --open-tool treemap --screenshot qa_treemap.png
```

## Documentation
- [PRD & Feature Matrix](docs/01-PRD-AND-FEATURE-MATRIX.md)
- [System Architecture](docs/02-ARCHITECTURE.md)
- [UX/UI Design System](docs/03-UX-UI-DESIGN-SYSTEM.md)
- [Implementation Plan & Contracts](docs/04-IMPLEMENTATION-PLAN.md)
