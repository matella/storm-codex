#!/usr/bin/env bash
# Downloads the pinned Postgres 17 macOS universal (x86_64 + arm64) binaries for the standalone desktop app.
# Reads URL and SHA-256 from desktop/postgres-macos-pin.txt, refuses unless SHA-256 matches, validates the
# archive has no path traversal or escaping symlinks, extracts only bin/, lib/, share/ and server_license.txt
# into Destination (default: target/postgres-macos), and runs scripts/check-macho-imports.sh.
#
# Usage:
#   bash scripts/fetch-postgres-macos.sh [destination] [--zip /path/to/archive.zip]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
PIN_FILE="$REPO_ROOT/desktop/postgres-macos-pin.txt"

DEST="$REPO_ROOT/target/postgres-macos"
ZIP_PATH=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --zip)
      ZIP_PATH="${2:?--zip requires a path}"
      shift 2
      ;;
    --dest|-d)
      DEST="${2:?--dest requires a path}"
      shift 2
      ;;
    -*)
      echo "unknown flag: $1" >&2
      exit 2
      ;;
    *)
      DEST="$1"
      shift
      ;;
  esac
done

URL=""
EXPECTED_SHA=""
while IFS='=' read -r k v; do
  k="$(printf '%s' "$k" | tr -d '[:space:]')"
  [ -z "$k" ] && continue
  case "$k" in \#*) continue ;; esac
  v="$(printf '%s' "$v" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
  case "$k" in
    url) URL="$v" ;;
    sha256) EXPECTED_SHA="$(printf '%s' "$v" | tr '[:upper:]' '[:lower:]')" ;;
  esac
done < "$PIN_FILE"

if [ -z "$URL" ] || [ -z "$EXPECTED_SHA" ]; then
  echo "postgres-macos-pin.txt: missing url or sha256" >&2
  exit 1
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/storm-codex-pg-macos.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ -n "$ZIP_PATH" ]; then
  ZIP="$ZIP_PATH"
else
  ZIP="$WORK/postgres.zip"
  echo "Downloading $URL"
  curl -fsSL --retry 3 -o "$ZIP" "$URL"
fi

ACTUAL_SHA="$(shasum -a 256 "$ZIP" | awk '{print tolower($1)}')"
if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
  echo "SHA-256 mismatch for $ZIP" >&2
  echo "  expected $EXPECTED_SHA" >&2
  echo "  actual   $ACTUAL_SHA" >&2
  exit 1
fi
echo "SHA-256 verified: $ACTUAL_SHA"

# Validate archive entries before extraction (no path traversal, no absolute paths).
python3 - "$ZIP" <<'PY'
import posixpath, sys, zipfile

with zipfile.ZipFile(sys.argv[1]) as zf:
    for info in zf.infolist():
        name = info.filename
        if name.startswith("/") or ".." in posixpath.normpath(name).split("/"):
            raise SystemExit(f"refusing unsafe archive entry: {name}")
PY

STAGE="$WORK/extract"
mkdir -p "$STAGE"
unzip -q "$ZIP" \
  'pgsql/bin/*' 'pgsql/lib/*' 'pgsql/share/*' 'pgsql/server_license.txt' \
  -d "$STAGE"

# Verify no symlink inside the extracted tree escapes the extracted root.
python3 - "$STAGE/pgsql" <<'PY'
import os, pathlib, sys

root = pathlib.Path(sys.argv[1]).resolve()
for dirpath, dirnames, filenames in os.walk(root):
    for name in dirnames + filenames:
        p = pathlib.Path(dirpath) / name
        if p.is_symlink():
            target = p.resolve()
            if not (target == root or root in target.parents):
                raise SystemExit(f"refusing escaping symlink: {p} -> {target}")
PY

rm -rf "$DEST"
mkdir -p "$(dirname "$DEST")"
mv "$STAGE/pgsql" "$DEST"

# Drop build-only static archives (`*.a`), pgxs build Makefiles, and optional EDB LanguagePack
# extensions (PL/Perl, PL/Python, PL/Tcl) that link against `/Library/edb/languagepack/...`
# and are unused by Storm Codex.
rm -f "$DEST"/lib/*.a
rm -rf "$DEST/lib/postgresql/pgxs"
rm -f "$DEST"/lib/postgresql/*plperl*.dylib \
      "$DEST"/lib/postgresql/*plpython*.dylib \
      "$DEST"/lib/postgresql/*pltcl*.dylib

if [ ! -x "$DEST/bin/postgres" ]; then
  echo "bin/postgres missing or not executable after extraction" >&2
  exit 1
fi

COUNT="$(find "$DEST" -type f | wc -l | tr -d ' ')"
echo "Extracted $COUNT files to $DEST"

bash "$SCRIPT_DIR/check-macho-imports.sh" --postgres-dir "$DEST"
