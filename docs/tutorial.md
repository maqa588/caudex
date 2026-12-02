# Caudex 使用教程

中文 · [English](tutorial-en.md)

本教程介绍如何使用 Caudex 将 OneNote 笔记（`.one`、`.onetoc2`、`.onepkg` 或分区目录）转换为可在 SpeedyNote 中继续编辑的 `.snbx` / `.snb` 笔记本。所有转换均在本地离线完成。

---

## 1. 环境准备

- **Rust 工具链**：需要 **Rust 1.88** 或更高版本。
- 如需查看当前工具链版本，可运行：

```sh
rustc --version
```

### 方式一：直接通过 Cargo 运行

在项目根目录（包含 `Cargo.toml` 的目录）下可以直接使用 `cargo run`：

```sh
cargo run --release --locked -- --help
```

### 方式二：编译为独立可执行文件（推荐日常使用）

```sh
cargo build --release --locked
```

编译完成后，可执行文件位于：

- macOS / Linux：`target/release/caudex`
- Windows：`target\release\caudex.exe`

下文命令均以 `caudex` 代指该可执行文件（如未编译安装，可将 `caudex` 替换为 `cargo run --release --locked --`）。

---

## 2. 准备 OneNote 笔记

Caudex 支持以下输入形式：

| 输入类型 | 说明 |
| --- | --- |
| 单个 `.one` 文件 | OneNote 分区文件，包含一个或多个页面。 |
| `.onetoc2` 文件 | OneNote 笔记本目录文件，会按目录结构读取同级及子目录中的分区。 |
| `.onepkg` 文件 | OneNote 打包笔记本（CAB 归档），会解包并读取其中的分区。 |
| 文件夹 | 包含一个或多个 `.one`（及可选 `.onetoc2`）的本地目录。 |

> [!NOTE]
> - 目前不支持受密码保护的加密 OneNote 分区；遇到加密对象时 Caudex 会给出解析错误提示。
> - 转换过程为只读操作，不会修改原始 OneNote 文件。

---

## 3. 核心概念：输出格式与画布模式

转换前建议先了解两个关键选项：**输出格式**（`.snbx` / `.snb`）和 **画布模式**（`paged` / `edgeless`）。

### 输出格式

- **`.snbx`（推荐分享与导入）**：ZIP 归档格式，单个文件，方便保存、传输和在 SpeedyNote 中直接导入。
- **`.snb`（原生目录包）**：SpeedyNote 原生笔记本目录结构，适合直接作为目录包使用或检查内部 JSON/资源文件。

### 画布模式（`--mode`）

- **`paged`（分页模式）**：每个 OneNote **分区**生成一个笔记本，分区内的每一页对应笔记本中的一页，保留原有页序。
  - 使用 `-o` 输出单个文件时，**默认使用 `paged`**。
- **`edgeless`（无限画布模式）**：每个 OneNote **页面**单独生成一个无限画布笔记本，保留全局二维坐标。
  - 使用 `--output-dir` 批量输出到目录时，**默认使用 `edgeless`**。

---

## 4. 常用操作指南

### 第一步：先预览再转换（`inspect`）

在正式转换前，可以先用 `inspect` 查看将要读取的页面数量、笔迹、压感、图片、文本框、附件以及潜在的兼容性提示（不会写入任何输出文件）：

```sh
caudex inspect notes.one
```

如果正在处理整个笔记本目录或 `.onepkg`，也可以直接传入：

```sh
caudex inspect MyNotebook.onepkg
```

如需以分页模式统计或输出 JSON 报告以便脚本处理：

```sh
caudex inspect notes.one --mode paged --json
```

---

### 场景 A：转换单个 `.one` 分区（最常用）

使用 `-o`（或 `--output`）指定输出文件路径，输出格式根据扩展名（`.snbx` 或 `.snb`）自动判断，模式默认为 `paged`：

```sh
caudex convert notes.one -o notes.snbx
```

如果想导出为 `.snb` 目录包：

```sh
caudex convert notes.one -o notes.snb
```

---

### 场景 B：批量转换整个笔记本（`.onepkg` / `.onetoc2` / 目录）

当输入包含多个分区（或多个页面在 `edgeless` 模式下分别输出）时，不能使用单个 `-o`，需要使用 `--output-dir` 指定一个**尚不存在的新目录**：

```sh
caudex convert MyNotebook.onepkg --output-dir ./converted_notes
```

这会按分组与分区序号生成层次目录，并在其中为每个页面生成 `.snbx` 文件（默认 `edgeless` + `snbx`）：

```text
converted_notes/
└── 0001 - 分区名/
    ├── 0001 - 页面1.snbx
    └── 0002 - 页面2.snbx
```

如果你希望批量转换时**按分区合并为分页笔记本**（每个分区一个 `.snbx`），可以显式加上 `--mode paged`：

```sh
caudex convert ./OneNoteFolder --output-dir ./converted_notes --mode paged
```

如果想批量输出为 `.snb` 目录包而非 `.snbx`：

```sh
caudex convert ./OneNoteFolder --output-dir ./converted_notes --format snb
```

---

### 场景 C：使用深色网格纸（`--dark-grid`）

如果你习惯在 SpeedyNote 中使用深色背景，可以加上 `--dark-grid`。这会将纸张设为 SpeedyNote 可编辑的深色网格纸，并自动将黑色笔迹与文字反转为白色：

```sh
caudex convert notes.one -o notes-dark.snbx --dark-grid
```

---

### 场景 D：保存转换报告与严格模式

#### 保存 JSON 转换报告（`--report`）

转换后想详细核对哪些内容是近似还原（`Approximate`）或未支持（`Unsupported`，例如链接、公式排版、倾斜角等），可以导出 JSON 报告：

```sh
caudex convert notes.one -o notes.snbx --report report.json
```

> [!TIP]
> `--report` 的路径必须以 `.json` 结尾，且不能与输入或输出路径重叠。

#### 严格模式（`--strict`）

如果希望在遇到任何有损转换或不支持的对象时中止，不生成最终输出文件（但仍可配合 `--report` 写出报告供排查）：

```sh
caudex convert notes.one -o notes.snbx --strict --report report.json
```

#### 覆盖已有输出（`--overwrite`）

默认情况下，如果 `-o` 或 `--report` 指定的目标已存在，Caudex 会拒绝覆盖以保护现有文件。确认需要覆盖时，加上 `--overwrite`：

```sh
caudex convert notes.one -o notes.snbx --overwrite
```

> [!NOTE]
> `--output-dir` 始终要求指定一个尚不存在的新目录，不支持直接向已有目录写入。

---

### 查看支持的格式列表（`formats`）

```sh
caudex formats
```

---

## 5. 导入 SpeedyNote 与取回附件

1. **导入 `.snbx`**：打开 SpeedyNote，使用导入笔记本功能选择生成的 `.snbx` 文件即可。导入后可直接用 SpeedyNote 的笔刷、橡皮擦和文本框工具继续编辑。
2. **查看未迁移的图形或原附件**：OneNote 中的独立附件及部分无法直接转为矢量笔迹的可读图像，会保留在笔记本的资源目录中，可从 `.snb` 目录或解压 `.snbx`（本质为 ZIP）后的资源目录中取回。

关于更细粒度的字段映射、已知限制与实测验证记录，请参阅 [格式兼容性与验证](compatibility.md)。
