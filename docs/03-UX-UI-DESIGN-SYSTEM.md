# VeloFM — UX & UI Design System

## 1. Theme Color Palettes (Exact Hex Tokens)

All 5 themes share semantic token slots in `src/ui/theme.rs` (`ThemePalette`), mapped cleanly to `egui::Visuals` and custom widgets.

### Theme 1: Obsidian Dark (`ThemeKind::ObsidianDark`, `--theme dark`)
| Token | Hex | Usage |
|---|---|---|
| `bg_primary` | `#0F1117` | Main file pane canvas |
| `bg_secondary` | `#161922` | Sidebar, toolbar, status bar |
| `bg_elevated` | `#1E222E` | Modals, command palette, cards |
| `bg_hover` | `#252A38` | Row/button hover state |
| `bg_selected` | `#233859` | Selected file row & active tab |
| `border` | `#2C3242` | Hairline dividers & pane borders |
| `text_primary` | `#E6EAF2` | Filenames, headings |
| `text_secondary` | `#9AA4B8` | Metadata columns (size, date) |
| `text_muted` | `#636D83` | Disabled hints, placeholders |
| `accent` | `#4C8DFF` | Primary CTA, active pane ring |
| `accent_hover` | `#6BA1FF` | Hovered accent button |
| `success` | `#3FB950` | Clean git, transfer complete |
| `warning` | `#D29922` | Git modified, size warning |
| `error` | `#F85149` | Errors, delete danger, conflict |
| `info` | `#58A6FF` | Info badges, archive icons |

### Theme 2: Fluent Light (`ThemeKind::FluentLight`, `--theme light`)
| Token | Hex | Usage |
|---|---|---|
| `bg_primary` | `#FFFFFF` | Main file pane canvas |
| `bg_secondary` | `#F3F4F6` | Sidebar, toolbar, status bar |
| `bg_elevated` | `#FAFAFB` | Modals, popovers |
| `bg_hover` | `#E9ECF2` | Row/button hover |
| `bg_selected` | `#D6E6FF` | Selected row |
| `border` | `#D8DCE3` | Hairline dividers |
| `text_primary` | `#181B22` | Filenames, headings |
| `text_secondary` | `#525C6E` | Metadata columns |
| `text_muted` | `#8A94A6` | Hints, disabled |
| `accent` | `#0067C0` | Windows Fluent Blue |
| `accent_hover` | `#1975C5` | Hovered accent |
| `success` | `#107C10` | Success |
| `warning` | `#B86E00` | Warning |
| `error` | `#C42B1C` | Error |
| `info` | `#0078D4` | Info |

### Theme 3: Catppuccin Mocha (`ThemeKind::CatppuccinMocha`, `--theme mocha`)
| Token | Hex | Usage |
|---|---|---|
| `bg_primary` | `#1E1E2E` | Base |
| `bg_secondary` | `#181825` | Mantle |
| `bg_elevated` | `#313244` | Surface0 |
| `bg_hover` | `#45475A` | Surface1 |
| `bg_selected` | `#3B4261` | Selected tint |
| `border` | `#45475A` | Surface1 |
| `text_primary` | `#CDD6F4` | Text |
| `text_secondary` | `#A6ADC8` | Subtext0 |
| `text_muted` | `#6C7086` | Overlay0 |
| `accent` | `#CBA6F7` | Mauve |
| `accent_hover` | `#B4BEFE` | Lavender |
| `success` | `#A6E3A1` | Green |
| `warning` | `#F9E2AF` | Yellow |
| `error` | `#F38BA8` | Red |
| `info` | `#89B4FA` | Blue |

### Theme 4: Nord (`ThemeKind::Nord`, `--theme nord`)
| Token | Hex | Usage |
|---|---|---|
| `bg_primary` | `#2E3440` | Polar Night 0 |
| `bg_secondary` | `#272C36` | Darker Polar Night |
| `bg_elevated` | `#3B4252` | Polar Night 1 |
| `bg_hover` | `#434C5E` | Polar Night 2 |
| `bg_selected` | `#4C566A` | Polar Night 3 |
| `border` | `#434C5E` | Divider |
| `text_primary` | `#ECEFF4` | Snow Storm 2 |
| `text_secondary` | `#D8DEE9` | Snow Storm 0 |
| `text_muted` | `#8892A4` | Muted slate |
| `accent` | `#88C0D0` | Frost Cyan |
| `accent_hover` | `#8FBCBB` | Frost Teal |
| `success` | `#A3BE8C` | Aurora Green |
| `warning` | `#EBCB8B` | Aurora Yellow |
| `error` | `#BF616A` | Aurora Red |
| `info` | `#81A1C1` | Frost Blue |

