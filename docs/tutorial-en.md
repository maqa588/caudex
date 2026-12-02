# Caudex User Tutorial

[中文](tutorial.md) · English

This tutorial explains how to use Caudex to convert OneNote notes (`.one`, `.onetoc2`, `.onepkg`, or a folder of sections) into editable `.snbx` / `.snb` notebooks for SpeedyNote. All conversion runs locally on your device.

---

## 1. Prerequisites

- **Rust toolchain**: **Rust 1.88** or later is required.
- Check your installed version with:

```sh
rustc --version
```

### Option A: Run directly with Cargo

From the project root (the directory containing `Cargo.toml`):

```sh
cargo run --release --locked -- --help
```

### Option B: Build a standalone binary (recommended for regular use)

```sh
cargo build --release --locked
```

Once built, the binary is located at:

- macOS / Linux: `target/release/caudex`
- Windows: `target\release\caudex.exe`

The examples below use `caudex` to refer to the built binary (if you haven't built or installed it, replace `caudex` with `cargo run --release --locked --`).

---

## 2. Preparing OneNote Inputs

Caudex supports the following input types:

| Input type | Description |
| --- | --- |
| Single `.one` file | A OneNote section file containing one or more pages. |
| `.onetoc2` file | A OneNote notebook table-of-contents file; Caudex reads sections in the same directory and subdirectories. |
| `.onepkg` file | A OneNote packaged notebook (CAB archive); Caudex unpacks and reads the sections inside. |
| Directory | A local folder containing one or more `.one` files (and optionally `.onetoc2`). |

> [!NOTE]
> - Password-protected / encrypted OneNote sections are not supported; Caudex reports a parse error if it encounters encrypted objects.
> - Conversion is read-only and never modifies your original OneNote files.

---

## 3. Core Concepts: Output Formats & Canvas Modes

Before converting, it helps to understand two key options: **output format** (`.snbx` / `.snb`) and **canvas mode** (`paged` / `edgeless`).

### Output formats

- **`.snbx` (recommended for sharing & importing)**: A single ZIP archive file, convenient for storage, sharing, and importing directly into SpeedyNote.
- **`.snb` (native bundle directory)**: SpeedyNote's native notebook directory structure, useful if you want to inspect the underlying JSON and asset files directly.

### Canvas modes (`--mode`)

- **`paged`**: Produces one notebook per OneNote **section**, with each OneNote page mapped to a page in the notebook while preserving page order.
  - **Default when using `-o`** for single-file output.
- **`edgeless`**: Produces one infinite-canvas notebook per OneNote **page**, preserving global 2D coordinates.
  - **Default when using `--output-dir`** for batch output.

---

## 4. Common Workflows

### Step 1: Preview before converting (`inspect`)

Before writing any output files, run `inspect` to preview page counts, strokes, pressure samples, images, text boxes, attachments, and compatibility findings:

```sh
caudex inspect notes.one
```

You can also inspect an entire notebook package or folder:

```sh
caudex inspect MyNotebook.onepkg
```

To inspect using `paged` mode or emit machine-readable JSON:

```sh
caudex inspect notes.one --mode paged --json
```

---

### Case A: Convert a single `.one` section (most common)

Use `-o` (or `--output`). The container format is inferred from the extension (`.snbx` or `.snb`), and the mode defaults to `paged`:

```sh
caudex convert notes.one -o notes.snbx
```

To export as a `.snb` bundle directory instead:

```sh
caudex convert notes.one -o notes.snb
```

---

### Case B: Batch convert an entire notebook (`.onepkg` / `.onetoc2` / folder)

When your input maps to multiple notebooks (multiple sections, or multiple pages in `edgeless` mode), use `--output-dir` with a **new directory path that does not exist yet**:

```sh
caudex convert MyNotebook.onepkg --output-dir ./converted_notes
```

This creates a numbered directory hierarchy with one `.snbx` per page (defaulting to `edgeless` + `snbx`):

```text
converted_notes/
└── 0001 - Section Name/
    ├── 0001 - Page 1.snbx
    └── 0002 - Page 2.snbx
```

If you prefer **one paged notebook per section** during batch conversion, pass `--mode paged`:

```sh
caudex convert ./OneNoteFolder --output-dir ./converted_notes --mode paged
```

To batch-export `.snb` bundle directories instead of `.snbx`:

```sh
caudex convert ./OneNoteFolder --output-dir ./converted_notes --format snb
```

---

### Case C: Use dark grid paper (`--dark-grid`)

If you prefer a dark background in SpeedyNote, pass `--dark-grid`. This sets SpeedyNote's editable dark grid paper and converts black ink and text to white:

```sh
caudex convert notes.one -o notes-dark.snbx --dark-grid
```

---

### Case D: Conversion reports & strict mode

#### Save a JSON conversion report (`--report`)

To review which items were approximated (`Approximate`) or not migrated (`Unsupported`, such as links, math layout, or tilt channels), write a JSON report:

```sh
caudex convert notes.one -o notes.snbx --report report.json
```

> [!TIP]
> The `--report` path must end in `.json` and must not overlap with the input or output path.

#### Strict mode (`--strict`)

To abort without publishing any SpeedyNote output whenever lossy approximations or unsupported items are encountered (while still optionally writing `--report` for inspection):

```sh
caudex convert notes.one -o notes.snbx --strict --report report.json
```

#### Overwrite existing targets (`--overwrite`)

By default, Caudex refuses to overwrite an existing `-o` or `--report` target. Pass `--overwrite` to replace an existing output:

```sh
caudex convert notes.one -o notes.snbx --overwrite
```

> [!NOTE]
> `--output-dir` always requires a new directory that does not already exist.

---

### List supported formats (`formats`)

```sh
caudex formats
```

---

## 5. Importing into SpeedyNote & Recovering Attachments

1. **Import `.snbx`**: Open SpeedyNote and import the generated `.snbx` file. Imported strokes, pressure, and text boxes remain editable with SpeedyNote's native tools.
2. **Recover attachments or unmigrated graphics**: Standalone OneNote attachments and readable bitmap previews of unsupported graphics are preserved in the notebook's asset directory (accessible directly inside a `.snb` folder or by unzipping a `.snbx` archive).

For detailed field-by-field mapping, known limitations, and validation notes, see [Format compatibility and validation](compatibility.md).
