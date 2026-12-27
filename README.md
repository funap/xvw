<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

A cross-platform hex editor powered by Zed's GPUI.

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

Built on **[GPUI](https://gpui.rs/)** (the high-performance GPU UI framework powering [Zed](https://zed.dev/)).  
Engineered to be snappy, intuitive, and versatile for reverse engineering, firmware inspection, and binary format debugging.

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="xvw Main Window" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **Under Active Development**  
> `xvw` is under active development, and features, specifications, UI, keybindings, and settings may undergo significant changes without prior notice.  
> We actively welcome feedback, bug reports, and contributions! Feel free to [open an issue](https://github.com/funap/xvw/issues) or submit a pull request.

---

## ✨ Features at a Glance

- ⚡ **Instant Multi-GB File Loading**  
  Open gigabyte-sized files and disk images immediately with minimal memory usage and smooth, lag-free scrolling.
- 🧬 **Interactive Kaitai Struct Parsing**  
  Load `.ksy` format definitions to explore complex binary formats (ZIP, ELF, Mach-O, PNG, and more) with a structured tree view, color-coded highlights, and decoded field values.
- 📡 **Protocol Buffers (Protobuf) Structure Analysis**  
  Decode Protocol Buffers data starting from any offset or selection—even without a schema—by choosing how each field should be interpreted. Load `.proto` schema files to automatically display field names, types, nested messages, and enum labels.
- 🛡️ **YARA Rule Scanning**  
  Scan an entire file or a selected range with `.yar` / `.yara` rule files and folders to detect signatures and custom patterns. Toggle rules on or off, filter and sort results, inspect tags and metadata, and jump directly to each match in the editor.
- ✂️ **Custom Logical Line Breaks**  
  Break lines freely at natural packet or record boundaries instead of being locked to a fixed 16-byte grid, and easily join or reset custom breaks whenever needed.
- 🔍 **Real-Time Data Inspector**  
  View the selected bytes decoded in real time as integers (Little/Big Endian), floating-point numbers, Unix timestamps, binary bits, and text characters all at once.
- 📊 **2D Visual Map & Entropy View**  
  Visualize an entire file as a 2D map with grayscale, byte-category, and rainbow color modes to spot code segments, compressed sections, and encrypted data at a glance.
- 📦 **Compressed Stream Search & Selection Extraction**  
  Automatically find embedded Zlib, Gzip, and Zstd streams, jump straight to each one, and open the decompressed content in a new editable tab—or decompress any selected range (Zlib, Gzip, Raw Deflate, Zstd, or Base64) directly into a new tab.
- ⚖️ **Synchronized Side-by-Side Diff & HTML Report Export**  
  Compare two binary files side by side with synchronized scrolling, difference counters, and clear highlights, and export shareable standalone HTML reports with customizable layouts, themes, checksums, and interactive inspection controls.
- 📝 **Integrated Scratchpad**  
  Jot down thoughts, track findings, and take notes directly alongside binary data without leaving your analysis workspace.
- 🌐 **40+ Text Encodings**  
  Decode and search strings across UTF-8, UTF-16, Shift-JIS, EUC-JP, GB18030, Big5, ISO-8859 variants, Windows code pages, and legacy character sets.
- 📋 **Rich "Copy As" Exports**  
  Quickly export selections as C/C++ arrays, Rust arrays, JSON arrays, Base64 strings, Hex streams, printable text, or formatted Hex dumps.
- 🎯 **Go to Address & Range Selection**  
  Jump to any offset (hex, decimal, relative, or percentage) or select address ranges (e.g. `0x20..0x1ff`).
- ⌨️ **Vim-Inspired Keybindings**  
  Navigate effortlessly with `h`/`j`/`k`/`l`, expand selections with `Shift`, and search hex patterns, text, and regular expressions with `/`.

---

## 📸 Feature Showcase

### 🧬 Kaitai Struct & Protocol Buffers Binary Analysis
Load Kaitai Struct (`.ksy`) definitions on the fly or decode Protocol Buffers wire streams (with optional `.proto` schemas) to inspect fields, offsets, enum labels, and nested data structures directly mapped over raw bytes.

<p align="center">
  <img src="docs/images/structure.png" alt="Kaitai Struct Parsing" width="850" style="border-radius: 6px;" />
</p>

### 📊 2D Visual Map / Entropy Inspection
Spot byte patterns, compression boundaries, and encryption blocks with 2D heatmaps and custom palette modes.

<p align="center">
  <img src="docs/images/visual_map.png" alt="2D Visual Map" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ Side-by-Side Binary Comparison (Diff) & HTML Export
Verify firmware patches, inspect file mutations, and track binary deltas with synchronized dual-pane diffing, or generate shareable self-contained HTML reports (GUI modal or headless CLI) with configurable context folding, layouts, app-linked or custom `xvw` themes, checksums, and toggleable interactive controls.

<p align="center">
  <img src="docs/images/diff.png" alt="Binary Diff View" width="850" style="border-radius: 6px;" />
</p>

### 🔍 Real-Time Data Inspector & Decoders
Decode values on the fly across multiple numeric and text representations with configurable endianness.

<p align="center">
  <img src="docs/images/inspector.png" alt="Data Inspector" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 Getting Started

### Installation

#### Pre-built Binaries (Recommended)

Download the latest release for your operating system from the [Releases](https://github.com/funap/xvw/releases) page:

- **macOS** (`.dmg`):
  1. Download `xvw-<version>-aarch64-apple-darwin.dmg`.
  2. Open the disk image and drag **`xvw.app`** into your **Applications** folder.
  
> [!TIP]
> **macOS: "“xvw” is damaged and can’t be opened"**  
> If macOS Gatekeeper blocks the app with a "damaged" warning, it is because open-source releases are not notarized through Apple's paid developer program. The binary is completely safe and intact.  
> To allow `xvw` to run, open **Terminal** and run:
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(Alternatively, **Control-click** (right-click) `xvw.app` in Finder, select **Open**, and click **Open** in the confirmation dialog).*

- **Linux** (`.deb` / `.rpm`):
  - **Debian / Ubuntu**: `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**: `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`):
  - Download and extract `xvw-<version>-x86_64-pc-windows-msvc.zip` and run `xvw.exe`.

#### Build from Source

##### Prerequisites

- **Rust** (2024 edition / latest stable)  
  Install via [rustup.rs](https://rustup.rs/):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### Build and Run

```bash
# Clone the repository
git clone https://github.com/funap/xvw.git
cd xvw

# Build and run
cargo run --release
```

### Command-Line Usage

`xvw` comes with a powerful CLI interface allowing you to launch straight into your target analysis workflow or generate diff reports headlessly:

```bash
# Open a specific binary file
xvw path/to/binary_file.bin

# Open a project folder / workspace
xvw --folder path/to/folder

# Open a file and automatically apply a Kaitai Struct definition
xvw firmware.bin --ksy specs/firmware.ksy

# Compare two binary files side-by-side
xvw --diff original.bin patched.bin

# Export a self-contained HTML diff report headlessly (inherits Settings defaults)
xvw --diff original.bin patched.bin --export-html diff-report.html

# Export a pure static unified Tokyo Night HTML report without embedded JavaScript
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# Open a file directly with a specific sidebar panel
# (Options: files, strings, compression (or zlib/gzip/zstd), structure, inspector, map, checksum, bookmarks, yara)
xvw binary.bin --panel map

# Show full CLI options and headless Diff HTML export flags
xvw --help
```

Common headless Diff HTML flags (defaulting to **Settings → DIFF HTML EXPORT**):
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`: write report headlessly without launching the GUI
- `--diff-scope context|all`, `--diff-context <N>`, `--diff-max-rows <N>` (`0` = unlimited)
- `--diff-layout side-by-side|unified`, `--diff-theme follow-app|<THEME_NAME>` (any embedded `xvw` theme, e.g. `"Tokyo Night"`, `"Catppuccin Mocha"`, or `light`/`dark`)
- `--diff-interactive` / `--diff-no-interactive`, `--diff-navigation` / `--diff-no-navigation`, `--diff-view-toggles` / `--diff-no-view-toggles` (layout switcher), `--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`, `--diff-text` / `--diff-no-text`, `--diff-full-paths` / `--diff-no-full-paths`, `--diff-inherit-display` / `--diff-standard-hex`, `--diff-encoding <NAME>`, `--diff-bytes-per-row <N>`, `--diff-open` / `--diff-no-open`

---

## ⌨️ Keybindings Cheat Sheet

### Navigation & Editing

| Action | macOS | Linux / Windows |
|---|---|---|
| **Move Cursor** | `h` / `j` / `k` / `l` or Arrows | `h` / `j` / `k` / `l` or Arrows |
| **Expand Selection** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **Jump to Start of File** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **Jump to End of File** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **Go to Address / Range** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **Toggle / Insert Custom Break** | `Enter` | `Enter` |
| **Reset Breaks in Range** | `Shift + Enter` | `Shift + Enter` |
| **Join Lines** | `Cmd + J` | `Ctrl + J` |
| **Reset Custom Breaks** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **Toggle Insert / Overwrite** | `Option + Cmd + I` / `Insert` | `Insert` |

### Search & Workspace

| Action | macOS | Linux / Windows |
|---|---|---|
| **Search (Inline)** | `/` or `Cmd + F` | `/` or `Ctrl + F` |
| **Search Panel (Scan All)** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **Next / Prev Match** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **Open File Dialog** | `Cmd + O` | `Ctrl + O` |
| **Open Folder** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **Save / Save As** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **Toggle Left Sidebar** | `Cmd + B` | `Ctrl + B` |
| **Split Editor (Right / Down)** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **Switch Tabs** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Load Kaitai Struct (`.ksy`)** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **Toggle Inline Structure** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Copy as Hex Dump** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **Settings** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 Supported Text Encodings

Decode and search binary data with built-in support for 40+ text encodings:

- **Unicode & ASCII**: UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **Japanese**: Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **Chinese & Korean**: GBK, GB18030, Big5, EUC-KR
- **ISO-8859 Family**: ISO-8859-1 through ISO-8859-16 (Latin 1–10, Cyrillic, Arabic, Greek, Hebrew, Celtic, etc.)
- **Windows Code Pages**: Windows-1250 through Windows-1258
- **Legacy & Mac**: KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 Contributing

Contributions, issues, and feature requests are very welcome!

- 🐛 **Found a bug or have a suggestion?** Please [open an issue](https://github.com/funap/xvw/issues) on GitHub.
- 💡 **Want to contribute?** Pull requests are always appreciated! Please check existing issues or start a discussion before making large architectural changes.

---

## 📄 License

This project is licensed under the [MIT License](LICENSE).

- Themes from [gpui-kit](https://github.com/longbridge/gpui-kit).
- Icons from [Lucide](https://lucide.dev).