### Theme 5: High Contrast (`ThemeKind::HighContrast`, `--theme hc`)
| Token | Hex | Usage |
|---|---|---|
| `bg_primary` | `#000000` | Pure Black |
| `bg_secondary` | `#0A0A0A` | Near Black |
| `bg_elevated` | `#121212` | Elevated Black |
| `bg_hover` | `#1F1F1F` | High-contrast hover |
| `bg_selected` | `#003B73` | Strong Blue selection |
| `border` | `#FFFFFF` | Crisp 1px white borders |
| `text_primary` | `#FFFFFF` | Pure White |
| `text_secondary` | `#E0E0E0` | Light Gray |
| `text_muted` | `#A8A8A8` | Gray |
| `accent` | `#FFFF00` | High-visibility Yellow |
| `accent_hover` | `#FFE033` | Bright Yellow |
| `success` | `#00FF7F` | Spring Green |
| `warning` | `#FFD700` | Gold |
| `error` | `#FF4D4D` | Vivid Red |
| `info` | `#1AEBFF` | Vivid Cyan |

### Shared Tag & Git Status Colors
- **Tag Colors**: Red `#F85149`, Orange `#FB8F44`, Yellow `#E3B341`, Green `#3FB950`, Blue `#58A6FF`, Purple `#BC8CFF`, Gray `#8B949E`.
- **Git Badges**: Modified `#D29922`, Added `#3FB950`, Untracked `#58A6FF`, Deleted `#F85149`, Conflicted `#FF4D4D`, Renamed `#BC8CFF`.

---

## 2. Typography & Windows Font Loading

At startup (`src/app.rs`), `configure_fonts(ctx)` loads system TrueType fonts into `egui::FontDefinitions`:
1. `segoeui` from `C:\Windows\Fonts\segoeui.ttf` -> first fallback in `FontFamily::Proportional` (full Turkish `ğüşiöçĞÜŞİÖÇ` and crisp Windows UI legibility).
2. `consola` from `C:\Windows\Fonts\consola.ttf` -> first in `FontFamily::Monospace` (code preview, hex viewer, terminal drawer, hashes, path inputs).
3. `seguisym` from `C:\Windows\Fonts\seguisym.ttf` -> appended to both `Proportional` and `Monospace` (clean arrow, folder, lock, check, and symbolic glyphs without missing tofu boxes).

---

## 3. Density Scales (`UiDensity`)

| Property | `Compact` | `Default` | `Comfortable` |
|---|---|---|---|
| Table Row Height | `22.0 px` | `28.0 px` | `36.0 px` |
| Grid Tile Size | `84 x 96 px` | `104 x 116 px` | `128 x 142 px` |
| Toolbar Height | `34.0 px` | `40.0 px` | `46.0 px` |
| Base Body Font | `12.5 px` | `13.5 px` | `15.0 px` |
| Monospace Font | `12.0 px` | `13.0 px` | `14.5 px` |
| Item Spacing (X, Y) | `(4.0, 2.0)` | `(6.0, 4.0)` | `(10.0, 6.0)` |
| Panel Inner Padding | `4.0 px` | `8.0 px` | `12.0 px` |

---

## 4. Layout Wireframes

### 4.1 Main Single-Pane + Preview Layout
```
+-----------------------------------------------------------------------------------+
| [<] [>] [^] [R] | C: > Users > Gaming > Documents > GitHub > file   | [Filter...] |
| [New] [Copy] [Cut] [Paste] [Rename] [Del] | [View:Details] [Dual] [Preview] [Cmd] |
+------------+-----------------------------------------------+----------------------+
| QUICK      | [file x] [Downloads x] [+]        git: main * | PREVIEW (file.rs)    |
|  Desktop   |-----------------------------------------------|                      |
|  Downloads | Name            | Size     | Modified   | Git | 1  use eframe::egui; |
|  Documents |-----------------------------------------------| 2  pub fn main() {   |
|  Pictures  | [DIR] docs      | --       | 12-01 23:40| ?   | 3    ...             |
| DRIVES     | [DIR] src       | --       | 12-01 23:41| ?   | 4  }                 |
|  C:\ 182GB | [RS]  Cargo.toml| 1.8 KB   | 12-01 23:41| ?   |                      |
| TAGS       | [MD]  README.md | 3.2 KB   | 12-01 23:41| ?   | -------------------- |
|  * Red (2) |                                               | Size: 1.8 KB         |
|  * Blue(5) |                                               | SHA256: [Compute]    |
+------------+-----------------------------------------------+----------------------+
| 14 items (4 dirs, 10 files) | 0 selected | Free: 182.4 GB | [Transfer: Idle] [PS] |
+-----------------------------------------------------------------------------------+
```

