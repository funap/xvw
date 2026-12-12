<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

基于 Zed 的 GPUI 构建的跨平台十六进制编辑器。

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

基于 **[GPUI](https://gpui.rs/)**（驱动 [Zed](https://zed.dev/) 的高性能 GPU UI 框架）打造。  
专为逆向工程、固件分析与二进制格式调试而设计，轻快、直观且功能强大。

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="xvw 主窗口" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **积极开发中**  
> `xvw` 目前处于积极开发阶段，功能、规格、界面、快捷键和设置可能会在不预先通知的情况下发生较大变动。  
> 非常欢迎反馈、错误报告和代码贡献！欢迎[提交 Issue](https://github.com/funap/xvw/issues) 或发起 Pull Request。

---

## ✨ 功能一览

- ⚡ **瞬时加载数 GB 大文件**  
  基于内存映射 I/O（`memmap2`），可瞬时打开 GB 级文件和磁盘镜像，几乎不占用内存且零卡顿。
- 🧬 **交互式 Kaitai Struct 结构解析**  
  运行时动态加载 `.ksy` 格式定义，通过结构化树形导航、内联色彩高亮和解析值展示，剖析复杂二进制格式（ZIP、ELF、Mach-O、PNG 等）。
- 📡 **Protocol Buffers（Protobuf）结构分析**  
  在「结构」面板中切换至 **Protobuf** 模式，即可从任意起始偏移（也支持直接采用光标位置或选区范围）解码原始 Wire 数据流。加载 `.proto` 前可在解析结果中为每个字段交互式选择类型（`int` / `sint` / `uint` / `bool` / `fixed` / `float` / `string` / `bytes` / `message` / `packed` 等）；加载 `.proto` 模式文件（支持传递 `import` 及内置 Well-Known Types）后将自动填充字段名、类型、根消息与枚举标签。
- ✂️ **自定义逻辑换行**  
  不再局限于固定的 16 字节网格，可在任意位置按 `Enter` 按数据包或记录边界换行。在行首再次按 `Enter` 可取消该换行，按 `Shift+Enter` 可清除选区内的所有自定义换行，按 `Cmd+J` / `Ctrl+J` 可将行重新合并。
- 🔍 **实时数据检查器**  
  实时将当前字节或选区同步解码为 `i8`–`i64`、`u8`–`u64`（小端 / 大端）、`f32`/`f64`、Unix 时间戳、二进制位和字符表示。
- 📊 **2D 可视化地图与熵视图**  
  支持灰度、字节类别和彩虹等配色模式，将字节值渲染为 2D 位图，直观识别代码段、压缩区段与加密载荷。
- 📦 **压缩流搜索与选区解压（Zlib / Gzip / Raw Deflate / Zstd / Base64）**  
  在「压缩流」面板中选择 **Zlib**、**Gzip** 或 **Zstd** 扫描二进制文件中嵌入的压缩流（附带 Adler-32 / CRC-32 与 ISIZE / XXH64 校验和验证），按地址、大小或预览排序，直接跳转到对应流，并在新的可编辑文档标签页中打开解压后的内容；也可以右键点击任意字节选区（或打开 **分析** 菜单），选择 **解压选区**（**Zlib**、**Gzip**、**Raw Deflate**、**Zstd** 或 **Base64**），直接提取到新的缓冲区标签页。
- ⚖️ **双栏同步二进制对比（Diff）与 HTML 报告导出**  
  并排对比两个二进制文件，支持同步滚动、差异计数和清晰的差异高亮，并可通过选项弹窗将对比结果导出为独立的 HTML5 差异报告（可在 **设置 → 差异 HTML 导出** 中保存默认选项），支持并排视图/统一视图布局、跟随应用主题或任意内置 `xvw` 主题、可开关的内联交互式 JS 功能（差异导航、布局切换、字节检查器）、SHA-256/CRC32 校验和以及打印样式表。
- 📝 **集成草稿本**  
  无需离开分析工作区，即可在查看二进制数据的同时随时记录想法、追踪发现和撰写分析笔记。
- 🌐 **40+ 种文本编码**  
  支持使用 UTF-8、UTF-16、Shift-JIS、EUC-JP、GB18030、Big5、ISO-8859 系列、Windows 代码页及传统字符集解码与搜索字符串。
- 📋 **丰富的「复制为」导出格式**  
  快速将选区导出为 C/C++ 数组、Rust 数组、JSON 数组、Base64 字符串、十六进制流、可打印文本或格式化十六进制转储。
- 🎯 **地址跳转与范围选择**  
  跳转到任意偏移（十六进制、十进制、相对偏移或百分比）或选择地址范围（例如 `0x20..0x1ff`）。
- ⌨️ **类 Vim 快捷键**  
  使用 `h`/`j`/`k`/`l` 流畅导航，结合 `Shift` 扩展选区，按 `/` 搜索十六进制模式、文本和正则表达式。

---

## 📸 功能展示

### 🧬 Kaitai Struct 与 Protocol Buffers 二进制结构分析
实时加载 Kaitai Struct（`.ksy`）定义或解码 Protocol Buffers Wire 数据流（可选加载 `.proto` 模式），直接在原始字节上检查字段、偏移、枚举标签和嵌套数据结构。

<p align="center">
  <img src="docs/images/structure.png" alt="Kaitai Struct 结构解析" width="850" style="border-radius: 6px;" />
</p>

### 📊 2D 可视化地图 / 熵分析
通过 2D 热力图与自定义调色板模式，快速识别字节特征、压缩边界与加密区块。

<p align="center">
  <img src="docs/images/visual_map.png" alt="2D 可视化地图" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ 并排二进制对比（Diff）与 HTML 导出
使用同步滚动的双栏对比验证固件补丁、检查文件变更并追踪二进制差异，或通过 GUI 弹窗 / 无头 CLI 生成可分享的独立 HTML 报告，支持可配置的上下文折叠、布局、跟随应用或自定义 `xvw` 主题、校验和以及可开关的交互控件。

<p align="center">
  <img src="docs/images/diff.png" alt="二进制对比视图" width="850" style="border-radius: 6px;" />
</p>

### 🔍 实时数据检查器与解码器
支持可配置字节序，实时将数据解码为多种数值和文本格式。

<p align="center">
  <img src="docs/images/inspector.png" alt="数据检查器" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 快速开始

### 安装

#### 预编译二进制文件（推荐）

从 [Releases](https://github.com/funap/xvw/releases) 页面下载适用于你操作系统的最新版本：

- **macOS** (`.dmg`)：
  1. 下载 `xvw-<version>-aarch64-apple-darwin.dmg`。
  2. 打开磁盘映像，将 **`xvw.app`** 拖入 **应用程序（Applications）** 文件夹。
  
> [!TIP]
> **macOS：提示「“xvw”已损坏，无法打开」**  
> 如果 macOS 门禁（Gatekeeper）弹出「已损坏」警告，这是因为开源发行版未通过 Apple 付费开发者计划进行公证，二进制文件本身完全安全且完好无损。  
> 如需允许运行 `xvw`，请打开 **终端（Terminal）** 并执行：
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *（或者在访达中按住 **Control 键点按**（右键点击）`xvw.app`，选择 **打开**，并在确认对话框中点击 **打开**。）*

- **Linux** (`.deb` / `.rpm`)：
  - **Debian / Ubuntu**：`sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**：`sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`)：
  - 下载并解压 `xvw-<version>-x86_64-pc-windows-msvc.zip`，然后运行 `xvw.exe`。

#### 从源码构建

##### 前置要求

- **Rust**（2024 edition / 最新稳定版）  
  通过 [rustup.rs](https://rustup.rs/) 安装：
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### 构建与运行

```bash
# 克隆仓库
git clone https://github.com/funap/xvw.git
cd xvw

# 构建并运行
cargo run --release
```

### 命令行用法

`xvw` 提供强大的 CLI 接口，可直达目标分析流程，或以无头模式导出 HTML 差异报告：

```bash
# 打开指定的二进制文件
xvw path/to/binary_file.bin

# 打开项目文件夹 / 工作区
xvw --folder path/to/folder

# 打开文件并自动应用 Kaitai Struct 格式定义
xvw firmware.bin --ksy specs/firmware.ksy

# 并排对比两个二进制文件
xvw --diff original.bin patched.bin

# 以无头模式导出独立 HTML 差异报告（继承设置中的默认值）
xvw --diff original.bin patched.bin --export-html diff-report.html

# 导出使用统一布局、Tokyo Night 主题且不含内嵌 JavaScript 的纯静态 HTML 报告
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# 打开文件并直接显示指定的侧边栏面板
# （可选值：files, strings, compression（或 zlib/gzip/zstd）, structure, inspector, map, checksum, bookmarks）
xvw binary.bin --panel map

# 查看完整的 CLI 选项和无头 Diff HTML 导出参数
xvw --help
```

常用无头 Diff HTML 导出参数（未指定时默认采用 **设置 → 差异 HTML 导出** 中的配置）：
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`：不启动 GUI，直接生成 HTML 报告
- `--diff-scope context|all`、`--diff-context <N>`、`--diff-max-rows <N>`（`0` 表示不限制）
- `--diff-layout side-by-side|unified`、`--diff-theme follow-app|<THEME_NAME>`（任意内置 `xvw` 主题名，例如 `"Tokyo Night"`、`"Catppuccin Mocha"`，或 `light`/`dark`）
- `--diff-interactive` / `--diff-no-interactive`、`--diff-navigation` / `--diff-no-navigation`、`--diff-view-toggles` / `--diff-no-view-toggles`（布局切换）、`--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`、`--diff-text` / `--diff-no-text`、`--diff-full-paths` / `--diff-no-full-paths`、`--diff-inherit-display` / `--diff-standard-hex`、`--diff-encoding <NAME>`、`--diff-bytes-per-row <N>`、`--diff-open` / `--diff-no-open`

---

## ⌨️ 快捷键速查表

### 导航与编辑

| 操作 | macOS | Linux / Windows |
|---|---|---|
| **移动光标** | `h` / `j` / `k` / `l` 或方向键 | `h` / `j` / `k` / `l` 或方向键 |
| **扩展选区** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **跳转到文件开头** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **跳转到文件末尾** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **跳转到地址 / 范围** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **插入 / 取消自定义换行** | `Enter` | `Enter` |
| **重置选区内的自定义换行** | `Shift + Enter` | `Shift + Enter` |
| **合并行** | `Cmd + J` | `Ctrl + J` |
| **重置所有自定义换行** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **切换插入 / 覆盖模式** | `Option + Cmd + I` / `Insert` | `Insert` |

### 搜索与工作区

| 操作 | macOS | Linux / Windows |
|---|---|---|
| **行内搜索** | `/` 或 `Cmd + F` | `/` 或 `Ctrl + F` |
| **搜索面板（全局扫描）** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **下一个 / 上一个匹配项** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **打开文件对话框** | `Cmd + O` | `Ctrl + O` |
| **打开文件夹** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **保存 / 另存为** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **切换左侧边栏** | `Cmd + B` | `Ctrl + B` |
| **拆分编辑器（向右 / 向下）** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **切换标签页** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **加载 Kaitai Struct（`.ksy`）** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **切换内联结构视图** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **复制为 Hex 转储** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **设置** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 支持的文本编码

内置支持 40+ 种文本编码，可用于解码和搜索二进制数据：

- **Unicode 与 ASCII**：UTF-8、UTF-16 LE、UTF-16 BE、ASCII
- **日语**：Shift-JIS (CP932 / Windows-31J)、EUC-JP、ISO-2022-JP
- **中文与韩语**：GBK、GB18030、Big5、EUC-KR
- **ISO-8859 系列**：ISO-8859-1 至 ISO-8859-16（Latin 1–10、西里尔字母、阿拉伯字母、希腊字母、希伯来字母、凯尔特字母等）
- **Windows 代码页**：Windows-1250 至 Windows-1258
- **传统与 Mac 编码**：KOI8-R、KOI8-U、Mac OS Roman、IBM866

---

## 🤝 参与贡献

欢迎各种形式的贡献、问题反馈和功能建议！

- 🐛 **发现 Bug 或有改进建议？** 请在 GitHub 上[提交 Issue](https://github.com/funap/xvw/issues)。
- 💡 **想要贡献代码？** 随时欢迎 Pull Request！在进行大型架构变更之前，请先查阅现有 Issue 或发起讨论。

---

## 📄 许可证

本项目基于 [MIT License](LICENSE) 开源。

- 主题来自 [gpui-kit](https://github.com/longbridge/gpui-kit)。
- 图标来自 [Lucide](https://lucide.dev)。
