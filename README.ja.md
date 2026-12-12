<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

Zed の GPUI で構築された、クロスプラットフォーム対応のバイナリエディタ。

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

**[GPUI](https://gpui.rs/)**（[Zed](https://zed.dev/) を支える高性能GPU UIフレームワーク）を採用。  
リバースエンジニアリング、ファームウェア解析、バイナリフォーマットのデバッグに向けた、軽快かつ直感的で多機能な設計。

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="xvw メインウィンドウ" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **開発中のお知らせ**  
> `xvw` は現在開発中のため、機能・仕様・UI・キーバインド・設定などが予告なく大きく変更される場合があります。  
> フィードバック、バグ報告、コントリビューションを歓迎しています。[Issue の作成](https://github.com/funap/xvw/issues) や Pull Request の送信はお気軽にどうぞ。

---

## ✨ 主な機能

- ⚡ **数GBクラスの大容量ファイルを瞬時にロード**  
  メモリマップドI/O（`memmap2`）により、ギガバイト単位のファイルやディスクダンプでも極小のメモリ消費とゼロ遅延で瞬時にロード可能。
- 🧬 **インタラクティブなKaitai Struct構造解析**  
  `.ksy` フォーマット定義の動的読み込みにより、複雑なバイナリ形式（ZIP、ELF、Mach-O、PNGなど）を構造化ツリーナビゲーション、インラインカラーハイライト、解析値表示で分析可能。
- 📡 **Protocol Buffers（Protobuf）構造解析**  
  Structureパネルの **Protobuf** モードで、任意の開始オフセット（カーソル位置や選択範囲の取り込みにも対応）からWireフォーマットを解析可能。`.proto` 読み込み前は各フィールドの型（`int` / `sint` / `uint` / `bool` / `fixed` / `float` / `string` / `bytes` / `message` / `packed` 等）を解析結果から選択してデコードでき、`.proto` スキーマ（`import` および組み込みWell-Known Types対応）を読み込むとフィールド名・型・ルートメッセージ切替・Enumの文字列ラベルを自動反映。
- ✂️ **カスタム論理改行**  
  固定された16バイトグリッドに縛られず、任意の場所で `Enter` によるパケットやレコード境界での改行に対応。行頭で再度 `Enter` を押すと改行を元に戻し、`Shift+Enter` で選択範囲内のカスタム改行を一括で解除可能（`Cmd+J` / `Ctrl+J` での行結合も可能）。
- 🔍 **リアルタイムデータインスペクタ**  
  選択したバイトや範囲を、`i8`〜`i64`、`u8`〜`u64`（リトル／ビッグエンディアン）、`f32`/`f64`、Unixタイムスタンプ、2進数ビット列、文字列表現などにリアルタイムで同時デコード表示。
- 📊 **2Dビジュアルマップ＆エントロピー表示**  
  バイト値をグレースケール、バイトカテゴリ、レインボーなどのカラーモードで2Dビットマップ可視化。コード領域、圧縮領域、暗号化ペイロードなどを視覚的に識別可能。
- 📦 **圧縮ストリーム検索＆選択範囲展開（Zlib / Gzip / Raw Deflate / Zstd / Base64）**  
  Compressionパネルでアルゴリズム（**Zlib** / **Gzip** / **Zstd**）を指定してバイナリ内の埋め込み圧縮ストリーム（Adler-32 / CRC-32・ISIZE / XXH64チェックサム検証済み）をスキャンし、アドレス・サイズ・プレビューでのソート、該当領域へのジャンプ、および展開結果の新規ドキュメントタブ作成が可能。さらに、任意の選択範囲を右クリックメニュー（または **Analysis** メニュー）の **Decompress Selection** から **Zlib** / **Gzip** / **Raw Deflate** / **Zstd** / **Base64** として新しい編集可能バッファタブに直接展開可能。
- ⚖️ **2画面同期バイナリDiff（差分比較）＆ HTMLレポート出力**  
  2つのバイナリファイルを左右に並べて比較（同期スクロール、差分カウンター、差分ハイライト）できるほか、比較結果を自己完結型 HTML5 レポートとして出力可能。出力モーダルや **Settings → DIFF HTML EXPORT** のデフォルト設定から、レイアウト（Side-by-Side / Unified）、アプリ連動または任意の `xvw` 組み込みテーマ、コンテキスト折り畳み、SHA-256/CRC32 チェックサム、HTML内のインタラクティブJS機能（ナビゲーション・レイアウト切り替え・バイトインスペクタ）の有無、印刷用スタイルを柔軟に設定可能。
- 📝 **統合スクラッチパッド**  
  外部ツールを行き来することなく、バイナリ解析と並行してメモや調査ログ、アイデアを手軽に書き留められる作業用ノート環境。
- 🌐 **40種類以上の文字コードに対応**  
  UTF-8、UTF-16、Shift-JIS、EUC-JP、GB18030、Big5、ISO-8859各種、Windowsコードページ、レガシー文字セットによる文字列デコードおよび検索に対応。
- 📋 **多彩な「形式を指定してコピー」**  
  選択範囲を C/C++ 配列、Rust 配列、JSON 配列、Base64 文字列、Hex ストリーム、印刷可能テキスト、フォーマット済み Hex ダンプとして高速エクスポート。
- 🎯 **アドレスジャンプ＆範囲選択**  
  任意のアドレス・オフセット（16進数、10進数、相対指定、パーセンテージ）へのジャンプや、アドレス範囲（例: `0x20..0x1ff`）の選択に対応。
- ⌨️ **Vimライクなキーバインド**  
  `h`/`j`/`k`/`l` による直感的なカーソル移動、`Shift` キーによる選択範囲の拡張、`/` による16進パターン・テキスト・正規表現検索に対応。

---

## 📸 機能紹介

### 🧬 Kaitai Struct / Protocol Buffers によるバイナリ構造解析
Kaitai Struct（`.ksy`）フォーマット定義の動的読み込みや、Protocol Buffers の Wire 解析（任意の `.proto` スキーマ適用対応）により、生のバイト列上にマッピングされたフィールド、オフセット、Enumラベル、ネストしたデータ構造を直接検査可能。

<p align="center">
  <img src="docs/images/structure.png" alt="Kaitai Struct 構造解析" width="850" style="border-radius: 6px;" />
</p>

### 📊 2Dビジュアルマップ / エントロピー解析
2Dヒートマップとカスタムパレットモードにより、バイトパターンの特徴、圧縮領域の境界、暗号化ブロックなどを一目で特定可能。

<p align="center">
  <img src="docs/images/visual_map.png" alt="2Dビジュアルマップ" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ 2画面同期バイナリ比較（Diff）＆ HTMLエクスポート
同期スクロール付きデュアルペインDiffによるファームウェアのパッチ検証・差分追跡に加え、GUIモーダルやヘッドレスCLIから設定可能な自己完結型 HTML 差分レポートを出力可能。コンテキスト行数・レイアウト・アプリ連動または任意の `xvw` テーマ・チェックサム表示・インタラクティブJS機能の切り替えに対応。

<p align="center">
  <img src="docs/images/diff.png" alt="バイナリDiff表示" width="850" style="border-radius: 6px;" />
</p>

### 🔍 リアルタイムデータインスペクタ＆デコーダ
エンディアン切り替えに対応し、複数の数値表現やテキスト形式にその場でデコードして値を検査可能。

<p align="center">
  <img src="docs/images/inspector.png" alt="データインスペクタ" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 はじめ方

### インストール

#### ビルド済みバイナリ（推奨）

[Releases](https://github.com/funap/xvw/releases) ページから各OS向けの最新リリースをダウンロード:

- **macOS** (`.dmg`):
  1. `xvw-<version>-aarch64-apple-darwin.dmg` のダウンロード。
  2. ディスクイメージを開き、**`xvw.app`** を **Applications**（アプリケーション）フォルダへドラッグ＆ドロップ。
  
> [!TIP]
> **macOS: 「“xvw”は壊れているため開けません」と警告される場合**  
> macOS Gatekeeperによる起動ブロック。オープンソース版のためApple開発者プログラムによる公証（Notarization）未取得によるものであり、バイナリ自体は安全かつ正常。  
> 実行許可の手順（ターミナルでのコマンド実行）:  
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(または Finder 上で `xvw.app` を **Controlキーを押しながらクリック**（右クリック）→「**開く**」を選択し、確認ダイアログで「**開く**」を実行)*

- **Linux** (`.deb` / `.rpm`):
  - **Debian / Ubuntu**: `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**: `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`):
  - `xvw-<version>-x86_64-pc-windows-msvc.zip` を解凍し、`xvw.exe` を実行。

#### ソースコードからのビルド

##### 前提条件

- **Rust**（2024 edition / 最新の安定版）  
  [rustup.rs](https://rustup.rs/) 経由でのインストール:
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### ビルドおよび実行

```bash
# リポジトリのクローン
git clone https://github.com/funap/xvw.git
cd xvw

# ビルドおよび実行
cargo run --release
```

### コマンドラインでの使用方法

目的の解析ワークフローの直接起動や、GUIを起動しないヘッドレスでのHTML差分レポート出力に対応したCLIインターフェース:

```bash
# 特定バイナリファイルのオープン
xvw path/to/binary_file.bin

# プロジェクトフォルダ / ワークスペースのオープン
xvw --folder path/to/folder

# ファイルオープンと同時にKaitai Structフォーマット定義を適用
xvw firmware.bin --ksy specs/firmware.ksy

# 2つのバイナリファイルの左右比較（Diff）
xvw --diff original.bin patched.bin

# GUIを起動せずヘッドレスで自己完結型HTML差分レポートを出力（Settingsのデフォルト値を継承）
xvw --diff original.bin patched.bin --export-html diff-report.html

# Unifiedレイアウト・Tokyo Nightテーマ・JavaScript無しの静的HTMLとして出力
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# 特定サイドバーパネルの初期表示指定
# (指定可能: files, strings, compression (zlib/gzip/zstdも可), structure, inspector, map, checksum, bookmarks)
xvw binary.bin --panel map

# 全CLIオプション・Diff HTMLエクスポート用フラグの一覧表示
xvw --help
```

主なヘッドレス Diff HTML エクスポート用フラグ（未指定項目は **Settings → DIFF HTML EXPORT** のデフォルト値を使用）:
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`: GUIを起動せずHTMLレポートを生成
- `--diff-scope context|all`、`--diff-context <N>`、`--diff-max-rows <N>`（`0` で上限解除）
- `--diff-layout side-by-side|unified`、`--diff-theme follow-app|<THEME_NAME>`（任意の `xvw` 組み込みテーマ名、例: `"Tokyo Night"`、`"Catppuccin Mocha"`、または `light`/`dark`）
- `--diff-interactive` / `--diff-no-interactive`、`--diff-navigation` / `--diff-no-navigation`、`--diff-view-toggles` / `--diff-no-view-toggles`（レイアウト切り替え）、`--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`、`--diff-text` / `--diff-no-text`、`--diff-full-paths` / `--diff-no-full-paths`、`--diff-inherit-display` / `--diff-standard-hex`、`--diff-encoding <NAME>`、`--diff-bytes-per-row <N>`、`--diff-open` / `--diff-no-open`

---

## ⌨️ 主なキーバインド

### 移動・編集

| 操作 | macOS | Linux / Windows |
|---|---|---|
| **カーソル移動** | `h` / `j` / `k` / `l` または 矢印キー | `h` / `j` / `k` / `l` または 矢印キー |
| **選択範囲の拡張** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **ファイルの先頭へ移動** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **ファイルの末尾へ移動** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **アドレス・範囲指定ジャンプ** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **カスタム改行の挿入 / 解除** | `Enter` | `Enter` |
| **選択範囲のカスタム改行を戻す** | `Shift + Enter` | `Shift + Enter` |
| **行の結合** | `Cmd + J` | `Ctrl + J` |
| **カスタム改行のリセット** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **挿入 / 上書きモード切り替え** | `Option + Cmd + I` / `Insert` | `Insert` |

### 検索・ワークスペース

| 操作 | macOS | Linux / Windows |
|---|---|---|
| **検索（インライン）** | `/` または `Cmd + F` | `/` または `Ctrl + F` |
| **検索パネル（全体スキャン）** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **次 / 前の一致箇所** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **ファイルのオープン（ダイアログ）** | `Cmd + O` | `Ctrl + O` |
| **フォルダのオープン** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **保存 / 名前を付けて保存** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **左サイドバーの表示切替** | `Cmd + B` | `Ctrl + B` |
| **エディタの分割（右 / 下）** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **タブの切り替え** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Kaitai Struct（`.ksy`）の読み込み** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **インライン構造体表示の切替** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Hexダンプとしてコピー** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **設定** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 対応文字コード

40種類以上の文字エンコーディングを標準サポート。バイナリデータのデコードおよび検索に対応:

- **Unicode & ASCII**: UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **日本語**: Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **中国語・韓国語**: GBK, GB18030, Big5, EUC-KR
- **ISO-8859 ファミリー**: ISO-8859-1 〜 ISO-8859-16（Latin 1–10、キリル文字、アラビア文字、ギリシャ文字、ヘブライ文字、ケルト文字など）
- **Windows コードページ**: Windows-1250 〜 Windows-1258
- **レガシー & Mac**: KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 コントリビューション

Issueの報告や機能提案、Pull Requestなどのコントリビューションを歓迎:

- 🐛 **バグ報告・機能提案**: GitHubの [Issue](https://github.com/funap/xvw/issues) まで。
- 💡 **開発への貢献**: Pull Requestを随時受付。大規模なアーキテクチャ変更時は、事前のIssue確認やDiscussion開始を推奨。

---

## 📄 ライセンス

[MIT License](LICENSE) 準拠。

- テーマ: [gpui-kit](https://github.com/longbridge/gpui-kit)
- アイコン: [Lucide](https://lucide.dev)