### 4.2 Dual-Pane Commander Mode
```
+-----------------------------------------------------------------------------------+
| Toolbar & Active Pane Address Breadcrumbs                                         |
+------------+-----------------------------------+----------------------------------+
| Sidebar    | [Pane L: src x] [+]    git: main  | [Pane R: target x] [+]           |
|            |-----------------------------------|----------------------------------|
|            | Name       | Size   | Modified    | Name        | Size   | Modified  |
|            | [RS] app.rs| 12 KB  | 23:40       | [DIR] debug | --     | 23:39     |
|            | [RS] main  | 2.1 KB | 23:40       | [DIR] rel   | --     | 23:38     |
+------------+-----------------------------------+----------------------------------+
| Status Bar | Active: Left | [F5 Copy ->] [F6 Move ->] [Diff Panes]                |
+-----------------------------------------------------------------------------------+
```

### 4.3 Power Tools & Quick PowerShell Drawer
- **Treemap**: Full-pane proportional rectangles colored by category, breadcrumb header (`Root > src > ui`), bottom hover bar (`path | size | %`).
- **Batch Rename Studio**: Top rule stack (Find/Replace Regex, Template, Case) + bottom 2-column table (`Original Name -> New Name` with green/red collision indicator) + `[Apply]` / `[Undo Last Batch]`.
- **Command Palette (`Ctrl+P`)**: Centered 560px elevated floating card with instant input box and scrollable shortcut-badged command rows.
- **PowerShell Drawer**: Collapsible 180px bottom drawer with scrollback log + `PS C:\path> [input...]` + quick preset chips.

---

## 5. Complete Keyboard Shortcut Map

| Shortcut | Action | Category |
|---|---|---|
| `Ctrl+P` / `Ctrl+Shift+P` | Open Command Palette | Global |
| `Ctrl+F` | Focus inline fuzzy filter | Search |
| `Ctrl+Shift+F` | Open Parallel Deep Search & Grep | Search |
| `Space` | Toggle Quick Look modal on selected item | Preview |
| `Alt+P` | Toggle right Preview Pane | View |
| `F3` / `Ctrl+\` | Toggle Dual-Pane mode | View |
| `Tab` / `F6` | Switch active pane (Dual-Pane mode) | Navigation |
| `Ctrl+T` | Open new tab in active pane | Tabs |
| `Ctrl+W` | Close active tab | Tabs |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab | Tabs |
| `Ctrl+Shift+T` | Reopen last closed tab | Tabs |
| `Alt+Left` / `Backspace` | Navigate Back | Navigation |
| `Alt+Right` | Navigate Forward | Navigation |
| `Alt+Up` | Navigate Parent directory | Navigation |
| `Ctrl+L` / `Alt+D` | Edit raw path in address bar | Navigation |
| `F5` (single pane) / `Ctrl+R` | Refresh active pane | Navigation |
| `F5` (dual pane, items selected) | Copy selected items to opposite pane | File Ops |
| `Shift+F6` | Move selected items to opposite pane | File Ops |
| `Enter` | Open folder or launch file via ShellExecuteW | File Ops |
| `F2` | Inline rename selected item | File Ops |
| `Ctrl+M` | Open Batch Rename Studio | Tools |
| `Ctrl+C` | Copy selected paths to Windows CF_HDROP | Clipboard |
| `Ctrl+X` | Cut selected paths to Windows CF_HDROP (Move) | Clipboard |
| `Ctrl+V` | Paste from Windows CF_HDROP into active dir | Clipboard |
| `Ctrl+Shift+C` | Copy full path(s) as text | Clipboard |
| `Delete` | Move selected to Recycle Bin | File Ops |
| `Shift+Delete` | Permanently delete selected (confirmation modal) | File Ops |
| `Ctrl+Shift+N` | Create New Folder | File Ops |
| `Ctrl+Alt+N` | Create New Empty File | File Ops |
| `Ctrl+A` | Select all visible items | Selection |
| `Escape` | Clear filter / close modal / clear selection | Selection |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo last operation | History |
| `Ctrl+H` | Toggle hidden & system files | View |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Switch ViewMode: Details / Grid / Compact | View |
| `Alt+Enter` | Open Properties & Checksum Inspector | Info |
| `Ctrl+~` / ``Ctrl+` `` | Toggle Quick PowerShell Drawer | Terminal |
| `Ctrl+D` | Open Directory Diff & Sync (Dual-Pane) | Tools |
| `Ctrl+,` | Open Settings modal | Config |
| `F1` | Show Keyboard Shortcuts help modal | Help |
