# Caudex（活页）

<div align="center">

**OneNote → SpeedyNote**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Platforms macOS, Linux, and Windows](https://img.shields.io/badge/Platform-macOS%20%7C%20Linux%20%7C%20Windows-2ea44f)
[![Rust 1.88 and newer](https://img.shields.io/badge/Rust-1.88%2B-F46623?logo=rust&logoColor=white)](Cargo.toml)

[中文](#中文) · [English](#english)

</div>

## 中文

Caudex 是一款用 Rust 编写的笔记格式转换工具。目前支持把 OneNote 笔记迁移到 SpeedyNote，保留可以继续编辑的笔迹和文字。转换在本机完成。

### 功能

- **原生矢量笔迹**。保留基础笔宽、可读取的压感和颜色，导入后可用 SpeedyNote 的工具继续编辑和擦除。
- **可编辑文本、图片和附件导入**。将文字迁移为文本框，保留常见的加粗、高亮和段落样式。支持常见位图，附件可随笔记保存。
- **单个分区或整批迁移**。读取 `.one`、`.onetoc2` 和 `.onepkg`，也支持处理包含多个分区的目录。分页导出会保留分区内的页序。
- **分页、无限画布和深色网格**。生成 SpeedyNote 原生 `.snb` 或便于分享的 `.snbx`。可选用可编辑的深色网格纸。
- **转换检查与报告**。可预览对象统计，并用 JSON 报告查看排版近似和未迁移的内容。

### 快速开始

需要 Rust 1.88 或更高版本。在项目根目录运行下面的命令，然后在 SpeedyNote 中导入生成的 `notes.snbx`。

```sh
cargo run --release --locked -- convert notes.one -o notes.snbx
```

[使用教程](docs/tutorial.md) · [格式兼容性与验证](docs/compatibility.md) · [依赖许可证](docs/dependency-licenses.md)

Caudex 采用 [MIT 许可证](LICENSE) 开源。

## English

Caudex is a note-format converter written in Rust. It currently moves OneNote notebooks into SpeedyNote while keeping handwriting and text editable. Conversion runs locally on your device.

### Features

- **Native vector ink.** Preserve base stroke width, available pressure samples, and color. Edit or erase imported strokes with SpeedyNote’s own tools.
- **Editable text, bitmap images, and attachments.** Import text as text boxes and retain common formatting such as bold, highlighting, and paragraph styles. Common bitmap formats and bundled attachments are supported.
- **Single-section and batch conversion.** Read `.one`, `.onetoc2`, and `.onepkg` files or a directory of sections. Paged exports preserve the page order within each section.
- **Paged notebooks, edgeless canvas, and dark grid paper.** Write native `.snb` bundles or shareable `.snbx` archives. Dark grid paper remains editable in SpeedyNote.
- **Inspection and reporting.** Preview object counts and use JSON reports to review layout approximations and unsupported content.

### Quick Start

Requires Rust 1.88 or later. Run this command from the project root, then import the resulting `notes.snbx` in SpeedyNote.

```sh
cargo run --release --locked -- convert notes.one -o notes.snbx
```

[User Tutorial](docs/tutorial-en.md) · [Format compatibility and validation](docs/compatibility.md) · [Dependency licenses](docs/dependency-licenses.md)

Caudex is licensed under the [MIT License](LICENSE).
