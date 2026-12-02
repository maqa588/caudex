#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: bash tests/speedynote-smoke.sh /path/input.one /path/to/speedynote" >&2
    exit 2
fi

input=$1
speedynote=$2
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

cargo build --locked --release -p caudex-cli
caudex="$(cargo metadata --locked --no-deps --format-version=1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/caudex"

digest() {
    python3 - "$1" <<'PYTHON'
import hashlib
import sys
with open(sys.argv[1], "rb") as source:
    digest = hashlib.sha256()
    for chunk in iter(lambda: source.read(1 << 20), b""):
        digest.update(chunk)
print(digest.hexdigest())
PYTHON
}
before=$(digest "$input")

"$caudex" inspect "$input" --json > "$stage/inspection.json"
"$caudex" convert "$input" -o "$stage/notes.snb"
"$caudex" convert "$input" -o "$stage/notes.snbx"
"$caudex" convert "$input" --output-dir "$stage/edgeless" --report "$stage/report.json"
if "$caudex" convert "$input" -o "$stage/notes.snbx"; then
    echo "Expected existing output to be refused" >&2
    exit 1
fi
if "$caudex" convert "$input" -o "$stage/strict.snbx" --strict --report "$stage/strict.json"; then
    echo "Expected paged approximations to be refused in strict mode" >&2
    exit 1
fi
test ! -e "$stage/strict.snbx"

printf 'damaged OneNote fixture\n' > "$stage/damaged.one"
if "$caudex" convert "$stage/damaged.one" -o "$stage/damaged.snb"; then
    echo "Expected a corrupt input to be rejected" >&2
    exit 1
fi
test ! -e "$stage/damaged.snb"
test "$before" = "$(digest "$input")"

mkdir "$stage/imported"
"$speedynote" import "$stage/notes.snbx" -d "$stage/imported"
"$speedynote" import "$stage/edgeless" --recursive -d "$stage/imported"
"$speedynote" export-pdf "$stage/notes.snb" -o "$stage/rendered.pdf" --dpi 96

python3 - "$stage" <<'PY'
import json
import pathlib
import sys
import zipfile

root = pathlib.Path(sys.argv[1])
bundle = root / "notes.snb"
with zipfile.ZipFile(root / "notes.snbx") as archive:
    assert archive.testzip() is None
    found = {name.removeprefix("notes.snb/"): archive.read(name) for name in archive.namelist()}
expected = {
    p.relative_to(bundle).as_posix(): p.read_bytes()
    for p in bundle.rglob("*")
    if p.is_file() and p.name != ".snb_marker"
}
assert found == expected, "SNB and SNBX payloads differ"
assert json.loads((root / "strict.json").read_text())["status"] == "rejected"
assert (root / "rendered.pdf").stat().st_size > 0
print("SpeedyNote import, PDF render, strict mode, and bundle parity passed")
PY
